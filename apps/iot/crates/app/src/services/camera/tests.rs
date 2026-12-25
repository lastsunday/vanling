use super::*;
use crate::shared::snapshot::FrameSnapshot;
use crate::state::PageId;
use alloc::vec;
use iot_core::drivers::camera::CameraCounters;
use iot_core::ui::panel::{CONTENT_BOTTOM, FOOTER_ROWS, PANEL_COLUMNS};
use iot_core::ui::{BoxConstraints, Canvas, PX, PaintScreen, Ui};

const WIDTH: usize = PANEL_COLUMNS;
const HEIGHT: usize = CONTENT_BOTTOM + FOOTER_ROWS;

fn render(frame: &mut [u8], snapshot: &FrameSnapshot, readout: CameraSnapshot) -> Vec<u8> {
    {
        let mut canvas = Canvas::new(frame, WIDTH, HEIGHT, None);
        let mut ui = Ui::new_with_height(&mut canvas, PaintScreen::default(), CONTENT_BOTTOM);
        CameraPage::view_frame(snapshot, &mut ui, readout);
        ui.paint(BoxConstraints::tight(
            PANEL_COLUMNS as i32 * PX,
            CONTENT_BOTTOM as i32 * PX,
        ));
    }
    frame.to_vec()
}

#[test]
fn the_camera_readout_reports_a_fingerprint_only_for_a_real_frame() {
    let mut frame = vec![0u8; WIDTH * HEIGHT * 2];
    for (index, byte) in frame.iter_mut().enumerate() {
        *byte = (index % 251) as u8;
    }
    let snapshot = FrameSnapshot {
        page: PageId::Camera,
        ..FrameSnapshot::default()
    };
    let mut scratch = frame.clone();
    let starting = render(&mut scratch, &snapshot, CameraSnapshot::STARTING);
    assert_ne!(
        starting, frame,
        "the waiting readout is drawn over the frame"
    );
    let mut scratch = frame.clone();
    let real = render(
        &mut scratch,
        &snapshot,
        CameraSnapshot {
            counters: CameraCounters::ZERO,
            geometry: None,
            starting: false,
            fault: None,
        },
    );
    assert_ne!(starting, real, "a real frame adds its fingerprint");
}

#[test]
fn a_camera_that_cannot_start_says_so_and_offers_the_retry() {
    let frame = vec![0u8; WIDTH * HEIGHT * 2];
    let snapshot = FrameSnapshot {
        page: PageId::Camera,
        ..FrameSnapshot::default()
    };
    let mut failed_frame = frame.clone();
    let failed = render(
        &mut failed_frame,
        &snapshot,
        CameraSnapshot {
            counters: CameraCounters::ZERO,
            geometry: None,
            starting: false,
            fault: Some("the sensor did not answer"),
        },
    );
    let mut healthy_frame = frame;
    let healthy = render(
        &mut healthy_frame,
        &snapshot,
        CameraSnapshot {
            counters: CameraCounters::ZERO,
            geometry: None,
            starting: false,
            fault: None,
        },
    );
    assert_ne!(
        failed, healthy,
        "the fault readout is not the no-sensor readout"
    );
}
