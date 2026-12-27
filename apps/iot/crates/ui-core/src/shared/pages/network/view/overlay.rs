//! The overlay band: the confirmation, the setup announcement, and the join box.

use crate::drivers::network::{AccessPoint, LinkStatus};
use crate::shared::i18n::{Lang, Msg};
use crate::shared::model::{NetworkView, SetupWait};
use crate::shared::pages::network::controller::{ControlKind, answers, confirm_verb};
use crate::shared::pages::network::shape::{DIALOG_INSET, DialogChoice, Shape};
use crate::shared::pages::network::view::text::{
    DIALOG_BYTES, NAME_BYTES, body, control_label, format_joining_title, format_question,
    format_setup_notice_body, format_setup_pass, joining_body,
};
use crate::shared::ui::draw;
use crate::ui::Canvas;
use crate::ui::Rect;
use crate::ui::panel::ROW_PITCH;

/// A box over the list: a title, up to two lines under it, and optionally two answers along
/// its bottom edge. It owns where each part sits, so a caller hands it words only.
struct Dialog<'a> {
    pub title: &'a [u8],
    pub lines: [&'a [u8]; 2],
    pub line_count: usize,
    pub answers: Option<(&'a [u8], &'a [u8])>,
}

impl<'a> Dialog<'a> {
    pub fn new(title: &'a [u8]) -> Self {
        Self {
            title,
            lines: [b"", b""],
            line_count: 0,
            answers: None,
        }
    }

    /// One line under the title, in the order the box stacks them.
    pub fn line(mut self, line: &'a [u8]) -> Self {
        debug_assert!(
            self.line_count < self.lines.len(),
            "a dialog holds two lines"
        );
        self.lines[self.line_count] = line;
        self.line_count += 1;
        self
    }

    /// The two answers along the bottom edge: what keeps things as they are, and what acts.
    pub fn answers(mut self, keep: &'a [u8], act: &'a [u8]) -> Self {
        self.answers = Some((keep, act));
        self
    }

    pub fn draw(self, canvas: &mut Canvas<'_>) {
        let shape = Shape::from_canvas(canvas);
        canvas.fill_rect(Rect::new(
            shape.dialog_x() as i32,
            shape.dialog_top() as i32,
            shape.dialog_w() as i32,
            shape.dialog_h() as i32,
        ));
        let left = shape.dialog_x() + DIALOG_INSET;
        canvas.draw_text(self.title, left, shape.dialog_title_top());
        for (index, line) in self.lines[..self.line_count].iter().enumerate() {
            canvas.draw_text(line, left, shape.dialog_body_top() + index * ROW_PITCH);
        }
        let Some((keep, act)) = self.answers else {
            return;
        };
        for (choice, label) in [(DialogChoice::Keep, keep), (DialogChoice::Act, act)] {
            draw::cell(canvas, shape.dialog_answer_box(choice), label);
        }
    }
}

pub fn draw(
    canvas: &mut Canvas<'_>,
    lang: Lang,
    draft: NetworkView,
    link: LinkStatus,
    shown_ap: Option<AccessPoint>,
    mac: Option<[u8; 6]>,
) {
    if draft.confirm.is_some() {
        draw_confirm(canvas, lang, draft, link);
    } else if draft.setup_box_pending() {
        draw_setup_starting(canvas, lang, mac);
    } else if link.shows_setup_box() {
        draw_notice(canvas, lang, draft, link, mac);
    } else {
        draw_joining(canvas, lang, link, shown_ap);
    }
}

/// The box is on the glass the moment the panel asks for the access point, before the
/// radio has been reconfigured for it.
fn draw_setup_starting(canvas: &mut Canvas<'_>, lang: Lang, mac: Option<[u8; 6]>) {
    let t = move |msg: Msg| msg.bytes(lang);
    let mut name = [0u8; NAME_BYTES];
    Dialog::new(t(Msg::SetupMode))
        .line(format_setup_notice_body(mac, lang, &mut name))
        .line(t(Msg::SetupStarting))
        .draw(canvas);
}

fn draw_notice(
    canvas: &mut Canvas<'_>,
    lang: Lang,
    draft: NetworkView,
    link: LinkStatus,
    mac: Option<[u8; 6]>,
) {
    let t = move |msg: Msg| msg.bytes(lang);
    let answers = answers(link);
    let mut name = [0u8; NAME_BYTES];
    let mut pass = [0u8; NAME_BYTES];
    let asked = match draft.setup_wait {
        Some(SetupWait::Open(open)) => Some(open),
        _ => None,
    };
    let keep = if asked.is_some() {
        ControlKind::Wait
    } else {
        answers.keep.kind
    };
    let line = match asked {
        Some(true) => format_setup_pass(None, lang, &mut pass),
        Some(false) => t(Msg::SetupStarting),
        None => format_setup_pass(link.setup_password.as_ref(), lang, &mut pass),
    };
    Dialog::new(t(Msg::SetupMode))
        .line(format_setup_notice_body(mac, lang, &mut name))
        .line(line)
        .answers(
            control_label(keep, lang),
            control_label(answers.act.kind, lang),
        )
        .draw(canvas);
}

fn draw_joining(
    canvas: &mut Canvas<'_>,
    lang: Lang,
    link: LinkStatus,
    shown_ap: Option<AccessPoint>,
) {
    let mut title = [0u8; DIALOG_BYTES];
    let associated = link.ap.is_some();
    Dialog::new(format_joining_title(associated, shown_ap, lang, &mut title))
        .line(joining_body(associated, lang))
        .draw(canvas);
}

fn draw_confirm(canvas: &mut Canvas<'_>, lang: Lang, draft: NetworkView, link: LinkStatus) {
    let Some(confirm) = draft.confirm else {
        return;
    };
    let mut question = [0u8; DIALOG_BYTES];
    let title = format_question(confirm, link, lang, &mut question);
    Dialog::new(title)
        .line(body(confirm, lang))
        .answers(
            control_label(ControlKind::Keep, lang),
            control_label(confirm_verb(confirm), lang),
        )
        .draw(canvas);
}
