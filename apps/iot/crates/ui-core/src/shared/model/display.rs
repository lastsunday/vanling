//! Display output policy and runtime panel presence.

use crate::demand::Mode;

/// Where a logical screen's raster goes. `Sync` feeds the attached local panel and any remote
/// views; `RemoteOnly` keeps the local panel dark while remote views continue. RAM only.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DisplayPolicy {
    #[default]
    Sync,
    RemoteOnly,
}

impl DisplayPolicy {
    /// Whether the local panel sink may receive frames under this policy.
    pub const fn local_enabled(self) -> bool {
        matches!(self, Self::Sync)
    }

    pub const fn code(self) -> u8 {
        match self {
            Self::Sync => 0,
            Self::RemoteOnly => 1,
        }
    }

    pub const fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::Sync),
            1 => Some(Self::RemoteOnly),
            _ => None,
        }
    }
}

/// Runtime display state for logical screen 0: the device policy and whether a physical panel
/// is attached right now. Detaching a panel never removes the logical screen.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DisplayState {
    pub policy: DisplayPolicy,
    pub panel_present: bool,
}

/// Which sinks one logical screen drives on this pass.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DisplayOutputs {
    /// The attached physical panel takes backlight and frame transfers.
    pub panel: bool,
    /// Remote views take snapshots and captured pixels.
    pub remote: bool,
}

impl DisplayOutputs {
    pub const fn any(self) -> bool {
        self.panel || self.remote
    }
}

impl DisplayState {
    /// Resolves the two output sinks from policy, panel presence, local display demand and
    /// whether any remote consumer wants this screen.
    pub const fn outputs(self, local_demand: Mode, remote_demand: bool) -> DisplayOutputs {
        let panel =
            self.panel_present && self.policy.local_enabled() && local_demand.is_collecting();
        DisplayOutputs {
            panel,
            remote: remote_demand,
        }
    }

    /// Demand for rasterising into the frame buffer. A live panel follows the page's display
    /// claim; remote consumers keep the raster collecting even when the panel is dark or gone.
    pub const fn raster_mode(self, local_demand: Mode, remote_demand: bool) -> Mode {
        if self.panel_present && self.policy.local_enabled() {
            if local_demand.is_collecting() {
                local_demand
            } else if remote_demand {
                Mode::Continuous
            } else {
                Mode::Off
            }
        } else if remote_demand {
            Mode::Continuous
        } else {
            Mode::Off
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_feeds_both_sinks_and_remote_only_keeps_the_panel_dark() {
        let sync = DisplayState {
            policy: DisplayPolicy::Sync,
            panel_present: true,
        };
        assert_eq!(
            sync.outputs(Mode::Continuous, true),
            DisplayOutputs {
                panel: true,
                remote: true
            }
        );
        let remote_only = DisplayState {
            policy: DisplayPolicy::RemoteOnly,
            panel_present: true,
        };
        assert_eq!(
            remote_only.outputs(Mode::Continuous, true),
            DisplayOutputs {
                panel: false,
                remote: true
            }
        );
        assert_eq!(
            remote_only.outputs(Mode::Continuous, false),
            DisplayOutputs::default()
        );
        assert_eq!(remote_only.raster_mode(Mode::Off, true), Mode::Continuous);
        assert_eq!(remote_only.raster_mode(Mode::Off, false), Mode::Off);
    }

    #[test]
    fn a_detached_panel_still_serves_remote_views_and_costs_nothing_alone() {
        let detached = DisplayState {
            policy: DisplayPolicy::Sync,
            panel_present: false,
        };
        assert_eq!(
            detached.outputs(Mode::Continuous, true),
            DisplayOutputs {
                panel: false,
                remote: true
            }
        );
        assert!(!detached.outputs(Mode::Continuous, false).any());
        assert_eq!(detached.raster_mode(Mode::Off, true), Mode::Continuous);
        assert_eq!(detached.raster_mode(Mode::Continuous, false), Mode::Off);
    }

    #[test]
    fn policy_codes_round_trip_and_default_is_sync() {
        for policy in [DisplayPolicy::Sync, DisplayPolicy::RemoteOnly] {
            assert_eq!(DisplayPolicy::from_code(policy.code()), Some(policy));
        }
        assert_eq!(DisplayPolicy::from_code(9), None);
        assert_eq!(DisplayState::default().policy, DisplayPolicy::Sync);
    }
}
