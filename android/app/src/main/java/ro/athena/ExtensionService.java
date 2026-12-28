package ro.athena;

import android.app.Service;
import android.content.Intent;
import android.os.Binder;
import android.os.IBinder;
import android.os.Parcel;
import android.os.ParcelFileDescriptor;
import android.os.Process;

import java.util.concurrent.atomic.AtomicBoolean;

// One page of an extension, in a process that Android isolates: it has a user of its own without any permission, no files, no
// network and no other app to reach. It is given one end of a pair of sockets (see ExtensionHost), runs the extension over it,
// and ends when the other end is closed. Each page that is open has its own.
public final class ExtensionService extends Service {
    static { System.loadLibrary("athena_android"); }

    private final AtomicBoolean given = new AtomicBoolean();

    /** Implemented in Rust (java.rs): speaks over `line`, which it closes, until the other side does. */
    private static native void serve(int line);

    @Override
    public IBinder onBind(Intent intent) {
        // Without its own user it would run the extension as Athena itself.
        if (!Process.isIsolated()) return null;
        int athena = getApplicationInfo().uid;
        return new Binder() {
            @Override
            protected boolean onTransact(int code, Parcel data, Parcel reply, int flags) {
                if (code != FIRST_CALL_TRANSACTION || Binder.getCallingUid() != athena || !given.compareAndSet(false, true)) {
                    return false;
                }
                int line = ParcelFileDescriptor.CREATOR.createFromParcel(data).detachFd();
                new Thread(() -> {
                    serve(line);
                    Process.killProcess(Process.myPid());
                }, "extension").start();
                return true;
            }
        };
    }

    @Override
    public boolean onUnbind(Intent intent) {
        Process.killProcess(Process.myPid());
        return false;
    }
}
