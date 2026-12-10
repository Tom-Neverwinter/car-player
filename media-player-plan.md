# Media Player Plan: Car-First, Format-Hungry, Season-Aware

A **standalone Android app**. It needs no server and no account; your music is local files. The only outside connections are optional: **Last.fm**, **Kodi** and **Home Assistant**.

## 1. What you want (from your history)

| Inspiration | What to keep |
|---|---|
| **BlackPlayer EX** | Clean, swipeable tabs, a strong library browser, tag editor, and no bloat |
| **Poweramp** | Plays almost any format, a serious EQ/DSP, gapless playback and ReplayGain, and folder browsing |
| **Winamp** | Skins, visualizers (Milkdrop), plugins, playlists as files |
| **Windows Media Player** | Library with ratings, auto/smart playlists |
| **PSP XMB player** | Big, simple navigation you can use without looking: one axis for category, one for items |

**Your pain points:**
1. **The car.** The Corolla's built-in screen is a poor music interface.
2. **Holiday music out of season.**
3. **Rating while driving.** You want thumbs up/down that builds playlists hands-free.
4. **A skip is not a dislike.** Sometimes you're just not in the mood.

---

## 2. Your car: 2024 Corolla LE or SE

Both trims have the same head unit for this purpose: **Toyota Audio Multimedia, an 8" touchscreen** with **wireless Android Auto and CarPlay as standard**. (The SE adds sport styling, not a different audio system.)

So the plan is simple:
- The app shows up as an **Android Auto media app**. You get Google's driving-safe UI, the steering-wheel buttons, voice control, and nothing from Toyota's music UI.
- Wireless Android Auto drains the battery and heats the phone. A wired USB connection is still supported if you prefer it.
- The steering-wheel **next/prev/vol** buttons pass through to the app.
- The Bluetooth gesture mode (§3B) is a fallback for rental cars or other cars.

---

## 3. Thumbs up / thumbs down in the car

### A. Android Auto buttons (primary)
MediaSession custom actions (`PlaybackState.CustomAction`) put **👍 and 👎 on the Now Playing screen**.

- 👍 = like: adds the track to **Car Keepers**, raises its score, and (optionally) **loves the track on Last.fm**
- 👎 = dislike: skips the track and starts a **dislike cooldown** (§4), which is not a ban
- A spoken confirmation ("liked" / "resting for a month") so you never have to look

### B. Steering-wheel gestures (fallback, any Bluetooth car)
| Gesture | Meaning |
|---|---|
| **Next** | Normal skip (a mood skip, see §4) |
| **Double-tap play/pause** | 👍 |
| **Next twice quickly** | 👎 |
| **Prev → Next** quickly | Undo the last rating |

---

## 4. Skip vs. dislike: the cooldown model

The goal: **don't punish a song because you weren't in the mood**, but notice a song you never want to hear.

### Signals
| Event | What it means | Effect |
|---|---|---|
| Played **≥ 50%** (or ≥ 4 min, the Last.fm scrobble rule) | You listened | **+1 play**, counts as a positive. Also scrobbles to Last.fm |
| Skipped **< 50%** | "Not now" (mood) | **Short cooldown**, no score penalty |
| Skipped in the **first ~10 s**, repeatedly | Possibly don't like it | Small score penalty, only after a pattern (e.g. 3 early skips in 30 days) |
| 👎 | "Not this, not for a while" | **Long cooldown** and a score penalty |
| 👍 | "Keep this" | Added to Car Keepers, score boost, mood skips forgiven |

### Cooldowns (resting, not banning)
- **Mood skip:** the track rests for **2 days**, then returns as normal. No memory of the skip after that.
- **👎 #1:** rests for **30 days**
- **👎 #2** (after it comes back): rests for **90 days**
- **👎 #3:** moves to a **"Review" list**. It is out of rotation until you decide (keep, delete, or "never in the car"). Nothing is ever deleted automatically.
- **Decay:** dislikes older than a year expire, because tastes change.
- **👍 cancels** any active cooldown.

### Liked-song score (for smart playlists)
```
completion_rate = plays_over_50% / times_started
score = likes*3 + completion_rate*2 - dislikes*2 - early_skip_patterns
```
- A song with a high completion rate but no 👍 is a **"quiet favorite"**, and goes into a "You probably like these" mix
- Mood skips are **excluded from completion_rate** (only early-skip patterns count), so a bad day doesn't sink a song

All numbers are adjustable in settings; these are the starting defaults.

---

## 5. Seasonal / holiday rules

A track only plays when its season allows it. The rule applies to **shuffle, auto-mix, "play all" and the Android Auto queue**. Most players only filter smart playlists, which is why holiday songs still leak through.

**How tracks get marked as holiday:**
1. Genre tag contains `Christmas`, `Holiday` or `Xmas`
2. The file is in a `/Holiday/` folder or a holiday playlist
3. **Last.fm track/artist tags** (optional) catch the ones tagged as plain "Pop"
4. A title keyword list ("Jingle", "Santa", "Noel", "Sleigh", "Mistletoe"…)
5. A manual override: when a holiday track plays out of season, 👎 offers "Mark as holiday instead?" so it isn't counted as a dislike

```yaml
seasons:
  christmas:  { match: [genre:christmas, genre:holiday, folder:Holiday], window: "11-25..12-31" }
  halloween:  { match: [genre:halloween],                               window: "10-01..10-31" }
  summer:     { match: [playlist:Summer],                               window: "06-01..08-31", mode: boost }
```
- `exclude` (the default) means the tracks never play outside the window. `boost` means they play more often inside it.
- Skips of a seasonal track inside its window still follow the normal cooldown rules in §4.

---

## 6. Format support

| Category | Formats | Tech |
|---|---|---|
| Common lossy | MP3, AAC/M4A, Ogg Vorbis, **Opus**, WMA | MediaCodec + FFmpeg |
| Lossless | **FLAC**, ALAC, WAV, AIFF, APE, WavPack, TTA | FFmpeg |
| Hi-res | 24/192 PCM, **DSD (DSF/DFF)** | FFmpeg; DSD→PCM |
| Tracker (Winamp era) | MOD, XM, S3M, IT | **libopenmpt** |
| Game music | NSF, SPC, GBS, VGM, PSF/PSF2 | **Game Music Emu**, highly_experimental |
| MIDI | MID with a SoundFont | FluidSynth |
| Playlists | M3U/M3U8, PLS, XSPF, CUE sheets | Simple parsers |

**Engine:** a Rust engine. Symphonia handles the common formats; FFmpeg, libopenmpt and Game Music Emu handle the rest through bindings. See §9 and `docs/specs/formats/README.md`.

**Audio features:** gapless playback, ReplayGain (track/album), crossfade, a 10-band EQ plus a parametric EQ (with AutoEQ presets), a limiter, and a **car profile** (EQ and compression for road noise, applied automatically when Android Auto connects).

---

## 7. Integrations (all optional, all off by default)

### Last.fm
- **Scrobbling** at ≥ 50% / 4 min, the same threshold the app uses to count a play (§4). It is queued offline and sent later, because the car has dead zones.
- 👍 sends **Love track**. You choose whether 👎 sends "unlove".
- **Tags** help detect holiday and genre tracks (§5)
- Optional: import your Last.fm loved tracks as initial 👍s

#### Using your Last.fm history to start the library
Last.fm has no "download my data" button, so `tools/lastfm_export.py` pulls the history through the API (it needs a free API key). Each export feeds part of the app:

| Export | Use in the app |
|---|---|
| `loved.csv` | Initial 👍 → starts **Car Keepers** |
| `top_tracks.csv` | Initial play counts → starts **Quiet Favorites** and scores |
| `scrobbles.csv` | Listening history, matched to local files by artist and title |
| `seasonal_candidates.csv` | Tracks played ≥80% in Nov/Dec → **automatically marked as holiday** |

It can't recover skips or partial plays, because Last.fm only records plays of 50% or more. The skip and cooldown data starts fresh in the app.

### Kodi
Kodi has a **JSON-RPC** API (HTTP/WebSocket) for controlling it from the app.
- **"Continue on Kodi":** hand off the current queue and position to the living-room Kodi when you get home
- Use the app as a remote for Kodi's music library
- Optional: two-way rating sync with Kodi's music library database

### Home Assistant
- The app appears as a **`media_player` entity** (via MQTT or the HA REST/WebSocket API). HA can see and control what's playing.
- Example automations:
  - Phone joins home Wi-Fi after Android Auto disconnects → HA offers to "continue in the house" on Kodi or a speaker
  - The holiday window can come from an HA calendar/`input_boolean` instead of fixed dates ("start Christmas music when *I* say")
  - Bedtime → fade out and pause
- Ratings can trigger HA events (e.g. a 👍 notification log)

---

## 8. Other features

### Driving
- Android Auto browse tree: **Car Keepers**, Quiet Favorites, Recently Added, In Season, Smart Mixes, Folders
- Auto-resume when Android Auto connects
- **Driving mode:** only tracks with a score ≥ 0 that are not cooling down and are in season

### Library (WMP / MusicBee style)
- Smart playlists: `score ≥ 3 AND not played in 30 days AND in season AND not cooling down`
- "Review" list (3× disliked) and "Most mood-skipped" report
- Built-in tag editor; album art from embedded/folder images
- Ratings can optionally be **written to the file tags** (portable) instead of only the app database. The default is the database only, so your files stay untouched.

### Nostalgia
- An XMB-style "big mode" layout (PSP)
- **projectM** (Milkdrop) visualizer
- Themes/skins

---

## 9. Tech decisions

### Language: **Rust** (decided 2026-12-07; Go rejected)
The app is Rust, plus a **thin plain-Java host** (no Kotlin). Android Auto, the foreground service, notifications and audio focus are Java-only APIs, so a few small classes forward them to Rust over JNI. Details: `docs/specs/platform/README.md`.

**Why not Go:** its Android tooling (`gomobile`) is barely maintained, has no UI story, and adds a second garbage collector next to Android's, which costs battery.

### Pieces to borrow from `F:\Project\trunking\dsd-fme-rs` (the owner's own Rust project)
**Not a baseline.** dsd-rst's Android port is early and needs work itself: its notification Stop action is untested, it has no wake lock and no `POST_NOTIFICATIONS` request, and it has only run on the emulator. Each piece below is a starting point to review and adapt, not something to copy as-is. This player starts as a fresh project.

| Piece | In dsd-fme-rs | How it helps here |
|---|---|---|
| Build with **no Gradle** | `android/build-apk.sh`: `javac` + `d8` + `aapt2` + `apksigner` | Model for our build script |
| Java host | `MainActivity` (NativeActivity) + `DecoderService` (foreground service, type `mediaPlayback`, own process) | `MainActivity` + `PlaybackService` |
| UI | **egui/eframe** with `android-native-activity`, no C++ | Leading candidate over Slint, since it already runs here. Evaluate it for a big-button driving layout. |
| Audio out | `cpal` 0.18.2 (AAudio, no Oboe C++) | **Measured: it does not.** cpal's AAudio stream lands on the 10 ms PRIMARY/FAST mixer and can't ask for power-saving mode. The player opens AAudio itself on Android (below); cpal stays for the desktop build. |
| Android gotchas it ran into | `ndk-context` set by hand in the service process; `onDestroy` ending the process; panic messages routed to the UI | Known problems to handle up front |
| UI ↔ service | Loopback socket with a random token (loopback is not a trust boundary on a phone) | One option; JNI calls in a single process may be simpler |
| File input | `src/media.rs`: Symphonia + **`opus-pure`** (pure-Rust Ogg Opus decoding, with pre-skip trimming) | Shows how to wire these decoders together |
| HTTPS | `ureq` + `rustls` with a pure-Rust crypto provider | Last.fm, Kodi, Home Assistant |
| Porting method | `PORTING.md`: port the C reference and match its output line for line with golden tests | How we build our own decoders (below) |

**Licence:** dsd-fme-rs is GPL-3.0-or-later because it ports GPL C code. Code **you wrote yourself** (the build script, Java host, Android glue) is yours to relicense. Anything derived from the GPL ports would make this app GPL. Following the patterns without copying the ported code keeps the licence choice open.

**One difference from dsd-rst:** that app has no Android Auto. Media3 needs Gradle, so to stay Gradle-free the host uses the **framework** APIs instead: `android.media.browse.MediaBrowserService` + `android.media.session.MediaSession`, with `PlaybackState.CustomAction` for 👍/👎. They're in `android.jar`, and Android Auto supports them (Media3 is built on them). This must be **proven in step 0 on the Desktop Head Unit**.

### Our own decoders
Owner decision: we build our own Rust decoders instead of binding C libraries. We use the dsd-fme-rs method: port the C reference, then prove parity.
- **Lossless formats are ideal for this.** The decoded PCM must be **bit-identical** to the C reference, and FLAC, WavPack and APE files store an MD5 of the audio, so every file checks itself.
- Lossy formats: compare against the reference within a small error tolerance, with golden tests on a fixed set of files.
- The C references are only used at test time and are never shipped.

| Formats | Plan | Order |
|---|---|---|
| MP3, AAC-LC, FLAC, Vorbis, ALAC, WAV, AIFF, CAF | **Symphonia** (already pure Rust; used in dsd-rst). We add AAC gapless (iTunSMPB). | Use now |
| Opus | **opus-pure** (already used in dsd-rst) | Use now |
| APE (Monkey's Audio) | Port from the SDK source; MD5 parity | 1 |
| WavPack | Port from libwavpack; MD5 parity. Our own port avoids the unofficial GPL crate. | 1 |
| DSD (DSF/DFF) | Container parser plus a DSD→PCM decimation filter (small; DSP work like the SDR projects) | 2 |
| TTA | Port (small codec) | 2 |
| Tracker MOD/XM/S3M/IT/MPTM | Evaluate `xmrsplayer`; port the libopenmpt core where it falls short | 3 |
| NSF/SPC/GBS/VGM… | Evaluate `game-music-emu` 0.5 (pure Rust) against the C original first | 3 |
| HE-AAC (SBR/PS) | Extend Symphonia's AAC, or fall back to the platform `AMediaCodec` decoder | 4 |
| WMA, PSF | Last. They're big (WMA) or need a PS1 emulator (PSF). | 5 |

Test files: a `test-fixtures/` folder of short legal samples per format with the reference decoder's output, as in dsd-fme-rs.

### Ratings: in the files **and** in the app (decided 2026-12-07)
- **The app database is the source of truth.** Every play, skip, 👍/👎 and cooldown goes there first, and works for every format.
- **File tags mirror the star rating** for portability: ID3 `POPM` with WMP/MusicBee byte values (1/64/128/196/255), `FMPS_RATING` (0.0–1.0) in Vorbis comments/FLAC/Opus, APEv2 for APE/WavPack, and the MP4 `rate` atom (0–100; non-standard).
- **Tag writes are queued** and done when the phone is idle or charging, never mid-drive. Each write goes to a temp copy, is checked, then renamed over the original, so a crash can't corrupt a song.
- On import, existing file ratings seed the database (BlackPlayer/Poweramp/MusicBee ratings carry over).
- Android: writing to music files on shared storage needs the **"All files access"** permission (`MANAGE_EXTERNAL_STORAGE`). That's fine for a sideloaded personal app; Play Store review would question it.

### Battery
Facts from the Pixel's own config (`docs/specs/pixel9proxl/README.md`):
- The hardware offload decodes **only MP3 and AAC**. Every other format is decoded on the CPU by any player, so Rust costs the same as Media3.
- Decoded audio should reach Android's **deep-buffer** output (AAudio power-saving mode), so the CPU sleeps between refills. Check with `dumpsys media.audio_flinger` during playback.
- The big wins are design choices: no stray wakelocks, scans only when charging or when files change, batched scrobbles.

### Stack
| Piece | Choice |
|---|---|
| Language | Rust (edition 2024, as in dsd-fme-rs), plus plain Java host classes |
| Build | `cargo-ndk` (`aarch64-linux-android` only) + a `build-apk.sh` like dsd-rst's. No Gradle. |
| UI | egui / eframe (`android-native-activity`) |
| Android Auto | Framework `MediaBrowserService` + `MediaSession` in Java → JNI (`jni` 0.22.4) → Rust |
| Audio out | Android: AAudio through the `ndk` crate in power-saving mode (verified on the deep-buffer output). Desktop: cpal 0.18 |
| Decoding | See the decoder table above |
| Tags | `lofty` (read/write), checked against the rating specs |
| Database | `rusqlite`, `bundled` |
| Loudness | `ebur128` |
| HTTP | `ureq` + `rustls` (pure-Rust crypto), as in dsd-fme-rs |
| Background jobs | Framework `JobScheduler` (a few lines of Java) |
| Car testing | **Android Auto Desktop Head Unit (DHU)** |
| Minimum Android | 14 (API 34); the phone runs 17 (API 37) |

**Android 17 gotchas** (from the platform research):
- Background audio is **silently muted** unless a media foreground service is running, and it must be started from a user action. dsd-rst's `DecoderService` pattern covers this. Test with `adb shell cmd audio set-enable-hardening throw`.
- A new `ACCESS_LOCAL_NETWORK` runtime permission is required for Kodi and Home Assistant on the LAN.
- Android Auto can start the service **before any screen exists**. The Rust core starts from the service, never from the UI. dsd-rst already sets up `ndk-context` in the service process.
- Android Auto may push 👍/👎 into the overflow menu, so check on the DHU at 800×480 and 1280×720.
- MP3/AAC hardware offload from Rust is possible (AAudio, API 36+) but is **phase 2**, because it bypasses our EQ, ReplayGain and crossfade.

### Reference apps to study
- **Your own installed APKs**, pulled 2026-12-07 into `reference_apks/` (Poweramp build-1035, BlackPlayer EX 20.66, VLC 3.7.2, Kodi 21.2). Look at the **features, settings menus and Android Auto behavior**. Use them as a feature list, not a code source; their code and art are copyrighted.
- **Poweramp's official API** (`maxmpz/powerampapi` on GitHub): its public, documented integration surface. It shows how Poweramp exposes its queue and EQ features.
- **Open-source players we're allowed to learn from and reuse** (check each license):
  - **Auxio:** Kotlin + Media3, very clean; useful for the browse-tree and queue design, though not our language
  - **Gramophone:** Kotlin + Media3, modern
  - **RSPlayer:** a Rust/Symphonia engine with an Android Java/Kotlin MediaSession shim, the closest to our architecture
  - **VLC for Android:** the widest format support; shows how to handle many decoders
  - **Kodi:** for the JSON-RPC side

### Build order
0. **(Built 2026-12-07; Android Auto part still to check, see below.)** Proof of concept: a fresh, minimal build and host, using dsd-rst-android's as a reference; the Rust engine plays a FLAC through cpal/AAudio from a foreground service; the framework `MediaBrowserService` makes it appear in the Android Auto DHU with working 👍/👎. This proves the risky part first.
1. Library scan, playback, Android Auto browse (test on the Corolla early)
2. 👍/👎 custom actions, the play/skip/cooldown model (§4), and Car Keepers
3. Season filter applied to every queue
4. Last.fm scrobbling and loves
5. EQ, car profile, extra formats
6. Kodi and Home Assistant
7. Skins, visualizer, XMB mode

#### Step 0 status (2026-12-07)
Code: `crates/core` (decode, engine, scan), `crates/android` (JNI), `android/` (Java host, manifest, `build-apk.sh`), `test-fixtures/`.
- **Build:** `sh android/build-apk.sh` makes `android/out/carplayer.apk` (about 800 KB, arm64, no Gradle). `cargo test -p player-core` runs the decoder tests; add `-- --include-ignored` for the engine tests, which play through the PC's sound card.
- **Tested on the Pixel:** shuffle-all over the real library (3,657 files); pause, play, next, previous and stop from the media session; tags shown; resuming from the background gets the foreground back; **stream on the `DEEP_BUFFER` output** (40 ms HAL buffer); audio released on stop.
- **Found and fixed:** Symphonia's accurate seek lands a packet early (we now drop frames up to the target); cpal can't reach deep-buffer (we use AAudio directly); dropping the foreground on the engine's first "stopped" report made Android 17 mute the playback.
- **Measured:** listing `Music` through Android's FUSE layer takes **15 s** for 3,657 files. Step 1's library database must cache the scan and rescan only on change, or read MediaStore.
- **Not yet checked:** Android Auto on the DHU, and 👍/👎 pressed from a real controller (the session advertises both). Neither could be done from adb, because the phone needs two settings changed by hand (below).
- **To try it in the DHU:** on the phone, open Android Auto settings, tap *Version* 10 times to unlock developer settings, then turn on **Unknown sources** and, from the ⋮ menu, **Start head unit server**. Then on the PC: `adb forward tcp:5277 tcp:5277` and run `D:\Android\android-sdk\extras\google\auto\desktop-head-unit.exe`.

Android Auto requires media apps to pass Google's driver-distraction review to show up in **Play Store** builds. For personal sideloading, enable **"Unknown sources"** in the Android Auto developer settings.

---

## 10. Open questions
1. Do the cooldown defaults (2 days / 30 / 90 / review) feel right?
2. Should holiday dates be fixed, or controlled from Home Assistant?
3. Roughly how big is the library? (This affects scan speed and the database design.)
4. Kodi: is it on a PC, a Shield, or a Pi? (This affects handoff and sync.)
5. Windows version later: yes or no? (With Rust it's cheap either way.)
6. Home Assistant route: plain MQTT entities + HA's built-in universal player (no add-ons), the HACS `mqtt_media_player`, or the Companion app (zero code, no 👍/👎)?
7. Licence: GPL-3.0, or something else? It's open as long as we don't copy dsd-fme-rs's GPL-derived code.
