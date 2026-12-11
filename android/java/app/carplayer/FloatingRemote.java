package app.carplayer;

import android.content.Context;
import android.content.Intent;
import android.graphics.PixelFormat;
import android.graphics.drawable.GradientDrawable;
import android.media.session.MediaController;
import android.view.Gravity;
import android.view.MotionEvent;
import android.view.View;
import android.view.WindowManager;
import android.widget.ImageButton;
import android.widget.ImageView;
import android.widget.LinearLayout;

/** Settings → "Floating remote": a small bar over other apps (needs "Display over other apps") with Snowbeat's icon,
 *  previous, play/pause, next and close. Drag it by the icon; tap the icon to open Snowbeat. Close hides it until
 *  Snowbeat is next opened. */
final class FloatingRemote {
    private final Context ctx;
    private final MediaController controller;
    private final WindowManager wm;
    private LinearLayout bar;
    private ImageButton playPause;
    private WindowManager.LayoutParams lp;
    private boolean shownPlaying;
    /** Closed with ✕; cleared when Snowbeat comes to the front. */
    boolean dismissed;

    FloatingRemote(Context ctx, MediaController controller) {
        this.ctx = ctx;
        this.controller = controller;
        this.wm = ctx.getSystemService(WindowManager.class);
    }

    /** Shows or hides the bar, and sets its play/pause icon. */
    void update(boolean show, boolean playing) {
        if (!show || dismissed || !android.provider.Settings.canDrawOverlays(ctx)) {
            remove();
            return;
        }
        if (bar == null) create();
        if (playing != shownPlaying) {
            shownPlaying = playing;
            playPause.setImageResource(playing ? R.drawable.ic_pause : R.drawable.ic_play);
            playPause.setContentDescription(playing ? "Pause" : "Play");
        }
    }

    void remove() {
        if (bar != null) {
            try { wm.removeView(bar); } catch (IllegalArgumentException ignored) { }
            bar = null;
        }
    }

    private void create() {
        float dp = ctx.getResources().getDisplayMetrics().density;
        int size = (int) (48 * dp);
        bar = new LinearLayout(ctx);
        bar.setOrientation(LinearLayout.HORIZONTAL);
        bar.setGravity(Gravity.CENTER_VERTICAL);
        GradientDrawable bg = new GradientDrawable();
        bg.setColor(0xE6141B26);
        bg.setCornerRadius(size / 2f);
        bar.setBackground(bg);
        bar.setPadding((int) (6 * dp), 0, (int) (6 * dp), 0);

        ImageView grip = new ImageView(ctx);
        grip.setImageResource(R.drawable.ic_album);
        grip.setContentDescription("Snowbeat: drag to move, tap to open");
        grip.setPadding((int) (12 * dp), (int) (12 * dp), (int) (12 * dp), (int) (12 * dp));
        bar.addView(grip, new LinearLayout.LayoutParams(size, size));
        bar.addView(button(R.drawable.ic_skip_prev, "Previous", size, v -> controller.getTransportControls().skipToPrevious()));
        playPause = button(R.drawable.ic_play, "Play", size, v -> {
            if (shownPlaying) controller.getTransportControls().pause(); else controller.getTransportControls().play();
        });
        shownPlaying = false;
        bar.addView(playPause);
        bar.addView(button(R.drawable.ic_skip_next, "Next", size, v -> controller.getTransportControls().skipToNext()));
        bar.addView(button(R.drawable.ic_close, "Close the remote", size, v -> {
            dismissed = true;
            remove();
        }));

        if (lp == null) {
            lp = new WindowManager.LayoutParams(WindowManager.LayoutParams.WRAP_CONTENT, WindowManager.LayoutParams.WRAP_CONTENT,
                WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
                WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE | WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS, PixelFormat.TRANSLUCENT);
            lp.gravity = Gravity.TOP | Gravity.START;
            lp.x = (int) (16 * dp);
            lp.y = (int) (200 * dp);
        }
        // drag by the icon; a tap (moved less than the touch slop) opens Snowbeat
        int slop = android.view.ViewConfiguration.get(ctx).getScaledTouchSlop();
        grip.setOnTouchListener(new View.OnTouchListener() {
            float downX, downY;
            int startX, startY;
            boolean moved;

            @Override
            public boolean onTouch(View v, MotionEvent e) {
                switch (e.getActionMasked()) {
                    case MotionEvent.ACTION_DOWN:
                        downX = e.getRawX(); downY = e.getRawY(); startX = lp.x; startY = lp.y; moved = false;
                        return true;
                    case MotionEvent.ACTION_MOVE:
                        float dx = e.getRawX() - downX, dy = e.getRawY() - downY;
                        if (moved || Math.hypot(dx, dy) > slop) {
                            moved = true;
                            lp.x = startX + (int) dx;
                            lp.y = startY + (int) dy;
                            if (bar != null) wm.updateViewLayout(bar, lp);
                        }
                        return true;
                    case MotionEvent.ACTION_UP:
                        if (!moved) {
                            ctx.startActivity(new Intent(ctx, MainActivity.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
                        }
                        return true;
                    default:
                        return false;
                }
            }
        });
        wm.addView(bar, lp);
    }

    private ImageButton button(int icon, String label, int size, View.OnClickListener click) {
        ImageButton b = new ImageButton(ctx);
        b.setImageResource(icon);
        b.setContentDescription(label);
        b.setBackground(null);
        b.setOnClickListener(click);
        b.setLayoutParams(new LinearLayout.LayoutParams(size, size));
        return b;
    }
}
