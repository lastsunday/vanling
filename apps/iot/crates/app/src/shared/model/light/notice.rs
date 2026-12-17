use iot_core::drivers::network::NetworkError;
use iot_core::light::Rgb;

use super::state::LightState;

pub(super) const JOINED_FLASH_MS: u32 = 100;
pub(super) const OFFLINE_FLASH_MS: u32 = 160;
pub(super) const REFUSED_FLASH_MS: u32 = 120;

pub(super) const FLASHES: u32 = 3;

/// The one-shot news a lamp says instead of a page: joined, offline, or refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeKind {
    Joined,
    Offline,
    Refused,
}

impl NoticeKind {
    /// The news a failed attempt is: amber when not found, red when the radio refused.
    pub const fn for_failure(kind: NetworkError) -> Self {
        match kind {
            NetworkError::NotFound => Self::Offline,
            NetworkError::Busy
            | NetworkError::InvalidArguments
            | NetworkError::NoMemory
            | NetworkError::Credentials
            | NetworkError::Driver => Self::Refused,
        }
    }

    /// The colour this news shows while its flash is lit.
    pub const fn color(self) -> LightState {
        match self {
            Self::Joined => LightState::Solid {
                color: Rgb(0, 255, 0),
                brightness: 64,
            },
            Self::Offline => LightState::Solid {
                color: Rgb(255, 155, 0),
                brightness: 96,
            },
            Self::Refused => LightState::Solid {
                color: Rgb(255, 0, 0),
                brightness: 96,
            },
        }
    }

    /// How long each half of one flash lasts.
    const fn flash_ms(self) -> u32 {
        match self {
            Self::Joined => JOINED_FLASH_MS,
            Self::Offline => OFFLINE_FLASH_MS,
            Self::Refused => REFUSED_FLASH_MS,
        }
    }

    /// What the lamp shows at `elapsed_ms`, or `None` once the news is over.
    pub const fn light_at(self, elapsed_ms: u32) -> Option<LightState> {
        let flash_ms = self.flash_ms();
        let step = flash_ms * 2;
        let flash = elapsed_ms / step;
        if flash >= FLASHES {
            return None;
        }
        if flash + 1 == FLASHES && elapsed_ms % step >= flash_ms {
            return None;
        }
        if elapsed_ms % step < flash_ms {
            Some(self.color())
        } else {
            Some(LightState::Off)
        }
    }
}

/// One-shot news on a light-only board's lamp, with the step the clock last put up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Notice {
    pub kind: NoticeKind,
    /// Left `None` until the first frame that draws it.
    pub started_ms: Option<u32>,
    /// What the lamp shows at the current step; the clock's owner rewrites it.
    pub light: LightState,
}

impl Notice {
    pub const fn new(kind: NoticeKind) -> Self {
        Self {
            kind,
            started_ms: None,
            light: kind.color(),
        }
    }

    /// The step this notice is on at `now_ms`, or `None` once its flashes have run out.
    pub fn tick(mut self, now_ms: u32) -> Option<Self> {
        let started = *self.started_ms.get_or_insert(now_ms);
        self.light = self.kind.light_at(now_ms.wrapping_sub(started))?;
        Some(self)
    }
}
