package ro.athena.api;

import android.app.PendingIntent;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.ServiceConnection;
import android.content.pm.PackageManager;
import android.os.Bundle;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.os.ParcelFileDescriptor;
import android.os.RemoteException;
import android.system.ErrnoException;
import android.system.Os;
import android.system.OsConstants;

import java.io.Closeable;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ExecutionException;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.TimeoutException;

/**
 * A program on another device of the person's, reached from this app as if it were on this phone. The two devices are paired in
 * Athena, the other one offers the program under a name, and here the person chooses which device this app may reach.
 *
 * <pre>
 * AthenaConnections.bind(this, new AthenaConnections.Listener() {
 *     public void ready(AthenaConnections athena) {
 *         if (athena.devices().isEmpty())                         // nothing chosen yet: the person chooses
 *             startIntentSenderForResult(athena.choose("notes").getIntentSender(), 1, null, 0, 0, 0);
 *     }
 *     public void gone(String why) { ... }
 * });
 * // Later, not on the main thread:
 * try (AthenaConnections.Stream stream = athena.open(device.key, device.service)) {
 *     stream.output().write(hello);
 *     stream.input().read(answer);
 * }
 * </pre>
 *
 * Streams live while this is bound. Close it when the app no longer needs them.
 */
public final class AthenaConnections implements Closeable {
    public static final int VERSION = 1;
    public static final String ACTION = "ro.athena.api.CONNECTIONS";
    private static final String MANAGER = "ro.athena";
    /** Longer than Athena itself waits for a device. */
    private static final long ANSWER_SECONDS = 90;

    /** Called on the main thread. */
    public interface Listener {
        void ready(AthenaConnections athena);

        /** There is no connection to Athena, or no more; {@code why} is for a log. Bind again to have another. */
        void gone(String why);
    }

    /** A service of a device that the person chose for this app. */
    public static final class Device {
        /** What names the device: its key. */
        public final String key;
        /** What the person calls it. */
        public final String name;
        public final String service;

        private Device(Bundle from) {
            key = from.getString("device");
            name = from.getString("name");
            service = from.getString("service");
        }
    }

    /** Why there is no stream; {@link #getMessage()} says it to a person. */
    public static final class Refused extends IOException {
        /** One of {@code IAthenaConnections.REFUSED_*}. */
        public final int why;

        private Refused(int why, String words) {
            super(words);
            this.why = why;
        }
    }

    /** Both directions of one connection to the program. */
    public static final class Stream implements Closeable {
        private final ParcelFileDescriptor socket;
        private final InputStream input;
        private final OutputStream output;

        private Stream(ParcelFileDescriptor socket) {
            this.socket = socket;
            input = new FileInputStream(socket.getFileDescriptor());
            output = new FileOutputStream(socket.getFileDescriptor());
        }

        public InputStream input() {
            return input;
        }

        public OutputStream output() {
            return output;
        }

        /** Says that nothing more is written; the answer can still be read. */
        public void endOutput() throws IOException {
            shut(OsConstants.SHUT_WR);
        }

        /** The socket itself, for a library that wants a descriptor. It stays this object's to close. */
        public ParcelFileDescriptor socket() {
            return socket;
        }

        private void shut(int how) throws IOException {
            try {
                Os.shutdown(socket.getFileDescriptor(), how);
            } catch (ErrnoException e) {
                throw new IOException(e);
            }
        }

        /** Also wakes a thread that is reading. */
        @Override
        public void close() throws IOException {
            if (!socket.getFileDescriptor().valid()) {
                return;
            }
            try {
                shut(OsConstants.SHUT_RDWR);
            } catch (IOException alreadyEnded) {
                // The other side was first.
            }
            socket.close();
        }
    }

    private final Context context;
    private final Listener listener;
    private final Handler main = new Handler(Looper.getMainLooper());
    private final ServiceConnection connection = new ServiceConnection() {
        @Override
        public void onServiceConnected(ComponentName name, IBinder binder) {
            IAthenaConnections given = IAthenaConnections.Stub.asInterface(binder);
            try {
                if (given.version() < VERSION) {
                    end("Athena is older than this app needs");
                    return;
                }
            } catch (RemoteException e) {
                end("Athena went away");
                return;
            }
            service = given;
            if (!closed) {
                listener.ready(AthenaConnections.this);
            }
        }

        @Override
        public void onServiceDisconnected(ComponentName name) {
            end("Athena went away");
        }

        @Override
        public void onBindingDied(ComponentName name) {
            end("Athena was updated or stopped");
        }

        @Override
        public void onNullBinding(ComponentName name) {
            end("This Athena has no connections for apps");
        }
    };
    private volatile IAthenaConnections service;
    private volatile boolean closed;

    private AthenaConnections(Context context, Listener listener) {
        this.context = context.getApplicationContext();
        this.listener = listener;
    }

    /** Asks for the connection to Athena; the listener hears how it went. */
    public static void bind(Context context, Listener listener) {
        bind(context, null, listener);
    }

    /**
     * The same, only with the Athena signed by this certificate (its raw SHA-256): without it any app that took Athena's package
     * name, where Athena is not installed, would be believed.
     */
    public static void bind(Context context, byte[] signingSha256, Listener listener) {
        AthenaConnections made = new AthenaConnections(context, listener);
        if (signingSha256 != null && !context.getPackageManager()
                .hasSigningCertificate(MANAGER, signingSha256, PackageManager.CERT_INPUT_SHA256)) {
            made.main.post(() -> made.end("Athena is not installed, or is not the one that was asked for"));
            return;
        }
        boolean found;
        try {
            found = made.context.bindService(new Intent(ACTION).setPackage(MANAGER), made.connection,
                    Context.BIND_AUTO_CREATE);
        } catch (SecurityException refused) {
            found = false;
        }
        if (!found) {
            made.main.post(() -> made.end("Athena is not installed, or has no connections for apps"));
        }
    }

    private void end(String why) {
        if (closed) {
            return;
        }
        close();
        listener.gone(why);
    }

    private IAthenaConnections service() {
        IAthenaConnections now = service;
        if (now == null) {
            throw new IllegalStateException("Not connected to Athena");
        }
        return now;
    }

    /** What the person chose for this app; empty until they do. */
    public List<Device> devices() {
        List<Device> devices = new ArrayList<>();
        try {
            for (Bundle device : service().devices()) {
                devices.add(new Device(device));
            }
        } catch (RemoteException e) {
            throw new IllegalStateException("Athena went away", e);
        }
        return devices;
    }

    /**
     * Has the person choose a device for {@code name}: start it with {@code startIntentSenderForResult} from a screen of this
     * app. On {@code RESULT_OK} the intent has the extras {@code device}, {@code name} and {@code service}.
     */
    public PendingIntent choose(String name) {
        PendingIntent asked;
        try {
            asked = service().choose(name);
        } catch (RemoteException e) {
            throw new IllegalStateException("Athena went away", e);
        }
        if (asked == null) {
            throw new IllegalArgumentException("Not a name a service can have: " + name);
        }
        return asked;
    }

    /** Opens a stream to the program. Waits for the device, half a minute at worst: never call it on the main thread. */
    public Stream open(String device, String name) throws IOException {
        if (Looper.getMainLooper().isCurrentThread()) {
            throw new IllegalStateException("This waits for another device: not on the main thread");
        }
        CompletableFuture<Stream> answer = new CompletableFuture<>();
        try {
            service().open(device, name, new IAthenaConnection.Stub() {
                @Override
                public void opened(ParcelFileDescriptor stream) {
                    Stream made = new Stream(stream);
                    if (!answer.complete(made)) {
                        try {
                            made.close();
                        } catch (IOException nobodyWaits) {
                            // It is let go either way.
                        }
                    }
                }

                @Override
                public void refused(int why, String words) {
                    answer.completeExceptionally(new Refused(why, words));
                }
            });
            return answer.get(ANSWER_SECONDS, TimeUnit.SECONDS);
        } catch (ExecutionException e) {
            throw e.getCause() instanceof Refused refused ? refused : new IOException(e.getCause());
        } catch (RemoteException e) {
            throw new IOException("Athena went away", e);
        } catch (TimeoutException | InterruptedException e) {
            // What arrives from now on is closed by `opened`.
            if (!answer.completeExceptionally(e)) {
                Stream late = answer.isCompletedExceptionally() ? null : answer.join();
                if (late != null) {
                    late.close();
                }
            }
            if (e instanceof InterruptedException) {
                Thread.currentThread().interrupt();
            }
            throw new IOException("Athena did not answer in time", e);
        }
    }

    /** Lets go of Athena. Close the streams first: without this Android may stop Athena, and they end with it. */
    @Override
    public void close() {
        if (closed) {
            return;
        }
        closed = true;
        service = null;
        try {
            context.unbindService(connection);
        } catch (IllegalArgumentException neverBound) {
            // Nothing to let go of.
        }
    }
}
