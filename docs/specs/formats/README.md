# Audio format spec library (Rust Android player, Pixel 9 Pro XL / arm64)

Collected 2026-12-07. Local copies live in [`files/`](files/). Only free, legally downloadable documents were saved. Paid standards (ISO/IEC, MIDI after registration) are linked, not copied.

Legend:
- **Free?** Y = the normative text is free from the owner. P = paid (an ISO/IEC standard). R = free, but you must register first. C = no official spec exists, so the community description is the reference.
- **Android dec**: whether the Pixel can decode the format with the platform's built-in decoders (MediaCodec). Hardware offload exists only for MP3, AAC and PCM. Per [developer.android.com supported formats](https://developer.android.com/media/platform/supported-formats), the platform also decodes HE-AAC v1/v2, xHE-AAC (Android 9+), AMR and MIDI (Sonivox: SMF type 0/1, DLS, XMF). That page says built-in FLAC is "mono/stereo, up to 48 kHz" (this may be out of date, but don't rely on it for hi-res).
- **Unverified**: a fact I could not check against a primary source during this pass. Check it before you rely on it.
- Crate versions are from the crates.io API on 2026-12-07.

## Summary table

| Format | Spec (official) | Local file(s) | Free? | Android dec | Best Rust crate | Gapless mechanism |
|---|---|---|---|---|---|---|
| MP3 (MPEG-1/2/2.5 L3) | ISO/IEC 11172-3 / 13818-3 (paid) | `mpeg-audio-frame-header.html`, `lame-mp3-info-tag.html` | P (C for LAME/Xing/VBRI) | Yes (+offload) | `symphonia` (mp3, Excellent, gapless yes) | LAME tag delay/padding (+529 decoder delay), iTunSMPB in ID3 COMM |
| AAC-LC / HE-AAC in MP4/M4A | ISO/IEC 14496-3, 14496-12/-14 (paid); Apple QTFF (free) | none (paid); see Apple links | P / Y (QTFF) | Yes (LC/HE/HEv2/xHE, +offload) | `symphonia` aac (LC only, Great, **gapless No**); HE-AAC: `symphonia-adapter-fdk-aac` or FFmpeg | `iTunSMPB` (ilst ----), `edts/elst` + priming (2112 typical) |
| ALAC | Apple open source (Apache-2.0) | `alac-readme.txt`, `ALACMagicCookieDescription.txt` | Y | No | `symphonia` alac (Great, gapless yes) | elst/iTunSMPB in MP4; lossless frames |
| FLAC | RFC 9639 | `rfc9639-flac.txt` | Y | Yes (≤48 kHz stereo per docs) | `symphonia` flac (Excellent); `claxon` (stale since 2020) | Inherent (exact sample count in STREAMINFO) |
| Ogg | RFC 3533, RFC 5334 | `rfc3533-ogg.txt`, `rfc5334-ogg-media-types.txt`, `ogg-framing.html` | Y | Yes | `symphonia` ogg (Great, gapless yes); `ogg` | Granule position (end trim), codec-specific start trim |
| Vorbis | Xiph Vorbis I spec | `Vorbis_I_spec.pdf`, `vorbis-comment.html`, `xiph-wiki-vorbiscomment.html` | Y | Yes | `symphonia` vorbis (Excellent, gapless yes); `lewton` (stale since 2021) | Granulepos: first page start trim, last page end trim |
| Opus | RFC 6716, 7845, 8251 | `rfc6716-opus.txt`, `rfc7845-ogg-opus.txt`, `rfc8251-opus-update.txt`, `xiph-wiki-oggopus.html` | Y | Yes | **Not in Symphonia 0.6.1.** `symphonia-adapter-libopus` (C libopus) or `opus` 0.4 (libopus); pure Rust: `opus-decoder`, `symphonia-opus` (young) | Pre-skip + end granulepos; 80 ms pre-roll on seek |
| WAV / RIFF / RF64 / BWF | MS RIFF (no single official doc), RFC 2361, EBU Tech 3306 / 3285 | `mcgill-wave.html`, `rfc2361-wave-codec-registry.txt`, `ebu-tech3306-rf64.pdf`, `ebu-tech3285-bwf.pdf` | Y / C | Yes (8/16-bit PCM listed) | `symphonia` wav (Excellent) | N/A (PCM) |
| AIFF / AIFF-C | Apple AIFF 1.3 / AIFF-C (Apple no longer hosts) | `mcgill-aiff.html` | C (originally free) | No | `symphonia` aiff (Great, gapless yes) | N/A (PCM) |
| Monkey's Audio (APE) | No format spec; SDK source (13.51) | `multimediawiki-monkeys-audio.html` | C (SDK free) | No | `ape-decoder` 0.3.2 (pure Rust, young) or FFmpeg | Inherent (lossless) |
| WavPack | WavPack 5 file format PDF | `WavPack5FileFormat.pdf` | Y | No | `wavpack` 0.4 (C libwavpack bindings); pure Rust `wavicle` / `symphonia-codec-wavpack` (3rd-party, **GPL-3**) | Inherent |
| TTA | tausoft.org (site down) | none (FFmpeg `tta.c` used as reference) | C | No | `oxideav-tta` (young) or FFmpeg | Inherent |
| WMA / ASF | Microsoft ASF Spec rev 01.20.03 (.doc) | `ASF_Specification.doc`, `multimediawiki-asf.html` | Y (license terms apply) | No | FFmpeg (`ffmpeg-next`); `oxideav-wma` (young, partial) | None standard (encoder delay unsignalled) |
| DSF (Sony) | Sony DSF spec | `DSFFileFormatSpec_E.pdf` | Y | No | `dsd-reader` / `dsd-file` + `dsd-pcm` (young) or FFmpeg | N/A (convert DSD to PCM) |
| DSDIFF / DFF | Philips DSDIFF 1.5 | `DSDIFF_1.5_Spec.pdf` | Y | No | same as DSF; DST: `dsd-dst` (young) / FFmpeg | N/A |
| Matroska / WebM | RFC 9559, RFC 8794 (EBML) | `rfc9559-matroska.txt`, `rfc8794-ebml.txt` | Y | Yes (container) | `symphonia` mkv (Good, gapless No) | CodecDelay + DiscardPadding (Opus) |
| MOD/S3M/XM/IT/MPTM | libopenmpt (de facto) | `openmpt-wiki-module-formats.html` | C | No | libopenmpt (C++) via own bindgen; pure Rust `xmrsplayer` (MOD/XM/S3M/IT, no MPTM) | N/A (synth); loop/end detection |
| NSF/NSFe/NSF2 | nesdev wiki | `nesdev-nsf.html`, `nesdev-nsfe.html`, `nesdev-nsf2.html` | C | No | `game-music-emu` 0.5 (pure Rust port) | N/A; lengths from NSFe `time`/m3u |
| SPC | snesmusic.org | `spc_file_format.txt` | C | No | `game-music-emu` (spc) | N/A; length in ID666 |
| GBS | GBS spec 1.02 (Scott Worley) | `gbs-format-spec-1.02.html` | C | No | `game-music-emu` (gbs) | N/A |
| VGM/VGZ | vgmrips spec | `vgmspec171.txt` (v1.71 beta; the vgmrips wiki blocked bots) | C | No | `game-music-emu` (vgm) | Loop offset/samples in header |
| PSF/PSF2/minipsf | Neill Corlett PSF spec v1.4 | `psf_format.txt` | C | No | None in Rust; C emulators (e.g. highly_experimental) | `length=`/`fade=` tags |
| MIDI (SMF) + SF2 | MIDI Association (free w/ registration); SoundFont 2.04 | `sfspec24.pdf` (SF2 2.04) | R / Y | Yes (Sonivox, not usable from Rust decode path) | `midly` (parse) + `rustysynth` (SF2 synth, pure Rust) | N/A |
| ID3v1/v2.3/v2.4 | id3.org | `id3v2.3.0.html`, `id3v2.4.0-structure.html`, `id3v2.4.0-frames.html`, `id3v2.4.0-changes.html` | Y | n/a | `lofty` 0.26 / `id3` 1.17 | (iTunSMPB in COMM) |
| Vorbis comment + PICTURE | Xiph + RFC 9639 §8.8 | `vorbis-comment.html`, `xiph-wiki-vorbiscomment.html` | Y | n/a | `lofty`, `metaflac` | n/a |
| APEv2 | Hydrogenaudio wiki | none (HA blocks downloads); see links | C | n/a | `lofty`, `ape` 0.6 | n/a |
| MP4 ilst | Apple QTFF metadata docs | none (online docs only) | Y (online) | n/a | `lofty`, `mp4ameta` 0.13 | iTunSMPB |
| RIFF INFO / id3 chunk | RIFF (MS 1991) / community | `mcgill-wave.html` | C | n/a | `lofty` | n/a |
| Ratings / counts (POPM, PCNT, FMPS) | ID3v2.4 frames; FMPS 1.0 | `id3v2.4.0-frames.html`, `fmps-specification-1.0.txt` | Y | n/a | `lofty` (POPM with WMP/MusicBee/Picard mappings) | n/a |
| Lyrics (USLT/SYLT/LRC) | ID3v2.4; LRC (no formal spec) | `id3v2.4.0-frames.html` | Y / C | n/a | `lofty` (USLT/SYLT), `lrc` 0.2 | n/a |
| ReplayGain 1 / 2 | Hydrogenaudio wiki | none (HA blocks downloads) | C | n/a | `ebur128` 0.1.11 (pure Rust) to compute RG2 | n/a |
| EBU R128 / BS.1770 | EBU R 128, Tech 3341/3342; ITU-R BS.1770-5 | `ebu-r128.pdf`, `ebu-tech3341-loudness-metering.pdf`, `ebu-tech3342-lra.pdf`, `itu-r-bs1770-5.pdf` | Y | n/a | `ebur128` | n/a |
| M3U / M3U8 | No formal spec; RFC 8216 (HLS) for EXT tags | `rfc8216-hls-m3u8.txt` | C / Y | n/a | `m3u` 1.0 (2017) or ~50 lines hand-written | n/a |
| PLS | No formal spec | none | C | n/a | `pls` 0.2.3 | n/a |
| XSPF | xspf.org spec v1 | `xspf-spec.html` | Y | n/a | `xspf` 0.4.2 | n/a |
| CUE sheet | No formal spec (CDRWIN); community docs | `cue-sheet-libodraw.md` | C | n/a | `rcue` 0.1.3 (pure Rust), `cue` (libcue C) | INDEX 01 boundaries; needs sample-accurate seek |
| WPL | Microsoft WMP docs | none (online) | Y (online) | n/a | none: parse SMIL-XML with `quick-xml` | n/a |

---

## 1. Codecs and containers

### MP3 (MPEG-1/2/2.5 Layer III) + Xing/Info/LAME/VBRI
- **Spec**: ISO/IEC 11172-3 and 13818-3 are paid (https://www.iso.org/standard/22412.html, https://www.iso.org/standard/26797.html). Free descriptions: `files/mpeg-audio-frame-header.html` (mpgedit) and `files/lame-mp3-info-tag.html` (the LAME tag spec, gabriel.mp3-tech.org).
- **Framing**: 11-bit sync. Frame bytes = 144·bitrate/samplerate + padding (L3, MPEG-1). A frame holds 1152 samples (MPEG-1) or 576 (MPEG-2/2.5). The bit reservoir means a frame may depend on up to 511 bytes of earlier frames, so after a seek, decode and discard one or more frames.
- **Xing/Info header**: sits in the first frame, after the side info: offset 0x24 for MPEG-1 stereo, 0x15 for MPEG-1 mono and MPEG-2 stereo, 0x0D for MPEG-2 mono. "Xing" means VBR and "Info" means CBR (written by LAME). Optional fields: frame count, byte count, a 100-byte TOC (coarse percent-to-byte seek map), and a quality value.
- **LAME extension** follows the Xing fields. Encoder delay and padding are 12+12 bits at bytes $B1–$B3 (in an MPEG-1 stereo frame). It also holds a CRC and a ReplayGain field (old LAME RG, rarely trusted).
- **VBRI** (Fraunhofer): at 32 bytes after the 4-byte header. It carries a TOC with a configurable entry size and scale.
- **Seeking**: use exact frame counts and the TOC from Xing/VBRI. For CBR, compute the position. For an exact position, scan frames and build your own index; Symphonia does accurate seeking by scanning (unverified for Symphonia's exact strategy).
- **Gapless**: samples to drop = encoder delay + decoder delay (529 for mpg123/LAME-style decoders), plus padding at the end. Typical encoder delays (Hydrogenaudio): LAME 576, iTunes 528, FhG/WMP 672. iTunes MP3s store an `iTunSMPB` string in an ID3 COMM frame (FFmpeg parses it). Check: the decoded length minus delay minus padding should be a multiple of 588 for CD rips. Symphonia's mp3 decoder reports gapless = Yes.
- **Max**: 48 kHz (MPEG-1), 2 channels, 320 kbps (free-format can go higher).
- **Tags**: ID3v2 at the start (sometimes also appended), APEv2 and/or Lyrics3 before an ID3v1 tag at EOF-128.
- **Gotchas**: Junk before the first frame (wrap ID3 tags, garbage). Always validate a candidate sync by checking the next 2–3 headers. Xing frame counts are sometimes wrong after editing, so prefer LAME CRC-validated tags. MPEG-2.5 is still found in low-bitrate files. A "Xing" frame must not be output as audio (it decodes to silence).

### AAC + MP4/M4A (ISO BMFF / QuickTime)
- **Spec**: ISO/IEC 14496-3 (audio), 14496-12 (ISOBMFF) and 14496-14 (MP4) are paid (https://www.iso.org/standard/83102.html for -12). The ITTF free-standards site has closed, and I found no free copy of -12 from ISO. Free: the Apple QuickTime File Format docs (https://developer.apple.com/documentation/quicktime-file-format) and their "Appendix G: Audio priming – handling encoder delay in AAC" (https://developer.apple.com/documentation/quicktime-file-format/appendix_g_audio_priming_handling_encoder_delay_in_aac). The ISOBMFF reference software is at https://github.com/MPEGGroup/isobmff.
- **Container**: a tree of boxes (atoms), each with a 32-bit size (or 64-bit size when size==1). Audio lives in `moov/trak/mdia/minf/stbl`, with `stsd` (`mp4a` + `esds` holding the AudioSpecificConfig; `alac`), `stts`, `stsc`, `stsz`, `stco`/`co64`, `stss`. Fragmented MP4 (`moof`) also occurs.
- **Seeking**: use the sample tables (stts → sample number → stsc/stco → byte offset). Every AAC frame is a sync sample, but the decoder needs 1 frame of pre-roll (MDCT overlap).
- **Gapless**: Apple writes the `iTunSMPB` free-form atom (`----:com.apple.iTunes:iTunSMPB`), e.g. ` 00000000 00000840 000001CA 00000000003F31F6 ...`. The fields are hex: version, encoder delay (0x840 = 2112), padding, and valid sample count. The standard way is an `edts/elst` edit list (media_time = priming) plus a `sgpd/sbgp` 'roll' group. **Symphonia's ISO/MP4 demuxer and AAC decoder both report gapless = No**, so you must apply the iTunSMPB/elst trim yourself.
- **Max**: AAC-LC up to 96 kHz, 48 channels in theory. Android's decoder supports ≤8 channels at 8–48 kHz.
- **HE-AAC**: SBR/PS doubles the output rate, and implicit signalling means the reported rate can be half the real one. Symphonia 0.6.1 does **not** decode HE-AAC (listed as "-"). Use `symphonia-adapter-fdk-aac` 0.2.0 (libfdk-aac; the license has Fraunhofer patent terms) or FFmpeg. `rusty_aac` 2.3.0 claims pure-Rust LC/HE/HEv2 (unverified, young).
- **Tags**: `moov/udta/meta/ilst` (see §3).
- **Gotchas**: `moov` can come after `mdat` (seek to the end first). Raw ADTS `.aac` files have no seek table or length, so estimate them. Writing tags that grow `moov` before `mdat` requires rewriting the `stco`/`co64` offsets; use `free` padding.

### ALAC
- **Spec**: Apple's open-source release, https://github.com/macosforge/alac (Apache-2.0). Local copies: `alac-readme.txt` and `ALACMagicCookieDescription.txt` (the config/"magic cookie" layout).
- **Facts** (from the ReadMe): 16/20/24/32-bit, 1–384,000 Hz, 1–8 channels with a defined channel order, default 4096 frames per packet (max 16384).
- **Container**: MP4 (`alac` sample entry containing the cookie) or CAF.
- **Gapless**: lossless, so trim only per the container's elst/iTunSMPB. Symphonia `alac` is Great with gapless = Yes, but its ISO/MP4 demuxer has gapless = No.

### FLAC (RFC 9639)
- **Spec**: `files/rfc9639-flac.txt` (Dec 2024). It also defines the FLAC-in-Ogg and FLAC-in-Matroska mappings. Conformance files: https://github.com/ietf-wg-cellar/flac-test-files.
- **Facts**: STREAMINFO holds a 20-bit sample rate (max 1,048,575 Hz in theory; the frame header caps "common" rates), 1–8 channels, 4–32 bits per sample, and a 36-bit total sample count (0 = unknown).
- **Seeking**: SEEKTABLE (optional, often sparse). Otherwise, bisect on frame sync codes and confirm with the CRC-8 header check. Frame headers carry a frame or sample number.
- **Gapless**: inherent.
- **Tags**: VORBIS_COMMENT block (type 4) and PICTURE block (type 6). CUESHEET block (type 5) holds embedded CD layout. Some files also carry ID3v2 at the start, which is out of spec, so skip it.
- **Rust**: `symphonia` flac (Excellent). `claxon` 0.4.3 has not been updated since 2020.
- **Gotchas**: 32-bit FLAC (libFLAC 1.4+) breaks older decoders. Variable-blocksize streams exist. MD5 is optional (all zeros). On Android, the built-in decoder's documented limits are low, so use your own Rust decoder.

### Ogg (RFC 3533) / Vorbis / Opus
- **Ogg**: pages ("OggS", 27-byte header + segment table), a CRC32, and a 64-bit granule position (the codec-defined end time of the last packet completed on the page). Seeking means bisecting over pages using granulepos, with no index. Chained streams (multiple logical streams back to back) need re-init and new tags mid-file. Multiplexed streams are rare in audio files.
- **Vorbis**: `files/Vorbis_I_spec.pdf`. Three header packets (id, comment, setup). Up to 255 channels; rates up to ~192 kHz are seen in practice. Gapless: the end trim is the last page's granulepos minus the decoded total. A start trim applies if the first audio page's granulepos is smaller than the decoded count (spec section A.2). `symphonia` vorbis is Excellent with gapless; `lewton` has not been updated since 2021.
- **Opus**: `rfc6716-opus.txt` (codec), `rfc7845-ogg-opus.txt` (Ogg mapping), `rfc8251-opus-update.txt` (decoder fixes; a conformant decoder must include them).
  - Output is always at 48 kHz; the "input sample rate" field is informational only.
  - The ID header has **pre-skip** (16-bit LE, samples to discard at 48 kHz; libopus/opusenc typically write 312, which is unverified per encoder) and **Output Gain** (Q7.8 dB, which the decoder **must** apply).
  - PCM position = granulepos − pre-skip. After a seek, decode and discard at least 3840 samples (80 ms) of pre-roll.
  - Tags: OpusTags (Vorbis comment format) with `R128_TRACK_GAIN` / `R128_ALBUM_GAIN` (see §4).
  - Mapping family 0 is mono/stereo, family 1 is up to 8 channels in Vorbis order, families 2/3 are ambisonics, and 255 is unordered.
  - **Rust**: Symphonia 0.6.1 has **no Opus decoder** (the `opus` feature is listed "-", in work). Options:
    - `symphonia-adapter-libopus` 0.3.0: libopus in C, registers into Symphonia.
    - `opus` 0.4.0: libopus bindings.
    - `audiopus` 0.2.0: not updated since 2021.
    - Pure Rust: `opus-decoder` 0.1.1 (claims RFC 8251 conformance, no unsafe) and `symphonia-opus` 0.1.3 (MPL-2.0, claims RFC 6716/7845/8251). Both appeared in 2026 and are unvetted, so run the RFC 6716/8251 test vectors yourself.

### WAV / RIFF / RF64 / BWF
- **Docs**: `mcgill-wave.html` (the best free summary, incl. WAVE_FORMAT_EXTENSIBLE), `rfc2361-wave-codec-registry.txt` (format tags), `ebu-tech3306-rf64.pdf` (RF64: `RF64` + `ds64` chunk with 64-bit sizes; RIFF/data sizes set to 0xFFFFFFFF), and `ebu-tech3285-bwf.pdf` (the `bext` chunk).
- **Facts**: format tag 1 = PCM, 3 = IEEE float, 0xFFFE = EXTENSIBLE (SubFormat GUID + dwChannelMask). Bit depths are 8 (unsigned) to 32 bits, int or float, plus 64-bit float. Classic RIFF tops out at 4 GiB.
- **Tags**: `LIST`/`INFO` (see §3), plus an `id3 ` or `ID3 ` chunk.
- **Gotchas**: chunks are padded to even length. Streamed or recording files can have a `data` size of 0 or 0xFFFFFFFF, so read to EOF. Do not trust `fmt` block-align or byte-rate. Some encoders put compressed audio in WAV (MP3 tag 0x55, ADPCM; Symphonia `adpcm` handles MS/IMA ADPCM).

### AIFF / AIFF-C
- **Docs**: `mcgill-aiff.html`. Apple's AIFF 1.3 and AIFF-C drafts are no longer on apple.com; McGill links to copies.
- **Facts**: IFF `FORM` big-endian. `COMM` stores the sample rate as an **80-bit IEEE extended** float. `SSND` has offset/blockSize fields. AIFF-C compression types: `NONE`, `sowt` (little-endian PCM), `fl32`/`fl64`, `ulaw`/`alaw`, `ima4`. Tags: `ID3 ` chunk, `NAME`/`AUTH`/`ANNO`/`(c) ` text chunks.
- **Rust**: `symphonia` aiff (Great). It is not in Symphonia's default features, so enable `aiff`.

### Monkey's Audio (APE)
- **Spec**: none. The format is defined by the SDK source (13.51: https://monkeysaudio.com/files/MAC_1351_SDK.zip; the license is on monkeysaudio.com, and I did not verify its terms). Community description: `multimediawiki-monkeys-audio.html`. Theory: https://www.monkeysaudio.com/theory.html.
- **Facts**: header magic `MAC `, version ×1000 (e.g. 3990), compression level 1000–5000 (fast … insane). A seek table of frame offsets sits in the header. 8/16/24/32-bit and multichannel support depend on version (unverified exact limits). Tags: APEv2 at the end (plus ID3v1).
- **Gotchas**: old versions (<3.98) use different bitstreams. Extra High/Insane decoding is CPU-heavy, which costs battery on mobile. Seeking lands on frame boundaries, then you decode forward.
- **Rust**: `ape-decoder` 0.3.2 (pure Rust, MIT/Apache, created 2026-03, young; test it against FFmpeg output). Otherwise FFmpeg's `ape` decoder.

### WavPack
- **Spec**: `files/WavPack5FileFormat.pdf` (official).
- **Facts**: a stream of self-contained blocks, each with a 32-byte header starting `wvpk`, plus metadata sub-blocks. Hybrid mode writes a lossy `.wv` plus a `.wvc` correction file (block-for-block match). Supports int up to 32-bit, float (flag bit 7), multichannel, and DSD audio (v5, flag bit 31).
- **Seeking**: scan block headers. Each block carries its starting sample index (40-bit in v5).
- **Tags**: APEv2 (+ ID3v1).
- **Rust**:
  - `wavpack` 0.4.0 (bindings to C libwavpack, BSD).
  - Pure Rust `wavicle` 0.2.0 (MPL-2.0, claims v5 lossless decode/encode).
  - `symphonia-codec-wavpack` 0.1.1. Despite the name, it comes from a third-party repo (pierreaubert/symphonia-add-ons) and is **GPL-3.0**, which is unsuitable unless your app is GPL.
  - Official Symphonia lists WavPack as "-" (in work) and it is not in 0.6.1.

### TTA (True Audio)
- **Spec**: tausoft.org/true-audio.com was unreachable on 2026-12-07. Reference: FFmpeg `libavformat/tta.c` and `libavcodec/tta.c`.
- **Facts** (verified against FFmpeg source): header `TTA1`, then format(2), channels(2), bits(2), sample rate(4), sample count(4), CRC32. Frame length = sample rate·256/245 samples (~1.045 s). After the header comes a seek table with one 32-bit size per frame, plus a CRC. Tags: ID3v2/ID3v1/APEv2.
- **Rust**: `oxideav-tta` (young) or FFmpeg.

### WMA / ASF
- **Spec**: `files/ASF_Specification.doc` (Microsoft ASF rev 01.20.03, Dec 2004, from download.microsoft.com). The document carries Microsoft license terms, so read them before relying on it. Overview: https://learn.microsoft.com/en-us/windows/win32/wmformat/overview-of-the-asf-format. WMA codecs (v1/v2/Pro/Lossless/Voice) have **no public spec**; FFmpeg's reverse-engineered decoders are the reference.
- **Facts**: objects identified by 128-bit GUIDs (Header, Data, Simple Index). Fixed-size data packets. Seek with the Simple Index Object or by packet math.
- **Tags**: Content Description (title/author/…) and Extended Content Description (`WM/AlbumTitle`, `WM/TrackNumber`, `WM/Picture`, `WM/SharedUserRating`…).
- **Gapless**: no standard signalling.
- **Rust**: FFmpeg via `ffmpeg-next` 9.1. Pure Rust `oxideav-wma` claims v1/v2 only (young).

### DSF (Sony) and DSDIFF/DFF (Philips)
- **DSF**: `files/DSFFileFormatSpec_E.pdf`.
  - Chunks: `DSD ` (28 bytes, incl. a pointer to the metadata chunk), `fmt ` (rate 2.8224 MHz×n, channel type, bits per sample 1 or 8), `data`.
  - Data is **interleaved in 4096-byte blocks per channel**, and 1-bit data is **LSB-first**. The last block is zero-padded, so trim using the sample count.
  - Tags: **ID3v2 at the end of the file**, located through the pointer.
- **DSDIFF**: `files/DSDIFF_1.5_Spec.pdf`.
  - Big-endian `FRM8` IFF with 64-bit chunk sizes. Holds `PROP` (FS, CHNL, CMPR `DSD ` or `DST `) and `DSD ` or `DST ` sound data. Data is byte-interleaved and MSB-first.
  - Tags: the `DIIN` chunk (edit master info), plus an unofficial `ID3 ` chunk.
  - DST is lossless-compressed and much harder to decode.
- **Playback on Pixel**: there is no native DSD path, so **convert DSD to PCM** in software: FIR low-pass/decimate DSD64 to 88.2 or 176.4 kHz. DoP needs an external DAC and is not generally exposed on Android (unverified for USB DACs).
- **Rust**: `dsd-reader` 0.4.0, `dsd-file` 0.1.0 (DSF/DFF incl. DST), `dsd-pcm` 0.1.0 (conversion), `dsd-dst` 0.1.0. All are 2026 and young. FFmpeg also decodes DSD and DST.

### Matroska / WebM (audio)
- **Spec**: `rfc9559-matroska.txt` and `rfc8794-ebml.txt`. Codec mappings: https://www.matroska.org/technical/codec_specs.html. FLAC-in-MKV is in RFC 9639.
- **Facts**: EBML elements with variable-length IDs and sizes. Audio CodecIDs: `A_OPUS`, `A_VORBIS`, `A_FLAC`, `A_AAC`, `A_MPEG/L3`, `A_PCM/INT/LIT`, `A_ALAC`, `A_AC3`, `A_EAC3`. Seek with the `Cues` element (it may be missing, so fall back to scanning clusters). Gapless: `CodecDelay` (= Opus pre-skip, in ns), `SeekPreRoll`, and the `DiscardPadding` block element. Tags: `Tags/Tag/SimpleTag` (TITLE, ARTIST…). Attachments can hold cover art.
- **Rust**: `symphonia` mkv (Good, in default features, gapless No).

---

## 2. Retro / synthesized formats

These are emulators or synthesizers, not decoders. None of them have an intrinsic duration; most need default lengths, fade-outs and silence detection.

### Tracker modules: MOD / S3M / XM / IT / MPTM (+ ~50 other module formats)
- **Reference**: libopenmpt (https://lib.openmpt.org/libopenmpt/, BSD-3-clause style license; API docs at https://lib.openmpt.org/doc/). Format notes: `files/openmpt-wiki-module-formats.html` (MOD/S3M/XM/IT/MPTM features and quirks). There is no single official spec per format; the original tracker docs and OpenMPT's behaviour are the de facto reference.
- **Key facts**: libopenmpt renders PCM at any rate. It provides `get_duration_seconds`, subsongs, `set_repeat_count` (-1 = loop forever; the player must decide), ctl `play.at_end`, interpolation filter and stereo separation controls.
  - MOD has no playback-quirk flags, so channel count and tracker variant are guessed from the 4-character tag (M.K., xCHN…).
  - MPTM adds OPL, tunings and multiple sequences.
- **Security**: libopenmpt ships regular security releases (0.8.10 / 0.7.22 / 0.6.31 on 2026-10-31). Pin a recent version.
- **Rust**: existing bindings are stale: `openmpt` 0.3.1 (2017), `openmpt-sys` 0.2.0 (2022), `libopenmpt-sys` 0.3.0 (2024). Expect to write your own `bindgen` against the libopenmpt C API, cross-compiled with the NDK (I did not verify libopenmpt's Android build scripts). Pure Rust: `xmrs` + `xmrsplayer` 0.15 (MOD/XM/S3M/IT import, no_std player, 88 releases, actively maintained), which is less accurate on edge cases than libopenmpt (unverified comparison).

### NSF / NSFe / NSF2 (NES)
- **Docs**: `files/nesdev-nsf.html`, `nesdev-nsfe.html`, `nesdev-nsf2.html`.
- **Facts**:
  - NSF: 128-byte header `NESM\x1A`, then load/init/play addresses, song count, NTSC/PAL play speed, bank-switch init bytes, and expansion chip flags (VRC6, VRC7, FDS, MMC5, N163, Sunsoft 5B). Emulate a 6502 + APU and call `play` at the given rate.
  - NSFe: RIFF-like chunks (`INFO`, `DATA`, `BANK`, `time` with track lengths in ms, `fade`, `tlbl` titles, `plst` playlist, `auth`).
  - NSF2 adds NSFe-style metadata to NSF.
- **Gotchas**: plain NSF has no track times. Use an NSFe `time` chunk, sidecar extended M3U (NEZplug/GME format `file.nsf::NSF,track,title,time,loop,fade`), or a default plus silence detection.

### SPC (SNES)
- **Docs**: `files/spc_file_format.txt`.
- **Facts**: the file is 66,048 bytes minimum: header `SNES-SPC700 Sound File Data`, SPC700 registers, 64 KiB RAM, 128 DSP registers, then an extra RAM area. Byte 0x23 = 26 means an ID666 tag is present.
- **Tags**: ID666 comes in a **text and a binary variant at the same offsets**, and you must guess which (a known gotcha). An extended `xid6` chunk at offset 0x10200 holds the song length and fade.
- **Rust**: `game-music-emu` (spc feature). Accuracy relies on the S-DSP Gaussian interpolation.

### GBS (Game Boy)
- **Docs**: `files/gbs-format-spec-1.02.html`.
- **Facts**: 0x70-byte header: `GBS`, version 1, song count, first song (1-based; pass song−1 in A), load/init/play/SP addresses ($400–$7FFF), TMA/TAC, then title/author/copyright (32 bytes each).
- **Timing**: with TAC bit 2 = 0, use VBlank (~59.7 Hz). Otherwise rate = counter rate / (256 − TMA); TAC bit 7 = GBC double speed.
- **Rust**: `game-music-emu` (gbs).

### VGM / VGZ
- **Docs**: `files/vgmspec171.txt` (v1.71 beta from the vgmplay repo). The newer wiki version (https://vgmrips.net/wiki/VGM_Specification) blocks automated fetches, and its current version number (likely 1.72) is unverified.
- **Facts**: 256-byte header `Vgm ` with EOF offset, version, chip clocks, GD3 offset, total samples, loop offset and loop sample count. Everything runs at **44100 Hz** sample timing. The data is a command stream of chip register writes and waits. `.vgz` is gzip-compressed, and players must handle both extensions with both encodings. GD3 tags hold English and Japanese title/game/system/author, UTF-16.
- **Gotcha**: newer VGMs use many chips (YM2612, YM2151, OPL*, SegaPCM, QSound, C140…). `game-music-emu` covers the classic SMS/Genesis set. Full coverage needs libvgm (C), which has no maintained Rust binding (unverified).
- **Rust**: `game-music-emu` 0.5.0 (vgm), a **pure Rust** port of Game Music Emu. It covers NSF/NSFE, SPC, GBS, VGM/VGZ, SAP, KSS, AY, GYM and HES, and includes M3U playlist loading. It was released 2026-11-27 with ~2.7k downloads, so it is young: test it against reference GME.

### PSF / PSF2 / minipsf
- **Docs**: `files/psf_format.txt` (Neill Corlett PSF spec v1.4).
- **Facts**:
  - Header: `PSF` + version byte. The spec lists 0x01 PS1, 0x02 PS2, 0x11 Saturn (SSF), 0x12 Dreamcast (DSF; this name collides with Sony DSF). Community assignments outside v1.4 include 0x21 USF (N64), 0x22 GSF (GBA), 0x23 SNSF and 0x41 QSF; these are unverified against a primary source.
  - Next come reserved-area size, zlib-compressed program size and CRC32.
  - Tags: a `[TAG]` text section with `key=value` lines (`length=`, `fade=`, `title=`, `_lib=`, `_lib2=`…).
  - minipsf: `_lib` loads a `.psflib` first, then overlays the program. Paths are relative to the minipsf.
- **Rust**: none found. Emulation needs a C/C++ core (e.g. Highly Experimental / Highly Theoretical / lazyusf / mGBA-based). This is a big lift, so treat it as a late feature.

### MIDI (SMF) + SoundFont 2
- **MIDI spec**: the MIDI Association publishes MIDI 1.0 and Standard MIDI Files (RP-001) **free with a (free) account**: https://midi.org/specifications. Not downloaded, since registration is required.
- **SMF facts**: `MThd` (format 0/1/2, track count, division as ticks/quarter or SMPTE), then `MTrk` chunks with VLQ delta times. Running status, meta events (tempo FF 51, end-of-track FF 2F, text/lyrics FF 05), SysEx F0/F7. RMID is SMF in RIFF.
- **SF2**: `files/sfspec24.pdf` (SoundFont 2.04 tech spec from E-mu/Creative, a free document mirrored at synthfont.com). RIFF `sfbk` with `INFO`, `sdta` (smpl/sm24), `pdta` (phdr/pbag/pmod/pgen/inst/ibag/imod/igen/shdr).
- **Rust**: `midly` 0.5.3 (parser), `rustysynth` 1.3.8 (pure Rust SF2 synth incl. MIDI file sequencer), `oxisynth` 0.1.0 (FluidSynth port), `fluidlite` (C).
- **Gotcha**: you need a General MIDI SoundFont. Check its license before bundling and watch the APK size (GeneralUser GS is ~30 MB, size unverified). Android's built-in Sonivox can't feed the Rust pipeline.

---

## 3. Tags and metadata

**Rust**: `lofty` 0.26.0 (2026-12-05, MIT/Apache) is the main read/write library. Its supported matrix:
- AAC(ADTS): ID3v2/ID3v1
- APE: APE, ID3v2 (read-only), ID3v1
- AIFF: ID3v2, text chunks
- DFF: ID3v2, text chunks
- DSF: ID3v2
- FLAC: Vorbis comments, ID3v2 (read-only)
- MP3: ID3v2/ID3v1/APE/Lyrics3
- MP4: ilst
- MPC: APE
- Opus/Vorbis/Speex: Vorbis comments
- WAV: ID3v2 + RIFF INFO
- WavPack: APE/ID3v1

Lofty has **no ASF/WMA support**. Alternatives: `id3` 1.17.6, `metaflac` 0.2.8, `mp4ameta` 0.13.0, `ape` 0.6.0. Symphonia 0.6.1 reads ID3v1/v2, APEv1/v2, MP4, RIFF and Vorbis comments, but it is read-only.

### ID3v1
The last 128 bytes of the file: `TAG` + title(30), artist(30), album(30), year(4), comment(30), genre(1). ID3v1.1 uses comment byte 28 = 0 and byte 29 = track number. There is no defined encoding (assume Latin-1, but offer a codepage fallback, since CJK files are common). Rare variants: "TAG+" Enhanced (227 bytes before TAG).

### ID3v2.3 / ID3v2.4 (`files/id3v2.*`)
- **Header**: 10 bytes, `ID3` + version + flags + a **synchsafe** 28-bit size. Frames have a 10-byte header (4-char ID).
- **v2.3**: frame sizes are plain 32-bit. Encodings are ISO-8859-1 and UTF-16 with BOM. Dates use TYER + TDAT + TIME. Unsynchronisation applies to the whole tag.
- **v2.4**: frame sizes are **synchsafe**. Adds UTF-16BE and UTF-8. Multiple values are NUL-separated in one text frame. TDRC replaces TYER/TDAT. Unsynchronisation is per frame. A footer is allowed, so the tag can sit at the end.
- **Gotcha**: some writers (notably old iTunes) put non-synchsafe sizes in v2.4 frames. Readers should validate by checking that the next frame ID is plausible, and fall back to the other interpretation.
- **Writing**: write v2.3 for maximum compatibility (Windows Explorer and older car stereos), or v2.4 for UTF-8 and multi-value. Most players default to 2.3 (unverified for specific apps).
- **Pictures**: APIC (encoding, MIME, picture type, description, data).
- **ReplayGain**: `TXXX:REPLAYGAIN_*` (§4). Legacy forms: RVA2, and RGAD (non-standard).

### Vorbis comments + METADATA_BLOCK_PICTURE
- **Structure**: a vendor string, then `KEY=value` pairs, all length-prefixed LE32 and UTF-8. Keys are case-insensitive ASCII 0x20–0x7D excluding `=`. **Keys may repeat** (multi-value, e.g. several ARTIST entries).
- **Cover art**: Ogg uses `METADATA_BLOCK_PICTURE` = base64 of a FLAC PICTURE block (type, MIME, description, w/h/depth/colors, data); see `files/xiph-wiki-vorbiscomment.html`. FLAC files use a native PICTURE block instead. Legacy `COVERART` (raw base64 image) is deprecated, but read it anyway.
- **Placement**: FLAC block type 4. In Ogg Vorbis it is the second header packet (with a framing bit). In Opus it is the `OpusTags` packet (no framing bit).
- **Writing to Ogg** usually means rewriting the pages after the comment header (granulepos is unchanged, but page sequence numbers and CRCs change). If the new header fits the old pages, you can rewrite in place.

### APEv2
Spec: Hydrogenaudio https://wiki.hydrogenaudio.org/index.php?title=APEv2_specification (not downloaded: Hydrogenaudio blocks automated downloads).
- **Layout**: optional 32-byte header, items, then a 32-byte footer. Header/footer fields: `APETAGEX`, version (1000 or 2000), tag size (items + footer, excluding header), item count, flags, 8 reserved bytes.
- **Flags**: bit 31 = has header, bit 30 = has footer, bit 29 = this is the header. Bits 2–1 give the item type: 0 UTF-8 text, 1 binary, 2 external locator. Bit 0 = read-only.
- **Items**: size(4), flags(4), key (ASCII 0x20–0x7E, NUL-terminated; case-insensitive in practice, and keys differing only in case are forbidden), then the value.
- **Placement**: at the end of the file, before ID3v1. Used by APE, WavPack, MPC, TTA and sometimes MP3. Cover items are `Cover Art (Front)` = filename + NUL + image bytes.

### MP4 ilst atoms
- **Path**: `moov/udta/meta` (a full box, with `hdlr` = `mdir`/`appl`), then `ilst`. Each item atom holds a `data` atom (type indicator: 1 = UTF-8, 13 = JPEG, 14 = PNG, 21 = BE signed int, 0 = implicit/binary; then locale, then payload).
- **Common keys**: `©nam`, `©ART`, `aART`, `©alb`, `©day`, `©gen`/`gnre`, `trkn` and `disk` (binary: 0, n, total), `covr`, `©lyr`, `cpil`, `tmpo`, `rtng` (**content advisory**, not a star rating).
- **Free-form**: `----` with `mean` (`com.apple.iTunes`) + `name` + `data`. Used for iTunSMPB, iTunNORM, REPLAYGAIN_*, MusicBrainz IDs and FMPS_*.
- **Docs**: Apple QTFF metadata (https://developer.apple.com/documentation/quicktime-file-format/metadata_item_keys) and the mutagen MP4 docs (https://mutagen.readthedocs.io/en/latest/api/mp4.html).

### RIFF INFO / id3 chunk (WAV)
- **INFO**: a `LIST` chunk of type `INFO` with sub-chunks `INAM` (title), `IART` (artist), `IPRD` (album), `ICMT`, `ICRD` (date), `IGNR`, `ITRK` (track, non-standard but common), `ICOP`, `ISFT`. Values are NUL-terminated. The **encoding is unspecified** (usually the ANSI codepage; some writers use UTF-8).
- **ID3**: an `id3 ` or `ID3 ` chunk holds a full ID3v2 tag, which is the de facto richer option (used by foobar2000, Mp3tag, lofty). BWF `bext` holds description and originator fields.

### Ratings (writing 👍/👎 is a planned feature)
- **ID3 POPM** (`files/id3v2.4.0-frames.html` §4.17): owner email (Latin-1, NUL-terminated), a rating byte 1–255 (0 = unknown), and an optional play counter (≥4 bytes, grows as needed). Multiple POPM frames may coexist with different emails.
- **Star mappings**, from the `lofty` source (`src/tag/items/popularimeter.rs`), which matches WMP/MusicBee practice:

  | Stars | WMP (`Windows Media Player 9 Series`) & MusicBee (`MusicBee`) POPM byte | Read ranges | Picard (`users@musicbrainz.org`) |
  |---|---|---|---|
  | 1 | 1 | 0–1 | 51 |
  | 2 | 64 | 2–64 | 102 |
  | 3 | 128 | 65–128 | 153 |
  | 4 | 196 | 129–196 | 204 |
  | 5 | 255 | 197–255 | 255 |

  MusicBee in non-ID3 formats uses 20/40/60/80/100. foobar2000 (foo_playcount) keeps ratings in its database by default. When a `RATING` field is written to ID3 it maps to POPM with the WMP owner string; that mapping comes from forum reports and is unverified. MediaMonkey uses the same 1/64/128/196/255 bytes per Mp3tag community reports, which I have not verified against MediaMonkey itself.
- **FMPS** (`files/fmps-specification-1.0.txt`, recovered from the Wayback Machine because gitorious is dead):
  - `FMPS_Rating` is a float **0.0–1.0** (≤6 decimals, `.` separator), so 5 stars = 1.0.
  - Storage: MP3 → `TXXX:FMPS_Rating`; Vorbis/APE → `FMPS_RATING`; MP4 → `----:com.apple.iTunes:FMPS_Rating`.
  - Also defined: `FMPS_Rating_User` (`user::value` pairs with `\`-escaping), `FMPS_Rating_Critic`, `FMPS_Playcount` (float ≥ 0, integer-valued for user counts), and `FMPS_Lyrics`.
  - The spec defines a "played" rule: whole track if under 30 s; 50% if 30 s–8 min; 4 min if longer.
- **MP4 `rate` atom**: non-standard, 0–100 stored as text (20/40/60/80/100). Reports say MediaMonkey/Winamp/Twonky use it; unverified. iTunes keeps ratings in its library, not in the file.
- **Vorbis `RATING`**: no standard. Scales vary (0–5, 0–100, 0–1), so prefer FMPS_RATING and optionally mirror to RATING.
- **ASF `WM/SharedUserRating`**: 1/25/50/75/99 for 1–5 stars (unverified).
- **Thumbs suggestion**: write 👍 as 5★ (POPM 255 with your own owner string, plus the WMP string if you want other apps to see it; FMPS 1.0). Write 👎 as 1★ (POPM 1 / FMPS 0.2), or keep 👎 app-local, because many apps treat 1★ as a real rating. Record the decision in the domain model.

### Play counts
- **ID3**: `PCNT` (counter only, ≥32-bit, big-endian, grows as needed) or the counter inside POPM. Elsewhere: `FMPS_Playcount` (see above).
- **Gotcha**: rewriting files on every play is costly and can corrupt files if interrupted. Keep counts in a database and only export them to tags on demand.

### Lyrics
- **USLT** (unsynced): encoding, 3-char language, content descriptor, text.
- **SYLT** (synced): encoding, language, timestamp format (1 = MPEG frames, 2 = milliseconds), content type, descriptor, then repeated `text\0` + 32-bit timestamp.
- **Other containers**: Vorbis uses `LYRICS` or `UNSYNCEDLYRICS` (de facto). MP4 uses `©lyr`. FMPS defines `FMPS_Lyrics`.
- **LRC sidecar**: no formal spec (see https://en.wikipedia.org/wiki/LRC_(file_format)).
  - Lines look like `[mm:ss.xx]text`, and one line can carry several timestamps.
  - ID tags: `[ar:]`, `[ti:]`, `[al:]`, `[by:]`, `[length:]`, `[offset:±ms]` (+ = earlier).
  - Enhanced/A2 word timing uses `<mm:ss.xx>`.
  - The encoding is unspecified, so sniff for UTF-8, BOMs and legacy codepages.
  - Rust: `lrc` 0.2.0, `lrc_rs` 1.0.1 (supports A2).

---

## 4. Loudness

### ReplayGain 1.0 / 2.0
Source: Hydrogenaudio (https://wiki.hydrogenaudio.org/index.php?title=ReplayGain_2.0_specification and ...ReplayGain_1.0_specification). Not downloaded because the site blocks automated downloads. The RG2 page is marked "under construction".
- **RG1**: an equal-loudness filter plus 95th-percentile 50 ms RMS, calibrated to an 89 dB SPL pink-noise reference. The RG1 details are from memory and unverified this pass.
- **RG2**: measure loudness with **ITU-R BS.1770** (K-weighting + gating) against a **reference of −18 LUFS**, so gain = −18 − L.
  - Album gain: measure all tracks as if concatenated.
  - Peak: the maximum absolute sample (1.0 = FS; lossy files may exceed 1.0 after decoding).
- **Tag keys**: `REPLAYGAIN_TRACK_GAIN`, `_TRACK_PEAK`, `_ALBUM_GAIN`, `_ALBUM_PEAK`.
  - Gain format `-6.51 dB`; peak `0.988647`.
  - Readers must accept a leading `+`, varied digits, a missing or odd `dB`, and any key case.
- **Storage by container**:
  - ID3v2: TXXX
  - APEv2: same keys
  - Vorbis comments
  - MP4: `----:com.apple.iTunes:` (a common practice the page didn't detail)
  - AIFF/WAV: ID3 chunk
- **Playback**:
  - If only one gain type exists, use it. If none exists, use 0 dB (or the album/playlist average).
  - Preamp defaults to 0 dB.
  - Prevent clipping with scale = min(10^((RG+preamp)/20), 1/peak) or a limiter; assume peak 1.0 if missing.
- **Non-standard keys**: `REPLAYGAIN_REFERENCE_LOUDNESS` is labelled harmful. `REPLAYGAIN_*_RANGE` is a de facto extension.

### EBU R128 / ITU-R BS.1770
- **Local files**: `ebu-r128.pdf` (target **−23 LUFS**), `ebu-tech3341-loudness-metering.pdf` (meter: momentary 400 ms, short-term 3 s, integrated), `ebu-tech3342-lra.pdf` (loudness range), `itu-r-bs1770-5.pdf` (ITU-R recommendations are free from itu.int).
- **BS.1770 algorithm**: K-weighting (shelf + high-pass), 400 ms blocks with 75% overlap, absolute gate −70 LUFS, relative gate −10 LU. Surround channels are weighted 1.41. True peak uses ≥4× oversampling.
- **Rust**: `ebur128` 0.1.11 (pure Rust port of libebur128, MIT) gives integrated/momentary/short-term loudness, LRA, sample peak and true peak. Use it to compute RG2 (−18 LUFS reference) on-device. `replaygain` 1.0.1 (LGPL) implements classic RG1.

### Opus R128 gain (RFC 7845 §5.2)
- The ID header **Output Gain** (Q7.8 dB) is always applied.
- `R128_TRACK_GAIN` / `R128_ALBUM_GAIN` are **ASCII integers in Q7.8 dB** (e.g. `-573` = −2.24 dB), relative to **−23 LUFS** and **added on top of** the output gain.
- To map to the RG2 reference, add +5 dB: −18 − (−23).
- The RFC says Opus files SHOULD NOT carry REPLAYGAIN_* tags and defines **no peak tags**, so prevent clipping with a limiter.
- The `zoog` crate/tool edits these.

---

## 5. Playlists

On Android, treat every playlist path as a hint. Resolve it relative to the playlist's folder. Normalize `\` to `/`, strip drive letters, apply percent-decoding (XSPF/URIs), compare case-insensitively, and finally fuzzy-match by filename against your library index. Playlists from Windows/PC are the norm. Under scoped storage you may only hold SAF `content://` URIs, not paths.

### M3U / M3U8
- **Spec**: no formal spec for "extended M3U". RFC 8216 (`files/rfc8216-hls-m3u8.txt`) formalizes `#EXTM3U`/`#EXTINF` for HLS only.
- **Format**: one entry per line. `#EXTM3U` header; `#EXTINF:<seconds>,<Artist - Title>`; other `#` lines are comments or extensions (`#EXTGRP`, `#PLAYLIST`, `#EXTALB`, `#EXTART`, `#EXTIMG`, all de facto).
- **Encoding**: `.m3u8` = UTF-8 (BOM possible). `.m3u` = legacy codepage, often actually UTF-8, so sniff it.
- **Rust**: `m3u` 1.0.0 (2017). Hand-rolling is simpler.

### PLS
- **Spec**: none (Winamp/SHOUTcast INI). Format: `[playlist]`, `File1=`, `Title1=`, `Length1=` (−1 = unknown), `NumberOfEntries=`, `Version=2`. Indices are 1-based and may be out of order.
- **Rust**: `pls` 0.2.3.

### XSPF
- **Spec**: `files/xspf-spec.html` (v1, free).
- **Format**: XML `<playlist version="1" xmlns="http://xspf.org/ns/0/">` → `<trackList>` → `<track>` with `<location>` (a **URI**, percent-encoded), `<title>`, `<creator>`, `<album>`, `<trackNum>`, `<duration>` (ms), `<image>`, `<identifier>`, `<extension>`.
- **Rust**: `xspf` 0.4.2, or `quick-xml`.

### CUE sheets
- **Docs**: `files/cue-sheet-libodraw.md` (detailed community format description) and Hydrogenaudio https://wiki.hydrogenaudio.org/index.php?title=Cue_sheet. The format originates with CDRWIN and has no official spec.
- **Commands**: `FILE "x" WAVE|MP3|AIFF|BINARY|MOTOROLA`, `TRACK nn AUDIO`, `INDEX 00` (pregap) / `INDEX 01` (track start), `PREGAP`, `POSTGAP`, `TITLE`, `PERFORMER`, `SONGWRITER`, `CATALOG`, `ISRC`, `FLAGS`, `REM GENRE|DATE|DISCID|COMMENT|REPLAYGAIN_*`.
- **Time**: `mm:ss:ff` at **75 frames/s** (1 frame = 588 samples at 44.1 kHz), relative to the current FILE.
- **Gotchas**:
  - `FILE` type is `WAVE` even for FLAC/APE/WV.
  - The referenced file extension is often wrong (it says `.wav` but the file is `.flac`), so try sibling extensions.
  - INDEX 00 placed under the previous FILE is non-compliant but common (EAC "gaps appended").
  - HTOA appears as TRACK 01 INDEX 00 at 00:00:00.
  - The encoding is often a legacy codepage.
  - Embedded cue sheets exist: a FLAC CUESHEET block or `CUESHEET` Vorbis comment, the APEv2 `Cuesheet` item in APE/WV, and a `CUESHEET` tag.
  - Playback needs **sample-accurate seeking** and gapless joins across virtual tracks.
- **Rust**: `rcue` 0.1.3 (pure Rust, 2022), `cue_sheet` 0.3.0 (2019), `cue` 3.0.1 (libcue C bindings).

### WPL
- **Spec**: Microsoft docs (https://learn.microsoft.com/en-us/windows/win32/wmp/windows-media-playlist-elements-reference). WMP 9–12, MIME `application/vnd.ms-wpl`.
- **Format**: SMIL XML, `<smil><head><title/></head><body><seq><media src="..\Music\x.mp3"/></seq></body></smil>`. Paths are usually relative with backslashes. Smart playlists use `<smartPlaylist>`/`querySet` (ignore them or show them as unsupported).
- **Rust**: parse with `quick-xml`.

---

## Recommended Rust decoding stack

**Symphonia 0.6.1** (2026-08-13, MPL-2.0) is the core. Enable `all-formats` and `all-codecs`, because AAC, ALAC, MP3, AIFF, CAF and ISO/MP4 are **not** in its default features.

It natively covers:
- Containers: WAV (Excellent), AIFF, CAF, ISO/MP4, MKV/WebM, Ogg
- Codecs: FLAC (Excellent), MP3 (Excellent, gapless), MP1/MP2, Vorbis (Excellent), PCM, ADPCM, ALAC, AAC-LC
- Tags (read-only): ID3, APE, MP4, RIFF, Vorbis comments

Gaps you must fill yourself:
- AAC/MP4 gapless: iTunSMPB/elst trimming.
- Opus: libopus via `symphonia-adapter-libopus`, or a vetted pure-Rust decoder.
- HE-AAC/HE-AACv2: `symphonia-adapter-fdk-aac` (libfdk-aac), or Android MediaCodec through JNI, which also gets hardware offload for AAC/MP3.
- WavPack: libwavpack via `wavpack`, or the young `wavicle` (MPL).
- APE, TTA, WMA (all versions), DSD/DST, and long-tail formats: one FFmpeg build via `ffmpeg-next` 9.1. Build it decoder-only and LGPL (no `--enable-gpl`), and do not include libfdk.
- Trackers: libopenmpt through your own bindgen bindings, or `xmrsplayer`.
- Chiptunes: `game-music-emu` 0.5 (pure Rust).
- PSF: C emulators.
- MIDI: `midly` + `rustysynth`.
- Tags read/write: `lofty`.
- Loudness: `ebur128`.
- Resampling: `rubato` 5.1.
- Output: AAudio, via `oboe` 0.6.1 (last updated 2024) or `cpal` 0.18.2.

Many 2026 pure-Rust crates (oxideav-*, opus-decoder, symphonia-opus, ape-decoder, rusty_aac, dsd-*, wavicle) look promising but have few downloads and short histories. Treat them as candidates, and verify each against FFmpeg output bit-exactly on a test corpus before adopting it.

**Security**: the main memory-safety risk in this player is **C/C++ decoders parsing untrusted files**: FFmpeg, libopenmpt, libopus, libwavpack, libfdk-aac, game-music/PSF emulators. Music files come from anywhere, and libopenmpt and FFmpeg both ship frequent security fixes. To mitigate:
- Prefer pure-Rust Symphonia/lofty paths for the common formats.
- Keep the C set minimal and pinned to current releases.
- Compile FFmpeg with only the needed demuxers and decoders.
- Fuzz the FFI boundary (`cargo-fuzz`).
- Consider decoding the long-tail C formats in a separate Android process (`android:isolatedProcess` service) so a crash or exploit cannot take down or own the main app.
- Rust parsers can still panic on hostile input, so wrap decode calls in `catch_unwind` and treat a panic as "file unplayable".

---

## Not obtained / caveats
- **Paywalled, linked only**: ISO/IEC 11172-3, 13818-3, 14496-3, 14496-12/-14.
- **Requires registration, linked only**: MIDI 1.0 / SMF specs (midi.org, free account).
- **Blocked automated download**: Hydrogenaudio wiki (ReplayGain 1/2, APEv2, Cue sheet, Gapless) and the vgmrips VGM wiki. Their content was read with a fetcher and summarized above.
- **Unreachable**: tausoft.org (TTA). Gitorious, which hosted the FMPS spec, is dead; the local copy was recovered from the Wayback Machine (2024-05-29 snapshot).
- **No official spec exists**: Monkey's Audio (SDK source only), WMA codecs, M3U/PLS/CUE/LRC.
- No file was over 20 MB, so none were skipped for size.
