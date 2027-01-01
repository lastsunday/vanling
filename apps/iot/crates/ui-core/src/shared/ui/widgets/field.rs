//! A one-line value with a border, and the same box with a choice arrow.

use crate::drivers::input::GestureEvent;
use crate::ui::font::Face;
use crate::ui::panel::{LINE, TOUCH_MIN};
use crate::ui::{ColorId, Hit, NodeId, Style, Ui, Widget};

use crate::shared::intent::GestureIntent;
use crate::shared::ui::foundation::role;
use crate::shared::ui::foundation::selection::Selection;
use crate::shared::ui::foundation::state::State;
use crate::shared::ui::foundation::theme::Theme;

#[derive(Clone, Copy, Debug)]
pub struct TextField<'a> {
    value: &'a [u8],
    hint: &'a [u8],
    invalid: bool,
    selection: Option<Selection>,
    caret: Option<usize>,
    width: i16,
    tag: u16,
    theme: Option<&'a Theme>,
}

impl<'a> TextField<'a> {
    pub const fn new(value: &'a [u8]) -> Self {
        Self {
            value,
            hint: b"",
            invalid: false,
            selection: None,
            caret: None,
            width: 0,
            tag: 0,
            theme: None,
        }
    }

    pub const fn width(mut self, width: i16) -> Self {
        self.width = width;
        self
    }

    pub const fn tag(mut self, tag: u16) -> Self {
        self.tag = tag;
        self
    }

    /// A line inside the field box: its label, or the validation status while invalid.
    pub const fn hint(mut self, hint: &'a [u8]) -> Self {
        self.hint = hint;
        self
    }

    /// Paints the border and hint in the danger role without changing the field's size.
    pub const fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }

    pub const fn selection(mut self, selection: Option<Selection>) -> Self {
        self.selection = selection;
        self
    }

    /// The byte offset the caret sits at; drawn only without a selection.
    pub const fn caret(mut self, offset: usize) -> Self {
        self.caret = Some(offset);
        self
    }

    pub const fn theme(mut self, theme: &'a Theme) -> Self {
        self.theme = Some(theme);
        self
    }
}

impl Widget for TextField<'_> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let theme = self.theme.unwrap_or_else(|| Theme::of(ui.screen().theme));
        let focused = ui.is_focused(self.tag);
        let state = State::NONE
            .then(State::FOCUSED, focused)
            .then(State::ERROR, self.invalid);
        let mut box_style = theme.field(ui, state).tag(self.tag);
        if !self.hint.is_empty() {
            box_style = box_style.gap(2);
        }
        if self.tag != 0 {
            box_style = box_style.focusable();
        }
        if focused {
            box_style = box_style.interact(role::TEXT, 0, 0);
        }
        if self.width > 0 {
            box_style = box_style.width(self.width);
        }
        let fg = theme.label(ui, state);
        let bg = ui.color(theme.selection);
        let accent = ui.color(theme.accent);
        let selecting = self.selection.is_some();
        let handles = (focused && selecting)
            .then(|| self.selection.map(|sel| (sel.start(), sel.end())))
            .flatten();
        ui.column(box_style, |ui| {
            ui.row(Style::new().nowrap(), |ui| {
                run(ui, self.value, self.selection, fg, bg);
                if focused
                    && !selecting
                    && let Some(at) = self.caret
                {
                    caret_of(ui, self.value, at, fg);
                }
            });
            if !self.hint.is_empty() {
                let hint = if self.invalid {
                    ui.color(theme.danger)
                } else {
                    ui.color(theme.muted)
                };
                ui.text(self.hint, Style::new().nowrap().color(hint));
            }
            let Some((start, end)) = handles else {
                return;
            };
            handles_of(ui, self.value, start, end, 0, accent);
        })
    }
}

/// The two bars a focused field draws on a selection's ends. `base` is the run's own x inside
/// the box, for a field that puts a mark before it.
pub fn handles_of(
    ui: &mut Ui<'_, '_>,
    value: &[u8],
    start: usize,
    end: usize,
    base: i16,
    accent: ColorId,
) {
    for offset in [start, end] {
        let x = base + handle_x(value, offset);
        ui.node(
            Style::new()
                .absolute()
                .left(x - 1)
                .top(0)
                .width(2)
                .height(TOUCH_MIN as i16 - 2)
                .radius(1)
                .background(accent),
        );
    }
}

/// The content x a byte offset sits at, for the handles that straddle a selection's ends.
fn handle_x(value: &[u8], offset: usize) -> i16 {
    let offset = offset.min(value.len());
    let face = Face::new();
    let mut x = 0i16;
    for ch in core::str::from_utf8(&value[..offset]).unwrap_or("").chars() {
        x += face.advance(ch) as i16;
    }
    x
}

/// A 1 px caret at byte `offset`, inside the row that draws the value.
pub fn caret_of(ui: &mut Ui<'_, '_>, value: &[u8], offset: usize, color: ColorId) {
    ui.node(
        Style::new()
            .absolute()
            .left(handle_x(value, offset))
            .top(0)
            .width(1)
            .height(LINE as i16)
            .background(color),
    );
}

/// The field's press, drag and hold, read against its own box. A swipe that starts on the
/// value is the field's lift, not the page's scroll: dragging one selection end quickly must
/// not fling the content out from under it.
pub fn resolve(hit: Hit, gesture: &GestureEvent) -> Option<GestureIntent> {
    match gesture {
        GestureEvent::Press { id, x, y } => Some(GestureIntent::Press {
            id: *id,
            tag: hit.tag,
            value: 0,
            x: *x,
            y: *y,
            rect: hit.rect,
        }),
        GestureEvent::Drag { id, x, y, at_ms } => Some(GestureIntent::Drag {
            id: *id,
            tag: hit.tag,
            x: *x,
            y: *y,
            at_ms: *at_ms,
            rect: hit.rect,
        }),
        GestureEvent::LongPress { id, x, y, .. } => Some(GestureIntent::Hold {
            id: *id,
            tag: hit.tag,
            x: *x,
            y: *y,
            rect: hit.rect,
        }),
        GestureEvent::Tap { id, .. } | GestureEvent::Swipe { id, .. } => Some(GestureIntent::Tap {
            id: *id,
            tag: hit.tag,
            value: 0,
            rect: hit.rect,
        }),
        _ => None,
    }
}

/// Draws a field's value, the selected bytes on their own paper.
pub fn run(
    ui: &mut Ui<'_, '_>,
    value: &[u8],
    selection: Option<Selection>,
    fg: ColorId,
    bg: ColorId,
) {
    let range = selection
        .map(Selection::range)
        .filter(|(start, end)| start < end && *end <= value.len());
    let Some((start, end)) = range else {
        ui.text(value, Style::new().nowrap().color(fg));
        return;
    };
    if start > 0 {
        ui.text(&value[..start], Style::new().nowrap().color(fg));
    }
    ui.text(
        &value[start..end],
        Style::new().nowrap().color(fg).background(bg),
    );
    if end < value.len() {
        ui.text(&value[end..], Style::new().nowrap().color(fg));
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Select<'a> {
    value: &'a [u8],
    width: i16,
    tag: u16,
    value_index: u8,
    theme: Option<&'a Theme>,
}

impl<'a> Select<'a> {
    pub const fn new(value: &'a [u8]) -> Self {
        Self {
            value,
            width: 0,
            tag: 0,
            value_index: 0,
            theme: None,
        }
    }

    pub const fn value_index(mut self, value_index: u8) -> Self {
        self.value_index = value_index;
        self
    }

    pub const fn width(mut self, width: i16) -> Self {
        self.width = width;
        self
    }

    pub const fn tag(mut self, tag: u16) -> Self {
        self.tag = tag;
        self
    }

    pub const fn theme(mut self, theme: &'a Theme) -> Self {
        self.theme = Some(theme);
        self
    }
}

impl Widget for Select<'_> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let theme = self.theme.unwrap_or_else(|| Theme::of(ui.screen().theme));
        let mut box_style = theme.field(ui, State::NONE).tag(self.tag);
        if self.width > 0 {
            box_style = box_style.width(self.width);
        }
        let fg = theme.label(ui, State::NONE);
        let mut buf = [0u8; 32];
        let mut len = self.value.len().min(buf.len() - 2);
        buf[..len].copy_from_slice(&self.value[..len]);
        buf[len..len + 2].copy_from_slice(b" v");
        len += 2;
        ui.column(box_style, |ui| {
            ui.text(&buf[..len], Style::new().nowrap().color(fg));
        })
    }
}
