//! The whole of what the device knows: one record per domain, plus the queries that read
//! across them.

use crate::demand::{DemandKey, EffectiveDemand};
use crate::drivers::input::SwipeDirection;
use crate::drivers::network::{LinkPhase, SetupHost};
use crate::shared::i18n::Lang;
use crate::shared::intent::{BusinessIntent, InputIntent, LightAction};
use crate::shared::route::{Navigator, PageId};
use crate::ui::ThemeId;

use super::{
    AudioState, Backed, Backlight, CertificateState, CivilTime, Clipboard, ClockWrite,
    DiagnosticsState, DisplayState, Glow, HttpState, LightState, LocalMediaState, LogConfig,
    MAX_LIGHTS, MotionState, NetworkState, Notice, NoticeKind, PcfConfig, PlaybackState,
    RecordingState, SensorSnapshot, ServerState, SntpServer, SntpSync, StatusBand, SurfaceRole,
    TouchState, UtcOffset,
};

/// The fixed facts a board knows about itself: the part, the build, and the heap it booted with.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DeviceFacts {
    pub chip: &'static str,
    pub firmware: &'static str,
    pub heap_total: usize,
}

/// One record per domain, each living in the module that owns its behaviour.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeviceState {
    pub device: DeviceFacts,
    pub backed: Backed,
    /// The stack of destinations, whether or not a panel draws them; read through [`Self::page`].
    pub nav: Navigator,
    /// The button's answer while the splash was up; the link hears it once as `SplashOver`.
    pub setup_requested: bool,
    /// So an outage says its piece once a boot.
    pub outage_announced: bool,
    pub lights: [LightState; MAX_LIGHTS],
    /// Independent of what the glass is showing.
    pub backlight: Backlight,
    pub glow: Glow,
    /// Not part of `backed`: presence and role answer different questions.
    pub surface_roles: [SurfaceRole; MAX_LIGHTS],
    /// Device display policy and runtime panel presence; logical screen 0 lives in topology.
    pub display: DisplayState,
    /// The news a lamp says instead of a page: a join, a missing link, a refusal.
    pub notice: Option<Notice>,
    /// A user lamp action outranks the link notice until the link next changes.
    pub lamp_override: bool,
    pub motion: MotionState,
    pub audio: AudioState,
    pub playback: PlaybackState,
    pub recording: RecordingState,
    /// The one local file being read or played, and its worker-reported phase.
    pub local_media: LocalMediaState,
    /// Whether the sensor is live: the local Camera page preview or a remote video stream.
    pub camera_active: bool,
    /// Written only by the link's own reports.
    pub network: NetworkState,
    pub http: HttpState,
    pub server: ServerState,
    /// The effective certificate anchor and extra names.
    pub certificate: CertificateState,
    /// Chip diagnostics and the coordinator load estimate, sampled at low rate.
    pub diagnostics: DiagnosticsState,
    /// Optional I²C sensors and the board's support for them.
    pub sensors: SensorSnapshot,
    /// Per-chip PCF8591 channel meanings, independent of periodic sensor snapshots.
    pub pcf_config: PcfConfig,
    /// System log flush interval, segment/total caps and retention.
    pub log_config: LogConfig,
    /// Fixed display offset from UTC; the RTC and all stored clocks stay UTC.
    pub timezone: UtcOffset,
    /// Last RTC write outcome reported by the sensor worker.
    pub clock_write: ClockWrite,
    /// Selected SNTP server, persisted by the network worker.
    pub sntp_server: SntpServer,
    /// Last manual SNTP sync result, separate from the RTC write result.
    pub sntp_sync: SntpSync,
    /// Footer timing: transient news and the wall clock.
    pub status: StatusBand,
    /// Seconds since boot, from the coordinator clock.
    pub uptime_secs: u32,
    /// The clock the governor last put the part at, in MHz; `0` until it reports.
    pub clock_mhz: u16,
    pub touch: TouchState,
    /// Intents the ring had no room for; folded in once per frame from the input worker's handle.
    pub dropped_intents: u32,
    /// User, page and web actions applied since boot; worker reports and session cleanup excluded.
    pub actions: u32,
    pub lang: Lang,
    pub theme: ThemeId,
    /// RAM only; never written to flash.
    pub clipboard: Clipboard,
}

impl DeviceState {
    pub fn page(&self) -> PageId {
        self.nav.current()
    }

    /// The RTC time converted to the configured local wall time.
    pub fn local_clock(&self) -> Option<CivilTime> {
        self.sensors
            .clock()
            .and_then(|utc| CivilTime::from_utc(utc, self.timezone))
    }

    /// Clamped to the installed array, so an out-of-range index lands on the last surface.
    pub fn light_index(instance: u8) -> u8 {
        instance.min((MAX_LIGHTS - 1) as u8)
    }

    pub fn light_intent(&self, op: &InputIntent, action: LightAction) -> Option<BusinessIntent> {
        let instance = Self::light_index(op.surface());
        self.lights[usize::from(instance)]
            .can(action)
            .then_some(BusinessIntent::Light { instance, action })
    }

    /// A diagonal has no axis, so it asks for nothing.
    pub fn light_swipe(
        &self,
        op: &InputIntent,
        direction: SwipeDirection,
    ) -> Option<BusinessIntent> {
        LightAction::from_swipe(direction).and_then(|action| self.light_intent(op, action))
    }

    /// Whether a physical panel is attached right now. Logical screen 0 exists regardless.
    pub fn has_panel(&self) -> bool {
        self.display.panel_present
    }

    pub fn has_lamp(&self) -> bool {
        self.surface_roles.contains(&SurfaceRole::Lamp)
    }

    pub fn link_notice(&self) -> Option<LightState> {
        if self.lamp_override || !self.has_lamp() || !self.backed.network {
            return None;
        }
        if let Some(notice) = self.notice {
            return Some(notice.light);
        }
        if self.network.link.mode.host() == Some(SetupHost::AccessPoint) {
            return Some(LightState::SETUP);
        }
        if self.network.link.phase == LinkPhase::Connecting && !self.network.link.saved {
            return Some(LightState::JOINING);
        }
        None
    }

    /// The lights as the device shows them, with a lamp carrying the link's news instead of
    /// its own state unless the user has taken control.
    pub fn shown_lights(&self) -> [LightState; MAX_LIGHTS] {
        let mut lights = self.lights;
        if let Some(status) = self.link_notice() {
            for (light, role) in lights.iter_mut().zip(self.surface_roles) {
                if role == SurfaceRole::Lamp {
                    *light = status;
                }
            }
        }
        lights
    }

    /// A user's explicit lamp action clears one-shot news and outranks the link's lamp notice.
    pub fn take_lamp_control(&mut self) {
        if self.has_lamp() {
            self.notice = None;
            self.lamp_override = true;
        }
    }

    /// The link moved, so its lamp notice takes the lamp back.
    pub fn release_lamp_control(&mut self) {
        self.lamp_override = false;
    }

    pub fn demand(&self, keys: &[DemandKey]) -> EffectiveDemand {
        self.page().demand(keys)
    }

    pub fn announce(&mut self, kind: NoticeKind) {
        if self.has_lamp() && self.backed.network {
            self.notice = Some(Notice::new(kind));
        }
    }

    /// Says the link is down once a boot: the landing and a failure report share the bit.
    pub fn note_outage_once(&mut self) -> bool {
        let first = !self.outage_announced;
        self.outage_announced = true;
        first
    }

    /// A build without the page model always lands on [`PageId::Headless`]. With pages, a boot
    /// page the build may not come up on, or the board cannot back or does not carry the role
    /// for, falls back to [`PageId::Input`]; physical panel presence is an output fact.
    pub fn landed_on(
        page: PageId,
        backed: Backed,
        roles: [SurfaceRole; MAX_LIGHTS],
        pages: bool,
    ) -> PageId {
        if !pages {
            return PageId::Headless;
        }
        if page == PageId::Headless {
            return PageId::Input;
        }
        if page.bootable() && page.is_available(backed, roles) {
            page
        } else {
            PageId::Input
        }
    }
}
