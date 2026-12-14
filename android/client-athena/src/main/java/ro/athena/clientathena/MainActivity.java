package ro.athena.clientathena;

import android.app.Activity;
import android.content.ComponentName;
import android.content.ServiceConnection;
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

import ro.athena.api.Athena;

// A plain user of Athena's own API. An adb `am start --es step <name>` runs one step; what each step sees is appended to
// files/result.txt (and shown), because this phone shows nothing in logcat. Steps: status, listen, request, exec, service, brevent
// (Brevent's command intent, which Athena answers too, started for a result).
public class MainActivity extends Activity {
    private TextView view;
    private File result;
    private Athena athena;
    private Athena.Binding binding;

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
        step(getIntent());
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        step(intent);
    }

    private static final int BREVENT = 9;

    @Override
    protected void onActivityResult(int request, int result, Intent data) {
        super.onActivityResult(request, result, data);
        if (request == BREVENT) {
            note("brevent: result=" + result + " exit=" + (data == null ? "none" : data.getIntExtra("ro.athena.extra.EXIT", -9))
                    + " output=" + (data == null ? "" : String.valueOf(data.getStringExtra("ro.athena.extra.OUTPUT")).trim()));
        }
    }

    private void note(String line) {
        runOnUiThread(() -> view.append(line + "\n"));
        try (FileWriter out = new FileWriter(result, true)) {
            out.write(line + "\n");
        } catch (IOException e) {
            // Nowhere else to say it.
        }
    }

    private synchronized Athena athena() {
        if (athena == null) {
            athena = Athena.connect(this);
        }
        return athena;
    }

    private void step(Intent intent) {
        String name = intent == null ? null : intent.getStringExtra("step");
        if (name == null) {
            return;
        }
        new Thread(() -> {
            try {
                switch (name) {
                    case "status" -> {
                        Bundle about = athena().describe();
                        note("status: version=" + about.getInt("version") + " uid=" + about.getInt("uid")
                                + " selinux=" + about.getString("selinux") + " standing=" + athena().standing());
                    }
                    case "listen" -> {
                        athena().listen(new Athena.Listener() {
                            @Override
                            public void standing(long until) {
                                note("listen: standing=" + until);
                            }

                            @Override
                            public void answered(int code, boolean allowed) {
                                note("listen: answered code=" + code + " allowed=" + allowed);
                            }
                        });
                        note("listen: attached");
                    }
                    case "request" -> {
                        athena().request(7);
                        note("request: asked");
                    }
                    case "bind" -> bind();
                    case "unbind" -> unbind();
                    case "exec" -> exec(intent.getStringExtra("cmd"));
                    case "brevent" -> runOnUiThread(() -> startActivityForResult(
                            new Intent("me.piebridge.brevent.intent.action.COMMAND")
                                    .putExtra("me.piebridge.brevent.intent.extra.COMMAND",
                                            intent.getStringExtra("cmd") == null ? "id" : intent.getStringExtra("cmd")),
                            BREVENT));
                    case "service" -> service();
                    default -> note("no step " + name);
                }
            } catch (Throwable error) {
                note(name + " failed: " + error);
            }
        }, "step-" + name).start();
    }

    private synchronized void bind() throws android.os.RemoteException {
        if (binding != null) throw new IllegalStateException("already bound");
        binding = athena().bindUserService(ProbeService.class, new ServiceConnection() {
            @Override public void onServiceConnected(ComponentName name, IBinder binder) {
                Parcel data = Parcel.obtain();
                Parcel reply = Parcel.obtain();
                try {
                    data.writeInterfaceToken(ProbeService.DESCRIPTOR);
                    if (!binder.transact(IBinder.FIRST_CALL_TRANSACTION, data, reply, 0)) {
                        throw new IllegalStateException("unhandled probe call");
                    }
                    reply.readException();
                    note("bind: worker uid=" + reply.readInt() + " owner=" + (reply.readInt() == android.os.Process.myUid()));
                    binder.linkToDeath(() -> note("bind: worker stopped"), 0);
                } catch (Exception e) {
                    note("bind failed: " + e.getClass().getSimpleName());
                } finally {
                    reply.recycle();
                    data.recycle();
                }
            }

            @Override public void onNullBinding(ComponentName name) { ended("not started"); }
            @Override public void onServiceDisconnected(ComponentName name) { ended("disconnected"); }
        });
    }

    private synchronized void ended(String state) {
        binding = null;
        note("bind: " + state);
    }

    private synchronized void unbind() throws android.os.RemoteException {
        if (binding == null) return;
        binding.close();
        binding = null;
        note("unbind: closed");
    }

    private void exec(String command) throws Exception {
        Process process = athena().exec("sh", "-c", command == null ? "id" : command);
        try (BufferedReader out = new BufferedReader(new InputStreamReader(process.getInputStream()))) {
            String line;
            while ((line = out.readLine()) != null) {
                note("exec: " + line);
            }
        }
        note("exec: exit " + process.waitFor());
    }

    /** A call to a system service made by the service: ask the activity manager's Binder who it is. */
    private void service() throws Exception {
        IBinder activity = athena().systemService("activity");
        Parcel data = Parcel.obtain();
        Parcel reply = Parcel.obtain();
        try {
            activity.transact(IBinder.INTERFACE_TRANSACTION, data, reply, 0);
            note("service: interface=" + reply.readString());
        } finally {
            data.recycle();
            reply.recycle();
        }
    }
}
