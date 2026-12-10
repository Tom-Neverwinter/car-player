# Code audit of open issues (2026-12-10)

Each open issue checked against the source: BUILT, PARTIAL (what exists, what's missing) or NOT. A snapshot: line numbers drift. BUILT ones were closed; #19, #60, #95 (Clear), #179, #180 and #196 were fixed after this audit.


**Caveat:** crates/ui/src/lib.rs and PlaybackService.java were being edited by someone else while this audit ran (03:18-03:34). `ui:` line numbers were taken before that edit: add about +35 for lines 176-900 and about +19 for lines after 900. Function names in the notes are stable.

Paths: `ui` = crates/ui/src/lib.rs, `eng` = crates/core/src/engine.rs, `lib` = crates/core/src/library.rs, `dec` = crates/core/src/decode.rs, `codecs` = crates/core/src/codecs.rs, `core` = crates/core/src/lib.rs, `pl` = crates/core/src/playlist.rs, `jni` = crates/android/src/lib.rs, `PS` = android/java/app/carplayer/PlaybackService.java, `MA` = MainActivity.java, `MF` = android/AndroidManifest.xml.

| # | verdict | evidence / what's missing |
|---|---|---|
| 1 | BUILT | egui app with Library/Now Playing/Queue/Settings tabs: ui:350 Tab enum, ui:3064-3071 dispatch, bottom nav ui:1317; runs in NativeActivity jni:276 |
| 2 | PARTIAL | Six fixed library tabs, tap only (ui:369 LIB_PAGES, ui:1747-1776). No swipe between pages, no reorder/hide ("Manage Pages") |
| 3 | NOT | No drawer; only a top-right overflow menu (ui:1086) |
| 4 | PARTIAL | Bottom nav with icons + titles exists (ui:1317-1363); fixed 4 items, not configurable |
| 5 | NOT | App always opens on Now Playing (ui:605 `tab: Tab::Playing`); no setting |
| 6 | NOT | Nothing XMB-like |
| 7 | PARTIAL | Activity survives rotation without restart (MF:27 configChanges); no landscape layout, no rotation lock |
| 8 | NOT | Rows are single-tap only (ui:1964) |
| 9 | PARTIAL | A–Z rail + floating letter (ui:1824-2066, alpha_slot ui:3093); ASCII only (non-Latin -> '#'), not localized |
| 10 | PARTIAL | Search box (ui:1731) -> `search` node matching title/artist/album words (lib:981-997); results are tracks only, no album/artist results, no category filters |
| 11 | NOT | No swipe gestures on Now Playing |
| 12 | PARTIAL | Long-press/context menu on cover/title/artist/mini-player jumps to Album/Artist/Folder/Genre (ui:955-982); fixed, not customizable, none on library rows |
| 13 | NOT | No keep-screen-on flag anywhere |
| 14 | NOT | |
| 15 | PARTIAL | Gapless chaining only when rates match (eng:1042-1053); a rate change drains and reopens the stream (eng:812-818) -> gap. Only with crossfade on is the next track resampled (eng:1002) |
| 16 | PARTIAL | Crossfade length 0-12 s, UI ui:2440-2475, engine eng:961-1038 (equal-power). No style choice; manual skips use start() with no crossfade (eng:754-761, 792) and no separate short skip fade |
| 17 | PARTIAL | ~16 ms fade-in on resume/track start/seek, toggle "Smooth anti-click" (eng:730-734, 827-833, 1095-1099; ui:2521). No fade-out on pause/stop, no adjustable lengths |
| 18 | NOT | |
| 19 | BUILT (in progress) | Was PARTIAL (queue rebuilt as the "all" list). During this audit someone added CoreContext::save_session_loop (ui:176-203) writing session_queue.txt + track/pos, and startup restore now reads it (ui:~145-160, eng:696-727). Uncommitted/untested edit |
| 20 | NOT | Only one global last_track/last_pos |
| 21 | NOT | |
| 22 | NOT | |
| 23 | NOT | |
| 24 | BUILT | Repeat Off/All/One in engine (eng:24, 780-789), button ui:1660-1677, persisted (ui:96-103) |
| 25 | PARTIAL | Shuffle songs: Reshuffle queue (eng:635, ui:1604), shuffle a category/group (ui:1787-1796, ui:308). No album shuffle, no no-reshuffle mode |
| 26 | NOT | Focus handling is fixed (PS onFocus); no ignore-focus or ducking option |
| 27 | NOT | Output is always stereo float to the AAudio mixer (eng:1243-1273); no USB DAC / bit-perfect path |
| 28 | NOT | Linear resampler only for crossfade (eng:330); otherwise AAudio resamples |
| 29 | NOT | |
| 30 | NOT | |
| 31 | BUILT | BS.775 downmix dec:124-190, applied to every Symphonia decode dec:498; Opus 1-8 ch dec:380 |
| 32 | NOT | No EQ at all |
| 33 | NOT | |
| 34 | PARTIAL | Off/Auto/Track/Album, preamp, peak-based clipping prevention: eng:306-326, ui:2478-2516, persisted ui:76-86. Missing: separate preamp for untagged files |
| 35 | PARTIAL | Only RG-peak gain cap (eng:321-322) and hard clamp (eng:948-953). No real limiter |
| 36 | NOT | |
| 37 | NOT | |
| 38 | NOT | |
| 39 | NOT | |
| 40 | NOT | |
| 41 | NOT | |
| 42 | NOT | |
| 43 | BUILT | Preamp -12..+6 dB applied even with RG off (eng:306-309, 676-680), slider ui:2492-2504 |
| 44 | NOT | No EQ |
| 45 | NOT | |
| 46 | NOT | |
| 47 | NOT | |
| 48 | NOT | Downmix only to stereo |
| 49 | BUILT | `opus` in core:15; dispatch dec:326 -> open_opus (opus-pure), also CAF Opus dec:328 |
| 50 | NOT | No APE/WavPack decoder or extension |
| 51 | BUILT | DSF/DFF magic dispatch codecs:36-40, extensions core:15-16 |
| 52 | BUILT | TTA1 dispatch codecs:51-61, decoder codecs:947+ |
| 53 | NOT | |
| 54 | NOT | |
| 55 | NOT | Symphonia `aac` feature is AAC-LC only (crates/core/Cargo.toml:13); no SBR/PS |
| 56 | NOT | |
| 57 | NOT | |
| 58 | NOT | |
| 59 | BUILT | M3U/M3U8/PLS/XSPF parsed (pl:12-25), collected by scan (core:47-49, lib:347-366), shown in Playlists page (ui:782) and Android Auto (lib:861-884) |
| 60 | NOT | Opposite: `mp4` is in the scanned extensions (core:15), so videos with an audio track get indexed |
| 61 | NOT | |
| 62 | BUILT | SQLite library with incremental mtime/size diff (lib:196-245, 281-369), started in background at launch (ui:161-163) |
| 63 | PARTIAL | One music folder as a text field + Rescan (ui:2735, 2761-2765); no picker, no multiple folders |
| 64 | NOT | ("Hidden" list is dislike-driven, not a blacklist) |
| 65 | PARTIAL | Hidden dirs and `.nomedia` skipped (core:37-44); no ringtone/WhatsApp/notification-folder rule |
| 66 | NOT | |
| 67 | PARTIAL | Scan only at app start (ui:161-163) and after permission grant (MA onRequestPermissionsResult). No file watcher, charging or SD-mount trigger |
| 68 | BUILT | Rescan + Rebuild Tags buttons (ui:2739-2770), menu Rescan (ui:1094); force_rebuild lib:371 |
| 69 | BUILT | Every scan deletes rows for missing files (lib:335-341) |
| 70 | NOT | Tags stored as single strings |
| 71 | BUILT | WHO = album_artist else artist (lib:161) used for albums/artists grouping (lib:886-909) |
| 72 | NOT | Albums grouped by (album, album artist) (lib:887); no merge option |
| 73 | NOT | Unknowns shown as "Unknown artist/album" (lib:1122) |
| 74 | NOT | |
| 75 | NOT | Plain COLLATE NOCASE sort |
| 76 | NOT | |
| 77 | BUILT | artists -> artist (albums + All Tracks) -> album tracks (lib:886-909, 948-952), UI Artists page |
| 78 | BUILT | Artists list is grouped by album artist (lib:161, 886). No separate track-artist list |
| 79 | BUILT | lib:887, Albums page ui:369 |
| 80 | BUILT | lib:910, Genres page |
| 81 | NOT | Composer tag not read or stored (dec:62-84, lib:211) |
| 82 | NOT | Year stored (lib:213) but no Years view |
| 83 | PARTIAL | Flat folder list (lib:912-918, Folders page); no tree hierarchy |
| 84 | BUILT | `all` node lib:957, Tracks page |
| 85 | PARTIAL | Recently added tracks (lib:955, ui:753, AA root lib:851). No recently added albums; list also hides cooling-down tracks |
| 86 | PARTIAL | last_played written (lib:539) but no Recently played view |
| 87 | PARTIAL | "Most Played" = `quiet` node ordered by likes/completion score (lib:967-972, ui:760); not by play count, no all-time vs this month |
| 88 | NOT | |
| 89 | PARTIAL | Only Liked sorted by like count (lib:962-965); no rating scale to rank |
| 90 | BUILT | 👍 -> Liked list (lib:962, ui:747, AA root lib:849) |
| 91 | NOT | Fixed sort per node, no options |
| 92 | NOT | List only; row size Compact/Comfortable/Large (ui:403, 2331) is not grid |
| 93 | PARTIAL | disc/track used for album order (lib:939) but not shown in rows (ui:1932-1945) |
| 94 | NOT | |
| 95 | PARTIAL | Queue view: tap to jump, X to remove, Shuffle (ui:2116-2243). No reorder, no total duration, and "Clear" sends Stop (ui:2137) which keeps the queue (eng:1118) |
| 96 | PARTIAL | Row "+" = Play next (ui:1947-1969, 2074-2080; eng:621-634). "Add to end of queue" exists in engine (play_next:false) but has no UI |
| 97 | NOT | |
| 98 | PARTIAL | End-of-queue is only Stop or Repeat All via Repeat (eng:780-789); no "return to category" option |
| 99 | PARTIAL | Can browse/play playlist files only (lib:861-884, 1070); no create/rename/delete/reorder/add/remove |
| 100 | NOT | |
| 101 | PARTIAL | Import = playlist files in the music folder are scanned (lib:347-366). Export only "Liked.m3u8" (lib:413, ui:2748, 2772-2780). No Android system playlists |
| 102 | NOT | |
| 103 | NOT | |
| 104 | PARTIAL | Built-in rule lists (keepers, quiet, season, review: lib:962-979); no user-defined rules |
| 105 | BUILT | Like/Dislike custom actions in session (PS:273-274, PS:490-493) -> Native.rate (jni rate) -> lib.rate_at (lib:448-498) with cooldowns; shown in AA and the media notification |
| 106 | BUILT | Skip rest (lib:530-563, default 48 h) separate from dislike 30d -> 90d -> Review (lib:470-487); both editable (ui:2607-2623) |
| 107 | BUILT | Liked (keepers lib:962), Most Played/Quiet Favorites (quiet lib:967), Hidden/Review (lib:979); in Playlists page ui:744-781 and AA root (keepers/review) lib:849-858 |
| 108 | PARTIAL | Season filter on shuffle/recent/keepers/quiet/all (lib:941-946, 955-972) with Auto/All Year/Hide (ui:2594-2605). Not applied to album/artist/genre/folder/playlist/search queues |
| 109 | NOT | |
| 110 | NOT | (Last.fm CSV import is different, see #152) |
| 111 | NOT | |
| 112 | PARTIAL | plays/started/early_skips counted (lib:530-563); no statistics screen (only counts in Settings ui:2625-2632) |
| 113 | NOT | |
| 114 | BUILT | dec:632-666 (embedded, then cover/folder/front image), Now Playing ui:3128 + 3189, AA/lock screen PS:205-206 |
| 115 | NOT | Embedded-first is fixed (dec:632-655) |
| 116 | NOT | |
| 117 | NOT | |
| 118 | NOT | |
| 119 | NOT | |
| 120 | NOT | |
| 121 | NOT | No lyrics reading |
| 122 | NOT | |
| 123 | NOT | |
| 125 | NOT | |
| 126 | PARTIAL | Only framework MediaSession defaults (single press, double-tap HEADSETHOOK -> next); no onMediaButtonEvent override for triple/long press (PS Callback) |
| 127 | NOT | |
| 128 | NOT | (onGetRoot does not autoplay, PS:395) |
| 129 | NOT | |
| 130 | NOT | |
| 131 | PARTIAL | Shuffle already skips cooling-down, Hidden and out-of-season tracks (lib:941-956); no score>=0 filter, no driving-mode switch |
| 132 | NOT | |
| 133 | NOT | No setColorized (PS notification()) |
| 134 | PARTIAL | Notification kept when paused (PS:256-258); no option or timeout to remove it |
| 135 | NOT | |
| 136 | NOT | |
| 137 | NOT | |
| 138 | NOT | No shortcuts.xml (android/res/xml has only automotive_app_desc.xml); PLAY_ALL action in PS:381 is unused by any shortcut |
| 139 | BUILT | 8 built-in themes (crates/ui/src/theme.rs:20) picked in Settings (ui:2287-2319), persisted |
| 140 | PARTIAL | Dark and pure black (OLED) themes only; all themes dark (theme.rs:248 Visuals::dark()); no light theme, no follow day/night |
| 141 | PARTIAL | Accent from album art (ui:3162 extract_vibrant_color, toggle ui:2340, used ui:915). No free accent colour picker (only per theme) |
| 142 | NOT | |
| 143 | PARTIAL | Font family Proportional/Monospace (ui:2322-2329) and UI scale 85-160% (ui:2271-2284); no custom font file |
| 144 | NOT | Only boot splash fade (ui:2986); no page transitions |
| 145 | NOT | |
| 146 | NOT | |
| 147 | BUILT | 12-band level envelope computed in output callback (eng:1196-1237), 24 bars on Now Playing (ui:1406-1428), toggle ui:2344 |
| 148 | PARTIAL | Now Playing only (ui:1406); none in library |
| 149 | NOT | |
| 150 | NOT | |
| 151 | PARTIAL | Offline import of `seasonal_candidates.csv` sets holiday flags (lib:713-724); no live Last.fm tag lookup, no genre use |
| 152 | BUILT | import_lastfm_dir loved/top_tracks/seasonal CSVs (lib:652-731), button "Import Last.fm CSV" (ui:2751-2755, 2782-2787) when Music/lastfm_export exists (jni:44) |
| 153 | NOT | |
| 154 | NOT | |
| 155 | NOT | |
| 156 | NOT | |
| 157 | NOT | |
| 158 | NOT | |
| 159 | NOT | |
| 160 | NOT | |
| 161 | PARTIAL | "Open Folder" jumps to the track's folder in the library (ui:969-973); file path itself is never shown (only extension + rate, ui:1489-1500) |
| 162 | NOT | (out of scope by design) |
| 163 | NOT | |
| 164 | NOT | |
| 165 | NOT | No scrobbling at all |
| 166 | NOT | One engine by design; nothing to choose |
| 167 | NOT | |
| 168 | NOT | |
| 169 | PARTIAL | Encoders are a self-contained module `crates/core/src/encode.rs` used by the Convert screen (ui:20, 233-275), but not a separate crate (Cargo.toml members: core, ui, android) |
| 171 | BUILT | Service becomes foreground before asking focus (PS:313-327) on every Android-side start (onPlay, playFromMediaId, search); UI plays flag uiPlay so the service takes focus + foreground (jni:36-56, PS:233-246); stopped-at-launch state leaves foreground alone (PS:248). Not checked: an actual `set-enable-hardening throw` test run |
| 174 | PARTIAL | Native lib loaded from APK (MF:20 extractNativeLibs=false, Native.java System.loadLibrary). targetSdk still 36 (MF:9), no ACCESS_LOCAL_NETWORK |
| 175 | NOT | Process/distribution task, nothing in repo |
| 176 | BUILT | MEDIA_PLAY_FROM_SEARCH filter (MF:34-37, MA forwardVoiceSearch), onPrepareFromSearch/onPlayFromSearch (PS:442-450), focus/artist/album/title/genre extras (PS:330-342, crates/core/src/voice.rs), CONNECTING + ERROR states (PS:346, 352-370) |
| 177 | BUILT | setRatingType(RATING_THUMB_UP_DOWN) PS:79, ACTION_SET_RATING PS:270, onSetRating PS:453-455 |
| 178 | PARTIAL | No autoplay on connect (onGetRoot PS:395 does nothing else); browse runs off the main thread (PS:400-415). No evidence of DHU response-time testing |
| 179 | NOT | onGetRoot ignores hints and returns no EXTRA_RECENT (PS:395-396) |
| 180 | NOT | No MEDIA_BUTTON receiver in MF |
| 181 | NOT | |
| 182 | NOT | |
| 183 | NOT | No onTrimMemory / cache release |
| 184 | NOT | Crossfade is uniform; no same-album skip, no shape analysis |
| 185 | NOT | |
| 186 | NOT | |
| 187 | BUILT | RG Auto uses album gain when the queue came from an album node (eng:308-313, lib:1021 `album: node.starts_with("album")`, ui:300-304), Auto is default (eng:52) |
| 188 | BUILT | R128_TRACK/ALBUM_GAIN parsed with +5 dB to RG reference (dec:50-51, 75-76); REPLAYGAIN_* tags (dec:71-74, 98-101) |
| 189 | NOT | |
| 190 | NOT | |
| 191 | NOT | |
| 192 | NOT | |
| 193 | NOT | |
| 194 | NOT | |
| 195 | NOT | |
| 196 | NOT | Play next always inserts at index+1 (eng:623-626), so several taps play in reverse order |
| 197 | NOT | |
| 198 | NOT | No content-style or grouping extras (onGetRoot extras null, PS:396) |
| 199 | NOT | |
| 200 | NOT | |
| 201 | NOT | |
| 202 | NOT | |
| 203 | NOT | |
| 204 | NOT | |
| 205 | NOT | |
| 206 | NOT | |
| 207 | NOT | |
| 208 | NOT | Search is SQL LIKE per word (lib:981-997); voice scoring is exact word match (voice.rs:91-111) |
| 209 | NOT | |
| 210 | NOT | |
| 211 | NOT | |
| 212 | NOT | Verification task; nothing in code |
| 213 | NOT | |
| 214 | NOT | |
| 215 | NOT | |
| 216 | NOT | |
| 217 | NOT | |
| 218 | NOT | |
| 219 | NOT | |
