use super::*;
use super::{LightingService, period_at, set};
use crate::services::testkit;
use crate::services::{LocalPage, Service};
use crate::shared::intent::LightingIntent;
use crate::shared::intent::{BusinessIntent, GlowConfig, InputIntent};
use crate::shared::model::EFFECTS;
use crate::shared::route::PageId;
use iot_core::drivers::input::{GestureEvent, InputEvent};
use iot_core::ui::font::Metrics;
use iot_core::ui::typeset;
use iot_ui_core::shared::pages::lighting::page::*;

fn layout(page: &LightingPage) -> Layout {
    testkit::layout(page, PageId::Lighting)
}

/// One event through the scroll host, then the business intent it answered with.
fn send(
    page: &mut LightingPage,
    state: &mut DeviceState,
    event: GestureEvent,
) -> Option<BusinessIntent> {
    let layout = layout(page);
    page.remeasure(&layout);
    let op = InputIntent {
        source: 0,
        event: InputEvent::Gesture(event),
    };
    let intent = page.on_input(&op, state, &layout);
    if let Some(intent) = &intent {
        LightingService::default().apply(intent, state);
    }
    intent
}

fn press(x: u16, y: u16) -> GestureEvent {
    GestureEvent::Press { id: 0, x, y }
}

fn drag(x: u16, y: u16) -> GestureEvent {
    GestureEvent::Drag {
        id: 0,
        x,
        y,
        at_ms: 10,
    }
}

fn tap(x: u16, y: u16) -> GestureEvent {
    GestureEvent::Tap {
        id: 0,
        x,
        y,
        held_ms: 10,
        at_ms: 20,
    }
}

/// Scrolls until `tag` sits in the middle of the viewport.
fn center_on(page: &mut LightingPage, tag: u16) {
    let area = page.scroll.areas()[0];
    let rect = layout(page).rect(tag).expect("the control was laid out");
    let content_y = rect.y + i32::from(area.offset);
    let target = (content_y - (area.rect.y + area.rect.h / 2)).clamp(0, i32::from(area.max()));
    page.scroll.park(i16::try_from(target).unwrap_or(i16::MAX));
}

#[test]
fn the_pattern_strip_switches_the_glass_style() {
    let mut state = DeviceState::default();
    for pattern in EFFECTS {
        set(pattern_control(pattern), 0, &mut state);
        assert_eq!(state.glow.breath.pattern, pattern);
    }
}

#[test]
fn every_effect_has_one_cell_in_exactly_one_row() {
    for pattern in EFFECTS {
        let lit = PATTERN_ROWS
            .into_iter()
            .filter(|&row| pattern_cell(pattern, row) < row.len() as u8)
            .count();
        assert_eq!(lit, 1, "{pattern:?}");
    }
    assert_eq!(PATTERN_ROWS.len() * PATTERN_ROWS[0].len(), EFFECTS.len());
}

#[test]
fn every_pattern_label_fits_its_cell() {
    let metrics = Metrics::at(Metrics::ROOT as u16);
    let cell = (CONTENT_W / PATTERN_ROWS[0].len() as i16) as usize;
    for lang in Lang::ALL {
        for pattern in EFFECTS {
            let label = pattern_msg(pattern).bytes(*lang);
            assert!(
                typeset::max_content(label, metrics) <= cell,
                "{pattern:?} {lang:?} label overflows its cell"
            );
        }
    }
}

#[test]
fn glow_can_be_white_and_black() {
    let mut state = DeviceState::default();
    set(LightingControl::Saturation, 0, &mut state);
    assert_eq!(state.glow.breath.saturation, 0);
    set(LightingControl::Peak, 0, &mut state);
    assert_eq!(state.glow.breath.max_value, 0);
    assert_eq!(state.glow.breath.min_value, 0);
}

#[test]
fn a_glow_configuration_keeps_saturation_when_omitted() {
    let mut service = LightingService::default();
    let mut state = DeviceState::default();
    let original = state.glow.breath.saturation;
    let (_, _) = service.apply(
        &BusinessIntent::Lighting(LightingIntent::Configure(GlowConfig {
            scope: GlowScope::Everywhere,
            pattern: GlowPattern::Steady,
            period_ms: 1_000,
            hue: 42,
            saturation: None,
            peak: 128,
        })),
        &mut state,
    );
    assert_eq!(state.glow.breath.saturation, original);
    assert_eq!(state.glow.breath.hue, 42);
    assert_eq!(state.glow.breath.max_value, 128);
}

#[test]
fn a_steady_glow_ignores_the_period_slider() {
    let mut state = DeviceState::default();
    set(LightingControl::PatternSteady, 0, &mut state);
    let period = state.glow.breath.period_ms;
    set(LightingControl::Period, 0, &mut state);
    assert_eq!(state.glow.breath.period_ms, period);

    set(LightingControl::PatternBreath, 0, &mut state);
    set(LightingControl::Period, 0, &mut state);
    assert_eq!(state.glow.breath.period_ms, GlassBreath::FASTEST_MS);
}

#[test]
fn a_tap_through_the_scroll_host_changes_the_scope() {
    let mut page = LightingPage::default();
    let mut state = DeviceState::default();
    let rect = layout(&page)
        .rect(LightingControl::All.tag())
        .expect("the scope cell was laid out");
    let (x, y) = ((rect.x + rect.w / 2) as u16, (rect.y + rect.h / 2) as u16);
    send(&mut page, &mut state, press(x, y));
    send(&mut page, &mut state, tap(x, y));
    assert_eq!(state.glow.scope, GlowScope::Everywhere);
}

#[test]
fn a_drag_through_the_scroll_host_moves_the_period_slider() {
    let mut page = LightingPage::default();
    let mut state = DeviceState::default();
    let tag = LightingControl::Period.tag();
    center_on(&mut page, tag);
    let rect = layout(&page).rect(tag).expect("the slider was laid out");
    let y = (rect.y + rect.h / 2) as u16;
    let start = (rect.x + 10) as u16;
    let end = (rect.right() - 1) as u16;

    send(&mut page, &mut state, press(start, y));
    send(&mut page, &mut state, drag(end, y));
    assert_eq!(state.glow.breath.period_ms, GlassBreath::SLOWEST_MS);

    // The recogniser reports a lift at the press point; it must not undo the slide.
    send(&mut page, &mut state, tap(start, y));
    assert_eq!(state.glow.breath.period_ms, GlassBreath::SLOWEST_MS);
}

#[test]
fn a_scroll_started_on_a_slider_scrolls_without_moving_it() {
    let mut page = LightingPage::default();
    let mut state = DeviceState::default();
    let tag = LightingControl::Period.tag();
    center_on(&mut page, tag);
    let before = state.glow.breath.period_ms;
    let offset = page.scroll.areas()[0].offset;
    let rect = layout(&page).rect(tag).expect("the slider was laid out");
    let x = (rect.x + rect.w / 2) as u16;
    let y = (rect.y + rect.h / 2) as u16;

    send(&mut page, &mut state, press(x, y));
    send(&mut page, &mut state, drag(x, y.saturating_sub(20)));

    assert!(page.scroll.areas()[0].offset > offset, "the drag scrolled");
    assert_eq!(
        state.glow.breath.period_ms, before,
        "a vertical scroll must not move the slider it started on"
    );
}

#[test]
fn a_scroll_started_on_a_pattern_cell_does_not_pick_that_pattern() {
    let mut page = LightingPage::default();
    let mut state = DeviceState::default();
    let rect = layout(&page)
        .rect(LightingControl::PatternSos.tag())
        .expect("the pattern cell was laid out");
    let (x, y) = ((rect.x + rect.w / 2) as u16, (rect.y + rect.h / 2) as u16);

    send(&mut page, &mut state, press(x, y));
    send(&mut page, &mut state, drag(x, y.saturating_sub(20)));
    assert!(page.scroll.areas()[0].offset > 0, "the drag scrolled");
    send(&mut page, &mut state, tap(x, y));
    assert_eq!(
        state.glow.breath.pattern,
        GlowPattern::Breath,
        "the lift that ended a scroll is not a tap"
    );
}

#[test]
fn a_press_on_no_control_drops_the_last_hold() {
    let mut body = LightingBody::default();
    body.grip.press(0, LightingControl::Period.tag());
    let op = InputIntent {
        source: 0,
        event: InputEvent::Gesture(press(1, 1)),
    };
    assert_eq!(
        body.on_input(&op, &DeviceState::default(), &Layout::EMPTY),
        None
    );
    assert!(body.grip.held(0).is_none());
}

#[test]
fn every_slider_row_ends_at_the_scroller_edge() {
    let page = LightingPage::default();
    let layout = layout(&page);
    let area = page.scroll.areas()[0].rect;
    assert_eq!(area.w, i32::from(CONTENT_W));
    for control in [
        LightingControl::Period,
        LightingControl::Hue,
        LightingControl::Saturation,
        LightingControl::Peak,
        LightingControl::Backlight,
    ] {
        let rect = layout.rect(control.tag()).expect("the slider was laid out");
        assert_eq!(rect.w, i32::from(SLIDER_W));
        assert_eq!(
            rect.right() + i32::from(GAP + VALUE_W),
            area.right(),
            "{control:?} runs past the scroller"
        );
    }
}

#[test]
fn the_widest_period_value_fits_its_slot() {
    let metrics = Metrics::at(Metrics::ROOT as u16);
    let value = number(period_at(100), b"MS");
    assert!(metrics.measure(value.as_ref()) <= usize::try_from(VALUE_W).unwrap());
}
