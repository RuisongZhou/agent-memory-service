package dev.moss.memory;

import android.app.Instrumentation;
import android.content.*;
import android.os.*;
import java.io.*;
import java.util.concurrent.*;
import org.json.*;

public final class ManagerTest extends Instrumentation implements ServiceConnection {
    private final CountDownLatch ready = new CountDownLatch(1);
    private IAgentMemoryService api;
    @Override public void onCreate(Bundle args) { start(); }
    @Override public void onServiceConnected(ComponentName name, IBinder binder) {
        api = IAgentMemoryService.Stub.asInterface(binder);
        ready.countDown();
    }
    @Override public void onServiceDisconnected(ComponentName name) {}
    private static void check(boolean ok) { if (!ok) throw new AssertionError(); }

    private JSONObject call(String request) throws Exception {
        AuthCtx auth = new AuthCtx();
        auth.sessionId = "test";
        auth.uid = android.os.Process.myUid();
        auth.projectId = "managerTest";
        Bundle payload = new Bundle();
        payload.putString("json", request);
        return new JSONObject(api.execute(auth, "test", payload).getString("json"));
    }
    private JSONObject manage(String request, File file) throws Exception {
        try (ParcelFileDescriptor fd = file == null ? null : ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_WRITE)) {
            return new JSONObject(api.manage(new JSONObject(request).toString(), fd));
        }
    }
    private void verify(File file) throws Exception {
        check(manage("{op:'overview',cursor:0}", null).getJSONArray("items").length() == 0);
        check(call("{op:'overview',cursor:0}").getString("error").equals("INVALID"));
        call("{op:'put',category:'fact',text:'合成星球',vector:[0,1,2,3]}").getLong("memoryId");
        check(call("{op:'record',user:'question',answer:'answer',idempotencyKey:'sample'}").getBoolean("ack"));
        check(manage("{op:'export'}", file).getInt("exported") == 2);
        JSONObject preview = manage("{op:'preview'}", file);
        check(preview.getInt("memories") == 1 && preview.getInt("turns") == 1 && preview.getInt("projects") == 1);
        String restore = new JSONObject().put("op", "restore").put("digest", preview.getString("digest")).toString();
        check(call("{op:'purgeProject'}").getBoolean("ack"));
        check(manage("{op:'restore',digest:'other'}", file).getString("error").equals("BACKUP_CHANGED"));
        check(manage(restore, file).getInt("added") == 2);
        check(manage(restore, file).getInt("skipped") == 2);
        check(manage("{op:'list',query:'星球',cursor:0,category:'fact'}", null).getJSONArray("items").length() == 1);
        check(manage("{op:'sessions',project:'managerTest',cursor:0}", null).getJSONArray("items").length() == 1);
        check(manage("{op:'turns',project:'managerTest',session:'test',cursor:0}", null).getJSONArray("items").length() == 1);
        check(call("{op:'search',query:'合成星球',limit:1}").getJSONArray("items").length() == 1);
        check(call("{op:'vectorSearch',vector:[0,1,2,3],limit:1}").getJSONArray("items").length() == 1);
        try (RandomAccessFile local = new RandomAccessFile(file, "rw")) {
            local.setLength(file.length()-1);
            check(manage(restore, file).getString("error").equals("BACKUP_CORRUPT"));
            local.seek(12);
            local.writeByte('9');
            check(manage("{op:'preview'}", file).getString("error").equals("BACKUP_VERSION"));
            local.setLength(32 * 1024 * 1024 + 1);
            check(manage("{op:'preview'}", file).getString("error").equals("BACKUP_LIMIT"));
        }
        check(call("{op:'purgeProject'}").getBoolean("ack"));
    }
    @Override public void onStart() {
        Bundle result = new Bundle();
        Context context = getTargetContext();
        try {
            Intent intent = new Intent().setClassName("dev.moss.memory", "dev.moss.memory.AgentMemoryService");
            check(context.bindService(intent, this, Context.BIND_AUTO_CREATE));
            try {
                check(ready.await(10, TimeUnit.SECONDS));
                File file = File.createTempFile("backup", null, context.getCacheDir());
                try { verify(file); } finally { file.delete(); }
            } finally { context.unbindService(this); }
            result.putString("stream", "manager PASS");
            finish(-1, result);
        } catch (Throwable t) {
            result.putString("stream", android.util.Log.getStackTraceString(t));
            finish(0, result);
        }
    }
}
