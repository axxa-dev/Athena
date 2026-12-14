package ro.athena.server;

import android.app.Application;
import android.app.Instrumentation;
import android.content.Context;
import android.os.Binder;
import android.os.Bundle;
import android.os.IBinder;
import android.os.Looper;
import android.os.Parcel;
import android.os.RemoteException;
import android.os.UserHandle;

import java.lang.reflect.Constructor;
import java.lang.reflect.Field;
import java.lang.reflect.Method;

// The process of one user service (see UserServices). It runs with the rights of the process that started it, loads the client's
// class from the client's own APK, makes the Binder it is, and hands that back to the privileged process through the Athena
// app's provider, which answers the shell and root only and replies with the privileged process's Binder. It ends when that
// process ends, or when the client's service ends itself (the API's destroy transaction).
//
// The service receives its package context. Native workers do not initialize the client's
// Application or its providers: the requested Binder is the sole entry point.
public final class UserServiceStarter {
    private static final String PROVIDER = "ro.athena.server";
    private static final String METHOD = "sendUserService";

    private UserServiceStarter() {
    }

    public static void main(String[] args) {
        if (Looper.getMainLooper() == null) {
            Looper.prepareMainLooper();
        }
        String token = null;
        String packageName = null;
        String className = null;
        int uid = -1;
        boolean nativeBinding = false;
        for (String arg : args) {
            if (arg.startsWith("--token=")) {
                token = arg.substring(8);
            } else if (arg.startsWith("--package=")) {
                packageName = arg.substring(10);
            } else if (arg.startsWith("--class=")) {
                className = arg.substring(8);
            } else if (arg.startsWith("--uid=")) {
                uid = Integer.parseInt(arg.substring(6));
            } else if (arg.equals("--native")) {
                nativeBinding = true;
            }
        }
        if (token == null || packageName == null || className == null || uid < 0) {
            System.out.println("user service: missing arguments");
            System.exit(1);
            return;
        }
        try {
            IAthenaServer server = server();
            server.asBinder().linkToDeath(() -> System.exit(0), 0);
            if (nativeBinding && !server.userServiceAllowed(token)) {
                throw new SecurityException("The binding ended before startup");
            }
            IBinder service = create(packageName, className, uid, nativeBinding);
            if (nativeBinding) service = new Guard((Binder) service, uid, token, server);
            server.attachUserService(service, token);
            System.out.println("user service " + packageName + "/" + className + " running, pid " + android.os.Process.myPid());
        } catch (Throwable error) {
            System.out.println("user service " + packageName + "/" + className + " failed: " + error);
            error.printStackTrace(System.out);
            System.exit(1);
            return;
        }
        Looper.loop();
        System.exit(0);
    }

    /** The client's service, made from its own APK, with its Application where that can be made. */
    private static IBinder create(String packageName, String className, int uid, boolean nativeBinding) throws Exception {
        Class<?> threadClass = Class.forName("android.app.ActivityThread");
        Object thread = threadClass.getMethod("systemMain").invoke(null);
        Context system = (Context) threadClass.getMethod("getSystemContext").invoke(thread);
        Method asUser = Context.class.getMethod("createPackageContextAsUser", String.class, int.class, UserHandle.class);
        Context context = (Context) asUser.invoke(system, packageName,
                Context.CONTEXT_INCLUDE_CODE | Context.CONTEXT_IGNORE_SECURITY, UserHandle.getUserHandleForUid(uid));
        if (context.getApplicationInfo().uid != uid) throw new SecurityException("Package owner changed");
        if (nativeBinding) {
            ClassLoader loader = context.getClassLoader();
            Class<?> type = loader.loadClass(className);
            if (type.getClassLoader() != loader || !Binder.class.isAssignableFrom(type)) {
                throw new SecurityException("Expected a local Binder from the calling APK");
            }
            return instantiate(type, context);
        }
        Application application = null;
        try {
            Field packageInfo = context.getClass().getDeclaredField("mPackageInfo");
            packageInfo.setAccessible(true);
            Object loadedApk = packageInfo.get(context);
            Method make = loadedApk.getClass().getDeclaredMethod("makeApplication", boolean.class, Instrumentation.class);
            application = (Application) make.invoke(loadedApk, true, null);
            Field initial = threadClass.getDeclaredField("mInitialApplication");
            initial.setAccessible(true);
            initial.set(thread, application);
        } catch (Throwable fallback) {
            System.out.println("user service: no Application, the package context is used: " + fallback);
        }
        Context given = application != null ? application : context;
        return instantiate(given.getClassLoader().loadClass(className), given);
    }

    private static IBinder instantiate(Class<?> serviceClass, Context given) throws Exception {
        try {
            Constructor<?> withContext = serviceClass.getConstructor(Context.class);
            return (IBinder) withContext.newInstance(given);
        } catch (NoSuchMethodException none) {
            return (IBinder) serviceClass.getConstructor().newInstance();
        }
    }

    /** Keep the original Binder caller identity inside the worker. A leaked handle grants nothing. */
    private static final class Guard extends Binder {
        private final Binder target;
        private final int owner;
        private final String token;
        private final IAthenaServer server;

        Guard(Binder target, int owner, String token, IAthenaServer server) {
            this.target = target;
            this.owner = owner;
            this.token = token;
            this.server = server;
            attachInterface(null, target.getInterfaceDescriptor());
        }

        @Override protected boolean onTransact(int code, Parcel data, Parcel reply, int flags) throws RemoteException {
            if (Binder.getCallingUid() != owner || !server.userServiceAllowed(token)) {
                throw new SecurityException("Not the owner or the binding has ended");
            }
            return target.transact(code, data, reply, flags);
        }
    }

    private static IAthenaServer server() throws Exception {
        Bundle extras = new Bundle();
        Bundle reply = Hidden.callProvider(PROVIDER, 0, METHOD, extras);
        if (reply == null) {
            throw new IllegalStateException("the Athena app did not answer");
        }
        reply.setClassLoader(BinderContainer.class.getClassLoader());
        String error = reply.getString("error");
        if (error != null) {
            throw new IllegalStateException(error);
        }
        BinderContainer server = reply.getParcelable(BinderContainer.EXTRA);
        if (server == null || server.binder == null) {
            throw new IllegalStateException("no privileged process to give the service to");
        }
        return IAthenaServer.Stub.asInterface(server.binder);
    }
}
