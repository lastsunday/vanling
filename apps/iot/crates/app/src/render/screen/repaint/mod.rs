//! When a frame drift earns a full-frame repaint.

use crate::services::descriptor;
use crate::shared::route::PageId;
use crate::shared::snapshot::FrameSnapshot;
use crate::shared::surface::footer_changed;
#[cfg(test)]
use iot_core::demand::DemandKey;
use iot_core::demand::Mode;

#[cfg(test)]
use crate::services::REPAINT_FLOOR_MS;

/// How many display steps a change-gated page waits before drift earns a repaint.
const ON_CHANGE_STRIDE: u64 = 4;

#[cfg(test)]
pub(super) fn repaint_due(
    page: PageId,
    prev: &FrameSnapshot,
    next: &FrameSnapshot,
    since_ms: u64,
    overlay: bool,
) -> bool {
    repaint_due_mode(
        page,
        prev,
        next,
        since_ms,
        overlay,
        next.demand.claim(DemandKey::DISPLAY).mode,
    )
}

pub(super) fn repaint_due_mode(
    page: PageId,
    prev: &FrameSnapshot,
    next: &FrameSnapshot,
    since_ms: u64,
    overlay: bool,
    mode: Mode,
) -> bool {
    let step = descriptor(page).repaint_step_ms();
    match mode {
        Mode::Off => return false,
        Mode::OnChange => {
            return prev.theme != next.theme
                || (since_ms >= step * ON_CHANGE_STRIDE && prev != next);
        }
        Mode::Continuous => {}
    }
    // Every page that prints a word or draws with the palette has to be redrawn when either
    // changes, including the ones whose own snapshot did not move.
    if prev.theme != next.theme || prev.lang != next.lang {
        return true;
    }
    if since_ms < step {
        // The frame that ends an animation is drawn even inside the floor: the glide's last
        // offset would otherwise never reach the glass.
        let settled = prev.page == next.page && prev.animating() && !next.animating();
        if !settled {
            return false;
        }
    }
    descriptor(page).repaints_on(prev, next, overlay) || footer_changed(prev, next)
}

/// The same question with the floor taken out: a frame this answers `true` for is one the page
/// wants drawn, so a screen holding it back must keep the loop awake. The diff offers each frame
/// once, so waiting for the next one is waiting for nothing.
#[cfg(test)]
pub(super) fn repaint_wanted(
    page: PageId,
    prev: &FrameSnapshot,
    next: &FrameSnapshot,
    overlay: bool,
) -> bool {
    repaint_wanted_mode(
        page,
        prev,
        next,
        overlay,
        next.demand.claim(DemandKey::DISPLAY).mode,
    )
}

pub(super) fn repaint_wanted_mode(
    page: PageId,
    prev: &FrameSnapshot,
    next: &FrameSnapshot,
    overlay: bool,
    mode: Mode,
) -> bool {
    match mode {
        Mode::Off => false,
        Mode::OnChange => prev != next,
        Mode::Continuous => {
            prev.theme != next.theme
                || prev.lang != next.lang
                || footer_changed(prev, next)
                || descriptor(page).repaints_on(prev, next, overlay)
        }
    }
}

#[cfg(test)]
mod tests;
