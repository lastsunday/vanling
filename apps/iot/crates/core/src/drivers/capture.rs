//! Optional per-screen capture demand and the sink a remote screen view plugs into.
//!
//! A screen nobody mirrors has zero capture cost: [`CaptureRegistry::deliver`] checks the
//! demand before touching the sink, and the renderer only calls it through the registry.

use alloc::boxed::Box;
use core::sync::atomic::{AtomicU8, Ordering};

use super::surface::FrameDamage;
use crate::ui::MAX_SCREENS;

/// One view counting on a screen's pixels. Multiple views share the same captured frame.
static VIEWERS: [AtomicU8; MAX_SCREENS] = [
    AtomicU8::new(0),
    AtomicU8::new(0),
    AtomicU8::new(0),
    AtomicU8::new(0),
];

/// Registers one view of `screen_id`. Returns false for a screen outside the topology range.
pub fn acquire(screen_id: u8) -> bool {
    if usize::from(screen_id) >= MAX_SCREENS {
        return false;
    }
    let slot = usize::from(screen_id);
    let _ = VIEWERS[slot].try_update(Ordering::Relaxed, Ordering::Relaxed, |count| {
        (count < u8::MAX).then_some(count + 1)
    });
    true
}

/// Releases one view; the demand is off again once the last view goes.
pub fn release(screen_id: u8) {
    if usize::from(screen_id) >= MAX_SCREENS {
        return;
    }
    let slot = usize::from(screen_id);
    let _ = VIEWERS[slot].try_update(Ordering::Relaxed, Ordering::Relaxed, |count| {
        Some(count.saturating_sub(1))
    });
}

/// Whether any view currently wants this screen's pixels.
pub fn wanted(screen_id: u8) -> bool {
    let slot = usize::from(screen_id);
    VIEWERS
        .get(slot)
        .is_some_and(|views| views.load(Ordering::Relaxed) != 0)
}

/// One painted frame offered to a capture sink, in the panel's RGB565 byte order.
#[derive(Clone, Copy)]
pub struct CapturedFrame<'a> {
    pub screen_id: u8,
    pub frame: &'a [u8],
    pub width: usize,
    pub height: usize,
    pub damage: FrameDamage,
    pub at_ms: u64,
}

/// What a remote renderer receives when a requested screen repaints.
pub trait CaptureSink {
    fn frame(&mut self, frame: CapturedFrame<'_>);
}

/// Optional sink holder; a build with no remote view feature leaves it empty.
#[derive(Default)]
pub struct CaptureRegistry {
    sink: Option<Box<dyn CaptureSink>>,
}

impl CaptureRegistry {
    pub const fn new() -> Self {
        Self { sink: None }
    }

    pub fn install(&mut self, sink: Box<dyn CaptureSink>) {
        self.sink = Some(sink);
    }

    pub fn uninstall(&mut self) {
        self.sink = None;
    }

    /// Delivers only when a view holds demand for the screen and a sink is installed.
    pub fn deliver(&mut self, frame: CapturedFrame<'_>) -> bool {
        if !wanted(frame.screen_id) {
            return false;
        }
        let Some(sink) = self.sink.as_mut() else {
            return false;
        };
        sink.frame(frame);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::panel::PANEL_COLUMNS;

    struct Count(usize);

    impl CaptureSink for Count {
        fn frame(&mut self, frame: CapturedFrame<'_>) {
            assert_eq!(frame.screen_id, 3);
            assert_eq!(frame.width, PANEL_COLUMNS);
            self.0 += 1;
        }
    }

    fn offer(registry: &mut CaptureRegistry, screen_id: u8, frame: &[u8]) -> bool {
        registry.deliver(CapturedFrame {
            screen_id,
            frame,
            width: PANEL_COLUMNS,
            height: 240,
            damage: FrameDamage::FULL,
            at_ms: 1,
        })
    }

    #[test]
    fn no_view_means_no_sink_call() {
        assert!(!wanted(3));
        let mut registry = CaptureRegistry::new();
        registry.install(Box::new(Count(0)));
        assert!(!offer(&mut registry, 3, &[0; 4]));
        assert!(acquire(3));
        assert!(wanted(3));
        assert!(offer(&mut registry, 3, &[0; 4]));
        release(3);
        assert!(!wanted(3));
        assert!(!offer(&mut registry, 3, &[0; 4]));
    }

    #[test]
    fn multiple_views_share_one_capture_demand() {
        assert!(acquire(1));
        assert!(acquire(1));
        release(1);
        assert!(wanted(1), "one view is still watching");
        release(1);
        assert!(!wanted(1));
        assert!(!acquire(MAX_SCREENS as u8));
    }
}
