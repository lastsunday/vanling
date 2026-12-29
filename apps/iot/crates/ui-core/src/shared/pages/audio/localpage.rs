//! The Audio page: the live capture meter, the recorder control, and the saved clips.

pub use crate::drivers::audio::{dbfs, spl};
pub use crate::ui::panel::TOUCH_MIN;
pub use crate::ui::text::{Fmt, format_dba, format_i32, format_u16, write_u64};
pub use crate::ui::{Children, Column, Each, Either, Row, Style, Text, Widget};

pub use crate::shared::i18n::{Lang, Msg};
pub use crate::shared::intent::{AudioIntent, BusinessIntent, RecordingIntent};
pub use crate::shared::model::{AudioPhase, Backed, DeviceState, MAX_RECORDINGS};
pub use crate::shared::page::{self, Body, Caption, Scroller, Section, Title};
pub use crate::shared::snapshot::{AudioSnapshot, FrameSnapshot, PageContext};
pub use crate::shared::ui::foundation::state::State;
pub use crate::shared::ui::foundation::tag::Tag;
pub use crate::shared::ui::foundation::theme::ButtonKind;
pub use crate::shared::ui::widgets::{Button, Paint};

pub use super::sweep;
pub use crate::shared::pages::layer::{
    LocalPage, PageDescriptor, REPAINT_FLOOR_MS, Repaint, ScrollPage, Service,
};

pub const GAP: i16 = 6;
pub const BUTTON_W: i16 = 68;
pub const ROW_H: i16 = TOUCH_MIN as i16;
/// The sweep band: 90 px of plot around the midline plus the 12 px span row.
/// A 45 px half puts the 12 dB grid on 6 px rows and the 24 dB labels 12 px apart.
pub const METER_H: i16 = 102;

pub const fn label_width(width: i16) -> i16 {
    width - 2 * BUTTON_W - 2 * GAP
}

const _: () = assert!(label_width(page::CONTENT_W) > 0);

/// The recording-list controls: refresh, then one play/stop and one delete per slot.
pub const PLAY_BASE: u16 = 2;
pub const DELETE_BASE: u16 = PLAY_BASE + MAX_RECORDINGS as u16;
/// The one record/stop control beside the page title.
pub const RECORD_TAG: u16 = DELETE_BASE + MAX_RECORDINGS as u16;

const _: () = assert!(RECORD_TAG < 32);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum Action {
    Refresh = 1,
}

impl Action {
    pub const fn play(index: usize) -> u16 {
        PLAY_BASE + index as u16
    }

    pub const fn delete(index: usize) -> u16 {
        DELETE_BASE + index as u16
    }
}

impl Tag for Action {
    const ALL: &'static [Self] = &[Self::Refresh];

    fn tag(self) -> u16 {
        self as u16
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AudioBody;

pub type AudioPage = ScrollPage<AudioBody, 1>;

impl Service for AudioBody {}

impl LocalPage for AudioBody {
    fn on_action(&mut self, tag: u16, _value: u16, state: &DeviceState) -> Option<BusinessIntent> {
        if tag == RECORD_TAG {
            return record_action(state);
        }
        if !state.backed.recording {
            return None;
        }
        match tag {
            t if t == Action::Refresh.tag() => {
                Some(BusinessIntent::Recording(RecordingIntent::Refresh))
            }
            t if (PLAY_BASE..DELETE_BASE).contains(&t) => {
                if state.recording.active {
                    return None;
                }
                let index = usize::from(t - PLAY_BASE);
                let id = state.recording.items().get(index)?.id;
                let intent = if state.recording.playing == Some(id) {
                    RecordingIntent::StopPlay
                } else {
                    RecordingIntent::Play(id)
                };
                Some(BusinessIntent::Recording(intent))
            }
            t if (DELETE_BASE..DELETE_BASE + MAX_RECORDINGS as u16).contains(&t) => {
                let index = usize::from(t - DELETE_BASE);
                let id = state.recording.items().get(index)?.id;
                Some(BusinessIntent::Recording(RecordingIntent::Delete(id)))
            }
            _ => None,
        }
    }

    fn root(ctx: &PageContext<'_>) -> impl Children {
        let snapshot = ctx.snapshot;
        let lang = snapshot.lang;
        let offset = ctx.screen.spl_offset_db;
        let active = capture_active(snapshot);
        let audio_backed = snapshot.backed.audio;
        Body((
            header(
                &snapshot.audio,
                offset,
                lang,
                snapshot.backed,
                snapshot.recording.playing,
                active,
            ),
            Scroller::new(
                snapshot.pages.scroll.first(),
                (
                    audio_backed.then(|| audio_section(snapshot, offset, lang, active)),
                    recording_section(snapshot, lang),
                ),
            ),
        ))
    }

    fn scroll_descriptor() -> PageDescriptor {
        // A capture poll closes two envelope columns every 20 ms; at the default step the
        // sweep would hold the executor 40% of the wall time on the S3.
        PageDescriptor::scrolling(Self::view)
            .with_repaint_ms(REPAINT_FLOOR_MS * 2)
            .with_repaints(Repaint::When(audio_moved))
    }
}

pub fn record_action(state: &DeviceState) -> Option<BusinessIntent> {
    if state.backed.recording {
        if state.recording.active {
            Some(BusinessIntent::Recording(RecordingIntent::Stop))
        } else if state.recording.playing.is_some() {
            None
        } else {
            Some(BusinessIntent::Recording(RecordingIntent::Start))
        }
    } else if state.backed.audio {
        let intent = if state.audio.phase == AudioPhase::Recording {
            AudioIntent::Stop
        } else {
            AudioIntent::Start
        };
        Some(BusinessIntent::Audio(intent))
    } else {
        None
    }
}

pub fn capture_active(snapshot: &FrameSnapshot) -> bool {
    if snapshot.backed.recording {
        snapshot.recording.active
    } else {
        snapshot.backed.audio && snapshot.audio.phase == AudioPhase::Recording
    }
}

pub fn header(
    audio: &AudioSnapshot,
    offset: i16,
    lang: Lang,
    backed: Backed,
    playing: Option<u8>,
    active: bool,
) -> impl Children {
    let t = move |msg: Msg| msg.bytes(lang);
    let label = if active {
        t(Msg::Stopped)
    } else {
        t(Msg::Recording)
    };
    let enabled = backed.audio || backed.recording;
    let locked = backed.recording && !active && playing.is_some();
    let kind = if active {
        ButtonKind::Outlined
    } else {
        ButtonKind::Filled
    };
    page::Fit(Row::new(
        Style::new().between().middle(),
        (
            Title(t(Msg::AudioTitle)),
            Row::new(
                Style::new().gap(GAP).middle(),
                (
                    backed.audio.then(|| {
                        Text::new(
                            format_dba(spl(dbfs(audio.dba_lsb), offset)),
                            Style::new().nowrap(),
                        )
                    }),
                    Button::new(label)
                        .kind(kind)
                        .width(BUTTON_W)
                        .tag(RECORD_TAG)
                        .state(State::NONE.then(State::DISABLED, !enabled || locked)),
                ),
            ),
        ),
    ))
}

pub fn audio_section(
    snapshot: &FrameSnapshot,
    offset: i16,
    lang: Lang,
    active: bool,
) -> impl Children {
    let audio = &snapshot.audio;
    let backed = snapshot.backed;
    let playing = snapshot.recording.playing;
    (
        levels(audio, offset),
        status_rows(audio, lang, backed, playing, active),
        envelope_rows(audio, lang),
        outcome(audio, lang, active),
    )
}

pub fn levels(audio: &AudioSnapshot, offset: i16) -> impl Children {
    (
        level(b"PK", dbfs(audio.envelope.loudest()), offset),
        level(b"RMS", dbfs(audio.envelope.loudest_rms()), offset),
    )
}

pub fn status_rows(
    audio: &AudioSnapshot,
    lang: Lang,
    backed: Backed,
    playing: Option<u8>,
    active: bool,
) -> impl Children {
    let t = move |msg: Msg| msg.bytes(lang);
    let fault = audio.health.fault();
    let status = if fault.is_some() {
        t(Msg::NoIn)
    } else if active {
        t(Msg::Recording)
    } else if backed.recording && playing.is_some() {
        t(Msg::Playing)
    } else if backed.recording {
        t(Msg::Idle)
    } else {
        match audio.phase {
            AudioPhase::Idle => t(Msg::Idle),
            AudioPhase::Recording => t(Msg::Recording),
            AudioPhase::Stopped => t(Msg::Stopped),
        }
    };
    Row::new(
        Style::new().gap(12),
        (
            Row::new(
                page::FIELD,
                (Text::new(b"ST", page::RUN), Text::new(status, page::RUN)),
            ),
            Row::new(
                page::FIELD,
                (
                    Text::new(b"MS", page::RUN),
                    Text::new(
                        format_i32(i32::try_from(audio.elapsed_ms).unwrap_or(i32::MAX)),
                        page::RUN,
                    ),
                ),
            ),
        ),
    )
}

pub fn envelope_rows(audio: &AudioSnapshot, lang: Lang) -> impl Children {
    let t = move |msg: Msg| msg.bytes(lang);
    Row::new(
        Style::new().gap(12),
        (
            Column::new(
                Style::new(),
                (
                    Row::new(
                        page::FIELD,
                        (
                            Text::new(b"COL", page::RUN),
                            Text::new(format_u16(u16::from(audio.envelope.committed())), page::RUN),
                        ),
                    ),
                    Row::new(
                        page::FIELD,
                        (
                            Text::new(b"RST", page::RUN),
                            Text::new(format_u16(audio.restarts), page::RUN),
                        ),
                    ),
                ),
            ),
            audio
                .envelope
                .clipped()
                .then(|| Text::new(t(Msg::Clip), Style::new().nowrap())),
        ),
    )
}

pub fn outcome(audio: &AudioSnapshot, lang: Lang, active: bool) -> impl Children {
    let t = move |msg: Msg| msg.bytes(lang);
    let fault = audio.health.fault();
    // Paint is 'static: capture the sweep columns, not the whole ~1.8 KiB snapshot.
    let peaks = audio.envelope.weighted_released_peaks();
    let levels = audio.envelope.weighted_rms_columns();
    let clip_age = audio.envelope.clipped_age();
    Either::new(
        fault.is_some(),
        (
            fault.map(|reason| Text::new(reason.as_bytes(), Style::new().nowrap())),
            Text::new(t(Msg::TapRetry), Style::new().nowrap()),
        ),
        (
            Paint::new(
                Style::new()
                    .width_len(crate::shared::page::FILL)
                    .height(METER_H),
                move |canvas, rect, screen| {
                    sweep::draw(canvas, rect, &peaks, &levels, clip_age, screen.probe);
                },
            ),
            (!active).then(|| Caption::new(t(Msg::TapToRec))),
        ),
    )
}

pub fn recording_section(snapshot: &FrameSnapshot, lang: Lang) -> impl Children {
    let t = move |msg: Msg| msg.bytes(lang);
    let recording = &snapshot.recording;
    let backed = snapshot.backed.recording;
    let active = recording.active;
    let playing = recording.playing;
    let items = recording.items();
    (
        Section::new(t(Msg::PageRecordings)),
        Row::new(
            Style::new().width_len(crate::shared::page::FILL),
            (Button::new(t(Msg::Refresh))
                .kind(ButtonKind::Outlined)
                .width(BUTTON_W)
                .tag(Action::Refresh.tag())
                .state(State::NONE.then(State::DISABLED, !backed)),),
        ),
        (!backed).then(|| Caption::new(t(Msg::RecordingsNoStore))),
        (backed && items.is_empty()).then(|| Caption::new(t(Msg::RecordingsEmpty))),
        (backed && active && !items.is_empty()).then(|| Caption::new(t(Msg::RecordingsLocked))),
        Each::new(
            items.iter().copied().enumerate(),
            move |(index, item): (usize, crate::shared::model::RecordingSummary)| {
                let is_playing = playing == Some(item.id);
                let play_label = if is_playing {
                    t(Msg::Stopped)
                } else {
                    t(Msg::Playing)
                };
                let font = Style::new().font_size(crate::ui::Length::Px(12));
                Row::new(
                    Style::new()
                        .width_len(crate::shared::page::FILL)
                        .height(ROW_H)
                        .gap(GAP)
                        .middle(),
                    (
                        page::sized(
                            Column::new(
                                Style::new().gap(2),
                                (
                                    Row::new(
                                        Style::new().gap(4).nowrap(),
                                        (
                                            Text::new(t(Msg::Recording), font),
                                            Text::new(format_u16(u16::from(item.id)), font),
                                        ),
                                    ),
                                    Row::new(
                                        Style::new().gap(4).nowrap(),
                                        (
                                            Text::new(clock(item.ms), page::RUN),
                                            Text::new(b"~", page::RUN),
                                            Text::new(kib(item.bytes), page::RUN),
                                        ),
                                    ),
                                ),
                            ),
                            label_width,
                        ),
                        Button::new(play_label)
                            .width(BUTTON_W)
                            .tag(Action::play(index))
                            .state(State::NONE.then(State::DISABLED, active)),
                        Button::new(t(Msg::Delete))
                            .kind(ButtonKind::Outlined)
                            .width(BUTTON_W)
                            .tag(Action::delete(index)),
                    ),
                )
            },
        ),
    )
}

/// One level row: the decibels and the sound pressure they mean.
pub fn level(label: &'static [u8], decibels: i16, offset: i16) -> impl Widget {
    Row::new(
        Style::new().gap(4),
        (
            Text::new(label, page::RUN),
            Text::new(format_i32(i32::from(decibels)), page::RUN),
            Text::new(b"DBFS", page::RUN),
            Text::new(format_i32(i32::from(spl(decibels, offset))), page::RUN),
            Text::new(b"SPL", page::RUN),
        ),
    )
}

/// `M:SS` or `H:MM:SS`, as the browser prints a clip.
pub fn clock(ms: u32) -> Fmt<10> {
    let total = ms / 1_000;
    let (hours, minutes, seconds) = (total / 3_600, (total / 60) % 60, total % 60);
    let mut buf = [0u8; 10];
    let mut n = 0;
    if hours > 0 {
        n = write_u64(u64::from(hours), &mut buf, n);
        buf[n] = b':';
        n += 1;
        buf[n] = b'0' + (minutes / 10) as u8;
        buf[n + 1] = b'0' + (minutes % 10) as u8;
        n += 2;
    } else {
        n = write_u64(u64::from(minutes), &mut buf, n);
    }
    buf[n] = b':';
    buf[n + 1] = b'0' + (seconds / 10) as u8;
    buf[n + 2] = b'0' + (seconds % 10) as u8;
    Fmt::from_run(&buf[..n + 3])
}

/// The clip size in binary kilobytes, one decimal until it reaches one mebibyte.
pub fn kib(bytes: u32) -> Fmt<12> {
    if bytes < 1_024 {
        let mut buf = [0u8; 12];
        let n = write_u64(u64::from(bytes), &mut buf, 0);
        buf[n..n + 2].copy_from_slice(b" B");
        return Fmt::from_run(&buf[..n + 2]);
    }
    if bytes < 1_024 * 1_024 {
        let tenths = bytes as u64 * 10 / 1_024;
        let mut buf = [0u8; 12];
        let n = write_u64(tenths / 10, &mut buf, 0);
        buf[n] = b'.';
        buf[n + 1] = b'0' + (tenths % 10) as u8;
        buf[n + 2..n + 5].copy_from_slice(b" KB");
        return Fmt::from_run(&buf[..n + 5]);
    }
    let tenths = bytes as u64 * 10 / (1_024 * 1_024);
    let mut buf = [0u8; 12];
    let n = write_u64(tenths / 10, &mut buf, 0);
    buf[n] = b'.';
    buf[n + 1] = b'0' + (tenths % 10) as u8;
    buf[n + 2..n + 5].copy_from_slice(b" MB");
    Fmt::from_run(&buf[..n + 5])
}

pub fn audio_moved(prev: &FrameSnapshot, next: &FrameSnapshot) -> bool {
    prev.page != next.page
        || prev.lang != next.lang
        || prev.theme != next.theme
        || prev.backed != next.backed
        || prev.audio.phase != next.audio.phase
        || prev.audio.envelope != next.audio.envelope
        || prev.audio.restarts != next.audio.restarts
        || prev.audio.dba_lsb != next.audio.dba_lsb
        || prev.audio.health != next.audio.health
        || prev.recording != next.recording
}
