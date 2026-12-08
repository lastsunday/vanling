//! The HTTP test page: an address field, a candidate dropdown, and the buttons that send one
//! request or the whole list.

#[cfg(test)]
mod tests;

use iot_core::drivers::http::{HttpError, URL_BYTES, Url};
use iot_core::ui::panel::{GLYPH, LINE, TOUCH_MIN};
use iot_core::ui::text::{fit, write_u16};
use iot_core::ui::{Canvas, Children, Color, Either, Rect, Row, Screen, Style};

use crate::services::network::view::text::{
    HTTP_BYTES, format_batch, format_http, format_http_row,
};
use crate::shared::i18n::{Lang, Msg};
use crate::shared::intent::{BusinessIntent, HttpIntent};
use crate::shared::model::{DeviceState, FetchReport, GATEWAY_ROW, HTTP_CANDIDATES, HttpState};
use crate::shared::page::{Body, CONTENT_W, Scroller, Title};
use crate::shared::snapshot::{FrameSnapshot, HttpSnapshot, PageContext, PageSnapshot};
use crate::shared::ui::foundation::state::State;
use crate::shared::ui::foundation::tag::Tag;
use crate::shared::ui::foundation::theme::{ButtonKind, Theme};
use crate::shared::ui::interaction::controller::Controller;
use crate::shared::ui::widgets::keyboard::{self, Field};
use crate::shared::ui::widgets::{Button, Combobox, Paint, TextField, spinner};
use crate::state::env::http_url;

use crate::services::{LocalPage, ScrollPage, Service};

pub type HttpPage = ScrollPage<HttpBody, 1>;

const GAP: i16 = 6;
const BUTTON_W: i16 = (CONTENT_W - 3 * GAP) / 4;
const ROW_H: i16 = LINE as i16 + 2;
const TABLE_H: i16 = HTTP_CANDIDATES as i16 * ROW_H;
const INDEX_W: i16 = 2 * GLYPH as i16 + 4;
const STATUS_W: i16 = 18 * GLYPH as i16;
const ADDRESS_W: i16 = CONTENT_W - INDEX_W - STATUS_W;
const SPIN_MS: u16 = 120;

const _: () = assert!(
    BUTTON_W >= TOUCH_MIN as i16,
    "a button is smaller than a finger"
);
const _: () = assert!(ADDRESS_W > 0, "the table has no address column");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
enum Action {
    Field = 1,
    Get,
    Add,
    Check,
    Delete,
    Dropdown,
    Candidate0,
    Candidate1,
    Candidate2,
    Candidate3,
    Candidate4,
    Candidate5,
}

impl Tag for Action {
    const ALL: &'static [Self] = &[
        Self::Field,
        Self::Get,
        Self::Add,
        Self::Check,
        Self::Delete,
        Self::Dropdown,
        Self::Candidate0,
        Self::Candidate1,
        Self::Candidate2,
        Self::Candidate3,
        Self::Candidate4,
        Self::Candidate5,
    ];

    fn tag(self) -> u16 {
        self as u16
    }
}

const CANDIDATE_TAGS: [u16; HTTP_CANDIDATES] = [
    Action::Candidate0 as u16,
    Action::Candidate1 as u16,
    Action::Candidate2 as u16,
    Action::Candidate3 as u16,
    Action::Candidate4 as u16,
    Action::Candidate5 as u16,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HttpBody {
    field: Field<URL_BYTES>,
    open: bool,
    invalid: bool,
    spinner: u8,
    spin_ms: u16,
}

impl Default for HttpBody {
    fn default() -> Self {
        let mut field = Field::new(Action::Field.tag());
        if let Some(url) = http_url() {
            field.set(url.as_bytes());
        }
        Self {
            field,
            open: false,
            invalid: false,
            spinner: 0,
            spin_ms: 0,
        }
    }
}

impl HttpBody {
    /// A dropdown row: the address field takes its text, and nothing is sent.
    fn pick(&mut self, row: u8, state: &DeviceState) {
        let index = usize::from(row);
        if index >= usize::from(state.http.count) || state.http.candidates[index].is_empty() {
            return;
        }
        self.field.set(state.http.candidates[index].as_bytes());
        self.open = false;
        self.invalid = false;
    }

    fn get(&mut self, state: &DeviceState) -> Option<BusinessIntent> {
        if state.http.is_running() {
            return (!state.http.is_batch()).then_some(BusinessIntent::Http(HttpIntent::Stop));
        }
        let url = self.field_url();
        self.invalid = url.is_none();
        url.map(|url| BusinessIntent::Http(HttpIntent::Get(url)))
    }

    fn check(&self, state: &DeviceState) -> Option<BusinessIntent> {
        if state.http.is_running() {
            return state
                .http
                .is_batch()
                .then_some(BusinessIntent::Http(HttpIntent::Stop));
        }
        (!state.http.candidates[GATEWAY_ROW].is_empty())
            .then_some(BusinessIntent::Http(HttpIntent::CheckAll))
    }

    fn add(&mut self, state: &DeviceState) -> Option<BusinessIntent> {
        if state.http.is_running() {
            return None;
        }
        let Some(url) = self.field_url() else {
            self.invalid = true;
            return None;
        };
        self.invalid = false;
        self.open = false;
        Some(BusinessIntent::Http(HttpIntent::Add(url)))
    }

    fn delete(&mut self, state: &DeviceState) -> Option<BusinessIntent> {
        if state.http.is_running() {
            return None;
        }
        let url = self.field_url()?;
        let row = state.http.row_of(url.as_bytes())?;
        (row as usize != GATEWAY_ROW).then_some(BusinessIntent::Http(HttpIntent::Remove(url)))
    }

    fn field_url(&self) -> Option<Url> {
        Url::parse(core::str::from_utf8(self.field.text().as_bytes()).ok()?)
    }

    fn snapshot(&self) -> HttpSnapshot {
        HttpSnapshot {
            text: self.field.text(),
            focused: self.field.focused(),
            open: self.open,
            invalid: self.invalid,
            spinner: self.spinner,
        }
    }
}

impl Service for HttpBody {}

impl LocalPage for HttpBody {
    fn controllers(&mut self) -> impl Controller + '_ {
        &mut self.field
    }

    fn on_action(&mut self, tag: u16, _value: u16, state: &DeviceState) -> Option<BusinessIntent> {
        match Action::from_tag(tag)? {
            Action::Field => {
                if !self.field.focused() {
                    self.field.toggle();
                }
                None
            }
            Action::Get => self.get(state),
            Action::Add => self.add(state),
            Action::Check => self.check(state),
            Action::Delete => self.delete(state),
            Action::Dropdown => {
                self.open = !self.open;
                None
            }
            Action::Candidate0 => {
                self.pick(0, state);
                None
            }
            Action::Candidate1 => {
                self.pick(1, state);
                None
            }
            Action::Candidate2 => {
                self.pick(2, state);
                None
            }
            Action::Candidate3 => {
                self.pick(3, state);
                None
            }
            Action::Candidate4 => {
                self.pick(4, state);
                None
            }
            Action::Candidate5 => {
                self.pick(5, state);
                None
            }
        }
    }

    fn publish(&self, pages: &mut PageSnapshot) {
        pages.http_page = self.snapshot();
    }

    fn focus(snapshot: &FrameSnapshot) -> u16 {
        let page = snapshot.pages.http_page;
        if page.focused { Action::Field.tag() } else { 0 }
    }

    fn on_tick(&mut self, step_ms: u16) {
        self.spin_ms += step_ms;
        if self.spin_ms >= SPIN_MS {
            self.spin_ms -= SPIN_MS;
            self.spinner = self.spinner.wrapping_add(1);
        }
    }

    fn root(ctx: &PageContext<'_>) -> impl Children {
        let snapshot = ctx.snapshot;
        let lang = snapshot.lang;
        let t = move |msg: Msg| msg.bytes(lang);
        let w = &snapshot.pages.http_page;
        let http = snapshot.http;
        let running = http.is_running();
        let batch = http.is_batch();
        let selected = http.row_of(w.text.as_bytes());
        let query: &[u8] = match selected {
            Some(row) => snapshot.http.candidates[usize::from(row)].as_bytes(),
            None => t(Msg::Choose),
        };
        let options: [&[u8]; HTTP_CANDIDATES] = core::array::from_fn(|index| {
            if index >= usize::from(http.count) {
                b""
            } else if snapshot.http.candidates[index].is_empty() {
                b"-"
            } else {
                snapshot.http.candidates[index].as_bytes()
            }
        });
        let get_label = if running && !batch {
            t(Msg::ControlStop)
        } else if running {
            t(Msg::Loading)
        } else {
            t(Msg::ControlGet)
        };
        let check_label = if batch {
            t(Msg::ControlStop)
        } else {
            t(Msg::ControlCheck)
        };
        let empty = w.text.as_bytes().is_empty();
        let add_state = State::NONE.then(State::DISABLED, running || empty);
        let get_state =
            State::NONE.then(State::DISABLED, (running && batch) || (empty && !running));
        let gateway_missing = http.candidates[GATEWAY_ROW].is_empty();
        let check_state = State::NONE.then(State::DISABLED, gateway_missing || (running && !batch));
        let del_ready = selected.is_some_and(|row| {
            usize::from(row) != GATEWAY_ROW && !http.candidates[usize::from(row)].is_empty()
        });
        let del_state = State::NONE.then(State::DISABLED, running || !del_ready);
        let frame = w.spinner;
        let invalid = w.invalid;
        Body(Either::new(
            !w.focused,
            (
                Title(t(Msg::PageHttp)),
                Scroller::new(
                    snapshot.pages.scroll.first(),
                    (
                        TextField::new(w.text.as_bytes())
                            .tag(Action::Field.tag())
                            .width(CONTENT_W),
                        Row::new(
                            Style::new().gap(GAP).middle(),
                            (
                                Button::new(get_label)
                                    .tag(Action::Get.tag())
                                    .width(BUTTON_W)
                                    .state(get_state),
                                Button::new(t(Msg::ControlAdd))
                                    .kind(ButtonKind::Outlined)
                                    .tag(Action::Add.tag())
                                    .width(BUTTON_W)
                                    .state(add_state),
                                Button::new(check_label)
                                    .kind(ButtonKind::Outlined)
                                    .tag(Action::Check.tag())
                                    .width(BUTTON_W)
                                    .state(check_state),
                                Button::new(t(Msg::ControlDelete))
                                    .kind(ButtonKind::Outlined)
                                    .tag(Action::Delete.tag())
                                    .width(BUTTON_W)
                                    .state(del_state),
                            ),
                        ),
                        Combobox::new(query, options)
                            .selected(selected)
                            .open(w.open)
                            .field_tag(Action::Dropdown.tag())
                            .tags(CANDIDATE_TAGS)
                            .width(CONTENT_W),
                        Paint::new(
                            Style::new().width(CONTENT_W).height(LINE as i16),
                            move |canvas, rect, screen| {
                                draw_result(canvas, rect, screen, http, frame, invalid, lang);
                            },
                        ),
                        Paint::new(
                            Style::new().width(CONTENT_W).height(TABLE_H),
                            move |canvas, rect, screen| {
                                draw_table(canvas, rect, screen, http, frame);
                            },
                        ),
                    ),
                ),
            ),
            (
                TextField::new(w.text.as_bytes())
                    .tag(Action::Field.tag())
                    .width(CONTENT_W)
                    .caret(w.text.cursor()),
                keyboard::Keyboard::new(w.text)
                    .width(CONTENT_W)
                    .z(10)
                    .docked(),
            ),
        ))
    }
}

fn draw_result(
    canvas: &mut Canvas<'_>,
    rect: Rect,
    screen: Screen,
    http: HttpState,
    frame: u8,
    invalid: bool,
    lang: Lang,
) {
    let theme = Theme::of(screen.theme);
    let x = rect.x.max(0) as usize;
    let y = rect.y.max(0) as usize;
    let mut text = [0u8; HTTP_BYTES];
    if http.is_running() {
        canvas.set_color(Some(theme.accent));
        canvas.draw_text(spinner::frame(frame), x, y);
        let label = match http.batch_result() {
            Some(tally) => format_batch(tally.answered, tally.total, &mut text),
            None => Msg::Loading.bytes(lang),
        };
        canvas.draw_text(label, x + 2 * GLYPH, y);
    } else if invalid {
        canvas.set_color(Some(theme.danger));
        canvas.draw_text(
            format_http(FetchReport::Failed(HttpError::BadUrl), None, &mut text),
            x,
            y,
        );
    } else if let Some(tally) = http.batch_result() {
        canvas.set_color(Some(if tally.answered == tally.total {
            theme.success
        } else {
            theme.danger
        }));
        canvas.draw_text(format_batch(tally.answered, tally.total, &mut text), x, y);
    } else if let Some(answer) = http.last {
        canvas.set_color(Some(report_color(answer.outcome, theme)));
        canvas.draw_text(
            format_http(answer.outcome, Some(answer.ms), &mut text),
            x,
            y,
        );
    }
    canvas.set_color(None);
}

fn draw_table(canvas: &mut Canvas<'_>, rect: Rect, screen: Screen, http: HttpState, frame: u8) {
    let theme = Theme::of(screen.theme);
    let x = rect.x.max(0) as usize;
    let top = rect.y.max(0) as usize;
    let right = (x + CONTENT_W as usize) as isize;
    let mut status_buf = [0u8; HTTP_BYTES];
    for row in 0..usize::from(http.count) {
        let y = top + row * ROW_H as usize;

        let mut index = [0u8; 2];
        let n = write_u16(row as u16 + 1, &mut index, 0);
        canvas.set_color(Some(theme.muted));
        canvas.draw_text(&index[..n], x, y);

        let url = if http.candidates[row].is_empty() {
            "-"
        } else {
            core::str::from_utf8(http.candidates[row].as_bytes()).unwrap_or("")
        };
        let mut line = [0u8; URL_BYTES];
        let shown = fit(url, ADDRESS_W as usize, &mut line);
        canvas.set_color(Some(theme.foreground));
        canvas.draw_text(shown, x + INDEX_W as usize, y);

        let status: &[u8];
        let color: Color;
        if http.row_in_flight(row as u8) {
            status = spinner::frame(frame);
            color = theme.accent;
        } else if let Some(answer) = http.results[row] {
            status = format_http_row(answer.outcome, Some(answer.ms), &mut status_buf);
            color = report_color(answer.outcome, theme);
        } else {
            status = b"-";
            color = theme.muted;
        }
        canvas.set_color(Some(color));
        canvas.draw_text_right(status, right, y);
    }
    canvas.set_color(None);
}

fn report_color(report: FetchReport, theme: &Theme) -> Color {
    match report {
        FetchReport::Done { .. } => theme.success,
        FetchReport::Failed(_) => theme.danger,
    }
}
