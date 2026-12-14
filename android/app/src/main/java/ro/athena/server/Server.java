package ro.athena.server;

import android.content.pm.PackageInfo;
import android.os.Binder;
import android.os.Bundle;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.os.RemoteException;
import android.system.ErrnoException;
import android.system.Os;

import java.io.File;
import java.util.HashMap;
import java.util.Map;
import java.util.concurrent.atomic.AtomicLong;

// The privileged process. It is started by `app_process` as the shell (over ADB) or as root, with this app's APK on its class
// path; it has no Context and no window. It serves Athena's own API (`ro.athena.api`, see AthenaService), the APIs that apps
// already speak (Shizuku's and Stellar's), and one small interface to the Athena app, which owns the permissions and is the only one
// that may end it.
//
//     app_process -Djava.class.path=<base.apk> /system/bin --nice-name=athena_server ro.athena.server.Server
public final class Server {
    private static final String TAG = "AthenaServer";
    private static final String ATHENA_PACKAGE = "ro.athena";
    /** The Athena app is looked for again no sooner than this after the last time. */
    private static final long REACH_INTERVAL_MS = 5000;

    private final Core core;
    private String compatibility = "";
    private final AtomicLong lastReach = new AtomicLong(0);
    private final IAthenaServer.Stub athena;

    private Server() throws Hidden.Unavailable {
        int managerUid = Hidden.packageUid(ATHENA_PACKAGE, 0);
        if (managerUid < 0) {
            throw new IllegalStateException(ATHENA_PACKAGE + " is not installed for the owner of this phone");
        }
        Runnable exit = () -> new Handler(Looper.getMainLooper()).postDelayed(() -> System.exit(0), 200);
        core = new Core(managerUid, this::reachManager);
        AthenaService own = new AthenaService(core);
        athena = new IAthenaServer.Stub() {
            @Override
            public String describe() {
                core.requireManager("describe");
                return core.describe() + compatibility + "restart 1\n";
            }

            @Override
            public void attachManager(IAthenaManager manager) {
                core.attachManager(manager);
            }

            @Override
            public void grantsChanged() {
                core.requireManager("grantsChanged");
                core.grantsChanged();
            }

            @Override
            public String clients() {
                core.requireManager("clients");
                return core.describeClients();
            }

            @Override
            public void exit() {
                core.requireManager("exit");
                exit.run();
            }

            @Override
            public void attachUserService(IBinder binder, String token) {
                if (Binder.getCallingUid() != android.os.Process.myUid()) {
                    throw new SecurityException("attachUserService is for the user service process only");
                }
                core.userServices.attach(binder, token);
            }

            @Override
            public String rivals() {
                core.requireManager("rivals");
                return Rivals.running();
            }

            @Override
            public boolean stopRival(int pid) {
                core.requireManager("stopRival");
                return Rivals.stop(pid);
            }

            @Override
            public IBinder service() {
                core.requireManager("service");
                return own;
            }

            @Override
            public IBinder execFor(int uid, String[] command) {
                if (command == null || command.length == 0) {
                    throw new IllegalArgumentException("no command");
                }
                return AthenaService.process(core.spawnFor(uid, "brevent command", command)).asBinder();
            }

            @Override
            public boolean restoreWirelessDebugging() {
                if (Binder.getCallingUid() != managerUid) {
                    throw new SecurityException("Only the manager may restore Wireless debugging");
                }
                return WirelessSettings.restore();
            }

            @Override
            public int wirelessDebuggingPort() {
                if (Binder.getCallingUid() != managerUid) {
                    throw new SecurityException("Only the manager may query Wireless debugging");
                }
                return WirelessSettings.port();
            }

            @Override
            public boolean userServiceAllowed(String token) {
                return Binder.getCallingUid() == android.os.Process.myUid()
                        && core.userServices.allowed(token);
            }

            @Override
            public void restart() {
                if (Binder.getCallingUid() != managerUid) {
                    throw new SecurityException("Only the manager may restart the server");
                }
                long identity = Binder.clearCallingIdentity();
                try {
                    PackageInfo app = Hidden.packageInfo(ATHENA_PACKAGE, 0);
                    if (app == null || app.applicationInfo == null || app.applicationInfo.uid != managerUid
                            || app.applicationInfo.sourceDir == null || !new File(app.applicationInfo.sourceDir).canRead()) {
                        throw new IllegalStateException("The installed manager is unavailable");
                    }
                    // No shell, caller-supplied path or second server. exec keeps the current UID and replaces
                    // all API endpoints together. The original Binder transaction dies with the old runtime.
                    Map<String, String> env = new HashMap<>(System.getenv());
                    env.put("CLASSPATH", app.applicationInfo.sourceDir);
                    String[] environment = env.entrySet().stream()
                            .map(entry -> entry.getKey() + "=" + entry.getValue()).toArray(String[]::new);
                    String binary = "/system/bin/app_process";
                    String[] args = {binary, "/system/bin", "--nice-name=athena_server", Server.class.getName()};
                    synchronized (core.processLaunch) {
                        core.endCommands();
                        Os.execve(binary, args, environment);
                    }
                } catch (Hidden.Unavailable | ErrnoException e) {
                    throw new IllegalStateException("Cannot reload the installed server", e);
                } finally {
                    Binder.restoreCallingIdentity(identity);
                }
            }
        };
        try {
            compatibility = Delivery.startCompatibility(core, exit);
        } catch (Hidden.Unavailable | RuntimeException | LinkageError unavailable) {
            Say.warn("Compatibility delivery unavailable; serving the native Athena API");
        }
    }

    /** Hands this process's Binder to the Athena app, which starts if it is not running. Returns whether it was taken. */
    boolean offerToManager(IBinder binder) {
        Bundle extras = new Bundle();
        extras.putParcelable("ro.athena.server.extra.BINDER", new BinderContainer(binder));
        try {
            Bundle reply = Hidden.callProvider("ro.athena.server", 0, "sendBinder", extras);
            if (reply != null && reply.getString("error") != null) {
                Say.warn("the Athena app refused the link: " + reply.getString("error"));
                return false;
            }
            return reply != null;
        } catch (Hidden.Unavailable | RuntimeException e) {
            Say.warn("could not reach the Athena app: " + e);
            return false;
        }
    }
    /** Offers this process to the Athena app, which starts if it is not running; at most once in a while. */
    private void reachManager() {
        long now = System.currentTimeMillis();
        long before = lastReach.get();
        if (now - before < REACH_INTERVAL_MS || !lastReach.compareAndSet(before, now)) {
            return;
        }
        new Thread(() -> {
            if (!offerToManager(athena)) {
                Say.warn("the Athena app did not take the offer");
            }
        }, "athena-manager-link").start();
    }

    public static void main(String[] args) {
        try {
            Looper.prepareMainLooper();
            Server server = new Server();
            server.reachManager();
            System.out.println("athena server started: uid " + android.os.Process.myUid() + ", pid " + android.os.Process.myPid());
            Looper.loop();
        } catch (Throwable error) {
            Say.fail("the privileged process cannot start", error);
            System.out.println("athena server failed: " + error);
            System.exit(1);
        }
    }
}
