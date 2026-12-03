use super::*;
use crate::services::LocalPage;
use crate::shared::i18n::Lang;
use crate::shared::intent::{GestureIntent, InputIntent};
use crate::shared::route::PageId;
use crate::shared::surface::{finish, headless};
use crate::shared::ui::widgets::WheelViewData;
use crate::shared::ui::widgets::date_picker;
use crate::shared::ui::widgets::picker::PickerOpen;
use alloc::vec::Vec;
use iot_core::drivers::input::{GestureEvent, InputEvent};
use iot_core::drivers::surface::{DamageRect, FrameDamage};
use iot_core::ui::panel::{CONTENT_BOTTOM, PANEL_COLUMNS};
use iot_core::ui::{BoxConstraints, FramePrint, Layout, PX, Rect, Source};

fn layout(page: &PlannerPage) -> Layout {
    crate::services::layout_of(page, PageId::Planner)
}

fn tap(page: &mut PlannerPage, tag: u16) {
    tap_at(page, tag, 0);
}

fn tap_at(page: &mut PlannerPage, tag: u16, value: u16) {
    page.handle_event(
        GestureIntent::Tap {
            id: 0,
            tag,
            value,
            rect: Rect::default(),
        },
        &DeviceState::default(),
    );
}

fn send(page: &mut PlannerPage, event: GestureEvent) {
    let op = InputIntent {
        source: 0,
        event: InputEvent::Gesture(event),
    };
    let state = DeviceState::default();
    let layout = layout(page);
    page.on_input(&op, &state, &layout);
    page.remeasure(&layout);
}

/// A tap on the scrim cancels without committing what the wheels show.
#[test]
fn a_tap_on_the_dialog_scrim_cancels_without_a_commit() {
    let mut page = PlannerPage::default();
    tap(&mut page, Action::TimeOpen.tag());
    let before = (page.time.minute, page.time.second);
    press_and_tap(&mut page, 2, 2);
    assert_eq!(page.dialog.open(), PickerOpen::None);
    assert_eq!((page.time.minute, page.time.second), before);
}

fn press_and_tap(page: &mut PlannerPage, x: u16, y: u16) {
    send(page, GestureEvent::Press { id: 0, x, y });
    send(
        page,
        GestureEvent::Tap {
            id: 0,
            x,
            y,
            held_ms: 40,
            at_ms: 40,
        },
    );
}

fn press_drag_swipe(page: &mut PlannerPage, x: u16, start: u16, end: u16) {
    send(page, GestureEvent::Press { id: 0, x, y: start });
    send(
        page,
        GestureEvent::Drag {
            id: 0,
            x,
            y: end,
            at_ms: 20,
        },
    );
    send(
        page,
        GestureEvent::Swipe {
            id: 0,
            direction: iot_core::drivers::input::SwipeDirection::Up,
            x,
            y: start,
            end_x: x,
            end_y: end,
            held_ms: 40,
            distance_px: start.abs_diff(end),
            at_ms: 40,
        },
    );
}

#[test]
fn the_whole_page_fits_one_declaration() {
    for lang in Lang::ALL {
        let mut ui = headless();
        PlannerPage::view(
            &FrameSnapshot {
                lang: *lang,
                ..FrameSnapshot::default()
            },
            &mut ui,
        );
        assert!(
            ui.node_count() <= iot_core::ui::MAX_NODES,
            "{lang:?}: {} nodes",
            ui.node_count()
        );
        assert!(
            ui.text_bytes() <= 2048,
            "{lang:?}: {} bytes",
            ui.text_bytes()
        );
        finish(&mut ui);
        for rect in ui.rects() {
            assert!(
                rect.x >= 0
                    && rect.y >= 0
                    && rect.x + rect.w <= PANEL_COLUMNS as i32 * PX
                    && rect.y + rect.h <= CONTENT_BOTTOM as i32 * PX,
                "{lang:?}: {rect:?} leaves the panel"
            );
        }
    }
}

#[test]
fn every_control_is_drawn_once() {
    let page = PlannerPage::default();
    let drawn: Vec<u16> = layout(&page).tags().map(|(tag, _)| tag).collect();
    let expected: Vec<u16> = [
        Action::Prev.tag(),
        Action::Next.tag(),
        calendar::TAG,
        wheel::TAG,
        Action::DateOpen.tag(),
        Action::TimeOpen.tag(),
        rating::TAG,
        color_picker::TAG,
    ]
    .to_vec();
    assert_eq!(drawn, expected);
}

#[test]
fn a_month_button_turns_the_grid_and_clamps_the_day() {
    let mut page = PlannerPage::default();
    page.date.month = 1;
    page.date.day = 31;
    tap(&mut page, Action::Prev.tag());
    assert_eq!((page.date.year, page.date.month), (2025, 12));
    tap(&mut page, Action::Next.tag());
    assert_eq!((page.date.year, page.date.month), (2026, 1));
    tap(&mut page, Action::Next.tag());
    assert_eq!(page.date.month, 2);
    assert_eq!(page.date.day, 28, "a short month keeps a real day");
}

#[test]
fn a_press_then_a_tap_reaches_the_month_buttons() {
    let mut page = PlannerPage::default();
    for (tag, month) in [(Action::Next.tag(), 12), (Action::Prev.tag(), 11)] {
        let button = layout(&page).rect(tag).expect("a button");
        let (x, y) = (
            u16::try_from(button.x + button.w / 2).unwrap(),
            u16::try_from(button.y + button.h / 2).unwrap(),
        );
        press_and_tap(&mut page, x, y);
        assert_eq!(page.date.month, month, "the tap turned the grid");
    }
}

#[test]
fn a_press_then_a_tap_opens_the_date_and_time_dialogs() {
    for (tag, open) in [
        (Action::DateOpen.tag(), PickerOpen::Date),
        (Action::TimeOpen.tag(), PickerOpen::Time),
    ] {
        let mut page = PlannerPage::default();
        let area = page.scroll.area();
        let button = layout(&page).rect(tag).expect("a button");
        let target = button.y + button.h / 2 - (area.rect.y + area.rect.h / 2);
        page.scroll.park(i16::try_from(target.max(0)).unwrap_or(0));
        let button = layout(&page).rect(tag).expect("a button");
        let (x, y) = (
            u16::try_from(button.x + button.w / 2).unwrap(),
            u16::try_from(button.y + button.h / 2).unwrap(),
        );
        press_and_tap(&mut page, x, y);
        assert_eq!(page.dialog.open(), open);
    }
}

#[test]
fn a_tap_on_the_grid_picks_the_day_it_covers() {
    let mut page = PlannerPage::default();
    let area = page.scroll.area();
    let calendar = layout(&page).rect(calendar::TAG).expect("a grid");
    let target = calendar.y + calendar.h / 2 - (area.rect.y + area.rect.h / 2);
    page.scroll.park(i16::try_from(target.max(0)).unwrap_or(0));
    let calendar = layout(&page).rect(calendar::TAG).expect("a grid");
    let index = u8::try_from(
        i32::from(crate::shared::model::first_weekday(
            page.date.year,
            page.date.month,
        )) + 14,
    )
    .unwrap();
    let cell = calendar::cell_rect(calendar, index);
    let (x, y) = (
        u16::try_from(cell.x + 4).unwrap(),
        u16::try_from(cell.y + 4).unwrap(),
    );
    press_and_tap(&mut page, x, y);
    assert_eq!(page.date.day, 15);
}

#[test]
fn a_tap_on_the_inline_wheel_picks_its_row() {
    let mut page = PlannerPage::default();
    let area = page.scroll.area();
    let wheel = layout(&page).rect(wheel::TAG).expect("a wheel");
    let target = wheel.y + wheel.h / 2 - (area.rect.y + area.rect.h / 2);
    page.scroll.park(i16::try_from(target.max(0)).unwrap_or(0));
    let wheel = layout(&page).rect(wheel::TAG).expect("a wheel");
    let m = wheel::metrics(wheel);
    let x = u16::try_from(wheel.x + wheel.w / 2).unwrap();
    let y = u16::try_from(m.centre + i32::from(m.row_h)).unwrap();
    press_and_tap(&mut page, x, y);
    assert_eq!(page.inline.index(), 10, "one row below nine");
}

#[test]
fn a_swipe_on_the_inline_wheel_keeps_the_rows_it_crossed() {
    let mut page = PlannerPage::default();
    let area = page.scroll.area();
    let wheel = layout(&page).rect(wheel::TAG).expect("a wheel");
    let target = wheel.y + wheel.h / 2 - (area.rect.y + area.rect.h / 2);
    page.scroll.park(i16::try_from(target.max(0)).unwrap_or(0));
    let wheel = layout(&page).rect(wheel::TAG).expect("a wheel");
    let m = wheel::metrics(wheel);
    let x = u16::try_from(wheel.x + wheel.w / 2).unwrap();
    let start = u16::try_from(m.centre).unwrap();
    let end = u16::try_from(m.centre - i32::from(m.row_h)).unwrap();
    press_drag_swipe(&mut page, x, start, end);
    assert_eq!(page.inline.index(), 10, "the lift keeps the crossed row");
    assert_eq!(
        page.snapshot().time.hour,
        10,
        "the reading follows the wheel"
    );
}

/// The damage a fresh frame of `after` needs against `before`, from the framework's
/// fingerprints: the page names no rectangle itself.
fn damage_between(before: &FrameSnapshot, after: &FrameSnapshot) -> FrameDamage {
    let tight = BoxConstraints::tight(PANEL_COLUMNS as i32 * PX, CONTENT_BOTTOM as i32 * PX);
    let mut first = FramePrint::new();
    {
        let mut ui = headless();
        PlannerPage::view(before, &mut ui);
        ui.paint_measured(tight, &mut first, Source::Full, FrameDamage::NONE);
    }
    let mut next = FramePrint::new();
    let mut ui = headless();
    PlannerPage::view(after, &mut ui);
    let mut probe = next;
    ui.paint_measured(tight, &mut probe, Source::Full, FrameDamage::NONE);
    assert!(
        format!("{first:?}") != format!("{probe:?}"),
        "no fingerprint moved"
    );
    let mut ui = headless();
    PlannerPage::view(after, &mut ui);
    ui.paint_measured(
        tight,
        &mut next,
        Source::Diff {
            prev: Some(&first),
            moved: true,
        },
        FrameDamage::NONE,
    )
}

#[test]
fn a_wheel_frame_repaints_only_what_moved() {
    let mut page = PlannerPage::default();
    page.scroll.park(300);
    let base = page.snapshot();
    let frame = |dialog: PickerOpen, minute: u16, hour: u8| {
        let mut planner = base;
        planner.dialog.open = dialog;
        planner.dialog.time = time_picker::TimeViewData {
            wheels: [
                WheelViewData {
                    position: 9 * 256,
                    count: 24,
                    wrap: true,
                    moving: false,
                },
                WheelViewData {
                    position: i32::from(minute) * 256,
                    count: 60,
                    wrap: true,
                    moving: false,
                },
                WheelViewData {
                    position: 30 * 256,
                    count: 60,
                    wrap: true,
                    moving: false,
                },
            ],
            columns: 3,
        };
        planner.time.hour = hour;
        planner.inline = WheelViewData {
            position: i32::from(hour) * 256,
            count: 24,
            wrap: true,
            moving: false,
        };
        let mut pages = PageSnapshot::default();
        pages.scroll = crate::shared::snapshot::ScrollFrame::of(&page.scroll);
        pages.planner = planner;
        FrameSnapshot {
            page: PageId::Planner,
            pages,
            ..FrameSnapshot::default()
        }
    };

    let body = picker::frame(OVERLAY).body;
    let column = time_picker::column_rect(body, 3, 1);
    let dialog = damage_between(
        &frame(PickerOpen::Time, 5, 9),
        &frame(PickerOpen::Time, 6, 9),
    );
    assert_eq!(
        dialog.rects(),
        &[DamageRect::new(
            column.x as u16,
            column.y as u16,
            column.w as u16,
            column.h as u16
        )],
        "only the minute column's pixels moved"
    );

    let inline = damage_between(
        &frame(PickerOpen::None, 5, 9),
        &frame(PickerOpen::None, 5, 10),
    );
    assert_eq!(inline.rects().len(), 2, "the wheel and the reading line");
    let area = crate::shared::snapshot::ScrollFrame::of(&page.scroll)
        .first()
        .rect;
    for rect in inline.rects() {
        assert!(
            area.contains(i32::from(rect.x), i32::from(rect.y)),
            "the wheel's marks stay inside the viewport: {rect:?}"
        );
    }
    let painted: u32 = inline
        .rects()
        .iter()
        .map(|rect| u32::from(rect.w) * u32::from(rect.h))
        .sum();
    assert!(
        painted < (PANEL_COLUMNS * CONTENT_BOTTOM) as u32 / 4,
        "the frame is a corner of the page, not the page"
    );

    assert!(
        damage_between(
            &frame(PickerOpen::None, 5, 9),
            &frame(PickerOpen::Time, 5, 9)
        )
        .is_full(),
        "opening the dialog changes the tree, so every pixel is painted"
    );
}

#[test]
fn a_swipe_on_a_date_wheel_moves_that_column() {
    let mut page = PlannerPage::default();
    tap(&mut page, Action::DateOpen.tag());
    let body = picker::frame(OVERLAY).body;
    let month = date_picker::column_rect(body, 1);
    let m = wheel::metrics(month);
    let x = u16::try_from(month.x + month.w / 2).unwrap();
    let start = u16::try_from(m.centre + i32::from(m.row_h)).unwrap();
    let end = u16::try_from(m.centre).unwrap();
    press_drag_swipe(&mut page, x, start, end);
    assert_eq!(page.dialog.date().1, 12, "one row up from November");
    tap(&mut page, picker::OK);
    assert_eq!(page.date.month, 12, "OK commits the date");
}

#[test]
fn a_swipe_on_a_dialog_wheel_moves_that_column() {
    let mut page = PlannerPage::default();
    tap(&mut page, Action::TimeOpen.tag());
    let body = picker::frame(OVERLAY).body;
    let minute = time_picker::column_rect(body, 3, 1);
    let m = wheel::metrics(minute);
    let x = u16::try_from(minute.x + minute.w / 2).unwrap();
    let start = u16::try_from(m.centre + i32::from(m.row_h)).unwrap();
    let end = u16::try_from(m.centre).unwrap();
    press_drag_swipe(&mut page, x, start, end);
    assert_eq!(page.dialog.time().1, 6, "one row up from five");
    assert_eq!(page.snapshot().dialog.time.wheels[1].index(), 6);
    tap(&mut page, picker::OK);
    assert_eq!(page.time.minute, 6, "OK commits the wheel");
}

#[test]
fn the_stars_and_the_month_buttons_change_their_values() {
    let mut page = PlannerPage::default();
    tap_at(&mut page, rating::TAG, 2);
    assert_eq!(page.rating, 3);
    tap_at(&mut page, rating::TAG, 4);
    assert_eq!(page.rating, 5);
}

#[test]
fn the_date_dialog_opens_on_wheels_at_panel_size_and_commits_on_ok() {
    let mut page = PlannerPage::default();
    tap(&mut page, Action::DateOpen.tag());
    assert_eq!(
        page.dialog.open(),
        PickerOpen::Date,
        "the panel body is too short for a grid"
    );
    let body = picker::frame(OVERLAY).body;
    let month = date_picker::column_rect(body, 1);
    let m = wheel::metrics(month);
    let x = u16::try_from(month.x + month.w / 2).unwrap();
    let y = u16::try_from(m.centre + i32::from(m.row_h)).unwrap();
    press_and_tap(&mut page, x, y);
    assert_eq!(page.dialog.date().1, 12, "the month wheel turned once");
    tap(&mut page, picker::OK);
    assert_eq!(page.dialog.open(), PickerOpen::None);
    assert_eq!(page.date.month, 12);
}

#[test]
fn the_time_dialog_opens_on_three_columns_and_cancels_without_a_commit() {
    let mut page = PlannerPage::default();
    let before = (page.time.minute, page.time.second);
    tap(&mut page, Action::TimeOpen.tag());
    assert_eq!(page.dialog.open(), PickerOpen::Time);
    let body = picker::frame(OVERLAY).body;
    let minute = time_picker::column_rect(body, 3, 1);
    let m = wheel::metrics(minute);
    let x = u16::try_from(minute.x + minute.w / 2).unwrap();
    let y = u16::try_from(m.centre + i32::from(m.row_h)).unwrap();
    press_and_tap(&mut page, x, y);
    assert_eq!(page.dialog.time().1, 6);
    tap(&mut page, picker::CANCEL);
    assert_eq!(page.dialog.open(), PickerOpen::None);
    assert_eq!((page.time.minute, page.time.second), before);
}

#[test]
fn a_picker_press_paints_and_its_drag_does_not_scroll() {
    let mut page = PlannerPage::default();
    let area = page.scroll.area();
    let picker = layout(&page).rect(color_picker::TAG).expect("a picker");
    let target = picker.y + picker.h / 2 - (area.rect.y + area.rect.h / 2);
    page.scroll.park(i16::try_from(target.max(0)).unwrap_or(0));
    let square = color_picker::square(layout(&page).rect(color_picker::TAG).expect("a picker"));
    let (x, y) = (
        u16::try_from(square.right() - 1).unwrap(),
        u16::try_from(square.bottom() - 1).unwrap(),
    );
    send(&mut page, GestureEvent::Press { id: 0, x, y });
    assert_eq!(
        (page.picker.picker().sat, page.picker.picker().val),
        (255, 0)
    );
    let before = page.scroll.area().offset;
    send(
        &mut page,
        GestureEvent::Drag {
            id: 0,
            x,
            y: y - 20,
            at_ms: 20,
        },
    );
    assert_eq!(
        page.scroll.area().offset,
        before,
        "the picker owns the drag"
    );
    assert_ne!(page.picker.picker().val, 0);
}

#[test]
fn a_scroll_frame_moves_only_the_page() {
    let mut page = PlannerPage::default();
    let before = FrameSnapshot {
        page: PageId::Planner,
        pages: PageSnapshot {
            scroll: crate::shared::snapshot::ScrollFrame::of(&page.scroll),
            planner: page.snapshot(),
            ..PageSnapshot::default()
        },
        ..FrameSnapshot::default()
    };
    page.scroll.scroll(0, 3, 0);
    let after = FrameSnapshot {
        page: PageId::Planner,
        pages: PageSnapshot {
            scroll: crate::shared::snapshot::ScrollFrame::of(&page.scroll),
            planner: page.snapshot(),
            ..PageSnapshot::default()
        },
        ..FrameSnapshot::default()
    };
    assert!(after.pages.scroll.first().offset > 0);
    let shift = crate::shared::snapshot::shift(&before, &after).expect("a pure scroll");
    assert_eq!(shift.shifts()[0], after.pages.scroll.first().offset);
}

#[test]
fn the_open_dialog_keeps_every_lift_from_the_inline_wheel() {
    let mut page = PlannerPage::default();
    tap(&mut page, Action::TimeOpen.tag());
    let before = page.inline.index();
    let rect = layout(&page).rect(wheel::TAG).expect("a wheel");
    let m = wheel::metrics(rect);
    page.handle_event(
        GestureIntent::WheelEnd {
            id: 0,
            tag: wheel::TAG,
            y: i16::try_from(m.centre + i32::from(m.row_h)).unwrap(),
            at_ms: 20,
            rect,
        },
        &DeviceState::default(),
    );
    assert_eq!(page.inline.index(), before, "the card owns the lift");
}

#[test]
fn the_open_dialog_swallows_the_inline_wheel_step() {
    let mut page = PlannerPage::default();
    tap(&mut page, Action::TimeOpen.tag());
    let before = page.inline.index();
    let rect = layout(&page).rect(wheel::TAG).expect("a wheel");
    let m = wheel::metrics(rect);
    page.handle_event(
        GestureIntent::Wheel {
            id: 0,
            tag: wheel::TAG,
            column: 0,
            y: i16::try_from(m.centre + i32::from(m.row_h)).unwrap(),
            at_ms: 40,
            rect,
        },
        &DeviceState::default(),
    );
    assert_eq!(page.inline.index(), before, "the card owns the drag");
}

#[test]
fn closing_the_dialog_hands_the_wheel_back() {
    let mut page = PlannerPage::default();
    tap(&mut page, Action::TimeOpen.tag());
    tap(&mut page, picker::CANCEL);
    let area = page.scroll.area();
    let wheel = layout(&page).rect(wheel::TAG).expect("a wheel");
    let target = wheel.y + wheel.h / 2 - (area.rect.y + area.rect.h / 2);
    page.scroll.park(i16::try_from(target.max(0)).unwrap_or(0));
    let wheel = layout(&page).rect(wheel::TAG).expect("a wheel");
    let m = wheel::metrics(wheel);
    let x = u16::try_from(wheel.x + wheel.w / 2).unwrap();
    let start = u16::try_from(m.centre).unwrap();
    let end = u16::try_from(m.centre - i32::from(m.row_h)).unwrap();
    press_drag_swipe(&mut page, x, start, end);
    assert_eq!(page.inline.index(), 10, "the inline wheel turns again");
}

#[test]
fn an_ok_tap_commits_once() {
    let mut page = PlannerPage::default();
    tap(&mut page, Action::DateOpen.tag());
    tap(&mut page, picker::NEXT);
    let month = page.dialog.date().1;
    tap(&mut page, picker::OK);
    assert_eq!(page.date.month, month, "OK writes the month back");
    tap(&mut page, picker::OK);
    assert_eq!(page.date.month, month, "a second OK has nothing to write");
}

/// A tap on OK's own coordinates must commit, not just a synthesized `picker::OK` tag.
#[test]
fn a_tap_on_ok_by_its_coordinates_closes_the_dialog() {
    let mut page = PlannerPage::default();
    tap(&mut page, Action::DateOpen.tag());
    let ok = picker::frame(OVERLAY).ok;
    let x = u16::try_from(ok.x + ok.w / 2).unwrap();
    let y = u16::try_from(ok.y + ok.h / 2).unwrap();
    assert_eq!(
        page.dialog.hit(i32::from(x), i32::from(y)),
        Some(picker::Hit::Ok),
        "the dialog sees OK at its own pixels"
    );
    press_and_tap(&mut page, x, y);
    assert_eq!(
        page.dialog.open(),
        PickerOpen::None,
        "OK must close the dialog when its own pixels are tapped"
    );
}

/// The host's clock advances the box: a lift that started a glide keeps moving on `tick`.
#[test]
fn a_fling_advances_on_the_page_clock() {
    let mut page = PlannerPage::default();
    page.remeasure(&layout(&page));
    page.scroll.park(0);
    page.scroll.fling(0, 400);
    assert!(page.scroll.moving(), "the page is still gliding");
    page.tick(16);
    assert!(
        page.scroll.area().offset > 0,
        "the host's clock advances the glide"
    );
}
