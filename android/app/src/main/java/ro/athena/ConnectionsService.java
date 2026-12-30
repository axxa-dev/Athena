package ro.athena;

import android.app.PendingIntent;
import android.app.Service;
import android.content.Intent;
import android.net.Uri;
import android.os.Binder;
import android.os.Bundle;
import android.os.IBinder;
import android.os.ParcelFileDescriptor;
import android.os.RemoteException;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.IOException;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;
import java.util.concurrent.RejectedExecutionException;
import java.util.concurrent.SynchronousQueue;
import java.util.concurrent.ThreadPoolExecutor;
import java.util.concurrent.TimeUnit;

import ro.athena.api.IAthenaConnection;
import ro.athena.api.IAthenaConnections;

// Programs on the paired devices, for the apps of this phone. Any app may bind; who it is comes from the Binder transaction, and
// it may open only what the person chose for it (`ChooseDeviceActivity`). While an app is bound, Android keeps this process.
public class ConnectionsService extends Service {
    static {
        System.loadLibrary("athena_android");
    }

    private static native String devices(int user, String packageName, String certificate, String files);

    /** Takes the descriptor `local` whatever the answer: empty when the stream is open, else the reason's number and its words. */
    private static native String open(int user, String packageName, String certificate, String device, String service,
            String files, int local);

    /** A question an app may put to the person, by the random name its intent has. */
    record Question(Callers.Caller caller, String service) {
    }

    private static final int MOST_QUESTIONS = 64;
    private static final Map<String, Question> questions = new LinkedHashMap<>();

    /** Reaching a device takes long, and one app that waits must not keep another from being answered. */
    private static final ThreadPoolExecutor opening = new ThreadPoolExecutor(0, 16, 10, TimeUnit.SECONDS,
            new SynchronousQueue<>(), work -> new Thread(work, "athena-open"));

    /** The question of that name, taken: it is asked once. */
    static Question take(String name) {
        synchronized (questions) {
            return questions.remove(name);
        }
    }

    private final IAthenaConnections.Stub connections = new IAthenaConnections.Stub() {
        @Override
        public int version() {
            return ro.athena.api.AthenaConnections.VERSION;
        }

        @Override
        public List<Bundle> devices() {
            List<Bundle> devices = new ArrayList<>();
            Callers.Caller caller = Callers.of(ConnectionsService.this, Binder.getCallingUid());
            if (caller == null) {
                return devices;
            }
            try {
                JSONArray rows = new JSONArray(ConnectionsService.devices(caller.user, caller.packageName,
                        caller.certificate, files()));
                for (int i = 0; i < rows.length(); i++) {
                    JSONObject row = rows.getJSONObject(i);
                    Bundle device = new Bundle();
                    for (String name : new String[] {"device", "name", "service"}) {
                        device.putString(name, row.getString(name));
                    }
                    devices.add(device);
                }
            } catch (JSONException impossible) {
                throw new IllegalStateException(impossible);
            }
            return devices;
        }

        @Override
        public PendingIntent choose(String service) {
            Callers.Caller caller = Callers.of(ConnectionsService.this, Binder.getCallingUid());
            if (caller == null || service == null || ChooseDeviceActivity.rows(ConnectionsService.this, service) == null) {
                return null;
            }
            String name = UUID.randomUUID().toString();
            synchronized (questions) {
                while (questions.size() >= MOST_QUESTIONS) {
                    questions.remove(questions.keySet().iterator().next());
                }
                questions.put(name, new Question(caller, service));
            }
            Intent ask = new Intent(ConnectionsService.this, ChooseDeviceActivity.class)
                    .setData(Uri.fromParts("choose", name, null));
            // Athena's own pending intent, made for whoever called.
            long identity = Binder.clearCallingIdentity();
            try {
                return PendingIntent.getActivity(ConnectionsService.this, 0, ask,
                        PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_ONE_SHOT);
            } finally {
                Binder.restoreCallingIdentity(identity);
            }
        }

        @Override
        public void open(String device, String service, IAthenaConnection answer) {
            if (answer == null) {
                return;
            }
            Callers.Caller caller = Callers.of(ConnectionsService.this, Binder.getCallingUid());
            if (caller == null || device == null || service == null) {
                refuse(answer, REFUSED_OTHER, "Athena cannot tell which app asks, or for what");
                return;
            }
            try {
                opening.execute(() -> ConnectionsService.this.open(caller, device, service, answer));
            } catch (RejectedExecutionException full) {
                refuse(answer, REFUSED_OTHER, "Too many connections are being opened at once");
            }
        }
    };

    private String files() {
        return getFilesDir().getAbsolutePath();
    }

    private void open(Callers.Caller caller, String device, String service, IAthenaConnection answer) {
        ParcelFileDescriptor[] ends;
        try {
            ends = ParcelFileDescriptor.createSocketPair();
        } catch (IOException e) {
            refuse(answer, IAthenaConnections.REFUSED_OTHER, "No socket could be opened");
            return;
        }
        // Closed here in the end: the app has its own copy by then, and one that died leaves nothing open.
        try (ParcelFileDescriptor theirs = ends[1]) {
            String refused = open(caller.user, caller.packageName, caller.certificate, device, service, files(),
                    ends[0].detachFd());
            if (refused.isEmpty()) {
                answer.opened(theirs);
                return;
            }
            int space = refused.indexOf(' ');
            refuse(answer, Integer.parseInt(refused.substring(0, space)), refused.substring(space + 1));
        } catch (RemoteException | IOException gone) {
            // Nobody is there to be told.
        }
    }

    private static void refuse(IAthenaConnection answer, int why, String words) {
        try {
            answer.refused(why, words);
        } catch (RemoteException gone) {
            // Nobody is there to be told.
        }
    }

    @Override
    public IBinder onBind(Intent intent) {
        return connections;
    }
}
