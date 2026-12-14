package ro.athena.server;

import android.content.ComponentName;
import android.content.pm.PackageInfo;
import android.os.Binder;
import android.os.Bundle;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.os.Parcel;
import android.os.RemoteCallbackList;
import android.os.RemoteException;

import java.io.File;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

import ro.athena.api.IAthenaUserServiceConnection;

// Athena owns the worker lifecycle. Legacy wire options are decoded only by the compatibility entry
// points. Native clients have process-scoped bindings, no daemon flag and no caller-selected APK.
final class UserServices {
    static final String ARG_TAG = "shizuku:user-service-arg-tag";
    static final String ARG_COMPONENT = "shizuku:user-service-arg-component";
    static final String ARG_VERSION_CODE = "shizuku:user-service-arg-version-code";
    static final String ARG_PROCESS_NAME = "shizuku:user-service-arg-process-name";
    static final String ARG_NO_CREATE = "shizuku:user-service-arg-no-create";
    static final String ARG_DAEMON = "shizuku:user-service-arg-daemon";
    static final String ARG_USE_32_BIT = "shizuku:user-service-arg-use-32-bit-app-process";
    static final String ARG_REMOVE = "shizuku:user-service-remove";
    static final String ARG_TOKEN = "shizuku:user-service-arg-token";
    /** Sent one way to a service that is removed; the API's `UserService` ends its process on it. */
    static final int TRANSACTION_DESTROY = 16777115;
    private static final long START_TIMEOUT_MS = 30_000;
    private static final long DESTROY_GRACE_MS = 3_000;
    private static final int PER_USER_RANGE = 100000;

    /** One service: what it is known by, the process it runs in, and the clients connected to it. */
    private final class Record {
        final String key;
        final String token = UUID.randomUUID() + "-" + System.currentTimeMillis();
        final String packageName;
        final int uid;
        final int versionCode;
        final boolean nativeBinding;
        boolean daemon;
        boolean starting;
        IBinder service;
        java.lang.Process process;
        final Runnable timeout = () -> {
            synchronized (UserServices.this) {
                if (starting) {
                    Say.warn("user service " + Record.this.key + " did not start in time");
                    core.report(Record.this.uid, "error", "its service " + Record.this.key + " did not start in 30 s");
                    removeLocked(this);
                }
            }
        };
        final IBinder.DeathRecipient death = () -> {
            synchronized (UserServices.this) {
                removeLocked(this);
            }
        };
        final RemoteCallbackList<IAthenaUserServiceConnection> connections = new RemoteCallbackList<>() {
            @Override
            public void onCallbackDied(IAthenaUserServiceConnection callback) {
                // A service that is not a daemon lives as long as one of its clients holds it.
                synchronized (UserServices.this) {
                    if (!daemon && getRegisteredCallbackCount() == 0) {
                        removeLocked(Record.this);
                    }
                }
            }
        };

        Record(String key, String packageName, int uid, int versionCode, boolean daemon, boolean nativeBinding) {
            this.key = key;
            this.packageName = packageName;
            this.uid = uid;
            this.versionCode = versionCode;
            this.daemon = daemon;
            this.nativeBinding = nativeBinding;
        }

        boolean alive() {
            return service != null && service.pingBinder();
        }

        void notifyConnected(IAthenaUserServiceConnection connection) {
            try {
                connection.connected(service);
            } catch (RemoteException | RuntimeException e) {
                connections.unregister(connection);
                if (!daemon && connections.getRegisteredCallbackCount() == 0) removeLocked(this);
            }
        }

        void broadcast(IBinder value) {
            int count = connections.beginBroadcast();
            for (int i = 0; i < count; i++) {
                try {
                    IAthenaUserServiceConnection callback = connections.getBroadcastItem(i);
                    if (value == null) callback.disconnected();
                    else callback.connected(value);
                } catch (RemoteException | RuntimeException e) {
                    // That client is gone; its death removes it.
                }
            }
            connections.finishBroadcast();
        }
    }

    private final Core core;

    UserServices(Core core) {
        this.core = core;
    }

    /** The uids with a service now, for judging them again when the permissions change. */
    synchronized List<Integer> uids() {
        List<Integer> uids = new ArrayList<>();
        for (Record record : records.values()) {
            if (!uids.contains(record.uid)) {
                uids.add(record.uid);
            }
        }
        return uids;
    }

    private final Map<String, Record> records = new HashMap<>();
    private final Handler main = new Handler(Looper.getMainLooper());
    private final ExecutorService starter = Executors.newSingleThreadExecutor(runnable -> {
        Thread thread = new Thread(runnable, "athena-user-services");
        thread.setDaemon(true);
        return thread;
    });

    static String nativeKey(int uid, int pid, String className) {
        if (className == null || className.isEmpty() || className.length() > 512
                || !className.matches("[a-zA-Z_$][a-zA-Z0-9_$]*(\\.[a-zA-Z_$][a-zA-Z0-9_$]*)*")) {
            throw new IllegalArgumentException("Expected a Binder class name in the calling APK");
        }
        return "native:" + uid + ":" + pid + ":" + className;
    }

    void bind(Core.Client client, String className, IAthenaUserServiceConnection connection) {
        if (connection == null) throw new IllegalArgumentException("Missing connection");
        String key = nativeKey(client.uid, client.pid, className);
        ensureOwned(client.packageName, client.uid);
        synchronized (this) {
            Record record = records.get(key);
            if (record != null && !record.starting && !record.alive()) {
                removeLocked(record);
                record = null;
            }
            if (record == null) {
                record = new Record(key, client.packageName, client.uid, 0, false, true);
                records.put(key, record);
            }
            if (!record.connections.register(connection)) {
                if (record.connections.getRegisteredCallbackCount() == 0) removeLocked(record);
                throw new IllegalStateException("Client disconnected while binding");
            }
            if (record.alive()) {
                try {
                    connection.connected(record.service);
                } catch (RemoteException | RuntimeException e) {
                    unbind(client.uid, client.pid, className, connection);
                    throw new IllegalStateException("Client unavailable", e);
                }
            } else if (!record.starting) {
                schedule(record, className, "athena", false);
            }
        }
    }

    synchronized void unbind(int uid, int pid, String className, IAthenaUserServiceConnection connection) {
        if (connection == null) throw new IllegalArgumentException("Missing connection");
        Record record = records.get(nativeKey(uid, pid, className));
        if (record != null && record.connections.unregister(connection)
                && record.connections.getRegisteredCallbackCount() == 0) {
            removeLocked(record);
        }
    }

    /** Check the live grant outside the registry lock. A removed worker never inherits a later grant. */
    boolean allowed(String token) {
        Record active = null;
        synchronized (this) {
            for (Record record : records.values()) {
                if (record.nativeBinding && record.token.equals(token)) {
                    active = record;
                    break;
                }
            }
        }
        if (active == null || !core.allowed(active.uid)) return false;
        synchronized (this) {
            return records.get(active.key) == active;
        }
    }

    synchronized void removeNative() {
        for (Record record : new ArrayList<>(records.values())) {
            if (record.nativeBinding) removeLocked(record);
        }
    }

    private void schedule(Record record, String className, String suffix, boolean use32) {
        record.starting = true;
        main.postDelayed(record.timeout, START_TIMEOUT_MS);
        String name = record.packageName + ":" + (suffix != null && !suffix.isEmpty() ? suffix : "p");
        starter.execute(() -> start(record, className, name, use32));
        core.report(record.uid, "service", "started " + className);
    }

    /** `IShizukuService.addUserService` for the client `uid`, already allowed. What the API returns for `apiVersion`. */
    int add(IAthenaUserServiceConnection connection, Bundle options, int uid, int apiVersion) {
        if (connection == null || options == null) {
            throw new IllegalArgumentException("no connection or no options");
        }
        ComponentName component = options.getParcelable(ARG_COMPONENT);
        if (component == null) {
            throw new IllegalArgumentException("no component");
        }
        String packageName = component.getPackageName();
        String className = component.getClassName();
        ensureOwned(packageName, uid);
        int versionCode = options.getInt(ARG_VERSION_CODE, 1);
        String tag = options.getString(ARG_TAG);
        String suffix = options.getString(ARG_PROCESS_NAME);
        boolean noCreate = options.getBoolean(ARG_NO_CREATE, false);
        boolean daemon = options.getBoolean(ARG_DAEMON, true);
        boolean use32 = options.getBoolean(ARG_USE_32_BIT, false);
        String key = keyOf(packageName, uid, tag, className);

        synchronized (this) {
            Record record = records.get(key);
            if (noCreate) {
                if (record != null) {
                    if (!record.connections.register(connection)) throw new IllegalStateException("Client disconnected");
                    if (record.alive()) {
                        record.notifyConnected(connection);
                        return apiVersion >= 13 ? record.versionCode : 0;
                    }
                }
                return apiVersion >= 13 ? -1 : 1;
            }
            if (record != null && (record.versionCode != versionCode || (!record.starting && !record.alive()))) {
                // An older version, or one whose process is gone: replaced by a new one.
                removeLocked(record);
                record = null;
            }
            if (record == null) {
                record = new Record(key, packageName, uid, versionCode, daemon, false);
                records.put(key, record);
            } else {
                record.daemon = daemon;
            }
            if (!record.connections.register(connection)) {
                if (record.connections.getRegisteredCallbackCount() == 0 && !record.alive()) removeLocked(record);
                throw new IllegalStateException("Client disconnected");
            }
            if (record.alive()) {
                record.notifyConnected(connection);
            } else if (!record.starting) {
                schedule(record, className, suffix, use32);
            }
            return 0;
        }
    }

    /** `IShizukuService.removeUserService`: the client lets go of the service, and ends it unless it only disconnects. */
    int remove(IAthenaUserServiceConnection connection, Bundle options, int uid) {
        ComponentName component = options == null ? null : options.getParcelable(ARG_COMPONENT);
        if (component == null) {
            throw new IllegalArgumentException("no component");
        }
        ensureOwned(component.getPackageName(), uid);
        String key = keyOf(component.getPackageName(), uid, options.getString(ARG_TAG), component.getClassName());
        // Before API 13.1.4 the client does not say, and removing is what it meant.
        boolean end = !options.containsKey(ARG_REMOVE) || options.getBoolean(ARG_REMOVE);
        synchronized (this) {
            Record record = records.get(key);
            if (record == null) {
                return 1;
            }
            if (end) {
                removeLocked(record);
            } else if (connection != null) {
                record.connections.unregister(connection);
            }
        }
        return 0;
    }

    /** The started process gives the service's Binder back, with the token it was started with. */
    void attach(IBinder binder, String token) {
        if (binder == null || token == null) {
            throw new IllegalArgumentException("no binder or no token");
        }
        synchronized (this) {
            for (Record record : records.values()) {
                if (record.starting && record.token.equals(token)) {
                    main.removeCallbacks(record.timeout);
                    record.starting = false;
                    record.service = binder;
                    try {
                        binder.linkToDeath(record.death, 0);
                    } catch (RemoteException e) {
                        removeLocked(record);
                        return;
                    }
                    record.broadcast(binder);
                    return;
                }
            }
        }
        throw new IllegalArgumentException("no user service waits for this token");
    }

    /** Every service of the app `uid` ends: the app is no longer allowed. */
    void removeAllOf(int uid) {
        synchronized (this) {
            List<Record> doomed = new ArrayList<>();
            for (Record record : records.values()) {
                if (record.uid == uid) {
                    doomed.add(record);
                }
            }
            for (Record record : doomed) {
                removeLocked(record);
            }
        }
    }

    synchronized int count() {
        return records.size();
    }

    private static String keyOf(String packageName, int uid, String tag, String className) {
        return uid / PER_USER_RANGE + ":" + packageName + ":" + (tag != null ? tag : className);
    }

    /** The package must belong to the caller: a client starts services of its own APK only. */
    private static void ensureOwned(String packageName, int uid) {
        int owner;
        try {
            owner = Hidden.packageUid(packageName, uid / PER_USER_RANGE);
        } catch (Hidden.Unavailable e) {
            throw new IllegalStateException(e.getMessage());
        }
        if (owner != uid) {
            throw new SecurityException("package " + packageName + " does not belong to uid " + uid);
        }
    }

    private void removeLocked(Record record) {
        if (records.get(record.key) != record) {
            return;
        }
        records.remove(record.key);
        main.removeCallbacks(record.timeout);
        record.starting = false;
        IBinder service = record.service;
        if (service != null) {
            service.unlinkToDeath(record.death, 0);
            if (!record.nativeBinding && service.pingBinder()) {
                Parcel data = Parcel.obtain();
                try {
                    data.writeInterfaceToken(service.getInterfaceDescriptor());
                    service.transact(TRANSACTION_DESTROY, data, null, Binder.FLAG_ONEWAY);
                } catch (RemoteException | RuntimeException e) {
                    // Gone already, or it ignores it: its process is ended below.
                } finally {
                    data.recycle();
                }
            }
        }
        java.lang.Process process = record.process;
        if (process != null) {
            if (record.nativeBinding) process.destroyForcibly();
            else main.postDelayed(process::destroy, DESTROY_GRACE_MS);
        }
        if (record.nativeBinding) record.broadcast(null);
        record.connections.kill();
    }

    private void start(Record record, String className, String processName, boolean use32) {
        try {
            if (record.nativeBinding && !allowed(record.token)) {
                synchronized (this) {
                    removeLocked(record);
                }
                return;
            }
            PackageInfo athena = Hidden.packageInfo(Core.ATHENA_PACKAGE, 0);
            if (athena == null || athena.applicationInfo == null) {
                throw new IllegalStateException("the Athena app is not installed");
            }
            String appProcess = use32 && new File("/system/bin/app_process32").exists()
                    ? "/system/bin/app_process32" : "/system/bin/app_process";
            ProcessBuilder builder = new ProcessBuilder(appProcess, "/system/bin", "--nice-name=" + processName,
                    UserServiceStarter.class.getName(),
                    "--token=" + record.token, "--package=" + record.packageName, "--class=" + className,
                    "--uid=" + record.uid);
            if (record.nativeBinding) builder.command().add("--native");
            // The APK installed now: after an update the one this process was started from is gone.
            builder.environment().put("CLASSPATH", athena.applicationInfo.sourceDir);
            builder.redirectErrorStream(true);
            File output = new File(record.nativeBinding ? "/dev/null" : "/data/local/tmp/athena-user-services.log");
            builder.redirectOutput(ProcessBuilder.Redirect.appendTo(output));
            java.lang.Process process = builder.start();
            synchronized (this) {
                if (records.get(record.key) == record) {
                    record.process = process;
                    return;
                }
            }
            // Removed while it was being started.
            process.destroyForcibly();
        } catch (Throwable e) {
            Say.warn("could not start user service " + record.key + ": " + e);
            core.report(record.uid, "error", "its service " + className + " could not start: " + e);
            synchronized (this) {
                removeLocked(record);
            }
        }
    }
}
