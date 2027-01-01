//! The demand the page declares, into the slot the input worker and the feed interrupt read.

use crate::runtime::system::System;
use crate::runtime::workers::Input;
use crate::shared::model::AudioPhase;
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
        // only covers its own recording, so local recording keeps the capture alive off-page.
        let local_recording = manager.state_ref().audio.phase == AudioPhase::Recording;
        if (media::wanted() & (media::WANT_MIC | media::WANT_RECORDING) != 0 || local_recording)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::coordinator::systems::test_support::{MediaBits, media_lock};
    use crate::runtime::workers::{CaptureWindow, SharedDemand};
    use crate::state::{Backed, Boot};
    use core::cell::Cell;
    use iot_core::demand::EffectiveDemand;

    fn collecting(to: &SharedDemand) -> bool {
        to.lock(|current| current.get().claim(DemandKey::AUDIO).mode.is_collecting())
    }

    #[test]
    fn local_recording_and_media_capture_boost_audio_demand_off_the_audio_page() {
        let _media = media_lock();
        let bits = MediaBits::grant(0);
        let mut manager = DeviceManager::boot(Boot {
            backed: Backed {
                files: false,
                audio: true,
                ..Backed::NONE
            },
            boot_page: crate::shared::route::PageId::Audio,
            ..Default::default()
        });
        let to = SharedDemand::new(Cell::new(EffectiveDemand::default()));
        let from = CaptureWindow::new();
        let mut system = DemandSystem::new(Input::new(&to, &from));
        system.tick(&mut manager, 0);
        assert!(
            !collecting(&to),
            "showing the Audio page must not open the microphone"
        );

        manager.state_mut().audio.phase = AudioPhase::Recording;
        system.tick(&mut manager, 1);
        assert!(
            collecting(&to),
            "local recording kept the capture alive off-page"
        );
        assert_eq!(
            to.lock(|current| current.get().claim(DemandKey::AUDIO).mode),
            Mode::Continuous
        );

        manager.state_mut().audio.phase = AudioPhase::Idle;
        system.tick(&mut manager, 2);
        assert!(
            !collecting(&to),
            "stopping local recording released the boost"
        );

        drop(bits);
        let _bits = MediaBits::grant(media::WANT_MIC);
        system.tick(&mut manager, 3);
        assert!(
            collecting(&to),
            "a browser microphone call still boosts capture"
        );
    }
}
