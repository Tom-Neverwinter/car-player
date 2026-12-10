# Features modern players have that `docs/features.md` lacks

Survey date: 2026-12-09. Compared against `docs/features.md` (Poweramp build-1035, BlackPlayer EX 20.66, plus the plan's items). Only features **not already listed there** are below. Where features.md has a feature in a simpler form, the row says what is new.

**Effort** is my rough estimate for this codebase (Rust core, framework MediaSession, no Gradle): **S** = days, **M** = 1–3 weeks, **L** = more than that.
**Approval:** the allowed outside services are Last.fm, Kodi and Home Assistant. Rows marked **⚠ needs user approval** contact any other service.

### What was checked, and what wasn't
- **Poweramp after build-1035:** APKMirror lists build-1036 (2026-11-16) without notes visible in search, and the Poweramp forum and APKMirror pages refused automated reads (HTTP 403). The build-1020 notes were readable. Most of what they add is in features.md, apart from the rows below.
- **BlackPlayer EX after 20.66:** I found no EX changelog. The free BlackPlayer 3.12 (2025-10-30) notes list only an Android 15 build target and an ExoPlayer update ([APKMirror](https://www.apkmirror.com/?p=11290683)). Nothing new to add.
- **Not researched in depth:** Retro Music, Oto Music, Pulsar, Phonograph Plus and Tidal. Searches turned up nothing beyond what the apps below already cover.
- The Plex support pages refused automated reads, so the Plexamp rows rely on Plex forum threads and press coverage.

---

## 1. Transitions and playback

| Feature | Apps | Why it matters (car / walking) | Effort | Source |
|---|---|---|---|---|
| **Smart / "sweet" fades**: look at the end of one track and the start of the next instead of a fixed crossfade; **no fade between consecutive tracks of the same album** | Plexamp (Sweet Fades), Symfonium (Smart Fades) | A fixed crossfade cuts off long fade-outs and spoils albums that should be gapless. Needs the loudness/waveform scan we already plan. | M | [Plex forum: sweet fades query](https://forums.plex.tv/t/plexamp-sweet-fades-query/812480), [Plex forum: disable on albums](https://forums.plex.tv/t/plexamp-disable-sweet-fades-when-playing-albums/646852), [symfonium.app](https://symfonium.app/) |
| **Beat-matched / time-stretched transitions** (DJ-style mix) | Apple Music AutoMix (iOS 26), Namida ("crossfade with beat matching"), Spotify mixed-playlist transitions (2025-08) | Smooth, continuous drive or workout. Needs BPM/beat analysis (§2). | L | [MacRumors](https://www.macrumors.com/2025/06/12/ios-26-automix-apple-music/), [Namida README](https://github.com/namidaco/namida), [Spotify newsroom](https://newsroom.spotify.com/2025-08-19/mix-your-favorite-playlists-seamlessly-by-adding-your-own-transitions/) |
| **Skip silence** (trim leading/trailing/inner silence) | Namida; YouTube Music "Trim Silence" (podcasts) | Removes dead air from live albums and hidden tracks. Different from features.md's *adding* silence between tracks. | S | [Namida README](https://github.com/namidaco/namida), [9to5Google](https://9to5google.com/2025/09/22/youtube-music-new-features-2025-2nd/) |
| **Auto track/album ReplayGain**: album gain when the queue is a whole album in order, track gain otherwise | Auxio (per kew issue), MPD, Tauon | Removes a setting nobody wants to change while driving. features.md has a manual track/album choice. | S | [kew issue #273](https://codeberg.org/ravachol/kew/issues/273) |
| **ReplayGain 2.0 / R128 tags**: read `R128_TRACK_GAIN` (Opus), -18 LUFS reference, true-peak | Gramophone ("Full ReplayGain 2.0"), Auxio (R128 fix in 4.1.0) | Our Opus files carry R128 tags rather than RG tags. Our `ebur128` scan should write RG 2.0 values. | S | [Gramophone readme](https://raw.githubusercontent.com/FoedusProgramme/Gramophone/beta/readme.md), [Auxio CHANGELOG](https://raw.githubusercontent.com/OxygenCobalt/Auxio/dev/CHANGELOG.md), [loudgain](https://github.com/Moonbase59/loudgain) |
| **Crossfeed** (headphone stereo blending) | Neutron, Symfonium | Less fatiguing for hard-panned old stereo on earbuds when walking. A cheap DSP block. | S | [symfonium.app](https://symfonium.app/), [AlternativeTo: Neutron](https://alternativeto.net/software/neutron-music-player/about) |
| **Per-track volume / speed / pitch / EQ** remembered per song | Namida | Fixes the one track that is always too loud or quiet, without retagging. features.md has only per-folder/album presets. | M | [Namida README](https://github.com/namidaco/namida) |
| **Repeat a track N times** then move on | Namida | Small addition to repeat modes. | S | [Namida README](https://github.com/namidaco/namida) |
| **Vocal reduction / karaoke slider** | Apple Music Sing (on-device ML), Namida (vocal remover) | Fun rather than essential. Simple centre-cancel is S; ML stem separation is L. | S / L | [TechCrunch](https://techcrunch.com/2022/12/06/apple-music-is-getting-a-new-karaoke-like-feature-apple-sing/), [Namida README](https://github.com/namidaco/namida) |
| **Strict resume/pause/stop** and **resume when audio focus returns** as options | Poweramp build-1011 / 1020 | Tunes behaviour around navigation prompts and calls. Partly built already (focus resume). | S | [APKMirror PA build-1020](https://www.apkmirror.com/apk/max-mp/poweramp/poweramp-music-player-build-1020-uni-release/) |
| **Pause on zero volume / on notifications** "pausing scenarios" | Namida | Walking: turning the volume to zero pauses the track instead of losing your place. | S | [Namida README](https://github.com/namidaco/namida) |

## 2. Audio analysis and discovery (all on-device, no outside service)

| Feature | Apps | Why it matters | Effort | Source |
|---|---|---|---|---|
| **Sonic analysis**: per-track feature vectors (timbre, energy, tempo) computed on the device | Plexamp (server side, Plex Pass), OpenSubsonic "Sonic similarity" extension | The base for the next four rows. A local version runs while charging, like our tag writes. | L | [Plex forum: sonic feature](https://forums.plex.tv/t/music-sonic-feature/822588), [LMS SUBSONIC.md](https://raw.githubusercontent.com/epoupon/lms/master/SUBSONIC.md) |
| **Sonically similar radio / "more like this"** (track, album, artist radio) | Plexamp | A better "Instant mix" than BlackPlayer's tag-based one. Good one-tap car action. | M (after analysis) | [Plex forum: sonic feature](https://forums.plex.tv/t/music-sonic-feature/822588) |
| **Guest DJ**: inserts tracks into the queue using rules: similar sound (DJ Freeze), same era (Contempo), same artist (Groupie), more variety (Stretch) | Plexamp | Keeps a long drive varied without touching the phone. Fits our scoring and cooldown model. | M | [Plex forum: Guest DJ](https://forums.plex.tv/t/guest-dj/816330), [Plex forum: DJ Freeze](https://forums.plex.tv/t/plexamp-dj-freeze-doesnt-work/888066/3), [Sound & Vision](https://www.soundandvision.com/content/plexamp-s-sonic-sage-uses-chatgpt-improved-discovery) |
| **Sonic Adventure**: choose a start and an end track and get a playlist that moves smoothly between them | Plexamp | A "commute mix" from calm to upbeat. | M (after analysis) | [Sound & Vision](https://www.soundandvision.com/content/plexamp-s-sonic-sage-uses-chatgpt-improved-discovery) |
| **BPM, key, mood and energy tags** (auto-detected) and **smart reorder by BPM/key** | Spotify Smart Reorder (2026-02); Essentia models (danceability, moods such as happy, relaxed, aggressive, party) | Smart playlists such as "energy ≥ 0.7" for the gym or "relaxed" for night driving. Essentia is AGPL and its models are CC BY-NC-SA, so check licensing or train our own small model. | L | [Spotify newsroom](https://newsroom.spotify.com/2026-02-25/smart-reorder-playlist-mixing/), [Essentia models](https://essentia.upf.edu/models.html) |
| **Time-of-day mix ("daylist")**: mixes that change through the day based on what you play at that hour | Spotify daylist | Morning commute vs. evening drive. Built from our own play log; extends the seasonal rules to hours and weekdays. | M | [TechCrunch](https://techcrunch.com/2023/09/12/spotifys-latest-personalized-playlist-daylist-evolves-with-you-throughout-the-day/) |
| **"Lost Memories" / on this day**: tracks you played around this date in past years | Namida | Cheap once the Last.fm history import exists. Good as an Android Auto browse node. | S | [Namida README](https://github.com/namidaco/namida) |
| **Smart track generation from listening history** (tracks often played next to the current one) | Namida | Co-listening "instant mix" with no audio analysis, using our own play log plus imported scrobbles. | M | [Namida README](https://github.com/namidaco/namida) |
| **Auto-DJ with rules / endless queue**: keep adding tracks by rule when the queue runs out | MusicBee Auto-DJ, Spotify Autoplay | Never runs dry on a long drive. features.md has "end of queue" behaviour but not rule-based refill. | S | [AddictiveTips](https://www.addictivetips.com/windows-tips/musicbee-full-featured-free-music-manager/) |
| **Mood/intent voice request** ("play something upbeat") | Spotify DJ requests (Android Auto "Talk to DJ", 2025-09); YouTube Music Ask Music | Hands-free in the car. A local version can map keywords to mood/BPM tags. An LLM would be **⚠ needs user approval**. | M | [Spotify newsroom](https://newsroom.spotify.com/2025-05-13/dj-voice-requests/), [9to5Google](https://9to5google.com/2026/09/23/youtube-music-ask-gemini/) |

## 3. Queue

| Feature | Apps | Why it matters | Effort | Source |
|---|---|---|---|---|
| **Multiple saved queues**, each resuming from its own position (one per album, folder or playlist) | Musicolet, Namida (persistent queues) | Separate "car" and "walk" queues, or an audiobook queue next to music. | M | [APKMirror Musicolet 6.11](https://www.apkmirror.com/apk/krosbits/musicolet-music-player-free-no-ads/musicolet-music-player-free-no-ads-6-11-release/), [Namida README](https://github.com/namidaco/namida) |
| **"Insert after latest"**: several "play next" taps stay in the order you added them | Namida | Fixes the classic reversed "play next" order. | S | [Namida README](https://github.com/namidaco/namida) |
| **Play mode for search results** (play only this track, the results, the album, or the artist) | Namida | Decides what follows a voice or search pick. Relevant to Android Auto voice search. | S | [Namida README](https://github.com/namidaco/namida) |

## 4. Library, tags and metadata

| Feature | Apps | Why it matters | Effort | Source |
|---|---|---|---|---|
| **Synced lyrics download from LRCLIB** (free, open, no key) | Many open players use LRCLIB | Makes the planned lyrics view useful. features.md has a generic "search the web". **⚠ needs user approval** | S | [LRCLIB on AlternativeTo](https://alternativeto.net/software/lrclib/about), [LRCLIB repo docs](https://docsearch.algolia.com/mcp/docs/repo/tranxuanthang/lrclib) |
| **Word/syllable-synced lyrics**: TTML, enhanced LRC, ID3 `SYLT` | Gramophone 1.1.0, Namida, Apple Music | Karaoke-style display. Only parsers are needed. | S–M | [Gramophone readme](https://raw.githubusercontent.com/FoedusProgramme/Gramophone/beta/readme.md), [Namida README](https://github.com/namidaco/namida) |
| **Lyrics sync editor** (tap along to timestamp plain lyrics) | Namida | More than features.md's "edit and save lyrics". | M | [Namida README](https://github.com/namidaco/namida) |
| **Acoustic fingerprint identification + MusicBrainz tagging** (Chromaprint → AcoustID → MusicBrainz) | Picard, beets (desktop) | Fixes untagged and misnamed files. Needs a free AcoustID key, and the service rate-limits clients (pyacoustid keeps to 3 requests/s). **⚠ needs user approval** | L | [Chromaprint](https://github.com/acoustid/chromaprint), [pyacoustid](https://pypi.org/project/pyacoustid), [MusicBrainz rate limiting](https://musicbrainz.org/doc/MusicBrainz_API/Rate_Limiting) |
| **Duplicate track detection** | Namida | Large libraries pick up duplicates, and duplicates make shuffle repeat songs. | M | [Namida README](https://github.com/namidaco/namida) |
| **Inbox for newly added files**: new music waits there until you tag or approve it | MusicBee | Keeps untagged new files out of the car shuffle until they are tidied. | S | [MusicBee FAQ](https://getmusicbee.com/help) |
| **Typo-tolerant search, and search inside lyrics and filenames** | Namida | Typing while walking is error-prone. | S | [Namida README](https://github.com/namidaco/namida) |
| **Chapters** (MP4/ID3 `CHAP`, M3U chapters) as seek points | foobar2000 mobile, Namida | Long mixes and audiobooks. CUE is already listed; embedded chapters are not. | M | [foobar2000 Android changelog](https://foobar2000.org/changelog-android), [Namida README](https://github.com/namidaco/namida) |
| **Waveform seekbar** | Namida, Plexamp (from loudness analysis) | Shows quiet intros and long fade-outs. Reuses the loudness scan. | S–M | [Namida README](https://github.com/namidaco/namida), [Plex forum](https://forums.plex.tv/t/plexamp-sweet-fades-query/812480) |
| **"Your Year" summary and stats charts** | Namida, Spotify Wrapped | features.md has statistics; this adds the yearly recap view. | S | [Namida README](https://github.com/namidaco/namida) |

## 5. Car (Android Auto)

| Feature | Apps | Why it matters | Effort | Source |
|---|---|---|---|---|
| **Custom browse actions**: per-item buttons in Android Auto lists (e.g. "Play next", "Add to Car Keepers") | Android Auto API (`BROWSER_SERVICE_EXTRAS_KEY_CUSTOM_BROWSER_ACTION_ROOT_LIST`) | Act on a list item without starting it. Bundle extras on the browse root; check that our framework `MediaBrowserService` gets them on the DHU. | S | [Android developers guide](https://developer.android.com/training/cars/media/create-media-browser/custom-browse-actions) |
| **Configurable Android Auto tabs and home rows** | Symfonium 7.2 / 8.0 | Puts Car Keepers or In Season on the first screen. | S | [Symfonium 7.2.0](https://symfonium.app/news/version-7-2-0/), [Symfonium 8.0.0](https://symfonium.app/news/version-8-0-0/) |
| **Alphabetical splits** for long lists in Android Auto | Symfonium 13 | Android Auto caps list length, and scrolling 3,600 tracks while driving is not possible. | S | [Symfonium news](https://symfonium.app/news/version-1300) |
| **Voice search fallbacks**: retry with looser queries when Assistant sends an over-precise request; search playlists when no media type is given | Symfonium 7.2 / 11.4 | Makes features.md's "voice search" item actually work. | S | [Symfonium 11.4.0](https://symfonium.app/news/version-1140/) |
| **Spoken announcements** (track title on change, battery, menu items) | Rockbox voice menus and battery announcements | Eyes-free while driving or walking. Android TTS; extends our 👍/👎 spoken confirmations. | S | [Rockbox manual: voice](https://git.lenord.me/len0rd/rockbox/src/branch/v3.8/manual/configure_rockbox/voice.tex) |
| **Customizable player button row** and **marquee for long labels** | Poweramp build-1020 | Glanceable phone UI when mounted. | S | [APKMirror PA build-1020](https://www.apkmirror.com/apk/max-mp/poweramp/poweramp-music-player-build-1020-uni-release/) |
| **Headset and head-unit buttons not intercepted by Gemini** | Poweramp build-1020 fix | A real Android problem to test: the assistant can steal Bluetooth media buttons. | S (test) | [APKMirror PA build-1020](https://www.apkmirror.com/apk/max-mp/poweramp/poweramp-music-player-build-1020-uni-release/) |

## 6. Walking / wearables

| Feature | Apps | Why it matters | Effort | Source |
|---|---|---|---|---|
| **Wear OS companion**: controls, tile for recent media, optionally music copied to the watch | Symfonium (proxy via phone + tile), Poweramp (Wear controller), Namida | Control from the wrist on a walk. A watch APK is a second build target. | M (controls) / L (offline on watch) | [Symfonium support](https://support.symfonium.app/t/wear-os-application/4741), [Poweramp forum](https://forum.powerampapp.com/topic/27632-wearos-controller-app/) |
| **Sleep timer by track count** | Namida | Adds "stop after N tracks" to features.md's minutes and finish-current-track options. | S | [Namida README](https://github.com/namidaco/namida) |
| **Swipe and tap gestures on the cover** (tap edges to seek, swipe to skip) | Auxio 4.1, Symfonium 13 | One-handed use while walking. features.md has swipe to change track, not tap-to-seek. | S | [Auxio CHANGELOG](https://raw.githubusercontent.com/OxygenCobalt/Auxio/dev/CHANGELOG.md) |

## 7. Outside services and networking (all ⚠ need user approval)

| Feature | Apps | Why it matters | Effort | Source |
|---|---|---|---|---|
| **ListenBrainz scrobbling** (alongside Last.fm) | Namida, Pano Scrobbler, Simple Scrobbler | Open alternative to Last.fm. Small JSON API with a token. | S | [ListenBrainz API](https://listenbrainz.readthedocs.io/en/latest/users/json.html) |
| **OpenSubsonic / Navidrome / Jellyfin client** | Symfonium, Tempus, Namida | Your home library in the car without copying files. Conflicts with "standalone, local files". | L | [Navidrome apps](https://www.navidrome.org/apps/?api=opensubsonic), [Navidrome Subsonic API](https://www.navidrome.org/docs/developers/subsonic-api) |
| **DLNA/UPnP renderer and server, OpenHome** | foobar2000 mobile 2.25 (gapless UPnP 2.25.7), UAPP, Neutron | Play to house speakers. Overlaps the Kodi handoff we already plan. | L | [foobar2000 Android changelog](https://foobar2000.org/changelog-android) |
| **SMB/WebDAV network shares** | Symfonium, Namida | Read music from a NAS. | M | [symfonium.app](https://symfonium.app/) |
| **Listening party / LAN device sync** | Namida | Out of scope for a car player. Listed for completeness. | L | [Namida README](https://github.com/namidaco/namida) |

---

## Recommended to add

All are local and need no approval unless marked.

1. **Smart fades with album detection** (§1). Upgrades the planned crossfade and reuses the loudness scan.
2. **Auto track/album ReplayGain + R128/RG 2.0 tag reading** (§1). Small, and it fixes the Opus files.
3. **Skip silence** (§1).
4. **Android Auto custom browse actions, configurable rows, A–Z splits, voice-search fallbacks** (§5). Each is small and they all target the main use.
5. **Auto-DJ endless queue by rule** (§2). It fits the scoring and cooldown model directly.
6. **Time-of-day / weekday rules** (§2, "daylist"). Extends the seasonal engine.
7. **"On this day" and co-listening mixes** from our own play log and imported Last.fm history (§2).
8. **Multiple saved queues** and ordered "play next" (§3).
9. **Spoken track announcements** (§5). Eyes-free, using the TTS we already use for 👍/👎.
10. **Word-synced lyrics parsing** (§4). LRCLIB download **needs approval**.
11. **Waveform seekbar** (§4), once the loudness scan exists.
12. **Crossfeed** and **per-track volume offset** (§1), for walking with earbuds.
13. Later (L): **on-device sonic analysis** → similar radio, Guest DJ modes, Sonic Adventure, BPM/energy smart playlists. Highest payoff for a car player, but check model licensing first (Essentia models are non-commercial).
14. Ask the user: **ListenBrainz**, **AcoustID/MusicBrainz auto-tagging**, **LRCLIB**, **Wear OS companion**.
