package ro.athena;

import android.content.ContentProvider;
import android.content.ContentValues;
import android.database.Cursor;
import android.net.Uri;
import android.os.Bundle;
import android.os.IBinder;

// Where an app gets Athena's own API (`ro.athena.api.IAthenaService`): `call("service")` answers with its Binder under "service",
// or with "error" saying why there is none. Exported to every app on purpose: the Binder decides nothing by being held. Every call
// on it is judged by the privileged process from the uid the kernel gives, against what the person allowed in Athena.
public class ApiProvider extends ContentProvider {
    public static final String METHOD_SERVICE = "service";
    public static final String EXTRA_SERVICE = "service";
    public static final String EXTRA_ERROR = "error";
    /** How long a call waits for a privileged process that is still reaching this app. */
    private static final long WAIT_MS = 5_000;

    @Override
    public boolean onCreate() {
        return true;
    }

    @Override
    public Bundle call(String method, String arg, Bundle extras) {
        if (!METHOD_SERVICE.equals(method)) {
            return null;
        }
        Bundle reply = new Bundle();
        IBinder service = ManagerLink.apiService(WAIT_MS);
        if (service == null) {
            reply.putString(EXTRA_ERROR, "Athena's privileged service is not running: start it in Athena");
        } else {
            reply.putBinder(EXTRA_SERVICE, service);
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
