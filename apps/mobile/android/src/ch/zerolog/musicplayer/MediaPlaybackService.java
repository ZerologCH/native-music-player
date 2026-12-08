package ch.zerolog.musicplayer;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.Context;
import android.content.Intent;
import android.content.pm.ServiceInfo;
import android.graphics.drawable.Icon;
import android.media.MediaMetadata;
import android.media.session.MediaSession;
import android.media.session.PlaybackState;
import android.os.Build;
import android.os.IBinder;
import android.util.Log;

/**
 * Pure Android SDK Foreground Media Playback Service for ZeroLog Music.
 *
 * Strictly scoped to Local Files, Public Non-DRM Radio, and Self-Hosted audio ONLY.
 * NEVER started or kept alive while YouTube playback is active (hard compliance guard).
 *
 * Uses zero AndroidX dependencies so it compiles cleanly with `javac --release 17`
 * directly against `android.jar` (API 36) + `d8`.
 */
public class MediaPlaybackService extends Service {
    private static final String TAG = "ZeroLogMediaSvc";

    public static final String CHANNEL_ID = "zerolog_media_playback";
    public static final int NOTIF_ID = 4207;

    public static final String ACTION_SYNC = "ch.zerolog.musicplayer.action.SYNC";
    public static final String ACTION_PLAY_PAUSE = "ch.zerolog.musicplayer.action.PLAY_PAUSE";
    public static final String ACTION_NEXT = "ch.zerolog.musicplayer.action.NEXT";
    public static final String ACTION_PREV = "ch.zerolog.musicplayer.action.PREV";
    public static final String ACTION_STOP = "ch.zerolog.musicplayer.action.STOP";

    public static final String EXTRA_TITLE = "extra_title";
    public static final String EXTRA_ARTIST = "extra_artist";
    public static final String EXTRA_PLAYING = "extra_playing";

    private MediaSession mediaSession;
    private String currentTitle = "ZeroLog Music";
    private String currentArtist = "Lokale Wiedergabe";
    private boolean currentPlaying = false;
    private boolean foregroundStarted = false;

    @Override
    public void onCreate() {
        super.onCreate();
        ensureNotificationChannel();
        initMediaSession();
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        if (intent == null) {
            if (!currentPlaying) {
                stopAndTeardown();
            }
            return START_NOT_STICKY;
        }

        String action = intent.getAction();
        if (ACTION_STOP.equals(action)) {
            MainActivity.enqueueMediaCommand("stop");
            stopAndTeardown();
            return START_NOT_STICKY;
        }

        // Hard compliance guard: NEVER run foreground playback service while YouTube is active.
        if (MainActivity.isYouTubeActiveNow()) {
            Log.w(TAG, "Refusing MediaPlaybackService while YouTube playback is active");
            stopAndTeardown();
            return START_NOT_STICKY;
        }

        if (ACTION_PLAY_PAUSE.equals(action)) {
            handleControlAction("play_pause");
            return START_NOT_STICKY;
        }
        if (ACTION_NEXT.equals(action)) {
            handleControlAction("next");
            return START_NOT_STICKY;
        }
        if (ACTION_PREV.equals(action)) {
            handleControlAction("prev");
            return START_NOT_STICKY;
        }

        // ACTION_SYNC (or default start)
        String title = intent.getStringExtra(EXTRA_TITLE);
        String artist = intent.getStringExtra(EXTRA_ARTIST);
        boolean playing = intent.getBooleanExtra(EXTRA_PLAYING, false);

        if (title != null && !title.trim().isEmpty()) {
            currentTitle = title.trim();
        } else {
            currentTitle = "ZeroLog Music";
        }
        if (artist != null && !artist.trim().isEmpty()) {
            currentArtist = artist.trim();
        } else {
            currentArtist = "Lokale Wiedergabe";
        }
        currentPlaying = playing;

        refreshForegroundNotificationAndSession();
        return START_NOT_STICKY;
    }

    @Override
    public void onTaskRemoved(Intent rootIntent) {
        // Keep active Local/Radio/Self-Hosted audio alive in background when user closes UI;
        // stop cleanly only if paused or if YouTube became active.
        if (!currentPlaying || MainActivity.isYouTubeActiveNow()) {
            stopAndTeardown();
        }
        super.onTaskRemoved(rootIntent);
    }

    @Override
    public void onDestroy() {
        foregroundStarted = false;
        MainActivity.onMediaServiceDestroyed();
        if (mediaSession != null) {
            try {
                mediaSession.setActive(false);
                mediaSession.release();
            } catch (Throwable ignored) {
            }
            mediaSession = null;
        }
        try {
            stopForeground(STOP_FOREGROUND_REMOVE);
        } catch (Throwable ignored) {
        }
        super.onDestroy();
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }

    private void ensureNotificationChannel() {
        if (Build.VERSION.SDK_INT < 26) {
            return;
        }
        try {
            NotificationManager nm = (NotificationManager) getSystemService(Context.NOTIFICATION_SERVICE);
            if (nm == null) {
                return;
            }
            NotificationChannel existing = nm.getNotificationChannel(CHANNEL_ID);
            if (existing == null) {
                NotificationChannel channel = new NotificationChannel(
                        CHANNEL_ID,
                        "ZeroLog Music Playback",
                        NotificationManager.IMPORTANCE_LOW);
                channel.setDescription("Background playback controls for local, radio, and self-hosted audio");
                channel.setShowBadge(false);
                channel.setLockscreenVisibility(Notification.VISIBILITY_PUBLIC);
                nm.createNotificationChannel(channel);
            }
        } catch (Throwable t) {
            Log.w(TAG, "NotificationChannel init skipped: " + t.getMessage());
        }
    }

    private void initMediaSession() {
        try {
            mediaSession = new MediaSession(this, "ZeroLogMediaSession");
            mediaSession.setCallback(new MediaSession.Callback() {
                @Override
                public void onPlay() {
                    handleControlAction("play");
                }

                @Override
                public void onPause() {
                    handleControlAction("pause");
                }

                @Override
                public void onSkipToNext() {
                    handleControlAction("next");
                }

                @Override
                public void onSkipToPrevious() {
                    handleControlAction("prev");
                }

                @Override
                public void onStop() {
                    MainActivity.enqueueMediaCommand("stop");
                    stopAndTeardown();
                }
            });
            mediaSession.setActive(true);
        } catch (Throwable t) {
            Log.w(TAG, "MediaSession init skipped: " + t.getMessage());
        }
    }

    private void handleControlAction(String cmd) {
        if (MainActivity.isYouTubeActiveNow()) {
            stopAndTeardown();
            return;
        }
        int result = MainActivity.enqueueMediaCommand(cmd);
        if (result == MainActivity.MEDIA_CMD_STOPPED) {
            stopAndTeardown();
            return;
        }
        if (result == MainActivity.MEDIA_CMD_PLAYING) {
            currentPlaying = true;
            refreshForegroundNotificationAndSession();
        } else if (result == MainActivity.MEDIA_CMD_PAUSED) {
            currentPlaying = false;
            refreshForegroundNotificationAndSession();
        } else if ("play_pause".equals(cmd)) {
            currentPlaying = !currentPlaying;
            refreshForegroundNotificationAndSession();
        } else if ("play".equals(cmd)) {
            currentPlaying = true;
            refreshForegroundNotificationAndSession();
        } else if ("pause".equals(cmd)) {
            currentPlaying = false;
            refreshForegroundNotificationAndSession();
        }
    }

    private void updateMediaSession() {
        if (mediaSession == null) {
            return;
        }
        try {
            MediaMetadata metadata = new MediaMetadata.Builder()
                    .putString(MediaMetadata.METADATA_KEY_TITLE, currentTitle)
                    .putString(MediaMetadata.METADATA_KEY_ARTIST, currentArtist)
                    .build();
            mediaSession.setMetadata(metadata);

            long actions = PlaybackState.ACTION_PLAY
                    | PlaybackState.ACTION_PAUSE
                    | PlaybackState.ACTION_PLAY_PAUSE
                    | PlaybackState.ACTION_SKIP_TO_NEXT
                    | PlaybackState.ACTION_SKIP_TO_PREVIOUS
                    | PlaybackState.ACTION_STOP;
            int stateCode = currentPlaying
                    ? PlaybackState.STATE_PLAYING
                    : PlaybackState.STATE_PAUSED;
            PlaybackState state = new PlaybackState.Builder()
                    .setActions(actions)
                    .setState(stateCode, PlaybackState.PLAYBACK_POSITION_UNKNOWN, currentPlaying ? 1.0f : 0.0f)
                    .build();
            mediaSession.setPlaybackState(state);
            mediaSession.setActive(true);
        } catch (Throwable t) {
            Log.w(TAG, "MediaSession update skipped: " + t.getMessage());
        }
    }

    private PendingIntent buildServiceActionIntent(String action, int requestCode) {
        Intent intent = new Intent(this, MediaPlaybackService.class);
        intent.setAction(action);
        int flags = PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE;
        return PendingIntent.getService(this, requestCode, intent, flags);
    }

    private PendingIntent buildOpenActivityIntent() {
        Intent launch = new Intent(this, MainActivity.class);
        launch.setAction(Intent.ACTION_MAIN);
        launch.addCategory(Intent.CATEGORY_LAUNCHER);
        launch.setFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP | Intent.FLAG_ACTIVITY_CLEAR_TOP);
        int flags = PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE;
        return PendingIntent.getActivity(this, 100, launch, flags);
    }

    private Notification buildNotification() {
        Notification.Builder builder = new Notification.Builder(this, CHANNEL_ID);

        int smallIcon = currentPlaying
                ? android.R.drawable.ic_media_play
                : android.R.drawable.ic_media_pause;

        Notification.Action prevAction = new Notification.Action.Builder(
                Icon.createWithResource(this, android.R.drawable.ic_media_previous),
                "Zurück",
                buildServiceActionIntent(ACTION_PREV, 101)).build();

        Notification.Action playPauseAction = new Notification.Action.Builder(
                Icon.createWithResource(
                        this,
                        currentPlaying
                                ? android.R.drawable.ic_media_pause
                                : android.R.drawable.ic_media_play),
                currentPlaying ? "Pause" : "Abspielen",
                buildServiceActionIntent(ACTION_PLAY_PAUSE, 102)).build();

        Notification.Action nextAction = new Notification.Action.Builder(
                Icon.createWithResource(this, android.R.drawable.ic_media_next),
                "Weiter",
                buildServiceActionIntent(ACTION_NEXT, 103)).build();

        Notification.Action stopAction = new Notification.Action.Builder(
                Icon.createWithResource(this, android.R.drawable.ic_menu_close_clear_cancel),
                "Stopp",
                buildServiceActionIntent(ACTION_STOP, 104)).build();

        Notification.MediaStyle style = new Notification.MediaStyle()
                .setShowActionsInCompactView(0, 1, 2);
        if (mediaSession != null) {
            style.setMediaSession(mediaSession.getSessionToken());
        }

        builder.setSmallIcon(smallIcon)
                .setContentTitle(currentTitle)
                .setContentText(currentArtist)
                .setContentIntent(buildOpenActivityIntent())
                .setDeleteIntent(buildServiceActionIntent(ACTION_STOP, 105))
                .setVisibility(Notification.VISIBILITY_PUBLIC)
                .setCategory(Notification.CATEGORY_TRANSPORT)
                .setOnlyAlertOnce(true)
                .setOngoing(currentPlaying)
                .addAction(prevAction)
                .addAction(playPauseAction)
                .addAction(nextAction)
                .addAction(stopAction)
                .setStyle(style);

        return builder.build();
    }

    private void refreshForegroundNotificationAndSession() {
        updateMediaSession();
        Notification notif = buildNotification();
        try {
            if (Build.VERSION.SDK_INT >= 29) {
                startForeground(NOTIF_ID, notif, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK);
            } else {
                startForeground(NOTIF_ID, notif);
            }
            foregroundStarted = true;
        } catch (Throwable t) {
            Log.w(TAG, "startForeground failed cleanly: " + t.getMessage());
        }
    }

    private void stopAndTeardown() {
        currentPlaying = false;
        foregroundStarted = false;
        if (mediaSession != null) {
            try {
                PlaybackState stopped = new PlaybackState.Builder()
                        .setActions(0L)
                        .setState(PlaybackState.STATE_STOPPED, 0L, 0.0f)
                        .build();
                mediaSession.setPlaybackState(stopped);
                mediaSession.setActive(false);
            } catch (Throwable ignored) {
            }
        }
        try {
            stopForeground(STOP_FOREGROUND_REMOVE);
        } catch (Throwable ignored) {
        }
        stopSelf();
    }
}
