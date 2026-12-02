//! The store's database: the user's own SurrealDB server ([`server`]), started on the store's
//! SurrealKV datastore, and a client for SurrealDB's RPC protocol. No part of SurrealDB is compiled
//! into this crate. Requests are HTTP `POST /rpc` with CBOR bodies ([`cbor`]), the encoding of
//! SurrealDB's own SDKs: its JSON format reads strings that look like datetimes or record IDs as those
//! types, which would change stored documents.
mod cbor;
mod server;

use anyhow::{anyhow, bail, ensure, Context, Result};
use bytes::Bytes;
use ciborium::Value as Cbor;
use reqwest::header::{ACCEPT, CONTENT_TYPE};
use reqwest::StatusCode;
use serde_json::Value;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

pub use server::INSTALL_HINT;

const NAMESPACE: &str = "memory";
const DATABASE: &str = "main";
const USER: &str = "root";
const CBOR: &str = "application/cbor";
/// Root tokens expire after an hour; sign in again well before. Wall-clock time, so that a laptop's
/// sleep counts.
const TOKEN_AGE: Duration = Duration::from_secs(30 * 60);
/// RPC error code of an invalid or expired token.
const INVALID_AUTH: i128 = -32002;
/// What SurrealDB reports for each statement of a failed transaction other than the one that failed.
const NOT_EXECUTED: &str = "The query was not executed due to a failed transaction";
/// How SurrealDB ends the error of a transaction that lost a write conflict: it was rolled back whole.
const RETRYABLE: &str = "This transaction can be retried";
/// Sends of one transaction that keeps losing write conflicts, the first included.
const TRANSACTION_ATTEMPTS: u64 = 5;

/// Where the store's SurrealDB runs.
pub enum Surreal {
    /// Start this `surreal` executable (a bare name is looked up on PATH) on the store's own
    /// SurrealKV datastore, `<root>/db`, and stop it with the store.
    Start(PathBuf),
    /// Use a SurrealDB server that is already running, such as one a host runs as a shared system
    /// service, in a namespace and database of the store's own. The store neither starts nor stops it,
    /// and its data lives in that server's datastore.
    Connect(Remote),
}

/// An already-running SurrealDB server and how the store signs in to it. The caller validates the
/// fields (`ServiceConfig::validate`): an http(s) URL without a trailing slash, and namespace and
/// database names of letters, digits and `_`.
#[derive(Clone)]
pub struct Remote {
    pub url: String,
    /// A root user of the server, and its password.
    pub user: String,
    pub password: String,
    pub namespace: String,
    pub database: String,
}

impl std::fmt::Debug for Remote {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Remote")
            .field("url", &self.url)
            .field("user", &self.user)
            .field("namespace", &self.namespace)
            .field("database", &self.database)
            .finish_non_exhaustive()
    }
}

/// The server behind an open store.
enum Server {
    Owned(server::Server),
    /// An already-running server, by its URL.
    Remote(String),
}

/// How often a remote server's `/health` is read, and how many failures in a row mean it is gone.
const REMOTE_POLL: Duration = Duration::from_secs(5);
const REMOTE_FAILURES: u32 = 3;

/// Whether a server's `/version` ("surrealdb-3.3.5") is a release the store runs on: 3.2 up to the next major.
fn supported_version(text: &str) -> bool {
    let word = text.trim();
    let word = word.strip_prefix("surrealdb-").unwrap_or(word);
    let mut parts = word.split(['.', '-', '+']).map(|p| p.parse::<u64>().ok());
    matches!((parts.next().flatten(), parts.next().flatten()), (Some(3), Some(minor)) if minor >= 2)
}

/// Refuse a remote server outside the supported releases before touching its data.
async fn check_remote_version(http: &reqwest::Client, url: &str) -> Result<()> {
    let text = http
        .get(format!("{url}/version"))
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .with_context(|| format!("the SurrealDB server at {url} does not answer"))?
        .text()
        .await?;
    ensure!(
        supported_version(&text),
        "the SurrealDB server at {url} is {}; the store needs SurrealDB 3.2 or a later 3.x",
        text.trim()
    );
    Ok(())
}

/// Completes once the remote server has failed `/health` `REMOTE_FAILURES` times in a row.
async fn remote_exited(url: &str) -> String {
    let http = match reqwest::Client::builder()
        .no_proxy()
        .timeout(REMOTE_POLL)
        .build()
    {
        Ok(http) => http,
        Err(e) => return format!("cannot watch the SurrealDB server at {url}: {e}"),
    };
    let mut failures = 0;
    loop {
        tokio::time::sleep(REMOTE_POLL).await;
        let ok = http
            .get(format!("{url}/health"))
            .send()
            .await
            .is_ok_and(|r| r.status().is_success());
        failures = if ok { 0 } else { failures + 1 };
        if failures == REMOTE_FAILURES {
            return format!("the SurrealDB server at {url} stopped answering /health");
        }
    }
}

/// A SurrealDB server on the store's datastore and a client signed in to it as root.
pub struct Database {
    server: Server,
    http: reqwest::Client,
    rpc: String,
    user: String,
    password: String,
    namespace: String,
    database: String,
    token: tokio::sync::Mutex<Option<(String, SystemTime)>>,
    ids: AtomicU64,
    /// Held while the store is open: one daemon per datastore.
    _lock: std::fs::File,
}

/// One result per statement of a query.
pub struct Response(Vec<Option<std::result::Result<Value, String>>>);

impl Database {
    /// Start `surreal` on `root/db`, or connect to a running server, and sign in. `root` holds the lock
    /// that keeps a second daemon out (`db.lock`) and, for a started server, the datastore's root
    /// password (`db.password`, created with the datastore). A datastore without a root user, such as
    /// one written by an earlier embedded version, gets one with that password when its server first
    /// starts.
    pub async fn open(root: &Path, surreal: &Surreal) -> Result<Self> {
        std::fs::create_dir_all(root)
            .with_context(|| format!("cannot create {}", root.display()))?;
        let root = std::path::absolute(root)?;
        let lock = lock(&root.join("db.lock"))?;
        let http = reqwest::Client::builder()
            .no_proxy()
            .connect_timeout(Duration::from_secs(5))
            .build()?;
        let (server, url, user, password, namespace, database) = match surreal {
            Surreal::Start(program) => {
                let password = password(&root.join("db.password"))?;
                let server = server::Server::start(program, &root.join("db"), &password).await?;
                let url = server.url.clone();
                let names = (NAMESPACE.to_string(), DATABASE.to_string());
                (
                    Server::Owned(server),
                    url,
                    USER.to_string(),
                    password,
                    names.0,
                    names.1,
                )
            }
            Surreal::Connect(remote) => {
                check_remote_version(&http, &remote.url).await?;
                tracing::info!(url = %remote.url, namespace = %remote.namespace,
                    database = %remote.database, "using a running SurrealDB server");
                (
                    Server::Remote(remote.url.clone()),
                    remote.url.clone(),
                    remote.user.clone(),
                    remote.password.clone(),
                    remote.namespace.clone(),
                    remote.database.clone(),
                )
            }
        };
        let db = Self {
            rpc: format!("{url}/rpc"),
            server,
            http,
            user,
            password,
            namespace,
            database,
            token: tokio::sync::Mutex::new(None),
            ids: AtomicU64::new(1),
            _lock: lock,
        };
        db.token(true).await.with_context(|| match &db.server {
            Server::Owned(_) => format!(
                "cannot sign in to SurrealDB as root with the password in {}; restore that file from \
                 the backup of this data directory",
                root.join("db.password").display()
            ),
            Server::Remote(url) => format!(
                "cannot sign in to the SurrealDB server at {url} as {} with the password given",
                db.user
            ),
        })?;
        // Requests select the namespace and database by header; only `USE` creates them in a new
        // datastore, as the SDK's `use_ns`/`use_db` did.
        db.query(
            &format!("USE NS {} DB {}", db.namespace, db.database),
            vec![],
        )
        .await?
        .check()
        .context("select the store's namespace and database")?;
        Ok(db)
    }

    /// Run `sql` (statements separated by `;`) with variables `vars` (names without `$`).
    pub async fn query(&self, sql: &str, vars: Vec<(String, Value)>) -> Result<Response> {
        self.run(self.body(sql, vars)?).await
    }

    /// Run `sql`, one `BEGIN … COMMIT` transaction, with variables `vars`. SurrealDB rolls back a
    /// transaction that loses a write conflict and says it can be retried; it is sent again, after a
    /// short pause, up to `TRANSACTION_ATTEMPTS` sends in all.
    pub async fn transaction(&self, sql: &str, vars: Vec<(String, Value)>) -> Result<Response> {
        let body = self.body(sql, vars)?;
        let mut attempt = 1;
        loop {
            let response = self.run(body.clone()).await?;
            if attempt == TRANSACTION_ATTEMPTS || !response.lost_write_conflict() {
                return Ok(response);
            }
            tracing::debug!(
                attempt,
                "transaction lost a write conflict; sending it again"
            );
            tokio::time::sleep(Duration::from_millis(10 * attempt)).await;
            attempt += 1;
        }
    }

    fn body(&self, sql: &str, vars: Vec<(String, Value)>) -> Result<Bytes> {
        let vars = vars
            .into_iter()
            .map(|(k, v)| (Cbor::Text(k), cbor::from_json(v)))
            .collect();
        Ok(Bytes::from(request(
            self.ids.fetch_add(1, Ordering::Relaxed),
            "query",
            vec![cbor::text(sql), Cbor::Map(vars)],
        )?))
    }

    async fn run(&self, body: Bytes) -> Result<Response> {
        let reply = match self
            .send(body.clone(), Some(&self.token(false).await?))
            .await
        {
            // The query did not run; a fresh token fixes an expired one.
            Err(Failure::Auth(_)) => self.send(body, Some(&self.token(true).await?)).await,
            reply => reply,
        };
        let Cbor::Array(statements) = reply.map_err(Failure::into_error)? else {
            bail!("SurrealDB answered a query with something other than a list of results");
        };
        statements
            .into_iter()
            .map(statement)
            .collect::<Result<_>>()
            .map(Response)
    }

    /// Stop the server and wait until it has released the datastore.
    pub async fn shutdown(&self) {
        if let Server::Owned(server) = &self.server {
            server.stop().await;
        }
    }

    /// Completes once the server has exited, with how it exited.
    pub async fn exited(&self) -> String {
        match &self.server {
            Server::Owned(server) => server.exited().await,
            Server::Remote(url) => remote_exited(url).await,
        }
    }

    /// The root token, signing in when there is none, it is old or `renew` asks for a new one.
    async fn token(&self, renew: bool) -> Result<String> {
        let mut token = self.token.lock().await;
        if let Some((value, issued)) = &*token {
            let age = SystemTime::now()
                .duration_since(*issued)
                .unwrap_or(TOKEN_AGE);
            if !renew && age < TOKEN_AGE {
                return Ok(value.clone());
            }
        }
        let credentials = Cbor::Map(vec![
            (cbor::text("user"), cbor::text(&self.user)),
            (cbor::text("pass"), cbor::text(&self.password)),
        ]);
        let body = Bytes::from(request(
            self.ids.fetch_add(1, Ordering::Relaxed),
            "signin",
            vec![credentials],
        )?);
        let value = match self.send(body, None).await.map_err(Failure::into_error)? {
            Cbor::Text(value) => value,
            // An access method with refresh tokens answers {access, refresh}.
            Cbor::Map(mut fields) => match cbor::take(&mut fields, "access") {
                Some(Cbor::Text(value)) => value,
                _ => bail!("SurrealDB signin returned no token"),
            },
            _ => bail!("SurrealDB signin returned no token"),
        };
        *token = Some((value.clone(), SystemTime::now()));
        Ok(value)
    }

    async fn send(&self, body: Bytes, token: Option<&str>) -> Result<Cbor, Failure> {
        let mut request = self
            .http
            .post(&self.rpc)
            .header(CONTENT_TYPE, CBOR)
            .header(ACCEPT, CBOR)
            .header("surreal-ns", &self.namespace)
            .header("surreal-db", &self.database)
            .body(body);
        if let Some(token) = token {
            request = request.bearer_auth(token);
        }
        let response = request
            .send()
            .await
            .map_err(|e| Failure::Other(anyhow!(e).context("SurrealDB request failed")))?;
        let status = response.status();
        let bytes = response
            .bytes()
            .await
            .map_err(|e| Failure::Other(anyhow!(e).context("SurrealDB response")))?;
        let Ok(Cbor::Map(mut reply)) = ciborium::from_reader::<Cbor, _>(&bytes[..]) else {
            let text = String::from_utf8_lossy(&bytes[..bytes.len().min(300)]).into_owned();
            let error = anyhow!("SurrealDB answered HTTP {status}: {}", text.trim());
            return Err(if status == StatusCode::UNAUTHORIZED {
                Failure::Auth(error)
            } else {
                Failure::Other(error)
            });
        };
        if let Some(error) = cbor::take(&mut reply, "error") {
            let (code, message) = match error {
                Cbor::Map(mut fields) => (
                    match cbor::take(&mut fields, "code") {
                        Some(Cbor::Integer(code)) => i128::from(code),
                        _ => 0,
                    },
                    match cbor::take(&mut fields, "message") {
                        Some(Cbor::Text(message)) => message,
                        _ => "unknown error".into(),
                    },
                ),
                other => (0, cbor::to_json(other).to_string()),
            };
            let error = anyhow!("SurrealDB: {message}");
            return Err(
                if code == INVALID_AUTH || status == StatusCode::UNAUTHORIZED {
                    Failure::Auth(error)
                } else {
                    Failure::Other(error)
                },
            );
        }
        cbor::take(&mut reply, "result").ok_or_else(|| {
            Failure::Other(anyhow!("SurrealDB answered HTTP {status} without a result"))
        })
    }
}

enum Failure {
    /// Rejected before running: no valid token.
    Auth(anyhow::Error),
    Other(anyhow::Error),
}

impl Failure {
    fn into_error(self) -> anyhow::Error {
        match self {
            Failure::Auth(e) | Failure::Other(e) => e,
        }
    }
}

impl Response {
    /// The error of the statement that failed, if any did. The other statements of a failed transaction
    /// only say that it failed, so they are reported only when no statement says why.
    pub fn check(self) -> Result<Self> {
        {
            let mut errors = self.errors();
            if let Some(message) = errors
                .clone()
                .find(|message| *message != NOT_EXECUTED)
                .or_else(|| errors.next())
            {
                bail!("{message}");
            }
        }
        Ok(self)
    }

    /// Whether a transaction of the query lost a write conflict, and so changed nothing.
    fn lost_write_conflict(&self) -> bool {
        self.errors().any(|message| message.contains(RETRYABLE))
    }

    fn errors(&self) -> impl Iterator<Item = &String> + Clone {
        self.0.iter().flatten().filter_map(|r| r.as_ref().err())
    }

    /// Statement `index`'s rows: its array, or its single value; none when it did not run.
    pub fn take(&mut self, index: usize) -> Result<Vec<Value>> {
        match self.0.get_mut(index).and_then(Option::take) {
            None => Ok(Vec::new()),
            Some(Err(message)) => bail!("{message}"),
            Some(Ok(Value::Array(rows))) => Ok(rows),
            Some(Ok(value)) => Ok(vec![value]),
        }
    }
}

/// One statement's `{status, result}`: its value, or for `ERR` its error message.
fn statement(value: Cbor) -> Result<Option<std::result::Result<Value, String>>> {
    let Cbor::Map(mut fields) = value else {
        bail!("SurrealDB returned a statement result that is not an object");
    };
    let result = cbor::take(&mut fields, "result").map_or(Value::Null, cbor::to_json);
    Ok(Some(match cbor::take(&mut fields, "status") {
        Some(Cbor::Text(status)) if status == "OK" => Ok(result),
        _ => Err(match result {
            Value::String(message) => message,
            other => other.to_string(),
        }),
    }))
}

fn request(id: u64, method: &str, params: Vec<Cbor>) -> Result<Vec<u8>> {
    let mut body = Vec::new();
    ciborium::into_writer(
        &Cbor::Map(vec![
            (cbor::text("id"), Cbor::Integer(id.into())),
            (cbor::text("method"), cbor::text(method)),
            (cbor::text("params"), Cbor::Array(params)),
        ]),
        &mut body,
    )
    .context("encode a SurrealDB request")?;
    Ok(body)
}

/// Lock `path` for as long as the returned file is open.
fn lock(path: &Path) -> Result<std::fs::File> {
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
        .with_context(|| format!("cannot open {}", path.display()))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(std::fs::TryLockError::WouldBlock) => bail!(
            "{} is in use by another agent-memoryd; do not run two daemons on one data directory",
            path.parent().unwrap_or(path).display()
        ),
        Err(std::fs::TryLockError::Error(e)) => {
            Err(e).with_context(|| format!("cannot lock {}", path.display()))
        }
    }
}

/// The root password in `path`, created (mode 0600) from 32 random bytes when the file is missing.
fn password(path: &Path) -> Result<String> {
    match std::fs::read_to_string(path) {
        Ok(text) => {
            let password = text.trim();
            ensure!(!password.is_empty(), "{} is empty", path.display());
            return Ok(password.to_string());
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e).with_context(|| format!("cannot read {}", path.display())),
    }
    let mut bytes = [0u8; 32];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut random| random.read_exact(&mut bytes))
        .context("cannot read /dev/urandom")?;
    let password: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
        .open(path)
        .and_then(|mut file| file.write_all(format!("{password}\n").as_bytes()))
        .with_context(|| format!("cannot write {}", path.display()))?;
    Ok(password)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const CONFLICT: &str = "Cannot COMMIT: Transaction conflict: Transaction write conflict. This transaction can be retried";

    fn response(results: &[std::result::Result<&str, &str>]) -> Response {
        Response(
            results
                .iter()
                .map(|r| Some(r.map(|v| json!(v)).map_err(str::to_string)))
                .collect(),
        )
    }

    #[test]
    fn check_reports_the_failed_statement_and_only_a_lost_conflict_is_sent_again() {
        let failed = response(&[Err(NOT_EXECUTED), Err(NOT_EXECUTED), Err(CONFLICT)]);
        assert_eq!(failed.check().err().unwrap().to_string(), CONFLICT);
        let failed = response(&[Err(NOT_EXECUTED)]);
        assert_eq!(failed.check().err().unwrap().to_string(), NOT_EXECUTED);
        assert!(response(&[Ok("done")]).check().is_ok());
        assert!(response(&[Err(NOT_EXECUTED), Err(CONFLICT)]).lost_write_conflict());
        let refused = "Database record `t:1` already exists";
        assert!(!response(&[Err(NOT_EXECUTED), Err(refused)]).lost_write_conflict());
        assert!(!response(&[Ok("done")]).lost_write_conflict());
    }

    #[test]
    fn only_surrealdb_3_2_and_later_3_x_releases_are_supported() {
        assert!(supported_version("surrealdb-3.3.5"));
        assert!(supported_version("surrealdb-3.2.0-beta.1\n"));
        assert!(supported_version("3.10.0"));
        assert!(!supported_version("surrealdb-3.1.9"));
        assert!(!supported_version("surrealdb-2.3.0"));
        assert!(!supported_version("surrealdb-4.0.0"));
        assert!(!supported_version("not a version"));
    }

    #[test]
    fn a_remote_server_is_debugged_without_its_password() {
        let remote = Remote {
            url: "http://127.0.0.1:8000".into(),
            user: "root".into(),
            password: "secret-password".into(),
            namespace: "memory".into(),
            database: "main".into(),
        };
        let shown = format!("{remote:?}");
        assert!(shown.contains("127.0.0.1:8000") && !shown.contains("secret-password"));
    }

    #[tokio::test]
    async fn a_store_on_a_running_server_keeps_to_its_namespace_and_leaves_the_server_running(
    ) -> Result<()> {
        let base = std::env::temp_dir().join(memory_rules::util::new_id("surreal_remote_test"));
        // The server a host would run as a shared service; here one store starts it.
        let host = Database::open(&base.join("host"), &Surreal::Start("surreal".into())).await?;
        let remote = Remote {
            url: host.rpc.trim_end_matches("/rpc").to_string(),
            user: USER.into(),
            password: host.password.clone(),
            namespace: "shared".into(),
            database: "store".into(),
        };
        let store = base.join("store");
        let db = Database::open(&store, &Surreal::Connect(remote.clone())).await?;
        db.query("CREATE t:1 SET v = 'remote'", vec![])
            .await?
            .check()?;
        // The host's own namespace and database do not see the store's table.
        let mut other = host.query("SELECT VALUE v FROM t", vec![]).await?;
        match other.take(0) {
            Ok(rows) => assert!(rows.is_empty()),
            Err(e) => assert!(e.to_string().contains("does not exist"), "{e}"),
        }
        // One daemon per data directory, as with a started server.
        assert!(Database::open(&store, &Surreal::Connect(remote.clone()))
            .await
            .is_err());
        // Closing the store leaves the server running and the data in it.
        db.shutdown().await;
        drop(db);
        let reopened = Database::open(&store, &Surreal::Connect(remote.clone())).await?;
        let mut value = reopened.query("SELECT VALUE v FROM t:1", vec![]).await?;
        assert_eq!(value.take(0)?, [json!("remote")]);
        let wrong = Remote {
            password: "wrong".into(),
            ..remote
        };
        let refused = Database::open(&base.join("wrong"), &Surreal::Connect(wrong)).await;
        assert!(format!("{:#}", refused.err().unwrap()).contains("cannot sign in"));
        drop(reopened);
        host.shutdown().await;
        drop(host);
        std::fs::remove_dir_all(base)?;
        Ok(())
    }

    #[tokio::test]
    async fn a_transaction_that_loses_a_write_conflict_is_sent_again() -> Result<()> {
        let dir = std::env::temp_dir().join(memory_rules::util::new_id("surreal_conflict_test"));
        let db = Database::open(&dir, &Surreal::Start("surreal".into())).await?;
        db.query("CREATE t:1 SET v = 0", vec![]).await?.check()?;
        // The update commits while the transaction sleeps; the transaction then loses the conflict.
        let slow = "BEGIN TRANSACTION; UPDATE t:1 SET v = 1; SLEEP 300ms; COMMIT TRANSACTION;";
        let race = || async {
            tokio::time::sleep(Duration::from_millis(100)).await;
            db.query("UPDATE t:1 SET v = 2", vec![]).await?.check()
        };
        let (once, raced) = tokio::join!(db.query(slow, vec![]), race());
        raced?;
        let lost = once?.check().err().unwrap().to_string();
        assert!(lost.contains(RETRYABLE), "{lost}");
        let (again, raced) = tokio::join!(db.transaction(slow, vec![]), race());
        raced?;
        again?.check()?;
        let mut value = db.query("SELECT VALUE v FROM t:1", vec![]).await?;
        assert_eq!(value.take(0)?, [json!(1)]);
        db.shutdown().await;
        drop(db);
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }
}
