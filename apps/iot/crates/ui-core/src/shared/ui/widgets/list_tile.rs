//! One row of a list, drawn as a cell: four text slots and a selected fill.

use crate::ui::panel::ROW_PITCH;
use crate::ui::{Canvas, NodeId, Rect, SemanticKind, SemanticMark, Style, Ui, Widget};

use crate::shared::ui::foundation::slot::Slot;
use crate::shared::ui::foundation::state::State;
use crate::shared::ui::foundation::theme::Theme;

use super::paint;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ListTile<'a> {
    pub title: &'a [u8],
    pub subtitle: Option<&'a [u8]>,
    pub leading: Slot<'a>,
    pub trailing: Slot<'a>,
    pub state: State,
    pub dense: bool,
    pub height: i16,
    pub divider: bool,
    pub width: i16,
    pub tag: u16,
}

impl<'a> ListTile<'a> {
    pub const fn new(title: &'a [u8]) -> Self {
        Self {
            title,
            subtitle: None,
            leading: Slot::None,
            trailing: Slot::None,
            state: State::NONE,
            dense: false,
            height: 0,
            divider: false,
            width: 0,
            tag: 0,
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

    pub const fn subtitle(mut self, run: &'a [u8]) -> Self {
        self.subtitle = Some(run);
        self
    }

    pub const fn leading(mut self, slot: Slot<'a>) -> Self {
        self.leading = slot;
        self
    }

    pub const fn trailing(mut self, slot: Slot<'a>) -> Self {
        self.trailing = slot;
        self
    }

    pub const fn state(mut self, state: State) -> Self {
        self.state = state;
        self
    }

    pub const fn dense(mut self, dense: bool) -> Self {
        self.dense = dense;
        self
    }

    pub const fn height(mut self, height: i16) -> Self {
        self.height = height;
        self
    }

    pub const fn divider(mut self, divider: bool) -> Self {
        self.divider = divider;
        self
    }

    pub const fn box_height(self) -> i32 {
        if self.height > 0 {
            self.height as i32
        } else if self.dense {
            ROW_PITCH as i32
        } else {
            2 * ROW_PITCH as i32
        }
    }

    pub fn draw(self, canvas: &mut Canvas<'_>, rect: Rect, theme: &Theme) {
        if self.state.has(State::SELECTED) {
            canvas.set_color(Some(theme.selection));
            canvas.fill_rect(rect);
        }
        let fg = if self.state.has(State::DISABLED) {
            theme.muted
        } else {
            theme.foreground
        };
        let mut left = rect.x + 4;
        if !self.leading.is_none() {
            left += self.leading.draw(canvas, left, rect.y + 2, theme) + 4;
        }
        canvas.set_color(Some(fg));
        canvas.draw_text_signed(self.title, left as isize, (rect.y + 1).max(0) as usize);
        if let Some(subtitle) = self.subtitle {
            canvas.set_color(Some(theme.muted));
            canvas.draw_text_signed(
                subtitle,
                left as isize,
                (rect.y + ROW_PITCH as i32).max(0) as usize,
            );
        }
        if !self.trailing.is_none() {
            let width = self.trailing.width(canvas);
            self.trailing
                .draw(canvas, rect.right() - 4 - width, rect.y + 2, theme);
        }
        if self.divider {
            canvas.set_color(Some(theme.muted));
            canvas.draw_line(
                rect.x as isize,
                rect.bottom() as isize,
                rect.right() as isize,
                rect.bottom() as isize,
            );
        }
        canvas.set_color(None);
    }
}

impl Widget for ListTile<'static> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let mut style = Style::new().height(self.box_height() as i16).tag(self.tag);
        if self.width > 0 {
            style = style.width(self.width);
        }
        let id = paint(ui, style, move |canvas, rect, theme| {
            self.draw(canvas, rect, theme);
        });
        ui.mark_semantic(
            id,
            SemanticMark::new(SemanticKind::ListTile)
                .selected(self.state.has(State::SELECTED))
                .disabled(self.state.has(State::DISABLED)),
        );
        id
    }
}
