//! Fixed-width cells flowed into equal columns.

use iot_core::ui::{Children, NodeId, Style, Ui, Widget};

/// A grid over a copyable slice; `make` builds one cell. The last row keeps its column widths.
#[derive(Clone, Copy, Debug)]
pub struct Grid<'a, T: Copy, W, F> {
    cols: usize,
    cell_width: i16,
    items: &'a [T],
    make: F,
    cell: core::marker::PhantomData<fn() -> W>,
}

impl<'a, T: Copy, W, F> Grid<'a, T, W, F> {
    pub const fn new(cols: usize, cell_width: i16, items: &'a [T], make: F) -> Self {
        Self {
            cols: if cols == 0 { 1 } else { cols },
            cell_width,
            items,
            make,
            cell: core::marker::PhantomData,
        }
    }
}

impl<T: Copy, W: Children, F: FnMut(T) -> W> Widget for Grid<'_, T, W, F> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let Self {
            cols,
            cell_width,
            items,
            mut make,
            ..
        } = self;
        ui.column(Style::new(), |ui| {
            for chunk in items.chunks(cols) {
                ui.row(Style::new(), |ui| {
                    for item in chunk {
                        let child = make(*item);
                        ui.column(Style::new().width(cell_width), |ui| child.build(ui));
                    }
                    for _ in chunk.len()..cols {
                        ui.node(Style::new().width(cell_width));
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
    use crate::shared::ui::widgets::Chip;

    #[test]
    fn the_last_row_keeps_the_column_width() {
        let mut ui = headless();
        ui.column(Style::new().pad(4), |ui| {
            ui.add(Grid::new(3, 60, &[1u8, 2, 3, 4], |item| {
                Chip::new(if item % 2 == 0 { b"even" } else { b"odd" })
            }));
        });
        finish(&mut ui);
        let rect = ui.rects().last().expect("the grid is the last box");
        assert_eq!(rect.w, 60);
    }
}
