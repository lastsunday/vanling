//! The System page: fixed device facts, chip diagnostics, the CA's names and fingerprint, the
//! API endpoints, and the two actions that ask first.

pub use crate::diagnostics::{ChipRevision, ResetReason, StackPeak};
pub use crate::drivers::credentials::CertNames;
pub use crate::drivers::network::LinkStatus;
pub use crate::provision::{MAC_TEXT_BYTES, mac_text};
pub use crate::ui::panel::{LINE, TOUCH_MIN};
pub use crate::ui::text::{Fmt, format_ipv4, format_tenths, format_u16, format_u32, write_u64};
pub use crate::ui::{Canvas, Children, Each, Either, Rect, Row, Style, Text, Widget, Wrap};

pub use crate::shared::i18n::{Lang, Msg};
pub use crate::shared::intent::{
    BusinessIntent, CertificateIntent, GestureIntent, Key, SystemIntent,
};
pub use crate::shared::model::{
    CertificateState, DeviceFacts, DiagnosticsState, LogConfig, ServerState,
};
pub use crate::shared::model::{DeviceState, fingerprint_text};
pub use crate::shared::page::{self, Body, Caption, Fit, Scroller, Section, Title, theme};
pub use crate::shared::snapshot::{
    FrameSnapshot, LOG_INPUT_BYTES, NAMES_BYTES, PageContext, PageSnapshot, SystemSnapshot,
};
pub use crate::shared::ui::foundation::tag::Tag;
pub use crate::shared::ui::foundation::theme::{ButtonKind, CORNER, Theme};
pub use crate::shared::ui::interaction::controller::{Controller, EventResult};
pub use crate::shared::ui::widgets::keyboard::{self, Field};
pub use crate::shared::ui::widgets::{
    Button, Dialog, Paint, Switch, TextField, ToggleGroup, dialog,
};

pub use crate::shared::pages::layer::{LocalPage, PageDescriptor, Repaint, ScrollPage, Service};

pub const GAP: i16 = 6;
pub const ROW_H: i16 = 14;
pub const DEVICE_ROWS: i16 = 25;
pub const CERT_ROWS: i16 = 3;
pub const API_ROWS: i16 = 5;
pub const NAMES_H: i16 = TOUCH_MIN as i16;
pub const FINGERPRINT_HALF: usize = 48;

const LOG_FLUSH_PRESETS: [LogPreset; 6] = [
    LogPreset {
        label: b"5",
        value: 5,
    },
    LogPreset {
        label: b"10",
        value: 10,
    },
    LogPreset {
        label: b"30",
        value: 30,
    },
    LogPreset {
        label: b"60",
        value: 60,
    },
    LogPreset {
        label: b"300",
        value: 300,
    },
    LogPreset {
        label: b"600",
        value: 600,
    },
];
const LOG_SEGMENT_PRESETS: [LogPreset; 7] = [
    LogPreset {
        label: b"64",
        value: 64 * 1024,
    },
    LogPreset {
        label: b"128",
        value: 128 * 1024,
    },
    LogPreset {
        label: b"256",
        value: 256 * 1024,
    },
    LogPreset {
        label: b"512",
        value: 512 * 1024,
    },
    LogPreset {
        label: b"1024",
        value: 1024 * 1024,
    },
    LogPreset {
        label: b"2048",
        value: 2048 * 1024,
    },
    LogPreset {
        label: b"4096",
        value: 4096 * 1024,
    },
];
const LOG_TOTAL_PRESETS: [LogPreset; 7] = [
    LogPreset {
        label: b"256",
        value: 256 * 1024,
    },
    LogPreset {
        label: b"512",
        value: 512 * 1024,
    },
    LogPreset {
        label: b"1024",
        value: 1024 * 1024,
    },
    LogPreset {
        label: b"2048",
        value: 2048 * 1024,
    },
    LogPreset {
        label: b"4096",
        value: 4096 * 1024,
    },
    LogPreset {
        label: b"8192",
        value: 8192 * 1024,
    },
    LogPreset {
        label: b"16384",
        value: 16384 * 1024,
    },
];
const LOG_RETENTION_PRESETS: [LogPreset; 5] = [
    LogPreset {
        label: b"1",
        value: 1,
    },
    LogPreset {
        label: b"7",
        value: 7,
    },
    LogPreset {
        label: b"30",
        value: 30,
    },
    LogPreset {
        label: b"90",
        value: 90,
    },
    LogPreset {
        label: b"365",
        value: 365,
    },
];

pub const LOG_ROWS: i16 = 5;
pub const LOG_SUMMARY_H: i16 = LOG_ROWS * ROW_H;
pub const LOG_PRESET_W: i16 = 56;
pub const LOG_PRESET_BASE: u16 = 300;
pub const LOG_PRESET_STRIDE: u16 = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LogPreset {
    pub label: &'static [u8],
    pub value: u32,
}

pub const fn button_width(width: i16) -> i16 {
    (width - GAP) / 2
}

const _: () = assert!(button_width(page::CONTENT_W) > 0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum LogField {
    Flush = 0,
    Segment,
    Total,
    Retention,
}

impl LogField {
    pub const ALL: [Self; 4] = [Self::Flush, Self::Segment, Self::Total, Self::Retention];

    pub const fn index(self) -> u8 {
        self as u8
    }

    pub const fn from_index(index: u8) -> Option<Self> {
        match index {
            0 => Some(Self::Flush),
            1 => Some(Self::Segment),
            2 => Some(Self::Total),
            3 => Some(Self::Retention),
            _ => None,
        }
    }

    pub const fn action(self) -> Action {
        match self {
            Self::Flush => Action::LogFieldFlush,
            Self::Segment => Action::LogFieldSegment,
            Self::Total => Action::LogFieldTotal,
            Self::Retention => Action::LogFieldRetention,
        }
    }

    pub const fn label(self) -> Msg {
        match self {
            Self::Flush => Msg::LogFlush,
            Self::Segment => Msg::LogSegment,
            Self::Total => Msg::LogTotal,
            Self::Retention => Msg::LogRetention,
        }
    }

    pub const fn presets(self) -> &'static [LogPreset] {
        match self {
            Self::Flush => &LOG_FLUSH_PRESETS,
            Self::Segment => &LOG_SEGMENT_PRESETS,
            Self::Total => &LOG_TOTAL_PRESETS,
            Self::Retention => &LOG_RETENTION_PRESETS,
        }
    }

    pub const fn value(self, config: LogConfig) -> u32 {
        match self {
            Self::Flush => config.flush_interval_secs as u32,
            Self::Segment => config.segment_bytes,
            Self::Total => config.total_bytes,
            Self::Retention => config.retention_days as u32,
        }
    }

    pub fn set(self, config: &mut LogConfig, value: u32) -> bool {
        match self {
            Self::Flush => match u16::try_from(value) {
                Ok(value) => {
                    config.flush_interval_secs = value;
                    true
                }
                Err(_) => false,
            },
            Self::Segment => {
                config.segment_bytes = value;
                true
            }
            Self::Total => {
                config.total_bytes = value;
                true
            }
            Self::Retention => match u16::try_from(value) {
                Ok(value) => {
                    config.retention_days = value;
                    true
                }
                Err(_) => false,
            },
        }
    }

    /// Custom input is in the same unit the label shows: seconds, KiB, KiB, days.
    pub fn parse(self, bytes: &[u8]) -> Option<u32> {
        let value = parse_uint(bytes)?;
        match self {
            Self::Flush | Self::Retention => u16::try_from(value).ok().map(u32::from),
            Self::Segment | Self::Total => value.checked_mul(1024),
        }
    }
}

fn parse_uint(bytes: &[u8]) -> Option<u32> {
    if bytes.is_empty() {
        return None;
    }
    let mut value = 0u32;
    for &byte in bytes {
        if !byte.is_ascii_digit() {
            return None;
        }
        value = value.checked_mul(10)?.checked_add(u32::from(byte - b'0'))?;
    }
    Some(value)
}

pub const fn log_preset_tag(field: LogField, row: u8) -> u16 {
    LOG_PRESET_BASE + field.index() as u16 * LOG_PRESET_STRIDE + row as u16
}

pub fn log_preset_at(tag: u16) -> Option<(LogField, u8)> {
    let offset = tag.checked_sub(LOG_PRESET_BASE)?;
    if offset >= LOG_PRESET_STRIDE * LogField::ALL.len() as u16 {
        return None;
    }
    let field = LogField::from_index((offset / LOG_PRESET_STRIDE) as u8)?;
    let row = (offset % LOG_PRESET_STRIDE) as u8;
    (usize::from(row) < field.presets().len()).then_some((field, row))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum Action {
    Reboot = 1,
    DialogCard,
    Field,
    SaveNames,
    Regenerate,
    LogSummary,
    LogEdit,
    LogCancel,
    LogSave,
    LogToggle,
    LogFieldFlush,
    LogFieldSegment,
    LogFieldTotal,
    LogFieldRetention,
    LogInput,
}

impl Tag for Action {
    const ALL: &'static [Self] = &[
        Self::Reboot,
        Self::DialogCard,
        Self::Field,
        Self::SaveNames,
        Self::Regenerate,
        Self::LogSummary,
        Self::LogEdit,
        Self::LogCancel,
        Self::LogSave,
        Self::LogToggle,
        Self::LogFieldFlush,
        Self::LogFieldSegment,
        Self::LogFieldTotal,
        Self::LogFieldRetention,
        Self::LogInput,
    ];

    fn tag(self) -> u16 {
        self as u16
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemBody {
    pub field: Field<NAMES_BYTES>,
    pub seeded: bool,
    pub invalid: bool,
    pub confirm: bool,
    pub regen: bool,
    pub log_draft: Option<LogConfig>,
    pub log_field: Option<u8>,
    pub log_confirm: bool,
    pub log_invalid: bool,
    pub log_input: Field<LOG_INPUT_BYTES>,
}

impl Default for SystemBody {
    fn default() -> Self {
        Self {
            field: Field::new(Action::Field.tag()),
            seeded: false,
            invalid: false,
            confirm: false,
            regen: false,
            log_draft: None,
            log_field: None,
            log_confirm: false,
            log_invalid: false,
            log_input: Field::new(Action::LogInput.tag()),
        }
    }
}

pub type SystemPage = ScrollPage<SystemBody, 1>;

impl Service for SystemBody {}

impl SystemBody {
    pub fn seed(&mut self, state: &DeviceState) {
        let mut buf = [0u8; NAMES_BYTES];
        let names = names_text(state.certificate.names, &mut buf);
        self.field.set(names);
        self.seeded = true;
    }

    pub fn save(&mut self, state: &DeviceState) -> Option<BusinessIntent> {
        if !self.seeded {
            self.seed(state);
        }
        self.invalid = false;
        let text = self.field.text();
        let Ok(text) = core::str::from_utf8(text.as_bytes()) else {
            self.invalid = true;
            return None;
        };
        let mut names = CertNames::EMPTY;
        if names.set_from_text(text).is_err() {
            self.invalid = true;
            return None;
        }
        let mut buf = [0u8; NAMES_BYTES];
        let normalized = names_text(names, &mut buf);
        self.field.set(normalized);
        self.seeded = true;
        Some(BusinessIntent::Certificate(CertificateIntent::SetNames(
            names,
        )))
    }

    fn open_log_input(&mut self, field: LogField) {
        let Some(draft) = self.log_draft else {
            return;
        };
        self.log_field = Some(field.index());
        self.log_confirm = false;
        self.log_invalid = false;
        let value = log_value(field, draft);
        self.log_input.set(&value);
        self.log_input
            .text_mut()
            .set_layer(crate::shared::intent::Layer::Digits);
        self.log_input.set_focused(true);
    }

    fn close_log_input(&mut self) {
        self.log_input.blur();
        self.log_input.set(b"");
        self.log_field = None;
    }

    fn apply_log_preset(&mut self, field: LogField, row: u8) {
        let Some(preset) = field.presets().get(usize::from(row)).copied() else {
            return;
        };
        if let Some(draft) = self.log_draft.as_mut() {
            field.set(draft, preset.value);
            self.log_invalid = draft.validate().is_err();
            self.log_confirm = false;
        }
    }
}

struct LogInputController<'a> {
    input: &'a mut Field<LOG_INPUT_BYTES>,
    draft: &'a mut Option<LogConfig>,
    field: &'a mut Option<u8>,
    invalid: &'a mut bool,
}

impl LogInputController<'_> {
    fn commit(&mut self) {
        let Some(field) = self.field.and_then(LogField::from_index) else {
            self.close();
            return;
        };
        let parsed = field.parse(self.input.text().as_bytes());
        let draft = *self.draft;
        self.close();
        let (Some(value), Some(mut next)) = (parsed, draft) else {
            *self.invalid = true;
            return;
        };
        if !field.set(&mut next, value) {
            *self.invalid = true;
            return;
        }
        *self.draft = Some(next);
        *self.invalid = next.validate().is_err();
    }

    fn close(&mut self) {
        self.input.blur();
        self.input.set(b"");
        *self.field = None;
    }
}

impl Controller for LogInputController<'_> {
    fn handle_event(&mut self, intent: &GestureIntent) -> EventResult {
        if let GestureIntent::Key { tag, key, .. } = *intent
            && tag == keyboard::TAG
        {
            if !self.input.focused() {
                return EventResult::Ignored;
            }
            let text = self.input.text();
            if matches!(key, Key::Cancel | Key::Connect)
                && text.selection().is_none()
                && !text.composing()
            {
                self.commit();
                return EventResult::Handled;
            }
            let before = text;
            let result = self.input.handle_event(intent);
            if self.input.text().as_bytes() != before.as_bytes() {
                *self.invalid = false;
            }
            return result;
        }
        self.input.handle_event(intent)
    }

    fn reset(&mut self) {
        self.input.reset();
        *self.field = None;
        *self.invalid = false;
    }
}

impl LocalPage for SystemBody {
    fn controllers(&mut self) -> impl Controller + '_ {
        (
            &mut self.field,
            LogInputController {
                input: &mut self.log_input,
                draft: &mut self.log_draft,
                field: &mut self.log_field,
                invalid: &mut self.log_invalid,
            },
        )
    }

    fn on_action(&mut self, tag: u16, _value: u16, state: &DeviceState) -> Option<BusinessIntent> {
        if tag == dialog::OK {
            if self.regen {
                self.regen = false;
                return Some(BusinessIntent::Certificate(CertificateIntent::Regenerate));
            }
            if self.confirm {
                self.confirm = false;
                return Some(BusinessIntent::System(SystemIntent::Reboot));
            }
            if self.log_confirm {
                self.log_confirm = false;
                if let Some(draft) = self.log_draft {
                    if let Ok(config) = draft.validate() {
                        self.log_draft = None;
                        self.close_log_input();
                        self.log_invalid = false;
                        return Some(BusinessIntent::System(SystemIntent::SetLogConfig(config)));
                    }
                    self.log_invalid = true;
                }
                return None;
            }
            return None;
        }
        if tag == dialog::CANCEL {
            self.confirm = false;
            self.regen = false;
            self.log_confirm = false;
            return None;
        }
        if let Some((field, row)) = log_preset_at(tag) {
            self.apply_log_preset(field, row);
            return None;
        }
        match Action::from_tag(tag)? {
            Action::Reboot => {
                self.confirm = true;
                self.regen = false;
                self.log_confirm = false;
                None
            }
            Action::Regenerate => {
                self.regen = true;
                self.confirm = false;
                self.log_confirm = false;
                None
            }
            Action::Field => {
                if !self.field.focused() {
                    if !self.seeded {
                        self.seed(state);
                    }
                    self.invalid = false;
                    self.field.toggle();
                }
                None
            }
            Action::SaveNames => self.save(state),
            Action::DialogCard | Action::LogSummary => None,
            Action::LogEdit => {
                self.log_draft = Some(state.log_config);
                self.log_confirm = false;
                self.log_invalid = state.log_config.validate().is_err();
                self.close_log_input();
                None
            }
            Action::LogCancel => {
                self.close_log_input();
                self.log_draft = None;
                self.log_confirm = false;
                self.log_invalid = false;
                None
            }
            Action::LogSave => {
                if let Some(draft) = self.log_draft {
                    if draft.validate().is_err() {
                        self.log_invalid = true;
                    } else {
                        self.log_invalid = false;
                        self.log_confirm = true;
                        self.confirm = false;
                        self.regen = false;
                    }
                }
                None
            }
            Action::LogToggle => {
                if let Some(draft) = self.log_draft.as_mut() {
                    draft.enabled = !draft.enabled;
                    self.log_invalid = draft.validate().is_err();
                    self.log_confirm = false;
                }
                None
            }
            Action::LogFieldFlush => {
                self.open_log_input(LogField::Flush);
                None
            }
            Action::LogFieldSegment => {
                self.open_log_input(LogField::Segment);
                None
            }
            Action::LogFieldTotal => {
                self.open_log_input(LogField::Total);
                None
            }
            Action::LogFieldRetention => {
                self.open_log_input(LogField::Retention);
                None
            }
            Action::LogInput => None,
        }
    }

    fn on_leave(&mut self) {
        self.field.blur();
        self.field.set(b"");
        self.seeded = false;
        self.invalid = false;
        self.confirm = false;
        self.regen = false;
        self.close_log_input();
        self.log_draft = None;
        self.log_confirm = false;
        self.log_invalid = false;
    }

    fn publish(&self, pages: &mut PageSnapshot) {
        pages.system_page = SystemSnapshot {
            focused: self.field.focused(),
            text: self.field.text(),
            seeded: self.seeded,
            invalid: self.invalid,
            confirm: self.confirm,
            regen: self.regen,
            log_editing: self.log_draft.is_some(),
            log_draft: self.log_draft,
            log_field: self.log_field,
            log_confirm: self.log_confirm,
            log_invalid: self.log_invalid,
            log_focused: self.log_input.focused(),
            log_text: self.log_input.text(),
        };
    }

    fn focus(snapshot: &FrameSnapshot) -> u16 {
        if snapshot.pages.system_page.focused {
            Action::Field.tag()
        } else if snapshot.pages.system_page.log_focused {
            Action::LogInput.tag()
        } else {
            0
        }
    }

    fn root(ctx: &PageContext<'_>) -> impl Children {
        let snapshot = ctx.snapshot;
        let lang = snapshot.lang;
        let t = move |msg: Msg| msg.bytes(lang);
        let w = &snapshot.pages.system_page;
        let dialog_open = w.confirm || w.regen || w.log_confirm;
        let (title, body, ok) = if w.log_confirm {
            (
                Msg::LogConfirmTitle.bytes(lang),
                t(Msg::LogConfirmBody),
                t(Msg::Save),
            )
        } else if w.regen {
            (
                t(Msg::RegenerateTitle),
                t(Msg::RegenerateBody),
                t(Msg::Regenerate),
            )
        } else {
            (t(Msg::RebootTitle), t(Msg::RebootBody), t(Msg::Reboot))
        };
        Either::new(
            w.log_focused,
            log_editor(w, lang),
            Either::new(
                !w.focused,
                Body((
                    Fit(Row::new(
                        Style::new().between().middle(),
                        (
                            Title(t(Msg::SystemTitle)),
                            page::sized(
                                Button::new(t(Msg::Reboot))
                                    .kind(ButtonKind::Outlined)
                                    .tag(Action::Reboot.tag()),
                                |width| button_width(width) / 2,
                            ),
                        ),
                    )),
                    Scroller::new(
                        snapshot.pages.scroll.first(),
                        (
                            Section::new(t(Msg::SectionDevice)),
                            device_paint(snapshot, lang),
                            snapshot.backed.files.then(|| {
                                (
                                    Section::new(t(Msg::SectionStorage)),
                                    storage_paint(snapshot, lang),
                                )
                            }),
                            Section::new(t(Msg::SectionLogs)),
                            Either::new(
                                w.log_editing,
                                log_edit_section(snapshot, lang),
                                log_summary(snapshot, lang),
                            ),
                            Section::new(t(Msg::SectionCertificate)),
                            certificate_paint(snapshot, lang),
                            Caption::new(t(Msg::CertNames)),
                            Caption::new(t(Msg::CertNamesHint)),
                            names_field(snapshot, w),
                            Row::new(
                                Style::new().width_len(crate::shared::page::FILL).gap(GAP),
                                (
                                    page::sized(
                                        Button::new(t(Msg::SaveNames)).tag(Action::SaveNames.tag()),
                                        button_width,
                                    ),
                                    page::sized(
                                        Button::new(t(Msg::Regenerate))
                                            .kind(ButtonKind::Outlined)
                                            .tag(Action::Regenerate.tag()),
                                        button_width,
                                    ),
                                ),
                            ),
                            w.invalid.then(|| Caption::new(t(Msg::CertNamesInvalid))),
                            Section::new(t(Msg::SectionApi)),
                            api_paint(snapshot),
                            Caption::new(t(Msg::ApiHint)),
                        ),
                    ),
                    Dialog::new(title, body, ok, t(Msg::Cancel))
                        .open(dialog_open)
                        .tag(Action::DialogCard.tag()),
                )),
                editor(w, lang),
            ),
        )
    }

    fn scroll_descriptor() -> PageDescriptor {
        PageDescriptor::scrolling(Self::view).with_repaints(Repaint::When(system_moved))
    }
}

pub fn editor(w: &SystemSnapshot, lang: Lang) -> impl Children {
    let t = move |msg: Msg| msg.bytes(lang);
    let hint = if w.invalid {
        t(Msg::CertNamesInvalid)
    } else {
        t(Msg::CertNames)
    };
    keyboard::Editor::new(
        Fit(TextField::new(w.text.as_bytes())
            .tag(Action::Field.tag())
            .caret(w.text.cursor())
            .hint(hint)
            .invalid(w.invalid)),
        w.text,
    )
}

pub fn device_paint(snapshot: &FrameSnapshot, lang: Lang) -> impl Children {
    let theme = theme(snapshot);
    let device = snapshot.device;
    let diagnostics = snapshot.diagnostics;
    let server = snapshot.server;
    let link = snapshot.link;
    let uptime = snapshot.uptime_secs;
    let clock = snapshot.clock_mhz;
    let actions = snapshot.actions;
    let dropped = snapshot.dropped_intents;
    let mac = snapshot.mac;
    let view = DeviceView {
        theme,
        lang,
        device,
        diagnostics,
        server,
        link,
        uptime,
        clock,
        actions,
        dropped,
        mac,
    };
    Paint::new(
        Style::new()
            .width_len(crate::shared::page::FILL)
            .height(DEVICE_ROWS * ROW_H),
        move |canvas, rect, _screen| draw_device(canvas, rect, view),
    )
}

pub fn certificate_paint(snapshot: &FrameSnapshot, lang: Lang) -> impl Children {
    let theme = theme(snapshot);
    let certificate = snapshot.certificate;
    Paint::new(
        Style::new()
            .width_len(crate::shared::page::FILL)
            .height(CERT_ROWS * ROW_H),
        move |canvas, rect, _screen| {
            draw_certificate(canvas, rect, theme, lang, certificate);
        },
    )
}

pub fn names_field(snapshot: &FrameSnapshot, w: &SystemSnapshot) -> impl Children {
    let names = snapshot.certificate.names;
    let seeded = w.seeded;
    let text = w.text;
    let theme = theme(snapshot);
    Paint::new(
        Style::new()
            .width_len(crate::shared::page::FILL)
            .height(NAMES_H)
            .tag(Action::Field.tag()),
        move |canvas, rect, _screen| {
            draw_names(canvas, rect, theme, names, seeded, text);
        },
    )
}

pub fn api_paint(snapshot: &FrameSnapshot) -> impl Children {
    let theme = theme(snapshot);
    let lang = snapshot.lang;
    Paint::new(
        Style::new()
            .width_len(crate::shared::page::FILL)
            .height(API_ROWS * ROW_H),
        move |canvas, rect, _screen| {
            draw_api(canvas, rect, theme, lang);
        },
    )
}

#[derive(Clone, Copy)]
pub struct DeviceView {
    pub theme: Theme,
    pub lang: Lang,
    pub device: DeviceFacts,
    pub diagnostics: DiagnosticsState,
    pub server: ServerState,
    pub link: LinkStatus,
    pub uptime: u32,
    pub clock: u16,
    pub actions: u32,
    pub dropped: u32,
    pub mac: Option<[u8; 6]>,
}

pub fn draw_device(canvas: &mut Canvas<'_>, rect: Rect, view: DeviceView) {
    let DeviceView {
        theme,
        lang,
        device,
        diagnostics,
        server,
        link,
        uptime,
        clock,
        actions,
        dropped,
        mac,
    } = view;
    let t = |msg: Msg| msg.bytes(lang);
    let chip = diagnostics.chip;
    let used = device.heap_total.saturating_sub(server.heap_free as usize);
    let mut row = 0;
    let mut line = |label: &[u8], value: &[u8]| {
        draw_row(canvas, rect, theme, row, label, value);
        row += 1;
    };
    line(t(Msg::Chip), device.chip.as_bytes());
    line(t(Msg::Firmware), device.firmware.as_bytes());
    line(t(Msg::Uptime), &format_duration(uptime));
    line(t(Msg::Cpu), &format_clock(clock, lang));
    line(t(Msg::ChipRevision), &format_revision(chip.chip_revision));
    line(
        t(Msg::ChipTemperature),
        &format_temperature(chip.temperature_c10),
    );
    line(t(Msg::CpuLoad), &format_cpu_load(diagnostics.cpu_load));
    line(t(Msg::ResetReason), reset_reason(chip.reset_reason, lang));
    line(t(Msg::CrashedBoots), &format_u16(chip.crashed_boots));
    line(
        t(Msg::SecondCoreStack),
        &format_stack_peak(chip.second_core_stack),
    );
    line(
        t(Msg::HeapUsed),
        &format_heap_pair(used as u64, device.heap_total),
    );
    line(
        t(Msg::HeapFree),
        &format_heap(u64::from(server.heap_free), device.heap_total),
    );
    line(
        t(Msg::HeapMin),
        &format_heap(u64::from(server.heap_min), device.heap_total),
    );
    line(t(Msg::HeapTotal), &format_heap_total(device.heap_total));
    line(t(Msg::HttpRequests), &format_u32(server.served));
    line(t(Msg::Intents), &format_intents(actions, dropped, lang));
    line(t(Msg::MacAddress), &format_mac(mac));
    line(
        t(Msg::Address),
        &format_ipv4(link.address.map(|a| a.octets())),
    );
    line(t(Msg::DownloadTotal), &format_traffic(server.rx_bytes));
    line(t(Msg::UploadTotal), &format_traffic(server.tx_bytes));
    line(t(Msg::WsSessions), &format_u32(server.ws_sessions));
    line(t(Msg::WsDownloadTotal), &format_traffic(server.ws_rx_bytes));
    line(t(Msg::WsUploadTotal), &format_traffic(server.ws_tx_bytes));
    line(
        t(Msg::WsDownloadMessages),
        &format_message_count(server.ws_rx_messages),
    );
    line(
        t(Msg::WsUploadMessages),
        &format_message_count(server.ws_tx_messages),
    );
}

pub fn draw_certificate(
    canvas: &mut Canvas<'_>,
    rect: Rect,
    theme: Theme,
    lang: Lang,
    certificate: CertificateState,
) {
    draw_row(canvas, rect, theme, 0, Msg::Fingerprint.bytes(lang), b"");
    match certificate.fingerprint {
        Some(fingerprint) => {
            let text = fingerprint_text(&fingerprint);
            draw_left(canvas, rect, theme, 1, &text[..FINGERPRINT_HALF]);
            draw_left(canvas, rect, theme, 2, &text[FINGERPRINT_HALF..]);
        }
        None => draw_row(canvas, rect, theme, 1, b"", b"\xe2\x80\x94"),
    }
}

pub fn draw_names(
    canvas: &mut Canvas<'_>,
    rect: Rect,
    theme: Theme,
    names: CertNames,
    seeded: bool,
    text: keyboard::Text<NAMES_BYTES>,
) {
    canvas.set_color(Some(theme.outline));
    canvas.stroke_round_rect(rect, CORNER);
    let mut buf = [0u8; NAMES_BYTES];
    let bytes: &[u8] = if seeded {
        text.as_bytes()
    } else {
        names_text(names, &mut buf)
    };
    let x = (rect.x + 8).max(0) as usize;
    let y = (rect.y + (rect.h - LINE as i32) / 2).max(0) as usize;
    canvas.push_clip(rect);
    if bytes.is_empty() {
        canvas.set_color(Some(theme.muted));
        canvas.draw_text(b"\xe2\x80\x94", x, y);
    } else {
        canvas.set_color(Some(theme.foreground));
        canvas.draw_text(bytes, x, y);
    }
    canvas.pop_clip();
}

pub fn draw_api(canvas: &mut Canvas<'_>, rect: Rect, theme: Theme, _lang: Lang) {
    let rows: [(&[u8], &[u8]); API_ROWS as usize] = [
        (b"WS", b"/ws /ws/video"),
        (b"HTTP", b"GET /api/v1/hello"),
        (b"HTTP", b"GET /api/v1/manifest"),
        (b"HTTP", b"POST /api/v1/session"),
        (b"HTTP", b"GET /api/v1/cert"),
    ];
    for (index, (label, value)) in rows.into_iter().enumerate() {
        draw_row(canvas, rect, theme, index, label, value);
    }
}

pub fn draw_row(
    canvas: &mut Canvas<'_>,
    rect: Rect,
    theme: Theme,
    index: usize,
    label: &[u8],
    value: &[u8],
) {
    let y = rect.y + index as i32 * i32::from(ROW_H);
    let top = y.max(0) as usize;
    let left = rect.x.max(0) as usize;
    canvas.push_clip(rect);
    canvas.set_color(Some(theme.muted));
    canvas.draw_text(label, left, top);
    let width = canvas.measure(value) as i32;
    let right = rect.x + rect.w;
    let x = (right - width).max(rect.x).max(0) as usize;
    canvas.set_color(Some(theme.foreground));
    canvas.draw_text(value, x, top);
    canvas.pop_clip();
}

pub fn draw_left(canvas: &mut Canvas<'_>, rect: Rect, theme: Theme, index: usize, value: &[u8]) {
    let y = rect.y + index as i32 * i32::from(ROW_H);
    let top = y.max(0) as usize;
    let left = rect.x.max(0) as usize;
    canvas.push_clip(rect);
    canvas.set_color(Some(theme.foreground));
    canvas.draw_text(value, left, top);
    canvas.pop_clip();
}

pub fn names_text(names: CertNames, out: &mut [u8; NAMES_BYTES]) -> &[u8] {
    let mut n = 0;
    for name in names.iter() {
        if n > 0 {
            out[n] = b',';
            out[n + 1] = b' ';
            n += 2;
        }
        let take = name.len().min(NAMES_BYTES - n);
        out[n..n + take].copy_from_slice(&name[..take]);
        n += take;
    }
    &out[..n]
}

pub fn reset_reason(reason: ResetReason, lang: Lang) -> &'static [u8] {
    let msg = match reason {
        ResetReason::Unknown => Msg::ResetUnknown,
        ResetReason::PowerOn => Msg::ResetPowerOn,
        ResetReason::Software => Msg::ResetSoftware,
        ResetReason::Watchdog => Msg::ResetWatchdog,
        ResetReason::BrownOut => Msg::ResetBrownOut,
        ResetReason::DeepSleep => Msg::ResetDeepSleep,
        ResetReason::Other => Msg::ResetOther,
    };
    msg.bytes(lang)
}

pub fn format_duration(seconds: u32) -> Fmt<16> {
    let mut buf = [0u8; 16];
    let hours = seconds / 3_600;
    let minutes = (seconds % 3_600) / 60;
    let rest = seconds % 60;
    let mut n = 0;
    if hours > 0 {
        n = write_u64(u64::from(hours), &mut buf, n);
        buf[n] = b'h';
        buf[n + 1] = b' ';
        n += 2;
        n = write_u64(u64::from(minutes), &mut buf, n);
        buf[n] = b'm';
        n += 1;
    } else if minutes > 0 {
        n = write_u64(u64::from(minutes), &mut buf, n);
        buf[n] = b'm';
        buf[n + 1] = b' ';
        n += 2;
        n = write_u64(u64::from(rest), &mut buf, n);
        buf[n] = b's';
        n += 1;
    } else {
        n = write_u64(u64::from(rest), &mut buf, n);
        buf[n] = b's';
        n += 1;
    }
    Fmt::from_run(&buf[..n])
}

pub fn format_clock(mhz: u16, lang: Lang) -> Fmt<12> {
    if mhz == 0 {
        return Fmt::from_run(Msg::Unknown.bytes(lang));
    }
    let mut buf = [0u8; 12];
    let n = write_u64(u64::from(mhz), &mut buf, 0);
    buf[n..n + 4].copy_from_slice(b" MHz");
    Fmt::from_run(&buf[..n + 4])
}

pub fn format_temperature(c10: Option<i16>) -> Fmt<16> {
    let Some(c10) = c10 else {
        return Fmt::from_run(b"\xe2\x80\x94");
    };
    let tenths = format_tenths(i32::from(c10));
    let mut buf = [0u8; 16];
    let n = tenths.len();
    buf[..n].copy_from_slice(&tenths);
    buf[n..n + 4].copy_from_slice(b" \xc2\xb0C");
    Fmt::from_run(&buf[..n + 4])
}

pub fn format_cpu_load(load: Option<u8>) -> Fmt<8> {
    let Some(load) = load else {
        return Fmt::from_run(b"\xe2\x80\x94");
    };
    let mut buf = [0u8; 8];
    let n = write_u64(u64::from(load), &mut buf, 0);
    buf[n] = b'%';
    Fmt::from_run(&buf[..n + 1])
}

pub fn format_revision(revision: Option<ChipRevision>) -> Fmt<8> {
    let Some(revision) = revision else {
        return Fmt::from_run(b"\xe2\x80\x94");
    };
    let mut buf = [0u8; 8];
    let n = write_u64(u64::from(revision.major), &mut buf, 0);
    buf[n] = b'.';
    let n = write_u64(u64::from(revision.minor), &mut buf, n + 1);
    Fmt::from_run(&buf[..n])
}

pub fn format_stack_peak(stack: Option<StackPeak>) -> Fmt<32> {
    let Some(stack) = stack else {
        return Fmt::from_run(b"\xe2\x80\x94");
    };
    let mut buf = [0u8; 32];
    let n = write_u64(u64::from(stack.used), &mut buf, 0);
    buf[n..n + 3].copy_from_slice(b" / ");
    let n = write_u64(u64::from(stack.total), &mut buf, n + 3);
    buf[n..n + 2].copy_from_slice(b" B");
    Fmt::from_run(&buf[..n + 2])
}

pub fn format_mac(mac: Option<[u8; 6]>) -> Fmt<MAC_TEXT_BYTES> {
    let Some(mac) = mac else {
        return Fmt::from_run(b"\xe2\x80\x94");
    };
    let mut buf = [0u8; MAC_TEXT_BYTES];
    Fmt::from_run(mac_text(mac, &mut buf))
}

pub fn write_scaled_at(
    value: u64,
    divisor: u64,
    decimals: u8,
    buf: &mut [u8],
    start: usize,
) -> usize {
    let scale = match decimals {
        0 => 1,
        1 => 10,
        _ => 100,
    };
    let mut whole = value / divisor;
    let rem = value % divisor;
    let mut frac = if decimals == 0 {
        0
    } else {
        (rem.saturating_mul(scale) + divisor / 2) / divisor
    };
    if frac >= scale {
        whole += 1;
        frac -= scale;
    }
    let mut n = write_u64(whole, buf, start);
    if decimals == 1 {
        buf[n] = b'.';
        buf[n + 1] = b'0' + frac as u8;
        n += 2;
    } else if decimals >= 2 {
        buf[n] = b'.';
        buf[n + 1] = b'0' + (frac / 10) as u8;
        buf[n + 2] = b'0' + (frac % 10) as u8;
        n += 3;
    }
    n
}

pub const TRAFFIC_UNITS: [&[u8]; 5] = [b"B", b"KiB", b"MiB", b"GiB", b"TiB"];

pub fn traffic_unit(bytes: u64) -> (u64, &'static [u8]) {
    let mut divisor = 1u64;
    let mut index = 0usize;
    while bytes / divisor >= 1024 && index < TRAFFIC_UNITS.len() - 1 {
        divisor *= 1024;
        index += 1;
    }
    (divisor, TRAFFIC_UNITS[index])
}

pub fn format_traffic(bytes: u64) -> Fmt<24> {
    let (divisor, unit) = traffic_unit(bytes);
    let mut buf = [0u8; 24];
    let mut n = write_scaled_at(bytes, divisor, 2, &mut buf, 0);
    buf[n] = b' ';
    n += 1;
    let end = (n + unit.len()).min(buf.len());
    let len = end - n;
    buf[n..end].copy_from_slice(&unit[..len]);
    Fmt::from_run(&buf[..end])
}

pub fn format_message_count(value: u64) -> Fmt<24> {
    let mut buf = [0u8; 24];
    let n = write_scaled_at(value, 1, 2, &mut buf, 0);
    Fmt::from_run(&buf[..n])
}

pub fn heap_unit(total: usize) -> (u64, u8, &'static [u8]) {
    let total = total as u64;
    if total >= 1024 * 1024 * 1024 {
        (1024 * 1024 * 1024, 2, b"GiB")
    } else if total >= 1024 * 1024 {
        (1024 * 1024, 2, b"MiB")
    } else {
        (1024, 0, b"KiB")
    }
}

pub fn format_heap(value: u64, total: usize) -> Fmt<32> {
    let (divisor, decimals, unit) = heap_unit(total);
    let mut buf = [0u8; 32];
    let mut n = write_scaled_at(value, divisor, decimals, &mut buf, 0);
    buf[n] = b' ';
    n += 1;
    let end = (n + unit.len()).min(buf.len());
    let len = end - n;
    buf[n..end].copy_from_slice(&unit[..len]);
    Fmt::from_run(&buf[..end])
}

pub fn format_heap_total(total: usize) -> Fmt<32> {
    format_heap(total as u64, total)
}

pub fn format_heap_pair(used: u64, total: usize) -> Fmt<48> {
    let (divisor, decimals, unit) = heap_unit(total);
    let mut buf = [0u8; 48];
    let mut n = write_scaled_at(used, divisor, decimals, &mut buf, 0);
    buf[n..n + 3].copy_from_slice(b" / ");
    n += 3;
    n = write_scaled_at(total as u64, divisor, decimals, &mut buf, n);
    buf[n] = b' ';
    n += 1;
    let end = (n + unit.len()).min(buf.len());
    let len = end - n;
    buf[n..end].copy_from_slice(&unit[..len]);
    Fmt::from_run(&buf[..end])
}

pub fn format_intents(actions: u32, dropped: u32, lang: Lang) -> Fmt<48> {
    let mut buf = [0u8; 48];
    let mut n = write_u64(u64::from(actions), &mut buf, 0);
    buf[n..n + 4].copy_from_slice(b" \xc2\xb7 ");
    n += 4;
    let word = Msg::Dropped.bytes(lang);
    let count = u64::from(dropped);
    if lang == Lang::En {
        n = write_u64(count, &mut buf, n);
        buf[n] = b' ';
        n += 1;
        let len = word.len().min(buf.len() - n);
        buf[n..n + len].copy_from_slice(&word[..len]);
        n += len;
    } else {
        let len = word.len().min(buf.len() - n);
        buf[n..n + len].copy_from_slice(&word[..len]);
        n += len;
        buf[n] = b' ';
        n += 1;
        n = write_u64(count, &mut buf, n);
    }
    Fmt::from_run(&buf[..n])
}

fn storage_paint(snapshot: &FrameSnapshot, lang: Lang) -> impl Children {
    let files = snapshot.pages.files;
    let theme = theme(snapshot);
    let t = move |msg: Msg| msg.bytes(lang);
    let show_space = files.has_space && files.error.is_none();
    let rows = if show_space { 3 } else { 2 };
    Paint::new(
        Style::new()
            .width_len(crate::shared::page::FILL)
            .height(ROW_H * rows),
        move |canvas, rect, _screen| {
            draw_row(canvas, rect, theme, 0, t(Msg::StorageRoot), b"/");
            if show_space {
                let total = crate::shared::pages::files::format_size(files.space_total);
                let free = crate::shared::pages::files::format_size(files.space_free);
                draw_row(canvas, rect, theme, 1, t(Msg::StorageTotal), &total);
                draw_row(canvas, rect, theme, 2, t(Msg::StorageFree), &free);
            } else {
                let value: &[u8] = if files.error.is_some() {
                    t(Msg::StorageUnavailable)
                } else {
                    b"-"
                };
                draw_row(canvas, rect, theme, 1, t(Msg::StorageCapacity), value);
            }
        },
    )
}

pub fn log_editor(w: &SystemSnapshot, lang: Lang) -> impl Children {
    let hint = if w.log_invalid {
        Msg::LogInvalid.bytes(lang)
    } else if let Some(field) = w.log_field.and_then(LogField::from_index) {
        field.label().bytes(lang)
    } else {
        Msg::EnvPresetCustom.bytes(lang)
    };
    keyboard::Editor::new(
        Fit(TextField::new(w.log_text.as_bytes())
            .tag(Action::LogInput.tag())
            .caret(w.log_text.cursor())
            .hint(hint)
            .invalid(w.log_invalid)),
        w.log_text,
    )
}

pub fn log_value(field: LogField, config: LogConfig) -> Fmt<16> {
    match field {
        LogField::Flush => format_u16(config.flush_interval_secs).widened(),
        LogField::Segment => format_u32(config.segment_bytes / 1024).widened(),
        LogField::Total => format_u32(config.total_bytes / 1024).widened(),
        LogField::Retention => format_u16(config.retention_days).widened(),
    }
}

fn log_summary(snapshot: &FrameSnapshot, lang: Lang) -> impl Children {
    let config = snapshot.log_config;
    let theme = theme(snapshot);
    let t = move |msg: Msg| msg.bytes(lang);
    let enabled = Fmt::<8>::from_run(t(if config.enabled { Msg::On } else { Msg::Off }));
    let flush = log_value(LogField::Flush, config);
    let segment = log_value(LogField::Segment, config);
    let total = log_value(LogField::Total, config);
    let retention = log_value(LogField::Retention, config);
    let (enabled_label, flush_label, segment_label, total_label, retention_label) = (
        t(Msg::LogEnabled),
        t(Msg::LogFlush),
        t(Msg::LogSegment),
        t(Msg::LogTotal),
        t(Msg::LogRetention),
    );
    let edit = t(Msg::LogEdit);
    (
        Paint::new(
            Style::new()
                .width_len(crate::shared::page::FILL)
                .height(LOG_SUMMARY_H)
                .tag(Action::LogSummary.tag()),
            move |canvas, rect, _screen| {
                draw_row(canvas, rect, theme, 0, enabled_label, &enabled);
                draw_row(canvas, rect, theme, 1, flush_label, &flush);
                draw_row(canvas, rect, theme, 2, segment_label, &segment);
                draw_row(canvas, rect, theme, 3, total_label, &total);
                draw_row(canvas, rect, theme, 4, retention_label, &retention);
            },
        ),
        page::sized(
            Button::new(edit)
                .kind(ButtonKind::Outlined)
                .visual_height(32)
                .tag(Action::LogEdit.tag()),
            |width| width,
        ),
    )
}

fn log_edit_section(snapshot: &FrameSnapshot, lang: Lang) -> impl Children {
    let w = &snapshot.pages.system_page;
    let draft = w.log_draft.unwrap_or(snapshot.log_config);
    let theme = theme(snapshot);
    let t = move |msg: Msg| msg.bytes(lang);
    let enabled = t(Msg::LogEnabled);
    let save = t(Msg::Save);
    let cancel = t(Msg::Cancel);
    let invalid = t(Msg::LogInvalid);
    (
        Row::new(
            Style::new()
                .width_len(crate::shared::page::FILL)
                .height(TOUCH_MIN as i16)
                .between()
                .middle(),
            (
                Text::new(enabled, page::RUN),
                Switch::new(draft.enabled).tag(Action::LogToggle.tag()),
            ),
        ),
        log_field_editor(LogField::Flush, draft, theme, lang),
        log_field_editor(LogField::Segment, draft, theme, lang),
        log_field_editor(LogField::Total, draft, theme, lang),
        log_field_editor(LogField::Retention, draft, theme, lang),
        w.log_invalid.then(|| Caption::new(invalid)),
        Row::new(
            Style::new().width_len(crate::shared::page::FILL).gap(GAP),
            (
                page::sized(Button::new(save).tag(Action::LogSave.tag()), button_width),
                page::sized(
                    Button::new(cancel)
                        .kind(ButtonKind::Outlined)
                        .tag(Action::LogCancel.tag()),
                    button_width,
                ),
            ),
        ),
    )
}

fn log_field_editor(field: LogField, draft: LogConfig, theme: Theme, lang: Lang) -> impl Children {
    let label = field.label().bytes(lang);
    let value = log_value(field, draft);
    let line = Paint::new(
        Style::new()
            .width_len(crate::shared::page::FILL)
            .height(ROW_H),
        move |canvas, rect, _screen| {
            draw_row(canvas, rect, theme, 0, label, &value);
        },
    );
    let custom = Button::new(Msg::EnvPresetCustom.bytes(lang))
        .kind(ButtonKind::Outlined)
        .width(LOG_PRESET_W)
        .tag(field.action().tag());
    (
        line,
        Row::new(
            Style::new()
                .width_len(crate::shared::page::FILL)
                .height(TOUCH_MIN as i16)
                .gap(4),
            (preset_group(field, draft), custom),
        ),
    )
}

fn preset_parts<const N: usize>(
    field: LogField,
    presets: &'static [LogPreset; N],
    current: u32,
) -> ([&'static [u8]; N], [u16; N], u16) {
    let labels = core::array::from_fn(|index| presets[index].label);
    let tags = core::array::from_fn(|index| log_preset_tag(field, index as u8));
    let mut selected = 0u16;
    for (index, preset) in presets.iter().enumerate() {
        if preset.value == current && index < 16 {
            selected |= 1 << index;
        }
    }
    (labels, tags, selected)
}

fn preset_group(field: LogField, draft: LogConfig) -> ToggleGroup<'static> {
    let current = field.value(draft);
    match field {
        LogField::Flush => {
            let (labels, tags, selected) = preset_parts(field, &LOG_FLUSH_PRESETS, current);
            ToggleGroup::new(labels, tags, selected).grow()
        }
        LogField::Segment => {
            let (labels, tags, selected) = preset_parts(field, &LOG_SEGMENT_PRESETS, current);
            ToggleGroup::new(labels, tags, selected).grow()
        }
        LogField::Total => {
            let (labels, tags, selected) = preset_parts(field, &LOG_TOTAL_PRESETS, current);
            ToggleGroup::new(labels, tags, selected).grow()
        }
        LogField::Retention => {
            let (labels, tags, selected) = preset_parts(field, &LOG_RETENTION_PRESETS, current);
            ToggleGroup::new(labels, tags, selected).grow()
        }
    }
}

/// The page draws live device, server and certificate values, none of which live in `pages`.
pub fn system_moved(prev: &FrameSnapshot, next: &FrameSnapshot) -> bool {
    prev.page != next.page
        || prev.lang != next.lang
        || prev.theme != next.theme
        || prev.device != next.device
        || prev.diagnostics != next.diagnostics
        || prev.server != next.server
        || prev.log_config != next.log_config
        || prev.pages.files.has_space != next.pages.files.has_space
        || prev.pages.files.space_total != next.pages.files.space_total
        || prev.pages.files.space_free != next.pages.files.space_free
        || prev.pages.files.error != next.pages.files.error
        || prev.link != next.link
        || prev.certificate != next.certificate
        || prev.uptime_secs != next.uptime_secs
        || prev.clock_mhz != next.clock_mhz
        || prev.actions != next.actions
        || prev.dropped_intents != next.dropped_intents
        || prev.mac != next.mac
        || prev.pages.system_page != next.pages.system_page
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::route::PageId;
    use crate::ui::ThemeId;

    fn moved(edit: impl FnOnce(&mut FrameSnapshot)) -> bool {
        let base = FrameSnapshot::default();
        let mut next = base;
        edit(&mut next);
        system_moved(&base, &next)
    }

    #[test]
    fn duration_uses_the_three_compact_forms() {
        assert_eq!(&*format_duration(0), b"0s");
        assert_eq!(&*format_duration(59), b"59s");
        assert_eq!(&*format_duration(60), b"1m 0s");
        assert_eq!(&*format_duration(120), b"2m 0s");
        assert_eq!(&*format_duration(3_599), b"59m 59s");
        assert_eq!(&*format_duration(3_600), b"1h 0m");
        assert_eq!(&*format_duration(4_020), b"1h 7m");
        assert_eq!(&*format_duration(u32::MAX), b"1193046h 28m");
    }

    #[test]
    fn clock_prints_megahertz_or_the_localized_unknown() {
        assert_eq!(&*format_clock(240, Lang::En), b"240 MHz");
        assert_eq!(&*format_clock(0, Lang::En), b"Unknown");
        assert_eq!(&*format_clock(0, Lang::ZhHans), "未知".as_bytes());
        assert_eq!(&*format_clock(0, Lang::ZhHant), "未知".as_bytes());
    }

    #[test]
    fn temperature_load_and_revision_use_the_u_i_shapes() {
        assert_eq!(&*format_temperature(Some(253)), b"25.3 \xc2\xb0C");
        assert_eq!(&*format_temperature(Some(-50)), b"-5.0 \xc2\xb0C");
        assert_eq!(&*format_temperature(Some(0)), b"0.0 \xc2\xb0C");
        assert_eq!(&*format_temperature(None), "\u{2014}".as_bytes());
        assert_eq!(&*format_cpu_load(Some(0)), b"0%");
        assert_eq!(&*format_cpu_load(Some(100)), b"100%");
        assert_eq!(&*format_cpu_load(None), "\u{2014}".as_bytes());
        assert_eq!(
            &*format_revision(Some(ChipRevision { major: 1, minor: 2 })),
            b"1.2"
        );
        assert_eq!(&*format_revision(None), "\u{2014}".as_bytes());
        assert_eq!(
            &*format_stack_peak(Some(StackPeak {
                used: 1_234,
                total: 8_192,
            })),
            b"1234 / 8192 B"
        );
        assert_eq!(&*format_stack_peak(None), "\u{2014}".as_bytes());
    }

    #[test]
    fn traffic_uses_binary_units_with_two_decimals() {
        assert_eq!(&*format_traffic(0), b"0.00 B");
        assert_eq!(&*format_traffic(1_023), b"1023.00 B");
        assert_eq!(&*format_traffic(1_024), b"1.00 KiB");
        assert_eq!(&*format_traffic(1_536), b"1.50 KiB");
        assert_eq!(&*format_traffic(1_030), b"1.01 KiB");
        assert_eq!(&*format_traffic(1_024 * 1_024), b"1.00 MiB");
        assert_eq!(&*format_traffic(1_024 * 1_024 * 1_024), b"1.00 GiB");
        assert_eq!(&*format_traffic(1_024u64.pow(4)), b"1.00 TiB");
        assert_eq!(&*format_traffic(u64::MAX), b"16777216.00 TiB");
        assert_eq!(&*format_message_count(0), b"0.00");
        assert_eq!(&*format_message_count(123), b"123.00");
    }

    #[test]
    fn heap_units_follow_the_total_width() {
        assert_eq!(&*format_heap(2_048, 65_536), b"2 KiB");
        assert_eq!(&*format_heap_total(65_536), b"64 KiB");
        assert_eq!(&*format_heap_pair(2_048, 65_536), b"2 / 64 KiB");
        assert_eq!(&*format_heap(524_288, 1_048_576), b"0.50 MiB");
        assert_eq!(&*format_heap_total(1_048_576), b"1.00 MiB");
        assert_eq!(
            &*format_heap_pair(1_572_864, 4 * 1_048_576),
            b"1.50 / 4.00 MiB"
        );
        assert_eq!(&*format_heap(1_610_612_736, 2 * 1_073_741_824), b"1.50 GiB");
        assert_eq!(&*format_heap_total(2 * 1_073_741_824), b"2.00 GiB");
    }

    #[test]
    fn intents_put_the_dropped_word_in_the_language_order() {
        assert_eq!(
            &*format_intents(123, 4, Lang::En),
            "123 · 4 dropped".as_bytes()
        );
        assert_eq!(
            &*format_intents(123, 4, Lang::ZhHans),
            "123 · 丢弃 4".as_bytes()
        );
        assert_eq!(
            &*format_intents(123, 4, Lang::ZhHant),
            "123 · 丟棄 4".as_bytes()
        );
    }

    #[test]
    fn mac_names_and_reset_reasons_render_as_the_browser_shows_them() {
        assert_eq!(&*format_mac(None), "\u{2014}".as_bytes());
        assert_eq!(
            &*format_mac(Some([0x02, 0x1F, 0x88, 0xAB, 0xCD, 0xEF])),
            b"02:1F:88:AB:CD:EF"
        );
        let mut names = CertNames::EMPTY;
        names.set_from_text("Console.Test, desk.example").unwrap();
        let mut buf = [0u8; NAMES_BYTES];
        assert_eq!(names_text(names, &mut buf), b"console.test, desk.example");
        assert_eq!(
            names_text(CertNames::EMPTY, &mut buf),
            b"",
            "an empty list is an empty field"
        );
        for (reason, english, chinese) in [
            (ResetReason::Unknown, "Unknown", "未知"),
            (ResetReason::PowerOn, "Power-on", "上电"),
            (ResetReason::Software, "Software", "软件复位"),
            (ResetReason::Watchdog, "Watchdog", "看门狗"),
            (ResetReason::BrownOut, "Brown-out", "欠压"),
            (ResetReason::DeepSleep, "Deep sleep", "深度睡眠"),
            (ResetReason::Other, "Other", "其他"),
        ] {
            assert_eq!(reset_reason(reason, Lang::En), english.as_bytes());
            assert_eq!(reset_reason(reason, Lang::ZhHans), chinese.as_bytes());
        }
    }

    #[test]
    fn every_live_value_the_page_reads_marks_the_frame_dirty() {
        let base = FrameSnapshot::default();
        assert!(!system_moved(&base, &base));
        assert!(moved(|s| s.page = PageId::Speaker));
        assert!(moved(|s| s.lang = Lang::ZhHans));
        assert!(moved(|s| s.theme = ThemeId::Light));
        assert!(moved(|s| s.device.chip = "other"));
        assert!(moved(|s| s.device.firmware = "9.9.9"));
        assert!(moved(|s| s.device.heap_total = 1));
        assert!(moved(|s| s.diagnostics.cpu_load = Some(1)));
        assert!(moved(|s| s.diagnostics.chip.crashed_boots = 1));
        assert!(moved(|s| s.server.served = 1));
        assert!(moved(|s| s.server.heap_free = 1));
        assert!(moved(|s| s.server.rx_bytes = 1));
        assert!(moved(|s| {
            s.link.address = Some(crate::drivers::network::Ipv4::from_octets([192, 0, 2, 1]))
        }));
        assert!(moved(|s| s.certificate.fingerprint = Some([1; 32])));
        assert!(moved(|s| s.uptime_secs = 1));
        assert!(moved(|s| s.clock_mhz = 1));
        assert!(moved(|s| s.actions = 1));
        assert!(moved(|s| s.dropped_intents = 1));
        assert!(moved(|s| s.mac = Some([2, 0, 0, 0, 0, 1])));
        assert!(moved(|s| s.pages.system_page.confirm = true));
        assert!(moved(|s| {
            let mut text = keyboard::Text::<NAMES_BYTES>::new();
            text.set(b"a.test");
            s.pages.system_page.text = text;
        }));
    }
}
