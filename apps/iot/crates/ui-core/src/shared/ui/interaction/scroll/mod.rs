//! Scroll state for a page whose content outgrows its box: offsets, the fling after release, the
//! edge bounce, and the travel a thumb needs. A page measures its regions once, then drives them
//! with [`ScrollState::scroll`] and advances them with [`ScrollState::tick`].

mod controller;
mod drag;
mod sample;
mod state;

#[cfg(test)]
mod tests;

pub use controller::Scroll;
pub use drag::{
    BAR, DRAG_SLOP, Drag, MIN_THUMB, Press, STILL_GAP_MS, fling_speed, lift, swipe_lines, thumb,
};
pub use state::{
    BAR_FADE_MS, BAR_HOLD_MS, FLING_MAX_PX_S, FLING_MIN_PX_S, LINE_PX, REPAINT_MS, STEP_LINES,
    STOP_PX_S, ScrollConfig, ScrollState,
};
