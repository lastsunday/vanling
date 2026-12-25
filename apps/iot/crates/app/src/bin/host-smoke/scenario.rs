//! The walk a finger and a radio would take, run against the fake board.

use std::sync::atomic::Ordering;

use embassy_time::{Duration, Timer};
use iot_app::runtime::feature::input::IntentBus;
use iot_app::runtime::workers::Network;
use iot_app::shared::intent::Key;
use iot_app::shared::intent::{
    BusinessIntent, Confirm, Intent, LightingControl, LightingIntent, LinkIntent, NavigationIntent,
    NetworkIntent, PlaybackAction, RecordingIntent,
};
use iot_app::state::{NetworkCommand, PageId};
use iot_core::drivers::audio::dbfs;
use iot_core::drivers::input::LONG_PRESS_MS;
use iot_core::drivers::network::{
    AccessPoint, ApList, Credentials, JoinRequest, LinkPhase, LinkStatus, NetworkError,
    SavedNetworks, Ssid,
};

use super::board::*;

/// A finger's hold, not a threshold probe; the scanner's boundary is unit-tested.
const LONG_HOLD: Duration = Duration::from_millis(LONG_PRESS_MS + 400);

/// One page forward, waiting for the click window to close and the page to move.
async fn click_to(page: PageId) {
    let start = *PAGES
        .lock()
        .unwrap()
        .last()
        .expect("a page was painted before the first click");
    click(0).await;
    for _ in 0..200 {
        let landed = *PAGES
            .lock()
            .unwrap()
            .last()
            .expect("a page was painted before the first click");
        if landed == page {
            return;
        }
        if landed != start {
            panic!("a click landed on {landed:?}, not {page:?}");
        }
        Timer::after(Duration::from_millis(10)).await;
    }
    panic!("a click never left {start:?} for {page:?}");
}

/// Jumps straight to a page the menu cannot reach.
async fn go_to(bus: &'static IntentBus, page: PageId) {
    send(
        bus,
        BusinessIntent::Navigation(NavigationIntent::Go(page.code())),
    )
    .await;
    for _ in 0..200 {
        let landed = *PAGES
            .lock()
            .unwrap()
            .last()
            .expect("a page was painted before the first jump");
        if landed == page {
            return;
        }
        Timer::after(Duration::from_millis(10)).await;
    }
    panic!("never reached {page:?}");
}

/// Camera pages paint live frames straight to the surface, not through a page repaint.
async fn go_to_camera(bus: &'static IntentBus) {
    send(
        bus,
        BusinessIntent::Navigation(NavigationIntent::Go(PageId::Camera.code())),
    )
    .await;
    for _ in 0..200 {
        if CAMERA_PAINTED.load(Ordering::SeqCst) > 0 {
            return;
        }
        Timer::after(Duration::from_millis(10)).await;
    }
    panic!("never reached {:?}", PageId::Camera);
}

/// Takes everything the coordinator handed the network worker. Nothing consumes these
/// commands on the host, so this is where a command is read rather than acted on.
fn take_commands(network: &Network) -> Vec<NetworkCommand> {
    let mut taken = Vec::new();
    while let Some(command) = network.commands.try_receive() {
        taken.push(command);
    }
    taken
}

/// Waits for room in the ring: the scenario is the finger, and a dropped keystroke would fail
/// the assertion anyway.
async fn send(bus: &'static IntentBus, intent: BusinessIntent) {
    bus.send(Intent::Business(intent)).await;
}

pub(super) async fn scenario(bus: &'static IntentBus, network: &'static Network) {
    Timer::after(Duration::from_millis(200)).await;
    assert!(
        !PAINTED.lock().unwrap().is_empty(),
        "boot breath did not paint any frame"
    );

    Timer::after(Duration::from_millis(3_200)).await;

    // The Lighting page owns the lamp's scope; a breath scoped to every page reaches the glass.
    go_to(bus, PageId::Lighting).await;
    send(
        bus,
        BusinessIntent::Lighting(LightingIntent::Tap {
            control: LightingControl::All,
            pct: 0,
        }),
    )
    .await;

    let mut attempts = 0;
    while !GLOW_ALL.load(Ordering::SeqCst) && attempts < 200 {
        Timer::after(Duration::from_millis(10)).await;
        attempts += 1;
    }
    assert!(
        GLOW_ALL.load(Ordering::SeqCst),
        "the Lighting page's scope never reached the frame"
    );

    go_to(bus, PageId::Input).await;
    // Forget Input's own frame: the assertion is about the next page the walk lands on.
    GLASS_ELSEWHERE.store(false, Ordering::SeqCst);
    click_to(PageId::Attitude).await;
    attempts = 0;
    while !GLASS_ELSEWHERE.load(Ordering::SeqCst) && attempts < 200 {
        Timer::after(Duration::from_millis(10)).await;
        attempts += 1;
    }
    assert!(
        GLASS_ELSEWHERE.load(Ordering::SeqCst),
        "a breath scoped to every page never reached another page"
    );

    click_to(PageId::Audio).await;
    // The Audio page's record control sits in the title row; the page alone never starts capture.
    tap_at(280, 30);
    // The page can be on screen before the worker's first poll reaches the driver.
    attempts = 0;
    while AUDIO_POLLS.load(Ordering::SeqCst) == 0 && attempts < 100 {
        Timer::after(Duration::from_millis(10)).await;
        attempts += 1;
    }
    assert!(
        AUDIO_POLLS.load(Ordering::SeqCst) > 0,
        "the capture source was never polled"
    );
    // The page can be on screen before the state layer commits a column: poll and commit are
    // separate passes, so wait for the column this assertion is about.
    attempts = 0;
    while AUDIO_COLUMNS.load(Ordering::SeqCst) == 0 && attempts < 100 {
        Timer::after(Duration::from_millis(10)).await;
        attempts += 1;
    }
    assert!(
        AUDIO_COLUMNS.load(Ordering::SeqCst) > 0,
        "no capture poll ever reached the state layer"
    );
    assert_eq!(
        AUDIO_RESTARTS.load(Ordering::SeqCst),
        usize::from(HOST_RESTARTS),
        "the capture's repair count did not reach the panel snapshot"
    );
    assert_eq!(
        AUDIO_PEAK_DB.load(Ordering::SeqCst),
        isize::from(dbfs(HOST_LOUD.unsigned_abs())),
        "the capture's level did not reach the panel as a decibel reading"
    );
    assert!(
        AUDIO_DBA_LSB.load(Ordering::SeqCst) > 0,
        "the capture's A-weighted level did not reach the panel snapshot"
    );

    send(bus, BusinessIntent::Recording(RecordingIntent::Stop)).await;

    go_to(bus, PageId::Speaker).await;

    // The first tone chip on the Speaker page; the page no longer plays from a tap anywhere.
    tap_at(59, 157);

    attempts = 0;
    while !phase_playing() && attempts < 100 {
        Timer::after(Duration::from_millis(10)).await;
        attempts += 1;
    }
    assert!(
        phase_playing(),
        "a tap on the speaker page never started a sound"
    );
    attempts = 0;
    while PLAYED.lock().unwrap().is_empty() && attempts < 100 {
        Timer::after(Duration::from_millis(10)).await;
        attempts += 1;
    }
    let played = PLAYED.lock().unwrap().clone();
    assert_eq!(
        played.len(),
        1,
        "a tap did not reach the driver exactly once"
    );
    assert!(
        played[0] > 0,
        "the driver was handed a source with no sound in it"
    );
    attempts = 0;
    while PLAYBACK_PLAYS.load(Ordering::SeqCst) == 0 && attempts < 100 {
        Timer::after(Duration::from_millis(10)).await;
        attempts += 1;
    }
    assert_eq!(
        PLAYBACK_PLAYS.load(Ordering::SeqCst),
        1,
        "the panel's play count did not follow the worker's confirmation"
    );

    tap_at(59, 157);

    attempts = 0;
    while PLAYBACK_DROPPED.load(Ordering::SeqCst) == 0 && attempts < 100 {
        Timer::after(Duration::from_millis(10)).await;
        attempts += 1;
    }
    assert!(
        PLAYBACK_DROPPED.load(Ordering::SeqCst) > 0,
        "a tap over a sounding one was neither dropped nor played"
    );
    assert_eq!(
        PLAYED.lock().unwrap().len(),
        1,
        "a dropped tap still reached the driver"
    );

    attempts = 0;
    while !phase_idle_after_playing() && attempts < 500 {
        Timer::after(Duration::from_millis(10)).await;
        attempts += 1;
    }
    assert!(
        phase_idle_after_playing(),
        "the page never left Playing after the driver reported the sound done"
    );

    // The touch latch is the page's own; the hardware hold belongs to navigation.
    send(
        bus,
        BusinessIntent::Playback(PlaybackAction::SetMuted(true)),
    )
    .await;

    attempts = 0;
    while !PLAYBACK_EVER_MUTED.load(Ordering::SeqCst) && attempts < 100 {
        Timer::after(Duration::from_millis(10)).await;
        attempts += 1;
    }
    assert!(
        PLAYBACK_EVER_MUTED.load(Ordering::SeqCst),
        "a mute never reached the output"
    );
    attempts = 0;
    while MUTED.lock().unwrap().is_empty() && attempts < 100 {
        Timer::after(Duration::from_millis(10)).await;
        attempts += 1;
    }
    assert_eq!(
        MUTED.lock().unwrap().as_slice(),
        &[true],
        "the mute did not reach the driver as a single latch"
    );

    PRESSED[0].store(true, Ordering::SeqCst);
    Timer::after(LONG_HOLD).await;
    PRESSED[0].store(false, Ordering::SeqCst);
    attempts = 0;
    while *PAGES.lock().unwrap().last().expect("a page is painted") != PageId::Menu
        && attempts < 200
    {
        Timer::after(Duration::from_millis(10)).await;
        attempts += 1;
    }
    assert_eq!(
        *PAGES.lock().unwrap().last().expect("a page is painted"),
        PageId::Menu,
        "a hold on the Speaker page did not go home"
    );

    go_to_camera(bus).await;

    attempts = 0;
    while CAMERA_PAINTED.load(Ordering::SeqCst) == 0 && attempts < 100 {
        Timer::after(Duration::from_millis(10)).await;
        attempts += 1;
    }
    assert!(
        CAMERA_PAINTED.load(Ordering::SeqCst) > 0,
        "the camera page was reached but no frame ever reached the surface"
    );

    let painted_before = PAINTED.lock().unwrap().len();
    let released_before = RELEASED.load(Ordering::SeqCst);
    go_to(bus, PageId::Network).await;

    assert!(
        RELEASED.load(Ordering::SeqCst) > released_before,
        "the camera page was left without the buffer being handed back"
    );

    // Both halves of the deadlock: the release above makes a fill reachable again, and a refused
    // fill here is what the panel showed — the last camera frame left on screen for good.
    attempts = 0;
    while PAINTED.lock().unwrap().len() == painted_before && attempts < 100 {
        Timer::after(Duration::from_millis(10)).await;
        attempts += 1;
    }
    assert!(
        PAINTED.lock().unwrap().len() > painted_before,
        "no fill reached the surface after leaving the camera page"
    );

    assert!(
        page_seen(PageId::Network),
        "the link's page was never reached by the cycle"
    );

    let list = ApList::from_ranked(&[AccessPoint {
        ssid: Ssid::from_octets(b"neighbour"),
        bssid: [0x02, 0x00, 0x00, 0x00, 0x00, 0x01],
        channel: 11,
        rssi: -55,
        secured: true,
    }]);
    network.scan.publish(&list);

    attempts = 0;
    while NETWORK_APS.load(Ordering::SeqCst) == 0 && attempts < 100 {
        Timer::after(Duration::from_millis(10)).await;
        attempts += 1;
    }
    assert_eq!(
        NETWORK_APS.load(Ordering::SeqCst),
        1,
        "a scan published through the link never reached the panel's snapshot"
    );

    send(
        bus,
        BusinessIntent::Network(NetworkIntent::Choose(list.get(0).expect("a row to pick"))),
    )
    .await;
    Timer::after(Duration::from_millis(100)).await;

    let mut at_ms = 100;
    for key in [
        Key::Char(b'4'),
        Key::Char(b'4'),
        Key::Char(b'2'),
        Key::Shift,
        Key::Char(b'8'),
    ] {
        send(
            bus,
            BusinessIntent::Network(NetworkIntent::Key { key, at_ms }),
        )
        .await;
        at_ms += 100;
    }
    attempts = 0;
    while NETWORK_TYPED.load(Ordering::SeqCst) < 3 && attempts < 100 {
        Timer::after(Duration::from_millis(10)).await;
        attempts += 1;
    }
    assert_eq!(
        NETWORK_TYPED.load(Ordering::SeqCst),
        3,
        "the keyboard's draft never reached the panel's snapshot"
    );

    send(
        bus,
        BusinessIntent::Network(NetworkIntent::Key {
            key: Key::Connect,
            at_ms,
        }),
    )
    .await;
    attempts = 0;
    let mut handed = None;
    while handed.is_none() && attempts < 100 {
        Timer::after(Duration::from_millis(10)).await;
        for command in take_commands(network) {
            if let NetworkCommand::Join(asked) = command {
                handed = Some(asked);
            }
        }
        attempts += 1;
    }
    let handed = handed.expect("connect never reached the network worker");
    let JoinRequest::Typed(handed) = handed else {
        panic!("connect handed over a row's name rather than the passphrase it was given");
    };
    assert_eq!(
        handed.ssid.as_bytes(),
        b"neighbour",
        "the credential did not carry the row that was picked"
    );
    assert_eq!(
        handed.password.as_bytes(),
        b"haT",
        "the credential did not carry what was typed"
    );

    // The radio's report on the attempt; without it the page stays busy and refuses the scan.
    send(
        bus,
        BusinessIntent::Link(LinkIntent::Status(LinkStatus {
            phase: LinkPhase::Failed(NetworkError::Credentials),
            ..LinkStatus::default()
        })),
    )
    .await;
    Timer::after(Duration::from_millis(100)).await;

    let mut store = SavedNetworks::empty();
    store.remember(
        &Credentials::from_text("neighbour", "haT").expect("a credential the radio takes"),
    );
    let mut marked = list;
    let marks = store.mask(&marked);
    marked.mark_saved(marks);
    network.scan.publish(&marked);
    attempts = 0;
    while NETWORK_SAVED.load(Ordering::SeqCst) == 0 && attempts < 100 {
        Timer::after(Duration::from_millis(10)).await;
        attempts += 1;
    }
    assert_eq!(
        NETWORK_SAVED.load(Ordering::SeqCst),
        1,
        "a marked list published through the link never reached the panel's snapshot"
    );

    send(bus, BusinessIntent::Network(NetworkIntent::ScanNow)).await;
    attempts = 0;
    let mut scanned = false;
    while !scanned && attempts < 100 {
        Timer::after(Duration::from_millis(10)).await;
        for command in take_commands(network) {
            if matches!(command, NetworkCommand::ScanNow) {
                scanned = true;
            }
        }
        attempts += 1;
    }
    assert!(
        scanned,
        "the strip's request to look around never reached the network worker"
    );

    send(
        bus,
        BusinessIntent::Network(NetworkIntent::AskForget(
            list.get(0).expect("a row to ask about"),
        )),
    )
    .await;
    Timer::after(Duration::from_millis(100)).await;
    send(
        bus,
        BusinessIntent::Network(NetworkIntent::Answer(Confirm::Forget(
            list.get(0).expect("the row the question named"),
        ))),
    )
    .await;
    attempts = 0;
    let mut forgotten = None;
    while forgotten.is_none() && attempts < 100 {
        Timer::after(Duration::from_millis(10)).await;
        for command in take_commands(network) {
            if let NetworkCommand::Forget(ssid) = command {
                forgotten = Some(ssid);
            }
        }
        attempts += 1;
    }
    match forgotten {
        Some(ssid) => assert_eq!(
            ssid.as_bytes(),
            b"neighbour",
            "the forget named a network other than the row that was held"
        ),
        None => panic!("the hold's answer never reached the network worker"),
    }

    assert_eq!(
        bus.dropped_count(),
        0,
        "the input ring dropped an intent rather than the gesture being slow"
    );

    std::process::exit(0);
}
