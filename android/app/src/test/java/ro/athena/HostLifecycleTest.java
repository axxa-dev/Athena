package ro.athena;

import ro.athena.check.Test;

import static ro.athena.check.Assert.*;
import static ro.athena.HostLifecycle.Action.*;

public class HostLifecycleTest {
    private final HostLifecycle host = new HostLifecycle();

    private void startVisible() {
        assertEquals(NONE, host.resumed(false));
        assertEquals(START, host.request(true));
        assertTrue(host.promoted());
    }

    @Test public void delayedWindowRequestWaitsForVisibilityAndStartsOnce() {
        host.resumed(false);
        host.paused();
        assertEquals(NONE, host.request(true));
        assertEquals(START, host.resumed(false));
        assertEquals(NONE, host.request(true));
        assertFalse(host.beginRestore());
        host.paused();
        assertEquals(NONE, host.resumed(false));
        assertTrue(host.promoted());
        host.paused();
        assertEquals(NONE, host.resumed(false));
    }

    @Test public void deniedProviderRestoreDoesNotStrandTheNextWindow() {
        assertTrue(host.beginRestore());
        host.startRefused();
        assertEquals(NONE, host.resumed(false)); // native owner has not opted in
        assertEquals(START, host.request(true));
        host.startRefused();
        assertEquals(NONE, host.request(true)); // no retry loop
        host.paused();
        assertEquals(START, host.resumed(false));
        assertTrue(host.promoted());
    }

    @Test public void serviceLossWhileAwayIsRecoveredOnlyOnReturn() {
        startVisible();
        host.paused();
        assertEquals(NONE, host.destroyed());
        assertEquals(START, host.resumed(false));
        assertTrue(host.promoted());
        assertEquals(START, host.destroyed()); // still visible
        assertEquals(NONE, host.request(true));
    }

    @Test public void systemDemotionWhileAwayNeedsNewPromotionEvenWithoutDestroy() {
        startVisible();
        host.paused();
        assertEquals(START, host.resumed(true));
        assertEquals(NONE, host.resumed(true));
        assertTrue(host.promoted());
        assertEquals(NONE, host.resumed(false));
    }

    @Test public void refusalOrTimeoutDoesNotResurrectFromDestroy() {
        startVisible();
        host.stopping(true);
        assertFalse(host.active());
        assertEquals(NONE, host.destroyed());
        assertEquals(NONE, host.request(true));
        host.paused();
        assertEquals(START, host.resumed(false));
    }

    @Test public void manualStopWinsOverRestoreAndSubsequentResumes() {
        assertTrue(host.beginRestore());
        assertTrue(host.promoted());
        host.resumed(false);
        assertEquals(NONE, host.request(true));
        assertEquals(STOP, host.request(false));
        assertFalse(host.active()); // a late native resume must not publish readiness
        assertEquals(NONE, host.destroyed());
        host.paused();
        assertEquals(NONE, host.resumed(false));
    }

    @Test public void cancellationWaitsForPromotionAndReenableWaitsForDestroy() {
        host.resumed(false);
        assertEquals(START, host.request(true));
        assertEquals(NONE, host.request(false));
        assertFalse(host.promoted());
        assertEquals(NONE, host.request(true));
        host.stopping(false);
        assertEquals(START, host.destroyed());
        assertTrue(host.promoted());
        assertEquals(STOP, host.request(false));
        assertEquals(NONE, host.destroyed());
    }
}
