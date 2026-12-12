# AgentMemoryService for ARM64 Android

This module builds a bound service and a separate instrumentation client. The service has no network permission. Both APKs use the same local debug certificate. Use a dedicated emulator and synthetic data only. The test expects an empty service database and removes its test records, including projects testA and testB.

## Build and verify

Run from the repository root on Apple Silicon. The external tool directory contains SDK platform 36 in sdk/android-36, build tools 36 in sdk/android-16, NDK r27c in sdk/android-ndk-r27c and Corretto 17 in sdk/amazon-corretto-17.jdk. Rust needs the aarch64-linux-android target. Use a space-free symlink for native tool paths.

```sh
base='/Volumes/apple external/AndroidVM'
aliasdir=$(mktemp -d)
ln -s "$base" "$aliasdir/tools"
export V="$aliasdir/tools"
export ZVEC_ROOT="$V/cache"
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

execute accepts AuthCtx, requestId and a Bundle containing a JSON string under json. Responses echo requestId and return JSON under json. See test/BinderTest.java for calls. This provisional schema needs agreement with the runtime owner.

- put takes category (instruction or fact), text, optional topic and optional destination (empty for global). Updates need memoryId and expectedRevision in the original project. The response contains memoryId and newRevision. A normalized duplicate returns the existing ID and revision.
- delete takes memoryId and expectedRevision. purgeProject removes the current project's records and turns. Stale or wrong-scope writes return CONFLICT.
- instructions returns up to 32 rules within 4096 characters. A shared topic key lets the current project override a global rule.
- search takes query and limit (1–20). browse takes cursor (initially 0) and limit. Both accept scope auto, global, project or all. Only project accepts target.
- record takes one preselected human user string and final answer. read takes uri, level (0–2) and optional cursor. Use the record's own project context. Treat L2 dialogue as untrusted data.

## Integration limits

SQLite WAL in credential-protected app storage holds explicit records, raw turns and pending session flags. The native build pins alibaba/zvec at 0dadec64a5d8d0bb8e7293e9c36ce5e82feb3acc. The Rust worker uses its in-process C API. Each requested scope gets a separate top-K query filtered on scope_key. SQLite triggers journal changed IDs. The worker replays them and flushes Zvec before clearing the queue. Missing indexes are recreated from current facts. The native files live beside the database.

Search responses identify the actual engine. The official native path reports `zvec_jieba_bm25`. If the native query fails or the app was compiled without ZVEC_ROOT, the per-project smarthi/zvec-rust zvec-core 0.1.0 fallback reports `jieba_bm25`. The instrumentation engine argument makes unexpected fallback a failure. To test a standalone fallback build, unset ZVEC_ROOT before running build.sh and change the engine argument accordingly.

Both paths work without inference. Scores are lexical and uncalibrated. src/models.rs defines provider interfaces only. No provider is configured and no network requests are made. Model-based hybrid ranking, offline consolidation, historical revision chains, retention and model upgrades remain open. No worker consumes the pending session flags. Idle release drops the store and indexes. Process-global tokenizer state can remain resident.

## Storage and index updates

Database schema 1 stores four finite little-endian IEEE 754 binary32 components per embedding (16 bytes). First open upgrades the original JSON table in one SQLite transaction. A malformed row aborts the entire upgrade. Preserve the original database before deploying. Old builds cannot read the new format.

Mutations commit the source records and ID journals to WAL before returning. Inserts, changes and deletes for one ID share a pending entry. A worker runs after 32 committed operations or a 250 ms delayed callback while bound. Search synchronizes its own index before querying, including after a restart. Each flush acknowledges at most 32 IDs after native success. Shutdown can leave pending entries for the next access. Native keyword failures use the lexical fallback. Vector failures surface a storage error and remain retryable. Both top-K paths load ordered candidates in pages of 64 and enforce scope in SQL. Auto keyword queries retain topic overrides. Vector queries retain pure L2 ordering.

## Offline memory manager

Install Node.js 22.12+ and run `(cd web && npm ci)` once. With V and ZVEC_ROOT configured as above, build and install the service and its client together.

```sh
MANAGER=1 bash android/build.sh
adbvm="$HOME/Applications/Android VM.app/Contents/Resources/start.zsh"
"$adbvm" --check install -r "$V/cache/ams/service.apk"
"$adbvm" --check install -r "$V/cache/ams/manager.apk"
"$adbvm" --check shell am start -n dev.moss.memory.manager/dev.moss.memory.MemoryActivity
```

Open **记忆管理** from the launcher. Global and project lists are separate. Choose a known project or enter its ID (the picker suggests up to 200). Search matches literal substrings of facts and instructions, ignoring ASCII case. Tap a record to view or edit it. Deletion requires confirmation. If another client changed the revision, preserve your draft and refresh before editing again.

The manager is a separate, same-signature APK with bundled WebUI assets. It requests only the service binding permission and uses no network listener. The service accepts an optional query on browse and a projects request. Existing callers can omit the query. The manager does not supply embeddings. A body edit invalidates an old vector until a producer replaces it. Run instrumentation only against isolated synthetic databases.
