//! The voice codec runs from the coordinator: Opus encode holds ~20 KiB of stack,
//! so the microphone is encoded here and each session's packets decode into its own mixer
//! channel.

use alloc::vec::Vec;

use iot_bsp_esp::stack;
use iot_core::drivers::media;

use crate::runtime::feature::playback::{self, Shared};
use crate::runtime::feature::voice::{self, Encoder, VoiceHub};
use crate::runtime::system::System;
use crate::state::DeviceManager;

pub(crate) struct VoiceSystem {
    encoder: Encoder,
    /// Where the browser's voice goes; `None` on a board without a speaker.
    speaker: Option<&'static Shared>,
    /// The hub the sessions push packets into.
    hub: &'static VoiceHub,
    samples: Vec<i16>,
    carry: usize,
    mic_last: u32,
    inbox: [voice::Packet; 1],
    pcm: [i16; voice::MAX_OPUS_FRAME_SAMPLES],
    /// Whether the encode depth has been reported, so the log carries one number per boot.
    reported: bool,
}

impl VoiceSystem {
    pub(crate) fn new(speaker: Option<&'static Shared>, hub: &'static VoiceHub) -> Self {
        Self {
            encoder: Encoder::new(),
            speaker,
            hub,
            samples: Vec::new(),
            carry: 0,
            mic_last: 0,
            inbox: [voice::Packet::ZERO; 1],
            pcm: [0; voice::MAX_OPUS_FRAME_SAMPLES],
            reported: false,
        }
    }

    /// Decodes what every browser sent into that session's own mixer channel.
    fn speak(&mut self) {
        let Some(shared) = self.speaker else {
            return;
        };
        if self.hub.decode(&mut self.inbox, &mut self.pcm) == 0 {
            return;
        }
        if let Err(error) = playback::ensure_attached(shared) {
            log::warn!("[WS] the speaker refused the stream: {error}");
        }
    }

    /// Encodes whatever whole 20 ms frames the microphone lane gathered, carrying the
    /// remainder to the next tick so nothing is lost at frame boundaries.
    fn encode(&mut self) {
        if media::wanted() & media::WANT_MIC == 0 {
            // Starting a talk session after the page left stale lane samples or a partial
            // frame must not speak them for a tick before the new audio: skip everything up
            // to now.
            self.carry = 0;
            self.samples.clear();
            self.mic_last = media::mic().head();
            return;
        }
        if !self.reported {
            // The codec's own frames sit below this one: the session path already spends ~37 KiB
            // of the main stack before it reaches the same chain, so this is the margin to keep.
            self.reported = true;
            log::info!(
                "[VOICE] encode base {} B of {} B",
                stack::depth(),
                stack::main_stack_bytes()
            );
        }
        if self.samples.len() < voice::AUDIO_SAMPLES {
            if self.carry == 0 && media::mic().behind(self.mic_last) == 0 {
                return;
            }
            self.samples.resize(voice::AUDIO_SAMPLES, 0);
        }
        let head = self.carry.min(self.samples.len());
        let got = media::mic().take(&mut self.samples[head..], &mut self.mic_last);
        let total = head + got;
        let (skip, kept, remainder) = voice::audio_batch(total);
        let mut opus = [0u8; voice::OPUS_MAX_PACKET_BYTES];
        for index in 0..kept {
            let at = skip + index * voice::OPUS_FRAME_SAMPLES;
            let Some(len) = self
                .encoder
                .encode(&self.samples[at..at + voice::OPUS_FRAME_SAMPLES], &mut opus)
            else {
                break;
            };
            let Some(packet) = voice::Packet::new(voice::LANE_OUT, &opus[..len]) else {
                break;
            };
            self.hub.outgoing().push(&[packet]);
        }
        voice::keep_tail(&mut self.samples, total, remainder);
        self.carry = remainder;
    }
}

impl System for VoiceSystem {
    fn tick(&mut self, _manager: &mut DeviceManager, _now_ms: u32) {
        self.speak();
        self.encode();
    }
}
