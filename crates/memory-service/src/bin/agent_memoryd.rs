//! `agent-memoryd` — 共享记忆库 daemon.
//!
//!   agent-memoryd serve  --data-dir D [--surreal-bin PATH | --surreal-url URL --surreal-password-file PATH] [--env-file .env] [--outbox [PATH]] [--ui-dir PATH] [--installer PATH] [--model-provider api|self-hosted] [--embed-url U] [--rerank-url U] [--port 8765] [--prompt-variant zh|en] [--no-reranker]
//!   agent-memoryd mcp    [--url http://127.0.0.1:8765] [--platform claude-code]   (stdio MCP shim, 10 tools)
//!   agent-memoryd hook   capture | codex-notify | recall ...   (commands agent hosts run as hooks)
//!   agent-memoryd outbox status | drain | enqueue ...           (local dialogue outbox)
//!   agent-memoryd import plan | propose | show | apply | status | rollback | prompt ...   (a host's existing memories)
//!   agent-memoryd service install | uninstall | status ...     (LaunchAgent / systemd user unit for serve)
//!   agent-memoryd reindex --vector | --all [--url ...]
//!   agent-memoryd consolidate --project P --dry-run | --apply RUN | --rollback RUN [--url ...]
use clap::{error::ErrorKind, Parser, Subcommand};
use memory_service::harness::{self, import::ImportCmd, outbox::Outbox, HookCmd, OutboxCmd};
use memory_service::runtime::instance::Instance;
use memory_service::service::{self, ServiceCmd};
use memory_service::settings;
use memory_service::{config::ServiceConfig, envfile, http, llm::Llm, models::ModelHub, Engine};
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;

#[cfg(all(not(target_env = "msvc"), not(target_os = "windows")))]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

#[derive(Parser)]
#[command(name = "agent-memoryd", about = "Memory memory daemon")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Run the daemon (HTTP POST /v1/{name})
    Serve {
        #[arg(long, env = "MEMORY_DATA_DIR", default_value = "./memory-data")]
        data_dir: PathBuf,
        /// SurrealDB 3.x `surreal` executable the daemon starts to serve its store
        /// [default: `surreal` on PATH]
        #[arg(long, env = "MEMORY_SURREAL_BIN", value_name = "PATH")]
        surreal_bin: Option<PathBuf>,
        /// A SurrealDB 3.x server that is already running (http://127.0.0.1:8000) to use instead of
        /// starting `surreal`; the store lives in its own namespace and database there
        #[arg(long, env = "MEMORY_SURREAL_URL", value_name = "URL")]
        surreal_url: Option<String>,
        /// Root user to sign in to --surreal-url with [default: root]
        #[arg(long, env = "MEMORY_SURREAL_USER", value_name = "USER")]
        surreal_user: Option<String>,
        /// File holding that user's password (required with --surreal-url)
        #[arg(long, env = "MEMORY_SURREAL_PASSWORD_FILE", value_name = "PATH")]
        surreal_password_file: Option<PathBuf>,
        /// Namespace of the store on --surreal-url [default: memory]
        #[arg(long, env = "MEMORY_SURREAL_NAMESPACE", value_name = "NAME")]
        surreal_namespace: Option<String>,
        /// Database of the store on --surreal-url [default: main]
        #[arg(long, env = "MEMORY_SURREAL_DATABASE", value_name = "NAME")]
        surreal_database: Option<String>,
        #[arg(long, default_value = "127.0.0.1")]
        host: String,
        #[arg(long, default_value_t = 8765)]
        port: u16,
        #[arg(long, env = "MEMORY_PROMPT_VARIANT", default_value = "zh")]
        prompt_variant: String,
        /// Embedding/rerank source: `api` (hosted, key in MEMORY_MODEL_API_KEY or QWEN_API_KEY; default)
        /// or `self-hosted` (user-run llama-server processes)
        #[arg(long, env = "MEMORY_MODEL_PROVIDER")]
        model_provider: Option<String>,
        /// Embedding base URL [default: hosted compatible-mode/v1, or http://127.0.0.1:8081 when self-hosted]
        #[arg(long, env = "MEMORY_EMBED_URL")]
        embed_url: Option<String>,
        /// Rerank base URL [default: hosted compatible-api/v1, or http://127.0.0.1:8082 when self-hosted]
        #[arg(long, env = "MEMORY_RERANK_URL")]
        rerank_url: Option<String>,
        /// Hosted embedding model (api provider) [default: qwen3.7-text-embedding-flash]
        #[arg(long, env = "MEMORY_EMBED_MODEL")]
        embed_model: Option<String>,
        /// Hosted rerank model (api provider) [default: qwen3.7-text-rerank]
        #[arg(long, env = "MEMORY_RERANK_MODEL")]
        rerank_model: Option<String>,
        #[arg(long)]
        no_reranker: bool,
        #[arg(long, env = "LLM_MODEL", default_value = "qwen3.8-flash")]
        llm_model: String,
        #[arg(
            long,
            env = "QWEN_BASE_URL",
            default_value = "https://maas.qianwenaiapi.com/compatible-mode/v1"
        )]
        llm_base_url: String,
        #[arg(long, env = "LLM_MAX_CONCURRENCY", default_value_t = 24)]
        llm_concurrency: usize,
        /// Optional JSON file overriding ServiceConfig fields (camelCase)
        #[arg(long)]
        config: Option<PathBuf>,
        /// Memory algorithm; only mem0 is supported.
        #[arg(long, env = "MEMORY_STRATEGY")]
        memory_strategy: Option<String>,
        #[arg(long, env = "LOG_LEVEL", default_value = "info")]
        log_level: String,
        /// Read QWEN_API_KEY, QWEN_BASE_URL, LLM_MODEL, MEMORY_STRATEGY and the MEMORY_MODEL_*,
        /// MEMORY_EMBED_*, MEMORY_RERANK_* and MEMORY_SURREAL_* (except MEMORY_SURREAL_BIN) settings
        /// from this dotenv file as data; a non-empty environment variable takes precedence
        #[arg(long, value_name = "PATH")]
        env_file: Option<PathBuf>,
        /// Upload captured dialogue from this outbox (default path when given without one)
        #[arg(long, value_name = "PATH", num_args = 0..=1)]
        outbox: Option<Option<PathBuf>>,
        /// Serve the web UI's build output (a directory with index.html) under /ui
        #[arg(long, env = "MEMORY_UI_DIR", value_name = "PATH")]
        ui_dir: Option<PathBuf>,
        /// Launcher of the installer copy the web UI runs to connect agent platforms
        #[arg(long, value_name = "PATH")]
        installer: Option<PathBuf>,
    },
    /// MCP stdio shim exposing ten memory tools; forwards to a running daemon
    Mcp {
        #[arg(long, default_value = "http://127.0.0.1:8765")]
        url: String,
        #[arg(long, default_value = "mcp")]
        platform: String,
    },
    /// Commands agent hosts run as hooks: dialogue capture and automatic recall
    #[command(subcommand)]
    Hook(HookCmd),
    /// Local dialogue outbox: receipts, a standalone uploader and manual enqueue
    #[command(subcommand)]
    Outbox(OutboxCmd),
    /// Import the memories a host already keeps: plan from its files, propose, review, apply or roll back
    #[command(subcommand)]
    Import(ImportCmd),
    /// Run `serve` as a LaunchAgent (macOS) or systemd user unit (Linux); writes only with --apply
    #[command(subcommand)]
    Service(ServiceCmd),
    /// Re-embed every memory on a running daemon (`--vector` and `--all` are the same)
    Reindex {
        #[arg(long, default_value = "http://127.0.0.1:8765")]
        url: String,
        #[arg(long)]
        vector: bool,
        #[arg(long)]
        all: bool,
    },
    /// Propose, apply or roll back a consolidation run on a running daemon and print it. Proposing and
    /// applying require `consolidationEnabled` in the daemon's configuration.
    #[command(group(clap::ArgGroup::new("action").required(true).args(["dry_run", "apply", "rollback"])))]
    Consolidate {
        #[arg(long, default_value = "http://127.0.0.1:8765")]
        url: String,
        /// Project whose facts a dry run clusters
        #[arg(long, requires = "dry_run")]
        project: Option<String>,
        /// Propose ops for --project and store the run; writes no memory
        #[arg(long, requires = "project")]
        dry_run: bool,
        /// Apply a proposed run's ops, one transaction per op
        #[arg(long, value_name = "RUN")]
        apply: Option<String>,
        /// Undo an applied run's ops, newest first; ops changed since stay applied
        #[arg(long, value_name = "RUN")]
        rollback: Option<String>,
    },
}

/// On SIGINT, SIGTERM or SIGHUP stop the store's SurrealDB server before exiting, so that a restart
/// finds the datastore released; when the server exits, exit too, so the service manager restarts both.
async fn supervise(eng: Arc<Engine>, store: Arc<Instance>) {
    tokio::select! {
        signal = stop_signal() => {
            tracing::info!("{signal}: stopping the store's SurrealDB server");
            eng.shutdown().await;
            std::process::exit(0);
        }
        reason = store.store.database_exited() => {
            if settings::RESTARTING.load(std::sync::atomic::Ordering::SeqCst) {
                // Saved model settings: the restart stopped it and replaces this process.
                return std::future::pending().await;
            }
            tracing::error!("the store's SurrealDB server stopped: {reason}");
            std::process::exit(1);
        }
    }
}

/// The first stop signal to arrive.
async fn stop_signal() -> &'static str {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        // A handler that cannot be installed leaves that signal's default action in place.
        let arrives = |kind| async move {
            match signal(kind) {
                Ok(mut signal) => {
                    signal.recv().await;
                }
                Err(_) => std::future::pending().await,
            }
        };
        tokio::select! {
            _ = arrives(SignalKind::interrupt()) => "SIGINT",
            _ = arrives(SignalKind::terminate()) => "SIGTERM",
            _ = arrives(SignalKind::hangup()) => "SIGHUP",
        }
    }
    #[cfg(not(unix))]
    {
        if tokio::signal::ctrl_c().await.is_err() {
            std::future::pending::<()>().await;
        }
        "Ctrl-C"
    }
}

/// Parse the command line. A hook never exits 2, which would block the host's prompt: argument
/// errors make recall print `{}` and exit 0, and the collector exit 1.
fn parse() -> Cli {
    let args: Vec<OsString> = std::env::args_os().collect();
    match Cli::try_parse_from(&args) {
        Ok(cli) => cli,
        Err(e) if matches!(e.kind(), ErrorKind::DisplayHelp | ErrorKind::DisplayVersion) => {
            e.exit()
        }
        Err(e) => match (
            args.get(1).and_then(|a| a.to_str()),
            args.get(2).and_then(|a| a.to_str()),
        ) {
            (Some("hook"), Some("recall")) => harness::recall::invalid_arguments(&e),
            (Some("hook"), _) => {
                let _ = e.print();
                std::process::exit(1)
            }
            _ => e.exit(),
        },
    }
}

fn main() -> anyhow::Result<()> {
    let mut cli = parse();
    let mut env_keys = Vec::new();
    if let Cmd::Serve {
        env_file: Some(path),
        ..
    } = &cli.cmd
    {
        // Before the runtime starts: clap reads these variables, so parse again once they are set.
        env_keys = envfile::apply(path)?;
        cli = parse();
    }
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_stack_size(16 * 1024 * 1024)
        .build()?;
    rt.block_on(async move {
        match cli.cmd {
            Cmd::Serve {
                data_dir,
                surreal_bin,
                surreal_url,
                surreal_user,
                surreal_password_file,
                surreal_namespace,
                surreal_database,
                host,
                port,
                prompt_variant,
                model_provider,
                embed_url,
                rerank_url,
                embed_model,
                rerank_model,
                no_reranker,
                llm_model,
                llm_base_url,
                llm_concurrency,
                config,
                memory_strategy,
                log_level,
                env_file,
                outbox,
                ui_dir,
                installer,
            } => {
                let bind_address: std::net::IpAddr = host.parse()?;
                anyhow::ensure!(bind_address.is_loopback(), "only loopback binding is supported; remote access requires an authenticated gateway");
                tracing_subscriber::fmt()
                    .with_env_filter(&log_level)
                    .with_writer(std::io::stderr)
                    .init();
                if !env_keys.is_empty() {
                    tracing::info!(keys = ?env_keys, "settings read from --env-file");
                }
                // Open before serving so a bad outbox path fails startup instead of every pass.
                let outbox = outbox
                    .map(|path| path.unwrap_or_else(harness::outbox::default_path))
                    .map(|path| Outbox::open(&path).map(|o| (path, o)))
                    .transpose()
                    .map_err(|e| anyhow::anyhow!("--outbox: {e}"))?;
                // An empty value (an unset template line) serves no UI.
                let ui_dir = ui_dir.filter(|p| !p.as_os_str().is_empty());
                if let Some(dir) = &ui_dir {
                    memory_service::api::ui::check_dir(dir)?;
                }
                if let Some(path) = &installer {
                    memory_service::api::platforms::check_installer(path)?;
                }
                let mut cfg = ServiceConfig::default();
                if let Some(p) = config {
                    let over: serde_json::Map<String, serde_json::Value> =
                        serde_json::from_slice(&std::fs::read(p)?)?;
                    let mut base = serde_json::to_value(&cfg)?;
                    for (k, v) in over {
                        base[k] = v;
                    }
                    cfg = serde_json::from_value(base)?;
                }
                cfg.data_dir = data_dir;
                if let Some(surreal) = surreal_bin.filter(|p| !p.as_os_str().is_empty()) {
                    cfg.surreal_bin = surreal;
                }
                // Empty values (an unset `.env` template line) leave the JSON/default value in place.
                let given = |v: Option<String>| v.filter(|v| !v.trim().is_empty());
                if let Some(url) = given(surreal_url) {
                    cfg.surreal_url = Some(url);
                }
                if let Some(user) = given(surreal_user) {
                    cfg.surreal_user = user;
                }
                if let Some(file) = surreal_password_file.filter(|p| !p.as_os_str().is_empty()) {
                    cfg.surreal_password_file = Some(file);
                }
                if let Some(name) = given(surreal_namespace) {
                    cfg.surreal_namespace = name;
                }
                if let Some(name) = given(surreal_database) {
                    cfg.surreal_database = name;
                }
                if let Some(provider) = given(model_provider) {
                    cfg.model_provider = serde_json::from_value(serde_json::json!(provider))?;
                }
                if let Some(url) = given(embed_url) {
                    cfg.embed_url = Some(url);
                }
                if let Some(url) = given(rerank_url) {
                    cfg.rerank_url = Some(url);
                }
                if let Some(model) = given(embed_model) {
                    cfg.embed_model = model;
                }
                if let Some(model) = given(rerank_model) {
                    cfg.rerank_model = model;
                }
                cfg.prompt_variant = prompt_variant;
                cfg.llm_model = llm_model.clone();
                cfg.llm_base_url = llm_base_url.clone();
                cfg.llm_max_concurrency = llm_concurrency;
                if let Some(strategy) = memory_strategy {
                    cfg.memory_strategy = serde_json::from_value(serde_json::json!(strategy))?;
                }
                if no_reranker {
                    cfg.use_reranker = false;
                }
                let launch = settings::Launch {
                    recall_floor: cfg.mem0_recall_floor,
                    ..settings::Launch::new(env_file.as_deref(), env_keys)?
                };
                // The settings the web UI saves: when they do not start, the previous ones are put back.
                let (llm, models) = match async {
                    memory_service::algorithms::validate(&cfg)?;
                    let api_key = std::env::var("QWEN_API_KEY").unwrap_or_default();
                    let llm = Llm::new(
                        &llm_base_url,
                        &api_key,
                        &llm_model,
                        llm_concurrency,
                        cfg.llm_timeout_secs,
                    )?;
                    // The retrieval models may use their own key; the generation key is the fallback.
                    let model_api_key = std::env::var("MEMORY_MODEL_API_KEY")
                        .ok()
                        .filter(|key| !key.is_empty())
                        .unwrap_or(api_key);
                    let models = ModelHub::connect(
                        &cfg,
                        &model_api_key,
                        cfg.use_reranker && cfg.mem0_rerank,
                    )
                    .await?;
                    memory_service::algorithms::settle_models(&mut cfg, &models)?;
                    anyhow::Ok((llm, models))
                }
                .await
                {
                    Ok(started) => started,
                    Err(e) => return Err(settings::failed(&launch, e)),
                };
                settings::started(&launch);
                let algorithm = memory_service::algorithms::select(cfg.memory_strategy);
                let eng = Engine::new(cfg, llm, models, algorithm);
                // open the store eagerly so its workers resume unfinished tasks
                let store = eng.store().await?;
                tokio::spawn(supervise(eng.clone(), store));
                if let Some((path, outbox)) = outbox {
                    tokio::spawn(harness::uploader::run(eng.clone(), path, outbox));
                }
                let listener = tokio::net::TcpListener::bind((host.as_str(), port)).await?;
                let app = http::router(
                    eng.clone(),
                    listener.local_addr()?.port(),
                    ui_dir.as_deref(),
                    installer,
                    Some(launch),
                );
                tracing::info!("agent-memoryd listening on http://{host}:{port}");
                axum::serve(listener, app).await?;
            }
            Cmd::Mcp { url, platform } => {
                memory_service::mcp::run_stdio(&url, &platform).await?;
            }
            Cmd::Hook(cmd) => std::process::exit(harness::hook(cmd).await),
            Cmd::Outbox(cmd) => std::process::exit(harness::outbox(cmd).await),
            Cmd::Import(cmd) => std::process::exit(harness::import::run(cmd).await),
            Cmd::Service(cmd) => std::process::exit(service::run(cmd).await),
            Cmd::Reindex { url, vector, all } => {
                anyhow::ensure!(vector || all, "select --vector or --all");
                let scheduled =
                    harness::admin_command(&url, "reindex", &serde_json::json!({})).await?;
                println!("{scheduled}");
            }
            Cmd::Consolidate {
                url,
                project,
                dry_run: _,
                apply,
                rollback,
            } => {
                let (action, body) = match (project, apply, rollback) {
                    (_, Some(run), _) => ("consolidation_apply", serde_json::json!({"runId": run})),
                    (_, _, Some(run)) => {
                        ("consolidation_rollback", serde_json::json!({"runId": run}))
                    }
                    (project, _, _) => (
                        "consolidate",
                        serde_json::json!({"project": project, "dryRun": true}),
                    ),
                };
                let run = harness::admin_command(&url, action, &body).await?;
                println!("{}", serde_json::to_string_pretty(&run)?);
            }
        }
        Ok(())
    })
}
