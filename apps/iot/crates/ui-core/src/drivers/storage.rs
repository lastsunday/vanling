//! Hardware-independent storage seams: raw blocks and a filesystem-agnostic file view.
//!
//! Paths are relative to the storage root, `/` separated, with no leading slash, empty
//! components, `.` or `..`. Backends may narrow the names they accept (the first TF backend
//! only creates 8.3 names); invalid names surface as [`StorageError::InvalidName`].

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

pub const MAX_PATH_BYTES: usize = 255;
pub const MAX_NAME_BYTES: usize = 255;

/// Why a storage operation failed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StorageError {
    /// No medium, or the medium could not be initialised or mounted. A backend may retry
    /// probing on the next operation.
    Unavailable,
    NotFound,
    AlreadyExists,
    NotADirectory,
    IsADirectory,
    DirectoryNotEmpty,
    InvalidPath,
    InvalidName,
    InvalidOffset,
    NoSpace,
    ReadOnly,
    Unsupported,
    Io,
}

/// Calendar time in the medium's local zone, derived from FAT timestamps.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FileTime {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

/// One directory entry or the result of `stat`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct StorageEntry {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    pub modified: Option<FileTime>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct StorageSpace {
    pub total_bytes: u64,
    /// `None` when the filesystem does not report a trustworthy free count.
    pub free_bytes: Option<u64>,
}

/// Validate a relative path (`""` is the root).
pub fn validate_path(path: &str) -> Result<(), StorageError> {
    if path.is_empty() {
        return Ok(());
    }
    if path.len() > MAX_PATH_BYTES || path.starts_with('/') || path.ends_with('/') {
        return Err(StorageError::InvalidPath);
    }
    for component in path.split('/') {
        validate_name(component)?;
    }
    Ok(())
}

/// Validate one path component.
pub fn validate_name(name: &str) -> Result<(), StorageError> {
    if name.is_empty() || name == "." || name == ".." || name.len() > MAX_NAME_BYTES {
        return Err(StorageError::InvalidPath);
    }
    if name
        .bytes()
        .any(|byte| byte == b'/' || byte == b'\\' || byte < 0x20 || byte == 0x7f)
    {
        return Err(StorageError::InvalidPath);
    }
    Ok(())
}

/// Split a non-root relative path into its parent (`""` for the root) and final name.
pub fn parent_and_name(path: &str) -> Result<(&str, &str), StorageError> {
    validate_path(path)?;
    if path.is_empty() {
        return Err(StorageError::InvalidPath);
    }
    Ok(match path.rsplit_once('/') {
        Some((parent, name)) => (parent, name),
        None => ("", path),
    })
}

/// Raw block access, below any filesystem.
pub trait BlockDevice {
    fn block_size(&self) -> usize;
    fn block_count(&mut self) -> Result<u64, StorageError>;
    /// Read whole blocks starting at `start`; `out.len()` must be a multiple of the block size.
    fn read_blocks(&mut self, start: u64, out: &mut [u8]) -> Result<(), StorageError>;
    /// Write whole blocks starting at `start`; `data.len()` must be a multiple of the block size.
    fn write_blocks(&mut self, start: u64, data: &[u8]) -> Result<(), StorageError>;
}

/// Filesystem-agnostic file operations. Calls take `&mut self` so backends need no internal
/// locking; the owner serialises access and `Send` lets that lock live in a shared static.
pub trait Storage: Send {
    /// Children of a directory, sorted by name.
    fn list(&mut self, path: &str) -> Result<Vec<StorageEntry>, StorageError>;
    fn stat(&mut self, path: &str) -> Result<StorageEntry, StorageError>;
    /// Read up to `out.len()` bytes at `offset`; returns 0 at EOF.
    fn read(&mut self, path: &str, offset: u64, out: &mut [u8]) -> Result<usize, StorageError>;
    /// Write at `offset`; creates the file when absent and `offset == 0`. Never truncates.
    fn write(&mut self, path: &str, offset: u64, data: &[u8]) -> Result<usize, StorageError>;
    /// Append to the file, creating it when absent; returns the new length.
    fn append(&mut self, path: &str, data: &[u8]) -> Result<u64, StorageError>;
    /// Remove a file or an empty directory.
    fn remove(&mut self, path: &str) -> Result<(), StorageError>;
    fn mkdir(&mut self, path: &str) -> Result<(), StorageError>;
    /// Move or rename `from` to `to`; `to` must not exist.
    fn rename(&mut self, from: &str, to: &str) -> Result<(), StorageError>;
    fn space(&mut self) -> Result<StorageSpace, StorageError>;
}

/// The no-card stub: every call reports [`StorageError::Unavailable`].
pub struct NoStorage;

impl Storage for NoStorage {
    fn list(&mut self, _path: &str) -> Result<Vec<StorageEntry>, StorageError> {
        Err(StorageError::Unavailable)
    }

    fn stat(&mut self, _path: &str) -> Result<StorageEntry, StorageError> {
        Err(StorageError::Unavailable)
    }

    fn read(&mut self, _path: &str, _offset: u64, _out: &mut [u8]) -> Result<usize, StorageError> {
        Err(StorageError::Unavailable)
    }

    fn write(&mut self, _path: &str, _offset: u64, _data: &[u8]) -> Result<usize, StorageError> {
        Err(StorageError::Unavailable)
    }

    fn append(&mut self, _path: &str, _data: &[u8]) -> Result<u64, StorageError> {
        Err(StorageError::Unavailable)
    }

    fn remove(&mut self, _path: &str) -> Result<(), StorageError> {
        Err(StorageError::Unavailable)
    }

    fn mkdir(&mut self, _path: &str) -> Result<(), StorageError> {
        Err(StorageError::Unavailable)
    }

    fn rename(&mut self, _from: &str, _to: &str) -> Result<(), StorageError> {
        Err(StorageError::Unavailable)
    }

    fn space(&mut self) -> Result<StorageSpace, StorageError> {
        Err(StorageError::Unavailable)
    }
}

struct MemoryDir {
    entries: BTreeMap<String, MemoryNode>,
}

enum MemoryNode {
    File(Vec<u8>),
    Dir(MemoryDir),
}

/// Host fake: an in-memory tree with a byte budget, used by tests and the host backend.
pub struct MemoryStorage {
    root: MemoryDir,
    total_bytes: u64,
}

impl MemoryStorage {
    pub fn new(total_bytes: u64) -> Self {
        Self {
            root: MemoryDir {
                entries: BTreeMap::new(),
            },
            total_bytes,
        }
    }

    fn dir(&self, path: &str) -> Result<&MemoryDir, StorageError> {
        let mut current = &self.root;
        if path.is_empty() {
            return Ok(current);
        }
        for component in path.split('/') {
            match current.entries.get(component) {
                Some(MemoryNode::Dir(dir)) => current = dir,
                Some(MemoryNode::File(_)) => return Err(StorageError::NotADirectory),
                None => return Err(StorageError::NotFound),
            }
        }
        Ok(current)
    }

    fn dir_mut(&mut self, path: &str) -> Result<&mut MemoryDir, StorageError> {
        let mut current = &mut self.root;
        if path.is_empty() {
            return Ok(current);
        }
        for component in path.split('/') {
            match current.entries.get_mut(component) {
                Some(MemoryNode::Dir(dir)) => current = dir,
                Some(MemoryNode::File(_)) => return Err(StorageError::NotADirectory),
                None => return Err(StorageError::NotFound),
            }
        }
        Ok(current)
    }

    fn used_bytes(dir: &MemoryDir) -> u64 {
        dir.entries
            .values()
            .map(|node| match node {
                MemoryNode::File(data) => data.len() as u64,
                MemoryNode::Dir(child) => Self::used_bytes(child),
            })
            .sum()
    }

    fn entry(name: &str, node: &MemoryNode) -> StorageEntry {
        match node {
            MemoryNode::File(data) => StorageEntry {
                name: name.to_string(),
                is_dir: false,
                size: data.len() as u64,
                modified: None,
            },
            MemoryNode::Dir(_) => StorageEntry {
                name: name.to_string(),
                is_dir: true,
                size: 0,
                modified: None,
            },
        }
    }
}

impl Storage for MemoryStorage {
    fn list(&mut self, path: &str) -> Result<Vec<StorageEntry>, StorageError> {
        validate_path(path)?;
        let dir = self.dir(path)?;
        Ok(dir
            .entries
            .iter()
            .map(|(name, node)| Self::entry(name, node))
            .collect())
    }

    fn stat(&mut self, path: &str) -> Result<StorageEntry, StorageError> {
        validate_path(path)?;
        if path.is_empty() {
            return Ok(StorageEntry {
                name: String::new(),
                is_dir: true,
                size: 0,
                modified: None,
            });
        }
        let (parent, name) = parent_and_name(path)?;
        let dir = self.dir(parent)?;
        let node = dir.entries.get(name).ok_or(StorageError::NotFound)?;
        Ok(Self::entry(name, node))
    }

    fn read(&mut self, path: &str, offset: u64, out: &mut [u8]) -> Result<usize, StorageError> {
        validate_path(path)?;
        if path.is_empty() {
            return Err(StorageError::IsADirectory);
        }
        let (parent, name) = parent_and_name(path)?;
        let dir = self.dir(parent)?;
        let data = match dir.entries.get(name) {
            Some(MemoryNode::File(data)) => data,
            Some(MemoryNode::Dir(_)) => return Err(StorageError::IsADirectory),
            None => return Err(StorageError::NotFound),
        };
        let offset = usize::try_from(offset).map_err(|_| StorageError::InvalidOffset)?;
        if offset > data.len() {
            return Err(StorageError::InvalidOffset);
        }
        let count = out.len().min(data.len() - offset);
        out[..count].copy_from_slice(&data[offset..offset + count]);
        Ok(count)
    }

    fn write(&mut self, path: &str, offset: u64, data: &[u8]) -> Result<usize, StorageError> {
        validate_path(path)?;
        if path.is_empty() {
            return Err(StorageError::IsADirectory);
        }
        let (parent, name) = parent_and_name(path)?;
        let offset = usize::try_from(offset).map_err(|_| StorageError::InvalidOffset)?;
        let used = Self::used_bytes(&self.root);
        let total_bytes = self.total_bytes;
        let dir = self.dir_mut(parent)?;
        let node = dir.entries.get_mut(name);
        let growth = match node {
            Some(MemoryNode::Dir(_)) => return Err(StorageError::IsADirectory),
            Some(MemoryNode::File(existing)) => {
                if offset > existing.len() {
                    return Err(StorageError::InvalidOffset);
                }
                let end = offset
                    .checked_add(data.len())
                    .ok_or(StorageError::InvalidOffset)?;
                end.saturating_sub(existing.len()) as u64
            }
            None => {
                if offset != 0 {
                    return Err(StorageError::InvalidOffset);
                }
                data.len() as u64
            }
        };
        if used.saturating_add(growth) > total_bytes {
            return Err(StorageError::NoSpace);
        }
        let file = match node {
            Some(MemoryNode::File(existing)) => existing,
            None => {
                dir.entries
                    .insert(name.to_string(), MemoryNode::File(Vec::new()));
                match dir.entries.get_mut(name) {
                    Some(MemoryNode::File(created)) => created,
                    _ => unreachable!(),
                }
            }
            Some(MemoryNode::Dir(_)) => unreachable!(),
        };
        let end = offset + data.len();
        if file.len() < end {
            file.resize(end, 0);
        }
        file[offset..end].copy_from_slice(data);
        Ok(data.len())
    }

    fn append(&mut self, path: &str, data: &[u8]) -> Result<u64, StorageError> {
        let length = match self.stat(path) {
            Ok(StorageEntry {
                is_dir: false,
                size,
                ..
            }) => size,
            Ok(_) => return Err(StorageError::IsADirectory),
            Err(StorageError::NotFound) => 0,
            Err(error) => return Err(error),
        };
        self.write(path, length, data)?;
        Ok(length + data.len() as u64)
    }

    fn remove(&mut self, path: &str) -> Result<(), StorageError> {
        validate_path(path)?;
        if path.is_empty() {
            return Err(StorageError::InvalidPath);
        }
        let (parent, name) = parent_and_name(path)?;
        let dir = self.dir_mut(parent)?;
        let node = dir.entries.get(name).ok_or(StorageError::NotFound)?;
        if let MemoryNode::Dir(child) = node
            && !child.entries.is_empty()
        {
            return Err(StorageError::DirectoryNotEmpty);
        }
        dir.entries.remove(name);
        Ok(())
    }

    fn mkdir(&mut self, path: &str) -> Result<(), StorageError> {
        validate_path(path)?;
        if path.is_empty() {
            return Err(StorageError::AlreadyExists);
        }
        let (parent, name) = parent_and_name(path)?;
        let dir = self.dir_mut(parent)?;
        if dir.entries.contains_key(name) {
            return Err(StorageError::AlreadyExists);
        }
        dir.entries.insert(
            name.to_string(),
            MemoryNode::Dir(MemoryDir {
                entries: BTreeMap::new(),
            }),
        );
        Ok(())
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<(), StorageError> {
        validate_path(from)?;
        validate_path(to)?;
        if from.is_empty() || to.is_empty() {
            return Err(StorageError::InvalidPath);
        }
        if from == to {
            return Ok(());
        }
        let (from_parent, from_name) = parent_and_name(from)?;
        let (to_parent, to_name) = parent_and_name(to)?;
        let source_is_dir = match self.dir(from_parent)?.entries.get(from_name) {
            Some(MemoryNode::Dir(_)) => true,
            Some(MemoryNode::File(_)) => false,
            None => return Err(StorageError::NotFound),
        };
        if source_is_dir
            && to.len() > from.len()
            && to.as_bytes()[from.len()] == b'/'
            && to.starts_with(from)
        {
            return Err(StorageError::InvalidPath);
        }
        {
            let target_dir = self.dir(to_parent)?;
            if target_dir.entries.contains_key(to_name) {
                return Err(StorageError::AlreadyExists);
            }
        }
        let node = self
            .dir_mut(from_parent)?
            .entries
            .remove(from_name)
            .ok_or(StorageError::NotFound)?;
        self.dir_mut(to_parent)?
            .entries
            .insert(to_name.to_string(), node);
        Ok(())
    }

    fn space(&mut self) -> Result<StorageSpace, StorageError> {
        let used = Self::used_bytes(&self.root);
        Ok(StorageSpace {
            total_bytes: self.total_bytes,
            free_bytes: Some(self.total_bytes.saturating_sub(used)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_validation_rejects_traversal_and_backslashes() {
        assert!(validate_path("").is_ok());
        assert!(validate_path("music").is_ok());
        assert!(validate_path("music/2026-01.txt").is_ok());
        assert_eq!(validate_path("/music"), Err(StorageError::InvalidPath));
        assert_eq!(validate_path("music/"), Err(StorageError::InvalidPath));
        assert_eq!(validate_path("music//a"), Err(StorageError::InvalidPath));
        assert_eq!(validate_path("../a"), Err(StorageError::InvalidPath));
        assert_eq!(validate_path("a/./b"), Err(StorageError::InvalidPath));
        assert_eq!(validate_path("a\\b"), Err(StorageError::InvalidPath));
        assert_eq!(validate_path("a\0b"), Err(StorageError::InvalidPath));
        assert_eq!(parent_and_name("a/b/c"), Ok(("a/b", "c")));
        assert_eq!(parent_and_name("a"), Ok(("", "a")));
        assert_eq!(parent_and_name(""), Err(StorageError::InvalidPath));
    }

    #[test]
    fn memory_storage_lists_stats_and_reads() {
        let mut storage = MemoryStorage::new(1024);
        storage.mkdir("logs").unwrap();
        assert_eq!(storage.append("logs/fresh.txt", b"new").unwrap(), 3);
        assert_eq!(storage.stat("logs/fresh.txt").unwrap().size, 3);
        assert_eq!(storage.write("logs/a.txt", 0, b"hello").unwrap(), 5);
        assert_eq!(storage.append("logs/a.txt", b" world").unwrap(), 11);
        assert_eq!(storage.write("logs/a.txt", 6, b"WORLD").unwrap(), 5);
        let entry = storage.stat("logs/a.txt").unwrap();
        assert_eq!(entry.name, "a.txt");
        assert!(!entry.is_dir);
        assert_eq!(entry.size, 11);
        let entries = storage.list("logs").unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].name, "a.txt");
        assert_eq!(entries[1].name, "fresh.txt");
        assert!(storage.stat("logs").unwrap().is_dir);
        assert!(storage.stat("").unwrap().is_dir);
        let mut buf = [0u8; 32];
        let count = storage.read("logs/a.txt", 0, &mut buf).unwrap();
        assert_eq!(&buf[..count], b"hello WORLD");
        let count = storage.read("logs/a.txt", 6, &mut buf[..4]).unwrap();
        assert_eq!(&buf[..count], b"WORL");
        assert_eq!(storage.read("logs/a.txt", 11, &mut buf).unwrap(), 0);
        assert_eq!(
            storage.read("logs/a.txt", 12, &mut buf),
            Err(StorageError::InvalidOffset)
        );
    }

    #[test]
    fn memory_storage_reports_errors_and_space() {
        let mut storage = MemoryStorage::new(16);
        assert_eq!(storage.write("a", 0, b"12345").unwrap(), 5);
        assert_eq!(storage.append("a", b"678").unwrap(), 8);
        let space = storage.space().unwrap();
        assert_eq!(space.total_bytes, 16);
        assert_eq!(space.free_bytes, Some(8));
        storage.mkdir("d").unwrap();
        storage.write("d/f", 0, b"12345678").unwrap();
        assert_eq!(storage.space().unwrap().free_bytes, Some(0));
        assert_eq!(storage.append("a", b"9"), Err(StorageError::NoSpace));
        assert_eq!(
            storage.write("a", 9, b"x"),
            Err(StorageError::InvalidOffset)
        );
        assert_eq!(
            storage.write("missing/a", 0, b"x"),
            Err(StorageError::NotFound)
        );
        assert_eq!(storage.list("a"), Err(StorageError::NotADirectory));
        assert_eq!(storage.read("a", 0, &mut []), Ok(0));
        assert_eq!(
            storage.read("a/child", 0, &mut [0u8; 1]),
            Err(StorageError::NotADirectory)
        );
        assert_eq!(storage.remove("d"), Err(StorageError::DirectoryNotEmpty));
        storage.remove("d/f").unwrap();
        storage.remove("d").unwrap();
        assert_eq!(storage.remove("d"), Err(StorageError::NotFound));
    }

    #[test]
    fn memory_storage_renames_files_and_directories() {
        let mut storage = MemoryStorage::new(1024);
        storage.mkdir("a").unwrap();
        storage.write("a/f", 0, b"data").unwrap();
        storage.rename("a/f", "f2").unwrap();
        assert_eq!(storage.stat("a/f"), Err(StorageError::NotFound));
        assert_eq!(storage.stat("f2").unwrap().size, 4);
        storage.rename("a", "b").unwrap();
        assert!(storage.stat("b").unwrap().is_dir);
        assert_eq!(storage.rename("b", "b/c"), Err(StorageError::InvalidPath));
        storage.mkdir("empty").unwrap();
        storage.write("x", 0, b"1").unwrap();
        assert_eq!(
            storage.rename("x", "empty"),
            Err(StorageError::AlreadyExists)
        );
    }

    #[test]
    fn no_storage_reports_unavailable() {
        let mut storage = NoStorage;
        assert_eq!(storage.list(""), Err(StorageError::Unavailable));
        assert_eq!(
            storage.read("a", 0, &mut [0u8; 1]),
            Err(StorageError::Unavailable)
        );
        assert_eq!(storage.space(), Err(StorageError::Unavailable));
        let mut boxed: alloc::boxed::Box<dyn Storage> = alloc::boxed::Box::new(NoStorage);
        assert_eq!(boxed.space(), Err(StorageError::Unavailable));
    }
}
