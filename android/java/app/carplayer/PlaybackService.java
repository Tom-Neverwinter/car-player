package app.carplayer;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.ServiceInfo;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.media.AudioAttributes;
import android.media.AudioFocusRequest;
import android.media.AudioManager;
import android.media.MediaDescription;
import android.media.MediaMetadata;
import android.media.browse.MediaBrowser.MediaItem;
import android.media.session.MediaSession;
import android.media.session.PlaybackState;
import android.os.Bundle;
import android.os.Environment;
import android.os.Handler;
import android.os.Looper;
import android.service.media.MediaBrowserService;
import android.util.Log;
import java.util.ArrayList;
import java.util.List;

/** The player as Android sees it: a MediaSession (notification, lock screen, Bluetooth and Android Auto controls,
 *  with Like/Dislike as custom actions and embedded/folder album art) and a SQLite-backed browse tree for Android Auto.
 *  It forwards everything to the Rust CoreContext and mirrors the engine's status back. */
public class PlaybackService extends MediaBrowserService {
    static final String PLAY_ALL = "app.carplayer.PLAY_ALL", LIKE = "app.carplayer.LIKE", DISLIKE = "app.carplayer.DISLIKE";
    private static final String TAG = "Snowbeat", CHANNEL = "playback", ROOT = "root", SHUFFLE = "shuffle";

    private MediaSession session;
    private AudioManager audio;
    private AudioFocusRequest focus;
    private final Handler main = new Handler(Looper.getMainLooper());
    private boolean foreground, resumeOnGain, noisyOn, hasFocus, lastAutoHideNav = true;
    private volatile boolean pauseOnNoisy = true;
    private int state;
    private String artPath = "", lastTrackPath = "";
    private Bitmap artBitmap;

    private final BroadcastReceiver noisy = new BroadcastReceiver() {
        @Override
        public void onReceive(Context c, Intent i) {
            // headphones unplugged or Bluetooth dropped: pause when configured rather than blast out of phone speaker
            if (pauseOnNoisy) {
                Native.cmd(Native.PAUSE, 0);
            }
        }
    };

    @Override
    public void onCreate() {
        super.onCreate();
        String music = Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_MUSIC).getPath();
        Native.init(getFilesDir().getPath(), music);
        audio = getSystemService(AudioManager.class);
        focus = new AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
            .setAudioAttributes(new AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_MUSIC).build())
            .setOnAudioFocusChangeListener(this::onFocus, main)
            .build();
        getSystemService(NotificationManager.class).createNotificationChannel(new NotificationChannel(CHANNEL, "Playback", NotificationManager.IMPORTANCE_LOW));
        session = new MediaSession(this, TAG);
        session.setCallback(new Callback());
        session.setSessionActivity(PendingIntent.getActivity(this, 0, new Intent(this, MainActivity.class), PendingIntent.FLAG_IMMUTABLE));
        session.setPlaybackState(playbackState(PlaybackState.STATE_NONE, 0, -1));
        session.setActive(true);
        setSessionToken(session.getSessionToken());
        Thread w = new Thread(this::watch, "status");
        w.setDaemon(true);
        w.start();
    }

    /** Mirrors the engine's status into the session, on the main thread, whenever it changes. */
    private void watch() {
        long seq = -1;
        long lastQueueSeq = -1;
        long lastWindowBucket = -1;
        while (true) {
            try {
                final String raw = Native.waitStatus(seq);
                if (raw == null || raw.isEmpty()) continue;
                final String[] f = raw.split("\t", -1);
                if (f.length < 10) continue;
                long s = Long.parseLong(f[0]);
                boolean uiPlay = f.length > 11 && "1".equals(f[11]);
                if (f.length > 13) {
                    pauseOnNoisy = "1".equals(f[13]);
                }
                if (f.length > 14) {
                    boolean autoHide = "1".equals(f[14]);
                    if (autoHide != lastAutoHideNav) {
                        lastAutoHideNav = autoHide;
                        MainActivity.syncNavBarFromSettings(autoHide);
                    }
                }
                if (s == seq && !uiPlay) continue;
                seq = s;

                long idx = Long.parseLong(f[2]);
                long qSeq = f.length > 12 ? Long.parseLong(f[12]) : s;
                long bucket = idx / 50;
                final List<MediaSession.QueueItem> q;
                if (qSeq != lastQueueSeq || bucket != lastWindowBucket) {
                    lastQueueSeq = qSeq;
                    lastWindowBucket = bucket;
                    q = buildQueueItems();
                } else {
                    q = null;
                }

                final String trackPath = f[5];
                final Bitmap bmp = loadArtIfChanged(trackPath);
                main.post(() -> {
                    try {
                        apply(f, bmp, q);
                    } catch (Throwable t) {
                        Log.e(TAG, "apply status error", t);
                    }
                });
            } catch (Throwable t) {
                Log.e(TAG, "watch status error", t);
                try {
                    Thread.sleep(250);
                } catch (InterruptedException ignored) {
                }
            }
        }
    }

    /** Decodes and downscales cover art off the main thread so MediaMetadata Binder IPC stays well under 1 MB. */
    private synchronized Bitmap loadArtIfChanged(String path) {
        if (path.equals(artPath)) return artBitmap;
        artPath = path;
        artBitmap = null;
        if (path.isEmpty()) return null;
        byte[] raw = Native.art(path);
        if (raw == null || raw.length == 0) return null;
        Bitmap decoded = BitmapFactory.decodeByteArray(raw, 0, raw.length);
        if (decoded == null) return null;
        int w = decoded.getWidth(), h = decoded.getHeight();
        int max = Math.max(w, h);
        if (max > 384) {
            int nw = Math.max(1, w * 384 / max);
            int nh = Math.max(1, h * 384 / max);
            Bitmap scaled = Bitmap.createScaledBitmap(decoded, nw, nh, true);
            if (scaled != decoded) decoded.recycle();
            artBitmap = scaled;
        } else {
            artBitmap = decoded;
        }
        return artBitmap;
    }

    private static List<MediaSession.QueueItem> buildQueueItems() {
        String raw = Native.queueItems();
        List<MediaSession.QueueItem> out = new ArrayList<>();
        if (raw == null || raw.isEmpty()) return out;
        for (String line : raw.split("\n")) {
            String[] cols = line.split("\t", -1);
            if (cols.length < 3) continue;
            long idx = Long.parseLong(cols[0]);
            MediaDescription desc = new MediaDescription.Builder()
                .setMediaId(cols[0])
                .setTitle(cols[1])
                .setSubtitle(cols[2].isEmpty() ? null : cols[2])
                .build();
            out.add(new MediaSession.QueueItem(desc, idx));
        }
        return out;
    }

    private void apply(String[] f, Bitmap bmp, List<MediaSession.QueueItem> queue) {
        int st = Integer.parseInt(f[1]);
        long idx = Long.parseLong(f[2]);
        long pos = Long.parseLong(f[3]), dur = Long.parseLong(f[4]);
        boolean uiPlay = f.length > 11 && "1".equals(f[11]);
        if (!f[9].isEmpty()) Log.w(TAG, "engine: " + f[9]);
        int was = state;
        state = st == 1 ? PlaybackState.STATE_PLAYING : st == 2 ? PlaybackState.STATE_PAUSED : PlaybackState.STATE_STOPPED;

        MediaMetadata.Builder mb = new MediaMetadata.Builder()
            .putString(MediaMetadata.METADATA_KEY_MEDIA_ID, f[5])
            .putString(MediaMetadata.METADATA_KEY_TITLE, f[6])
            .putString(MediaMetadata.METADATA_KEY_ARTIST, f[7])
            .putString(MediaMetadata.METADATA_KEY_ALBUM, f[8])
            .putLong(MediaMetadata.METADATA_KEY_DURATION, dur);
        if (bmp != null) {
            mb.putBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART, bmp);
            mb.putBitmap(MediaMetadata.METADATA_KEY_DISPLAY_ICON, bmp);
        }
        if (queue != null) {
            session.setQueue(queue);
            session.setQueueTitle("Queue");
        }
        session.setMetadata(mb.build());
        long qLenActive = idx >= 0 ? idx : -1;
        session.setPlaybackState(playbackState(state, pos, qLenActive));
        if (!f[5].equals(lastTrackPath)) {
            lastTrackPath = f[5];
            // Refresh Android Auto's root browse view so Current Album / Artist / Folder links reflect the playing song.
            notifyChildrenChanged(ROOT);
        }
        Notification n = notification(f[6], f[7], bmp);
        if (state == PlaybackState.STATE_PLAYING) {
            if (uiPlay || !hasFocus) takeFocus();
            if (!noisyOn) {
                registerReceiver(noisy, new IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY), RECEIVER_NOT_EXPORTED);
                noisyOn = true;
            }
            try {
                if (!foreground) startForegroundService(new Intent(this, PlaybackService.class));
                startForeground(1, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK);
                foreground = true;
            } catch (Throwable t) {
                Log.w(TAG, "foreground promotion deferred: " + t.getMessage());
                getSystemService(NotificationManager.class).notify(1, n);
            }
            return;
        }
        // the engine idle before anything has played: leave foreground alone so Android 17 does not mute pending start
        if (state == PlaybackState.STATE_STOPPED && (was == PlaybackState.STATE_NONE || was == PlaybackState.STATE_STOPPED)) return;
        if (noisyOn) {
            try {
                unregisterReceiver(noisy);
            } catch (IllegalArgumentException ignored) {
            }
            noisyOn = false;
        }
        foreground = false;
        if (state == PlaybackState.STATE_PAUSED) {
            stopForeground(STOP_FOREGROUND_DETACH);
            getSystemService(NotificationManager.class).notify(1, n);
        } else {
            stopForeground(STOP_FOREGROUND_REMOVE);
            audio.abandonAudioFocusRequest(focus);
            hasFocus = false;
        }
    }

    private PlaybackState playbackState(int st, long pos, long queueId) {
        PlaybackState.Builder b = new PlaybackState.Builder()
            .setActions(PlaybackState.ACTION_PLAY | PlaybackState.ACTION_PAUSE | PlaybackState.ACTION_PLAY_PAUSE | PlaybackState.ACTION_STOP
                | PlaybackState.ACTION_SKIP_TO_NEXT | PlaybackState.ACTION_SKIP_TO_PREVIOUS | PlaybackState.ACTION_SEEK_TO
                | PlaybackState.ACTION_SKIP_TO_QUEUE_ITEM | PlaybackState.ACTION_PLAY_FROM_MEDIA_ID | PlaybackState.ACTION_PLAY_FROM_SEARCH)
            .setState(st, pos, st == PlaybackState.STATE_PLAYING ? 1f : 0f)
            .addCustomAction(new PlaybackState.CustomAction.Builder(LIKE, "Like", R.drawable.thumb_up).build())
            .addCustomAction(new PlaybackState.CustomAction.Builder(DISLIKE, "Dislike", R.drawable.thumb_down).build());
        if (queueId >= 0) b.setActiveQueueItemId(queueId);
        return b.build();
    }

    private Notification notification(String title, String artist, Bitmap bmp) {
        Notification.Builder b = new Notification.Builder(this, CHANNEL)
            .setSmallIcon(android.R.drawable.ic_media_play)
            .setContentTitle(title.isEmpty() ? "Playing" : title)
            .setContentText(artist)
            .setContentIntent(session.getController().getSessionActivity())
            .setStyle(new Notification.MediaStyle().setMediaSession(session.getSessionToken()))
            .setVisibility(Notification.VISIBILITY_PUBLIC);
        if (bmp != null) b.setLargeIcon(bmp);
        return b.build();
    }

    private void onFocus(int change) {
        if (change == AudioManager.AUDIOFOCUS_GAIN) {
            hasFocus = true;
            if (resumeOnGain) Native.cmd(Native.PLAY, 0);
            resumeOnGain = false;
        } else if (change == AudioManager.AUDIOFOCUS_LOSS_TRANSIENT) {
            resumeOnGain = state == PlaybackState.STATE_PLAYING;
            Native.cmd(Native.PAUSE, 0);
        } else if (change == AudioManager.AUDIOFOCUS_LOSS) {
            hasFocus = false;
            resumeOnGain = false;
            Native.cmd(Native.PAUSE, 0);
        }
    }

    private boolean takeFocus() {
        hasFocus = audio.requestAudioFocus(focus) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED;
        return hasFocus;
    }

    private void playNodeAsync(String nodeId) {
        if (!takeFocus()) return;
        new Thread(() -> {
            if (!Native.playItem(nodeId)) {
                Log.w(TAG, "nothing playable for " + nodeId);
            }
        }, "queue").start();
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int id) {
        if (intent != null && PLAY_ALL.equals(intent.getAction())) {
            startForeground(1, notification("", "Starting", null), ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK);
            foreground = true;
            playNodeAsync(SHUFFLE);
        }
        return START_NOT_STICKY;
    }

    @Override
    public BrowserRoot onGetRoot(String pkg, int uid, Bundle hints) {
        return new BrowserRoot(ROOT, null);
    }

    @Override
    public void onLoadChildren(String parent, Result<List<MediaItem>> result) {
        result.detach();
        new Thread(() -> {
            List<MediaItem> items = new ArrayList<>();
            String raw = Native.browse(parent == null ? ROOT : parent);
            if (!raw.isEmpty()) {
                for (String line : raw.split("\n")) {
                    String[] cols = line.split("\t", -1);
                    if (cols.length < 4) continue;
                    boolean playable = "1".equals(cols[3]);
                    String sub = cols[2].isEmpty() ? null : cols[2];
                    items.add(item(cols[0], cols[1], sub, playable ? MediaItem.FLAG_PLAYABLE : MediaItem.FLAG_BROWSABLE));
                }
            }
            result.sendResult(items);
        }, "browse").start();
    }

    private static MediaItem item(String id, String title, String subtitle, int flags) {
        return new MediaItem(new MediaDescription.Builder().setMediaId(id).setTitle(title).setSubtitle(subtitle).build(), flags);
    }

    private final class Callback extends MediaSession.Callback {
        @Override
        public void onPlay() {
            if (!takeFocus()) return;
            if (state == PlaybackState.STATE_PAUSED) Native.cmd(Native.PLAY, 0);
            else playNodeAsync(SHUFFLE);
        }

        @Override
        public void onPlayFromMediaId(String id, Bundle extras) {
            playNodeAsync(id == null || id.isEmpty() ? SHUFFLE : id);
        }

        @Override
        public void onPlayFromSearch(String query, Bundle extras) {
            if (!takeFocus()) return;
            new Thread(() -> {
                String q = query == null ? "" : query.trim();
                if (q.isEmpty() || !Native.playItem("search\u001f" + q)) {
                    Native.playItem(SHUFFLE);
                }
            }, "search").start();
        }

        @Override
        public void onPause() {
            Native.cmd(Native.PAUSE, 0);
        }

        @Override
        public void onStop() {
            Native.cmd(Native.STOP, 0);
        }

        @Override
        public void onSkipToNext() {
            Native.cmd(Native.NEXT, 0);
        }

        @Override
        public void onSkipToPrevious() {
            Native.cmd(Native.PREV, 0);
        }

        @Override
        public void onSkipToQueueItem(long id) {
            if (!takeFocus()) return;
            Native.cmd(Native.JUMP, id);
        }

        @Override
        public void onSeekTo(long ms) {
            Native.cmd(Native.SEEK, ms);
        }

        @Override
        public void onCustomAction(String action, Bundle extras) {
            if (LIKE.equals(action)) Native.rate(1);
            else if (DISLIKE.equals(action)) Native.rate(-1);
        }
    }

    @Override
    public void onDestroy() {
        Native.cmd(Native.STOP, 0);
        if (noisyOn) unregisterReceiver(noisy);
        session.release();
        super.onDestroy();
    }
}
