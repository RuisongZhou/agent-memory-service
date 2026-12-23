# Agent 记忆 (archived)

> **No longer maintained. Do not install it.** The native AgentMemoryService on [main](https://github.com/RuisongZhou/agent-memory-service/tree/main) replaces this app. A review found defects that can lose memories, expose a model key or give a restored file control of the database. They are listed in [KNOWN_ISSUES.md](KNOWN_ISSUES.md) and will not be fixed.

This directory keeps the source of the last version, 0.3.0, for reference. The app (`com.kylin100.agentmemory`) carried the `agent-memoryd` daemon and web UI of this branch, the SurrealDB database, and the glibc libraries both need, and ran them on Android without root. Agents on the device reached it over HTTP or MCP.

It shares no memories with the native service (`dev.moss.memory`), which cannot read its backups. It was never registered in AgentRuntimeService.

## If it is still installed

- **Uninstalling it or clearing its data deletes the memories.** To keep a copy, use 导出备份 first. The backup is not encrypted.
- Restore only files you exported yourself, and stop the agents from writing while a restore runs.
- Any app on the device can read, change and delete the memories and change the model settings, as the port has no sign-in.
- Before you enter a new model key, look in the web UI (模型设置) at which endpoints will receive it.

## What it did

The following describes 0.3.0, which was used on one tablet with a Kylin build of Android 16 and WebView 101. The numbers refer to [KNOWN_ISSUES.md](KNOWN_ISSUES.md).

- **Service.** SurrealDB and the daemon ran under a foreground service, on `http://127.0.0.1:8765` with MCP at `/mcp?platform=NAME`. A port taken before the start was reported (but see 8).
- **Network.** Dialogue, memories and queries went to the generation, embedding and rerank endpoints in the model settings, by default hosted Qwen models.
- **Automatic start.** After a boot, unless switched off. After an update, if the backend had been running (but see 5). A failed automatic start was retried up to eight times within about five minutes.
- **Export** wrote a zip with the whole database as SurrealQL, after restoring it aside and comparing row counts. It left out the settings file with the model keys, the database password and the database accounts. It did include the logs of model calls, with model names, requests and raw replies (see 12).
- **Restore** checked the file, asked, built the new database aside, and then replaced the old one, which stayed as a snapshot for 撤销上次恢复. The checksums are part of the file, so they find damage and careless edits only: an edited file with matching checksums is accepted (see 3 and 4). A failure or an ending of the app during the replacement is not always handled or reported correctly (see 1 and 2).

### Closing the window

Kylin's Android has a global setting `enabled_exp_config_clear_process`. Unless it is 0, closing the window of any third-party app ends its whole process, foreground services included. The system then started the service again, which took 12 seconds in one test.

## Source

| Path | Content |
| --- | --- |
| `src/…/MainActivity.java` | Window: web UI, status page, menu |
| `src/…/BackendService.java` | Foreground service: start, stop, supervision, retries, export and restore |
| `src/…/StartReceiver.java` | Decides whether to start after a boot or an update |
| `src/…/Backup.java` | Backup file: write, read, check. Describes the format |
| `src/…/BackendFiles.java` | Private files, and the renames that replace the store |
| `native/` | Launcher that has the kernel signal the backend when the app ends |
| `daemon/build.sh`, `package.sh`, `build.sh` | Build the daemon and web UI, package, compile and sign |
| `checks/Checks.java` | Check of the backup format, run by `build.sh` |

An app may only execute files that Android unpacked from its APK, so the programs and libraries were packaged as `lib*.so`. The app kept everything in its private `files/backend/`: `store/` with the database, its random password and the model settings with the keys, and `snapshot/` with the store before the last restore.

The device test scripts are not archived: one could delete memories of the real app, one could overwrite the backup it read, and one ended the app in the middle of a restore.

## Build record

The scripts are kept as they were. With the inputs below they produced an APK whose entries are byte-identical to the tested 0.3.0. They ran on Apple Silicon with an ARM64 Docker engine, JDK 21, Node.js, clang, Rust, and an Android SDK with platform 36 and build-tools 36.0.0. All paths and the signing key come from the environment variables that `build.sh` names. No key is in this repository, so an APK built from here cannot update an installed app that was signed with another key.

| Component | Version | Source | SHA-256 | License |
| --- | --- | --- | --- | --- |
| agent-memoryd and web UI | `09c45c5389e568ffb30bc241d9d80641ac3fa6eb` of this branch | Built by `daemon/build.sh` in a pinned Rust 1.100.1 image | binary: `b1bd6e2cf11e4eafe62b57454ff57ea28d268abeb0c09e03fbfd75960b832ea7` | MIT, with Apache-2.0 parts from Mem0. Dependencies have their own licenses |
| SurrealDB | 3.3.5 | [surreal-v3.3.5.linux-arm64.tgz](https://github.com/surrealdb/surrealdb/releases/download/v3.3.5/surreal-v3.3.5.linux-arm64.tgz) | `de945afaf48660a0d7370d7f631dc964a4cceb46b9cfe0c92ede9061df4cc5e6` | Business Source License 1.1 with an additional use grant |
| glibc runtime | 2.44, build r3 | **Not published** | `3bf24656f9ad477414927c45e91741782a149d2df5a9bc719cb00cf1b80ab44c` | See below |

**The complete APK cannot be built from public sources.** The glibc runtime is a private build, and its own patches are not published. It contains:

- glibc 2.44, LGPL-2.1-or-later, with the patches of [termux-pacman/glibc-packages](https://github.com/termux-pacman/glibc-packages) at `3d99b66`, MIT, and own patches for the system call filter, loader and temporary files of Android apps.
- `libgcc_s.so.1` and `libstdc++.so.6` of GCC 14 from Debian trixie, GPL-3.0-or-later with the GCC Runtime Library Exception.
- `libnss_android.so.2`, an own module that resolves host names through Android's `netd`. Its source is not published and states no license.

`package.sh` expects these libraries as regular files in the archive (see 13).

**Do not distribute an APK built from here.** It contains no license texts and comes with no corresponding source for the libraries, which their licenses require. The Business Source License is not an open source license: it must be shown with every copy, and its grant excludes offering the database as a service.
