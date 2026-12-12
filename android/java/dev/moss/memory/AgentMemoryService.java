package dev.moss.memory;

import android.app.Service;
import android.content.Intent;
import android.os.*;
import java.util.concurrent.*;
import org.json.*;

public final class AgentMemoryService extends Service {
    static { System.loadLibrary("memory_service"); }
    private static native String runNative(String path, String input);
    private static native void releaseNative();
    private static native void flushNative();
    private final Runnable flush = AgentMemoryService::flushNative;

    private final HandlerThread thread = new HandlerThread("memory");
    private Handler worker;
    private final Runnable release = AgentMemoryService::releaseNative;

    @Override public void onCreate() {
        super.onCreate();
        thread.start();
        worker = new Handler(thread.getLooper());
    }

    private static Bundle result(String id, String data) {
        Bundle out = new Bundle();
        out.putString("requestId", id);
        out.putString("json", data);
        return out;
    }

    private final IAgentMemoryService.Stub binder = new IAgentMemoryService.Stub() {
        @Override public Bundle execute(AuthCtx auth, String id, Bundle payload) {
            enforceCallingPermission("dev.moss.memory.BIND", "signature required");
            if (auth == null || auth.uid != Binder.getCallingUid())
                throw new SecurityException("uid");
            if (id == null || id.isEmpty() || id.length() > 128 || payload == null ||
                auth.sessionId == null || auth.sessionId.length() > 128 ||
                (auth.projectId != null && auth.projectId.length() > 128))
                throw new IllegalArgumentException("envelope");
            String input = payload.getString("json");
            if (input == null || input.length() > 32768)
                throw new IllegalArgumentException("payload");
            FutureTask<String> task = new FutureTask<>(() -> {
                worker.removeCallbacks(release);
                try {
                    JSONObject req = new JSONObject(input);
                    req.put("sessionId", auth.sessionId);
                    req.put("projectId", auth.projectId == null ? "" : auth.projectId);
                    String result = runNative(getNoBackupFilesDir() + "/memory.db", req.toString());
                    String op = req.optString("op");
                    if (("put".equals(op) || "delete".equals(op) || "purgeProject".equals(op))
                            && !worker.hasCallbacks(flush)) worker.postDelayed(flush, 250);
                    return result;
                } catch (JSONException e) {
                    return "{\"error\":\"INVALID\"}";
                } finally {
                    worker.postDelayed(release, 300000);
                }
            });
            if (!worker.post(task)) return result(id, "{\"error\":\"BUSY\"}");
            try {
                return result(id, task.get());
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
                throw new IllegalStateException(e);
            } catch (ExecutionException e) {
                throw new IllegalStateException(e);
            }
        }
    };

    @Override public IBinder onBind(Intent intent) { return binder; }
    private void trim() {
        worker.removeCallbacks(release);
        worker.post(release);
    }
    @Override public void onTrimMemory(int level) { trim(); }
    @Override public void onLowMemory() { trim(); }
    @Override public void onDestroy() {
        trim();
        thread.quitSafely();
        super.onDestroy();
    }
}
