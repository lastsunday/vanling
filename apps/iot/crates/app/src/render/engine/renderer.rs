//! What a renderer is, and how it asks to be driven.

use alloc::boxed::Box;
use alloc::rc::Rc;
use core::future::Future;
use core::pin::Pin;

use super::appearance::{Appearance, Topic};
use crate::shared::snapshot::FrameSnapshot;
use iot_core::ui::Layout;

/// How a renderer wants to be driven after an appearance sync.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Drive {
    Idle,
    TimeDriven,
}

impl Drive {
    /// One appearance's answer combined with another's: a renderer that asked for time
    /// keeps asking even if a later appearance in the same tick had nothing to do.
    pub(crate) const fn or(self, other: Self) -> Self {
        match (self, other) {
            (Self::Idle, Self::Idle) => Self::Idle,
            _ => Self::TimeDriven,
        }
    }
}

/// Pluggable binding between one device and the render layer: the controller decides *what*
/// to show (central state diff), the renderer answers *how*, including whether it needs
/// time-driven frames.
pub trait Renderer {
    /// The appearances this renderer claims. It is never handed one it did not ask for.
    fn topics(&self) -> &[Topic];

    fn on_appearance(&mut self, appearance: Appearance<'_>, now_ms: u32) -> Drive;

    /// The same dispatch with the shared frame the differ already owns, when this appearance is
    /// a frame. Renderers that keep the frame can retain one refcount instead of copying it.
    fn on_appearance_shared(
        &mut self,
        appearance: Appearance<'_>,
        _frame: Option<&Rc<FrameSnapshot>>,
        now_ms: u32,
    ) -> Drive {
        self.on_appearance(appearance, now_ms)
    }

    fn step(&mut self, now_ms: u32) -> Drive;

    /// The geometry as of the frame this renderer last published or painted, for the hit test
    /// that runs before the next one. Renderers without pages answer `None`.
    fn layout(&self) -> Option<Layout> {
        None
    }

    /// Ships whatever the last appearance or step left buffered, if anything. A renderer that
    /// owns no bus, or has nothing pending, answers `None`; the screen's transfer is awaited
    /// here so the executor keeps running between its DMA chunks.
    fn flush<'a>(&'a mut self) -> Option<Pin<Box<dyn Future<Output = ()> + 'a>>> {
        None
    }
}
