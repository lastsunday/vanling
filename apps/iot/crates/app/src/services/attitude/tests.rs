use super::super::LocalPage;
use super::*;
use crate::shared::route::PageId;
use alloc::vec::Vec;
use iot_core::ui::panel::{CONTENT_BOTTOM, MARGIN as EDGE, PANEL_COLUMNS};
use iot_core::ui::{BoxConstraints, MAX_NODES, PX, PaintScreen, Rect, Ui};

fn sample(tilt_deg_x10: i16) -> MotionSample {
    let mg = i32::from(tilt_deg_x10);
    MotionSample {
        raw_accel: [tilt_deg_x10, 0, -tilt_deg_x10],
        raw_gyro: [0, 0, 0],
        accel_mg: [mg, mg, mg],
        gyro_dps_x10: [mg, 0, -mg],
        tilt_deg_x10: [tilt_deg_x10, tilt_deg_x10, 0],
        status: 3,
        tap_residual_mg: mg,
        gravity_deviation_mg: mg,
        shake_residual_mg: mg,
        valid: true,
    }
}

fn page(sample: MotionSample) -> Ui<'static, 'static> {
    let snapshot = FrameSnapshot {
        page: PageId::Attitude,
        motion: Some(sample),
        ..FrameSnapshot::default()
    };
    let mut ui = Ui::headless(PANEL_COLUMNS, CONTENT_BOTTOM, PaintScreen::default());
    AttitudePage::view(&snapshot, &mut ui);
    ui.layout(BoxConstraints::tight(
        PANEL_COLUMNS as i32 * PX,
        CONTENT_BOTTOM as i32 * PX,
    ));
    ui
}

fn rects(ui: &Ui<'_, '_>) -> Vec<Rect> {
    ui.rects().collect()
}

#[test]
fn the_numbers_do_not_move_the_layout() {
    let quiet = page(sample(0));
    let busy = page(sample(-1799));
    assert!(
        quiet.node_count() <= MAX_NODES,
        "the page outgrew one declaration"
    );
    assert_eq!(
        rects(&quiet),
        rects(&busy),
        "a wider reading moved a rectangle"
    );
}

#[test]
fn the_full_table_stays_inside_one_declaration() {
    let ui = page(sample(0));
    assert_eq!(ui.node_count(), 108);
}

#[test]
fn the_dial_owns_the_bottom_right_corner() {
    let ui = page(sample(400));
    let dial = ui
        .geometry()
        .rect(DIAL_TAG)
        .expect("the page declares its dial");
    assert_eq!(dial.right(), PANEL_COLUMNS as i32 - EDGE as i32);
    assert_eq!(dial.bottom(), CONTENT_BOTTOM as i32);
    for rect in ui.text_rects() {
        let overlap = rect.intersect(dial);
        assert!(
            overlap.w == 0 || overlap.h == 0,
            "a reading at {} overlaps the dial",
            rect.y
        );
    }
}
