//! Verifies the TF recording store on the S3: start, batched append, reopen, playback reads, delete.

#![no_std]
#![no_main]

extern crate alloc;

use embassy_executor::Spawner;
use embedded_alloc::LlffHeap as Heap;
use esp_hal::peripherals::Peripherals;
use esp_hal::timer::timg::TimerGroup;

const HEAP_BYTES: usize = 64 * 1024;

static mut HEAP_MEM: [u8; HEAP_BYTES] = [0; HEAP_BYTES];

#[global_allocator]
static HEAP: Heap = Heap::empty();

#[esp_rtos::main]
async fn main(_spawner: Spawner) -> ! {
    // SAFETY: called once before any allocation; the region is a private static.
    unsafe {
        HEAP.init(
            core::ptr::addr_of_mut!(HEAP_MEM) as usize,
            core::mem::size_of::<[u8; HEAP_BYTES]>(),
        );
    }

    let Peripherals {
        TIMG0,
        SDHOST,
        GPIO47,
        GPIO48,
        GPIO21,
        ..
    } = iot_chip_esp::chip_init_for_product();
    iot_chip_esp::init_logging();
    iot_chip_esp::start_rtos(TimerGroup::new(TIMG0).timer0);

    iot_app::bench::probe::recording::measure(SDHOST, GPIO47, GPIO48, GPIO21);
    loop {
        core::future::pending::<()>().await;
    }
}
