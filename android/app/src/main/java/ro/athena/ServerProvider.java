package ro.athena;

import android.content.ContentProvider;
import android.content.ContentValues;
import android.database.Cursor;
import android.net.Uri;
import android.os.Binder;
import android.os.Bundle;
import android.os.Process;

import ro.athena.server.BinderContainer;

// How the privileged process finds this app, the way it finds a client of the Shizuku or Stellar API: by a call to a provider.
// The system lets only a caller with INTERACT_ACROSS_USERS_FULL in (the shell and root have it), and the check below refuses
// every other uid again, because the Binder this hands to ManagerLink becomes the authority over the permissions.
public class ServerProvider extends ContentProvider {
    public static final String METHOD_SEND_BINDER = "sendBinder";
    /** A user service process (see ro.athena.server.UserServices) asks for the privileged process, to give its service back. */
    public static final String METHOD_SEND_USER_SERVICE = "sendUserService";
    public static final String EXTRA_BINDER = BinderContainer.EXTRA;

    @Override
    public boolean onCreate() {
        // A provider is made whenever the process starts, whatever started it: the one place that sees a process come back
        // without the window. Done once the process has finished starting.
        android.content.Context context = getContext();
        if (context != null) {
            new android.os.Handler(android.os.Looper.getMainLooper()).post(() -> HostService.bringBack(context));
        }
        return true;
    }

    @Override
    public Bundle call(String method, String arg, Bundle extras) {
        int caller = Binder.getCallingUid();
        if (caller != Process.SHELL_UID && caller != Process.ROOT_UID && caller != Process.myUid()) {
            return null;
        }
        if (extras == null) {
            return null;
        }
        if (METHOD_SEND_USER_SERVICE.equals(method)) {
            // The shell or root only (checked above), the same rights as the privileged process itself: it is given that process.
            Bundle reply = new Bundle();
            android.os.IBinder server = ManagerLink.serverBinder(5_000);
            if (server == null) {
                reply.putString("error", "the privileged process has not reached Athena");
            } else {
                reply.putParcelable(EXTRA_BINDER, new BinderContainer(server));
            }
            return reply;
        }
        if (!METHOD_SEND_BINDER.equals(method)) {
            return null;
        }
        extras.setClassLoader(BinderContainer.class.getClassLoader());
        BinderContainer container = extras.getParcelable(EXTRA_BINDER);
        if (container == null || container.binder == null || getContext() == null) {
            return null;
        }
        String error = ManagerLink.connect(getContext(), container.binder);
        Bundle reply = new Bundle();
        if (error != null) {
            reply.putString("error", error);
        }
        return reply;
    }

    @Override
    public Cursor query(Uri uri, String[] projection, String selection, String[] selectionArgs, String sortOrder) {
        return null;
    }

    @Override
    public String getType(Uri uri) {
        return null;
    }

    @Override
    public Uri insert(Uri uri, ContentValues values) {
        return null;
    }

    @Override
    public int delete(Uri uri, String selection, String[] selectionArgs) {
        return 0;
    }

    @Override
    public int update(Uri uri, ContentValues values, String selection, String[] selectionArgs) {
        return 0;
    }
}
