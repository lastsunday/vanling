//! The extended-widget page: the search field, the filter chips, the form and number fields,
//! and the keypad that shows what a pad cell reports.

#[cfg(test)]
mod tests;

use iot_core::drivers::input::{GestureEvent, InputEvent};
use iot_core::ui::{Layout, Style, Ui};

use super::{Descriptor, Repaint};
use crate::shared::gesture;
use crate::shared::i18n::Msg;
use crate::shared::intent::{BusinessIntent, GestureIntent, InputIntent};
use crate::shared::model::DeviceState;
use crate::shared::page::{self, CONTENT_W};
use crate::shared::scroll::{REPAINT_MS, Scroller};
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
pub struct ExtendedPage {
    scroll: Scroller,
    values: ExtendedState,
    field: keyboard::Field<FIELD_BYTES>,
}

impl Default for ExtendedPage {
    fn default() -> Self {
        Self {
            scroll: Scroller::measured(<Self as super::LocalPage>::view),
            values: ExtendedState {
                chips: 1,
                number: 3,
                ..ExtendedState::default()
            },
            field: keyboard::Field::default(),
        }
    }
}

impl ExtendedPage {
    fn snapshot(&self) -> ExtendedSnapshot {
        let state = self.values;
        ExtendedSnapshot {
            area: self.scroll.view(),
            moving: self.scroll.moving(),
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

impl super::Service for ExtendedPage {}

impl ExtendedPage {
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
        self.scroll.apply(intent);
    }
}

impl GestureSource for ExtendedPage {
    fn modal(&self, op: &InputIntent, target: &Target) -> Option<GestureIntent> {
        let InputEvent::Gesture(GestureEvent::Tap { x, y, at_ms, .. }) = op.event else {
            return None;
        };
        let key = self
            .field
            .key_at(target.rect(keyboard::TAG)?, i32::from(x), i32::from(y))?;
        Some(GestureIntent::Key { key, at_ms })
    }

    fn fresh(&self, op: &InputIntent, target: &Target) -> Option<GestureIntent> {
        let InputEvent::Gesture(GestureEvent::Tap { x, y, .. }) = op.event else {
            return None;
        };
        if let Some(hit) = target.control(keypad::TAG) {
            let cell = Keypad::key_at(hit.rect, i32::from(x), i32::from(y))?;
            return Some(GestureIntent::Pad { cell });
        }
        gesture::action_tap::<Action>(target)
    }
}

impl super::LocalPage for ExtendedPage {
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
        let target = Target::new(layout, &op.event);
        if let Some(intent) = gesture::sample(
            &[self as &dyn GestureSource],
            op,
            &target,
            Some(&self.scroll),
        ) {
            self.handle(intent);
        }
        None
    }

    fn publish(&self, out: &mut PageSnapshot) {
        out.extended = self.snapshot();
    }

    fn view(snapshot: &FrameSnapshot, ui: &mut Ui<'_, '_>) {
        declare(snapshot, ui);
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
        self.scroll.tick(step_ms);
    }

    fn on_hide(&mut self) {
        self.scroll.reset();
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
                    .modal(),
                move |canvas, rect, screen| {
                    keyboard::draw(canvas, rect, w.text, Theme::of(screen.theme));
                },
            );
            return;
        }
        page::scroller(ui, w.area, |ui| {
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
