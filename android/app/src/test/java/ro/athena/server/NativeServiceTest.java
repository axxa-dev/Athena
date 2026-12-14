package ro.athena.server;

import org.junit.Test;
import static org.junit.Assert.*;

public class NativeServiceTest {
    @Test public void clientsCannotShareAWorkerAcrossProcessesOrAndroidUsers() {
        String name = "dev.example.clipboard.Worker";
        String key = UserServices.nativeKey(10123, 45, name);
        assertNotEquals(key, UserServices.nativeKey(10124, 45, name));
        assertNotEquals(key, UserServices.nativeKey(10123, 46, name));
        assertNotEquals(key, UserServices.nativeKey(1010123, 45, name));
        assertNotEquals(key, UserServices.nativeKey(10123, 45, name + "$Second"));
    }

    @Test public void invalidNamesAreRejectedBeforeSchedulingAProcess() {
        for (String invalid : new String[]{null, "", "x..Worker", "/data/file.apk", "a:other", "a.Worker\n", "a".repeat(513)}) {
            assertThrows(IllegalArgumentException.class, () -> UserServices.nativeKey(10001, 7, invalid));
        }
    }
}
