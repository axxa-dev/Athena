package ro.athena.check;

import java.util.Objects;

/** What the tests say must hold. */
public final class Assert {
    private Assert() {}

    public interface Code { void run() throws Throwable; }

    public static void assertTrue(boolean condition) { check(condition, "expected true"); }

    public static void assertFalse(boolean condition) { check(!condition, "expected false"); }

    public static void assertNull(Object value) { check(value == null, "expected null, got <" + value + ">"); }

    public static void assertEquals(long expected, long actual) {
        check(expected == actual, "expected <" + expected + ">, got <" + actual + ">");
    }

    public static void assertEquals(Object expected, Object actual) {
        check(Objects.equals(expected, actual), "expected <" + expected + ">, got <" + actual + ">");
    }

    public static void assertNotEquals(Object unexpected, Object actual) {
        check(!Objects.equals(unexpected, actual), "expected anything but <" + actual + ">");
    }

    public static <T extends Throwable> T assertThrows(Class<T> expected, Code code) {
        try {
            code.run();
        } catch (Throwable thrown) {
            if (expected.isInstance(thrown)) return expected.cast(thrown);
            throw new AssertionError("expected " + expected.getName() + ", got " + thrown, thrown);
        }
        throw new AssertionError("expected " + expected.getName() + ", nothing was thrown");
    }

    private static void check(boolean holds, String message) {
        if (!holds) throw new AssertionError(message);
    }
}
