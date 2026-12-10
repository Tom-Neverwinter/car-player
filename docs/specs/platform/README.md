# Platform reference: a Rust-first Android music player with Android Auto

Researched 2026-12-07 for: Pixel 9 Pro XL, Android 17 (API 37), arm64-v8a only. The car is a 2024 Corolla with wireless Android Auto. Integrations: Last.fm, Kodi, Home Assistant.

Versions and dates come from crates.io, GitHub and developer.android.com, checked on 2026-12-07. **(unverified)** marks anything I could not confirm from a primary source. Related docs: [Pixel 9 Pro XL audio facts](../pixel9proxl/README.md), [project plan](../../../media-player-plan.md).

Saved page extracts (Last.fm blocks automated fetches, so these are kept locally): [`files/`](files/)

---

## 0. Key conclusions

1. **Android Auto forces Java (or Kotlin).** Android Auto finds and drives a media app only through a bound `MediaBrowserService` / Media3 `MediaLibraryService` and a `MediaSession`. These are Java classes behind Binder IPC, and the NDK has no equivalent. A Java shim is **mandatory**. It does not have to be Kotlin: Media3 works from plain Java.
2. **The shim is small and mostly glue: about 600–900 lines of Java.** The best pattern is a Media3 **`SimpleBasePlayer` subclass** that reflects state from Rust and forwards every command to Rust. Media3 then handles the session, the notification, the foreground service, media buttons and Android Auto compatibility. A real project already does this: RSPlayer (§7), with about 1,100 lines of Kotlin.
3. **Everything else can be Rust.** That covers decoding (Symphonia), output (AAudio through the `ndk` crate), the library DB (rusqlite), the scoring, cooldown and season logic, and the Last.fm, Kodi and Home Assistant clients.
4. **Audio focus must be requested in Java.** `AudioManager.requestAudioFocus` has no NDK API. On Android 17, background audio also needs a foreground service that has while-in-use capability (§1.7), which Media3's service provides.
5. **Compressed offload (MP3/AAC on the DSP) is now reachable from Rust.** AAudio gained `AAUDIO_PERFORMANCE_MODE_POWER_SAVING_OFFLOADED` and `AAUDIO_FORMAT_MP3/AAC_*` in **API 36**. The `ndk-sys` bindings do not have them yet (checked on master, 2026-12-07), so we declare about 6 `extern "C"` functions ourselves. Treat this as an experiment, not the baseline (§3.4).
6. **UI:** use **Slint** for the phone UI (big-button/XMB-style, Rust-native, released monthly). Its catch is no Android screen-reader support (§4). The Android Auto screen is drawn by Android Auto from the MediaSession, not by our UI.
7. **Home Assistant has no MQTT `media_player`.** The practical options are a HACS custom integration (`bkbilly/mqtt_media_player`), or plain MQTT sensor/button entities plus HA's `universal` media player (§6.3).

---

## 1. Android Auto for media apps

### 1.1 What the app must expose

| Requirement | Detail | Source |
|---|---|---|
| A browsable media service | `<service android:exported="true">` with intent-filter action `android.media.browse.MediaBrowserService`. With Media3 also add `androidx.media3.session.MediaLibraryService`. | [configure-manifest](https://developer.android.com/training/cars/media/configure-manifest), [serve-content](https://developer.android.com/media/media3/session/serve-content) |
| Car app descriptor | `<meta-data android:name="com.google.android.gms.car.application" android:resource="@xml/automotive_app_desc"/>` containing `<automotiveApp><uses name="media"/></automotiveApp>` | [media/auto](https://developer.android.com/training/cars/media/auto) |
| Icons | Launcher icon, plus a **monochrome** attribution icon via `<meta-data android:name="androidx.car.app.TintableAttributionIcon">`. Custom-action icons must be **vector drawables**. | configure-manifest, [enable-playback](https://developer.android.com/training/cars/media/enable-playback) |
| A MediaSession | Required actions: PLAY, PAUSE, STOP, PLAY_FROM_MEDIA_ID, **PLAY_FROM_SEARCH**. Optional: SKIP_TO_PREVIOUS/NEXT, a queue (`setQueue` + `ACTION_SKIP_TO_QUEUE_ITEM`). Media3 derives these from the `Player`'s available commands. | enable-playback |
| Initial state | Do **not** autoplay when Android Auto connects. The initial state is STOPPED/PAUSED/NONE/ERROR. Restore the last queue and position on a resume request. | enable-playback; quality guideline **MA-1** |
| Package validation | `onGetRoot` must quickly return non-null for Android Auto, the system and Assistant/Gemini, and do no slow work there. | [content-hierarchy](https://developer.android.com/training/cars/media/create-media-browser/content-hierarchy) |
| Errors | Send errors through the session (`MediaSession.sendError` / `setPlaybackException`) so Android Auto shows a message. | [control-playback](https://developer.android.com/media/media3/session/control-playback), [errors](https://developer.android.com/training/cars/media/errors) |

### 1.2 Browse tree limits
- The root hint `BROWSER_ROOT_HINTS_KEY_ROOT_CHILDREN_LIMIT` is usually **4**, and root children must be **browsable** (they become tabs). If the hint is absent, assume 4.
- **No pagination:** Android Auto ignores the `page`/`pageSize` of `onGetChildren`, so return each level in full but keep it short. Per-level item limits come from the design docs ([browsing views](https://developers.google.com/cars/design/android-auto/apps/browsing-views)) and are enforced by Android Auto while driving.
- Content-style extras (`DESCRIPTION_EXTRAS_KEY_CONTENT_STYLE_BROWSABLE/PLAYABLE/GROUP_TITLE/SINGLE_ITEM`, list vs grid) and `BROWSER_SERVICE_EXTRAS_KEY_SEARCH_SUPPORTED` are in [`MediaConstants`](https://github.com/androidx/media/blob/release/libraries/session/src/main/java/androidx/media3/session/legacy/MediaConstants.java) (constants verified 2026-12-07).
- Artwork: browse items need an artwork **URI**. For local art, serve `content://` URIs from a small `ContentProvider` (unverified detail: check [content-hierarchy, artwork](https://developer.android.com/training/cars/media/create-media-browser/content-hierarchy)).
- Plan for our 4 tabs: **Car Keepers · In Season · Mixes · Library** (Recently Added, Folders and Quiet Favorites go under Mixes/Library).

### 1.3 👍/👎 on the Now Playing screen
- **Use custom commands, not the rating API.** In Media3, define `CommandButton`s with the icon constants **`ICON_THUMB_UP_FILLED/UNFILLED`** and **`ICON_THUMB_DOWN_FILLED/UNFILLED`** (verified in `CommandButton.java`, `release` branch). Give each a custom `SessionCommand`. Allow them in `onConnectAsync` (`setAvailableSessionCommands`), publish them with `MediaSession.setMediaButtonPreferences(...)` (stabilized in Media3 1.12.0-beta01), and handle them in `onCustomCommand`. Swap FILLED/UNFILLED after a tap to show state ("stateful" actions need distinct icons).
- Slots: `SLOT_BACK`, `SLOT_FORWARD`, `SLOT_CENTRAL`, `SLOT_BACK_SECONDARY`, `SLOT_FORWARD_SECONDARY`, `SLOT_OVERFLOW`. Android Auto **reserves the prev/next positions**. Custom actions fill unused slots, and the rest go to the **overflow** menu. How many show inline depends on screen width. **Test on the DHU at 800×480 and 1280×720** before relying on 👍/👎 being one tap away. The Corolla's Android Auto resolution is unknown (unverified).
- Legacy path (what Android Auto actually receives): Media3 converts the buttons into `PlaybackState.CustomAction` with the extra `EXTRAS_KEY_COMMAND_BUTTON_ICON_COMPAT`, so Android Auto renders its standard thumb icons.
- The **rating API** (`MediaSession.Callback.onSetRating`, `ThumbRating`/`HeartRating`, and the legacy `RATING_THUMB_UP_DOWN`) exists. Android Auto does not show a rating control on Now Playing (unverified, widely reported), so it is only useful for other controllers.
- Distraction rules: buttons must respond within **2 s (DR-1)**, and disabled buttons must do nothing (**GB-1**).

### 1.4 Voice ("Hey Google, play … on <app>")
- Required by guideline **VC-1**. The legacy entry point is `onPlayFromSearch(query, extras)`, with extras `EXTRA_MEDIA_ARTIST/ALBUM/GENRE/PLAYLIST/TITLE`. An **empty query means "play something"** (resume or a smart mix). Don't block: set `STATE_CONNECTING` and search asynchronously. [voice-actions](https://developer.android.com/training/cars/media/voice-actions)
- In Media3, the request arrives as `onSetMediaItems`/`onAddMediaItems` with `MediaItem.RequestMetadata.searchQuery` set. In-app search uses `MediaLibrarySession.Callback.onSearch` + `onGetSearchResult`. [control-playback](https://developer.android.com/media/media3/session/control-playback)
- "Pause", "next song" and similar map to the normal session commands automatically.

### 1.5 Steering-wheel buttons
- The Corolla's next/prev/play buttons arrive as **media key events routed to the active MediaSession** (over Android Auto or Bluetooth AVRCP). Media3 maps them to `Player` methods, so nothing extra is needed. To build the plan's gesture layer (double-tap = 👍, §3B), intercept them in `MediaSession.Callback.onMediaButtonEvent()`. Media3 1.11.0 fixed AVRCP browsing of `MediaLibraryService` on API 36/37 ([release notes](https://developer.android.com/jetpack/androidx/releases/media3)).

### 1.6 Quality guidelines that matter (from [car-app-quality](https://developer.android.com/docs/quality-guidelines/car-app-quality?category=media))
**MA-1** no autoplay · **DR-1** buttons respond within 2 s · **DR-2/DR-3** launch and load content within 10 s · **VC-1** voice support · **IU-1** images only for album art/icons · **SA-1** no animations · **ST-1** no auto-scrolling text · **VD-2/VD-3** white system-tintable icons · **GB-1** disabled means nonfunctional · **VI-1** tell the user to use the phone only when safe. These are enforced for **Play Store** listing. Sideloaded apps run without review once "Unknown sources" is on (§1.8), but following them keeps the app safe to use.

### 1.7 Android 17 background-audio hardening (affects us directly)
From [bg-audio](https://developer.android.com/about/versions/17/changes/bg-audio):
- **All apps on Android 17:** background playback, audio focus and volume APIs need a visible activity or a non-`SHORT_SERVICE` foreground service. **Apps targeting API 37** additionally need that FGS to have **while-in-use (WIU)** capability, which it gets when started while the app is visible or by a user action such as a media key or notification click.
- Affected APIs include the **NDK ones: `AAudioStream_write`, NDK AudioTrack, OpenSL ES, Oboe**. A non-compliant app's audio is **silenced without an error**, and `requestAudioFocus` returns `AUDIOFOCUS_REQUEST_FAILED`.
- Google's mitigation: use Media3 `MediaSessionService`/`MediaLibraryService`, keep the `mediaPlayback` FGS alive through transient failures under 10 min, and stop it at the end of playback.
- Test with `adb shell cmd audio set-enable-hardening throw`, then look for `AudioHardening` entries in `dumpsys audio`/logcat.
- Other API 37 changes that matter: **`ACCESS_LOCAL_NETWORK` runtime permission** (Kodi and Home Assistant on the LAN need it, in the NEARBY_DEVICES group; see [behavior-changes-17](https://developer.android.com/about/versions/17/behavior-changes-17)), **Certificate Transparency on by default**, and **native libraries loaded with `System.load()` must be read-only** (fine for `System.loadLibrary` from the APK).

### 1.8 Testing: DHU, MCT, sideloading
- **DHU**: in SDK Manager, open SDK Tools and install "Android Auto Desktop Head Unit Emulator". It installs to `SDK/extras/google/auto/` (DHU 2.x; 2.1 is on the beta channel). Connect with `desktop-head-unit --usb` (AOA; on Windows it may need WinUSB and `adb kill-server`), **or** start the "head unit server" in Android Auto's developer menu, run `adb forward tcp:5277 tcp:5277`, then `desktop-head-unit.exe`. Useful console commands: `keycode media_next`, `mic play …wav`, `day/night`, `restrict all` (simulates driving), `focus audio off`. Config: `~/.android/headunit.ini` (`resolution = 800x480|1280x720|1920x1080`, `playbackstatus = true`). [DHU](https://developer.android.com/training/cars/testing/dhu)
- **Android Auto developer mode**: Settings → Apps → Android Auto → Additional settings in the app → About → tap "Version and permission info" 10×. Then in the overflow menu: Developer settings → **"Unknown sources"**. This lets non-Play **media** apps appear in the real car. [testing](https://developer.android.com/training/cars/testing)
- **Media Controller Test** app ([android-media-controller](https://github.com/googlesamples/android-media-controller)) and `adb shell dumpsys media_session` check the session without a car.
- Required startup scenarios: the service starts **before any Activity**, when no Activity can be shown, and after force-stop or cleared data. **This is the main Rust risk** (§8.4): the Rust core must initialize from the Service, not from the UI.

### 1.9 Can any of this be done from Rust/NDK?

**No, not the service side.** Reasons:
- Android Auto binds to a **Java `Service`** declared in the manifest and talks to it over Binder with `MediaBrowser`/`MediaController` (AIDL parcelables: `Bundle`, `MediaItem`, `PlaybackState`). The NDK has **no MediaSession, MediaBrowserService, notification or foreground-service API**. Only `NativeActivity` exists as a native entry point, and there is no `NativeService`.
- Audio focus (`AudioManager`), `MediaStore`, SAF (`ContentResolver`), `JobScheduler` and runtime permissions are Java-only too.
- In theory Rust could subclass nothing and instead call every Java API through JNI from inside a Java class we still have to write. That gives no benefit over writing the glue in Java.

**What Rust *can* do over JNI:** call any Java API (`jni` crate, or generated bindings via `java-spaghetti`), and receive calls from Java `native` methods. So the shim is a set of Java classes whose methods are one-line forwards into Rust, plus Rust → Java callbacks for state changes.

#### Minimal Java shim (plain Java, no Kotlin)

| Class | Extends | Job | Rough size |
|---|---|---|---|
| `App` | `android.app.Application` | `System.loadLibrary("player")`, then `Native.init(context, filesDir)`. This starts the Rust core **regardless of which component started the process**. | ~25 |
| `Native` | — | `static native` methods into Rust, plus `static` callback methods Rust calls (state changed → `Handler.post` → `player.invalidateState()`) | ~80 |
| `RustPlayer` | Media3 `SimpleBasePlayer` | `getState()` builds `State` from a Rust snapshot (queue, position, playWhenReady, metadata). `handleSetPlayWhenReady/handleSeek/handleSetMediaItems/handleSetShuffleModeEnabled…` call Rust. It also requests and abandons **audio focus**, because `SimpleBasePlayer` does not do this (ExoPlayer does). | ~250 |
| `PlaybackService` | Media3 `MediaLibraryService` | Builds the `MediaLibrarySession`. Callbacks: `onGetLibraryRoot`, `onGetChildren`, `onGetItem`, `onSearch`/`onGetSearchResult`, `onSetMediaItems` (voice), `onConnectAsync` (allow 👍/👎), `onCustomCommand` (→ Rust), `onMediaButtonEvent` (gestures). Converts Rust structs to `MediaItem`. | ~300 |
| `ArtProvider` | `ContentProvider` | `openFile()` returns a pipe/fd of the art bytes Rust extracted, for Android Auto artwork URIs | ~60 |
| `MainActivity` | `android.app.NativeActivity` (Slint needs NativeActivity or a subclass) | Runtime permissions (`READ_MEDIA_AUDIO`, `POST_NOTIFICATIONS`, `ACCESS_LOCAL_NETWORK`), then hand over to Rust UI | ~60 |
| `RescanJob` (optional) | `android.app.job.JobService` | Charging/idle library rescan and scrobble flush → Rust | ~40 |

About **800 lines total**, all mechanical. For comparison, RSPlayer's Kotlin equivalent is `BackendPlayer` 253 + `PlaybackService` 443 + `MediaLibrary` 373 + `NativeBackend` 26 lines, and it also has a WebSocket client because it talks to its Rust backend over in-process WebSocket instead of JNI.

**Alternative without AndroidX:** implement the framework `android.service.media.MediaBrowserService` + `android.media.session.MediaSession` directly, as Kodi does (§7). This needs no Gradle dependencies, and the Java could even be compiled from `build.rs` with the `android-build` crate. It costs more shim code: the notification, foreground-service lifecycle, `PlaybackState` building and focus all become ours. **Media3 is the better trade.** It is also what Google's Android 17 hardening guidance assumes.

#### How Java talks to Rust: options

| Option | Status (2026-12-07) | Fit |
|---|---|---|
| **`jni` crate** | 0.22.4 (2026-03-16), very active. 0.22 added `bind_java_type!` and native-method macros. | **Recommended.** Hand-written `extern "system" fn Java_…` or `RegisterNatives`. No runtime dependencies. Works with Java. |
| `uniffi` | 0.33.0 (2026-11-25), Mozilla | Generates **Kotlin** bindings and uses **JNA** at runtime. Java output only through the third-party [`uniffi-bindgen-java`](https://github.com/IronCoreLabs/uniffi-bindgen-java) 0.5.2 (2026-09). Good for large APIs, but adds Kotlin/JNA, which the owner doesn't want. |
| `robusta_jni` | crate 0.2.2 (2023-10), repo touched 2026-09 | Effectively stale on crates.io. Avoid. |
| `java-spaghetti` | 0.2.0 (2024-04) | Generates Rust bindings **to call Android Java APIs** from Rust. Optional, for heavier Rust → Java use. |
| `android-build` | 0.1.4 (2026-05), Project Robius | Compiles `.java` in `build.rs` (like `cc` for Java). Useful only for a Gradle-free framework-API shim. |
| In-process socket (RSPlayer style) | — | Simple and debuggable, but adds serialization and latency. JNI is better for the 2 s DR-1 budget and for battery. |

**Real projects that use the Java/Kotlin shim + native core pattern:** Mozilla [application-services](https://github.com/mozilla/application-services) (Rust + UniFFI → Firefox Android), [matrix-rust-sdk](https://github.com/matrix-org/matrix-rust-sdk) → Element X Android (UniFFI), Signal [libsignal](https://github.com/signalapp/libsignal) (hand-written `jni` bridge to Java), Kodi (C++ `NativeActivity` + 48 Java glue classes including `XBMCMediaSession` with `native void _onPlayRequested()`), and **RSPlayer** (Rust/Symphonia/cpal engine + Media3 `SimpleBasePlayer` facade + `MediaLibraryService` for Android Auto).

---

## 2. Rust on Android tooling

| Tool | Latest (verified) | Status / notes |
|---|---|---|
| **NDK** | r30 LTS `30.0.16248370`; r31 beta 1 | Use r30. Slint's prebuilt Skia requires **r30+**. |
| **cargo-ndk** | 4.1.2 (2025-08-09) | Maintained. `cargo ndk -t arm64-v8a -o app/src/main/jniLibs build --release`. **Recommended** for building the `.so`. |
| **rust-android-gradle** (Mozilla) | v0.11.0 (2026-11-16) | Maintained. 0.11 **needs AGP 9 / Gradle 9.1+** (use 0.10.0 for AGP 8). The alternative is a 10-line Gradle `Exec` task that runs cargo-ndk before `merge*JniLibFolders`. Either works. |
| **android-activity** | 0.6.1 (2026-03-24) | `NativeActivity` and `GameActivity` (4.4.0) backends. The UI entry point (`android_main`) for Slint/egui/winit. |
| **`ndk` crate** | 0.9.0 (2024-04-26); master active (last commit 2026-10-30) | Safe wrappers: `audio` (AAudio), `media::media_codec`, `media_format`, `image_reader`, `native_window`, `looper`, `asset`… **No `AMediaExtractor` wrapper** (only raw `ndk-sys`). **No API 36 offload symbols** even on master. |
| `ndk-context` | 0.1.1 (2022) | Global JavaVM/Context used by cpal and others. **Initialize it ourselves from `Native.init`** when the Service starts the process (android-activity only does this for the Activity). |
| cargo-apk | crate 0.10.0 (2023-11) | Builds NativeActivity APKs with no Java. **Can't add a Java shim or AndroidX**, so it doesn't fit. |
| xbuild (`x`) | v0.2.1-alpha (2025-08) | Alpha. Same limitation. Not recommended. |
| **android_logger** | 0.15.1 (2025-06-29) | `log` → logcat. Add `log-panics` or a panic hook so panics reach logcat. |

Notes:
- **Gradle stays.** Media3 is an AAR, and the shim, manifest, resources and signing all want AGP. The project already has the SDK and JDK 25 (plan §9).
- **Debugging:** Android Studio's native debugger (LLDB) attaches to the `.so` if it is built with debuginfo; use `ndk-stack` for tombstones. **Never let a panic unwind across JNI:** wrap every `extern "system"` entry point in `std::panic::catch_unwind` and turn the panic into a Java exception or an error code.
- **App size** (estimates, unverified): Symphonia (all codecs), rusqlite (bundled SQLite), rustls/HTTP and the Slint renderer come to roughly 8–15 MB of arm64 `.so` before compression. Shrink it with `[profile.release] lto = "fat"`, `codegen-units = 1`, `opt-level = "s"`, `strip = true`, and `panic = "abort"` (only if every JNI entry point is covered differently). Media3 session plus common adds about 1–2 MB dex (estimate). FFmpeg, if added, is the big one (5–15 MB depending on the build).
- **16 KB pages:** Google Play requires 16 KB-aligned `.so` files. The Pixel uses 4 KB pages, but align anyway (`-C link-arg=-Wl,-z,max-page-size=16384`). Recent NDKs default to it (unverified for Rust's linker invocation).

---

## 3. Audio output from Rust

### 3.1 Options
| Crate | Latest | Verdict |
|---|---|---|
| **`ndk::audio` (AAudio)** | ndk 0.9.0 | **Use this.** It exposes `AudioStreamBuilder::performance_mode(PowerSaving)`, `usage(Media)`, `content_type(Music)`, data and error callbacks, and blocking `write`. It is the only crate that gives the **deep-buffer** path control we need. |
| `cpal` | 0.18.2 (2026-08-16) | Active, with an AAudio host built on `ndk` 0.9. But it **never sets PowerSaving**: the default is NONE, and the `realtime` feature forces LowLatency (checked `src/host/aaudio.rs`). That is fine for prototypes and the desktop build, not for battery on Android. |
| `oboe` (oboe-rs) | 0.6.1 (2024-03-03), repo idle since | Stale, and wraps C++ Oboe. Avoid. AAudio is always present on API 26+. |

### 3.2 Power and latency modes
- `AAUDIO_PERFORMANCE_MODE_POWER_SAVING` uses "larger internal buffers and a data path that trades off latency for lower power", meaning the **deep-buffer** output. On this Pixel that is `deep-buffer-playback` (see the [device facts](../pixel9proxl/README.md)). Use `usage=MEDIA` and `content_type=MUSIC` so routing, ducking and Android Auto treat it as music. Use a **data callback**, not blocking writes: the callback runs on AAudio's high-priority thread, so the decode thread can fill a lock-free ring buffer in bursts and then sleep. [AAudio guide](https://developer.android.com/ndk/guides/audio/aaudio/aaudio)
- Handle **disconnects** (Bluetooth or Android Auto route changes) in the error callback by **reopening the stream from another thread**. Closing it inside the callback can deadlock.

### 3.3 Gapless
- Decoder side: Symphonia (0.6.1, 2026-08-13) has `FormatOptions { enable_gapless: true }`, which trims encoder delay and padding where the container signals it (LAME/Xing for MP3; MP4 support should be checked per file, unverified).
- Output side: keep **one AAudio stream open** across tracks and feed the next track's samples into the same ring buffer. Reopen only when the sample rate or channel count changes, or resample to the stream rate to avoid that (unverified whether this Pixel's deep-buffer path accepts 44.1 and 48 kHz natively without the mixer resampling; check with `dumpsys media.audio_flinger`).

### 3.4 Compressed offload (MP3/AAC decoded by the DSP)
- **Java route:** `AudioTrack` offload (`AudioManager.isOffloadedPlaybackSupported`, `setOffloadedPlayback`), or Media3 `AudioOffloadPreferences` (`AUDIO_OFFLOAD_MODE_ENABLED`, `setIsGaplessSupportRequired(true)`). [track-selection](https://developer.android.com/media/media3/exoplayer/track-selection)
- **NDK route (API 36+):** `AAUDIO_PERFORMANCE_MODE_POWER_SAVING_OFFLOADED` with `AAudioStreamBuilder_setFormat(AAUDIO_FORMAT_MP3 | AAC_LC | AAC_HE_V1/V2 | AAC_ELD | AAC_XHE | OPUS)`, `AAudioStream_setOffloadDelayPadding`, `AAudioStream_setOffloadEndOfStream` and `AAudioStreamBuilder_setPresentationEndCallback`. The stream accepts **compressed frames** (we demux in Rust, the DSP decodes), and the app can queue several seconds and sleep. [NDK audio reference](https://developer.android.com/ndk/reference/group/audio)
- The **`ndk-sys` master does not declare these** (grep on 2026-12-07 found only NONE/POWER_SAVING/LOW_LATENCY). Add our own `extern "C"` block linked against `libaaudio.so`, with `#[cfg]`/runtime checks for API ≥ 36.
- This Pixel advertises `compress-offload-playback` with gapless for **MP3, AAC-LC, HE-AAC v1/v2** (not Opus, per the device dump). Offload means **no app-side DSP** (EQ, ReplayGain via our code, crossfade, the car profile), so use it only when DSP is off. **Make it phase 2**; PCM to deep-buffer is the baseline.

### 3.5 Audio focus
- There is **no NDK audio focus API**. Request and abandon it in Java (`AudioManager.requestAudioFocus(AudioFocusRequest)` with `USAGE_MEDIA`/`CONTENT_TYPE_MUSIC`) inside `RustPlayer`. Forward focus changes to Rust (pause/duck/resume). Since API 31 the system fades out the loser and auto-ducks, and since API 35 focus is only granted to the top app or an FGS. [audio-focus](https://developer.android.com/media/optimize/audio-focus)

### 3.6 Platform decoders (Codec2) from Rust
- **Yes.** `AMediaCodec_createDecoderByType("audio/mpeg"|"audio/mp4a-latm"|"audio/flac"|"audio/opus"|"audio/vorbis")` from the NDK (safe wrapper `ndk::media::media_codec`, async callbacks since ndk 0.8) uses the same Codec2 software decoders that run in the **sandboxed `mediaswcodec` process**, so a malformed file crashes that process, not ours. Built-in decoders: MP3, AAC (LC/HE/xHE/ELD), FLAC, Opus, Vorbis, PCM, AMR ([supported formats](https://developer.android.com/media/platform/supported-formats)).
- Demuxing: `AMediaExtractor` exists in `ndk-sys` but has **no safe wrapper**. Simpler: demux with Symphonia and feed packets to AMediaCodec.
- Trade-off: Symphonia in-process is simpler and portable to Windows, and safe Rust; AMediaCodec is sandboxed and maintained by Google. A reasonable policy: **Symphonia by default; AMediaCodec as a fallback** for files Symphonia rejects, and for AAC variants (HE-AACv2/xHE) where Symphonia's AAC support is limited (unverified; check Symphonia's codec table).

---

## 4. UI in Rust on Android

Android Auto draws its own UI from the MediaSession and browse tree, so the phone UI is only for library management, settings and the XMB/"big mode".

| Toolkit | Latest (verified) | Android maturity | Accessibility (TalkBack) | IME / text input | XMB / big-button fit |
|---|---|---|---|---|---|
| **Slint** | 1.19.1 (2026-11-24); monthly releases | **Good.** `backend-android-activity-06`, NativeActivity or GameActivity, regular Android fixes (1.19: native-like selection, IME suggestions/Enter, keyboard layouts). Licence: GPLv3 / royalty-free / commercial (check the terms for a personal app, unverified). | **None found on Android.** The Android backend (`i-slint-backend-android-activity`) has no AccessKit dependency (checked Cargo.toml); desktop has accessibility. Unverified on device. | Good as of 1.19 | **Excellent:** declarative `.slint` markup, animations, custom widgets, GPU (Skia/FemtoVG) |
| **egui / eframe** | 0.38.0 (2026-12-01) | Works via winit + android-activity. Rough edges (lifecycle, insets). | **Plumbing exists:** `accesskit_winit` depends on `accesskit_android` 0.10 (2026-12-06) on Android. Quality on device unverified. | Weak on native Android (unverified) | OK for tools; looks "developer UI". Custom XMB styling takes work. |
| **Dioxus** (mobile) | 0.7.10 (2026-11-27) | Renders in the **system WebView** (wry). A WGPU/native renderer is experimental. | Good: it's a WebView | Good: WebView | Fine with HTML/CSS. Adds a WebView process and memory. |
| **Tauri 2** (mobile) | 2.13.0 (2026-11-28) | Stable Android support (WebView). Mobile plugins are written in Kotlin/**Java**. RSPlayer uses it. | Good: WebView | Good | Same as Dioxus. You also write the UI in HTML/JS/TS unless you pair it with a Rust→WASM frontend. |
| **Makepad** | widgets 1.0.0 (2025-05-13); repo very active | Runs on Android (Robrix, a Matrix client). Few docs, own DSL. | None known (unverified) | Basic (unverified) | **Very good visually** (shader-driven, fluid). High learning cost. |
| **Iced** | 0.14.0 (2025-12-07) | **No official Android support** (unverified; community forks only) | — | — | Not an option |

**Recommendation: Slint**, with `MainActivity extends NativeActivity` from the Java shim.
- Why: it is the most Android-capable *Rust-native* toolkit, fits a big-button XMB layout naturally, and has no WebView, which keeps memory and battery lower. Its monthly releases show active Android work.
- Trade-offs: (1) no TalkBack, acceptable for a personal app but worth knowing. (2) The NativeActivity/Service split: the UI's `android_main` thread and the Service's JNI calls share one Rust core singleton, so build it so that **neither depends on the other starting first**. (3) Licence terms must fit.
- Fallback: **Tauri 2 or Dioxus** if accessibility or rich text input becomes important. The Rust core stays the same, and only the UI changes.

---

## 5. Data

### 5.1 SQLite
| Crate | Latest | Verdict |
|---|---|---|
| **rusqlite** | 0.43.0 (2026-11-15) | **Use it** with `features = ["bundled"]`. The NDK has **no public SQLite API** (Android's `libsqlite.so` is private), so we must bundle it. It is synchronous, which suits a single DB thread with an mpsc command queue. Enable WAL, `PRAGMA foreign_keys=ON`, and FTS5 for search. |
| sqlx | 0.9.1 (2026-11-18) | Async and compile-time-checked queries, but needs a runtime (tokio) and is heavier. Not needed on-device. |
| diesel | 2.4.1 (2026-12-04) | An ORM over libsqlite3-sys. Possible, but adds friction for little gain. |
| turso (Rust rewrite of SQLite) | 0.8.4 (2026-12-02) | Pre-1.0. Don't bet the library DB on it yet. |
| redb / native_db | 5.0.1 / 0.8.2 | Key-value stores, not relational. Smart-playlist queries want SQL. |

File access: with `READ_MEDIA_AUDIO`, Rust can read files under `/storage/emulated/0/Music` by **direct path** (`std::fs`) for files MediaStore classifies as audio. Files that MediaStore does not index as audio (CUE, M3U, tracker/chiptune files) may be invisible (unverified per extension). In that case, use a **SAF tree URI** where Java opens an fd and passes it to Rust, or `MANAGE_EXTERNAL_STORAGE` (acceptable for a sideloaded app).

### 5.2 Background work (WorkManager is Java/AndroidX)
- Most of our "background" work happens **while the playback FGS is running** (scrobble flush, Now Playing, Home Assistant updates), so Rust threads in the service process are enough.
- For deferred work (rescan when charging or idle, flushing the scrobble queue when the network returns), use the **framework `JobScheduler`** with `setRequiresCharging`/`setRequiredNetworkType`. The shim is about 40 lines (`RescanJob extends JobService`, `onStartJob` → Rust on a thread → `jobFinished`). No AndroidX is needed. WorkManager adds nothing we need.
- Library change detection: a `ContentObserver` on `MediaStore.Audio` (Java, ~20 lines) → Rust, or a rescan on app start/charging.

---

## 6. Integrations

### 6.1 Last.fm ([API](https://www.last.fm/api); extracts saved in [`files/`](files/))
- **Auth for a mobile app:** `auth.getMobileSession` (username + password, **HTTPS POST only**) returns a session key `sk`. The alternative is the desktop flow: `auth.getToken`, then the browser opens `https://www.last.fm/api/auth/?api_key=…&token=…`, then `auth.getSession`. The token is valid 60 min and single-use. **Session keys don't expire** until the user revokes them, so store `sk` encrypted (Android Keystore via the shim, or an app-private file). Prefer the browser flow so we never handle the password.
- **Signing:** sort params alphabetically (excluding `format`/`callback`), concatenate `<name><value>`, append the shared secret, and MD5 it (`api_sig`). For batches, **sort `artist[10]` before `artist[1]`** (ASCII order).
- **`track.updateNowPlaying`**: send at track start; optional but recommended. **Don't retry failures.**
- **`track.scrobble`**: scrobble only if the **track is longer than 30 s** and it has been **played for at least half its duration or 4 minutes, whichever comes first**. `timestamp` = **start time, UTC Unix seconds**. Up to **50 per batch**. Keep a **persistent offline cache** and send it **in order, cached first**. Retry only on error **11/16**. On **9**, re-authenticate. Any other error means drop it, don't retry. Responses can be "ok" with `ignored` codes (1 artist, 2 track, 3 too old, 4 future, 5 daily limit). Don't feed Now Playing corrections back into scrobbles. Use tag metadata, never filenames.
- **`track.love`** (`artist`, `track`, `sk`, POST) for 👍; `track.unlove` is optional for 👎.
- Rust crates: `rustfm-scrobble` 1.1.1 (2021, stale), `lastfm` 0.10.0 (2024, read-only history), `lastfm-client` 5.1.0 (2026-11, read/analytics). **Write our own small client** (~200 lines: signing, form POST, XML/JSON parse) on `ureq`/`reqwest`. The protocol is tiny and the existing crates are stale or read-only.

### 6.2 Kodi JSON-RPC ([wiki](https://kodi.wiki/view/JSON-RPC_API))
- **Versions:** Kodi **21.3 "Omega"** (2025-10-31) is the current stable release, with API **v13.5** per the wiki. Kodi **22 "Piers"** is at **22.0rc2** (2026-11-10), listed as API "v13.2000.0" on the wiki. The [v13 page](https://kodi.wiki/view/JSON-RPC_API/v13) was last edited 2026-05-07. Always call **`JSONRPC.Version`** and use `JSONRPC.Introspect` as the authoritative schema.
- **Transports:** HTTP `POST /jsonrpc` (webserver, default port **8080**, HTTP Basic auth if set). **WebSocket and raw TCP on port 9090**, which require "Allow remote control from applications on other systems". The TCP stream has **no delimiters** (match braces). WebSocket is the easier way to get notifications.
- **Methods we need:** `Player.Open` (item `{file}`/`{songid}`/`{albumid}`/`{playlistid, position}`, options `{resume, shuffled, repeat}`), `Player.GetActivePlayers`, `Player.GetItem`, `Player.GetProperties` (position), `Player.Seek`, `Playlist.Clear`/`Playlist.Add`, `AudioLibrary.GetSongs` (with filter, to match artist/title → `songid`), `AudioLibrary.SetSongDetails` (`userrating` for rating sync).
- **Notifications:** `Player.OnPlay`, `Player.OnAVStart`, `Player.OnStop`, `AudioLibrary.OnUpdate`, `AudioLibrary.OnScanFinished`…
- **"Continue on Kodi":** match the queue to Kodi's own library (`AudioLibrary.GetSongs` filter), then `Playlist.Add` with `songid`s, then `Player.Open {playlistid:0, position}`, then `Player.Seek`. Fallback: serve the files from the phone over HTTP (an embedded Rust server) and `Player.Open {file:"http://phone:port/…"}`.
- Rust crates: none maintained. **Write a thin JSON-RPC client** (`serde_json` + `tokio-tungstenite` or `tungstenite`).
- Android 17: **`ACCESS_LOCAL_NETWORK`** permission is needed to reach Kodi on the LAN.

### 6.3 Home Assistant
- **REST API:** `/api/` with `Authorization: Bearer <long-lived token>`. `POST /api/services/<domain>/<service>`, `POST /api/events/<type>`. `POST /api/states/<entity_id>` creates or updates a *state* (not a real, controllable entity; it is lost on restart). See [HA REST API](https://developers.home-assistant.io/docs/api/rest/) (unverified URL; the developer docs moved to contributors.home-assistant.io).
- **WebSocket API:** `ws://ha:8123/api/websocket`. Handshake: `auth_required` → `{type:auth, access_token}` → `auth_ok`. Then commands with increasing `id`: `subscribe_events`, `subscribe_trigger`, `call_service` (+`return_response`), `get_states`, `fire_event`, `ping`. [websocket-api](https://contributors.home-assistant.io/core/internals/websocket-api/)
- **MQTT discovery has no `media_player` platform.** The MQTT integration supports 32 platforms (alarm_control_panel … water_heater) and media_player isn't one ([MQTT docs](https://www.home-assistant.io/integrations/mqtt/), checked 2026-12-07).
- **Options for "the app as a media_player":**
  1. **HACS custom integration [`bkbilly/mqtt_media_player`](https://github.com/bkbilly/mqtt_media_player)** (MIT, release 2026.11.1). The app publishes state, title, artist, album art and volume to MQTT topics, and HA's `media_player` sends play/pause/next/prev/volume/play_media back. **Best fit** if the owner accepts one HACS install. The phone runs an MQTT client (`rumqttc` 0.25.1).
  2. **No custom code in HA:** publish standard **MQTT discovery entities** (`sensor` for title/artist/state, `button` for 👍/👎/next, `select` for mixes) and combine them with HA's built-in **[`universal`](https://www.home-assistant.io/integrations/universal/) media player**. `children` is optional, `state_template` and `attributes` can read sensors, and `commands` can call `mqtt.publish`. It is entirely YAML.
  3. **The HA Companion app** already exposes the phone's **media session sensor** (state and per-package metadata) and accepts the `command_media` notification (`media_command: play|pause|next|previous|…`, `media_package_name`) ([sensors](https://companion.home-assistant.io/docs/core/sensors), [notification commands](https://companion.home-assistant.io/docs/notifications/notification-commands)). It costs us **zero code**, but it is read-mostly and has no 👍/👎.
  4. A custom HA integration in Python, or the HACS [`template-media-player`](https://github.com/EuleMitKeule/template-media-player): more work, with no advantage over option 1.
- Recommendation: **option 2 by default** (no HA add-ons), **option 1** for a true `media_player` card. Rating events go out as MQTT `event` entities or an HA `fire_event` over WebSocket.
- Rust crates: `hass-rs` 0.6.0 (2026-11-28, async WebSocket client, maintained), `rumqttc` 0.25.1. `hass-mqtt-discovery` (2022) is stale; write the discovery JSON ourselves.

---

## 7. Reference projects

**Poweramp API**: [maxmpz/powerampapi](https://github.com/maxmpz/powerampapi). The licence allows redistribution only for software that communicates with Poweramp (custom BSD-like). Last commit 2026-12-05 (build-1039 resources).
- An intent/`ContentProvider`-based API: `PowerampAPI` commands (play/pause/next, seek, queue), status broadcasts (`TRACK_CHANGED`, `STATUS_CHANGED`) and a provider for library/queue/playlists.
- Includes examples for the API, lyrics plugins, the provider, skins and visualization presets.
- Useful as a **feature checklist** and an example of a clean "external control" surface. Not code to reuse.

**Auxio**: [OxygenCobalt/Auxio](https://github.com/OxygenCobalt/Auxio), GPL-3.0, v4.1.5 (2026-08-04).
- Kotlin, Media3 ExoPlayer, Hilt. `playback/service/` has `MediaSessionHolder`, `ExoPlaybackStateHolder`, `BetterShuffleOrder` and a ReplayGain `AudioProcessor`.
- `music/service/MusicBrowser.kt` + `TabNode.kt` build the **Android Auto browse tree with tabs**, which maps directly onto our §1.2.
- The **`musikr`** module is its own tag reader in **C++ (TagLib) over JNI**, a native-core-plus-JNI example inside a Kotlin app.

**Gramophone**: [FoedusProgramme/Gramophone](https://github.com/FoedusProgramme/Gramophone), GPL-3.0, 1.1.2 (2026-08-20).
- Kotlin + Media3 (`GramophonePlaybackService`).
- The **`hificore`** module has C++ `NativeTrack.cpp` and `android_linker_ns.cpp`, which reach the *private* native AudioTrack through linker-namespace tricks. It is interesting for bit-perfect/offload ideas, **but don't copy it**: private APIs break across Android versions.

**VLC for Android**: [videolan/vlc-android](https://github.com/videolan/vlc-android), app GPL-2.0+, libVLC LGPL-2.1+ (unverified exact text); very active.
- Kotlin app over **libVLC (C) via JNI**: the "big native engine + JVM shell" split we want.
- `PlaybackService : MediaBrowserServiceCompat` with `MediaSessionCompat`, `MediaSessionCallback.kt` and `MediaBrowserCallback.kt` (legacy compat APIs, not Media3), and it ships `automotive_app_desc.xml`. A good real-world **Android Auto browse/voice-search** reference with a native engine.

**Kodi (Android)**: [xbmc/xbmc](https://github.com/xbmc/xbmc), GPL-2.0. Stable 21.3 Omega; 22.0rc2 "Piers" (2026-11-10).
- C++ core. `Main.java.in` **extends `NativeActivity`** and calls `System.loadLibrary`. There are 48 Java glue classes in `tools/android/packaging/xbmc/src/`.
- `XBMCMediaSession.java` uses the **framework** `android.media.session.MediaSession` with `native void _onPlayRequested()` callbacks: exactly the "Java forwards to native" shim, without AndroidX.
- A JNI wrapper library (`libandroidjni`) gives the C++ side typed access to Java APIs, like `java-spaghetti` would for us.
- It is also the server side of our §6.2.

**Rust music players worth studying**
- **RSPlayer**: [ljufa/rsplayer](https://github.com/ljufa/rsplayer), MIT, active (2026-12-01). The **closest architectural match**: a Symphonia + cpal engine, a Tauri 2 Android app, and a **Kotlin `BackendPlayer : SimpleBasePlayer`** facade with a `PlaybackService : MediaLibraryService` (Android Auto) and focus handled in Kotlin. Its README calls the engine "pure Rust", and its comments note that the backend plays through AAudio without requesting focus. Difference: Kotlin talks to Rust over an in-process WebSocket rather than JNI.
- **termusic**: [tramhao/termusic](https://github.com/tramhao/termusic), GPL-3.0, v0.13.2 (2026-05). A TUI player with a **"rusty" Symphonia backend** alongside mpv/GStreamer. A good gapless, queue and backend-abstraction reference.
- **librespot**: [librespot-org/librespot](https://github.com/librespot-org/librespot), MIT. Spotify protocol, which we don't use, but its **audio pipeline** is a mature Rust example: Symphonia decoding, gapless, normalisation, pluggable sinks.
- **music-player**: [tsirysndr/music-player](https://github.com/tsirysndr/music-player), MIT, active. A daemon with a **SQLite + FTS5** library, gRPC/GraphQL APIs and UPnP. It now uses Rockbox-derived playback crates. A library/indexing design reference.
- **rmpc**: [mierak/rmpc](https://github.com/mierak/rmpc), BSD-3. A modern Rust MPD client. UI/queue ideas only.
- **Flick**: [moss-apps/Flick](https://github.com/moss-apps/Flick), MIT, Flutter + Rust/Symphonia. **Mornye** (LGPL-3.0, Flutter + Rust + "thin platform bridges", AAudio exclusive mode per its wiki). Both are Android Rust audio engines with non-Rust UIs. Details unverified beyond their READMEs.
- Festival ([hinto-janai/festival](https://github.com/hinto-janai/festival), MIT) is dormant (last push 2024-03), so skip it.

---

## 8. Proposed architecture

### 8.1 Split

```
┌───────────────────────── one APK, one process ─────────────────────────┐
│ Java shim (~800 lines, no logic)              Rust: libplayer.so       │
│                                                                        │
│ App.onCreate ── Native.init(ctx) ───────────► core::init (DB, engine,  │
│                                                 ndk_context init)      │
│ PlaybackService : MediaLibraryService           ┌──────────────────┐   │
│   onGetChildren/onSearch ── JNI ──────────────► │ library (rusqlite│   │
│   onSetMediaItems (voice) ── JNI ─────────────► │  + FTS5), scoring│   │
│   onCustomCommand 👍/👎 ── JNI ───────────────► │  cooldowns,      │   │
│   onMediaButtonEvent (gestures) ── JNI ───────► │  seasons, queue  │   │
│ RustPlayer : SimpleBasePlayer                   ├──────────────────┤   │
│   handleSetPlayWhenReady/Seek/… ── JNI ───────► │ engine: Symphonia│   │
│   getState() ◄── snapshot ───────────────────── │  (+AMediaCodec   │   │
│   AudioFocus (AudioManager) ── focus events ──► │  fallback) → DSP │   │
│   invalidateState() ◄── Native.onState() ◄──────│  → AAudio        │   │
│ ArtProvider : ContentProvider ── JNI ─────────► │  POWER_SAVING    │   │
│ RescanJob : JobService ── JNI ────────────────► ├──────────────────┤   │
│ MainActivity : NativeActivity ──────────────────► Slint UI          │   │
│   (permissions)                                 │ android_main     │   │
│                                                 ├──────────────────┤   │
│                                                 │ net: Last.fm,    │   │
│                                                 │ Kodi WS, HA MQTT │   │
│                                                 └──────────────────┘   │
└────────────────────────────────────────────────────────────────────────┘
```

| Rust | Java shim (forced by Android) |
|---|---|
| Decode (Symphonia; AMediaCodec fallback via `ndk`), gapless, ReplayGain, EQ, crossfade, car profile | `MediaLibraryService` + `MediaLibrarySession` (Android Auto, notification, lock screen, Bluetooth/AVRCP, Assistant) |
| AAudio output (PowerSaving → deep buffer; offload experiment on API 36+) | `SimpleBasePlayer` facade |
| Queue, shuffle, the 👍/👎 cooldown model, seasons, smart mixes | **Audio focus** (`AudioManager`) |
| Library scan, tags (`lofty` 0.26.0), rusqlite DB, FTS search | Runtime permissions; SAF fd hand-off if needed |
| Browse tree contents (IDs, titles, art refs) | `MediaItem`/`Bundle` conversion; artwork `ContentProvider` |
| Last.fm, Kodi, Home Assistant clients and the offline queue | `JobService` for charging/network-gated work |
| Phone UI (Slint) | `NativeActivity` subclass hosting it |

### 8.2 How they talk
- **Java → Rust:** `static native` methods (`jni` 0.22). Keep arguments to primitives, `String` and `byte[]`/`ByteBuffer`. For browse results return a **compact binary or JSON blob** that Java turns into `MediaItem`s. That is one JNI crossing per request, not per field. Every call must return in **milliseconds** (Media3 calls on the main looper, and DR-1 allows 2 s), so slow work goes to Rust threads with a callback.
- **Rust → Java:** keep a global `JavaVM`. A Rust worker calls `Native.onStateChanged()`, which does `handler.post(player::invalidateState)`. Media3 then pulls `getState()` → `Native.snapshot()`. This is one pull model, so state can't diverge.
- **Initialization:** `App.onCreate` → `Native.init(context)` (sets `ndk_context`, opens the DB, starts the engine thread). The Activity's `android_main` and the Service both **attach to the already-running core**. This covers the "service starts before any Activity" scenario (§1.8).
- **Panics:** `catch_unwind` at every JNI entry. A Rust error becomes a `SessionError`/`PlaybackException` so Android Auto shows a message instead of the app dying.

### 8.3 Build
- Gradle (AGP 9) app module with Java sources, `androidx.media3:media3-session` (stable **1.11.1**, 2026-09-10; 1.12.0-rc01 2026-11-25), `minSdk 34`, `targetSdk 37`.
- The Rust `cdylib` is built with **cargo-ndk 4.1.2** (`-t arm64-v8a`) from a Gradle `Exec` task, or with **rust-android-gradle 0.11.0**, into `jniLibs/arm64-v8a`. NDK r30.
- Desktop/Windows later: the same core crate with `cpal` output and Slint's desktop backend, with no shim.

### 8.4 Risks of the Rust-first approach, with mitigations

| # | Risk | Mitigation |
|---|---|---|
| 1 | **Android Auto/Media3 behaviour is defined in Java.** Bugs hide in the seam (state mismatches, threading). | One pull-based state snapshot, a fake-backend unit test of `RustPlayer` in Java (JUnit, plain Java), and an early **build-order step 0**: FLAC plays, Android Auto browses, 👍/👎 work on the DHU. |
| 2 | **Android 17 audio hardening silences AAudio without an error** if the FGS lacks while-in-use capability. | Media3 starts the `mediaPlayback` FGS on user play. Never start playback from boot or background triggers. Test with `cmd audio set-enable-hardening throw`. |
| 3 | **Service-first startup** (Android Auto connects with no Activity), and `ndk-context`/android-activity assuming an Activity | Initialize in `Application`, keep the UI optional, set `ndk_context` ourselves, and test force-stop → connect DHU. |
| 4 | **JNI panics or UB crash the process** | `catch_unwind` everywhere, no `unwrap` across the boundary, `jni` 0.22 typed refs, and `cargo-fuzz` on tag/CUE parsers. |
| 5 | **The `ndk` crate is behind** (0.9.0 is from 2024-04; no API 36 offload or AMediaExtractor wrappers) | Pin a git rev if needed, and write small `extern "C"` blocks for missing symbols, gated by runtime API checks. Offload stays optional. |
| 6 | **Losing ExoPlayer's free features** (focus handling, offload, gapless heuristics, AVRCP quirks) | Focus in the shim (~40 lines), gapless in Rust (§3.3), offload as phase 2. Media3 still handles the session and AVRCP side. |
| 7 | **UI toolkit gaps** (no TalkBack in Slint; Android lifecycle edge cases in winit-based kits) | Keep the UI thin over the core API. If needed, switch to Tauri/Dioxus (a WebView) without touching the core. |
| 8 | **Custom-action placement in the car** (👍/👎 may land in overflow) | Test on the DHU at 800×480 and 1280×720 early. If they overflow, consider dropping "previous" from Android Auto (keep it on the steering wheel via `onMediaButtonEvent`) so the thumbs get the slots (unverified whether hardware prev still works then). |
| 9 | **Local network permission (API 37)** for Kodi/Home Assistant | Request `ACCESS_LOCAL_NETWORK` in `MainActivity`. Integrations degrade gracefully when it is denied. |
| 10 | **Two languages and two build systems** (Cargo + Gradle) | Keep the Java strictly forwarding. Gradle calls Cargo, and there is one `./gradlew assembleRelease`. Commit the generated JNI signatures and test them. |
| 11 | **Crate staleness** (Last.fm, Kodi, HA-discovery crates are stale) | Write small, owned clients. Each protocol is tiny (§6). |
| 12 | **File access** for non-audio files (CUE, M3U, tracker formats) | Prefer direct paths. Fall back to SAF (Java opens the fd, Rust reads it) or `MANAGE_EXTERNAL_STORAGE` for the sideloaded build. |

**Bottom line:** a Rust-first player is realistic. The only hard Java requirement is the **media session/service layer and audio focus**, plus small Android plumbing (Application, permissions, JobService, ContentProvider), about 800 lines of glue in plain Java. Everything that makes this player different (scoring, cooldowns, seasons, formats, DSP, integrations, UI) lives in Rust.
