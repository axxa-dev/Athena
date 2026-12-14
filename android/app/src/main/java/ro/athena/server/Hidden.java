package ro.athena.server;

import android.content.pm.PackageInfo;
import android.os.Binder;
import android.os.Bundle;
import android.os.IBinder;
import android.os.Process;

import java.io.BufferedReader;
import java.io.FileReader;
import java.io.IOException;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.util.Collections;
import java.util.List;

// The system's own interfaces that the public SDK does not show (the activity manager, the package manager, the content
// providers, the system properties), reached by reflection. The privileged process is started by app_process, which does not
// apply the hidden-API restrictions that apply to apps. The shape of these interfaces changes between Android versions, so a
// call is matched by name and by the types of what is passed, not by one fixed signature.
final class Hidden {
    private static final int GET_META_DATA = 0x80;
    private static final int GET_PERMISSIONS = 0x1000;

    private Hidden() {
    }

    /** Raised when the system does not have the interface or the call asked for. */
    static final class Unavailable extends Exception {
        Unavailable(String message, Throwable cause) {
            super(message, cause);
        }
    }

    static IBinder service(String name) throws Unavailable {
        try {
            Class<?> manager = Class.forName("android.os.ServiceManager");
            IBinder binder = (IBinder) manager.getMethod("getService", String.class).invoke(null, name);
            if (binder == null) {
                throw new Unavailable("no system service " + name, null);
            }
            return binder;
        } catch (ReflectiveOperationException e) {
            throw new Unavailable("no service manager", e);
        }
    }

    static Object proxy(String stub, String service) throws Unavailable {
        IBinder binder = service(service);
        try {
            return Class.forName(stub).getMethod("asInterface", IBinder.class).invoke(null, binder);
        } catch (ReflectiveOperationException e) {
            throw new Unavailable("no interface " + stub, e);
        }
    }

    static Object activityManager() throws Unavailable {
        return proxy("android.app.IActivityManager$Stub", "activity");
    }

    static Object packageManager() throws Unavailable {
        return proxy("android.content.pm.IPackageManager$Stub", "package");
    }

    private static Object convert(Class<?> type, Object value) {
        if (value instanceof Number number) {
            if (type == long.class || type == Long.class) {
                return number.longValue();
            }
            if (type == int.class || type == Integer.class) {
                return number.intValue();
            }
        }
        return value;
    }

    private static boolean fits(Class<?> type, Object value) {
        if (value == null) {
            return !type.isPrimitive();
        }
        if (type.isPrimitive()) {
            if (type == boolean.class) {
                return value instanceof Boolean;
            }
            return value instanceof Number && (type == int.class || type == long.class);
        }
        if (type == Long.class || type == Integer.class) {
            return value instanceof Number;
        }
        return type.isInstance(value);
    }

    /** Calls the public method `name` of `target` that takes exactly these arguments. */
    static Object call(Object target, String name, Object... args) throws Unavailable {
        for (Method method : target.getClass().getMethods()) {
            if (!method.getName().equals(name) || method.getParameterCount() != args.length) {
                continue;
            }
            Class<?>[] types = method.getParameterTypes();
            boolean match = true;
            for (int i = 0; i < types.length && match; i++) {
                match = fits(types[i], args[i]);
            }
            if (!match) {
                continue;
            }
            Object[] converted = new Object[args.length];
            for (int i = 0; i < args.length; i++) {
                converted[i] = convert(types[i], args[i]);
            }
            try {
                return method.invoke(target, converted);
            } catch (InvocationTargetException e) {
                Throwable cause = e.getCause();
                if (cause instanceof RuntimeException runtime) {
                    throw runtime;
                }
                throw new Unavailable(name + " failed", cause);
            } catch (IllegalAccessException e) {
                throw new Unavailable(name + " is not reachable", e);
            }
        }
        throw new Unavailable("no " + name + " taking " + args.length + " matching arguments on " + target.getClass().getName(), null);
    }

    // ---- packages and processes ----

    /** The packages that share `uid`, or none. */
    static String[] packagesForUid(int uid) throws Unavailable {
        String[] names = (String[]) call(packageManager(), "getPackagesForUid", uid);
        return names == null ? new String[0] : names;
    }

    /** What the package says about itself: the permissions it asks for and its meta-data. Null when it is not installed. */
    static PackageInfo packageInfo(String name, int userId) throws Unavailable {
        return (PackageInfo) call(packageManager(), "getPackageInfo", name, GET_PERMISSIONS | GET_META_DATA, userId);
    }

    /** The uid of the package for the user, or -1. */
    static int packageUid(String name, int userId) throws Unavailable {
        Object uid = call(packageManager(), "getPackageUid", name, 0, userId);
        return uid == null ? -1 : (Integer) uid;
    }

    /** The processes running now, as the activity manager lists them: uid, pid and the packages in each. */
    @SuppressWarnings("unchecked")
    static List<android.app.ActivityManager.RunningAppProcessInfo> runningProcesses() throws Unavailable {
        Object list = call(activityManager(), "getRunningAppProcesses");
        return list == null ? Collections.emptyList() : (List<android.app.ActivityManager.RunningAppProcessInfo>) list;
    }

    /** 0 (PERMISSION_GRANTED) when the process of this uid holds `permission`. */
    static int checkPermission(String permission, int pid, int uid) throws Unavailable {
        return (Integer) call(activityManager(), "checkPermission", permission, pid, uid);
    }

    // ---- content providers ----

    /**
     * Calls `method` on the provider of `authority` as the process's own uid, which is allowed in where an app is not: this is
     * how a client of the Shizuku or Stellar API is given the service. Null when there is no such provider.
     */
    static Bundle callProvider(String authority, int userId, String method, Bundle extras) throws Unavailable {
        Object manager = activityManager();
        IBinder token = new Binder();
        Object holder = call(manager, "getContentProviderExternal", authority, userId, token, "athena");
        if (holder == null) {
            return null;
        }
        try {
            Object provider = holder.getClass().getField("provider").get(holder);
            if (provider == null) {
                return null;
            }
            return invokeProviderCall(provider, authority, method, extras);
        } catch (ReflectiveOperationException e) {
            throw new Unavailable("no provider in the holder", e);
        } finally {
            try {
                call(manager, "removeContentProviderExternalAsUser", authority, token, userId);
            } catch (RuntimeException | Unavailable e) {
                // The reference is released when this process dies in any case.
            }
        }
    }

    private static Bundle invokeProviderCall(Object provider, String authority, String method, Bundle extras) throws Unavailable {
        String caller = Process.myUid() == Process.SHELL_UID ? "com.android.shell" : "android";
        for (Method candidate : provider.getClass().getMethods()) {
            if (!candidate.getName().equals("call")) {
                continue;
            }
            Class<?>[] types = candidate.getParameterTypes();
            Object[] args;
            if (types.length == 5 && types[0].getName().equals("android.content.AttributionSource")) {
                args = new Object[] {attribution(types[0], caller), authority, method, null, extras};
            } else if (types.length == 6 && types[0] == String.class) {
                args = new Object[] {caller, null, authority, method, null, extras};
            } else if (types.length == 5 && types[0] == String.class) {
                args = new Object[] {caller, authority, method, null, extras};
            } else {
                continue;
            }
            try {
                return (Bundle) candidate.invoke(provider, args);
            } catch (InvocationTargetException e) {
                Throwable cause = e.getCause();
                if (cause instanceof RuntimeException runtime) {
                    throw runtime;
                }
                throw new Unavailable("provider call failed", cause);
            } catch (IllegalAccessException e) {
                throw new Unavailable("provider call is not reachable", e);
            }
        }
        throw new Unavailable("no provider call this system answers to", null);
    }

    private static Object attribution(Class<?> type, String packageName) throws Unavailable {
        try {
            Class<?> builder = Class.forName("android.content.AttributionSource$Builder");
            Object made = builder.getConstructor(int.class).newInstance(Process.myUid());
            builder.getMethod("setPackageName", String.class).invoke(made, packageName);
            return builder.getMethod("build").invoke(made);
        } catch (ReflectiveOperationException e) {
            throw new Unavailable("no attribution source", e);
        }
    }

    // ---- properties, SELinux ----

    static String systemProperty(String name, String fallback) throws Unavailable {
        try {
            Class<?> properties = Class.forName("android.os.SystemProperties");
            return (String) properties.getMethod("get", String.class, String.class).invoke(null, name, fallback);
        } catch (InvocationTargetException e) {
            throw new Unavailable("property read failed", e.getCause());
        } catch (ReflectiveOperationException e) {
            throw new Unavailable("no system properties", e);
        }
    }

    static void setSystemProperty(String name, String value) throws Unavailable {
        try {
            Class<?> properties = Class.forName("android.os.SystemProperties");
            properties.getMethod("set", String.class, String.class).invoke(null, name, value);
        } catch (InvocationTargetException e) {
            Throwable cause = e.getCause();
            if (cause instanceof RuntimeException runtime) {
                throw runtime;
            }
            throw new Unavailable("property write failed", cause);
        } catch (ReflectiveOperationException e) {
            throw new Unavailable("no system properties", e);
        }
    }

    /** The SELinux context this process runs in; empty when it cannot be read. */
    static String seLinuxContext() {
        try (BufferedReader reader = new BufferedReader(new FileReader("/proc/self/attr/current"))) {
            String line = reader.readLine();
            return line == null ? "" : line.replace("\u0000", "").trim();
        } catch (IOException e) {
            return "";
        }
    }

    // ---- runtime permissions ----

    /** Grants or revokes a runtime permission of another package. The interface that does it moved between Android versions. */
    static void setRuntimePermission(boolean grant, String packageName, String permission, int userId) throws Unavailable {
        String name = grant ? "grantRuntimePermission" : "revokeRuntimePermission";
        Object permissionManager = null;
        try {
            permissionManager = proxy("android.permission.IPermissionManager$Stub", "permissionmgr");
        } catch (Unavailable e) {
            // Older systems keep it in the package manager.
        }
        Unavailable last = null;
        if (permissionManager != null) {
            // Android 15 and later also name the device the permission is for ("default").
            for (Object[] args : new Object[][] {
                    {packageName, permission, "default:0", userId},
                    {packageName, permission, userId}}) {
                try {
                    call(permissionManager, name, args);
                    return;
                } catch (Unavailable e) {
                    last = e;
                }
            }
        }
        try {
            call(packageManager(), name, packageName, permission, userId);
        } catch (Unavailable e) {
            throw last == null ? e : last;
        }
    }
}
