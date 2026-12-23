//! The portable page surface: a `Canvas`, its screen, and the dispatch from a page's
//! declaration to painting. Frame data arrives from `services::paint`; the surface owns no page.

mod status;

use crate::shared::snapshot::FrameSnapshot;
use crate::shared::ui::foundation::theme::Theme;
use alloc::boxed::Box;
use iot_core::drivers::surface::{DamageRect, FrameDamage};
use iot_core::ui::panel::{CONTENT_BOTTOM, FOOTER_ROWS, PANEL_COLUMNS};
use iot_core::ui::{BoxConstraints, Canvas, FramePrint, Layout, PX, Screen, Source, Ui};

/// What a page declares: its picture, as the boxes and runs it wants at the screen's size.
pub type View = for<'a, 's> fn(&FrameSnapshot, &mut Ui<'a, 's>);

/// A page's declaration with no canvas, for the one measurement a page does at construction.
/// Boxed: the node array is too big to sit in the stack frame that measures with it.
pub fn headless<'s>() -> Box<Ui<'static, 's>> {
    Ui::boxed_headless(PANEL_COLUMNS, CONTENT_BOTTOM, Screen::default())
}

/// The footer band the status strip and debug badge draw in. It sits below every page, so it
/// is damage in its own right and never part of a page's tree.
pub fn footer_damage() -> DamageRect {
    DamageRect::new(
        0,
        CONTENT_BOTTOM as u16,
        PANEL_COLUMNS as u16,
        FOOTER_ROWS as u16,
    )
}

/// The footer's own pixels as one damage rectangle.
pub fn footer_mask() -> FrameDamage {
    let mut damage = FrameDamage::NONE;
    damage.add(footer_damage());
    damage
}

/// Whether the footer's own picture moved, independently of the page tree.
pub fn footer_changed(prev: &FrameSnapshot, next: &FrameSnapshot) -> bool {
    prev.status != next.status || prev.theme != next.theme
}

/// Lays a declaration out at the content size [`Panel::declare`] paints with.
pub fn finish(ui: &mut Ui<'_, '_>) {
    ui.layout(BoxConstraints::tight(
        PANEL_COLUMNS as i32 * PX,
        CONTENT_BOTTOM as i32 * PX,
    ));
}

/// One surface's draw target: the frame buffer and the settings this panel draws with.
pub struct Panel<'a> {
    canvas: Canvas<'a>,
    screen: Screen,
}

impl<'a> Panel<'a> {
    pub fn new(canvas: Canvas<'a>, screen: Screen) -> Self {
        Self { canvas, screen }
    }

    pub fn screen(&self) -> Screen {
        self.screen
    }

    pub fn canvas(&self) -> &Canvas<'a> {
        &self.canvas
    }

    pub fn into_canvas(self) -> Canvas<'a> {
        self.canvas
    }

    /// Lays a page's declaration out in the content rows and draws it, then the footer.
    pub fn view(&mut self, snapshot: &FrameSnapshot, view: View) {
        self.declare(snapshot, view);
    }

    /// The same, for a page whose declaration needs more than the snapshot: a camera frame
    /// arrives with its own readout in hand.
    pub fn declare(
        &mut self,
        snapshot: &FrameSnapshot,
        body: impl FnOnce(&FrameSnapshot, &mut Ui<'_, '_>),
    ) {
        let screen = self.screen;
        {
            let mut ui = Ui::boxed_with_height(&mut self.canvas, screen, CONTENT_BOTTOM);
            body(snapshot, &mut ui);
            ui.paint(BoxConstraints::tight(
                PANEL_COLUMNS as i32 * PX,
                CONTENT_BOTTOM as i32 * PX,
            ));
        }
        self.draw_footer(snapshot);
    }

    /// Lays the page out, records its fingerprints in `next`, and draws the pixels `source`
    /// names. Answers the damage the panel has to receive, the footer included.
    pub fn view_measured(
        &mut self,
        snapshot: &FrameSnapshot,
        view: View,
        next: &mut FramePrint,
        source: Source<'_>,
        footer: bool,
    ) -> (FrameDamage, Layout) {
        let screen = self.screen;
        let mut extra = FrameDamage::NONE;
        if screen.debug || footer {
            extra.add(footer_damage());
        }
        let (damage, layout) = {
            let mut ui = Ui::boxed_with_height(&mut self.canvas, screen, CONTENT_BOTTOM);
            view(snapshot, &mut ui);
            let damage = ui.paint_measured(
                BoxConstraints::tight(PANEL_COLUMNS as i32 * PX, CONTENT_BOTTOM as i32 * PX),
                next,
                source,
                extra,
            );
            let mut layout = ui.geometry();
            layout.set_page(snapshot.page.code());
            (damage, layout)
        };
        self.draw_footer(snapshot);
        (damage, layout)
    }

    /// Draws only the footer band into a canvas the caller restricted to its damage.
    pub fn paint_footer(&mut self, snapshot: &FrameSnapshot) {
        self.draw_footer(snapshot);
    }

    fn draw_footer(&mut self, snapshot: &FrameSnapshot) {
        status::draw(
            &mut self.canvas,
            &snapshot.status,
            Theme::of(self.screen.theme),
            self.screen.debug,
            self.screen.fps,
        );
    }
}
