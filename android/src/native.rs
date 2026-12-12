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
pub const BATCH: usize = 32;
#[derive(Clone, Copy)]
enum Kind {
    Text,
    Vector,
}
impl Kind {
    fn pending(self, db: &Connection) -> Result<bool> {
        let sql = match self {
            Self::Text => "SELECT EXISTS(SELECT 1 FROM pending_fts)",
            Self::Vector => "SELECT EXISTS(SELECT 1 FROM pending_vectors)",
        };
        Ok(db.query_row(sql, [], |r| r.get(0))?)
    }
    fn open(self, db: &Connection) -> Result<Index> {
        let (ext, rebuild) = match self {
            Self::Text => (
                "zvec",
                "INSERT OR IGNORE INTO pending_fts SELECT id FROM memory WHERE category='fact'",
            ),
            Self::Vector => (
                "flat4",
                "INSERT OR IGNORE INTO pending_vectors SELECT id FROM embeddings",
            ),
        };
        let path = format!("{}.{ext}", db.path().unwrap());
        let name = CString::new(path.as_str())?;
        let create = !std::path::Path::new(&path).exists();
        if create {
            db.execute(rebuild, [])?;
        }
        let handle = unsafe { ams_open(name.as_ptr(), create, matches!(self, Self::Vector)) };
        Ok(Index(NonNull::new(handle).ok_or(anyhow::anyhow!("open"))?))
    }

    fn sync(self, db: &Connection, h: Handle) -> Result<()> {
        let (select,ack)=match self{
            Self::Text=>("SELECT q.id,m.p,m.body,NULL FROM pending_fts q LEFT JOIN memory m ON m.id=q.id AND m.category='fact' ORDER BY q.id LIMIT ?","DELETE FROM pending_fts WHERE id<=?"),
            Self::Vector=>("SELECT q.id,m.p,NULL,e.data FROM pending_vectors q LEFT JOIN embeddings e ON e.id=q.id LEFT JOIN memory m ON m.id=q.id ORDER BY q.id LIMIT ?","DELETE FROM pending_vectors WHERE id<=?"),
        };
        // The worker owns the only connection. A failed write, flush or acknowledgement
        // leaves the whole current page available for idempotent replay.
        let mut stmt = db.prepare_cached(select)?;
        loop {
            let mut rows = stmt.query([BATCH])?;
            let mut last = None;
            let mut count = 0;
            while let Some(row) = rows.next()? {
                let id: i64 = row.get(0)?;
                last = Some(id);
                count += 1;
                let pk = CString::new(id.to_string())?;
                let p = row.get::<_, Option<String>>(1)?;
                let scope = CString::new(scope_key(p.as_deref().unwrap_or("")))?;
                let text = row
                    .get::<_, Option<String>>(2)?
                    .map(CString::new)
                    .transpose()?;
                let vector = row.get::<_, Option<[u8; 16]>>(3)?.map(schema::decode);
                ensure!(
                    unsafe {
                        ams_write(
                            h,
                            pk.as_ptr(),
                            scope.as_ptr(),
                            text.as_ref().map_or(null(), |x| x.as_ptr()),
                            vector.as_ref().map_or(null(), |x| x.as_ptr()),
                        )
                    },
                    "index write"
                );
            }
            drop(rows);
            let Some(id) = last else { break };
            ensure!(unsafe { zvec_collection_flush(h) } == 0, "index flush");
            db.execute(ack, [id])?;
            if count < BATCH {
                break;
            }
        }
        Ok(())
    }
}
impl Store {
    fn ready(&mut self, kind: Kind) -> Result<Handle> {
        let slot = match kind {
            Kind::Text => &mut self.native,
            Kind::Vector => &mut self.vectors,
        };
        if slot.is_none() {
            *slot = Some(kind.open(&self.db)?)
        }
        let handle = slot.as_ref().unwrap().0.as_ptr();
        if let Err(err) = kind.sync(&self.db, handle) {
            *slot = None;
            return Err(err);
        }
        Ok(handle)
    }
    pub fn background_sync(&mut self) {
        for kind in [Kind::Text, Kind::Vector] {
            if let Ok(true) = kind.pending(&self.db) {
                // Best effort after durable commit. Reads retry and surface failures.
                let _ = self.ready(kind);
            }
        }
    }
    pub fn native_hits(
        &mut self,
        q: &str,
        scopes: &[String],
        current: &str,
        n: usize,
    ) -> Result<Vec<(i64, f64, bool)>> {
        let h = self.ready(Kind::Text)?;
        let mut hits = vec![];
        let q = CString::new(q)?;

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
    pub fn vector_search(
        &mut self,
        vector: &[f32; 4],
        p: &str,
        global: bool,
        n: usize,
    ) -> Result<Value> {
        let h = self.ready(Kind::Vector)?;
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
        let hits: Vec<_> = (0..count as usize)
            .map(|i| (ids[i], scores[i] as f64, false))
            .collect();
        let items = self.hydrate(&hits, p, global, n, "distance")?;
        Ok(json!({"mode":"zvec_flat_l2","items":items}))
    }
}
