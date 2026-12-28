package ro.athena.check;

import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.util.Arrays;
import java.util.Comparator;
import java.util.concurrent.atomic.AtomicReference;

/** Runs every test of the classes named: each on a new instance and a thread of its own, so that one that hangs fails too. */
public final class Run {
    private Run() {}

    public static void main(String[] classes) throws Exception {
        int ran = 0;
        int failed = 0;
        for (String name : classes) {
            Class<?> type = Class.forName(name);
            Method[] methods = type.getMethods();
            Arrays.sort(methods, Comparator.comparing(Method::getName));
            int before = ran;
            for (Method method : methods) {
                Test test = method.getAnnotation(Test.class);
                if (test == null) continue;
                ran++;
                Throwable failure = failure(type, method, test.timeout());
                System.out.println((failure == null ? "ok      " : "FAILED  ") + name + "." + method.getName());
                if (failure != null) {
                    failed++;
                    failure.printStackTrace(System.out);
                }
            }
            if (ran == before) throw new IllegalStateException(name + " has no test");
        }
        System.out.println(ran + " tests, " + failed + " failed");
        // Also ends the threads a failed test left behind.
        System.exit(ran > 0 && failed == 0 ? 0 : 1);
    }

    private static Throwable failure(Class<?> type, Method method, long timeout) throws InterruptedException {
        AtomicReference<Throwable> failure = new AtomicReference<>();
        Thread thread = new Thread(() -> {
            try {
                method.invoke(type.getConstructor().newInstance());
            } catch (InvocationTargetException thrown) {
                failure.set(thrown.getCause());
            } catch (Throwable thrown) {
                failure.set(thrown);
            }
        }, method.getName());
        thread.setDaemon(true);
        thread.start();
        thread.join(timeout);
        if (!thread.isAlive()) return failure.get();
        AssertionError late = new AssertionError("not finished after " + timeout + " ms; it was here:");
        late.setStackTrace(thread.getStackTrace());
        return late;
    }
}
