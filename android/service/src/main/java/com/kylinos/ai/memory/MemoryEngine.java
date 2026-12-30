package com.kylinos.ai.memory;

import android.content.Context;
import android.os.*;
import java.util.concurrent.*;

/** The Rust core and its only thread, shared by both services of this process. */
final class MemoryEngine {
    static { System.loadLibrary("memory_service"); }
    private static native String runNative(String path, String input, String source, int fd);
    private static native void saveRecallsNative();
    private static native void releaseNative();
    private static native void flushNative();

    private static final Runnable FLUSH = MemoryEngine::flushNative;
    private static final Runnable SAVE_RECALLS = MemoryEngine::saveRecallsNative;
    private static final Runnable RELEASE = MemoryEngine::releaseNative;
    private static final Handler WORKER = start();

    private MemoryEngine() {}

    private static Handler start() {
        HandlerThread thread = new HandlerThread("memory");
        thread.start();
        return new Handler(thread.getLooper());
    }

    /** Runs one request of the core and waits for its answer. */
    static String run(Context context, String request, boolean changesIndex, String source) {
        return submit(context, request, changesIndex, source, null);
    }

    static String submit(Context context, String request, boolean changesIndex, String source, ParcelFileDescriptor file) {
        String path = context.getNoBackupFilesDir() + "/memory.db";
        FutureTask<String> task = new FutureTask<>(() -> {
            WORKER.removeCallbacks(RELEASE);
            try {
                String result = runNative(path, request, source, file == null ? -1 : file.getFd());
                if (!WORKER.hasCallbacks(SAVE_RECALLS)) WORKER.postDelayed(SAVE_RECALLS, 1000);
                if (changesIndex && !WORKER.hasCallbacks(FLUSH)) WORKER.postDelayed(FLUSH, 250);
                return result;
            } finally {
                if (file != null) try { file.close(); } catch (java.io.IOException ignored) {}
                WORKER.postDelayed(RELEASE, 300000);
            }
        });
        WORKER.post(task);
        try {
            return task.get();
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
            throw new IllegalStateException(e);
        } catch (ExecutionException e) {
            throw new IllegalStateException(e);
        }
    }

    /** Closes the store after pending requests. The next request opens it again. */
    static void trim() {
        WORKER.removeCallbacks(RELEASE);
        WORKER.post(RELEASE);
    }
}
