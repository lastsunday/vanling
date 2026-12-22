use super::*;
use iot_core::drivers::playback::{Recovery, SampleSource};

struct Silent;

struct OneShot {
    left: usize,
}

impl SampleSource for OneShot {
    fn fill(&mut self, out: &mut [i16]) -> usize {
        let count = out.len().min(self.left);
        out[..count].fill(1_000);
        self.left -= count;
        count
    }

    fn done(&self) -> bool {
        self.left == 0
    }
}

impl Speaker for Silent {
    fn play(&mut self, _source: Box<dyn SampleSource>) -> Result<(), SpeakerFault> {
        Ok(())
    }

    fn set_muted(&mut self, _muted: bool) -> Result<(), SpeakerFault> {
        Ok(())
    }

    fn feed(&mut self, _now_ms: u64) -> bool {
        false
    }

    fn recover(&mut self) -> Option<Recovery> {
        None
    }
}

#[test]
fn idle_silence_wakes_nobody_but_one_ended_sound_wakes_once() {
    let output = Output::new(Box::new(Silent));

    assert!(
        !feed_edge(&output, false, false),
        "an idle silent ring woke the control side on every feed"
    );

    output.sounding.store(true, Ordering::Relaxed);
    assert!(
        feed_edge(&output, false, false),
        "the feed that ended a sound did not wake the control side"
    );
    assert!(
        !feed_edge(&output, false, false),
        "the same ended sound woke the control side twice"
    );
}

#[test]
fn a_cue_finishes_beside_a_playing_stream_without_clearing_it() {
    let shared = share(Box::new(Silent));
    let (_live, _file) = open_channels(shared).expect("two channels");
    assert_eq!(ensure_attached(shared), Ok(()));
    assert_eq!(start_source(shared, Box::new(OneShot { left: 4 })), Ok(()));
    shared.lock(|output| {
        assert!(
            !feed_edge(output, true, false),
            "a source still in its slot reported done"
        );
        let mut out = [0i16; 240];
        output.mixer.fill(&mut out);
        assert!(!output.mixer.has_sources());
        assert!(
            feed_edge(output, true, false),
            "a cue dropped beside a stream did not wake the control side"
        );
        assert!(!feed_edge(output, true, false));
        assert!(output.take_finished());
        assert!(
            output.sounding.load(Ordering::Relaxed),
            "the cue completion cleared the active stream"
        );
        assert!(!output.take_finished());
        assert!(
            feed_edge(output, false, false),
            "the stream ending after the cue did not wake the control side"
        );
        assert!(output.take_finished());
        assert!(!output.sounding.load(Ordering::Relaxed));
    });
}

#[test]
fn a_cue_alone_reports_one_finished_edge() {
    let shared = share(Box::new(Silent));
    assert_eq!(start_source(shared, Box::new(OneShot { left: 4 })), Ok(()));
    shared.lock(|output| {
        let mut out = [0i16; 240];
        output.mixer.fill(&mut out);
        assert!(feed_edge(output, false, false));
        assert!(output.take_finished());
        assert!(
            !output.take_finished(),
            "one cue reported both a cue and a stream completion"
        );
        assert!(!feed_edge(output, false, false));
    });
}

#[test]
fn a_volume_change_is_remembered_for_the_page() {
    let shared = share(Box::new(Silent));
    assert_eq!(volume(shared), 60);
    assert_eq!(set_volume(shared, 35), Ok(()));
    assert_eq!(volume(shared), 35);
}

#[test]
fn a_recorded_drain_wakes_the_control_side_even_when_nothing_sounds() {
    let output = Output::new(Box::new(Silent));

    assert!(
        feed_edge(&output, true, true),
        "a drain waiting to be repaired did not wake the control side"
    );
}

#[test]
fn a_stream_attachment_marks_the_bus_active() {
    let shared = share(Box::new(Silent));
    let (_live, _file) = open_channels(shared).expect("two channels");
    assert_eq!(ensure_attached(shared), Ok(()));
    shared.lock(|output| {
        assert!(output.sounding.load(Ordering::Relaxed));
        assert!(!output.done.load(Ordering::Relaxed));
    });
}

#[test]
fn a_channel_gets_its_own_ring_and_releases_it() {
    let shared = share(Box::new(Silent));
    let (live, file) = open_channels(shared).expect("two channels");
    while open_channels(shared).is_some() {}
    close_channel(shared, live);
    close_channel(shared, file);
    assert!(open_channels(shared).is_some(), "closed slots are reusable");
}

#[test]
fn a_capture_window_costs_one_slot_beside_the_ring() {
    use crate::runtime::feature::input::INTENT_SLOTS;
    use crate::runtime::workers::CaptureWindow;
    use crate::shared::intent::Intent;
    use iot_core::drivers::audio::AudioSample;

    let ring = core::mem::size_of::<Intent>() * INTENT_SLOTS;
    let window = core::mem::size_of::<AudioSample>();
    assert!(
        ring < window,
        "a capture window is sizing the intent ring again: {ring} B of ring against a \
         {window} B window"
    );
    assert!(
        core::mem::size_of::<CaptureWindow>() < 2 * window,
        "the capture window holds one window, not a queue of them"
    );
}
