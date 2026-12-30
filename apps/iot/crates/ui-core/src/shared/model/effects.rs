//! What a service asked the rest of the device for, applied by the manager once that service's
//! record has settled — a service never reaches into another's state. The command that leaves the
//! core is not here: [`Service::apply`](crate::services::Service::apply) returns it beside these.

use crate::drivers::input::ClickPattern;
use crate::drivers::playback::Sound;

use super::NoticeKind;
use super::status::LinkMark;
use super::time::TimeOfDay;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Effects {
    pub sound: Option<Sound>,
    pub notice: Option<NoticeKind>,
    /// The button's click policy: the settings service names it, the manager installs it.
    pub clicks: Option<(ClickPattern, u16)>,
    pub link_notice: Option<LinkMark>,
    pub wall_time: Option<TimeOfDay>,
    /// Worker report for the RTC write the panel last asked for.
    pub clock_write: Option<super::ClockWrite>,
}

impl Effects {
    /// Nothing to ask the device for.
    pub const NONE: Self = Self {
        sound: None,
        notice: None,
        clicks: None,
        link_notice: None,
        wall_time: None,
        clock_write: None,
    };
}
