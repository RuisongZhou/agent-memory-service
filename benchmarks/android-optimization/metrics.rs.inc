use std::sync::atomic::{AtomicU64,Ordering::Relaxed};
static SELECTS:AtomicU64=AtomicU64::new(0);
static HYDRATE:AtomicU64=AtomicU64::new(0);
static FLUSH:AtomicU64=AtomicU64::new(0);
static WRITES:AtomicU64=AtomicU64::new(0);
pub fn flush(){FLUSH.fetch_add(1,Relaxed);}
pub fn write(){WRITES.fetch_add(1,Relaxed);}
fn trace_sql(s:&str){
 let s=s.trim_start();
 if s.starts_with("SELECT")||s.starts_with("WITH"){
  SELECTS.fetch_add(1,Relaxed);
  if s.contains("FROM memory WHERE id=")||s.contains("SELECT EXISTS(SELECT 1 FROM memory WHERE p=")||s.contains("/*hydrate*/"){HYDRATE.fetch_add(1,Relaxed);}
 }
}
fn measure(s:&mut Store,raw:&str)->Result<Value>{
 if raw.contains("\"op\":\"perfStats\""){
  let (count,bytes,kind):(i64,i64,String)=s.db.query_row("SELECT count(*),coalesce(sum(length(data)),0),typeof(data) FROM embeddings",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
  let (ft,v):(i64,i64)=s.db.query_row("SELECT (SELECT count(*) FROM pending_fts),(SELECT count(*) FROM pending_vectors)",[],|r|Ok((r.get(0)?,r.get(1)?)))?;
  return Ok(json!({"count":count,"bytes":bytes,"kind":kind,"pending":[ft,v],"flush":FLUSH.load(Relaxed),"writes":WRITES.load(Relaxed),"io":std::fs::read_to_string("/proc/self/io").unwrap_or_default()}))
 }
 SELECTS.store(0,Relaxed);HYDRATE.store(0,Relaxed);
 let start=std::time::Instant::now();
 let mut value=s.handle(raw)?;
 value["us"]=json!(start.elapsed().as_micros() as u64);
 value["select"]=json!(SELECTS.load(Relaxed));value["hydrate"]=json!(HYDRATE.load(Relaxed));
 Ok(value)
}
