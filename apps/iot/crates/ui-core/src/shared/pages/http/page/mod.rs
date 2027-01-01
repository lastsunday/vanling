//! The HTTP test page: an address field, a candidate dropdown, and the buttons that send one
//! request or the whole list.

use crate::drivers::http::{HttpError, URL_BYTES, Url};
use crate::ui::panel::{GLYPH, LINE, TOUCH_MIN};
use crate::ui::text::{fit, write_u16};
use crate::ui::{Canvas, Children, Color, Either, Rect, Row, Style};

use super::env::http_url;
use crate::shared::i18n::{Lang, Msg};
use crate::shared::intent::{BusinessIntent, HttpIntent};
use crate::shared::model::{DeviceState, FetchReport, GATEWAY_ROW, HTTP_CANDIDATES, HttpState};
use crate::shared::page::{self, Body, Scroller, Title};
use crate::shared::pages::layer::{LocalPage, ScrollPage, Service};
use crate::shared::snapshot::{FrameSnapshot, HttpSnapshot, PageContext, PageSnapshot};
use crate::shared::ui::foundation::state::State;
use crate::shared::ui::foundation::tag::Tag;
use crate::shared::ui::foundation::theme::{ButtonKind, Theme};
use crate::shared::ui::interaction::controller::Controller;
use crate::shared::ui::widgets::http_report::{
    HTTP_BYTES, format_batch, format_http, format_http_row,
};
use crate::shared::ui::widgets::keyboard::{self, Field};
use crate::shared::ui::widgets::{Button, Combobox, Paint, TextField, spinner};

pub type HttpPage = ScrollPage<HttpBody, 1>;

const GAP: i16 = 6;
const ROW_H: i16 = LINE as i16 + 2;
const TABLE_H: i16 = HTTP_CANDIDATES as i16 * ROW_H;
const INDEX_W: i16 = 2 * GLYPH as i16 + 4;
const STATUS_W: i16 = 18 * GLYPH as i16;
const SPIN_MS: u16 = 120;

const fn button_width(width: i16) -> i16 {
    (width - 3 * GAP) / 4
}

const fn address_width(width: i16) -> i16 {
    width - INDEX_W - STATUS_W
}

const _: () = assert!(
    button_width(page::CONTENT_W) >= TOUCH_MIN as i16,
    "a button is smaller than a finger"
);
const _: () = assert!(
    address_width(page::CONTENT_W) > 0,
    "the table has no address column"
);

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
    pub field: Field<URL_BYTES>,
    pub open: bool,
    pub invalid: bool,
    pub spinner: u8,
    pub spin_ms: u16,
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
    pub fn pick(&mut self, row: u8, state: &DeviceState) {
        let index = usize::from(row);
        if index >= usize::from(state.http.count) || state.http.candidates[index].is_empty() {
            return;
        }
        self.field.set(state.http.candidates[index].as_bytes());
        self.open = false;
        self.invalid = false;
    }

    pub fn get(&mut self, state: &DeviceState) -> Option<BusinessIntent> {
        if state.http.is_running() {
            return (!state.http.is_batch()).then_some(BusinessIntent::Http(HttpIntent::Stop));
        }
        let url = self.field_url();
        self.invalid = url.is_none();
        url.map(|url| BusinessIntent::Http(HttpIntent::Get(url)))
    }

    pub fn check(&self, state: &DeviceState) -> Option<BusinessIntent> {
        if state.http.is_running() {
            return state
                .http
                .is_batch()
                .then_some(BusinessIntent::Http(HttpIntent::Stop));
        }
        (!state.http.candidates[GATEWAY_ROW].is_empty())
            .then_some(BusinessIntent::Http(HttpIntent::CheckAll))
    }

    pub fn add(&mut self, state: &DeviceState) -> Option<BusinessIntent> {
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

    pub fn delete(&mut self, state: &DeviceState) -> Option<BusinessIntent> {
        if state.http.is_running() {
            return None;
        }
        let url = self.field_url()?;
        let row = state.http.row_of(url.as_bytes())?;
        (row as usize != GATEWAY_ROW).then_some(BusinessIntent::Http(HttpIntent::Remove(url)))
    }

    pub fn field_url(&self) -> Option<Url> {
        Url::parse(core::str::from_utf8(self.field.text().as_bytes()).ok()?)
    }

    pub fn snapshot(&self) -> HttpSnapshot {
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
        Either::new(
            !w.focused,
            Body((
                Title(t(Msg::PageHttp)),
                Scroller::new(snapshot.pages.scroll.first(), controls(snapshot, w, lang)),
            )),
            editor(w, lang),
        )
    }
}

fn controls(snapshot: &FrameSnapshot, w: &HttpSnapshot, lang: Lang) -> impl Children {
    let http = &snapshot.http;
    let theme = page::theme(snapshot);
    let frame = w.spinner;
    let invalid = w.invalid;
    (
        TextField::new(w.text.as_bytes())
            .tag(Action::Field.tag())
            .fill(),
        buttons(*http, w, lang),
        combobox(http, w, lang),
        result_paint(*http, theme, frame, invalid, lang),
        table_paint(*http, theme, frame),
    )
}

fn buttons(http: HttpState, w: &HttpSnapshot, lang: Lang) -> impl Children {
    let t = move |msg: Msg| msg.bytes(lang);
    let running = http.is_running();
    let batch = http.is_batch();
    let selected = http.row_of(w.text.as_bytes());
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
    let get_state = State::NONE.then(State::DISABLED, (running && batch) || (empty && !running));
    let gateway_missing = http.candidates[GATEWAY_ROW].is_empty();
    let check_state = State::NONE.then(State::DISABLED, gateway_missing || (running && !batch));
    let del_ready = selected.is_some_and(|row| {
        usize::from(row) != GATEWAY_ROW && !http.candidates[usize::from(row)].is_empty()
    });
    let del_state = State::NONE.then(State::DISABLED, running || !del_ready);
    Row::new(
        Style::new().gap(GAP).middle(),
        (
            page::sized(
                Button::new(get_label)
                    .tag(Action::Get.tag())
                    .state(get_state),
                button_width,
            ),
            page::sized(
                Button::new(t(Msg::ControlAdd))
                    .kind(ButtonKind::Outlined)
                    .tag(Action::Add.tag())
                    .state(add_state),
                button_width,
            ),
            page::sized(
                Button::new(check_label)
                    .kind(ButtonKind::Outlined)
                    .tag(Action::Check.tag())
                    .state(check_state),
                button_width,
            ),
            page::sized(
                Button::new(t(Msg::ControlDelete))
                    .kind(ButtonKind::Outlined)
                    .tag(Action::Delete.tag())
                    .state(del_state),
                button_width,
            ),
        ),
    )
}

fn combobox(http: &HttpState, w: &HttpSnapshot, lang: Lang) -> impl Children {
    let t = move |msg: Msg| msg.bytes(lang);
    let selected = http.row_of(w.text.as_bytes());
    let query: &[u8] = match selected {
        Some(row) => http.candidates[usize::from(row)].as_bytes(),
        None => t(Msg::Choose),
    };
    let options: [&[u8]; HTTP_CANDIDATES] = core::array::from_fn(|index| {
        if index >= usize::from(http.count) {
            b""
        } else if http.candidates[index].is_empty() {
            b"-"
        } else {
            http.candidates[index].as_bytes()
        }
    });
    Combobox::new(query, options)
        .selected(selected)
        .open(w.open)
        .field_tag(Action::Dropdown.tag())
        .tags(CANDIDATE_TAGS)
        .fill()
}

fn result_paint(
    http: HttpState,
    theme: Theme,
    frame: u8,
    invalid: bool,
    lang: Lang,
) -> impl Children {
    Paint::new(
        Style::new()
            .width_len(crate::shared::page::FILL)
            .height(LINE as i16),
        move |canvas, rect, _screen| {
            draw_result(canvas, rect, theme, http, frame, invalid, lang);
        },
    )
}

fn table_paint(http: HttpState, theme: Theme, frame: u8) -> impl Children {
    Paint::new(
        Style::new()
            .width_len(crate::shared::page::FILL)
            .height(TABLE_H),
        move |canvas, rect, _screen| {
            draw_table(canvas, rect, theme, http, frame);
        },
    )
}

fn editor(w: &HttpSnapshot, lang: Lang) -> impl Children {
    let hint: &'static [u8] = if w.invalid {
        b"HTTP ERR URL"
    } else {
        Msg::HttpUrl.bytes(lang)
    };
    keyboard::Editor::new(
        page::Fit(
            TextField::new(w.text.as_bytes())
                .tag(Action::Field.tag())
                .caret(w.text.cursor())
                .hint(hint)
                .invalid(w.invalid),
        ),
        w.text,
    )
}

fn draw_result(
    canvas: &mut Canvas<'_>,
    rect: Rect,
    theme: Theme,
    http: HttpState,
    frame: u8,
    invalid: bool,
    lang: Lang,
) {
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
        canvas.set_color(Some(report_color(answer.outcome, &theme)));
        canvas.draw_text(
            format_http(answer.outcome, Some(answer.ms), &mut text),
            x,
            y,
        );
    }
    canvas.set_color(None);
}

fn draw_table(canvas: &mut Canvas<'_>, rect: Rect, theme: Theme, http: HttpState, frame: u8) {
    let x = rect.x.max(0) as usize;
    let top = rect.y.max(0) as usize;
    let right = rect.right() as isize;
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
        let shown = fit(url, address_width(rect.w as i16).max(0) as usize, &mut line);
        canvas.set_color(Some(theme.foreground));
        canvas.draw_text(shown, x + INDEX_W as usize, y);

        let status: &[u8];
        let color: Color;
        if http.row_in_flight(row as u8) {
            status = spinner::frame(frame);
            color = theme.accent;
        } else if let Some(answer) = http.results[row] {
            status = format_http_row(answer.outcome, Some(answer.ms), &mut status_buf);
            color = report_color(answer.outcome, &theme);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::route::PageId;
    use crate::shared::surface::{finish, headless};
    use crate::ui::panel::CONTENT_BOTTOM;

    #[test]
    fn the_url_editor_docks_the_field_above_the_keyboard() {
        for invalid in [false, true] {
            let snapshot = FrameSnapshot {
                page: PageId::Http,
                pages: PageSnapshot {
                    http_page: HttpSnapshot {
                        focused: true,
                        invalid,
                        ..Default::default()
                    },
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut ui = headless();
            HttpPage::view(&snapshot, &mut ui);
            finish(&mut ui);
            let layout = ui.geometry();
            let field = layout.rect(Action::Field.tag()).expect("the url field");
            let keys = layout.rect(keyboard::TAG).expect("the keyboard");
            assert_eq!(field.y, 8);
            assert_eq!(field.h, 44);
            assert_eq!(field.bottom(), keys.y);
            assert_eq!(keys.h, i32::from(keyboard::H));
            assert_eq!(keys.bottom(), CONTENT_BOTTOM as i32);
        }
    }
}
