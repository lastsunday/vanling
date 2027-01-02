//! What the device is reading or playing from its own storage.

use super::FilePath;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum LocalMediaKind {
    #[default]
    None = 0,
    Text = 1,
    Music = 2,
    Video = 3,
}

impl LocalMediaKind {
    pub const fn code(self) -> u8 {
        self as u8
    }

    pub const fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::None),
            1 => Some(Self::Text),
            2 => Some(Self::Music),
            3 => Some(Self::Video),
            _ => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Text => "text",
            Self::Music => "music",
            Self::Video => "video",
        }
    }
}

/// The local media kind a visible file name opens as; directories and unknown extensions
/// belong to the Files page itself.
pub fn media_kind_for_name(name: &str) -> LocalMediaKind {
    let Some((stem, ext)) = name.rsplit_once('.') else {
        return LocalMediaKind::None;
    };
    if stem.is_empty() || ext.is_empty() {
        return LocalMediaKind::None;
    }
    let is = |want: &str| ext.eq_ignore_ascii_case(want);
    if is("txt") {
        LocalMediaKind::Text
    } else if is("opus") || is("ogg") || is("wav") || is("mp3") || is("flac") {
        LocalMediaKind::Music
    } else if is("mjpg") || is("mjpeg") {
        LocalMediaKind::Video
    } else {
        LocalMediaKind::None
    }
}

pub fn media_kind_for_path(path: &str) -> LocalMediaKind {
    let name = path.rsplit('/').next().unwrap_or(path);
    media_kind_for_name(name)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum LocalMediaPhase {
    #[default]
    Idle = 0,
    Loading = 1,
    Active = 2,
    Failed = 3,
}

impl LocalMediaPhase {
    pub const fn code(self) -> u8 {
        self as u8
    }

    pub const fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::Idle),
            1 => Some(Self::Loading),
            2 => Some(Self::Active),
            3 => Some(Self::Failed),
            _ => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Loading => "loading",
            Self::Active => "active",
            Self::Failed => "failed",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum LocalMediaError {
    #[default]
    None = 0,
    Unavailable = 1,
    NotFound = 2,
    Unsupported = 3,
    TooLarge = 4,
    Decode = 5,
    Io = 6,
    Busy = 7,
    NoOutput = 8,
    InvalidText = 9,
}

impl LocalMediaError {
    pub const fn code(self) -> u8 {
        self as u8
    }

    pub const fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::None),
            1 => Some(Self::Unavailable),
            2 => Some(Self::NotFound),
            3 => Some(Self::Unsupported),
            4 => Some(Self::TooLarge),
            5 => Some(Self::Decode),
            6 => Some(Self::Io),
            7 => Some(Self::Busy),
            8 => Some(Self::NoOutput),
            9 => Some(Self::InvalidText),
            _ => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Unavailable => "unavailable",
            Self::NotFound => "no such file",
            Self::Unsupported => "unsupported",
            Self::TooLarge => "too large",
            Self::Decode => "decode",
            Self::Io => "io error",
            Self::Busy => "busy",
            Self::NoOutput => "no output",
            Self::InvalidText => "invalid text",
        }
    }

    pub const fn from_storage(error: crate::drivers::storage::StorageError) -> Self {
        use crate::drivers::storage::StorageError;
        match error {
            StorageError::Unavailable => Self::Unavailable,
            StorageError::NotFound => Self::NotFound,
            StorageError::Unsupported => Self::Unsupported,
            StorageError::IsADirectory => Self::Unsupported,
            StorageError::InvalidPath | StorageError::InvalidName => Self::NotFound,
            StorageError::Io => Self::Io,
            _ => Self::Io,
        }
    }
}

/// The single local file the device is reading or playing, plus the last failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LocalMediaState {
    pub kind: LocalMediaKind,
    pub phase: LocalMediaPhase,
    pub path: FilePath,
    pub error: LocalMediaError,
    pub generation: u16,
    pub paused: bool,
}

impl LocalMediaState {
    pub const fn generation(&self) -> u16 {
        self.generation
    }

    pub const fn is_idle(&self) -> bool {
        matches!(self.phase, LocalMediaPhase::Idle)
    }

    /// A session the runtime still owns; a failed one has already released its resources.
    pub const fn is_busy(&self) -> bool {
        matches!(
            self.phase,
            LocalMediaPhase::Loading | LocalMediaPhase::Active
        )
    }

    /// Whether deleting or renaming `path` (or a directory containing it) would pull the
    /// active session's file out from under its reader.
    pub fn protects_path(&self, path: &str) -> bool {
        if !self.is_busy() {
            return false;
        }
        let active = self.path.as_str();
        if path.is_empty() || active.is_empty() {
            return true;
        }
        path == active
            || (path.starts_with(active) && path.as_bytes().get(active.len()) == Some(&b'/'))
            || (active.starts_with(path) && active.as_bytes().get(path.len()) == Some(&b'/'))
    }

    pub fn active_path(&self, kind: LocalMediaKind) -> Option<&FilePath> {
        (self.kind == kind && self.is_busy()).then_some(&self.path)
    }

    pub fn is_active(&self, kind: LocalMediaKind, path: &FilePath) -> bool {
        self.kind == kind && self.is_busy() && self.path == *path
    }

    fn next_generation(&mut self) -> u16 {
        self.generation = self.generation.wrapping_add(1);
        if self.generation == 0 {
            self.generation = 1;
        }
        self.generation
    }

    /// Starts a new request, replacing any current session.
    pub fn open(&mut self, kind: LocalMediaKind, path: FilePath) -> u16 {
        let generation = self.next_generation();
        self.kind = kind;
        self.phase = LocalMediaPhase::Loading;
        self.path = path;
        self.error = LocalMediaError::None;
        self.paused = false;
        generation
    }

    /// Stops and forgets the current session. Returns the new generation when something ran.
    pub fn stop(&mut self) -> Option<u16> {
        if self.is_idle()
            && self.kind == LocalMediaKind::None
            && self.error == LocalMediaError::None
        {
            return None;
        }
        let generation = self.next_generation();
        self.kind = LocalMediaKind::None;
        self.phase = LocalMediaPhase::Idle;
        self.path = FilePath::default();
        self.error = LocalMediaError::None;
        self.paused = false;
        Some(generation)
    }

    /// Records a worker failure beside the request it belongs to.
    pub fn fail(
        &mut self,
        kind: LocalMediaKind,
        path: FilePath,
        generation: u16,
        error: LocalMediaError,
    ) -> bool {
        if !self.matches(kind, &path, generation) {
            return false;
        }
        self.phase = LocalMediaPhase::Failed;
        self.error = error;
        self.paused = false;
        true
    }

    pub fn started(&mut self, kind: LocalMediaKind, path: FilePath, generation: u16) -> bool {
        if !self.matches(kind, &path, generation) {
            return false;
        }
        self.phase = LocalMediaPhase::Active;
        self.error = LocalMediaError::None;
        self.paused = false;
        true
    }

    pub fn finished(&mut self, kind: LocalMediaKind, path: FilePath, generation: u16) -> bool {
        if !self.matches(kind, &path, generation) {
            return false;
        }
        self.kind = LocalMediaKind::None;
        self.phase = LocalMediaPhase::Idle;
        self.path = FilePath::default();
        self.error = LocalMediaError::None;
        self.paused = false;
        true
    }

    /// Marks the active session paused; only a live session can pause.
    pub fn pause(&mut self) -> bool {
        if !self.is_busy() || self.paused {
            return false;
        }
        self.paused = true;
        true
    }

    /// Marks the paused session running again; only a paused live session resumes.
    pub fn resume(&mut self) -> bool {
        if !self.is_busy() || !self.paused {
            return false;
        }
        self.paused = false;
        true
    }

    pub const fn is_paused(&self) -> bool {
        self.paused
    }

    fn matches(&self, kind: LocalMediaKind, path: &FilePath, generation: u16) -> bool {
        self.is_busy() && self.kind == kind && self.path == *path && self.generation == generation
    }
}

#[cfg(test)]
mod tests {
    use super::{LocalMediaKind, media_kind_for_name, media_kind_for_path};

    #[test]
    fn media_kind_maps_known_extensions_case_insensitively() {
        for name in ["a.opus", "a.OGG", "a.wav", "a.Mp3", "a.flac"] {
            assert_eq!(media_kind_for_name(name), LocalMediaKind::Music, "{name}");
        }
        for name in ["a.txt", "a.TXT"] {
            assert_eq!(media_kind_for_name(name), LocalMediaKind::Text, "{name}");
        }
        for name in ["a.mjpg", "a.MJPEG"] {
            assert_eq!(media_kind_for_name(name), LocalMediaKind::Video, "{name}");
        }
        for name in ["a", "a.bin", ".txt", "a.mp4", "a.vlr"] {
            assert_eq!(media_kind_for_name(name), LocalMediaKind::None, "{name}");
        }
        assert_eq!(
            media_kind_for_path("music/album/Track.FLAC"),
            LocalMediaKind::Music
        );
    }
}
