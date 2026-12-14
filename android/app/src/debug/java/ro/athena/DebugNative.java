package ro.athena;

// The one native entry of the debug build: allows an app for a few seconds, the way the Allow button does. It exists only in
// the debug build; the library has the function in every build, and a release build has no Java that can reach it.
final class DebugNative {
    static {
        System.loadLibrary("athena_android");
    }

    private DebugNative() {
    }

    static native boolean testGrant(int user, String packageName, String certificate, String filesDirectory, long seconds);
}
