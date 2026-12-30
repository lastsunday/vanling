//! The portable page surface: a `Canvas`, its screen, and the dispatch from a page's
//! declaration to painting. Frame data arrives from `services::paint`; the surface owns no page.

mod status;

use crate::drivers::surface::{DamageRect, FrameDamage};
use crate::shared::page::content_w;
use crate::shared::snapshot::FrameSnapshot;
use crate::shared::ui::foundation::theme::Theme;
use crate::ui::panel::{CONTENT_BOTTOM, FOOTER_ROWS, PANEL_COLUMNS};
use crate::ui::{
    BoxConstraints, Canvas, FramePrint, Layout, PX, PaintScreen, Presentation, Source, Ui, Viewport,
};
use alloc::boxed::Box;

/// What a page declares: its picture, as the boxes and runs it wants at the screen's size.
pub type View = for<'a, 's> fn(&FrameSnapshot, &mut Ui<'a, 's>);

/// A page's declaration with no canvas, for the one measurement a page does at construction.
/// Boxed: the node array is too big to sit in the stack frame that measures with it.
pub fn headless<'s>() -> Box<Ui<'static, 's>> {
    let mut ui = Ui::boxed_headless(PANEL_COLUMNS, CONTENT_BOTTOM, PaintScreen::default());
    ui.set_content_width(content_w(&ui).max(0) as usize);
    ui
}

/// The same measurement for a screen presentation of any size.
pub fn headless_for<'s>(screen: PaintScreen, presentation: Presentation) -> Box<Ui<'static, 's>> {
    let mut ui = Ui::boxed_headless_with_presentation(screen, presentation);
    ui.set_content_width(content_w(&ui).max(0) as usize);
    ui
}

/// A page declared and laid out once, kept so each strip of the frame can draw from the same tree.
pub struct PreparedView {
    ui: Box<Ui<'static, 'static>>,
}

impl PreparedView {
    fn paint_on(&mut self, canvas: &mut Canvas<'_>) {
        self.ui.draw_on(canvas);
    }

    fn into_ui(self) -> Box<Ui<'static, 'static>> {
        self.ui
    }
}

#[allow(clippy::too_many_arguments)]
fn lay_out_view(
    snapshot: &FrameSnapshot,
    view: View,
    screen: PaintScreen,
    presentation: Presentation,
    next: &mut FramePrint,
    source: Source<'_>,
    footer: bool,
    layout: &mut Layout,
    painters: bool,
    previous: Option<PreparedView>,
) -> (FrameDamage, Box<Ui<'static, 'static>>) {
    let viewport = presentation.viewport();
    let mut extra = FrameDamage::NONE;
    if screen.debug || footer {
        extra.add(footer_damage_for(viewport));
    }
    let mut ui: Box<Ui<'static, 'static>> = match previous {
        Some(previous) => {
            let mut ui = previous.into_ui();
            ui.reset_headless_replay(screen, presentation);
            ui
        }
        None => Ui::boxed_headless_with_presentation(screen, presentation),
    };
    if painters {
        ui.enable_painters();
    }
    ui.set_content_width(content_w(&ui).max(0) as usize);
    view(snapshot, &mut ui);
    let damage = ui.paint_measured(
        BoxConstraints::tight(viewport.width as i32 * PX, viewport.height as i32 * PX),
        next,
        source,
        extra,
    );
    if !ui.layout_reused() {
        ui.geometry_into(layout);
    }
    layout.set_page(snapshot.page.code());
    (damage, ui)
}

/// Measures a page without pixels and answers the damage [`Panel::view_measured`] would ship.
#[allow(clippy::too_many_arguments)]
pub fn measure_view(
    snapshot: &FrameSnapshot,
    view: View,
    screen: PaintScreen,
    presentation: Presentation,
    next: &mut FramePrint,
    source: Source<'_>,
    footer: bool,
    layout: &mut Layout,
) -> FrameDamage {
    lay_out_view(
        snapshot,
        view,
        screen,
        presentation,
        next,
        source,
        footer,
        layout,
        false,
        None,
    )
    .0
}

/// Measures a page without pixels and keeps its laid-out tree for painting the frame's strips.
#[allow(clippy::too_many_arguments)]
pub fn prepare_view(
    snapshot: &FrameSnapshot,
    view: View,
    screen: PaintScreen,
    presentation: Presentation,
    next: &mut FramePrint,
    source: Source<'_>,
    footer: bool,
    layout: &mut Layout,
    previous: Option<PreparedView>,
) -> (FrameDamage, PreparedView) {
    let (damage, ui) = lay_out_view(
        snapshot,
        view,
        screen,
        presentation,
        next,
        source,
        footer,
        layout,
        true,
        previous,
    );
    (damage, PreparedView { ui })
}

/// The footer band the status strip and debug badge draw in. It sits below every page, so it
/// is damage in its own right and never part of a page's tree.
pub fn footer_damage() -> DamageRect {
    footer_damage_for(Viewport::new(PANEL_COLUMNS, CONTENT_BOTTOM, FOOTER_ROWS))
}

/// The footer band for a dynamic viewport; virtual screens do not inherit the panel's size.
pub fn footer_damage_for(viewport: Viewport) -> DamageRect {
    DamageRect::new(
        0,
        viewport.height as u16,
        viewport.width as u16,
        viewport.footer_rows as u16,
    )
}

/// The footer's own pixels as one damage rectangle.
pub fn footer_mask() -> FrameDamage {
    footer_mask_for(Viewport::new(PANEL_COLUMNS, CONTENT_BOTTOM, FOOTER_ROWS))
}

pub fn footer_mask_for(viewport: Viewport) -> FrameDamage {
    let mut damage = FrameDamage::NONE;
    damage.add(footer_damage_for(viewport));
    damage
}

/// Whether the footer's own picture moved, independently of the page tree.
pub fn footer_changed(prev: &FrameSnapshot, next: &FrameSnapshot) -> bool {
    !prev.status.footer_eq(&next.status) || prev.theme != next.theme
}

/// Lays a declaration out at the content size [`Panel::declare`] paints with.
pub fn finish(ui: &mut Ui<'_, '_>) {
    let viewport = ui.viewport();
    ui.layout(BoxConstraints::tight(
        viewport.width as i32 * PX,
        viewport.height as i32 * PX,
    ));
}

/// A reusable headless buffer for scene-only layout measurement: one boxed `Ui` per renderer,
/// reset between frames instead of allocating a new node array on every snapshot change.
pub struct Measure {
    ui: Box<Ui<'static, 'static>>,
}

impl Measure {
    pub fn new(screen: PaintScreen, presentation: Presentation) -> Self {
        Self {
            ui: Ui::boxed_headless_with_presentation(screen, presentation),
        }
    }

    /// Lays a page out without pixels and writes the same hit-test geometry raster painting
    /// uses into `layout`, reusing this buffer.
    pub fn measure_into(
        &mut self,
        snapshot: &FrameSnapshot,
        view: View,
        screen: PaintScreen,
        presentation: Presentation,
        layout: &mut Layout,
    ) {
        let ui = &mut *self.ui;
        ui.reset_headless(screen, presentation);
        ui.set_content_width(content_w(ui).max(0) as usize);
        view(snapshot, ui);
        finish(ui);
        ui.geometry_into(layout);
        layout.set_page(snapshot.page.code());
    }
}

/// Lays a page out without pixels and writes the same hit-test geometry raster painting uses.
pub fn measure_into(
    snapshot: &FrameSnapshot,
    view: View,
    screen: PaintScreen,
    presentation: Presentation,
    layout: &mut Layout,
) {
    let mut measure = Measure::new(screen, presentation);
    measure.measure_into(snapshot, view, screen, presentation, layout);
}

/// One surface's draw target: the frame buffer and the settings this panel draws with.
pub struct Panel<'a> {
    canvas: Canvas<'a>,
    screen: PaintScreen,
    presentation: Presentation,
}

impl<'a> Panel<'a> {
    pub fn new(canvas: Canvas<'a>, screen: PaintScreen) -> Self {
        let width = canvas.width() as u16;
        let height = canvas.height() as u16;
        Self::with_presentation(canvas, screen, Presentation::physical(width, height))
    }

    /// A panel drawing one screen's dynamic presentation: its viewport and generations.
    pub fn with_presentation(
        canvas: Canvas<'a>,
        screen: PaintScreen,
        presentation: Presentation,
    ) -> Self {
        let canvas = canvas.with_content_bottom(presentation.content_height());
        Self {
            canvas,
            screen,
            presentation,
        }
    }

    pub fn presentation(&self) -> Presentation {
        self.presentation
    }

    pub fn screen(&self) -> PaintScreen {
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
        let presentation = self.presentation;
        let viewport = presentation.viewport();
        {
            let mut ui = Ui::boxed_with_presentation(&mut self.canvas, screen, presentation);
            ui.set_content_width(content_w(&ui).max(0) as usize);
            body(snapshot, &mut ui);
            ui.paint(BoxConstraints::tight(
                viewport.width as i32 * PX,
                viewport.height as i32 * PX,
            ));
        }
        self.draw_footer(snapshot);
    }

    /// Lays the page out, records its fingerprints in `next`, and draws the pixels `source`
    /// names. Answers the damage the panel has to receive, the footer included, and writes the
    /// hit-test geometry into `layout`.
    pub fn view_measured(
        &mut self,
        snapshot: &FrameSnapshot,
        view: View,
        next: &mut FramePrint,
        source: Source<'_>,
        footer: bool,
        layout: &mut Layout,
    ) -> FrameDamage {
        let screen = self.screen;
        let presentation = self.presentation;
        let viewport = presentation.viewport();
        let mut extra = FrameDamage::NONE;
        if screen.debug || footer {
            extra.add(footer_damage_for(viewport));
        }
        let damage = {
            let mut ui = Ui::boxed_with_presentation(&mut self.canvas, screen, presentation);
            ui.set_content_width(content_w(&ui).max(0) as usize);
            view(snapshot, &mut ui);
            let damage = ui.paint_measured(
                BoxConstraints::tight(viewport.width as i32 * PX, viewport.height as i32 * PX),
                next,
                source,
                extra,
            );
            ui.geometry_into(layout);
            layout.set_page(snapshot.page.code());
            damage
        };
        self.draw_footer(snapshot);
        damage
    }

    /// Draws only the footer band into a canvas the caller restricted to its damage.
    pub fn paint_footer(&mut self, snapshot: &FrameSnapshot) {
        self.draw_footer(snapshot);
    }

    /// Draws a planned declaration and then its footer into this panel's band canvas.
    pub fn paint_prepared(&mut self, view: &mut PreparedView, snapshot: &FrameSnapshot) {
        view.paint_on(&mut self.canvas);
        self.draw_footer(snapshot);
    }

    fn draw_footer(&mut self, snapshot: &FrameSnapshot) {
        status::draw(
            &mut self.canvas,
            &snapshot.status,
            Theme::of(self.screen.theme),
            self.screen.debug,
            self.screen.fps,
            self.screen.fps_source,
        );
    }
}
