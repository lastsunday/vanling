+++
title = "TTS 播放卡顿与音量归一化"
weight = 402
+++

<!-- doc-audience: ai -->

# TTS 播放卡顿与音量归一化

## 卡顿：发送端在 TTS 推理结束后把整句一次发完

**现象**：实时 WebSocket TTS 播放几秒后卡顿、带电流声；离线导出的 WAV 完全干净。

**根因不在编码**。Session 集成测试的 WAV 干净，而换 `opus` crate、16→24 kHz、换重采样器、`LowDelay`→`Audio`+FEC、`Auto`→`Voice`、VBR→CBR、旧 pacing 改成绝对目标时间，**全部无效**。问题在发送节奏。

TTS 对一句先做约 **13 秒**推理，产出的 PCM 一次切成 **228 帧**（60 ms/帧）涌进发送端。旧 pacing 以 `audio_start_time`（TTS 开始时刻）为基准：

```
target = audio_start_time + paced_index × 60ms
```

13 秒后所有 `target` 都在过去，`now > target` 恒成立 → 永不 sleep → **228 帧在 10 ms 内爆发**。客户端同步 WASM 解码、一次批量取最多 99 包，主线程阻塞 >1 秒，Web Audio 的链式调度（每段 120 ms，`source.start(max(scheduledEndTime, currentTime))`）接不上，听感就是中断加噪声。

**修法**（`service/src/session/mod.rs`）：不再按发送时刻推算，而是给下一帧定一个最早出队时刻。转发一帧 `AudioResult` 时置 `next_audio_at = now + frame_duration`，到点才从 `output_rx_inner` 取下一帧。门加在**出队**上而不是发送上，同一时刻只有一帧在飞，barge-in 延迟因此有界。帧长取自 `AudioSpec::frame_duration_ms`，不写死 60 ms。初始突发从 228 帧降到 1 帧量级。

## 音量：固定 DRC 被否，自适应 RMS 可用但未接入

中英混读时后半段英文明显更响。

**被否：固定参数 DRC**。网格搜索 + EBU R128 选出 threshold −28 dB、ratio 6、knee 0、attack 5 ms、release 80 ms、makeup 8 dB。LRA 9.58 → 5.66 LU，但 Crest Factor 15.4 → 6.2 dB：音量齐了，动态没了，听感「闷」。

**可用：`adaptive_normalize()`**（`api/src/util/compressor.rs`）。200 ms 窗 / 10 ms 步长算帧 RMS，目标取所有帧的 p30；增益限幅 ±12 dB，attack 5 ms / release 300 ms 逐样点平滑；匹配原始 RMS 再 +3 dB；−0.5 dBFS 软限幅。指标：LRA 9.08 → **1.59 LU**，Crest 15.3 → 14.7 dB。10 秒音频约 10 ms，相对推理可忽略。

**现状：它没有被管线调用**（全仓只有定义处），`pcm_compress()` / `grid_search_compressor()` / `evaluate_compressed()` 也只剩模块内自用；当时对比的两个测试已不存在，上述数字用现在的代码复现不出来。要重新引入，先补一条能跑的分析用例。

## 关键文件

| 文件 | 作用 |
| --- | --- |
| `apps/server/service/src/session/mod.rs` | `next_audio_at`：音频出队节拍 |
| `apps/server/api/src/component/tts/model/matcha/mod.rs` | MatchaTts 音频生成 |
| `apps/server/api/src/util/compressor.rs` | `adaptive_normalize()` 等，当前无调用方 |
| `apps/server-ui/public/test/device/js/core/audio/player.js` | 客户端 Opus 解码与批量取帧 |
| `apps/server-ui/public/test/device/js/core/audio/stream-context.js` | Web Audio API 链式调度 |
