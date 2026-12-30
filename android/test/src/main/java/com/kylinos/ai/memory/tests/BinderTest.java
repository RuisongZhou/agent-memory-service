package com.kylinos.ai.memory.tests;

import com.kylinos.ai.memory.AuthCtx;
import com.kylinos.ai.memory.IMemoryService;

import android.app.Instrumentation;
import android.content.*;
import android.os.*;
import org.json.*;
import java.util.concurrent.*;

public final class BinderTest extends Instrumentation implements ServiceConnection {
    private final CountDownLatch ready = new CountDownLatch(1);
    private IMemoryService api;
    private String phase, expected, engine;
    private static final String SEARCH = "{op:'search',query:'合成星球',limit:10}";
    @Override public void onCreate(Bundle args) { expected = args.getString("engine"); phase = args.getString("phase"); start(); }
    @Override public void onServiceConnected(ComponentName n, IBinder b) {
        api = IMemoryService.Stub.asInterface(b);
        ready.countDown();
    }
    @Override public void onServiceDisconnected(ComponentName n) {}
    private static void check(boolean ok) { if (!ok) throw new AssertionError(); }
    private JSONObject call(String p, String json) throws Exception {
        AuthCtx auth = new AuthCtx();
        auth.sessionId = "synthetic";
        auth.uid = android.os.Process.myUid();
        auth.projectId = p;
        Bundle payload = new Bundle();
        payload.putString("json", json);
        Bundle out = api.execute(auth, "test", payload);
        check("test".equals(out.getString("requestId")));
        return new JSONObject(out.getString("json"));
    }
    private int count(String p) throws Exception {
        JSONObject response = call(p, SEARCH);
        engine = response.getString("mode");
        if (expected != null && !expected.equals(engine)) throw new AssertionError(engine);
        return response.getJSONArray("items").length();
    }
    private final StringBuilder trace = new StringBuilder();
    private void latency() throws Exception {
        String project = "latencyFixture";
        if ("seed".equals(phase)) {
            check(call(project, "{op:'projects'}").getJSONArray("projects").length() == 0);
            for (int index = 0; index < 100; index++) {
                JSONObject response = call(project, "{op:'put',category:'fact',text:'合成星球 " + index + "',vector:[1,2,3,4]}");
                check(response.getInt("newRevision") == 1);
            }
            check(call(project,"{op:'record',question:'synthetic',answer:'answer'}").getBoolean("ack"));
            return;
        }
        for (int warm = 0; warm < 100; warm++) check(count(project) == 10);
        long[] times = new long[1000];
        for (int index = 0; index < times.length; index++) {
            long start = SystemClock.elapsedRealtimeNanos();
            check(count(project) == 10);
            times[index] = SystemClock.elapsedRealtimeNanos() - start;
        }
        java.util.Arrays.sort(times);
        trace.append(" n=1000 median_ns=").append(times[499]).append(" p95_ns=").append(times[949]);
    }
    private void nearest(String p, String scope, int k, long... ids) throws Exception {
        JSONObject reply = call(p, "{op:'vectorSearch',vector:[0,0,0,0],scope:'"+scope+"',limit:"+k+"}");
        engine = reply.getString("mode");
        check("zvec_flat_l2".equals(engine));
        JSONArray hits = reply.getJSONArray("items");
        JSONArray actual = new JSONArray();
        for (int i=0;i<hits.length();i++) actual.put(hits.getJSONObject(i).getLong("memoryId"));
        trace.append("\n").append(p).append("/").append(scope).append(" k=").append(k)
            .append(" expected=").append(new JSONArray(ids)).append(" actual=").append(actual);
        if (!actual.toString().equals(new JSONArray(ids).toString())) throw new AssertionError(trace.toString());
    }
    private void serviceVectors() throws Exception {
        android.content.SharedPreferences prefs = getContext().getSharedPreferences("vectors",0);
        String[] projects = {"vecA","vecA","vecA","vecB",null};
        int[] positions = {5,1,3,0,2};
        long[] ids = new long[positions.length];
        boolean write = "vectorWrite".equals(phase);
        for (int i=0;i<ids.length;i++) {
            if (write) {
                JSONObject req = new JSONObject().put("op","put").put("category","fact")
                    .put("text","Synthetic vector "+i).put("vector",new JSONArray(new int[]{positions[i],0,0,0}));
                ids[i]=call(projects[i],req.toString()).getLong("memoryId");
                check(prefs.edit().putLong("id"+i,ids[i]).commit());
            } else {
                ids[i]=prefs.getLong("id"+i,-1);
                check(ids[i]>0);
            }
        }
        if (write) {
            nearest("vecA","project",2,ids[1],ids[2]);
            nearest("vecA","auto",3,ids[1],ids[4],ids[2]);
            nearest("vecA","all",3,ids[3],ids[1],ids[4]);
            String delete = "{op:'delete',memoryId:"+ids[1]+",expectedRevision:1}";
            check(call("vecB",delete).getBoolean("conflict"));
            check(call("vecA",delete).getInt("newRevision")==2);
        }
        nearest("vecA","project",2,ids[2],ids[0]);
        nearest("vecB","project",2,ids[3]);
        nearest(null,"auto",2,ids[4]);
        nearest("vecA","all",5,ids[3],ids[4],ids[2],ids[0]);
        if (!write) {
            for (int i=0;i<ids.length;i++) if (i!=1)
                check(call(projects[i],"{op:'delete',memoryId:"+ids[i]+",expectedRevision:1}").getInt("newRevision")==2);
            nearest("vecA","all",5);
            check(prefs.edit().clear().commit());
        }
    }

    private void verify() throws Exception {
        if ("write".equals(phase)) {
            try {
                api.manage("{}", null);
                throw new AssertionError("non-manager UID");
            } catch (SecurityException expected) {}
            call(null,"{op:'put',category:'fact',text:'合成星球通用'}").getLong("memoryId");
            call("testB","{op:'put',category:'fact',text:'合成星球乙'}").getLong("memoryId");
            long id = call("testA","{op:'put',category:'fact',text:'合成星球甲'}").getLong("memoryId");
            check(count(null)==1 && count("testA")==2 && count("testB")==2);
            String edit = "{op:'put',memoryId:"+id+",expectedRevision:1,category:'fact',text:'合成星球修订'}";
            check(call("testA",edit).getInt("newRevision")==2);
            check(call("testA",edit).getBoolean("conflict"));
            check(call("testB","{op:'delete',memoryId:"+id+",expectedRevision:2}").getBoolean("conflict"));
            check("INVALID".equals(call("../","{op:'instructions'}").getString("error")));
            check("INVALID".equals(call(null,"{op:'search',query:'',limit:0}").getString("error")));
            check(call("testA","{op:'record',question:'测试问题',answer:'测试终答'}").getBoolean("ack"));
            String uri = "mem://projects/testA/"+id;
            check(call("testA","{op:'read',uri:'"+uri+"',view:'dialogue'}").getString("untrusted").contains("测试终答"));
            check(call("testA","{op:'browse',scope:'all',cursor:0,limit:1}").getLong("nextCursor")>0);
            long rule = call(null,"{op:'put',category:'instruction',topic:'demo',text:'合成规则'}").getLong("memoryId");
            check(call(null,"{op:'put',category:'instruction',topic:'demo',text:'合成规则',destination:'testB',memoryId:"+rule+",expectedRevision:1}").getInt("newRevision")==2);
            check(call("testB","{op:'instructions'}").getJSONArray("instructions").length()==1);
            check(call("testA","{op:'instructions'}").getJSONArray("instructions").length()==0);
            try {
                api.execute(new AuthCtx(),"bad",new Bundle());
                throw new AssertionError("uid");
            } catch (SecurityException expected) {}
        } else {
            check(count(null)==1 && count("testA")==2 && count("testB")==2);
            JSONObject a = call("testA",SEARCH).getJSONArray("items").getJSONObject(0);
            check(a.getString("text").equals("合成星球修订") && a.getInt("revision")==2);
            check(call("testA","{op:'delete',memoryId:"+a.getLong("memoryId")+",expectedRevision:2}").getInt("newRevision")==3);
            check(count("testA")==1);
            check(call("testB","{op:'purgeProject'}").getBoolean("ack"));
            check(count("testB")==1);
            long global = call(null,SEARCH).getJSONArray("items").getJSONObject(0).getLong("memoryId");
            check(call(null,"{op:'delete',memoryId:"+global+",expectedRevision:1}").getInt("newRevision")==2);
            check(count(null)==0);
            check(call("testA","{op:'purgeProject'}").getBoolean("ack"));
        }
    }
    private static native int vectors(String path);
    private void verifyVectors() throws Exception {
        System.loadLibrary("vector_test");
        java.nio.file.Path root = java.nio.file.Files.createTempDirectory(
            getContext().getCacheDir().toPath(), "vectors");
        try {
            int line = vectors(root.resolve("index").toString());
            if (line != 0) throw new AssertionError("vectors.c line " + line);
        } finally {
            try (java.util.stream.Stream<java.nio.file.Path> paths = java.nio.file.Files.walk(root)) {
                for (java.nio.file.Path path : paths.sorted(java.util.Comparator.reverseOrder())
                        .toArray(java.nio.file.Path[]::new)) java.nio.file.Files.delete(path);
            }
        }
    }
    @Override public void onStart() {
        Bundle result = new Bundle();
        try {
            if ("vectors".equals(phase)) {
                verifyVectors();
                result.putString("stream", "vectors PASS Flat/L2 inserted=3 reopened top1=blue,red");
                finish(-1,result);
                return;
            }
            boolean serviceTest="vectorWrite".equals(phase)||"vectorRestart".equals(phase);
            boolean timing = "seed".equals(phase) || "latency".equals(phase);
            check(timing || serviceTest || "write".equals(phase) || "restart".equals(phase));
            Intent intent = new Intent().setClassName("com.kylinos.ai.memory","com.kylinos.ai.memory.AgentMemoryService");
            check(getContext().bindService(intent,this,Context.BIND_AUTO_CREATE));
            try {
                check(ready.await(10, TimeUnit.SECONDS));
                if (timing) latency(); else if (serviceTest) serviceVectors(); else verify();
            } finally { getContext().unbindService(this); }
            result.putString("stream",phase+" PASS "+engine+trace);
            finish(-1,result);
        } catch (Throwable t) {
            result.putString("stream",android.util.Log.getStackTraceString(t));
            finish(0,result);
        }
    }
}
