use super::*;
use crate::shared::model::Entry;
use alloc::vec;
use alloc::vec::Vec;
use iot_core::drivers::network::{NetworkMode, SetupHost, Ssid};
use iot_core::ui::panel::{CONTENT_BOTTOM, PANEL_COLUMNS};

fn ap(ssid: &[u8]) -> AccessPoint {
    AccessPoint {
        ssid: Ssid::from_octets(ssid),
        ..AccessPoint::default()
    }
}

fn header(draft: NetworkView, link: LinkStatus, shown_ap: Option<AccessPoint>) -> Vec<u8> {
    let mut frame = vec![0u8; PANEL_COLUMNS * CONTENT_BOTTOM * 2];
    {
        let mut canvas = Canvas::new(&mut frame, PANEL_COLUMNS, CONTENT_BOTTOM, None);
        draw(
            &mut canvas,
            Lang::En,
            draft,
            link,
            shown_ap,
            Some([0x02, 1, 2, 3, 4, 5]),
            None,
            Some(3),
        );
    }
    frame
}

/// The name's own cells of the link row: what the header says the page is about, without
/// the phase word beside it or the draft under it.
fn name_band(frame: &[u8]) -> Vec<u8> {
    let left = MARGIN * 2;
    let right = (MARGIN + HEADER_NAME_W) * 2;
    (ROW1..ROW2)
        .flat_map(|y| {
            let row = y * PANEL_COLUMNS * 2;
            frame[row + left..row + right].to_vec()
        })
        .collect()
}

fn typing(selected: AccessPoint) -> NetworkView {
    NetworkView {
        keyboard: true,
        entry: Some(Entry::default()),
        selected: Some(selected),
        ..NetworkView::default()
    }
}

fn panel_front() -> LinkStatus {
    LinkStatus {
        mode: NetworkMode::Setup {
            host: SetupHost::Panel,
            cancellable: false,
        },
        ..LinkStatus::default()
    }
}

fn with_http(report: FetchReport) -> Vec<u8> {
    let mut frame = vec![0u8; PANEL_COLUMNS * CONTENT_BOTTOM * 2];
    {
        let mut canvas = Canvas::new(&mut frame, PANEL_COLUMNS, CONTENT_BOTTOM, None);
        draw(
            &mut canvas,
            Lang::En,
            NetworkView::default(),
            LinkStatus::default(),
            None,
            Some([0x02, 1, 2, 3, 4, 5]),
            Some(report),
            None,
        );
    }
    frame
}

#[test]
fn the_http_badge_draws_where_the_report_lands_and_nowhere_else() {
    let done = with_http(FetchReport::Done {
        status: 200,
        bytes: 1256,
    });
    let failed = with_http(FetchReport::Failed(
        iot_core::drivers::http::HttpError::Connect,
    ));
    assert_ne!(
        done, failed,
        "two reports are two different badges on the title row"
    );
}

#[test]
fn the_page_title_fits_the_column_before_the_window() {
    let metrics = iot_core::ui::font::Metrics::at(iot_core::ui::font::Metrics::ROOT as u16);
    for lang in Lang::ALL {
        let width = metrics.measure(Msg::PageNetwork.bytes(*lang));
        assert!(
            width <= TITLE_GLYPHS * GLYPH,
            "{lang:?} title is {width} px wide"
        );
    }
}

#[test]
fn the_row_the_page_picked_is_on_the_header_while_the_keys_are_up() {
    let picked = ap(b"neighbour");
    let draft = typing(picked);
    let in_setup = name_band(&header(draft, panel_front(), Some(picked)));
    let browsing = name_band(&header(draft, LinkStatus::default(), Some(picked)));
    assert_eq!(
        in_setup, browsing,
        "the panel front draws the picked row exactly as the list does"
    );
    assert_ne!(
        in_setup,
        name_band(&header(draft, panel_front(), Some(ap(b"cafe")))),
        "and the name comes from the row, not from a blank"
    );
}

#[test]
fn the_access_points_box_names_the_access_point_not_the_row_behind_it() {
    let phone = LinkStatus {
        mode: NetworkMode::Setup {
            host: SetupHost::AccessPoint,
            cancellable: false,
        },
        ..LinkStatus::default()
    };
    let picked = ap(b"neighbour");
    assert_eq!(
        name_band(&header(typing(picked), phone, Some(picked))),
        name_band(&header(typing(picked), phone, None)),
        "the row under the box has no say in the header"
    );
}
