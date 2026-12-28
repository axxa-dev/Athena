package ro.athena;

import java.io.ByteArrayInputStream;
import java.io.PipedInputStream;
import java.io.PipedOutputStream;
import java.nio.charset.StandardCharsets;
import ro.athena.check.Test;

import static ro.athena.check.Assert.assertEquals;
import static ro.athena.check.Assert.assertFalse;

public class BreventCommandActivityTest {
    @Test(timeout = 5000)
    public void aFullErrorPipeCannotBlockStandardOutput() throws Exception {
        try (PipedInputStream out = new PipedInputStream(); PipedInputStream err = new PipedInputStream(64);
             PipedOutputStream stdout = new PipedOutputStream(out); PipedOutputStream stderr = new PipedOutputStream(err)) {
            ProcessWriter writer = new ProcessWriter(stdout, stderr);
            writer.start();
            String result = BreventCommandActivity.readOutput(out, err);
            writer.join(1000);
            assertFalse(writer.isAlive());
            assertEquals("răspuns" + "x".repeat(4096), result);
        }
    }

    private static final class ProcessWriter extends Thread {
        final PipedOutputStream out, err;

        ProcessWriter(PipedOutputStream out, PipedOutputStream err) {
            this.out = out;
            this.err = err;
        }

        @Override public void run() {
            try (out; err) {
                err.write("x".repeat(4096).getBytes(StandardCharsets.UTF_8));
                out.write("răspuns".getBytes(StandardCharsets.UTF_8));
            } catch (java.io.IOException e) {
                throw new AssertionError(e);
            }
        }
    }

    @Test
    public void bothStreamsShareOneResultLimitAndAreDrained() throws Exception {
        ByteArrayInputStream out = new ByteArrayInputStream(new byte[240 * 1024]);
        ByteArrayInputStream err = new ByteArrayInputStream(new byte[300 * 1024]);
        assertEquals(256 * 1024, BreventCommandActivity.readOutput(out, err).length());
        assertEquals(0, out.available());
        assertEquals(0, err.available());
    }
}
