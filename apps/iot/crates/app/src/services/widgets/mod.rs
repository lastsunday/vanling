//! The basic-widgets page: every UI component grouped under headings, the whole gallery in one
//! scroll box. Controls that can hold a value keep it in this page, not in the device state.

#[cfg(test)]
mod tests;

use iot_core::drivers::input::{GestureEvent, InputEvent};
use iot_core::ui::{Layout, NodeId, Style, Ui};

use crate::shared::i18n::{Lang, Msg};
use crate::shared::intent::{BusinessIntent, GestureIntent, InputIntent, WidgetsAction};
use crate::shared::model::DeviceState;
use crate::shared::page::{self, CONTENT_W};
use crate::shared::snapshot::{FrameSnapshot, PageSnapshot, WidgetsSnapshot};
use crate::shared::ui::keyboard;
use crate::shared::ui::keyboard::FIELD_BYTES;
use crate::shared::ui::slot::Slot;
use crate::shared::ui::source::GestureSource;
use crate::shared::ui::state::State;
use crate::shared::ui::tag::Tag;
use crate::shared::ui::target::Target;
use crate::shared::ui::theme::{ButtonKind, Theme};
use crate::shared::ui::widgets::{
    Avatar, Badge, Button, Checkbox, Chip, Divider, IconButton, Indicator, ListTile, ProgressBar,
    Radio, Select, Slider, Spinner, Switch, TextField, Tone, Tooltip, Variant, slider,
};

use super::PageBody;
use crate::services::gesture;

/// The gallery's column is the page's own; these are the gaps between its tiles.
const GAP: i16 = 6;
const BUTTON: i16 = (CONTENT_W - 2 * GAP) / 3;
/// Wide enough for `OUTLINED` at 14 px and fixed, so the row holds its shape in either language.
const CHIP: i16 = 76;
const TILE_H: i16 = 2 * iot_core::ui::panel::ROW_PITCH as i16;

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WidgetsBody {
    /// The slider's track, from the frame the finger is on: `apply` has no geometry.
    track: Option<iot_core::ui::Rect>,
    view: WidgetsSnapshot,
    field: keyboard::Field<FIELD_BYTES>,
    spin_ms: u16,
}

pub type WidgetsPage = crate::services::ScrollPage<WidgetsBody, 1>;

impl Default for WidgetsBody {
    fn default() -> Self {
        Self {
            track: None,
            view: WidgetsSnapshot {
                slider: 60,
                ..WidgetsSnapshot::default()
            },
            field: keyboard::Field::default(),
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

impl WidgetsBody {
    pub(super) fn handle(&mut self, intent: GestureIntent) {
        match intent {
            GestureIntent::Tap { tag, .. } => {
                if let Some(action) = WidgetsAction::from_tag(tag) {
                    self.toggle(action);
                }
            }
            // The slider is a slide control: its travel is read against the track this page
            // measured, because `handle` never sees geometry.
            GestureIntent::Slide { tag, x, .. } if tag == WidgetsAction::Slider.tag() => {
                if let Some(track) = self.track {
                    self.view.slider = slider::pct_at(track, i32::from(x));
                }
            }
            GestureIntent::Key { key, at_ms } => self.field.key(key, at_ms),
            _ => {}
        }
    }
}

impl GestureSource for WidgetsBody {
    fn fresh(&self, op: &InputIntent, target: &Target) -> Option<GestureIntent> {
        let InputEvent::Gesture(GestureEvent::Tap { x, y, at_ms, .. }) = op.event else {
            return None;
        };
        if let Some(rect) = target.rect(keyboard::TAG) {
            let key = self.field.key_at(rect, i32::from(x), i32::from(y))?;
            return Some(GestureIntent::Key { key, at_ms });
        }
        gesture::action_tap::<WidgetsAction>(target)
    }
}

impl PageBody for WidgetsBody {
    fn claim(&self, input: &InputIntent, target: &Target) -> Option<GestureIntent> {
        gesture::sample(self, input, target)
    }

    fn handle(&mut self, intent: GestureIntent, _state: &DeviceState) -> Option<BusinessIntent> {
        self.handle(intent);
        None
    }

    fn remeasure(&mut self, layout: &Layout) {
        self.track = layout.rect(WidgetsAction::Slider.tag());
    }

    fn publish(&self, pages: &mut PageSnapshot) {
        pages.widgets = WidgetsSnapshot {
            focus: self.field.focused(),
            text: self.field.text(),
            ..self.view
        };
    }

    fn view(snapshot: &FrameSnapshot, ui: &mut Ui<'_, '_>) {
        let _ = declare(snapshot, ui);
    }

    fn tick(&mut self, step_ms: u16) {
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

    fn on_leave(&mut self) {
        self.field.blur();
    }
}

fn declare(snapshot: &FrameSnapshot, ui: &mut Ui<'_, '_>) -> Option<NodeId> {
    let lang = snapshot.lang;
    let w = snapshot.pages.widgets;
    let theme = *Theme::of(snapshot.theme);
    let mut keyboard = None;
    ui.focus(if w.focus {
        WidgetsAction::Field.tag()
    } else {
        0
    });
    page::body(ui, |ui| {
        page::title(ui, Msg::WidgetsTitle.bytes(lang));
        if w.focus {
            ui.add(
                TextField::new(w.text.as_bytes())
                    .width(CONTENT_W)
                    .tag(WidgetsAction::Field.tag()),
            );
            keyboard = Some(
                ui.custom(
                    Style::new()
                        .width(CONTENT_W)
                        .height(keyboard::H)
                        .tag(keyboard::TAG)
                        .z_index(10),
                    move |canvas, rect, screen| {
                        keyboard::draw(canvas, rect, w.text, Theme::of(screen.theme));
                    },
                ),
            );
            return;
        }
        page::scroller(ui, snapshot.pages.scroll.first(), |ui| {
            section(ui, Msg::SectionActions.bytes(lang), &theme);
            ui.row(Style::new().gap(GAP).middle(), |ui| {
                for (msg, kind, action, bit) in ACTIONS {
                    ui.add(
                        Button::new(msg.bytes(lang))
                            .kind(kind)
                            .width(BUTTON)
                            .tag(action.tag())
                            .state(interaction(
                                action.tag(),
                                selected(w.selected & bit != 0),
                                w.pressed,
                            )),
                    );
                }
            });

            section(ui, Msg::SectionSelection.bytes(lang), &theme);
            ui.row(Style::new().gap(GAP).middle(), |ui| {
                for (msg, action, bit) in CHIPS {
                    ui.add(
                        Chip::new(msg.bytes(lang))
                            .width(CHIP)
                            .tag(action.tag())
                            .selected(w.selected & bit != 0),
                    );
                }
                ui.add(Switch::new(w.switch).tag(WidgetsAction::Switch.tag()));
                ui.add(Checkbox::new(w.check).tag(WidgetsAction::Check.tag()));
            });
            ui.row(Style::new().gap(GAP).middle(), |ui| {
                for (index, action) in RADIOS.into_iter().enumerate() {
                    ui.add(Radio::new(w.radio == index as u8).tag(action.tag()));
                }
            });

            section(ui, Msg::SectionInput.bytes(lang), &theme);
            ui.add(
                Slider::new(w.slider)
                    .width(CONTENT_W)
                    .tag(WidgetsAction::Slider.tag())
                    .state(interaction(
                        WidgetsAction::Slider.tag(),
                        State::NONE,
                        w.pressed,
                    )),
            );
            ui.add(ProgressBar::new(w.slider).width(CONTENT_W));
            ui.add(
                TextField::new(field_text(&w.text, lang))
                    .width(CONTENT_W)
                    .tag(WidgetsAction::Field.tag()),
            );
            ui.add(
                Select::new(choice(lang, w.choice))
                    .width(CONTENT_W)
                    .tag(WidgetsAction::Select.tag()),
            );

            section(ui, Msg::SectionDisplay.bytes(lang), &theme);
            ui.row(Style::new().gap(GAP).middle(), |ui| {
                ui.add(Spinner::new(w.spinner));
                ui.add(Indicator::new(Avatar::new(b"V")).label(b"3"));
                ui.add(
                    IconButton::new(if w.spinning { '-' } else { '+' })
                        .tag(WidgetsAction::Icon.tag())
                        .state(selected(w.spinning)),
                );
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
                for variant in [Variant::Filled, Variant::Light, Variant::Outline] {
                    ui.add(Badge::new(word).tone(tone).variant(variant));
                }
            });
            caption(ui, Msg::DisplayNames.bytes(lang), &theme);

            section(ui, Msg::SectionRows.bytes(lang), &theme);
            ui.add(Tooltip::new(Msg::Tooltip.bytes(lang)));
            ui.custom(
                Style::new()
                    .width(CONTENT_W)
                    .height(TILE_H)
                    .tag(WidgetsAction::Tile.tag()),
                move |canvas, rect, screen| {
                    let trailing = if w.tile {
                        Msg::On.bytes(lang)
                    } else {
                        Msg::Off.bytes(lang)
                    };
                    ListTile::new(Msg::Row.bytes(lang))
                        .subtitle(Msg::Detail.bytes(lang))
                        .leading(Slot::Glyph('#'))
                        .trailing(Slot::Badge(trailing))
                        .state(State::NONE.then(State::SELECTED, w.tile))
                        .draw(canvas, rect, Theme::of(screen.theme));
                },
            );
        });
    });
    keyboard
}

fn selected(on: bool) -> State {
    if on { State::SELECTED } else { State::NONE }
}

/// The held bit the framework supplies, added to whatever the control already shows.
fn interaction(tag: u16, already: State, pressed: u16) -> State {
    already.union(State::NONE.then(State::PRESSED, pressed == tag))
}

fn section(ui: &mut Ui<'_, '_>, run: &[u8], theme: &Theme) {
    ui.add(Divider::new().width(CONTENT_W));
    caption(ui, run, theme);
}

fn caption(ui: &mut Ui<'_, '_>, run: &[u8], theme: &Theme) {
    let fg = ui.color(theme.muted);
    ui.text(run, Style::new().nowrap().color(fg));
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
