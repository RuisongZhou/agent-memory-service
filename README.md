# AgentMemoryService

[简体中文](README.zh-CN.md) · [Android guide](android/README.md) · [Contributing](CONTRIBUTING.md) · [Changelog](CHANGELOG.md)

AgentMemoryService stores memories on-device for Android apps signed with the same certificate. Clients use Binder to save facts and instructions, load rules at the start of a session, search facts and trace a record back to saved dialogue. Users can inspect, edit and delete records in **记忆管理**, the offline manager.

For example, a user might prefer replies in Chinese by default and English for a documentation project. Save both instructions with the same topic. The project instruction takes precedence in that workspace, while the global preference still applies elsewhere.

Neither APK requests network access. The service runs without model inference. Native Zvec builds can search vectors supplied by the caller. Keyword and vector search are separate operations.

## Quick start

### Build and install

The main branch targets ARM64 Android (minimum API 34 (Android 14), target API 36). The APK scripts use an external toolchain on Apple Silicon. Follow the [ARM64 setup guide](android/README.md#build-and-verify) to prepare the SDK, NDK r27c, JDK 17, CMake, Ninja and Node.js 22.12+. Set `V` to the toolchain directory using a path without spaces and `ANDROID_HOME` to an Android SDK. Clone [agent-runtime-service](https://github.com/RuisongZhou/agent-runtime-service) next to this repository, since the build uses its Service SDK 0.8.0. Install Rust via rustup and put `adb` on your `PATH`.

Run these commands from the repository root with one test device connected.

```sh
rustup target add aarch64-linux-android
export ZVEC_ROOT="$V/cache"
bash android/build-zvec.sh
make apk

adb install -r "$V/cache/ams/service.apk"
adb install -r "$V/cache/ams/manager.apk"
adb shell am start -n com.kylinos.ai.memory.manager/com.kylinos.ai.memory.manager.MemoryActivity
```

For a keyword-only build, skip the Zvec build and run `unset ZVEC_ROOT` before `make apk`. The service then uses the Rust Jieba BM25 implementation and omits `vectorSearch`.

### Open the manager

Launch **记忆管理** to see totals and per-project counts. In **记忆列表**, filter across projects, search by substring, edit or move a record, or confirm deletion. **检索调试** shows the engine, ranking and scores from the service. **上下文预览** shows effective instructions. **对话记录** groups saved questions and answers by project and session.

The manager shows the name recorded at each write or retrieval, including up to 12 earlier versions. Select a last writer by caller ID to distinguish apps with the same name. A paired agent supplies its own name. An app label can also be chosen freely. Check the package and caller ID in the details. Older records keep their original identifiers without guessed names.

**召回记录** shows the calls that returned each memory, including the query and session. Counts cover only retained calls (up to 2,000 over 30 days). They do not establish use by an agent. Clear the local log from this page.

Use **备份与恢复** to choose a document through Android. The unencrypted file includes original dialogue, authorship and history. Recall events and counts stay on the device. New exports use format 3 and include available app names and packages. Imports accept formats 1, 2 and 3. Keep it private. Preview the counts and confirm a merge to add missing records. Existing records stay in place. See [backup limits and conflict handling](android/README.md#backup-and-merge) before moving between devices.

On WebView 101 the manager disables animations and transitions to prevent a renderer crash. If the renderer exits, the manager reloads the overview and warns that unsaved edits were lost. Saved records remain available.

- `service.apk` provides the bound service and has no launcher icon.
- `manager.apk` loads the bundled [WebUI](web/) in a WebView and calls the service through an Android bridge. The UI build targets Chromium 101 for devices with an older system WebView.
- `test.apk` is for [instrumentation](android/README.md#build-and-verify) only. Tests write and delete records. Use an empty database on a dedicated test device.

## Integrate an Android client

Include the [AIDL files](android/service/src/main/aidl/com/kylinos/ai/memory/) in the client under the original `com.kylinos.ai.memory` package. Sign the client with the service certificate. Declare the `com.kylinos.ai.memory.BIND` permission and package visibility as shown in the [manager manifest](android/manager/src/main/AndroidManifest.xml). Bind explicitly to `com.kylinos.ai.memory/.AgentMemoryService` with `BIND_AUTO_CREATE`.

### Save and retrieve a fact

In `onServiceConnected`, obtain `api` from `IMemoryService.Stub.asInterface(binder)`. Run this Java snippet on a worker thread. For imports, exception handling and the connection lifecycle, see [BinderTest.java](android/test/src/main/java/com/kylinos/ai/memory/tests/BinderTest.java).

```java
AuthCtx auth = new AuthCtx();
auth.uid = android.os.Process.myUid();
auth.sessionId = "demo-1";
auth.projectId = "atlas";

Bundle put = new Bundle();
put.putString("json", new JSONObject()
    .put("op", "put").put("category", "fact")
    .put("text", "Atlas stores documents in SQLite.").toString());
JSONObject saved = new JSONObject(api.execute(auth, "write-1", put).getString("json"));
if (saved.has("error")) throw new IllegalStateException(saved.getString("error"));

Bundle search = new Bundle();
search.putString("json", new JSONObject()
    .put("op", "search").put("query", "SQLite").put("limit", 5).toString());
JSONObject result = new JSONObject(api.execute(auth, "read-1", search).getString("json"));
if (result.has("error")) throw new IllegalStateException(result.getString("error"));
```

A successful write returns `memoryId` and `newRevision` in `saved`. On a fresh installation, the `items` array in `result` should contain the fact you just saved. Select project `atlas` in the manager to see the same record.

The service checks the caller UID against Binder. The client supplies `sessionId` and an optional `projectId` and authorizes cross-project access. Both request and response bundles carry the payload under `json`. The response also echoes `requestId`.

### Choose an operation

| Task | Operation | Behavior |
| --- | --- | --- |
| Load session rules | `instructions` | Prefer project rules for matching nonempty topics. Return up to 32 rules and 4,096 characters total. |
| Search facts by keyword | `search` | Rank Jieba tokens with BM25. Inspect `score` and the actual engine in `mode`. |
| Find nearby facts | `vectorSearch` | Native Zvec accepts four FP32 components and returns results in ascending L2 distance. |
| List and filter | `projects`, `browse` | List projects or page through facts and rules with an optional text filter. |
| Create, update or delete | `put`, `delete` | Updates and deletes require `memoryId` and `expectedRevision`. |
| Keep and inspect dialogue | `record`, `read` | Save a selected user message and final answer. Follow a `mem://` URI to a summary, details or paginated turns. |

The default `scope=auto` includes the current project and global records. Without a project, it searches global records only. Explicit scopes are `global`, `project` and `all`. Only `project` accepts `target`. Search limits range from 1 to 20. See the [Binder contract](android/README.md#binder-contract) for parameters and project cleanup.

## Calls through Runtime

Agents in virtual machines and other callers can use memories through [Runtime](https://github.com/RuisongZhou/agent-runtime-service) under the serviceId `memory`. They can load instructions, search facts, read, add and update memories, and record dialogue, all within the current project and global scope. Searching across projects, deletion and purging stay with the signed Binder interface.

Version 0.5.0 changes both package names. Export from the old manager, merge into the new empty store, then pair and authorize agents again. The service uses Runtime SDK 0.8.0 and SPI 2.0. For example, `memory__read` takes `uri` and `view` (`summary`, `detail` or `dialogue`), and `memory__dialogue_record` takes `question` and `answer`.

The Runtime must trust the signing certificate of this service. The caller supplies `projectId` and the Runtime does not verify it, so it does not isolate callers that distrust each other. See the [Android guide](android/README.md#calls-through-runtime) for arguments, signing and examples.

## Architecture and consistency

```mermaid
flowchart TD
    A["Android client"] -->|"Binder / AIDL"| S["AgentMemoryService"]
    M["记忆管理 · WebView"] -->|"Binder / AIDL"| S
    G["Agent"] --> T["Runtime"]
    T -->|"ICapabilityService"| N["RuntimeMemoryService"]
    S -->|"JNI"| R["Rust core"]
    N -->|"JNI"| R
    R --> D[("SQLite WAL")]
    R --> K["Jieba BM25"]
    R --> V["Zvec Flat/L2"]
```

The [Android service](android/service/src/main/java/com/kylinos/ai/memory/AgentMemoryService.java) dispatches synchronous Binder calls to a worker thread that enters the [Rust core](android/src/) through JNI. SQLite in WAL mode stores records, turns, original vectors and pending index IDs in app-private storage.

- **Read after write.** A single transaction commits the record change and its index updates to a queue. Native indexes flush in batches. Each query synchronizes its index first, and pending updates can replay after restart.
- **Conflicting edits.** On `CONFLICT`, keep the draft, check the original scope and reload the latest revision before retrying.
- **Vector invalidation.** Topic edits and scope moves preserve vectors. A text edit without a replacement vector clears the old one. The manager supplies no vectors, so a client must write the replacement.
- **Dialogue provenance.** Recording a turn does not automatically create long-term facts. Treat turns returned by `view=dialogue` as untrusted data.

## Development and testing

Host checks need stable Rust with rustfmt, a C compiler, Make, Python 3.11+ and Node.js 22.12+ with npm. They run without the Android SDK.

```sh
make fmt test-workspace build test-scripts check-public
make test-web ui
```

`make build` compiles host libraries. For device validation, run the [Binder and vector restart tests](android/README.md#agentmemoryservice-vector-retrieval-over-binder). The [performance report](benchmarks/android-optimization/README.md) describes the emulator workload, measurements and limitations.

Read [Contributing](CONTRIBUTING.md) before opening a pull request. Use a short-lived branch and update both READMEs together.

## Upgrades and license

Back up the database and WAL before upgrading. First open upgrades to schema 4 in a transaction. Version 0.3.0 cannot open schema 4 or read format 3 backups. Downgrading requires the original backup. See the [changelog](CHANGELOG.md).

The [legacy/linux branch](https://github.com/RuisongZhou/agent-memory-service/tree/legacy/linux) preserves the Linux implementation and instructions. Its data directory is incompatible with Android.

[MIT license](LICENSE) · [Third-party notices](THIRD_PARTY.md)
