//! The Speaker page: the five playable tones, the mute latch, the output report and volume.

pub use crate::ui::panel::{GLYPH, TOUCH_MIN};
pub use crate::ui::text::{Fmt, format_u16};
pub use crate::ui::{Children, Column, Either, Layout, Row, Style, Text, Widget};

pub use crate::drivers::input::{GestureEvent, InputEvent};
pub use crate::drivers::playback::Sound;
pub use crate::shared::i18n::Msg;
pub use crate::shared::i18n::words::sound_label;
pub use crate::shared::intent::{BusinessIntent, InputIntent, PlaybackAction};
pub use crate::shared::model::{DeviceState, PlaybackPhase};
pub use crate::shared::page::{self, Body, Scroller, Title};
pub use crate::shared::snapshot::{FrameSnapshot, PageContext};
pub use crate::shared::ui::interaction::grip::Grip;
pub use crate::shared::ui::widgets::slider::pct_at;
pub use crate::shared::ui::widgets::{Chip, Slider};

pub use crate::shared::pages::layer::{
    LocalPage, PageDescriptor, REPAINT_FLOOR_MS, Repaint, ScrollPage, Service,
};

pub const COLUMNS: usize = 3;
pub const GAP: i16 = 6;
pub const BUTTON_H: i16 = page::TOUCH;
pub const LABEL_W: i16 = 6 * GLYPH as i16;
pub const VALUE_W: i16 = 4 * GLYPH as i16;

pub const fn button_width(width: i16) -> i16 {
    (width - GAP * (COLUMNS as i16 - 1)) / COLUMNS as i16
}

pub const fn slider_width(width: i16) -> i16 {
    width - LABEL_W - VALUE_W - 2 * GAP
}

/// The volume slider's tag, clear of the playable tone tags 1..5.
pub const VOLUME_TAG: u16 = 6;

/// The tag a playable tone answers on; zero means no playable sound (the bench sweep).
pub fn sound_tag(sound: Sound) -> u16 {
    Sound::CYCLE
        .iter()
        .position(|&candidate| candidate == sound)
        .map_or(0, |index| index as u16 + 1)
}

pub fn sound_from_tag(tag: u16) -> Option<Sound> {
    let index = usize::from(tag.checked_sub(1)?);
    Sound::CYCLE.get(index).copied()
}

pub fn tone(sound: Sound, current: Sound) -> impl Widget {
    page::sized(
        Chip::new(sound_label(sound))
            .height(BUTTON_H)
            .tag(sound_tag(sound))
            .selected(sound == current),
        button_width,
    )
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SpeakerBody {
    /// The finger working the volume slider.
    pub grip: Grip,
}

pub type SpeakerPage = ScrollPage<SpeakerBody, 1>;

impl Service for SpeakerBody {}

impl LocalPage for SpeakerBody {
    fn on_action(&mut self, tag: u16, _value: u16, state: &DeviceState) -> Option<BusinessIntent> {
        if sound_from_tag(tag).is_some() {
            self.grip.clear();
        }
        sound_from_tag(tag)
            .map(|sound| BusinessIntent::Playback(PlaybackAction::Play(sound)))
            .filter(|_| state.backed.playback)
    }

    fn on_input(
        &mut self,
        op: &InputIntent,
        state: &DeviceState,
        layout: &Layout,
    ) -> Option<BusinessIntent> {
        match op.event {
            InputEvent::Gesture(GestureEvent::LongPress { .. }) => Some(BusinessIntent::Playback(
                PlaybackAction::SetMuted(!state.playback.muted),
            )),
            InputEvent::Gesture(GestureEvent::Press { id, x, y }) => {
                if layout.at(i32::from(x), i32::from(y)) == Some(VOLUME_TAG) {
                    let track = layout.rect(VOLUME_TAG)?;
                    self.grip.press(id, VOLUME_TAG);
                    let pct = pct_at(track, i32::from(x));
                    Some(BusinessIntent::Playback(PlaybackAction::SetVolume(pct)))
                } else {
                    self.grip.clear();
                    None
                }
            }
            InputEvent::Gesture(GestureEvent::Drag { id, x, .. }) => {
                self.grip.held(id).filter(|&tag| tag == VOLUME_TAG)?;
                let pct = pct_at(layout.rect(VOLUME_TAG)?, i32::from(x));
                Some(BusinessIntent::Playback(PlaybackAction::SetVolume(pct)))
            }
            InputEvent::Gesture(
                GestureEvent::Tap { .. } | GestureEvent::Swipe { .. } | GestureEvent::Ghost,
            ) => {
                self.grip.clear();
                None
            }
            _ => None,
        }
    }

    fn on_leave(&mut self) {
        self.grip.clear();
    }

    fn root(ctx: &PageContext<'_>) -> impl Children {
        let snapshot = ctx.snapshot;
        let lang = snapshot.lang;
        let t = move |msg: Msg| msg.bytes(lang);
        let playback = snapshot.playback;
        let fault = playback.health.fault();
        let status = match (fault, playback.phase) {
            (Some(_), _) => t(Msg::NoOut),
            (None, PlaybackPhase::Idle) => t(Msg::Idle),
            (None, PlaybackPhase::Playing) => t(Msg::Playing),
        };
        Body((
            Title(t(Msg::SpeakerTitle)),
            Scroller::new(
                snapshot.pages.scroll.first(),
                (
                    Row::new(
                        Style::new().height(TOUCH_MIN as i16).gap(GAP).middle(),
                        (
                            Text::new(t(Msg::Volume), page::RUN),
                            Slider::new(playback.volume)
                                .width_from(slider_width)
                                .tag(VOLUME_TAG),
                            Text::new(percent(playback.volume), Style::new().nowrap()),
                        ),
                    ),
                    Row::new(
                        page::FIELD,
                        (Text::new(b"ST", page::RUN), Text::new(status, page::RUN)),
                    ),
                    Row::new(
                        page::FIELD,
                        (
                            Text::new(b"SRC", page::RUN),
                            Text::new(sound_label(playback.sound), page::RUN),
                        ),
                    ),
                    Row::new(
                        page::FIELD,
                        (
                            Text::new(b"PLY", page::RUN),
                            Text::new(format_u16(playback.plays), page::RUN),
                        ),
                    ),
                    Row::new(
                        page::FIELD,
                        (
                            Text::new(b"DRP", page::RUN),
                            Text::new(format_u16(playback.dropped), page::RUN),
                        ),
                    ),
                    Column::new(
                        Style::new().gap(GAP),
                        (
                            Row::new(
                                Style::new().gap(GAP),
                                (
                                    tone(Sound::CYCLE[0], playback.sound),
                                    tone(Sound::CYCLE[1], playback.sound),
                                    tone(Sound::CYCLE[2], playback.sound),
                                ),
                            ),
                            Row::new(
                                Style::new().gap(GAP),
                                (
                                    tone(Sound::CYCLE[3], playback.sound),
                                    tone(Sound::CYCLE[4], playback.sound),
                                ),
                            ),
                        ),
                    ),
                    Either::new(
                        fault.is_some(),
                        (
                            Text::new(t(Msg::TapRetry), Style::new().nowrap()),
                            fault.map(|reason| Text::new(reason.as_bytes(), Style::new().nowrap())),
                        ),
                        (
                            Text::new(t(Msg::TapPlay), Style::new().nowrap()),
                            Text::new(t(Msg::HoldMute), Style::new().nowrap()),
                        ),
                    ),
                ),
            ),
        ))
    }

    fn scroll_descriptor() -> PageDescriptor {
        PageDescriptor::scrolling(Self::view)
            .with_repaint_ms(REPAINT_FLOOR_MS)
            .with_repaints(Repaint::When(playback_moved))
    }
}

pub fn percent(pct: u8) -> Fmt<4> {
    let digits = format_u16(u16::from(pct));
    let mut buf = [0u8; 4];
    let len = digits.len();
    buf[..len].copy_from_slice(&digits);
    buf[len] = b'%';
    Fmt::from_run(&buf[..=len])
}

pub fn playback_moved(prev: &FrameSnapshot, next: &FrameSnapshot) -> bool {
    prev.page != next.page
        || prev.lang != next.lang
        || prev.theme != next.theme
        || prev.backed != next.backed
        || prev.playback != next.playback
}
