    private JSONObject stats() throws Exception {
        return call("opt","{op:'perfStats'}");
    }
    private String vector="{op:'vectorSearch',vector:[0,0,0,0],limit:10}";
    private String keyword="{op:'search',query:'海棠',limit:10}";
    private void writeRow(int i,int rev,int version) throws Exception {
        JSONObject req=new JSONObject().put("op","put").put("category","fact")
            .put("text","海棠 实验 "+i+" 版本 "+version).put("topic","t"+i+"x"+rev)
            .put("vector",new JSONArray(new double[]{i+0.1234567,0.2345678+version,-0.3456789,0.4567891}));
        if(rev>0) req.put("memoryId",i+1).put("expectedRevision",rev);
        JSONObject r=call(i%3==0?null:"opt",req.toString());
        check(r.getLong("memoryId")==i+1 && r.getInt("newRevision")==rev+1);
    }
    private void measure() throws Exception {
        engine="zvec";
        if (phase.equals("perfPending")){
            writeRow(5,5,9);
            trace.append("\\n").append(stats());
            return;
        }
        if (phase.equals("perfRecover")){
            trace.append("\\n").append(stats());
            for(String q:new String[]{keyword,vector}){
                JSONObject obj=call("opt",q);
                trace.append("\\n").append(obj);
                check(obj.getString("mode").startsWith("zvec_"));
            }
            trace.append("\\n").append(stats());
            return;
        }
        check(stats().getInt("count")==0);
        call("opt",keyword);call("opt",vector);
        for(int batch=0;batch<3;batch++){
            JSONObject before=stats();
            long t=System.nanoTime();
            if(batch==0) for(int i=0;i<64;i++)writeRow(i,0,0);
            if(batch==1) for(int i=0;i<64;i++)writeRow(i,1,0);
            if(batch==2) for(int i=0;i<64;i++)for(int j=1;j<=3;j++)writeRow(i,1+j,j);
            long writes=System.nanoTime()-t;
            JSONObject k=call("opt",keyword),v=call("opt",vector);
            long total=System.nanoTime()-t;
            trace.append("\\n").append(new JSONObject().put("batch",batch).put("writeNs",writes).put("totalNs",total)
                .put("before",before).put("after",stats()).put("k",k).put("v",v));
        }
        java.io.PrintWriter log=new java.io.PrintWriter(new java.io.File(getContext().getFilesDir(),"queries.tsv"));
        for(int j=0;j<110;j++) for(int step=0;step<2;step++){
            String q=(j+step)%2==0?keyword:vector;
            long start=System.nanoTime();
            JSONObject r=call("opt",q);
            long ns=System.nanoTime()-start;
            check(r.getJSONArray("items").length()==10 && r.getString("mode").startsWith("zvec_"));
            log.println(j+"\\t"+ns+"\\t"+r.toString());
        }
        log.close();
    }
