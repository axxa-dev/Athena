package ro.athena.server;

import android.content.Intent;
import android.os.Binder;
import android.os.Bundle;
import android.os.IBinder;
import android.os.Parcel;
import android.os.ParcelFileDescriptor;
import android.os.Process;
import android.os.RemoteException;

import moe.shizuku.server.IRemoteProcess;
import moe.shizuku.server.IShizukuApplication;
import moe.shizuku.server.IShizukuService;
import moe.shizuku.server.IShizukuServiceConnection;
import ro.athena.api.IAthenaUserServiceConnection;

// The Shizuku API, version 13, over the common core. A client built against the Shizuku API finds this Binder in its own
// `<package>.shizuku` provider (see Delivery), attaches, and asks. Names, ids and the words of the replies are the API's; the
// decisions are the Athena app's.
final class ShizukuService extends IShizukuService.Stub {
    static final int VERSION = 13;
    static final int PATCH_VERSION = 6;
    /** The permission a client declares to say it uses this API. Its holder is asked of nobody: Athena decides. */
    static final String CLIENT_PERMISSION = "moe.shizuku.manager.permission.API_V23";
    static final String PROVIDER_SUFFIX = ".shizuku";
    static final String EXTRA_BINDER = "moe.shizuku.privileged.api.intent.extra.BINDER";

    private static final String DESCRIPTOR = "moe.shizuku.server.IShizukuService";
    /** `Shizuku.transactRemote`: not a method of the interface but a transaction of its own, which clients send to call a system
     *  service through this process. */
    private static final int TRANSACTION_TRANSACT = 1;

    private static final String ATTACH_PACKAGE_NAME = "shizuku:attach-package-name";
    private static final String BIND_SERVER_VERSION = "shizuku:attach-reply-version";
    private static final String BIND_SERVER_PATCH_VERSION = "shizuku:attach-reply-patch-version";
    private static final String BIND_SERVER_UID = "shizuku:attach-reply-uid";
    private static final String BIND_SERVER_SECONTEXT = "shizuku:attach-reply-secontext";
    private static final String BIND_PERMISSION_GRANTED = "shizuku:attach-reply-permission-granted";
    private static final String BIND_SHOULD_SHOW_RATIONALE = "shizuku:attach-reply-should-show-request-permission-rationale";
    private static final String REPLY_ALLOWED = "shizuku:request-permission-reply-allowed";
    private static final String REPLY_ONETIME = "shizuku:request-permission-reply-is-onetime";

    static final Core.Flavor FLAVOR = new Core.Flavor() {
        @Override
        public Bundle bound(int serverUid, String seLinuxContext, boolean granted) {
            Bundle data = new Bundle();
            data.putInt(BIND_SERVER_UID, serverUid);
            data.putInt(BIND_SERVER_VERSION, VERSION);
            data.putInt(BIND_SERVER_PATCH_VERSION, PATCH_VERSION);
            data.putString(BIND_SERVER_SECONTEXT, seLinuxContext);
            data.putBoolean(BIND_PERMISSION_GRANTED, granted);
            data.putBoolean(BIND_SHOULD_SHOW_RATIONALE, false);
            return data;
        }

        @Override
        public Bundle answered(boolean allowed, boolean onetime, String permission) {
            Bundle data = new Bundle();
            data.putBoolean(REPLY_ALLOWED, allowed);
            data.putBoolean(REPLY_ONETIME, onetime);
            return data;
        }

        @Override
        public void deliverBound(IBinder application, Bundle data) throws RemoteException {
            IShizukuApplication.Stub.asInterface(application).bindApplication(data);
        }

        @Override
        public void deliverAnswer(IBinder application, int requestCode, Bundle data) throws RemoteException {
            IShizukuApplication.Stub.asInterface(application).dispatchRequestPermissionResult(requestCode, data);
        }

        /** `Shizuku.checkSelfPermission` asks until it hears yes and answers that by itself from then on: being bound again is
         *  the one thing that makes it ask again. */
        @Override
        public void deliverEnded(IBinder application) throws RemoteException {
            deliverBound(application, bound(Process.myUid(), Hidden.seLinuxContext(), false));
        }

        @Override
        public String name() {
            return "shizuku";
        }
    };

    private final Core core;
    private final Runnable exit;

    ShizukuService(Core core, Runnable exit) {
        this.core = core;
        this.exit = exit;
        attachInterface(this, DESCRIPTOR);
    }

    @Override
    public boolean onTransact(int code, Parcel data, Parcel reply, int flags) throws RemoteException {
        if (code == TRANSACTION_TRANSACT) {
            data.enforceInterface(DESCRIPTOR);
            boolean result = core.transactRemote(data, reply, flags);
            return result;
        }
        return super.onTransact(code, data, reply, flags);
    }

    @Override
    public int getVersion() {
        return VERSION;
    }

    @Override
    public int getUid() {
        return Process.myUid();
    }

    @Override
    public int checkPermission(String permission) {
        core.enforceCalling("checkPermission");
        try {
            return Hidden.checkPermission(permission, Process.myPid(), Process.myUid());
        } catch (Hidden.Unavailable e) {
            throw new IllegalStateException(e.getMessage());
        }
    }

    @Override
    public IRemoteProcess newProcess(String[] cmd, String[] env, String dir) {
        Spawned spawned = core.spawn(cmd, env, dir);
        return new IRemoteProcess.Stub() {
            @Override
            public ParcelFileDescriptor getOutputStream() throws RemoteException {
                return spawned.outputStream();
            }

            @Override
            public ParcelFileDescriptor getInputStream() throws RemoteException {
                return spawned.inputStream();
            }

            @Override
            public ParcelFileDescriptor getErrorStream() throws RemoteException {
                return spawned.errorStream();
            }

            @Override
            public int waitFor() throws RemoteException {
                return spawned.waitFor();
            }

            @Override
            public int exitValue() {
                return spawned.exitValue();
            }

            @Override
            public void destroy() {
                spawned.destroy();
            }

            @Override
            public boolean alive() {
                return spawned.alive();
            }

            @Override
            public boolean waitForTimeout(long timeout, String unit) throws RemoteException {
                return spawned.waitForTimeout(timeout, unit);
            }
        };
    }

    @Override
    public String getSELinuxContext() {
        core.enforceCalling("getSELinuxContext");
        return Hidden.seLinuxContext();
    }

    @Override
    public String getSystemProperty(String name, String defaultValue) {
        return core.systemProperty(name, defaultValue);
    }

    @Override
    public void setSystemProperty(String name, String value) {
        core.setSystemProperty(name, value);
    }

    private static IAthenaUserServiceConnection adapt(IShizukuServiceConnection connection) {
        if (connection == null) return null;
        return new IAthenaUserServiceConnection() {
            @Override public IBinder asBinder() { return connection.asBinder(); }
            @Override public void connected(IBinder binder) throws RemoteException { connection.connected(binder); }
            @Override public void disconnected() throws RemoteException { connection.died(); }
        };
    }

    @Override
    public int addUserService(IShizukuServiceConnection conn, Bundle args) {
        core.enforceCalling("addUserService");
        // Every client that reaches this attached through `attachApplication`, which is the API 13 one.
        return core.userServices.add(adapt(conn), args, Binder.getCallingUid(), VERSION);
    }

    @Override
    public int removeUserService(IShizukuServiceConnection conn, Bundle args) {
        core.enforceCalling("removeUserService");
        return core.userServices.remove(adapt(conn), args, Binder.getCallingUid());
    }

    @Override
    public void requestPermission(int requestCode) {
        core.requestPermission(Binder.getCallingUid(), Binder.getCallingPid(), FLAVOR, requestCode, null);
    }

    @Override
    public boolean checkSelfPermission() {
        return core.allowed(Binder.getCallingUid());
    }

    @Override
    public boolean shouldShowRequestPermissionRationale() {
        return false;
    }

    @Override
    public void attachApplication(IShizukuApplication application, Bundle args) {
        if (application == null || args == null) {
            throw new IllegalArgumentException("nothing to attach");
        }
        String packageName = args.getString(ATTACH_PACKAGE_NAME);
        if (packageName == null) {
            throw new IllegalArgumentException("no package name");
        }
        core.attach(Binder.getCallingUid(), Binder.getCallingPid(), packageName, FLAVOR, application.asBinder());
    }

    @Override
    public void exit() {
        core.requireManager("exit");
        exit.run();
    }

    @Override
    public void attachUserService(IBinder binder, Bundle options) {
        // Only a process this one started (the same uid) gives a service back.
        if (Binder.getCallingUid() != Process.myUid()) {
            throw new SecurityException("attachUserService is for the user service process only");
        }
        core.userServices.attach(binder, options == null ? null : options.getString(UserServices.ARG_TOKEN));
    }

    @Override
    public void dispatchPackageChanged(Intent intent) {
        // Clients are looked up when their process starts, not from a list kept here, so there is nothing to update.
    }

    @Override
    public boolean isHidden(int uid) {
        return false;
    }

    @Override
    public void dispatchPermissionConfirmationResult(int requestUid, int requestPid, int requestCode, Bundle data) {
        // Athena's own app answers through the permissions and `grantsChanged`; this entry is for managers that answer here.
    }

    @Override
    public int getFlagsForUid(int uid, int mask) {
        core.requireManager("getFlagsForUid");
        return 0;
    }

    @Override
    public void updateFlagsForUid(int uid, int mask, int value) {
        throw core.unsupported("Shizuku", "updateFlagsForUid", "grants are edited in the Athena app");
    }
}
