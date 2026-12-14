package ro.athena.clientshizuku;

import android.app.Activity;
import android.content.Intent;
import android.content.pm.PackageManager;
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
import java.lang.reflect.Method;

import rikka.shizuku.Shizuku;
import rikka.shizuku.ShizukuBinderWrapper;
import rikka.shizuku.SystemServiceHelper;

// A plain user of the Shizuku API. An adb `am start --es step <name>` runs one step; what each step sees is appended to
// files/result.txt (and shown), because this phone shows nothing in logcat. Steps: status, request, exec, wrap.
public class MainActivity extends Activity {
    private TextView view;
    private File result;

    private final Shizuku.OnBinderReceivedListener received = () -> note("binder received");
    private final Shizuku.OnBinderDeadListener dead = () -> note("binder dead");
    private final Shizuku.OnRequestPermissionResultListener answered = (code, grant) ->
            note("permission result code=" + code + " granted=" + (grant == PackageManager.PERMISSION_GRANTED));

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
        Shizuku.addBinderReceivedListenerSticky(received);
        Shizuku.addBinderDeadListener(dead);
        Shizuku.addRequestPermissionResultListener(answered);
        step(getIntent());
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        step(intent);
    }

    @Override
    protected void onDestroy() {
        Shizuku.removeBinderReceivedListener(received);
        Shizuku.removeBinderDeadListener(dead);
        Shizuku.removeRequestPermissionResultListener(answered);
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
        // Not on the main thread: the steps wait for processes and for answers.
        new Thread(() -> {
            try {
                switch (name) {
                    case "status" -> status();
                    case "request" -> {
                        note("request: asking");
                        Shizuku.requestPermission(7);
                    }
                    case "exec" -> exec(intent.getStringExtra("cmd"));
                    case "wrap" -> wrap();
                    default -> note("no step " + name);
                }
            } catch (Throwable error) {
                note(name + " failed: " + error);
            }
        }, "step-" + name).start();
    }

    private void status() {
        note("status: ping=" + Shizuku.pingBinder());
        if (!Shizuku.pingBinder()) {
            return;
        }
        note("status: version=" + Shizuku.getVersion() + " uid=" + Shizuku.getUid()
                + " granted=" + (Shizuku.checkSelfPermission() == PackageManager.PERMISSION_GRANTED));
    }

    /** `Shizuku.newProcess` is hidden from the API's surface in recent versions; apps reach it by reflection. */
    private void exec(String command) throws Exception {
        Method newProcess = Shizuku.class.getDeclaredMethod("newProcess", String[].class, String[].class, String.class);
        newProcess.setAccessible(true);
        Process process = (Process) newProcess.invoke(null, new String[] {"sh", "-c", command == null ? "id" : command}, null, null);
        try (BufferedReader out = new BufferedReader(new InputStreamReader(process.getInputStream()))) {
            String line;
            while ((line = out.readLine()) != null) {
                note("exec: " + line);
            }
        }
        note("exec: exit " + process.waitFor());
    }

    /** A call to a system service, made by this process through the Shizuku process: ask the activity manager's Binder who it is. */
    private void wrap() throws Exception {
        IBinder activity = new ShizukuBinderWrapper(SystemServiceHelper.getSystemService("activity"));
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
