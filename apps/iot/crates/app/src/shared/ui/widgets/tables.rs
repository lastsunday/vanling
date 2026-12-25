//! Three tabular forms: a header over rows, a tree flattened into indented rows, and the
//! column-by-column cascader.

use iot_core::drivers::input::GestureEvent;
use iot_core::ui::panel::{LINE, TOUCH_MIN};
use iot_core::ui::{Canvas, Hit, NodeId, Rect, Style, Ui, Widget};

use crate::shared::intent::GestureIntent;
use crate::shared::ui::foundation::role;
use crate::shared::ui::foundation::theme::Theme;
use crate::shared::ui::interaction::input::{id, tap};

use super::paint;
use super::table::{HEADER_H, ROW_H};

/// A header plus as many rows as the caller brings.
#[derive(Clone, Copy, Debug)]
pub struct DataTable<'a> {
    headers: [&'a [u8]; 3],
    rows: &'a [[&'a [u8]; 3]],
    selected: Option<u8>,
    width: i16,
    tag: u16,
}

impl<'a> DataTable<'a> {
    pub const fn new(headers: [&'a [u8]; 3], rows: &'a [[&'a [u8]; 3]]) -> Self {
        Self {
            headers,
            rows,
            selected: None,
            width: 0,
            tag: 0,
        }
    }

    pub const fn selected(mut self, row: Option<u8>) -> Self {
        self.selected = row;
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
}

impl Widget for DataTable<'static> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let count = u16::try_from(self.rows.len()).unwrap_or(u16::MAX);
        let height = i16::try_from(self.rows.len())
            .unwrap_or(0)
            .saturating_mul(ROW_H)
            .saturating_add(HEADER_H);
        let mut style = Style::new().height(height).interact(role::TABLE, count, 0);
        if self.width > 0 {
            style = style.width(self.width);
        }
        if self.tag != 0 {
            style = style.tag(self.tag);
        }
        paint(ui, style, move |canvas, rect, theme| {
            if let Some(row) = self.selected {
                let top = rect.y + i32::from(HEADER_H) + i32::from(row) * i32::from(ROW_H);
                canvas.set_color(Some(theme.selection));
                canvas.fill_rect(Rect::new(rect.x, top, rect.w, i32::from(ROW_H)));
            }
            draw_rows(canvas, rect, &self.headers, self.rows, theme);
        })
    }
}

fn draw_rows(
    canvas: &mut Canvas<'_>,
    rect: Rect,
    headers: &[&[u8]; 3],
    rows: &[[&[u8]; 3]],
    theme: &Theme,
) {
    let column = rect.w / 3;
    canvas.set_color(Some(theme.muted));
    canvas.draw_line(
        rect.x as isize,
        (rect.y + i32::from(HEADER_H)) as isize,
        rect.right() as isize,
        (rect.y + i32::from(HEADER_H)) as isize,
    );
    for (index, header) in headers.iter().enumerate() {
        let left = rect.x + i32::try_from(index).unwrap_or(0) * column + 2;
        canvas.draw_text(header, left.max(0) as usize, rect.y.max(0) as usize);
    }
    for (row, cells) in rows.iter().enumerate() {
        let top = rect.y + i32::from(HEADER_H) + i32::try_from(row).unwrap_or(0) * i32::from(ROW_H);
        let text_top = top + (i32::from(ROW_H) - LINE as i32) / 2;
        canvas.set_color(Some(if row % 2 == 0 {
            theme.foreground
        } else {
            theme.muted
        }));
        for (index, cell) in cells.iter().enumerate() {
            let left = rect.x + i32::try_from(index).unwrap_or(0) * column + 2;
            canvas.draw_text(cell, left.max(0) as usize, text_top.max(0) as usize);
        }
    }
    canvas.set_color(None);
}

/// The row a point picks, below the header.
pub fn row_at(rect: Rect, count: usize, x: i32, y: i32) -> Option<u8> {
    if !rect.contains(x, y) || y < rect.y + i32::from(HEADER_H) {
        return None;
    }
    u8::try_from((y - rect.y - i32::from(HEADER_H)) / i32::from(ROW_H))
        .ok()
        .filter(|row| usize::from(*row) < count)
}

/// The tree table's row, which starts at the top edge.
pub fn tree_row_at(rect: Rect, count: usize, x: i32, y: i32) -> Option<u8> {
    if !rect.contains(x, y) {
        return None;
    }
    u8::try_from((y - rect.y) / i32::from(ROW_H))
        .ok()
        .filter(|row| usize::from(*row) < count)
}

/// The row a tap on a tree table asks for.
pub fn resolve_tree(hit: Hit, gesture: &GestureEvent) -> Option<GestureIntent> {
    let finger = id(gesture);
    tap(gesture, |x, y| {
        tree_row_at(hit.rect, usize::from(hit.interaction.a), x, y)
    })
    .map(|value| GestureIntent::Tap {
        id: finger,
        tag: hit.tag,
        value: u16::from(value),
        rect: hit.rect,
    })
}

/// One flattened tree row: how deep it sits, and its name and value.
pub type TreeRow<'a> = (u8, &'a [u8], &'a [u8]);

/// A tree written as rows: depth indents the name, values share a right column.
#[derive(Clone, Copy, Debug)]
pub struct TreeTable<'a> {
    rows: &'a [TreeRow<'a>],
    selected: Option<u8>,
    width: i16,
    tag: u16,
}

impl<'a> TreeTable<'a> {
    pub const fn new(rows: &'a [TreeRow<'a>]) -> Self {
        Self {
            rows,
            selected: None,
            width: 0,
            tag: 0,
        }
    }

    pub const fn selected(mut self, row: Option<u8>) -> Self {
        self.selected = row;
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
}

impl Widget for TreeTable<'static> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let count = u16::try_from(self.rows.len()).unwrap_or(u16::MAX);
        let height = i16::try_from(self.rows.len())
            .unwrap_or(0)
            .saturating_mul(ROW_H);
        let mut style = Style::new()
            .height(height)
            .interact(role::TREE_ROW, count, 0);
        if self.width > 0 {
            style = style.width(self.width);
        }
        if self.tag != 0 {
            style = style.tag(self.tag);
        }
        paint(ui, style, move |canvas, rect, theme| {
            if let Some(row) = self.selected {
                let top = rect.y + i32::from(row) * i32::from(ROW_H);
                canvas.set_color(Some(theme.selection));
                canvas.fill_rect(Rect::new(rect.x, top, rect.w, i32::from(ROW_H)));
            }
            for (index, (depth, name, value)) in self.rows.iter().enumerate() {
                let top = rect.y + i32::try_from(index).unwrap_or(0) * i32::from(ROW_H);
                let text_top = top + (i32::from(ROW_H) - LINE as i32) / 2;
                canvas.set_color(Some(theme.foreground));
                let indent = rect.x + 2 + i32::from(*depth) * 10;
                canvas.push_clip(Rect::new(rect.x, top, rect.w, i32::from(ROW_H)));
                canvas.draw_text(name, indent.max(0) as usize, text_top.max(0) as usize);
                canvas.pop_clip();
                canvas.set_color(Some(theme.muted));
                canvas.draw_text_right(value, rect.right() as isize - 2, text_top.max(0) as usize);
            }
            canvas.set_color(None);
        })
    }
}

/// Columns of choices; the picked row of each column is tinted.
#[derive(Clone, Copy, Debug)]
pub struct Cascader<'a> {
    columns: &'a [&'a [&'a [u8]]],
    picked: &'a [u8],
    tags: &'a [&'a [u16]],
    width: i16,
    theme: Option<&'a Theme>,
}

impl<'a> Cascader<'a> {
    pub const fn new(columns: &'a [&'a [&'a [u8]]], picked: &'a [u8]) -> Self {
        Self {
            columns,
            picked,
            tags: &[],
            width: 0,
            theme: None,
        }
    }

    pub const fn tags(mut self, tags: &'a [&'a [u16]]) -> Self {
        self.tags = tags;
        self
    }

    pub const fn width(mut self, width: i16) -> Self {
        self.width = width;
        self
    }

    pub const fn theme(mut self, theme: &'a Theme) -> Self {
        self.theme = Some(theme);
        self
    }
}

impl Widget for Cascader<'_> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let theme = self.theme.unwrap_or_else(|| Theme::of(ui.screen().theme));
        let width = if self.width > 0 {
            self.width
        } else {
            ui.content_width() as i16
        };
        let columns = self.columns.len().max(1) as i16;
        let header = TOUCH_MIN as i16;
        let cell = ((width - (columns - 1) * 2) / columns).max(1);
        let fg = ui.color(theme.foreground);
        let muted = ui.color(theme.muted);
        let paper = ui.color(theme.selection);
        let ground = ui.color(theme.ground);
        ui.row(Style::new().width(width).gap(2).height(header), |ui| {
            for (column, options) in self.columns.iter().enumerate() {
                let picked = self.picked.get(column).copied().unwrap_or(0) as usize;
                let tags = self.tags.get(column);
                ui.column(Style::new().width(cell).gap(1), |ui| {
                    for (row, option) in options.iter().enumerate() {
                        let on = row == picked;
                        let tag = tags.and_then(|tags| tags.get(row)).copied().unwrap_or(0);
                        ui.text(
                            option,
                            Style::new()
                                .height(header)
                                .nowrap()
                                .pad(3)
                                .tag(tag)
                                .background(if on { paper } else { ground })
                                .color(if on { fg } else { muted }),
                        );
                    }
                });
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::surface::{finish, headless};

    const CELLS: [&[u8]; 3] = [b"CPU", b"MEM", b"NET"];
    const ROWS: [[&[u8]; 3]; 2] = [[b"1", b"2", b"3"], [b"4", b"5", b"6"]];

    #[test]
    fn a_data_table_is_one_painted_leaf() {
        let mut ui = headless();
        DataTable::new(CELLS, &ROWS).width(160).build(&mut ui);
        finish(&mut ui);
        assert_eq!(ui.node_count(), 2);
    }

    #[test]
    fn a_selected_row_is_the_row_the_point_names() {
        let rect = Rect::new(0, 0, 160, i32::from(HEADER_H + 2 * ROW_H));
        let y = i32::from(HEADER_H) + i32::from(ROW_H) / 2;
        assert_eq!(row_at(rect, 2, 10, y), Some(0));
        assert_eq!(row_at(rect, 2, 10, 2), None);
    }

    #[test]
    fn a_tree_table_is_one_painted_leaf_even_when_indented() {
        const ROWS: [(u8, &[u8], &[u8]); 2] = [(0, b"root", b"--"), (1, b"leaf", b"12")];
        let mut ui = headless();
        TreeTable::new(&ROWS).width(160).build(&mut ui);
        finish(&mut ui);
        assert_eq!(ui.node_count(), 2);
    }

    #[test]
    fn a_cascader_draws_one_column_of_cells_per_choice_list() {
        let a: &[&[u8]] = &[b"one", b"two"];
        let b: &[&[u8]] = &[b"red", b"blue"];
        let columns: &[&[&[u8]]] = &[a, b];
        let mut ui = headless();
        Cascader::new(columns, &[0, 1]).width(200).build(&mut ui);
        finish(&mut ui);
        assert_eq!(ui.node_count(), 8);
    }
}
