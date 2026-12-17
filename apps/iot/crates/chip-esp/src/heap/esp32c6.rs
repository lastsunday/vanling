use core::mem::MaybeUninit;
use core::ptr::addr_of_mut;

use super::{HeapError, Window};

pub(crate) fn try_window() -> Result<(Window, &'static str), HeapError> {
    Ok((
        Window {
            start: addr_of_mut!(DRAM_HEAP) as usize,
            len: DRAM_HEAP_BYTES,
        },
        "internal DRAM",
    ))
}

static mut DRAM_HEAP: [MaybeUninit<u8>; DRAM_HEAP_BYTES] =
    [const { MaybeUninit::uninit() }; DRAM_HEAP_BYTES];

/// Includes the 56 KiB `dram2_seg` hands the stack top (`@/records/iot/https-ws.md`): three
/// TLS page sockets need ~110 KiB beside the drivers, and the whole window is one `.bss`
/// array below the 142 KiB main stack.
const DRAM_HEAP_BYTES: usize = 184 * 1024;
