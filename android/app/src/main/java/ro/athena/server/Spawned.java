package ro.athena.server;

import android.os.ParcelFileDescriptor;
import android.os.RemoteException;

import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.concurrent.TimeUnit;

// A process started for a client with this process's own rights, and the three pipes the client talks to it through. Both APIs
// have the same shape (output stream, input stream, error stream, wait, destroy), so the two Binder classes over this are thin.
//
// "Output" is the client's side of things: what the client writes goes to the process's standard input; what it reads comes from
// the process's standard output or error. Each pipe is a pair made here: one end goes to the client, the other is pumped to or
// from the process on a thread of its own that ends when either side closes.
final class Spawned {
    private final Process process;
    private final int uid;
    private final int pid;
    private ParcelFileDescriptor input;
    private ParcelFileDescriptor output;
    private ParcelFileDescriptor error;

    /** {@code pid} is the client's process, or 0 when it is asked for on the client's behalf. */
    Spawned(String[] command, String[] environment, String directory, int uid, int pid) throws IOException {
        this.process = Runtime.getRuntime().exec(command, environment, directory == null ? null : new File(directory));
        this.uid = uid;
        this.pid = pid;
    }

    /** Register the process with the core before starting this waiter: it may have already exited. */
    void watchExit(Runnable onExit) {
        Thread waiter = new Thread(() -> {
            try {
                process.waitFor();
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
            } finally {
                onExit.run();
            }
        }, "athena-process-exit");
        waiter.setDaemon(true);
        waiter.start();
    }

    int clientUid() {
        return uid;
    }

    boolean startedBy(int uid, int pid) {
        return this.uid == uid && this.pid == pid;
    }

    /** The client writes here; it is the process's standard input. */
    synchronized ParcelFileDescriptor outputStream() throws RemoteException {
        if (output == null) {
            try {
                ParcelFileDescriptor[] pipe = ParcelFileDescriptor.createPipe();
                pump(new ParcelFileDescriptor.AutoCloseInputStream(pipe[0]), process.getOutputStream(), "athena-stdin");
                output = pipe[1];
            } catch (IOException e) {
                throw new RemoteException(e.getMessage());
            }
        }
        return output;
    }

    /** The client reads here; it is the process's standard output. */
    synchronized ParcelFileDescriptor inputStream() throws RemoteException {
        if (input == null) {
            input = readable(process.getInputStream(), "athena-stdout");
        }
        return input;
    }

    /** The client reads here; it is the process's standard error. */
    synchronized ParcelFileDescriptor errorStream() throws RemoteException {
        if (error == null) {
            error = readable(process.getErrorStream(), "athena-stderr");
        }
        return error;
    }

    private static ParcelFileDescriptor readable(InputStream from, String name) throws RemoteException {
        try {
            ParcelFileDescriptor[] pipe = ParcelFileDescriptor.createPipe();
            pump(from, new ParcelFileDescriptor.AutoCloseOutputStream(pipe[1]), name);
            return pipe[0];
        } catch (IOException e) {
            throw new RemoteException(e.getMessage());
        }
    }

    private static void pump(InputStream from, OutputStream to, String name) {
        Thread thread = new Thread(() -> {
            byte[] buffer = new byte[8192];
            try {
                int count;
                while ((count = from.read(buffer)) >= 0) {
                    to.write(buffer, 0, count);
                    to.flush();
                }
            } catch (IOException e) {
                // One side closed: the other is closed below, which is how the end is passed on.
            } finally {
                try {
                    to.close();
                } catch (IOException e) {
                    // Nothing more can be done with it.
                }
                try {
                    from.close();
                } catch (IOException e) {
                    // Nor with this.
                }
            }
        }, name);
        thread.setDaemon(true);
        thread.start();
    }

    int waitFor() throws RemoteException {
        try {
            return process.waitFor();
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
            throw new RemoteException("interrupted");
        }
    }

    int exitValue() {
        return process.exitValue();
    }

    void destroy() {
        process.destroyForcibly();
    }

    boolean alive() {
        return process.isAlive();
    }

    boolean waitForTimeout(long timeout, String unit) throws RemoteException {
        try {
            return process.waitFor(timeout, TimeUnit.valueOf(unit));
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
            throw new RemoteException("interrupted");
        } catch (IllegalArgumentException e) {
            throw new RemoteException("no such unit " + unit);
        }
    }
}
