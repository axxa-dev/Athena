package ro.athena;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.pm.ApplicationInfo;

// The system says the phone has started, or that this app was updated. The host is on whenever Athena runs: after an update
// (which ended the process and the host with it) it comes back as it was, and after a start when the person chose that; Rust
// switches it on and this receiver gives it the service that holds the process. Nothing of the intent is read but its action.
public class BootReceiver extends BroadcastReceiver {
    /** What a developer sends from a shell to try the boot path without restarting the phone. Heard only by a debuggable build. */
    public static final String TEST_BOOT = "ro.athena.TEST_BOOT";

    static {
        System.loadLibrary("athena_android");
    }

    /** Implemented in Rust: whether the host was started. */
    private static native boolean boot(String filesDirectory);

    /** Implemented in Rust (java.rs): whether the person chose to have the privileged service start with the phone. */
    private static native boolean serviceOnBoot(String filesDirectory);

    // Only the boot receiver arms this request. A manual stop or successful
    // attachment must not turn into a service watchdog.
    private static final BootRetry retry = new BootRetry();

    static void serviceReady() { retry.cancel(); }

    /** Whether a start of the privileged service with the phone still waits for the local listener. */
    static boolean waiting() { return retry.pending(); }

    static void listenerReady(Context context) {
        if (!retry.pending() || Starter.starting()) return;
        String files = context.getFilesDir().getAbsolutePath();
        if (!serviceOnBoot(files) || ManagerLink.currentServer() != null || !Starter.paired(files)) {
            retry.cancel();
            return;
        }
        if (!retry.begin()) return;
        Context app = context.getApplicationContext();
        Runnable done = () -> {
            if (retry.finished()) scheduleRetry(app);
        };
        if (!Starter.startWireless(app, done)) done.run();
    }

    private static void scheduleRetry(Context app) {
        new android.os.Handler(android.os.Looper.getMainLooper()).postDelayed(() -> {
            if (HostService.currentAddress() != null) listenerReady(app);
        }, 5000);
    }

    @Override
    public void onReceive(Context context, Intent intent) {
        boolean test = TEST_BOOT.equals(intent.getAction())
                && (context.getApplicationInfo().flags & ApplicationInfo.FLAG_DEBUGGABLE) != 0;
        // An update of the app ends its process, and with it a running host: it comes back as after a start, when the
        // person chose that. The privileged service is a process of its own that an update leaves running.
        boolean replaced = Intent.ACTION_MY_PACKAGE_REPLACED.equals(intent.getAction());
        if (!Intent.ACTION_BOOT_COMPLETED.equals(intent.getAction()) && !test && !replaced) {
            return;
        }
        String files = context.getFilesDir().getAbsolutePath();
        boolean hold = replaced ? HostService.resume(files) : boot(files);
        if (!replaced && serviceOnBoot(files) && ManagerLink.currentServer() == null) {
            if (hold && Starter.paired(files)) retry.arm();
            // Use an already enabled wireless debugging service. Never change device settings on boot.
            // When Android has the switch off, wait for the local listener
            // rather than issuing a doomed start and a misleading failure.
            if (!retry.pending() || !(context.getApplicationContext() instanceof WirelessPolicy policy)
                    || !policy.debuggingOff()) {
                PendingResult pending = goAsync();
                Context app = context.getApplicationContext();
                Runnable done = () -> {
                    pending.finish();
                    if (retry.pending()) scheduleRetry(app);
                };
                if (!Starter.startWireless(app, done)) done.run();
            }
        }
        if (hold) {
            HostService.hold(context);
        }
    }
}
