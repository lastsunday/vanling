use super::*;
use crate::services::network::shape::DIALOG_ANSWER_W;
use crate::shared::model::FetchReport;
use crate::shared::ui::widgets::http_report::{
    HTTP_BYTES, format_batch, format_elapsed, format_http, format_http_row,
};
use iot_core::drivers::http::HttpError;
use iot_core::provision::SETUP_PASS_LEN;
use iot_core::ui::font::Metrics;

const KINDS: [ControlKind; 11] = [
    ControlKind::Cancel,
    ControlKind::Scan,
    ControlKind::Wait,
    ControlKind::Leave,
    ControlKind::Test,
    ControlKind::Forget,
    ControlKind::Keep,
    ControlKind::AccessPoint,
    ControlKind::Panel,
    ControlKind::Pass,
    ControlKind::NoPass,
];

#[test]
fn every_control_kind_has_a_word_and_no_two_share_one() {
    for lang in Lang::ALL {
        let mut words = Vec::new();
        for kind in KINDS {
            let word = control_label(kind, *lang);
            assert!(
                !word.is_empty(),
                "{kind:?} has nothing to put on its box in {lang:?}"
            );
            assert!(
                !words.contains(&word),
                "{kind:?} repeats another box's word in {lang:?}"
            );
            words.push(word);
        }
    }
}

#[test]
fn a_controls_word_names_what_it_does() {
    assert_eq!(control_label(ControlKind::Cancel, Lang::En), b"CANCEL");
    assert_eq!(control_label(ControlKind::Scan, Lang::En), b"SCAN");
    assert_eq!(control_label(ControlKind::Wait, Lang::En), b"WAIT");
    assert_eq!(control_label(ControlKind::Leave, Lang::En), b"LEAVE");
    assert_eq!(control_label(ControlKind::Forget, Lang::En), b"FORGET");
    assert_eq!(control_label(ControlKind::Keep, Lang::En), b"KEEP");
    assert_eq!(control_label(ControlKind::AccessPoint, Lang::En), b"AP");
    assert_eq!(control_label(ControlKind::Panel, Lang::En), b"PANEL");
    assert_eq!(control_label(ControlKind::Pass, Lang::En), b"PASS");
    assert_eq!(control_label(ControlKind::NoPass, Lang::En), b"NO PASS");
    assert_eq!(control_label(ControlKind::Test, Lang::En), b"TEST");
}

#[test]
fn the_http_badge_names_the_status_or_the_reason() {
    let mut buf = [0u8; HTTP_BYTES];
    assert_eq!(
        format_http(
            FetchReport::Done {
                status: 200,
                bytes: 1256
            },
            None,
            &mut buf
        ),
        b"HTTP 200 1256B"
    );
    assert_eq!(
        format_http(FetchReport::Failed(HttpError::Connect), None, &mut buf),
        b"HTTP ERR CONN"
    );
    assert_eq!(
        format_http(FetchReport::Failed(HttpError::NoLink), None, &mut buf),
        b"HTTP ERR LINK"
    );
    assert_eq!(
        format_http(
            FetchReport::Failed(HttpError::Cancelled),
            Some(15_000),
            &mut buf
        ),
        b"HTTP ERR STOP 15.0s"
    );
}

#[test]
fn a_table_row_drops_the_badge_prefix_and_a_run_counts_its_rows() {
    let mut buf = [0u8; HTTP_BYTES];
    assert_eq!(
        format_http_row(
            FetchReport::Done {
                status: 301,
                bytes: 42
            },
            Some(85),
            &mut buf
        ),
        b"301 42B 85ms"
    );
    assert_eq!(
        format_http_row(
            FetchReport::Failed(HttpError::Timeout),
            Some(1_234),
            &mut buf
        ),
        b"ERR TIME 1.2s"
    );
    assert_eq!(format_batch(1, 5, &mut buf), b"OK 1/5");
}

#[test]
fn elapsed_switches_to_tenths_at_one_second() {
    let mut buf = [0u8; 8];
    assert_eq!(format_elapsed(0, &mut buf), b"0ms");
    assert_eq!(format_elapsed(999, &mut buf), b"999ms");
    assert_eq!(format_elapsed(1_000, &mut buf), b"1.0s");
    assert_eq!(format_elapsed(15_000, &mut buf), b"15.0s");
    assert_eq!(format_elapsed(59_950, &mut buf), b"60.0s");
}

#[test]
fn every_controls_word_fits_its_box() {
    let metrics = Metrics::at(Metrics::ROOT as u16);
    for lang in Lang::ALL {
        for kind in KINDS {
            let width = metrics.measure(control_label(kind, *lang));
            assert!(
                width <= DIALOG_ANSWER_W,
                "{kind:?} in {lang:?} is {width} px wide"
            );
        }
    }
}

#[test]
fn every_network_word_fits_the_dialog() {
    let metrics = Metrics::at(Metrics::ROOT as u16);
    let line = DIALOG_GLYPHS * GLYPH;
    for lang in Lang::ALL {
        for msg in [
            Msg::LeaveBody,
            Msg::ForgetBody,
            Msg::AssociatingBody,
            Msg::AssociatedBody,
            Msg::SetupMode,
            Msg::SetupStarting,
            Msg::SetupOpen,
        ] {
            let width = metrics.measure(msg.bytes(*lang));
            assert!(width <= line, "{msg:?} in {lang:?} is {width} px wide");
        }
        for msg in [Msg::Joining, Msg::Joined] {
            let width = metrics.measure(msg.bytes(*lang)) + 2 * GLYPH;
            assert!(
                width <= line,
                "{msg:?} in {lang:?} leaves no room for a network name"
            );
        }
        let notice = metrics.measure(Msg::SetupApPrefix.bytes(*lang)) + 12 * GLYPH;
        assert!(
            notice <= line,
            "the setup notice in {lang:?} is {notice} px wide"
        );
        let pass = metrics.measure(Msg::SetupPassPrefix.bytes(*lang)) + SETUP_PASS_LEN * GLYPH;
        assert!(
            pass <= line,
            "the setup passphrase in {lang:?} is {pass} px wide"
        );
    }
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
        format_joining_title(false, Some(ap), Lang::En, &mut buf),
        b"JOINING neighbour"
    );
    assert_eq!(joining_body(false, Lang::En), b"WAIT FOR THE NETWORK");
}

#[test]
fn the_join_boxes_word_follows_the_radio_and_its_body_says_what_it_waits_on() {
    let ap = AccessPoint {
        ssid: iot_core::drivers::network::Ssid::from_octets(b"cafe"),
        ..AccessPoint::default()
    };
    let mut buf = [0u8; DIALOG_BYTES];
    assert_eq!(
        format_joining_title(true, Some(ap), Lang::En, &mut buf),
        b"JOINED cafe"
    );
    assert_eq!(joining_body(true, Lang::En), b"WAIT FOR AN ADDRESS");
}

#[test]
fn a_join_with_no_row_says_only_the_stage() {
    let mut buf = [0u8; DIALOG_BYTES];
    assert_eq!(
        format_joining_title(false, None, Lang::En, &mut buf),
        b"JOINING"
    );
    assert_eq!(
        format_joining_title(true, None, Lang::En, &mut buf),
        b"JOINED"
    );
}
