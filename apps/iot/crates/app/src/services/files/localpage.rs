//! The Files page: its listing, its edit dialog and the commands a file action owes.

use crate::shared::intent::{
    BusinessIntent, FileIntent, GestureIntent, InputIntent, Key, RecordingIntent,
};
use crate::shared::model::{
    Command, DeviceState, FILE_NAME_BYTES, FILE_ROWS, FileCommand, FileError, FilePath,
    recording_id_at,
};
use crate::shared::pages::files::{self, FileAction, TAG_FIELD, action_of};
use crate::shared::snapshot::{FileDialog, FileRow, FilesSnapshot, PageSnapshot};
use crate::shared::ui::interaction::controller::Controller;
use crate::shared::ui::interaction::target::Target;
use crate::shared::ui::widgets::dialog;
use crate::shared::ui::widgets::keyboard::{self, Field};

use super::super::{LocalPage, PageDescriptor, Repaint};
use super::{FilesFailure, FilesPageListing, FilesService, join_visible};
use iot_ui_core::shared::pages::gesture;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FilesPageState {
    listing: FilesPageListing,
    busy: bool,
    loaded: bool,
    error: Option<FileError>,
    dialog: FileDialog,
    field: Field<FILE_NAME_BYTES>,
    invalid: bool,
    reload: Option<(FilePath, u16)>,
}

impl Default for FilesPageState {
    fn default() -> Self {
        Self {
            listing: FilesPageListing::default(),
            busy: false,
            loaded: false,
            error: None,
            dialog: FileDialog::None,
            field: Field::new(TAG_FIELD),
            invalid: false,
            reload: None,
        }
    }
}

impl FilesPageState {
    fn path(&self) -> &str {
        self.listing.path.as_str()
    }

    fn can_prev(&self) -> bool {
        self.listing.cursor > 0
    }

    fn can_next(&self) -> bool {
        let rows = u16::from(self.listing.row_count);
        self.listing.cursor.saturating_add(rows) < self.listing.total && rows > 0
    }

    fn page_index(&self) -> u16 {
        self.listing.cursor / FILE_ROWS as u16
    }

    fn page_count(&self) -> u16 {
        self.listing.total.div_ceil(FILE_ROWS as u16)
    }

    fn row(&self, index: u8) -> Option<super::FilesRow> {
        let index = usize::from(index);
        (index < usize::from(self.listing.row_count) && index < FILE_ROWS)
            .then_some(self.listing.rows[index])
    }

    fn mark_playing(&mut self, playing: Option<u8>) {
        self.listing.playing = playing;
        let path = self.listing.path;
        for index in 0..usize::from(self.listing.row_count.min(FILE_ROWS as u8)) {
            let row = &mut self.listing.rows[index];
            let name = core::str::from_utf8(row.name()).unwrap_or("");
            row.playing = row.playable
                && playing.is_some()
                && recording_id_at(path.as_str(), name) == playing;
        }
    }

    fn snapshot(&self) -> FilesSnapshot {
        let mut rows = [FileRow::default(); FILE_ROWS];
        let count = self.listing.row_count.min(FILE_ROWS as u8);
        for (index, out) in rows.iter_mut().enumerate().take(usize::from(count)) {
            let row = self.listing.rows[index];
            out.set_name(row.name());
            out.is_dir = row.is_dir;
            out.size = row.size;
            out.playable = row.playable;
            out.playing = row.playing;
        }
        FilesSnapshot {
            path: self.listing.path,
            rows,
            row_count: count,
            total: self.listing.total,
            page: self.page_index(),
            pages: self.page_count(),
            can_prev: self.can_prev(),
            can_next: self.can_next(),
            has_space: self.listing.has_space,
            space_total: self.listing.space_total,
            space_free: self.listing.space_free,
            busy: self.busy,
            loaded: self.loaded,
            error: self.error,
            dialog: self.dialog,
            text: self.field.text(),
            focused: self.field.focused(),
            invalid: self.invalid,
            playing: self.listing.playing,
        }
    }

    fn open_editor(&mut self, dialog: FileDialog, seed: &[u8]) {
        self.dialog = dialog;
        self.field.set(seed);
        self.field.set_focused(true);
        self.invalid = false;
        self.error = None;
    }

    fn close_editor(&mut self) {
        self.dialog = FileDialog::None;
        self.field.blur();
        self.field.set(b"");
        self.invalid = false;
    }

    fn begin_list(&mut self, path: FilePath, cursor: u16) -> Command {
        self.listing.path = path;
        self.listing.cursor = cursor;
        self.busy = true;
        self.error = None;
        self.dialog = FileDialog::None;
        Command::Files(FileCommand::List { path, cursor })
    }

    fn submit_text(&mut self) -> Option<BusinessIntent> {
        let text = self.field.text();
        let bytes = text.as_bytes();
        if bytes.is_empty() {
            self.close_editor();
            return None;
        }
        let Ok(name) = core::str::from_utf8(bytes) else {
            self.invalid = true;
            return None;
        };
        if join_visible(self.path(), name).is_none() {
            self.invalid = true;
            return None;
        }
        let mut buf = [0u8; FILE_NAME_BYTES];
        let len = bytes.len().min(FILE_NAME_BYTES);
        buf[..len].copy_from_slice(&bytes[..len]);
        let intent = match self.dialog {
            FileDialog::NewFolder => FileIntent::NewFolder {
                name: buf,
                len: len as u8,
            },
            FileDialog::Rename(index) => FileIntent::Rename {
                index,
                name: buf,
                len: len as u8,
            },
            _ => {
                self.close_editor();
                return None;
            }
        };
        self.close_editor();
        Some(BusinessIntent::Files(intent))
    }

    fn event(&mut self, intent: GestureIntent, state: &DeviceState) -> Option<BusinessIntent> {
        if !state.backed.files {
            return None;
        }
        match intent {
            GestureIntent::Key { tag, key, at_ms } if tag == keyboard::TAG => {
                if !self.field.focused() {
                    return None;
                }
                let text = self.field.text();
                match key {
                    Key::Connect => {
                        self.field.key(key, at_ms);
                        self.submit_text()
                    }
                    Key::Cancel => {
                        if text.selection().is_some() || text.composing() {
                            self.field.key(key, at_ms);
                            None
                        } else {
                            self.submit_text()
                        }
                    }
                    _ => {
                        let before = self.field.text();
                        self.field.key(key, at_ms);
                        if self.field.text().as_bytes() != before.as_bytes() {
                            self.invalid = false;
                        }
                        None
                    }
                }
            }
            other => {
                if self.field.handle_event(&other).is_handled() {
                    return None;
                }
                match other {
                    GestureIntent::Tap { tag, value, .. } => self.action(tag, value),
                    _ => None,
                }
            }
        }
    }

    fn action(&mut self, tag: u16, _value: u16) -> Option<BusinessIntent> {
        let action = action_of(tag)?;
        if self.busy && !matches!(action, FileAction::DialogCancel) {
            return None;
        }
        match action {
            FileAction::Refresh => self.emit(FileIntent::Refresh),
            FileAction::Up => self.emit(FileIntent::Up),
            FileAction::NewFolder => {
                self.open_editor(FileDialog::NewFolder, b"");
                None
            }
            FileAction::PrevPage => self.emit(FileIntent::PrevPage),
            FileAction::NextPage => self.emit(FileIntent::NextPage),
            FileAction::Row(index) => (self.row(index).is_some())
                .then(|| self.emit(FileIntent::Enter(index)))
                .flatten(),
            FileAction::Delete(index) => {
                if self.row(index).is_some() {
                    self.dialog = FileDialog::Delete(index);
                }
                None
            }
            FileAction::Rename(index) => {
                if let Some(row) = self.row(index) {
                    let mut seed = [0u8; FILE_NAME_BYTES];
                    let name = row.name();
                    let len = name.len().min(FILE_NAME_BYTES);
                    seed[..len].copy_from_slice(&name[..len]);
                    self.open_editor(FileDialog::Rename(index), &seed[..len]);
                }
                None
            }
            FileAction::Field => None,
            FileAction::DialogOk => match self.dialog {
                FileDialog::Delete(index) => {
                    self.dialog = FileDialog::None;
                    self.emit(FileIntent::Delete(index))
                }
                FileDialog::NewFolder | FileDialog::Rename(_) => self.submit_text(),
                FileDialog::None => None,
            },
            FileAction::DialogCancel => {
                self.dialog = FileDialog::None;
                if self.field.focused() {
                    self.close_editor();
                }
                None
            }
            FileAction::DialogCard => None,
        }
    }

    fn emit(&self, intent: FileIntent) -> Option<BusinessIntent> {
        Some(BusinessIntent::Files(intent))
    }

    fn apply_intent(&mut self, intent: FileIntent, state: &mut DeviceState) -> Option<Command> {
        if !state.backed.files {
            return None;
        }
        match intent {
            FileIntent::Refresh => {
                let path = self.listing.path;
                let cursor = self.listing.cursor;
                Some(self.begin_list(path, cursor))
            }
            FileIntent::Enter(index) => {
                let row = self.row(index)?;
                if row.is_dir {
                    let name = core::str::from_utf8(row.name()).ok()?;
                    let next = join_visible(self.path(), name)?;
                    Some(self.begin_list(next, 0))
                } else if row.playable {
                    let name = core::str::from_utf8(row.name()).ok()?;
                    let id = recording_id_at(self.path(), name)?;
                    let intent = if state.recording.playing == Some(id) {
                        RecordingIntent::StopPlay
                    } else {
                        RecordingIntent::Play(id)
                    };
                    self.apply_record_intent(intent, state)
                } else {
                    None
                }
            }
            FileIntent::Up => {
                if self.listing.path.is_empty() {
                    return None;
                }
                let parent = match self.path().rsplit_once('/') {
                    Some((parent, _)) => parent,
                    None => "",
                };
                let path = FilePath::parse(parent)?;
                Some(self.begin_list(path, 0))
            }
            FileIntent::PrevPage => {
                if !self.can_prev() {
                    return None;
                }
                let cursor = self.listing.cursor.saturating_sub(FILE_ROWS as u16);
                let path = self.listing.path;
                Some(self.begin_list(path, cursor))
            }
            FileIntent::NextPage => {
                if !self.can_next() {
                    return None;
                }
                let cursor = self.listing.cursor.saturating_add(FILE_ROWS as u16);
                let path = self.listing.path;
                Some(self.begin_list(path, cursor))
            }
            FileIntent::Delete(index) => {
                let row = self.row(index)?;
                let name = core::str::from_utf8(row.name()).ok()?;
                let path = join_visible(self.path(), name)?;
                if let Some(id) = recording_id_at(self.path(), name)
                    && state.recording.contains(id)
                {
                    self.dialog = FileDialog::None;
                    self.busy = true;
                    self.error = None;
                    return self.apply_record_intent(RecordingIntent::Delete(id), state);
                }
                self.dialog = FileDialog::None;
                self.busy = true;
                self.error = None;
                Some(Command::Files(FileCommand::Delete { path }))
            }
            FileIntent::NewFolder { name, len } => {
                let len = usize::from(len).min(FILE_NAME_BYTES);
                let name = core::str::from_utf8(&name[..len]).ok();
                let Some(path) = name.and_then(|name| join_visible(self.path(), name)) else {
                    self.busy = false;
                    self.error = Some(FileError::InvalidPath);
                    return None;
                };
                self.dialog = FileDialog::None;
                self.busy = true;
                self.error = None;
                Some(Command::Files(FileCommand::Mkdir { path }))
            }
            FileIntent::Rename { index, name, len } => {
                let row = self.row(index)?;
                let old = core::str::from_utf8(row.name()).ok()?;
                let from = join_visible(self.path(), old)?;
                let len = usize::from(len).min(FILE_NAME_BYTES);
                let new_name = core::str::from_utf8(&name[..len]).ok();
                let Some(to) = new_name.and_then(|name| join_visible(self.path(), name)) else {
                    self.busy = false;
                    self.error = Some(FileError::InvalidPath);
                    return None;
                };
                self.dialog = FileDialog::None;
                if from == to {
                    return None;
                }
                self.busy = true;
                self.error = None;
                Some(Command::Files(FileCommand::Rename { from, to }))
            }
            FileIntent::Play(id) => self.apply_record_intent(RecordingIntent::Play(id), state),
            FileIntent::StopPlay => self.apply_record_intent(RecordingIntent::StopPlay, state),
        }
    }

    fn apply_record_intent(
        &mut self,
        intent: RecordingIntent,
        state: &mut DeviceState,
    ) -> Option<Command> {
        let command = state.recording.apply(intent, state.backed.recording)?;
        self.mark_playing(state.recording.playing);
        Some(Command::Recording(command))
    }
}

impl FilesService {
    pub(super) fn apply_file(
        &mut self,
        intent: FileIntent,
        state: &mut DeviceState,
    ) -> Option<Command> {
        self.page.apply_intent(intent, state)
    }

    pub(super) fn apply_listing_impl(&mut self, listing: FilesPageListing) {
        self.page.listing = listing;
        self.page.busy = false;
        self.page.loaded = true;
        self.page.error = None;
        self.page.invalid = false;
        self.page.mark_playing(listing.playing);
    }

    pub(super) fn apply_failure_impl(&mut self, failure: FilesFailure) {
        self.page.busy = false;
        self.page.error = Some(match failure {
            FilesFailure::Listing(error) => {
                self.page.loaded = true;
                error
            }
            FilesFailure::Operation(error) => error,
        });
    }

    pub(super) fn listing_target_impl(&self) -> Option<(FilePath, u16)> {
        Some((self.page.listing.path, self.page.listing.cursor))
    }

    pub(super) fn take_reload_impl(&mut self) -> Option<(FilePath, u16)> {
        self.page.reload.take()
    }

    pub(super) fn sync_playing_impl(&mut self, playing: Option<u8>) {
        self.page.mark_playing(playing);
    }

    pub(super) fn request_reload_impl(&mut self) {
        self.page.reload = Some((self.page.listing.path, self.page.listing.cursor));
        self.page.busy = true;
        self.page.error = None;
    }

    fn enter(&mut self) {
        self.page.reload = Some((self.page.listing.path, self.page.listing.cursor));
        self.page.busy = true;
        self.page.error = None;
        self.page.close_editor();
    }

    fn leave(&mut self) {
        self.page.reload = None;
        self.page.close_editor();
    }
}

impl LocalPage for FilesService {
    fn root(ctx: &crate::shared::snapshot::PageContext<'_>) -> impl iot_core::ui::Children {
        files::root(ctx)
    }

    fn publish(&self, pages: &mut PageSnapshot) {
        pages.files = self.page.snapshot();
    }

    fn focus(snapshot: &crate::shared::snapshot::FrameSnapshot) -> u16 {
        if snapshot.pages.files.focused {
            TAG_FIELD
        } else {
            0
        }
    }

    fn controllers(&mut self) -> impl Controller + '_ {
        &mut self.page.field
    }

    fn on_action(&mut self, tag: u16, value: u16, _state: &DeviceState) -> Option<BusinessIntent> {
        self.page.action(tag, value)
    }

    fn handle_event(&mut self, intent: GestureIntent, state: &DeviceState) -> Option<BusinessIntent>
    where
        Self: Sized,
    {
        self.page.event(intent, state)
    }

    fn on_target(
        &mut self,
        op: &InputIntent,
        state: &DeviceState,
        target: &Target,
    ) -> Option<BusinessIntent> {
        let intent = gesture::claim(op, target)?;
        self.page.event(intent, state)
    }

    fn on_enter(&mut self) {
        self.enter();
    }

    fn on_leave(&mut self) {
        self.leave();
    }

    fn descriptor() -> PageDescriptor {
        PageDescriptor::new(Self::view).with_repaints(Repaint::When(files::files_moved))
    }
}

const _: () = assert!(TAG_FIELD < dialog::OK);
