# Known issues of Agent 记忆 0.3.0

A review of the source in [PR #68](https://github.com/RuisongZhou/agent-memory-service/pull/68) (commit `3139993`) found the issues below. The app is no longer maintained, and **none of them will be fixed**. The Java files are in `src/com/kylin100/agentmemory/`.

*Reproduced* means shown on a Mac with temporary data and the app's own classes or commands. *Inferred* means concluded from the code. Nothing was reproduced on a device or with real memories.

## Serious

### 1. A failure late in a restore can discard new memories

- **Trigger:** A restore runs while agents use the service, an older snapshot exists, and that snapshot cannot be removed, for example because of a storage error.
- **Effect:** The restored database already accepts writes when the old snapshot is removed. If that fails, the app goes back to the old database and deletes the restored one with everything written to it since. The old snapshot may be partly deleted.
- **Files:** `BackendService.java` (`replaceWith`, `runJob`), `BackendFiles.java` (`keepReplaced`, `putBack`)
- **Evidence:** The loss is reproduced with the file operations. Writes over HTTP at that moment are inferred.

### 2. After an interrupted restore, the app can report the wrong state

- **Trigger:** The app ends after the old database has become the snapshot but before the operation is marked as finished, or during a first restore with no database before it. Also a second storage error while an interrupted restore is being cleaned up.
- **Effect:** The app says that the memories are unchanged although they were replaced. When going back fails, it still says that the old memories are in use. A half-deleted snapshot can be offered for 撤销上次恢复. The parent folder is not synchronized after the renames, so the result of a power cut is not certain.
- **Files:** `BackendService.java` (`restore`, `runJob`, `replaceWith`, `startBackend`), `BackendFiles.java` (`settle`, `keepReplaced`, `sync`)
- **Evidence:** The wrong messages after an ending are reproduced with the app's classes and a simulated Android context. The rest is inferred.

### 3. Size and version in a backup are not range-checked

- **Trigger:** A backup file whose manifest states an extreme size or version.
- **Effect:** The calculation of the space needed can overflow and pass, and a version outside the integer range can be taken for the supported one. The real size is compared while the data is already being written, so a file can fill the storage before it is refused.
- **Files:** `Backup.java` (`read`, `requireSpace`)
- **Evidence:** Both passed checks are reproduced. Filling the storage is inferred.

### 4. A backup can bring more than memories into the database

- **Trigger:** Restoring a file that somebody else made or changed.
- **Effect:** A backup is a SurrealQL script, and the import runs it with full rights on the new database. Afterwards only row counts are compared. The checksums are part of the file and prove nothing about its origin. Definitions that came with the file stay active in the database and can affect later reads and writes. The import runs in a separate database, which protects the current memories only until the user's restore replaces them.
- **Files:** `BackendService.java` (`restoreFrom`, `build`, `counts`, `tool`), `Backup.java` (`read`)
- **Evidence:** Inferred. No harmful file was tried, and running system commands this way was not shown.

### 5. An update can undo a stop

- **Trigger:** The app is updated after the user chose 停止服务 but before the service has worked off that command, for example during a long export or start.
- **Effect:** The app remembers both the stop and a running service, gives the running service priority, and starts it again after the update.
- **Files:** `BackendService.java` (`restore`, `onStartCommand`, `runCommand`), `StartReceiver.java`
- **Evidence:** The contradictory state and its reading are reproduced. The start after the update is inferred.

### 6. Two device test scripts could destroy data

- **Trigger:** Running the clean-up command without choosing the test app, or writing generated test files into the folder of the source backup.
- **Effect:** The clean-up addressed the real app by default and deleted the memories of a project whatever their source, in one page only, without reporting the rest as a failure. The generator could overwrite the backup it was reading.
- **Files:** `device/api.py`, `device/bad-backups.py`. **They are not archived here** and exist only in PR #68. Do not use them. `device/kill-at.py`, which ended the test app on purpose, is left out as well.
- **Evidence:** Reproduced with simulated replies and a synthetic backup.

### 7. A new model key can go to an unexpected endpoint

- **Trigger:** The user enters a key with 配置模型 Key after the model endpoints were changed, by the user earlier or by another app that can reach the port.
- **Effect:** The dialog replaces the key, keeps the endpoints and does not show them. The new key is then sent to them.
- **Files:** `MainActivity.java` (`editModelKey`, `saveModelKey`), `BackendService.java` (`startMemory`), and the model settings of the daemon
- **Evidence:** Inferred. The web UI does ask for the key again when an endpoint moves to another host.

### 8. A reply on the port is not proof of the app's own process

- **Trigger:** Another program takes the port between the check that it is free and the start of the app's process.
- **Effect:** The app checks that its process is alive and that something answers on the port, but not that the two belong together. It could take the other program's reply as its own, finish a restore on that basis, show the other program's page, or send it the database password.
- **Files:** `BackendService.java` (`requireFreePort`, `startDatabase`, `startMemory`, `ready`), `BackendFiles.java` (`sql`), `MainActivity.java` (`checkHealth`)
- **Evidence:** Inferred. A port that was taken before the start is detected.

## Less serious

### 9. A process can be left without supervision

- **Trigger:** Reading the settings file fails right after a process was started.
- **Effect:** The app has no reference to the process and cannot stop it. A retry can then find the database locked. The launcher does not help, as it reacts only when the thread that started the process ends.
- **Files:** `BackendService.java` (`launch`, `secrets`), `native/launch.S`
- **Evidence:** Inferred.

### 10. Clean-up after an interruption blocks the main thread

- **Trigger:** The app starts after an interrupted export or restore of a large database.
- **Effect:** Folders are deleted on the main thread, before the foreground service is up. Android may end the app for not responding.
- **Files:** `BackendService.java` (`restore`, `onCreate`), `BackendFiles.java` (`settle`, `deleteTree`), `StartReceiver.java`
- **Evidence:** Inferred.

### 11. Results of file choosers and links are not restricted

- **Trigger:** A file chooser that returns something other than the chosen document, a link with an unusual scheme, or a crash of the page renderer.
- **Effect:** The returned address is read, written or, after a failed export, deleted without a check. Links are passed to other apps whatever their scheme. After a renderer crash the app asks the dead page for its address, which can make the recovery fail.
- **Files:** `MainActivity.java` (`setupWeb`, `recreateWeb`, `openExternal`, `onActivityResult`), `BackendService.java` (`export`)
- **Evidence:** Inferred. The packaged web UI was not found to use a file input, and no leak was shown.

### 12. Backups contain logs of model calls

- **Trigger:** Every export.
- **Effect:** The database logs each generation call with the model name, the request and the raw reply, errors included. They are part of the unencrypted backup. If a provider repeats sensitive text in a reply, the backup contains it. The app's own text says only that the key and the model settings are left out.
- **Files:** `BackendService.java` (`export`, `keep`), `MainActivity.java`, and `llm_responses` in the daemon
- **Evidence:** Reproduced with an export of synthetic data. The database password was not in it, and no real key was found.

### 13. Symbolic links in the runtime archive give an unusable APK

- **Trigger:** Building with a glibc archive in which a library is a symbolic link, as `libstdc++.so.6` usually is.
- **Effect:** The library is packaged as an empty file without an error, and the app cannot start.
- **Files:** `package.sh`
- **Evidence:** The empty file is reproduced. The archive used for 0.3.0 has regular files.

### 14. The risky parts have no unit tests

- **Trigger:** Any change to the code.
- **Effect:** `checks/Checks.java` covers the backup format only. Replacing the database, stopping and restarting were checked by hand with scripts, one of which described a step of the restore wrongly.
- **Files:** `checks/Checks.java`, and the scripts named in issue 6
- **Evidence:** Read from the code.

### 15. The notification may not be visible

- **Trigger:** A new installation on standard Android 13 or later.
- **Effect:** The app does not ask for permission to show notifications, so the 停止 button in the notification is usually missing. The service still runs, and the menu can stop it.
- **Files:** `AndroidManifest.xml`, `BackendService.java` (`notification`)
- **Evidence:** Inferred from the code and Android's documentation.

## By design

The port `127.0.0.1:8765` has no sign-in. Every app on the device with network access can read, change and delete memories and change the model settings. The daemon refuses requests from web pages of other origins, but not those of apps.

## Never tested

Eight failed automatic starts in a row, an export ended halfway, a power cut, low storage, a very large database, a downgrade to 0.2.0, and devices other than one Kylin tablet.
