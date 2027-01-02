//! The systems the coordinator runs once per frame, and the contract they share.

mod capture;
mod demand;
mod files;
mod governor;
mod http;
mod media;
mod network;
mod notice;
mod page;
mod playback;
mod recording;
mod status;
mod system;
mod system_log;
mod voice;
mod web;

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::vec::Vec;
use core::any::TypeId;

use crate::runtime::feature::input::{INTENT_SLOTS, IntentBus};
use crate::runtime::system::System;
use crate::runtime::workers::COMMAND_SLOTS;
use crate::state::{Command, DeviceManager};
use iot_core::ui::Layout;

pub(crate) use self::capture::CaptureSystem;
pub(crate) use self::demand::DemandSystem;
pub(crate) use self::files::FilesSystem;
pub(crate) use self::governor::GovernorSystem;
pub(crate) use self::http::HttpSystem;
pub(crate) use self::media::MediaSystem;
pub(crate) use self::network::NetworkSystem;
pub(crate) use self::notice::NoticeSystem;
pub(crate) use self::page::PageSystem;
pub(crate) use self::playback::PlaybackSystem;
pub(crate) use self::recording::RecordingSystem;
pub(crate) use self::status::StatusSystem;
pub(crate) use self::system::SystemSystem;
pub(crate) use self::system_log::SystemLogSystem;
pub(crate) use self::voice::VoiceSystem;
pub(crate) use self::web::WebSystem;

/// One pass can carry a command per intent, so the network inbox must be at least that deep:
/// on the normal path nothing is given up.
const _: () = assert!(COMMAND_SLOTS >= INTENT_SLOTS);

/// Registration order is execution order, so the composition root decides a frame's sequence.
pub(crate) struct Schedule<'a> {
    steps: Vec<Box<dyn System + 'a>>,
    /// Keyed by the payload its `Command` variant carries; `register` builds it.
    owners: BTreeMap<TypeId, usize>,
}

impl<'a> Schedule<'a> {
    pub(crate) fn new() -> Self {
        Self {
            steps: Vec::new(),
            owners: BTreeMap::new(),
        }
    }

    pub(crate) fn register(&mut self, system: impl System + 'a) {
        self.register_boxed(Box::new(system));
    }

    /// For a system the caller already boxed.
    pub(crate) fn register_boxed(&mut self, system: Box<dyn System + 'a>) {
        if let Some(kind) = system.takes() {
            let slot = self.steps.len();
            assert!(
                self.owners.insert(kind, slot).is_none(),
                "two systems take the same command type"
            );
        }
        self.steps.push(system);
    }

    /// Each intent is applied, its command delivered, and only then is every system asked to
    /// react: two edges in one frame must not collapse into the last one. The ring's refusal
    /// count is folded first, so the snapshot moves with the frame it belongs to.
    #[inline(never)]
    pub(crate) fn process_intents(
        &mut self,
        bus: &IntentBus,
        manager: &mut DeviceManager,
        layout: &Layout,
    ) {
        manager.observe_dropped(bus.dropped_count());
        while let Ok(intent) = bus.try_receive() {
            let mut command: Option<Command> = manager.apply_intent(intent, layout);
            self.deliver(&mut command);
            for step in &mut self.steps {
                step.intent(manager);
            }
        }
    }

    /// Logged in release too: `debug_assert` alone is compiled out of the product build.
    fn deliver(&mut self, command: &mut Option<Command>) {
        let Some(kind) = command.as_ref().map(Command::type_id) else {
            return;
        };
        if let Some(&owner) = self.owners.get(&kind) {
            self.steps[owner].take(command);
        }
        if let Some(rest) = command.as_ref() {
            log::error!("[COORD] no system takes {rest:?}");
        }
        debug_assert!(command.is_none(), "no system takes {command:?}");
    }

    #[inline(never)]
    pub(crate) fn tick(&mut self, manager: &mut DeviceManager, now_ms: u32) {
        for step in &mut self.steps {
            step.tick(manager, now_ms);
        }
    }
}

#[cfg(test)]
pub(crate) mod test_support {
    use alloc::boxed::Box;
    use alloc::vec;
    use alloc::vec::Vec;
    use core::ops::Range;

    use iot_core::drivers::credentials::{FlashRegion, RegionError};
    use iot_core::drivers::media;
    use iot_core::drivers::recording::{RecordError, Recording, Recordings, SLOT_BYTES, Store};

    use crate::runtime::feature::recording::RecordingHub;
    use crate::runtime::feature::voice::{Encoder, OPUS_FRAME_SAMPLES, OPUS_MAX_PACKET_BYTES};
    use crate::state::{Backed, Boot, DeviceManager};

    pub(crate) struct TestRegion {
        bytes: Vec<u8>,
    }

    impl TestRegion {
        pub(crate) fn new(slots: usize) -> Self {
            Self {
                bytes: vec![0xFF; slots * SLOT_BYTES as usize],
            }
        }

        fn range(offset: u32, bytes: u32, len: usize) -> Result<Range<usize>, RegionError> {
            let end = offset.checked_add(bytes).ok_or(RegionError::OutOfRange)?;
            if end > len as u32 {
                return Err(RegionError::OutOfRange);
            }
            Ok(offset as usize..end as usize)
        }
    }

    impl FlashRegion for TestRegion {
        fn len(&self) -> u32 {
            self.bytes.len() as u32
        }

        fn read(&mut self, offset: u32, into: &mut [u8]) -> Result<(), RegionError> {
            let range = Self::range(offset, into.len() as u32, self.bytes.len())?;
            into.copy_from_slice(&self.bytes[range]);
            Ok(())
        }

        fn write(&mut self, offset: u32, bytes: &[u8]) -> Result<(), RegionError> {
            if !offset.is_multiple_of(4) || !bytes.len().is_multiple_of(4) {
                return Err(RegionError::Misaligned);
            }
            let range = Self::range(offset, bytes.len() as u32, self.bytes.len())?;
            self.bytes[range].copy_from_slice(bytes);
            Ok(())
        }

        fn erase(&mut self, offset: u32, bytes: u32) -> Result<(), RegionError> {
            if !offset.is_multiple_of(4096) || !bytes.is_multiple_of(4096) {
                return Err(RegionError::Misaligned);
            }
            let range = Self::range(offset, bytes, self.bytes.len())?;
            self.bytes[range].fill(0xFF);
            Ok(())
        }
    }

    pub(crate) fn recording_hub(slots: usize) -> &'static RecordingHub {
        let (store, _) = Store::open(TestRegion::new(slots));
        RecordingHub::shared(Box::new(store))
    }

    struct FaultStore {
        inner: Store<TestRegion>,
        appends: usize,
        fail_after: usize,
    }

    impl Recordings for FaultStore {
        fn slots(&self) -> usize {
            self.inner.slots()
        }

        fn is_recording(&self) -> bool {
            self.inner.is_recording()
        }

        fn active_id(&self) -> Option<u8> {
            self.inner.active_id()
        }

        fn recordings(&self) -> Vec<Recording> {
            self.inner.recordings()
        }

        fn recording(&self, id: u8) -> Option<Recording> {
            self.inner.recording(id)
        }

        fn start(&mut self) -> Result<u8, RecordError> {
            self.inner.start()
        }

        fn append(&mut self, opus: &[u8], frame_ms: u32) -> Result<(), RecordError> {
            if self.appends >= self.fail_after {
                return Err(RecordError::Full);
            }
            self.inner.append(opus, frame_ms)?;
            self.appends += 1;
            Ok(())
        }

        fn stop(&mut self) -> Result<Option<Recording>, RecordError> {
            self.inner.stop()
        }

        fn delete(&mut self, id: u8) -> Result<bool, RecordError> {
            self.inner.delete(id)
        }

        fn read_payload(
            &mut self,
            id: u8,
            offset: u32,
            into: &mut [u8],
        ) -> Result<usize, RecordError> {
            self.inner.read_payload(id, offset, into)
        }

        fn read_frame(
            &mut self,
            id: u8,
            offset: u32,
            out: &mut [u8],
        ) -> Result<Option<(u32, usize)>, RecordError> {
            self.inner.read_frame(id, offset, out)
        }
    }

    pub(crate) fn fault_hub(slots: usize, fail_after: usize) -> &'static RecordingHub {
        let (inner, _) = Store::open(TestRegion::new(slots));
        RecordingHub::shared(Box::new(FaultStore {
            inner,
            appends: 0,
            fail_after,
        }))
    }

    /// A deterministic tone, one packet per 20 ms frame.
    pub(crate) fn opus_frames(count: usize) -> Vec<Vec<u8>> {
        let mut encoder = Encoder::new();
        let mut frames = Vec::with_capacity(count);
        let mut packet = [0u8; OPUS_MAX_PACKET_BYTES];
        for frame in 0..count {
            let pcm: Vec<i16> = (0..OPUS_FRAME_SAMPLES)
                .map(|index| {
                    let phase = ((index + frame * 37) % 36) as i32;
                    let triangle = if phase < 18 { phase } else { 36 - phase } - 9;
                    (triangle * 1_300) as i16
                })
                .collect();
            let len = encoder
                .encode(&pcm, &mut packet)
                .expect("the test tone encodes");
            frames.push(packet[..len].to_vec());
        }
        frames
    }

    pub(crate) fn recording_manager() -> DeviceManager {
        DeviceManager::boot(Boot {
            backed: Backed {
                files: false,
                audio: true,
                playback: true,
                recording: true,
                ..Backed::NONE
            },
            ..Default::default()
        })
    }

    pub(crate) fn media_lock() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub(crate) struct MediaBits;

    impl MediaBits {
        pub(crate) fn grant(bits: u8) -> Self {
            media::release(media::WANT_MIC | media::WANT_RECORDING);
            media::demand(bits);
            Self
        }
    }

    impl Drop for MediaBits {
        fn drop(&mut self) {
            media::release(media::WANT_MIC | media::WANT_RECORDING);
        }
    }
}

#[cfg(test)]
mod tests {
    //! The registry's contract: registration order is execution order, each intent reaches
    //! every system once, and a frame ticks each system once.

    use alloc::boxed::Box;
    use alloc::rc::Rc;
    use alloc::sync::Arc;
    use core::cell::RefCell;
    use core::sync::atomic::{AtomicUsize, Ordering};

    use super::*;
    use crate::runtime::feature::input::IntentBus;
    use crate::shared::intent::{
        BusinessIntent, Intent, LightAction, NavigationIntent, SystemIntent,
    };
    use crate::state::{Backed, Boot, DeviceManager, LightState};
    use iot_core::drivers::board::DeviceControl;
    use iot_core::drivers::surface::SurfaceRole;

    #[derive(Clone)]
    struct Recorder {
        name: &'static str,
        log: Rc<RefCell<Vec<&'static str>>>,
    }

    impl System for Recorder {
        fn tick(&mut self, _manager: &mut DeviceManager, _now_ms: u32) {
            self.log.borrow_mut().push(self.name);
        }

        fn intent(&mut self, _manager: &DeviceManager) {
            self.log.borrow_mut().push(self.name);
        }
    }

    fn manager() -> DeviceManager {
        DeviceManager::boot(Boot {
            backed: Backed {
                files: false,
                network: true,
                ..Backed::NONE
            },
            surface_roles: [SurfaceRole::Lamp, SurfaceRole::Absent],
            ..Default::default()
        })
    }

    #[test]
    fn tick_and_intent_visit_the_registry_in_registration_order() {
        let bus = IntentBus::new();
        let mut manager = manager();
        let log = Rc::new(RefCell::new(Vec::new()));
        let mut schedule = Schedule::new();
        schedule.register(Recorder {
            name: "first",
            log: Rc::clone(&log),
        });
        schedule.register(Recorder {
            name: "second",
            log: Rc::clone(&log),
        });

        let _ = bus.try_send(Intent::Business(BusinessIntent::Navigation(
            NavigationIntent::NextPage,
        )));
        let _ = bus.try_send(Intent::Business(BusinessIntent::Navigation(
            NavigationIntent::NextPage,
        )));
        schedule.process_intents(&bus, &mut manager, &Layout::EMPTY);
        schedule.tick(&mut manager, 0);

        assert_eq!(
            &*log.borrow(),
            &[
                "first", "second", // the first intent
                "first", "second", // the second intent
                "first", "second", // the frame's tick
            ]
        );
    }

    struct CountingControl(Arc<AtomicUsize>);

    impl DeviceControl for CountingControl {
        fn reboot(&self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[test]
    fn a_reboot_intent_reaches_the_control_surface_once() {
        let bus = IntentBus::new();
        let mut manager = manager();
        let calls = Arc::new(AtomicUsize::new(0));
        let control: &'static dyn DeviceControl =
            Box::leak(Box::new(CountingControl(Arc::clone(&calls))));
        let mut schedule = Schedule::new();
        schedule.register(SystemSystem::new(Some(control)));

        let _ = bus.try_send(Intent::Business(BusinessIntent::System(
            SystemIntent::Reboot,
        )));
        schedule.process_intents(&bus, &mut manager, &Layout::EMPTY);

        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_reaction_sees_the_state_its_intent_wrote() {
        let bus = IntentBus::new();
        let mut manager = manager();
        let before = manager.state_ref().lights[0];
        let seen = Rc::new(RefCell::new(Vec::new()));
        let mut schedule = Schedule::new();
        schedule.register(LightWatcher {
            seen: Rc::clone(&seen),
        });

        let _ = bus.try_send(Intent::Business(BusinessIntent::Light {
            instance: 0,
            action: LightAction::Cycle,
        }));
        schedule.process_intents(&bus, &mut manager, &Layout::EMPTY);

        let after = manager.state_ref().lights[0];
        assert_ne!(after, before);
        assert_eq!(&*seen.borrow(), &[after]);
    }

    #[derive(Clone)]
    struct LightWatcher {
        seen: Rc<RefCell<Vec<LightState>>>,
    }

    impl System for LightWatcher {
        fn tick(&mut self, _manager: &mut DeviceManager, _now_ms: u32) {}

        fn intent(&mut self, manager: &DeviceManager) {
            self.seen.borrow_mut().push(manager.state_ref().lights[0]);
        }
    }

    #[test]
    fn the_frame_folds_what_the_ring_refused_into_the_snapshot() {
        let bus = IntentBus::new();
        let mut manager = manager();
        let mut schedule = Schedule::new();
        for _ in 0..INTENT_SLOTS {
            assert!(
                bus.try_send(Intent::Business(BusinessIntent::Navigation(
                    NavigationIntent::NextPage
                )))
                .is_ok(),
                "the ring takes a full pass"
            );
        }
        assert!(
            bus.try_send(Intent::Business(BusinessIntent::Navigation(
                NavigationIntent::NextPage
            )))
            .is_err(),
            "the full ring refuses the next one"
        );

        schedule.process_intents(&bus, &mut manager, &Layout::EMPTY);

        assert_eq!(
            manager.state_ref().dropped_intents,
            1,
            "a refusal the panel cannot see is a drop nobody can diagnose"
        );
    }

    #[cfg(feature = "localpage")]
    mod page {
        use super::*;
        use crate::runtime::workers::Network;
        use crate::shared::intent::{LinkIntent, NetworkIntent};
        use crate::state::NetworkCommand;
        use alloc::boxed::Box;
        use iot_core::drivers::network::{LinkPhase, LinkStatus};

        fn scan() -> Intent {
            Intent::Business(BusinessIntent::Network(NetworkIntent::ScanNow))
        }

        fn leave() -> Intent {
            Intent::Business(BusinessIntent::Network(NetworkIntent::Leave))
        }

        #[test]
        fn a_network_command_reaches_the_worker_once_per_intent() {
            let network = Box::leak(Box::new(Network::new()));
            let bus = IntentBus::new();
            let mut manager = manager();
            let mut schedule = Schedule::new();
            schedule.register(NetworkSystem::new(manager.state_ref(), network));

            let _ = bus.try_send(Intent::Business(BusinessIntent::Link(LinkIntent::Status(
                LinkStatus {
                    phase: LinkPhase::Connected,
                    ..LinkStatus::default()
                },
            ))));
            let _ = bus.try_send(leave());
            let _ = bus.try_send(leave());
            schedule.process_intents(&bus, &mut manager, &Layout::EMPTY);

            assert_eq!(network.commands.try_receive(), Some(NetworkCommand::Leave));
            assert_eq!(network.commands.try_receive(), Some(NetworkCommand::Leave));
            assert_eq!(
                network.commands.try_receive(),
                None,
                "two edges in one frame do not collapse into one"
            );
        }

        #[cfg(debug_assertions)]
        #[test]
        #[should_panic(expected = "no system takes")]
        fn a_command_nobody_takes_is_not_dropped_silently() {
            let bus = IntentBus::new();
            let mut manager = manager();
            let mut schedule = Schedule::new();

            let _ = bus.try_send(scan());
            schedule.process_intents(&bus, &mut manager, &Layout::EMPTY);
        }
    }
}
