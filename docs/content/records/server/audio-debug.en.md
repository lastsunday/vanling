+++
title = "TTS Playback Stutter and Loudness Normalisation"
weight = 402
[extra]
source_file_hash = "ec8804d0eb474c8895942c5a311498c3ac6576d3"
translated_at = "2026-12-03T15:03:15Z"
+++

<!-- doc-audience: ai -->

# TTS Playback Stutter and Loudness Normalisation

## Stutter: the sender flushes the whole sentence once TTS inference ends

**Symptom**: real-time WebSocket TTS playback stutters a few seconds in, with static; WAVs exported offline are perfectly clean.

**The root cause is not encoding.** WAVs from the session integration test are clean, while swapping the `opus` crate, 16→24 kHz, changing the resampler, `LowDelay`→`Audio`+FEC, `Auto`→`Voice`, VBR→CBR, and changing the old pacing to absolute target times were **all ineffective**. The problem is the send cadence.

TTS first runs about **13 seconds** of inference for a sentence, and the resulting PCM is sliced into **228 frames** (60 ms/frame) that flood the sender at once. The old pacing used `audio_start_time` (the instant TTS started) as its base:

```
target = audio_start_time + paced_index × 60ms
```

13 seconds later every `target` is in the past, so `now > target` always holds → never sleep → **all 228 frames burst out within 10 ms**. The client decodes synchronously through WASM and pulls up to 99 packets in one batch, so the main thread blocks for >1 s; the Web Audio chained scheduling (120 ms per segment, `source.start(max(scheduledEndTime, currentTime))`) cannot keep up, and the audible result is a gap plus noise.

**Fix** (`service/src/session/mod.rs`): stop deriving the schedule from the send instant and give the next frame an earliest dequeue instant instead. When an `AudioResult` frame is forwarded, set `next_audio_at = now + frame_duration`; only when that deadline arrives is the next frame taken from `output_rx_inner`. The gate sits on **dequeue**, not on send, so only one frame is in flight at a time and barge-in latency stays bounded. Frame length comes from `AudioSpec::frame_duration_ms`, not a hardcoded 60 ms. The initial burst dropped from 228 frames to the order of 1 frame.

## Loudness: fixed DRC rejected, adaptive RMS usable but not wired in

In mixed Chinese/English speech the trailing English is clearly louder.

**Rejected: fixed-parameter DRC.** A grid search plus EBU R128 picked threshold −28 dB, ratio 6, knee 0, attack 5 ms, release 80 ms, makeup 8 dB. LRA went 9.58 → 5.66 LU, but Crest Factor went 15.4 → 6.2 dB: loudness evened out, dynamics gone, perceived as "muffled".

**Usable: `adaptive_normalize()`** (`api/src/util/compressor.rs`). Frame RMS over a 200 ms window with a 10 ms hop, target taken as the p30 of all frames; gain clamped to ±12 dB, smoothed per sample with attack 5 ms / release 300 ms; matched to the original RMS and then +3 dB; −0.5 dBFS soft limiting. Metrics: LRA 9.08 → **1.59 LU**, Crest 15.3 → 14.7 dB. About 10 ms for 10 seconds of audio, negligible next to inference.

**Current state: the pipeline does not call it** (the repository has only the definition), and `pcm_compress()` / `grid_search_compressor()` / `evaluate_compressed()` are likewise only used inside the module; the two comparison tests of the time no longer exist, so the figures above cannot be reproduced with the current code. Reintroducing it requires a runnable analysis case first.

## Key files

| File | Role |
| --- | --- |
| `apps/server/service/src/session/mod.rs` | `next_audio_at`: per-frame dequeue cadence |
| `apps/server/api/src/component/tts/model/matcha/mod.rs` | MatchaTts audio generation |
| `apps/server/api/src/util/compressor.rs` | `adaptive_normalize()` and friends, currently uncalled |
| `apps/server-ui/public/test/device/js/core/audio/player.js` | Client Opus decoding and batched dequeue |
| `apps/server-ui/public/test/device/js/core/audio/stream-context.js` | Web Audio API chained scheduling |
