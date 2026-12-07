//! The extended-widget page: the input family, from the search field and keypad down to the
//! range, password, one-time code and combobox.

#[cfg(test)]
mod tests;

use iot_core::ui::{Children, Either, Row, Text};

use crate::shared::i18n::Msg;
use crate::shared::intent::{BusinessIntent, copy_intent};
use crate::shared::model::DeviceState;
use crate::shared::page::{self, Body, CONTENT_W, Caption, Scroller, Title};
use crate::shared::snapshot::{ExtendedSnapshot, FrameSnapshot, PageContext, PageSnapshot};
use crate::shared::ui::foundation::state::State;
use crate::shared::ui::foundation::tag::Tag;
use crate::shared::ui::interaction::controller::Controller;
use crate::shared::ui::widgets::keyboard::{self, FIELD_BYTES, Mode};
use crate::shared::ui::widgets::keypad;
use crate::shared::ui::widgets::{
    CandidateStrip, Combobox, FilterChips, FormField, Keypad, NumberField, OtpInput, PasswordField,
    RangeSlider, RangeState, SearchField, SelectionAction, SelectionBar, TextArea, search_field,
};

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
    Range,
    Password,
    Otp0,
    Otp1,
    Otp2,
    Otp3,
    ComboField,
    Combo0,
    Combo1,
    Combo2,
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
        Self::Range,
        Self::Password,
        Self::Otp0,
        Self::Otp1,
        Self::Otp2,
        Self::Otp3,
        Self::ComboField,
        Self::Combo0,
        Self::Combo1,
        Self::Combo2,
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
    range: RangeState,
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
            field: keyboard::Field::new(Action::Search.tag()).lead(search_field::lead()),
            keypad: keypad::KeypadState::default(),
            range: RangeState::new(20, 70, Action::Range.tag()),
        }
    }
}

impl ExtendedBody {
    fn tap(&mut self, action: Action) {
        match action {
            Action::Search => {
                if !self.field.focused() {
                    self.field.toggle();
                }
            }
            Action::Chip0 => self.view.chips ^= 1,
            Action::Chip1 => self.view.chips ^= 2,
            Action::Chip2 => self.view.chips ^= 4,
            Action::Form => self.view.form_error = !self.view.form_error,
            Action::Dec => self.view.number = self.view.number.saturating_sub(1),
            Action::Inc => self.view.number = self.view.number.saturating_add(1),
            Action::Range => {}
            Action::Password => self.view.reveal = !self.view.reveal,
            Action::Otp0 => self.view.otp_focus = Some(0),
            Action::Otp1 => self.view.otp_focus = Some(1),
            Action::Otp2 => self.view.otp_focus = Some(2),
            Action::Otp3 => self.view.otp_focus = Some(3),
            Action::ComboField => self.view.combo_open = !self.view.combo_open,
            Action::Combo0 => self.pick_combo(0),
            Action::Combo1 => self.pick_combo(1),
            Action::Combo2 => self.pick_combo(2),
        }
    }

    fn pick_combo(&mut self, row: u8) {
        self.view.combo = Some(row);
        self.view.combo_open = false;
    }

    fn snapshot(&self) -> ExtendedSnapshot {
        ExtendedSnapshot {
            focus: self.field.focused(),
            text: self.field.text(),
            key: self.keypad.key(),
            range_low: self.range.low(),
            range_high: self.range.high(),
            ..self.view
        }
    }

    /// The selection's bytes on the device clipboard; `None` when nothing is selected.
    fn copy(&self) -> Option<BusinessIntent> {
        Some(copy_intent(self.field.selected()?))
    }
}

impl Service for ExtendedBody {}

impl LocalPage for ExtendedBody {
    fn controllers(&mut self) -> impl Controller + '_ {
        (&mut self.field, &mut self.keypad, &mut self.range)
    }

    fn on_action(&mut self, tag: u16, _value: u16, state: &DeviceState) -> Option<BusinessIntent> {
        if let Some(action) = Action::from_tag(tag) {
            self.tap(action);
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
        pages.extended = self.snapshot();
    }

    fn root(ctx: &PageContext<'_>) -> impl Children {
        let snapshot = ctx.snapshot;
        let lang = snapshot.lang;
        let t = move |msg: Msg| msg.bytes(lang);
        let w = &snapshot.pages.extended;
        let key: &'static [u8] = match w.key {
            Some(cell) => {
                let column = usize::from(cell % 3);
                &keypad::KEYS[usize::from(cell / 3)][column..column + 1]
            }
            None => b"-",
        };
        let mode = w.text.mode();
        let copy = w.text.selected().is_some();
        let paste =
            !snapshot.clipboard.is_empty() && w.text.room_for(snapshot.clipboard.as_bytes());
        Body(Either::new(
            !w.focus,
            (
                Title(t(Msg::ExtendedTitle)),
                Scroller::new(
                    snapshot.pages.scroll.first(),
                    (
                        Caption::new(t(Msg::CapSearch)),
                        SearchField::new(w.text.as_bytes(), t(Msg::Search))
                            .width(CONTENT_W)
                            .tag(Action::Search.tag()),
                        Caption::new(t(Msg::CapChips)),
                        FilterChips::new(
                            [t(Msg::Filled), t(Msg::Outlined), t(Msg::Bare)],
                            [
                                Action::Chip0.tag(),
                                Action::Chip1.tag(),
                                Action::Chip2.tag(),
                            ],
                            w.chips,
                        ),
                        Caption::new(t(Msg::CapForm)),
                        FormField::new(t(Msg::Name), w.text.as_bytes(), t(Msg::Mail))
                            .state(State::NONE.then(State::ERROR, w.form_error))
                            .width(CONTENT_W)
                            .tag(Action::Form.tag()),
                        Caption::new(t(Msg::CapNumber)),
                        NumberField::new(w.number, [Action::Dec.tag(), Action::Inc.tag()]),
                        Caption::new(t(Msg::CapKeypad)),
                        Keypad::new(w.key).width(CONTENT_W).height(KEYPAD_H),
                        Row::new(
                            page::FIELD,
                            (Text::new(t(Msg::Key), page::RUN), Text::new(key, page::RUN)),
                        ),
                        Caption::new(t(Msg::CapRange)),
                        RangeSlider::new(w.range_low, w.range_high)
                            .width(CONTENT_W)
                            .tag(Action::Range.tag()),
                        Caption::new(t(Msg::CapPassword)),
                        PasswordField::new(b"secret")
                            .reveal(w.reveal)
                            .width(CONTENT_W)
                            .tag(Action::Password.tag()),
                        Caption::new(t(Msg::CapOtp)),
                        OtpInput::new([b'1', 0, b'3', 0])
                            .focus(w.otp_focus.map_or(4, usize::from))
                            .tags([
                                Action::Otp0.tag(),
                                Action::Otp1.tag(),
                                Action::Otp2.tag(),
                                Action::Otp3.tag(),
                            ])
                            .width(CONTENT_W),
                        Caption::new(t(Msg::CapTextArea)),
                        TextArea::new(b"one\ntwo").width(CONTENT_W),
                        Caption::new(t(Msg::CapCombobox)),
                        Combobox::new(
                            combo_query(w.combo, lang),
                            [t(Msg::On), t(Msg::Off), t(Msg::Choose)],
                        )
                        .selected(w.combo)
                        .open(w.combo_open)
                        .field_tag(Action::ComboField.tag())
                        .tags([
                            Action::Combo0.tag(),
                            Action::Combo1.tag(),
                            Action::Combo2.tag(),
                        ])
                        .width(CONTENT_W),
                    ),
                ),
            ),
            Either::new(
                mode == Mode::Selecting,
                (
                    SearchField::new(w.text.as_bytes(), t(Msg::Search))
                        .width(CONTENT_W)
                        .tag(Action::Search.tag())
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
                        SearchField::new(w.text.as_bytes(), t(Msg::Search))
                            .width(CONTENT_W)
                            .tag(Action::Search.tag())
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
        let w = snapshot.pages.extended;
        if w.focus { Action::Search.tag() } else { 0 }
    }
}

fn combo_query(row: Option<u8>, lang: crate::shared::i18n::Lang) -> &'static [u8] {
    match row {
        Some(0) => Msg::On.bytes(lang),
        Some(1) => Msg::Off.bytes(lang),
        Some(_) => Msg::Choose.bytes(lang),
        None => Msg::Search.bytes(lang),
    }
}
