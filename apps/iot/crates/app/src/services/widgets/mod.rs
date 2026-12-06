//! The basic-widgets page: every UI component grouped under headings, the whole gallery in one
//! scroll box. Controls that can hold a value keep it in this page, not in the device state.

#[cfg(test)]
mod tests;

use iot_core::ui::{Children, Each, Either, Row, Style};

use crate::shared::i18n::{Lang, Msg};
use crate::shared::intent::{BusinessIntent, copy_intent};
use crate::shared::model::DeviceState;
use crate::shared::page::{self, Body, CONTENT_W, Caption, Scroller, Section, Title};
use crate::shared::snapshot::{FrameSnapshot, PageContext, PageSnapshot, WidgetsSnapshot};
use crate::shared::ui::foundation::slot::Slot;
use crate::shared::ui::foundation::state::State;
use crate::shared::ui::foundation::tag::Tag;
use crate::shared::ui::foundation::theme::ButtonKind;
use crate::shared::ui::interaction::controller::Controller;
use crate::shared::ui::widgets::keyboard;
use crate::shared::ui::widgets::keyboard::{FIELD_BYTES, Mode};
use crate::shared::ui::widgets::{
    Avatar, Badge, Button, CandidateStrip, Checkbox, Chip, IconButton, Indicator, ListTile,
    Marquee, ProgressBar, Radio, Select, SelectionAction, SelectionBar, Slider, Spinner, Switch,
    TextField, Tone, Tooltip, Variant, slider,
};

use super::{LocalPage, Service};

/// The gallery's column is the page's own; these are the gaps between its tiles.
const GAP: i16 = 6;
const BUTTON: i16 = (CONTENT_W - 2 * GAP) / 3;
/// Wide enough for `OUTLINED` at 14 px and fixed, so the row holds its shape in either language.
const CHIP: i16 = CONTENT_W / 4;

const _: () = assert!(CHIP == 76);

const SEL_FILLED: u8 = 1 << 0;
const SEL_OUTLINED: u8 = 1 << 1;
const SEL_BARE: u8 = 1 << 2;
const SEL_CHIP_A: u8 = 1 << 3;
const SEL_CHIP_B: u8 = 1 << 4;

const SPIN_MS: u16 = 100;
/// One pixel of marquee travel per this many milliseconds.
const MARQUEE_MS: u16 = 30;

/// The three action buttons: label, kind, the action they report, and the latch bit each flips.
const ACTIONS: [(Msg, ButtonKind, WidgetsAction, u8); 3] = [
    (
        Msg::Filled,
        ButtonKind::Filled,
        WidgetsAction::Filled,
        SEL_FILLED,
    ),
    (
        Msg::Outlined,
        ButtonKind::Outlined,
        WidgetsAction::Outlined,
        SEL_OUTLINED,
    ),
    (Msg::Bare, ButtonKind::Text, WidgetsAction::Bare, SEL_BARE),
];

/// The two latches in the selection row; the switch and checkbox beside them are single bits.
const CHIPS: [(Msg, WidgetsAction, u8); 2] = [
    (Msg::Filled, WidgetsAction::ChipA, SEL_CHIP_A),
    (Msg::Outlined, WidgetsAction::ChipB, SEL_CHIP_B),
];

const RADIOS: [WidgetsAction; 3] = [
    WidgetsAction::Radio0,
    WidgetsAction::Radio1,
    WidgetsAction::Radio2,
];

/// One control on the Widgets page. The discriminant is the wire tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
enum WidgetsAction {
    Filled = 1,
    Outlined,
    Bare,
    ChipA,
    ChipB,
    Switch,
    Check,
    Radio0,
    Radio1,
    Radio2,
    Slider,
    Field,
    Select,
    Icon,
    Tile,
    Marquee,
}

impl Tag for WidgetsAction {
    const ALL: &'static [Self] = &[
        Self::Filled,
        Self::Outlined,
        Self::Bare,
        Self::ChipA,
        Self::ChipB,
        Self::Switch,
        Self::Check,
        Self::Radio0,
        Self::Radio1,
        Self::Radio2,
        Self::Slider,
        Self::Field,
        Self::Select,
        Self::Icon,
        Self::Tile,
        Self::Marquee,
    ];

    fn tag(self) -> u16 {
        self as u16
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WidgetsBody {
    view: WidgetsSnapshot,
    field: keyboard::Field<FIELD_BYTES>,
    slider: slider::SliderState,
    spin_ms: u16,
    marquee_ms: u16,
}

pub type WidgetsPage = crate::services::ScrollPage<WidgetsBody, 1>;

impl Default for WidgetsBody {
    fn default() -> Self {
        Self {
            view: WidgetsSnapshot {
                marquee: true,
                ..WidgetsSnapshot::default()
            },
            field: keyboard::Field::new(WidgetsAction::Field.tag()),
            slider: slider::SliderState::new(60, WidgetsAction::Slider.tag()),
            spin_ms: 0,
            marquee_ms: 0,
        }
    }
}

impl WidgetsBody {
    fn toggle(&mut self, action: WidgetsAction) {
        match action {
            WidgetsAction::Filled => self.view.selected ^= SEL_FILLED,
            WidgetsAction::Outlined => self.view.selected ^= SEL_OUTLINED,
            WidgetsAction::Bare => self.view.selected ^= SEL_BARE,
            WidgetsAction::ChipA => self.view.selected ^= SEL_CHIP_A,
            WidgetsAction::ChipB => self.view.selected ^= SEL_CHIP_B,
            WidgetsAction::Switch => self.view.switch = !self.view.switch,
            WidgetsAction::Check => self.view.check = !self.view.check,
            WidgetsAction::Radio0 => self.view.radio = 0,
            WidgetsAction::Radio1 => self.view.radio = 1,
            WidgetsAction::Radio2 => self.view.radio = 2,
            WidgetsAction::Field => {
                if !self.field.focused() {
                    self.field.toggle();
                }
            }
            WidgetsAction::Select => self.view.choice = (self.view.choice + 1) % 3,
            WidgetsAction::Icon => self.view.spinning = !self.view.spinning,
            WidgetsAction::Tile => self.view.tile = !self.view.tile,
            WidgetsAction::Marquee => self.view.marquee = !self.view.marquee,
            // A slider's value comes from `Slide`, not from a tap on its box.
            WidgetsAction::Slider => {}
        }
    }

    /// The selection's bytes on the device clipboard; `None` when nothing is selected.
    fn copy(&self) -> Option<BusinessIntent> {
        Some(copy_intent(self.field.selected()?))
    }
}

impl Service for WidgetsBody {}

impl LocalPage for WidgetsBody {
    fn controllers(&mut self) -> impl Controller + '_ {
        (&mut self.field, &mut self.slider)
    }

    fn on_action(&mut self, tag: u16, _value: u16, state: &DeviceState) -> Option<BusinessIntent> {
        if let Some(action) = WidgetsAction::from_tag(tag) {
            self.toggle(action);
            return None;
        }
        match SelectionAction::from_tag(tag)? {
            SelectionAction::Copy => self.copy(),
            SelectionAction::Cut => {
                let copied = self.copy();
                self.field.cut();
                copied
            }
            SelectionAction::Paste => {
                self.field.paste(state.clipboard.as_bytes());
                None
            }
            SelectionAction::SelectAll => {
                self.field.select_all();
                None
            }
            SelectionAction::Cancel => {
                self.field.deselect();
                None
            }
        }
    }

    fn publish(&self, pages: &mut PageSnapshot) {
        pages.widgets = WidgetsSnapshot {
            focus: self.field.focused(),
            text: self.field.text(),
            slider: self.slider.value(),
            ..self.view
        };
    }

    fn on_tick(&mut self, step_ms: u16) {
        if self.view.spinning {
            self.spin_ms = self.spin_ms.saturating_add(step_ms);
            while self.spin_ms >= SPIN_MS {
                self.spin_ms -= SPIN_MS;
                self.view.spinner = (self.view.spinner + 1) % 4;
            }
        } else {
            self.spin_ms = 0;
        }
        if self.view.marquee {
            self.marquee_ms = self.marquee_ms.saturating_add(step_ms);
            while self.marquee_ms >= MARQUEE_MS {
                self.marquee_ms -= MARQUEE_MS;
                self.view.marquee_offset = self.view.marquee_offset.wrapping_add(1);
            }
        } else {
            self.marquee_ms = 0;
        }
    }

    fn root(ctx: &PageContext<'_>) -> impl Children {
        let snapshot = ctx.snapshot;
        let lang = snapshot.lang;
        let t = move |msg: Msg| msg.bytes(lang);
        let w = &snapshot.pages.widgets;
        let mode = w.text.mode();
        let copy = w.text.selected().is_some();
        let paste =
            !snapshot.clipboard.is_empty() && w.text.room_for(snapshot.clipboard.as_bytes());
        Body(Either::new(
            !w.focus,
            (
                Title(t(Msg::WidgetsTitle)),
                Scroller::new(
                    snapshot.pages.scroll.first(),
                    (
                        Section::new(t(Msg::SectionActions)),
                        Row::new(
                            Style::new().gap(GAP).middle(),
                            Each::new(
                                ACTIONS,
                                move |(msg, kind, action, bit): (
                                    Msg,
                                    ButtonKind,
                                    WidgetsAction,
                                    u8,
                                )| {
                                    Button::new(t(msg))
                                        .kind(kind)
                                        .width(BUTTON)
                                        .tag(action.tag())
                                        .state(interaction(
                                            action.tag(),
                                            selected(w.selected & bit != 0),
                                            w.pressed,
                                        ))
                                },
                            ),
                        ),
                        Section::new(t(Msg::SectionSelection)),
                        Row::new(
                            Style::new().gap(GAP).middle(),
                            (
                                Each::new(
                                    CHIPS,
                                    move |(msg, action, bit): (Msg, WidgetsAction, u8)| {
                                        Chip::new(t(msg))
                                            .width(CHIP)
                                            .tag(action.tag())
                                            .selected(w.selected & bit != 0)
                                    },
                                ),
                                Switch::new(w.switch).tag(WidgetsAction::Switch.tag()),
                                Checkbox::new(w.check).tag(WidgetsAction::Check.tag()),
                            ),
                        ),
                        Row::new(
                            Style::new().gap(GAP).middle(),
                            Each::new(
                                RADIOS.into_iter().enumerate(),
                                move |(index, action): (usize, WidgetsAction)| {
                                    Radio::new(w.radio == index as u8).tag(action.tag())
                                },
                            ),
                        ),
                        Section::new(t(Msg::SectionInput)),
                        Slider::new(w.slider)
                            .width(CONTENT_W)
                            .tag(WidgetsAction::Slider.tag())
                            .state(interaction(
                                WidgetsAction::Slider.tag(),
                                State::NONE,
                                w.pressed,
                            )),
                        ProgressBar::new(w.slider).width(CONTENT_W).percent(),
                        TextField::new(field_text(&w.text, lang))
                            .width(CONTENT_W)
                            .tag(WidgetsAction::Field.tag()),
                        Select::new(choice(lang, w.choice))
                            .width(CONTENT_W)
                            .tag(WidgetsAction::Select.tag()),
                        Section::new(t(Msg::SectionDisplay)),
                        Row::new(Style::new().gap(GAP).middle(), {
                            let word = if w.switch { t(Msg::On) } else { t(Msg::Off) };
                            let tone = if w.switch {
                                Tone::Accent
                            } else {
                                Tone::Neutral
                            };
                            (
                                Spinner::new(w.spinner),
                                Indicator::new(Avatar::new(b"V")).label(b"3"),
                                IconButton::new(if w.spinning { '-' } else { '+' })
                                    .tag(WidgetsAction::Icon.tag())
                                    .state(selected(w.spinning)),
                                Each::new(
                                    [Variant::Filled, Variant::Light, Variant::Outline],
                                    move |variant: Variant| {
                                        Badge::new(word).tone(tone).variant(variant)
                                    },
                                ),
                            )
                        }),
                        Caption::new(t(Msg::DisplayNames)),
                        Section::new(t(Msg::SectionRows)),
                        Tooltip::new(t(Msg::Tooltip)),
                        ListTile::new(t(Msg::Row))
                            .subtitle(t(Msg::Detail))
                            .leading(Slot::Glyph('#'))
                            .trailing(Slot::Badge(if w.tile { t(Msg::On) } else { t(Msg::Off) }))
                            .state(State::NONE.then(State::SELECTED, w.tile))
                            .width(CONTENT_W)
                            .tag(WidgetsAction::Tile.tag()),
                        Caption::new(t(Msg::CapMarquee)),
                        Marquee::new(t(Msg::MarqueeSample))
                            .width(CONTENT_W)
                            .height(page::TOUCH)
                            .offset(w.marquee_offset)
                            .tag(WidgetsAction::Marquee.tag()),
                    ),
                ),
            ),
            Either::new(
                mode == Mode::Selecting,
                (
                    TextField::new(w.text.as_bytes())
                        .width(CONTENT_W)
                        .tag(WidgetsAction::Field.tag())
                        .selection(w.text.selection()),
                    SelectionBar::new(
                        [
                            t(Msg::Copy),
                            t(Msg::Cut),
                            t(Msg::Paste),
                            t(Msg::SelectAll),
                            t(Msg::Cancel),
                        ],
                        copy,
                        paste,
                        CONTENT_W,
                    ),
                ),
                Either::new(
                    mode == Mode::Composing,
                    (
                        CandidateStrip::new(
                            w.text.compose(),
                            w.text.candidates(),
                            w.text.strip_shift(),
                            CONTENT_W,
                        ),
                        keyboard::Keyboard::new(w.text)
                            .width(CONTENT_W)
                            .z(10)
                            .docked(),
                    ),
                    (
                        TextField::new(field_text(&w.text, lang))
                            .width(CONTENT_W)
                            .tag(WidgetsAction::Field.tag())
                            .caret(w.text.cursor()),
                        keyboard::Keyboard::new(w.text)
                            .width(CONTENT_W)
                            .z(10)
                            .docked(),
                    ),
                ),
            ),
        ))
    }

    fn focus(snapshot: &FrameSnapshot) -> u16 {
        let w = snapshot.pages.widgets;
        if w.focus {
            WidgetsAction::Field.tag()
        } else {
            0
        }
    }
}

fn selected(on: bool) -> State {
    if on { State::SELECTED } else { State::NONE }
}

/// The held bit the framework supplies, added to whatever the control already shows.
fn interaction(tag: u16, already: State, pressed: u16) -> State {
    already.union(State::NONE.then(State::PRESSED, pressed == tag))
}

/// The field prints the draft, and falls back to its own name only while empty.
fn field_text(text: &keyboard::Text<FIELD_BYTES>, lang: Lang) -> &[u8] {
    if text.is_empty() {
        Msg::Value.bytes(lang)
    } else {
        text.as_bytes()
    }
}

fn choice(lang: Lang, index: u8) -> &'static [u8] {
    match index % 3 {
        0 => Msg::Choose.bytes(lang),
        1 => Msg::On.bytes(lang),
        _ => Msg::Off.bytes(lang),
    }
}

/// The gallery never draws wider than the panel.
const _: () = assert!(3 * BUTTON + 2 * GAP == CONTENT_W);
