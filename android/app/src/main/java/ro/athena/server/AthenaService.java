package ro.athena.server;

import android.os.Binder;
import android.os.Bundle;
import android.os.IBinder;
import android.os.Parcel;
import android.os.ParcelFileDescriptor;
import android.os.Process;
import android.os.RemoteException;

import ro.athena.api.IAthenaClient;
import ro.athena.api.IAthenaProcess;
import ro.athena.api.IAthenaUserServiceConnection;
import ro.athena.api.IAthenaService;

// Athena's own API (`ro.athena.api`), over the same core as the Shizuku and Stellar APIs: the same people decide, the same grants
// count, the same processes end when a grant ends. What it does differently, because it is Athena's own:
//
// - An app asks the Athena app for this Binder whenever it wants it (`ApiProvider`): it declares nothing, and nothing of the app is
//   called to hand it over.
// - An app is told where it stands at every change, with the moment its grant ends, not only once when it attaches.
// - A system service is a Binder of its own that makes each call as this process (`Forwarder`), checked at each call, instead of a
//   transaction that carries another Binder inside it.
final class AthenaService extends IAthenaService.Stub {
    static final int VERSION = ro.athena.api.Athena.VERSION;

    static final Core.Flavor FLAVOR = new Core.Flavor() {
        @Override
        public Bundle bound(int serverUid, String seLinuxContext, boolean granted) {
            // Where the client stands is told by `deliverStanding`, with the end of its grant; attaching says nothing else.
            return new Bundle();
        }

        @Override
        public Bundle answered(boolean allowed, boolean onetime, String permission) {
            Bundle data = new Bundle();
            data.putBoolean("allowed", allowed);
            return data;
        }

        @Override
        public void deliverBound(IBinder application, Bundle data) {}

        @Override
        public void deliverAnswer(IBinder application, int requestCode, Bundle data) throws RemoteException {
            IAthenaClient.Stub.asInterface(application).answered(requestCode, data.getBoolean("allowed"));
        }

        @Override
        public void deliverStanding(IBinder application, long until) throws RemoteException {
            IAthenaClient.Stub.asInterface(application).standing(until);
        }

        @Override
        public String name() {
            return "athena";
        }
    };

    private final Core core;

    AthenaService(Core core) {
        this.core = core;
    }

    @Override
    public int version() {
        return VERSION;
    }

    @Override
    public Bundle describe() {
        Bundle about = new Bundle();
        about.putInt("uid", Process.myUid());
        about.putInt("pid", Process.myPid());
        about.putString("selinux", Hidden.seLinuxContext());
        about.putInt("sdk", android.os.Build.VERSION.SDK_INT);
        about.putInt("version", VERSION);
        about.putBoolean("userServices", true);
        return about;
    }

    @Override
    public void attach(String packageName, IAthenaClient client) {
        if (packageName == null || client == null) {
            throw new IllegalArgumentException("nothing to attach");
        }
        int uid = Binder.getCallingUid();
        core.attach(uid, Binder.getCallingPid(), packageName, FLAVOR, client.asBinder());
    }

    /** Where `uid` stands, in the words of `IAthenaService.standing`. */
    private long standing(int uid) {
        long answer = core.query(uid, false);
        return answer == Core.UNREACHABLE ? ro.athena.api.Athena.NOT_ALLOWED : answer;
    }

    @Override
    public long standing() {
        return standing(Binder.getCallingUid());
    }

    @Override
    public void request(int code) {
        core.requestPermission(Binder.getCallingUid(), Binder.getCallingPid(), FLAVOR, code, null);
    }

    @Override
    public IAthenaProcess exec(String[] command, String[] environment, String directory) {
        if (command == null || command.length == 0) {
            throw new IllegalArgumentException("no command");
        }
        return process(core.spawn(command, environment, directory));
    }

    @Override
    public void bindUserService(String className, IAthenaUserServiceConnection connection) {
        int uid = Binder.getCallingUid();
        int pid = Binder.getCallingPid();
        Core.Client client = core.clientOf(uid, pid, FLAVOR);
        if (client == null) throw new IllegalStateException("Call listen() before binding");
        core.enforceCalling("bindUserService");
        core.userServices.bind(client, className, connection);
    }

    @Override
    public void unbindUserService(String className, IAthenaUserServiceConnection connection) {
        // Cleanup is safe even if the grant just expired. Never unbind another UID's client.
        core.userServices.unbind(Binder.getCallingUid(), Binder.getCallingPid(), className, connection);
    }

    /** `spawned` as Athena's API gives a process to an app. */
    static IAthenaProcess process(Spawned spawned) {
        return new IAthenaProcess.Stub() {
            @Override
            public ParcelFileDescriptor input() throws RemoteException {
                return spawned.outputStream();
            }

            @Override
            public ParcelFileDescriptor output() throws RemoteException {
                return spawned.inputStream();
            }

            @Override
            public ParcelFileDescriptor error() throws RemoteException {
                return spawned.errorStream();
            }

            @Override
            public int waitFor() throws RemoteException {
                return spawned.waitFor();
            }

            @Override
            public boolean waitForMillis(long millis) throws RemoteException {
                return spawned.waitForTimeout(millis, "MILLISECONDS");
            }

            @Override
            public int exitValue() {
                return spawned.exitValue();
            }

            @Override
            public boolean alive() {
                return spawned.alive();
            }

            @Override
            public void destroy() {
                spawned.destroy();
            }
        };
    }

    @Override
    public IBinder systemService(String name) {
        core.enforceCalling("systemService " + name);
        IBinder service;
        try {
            service = Hidden.service(name);
        } catch (Hidden.Unavailable e) {
            throw new IllegalStateException(e.getMessage());
        }
        if (service == null) {
            throw new IllegalArgumentException("no system service " + name);
        }
        return new Forwarder(core, service);
    }

    @Override
    public IBinder wrap(IBinder target) {
        core.enforceCalling("wrap");
        if (target == null) {
            throw new IllegalArgumentException("nothing to wrap");
        }
        return new Forwarder(core, target);
    }

    @Override
    public String systemProperty(String name, String fallback) {
        return core.systemProperty(name, fallback);
    }

    @Override
    public void setSystemProperty(String name, String value) {
        core.setSystemProperty(name, value);
    }

    /**
     * A Binder that makes every call made on it on `target`, as this process. Each call is judged again: a grant revoked after the
     * app got this Binder stops it at the next call. The interface it answers to is the target's, so the app's own Stub reads it.
     */
    private static final class Forwarder extends Binder {
        private final Core core;
        private final IBinder target;

        Forwarder(Core core, IBinder target) {
            this.core = core;
            this.target = target;
        }

        @Override
        public String getInterfaceDescriptor() {
            try {
                return target.getInterfaceDescriptor();
            } catch (RemoteException e) {
                return null;
            }
        }

        @Override
        protected boolean onTransact(int code, Parcel data, Parcel reply, int flags) throws RemoteException {
            core.enforceCalling("a system service call");
            return core.forward(target, code, data, 0, reply, flags);
        }
    }
}
