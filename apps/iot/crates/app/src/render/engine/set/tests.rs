use super::*;
use crate::render::{Appearance, LightAppearance};
use crate::state::{DeviceManager, LightState, SurfaceRole};
use alloc::rc::Rc;
use core::cell::RefCell;
use iot_core::demand::EffectiveDemand;

struct Recorder {
    topics: [Topic; 1],
    seen: Rc<RefCell<Vec<LightAppearance>>>,
}

impl Renderer for Recorder {
    fn topics(&self) -> &[Topic] {
        &self.topics
    }

    fn on_appearance(&mut self, appearance: Appearance<'_>, _now_ms: u32) -> Drive {
        if let Appearance::Surface { light, .. } = appearance {
            self.seen.borrow_mut().push(light);
        }
        Drive::Idle
    }

    fn step(&mut self, _now_ms: u32) -> Drive {
        Drive::Idle
    }
}

fn state() -> DeviceState {
    let mut state = DeviceManager::new().state();
    state.surface_roles[0] = SurfaceRole::Lamp;
    state.lights[0] = LightState::boot();
    state
}

struct TwoTopics {
    steps: Rc<RefCell<u32>>,
}

impl Renderer for TwoTopics {
    fn topics(&self) -> &[Topic] {
        &[Topic::Frame, Topic::Surface(0)]
    }

    fn on_appearance(&mut self, appearance: Appearance<'_>, _now_ms: u32) -> Drive {
        match appearance {
            Appearance::Frame(_) => Drive::TimeDriven,
            _ => Drive::Idle,
        }
    }

    fn step(&mut self, _now_ms: u32) -> Drive {
        *self.steps.borrow_mut() += 1;
        Drive::Idle
    }
}

#[test]
fn a_later_appearance_does_not_erase_an_earlier_one_asking_for_time() {
    let state = state();
    let demand = EffectiveDemand::default();
    let mut renderers = RenderSet::new();
    let steps = Rc::new(RefCell::new(0));
    renderers.register(
        Box::new(TwoTopics {
            steps: Rc::clone(&steps),
        }),
        0,
    );

    renderers.tick(&state, &PageSnapshot::default(), &demand, 0);

    assert_eq!(
        *steps.borrow(),
        1,
        "the frame asked for time, and the surface behind it answered idle"
    );
}

#[test]
fn a_renderer_registered_after_the_first_diff_catches_up() {
    let state = state();
    let demand = EffectiveDemand::default();
    let mut renderers = RenderSet::new();
    renderers.tick(&state, &PageSnapshot::default(), &demand, 0);

    let seen = Rc::new(RefCell::new(Vec::new()));
    renderers.register(
        Box::new(Recorder {
            topics: [Topic::Surface(0)],
            seen: Rc::clone(&seen),
        }),
        100,
    );

    assert!(
        !seen.borrow().is_empty(),
        "a late renderer was left showing nothing until the state next moved"
    );
}
