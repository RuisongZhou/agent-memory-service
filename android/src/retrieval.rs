use super::*;
use memory_rules::util::hex_hash;
use rusqlite::{params, OptionalExtension};
use zvec_core::{
    engine::fts::{tokenize_with, FtsIndex},
    model::Doc,
};

// Partition before scoring so unrelated projects cannot change IDF or consume slots.
impl Store {
    fn lexical(
        &mut self,
        q: &str,
        scopes: Vec<String>,
        current: &str,
    ) -> Result<Vec<(i64, f64, bool)>> {
        let terms = tokenize_with(q, "jieba");
        let mut hits = vec![];
        for scope in scopes {
            if !self.indexes.contains_key(&scope) {
                let idx = self.load_index(&scope)?;
                if self.indexes.len() >= 4 {
                    self.indexes.clear()
                }
                self.indexes.insert(scope.clone(), idx);
            }
            let idx = &self.indexes[&scope];
            let local = scope == current && !current.is_empty();
            for id in idx.posting_candidates(&terms, false) {
                let score = idx.bm25_score(&id, &terms, false) * if local { 1.2 } else { 1.0 };
                hits.push((id.parse::<i64>()?, score, local));
            }
        }
        Ok(hits)
    }
    fn load_index(&self, p: &str) -> Result<FtsIndex> {
        if let Some((hash, data)) = self
            .db
            .query_row("SELECT checksum,data FROM derived WHERE p=?", [p], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?))
            })
            .optional()?
        {
            if hash == checksum(&data) {
                if let Ok(index) = serde_json::from_slice(&data) {
                    return Ok(index);
                }
            }
        }
        let mut stmt = self
            .db
            .prepare("SELECT id,body FROM memory WHERE p=? AND category='fact' ORDER BY id")?;
        let docs = stmt
            .query_map([p], |r| {
                Ok(Doc::new(
                    r.get::<_, i64>(0)?.to_string(),
                    None,
                    Default::default(),
                    [("body".into(), Value::String(r.get(1)?))].into(),
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let index = FtsIndex::build(&docs, "body", "jieba");
        let data = serde_json::to_vec(&index)?;
        self.db.execute(
            "INSERT OR REPLACE INTO derived VALUES(?,?,?)",
            params![p, checksum(&data), data],
        )?;
        Ok(index)
    }
    pub fn search(&mut self, q: &str, p: &str, g: bool, current: &str, n: usize) -> Result<Value> {
        let scopes = if p == "*" {
            self.db
                .prepare("SELECT DISTINCT p FROM memory WHERE category='fact'")?
                .query_map([], |r| r.get(0))?
                .collect::<rusqlite::Result<Vec<String>>>()?
        } else if g && !p.is_empty() {
            vec![p.into(), String::new()]
        } else {
            vec![p.into()]
        };
        #[cfg(native_zvec)]
        let primary = self.native_hits(q, &scopes, current, n);
        #[cfg(not(native_zvec))]
        let primary: Result<Vec<(i64, f64, bool)>> = Err(anyhow::anyhow!("not linked"));
        let (mode, mut hits) = match primary {
            Ok(hits) => ("zvec_jieba_bm25", hits),
            Err(_) => ("jieba_bm25", self.lexical(q, scopes, current)?),
        };
        hits.sort_by(|a, b| b.1.total_cmp(&a.1).then(b.0.cmp(&a.0)));
        if let Some(i) = hits.iter().position(|h| h.2) {
            hits[..=i].rotate_right(1)
        }
        let mut items = vec![];
        for (id, score, _) in hits {
            let mut item = self.item(id)?;
            if g && !current.is_empty()
                && item["projectId"] == ""
                && item["topic"] != ""
                && self.db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM memory WHERE p=? AND category='fact' AND topic=?)",
                    params![current, item["topic"].as_str().unwrap()],
                    |r| r.get::<_, bool>(0),
                )?
            {
                continue;
            }
            item["score"] = json!(score);
            items.push(item);
            if items.len() == n {
                break;
            }
        }
        Ok(json!({"items":items,"mode":mode}))
    }
}
fn checksum(data: &[u8]) -> String {
    hex_hash(&format!("jieba-v1:{}", String::from_utf8_lossy(data)))
}
