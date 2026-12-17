//! The lamp's renderer: a colour, and nothing a screen would add on top of it.

use alloc::boxed::Box;

use crate::render::engine::ColorOutput;
use crate::render::{Appearance, Drive, LightAppearance, Renderer, Topic};
use iot_core::demand::Mode;
use iot_core::drivers::surface::RgbLight;

pub struct LampRenderer {
    instance: u8,
    light: Box<dyn RgbLight>,
    topics: [Topic; 3],
    color: ColorOutput,
    declared: Option<LightAppearance>,
    /// The page wants a still light: the declared colour is held where the page found it.
    steady: bool,
}

impl LampRenderer {
    pub fn new(instance: u8, light: Box<dyn RgbLight>) -> Self {
        Self {
            instance,
            light,
            topics: [Topic::Surface(instance), Topic::Demand, Topic::Frame],
            color: ColorOutput::new(),
            declared: None,
            steady: false,
        }
    }

    fn present(&mut self, now_ms: u32) {
        let Some(declared) = self.declared else {
            return;
        };
        // A lamp has no repaint throttle of its own: any colour difference is worth writing.
        let now_ms = if self.steady { 0 } else { now_ms };
        self.color.show(&mut *self.light, 0, declared, now_ms);
    }
}

impl Renderer for LampRenderer {
    fn topics(&self) -> &[Topic] {
        &self.topics
    }

    fn on_appearance(&mut self, appearance: Appearance<'_>, now_ms: u32) -> Drive {
        match appearance {
            Appearance::Demand(mode) => {
                self.color.set_demand(mode);
                if mode == Mode::Off {
                    self.color.stop_breath();
                }
                self.color.drive()
            }
            Appearance::Surface { instance, light } => {
                debug_assert_eq!(instance, self.instance);
                self.declared = Some(light);
                self.present(now_ms);
                if self.steady {
                    Drive::Idle
                } else {
                    self.color.drive()
                }
            }
            Appearance::Frame(frame) => {
                self.steady = frame.steady;
                self.present(now_ms);
                if self.steady {
                    Drive::Idle
                } else {
                    self.color.drive()
                }
            }
        }
    }

    fn step(&mut self, now_ms: u32) -> Drive {
        if self.steady {
            return Drive::Idle;
        }
        match self.color.step(&mut *self.light, 0, now_ms) {
            Some(_) => Drive::TimeDriven,
            None => Drive::Idle,
        }
    }
}

#[cfg(test)]
mod tests;
