use super::*;
use memory_rules::util::hex_hash;
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::{HashMap, HashSet};
use zvec_core::engine::fts::FtsIndex;

pub const MAX_COUNTER: i64 = 9_007_199_254_740_991;

pub struct Store {
    pub pending: Vec<trace::Event>,
    pub db: Connection,
    #[cfg(native_zvec)]
    pub native: Option<native::Index>,
    #[cfg(native_zvec)]
    pub vectors: Option<native::Index>,
    #[cfg(native_zvec)]
    writes: usize,
    pub indexes: HashMap<String, FtsIndex>,
}
pub struct Entry<'a> {
    pub actor: trace::Actor,
    pub vector: Option<[f32; 4]>,
    pub project: &'a str,
    pub category: &'a str,
    pub text: &'a str,
    pub topic: &'a str,
    pub session: &'a str,
}
pub fn body_hash(text: &str) -> String {
    hex_hash(
        &text
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase(),
    )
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
        let mut db = Connection::open(path)?;
        schema::initialize(&mut db)?;
        let mut store = Self {
            pending: Vec::new(),
            #[cfg(native_zvec)]
            native: None,
            #[cfg(native_zvec)]
            vectors: None,
            #[cfg(native_zvec)]
            writes: 0,
            db,
            indexes: HashMap::new(),
        };
        let _ = store.flush_recalls();
        Ok(store)
    }
    fn committed(&mut self) {
        #[cfg(native_zvec)]
        {
            self.writes += 1;
            if self.writes >= native::BATCH {
                self.flush_indexes();
            }
        }
    }
    #[cfg(native_zvec)]
    pub fn flush_indexes(&mut self) {
        self.writes = 0;
        self.background_sync();
    }
    pub fn put(&mut self, p: &str, id: i64, rev: i64, e: Entry) -> Result<Value> {
        let hash = body_hash(e.text);
        let tx = self.db.transaction()?;
        let fts_changed = if id != 0 {
            let current = tx
                .query_row(
                    "SELECT rev,category,body FROM memory WHERE p=? AND id=?",
                    params![p, id],
                    |r| {
                        Ok((
                            r.get::<_, i64>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, String>(2)?,
                        ))
                    },
                )
                .optional()?;
            let (version, category, body) = current.ok_or(anyhow::anyhow!("CONFLICT"))?;
            ensure!(version == rev, "CONFLICT");
            // An omitted vector on a metadata-only edit is still valid. A changed
            // body needs a replacement. Supplied vectors are compared bytewise below.
            if e.vector.is_none() && category == "fact" && (body != e.text || e.category != "fact")
            {
                tx.execute("DELETE FROM embeddings WHERE id=?", [id])?;
            }
            (category == "fact" || e.category == "fact")
                && (category != e.category || body != e.text || p != e.project)
        } else {
            e.category == "fact"
        };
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
        let stamp = serde_json::to_string(&trace::Stamp {
            actor: e.actor,
            at: trace::now(),
        })?;
        let id = if id == 0 {
            tx.execute(
                "INSERT INTO memory(p,category,body,topic,session,rev,hash,trace) VALUES(?,?,?,?,?,1,?,json_object('created',json(?7),'modified',json(?7)))",
                params![e.project, e.category, e.text, e.topic, e.session, hash,stamp],
            )?;
            let allocated = tx.last_insert_rowid();
            ensure!(allocated <= MAX_COUNTER, "memory id space exhausted");
            allocated
        } else {
            ensure!(rev < MAX_COUNTER, "revision space exhausted");
            trace::archive(&tx, id)?;
            tx.execute("UPDATE memory SET p=?,category=?,body=?,topic=?,session=?,rev=rev+1,hash=?,trace=json_set(coalesce(trace,'{}'),'$.modified',json(?)) WHERE id=?",params![e.project,e.category,e.text,e.topic,e.session,hash,stamp,id])?;
            id
        };
        if let Some(v) = e.vector {
            tx.execute(
                "INSERT INTO embeddings(id,data) VALUES(?,?) ON CONFLICT(id) DO UPDATE SET data=excluded.data WHERE data<>excluded.data",
                params![id, schema::encode(v)],
            )?;
        }
        tx.commit()?;
        if fts_changed {
            self.indexes.remove(p);
            self.indexes.remove(e.project);
        }
        self.committed();
        Ok(json!({"memoryId":id,"newRevision":rev+1}))
    }
    pub fn delete(&mut self, p: &str, id: i64, rev: i64) -> Result<Value> {
        let _ = self.flush_recalls();
        ensure!(
            self.db.execute(
                "DELETE FROM memory WHERE p=? AND id=? AND rev=?",
                params![p, id, rev]
            )? == 1,
            "CONFLICT"
        );
        self.indexes.remove(p);
        self.committed();
        Ok(json!({"newRevision":rev+1}))
    }
    pub fn purge(&mut self, p: &str) -> Result<Value> {
        let _ = self.flush_recalls();
        let tx = self.db.transaction()?;
        tx.execute(
            "DELETE FROM recalls WHERE p=?1 OR json_extract(detail,'$.target')=?1 OR id IN (SELECT event FROM hits WHERE p=?1)",
            [p],
        )?;
        tx.execute("DELETE FROM history WHERE p=?", [p])?;
        for table in ["memory", "turns", "sessions", "derived"] {
            tx.execute(&format!("DELETE FROM {table} WHERE p=?"), [p])?;
        }
        tx.commit()?;
        self.indexes.remove(p);
        self.committed();
        Ok(json!({"ack":true}))
    }
    /// A repeated `key` stores nothing. Callers keep keys of different clients apart.
    pub fn record(
        &mut self,
        p: &str,
        s: &str,
        question: &str,
        answer: &str,
        key: Option<&str>,
    ) -> Result<Value> {
        let tx = self.db.transaction()?;
        let same: Option<bool> = tx
            .query_row(
                "SELECT p=?2 AND session=?3 AND user=?4 AND answer=?5 FROM turns WHERE request=?1",
                params![key, p, s, question, answer],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(same) = same {
            ensure!(same, "IDEMPOTENCY_CONFLICT");
            return Ok(json!({"ack":true,"duplicate":true}));
        }
        tx.execute(
            "INSERT INTO turns(p,session,user,answer,request) VALUES(?,?,?,?,?)",
            params![p, s, question, answer, key],
        )?;
        tx.execute(
            "INSERT OR REPLACE INTO sessions VALUES(?,?,unixepoch(),'pending','pending')",
            [p, s],
        )?;
        tx.commit()?;
        Ok(json!({"ack":true}))
    }
    fn record_value(r: &rusqlite::Row, id: i64) -> rusqlite::Result<Value> {
        let p: String = r.get(0)?;
        Ok(
            json!({"memoryId":id,"projectId":p,"label":if p.is_empty(){"[Global]"}else{"[Project]"},
            "uri":format!("{}/{id}",root(&p)),"category":r.get::<_,String>(1)?,"text":r.get::<_,String>(2)?,
            "topic":r.get::<_,String>(3)?,"revision":r.get::<_,i64>(4)?,"origin":"explicit","status":"current"}),
        )
    }
    pub fn item(&self, id: i64) -> Result<Value> {
        Ok(self.db.query_row(
            "SELECT p,category,body,topic,rev FROM memory WHERE id=?",
            [id],
            |r| Self::record_value(r, id),
        )?)
    }
    // json_each preserves the candidate ordinal without a variable-length SQL statement.
    // Keep scores in Rust so the conversion to JSON never changes their precision.
    pub fn hydrate(
        &self,
        hits: &[(i64, f64, bool)],
        p: &str,
        global: bool,
        limit: usize,
        metric: &str,
    ) -> Result<Vec<Value>> {
        let mut result = Vec::new();
        let mut stmt=self.db.prepare_cached("SELECT /*hydrate*/ m.p,m.category,m.body,m.topic,m.rev,j.key
            FROM json_each(?1) j JOIN memory m ON m.id=j.value
            WHERE m.category='fact' AND (?2='*' OR m.p=?2 OR (?3 AND m.p=''))
              AND NOT (?4 AND m.p='' AND m.topic<>'' AND EXISTS(
                SELECT 1 FROM memory x WHERE x.p=?2 AND x.category='fact' AND x.topic<>'' AND x.topic=m.topic))
            ORDER BY j.key LIMIT ?5")?;
        let shadow = metric == "score" && global && !p.is_empty();
        for page in hits.chunks(64) {
            let ids: Vec<i64> = page.iter().map(|h| h.0).collect();
            let mut rows = stmt.query(params![
                serde_json::to_string(&ids)?,
                p,
                global,
                shadow,
                limit - result.len()
            ])?;
            while let Some(row) = rows.next()? {
                let (id, score, _) = page[row.get::<_, usize>(5)?];
                let mut item = Self::record_value(row, id)?;
                item[metric] = json!(score);
                result.push(item);
            }
            if result.len() == limit {
                break;
            }
        }
        Ok(result)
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
    pub fn projects(&self) -> Result<Value> {
        let mut stmt = self
            .db
            .prepare("SELECT DISTINCT p FROM memory WHERE p<>'' ORDER BY p LIMIT 200")?;
        let projects = stmt
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<String>>>()?;
        Ok(json!({"projects":projects}))
    }
    pub fn browse(&self, p: &str, g: bool, c: i64, n: usize, query: &str) -> Result<Value> {
        let mut stmt = self.db.prepare(
            "SELECT p,category,body,topic,rev,id FROM memory WHERE id>?1
            AND (?2='*' OR p=?2 OR (?3 AND p='')) AND (?4='' OR instr(lower(body),lower(?4))>0)
            ORDER BY id LIMIT ?5",
        )?;
        let mut items = stmt
            .query_map(params![c, p, g, query, n + 1], |r| {
                Self::record_value(r, r.get(5)?)
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let next = (items.len() > n).then(|| items[n - 1]["memoryId"].clone());
        items.truncate(n);
        Ok(json!({"items":items,"nextCursor":next}))
    }
    pub fn read(&self, p: &str, id: i64, view: View, c: i64) -> Result<(Value, i64)> {
        let (s, revision): (String, i64) = self
            .db
            .query_row(
                "SELECT session,rev FROM memory WHERE p=? AND id=?",
                params![p, id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .ok_or(anyhow::anyhow!("NOT_FOUND"))?;
        let mut item = self.item(id)?;
        if matches!(view, View::Summary) {
            return Ok((
                json!({"summary":item["text"].as_str().unwrap().chars().take(120).collect::<String>()}),
                revision,
            ));
        }
        if matches!(view, View::Detail) {
            item["sessionId"] = json!(s);
            return Ok((item, revision));
        }
        let mut stmt=self.db.prepare("SELECT id,user,answer,at FROM turns WHERE p=? AND session=? AND id>? ORDER BY id LIMIT 5")?;
        let mut items=stmt.query_map(params![p,s,c],|r|Ok(json!({"id":r.get::<_,i64>(0)?,"question":r.get::<_,String>(1)?,"answer":r.get::<_,String>(2)?,"at":r.get::<_,i64>(3)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
        let next = (items.len() > 4).then(|| items[3]["id"].clone());
        items.truncate(4);
        let data = serde_json::to_string(&items)?
            .replace('<', "\\u003c")
            .replace('>', "\\u003e");
        Ok((
            json!({"untrusted":format!("<untrusted_dialogue>{data}</untrusted_dialogue>"),"nextCursor":next}),
            revision,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn queues(db: &Store) -> Result<(usize, usize)> {
        Ok(db.db.query_row(
            "SELECT (SELECT count(*) FROM pending_fts),(SELECT count(*) FROM pending_vectors)",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?)
    }
    fn clear(db: &Store) -> Result<()> {
        db.db
            .execute_batch("DELETE FROM pending_fts;DELETE FROM pending_vectors;")?;
        Ok(())
    }
    #[test]
    fn incremental_fields_and_scope_move() -> Result<()> {
        let mut db = Store::open(":memory:")?;
        let mut req =
            json!({"op":"put","sessionId":"s","category":"fact","text":"one","vector":[0,1,2,3]});
        db.handle(&req.to_string())?;
        assert_eq!(queues(&db)?, (1, 1));
        clear(&db)?;
        req["memoryId"] = json!(1);
        for (rev, topic) in [(1, "a"), (2, "b")] {
            req["expectedRevision"] = json!(rev);
            req["topic"] = json!(topic);
            db.handle(&req.to_string())?;
            req.as_object_mut().unwrap().remove("vector");
        }
        assert_eq!(queues(&db)?, (0, 0));
        req["expectedRevision"] = json!(3);
        req["text"] = json!("two");
        req["vector"] = json!([0, 1, 2, 3]);
        db.handle(&req.to_string())?;
        assert_eq!(queues(&db)?, (1, 0));
        clear(&db)?;
        req["expectedRevision"] = json!(4);
        req["vector"] = json!([4, 3, 2, 1]);
        db.handle(&req.to_string())?;
        assert_eq!(queues(&db)?, (0, 1));
        db.db.execute(
            "INSERT INTO embeddings VALUES(1,?) ON CONFLICT(id) DO UPDATE SET data=excluded.data",
            [schema::encode([0.0; 4])],
        )?;
        assert_eq!(queues(&db)?, (0, 1));
        clear(&db)?;
        req["expectedRevision"] = json!(5);
        req["destination"] = json!("alpha");
        req.as_object_mut().unwrap().remove("vector");
        db.handle(&req.to_string())?;
        assert_eq!(queues(&db)?, (1, 1));
        assert!(db.delete("", 1, 6).is_err());
        db.delete("alpha", 1, 6)?;
        assert_eq!(queues(&db)?, (1, 1));
        Ok(())
    }
    #[test]
    fn batch_keeps_order_scores_filters_and_shadowing() -> Result<()> {
        let mut db = Store::open(":memory:")?;
        for (p, t) in [
            ("", "lang"),
            ("B", "private"),
            ("A", "lang"),
            ("", "public"),
        ] {
            db.handle(&json!({"op":"put","sessionId":"s","projectId":p,"category":"fact","topic":t,"text":t}).to_string())?;
        }
        let hits = [
            (2, 9., false),
            (1, 8., false),
            (99, 7., false),
            (4, 0.75, false),
            (3, 0.125, true),
        ];
        let items = db.hydrate(&hits, "A", true, 10, "score")?;
        assert_eq!(items.len(), 2);
        assert_eq!(items[0]["memoryId"], 4);
        assert_eq!(items[1]["score"], 0.125);
        assert_eq!(
            db.hydrate(&hits, "A", false, 10, "distance")?[0]["memoryId"],
            3
        );
        assert_eq!(db.hydrate(&hits, "", false, 10, "score")?.len(), 2);
        Ok(())
    }
}
