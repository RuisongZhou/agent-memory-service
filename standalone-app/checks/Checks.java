package com.kylin100.agentmemory;

import java.io.File;
import java.nio.file.Files;

/** Run by build.sh on the host: the backup file format. */
public final class Checks {
    public static void main(String[] args) throws Exception {
        backup();
        System.out.println("checks passed: backup format");
    }

    /** A backup reads back, and every kind of damage is refused. */
    private static void backup() throws Exception {
        File folder = Files.createTempDirectory("backup").toFile(), dump = new File(folder, "in"), out = new File(folder, "out");
        Files.writeString(dump.toPath(), "INSERT 记忆;".repeat(5000));
        org.json.JSONObject counts = new org.json.JSONObject("{\"tables\":{\"memories\":3},\"memories\":{\"fact\":2,\"instruction\":1},\"sessions\":4}");
        org.json.JSONObject manifest = Backup.manifest("2026-12-23T18:30:05+08:00", "0.3.0", counts, dump);
        byte[] file = zip(manifest, dump);
        check(Backup.summary(Backup.read(new java.io.ByteArrayInputStream(file), out)).contains("记忆 3 条（事实 2，指令 1，其他 0），会话 4 个"), "summary");
        check(Files.mismatch(dump.toPath(), out.toPath()) == -1, "content");
        refuse(java.util.Arrays.copyOf(file, file.length / 2), out, "损坏");
        refuse("hello".getBytes(), out, "不是");
        int survived = 0;
        for (int at = 60; at < file.length - 400; at += 97) {
            byte[] bent = file.clone();
            bent[at] ^= 0x20;
            try {
                Backup.read(new java.io.ByteArrayInputStream(bent), out);
                // A bit outside the content, such as a time stamp in a zip header, changes nothing that is restored.
                check(Files.mismatch(dump.toPath(), out.toPath()) == -1, "bent file accepted at " + at);
                survived++;
            } catch (java.io.IOException refused) {
                // As it should be.
            }
        }
        check(survived < 5, "bent files accepted: " + survived);
        refuse(zip(Backup.manifest("t", "v", counts, dump).put("version", 2), dump), out, "版本是 2");
        refuse(zip(Backup.manifest("t", "v", counts, dump).put("format", "x"), dump), out, "不是");
        File other = new File(folder, "other");
        Files.writeString(other.toPath(), "DELETE memories;");
        refuse(zip(manifest, other), out, "损坏");
        for (File used : folder.listFiles()) used.delete();
        folder.delete();
    }

    private static byte[] zip(org.json.JSONObject manifest, File dump) throws Exception {
        java.io.ByteArrayOutputStream bytes = new java.io.ByteArrayOutputStream();
        Backup.write(bytes, manifest, dump);
        return bytes.toByteArray();
    }

    private static void refuse(byte[] file, File out, String reason) throws Exception {
        try {
            Backup.read(new java.io.ByteArrayInputStream(file), out);
        } catch (java.io.IOException refused) {
            check(refused.getMessage().contains(reason), "refused with: " + refused.getMessage());
            return;
        }
        throw new AssertionError("accepted, expected " + reason);
    }

    private static void check(boolean fine, String message) {
        if (!fine) throw new AssertionError(message);
    }
}
