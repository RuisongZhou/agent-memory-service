# Agent 记忆, the standalone app

An ordinary Android app that carries a complete memory service: the `agent-memoryd` daemon and its web UI from [legacy/linux](https://github.com/RuisongZhou/agent-memory-service/tree/legacy/linux), the SurrealDB database, and the glibc libraries both need. Agents on the same device reach it over HTTP or MCP. It needs no root and no Gradle.

It is a different product from the `dev.moss.memory` service in [android/](../android/README.md), with its own data and interfaces:

| | `dev.moss.memory` (android/) | Agent 记忆 (this directory) |
| --- | --- | --- |
| Use it for | Android apps signed with the same certificate, and agents behind AgentRuntimeService | Agents on the device that speak HTTP or MCP, such as DSH GO |
| Interface | Signed Binder calls. Serves `memory` in AgentRuntimeService | `http://127.0.0.1:8765`. Not registered in AgentRuntimeService |
| Network | Requests no network access | Sends memory text and queries to the model endpoints you configure |
| Forming memories | Callers save facts and instructions | A generation model also extracts facts from dialogue |
| Search | Jieba BM25, and vectors supplied by the caller | Embeddings and reranking by models |
| Storage | SQLite | SurrealDB |

Memories are not shared or synchronized between the two, and neither reads the other's backups.

## Before you install it

- **Any app on the device can use the service.** It listens on loopback only and has no sign-in, so an app with network access can read, change and delete memories and change the model settings. Project and platform names organize requests and protect nothing. Use it on a device whose apps you trust.
- **Memory text leaves the device.** Dialogue, memories and queries go to the generation, embedding and rerank endpoints in the model settings. The defaults are hosted Qwen models, which cost money. The web UI (模型设置) changes endpoints, models and keys.
- **Uninstalling the app or clearing its data deletes the memories.** Export a backup first.
- It needs ARM64 Android 14 or later. It has been tested on one tablet with a Kylin build of Android 16 and WebView 101.

## Use

1. Choose 配置模型 Key in the menu and enter a key, then 启动服务. The web UI opens when the service is ready.
2. Point agents at `http://127.0.0.1:8765/mcp?platform=NAME` (MCP over Streamable HTTP) or at the HTTP API under `/v1/`. For DSH GO, `NAME` is `dsh-go`.

A foreground service keeps the backend running when the window is closed. If a process of the backend ends, the app says which one and why. If port 8765 is taken, it says so and leaves the other program alone.

**Automatic start.** 开机自动启动 in the menu is on by default and starts the backend after a boot, without a window. After an update of the app the backend starts again if it was running, and stays stopped if the user had stopped it. A failed automatic start is retried after 5, 10, 20 and 30 seconds, then four times after 60, as the network may come up late.

**Backups.** 导出备份 writes a zip of all memories, after restoring it aside and comparing the row counts. 从备份恢复 checks the file, shows what is in it, asks, builds the new database aside, and only then replaces the memories, which interrupts the service for about 2 seconds. A damaged, edited or unsupported file, or one with other row counts than it states, changes nothing. The replaced memories stay as one snapshot for 撤销上次恢复. A restore cut short leaves either the old memories or the new ones, and the app says which.

A backup is not encrypted. It holds no model keys, model settings or database credentials, so on another device enter the key again. Its checksums find damage and edits but do not prove who made it: restore only your own files. The format is described in [Backup.java](src/com/kylin100/agentmemory/Backup.java).

### Closing the window

Kylin's Android has a global setting `enabled_exp_config_clear_process`. Unless it is 0, closing the window of any third-party app ends its whole process, foreground services included. The system then starts the service again, which took 12 seconds in one test. Written memories are kept. To let the service run on when the window is closed:

```sh
adb shell settings put global enabled_exp_config_clear_process 0
adb shell settings delete global enabled_exp_config_clear_process   # undo, if it had no value before
```

This applies to all third-party apps: they are then closed by Android's usual rules.

## Build

The host needs an ARM64 Docker engine, JDK 21, Node.js 22.12+ with npm, clang, Rust (for its linker), and an Android SDK with platform 36 and build-tools 36.0.0. The scripts have been used on Apple Silicon only.

```sh
standalone-app/daemon/build.sh      # agent-memoryd and the web UI, into out/daemon/

export ANDROID_HOME=/path/to/android-sdk
export GLIBC_RUNTIME=/path/to/glibc-runtime.tar.xz
export SURREALDB_TGZ=/path/to/surreal-v3.3.5.linux-arm64.tgz
export KEYSTORE=/path/to/your.p12 KEYSTORE_PASSWORD=... KEY_ALIAS=...
standalone-app/build.sh             # out/agent-memory.apk
adb install -r standalone-app/out/agent-memory.apk
```

`build.sh` also checks the backup format ([Checks.java](checks/Checks.java)) and stops if a check fails. It downloads org.json for that, which is not packaged.

**Signing.** Create your own key and keep it: Android refuses an update signed with another key, and the uninstall that would then be needed deletes the memories. No key is in this repository, so an APK you build cannot replace one signed by somebody else.

### What is packaged

| Component | Version | Source | SHA-256 | License |
| --- | --- | --- | --- | --- |
| agent-memoryd and web UI | `09c45c5389e568ffb30bc241d9d80641ac3fa6eb` of legacy/linux | Built by `daemon/build.sh` in a pinned Rust 1.100.1 image | binary: `b1bd6e2cf11e4eafe62b57454ff57ea28d268abeb0c09e03fbfd75960b832ea7` | MIT, with Apache-2.0 parts from Mem0 |
| SurrealDB | 3.3.5 | [surreal-v3.3.5.linux-arm64.tgz](https://github.com/surrealdb/surrealdb/releases/download/v3.3.5/surreal-v3.3.5.linux-arm64.tgz) | `de945afaf48660a0d7370d7f631dc964a4cceb46b9cfe0c92ede9061df4cc5e6` | Business Source License 1.1 |
| glibc runtime | 2.44, build r3 | **Not published**, see below | `3bf24656f9ad477414927c45e91741782a149d2df5a9bc719cb00cf1b80ab44c` | glibc: LGPL-2.1-or-later. libgcc and libstdc++: GPL-3.0 with the GCC runtime exception |

SurrealDB's license is not an open source license: it forbids offering the database to others as a service. Anyone who distributes an APK must meet the terms of all three, including source for the LGPL libraries.

**The complete APK cannot be built from public sources alone.** The glibc runtime is our own build of glibc 2.44 with the patches of [termux-pacman/glibc-packages](https://github.com/termux-pacman/glibc-packages) at `3d99b66` and further ones, and neither the archive nor those patches are published. Everything else is public or in this repository. To use your own runtime, provide a tar archive with these files in `./system/opt/glibcrt/lib`, or in the folder that `GLIBC_RUNTIME_LIB` names:

- `ld-linux-aarch64.so.1`, `libc.so.6`, `libm.so.6`, `libdl.so.2`, `libpthread.so.0`, `librt.so.1` and `libresolv.so.2` of glibc 2.41 or later. It must work under the system call filter that Android puts on apps.
- `libgcc_s.so.1` and `libstdc++.so.6`.
- `libnss_android.so.2`, a name service module that resolves host names through Android's `netd`. Without it the daemon cannot resolve the names of model endpoints, as Android has no `/etc/resolv.conf`.

`build.sh` warns when the archive is not the tested one.

## How it works

An app may only execute files that Android unpacked from its APK, so the programs and libraries are packaged as `lib*.so`. `BackendService` starts SurrealDB on a free loopback port and then the daemon, each through [a small launcher](native/launch.S) that has the kernel end them with the app, and glibc's own loader.

| Source | Content |
| --- | --- |
| `MainActivity.java` | Window: web UI, status page, menu |
| `BackendService.java` | Foreground service: start, stop, supervision, retries, export and restore |
| `StartReceiver.java` | Decides whether to start after a boot or an update |
| `Backup.java` | Backup file: write, read, check |
| `BackendFiles.java` | Private files, and the renames that replace the store |

Everything is in the app's private `files/backend/`: `store/` holds the database, its random password and the model settings with the keys (both 0600), `snapshot/` the store before the last restore.

## Check a build on a device

`VARIANT=com.kylin100.agentmemory.test standalone-app/build.sh` builds the same code as a debuggable app of that name on port 18765, which runs beside the real one. Use it with test data for anything that breaks things. The scripts in `device/` need `ANDROID_SERIAL`:

- `api.py` calls the service through `adb forward`. `api.py content` before and after an update or a restore shows whether anything changed. `seed`, `write`, `search` and `mcp` call the configured models.
- `bad-backups.py` makes damaged and misleading backup files from a good one, which a restore must refuse.
- `kill-at.py` ends the test app at a chosen step of a restore.

After a reboot, `adb logcat -d -s AgentMemory` should show `BOOT_COMPLETED start=true` without the app having been opened, and `api.py health` should answer.
