//! The Files page: its listing, its edit dialog and the commands a file action owes.

use crate::shared::intent::{
    BusinessIntent, FileIntent, GestureIntent, InputIntent, Key, MediaIntent, RecordingIntent,
};
use crate::shared::model::{
    Command, DeviceState, FILE_NAME_BYTES, FILE_ROWS, FileCommand, FileError, FilePath,
    LocalMediaKind, media_kind_for_path, recording_id_at,
};
use crate::shared::pages::files::{self, FileAction, TAG_FIELD, action_of};
use crate::shared::snapshot::{FileDialog, FileRow, FilesSnapshot, PageSnapshot};
use crate::shared::ui::interaction::controller::Controller;
use crate::shared::ui::interaction::scroll::DRAG_SLOP;
use crate::shared::ui::interaction::target::Target;
use crate::shared::ui::widgets::dialog;
use crate::shared::ui::widgets::keyboard::{self, Field};
use iot_core::drivers::input::GestureEvent;
use iot_core::ui::Layout;

use super::super::{LocalPage, PageDescriptor, Repaint};
use super::{FilesFailure, FilesPageListing, FilesService, join_visible};
use iot_ui_core::shared::pages::gesture;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RowAxis {
    Pending,
    Horizontal,
    Vertical,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RowTouch {
    id: u8,
    row: u8,
    x0: i16,
    y0: i16,
    base: i16,
    axis: RowAxis,
}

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
    row_open: Option<u8>,
    row_reveal: i16,
    row_drag: bool,
    row_settle: bool,
    settle_to: i16,
    menu_row: Option<u8>,
    menu_x: i16,
    menu_y: i16,
    marquee_offset: u16,
    marquee_ms: u16,
    touch: Option<RowTouch>,
    local_media: Option<FilePath>,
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
            row_open: None,
            row_reveal: 0,
            row_drag: false,
            row_settle: false,
            settle_to: 0,
            menu_row: None,
            menu_x: 0,
            menu_y: 0,
            marquee_offset: 0,
            marquee_ms: 0,
            touch: None,
            local_media: None,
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
        let local = self.local_media;
        for index in 0..usize::from(self.listing.row_count.min(FILE_ROWS as u8)) {
            let row = &mut self.listing.rows[index];
            let name = core::str::from_utf8(row.name()).unwrap_or("");
            let recorded = playing.is_some() && recording_id_at(path.as_str(), name) == playing;
            let local_active = local.is_some_and(|active| {
                !row.is_dir && join_visible(path.as_str(), name) == Some(active)
            });
            row.playing = row.playable && (recorded || local_active);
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
            row_open: self.row_open,
            row_reveal: self.row_reveal,
            row_drag: self.row_drag,
            row_settle: self.row_settle,
            menu_row: self.menu_row,
            menu_x: self.menu_x,
            menu_y: self.menu_y,
            marquee: self.marquee_active(),
            marquee_offset: if self.marquee_active() {
                self.marquee_offset
            } else {
                0
            },
        }
    }

    fn active_row(&self) -> Option<u8> {
        self.row_open.or(self.menu_row)
    }

    fn row_overflow(&self, index: u8) -> i32 {
        let Some(row) = self.row(index) else {
            return 0;
        };
        files::name_overflow(row.name(), row.is_dir, row.size)
    }

    fn marquee_active(&self) -> bool {
        self.active_row()
            .is_some_and(|index| self.row_overflow(index) > 0)
    }

    fn reset_marquee(&mut self) {
        self.marquee_offset = 0;
        self.marquee_ms = 0;
    }

    fn close_menu(&mut self) {
        self.menu_row = None;
        self.menu_x = 0;
        self.menu_y = 0;
        self.reset_marquee();
    }

    fn reset_row(&mut self) {
        self.row_open = None;
        self.row_reveal = 0;
        self.row_drag = false;
        self.row_settle = false;
        self.settle_to = 0;
        self.touch = None;
        self.reset_marquee();
    }

    fn close_overlays(&mut self) {
        self.close_menu();
        self.reset_row();
    }

    fn reveal_after(base: i16, dx: i32) -> i16 {
        (i32::from(base) - dx).clamp(0, i32::from(files::ACTIONS_W)) as i16
    }

    fn start_row_drag(&mut self, row: u8, base: i16, dx: i32) {
        if self.row_open != Some(row) {
            self.reset_marquee();
        }
        self.row_open = Some(row);
        self.row_reveal = Self::reveal_after(base, dx);
        self.row_drag = true;
        self.row_settle = false;
        self.settle_to = 0;
    }

    fn finish_row(&mut self, row: u8, reveal: i16) {
        let reveal = reveal.clamp(0, files::ACTIONS_W);
        if self.row_open != Some(row) {
            self.reset_marquee();
        }
        self.row_open = Some(row);
        self.row_reveal = reveal;
        self.row_drag = false;
        self.touch = None;
        let target = if reveal >= files::ACTIONS_W / 2 {
            files::ACTIONS_W
        } else {
            0
        };
        self.settle_to = target;
        if reveal == target {
            self.row_settle = false;
            if target == 0 {
                self.row_open = None;
                self.reset_marquee();
            }
        } else {
            self.row_settle = true;
        }
    }

    fn begin_rename(&mut self, index: u8) -> Option<BusinessIntent> {
        let row = self.row(index)?;
        let mut seed = [0u8; FILE_NAME_BYTES];
        let name = row.name();
        let len = name.len().min(FILE_NAME_BYTES);
        seed[..len].copy_from_slice(&name[..len]);
        self.open_editor(FileDialog::Rename(index), &seed[..len]);
        None
    }

    fn begin_delete(&mut self, index: u8) -> Option<BusinessIntent> {
        if self.row(index).is_some() {
            self.close_overlays();
            self.dialog = FileDialog::Delete(index);
        }
        None
    }

    fn raw_gesture(&mut self, event: &GestureEvent, layout: &Layout) -> bool {
        if self.field.focused() || self.dialog != FileDialog::None || self.menu_row.is_some() {
            return false;
        }
        match *event {
            GestureEvent::Press { id, x, y } => {
                self.touch = None;
                let tag = layout.at(i32::from(x), i32::from(y)).unwrap_or(0);
                let Some(row) = files::row_of_tag(tag) else {
                    return false;
                };
                let base = if self.row_open == Some(row) {
                    self.row_reveal
                } else {
                    0
                };
                self.touch = Some(RowTouch {
                    id,
                    row,
                    x0: i16::try_from(x).unwrap_or(i16::MAX),
                    y0: i16::try_from(y).unwrap_or(i16::MAX),
                    base,
                    axis: RowAxis::Pending,
                });
                true
            }
            GestureEvent::Drag { id, x, y, .. } => {
                let Some(mut touch) = self.touch else {
                    return false;
                };
                if touch.id != id {
                    return false;
                }
                let dx = i32::from(x) - i32::from(touch.x0);
                let dy = i32::from(y) - i32::from(touch.y0);
                match touch.axis {
                    RowAxis::Pending => {
                        if dx.abs() < i32::from(DRAG_SLOP) && dy.abs() < i32::from(DRAG_SLOP) {
                            return true;
                        }
                        if dx.abs() >= dy.abs() {
                            touch.axis = RowAxis::Horizontal;
                            self.touch = Some(touch);
                            self.start_row_drag(touch.row, touch.base, dx);
                        } else {
                            touch.axis = RowAxis::Vertical;
                            self.touch = Some(touch);
                        }
                        true
                    }
                    RowAxis::Horizontal => {
                        self.start_row_drag(touch.row, touch.base, dx);
                        true
                    }
                    RowAxis::Vertical => true,
                }
            }
            GestureEvent::Swipe {
                id,
                x,
                y,
                end_x,
                end_y,
                ..
            } => {
                if let Some(touch) = self.touch.take() {
                    if touch.id != id {
                        return false;
                    }
                    let dx = i32::from(end_x) - i32::from(touch.x0);
                    let dy = i32::from(end_y) - i32::from(touch.y0);
                    match touch.axis {
                        RowAxis::Vertical => return true,
                        RowAxis::Pending if dx.abs() < dy.abs() => return true,
                        RowAxis::Pending | RowAxis::Horizontal => {
                            let reveal = Self::reveal_after(touch.base, dx);
                            self.finish_row(touch.row, reveal);
                            return true;
                        }
                    }
                }
                let dx = i32::from(end_x) - i32::from(x);
                let dy = i32::from(end_y) - i32::from(y);
                if dx == 0 || dx.abs() < dy.abs() {
                    return false;
                }
                let tag = layout.at(i32::from(x), i32::from(y)).unwrap_or(0);
                let Some(row) = files::row_of_tag(tag) else {
                    return false;
                };
                let base = if self.row_open == Some(row) {
                    self.row_reveal
                } else {
                    0
                };
                let reveal = Self::reveal_after(base, dx);
                self.finish_row(row, reveal);
                true
            }
            GestureEvent::Tap { id, x, y, .. } => {
                if let Some(touch) = self.touch.take()
                    && touch.id == id
                    && touch.axis != RowAxis::Pending
                {
                    if touch.axis == RowAxis::Horizontal {
                        let reveal = self.row_reveal;
                        self.finish_row(touch.row, reveal);
                    }
                    return true;
                }
                let tag = layout.at(i32::from(x), i32::from(y)).unwrap_or(0);
                let open = self.row_open.is_some() || self.row_reveal != 0;
                if !open {
                    return false;
                }
                self.reset_row();
                !matches!(
                    files::action_of(tag),
                    Some(
                        FileAction::Rename(_)
                            | FileAction::Delete(_)
                            | FileAction::Refresh
                            | FileAction::Up
                            | FileAction::NewFolder
                            | FileAction::PrevPage
                            | FileAction::NextPage,
                    )
                )
            }
            GestureEvent::LongPress { id: _, x, y, .. } => {
                self.touch = None;
                let tag = layout.at(i32::from(x), i32::from(y)).unwrap_or(0);
                let Some(row) = files::row_of_tag(tag) else {
                    return false;
                };
                self.close_overlays();
                self.menu_row = Some(row);
                self.menu_x = i16::try_from(x).unwrap_or(i16::MAX);
                self.menu_y = i16::try_from(y).unwrap_or(i16::MAX);
                true
            }
            GestureEvent::Ghost => false,
        }
    }

    fn tick(&mut self, step_ms: u16) {
        if self.row_settle && self.row_open.is_some() {
            let step = i32::from(step_ms.max(1));
            let delta = i32::from(self.settle_to) - i32::from(self.row_reveal);
            let travel = step.min(delta.abs());
            if delta > 0 {
                self.row_reveal += travel as i16;
            } else if delta < 0 {
                self.row_reveal -= travel as i16;
            }
            if self.row_reveal == self.settle_to {
                self.row_settle = false;
                if self.settle_to == 0 {
                    self.row_open = None;
                    self.reset_marquee();
                }
            }
        }
        let Some(active) = self.active_row() else {
            self.reset_marquee();
            return;
        };
        if self.row_overflow(active) <= 0 {
            self.marquee_offset = 0;
            self.marquee_ms = 0;
            return;
        }
        self.marquee_ms = self.marquee_ms.saturating_add(step_ms);
        let span = self
            .row(active)
            .map(|row| files::marquee_span(row.name()))
            .unwrap_or(1);
        while self.marquee_ms >= files::MARQUEE_MS {
            self.marquee_ms -= files::MARQUEE_MS;
            self.marquee_offset = (self.marquee_offset + 1) % span;
        }
    }

    fn open_editor(&mut self, dialog: FileDialog, seed: &[u8]) {
        self.close_overlays();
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
        self.close_overlays();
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

    fn action(&mut self, tag: u16, value: u16) -> Option<BusinessIntent> {
        let action = action_of(tag)?;
        if self.busy && !matches!(action, FileAction::DialogCancel) {
            return None;
        }
        match action {
            FileAction::Refresh => {
                self.close_overlays();
                self.emit(FileIntent::Refresh)
            }
            FileAction::Up => {
                self.close_overlays();
                self.emit(FileIntent::Up)
            }
            FileAction::NewFolder => {
                self.open_editor(FileDialog::NewFolder, b"");
                None
            }
            FileAction::PrevPage => {
                self.close_overlays();
                self.emit(FileIntent::PrevPage)
            }
            FileAction::NextPage => {
                self.close_overlays();
                self.emit(FileIntent::NextPage)
            }
            FileAction::Row(index) => {
                if self.row_open.is_some() {
                    let same = self.row_open == Some(index) && self.row_reveal > 0;
                    self.reset_row();
                    if same {
                        return None;
                    }
                }
                self.enter_row(index)
            }
            FileAction::Delete(index) => self.begin_delete(index),
            FileAction::Rename(index) => {
                self.close_overlays();
                self.begin_rename(index)
            }
            FileAction::MenuRow => {
                let row = self.menu_row;
                self.close_menu();
                match (row, value) {
                    (Some(row), 0) => self.begin_rename(row),
                    (Some(row), 1) => self.begin_delete(row),
                    _ => None,
                }
            }
            FileAction::MenuDismiss => {
                self.close_menu();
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

    fn enter_row(&self, index: u8) -> Option<BusinessIntent> {
        let row = self.row(index)?;
        let name = core::str::from_utf8(row.name()).ok()?;
        if row.is_dir || recording_id_at(self.path(), name).is_some() {
            return self.emit(FileIntent::Enter(index));
        }
        let path = join_visible(self.path(), name)?;
        match media_kind_for_path(path.as_str()) {
            LocalMediaKind::Text => Some(BusinessIntent::Media(MediaIntent::OpenText(path))),
            LocalMediaKind::Music => Some(BusinessIntent::Media(MediaIntent::PlayMusic(path))),
            LocalMediaKind::Video => Some(BusinessIntent::Media(MediaIntent::PlayVideo(path))),
            LocalMediaKind::None => None,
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
                } else if let Some(id) = core::str::from_utf8(row.name())
                    .ok()
                    .and_then(|name| recording_id_at(self.path(), name))
                {
                    let intent = if state.recording.playing == Some(id) {
                        RecordingIntent::StopPlay
                    } else {
                        RecordingIntent::Play(id)
                    };
                    self.apply_record_intent(intent, state)
                } else {
                    let name = core::str::from_utf8(row.name()).ok()?;
                    let path = join_visible(self.path(), name)?;
                    let kind = media_kind_for_path(path.as_str());
                    if kind == LocalMediaKind::None {
                        return None;
                    }
                    super::super::media::MediaService::open(state, kind, path)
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
                if state.local_media.protects_path(path.as_str()) {
                    self.dialog = FileDialog::None;
                    self.busy = false;
                    self.error = Some(FileError::Busy);
                    return None;
                }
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
                if state.local_media.protects_path(from.as_str()) {
                    self.busy = false;
                    self.error = Some(FileError::Busy);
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
        let command = self.page.apply_intent(intent, state);
        let local = state
            .local_media
            .is_busy()
            .then_some(state.local_media.path);
        self.page.local_media = local;
        self.page.mark_playing(state.recording.playing);
        command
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

    pub(super) fn sync_media_impl(&mut self, path: Option<FilePath>) {
        self.page.local_media = path;
        self.page.mark_playing(self.page.listing.playing);
    }

    pub(super) fn request_reload_impl(&mut self) {
        self.page.close_overlays();
        self.page.reload = Some((self.page.listing.path, self.page.listing.cursor));
        self.page.busy = true;
        self.page.error = None;
    }

    fn enter(&mut self) {
        self.page.close_overlays();
        self.page.reload = Some((self.page.listing.path, self.page.listing.cursor));
        self.page.busy = true;
        self.page.error = None;
        self.page.close_editor();
    }

    fn leave(&mut self) {
        self.page.reload = None;
        self.page.close_editor();
        self.page.close_overlays();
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
        if let iot_core::drivers::input::InputEvent::Gesture(event) = &op.event
            && self.page.raw_gesture(event, target.layout())
        {
            return None;
        }
        let intent = gesture::claim(op, target)?;
        self.page.event(intent, state)
    }

    fn tick(&mut self, step_ms: u16) {
        self.page.tick(step_ms);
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
