use super::*;

const KINDS: [ControlKind; 10] = [
    ControlKind::Cancel,
    ControlKind::Scan,
    ControlKind::Wait,
    ControlKind::Leave,
    ControlKind::Forget,
    ControlKind::Keep,
    ControlKind::AccessPoint,
    ControlKind::Panel,
    ControlKind::Pass,
    ControlKind::NoPass,
];

#[test]
fn every_control_kind_has_a_word_and_no_two_share_one() {
    let mut words = Vec::new();
    for kind in KINDS {
        let word = control_label(kind);
        assert!(!word.is_empty(), "{kind:?} has nothing to put on its box");
        assert!(
            !words.contains(&word),
            "{kind:?} repeats another box's word"
        );
        words.push(word);
    }
}

#[test]
fn a_controls_word_names_what_it_does() {
    assert_eq!(control_label(ControlKind::Cancel), b"CANCEL");
    assert_eq!(control_label(ControlKind::Scan), b"SCAN");
    assert_eq!(control_label(ControlKind::Wait), b"WAIT");
    assert_eq!(control_label(ControlKind::Leave), b"LEAVE");
    assert_eq!(control_label(ControlKind::Forget), b"FORGET");
    assert_eq!(control_label(ControlKind::Keep), b"KEEP");
    assert_eq!(control_label(ControlKind::AccessPoint), b"AP");
    assert_eq!(control_label(ControlKind::Panel), b"PANEL");
    assert_eq!(control_label(ControlKind::Pass), b"PASS");
    assert_eq!(control_label(ControlKind::NoPass), b"NO PASS");
}

#[test]
fn the_layer_key_names_the_layer_it_switches_to() {
    assert_eq!(key_label(Key::Layer, Layer::Abc), b"123");
    assert_eq!(key_label(Key::Layer, Layer::Digits), b"#&?");
    assert_eq!(key_label(Key::Layer, Layer::Symbols), b"&+");
    assert_eq!(key_label(Key::Layer, Layer::More), b"abc");
}

#[test]
fn a_control_key_carries_its_own_word_and_a_character_has_none() {
    assert_eq!(key_label(Key::Shift, Layer::Abc), b"SH");
    assert_eq!(key_label(Key::Backspace, Layer::Abc), b"<-");
    assert_eq!(key_label(Key::Connect, Layer::Abc), b"OK");
    assert_eq!(key_label(Key::Cancel, Layer::Abc), b"X");
    assert_eq!(key_label(Key::Reveal, Layer::Abc), b"SHOW");
    assert_eq!(key_label(Key::Char(0), Layer::Abc), b"");
}

#[test]
fn a_chinese_name_is_drawn_whole_and_cut_by_pixels() {
    let ap = AccessPoint {
        ssid: iot_core::drivers::network::Ssid::from_octets("网络设置".as_bytes()),
        bssid: [0xaa; 6],
        ..AccessPoint::default()
    };
    let mut buf = [0u8; NAME_BYTES];
    assert_eq!(
        format_network_name(ap, 12 * 4, &mut buf),
        "网络设置".as_bytes()
    );
    assert_eq!(
        format_network_name(ap, 12 * 2 + 6, &mut buf),
        "网络~".as_bytes(),
        "the mark takes one cell of the room"
    );
    assert_eq!(
        format_network_name(ap, 12 * 2, &mut buf),
        "网~".as_bytes(),
        "a hanzi is two cells, so the cut does not split one"
    );
}

#[test]
fn a_name_that_is_not_text_falls_back_to_its_bssid() {
    let ap = AccessPoint {
        ssid: iot_core::drivers::network::Ssid::from_octets(b"Caf\xe9"),
        bssid: [0x01, 0x23, 0x45, 0x67, 0x89, 0xab],
        ..AccessPoint::default()
    };
    let mut buf = [0u8; NAME_BYTES];
    assert_eq!(
        format_network_name(ap, NETWORK_NAME_W, &mut buf),
        b"01:23:45:67:89:AB"
    );
}

#[test]
fn the_join_box_names_the_row_the_page_handed_over() {
    let ap = AccessPoint {
        ssid: iot_core::drivers::network::Ssid::from_octets(b"neighbour"),
        ..AccessPoint::default()
    };
    let mut buf = [0u8; DIALOG_BYTES];
    assert_eq!(
        format_joining_title(false, Some(ap), &mut buf),
        b"JOINING neighbour"
    );
    assert_eq!(joining_body(false), b"WAIT FOR THE NETWORK");
}

#[test]
fn the_join_boxes_word_follows_the_radio_and_its_body_says_what_it_waits_on() {
    let ap = AccessPoint {
        ssid: iot_core::drivers::network::Ssid::from_octets(b"cafe"),
        ..AccessPoint::default()
    };
    let mut buf = [0u8; DIALOG_BYTES];
    assert_eq!(
        format_joining_title(true, Some(ap), &mut buf),
        b"JOINED cafe"
    );
    assert_eq!(joining_body(true), b"WAIT FOR AN ADDRESS");
}

#[test]
fn a_join_with_no_row_says_only_the_stage() {
    let mut buf = [0u8; DIALOG_BYTES];
    assert_eq!(format_joining_title(false, None, &mut buf), b"JOINING");
    assert_eq!(format_joining_title(true, None, &mut buf), b"JOINED");
}
