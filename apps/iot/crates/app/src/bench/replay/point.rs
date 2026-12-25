//! Where the bench's finger lands: the cells and rows the panel draws, as coordinates.

use crate::services::network::shape::DialogChoice;
use crate::services::network::shape::{self, Shape};
use crate::shared::intent::Key;

use super::BAND_X;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Touch {
    At { x: u16, y: u16, at_ms: u32 },
    Hold { x: u16, y: u16 },
    NextPage,
}

pub(super) fn strip_point() -> Touch {
    Touch::At {
        x: BAND_X,
        y: (Shape::PANEL.toolbar_top() + shape::TOOLBAR_H / 2) as u16,
        at_ms: 0,
    }
}

pub(super) fn answer_point(choice: DialogChoice) -> Touch {
    let rect = Shape::PANEL.dialog_answer_box(choice);
    Touch::At {
        x: (rect.x + rect.w / 2) as u16,
        y: (rect.y + rect.h / 2) as u16,
        at_ms: 0,
    }
}

pub(super) fn row_point(band: usize) -> Touch {
    Touch::At {
        x: BAND_X,
        y: band_center(band),
        at_ms: 0,
    }
}

pub(super) fn hold_point(band: usize) -> Touch {
    Touch::Hold {
        x: BAND_X,
        y: band_center(band),
    }
}

pub(super) fn cancel_point() -> Touch {
    let cell = shape::cell_of(Key::Cancel).expect("the grid holds cancel");
    let rect = Shape::PANEL.key_box(cell).expect("a cell of the grid");
    Touch::At {
        x: (rect.x + rect.w / 2) as u16,
        y: (rect.y + rect.h / 2) as u16,
        at_ms: 0,
    }
}

pub(super) fn band_center(band: usize) -> u16 {
    {
        let row = Shape::PANEL.list_row_h();
        (shape::LIST_TOP + band * row + row / 2) as u16
    }
}
