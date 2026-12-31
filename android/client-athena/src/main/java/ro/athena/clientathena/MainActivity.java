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
import ro.athena.api.AthenaConnections;

// A plain user of Athena's own API. An adb `am start --es step <name>` runs one step; what each step sees is appended to
// files/result.txt (and shown), because this phone shows nothing in logcat. Steps: status, listen, request, exec, service, brevent
// (Brevent's command intent, which Athena answers too, started for a result); and for a program of a paired device: devices, choose, open;
// and for one this app offers: offer, let, callers. `offer` answers each line with "phone heard: " and the line.
// `open` sends `cmd` to `service` on the first device chosen, ends its side, and notes the answer.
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
    private static final int CHOOSE = 10;

    @Override
    protected void onActivityResult(int request, int result, Intent data) {
        super.onActivityResult(request, result, data);
        if (request == CHOOSE) {
            note("choose: result=" + result + (data == null ? "" : " name=" + data.getStringExtra("name")
                    + " service=" + data.getStringExtra("service")));
        }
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
                    case "devices", "choose", "open", "offer", "let", "callers" -> runOnUiThread(() -> connections(name, intent));
                    default -> note("no step " + name);
                }
            } catch (Throwable error) {
                note(name + " failed: " + error);
            }
        }, "step-" + name).start();
    }

    private AthenaConnections connections;

    private void connections(String name, Intent intent) {
        if (connections != null) {
            connected(name, intent);
            return;
        }
        AthenaConnections.bind(this, new AthenaConnections.Listener() {
            @Override
            public void ready(AthenaConnections athena) {
                connections = athena;
                connected(name, intent);
            }

            @Override
            public void gone(String why) {
                connections = null;
                note("connections: gone: " + why);
            }
        });
    }

    private void connected(String name, Intent intent) {
        AthenaConnections athena = connections;
        String service = intent.getStringExtra("service") == null ? "notes" : intent.getStringExtra("service");
        String sent = intent.getStringExtra("cmd") == null ? "hello" : intent.getStringExtra("cmd");
        new Thread(() -> {
            try {
                if (name.equals("choose")) {
                    startIntentSenderForResult(athena.choose(service).getIntentSender(), CHOOSE, null, 0, 0, 0);
                    return;
                }
                if (name.equals("let")) {
                    startIntentSenderForResult(athena.chooseCaller(service).getIntentSender(), CHOOSE, null, 0, 0, 0);
                    return;
                }
                if (name.equals("offer")) {
                    athena.offer(service, (stream, caller) -> {
                        try (stream) {
                            note("offer: reached by=" + caller.name + " key=" + caller.key);
                            java.io.BufferedReader lines = new BufferedReader(new InputStreamReader(stream.input()));
                            for (String line; (line = lines.readLine()) != null; ) {
                                stream.output().write(("phone heard: " + line + "\n")
                                        .getBytes(java.nio.charset.StandardCharsets.UTF_8));
                            }
                        } finally {
                            note("offer: ended");
                        }
                    });
                    note("offer: offered reachable=" + athena.reachable());
                    return;
                }
                if (name.equals("callers")) {
                    for (AthenaConnections.Device device : athena.callers()) {
                        note("callers: name=" + device.name + " service=" + device.service);
                    }
                    note("callers: count=" + athena.callers().size() + " everywhere=" + athena.everywhere(service)
                            + " any=" + athena.anyCaller());
                    return;
                }
                java.util.List<AthenaConnections.Device> devices = athena.devices();
                for (AthenaConnections.Device device : devices) {
                    note("devices: name=" + device.name + " service=" + device.service);
                }
                if (name.equals("devices")) {
                    note("devices: count=" + devices.size());
                    return;
                }
                String key = devices.isEmpty() ? "00".repeat(32) : devices.get(0).key;
                try (AthenaConnections.Stream stream = athena.open(key, service)) {
                    note("open: opened");
                    stream.output().write((sent + "\n").getBytes(java.nio.charset.StandardCharsets.UTF_8));
                    if (!intent.getBooleanExtra("stay", false)) {
                        stream.endOutput();
                    }
                    byte[] part = new byte[4096];
                    for (int count; (count = stream.input().read(part)) > 0; ) {
                        note("open: read=" + new String(part, 0, count, java.nio.charset.StandardCharsets.UTF_8).trim());
                    }
                    note("open: ended");
                }
            } catch (AthenaConnections.Refused refused) {
                note("open: refused why=" + refused.why + " words=" + refused.getMessage());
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
