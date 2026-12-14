package ro.athena;

import android.app.Service;
import android.content.Intent;
import android.os.Binder;
import android.os.IBinder;
import android.os.Parcel;

// The door an app on this phone knocks on. It does one thing: say who is calling, as the system knows it, and ask Rust whether
// that caller may use the privileged service. No decision is made here, and nothing the caller sends is read: the caller's
// identity comes from the Binder transaction (the uid the kernel attached), see Callers.
public class BrokerService extends Service {
    /** The one question: "may I?". The answer is an int, 1 for yes; anything else, including an error, is no. */
    public static final int TRANSACTION_ASK = IBinder.FIRST_CALL_TRANSACTION;
    public static final String DESCRIPTOR = "ro.athena.Broker";

    static {
        System.loadLibrary("athena_android");
    }

    /** Implemented in Rust (java.rs): 1 when the app may call, 0 when it may not; a refused app is left for a person to answer. */
    private static native int decide(int user, String packageName, String certificate, String filesDirectory);

    private final Binder broker = new Binder() {
        @Override
        protected boolean onTransact(int code, Parcel data, Parcel reply, int flags) {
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

    /**
     * Whether the app with `uid` may use the privileged service now: 1 for yes. A refused app is left for a person, and the question
     * is put in front of them now. Also asked by the doors of other APIs the Athena app answers itself (BreventCommandActivity).
     */
    static int ask(android.content.Context context, int uid) {
        Callers.Caller caller = Callers.of(context, uid);
        if (caller == null) {
            return 0;
        }
        int answer = decide(caller.user, caller.packageName, caller.certificate, context.getFilesDir().getAbsolutePath());
        if (answer != 1) {
            // Refused and left for a person: the question is put in front of them now.
            PermissionPanel.request(context, caller, true);
        }
        return answer;
    }

    @Override
    public IBinder onBind(Intent intent) {
        return broker;
    }
}
