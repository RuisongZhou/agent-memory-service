package com.kylin100.agentmemory;

import org.json.JSONException;
import org.json.JSONObject;

import java.io.BufferedInputStream;
import java.io.ByteArrayOutputStream;
import java.io.EOFException;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.util.zip.ZipEntry;
import java.util.zip.ZipException;
import java.util.zip.ZipInputStream;
import java.util.zip.ZipOutputStream;

/**
 * The backup file: a zip holding, in this order, manifest.json, manifest.sha256 (of manifest.json) and memory.surql,
 * the database as SurrealQL. The manifest gives the format, its version, the time, the app version, the row counts
 * and the size and SHA-256 of memory.surql. It holds no credentials. The checksums find damage and careless edits;
 * they are not a signature.
 */
final class Backup {
    static final int VERSION = 1;
    private static final String FORMAT = "agent-memory-backup";
    private static final long SPARE = 200L << 20;

    private Backup() {}

    static JSONObject manifest(String createdAt, String appVersion, JSONObject counts, File dump) throws Exception {
        return new JSONObject().put("format", FORMAT).put("version", VERSION).put("createdAt", createdAt)
                .put("appVersion", appVersion).put("counts", counts)
                .put("database", new JSONObject().put("bytes", dump.length()).put("sha256", sha256(dump)));
    }

    static void write(OutputStream output, JSONObject manifest, File dump) throws Exception {
        byte[] text = manifest.toString(2).getBytes(StandardCharsets.UTF_8);
        try (ZipOutputStream zip = new ZipOutputStream(output)) {
            zip.putNextEntry(new ZipEntry("manifest.json"));
            zip.write(text);
            zip.putNextEntry(new ZipEntry("manifest.sha256"));
            zip.write(hex(digest().digest(text)).getBytes(StandardCharsets.UTF_8));
            zip.putNextEntry(new ZipEntry("memory.surql"));
            try (InputStream input = new FileInputStream(dump)) {
                input.transferTo(zip);
            }
        }
    }

    /** Check the whole file and unpack its database to `dump`; returns the manifest. */
    static JSONObject read(InputStream file, File dump) throws IOException {
        try (ZipInputStream zip = new ZipInputStream(new BufferedInputStream(file, 1 << 16))) {
            if (!next(zip, "manifest.json")) throw new IOException("这不是「Agent 记忆」的备份文件。");
            byte[] text = small(zip);
            if (!next(zip, "manifest.sha256")
                    || !hex(digest().digest(text)).equals(new String(small(zip), StandardCharsets.UTF_8))) throw damaged();
            JSONObject manifest = new JSONObject(new String(text, StandardCharsets.UTF_8));
            if (!FORMAT.equals(manifest.getString("format"))) throw new IOException("这不是「Agent 记忆」的备份文件。");
            int version = manifest.getInt("version");
            if (version != VERSION) {
                throw new IOException("备份文件的格式版本是 " + version + "，这个应用只支持版本 " + VERSION + "。");
            }
            manifest.getString("createdAt");
            manifest.getString("appVersion");
            summaryOf(manifest.getJSONObject("counts"));
            JSONObject database = manifest.getJSONObject("database");
            long bytes = database.getLong("bytes");
            requireSpace(dump, bytes);
            if (!next(zip, "memory.surql")) throw damaged();
            MessageDigest digest = digest();
            long size = 0;
            try (FileOutputStream output = new FileOutputStream(dump)) {
                byte[] buffer = new byte[1 << 16];
                for (int read; (read = zip.read(buffer)) >= 0;) {
                    size += read;
                    if (size > bytes) throw damaged();
                    digest.update(buffer, 0, read);
                    output.write(buffer, 0, read);
                }
            }
            if (size != bytes || !hex(digest.digest()).equals(database.getString("sha256"))) throw damaged();
            if (zip.getNextEntry() != null) throw damaged();
            return manifest;
        } catch (JSONException | ZipException | EOFException | IllegalArgumentException broken) {
            throw damaged();
        }
    }

    /** Room for the dump, the database built from it and the database's own temporary files. */
    static void requireSpace(File near, long dumpBytes) throws IOException {
        long needed = dumpBytes * 3 + SPARE;
        if (near.getParentFile().getUsableSpace() < needed) {
            throw new IOException("存储空间不足，需要约 " + (needed >> 20) + " MB。");
        }
    }

    /** What the user decides on: when it was exported and how much is in it. */
    static String summary(JSONObject manifest) throws JSONException {
        return "导出时间：" + manifest.getString("createdAt").replaceFirst("T(\\d\\d:\\d\\d).*", " $1")
                + "（App " + manifest.getString("appVersion") + "）\n" + summaryOf(manifest.getJSONObject("counts"));
    }

    static String summaryOf(JSONObject counts) throws JSONException {
        JSONObject tables = counts.getJSONObject("tables"), types = counts.getJSONObject("memories");
        int memories = tables.optInt("memories"), facts = types.optInt("fact"), instructions = types.optInt("instruction");
        return "记忆 " + memories + " 条（事实 " + facts + "，指令 " + instructions + "，其他 " + (memories - facts - instructions)
                + "），会话 " + counts.getInt("sessions") + " 个，实体 " + (tables.optInt("mem0_entities") + tables.optInt("entities"))
                + " 个，写入记录 " + tables.optInt("requests") + " 条，检索记录 " + tables.optInt("retrieval_log") + " 条";
    }

    static String sha256(File file) throws IOException {
        try (InputStream input = new FileInputStream(file)) {
            return sha256(input);
        }
    }

    static String sha256(InputStream input) throws IOException {
        MessageDigest digest = digest();
        byte[] buffer = new byte[1 << 16];
        for (int read; (read = input.read(buffer)) >= 0;) digest.update(buffer, 0, read);
        return hex(digest.digest());
    }

    static MessageDigest digest() {
        try {
            return MessageDigest.getInstance("SHA-256");
        } catch (NoSuchAlgorithmException impossible) {
            throw new IllegalStateException(impossible);
        }
    }

    static String hex(byte[] bytes) {
        StringBuilder text = new StringBuilder();
        for (byte value : bytes) text.append(String.format("%02x", value));
        return text.toString();
    }

    private static IOException damaged() {
        return new IOException("备份文件已损坏，或者内容被改动过。");
    }

    private static boolean next(ZipInputStream zip, String name) throws IOException {
        ZipEntry entry = zip.getNextEntry();
        return entry != null && entry.getName().equals(name);
    }

    private static byte[] small(InputStream input) throws IOException {
        ByteArrayOutputStream bytes = new ByteArrayOutputStream();
        byte[] buffer = new byte[4096];
        for (int read; (read = input.read(buffer)) >= 0;) {
            bytes.write(buffer, 0, read);
            if (bytes.size() > 1 << 20) throw damaged();
        }
        return bytes.toByteArray();
    }
}
