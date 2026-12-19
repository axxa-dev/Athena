package ro.athena.probe;

import android.app.Activity;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.ServiceConnection;
import android.os.IBinder;
import android.os.Parcel;
import android.util.Log;
import android.widget.TextView;

// Binds to Athena's broker service, asks the one question and shows the answer on the screen and in the log under
// "AthenaProbe". It says nothing about itself: the service learns who is calling from the system.
public class ProbeActivity extends Activity {
    private static final String TAG = "AthenaProbe";
    private static final String DESCRIPTOR = "ro.athena.Broker";

    private TextView view;

    private final ServiceConnection connection = new ServiceConnection() {
        @Override
        public void onServiceConnected(ComponentName name, IBinder service) {
            Parcel data = Parcel.obtain();
            Parcel reply = Parcel.obtain();
            try {
                data.writeInterfaceToken(DESCRIPTOR);
                android.os.ResultReceiver receiver = new android.os.ResultReceiver(new android.os.Handler(getMainLooper())) {
                    @Override protected void onReceiveResult(int status, android.os.Bundle ignored) {
                        if (!isDestroyed() && !isFinishing()) show(status < 0 ? "request unavailable" : "answer=" + status);
                    }
                };
                receiver.writeToParcel(data, 0);
                if (!service.transact(IBinder.FIRST_CALL_TRANSACTION + 1, data, reply, 0)) {
                    show("permission request not supported");
                    return;
                }
                reply.readException();
                show("waiting for approval");
            } catch (Exception e) {
                show("failed: " + e);
            } finally {
                data.recycle();
                reply.recycle();
                unbindService(this);
            }
        }

        @Override
        public void onServiceDisconnected(ComponentName name) {
        }
    };

    private void show(String words) {
        Log.i(TAG, words);
        view.setText(words);
    }

    @Override
    protected void onCreate(android.os.Bundle state) {
        super.onCreate(state);
        view = new TextView(this);
        view.setTextSize(28);
        view.setPadding(48, 200, 48, 48);
        setContentView(view);
        view.setText("asking");
        Intent intent = new Intent().setComponent(new ComponentName("ro.athena", "ro.athena.BrokerService"));
        if (!bindService(intent, connection, Context.BIND_AUTO_CREATE)) {
            show("failed: the service could not be bound");
        }
    }
}
