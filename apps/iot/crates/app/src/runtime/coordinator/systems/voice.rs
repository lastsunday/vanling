//! The voice codec runs from the coordinator: Opus encode holds ~20 KiB of stack,
//! so the microphone is encoded here and each session's packets decode into its own mixer
//! channel.

use alloc::vec::Vec;

#[cfg(feature = "wifi")]
use iot_bsp_esp::stack;
use iot_core::drivers::media;

use crate::runtime::feature::playback::{self, Shared};
use crate::runtime::feature::recording::RecordingHub;
use crate::runtime::feature::voice::{self, Encoder, VoiceHub};
use crate::runtime::system::System;
use crate::state::{DeviceManager, RecordingSummary};

pub(crate) struct VoiceSystem {
    encoder: Encoder,
    /// Where the browser's voice goes; `None` on a board without a speaker.
    speaker: Option<&'static Shared>,
    /// The hub the sessions push packets into.
    hub: &'static VoiceHub,
    /// The saved-recording store; `None` on a board with no recording partition.
    recording: Option<&'static RecordingHub>,
    samples: Vec<i16>,
    carry: usize,
    mic_last: u32,
    inbox: [voice::Packet; 1],
    pcm: [i16; voice::MAX_OPUS_FRAME_SAMPLES],
    /// Whether the encode depth has been reported, so the log carries one number per boot.
    reported: bool,
    /// The store list changed after a recording filled its slot or failed.
    sync_store: bool,
    /// A recording ended outside the page's stop action; state must drop its active latch.
    recording_stopped: bool,
}

impl VoiceSystem {
    pub(crate) fn new(
        speaker: Option<&'static Shared>,
        hub: &'static VoiceHub,
        recording: Option<&'static RecordingHub>,
    ) -> Self {
        Self {
            encoder: Encoder::new(),
            speaker,
            hub,
            recording,
            samples: Vec::new(),
            carry: 0,
            mic_last: 0,
            inbox: [voice::Packet::ZERO; 1],
            pcm: [0; voice::MAX_OPUS_FRAME_SAMPLES],
            reported: false,
            sync_store: false,
            recording_stopped: false,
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
        let wants_mic = media::wanted() & media::WANT_MIC != 0;
        let recording = self.recording.filter(|hub| hub.is_recording());
        if !wants_mic && recording.is_none() {
            // Starting a talk session or recording after the page left stale lane samples or a
            // partial frame must not speak them for a tick before the new audio: skip
            // everything up to now.
            self.carry = 0;
            self.samples.clear();
            self.mic_last = media::mic().head();
            return;
        }
        if !self.reported {
            self.reported = true;
            #[cfg(feature = "wifi")]
            // The codec's own frames sit below this one: the session path already spends ~37 KiB
            // of the main stack before it reaches the same chain, so this is the margin to keep.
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
        let mut record = recording;
        for index in 0..kept {
            let at = skip + index * voice::OPUS_FRAME_SAMPLES;
            let Some(len) = self
                .encoder
                .encode(&self.samples[at..at + voice::OPUS_FRAME_SAMPLES], &mut opus)
            else {
                break;
            };
            if wants_mic && let Some(packet) = voice::Packet::new(voice::LANE_OUT, &opus[..len]) {
                self.hub.outgoing().push(&[packet]);
            }
            if let Some(hub) = record
                && let Err(error) = hub.append(&opus[..len], voice::OPUS_FRAME_MS as u32)
            {
                log::error!("[REC] append failed: {error:?}");
                if let Err(error) = hub.stop() {
                    log::error!("[REC] finalizing the full recording failed: {error:?}");
                }
                media::release(media::WANT_RECORDING);
                self.sync_store = true;
                self.recording_stopped = true;
                record = None;
            }
        }
        voice::keep_tail(&mut self.samples, total, remainder);
        self.carry = remainder;
    }

    fn sync(&mut self, manager: &mut DeviceManager) {
        if self.sync_store
            && let Some(hub) = self.recording
        {
            self.sync_store = false;
            let summaries: Vec<RecordingSummary> = hub
                .recordings()
                .into_iter()
                .map(RecordingSummary::from)
                .collect();
            manager.apply_recordings(&summaries);
        }
        if self.recording_stopped {
            self.recording_stopped = false;
            manager.recording_stopped();
        }
    }
}

impl System for VoiceSystem {
    fn tick(&mut self, manager: &mut DeviceManager, _now_ms: u32) {
        self.speak();
        self.encode();
        self.sync(manager);
    }
}

#[cfg(test)]
mod tests {
    use super::super::RecordingSystem;
    use super::super::test_support::{
        MediaBits, fault_hub, media_lock, recording_hub, recording_manager,
    };
    use super::*;
    use crate::runtime::feature::voice::{OPUS_FRAME_SAMPLES, VoiceHub};
    use crate::runtime::system::System;
    use crate::shared::intent::{BusinessIntent, RecordingIntent};
    use crate::state::{Command, DeviceManager};

    fn voice_system(hub: Option<&'static RecordingHub>) -> VoiceSystem {
        let voice: &'static VoiceHub = Box::leak(Box::new(VoiceHub::new()));
        VoiceSystem::new(None, voice, hub)
    }

    fn deliver(system: &mut RecordingSystem, command: Option<Command>) {
        let mut command = command;
        system.take(&mut command);
        assert!(command.is_none(), "the recording system left {command:?}");
    }

    fn start(manager: &mut DeviceManager, system: &mut RecordingSystem) {
        let command = manager.apply_business(BusinessIntent::Recording(RecordingIntent::Start));
        assert!(command.is_some());
        deliver(system, command);
    }

    fn stop(manager: &mut DeviceManager, system: &mut RecordingSystem) {
        let command = manager.apply_business(BusinessIntent::Recording(RecordingIntent::Stop));
        assert!(command.is_some());
        deliver(system, command);
    }

    fn signal(frames: usize) -> Vec<i16> {
        (0..frames * OPUS_FRAME_SAMPLES)
            .map(|index| {
                let phase = (index % 36) as i32;
                let triangle = if phase < 18 { phase } else { 36 - phase } - 9;
                (triangle * 1_300) as i16
            })
            .collect()
    }

    #[test]
    fn recording_only_capture_persists_frames_without_opening_the_live_lane() {
        let _media = media_lock();
        let _bits = MediaBits::grant(0);
        let hub = recording_hub(2);
        let mut manager = recording_manager();
        let mut recording = RecordingSystem::new(Some(hub), None);
        let mut voice = voice_system(Some(hub));
        voice.tick(&mut manager, 0);

        start(&mut manager, &mut recording);
        assert_eq!(
            media::wanted() & media::WANT_RECORDING,
            media::WANT_RECORDING
        );
        assert_eq!(media::wanted() & media::WANT_MIC, 0);

        media::mic().push(&signal(2));
        voice.tick(&mut manager, 0);
        assert_eq!(
            voice.hub.outgoing().pending(),
            0,
            "a live packet was emitted"
        );
        assert!(hub.is_recording());

        stop(&mut manager, &mut recording);
        assert_eq!(media::wanted() & media::WANT_RECORDING, 0);
        recording.tick(&mut manager, 0);
        assert!(!hub.is_recording());
        assert_eq!(hub.recordings().len(), 1);
        assert_eq!(hub.recordings()[0].frames, 2);
        assert_eq!(manager.state_ref().recording.items().len(), 1);
        assert_eq!(manager.state_ref().recording.items()[0].ms, 40);

        media::mic().push(&signal(1));
        voice.tick(&mut manager, 0);
        assert_eq!(
            hub.recordings()[0].frames,
            2,
            "a sample taken after stop entered the finished recording"
        );
    }

    #[test]
    fn live_and_recording_share_one_encode_and_only_live_sends_packets() {
        let _media = media_lock();
        let _bits = MediaBits::grant(0);
        let hub = recording_hub(2);
        let mut manager = recording_manager();
        let mut recording = RecordingSystem::new(Some(hub), None);
        let mut voice = voice_system(Some(hub));
        voice.tick(&mut manager, 0);
        media::demand(media::WANT_MIC);

        start(&mut manager, &mut recording);
        assert_eq!(
            media::wanted() & (media::WANT_MIC | media::WANT_RECORDING),
            media::WANT_MIC | media::WANT_RECORDING
        );
        media::mic().push(&signal(3));
        voice.tick(&mut manager, 0);

        assert_eq!(voice.hub.outgoing().pending(), 3);
        let mut packets = [voice::Packet::ZERO; voice::AUDIO_BURST_FRAMES];
        let mut last = 0;
        let count = voice.hub.outgoing().take(&mut packets, &mut last);
        assert_eq!(count, 3);
        assert!(
            packets[..count]
                .iter()
                .all(|packet| packet.message()[0] == voice::LANE_OUT)
        );

        stop(&mut manager, &mut recording);
        recording.tick(&mut manager, 0);
        let meta = hub.recordings()[0];
        assert_eq!(meta.frames, 3);
        assert_eq!(meta.ms, 60);
        let mut offset = 0;
        let mut out = [0u8; voice::OPUS_MAX_PACKET_BYTES];
        let mut saved = Vec::new();
        while let Some((next, len)) = hub
            .read_frame(meta.id, offset, &mut out)
            .expect("frame read")
        {
            saved.push(out[..len].to_vec());
            offset = next;
        }
        assert_eq!(saved.len(), count);
        for (frame, packet) in saved.iter().zip(&packets[..count]) {
            assert_eq!(frame.as_slice(), &packet.message()[1..]);
        }
    }

    #[test]
    fn a_full_store_stops_capture_and_reports_the_partial_recording() {
        let _media = media_lock();
        let _bits = MediaBits::grant(0);
        let hub = fault_hub(2, 1);
        let mut manager = recording_manager();
        let mut recording = RecordingSystem::new(Some(hub), None);
        let mut voice = voice_system(Some(hub));
        voice.tick(&mut manager, 0);

        start(&mut manager, &mut recording);
        media::mic().push(&signal(2));
        voice.tick(&mut manager, 0);

        assert_eq!(media::wanted() & media::WANT_RECORDING, 0);
        assert!(!hub.is_recording());
        assert!(!manager.state_ref().recording.active);
        let listed = manager.state_ref().recording.items();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].ms, 20);
        assert_eq!(hub.recordings()[0].frames, 1);
    }
}
