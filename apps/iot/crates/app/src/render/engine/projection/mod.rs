//! State → the values a renderer draws from.

use crate::shared::model::{Breath, DeviceState, GlowScope, LightState, MAX_LIGHTS};
use crate::shared::route::PageId;
use crate::shared::snapshot::{
    BreathSnapshot, FrameSnapshot, LightSnapshot, PageSnapshot, TouchSnapshot,
};
use core::ptr::addr_of_mut;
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
            effect: 0,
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
            effect: 0,
            breath: BreathSnapshot::default(),
        },
        LightState::Breath(Breath {
            effect,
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
            effect: effect.code(),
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

/// Writes the projected frame directly into `dst`, which must be valid for one
/// [`FrameSnapshot`] and uninitialised or overwritable. The paint path fills a boxed baseline
/// through this so the whole snapshot never passes through the stack.
///
/// # Safety
///
/// `dst` must be aligned and valid for writes of a whole [`FrameSnapshot`], and must not
/// alias `state`, `pages`, or `demand`.
pub(super) unsafe fn frame_snapshot_into(
    dst: *mut FrameSnapshot,
    state: &DeviceState,
    pages: &PageSnapshot,
    demand: &EffectiveDemand,
) {
    // SAFETY: the caller guarantees `dst` is valid for a full write and does not alias the
    // inputs; every field is written exactly once before the caller reads it.
    unsafe {
        let p = dst;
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
        addr_of_mut!((*p).device).write(state.device);
        addr_of_mut!((*p).demand).write(*demand);
        addr_of_mut!((*p).touch).write(TouchSnapshot {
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
        });
        addr_of_mut!((*p).lights).write(state.shown_lights().map(light_snapshot));
        addr_of_mut!((*p).glass_breath).write(page_glow);
        addr_of_mut!((*p).backlight).write(state.backlight);
        addr_of_mut!((*p).glow).write(state.glow);
        addr_of_mut!((*p).page).write(state.page());
        addr_of_mut!((*p).ground).write(None);
        addr_of_mut!((*p).screen_width).write(iot_core::ui::panel::PANEL_COLUMNS as u16);
        addr_of_mut!((*p).screen_height).write(iot_core::ui::panel::PANEL_ROWS as u16);
        addr_of_mut!((*p).fps).write(0);
        addr_of_mut!((*p).fps_source).write(iot_core::drivers::surface::FpsSource::Panel);
        addr_of_mut!((*p).debug).write(false);
        addr_of_mut!((*p).backed).write(state.backed);
        addr_of_mut!((*p).surface_roles).write(state.surface_roles);
        addr_of_mut!((*p).lang).write(state.lang);
        addr_of_mut!((*p).theme).write(theme);
        addr_of_mut!((*p).steady).write(state.page().steady());
        addr_of_mut!((*p).link).write(state.network.link);
        addr_of_mut!((*p).mac).write(state.network.mac);
        addr_of_mut!((*p).aps).write(state.network.aps);
        addr_of_mut!((*p).http).write(state.http);
        addr_of_mut!((*p).server).write(state.server);
        addr_of_mut!((*p).log_config).write(state.log_config);
        addr_of_mut!((*p).certificate).write(state.certificate);
        addr_of_mut!((*p).diagnostics).write(state.diagnostics);
        addr_of_mut!((*p).sensors).write(state.sensors);
        addr_of_mut!((*p).pcf_config).write(state.pcf_config);
        addr_of_mut!((*p).timezone).write(state.timezone);
        addr_of_mut!((*p).clock_write).write(state.clock_write);
        addr_of_mut!((*p).sntp_server).write(state.sntp_server);
        addr_of_mut!((*p).sntp_sync).write(state.sntp_sync);
        addr_of_mut!((*p).clock_mhz).write(state.clock_mhz);
        addr_of_mut!((*p).uptime_secs).write(state.uptime_secs);
        addr_of_mut!((*p).actions).write(state.actions);
        addr_of_mut!((*p).dropped_intents).write(state.dropped_intents);
        addr_of_mut!((*p).recording).write(state.recording_snapshot());
        addr_of_mut!((*p).local_media).write(state.local_media);
        core::ptr::copy_nonoverlapping(pages, addr_of_mut!((*p).pages), 1);
        addr_of_mut!((*p).camera).write(iot_core::drivers::camera::CameraSnapshot::STARTING);
        addr_of_mut!((*p).motion).write(state.motion.sample);
        addr_of_mut!((*p).motion_counts).write(state.motion.counts);
        addr_of_mut!((*p).motion_caps).write(state.backed.motion_caps());
        addr_of_mut!((*p).audio).write(state.audio_snapshot());
        addr_of_mut!((*p).playback).write(state.playback_snapshot());
        addr_of_mut!((*p).status).write(state.status_snapshot());
        addr_of_mut!((*p).clipboard).write(state.clipboard);
    }
}

#[cfg(test)]
pub(super) fn frame_snapshot(
    state: &DeviceState,
    pages: &PageSnapshot,
    demand: &EffectiveDemand,
) -> FrameSnapshot {
    let mut out = core::mem::MaybeUninit::<FrameSnapshot>::uninit();
    // SAFETY: the uninitialised slot is written completely by `frame_snapshot_into`.
    unsafe {
        frame_snapshot_into(out.as_mut_ptr(), state, pages, demand);
        out.assume_init()
    }
}

#[cfg(test)]
mod tests;
