//! The page's furniture: margins, line rhythm, title, scrolling body, and the reading row.

use iot_core::ui::panel;
use iot_core::ui::{Canvas, Length, NodeId, Rect, ScrollId, Style, Ui};

use crate::shared::snapshot::{FrameSnapshot, ScrollAreaViewData};
use crate::shared::ui::keyboard;
use crate::shared::ui::role;
use crate::shared::ui::scroll::{BAR, MIN_THUMB, thumb};
use crate::shared::ui::theme::Theme;
use crate::shared::ui::widgets::{self, Divider};

pub const MARGIN: i16 = panel::MARGIN as i16;
pub const LINE: i16 = panel::LINE as i16;
pub const PITCH: i16 = panel::ROW_PITCH as i16;
pub const TOUCH: i16 = panel::TOUCH_MIN as i16;

/// The width a sample gets: the panel less the left margin and the thumb gutter.
pub const CONTENT_W: i16 = panel::PANEL_COLUMNS as i16 - MARGIN - 2 * BAR;

const _: () = assert!(CONTENT_W + 2 * BAR + MARGIN == panel::PANEL_COLUMNS as i16);

/// The full panel a modal layer covers.
pub const OVERLAY: Rect = Rect::new(
    0,
    0,
    panel::PANEL_COLUMNS as i32,
    panel::CONTENT_BOTTOM as i32,
);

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

/// Runs a page's body inside the panel margin: one margin at the left and top, nothing at the
/// right, so a stretched child can reach the panel's edge; `grow(1)` leaves a `grow(1)` leaf
/// inside it the rows the page did not use.
pub fn body(ui: &mut Ui<'_, '_>, run: impl FnOnce(&mut Ui<'_, '_>)) {
    ui.column(
        Style::new()
            .padding(MARGIN, 8, 0, 0)
            .stretch()
            .grow(1)
            .gap(1),
        run,
    );
}

/// The page's name, a step larger than body copy so the panel has a head.
pub fn title(ui: &mut Ui<'_, '_>, run: &[u8]) {
    ui.text(run, Style::new().nowrap().font_size(Length::Px(24)));
}

/// The one scroll region a page declares. The framework measures it by this name; pages never
/// spell it.
pub const AREA: ScrollId = ScrollId::new(1);

/// A scrolling body beside its thumb: the box grows into the rows the page left it.
pub fn scroller(ui: &mut Ui<'_, '_>, view: ScrollAreaViewData, body: impl FnOnce(&mut Ui<'_, '_>)) {
    ui.row(Style::new().grow(1).basis(0).stretch().gap(BAR), |ui| {
        ui.scroll(
            Style::new()
                .grow(1)
                .basis(0)
                .gap(2)
                .stretch()
                .scroll_area(AREA)
                .scroll_offset(view.offset),
            body,
        );
        ui.stack(Style::new().width(BAR), |ui| {
            if view.bar
                && let Some((top, height)) = thumb(view.rect.h, view.offset, view.max, MIN_THUMB)
            {
                ui.node(
                    Style::new()
                        .absolute()
                        .top(top)
                        .width(BAR)
                        .height(height)
                        .bordered(),
                );
            }
        });
    });
}

/// The field being typed into and the keyboard under it. `None` when the field is not focused;
/// otherwise the keyboard's node, so a page that needs it can hand it back.
pub fn typing<'s>(
    ui: &mut Ui<'_, 's>,
    focus: bool,
    field: impl FnOnce(&mut Ui<'_, '_>),
    text: keyboard::Text<{ keyboard::FIELD_BYTES }>,
) -> Option<NodeId> {
    if !focus {
        return None;
    }
    field(ui);
    Some(widgets::paint(
        ui,
        Style::new()
            .width(CONTENT_W)
            .height(keyboard::H)
            .tag(keyboard::TAG)
            .interact(role::KEYBOARD, text.layer().code(), 0)
            .z_index(10),
        move |canvas, rect, theme| keyboard::draw(canvas, rect, text, theme),
    ))
}

/// A modal layer over the whole panel. Its tag, role and z order apply only while it is up, so
/// a closed overlay is a backdrop that answers no hit. `acts` is the role and its two
/// parameters, the same tuple a widget would put on the node.
pub fn overlay<'s>(
    ui: &mut Ui<'_, 's>,
    open: bool,
    z: u8,
    tag: u16,
    acts: (u16, u16, u16),
    draw: impl for<'c> Fn(&mut Canvas<'c>, Rect, &'static Theme) + 's,
) -> NodeId {
    let style = if open {
        Style::new()
            .at(OVERLAY)
            .z_index(z)
            .tag(tag)
            .interact(acts.0, acts.1, acts.2)
    } else {
        Style::new().at(OVERLAY)
    };
    widgets::paint(ui, style, move |canvas, rect, theme| {
        if open {
            draw(canvas, rect, theme);
        }
    })
}

/// The frame's palette, looked up once per declaration.
pub fn theme(snapshot: &FrameSnapshot) -> Theme {
    *Theme::of(snapshot.theme)
}

/// One sample's name and, when it has one, its gesture: a muted line above the sample.
pub fn caption(ui: &mut Ui<'_, '_>, run: &[u8], theme: &Theme) {
    let fg = ui.color(theme.muted);
    ui.text(run, Style::new().nowrap().color(fg));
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
