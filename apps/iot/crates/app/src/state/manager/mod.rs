//! The single owner of device state: the value, its demand, and the getters readers hold.
//! Nothing here moves a record; every write lives in [`write`].

use alloc::vec::Vec;

use crate::services::Services;
use crate::shared::i18n::Lang;
use crate::shared::model::{
    Backed, DeviceState, HttpState, MAX_LIGHTS, PlaybackState, SurfaceRole,
};
use crate::shared::route::{Navigator, PageId};
use iot_core::demand::{DemandKey, EffectiveDemand, Override};
use iot_core::ui::ThemeId;

mod write;

/// Everything one boot decides, before the manager exists. One record rather than a chain of
/// setters: every field is known when written, so the boot page is clamped and the demand
/// derived exactly once. `..Boot::default()` covers what a test does not care about.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Boot {
    /// Which parts the board wired, and what the motion part declares.
    pub backed: Backed,
    /// Kept apart from the wiring on purpose: which keys a board claims is a property of the
    /// part it wired, not only of whether it wired one.
    pub demand_keys: Vec<DemandKey>,
    pub surface_roles: [SurfaceRole; MAX_LIGHTS],
    /// The page to land on after the splash; a page the board cannot back falls back to
    /// [`PageId::Input`], or [`PageId::Headless`] on a board with no panel.
    pub boot_page: PageId,
    /// The words the panel prints.
    pub lang: Lang,
    pub theme: ThemeId,
    /// What the build pins beyond the page's claim.
    pub overrides: Override,
}

/// Single owner of device state.
#[cfg_attr(test, derive(Clone))]
pub struct DeviceManager {
    pub(super) state: DeviceState,
    pub(super) services: Services,
    pub(super) demand: DemandPolicy,
    /// The geometry of the last frame the panel published, for the input that answers it.
    pub(super) layout: iot_core::ui::Layout,
}

impl DeviceManager {
    /// A device with nothing wired: the state a bare page test starts from.
    pub fn new() -> Self {
        Self::boot(Boot::default())
    }

    /// The one constructor a board uses. Everything it lands on is in `boot`, so the boot
    /// page is clamped once and pushed under the splash, with no call order to get wrong.
    pub fn boot(boot: Boot) -> Self {
        let backed = boot.backed;
        let screen = boot.surface_roles.contains(&SurfaceRole::Screen);
        // Without page views the only destination left is the headless one.
        let boot_page = if Services::PAGES {
            boot.boot_page
        } else {
            PageId::Headless
        };
        let mut nav = Navigator::new(DeviceState::landed_on(boot_page, backed, screen));
        nav.push(PageId::Splash, backed);
        #[cfg(any(feature = "localpage", test))]
        let http = HttpState::seeded();
        #[cfg(not(any(feature = "localpage", test)))]
        let http = HttpState::default();
        let state = DeviceState {
            backed,
            nav,
            surface_roles: boot.surface_roles,
            lang: boot.lang,
            theme: boot.theme,
            http,
            ..DeviceState::default()
        };
        let mut services = Services::default();
        services.enter(state.page());
        Self {
            demand: DemandPolicy::boot(&state, boot.demand_keys, boot.overrides),
            state,
            services,
            layout: iot_core::ui::Layout::default(),
        }
    }

    /// The page this device lands on once the splash is over: the root of the stack.
    pub fn boot_page(&self) -> PageId {
        self.state.nav.root()
    }

    /// Borrowed, not copied: the coordinator reads it several times per pass.
    pub fn state_ref(&self) -> &DeviceState {
        &self.state
    }

    /// The service instances: the render loop publishes their view, and the tests walk them.
    pub fn services(&self) -> &Services {
        &self.services
    }

    /// Folds the intent ring's running drop count into the snapshot the panel draws. Read once
    /// per frame, so the count moves with the frame it belongs to.
    pub fn observe_dropped(&mut self, count: u32) {
        self.state.dropped_intents = count;
    }

    /// One frame of the current page's own clock: a scroll glide, a bounce on its way home.
    pub fn tick_pages(&mut self, step_ms: u16) {
        self.services.tick(self.state.page(), step_ms);
    }

    /// Reads the scroll box back from the frame the painter just laid out, so the next
    /// declaration measures the content the page actually has.
    pub fn remeasure(&mut self, layout: &iot_core::ui::Layout) {
        self.services.remeasure(self.state.page(), layout);
    }

    /// What the device is committed to: the page's proposal with the build override applied.
    pub fn demand(&self) -> &EffectiveDemand {
        self.demand.current()
    }

    pub(super) fn settle_demand(&mut self) {
        self.demand.settle(&self.state);
    }

    /// Playback state, read by the render loop to draw the Speaker page and to decide
    /// whether a play it just applied has to reach the driver.
    pub fn playback_state(&self) -> PlaybackState {
        self.state.playback
    }

    pub fn notice_active(&self) -> bool {
        self.state.notice.is_some()
    }
}

impl Default for DeviceManager {
    fn default() -> Self {
        Self::new()
    }
}

/// The page's claim with the build override applied, kept while the page it was derived from
/// is still the current one. The page is the whole key: `DeviceState::demand` reads nothing
/// else, so a write that cannot have moved it leaves the held table alone.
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

    /// A derivation from the held keys, for tests that pin the cache to it.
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
