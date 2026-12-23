# Changelog

## Unreleased

- The source of **Agent 记忆** 0.3.0 (`com.kylin100.agentmemory`) is now in [standalone-app/](standalone-app/README.md). It is a separate app for agents that use HTTP or MCP: it packages the legacy/linux daemon with SurrealDB, calls models over the network, and shares no memories with `dev.moss.memory`. Nothing changes for the service and manager APKs. An installed Agent 记忆 can only be updated by an APK signed with the same key. Export a backup before you uninstall it to change keys.
- On WebView 101, the manager now shows button colors, centers dialogs and search controls, and disables motion that could crash the renderer. After a renderer exit it reloads the global list and warns about lost drafts. Update `manager.apk` with the same signing key. This fix requires no service or database changes.
- The main branch targets ARM64 Android. The service and local manager use signed Binder calls. See [build and install](android/README.md).
- Back up the Android database before upgrading. First open converts old JSON embeddings to little-endian FP32 in a transaction. Restoring an older build requires the original database.
- Agents can use memories of the current project and global ones through [AgentRuntimeService](android/README.md#calls-through-agentruntimeservice). The signed Binder interface is unchanged, except that `record` accepts an optional `idempotencyKey`.
- The APKs need Android 14 (API 34) and are packaged with Gradle. Building needs `ANDROID_HOME` and a checkout of agent-runtime-service. `make apk` and the output paths stay the same.
- First open upgrades the database to schema 2 and keeps all records. Back it up first, as older builds refuse schema 2.
- The Linux implementation and previous changelog remain on [legacy/linux](https://github.com/RuisongZhou/agent-memory-service/tree/legacy/linux) at `0813a53d802117ceb0cbf39690842b0fba9ca5b3`. To work on that version separately, run `git fetch origin legacy/linux` followed by `git worktree add --detach ../memory-linux FETCH_HEAD`.
