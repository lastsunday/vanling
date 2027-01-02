//! The Files service: the device file page's state and the commands a file action owes.

#[cfg(feature = "page-model")]
mod localpage;
#[cfg(not(feature = "page-model"))]
#[path = "localpage_off.rs"]
mod localpage;
#[cfg(all(test, feature = "localpage"))]
mod tests;

use crate::shared::intent::BusinessIntent;
use crate::shared::model::{Command, DeviceState, Effects, FILE_NAME_BYTES, FILE_ROWS, FilePath};

use super::Service;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FilesRow {
    pub name: [u8; FILE_NAME_BYTES],
    pub name_len: u8,
    pub is_dir: bool,
    pub size: u64,
    pub playable: bool,
    pub playing: bool,
}

impl Default for FilesRow {
    fn default() -> Self {
        Self {
            name: [0; FILE_NAME_BYTES],
            name_len: 0,
            is_dir: false,
            size: 0,
            playable: false,
            playing: false,
        }
    }
}

impl FilesRow {
    pub fn name(&self) -> &[u8] {
        &self.name[..usize::from(self.name_len).min(FILE_NAME_BYTES)]
    }

    pub fn set_name(&mut self, name: &str) {
        let mut len = name.len().min(FILE_NAME_BYTES);
        while len > 0 && !name.is_char_boundary(len) {
            len -= 1;
        }
        self.name = [0; FILE_NAME_BYTES];
        self.name[..len].copy_from_slice(&name.as_bytes()[..len]);
        self.name_len = len as u8;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct FilesPageListing {
    pub path: FilePath,
    pub cursor: u16,
    pub rows: [FilesRow; FILE_ROWS],
    pub row_count: u8,
    pub total: u16,
    pub has_space: bool,
    pub space_total: u64,
    pub space_free: u64,
    pub playing: Option<u8>,
}

/// One file operation failed; the page holds the error until the next action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FilesFailure {
    Listing(crate::shared::model::FileError),
    Operation(crate::shared::model::FileError),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FilesService {
    #[cfg(feature = "page-model")]
    page: localpage::FilesPageState,
}

impl FilesService {
    pub(crate) fn apply_listing(&mut self, listing: FilesPageListing) {
        self.apply_listing_impl(listing);
    }

    pub(crate) fn apply_failure(&mut self, failure: FilesFailure) {
        self.apply_failure_impl(failure);
    }

    pub(crate) fn listing_target(&self) -> Option<(FilePath, u16)> {
        self.listing_target_impl()
    }

    pub(crate) fn take_reload(&mut self) -> Option<(FilePath, u16)> {
        self.take_reload_impl()
    }

    pub(crate) fn sync_playing(&mut self, playing: Option<u8>) {
        self.sync_playing_impl(playing);
    }

    pub(crate) fn sync_media(&mut self, path: Option<FilePath>) {
        self.sync_media_impl(path);
    }

    pub(crate) fn request_reload(&mut self) {
        self.request_reload_impl();
    }
}

impl Service for FilesService {
    fn apply(
        &mut self,
        intent: &BusinessIntent,
        state: &mut DeviceState,
    ) -> (Option<Command>, Effects) {
        if let BusinessIntent::Files(intent) = intent {
            return (self.apply_file(*intent, state), Effects::NONE);
        }
        (None, Effects::NONE)
    }
}

/// A visible name's bytes joined under the current directory.
pub(crate) fn join_visible(base: &str, name: &str) -> Option<FilePath> {
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.starts_with('.')
        || name
            .bytes()
            .any(|byte| byte == b'/' || byte == b'\\' || byte < 0x20 || byte == 0x7f)
    {
        return None;
    }
    let name = name.as_bytes();
    let base = base.as_bytes();
    let total = if base.is_empty() {
        name.len()
    } else {
        base.len() + 1 + name.len()
    };
    if total > crate::shared::model::FILE_PATH_BYTES {
        return None;
    }
    let mut buf = [0u8; crate::shared::model::FILE_PATH_BYTES];
    let mut len = 0;
    if !base.is_empty() {
        buf[..base.len()].copy_from_slice(base);
        len += base.len();
        buf[len] = b'/';
        len += 1;
    }
    buf[len..len + name.len()].copy_from_slice(name);
    len += name.len();
    FilePath::from_bytes(&buf[..len])
}
