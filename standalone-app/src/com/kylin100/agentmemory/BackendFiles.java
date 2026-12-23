package com.kylin100.agentmemory;

import android.content.Context;
import android.system.Os;
import android.system.OsConstants;

import org.json.JSONArray;

import java.io.File;
import java.io.FileDescriptor;
import java.io.IOException;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.Proxy;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.LinkOption;
import java.nio.file.StandardCopyOption;
import java.security.SecureRandom;
import java.util.Base64;

final class BackendFiles {
    private static final String[] SONAMES = {
        "libc.so.6", "libm.so.6", "libdl.so.2", "libpthread.so.0", "librt.so.1",
        "libresolv.so.2", "libgcc_s.so.1", "libstdc++.so.6", "libnss_android.so.2"
    };
    private final Context context;
    final File root;
    final File nativeDir;
    final File libraries;
    final File ui;
    /** The memory in use: the database, its password and the model settings with the keys. */
    final File store;
    /** Where an export is checked and a restore builds the next store. */
    final File staging;
    /** The store as it was before the last restore. */
    final File snapshot;
    /** The store being replaced, until the new one has started. */
    private final File replaced;

    BackendFiles(Context context) {
        this.context = context.getApplicationContext();
        root = new File(context.getFilesDir(), "backend");
        nativeDir = new File(context.getApplicationInfo().nativeLibraryDir);
        libraries = new File(root, "libraries");
        ui = new File(root, "ui");
        store = new File(root, "store");
        staging = new File(root, "staging");
        snapshot = new File(root, "snapshot");
        replaced = new File(root, "replaced");
    }

    // A replacement is two renames, so an interrupted one shows in which folders exist: `replaced` without a store
    // means the new store was not in place yet, and with one, that it was.

    /** Put `next` in place of the store, which is kept until keepReplaced() or putBack(). */
    void replaceStore(File next) throws IOException {
        if (store.exists()) move(store, replaced);
        try {
            move(next, store);
        } catch (IOException error) {
            if (replaced.exists()) move(replaced, store);
            throw error;
        }
    }

    /** The new store works: the one before it becomes the snapshot. */
    void keepReplaced() throws IOException {
        if (!replaced.exists()) return;
        deleteTree(snapshot);
        move(replaced, snapshot);
    }

    /** The new store does not work: back to the one before it. */
    void putBack(File next) throws IOException {
        move(store, next);
        if (replaced.exists()) move(replaced, store);
    }

    boolean unsettled() { return replaced.exists(); }

    /** Settle what a process that ended halfway left behind. Returns whether a new store had been put in place. */
    boolean settle() throws IOException {
        boolean inPlace = replaced.exists() && store.exists();
        if (inPlace) keepReplaced();
        else if (replaced.exists()) move(replaced, store);
        deleteTree(staging);
        return inPlace;
    }

    private static void move(File from, File to) throws IOException {
        Files.move(from.toPath(), to.toPath(), StandardCopyOption.ATOMIC_MOVE);
    }

    /** Write a folder through to storage, so that a power cut after the renames cannot leave it half written. */
    static void sync(File path) throws Exception {
        File[] files = path.listFiles();
        if (files != null) for (File file : files) sync(file);
        FileDescriptor descriptor = Os.open(path.toString(), OsConstants.O_RDONLY, 0);
        try {
            Os.fsync(descriptor);
        } finally {
            Os.close(descriptor);
        }
    }

    void prepareRuntime() throws Exception {
        Files.createDirectories(libraries.toPath());
        Files.createDirectories(new File(root, "tmp").toPath());
        for (String soname : SONAMES) {
            File link = new File(libraries, soname);
            File library = new File(nativeDir, "libkylin_" + soname.substring(3) + ".so");
            if (!library.isFile()) throw new IOException("APK 缺少运行库 " + soname);
            if (Files.isSymbolicLink(link.toPath()) && Files.readSymbolicLink(link.toPath()).equals(library.toPath())) continue;
            Files.deleteIfExists(link.toPath());
            Os.symlink(library.toString(), link.toString());
        }
        String revision = Long.toString(context.getPackageManager()
                .getPackageInfo(context.getPackageName(), 0).lastUpdateTime);
        File stamp = new File(root, "ui.updated");
        if (!stamp.isFile() || !revision.equals(Files.readString(stamp.toPath()))) {
            deleteTree(ui);
            copyAssets("ui");
            Files.writeString(stamp.toPath(), revision);
        }
    }

    static File password(File folder) throws Exception {
        Files.createDirectories(folder.toPath());
        File file = new File(folder, "db.password");
        if (!file.isFile()) {
            byte[] random = new byte[32];
            new SecureRandom().nextBytes(random);
            atomicPrivate(file, Base64.getUrlEncoder().withoutPadding().encodeToString(random));
        }
        return file;
    }

    static void atomicPrivate(File file, String content) throws Exception {
        File scratch = File.createTempFile("private-", ".tmp", file.getParentFile());
        try {
            Os.chmod(scratch.toString(), 0600);
            Files.writeString(scratch.toPath(), content);
            Files.move(scratch.toPath(), file.toPath(), StandardCopyOption.ATOMIC_MOVE,
                    StandardCopyOption.REPLACE_EXISTING);
        } finally {
            Files.deleteIfExists(scratch.toPath());
        }
    }

    /** Run SurrealQL on the memory database; returns the result of each statement. */
    static JSONArray sql(int port, String password, String query) throws Exception {
        HttpURLConnection connection = connect(port, "/sql", 120000);
        JSONArray replies;
        try {
            connection.setRequestMethod("POST");
            connection.setRequestProperty("Surreal-NS", "memory");
            connection.setRequestProperty("Surreal-DB", "main");
            connection.setRequestProperty("Accept", "application/json");
            connection.setRequestProperty("Authorization", "Basic " + Base64.getEncoder().encodeToString(
                    ("root:" + password).getBytes(StandardCharsets.UTF_8)));
            connection.setDoOutput(true);
            try (java.io.OutputStream output = connection.getOutputStream()) {
                output.write(query.getBytes(StandardCharsets.UTF_8));
            }
            try (InputStream input = connection.getInputStream()) {
                replies = new JSONArray(new String(input.readAllBytes(), StandardCharsets.UTF_8));
            }
        } finally {
            connection.disconnect();
        }
        JSONArray results = new JSONArray();
        for (int index = 0; index < replies.length(); index++) {
            if (!"OK".equals(replies.getJSONObject(index).getString("status"))) throw new IOException("数据库查询失败。");
            results.put(replies.getJSONObject(index).get("result"));
        }
        return results;
    }

    static HttpURLConnection connect(int port, String route, int timeout) throws IOException {
        HttpURLConnection connection = (HttpURLConnection) new URL("http://127.0.0.1:" + port + route)
                .openConnection(Proxy.NO_PROXY);
        connection.setConnectTimeout(timeout);
        connection.setReadTimeout(timeout);
        connection.setInstanceFollowRedirects(false);
        return connection;
    }

    static void deleteTree(File path) throws IOException {
        if (Files.isDirectory(path.toPath(), LinkOption.NOFOLLOW_LINKS)) {
            File[] files = path.listFiles();
            if (files == null) throw new IOException("无法读取应用目录。");
            for (File file : files) deleteTree(file);
        }
        Files.deleteIfExists(path.toPath());
    }

    private void copyAssets(String path) throws Exception {
        String[] entries = context.getAssets().list(path);
        if (entries != null && entries.length > 0) {
            Files.createDirectories(new File(root, path).toPath());
            for (String entry : entries) copyAssets(path + "/" + entry);
        } else {
            try (InputStream input = context.getAssets().open(path)) {
                Files.copy(input, new File(root, path).toPath(), StandardCopyOption.REPLACE_EXISTING);
            }
        }
    }
}
