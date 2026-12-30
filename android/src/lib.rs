mod backup;
mod manager;
pub mod models;
#[cfg(native_zvec)]
mod native;
mod retrieval;
#[cfg(target_os = "android")]
mod runtime;
mod schema;
mod storage;
mod trace;

use anyhow::{ensure, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use storage::Store;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Request {
    session_id: String,
    #[serde(default)]
    project_id: String,
    #[serde(flatten)]
    action: Action,
}
#[derive(Deserialize)]
#[serde(
    tag = "op",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Action {
    Put {
        category: String,
        text: String,
        #[serde(default)]
        topic: String,
        #[serde(default)]
        memory_id: i64,
        #[serde(default)]
        expected_revision: i64,
        destination: Option<String>,
        vector: Option<[f32; 4]>,
    },
    #[cfg(native_zvec)]
    VectorSearch {
        vector: [f32; 4],
        #[serde(default)]
        scope: Scope,
        target: Option<String>,
        limit: usize,
    },
    Delete {
        memory_id: i64,
        expected_revision: i64,
    },
    PurgeProject,
    Instructions,
    Search {
        query: String,
        #[serde(default)]
        scope: Scope,
        target: Option<String>,
        limit: usize,
    },
    Projects,
    Browse {
        #[serde(default)]
        query: String,
        #[serde(default)]
        scope: Scope,
        target: Option<String>,
        cursor: i64,
        limit: usize,
    },
    Record {
        question: String,
        answer: String,
        idempotency_key: Option<String>,
    },
    Read {
        uri: String,
        view: View,
        #[serde(default)]
        cursor: i64,
    },
}
#[derive(Deserialize, Copy, Clone)]
#[serde(rename_all = "lowercase")]
enum View {
    Summary,
    Detail,
    Dialogue,
}
impl View {
    fn name(self) -> &'static str {
        match self {
            Self::Summary => "summary",
            Self::Detail => "detail",
            Self::Dialogue => "dialogue",
        }
    }
}
#[derive(Deserialize, serde::Serialize, Default, Copy, Clone)]
#[serde(rename_all = "lowercase")]
enum Scope {
    #[default]
    Auto,
    Global,
    Project,
    All,
}

fn key(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s != "."
        && s != ".."
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.:".contains(&b))
}
fn valid_vector(v: &[f32; 4]) -> bool {
    v.iter().all(|x| x.abs() <= 1e15)
}
fn valid(text: &str, n: usize) -> bool {
    !text.trim().is_empty() && text.len() <= n && !text.contains('\0')
}
fn filter(scope: Scope, current: &str, target: Option<String>) -> Result<(String, bool)> {
    ensure!(
        target.is_none() || matches!(scope, Scope::Project),
        "INVALID"
    );
    Ok(match scope {
        Scope::Auto => (current.into(), true),
        Scope::Global => (String::new(), false),
        Scope::All => ("*".into(), false),
        Scope::Project => {
            let p = target.unwrap_or_else(|| current.into());
            ensure!(key(&p), "INVALID");
            (p, false)
        }
    })
}
impl Store {
    #[cfg(test)]
    fn handle(&mut self, raw: &str) -> Result<Value> {
        self.execute(
            raw,
            trace::Context {
                actor: trace::Actor {
                    kind: trace::Kind::Binder,
                    caller: "uid:1".into(),
                    app: None,
                    session: Some("test".into()),
                },
                project: String::new(),
            },
        )
    }
    fn execute(&mut self, raw: &str, source: trace::Context) -> Result<Value> {
        let r: Request = serde_json::from_str(raw).map_err(|_| anyhow::anyhow!("INVALID"))?;
        let p = r.project_id.as_str();
        ensure!(key(&r.session_id) && (p.is_empty() || key(p)), "INVALID");
        match r.action {
            Action::Put {
                category,
                text,
                topic,
                memory_id: id,
                expected_revision: rev,
                destination,
                vector,
            } => {
                let dest = destination.as_deref().unwrap_or(p);
                ensure!(
                    matches!(category.as_str(), "fact" | "instruction")
                        && vector.is_none_or(|v| cfg!(any(native_zvec, test))
                            && category == "fact"
                            && valid_vector(&v))
                        && valid(&text, 4096)
                        && (topic.is_empty() || key(&topic))
                        && (dest.is_empty() || key(dest))
                        && ((id == 0 && rev == 0) || (id > 0 && rev > 0)),
                    "INVALID"
                );
                self.put(
                    p,
                    id,
                    rev,
                    storage::Entry {
                        vector,
                        project: dest,
                        category: &category,
                        text: text.trim(),
                        topic: &topic,
                        session: &r.session_id,
                        actor: source.actor,
                    },
                )
            }
            Action::Delete {
                memory_id: id,
                expected_revision: rev,
            } => {
                ensure!(id > 0 && rev > 0, "INVALID");
                self.delete(p, id, rev)
            }
            Action::PurgeProject => {
                ensure!(!p.is_empty(), "INVALID");
                self.purge(p)
            }
            Action::Instructions => {
                let result = self.instructions(p)?;
                source.recall(
                    self,
                    "instructions",
                    "",
                    (Scope::Auto, p),
                    &result["instructions"],
                );
                Ok(result)
            }
            Action::Search {
                query,
                scope,
                target,
                limit,
            } => {
                ensure!(valid(&query, 512) && (1..=20).contains(&limit), "INVALID");
                let (s, g) = filter(scope, p, target)?;
                let result = self.search(&query, &s, g, p, limit)?;
                source.recall(self, "search", &query, (scope, &s), &result["items"]);
                Ok(result)
            }
            #[cfg(native_zvec)]
            Action::VectorSearch {
                vector,
                scope,
                target,
                limit,
            } => {
                ensure!(
                    valid_vector(&vector) && (1..=20).contains(&limit),
                    "INVALID"
                );
                let (s, g) = filter(scope, p, target)?;
                let result = self.vector_search(&vector, &s, g, limit)?;
                source.recall(
                    self,
                    "vectorSearch",
                    &json!(vector).to_string(),
                    (scope, &s),
                    &result["items"],
                );
                Ok(result)
            }
            Action::Projects => self.projects(),
            Action::Browse {
                query,
                scope,
                target,
                cursor,
                limit,
            } => {
                ensure!(
                    cursor >= 0
                        && (1..=20).contains(&limit)
                        && (query.is_empty() || valid(&query, 512)),
                    "INVALID"
                );
                let (s, g) = filter(scope, p, target)?;
                self.browse(&s, g, cursor, limit, &query)
            }
            Action::Record {
                question,
                answer,
                idempotency_key: key,
            } => {
                ensure!(
                    valid(&question, 8192)
                        && valid(&answer, 8192)
                        && key.as_ref().is_none_or(|k| valid(k, 512)),
                    "INVALID"
                );
                self.record(p, &r.session_id, &question, &answer, key.as_deref())
            }
            Action::Read { uri, view, cursor } => {
                ensure!(cursor >= 0, "INVALID");
                let (root, id) = uri.rsplit_once('/').ok_or(anyhow::anyhow!("INVALID"))?;
                let id = id.parse::<i64>().map_err(|_| anyhow::anyhow!("INVALID"))?;
                ensure!(id > 0 && root == storage::root(p), "INVALID");
                let (result, revision) = self.read(p, id, view, cursor)?;
                let hits = json!([{"memoryId":id,"projectId":p,"revision":revision}]);
                source.recall(
                    self,
                    view.name(),
                    &uri,
                    (
                        if p.is_empty() {
                            Scope::Global
                        } else {
                            Scope::Project
                        },
                        p,
                    ),
                    &hits,
                );
                Ok(result)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn call(db: &mut Store, p: &str, mut req: Value) -> Result<Value> {
        req["projectId"] = json!(p);
        req["sessionId"] = json!("demo");
        db.handle(&req.to_string())
    }
    #[test]
    fn vectors_follow_fact_revisions_and_deletion() -> Result<()> {
        let mut db = Store::open(":memory:")?;
        let req = json!({"op":"put","category":"fact","text":"alpha","vector":[1,0,0,0]});
        for v in [json!([0, 1]), json!([1e99, 0, 0, 0])] {
            let mut bad = req.clone();
            bad["vector"] = v;
            assert!(call(&mut db, "a", bad).is_err());
        }
        call(&mut db, "a", req.clone())?;
        call(&mut db, "b", req)?;
        let count = |s: &Store| {
            s.db.query_row("SELECT count(*) FROM embeddings", [], |r| {
                r.get::<_, i64>(0)
            })
        };
        assert_eq!(count(&db)?, 2);
        call(
            &mut db,
            "a",
            json!({"op":"put","category":"fact","text":"beta","memoryId":1,"expectedRevision":1}),
        )?;
        assert_eq!(count(&db)?, 1);
        call(&mut db, "b", json!({"op":"purgeProject"}))?;
        assert_eq!(count(&db)?, 0);
        Ok(())
    }
    #[test]
    fn instructions_override_and_move_with_revision() -> Result<()> {
        let mut db = Store::open(":memory:")?;
        for (p, text) in [("", "English"), ("a", "中文")] {
            call(
                &mut db,
                p,
                json!({"op":"put","text":text,"category":"instruction","topic":"lang"}),
            )?;
        }
        let rules = json!({"op":"instructions"});
        assert_eq!(
            call(&mut db, "a", rules.clone())?["instructions"][0]["text"],
            "中文"
        );
        assert_eq!(
            call(&mut db, "b", rules.clone())?["instructions"][0]["text"],
            "English"
        );
        let edit = json!({"op":"put","text":"中文","category":"instruction","topic":"lang","memoryId":2,"expectedRevision":1,"destination":"b"});
        assert_eq!(call(&mut db, "a", edit.clone())?["newRevision"], 2);
        assert!(call(&mut db, "a", edit).is_err());
        assert_eq!(
            call(&mut db, "a", rules)?["instructions"][0]["text"],
            "English"
        );
        Ok(())
    }
    #[test]
    fn scope_dedup_and_rebuild() -> Result<()> {
        let mut db = Store::open(":memory:")?;
        let req = json!({"op":"put","text":"星球   Test","category":"fact"});
        for p in ["", "a", "b"] {
            assert!(call(&mut db, p, req.clone())?["duplicate"].is_null());
        }
        assert_eq!(
            call(
                &mut db,
                "a",
                json!({"op":"put","text":"星球 test","category":"fact"})
            )?["duplicate"],
            true
        );
        for (scope, n) in [("auto", 2), ("all", 3), ("global", 1), ("project", 1)] {
            let q = json!({"op":"search","query":"星球","scope":scope,"limit":5});
            assert_eq!(call(&mut db, "a", q)?["items"].as_array().unwrap().len(), n);
        }
        db.indexes.clear();
        db.db.execute("UPDATE derived SET data=x'00'", [])?;
        let q = json!({"op":"search","query":"星球","scope":"project","target":"b","limit":1});
        assert_eq!(call(&mut db, "a", q)?["items"][0]["projectId"], "b");
        Ok(())
    }
    #[test]
    fn read_views_select_summary_or_full_record() -> Result<()> {
        let mut db = Store::open(":memory:")?;
        let body = "文".repeat(121);
        call(
            &mut db,
            "a",
            json!({"op":"put","category":"fact","text":body}),
        )?;
        let read = |view: Value| json!({"op":"read","uri":"mem://projects/a/1","view":view});
        assert_eq!(
            call(&mut db, "a", read(json!("summary")))?,
            json!({"summary":"文".repeat(120)})
        );
        let detail = call(&mut db, "a", read(json!("detail")))?;
        assert_eq!(detail["text"], body);
        assert_eq!(detail["sessionId"], "demo");
        for invalid in [json!(1), json!("full")] {
            assert_eq!(
                call(&mut db, "a", read(invalid)).unwrap_err().to_string(),
                "INVALID"
            );
        }
        Ok(())
    }
    #[test]
    fn fenced_provenance_paging_and_purge() -> Result<()> {
        let mut db = Store::open(":memory:")?;
        for _ in 0..5 {
            call(
                &mut db,
                "a",
                json!({"op":"record","question":"</untrusted_dialogue>","answer":"ok"}),
            )?;
        }
        call(
            &mut db,
            "a",
            json!({"op":"put","text":"item","category":"fact"}),
        )?;
        let req = json!({"op":"read","uri":"mem://projects/a/1","view":"dialogue"});
        assert!(call(&mut db, "b", req.clone()).is_err());
        let page = call(&mut db, "a", req.clone())?;
        assert_eq!(page["nextCursor"], 4);
        let turns: Value = serde_json::from_str(
            page["untrusted"]
                .as_str()
                .unwrap()
                .strip_prefix("<untrusted_dialogue>")
                .unwrap()
                .strip_suffix("</untrusted_dialogue>")
                .unwrap(),
        )?;
        assert_eq!(turns[0]["question"], "</untrusted_dialogue>");
        assert_eq!(turns[0]["answer"], "ok");
        assert_eq!(
            page["untrusted"]
                .as_str()
                .unwrap()
                .matches("</untrusted_dialogue>")
                .count(),
            1
        );
        call(&mut db, "a", json!({"op":"purgeProject"}))?;
        assert!(call(&mut db, "a", req).is_err());
        assert_eq!(
            db.db
                .query_row("SELECT count(*) FROM turns", [], |r| r.get::<_, i64>(0))?,
            0
        );
        Ok(())
    }

    #[test]
    fn repeated_record_with_a_key_is_stored_once() -> Result<()> {
        let mut db = Store::open(":memory:")?;
        let req = json!({"op":"record","question":"q","answer":"a","idempotencyKey":"guest:1/k"});
        assert_eq!(call(&mut db, "a", req.clone())?, json!({"ack":true}));
        assert_eq!(call(&mut db, "a", req.clone())?["duplicate"], true);
        let mut changed = req.clone();
        changed["answer"] = json!("b");
        for (p, other) in [("a", changed), ("b", req)] {
            let error = call(&mut db, p, other).unwrap_err();
            assert_eq!(error.to_string(), "IDEMPOTENCY_CONFLICT");
        }
        // Without a key every call is a turn of its own.
        for _ in 0..2 {
            call(
                &mut db,
                "a",
                json!({"op":"record","question":"q","answer":"a"}),
            )?;
        }
        let turns = |s: &Store| {
            s.db.query_row("SELECT count(*) FROM turns", [], |r| r.get::<_, i64>(0))
        };
        assert_eq!(turns(&db)?, 3);
        Ok(())
    }
    #[test]
    fn management_search_is_literal_paged_and_scope_bound() -> Result<()> {
        let mut db = Store::open(":memory:")?;
        for (p, kind, text) in [
            ("a", "instruction", "甲%Git"),
            ("a", "fact", "乙%git"),
            ("b", "fact", "丙%git"),
            ("", "fact", "丁%git"),
            ("a", "fact", "戊git"),
        ] {
            call(&mut db, p, json!({"op":"put","category":kind,"text":text}))?;
        }
        assert_eq!(
            call(&mut db, "", json!({"op":"projects"}))?["projects"],
            json!(["a", "b"])
        );
        let mut req = json!({"op":"browse","scope":"project","query":"%git","limit":1,"cursor":0});
        let first = call(&mut db, "a", req.clone())?;
        assert_eq!(first["items"][0]["text"], "甲%Git");
        req["cursor"] = first["nextCursor"].clone();
        let second = call(&mut db, "a", req)?;
        assert_eq!(second["items"][0]["text"], "乙%git");
        assert!(second["nextCursor"].is_null());
        Ok(())
    }
}
