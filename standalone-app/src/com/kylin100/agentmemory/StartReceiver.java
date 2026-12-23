package com.kylin100.agentmemory;

import android.app.ForegroundServiceStartNotAllowedException;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.util.Log;

/** Starts the backend after the device has booted, and after an update that stopped it. No window opens. */
public final class StartReceiver extends BroadcastReceiver {
    @Override public void onReceive(Context context, Intent intent) {
        BackendService.restore(context);
        boolean boot = Intent.ACTION_BOOT_COMPLETED.equals(intent.getAction());
        boolean start = boot ? BackendService.autostart(context)
                : Intent.ACTION_MY_PACKAGE_REPLACED.equals(intent.getAction()) && BackendService.wasRunning();
        Log.i("AgentMemory", intent.getAction() + " start=" + start + " uptime_ms=" + android.os.SystemClock.elapsedRealtime());
        if (!start) return;
        try {
            context.startForegroundService(new Intent(context, BackendService.class).setAction(BackendService.AUTO));
        } catch (ForegroundServiceStartNotAllowedException refused) {
            BackendService.refused(context);
        }
    }
}
