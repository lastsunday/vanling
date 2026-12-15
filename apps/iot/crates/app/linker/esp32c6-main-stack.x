/* Extend the ESP32-C6 main stack out of DRAM into DRAM2, stopping below the ROM's
 * boot stack.
 *
 * esp-hal's stack.x fills .stack from the top of the static data up to
 * ORIGIN(RWDATA) + LENGTH(RWDATA), which stops where dram2_seg begins; on this part data,
 * .bss and the 142 KiB main stack end exactly there, so nothing below the stack can grow
 * by a byte. dram2_seg's 64 KiB are unclaimed, and its top 8 KiB are the ROM's boot stack.
 *
 * The product heap is a `.bss` array below the stack, so raising `_stack_start` by the
 * 56 KiB dram2_seg leaves widens the heap by the same amount while the stack keeps its
 * own size. esp-rtos sizes the main task from `_stack_start_cpu0 - _stack_end_cpu0`.
 */

/* The ROM's boot stack, 8 KiB at the top of dram2_seg. */
ROM_BOOT_STACKS = 0x2000;

SECTIONS {
  /* NOLOAD claims the addresses without adding anything to the image. */
  .stack_dram2 (NOLOAD) : ALIGN(4) {
    . = ORIGIN(dram2_seg);
    . = ORIGIN(dram2_seg) + LENGTH(dram2_seg) - ROM_BOOT_STACKS;
  } > dram2_seg
}

/* ld takes the last assignment, and this script is linked after linkall.x. */
_stack_start = ABSOLUTE(ORIGIN(dram2_seg) + LENGTH(dram2_seg) - ROM_BOOT_STACKS);
_stack_start_cpu0 = ABSOLUTE(ORIGIN(dram2_seg) + LENGTH(dram2_seg) - ROM_BOOT_STACKS);

/* Re-derive the reservation from the TRM's memory map when this trips. */
ASSERT(
  ORIGIN(dram2_seg) + LENGTH(dram2_seg) - ROM_BOOT_STACKS == 0x4087C610,
  "dram2_seg moved: re-derive the ROM boot stack reservation before the main stack uses its top"
)
