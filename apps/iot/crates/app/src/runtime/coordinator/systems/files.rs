//! The file store's side of a frame: every SD operation runs on the coordinator tick, and the
//! page only ever receives the bounded result.

use alloc::vec::Vec;
use core::any::TypeId;

use crate::runtime::feature::files::FilesHub;
use crate::runtime::system::System;
use crate::services::files::{FilesFailure, FilesPageListing, FilesRow};
use crate::shared::model::{
    Command, FILE_NAME_BYTES, FILE_ROWS, FileCommand, FileError, FilePath, media_kind_for_name,
    recording_id_at,
};
use crate::state::DeviceManager;

const COMMAND_SLOTS: usize = 8;

pub(crate) struct FilesSystem {
    hub: &'static FilesHub,
    commands: Vec<FileCommand>,
}

impl FilesSystem {
    pub(crate) fn new(hub: &'static FilesHub) -> Self {
        Self {
            hub,
            commands: Vec::new(),
        }
    }

    fn list(&self, manager: &mut DeviceManager, path: FilePath, cursor: u16) {
        let playing = manager.state_ref().recording.playing;
        match list_page(self.hub, path, cursor, playing) {
            Ok(listing) => manager.apply_files_listing(listing),
            Err(code) => {
                manager.apply_files_failure(FilesFailure::Listing(FileError::from_code(code)))
            }
        }
    }

    fn refresh(&self, manager: &mut DeviceManager) {
        if let Some((path, cursor)) = manager.files_listing_target() {
            self.list(manager, path, cursor);
        }
    }

    fn finish(&self, manager: &mut DeviceManager, result: Result<(), &'static str>) {
        match result {
            Ok(()) => self.refresh(manager),
            Err(code) => {
                manager.apply_files_failure(FilesFailure::Operation(FileError::from_code(code)))
            }
        }
    }

    fn run(&self, manager: &mut DeviceManager, command: FileCommand) {
        match command {
            FileCommand::List { path, cursor } => self.list(manager, path, cursor),
            FileCommand::Delete { path } => {
                let result = self.hub.delete(path.as_str());
                self.finish(manager, result);
            }
            FileCommand::Mkdir { path } => {
                let result = self.hub.mkdir(path.as_str());
                self.finish(manager, result);
            }
            FileCommand::Rename { from, to } => {
                let result = self.hub.rename(from.as_str(), to.as_str());
                self.finish(manager, result);
            }
        }
    }
}

fn list_page(
    hub: &FilesHub,
    path: FilePath,
    cursor: u16,
    playing: Option<u8>,
) -> Result<FilesPageListing, &'static str> {
    let mut start = usize::from(cursor);
    let mut listed = hub.list(path.as_str(), start, FILE_ROWS)?;
    let total = listed.total;
    // A deletion on the last page leaves the cursor past the new end; show the last page.
    if listed.entries.is_empty() && total > 0 && start > 0 {
        start = ((total - 1) / FILE_ROWS) * FILE_ROWS;
        listed = hub.list(path.as_str(), start, FILE_ROWS)?;
    }
    let mut rows = [FilesRow::default(); FILE_ROWS];
    let count = listed.entries.len().min(FILE_ROWS);
    for (row, entry) in rows.iter_mut().zip(listed.entries.iter()) {
        row.set_name(&entry.name);
        row.is_dir = entry.is_dir;
        row.size = entry.size;
        row.playable = !entry.is_dir
            && (recording_id_at(path.as_str(), &entry.name).is_some()
                || media_kind_for_name(&entry.name) != crate::shared::model::LocalMediaKind::None);
    }
    let (has_space, space_total, space_free) = match listed.space {
        Some(space) if space.free_bytes.is_some() => {
            (true, space.total_bytes, space.free_bytes.unwrap_or(0))
        }
        _ => (false, 0, 0),
    };
    let cursor = start.min(u16::MAX as usize) as u16;
    Ok(FilesPageListing {
        path,
        cursor,
        rows,
        row_count: count as u8,
        total: total.min(u16::MAX as usize) as u16,
        has_space,
        space_total,
        space_free,
        playing,
    })
}

impl System for FilesSystem {
    fn tick(&mut self, manager: &mut DeviceManager, _now_ms: u32) {
        let playing = manager.state_ref().recording.playing;
        manager.sync_files_playing(playing);
        if !manager.state_ref().backed.files {
            self.commands.clear();
            return;
        }
        if let Some((path, cursor)) = manager.take_files_reload() {
            self.list(manager, path, cursor);
        }
        let commands = core::mem::take(&mut self.commands);
        for command in commands {
            self.run(manager, command);
        }
    }

    fn takes(&self) -> Option<TypeId> {
        Some(TypeId::of::<FileCommand>())
    }

    fn take(&mut self, command: &mut Option<Command>) {
        match command.take() {
            Some(Command::Files(command)) => {
                if self.commands.len() >= COMMAND_SLOTS {
                    self.commands.remove(0);
                    log::warn!("[FILES] command queue full; dropped the oldest request");
                }
                self.commands.push(command);
            }
            other => *command = other,
        }
    }
}

#[cfg(all(test, feature = "localpage"))]
mod tests {
    use alloc::boxed::Box;

    use super::*;
    use crate::runtime::coordinator::systems::RecordingSystem;
    use crate::runtime::feature::recording::RecordingHub;
    use crate::runtime::feature::storage::SharedStorage;
    use crate::shared::intent::{BusinessIntent, FileIntent, NavigationIntent};
    use crate::shared::route::PageId;
    use crate::shared::snapshot::FilesSnapshot;
    use crate::state::{Backed, Boot};
    use iot_core::drivers::recording::TfStore;
    use iot_core::drivers::storage::{MemoryStorage, Storage};

    fn new_storage(total: u64) -> SharedStorage {
        SharedStorage::new(Box::new(MemoryStorage::new(total)))
    }

    fn files_hub(storage: SharedStorage) -> &'static FilesHub {
        FilesHub::shared(storage, None)
    }

    fn files_manager(files: bool) -> DeviceManager {
        let mut manager = DeviceManager::boot(Boot {
            backed: Backed {
                files,
                ..Backed::NONE
            },
            ..Boot::default()
        });
        if files {
            manager.apply_business(BusinessIntent::Navigation(NavigationIntent::Go(
                PageId::Files.code(),
            )));
        }
        manager
    }

    fn view(manager: &DeviceManager) -> FilesSnapshot {
        manager.services().snapshot(PageId::Files).files
    }

    fn deliver(system: &mut FilesSystem, command: Option<Command>) {
        let mut command = command;
        system.take(&mut command);
        assert!(command.is_none(), "the files system left {command:?}");
    }

    fn path(text: &str) -> FilePath {
        FilePath::parse(text).expect("valid fixture path")
    }

    fn name_of(name: &str) -> ([u8; FILE_NAME_BYTES], u8) {
        let mut bytes = [0u8; FILE_NAME_BYTES];
        let len = name.len().min(FILE_NAME_BYTES);
        bytes[..len].copy_from_slice(&name.as_bytes()[..len]);
        (bytes, len as u8)
    }

    fn recording_hub(storage: SharedStorage) -> &'static RecordingHub {
        let store = TfStore::open(storage).expect("memory storage opens");
        RecordingHub::shared(Box::new(store))
    }

    #[test]
    fn the_page_reload_lists_and_paginates_through_the_system() {
        let storage = new_storage(1024 * 1024);
        let mut seed = storage;
        for index in 0..8 {
            seed.write(&format!("f{index}.txt"), 0, b"x").unwrap();
        }
        let hub = files_hub(storage);
        let mut manager = files_manager(true);
        let mut system = FilesSystem::new(hub);

        system.tick(&mut manager, 0);
        let initial = view(&manager);
        assert_eq!(initial.path.as_str(), "");
        assert_eq!(initial.row_count, 3);
        assert_eq!(initial.total, 8);
        assert_eq!(initial.page, 0);
        assert_eq!(initial.pages, 3);
        assert!(!initial.can_prev);
        assert!(initial.can_next);
        assert!(initial.loaded);
        assert!(!initial.busy);
        assert!(initial.has_space);
        assert_eq!(initial.rows[0].name(), b"f0.txt");

        let command = manager.apply_business(BusinessIntent::Files(FileIntent::NextPage));
        deliver(&mut system, command);
        system.tick(&mut manager, 0);
        let second = view(&manager);
        assert_eq!(second.page, 1);
        assert!(second.can_prev);
        assert!(second.can_next);
        assert_eq!(second.row_count, 3);
        assert_eq!(second.rows[0].name(), b"f3.txt");
        assert_eq!(second.rows[2].name(), b"f5.txt");

        let command = manager.apply_business(BusinessIntent::Files(FileIntent::NextPage));
        deliver(&mut system, command);
        system.tick(&mut manager, 0);
        let last = view(&manager);
        assert_eq!(last.page, 2);
        assert!(last.can_prev);
        assert!(!last.can_next);
        assert_eq!(last.row_count, 2);
        assert_eq!(last.rows[0].name(), b"f6.txt");
        assert_eq!(last.rows[1].name(), b"f7.txt");

        let command = manager.apply_business(BusinessIntent::Files(FileIntent::PrevPage));
        deliver(&mut system, command);
        system.tick(&mut manager, 0);
        assert_eq!(view(&manager).page, 1);

        let command = manager.apply_business(BusinessIntent::Files(FileIntent::Refresh));
        deliver(&mut system, command);
        system.tick(&mut manager, 0);
        assert_eq!(view(&manager).rows[0].name(), b"f3.txt");
    }

    #[test]
    fn listing_marks_known_media_files_playable_and_leaves_other_files_plain() {
        let storage = new_storage(1024 * 1024);
        let mut seed = storage;
        for name in ["a.mp3", "b.TXT", "c.mjpeg", "d.bin", "e.vlr"] {
            seed.write(name, 0, b"x").unwrap();
        }
        let hub = files_hub(storage);
        let mut manager = files_manager(true);
        let mut system = FilesSystem::new(hub);
        system.tick(&mut manager, 0);
        let listed = view(&manager);
        assert_eq!(listed.row_count, 3);
        assert!(listed.rows[0].playable, "a.mp3");
        assert!(listed.rows[1].playable, "b.TXT");
        assert!(listed.rows[2].playable, "c.mjpeg");
        let command = manager.apply_business(BusinessIntent::Files(FileIntent::NextPage));
        deliver(&mut system, command);
        system.tick(&mut manager, 0);
        let listed = view(&manager);
        assert_eq!(listed.row_count, 2);
        assert!(!listed.rows[0].playable, "d.bin");
        assert!(!listed.rows[1].playable, "e.vlr");
    }

    #[test]
    fn removing_the_last_row_of_the_last_page_steps_back_to_the_previous_page() {
        let mut storage = new_storage(1024 * 1024);
        let mut seed = storage;
        for index in 0..7 {
            seed.write(&format!("f{index}.txt"), 0, b"x").unwrap();
        }
        let hub = files_hub(storage);
        let mut manager = files_manager(true);
        let mut system = FilesSystem::new(hub);
        system.tick(&mut manager, 0);
        for _ in 0..2 {
            let command = manager.apply_business(BusinessIntent::Files(FileIntent::NextPage));
            deliver(&mut system, command);
            system.tick(&mut manager, 0);
        }
        assert_eq!(view(&manager).page, 2);
        assert_eq!(view(&manager).row_count, 1);

        let command = manager.apply_business(BusinessIntent::Files(FileIntent::Delete(0)));
        deliver(&mut system, command);
        system.tick(&mut manager, 0);
        let after = view(&manager);
        assert_eq!(after.page, 1);
        assert_eq!(after.total, 6);
        assert_eq!(after.row_count, 3);
        assert!(after.can_prev);
        assert!(!after.can_next);
        assert_eq!(after.rows[2].name(), b"f5.txt");
        assert!(storage.stat("f6.txt").is_err());
    }

    #[test]
    fn mkdir_rename_and_delete_refresh_the_listing_and_report_failures() {
        let mut storage = new_storage(1024 * 1024);
        let mut seed = storage;
        seed.write("a.txt", 0, b"hello").unwrap();
        let hub = files_hub(storage);
        let mut manager = files_manager(true);
        let mut system = FilesSystem::new(hub);
        system.tick(&mut manager, 0);
        assert_eq!(view(&manager).row_count, 1);

        let (name, len) = name_of("dir");
        let command =
            manager.apply_business(BusinessIntent::Files(FileIntent::NewFolder { name, len }));
        assert!(matches!(
            command,
            Some(Command::Files(FileCommand::Mkdir { .. }))
        ));
        deliver(&mut system, command);
        system.tick(&mut manager, 0);
        let listed = view(&manager);
        assert_eq!(listed.total, 2);
        assert!(listed.rows[0].is_dir);
        assert_eq!(listed.rows[0].name(), b"dir");
        assert_eq!(listed.rows[1].name(), b"a.txt");
        assert!(storage.stat("dir").unwrap().is_dir);

        let (name, len) = name_of("b.txt");
        let command = manager.apply_business(BusinessIntent::Files(FileIntent::Rename {
            index: 1,
            name,
            len,
        }));
        deliver(&mut system, command);
        system.tick(&mut manager, 0);
        let listed = view(&manager);
        assert_eq!(listed.rows[1].name(), b"b.txt");
        assert!(storage.stat("a.txt").is_err());
        assert_eq!(storage.stat("b.txt").unwrap().size, 5);

        let command = manager.apply_business(BusinessIntent::Files(FileIntent::Delete(1)));
        deliver(&mut system, command);
        system.tick(&mut manager, 0);
        let listed = view(&manager);
        assert_eq!(listed.total, 1);
        assert_eq!(listed.rows[0].name(), b"dir");
        assert!(storage.stat("b.txt").is_err());

        let (name, len) = name_of("dir");
        let command =
            manager.apply_business(BusinessIntent::Files(FileIntent::NewFolder { name, len }));
        deliver(&mut system, command);
        system.tick(&mut manager, 0);
        let failed = view(&manager);
        assert!(!failed.busy);
        assert_eq!(failed.error, Some(FileError::AlreadyExists));
        assert_eq!(failed.total, 1);

        let missing = FileCommand::Delete {
            path: path("missing.txt"),
        };
        deliver(&mut system, Some(Command::Files(missing)));
        system.tick(&mut manager, 0);
        assert_eq!(view(&manager).error, Some(FileError::NoSuchFile));

        let missing = FileCommand::Rename {
            from: path("missing.txt"),
            to: path("x.txt"),
        };
        deliver(&mut system, Some(Command::Files(missing)));
        system.tick(&mut manager, 0);
        assert_eq!(view(&manager).error, Some(FileError::NoSuchFile));
        assert_eq!(view(&manager).total, 1);
    }

    #[test]
    fn the_command_queue_is_bounded_and_keeps_the_newest_requests() {
        let mut storage = new_storage(1024 * 1024);
        let mut seed = storage;
        for index in 0..9 {
            seed.write(&format!("f{index}.txt"), 0, b"x").unwrap();
        }
        let hub = files_hub(storage);
        let mut manager = files_manager(true);
        let mut system = FilesSystem::new(hub);
        for index in 0..9 {
            let command = Some(Command::Files(FileCommand::Delete {
                path: path(&format!("f{index}.txt")),
            }));
            deliver(&mut system, command);
        }
        assert_eq!(system.commands.len(), COMMAND_SLOTS);
        system.tick(&mut manager, 0);
        assert!(system.commands.is_empty());
        assert!(
            storage.stat("f0.txt").is_ok(),
            "the oldest request should have been dropped"
        );
        for index in 1..9 {
            assert!(storage.stat(&format!("f{index}.txt")).is_err());
        }
    }

    #[test]
    fn without_the_files_capability_the_system_drops_commands_and_touches_no_storage() {
        let mut storage = new_storage(1024 * 1024);
        let mut seed = storage;
        seed.write("keep.txt", 0, b"x").unwrap();
        let hub = files_hub(storage);
        let mut manager = files_manager(false);
        let mut system = FilesSystem::new(hub);
        deliver(
            &mut system,
            Some(Command::Files(FileCommand::Delete {
                path: path("keep.txt"),
            })),
        );
        assert_eq!(system.commands.len(), 1);
        system.tick(&mut manager, 0);
        assert!(system.commands.is_empty());
        assert!(storage.stat("keep.txt").is_ok());
        let listed = view(&manager);
        assert!(!listed.loaded);
        assert_eq!(listed.error, None);
    }

    #[test]
    fn deleting_a_saved_recording_routes_through_the_recording_system_and_refreshes_files() {
        let mut storage = new_storage(1024 * 1024);
        let recordings = recording_hub(storage);
        recordings.start().expect("a free slot");
        recordings.append(&[1, 2, 3, 4], 20).expect("a frame fits");
        let saved = recordings.stop().expect("stops").expect("saved");
        assert_eq!(saved.id, 0);
        let hub = FilesHub::shared(storage, Some(recordings));

        let mut manager = DeviceManager::boot(Boot {
            backed: Backed {
                files: true,
                recording: true,
                ..Backed::NONE
            },
            ..Boot::default()
        });
        manager.apply_business(BusinessIntent::Navigation(NavigationIntent::Go(
            PageId::Files.code(),
        )));
        let mut files = FilesSystem::new(hub);
        let mut recorder = RecordingSystem::new(Some(recordings), None);
        recorder.tick(&mut manager, 0);
        files.tick(&mut manager, 0);
        assert_eq!(view(&manager).rows[0].name(), b"recordings");

        let command = manager.apply_business(BusinessIntent::Files(FileIntent::Enter(0)));
        deliver(&mut files, command);
        files.tick(&mut manager, 0);
        let listed = view(&manager);
        assert_eq!(listed.path.as_str(), "recordings");
        assert_eq!(listed.rows[0].name(), b"recording-0.vlr");
        assert!(listed.rows[0].playable);
        assert!(manager.state_ref().recording.contains(0));

        let command = manager.apply_business(BusinessIntent::Files(FileIntent::Delete(0)));
        assert!(matches!(
            command,
            Some(Command::Recording(
                crate::shared::model::RecordingCommand::Delete(0)
            ))
        ));
        let mut command = command;
        recorder.take(&mut command);
        assert!(command.is_none());
        recorder.tick(&mut manager, 0);
        assert!(recordings.recordings().is_empty());
        assert!(storage.stat("recordings/recording-0.vlr").is_err());
        assert!(manager.state_ref().recording.items().is_empty());

        files.tick(&mut manager, 0);
        let after = view(&manager);
        assert_eq!(after.total, 0);
        assert_eq!(after.row_count, 0);
        assert_eq!(after.error, None);
        assert!(!after.busy);
    }

    #[test]
    fn active_recordings_and_protected_logs_report_busy_and_survive() {
        let mut storage = new_storage(1024 * 1024);
        let recordings = recording_hub(storage);
        recordings.start().expect("a free slot");
        let hub = FilesHub::shared(storage, Some(recordings));
        let mut manager = DeviceManager::boot(Boot {
            backed: Backed {
                files: true,
                recording: true,
                ..Backed::NONE
            },
            ..Boot::default()
        });
        manager.apply_business(BusinessIntent::Navigation(NavigationIntent::Go(
            PageId::Files.code(),
        )));
        let mut system = FilesSystem::new(hub);
        system.tick(&mut manager, 0);
        let command = manager.apply_business(BusinessIntent::Files(FileIntent::Enter(0)));
        deliver(&mut system, command);
        system.tick(&mut manager, 0);
        assert_eq!(view(&manager).rows[0].name(), b"recording-0.vlr");
        assert!(!manager.state_ref().recording.contains(0));

        let command = manager.apply_business(BusinessIntent::Files(FileIntent::Delete(0)));
        assert!(matches!(
            command,
            Some(Command::Files(FileCommand::Delete { .. }))
        ));
        deliver(&mut system, command);
        system.tick(&mut manager, 0);
        let busy = view(&manager);
        assert_eq!(busy.error, Some(FileError::Busy));
        assert_eq!(busy.row_count, 1);
        assert!(storage.stat("recordings/recording-0.vlr").is_ok());
        assert!(recordings.stop().is_ok());

        let mut logs = new_storage(1024 * 1024);
        let mut seed = logs;
        seed.mkdir("logs").unwrap();
        seed.write("logs/system.log", 0, b"line\n").unwrap();
        let hub = files_hub(logs);
        hub.protect_writer("logs/system.log").unwrap();
        let mut manager = files_manager(true);
        let mut system = FilesSystem::new(hub);
        system.tick(&mut manager, 0);
        let command = manager.apply_business(BusinessIntent::Files(FileIntent::Enter(0)));
        deliver(&mut system, command);
        system.tick(&mut manager, 0);
        assert_eq!(view(&manager).rows[0].name(), b"system.log");
        let command = manager.apply_business(BusinessIntent::Files(FileIntent::Delete(0)));
        deliver(&mut system, command);
        system.tick(&mut manager, 0);
        let busy = view(&manager);
        assert_eq!(busy.error, Some(FileError::Busy));
        assert!(logs.stat("logs/system.log").is_ok());

        hub.unprotect_writer("logs/system.log").unwrap();
        let command = manager.apply_business(BusinessIntent::Files(FileIntent::Delete(0)));
        deliver(&mut system, command);
        system.tick(&mut manager, 0);
        assert_eq!(view(&manager).total, 0);
        assert!(logs.stat("logs/system.log").is_err());
    }
}

const _: () = assert!(FILE_NAME_BYTES <= u8::MAX as usize);
