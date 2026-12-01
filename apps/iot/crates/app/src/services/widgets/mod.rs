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
use crate::shared::snapshot::{FrameSnapshot, PageSnapshot, ScrollAreaViewData, WidgetsSnapshot};
use crate::shared::ui::keyboard;
use crate::shared::ui::keyboard::FIELD_BYTES;
use crate::shared::ui::scroll::Scroll;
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

use super::{Descriptor, Repaint};
use super::{LocalPage, scroll_of};
use crate::services::gesture;
use crate::shared::ui::scroll::REPAINT_MS;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct WidgetsState {
    spinning: bool,
    selected: u8,
    switch: bool,
    check: bool,
    radio: u8,
    slider: u8,
    choice: u8,
    tile: bool,
    spinner: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WidgetsPage {
    pub(super) scroll: Scroll<1>,
    /// The slider's track, from the frame the finger is on: `apply` has no geometry.
    track: Option<iot_core::ui::Rect>,
    values: WidgetsState,
    field: keyboard::Field<FIELD_BYTES>,
    spin_ms: u16,
}

impl Default for WidgetsPage {
    fn default() -> Self {
        Self {
            scroll: scroll_of(Self::view),
            track: None,
            values: WidgetsState {
                slider: 60,
                ..WidgetsState::default()
            },
            field: keyboard::Field::default(),
            spin_ms: 0,
        }
    }
}

impl WidgetsPage {
    fn snapshot(&self) -> WidgetsSnapshot {
        let state = self.values;
        WidgetsSnapshot {
            area: ScrollAreaViewData::of_scroll(&self.scroll),
            moving: self.scroll.moving(),
            spinning: state.spinning,
            selected: state.selected,
            switch: state.switch,
            check: state.check,
            radio: state.radio,
            slider: state.slider,
            focus: self.field.focused(),
            choice: state.choice,
            tile: state.tile,
            pressed: 0,
            spinner: state.spinner,
            text: self.field.text(),
        }
    }

    fn toggle(&mut self, action: WidgetsAction) {
        match action {
            WidgetsAction::Filled => self.values.selected ^= SEL_FILLED,
            WidgetsAction::Outlined => self.values.selected ^= SEL_OUTLINED,
            WidgetsAction::Bare => self.values.selected ^= SEL_BARE,
            WidgetsAction::ChipA => self.values.selected ^= SEL_CHIP_A,
            WidgetsAction::ChipB => self.values.selected ^= SEL_CHIP_B,
            WidgetsAction::Switch => self.values.switch = !self.values.switch,
            WidgetsAction::Check => self.values.check = !self.values.check,
            WidgetsAction::Radio0 => self.values.radio = 0,
            WidgetsAction::Radio1 => self.values.radio = 1,
            WidgetsAction::Radio2 => self.values.radio = 2,
            WidgetsAction::Field => self.field.toggle(),
            WidgetsAction::Select => self.values.choice = (self.values.choice + 1) % 3,
            WidgetsAction::Icon => self.values.spinning = !self.values.spinning,
            WidgetsAction::Tile => self.values.tile = !self.values.tile,
            // A slider's value comes from `Slide`, not from a tap on its box.
            WidgetsAction::Slider => {}
        }
    }
}

impl super::Service for WidgetsPage {}

impl WidgetsPage {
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
                    self.values.slider = slider::pct_at(track, i32::from(x));
                }
            }
            GestureIntent::Key { key, at_ms } => self.field.key(key, at_ms),
            _ => {}
        }
    }
}

impl GestureSource for WidgetsPage {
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

impl super::LocalPage for WidgetsPage {
    fn bind(
        &mut self,
        op: &InputIntent,
        _state: &DeviceState,
        layout: &Layout,
    ) -> Option<BusinessIntent> {
        let target = Target::new(layout, &op.event);
        let claimed = gesture::sample(self as &dyn GestureSource, op, &target);
        if let Some(intent) = self.scroll.feed(op, layout, claimed) {
            self.handle(intent);
        }
        None
    }

    fn remeasure(&mut self, layout: &Layout) {
        self.scroll.remeasure(layout);
        self.track = layout.rect(WidgetsAction::Slider.tag());
    }

    fn publish(&self, out: &mut PageSnapshot) {
        out.widgets = self.snapshot();
    }

    fn view(snapshot: &FrameSnapshot, ui: &mut Ui<'_, '_>) {
        let _ = declare(snapshot, ui);
    }

    fn descriptor() -> Descriptor {
        Descriptor::new(Self::view)
            .with_repaint_ms(REPAINT_MS)
            .with_repaints(Repaint::PageOrOverlay)
            .with_scroll()
    }

    fn tick(&mut self, step_ms: u16) {
        if self.values.spinning {
            self.spin_ms = self.spin_ms.saturating_add(step_ms);
            while self.spin_ms >= SPIN_MS {
                self.spin_ms -= SPIN_MS;
                self.values.spinner = (self.values.spinner + 1) % 4;
            }
        } else {
            self.spin_ms = 0;
        }
    }

    fn on_hide(&mut self) {
        self.scroll.reset();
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
        page::scroller(ui, w.area, |ui| {
            section(ui, Msg::SectionActions.bytes(lang), &theme);
            ui.row(Style::new().gap(GAP).middle(), |ui| {
                ui.add(
                    Button::new(Msg::Filled.bytes(lang))
                        .width(BUTTON)
                        .tag(WidgetsAction::Filled.tag())
                        .state(interaction(
                            WidgetsAction::Filled.tag(),
                            selected(w.selected & SEL_FILLED != 0),
                            w.pressed,
                        )),
                );
                ui.add(
                    Button::new(Msg::Outlined.bytes(lang))
                        .kind(ButtonKind::Outlined)
                        .width(BUTTON)
                        .tag(WidgetsAction::Outlined.tag())
                        .state(interaction(
                            WidgetsAction::Outlined.tag(),
                            selected(w.selected & SEL_OUTLINED != 0),
                            w.pressed,
                        )),
                );
                ui.add(
                    Button::new(Msg::Bare.bytes(lang))
                        .kind(ButtonKind::Text)
                        .width(BUTTON)
                        .tag(WidgetsAction::Bare.tag())
                        .state(interaction(
                            WidgetsAction::Bare.tag(),
                            selected(w.selected & SEL_BARE != 0),
                            w.pressed,
                        )),
                );
            });

            section(ui, Msg::SectionSelection.bytes(lang), &theme);
            ui.row(Style::new().gap(GAP).middle(), |ui| {
                ui.add(
                    Chip::new(Msg::Filled.bytes(lang))
                        .width(CHIP)
                        .tag(WidgetsAction::ChipA.tag())
                        .selected(w.selected & SEL_CHIP_A != 0),
                );
                ui.add(
                    Chip::new(Msg::Outlined.bytes(lang))
                        .width(CHIP)
                        .tag(WidgetsAction::ChipB.tag())
                        .selected(w.selected & SEL_CHIP_B != 0),
                );
                ui.add(Switch::new(w.switch).tag(WidgetsAction::Switch.tag()));
                ui.add(Checkbox::new(w.check).tag(WidgetsAction::Check.tag()));
            });
            ui.row(Style::new().gap(GAP).middle(), |ui| {
                ui.add(Radio::new(w.radio == 0).tag(WidgetsAction::Radio0.tag()));
                ui.add(Radio::new(w.radio == 1).tag(WidgetsAction::Radio1.tag()));
                ui.add(Radio::new(w.radio == 2).tag(WidgetsAction::Radio2.tag()));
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
