package ch.zerolog.musicplayer;

import android.Manifest;
import android.app.NativeActivity;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.media.AudioAttributes;
import android.media.AudioFocusRequest;
import android.media.AudioManager;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.util.Log;
import android.view.Window;
import android.view.WindowManager;

import java.io.File;
import java.io.FileOutputStream;
import java.nio.charset.StandardCharsets;

public class MainActivity extends NativeActivity {
    private static final String TAG = "ZeroLogMusic";
    private static final int REQ_MEDIA_PERMISSION = 4201;
    private static volatile MainActivity activeInstance = null;
    private AudioManager audioManager;
    private AudioFocusRequest focusRequest;
    private boolean focusRequested = false;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        final Thread.UncaughtExceptionHandler previous = Thread.getDefaultUncaughtExceptionHandler();
        Thread.setDefaultUncaughtExceptionHandler((thread, throwable) -> {
            Log.e(TAG, "Uncaught Java exception on thread " + thread.getName(), throwable);
            writeCrashLog("Java uncaught on " + thread.getName() + ": " + Log.getStackTraceString(throwable));
            if (previous != null) {
                previous.uncaughtException(thread, throwable);
            }
        });

        super.onCreate(savedInstanceState);
        activeInstance = this;

        // Edge-to-edge is enforced on Android 15/16 (API 35+); only tint system bars on API < 35.
        if (Build.VERSION.SDK_INT < 35) {
            try {
                Window window = getWindow();
                if (window != null) {
                    window.addFlags(WindowManager.LayoutParams.FLAG_DRAWS_SYSTEM_BAR_BACKGROUNDS);
                    window.setStatusBarColor(0xFF0B0D11);
                    window.setNavigationBarColor(0xFF0B0D11);
                }
            } catch (Throwable t) {
                Log.w(TAG, "System bar tint skipped: " + t.getMessage());
            }
        }
        // NOTE: Never call requestPermissions() inside onCreate() of a NativeActivity!
        // Launching GrantPermissionsActivity synchronously during onCreate triggers a
        // SurfaceDestroyed/TerminateWindow race before the native renderer finishes startup.
    }

    @Override
    protected void onResume() {
        super.onResume();
        activeInstance = this;
        if (!focusRequested) {
            focusRequested = true;
            requestMediaAudioFocus();
        }
    }

    @Override
    protected void onDestroy() {
        if (audioManager != null && focusRequest != null && Build.VERSION.SDK_INT >= 26) {
            try {
                audioManager.abandonAudioFocusRequest(focusRequest);
            } catch (Throwable ignored) {
            }
        }
        focusRequested = false;
        if (activeInstance == this) {
            activeInstance = null;
        }
        super.onDestroy();
    }

    private void requestMediaAudioFocus() {
        try {
            audioManager = (AudioManager) getSystemService(Context.AUDIO_SERVICE);
            if (audioManager != null && Build.VERSION.SDK_INT >= 26) {
                AudioAttributes attrs = new AudioAttributes.Builder()
                        .setUsage(AudioAttributes.USAGE_MEDIA)
                        .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                        .build();
                focusRequest = new AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
                        .setAudioAttributes(attrs)
                        .setAcceptsDelayedFocusGain(true)
                        .setOnAudioFocusChangeListener(change -> {})
                        .build();
                audioManager.requestAudioFocus(focusRequest);
            }
        } catch (Throwable t) {
            Log.w(TAG, "Audio focus request skipped: " + t.getMessage());
        }
    }

    private void writeCrashLog(String text) {
        try {
            File dir = getFilesDir();
            if (dir != null) {
                File out = new File(dir, "last_java_crash.txt");
                try (FileOutputStream fos = new FileOutputStream(out, false)) {
                    fos.write(text.getBytes(StandardCharsets.UTF_8));
                }
            }
        } catch (Throwable ignored) {
        }
    }

    public static void requestAudioPermission() {
        MainActivity act = activeInstance;
        if (act == null) {
            return;
        }
        act.runOnUiThread(() -> {
            try {
                String perm = (Build.VERSION.SDK_INT >= 33)
                        ? Manifest.permission.READ_MEDIA_AUDIO
                        : Manifest.permission.READ_EXTERNAL_STORAGE;
                if (act.checkSelfPermission(perm) != PackageManager.PERMISSION_GRANTED) {
                    act.requestPermissions(new String[]{perm}, REQ_MEDIA_PERMISSION);
                }
            } catch (Throwable t) {
                Log.w(TAG, "Permission request skipped: " + t.getMessage());
            }
        });
    }

    public static void openExternalUrl(String url) {
        MainActivity act = activeInstance;
        if (act == null || url == null || !url.startsWith("https://")) {
            return;
        }
        act.runOnUiThread(() -> {
            try {
                Intent intent = new Intent(Intent.ACTION_VIEW, Uri.parse(url));
                intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
                act.startActivity(intent);
            } catch (Throwable ignored) {
            }
        });
    }
}
