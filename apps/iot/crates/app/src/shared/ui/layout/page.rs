//! Page furniture: margins, the reading row, captions and full-width bands.

use iot_core::ui::panel;
use iot_core::ui::{Canvas, Children, Length, NodeId, Rect, Style, Ui, Widget};

use crate::shared::ui::foundation::theme::Theme;
use crate::shared::ui::interaction::scroll::BAR;
use crate::shared::ui::widgets::{Divider, paint};

pub const MARGIN: i16 = panel::MARGIN as i16;
pub const LINE: i16 = panel::LINE as i16;
pub const PITCH: i16 = panel::ROW_PITCH as i16;
pub const TOUCH: i16 = panel::TOUCH_MIN as i16;

/// The panel less the left margin and the thumb gutter.
pub const CONTENT_W: i16 = panel::PANEL_COLUMNS as i16 - MARGIN - 2 * BAR;

const _: () = assert!(CONTENT_W + 2 * BAR + MARGIN == panel::PANEL_COLUMNS as i16);

/// The label slot of a reading line, in pixels and in ASCII cells.
pub const LABEL: i16 = 24;
pub const LABEL_BYTES: usize = LABEL as usize / panel::GLYPH;

/// The value slot. 42 px holds `-3276.8`, the widest number a page prints; a longer value
/// keeps its own width instead of being cut.
pub const VALUE: i16 = 42;
pub const VALUE_BYTES: usize = VALUE as usize / panel::GLYPH;

/// One reading line: `label`, a cell of air, `value`. Fixed, so a column of readings keeps its
/// width frame to frame and every value ends on the same edge.
pub const READING: i16 = LABEL + VALUE + panel::GLYPH as i16;
const READING_BYTES: usize = READING as usize / panel::GLYPH;

/// The page body inside the margin: one margin at the left and top, nothing at the right, so a
/// stretched child reaches the panel's edge.
pub fn body(ui: &mut Ui<'_, '_>, run: impl FnOnce(&mut Ui<'_, '_>)) -> NodeId {
    ui.column(BODY, run)
}

const BODY: Style = Style::new()
    .padding(MARGIN, 8, 0, 0)
    .stretch()
    .grow(1)
    .gap(1);

/// The page's name, a step larger than body copy so the panel has a head.
pub fn title(ui: &mut Ui<'_, '_>, run: &[u8]) -> NodeId {
    ui.text(run, TITLE)
}

const TITLE: Style = Style::new().nowrap().font_size(Length::Px(24));

/// One sample's name: a muted line above the sample.
pub fn caption(ui: &mut Ui<'_, '_>, run: &[u8], theme: &Theme) -> NodeId {
    let fg = ui.color(theme.muted);
    ui.text(run, Style::new().nowrap().color(fg))
}

/// A named band of samples: a rule, then the name.
pub fn section(ui: &mut Ui<'_, '_>, run: &[u8], theme: &Theme) {
    ui.add(Divider::new().width(CONTENT_W));
    caption(ui, run, theme);
}

pub fn reading(ui: &mut Ui<'_, '_>, label: &[u8], value: &[u8]) -> NodeId {
    let mut buf = [0u8; 96];
    ui.text(line(&mut buf, label, value), Style::new().nowrap())
}

/// The page body inside the margin, as a value.
pub struct Body<C>(pub C);

impl<C: Children> Widget for Body<C> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        body(ui, |ui| self.0.build(ui))
    }
}
pub struct Title<'a>(pub &'a [u8]);

impl Widget for Title<'_> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        title(ui, self.0)
    }
}

pub struct Caption<'a> {
    run: &'a [u8],
    theme: Theme,
}

impl<'a> Caption<'a> {
    pub const fn new(run: &'a [u8], theme: Theme) -> Self {
        Self { run, theme }
    }
}

impl Widget for Caption<'_> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        caption(ui, self.run, &self.theme)
    }
}

pub struct Section<'a> {
    run: &'a [u8],
    theme: Theme,
}

impl<'a> Section<'a> {
    pub const fn new(run: &'a [u8], theme: Theme) -> Self {
        Self { run, theme }
    }
}

impl Children for Section<'_> {
    fn build(self, ui: &mut Ui<'_, '_>) {
        section(ui, self.run, &self.theme);
    }
}

/// A full-width band at `top`, drawn by `draw`: the Network page's stacked layers.
pub fn band<'s>(
    ui: &mut Ui<'_, 's>,
    top: i16,
    height: i16,
    draw: impl for<'c> Fn(&mut Canvas<'c>, Rect, &'static Theme) + 's,
) {
    paint(
        ui,
        Style::new()
            .absolute()
            .left(0)
            .top(top)
            .size(panel::PANEL_COLUMNS as i16, height),
        draw,
    );
}

/// `label` in its slot, `value` right-aligned in its own; one width either way.
fn line<'a>(buf: &'a mut [u8], label: &[u8], value: &[u8]) -> &'a [u8] {
    let cells = if value.len() <= VALUE_BYTES {
        READING_BYTES
    } else {
        LABEL_BYTES + 1 + value.len()
    };
    let len = cells.min(buf.len());
    buf[..len].fill(b' ');
    let take = label.len().min(LABEL_BYTES);
    buf[..take].copy_from_slice(&label[..take]);
    let room = value.len().min(len.saturating_sub(LABEL_BYTES + 1));
    let start = len - room;
    buf[start..len].copy_from_slice(&value[value.len() - room..]);
    &buf[..len]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reading_keeps_its_width_whatever_the_number_is() {
        let (mut a, mut b) = ([0u8; 96], [0u8; 96]);
        let short = line(&mut a, b"A0", b"1");
        let long = line(&mut b, b"A0", b"-3276.8");
        assert_eq!(short.len(), READING_BYTES);
        assert_eq!(long.len(), READING_BYTES);
    }

    #[test]
    fn values_end_on_the_same_edge() {
        let (mut a, mut b) = ([0u8; 96], [0u8; 96]);
        let one = line(&mut a, b"A0", b"1");
        let many = line(&mut b, b"A0", b"-1234");
        assert_eq!(&one[LABEL_BYTES..], b"       1");
        assert_eq!(&many[LABEL_BYTES..], b"   -1234");
    }

    #[test]
    fn a_value_wider_than_its_slot_is_not_cut() {
        let mut buf = [0u8; 96];
        let value = b"192.168.100.7";
        let line = line(&mut buf, b"IP", value);
        assert_eq!(line.len(), LABEL_BYTES + 1 + value.len());
        assert_eq!(&line[LABEL_BYTES + 1..], value);
    }

    #[test]
    fn a_label_wider_than_its_slot_stops_at_the_slot() {
        let (mut a, mut b) = ([0u8; 96], [0u8; 96]);
        assert_eq!(line(&mut a, b"LOHI", b"1"), line(&mut b, b"LOHIX", b"1"));
    }
}
