//! The basic-widgets page: every UI component grouped under headings, the whole gallery in one
//! scroll box. Controls that can hold a value keep it in this page, not in the device state.

#[cfg(test)]
mod tests;

use iot_core::ui::{Each, Either, Mount, Row, Style, Ui};

use crate::shared::i18n::{Lang, Msg};
use crate::shared::intent::BusinessIntent;
use crate::shared::model::DeviceState;
use crate::shared::page::{self, Body, CONTENT_W, Caption, Scroller, Section, Title};
use crate::shared::snapshot::{FrameSnapshot, PageSnapshot, WidgetsSnapshot};
use crate::shared::ui::foundation::slot::Slot;
use crate::shared::ui::foundation::state::State;
use crate::shared::ui::foundation::tag::Tag;
use crate::shared::ui::foundation::theme::ButtonKind;
use crate::shared::ui::interaction::controller::Controller;
use crate::shared::ui::widgets::keyboard;
use crate::shared::ui::widgets::keyboard::FIELD_BYTES;
use crate::shared::ui::widgets::{
    Avatar, Badge, Button, Checkbox, Chip, IconButton, Indicator, ListTile, ProgressBar, Radio,
    Select, Slider, Spinner, Switch, TextField, Tone, Tooltip, Variant, slider,
};

use super::{LocalPage, Service};

/// The gallery's column is the page's own; these are the gaps between its tiles.
const GAP: i16 = 6;
const BUTTON: i16 = (CONTENT_W - 2 * GAP) / 3;
/// Wide enough for `OUTLINED` at 14 px and fixed, so the row holds its shape in either language.
const CHIP: i16 = 76;

const SEL_FILLED: u8 = 1 << 0;
const SEL_OUTLINED: u8 = 1 << 1;
const SEL_BARE: u8 = 1 << 2;
const SEL_CHIP_A: u8 = 1 << 3;
const SEL_CHIP_B: u8 = 1 << 4;

const SPIN_MS: u16 = 100;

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
}

pub type WidgetsPage = crate::services::ScrollPage<WidgetsBody, 1>;

impl Default for WidgetsBody {
    fn default() -> Self {
        Self {
            view: WidgetsSnapshot::default(),
            field: keyboard::Field::default(),
            slider: slider::SliderState::new(60, WidgetsAction::Slider.tag()),
            spin_ms: 0,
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
            WidgetsAction::Field => self.field.toggle(),
            WidgetsAction::Select => self.view.choice = (self.view.choice + 1) % 3,
            WidgetsAction::Icon => self.view.spinning = !self.view.spinning,
            WidgetsAction::Tile => self.view.tile = !self.view.tile,
            // A slider's value comes from `Slide`, not from a tap on its box.
            WidgetsAction::Slider => {}
        }
    }
}

impl Service for WidgetsBody {}

impl LocalPage for WidgetsBody {
    fn controllers(&mut self) -> impl Controller + '_ {
        (&mut self.field, &mut self.slider)
    }

    fn on_action(&mut self, tag: u16, _value: u16, _state: &DeviceState) -> Option<BusinessIntent> {
        if let Some(action) = WidgetsAction::from_tag(tag) {
            self.toggle(action);
        }
        None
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
    }

    fn view(snapshot: &FrameSnapshot, ui: &mut Ui<'_, '_>) {
        let lang = snapshot.lang;
        let w = snapshot.pages.widgets;
        let theme = page::theme(snapshot);
        ui.focus(if w.focus {
            WidgetsAction::Field.tag()
        } else {
            0
        });
        ui.add(Body((
            Title(Msg::WidgetsTitle.bytes(lang)),
            Either::pick(
                w.focus,
                || {
                    Mount::new(move |ui: &mut Ui<'_, '_>| {
                        page::typing(
                            ui,
                            true,
                            |ui| {
                                ui.add(
                                    TextField::new(w.text.as_bytes())
                                        .width(CONTENT_W)
                                        .tag(WidgetsAction::Field.tag()),
                                );
                            },
                            w.text,
                        );
                    })
                },
                || {
                    Scroller::new(
                        snapshot.pages.scroll.first(),
                        (
                            Section::new(Msg::SectionActions.bytes(lang), theme),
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
                                        Button::new(msg.bytes(lang))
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
                            Section::new(Msg::SectionSelection.bytes(lang), theme),
                            Row::new(
                                Style::new().gap(GAP).middle(),
                                (
                                    Each::new(
                                        CHIPS,
                                        move |(msg, action, bit): (Msg, WidgetsAction, u8)| {
                                            Chip::new(msg.bytes(lang))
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
                            Section::new(Msg::SectionInput.bytes(lang), theme),
                            Slider::new(w.slider)
                                .width(CONTENT_W)
                                .tag(WidgetsAction::Slider.tag())
                                .state(interaction(
                                    WidgetsAction::Slider.tag(),
                                    State::NONE,
                                    w.pressed,
                                )),
                            ProgressBar::new(w.slider).width(CONTENT_W),
                            TextField::new(field_text(&w.text, lang))
                                .width(CONTENT_W)
                                .tag(WidgetsAction::Field.tag()),
                            Select::new(choice(lang, w.choice))
                                .width(CONTENT_W)
                                .tag(WidgetsAction::Select.tag()),
                            Section::new(Msg::SectionDisplay.bytes(lang), theme),
                            Row::new(Style::new().gap(GAP).middle(), {
                                let word = if w.switch {
                                    Msg::On.bytes(lang)
                                } else {
                                    Msg::Off.bytes(lang)
                                };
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
                            Caption::new(Msg::DisplayNames.bytes(lang), theme),
                            Section::new(Msg::SectionRows.bytes(lang), theme),
                            Tooltip::new(Msg::Tooltip.bytes(lang)),
                            ListTile::new(Msg::Row.bytes(lang))
                                .subtitle(Msg::Detail.bytes(lang))
                                .leading(Slot::Glyph('#'))
                                .trailing(Slot::Badge(if w.tile {
                                    Msg::On.bytes(lang)
                                } else {
                                    Msg::Off.bytes(lang)
                                }))
                                .state(State::NONE.then(State::SELECTED, w.tile))
                                .width(CONTENT_W)
                                .tag(WidgetsAction::Tile.tag()),
                        ),
                    )
                },
            ),
        )));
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
