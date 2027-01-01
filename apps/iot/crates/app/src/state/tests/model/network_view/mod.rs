use crate::services::network::shape;
use crate::shared::intent::*;
use crate::shared::intent::{CHARS, Key, Layer, MULTITAP_WINDOW_MS};
use crate::shared::model::LIST_ROWS;
use crate::state::test_support::*;
use crate::state::*;
use crate::state::{Boot, DeviceManager, PageId};
use iot_core::drivers::input::FINGER_LONG_PRESS;
use iot_core::drivers::input::{GestureEvent, InputEvent, SwipeDirection};
use iot_core::drivers::network::{AccessPoint, Ssid};
use iot_core::drivers::network::{
    ApList, Credentials, JoinRequest, LinkPhase, LinkStatus, NetworkError, NetworkMode,
    PASSWORD_BYTES, SetupHost, SetupPass,
};
use iot_core::drivers::playback::Sound;

fn ap_named(ssid: &[u8], rssi: i8, secured: bool) -> AccessPoint {
    let first = ssid.first().copied().unwrap_or(0);
    AccessPoint {
        ssid: Ssid::from_octets(ssid),
        bssid: [first, 2, 3, 4, 5, ssid.len() as u8],
        channel: 6,
        rssi,
        secured,
    }
}

fn ap(ssid: &[u8]) -> AccessPoint {
    ap_named(ssid, -55, true)
}

fn open(ssid: &[u8]) -> AccessPoint {
    ap_named(ssid, -55, false)
}

fn marked(manager: &mut DeviceManager, names: &[&str]) {
    let mut networks = SavedNetworks::empty();
    for name in names {
        let credentials =
            Credentials::from_text(name, "latte").expect("a credential the radio takes");
        networks.remember(&credentials);
    }
    let Some(mut list) = manager.state().network.aps else {
        return;
    };
    list.mark_saved(networks.mask(&list));
    manager.apply_scan(list);
}

fn booted(boot: Boot) -> DeviceManager {
    let mut manager = landed(DeviceManager::boot(boot));
    manager.apply_scan(ApList::from_ranked(&[ap(b"neighbour"), ap(b"cafe")]));
    for _ in 0..PageId::ALL.len() {
        if manager.state().page() == PageId::Network {
            break;
        }
        manager.apply_business(BusinessIntent::Navigation(NavigationIntent::NextPage));
    }
    assert_eq!(manager.state().page(), PageId::Network);
    manager
}

fn on_network_page() -> DeviceManager {
    booted(Boot {
        backed: Backed {
            files: false,
            network: true,
            ..Backed::NONE
        },
        ..Default::default()
    })
}

fn tap_on_at(manager: &mut DeviceManager, x: u16, y: u16, at_ms: u32) -> Option<Command> {
    let operation = op(InputEvent::Gesture(GestureEvent::Tap {
        id: 0,
        x,
        y,
        held_ms: 40,
        at_ms,
    }));
    manager.apply_input(operation);
    let business = manager.translate(&operation);
    business.and_then(|intent| manager.apply_business(intent))
}

fn tap_on(manager: &mut DeviceManager, x: u16, y: u16) -> Option<Command> {
    tap_on_at(manager, x, y, 40)
}

fn tap_band(manager: &mut DeviceManager, band: usize) -> Option<Command> {
    let y = (shape::LIST_TOP + band * shape::LIST_ROW_H + shape::LIST_ROW_H / 2) as u16;
    tap_on(manager, 30, y)
}

fn key_at(manager: &mut DeviceManager, key: Key, at_ms: u32) -> Option<Command> {
    manager.apply_business(BusinessIntent::Network(NetworkIntent::Key { key, at_ms }))
}

fn key(manager: &mut DeviceManager, key: Key) -> Option<Command> {
    key_at(manager, key, 40)
}

fn handed_over(command: Option<Command>) -> Option<Credentials> {
    match command {
        Some(Command::Network(NetworkCommand::Join(JoinRequest::Typed(credentials)))) => {
            Some(credentials)
        }
        Some(Command::Network(NetworkCommand::Join(JoinRequest::Held(_)))) => {
            panic!("the page handed over a name where a passphrase was expected")
        }
        _ => None,
    }
}

fn type_letter(manager: &mut DeviceManager, wanted: u8, at_ms: u32) {
    for digit in 0..CHARS {
        let candidates = Layer::Abc.candidates(digit);
        let Some(taps) = candidates.iter().position(|candidate| *candidate == wanted) else {
            continue;
        };
        let face = Layer::Abc.face(digit);
        for tap in 0..=taps {
            key_at(manager, Key::Char(face), at_ms + 100 * tap as u32);
        }
        return;
    }
    panic!("{wanted:?} is not a key of the phone layer");
}

fn eight_rows() -> DeviceManager {
    let mut manager = landed(DeviceManager::boot(Boot {
        backed: Backed {
            files: false,
            network: true,
            ..Backed::NONE
        },
        ..Default::default()
    }));
    let aps: Vec<AccessPoint> = (0..8).map(|n| ap(&[b'a' + n as u8])).collect();
    manager.apply_scan(ApList::from_ranked(&aps));
    manager.apply_business(BusinessIntent::Navigation(NavigationIntent::NextPage));
    manager
}

fn slide_list(manager: &mut DeviceManager) -> Option<Command> {
    let operation = op(InputEvent::Gesture(GestureEvent::Swipe {
        id: 0,
        direction: SwipeDirection::Up,
        x: 30,
        y: (shape::LIST_TOP + shape::LIST_ROW_H * 2) as u16,
        end_x: 30,
        end_y: shape::LIST_TOP as u16,
        held_ms: 40,
        distance_px: (shape::LIST_ROW_H * 2) as u16,
        at_ms: 0,
    }));
    manager.apply_input(operation);
    let business = manager.translate(&operation);
    business.and_then(|intent| manager.apply_business(intent))
}

fn tap_strip(manager: &mut DeviceManager) -> Option<Command> {
    tap_on(
        manager,
        160,
        (shape::TOOLBAR_TOP + shape::TOOLBAR_H / 2) as u16,
    )
}

fn tap_strip_left(manager: &mut DeviceManager) -> Option<Command> {
    tap_on(
        manager,
        40,
        (shape::TOOLBAR_TOP + shape::TOOLBAR_H / 2) as u16,
    )
}

fn hold_band(manager: &mut DeviceManager, band: usize) -> Option<Command> {
    let y = (shape::LIST_TOP + band * shape::LIST_ROW_H + shape::LIST_ROW_H / 2) as u16;
    let operation = op(InputEvent::Gesture(GestureEvent::LongPress {
        id: 0,
        x: 30,
        y,
        held_ms: u16::from(FINGER_LONG_PRESS) + 20,
    }));
    manager.apply_input(operation);
    let business = manager.translate(&operation);
    business.and_then(|intent| manager.apply_business(intent))
}

fn tap_answer(manager: &mut DeviceManager, choice: shape::DialogChoice) -> Option<Command> {
    let box_ = shape::dialog_answer_box(choice);
    tap_on(
        manager,
        (box_.x + box_.w / 2) as u16,
        (box_.y + box_.h / 2) as u16,
    )
}

fn link_up(manager: &mut DeviceManager, ssid: &[u8]) {
    link_at(manager, LinkPhase::Connected, ssid);
}

fn link_at(manager: &mut DeviceManager, phase: LinkPhase, ssid: &[u8]) {
    manager.apply_business(BusinessIntent::Link(LinkIntent::Status(LinkStatus {
        phase,
        ap: Some(ap(ssid)),
        address: None,
        ..LinkStatus::default()
    })));
}

fn long_press_the_button(manager: &mut DeviceManager) -> Option<Command> {
    let operation = op(InputEvent::Button(ButtonEvent::LongPress));
    manager.apply_input(operation);
    let business = manager.translate(&operation);
    business.and_then(|intent| manager.apply_business(intent))
}

fn setup_mode(manager: &mut DeviceManager, cancellable: bool) {
    manager.apply_business(BusinessIntent::Link(LinkIntent::Status(LinkStatus {
        mode: NetworkMode::Setup {
            host: SetupHost::AccessPoint,
            cancellable,
        },
        setup_password: Some(SetupPass::from_array(*b"k3mq9t7w2x")),
        ..LinkStatus::default()
    })));
}

mod boot;
mod front;
mod join;
mod lifecycle;
mod list;
mod strip;
mod typing;
