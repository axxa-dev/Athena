package ro.athena;

import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.ServiceConnection;
import android.os.IBinder;
import android.os.Parcel;
import android.os.ParcelFileDescriptor;

import java.io.IOException;
import java.util.HashMap;
import java.util.Map;

// Starts and ends the processes of extensions (ExtensionService). Whoever speaks with one has an end of a pair of sockets, so
// nothing has to be waited for here: what is sent before the process is there is read when it is.
final class ExtensionHost {
    private static final Map<Long, ServiceConnection> OPEN = new HashMap<>();

    private ExtensionHost() {
    }

    /** Starts the process of the page `id`. Returns the descriptor to speak with it over, which is the caller's to close. */
    static int start(Context context, long id) throws IOException {
        ParcelFileDescriptor[] pair = ParcelFileDescriptor.createSocketPair();
        ServiceConnection connection = new ServiceConnection() {
            @Override
            public void onServiceConnected(ComponentName name, IBinder service) {
                Parcel data = Parcel.obtain();
                try {
                    pair[1].writeToParcel(data, 0);
                    service.transact(IBinder.FIRST_CALL_TRANSACTION, data, null, IBinder.FLAG_ONEWAY);
                } catch (android.os.RemoteException e) {
                    // It is gone already. Closing this end says so.
                } finally {
                    data.recycle();
                    close(pair[1]);
                }
            }

            @Override
            public void onServiceDisconnected(ComponentName name) {
                // The system would start it again, with nothing to do.
                end(context, id);
            }

            @Override
            public void onNullBinding(ComponentName name) {
                close(pair[1]);
                end(context, id);
            }
        };
        synchronized (OPEN) {
            OPEN.put(id, connection);
        }
        Intent service = new Intent(context, ExtensionService.class);
        boolean bound = false;
        try {
            bound = context.bindIsolatedService(service, Context.BIND_AUTO_CREATE, "page" + id, context.getMainExecutor(), connection);
        } finally {
            if (!bound) {
                close(pair[0]);
                close(pair[1]);
                end(context, id);
            }
        }
        if (!bound) throw new IOException("the system does not start it");
        return pair[0].detachFd();
    }

    /** Ends the process of a page, if it has not ended. */
    static void end(Context context, long id) {
        ServiceConnection connection;
        synchronized (OPEN) {
            connection = OPEN.remove(id);
        }
        if (connection == null) return;
        try {
            context.unbindService(connection);
        } catch (IllegalArgumentException e) {
            // It was never bound.
        }
    }

    private static void close(ParcelFileDescriptor descriptor) {
        try {
            descriptor.close();
        } catch (IOException e) {
            // Nothing more can be done with it.
        }
    }
}
