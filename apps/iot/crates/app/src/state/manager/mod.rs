//! The single owner of device state: the value, its demand, and the getters readers hold.
//! Nothing here moves a record; every write lives in [`write`].

use alloc::vec::Vec;

use crate::services::Services;
use crate::shared::i18n::Lang;
use crate::shared::model::{
    Backed, DeviceFacts, DeviceState, DisplayState, HttpState, MAX_LIGHTS, PlaybackState,
    ServerState, SurfaceRole,
};
use crate::shared::route::{Navigator, PageId};
use iot_core::demand::{DemandKey, EffectiveDemand, Override};
use iot_core::diagnostics::ChipDiagnostics;
use iot_core::ui::{Layout, ThemeId, Topology};
use iot_core::web::DeviceKey;

mod write;

/// One record rather than a chain of setters, so the boot page is clamped and the demand
/// derived once. `..Boot::default()` covers what a test does not care about.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Boot {
    pub device: DeviceFacts,
    pub backed: Backed,
    /// Which keys a board claims is a property of the part it wired, not of whether it wired one.
    pub demand_keys: Vec<DemandKey>,
    pub surface_roles: [SurfaceRole; MAX_LIGHTS],
    /// A page the board cannot back falls back to [`PageId::Input`], or [`PageId::Headless`]
    /// without page views.
    pub boot_page: PageId,
    pub lang: Lang,
    pub theme: ThemeId,
    pub overrides: Override,
    pub key: Option<DeviceKey>,
    pub timezone: crate::shared::model::UtcOffset,
    pub sntp_server: crate::shared::model::SntpServer,
    pub pcf_config: crate::shared::model::PcfConfig,
    pub log_config: crate::shared::model::LogConfig,
}

#[cfg_attr(test, derive(Clone))]
pub struct DeviceManager {
    pub(super) state: DeviceState,
    pub(super) services: Services,
    pub(super) demand: DemandPolicy,
    /// The last frame's geometry, for the input that answers it.
    pub(super) layout: Layout,
    /// Screen topology and per-screen generations: the authority remote projections read.
    pub(super) topology: Topology,
}

impl DeviceManager {
    pub fn new() -> Self {
        Self::boot(Boot::default())
    }

    /// The one constructor a board uses: the boot page is clamped once and pushed under the
    /// splash.
    pub fn boot(boot: Boot) -> Self {
        let backed = boot.backed;
        let panel = boot.surface_roles.contains(&SurfaceRole::Screen);
        // Without page views the only destination left is the headless one.
        let boot_page = if Services::PAGES {
            boot.boot_page
        } else {
            PageId::Headless
        };
        let mut nav = Navigator::new(DeviceState::landed_on(
            boot_page,
            backed,
            boot.surface_roles,
            Services::PAGES,
        ));
        nav.push(PageId::Splash, backed, boot.surface_roles);
        #[cfg(any(feature = "page-model", test))]
        let http = HttpState::seeded();
        #[cfg(not(any(feature = "page-model", test)))]
        let http = HttpState::default();
        let state = DeviceState {
            device: boot.device,
            backed,
            nav,
            surface_roles: boot.surface_roles,
            display: DisplayState {
                panel_present: panel,
                ..DisplayState::default()
            },
            lang: boot.lang,
            theme: boot.theme,
            http,
            server: ServerState {
                key: boot.key,
                tls: cfg!(feature = "tls"),
                ..Default::default()
            },
            timezone: boot.timezone,
            sntp_server: boot.sntp_server,
            pcf_config: boot.pcf_config,
            log_config: boot.log_config,
            ..DeviceState::default()
        };
        let mut services = Services::default();
        services.enter(state.page());
        if state.page() == PageId::System && state.backed.files {
            services.files_request_reload();
        }
        Self {
            demand: DemandPolicy::boot(&state, boot.demand_keys, boot.overrides),
            state,
            services,
            layout: Layout::default(),
            topology: Topology::new(),
        }
    }

    pub fn boot_page(&self) -> PageId {
        self.state.nav.root()
    }

    /// Borrowed, not copied: the coordinator reads it several times per pass.
    pub fn state_ref(&self) -> &DeviceState {
        &self.state
    }

    pub fn services(&self) -> &Services {
        &self.services
    }

    #[cfg(all(test, feature = "localpage"))]
    pub(crate) fn services_mut(&mut self) -> &mut Services {
        &mut self.services
    }

    pub fn topology(&self) -> &Topology {
        &self.topology
    }

    pub fn topology_mut(&mut self) -> &mut Topology {
        &mut self.topology
    }

    /// Runtime panel attach/detach report. Logical screen 0 and all remote views stay valid,
    /// so the topology generation does not move.
    pub fn set_panel_present(&mut self, present: bool) {
        self.state.display.panel_present = present;
    }

    /// Read once per frame, so the count moves with the frame it belongs to.
    pub fn observe_dropped(&mut self, count: u32) {
        self.state.dropped_intents = count;
    }

    pub fn tick_pages(&mut self, step_ms: u16) {
        self.services.tick(self.state.page(), step_ms);
    }

    /// So the next declaration measures the content the page actually has.
    pub fn remeasure(&mut self, layout: &Layout) {
        self.services.remeasure(self.state.page(), layout);
    }

    pub fn demand(&self) -> &EffectiveDemand {
        self.demand.current()
    }

    pub(super) fn settle_demand(&mut self) {
        self.demand.settle(&self.state);
    }

    /// Tells a play just applied from one already sent to the driver.
    pub fn playback_state(&self) -> PlaybackState {
        self.state.playback
    }

    pub fn observe_playback_peaks(
        &mut self,
        peaks: [u8; iot_core::drivers::mixer::PLAYBACK_PEAK_COLUMNS],
        now_ms: u32,
    ) {
        self.state.playback.observe_peaks(peaks);
        self.state.status.note_speaker(now_ms);
    }

    pub fn clear_playback_peaks(&mut self) {
        self.state
            .playback
            .observe_peaks([0; iot_core::drivers::mixer::PLAYBACK_PEAK_COLUMNS]);
        self.state.status.clear_speaker();
    }

    pub fn observe_camera(&mut self, active: bool) {
        self.state.camera_active = active;
    }

    pub fn notice_active(&self) -> bool {
        self.state.notice.is_some()
    }

    /// The footer's next timed change, if it has one.
    pub fn status_wake_ms(&self, now_ms: u32) -> Option<u32> {
        self.state.status.next_wake_ms(now_ms)
    }

    /// The governor's answer for the page, written only when it moves.
    pub fn note_clock(&mut self, mhz: u16) {
        if self.state.clock_mhz != mhz {
            self.state.clock_mhz = mhz;
        }
    }

    /// A fresh chip diagnostics sample; an unchanged value writes nothing.
    pub fn observe_diagnostics(&mut self, diagnostics: ChipDiagnostics) {
        if self.state.diagnostics.chip != diagnostics {
            self.state.diagnostics.chip = diagnostics;
        }
    }

    /// The coordinator loop's latest one-second busy estimate.
    pub fn observe_cpu_load(&mut self, percent: u8) {
        if self.state.diagnostics.cpu_load != Some(percent) {
            self.state.diagnostics.cpu_load = Some(percent);
        }
    }
}

impl Default for DeviceManager {
    fn default() -> Self {
        Self::new()
    }
}

/// Kept while its page is current: `DeviceState::demand` reads nothing else, so a write that
/// cannot have moved it leaves the held table alone.
#[cfg_attr(test, derive(Clone))]
pub(super) struct DemandPolicy {
    keys: Vec<DemandKey>,
    overrides: Override,
    current: EffectiveDemand,
    page: PageId,
}

impl DemandPolicy {
    fn boot(state: &DeviceState, keys: Vec<DemandKey>, overrides: Override) -> Self {
        Self {
            current: Self::propose(state, &keys, &overrides),
            page: state.page(),
            keys,
            overrides,
        }
    }

    #[cfg(all(test, feature = "localpage"))]
    pub(super) fn fresh(&self, state: &DeviceState) -> EffectiveDemand {
        Self::propose(state, &self.keys, &self.overrides)
    }

    fn propose(state: &DeviceState, keys: &[DemandKey], overrides: &Override) -> EffectiveDemand {
        let mut demand = state.demand(keys);
        overrides.clone().apply(&mut demand);
        demand
    }

    pub(super) fn settle(&mut self, state: &DeviceState) {
        if self.page == state.page() {
            return;
        }
        self.current = Self::propose(state, &self.keys, &self.overrides);
        self.page = state.page();
    }

    pub(super) fn current(&self) -> &EffectiveDemand {
        &self.current
    }
}
