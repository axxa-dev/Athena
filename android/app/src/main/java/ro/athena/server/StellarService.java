package ro.athena.server;

import android.os.Binder;
import android.os.Bundle;
import android.os.IBinder;
import android.os.Parcel;
import android.os.ParcelFileDescriptor;
import android.os.Process;
import android.os.RemoteException;

import com.stellar.server.IRemoteProcess;
import com.stellar.server.IRemotePtyProcess;
import com.stellar.server.IStellarApplication;
import com.stellar.server.IStellarService;
import com.stellar.server.IUserServiceCallback;

import java.util.Collections;
import java.util.List;

// The Stellar API over the common core: the same service as ShizukuService with the permission named in the call, and a few
// more entries (runtime permissions of other apps, system services). A client finds this Binder in its own `<package>.stellar`
// provider (see Delivery).
final class StellarService extends IStellarService.Stub {
    static final int VERSION = 103;
    static final String PERMISSION = "stellar";
    static final String PROVIDER_SUFFIX = ".stellar";
    static final String EXTRA_BINDER = "roro.stellar.manager.intent.extra.BINDER";
    /** A client says in its manifest meta-data that it uses the API: the value lists the permissions it wants. */
    static final String CLIENT_METADATA = "roro.stellar.permissions";

    private static final String DESCRIPTOR = "com.stellar.server.IStellarService";
    private static final int TRANSACTION_TRANSACT = 1;

    private static final String ATTACH_PACKAGE_NAME = "stellar:attach-package-name";
    private static final String BIND_SERVER_VERSION = "stellar:attach-reply-version";
    private static final String BIND_SERVER_UID = "stellar:attach-reply-uid";
    private static final String BIND_SERVER_SECONTEXT = "stellar:attach-reply-secontext";
    private static final String BIND_PERMISSION_GRANTED = "stellar:attach-reply-permission-granted";
    private static final String BIND_SHOULD_SHOW_RATIONALE = "stellar:attach-reply-should-show-request-permission-rationale";
    private static final String REPLY_ALLOWED = "stellar:request-permission-reply-allowed";
    private static final String REPLY_ONETIME = "stellar:request-permission-reply-is-onetime";
    private static final String REPLY_PERMISSION = "stellar:request-permission-reply-permission";

    static final Core.Flavor FLAVOR = new Core.Flavor() {
        @Override
        public Bundle bound(int serverUid, String seLinuxContext, boolean granted) {
            Bundle data = new Bundle();
            data.putInt(BIND_SERVER_UID, serverUid);
            data.putInt(BIND_SERVER_VERSION, VERSION);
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
            data.putString(REPLY_PERMISSION, permission == null ? PERMISSION : permission);
            return data;
        }

        @Override
        public void deliverBound(IBinder application, Bundle data) throws RemoteException {
            IStellarApplication.Stub.asInterface(application).bindApplication(data);
        }

        @Override
        public void deliverAnswer(IBinder application, int requestCode, Bundle data) throws RemoteException {
            IStellarApplication.Stub.asInterface(application).dispatchRequestPermissionResult(requestCode, data);
        }

        @Override
        public String name() {
            return "stellar";
        }
    };

    private final Core core;
    private final Runnable exit;
    private final String versionName;
    private final int versionCode;

    StellarService(Core core, Runnable exit, String versionName, int versionCode) {
        this.core = core;
        this.exit = exit;
        this.versionName = versionName;
        this.versionCode = versionCode;
        attachInterface(this, DESCRIPTOR);
    }

    @Override
    public boolean onTransact(int code, Parcel data, Parcel reply, int flags) throws RemoteException {
        if (code == TRANSACTION_TRANSACT) {
            data.enforceInterface(DESCRIPTOR);
            return core.transactRemote(data, reply, flags);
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
    public String getSELinuxContext() {
        core.enforceCalling("getSELinuxContext");
        return Hidden.seLinuxContext();
    }

    @Override
    public String getVersionName() {
        return versionName;
    }

    @Override
    public int getVersionCode() {
        return versionCode;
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
    public boolean shouldShowRequestPermissionRationale() {
        return false;
    }

    @Override
    public String[] getSupportedPermissions() {
        return new String[] {PERMISSION};
    }

    @Override
    public boolean checkSelfPermission(String permission) {
        return PERMISSION.equals(permission) && core.allowed(Binder.getCallingUid());
    }

    @Override
    public void requestPermission(String permission, int requestCode) {
        int uid = Binder.getCallingUid();
        int pid = Binder.getCallingPid();
        if (!PERMISSION.equals(permission)) {
            // Only the basic permission is offered; a client asking for another is told no, at once.
            core.refuse(uid, pid, FLAVOR, requestCode, permission);
            return;
        }
        core.requestPermission(uid, pid, FLAVOR, requestCode, permission);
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
    public IRemotePtyProcess newPtyProcess(String[] cmd, String[] env, String dir) {
        core.enforceCalling("newPtyProcess");
        throw core.unsupported("Stellar", "newPtyProcess", "terminal processes are not offered by Athena yet");
    }

    @Override
    public String getSystemProperty(String name, String defaultValue) {
        return core.systemProperty(name, defaultValue);
    }

    @Override
    public void setSystemProperty(String name, String value) {
        core.setSystemProperty(name, value);
    }

    @Override
    public void attachApplication(IStellarApplication application, Bundle args) {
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
    public void dispatchPermissionConfirmationResult(int requestUid, int requestPid, int requestCode, Bundle data) {
        // Athena's own app answers through the permissions and `grantsChanged`.
    }

    @Override
    public int getFlagForUid(int uid, String permission) {
        core.requireManager("getFlagForUid");
        return 0;
    }

    @Override
    public void updateFlagForUid(int uid, String permission, int flag) {
        throw core.unsupported("Stellar", "updateFlagForUid", "grants are edited in the Athena app");
    }

    @Override
    public void grantRuntimePermission(String packageName, String permissionName, int userId) {
        core.enforceCalling("grantRuntimePermission");
        setRuntime(true, packageName, permissionName, userId);
        core.report(Binder.getCallingUid(), "permission", "granted " + permissionName + " to " + packageName);
    }

    @Override
    public void revokeRuntimePermission(String packageName, String permissionName, int userId) {
        core.enforceCalling("revokeRuntimePermission");
        setRuntime(false, packageName, permissionName, userId);
        core.report(Binder.getCallingUid(), "permission", "revoked " + permissionName + " from " + packageName);
    }

    private static void setRuntime(boolean grant, String packageName, String permissionName, int userId) {
        try {
            Hidden.setRuntimePermission(grant, packageName, permissionName, userId);
        } catch (Hidden.Unavailable e) {
            throw new IllegalStateException(e.getMessage());
        }
    }

    @Override
    public String startUserService(Bundle args, IUserServiceCallback callback) {
        throw core.unsupported("Stellar", "startUserService", "user services are not offered by Athena yet");
    }

    @Override
    public void stopUserService(String token) {
        throw core.unsupported("Stellar", "stopUserService", "user services are not offered by Athena yet");
    }

    @Override
    public void attachUserService(IBinder binder, Bundle options) {
        throw core.unsupported("Stellar", "attachUserService", "user services are not offered by Athena yet");
    }

    @Override
    public int getUserServiceCount() {
        return 0;
    }

    @Override
    public List<String> getLogs() {
        return Collections.emptyList();
    }

    @Override
    public void clearLogs() {
        // No log is kept here; the audit is in the Athena app.
    }

    @Override
    public List<String> getLogsForUid(int uid) {
        return Collections.emptyList();
    }

    @Override
    public boolean isShizukuCompatEnabled() {
        return true;
    }

    @Override
    public void setShizukuCompatEnabled(boolean enabled) {
        core.requireManager("setShizukuCompatEnabled");
    }

    @Override
    public boolean isDaemonEnabled() {
        return false;
    }

    @Override
    public void setDaemonEnabled(boolean enabled) {
        throw core.unsupported("Stellar", "setDaemonEnabled", "a daemon is not offered by Athena yet");
    }

    @Override
    public IBinder getSystemService(String name) {
        core.enforceCalling("getSystemService");
        try {
            return Hidden.service(name);
        } catch (Hidden.Unavailable e) {
            throw new IllegalStateException(e.getMessage());
        }
    }
}
