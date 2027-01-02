#![cfg_attr(not(test), no_std)]

extern crate alloc;

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::cell::Cell;

use crate::state::{Backed, Boot, DeviceFacts, DeviceManager, PageId};
use embassy_executor::{SendSpawner, Spawner};
use embassy_futures::join::join;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use iot_core::config::Configurator;
use iot_core::demand::ClockSink;
use iot_core::drivers::board::{
    DeviceControl, HasAudio, HasCamera, HasDiagnostics, HasInput, HasMotion, HasPlayback,
    HasRecording, HasStorage,
};
use iot_core::drivers::input::PollEntry;
use iot_core::drivers::log_ring::LogDrain;
use iot_core::drivers::playback::Speaker;
use iot_core::drivers::surface::WiredSurface;
use iot_core::web::DeviceKey;

mod assets;
pub mod bench;
pub(crate) mod render;
pub mod runtime;
pub mod services;
pub use iot_ui_core::shared;
pub mod state;
#[cfg(any(test, feature = "wifi", feature = "host"))]
pub mod web;

use render::RemoteSink;
use render::wire;
use runtime::Runtime;
use runtime::coordinator::VoiceSystem;
use runtime::coordinator::{
    CaptureSystem, DemandSystem, FilesSystem, GovernorSystem, HttpSystem, MediaSystem,
    NetworkSystem, NoticeSystem, PageSystem, PlaybackSystem, RecordingSystem, Schedule,
    StatusSystem, SystemLogSystem, SystemSystem, WebSystem, run_loop,
};
use runtime::feature::input::{IntentBus, input_task};
use runtime::feature::playback::{playback_tasks, share};
use runtime::feature::remote::RemoteHub;
use runtime::system::System;
use runtime::workers::sensors::{SensorPort, no_sensor_task, sensor_task};
use runtime::workers::{FeedWake, Input, Playback, SharedDemand};
use state::env::{boot_override, boot_page, lang, theme};

pub enum Feed {
    Interrupt(SendSpawner),
    Inline,
}

/// Placement changes timing, never meaning.
#[derive(Clone, Copy)]
pub enum IoPlacement {
    Inline,
    Elsewhere(&'static IoQueue),
}

/// One slot: the driver half is sent exactly once, at boot.
pub type IoQueue = Channel<CriticalSectionRawMutex, Io, 1>;

/// The half that touches drivers and blocks, so it must not share the coordinator's executor.
pub struct Io {
    pub sources: Vec<PollEntry>,
    pub configurator: Configurator,
    pub input: Input<'static>,
    pub speaker: Option<&'static runtime::feature::playback::Shared>,
    pub playback: &'static Playback,
    pub feed: Feed,
    /// Where this half reports upward; a second-core task cannot reach the coordinator's stack.
    pub bus: &'static IntentBus,
    /// The feeder's poke, carried for the same reason as `bus`.
    pub feed_wake: &'static FeedWake,
    /// The input task feeds remote pointers and buttons through this shared handle.
    pub remote: &'static RemoteHub,
    pub sensors: Option<Box<dyn SensorPort>>,
    pub sensor_clock: &'static runtime::workers::sensors::SensorClock,
    /// Injected by the composition root so the library names no chip family.
    pub second_core_peak: fn() -> Option<(usize, usize)>,
}

impl RemoteSink for RemoteHub {
    fn offer_frame(&self, frame: iot_core::drivers::capture::CapturedFrame<'_>) {
        RemoteHub::offer_frame(self, frame);
    }

    fn has_demand(&self, screen_id: u8) -> bool {
        RemoteHub::has_demand(self, screen_id)
    }

    fn take_snapshot_request(&self, screen_id: u8) -> bool {
        RemoteHub::take_snapshot_request(self, screen_id)
    }

    fn offer_snapshot_with_pixels(
        &self,
        screen_id: u8,
        snapshot: &crate::shared::snapshot::FrameSnapshot,
        pixels: Option<iot_core::remote::ScenePixels<'_>>,
        overrides: crate::shared::snapshot::FrameOverrides,
    ) {
        RemoteHub::offer_snapshot_with_pixels(self, screen_id, snapshot, pixels, overrides);
    }
}

/// The board's own closure, so `run` names neither the radio nor its driver.
pub struct NetworkWorker(
    Box<
        dyn FnOnce(
            Spawner,
            Option<&'static runtime::feature::playback::Shared>,
            &'static runtime::feature::voice::VoiceHub,
        ),
    >,
);

impl NetworkWorker {
    pub fn new(
        start: impl FnOnce(
            Spawner,
            Option<&'static runtime::feature::playback::Shared>,
            &'static runtime::feature::voice::VoiceHub,
        ) + 'static,
    ) -> Self {
        Self(Box::new(start))
    }

    fn spawn(
        self,
        spawner: Spawner,
        speaker: Option<&'static runtime::feature::playback::Shared>,
        voice: &'static runtime::feature::voice::VoiceHub,
    ) {
        (self.0)(spawner, speaker, voice);
    }
}

/// The radio as the composition root hands it over: `Absent` leaves the Network page dark,
/// `Unattended` is a wired radio this composition starts no worker for, `Worker` starts one.
pub enum Wifi {
    Absent,
    Unattended,
    Worker(NetworkWorker),
}

impl Wifi {
    /// The page's gate is the radio, not the worker.
    pub const fn wired(&self) -> bool {
        !matches!(self, Self::Absent)
    }
}

pub struct Wiring<C> {
    pub device: DeviceFacts,
    pub clock: C,
    pub runtime: &'static Runtime,
    pub feed: Feed,
    pub wifi: Wifi,
    pub surfaces: Vec<WiredSurface>,
    /// Where the driver half runs; only the caller knows how many cores it has.
    pub io: IoPlacement,
    /// Every other worker is spawned by whoever owns its drivers, before this call.
    pub spawner: Spawner,
    /// `None` when the part has no second core. Injected by the family entry point, like the
    /// clock.
    pub second_core_peak: fn() -> Option<(usize, usize)>,
    pub key: Option<DeviceKey>,
    /// Fixed local display offset loaded from the stored settings.
    pub timezone: iot_ui_core::shared::model::UtcOffset,
    /// SNTP server loaded from the stored settings.
    pub sntp_server: iot_ui_core::shared::model::SntpServer,
    /// PCF8591 channel meanings loaded from the stored settings.
    pub pcf_config: iot_ui_core::shared::model::PcfConfig,
    /// System log flush interval, segment/total caps and retention loaded from storage.
    pub log_config: iot_ui_core::shared::model::LogConfig,
    /// The saved-recording store the link and coordinator share; `None` when the board wired
    /// no partition. Taken by the composition root before the link can be built.
    pub recording: Option<&'static runtime::feature::recording::RecordingHub>,
    /// The shared card handle, when the composition root took it before the link was built.
    pub storage: Option<runtime::feature::storage::SharedStorage>,
    /// The file-management service shared by every `/ws` control session.
    pub files: Option<&'static runtime::feature::files::FilesHub>,
    /// The board's reset control; `None` on a host board without reset hardware.
    pub control: Option<&'static dyn DeviceControl>,
    /// Drain handle for the chip's system log ring; `None` on hosts with no ring.
    pub logs: Option<LogDrain>,
    pub sensors: Option<Box<dyn SensorPort>>,
}

async fn io_loop(io: Io) {
    let Io {
        sources,
        configurator,
        input,
        speaker,
        playback,
        feed,
        bus,
        feed_wake,
        second_core_peak,
        remote,
        mut sensors,
        sensor_clock,
    } = io;
    let sensor = async {
        match sensors.take() {
            Some(port) => sensor_task(port, sensor_clock, bus).await,
            None => no_sensor_task().await,
        }
    };
    match join(
        join(
            input_task(bus, sources, &configurator, input, second_core_peak, remote),
            playback_tasks(speaker, feed, playback, bus, feed_wake),
        ),
        sensor,
    )
    .await {}
}

#[embassy_executor::task]
pub async fn run_io(io: Io) {
    io_loop(io).await
}

/// On a second core it is spawned before the coordinator has built the bundle.
#[embassy_executor::task]
pub async fn run_io_from(queue: &'static IoQueue) {
    let io = queue.receive().await;
    io_loop(io).await
}

/// The coordinator half with no extra system.
pub async fn run<B, C>(board: B, wiring: Wiring<C>) -> !
where
    B: HasInput
        + HasMotion
        + HasAudio
        + HasPlayback
        + HasCamera
        + HasRecording
        + HasStorage
        + HasDiagnostics,
    C: ClockSink,
{
    run_with(board, wiring, None).await
}

/// `extra` is the one system the caller may add; only the panel replay's entry uses it.
pub(crate) async fn run_with<B, C>(
    mut board: B,
    wiring: Wiring<C>,
    extra: Option<Box<dyn System>>,
) -> !
where
    B: HasInput
        + HasMotion
        + HasAudio
        + HasPlayback
        + HasCamera
        + HasRecording
        + HasStorage
        + HasDiagnostics,
    C: ClockSink,
{
    let Wiring {
        device,
        mut clock,
        runtime,
        feed,
        wifi,
        surfaces,
        io,
        spawner,
        second_core_peak,
        key,
        timezone,
        sntp_server,
        pcf_config,
        log_config,
        recording,
        storage,
        files,
        control,
        logs,
        sensors,
    } = wiring;
    let bus = &runtime.bus;
    let capture = &runtime.capture;
    let network = &runtime.network;
    let scan = &network.scan;
    let http = &network.http;
    let playback = &runtime.playback;
    let feed_wake = &runtime.feed_wake;
    let readiness = &runtime.readiness;
    let web = &runtime.web;
    let remote = &runtime.remote;

    // Take everything off the board once; nothing below asks it anything again.
    let mut sources = board.take_input().unwrap_or_default();
    let motion = board.take_motion();
    let audio = board.take_audio(capture);
    let speaker = board.take_playback();
    let camera = board.take_camera();
    let diagnostics = board.take_diagnostics();
    let mut storage = storage;
    let recording = recording.or_else(|| {
        let flash = board.take_recordings();
        let shared = storage
            .unwrap_or_else(|| runtime::feature::storage::SharedStorage::new(board.take_storage()));
        storage = Some(shared);
        runtime::feature::recording::open_hub(shared, flash)
    });
    let files = files.or_else(|| {
        board.supports_files().then(|| {
            let shared = storage.unwrap_or_else(|| {
                runtime::feature::storage::SharedStorage::new(board.take_storage())
            });
            storage = Some(shared);
            runtime::feature::files::FilesHub::shared(shared, recording)
        })
    });
    let media_enabled = files.is_some() && storage.is_some();
    let motion_caps = board.motion_capabilities();
    let backed = Backed {
        files: files.is_some(),
        motion: motion.is_some().then_some(motion_caps),
        audio: audio.is_some(),
        playback: speaker.is_some(),
        camera: camera.is_some(),
        network: wifi.wired(),
        recording: recording.is_some(),
    };
    if !matches!(&wifi, Wifi::Worker(_)) {
        // No worker means no radio to wait for: the boot can finish its network half here.
        readiness.note_network();
    }
    let configurator = Configurator::new(board.motion_configurations());
    sources.extend(motion);
    sources.extend(audio);
    let buttons = sources
        .iter()
        .filter_map(PollEntry::button_info)
        .collect::<Vec<_>>();
    remote.set_buttons(buttons);

    log::info!(
        "[MOTION] {}, capabilities 0x{:X}",
        if backed.motion.is_some() {
            "wired"
        } else {
            "absent"
        },
        motion_caps.bits(),
    );
    if !backed.playback {
        log::info!("[PLAY] no speaker wired");
    }
    if !backed.camera {
        log::info!("[CAM] no camera wired, the Camera page stays dark");
    }

    let (renderers, surface_roles) = wire(surfaces, camera, remote);
    let mut manager = Box::new(DeviceManager::boot(Boot {
        device,
        backed,
        demand_keys: backed.demand_keys(),
        surface_roles,
        boot_page: boot_page(),
        lang: lang(),
        theme: theme(),
        overrides: boot_override(),
        key,
        timezone,
        sntp_server,
        pcf_config,
        log_config,
    }));
    let boot = manager.boot_page();
    if boot != PageId::Input {
        log::info!("[IOT] boot page is {boot:?}");
    }
    log::info!(
        "[IOT] words in {:?}, theme {:?}",
        manager.state_ref().lang,
        manager.state_ref().theme
    );

    // One shared handle: the feed runs on the preemptible executor, and the codec's I2C calls must not.
    let shared = speaker.map(|speaker| share(speaker as Box<dyn Speaker>));
    // Leaked because the driver half outlives this future and cannot borrow the coordinator's stack.
    let demand: &'static SharedDemand =
        Box::leak(Box::new(SharedDemand::new(Cell::new(*manager.demand()))));
    // The voice hub stays lazy: the outgoing lane and each session allocate on first use.
    let voice = Box::leak(Box::new(runtime::feature::voice::VoiceHub::new()));
    log::info!("[IOT] demand {}", manager.demand());

    let drivers = Io {
        sources,
        configurator,
        input: Input::new(demand, capture),
        speaker: shared,
        playback,
        feed,
        bus,
        feed_wake,
        second_core_peak,
        remote,
        sensors,
        sensor_clock: &runtime.sensor_clock,
    };
    match io {
        IoPlacement::Inline => {
            spawner.spawn(run_io(drivers).expect("the driver task fits its slot"));
        }
        IoPlacement::Elsewhere(queue) => queue.send(drivers).await,
    }

    if let Wifi::Worker(worker) = wifi {
        worker.spawn(spawner, shared, voice);
    }
    if media_enabled && let Some(storage) = storage {
        spawner.spawn(
            runtime::feature::media::task(&runtime.media, bus, storage, shared, files)
                .expect("the media task fits its slot"),
        );
    }

    let state = manager.state_ref();
    let mut schedule = Schedule::new();
    schedule.register(CaptureSystem::new(capture));
    schedule.register(NetworkSystem::new(state, network));
    schedule.register(SystemSystem::new(control).with_clock(&runtime.sensor_clock));
    schedule.register(HttpSystem::new(http));
    schedule.register(StatusSystem);
    schedule.register(WebSystem::new(web, diagnostics));
    if let (Some(source), Some(storage), Some(files)) = (logs, storage, files) {
        schedule.register(SystemLogSystem::new(source, storage, files));
    }
    schedule.register(PlaybackSystem::new(state.playback, playback, shared));
    schedule.register(RecordingSystem::new(recording, shared));
    schedule.register(MediaSystem::new(&runtime.media, media_enabled, remote));
    if let Some(files) = files {
        schedule.register(FilesSystem::new(files));
    }
    if backed.audio || backed.playback || recording.is_some() {
        // A board with none has no voice path to run; registering it would only add dead heap
        // to the C6's page server.
        schedule.register(VoiceSystem::new(shared, voice, recording));
    }
    schedule.register(NoticeSystem);
    schedule.register(PageSystem::new());
    schedule.register(DemandSystem::new(Input::new(demand, capture)));
    schedule.register(GovernorSystem::new(&mut clock));
    if let Some(system) = extra {
        schedule.register_boxed(system);
    }

    run_loop(
        bus,
        capture,
        scan,
        http,
        &runtime.media_wake,
        readiness,
        remote,
        voice,
        shared,
        renderers,
        &mut manager,
        &mut schedule,
    )
    .await
}
