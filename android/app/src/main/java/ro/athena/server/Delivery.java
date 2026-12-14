package ro.athena.server;

import android.app.ActivityManager;
import android.app.IProcessObserver;
import android.content.pm.PackageInfo;
import android.os.Bundle;

import java.util.HashSet;
import java.util.Set;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

// How a client gets the service, the way the Shizuku and Stellar APIs define it: the client declares a provider of its own
// (`<package>.shizuku`, `<package>.stellar`), and this process, which the system lets call it, hands over the Binder with a
// "sendBinder" call. It is done when a client's process starts, found out from the activity manager's process observer (an event,
// not a poll), and once for the processes already running when this one starts.
//
// Only a process that is running is called: the call would otherwise start the client's process. A client that declares nothing is
// never called. Each process is looked at once, the first time it is seen.
final class Delivery {
    private static final String TAG = "AthenaServer";
    private static final int FIRST_APPLICATION_UID = 10000;
    private static final int PER_USER_RANGE = 100000;

    private final ShizukuService shizuku;
    private final StellarService stellar;
    private final Runnable signOfUse;
    private final Set<Integer> seen = new HashSet<>();
    private final ExecutorService worker = Executors.newSingleThreadExecutor(runnable -> {
        Thread thread = new Thread(runnable, "athena-delivery");
        thread.setDaemon(true);
        return thread;
    });

    /** Optional adapters. A platform without a process observer still serves the native API. */
    static String startCompatibility(Core core, Runnable exit) throws Hidden.Unavailable {
        new Delivery(new ShizukuService(core, exit), new StellarService(core, exit, "0.1.0", 1),
                core::expireIfDue).start();
        return "shizuku-api " + ShizukuService.VERSION + "." + ShizukuService.PATCH_VERSION + "\n"
                + "stellar-api " + StellarService.VERSION + "\n";
    }

    Delivery(ShizukuService shizuku, StellarService stellar, Runnable signOfUse) {
        this.shizuku = shizuku;
        this.stellar = stellar;
        this.signOfUse = signOfUse;
    }

    /** Starts watching, and looks at what already runs. */
    void start() throws Hidden.Unavailable {
        Hidden.call(Hidden.activityManager(), "registerProcessObserver", new IProcessObserver.Stub() {
            @Override
            public void onForegroundActivitiesChanged(int pid, int uid, boolean foregroundActivities) {
                signOfUse.run();
                examine(pid, uid);
            }

            @Override
            public void onForegroundServicesChanged(int pid, int uid, int serviceTypes) {
                signOfUse.run();
                examine(pid, uid);
            }

            @Override
            public void onProcessDied(int pid, int uid) {
                synchronized (seen) {
                    seen.remove(pid);
                }
            }
        });
        worker.execute(() -> {
            try {
                java.util.List<ActivityManager.RunningAppProcessInfo> running = Hidden.runningProcesses();
                for (ActivityManager.RunningAppProcessInfo process : running) {
                    examine(process.pid, process.uid);
                }
            } catch (Hidden.Unavailable | RuntimeException e) {
                Say.warn("could not list the running processes: " + e);
            }
        });
    }

    private void examine(int pid, int uid) {
        if (uid < FIRST_APPLICATION_UID) {
            return;
        }
        synchronized (seen) {
            if (!seen.add(pid)) {
                return;
            }
        }
        worker.execute(() -> send(uid));
    }

    private void send(int uid) {
        int user = uid / PER_USER_RANGE;
        try {
            for (String name : Hidden.packagesForUid(uid)) {
                PackageInfo info = Hidden.packageInfo(name, user);
                if (info == null) {
                    continue;
                }
                if (ClientApis.shizuku(info)) {
                    offer(name + ShizukuService.PROVIDER_SUFFIX, user, ShizukuService.EXTRA_BINDER,
                            new moe.shizuku.api.BinderContainer(shizuku));
                }
                if (ClientApis.stellar(info)) {
                    offer(name + StellarService.PROVIDER_SUFFIX, user, StellarService.EXTRA_BINDER,
                            new com.stellar.api.BinderContainer(stellar));
                }
            }
        } catch (Hidden.Unavailable | RuntimeException e) {
            Say.warn("could not look at uid " + uid + ": " + e);
        }
    }

    private void offer(String authority, int user, String key, android.os.Parcelable container) {
        Bundle extras = new Bundle();
        extras.putParcelable(key, container);
        try {
            Hidden.callProvider(authority, user, "sendBinder", extras);
        } catch (Hidden.Unavailable | RuntimeException e) {
            Say.warn("could not hand the service to " + authority + ": " + e);
        }
    }

}
