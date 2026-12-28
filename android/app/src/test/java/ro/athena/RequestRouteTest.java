package ro.athena;

import ro.athena.check.Test;
import static ro.athena.check.Assert.*;

public class RequestRouteTest {
    @Test public void notificationUsesActualRouteWithoutReassigningTheCaller() {
        Callers.Caller caller = new Callers.Caller(10, "example.app", "certificate");
        Callers.Caller nativeRequest = caller.via("athena");
        assertEquals("Athena", nativeRequest.api);
        assertEquals(caller.user, nativeRequest.user);
        assertEquals(caller.packageName, nativeRequest.packageName);
        assertEquals(caller.certificate, nativeRequest.certificate);
        assertEquals("Shizuku", caller.via("shizuku").api);
        assertEquals("Stellar", caller.via("stellar").api);
        assertNull(caller.via("unknown").api);
        assertNull(caller.api);
    }
}
