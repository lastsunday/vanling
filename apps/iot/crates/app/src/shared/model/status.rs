//! Footer timing: fading transient input and link news, and the wall clock with its next minute
//! boundary. Persistent marks are read straight from state, not cached here.

use iot_core::drivers::input::{ButtonEvent, SwipeDirection};
use iot_core::drivers::network::LinkPhase;

use super::time::{TimeOfDay, WallClock};

/// How long a transient post stays on the footer.
pub const LINGER_MS: u32 = 3_000;

/// How often a fading post advances while the loop is parked.
pub const FADE_STEP_MS: u32 = 50;

/// How long the most recent microphone or speaker sample keeps the footer waveform live.
/// Longer than a capture poll or a camera frame, short enough that a stopped endpoint stops
/// animating without waiting for another input.
pub const WAVE_LIVE_MS: u32 = 500;

/// The latest resolved touch gesture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TouchMark {
    Tap,
    Hold,
    Swipe(SwipeDirection),
}

impl TouchMark {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Tap => "TAP",
            Self::Hold => "HOLD",
            Self::Swipe(SwipeDirection::Up) => "SWIPE UP",
            Self::Swipe(SwipeDirection::Down) => "SWIPE DOWN",
            Self::Swipe(SwipeDirection::Left) => "SWIPE LEFT",
            Self::Swipe(SwipeDirection::Right) => "SWIPE RIGHT",
            Self::Swipe(SwipeDirection::UpLeft) => "SWIPE UL",
            Self::Swipe(SwipeDirection::UpRight) => "SWIPE UR",
            Self::Swipe(SwipeDirection::DownLeft) => "SWIPE DL",
            Self::Swipe(SwipeDirection::DownRight) => "SWIPE DR",
        }
    }
}

/// A physical button gesture shown as a footer state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonMark {
    Click,
    DoubleClick,
    TripleClick,
    LongPress,
}

impl ButtonMark {
    pub const fn of(event: ButtonEvent) -> Self {
        match event {
            ButtonEvent::Click => Self::Click,
            ButtonEvent::DoubleClick => Self::DoubleClick,
            ButtonEvent::TripleClick => Self::TripleClick,
            ButtonEvent::LongPress => Self::LongPress,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Click => "BTN CLICK",
            Self::DoubleClick => "BTN 2X",
            Self::TripleClick => "BTN 3X",
            Self::LongPress => "BTN HOLD",
        }
    }
}

/// What a remote browser intent asked of the device, named in the transient slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoteMark {
    Page,
    Light,
    Audio,
    Play,
    Mute,
    Rec,
    Net,
    Reboot,
    Set,
}

impl RemoteMark {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Page => "PAGE",
            Self::Light => "LIGHT",
            Self::Audio => "AUDIO",
            Self::Play => "PLAY",
            Self::Mute => "MUTE",
            Self::Rec => "REC",
            Self::Net => "NET",
            Self::Reboot => "REBOOT",
            Self::Set => "SET",
        }
    }
}

/// The one latest input event occupying the footer's input slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputMark {
    Touch(TouchMark),
    Button(ButtonMark),
    Remote(RemoteMark),
}

impl InputMark {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Touch(mark) => mark.label(),
            Self::Button(mark) => mark.label(),
            Self::Remote(mark) => mark.label(),
        }
    }
}

/// The link phase class the footer marks and announces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkMark {
    Off,
    Joining,
    Up,
    Failed,
}

impl LinkMark {
    pub const fn of(phase: LinkPhase) -> Self {
        match phase {
            LinkPhase::Off => Self::Off,
            LinkPhase::Scanning | LinkPhase::Connecting => Self::Joining,
            LinkPhase::Connected => Self::Up,
            LinkPhase::Failed(_) => Self::Failed,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "NET OFF",
            Self::Joining => "NET JOIN",
            Self::Up => "NET UP",
            Self::Failed => "NET FAIL",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Timed<T> {
    mark: T,
    deadline: Option<u32>,
    alpha: u8,
}

impl<T> Timed<T> {
    fn new(mark: T) -> Self {
        Self {
            mark,
            deadline: None,
            alpha: u8::MAX,
        }
    }
}

/// A deadline is reached when it is behind `now` on the wrapping millisecond clock.
fn reached(now_ms: u32, deadline_ms: u32) -> bool {
    now_ms.wrapping_sub(deadline_ms) < 0x8000_0000
}

fn fade_alpha(remaining_ms: u32) -> u8 {
    let remaining = remaining_ms.min(LINGER_MS);
    (remaining * 255).div_ceil(LINGER_MS).min(255) as u8
}

fn advance<T: Copy>(slot: &mut Option<Timed<T>>, now_ms: u32) {
    let Some(mut timed) = *slot else {
        return;
    };
    let deadline = timed
        .deadline
        .unwrap_or_else(|| now_ms.wrapping_add(LINGER_MS));
    if reached(now_ms, deadline) {
        *slot = None;
        return;
    }
    timed.deadline = Some(deadline);
    timed.alpha = fade_alpha(deadline.wrapping_sub(now_ms));
    *slot = Some(timed);
}

/// The next fade refresh for a post, clamped to its final deadline.
fn fade_next(deadline: u32, now_ms: u32) -> u32 {
    let start = deadline.wrapping_sub(LINGER_MS);
    let elapsed = now_ms.wrapping_sub(start);
    let steps = elapsed / FADE_STEP_MS + 1;
    let next = start.wrapping_add(steps.wrapping_mul(FADE_STEP_MS));
    if next.wrapping_sub(deadline) < 0x8000_0000 {
        deadline
    } else {
        next
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StatusBand {
    input: Option<Timed<InputMark>>,
    link: Option<Timed<LinkMark>>,
    wall: Option<WallClock>,
    pending_wall: Option<TimeOfDay>,
    clock: Option<TimeOfDay>,
    mic_deadline: Option<u32>,
    speaker_deadline: Option<u32>,
}

impl StatusBand {
    pub fn mark_touch(&mut self, mark: TouchMark) {
        self.input = Some(Timed::new(InputMark::Touch(mark)));
    }

    pub fn mark_button(&mut self, mark: ButtonMark) {
        self.input = Some(Timed::new(InputMark::Button(mark)));
    }

    pub fn mark_remote(&mut self, mark: RemoteMark) {
        self.input = Some(Timed::new(InputMark::Remote(mark)));
    }

    pub fn mark_link(&mut self, mark: LinkMark) {
        self.link = Some(Timed::new(mark));
    }

    /// Queues a reported wall time; the next tick stamps it onto the millisecond clock.
    pub fn arm_wall(&mut self, time: TimeOfDay) {
        self.pending_wall = Some(time);
        self.clock = Some(time);
    }

    /// Installs a wall time already stamped at `now_ms` (the RTC path).
    pub fn set_wall(&mut self, now_ms: u32, time: TimeOfDay) {
        let wall = WallClock::new(now_ms, time);
        self.wall = Some(wall);
        self.pending_wall = None;
        self.clock = Some(wall.at(now_ms));
    }

    pub fn input(&self) -> Option<(InputMark, u8)> {
        self.input.map(|timed| (timed.mark, timed.alpha))
    }

    pub fn link(&self) -> Option<(LinkMark, u8)> {
        self.link.map(|timed| (timed.mark, timed.alpha))
    }

    pub fn clock(&self) -> Option<TimeOfDay> {
        self.clock
    }

    /// Records a microphone poll; the waveform stays live until [`WAVE_LIVE_MS`] later.
    pub fn note_mic(&mut self, now_ms: u32) {
        self.mic_deadline = Some(now_ms.wrapping_add(WAVE_LIVE_MS));
    }

    /// Records a speaker peak poll; the waveform stays live until [`WAVE_LIVE_MS`] later.
    pub fn note_speaker(&mut self, now_ms: u32) {
        self.speaker_deadline = Some(now_ms.wrapping_add(WAVE_LIVE_MS));
    }

    /// The output stopped: no new peaks are owed, so drop the live window immediately.
    pub fn clear_speaker(&mut self) {
        self.speaker_deadline = None;
    }

    pub fn mic_live(&self) -> bool {
        self.mic_deadline.is_some()
    }

    pub fn speaker_live(&self) -> bool {
        self.speaker_deadline.is_some()
    }

    pub fn tick(&mut self, now_ms: u32) {
        advance(&mut self.input, now_ms);
        advance(&mut self.link, now_ms);

        if self
            .mic_deadline
            .is_some_and(|deadline| reached(now_ms, deadline))
        {
            self.mic_deadline = None;
        }
        if self
            .speaker_deadline
            .is_some_and(|deadline| reached(now_ms, deadline))
        {
            self.speaker_deadline = None;
        }

        if let Some(time) = self.pending_wall.take() {
            self.wall = Some(WallClock::new(now_ms, time));
        }
        self.clock = self.wall.map(|wall| wall.at(now_ms));
    }

    /// The earliest deadline the footer needs a frame for, if any. A deadline that passed
    /// between the tick and the loop's park decision answers `now`, forcing one more frame.
    pub fn next_wake_ms(&self, now_ms: u32) -> Option<u32> {
        let mut earliest: Option<u32> = None;
        let mut due = false;
        let mut consider = |deadline: u32| {
            if reached(now_ms, deadline) {
                due = true;
                return;
            }
            if earliest
                .is_none_or(|current| deadline.wrapping_sub(now_ms) < current.wrapping_sub(now_ms))
            {
                earliest = Some(deadline);
            }
        };
        if let Some(timed) = self.input
            && let Some(deadline) = timed.deadline
        {
            consider(fade_next(deadline, now_ms));
        }
        if let Some(timed) = self.link
            && let Some(deadline) = timed.deadline
        {
            consider(fade_next(deadline, now_ms));
        }
        if let Some(deadline) = self.mic_deadline {
            consider(deadline);
        }
        if let Some(deadline) = self.speaker_deadline {
            consider(deadline);
        }
        if let Some(wall) = self.wall {
            consider(wall.next_minute_ms(now_ms));
        }
        if due { Some(now_ms) } else { earliest }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_and_link_news_fade_over_three_seconds_and_a_repeat_refreshes_the_timer() {
        let mut band = StatusBand::default();
        band.mark_touch(TouchMark::Tap);
        band.tick(1_000);
        assert_eq!(band.input(), Some((InputMark::Touch(TouchMark::Tap), 255)));
        assert_eq!(band.next_wake_ms(1_000), Some(1_050));

        band.tick(2_500);
        assert_eq!(band.input().map(|(_, alpha)| alpha), Some(128));
        band.tick(3_999);
        assert_eq!(band.input().map(|(_, alpha)| alpha), Some(1));
        assert_eq!(band.next_wake_ms(3_999), Some(4_000));

        band.mark_touch(TouchMark::Hold);
        band.tick(3_000);
        assert_eq!(band.input(), Some((InputMark::Touch(TouchMark::Hold), 255)));
        assert_eq!(band.next_wake_ms(3_000), Some(3_050));

        band.tick(6_000);
        assert_eq!(band.input(), None);
        assert_eq!(band.next_wake_ms(6_000), None);

        band.mark_link(LinkMark::Up);
        band.tick(10_000);
        assert_eq!(band.link(), Some((LinkMark::Up, 255)));
        assert_eq!(band.next_wake_ms(10_000), Some(10_050));
        band.tick(13_000);
        assert_eq!(band.link(), None);
    }

    #[test]
    fn a_remote_mark_overwrites_the_input_slot_and_shares_its_fade() {
        let mut band = StatusBand::default();
        band.mark_touch(TouchMark::Tap);
        band.tick(1_000);
        band.mark_remote(RemoteMark::Rec);
        band.tick(1_500);
        assert_eq!(
            band.input(),
            Some((InputMark::Remote(RemoteMark::Rec), 255))
        );
        assert_eq!(band.next_wake_ms(1_500), Some(1_550));
        band.tick(4_500);
        assert_eq!(band.input(), None);
        for (mark, label) in [
            (RemoteMark::Page, "PAGE"),
            (RemoteMark::Light, "LIGHT"),
            (RemoteMark::Audio, "AUDIO"),
            (RemoteMark::Play, "PLAY"),
            (RemoteMark::Mute, "MUTE"),
            (RemoteMark::Rec, "REC"),
            (RemoteMark::Net, "NET"),
            (RemoteMark::Reboot, "REBOOT"),
            (RemoteMark::Set, "SET"),
        ] {
            assert_eq!(mark.label(), label);
        }
    }

    #[test]
    fn a_button_gesture_posts_its_label() {
        for (event, label) in [
            (ButtonEvent::Click, "BTN CLICK"),
            (ButtonEvent::DoubleClick, "BTN 2X"),
            (ButtonEvent::TripleClick, "BTN 3X"),
            (ButtonEvent::LongPress, "BTN HOLD"),
        ] {
            let mark = ButtonMark::of(event);
            assert_eq!(mark.label(), label);
            let mut band = StatusBand::default();
            band.mark_button(mark);
            band.tick(1_000);
            assert_eq!(band.input(), Some((InputMark::Button(mark), 255)));
        }
    }

    #[test]
    fn a_deadline_reached_after_the_tick_asks_for_one_immediate_frame() {
        let mut band = StatusBand::default();
        band.set_wall(
            1_000,
            TimeOfDay {
                hour: 12,
                minute: 0,
                second: 0,
            },
        );
        band.mark_touch(TouchMark::Tap);
        band.tick(1_000);
        assert_eq!(band.next_wake_ms(3_999), Some(4_000));
        assert_eq!(
            band.next_wake_ms(4_000),
            Some(4_000),
            "a passed deadline outranks the clock's later minute boundary"
        );
        band.tick(4_000);
        assert_eq!(band.input(), None);
        assert_eq!(band.next_wake_ms(4_000), Some(61_000));
    }

    #[test]
    fn the_clock_is_hidden_until_reported_and_advances_across_midnight() {
        let mut band = StatusBand::default();
        band.tick(0);
        assert_eq!(band.clock(), None);
        assert_eq!(band.next_wake_ms(0), None);

        band.set_wall(
            1_000,
            TimeOfDay {
                hour: 23,
                minute: 59,
                second: 30,
            },
        );
        band.tick(1_000);
        assert_eq!(
            band.clock(),
            Some(TimeOfDay {
                hour: 23,
                minute: 59,
                second: 30
            })
        );
        assert_eq!(band.next_wake_ms(1_000), Some(31_000));
        band.tick(31_000);
        assert_eq!(
            band.clock(),
            Some(TimeOfDay {
                hour: 0,
                minute: 0,
                second: 0
            })
        );
        assert_eq!(band.next_wake_ms(31_000), Some(91_000));
    }

    #[test]
    fn an_armed_wall_time_is_stamped_on_the_next_tick() {
        let mut band = StatusBand::default();
        band.arm_wall(TimeOfDay {
            hour: 12,
            minute: 34,
            second: 50,
        });
        band.tick(1_000);
        assert_eq!(
            band.clock(),
            Some(TimeOfDay {
                hour: 12,
                minute: 34,
                second: 50
            })
        );
        assert_eq!(band.next_wake_ms(1_000), Some(11_000));
        band.tick(11_000);
        assert_eq!(
            band.clock(),
            Some(TimeOfDay {
                hour: 12,
                minute: 35,
                second: 0
            })
        );
    }

    #[test]
    fn waveform_liveness_expires_without_new_samples_and_clears_immediately_when_stopped() {
        let mut band = StatusBand::default();
        assert!(!band.mic_live() && !band.speaker_live());
        band.note_mic(1_000);
        band.note_speaker(1_000);
        assert!(band.mic_live() && band.speaker_live());
        assert_eq!(band.next_wake_ms(1_000), Some(1_500));
        band.tick(1_499);
        assert!(band.mic_live() && band.speaker_live());
        assert_eq!(band.next_wake_ms(1_499), Some(1_500));
        band.tick(1_500);
        assert!(!band.mic_live() && !band.speaker_live());
        assert_eq!(band.next_wake_ms(1_500), None);

        band.note_speaker(2_000);
        assert_eq!(band.next_wake_ms(2_000), Some(2_500));
        band.clear_speaker();
        assert!(!band.speaker_live());
        assert_eq!(band.next_wake_ms(2_000), None);
    }

    #[test]
    fn deadlines_compare_correctly_across_the_wrapping_clock() {
        let mut band = StatusBand::default();
        let start = u32::MAX - 1_000;
        band.mark_touch(TouchMark::Tap);
        band.tick(start);
        assert_eq!(
            band.next_wake_ms(start),
            Some(start.wrapping_add(FADE_STEP_MS))
        );
        let deadline = start.wrapping_add(LINGER_MS);
        band.tick(deadline - 1);
        assert_eq!(band.input().map(|(_, alpha)| alpha), Some(1));
        band.tick(deadline);
        assert_eq!(band.input(), None);
    }
}
