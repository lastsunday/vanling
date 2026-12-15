//! Speaker playback for the Speaker page.

use alloc::boxed::Box;
use esp_hal::Blocking;
use esp_hal::dma::DmaTxStreamBuf;
use esp_hal::dma_tx_stream_buffer;
use esp_hal::i2s::master::{
    Channels, DataFormat, Error as I2sError, I2sTx, I2sTxDmaTransfer, TdmConfig,
};
use esp_hal::time::Rate;
use iot_core::drivers::aec::wire_position;
use iot_core::drivers::audio::{BYTES_PER_FRAME, DECIMATION, SAMPLE_RATE_HZ};
use iot_core::drivers::playback::{
    PlayStreamWatchdog, Recovery, SampleSource, SilentOutput, Speaker, SpeakerFault, SpeakerOp,
    pack_mono,
};

use crate::components::es8311::StartableCodec;
use crate::virtual_components::reference::{Writer, samples_for};

// Distance from a sample's place on the ring to the wire — 120 ms on this board — hence the
// play cursor: read at the write pointer, the reference sits thirty times outside the search.
const TRANSMIT_RUNWAY_FRAMES: usize = RING_BYTES / BYTES_PER_FRAME;

// Frames of microphone latency the reference must reach back across: this board's capture
// ring, three poll periods, asserted against the real ring in both drivers so neither depends
// on the other. Counted in capture frames, half the size of transmit ones.
const RECEIVE_LATENCY_FRAMES: usize = 3 * 1_920 / BYTES_PER_FRAME;

const _: () = assert!(
    RECEIVE_LATENCY_FRAMES <= TRANSMIT_RUNWAY_FRAMES,
    "the capture ring cannot be deeper than the runway the log has to span"
);

/// Kept samples the shared log holds on this board.
pub const REFERENCE_SAMPLES: usize = samples_for(TRANSMIT_RUNWAY_FRAMES, RECEIVE_LATENCY_FRAMES);

const _: () = assert!(
    REFERENCE_SAMPLES * DECIMATION as usize >= TRANSMIT_RUNWAY_FRAMES,
    "the reference log cannot hold this ring's runway"
);

// Bytes per DMA descriptor: a 5 ms slice of the buffer at [`SAMPLE_RATE_HZ`], one feed
// cadence.
const CHUNK_BYTES: usize = 480;

// Twenty-one descriptors, a runway that still spans the sub-105 ms delay a shared executor
// can occasionally hand the feed loop. Three descriptors' worth of `dram_seg` went to the
// radio's heap: three fewer KiB there and the four-way handshake times out at -51 dBm.
const RING_CHUNKS: usize = 21;

const RING_BYTES: usize = CHUNK_BYTES * RING_CHUNKS;

const _: () = assert!(
    CHUNK_BYTES.is_multiple_of(BYTES_PER_FRAME),
    "a descriptor that cannot hold whole frames drops the tail of every slice"
);

const PUSH_FRAMES: usize = RING_BYTES / BYTES_PER_FRAME;

/// The capture's wire format, with its clock shared from the transmit unit.
///
/// `Channels::MONO` keeps one active slot per frame and the transmit unit repeats it into the
/// idle one, so a frame still spans two 16-bit slots on the wire while the DMA buffer moves a
/// single sample. `[实测]` the ring drained 8,000 B/s of a 16,000 B/s lane while it was written
/// two slots wide: the peripheral read the second slot as frames of their own, so every sample
/// played twice — half speed, an octave down, and the ring overran every 105 ms once the tail
/// it could not play was dropped (`@/records/iot/playback.md`).
pub fn shared_tdm_config() -> TdmConfig {
    TdmConfig::new_tdm_philips()
        .with_sample_rate(Rate::from_hz(SAMPLE_RATE_HZ))
        .with_data_format(DataFormat::Data16Channel16)
        .with_channels(Channels::MONO)
        .with_signal_loopback(true)
}

/// Allocates the streaming ring in DMA-capable internal memory — once per driver: the macro
/// hands out a single `const` static, so a second call panics.
pub fn stream() -> DmaTxStreamBuf {
    dma_tx_stream_buffer!(RING_BYTES, CHUNK_BYTES)
}

type Voice = Box<dyn SampleSource>;

fn render_slice(
    voice: &mut Option<Voice>,
    buf: &mut [u8],
    produced_sound: &mut bool,
    rendered: &mut [i16; PUSH_FRAMES],
) -> usize {
    let frames = (buf.len() / BYTES_PER_FRAME).min(PUSH_FRAMES);
    let mut produced = 0;
    if let Some(voice) = voice.as_mut() {
        produced = voice.fill(&mut rendered[..frames]);
    }
    *produced_sound |= produced != 0;
    rendered[produced..frames].fill(0);

    pack_mono(&rendered[..frames], buf)
}

/// What playback needs from a codec driver: the mute latch.
pub struct Es8311Tx<C> {
    codec: C,
    transfer: Option<I2sTxDmaTransfer<'static, Blocking, DmaTxStreamBuf>>,
    voice: Option<Voice>,
    tail: bool,
    watchdog: PlayStreamWatchdog,
    restarts: u32,
    pending: Option<Recovery>,
    reference: Writer<REFERENCE_SAMPLES>,
    rendered: [i16; PUSH_FRAMES],
    pushed_frames: usize,
    played_frames: usize,
}

impl<C> Es8311Tx<C> {
    /// Takes the transmit unit and the codec and arms the streaming transfer: the ring is
    /// prefilled with silence and handed to the DMA, which starts the codec's clocks.
    pub fn new(
        i2s: I2sTx<'static, Blocking>,
        codec: C,
        reference: Writer<REFERENCE_SAMPLES>,
    ) -> Result<Self, I2sError> {
        let mut ring = stream();
        // Zero the ring while it is still CPU-owned: `write` arms the DMA at once and a garbage
        // buffer would pop the speaker; the silence also covers the codec's clock settling.
        ring.push_with(|slot| {
            slot.fill(0);
            slot.len()
        });
        let prefilled = RING_BYTES / BYTES_PER_FRAME;
        let transfer = i2s.write(ring).map_err(|(error, _, _)| error)?;
        Ok(Self {
            codec,
            transfer: Some(transfer),
            voice: None,
            tail: false,
            watchdog: PlayStreamWatchdog::new(RING_BYTES),
            restarts: 0,
            pending: None,
            reference,
            rendered: [0; PUSH_FRAMES],
            pushed_frames: prefilled,
            played_frames: 0,
        })
    }

    fn push(&mut self) -> bool {
        let Self {
            transfer,
            voice,
            rendered,
            reference,
            pushed_frames,
            ..
        } = self;
        let Some(transfer) = transfer.as_mut() else {
            return false;
        };
        let mut produced_sound = false;
        let written =
            transfer.push_with(|slot| render_slice(voice, slot, &mut produced_sound, rendered));
        let frames = written / BYTES_PER_FRAME;
        *pushed_frames += frames;
        reference.write_frames(rendered[..frames].iter().copied());
        produced_sound
    }

    fn advance_play_cursor(&mut self) {
        let Some(transfer) = self.transfer.as_mut() else {
            return;
        };
        let played = wire_position(
            self.pushed_frames,
            PUSH_FRAMES,
            transfer.available_bytes(),
            BYTES_PER_FRAME,
        );
        let moved = played.saturating_sub(self.played_frames);
        self.played_frames = played;
        self.reference.advance_played(moved);
    }

    fn restart(&mut self) -> bool {
        let Some(transfer) = self.transfer.take() else {
            return false;
        };
        let (i2s_tx, ring) = transfer.stop();
        match i2s_tx.write(ring) {
            Ok(transfer) => {
                self.restarts += 1;
                self.pushed_frames = PUSH_FRAMES;
                self.played_frames = 0;
                self.transfer = Some(transfer);
                true
            }
            Err(_) => {
                self.voice = None;
                self.tail = false;
                false
            }
        }
    }
}
impl<C> Speaker for Es8311Tx<C>
where
    C: StartableCodec + Send + 'static,
{
    fn play(&mut self, source: Box<dyn SampleSource>) -> Result<(), SpeakerFault> {
        self.codec
            .ensure_started()
            .map_err(|reason| SpeakerFault::new(SpeakerOp::Play, reason))?;
        self.voice = Some(source);
        self.tail = false;
        Ok(())
    }

    fn set_muted(&mut self, muted: bool) -> Result<(), SpeakerFault> {
        self.codec.set_muted(muted).map_err(|_| {
            SpeakerFault::new(SpeakerOp::SetMuted, "the codec stopped answering on I2C")
        })
    }

    fn set_volume(&mut self, percent: u8) -> Result<(), SpeakerFault> {
        self.codec
            .set_volume(percent)
            .map_err(|reason| SpeakerFault::new(SpeakerOp::SetVolume, reason))
    }

    fn online(&self) -> bool {
        self.codec.online()
    }

    fn fault(&self) -> Option<&'static str> {
        self.codec.fault()
    }

    fn feed(&mut self, now_ms: u64) -> bool {
        self.advance_play_cursor();
        let drained = match self.transfer.as_mut() {
            Some(transfer) => {
                let drained = self.watchdog.report_drained(now_ms, transfer.is_done());
                if drained {
                    self.pending = Some(Recovery {
                        free_bytes: transfer.available_bytes(),
                        ring_bytes: RING_BYTES,
                        runway_ms: self.watchdog.idle_limit_ms(),
                        playing: self.voice.is_some(),
                        repaired: false,
                        restarts: self.restarts,
                    });
                }
                drained
            }
            None => false,
        };
        let pushed_sound = self.push();
        if drained {
            debug_assert!(self.pending.is_some());
        }
        if self.voice.as_ref().is_some_and(|voice| voice.done()) {
            self.voice = None;
        }
        let still = self.voice.is_some() || self.tail || pushed_sound;
        self.tail = pushed_sound;
        still
    }

    fn needs_recovery(&self) -> bool {
        self.pending.is_some()
    }

    fn recover(&mut self) -> Option<Recovery> {
        let recovery = self.pending.take()?;
        let repaired = self.restart();
        Some(Recovery {
            repaired,
            restarts: self.restarts,
            ..recovery
        })
    }
}

impl<C: crate::hardware::SelfCheck> crate::hardware::SelfCheck for Es8311Tx<C> {
    fn name(&self) -> &'static str {
        self.codec.name()
    }

    fn id(&self) -> Option<crate::hardware::Address> {
        self.codec.id()
    }

    fn check(&mut self) -> crate::hardware::Status {
        self.codec.check()
    }
}

impl<C: crate::hardware::Named> crate::hardware::Named for Es8311Tx<C> {
    const NAME: &'static str = C::NAME;
}

/// The board's output as one object: the running stream, or the reason it never started.
/// Both are wired outputs, so the Speaker page stays either way.
pub enum BoardSpeaker<C> {
    Codec(Box<Es8311Tx<C>>),
    Silent(SilentOutput),
}

impl<C: StartableCodec + Send + 'static> Speaker for BoardSpeaker<C> {
    fn play(&mut self, source: Box<dyn SampleSource>) -> Result<(), SpeakerFault> {
        match self {
            Self::Codec(speaker) => speaker.play(source),
            Self::Silent(speaker) => speaker.play(source),
        }
    }

    fn set_muted(&mut self, muted: bool) -> Result<(), SpeakerFault> {
        match self {
            Self::Codec(speaker) => speaker.set_muted(muted),
            Self::Silent(speaker) => speaker.set_muted(muted),
        }
    }

    fn set_volume(&mut self, percent: u8) -> Result<(), SpeakerFault> {
        match self {
            Self::Codec(speaker) => speaker.set_volume(percent),
            Self::Silent(_) => Ok(()),
        }
    }

    fn online(&self) -> bool {
        match self {
            Self::Codec(speaker) => speaker.online(),
            Self::Silent(speaker) => speaker.online(),
        }
    }

    fn fault(&self) -> Option<&'static str> {
        match self {
            Self::Codec(speaker) => speaker.fault(),
            Self::Silent(speaker) => speaker.fault(),
        }
    }

    fn feed(&mut self, now_ms: u64) -> bool {
        match self {
            Self::Codec(speaker) => speaker.feed(now_ms),
            Self::Silent(speaker) => speaker.feed(now_ms),
        }
    }

    fn needs_recovery(&self) -> bool {
        match self {
            Self::Codec(speaker) => speaker.needs_recovery(),
            Self::Silent(_) => false,
        }
    }

    fn recover(&mut self) -> Option<Recovery> {
        match self {
            Self::Codec(speaker) => speaker.recover(),
            Self::Silent(speaker) => speaker.recover(),
        }
    }
}

impl<C: crate::hardware::SelfCheck> crate::hardware::SelfCheck for BoardSpeaker<C> {
    fn name(&self) -> &'static str {
        match self {
            Self::Codec(speaker) => speaker.name(),
            Self::Silent(_) => "speaker",
        }
    }

    fn id(&self) -> Option<crate::hardware::Address> {
        match self {
            Self::Codec(speaker) => speaker.id(),
            Self::Silent(_) => None,
        }
    }

    fn check(&mut self) -> crate::hardware::Status {
        match self {
            Self::Codec(speaker) => speaker.check(),
            Self::Silent(speaker) => crate::hardware::Status::refused(speaker.reason),
        }
    }
}

impl<C: crate::hardware::Named> crate::hardware::Named for BoardSpeaker<C> {
    const NAME: &'static str = C::NAME;
}

#[cfg(test)]
impl<C> Es8311Tx<C> {
    /// A transmit side with no DMA transfer: the codec's own answers, nothing on the wire.
    fn with_codec(codec: C) -> Self {
        Self {
            codec,
            transfer: None,
            voice: None,
            tail: false,
            watchdog: PlayStreamWatchdog::new(RING_BYTES),
            restarts: 0,
            pending: None,
            reference: Writer::new(crate::virtual_components::reference::share::<
                REFERENCE_SAMPLES,
            >()),
            rendered: [0; PUSH_FRAMES],
            pushed_frames: 0,
            played_frames: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::es8311::Mute;

    #[derive(Default)]
    struct RecordingCodec {
        volume: Option<u8>,
    }

    impl Mute for RecordingCodec {
        type MuteError = ();

        fn set_muted(&mut self, _muted: bool) -> Result<(), ()> {
            Ok(())
        }
    }

    impl StartableCodec for RecordingCodec {
        fn ensure_started(&mut self) -> Result<(), &'static str> {
            Ok(())
        }

        fn online(&self) -> bool {
            true
        }

        fn fault(&self) -> Option<&'static str> {
            None
        }

        fn set_volume(&mut self, percent: u8) -> Result<(), &'static str> {
            self.volume = Some(percent);
            Ok(())
        }
    }

    #[test]
    fn the_board_output_passes_a_volume_to_its_codec() {
        let mut speaker =
            BoardSpeaker::Codec(Box::new(Es8311Tx::with_codec(RecordingCodec::default())));
        assert_eq!(speaker.set_volume(55), Ok(()));
        match &speaker {
            BoardSpeaker::Codec(tx) => assert_eq!(
                tx.codec.volume,
                Some(55),
                "the trait's default silently accepted the volume"
            ),
            BoardSpeaker::Silent(_) => panic!("the codec arm is the one under test"),
        }
    }

    #[test]
    fn a_board_with_no_codec_accepts_a_volume_without_one() {
        let mut speaker: BoardSpeaker<RecordingCodec> =
            BoardSpeaker::Silent(SilentOutput::new("no codec"));
        assert_eq!(speaker.set_volume(55), Ok(()));
    }
}
