use super::*;
use rusqlite::params;
use std::fs::File;

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", deny_unknown_fields)]
enum Management {
    Overview {
        cursor: usize,
    },
    List {
        project: Option<String>,
        category: Option<String>,
        query: String,
        cursor: i64,
    },
    Sessions {
        project: String,
        cursor: usize,
    },
    Turns {
        project: String,
        session: String,
        cursor: i64,
    },
    Export,
    Preview,
    Restore {
        digest: String,
    },
}

fn page(mut items: Vec<Value>, limit: usize, cursor: impl FnOnce(&Value) -> Value) -> Value {
    let next = (items.len() > limit).then(|| cursor(&items[limit - 1]));
    items.truncate(limit);
    json!({"items":items,"nextCursor":next})
}
fn valid_project(p: &str) -> bool {
    p.is_empty() || key(p)
}
impl Store {
    pub fn manage(&mut self, raw: &str, file: Option<File>) -> Result<Value> {
        let request: Management =
            serde_json::from_str(raw).map_err(|_| anyhow::anyhow!("INVALID"))?;
        let file = || file.ok_or(anyhow::anyhow!("INVALID"));
        match request {
            Management::Export => backup::export(&self.db, file()?),
            Management::Preview => Ok(backup::Snapshot::read(file()?)?.preview()),
            Management::Restore { digest } => backup::Snapshot::read(file()?)?.merge(self, &digest),
            Management::Overview { cursor } => self.distribution(cursor),
            Management::List {
                project,
                category,
                query,
                cursor,
            } => {
                ensure!(
                    project.as_deref().is_none_or(valid_project)
                        && category
                            .as_deref()
                            .is_none_or(|c| matches!(c, "instruction" | "fact"))
                        && (query.is_empty() || valid(&query, 512))
                        && cursor >= 0,
                    "INVALID"
                );
                self.list(project, category, &query, cursor)
            }
            Management::Sessions { project, cursor } => {
                ensure!(valid_project(&project), "INVALID");
                self.sessions(&project, cursor)
            }
            Management::Turns {
                project,
                session,
                cursor,
            } => {
                ensure!(
                    valid_project(&project) && key(&session) && cursor >= 0,
                    "INVALID"
                );
                self.turns(&project, &session, cursor)
            }
        }
    }

    fn distribution(&self, cursor: usize) -> Result<Value> {
        let mut stmt = self.db.prepare(
            "SELECT p,sum(facts),sum(rules),sum(turns) FROM (
                SELECT p,count(*) FILTER(WHERE category='fact') facts,
                    count(*) FILTER(WHERE category='instruction') rules,0 turns FROM memory GROUP BY p
                UNION ALL SELECT p,0,0,count(*) FROM turns GROUP BY p
            ) GROUP BY p ORDER BY p LIMIT 101 OFFSET ?",
        )?;
        let rows = stmt
            .query_map([cursor], |row| {
                Ok(json!({
                    "project":row.get::<_,String>(0)?,
                    "facts":row.get::<_,i64>(1)?,
                    "rules":row.get::<_,i64>(2)?,
                    "turns":row.get::<_,i64>(3)?
                }))
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut result = page(rows, 100, |_| json!(cursor + 100));
        result["totals"]=self.db.query_row(
            "SELECT (SELECT count(*) FROM (SELECT p FROM memory WHERE p<>'' UNION SELECT p FROM turns WHERE p<>'')),
             count(*) FILTER(WHERE category='fact'),count(*) FILTER(WHERE category='instruction'),
             (SELECT count(*) FROM turns) FROM memory",[],|row|Ok(json!({
                 "projects":row.get::<_,i64>(0)?,"facts":row.get::<_,i64>(1)?,
                 "rules":row.get::<_,i64>(2)?,"turns":row.get::<_,i64>(3)?
             })))?;
        Ok(result)
    }

    fn list(
        &self,
        project: Option<String>,
        category: Option<String>,
        query: &str,
        cursor: i64,
    ) -> Result<Value> {
        let mut stmt = self.db.prepare(
            "SELECT id,p,category,body,topic,session,rev FROM memory
             WHERE id>?1 AND (?2 IS NULL OR p=?2) AND (?3 IS NULL OR category=?3)
             AND instr(lower(body),lower(?4))>0 ORDER BY id LIMIT 11",
        )?;
        let rows = stmt
            .query_map(params![cursor, project, category, query], |row| {
                Ok(json!({
                    "memoryId": row.get::<_,i64>(0)?,
                    "projectId":row.get::<_,String>(1)?,
                    "category":row.get::<_,String>(2)?,
                    "text":row.get::<_,String>(3)?,
                    "topic":row.get::<_,String>(4)?,
                    "sessionId":row.get::<_,String>(5)?,
                    "revision":row.get::<_,i64>(6)?
                }))
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(page(rows, 10, |last| last["memoryId"].clone()))
    }

    fn sessions(&self, project: &str, cursor: usize) -> Result<Value> {
        let mut stmt = self.db.prepare(
            "SELECT session,count(*) FROM turns WHERE p=? GROUP BY session
             ORDER BY max(at) DESC,session LIMIT 101 OFFSET ?",
        )?;
        let rows = stmt
            .query_map(params![project, cursor], |row| {
                Ok(json!({"session":row.get::<_,String>(0)?,"count":row.get::<_,i64>(1)?}))
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(page(rows, 100, |_| json!(cursor + 100)))
    }

    fn turns(&self, project: &str, session: &str, cursor: i64) -> Result<Value> {
        let mut stmt = self.db.prepare(
            "SELECT id,user,answer,at FROM turns WHERE p=? AND session=? AND id>? ORDER BY id LIMIT 4",
        )?;
        let rows = stmt
            .query_map(params![project, session, cursor], |row| {
                Ok(json!({
                    "id":row.get::<_,i64>(0)?,
                    "user":row.get::<_,String>(1)?,
                    "answer":row.get::<_,String>(2)?,
                    "at":row.get::<_,i64>(3)?
                }))
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(page(rows, 3, |last| last["id"].clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn projects_include_turns_only_and_pages_respect_filters() -> Result<()> {
        let mut db = Store::open(":memory:")?;
        db.record("b", "s", "question", "answer", None)?;
        for i in 0..11 {
            db.handle(&json!({"op":"put","sessionId":"s","projectId":"a","category":"fact","text":format!("Git%{i}")}).to_string())?;
        }
        db.handle(r#"{"op":"put","sessionId":"s","category":"instruction","text":"Git%"}"#)?;
        let overview = r#"{"op":"overview","cursor":0}"#;
        assert!(db.handle(overview).is_err());
        let rows = db.manage(overview, None)?;
        assert_eq!(
            rows["totals"],
            json!({"projects":2,"facts":11,"rules":1,"turns":1})
        );
        assert_eq!(rows["items"][0]["rules"], 1);
        assert_eq!(rows["items"][1]["facts"], 11);
        assert_eq!(rows["items"][2]["turns"], 1);
        let list = |cursor| {
            json!({"op":"list","cursor":cursor,"category":"fact","query":"git%"}).to_string()
        };
        let result = db.manage(&list(0), None)?;
        assert_eq!(result["nextCursor"], 10);
        assert_eq!(
            db.manage(&list(10), None)?["items"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert!(db.manage(&list(-1), None).is_err());
        assert_eq!(
            db.manage(
                r#"{"op":"turns","project":"a","session":"s","cursor":0}"#,
                None
            )?["items"],
            json!([])
        );
        assert_eq!(
            db.manage(
                r#"{"op":"turns","project":"b","session":"s","cursor":0}"#,
                None
            )?["items"][0]["user"],
            "question"
        );
        Ok(())
    }
}
