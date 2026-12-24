# Changelog

## Unreleased

- Android 0.3.0 (3) adds creation and edit times, caller and session provenance, recent ordering, source filters and twelve previous versions per memory. The manager also shows local return counts, last returns and a clearable 30-day log capped at 2,000 calls. The runtime capability contract is unchanged.
- Before installing both APKs in place with the original key, preserve a consistent database backup including its WAL. Schema 3 upgrades in one transaction without backdating old records. Version 0.2.0 refuses the new schema. Downgrading requires the old database.
- Backup format 2 includes times, original sources and retained versions, excluding recall logs and counts. Format 2 keeps revision numbers when assigning fresh IDs. Imports still accept format 1 with the previous allocation rules. The plaintext snapshot limit is 32 MiB and 100,000 records including history.

## Android 0.2.0

- Android 0.2.0 (2) restores the manager overview, cross-project list, search diagnostics, effective instructions and dialogue browser. Export and merge versioned backups through the Android document picker. The file contains plaintext dialogue. A fresh store keeps source IDs and revisions. Merging into an existing memory store gives new records fresh IDs and revision 1.
- Back up the database, then install the service followed by the manager in place with the existing signing key. Keep schema 2. The six runtime capabilities are unchanged. Only the matching manager can call the new Binder method. Legacy desktop backups are incompatible.

- On WebView 101, the manager now shows button colors, centers dialogs and search controls, and disables motion that could crash the renderer. After a renderer exit it reloads the overview and warns about lost drafts. Update `manager.apk` with the same signing key. This fix requires no service or database changes.
- The main branch targets ARM64 Android. The service and local manager use signed Binder calls. See [build and install](android/README.md).
- Back up the Android database before upgrading. First open converts old JSON embeddings to little-endian FP32 in a transaction. Restoring an older build requires the original database.
- Agents can use memories of the current project and global ones through [AgentRuntimeService](android/README.md#calls-through-agentruntimeservice). In the original Binder method, `record` accepts an optional `idempotencyKey`.
- The APKs need Android 14 (API 34) and are packaged with Gradle. Building needs `ANDROID_HOME` and a checkout of agent-runtime-service. `make apk` and the output paths stay the same.
- First open upgrades the database to schema 2 and keeps all records. Back it up first, as older builds refuse schema 2.
- The Linux implementation and previous changelog remain on [legacy/linux](https://github.com/RuisongZhou/agent-memory-service/tree/legacy/linux) at `0813a53d802117ceb0cbf39690842b0fba9ca5b3`. To work on that version separately, run `git fetch origin legacy/linux` followed by `git worktree add --detach ../memory-linux FETCH_HEAD`.
