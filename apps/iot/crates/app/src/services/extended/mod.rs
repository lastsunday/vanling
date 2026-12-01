//! The extended-widget page: the search field, the filter chips, the form and number fields,
//! and the keypad that shows what a pad cell reports.

#[cfg(test)]
mod tests;

use iot_core::drivers::input::{GestureEvent, InputEvent};
use iot_core::ui::{Layout, Style, Ui};

use super::PageBody;
use crate::services::gesture;
use crate::shared::i18n::Msg;
use crate::shared::intent::{BusinessIntent, GestureIntent, InputIntent};
use crate::shared::model::DeviceState;
use crate::shared::page::{self, CONTENT_W};
use crate::shared::snapshot::{ExtendedSnapshot, FrameSnapshot, PageSnapshot};
use crate::shared::ui::keyboard::{self, FIELD_BYTES};
use crate::shared::ui::source::GestureSource;
use crate::shared::ui::state::State;
use crate::shared::ui::tag::Tag;
use crate::shared::ui::target::Target;
use crate::shared::ui::theme::Theme;
use crate::shared::ui::widgets::keypad;
use crate::shared::ui::widgets::{FilterChips, FormField, Keypad, NumberField, SearchField};

/// Four pad rows, each a full touch target.
const KEYPAD_H: i16 = page::TOUCH * 4;

/// One control on the page. The discriminant is the tag the declaration draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
enum Action {
    Search = 1,
    Chip0,
    Chip1,
    Chip2,
    Form,
    Dec,
    Inc,
}

impl Tag for Action {
    const ALL: &'static [Self] = &[
        Self::Search,
        Self::Chip0,
        Self::Chip1,
        Self::Chip2,
        Self::Form,
        Self::Dec,
        Self::Inc,
    ];

    fn tag(self) -> u16 {
        self as u16
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct ExtendedState {
    chips: u8,
    form_error: bool,
    number: u16,
    key: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtendedBody {
    values: ExtendedState,
    field: keyboard::Field<FIELD_BYTES>,
}

pub type ExtendedPage = crate::services::ScrollPage<ExtendedBody, 1>;

impl Default for ExtendedBody {
    fn default() -> Self {
        Self {
            values: ExtendedState {
                chips: 1,
                number: 3,
                ..ExtendedState::default()
            },
            field: keyboard::Field::default(),
        }
    }
}

impl ExtendedBody {
    fn snapshot(&self) -> ExtendedSnapshot {
        let state = self.values;
        ExtendedSnapshot {
            focus: self.field.focused(),
            chips: state.chips,
            form_error: state.form_error,
            number: state.number,
            key: state.key,
            text: self.field.text(),
        }
    }

    fn tap(&mut self, action: Action) {
        match action {
            Action::Search => self.field.toggle(),
            Action::Chip0 => self.values.chips ^= 1,
            Action::Chip1 => self.values.chips ^= 2,
            Action::Chip2 => self.values.chips ^= 4,
            Action::Form => self.values.form_error = !self.values.form_error,
            Action::Dec => self.values.number = self.values.number.saturating_sub(1),
            Action::Inc => self.values.number = self.values.number.saturating_add(1),
        }
    }
}

impl ExtendedBody {
    fn handle(&mut self, intent: GestureIntent) {
        match intent {
            GestureIntent::Tap { tag, .. } => {
                if let Some(action) = Action::from_tag(tag) {
                    self.tap(action);
                }
            }
            GestureIntent::Key { key, at_ms } => self.field.key(key, at_ms),
            GestureIntent::Pad { cell } => self.values.key = Some(cell),
            _ => {}
        }
    }
}

impl GestureSource for ExtendedBody {
    fn fresh(&self, op: &InputIntent, target: &Target) -> Option<GestureIntent> {
        let InputEvent::Gesture(GestureEvent::Tap { x, y, at_ms, .. }) = op.event else {
            return None;
        };
        if let Some(rect) = target.rect(keyboard::TAG) {
            let key = self.field.key_at(rect, i32::from(x), i32::from(y))?;
            return Some(GestureIntent::Key { key, at_ms });
        }
        if let Some(hit) = target.control(keypad::TAG) {
            let cell = Keypad::key_at(hit.rect, i32::from(x), i32::from(y))?;
            return Some(GestureIntent::Pad { cell });
        }
        gesture::action_tap::<Action>(target)
    }
}

impl PageBody for ExtendedBody {
    fn claim(&self, input: &InputIntent, target: &Target) -> Option<GestureIntent> {
        gesture::sample(self, input, target)
    }

    fn handle(&mut self, intent: GestureIntent, _state: &DeviceState) -> Option<BusinessIntent> {
        self.handle(intent);
        None
    }

    fn publish(&self, pages: &mut PageSnapshot) {
        pages.extended = self.snapshot();
    }

    fn remeasure(&mut self, _layout: &Layout) {}

    fn view(snapshot: &FrameSnapshot, ui: &mut Ui<'_, '_>) {
        declare(snapshot, ui);
    }

    fn on_leave(&mut self) {
        self.field.blur();
    }
}

fn declare(snapshot: &FrameSnapshot, ui: &mut Ui<'_, '_>) {
    let lang = snapshot.lang;
    let w = snapshot.pages.extended;
    let theme = *Theme::of(snapshot.theme);
    ui.focus(if w.focus { Action::Search.tag() } else { 0 });
    page::body(ui, |ui| {
        page::title(ui, Msg::ExtendedTitle.bytes(lang));
        if w.focus {
            ui.add(
                SearchField::new(w.text.as_bytes(), Msg::Search.bytes(lang))
                    .width(CONTENT_W)
                    .tag(Action::Search.tag()),
            );
            ui.custom(
                Style::new()
                    .width(CONTENT_W)
                    .height(keyboard::H)
                    .tag(keyboard::TAG)
                    .z_index(10),
                move |canvas, rect, screen| {
                    keyboard::draw(canvas, rect, w.text, Theme::of(screen.theme));
                },
            );
            return;
        }
        page::scroller(ui, snapshot.pages.scroll.first(), |ui| {
            page::caption(ui, Msg::CapSearch.bytes(lang), &theme);
            ui.add(
                SearchField::new(w.text.as_bytes(), Msg::Search.bytes(lang))
                    .width(CONTENT_W)
                    .tag(Action::Search.tag()),
            );
            page::caption(ui, Msg::CapChips.bytes(lang), &theme);
            ui.add(
                FilterChips::new(
                    [
                        Msg::Filled.bytes(lang),
                        Msg::Outlined.bytes(lang),
                        Msg::Bare.bytes(lang),
                    ],
                    [
                        Action::Chip0.tag(),
                        Action::Chip1.tag(),
                        Action::Chip2.tag(),
                    ],
                    w.chips,
                )
                .theme(&theme),
            );
            page::caption(ui, Msg::CapForm.bytes(lang), &theme);
            ui.add(
                FormField::new(
                    Msg::Name.bytes(lang),
                    w.text.as_bytes(),
                    Msg::Mail.bytes(lang),
                )
                .state(State::NONE.then(State::ERROR, w.form_error))
                .width(CONTENT_W)
                .tag(Action::Form.tag()),
            );
            page::caption(ui, Msg::CapNumber.bytes(lang), &theme);
            ui.add(NumberField::new(
                w.number,
                [Action::Dec.tag(), Action::Inc.tag()],
            ));
            page::caption(ui, Msg::CapKeypad.bytes(lang), &theme);
            ui.custom(
                Style::new()
                    .width(CONTENT_W)
                    .height(KEYPAD_H)
                    .tag(keypad::TAG),
                move |canvas, rect, screen| {
                    Keypad { pressed: w.key }.draw(canvas, rect, Theme::of(screen.theme));
                },
            );
            let key: &[u8] = match w.key {
                Some(cell) => {
                    let column = usize::from(cell % 3);
                    &keypad::KEYS[usize::from(cell / 3)][column..column + 1]
                }
                None => b"-",
            };
            page::reading(ui, Msg::Key.bytes(lang), key);
        });
    });
}
