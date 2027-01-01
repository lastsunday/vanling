//! Host smoke for the app composition: boots [`iot_app::run`] on a fake board under the std
//! backend and asserts the real intent → render pipeline, with two surfaces, two buttons and a
//! touch panel so multi-instance routing is exercised from both a button and a finger.

mod board;
mod scenario;

use embassy_executor::Spawner;
use embassy_futures::select::{Either, select};
use iot_app::runtime::Runtime;
use iot_app::{Feed, IoPlacement, Wiring, run};
use iot_core::drivers::board::HasSurface;

use self::board::{HostBoard, HostClock};

static RUNTIME: Runtime = Runtime::new();

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    let mut board = HostBoard::new();
    let surfaces = board
        .take_surfaces()
        .expect("the host board wires two surfaces");
    iot_app::runtime::feature::remote::simulation::run_host_simulations();
    match select(
        run(
            board,
            Wiring {
                device: iot_app::state::DeviceFacts::default(),
                clock: HostClock,
                runtime: &RUNTIME,
                feed: Feed::Inline,
                io: IoPlacement::Inline,
                spawner: _spawner,
                wifi: iot_app::Wifi::Unattended,
                surfaces,
                second_core_peak: || None,
                key: None,
                timezone: iot_ui_core::shared::model::UtcOffset::default(),
                sntp_server: iot_ui_core::shared::model::SntpServer::default(),
                pcf_config: iot_ui_core::shared::model::PcfConfig::default(),
                log_config: iot_ui_core::shared::model::LogConfig::default(),
                recording: None,
                storage: None,
                files: None,
                control: None,
                logs: None,
                sensors: None,
            },
        ),
        scenario::scenario(&RUNTIME.bus, &RUNTIME.network),
    )
    .await
    {
        Either::First(never) => match never {},
        Either::Second(()) => {}
    }
}
