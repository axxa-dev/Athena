package ro.athena.server;

import ro.athena.check.Test;
import static ro.athena.check.Assert.*;

public class ClientApisTest {
    @Test public void compatibilityNamesAreSeparateTokensNotThePresenceOfMetadata() {
        assertFalse(ClientApis.marked("shizuku", "stellar"));
        assertTrue(ClientApis.marked("shizuku", "shizuku"));
        assertFalse(ClientApis.marked("stellar", "shizuku"));
        assertTrue(ClientApis.marked("shizuku, stellar", "stellar"));
        assertTrue(ClientApis.marked("shizuku, stellar", "shizuku"));
        assertFalse(ClientApis.marked("notstellar", "stellar"));
        assertFalse(ClientApis.marked(null, "stellar"));
    }
}
