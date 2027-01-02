+++
title = "Local media implementation record (text / music / video)"
description = "S3 local media: 10M factory; text reading, WAV/Opus/MP3/FLAC local music (300 ms gated prefill, hardware RTF 155–540%, zero underruns) and 320×240 MJPEG video (double buffer, 10 fps cap, measured about 6.1–6.5 fps, 37.2–37.7°C)."
weight = 76
sort_by = "weight"

[extra]
source_file_hash = "84e0a1f32460841cd2a90275d8e0b2f6be1368b8"
translated_at = "2027-01-02T10:15:24Z"
+++

<!-- doc-audience: ai -->

# Local media implementation record (text / music / video)

Implementation constraints and measurements for local text reading, music playback and video playback on `apps/iot`. **AI-generated, not human-reviewed**; see the [parent note](@/records/_index.md).

Every claim is tagged: **`[test]`** has a unit test, **`[measured]`** has a hardware measurement with reproduction steps, **`[claimed]`** is not reproduced and only recorded.

## Bench conditions

`[measured, 2027-01-02]` Unless noted otherwise, all figures below come from the bench LCKFB ESP32-S3 (16 MB flash, board `lckfb-szpi-esp32s3`):

- The bench TF card mounts exFAT over SDMMC 1-bit at 20 MHz, capacity 31,914,983,424 B; the card holds no real network credentials, so the product runs offline.
- The boot log shows the 16 MB partition table: `factory` starts at `0x10000` with size `0xa00000` (10 M); the TF card mounts normally.
- Serial commands use `IOT_PORT=<port>` (ports change on every replug and are never written into the repository); logs are captured with `moon run iot:tool -- log s3 ...`.

## Stage 0: baseline and selection

`[measured, 2027-01-02]` Build and runtime baseline before expanding the partition:

| Item | Reading | Note |
| --- | --- | --- |
| S3 product app partition | 6,275,632 / 6,291,456 B (99.75%) | The old 6 M `factory` was nearly full and could not hold codecs |
| C6 app partition | 5,467,792 / 6,291,456 B (86.91%) | C6 keeps 6 M for now; no TF and no local media page |
| S3 new `factory` | 10 M (`0xa00000`), `creds`/`recordings` shifted | `apps/iot/partitions/lckfb-szpi-esp32s3.csv` |
| S3 product image ELF | 8.6 MB | Flashed after the partition change and booted on the new table |
| S3 PSRAM heap | about 6 MiB | boot log |
| Old `sdcard-probe` readings | raw 1×512 B 1,134,626 B/s, 8×512 B 2,072,350 B/s; `Storage::append` 16×4096 B 155,709 B/s; read-back 411,012 B/s | Reference only until stage 4 remeasures on the current build |

`[measured, 2027-01-02]` MP3 / FLAC decoder dependency selection (approved):

| crate | version | license | traits | size/state |
| --- | --- | --- | --- | --- |
| `mbop3` | 0.1.0 | MIT OR Apache-2.0 | no_std + alloc, integer-only MP3 (MPEG-1/2/2.5 Layer III), derived from minimp3, builds on Xtensa, does not pull in `wide` SIMD | temporary scratch size ~26.1 KB; decoder state 12,392 B |
| `nanoaudio-flac` + `nanoaudio-core` | 0.1.2 / 0.1.1 | MIT | allocation-free streaming FLAC decoder, builds on Xtensa | temporary scratch size ~8.8 KB; decoder state 37,616 B |

Not yet measured, deferred to stages 4/5: MP3/FLAC real-time factor and CPU headroom at 44.1/48 kHz with concurrent UI/network; `zune-jpeg` 320×240 single-frame decode time and feasible frame-rate ceiling; continuous TF read throughput under the current build including concurrency with file transfer/recording. These must not be replaced by old readings.

## Stages 1–2: shared infrastructure and file-management closure

`[test, 2027-01-02]` Local media state/intent/command/snapshot codec (`FRAME_VERSION`/`DELTA_VERSION` 15→16), `MediaService`, the `MediaQueue`/`MediaSystem`/`MediaEngine`/`MediaReader`/`MediaSink`/`DeviceSink`/`StoredCodec` skeleton, `protect_writer` lifecycle, plus device Files row dispatch (directories, recording `.vlr`, case-insensitive music/video/text extensions, unknown extensions do nothing, tapping the same music again stops it), `playing` highlighting and delete/rename protection are implemented and covered by tests.

`[test, 2027-01-02]` Files open actions reach `Services::apply` through business intents; protection sits in both the service layer and `FilesHub::protect_writer`, where delete/rename of the current local-media path or its parent/child directories returns `FileError::Busy`. Routing and runtime notes are synced to the [architecture doc](@/development/iot/architecture.en.md); the card-side record is in the [TF card probe record](@/records/iot/sdcard.en.md).

## Stage 3: local text reading

`[test, 2027-01-02]` The Text page uses a fixed 1024 B window (`TEXT_WINDOW_BYTES`), with the default specimen loaded at construction; the worker reads through `MediaReader` at most `STEPS_PER_CALL = 8` times per step, `RAW_CHUNK = 64` B each time. The streaming decoder handles UTF-8 split across chunks (2/3/4-byte sequences), replaces invalid bytes with U+FFFD, strips only a leading BOM, and normalizes CRLF/CR to LF. Pages target about 384 B and at most 12 logical lines, breaking at a newline when possible and otherwise on a UTF-8 character boundary; files above 64 KiB probe one extra byte and mark pages reached at the limit with `limited`. The `TextContent`/`TextSnapshot` snapshot codec bumps to version 17 and encodes only the actual window length. Layout, scrolling, selection, copy and missing-glyph counts all operate on the current window; reading mode declares a back-to-Files button and shows `READ P<page>`, `+`, `LIMIT` and the current window's missing-glyph hint; glyphs absent from `ui12.bdf` draw placeholders, and no GBK/GB18030 transcoding is done.

`[test, 2027-01-02]` Host verification: `cargo test -p iot-ui-core --lib -- shared::snapshot::web shared::text::tests shared::snapshot::codec` 27 passed; `cargo test -p iot-app --lib --no-default-features --features host,localpage -- runtime::feature::media runtime::feature::network::ws services::localpage::text services::files web::route` 134 passed; `moon run iot:test` 168 + 10 + 946 passed; `moon run iot:test-nopage` 285 passed; `moon run iot:test-bsp` 142 passed; `cargo fmt --check`, `moon run iot:check-s3`/`check-c6`/`check-host`, `moon run iot:lint-host`/`lint-smoke` passed; `moon run iot-ui:typecheck` and `moon run iot-ui:test` (62 files / 591 tests) passed; `moon run server-ui:typecheck` passed. `mbop3`/`nanoaudio-*` are not referenced by `iot-core` yet, so `lint-host` reports unused-dependency warnings until stage 4 wires in the decoders.

`[measured, 2027-01-02]` S3 hardware text reading (temporary `panel-bench` script, reverted after verification and not committed; image app area 6,315,440/10,485,760 B = 60.23%):

- Fixture `BENCH/LONG.TXT`, 6,592 B: leading UTF-8 BOM, CRLF line endings, the 3-byte CJK character `中` crossing the 64 B raw read chunk, one invalid `0xFF` byte, one 4-byte emoji absent from `ui12.bdf`, and 100 ASCII lines. Written to the bench exFAT card at boot through `SharedStorage::write`.
- After injecting `BusinessIntent::Media(MediaIntent::OpenText("BENCH/LONG.TXT"))`, the serial log showed:
  `page1 file=true page=1 more=true limited=false len=344 lines=16 missing=2 bom=false cr=false repl=true cjk=true emoji=true valid=true local_kind=Text local_phase=Active`; then
  `busy guards rename=Err("busy") delete=Err("busy") parent=Err("busy") protected=true`.
- After repeated upward swipes on the wrap scroll area: `page2 ... len=384 lines=18 more=true ... cr=false` and `page3 ... len=384 lines=18 more=true ... cr=false`; log `paging verified pages=3 last_page=3 more=true swipes=6 local_phase=Active`.
- After injecting navigation back to Files: `[MEDIA] stopped text BENCH/LONG.TXT` and `STAGE3 RESULT ok=true pages=3 specimen_restored=true local_idle=true delete_after_stop=Ok(()) dir_delete=Ok(()) leftover=0`, meaning leaving the reading page restores the default specimen, local media returns to `Idle`, and both the file and the empty directory delete with no leftovers.

Untested in stage 3: the >64 KiB `LIMIT` path on hardware (host unit test only); a real touch tap on a device Files row was not exercised by this bench (the same `OpenText` business intent was injected, and row hit-testing is covered by host tests); `/ws` `openText` and iot-ui integration in a real browser were not run (the device is offline; iot-ui is covered by host unit tests and the 591 frontend tests); visual confirmation of the reading-mode missing-glyph hint and back button on screen was not separately recorded.

## Stage 4: local music playback

`[test, 2027-01-02]` Decode and output pipeline (`apps/iot/crates/core/src/media/`):

- `probe` recognizes WAV/Opus/MP3/FLAC by header and rejects empty or unknown input; a format that changes mid-stream or illegal sample rate/channel count reports `Decode`.
- WAV: streaming RIFF/PCM, 8/16/24-bit, mono or stereo, parsing only `fmt`/`data` chunks.
- Opus: own Ogg page demuxer (`OggS` page header, granule, pre-skip, CRC check, cross-page packet reassembly) into `opus1` at 48 kHz; truncation, bad CRC, non-Opus identification header and serial changes are rejected.
- MP3: own frame-boundary parser (skips ID3v2 syncsafe size/optional footer and trailing ID3v1/APE/padding, validates MPEG-1/2/2.5 Layer III headers and frame lengths, rejects free-format as not-sync) and calls `mbop3::decode_frame` only with a complete frame; ID3-only, truncated frames and corrupt streams finish empty or return errors. The old path triggered `mbop3` `reset()` on partial tail frames, clearing the bit reservoir: a 4.075 s fixture read in 4 KB chunks decoded only 56,007 samples; with whole-frame boundaries both 1,024 and 4,096 B chunking decode 65,202 samples, matching whole-file decode.
- FLAC: streaming `nanoaudio-flac` decode, checking the STREAMINFO declared sample count and truncated/corrupt frames.
- Everything outputs 16 kHz mono i16: stereo downmix `(L+R)/2`, `Resampler` Q32-stepped linear interpolation (44.1/48 kHz and other common rates) completing to the rounded total duration at end; pushed to the shared Mixer via `MixHandle`, which upsamples to 48 kHz with `STEP=3`. Tests cover valid/truncated/corrupt/empty/ID3-only fixtures for all four formats, downmix and resampler references, and chunked input matching whole-file decode sample by sample (`cargo test -p iot-core --test media` 12 passed).

`[test, 2027-01-02]` Playback control and state:

- A music session reads only 64 B to probe at open; each `step` decodes and pushes 256-sample chunks while `pending < 4800` and the sink has room, pulling missing input from `MediaReader` in 4 KB chunks. `begin` sets a 4,800-sample (300 ms) start gate on the Mixer channel: while gated it outputs silence without consuming or counting underruns; files shorter than the gate release it on end of input and play immediately. Natural EOF reports `Finished` only after the queue drains (`pending()==0`), then closes the channel and fades out. Switching closes the old channel before opening the new one; tapping the same track again sends `Stop`; opening local media while recording playback or recording is busy returns `Busy`, as do deleting/renaming the current path or its parent/child. The footer `PLAY`/waveform keeps using `PlaybackSystem`/`speaker_live`, and volume shares `set_volume`. `/ws` adds `playMedia` (music extensions only, must exist and not be a directory) and `stopMedia`; iot-ui shows device playback only for `isMusicName` (opus/ogg/wav/mp3/flac), while vlr/m4a/aac in `isAudioName` remain browser-preview only.
- Host verification (final round after the MP3 fix): `moon run iot:test` 169 + 10 + 12 + 952 passed; `moon run iot:test-nopage` 290 passed; `moon run iot:test-bsp` 142 passed; `cargo fmt --check`, `cargo clippy -p iot-core --all-targets -- -D warnings`, app host bins clippy, `moon run iot:lint-host`/`lint-smoke`, `moon run iot:check-s3`/`check-c6`/`check-host`/`check-host-nopage`/`check-features` passed; `moon run iot-ui:typecheck`/`test` (62 files / 596 tests) and `moon run server-ui:typecheck` passed.

`[measured, 2027-01-02]` S3 hardware playback (temporary `panel-bench` script, reverted and not committed): the bench TF card held `A4A/A.WAV` (352,878 B, 2 s), `A4A/B.OPUS` (37,909 B, 4 s), `A4B/C.MP3` (48,946 B, 4.075 s) and `A4B/D.FLAC` (454,024 B, 4 s); Files was entered by touch to the directories and rows were tapped:

- Tap WAV: `open_elapsed_ms=258`, free heap 6,231,868→5,979,024 B; while playing delete/rename/parent returned `busy`; tapping the same file stopped it in `elapsed_ms=44` with `underruns_delta=0`, `rejected_delta=0`. Replaying and tapping another row switched to Opus in `switch_elapsed_ms=449`; Opus finished naturally in `elapsed_ms=3952` (4 s input) with `underruns_delta=0`. Going up, tapping MP3 then switching to FLAC took `switch_elapsed_ms=529`; FLAC finished naturally in `elapsed_ms=3900` with `underruns_delta=0`. Replaying MP3 and tapping it again stopped in `elapsed_ms=108` with `underruns_delta=0`. All four had zero PCM underruns and zero rejects.
- Free heap during playback was about 5.85–5.98 MB, returning to about 6.00 MB after stop; the script ended with `heap_free=5,842,304` B.
- Decode real-time factor (16 kHz mono output, standalone decode on the same board): WAV 32,000 samples/2,000 ms, `work_us=921,311`, `rtf_x100=217`; Opus 64,000/4,000 ms, `work_us=2,566,017`, `rtf_x100=155`; FLAC 64,000/4,000 ms, `work_us=3,056,665`, `rtf_x100=130`; MP3 before the fix decoded 56,007 samples/3,500 ms, `work_us=917,902`, `rtf_x100=381`. After the MP3 fix, a temporary `sdcard-probe` reading the same file in 4 KB chunks printed `samples=65202 audio_ms=4075 bytes=48946 work_us=753811 rtf_x100=540` (`ok=true`), about 40% of real time.
- Serial TF reads: the four fixtures total 893,757 B, 4 KB chunks, exFAT, SDMMC 1-bit 20 MHz, `work_us=2,424,724`, about 368.6 KB/s.
- Stage 5 reference: 3 frames of 320×240 JPEG (8,603 B), `decode_avg_us=94,311` (about 10 fps ceiling), `publish_avg_us=110,493`, `heap_before=5,995,940`→`heap_free=5,611,904` B.
- Final product image with the MP3 fix: `moon run iot:build-s3` produced a 9,009,020 B ELF with app area 6,396,640/10,485,760 B (61.00%); after flashing the bench S3 with `iot-tool flash s3 --flash-size 16mb --partition-table partitions/lckfb-szpi-esp32s3.csv` it booted normally (16 MB partition table, 10 M `factory`, exFAT card mounted, `REC 1 saved recording`).

Untested in stage 4: exclusion against recording playback/recording on hardware is covered by host unit tests only; `/ws` `playMedia`/`stopMedia` and the iot-ui button were not exercised in a real browser against the device (the device is offline; iot-ui is covered by host unit tests and the 596 frontend tests); concurrent TF read (local playback with upload/recording) was not measured; visual confirmation of the footer `PLAY`/waveform and directory row highlight was not separately recorded (row taps were driven by injected coordinates in the bench).

## Stage 5: local video playback

`[test, 2027-01-02]` Format, scanning and decoding (`apps/iot/crates/core/src/media/mjpeg.rs`, `apps/iot/crates/core/src/drivers/media.rs`):

- The format is fixed to bare MJPEG frame sequences: JPEG frames concatenated SOI (`FF D8`) to EOI (`FF D9`), extensions `.mjpg`/`.mjpeg` (case-insensitive); no AVI/MP4 parsing, no audio, and no H.264/MP4/audio-track support. Example generation: `ffmpeg -y -i in.mp4 -vf "fps=10,scale=320:240" -q:v 5 -f mjpeg out.mjpg` (`-f mjpeg` or `-c:v mjpeg` both work).
- `MjpegScanner` keeps SOI/EOI state across 4 KiB read chunks so a frame can cross any chunk boundary; the per-frame cap is `REMOTE_JPEG_MAX = 256 KiB`, exceeding it returns `TooLarge`, missing EOI/truncation/corruption returns `Decode`, no frames or non-JPEG input returns `Unsupported`. `decode_frame` decodes with `zune-jpeg` into the shared RGB888 workspace (320×240×3 = 230,400 B); a header geometry other than 320×240 returns `Unsupported`, other decode errors return `Decode`, and success converts to the panel's RGB565 big-endian byte order.
- The local video buffers are a `LOCAL_VIDEO_SLOTS = 2` RGB565 double buffer (2 × 320×240×2 = 153,600 B): the decoder writes the back slot, the panel reads the front slot, and `video_publish_rgb888` swaps the front under the lock; `video_close` frees immediately when unpinned and defers to painter release when pinned. `video_ready()` is false only when the front slot is pinned and the pinned slot is not the front (both slots busy); while the painter pins the front during banded-flush DMA waits, the back slot can still take one frame.
- `VideoSession` opens by reading and decoding-validating the first frame before opening the sink and protecting the file. Stepping uses a fixed `VIDEO_FRAME_MS = 100` ms deadline (10 fps cap) that starts after the first frame publishes: a pending frame publishes immediately and sets the next deadline to now + 100 ms; otherwise the step waits for the deadline, reads one frame, decodes and publishes, anchoring the next deadline before decoding so a slow frame cannot catch up. `pause` sets `wants_step=false`, `resume` clears it; clean EOF reports `Finished` after `finish()` validates the tail, corrupt frames report `Failed(Decode/Unsupported/TooLarge)` and stop.
- Pacing fix (found on hardware during stage 5): `MediaEngine::output_ready()` asks `MediaSink::step_ready`, which queries `video_ready()` for video; when the output slot is not ready, `serve` only consumes commands and does not call `step_at`, avoiding decoding frames that could only be dropped. Before the fix the painter held the pin for about 130–150 ms and every frame publish failed, showing about 2.3–2.9 fps; after the fix the back slot still takes a frame while the painter waits on a flush.

`[test, 2027-01-02]` Page, arbitration and state:

- `PageId::Video` (wire code 14, shifting `Text` and following codes) is entered only when `supports_files()` and a panel exists; C6 has no such page. The page declares a fullscreen frame area plus two touch controls: back to Files (tag 970, sending `NavigationIntent::Go(Files)`) and pause/resume (tag 980, sending `MediaIntent::Pause`/`Resume`). Leaving the page or ending/failing playback switches the page back to Files in `apply_business`; `DeviceSink::close(Video)` calls `video_close()` to release the double buffer.
- Arbitration (`coordinator/systems/media.rs`): every tick `MediaSystem` checks recording/recording-playback ownership and, while video is active, browser picture demand (`media::wanted()` bits `WANT_VIDEO`/`WANT_REMOTE`/`WANT_MIRROR`, remote mirror demand, scene demand); on a hit it sends `MediaIntent::Stop` to the active local session, so video stops on the current frame and returns to Files with protection released. Music/text yield to recording the same way.
- State: `LocalMediaState` gains `paused`; the video path/phase/error (`Unsupported` geometry, `Decode` corruption, `TooLarge`, `Busy`, etc.) are visible through `FilesSnapshot` and the `/ws` `local_media` projection; Files row `playing` covers local video; while protected, deleting/renaming the current file or its parent returns `FileError::Busy`.
- Tests cover `cargo test -p iot-core --lib media::mjpeg` 4 cases (cross-chunk scanning, missing-EOI/corrupt/no-frame rejection, geometry rejection, double-buffer publish); core decode tests; host app video-session tests (open rejects corrupt/truncated/oversized, cross-chunk pacing/pause-resume/natural finish, busy-slot frame drop keeps playing, waiting for an unready output slot before stepping), page/service and arbitration tests (`video_opens_on_the_video_page_and_requires_a_panel`, `video_pause_and_resume_only_command_a_live_video`, `browser_video_demand_stops_local_video_and_returns_to_files`), and Files protection/highlight tests.

`[measured, 2027-01-02]` S3 hardware video (temporary `panel-bench` script, reverted after verification and not committed; final post-fix bench log):

- Fixtures were written to the bench exFAT card under `S5V/`, five files totaling 456,741 B: CLIP10.MJPG (264,282 B, 30 frames, 320×240, 7,895–9,794 B/frame), CLIP20.MJPG (180,532 B, 20 frames, 320×240, 8,985–9,070 B/frame), BIG640.MJPG (640×480 1 frame), CUT320.MJPG (320×240 1 frame, truncated without EOI), BAD.MJPG (8 B corrupt); staging took 14,751 ms and left `heap_free=6,100,996` B.
- Opening CLIP10: `open_first_ms=343`, `video_open=true`, free heap 5,296,540 B (2-slot RGB565 153,600 B, RGB888 workspace 230,400 B, 256 KiB frame buffer, 4 KiB read chunk and decoder temporaries); while playing `file_delete=Err("busy")`, `file_rename=Err("busy")`, `parent_delete=Err("busy")`.
- After the fix: 11 frames in a 1,789 ms window = 6.14 fps, `max_gap_ms=470`, CPU 75, 37.2°C; CLIP20 had 6 frames in 925 ms = 6.48 fps, `max_gap_ms=318`, CPU 70, 37.2°C. Limited by `zune-jpeg` decode cost, real playback is about 6.1–6.5 fps, below the 10 fps cap. Per-frame timing (pre-fix log, cost breakdown only): `read_us≈29–43 ms`, `decode_us≈77–101 ms`, `publish_us≈15–16 ms` (when publish succeeded), about 130–150 ms per frame for read + decode + publish.
- Pause/resume: tapping pause took effect after 350 ms, with `generation_delta=0` over a 601 ms window; tapping resume was accepted in 20 ms, the first frame after resume came 495 ms later and `frame_gen` resumed growing.
- Natural end: CLIP10 finished with `total_ms=5814` and returned to Files automatically, `frame_gen=0`, `video_open=false`, `heap_free=6,100,468` B. Leaving the page: tapping back on CLIP20 stopped it in `stop_ms=560`, `frame_gen=0`, `video_open=false`, and after protection released `rename=Ok(())` and `rename_back=Ok(())` succeeded.
- Rejection paths: BIG640→`Unsupported`, BAD→`Decode`, CUT320 first Active then `Decode` and automatically back to Files (`video_open=false`).
- Arbitration: while video was playing, setting `WANT_VIDEO` (bits=2) stopped local video after 1,252 ms (the log shows `[CAM] streaming` before `[MEDIA] stopped video`); setting `WANT_REMOTE` (bits=4) stopped it in 63 ms; after releasing demand `wanted=0x00`. Cleanup `delete S5V=Ok(())`, `STAGE5 RESULT ok=true failures=0`, final free heap 5,836,304 B, 37.7°C, CPU 94.
- Bitrate: CLIP10 averages 8,809 B/frame and CLIP20 9,026 B/frame, about 700–720 kbit/s at the 10 fps target and about 430–470 kbit/s at the measured 6.1–6.5 fps.

Untested in stage 5: visual confirmation of tearing/smoothness on screen was not separately recorded (the double buffer and pacing were verified through `frame_gen`/`video_open` logs, without screenshots); high-resolution/high-bitrate sources were not measured and only 320×240 is accepted; `.mp4`/AVI and videos with audio tracks are unsupported; `/ws` `playMedia`/`pauseMedia`/`resumeMedia`/`stopMedia` and the iot-ui device play/pause/stop/status bar were not exercised in a real browser against the device (the device is offline; covered by host unit tests and frontend tests); concurrent TF read (local video playback with upload/recording) was not measured.

## Stage 6: iot-ui closure

`[test, 2027-01-02]` `FilesPanel.tsx` offers "read/play on device" and stop for `.txt`, music (`isMusicName`) and video (`isVideoName`) according to device capability, keeps browser preview separate, shows device status while reading/playing with a stop action, and disables actions with error hints when offline, without storage, or busy. `/ws` adds `playMedia`/`stopMedia`/`pauseMedia`/`resumeMedia`/`openText` and the `local_media.paused` field, synced across `fileProtocol.ts`/`files.ts`/`schemas.ts`/`i18n.ts`/`manifest.ts`. `moon run iot-ui:typecheck` passed; `moon run iot-ui:test` passed (62 files / 601 tests); `moon run server-ui:typecheck` passed.

## Stage 7: final checks and hardware wrap-up

`[test, 2027-01-02]` Final checks:

- `cargo fmt --check` (`apps/iot`) passed; `cargo clippy -p iot-core --all-targets -- -D warnings` passed; `moon run iot:lint` and `moon run iot:lint-smoke` passed. Note: running `cargo clippy -- -D warnings` directly at `apps/iot` root fails because host compilation pulls in esp32c6/riscv crates (`esp-sync`/Mach-O section); `iot:lint`/`iot:lint-smoke` plus target clippy for `iot-core` are authoritative. The ESP xtensa linker `LOAD segment with RWX permissions` warning is pre-existing and untouched.
- `moon run iot:test` (core 173 + integration 10 + 12 + iot-app 960 passed), `moon run iot:test-nopage` (296 passed) and `moon run iot:test-bsp` (142 passed) passed.
- `moon run iot:check-s3`, `iot:check-c6`, `iot:check-host`, `iot:check-host-nopage`, `iot:check-features` passed (S3 built via Docker image `vanling/xtensa:esp32s3_1.100.0.0`).
- `moon run iot-ui:typecheck`, `moon run iot-ui:test` (62 files / 601 tests), `moon run server-ui:typecheck` passed.
- Docs: `local-media`, `playback`, `sdcard`, `architecture`, `records/iot/_index` synced in Chinese and English; after `cargo run --quiet -p devtool -- docs translation --write` refreshed hashes, `moon run docs:check-translation` (78 pages up to date) and `moon run docs:build` (128 pages / 27 sections) passed. No soft feature was added, `features.md` is unchanged, and roadmap was not edited.
- Pre-existing baseline failures left untouched: `moon run iot:test-tool` `feature_matrix` (`["sensors"]` is not built alone by `scripts/iot-feature-check.sh`) and 4 `module_boundaries` failures (`a_page_does_not_wire_a_component_by_hand`, `a_page_reads_its_theme_through_the_furniture`, `the_pixel_layer_names_no_product`, `the_worker_handles_never_reach_a_worker`).

`[measured, 2027-01-02]` Final hardware wrap-up (S3 + bench TF; the temporary `panel-bench` script was fully reverted and deleted, not committed; fixture directory `apps/iot/target/stage7-fixtures` was deleted):

- Six fixtures totaling 179,324 B were written to the bench exFAT card under `S7V/` through `SharedStorage::write`: `1.TXT` (4,243 B), `2.WAV` (64,078 B), `3.OPUS` (9,939 B), `4.MP3` (12,789 B), `5.FLAC` (19,929 B), `6.MJPG` (68,346 B); staging took 1,963 ms, leaving `heap_free=6,200,640` B, with root `total=5 rows=3 pages=2`.
- Real touch on the Files page (injected touch coordinates hit the rows): paged to page 2 and tapped `S7V`; opening `1.TXT` gave `page=Text`, `local_media` `Text`/`Active`, `file=true lines=14 page=1 more=true`, with delete/rename/parent all `busy`; tapping back at (32,30) stopped it and returned to Files after 401 ms, and after release `rename=Ok(())` and `rename_back=Ok(())`.
- Tapping `2.WAV`, `3.OPUS`, `4.MP3` (first row after paging) and `5.FLAC` each entered `Music`/`Active` on the Files page, with delete/rename/parent all `busy`; tapping the same row again stopped it (active to stop and back to Files about 646–687 ms including fixed bench hold time), and the rename round trip succeeded after release. Free heap during playback was about 5.84–5.98 MB.
- Tapping `6.MJPG` opened `page=Video` with `local_media` `Video`/`Active`, free heap 5,198,728 B, and delete/rename/parent all `busy`; tapping back at (32,30) returned to Files and stopped it (active to stop about 1,014 ms including the 300 ms hold time), releasing protection.
- Cleanup `delete S7V=Ok(())`; log `[S7B] STAGE7 RESULT ok=true failures=0 heap_free=6,000,648 temp_c10=Some(350) cpu_load=Some(67)` (35.0°C, CPU 67). During the run temperature was about 35.0°C, CPU 69–83 while playing music and 76 for video.
- Final product image: `moon run iot:image-s3` produced a 9,036,800 B `vanling` ELF; flashed via `IOT_PORT=<port> cargo run --quiet -p iot-tool -- flash s3 --flash-size 16mb --partition-table partitions/lckfb-szpi-esp32s3.csv ...`, app area 6,419,824/10,485,760 B (61.22%); the boot log confirmed the 16 MB partition table, 10 M `factory`, exFAT mount, and `[WATCHDOG] the first frame was shown and the network path settled; this boot is healthy`.

Untested in stages 6/7: the device has no WiFi credentials, so `/ws` new actions and the iot-ui device read/play controls were not exercised from a real browser against the device (covered by host unit tests and 601 frontend tests); `/ws` `pauseMedia`/`resumeMedia` and real touch on the video pause/resume button were not exercised in this bench (pause/resume logic was verified in the stage 5 bench via injected `Pause`/`Resume`, and touch hit-testing is covered by host tests); visual screen checks/screenshots were not recorded; concurrent TF read (local playback with upload/recording) was not measured.
