use super::*;
use alloc::vec;

fn ap(ssid: &str, bssid: [u8; 6], rssi: i8) -> AccessPoint {
    AccessPoint {
        ssid: Ssid::from_octets(ssid.as_bytes()),
        bssid,
        channel: 6,
        rssi,
        secured: true,
    }
}

#[test]
fn ranking_keeps_one_row_per_access_point_strongest_first() {
    let raw = vec![
        ap("living", [0xaa; 6], -70),
        ap("living", [0xaa; 6], -55),
        ap("kitchen", [0xbb; 6], -60),
        ap("attic", [0xcc; 6], -80),
    ];
    let ranked = rank_aps(&raw, MAX_LISTED_APS);
    assert_eq!(ranked.len(), 3, "one row per BSSID");
    assert_eq!(ranked[0].bssid, [0xaa; 6]);
    assert_eq!(ranked[0].rssi, -55, "the stronger report wins");
    assert_eq!(ranked[1].bssid, [0xbb; 6]);
    assert_eq!(ranked[2].bssid, [0xcc; 6]);
}

#[test]
fn ranking_drops_the_weakest_when_the_list_is_full() {
    let raw = (0..12u8)
        .map(|index| ap(&format!("net{index}"), [index; 6], -40 - index as i8))
        .collect::<Vec<_>>();
    let ranked = rank_aps(&raw, MAX_LISTED_APS);
    assert_eq!(ranked.len(), MAX_LISTED_APS);
    assert_eq!(ranked[0].rssi, -40, "strongest kept");
    assert_eq!(
        ranked[MAX_LISTED_APS - 1].rssi,
        -47,
        "and the cut is at the far end of the order, not in the middle"
    );
}

#[test]
fn a_utf8_name_is_display_text_and_the_bytes_stay_whole() {
    let ascii = ap("TP-LINK", [1; 6], -50);
    assert_eq!(ascii.ssid.as_display_text(), Some("TP-LINK"));

    let chinese = AccessPoint {
        ssid: Ssid::from_octets("网络".as_bytes()),
        ..ap("", [2; 6], -50)
    };
    assert_eq!(chinese.ssid.as_display_text(), Some("网络"));
    assert_eq!(
        chinese.ssid.as_bytes(),
        "网络".as_bytes(),
        "the name is still carried byte for byte, because connecting needs it"
    );
}

#[test]
fn a_name_with_a_control_character_is_not_display_text() {
    assert_eq!(Ssid::from_octets(b"cafe\x07").as_display_text(), None);
}

#[test]
fn a_name_that_is_not_text_is_kept_as_bytes() {
    let latin1 = Ssid::from_octets(b"Caf\xe9");
    assert_eq!(latin1.as_bytes(), b"Caf\xe9");
    assert_eq!(latin1.as_display_text(), None);
}

#[test]
fn signal_buckets_have_the_four_tiers_the_list_draws() {
    assert_eq!(bars_for(-45), 4);
    assert_eq!(bars_for(-55), 3);
    assert_eq!(bars_for(-65), 2);
    assert_eq!(bars_for(-75), 1);
    assert_eq!(bars_for(-85), 0);
    assert_eq!(bars_for(i8::MIN), 0);
}

#[test]
fn the_list_the_state_holds_keeps_the_ranking_and_the_cap() {
    let raw = (0..MAX_LISTED_APS + 4)
        .map(|index| ap(&format!("net{index}"), [index as u8; 6], -40 - index as i8))
        .collect::<Vec<_>>();
    let ranked = rank_aps(&raw, MAX_LISTED_APS);
    let list = ApList::from_ranked(&ranked);

    assert_eq!(list.len(), MAX_LISTED_APS);
    assert_eq!(
        list.get(0).expect("strongest").rssi,
        -40,
        "the stored list is the ranked one, not the raw scan"
    );
    assert_eq!(
        list.get(MAX_LISTED_APS - 1).expect("weakest kept").rssi,
        -47
    );
    assert_eq!(list.get(MAX_LISTED_APS), None, "and it is bounded");
    assert_eq!(list.iter().count(), MAX_LISTED_APS);
}

#[test]
fn an_empty_list_is_a_list() {
    let list = ApList::empty();
    assert!(list.is_empty());
    assert_eq!(list.len(), 0);
    assert_eq!(list.get(0), None);
    assert_eq!(ApList::from_ranked(&[]), list);
    assert_eq!(ApList::default(), list);
}

#[test]
fn storing_a_shorter_list_drops_the_tail() {
    let ranked = vec![ap("near", [1; 6], -40), ap("far", [2; 6], -70)];
    let full = ApList::from_ranked(&ranked);
    assert_eq!(full.len(), 2);

    let again = ApList::from_ranked(&ranked[..1]);
    assert_eq!(again.len(), 1);
    assert_eq!(again.get(1), None);
    assert_ne!(again, full);
}

#[test]
fn credentials_refuse_what_the_radio_would_refuse() {
    assert!(Credentials::from_text("net", "hunter2").is_ok());
    assert_eq!(
        Credentials::from_text("", "hunter2"),
        Err(NetworkError::InvalidArguments),
        "an empty name is not a network"
    );
    assert_eq!(
        Credentials::from_text("net", &"x".repeat(PASSWORD_BYTES)),
        Err(NetworkError::InvalidArguments),
        "63 characters is the longest passphrase; 64 is rejected, not truncated"
    );
}

#[test]
fn a_join_for_the_network_already_held_is_not_a_new_association() {
    let held = Credentials::from_text("home", "secret").expect("valid");
    let retried = Credentials::from_text("home", "secret").expect("valid");
    let other_key = Credentials::from_text("home", "changed").expect("valid");
    let other_name = Credentials::from_text("away", "secret").expect("valid");

    assert!(
        same_network(&retried, &held),
        "a retried form names the association already held"
    );
    assert!(
        !same_network(&other_key, &held),
        "a different passphrase is a different association"
    );
    assert!(
        !same_network(&other_name, &held),
        "a different name is a different association"
    );
}

#[test]
fn remembering_puts_the_newest_first_and_replaces_a_repeat() {
    let mut saved = SavedNetworks::empty();
    let home = Credentials::from_text("home", "one").expect("valid");
    let away = Credentials::from_text("away", "two").expect("valid");
    assert!(!saved.remember(&home), "nothing to replace yet");
    assert!(!saved.remember(&away));
    assert_eq!(saved.get(0).expect("newest").ssid, away.ssid);

    let home_again = Credentials::from_text("home", "changed").expect("valid");
    assert!(
        saved.remember(&home_again),
        "the same name was already saved"
    );
    assert_eq!(saved.len(), 2, "a repeat replaces rather than appends");
    assert_eq!(saved.get(0).expect("newest").ssid, home_again.ssid);
    assert_eq!(
        saved.get(0).expect("newest").password.as_bytes(),
        b"changed",
        "and it replaced the passphrase, not the row"
    );
    assert_eq!(saved.get(1).expect("older").ssid, away.ssid);
}

#[test]
fn the_list_is_bounded_and_drops_the_oldest() {
    let mut saved = SavedNetworks::empty();
    for index in 0..MAX_SAVED_NETWORKS + 3 {
        saved.remember(&Credentials::from_text(&format!("net{index}"), "p").expect("valid"));
    }
    assert_eq!(saved.len(), MAX_SAVED_NETWORKS);
    assert_eq!(saved.get(0).expect("newest").ssid.as_bytes(), b"net12");
    assert_eq!(
        saved
            .get(MAX_SAVED_NETWORKS - 1)
            .expect("oldest kept")
            .ssid
            .as_bytes(),
        b"net3"
    );
    assert_eq!(saved.get(MAX_SAVED_NETWORKS), None);
}

#[test]
fn a_link_that_never_gets_an_address_is_given_up_after_its_windows() {
    let mut watch = AddressWatch::new(ADDRESS_LOST_WINDOWS);
    let address = Ipv4::from_octets([192, 168, 1, 136]);

    assert!(!watch.observe(None), "one window is a hiccup");
    assert!(!watch.observe(Some(address)), "an address ends the run");
    assert_eq!(watch.missing(), 0);
    assert!(!watch.observe(None));
    assert!(!watch.observe(None));
    assert!(
        watch.observe(None),
        "the run reached the limit and the link has to be joined again"
    );
    assert!(
        !watch.observe(Some(address)),
        "a link that gets its address back is not given up"
    );
    assert_eq!(watch.missing(), 0);
}

#[test]
fn an_address_is_what_makes_the_link_connected() {
    let address = Ipv4::from_octets([192, 168, 1, 136]);
    let connecting = LinkStatus {
        phase: LinkPhase::Connecting,
        ap: None,
        address: None,
        ..LinkStatus::default()
    };

    let connected = connecting.with_address(Some(address));
    assert_eq!(connected.phase, LinkPhase::Connected);
    assert_eq!(connected.address, Some(address));

    let lost = connected.with_address(None);
    assert_eq!(
        lost.phase,
        LinkPhase::Connecting,
        "losing the address is back to associated-and-waiting, not off"
    );
    assert_eq!(lost.address, None);
}

#[test]
fn a_failure_is_not_resurrected_by_an_address() {
    let failed = LinkStatus {
        phase: LinkPhase::Failed(NetworkError::InvalidArguments),
        ap: None,
        address: None,
        ..LinkStatus::default()
    }
    .with_address(Some(Ipv4::from_octets([10, 0, 0, 2])));

    assert_eq!(
        failed.phase,
        LinkPhase::Failed(NetworkError::InvalidArguments)
    );
}

#[test]
fn an_address_report_leaves_the_other_phases_alone() {
    for phase in [LinkPhase::Off, LinkPhase::Scanning, LinkPhase::Connecting] {
        let status = LinkStatus {
            phase,
            ..LinkStatus::default()
        };
        assert_eq!(
            status.with_address(None).phase,
            phase,
            "{phase:?} is not about the address, so losing it changes nothing"
        );
    }
}

#[test]
fn a_display_makes_the_access_point_secured_on_every_entry() {
    for (has_pages, secured) in [(true, true), (false, false)] {
        assert_eq!(
            setup_ap_starts_secured(has_pages),
            secured,
            "display {has_pages}"
        );
    }
}

#[test]
fn a_scan_that_found_something_rests_the_whole_pause() {
    for mode in [
        NetworkMode::Setup {
            host: SetupHost::Panel,
            cancellable: false,
        },
        NetworkMode::Browsing,
    ] {
        assert_eq!(scan_pause_after(mode, 0, 0), Some(SCAN_PAUSE_MS));
    }
}

#[test]
fn the_access_points_front_never_rests_into_another_round() {
    let mode = NetworkMode::Setup {
        host: SetupHost::AccessPoint,
        cancellable: false,
    };
    for (empty, idle) in [(0, 0), (1, 0), (u8::MAX, 0), (0, u8::MAX)] {
        assert_eq!(
            scan_pause_after(mode, empty, idle),
            None,
            "{empty} empty, {idle} idle rounds"
        );
    }
}

#[test]
fn the_access_point_waits_for_the_page_before_its_first_scan() {
    assert!(!scans_on_entry(NetworkMode::Setup {
        host: SetupHost::AccessPoint,
        cancellable: false,
    }));
}

#[test]
fn every_other_face_scans_on_entry() {
    for mode in [
        NetworkMode::Link,
        NetworkMode::Browsing,
        NetworkMode::Setup {
            host: SetupHost::Panel,
            cancellable: true,
        },
    ] {
        assert!(scans_on_entry(mode));
    }
}

#[test]
fn a_publish_from_setup_reports_its_own_face_not_the_stations_default() {
    let station = LinkStatus {
        phase: LinkPhase::Connected,
        ap: Some(ap("neighbour", [1, 2, 3, 4, 5, 6], -50)),
        address: Some(Ipv4::from_octets([192, 168, 4, 2])),
        setup_password: Some(SetupPass::from_array(*b"k3mq9t7w2x")),
        ..LinkStatus::default()
    };
    for (host, cancellable) in [
        (SetupHost::Panel, true),
        (SetupHost::Panel, false),
        (SetupHost::AccessPoint, true),
        (SetupHost::AccessPoint, false),
    ] {
        let published = station.with_mode(NetworkMode::Setup { host, cancellable });

        assert_eq!(published.mode.host(), Some(host));
        assert_eq!(published.mode.is_cancellable(), cancellable);
        assert!(
            published.mode.is_setup(),
            "a publish from setup mode says so"
        );
        assert_eq!(published.phase, station.phase);
        assert_eq!(published.ap, station.ap);
        assert_eq!(published.address, station.address);
        assert_eq!(published.setup_password, station.setup_password);
    }
}

#[test]
fn an_empty_place_stops_being_retried_every_second() {
    for rounds in 1..=SCAN_EMPTY_RETRIES {
        assert_eq!(
            scan_pause_after(setup(SetupHost::Panel), rounds, 0),
            Some(SCAN_EMPTY_PAUSE_MS),
            "{rounds} empty rounds"
        );
    }
    assert_eq!(
        scan_pause_after(setup(SetupHost::Panel), SCAN_EMPTY_RETRIES + 1, 0),
        Some(SCAN_PAUSE_MS)
    );
    assert_eq!(
        scan_pause_after(setup(SetupHost::Panel), u8::MAX, 0),
        Some(SCAN_PAUSE_MS),
        "a count that long is still an empty place"
    );
}

#[test]
fn a_room_nobody_acts_on_is_read_less_and_less_often() {
    let steps = [
        (0, SCAN_PAUSE_MS),
        (SCAN_IDLE_ROUNDS - 1, SCAN_PAUSE_MS),
        (SCAN_IDLE_ROUNDS, SCAN_IDLE_PAUSE_MS),
        (2 * SCAN_IDLE_ROUNDS - 1, SCAN_IDLE_PAUSE_MS),
        (2 * SCAN_IDLE_ROUNDS, SCAN_IDLE_MAX_PAUSE_MS),
        (u8::MAX, SCAN_IDLE_MAX_PAUSE_MS),
    ];
    for (idle, pause) in steps {
        assert_eq!(
            scan_pause_after(setup(SetupHost::Panel), 0, idle),
            Some(pause),
            "{idle} idle rounds"
        );
    }
    assert_eq!(
        scan_pause_after(
            setup(SetupHost::Panel),
            SCAN_EMPTY_RETRIES + 1,
            2 * SCAN_IDLE_ROUNDS
        ),
        Some(SCAN_IDLE_MAX_PAUSE_MS)
    );
}

fn setup(host: SetupHost) -> NetworkMode {
    NetworkMode::Setup {
        host,
        cancellable: false,
    }
}

fn reading(bssid: u8, rssi: i8) -> AccessPoint {
    ap("net", [bssid; 6], rssi)
}

#[test]
fn a_reading_within_the_band_does_not_move_a_row() {
    let mut history = ScanHistory::new();
    assert!(
        history
            .observe(&[reading(1, -60), reading(2, -70)], None)
            .is_some()
    );

    let list = history
        .observe(&[reading(1, -60), reading(2, -58)], None)
        .expect("the bars moved even though the order did not");
    assert_eq!(
        list.get(0).expect("first").bssid,
        [1; 6],
        "the row keeps its place"
    );
    assert_eq!(
        list.get(1).expect("second").rssi,
        -58,
        "and its reading is the round's, not the one it held"
    );

    let list = history
        .observe(&[reading(1, -60), reading(2, -50)], None)
        .expect("the order moved");
    assert_eq!(list.get(0).expect("first").bssid, [2; 6]);
    assert_eq!(list.get(1).expect("second").bssid, [1; 6]);
}

#[test]
fn a_row_survives_the_rounds_that_missed_it() {
    let mut history = ScanHistory::new();
    let mut shown = history
        .observe(&[reading(1, -50), reading(2, -60), reading(3, -70)], None)
        .expect("the first round is always a change");
    for round in 1..=LIST_MISSED_ROUNDS {
        if let Some(list) = history.observe(&[reading(1, -50), reading(3, -70)], None) {
            shown = list;
        }
        assert_eq!(
            shown.len(),
            3,
            "the row is still listed after {round} missed rounds"
        );
        assert!(
            shown.iter().any(|row| row.bssid == [2; 6]),
            "and it is that row"
        );
    }

    let list = history
        .observe(&[reading(1, -50), reading(3, -70)], None)
        .expect("the row leaving the page is a change");
    assert_eq!(list.len(), 2);
    assert!(!list.iter().any(|row| row.bssid == [2; 6]));
}

#[test]
fn a_round_that_draws_the_same_rows_is_not_a_change() {
    let mut history = ScanHistory::new();
    assert!(
        history
            .observe(&[reading(1, -60), reading(2, -70)], None)
            .is_some()
    );
    assert_eq!(
        history.observe(&[reading(1, -60), reading(2, -70)], None),
        None,
        "the same room twice is one redraw"
    );
    assert_eq!(
        history.observe(&[reading(1, -56), reading(2, -70)], None),
        None,
        "and four decibels inside the same bar bucket is still the same page"
    );
    assert!(
        history
            .observe(&[reading(1, -65), reading(2, -70)], None)
            .is_some(),
        "but a bar that changed is a page that changed"
    );
}

#[test]
fn a_newcomer_takes_the_weakest_rows_place_when_the_list_is_full() {
    let mut history = ScanHistory::new();
    let full: Vec<AccessPoint> = (0..MAX_LISTED_APS)
        .map(|index| reading(index as u8 + 1, -50 - index as i8))
        .collect();
    assert!(history.observe(&full, None).is_some());

    let mut round = full[..MAX_LISTED_APS - 1].to_vec();
    round.push(reading(0xee, -30));
    let list = history
        .observe(&round, None)
        .expect("the row that left the page is a change");
    assert_eq!(list.len(), MAX_LISTED_APS, "the list is still full");
    assert_eq!(
        list.get(0).expect("first").bssid,
        [0xee; 6],
        "the newcomer is the strongest row there is"
    );
    assert!(
        !list
            .iter()
            .any(|row| row.bssid == [MAX_LISTED_APS as u8; 6]),
        "and the row it displaced is gone"
    );
}

#[test]
fn entering_the_page_reads_the_room_again() {
    let mut history = ScanHistory::new();
    let round = [reading(1, -60)];
    assert!(history.observe(&round, None).is_some());
    assert_eq!(history.observe(&round, None), None);
    history.clear();
    assert!(
        history.observe(&round, None).is_some(),
        "a list nobody has been shown yet is a change"
    );
}

fn store(names: &[&str]) -> SavedNetworks {
    let mut store = SavedNetworks::empty();
    for name in names {
        let credentials =
            Credentials::from_text(name, "latte").expect("a credential the radio takes");
        store.remember(&credentials);
    }
    store
}

#[test]
fn a_list_is_marked_with_the_rows_this_device_holds() {
    let list = ApList::from_ranked(&[
        ap("one", [1; 6], -50),
        ap("two", [2; 6], -55),
        ap("three", [3; 6], -60),
        ap("four", [4; 6], -65),
    ]);
    let mut marked = list;
    marked.mark_saved(store(&["two", "four"]).mask(&list));
    assert!(!marked.is_saved(0));
    assert!(marked.is_saved(1));
    assert!(!marked.is_saved(2));
    assert!(marked.is_saved(3));
    assert!(!marked.is_saved(4), "a row that is not there is not marked");
    assert_eq!(
        store(&["two", "four"]).mask(&ApList::empty()),
        0,
        "a list with no rows has no marks"
    );
    assert_eq!(
        SavedNetworks::empty().mask(&list),
        0,
        "and a store with nothing in it marks nothing"
    );
}

#[test]
fn the_copy_of_a_name_is_the_passphrase_it_was_saved_with() {
    let mut saved = SavedNetworks::empty();
    let first = Credentials::from_text("one", "latte").expect("a credential the radio takes");
    let second = Credentials::from_text("two", "mocha").expect("a credential the radio takes");
    saved.remember(&first);
    saved.remember(&second);

    assert_eq!(saved.copy_of(&second.ssid), Some(second));
    assert_eq!(saved.copy_of(&first.ssid), Some(first));
    assert_eq!(
        saved.copy_of(&Ssid::from_octets(b"neighbour")),
        None,
        "a name the store has never seen has no copy"
    );
    assert_eq!(
        SavedNetworks::empty().copy_of(&first.ssid),
        None,
        "and neither has one on a board that saved nothing"
    );
}

#[test]
fn a_round_that_only_moved_the_marks_is_a_round_the_page_hears_about() {
    let round = [reading(1, -60), reading(2, -70)];
    let mut history = ScanHistory::new();
    assert!(history.observe(&round, None).is_some());
    assert_eq!(
        history.observe(&round, Some(&store(&["net"]))),
        Some({
            let mut list = ApList::from_ranked(&round);
            list.mark_saved(0b11);
            list
        }),
        "the same rows with a new mark are a list the page draws differently"
    );
    assert_eq!(
        history.observe(&round, Some(&store(&["net"]))),
        None,
        "and the same rows with the same marks are not"
    );
}

#[test]
fn a_forget_is_the_same_list_with_the_mark_taken_off() {
    let round = [reading(1, -60), reading(2, -70)];
    let mut history = ScanHistory::new();
    assert!(history.observe(&round, Some(&store(&["net"]))).is_some());

    let list = history.marked(None).expect("the marks moved");
    assert!(!list.is_saved(0) && !list.is_saved(1), "both rows lost it");
    assert_eq!(list.len(), 2, "and the rows themselves are the ones it had");
    assert_eq!(
        history.marked(None),
        None,
        "a list whose marks are already the store's is not republished"
    );
    let list = history
        .marked(Some(&store(&["net"])))
        .expect("a save is the same answer the other way round");
    assert!(
        list.is_saved(0) && list.is_saved(1),
        "both rows carry it again"
    );
}
