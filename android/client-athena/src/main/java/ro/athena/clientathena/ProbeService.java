package ro.athena.clientathena;

import android.content.Context;
import android.os.Binder;
import android.os.Parcel;
import android.os.Process;
import android.os.RemoteException;

/** No shell commands, permissions or data access. Check both ends of a native user-service call. */
public final class ProbeService extends Binder {
    static final String DESCRIPTOR = "ro.athena.clientathena.ProbeService";
    private final int owner;

    public ProbeService(Context context) {
        owner = context.getApplicationInfo().uid;
        attachInterface(null, DESCRIPTOR);
    }

    @Override protected boolean onTransact(int code, Parcel data, Parcel reply, int flags) throws RemoteException {
        if (code != FIRST_CALL_TRANSACTION) return super.onTransact(code, data, reply, flags);
        data.enforceInterface(DESCRIPTOR);
        if (getCallingUid() != owner) throw new SecurityException("Not the service owner");
        reply.writeNoException();
        reply.writeInt(Process.myUid());
        reply.writeInt(getCallingUid());
        return true;
    }
}
