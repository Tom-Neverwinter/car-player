# Google platform changes for a local music player (2024 – Dec 2026)

Researched 2026-12-09 from developer.android.com, the Android Developers Blog, source.android.com and Play help pages.
Context: Snowbeat (`app.carplayer`), Rust engine + thin Java host, framework `MediaBrowserService` + `MediaSession`, AAudio output, `minSdk 34 / targetSdk 36`, sideloaded (not on Play), Pixel 9 Pro XL on Android 17, 2024 Corolla via Android Auto.

**MUST** = something breaks, or Play/Android blocks it. **CAN** = an opportunity. **N/A** = doesn't apply to us, noted so nobody re-researches it.
Anything not confirmed from a primary source is marked **(unverified)**.

---

## 1. Release timeline (for context)

- **Android 15** (API 35) in 2024. **Android 16** (API 36) in Q2 2025, plus a Q4 2025 minor SDK release (16 QPR2). From 2025 on, only the Q2 release has app-breaking behavior changes. Source: https://developer.android.com/about/versions/16/features
- **Android 17** (API 37) reached platform stability with Beta 3 on 26 Mar 2026 (https://developer.android.com/blog/posts/the-third-beta-of-android-17). The stable release reached Pixels around **16 June 2026**. That date comes from press coverage only **(unverified)** from Google.
- **Android 17 QPR1 (37.1) and QPR2 (37.2)** are out. QPR3 is finishing beta. **Android 18 Beta 1** shipped on 4 Dec 2026, with platform stability targeted for February 2027 and release in Q2 2027. Source: https://developer.android.com/blog/posts/the-first-beta-of-android-18

## 2. Background audio, foreground service and audio focus

**Android 17 background audio hardening (all apps): MUST.** Android 17 now restricts background playback, audio focus requests and volume APIs. These need a visible activity or a non-`shortService` foreground service, **whatever the targetSdk**. If they're blocked, `AAudioStream_write` keeps succeeding but outputs **silence**, volume calls do nothing, and `requestAudioFocus` returns `AUDIOFOCUS_REQUEST_FAILED`. For apps that **target 37**, the FGS must also have *while-in-use* capability, which means it was started while the app was visible or from a notification tap, widget or **external media key**. Google's guidance: start the `mediaPlayback` FGS while in the foreground, keep it through transient losses (under 10 min, e.g. `AUDIOFOCUS_LOSS_TRANSIENT`), and stop it on a permanent end such as `AUDIOFOCUS_LOSS` or a pause from the system media controls. Restart it only when the user explicitly resumes. To test, run `adb shell cmd audio set-enable-hardening throw`, then look for `AudioHardening` in `adb shell dumpsys audio` or logcat. Source: https://developer.android.com/about/versions/17/changes/bg-audio
*Status:* we already hit this (the "Android 17 muted the playback" fix in `media-player-plan.md`). Raising targetSdk to 37 adds the WIU rule. Any auto-start (boot, timer, HA/Kodi command while backgrounded) will be silenced.

**Android 15 audio focus rule (target 35+): MUST.** The app must be the top app or run a foreground service to request audio focus. Otherwise it gets `AUDIOFOCUS_REQUEST_FAILED`. Source: https://developer.android.com/about/versions/15/behavior-changes-15 (section "Restrictions on requesting audio focus").
*Our code:* `PlaybackService.takeFocus()` asks for focus before `startForeground` in some paths (e.g. `playNodeAsync` called from Android Auto while backgrounded). Check that a failed focus request isn't treated as "don't play" when the request came from a media key or Android Auto.

**Android 15 `BOOT_COMPLETED` cannot start a `mediaPlayback` FGS (target 35+): MUST (if we ever auto-resume on boot).** Source: https://developer.android.com/about/versions/15/behavior-changes-15 and https://developer.android.com/develop/background-work/services/fgs/service-types

**FGS types and time limits: MUST (already done).** Since Android 14, a `mediaPlayback` FGS needs `foregroundServiceType="mediaPlayback"` plus `FOREGROUND_SERVICE_MEDIA_PLAYBACK`. **`mediaPlayback` has no run-time limit.** The 6 h / 24 h timeout applies only to `dataSync` and `mediaProcessing`, and `shortService` is limited to about 3 min. A future library-scan service must not use `dataSync`/`mediaProcessing` without handling `onTimeout`. Source: https://developer.android.com/develop/background-work/services/fgs/service-types

**Android 18 soft memory limits for FGS processes with no visible UI: CAN/watch.** They're rolling out in Android 18 betas and cover `mediaPlayback`. Crossing the limit doesn't kill the app. The kernel pages out or swaps memory, which can slow a service whose working set is too big. Google's advice for media apps is to release UI caches and bitmaps when backgrounded. Our egui/GL state shares the service's process. Android 17 also added **per-app hard memory limits** for all apps (`ApplicationExitInfo` `REASON_MEMORY_LIMITER` on 37.2+). Sources: https://developer.android.com/blog/posts/the-first-beta-of-android-18, https://developer.android.com/about/versions/17/behavior-changes-all

## 3. Media session, notification and system media controls

**Media controls are built from `PlaybackState` (Android 13+): MUST (mostly done).** The system draws up to 5 buttons. Slot 1 is play/pause. Slot 2 is Previous if `ACTION_SKIP_TO_PREVIOUS` is set, otherwise a custom action. Slot 3 is Next, or a custom action. Slots 4–5 are custom actions. The seek bar needs `ACTION_SEEK_TO` and `METADATA_KEY_DURATION`. The title comes from `METADATA_KEY_TITLE`/`DISPLAY_TITLE`. The `SESSION_EXTRAS_KEY_SLOT_RESERVATION_SKIP_TO_PREV/NEXT` extras keep slots empty. Notification `addAction` buttons are ignored on 13+ when a `PlaybackState` exists. So "choose the notification buttons (up to 6)" in features.md is really "choose up to 2 custom actions plus the order of the rest". Source: https://developer.android.com/media/implement/surfaces/mobile

**Playback resumption (media carousel after reboot): CAN.** After boot, SystemUI connects to the `MediaBrowserService` of the last 5 media apps with `EXTRA_RECENT` in the root hints. The service must: return a non-null root quickly; return one **playable** item for the recent root (the last-played track, with title, subtitle and icon); and implement `onPlay()`. Users can turn it off under Settings › Sound › Media. Our `onGetRoot` ignores `EXTRA_RECENT`. Source: https://developer.android.com/media/implement/surfaces/mobile
**Resumption from a Bluetooth/headset play key:** Media3 documents `onPlaybackResumption` being called "when a Bluetooth device or the system UI" asks to resume (https://developer.android.com/media/media3/session/background-playback). We don't use Media3. The framework equivalent is a media-button receiver on the session. How Android picks the last session's receiver after the process dies is **(unverified)**.

**Notification permission (Android 13+): MUST (done).** `POST_NOTIFICATIONS` is a runtime permission, but **media-session notifications are exempt**. A plain FGS notification is not exempt: if permission is denied it shows only in the Task Manager. Source: https://developer.android.com/develop/ui/views/notifications/notification-permission

**Live Updates / promoted notifications (Android 16, semantic colors in 17): N/A for playback.** Eligible styles are Standard, BigText, Call, Progress and Metric. **MediaStyle is not on the list**, and `setColorized(true)` is disqualifying. They also need `POST_PROMOTED_NOTIFICATIONS` and `setRequestPromotedOngoing`. Possible later use: a library-scan progress notification. Source: https://developer.android.com/develop/ui/views/notifications/live-update

**Colorized media notification (features.md §10): CAN, with a caveat.** On Android 13+ the media carousel colors itself from album art. Whether `setColorized` has any effect on a MediaStyle notification on Android 16/17 Pixels is **(unverified)**.

**Material 3 Expressive (Android 16 QPR1, Sept 2025 on Pixels): N/A as an API.** System UI restyled the media player and volume panel (narrower sliders, squiggly progress). Apps don't need to change anything. Sources are press only **(unverified)** (e.g. https://9to5google.com/2025/05/13/android-16-material-3-expressive-redesign/). Android Auto's next-generation UI also uses M3 Expressive (see §6).

**Lock screen: no new requirement found.** Lock-screen media controls are the same carousel. The only recent lock-screen surfaces are Live Updates, which don't apply to us.

**Output switcher: CAN.** Media controls include an output picker. Apps can open it with `MediaRouter2.showSystemOutputSwitcher(MediaSession.Token)` and customise it with `RouteListingPreference` (Android 14+). Google says to use AndroidX MediaRouter rather than the platform class, but that needs Gradle/AndroidX, which we avoid. We could call it through the framework API. Sources: https://developer.android.com/reference/android/media/MediaRouter2, https://developer.android.com/reference/android/media/RouteListingPreference

## 4. Media3 (what we are *not* using, and what that costs)

**Media3 is Google's recommended path, but the framework APIs remain supported: CAN.** The Android Auto media guide still accepts `MediaBrowserService` (framework or Compat) as well as Media3 `MediaLibraryService` (https://developer.android.com/training/cars/media). The bg-audio page says Media3's `MediaSessionService` makes apps "not likely to be impacted" by the Android 17 hardening. Without it, we manage the FGS lifecycle ourselves.
Media3 features we'd otherwise get for free: **media button preferences** (1.6+; in **1.9.0, Dec 2025**, buttons can map directly to standard player commands such as `COMMAND_SEEK_FORWARD`), automatic notification, `onPlaybackResumption`, and wake lock handling by default (1.9). Source: https://developer.android.com/blog/posts/media3-whats-new (Media3 1.9.0, 19 Dec 2025). Media3 1.8.0 added playback resumption after reboot to its demo app: https://android-developers.googleblog.com/2025/08/media3-180-whats-new.html. Our framework approach can reproduce each of these by hand. No Google source found says framework `MediaBrowserService` will lose Android Auto support.

## 5. UI platform rules (phone screen)

**Edge-to-edge is enforced (target 35, opt-out removed at target 36): MUST (done).** We report insets to egui from `MainActivity.setupInsetsAndBars()`. Sources: https://developer.android.com/about/versions/15/behavior-changes-15, https://developer.android.com/about/versions/16/behavior-changes-16

**Predictive back (target 36, on Android 16+): MUST, and it affects us now.** For apps targeting 36, "`onBackPressed` is not called and `KeyEvent.KEYCODE_BACK` is not dispatched anymore." Apps must either use `OnBackInvokedCallback` or set `android:enableOnBackInvokedCallback="false"`. Android 16 adds `SystemOnBackInvokedCallbacks.moveTaskToBackCallback(activity)`, which is exactly our current behavior. **`MainActivity.onBackPressed()` → `moveTaskToBack(true)` is dead code on the Pixel**, so Back now finishes the NativeActivity. The egui UI also gets no Back key for in-app navigation. Sources: https://developer.android.com/about/versions/16/behavior-changes-16, https://developer.android.com/about/versions/16/features

**Large screens ignore orientation/resizability limits (target 36; no opt-out at target 37): N/A on the phone, matters on a foldable or tablet.** Our `configChanges` covers rotation without restart. Sources: https://developer.android.com/about/versions/16/behavior-changes-16, https://developer.android.com/about/versions/17/behavior-changes-17

**Android 17 widget bitmap cap (target 37): CAN/watch** if we add a home-screen widget (features.md §10). `RemoteViews` bitmaps are capped at 6 × screen pixels in bytes. Source: https://developer.android.com/about/versions/17/behavior-changes-17

## 6. Android Auto and Android Automotive

**Framework MediaBrowserService is still the main path for Android Auto media apps: MUST (done).** The other option is **Car App Library templated media apps**: `SectionedItemTemplate` and `MediaPlaybackTemplate` (CAL 1.8, I/O May 2025), extended to Android Automotive in May 2026, plus an **adaptive mini-player** in CAL **1.9.0-alpha01**. Templated apps **still need a `MediaSession` plus `MediaBrowserService`/`MediaLibraryService`** for voice. Distribution is through an **early-access beta**. CAL is an AndroidX/Gradle library, so it conflicts with our Gradle-free host. Sources: https://developer.android.com/training/cars/media, https://android-developers.googleblog.com/2025/05/android-for-cars-google-io-2025.html, https://developer.android.com/blog/posts/whats-new-in-android-for-cars-unifying-platforms-and-unlocking-premium-experiences (19 May 2026)

**Car app quality guidelines: MUST only for a Play listing, but they are good design rules.** Changes in this period:
- **May 2026, VC-1:** "The app must support **Gemini** and Google Assistant voice commands" (it used to say Assistant only).
- **MA-1:** no autoplay on startup without a user action.
- **DR-1/2/3:** buttons respond within 2 s, launch within 10 s, content loads within 10 s.
- **VD-2:** white icon sets that the system tints.
- **IU-1:** only album art as a background image.
- **August 2026, EP-4:** AAOS screenshots on the Play listing.
- **MFT-1/3:** for templated apps only.
Source: https://developer.android.com/docs/quality-guidelines/car-app-quality (change notes at the bottom).

**Next-generation Android Auto UI (2026): CAN.** It brings Material 3 Expressive and **widgets in the car** ("mobile widgets will be available to users of Android Auto this year"). A Glance widget would need AndroidX. Video while parked needs Android 17 phones. Source: https://developer.android.com/blog/posts/whats-new-in-android-for-cars-unifying-platforms-and-unlocking-premium-experiences

**Android Automotive OS differences: N/A** (the Corolla uses Android Auto projection). AAOS runs the app on the car itself, needs deep links (DL-2) and screenshots (EP-4), and Play requires target API 35 for AAOS. Source: the quality page above and https://support.google.com/googleplay/android-developer/answer/11926878

## 7. Voice: Gemini replacing Google Assistant

**Gemini uses the same media-session voice path: MUST (partly done).** Google's media voice guide says: "Gemini is now available for cars with Android Automotive OS and Android Auto. The guidance on this page applies to Gemini too, if you've set it as your default assistant." In practice:
- Implement `onPlayFromSearch` and preferably `onPrepareFromSearch`.
- Handle an **empty query** by playing something immediately. This is "Play music on Car Player".
- Read the `EXTRA_MEDIA_FOCUS` / `EXTRA_MEDIA_ARTIST` / `ALBUM` / `TITLE` / `GENRE` / `PLAYLIST` extras.
- Set `STATE_CONNECTING` while searching rather than blocking.
- Keep supported actions set from initialization onward.
- Return a non-null root to the assistant in `onGetRoot`. Package names are `com.google.android.googlequicksearchbox` and, on AAOS, `com.google.android.carassistant`.
- Set `setRatingType`, or `RATING_NONE`.
- Declare an activity intent filter for `android.media.action.MEDIA_PLAY_FROM_SEARCH` ("some systems require" it).
Sources: https://developer.android.com/media/implement/assistant, https://developer.android.com/training/cars/media/voice-actions.
We have `ACTION_PLAY_FROM_SEARCH` and `onPlayFromSearch`. We lack `ACTION_PREPARE_FROM_SEARCH` and the `MEDIA_PLAY_FROM_SEARCH` intent filter. Whether Gemini on the **phone** (outside Android Auto) routes "play X on Snowbeat" through the same session API is **(unverified)**. No Google developer page says so.

**Gemini Intelligence / AppFunctions (announced 12 May 2026): CAN, early.** AppFunctions let apps expose actions to Gemini (private preview / early-access program). Gemini "task automation" works across apps with no code, initially for food and rideshare partners. There's no media-specific guidance yet. Source: https://developer.android.com/blog/posts/building-for-the-intelligence-system-on-android

## 8. Native code, SDK targets and distribution

**16 KB page size: MUST (done).** Play has required 16 KB support for new apps and updates targeting 15+ since 1 Nov 2025 (https://android-developers.googleblog.com/2025/05/prepare-play-apps-for-devices-with-16kb-page-size.html). The current page says that **from 1 Feb 2027**, updates without 16 KB support can't be released. Requirements: ELF `LOAD` alignment of `2**14` (NDK r28+ default, or `-Wl,-z,max-page-size=16384`), uncompressed `.so` files that are 16 KB **zip**-aligned (`zipalign -c -P 16 -v 4 app.apk`), and the **`GNU_RELRO` end aligned** too. That last check was added to the docs, and NDK ≤ r27 builds can SIGSEGV without it. Pixel 9 Pro XL has a "Boot with 16KB page size" developer option. Android 16+ runs 4 KB apps in a compat mode with a warning dialog. Source: https://developer.android.com/guide/practices/page-sizes
*Ours:* `build-apk.sh` already aligns ELF and zip. Add the RELRO check (`llvm-readelf -Wl lib*.so`) and one test boot in 16 KB mode.

**Android 17 "Safer native DCL" (target 37): MUST if we ever `System.load()` a file path.** The file must be read-only or the app gets `UnsatisfiedLinkError`. `System.loadLibrary` from the APK is unaffected **(my reading of the doc)**. Source: https://developer.android.com/about/versions/17/behavior-changes-17

**Play target API: N/A while sideloaded, MUST for Play.** From 31 Aug 2026, new apps and updates must target **API 36** (existing apps 35), with extensions available until 1 Nov 2026. AAOS and Wear require 35. By the yearly pattern the 2027 deadline would be API 37 by about Aug 2027 **(unverified, not yet published)**. Source: https://support.google.com/googleplay/android-developer/answer/11926878

**Android developer verification (sideloading): MUST to plan for.** Google is requiring all apps on certified devices to come from registered developers. Enforcement started **30 Sep 2026** in Brazil, Indonesia, Singapore and Thailand, and goes **global in 2027**. Options:
- **Limited distribution** for hobbyists and personal use: no ID check, up to 50 devices.
- An **"advanced flow"** that lets users sideload unregistered apps with extra safeguards.
- **ADB installs remain available** for developers, per the Mar 2026 blog. We install with `adb` today.

Sources: https://developer.android.com/developer-verification/guides, https://android-developers.googleblog.com/2026/03/android-developer-verification.html

**Storage permissions: MUST for Play only.** `READ_MEDIA_AUDIO` (Android 13+) is what we declare. Android 14's partial "selected media" access applies to photos and video, not audio **(my reading; no audio-specific source fetched)**. Play's All-files-access policy (`MANAGE_EXTERNAL_STORAGE`) lists **media file access as a disallowed use**, so writing tags (plan's ratings-to-file) would block a Play listing. It's fine for sideloading. Source: https://support.google.com/googleplay/android-developer/answer/10467955

**Local network permission: MUST (already in plan).** `ACCESS_LOCAL_NETWORK` is a runtime permission in the Nearby devices group. It's enforced for target 37, and it was opt-in on 16. It covers all sockets, including Rust's `ureq`/`rumqttc`, so Kodi, Home Assistant and MQTT on the LAN need it. Using the Output Switcher as an in-app picker is exempt. Sources: https://developer.android.com/about/versions/17/behavior-changes-17, https://developer.android.com/about/versions/16/behavior-changes-16

**Android 17 Certificate Transparency on by default and ECH (target 37): watch.** These affect Last.fm and HA HTTPS through **platform** TLS. Our Rust `rustls` stack doesn't use the platform verifier, so likely N/A **(my inference)**. Source: https://developer.android.com/about/versions/17/behavior-changes-17

## 9. Audio quality features

**Bit-perfect USB output (`AudioMixerAttributes`, Android 14): CAN.** Use `AudioManager.getSupportedMixerAttributes(usbDevice)`, then `setPreferredMixerAttributes(attr, usbDevice, AudioMixerAttributes(format, MIXER_BEHAVIOR_BIT_PERFECT))`. It works on **USB devices only** and is optional for vendors (AIDL audio HAL only). Bit-perfect means no mixing, volume or effects (other sounds are muted), and it allows DoP. The stream format must match the preferred attributes. This is a Java-side call, after which AAudio opens at the matching rate and format. Pixel support is **(unverified)**. Sources: https://developer.android.com/media/platform/improve-audio-playback, https://source.android.com/docs/core/audio/preferred-mixer-attr, https://developer.android.com/reference/android/media/AudioMixerAttributes

**Spatial audio and head tracking (`Spatializer`, Android 13): CAN, low value.** Only **multichannel** content is spatialized, not stereo, and only with `USAGE_MEDIA`/`USAGE_GAME`. Check `Spatializer.canBeSpatialized()` / `isHeadTrackerAvailable()`. For us this means 5.1 FLAC through a 5.1 channel mask (features.md "Surround downmix"). Source: https://developer.android.com/media/grow/spatial-audio

**Loudness (`LoudnessCodecController`, CTA-2075, Android 15): N/A.** It only applies loudness metadata to **MediaCodec AAC** decoding tied to an `AudioTrack` session. We decode in Rust and use EBU R128/ReplayGain. Source: https://developer.android.com/about/versions/15/features ("Loudness control")

**LE Audio / Auracast audio sharing (Android 16 platform UI): N/A for code.** This is a system feature (Settings › Connected devices › Audio sharing). No app-level broadcast API for media apps was found. Android 17 adds phone-mic voice broadcast. Sources: https://blog.google/products-and-platforms/platforms/android/le-audio-auracast-support/ and press **(no developer API found)**.

**Dedicated Assistant volume stream (Android 17): N/A, but good to know.** Gemini's spoken replies now have their own volume, separate from media. Source: https://developer.android.com/about/versions/17/features

**Android 17 QPR2 memory-safe software FLAC/MP3 decoders: N/A.** These are platform `MediaCodec` changes, and we decode in Rust. Source: Android 18 Beta 1 blog above.

## 10. Pixel-specific

Nothing found that a local player must handle. Pixel **Now Playing** is ambient song recognition, with no app API found. Pixel "Adaptive Sound" and similar sound settings are system-level. Both are **(unverified as having any app hook)**. Relevant Pixel facts we did confirm: the Pixel 9 Pro XL has the 16 KB boot toggle (Android 15 QPR2+), and Pixels get Gemini Intelligence features first (summer 2026).

---

## Action checklist for Snowbeat

Must-do (breaks today or on targetSdk 37):
- [ ] **Predictive back:** replace `MainActivity.onBackPressed()` with an `OnBackInvokedCallback` (or `SystemOnBackInvokedCallbacks.moveTaskToBackCallback(this)`), and forward Back to egui for in-app navigation. Or set `android:enableOnBackInvokedCallback="false"` as a stopgap.
- [ ] **Background audio:** make every start path either begin from a visible activity, notification, media key, Android Auto or voice command, or start the FGS first. Never start audio from boot or timers. Keep the FGS through transient focus loss. On permanent loss or a system-media-controls pause, stop the FGS. Run the full test pass with `adb shell cmd audio set-enable-hardening throw`.
- [ ] **Audio focus:** call `startForeground` before `requestAudioFocus` on every path, and log `AUDIOFOCUS_REQUEST_FAILED` distinctly.
- [ ] **16 KB:** add the `GNU_RELRO` end-alignment check to `build-apk.sh`. Boot the Pixel once in 16 KB mode and smoke-test.
- [ ] **Before targetSdk 37:** request `ACCESS_LOCAL_NETWORK` before Kodi, HA or MQTT. Keep `System.load` off writable paths.
- [ ] **Sideload plan for 2027:** keep installing over ADB, or register a free limited-distribution package name in the Android Developer Console before global enforcement.

Voice and Android Auto (Gemini is now named in VC-1):
- [ ] Add the `MEDIA_PLAY_FROM_SEARCH` intent filter to `MainActivity` (forwarding to the service), plus `ACTION_PREPARE_FROM_SEARCH`/`onPrepareFromSearch`.
- [ ] In `onPlayFromSearch`, use `EXTRA_MEDIA_FOCUS` plus the artist, album and title extras. Set `STATE_CONNECTING` while searching. On no match, set an error state with a message (features.md §9 voice search).
- [ ] Call `session.setRatingType(RATING_THUMB_UP_DOWN)` and handle `onSetRating`, so "thumbs up" by voice works alongside the custom actions.
- [ ] Test on the DHU with Gemini as the assistant: "Play music on Snowbeat", "Play <album> on Snowbeat", "What's playing?". Also check MA-1 (no autoplay when Android Auto connects) and DR-1/2/3 timings.

Opportunities:
- [ ] Playback resumption: handle `EXTRA_RECENT` in `onGetRoot`, returning the last-played track as one playable item, so the player shows in the media carousel after reboot.
- [ ] Media-button receiver on the session, for Bluetooth "play" after the process has died (needs on-device testing).
- [ ] `showSystemOutputSwitcher(token)` button in the phone UI.
- [ ] Bit-perfect USB DAC mode through `AudioMixerAttributes` (features.md "Hi-res output").
- [ ] Notification button choice: at most 2 custom actions fit in compact view. Plan "choose buttons" around slots 2–5, not 6 free buttons.
- [ ] Later: a home-screen or Android Auto widget (would need Glance/AndroidX, so out of scope while we stay Gradle-free).
- [ ] Watch: Android 18 soft memory limits (release egui/GL caches when backgrounded), and Android 18 behavior changes at platform stability (Feb 2027).
