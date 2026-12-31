//! The sensor worker owns the blocking I²C reads and publishes one complete inventory at a
//! time. Clock writes arrive through a one-slot channel so the coordinator never touches I²C.

use alloc::boxed::Box;
use embassy_futures::select::{Either, select};
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embassy_time::{Duration, Timer};
use iot_ui_core::shared::intent::{BusinessIntent, Intent, SystemIntent};
use iot_ui_core::shared::model::{CivilTime, ClockWrite, SensorSnapshot};

use crate::runtime::feature::input::IntentBus;

const POLL_INTERVAL: Duration = Duration::from_secs(2);

pub struct SensorClock(Channel<CriticalSectionRawMutex, CivilTime, 1>);

impl SensorClock {
    pub const fn new() -> Self {
        Self(Channel::new())
    }

    pub fn request(&self, time: CivilTime) -> bool {
        self.0.try_send(time).is_ok()
    }

    async fn receive(&self) -> CivilTime {
        self.0.receive().await
    }
}

impl Default for SensorClock {
    fn default() -> Self {
        Self::new()
    }
}

pub trait SensorPort: Send {
    fn poll(&mut self) -> SensorSnapshot;
    fn set_clock(&mut self, time: CivilTime) -> Result<(), &'static str>;
}

async fn publish(port: &mut dyn SensorPort, bus: &'static IntentBus) {
    let snapshot = port.poll();
    bus.send(Intent::Business(BusinessIntent::System(
        SystemIntent::Sensors(snapshot),
    )))
    .await;
}

pub async fn sensor_task(
    mut port: Box<dyn SensorPort>,
    clock: &'static SensorClock,
    bus: &'static IntentBus,
) -> ! {
    publish(port.as_mut(), bus).await;
    loop {
        match select(clock.receive(), Timer::after(POLL_INTERVAL)).await {
            Either::First(time) => {
                let result = match port.set_clock(time) {
                    Ok(()) => {
                        log::info!("[SENSOR] clock written and verified");
                        ClockWrite::Confirmed
                    }
                    Err(error) => {
                        log::warn!("[SENSOR] clock write failed: {error}");
                        ClockWrite::Failed
                    }
                };
                bus.send(Intent::Business(BusinessIntent::System(
                    SystemIntent::ClockWrite(result),
                )))
                .await;
                // Restart the poll interval instead of polling immediately: DHT12 needs at
                // least two seconds between reads, and the next scheduled poll publishes the
                // readback snapshot.
                continue;
            }
            Either::Second(()) => {}
        }
        publish(port.as_mut(), bus).await;
    }
}

pub fn no_sensor_task() -> impl core::future::Future<Output = ()> {
    core::future::pending()
}

#[cfg(all(feature = "sensors", feature = "lckfb-szpi-esp32s3"))]
pub fn adapter(set: iot_bsp_esp::SensorSet) -> Box<dyn SensorPort> {
    Box::new(BspSensorPort { set })
}

#[cfg(all(feature = "sensors", feature = "lckfb-szpi-esp32s3"))]
struct BspSensorPort {
    set: iot_bsp_esp::SensorSet,
}

#[cfg(all(feature = "sensors", feature = "lckfb-szpi-esp32s3"))]
impl SensorPort for BspSensorPort {
    fn poll(&mut self) -> SensorSnapshot {
        let mut delay = esp_hal::delay::Delay::new();
        let readings = self.set.poll(&mut delay);
        let mut entries = [iot_ui_core::shared::model::SensorEntry::empty();
            iot_ui_core::shared::model::MAX_SENSOR_ENTRIES];
        let mut len = 0;
        for reading in readings.entries() {
            let kind = match reading.kind {
                iot_bsp_esp::SensorKind::Bmp180 => 0,
                iot_bsp_esp::SensorKind::Dht12 => 1,
                iot_bsp_esp::SensorKind::Ds3231 => 2,
                iot_bsp_esp::SensorKind::Pcf8591 => 3,
            };
            let state = reading.state.code();
            entries[len] = match kind {
                0 => iot_ui_core::shared::model::SensorEntry::bmp180(
                    reading.address,
                    state,
                    reading.temperature_c_x10.unwrap_or(0) as i16,
                    reading.pressure_pa.unwrap_or(0),
                ),
                1 => iot_ui_core::shared::model::SensorEntry::dht12(
                    reading.address,
                    state,
                    reading.temperature_c_x10.unwrap_or(0) as i16,
                    reading.humidity_rh_x10.unwrap_or(0),
                ),
                2 => iot_ui_core::shared::model::SensorEntry::ds3231(
                    reading.address,
                    state,
                    reading
                        .clock
                        .map(|clock| CivilTime {
                            year: clock.year,
                            month: clock.month,
                            date: clock.date,
                            hour: clock.hour,
                            minute: clock.minute,
                            second: clock.second,
                        })
                        .unwrap_or_default(),
                ),
                _ => iot_ui_core::shared::model::SensorEntry::pcf8591(
                    reading.address,
                    state,
                    reading.raw_adc.unwrap_or([0; 4]),
                ),
            };
            len += 1;
        }
        let mut snapshot = SensorSnapshot::default();
        snapshot.supported = true;
        snapshot.set(&entries[..len]);
        snapshot
    }

    fn set_clock(&mut self, time: CivilTime) -> Result<(), &'static str> {
        self.set.set_clock(iot_bsp_esp::CivilDateTime {
            year: time.year,
            month: time.month,
            date: time.date,
            hour: time.hour,
            minute: time.minute,
            second: time.second,
        })
    }
}

#[cfg(not(all(feature = "sensors", feature = "lckfb-szpi-esp32s3")))]
pub fn adapter(_set: ()) -> Box<dyn SensorPort> {
    unreachable!("no sensor adapter on this target")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_channel_holds_only_one_pending_write() {
        let clock = SensorClock::new();
        let time = CivilTime {
            year: 2026,
            month: 12,
            date: 30,
            hour: 23,
            minute: 59,
            second: 58,
        };
        assert!(clock.request(time));
        assert!(!clock.request(time));
    }

    #[test]
    fn an_absent_inventory_is_still_supported() {
        let mut snapshot = SensorSnapshot::default();
        snapshot.supported = true;
        assert!(snapshot.entries().is_empty());
        assert!(!snapshot.environment_present());
        assert!(!snapshot.clock_present());
    }
}
