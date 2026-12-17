//! Main-stack high-water tracking, so a deep frame is measured, not assumed.

use core::sync::atomic::{AtomicU32, Ordering};

// Deepest main-stack use observed so far, in bytes below the ceiling: a path that can walk tens of
// kilobytes down the stack overflows silently after an innocent refactor, so the peak is measured
// rather than assumed. See [`note_stack_high_water`].
static STACK_HIGH_WATER: AtomicU32 = AtomicU32::new(0);

pub fn main_stack_bytes() -> usize {
    unsafe extern "C" {
        static _stack_start: u8;
        static _stack_end: u8;
    }
    core::ptr::addr_of!(_stack_start) as usize - core::ptr::addr_of!(_stack_end) as usize
}

fn frame_address() -> usize {
    let probe = 0_u8;
    core::ptr::addr_of!(probe) as usize
}

/// Main-stack bytes in use at the caller's frame: a lower bound on that path's depth, since
/// the frames below this one are not counted.
pub fn depth() -> usize {
    main_stack_bytes() - (frame_address() - main_stack_floor())
}

/// Records how far down the main stack the caller's frame sits. Call it from the deepest
/// frames that are expected: the caller's prologue may already have moved the stack pointer
/// past everything the assertions at link time can see.
pub fn note_stack_high_water() {
    STACK_HIGH_WATER.fetch_max(depth() as u32, Ordering::Relaxed);
}

pub fn high_water() -> usize {
    STACK_HIGH_WATER.load(Ordering::Relaxed) as usize
}

fn main_stack_floor() -> usize {
    unsafe extern "C" {
        static _stack_end: u8;
    }
    core::ptr::addr_of!(_stack_end) as usize
}
