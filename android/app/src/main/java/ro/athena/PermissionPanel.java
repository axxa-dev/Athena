package ro.athena;

import android.animation.ValueAnimator;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.Context;
import android.content.Intent;
import android.content.pm.ApplicationInfo;
import android.content.pm.PackageInfo;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.graphics.PixelFormat;
import android.graphics.Typeface;
import android.graphics.drawable.Drawable;
import android.graphics.drawable.GradientDrawable;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.provider.Settings;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.View;
import android.view.WindowManager;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * The question an app's request puts to the person, drawn over whatever is on the screen: a card in the middle, over the screen
 * blurred (where the system blurs behind windows) and dimmed, with the app's icon, name, package and signer, which API it came
 * through, and Deny, For an hour, Always. It is drawn the moment the request is made, with Athena's window closed, in the colours
 * the window has (the person's palette and accent, read from Rust), and it answers the same permissions the Access page edits.
 *
 * Back or a touch outside the card puts the question aside: the request stays under Access, and the app keeps waiting. An answer
 * given anywhere else (the Access page) takes the card away. Requests that come while one is shown wait their turn.
 *
 * It needs the permission to draw over other apps. Without it the question is a notification with the same three answers.
 */
final class PermissionPanel {
    static {
        System.loadLibrary("athena_android");
    }

    /** 0 means still awaiting an explicit answer. Other states close the prompt. */
    private static native long standing(int user, String packageName, String certificate, String files);

    /** 0 refuses, 1 allows for an hour, 2 until revoked. Whether it was kept. */
    private static native boolean answer(int user, String packageName, String certificate, String files, int how);

    /** Background, surface, raised, border, text, muted, accent, text on the accent, attention, danger, as 0xRRGGBB. */
    private static native int[] colours(String files, boolean dark);

    static final String ACTION_ANSWER = "ro.athena.ANSWER_REQUEST";
    private static final String CHANNEL = "requests";
    private static final int DENY = 0, HOUR = 1, ALWAYS = 2;

    private static final Handler MAIN = new Handler(Looper.getMainLooper());
    // The requests waiting for the person, oldest first, by "user:package:certificate"; touched on the main thread only.
    private static final Map<String, Callers.Caller> waiting = new LinkedHashMap<>();
    // Completion listeners are independent of whether the prompt is visible.
    // Not now, Back and tapping outside leave the request pending.
    private static final Map<java.util.function.IntConsumer, Callers.Caller> results = new LinkedHashMap<>();
    // Put aside by the person (back, a touch outside): not drawn again until the app asks again.
    private static final List<String> asideKeys = new ArrayList<>();
    private static String shownKey;
    private static View shown;
    private static Thread watcher;

    private PermissionPanel() {
    }

    private static String key(Callers.Caller caller) {
        return caller.user + ":" + caller.packageName + ":" + caller.certificate;
    }

    /** An app asked and is waiting for a person. Safe from any thread; drawn once however many times the app asks. */
    static void request(Context context, Callers.Caller caller, boolean askedAgain) {
        Context app = context.getApplicationContext();
        MAIN.post(() -> {
            String key = key(caller);
            if (askedAgain) {
                asideKeys.remove(key);
            }
            if (asideKeys.contains(key)) {
                return;
            }
            if (waiting.containsKey(key)) {
                // Asked again while waiting: drawn now if it was only a notification and the panel may be drawn since.
                next(app);
                return;
            }
            if (standing(caller.user, caller.packageName, caller.certificate, files(app)) != 0) {
                return;
            }
            waiting.put(key, caller);
            watch(app);
            next(app);
        });
    }

    private static String files(Context app) {
        return app.getFilesDir().getAbsolutePath();
    }

    /** Wakes on every change of the permissions and takes away what was answered elsewhere. One thread, asleep between changes. */
    private static void watch(Context app) {
        if (watcher != null) {
            return;
        }
        watcher = new Thread(() -> {
            long seen = 0;
            while (true) {
                seen = ManagerLink.waitFor(app, seen);
                MAIN.post(() -> recheck(app));
            }
        }, "athena-requests");
        watcher.setDaemon(true);
        watcher.start();
    }

    static void awaitAnswer(Context context, Callers.Caller caller, java.util.function.IntConsumer result) {
        Context app = context.getApplicationContext();
        MAIN.post(() -> {
            if (results.size() >= 64) { result.accept(-1); return; }
            results.put(result, caller);
            // Install the listener first. Even an immediate answer between
            // registration and the first manager notification is observed.
            watch(app);
            try {
                BrokerService.ask(app, caller);
            } catch (RuntimeException unavailable) {
                results.remove(result);
                result.accept(-1);
                return;
            }
            recheck(app);
        });
    }

    static void stopWaiting(java.util.function.IntConsumer result) {
        MAIN.post(() -> results.remove(result));
    }

    private static void recheck(Context app) {
        for (java.util.function.IntConsumer result : new ArrayList<>(results.keySet())) {
            Callers.Caller c = results.get(result);
            if (c == null) continue;
            long state = standing(c.user, c.packageName, c.certificate, files(app));
            if (state == 0) continue;
            results.remove(result);
            result.accept(state > 0 ? 1 : state == -2 ? 0 : -1);
        }
        List<String> answered = new ArrayList<>();
        for (Map.Entry<String, Callers.Caller> entry : waiting.entrySet()) {
            Callers.Caller c = entry.getValue();
            if (standing(c.user, c.packageName, c.certificate, files(app)) != 0) {
                answered.add(entry.getKey());
            }
        }
        if (answered.isEmpty()) {
            return;
        }
        for (String key : answered) {
            waiting.remove(key);
            app.getSystemService(NotificationManager.class).cancel(CHANNEL, key.hashCode());
        }
        if (shownKey != null && answered.contains(shownKey)) {
            remove(app);
        }
        next(app);
    }

    /** Draws the oldest request that is not drawn yet, when nothing is shown. */
    private static void next(Context app) {
        if (shown != null) {
            return;
        }
        for (Map.Entry<String, Callers.Caller> entry : waiting.entrySet()) {
            if (asideKeys.contains(entry.getKey())) {
                continue;
            }
            if (!Settings.canDrawOverlays(app)) {
                notify(app, entry.getKey(), entry.getValue());
                continue;
            }
            if (draw(app, entry.getKey(), entry.getValue())) {
                return;
            }
            notify(app, entry.getKey(), entry.getValue());
        }
    }

    /** The answer from the card or from the notification. Main thread. The key alone names the app, so a notification answered
     *  after this process was ended and started again still reaches the right request. */
    static void answered(Context app, String key, int how) {
        if (how != DENY && how != HOUR && how != ALWAYS) return;
        waiting.remove(key);
        app.getSystemService(NotificationManager.class).cancel(CHANNEL, key.hashCode());
        if (key.equals(shownKey)) {
            remove(app);
        }
        String[] parts = key.split(":", 3);
        if (parts.length == 3) {
            try {
                answer(Integer.parseInt(parts[0]), parts[1], parts[2], files(app), how);
            } catch (NumberFormatException damaged) {
                // Not a key this class made: nothing to answer.
            }
        }
        next(app);
    }

    private static void aside(Context app) {
        if (shownKey != null) {
            asideKeys.add(shownKey);
            waiting.remove(shownKey);
        }
        remove(app);
        next(app);
    }

    private static void remove(Context app) {
        if (shown != null) {
            try {
                app.getSystemService(WindowManager.class).removeView(shown);
            } catch (RuntimeException gone) {
                // Already gone with its window.
            }
        }
        shown = null;
        shownKey = null;
    }

    // ---- the card ----

    /** {@link #colours}, none of them see-through. */
    static int[] opaque(Context app, boolean dark) {
        int[] c = colours(files(app), dark);
        for (int i = 0; i < c.length; i++) {
            c[i] |= 0xFF000000;
        }
        return c;
    }

    private static boolean draw(Context app, String key, Callers.Caller caller) {
        boolean dark = (app.getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK)
                == Configuration.UI_MODE_NIGHT_YES;
        int[] c = opaque(app, dark);
        WindowManager windows = app.getSystemService(WindowManager.class);
        boolean blur = Build.VERSION.SDK_INT >= Build.VERSION_CODES.S && windows.isCrossWindowBlurEnabled();
        View view = build(app, key, caller, c, blur);
        WindowManager.LayoutParams params = new WindowManager.LayoutParams(
                WindowManager.LayoutParams.MATCH_PARENT, WindowManager.LayoutParams.MATCH_PARENT,
                WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
                WindowManager.LayoutParams.FLAG_DIM_BEHIND | WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN,
                PixelFormat.TRANSLUCENT);
        params.dimAmount = blur ? 0.25f : 0.55f;
        if (blur) {
            params.flags |= WindowManager.LayoutParams.FLAG_BLUR_BEHIND;
            params.setBlurBehindRadius(dp(app, 28));
        }
        params.setTitle("Athena request");
        try {
            windows.addView(view, params);
        } catch (RuntimeException refused) {
            android.util.Log.w("Athena", "The request panel could not be shown");
            return false;
        }
        shown = view;
        shownKey = key;
        // The panel asks now; a notification left from before it could be drawn would ask a second time.
        app.getSystemService(NotificationManager.class).cancel(CHANNEL, key.hashCode());
        return true;
    }

    private static View build(Context app, String key, Callers.Caller caller, int[] c, boolean blur) {
        Typeface face = Typeface.create("sans-serif", Typeface.NORMAL);
        Typeface bold = Typeface.create("sans-serif-medium", Typeface.NORMAL);
        PackageManager packages = app.getPackageManager();
        ApplicationInfo info = null;
        try {
            info = packages.getApplicationInfo(caller.packageName, 0);
        } catch (PackageManager.NameNotFoundException e) {
            // Gone meanwhile: the card still names it by its package.
        }
        CharSequence label = info != null ? packages.getApplicationLabel(info) : caller.packageName;
        Drawable icon;
        try {
            icon = launcherIcon(packages, caller.packageName);
        } catch (PackageManager.NameNotFoundException | RuntimeException unavailable) {
            icon = packages.getDefaultActivityIcon();
        }

        // The whole screen, so that a touch outside the card lands here and not in the app behind.
        FrameLayout screen = new FrameLayout(app) {
            @Override
            public boolean dispatchKeyEvent(KeyEvent event) {
                if (event.getKeyCode() == KeyEvent.KEYCODE_BACK) {
                    if (event.getAction() == KeyEvent.ACTION_UP) {
                        aside(app);
                    }
                    return true;
                }
                return super.dispatchKeyEvent(event);
            }
        };
        screen.setOnClickListener(v -> aside(app));

        LinearLayout card = new LinearLayout(app);
        card.setOrientation(LinearLayout.VERTICAL);
        card.setGravity(Gravity.CENTER_HORIZONTAL);
        card.setPadding(dp(app, 22), dp(app, 24), dp(app, 22), dp(app, 18));
        // A little see-through where the screen behind is blurred, so the card sits on it like glass; solid where it is not.
        int fill = blur ? (c[1] & 0x00FFFFFF) | 0xF0000000 : c[1];
        card.setBackground(shape(fill, c[3], dp(app, 28), dp(app, 1)));
        card.setElevation(dp(app, 12));
        card.setClickable(true);

        ImageView image = new ImageView(app);
        image.setImageDrawable(icon);
        card.addView(image, new LinearLayout.LayoutParams(dp(app, 64), dp(app, 64)));

        TextView title = text(app, label.toString(), 22, c[4], bold);
        title.setGravity(Gravity.CENTER);
        LinearLayout.LayoutParams titleAt = wrap();
        titleAt.topMargin = dp(app, 14);
        card.addView(title, titleAt);

        TextView ask = text(app, Words.of(app, "wants to use the privileged service"), 15, c[5], face);
        ask.setGravity(Gravity.CENTER);
        card.addView(ask, wrap());

        LinearLayout badges = new LinearLayout(app);
        badges.setOrientation(LinearLayout.HORIZONTAL);
        badges.setGravity(Gravity.CENTER);
        for (String api : routes(packages, caller)) {
            TextView badge = text(app, Words.of(app, "via {api}", "api", api), 13, c[6], bold);
            badge.setPadding(dp(app, 12), dp(app, 5), dp(app, 12), dp(app, 5));
            badge.setBackground(shape((c[6] & 0x00FFFFFF) | 0x24000000, 0, dp(app, 999), 0));
            LinearLayout.LayoutParams at = wrap();
            at.leftMargin = dp(app, 4);
            at.rightMargin = dp(app, 4);
            badges.addView(badge, at);
        }
        LinearLayout.LayoutParams badgesAt = wrap();
        badgesAt.topMargin = dp(app, 14);
        card.addView(badges, badgesAt);

        // Who it is, for telling two apps of one name apart.
        LinearLayout facts = new LinearLayout(app);
        facts.setOrientation(LinearLayout.VERTICAL);
        facts.setPadding(dp(app, 14), dp(app, 12), dp(app, 14), dp(app, 12));
        facts.setBackground(shape(c[2], 0, dp(app, 16), 0));
        facts.addView(fact(app, Words.of(app, "Package"), caller.packageName, c));
        if (caller.user != 0) {
            facts.addView(fact(app, Words.of(app, "Installed for"),
                    Words.of(app, "User {number}", "number", String.valueOf(caller.user)), c));
        }
        facts.addView(fact(app, Words.of(app, "Signed by"), signer(caller.certificate), c));
        LinearLayout.LayoutParams factsAt = new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT);
        factsAt.topMargin = dp(app, 16);
        card.addView(facts, factsAt);

        TextView warning = text(app,
                Words.of(app, "Allowed, it can do what ADB can on this phone: run commands, change settings and the permissions of other apps."),
                13, c[5], face);
        warning.setGravity(Gravity.CENTER);
        LinearLayout.LayoutParams warningAt = wrap();
        warningAt.topMargin = dp(app, 14);
        card.addView(warning, warningAt);

        LinearLayout buttons = new LinearLayout(app);
        buttons.setOrientation(LinearLayout.HORIZONTAL);
        TextView deny = button(app, Words.of(app, "Deny"), c[9], c[2], c[3], bold);
        TextView hour = button(app, Words.of(app, "One hour"), c[4], c[2], c[3], bold);
        TextView always = button(app, Words.of(app, "Always"), c[7], c[6], 0, bold);
        // Deny at the left, the strongest answer at the right where the thumb is.
        buttons.addView(deny, new LinearLayout.LayoutParams(0, dp(app, 48), 1f));
        LinearLayout.LayoutParams hourAt = new LinearLayout.LayoutParams(0, dp(app, 48), 1f);
        hourAt.leftMargin = dp(app, 8);
        buttons.addView(hour, hourAt);
        LinearLayout.LayoutParams alwaysAt = new LinearLayout.LayoutParams(0, dp(app, 48), 1f);
        alwaysAt.leftMargin = dp(app, 8);
        buttons.addView(always, alwaysAt);
        LinearLayout.LayoutParams buttonsAt = new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT);
        buttonsAt.topMargin = dp(app, 20);
        card.addView(buttons, buttonsAt);
        deny.setOnClickListener(v -> answered(app, key, DENY));
        hour.setOnClickListener(v -> answered(app, key, HOUR));
        always.setOnClickListener(v -> answered(app, key, ALWAYS));

        TextView later = text(app, Words.of(app, "Not now: tap outside. It stays under Access."), 12, c[5], face);
        later.setGravity(Gravity.CENTER);
        LinearLayout.LayoutParams laterAt = wrap();
        laterAt.topMargin = dp(app, 12);
        card.addView(later, laterAt);

        int width = Math.min(app.getResources().getDisplayMetrics().widthPixels - dp(app, 40), dp(app, 420));
        FrameLayout.LayoutParams cardAt = new FrameLayout.LayoutParams(width, FrameLayout.LayoutParams.WRAP_CONTENT,
                Gravity.CENTER);
        screen.addView(card, cardAt);

        if (ValueAnimator.areAnimatorsEnabled()) {
            card.setAlpha(0f);
            card.setScaleX(0.94f);
            card.setScaleY(0.94f);
            card.animate().alpha(1f).scaleX(1f).scaleY(1f).setDuration(180).start();
        }
        return screen;
    }

    static Drawable launcherIcon(PackageManager packages, String name) throws PackageManager.NameNotFoundException {
        Intent launch = packages.getLaunchIntentForPackage(name);
        if (launch != null && launch.getComponent() != null && name.equals(launch.getComponent().getPackageName())) {
            try {
                return packages.getActivityIcon(launch.getComponent());
            } catch (PackageManager.NameNotFoundException ignored) {
                // A launcher alias may have changed between resolution and loading.
            }
        }
        return packages.getApplicationIcon(name);
    }

    private static List<String> routes(PackageManager packages, Callers.Caller caller) {
        return caller.api == null ? apis(packages, caller.packageName) : List.of(caller.api);
    }

    static List<String> apis(PackageManager packages, String packageName) {
        List<String> apis = new ArrayList<>();
        try {
            PackageInfo info = packages.getPackageInfo(packageName,
                    PackageManager.GET_PERMISSIONS | PackageManager.GET_META_DATA);
            if (ro.athena.server.ClientApis.shizuku(info)) apis.add("Shizuku");
            if (ro.athena.server.ClientApis.stellar(info)) apis.add("Stellar");
        } catch (PackageManager.NameNotFoundException | SecurityException unavailable) {
            // Lack of visibility is not evidence that the caller uses the native API.
        }
        return apis;
    }

    /** The first 12 hexadecimal characters of the certificate, in groups of four: one line, as the Access page shows it. */
    static String signer(String certificate) {
        StringBuilder text = new StringBuilder();
        for (int i = 0; i < 12 && i < certificate.length(); i += 4) {
            if (text.length() > 0) {
                text.append(' ');
            }
            text.append(certificate, i, Math.min(i + 4, certificate.length()));
        }
        return text.toString().toUpperCase(java.util.Locale.ROOT) + " …";
    }

    static View fact(Context app, String name, String value, int[] c) {
        LinearLayout row = new LinearLayout(app);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setPadding(0, dp(app, 3), 0, dp(app, 3));
        TextView left = text(app, name, 13, c[5], Typeface.create("sans-serif", Typeface.NORMAL));
        TextView right = text(app, value, 13, c[4], Typeface.MONOSPACE);
        right.setGravity(Gravity.END);
        row.addView(left, wrap());
        LinearLayout.LayoutParams rightAt = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
        rightAt.leftMargin = dp(app, 12);
        row.addView(right, rightAt);
        return row;
    }

    private static LinearLayout.LayoutParams wrap() {
        return new LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT);
    }

    static TextView text(Context app, String words, int size, int colour, Typeface face) {
        TextView view = new TextView(app);
        view.setText(words);
        view.setTextSize(size);
        view.setTextColor(colour);
        view.setTypeface(face);
        return view;
    }

    static TextView button(Context app, String words, int colour, int fill, int stroke, Typeface face) {
        TextView view = text(app, words, 15, colour, face);
        view.setGravity(Gravity.CENTER);
        view.setBackground(shape(fill, stroke, dp(app, 16), stroke == 0 ? 0 : dp(app, 1)));
        view.setClickable(true);
        view.setFocusable(true);
        return view;
    }

    static GradientDrawable shape(int fill, int stroke, int radius, int strokeWidth) {
        GradientDrawable drawable = new GradientDrawable();
        drawable.setColor(fill);
        drawable.setCornerRadius(radius);
        if (strokeWidth > 0) {
            drawable.setStroke(strokeWidth, stroke);
        }
        return drawable;
    }

    static int dp(Context app, int value) {
        return Math.round(value * app.getResources().getDisplayMetrics().density);
    }

    // ---- without the permission to draw over apps ----

    private static void notify(Context app, String key, Callers.Caller caller) {
        NotificationManager manager = app.getSystemService(NotificationManager.class);
        manager.createNotificationChannel(new NotificationChannel(CHANNEL, Words.of(app, "App requests"),
                NotificationManager.IMPORTANCE_HIGH));
        PackageManager packages = app.getPackageManager();
        CharSequence label = caller.packageName;
        try {
            label = packages.getApplicationLabel(packages.getApplicationInfo(caller.packageName, 0));
        } catch (PackageManager.NameNotFoundException e) {
            // Named by its package.
        }
        PendingIntent open = PendingIntent.getActivity(app, 0,
                new Intent(Settings.ACTION_MANAGE_OVERLAY_PERMISSION, android.net.Uri.parse("package:" + app.getPackageName())),
                PendingIntent.FLAG_IMMUTABLE);
        List<String> routes = routes(packages, caller);
        Notification notification = new Notification.Builder(app, CHANNEL)
                .setSmallIcon(R.drawable.ic_notification)
                .setContentTitle(Words.of(app, "{app} wants to use the privileged service", "app", label.toString()))
                .setContentText((routes.isEmpty() ? "" : Words.of(app, "via {api}", "api", String.join(", ", routes)) + ". ")
                        + Words.of(app, "Let Athena draw over apps to answer in a panel."))
                .setOnlyAlertOnce(true)
                .setContentIntent(open)
                .setAutoCancel(true)
                .addAction(action(app, key, DENY, Words.of(app, "Deny")))
                .addAction(action(app, key, HOUR, Words.of(app, "One hour")))
                .addAction(action(app, key, ALWAYS, Words.of(app, "Always")))
                .build();
        manager.notify(CHANNEL, key.hashCode(), notification);
    }

    private static Notification.Action action(Context app, String key, int how, String words) {
        Intent intent = new Intent(ACTION_ANSWER).setClass(app, PanelReceiver.class)
                .putExtra("key", key).putExtra("how", how);
        PendingIntent pending = PendingIntent.getBroadcast(app, key.hashCode() * 3 + how, intent,
                PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
        return new Notification.Action.Builder(null, words, pending).build();
    }
}
