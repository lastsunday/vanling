//! The systems the coordinator runs once per frame, and the contract they share.

mod capture;
mod demand;
mod governor;
mod http;
mod network;
mod notice;
mod page;
mod playback;

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::vec::Vec;
use core::any::TypeId;

use crate::runtime::feature::input::IntentBus;
use crate::runtime::system::System;
use crate::state::{Command, DeviceManager};

pub(crate) use self::capture::CaptureSystem;
pub(crate) use self::demand::DemandSystem;
pub(crate) use self::governor::GovernorSystem;
pub(crate) use self::http::HttpSystem;
pub(crate) use self::network::NetworkSystem;
pub(crate) use self::notice::NoticeSystem;
pub(crate) use self::page::PageSystem;
pub(crate) use self::playback::PlaybackSystem;

/// One pass takes at most [`crate::runtime::feature::input::INTENT_SLOTS`] intents and each can carry a command,
/// so the network inbox is at least that deep: on the normal path nothing is given up.
const _: () =
    assert!(crate::runtime::workers::COMMAND_SLOTS >= crate::runtime::feature::input::INTENT_SLOTS);

/// The registered systems. Registration order is execution order, so the composition root
/// decides a frame's sequence; a system's worker handle never appears here.
pub(crate) struct Schedule<'a> {
    steps: Vec<Box<dyn System + 'a>>,
    /// Which registered system takes which command type, keyed by the payload its `Command`
    /// variant carries. `register` builds it, so a boundary is still one line at the root.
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

    /// The same, for a system the caller already boxed: the bench entry builds its one extra
    /// system outside the schedule and hands it over.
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

    /// Bus → state. Each intent is applied and its command delivered to the system that
    /// declared its type, and only then is every system asked to react: two edges in one frame
    /// (mute, then unmute) must not collapse into the last one. A leftover command means the
    /// boundary was registered without a system that takes it. The ring's refusal count is
    /// folded first, so the snapshot moves with the frame it belongs to.
    pub(crate) fn process_intents(
        &mut self,
        bus: &IntentBus,
        manager: &mut DeviceManager,
        layout: &iot_core::ui::Layout,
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

    /// A command nobody takes is logged in release too: `debug_assert` alone is compiled out
    /// of the product build.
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

    pub(crate) fn tick(&mut self, manager: &mut DeviceManager, now_ms: u32) {
        for step in &mut self.steps {
            step.tick(manager, now_ms);
        }
    }
}

#[cfg(test)]
mod tests {
    //! The registry's contract: registration order is execution order, each intent reaches
    //! every system once, and a frame ticks each system once.

    use alloc::rc::Rc;
    use core::cell::RefCell;

    use super::*;
    use crate::runtime::feature::input::IntentBus;
    use crate::shared::intent::{BusinessIntent, Intent, LightAction, NavigationIntent};
    use crate::state::{Backed, Boot, DeviceManager, LightState};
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
        schedule.process_intents(&bus, &mut manager, &iot_core::ui::Layout::EMPTY);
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
        schedule.process_intents(&bus, &mut manager, &iot_core::ui::Layout::EMPTY);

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
        for _ in 0..crate::runtime::feature::input::INTENT_SLOTS {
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

        schedule.process_intents(&bus, &mut manager, &iot_core::ui::Layout::EMPTY);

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
            schedule.process_intents(&bus, &mut manager, &iot_core::ui::Layout::EMPTY);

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
            schedule.process_intents(&bus, &mut manager, &iot_core::ui::Layout::EMPTY);
        }
    }
}
