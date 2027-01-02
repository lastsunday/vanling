//! The pages as vocabulary: each route row declares a page's name, what it needs from the board,
//! its demand claims, whether it can be booted on, and how long it lives. [`PageId::ALL`] is the
//! button's order, and [`Navigator`] walks it (`nav`).

mod nav;

pub use self::nav::{MAX_DEPTH, Navigator};

pub const SPLASH_MS: u64 = 1_500;

use crate::demand::{Claim, DemandKey, DemandKind, EffectiveDemand, Mode, Priority};
use crate::drivers::board::Backed;
use crate::shared::model::{MAX_LIGHTS, SurfaceRole};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PageId {
    Menu,
    #[default]
    Input,
    Attitude,
    Audio,
    Speaker,
    Camera,
    Network,
    Http,
    Server,
    /// The transient the boot lands through, never on: it has a timeout and is not bootable.
    Splash,
    Env,
    Clock,
    System,
    /// The TF card's files: browse, play, rename, delete and create folders.
    Files,
    /// Local MJPEG playback on the panel.
    Video,
    Text,
    Widgets,
    Advanced,
    Feedback,
    Extended,
    Chart,
    Data,
    Planner,
    Records,
    List,
    Scroll,
    /// The lighting demo: the one page that lets a breath reach the pixels, and edits it.
    Lighting,
    /// The RGB lamps, separate from the screen glow.
    Rgb,
    /// The board with no panel: the button and the lamp are the whole interface. Never in
    /// [`Self::ALL`], so no other page navigates to it.
    Headless,
}

impl PageId {
    /// A still reading holds the light and backlight where it found them.
    pub const fn steady(self) -> bool {
        matches!(self, Self::Text)
    }
}

struct Route {
    path: &'static str,
    /// What the board must wire for this page to be reachable at all.
    needs: fn(Backed) -> bool,
    /// The surface role the page edits, when it is not a pure view.
    role: Option<SurfaceRole>,
    claim: fn(DemandKind) -> Claim,
    bootable: bool,
    timeout_ms: Option<u64>,
}

const MOTION_BACKGROUND: Claim = Claim::new(Mode::Continuous, 0, Priority::Secondary);

const MOTION_FOREGROUND: Claim = Claim::new(Mode::Continuous, 0, Priority::Primary);

const ON_SCREEN: Claim = Claim::new(Mode::Continuous, 0, Priority::Primary);

const fn motion_background(kind: DemandKind) -> Claim {
    match kind {
        DemandKind::Motion => MOTION_BACKGROUND,
        DemandKind::Display => ON_SCREEN,
        DemandKind::Interaction | DemandKind::Audio | DemandKind::Camera => Claim::off(),
    }
}

const fn motion_foreground(kind: DemandKind) -> Claim {
    match kind {
        DemandKind::Motion => MOTION_FOREGROUND,
        DemandKind::Display => ON_SCREEN,
        DemandKind::Interaction | DemandKind::Audio | DemandKind::Camera => Claim::off(),
    }
}

const fn audio_on_screen(kind: DemandKind) -> Claim {
    match kind {
        // The page opens the microphone only while REC runs; showing the page must not.
        DemandKind::Audio => Claim::off(),
        DemandKind::Motion => MOTION_BACKGROUND,
        DemandKind::Display => ON_SCREEN,
        DemandKind::Interaction | DemandKind::Camera => Claim::off(),
    }
}

const fn camera_on_screen(kind: DemandKind) -> Claim {
    match kind {
        DemandKind::Camera => ON_SCREEN,
        DemandKind::Motion => MOTION_BACKGROUND,
        DemandKind::Display => ON_SCREEN,
        DemandKind::Interaction | DemandKind::Audio => Claim::off(),
    }
}

static MENU: Route = Route {
    path: "menu",
    needs: |_| true,
    claim: motion_background,
    role: None,
    bootable: true,
    timeout_ms: None,
};

static INPUT: Route = Route {
    path: "input",
    needs: |_| true,
    claim: motion_background,
    role: None,
    bootable: true,
    timeout_ms: None,
};

static ATTITUDE: Route = Route {
    path: "attitude",
    needs: |backed| backed.motion.is_some(),
    claim: motion_foreground,
    role: None,
    bootable: true,
    timeout_ms: None,
};

static AUDIO: Route = Route {
    path: "audio",
    needs: |backed| backed.audio || backed.recording,
    claim: audio_on_screen,
    role: None,
    bootable: true,
    timeout_ms: None,
};

static SPEAKER: Route = Route {
    path: "speaker",
    needs: |backed| backed.playback,
    claim: motion_background,
    role: None,
    bootable: true,
    timeout_ms: None,
};

static CAMERA: Route = Route {
    path: "camera",
    needs: |backed| backed.camera,
    claim: camera_on_screen,
    role: None,
    bootable: true,
    timeout_ms: None,
};

static NETWORK: Route = Route {
    path: "network",
    needs: |backed| backed.network,
    claim: motion_background,
    role: None,
    bootable: true,
    timeout_ms: None,
};

static SPLASH: Route = Route {
    path: "splash",
    needs: |_| true,
    role: None,
    claim: motion_background,
    bootable: false,
    timeout_ms: Some(SPLASH_MS),
};

static ENV: Route = Route {
    path: "env",
    needs: |_| true,
    claim: motion_background,
    role: None,
    bootable: true,
    timeout_ms: None,
};

static CLOCK: Route = Route {
    path: "clock",
    needs: |_| true,
    claim: motion_background,
    role: None,
    bootable: true,
    timeout_ms: None,
};

static SYSTEM: Route = Route {
    path: "system",
    needs: |_| true,
    claim: motion_background,
    role: None,
    bootable: true,
    timeout_ms: None,
};

static TEXT: Route = Route {
    path: "text",
    needs: |_| true,
    claim: motion_background,
    role: None,
    bootable: true,
    timeout_ms: None,
};

static WIDGETS: Route = Route {
    path: "widgets",
    needs: |_| true,
    claim: motion_background,
    role: None,
    bootable: true,
    timeout_ms: None,
};

static ADVANCED: Route = Route {
    path: "advanced",
    needs: |_| true,
    claim: motion_background,
    role: None,
    bootable: true,
    timeout_ms: None,
};

static FEEDBACK: Route = Route {
    path: "feedback",
    needs: |_| true,
    claim: motion_background,
    role: None,
    bootable: true,
    timeout_ms: None,
};

static EXTENDED: Route = Route {
    path: "extended",
    needs: |_| true,
    claim: motion_background,
    role: None,
    bootable: true,
    timeout_ms: None,
};

static CHART: Route = Route {
    path: "chart",
    needs: |_| true,
    claim: motion_background,
    role: None,
    bootable: true,
    timeout_ms: None,
};

static DATA: Route = Route {
    path: "data",
    needs: |_| true,
    claim: motion_background,
    role: None,
    bootable: true,
    timeout_ms: None,
};

static PLANNER: Route = Route {
    path: "planner",
    needs: |_| true,
    claim: motion_background,
    role: None,
    bootable: true,
    timeout_ms: None,
};

static RECORDS: Route = Route {
    path: "records",
    needs: |_| true,
    claim: motion_background,
    role: None,
    bootable: true,
    timeout_ms: None,
};

static LIST: Route = Route {
    path: "list",
    needs: |_| true,
    claim: motion_background,
    role: None,
    bootable: true,
    timeout_ms: None,
};

static SCROLL: Route = Route {
    path: "scroll",
    needs: |_| true,
    claim: motion_background,
    role: None,
    bootable: true,
    timeout_ms: None,
};

static LIGHTING: Route = Route {
    path: "lighting",
    needs: |_| true,
    role: Some(SurfaceRole::Screen),
    claim: motion_background,
    bootable: true,
    timeout_ms: None,
};

static RGB: Route = Route {
    path: "rgb",
    needs: |_| true,
    role: Some(SurfaceRole::Lamp),
    claim: motion_background,
    bootable: true,
    timeout_ms: None,
};

static FILES: Route = Route {
    path: "files",
    needs: |backed| backed.files,
    claim: motion_background,
    role: None,
    bootable: true,
    timeout_ms: None,
};

static VIDEO: Route = Route {
    path: "video",
    needs: |backed| backed.files,
    claim: motion_background,
    role: Some(SurfaceRole::Screen),
    bootable: true,
    timeout_ms: None,
};

static HTTP: Route = Route {
    path: "http",
    needs: |backed| backed.network,
    claim: motion_background,
    role: None,
    bootable: true,
    timeout_ms: None,
};

static SERVER: Route = Route {
    path: "server",
    needs: |backed| backed.network,
    claim: motion_background,
    role: None,
    bootable: true,
    timeout_ms: None,
};

static HEADLESS: Route = Route {
    path: "headless",
    needs: |_| true,
    claim: motion_background,
    role: None,
    bootable: true,
    timeout_ms: None,
};

impl PageId {
    /// The menu's display order; the wire code is the index and [`Self::next_page`] walks it.
    pub const ALL: [Self; 28] = [
        Self::Menu,
        Self::Input,
        Self::Attitude,
        Self::Audio,
        Self::Speaker,
        Self::Camera,
        Self::Network,
        Self::Http,
        Self::Server,
        Self::Splash,
        Self::Env,
        Self::Clock,
        Self::System,
        Self::Files,
        Self::Video,
        Self::Text,
        Self::Widgets,
        Self::Advanced,
        Self::Feedback,
        Self::Extended,
        Self::Chart,
        Self::Data,
        Self::Planner,
        Self::Records,
        Self::List,
        Self::Scroll,
        Self::Lighting,
        Self::Rgb,
    ];

    /// One exhaustive match: a variant with no route is a compile error.
    // Out of line on purpose: inlined, the seventh variant cost 456 B of DRAM on the S3 (nm).
    #[inline(never)]
    const fn route(&self) -> &'static Route {
        match self {
            Self::Menu => &MENU,
            Self::Input => &INPUT,
            Self::Attitude => &ATTITUDE,
            Self::Audio => &AUDIO,
            Self::Speaker => &SPEAKER,
            Self::Camera => &CAMERA,
            Self::Network => &NETWORK,
            Self::Splash => &SPLASH,
            Self::Env => &ENV,
            Self::Clock => &CLOCK,
            Self::System => &SYSTEM,
            Self::Text => &TEXT,
            Self::Widgets => &WIDGETS,
            Self::Advanced => &ADVANCED,
            Self::Feedback => &FEEDBACK,
            Self::Extended => &EXTENDED,
            Self::Chart => &CHART,
            Self::Data => &DATA,
            Self::Planner => &PLANNER,
            Self::Records => &RECORDS,
            Self::List => &LIST,
            Self::Scroll => &SCROLL,
            Self::Lighting => &LIGHTING,
            Self::Rgb => &RGB,
            Self::Video => &VIDEO,
            Self::Files => &FILES,
            Self::Http => &HTTP,
            Self::Server => &SERVER,
            Self::Headless => &HEADLESS,
        }
    }

    /// A transient stays until its lifetime ends.
    pub fn next_page(&self, backed: Backed, roles: [SurfaceRole; MAX_LIGHTS]) -> Self {
        if self.is_transient() {
            return *self;
        }
        let Some(here) = Self::ALL.iter().position(|page| page == self) else {
            return *self;
        };
        for step in 1..=Self::ALL.len() {
            let candidate = Self::ALL[(here + step) % Self::ALL.len()];
            if !candidate.is_transient() && candidate.is_available(backed, roles) {
                return candidate;
            }
        }
        *self
    }

    pub fn is_backed(&self, backed: Backed) -> bool {
        (self.route().needs)(backed)
    }

    /// Wiring alone is not enough for a lighting page: the board must also carry the role.
    pub fn is_available(&self, backed: Backed, roles: [SurfaceRole; MAX_LIGHTS]) -> bool {
        self.is_backed(backed) && self.route().role.is_none_or(|role| roles.contains(&role))
    }

    pub const fn path(&self) -> &'static str {
        self.route().path
    }

    /// Trims, then compares case-insensitively; const for build-time pages.
    pub const fn from_path(path: &str) -> Option<Self> {
        let wanted = path.trim_ascii().as_bytes();
        if eq_ignore_ascii_case(HEADLESS.path.as_bytes(), wanted) {
            return Some(Self::Headless);
        }
        let mut index = 0;
        while index < Self::ALL.len() {
            let page = Self::ALL[index];
            if eq_ignore_ascii_case(page.path().as_bytes(), wanted) {
                return Some(page);
            }
            index += 1;
        }
        None
    }

    pub const fn bootable(&self) -> bool {
        self.route().bootable
    }

    pub const fn timeout_ms(&self) -> Option<u64> {
        self.route().timeout_ms
    }

    pub const fn is_transient(&self) -> bool {
        self.timeout_ms().is_some()
    }

    /// For tasks that cannot hold the enum; the discriminant.
    pub const fn code(&self) -> u8 {
        *self as u8
    }

    pub const fn from_code(code: u8) -> Option<Self> {
        if code == Self::Headless.code() {
            return Some(Self::Headless);
        }
        let mut index = 0;
        while index < Self::ALL.len() {
            let page = Self::ALL[index];
            if page.code() == code {
                return Some(page);
            }
            index += 1;
        }
        None
    }

    fn claim_for(&self, key: DemandKey) -> Claim {
        (self.route().claim)(key.kind())
    }

    pub fn demand(&self, keys: &[DemandKey]) -> EffectiveDemand {
        let mut demand = EffectiveDemand::none();
        for key in keys {
            demand.set(*key, self.claim_for(*key));
        }
        demand
    }
}

const fn eq_ignore_ascii_case(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut index = 0;
    while index < left.len() {
        if !left[index].eq_ignore_ascii_case(&right[index]) {
            return false;
        }
        index += 1;
    }
    true
}

#[cfg(test)]
mod tests;
