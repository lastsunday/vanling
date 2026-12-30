//! Polls the four bench sensors wired to the S3 I²C header and logs integer readings.

#![no_std]
#![no_main]

extern crate alloc;

use core::fmt;
use embassy_executor::Spawner;
use embassy_time::{Duration, Timer};
use embedded_alloc::LlffHeap as Heap;
use esp_hal::delay::Delay;
use iot_bsp_esp::components::pcf8591::Channel;

type Board = iot_bsp_esp::Board<'static>;

const HEAP_BYTES: usize = 16 * 1024;
static mut HEAP_MEM: [u8; HEAP_BYTES] = [0; HEAP_BYTES];

#[global_allocator]
static HEAP: Heap = Heap::empty();

const INTERVAL: Duration = Duration::from_secs(2);

struct Tenths(i32);

impl fmt::Display for Tenths {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sign = if self.0 < 0 { "-" } else { "" };
        let magnitude = self.0.unsigned_abs();
        write!(f, "{sign}{}.{}", magnitude / 10, magnitude % 10)
    }
}

#[esp_rtos::main]
async fn main(_spawner: Spawner) -> ! {
    // SAFETY: called once before any allocation; the region is a private static.
    unsafe {
        HEAP.init(
            core::ptr::addr_of_mut!(HEAP_MEM) as usize,
            core::mem::size_of::<[u8; HEAP_BYTES]>(),
        );
    }

    let peripherals = iot_chip_esp::chip_init();
    iot_chip_esp::init_logging();

    let (mut board, timer, _feed, _panel) = match Board::new_sensor_only(peripherals) {
        Ok(startup) => startup,
        Err(error) => {
            log::error!("[SENSOR] bring-up failed, resetting: {error:?}");
            esp_hal::system::software_reset();
        }
    };
    iot_chip_esp::start_rtos(timer.timer0);

    let Some(mut sensors) = board.take_sensors() else {
        log::error!("[SENSOR] no sensors wired");
        loop {
            Timer::after(Duration::from_secs(1)).await;
        }
    };

    if let Err(error) = sensors.bmp180.init() {
        log::warn!("[SENSOR] bmp180 init failed: {error:?}");
    }

    let mut delay = Delay::new();
    let mut bmp_error = false;
    let mut rtc_error = false;
    let mut adc_error = false;
    let mut dht_error = false;

    // The board's self-check already read DHT12 once; wait out its 2 s minimum spacing.
    loop {
        Timer::after(INTERVAL).await;

        match sensors.bmp180.read(&mut delay) {
            Ok(reading) => {
                if bmp_error {
                    log::info!("[SENSOR] bmp180 recovered");
                    bmp_error = false;
                }
                log::info!(
                    "[SENSOR] bmp180 temp={}C pressure={}Pa",
                    Tenths(reading.temperature_c_x10),
                    reading.pressure_pa
                );
            }
            Err(error) => {
                if !bmp_error {
                    log::warn!("[SENSOR] bmp180 read failed: {error:?}");
                    bmp_error = true;
                }
            }
        }

        match sensors.ds3231.read_time() {
            Ok(time) => {
                if rtc_error {
                    log::info!("[SENSOR] ds3231 recovered");
                    rtc_error = false;
                }
                log::info!(
                    "[SENSOR] ds3231 time={:04}-{:02}-{:02} {:02}:{:02}:{:02} weekday={}",
                    time.year,
                    time.month,
                    time.date,
                    time.hour,
                    time.minute,
                    time.second,
                    time.weekday
                );
            }
            Err(error) => {
                if !rtc_error {
                    log::warn!("[SENSOR] ds3231 read failed: {error:?}");
                    rtc_error = true;
                }
            }
        }

        let mut values = [0u8; 4];
        let mut adc_failed = None;
        for (slot, channel) in [Channel::Ain0, Channel::Ain1, Channel::Ain2, Channel::Ain3]
            .into_iter()
            .enumerate()
        {
            match sensors.pcf8591.read_adc(channel, &mut delay) {
                Ok(value) => values[slot] = value,
                Err(error) => {
                    adc_failed = Some(error);
                    break;
                }
            }
        }
        match adc_failed {
            None => {
                if adc_error {
                    log::info!("[SENSOR] pcf8591 recovered");
                    adc_error = false;
                }
                log::info!(
                    "[SENSOR] pcf8591 ain0={} ain1={} ain2={} ain3={}",
                    values[0],
                    values[1],
                    values[2],
                    values[3]
                );
            }
            Some(error) => {
                if !adc_error {
                    log::warn!("[SENSOR] pcf8591 read failed: {error:?}");
                    adc_error = true;
                }
            }
        }

        match sensors.dht12.read() {
            Ok(reading) => {
                if dht_error {
                    log::info!("[SENSOR] dht12 recovered");
                    dht_error = false;
                }
                log::info!(
                    "[SENSOR] dht12 temp={}C humidity={}%",
                    Tenths(reading.temperature_c_x10),
                    Tenths(i32::from(reading.humidity_rh_x10))
                );
            }
            Err(error) => {
                if !dht_error {
                    log::warn!("[SENSOR] dht12 read failed: {error:?}");
                    dht_error = true;
                }
            }
        }
    }
}
