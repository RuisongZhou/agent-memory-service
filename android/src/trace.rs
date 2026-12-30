use super::*;
use rusqlite::{params, Connection};
use serde::Serialize;
use std::time::{SystemTime, UNIX_EPOCH};

pub const HISTORY: usize = 12;
const BATCH: usize = 32;
const RETENTION: i64 = 30 * 86_400_000;
const EVENTS: usize = 2000;

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

#[derive(Serialize, Deserialize, PartialEq, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Manager,
    Agent,
    Runtime,
    Binder,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Actor {
    pub kind: Kind,
    pub caller: String,
    pub session: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app: Option<App>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct App {
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    package_name: Option<String>,
    self_reported: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub imported: bool,
}

impl App {
    fn valid(&self, actor: &Actor) -> bool {
        let kind = actor.kind;
        (kind == Kind::Agent || (kind == Kind::Runtime && actor.caller.starts_with("android:")))
            && (self.self_reported || self.package_name.is_some())
            && (!self.self_reported || (kind == Kind::Agent && self.name.is_some()))
            && self.name.as_deref().is_none_or(|name| {
                !name.is_empty()
                    && name.trim() == name
                    && name.encode_utf16().count() <= 48
                    && !name.contains("  ")
                    && !name.contains(['\u{115f}', '\u{1160}', '\u{3164}', '\u{ffa0}'])
                    && name
                        .chars()
                        .all(|ch| ch.is_alphanumeric() || " ._-".contains(ch))
            })
            && self.package_name.as_deref().is_none_or(|package| {
                package.len() <= 255
                    && package.split('.').all(|part| {
                        part.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
                            && part
                                .bytes()
                                .all(|ch| ch.is_ascii_alphanumeric() || ch == b'_')
                    })
            })
    }
}

#[derive(Deserialize)]
pub struct Context {
    pub actor: Actor,
    pub project: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stamp {
    pub at: i64,
    pub actor: Actor,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Metadata {
    pub created: Option<Stamp>,
    pub modified: Option<Stamp>,
    pub restored: Option<i64>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Version {
    pub project: String,
    pub category: String,
    pub text: String,
    pub topic: String,
    pub revision: i64,
    pub session: String,
    pub modified: Option<Stamp>,
    pub restored: Option<i64>,
}

impl Stamp {
    pub fn mark_imported(&mut self) {
        if let Some(app) = &mut self.actor.app {
            app.imported = true;
        }
    }

    fn valid(&self) -> bool {
        (0..=8_640_000_000_000_000).contains(&self.at)
            && valid(&self.actor.caller, 512)
            && self
                .actor
                .app
                .as_ref()
                .is_none_or(|app| app.valid(&self.actor))
            && self.actor.session.as_deref().is_none_or(key)
            && match self.actor.kind {
                Kind::Manager | Kind::Binder => {
                    self.actor.session.is_some()
                        && self.actor.caller.strip_prefix("uid:").is_some_and(|id| {
                            id.parse::<u32>().is_ok_and(|num| num.to_string() == id)
                        })
                }
                Kind::Agent => {
                    self.actor.caller.starts_with("agent:") && self.actor.caller.len() > 6
                }
                Kind::Runtime => !self.actor.caller.starts_with("agent:"),
            }
    }
}
impl Metadata {
    pub fn has_app(&self) -> bool {
        self.created
            .iter()
            .chain(&self.modified)
            .any(|stamp| stamp.actor.app.is_some())
    }

    pub fn valid(&self) -> bool {
        (self.created.is_none() || self.modified.is_some())
            && self.created.as_ref().is_none_or(Stamp::valid)
            && self.modified.as_ref().is_none_or(Stamp::valid)
            && self
                .restored
                .is_none_or(|time| (0..=8_640_000_000_000_000).contains(&time))
    }
}
impl Version {
    pub fn has_app(&self) -> bool {
        self.modified
            .as_ref()
            .is_some_and(|stamp| stamp.actor.app.is_some())
    }

    pub fn valid(&self) -> bool {
        (self.project.is_empty() || key(&self.project))
            && key(&self.session)
            && (1..=storage::MAX_COUNTER).contains(&self.revision)
            && matches!(self.category.as_str(), "fact" | "instruction")
            && (self.topic.is_empty() || key(&self.topic))
            && valid(&self.text, 4096)
            && self.text.trim() == self.text
            && self.modified.as_ref().is_none_or(Stamp::valid)
            && self
                .restored
                .is_none_or(|time| (0..=8_640_000_000_000_000).contains(&time))
    }
}

pub fn archive(db: &Connection, id: i64) -> Result<()> {
    db.execute("INSERT INTO history(memory,p,snapshot) SELECT id,p,json_object('project',p,'category',category,'text',body,'topic',topic,'revision',rev,'session',session,'modified',json_extract(trace,'$.modified'),'restored',json_extract(trace,'$.restored')) FROM memory WHERE id=?",[id])?;
    db.execute("DELETE FROM history WHERE memory=?1 AND seq IN (SELECT seq FROM history WHERE memory=?1 ORDER BY seq DESC LIMIT -1 OFFSET ?2)",params![id,HISTORY])?;
    Ok(())
}

pub struct Event {
    at: i64,
    project: String,
    detail: Value,
}

impl Context {
    pub fn recall(
        self,
        store: &mut Store,
        operation: &str,
        query: &str,
        (scope, project): (Scope, &str),
        items: &Value,
    ) {
        if self.actor.kind == Kind::Manager {
            return;
        }
        let results: Vec<_> = items.as_array().into_iter().flatten().map(|row|json!({"id":row["memoryId"],"project":row["projectId"],"revision":row["revision"]})).collect();
        store.pending.push(Event{at:now(),project:self.project,detail:json!({"actor":self.actor,"operation":operation,"query":query,"scope":scope,"target":matches!(scope,Scope::Project).then_some(project),"results":results})});
        if store.pending.len() >= BATCH {
            let _ = store.flush_recalls();
        }
    }
}

impl Store {
    pub fn flush_recalls(&mut self) -> Result<()> {
        let pending = std::mem::take(&mut self.pending);
        let tx = self.db.transaction()?;
        for event in pending {
            tx.prepare_cached("INSERT INTO recalls(at,p,detail) VALUES(?,?,?)")?
                .execute(params![event.at, event.project, event.detail.to_string()])?;
            let event_id = tx.last_insert_rowid();
            for hit in event.detail["results"].as_array().into_iter().flatten() {
                tx.prepare_cached("INSERT INTO hits VALUES(?,?,?)")?
                    .execute(params![
                        event_id,
                        hit["id"].as_i64(),
                        hit["project"].as_str()
                    ])?;
            }
        }
        tx.execute("DELETE FROM recalls WHERE at<?", [now() - RETENTION])?;
        tx.execute("DELETE FROM recalls WHERE id <= (SELECT id FROM recalls ORDER BY id DESC LIMIT 1 OFFSET ?)",[EVENTS])?;
        tx.commit()?;
        Ok(())
    }

    pub fn clear_recalls(&mut self) -> Result<Value> {
        self.db.execute("DELETE FROM recalls", [])?;
        self.pending.clear();
        Ok(json!({"ack":true}))
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    fn context(kind: Kind) -> Context {
        Context {
            project: "atlas".into(),
            actor: Actor {
                kind,
                caller: if kind == Kind::Agent {
                    "agent:test"
                } else {
                    "uid:1"
                }
                .into(),
                session: Some("real-session".into()),
                app: None,
            },
        }
    }
    fn list(store: &mut Store) -> Result<Value> {
        store.manage(r#"{"op":"list","query":"","cursor":0,"recent":true}"#, None)
    }
    const ADD: &str = r#"{"op":"put","projectId":"atlas","sessionId":"saved","text":"alpha","category":"fact","topic":"sky"}"#;
    const SEARCH: &str =
        r#"{"op":"search","query":"alpha","projectId":"atlas","sessionId":"saved","limit":10}"#;
    const HISTORY_PAGE: &str = r#"{"op":"history","memory":1,"cursor":0}"#;
    const RECALLS: &str = r#"{"op":"recalls","cursor":0}"#;

    fn agent(caller: &str, name: &str) -> Context {
        let mut source = context(Kind::Agent);
        source.actor.caller = caller.into();
        source.actor.app = Some(App {
            name: Some(name.into()),
            package_name: Some("example.notes".into()),
            self_reported: true,
            imported: false,
        });
        source
    }

    #[test]
    fn snapshots_keep_each_name_and_filters_use_ids() -> Result<()> {
        let mut store = Store::open(":memory:")?;
        let first = "agent:a";
        let put = store.execute(ADD, agent(first, "Original"))?;
        let search = store.execute(SEARCH, agent(first, "Original"))?;
        let edit = r#"{"op":"put","projectId":"atlas","sessionId":"saved","category":"fact","memoryId":1,"expectedRevision":1,"text":"alpha edited"}"#;
        let update = store.execute(edit, agent(first, "Shared"))?;
        for reply in [put, search, update] {
            let text = reply.to_string();
            for field in ["Original", "Shared", "example.notes", "selfReported", first] {
                assert!(!text.contains(field));
            }
        }
        store.execute(SEARCH, agent(first, "Shared"))?;
        store.execute(&ADD.replace("alpha", "beta"), agent("agent:b", "Shared"))?;
        let sources = r#"{"op":"sources","project":"atlas","cursor":0}"#;
        let writers = store.manage(sources, None)?;
        assert_eq!(writers["items"].as_array().unwrap().len(), 2);
        assert_eq!(writers["items"][0]["caller"], first);
        assert_eq!(writers["items"][1]["caller"], "agent:b");
        assert_eq!(writers["items"][0]["app"], writers["items"][1]["app"]);
        assert_eq!(
            store.manage(&sources.replace("atlas", "other"), None)?["items"],
            json!([])
        );
        assert!(store.execute(sources, agent(first, "Shared")).is_err());
        let filtered = store.manage(
            r#"{"op":"list","query":"","source":"caller:agent:a","cursor":0}"#,
            None,
        )?;
        assert_eq!(filtered["items"].as_array().unwrap().len(), 1);
        let trace = &filtered["items"][0]["trace"];
        assert_eq!(trace["created"]["actor"]["app"]["name"], "Original");
        assert_eq!(trace["modified"]["actor"]["app"]["name"], "Shared");
        let history = store.manage(HISTORY_PAGE, None)?;
        assert_eq!(history["items"][0]["modified"], trace["created"]);
        let calls = store.manage(RECALLS, None)?;
        assert_eq!(calls["items"][1]["actor"], trace["created"]["actor"]);
        assert_eq!(calls["items"][0]["actor"], trace["modified"]["actor"]);
        Ok(())
    }

    #[test]
    fn source_pages_count_callers_instead_of_records_or_names() -> Result<()> {
        let mut store = Store::open(":memory:")?;
        for id in 0..101 {
            let caller = format!("agent:{id:03}");
            store.execute(&ADD.replace("alpha", &caller), agent(&caller, "Notes"))?;
        }
        store.execute(ADD, agent("agent:000", "Renamed"))?;
        let first = store.manage(r#"{"op":"sources","cursor":0}"#, None)?;
        assert_eq!(first["items"].as_array().unwrap().len(), 100);
        assert_eq!(first["items"][0]["app"]["name"], "Renamed");
        assert_eq!(first["nextCursor"], 100);
        let second = store.manage(r#"{"op":"sources","cursor":100}"#, None)?;
        assert_eq!(second["items"].as_array().unwrap().len(), 1);
        assert_eq!(second["items"][0]["caller"], "agent:100");
        assert!(second["nextCursor"].is_null());
        Ok(())
    }

    #[test]
    fn unnamed_writers_stay_unnamed_after_another_write() -> Result<()> {
        let mut store = Store::open(":memory:")?;
        store.execute(ADD, context(Kind::Agent))?;
        store.execute(&ADD.replace("alpha", "beta"), agent("agent:test", "Notes"))?;
        let sources = store.manage(r#"{"op":"sources","cursor":0}"#, None)?;
        assert_eq!(sources["items"].as_array().unwrap().len(), 1);
        assert_eq!(sources["items"][0]["app"]["name"], "Notes");
        let rows = list(&mut store)?;
        assert!(rows["items"][1]["trace"]["modified"]["actor"]
            .get("app")
            .is_none());
        Ok(())
    }

    #[test]
    fn writes_moves_and_old_rows_are_atomic() -> Result<()> {
        let mut store = Store::open(":memory:")?;
        store.db.execute("INSERT INTO memory(p,body,topic,session,category,rev,hash) VALUES('old','old body','','s','fact',7,'old')",[])?;
        store.execute(ADD, context(Kind::Agent))?;
        let rows = list(&mut store)?;
        let first = &rows["items"][0];
        assert_eq!(first["trace"]["created"]["actor"]["caller"], "agent:test");
        assert!(rows["items"][1]["trace"].is_null());
        assert_eq!(
            store.execute(ADD, context(Kind::Manager))?["duplicate"],
            true
        );
        assert_eq!(rows, list(&mut store)?);
        let moved = r#"{"op":"put","projectId":"old","destination":"atlas","sessionId":"s","text":"old body","memoryId":1,"expectedRevision":7,"category":"fact"}"#;
        store.execute(moved, context(Kind::Manager))?;
        assert!(store.execute(moved, context(Kind::Manager)).is_err());
        let history = store.manage(HISTORY_PAGE, None)?;
        assert_eq!(history["items"].as_array().unwrap().len(), 1);
        assert_eq!(history["items"][0]["project"], "old");
        assert_eq!(history["items"][0]["revision"], 7);
        assert!(history["items"][0]["modified"].is_null());
        let manager = store.manage(
            r#"{"op":"list","source":"manager","query":"","cursor":0}"#,
            None,
        )?;
        assert!(manager["items"][0]["trace"]["created"].is_null());
        assert_eq!(
            manager["items"][0]["trace"]["modified"]["actor"]["session"],
            "real-session"
        );
        store.purge("old")?;
        assert_eq!(store.manage(HISTORY_PAGE, None)?["items"], json!([]));
        for rev in 8..23 {
            store.execute(&json!({"op":"put","projectId":"atlas","sessionId":"s","category":"instruction","text":format!("v{rev}"),"memoryId":1,"expectedRevision":rev}).to_string(),context(Kind::Agent))?;
        }
        assert_eq!(
            store
                .db
                .query_row("SELECT count(*) FROM history", [], |r| r.get::<_, usize>(0))?,
            HISTORY
        );
        let versions = store.manage(HISTORY_PAGE, None)?;
        assert_eq!(versions["items"][0]["text"], "v21");
        assert_eq!(
            versions["items"][0]["modified"]["actor"]["caller"],
            "agent:test"
        );
        store.delete("atlas", 1, 23)?;
        assert_eq!(store.manage(HISTORY_PAGE, None)?["items"], json!([]));
        Ok(())
    }

    #[test]
    fn manager_debug_does_not_count_and_agent_sees_no_trace() -> Result<()> {
        let mut store = Store::open(":memory:")?;
        store.execute(ADD, context(Kind::Agent))?;
        store.execute(
            &ADD.replace("fact", "instruction").replace("alpha", "rule"),
            context(Kind::Agent),
        )?;
        let instructions = r#"{"op":"instructions","projectId":"atlas","sessionId":"s"}"#;
        for op in [SEARCH, instructions] {
            let pending = store.pending.len();
            let result = store.execute(op, context(Kind::Manager))?;
            assert_eq!(store.pending.len(), pending);
            assert_eq!(store.execute(op, context(Kind::Agent))?, result);
            assert!(!result.to_string().contains("agent:test"));
        }
        for view in ["summary", "detail", "dialogue"] {
            let read = json!({"op":"read","uri":"mem://projects/atlas/1","view":view,"projectId":"atlas","sessionId":"s"});
            let result = store.execute(&read.to_string(), context(Kind::Agent))?;
            assert!(result.get("trace").is_none());
        }
        assert!(store.execute(RECALLS, context(Kind::Agent)).is_err());
        let calls = store.manage(RECALLS, None)?;
        assert_eq!(calls["items"].as_array().unwrap().len(), 5);
        assert_eq!(calls["items"][4]["query"], "alpha");
        assert_eq!(calls["items"][0]["operation"], "dialogue");
        assert_eq!(calls["items"][1]["operation"], "detail");
        assert_eq!(calls["items"][2]["operation"], "summary");
        assert_eq!(calls["items"][2]["results"][0]["revision"], 1);
        assert_eq!(calls["items"][3]["results"][0]["id"], 2);
        let records = store.manage(r#"{"op":"list","query":"","cursor":0}"#, None)?;
        assert_eq!(records["items"][0]["returns"], 3);
        assert_eq!(records["items"][1]["returns"], 1);
        store.execute(SEARCH, context(Kind::Agent))?;
        store.delete("atlas", 1, 1)?;
        assert_eq!(
            store.manage(RECALLS, None)?["items"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        store.execute(SEARCH, context(Kind::Agent))?;
        store.purge("atlas")?;
        assert_eq!(store.manage(RECALLS, None)?["items"], json!([]));
        Ok(())
    }

    #[test]
    fn purge_matches_empty_target_and_clear_rejects_filters() -> Result<()> {
        let mut store = Store::open(":memory:")?;
        let search = r#"{"op":"search","projectId":"atlas","sessionId":"s","query":"private","limit":2,"scope":"project","target":"global"}"#;
        store.execute(search, context(Kind::Binder))?;
        store.flush_recalls()?;
        store.execute(SEARCH, context(Kind::Agent))?;
        for extra in [
            r#"{"op":"clearRecalls","project":"atlas"}"#,
            r#"{"op":"clearRecalls","cursor":0}"#,
        ] {
            assert_eq!(
                store.manage(extra, None).unwrap_err().to_string(),
                "INVALID"
            );
            assert_eq!(store.pending.len(), 1);
        }
        let page = store.manage(RECALLS, None)?;
        assert_eq!(page["items"][1]["target"], "global");
        assert_eq!(page["items"][1]["scope"], "project");
        store.purge("global")?;
        let after = store.manage(RECALLS, None)?;
        assert_eq!(after["items"], json!([page["items"][0]]));
        Ok(())
    }
    #[test]
    fn recent_page_survives_deletion_and_unknown_times() -> Result<()> {
        let mut store = Store::open(":memory:")?;
        for id in 1..=13 {
            store.handle(&ADD.replace("alpha", &format!("row{id}")))?;
        }
        store.db.execute(
            "UPDATE memory SET trace=CASE WHEN id>2 THEN json_set(trace,'$.modified.at',100) END",
            [],
        )?;
        let page = list(&mut store)?;
        assert_eq!(page["nextCursor"], 4);
        store.delete("atlas", 13, 1)?;
        store.handle(ADD)?;
        let next = store.manage(
            r#"{"op":"list","query":"","cursor":4,"before":100,"recent":true}"#,
            None,
        )?;
        let ids: Vec<_> = next["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["memoryId"].as_i64().unwrap())
            .collect();
        assert_eq!(ids, [3, 2, 1]);
        Ok(())
    }
    #[test]
    fn retention_clear_and_journal_failure() -> Result<()> {
        let mut store = Store::open(":memory:")?;
        store.execute(ADD, context(Kind::Agent))?;
        store.db.execute_batch(
            "CREATE TRIGGER fail BEFORE INSERT ON recalls BEGIN SELECT raise(ABORT,'full'); END;",
        )?;
        for _ in 0..BATCH {
            assert_eq!(
                store.execute(SEARCH, context(Kind::Agent))?["items"][0]["text"],
                "alpha"
            );
        }
        store.execute(SEARCH, context(Kind::Agent))?;
        assert_eq!(list(&mut store)?["items"][0]["returns"], 0);
        store.db.execute_batch("DROP TRIGGER fail;")?;
        assert_eq!(list(&mut store)?["items"][0]["returns"], 0);
        let hits = json!([{"memoryId":1,"projectId":"atlas"}]);
        for _ in 0..=EVENTS {
            context(Kind::Agent).recall(
                &mut store,
                "search",
                "alpha",
                (Scope::Auto, "atlas"),
                &hits,
            );
        }
        assert_eq!(list(&mut store)?["items"][0]["returns"], EVENTS);
        store.db.execute("UPDATE recalls SET at=0", [])?;
        assert_eq!(list(&mut store)?["items"][0]["returns"], 0);
        store.execute(SEARCH, context(Kind::Agent))?;
        store.manage(r#"{"op":"clearRecalls"}"#, None)?;
        assert_eq!(list(&mut store)?["items"][0]["returns"], 0);
        Ok(())
    }
}
