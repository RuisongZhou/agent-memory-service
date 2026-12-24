# AgentMemoryService for ARM64 Android

This module builds a bound service and a separate instrumentation client. The service has no network permission. Both APKs use the same local debug certificate. Use a dedicated emulator and synthetic data only. The test expects an empty service database and removes its test records, including projects testA and testB.

## Build and verify

Run from the repository root on Apple Silicon. The optional manager build needs Node.js 22.12+ and npm. The external tool directory contains NDK r27c in sdk/android-ndk-r27c and Corretto 17 in sdk/amazon-corretto-17.jdk. ANDROID_HOME points to an Android SDK with platform 36 and build tools 36.0.0. Rust needs the aarch64-linux-android target. Use a space-free symlink for native tool paths.

The service uses the Service SDK of [agent-runtime-service](https://github.com/RuisongZhou/agent-runtime-service), which is built from source. Clone it next to this repository or set RUNTIME_DIR to an absolute path. Use commit 28f46c6203724154a176beb0998828c1eb21dd4b or later for app metadata. The APKs need Android 14 (API 34) or later.

```sh
base='/Volumes/apple external/AndroidVM'
aliasdir=$(mktemp -d)
ln -s "$base" "$aliasdir/tools"
export V="$aliasdir/tools"
export ZVEC_ROOT="$V/cache"
export ANDROID_HOME=/path/to/android-sdk
# The external venv needs CMake 3.31 and Ninja.
bash android/build-zvec.sh
bash android/build.sh
adbvm="$HOME/Applications/Android VM.app/Contents/Resources/start.zsh"
"$adbvm" --check install -r "$base/cache/ams/service.apk"
"$adbvm" --check install -r "$base/cache/ams/test.apk"
"$adbvm" --check shell am instrument -w -e engine zvec_jieba_bm25 -e phase write dev.moss.memory.tests/dev.moss.memory.BinderTest
"$adbvm" --check shell am force-stop dev.moss.memory
"$adbvm" --check shell am instrument -w -e engine zvec_jieba_bm25 -e phase restart dev.moss.memory.tests/dev.moss.memory.BinderTest
"$adbvm" --check shell am instrument -w -e phase vectors dev.moss.memory.tests/dev.moss.memory.BinderTest
```

Expect `write PASS` and `restart PASS`. The launcher check mode targets emulator-5580 via port 5049. The service has no launcher activity.

## AgentMemoryService vector retrieval over Binder

Reuse the installed native build with the commands below. To rebuild only the changed application code with the existing external libzvec_c_api.so, set V and ZVEC_ROOT as above and run build.sh without build-zvec.sh. Use the dedicated synthetic emulator with no other vector records.

```sh
adbvm="$HOME/Applications/Android VM.app/Contents/Resources/start.zsh"
runner=dev.moss.memory.tests/dev.moss.memory.BinderTest
"$adbvm" --check shell am instrument -w -e phase vectorWrite "$runner"
"$adbvm" --check shell 'pidof dev.moss.memory; am force-stop dev.moss.memory'
"$adbvm" --check shell am instrument -w -e phase vectorRestart "$runner"
"$adbvm" --check shell pidof dev.moss.memory
```

Both phases call the signed service over AIDL. Only the service opens the Flat/L2 collection. The native build accepts a four-component FP32 vector on fact put. Use vectorSearch with vector, limit (1–20), scope and optional target. The query applies scope_key inside Zvec before top-K. It returns mode zvec_flat_l2 and items with distances. A body change without a replacement vector invalidates the previous one. Metadata edits and scope moves preserve its FP32 payload. A transactional SQLite queue tracks updates and deletes until Zvec flushes them.

On API 36 arm64-v8a the first coordinates for IDs 20 through 24 were 5, 1, 3, 0 and 2. Other coordinates and the query were zero. The assertions matched these ordered IDs.

| Query | Expected | Observed |
|---|---|---|
| A project K=2 | 21,22 | 21,22 |
| A auto K=3 | 21,24,22 | 21,24,22 |
| All K=3 | 23,21,24 | 23,21,24 |
| A after deleting 21, before and after restart | 22,20 | 22,20 |
| B after restart | 23 | 23 |
| Global after restart | 24 | 24 |
| All after restart | 23,24,22,20 | 23,24,22,20 |
| After cleanup | empty | empty |

The service PID changed from 3605 to 3900. IDs are allocated on insert and will differ on subsequent runs. The client persists only the expected IDs between phases. This is numeric retrieval with supplied vectors. No model, text-to-vector conversion or hybrid ranking is enabled.

## Standalone native vector test

The vectors phase runs inside the test APK only, using the same stripped ARM64 library as the service APK. It creates a temporary collection in the test cache, inserts three four-dimensional synthetic FP32 vectors, flushes, closes the handle, reopens the collection and checks two Flat/L2 nearest-neighbor queries. Expect `vectors PASS Flat/L2 inserted=3 reopened top1=blue,red`. This tests storage and numeric retrieval only. This earlier test bypasses Binder. Use the two phases above for service validation. Skip this phase for the fallback-only build.

Source [alibaba/zvec](https://github.com/alibaba/zvec/commit/0dadec64a5d8d0bb8e7293e9c36ce5e82feb3acc), NDK r27c, API 30, CMake 3.31.10 and Ninja 1.13.2. In the verified build the SHA-256 of lib/arm64-v8a/libzvec_c_api.so in both APKs was `93c11115246f2117f3d6330a51c424d8a5afa4bfa807933c16ceb455181fa5d3`.

## Binder contract

Bind explicitly with BIND_AUTO_CREATE to dev.moss.memory/.AgentMemoryService. The caller needs dev.moss.memory.BIND and a matching signing certificate. AuthCtx.uid is the Binder caller UID. The signed caller supplies sessionId and optional projectId. IDs accept ASCII letters, digits and _-.: up to 128 bytes except single or double dots. The caller is trusted to authorize explicit cross-project operations.

execute accepts AuthCtx, requestId and a Bundle containing a JSON string under json. Responses echo requestId and return JSON under json. See [BinderTest.java](test/src/main/java/dev/moss/memory/BinderTest.java) for calls. This provisional schema needs agreement with the runtime owner.

- put takes category (instruction or fact), text, optional topic and optional destination (empty for global). Updates need memoryId and expectedRevision in the original project. The response contains memoryId and newRevision. A normalized duplicate returns the existing ID and revision.
- delete takes memoryId and expectedRevision. purgeProject removes the current project's records and turns. Stale or wrong-scope writes return CONFLICT.
- instructions returns up to 32 rules within 4096 characters. A shared topic key lets the current project override a global rule.
- search takes query and limit (1–20). browse takes cursor (initially 0) and limit. Both accept scope auto, global, project or all. Only project accepts target.
- record takes one preselected human user string and final answer. With an optional idempotencyKey (up to 512 bytes), repeating the same call stores nothing and returns duplicate. Reusing a key for other content returns IDEMPOTENCY_CONFLICT. Callers that share the store must use distinct keys. read takes uri, level (0–2) and optional cursor. Use the record's own project context. Treat L2 dialogue as untrusted data.

## Calls through AgentRuntimeService

RuntimeMemoryService offers a part of the same store to Agents, including those in virtual machines. Only the AgentRuntimeService can bind to it. The serviceId is `memory`. Descriptor and schemas are in [assets/agent](service/src/main/assets/agent/).

| Capability | Arguments | Retry policy |
|---|---|---|
| instruction.list | none | read_only |
| fact.search | query, limit, optional scope (auto, project or global) | read_only |
| memory.read | uri, level, optional cursor | read_only |
| memory.add | scope (project or global), category, text, optional topic | unsafe |
| memory.update | memoryId, expectedRevision, scope, category, text, topic | unsafe |
| dialogue.record | user, answer. Needs a sessionId and an idempotency key | safe |

- The project is the projectId of the call context. No argument names another project. Searching all projects, listing projects, moving, deleting and purging are available over the signed Binder interface only.
- The Runtime confirms the caller but passes on projectId as sent. Any caller the Runtime admits can name any project, so this is not an isolation boundary between callers.
- After an unknown result, search for the text before repeating memory.add or memory.update. Adding the same text again returns the existing record.
- Errors are INVALID_REQUEST, CONFLICT, NOT_FOUND, IDEMPOTENCY_CONFLICT and STORAGE. Only STORAGE leaves open whether a write took effect.

The Runtime lists the service only if it trusts its certificate. Either add the SHA-256 of the certificate to trusted_service_signers of the Runtime, or set KEYSTORE to the debug keystore that signed the Runtime when running build.sh. The manager and test APKs must be signed with the same key as the service. An installed service keeps its data only when the key stays the same.

```sh
runtime-cli call memory memory.add 1.0 '{"scope":"project","category":"fact","text":"Atlas stores documents in SQLite."}' --project atlas --session demo-1
runtime-cli call memory fact.search 1.0 '{"query":"SQLite","limit":5}' --project atlas
```

On 2026-12-22 these calls were verified on an API 36 arm64 emulator without Google services, with host-gateway and guest-bridge as the guest transport. This covered every capability, scope separation, repeated dialogue, 60 parallel writes, an MCP client, a killed service process, a reboot, an upgrade from schema 1 and both signing setups. AVF and physical devices are untested.

## Integration limits

SQLite WAL in credential-protected app storage holds explicit records, raw turns and pending session flags. The native build pins alibaba/zvec at 0dadec64a5d8d0bb8e7293e9c36ce5e82feb3acc. The Rust worker uses its in-process C API. Each requested scope gets a separate top-K query filtered on scope_key. SQLite triggers journal changed IDs. The worker replays them and flushes Zvec before clearing the queue. Missing indexes are recreated from current facts. The native files live beside the database.

Search responses identify the actual engine. The official native path reports `zvec_jieba_bm25`. If the native query fails or the app was compiled without ZVEC_ROOT, the per-project smarthi/zvec-rust zvec-core 0.1.0 fallback reports `jieba_bm25`. The instrumentation engine argument makes unexpected fallback a failure. To test a standalone fallback build, unset ZVEC_ROOT before running build.sh and change the engine argument accordingly.

Both paths work without inference. Scores are lexical and uncalibrated. src/models.rs defines provider interfaces only. No provider is configured and no network requests are made. Model-based hybrid ranking, offline consolidation, historical revision chains, retention and model upgrades remain open. No worker consumes the pending session flags. Idle release drops the store and indexes. Process-global tokenizer state can remain resident.

## Storage and index updates

The database stores four finite little-endian IEEE 754 binary32 components per embedding (16 bytes). First open upgrades the original JSON table in one SQLite transaction. A malformed row aborts the entire upgrade. Schema 2 adds the idempotency key of recorded dialogue and keeps existing records. Preserve the original database before deploying. Old builds cannot read the new format.

Mutations commit the source records and ID journals to WAL before returning. Inserts, changes and deletes for one ID share a pending entry. A worker runs after 32 committed operations or a 250 ms delayed callback while bound. Search synchronizes its own index before querying, including after a restart. Each flush acknowledges at most 32 IDs after native success. Shutdown can leave pending entries for the next access. Native keyword failures use the lexical fallback. Vector failures surface a storage error and remain retryable. Both top-K paths load ordered candidates in pages of 64 and enforce scope in SQL. Auto keyword queries retain topic overrides. Vector queries retain pure L2 ordering.

## Offline memory manager

With V and ZVEC_ROOT configured as above, build and install the service and its client together.

```sh
make apk
adbvm="$HOME/Applications/Android VM.app/Contents/Resources/start.zsh"
"$adbvm" --check install -r "$V/cache/ams/service.apk"
"$adbvm" --check install -r "$V/cache/ams/manager.apk"
"$adbvm" --check shell am start -n dev.moss.memory.manager/dev.moss.memory.MemoryActivity
```

Install the service first and then the manager with the same key as the installed pair. Before updating, save a consistent copy of the database together with its WAL. Version 0.3.0 (3) adds a nullable metadata column, history, recall events, result links, indexes and cleanup triggers in a single schema 3 transaction. An interrupted migration retries at next open. All old fields including revisions, session links, turns and vector bytes remain intact. Version 0.4.0 (4) advances schema 3 to schema 4 without modifying the rows. The version change protects nested source data from older readers that reject unknown fields. Version 0.3.0 refuses schema 4. A downgrade requires the original copy, which lacks later edits. The original signed execute method and all six AgentRuntimeService capabilities retain their contracts.

The manager verifies the service signature before handing over data. The additional manage method requires both the signature permission and the installed manager UID. Its overview, source selector, filtered list, history, recalls, sessions, turns and backup operations have no runtime registration. The WebView loads only bundled assets. Neither APK requests network or storage permissions.

- **概览** counts named projects across both tables, including dialogue-only projects. Global records contribute to totals. Project and session selectors are paged in groups of 100.
- **记忆列表** searches literal substrings with ASCII case folding. Edit against the original project and revision. A move starts a fresh session in the destination to avoid linking unrelated dialogue. Conversations stay in their original scope. Topic edits and moves retain vectors. Changing the body invalidates the vector until a producer supplies a replacement.
- **检索调试** uses search directly and shows the engine, order and scores. **上下文预览** uses instructions directly, including topic shadowing and the service budget. **对话记录** shows saved turns read-only.

### Authorship and returns

The list defaults to descending last-write wall time, then descending ID. Unknown times sort last. The device supplies epoch milliseconds, shown in local time. Setting the clock back can move an edit down the list. History and the last retained return use insertion order even if dates disagree. Filter by the last writer or by whether the record arrived in a backup.

Runtime 0.6.0 supplies the caller ID, project, optional session and display information separately from the operation payload. Each write and recorded retrieval stores its own snapshot. The optional actor app object contains a name, a packageName or both, and a selfReported flag. A paired name comes from the agent. An app label also comes from its publisher. Only the package is checked by the host. Old hosts and guests supply no app information. A name change takes effect on a new connection and leaves prior records untouched. No app metadata is returned by the six capabilities.

The manager groups last writers by caller ID within the selected project scope. The selector prefers local writes for each ID, then the latest time and highest memory ID. Imported app metadata is marked at merge, regardless of flags in the file. Later local edits get their own source without changing earlier snapshots. The exact filter uses the ID alone. Names and packages confer no rights. Imported labels and package information come from the file and cannot be verified locally.

 Only agent-prefixed identities receive the agent label. Changing access can change IDs. The signed Binder entry uses the verified UID. The manager uses a service-generated manager session independently of the stored conversation link. No display names are inferred. A duplicate add does nothing. Every successful revisioned update, including a move or a same-text edit, saves the previous state in the write transaction. The newest twelve snapshots are kept per memory. Migrated fields stay unknown, including in the first snapshot. Deleting a memory removes its history. Project purge also removes snapshots taken there before a move.

**召回记录** includes successful searches, rule loads and URI reads, with time, caller, calling project, session, query or URI and ordered result references. The manager's own calls are excluded. A level-2 read is logged as a conversation lookup and contributes no memory return. Zero-result queries are visible. Counts and last-return times cover retained responses only. Delivery and downstream use cannot be inferred. A failed log transaction drops its batch without failing retrieval. The worker buffers at most 32 calls, schedules a flush after one second, and also flushes before inspection, deletion, purge and release. A busy worker can delay that timer. A process exit can lose up to one batch. SQLite remains synchronous FULL.

The local log keeps up to 2,000 calls from the last 30 days. Expiration runs on open and flush, including before listing. A wall clock change affects expiry. Deleting a memory removes entire calls referencing it, even if other results were present. Project purge also clears calls issued there, explicitly targeting the project even with zero results, or referencing results from that project. Unrelated calls retain their queries. Clearing the log removes pending calls, saved calls and counts for every project. It leaves memories and history intact.

### Backup and merge

**备份与恢复** uses Android CreateDocument and OpenDocument. Keep the file private. It includes the original dialogue, session identifiers, optional idempotency keys, memories with revisions and any supplied vectors. Only accept files from trusted sources. Formats 2 and 3 include write times, source identifiers and prior versions. Format 3 adds optional app information. Exports exclude recall events, counts and last returns. Imported authorship is a claim from the file. Each added record gets a separate local restoration time. The manager still reads MOSS-MEMORY/1 with unknown original provenance and no history. MOSS-MEMORY/2 remains readable without app information. Earlier apps reject the new header with BACKUP_VERSION. New exports use a MOSS-MEMORY/3 header, the source memory ID high-water mark and UTF-8 JSON lines followed by the BLAKE3 hex digest of all preceding bytes including the final line break. The digest detects corruption. It provides no authentication or encryption. No scripts, database pages, model logs or index files are imported. Desktop backups are unsupported.

The limit is 32 MiB and 100,000 memory, history and dialogue rows combined. Export fails if the whole snapshot cannot fit. A failed provider write can leave an incomplete document. Select a new file and retry. The picker must grant access to a content URI. Writes require a document. Reads also accept a granted MediaStore item on systems that return one. The manager copies documents on a background thread using a private, unlinked file. Only its descriptor crosses Binder. Preview checks the entire file and counts projects, memories, versions and turns. Confirming reads the file again and checks the digest against the preview before starting a transaction.

- Existing rows always win. History travels only with a newly added parent. Merge totals count memories and turns, with history included in the parent result. The project count includes projects found only in history. Formats 2 and 3 preserve the entire retained revision sequence including the current revision. A store that has never allocated a memory ID preserves source IDs, revisions and the high-water mark including deleted rows. Otherwise new IDs start above both high-water marks in source order. Only legacy format 1 imports into an existing store restart at revision 1. Merges beyond the ID budget fail before insertion. Look up new URIs after import. Source IDs are local to the exporting installation.
- Within a project, normalized text with the same category and topic is skipped. A category or topic mismatch conflicts. A nonempty topic already present locally in that category with different text conflicts. Source rows sharing a topic keep their original ordering when restored together into a new scope.
- Turns keep their project, session, time and request key. A request key belongs to a single project and session. Compare each session in order, including the key, question and answer, and the timestamp for unkeyed turns. Identical sequences are skipped, preserving the multiplicity of genuine repeated turns. Reused keys across sessions or divergent conversations in an occupied session conflict as a group, including new memories referencing that session. This avoids mixing unrelated dialogue. Review the combined added, skipped and conflict counts after merging.
- The engine serializes reads, writes, export and merge on one worker. Agents can continue during document selection and between preview and confirmation. Requests arriving during a merge queue and may time out. The merge compares against current rows and commits once with WAL and synchronous FULL. A process exit leaves either the complete transaction or none of it. If the reply is lost, refresh and safely repeat the merge.
- SQLite triggers invalidate derived text indexes and journal full-text and vector changes in the transaction. The in-memory text cache is cleared after commit. Native indexes drain their journals on background flush or before a query, including after restart. The fallback text index rebuilds on demand.

On an isolated empty installation with the native build, install the test APK and both app APKs. Run the manager instrumentation separately from the original Binder phases. It uses synthetic records, checks preview and replay, rejects truncation and oversize input, and verifies both search engines after import.

```sh
adb shell am instrument -w -r dev.moss.memory.tests/dev.moss.memory.ManagerTest
```
