use super::Window;

pub(crate) fn try_window() -> Result<(Window, &'static str), super::HeapError> {
    Ok((
        Window {
            start: core::ptr::addr_of_mut!(DRAM_HEAP) as usize,
            len: DRAM_HEAP_BYTES,
        },
        "internal DRAM",
    ))
}

static mut DRAM_HEAP: [core::mem::MaybeUninit<u8>; DRAM_HEAP_BYTES] =
    [const { core::mem::MaybeUninit::uninit() }; DRAM_HEAP_BYTES];

/// The station page server asks for 37,760 B in one block and 64 KiB could not carry it with
/// the boot state already up; the rest of the SRAM keeps the main stack at ~155 KiB, above
/// `ESP_HAL_CONFIG_ENSURE_MAIN_STACK_MINIMUM`.
const DRAM_HEAP_BYTES: usize = 128 * 1024;
