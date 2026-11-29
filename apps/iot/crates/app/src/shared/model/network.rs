//! The link: the phase the radio reports, the scan list it published, and the one-shot news
//! it owes. What the page is in the middle of drafting is [`NetworkView`](super::NetworkView)'s,
//! not this record's; this one is written by the worker's reports and read by everyone else.

use crate::shared::intent::LinkIntent;
use iot_core::drivers::network::{
    AccessPoint, ApList, LinkPhase, LinkStatus, NetworkMode, SetupHost,
};
use iot_core::drivers::playback::Sound;

use super::NoticeKind;
use super::effects::Effects;

/// What the radio has told the device, and nothing the page is doing with it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NetworkState {
    /// The link: the phase, the access point and the address the network task last saw.
    pub link: LinkStatus,
    /// The board's own address, as the network task reported it at boot: `None` until then,
    /// and for good with no radio.
    pub mac: Option<[u8; 6]>,
    /// The ranked scan list the network task last published; `None` means nothing has
    /// scanned.
    pub aps: Option<ApList>,
}

impl NetworkState {
    /// The link's intents, matched here rather than in the manager: the group is this
    /// domain's, so a new variant cannot be left unanswered without this file failing to
    /// build. What the rest of the device must do about it comes back as [`Effects`].
    /// `outage_announced` is the device's announcement bit, not this record's: the landing
    /// writes it too, so it belongs to whoever holds the device state.
    pub(crate) fn apply(&mut self, intent: LinkIntent, outage_announced: &mut bool) -> Effects {
        match intent {
            LinkIntent::Status(status) => self.report(status, outage_announced),
            LinkIntent::Mac(mac) => {
                self.mac = Some(mac);
                Effects::default()
            }
            LinkIntent::Scan => Effects::default(),
        }
    }

    /// Fold one status report in and say what it is worth hearing: the first of two rings
    /// wins, because a ring over a sounding one is a drop.
    fn report(&mut self, status: LinkStatus, outage_announced: &mut bool) -> Effects {
        let sound = if status.mode.is_setup() && !self.link.mode.is_setup() {
            Some(Sound::Rise)
        } else if status.phase == LinkPhase::Connected && self.link.phase != LinkPhase::Connected {
            Some(Sound::Tap)
        } else if matches!(status.phase, LinkPhase::Failed(_)) && self.link.phase != status.phase {
            Some(Sound::Error)
        } else {
            None
        };
        let notice =
            if status.phase == LinkPhase::Connected && self.link.phase != LinkPhase::Connected {
                *outage_announced = false;
                Some(NoticeKind::Joined)
            } else {
                match status.phase {
                    LinkPhase::Failed(kind)
                        if self.link.phase != status.phase && !*outage_announced =>
                    {
                        *outage_announced = true;
                        Some(NoticeKind::for_failure(kind))
                    }
                    _ => None,
                }
            };
        self.link = status;
        Effects {
            sound,
            notice,
            ..Effects::default()
        }
    }

    pub(crate) fn set_scan(&mut self, list: ApList) {
        self.aps = Some(list);
    }

    /// The position of the row in the published list, if it is in it.
    pub(crate) fn index_of(&self, ap: AccessPoint) -> Option<usize> {
        let list = self.aps?;
        list.iter().position(|row| row.is_same_network(&ap))
    }

    /// Whether the row at `index` is one this device has saved.
    pub(crate) fn is_saved(&self, index: usize) -> bool {
        self.aps.is_some_and(|list| list.is_saved(index))
    }

    pub(crate) fn len(&self) -> usize {
        self.aps.map_or(0, |list| list.len())
    }

    pub(crate) fn setup_host(&self) -> Option<SetupHost> {
        match self.link.mode {
            NetworkMode::Setup { host, .. } => Some(host),
            NetworkMode::Browsing => Some(SetupHost::Panel),
            NetworkMode::Link => None,
        }
    }
}
