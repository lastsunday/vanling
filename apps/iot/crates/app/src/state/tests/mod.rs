use self::support::page_input::*;
use self::support::*;
use crate::shared::intent::Layer;
use crate::shared::intent::*;
use iot_core::demand::DemandKey;
use iot_core::drivers::input::FingerLast;
use iot_core::drivers::motion::{MotionCapabilities, MotionCounts, MotionSample};
use iot_core::drivers::network::{
    AccessPoint, ApList, Credentials, JoinRequest, LinkPhase, LinkStatus, NetworkError, Ssid,
};
use iot_core::light::Rgb;

mod boot;
mod business;
mod demand;
mod light;
mod model;
mod motion;
mod navigate;
mod pages;
mod reachable;
mod separation;
mod status;
pub(crate) mod support;
mod tallies;
mod touch;
mod trackers;
mod translate;
mod write;
