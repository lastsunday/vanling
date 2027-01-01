//! Fixed-size file paths and the bounded error vocabulary shared by the file page and worker.

/// Longest visible name the device file page edits and the codec carries.
pub const FILE_NAME_BYTES: usize = 32;
/// Deepest visible path the page carries in one snapshot.
pub const FILE_PATH_BYTES: usize = 128;
/// Rows one page of the file list shows; each row is a full touch target.
pub const FILE_ROWS: usize = 3;

/// A validated-visible path cut to the panel's fixed buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FilePath {
    bytes: [u8; FILE_PATH_BYTES],
    len: u8,
}

impl Default for FilePath {
    fn default() -> Self {
        Self {
            bytes: [0; FILE_PATH_BYTES],
            len: 0,
        }
    }
}

impl FilePath {
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() > FILE_PATH_BYTES || bytes.len() > u8::MAX as usize {
            return None;
        }
        let mut path = Self::default();
        path.bytes[..bytes.len()].copy_from_slice(bytes);
        path.len = bytes.len() as u8;
        Some(path)
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::from_bytes(value.as_bytes())
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes[..usize::from(self.len)]
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(self.as_bytes()).unwrap_or("")
    }

    pub fn len(&self) -> usize {
        usize::from(self.len)
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

/// The recording slot a file in the recordings folder maps to, if its name is one the
/// recording store owns (`recording-N.vlr`, slots `0..=7`).
pub fn recording_id_at(path: &str, name: &str) -> Option<u8> {
    if path != "recordings" {
        return None;
    }
    let bytes = name.as_bytes();
    if bytes.len() != 15 || !bytes.starts_with(b"recording-") || !bytes.ends_with(b".vlr") {
        return None;
    }
    let digit = bytes[10];
    (b'0'..=b'7').contains(&digit).then_some(digit - b'0')
}

/// Why a file operation failed, stolen from the hub's fixed error codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileError {
    Unavailable,
    NoSuchFile,
    AlreadyExists,
    NotADirectory,
    IsADirectory,
    DirectoryNotEmpty,
    InvalidPath,
    InvalidOffset,
    NoSpace,
    ReadOnly,
    Unsupported,
    Io,
    Busy,
    TooLarge,
    Other,
}

impl FileError {
    pub const fn from_code(code: &str) -> Self {
        match code.as_bytes() {
            b"unavailable" => Self::Unavailable,
            b"no such file" => Self::NoSuchFile,
            b"already exists" => Self::AlreadyExists,
            b"not a directory" => Self::NotADirectory,
            b"is a directory" => Self::IsADirectory,
            b"directory not empty" => Self::DirectoryNotEmpty,
            b"invalid path" | b"invalid length" => Self::InvalidPath,
            b"invalid offset" => Self::InvalidOffset,
            b"no space" => Self::NoSpace,
            b"read only" => Self::ReadOnly,
            b"unsupported" => Self::Unsupported,
            b"io error" => Self::Io,
            b"busy" => Self::Busy,
            b"too large" => Self::TooLarge,
            _ => Self::Other,
        }
    }

    pub const fn code(self) -> &'static str {
        match self {
            Self::Unavailable => "unavailable",
            Self::NoSuchFile => "no such file",
            Self::AlreadyExists => "already exists",
            Self::NotADirectory => "not a directory",
            Self::IsADirectory => "is a directory",
            Self::DirectoryNotEmpty => "directory not empty",
            Self::InvalidPath => "invalid path",
            Self::InvalidOffset => "invalid offset",
            Self::NoSpace => "no space",
            Self::ReadOnly => "read only",
            Self::Unsupported => "unsupported",
            Self::Io => "io error",
            Self::Busy => "busy",
            Self::TooLarge => "too large",
            Self::Other => "error",
        }
    }
}
