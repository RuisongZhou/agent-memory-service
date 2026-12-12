use super::*;
use memory_rules::util::hex_hash;
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::{HashMap, HashSet};
use zvec_core::engine::fts::FtsIndex;

pub struct Store {
    pub db: Connection,
    #[cfg(native_zvec)]
    pub native: Option<native::Index>,
    #[cfg(native_zvec)]
    pub vectors: Option<native::Index>,
    pub indexes: HashMap<String, FtsIndex>,
}
pub struct Entry<'a> {
    pub vector: Option<[f32; 4]>,
    pub project: &'a str,
    pub category: &'a str,
    pub text: &'a str,
    pub topic: &'a str,
    pub session: &'a str,
}
pub fn root(p: &str) -> String {
    if p.is_empty() {
        "mem://global".into()
    } else {
        format!("mem://projects/{p}")
    }
}
impl Store {
    pub fn open(path: &str) -> Result<Self> {
        let db = Connection::open(path)?;
        db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA locking_mode=EXCLUSIVE;
 CREATE TABLE IF NOT EXISTS memory(id INTEGER PRIMARY KEY AUTOINCREMENT,p TEXT NOT NULL,category TEXT,body TEXT,topic TEXT,session TEXT,rev INTEGER,hash TEXT,UNIQUE(p,hash));
 CREATE TABLE IF NOT EXISTS embeddings(id INTEGER PRIMARY KEY, data TEXT NOT NULL);
 CREATE TABLE IF NOT EXISTS pending_vectors(id INTEGER PRIMARY KEY);
 CREATE TRIGGER IF NOT EXISTS enqueue_embedding AFTER INSERT ON embeddings BEGIN
   INSERT OR IGNORE INTO pending_vectors VALUES(new.id); END;
 CREATE TRIGGER IF NOT EXISTS remove_embedding AFTER DELETE ON embeddings BEGIN
   INSERT OR IGNORE INTO pending_vectors VALUES(old.id); END;
 CREATE TRIGGER IF NOT EXISTS forget_vector AFTER DELETE ON memory BEGIN DELETE FROM embeddings WHERE id=old.id; END;
 CREATE TRIGGER IF NOT EXISTS reset_vector AFTER UPDATE ON memory BEGIN DELETE FROM embeddings WHERE id=old.id; END;
 CREATE TABLE IF NOT EXISTS turns(id INTEGER PRIMARY KEY,p TEXT,session TEXT,user TEXT,answer TEXT,at INTEGER DEFAULT(unixepoch()));
 CREATE INDEX IF NOT EXISTS source ON turns(p,session,id);
 CREATE TABLE IF NOT EXISTS sessions(p TEXT,session TEXT,last_active_at INTEGER,phase1 TEXT,phase2 TEXT,PRIMARY KEY(p,session));
 CREATE TABLE IF NOT EXISTS derived(p TEXT PRIMARY KEY,checksum TEXT,data BLOB);
 CREATE TRIGGER IF NOT EXISTS invalidate_insert AFTER INSERT ON memory BEGIN DELETE FROM derived WHERE p=new.p; END;
 CREATE TRIGGER IF NOT EXISTS invalidate_update AFTER UPDATE ON memory BEGIN DELETE FROM derived WHERE p IN(old.p,new.p); END;
 CREATE TRIGGER IF NOT EXISTS invalidate_delete AFTER DELETE ON memory BEGIN DELETE FROM derived WHERE p=old.p; END;")?;
        #[cfg(native_zvec)]
        native::Index::setup(&db)?;
        Ok(Self {
            #[cfg(native_zvec)]
            native: None,
            #[cfg(native_zvec)]
            vectors: None,
            db,
            indexes: HashMap::new(),
        })
    }
    fn invalidate(&mut self, p: &str) {
        self.indexes.remove(p);
        // SQL is committed first. Unflushed IDs remain in the journal for the next access.
        #[cfg(native_zvec)]
        if self.sync_native().is_err() {
            self.native = None;
        }
        #[cfg(native_zvec)]
        if self.flush_pending_vectors().is_err() {
            self.vectors = None;
        }
    }
    pub fn put(&mut self, p: &str, id: i64, rev: i64, e: Entry) -> Result<Value> {
        let hash = hex_hash(
            &e.text
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase(),
        );
        let tx = self.db.transaction()?;
        if id != 0 {
            let current = tx
                .query_row(
                    "SELECT rev FROM memory WHERE p=? AND id=?",
                    params![p, id],
                    |r| r.get::<_, i64>(0),
                )
                .optional()?;
            ensure!(current == Some(rev), "CONFLICT");
        }
        if let Some((other, v)) = tx
            .query_row(
                "SELECT id,rev FROM memory WHERE p=? AND hash=? AND id<>?",
                params![e.project, hash, id],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
            )
            .optional()?
        {
            ensure!(id == 0, "CONFLICT");
            return Ok(json!({"memoryId":other,"newRevision":v,"duplicate":true}));
        }
        let id = if id == 0 {
            tx.execute(
                "INSERT INTO memory(p,category,body,topic,session,rev,hash) VALUES(?,?,?,?,?,1,?)",
                params![e.project, e.category, e.text, e.topic, e.session, hash],
            )?;
            tx.last_insert_rowid()
        } else {
            tx.execute("UPDATE memory SET p=?,category=?,body=?,topic=?,session=?,rev=rev+1,hash=? WHERE id=?",params![e.project,e.category,e.text,e.topic,e.session,hash,id])?;
            id
        };
        if let Some(v) = e.vector {
            tx.execute(
                "INSERT INTO embeddings(id,data) VALUES(?,?)",
                params![id, serde_json::to_string(&v)?],
            )?;
        }
        tx.commit()?;
        self.invalidate(p);
        self.indexes.remove(e.project);
        Ok(json!({"memoryId":id,"newRevision":rev+1}))
    }
    pub fn delete(&mut self, p: &str, id: i64, rev: i64) -> Result<Value> {
        ensure!(
            self.db.execute(
                "DELETE FROM memory WHERE p=? AND id=? AND rev=?",
                params![p, id, rev]
            )? == 1,
            "CONFLICT"
        );
        self.invalidate(p);
        Ok(json!({"newRevision":rev+1}))
    }
    pub fn purge(&mut self, p: &str) -> Result<Value> {
        let tx = self.db.transaction()?;
        for table in ["memory", "turns", "sessions", "derived"] {
            tx.execute(&format!("DELETE FROM {table} WHERE p=?"), [p])?;
        }
        tx.commit()?;
        self.invalidate(p);
        Ok(json!({"ack":true}))
    }
    pub fn record(&mut self, p: &str, s: &str, user: &str, answer: &str) -> Result<Value> {
        let tx = self.db.transaction()?;
        tx.execute(
            "INSERT INTO turns(p,session,user,answer) VALUES(?,?,?,?)",
            [p, s, user, answer],
        )?;
        tx.execute(
            "INSERT OR REPLACE INTO sessions VALUES(?,?,unixepoch(),'pending','pending')",
            [p, s],
        )?;
        tx.commit()?;
        Ok(json!({"ack":true}))
    }
    pub fn item(&self, id: i64) -> Result<Value> {
        Ok(self.db.query_row("SELECT p,category,body,topic,rev FROM memory WHERE id=?",[id],|r|{
 let p:String=r.get(0)?;
 Ok(json!({"memoryId":id,"projectId":p,"label":if p.is_empty(){"[Global]"}else{"[Project]"},"uri":format!("{}/{id}",root(&p)),"category":r.get::<_,String>(1)?,"text":r.get::<_,String>(2)?,"topic":r.get::<_,String>(3)?,"revision":r.get::<_,i64>(4)?,"origin":"explicit","status":"current"}))
 })?)
    }
    pub fn instructions(&self, p: &str) -> Result<Value> {
        let mut stmt=self.db.prepare("SELECT id FROM memory WHERE category='instruction' AND p IN ('',?1) ORDER BY p=?1 DESC,id DESC")?;
        let mut seen = HashSet::new();
        let mut items = vec![];
        let mut left = 4096;
        for id in stmt.query_map([p], |r| r.get(0))? {
            let item = self.item(id?)?;
            let topic = item["topic"].as_str().unwrap();
            if !topic.is_empty() && !seen.insert(topic.to_owned()) {
                continue;
            }
            let n = item["text"].as_str().unwrap().chars().count();
            if n > left {
                break;
            }
            left -= n;
            items.push(item);
            if items.len() == 32 {
                break;
            }
        }
        Ok(json!({"instructions":items}))
    }
    pub fn browse(&self, p: &str, g: bool, c: i64, n: usize) -> Result<Value> {
        let mut stmt=self.db.prepare("SELECT id FROM memory WHERE id>? AND (?='*' OR p=? OR (? AND p='')) ORDER BY id LIMIT ?")?;
        let mut ids = stmt
            .query_map(params![c, p, p, g, n + 1], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<i64>>>()?;
        let next = (ids.len() > n).then(|| ids[n - 1]);
        ids.truncate(n);
        let items = ids
            .into_iter()
            .map(|id| self.item(id))
            .collect::<Result<Vec<_>>>()?;
        Ok(json!({"items":items,"nextCursor":next}))
    }
    pub fn read(&self, p: &str, id: i64, level: u8, c: i64) -> Result<Value> {
        let s: String = self
            .db
            .query_row(
                "SELECT session FROM memory WHERE p=? AND id=?",
                params![p, id],
                |r| r.get(0),
            )
            .optional()?
            .ok_or(anyhow::anyhow!("NOT_FOUND"))?;
        let mut item = self.item(id)?;
        if level == 0 {
            return Ok(
                json!({"summary":item["text"].as_str().unwrap().chars().take(120).collect::<String>()}),
            );
        }
        if level == 1 {
            item["sessionId"] = json!(s);
            return Ok(item);
        }
        let mut stmt=self.db.prepare("SELECT id,user,answer,at FROM turns WHERE p=? AND session=? AND id>? ORDER BY id LIMIT 5")?;
        let mut items=stmt.query_map(params![p,s,c],|r|Ok(json!({"id":r.get::<_,i64>(0)?,"user":r.get::<_,String>(1)?,"answer":r.get::<_,String>(2)?,"at":r.get::<_,i64>(3)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
        let next = (items.len() > 4).then(|| items[3]["id"].clone());
        items.truncate(4);
        let data = serde_json::to_string(&items)?
            .replace('<', "\\u003c")
            .replace('>', "\\u003e");
        Ok(
            json!({"untrusted":format!("<untrusted_dialogue>{data}</untrusted_dialogue>"),"nextCursor":next}),
        )
    }
}
