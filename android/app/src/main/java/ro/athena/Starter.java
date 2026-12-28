package ro.athena;

import android.content.Context;
import android.os.DeadObjectException;
import android.os.RemoteException;

import java.io.BufferedReader;
import java.io.File;
import java.io.InputStreamReader;
import java.util.concurrent.atomic.AtomicBoolean;

import ro.athena.server.IAthenaServer;

// Starts the privileged process from the phone, as Shizuku and Stellar do: over the phone's own wireless debugging (after one
// pairing), or with root. Each start runs on a thread of its own and says where it is in `progress()`, which the window shows;
// the process itself tells the app it is up through ManagerLink, and that is what "started" means here.
public final class Starter {
    static {
        System.loadLibrary("athena_android");
    }

    /** Implemented in Rust (start.rs): null when paired, otherwise what to tell the person. */
    static native String pair(String filesDirectory, String host, int port, String code);

    /** Implemented in Rust: "ok:" and the output, or "error:" and the reason. */
    static native String run(String filesDirectory, String host, int port, String command);

    /** Implemented in Rust: whether this app has paired with the phone's own ADB. */
    static native boolean paired(String filesDirectory);

    /** Implemented in Rust (start.rs): this phone's wireless-debugging port found on the phone itself, or 0. */
    static native int localPort();

    /** Implemented in Rust (start.rs): the service started over wireless debugging attached, so this app is paired. */
    static native boolean markPaired(String filesDirectory);

    /** What the process writes of itself. */
    private static final String LOG = "/data/local/tmp/athena-server.log";

    private static final AtomicBoolean busy = new AtomicBoolean(false);
    private static volatile String progress;

    private Starter() {
    }

    /** What the last or current start says, one line, or null when nothing was tried. Read by the window. */
    public static String progress() {
        return progress;
    }

    private static void say(Context context, String line) {
        progress = line;
        ManagerLink.refresh(context);
        ServiceTile.refresh();
    }

    /** Whether a start is running now. */
    static boolean starting() {
        return busy.get();
    }

    /** The person stopped the process: what the last start said no longer describes anything. */
    static void stopped(Context context) {
        progress = Words.of(context, "Stopped.");
    }

    /** Restart in place even when the computer or Wireless debugging that started the service is gone. */
    static boolean restart(Context context) {
        if (!busy.compareAndSet(false, true)) return false;
        Context app = context.getApplicationContext();
        IAthenaServer previous = ManagerLink.currentServer();
        say(app, Words.of(app, "Restarting the privileged service…"));
        new Thread(() -> {
            try {
                progress = restartServer(app, previous);
            } catch (RemoteException | RuntimeException e) {
                progress = Words.of(app, "Restart failed. Check the service status and try again.");
            } finally {
                finished(app);
            }
        }, "athena-restart").start();
        return true;
    }

    private static void finished(Context app) {
        busy.set(false);
        ManagerLink.refresh(app);
        ServiceTile.refresh();
    }

    private static String restartServer(Context app, IAthenaServer previous) throws RemoteException {
        if (previous == null) return Words.of(app, "The service is no longer running. Start it again.");
        String state = previous.describe();
        if (!state.contains("\nrestart 1\n")) {
            return Words.of(app, "This older service needs one manual update. Tap Stop, then start it again to enable Restart.");
        }
        try {
            previous.restart();
        } catch (DeadObjectException expected) {
            // exec closes the old Binder before it can reply. Only the next connection confirms success.
        }
        if (!ManagerLink.awaitConnectedAfter(previous.asBinder(), 15_000)) {
            return Words.of(app, "Restart not confirmed. The new service did not connect within 15 seconds.");
        }
        String current = ManagerLink.state();
        String uid = state.substring(0, state.indexOf('\n') + 1);
        if (current == null || !current.startsWith(uid)) {
            return Words.of(app, "Restart not confirmed. Check the running service.");
        }
        return Words.of(app, "Service restarted. Apps can reconnect now.");
    }

    /**
     * The command that starts the process, with this app's own package file on the class path. An earlier Athena process is
     * ended first and waited for. The command returns only once the new process is there: adbd hangs up on the command's process
     * group when the stream closes, and a background job that has not yet left that group (setsid takes a moment) would go too.
     */
    static String command(Context context) {
        String apk = context.getApplicationInfo().sourceDir;
        String wait = "for i in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20; do ";
        return "old=$(pidof athena_server); [ -n \"$old\" ] && kill $old; "
                + wait + "pidof athena_server >/dev/null || break; sleep 0.1; done; "
                + "CLASSPATH='" + apk + "' setsid nohup app_process /system/bin --nice-name=athena_server ro.athena.server.Server "
                + "> " + LOG + " 2>&1 < /dev/null & "
                + wait + "pidof athena_server >/dev/null && break; sleep 0.25; done; "
                + "pidof athena_server >/dev/null && echo started || echo not-started";
    }

    /** Whether `su` is on this phone. Its presence is not permission: the root manager still asks. */
    static boolean rootAvailable() {
        for (String dir : new String[] {"/system/bin", "/system/xbin", "/sbin", "/su/bin", "/debug_ramdisk", "/data/adb/ksu/bin",
                "/data/adb/ap/bin"}) {
            if (new File(dir, "su").exists()) {
                return true;
            }
        }
        return false;
    }

    /** Starts over wireless debugging, on a thread; false when a start is already running. */
    static boolean startWireless(Context context) {
        return startWireless(context, null);
    }

    /** As {@link #startWireless(Context)}; `done` runs on that thread once the start has ended, whatever its outcome. */
    static boolean startWireless(Context context, Runnable done) {
        if (!busy.compareAndSet(false, true)) {
            return false;
        }
        Context app = context.getApplicationContext();
        new Thread(() -> {
            try {
                String files = app.getFilesDir().getAbsolutePath();
                // The mark of a pairing can be lost while the phone still trusts this app's key: the start is tried anyway, and a
                // service that attaches marks it again. Only a key the phone's ADB refuses asks for pairing, in the error it gives.
                say(app, Words.of(app, "Looking for the wireless-debugging port…"));
                // Asked of the phone itself first: some systems never announce the port on the network.
                int local = localPort();
                AdbDiscovery.Found port = local > 0 ? new AdbDiscovery.Found("127.0.0.1", local)
                        : AdbDiscovery.find(app, AdbDiscovery.CONNECT, 10_000);
                if (port == null) {
                    say(app, Words.of(app, "No wireless debugging service found. Connect to Wi-Fi, enable Wireless debugging in Developer options and try again."));
                    return;
                }
                say(app, Words.of(app, "Connecting to this phone's ADB on port {port}…", "port", String.valueOf(port.port)));
                String answer = run(files, port.host, port.port, command(app));
                if (answer == null || answer.startsWith("error:")) {
                    say(app, answer == null ? Words.of(app, "The start failed.") : answer.substring("error:".length()));
                    return;
                }
                if (answer.contains("not-started")) {
                    say(app, Words.of(app, "The phone ran the start command but the process did not stay. Its log is {file}.", "file", LOG));
                    return;
                }
                if (waitForServer(app, false)) markPaired(files);
            } finally {
                finished(app);
                if (done != null) {
                    done.run();
                }
            }
        }, "athena-start").start();
        return true;
    }

    /** Starts with root, on a thread; false when a start is already running. */
    static boolean startRoot(Context context) {
        if (!busy.compareAndSet(false, true)) {
            return false;
        }
        Context app = context.getApplicationContext();
        new Thread(() -> {
            try {
                say(app, Words.of(app, "Asking for root…"));
                Process su = new ProcessBuilder("su", "-c", command(app)).redirectErrorStream(true).start();
                StringBuilder output = new StringBuilder();
                try (BufferedReader reader = new BufferedReader(new InputStreamReader(su.getInputStream()))) {
                    String line;
                    while ((line = reader.readLine()) != null) {
                        output.append(line).append('\n');
                    }
                }
                int exit = su.waitFor();
                if (exit != 0) {
                    say(app, Words.of(app, "Root was refused or is not available (exit {code}).", "code", String.valueOf(exit))
                            + " " + output.toString().trim());
                    return;
                }
                waitForServer(app, true);
            } catch (Exception e) {
                say(app, Words.of(app, "Root is not available on this phone: {reason}", "reason", String.valueOf(e.getMessage())));
            } finally {
                finished(app);
            }
        }, "athena-start").start();
        return true;
    }

    /** The process reaches this app through ServerProvider within a few seconds of starting; waiting longer helps nothing. */
    private static boolean waitForServer(Context app, boolean root) {
        say(app, Words.of(app, "Started; waiting for it to reach Athena…"));
        if (ManagerLink.awaitConnected(15_000)) {
            say(app, root ? Words.of(app, "Running as root") : Words.of(app, "Running as shell"));
            return true;
        }
        say(app, Words.of(app, "The process was started but did not reach Athena. Its log is {file}.", "file", LOG));
        return false;
    }
}
