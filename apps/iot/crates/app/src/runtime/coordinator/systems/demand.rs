//! The demand the page declares, into the slot the input worker and the feed interrupt read.

use crate::runtime::system::System;
use crate::runtime::workers::Input;
use crate::state::DeviceManager;
use iot_core::demand::{Claim, DemandKey, Mode, Priority};
use iot_core::drivers::media;

pub(crate) struct DemandSystem<'a> {
    input: Input<'a>,
}

impl<'a> DemandSystem<'a> {
    pub(crate) fn new(input: Input<'a>) -> Self {
        Self { input }
    }
}

impl System for DemandSystem<'_> {
    fn tick(&mut self, manager: &mut DeviceManager, _now_ms: u32) {
        let mut demand = *manager.demand();
        // A call records no matter which page the panel shows; the Audio page's own demand
        // only covers its own recording.
        if media::wanted() & (media::WANT_MIC | media::WANT_RECORDING) != 0
            && !demand.claim(DemandKey::AUDIO).mode.is_collecting()
        {
            demand.set(
                DemandKey::AUDIO,
                Claim::new(Mode::Continuous, 0, Priority::Primary),
            );
        }
        self.input.publish(&demand);
    }
}
