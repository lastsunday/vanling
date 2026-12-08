//! Four frames of a spinner; the page advances the phase.

use iot_core::ui::{NodeId, Style, Ui, Widget};

const FRAMES: [&[u8]; 4] = [b"|", b"/", b"-", b"\\"];

/// The frame `phase` names, for a page that draws its own spinner.
pub const fn frame(phase: u8) -> &'static [u8] {
    FRAMES[(phase % FRAMES.len() as u8) as usize]
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Spinner {
    phase: u8,
}

impl Spinner {
    pub const fn new(phase: u8) -> Self {
        Self { phase }
    }
}

impl Widget for Spinner {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        ui.text(frame(self.phase), Style::new().nowrap())
    }
}
