package com.kylin100.agentmemory;

import android.app.ActivityManager;
import android.app.ApplicationExitInfo;
import android.app.ForegroundServiceStartNotAllowedException;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.net.Uri;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.os.SystemClock;
import android.provider.DocumentsContract;
import android.provider.Settings;
import android.util.Log;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.BufferedReader;
import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.io.OutputStream;
import java.net.BindException;
import java.net.HttpURLConnection;
import java.net.InetSocketAddress;
import java.net.ServerSocket;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.StandardCopyOption;
import java.security.DigestOutputStream;
import java.security.MessageDigest;
import java.time.OffsetDateTime;
import java.time.temporal.ChronoUnit;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.ScheduledExecutorService;
import java.util.concurrent.ScheduledFuture;
import java.util.concurrent.Executors;
import java.util.concurrent.TimeUnit;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

public final class BackendService extends Service {
    /** From the user. A stop holds until the user, or a boot with autostart on, starts the backend again. */
    static final String START = "start", STOP = "stop", RESTART = "restart";
    /** After a boot or an update, or from the system: tried again for some minutes, as the network may come late. */
    static final String AUTO = "auto";
    /** Backups. A restore is asked for in two steps: INSPECT the file, then RESTORE it or CANCEL. */
    static final String EXPORT = "export", INSPECT = "inspect", RESTORE = "restore", CANCEL = "cancel", UNDO = "undo";
    private static final Set<String> JOBS = Set.of(EXPORT, INSPECT, RESTORE, CANCEL, UNDO);
    private static final int[] RETRY_SECONDS = {5, 10, 20, 30, 60, 60, 60, 60};
    static final int PORT = Config.PORT;
    static final String ADDRESS = "127.0.0.1:" + PORT;
    private static final String TAG = "AgentMemory";
    private static final String CHANNEL = "memory_backend";
    private static final int NOTIFICATION = 8765;
    private final Handler main = new Handler(Looper.getMainLooper());
    private final ScheduledExecutorService worker = Executors.newSingleThreadScheduledExecutor();
    private BackendFiles files;
    private Database database;
    private Child memory;
    private int requestId;
    private long previousSettings, rolledBack;
    private int settingsRestarts;
    private ScheduledFuture<?> retry;
    private int attempt;
    private boolean commanded;

    /** INTERRUPTED: it was running when the app's process ended, and nothing has started it since. */
    enum Phase { STOPPED, STARTING, RUNNING, STOPPING, FAILED, INTERRUPTED }

    static final class Status {
        final Phase phase;
        final String message;
        final String detail;
        Status(Phase phase, String message, String detail) {
            this.phase = phase;
            this.message = message;
            this.detail = detail;
        }
    }

    /** A backup or restore as the window shows it. */
    static final class Job {
        enum State { WORKING, ASK, DONE, FAILED }
        final State state;
        final String title;
        final String message;
        /** The checked file, while the user is asked. */
        final JSONObject manifest;
        Job(State state, String title, String message, JSONObject manifest) {
            this.state = state;
            this.title = title;
            this.message = message;
            this.manifest = manifest;
        }
    }

    /** Something only the user can put right, so trying again is no use. */
    private static final class SetupException extends IOException {
        SetupException(String message) { super(message); }
    }

    private static volatile Status status = new Status(Phase.STOPPED, "记忆服务已停止", "");
    private static volatile Job job;
    private static volatile boolean stoppedByUser;
    private static boolean restored, wasRunning;

    static Status status() { return status; }
    static Job job() { return job; }
    static void dismiss(Job shown) { if (job == shown) job = null; }

    /** Whether the backend was running when the process before this one ended. Call restore() first. */
    static boolean wasRunning() { return wasRunning; }

    /**
     * A new process knows nothing about the last one. Once per process, before anything else: show why the backend is
     * not running when the last process failed or ended with it (its child processes ended too), and settle a restore
     * that was cut short.
     */
    static synchronized void restore(Context context) {
        if (restored) return;
        restored = true;
        SharedPreferences saved = saved(context);
        String phase = saved.getString("phase", "");
        stoppedByUser = saved.getBoolean("stoppedByUser", phase.equals(Phase.STOPPED.name()));
        // Stopping, but not for the user: a restart or a restore was about to start it again.
        wasRunning = phase.equals(Phase.RUNNING.name()) || phase.equals(Phase.STARTING.name())
                || phase.equals(Phase.STOPPING.name()) && !stoppedByUser;
        if (wasRunning) {
            record(context, new Status(Phase.INTERRUPTED, "记忆服务上次意外中断", interruption(context, saved.getInt("boot", -1))));
        } else if (phase.equals(Phase.FAILED.name()) || phase.equals(Phase.INTERRUPTED.name())) {
            status = new Status(Phase.valueOf(phase), saved.getString("message", ""), saved.getString("detail", ""));
        }
        String unfinished = saved.getString("job", null);
        String title = unfinished + "没有完成", outcome = "应用在操作中途被结束，原来的记忆没有改动。";
        try {
            if (new BackendFiles(context).settle()) {
                title = unfinished + "已经换上，但没有走完";
                outcome = "应用在最后一步被结束。新的记忆已经换上，原来的留作快照，可以用「撤销上次恢复」换回来。";
            }
        } catch (IOException error) {
            if (unfinished == null) unfinished = RESTORE_TITLE;
            title = unfinished + "没有完成";
            outcome = "上次的操作被打断，整理数据时出错：" + error.getMessage();
        }
        if (unfinished == null) return;
        if (unfinished.equals(EXPORT_TITLE)) outcome = "应用在导出中途被结束。请删掉没有写完的文件，重新导出。";
        saved.edit().remove("job").commit();
        job = new Job(Job.State.FAILED, title, outcome, null);
    }

    static boolean autostart(Context context) { return saved(context).getBoolean("autostart", true); }
    static void setAutostart(Context context, boolean on) { saved(context).edit().putBoolean("autostart", on).commit(); }

    static void refused(Context context) {
        record(context, new Status(Phase.FAILED, "记忆服务自动启动失败", "系统不允许应用在后台启动服务。"));
    }

    private static void setStoppedByUser(Context context, boolean stopped) {
        stoppedByUser = stopped;
        saved(context).edit().putBoolean("stoppedByUser", stopped).commit();
    }

    private static void record(Context context, Status next) {
        status = next;
        saved(context).edit().putString("phase", next.phase.name()).putString("message", next.message)
                .putString("detail", next.detail).putInt("boot", bootCount(context)).commit();
    }

    private static SharedPreferences saved(Context context) {
        return context.getSharedPreferences("backend", Context.MODE_PRIVATE);
    }

    private static int bootCount(Context context) {
        return Settings.Global.getInt(context.getContentResolver(), Settings.Global.BOOT_COUNT, -1);
    }

    private static String interruption(Context context, int boot) {
        if (boot != bootCount(context)) {
            return autostart(context) ? "设备重启过，应用还没有收到系统的开机通知。" : "设备重启过，「开机自动启动」是关闭的。";
        }
        for (ApplicationExitInfo exit : context.getSystemService(ActivityManager.class)
                .getHistoricalProcessExitReasons(context.getPackageName(), 0, 10)) {
            if (!context.getPackageName().equals(exit.getProcessName())) continue;
            if (String.valueOf(exit.getDescription()).contains("remove task")) {
                return "关闭窗口时，系统清理了应用进程（全局设置 enabled_exp_config_clear_process 处于开启）。";
            }
            switch (exit.getReason()) {
                case ApplicationExitInfo.REASON_PACKAGE_UPDATED: return "应用更新时停止了服务。";
                case ApplicationExitInfo.REASON_USER_REQUESTED:
                case ApplicationExitInfo.REASON_USER_STOPPED: return "应用被强行停止或更新，服务随之结束。";
                case ApplicationExitInfo.REASON_LOW_MEMORY: return "系统内存不足，结束了应用。";
                case ApplicationExitInfo.REASON_CRASH:
                case ApplicationExitInfo.REASON_CRASH_NATIVE: return "应用崩溃，服务随之结束。";
                case ApplicationExitInfo.REASON_SIGNALED: return "应用进程被信号 " + exit.getStatus() + " 结束，服务随之结束。";
                default: return "应用进程被结束（原因 " + exit.getReason() + "，状态 " + exit.getStatus() + "）。";
            }
        }
        return "应用进程被结束，系统没有给出原因。";
    }

    @Override public void onCreate() {
        super.onCreate();
        restore(this);
        files = new BackendFiles(this);
        NotificationChannel channel = new NotificationChannel(CHANNEL, "记忆服务", NotificationManager.IMPORTANCE_LOW);
        getSystemService(NotificationManager.class).createNotificationChannel(channel);
        worker.scheduleWithFixedDelay(this::monitor, 1, 1, TimeUnit.SECONDS);
        // After the app's own process crashed, this system creates the service again without any command.
        main.postDelayed(() -> {
            if (!commanded) onStartCommand(null, 0, 0);
        }, 2000);
    }

    @Override public int onStartCommand(Intent intent, int flags, int startId) {
        // Without an intent the system is restarting the service after it ended the process. Kylin does that when
        // the app's window closes, foreground service or not, unless the global setting
        // enabled_exp_config_clear_process is 0 (README, Closing the window).
        commanded = true;
        Intent command = intent == null ? new Intent(AUTO) : intent;
        String action = command.getAction();
        try {
            startForeground(NOTIFICATION, notification("正在处理记忆服务"));
        } catch (ForegroundServiceStartNotAllowedException refused) {
            record(this, new Status(Phase.FAILED, status.message, status.detail + "系统没有允许服务在后台恢复。"));
            finish(startId);
            return START_NOT_STICKY;
        }
        if (intent == null && stoppedByUser) {
            finish(startId);
            return START_NOT_STICKY;
        }
        if (intent == null) Log.i(TAG, "Restarted by the system. " + status.detail);
        if (STOP.equals(action)) setStoppedByUser(this, true);
        else if (START.equals(action) || RESTART.equals(action) || AUTO.equals(action)) setStoppedByUser(this, false);
        worker.execute(() -> runCommand(command, startId));
        boolean wanted = JOBS.contains(action) ? status.phase == Phase.RUNNING || status.phase == Phase.STARTING : !stoppedByUser;
        return wanted ? START_STICKY : START_NOT_STICKY;
    }

    private void runCommand(Intent command, int startId) {
        requestId = startId;
        String action = command.getAction();
        if (JOBS.contains(action)) {
            runJob(command);
            if (memory == null && retry == null) finish(startId);
            return;
        }
        boolean retrying = retry != null;
        if (retrying) retry.cancel(false);
        retry = null;
        try {
            if (STOP.equals(action) || RESTART.equals(action)) {
                publish(Phase.STOPPING, "正在停止记忆服务", "");
                stopChildren();
                if (STOP.equals(action)) {
                    publish(Phase.STOPPED, "记忆服务已停止", "");
                    finish(startId);
                    return;
                }
            }
            if (!retrying) attempt = 0;
            startUnlessRunning();
        } catch (Exception error) {
            if (AUTO.equals(action)) retryLater(error);
            else failed("记忆服务启动或运行失败", error);
        }
    }

    private void startUnlessRunning() throws Exception {
        if (memory != null && memory.process.isAlive() && database.server.process.isAlive()) {
            publish(Phase.RUNNING, "记忆服务正在运行", ADDRESS);
            return;
        }
        stopChildren();
        startBackend();
    }

    /** An automatic start failed. Right after a boot that is usually the network, so try again for some minutes. */
    private void retryLater(Exception error) {
        if (error instanceof SetupException || attempt == RETRY_SECONDS.length) {
            failed("记忆服务自动启动失败", error);
            return;
        }
        stopChildren();
        int seconds = RETRY_SECONDS[attempt++];
        String reason = reason(error);
        Log.i(TAG, "Automatic start failed, attempt=" + attempt + " again_in_s=" + seconds + ": " + reason);
        publish(Phase.STARTING, "自动启动还没有成功，" + seconds + " 秒后重试", reason);
        retry = worker.schedule(() -> {
            retry = null;
            try {
                startUnlessRunning();
            } catch (Exception again) {
                retryLater(again);
            }
        }, seconds, TimeUnit.SECONDS);
    }

    private void startBackend() throws Exception {
        long started = SystemClock.elapsedRealtime();
        publish(Phase.STARTING, "正在启动记忆服务", "");
        requireFreePort(PORT);
        files.prepareRuntime();
        if (!files.store.exists() && files.unsettled()) files.settle();
        if (!hasSettings()) throw new SetupException("请先在菜单中配置模型 Key。");
        if (!envFile().isFile()) {
            Files.createDirectories(files.store.toPath());
            Files.move(initialEnv().toPath(), envFile().toPath(), StandardCopyOption.ATOMIC_MOVE);
        }
        database = startDatabase(files.store);
        settingsRestarts = 0;
        startMemory();
        long elapsed = SystemClock.elapsedRealtime() - started;
        publish(Phase.RUNNING, "记忆服务正在运行", ADDRESS);
        Log.i(TAG, "Backend ready elapsed_ms=" + elapsed + " uptime_ms=" + SystemClock.elapsedRealtime() + " uid="
                + android.os.Process.myUid() + " agent=" + memory.process + " db=" + database.server.process
                + " db_port=" + database.port);
    }

    // ---------------------------------------------------------------- backup and restore

    private static final String EXPORT_TITLE = "导出备份", RESTORE_TITLE = "从备份恢复", UNDO_TITLE = "撤销上次恢复";

    private void runJob(Intent command) {
        String action = command.getAction();
        Job asked = job;
        String title = EXPORT.equals(action) ? EXPORT_TITLE : UNDO.equals(action) ? UNDO_TITLE : RESTORE_TITLE;
        if ((RESTORE.equals(action) || CANCEL.equals(action)) && (asked == null || asked.state != Job.State.ASK)) return;
        try {
            // Left behind when the process ends halfway, for restore() to report.
            if (!INSPECT.equals(action) && !CANCEL.equals(action)) saved(this).edit().putString("job", title).commit();
            switch (action) {
                case EXPORT: finished(title, export(command.getData())); break;
                case INSPECT: job = inspect(command.getData()); break;
                case RESTORE: finished(title, restoreFrom(asked.manifest)); break;
                case UNDO: finished(title, undo()); break;
                default: job = null;
            }
        } catch (Exception error) {
            Log.i(TAG, "Job failed: " + action + ": " + reason(error));
            job = new Job(Job.State.FAILED, title + "没有成功", reason(error), null);
        } finally {
            saved(this).edit().remove("job").commit();
            if (job == null || job.state != Job.State.ASK) {
                try {
                    BackendFiles.deleteTree(files.staging);
                } catch (IOException left) {
                    Log.i(TAG, "Staging folder not removed: " + left.getMessage());
                }
            }
        }
    }

    private static void working(String title, String message) { job = new Job(Job.State.WORKING, title, message, null); }

    private static void finished(String title, String message) {
        Log.i(TAG, "Job done: " + title);
        job = new Job(Job.State.DONE, title + "完成", message, null);
    }

    /** Export the database, prove that the export can be restored by restoring it aside, then write the file. */
    private String export(Uri target) throws Exception {
        try {
            working(EXPORT_TITLE, "正在导出记忆…");
            files.prepareRuntime();
            if (!new File(files.store, "db").isDirectory()) throw new IOException("还没有记忆库，没有可以导出的内容。");
            File dump = newStaging();
            Database source = database != null ? database : startDatabase(files.store);
            JSONObject before, after;
            try {
                before = counts(source);
                tool("导出数据库", source, "export", "--users=false", "--accesses=false", dump);
                after = counts(source);
            } finally {
                if (source != database) source.server.stop();
            }
            working(EXPORT_TITLE, "正在核对导出的内容…");
            Backup.requireSpace(dump, dump.length());
            JSONObject counts = build(dump);
            // While agents keep writing, the numbers of the source are no measure.
            if (same(before, after) && !same(before, counts)) throw new IOException("导出的条数和记忆库不一致。");
            JSONObject manifest = Backup.manifest(OffsetDateTime.now().truncatedTo(ChronoUnit.SECONDS).toString(),
                    getPackageManager().getPackageInfo(getPackageName(), 0).versionName, counts, dump);
            working(EXPORT_TITLE, "正在写入文件…");
            MessageDigest written = Backup.digest();
            try (OutputStream output = new DigestOutputStream(getContentResolver().openOutputStream(target, "wt"), written)) {
                Backup.write(output, manifest, dump);
            }
            try (InputStream input = getContentResolver().openInputStream(target)) {
                if (!Backup.hex(written.digest()).equals(Backup.sha256(input))) throw new IOException("写入的文件读回来不一致。");
            }
            return Backup.summary(manifest) + "\n\n已经试着恢复并核对过条数。文件没有加密，请妥善保存；里面没有模型 Key 和模型设置。";
        } catch (Exception error) {
            try {
                DocumentsContract.deleteDocument(getContentResolver(), target);
            } catch (Exception kept) {
                Log.i(TAG, "Unfinished export not deleted: " + kept.getClass().getSimpleName());
            }
            throw error;
        }
    }

    private Job inspect(Uri source) throws Exception {
        working(RESTORE_TITLE, "正在检查备份文件…");
        File dump = newStaging();
        JSONObject manifest;
        try (InputStream input = getContentResolver().openInputStream(source)) {
            if (input == null) throw new IOException("无法读取这个文件。");
            manifest = Backup.read(input, dump);
        }
        String now = database == null ? "" : "\n\n现在的记忆：\n" + Backup.summaryOf(counts(database));
        return new Job(Job.State.ASK, "用备份替换现有的记忆？", "备份文件：\n" + Backup.summary(manifest) + now
                + "\n\n恢复会替换这台设备上现在的全部记忆。现在的会留一份快照，可以用「撤销上次恢复」换回来，下一次恢复时快照会被替换。\n\n"
                + (hasSettings() ? "这台设备上的模型 Key 会保留。" : "备份里没有模型 Key，恢复后需要在菜单里重新填写。")
                + "\n请只恢复你自己导出的文件。", manifest);
    }

    private String restoreFrom(JSONObject manifest) throws Exception {
        working(RESTORE_TITLE, "正在导入并核对，现有的记忆暂时照常可用…");
        files.prepareRuntime();
        File dump = new File(files.staging, "memory.surql");
        if (!same(build(dump), manifest.getJSONObject("counts"))) throw new IOException("导入后的条数和备份文件里记录的不一致。");
        Files.delete(dump.toPath());
        replaceWith(files.staging, RESTORE_TITLE);
        return Backup.summary(manifest) + "\n\n"
                + (files.snapshot.exists() ? "原来的记忆留作快照，可以用「撤销上次恢复」换回来。" : "")
                + (hasSettings() ? "" : "还需要在菜单里配置模型 Key。")
                + (memory == null ? "\n点「启动服务」开始使用。" : "");
    }

    private String undo() throws Exception {
        if (!files.snapshot.isDirectory()) throw new IOException("没有可以换回的快照。");
        replaceWith(files.snapshot, UNDO_TITLE);
        return "已经换回上次恢复之前的记忆。刚才的那一份留作快照，再撤销一次可以换回来。"
                + (memory == null ? "\n点「启动服务」开始使用。" : "");
    }

    /** Put `next` in place of the store, with the settings and keys of this device. If that fails, go on with the old one. */
    private void replaceWith(File next, String title) throws Exception {
        BackendFiles.sync(next);
        working(title, "正在换上，记忆服务会短暂中断…");
        boolean running = memory != null, replaced = false;
        if (running) {
            publish(Phase.STOPPING, "正在停止记忆服务", "");
            stopChildren();
        }
        try {
            // Only now, as the web page can change the settings for as long as the service runs.
            if (envFile().isFile()) {
                File settings = new File(next, "model.env");
                BackendFiles.atomicPrivate(settings, read(envFile()));
                BackendFiles.sync(settings);
            }
            files.replaceStore(next);
            replaced = true;
            if (running) startBackend();
            files.keepReplaced();
        } catch (Exception error) {
            stopChildren();
            try {
                if (replaced) files.putBack(next);
                if (running) startBackend();
            } catch (Exception again) {
                failed("记忆服务启动或运行失败", again);
            }
            throw new IOException("没能换上，继续使用原来的记忆。\n" + reason(error));
        }
    }

    private File newStaging() throws IOException {
        BackendFiles.deleteTree(files.staging);
        Files.createDirectories(files.staging.toPath());
        return new File(files.staging, "memory.surql");
    }

    /** Build a database from a dump in the staging folder and count what is in it. */
    private JSONObject build(File dump) throws Exception {
        Database next = startDatabase(files.staging);
        try {
            tool("导入数据库", next, "import", dump);
            return counts(next);
        } finally {
            next.server.stop();
        }
    }

    private void tool(String name, Database target, Object... arguments) throws Exception {
        List<String> command = new ArrayList<>(List.of(arguments[0].toString(), "--endpoint", target.url(),
                "--namespace", "memory", "--database", "main"));
        for (int index = 1; index < arguments.length; index++) command.add(arguments[index].toString());
        Child tool = launch(name, "libsurreal_bin.so", target.password, command.toArray(new String[0]));
        try {
            if (!tool.process.waitFor(30, TimeUnit.MINUTES)) throw new IOException(name + "超时。");
            if (tool.process.exitValue() != 0) throw new IOException(tool.exitReason());
        } finally {
            tool.stop();
        }
    }

    /**
     * Rows of every table, memories by type (with every status), and sessions. The Mem0 algorithm keeps no session
     * rows: a session is what the write requests of one conversation have in common, as in the web UI's memory tree.
     */
    private static JSONObject counts(Database source) throws Exception {
        List<String> names = new ArrayList<>();
        source.sql("INFO FOR DB").getJSONObject(0).getJSONObject("tables").keys().forEachRemaining(names::add);
        Collections.sort(names);
        StringBuilder query = new StringBuilder();
        for (String name : names) {
            if (!name.matches("[a-z][a-z0-9_]*")) throw new IOException("数据库里有不认识的表。");
            query.append("SELECT count() FROM ").append(name).append(" GROUP ALL;");
        }
        JSONObject tables = new JSONObject(), memories = new JSONObject();
        if (names.isEmpty()) return new JSONObject().put("tables", tables).put("memories", memories).put("sessions", 0);
        JSONArray results = source.sql(query.toString());
        for (int index = 0; index < names.size(); index++) {
            JSONArray rows = results.getJSONArray(index);
            tables.put(names.get(index), rows.length() == 0 ? 0 : rows.getJSONObject(0).getInt("count"));
        }
        if (tables.has("memories")) {
            JSONArray types = source.sql("SELECT type, count() FROM memories GROUP BY type").getJSONArray(0);
            for (int index = 0; index < types.length(); index++) {
                memories.put(types.getJSONObject(index).getString("type"), types.getJSONObject(index).getInt("count"));
            }
        }
        JSONArray sessions = tables.has("requests") ? source.sql("SELECT count() FROM (SELECT platform, project, session "
                + "FROM requests WHERE kind = 'mem0' GROUP BY platform, project, session) GROUP ALL").getJSONArray(0) : new JSONArray();
        return new JSONObject().put("tables", tables).put("memories", memories)
                .put("sessions", sessions.length() == 0 ? 0 : sessions.getJSONObject(0).getInt("count"));
    }

    private static boolean same(JSONObject one, JSONObject other) throws Exception {
        if (one.getInt("sessions") != other.getInt("sessions")) return false;
        for (String part : new String[]{"tables", "memories"}) {
            JSONObject left = one.getJSONObject(part), right = other.getJSONObject(part);
            if (left.length() != right.length()) return false;
            for (java.util.Iterator<String> keys = left.keys(); keys.hasNext();) {
                String key = keys.next();
                if (left.getInt(key) != right.optInt(key, -1)) return false;
            }
        }
        return true;
    }

    // ---------------------------------------------------------------- the two processes

    private static final class Database {
        final Child server;
        final int port;
        final String password;
        Database(Child server, int port, String password) {
            this.server = server;
            this.port = port;
            this.password = password;
        }
        String url() { return "http://127.0.0.1:" + port; }
        JSONArray sql(String query) throws Exception { return BackendFiles.sql(port, password, query); }
    }

    private Database startDatabase(File folder) throws Exception {
        int port = requireFreePort(0);
        String password = read(BackendFiles.password(folder)).trim();
        Child server = launch("SurrealDB", "libsurreal_bin.so", password, "start", "--bind", "127.0.0.1:" + port,
                "--log", "error", "--no-banner", "surrealkv://" + new File(folder, "db"));
        try {
            ready(server, port, false);
        } catch (Exception error) {
            server.stop();
            throw error;
        }
        return new Database(server, port, password);
    }

    private void startMemory() throws Exception {
        previousSettings = new File(envFile() + ".previous").lastModified();
        rolledBack = new File(envFile() + ".rolled-back.json").lastModified();
        memory = launch("agent-memoryd", "libagent_memoryd.so", null, "serve", "--host", "127.0.0.1",
                "--port", Integer.toString(PORT), "--surreal-url", database.url(), "--surreal-password-file",
                new File(files.store, "db.password").toString(), "--surreal-namespace", "memory", "--surreal-database", "main",
                "--data-dir", new File(files.store, "state").toString(), "--ui-dir", files.ui.toString(),
                "--env-file", envFile().toString(), "--llm-concurrency", "1", "--log-level", "error");
        try {
            ready(memory, PORT, true);
        } catch (IOException error) {
            if (!restartingAfterSettings()) throw error;
            memory.stop();
            startMemory();
        }
    }

    private boolean restartingAfterSettings() {
        if (settingsRestarts >= 2) return false;
        boolean changed = new File(envFile() + ".previous").lastModified() > previousSettings
                || new File(envFile() + ".rolled-back.json").lastModified() > rolledBack;
        if (changed) settingsRestarts++;
        return changed;
    }

    private void monitor() {
        if (memory == null) return;
        try {
            if (!database.server.process.isAlive()) throw new IOException(database.server.exitReason());
            if (!memory.process.isAlive()) {
                if (!restartingAfterSettings()) throw new IOException(memory.exitReason());
                publish(Phase.STARTING, "正在应用模型设置", "");
                startMemory();
                publish(Phase.RUNNING, "记忆服务正在运行", ADDRESS);
                settingsRestarts = 0;
            }
        } catch (Exception error) {
            failed("记忆服务启动或运行失败", error);
        }
    }

    private Child launch(String name, String executable, String password, String... args) throws IOException {
        List<String> command = new ArrayList<>(Arrays.asList(new File(files.nativeDir, "libagent_launcher.so").toString(),
                Integer.toString(android.os.Process.myPid()), new File(files.nativeDir, "libkylin_ld-linux-aarch64.so.1.so").toString(),
                "--library-path", files.libraries.toString(), new File(files.nativeDir, executable).toString()));
        command.addAll(Arrays.asList(args));
        ProcessBuilder builder = new ProcessBuilder(command).directory(files.root).redirectErrorStream(true);
        Map<String, String> environment = builder.environment();
        environment.keySet().removeIf(key -> key.startsWith("MEMORY_") || key.startsWith("SURREAL_")
                || key.toLowerCase(java.util.Locale.ROOT).endsWith("_proxy"));
        environment.put("HOME", files.root.toString());
        environment.put("TMPDIR", new File(files.root, "tmp").toString());
        environment.put("SSL_CERT_DIR", "/system/etc/security/cacerts");
        if (password != null) {
            environment.put("SURREAL_USER", "root");
            environment.put("SURREAL_PASS", password);
            environment.put("SURREAL_HTTP_MAX_RPC_BODY_SIZE", "256MiB");
        }
        return new Child(name, builder.start(), secrets(password));
    }

    /** Values that must not appear in a status or a log, should a process print one. */
    private List<String> secrets(String password) throws IOException {
        List<String> secrets = new ArrayList<>();
        if (password != null) secrets.add(password);
        if (envFile().isFile()) {
            Matcher keys = Pattern.compile("(?m)^\\s*(?:export\\s+)?\\w*KEY\\s*=\\s*[\"']?([^\\s\"']{6,})").matcher(read(envFile()));
            while (keys.find()) secrets.add(keys.group(1));
        }
        return secrets;
    }

    private static void ready(Child child, int port, boolean agent) throws Exception {
        long deadline = SystemClock.elapsedRealtime() + 45000;
        while (SystemClock.elapsedRealtime() < deadline) {
            if (!child.process.isAlive()) throw new IOException(child.exitReason());
            HttpURLConnection connection = BackendFiles.connect(port, "/health", 600);
            try {
                if (connection.getResponseCode() == 200) {
                    if (!agent) return;
                    try (InputStream input = connection.getInputStream()) {
                        if (new JSONObject(new String(input.readAllBytes(), StandardCharsets.UTF_8)).optBoolean("ok")) return;
                    }
                }
            } catch (IOException waiting) {
                if (waiting.getMessage() != null && waiting.getMessage().contains("CLEARTEXT")) throw waiting;
            } finally {
                connection.disconnect();
            }
            Thread.sleep(120);
        }
        throw new IOException(child.name + " 启动超时，健康检查无响应。");
    }

    private static int requireFreePort(int port) throws IOException {
        try (ServerSocket socket = new ServerSocket()) {
            socket.setReuseAddress(true);
            socket.bind(new InetSocketAddress("127.0.0.1", port));
            return socket.getLocalPort();
        } catch (BindException occupied) {
            throw new IOException("127.0.0.1:" + port + " 已被占用。");
        }
    }

    /** The settings of this device: in the store, or entered before there was one. */
    private boolean hasSettings() { return envFile().isFile() || initialEnv().isFile(); }
    private File initialEnv() { return new File(files.root, "initial-model.env"); }
    private File envFile() { return new File(files.store, "model.env"); }
    private static String read(File file) throws IOException {
        return new String(Files.readAllBytes(file.toPath()), StandardCharsets.UTF_8);
    }

    private static String reason(Exception error) {
        String message = error instanceof IOException ? error.getMessage() : null;
        return message == null ? error.getClass().getSimpleName() : message;
    }

    private void failed(String title, Exception error) {
        stopChildren();
        publish(Phase.FAILED, title, reason(error));
        Log.i(TAG, "Backend failed: " + reason(error));
        finish(requestId);
    }

    private void stopChildren() {
        if (memory != null) memory.stop();
        if (database != null) database.server.stop();
        memory = null;
        database = null;
    }

    private void finish(int startId) {
        main.post(() -> {
            if (startId == 0) stopSelf();
            if (startId == 0 || stopSelfResult(startId)) stopForeground(STOP_FOREGROUND_REMOVE);
        });
    }

    private void publish(Phase phase, String message, String detail) {
        record(this, new Status(phase, message, detail));
        if (phase != Phase.STOPPED && phase != Phase.FAILED) {
            getSystemService(NotificationManager.class).notify(NOTIFICATION, notification(message));
        }
    }

    private Notification notification(String message) {
        int flags = PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT;
        PendingIntent open = PendingIntent.getActivity(this, 0, new Intent(this, MainActivity.class), flags);
        PendingIntent stop = PendingIntent.getService(this, 1, new Intent(this, BackendService.class).setAction(STOP), flags);
        return new Notification.Builder(this, CHANNEL).setSmallIcon(R.mipmap.ic_launcher)
                .setContentTitle("Agent 记忆").setContentText(message).setContentIntent(open)
                .setOngoing(true).addAction(new Notification.Action.Builder(null, "停止", stop).build()).build();
    }

    @Override public void onDestroy() {
        worker.execute(this::stopChildren);
        worker.shutdown();
        super.onDestroy();
    }

    @Override public IBinder onBind(Intent intent) { return null; }

    private static final class Child {
        final String name;
        final Process process;
        private volatile String reason = "";
        private final List<String> secrets;
        private final ArrayDeque<String> lastLines = new ArrayDeque<>();
        private final Thread drain;

        Child(String name, Process process, List<String> secrets) {
            this.name = name;
            this.process = process;
            this.secrets = secrets;
            drain = new Thread(this::drainOutput, name + " output");
            drain.setDaemon(true);
            drain.start();
        }

        private void drainOutput() {
            try (BufferedReader input = new BufferedReader(new InputStreamReader(process.getInputStream(), StandardCharsets.UTF_8))) {
                for (String line; (line = input.readLine()) != null;) {
                    if (line.contains("Address already in use") || line.contains("os error 98")) reason = "监听端口已被占用。";
                    else if (line.contains("model API key not configured")) reason = "模型 Key 未配置。";
                    else if (line.contains("cannot sign in") || line.contains("Authentication failed")) reason = "数据库认证失败。";
                    else if (line.contains("error while loading shared libraries")) reason = "无法装载内置运行库。";
                    else if (line.contains("Permission denied")) reason = "系统拒绝了进程所需的访问。";
                    else if (line.contains("datastore") && line.contains("lock")) reason = "数据库目录正在使用中。";
                    keep(line);
                }
            } catch (IOException closed) {
                // The process owns the other end of the pipe.
            }
        }

        private void keep(String line) {
            line = line.replaceAll("\u001B\\[[0-9;]*m", "").trim();
            for (String secret : secrets) line = line.replace(secret, "***");
            line = line.replaceAll("sk-[A-Za-z0-9_-]{6,}", "***");
            if (line.isEmpty() || line.contains("cpuid_info warning")) return;
            synchronized (lastLines) {
                if (lastLines.size() == 4) lastLines.removeFirst();
                lastLines.addLast(line.length() > 240 ? line.substring(0, 240) + "…" : line);
            }
        }

        String exitReason() throws InterruptedException {
            drain.join(300);
            int code = process.exitValue();
            String signal = code == 137 ? "，SIGKILL" : code == 139 ? "，SIGSEGV" : code == 159 ? "，SIGSYS" : "";
            String exit = name + " 已退出（状态 " + code + signal + "）。" + reason;
            synchronized (lastLines) {
                return reason.isEmpty() && code != 137 && !lastLines.isEmpty() ? exit + "\n" + String.join("\n", lastLines) : exit;
            }
        }

        void stop() {
            if (!process.isAlive()) return;
            // Not destroy(): it closes the output pipe first, and SurrealDB aborts when its last line cannot be
            // written. Android's Process.pid() is unsupported, so the pid comes from "Process[pid=N, ...]".
            Matcher pid = Pattern.compile("pid=(\\d+)").matcher(process.toString());
            if (pid.find()) android.os.Process.sendSignal(Integer.parseInt(pid.group(1)), 15);
            else process.destroy();
            try {
                if (!process.waitFor(12, TimeUnit.SECONDS)) {
                    process.destroyForcibly();
                    process.waitFor();
                }
                Log.i(TAG, name + " stopped, exit=" + process.exitValue());
            } catch (InterruptedException interrupted) {
                process.destroyForcibly();
                Thread.currentThread().interrupt();
            }
        }
    }
}
