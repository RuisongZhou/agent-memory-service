use super::*;
use rusqlite::{params, Connection, OptionalExtension, Transaction};

pub fn encode(v: [f32; 4]) -> [u8; 16] {
    let mut bytes = [0; 16];
    for (dst, x) in bytes.chunks_exact_mut(4).zip(v) {
        dst.copy_from_slice(&x.to_le_bytes());
    }
    bytes
}

pub fn decode(bytes: [u8; 16]) -> [f32; 4] {
    std::array::from_fn(|i| f32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap()))
}

pub fn initialize(db: &mut Connection) -> Result<()> {
    db.execute_batch(
        "PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA locking_mode=EXCLUSIVE;",
    )?;
    let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version == 4 {
        return Ok(());
    }
    ensure!(matches!(version, 0..=3), "unsupported schema");
    let tx = db.transaction()?;
    if version == 0 {
        create(&tx)?;
    }
    if version < 2 {
        tx.execute_batch(
            "ALTER TABLE turns ADD COLUMN request TEXT;
        CREATE UNIQUE INDEX turn_request ON turns(request);",
        )?;
    }
    if version < 3 {
        tx.execute_batch("
        ALTER TABLE memory ADD COLUMN trace TEXT;
        CREATE INDEX recent ON memory(coalesce(json_extract(trace,'$.modified.at'),-1) DESC,id DESC);
        CREATE TABLE history(seq INTEGER PRIMARY KEY, memory INTEGER NOT NULL, p TEXT NOT NULL, snapshot TEXT NOT NULL);
        CREATE INDEX versions ON history(memory,seq);
        CREATE TABLE recalls(id INTEGER PRIMARY KEY AUTOINCREMENT, at INTEGER NOT NULL, p TEXT NOT NULL, detail TEXT NOT NULL);
        CREATE INDEX expiry ON recalls(at);
        CREATE TABLE hits(event INTEGER NOT NULL, memory INTEGER NOT NULL, p TEXT NOT NULL, PRIMARY KEY(event,memory)) WITHOUT ROWID;
        CREATE INDEX returned ON hits(memory,event);
        CREATE TRIGGER remove_hits AFTER DELETE ON recalls BEGIN DELETE FROM hits WHERE event=old.id; END;
        CREATE TRIGGER remove_trace AFTER DELETE ON memory BEGIN
            DELETE FROM history WHERE memory=old.id;
            DELETE FROM recalls WHERE id IN (SELECT event FROM hits WHERE memory=old.id);
        END;")?;
    }
    tx.execute_batch("PRAGMA user_version=4;")?;
    tx.commit()?;
    Ok(())
}

/// Creates schema 1 or upgrades the unversioned database that stored vectors as JSON.
fn create(tx: &Transaction) -> Result<()> {
    let old: Option<String> = tx
        .query_row(
            "SELECT type FROM pragma_table_info('embeddings') WHERE name='data'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    tx.execute_batch("
    CREATE TABLE IF NOT EXISTS memory(id INTEGER PRIMARY KEY AUTOINCREMENT,p TEXT NOT NULL,category TEXT,body TEXT,topic TEXT,session TEXT,rev INTEGER,hash TEXT,UNIQUE(p,hash));
    CREATE INDEX IF NOT EXISTS fact_topic ON memory(p,topic) WHERE category='fact' AND topic<>'';
    CREATE TABLE IF NOT EXISTS turns(id INTEGER PRIMARY KEY,p TEXT,session TEXT,user TEXT,answer TEXT,at INTEGER DEFAULT(unixepoch()));
    CREATE INDEX IF NOT EXISTS source ON turns(p,session,id);
    CREATE TABLE IF NOT EXISTS sessions(p TEXT,session TEXT,last_active_at INTEGER,phase1 TEXT,phase2 TEXT,PRIMARY KEY(p,session));
    CREATE TABLE IF NOT EXISTS derived(p TEXT PRIMARY KEY,checksum TEXT,data BLOB);
    CREATE TABLE IF NOT EXISTS pending_vectors(id INTEGER PRIMARY KEY);
    CREATE TABLE IF NOT EXISTS pending_fts(id INTEGER PRIMARY KEY);
    DROP TRIGGER IF EXISTS forget_vector;
    DROP TRIGGER IF EXISTS reset_vector;
    DROP TRIGGER IF EXISTS invalidate_insert;
    DROP TRIGGER IF EXISTS invalidate_update;
    DROP TRIGGER IF EXISTS invalidate_delete;
    DROP TRIGGER IF EXISTS queue_insert;
    DROP TRIGGER IF EXISTS queue_delete;
    DROP TRIGGER IF EXISTS queue_change;
    CREATE TABLE embedding_v1(id INTEGER PRIMARY KEY,data BLOB NOT NULL CHECK(typeof(data)='blob' AND length(data)=16));")?;
    if let Some(ty) = old {
        ensure!(
            ty.eq_ignore_ascii_case("TEXT"),
            "unexpected legacy embedding type"
        );
        {
            let mut read = tx.prepare("SELECT id,data FROM embeddings")?;
            let mut rows = read.query([])?;
            let mut write = tx.prepare("INSERT INTO embedding_v1 VALUES(?,?)")?;
            while let Some(row) = rows.next()? {
                let v: [f32; 4] = serde_json::from_str(row.get_ref(1)?.as_str()?)?;
                ensure!(valid_vector(&v), "invalid stored vector");
                write.execute(params![row.get::<_, i64>(0)?, encode(v)])?;
            }
        }
        tx.execute_batch("DROP TABLE embeddings;")?;
    }
    // Keep existing journal entries. Changing the encoding does not change the indexed vector.
    tx.execute_batch("
    ALTER TABLE embedding_v1 RENAME TO embeddings;
    CREATE TRIGGER enqueue_embedding AFTER INSERT ON embeddings BEGIN
      INSERT INTO pending_vectors VALUES(new.id) ON CONFLICT DO NOTHING; END;
    CREATE TRIGGER update_embedding AFTER UPDATE ON embeddings WHEN old.data<>new.data BEGIN
      INSERT INTO pending_vectors VALUES(new.id) ON CONFLICT DO NOTHING; END;
    CREATE TRIGGER remove_embedding AFTER DELETE ON embeddings BEGIN
      INSERT INTO pending_vectors VALUES(old.id) ON CONFLICT DO NOTHING; END;
    CREATE TRIGGER forget_vector AFTER DELETE ON memory BEGIN DELETE FROM embeddings WHERE id=old.id; END;

    CREATE TRIGGER move_vector AFTER UPDATE ON memory WHEN old.p<>new.p BEGIN
      INSERT OR IGNORE INTO pending_vectors SELECT id FROM embeddings WHERE id=new.id; END;
    CREATE TRIGGER queue_insert AFTER INSERT ON memory WHEN new.category='fact' BEGIN
      INSERT OR IGNORE INTO pending_fts VALUES(new.id); DELETE FROM derived WHERE p=new.p; END;
    CREATE TRIGGER queue_delete AFTER DELETE ON memory WHEN old.category='fact' BEGIN
      INSERT OR IGNORE INTO pending_fts VALUES(old.id); DELETE FROM derived WHERE p=old.p; END;
    CREATE TRIGGER queue_change AFTER UPDATE ON memory
      WHEN (old.category='fact' OR new.category='fact') AND
           (old.p<>new.p OR old.body<>new.body OR old.category<>new.category) BEGIN
      INSERT OR IGNORE INTO pending_fts VALUES(new.id); DELETE FROM derived WHERE p IN(old.p,new.p); END;")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn legacy() -> Result<Connection> {
        let db = Connection::open_in_memory()?;
        db.execute_batch(
            "CREATE TABLE embeddings(id INTEGER PRIMARY KEY,data TEXT NOT NULL);
            CREATE TABLE pending_vectors(id INTEGER PRIMARY KEY);
            INSERT INTO pending_vectors VALUES(27);
            CREATE TRIGGER remove_embedding AFTER DELETE ON embeddings BEGIN
                INSERT INTO pending_vectors VALUES(old.id) ON CONFLICT DO NOTHING; END;",
        )?;
        Ok(db)
    }
    #[test]
    fn exact_le_bits_and_idempotent_conversion() -> Result<()> {
        let mut db = legacy()?;
        let v = [1.0, -0.0, f32::from_bits(1), -12345.678];
        db.execute(
            "INSERT INTO embeddings VALUES(1,?)",
            [serde_json::to_string(&v)?],
        )?;
        for _ in 0..2 {
            initialize(&mut db)?;
            let bytes: [u8; 16] = db.query_row("SELECT data FROM embeddings", [], |r| r.get(0))?;
            assert_eq!(&bytes[..8], &[0, 0, 128, 63, 0, 0, 0, 128]);
            assert_eq!(decode(bytes).map(f32::to_bits), v.map(f32::to_bits));
            assert_eq!(
                db.query_row("SELECT group_concat(id) FROM pending_vectors", [], |r| {
                    r.get::<_, String>(0)
                })?,
                "27"
            );
        }
        assert!(db
            .execute("INSERT INTO embeddings VALUES(3,zeroblob(15))", [])
            .is_err());
        assert!(db
            .execute("INSERT INTO embeddings VALUES(4,'0123456789012345')", [])
            .is_err());
        Ok(())
    }
    #[test]
    fn schema_two_retries_without_partial_changes() -> Result<()> {
        let mut db = Connection::open_in_memory()?;
        let tx = db.transaction()?;
        create(&tx)?;
        tx.execute_batch(
            "ALTER TABLE turns ADD COLUMN request TEXT;
          CREATE UNIQUE INDEX turn_request ON turns(request);
          PRAGMA user_version=2;
          INSERT INTO memory VALUES(12,'atlas','fact','body','topic','s',9,'hash');
          INSERT INTO embeddings VALUES(12,zeroblob(16));
          INSERT INTO turns VALUES(7,'atlas','s','q','a',42,'key');
          CREATE TABLE hits(dummy);",
        )?;
        tx.commit()?;
        assert!(initialize(&mut db).is_err());
        assert_eq!(
            db.query_row("PRAGMA user_version", [], |row| row.get::<_, u32>(0))?,
            2
        );
        assert!(db.prepare("SELECT trace FROM memory").is_err());
        db.execute("DROP TABLE hits", [])?;
        initialize(&mut db)?;
        initialize(&mut db)?;
        assert!(db.query_row("SELECT rev=9 AND trace IS NULL AND length(data)=16 AND request='key' FROM memory JOIN embeddings USING(id) CROSS JOIN turns WHERE memory.id=12",[],|row|row.get::<_,bool>(0))?);
        Ok(())
    }
    #[test]
    fn schema_three_only_advances_the_format_version() -> Result<()> {
        let mut db = Connection::open_in_memory()?;
        initialize(&mut db)?;
        db.execute_batch(
            r#"PRAGMA user_version=3;
            INSERT INTO memory VALUES(12,'atlas','fact','body','topic','s',9,'hash','{}');
            INSERT INTO embeddings VALUES(12,zeroblob(16));
            INSERT INTO turns VALUES(7,'atlas','s','q','a',42,'key');
            INSERT INTO history VALUES(1,12,'atlas','{"revision":8}');
            INSERT INTO recalls VALUES(2,42,'atlas','{"query":"body"}');
            INSERT INTO hits VALUES(2,12,'atlas');"#,
        )?;
        let changes = |db: &Connection| {
            db.query_row(
                "SELECT schema_version,total_changes() FROM pragma_schema_version",
                [],
                |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
            )
        };
        let before = changes(&db)?;
        initialize(&mut db)?;
        assert_eq!(changes(&db)?, before);
        assert_eq!(
            db.query_row("PRAGMA user_version", [], |row| row.get::<_, u32>(0))?,
            4
        );
        Ok(())
    }
    #[test]
    fn version_1_keeps_its_turns() -> Result<()> {
        let mut db = Connection::open_in_memory()?;
        let tx = db.transaction()?;
        create(&tx)?;
        tx.execute_batch(
            "INSERT INTO turns(p,session,user,answer) VALUES('a','s','q','1'),('a','s','q','2');
            PRAGMA user_version=1;",
        )?;
        tx.commit()?;
        for _ in 0..2 {
            initialize(&mut db)?;
        }
        let kept = "SELECT count(*) FROM turns WHERE p='a' AND request IS NULL";
        assert_eq!(db.query_row(kept, [], |r| r.get::<_, u32>(0))?, 2);
        assert_eq!(
            db.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0))?,
            4
        );
        Ok(())
    }
    #[test]
    fn invalid_rows_rollback_all_schema_and_data_changes() -> Result<()> {
        for bad in [
            "[0,1,2]",
            "[1,2,3,4,5]",
            "[null,1,2,3]",
            "[1e90,0,0,0]",
            "not json",
        ] {
            let mut db = legacy()?;
            db.execute("INSERT INTO embeddings VALUES(1,'[1,2,3,4]'),(2,?)", [bad])?;
            assert!(initialize(&mut db).is_err());
            assert_eq!(
                db.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0))?,
                0
            );
            assert_eq!(
                db.query_row(
                    "SELECT count(*) FROM embeddings WHERE typeof(data)='text'",
                    [],
                    |r| r.get::<_, i64>(0)
                )?,
                2
            );
            assert_eq!(
                db.query_row("SELECT data FROM embeddings WHERE id=2", [], |r| r
                    .get::<_, String>(0))?,
                bad
            );
            db.execute("DELETE FROM embeddings WHERE id=2", [])?;
            initialize(&mut db)?;
            assert_eq!(
                db.query_row("SELECT count(*) FROM pending_vectors", [], |r| r
                    .get::<_, i64>(0))?,
                2
            );
        }
        Ok(())
    }
}
