package com.kylin100.agentmemory;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.Intent;
import android.graphics.Color;
import android.graphics.Typeface;
import android.net.Uri;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;
import android.view.Gravity;
import android.view.Menu;
import android.view.MenuItem;
import android.view.View;
import android.view.ViewGroup;
import android.webkit.RenderProcessGoneDetail;
import android.webkit.WebResourceResponse;
import android.webkit.ValueCallback;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceError;
import android.webkit.WebResourceRequest;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.Button;
import android.widget.EditText;
import android.widget.Toast;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.ProgressBar;
import android.widget.TextView;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.util.HashMap;
import java.util.Map;

public class MainActivity extends Activity {
    static final String TAG = "AgentMemory";
    static final String BASE = "http://" + BackendService.ADDRESS;
    static final String UI = BASE + "/ui/";
    static final int FILE_REQUEST = 1;
    static final int EXPORT_REQUEST = 2;
    static final int RESTORE_REQUEST = 3;
    static final long POLL_MS = 700;
    /**
     * Appended to the UI's stylesheet inside this app only. The system WebView (Chromium 101) crashes
     * its renderer (style_resolver.cc "animation_base_computed_style ... non_inherited_variables_")
     * when a CSS animation or transition runs on Tailwind 4's custom-property styles. Without them
     * the pages work; spinners stop turning and hovers change without a fade.
     * Tailwind 4's translate utilities use the standalone `translate` property (Chrome 104+), so
     * centred dialogs land in the bottom-right corner; map them onto `transform`.
     */
    static final String WEBVIEW_CSS = "\n/* Agent 记忆 app: Chromium 101 workarounds */\n"
            + "*,*::before,*::after{animation:none!important;transition:none!important}\n"
            + "[class*=\"translate-x-\"],[class*=\"translate-y-\"]"
            + "{transform:translate(var(--tw-translate-x,0),var(--tw-translate-y,0))}\n";

    private final Handler main = new Handler(Looper.getMainLooper());
    private WebView web;
    private FrameLayout root;
    private int renderCrashes;
    private LinearLayout statusPage;
    private TextView statusTitle, statusText, statusDetail;
    private Button startButton;
    private BackendService.Status shownStatus;
    private ProgressBar busy;
    private boolean webLoaded, resumed;
    private BackendService.Job shownJob;
    private AlertDialog jobDialog;
    /** The status page covers the web page from the start, until the service is seen running. */
    private boolean showingStatus = true;
    private ValueCallback<Uri[]> fileCallback;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        BackendService.restore(this);
        root = new FrameLayout(this);
        web = new WebView(this);
        setupWeb();
        root.addView(web, 0, new FrameLayout.LayoutParams(-1, -1));
        root.addView(buildStatusPage(), new FrameLayout.LayoutParams(-1, -1));
        setContentView(root);
        if (state != null) web.restoreState(state);
        checkHealth();
    }

    private void setupWeb() {
        WebSettings s = web.getSettings();
        s.setJavaScriptEnabled(true);
        s.setDomStorageEnabled(true);
        s.setDatabaseEnabled(true);
        s.setSupportZoom(true);
        s.setBuiltInZoomControls(true);
        s.setDisplayZoomControls(false);
        s.setTextZoom(100);
        s.setAllowFileAccess(false);
        s.setMediaPlaybackRequiresUserGesture(true);
        s.setSupportMultipleWindows(false);
        s.setJavaScriptCanOpenWindowsAutomatically(false);
        web.setWebViewClient(new WebViewClient() {
            @Override
            public boolean shouldOverrideUrlLoading(WebView v, WebResourceRequest r) {
                Uri u = r.getUrl();
                if ("127.0.0.1".equals(u.getHost()) && u.getPort() == BackendService.PORT) return false;
                openExternal(u);
                return true;
            }

            @Override
            public WebResourceResponse shouldInterceptRequest(WebView v, WebResourceRequest r) {
                Uri u = r.getUrl();
                String path = u.getPath();
                if ("GET".equals(r.getMethod()) && "127.0.0.1".equals(u.getHost()) && u.getPort() == BackendService.PORT
                        && path != null && path.startsWith("/ui/") && path.endsWith(".css")) {
                    Http.Result css = Http.request(u, 10000);
                    if (css.code == 200) {
                        Map<String, String> headers = new HashMap<>();
                        headers.put("Cache-Control", "no-cache");
                        return new WebResourceResponse("text/css", "utf-8", 200, "OK", headers,
                                new java.io.ByteArrayInputStream((css.body + WEBVIEW_CSS).getBytes(java.nio.charset.StandardCharsets.UTF_8)));
                    }
                }
                return null;
            }

            @Override
            public boolean onRenderProcessGone(WebView v, RenderProcessGoneDetail d) {
                // Keep the app alive: replace the WebView and load the UI again.
                Log.w(TAG, "renderer gone, crashed=" + d.didCrash());
                renderCrashes++;
                main.post(() -> recreateWeb());
                return true;
            }

            @Override
            public void onReceivedError(WebView v, WebResourceRequest r, WebResourceError e) {
                if (r.isForMainFrame()) {
                    webLoaded = false;
                    checkHealth();
                }
            }
        });
        web.setWebChromeClient(new WebChromeClient() {
            // alert/confirm/prompt use WebView's default dialogs; file inputs need a chooser.
            @Override
            public boolean onShowFileChooser(WebView v, ValueCallback<Uri[]> cb, FileChooserParams p) {
                if (fileCallback != null) fileCallback.onReceiveValue(null);
                fileCallback = cb;
                try {
                    startActivityForResult(p.createIntent(), FILE_REQUEST);
                } catch (Exception e) {
                    fileCallback = null;
                    return false;
                }
                return true;
            }

        });
        web.setDownloadListener((url, ua, cd, mime, len) -> openExternal(Uri.parse(url)));
    }

    private void recreateWeb() {
        String url = web.getUrl();
        root.removeView(web);
        web.destroy();
        web = new WebView(this);
        setupWeb();
        root.addView(web, 0, new FrameLayout.LayoutParams(-1, -1));
        webLoaded = false;
        if (renderCrashes > 3) {
            showStatus("页面多次崩溃", "系统 WebView 的渲染进程反复崩溃，服务本身仍在运行。可以点「启动服务」重新载入，或用菜单里的「在浏览器中打开」。", null, false);
            return;
        }
        if (url != null && url.startsWith(UI)) {
            webLoaded = true;
            web.loadUrl(url);
        }
        checkHealth();
    }

    private View buildStatusPage() {
        statusPage = new LinearLayout(this);
        statusPage.setOrientation(LinearLayout.VERTICAL);
        statusPage.setGravity(Gravity.CENTER);
        statusPage.setBackgroundColor(Color.parseColor("#F8FAFC"));
        int pad = dp(32);
        statusPage.setPadding(pad, pad, pad, pad);

        busy = new ProgressBar(this);
        statusPage.addView(busy, wrap());
        statusTitle = text(22, true, "#0F172A");
        statusText = text(15, false, "#475569");
        statusDetail = text(13, false, "#64748B");
        statusDetail.setTypeface(Typeface.MONOSPACE);
        statusDetail.setTextIsSelectable(true);
        statusPage.addView(statusTitle, wrap());
        statusPage.addView(statusText, wrap());

        startButton = new Button(this);
        startButton.setText("启动服务");
        startButton.setOnClickListener(v -> control("start"));
        LinearLayout.LayoutParams bp = new LinearLayout.LayoutParams(dp(140), -2);
        bp.setMargins(dp(8), dp(20), dp(8), dp(12));
        statusPage.addView(startButton, bp);
        statusPage.addView(statusDetail, wrap());
        return statusPage;
    }

    private TextView text(int sp, boolean bold, String color) {
        TextView t = new TextView(this);
        t.setTextSize(sp);
        t.setTextColor(Color.parseColor(color));
        t.setGravity(Gravity.CENTER);
        t.setMaxWidth(dp(640));
        t.setPadding(0, dp(6), 0, dp(6));
        if (bold) t.setTypeface(Typeface.DEFAULT_BOLD);
        return t;
    }

    private LinearLayout.LayoutParams wrap() {
        return new LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
    }

    private int dp(int v) {
        return Math.round(v * getResources().getDisplayMetrics().density);
    }

    // ---------------------------------------------------------------- health

    private final Runnable poll = new Runnable() {
        @Override
        public void run() {
            if (!resumed) return;
            checkHealth();
            showJob();
            main.postDelayed(this, POLL_MS);
        }
    };

    @Override
    protected void onResume() {
        super.onResume();
        resumed = true;
        web.onResume();
        main.removeCallbacks(poll);
        main.post(poll);
    }

    @Override
    protected void onPause() {
        resumed = false;
        main.removeCallbacks(poll);
        web.onPause();
        super.onPause();
    }

    private void checkHealth() {
        BackendService.Status status = BackendService.status();
        if (status.phase == BackendService.Phase.RUNNING) {
            if (renderCrashes > 3) return;
            if (!webLoaded) {
                webLoaded = true;
                web.loadUrl(UI);
            }
            showWeb();
            return;
        }
        webLoaded = false;
        if (status == shownStatus) return;
        boolean busy = status.phase == BackendService.Phase.STARTING || status.phase == BackendService.Phase.STOPPING;
        showStatus(status.message, busy ? "正在处理本机记忆服务。" : "点「启动服务」打开本机记忆库。", status.detail, busy);
        shownStatus = status;
    }

    private void showWeb() {
        if (!showingStatus) return;
        showingStatus = false;
        shownStatus = null;
        statusPage.setVisibility(View.GONE);
        web.setVisibility(View.VISIBLE);
    }

    private void showStatus(String title, String message, String detail, boolean spinning) {
        showingStatus = true;
        shownStatus = null;
        statusTitle.setText(title);
        statusText.setText(message);
        statusDetail.setText(detail == null ? "" : detail);
        busy.setVisibility(spinning ? View.VISIBLE : View.INVISIBLE);
        startButton.setEnabled(!spinning);
        statusPage.setVisibility(View.VISIBLE);
        web.setVisibility(View.INVISIBLE);
    }

    // ---------------------------------------------------------------- service control

    private void control(String action) {
        if (action.equals("stop") || action.equals("restart")) {
            new AlertDialog.Builder(this)
                    .setTitle(action.equals("stop") ? "停止记忆服务？" : "重启记忆服务？")
                    .setMessage("正在使用记忆服务的智能体会暂时连不上。")
                    .setPositiveButton(action.equals("stop") ? "停止" : "重启", (d, w) -> runControl(action))
                    .setNegativeButton("取消", null)
                    .show();
        } else {
            runControl(action);
        }
    }

    private void runControl(String action) {
        renderCrashes = 0;
        startForegroundService(new Intent(this, BackendService.class).setAction(action));
    }

    private void showServiceStatus() {
        BackendService.Status status = BackendService.status();
        new AlertDialog.Builder(this).setTitle("服务状态")
                .setMessage(status.message + (status.detail.isEmpty() ? "" : "\n" + status.detail))
                .setPositiveButton("好", null).show();
    }

    // ---------------------------------------------------------------- backup and restore

    private void exportBackup() {
        new AlertDialog.Builder(this).setTitle("导出备份")
                .setMessage("把全部记忆导出为一个文件，用来备份或搬到别的设备。\n\n导出的文件没有加密，任何拿到它的人都能看到里面的记忆，请妥善保存。\n\n"
                        + "文件里没有模型 Key、模型设置和数据库密码。恢复到别的设备后，需要重新填写模型 Key。")
                .setPositiveButton("选择保存位置", (dialog, button) -> pickFile(
                        // Without CATEGORY_OPENABLE: the file manager of Kylin does not declare it for new documents.
                        new Intent(Intent.ACTION_CREATE_DOCUMENT).setType("application/zip")
                                .putExtra(Intent.EXTRA_TITLE, "Agent记忆备份-" + android.text.format.DateFormat.format("yyyyMMdd-HHmm",
                                        System.currentTimeMillis()) + ".zip"), EXPORT_REQUEST))
                .setNegativeButton("取消", null).show();
    }

    private void pickFile(Intent picker, int request) {
        try {
            startActivityForResult(picker, request);
        } catch (android.content.ActivityNotFoundException none) {
            Toast.makeText(this, "系统里没有可以选择文件的应用。", Toast.LENGTH_LONG).show();
        }
    }

    private void undoRestore() {
        new AlertDialog.Builder(this).setTitle("撤销上次恢复？")
                .setMessage("会换回上次恢复之前的记忆。现在的记忆留作快照，再撤销一次可以换回来。")
                .setPositiveButton("换回", (dialog, button) -> runJob(BackendService.UNDO, null))
                .setNegativeButton("取消", null).show();
    }

    private void runJob(String action, Uri file) {
        startForegroundService(new Intent(this, BackendService.class).setAction(action).setData(file)
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_GRANT_WRITE_URI_PERMISSION));
    }

    /** The job runs in the service, so its progress, question or result is shown by whichever window is open. */
    private void showJob() {
        BackendService.Job job = BackendService.job();
        if (job == shownJob) return;
        shownJob = job;
        if (jobDialog != null) jobDialog.dismiss();
        jobDialog = null;
        if (job == null) return;
        AlertDialog.Builder dialog = new AlertDialog.Builder(this).setTitle(job.title).setMessage(job.message).setCancelable(false);
        if (job.state == BackendService.Job.State.WORKING) {
            ProgressBar progress = new ProgressBar(this);
            progress.setPadding(0, dp(8), 0, dp(24));
            dialog.setView(progress);
        } else if (job.state == BackendService.Job.State.ASK) {
            dialog.setPositiveButton("替换现有记忆", (d, w) -> runJob(BackendService.RESTORE, null))
                    .setNegativeButton("取消", (d, w) -> runJob(BackendService.CANCEL, null));
        } else {
            dialog.setPositiveButton("好", (d, w) -> BackendService.dismiss(job));
        }
        jobDialog = dialog.show();
    }

    private void chooseModelKey() {
        String[] keys = {"QWEN_API_KEY", "MEMORY_MODEL_API_KEY"};
        new AlertDialog.Builder(this).setTitle("配置模型 Key")
                .setItems(new String[]{"生成模型及默认检索模型", "单独指定检索模型"},
                        (dialog, choice) -> editModelKey(keys[choice]))
                .setNegativeButton("取消", null).show();
    }

    private void editModelKey(String name) {
        EditText input = new EditText(this);
        input.setInputType(android.text.InputType.TYPE_CLASS_TEXT | android.text.InputType.TYPE_TEXT_VARIATION_PASSWORD);
        AlertDialog prompt = new AlertDialog.Builder(this).setTitle("输入模型 Key").setView(input)
                .setPositiveButton("保存", null).setNegativeButton("取消", null).create();
        prompt.show();
        prompt.getWindow().addFlags(android.view.WindowManager.LayoutParams.FLAG_SECURE);
        prompt.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener(view -> {
            String key = input.getText().toString().trim();
            if (!key.matches("[A-Za-z0-9_.-]{8,512}")) {
                input.setError("请输入有效的模型 Key");
                return;
            }
            prompt.dismiss();
            saveModelKey(name, key);
        });
    }

    private void saveModelKey(String name, String key) {
        BackendService.Phase phase = BackendService.status().phase;
        BackendFiles files = new BackendFiles(this);
        if (phase == BackendService.Phase.STARTING || phase == BackendService.Phase.STOPPING) {
            Toast.makeText(this, "请在启动或停止完成后更换模型 Key。", Toast.LENGTH_LONG).show();
            return;
        }
        File target = files.store.isDirectory() ? new File(files.store, "model.env") : new File(files.root, "initial-model.env");
        try {
            Files.createDirectories(files.root.toPath());
            String text = target.isFile() ? new String(Files.readAllBytes(target.toPath()), StandardCharsets.UTF_8) : "";
            text = text.replaceAll("(?m)^\\s*(?:export[ \\t]+)?" + name + "[ \\t]*=.*(?:\\R|$)", "");
            BackendFiles.atomicPrivate(target, text + "\n" + name + "=" + key + "\n");
            if (phase == BackendService.Phase.RUNNING) runControl(BackendService.RESTART);
        } catch (Exception error) {
            Toast.makeText(this, "无法保存模型 Key。", Toast.LENGTH_LONG).show();
        }
    }

    // ---------------------------------------------------------------- menu & misc

    @Override
    public boolean onCreateOptionsMenu(Menu menu) {
        getMenuInflater().inflate(R.menu.main, menu);
        return true;
    }

    @Override
    public boolean onPrepareOptionsMenu(Menu menu) {
        BackendFiles files = new BackendFiles(this);
        menu.findItem(R.id.autostart).setChecked(BackendService.autostart(this));
        menu.findItem(R.id.export).setEnabled(files.store.exists());
        menu.findItem(R.id.undo).setVisible(files.snapshot.exists());
        return super.onPrepareOptionsMenu(menu);
    }

    @Override
    public boolean onOptionsItemSelected(MenuItem item) {
        int id = item.getItemId();
        if (id == R.id.reload) {
            if (webLoaded && !showingStatus) web.reload(); else checkHealth();
        } else if (id == R.id.status) {
            showServiceStatus();
        } else if (id == R.id.start) {
            control("start");
        } else if (id == R.id.restart) {
            control("restart");
        } else if (id == R.id.stop) {
            control("stop");
        } else if (id == R.id.model_key) {
            chooseModelKey();
        } else if (id == R.id.autostart) {
            BackendService.setAutostart(this, !item.isChecked());
            Toast.makeText(this, item.isChecked() ? "设备开机后不会自动启动记忆服务。" : "设备开机后会自动启动记忆服务。", Toast.LENGTH_LONG).show();
        } else if (id == R.id.export) {
            exportBackup();
        } else if (id == R.id.restore) {
            pickFile(new Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("application/zip"),
                    RESTORE_REQUEST);
        } else if (id == R.id.undo) {
            undoRestore();
        } else if (id == R.id.browser) {
            openExternal(Uri.parse(webLoaded ? web.getUrl() : UI));
        } else {
            return super.onOptionsItemSelected(item);
        }
        return true;
    }

    private void openExternal(Uri u) {
        try {
            startActivity(new Intent(Intent.ACTION_VIEW, u));
        } catch (Exception e) {
            Log.w(TAG, "no app for " + u, e);
        }
    }

    @Override
    public void onBackPressed() {
        if (!showingStatus && web.canGoBack()) web.goBack(); else super.onBackPressed();
    }

    @Override
    protected void onActivityResult(int request, int result, Intent data) {
        if (request == EXPORT_REQUEST || request == RESTORE_REQUEST) {
            if (result == RESULT_OK && data != null && data.getData() != null) {
                runJob(request == EXPORT_REQUEST ? BackendService.EXPORT : BackendService.INSPECT, data.getData());
            }
            return;
        }
        if (request == FILE_REQUEST && fileCallback != null) {
            fileCallback.onReceiveValue(WebChromeClient.FileChooserParams.parseResult(result, data));
            fileCallback = null;
            return;
        }
        super.onActivityResult(request, result, data);
    }

    @Override
    protected void onSaveInstanceState(Bundle out) {
        super.onSaveInstanceState(out);
        web.saveState(out);
    }

    @Override
    protected void onDestroy() {
        if (jobDialog != null) jobDialog.dismiss();
        web.destroy();
        super.onDestroy();
    }

    /** Fetches the stylesheet for the system WebView compatibility rules. */
    static final class Http {
        static final class Result {
            int code = -1;
            String body = "";
        }

        static Result request(Uri url, int timeoutMs) {
            Result r = new Result();
            HttpURLConnection c = null;
            try {
                c = BackendFiles.connect(BackendService.PORT, url.getEncodedPath(), timeoutMs);
                c.setUseCaches(false);
                r.code = c.getResponseCode();
                InputStream in = r.code >= 400 ? c.getErrorStream() : c.getInputStream();
                if (in != null) {
                    ByteArrayOutputStream buf = new ByteArrayOutputStream();
                    byte[] chunk = new byte[8192];
                    for (int n; (n = in.read(chunk)) > 0; ) buf.write(chunk, 0, n);
                    in.close();
                    r.body = buf.toString("UTF-8");
                }
            } catch (Exception e) {
                r.code = -1;
            } finally {
                if (c != null) c.disconnect();
            }
            return r;
        }
    }
}
