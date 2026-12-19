package ro.athena;

import android.content.Context;
import android.os.IBinder;
import android.os.RemoteException;

import ro.athena.server.IAthenaManager;
import ro.athena.server.IAthenaServer;

// The link between this app, which owns the permissions, and the privileged process, which does what clients of the Shizuku and
// Stellar APIs ask. The process finds this app (see ServerProvider) and hands over its Binder; this app hands back the one
// thing the process needs from it: whether the app with a given uid may use the service now. The answer comes from Rust, from
// the same permissions the person edits in the Access page.
//
// Nothing here polls. A change of the permissions is waited for in Rust, by a thread that sleeps until one is made, and is
// passed on to the process at once.
public final class ManagerLink {
    static {
        System.loadLibrary("athena_android");
    }

    /** Rust app_answer: -2 user denied, -1 no grant, 0 pending, otherwise allowed until (epoch ms). */
    private static native long decide(int user, String packageName, String certificate, String filesDirectory);

    private static native long peek(int user, String packageName, String certificate, String filesDirectory);

    /** Blocks until the permissions have changed since the generation `seen`; the generation now. */
    private static native long waitChange(String filesDirectory, long seen);

    /** Tells every open screen that something outside the permissions changed (the process came or went). */
    private static native void touch(String filesDirectory);

    private static final Object LOCK = new Object();
    private static Context context;
    private static IAthenaServer server;

    /** Keeps what a client did or met (see `IAthenaManager.report`) among the events the Activity and Diagnostics pages show. */
    private static native void record(String who, String filesDirectory, String what, String detail);
    private static String description;
    private static Thread watcher;

    private static final IAthenaManager.Stub MANAGER = new IAthenaManager.Stub() {
        @Override
        public long decide(int uid) {
            return answer(uid, true, null);
        }

        @Override
        public long decideVia(int uid, String api) {
            return answer(uid, true, api);
        }

        @Override
        public long peek(int uid) {
            return answer(uid, false, null);
        }

        @Override
        public void clientsChanged() {
            Context app;
            synchronized (LOCK) {
                app = context;
            }
            if (app != null) {
                touch(app.getFilesDir().getAbsolutePath());
            }
        }

        @Override
        public void report(int uid, String what, String detail) {
            Context app;
            synchronized (LOCK) {
                app = context;
            }
            if (app == null) {
                return;
            }
            Callers.Caller caller = Callers.of(app, uid);
            String who = caller != null
                    ? caller.user + ":" + caller.packageName + ":" + caller.certificate
                    : "uid " + uid;
            try {
                record(who, app.getFilesDir().getAbsolutePath(), what, detail == null ? "" : detail);
            } catch (RuntimeException e) {
                // An event that cannot be kept is lost; the client is not affected.
            }
        }
    };

    private ManagerLink() {
    }

    private static long answer(int uid, boolean ask, String api) {
        Context app;
        synchronized (LOCK) {
            app = context;
        }
        if (app == null) {
            return Long.MIN_VALUE;
        }
        Callers.Caller caller = Callers.of(app, uid);
        if (caller == null) {
            return -1;
        }
        String files = app.getFilesDir().getAbsolutePath();
        try {
            if (!ask) {
                return peek(caller.user, caller.packageName, caller.certificate, files);
            }
            long answer = decide(caller.user, caller.packageName, caller.certificate, files);
            if (answer == 0) {
                // The app asked for the permission and a person must answer: the question is put in front of them now.
                PermissionPanel.request(app, caller.via(api), true);
            }
            return answer;
        } catch (RuntimeException e) {
            return Long.MIN_VALUE;
        }
    }

    /** Blocks until the permissions have changed since the generation `seen`; the generation now. For the request panel. */
    static long waitFor(Context app, long seen) {
        return waitChange(app.getFilesDir().getAbsolutePath(), seen);
    }

    /** The process has found this app and gave its Binder. Null when it is taken; otherwise what went wrong. */
    static String connect(Context app, IBinder binder) {
        IAthenaServer remote = IAthenaServer.Stub.asInterface(binder);
        String files = app.getApplicationContext().getFilesDir().getAbsolutePath();
        try {
            // The answers are given from here on, so the context they need is in place before the process may ask.
            synchronized (LOCK) {
                context = app.getApplicationContext();
            }
            binder.linkToDeath(() -> lost(binder, files), 0);
            remote.attachManager(MANAGER);
            String text = remote.describe();
            synchronized (LOCK) {
                if (!binder.isBinderAlive()) return "The server disconnected during startup";
                server = remote;
                LOCK.notifyAll();
                description = text;
                if (watcher == null) {
                    watcher = new Thread(() -> watch(files), "athena-grants");
                    watcher.setDaemon(true);
                    watcher.start();
                }
            }
        } catch (RemoteException | RuntimeException e) {
            return e.toString();
        }
        BootReceiver.serviceReady();
        touch(files);
        ServiceTile.refresh();
        if (app.getApplicationContext() instanceof WirelessPolicy policy) policy.serverChanged();
        // Another Shizuku or Stellar service beside this one is told to the person now, when it matters.
        RivalNotice.check(app);
        return null;
    }

    private static void lost(IBinder binder, String files) {
        synchronized (LOCK) {
            if (server == null || server.asBinder() != binder) {
                return;
            }
            server = null;
            description = null;
        }
        touch(files);
        ServiceTile.refresh();
        if (context instanceof WirelessPolicy policy) policy.serverChanged();
    }

    /** Passes every change of the permissions on to the process. Runs for the life of the app's process, asleep between changes. */
    private static void watch(String files) {
        long seen = 0;
        while (true) {
            seen = waitChange(files, seen);
            IAthenaServer remote;
            synchronized (LOCK) {
                remote = server;
            }
            if (remote != null) {
                try {
                    remote.grantsChanged();
                } catch (RemoteException | RuntimeException e) {
                    // The process is gone or going; its death is reported on its own.
                }
            }
        }
    }

    /** Waits up to `timeoutMs` for a process to be connected; whether one is. Woken by `connect`, not by polling. */
    static boolean awaitConnected(long timeoutMs) {
        return awaitConnectedAfter(null, timeoutMs);
    }

    /** A re-offer of the same Binder is not a restart, even if it came after a disconnect. */
    static boolean awaitConnectedAfter(IBinder previous, long timeoutMs) {
        long end = android.os.SystemClock.elapsedRealtime() + timeoutMs;
        synchronized (LOCK) {
            while (server == null || server.asBinder() == previous || !server.asBinder().isBinderAlive()) {
                long left = end - android.os.SystemClock.elapsedRealtime();
                if (left <= 0) {
                    return false;
                }
                try {
                    LOCK.wait(left);
                } catch (InterruptedException e) {
                    Thread.currentThread().interrupt();
                    return false;
                }
            }
            return true;
        }
    }

    /** The privileged process's Binder, waiting up to `timeoutMs` for it to be connected; null when it is not. */
    static IBinder serverBinder(long timeoutMs) {
        if (!awaitConnected(timeoutMs)) {
            return null;
        }
        synchronized (LOCK) {
            return server == null ? null : server.asBinder();
        }
    }

    /** Athena's own API of the privileged process, for an app that asks (see ApiProvider); null when no process is connected. */
    static IBinder apiService(long timeoutMs) {
        if (!awaitConnected(timeoutMs)) {
            return null;
        }
        IAthenaServer remote;
        synchronized (LOCK) {
            remote = server;
        }
        if (remote == null) {
            return null;
        }
        try {
            return remote.service();
        } catch (RemoteException | RuntimeException e) {
            return null;
        }
    }

    /** Run `command` for the app with `uid`, as its own (see IAthenaServer.execFor). Throws with the reason when it cannot. */
    static ro.athena.api.IAthenaProcess execFor(int uid, String[] command) throws RemoteException {
        if (!awaitConnected(5_000)) {
            throw new IllegalStateException("Athena's privileged service is not running: start it in Athena");
        }
        IAthenaServer remote;
        synchronized (LOCK) {
            remote = server;
        }
        if (remote == null) {
            throw new IllegalStateException("Athena's privileged service is not running: start it in Athena");
        }
        return ro.athena.api.IAthenaProcess.Stub.asInterface(remote.execFor(uid, command));
    }

    /** Other Shizuku/Stellar services running now, "name pid" per line; null when no process of Athena is connected. */
    public static String rivals() {
        IAthenaServer remote;
        synchronized (LOCK) {
            remote = server;
        }
        if (remote == null) {
            return null;
        }
        try {
            return remote.rivals();
        } catch (RemoteException | RuntimeException e) {
            return null;
        }
    }

    /** Asks the process to end the rival `pid`; whether it was told to end. */
    public static boolean stopRival(int pid) {
        IAthenaServer remote;
        synchronized (LOCK) {
            remote = server;
        }
        if (remote == null) {
            return false;
        }
        try {
            return remote.stopRival(pid);
        } catch (RemoteException | RuntimeException e) {
            return false;
        }
    }

    /** How long a look at other apps' services stays current for the window. */
    private static final long RIVALS_FRESH_MS = 5_000;
    /** The last look, "pid package name" per line, or null before the first or without Athena's process. */
    private static volatile String rivalsSeen;
    /** When the last look ended (elapsed realtime); 0 asks for a new one. */
    private static volatile long rivalsSeenAt;
    private static final java.util.concurrent.atomic.AtomicBoolean rivalsLooking =
            new java.util.concurrent.atomic.AtomicBoolean(false);
    /** A look was asked for while one ran: what that one finds may be older than the question, so it looks once more. */
    private static volatile boolean rivalsAskedAgain;

    /**
     * Other apps' services as last seen, "pid package name" per line, at once: the window draws often, and asking the process
     * means a walk of every running process. An older look starts a new one on a thread, and the window is drawn again when it
     * finds something else.
     */
    static String rivalsSeen(Context context) {
        if (android.os.SystemClock.elapsedRealtime() - rivalsSeenAt >= RIVALS_FRESH_MS) {
            lookForRivals(context);
        }
        return rivalsSeen;
    }

    /** What was seen is old now (services were stopped): a new look starts, and the window is drawn again. */
    static void forgetRivals(Context context) {
        rivalsSeenAt = 0;
        lookForRivals(context);
        refresh(context);
    }

    /** A new look now (another service was stopped or started), on a thread; one at a time, and once more when asked during one. */
    static void lookForRivals(Context context) {
        if (!rivalsLooking.compareAndSet(false, true)) {
            rivalsAskedAgain = true;
            return;
        }
        Context app = context.getApplicationContext();
        new Thread(() -> {
            try {
                do {
                    rivalsAskedAgain = false;
                    String named = named(app, rivals());
                    boolean changed = !java.util.Objects.equals(named, rivalsSeen);
                    rivalsSeen = named;
                    rivalsSeenAt = android.os.SystemClock.elapsedRealtime();
                    if (changed) {
                        refresh(app);
                    }
                } while (rivalsAskedAgain);
            } finally {
                rivalsLooking.set(false);
            }
            // Asked between the last look and the line above: nobody else will start that look.
            if (rivalsAskedAgain) {
                lookForRivals(app);
            }
        }, "athena-rivals-look").start();
    }

    /** The process's "pid package" lines with the name the launcher shows for each package; null stays null. */
    private static String named(Context app, String raw) {
        if (raw == null) {
            return null;
        }
        StringBuilder lines = new StringBuilder();
        for (String line : raw.trim().split("\n")) {
            String[] parts = line.trim().split(" ");
            if (parts.length == 2) {
                lines.append(parts[0]).append(' ').append(parts[1]).append(' ')
                        .append(RivalNotice.label(app, parts[1])).append('\n');
            }
        }
        return lines.toString();
    }

    /** Tells an open window to read again (a start moved on). */
    static void refresh(Context app) {
        touch(app.getApplicationContext().getFilesDir().getAbsolutePath());
    }

    /** What the process is, in lines (uid, SELinux context, API versions), or null when none is connected. Read by the interface. */
    public static String state() {
        synchronized (LOCK) {
            return description;
        }
    }

    static IAthenaServer currentServer() {
        synchronized (LOCK) {
            return server;
        }
    }

    /** Clients attached to the process now, "uid pid package flavor" per line, or null when none is connected. */
    public static String clients() {
        IAthenaServer remote = currentServer();
        if (remote == null) {
            return null;
        }
        try {
            return remote.clients();
        } catch (RemoteException | RuntimeException e) {
            return null;
        }
    }

    /** Asks the process to end; the person turned it off. */
    public static void stopServer() {
        IAthenaServer remote = currentServer();
        if (remote != null) {
            try {
                remote.exit();
            } catch (RemoteException | RuntimeException e) {
                // Ending is what was asked; a process that is already gone has done it.
            }
        }
    }
}
