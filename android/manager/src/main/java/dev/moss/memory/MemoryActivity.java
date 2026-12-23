package dev.moss.memory;

import android.app.Activity;
import android.content.*;
import android.os.*;
import android.webkit.*;
import android.widget.Toast;
import java.io.*;
import java.util.UUID;
import org.json.JSONObject;

/** Only packaged assets can reach this signed Binder client. No intent payload is consumed. */
public final class MemoryActivity extends Activity implements ServiceConnection {
    private static final String ORIGIN = "https://memory.invalid/";
    private volatile IAgentMemoryService api;
    private WebView page;
    private boolean bound;

    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        createPage();
        Intent service = new Intent().setClassName("dev.moss.memory","dev.moss.memory.AgentMemoryService");
        bound = bindService(service, this, BIND_AUTO_CREATE);
        if (!bound) page.loadUrl(ORIGIN + "manager.html");
    }

    private void createPage() {
        page = new WebView(this);
        page.setOnApplyWindowInsetsListener((view, insets) -> {
            android.graphics.Insets edges = insets.getInsets(android.view.WindowInsets.Type.systemBars()
                | android.view.WindowInsets.Type.ime() | android.view.WindowInsets.Type.displayCutout());
            view.setPadding(edges.left, edges.top, edges.right, edges.bottom);
            return insets;
        });
        setContentView(page);
        WebSettings settings = page.getSettings();
        settings.setAllowFileAccess(false);
        settings.setAllowContentAccess(false);
        settings.setJavaScriptEnabled(true);
        settings.setBlockNetworkLoads(true);
        page.setWebViewClient(new WebViewClient() {
            @Override public boolean onRenderProcessGone(WebView view, RenderProcessGoneDetail detail) {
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
        api = IAgentMemoryService.Stub.asInterface(binder);
        if (page.getUrl() == null) page.loadUrl(ORIGIN + "manager.html");
    }
    @Override public void onServiceDisconnected(ComponentName name) { api = null; }
    @Override public void onDestroy() {
        if (bound) unbindService(this);
        page.destroy();
        super.onDestroy();
    }

    private final class Bridge {
        @JavascriptInterface public String execute(String project, String body) {
            IAgentMemoryService service = api;
            if (service == null) return "{\"error\":\"UNAVAILABLE\"}";
            try {
                JSONObject req = new JSONObject(body);
                switch (req.getString("op")) {
                    case "projects": break;
                    case "browse":
                        req.put("scope", project.isEmpty() ? "global" : "project");
                        req.remove("target");
                        break;
                    case "put": req.remove("destination"); break;
                    case "delete": break;
                    default: return "{\"error\":\"INVALID\"}";
                }
                AuthCtx auth = new AuthCtx();
                auth.uid = android.os.Process.myUid();
                auth.sessionId = "manager-" + UUID.randomUUID();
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
