//! The extended-widget page: the search field, the filter chips, the form and number fields,
//! and the keypad that shows what a pad cell reports.

#[cfg(test)]
mod tests;

use iot_core::ui::{Either, Mount, Ui};

use crate::shared::i18n::Msg;
use crate::shared::intent::BusinessIntent;
use crate::shared::model::DeviceState;
use crate::shared::page::{self, Body, CONTENT_W, Caption, Scroller, Title};
use crate::shared::snapshot::{ExtendedSnapshot, FrameSnapshot, PageSnapshot};
use crate::shared::ui::foundation::state::State;
use crate::shared::ui::foundation::tag::Tag;
use crate::shared::ui::interaction::controller::Controller;
use crate::shared::ui::widgets::keyboard::{self, FIELD_BYTES};
use crate::shared::ui::widgets::keypad;
use crate::shared::ui::widgets::{FilterChips, FormField, Keypad, NumberField, SearchField};

use super::{LocalPage, Service};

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtendedBody {
    view: ExtendedSnapshot,
    field: keyboard::Field<FIELD_BYTES>,
    keypad: keypad::KeypadState,
}

pub type ExtendedPage = crate::services::ScrollPage<ExtendedBody, 1>;

impl Default for ExtendedBody {
    fn default() -> Self {
        Self {
            view: ExtendedSnapshot {
                chips: 1,
                number: 3,
                ..ExtendedSnapshot::default()
            },
            field: keyboard::Field::default(),
            keypad: keypad::KeypadState::default(),
        }
    }
}

impl ExtendedBody {
    fn tap(&mut self, action: Action) {
        match action {
            Action::Search => self.field.toggle(),
            Action::Chip0 => self.view.chips ^= 1,
            Action::Chip1 => self.view.chips ^= 2,
            Action::Chip2 => self.view.chips ^= 4,
            Action::Form => self.view.form_error = !self.view.form_error,
            Action::Dec => self.view.number = self.view.number.saturating_sub(1),
            Action::Inc => self.view.number = self.view.number.saturating_add(1),
        }
    }
}

impl Service for ExtendedBody {}

impl LocalPage for ExtendedBody {
    fn controllers(&mut self) -> impl Controller + '_ {
        (&mut self.field, &mut self.keypad)
    }

    fn on_action(&mut self, tag: u16, _value: u16, _state: &DeviceState) -> Option<BusinessIntent> {
        if let Some(action) = Action::from_tag(tag) {
            self.tap(action);
        }
        None
    }

    fn publish(&self, pages: &mut PageSnapshot) {
        pages.extended = ExtendedSnapshot {
            focus: self.field.focused(),
            text: self.field.text(),
            key: self.keypad.key(),
            ..self.view
        };
    }

    fn view(snapshot: &FrameSnapshot, ui: &mut Ui<'_, '_>) {
        let lang = snapshot.lang;
        let w = snapshot.pages.extended;
        let theme = page::theme(snapshot);
        ui.focus(if w.focus { Action::Search.tag() } else { 0 });
        ui.add(Body((
            Title(Msg::ExtendedTitle.bytes(lang)),
            Either::pick(
                w.focus,
                || {
                    Mount::new(move |ui: &mut Ui<'_, '_>| {
                        page::typing(
                            ui,
                            true,
                            |ui| {
                                ui.add(
                                    SearchField::new(w.text.as_bytes(), Msg::Search.bytes(lang))
                                        .width(CONTENT_W)
                                        .tag(Action::Search.tag()),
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
                            Caption::new(Msg::CapSearch.bytes(lang), theme),
                            SearchField::new(w.text.as_bytes(), Msg::Search.bytes(lang))
                                .width(CONTENT_W)
                                .tag(Action::Search.tag()),
                            Caption::new(Msg::CapChips.bytes(lang), theme),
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
                            Caption::new(Msg::CapForm.bytes(lang), theme),
                            FormField::new(
                                Msg::Name.bytes(lang),
                                w.text.as_bytes(),
                                Msg::Mail.bytes(lang),
                            )
                            .state(State::NONE.then(State::ERROR, w.form_error))
                            .width(CONTENT_W)
                            .tag(Action::Form.tag()),
                            Caption::new(Msg::CapNumber.bytes(lang), theme),
                            NumberField::new(w.number, [Action::Dec.tag(), Action::Inc.tag()]),
                            Caption::new(Msg::CapKeypad.bytes(lang), theme),
                            Keypad::new(w.key).width(CONTENT_W).height(KEYPAD_H),
                            Mount::new(move |ui: &mut Ui<'_, '_>| {
                                let key: &[u8] = match w.key {
                                    Some(cell) => {
                                        let column = usize::from(cell % 3);
                                        &keypad::KEYS[usize::from(cell / 3)][column..column + 1]
                                    }
                                    None => b"-",
                                };
                                page::reading(ui, Msg::Key.bytes(lang), key);
                            }),
                        ),
                    )
                },
            ),
        )));
    }
}
