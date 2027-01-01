//! File management over the shared storage: path safety, cached capacity, upload staging and
//! guards that keep the active recording and in-flight uploads from being removed.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cmp::Ordering;

use iot_core::drivers::storage::{
    FileTime, Storage, StorageError, StorageSpace, validate_name, validate_path,
};

use crate::runtime::feature::recording::RecordingHub;
use crate::runtime::feature::storage::{SharedStorage, SpinCell};

/// One transfer frame: `[lane, flags, id u32 BE, total u32 BE, offset u32 BE, payload]`.
pub const FILE_HEADER: usize = 14;
pub const LANE_FILES_OUT: u8 = 0x18;
pub const LANE_FILES_IN: u8 = 0x19;
pub const FILE_FLAG_FIN: u8 = 1;
pub const FILE_CHUNK_BYTES: usize = 2 * 1024;
/// Downloads keep at most this many bytes unacknowledged on the wire.
pub const FILE_WINDOW_BYTES: usize = FILE_CHUNK_BYTES * 4;
pub const FILE_LIST_LIMIT: usize = 50;
pub const FILE_LIST_MAX: usize = 100;
const MAX_PART_ATTEMPTS: u8 = 64;

/// Writes the fixed transfer header for a file frame.
pub fn file_header(out: &mut [u8], lane: u8, flags: u8, transfer: u32, total: u32, offset: u32) {
    out[0] = lane;
    out[1] = flags;
    out[2..6].copy_from_slice(&transfer.to_be_bytes());
    out[6..10].copy_from_slice(&total.to_be_bytes());
    out[10..14].copy_from_slice(&offset.to_be_bytes());
}

/// A parsed incoming transfer frame.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FileFrame<'a> {
    pub flags: u8,
    pub transfer: u32,
    pub total: u32,
    pub offset: u32,
    pub payload: &'a [u8],
}

pub fn parse_file_frame(bytes: &[u8]) -> Option<FileFrame<'_>> {
    if bytes.len() < FILE_HEADER || bytes[0] != LANE_FILES_IN {
        return None;
    }
    let transfer = u32::from_be_bytes([bytes[2], bytes[3], bytes[4], bytes[5]]);
    let total = u32::from_be_bytes([bytes[6], bytes[7], bytes[8], bytes[9]]);
    let offset = u32::from_be_bytes([bytes[10], bytes[11], bytes[12], bytes[13]]);
    Some(FileFrame {
        flags: bytes[1],
        transfer,
        total,
        offset,
        payload: &bytes[FILE_HEADER..],
    })
}

/// The browser-facing shape of one directory entry.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct FileInfo {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    pub modified: Option<FileTime>,
}

#[derive(Debug)]
pub struct FileListing {
    pub entries: Vec<FileInfo>,
    pub next: Option<usize>,
    pub total: usize,
    pub space: Option<StorageSpace>,
}

#[derive(Debug)]
pub struct DownloadStart {
    pub transfer: u32,
    pub path: String,
    pub size: u32,
}

#[derive(Debug)]
pub struct UploadStart {
    pub transfer: u32,
    pub dir: String,
    pub name: String,
    pub target: String,
    pub total: u32,
}

#[derive(Debug)]
pub enum UploadStep {
    Progress {
        transfer: u32,
        received: u32,
        total: u32,
    },
    Done {
        transfer: u32,
        path: String,
        size: u32,
    },
}

struct ActiveUpload {
    transfer: u32,
    part: String,
    target: String,
    overwrite: bool,
    received: u32,
    total: u32,
}

#[derive(Default)]
struct FilesState {
    space: Option<StorageSpace>,
    uploads: Vec<ActiveUpload>,
    downloads: Vec<u32>,
    writers: Vec<String>,
    next_transfer: u32,
}

pub struct FilesHub {
    storage: SharedStorage,
    recording: Option<&'static RecordingHub>,
    state: SpinCell<FilesState>,
}

impl FilesHub {
    pub fn new(storage: SharedStorage, recording: Option<&'static RecordingHub>) -> Self {
        Self {
            storage,
            recording,
            state: SpinCell::new(FilesState::default()),
        }
    }

    pub fn shared(
        storage: SharedStorage,
        recording: Option<&'static RecordingHub>,
    ) -> &'static Self {
        alloc::boxed::Box::leak(alloc::boxed::Box::new(Self::new(storage, recording)))
    }

    fn allocate_transfer(&self) -> u32 {
        self.state.with(|state| {
            loop {
                state.next_transfer = state.next_transfer.wrapping_add(1);
                if state.next_transfer == 0 {
                    continue;
                }
                if state
                    .uploads
                    .iter()
                    .all(|upload| upload.transfer != state.next_transfer)
                    && !state.downloads.contains(&state.next_transfer)
                {
                    return state.next_transfer;
                }
            }
        })
    }

    fn active_recording(&self) -> Option<String> {
        self.recording.and_then(RecordingHub::active_path)
    }

    fn upload_overlaps(&self, path: &str) -> bool {
        self.state.with(|state| {
            state.uploads.iter().any(|upload| {
                paths_overlap(path, &upload.part) || paths_overlap(path, &upload.target)
            })
        })
    }

    fn writer_overlaps(&self, path: &str) -> bool {
        self.state.with(|state| {
            state
                .writers
                .iter()
                .any(|writer| paths_overlap(path, writer))
        })
    }

    /// Marks a long-lived writer path as owned, so delete, rename and uploads cannot pull the
    /// file out from under its append buffer.
    pub fn protect_writer(&self, path: &str) -> Result<(), &'static str> {
        validate_non_root_visible(path)?;
        self.state.with(|state| {
            if !state.writers.iter().any(|writer| writer == path) {
                state.writers.push(path.to_string());
            }
        });
        Ok(())
    }

    /// Releases a writer path after rotation so the finished segment can be managed again.
    pub fn unprotect_writer(&self, path: &str) -> Result<(), &'static str> {
        validate_non_root_visible(path)?;
        self.state
            .with(|state| state.writers.retain(|writer| writer != path));
        Ok(())
    }

    fn guard_protected(&self, path: &str) -> Result<(), &'static str> {
        if let Some(active) = self.active_recording()
            && paths_overlap(path, &active)
        {
            return Err("busy");
        }
        if self.upload_overlaps(path) || self.writer_overlaps(path) {
            return Err("busy");
        }
        Ok(())
    }

    fn guard_destination(&self, path: &str) -> Result<(), &'static str> {
        if let Some(active) = self.active_recording()
            && paths_overlap(path, &active)
        {
            return Err("busy");
        }
        if self.upload_overlaps(path) || self.writer_overlaps(path) {
            return Err("busy");
        }
        Ok(())
    }

    fn invalidate_space(&self) {
        self.state.with(|state| state.space = None);
    }

    pub fn space(&self) -> Result<StorageSpace, &'static str> {
        if let Some(space) = self.state.with(|state| state.space) {
            return Ok(space);
        }
        let space = self
            .storage
            .with_storage(|storage| storage.space())
            .map_err(error_code)?;
        self.state.with(|state| state.space = Some(space));
        Ok(space)
    }

    pub fn list(
        &self,
        path: &str,
        cursor: usize,
        limit: usize,
    ) -> Result<FileListing, &'static str> {
        validate_visible_path(path)?;
        let raw = self
            .storage
            .with_storage(|storage| storage.list(path))
            .map_err(error_code)?;
        let mut entries: Vec<FileInfo> = raw
            .into_iter()
            .filter(|entry| !entry.name.starts_with('.'))
            .map(|entry| {
                let child = join_path(path, &entry.name);
                FileInfo {
                    path: child,
                    name: entry.name,
                    is_dir: entry.is_dir,
                    size: entry.size,
                    modified: entry.modified,
                }
            })
            .collect();
        entries.sort_by(|left, right| {
            right
                .is_dir
                .cmp(&left.is_dir)
                .then_with(|| name_cmp(&left.name, &right.name))
        });
        let total = entries.len();
        let limit = limit.clamp(1, FILE_LIST_MAX);
        let start = cursor.min(total);
        let end = start.saturating_add(limit).min(total);
        let page = entries[start..end].to_vec();
        let space = self.space().ok();
        Ok(FileListing {
            entries: page,
            next: (end < total).then_some(end),
            total,
            space,
        })
    }

    pub fn stat(&self, path: &str) -> Result<FileInfo, &'static str> {
        validate_visible_path(path)?;
        if path.is_empty() {
            return Ok(FileInfo {
                name: String::new(),
                path: String::new(),
                is_dir: true,
                size: 0,
                modified: None,
            });
        }
        let entry = self
            .storage
            .with_storage(|storage| storage.stat(path))
            .map_err(error_code)?;
        let name = path.rsplit('/').next().unwrap_or("").to_string();
        Ok(FileInfo {
            name,
            path: path.to_string(),
            is_dir: entry.is_dir,
            size: entry.size,
            modified: entry.modified,
        })
    }

    pub fn mkdir(&self, path: &str) -> Result<(), &'static str> {
        validate_non_root_visible(path)?;
        self.guard_destination(path)?;
        self.storage
            .with_storage(|storage| storage.mkdir(path))
            .map_err(error_code)?;
        self.invalidate_space();
        Ok(())
    }

    pub fn rename(&self, from: &str, to: &str) -> Result<(), &'static str> {
        validate_non_root_visible(from)?;
        validate_non_root_visible(to)?;
        if from == to {
            return Ok(());
        }
        self.guard_protected(from)?;
        self.guard_destination(to)?;
        self.storage
            .with_storage(|storage| {
                if from == to {
                    return Ok(());
                }
                storage.rename(from, to)
            })
            .map_err(error_code)?;
        self.invalidate_space();
        Ok(())
    }

    pub fn delete(&self, path: &str) -> Result<(), &'static str> {
        validate_non_root_visible(path)?;
        self.guard_protected(path)?;
        self.storage
            .with_storage(|storage| remove_tree(storage, path))
            .map_err(error_code)?;
        self.invalidate_space();
        Ok(())
    }

    pub fn begin_download(&self, path: &str) -> Result<DownloadStart, &'static str> {
        validate_visible_path(path)?;
        if path.is_empty() {
            return Err("is a directory");
        }
        if self.state.with(|state| !state.downloads.is_empty()) {
            return Err("busy");
        }
        let entry = self
            .storage
            .with_storage(|storage| storage.stat(path))
            .map_err(error_code)?;
        if entry.is_dir {
            return Err("is a directory");
        }
        let size = u32::try_from(entry.size).map_err(|_| "too large")?;
        let transfer = self.allocate_transfer();
        self.state.with(|state| state.downloads.push(transfer));
        Ok(DownloadStart {
            transfer,
            path: path.to_string(),
            size,
        })
    }

    pub fn read_at(&self, path: &str, offset: u32, out: &mut [u8]) -> Result<usize, &'static str> {
        self.storage
            .with_storage(|storage| storage.read(path, u64::from(offset), out))
            .map_err(error_code)
    }

    pub fn begin_upload(
        &self,
        dir: &str,
        name: &str,
        total: u32,
        overwrite: bool,
    ) -> Result<UploadStart, &'static str> {
        validate_visible_path(dir)?;
        validate_visible_name(name)?;
        if self.state.with(|state| !state.uploads.is_empty()) {
            return Err("busy");
        }
        let target = join_path(dir, name);
        if target.len() > 255 {
            return Err("invalid path");
        }
        self.guard_destination(&target)?;
        self.storage
            .with_storage(|storage| {
                let parent = storage.stat(dir)?;
                if !parent.is_dir {
                    return Err(StorageError::NotADirectory);
                }
                match storage.stat(&target) {
                    Ok(entry) if entry.is_dir => Err(StorageError::IsADirectory),
                    Ok(_) if !overwrite => Err(StorageError::AlreadyExists),
                    Ok(_) => Ok(()),
                    Err(StorageError::NotFound) => Ok(()),
                    Err(error) => Err(error),
                }
            })
            .map_err(error_code)?;
        let transfer = self.allocate_transfer();
        let part = self
            .storage
            .with_storage(|storage| choose_part(storage, dir, transfer))
            .map_err(error_code)?;
        self.state.with(|state| {
            state.uploads.push(ActiveUpload {
                transfer,
                part,
                target: target.clone(),
                overwrite,
                received: 0,
                total,
            });
        });
        Ok(UploadStart {
            transfer,
            dir: dir.to_string(),
            name: name.to_string(),
            target,
            total,
        })
    }

    pub fn upload_write(
        &self,
        transfer: u32,
        offset: u32,
        payload: &[u8],
        fin: bool,
    ) -> Result<UploadStep, &'static str> {
        let (part, target, overwrite, received, total) = self
            .state
            .with(|state| {
                state
                    .uploads
                    .iter()
                    .find(|upload| upload.transfer == transfer)
                    .map(|upload| {
                        (
                            upload.part.clone(),
                            upload.target.clone(),
                            upload.overwrite,
                            upload.received,
                            upload.total,
                        )
                    })
            })
            .ok_or("no such transfer")?;
        let len = u32::try_from(payload.len()).map_err(|_| "too large")?;
        let end = offset.checked_add(len).ok_or("invalid offset")?;
        if offset != received || end > total {
            self.abort_upload(transfer);
            return Err("invalid offset");
        }
        if fin {
            if end != total {
                self.abort_upload(transfer);
                return Err("invalid length");
            }
        } else if end >= total {
            self.abort_upload(transfer);
            return Err("invalid length");
        }
        let write_result = self.storage.with_storage(|storage| {
            if !payload.is_empty() || end == 0 {
                storage.write(&part, u64::from(offset), payload)?;
            }
            if !fin {
                return Ok(());
            }
            if overwrite {
                let backup = format!("{part}.bak");
                let had_target = match storage.stat(&target) {
                    Ok(_) => {
                        if storage.stat(&target)?.is_dir {
                            return Err(StorageError::IsADirectory);
                        }
                        storage.rename(&target, &backup)?;
                        true
                    }
                    Err(StorageError::NotFound) => false,
                    Err(error) => return Err(error),
                };
                if let Err(error) = storage.rename(&part, &target) {
                    if had_target {
                        let _ = storage.rename(&backup, &target);
                    }
                    let _ = storage.remove(&part);
                    return Err(error);
                }
                if had_target {
                    let _ = storage.remove(&backup);
                }
                Ok(())
            } else {
                if let Err(error) = storage.rename(&part, &target) {
                    let _ = storage.remove(&part);
                    return Err(error);
                }
                Ok(())
            }
        });
        if let Err(error) = write_result {
            self.abort_upload(transfer);
            return Err(error_code(error));
        }
        if fin {
            self.state.with(|state| {
                state.uploads.retain(|upload| upload.transfer != transfer);
            });
            self.invalidate_space();
            Ok(UploadStep::Done {
                transfer,
                path: target,
                size: total,
            })
        } else {
            self.state.with(|state| {
                if let Some(upload) = state
                    .uploads
                    .iter_mut()
                    .find(|upload| upload.transfer == transfer)
                {
                    upload.received = end;
                }
            });
            Ok(UploadStep::Progress {
                transfer,
                received: end,
                total,
            })
        }
    }

    fn abort_upload(&self, transfer: u32) {
        let part = self.state.with(|state| {
            let index = state
                .uploads
                .iter()
                .position(|upload| upload.transfer == transfer)?;
            let upload = state.uploads.remove(index);
            Some(upload.part)
        });
        if let Some(part) = part {
            let _ = self.storage.with_storage(|storage| storage.remove(&part));
            self.invalidate_space();
        }
    }

    /// Ends an in-flight upload or download; removes an upload's hidden `.part` file.
    pub fn cancel_transfer(&self, transfer: u32) -> bool {
        let (existed, part) = self.state.with(|state| {
            let mut existed = false;
            let mut part = None;
            if let Some(index) = state
                .uploads
                .iter()
                .position(|upload| upload.transfer == transfer)
            {
                let upload = state.uploads.remove(index);
                part = Some(upload.part);
                existed = true;
            }
            if let Some(index) = state.downloads.iter().position(|id| *id == transfer) {
                state.downloads.remove(index);
                existed = true;
            }
            (existed, part)
        });
        if let Some(part) = part {
            let _ = self.storage.with_storage(|storage| storage.remove(&part));
            self.invalidate_space();
        }
        existed
    }

    /// Removes an in-flight upload and its hidden `.part` file; `false` when it is already gone.
    pub fn cancel_upload(&self, transfer: u32) -> bool {
        self.cancel_transfer(transfer)
    }
}

fn choose_part(
    storage: &mut dyn Storage,
    dir: &str,
    transfer: u32,
) -> Result<String, StorageError> {
    for attempt in 0..MAX_PART_ATTEMPTS {
        let name = if attempt == 0 {
            format!(".upload-{transfer}.part")
        } else {
            format!(".upload-{transfer}-{attempt}.part")
        };
        let part = join_path(dir, &name);
        let backup = format!("{part}.bak");
        let part_free = match storage.stat(&part) {
            Err(StorageError::NotFound) => true,
            Ok(_) => false,
            Err(error) => return Err(error),
        };
        let backup_free = match storage.stat(&backup) {
            Err(StorageError::NotFound) => true,
            Ok(_) => false,
            Err(error) => return Err(error),
        };
        if part_free && backup_free {
            return Ok(part);
        }
    }
    Err(StorageError::AlreadyExists)
}

fn remove_tree(storage: &mut dyn Storage, path: &str) -> Result<(), StorageError> {
    let entry = storage.stat(path)?;
    if entry.is_dir {
        let children = storage.list(path)?;
        for child in children {
            let child_path = join_path(path, &child.name);
            remove_tree(storage, &child_path)?;
        }
    }
    storage.remove(path)
}

fn join_path(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        name.to_string()
    } else {
        let mut path = String::with_capacity(parent.len() + 1 + name.len());
        path.push_str(parent);
        path.push('/');
        path.push_str(name);
        path
    }
}

fn paths_overlap(left: &str, right: &str) -> bool {
    if left.is_empty() || right.is_empty() {
        return true;
    }
    left == right
        || (left.starts_with(right) && left.as_bytes().get(right.len()) == Some(&b'/'))
        || (right.starts_with(left) && right.as_bytes().get(left.len()) == Some(&b'/'))
}

fn name_cmp(left: &str, right: &str) -> Ordering {
    let mut left_bytes = left.bytes().map(|byte| byte.to_ascii_lowercase());
    let mut right_bytes = right.bytes().map(|byte| byte.to_ascii_lowercase());
    loop {
        match (left_bytes.next(), right_bytes.next()) {
            (Some(a), Some(b)) => match a.cmp(&b) {
                Ordering::Equal => continue,
                other => return other,
            },
            (None, None) => return left.cmp(right),
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
        }
    }
}

fn validate_visible_path(path: &str) -> Result<(), &'static str> {
    validate_path(path).map_err(error_code)?;
    if path.split('/').any(|component| component.starts_with('.')) {
        return Err("invalid path");
    }
    Ok(())
}

fn validate_non_root_visible(path: &str) -> Result<(), &'static str> {
    validate_visible_path(path)?;
    if path.is_empty() {
        return Err("invalid path");
    }
    Ok(())
}

fn validate_visible_name(name: &str) -> Result<(), &'static str> {
    validate_name(name).map_err(error_code)?;
    if name.starts_with('.') {
        return Err("invalid path");
    }
    Ok(())
}

pub fn error_code(error: StorageError) -> &'static str {
    match error {
        StorageError::Unavailable => "unavailable",
        StorageError::NotFound => "no such file",
        StorageError::AlreadyExists => "already exists",
        StorageError::NotADirectory => "not a directory",
        StorageError::IsADirectory => "is a directory",
        StorageError::DirectoryNotEmpty => "directory not empty",
        StorageError::InvalidPath | StorageError::InvalidName => "invalid path",
        StorageError::InvalidOffset => "invalid offset",
        StorageError::NoSpace => "no space",
        StorageError::ReadOnly => "read only",
        StorageError::Unsupported => "unsupported",
        StorageError::Io => "io error",
    }
}

#[cfg(test)]
impl FilesHub {
    fn uploads_empty(&self) -> bool {
        self.state.with(|state| state.uploads.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::boxed::Box;
    use iot_core::drivers::recording::{RecordError, Recording, Recordings};
    use iot_core::drivers::storage::MemoryStorage;

    struct ActiveStore(Option<String>);

    impl Recordings for ActiveStore {
        fn slots(&self) -> usize {
            1
        }
        fn is_recording(&self) -> bool {
            self.0.is_some()
        }
        fn active_id(&self) -> Option<u8> {
            self.0.as_ref().map(|_| 0)
        }
        fn active_path(&self) -> Option<String> {
            self.0.clone()
        }
        fn recordings(&self) -> Vec<Recording> {
            Vec::new()
        }
        fn recording(&self, _id: u8) -> Option<Recording> {
            None
        }
        fn start(&mut self) -> Result<u8, RecordError> {
            Ok(0)
        }
        fn append(&mut self, _opus: &[u8], _frame_ms: u32) -> Result<(), RecordError> {
            Ok(())
        }
        fn stop(&mut self) -> Result<Option<Recording>, RecordError> {
            Ok(None)
        }
        fn delete(&mut self, _id: u8) -> Result<bool, RecordError> {
            Ok(false)
        }
        fn read_payload(
            &mut self,
            _id: u8,
            _offset: u32,
            _into: &mut [u8],
        ) -> Result<usize, RecordError> {
            Ok(0)
        }
        fn read_frame(
            &mut self,
            _id: u8,
            _offset: u32,
            _out: &mut [u8],
        ) -> Result<Option<(u32, usize)>, RecordError> {
            Ok(None)
        }
    }

    fn hub(total: u64) -> (&'static FilesHub, SharedStorage) {
        let storage = SharedStorage::new(Box::new(MemoryStorage::new(total)));
        let hub = FilesHub::shared(storage, None);
        (hub, storage)
    }

    #[test]
    fn a_transfer_header_round_trips_lane_flags_id_total_and_offset() {
        let mut header = [0u8; FILE_HEADER];
        file_header(&mut header, LANE_FILES_OUT, FILE_FLAG_FIN, 7, 100, 20);
        assert_eq!(header, [0x18, 1, 0, 0, 0, 7, 0, 0, 0, 100, 0, 0, 0, 20]);
        let mut frame = [0u8; FILE_HEADER + 2];
        frame[..FILE_HEADER].copy_from_slice(&header);
        frame[0] = LANE_FILES_IN;
        frame[FILE_HEADER..].copy_from_slice(&[9, 8]);
        let parsed = parse_file_frame(&frame).expect("header parses");
        assert_eq!(parsed.flags, 1);
        assert_eq!(parsed.transfer, 7);
        assert_eq!(parsed.total, 100);
        assert_eq!(parsed.offset, 20);
        assert_eq!(parsed.payload, &[9, 8]);
        assert!(parse_file_frame(&frame[..FILE_HEADER - 1]).is_none());
    }

    #[test]
    fn list_hides_dotfiles_sorts_dirs_first_and_paginates() {
        let (hub, storage) = hub(1024 * 1024);
        let mut storage = storage;
        storage.mkdir("beta").unwrap();
        storage.mkdir("alpha").unwrap();
        storage.write("a.txt", 0, b"a").unwrap();
        storage.write("B.txt", 0, b"b").unwrap();
        storage.write(".hidden", 0, b"h").unwrap();
        let page = hub.list("", 0, 2).expect("list");
        assert_eq!(page.total, 4);
        assert_eq!(
            page.entries
                .iter()
                .map(|e| e.name.as_str())
                .collect::<Vec<_>>(),
            ["alpha", "beta"]
        );
        assert!(page.entries.iter().all(|entry| entry.is_dir));
        assert_eq!(page.next, Some(2));
        assert_eq!(page.space.map(|s| s.total_bytes), Some(1024 * 1024));
        let rest = hub.list("", 2, 10).expect("next page");
        assert_eq!(
            rest.entries
                .iter()
                .map(|e| e.name.as_str())
                .collect::<Vec<_>>(),
            ["a.txt", "B.txt"]
        );
        assert_eq!(rest.next, None);
        assert_eq!(rest.entries[0].path, "a.txt");
        assert_eq!(hub.list("../secret", 0, 10).unwrap_err(), "invalid path");
    }

    #[test]
    fn upload_stages_hidden_part_then_renames_and_honours_overwrite() {
        let (hub, storage) = hub(1024 * 1024);
        let mut storage = storage;
        storage.write("old.txt", 0, b"old").unwrap();
        let rejected = hub.begin_upload("", "old.txt", 4, false).unwrap_err();
        assert_eq!(rejected, "already exists");
        let start = hub.begin_upload("", "new.txt", 11, false).expect("begin");
        assert!(start.target == "new.txt");
        let progress = hub
            .upload_write(start.transfer, 0, b"hello ", false)
            .expect("chunk");
        assert!(matches!(progress, UploadStep::Progress { received: 6, .. }));
        assert_eq!(storage.stat("new.txt").unwrap_err(), StorageError::NotFound);
        assert!(
            storage
                .stat(&format!(".upload-{}.part", start.transfer))
                .is_ok()
        );
        let done = hub
            .upload_write(start.transfer, 6, b"world", true)
            .expect("finish");
        assert!(matches!(done, UploadStep::Done { size: 11, .. }));
        let mut out = [0u8; 16];
        assert_eq!(storage.read("new.txt", 0, &mut out).unwrap(), 11);
        assert_eq!(&out[..11], b"hello world");
        assert!(hub.uploads_empty());
        let _ = hub.cancel_upload(start.transfer);
        // Overwriting swaps the target only after the complete upload renamed.
        let over = hub.begin_upload("", "old.txt", 4, true).expect("overwrite");
        hub.upload_write(over.transfer, 0, b"new!", true).unwrap();
        assert_eq!(storage.read("old.txt", 0, &mut out).unwrap(), 4);
        assert_eq!(&out[..4], b"new!");
    }

    #[test]
    fn failed_upload_removes_the_part_and_cancel_cleans_up() {
        let (hub, storage) = hub(16);
        let mut storage = storage;
        let start = hub.begin_upload("", "big.bin", 100, false).expect("begin");
        let error = hub
            .upload_write(start.transfer, 0, &[1u8; 32], false)
            .unwrap_err();
        assert_eq!(error, "no space");
        assert_eq!(storage.stat("big.bin").unwrap_err(), StorageError::NotFound);
        assert!(
            storage
                .stat(&format!(".upload-{}.part", start.transfer))
                .is_err()
        );
        assert_eq!(
            hub.upload_write(start.transfer, 0, b"", true).unwrap_err(),
            "no such transfer"
        );
        let start = hub.begin_upload("", "cancel.bin", 4, false).expect("begin");
        hub.upload_write(start.transfer, 0, b"ab", false).unwrap();
        assert!(hub.cancel_upload(start.transfer));
        assert!(!hub.cancel_upload(start.transfer));
        assert_eq!(
            storage.stat("cancel.bin").unwrap_err(),
            StorageError::NotFound
        );
    }

    #[test]
    fn active_recording_and_upload_paths_refuse_mutation() {
        let storage = SharedStorage::new(Box::new(MemoryStorage::new(1024 * 1024)));
        let mut seed = storage;
        seed.mkdir("recordings").unwrap();
        seed.write("recordings/recording-0.vlr", 0, b"x").unwrap();
        seed.write("other.txt", 0, b"y").unwrap();
        let recording = RecordingHub::shared(Box::new(ActiveStore(Some(
            "recordings/recording-0.vlr".to_string(),
        ))));
        let hub = FilesHub::shared(storage, Some(recording));
        assert_eq!(
            hub.delete("recordings/recording-0.vlr").unwrap_err(),
            "busy"
        );
        assert_eq!(hub.delete("recordings").unwrap_err(), "busy");
        assert_eq!(
            hub.rename("recordings/recording-0.vlr", "x.vlr")
                .unwrap_err(),
            "busy"
        );
        let start = hub.begin_upload("", "data.bin", 8, false).expect("begin");
        let mut storage = storage;
        assert_eq!(hub.delete("data.bin").unwrap_err(), "busy");
        let part = format!(".upload-{}.part", start.transfer);
        assert_eq!(hub.delete(&part).unwrap_err(), "invalid path");
        hub.upload_write(start.transfer, 0, b"1234", false).unwrap();
        assert_eq!(hub.delete(&part).unwrap_err(), "invalid path");
        hub.upload_write(start.transfer, 4, b"5678", true).unwrap();
        assert!(hub.delete("data.bin").is_ok());
        assert_eq!(hub.delete("recordings").unwrap_err(), "busy");
        assert!(hub.delete("other.txt").is_ok());
        assert!(storage.stat("other.txt").is_err());
    }

    #[test]
    fn delete_removes_non_empty_directories_and_rejects_traversal() {
        let (hub, storage) = hub(1024 * 1024);
        let mut storage = storage;
        storage.mkdir("dir").unwrap();
        storage.mkdir("dir/sub").unwrap();
        storage.write("dir/sub/file.txt", 0, b"data").unwrap();
        assert_eq!(hub.delete("dir").unwrap(), ());
        assert_eq!(storage.stat("dir").unwrap_err(), StorageError::NotFound);
        assert_eq!(hub.mkdir("fine").unwrap(), ());
        assert_eq!(hub.mkdir("fine").unwrap_err(), "already exists");
        assert_eq!(hub.rename("fine", "moved").unwrap(), ());
        assert_eq!(storage.stat("moved").unwrap().name, "moved");
        assert_eq!(
            hub.rename("moved", "../escape").unwrap_err(),
            "invalid path"
        );
        assert_eq!(hub.delete("..").unwrap_err(), "invalid path");
        assert_eq!(hub.delete("").unwrap_err(), "invalid path");
        assert_eq!(
            hub.begin_upload("", "..", 1, false).unwrap_err(),
            "invalid path"
        );
        assert_eq!(hub.mkdir(".hidden").unwrap_err(), "invalid path");
    }

    #[test]
    fn downloads_carry_the_size_and_read_at_offsets() {
        let (hub, storage) = hub(1024 * 1024);
        let mut storage = storage;
        storage.write("file.bin", 0, b"0123456789").unwrap();
        storage.write(".hidden", 0, b"secret").unwrap();
        let start = hub.begin_download("file.bin").expect("download");
        assert_eq!(start.size, 10);
        assert_eq!(start.path, "file.bin");
        let mut buffer = [0u8; 4];
        assert_eq!(hub.read_at("file.bin", 4, &mut buffer).unwrap(), 4);
        assert_eq!(&buffer, b"4567");
        assert_eq!(hub.begin_download("missing").unwrap_err(), "busy");
        assert!(hub.cancel_transfer(start.transfer));
        assert_eq!(hub.begin_download("missing").unwrap_err(), "no such file");
        assert_eq!(hub.begin_download("").unwrap_err(), "is a directory");
        assert_eq!(hub.begin_download(".hidden").unwrap_err(), "invalid path");
        assert_eq!(hub.stat(".hidden").unwrap_err(), "invalid path");
        assert_eq!(hub.list(".", 0, 10).unwrap_err(), "invalid path");
        assert_eq!(hub.list("", 0, 10).unwrap().total, 1);
    }

    #[test]
    fn only_one_upload_runs_at_a_time_and_hidden_names_are_refused() {
        let (hub, _storage) = hub(1024 * 1024);
        let first = hub.begin_upload("", "a.bin", 4, false).expect("begin");
        assert_eq!(hub.begin_upload("", "b.bin", 4, false).unwrap_err(), "busy");
        assert_eq!(
            hub.begin_upload("", ".secret", 4, false).unwrap_err(),
            "invalid path"
        );
        assert_eq!(
            hub.begin_upload(".dir", "c.bin", 4, false).unwrap_err(),
            "invalid path"
        );
        hub.upload_write(first.transfer, 0, b"abcd", true).unwrap();
        hub.begin_upload("", "b.bin", 4, false)
            .expect("after finish");
    }

    #[test]
    fn zero_byte_upload_creates_an_empty_file() {
        let (hub, storage) = hub(1024 * 1024);
        let mut storage = storage;
        let start = hub.begin_upload("", "empty.txt", 0, false).expect("begin");
        let done = hub
            .upload_write(start.transfer, 0, b"", true)
            .expect("empty finish");
        assert!(matches!(done, UploadStep::Done { size: 0, .. }));
        let entry = storage.stat("empty.txt").expect("empty file exists");
        assert!(!entry.is_dir);
        assert_eq!(entry.size, 0);
        let mut out = [0u8; 4];
        assert_eq!(hub.read_at("empty.txt", 0, &mut out).unwrap(), 0);
        assert!(hub.uploads_empty());
    }

    #[test]
    fn protected_writer_paths_refuse_delete_rename_and_upload() {
        let (hub, storage) = hub(1024 * 1024);
        let mut storage = storage;
        storage.mkdir("logs").unwrap();
        storage.write("logs/active.log", 0, b"header\n").unwrap();
        storage.write("logs/notes.log", 0, b"x\n").unwrap();
        hub.protect_writer("logs/active.log").unwrap();
        hub.protect_writer("logs/active.log").unwrap();
        assert_eq!(hub.protect_writer("").unwrap_err(), "invalid path");
        assert_eq!(hub.delete("logs/active.log").unwrap_err(), "busy");
        assert_eq!(
            hub.rename("logs/active.log", "logs/moved.log").unwrap_err(),
            "busy"
        );
        assert_eq!(hub.delete("logs").unwrap_err(), "busy");
        assert_eq!(
            hub.begin_upload("logs", "active.log", 1, true).unwrap_err(),
            "busy"
        );
        let upload = hub
            .begin_upload("logs", "notes.csv", 1, true)
            .expect("sibling upload");
        hub.upload_write(upload.transfer, 0, b"y", true).unwrap();
        assert!(hub.delete("logs/notes.log").is_ok());
        assert!(storage.stat("logs/active.log").is_ok());
        hub.unprotect_writer("logs/active.log").unwrap();
        assert!(hub.delete("logs/active.log").is_ok());
    }

    #[test]
    fn space_is_cached_and_invalidated_by_mutations() {
        let storage = SharedStorage::new(Box::new(MemoryStorage::new(100)));
        let hub = FilesHub::shared(storage, None);
        assert_eq!(hub.space().unwrap().free_bytes, Some(100));
        let start = hub.begin_upload("", "a.bin", 10, false).unwrap();
        hub.upload_write(start.transfer, 0, &[0u8; 10], true)
            .unwrap();
        assert_eq!(hub.space().unwrap().free_bytes, Some(90));
    }
}
