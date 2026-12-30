package com.kylinos.ai.memory;

import android.app.Service;
import android.content.Intent;
import android.os.*;
import org.json.*;

public final class AgentMemoryService extends Service {
    private static Bundle result(String id, String data) {
        Bundle out = new Bundle();
        out.putString("requestId", id);
        out.putString("json", data);
        return out;
    }

    private final String managerSession = "manager-" + java.util.UUID.randomUUID();
    private final IMemoryService.Stub binder = new IMemoryService.Stub() {
        @Override public String manage(String input, ParcelFileDescriptor file) {
            try {
                enforceCallingPermission("com.kylinos.ai.memory.BIND", "signature required");
                if (Binder.getCallingUid() != getPackageManager().getPackageUid("com.kylinos.ai.memory.manager", 0))
                    throw new SecurityException("manager required");
                if (input == null || input.length() > 4096) throw new IllegalArgumentException("payload");
            } catch (android.content.pm.PackageManager.NameNotFoundException | RuntimeException e) {
                if (file != null) try { file.close(); } catch (java.io.IOException ignored) {}
                throw new SecurityException("invalid manager request");
            }
            return MemoryEngine.submit(AgentMemoryService.this, input, file != null, null, file);
        }

        @Override public Bundle execute(AuthCtx auth, String id, Bundle payload) {
            enforceCallingPermission("com.kylinos.ai.memory.BIND", "signature required");
            if (auth == null || auth.uid != Binder.getCallingUid())
                throw new SecurityException("uid");
            if (id == null || id.isEmpty() || id.length() > 128 || payload == null ||
                auth.sessionId == null || auth.sessionId.length() > 128 ||
                (auth.projectId != null && auth.projectId.length() > 128))
                throw new IllegalArgumentException("envelope");
            String input = payload.getString("json");
            if (input == null || input.length() > 32768)
                throw new IllegalArgumentException("payload");
            try {
                JSONObject req = new JSONObject(input);
                req.put("sessionId", auth.sessionId);
                req.put("projectId", auth.projectId == null ? "" : auth.projectId);
                String op = req.optString("op");
                boolean write = "put".equals(op) || "delete".equals(op) || "purgeProject".equals(op);
                int uid = Binder.getCallingUid();
                boolean manager = "com.kylinos.ai.memory.manager".equals(getPackageManager().getNameForUid(uid));
                JSONObject actor = new JSONObject().put("kind", manager ? "manager" : "binder")
                    .put("caller", "uid:" + uid).put("session", manager ? managerSession : auth.sessionId);
                JSONObject source = new JSONObject().put("actor", actor).put("project", req.getString("projectId"));
                return result(id, MemoryEngine.run(AgentMemoryService.this, req.toString(), write, source.toString()));
            } catch (JSONException e) {
                return result(id, "{\"error\":\"INVALID\"}");
            }
        }
    };

    @Override public IBinder onBind(Intent intent) { return binder; }
    @Override public void onTrimMemory(int level) { MemoryEngine.trim(); }
    @Override public void onLowMemory() { MemoryEngine.trim(); }
    @Override public void onDestroy() {
        MemoryEngine.trim();
        super.onDestroy();
    }
}
