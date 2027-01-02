//! The page-less Files service: no file page exists to hold a path, dialog or listing.

use crate::shared::intent::FileIntent;
use crate::shared::model::{Command, DeviceState, FilePath};

use super::{FilesFailure, FilesPageListing, FilesService};

impl FilesService {
    pub(super) fn apply_file(
        &mut self,
        _intent: FileIntent,
        _state: &mut DeviceState,
    ) -> Option<Command> {
        None
    }

    pub(super) fn apply_listing_impl(&mut self, _listing: FilesPageListing) {}

    pub(super) fn apply_failure_impl(&mut self, _failure: FilesFailure) {}

    pub(super) fn listing_target_impl(&self) -> Option<(FilePath, u16)> {
        None
    }

    pub(super) fn take_reload_impl(&mut self) -> Option<(FilePath, u16)> {
        None
    }

    pub(super) fn sync_playing_impl(&mut self, _playing: Option<u8>) {}

    pub(super) fn sync_media_impl(&mut self, _path: Option<FilePath>) {}

    pub(super) fn request_reload_impl(&mut self) {}
}
