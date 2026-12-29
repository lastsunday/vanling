//! The RGB page: one lamp surface's own light, driven without the screen glow.

use super::*;
use crate::services::light::LightService;
use crate::services::{LocalPage, Service, descriptor};
use crate::shared::intent::{BusinessIntent, InputIntent, LightAction};
use crate::shared::model::{DeviceState, GlowPattern, LightState, MAX_LIGHTS, SurfaceRole};
use crate::shared::route::PageId;
use crate::shared::snapshot::{BreathSnapshot, FrameSnapshot, LightSnapshot};
use crate::shared::surface::{finish, headless};
use iot_core::drivers::input::{GestureEvent, InputEvent};
use iot_core::ui::Layout;
use iot_ui_core::shared::pages::rgb::page::*;

fn lamp_state() -> DeviceState {
    let mut state = DeviceState::default();
    state.surface_roles = [SurfaceRole::Lamp, SurfaceRole::Absent];
    state.lights = [LightState::Off, LightState::Off];
    state
}

fn light_snapshot(light: LightState) -> LightSnapshot {
    match light {
        LightState::Off => LightSnapshot {
            mode: 0,
            ..LightSnapshot::default()
        },
        LightState::Solid {
            hue,
            saturation,
            brightness,
        } => LightSnapshot {
            mode: 1,
            brightness,
            hue,
            saturation,
            ..LightSnapshot::default()
        },
        LightState::Breath(breath) => LightSnapshot {
            mode: 2,
            brightness: breath.max_brightness,
            hue: if breath.group_len > 0 {
                breath.group[0]
            } else {
                breath.hue
            },
            saturation: breath.saturation,
            effect: breath.effect.code(),
            breath: BreathSnapshot {
                period_ms: breath.period_ms.try_into().unwrap_or(u16::MAX),
                hue_period_ms: breath.hue_period_ms.try_into().unwrap_or(u16::MAX),
                hue_span: breath.hue_span,
                group_len: breath.group_len,
                min_brightness: breath.min_brightness,
                max_brightness: breath.max_brightness,
            },
        },
    }
}

fn layout(page: &RgbPage, state: &DeviceState) -> Layout {
    let mut snapshot = FrameSnapshot {
        page: PageId::Rgb,
        surface_roles: state.surface_roles,
        ..FrameSnapshot::default()
    };
    for (slot, light) in snapshot.lights.iter_mut().zip(state.shown_lights()) {
        *slot = light_snapshot(light);
    }
    page.publish(&mut snapshot.pages);
    snapshot.pages.scroll = page.frame();
    let mut ui = headless();
    descriptor(PageId::Rgb).view()(&snapshot, &mut ui);
    finish(&mut ui);
    let mut layout = ui.geometry();
    layout.set_page(PageId::Rgb.code());
    layout
}

/// One event through the scroll host, then the light action it answered with.
fn send(
    page: &mut RgbPage,
    state: &mut DeviceState,
    event: GestureEvent,
) -> Option<BusinessIntent> {
    let layout = layout(page, state);
    page.remeasure(&layout);
    let op = InputIntent {
        source: 0,
        event: InputEvent::Gesture(event),
    };
    let intent = page.on_input(&op, state, &layout);
    if let Some(intent) = &intent {
        LightService::default().apply(intent, state);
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
fn center_on(page: &mut RgbPage, state: &DeviceState, tag: u16) {
    let initial = layout(page, state);
    page.remeasure(&initial);
    let area = page.scroll.areas()[0];
    let rect = layout(page, state)
        .rect(tag)
        .expect("the control was laid out");
    let content_y = rect.y + i32::from(area.offset);
    let target = (content_y - (area.rect.y + area.rect.h / 2)).clamp(0, i32::from(area.max()));
    page.scroll.park(i16::try_from(target).unwrap_or(i16::MAX));
}

fn tap_control(page: &mut RgbPage, state: &mut DeviceState, instance: u8, control: LampControl) {
    let rect = layout(page, state)
        .rect(tag(instance, control))
        .expect("the control was laid out");
    let (x, y) = ((rect.x + rect.w / 2) as u16, (rect.y + rect.h / 2) as u16);
    send(page, state, press(x, y));
    send(page, state, tap(x, y));
}

#[test]
fn a_lamp_edit_goes_through_the_light_service_without_touching_the_glass() {
    let mut state = lamp_state();
    let glow = state.glow;
    let mut page = RgbPage::default();

    tap_control(&mut page, &mut state, 0, LampControl::Solid);

    assert_eq!(
        state.lights[0],
        LightState::Solid {
            hue: 0,
            saturation: 255,
            brightness: LightState::SOLID_DEFAULT_BRIGHTNESS,
        }
    );
    assert_eq!(state.lights[1], LightState::Off);
    assert_eq!(state.glow, glow, "the screen glow is a separate surface");
    assert!(state.lamp_override, "a user lamp action takes the lamp");
}

#[test]
fn only_lamp_slots_are_drawn() {
    let mut state = DeviceState::default();
    state.surface_roles = [SurfaceRole::Screen, SurfaceRole::Lamp];
    state.lights = [LightState::Off, LightState::Off];
    let page = RgbPage::default();
    let layout = layout(&page, &state);

    assert!(layout.rect(tag(0, LampControl::Solid)).is_none());
    assert!(layout.rect(tag(1, LampControl::Solid)).is_some());
}

#[test]
fn a_lamp_can_enter_breathing_and_pick_an_effect() {
    let mut state = lamp_state();
    let mut page = RgbPage::default();

    tap_control(&mut page, &mut state, 0, LampControl::Breath);
    let LightState::Breath(breath) = state.lights[0] else {
        panic!("expected breathing, got {:?}", state.lights[0]);
    };
    assert_eq!(breath.effect, GlowPattern::Aurora);
    assert_eq!(breath.max_brightness, LightState::DEFAULT_MAX_BRIGHTNESS);

    tap_control(&mut page, &mut state, 0, LampControl::PatternCandle);
    let LightState::Breath(breath) = state.lights[0] else {
        panic!("expected breathing, got {:?}", state.lights[0]);
    };
    assert_eq!(breath.effect, GlowPattern::Candle);
    assert_eq!(breath.max_brightness, LightState::DEFAULT_MAX_BRIGHTNESS);
    assert_eq!(breath.saturation, LightState::DEFAULT_SATURATION);
}

#[test]
fn the_steady_pattern_turns_a_breathing_lamp_solid() {
    let mut state = lamp_state();
    state.lights[0] = LightState::boot();
    let mut page = RgbPage::default();

    tap_control(&mut page, &mut state, 0, LampControl::PatternSteady);

    assert!(matches!(
        state.lights[0],
        LightState::Solid { brightness, .. } if brightness == LightState::DEFAULT_MAX_BRIGHTNESS
    ));
}

#[test]
fn a_drag_on_the_brightness_slider_sets_the_level_and_the_lift_keeps_it() {
    let mut state = lamp_state();
    state.lights[0] = LightState::Solid {
        hue: 120,
        saturation: 200,
        brightness: 77,
    };
    let mut page = RgbPage::default();
    let control = tag(0, LampControl::Brightness);
    center_on(&mut page, &state, control);
    let rect = layout(&page, &state)
        .rect(control)
        .expect("the slider was laid out");
    let y = (rect.y + rect.h / 2) as u16;
    let start = (rect.x + 10) as u16;
    let end = (rect.right() - 1) as u16;

    send(&mut page, &mut state, press(start, y));
    send(&mut page, &mut state, drag(end, y));
    let level = state.lights[0];
    assert!(matches!(
        level,
        LightState::Solid { hue: 120, saturation: 200, brightness } if brightness == 255
    ));

    send(&mut page, &mut state, tap(start, y));
    assert_eq!(state.lights[0], level, "the lift must not undo the slide");
}

#[test]
fn a_scroll_started_on_a_slider_scrolls_without_moving_it() {
    let mut state = lamp_state();
    state.lights[0] = LightState::Solid {
        hue: 120,
        saturation: 200,
        brightness: 77,
    };
    let mut page = RgbPage::default();
    let control = tag(0, LampControl::Brightness);
    center_on(&mut page, &state, control);
    let before = state.lights[0];
    let offset = page.scroll.areas()[0].offset;
    let rect = layout(&page, &state)
        .rect(control)
        .expect("the slider was laid out");
    let x = (rect.x + rect.w / 2) as u16;
    let y = (rect.y + rect.h / 2) as u16;

    send(&mut page, &mut state, press(x, y));
    send(&mut page, &mut state, drag(x, y.saturating_sub(20)));

    assert!(page.scroll.areas()[0].offset > offset, "the drag scrolled");
    assert_eq!(
        state.lights[0], before,
        "a vertical scroll must not move the slider it started on"
    );
}

#[test]
fn disabled_sliders_ask_for_nothing() {
    let mut state = lamp_state();
    let mut page = RgbPage::default();
    let control = tag(0, LampControl::Period);
    center_on(&mut page, &state, control);
    let rect = layout(&page, &state)
        .rect(control)
        .expect("the period slider was laid out");
    let (x, y) = ((rect.x + rect.w / 2) as u16, (rect.y + rect.h / 2) as u16);

    assert_eq!(send(&mut page, &mut state, press(x, y)), None);
    assert_eq!(send(&mut page, &mut state, tap(x, y)), None);
    assert_eq!(state.lights[0], LightState::Off);
}

#[test]
fn the_period_slider_only_moves_a_breathing_lamp() {
    let mut state = lamp_state();
    state.lights[0] = LightState::boot();
    let mut page = RgbPage::default();
    let control = tag(0, LampControl::Period);
    center_on(&mut page, &state, control);
    let rect = layout(&page, &state)
        .rect(control)
        .expect("the period slider was laid out");
    let y = (rect.y + rect.h / 2) as u16;
    let start = (rect.x + 10) as u16;
    let end = (rect.right() - 1) as u16;

    send(&mut page, &mut state, press(start, y));
    send(&mut page, &mut state, drag(end, y));

    let LightState::Breath(breath) = state.lights[0] else {
        panic!("expected breathing, got {:?}", state.lights[0]);
    };
    assert_eq!(breath.period_ms, 5_000);
}

#[test]
fn the_page_ignores_a_lamp_slot_that_is_not_a_lamp() {
    let mut state = lamp_state();
    state.surface_roles = [SurfaceRole::Absent, SurfaceRole::Absent];
    let mut page = RgbPage::default();
    let layout = layout(&page, &state);
    assert_eq!(layout.rect(LAMP_TAG_STRIDE + LampControl::Off as u16), None);
    assert_eq!(
        page.on_input(
            &InputIntent {
                source: 0,
                event: InputEvent::Gesture(tap(1, 1)),
            },
            &state,
            &layout
        ),
        None
    );
}

#[test]
fn every_action_builds_a_configure_with_the_held_slot() {
    let mut state = lamp_state();
    state.surface_roles = [SurfaceRole::Lamp, SurfaceRole::Lamp];
    state.lights = [LightState::Off, LightState::Off];
    let mut page = RgbPage::default();
    let control = tag(1, LampControl::Solid);
    center_on(&mut page, &state, control);
    let rect = layout(&page, &state)
        .rect(control)
        .expect("the second lamp was laid out");
    let (x, y) = ((rect.x + rect.w / 2) as u16, (rect.y + rect.h / 2) as u16);
    send(&mut page, &mut state, press(x, y));
    let intent = send(&mut page, &mut state, tap(x, y));
    assert!(matches!(
        intent,
        Some(BusinessIntent::Light {
            instance: 1,
            action: LightAction::Configure(_),
        })
    ));
    assert_eq!(state.lights[0], LightState::Off);
    assert!(matches!(state.lights[1], LightState::Solid { .. }));
    assert_eq!(MAX_LIGHTS, 2);
}
