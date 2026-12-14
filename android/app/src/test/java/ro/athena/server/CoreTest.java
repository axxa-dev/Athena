package ro.athena.server;

import java.io.File;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

public class CoreTest {
    @Test
    public void anExpiredGrantIsRefusedNotPending() {
        long deadline = 100_000;
        assertEquals(deadline, Core.normalize(deadline, deadline - 1));
        assertEquals(-1, Core.normalize(deadline, deadline));
        assertEquals(-1, Core.normalize(deadline, deadline + 1));
        assertEquals(0, Core.normalize(0, deadline));
        assertEquals(Core.UNREACHABLE, Core.normalize(Core.UNREACHABLE, deadline));
        assertEquals(Long.MAX_VALUE, Core.normalize(Long.MAX_VALUE, deadline));
    }

    @Test
    public void threeRoutesShareOnePromptButNotTheirPendingReplies() {
        List<Core.Pending> waiting = new ArrayList<>();
        Core.Flavor nativeApi = new Listener();
        Core.Flavor stellar = new Listener();
        Core.Flavor shizuku = new Listener();
        for (Core.Flavor route : List.of(nativeApi, stellar, shizuku)) {
            Core.Pending request = new Core.Pending(10, 52, route, 7, null, false);
            waiting.add(request);
            assertEquals(route == nativeApi, request.markAsked(waiting));
            assertFalse(request.markAsked(waiting));
        }
        Core.Client gone = new Core.Client(10, 52, "", stellar, null, null);
        waiting.removeIf(request -> request.matches(gone));
        assertEquals(List.of(nativeApi, shizuku), waiting.stream().map(p -> p.flavor).toList());
        Core.Pending other = new Core.Pending(11, 53, stellar, 7, null, false);
        waiting.add(other);
        assertTrue(other.markAsked(waiting));
    }

    @Test
    public void repeatedRefreshDoesNotReplayStandingButNewListenersGetIt() throws Exception {
        Listener listener = new Listener();
        Core.Client first = new Core.Client(10, 52, "", listener, null, null);
        for (long value : new long[] {-1, -1, 0, 0, 50, 50, 80, -1, -1}) first.notifyStanding(value);
        new Core.Client(10, 52, "", listener, null, null).notifyStanding(-1);
        assertEquals(List.of(-1L, 0L, 50L, 80L, -1L, -1L), listener.received);
    }

    private static final class Listener implements Core.Flavor {
        final List<Long> received = new ArrayList<>();
        @Override public void deliverStanding(android.os.IBinder app, long until) { received.add(until); }
        @Override public String name() { return "test"; }
        @Override public android.os.Bundle bound(int uid, String context, boolean granted) { throw new AssertionError(); }
        @Override public android.os.Bundle answered(boolean allowed, boolean once, String name) { throw new AssertionError(); }
        @Override public void deliverBound(android.os.IBinder app, android.os.Bundle data) { throw new AssertionError(); }
        @Override public void deliverAnswer(android.os.IBinder app, int code, android.os.Bundle data) { throw new AssertionError(); }
    }

    @Test
    public void aProcessThatExitedBeforeRegistrationStillSignalsCleanup() throws Exception {
        String java = new File(System.getProperty("java.home"), "bin/java").getPath();
        Spawned child = new Spawned(new String[] {java, "-version"}, null, null, 1);
        assertEquals(0, child.waitFor());
        CountDownLatch removed = new CountDownLatch(1);
        child.watchExit(removed::countDown);
        assertTrue(removed.await(5, TimeUnit.SECONDS));
    }
}
