package ro.athena;

import android.app.Activity;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.ColorDrawable;
import android.os.Bundle;
import android.view.Gravity;
import android.view.View;
import android.view.Window;
import android.view.WindowManager;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

// The person chooses which of their devices an app may reach, for one service, or which may reach what the app offers. The app starts it from its own screen with the
// intent `ConnectionsService.choose` gave it, and learns only the device that is chosen: neither the others nor how many there are.
public class ChooseDeviceActivity extends Activity {
    static {
        System.loadLibrary("athena_android");
    }

    /** The paired devices as JSON, those that offer the service first; empty when it is no name the app can ask for. */
    private static native String choices(int user, String packageName, String certificate, String service, String files,
            boolean offered);

    private static native boolean allow(int user, String packageName, String certificate, String device, String service,
            String files, boolean offered);

    /** The devices that answered, each with whether it offers the service now, as JSON. Waits for them. */
    private static native String askOffers(String service, String files);

    private final Map<String, TextView> unoffered = new HashMap<>();
    private ConnectionsService.Question question;
    private JSONObject chosen;

    /** Null when the service is not a name the app can ask for. */
    static JSONArray rows(Context context, ConnectionsService.Question question) {
        Callers.Caller caller = question.caller();
        String rows = choices(caller.user, caller.packageName, caller.certificate, question.service(),
                context.getFilesDir().getAbsolutePath(), question.offered());
        try {
            return rows.isEmpty() ? null : new JSONArray(rows);
        } catch (JSONException impossible) {
            throw new IllegalStateException(impossible);
        }
    }

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        requestWindowFeature(Window.FEATURE_NO_TITLE);
        setResult(RESULT_CANCELED);
        String name = getIntent().getData() == null ? null : getIntent().getData().getSchemeSpecificPart();
        question = ConnectionsService.take(name);
        JSONArray rows = question == null ? null : rows(this, question);
        if (rows == null) {
            // Asked before Athena was stopped, or twice: the app asks again.
            finish();
            return;
        }
        try {
            setContentView(card(rows));
        } catch (JSONException impossible) {
            throw new IllegalStateException(impossible);
        }
        // As wide as the panel of a request, and the window behind the card is not seen.
        int width = Math.min(getResources().getDisplayMetrics().widthPixels - PermissionPanel.dp(this, 40),
                PermissionPanel.dp(this, 420));
        getWindow().setLayout(width, WindowManager.LayoutParams.WRAP_CONTENT);
        getWindow().setBackgroundDrawable(new ColorDrawable(Color.TRANSPARENT));
        // Nobody else is asked in the place of the person by a window drawn over this one.
        getWindow().getDecorView().setFilterTouchesWhenObscured(true);
        if (!unoffered.isEmpty()) {
            ask();
        }
    }

    private void ask() {
        String service = question.service();
        String files = getFilesDir().getAbsolutePath();
        new Thread(() -> {
            String answers = askOffers(service, files);
            runOnUiThread(() -> {
                try {
                    JSONArray rows = new JSONArray(answers);
                    for (int i = 0; i < rows.length(); i++) {
                        TextView not = unoffered.get(rows.getJSONObject(i).getString("device"));
                        if (not != null && !rows.getJSONObject(i).getBoolean("offers")) {
                            not.setVisibility(View.VISIBLE);
                        }
                    }
                } catch (JSONException impossible) {
                    throw new IllegalStateException(impossible);
                }
            });
        }, "athena-offers").start();
    }

    private ScrollView card(JSONArray rows) throws JSONException {
        boolean dark = (getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK)
                == Configuration.UI_MODE_NIGHT_YES;
        int[] c = PermissionPanel.opaque(this, dark);
        Typeface face = Typeface.create("sans-serif", Typeface.NORMAL);
        Typeface bold = Typeface.create("sans-serif-medium", Typeface.NORMAL);
        PackageManager packages = getPackageManager();
        Callers.Caller caller = question.caller();

        LinearLayout card = new LinearLayout(this);
        card.setOrientation(LinearLayout.VERTICAL);
        card.setGravity(Gravity.CENTER_HORIZONTAL);
        int side = PermissionPanel.dp(this, 22);
        card.setPadding(side, side, side, side);

        ImageView image = new ImageView(this);
        CharSequence label = caller.packageName;
        try {
            label = packages.getApplicationLabel(packages.getApplicationInfo(caller.packageName, 0));
            image.setImageDrawable(PermissionPanel.launcherIcon(packages, caller.packageName));
        } catch (PackageManager.NameNotFoundException | RuntimeException unavailable) {
            image.setImageDrawable(packages.getDefaultActivityIcon());
        }
        int icon = PermissionPanel.dp(this, 56);
        card.addView(image, new LinearLayout.LayoutParams(icon, icon));

        TextView title = PermissionPanel.text(this, label.toString(), 22, c[4], bold);
        title.setGravity(Gravity.CENTER);
        card.addView(title, below(12));
        TextView ask = PermissionPanel.text(this, question.offered()
                ? Words.of(this, "wants to let one of your devices reach {service} on this phone", "service", question.service())
                : Words.of(this, "wants to reach {service} on one of your devices", "service", question.service()),
                15, c[5], face);
        ask.setGravity(Gravity.CENTER);
        card.addView(ask, below(2));

        // Who it is, for telling two apps of one name apart.
        LinearLayout facts = new LinearLayout(this);
        facts.setOrientation(LinearLayout.VERTICAL);
        facts.addView(PermissionPanel.fact(this, Words.of(this, "Package"), caller.packageName, c));
        facts.addView(PermissionPanel.fact(this, Words.of(this, "Signed by"), PermissionPanel.signer(caller.certificate), c));
        card.addView(facts, below(14));

        TextView allow = PermissionPanel.button(this, Words.of(this, "Allow"), c[7], c[6], 0, bold);
        allow.setEnabled(false);
        allow.setAlpha(0.4f);
        List<LinearLayout> drawn = new ArrayList<>();
        for (int i = 0; i < rows.length(); i++) {
            JSONObject device = rows.getJSONObject(i);
            LinearLayout row = new LinearLayout(this);
            row.setOrientation(LinearLayout.VERTICAL);
            int inside = PermissionPanel.dp(this, 14);
            row.setPadding(inside, inside, inside, inside);
            row.setBackground(row(c, false));
            boolean every = device.getString("device").isEmpty();
            row.addView(PermissionPanel.text(this, every ? Words.of(this, "All my paired devices") : device.getString("name"),
                    16, c[4], bold));
            if (every) {
                row.addView(PermissionPanel.text(this,
                        Words.of(this, "Also those you pair later. The app reaches them, and they reach it."), 13, c[5], face));
            }
            if (!device.getBoolean("offers")) {
                // What it said last may be old: this is shown once it says so now.
                TextView not = PermissionPanel.text(this, Words.of(this, "Has not offered this to your phone"), 13, c[5], face);
                not.setVisibility(View.GONE);
                unoffered.put(device.getString("device"), not);
                row.addView(not);
            }
            row.setClickable(true);
            row.setFocusable(true);
            row.setOnClickListener(pressed -> {
                chosen = device;
                for (LinearLayout other : drawn) {
                    other.setBackground(row(c, other == pressed));
                    other.setSelected(other == pressed);
                }
                allow.setEnabled(true);
                allow.setAlpha(1f);
            });
            drawn.add(row);
            card.addView(row, below(10));
        }
        if (rows.length() == 0) {
            TextView none = PermissionPanel.text(this,
                    question.offered()
                            ? Words.of(this, "None of your devices can reach this phone yet. Pair with it from that device first.")
                            : Words.of(this, "No device is paired with this phone yet. Pair one in Athena first."),
                    15, c[4], face);
            none.setGravity(Gravity.CENTER);
            card.addView(none, below(14));
        }
        TextView after = PermissionPanel.text(this, question.offered()
                ? Words.of(this, "Only what you choose is let in. You can take this back in Athena, under Access.")
                : Words.of(this, "It learns only of what you choose. You can take this back in Athena, under Access."),
                13, c[5], face);
        after.setGravity(Gravity.CENTER);
        card.addView(after, below(14));

        LinearLayout buttons = new LinearLayout(this);
        TextView deny = PermissionPanel.button(this, Words.of(this, "Cancel"), c[4], c[2], c[3], bold);
        int high = PermissionPanel.dp(this, 48);
        buttons.addView(deny, new LinearLayout.LayoutParams(0, high, 1f));
        if (rows.length() > 0) {
            LinearLayout.LayoutParams at = new LinearLayout.LayoutParams(0, high, 1f);
            at.leftMargin = PermissionPanel.dp(this, 8);
            buttons.addView(allow, at);
        }
        card.addView(buttons, below(18));
        deny.setOnClickListener(pressed -> finish());
        allow.setOnClickListener(pressed -> answer());

        ScrollView screen = new ScrollView(this);
        screen.setBackground(PermissionPanel.shape(c[1], c[3], PermissionPanel.dp(this, 28), PermissionPanel.dp(this, 1)));
        screen.addView(card);
        return screen;
    }

    private android.graphics.drawable.Drawable row(int[] c, boolean selected) {
        return PermissionPanel.shape(c[2], selected ? c[6] : c[3], PermissionPanel.dp(this, 14),
                PermissionPanel.dp(this, selected ? 2 : 1));
    }

    private LinearLayout.LayoutParams below(int space) {
        LinearLayout.LayoutParams at = new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT);
        at.topMargin = PermissionPanel.dp(this, space);
        return at;
    }

    private void answer() {
        Callers.Caller caller = question.caller();
        String device = chosen.optString("device");
        if (allow(caller.user, caller.packageName, caller.certificate, device, question.service(),
                getFilesDir().getAbsolutePath(), question.offered())) {
            setResult(RESULT_OK, new Intent().putExtra("device", device).putExtra("name", chosen.optString("name"))
                    .putExtra("service", question.service()));
        }
        finish();
    }
}
