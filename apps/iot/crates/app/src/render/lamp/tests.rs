use super::*;
use crate::render::light_appearance;
use crate::shared::snapshot::FrameSnapshot;
use crate::state::LightState;
use alloc::rc::Rc;
use core::cell::RefCell;
use iot_core::light::Rgb;

struct LampState {
    attempts: u32,
    writes: u32,
    failures_remaining: u32,
    color: Rgb,
}

struct FakeLamp(Rc<RefCell<LampState>>);

impl FakeLamp {
    fn new() -> Self {
        Self(Rc::new(RefCell::new(LampState {
            attempts: 0,
            writes: 0,
            failures_remaining: 0,
            color: Rgb(0, 0, 0),
        })))
    }

    fn handle(&self) -> Rc<RefCell<LampState>> {
        Rc::clone(&self.0)
    }
}

impl RgbLight for FakeLamp {
    fn set_rgb(&mut self, color: Rgb) -> bool {
        let mut lamp = self.0.borrow_mut();
        lamp.attempts += 1;
        if lamp.failures_remaining > 0 {
            lamp.failures_remaining -= 1;
            return false;
        }
        lamp.writes += 1;
        lamp.color = color;
        true
    }
}

fn gate(mode: Mode) -> Appearance<'static> {
    Appearance::Demand(mode)
}

fn breathing() -> Appearance<'static> {
    Appearance::Surface {
        instance: 0,
        light: light_appearance(LightState::boot()),
    }
}

fn color(color: Rgb) -> Appearance<'static> {
    Appearance::Surface {
        instance: 0,
        light: LightAppearance::Color(color),
    }
}

fn renderer() -> (LampRenderer, Rc<RefCell<LampState>>) {
    let lamp = FakeLamp::new();
    let state = lamp.handle();
    (LampRenderer::new(0, Box::new(lamp)), state)
}

#[test]
fn a_breathing_lamp_keeps_stepping() {
    let (mut r, lamp) = renderer();
    assert_eq!(r.on_appearance(gate(Mode::Continuous), 0), Drive::Idle);
    assert_eq!(r.on_appearance(breathing(), 0), Drive::TimeDriven);
    assert_eq!(lamp.borrow().writes, 1);
    assert_eq!(r.step(1_000), Drive::TimeDriven);
    assert_eq!(
        lamp.borrow().writes,
        2,
        "each step writes the frame it invented"
    );
}

#[test]
fn a_steady_frame_stops_the_breath() {
    let (mut r, lamp) = renderer();
    r.on_appearance(gate(Mode::Continuous), 0);
    let frame = FrameSnapshot {
        steady: true,
        ..Default::default()
    };
    r.on_appearance(Appearance::Frame(&frame), 0);
    assert_eq!(r.on_appearance(breathing(), 0), Drive::Idle);
    let writes = lamp.borrow().writes;
    assert_eq!(r.step(1_000), Drive::Idle);
    assert_eq!(
        lamp.borrow().writes,
        writes,
        "a held light is not rewritten"
    );
}

#[test]
fn a_solid_lamp_writes_the_colour_once() {
    let (mut r, lamp) = renderer();
    assert_eq!(r.on_appearance(color(Rgb(10, 20, 30)), 0), Drive::Idle);
    assert_eq!(lamp.borrow().color, Rgb(10, 20, 30));
    assert_eq!(r.on_appearance(color(Rgb(10, 20, 30)), 100), Drive::Idle);
    assert_eq!(lamp.borrow().writes, 1, "the same colour is not rewritten");
}

#[test]
fn a_failed_write_retries_until_the_lamp_takes_it() {
    let (mut r, lamp) = renderer();
    lamp.borrow_mut().failures_remaining = 2;
    let off = Appearance::Surface {
        instance: 0,
        light: LightAppearance::Off,
    };
    assert_eq!(r.on_appearance(off, 0), Drive::TimeDriven);
    assert_eq!(lamp.borrow().writes, 0, "the first attempt failed");
    assert_eq!(
        r.step(20),
        Drive::TimeDriven,
        "a second attempt also failed"
    );
    assert_eq!(r.step(40), Drive::Idle);
    assert_eq!(lamp.borrow().attempts, 3);
    assert_eq!(lamp.borrow().writes, 1);
    assert_eq!(lamp.borrow().color, Rgb(0, 0, 0));
    assert_eq!(r.step(60), Drive::Idle);
    assert_eq!(
        lamp.borrow().writes,
        1,
        "after success the colour is deduped again"
    );
}

#[test]
fn a_failed_steady_write_still_retries() {
    let (mut r, lamp) = renderer();
    let frame = FrameSnapshot {
        steady: true,
        ..Default::default()
    };
    r.on_appearance(Appearance::Frame(&frame), 0);
    lamp.borrow_mut().failures_remaining = 1;
    let off = Appearance::Surface {
        instance: 0,
        light: LightAppearance::Off,
    };
    assert_eq!(r.on_appearance(off, 0), Drive::TimeDriven);
    assert_eq!(r.step(20), Drive::Idle);
    assert_eq!(lamp.borrow().writes, 1);
    assert_eq!(lamp.borrow().color, Rgb(0, 0, 0));
}

#[test]
fn an_off_lamp_writes_black_once() {
    let (mut r, lamp) = renderer();
    let off = Appearance::Surface {
        instance: 0,
        light: LightAppearance::Off,
    };
    assert_eq!(r.on_appearance(off, 0), Drive::Idle);
    assert_eq!(lamp.borrow().color, Rgb(0, 0, 0));
    r.on_appearance(off, 100);
    assert_eq!(lamp.borrow().writes, 1);
}

#[test]
fn a_lamp_under_a_dark_display_writes_nothing() {
    let (mut r, lamp) = renderer();
    r.on_appearance(gate(Mode::Off), 0);
    assert_eq!(r.on_appearance(color(Rgb(255, 0, 0)), 0), Drive::Idle);
    assert_eq!(
        lamp.borrow().writes,
        0,
        "the gate belongs to the display demand"
    );
}

#[test]
fn a_lamp_does_not_ground_itself_for_a_page() {
    let (mut r, lamp) = renderer();
    r.on_appearance(color(Rgb(10, 20, 30)), 0);
    r.on_appearance(gate(Mode::Continuous), 0);
    assert_eq!(
        lamp.borrow().color,
        Rgb(10, 20, 30),
        "the network page is black on a screen, not on an LED"
    );
}
