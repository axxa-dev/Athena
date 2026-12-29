package ro.athena;

import ro.athena.check.Test;

import static ro.athena.check.Assert.*;

public class WakefulnessTest {
    private final Wakefulness phone = new Wakefulness();

    @Test public void anOldAnswerDoesNotUndoWhatWasAnnounced() {
        assertFalse(phone.started(false));
        phone.announced(true);
        assertTrue(phone.started(false)); // the service is started again, and the system still says asleep
        assertTrue(phone.awake());
        phone.announced(false);
        assertFalse(phone.started(true));
        assertFalse(phone.awake());
    }

    @Test public void aPersonAtTheWindowWakesAPhoneWhoseAnnouncementWasLost() {
        phone.announced(false);
        assertTrue(phone.seen());
        assertTrue(phone.awake());
        assertFalse(phone.seen()); // told once
        phone.announced(false);
        assertFalse(phone.awake());
    }
}
