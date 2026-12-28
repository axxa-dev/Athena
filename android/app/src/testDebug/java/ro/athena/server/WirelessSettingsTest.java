package ro.athena.server;

import java.util.ArrayList;
import java.util.List;
import ro.athena.check.Test;

import static ro.athena.check.Assert.*;
import static ro.athena.server.WirelessSettings.Operation.*;

public class WirelessSettingsTest {
    private final List<WirelessSettings.Operation> calls = new ArrayList<>();

    private boolean run(String... answers) {
        calls.clear();
        return WirelessSettings.restore(operation -> {
            calls.add(operation);
            return answers[calls.size() - 1];
        });
    }

    @Test public void neverWritesOnUnknownStateDisabledDeveloperOptionsOrActiveDebugging() {
        assertFalse(run("null"));
        assertEquals(List.of(WIFI), calls);
        assertFalse(run("0", "0"));
        assertEquals(List.of(WIFI, DEVELOPMENT), calls);
        assertTrue(run("1"));
        assertEquals(List.of(WIFI), calls);
    }

    @Test public void onlyOneWriteAndAndroidMustConfirmIt() {
        assertFalse(run("0", "1", null));
        assertFalse(run("0", "1", "", "0"));
        assertTrue(run("0", "1", "", "1"));
        assertEquals(List.of(WIFI, DEVELOPMENT, RESTORE, WIFI), calls);
    }
}
