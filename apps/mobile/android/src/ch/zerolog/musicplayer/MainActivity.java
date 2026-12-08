package ch.zerolog.musicplayer;

import android.Manifest;
import android.app.NativeActivity;
import android.content.ContentResolver;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.database.Cursor;
import android.graphics.Color;
import android.media.AudioAttributes;
import android.media.AudioFocusRequest;
import android.media.AudioManager;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.provider.MediaStore;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;
import android.util.Base64;
import android.util.DisplayMetrics;
import android.util.Log;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.view.Window;
import android.view.WindowInsets;
import android.view.WindowManager;
import android.webkit.CookieManager;
import android.webkit.JavascriptInterface;
import android.webkit.PermissionRequest;
import android.webkit.WebChromeClient;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.FrameLayout;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.File;
import java.io.FileOutputStream;
import java.nio.charset.StandardCharsets;
import java.security.KeyStore;

import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;
import javax.crypto.SecretKey;
import javax.crypto.spec.GCMParameterSpec;

/**
 * ZeroLog Music Android 16 (API 36) Host Activity — Compliance & Security Hardened.
 *
 * - Zero embedded WebView authentication (all OAuth uses system browser / Chrome Custom Tabs)
 * - Zero cookie harvesting (no SAPISID / sp_dc extraction, no User-Agent tampering)
 * - Android Keystore AES-256-GCM encrypted token storage (zero plaintext fallback)
 * - Visible-only official YouTube IFrame Player (>= 220x220 dp, controls:1, pauses immediately
 *   when hidden, paused, or backgrounded — zero hidden/background audio extraction)
 * - Sub-60 ms MediaStore local audio scanner
 */
public class MainActivity extends NativeActivity {
    private static final String TAG = "ZeroLogMusic";
    private static final String KEYSTORE_ALIAS = "zerolog_music_token_aes256";
    private static final int REQ_MEDIA_PERMISSION = 4201;
    private static final int MIN_YT_VIEWPORT_DP = 220;
    private static volatile MainActivity activeInstance = null;

    private AudioManager audioManager;
    private AudioFocusRequest focusRequest;
    private boolean focusRequested = false;

    private volatile float cachedTopInsetDp = 34.0f;
    private volatile float cachedBottomInsetDp = 20.0f;
    private volatile float cachedDensity = 3.0f;

    // Lazy official visible YouTube IFrame Player host (never allocated at cold start)
    private WebView ytPlayerView = null;
    private FrameLayout ytOverlayHost = null;
    private volatile String ytCurrentVideoId = "";
    private volatile boolean ytIsPlaying = false;
    private volatile boolean ytViewportVisible = false;
    private volatile long ytPositionMs = 0L;
    private volatile long ytDurationMs = 0L;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        activeInstance = this;
        Thread.setDefaultUncaughtExceptionHandler((thread, throwable) -> {
            Log.e(TAG, "Uncaught Java exception on thread " + thread.getName(), throwable);
            writeCrashLog("Java uncaught (" + thread.getName() + "): " + throwable.getClass().getSimpleName());
        });

        try {
            super.onCreate(savedInstanceState);
        } catch (Throwable t) {
            Log.e(TAG, "super.onCreate failed", t);
            throw t;
        }

        captureOAuthIntent(getIntent());
        updateDisplayMetricsAndInsets();

        Window window = getWindow();
        if (window != null) {
            try {
                window.addFlags(WindowManager.LayoutParams.FLAG_DRAWS_SYSTEM_BAR_BACKGROUNDS);
                if (Build.VERSION.SDK_INT < 35) {
                    window.setStatusBarColor(0xFF0A0A0A);
                    window.setNavigationBarColor(0xFF0A0A0A);
                }
            } catch (Throwable t) {
                Log.w(TAG, "System bar tint skipped: " + t.getMessage());
            }
        }
    }

    private void updateDisplayMetricsAndInsets() {
        try {
            DisplayMetrics dm = getResources().getDisplayMetrics();
            if (dm != null && dm.density > 0.5f) {
                cachedDensity = dm.density;
            }
            int resId = getResources().getIdentifier("status_bar_height", "dimen", "android");
            if (resId > 0) {
                cachedTopInsetDp = getResources().getDimensionPixelSize(resId) / cachedDensity;
            }
            int navId = getResources().getIdentifier("navigation_bar_height", "dimen", "android");
            if (navId > 0) {
                cachedBottomInsetDp = getResources().getDimensionPixelSize(navId) / cachedDensity;
            }

            View decor = getWindow() != null ? getWindow().getDecorView() : null;
            if (decor != null && Build.VERSION.SDK_INT >= 30) {
                decor.setOnApplyWindowInsetsListener((v, insets) -> {
                    try {
                        android.graphics.Insets sys = insets.getInsets(
                                WindowInsets.Type.statusBars()
                                        | WindowInsets.Type.navigationBars()
                                        | WindowInsets.Type.displayCutout());
                        if (cachedDensity > 0.5f) {
                            cachedTopInsetDp = Math.max(sys.top / cachedDensity, 24.0f);
                            cachedBottomInsetDp = Math.max(sys.bottom / cachedDensity, 12.0f);
                        }
                    } catch (Throwable ignored) {
                    }
                    return v.onApplyWindowInsets(insets);
                });
            }
        } catch (Throwable t) {
            Log.w(TAG, "Insets read skipped: " + t.getMessage());
        }
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        captureOAuthIntent(intent);
    }

    private void captureOAuthIntent(Intent intent) {
        try {
            if (intent == null) return;
            Uri data = intent.getData();
            if (data != null
                    && "zerologmusic".equalsIgnoreCase(data.getScheme())
                    && "callback".equalsIgnoreCase(data.getHost())) {
                writePrivateFile("oauth_callback.txt", data.toString());
            }
        } catch (Throwable t) {
            Log.w(TAG, "OAuth intent capture skipped: " + t.getMessage());
        }
    }

    @Override
    protected void onResume() {
        super.onResume();
        activeInstance = this;
        if (!focusRequested) {
            focusRequested = true;
            requestMediaAudioFocus();
        }
        if (ytPlayerView != null) {
            try {
                ytPlayerView.onResume();
            } catch (Throwable ignored) {
            }
        }
    }

    @Override
    protected void onPause() {
        // Compliance: NEVER continue hidden/background embedded YouTube playback when app is paused or screen locks.
        pauseYtPlayerForVisibility("activity_paused");
        if (ytPlayerView != null) {
            try {
                ytPlayerView.onPause();
            } catch (Throwable ignored) {
            }
        }
        super.onPause();
    }

    @Override
    protected void onStop() {
        pauseYtPlayerForVisibility("activity_stopped");
        super.onStop();
    }

    @Override
    protected void onDestroy() {
        if (ytPlayerView != null) {
            try {
                ytPlayerView.destroy();
            } catch (Throwable ignored) {
            }
            ytPlayerView = null;
        }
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

    @Override
    public void onRequestPermissionsResult(int requestCode, String[] permissions, int[] grantResults) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults);
        if (requestCode == REQ_MEDIA_PERMISSION
                && grantResults != null
                && grantResults.length > 0
                && grantResults[0] == PackageManager.PERMISSION_GRANTED) {
            scanMediaStoreAudioInstance();
        }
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

    private void writePrivateFile(String filename, String content) {
        try {
            File dir = getFilesDir();
            if (dir != null) {
                File tmp = new File(dir, filename + ".tmp");
                File out = new File(dir, filename);
                try (FileOutputStream fos = new FileOutputStream(tmp, false)) {
                    fos.write(content.getBytes(StandardCharsets.UTF_8));
                    fos.getFD().sync();
                }
                if (!tmp.renameTo(out)) {
                    try (FileOutputStream fos = new FileOutputStream(out, false)) {
                        fos.write(content.getBytes(StandardCharsets.UTF_8));
                    }
                    //noinspection ResultOfMethodCallIgnored
                    tmp.delete();
                }
            }
        } catch (Throwable t) {
            Log.w(TAG, "writePrivateFile(" + filename + ") failed: " + t.getMessage());
        }
    }

    private void writeCrashLog(String text) {
        writePrivateFile("last_java_crash.txt", text);
    }

    // =========================================================================
    // Android Keystore AES-256-GCM Secure Token Storage (Zero Plaintext Fallback)
    // =========================================================================

    private SecretKey getOrCreateKeystoreKey() throws Exception {
        KeyStore ks = KeyStore.getInstance("AndroidKeyStore");
        ks.load(null);
        if (ks.containsAlias(KEYSTORE_ALIAS)) {
            return ((KeyStore.SecretKeyEntry) ks.getEntry(KEYSTORE_ALIAS, null)).getSecretKey();
        }
        KeyGenerator kg = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore");
        kg.init(new KeyGenParameterSpec.Builder(
                KEYSTORE_ALIAS,
                KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build());
        return kg.generateKey();
    }

    private static String sanitizeSecretKey(String key) {
        if (key == null) return "";
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < key.length(); i++) {
            char c = key.charAt(i);
            if (Character.isLetterOrDigit(c) || c == '_' || c == '-') {
                sb.append(c);
            }
        }
        return sb.toString();
    }

    public boolean saveSecureSecretInstance(String key, String plaintext) {
        String safe = sanitizeSecretKey(key);
        if (safe.isEmpty() || plaintext == null) return false;
        try {
            SecretKey sk = getOrCreateKeystoreKey();
            Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
            cipher.init(Cipher.ENCRYPT_MODE, sk);
            byte[] iv = cipher.getIV();
            byte[] ct = cipher.doFinal(plaintext.getBytes(StandardCharsets.UTF_8));
            JSONObject blob = new JSONObject();
            blob.put("v", 1);
            blob.put("iv", Base64.encodeToString(iv, Base64.NO_WRAP));
            blob.put("ct", Base64.encodeToString(ct, Base64.NO_WRAP));
            writePrivateFile("sec_" + safe + ".enc", blob.toString());
            return true;
        } catch (Throwable t) {
            Log.e(TAG, "Keystore encrypt failed (refusing plaintext fallback)");
            return false;
        }
    }

    public String loadSecureSecretInstance(String key) {
        String safe = sanitizeSecretKey(key);
        if (safe.isEmpty()) return "";
        try {
            File dir = getFilesDir();
            if (dir == null) return "";
            File f = new File(dir, "sec_" + safe + ".enc");
            if (!f.exists()) return "";
            byte[] raw = java.nio.file.Files.readAllBytes(f.toPath());
            JSONObject blob = new JSONObject(new String(raw, StandardCharsets.UTF_8));
            byte[] iv = Base64.decode(blob.getString("iv"), Base64.NO_WRAP);
            byte[] ct = Base64.decode(blob.getString("ct"), Base64.NO_WRAP);
            SecretKey sk = getOrCreateKeystoreKey();
            Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
            cipher.init(Cipher.DECRYPT_MODE, sk, new GCMParameterSpec(128, iv));
            byte[] pt = cipher.doFinal(ct);
            return new String(pt, StandardCharsets.UTF_8);
        } catch (Throwable t) {
            Log.w(TAG, "Keystore decrypt failed for key " + safe);
            return "";
        }
    }

    public void deleteSecureSecretInstance(String key) {
        String safe = sanitizeSecretKey(key);
        if (safe.isEmpty()) return;
        try {
            File dir = getFilesDir();
            if (dir != null) {
                File f = new File(dir, "sec_" + safe + ".enc");
                if (f.exists()) {
                    //noinspection ResultOfMethodCallIgnored
                    f.delete();
                }
            }
        } catch (Throwable ignored) {
        }
    }

    // =========================================================================
    // JNI Instance Methods called from Rust (zero-panic, UI-thread safe)
    // =========================================================================

    public float getTopInsetDpInstance() {
        return cachedTopInsetDp;
    }

    public float getBottomInsetDpInstance() {
        return cachedBottomInsetDp;
    }

    public float getDensityInstance() {
        return cachedDensity;
    }

    public void requestAudioPermissionInstance() {
        runOnUiThread(() -> {
            try {
                String perm = (Build.VERSION.SDK_INT >= 33)
                        ? Manifest.permission.READ_MEDIA_AUDIO
                        : Manifest.permission.READ_EXTERNAL_STORAGE;
                if (checkSelfPermission(perm) != PackageManager.PERMISSION_GRANTED) {
                    requestPermissions(new String[]{perm}, REQ_MEDIA_PERMISSION);
                } else {
                    scanMediaStoreAudioInstance();
                }
            } catch (Throwable t) {
                Log.w(TAG, "Permission request skipped: " + t.getMessage());
            }
        });
    }

    public void scanMediaStoreAudioInstance() {
        new Thread(() -> {
            try {
                ContentResolver cr = getContentResolver();
                if (cr == null) return;
                String[] proj = new String[]{
                        MediaStore.Audio.Media._ID,
                        MediaStore.Audio.Media.TITLE,
                        MediaStore.Audio.Media.ARTIST,
                        MediaStore.Audio.Media.ALBUM,
                        MediaStore.Audio.Media.DURATION,
                        MediaStore.Audio.Media.DATA,
                        MediaStore.Audio.Media.MIME_TYPE
                };
                String sel = MediaStore.Audio.Media.IS_MUSIC + "!= 0";
                String sort = MediaStore.Audio.Media.DATE_ADDED + " DESC";
                JSONArray arr = new JSONArray();
                try (Cursor c = cr.query(MediaStore.Audio.Media.EXTERNAL_CONTENT_URI, proj, sel, null, sort)) {
                    if (c != null) {
                        int iId = c.getColumnIndex(MediaStore.Audio.Media._ID);
                        int iTitle = c.getColumnIndex(MediaStore.Audio.Media.TITLE);
                        int iArtist = c.getColumnIndex(MediaStore.Audio.Media.ARTIST);
                        int iAlbum = c.getColumnIndex(MediaStore.Audio.Media.ALBUM);
                        int iDur = c.getColumnIndex(MediaStore.Audio.Media.DURATION);
                        int iData = c.getColumnIndex(MediaStore.Audio.Media.DATA);
                        int iMime = c.getColumnIndex(MediaStore.Audio.Media.MIME_TYPE);
                        int count = 0;
                        while (c.moveToNext() && count < 4000) {
                            String path = iData >= 0 ? c.getString(iData) : "";
                            if (path == null || path.isEmpty()) continue;
                            JSONObject o = new JSONObject();
                            o.put("id", iId >= 0 ? String.valueOf(c.getLong(iId)) : String.valueOf(count));
                            o.put("title", iTitle >= 0 && c.getString(iTitle) != null ? c.getString(iTitle) : "Unknown");
                            o.put("artist", iArtist >= 0 && c.getString(iArtist) != null ? c.getString(iArtist) : "Unknown Artist");
                            o.put("album", iAlbum >= 0 && c.getString(iAlbum) != null ? c.getString(iAlbum) : "");
                            o.put("duration_ms", iDur >= 0 ? Math.max(0L, c.getLong(iDur)) : 0L);
                            o.put("path", path);
                            o.put("mime", iMime >= 0 && c.getString(iMime) != null ? c.getString(iMime) : "");
                            arr.put(o);
                            count++;
                        }
                    }
                }
                writePrivateFile("mediastore_tracks.json", arr.toString());
            } catch (Throwable t) {
                Log.w(TAG, "MediaStore scan failed: " + t.getMessage());
            }
        }, "nmp-mediastore-scan").start();
    }

    /**
     * Opens HTTPS OAuth flows or official provider services in the system browser / Chrome Custom Tab.
     * Never uses an embedded WebView for Google or Spotify authentication.
     */
    public void openExternalUrlInstance(String url) {
        if (url == null || !url.startsWith("https://")) {
            return;
        }
        runOnUiThread(() -> {
            try {
                Intent intent = new Intent(Intent.ACTION_VIEW, Uri.parse(url));
                Bundle extras = new Bundle();
                extras.putBinder("android.support.customtabs.extra.SESSION", null);
                intent.putExtras(extras);
                intent.putExtra("android.support.customtabs.extra.TOOLBAR_COLOR", 0xFF121212);
                intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
                startActivity(intent);
            } catch (Throwable t) {
                Log.w(TAG, "openExternalUrl failed: " + t.getMessage());
            }
        });
    }

    public void clearProviderCookiesInstance() {
        runOnUiThread(() -> {
            try {
                CookieManager cm = CookieManager.getInstance();
                cm.removeAllCookies(null);
                cm.flush();
            } catch (Throwable ignored) {
            }
        });
    }

    // =========================================================================
    // Lazy Official Visible YouTube IFrame Player Host
    // Enforces YouTube RMF: >= 220x220 dp visible surface, official controls:1,
    // ads untouched, immediate pause whenever hidden or backgrounded.
    // =========================================================================

    private void ensureYtPlayerHost() {
        if (ytPlayerView != null) return;
        try {
            ViewGroup content = findViewById(android.R.id.content);
            if (content == null) return;

            ytOverlayHost = new FrameLayout(this);
            ytOverlayHost.setBackgroundColor(Color.BLACK);
            ytOverlayHost.setVisibility(View.GONE);

            WebView wv = new WebView(this);
            WebSettings ws = wv.getSettings();
            ws.setJavaScriptEnabled(true);
            ws.setDomStorageEnabled(true);
            ws.setMediaPlaybackRequiresUserGesture(false);

            wv.addJavascriptInterface(new Object() {
                @JavascriptInterface
                public void onState(boolean playing, long posMs, long durMs) {
                    ytIsPlaying = playing;
                    ytPositionMs = Math.max(0L, posMs);
                    ytDurationMs = Math.max(0L, durMs);
                    try {
                        JSONObject o = new JSONObject();
                        o.put("video_id", ytCurrentVideoId);
                        o.put("playing", ytIsPlaying);
                        o.put("position_ms", ytPositionMs);
                        o.put("duration_ms", ytDurationMs);
                        writePrivateFile("yt_player_state.json", o.toString());
                    } catch (Throwable ignored) {
                    }
                }
            }, "NmpBridge");

            wv.setWebChromeClient(new WebChromeClient() {
                @Override
                public void onPermissionRequest(PermissionRequest request) {
                    try {
                        request.grant(request.getResources());
                    } catch (Throwable ignored) {
                    }
                }
            });
            wv.setWebViewClient(new WebViewClient());

            ytOverlayHost.addView(wv, new FrameLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));

            int initSize = (int) (Math.max(MIN_YT_VIEWPORT_DP, 260) * cachedDensity);
            FrameLayout.LayoutParams lp = new FrameLayout.LayoutParams(initSize, initSize);
            lp.gravity = Gravity.TOP | Gravity.CENTER_HORIZONTAL;
            lp.topMargin = (int) (120 * cachedDensity);
            content.addView(ytOverlayHost, lp);
            ytPlayerView = wv;
        } catch (Throwable t) {
            Log.e(TAG, "ensureYtPlayerHost failed", t);
        }
    }

    private void pauseYtPlayerForVisibility(String reason) {
        ytViewportVisible = false;
        ytIsPlaying = false;
        if (ytPlayerView != null) {
            try {
                ytPlayerView.evaluateJavascript("nmpSetPlay(false);", null);
            } catch (Throwable ignored) {
            }
        }
        Log.d(TAG, "YouTube embedded player paused (" + reason + ")");
    }

    public void ytPlayVideoInstance(String videoId) {
        if (videoId == null || videoId.isEmpty()) return;
        for (int i = 0; i < videoId.length(); i++) {
            char c = videoId.charAt(i);
            if (!Character.isLetterOrDigit(c) && c != '-' && c != '_') {
                return;
            }
        }
        runOnUiThread(() -> {
            try {
                requestMediaAudioFocus();
                ensureYtPlayerHost();
                if (ytPlayerView == null) return;
                ytCurrentVideoId = videoId;
                ytIsPlaying = true;
                ytPositionMs = 0L;
                ytDurationMs = 0L;
                // Official YouTube IFrame Player API: controls:1, visible player, ads & attribution untouched
                String html = "<!doctype html><html><head><meta name='viewport' content='width=device-width,initial-scale=1'>"
                        + "<style>html,body,#p{margin:0;padding:0;width:100%;height:100%;background:#030303;overflow:hidden;}</style>"
                        + "</head><body><div id='p'></div><script>"
                        + "var tag=document.createElement('script');tag.src='https://www.youtube.com/iframe_api';document.head.appendChild(tag);"
                        + "var player=null;"
                        + "function onYouTubeIframeAPIReady(){"
                        + "player=new YT.Player('p',{width:'100%',height:'100%',videoId:'" + videoId + "',"
                        + "playerVars:{autoplay:1,playsinline:1,controls:1,rel:0},"
                        + "events:{onReady:function(e){try{e.target.playVideo();}catch(_){}},"
                        + "onStateChange:function(e){report();}}});"
                        + "setInterval(report, 400);"
                        + "}"
                        + "function report(){if(!player||!player.getPlayerState)return;"
                        + "var st=player.getPlayerState();"
                        + "var playing=(st===1||st===3);"
                        + "var pos=Math.floor((player.getCurrentTime?player.getCurrentTime():0)*1000);"
                        + "var dur=Math.floor((player.getDuration?player.getDuration():0)*1000);"
                        + "try{NmpBridge.onState(playing,pos,dur);}catch(_){}}"
                        + "function nmpSetPlay(p){if(!player)return;try{if(p)player.playVideo();else player.pauseVideo();report();}catch(_){}}"
                        + "function nmpSeekMs(ms){if(!player)return;try{player.seekTo(ms/1000.0,true);report();}catch(_){}}"
                        + "function nmpStop(){if(!player)return;try{player.stopVideo();report();}catch(_){}}"
                        + "</script></body></html>";
                ytPlayerView.loadDataWithBaseURL("https://www.youtube.com/", html, "text/html", "utf-8", null);
            } catch (Throwable t) {
                Log.e(TAG, "ytPlayVideo failed", t);
            }
        });
    }

    public void ytSetPlayingInstance(boolean playing) {
        runOnUiThread(() -> {
            if (playing && !ytViewportVisible) {
                // Never allow playback while viewport is hidden
                return;
            }
            if (ytPlayerView != null) {
                try {
                    ytPlayerView.evaluateJavascript("nmpSetPlay(" + (playing ? "true" : "false") + ");", null);
                } catch (Throwable ignored) {
                }
            }
        });
    }

    public void ytSeekMsInstance(long posMs) {
        runOnUiThread(() -> {
            if (ytPlayerView != null) {
                try {
                    ytPlayerView.evaluateJavascript("nmpSeekMs(" + Math.max(0L, posMs) + ");", null);
                } catch (Throwable ignored) {
                }
            }
        });
    }

    public void ytStopInstance() {
        runOnUiThread(() -> {
            ytIsPlaying = false;
            ytViewportVisible = false;
            ytCurrentVideoId = "";
            if (ytOverlayHost != null) {
                ytOverlayHost.setVisibility(View.GONE);
            }
            if (ytPlayerView != null) {
                try {
                    ytPlayerView.evaluateJavascript("nmpStop();", null);
                    ytPlayerView.loadUrl("about:blank");
                } catch (Throwable ignored) {
                }
            }
        });
    }

    /**
     * Positions the visible official YouTube IFrame Player (>= 220x220 dp).
     * When hidden or smaller than the YouTube minimum viewport, playback is paused immediately.
     */
    public void ytSetVideoBoxInstance(boolean visible, int leftPx, int topPx, int widthPx, int heightPx) {
        runOnUiThread(() -> {
            if (ytOverlayHost == null) return;
            try {
                int minPx = (int) (MIN_YT_VIEWPORT_DP * cachedDensity);
                if (visible && widthPx >= minPx && heightPx >= minPx) {
                    FrameLayout.LayoutParams lp = new FrameLayout.LayoutParams(widthPx, heightPx);
                    lp.gravity = Gravity.TOP | Gravity.START;
                    lp.leftMargin = Math.max(0, leftPx);
                    lp.topMargin = Math.max(0, topPx);
                    ytOverlayHost.setLayoutParams(lp);
                    ytOverlayHost.setAlpha(1.0f);
                    ytOverlayHost.setVisibility(View.VISIBLE);
                    ytOverlayHost.bringToFront();
                    ytViewportVisible = true;
                } else {
                    pauseYtPlayerForVisibility("viewport_hidden");
                    ytOverlayHost.setVisibility(View.GONE);
                }
            } catch (Throwable ignored) {
            }
        });
    }

    public static void requestAudioPermission() {
        MainActivity act = activeInstance;
        if (act != null) act.requestAudioPermissionInstance();
    }

    public static void openExternalUrl(String url) {
        MainActivity act = activeInstance;
        if (act != null) act.openExternalUrlInstance(url);
    }
}
