package app.carplayer;

import android.Manifest;
import android.app.NativeActivity;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.graphics.Insets;
import android.os.Bundle;
import android.os.Environment;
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

    private static volatile WeakReference<MainActivity> activeInstance = new WeakReference<>(null);

    @Override
    protected void onCreate(Bundle b) {
        activeInstance = new WeakReference<>(this);
        String music = Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_MUSIC).getPath();
        Native.init(getFilesDir().getPath(), music);
        // Ensure PlaybackService is created while the Activity is visible so MediaSession and status watcher are live.
        startService(new Intent(this, PlaybackService.class));
        super.onCreate(b);

        setupInsetsAndBars();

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
    @SuppressWarnings("deprecation")
    public void onBackPressed() {
        // Keep the GL surface and background playback intact instead of tearing down NativeActivity on Back.
        moveTaskToBack(true);
    }
}
