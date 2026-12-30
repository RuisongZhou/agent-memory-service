use super::*;
use memory_rules::util::hex_hash;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use storage::MAX_COUNTER;

const HEADER: &str = "MOSS-MEMORY/3";
const MAX_BYTES: usize = 32 * 1024 * 1024;
const MAX_ROWS: usize = 100_000;

fn watermark(db: &Connection) -> Result<i64> {
    Ok(db.query_row(
        "SELECT coalesce(max(seq),0) FROM sqlite_sequence WHERE name='memory'",
        [],
        |row| row.get(0),
    )?)
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Memory {
    id: i64,
    project: String,
    category: String,
    text: String,
    topic: String,
    session: String,
    revision: i64,
    vector: Option<[f32; 4]>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Turn {
    id: i64,
    project: String,
    session: String,
    user: String,
    answer: String,
    at: i64,
    request: Option<String>,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase", deny_unknown_fields)]
enum Record {
    Memory(Memory),
    Entry {
        memory: Memory,
        trace: trace::Metadata,
        history: Vec<trace::Version>,
    },
    Turn(Turn),
}

fn turn(row: &rusqlite::Row) -> rusqlite::Result<Turn> {
    Ok(Turn {
        id: row.get(0)?,
        project: row.get(1)?,
        session: row.get(2)?,
        user: row.get(3)?,
        answer: row.get(4)?,
        at: row.get(5)?,
        request: row.get(6)?,
    })
}
const TURNS: &str = "SELECT id,p,session,user,answer,at,request FROM turns";

pub fn export(db: &Connection, mut file: impl Write) -> Result<Value> {
    let high = watermark(db)?;
    let mut data = format!("{HEADER}\n{high}\n");
    let mut count = 0;
    let mut append = |record: Record| -> Result<()> {
        count += 1 + match &record {
            Record::Entry { history, .. } => history.len(),
            _ => 0,
        };
        data.push_str(&serde_json::to_string(&record)?);
        data.push('\n');
        ensure!(
            count <= MAX_ROWS && data.len() + 64 <= MAX_BYTES,
            "BACKUP_LIMIT"
        );
        Ok(())
    };
    let mut stmt = db.prepare(
        "SELECT m.id,p,category,body,topic,session,rev,e.data,trace FROM memory m
         LEFT JOIN embeddings e USING(id) ORDER BY m.id",
    )?;
    for row in stmt.query_map([], |row| {
        Ok((
            Memory {
                id: row.get(0)?,
                project: row.get(1)?,
                category: row.get(2)?,
                text: row.get(3)?,
                topic: row.get(4)?,
                session: row.get(5)?,
                revision: row.get(6)?,
                vector: row.get::<_, Option<[u8; 16]>>(7)?.map(schema::decode),
            },
            row.get::<_, Option<String>>(8)?,
        ))
    })? {
        let (memory, raw) = row?;
        let trace = raw
            .map(|raw| serde_json::from_str(&raw))
            .transpose()?
            .unwrap_or_default();
        let mut history = Vec::new();
        for version in db
            .prepare_cached("SELECT snapshot FROM history WHERE memory=? ORDER BY seq")?
            .query_map([memory.id], |row| row.get::<_, String>(0))?
        {
            history.push(serde_json::from_str(&version?)?);
        }
        append(Record::Entry {
            memory,
            trace,
            history,
        })?;
    }
    for row in db
        .prepare(&format!("{TURNS} ORDER BY id"))?
        .query_map([], turn)?
    {
        append(Record::Turn(row?))?;
    }
    file.write_all(data.as_bytes())?;
    file.write_all(hex_hash(&data).as_bytes())?;
    file.flush()?;
    Ok(json!({"exported":count}))
}

#[derive(PartialEq)]
enum SessionMatch {
    Identical,
    Conflict,
}

pub struct Snapshot {
    high: i64,
    memories: Vec<Memory>,
    legacy: bool,
    traces: Vec<(trace::Metadata, Vec<trace::Version>)>,
    turns: Vec<Turn>,
    digest: String,
    projects: usize,
}
impl Snapshot {
    pub fn read(file: impl Read) -> Result<Self> {
        let mut bytes = Vec::new();
        file.take((MAX_BYTES + 1) as u64).read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= MAX_BYTES, "BACKUP_LIMIT");
        let data = String::from_utf8(bytes).map_err(|_| anyhow::anyhow!("BACKUP_CORRUPT"))?;
        let (rows, digest) = data
            .rsplit_once('\n')
            .ok_or(anyhow::anyhow!("BACKUP_CORRUPT"))?;
        let mut lines = rows.split('\n');
        let (legacy, supports_apps) = match lines.next() {
            Some("MOSS-MEMORY/1") => (true, false),
            Some("MOSS-MEMORY/2") => (false, false),
            Some(HEADER) => (false, true),
            _ => anyhow::bail!("BACKUP_VERSION"),
        };
        ensure!(digest == hex_hash(&data[..=rows.len()]), "BACKUP_CORRUPT");
        let high = lines
            .next()
            .and_then(|line| line.parse::<i64>().ok())
            .ok_or(anyhow::anyhow!("BACKUP_FORMAT"))?;
        ensure!((0..=MAX_COUNTER).contains(&high), "BACKUP_LIMIT");
        let mut projects = HashSet::new();
        let mut bodies = HashSet::new();
        let mut requests = HashSet::new();
        let mut memories = Vec::new();
        let mut traces = Vec::new();
        let mut versions = 0;
        let mut turns = Vec::new();
        let (mut last_memory, mut last_turn) = (0, 0);
        for (index, line) in lines.enumerate() {
            ensure!(index + versions < MAX_ROWS, "BACKUP_LIMIT");
            let record: Record =
                serde_json::from_str(line).map_err(|_| anyhow::anyhow!("BACKUP_FORMAT"))?;
            let record = match record {
                Record::Entry {
                    memory,
                    trace,
                    history,
                } if !legacy => {
                    versions += history.len();
                    ensure!(
                        index + versions < MAX_ROWS && history.len() <= trace::HISTORY,
                        "BACKUP_LIMIT"
                    );
                    ensure!(
                        trace.valid() && (supports_apps || !trace.has_app()),
                        "BACKUP_FORMAT"
                    );
                    let mut previous = 0;
                    for version in &history {
                        ensure!(
                            version.valid()
                                && (supports_apps || !version.has_app())
                                && previous < version.revision
                                && version.revision < memory.revision,
                            "BACKUP_FORMAT"
                        );
                        previous = version.revision;
                        if !version.project.is_empty() {
                            projects.insert(version.project.clone());
                        }
                    }
                    traces.push((trace, history));
                    Record::Memory(memory)
                }
                Record::Memory(_) if legacy => {
                    traces.push(Default::default());
                    record
                }
                Record::Turn(_) => record,
                _ => anyhow::bail!("BACKUP_FORMAT"),
            };
            let (project, session) = match &record {
                Record::Entry { .. } => unreachable!(),
                Record::Memory(m) => (&m.project, &m.session),
                Record::Turn(t) => (&t.project, &t.session),
            };
            ensure!(
                (project.is_empty() || key(project)) && key(session),
                "BACKUP_FORMAT"
            );
            if !project.is_empty() {
                projects.insert(project.clone());
            }
            match record {
                Record::Entry { .. } => unreachable!(),
                Record::Memory(m) => {
                    ensure!(
                        m.id > last_memory
                            && m.id <= high
                            && last_turn == 0
                            && (1..=MAX_COUNTER).contains(&m.revision)
                            && matches!(m.category.as_str(), "fact" | "instruction")
                            && (m.topic.is_empty() || key(&m.topic))
                            && valid(&m.text, 4096)
                            && m.text.trim() == m.text
                            && m.vector
                                .is_none_or(|v| m.category == "fact" && valid_vector(&v))
                            && bodies.insert((m.project.clone(), storage::body_hash(&m.text))),
                        "BACKUP_FORMAT"
                    );
                    last_memory = m.id;
                    memories.push(m);
                }
                Record::Turn(t) => {
                    ensure!(
                        t.id > last_turn
                            && (0..=253402300799).contains(&t.at)
                            && valid(&t.user, 8192)
                            && valid(&t.answer, 8192)
                            && t.request
                                .as_ref()
                                .is_none_or(|k| valid(k, 512) && requests.insert(k.clone())),
                        "BACKUP_FORMAT"
                    );
                    last_turn = t.id;
                    turns.push(t);
                }
            }
        }
        Ok(Self {
            high,
            memories,
            legacy,
            traces,
            turns,
            digest: digest.into(),
            projects: projects.len(),
        })
    }
    pub fn preview(&self) -> Value {
        json!({"memories":self.memories.len(),"versions":self.traces.iter().map(|(_,versions)|versions.len()).sum::<usize>(),"turns":self.turns.len(),"projects":self.projects,"digest":self.digest})
    }
    pub fn merge(self, store: &mut Store, digest: &str) -> Result<Value> {
        ensure!(self.digest == digest, "BACKUP_CHANGED");
        let tx = store.db.transaction()?;
        let total = self.memories.len() + self.turns.len();
        let mut added = 0;
        let mut conflicts = 0;
        let sessions = self.compare_sessions(&tx)?;
        let local_high = watermark(&tx)?;
        let mut next_id = local_high.max(self.high);
        let mut additions = Vec::new();
        let mut topics = HashSet::new();
        for row in tx
            .prepare("SELECT p,category,topic FROM memory WHERE topic<>''")?
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })?
        {
            topics.insert(row?);
        }
        for (m, metadata) in self.memories.into_iter().zip(self.traces) {
            let hash = storage::body_hash(&m.text);
            let existing: Option<bool> = tx
                .prepare_cached(
                    "SELECT category=?3 AND topic=?4 FROM memory WHERE p=?1 AND hash=?2",
                )?
                .query_row(params![m.project, hash, m.category, m.topic], |row| {
                    row.get(0)
                })
                .optional()?;
            if let Some(same) = existing {
                if !same {
                    conflicts += 1;
                }
                continue;
            }
            if sessions.get(&(m.project.clone(), m.session.clone()))
                == Some(&SessionMatch::Conflict)
                || !m.topic.is_empty()
                    && topics.contains(&(m.project.clone(), m.category.clone(), m.topic.clone()))
            {
                conflicts += 1;
                continue;
            }
            additions.push((m, hash, metadata));
        }
        ensure!(
            local_high == 0 || next_id + additions.len() as i64 <= MAX_COUNTER,
            "BACKUP_LIMIT"
        );
        let restored = trace::now();
        for (m, hash, (mut meta, history)) in additions {
            let (id, revision) = if local_high == 0 {
                (m.id, m.revision)
            } else {
                next_id += 1;
                (next_id, if self.legacy { 1 } else { m.revision })
            };
            meta.restored = Some(restored);
            for stamp in meta.created.iter_mut().chain(&mut meta.modified) {
                stamp.mark_imported();
            }
            tx.prepare_cached(
                "INSERT INTO memory(id,p,category,body,topic,session,rev,hash,trace) VALUES(?,?,?,?,?,?,?,?,?)",
            )?.execute(params![id,m.project,m.category,m.text,m.topic,m.session,revision,hash,serde_json::to_string(&meta)?])?;
            for mut version in history {
                if let Some(stamp) = &mut version.modified {
                    stamp.mark_imported();
                }
                tx.prepare_cached("INSERT INTO history(memory,p,snapshot) VALUES(?,?,?)")?
                    .execute(params![
                        id,
                        version.project,
                        serde_json::to_string(&version)?
                    ])?;
            }
            if let Some(vector) = m.vector {
                tx.prepare_cached("INSERT INTO embeddings(id,data) VALUES(?,?)")?
                    .execute(params![id, schema::encode(vector)])?;
            }
            added += 1;
        }
        if local_high == 0 && watermark(&tx)? < self.high {
            if tx.execute(
                "UPDATE sqlite_sequence SET seq=? WHERE name='memory'",
                [self.high],
            )? == 0
            {
                tx.execute(
                    "INSERT INTO sqlite_sequence(name,seq) VALUES('memory',?)",
                    [self.high],
                )?;
            }
        }
        for t in self.turns {
            if let Some(state) = sessions.get(&(t.project.clone(), t.session.clone())) {
                if *state == SessionMatch::Conflict {
                    conflicts += 1;
                }
                continue;
            }
            tx.prepare_cached(
                "INSERT INTO turns(p,session,user,answer,at,request) VALUES(?,?,?,?,?,?)",
            )?
            .execute(params![
                t.project, t.session, t.user, t.answer, t.at, t.request
            ])?;
            tx.prepare_cached(
                "INSERT INTO sessions VALUES(?,?,?,'pending','pending') ON CONFLICT(p,session)
                 DO UPDATE SET last_active_at=max(last_active_at,excluded.last_active_at)",
            )?
            .execute(params![t.project, t.session, t.at])?;
            added += 1;
        }
        tx.commit()?;
        if added > 0 {
            store.indexes.clear();
        }
        Ok(json!({"added":added,"skipped":total-added-conflicts,"conflicts":conflicts}))
    }

    fn compare_sessions(&self, db: &Connection) -> Result<HashMap<(String, String), SessionMatch>> {
        let mut incoming = HashMap::new();
        let mut local = HashMap::new();
        let mut keys = HashMap::new();
        let mut matches = HashMap::new();
        for memory in &self.memories {
            incoming
                .entry((memory.project.clone(), memory.session.clone()))
                .or_insert_with(String::new);
        }
        for turn in &self.turns {
            let group = (turn.project.clone(), turn.session.clone());
            if let Some(key) = &turn.request {
                keys.insert(key, group.clone());
            }
            turn.extend(incoming.entry(group).or_default())?;
        }
        for row in db
            .prepare("SELECT p,session FROM memory")?
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?
        {
            let group = row?;
            if incoming.contains_key(&group) {
                local.entry(group).or_insert_with(String::new);
            }
        }
        for row in db
            .prepare(&format!("{TURNS} ORDER BY id"))?
            .query_map([], turn)?
        {
            let turn = row?;
            let group = (turn.project.clone(), turn.session.clone());
            if let Some(other) = turn.request.as_ref().and_then(|key| keys.get(key)) {
                if other != &group {
                    matches.insert(other.clone(), SessionMatch::Conflict);
                }
            }
            if incoming.contains_key(&group) {
                turn.extend(local.entry(group).or_default())?;
            }
        }
        for (group, signature) in local {
            let state = if incoming[&group] == signature {
                SessionMatch::Identical
            } else {
                SessionMatch::Conflict
            };
            matches.entry(group).or_insert(state);
        }
        Ok(matches)
    }
}
impl Turn {
    fn extend(&self, signature: &mut String) -> Result<()> {
        let timestamp = self.request.is_none().then_some(self.at);
        *signature = hex_hash(&serde_json::to_string(&(
            &signature,
            &self.request,
            &self.user,
            &self.answer,
            timestamp,
        ))?);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn source() -> Result<Vec<u8>> {
        let mut db = Store::open(":memory:")?;
        db.handle(
            r#"{"op":"put","sessionId":"s","category":"fact","text":"alpha","vector":[1,2,3,4]}"#,
        )?;
        db.handle(r#"{"op":"put","sessionId":"s","category":"fact","text":"alpha","memoryId":1,"expectedRevision":1}"#)?;
        db.handle(r#"{"op":"put","sessionId":"s","projectId":"a","category":"instruction","text":"one","topic":"style"}"#)?;
        db.record("b", "s", "user", "answer", Some("request"))?;
        for _ in 0..2 {
            db.record("", "s", "repeat", "answer", None)?;
        }
        db.db.execute("UPDATE turns SET at=42", [])?;
        let mut file = vec![];
        export(&db.db, &mut file)?;
        Ok(file)
    }
    #[test]
    fn merge_preserves_local_rows_vectors_and_repeated_turns() -> Result<()> {
        let bytes = source()?;
        let mut db = Store::open(":memory:")?;
        db.handle(r#"{"op":"put","sessionId":"local","category":"fact","text":"local"}"#)?;
        db.search("alpha", "", false, "", 1)?;
        let snapshot = Snapshot::read(&bytes[..])?;
        let digest = snapshot.digest.clone();
        assert_eq!(
            snapshot.preview(),
            json!({"memories":2,"turns":3,"projects":2,"versions":1,"digest":digest})
        );
        assert_eq!(
            snapshot.merge(&mut db, &digest)?,
            json!({"added":5,"skipped":0,"conflicts":0})
        );
        assert_eq!(db.item(1)?["text"], "local");
        assert_eq!(db.item(3)?["revision"], 2);
        assert_eq!(
            db.search("alpha", "", false, "", 1)?["items"][0]["memoryId"],
            3
        );
        assert_eq!(
            db.db
                .query_row("SELECT data FROM embeddings WHERE id=3", [], |r| r
                    .get::<_, [u8; 16]>(0))?,
            schema::encode([1., 2., 3., 4.])
        );
        assert_eq!(
            db.db
                .query_row("SELECT count(*) FROM pending_vectors", [], |r| r
                    .get::<_, i64>(0))?,
            1
        );
        assert_eq!(
            Snapshot::read(&bytes[..])?.merge(&mut db, &digest)?,
            json!({"added":0,"skipped":5,"conflicts":0})
        );
        assert_eq!(
            db.record("b", "s", "user", "answer", Some("request"))?["duplicate"],
            true
        );
        assert_eq!(
            db.db.query_row(
                "SELECT count(*) FROM turns WHERE request IS NULL",
                [],
                |r| r.get::<_, i64>(0)
            )?,
            2
        );
        Ok(())
    }
    #[test]
    fn merge_checks_current_state_and_rolls_back_late_failure() -> Result<()> {
        let bytes = source()?;
        let snapshot = Snapshot::read(&bytes[..])?;
        let digest = snapshot.digest.clone();
        let mut db = Store::open(":memory:")?;
        db.handle(r#"{"op":"put","sessionId":"s","projectId":"a","category":"instruction","text":"two","topic":"style"}"#)?;
        db.record("b", "s", "changed", "answer", Some("request"))?;
        db.db.execute_batch(
            "CREATE TRIGGER fail BEFORE INSERT ON turns BEGIN SELECT RAISE(ABORT,'stop'); END;",
        )?;
        assert!(snapshot.merge(&mut db, &digest).is_err());
        assert_eq!(db.db.query_row("SELECT (SELECT count(*) FROM memory)+(SELECT count(*) FROM pending_fts)+(SELECT count(*) FROM pending_vectors)+(SELECT count(*) FROM embeddings)",[],|r|r.get::<_,i64>(0))?,1);
        db.db.execute_batch("DROP TRIGGER fail")?;
        assert!(Snapshot::read(&bytes[..])?.merge(&mut db, "wrong").is_err());
        assert_eq!(
            Snapshot::read(&bytes[..])?.merge(&mut db, &digest)?,
            json!({"added":3,"skipped":0,"conflicts":2})
        );
        assert_eq!(db.instructions("a")?["instructions"][0]["text"], "two");
        assert_eq!(
            Snapshot::read(&bytes[..])?.merge(&mut db, &digest)?,
            json!({"added":0,"skipped":3,"conflicts":2})
        );
        Ok(())
    }
    #[test]
    fn source_ids_and_conflicting_sessions_never_point_at_other_records() -> Result<()> {
        let mut source = Store::open(":memory:")?;
        for text in ["removed", "line two", "line three", "removed last"] {
            source.handle(
                &json!({"op":"put","sessionId":"s","projectId":"a","category":"fact","text":text})
                    .to_string(),
            )?;
        }
        source.delete("a", 1, 1)?;
        source.delete("a", 4, 1)?;
        source.record("a", "s", "user", "answer", Some("key"))?;
        let mut bytes = Vec::new();
        export(&source.db, &mut bytes)?;
        let snapshot = Snapshot::read(&bytes[..])?;
        let digest = snapshot.digest.clone();
        let mut fresh = Store::open(":memory:")?;
        assert_eq!(snapshot.merge(&mut fresh, &digest)?["added"], 3);
        assert_eq!(fresh.item(2)?["text"], "line two");
        assert_eq!(fresh.item(3)?["text"], "line three");
        assert_eq!(watermark(&fresh.db)?, 4);
        assert!(fresh.read("a", 4, View::Detail, 0).is_err());
        let mut existing = Store::open(":memory:")?;
        existing.handle(r#"{"op":"put","sessionId":"local","category":"fact","text":"local"}"#)?;
        Snapshot::read(&bytes[..])?.merge(&mut existing, &digest)?;
        assert_eq!(existing.item(5)?["text"], "line two");
        for project in ["a", "b"] {
            let mut db = Store::open(":memory:")?;
            db.record(project, "s", "unrelated", "answer", Some("key"))?;
            assert_eq!(
                Snapshot::read(&bytes[..])?.merge(&mut db, &digest)?,
                json!({"added":0,"skipped":0,"conflicts":3})
            );
        }
        Ok(())
    }

    #[test]
    fn high_watermark_round_trip_and_exhaustion_before_writes() -> Result<()> {
        let mut snapshot = Snapshot::read(&source()?[..])?;
        snapshot.high = MAX_COUNTER;
        snapshot.memories[1].id = MAX_COUNTER;
        snapshot.memories[0].revision = MAX_COUNTER;
        let digest = snapshot.digest.clone();
        let mut target = Store::open(":memory:")?;
        snapshot.merge(&mut target, &digest)?;
        assert!(target
            .handle(r#"{"op":"put","sessionId":"s","category":"fact","text":"new"}"#)
            .is_err());
        let edit = json!({"op":"put","sessionId":"s","category":"fact","text":"edited","memoryId":1,"expectedRevision":MAX_COUNTER});
        assert!(target.handle(&edit.to_string()).is_err());
        assert_eq!(watermark(&target.db)?, MAX_COUNTER);
        assert_eq!(target.item(1)?["text"], "alpha");
        let mut bytes = Vec::new();
        export(&target.db, &mut bytes)?;
        let second = Snapshot::read(&bytes[..])?;
        let digest = second.digest.clone();
        assert_eq!(second.merge(&mut target, &digest)?["added"], 0);
        let mut dest = Store::open(":memory:")?;
        dest.handle(r#"{"op":"put","sessionId":"local","category":"fact","text":"local"}"#)?;
        assert!(Snapshot::read(&bytes[..])?
            .merge(&mut dest, &digest)
            .is_err());
        assert_eq!(watermark(&dest.db)?, 1);
        Ok(())
    }

    #[test]
    fn duplicate_only_merge_keeps_existing_allocator() -> Result<()> {
        let mut db = Store::open(":memory:")?;
        let bytes = source()?;
        let mut snapshot = Snapshot::read(&bytes[..])?;
        let digest = snapshot.digest.clone();
        Snapshot::read(&bytes[..])?.merge(&mut db, &digest)?;
        snapshot.high = MAX_COUNTER;
        assert_eq!(snapshot.merge(&mut db, &digest)?["added"], 0);
        assert_eq!(watermark(&db.db)?, 2);
        db.handle(r#"{"op":"put","sessionId":"s","category":"fact","text":"new"}"#)?;
        assert_eq!(watermark(&db.db)?, 3);
        Ok(())
    }

    #[test]
    fn restored_large_counters_survive_edit_add_and_reimport() -> Result<()> {
        let mut snapshot = Snapshot::read(&source()?[..])?;
        snapshot.high = 4_503_599_627_370_495;
        snapshot.memories[0].revision = MAX_COUNTER - 1;
        let digest = snapshot.digest.clone();
        let mut db = Store::open(":memory:")?;
        snapshot.merge(&mut db, &digest)?;
        db.handle(r#"{"op":"put","sessionId":"s","category":"fact","text":"new"}"#)?;
        db.handle(&json!({"op":"put","sessionId":"s","category":"fact","text":"edit","memoryId":1,"expectedRevision":MAX_COUNTER-1}).to_string())?;
        let mut bytes = Vec::new();
        export(&db.db, &mut bytes)?;
        let second = Snapshot::read(&bytes[..])?;
        assert_eq!(second.high, 4_503_599_627_370_496);
        assert_eq!(second.memories[0].revision, MAX_COUNTER);
        Ok(())
    }

    #[test]
    fn version_one_has_no_invented_writer_and_export_excludes_recalls() -> Result<()> {
        let line = r#"{"memory":{"id":8,"project":"a","category":"fact","text":"old","topic":"","session":"s","revision":9,"vector":null}}"#;
        let raw = format!("MOSS-MEMORY/1\n8\n{line}\n");
        let legacy = format!("{raw}{}", hex_hash(&raw));
        let snapshot = Snapshot::read(legacy.as_bytes())?;
        let digest = snapshot.digest.clone();
        let mut db = Store::open(":memory:")?;
        snapshot.merge(&mut db, &digest)?;
        let list = r#"{"op":"list","query":"","cursor":0}"#;
        let first = db.manage(list, None)?;
        assert!(first["items"][0]["trace"]["restored"].is_number());
        assert!(first["items"][0]["trace"]["created"].is_null());
        db.handle(r#"{"op":"put","projectId":"a","sessionId":"s","category":"fact","text":"new","memoryId":8,"expectedRevision":9}"#)?;
        db.handle(r#"{"op":"search","query":"private-query","limit":2,"sessionId":"s"}"#)?;
        db.flush_recalls()?;
        let mut bytes = Vec::new();
        assert_eq!(export(&db.db, &mut bytes)?["exported"], 2);
        assert!(!std::str::from_utf8(&bytes)?.contains("private-query"));
        let mut fresh = Store::open(":memory:")?;
        let snapshot = Snapshot::read(&bytes[..])?;
        let digest = snapshot.digest.clone();
        assert_eq!(snapshot.merge(&mut fresh, &digest)?["added"], 1);
        let after = fresh.manage(list, None)?;
        assert_eq!(
            after["items"][0]["trace"]["modified"],
            db.manage(list, None)?["items"][0]["trace"]["modified"]
        );
        assert_eq!(
            Snapshot::read(&bytes[..])?.merge(&mut fresh, &digest)?["skipped"],
            1
        );
        assert_eq!(fresh.manage(list, None)?, after);
        let history = fresh.manage(r#"{"op":"history","memory":8,"cursor":0}"#, None)?;
        assert_eq!(history["items"][0]["text"], "old");
        assert!(history["items"][0]["modified"].is_null());
        Ok(())
    }
    fn read_entry(header: &str, entry: &Value) -> Result<Snapshot> {
        let data = format!("{header}\n1\n{entry}\n");
        let file = format!("{data}{}", hex_hash(&data));
        Snapshot::read(file.as_bytes())
    }

    fn restore_and_export(snapshot: Snapshot) -> Result<Value> {
        let mut db = Store::open(":memory:")?;
        let digest = snapshot.digest.clone();
        assert_eq!(snapshot.merge(&mut db, &digest)?["added"], 1);
        let mut bytes = Vec::new();
        assert_eq!(export(&db.db, &mut bytes)?["exported"], 2);
        let mut lines = std::str::from_utf8(&bytes)?.lines();
        assert_eq!(lines.next(), Some("MOSS-MEMORY/3"));
        assert_eq!(lines.next(), Some("1"));
        Ok(serde_json::from_str(lines.next().unwrap())?)
    }

    #[test]
    fn version_two_restores_sources_but_only_three_accepts_app_snapshots() -> Result<()> {
        let agent = json!({"kind":"agent","caller":"agent:test","session":"s"});
        let runtime = json!({"kind":"runtime","caller":"android:123","session":"s"});
        let entry = json!({"entry":{
            "memory":{"id":1,"project":"","category":"fact","text":"current","topic":"","session":"s","revision":3},
            "trace":{"created":{"at":1,"actor":agent},"modified":{"at":3,"actor":runtime}},
            "history":[{"project":"","category":"fact","text":"old","topic":"","session":"s","revision":2,
                        "modified":{"at":2,"actor":agent}}]
        }});
        let restored = restore_and_export(read_entry("MOSS-MEMORY/2", &entry)?)?;
        let mut current = entry.clone();
        let sources = [
            (
                "/entry/trace/created/actor",
                json!({"name":"First","selfReported":true}),
            ),
            (
                "/entry/trace/modified/actor",
                json!({"packageName":"org.example.editor","selfReported":false}),
            ),
            (
                "/entry/history/0/modified/actor",
                json!({"name":"Renamed","packageName":"org.example.writer","selfReported":true}),
            ),
        ];
        for (path, app) in &sources {
            assert_eq!(restored.pointer(path), entry.pointer(path));
            let mut invalid = entry.clone();
            invalid.pointer_mut(path).unwrap()["app"] = app.clone();
            let error = read_entry("MOSS-MEMORY/2", &invalid).err().unwrap();
            assert_eq!(error.to_string(), "BACKUP_FORMAT", "{path}");
            invalid.pointer_mut(path).unwrap()["app"] = json!({"name":"","selfReported":false});
            let error = read_entry("MOSS-MEMORY/3", &invalid).err().unwrap();
            assert_eq!(error.to_string(), "BACKUP_FORMAT", "{path}");
            current.pointer_mut(path).unwrap()["app"] = app.clone();
        }
        let mut invalid = current.clone();
        invalid["entry"]["trace"]["modified"]["actor"]["caller"] = json!("guest:test");
        assert!(read_entry(HEADER, &invalid).is_err());
        for app in [
            json!({"name":"Label","selfReported":false}),
            json!({"name":"\u{3164}","selfReported":true}),
        ] {
            invalid = current.clone();
            invalid["entry"]["trace"]["created"]["actor"]["app"] = app;
            assert!(read_entry(HEADER, &invalid).is_err());
        }
        let restored = restore_and_export(read_entry("MOSS-MEMORY/3", &current)?)?;
        for (path, _) in sources {
            current.pointer_mut(path).unwrap()["app"]["imported"] = json!(true);
            assert_eq!(restored.pointer(path), current.pointer(path));
        }
        Ok(())
    }

    #[test]
    fn local_writes_take_precedence_over_imported_names_even_after_restore() -> Result<()> {
        let mut store = Store::open(":memory:")?;
        let local = || {
            serde_json::from_value(
                json!({"project":"","actor":{"kind":"agent","caller":"agent:test",
            "app":{"name":"Local","selfReported":true}}}),
            )
            .unwrap()
        };
        let stamp = json!({"at":8_000_000_000_000_000_i64,"actor":{"kind":"agent","caller":"agent:test",
            "app":{"name":"External","selfReported":true,"imported":false}}});
        let entry = json!({"entry":{"memory":{"id":1,"project":"","category":"fact","text":"from file","topic":"","session":"s","revision":1},
            "trace":{"created":stamp,"modified":stamp},"history":[]}});
        let snapshot = read_entry(HEADER, &entry)?;
        let digest = snapshot.digest.clone();
        snapshot.merge(&mut store, &digest)?;
        let sources = r#"{"op":"sources","cursor":0}"#;
        assert_eq!(
            store.manage(sources, None)?["items"][0]["app"]["imported"],
            true
        );
        store.execute(
            r#"{"op":"put","sessionId":"s","category":"fact","text":"local record"}"#,
            local(),
        )?;
        assert_eq!(
            store.manage(sources, None)?["items"][0]["app"]["name"],
            "Local"
        );
        store.execute(r#"{"op":"put","sessionId":"s","category":"fact","text":"edited","memoryId":1,"expectedRevision":1}"#,local())?;
        let list = store.manage(r#"{"op":"list","query":"edited","cursor":0}"#, None)?;
        let trace = &list["items"][0]["trace"];
        assert_eq!(trace["created"]["actor"]["app"]["imported"], true);
        assert!(trace["modified"]["actor"]["app"].get("imported").is_none());
        let history = store.manage(r#"{"op":"history","memory":1,"cursor":0}"#, None)?;
        assert_eq!(
            history["items"][0]["modified"]["actor"]["app"]["imported"],
            true
        );
        Ok(())
    }

    #[test]
    fn history_projects_are_counted_and_imported_versions_must_be_ordered() -> Result<()> {
        let mut db = Store::open(":memory:")?;
        db.handle(
            r#"{"op":"put","projectId":"one","sessionId":"s","text":"first","category":"fact"}"#,
        )?;
        for (revision, project, text) in [(1, "one", "second"), (2, "", "third")] {
            db.handle(&json!({"op":"put","projectId":project,"destination":"","sessionId":"s","text":text,"category":"fact","memoryId":1,"expectedRevision":revision}).to_string())?;
        }
        let mut file = Vec::new();
        export(&db.db, &mut file)?;
        assert_eq!(Snapshot::read(&file[..])?.preview()["projects"], 1);
        let raw = String::from_utf8(file)?;
        let mut lines = raw.lines();
        let prefix = format!("{}\n{}\n", lines.next().unwrap(), lines.next().unwrap());
        let row: Value = serde_json::from_str(lines.next().unwrap())?;
        for (path, value) in [
            ("/entry/history/1/revision", json!(1)),
            ("/entry/history/1/revision", json!(3)),
            (
                "/entry/trace/created/actor",
                json!({"kind":"manager","caller":"agent:test"}),
            ),
        ] {
            let mut invalid = row.clone();
            *invalid.pointer_mut(path).unwrap() = value;
            let data = format!("{prefix}{invalid}\n");
            let signed = format!("{data}{}", hex_hash(&data));
            assert!(Snapshot::read(signed.as_bytes()).is_err());
        }
        Ok(())
    }
    #[test]
    fn rejects_invalid_files_before_merge() -> Result<()> {
        let file = String::from_utf8(source()?)?;
        for size in [0, 1, file.len() / 2, file.len() - 1] {
            assert!(Snapshot::read(&file.as_bytes()[..size]).is_err());
        }
        assert!(Snapshot::read(std::io::repeat(0)).is_err());
        assert!(Snapshot::read(file.replace("alpha", "bravo").as_bytes()).is_err());
        let data = &file[..file.len() - 64];
        for (from, to) in [
            (HEADER, "MOSS-MEMORY/4294967297"),
            ("alpha", &"a".repeat(4097)),
            ("\"revision\":2", "\"revision\":9223372036854775807"),
            ("\"memory\":{", "\"memory\":{\"extra\":1,"),
            ("style", ".."),
            ("[1.0,2.0,3.0,4.0]", "[1.0,2.0,3.0,1e20]"),
        ] {
            let changed = data.replace(from, to);
            assert_ne!(changed, data);
            let signed = format!("{changed}{}", hex_hash(&changed));
            assert!(Snapshot::read(signed.as_bytes()).is_err());
        }
        Ok(())
    }
}
