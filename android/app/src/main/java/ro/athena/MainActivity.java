package ro.athena;

import dev.xen.ui.XenActivity;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.pm.PackageManager;
import android.content.res.Configuration;

// NativeActivity owns the surface. The Java class loader must also know the
// library before the editor can deliver JNI callbacks, even with hosting off.
public class MainActivity extends XenActivity {
    static { System.loadLibrary("athena_android"); }

    private boolean startAfterWirelessSettings;

    private static android.view.View findSurface(android.view.View view) {
        if (view instanceof android.view.SurfaceView) {
            return view;
        }
        if (view instanceof android.view.ViewGroup) {
            android.view.ViewGroup group = (android.view.ViewGroup) view;
            for (int i = 0; i < group.getChildCount(); i++) {
                android.view.View found = findSurface(group.getChildAt(i));
                if (found != null) {
                    return found;
                }
            }
        }
        return null;
    }

    @Override
    protected void onCreate(android.os.Bundle state) {
        super.onCreate(state);
        // Finding other Athena devices on the network, and being found while the host is on (see Multicast).
        Multicast.hold(this);
        android.view.View decor = getWindow().getDecorView();
        decor.post(() -> {
            android.view.View surface = findSurface(decor);
            if (surface != null) {
                surface.setFocusable(true);
                surface.setFocusableInTouchMode(true);
                surface.requestFocus();
            }
        });
        if (state == null) cameBy(getIntent());
    }

    @Override
    protected void onNewIntent(android.content.Intent intent) {
        super.onNewIntent(intent);
        cameBy(intent);
    }

    /** Who asks to pair is shown to a person who pressed that notification; not again when the window comes back from the
     *  recent ones, with the same intent. */
    private void cameBy(android.content.Intent intent) {
        boolean again = (intent.getFlags() & android.content.Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) != 0;
        if (!again && HostService.ACTION_ASKED.equals(intent.getAction())) {
            HostService.pressed(getFilesDir().getAbsolutePath());
        }
    }

    public boolean reducedMotion() {
        return !android.animation.ValueAnimator.areAnimatorsEnabled();
    }

    @Override
    protected void onResume() {
        super.onResume();
        HostService.resumed(this);
        // Back from a page of the system (drawing over apps, Wireless debugging): what the window shows is read again.
        ManagerLink.refresh(this);
        // Back from drawing over apps, asked for by a first Pair: pairing goes on, whatever was answered there.
        if (pairingAfterOverlay) {
            pairingAfterOverlay = false;
            continuePairing();
        } else if (startAfterWirelessSettings) {
            startAfterWirelessSettings = false;
            if (getApplication() instanceof WirelessPolicy policy && policy.enabled()
                    && !policy.debuggingOff() && ManagerLink.currentServer() == null) {
                Starter.startWireless(this);
            }
        }
    }

    @Override
    public void onWindowFocusChanged(boolean focused) {
        super.onWindowFocusChanged(focused);
        if (focused) HostService.windowFocused(this);
    }

    @Override
    protected void onPause() {
        HostService.paused();
        super.onPause();
    }

    /** Declared compatibility APIs, or an empty string when Android cannot identify them. */
    public String appApis(String packageName) {
        return String.join(",", PermissionPanel.apis(getPackageManager(), packageName));
    }

    /** Other apps' privileged services as last seen, "pid package name" per line (the name the launcher shows), or null
     *  before the first look or without Athena's process. Never waits: called by Rust while it draws. */
    public String serviceRivals() {
        return ManagerLink.rivalsSeen(this);
    }

    /** How Android says Athena ended, see {@link Endings}. Called by Rust. */
    public String endings() {
        return Endings.of(this);
    }

    /** The Shizuku/Stellar managers installed, comma separated ("Stellar"). Called by Rust. */
    public String installedManagers() {
        return String.join(",", RivalNotice.installed(this));
    }

    /** The person asked to stop the other services; how many were told to end. Called by Rust. */
    public int stopRivals() {
        return RivalNotice.stopAll(this);
    }

    /** Opens the app `packageName`, the owner of a service running beside Athena's, where that service is stopped or
     *  started. Called by Rust. */
    public void openManager(String packageName) {
        android.content.Intent launch = getPackageManager().getLaunchIntentForPackage(packageName);
        if (launch != null) {
            runOnUiThread(() -> startActivity(launch));
        }
    }

    /** Opens an https address in the browser, at the person's press; false when no app can show it. Called by Rust. */
    public boolean openUrl(String url) {
        if (url == null || !url.startsWith("https://")) {
            return false;
        }
        try {
            startActivity(new android.content.Intent(android.content.Intent.ACTION_VIEW, android.net.Uri.parse(url)));
            return true;
        } catch (android.content.ActivityNotFoundException none) {
            return false;
        }
    }

    /** Gives Android the newer Athena that is in the file at `path`; false when it does not take it. Called by Rust. */
    public boolean installNewer(String path) {
        try {
            NewerAthena.give(this, new java.io.File(path));
            return true;
        } catch (java.io.IOException | RuntimeException e) {
            android.util.Log.w("athena", "newer Athena not given to Android", e);
            return false;
        }
    }

    /** What the privileged process says it is (see ManagerLink), or null when none is connected. Called by Rust. */
    public String serviceState() {
        return ManagerLink.state();
    }

    /** The apps attached to the privileged process, "uid pid package api" per line, or null. Called by Rust. */
    public String serviceClients() {
        return ManagerLink.clients();
    }

    /** The person asked the privileged process to end. Called by Rust. */
    public void stopService() {
        if (Starter.starting()) return;
        ManagerLink.stopServer();
        Starter.stopped(this);
    }

    /** "restart" reloads the connected service; "wireless" and "root" start it. False while another start runs. */
    public boolean startService(String method) {
        if ("restart".equals(method)) return Starter.restart(this);
        if ("root".equals(method)) return Starter.startRoot(this);
        if (Starter.starting()) return false;
        if (getApplication() instanceof WirelessPolicy policy && policy.enabled() && policy.debuggingOff()) {
            runOnUiThread(() -> {
                if (!startAfterWirelessSettings && hasWindowFocus() && policy.enabled()) {
                    startAfterWirelessSettings = openWirelessSettings();
                }
            });
            return true;
        }
        return Starter.startWireless(this);
    }

    public boolean serviceStarting() {
        return Starter.starting();
    }

    /** Null when this distribution does not offer restoration. Called by Rust. */
    public String wirelessRestore() {
        return getApplication() instanceof WirelessPolicy policy ? Boolean.toString(policy.enabled()) : null;
    }

    public void configureWirelessRestore() {
        runOnUiThread(() -> {
            if (hasWindowFocus() && getApplication() instanceof WirelessPolicy policy) policy.configure(this);
        });
    }

    /** Where the last start is, one line, or null. Called by Rust. */
    public String startProgress() {
        return Starter.progress();
    }

    /** Whether su is on this phone. Called by Rust. */
    public boolean rootAvailable() {
        return Starter.rootAvailable();
    }

    /** Whether Athena may draw an app's request over the screen (PermissionPanel). Called by Rust. */
    public boolean overlayAllowed() {
        return android.provider.Settings.canDrawOverlays(this);
    }

    /** Opens the system's page where the person lets Athena draw over other apps. Called by Rust. */
    public void openOverlaySettings() {
        runOnUiThread(() -> startActivity(new android.content.Intent(android.provider.Settings.ACTION_MANAGE_OVERLAY_PERMISSION,
                android.net.Uri.parse("package:" + getPackageName()))));
    }

    /** How the system treats Athena without its window: 0 unrestricted, 1 optimised, 2 restricted. Called by Rust. */
    public int batteryUse() {
        return HostService.batteryUse(this);
    }

    /**
     * Opens Athena's page in the system's settings, where the person chooses how it may use the battery. It is that page and
     * not the direct request, which the store of applications limits to a few kinds of program. Called by Rust.
     */
    public void openBatterySettings() {
        runOnUiThread(() -> startActivity(new android.content.Intent(android.provider.Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                android.net.Uri.parse("package:" + getPackageName()))));
    }

    /**
     * Opens the system's battery page: on a phone whose maker added a battery manager of its own, that is where an app is
     * allowed to run in the background. Athena's own page (above) where no such page answers. Called by Rust.
     */
    public void openBatteryManager() {
        runOnUiThread(() -> {
            try {
                startActivity(new android.content.Intent(android.content.Intent.ACTION_POWER_USAGE_SUMMARY));
            } catch (android.content.ActivityNotFoundException e) {
                openBatterySettings();
            }
        });
    }

    /** The request code of the notification permission asked for by Pair: pairing goes on once it is answered. */
    private static final int PAIRING_NOTIFICATIONS = 2;
    /** Pair sent the person to drawing over apps; pairing goes on when the window is back. */
    private boolean pairingAfterOverlay;
    /** Drawing over apps was asked for by Pair since the window opened: it is asked once, never in a loop. */
    private boolean overlayAskedForPairing;

    /** Begin pairing with this phone's wireless debugging: the pairing service and its notification, then the Wireless debugging
     *  page of Settings (or Developer options where the system does not open it directly). The code is typed in that
     *  notification, so notifications are asked for first, and Settings opens only after the answer: opened at once, it covers
     *  the system's question and the notification is never shown. Called by Rust. */
    public void beginPairing() {
        runOnUiThread(() -> {
            if (android.os.Build.VERSION.SDK_INT >= 33
                    && checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
                requestPermissions(new String[] {android.Manifest.permission.POST_NOTIFICATIONS}, PAIRING_NOTIFICATIONS);
                return;
            }
            continuePairing();
        });
    }

    @Override
    public void onRequestPermissionsResult(int request, String[] permissions, int[] results) {
        super.onRequestPermissionsResult(request, permissions, results);
        if (request == PAIRING_NOTIFICATIONS) {
            continuePairing();
        }
    }

    /** Pairing after notifications were answered: where they are off (refused now or blocked earlier), the system's
     *  notification page for Athena opens instead, since the code has nowhere else to be typed. */
    private void continuePairing() {
        android.app.NotificationManager notifications = getSystemService(android.app.NotificationManager.class);
        if (!notifications.areNotificationsEnabled()) {
            android.widget.Toast.makeText(this,
                    Words.of(this, "Pairing needs Athena's notifications: turn them on, then press Pair again."),
                    android.widget.Toast.LENGTH_LONG).show();
            startActivity(new android.content.Intent(android.provider.Settings.ACTION_APP_NOTIFICATION_SETTINGS)
                    .putExtra(android.provider.Settings.EXTRA_APP_PACKAGE, getPackageName()));
            return;
        }
        // A first pairing ends with Athena coming forward by itself to start its service; from the background the system lets
        // only an app that may draw over others do that, so the first Pair asks for it once (it also shows apps' requests).
        if (!Starter.paired(getFilesDir().getAbsolutePath()) && !android.provider.Settings.canDrawOverlays(this)
                && !overlayAskedForPairing) {
            overlayAskedForPairing = true;
            pairingAfterOverlay = true;
            android.widget.Toast.makeText(this,
                    Words.of(this, "Allow Athena over other apps, so it opens by itself once paired."),
                    android.widget.Toast.LENGTH_LONG).show();
            startActivity(new android.content.Intent(android.provider.Settings.ACTION_MANAGE_OVERLAY_PERMISSION,
                    android.net.Uri.parse("package:" + getPackageName())));
            return;
        }
        PairingService.begin(this);
        openWirelessSettings();
    }

    boolean openWirelessSettings() {
        // The Wireless debugging page has no public action; Settings opens it as the preferences of its own quick-settings
        // tile. Where that is refused, Developer options opens with the Wireless debugging row highlighted.
        android.content.Intent wireless = new android.content.Intent(android.service.quicksettings.TileService.ACTION_QS_TILE_PREFERENCES)
                .setPackage("com.android.settings")
                .putExtra(android.content.Intent.EXTRA_COMPONENT_NAME, new android.content.ComponentName("com.android.settings",
                        "com.android.settings.development.qstile.DevelopmentTiles$WirelessDebugging"))
                .addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK);
        try {
            startActivity(wireless);
        } catch (RuntimeException e) {
            try {
                startActivity(new android.content.Intent(android.provider.Settings.ACTION_APPLICATION_DEVELOPMENT_SETTINGS)
                        .putExtra(":settings:fragment_args_key", "toggle_adb_wireless")
                        .addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK));
            } catch (RuntimeException unavailable) {
                android.widget.Toast.makeText(this,
                        Words.of(this, "Open Developer options and enable Wireless debugging."),
                        android.widget.Toast.LENGTH_LONG).show();
                return false;
            }
        }
        return true;
    }

    /** Called from Rust (java.rs). The text is what a person pressed Copy on: a key or a command, never a secret. */
    public void copyText(String text) {
        runOnUiThread(() -> {
            ClipboardManager clipboard = (ClipboardManager) getSystemService(CLIPBOARD_SERVICE);
            clipboard.setPrimaryClip(ClipData.newPlainText("Athena", text));
        });
    }

    /**
     * Called from Rust (java.rs). Whether the system is in its dark mode now, from the activity's own resources. The native
     * activity keeps the configuration it was started with and does not see this change, so Rust asks here.
     */
    public boolean isNightMode() {
        int night = getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK;
        return night == Configuration.UI_MODE_NIGHT_YES;
    }

    /** Called from Rust (java.rs). The launcher icon of an installed app as a 96-pixel PNG, or null when the system will not say. */
    public byte[] appIcon(String packageName) {
        try {
            android.graphics.drawable.Drawable icon = PermissionPanel.launcherIcon(getPackageManager(), packageName);
            int size = 96;
            android.graphics.Bitmap bitmap = android.graphics.Bitmap.createBitmap(size, size, android.graphics.Bitmap.Config.ARGB_8888);
            android.graphics.Canvas canvas = new android.graphics.Canvas(bitmap);
            icon.setBounds(0, 0, size, size);
            icon.draw(canvas);
            java.io.ByteArrayOutputStream png = new java.io.ByteArrayOutputStream();
            try {
                return bitmap.compress(android.graphics.Bitmap.CompressFormat.PNG, 100, png) ? png.toByteArray() : null;
            } finally {
                bitmap.recycle();
            }
        } catch (PackageManager.NameNotFoundException | RuntimeException e) {
            return null;
        }
    }

    /** Called from Rust (java.rs). The name the launcher shows for an installed app, or null when the system will not say. */
    public String appLabel(String packageName) {
        try {
            PackageManager packages = getPackageManager();
            return packages.getApplicationLabel(packages.getApplicationInfo(packageName, 0)).toString();
        } catch (PackageManager.NameNotFoundException | RuntimeException e) {
            return null;
        }
    }

    /**
     * Called from Rust (java.rs). The host was switched on or off: with the person's choice to keep it running, the service that
     * holds the process and shows its notification is started or taken away. The first time,
     * the system is asked to allow notifications, which it requires to be able to show that one.
     */
    public void hostService(boolean on) {
        runOnUiThread(() -> {
            HostService.request(this, on);
            if (on && android.os.Build.VERSION.SDK_INT >= 33
                    && checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
                requestPermissions(new String[] {android.Manifest.permission.POST_NOTIFICATIONS}, 1);
            }
        });
    }

    private static final int PICK_FILE = 7302;
    private int fileLimit;

    /** Implemented in Rust (java.rs). `problem` is null, or what went wrong: "nobody" to choose with, "large" or "unread". */
    private static native void filePicked(byte[] bytes, String problem);

    /** Called from Rust (java.rs): the person is to choose a file of at most `limit` bytes. `title` is over the choice. */
    public void pickFile(int limit, String title) {
        runOnUiThread(() -> {
            fileLimit = limit;
            // Providers often label fonts and language files as generic binary data. Whoever takes the file looks at what it is.
            android.content.Intent pick = new android.content.Intent(android.content.Intent.ACTION_GET_CONTENT)
                    .setType("*/*").addCategory(android.content.Intent.CATEGORY_OPENABLE);
            try {
                startActivityForResult(android.content.Intent.createChooser(pick, title), PICK_FILE);
            } catch (RuntimeException e) {
                filePicked(null, "nobody");
            }
        });
    }

    private void readFile(android.net.Uri uri, int limit) {
        try (java.io.InputStream in = getContentResolver().openInputStream(uri)) {
            if (in == null) throw new java.io.IOException();
            java.io.ByteArrayOutputStream bytes = new java.io.ByteArrayOutputStream();
            byte[] buffer = new byte[16384];
            for (int n; (n = in.read(buffer)) != -1; ) {
                if (n > limit - bytes.size()) {
                    filePicked(null, "large");
                    return;
                }
                bytes.write(buffer, 0, n);
            }
            filePicked(bytes.toByteArray(), null);
        } catch (java.io.IOException | RuntimeException e) {
            filePicked(null, "unread");
        }
    }

    private static final int SAVE_FILE = 7303;
    /** What is saved once the person said where. The activity can be made anew in between. */
    private static volatile byte[] toSave;

    /** Implemented in Rust (java.rs): a file was not saved. `problem` is "nobody" to choose with, or "unwritten". */
    private static native void fileUnsaved(String problem);

    /** Called from Rust (java.rs): the person says where `bytes` are saved, by the name `name` or another. */
    public void saveFile(String name, byte[] bytes) {
        runOnUiThread(() -> {
            toSave = bytes;
            String ending = name.substring(name.lastIndexOf('.') + 1).toLowerCase(java.util.Locale.ROOT);
            String type = android.webkit.MimeTypeMap.getSingleton().getMimeTypeFromExtension(ending);
            android.content.Intent save = new android.content.Intent(android.content.Intent.ACTION_CREATE_DOCUMENT)
                    .setType(type == null ? "application/octet-stream" : type)
                    .addCategory(android.content.Intent.CATEGORY_OPENABLE)
                    .putExtra(android.content.Intent.EXTRA_TITLE, name);
            try {
                startActivityForResult(save, SAVE_FILE);
            } catch (RuntimeException e) {
                toSave = null;
                fileUnsaved("nobody");
            }
        });
    }

    private void writeFile(android.net.Uri uri, byte[] bytes) {
        try (java.io.OutputStream out = getContentResolver().openOutputStream(uri, "wt")) {
            if (out == null) throw new java.io.IOException();
            out.write(bytes);
        } catch (java.io.IOException | RuntimeException e) {
            fileUnsaved("unwritten");
        }
    }

    /** Called from Rust (java.rs): starts the process of a page of an extension. The descriptor to speak with it over. */
    public int startExtension(long id) throws java.io.IOException {
        return ExtensionHost.start(getApplicationContext(), id);
    }

    /** Called from Rust (java.rs). */
    public void endExtension(long id) {
        ExtensionHost.end(getApplicationContext(), id);
    }

    /** The request code of the picture the person chooses for this phone's profile. */
    private static final int PICK_PICTURE = 7301;
    /** The side of a profile picture, as Rust keeps it (`profile::SIDE`). */
    private static final int PICTURE_SIDE = 128;

    /**
     * Rust keeps `rgba` (PICTURE_SIDE square, straight RGBA) as this phone's profile picture; the words of what went
     * wrong, or null.
     */
    private static native String profilePicture(String filesDirectory, byte[] rgba);

    /** Called from Rust (java.rs): the person pressed Choose picture. The system's own chooser; no permission is needed. */
    public void pickPicture() {
        runOnUiThread(() -> {
            android.content.Intent pick = new android.content.Intent(android.content.Intent.ACTION_GET_CONTENT)
                    .setType("image/*")
                    .addCategory(android.content.Intent.CATEGORY_OPENABLE);
            try {
                startActivityForResult(android.content.Intent.createChooser(pick, Words.of(this, "Choose a picture")), PICK_PICTURE);
            } catch (RuntimeException e) {
                android.widget.Toast.makeText(this, Words.of(this, "No app here can choose a picture."), android.widget.Toast.LENGTH_LONG).show();
            }
        });
    }

    private static final int TERMINAL_FILE = 18420, TERMINAL_VOICE = 18421;
    private final java.util.concurrent.atomic.AtomicReference<String> terminalResult =
            new java.util.concurrent.atomic.AtomicReference<>();
    private volatile String terminalRequest;

    public String takeTerminalResult() { return terminalResult.getAndSet(null); }
    public String terminalFile() { return terminalPicker(TERMINAL_FILE); }
    public String terminalVoice() { return terminalPicker(TERMINAL_VOICE); }

    private synchronized String terminalPicker(int request) {
        if (terminalRequest != null) return null;
        String id = java.util.UUID.randomUUID().toString();
        terminalRequest = id;
        terminalResult.set(null);
        runOnUiThread(() -> {
            android.content.Intent intent;
            if (request == TERMINAL_FILE) {
                intent = new android.content.Intent(android.content.Intent.ACTION_OPEN_DOCUMENT)
                        .addCategory(android.content.Intent.CATEGORY_OPENABLE).setType("*/*");
            } else {
                intent = new android.content.Intent(android.speech.RecognizerIntent.ACTION_RECOGNIZE_SPEECH)
                        .putExtra(android.speech.RecognizerIntent.EXTRA_LANGUAGE_MODEL,
                                android.speech.RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
                        .putExtra(android.speech.RecognizerIntent.EXTRA_PREFER_OFFLINE, true);
            }
            try { startActivityForResult(intent, request); }
            catch (RuntimeException unavailable) {
                completeTerminal(id, "!" + (request == TERMINAL_FILE ? Words.of(this, "File picker unavailable")
                        : Words.of(this, "Speech recognition unavailable")));
            }
        });
        return id;
    }

    private synchronized void completeTerminal(String id, String value) {
        if (!id.equals(terminalRequest)) return;
        terminalResult.set(id + ":" + value);
        terminalRequest = null;
    }

    private void readTerminalFile(String id, android.net.Uri uri) {
        try (java.io.InputStream in = getContentResolver().openInputStream(uri)) {
            if (in == null) throw new java.io.IOException();
            java.io.ByteArrayOutputStream data = new java.io.ByteArrayOutputStream();
            byte[] buf = new byte[16384];
            for (int n; (n = in.read(buf)) >= 0;) {
                if (data.size() + n > 4 * 1024 * 1024) {
                    completeTerminal(id, "!" + Words.of(this, "Choose a file up to 4 MiB"));
                    return;
                }
                data.write(buf, 0, n);
            }
            completeTerminal(id, "+" + android.util.Base64.encodeToString(data.toByteArray(), android.util.Base64.NO_WRAP));
        } catch (java.io.IOException | RuntimeException e) {
            completeTerminal(id, "!" + Words.of(this, "Could not read the selected file"));
        }
    }

    @Override
    protected void onActivityResult(int request, int result, android.content.Intent data) {
        super.onActivityResult(request, result, data);
        if (request == TERMINAL_FILE || request == TERMINAL_VOICE) {
            String id = terminalRequest;
            if (id == null) return;
            if (result != RESULT_OK || data == null) completeTerminal(id, "");
            else if (request == TERMINAL_VOICE) {
                java.util.List<String> words = data.getStringArrayListExtra(android.speech.RecognizerIntent.EXTRA_RESULTS);
                completeTerminal(id, words == null || words.isEmpty() ? "" : "=" + words.get(0));
            } else if (data.getData() != null && "content".equals(data.getData().getScheme())) {
                android.net.Uri uri = data.getData();
                new Thread(() -> readTerminalFile(id, uri), "terminal-file").start();
            } else completeTerminal(id, "!" + Words.of(this, "Invalid file selection"));
            return;
        }
        if (request == PICK_FILE) {
            android.net.Uri uri = result == RESULT_OK && data != null ? data.getData() : null;
            if (uri == null) {
                filePicked(null, null);
            } else {
                int limit = fileLimit;
                new Thread(() -> readFile(uri, limit), "athena-file").start();
            }
            return;
        }
        if (request == SAVE_FILE) {
            android.net.Uri uri = result == RESULT_OK && data != null ? data.getData() : null;
            byte[] bytes = toSave;
            toSave = null;
            if (uri != null && bytes != null) new Thread(() -> writeFile(uri, bytes), "athena-save").start();
            return;
        }
        if (request != PICK_PICTURE || result != RESULT_OK || data == null || data.getData() == null) {
            return;
        }
        android.net.Uri uri = data.getData();
        String files = getFilesDir().getAbsolutePath();
        new Thread(() -> {
            byte[] rgba = squarePicture(uri);
            String problem = rgba == null ? Words.of(this, "That picture could not be read.") : profilePicture(files, rgba);
            if (problem != null) {
                runOnUiThread(() -> android.widget.Toast.makeText(this, problem, android.widget.Toast.LENGTH_LONG).show());
            }
        }, "athena-picture").start();
    }

    /**
     * The middle square of the picture at `uri`, PICTURE_SIDE across, as straight RGBA; null when it cannot be read. The
     * picture is decoded at a reduced size from the start (its sides are read first), so a large photograph costs little.
     */
    private byte[] squarePicture(android.net.Uri uri) {
        android.content.ContentResolver resolver = getContentResolver();
        android.graphics.BitmapFactory.Options bounds = new android.graphics.BitmapFactory.Options();
        bounds.inJustDecodeBounds = true;
        try (java.io.InputStream in = resolver.openInputStream(uri)) {
            if (in == null) return null;
            android.graphics.BitmapFactory.decodeStream(in, null, bounds);
        } catch (java.io.IOException | RuntimeException e) {
            return null;
        }
        int shortest = Math.min(bounds.outWidth, bounds.outHeight);
        if (shortest <= 0) return null;
        android.graphics.BitmapFactory.Options decode = new android.graphics.BitmapFactory.Options();
        decode.inSampleSize = 1;
        while (shortest / (decode.inSampleSize * 2) >= PICTURE_SIDE) decode.inSampleSize *= 2;
        decode.inPreferredConfig = android.graphics.Bitmap.Config.ARGB_8888;
        android.graphics.Bitmap full;
        try (java.io.InputStream in = resolver.openInputStream(uri)) {
            if (in == null) return null;
            full = android.graphics.BitmapFactory.decodeStream(in, null, decode);
        } catch (java.io.IOException | RuntimeException | OutOfMemoryError e) {
            return null;
        }
        if (full == null) return null;
        int side = Math.min(full.getWidth(), full.getHeight());
        android.graphics.Bitmap square = android.graphics.Bitmap.createBitmap(full,
                (full.getWidth() - side) / 2, (full.getHeight() - side) / 2, side, side);
        android.graphics.Bitmap small = android.graphics.Bitmap.createScaledBitmap(square, PICTURE_SIDE, PICTURE_SIDE, true);
        int[] argb = new int[PICTURE_SIDE * PICTURE_SIDE];
        small.getPixels(argb, 0, PICTURE_SIDE, 0, 0, PICTURE_SIDE, PICTURE_SIDE);
        byte[] rgba = new byte[argb.length * 4];
        for (int i = 0; i < argb.length; i++) {
            int pixel = argb[i];
            rgba[i * 4] = (byte) (pixel >> 16);
            rgba[i * 4 + 1] = (byte) (pixel >> 8);
            rgba[i * 4 + 2] = (byte) pixel;
            rgba[i * 4 + 3] = (byte) (pixel >>> 24);
        }
        return rgba;
    }
}
