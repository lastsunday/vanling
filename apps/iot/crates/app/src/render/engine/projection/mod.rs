//! State → the values a renderer draws from.

use crate::shared::model::{Breath, DeviceState, GlowScope, LightState, MAX_LIGHTS};
use crate::shared::route::PageId;
use crate::shared::snapshot::{
    BreathSnapshot, FrameSnapshot, LightSnapshot, PageSnapshot, TouchSnapshot,
};
use iot_core::demand::EffectiveDemand;
use iot_core::light::{MODE_BREATH, MODE_OFF, MODE_SOLID, hsv_to_rgb, scale_brightness};
use iot_core::ui::ThemeId;

use super::appearance::LightAppearance;

/// The lights as the device shows them: a lamp carries the link's news instead of its own
/// state unless the user has taken control.
pub(super) fn status_lights(state: &DeviceState) -> [LightState; MAX_LIGHTS] {
    state.shown_lights()
}

pub fn light_appearance(state: LightState) -> LightAppearance {
    match state {
        LightState::Off => LightAppearance::Off,
        LightState::Solid {
            hue,
            saturation,
            brightness,
        } => LightAppearance::Color(scale_brightness(
            hsv_to_rgb(hue, saturation, 255),
            brightness,
        )),
        LightState::Breath(breath) => LightAppearance::Breathing(breath),
    }
}

fn light_snapshot(state: LightState) -> LightSnapshot {
    match state {
        LightState::Off => LightSnapshot {
            mode: MODE_OFF,
            brightness: 0,
            hue: 0,
            saturation: 0,
            breath: BreathSnapshot::default(),
        },
        LightState::Solid {
            hue,
            saturation,
            brightness,
        } => LightSnapshot {
            mode: MODE_SOLID,
            brightness,
            hue,
            saturation,
            breath: BreathSnapshot::default(),
        },
        LightState::Breath(Breath {
            effect: _,
            period_ms,
            hue_period_ms,
            hue_span,
            min_brightness,
            max_brightness,
            saturation,
            hue,
            group,
            group_len,
        }) => LightSnapshot {
            mode: MODE_BREATH,
            brightness: max_brightness,
            hue: if group_len > 0 { group[0] } else { hue },
            saturation,
            breath: BreathSnapshot {
                period_ms: period_ms.try_into().unwrap_or(u16::MAX),
                hue_period_ms: hue_period_ms.try_into().unwrap_or(u16::MAX),
                hue_span,
                group_len,
                min_brightness,
                max_brightness,
            },
        },
    }
}

pub(super) fn frame_snapshot(
    state: &DeviceState,
    pages: PageSnapshot,
    demand: &EffectiveDemand,
) -> FrameSnapshot {
    // The scope decides where the page's breath may reach; no other page carries one.
    let page_glow = match state.glow.scope {
        GlowScope::Off => None,
        GlowScope::Page if state.page() != PageId::Lighting => None,
        GlowScope::Page | GlowScope::Everywhere => Some(state.glow.breath),
    };
    // A breath owns the glass; the dark palette keeps the page readable over it.
    let theme = if state.page() == PageId::Lighting || page_glow.is_some() {
        ThemeId::Dark
    } else {
        state.theme
    };
    FrameSnapshot {
        device: state.device,
        demand: *demand,
        touch: TouchSnapshot {
            taps: state.touch.view.tap_count,
            presses: state.touch.view.press_count,
            long_presses: state.touch.view.long_press_count,
            ghost: state.touch.view.ghost_count,
            swipes: state.touch.view.swipe_count,
            last_swipe_dir: state.touch.view.last_swipe.map_or(0, |(dir, _)| dir.code()),
            last_swipe_dist: state.touch.view.last_swipe.map_or(0, |(_, dist)| dist),
            last_gesture_origin: state.touch.view.last_gesture_origin,
            last_gesture_end: state.touch.view.last_gesture_end,
            chip_gesture_id: state.touch.view.chip_gesture_id,
            points: state.touch.points.map(|p| p.map(|l| (l.x, l.y))),
            live_dir: state.touch.live_dir,
            two_finger_runs: state.touch.two_finger_runs,
            frames: state.touch.frames,
            finger: state.touch.view.finger,
            held_ms: state.touch.view.held_ms,
        },
        lights: state.shown_lights().map(light_snapshot),
        glass_breath: page_glow,
        backlight: state.backlight,
        glow: state.glow,
        page: state.page(),
        ground: None,
        screen_width: iot_core::ui::panel::PANEL_COLUMNS as u16,
        screen_height: iot_core::ui::panel::PANEL_ROWS as u16,
        fps: 0,
        debug: false,
        backed: state.backed,
        lang: state.lang,
        theme,
        steady: state.page().steady(),
        link: state.network.link,
        mac: state.network.mac,
        aps: state.network.aps,
        http: state.http,
        server: state.server,
        certificate: state.certificate,
        diagnostics: state.diagnostics,
        clock_mhz: state.clock_mhz,
        uptime_secs: state.uptime_secs,
        actions: state.actions,
        dropped_intents: state.dropped_intents,
        recording: state.recording_snapshot(),
        pages,
        camera: iot_core::drivers::camera::CameraSnapshot::STARTING,
        motion: state.motion.sample,
        motion_counts: state.motion.counts,
        motion_caps: state.backed.motion_caps(),
        audio: state.audio_snapshot(),
        playback: state.playback_snapshot(),
        status: state.status_snapshot(),
        clipboard: state.clipboard,
    }
}

#[cfg(test)]
mod tests;
