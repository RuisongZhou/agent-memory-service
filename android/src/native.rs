use super::*;
use rusqlite::Connection;
use std::ffi::{c_char, c_void, CString};
use std::ptr::{null, NonNull};
type Handle = *mut c_void;

extern "C" {
    fn ams_open(path: *const c_char, create: bool, vectors: bool) -> Handle;
    fn ams_write(
        collection: Handle,
        id: *const c_char,
        scope: *const c_char,
        body: *const c_char,
        vector: *const f32,
    ) -> bool;
    fn ams_search(
        collection: Handle,
        filter: *const c_char,
        text: *const c_char,
        vector: *const f32,
        limit: i32,
        ids: *mut i64,
        scores: *mut f32,
    ) -> i32;
    fn zvec_collection_close(collection: Handle) -> i32;
    fn zvec_collection_flush(collection: Handle) -> i32;
}
pub struct Index(NonNull<c_void>);
// The process singleton is exclusively accessed on the service worker under DB's mutex.
unsafe impl Send for Index {}
impl Drop for Index {
    fn drop(&mut self) {
        unsafe {
            zvec_collection_close(self.0.as_ptr());
        }
    }
}
fn scope_key(p: &str) -> String {
    if p.is_empty() {
        "global".into()
    } else {
        format!("proj:{p}")
    }
}
impl Index {
    pub fn setup(db: &Connection) -> Result<()> {
        db.execute_batch("CREATE TABLE IF NOT EXISTS pending_fts(id INTEGER PRIMARY KEY);
 CREATE TRIGGER IF NOT EXISTS queue_insert AFTER INSERT ON memory WHEN new.category='fact' BEGIN INSERT OR IGNORE INTO pending_fts VALUES(new.id); END;
 CREATE TRIGGER IF NOT EXISTS queue_delete AFTER DELETE ON memory WHEN old.category='fact' BEGIN INSERT OR IGNORE INTO pending_fts VALUES(old.id); END;
 CREATE TRIGGER IF NOT EXISTS queue_change AFTER UPDATE ON memory WHEN old.category='fact' OR new.category='fact' BEGIN INSERT OR IGNORE INTO pending_fts VALUES(new.id); END;")?;
        Ok(())
    }
    fn open(db: &Connection) -> Result<Self> {
        let path = format!("{}.zvec", db.path().unwrap());
        let name = CString::new(path.as_str())?;
        let existing = unsafe { ams_open(name.as_ptr(), false, false) };
        if let Some(h) = NonNull::new(existing) {
            return Ok(Self(h));
        }
        if std::path::Path::new(&path).exists() {
            std::fs::remove_dir_all(&path)?;
        }
        db.execute(
            "INSERT OR IGNORE INTO pending_fts SELECT id FROM memory WHERE category='fact'",
            [],
        )?;
        let h = unsafe { ams_open(name.as_ptr(), true, false) };
        Ok(Self(NonNull::new(h).ok_or(anyhow::anyhow!("open"))?))
    }
    fn sync(&self, db: &Connection) -> Result<()> {
        let mut stmt=db.prepare("SELECT q.id,m.p,m.body FROM pending_fts q LEFT JOIN memory m ON m.id=q.id AND m.category='fact'")?;
        let mut rows = stmt.query([])?;
        let mut changed = false;
        while let Some(row) = rows.next()? {
            let id = CString::new(row.get::<_, i64>(0)?.to_string())?;
            let p = row.get::<_, Option<String>>(1)?;
            let scope = CString::new(scope_key(p.as_deref().unwrap_or("")))?;
            let text = row
                .get::<_, Option<String>>(2)?
                .map(CString::new)
                .transpose()?;
            ensure!(
                unsafe {
                    ams_write(
                        self.0.as_ptr(),
                        id.as_ptr(),
                        scope.as_ptr(),
                        text.as_ref().map_or(null(), |s| s.as_ptr()),
                        null(),
                    )
                },
                "write"
            );
            changed = true;
        }
        drop(rows);
        if changed {
            ensure!(
                unsafe { zvec_collection_flush(self.0.as_ptr()) } == 0,
                "flush"
            );
            db.execute("DELETE FROM pending_fts", [])?;
        }
        Ok(())
    }
}
impl Store {
    pub fn sync_native(&mut self) -> Result<()> {
        if self.native.is_none() {
            self.native = Some(Index::open(&self.db)?);
        }
        self.native.as_ref().unwrap().sync(&self.db)
    }
    pub fn native_hits(
        &mut self,
        q: &str,
        scopes: &[String],
        current: &str,
        n: usize,
    ) -> Result<Vec<(i64, f64, bool)>> {
        self.sync_native()?;
        let mut hits = vec![];
        let q = CString::new(q)?;
        let h = self.native.as_ref().unwrap().0.as_ptr();
        for p in scopes {
            // Project identifiers are restricted to ASCII identifier characters at ingress.
            let filter = CString::new(format!("scope_key = '{}'", scope_key(p)))?;
            let mut ids = vec![0; n];
            let mut scores = vec![0.0; n];
            let count = unsafe {
                ams_search(
                    h,
                    filter.as_ptr(),
                    q.as_ptr(),
                    null(),
                    n as i32,
                    ids.as_mut_ptr(),
                    scores.as_mut_ptr(),
                )
            };
            ensure!(count >= 0, "search");
            let local = p == current && !current.is_empty();
            for i in 0..count as usize {
                hits.push((
                    ids[i],
                    scores[i] as f64 * if local { 1.2 } else { 1.0 },
                    local,
                ));
            }
        }
        Ok(hits)
    }
}

// A separate Flat collection keeps the lexical schema compatible with existing installations.
impl Store {
    fn vector_handle(&mut self) -> Result<Handle> {
        if let Some(index) = &self.vectors {
            return Ok(index.0.as_ptr());
        }
        let path = format!("{}.flat4", self.db.path().unwrap());
        let create = !std::path::Path::new(&path).exists();
        if create {
            self.db.execute(
                "INSERT OR IGNORE INTO pending_vectors SELECT id FROM embeddings",
                [],
            )?;
        }
        let path = CString::new(path)?;
        let handle = unsafe { ams_open(path.as_ptr(), create, true) };
        self.vectors = Some(Index(
            NonNull::new(handle).ok_or(anyhow::anyhow!("vector open"))?,
        ));
        Ok(handle)
    }

    pub fn flush_pending_vectors(&mut self) -> Result<()> {
        if !self
            .db
            .query_row("SELECT EXISTS(SELECT 1 FROM pending_vectors)", [], |r| {
                r.get::<_, bool>(0)
            })?
        {
            return Ok(());
        }
        let h = self.vector_handle()?;
        let mut stmt=self.db.prepare("SELECT q.id, m.p, e.data FROM pending_vectors q LEFT JOIN embeddings e ON e.id=q.id LEFT JOIN memory m ON m.id=q.id")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let id = CString::new(row.get::<_, i64>(0)?.to_string())?;
            let p = row.get::<_, Option<String>>(1)?;
            let scope = CString::new(scope_key(p.as_deref().unwrap_or("")))?;
            let v = row
                .get::<_, Option<String>>(2)?
                .map(|s| serde_json::from_str::<[f32; 4]>(&s))
                .transpose()?;
            ensure!(
                unsafe {
                    ams_write(
                        h,
                        id.as_ptr(),
                        scope.as_ptr(),
                        null(),
                        v.as_ref().map_or(null(), |v| v.as_ptr()),
                    )
                },
                "vector write"
            );
        }
        drop(rows);
        ensure!(unsafe { zvec_collection_flush(h) } == 0, "vector flush");
        self.db.execute("DELETE FROM pending_vectors", [])?;
        Ok(())
    }

    pub fn vector_search(
        &mut self,
        vector: &[f32; 4],
        p: &str,
        global: bool,
        n: usize,
    ) -> Result<Value> {
        let h = self.vector_handle()?;
        self.flush_pending_vectors()?;
        let filter = CString::new(if p == "*" {
            String::new()
        } else if global && !p.is_empty() {
            format!("scope_key = '{}' OR scope_key = 'global'", scope_key(p))
        } else {
            format!("scope_key = '{}'", scope_key(p))
        })?;
        let mut ids = vec![0; n];
        let mut scores = vec![0.0; n];
        let count = unsafe {
            ams_search(
                h,
                filter.as_ptr(),
                null(),
                vector.as_ptr(),
                n as i32,
                ids.as_mut_ptr(),
                scores.as_mut_ptr(),
            )
        };
        ensure!(count >= 0, "vector query");
        let mut items = vec![];
        for i in 0..count as usize {
            let mut item = self.item(ids[i])?;
            item["distance"] = json!(scores[i]);
            items.push(item);
        }
        Ok(json!({"mode":"zvec_flat_l2","items":items}))
    }
}
