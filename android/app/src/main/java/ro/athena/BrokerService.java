package ro.athena;

import android.app.Service;
import android.content.Intent;
import android.os.Binder;
import android.os.IBinder;
import android.os.Parcel;

// The caller's identity always comes from the Binder transaction, never the supplied callback.
public class BrokerService extends Service {
    /** Legacy synchronous access check. Only 1 means authorized. */
    public static final int TRANSACTION_ASK = IBinder.FIRST_CALL_TRANSACTION;
    /** Nonblocking permission request. The only final negative result is an explicit Deny. */
    public static final int TRANSACTION_REQUEST = IBinder.FIRST_CALL_TRANSACTION + 1;
    public static final String DESCRIPTOR = "ro.athena.Broker";

    static {
        System.loadLibrary("athena_android");
    }

    /** Rust queues an unanswered request and returns 1 only for a valid current grant. */
    private static native int decide(int user, String packageName, String certificate, String filesDirectory);

    private final Binder broker = new Binder() {
        @Override
        protected boolean onTransact(int code, Parcel data, Parcel reply, int flags) {
            if (code == TRANSACTION_REQUEST) {
                data.enforceInterface(DESCRIPTOR);
                android.os.ResultReceiver result = android.os.ResultReceiver.CREATOR.createFromParcel(data);
                int uid = Binder.getCallingUid();
                request(BrokerService.this, uid, status -> result.send(status, null));
                reply.writeNoException();
                return true;
            }
            if (code != TRANSACTION_ASK) {
                return false;
            }
            int answer = 0;
            try {
                data.enforceInterface(DESCRIPTOR);
                answer = ask(BrokerService.this, Binder.getCallingUid());
            } catch (RuntimeException e) {
                answer = 0;
            }
            reply.writeNoException();
            reply.writeInt(answer);
            return true;
        }
    };

    static void request(android.content.Context context, int uid, java.util.function.IntConsumer result) {
        Callers.Caller caller = Callers.of(context, uid);
        if (caller == null) { result.accept(-1); return; }
        PermissionPanel.awaitAnswer(context, caller, result);
    }

    private static int ask(android.content.Context context, int uid) {
        Callers.Caller caller = Callers.of(context, uid);
        if (caller == null) {
            return 0;
        }
        return ask(context, caller);
    }

    static int ask(android.content.Context context, Callers.Caller caller) {
        int answer = decide(caller.user, caller.packageName, caller.certificate, context.getFilesDir().getAbsolutePath());
        if (answer != 1) {
            // Pending: the user has not answered yet.
            PermissionPanel.request(context, caller, true);
        }
        return answer;
    }

    @Override
    public IBinder onBind(Intent intent) {
        return broker;
    }
}
