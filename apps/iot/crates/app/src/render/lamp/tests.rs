use super::*;
use crate::render::light_appearance;
use crate::shared::snapshot::FrameSnapshot;
use crate::state::LightState;
use alloc::rc::Rc;
use core::cell::RefCell;
use iot_core::light::Rgb;

struct LampState {
    writes: u32,
    color: Rgb,
}

struct FakeLamp(Rc<RefCell<LampState>>);

impl FakeLamp {
    fn new() -> Self {
        Self(Rc::new(RefCell::new(LampState {
            writes: 0,
            color: Rgb(0, 0, 0),
        })))
    }

    fn handle(&self) -> Rc<RefCell<LampState>> {
        Rc::clone(&self.0)
    }
}

impl RgbLight for FakeLamp {
    fn set_rgb(&mut self, color: Rgb) {
        let mut lamp = self.0.borrow_mut();
        lamp.writes += 1;
        lamp.color = color;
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
