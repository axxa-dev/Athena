package ro.athena;

import android.app.Activity;
import android.content.Intent;
import android.os.Build;
import android.os.Bundle;
import android.widget.ScrollView;
import android.widget.TextView;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.util.concurrent.ExecutionException;
import java.util.concurrent.FutureTask;

import ro.athena.api.IAthenaProcess;

// Brevent's command API, answered by Athena for the apps written for it (https://github.com/brevent/Brevent/wiki, "Exec Command via
// Brevent"): an app starts an activity with the action and the command as an extra, and the command runs with the privileged
// service's rights, in `sh`, its output shown. Here it is judged as everything else in Athena: by who started it, as the system
// says (never what the intent claims), and only while the person allows that app. An app started for a result gets the output and
// the exit code back as well.
public class BreventCommandActivity extends Activity {
    public static final String ACTION = "me.piebridge.brevent.intent.action.COMMAND";
    public static final String EXTRA_COMMAND = "me.piebridge.brevent.intent.extra.COMMAND";
    /** What an app that asked for a result reads back: the output, and the exit code (-1 when it did not run). */
    public static final String EXTRA_OUTPUT = "ro.athena.extra.OUTPUT";
    public static final String EXTRA_EXIT = "ro.athena.extra.EXIT";
    /** The longest output kept. */
    private static final int MAX_OUTPUT = 256 * 1024;

    private TextView view;
    private java.util.function.IntConsumer pending;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        view = new TextView(this);
        view.setTextSize(13);
        view.setPadding(32, 32, 32, 32);
        view.setTextIsSelectable(true);
        ScrollView scroll = new ScrollView(this);
        scroll.addView(view);
        setContentView(scroll);
        String command = getIntent() == null ? null : getIntent().getStringExtra(EXTRA_COMMAND);
        int uid = caller();
        if (command == null || command.trim().isEmpty()) {
            done(Words.of(this, "No command was given."), -1);
            return;
        }
        if (uid < 0) {
            done(Words.of(this, "Athena cannot tell which app asked, so it runs nothing."), -1);
            return;
        }
        view.setText("$ " + command + "\n");
        view.append(Words.of(this, "Waiting for approval…") + "\n");
        pending = result -> {
            if (isFinishing() || isDestroyed() || pending == null) return;
            pending = null;
            if (result != 1) {
                done(result == 0 ? Words.of(this, "Access denied by the user.")
                        : Words.of(this, "Permission request unavailable."), -1);
                return;
            }
            // The server rechecks the caller's live grant immediately before execution.
            view.setText("$ " + command + "\n");
            new Thread(() -> run(uid, command), "athena-brevent").start();
        };
        BrokerService.request(this, uid, pending);
    }

    @Override protected void onDestroy() {
        if (pending != null) PermissionPanel.stopWaiting(pending);
        pending = null;
        super.onDestroy();
    }

    /** The uid of the app that started this, as the system says; -1 when it does not. */
    private int caller() {
        if (Build.VERSION.SDK_INT >= 34) {
            int uid = getLaunchedFromUid();
            if (uid >= 0 && uid != android.os.Process.myUid()) {
                return uid;
            }
        }
        // Before Android 14 only an activity started for a result knows who started it.
        if (getCallingActivity() != null) {
            try {
                return getPackageManager().getPackageUid(getCallingActivity().getPackageName(), 0);
            } catch (android.content.pm.PackageManager.NameNotFoundException e) {
                return -1;
            }
        }
        return -1;
    }

    private void run(int uid, String command) {
        try {
            IAthenaProcess process = ManagerLink.execFor(uid, new String[] {"sh", "-c", command});
            String output;
            try (InputStream out = new android.os.ParcelFileDescriptor.AutoCloseInputStream(process.output());
                 InputStream err = new android.os.ParcelFileDescriptor.AutoCloseInputStream(process.error())) {
                process.input().close();
                output = readOutput(out, err);
            }
            int code = process.waitFor();
            runOnUiThread(() -> done(output, code));
        } catch (Exception error) {
            String words = error.getMessage() == null ? error.toString() : error.getMessage();
            runOnUiThread(() -> done(words, -1));
        }
    }

    /** Drain both pipes even after reaching the shared limit: a blocked writer cannot close its other pipe. */
    static String readOutput(InputStream out, InputStream err) throws IOException, InterruptedException, ExecutionException {
        FutureTask<byte[]> errors = new FutureTask<>(() -> read(err));
        new Thread(errors, "athena-brevent-stderr").start();
        byte[] stdout = read(out);
        byte[] stderr = errors.get();
        return new String(stdout, StandardCharsets.UTF_8)
                + new String(stderr, 0, Math.min(stderr.length, MAX_OUTPUT - stdout.length), StandardCharsets.UTF_8);
    }

    private static byte[] read(InputStream from) throws IOException {
        ByteArrayOutputStream kept = new ByteArrayOutputStream();
        byte[] buffer = new byte[8192];
        int count;
        while ((count = from.read(buffer)) >= 0) {
            if (kept.size() < MAX_OUTPUT) {
                kept.write(buffer, 0, Math.min(count, MAX_OUTPUT - kept.size()));
            }
        }
        return kept.toByteArray();
    }

    private void done(String output, int code) {
        view.append(output + (output.endsWith("\n") || output.isEmpty() ? "" : "\n") + "exit " + code + "\n");
        setResult(code == 0 ? RESULT_OK : RESULT_CANCELED,
                new Intent().putExtra(EXTRA_OUTPUT, output).putExtra(EXTRA_EXIT, code));
    }
}
