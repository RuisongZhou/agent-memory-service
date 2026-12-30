package com.kylinos.ai.memory.manager;

import com.kylinos.ai.memory.AuthCtx;
import com.kylinos.ai.memory.IMemoryService;

import android.app.Activity;
import android.content.*;
import android.os.*;
import android.net.Uri;
import android.webkit.*;
import android.widget.FrameLayout;
import android.widget.Toast;
import java.io.*;
import java.util.UUID;
import org.json.JSONObject;

/** Only packaged assets can reach this signed Binder client. No intent payload is consumed. */
public final class MemoryActivity extends Activity implements ServiceConnection {
    private static final String ORIGIN = "https://memory.invalid/";
    private volatile IMemoryService api;
    private WebView page;
    private boolean bound;

    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        createPage();
        connect();
    }

    private void connect() {
        Intent service = new Intent().setClassName("com.kylinos.ai.memory","com.kylinos.ai.memory.AgentMemoryService");
        bound = trustedService() && bindService(service, this, BIND_AUTO_CREATE);
        if (!bound && page.getUrl() == null) page.loadUrl(ORIGIN + "manager.html");
    }

    private boolean trustedService() {
        return getPackageManager().checkSignatures(getPackageName(), "com.kylinos.ai.memory") ==
            android.content.pm.PackageManager.SIGNATURE_MATCH;
    }

    private void createPage() {
        page = new WebView(this);
        FrameLayout frame = new FrameLayout(this);
        frame.setBackgroundColor(0xff4f46e5);
        frame.addView(page);
        frame.setOnApplyWindowInsetsListener((view, insets) -> {
            android.graphics.Insets edges = insets.getInsets(android.view.WindowInsets.Type.systemBars()
                | android.view.WindowInsets.Type.ime() | android.view.WindowInsets.Type.displayCutout());
            view.setPadding(edges.left, edges.top, edges.right, edges.bottom);
            return insets;
        });
        setContentView(frame);
        getWindow().getInsetsController().setSystemBarsAppearance(0,
            android.view.WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS);
        WebSettings settings = page.getSettings();
        settings.setAllowFileAccess(false);
        settings.setAllowContentAccess(false);
        settings.setJavaScriptEnabled(true);
        settings.setBlockNetworkLoads(true);
        page.setWebViewClient(new WebViewClient() {
            @Override public boolean onRenderProcessGone(WebView view, RenderProcessGoneDetail detail) {
                if (busy) interrupted = true;
                createPage();
                view.destroy();
                page.loadUrl(ORIGIN + "manager.html");
                Toast.makeText(MemoryActivity.this, "页面已重新加载，未保存的草稿已丢失。", Toast.LENGTH_LONG).show();
                return true;
            }

            @Override public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
                return true;
            }
            @Override public WebResourceResponse shouldInterceptRequest(WebView view, WebResourceRequest request) {
                String url = request.getUrl().toString();
                if (url.startsWith(ORIGIN)) {
                    String name = url.substring(ORIGIN.length());
                    if (name.equals("manager.html") || name.matches("assets/[a-zA-Z0-9_-]+\\.(js|css)")) {
                        String type = name.endsWith(".js") ? "text/javascript" :
                            name.endsWith(".css") ? "text/css" : "text/html";
                        try {
                            return new WebResourceResponse(type, "UTF-8", getAssets().open(name));
                        } catch (IOException ignored) {}
                    }
                }
                return new WebResourceResponse("text/plain", "UTF-8", null);
            }
        });
        page.addJavascriptInterface(new Bridge(), "Memory");
    }

    @Override public void onServiceConnected(ComponentName name, IBinder binder) {
        api = trustedService() ? IMemoryService.Stub.asInterface(binder) : null;
        if (page.getUrl() == null) page.loadUrl(ORIGIN + "manager.html");
    }
    @Override public void onBindingDied(ComponentName name) {
        api = null;
        if (bound) {
            unbindService(this);
            bound = false;
            connect();
        }
    }
    @Override public void onServiceDisconnected(ComponentName name) { api = null; }
    @Override public void onDestroy() {
        if (bound) unbindService(this);
        page.destroy();
        super.onDestroy();
    }

    private Uri selected;
    private boolean busy;
    private boolean interrupted;

    private void report(String result) {
        busy = false;
        if (isDestroyed()) return;
        if (interrupted) {
            interrupted = false;
            String message = "页面已重新加载，请刷新核对备份或合并结果。";
            try {
                JSONObject data = new JSONObject(result);
                if (data.has("added")) message = "合并完成　新增 " + data.getInt("added") +
                    "　跳过 " + data.getInt("skipped") + "　冲突 " + data.getInt("conflicts");
                if (data.has("exported")) message = "已导出 " + data.getInt("exported") + " 条记录。";
            } catch (org.json.JSONException ignored) {}
            Toast.makeText(this, message, Toast.LENGTH_LONG).show();
        } else page.evaluateJavascript("window.onBackup?.(" + result + ")", null);
    }

    private void transfer(String operation, Uri document, String digest) {
        new Thread(() -> {
            try {
                String result = BackupFiles.transfer(this, api, document, operation, digest);
                runOnUiThread(() -> report(result));
            } catch (Exception e) {
                runOnUiThread(() -> report(operation.equals("restore") ?
                    "{\"error\":\"UNKNOWN_RESULT\"}" : "{\"error\":\"DOCUMENT\"}"));
            }
        }, "backup").start();
    }

    @Override protected void onActivityResult(int code, int status, Intent data) {
        super.onActivityResult(code, status, data);
        if (code != BackupFiles.EXPORT && code != BackupFiles.PREVIEW) return;
        if (status != RESULT_OK) {
            report("{\"cancelled\":true}");
            return;
        }
        Uri uri = data == null ? null : data.getData();
        if (code == BackupFiles.PREVIEW) selected = uri;
        transfer(code == BackupFiles.EXPORT ? "export" : "preview", uri, null);
    }

    private final class Bridge {
        @JavascriptInterface public void backup(String operation, String digest) {
            runOnUiThread(() -> {
                if (busy) {
                    page.evaluateJavascript("window.onBackup?.({error:'BUSY'})", null);
                    return;
                }
                busy = true;
                if (operation.equals("restore")) {
                    transfer(operation, selected, digest);
                    selected = null;
                    return;
                }
                selected = null;
                boolean export = operation.equals("export");
                Intent picker = new Intent(export ? Intent.ACTION_CREATE_DOCUMENT : Intent.ACTION_OPEN_DOCUMENT)
                    .setType(export ? "application/octet-stream" : "*/*");
                if (!export) picker.addCategory(Intent.CATEGORY_OPENABLE);
                if (export) picker.putExtra(Intent.EXTRA_TITLE, "memory-" + System.currentTimeMillis() + ".moss");
                try {
                    startActivityForResult(picker, export ? BackupFiles.EXPORT : BackupFiles.PREVIEW);
                } catch (RuntimeException e) {
                    report("{\"error\":\"DOCUMENT\"}");
                }
            });
        }

        @JavascriptInterface public String execute(String project, String body) {
            IMemoryService service = api;
            if (service == null) return "{\"error\":\"UNAVAILABLE\"}";
            try {
                JSONObject req = new JSONObject(body);
                switch (req.getString("op")) {
                    case "overview": case "list": case "sessions": case "turns":
                    case "sources": case "history": case "recalls": case "clearRecalls":
                        return service.manage(req.toString(), null);
                    case "search": case "instructions": case "put": case "delete": break;
                    default: return "{\"error\":\"INVALID\"}";
                }
                AuthCtx auth = new AuthCtx();
                auth.uid = android.os.Process.myUid();
                auth.sessionId = req.optString("sessionId", "manager-" + UUID.randomUUID());
                auth.projectId = project;
                Bundle payload = new Bundle();
                payload.putString("json",req.toString());
                return service.execute(auth, UUID.randomUUID().toString(), payload).getString("json");
            } catch (RemoteException | RuntimeException | org.json.JSONException e) {
                return "{\"error\":\"UNAVAILABLE\"}";
            }
        }
    }
}
