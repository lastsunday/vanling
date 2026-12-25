//! Page furniture: margins, the reading row, captions and full-width bands.

use iot_core::ui::panel;
use iot_core::ui::{
    Canvas, Children, Length, NodeId, PaintScreen, Rect, Style, TextAlign, Ui, Widget,
};

use crate::shared::ui::foundation::theme::Theme;
use crate::shared::ui::interaction::scroll::BAR;
use crate::shared::ui::widgets::{Divider, Paint};

pub const MARGIN: i16 = panel::MARGIN as i16;
pub const LINE: i16 = panel::LINE as i16;
pub const PITCH: i16 = panel::ROW_PITCH as i16;
pub const TOUCH: i16 = panel::TOUCH_MIN as i16;

/// The panel less the left margin and the thumb gutter.
pub const CONTENT_W: i16 = panel::PANEL_COLUMNS as i16 - MARGIN - 2 * BAR;

/// Full width of the current screen's content box, resolved by the layout engine.
pub const FILL: Length = Length::Percent(100);

const _: () = assert!(CONTENT_W + 2 * BAR + MARGIN == panel::PANEL_COLUMNS as i16);

/// The content width for the screen this frame is laid out for.
pub fn content_w(ui: &Ui<'_, '_>) -> i16 {
    (ui.viewport().width as i16 - MARGIN - 2 * BAR).max(0)
}

/// The bottom row of page content for this screen (above the footer).
pub fn content_bottom(ui: &Ui<'_, '_>) -> i16 {
    ui.viewport().height as i16
}

/// Full panel width for this screen.
pub fn panel_w(ui: &Ui<'_, '_>) -> i16 {
    ui.viewport().width as i16
}

/// One reading line's width: 14 ASCII cells hold a three-glyph label and an 11-byte value.
pub const FIELD_W: i16 = 14 * panel::GLYPH as i16;
pub const FIELD: Style = Style::new().width(FIELD_W).between();
/// A run that never wraps: labels and word values in a reading line.
pub const RUN: Style = Style::new().nowrap();
/// A reading's number: right-aligned in the widest run a formatter writes.
pub const VALUE_W: i16 = 11 * panel::GLYPH as i16;
pub const VALUE: Style = Style::new()
    .nowrap()
    .width(VALUE_W)
    .text_align(TextAlign::End);

const _: () = assert!(FIELD_W == 84 && VALUE_W == 66);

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

const TITLE_PX: i16 = 2 * panel::LINE as i16;
const TITLE: Style = Style::new().nowrap().font_size(Length::Px(TITLE_PX));

/// One sample's name: a muted line above the sample.
pub fn caption(ui: &mut Ui<'_, '_>, run: &[u8], theme: &Theme) -> NodeId {
    let fg = ui.color(theme.muted);
    ui.text(run, Style::new().nowrap().color(fg))
}

/// A named band of samples: a rule, then the name.
pub fn section(ui: &mut Ui<'_, '_>, run: &[u8], theme: &Theme) {
    ui.add(Divider::new().width(content_w(ui)));
    caption(ui, run, theme);
}

/// A widget whose root width is pinned to the current screen's content width in pixels.
pub struct Fit<W>(pub W);

impl<W: Widget> Widget for Fit<W> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let id = self.0.build(ui);
        let width = content_w(ui);
        ui.update_style(id, |style| style.width = Length::Px(width));
        id
    }
}

/// A widget whose root width follows a function of the content width.
pub struct Sized<W, F> {
    widget: W,
    width: F,
}

/// Pins `widget` to `width(content_w(ui))` when it builds.
pub const fn sized<W, F>(widget: W, width: F) -> Sized<W, F>
where
    F: Fn(i16) -> i16,
{
    Sized { widget, width }
}

impl<W: Widget, F: Fn(i16) -> i16> Widget for Sized<W, F> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let id = self.widget.build(ui);
        let width = (self.width)(content_w(ui)).max(0);
        ui.update_style(id, |style| style.width = Length::Px(width));
        id
    }
}

/// A widget whose root takes the full viewport width and height.
pub struct ViewportSized<W>(pub W);

impl<W: Widget> Widget for ViewportSized<W> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let id = self.0.build(ui);
        let viewport = ui.viewport();
        let (width, height) = (viewport.width as i16, viewport.height as i16);
        ui.update_style(id, |style| {
            style.width = Length::Px(width);
            style.height = Length::Px(height);
        });
        id
    }
}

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
    theme: Option<&'a Theme>,
}

impl<'a> Caption<'a> {
    pub const fn new(run: &'a [u8]) -> Self {
        Self { run, theme: None }
    }

    pub const fn theme(mut self, theme: &'a Theme) -> Self {
        self.theme = Some(theme);
        self
    }
}

impl Widget for Caption<'_> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let theme = self.theme.unwrap_or_else(|| Theme::of(ui.screen().theme));
        caption(ui, self.run, theme)
    }
}

pub struct Section<'a> {
    run: &'a [u8],
    theme: Option<&'a Theme>,
}

impl<'a> Section<'a> {
    pub const fn new(run: &'a [u8]) -> Self {
        Self { run, theme: None }
    }

    pub const fn theme(mut self, theme: &'a Theme) -> Self {
        self.theme = Some(theme);
        self
    }
}

impl Children for Section<'_> {
    fn build(self, ui: &mut Ui<'_, '_>) {
        let theme = self.theme.unwrap_or_else(|| Theme::of(ui.screen().theme));
        section(ui, self.run, theme);
    }
}

/// A full-width band at `top`, drawn by `draw`: the Network page's stacked layers.
pub fn band<F>(
    top: i16,
    height: i16,
    draw: F,
) -> Paint<impl for<'c> Fn(&mut Canvas<'c>, Rect, PaintScreen)>
where
    F: for<'c> Fn(&mut Canvas<'c>, Rect, &'static Theme) + 'static,
{
    Paint::new(
        Style::new()
            .absolute()
            .left(0)
            .top(top)
            .width_len(FILL)
            .height(height),
        move |canvas, rect, screen| draw(canvas, rect, Theme::of(screen.theme)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reading_row_holds_the_widest_label_and_value() {
        assert_eq!(FIELD_W, 3 * panel::GLYPH as i16 + VALUE_W);
        assert_eq!(VALUE_W, 11 * panel::GLYPH as i16);
    }

    #[test]
    fn the_title_is_two_line_boxes() {
        assert_eq!(TITLE_PX, 2 * panel::LINE as i16);
    }
}
