package app.carplayer;

import android.Manifest;
import android.app.NativeActivity;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.graphics.Insets;
import android.os.Bundle;
import android.os.Environment;
import android.provider.MediaStore;
import android.window.OnBackInvokedDispatcher;
import android.view.View;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import java.lang.ref.WeakReference;

/** Hosts the Rust egui/eframe phone UI (including the Antigravity snow effect) via NativeActivity while ensuring
 *  runtime media/notification permissions, live WindowInsets safe-area reporting, auto-hiding bottom soft navigation
 *  buttons, and keeping PlaybackService active in the same process. */
public class MainActivity extends NativeActivity {
    private static final String[] PERMS = {
        Manifest.permission.READ_MEDIA_AUDIO,
        Manifest.permission.POST_NOTIFICATIONS
    };

    /** A voice-search intent, run in onResume: services may only start once the activity is visible. */
    private Intent pendingSearch;

    private static volatile WeakReference<MainActivity> activeInstance = new WeakReference<>(null);

    @Override
    protected void onCreate(Bundle b) {
        activeInstance = new WeakReference<>(this);
        String music = Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_MUSIC).getPath();
        Native.init(getFilesDir().getPath(), music);
        super.onCreate(b);

        setupInsetsAndBars();
        // targetSdk 36 gets no onBackPressed or BACK key (predictive back): ask the UI, else keep playing in the background
        getOnBackInvokedDispatcher().registerOnBackInvokedCallback(OnBackInvokedDispatcher.PRIORITY_DEFAULT, () -> {
            if (!Native.back()) moveTaskToBack(true);
        });
        pendingSearch = getIntent();

        for (String p : PERMS) {
            if (checkSelfPermission(p) != PackageManager.PERMISSION_GRANTED) {
                requestPermissions(PERMS, 1);
                break;
            }
        }
    }

    private void setupInsetsAndBars() {
        View decor = getWindow().getDecorView();
        decor.setOnApplyWindowInsetsListener((v, insets) -> {
            Insets top = insets.getInsets(WindowInsets.Type.statusBars() | WindowInsets.Type.displayCutout());
            Insets bot = insets.getInsets(WindowInsets.Type.navigationBars() | WindowInsets.Type.ime());
            Native.setSystemInsets(Math.max(0, top.top), Math.max(0, bot.bottom));
            return insets;
        });
        applyNavMode(Native.isAutoHideNav());
        decor.requestApplyInsets();
    }

    private void applyNavMode(boolean autoHide) {
        WindowInsetsController ctrl = getWindow().getInsetsController();
        if (ctrl == null) return;
        if (autoHide) {
            ctrl.setSystemBarsBehavior(WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
            ctrl.hide(WindowInsets.Type.navigationBars());
        } else {
            ctrl.show(WindowInsets.Type.navigationBars());
        }
        getWindow().getDecorView().requestApplyInsets();
    }

    static void syncNavBarFromSettings(boolean autoHide) {
        MainActivity act = activeInstance.get();
        if (act != null) {
            act.runOnUiThread(() -> act.applyNavMode(autoHide));
        }
    }

    @Override
    public void onWindowFocusChanged(boolean hasFocus) {
        super.onWindowFocusChanged(hasFocus);
        if (hasFocus) {
            applyNavMode(Native.isAutoHideNav());
        }
    }

    @Override
    protected void onResume() {
        super.onResume();
        activeInstance = new WeakReference<>(this);
        applyNavMode(Native.isAutoHideNav());
        // created while the phone was locked, onCreate counts as background (BackgroundServiceStartNotAllowedException)
        try {
            startService(new Intent(this, PlaybackService.class)); // MediaSession and status watcher live
        } catch (IllegalStateException e) {
            android.util.Log.w("Snowbeat", "service start deferred: " + e.getMessage());
        }
        forwardVoiceSearch(pendingSearch);
        pendingSearch = null;
    }

    @Override
    public void onRequestPermissionsResult(int code, String[] perms, int[] results) {
        super.onRequestPermissionsResult(code, perms, results);
        for (int r : results) {
            if (r == PackageManager.PERMISSION_GRANTED) {
                Native.rescan();
                break;
            }
        }
    }

    @Override
    protected void onNewIntent(Intent i) {
        super.onNewIntent(i);
        pendingSearch = i; // onResume follows
    }

    /** "Play X on Snowbeat" from Gemini/Assistant on the phone arrives here; the service does the search. */
    private void forwardVoiceSearch(Intent i) {
        if (i == null) return;
        Intent s;
        if (MediaStore.INTENT_ACTION_MEDIA_PLAY_FROM_SEARCH.equals(i.getAction())) {
            s = new Intent(this, PlaybackService.class).setAction(PlaybackService.PLAY_SEARCH);
        } else if (PlaybackService.PLAY_ITEM.equals(i.getAction())) {
            s = new Intent(this, PlaybackService.class).setAction(PlaybackService.PLAY_ITEM); // a launcher shortcut
        } else {
            return;
        }
        if (i.getExtras() != null) s.putExtras(i.getExtras());
        startForegroundService(s);
        setIntent(new Intent(this, MainActivity.class)); // a recreated activity must not search again
    }
}
