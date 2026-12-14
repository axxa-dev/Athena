package ro.athena.server;

import org.junit.Test;
import static org.junit.Assert.*;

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
