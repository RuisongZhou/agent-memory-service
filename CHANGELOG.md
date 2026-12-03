# Changelog

What changed between versions of Agent Memory Service, and what to do when you upgrade. History before this file is in
`git log`.

**No version has been published yet.** The workspace version is 0.1.0. Release archives and the installer's web UI
download exist only for a published version tag (see [Releases](CONTRIBUTING.md#releases)), so install from source,
and install Node.js and npm to get the web UI.

**Upgrading from source:** `git pull`, then `bash scripts/install.sh service --apply`. It rebuilds, replaces the
binary and the web UI and restarts the service, however many platforms are connected. Rerun
`bash scripts/install.sh connect --host HOST --apply`, with your usual options, only for a platform an entry below
names; `connect` is idempotent, so rerunning it is always safe.

## Unreleased

### Upgrade notes

- **The daemon serves Streamable HTTP MCP at `/mcp`.** HTTP-capable clients can use the daemon URL
  directly and set their source label with `?platform=…`. Existing stdio clients can keep their
  configuration. See [MCP client setup](docs/mcp-harness.md#streamable-http).

Each entry says what to do if your checkout or data predates the change.

- **The store can use a SurrealDB server that is already running.** `serve --surreal-url URL
  --surreal-password-file PATH` (or `MEMORY_SURREAL_URL` and `MEMORY_SURREAL_PASSWORD_FILE`, also read from the
  `--env-file`), with optional `--surreal-user`, `--surreal-namespace` and `--surreal-database`, keeps the store in
  its own namespace and database on a server the host runs, for example one shared system service, instead of
  starting `surreal` on `<data root>/store/db`. Nothing to do: without these settings the daemon starts its own
  server as before. Existing data is not moved; to switch, export it from the old datastore and import it into the
  server. See [use a running SurrealDB server](docs/deployment.md#use-a-running-surrealdb-server).
- **The web UI sets the models and installs the self-hosted ones.** A **模型设置** ("Model settings") page (`#/settings`)
  shows the generation, embedding and rerank endpoints, models and keys, and where each setting comes from; keys are
  never sent back to the page. It tests new settings against the real endpoints (the generation endpoint only lists
  its models), writes them to the daemon's `--env-file` and restarts the daemon in place; settings that do not start
  are rolled back to the previous file. A setting given by a flag or an environment variable cannot be changed there.
  `bash scripts/install.sh models --apply`, also on that page, installs llama.cpp (Homebrew on macOS), downloads the
  BGE-M3 and bge-reranker-v2-m3 weights from a pinned commit (about 1.27 GB, resumable, SHA-256 checked) and runs each
  as a user service on `127.0.0.1:8081` and `:8082`. Upgrade with `bash scripts/install.sh service --apply`, which
  installs the installer copy the page uses; a daemon started by hand without `--env-file` shows the settings read-only.
  See [model settings](docs/design/model-settings.md) and [self-hosted retrieval models](docs/self-hosted-models.md).

- **A memory tree exposes records and dialogue turns as a virtual filesystem.** Two new read-only MCP tools and HTTP
  endpoints, `memory_ls` and `memory_read`, allow agents to browse memories hierarchically under `mem://` and inspect
  the dialogue a fact was formed from at level 2. Search results now carry a `uri` placing each record in the tree.
  The web UI also provides a **记忆树** ("Memory tree") page (`#/tree`) to browse the tree with tabs for the three
  levels, and both search results and the memory detail page link directly into it.
  Upgrade with `bash scripts/install.sh service --apply`, which rebuilds the binary (which also serves as the MCP
  bridge), installs the web UI and restarts the service. Then restart or reload each connected client so it discovers the
  new tools. In WorkBuddy, open **Connectors → Custom connector** and enable the two new tools (`memory_ls` and
  `memory_read`). No data migration is required. The installer's offline check (`connect --apply`) now expects the
  bridge to expose exactly ten tools. See [memory tree](docs/design/memory-fs.md) and [API reference](docs/api.md#memory-tree).

- **The web UI recovers open tabs when page files are replaced or unreachable.** Switching pages in an existing tab after
  the UI was rebuilt (`make ui`), reinstalled (`install.sh service --apply`) or while the daemon restarted previously
  resulted in a blank window because newly required chunk files could not be fetched. Routed pages are now wrapped in an
  error boundary that keeps the sidebar and title intact, probes the daemon at `/ui/`, and automatically reloads the tab
  once the service answers (capped to at most once per 30 seconds via `sessionStorage` to avoid reload loops). When
  upgrading, refresh tabs left open from before the upgrade once so they load the new error boundary and reload logic;
  after that, open tabs recover on their own. See [hosting](docs/design/web-ui.md#71-托管方式).

- **The project comes from the session's folder.** No command names a project, and a read that gives no `scope` uses the
  session's project instead of every project: pass `project: "*"` to search them all. Hooks written by earlier
  installers pass `--project` and fail with `unexpected argument '--project'`: rerun `connect` for each platform. An
  earlier Claude Code installation in one workspace also wrote `<workspace>/.claude/settings.local.json` and
  `<workspace>/.mcp.json`; delete their `shared-memory` hook entries and server there. See
  [project routing](docs/mcp-harness.md#project-routing).
- **The installer has two commands.** `install.sh service` installs the daemon, and is also the upgrade;
  `install.sh connect --host HOST` registers one platform. The earlier single form `install.sh --host HOST` prints the
  usage and exits 2. See the [installer](docs/mcp-harness.md#installer).
- **Hooks are `agent-memoryd` commands.** Hooks that run `scripts/harness_memory.py` or `scripts/harness_recall.py`
  point at scripts that are no longer in the repository, and make Python exit 2, which blocks prompts: rerun `connect`
  with the same options to replace them ([migration](docs/mcp-harness.md#migrate-from-the-python-hook-scripts)). Codex
  turns are captured with hooks instead of `notify`: `connect` removes the old `notify` entry and puts back the program
  it wrapped. Trust Codex's hooks again in `/hooks`.
- **Retrieval models are hosted by default.** The provider defaults to `api`. A llama-server deployment must set
  `MEMORY_MODEL_PROVIDER=self-hosted` before restarting; otherwise the daemon uses the hosted models (with
  `QWEN_API_KEY` when no model key is set), sends stored text to the provider and re-embeds every store at the next
  start. `scripts/llama_models.sh` and `scripts/llama_servers.sh` are now `scripts/self_hosted_models.sh download` and
  `start|stop|status`. See [self-hosted retrieval models](docs/self-hosted-models.md).
- **SurrealDB is installed separately.** It is no longer compiled into the daemon: install SurrealDB 3.2 or a later
  3.x ([install SurrealDB](docs/deployment.md#install-surrealdb)); without `surreal` on PATH or `--surreal-bin` the
  daemon does not start. An existing `store/db` opens in place, and the first start creates the datastore's root user
  and `store/db.password`. A store under `tenants/default` moves to `store` at the next start, and an unused
  `store/fulltext` index is removed.
- **Only Mem0 is available.** Retired strategies and buffer/batch/maintenance tunables are rejected, and
  `/admin/run_jobs` and `/admin/seed` return HTTP 404. See [compatibility](docs/api.md#compatibility).
- **Recall is selective.** The reranker is now loaded by default, and a search returns only memories whose reranker
  score clears the reranker's floor, so a prompt with no relevant memory gets none; the SessionStart hook injects the
  explicit instructions and a one-line index instead of the newest facts. The hosted `qwen3.7-text-rerank` and a
  self-hosted `bge-reranker-v2-m3` have built-in floors; another rerank model needs `mem0RecallFloor`, or the daemon
  does not start. `"mem0Rerank": false` in your configuration keeps the earlier top-k search: remove it to select.
  A deployment without a reranker (a hosted provider with no `/reranks` route, or a self-hosted setup running only the
  embedding server) now fails to start: set `"mem0Rerank": false`, or start the reranker.
  Each search now makes one rerank call (about 0.2 s hosted) and no entity-embedding call. The entity projection drops
  its TOPIC rows and rebuilds once, the first time it is used after the upgrade. See
  [selective recall](docs/design/selective-memory.md).
- **Recall and capture skip prompts no person typed.** The recall hooks inject nothing, and search nothing, for
  prompts a host writes itself: the Codex app's own requests (thread titles, suggested messages, reviews), which run
  in threads without a transcript, and Claude Code's background-task notifications, other sessions' messages and app
  events. The collector queues no turn for them, so formation no longer extracts facts from them. The search query
  also drops `<system-reminder>` blocks. Nothing to rerun: `install.sh service --apply` replaces the binary the hooks
  run. Turns captured from such prompts earlier stay formed: delete their facts in the [web UI](README.md#web-ui) if
  you do not want them. See [selective recall](docs/design/selective-memory.md#2-read-path-selective-recall) and
  [Codex hooks](docs/mcp-harness.md#codex-hooks).
- **Formation batches a session's turns.** `mem0SegmentTurns` now defaults to 4: one extraction call forms up to four
  queued turns of a session, and its prompt marks each turn and asks for what each would give alone. On LoCoMo this
  made 71% fewer extraction calls and covered as many questions as forming every turn alone (see
  [selective recall](docs/design/selective-memory.md#5-results)). A turn's facts become searchable when its segment
  forms: after four turns, at the session's end marker, when a caller waits for the result (`sync`), or once the
  oldest turn has waited `mem0SegmentWaitSecs` (600 s), and each of its facts names every turn of the segment as its
  source. Set `"mem0SegmentTurns": 1` to form every turn alone. Formation also shows the model the facts the session
  already gave, which reduces duplicates without a setting.
