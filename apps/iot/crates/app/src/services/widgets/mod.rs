//! The basic-widgets page: every UI component grouped under headings, the whole gallery in one
//! scroll box. Controls that can hold a value keep it in this page, not in the device state.

#[cfg(test)]
mod tests;

use iot_core::drivers::input::{GestureEvent, InputEvent};
use iot_core::ui::{Layout, NodeId, Style, Ui};

use crate::shared::i18n::{Lang, Msg};
use crate::shared::intent::{BusinessIntent, InputIntent, Key, WidgetsAction};
use crate::shared::model::DeviceState;
use crate::shared::page::{self, CONTENT_W};
use crate::shared::snapshot::{FrameSnapshot, PageSnapshot, WidgetsSnapshot};
use crate::shared::ui::keyboard;
use crate::shared::ui::keyboard::FIELD_BYTES;
use crate::shared::ui::scroll::{DRAG_SLOP, Drag, Press, lift, swipe_lines};
use crate::shared::ui::slot::Slot;
use crate::shared::ui::state::State;
use crate::shared::ui::tag::Tag;
use crate::shared::ui::theme::{ButtonKind, Theme};
use crate::shared::ui::widgets::{
    Avatar, Badge, Button, Checkbox, Chip, Divider, IconButton, Indicator, ListTile, ProgressBar,
    Radio, Select, Slider, Spinner, Switch, TextField, Tone, Tooltip, Variant, slider,
};

use super::{Descriptor, Repaint};
use crate::shared::scroll::{REPAINT_MS, Scroller};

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
    pressed: u16,
    spinner: u8,
}

/// What the Widgets page's controls and gallery ask.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum WidgetsIntent {
    /// A control was pressed; `action` is the one the page drew there.
    Press {
        action: WidgetsAction,
        id: u8,
        x: u16,
        y: u16,
    },
    /// The lift landed on the same control: toggle it.
    Tap {
        action: WidgetsAction,
    },
    /// A slider's finger moved: `pct` is the travel it covers, resolved against the track the
    /// page drew, so the write needs no geometry.
    Slide {
        action: WidgetsAction,
        pct: u8,
    },
    /// A key of the field's keyboard.
    Key {
        key: Key,
        at_ms: u32,
    },
    /// A finger landed in the gallery's box rather than on a control.
    Grab {
        id: u8,
        area: u8,
        y: i16,
    },
    Drag {
        id: u8,
        x: u16,
        y: u16,
        at_ms: u32,
    },
    Release {
        id: u8,
        area: u8,
        lines: i8,
        speed: u16,
        at_ms: Option<u32>,
    },
    #[cfg(test)]
    Scroll {
        area: u8,
        lines: i8,
        speed: u16,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WidgetsPage {
    scroll: Scroller,
    drag: Option<Drag>,
    press: Option<Press>,
    values: WidgetsState,
    field: keyboard::Field<FIELD_BYTES>,
    spin_ms: u16,
}

impl Default for WidgetsPage {
    fn default() -> Self {
        Self {
            scroll: Scroller::measured(<Self as super::LocalPage>::view),
            drag: None,
            press: None,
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
    fn claim(&mut self, id: u8, area: u8, y: i16, at_ms: u32) -> bool {
        if self.drag.is_some() {
            return false;
        }
        self.scroll.drag(area, 0);
        self.drag = Some(Drag::new(id, area, y, at_ms));
        true
    }

    fn snapshot(&self) -> WidgetsSnapshot {
        let state = self.values;
        WidgetsSnapshot {
            area: self.scroll.view(),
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
            pressed: state.pressed,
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
    pub(super) fn handle(&mut self, intent: WidgetsIntent) {
        match intent {
            WidgetsIntent::Press { action, id, x, y } => {
                self.values.pressed = action.tag();
                let x = i16::try_from(x).unwrap_or(i16::MAX);
                let y = i16::try_from(y).unwrap_or(i16::MAX);
                self.press = Some(Press {
                    id,
                    tag: action.tag(),
                    x,
                    y,
                });
            }
            WidgetsIntent::Tap { action } => {
                self.values.pressed = 0;
                self.toggle(action);
            }
            WidgetsIntent::Slide { action, pct } => {
                if action == WidgetsAction::Slider {
                    self.press = None;
                    self.values.slider = pct;
                }
            }
            WidgetsIntent::Key { key, at_ms } => self.field.key(key, at_ms),
            WidgetsIntent::Grab { id, area, y } => {
                self.values.pressed = 0;
                self.press = None;
                self.claim(id, area, y, 0);
            }
            WidgetsIntent::Drag { id, x, y, at_ms } => {
                let y = i16::try_from(y).unwrap_or(i16::MAX);
                if let Some(drag) = self.drag.as_mut().filter(|drag| drag.id == id) {
                    let delta = drag.step(y, at_ms);
                    self.scroll.drag(drag.area, delta);
                } else if let Some(press) = self.press.take().filter(|press| press.id == id) {
                    self.values.pressed = 0;
                    if let Some(area) = self.scroll.area_at(i32::from(press.x), i32::from(press.y))
                    {
                        self.scroll.drag(area, 0);
                        let mut drag = Drag::new(id, area, press.y, 0);
                        let delta = drag.step(y, at_ms);
                        self.scroll.drag(area, delta);
                        self.drag = Some(drag);
                    }
                } else if let Some(area) = self.scroll.area_at(i32::from(x), i32::from(y)) {
                    self.claim(id, area, y, at_ms);
                }
            }
            WidgetsIntent::Release {
                id,
                area,
                lines,
                speed,
                at_ms,
            } => {
                // The finger is off the glass: whatever it last pressed is no longer held,
                // and a slider left latched would turn the next drag anywhere into a slide.
                self.values.pressed = 0;
                self.press = None;
                if let Some((area, speed)) = lift(&mut self.drag, id, at_ms) {
                    self.scroll.fling(area, speed);
                }
                self.scroll
                    .scroll(area, lines, if lines == 0 { 0 } else { speed });
            }
            #[cfg(test)]
            WidgetsIntent::Scroll { area, lines, speed } => {
                self.scroll.scroll(area, lines, speed);
            }
        }
    }
}

impl WidgetsPage {
    /// The control or scroll box one input event lands on, before the page applies it.
    fn sample(&self, op: &InputIntent, layout: &Layout) -> Option<WidgetsIntent> {
        // Focused, the keyboard owns the panel: the gallery behind it is not drawn, so a swipe
        // must not scroll it and a drag must not start.
        if self.field.focused() {
            let InputEvent::Gesture(GestureEvent::Tap { x, y, at_ms, .. }) = op.event else {
                return None;
            };
            let key = self
                .field
                .key_at(layout.rect(keyboard::TAG)?, i32::from(x), i32::from(y))?;
            return Some(WidgetsIntent::Key { key, at_ms });
        }
        let tracked = self.drag.as_ref().map(|drag| drag.area);
        Some(match op.event {
            InputEvent::Gesture(GestureEvent::Tap {
                id, x, y, at_ms, ..
            }) => {
                if let Some(area) = tracked {
                    WidgetsIntent::Release {
                        id,
                        area,
                        lines: 0,
                        speed: 0,
                        at_ms: Some(at_ms),
                    }
                } else {
                    WidgetsIntent::Tap {
                        action: WidgetsAction::from_tag(layout.at(i32::from(x), i32::from(y))?)?,
                    }
                }
            }
            InputEvent::Gesture(GestureEvent::Press { id, x, y }) => {
                if let Some(action) = layout
                    .at(i32::from(x), i32::from(y))
                    .and_then(WidgetsAction::from_tag)
                {
                    WidgetsIntent::Press { action, id, x, y }
                } else {
                    WidgetsIntent::Grab {
                        id,
                        area: self.scroll.area_at(i32::from(x), i32::from(y))?,
                        y: i16::try_from(y).unwrap_or(i16::MAX),
                    }
                }
            }
            InputEvent::Gesture(GestureEvent::Drag { id, x, y, at_ms }) => {
                if self.drag.as_ref().is_some_and(|drag| drag.id == id) {
                    WidgetsIntent::Drag { id, x, y, at_ms }
                } else if self.values.pressed == WidgetsAction::Slider.tag() {
                    let track = layout.rect(WidgetsAction::Slider.tag())?;
                    WidgetsIntent::Slide {
                        action: WidgetsAction::Slider,
                        pct: slider::pct_at(track, i32::from(x)),
                    }
                } else {
                    if let Some(press) = self.press.filter(|press| press.id == id) {
                        let dx = i32::from(x) - i32::from(press.x);
                        let dy = i32::from(y) - i32::from(press.y);
                        if dx.abs() < i32::from(DRAG_SLOP) && dy.abs() < i32::from(DRAG_SLOP) {
                            return None;
                        }
                    }
                    self.scroll.area_at(i32::from(x), i32::from(y))?;
                    WidgetsIntent::Drag { id, x, y, at_ms }
                }
            }
            InputEvent::Gesture(GestureEvent::Swipe {
                id,
                direction,
                x,
                y,
                held_ms,
                distance_px,
                at_ms,
                ..
            }) => {
                let (lines, speed) = swipe_lines(direction, distance_px, held_ms);
                let area = tracked.or_else(|| self.scroll.area_at(i32::from(x), i32::from(y)))?;
                WidgetsIntent::Release {
                    id,
                    area,
                    lines,
                    speed,
                    at_ms: Some(at_ms),
                }
            }
            InputEvent::Gesture(GestureEvent::LongPress { id, x, y, .. }) => {
                // A hold that never became a swipe still ends the press it started.
                let area = tracked.or_else(|| self.scroll.area_at(i32::from(x), i32::from(y)))?;
                WidgetsIntent::Release {
                    id,
                    area,
                    lines: 0,
                    speed: 0,
                    at_ms: None,
                }
            }
            _ => return None,
        })
    }
}

impl super::LocalPage for WidgetsPage {
    fn scrolling(&self) -> bool {
        self.scroll.moving()
    }

    fn stop_scrolling(&mut self, id: u8) {
        self.scroll.stop(id);
    }
    fn bind(
        &mut self,
        op: &InputIntent,
        _state: &DeviceState,
        layout: &Layout,
    ) -> Option<BusinessIntent> {
        if let Some(intent) = self.sample(op, layout) {
            self.handle(intent);
        }
        None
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

    fn remeasure(&mut self, layout: &Layout) {
        self.scroll.remeasure(layout);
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
        self.scroll.tick(step_ms);
    }

    fn on_hide(&mut self) {
        self.scroll.reset();
        self.drag = None;
        self.press = None;
        self.values.pressed = 0;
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
                        .modal(),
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
                        .state(selected(w.selected & SEL_FILLED != 0)),
                );
                ui.add(
                    Button::new(Msg::Outlined.bytes(lang))
                        .kind(ButtonKind::Outlined)
                        .width(BUTTON)
                        .tag(WidgetsAction::Outlined.tag())
                        .state(selected(w.selected & SEL_OUTLINED != 0)),
                );
                ui.add(
                    Button::new(Msg::Bare.bytes(lang))
                        .kind(ButtonKind::Text)
                        .width(BUTTON)
                        .tag(WidgetsAction::Bare.tag())
                        .state(selected(w.selected & SEL_BARE != 0)),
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
                    .tag(WidgetsAction::Slider.tag()),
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
