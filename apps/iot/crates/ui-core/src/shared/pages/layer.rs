//! Page declarations and interaction hosts shared by the device and the browser renderer.

use crate::drivers::input::{GestureEvent, InputEvent};
use crate::light::Rgb;
use crate::shared::intent::{
    BusinessIntent, GestureIntent, InputIntent, SemanticAction, SemanticIntent,
};
use crate::shared::model::{Command, DeviceState, Effects, ScrollBarMode};
use crate::shared::pages::gesture;
use crate::shared::snapshot::{
    FrameSnapshot, PageContext, PageSnapshot, ScrollFrame, ScrollShift, shift,
};
use crate::shared::surface::{View, finish, headless};
use crate::shared::ui::interaction::controller::Controller;
use crate::shared::ui::interaction::scroll::{REPAINT_MS, Scroll};
use crate::shared::ui::interaction::target::Target;
use crate::ui::{Children, Layout, Ui};

/// A repaint ships the whole frame down one blocking transfer (~15 ms); live pages would
/// otherwise repaint every snapshot.
pub const REPAINT_FLOOR_MS: u64 = 40;

/// Measured from the default declaration, so the first frame already has regions.
pub fn scroll_of<const N: usize>(view: View) -> Scroll<N> {
    let mut ui = headless();
    view(&FrameSnapshot::default(), &mut ui);
    finish(&mut ui);
    let mut scroll = Scroll::default();
    scroll.measure_declared(&ui);
    scroll
}

/// The page's picture and actions, plus hooks a page overrides only when it owns what is
/// asked.
pub trait LocalPage: Service {
    /// `where Self: Sized` keeps `&dyn LocalPage` dyn-compatible for the input table.
    fn root(ctx: &PageContext<'_>) -> impl Children
    where
        Self: Sized;

    fn view(snapshot: &FrameSnapshot, ui: &mut Ui<'_, '_>)
    where
        Self: Sized,
    {
        let ctx = PageContext::capture(snapshot, ui, Self::descriptor().camera_frames());
        ui.focus(Self::focus(snapshot));
        Self::root(&ctx).build(ui);
    }

    /// `0` is none.
    fn focus(_snapshot: &FrameSnapshot) -> u16
    where
        Self: Sized,
    {
        0
    }

    fn publish(&self, _pages: &mut PageSnapshot) {}

    /// The page's own controls, in the order they get the first word.
    #[allow(clippy::unused_unit)] // `()` is itself the controller a page with no controls returns.
    fn controllers(&mut self) -> impl Controller + '_
    where
        Self: Sized,
    {
        ()
    }

    fn on_action(
        &mut self,
        _tag: u16,
        _value: u16,
        _state: &DeviceState,
    ) -> Option<BusinessIntent> {
        None
    }

    /// Only a control action no controller claimed reaches the page.
    fn handle_event(&mut self, intent: GestureIntent, state: &DeviceState) -> Option<BusinessIntent>
    where
        Self: Sized,
    {
        if self.controllers().handle_event(&intent).is_handled() {
            return None;
        }
        match intent {
            GestureIntent::Tap { tag, value, .. } => self.on_action(tag, value, state),
            _ => None,
        }
    }

    fn on_tick(&mut self, _step_ms: u16) {}

    /// Also runs at boot, for the page the splash lands on.
    fn on_enter(&mut self) {}

    fn on_leave(&mut self) {}

    /// For a page whose controls read the declaration themselves.
    fn on_input(
        &mut self,
        _op: &InputIntent,
        _state: &DeviceState,
        _layout: &Layout,
    ) -> Option<BusinessIntent> {
        None
    }

    /// Device-validated semantic control operation: activation, value write, text commit or
    /// explicit focus. Defaults route to the same action/value/text hooks a page already owns.
    fn on_semantic(
        &mut self,
        op: &SemanticIntent,
        state: &DeviceState,
        _layout: &Layout,
    ) -> Option<BusinessIntent> {
        match &op.action {
            SemanticAction::Activate => self.on_action(op.tag, 0, state),
            SemanticAction::SetValue { value } => self.on_set_value(op.tag, *value, state),
            SemanticAction::TextCommit { .. } => {
                self.on_text_commit(op.tag, op.text_bytes(), state)
            }
            SemanticAction::Focus { focused } => {
                self.on_focus(op.tag, *focused);
                None
            }
        }
    }

    fn on_set_value(
        &mut self,
        _tag: u16,
        _value: i32,
        _state: &DeviceState,
    ) -> Option<BusinessIntent> {
        None
    }

    fn on_text_commit(
        &mut self,
        _tag: u16,
        _bytes: &[u8],
        _state: &DeviceState,
    ) -> Option<BusinessIntent> {
        None
    }

    fn on_focus(&mut self, _tag: u16, _focused: bool) {}

    /// The frame's own hit answer, plus the held control while the runtime holds the lease.
    fn on_target(
        &mut self,
        op: &InputIntent,
        state: &DeviceState,
        target: &Target,
    ) -> Option<BusinessIntent> {
        self.on_input(op, state, target.layout())
    }

    fn frame(&self) -> ScrollFrame {
        ScrollFrame::default()
    }

    fn scroll_bar(&self) -> Option<ScrollBarMode> {
        None
    }

    /// The frame the painter just laid out: the scroll host takes its regions here.
    fn remeasure(&mut self, _layout: &Layout) {}

    fn descriptor() -> PageDescriptor
    where
        Self: Sized,
    {
        PageDescriptor::new(Self::view)
    }

    /// The wrapper's descriptor; a scrolling body with outside inputs overrides the repaints.
    fn scroll_descriptor() -> PageDescriptor
    where
        Self: Sized,
    {
        PageDescriptor::scrolling(Self::view)
    }

    fn tick(&mut self, _step_ms: u16) {}
}

/// The page owns the picture and the answer; this owns the offsets, finger and clock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScrollPage<B, const N: usize = 1> {
    pub body: B,
    pub scroll: Scroll<N>,
}

impl<B: LocalPage + Default, const N: usize> Default for ScrollPage<B, N> {
    fn default() -> Self {
        Self {
            body: B::default(),
            scroll: scroll_of(B::view),
        }
    }
}

impl<B: LocalPage, const N: usize> Service for ScrollPage<B, N> {
    fn apply(
        &mut self,
        intent: &BusinessIntent,
        state: &mut DeviceState,
    ) -> (Option<Command>, Effects) {
        self.body.apply(intent, state)
    }
}

/// So a page's own values stay at `page.field`, not `page.body.field`.
impl<B, const N: usize> core::ops::Deref for ScrollPage<B, N> {
    type Target = B;

    fn deref(&self) -> &Self::Target {
        &self.body
    }
}

impl<B, const N: usize> core::ops::DerefMut for ScrollPage<B, N> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.body
    }
}

impl<B: LocalPage, const N: usize> LocalPage for ScrollPage<B, N> {
    fn root(ctx: &PageContext<'_>) -> impl Children {
        B::root(ctx)
    }

    fn view(snapshot: &FrameSnapshot, ui: &mut Ui<'_, '_>) {
        B::view(snapshot, ui);
    }

    fn focus(snapshot: &FrameSnapshot) -> u16 {
        B::focus(snapshot)
    }

    fn publish(&self, pages: &mut PageSnapshot) {
        self.body.publish(pages);
    }

    fn controllers(&mut self) -> impl Controller + '_ {
        self.body.controllers()
    }

    fn on_action(&mut self, tag: u16, value: u16, state: &DeviceState) -> Option<BusinessIntent> {
        self.body.on_action(tag, value, state)
    }

    fn on_semantic(
        &mut self,
        op: &SemanticIntent,
        state: &DeviceState,
        layout: &Layout,
    ) -> Option<BusinessIntent> {
        self.body.on_semantic(op, state, layout)
    }

    fn on_set_value(
        &mut self,
        tag: u16,
        value: i32,
        state: &DeviceState,
    ) -> Option<BusinessIntent> {
        self.body.on_set_value(tag, value, state)
    }

    fn on_text_commit(
        &mut self,
        tag: u16,
        bytes: &[u8],
        state: &DeviceState,
    ) -> Option<BusinessIntent> {
        self.body.on_text_commit(tag, bytes, state)
    }

    fn on_focus(&mut self, tag: u16, focused: bool) {
        self.body.on_focus(tag, focused);
    }

    fn on_tick(&mut self, step_ms: u16) {
        self.body.on_tick(step_ms);
    }

    fn on_enter(&mut self) {
        self.body.on_enter();
    }

    fn on_leave(&mut self) {
        self.scroll.reset();
        self.body.controllers().reset();
        self.body.on_leave();
    }

    fn on_input(
        &mut self,
        input: &InputIntent,
        state: &DeviceState,
        layout: &Layout,
    ) -> Option<BusinessIntent> {
        let target = Target::new(layout);
        self.on_target(input, state, &target)
    }

    fn on_target(
        &mut self,
        input: &InputIntent,
        state: &DeviceState,
        target: &Target,
    ) -> Option<BusinessIntent> {
        let claimed = gesture::claim(input, target);
        // The box sees the finger first so a new press stops a glide, and its answer decides
        // the lift: a flick that only ended a scroll must not pick the cell it started on.
        let scrolled = self.scroll.feed(input, target.layout(), claimed);
        let lift = matches!(input.event, InputEvent::Gesture(GestureEvent::Tap { .. }));
        let ask = !lift || scrolled.is_some();
        if ask && let Some(intent) = self.body.on_target(input, state, target) {
            return Some(intent);
        }
        self.handle_event(scrolled?, state)
    }

    fn frame(&self) -> ScrollFrame {
        ScrollFrame::of_with(&self.scroll, self.body.scroll_bar())
    }

    fn remeasure(&mut self, layout: &Layout) {
        self.scroll.remeasure(layout);
        self.body.remeasure(layout);
    }

    fn descriptor() -> PageDescriptor {
        B::scroll_descriptor()
    }

    fn tick(&mut self, step_ms: u16) {
        self.scroll.tick(step_ms);
        self.controllers().tick(step_ms);
        self.on_tick(step_ms);
    }
}

#[derive(Debug, Clone, Copy)]
pub enum Repaint {
    /// The page's changes arrive outside the frame snapshot.
    Never,
    /// Every step, snapshot or not.
    Always,
    /// Only while the debug overlay is up, which is the page's only drawing.
    Overlay,
    Page,
    /// `Page`, or while the debug overlay is up.
    PageOrOverlay,
    /// Fields outside the page records that only this page draws.
    When(fn(&FrameSnapshot, &FrameSnapshot) -> bool),
}

/// Every page's record sits in `pages`, and only the shown one moves, so one comparison
/// serves all.
fn page_moved(prev: &FrameSnapshot, next: &FrameSnapshot) -> bool {
    prev.page != next.page
        || prev.lang != next.lang
        || prev.theme != next.theme
        || prev.backed != next.backed
        || prev.glow != next.glow
        || prev.backlight != next.backlight
        || prev.pages != next.pages
}

impl Repaint {
    pub fn due(self, prev: &FrameSnapshot, next: &FrameSnapshot, overlay: bool) -> bool {
        match self {
            Self::Never => false,
            Self::Always => true,
            Self::Overlay => overlay,
            Self::Page => page_moved(prev, next),
            Self::PageOrOverlay => overlay || page_moved(prev, next),
            Self::When(moved) => moved(prev, next),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct PageDescriptor {
    pub view: View,
    pub ground: Option<Rgb>,
    pub camera_frames: bool,
    pub repaint_ms: u64,
    pub repaints: Repaint,
    pub scroll: bool,
}

impl PageDescriptor {
    pub fn new(view: View) -> Self {
        Self {
            view,
            ground: None,
            camera_frames: false,
            repaint_ms: REPAINT_FLOOR_MS,
            repaints: Repaint::Never,
            scroll: false,
        }
    }

    /// A page whose scroll host is the only thing a frame can move.
    pub fn scrolling(view: View) -> Self {
        Self::new(view)
            .with_repaint_ms(REPAINT_MS)
            .with_repaints(Repaint::PageOrOverlay)
            .with_scroll()
    }

    pub fn with_ground(mut self, ground: Option<Rgb>) -> Self {
        self.ground = ground;
        self
    }

    pub fn with_camera_frames(mut self) -> Self {
        self.camera_frames = true;
        self
    }

    pub fn with_repaint_ms(mut self, repaint_ms: u64) -> Self {
        self.repaint_ms = repaint_ms;
        self
    }

    pub fn with_repaints(mut self, repaints: Repaint) -> Self {
        self.repaints = repaints;
        self
    }

    /// A frame that only moved offsets may then be drawn incrementally.
    pub fn with_scroll(mut self) -> Self {
        self.scroll = true;
        self
    }

    pub fn ground(self) -> Option<Rgb> {
        self.ground
    }

    pub fn camera_frames(self) -> bool {
        self.camera_frames
    }

    pub fn repaint_step_ms(self) -> u64 {
        self.repaint_ms
    }

    pub fn repaints_on(self, prev: &FrameSnapshot, next: &FrameSnapshot, overlay: bool) -> bool {
        self.repaints.due(prev, next, overlay)
    }

    pub fn scroll_shift(self, prev: &FrameSnapshot, next: &FrameSnapshot) -> Option<ScrollShift> {
        if self.scroll { shift(prev, next) } else { None }
    }

    pub fn view(self) -> View {
        self.view
    }
}

pub use crate::shared::service::Service;
