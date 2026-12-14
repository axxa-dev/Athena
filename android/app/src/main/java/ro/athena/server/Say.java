package ro.athena.server;

import android.util.Log;

/** What the privileged process says about itself: to the system log and to its own output, which is where whoever started it reads. */
final class Say {
    private static final String TAG = "AthenaServer";

    private Say() {
    }

    static void warn(String text) {
        Log.w(TAG, text);
        System.out.println("warning: " + text);
    }

    static void fail(String text, Throwable error) {
        Log.e(TAG, text, error);
        System.out.println("error: " + text + ": " + error);
    }
}
