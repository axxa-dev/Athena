package ro.athena;

import ro.athena.check.Test;
import static ro.athena.check.Assert.*;

public class WirelessSessionTest {
    @Test public void aFailedWorkerDoesNotConsumeTheWholeBootRequest() {
        BootRetry retry = new BootRetry();
        assertFalse(retry.begin());
        retry.arm();
        assertTrue(retry.begin());
        assertFalse(retry.begin());
        assertTrue(retry.finished());
        assertTrue(retry.begin());
        retry.cancel(); // Binder attached before the worker returned.
        assertFalse(retry.finished());
        assertFalse(retry.begin());
    }

    @Test public void bootRetriesAreBoundedAndStopCancelsQueuedWork() {
        BootRetry retry = new BootRetry();
        retry.arm();
        for (int i = 0; i < 3; i++) {
            assertTrue(retry.begin());
            assertEquals(i < 2, retry.finished());
        }
        assertFalse(retry.begin());
        retry.arm();
        retry.cancel();
        assertFalse(retry.begin());
    }

    @Test public void requiresConsentHostAndLiveServer() {
        Object server = new Object();
        assertNull(WirelessSession.start(false, true, server));
        assertNull(WirelessSession.start(true, false, server));
        assertNull(WirelessSession.start(true, true, null));
    }

    @Test public void restoresAgainWhenDebuggingDropsWithoutAWifiChange() {
        WirelessSession<Object> session = WirelessSession.start(true, true, new Object());
        session.available(42);
        assertFalse(session.observe(0, true));
        assertTrue(session.observe(2000, false));
        assertFalse(session.observe(4000, true));
        assertFalse(session.observe(6000, true));
        assertTrue(session.observe(8000, false));
    }

    @Test public void transientConfirmationDoesNotSpamAndroidOrResetTheCooldown() {
        WirelessSession<Object> session = WirelessSession.start(true, true, new Object());
        session.available(42);
        assertTrue(session.observe(0, false));
        assertFalse(session.observe(1500, true));
        assertFalse(session.observe(3000, false));
        assertFalse(session.available(42));
        assertFalse(session.observe(119999, false));
        assertTrue(session.observe(120000, false));
        assertFalse(session.observe(419999, false));
        assertTrue(session.observe(420000, false));
    }

    @Test public void onlyAnObservedStableListenerCanUseTheSlowFallback() {
        WirelessSession<Object> session = WirelessSession.start(true, true, new Object());
        session.available(1);
        assertTrue(session.observe(0, false));
        assertEquals(2, session.checkDelaySeconds(2000, true, true));
        assertFalse(session.observe(4000, true));
        assertEquals(30, session.checkDelaySeconds(4000, true, true));
        assertEquals(2, session.checkDelaySeconds(4000, false, true));
        assertEquals(2, session.checkDelaySeconds(4000, true, false));
        assertTrue(session.observe(5000, false));
    }

    @Test public void noWorkWithoutWifiOrAfterRevocation() {
        Object server = new Object();
        WirelessSession<Object> session = WirelessSession.start(true, true, server);
        assertTrue(session.available(1));
        assertFalse(session.available(1));
        assertTrue(session.current(server));
        assertFalse(session.current(new Object()));
        assertTrue(session.available(2));
        assertFalse(session.lost(1));
        assertTrue(session.current(server));
        assertTrue(session.lost(2));
        assertFalse(session.current(server));
        assertFalse(session.observe(0, false));
        assertTrue(session.available(3));
        session.close();
        assertFalse(session.current(server));
        assertFalse(session.available(4));
        assertFalse(session.observe(500000, false));
    }
}
