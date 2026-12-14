package ro.athena.clientstellar;

import android.app.Activity;
import android.content.Intent;
import android.os.Bundle;
import android.os.IBinder;
import android.os.Parcel;
import android.widget.ScrollView;
import android.widget.TextView;

import java.io.BufferedReader;
import java.io.File;
import java.io.FileWriter;
import java.io.IOException;
import java.io.InputStreamReader;

import roro.stellar.Stellar;
import roro.stellar.StellarBinderWrapper;

// A plain user of the Stellar API. An adb `am start --es step <name>` runs one step; what each step sees is appended to
// files/result.txt (and shown), because this phone shows nothing in logcat. Steps: status, request, exec, wrap.
public class MainActivity extends Activity {
    private TextView view;
    private File result;

    private final Stellar.OnBinderReceivedListener received = () -> note("binder received");
    private final Stellar.OnBinderDeadListener dead = () -> note("binder dead");
    private final Stellar.OnRequestPermissionResultListener answered = (code, allowed, onetime) ->
            note("permission result code=" + code + " allowed=" + allowed + " onetime=" + onetime);

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        view = new TextView(this);
        view.setTextSize(14);
        view.setPadding(24, 24, 24, 24);
        ScrollView scroll = new ScrollView(this);
        scroll.addView(view);
        setContentView(scroll);
        result = new File(getFilesDir(), "result.txt");
        Stellar.INSTANCE.addBinderReceivedListenerSticky(received, null);
        Stellar.INSTANCE.addBinderDeadListener(dead, null);
        Stellar.INSTANCE.addRequestPermissionResultListener(answered, null);
        step(getIntent());
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        step(intent);
    }

    @Override
    protected void onDestroy() {
        Stellar.INSTANCE.removeBinderReceivedListener(received);
        Stellar.INSTANCE.removeBinderDeadListener(dead);
        Stellar.INSTANCE.removeRequestPermissionResultListener(answered);
        super.onDestroy();
    }

    private void note(String line) {
        runOnUiThread(() -> view.append(line + "\n"));
        try (FileWriter out = new FileWriter(result, true)) {
            out.write(line + "\n");
        } catch (IOException e) {
            // Nowhere else to say it.
        }
    }

    private void step(Intent intent) {
        String name = intent == null ? null : intent.getStringExtra("step");
        if (name == null) {
            return;
        }
        new Thread(() -> {
            try {
                switch (name) {
                    case "status" -> status();
                    case "request" -> {
                        note("request: asking");
                        Stellar.INSTANCE.requestPermission("stellar", 7);
                    }
                    case "exec" -> exec(intent.getStringExtra("cmd"));
                    case "wrap" -> wrap();
                    case "drop" -> {
                        // Lets go of whatever service this process holds, so that the next one offered is taken: another
                        // Stellar-compatible service on the phone may have offered its own first.
                        Stellar.INSTANCE.onBinderReceived(null, null);
                        note("drop: ping=" + Stellar.INSTANCE.pingBinder());
                    }
                    default -> note("no step " + name);
                }
            } catch (Throwable error) {
                note(name + " failed: " + error);
            }
        }, "step-" + name).start();
    }

    private void status() {
        note("status: ping=" + Stellar.INSTANCE.pingBinder());
        if (!Stellar.INSTANCE.pingBinder()) {
            return;
        }
        note("status: version=" + Stellar.INSTANCE.getVersion() + " uid=" + Stellar.INSTANCE.getUid()
                + " granted=" + Stellar.INSTANCE.checkSelfPermission("stellar"));
    }

    private void exec(String command) throws Exception {
        Process process = Stellar.INSTANCE.newProcess(new String[] {"sh", "-c", command == null ? "id" : command}, null, null);
        try (BufferedReader out = new BufferedReader(new InputStreamReader(process.getInputStream()))) {
            String line;
            while ((line = out.readLine()) != null) {
                note("exec: " + line);
            }
        }
        note("exec: exit " + process.waitFor());
    }

    /** A call to a system service, made by this process through the Stellar process: ask the activity manager's Binder who it is. */
    private void wrap() throws Exception {
        IBinder service = Stellar.INSTANCE.getSystemService("activity");
        IBinder activity = new StellarBinderWrapper(service);
        Parcel data = Parcel.obtain();
        Parcel reply = Parcel.obtain();
        try {
            activity.transact(IBinder.INTERFACE_TRANSACTION, data, reply, 0);
            note("wrap: interface=" + reply.readString());
        } finally {
            data.recycle();
            reply.recycle();
        }
    }
}
