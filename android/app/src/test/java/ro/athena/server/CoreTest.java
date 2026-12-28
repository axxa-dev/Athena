package ro.athena.server;

import java.io.File;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import ro.athena.check.Test;

import static ro.athena.check.Assert.assertEquals;
import static ro.athena.check.Assert.assertFalse;
import static ro.athena.check.Assert.assertTrue;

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
    public void onlyAnExplicitDecisionCompletesARequestExactlyOnce() {
        for (long decision : new long[] {Core.USER_DENIED, Long.MAX_VALUE, 100000L}) {
            List<Core.Pending> waiting = new ArrayList<>();
            Core.Pending request = new Core.Pending(10, 52, new Listener(), 7, null, false);
            waiting.add(request);
            assertEquals(Core.Pending.Result.WAIT, request.resolve(waiting, Core.UNREACHABLE));
            assertEquals(Core.Pending.Result.WAIT, request.resolve(waiting, -1));
            assertEquals(Core.Pending.Result.PROMPT, request.resolve(waiting, 0));
            for (long check : new long[] {0, 0, Core.UNREACHABLE}) {
                assertEquals(Core.Pending.Result.WAIT, request.resolve(waiting, check));
                assertTrue(waiting.contains(request));
            }
            assertEquals(decision > 0 ? Core.Pending.Result.ALLOW : Core.Pending.Result.DENY,
                    request.resolve(waiting, decision));
            assertTrue(waiting.isEmpty());
            assertEquals(Core.Pending.Result.WAIT, request.resolve(waiting, decision));
        }
    }

    @Test
    public void cancellationAllowsTheSameClientAndCodeToAskAgainWithoutDenial() {
        List<Core.Pending> waiting = new ArrayList<>();
        Core.Flavor client = new Listener();
        Core.Pending old = new Core.Pending(10, 52, client, 7, null, false);
        waiting.add(old);
        assertEquals(Core.Pending.Result.PROMPT, old.resolve(waiting, 0));
        assertEquals(Core.Pending.Result.CANCEL, old.resolve(waiting, Core.normalize(20, 21)));
        assertTrue(waiting.isEmpty());
        Core.Pending retry = new Core.Pending(10, 52, client, 7, null, false);
        waiting.add(retry);
        assertEquals(Core.Pending.Result.PROMPT, retry.resolve(waiting, 0));
        assertEquals(Core.Pending.Result.WAIT, old.resolve(waiting, Core.USER_DENIED));
        assertEquals(Core.Pending.Result.ALLOW, retry.resolve(waiting, Long.MAX_VALUE));
    }

    @Test
    public void sameApplicationGetsOnePromptButOneAnswerOnEveryWaitingRoute() {
        List<Core.Pending> waiting = new ArrayList<>();
        for (int i = 0; i < 3; i++) {
            Core.Pending p = new Core.Pending(12, 14, new Listener(), i, null, false);
            waiting.add(p);
            assertEquals(i == 0 ? Core.Pending.Result.PROMPT : Core.Pending.Result.WAIT, p.resolve(waiting, 0));
        }
        for (Core.Pending p : new ArrayList<>(waiting)) {
            assertEquals(Core.Pending.Result.ALLOW, p.resolve(waiting, Long.MAX_VALUE));
            assertEquals(Core.Pending.Result.WAIT, p.resolve(waiting, Core.USER_DENIED));
        }
        assertTrue(waiting.isEmpty());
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
        assertEquals(1, listener.ended);
    }

    @Test
    public void aYesIsTakenBackOnceWhenItsGrantIsOver() throws Exception {
        Listener listener = new Listener();
        Core.Client client = new Core.Client(10, 52, "", listener, null, null);
        for (long value : new long[] {Long.MAX_VALUE, 50, -1, -1, 0}) client.notifyStanding(value);
        assertEquals(1, listener.ended);
        // Allowed again, and asked again as that one ends.
        for (long value : new long[] {70, 0, -1}) client.notifyStanding(value);
        assertEquals(2, listener.ended);
    }

    private static final class Listener implements Core.Flavor {
        final List<Long> received = new ArrayList<>();
        int ended;
        @Override public void deliverStanding(android.os.IBinder app, long until) { received.add(until); }
        @Override public void deliverEnded(android.os.IBinder app) { ended++; }
        @Override public String name() { return "test"; }
        @Override public android.os.Bundle bound(int uid, String context, boolean granted) { throw new AssertionError(); }
        @Override public android.os.Bundle answered(boolean allowed, boolean once, String name) { throw new AssertionError(); }
        @Override public void deliverBound(android.os.IBinder app, android.os.Bundle data) { throw new AssertionError(); }
        @Override public void deliverAnswer(android.os.IBinder app, int code, android.os.Bundle data) { throw new AssertionError(); }
    }

    @Test
    public void aProcessThatExitedBeforeRegistrationStillSignalsCleanup() throws Exception {
        String java = new File(System.getProperty("java.home"), "bin/java").getPath();
        Spawned child = new Spawned(new String[] {java, "-version"}, null, null, 1, 2);
        // What one process of an app started does not end with another process of it.
        assertTrue(child.startedBy(1, 2));
        assertFalse(child.startedBy(1, 3));
        assertEquals(0, child.waitFor());
        CountDownLatch removed = new CountDownLatch(1);
        child.watchExit(removed::countDown);
        assertTrue(removed.await(5, TimeUnit.SECONDS));
    }
}
