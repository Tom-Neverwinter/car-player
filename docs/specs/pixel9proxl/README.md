# Pixel 9 Pro XL: audio facts (read from the device, 2026-12-07)

Raw dumps are in this folder (`device_props.txt`, `audio_policy_dump.txt`, `audio_flinger_dump.txt`, `*media_codecs*.xml`, `audio_platform_configuration.xml`). To regenerate them, see the commands at the bottom.

## Device
| | |
|---|---|
| SoC | Google Tensor G4 (`zumapro`) |
| ABI | **arm64-v8a only**, so build Rust for `aarch64-linux-android` only |
| Android | **17 (API 37)**, patch 2026-10-05 |
| Media volume steps | 25 |

## Built-in software decoders (Codec2, sandboxed `mediaswcodec` process)
MP3, AAC, FLAC, Opus, Vorbis, raw PCM, plus Dolby E-AC3 (vendor).
**Not built in:** ALAC, APE, WavPack, WMA, DSD, tracker, chiptune. Our own decoders must handle these.

## Output paths (audio HAL)
| Path | Formats | Use for us |
|---|---|---|
| `deep-buffer-playback` | PCM | **The main low-power path for decoded music.** Large buffers let the CPU sleep between refills. AAudio `PERFORMANCE_MODE_POWER_SAVING` / AudioTrack default for music lands here. |
| `compress-offload-playback` (gapless) | PCM 16/32/float @ 44.1/48 kHz, **MP3, AAC-LC, HE-AAC v1/v2** | The DSP decodes MP3/AAC itself, which is the lowest power. Latency is 40 ms on the speaker and 70 ms on Bluetooth A2DP. |
| `mmap-pcm-offload-playback` | PCM | Low-latency PCM offload |
| `spatializer-offload-playback` | PCM | Spatial audio; not needed |

**Battery takeaway:** FLAC and Opus are **not** hardware-offloaded. Every player decodes them on the CPU, so a Rust decoder that feeds the deep-buffer path costs the same as Media3 does. Only MP3/AAC gain from offload, and the Rust approach can still route those through the platform (see the plan, §9).

## Bluetooth (the car uses A2DP or Android Auto)
The audio policy lists SBC, AAC, Opus and LC3 (LE Audio) as Bluetooth codecs. `le_audio_codec_capabilities.xml` has the LE Audio details.

## Regenerate
```bash
export MSYS_NO_PATHCONV=1   # Git Bash: stop it rewriting /vendor paths into Windows paths
adb shell dumpsys media.audio_policy > audio_policy_dump.txt
adb pull /vendor/etc/audio_platform_configuration.xml
adb pull /apex/com.android.media.swcodec/etc/media_codecs.xml swcodec_media_codecs.xml
```
