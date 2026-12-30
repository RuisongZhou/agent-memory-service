package com.kylinos.ai.memory.manager;

import com.kylinos.ai.memory.IMemoryService;

import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.os.Process;
import android.provider.MediaStore;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import android.provider.DocumentsContract;
import java.io.*;
import org.json.JSONObject;

final class BackupFiles {
    static final int EXPORT = 101, PREVIEW = 102;
    private static final int LIMIT = 32 * 1024 * 1024;

    static String transfer(Context context, IMemoryService service, Uri document, String operation, String digest)
            throws Exception {
        boolean exporting = operation.equals("export");
        int mode = exporting ? Intent.FLAG_GRANT_WRITE_URI_PERMISSION : Intent.FLAG_GRANT_READ_URI_PERMISSION;
        if (document == null || !"content".equals(document.getScheme()) ||
                context.checkUriPermission(document, Process.myPid(), Process.myUid(), mode) != PackageManager.PERMISSION_GRANTED ||
                (!DocumentsContract.isDocumentUri(context, document) &&
                    (exporting || !MediaStore.AUTHORITY.equals(document.getAuthority()))))
            return "{\"error\":\"DOCUMENT\"}";
        File stage = File.createTempFile("transfer", null, context.getCacheDir());
        try (RandomAccessFile local = new RandomAccessFile(stage, "rw")) {
            if (!stage.delete()) throw new IOException();
            if (!exporting) {
                try (InputStream source = context.getContentResolver().openInputStream(document)) {
                    byte[] buffer = new byte[65536];
                    int size = 0;
                    for (int read; (read = source.read(buffer)) != -1;) {
                        size += read;
                        if (size > LIMIT) return "{\"error\":\"BACKUP_LIMIT\"}";
                        local.write(buffer, 0, read);
                    }
                }
                local.seek(0);
            }
            String request = new JSONObject().put("op", operation).put("digest", digest).toString();
            String response;
            try (ParcelFileDescriptor file = ParcelFileDescriptor.dup(local.getFD())) {
                response = service.manage(request, file);
            }
            if (exporting && new JSONObject(response).has("exported")) {
                local.seek(0);
                try (OutputStream target = context.getContentResolver().openOutputStream(document, "wt")) {
                    byte[] buffer = new byte[65536];
                    for (int read; (read = local.read(buffer)) != -1;) target.write(buffer, 0, read);
                }
            }
            return response;
        }
    }
}
