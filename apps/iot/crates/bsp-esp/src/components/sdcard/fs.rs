//! Filesystem adapter over `exfat-embedded`: both exFAT and FAT32, no allocation in the
//! filesystem itself; caller-owned scratch, workspace and copy buffer live here.

use alloc::boxed::Box;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use exfat_embedded::blocking::{BlockDevice, FileSystem as BlockingFs, Session as BlockingSession};
use exfat_embedded::{
    DirectoryEntry, Error as FsError, ExfatTimestamp, FileSystemType, OpenOptions, RtcTime,
    Scratch, Workspace,
};
use iot_core::drivers::storage::{
    FileTime, StorageEntry, StorageError, StorageSpace, parent_and_name, validate_path,
};

const SECTOR_SIZE: usize = 512;
const COPY_CHUNK_BYTES: usize = 4096;

type Error = FsError<StorageError>;

/// Apply the shared path rules plus the exFAT/FAT filename character set so bad names
/// report [`StorageError::InvalidName`] rather than looking like a malformed path.
fn validate_file_path(path: &str) -> Result<(), StorageError> {
    validate_path(path)?;
    for component in path.split('/') {
        if component.bytes().any(|byte| b"\"*:<>?|".contains(&byte)) {
            return Err(StorageError::InvalidName);
        }
    }
    Ok(())
}

/// One mounted TF volume. Keeps the filesystem and its per-operation workspace allocated
/// once, so each call mounts nothing and reuses the sector scratch.
pub(crate) struct TfFileSystem<D: BlockDevice<Error = StorageError>> {
    fs: BlockingFs<D>,
    scratch: Box<[u8; SECTOR_SIZE]>,
    work: Box<Workspace>,
}

impl<D: BlockDevice<Error = StorageError>> TfFileSystem<D> {
    pub(crate) fn mount(device: D) -> Result<Self, StorageError> {
        let mut scratch = Box::new([0u8; SECTOR_SIZE]);
        let mut fs =
            BlockingFs::mount(device, &mut Scratch::new(&mut scratch[..])).map_err(map_error)?;
        fs.set_clock(fixed_clock);
        Ok(Self {
            fs,
            scratch,
            work: Box::new(Workspace::new()),
        })
    }

    pub(crate) fn kind(&self) -> FileSystemType {
        self.fs.kind()
    }

    fn with_session<T>(
        &mut self,
        operation: impl FnOnce(&mut BlockingSession<'_, D>) -> Result<T, Error>,
    ) -> Result<T, StorageError> {
        let Self { fs, scratch, work } = self;
        let mut scratch = Scratch::new(&mut scratch[..]);
        let mut session = fs.session(&mut scratch, work);
        operation(&mut session).map_err(map_error)
    }

    pub(crate) fn list(&mut self, path: &str) -> Result<Vec<StorageEntry>, StorageError> {
        validate_file_path(path)?;
        let target = if path.is_empty() { "/" } else { path };
        let mut entries = Vec::new();
        self.with_session(|session| {
            session.read_dir(target, |entry| {
                entries.push(entry_from(entry));
                true
            })
        })?;
        entries.sort_by(|left, right| left.name.cmp(&right.name));
        Ok(entries)
    }

    pub(crate) fn stat(&mut self, path: &str) -> Result<StorageEntry, StorageError> {
        validate_file_path(path)?;
        if path.is_empty() {
            return Ok(root_entry());
        }
        self.with_session(|session| session.metadata(path).map(|entry| entry_from(&entry)))
    }

    pub(crate) fn read(
        &mut self,
        path: &str,
        offset: u64,
        out: &mut [u8],
    ) -> Result<usize, StorageError> {
        validate_file_path(path)?;
        if path.is_empty() {
            return Err(StorageError::IsADirectory);
        }
        self.with_session(|session| {
            let entry = session.metadata(path)?;
            if entry.is_directory {
                return Err(FsError::IsDirectory);
            }
            if offset > entry.data_length {
                return Err(FsError::EndOfFile);
            }
            let mut file = session.open(path)?;
            let result = (|| {
                file.seek(offset)?;
                let mut read = 0usize;
                while read < out.len() {
                    let count = file.read(&mut out[read..])?;
                    if count == 0 {
                        break;
                    }
                    read += count;
                }
                Ok(read)
            })();
            match result {
                Ok(read) => file.close().map(|()| read),
                Err(error) => {
                    let _ = file.close();
                    Err(error)
                }
            }
        })
    }

    pub(crate) fn write(
        &mut self,
        path: &str,
        offset: u64,
        data: &[u8],
    ) -> Result<usize, StorageError> {
        validate_file_path(path)?;
        if path.is_empty() {
            return Err(StorageError::IsADirectory);
        }
        self.with_session(|session| {
            let existing = match session.metadata(path) {
                Ok(entry) => Some(entry),
                Err(FsError::PathNotFound) => None,
                Err(error) => return Err(error),
            };
            match existing {
                Some(entry) if entry.is_directory => return Err(FsError::IsDirectory),
                Some(entry) if offset > entry.data_length => return Err(FsError::EndOfFile),
                None if offset != 0 => return Err(FsError::EndOfFile),
                _ => {}
            }
            let options = OpenOptions::new().write(true).create(true);
            let mut file = session.open_with(path, options)?;
            let result = (|| {
                file.seek(offset)?;
                file.write_all(data)?;
                Ok(data.len())
            })();
            match result {
                Ok(written) => file.close().map(|()| written),
                Err(error) => {
                    let _ = file.close();
                    Err(error)
                }
            }
        })
    }

    pub(crate) fn append(&mut self, path: &str, data: &[u8]) -> Result<u64, StorageError> {
        validate_file_path(path)?;
        if path.is_empty() {
            return Err(StorageError::IsADirectory);
        }
        self.with_session(|session| {
            if let Ok(entry) = session.metadata(path)
                && entry.is_directory
            {
                return Err(FsError::IsDirectory);
            }
            let mut file = session.open_append(path)?;
            let result = (|| {
                file.write_all(data)?;
                Ok(file.len())
            })();
            match result {
                Ok(length) => file.close().map(|()| length),
                Err(error) => {
                    let _ = file.close();
                    Err(error)
                }
            }
        })
    }

    pub(crate) fn remove(&mut self, path: &str) -> Result<(), StorageError> {
        validate_file_path(path)?;
        if path.is_empty() {
            return Err(StorageError::InvalidPath);
        }
        self.with_session(|session| session.remove(path))
    }

    pub(crate) fn mkdir(&mut self, path: &str) -> Result<(), StorageError> {
        validate_file_path(path)?;
        if path.is_empty() {
            return Err(StorageError::AlreadyExists);
        }
        let (parent, _) = parent_and_name(path)?;
        self.with_session(|session| {
            ensure_directory(session, parent)?;
            if session.exists(path)? {
                return Err(FsError::AlreadyExists);
            }
            session.create_dir_all(path)
        })
    }

    pub(crate) fn rename(&mut self, from: &str, to: &str) -> Result<(), StorageError> {
        validate_file_path(from)?;
        validate_file_path(to)?;
        if from.is_empty() || to.is_empty() {
            return Err(StorageError::InvalidPath);
        }
        if from == to {
            return Ok(());
        }
        let (from_parent, _) = parent_and_name(from)?;
        let (to_parent, to_name) = parent_and_name(to)?;
        self.with_session(|session| {
            let source = session.metadata(from)?;
            if source.is_directory
                && to.len() > from.len()
                && to.starts_with(from)
                && to.as_bytes()[from.len()] == b'/'
            {
                return Err(FsError::InvalidPath);
            }
            if from_parent == to_parent {
                return session.rename(from, to_name);
            }
            ensure_directory(session, to_parent)?;
            if session.exists(to)? {
                return Err(FsError::AlreadyExists);
            }
            let mut buffer = vec![0u8; COPY_CHUNK_BYTES];
            let copied = copy_tree(session, from, to, &mut buffer);
            if let Err(error) = copied {
                let _ = remove_tree(session, to);
                return Err(error);
            }
            if let Err(error) = remove_tree(session, from) {
                let _ = remove_tree(session, to);
                return Err(error);
            }
            Ok(())
        })
    }

    pub(crate) fn space(&mut self) -> Result<StorageSpace, StorageError> {
        self.with_session(|session| {
            session.space().map(|space| StorageSpace {
                total_bytes: space.total,
                free_bytes: Some(space.free),
            })
        })
    }
}

fn ensure_directory<D: BlockDevice<Error = StorageError>>(
    session: &mut BlockingSession<'_, D>,
    path: &str,
) -> Result<(), Error> {
    if path.is_empty() {
        return Ok(());
    }
    let entry = session.metadata(path)?;
    if entry.is_directory {
        Ok(())
    } else {
        Err(FsError::NotDirectory)
    }
}

fn copy_tree<D: BlockDevice<Error = StorageError>>(
    session: &mut BlockingSession<'_, D>,
    from: &str,
    to: &str,
    buffer: &mut [u8],
) -> Result<(), Error> {
    let entry = session.metadata(from)?;
    if !entry.is_directory {
        session.copy_new(from, to, buffer)?;
        return Ok(());
    }
    session.create_dir_all(to)?;
    let mut children = Vec::new();
    session.read_dir(from, |child| {
        children.push(child.name().to_string());
        true
    })?;
    for name in children {
        copy_tree(
            session,
            &join_path(from, &name),
            &join_path(to, &name),
            buffer,
        )?;
    }
    Ok(())
}

fn remove_tree<D: BlockDevice<Error = StorageError>>(
    session: &mut BlockingSession<'_, D>,
    path: &str,
) -> Result<(), Error> {
    let entry = match session.metadata(path) {
        Ok(entry) => entry,
        Err(FsError::PathNotFound) => return Ok(()),
        Err(error) => return Err(error),
    };
    if entry.is_directory {
        let mut children = Vec::new();
        session.read_dir(path, |child| {
            children.push(child.name().to_string());
            true
        })?;
        for name in children {
            remove_tree(session, &join_path(path, &name))?;
        }
    }
    session.remove(path)
}

fn join_path(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        return String::from(name);
    }
    let mut path = String::with_capacity(parent.len() + 1 + name.len());
    path.push_str(parent);
    path.push('/');
    path.push_str(name);
    path
}

fn root_entry() -> StorageEntry {
    StorageEntry {
        name: String::new(),
        is_dir: true,
        size: 0,
        modified: None,
    }
}

fn entry_from(entry: &DirectoryEntry) -> StorageEntry {
    StorageEntry {
        name: entry.name().to_string(),
        is_dir: entry.is_directory,
        size: if entry.is_directory {
            0
        } else {
            entry.data_length
        },
        modified: file_time(entry.modified),
    }
}

fn file_time(stamp: ExfatTimestamp) -> Option<FileTime> {
    let packed = stamp.date_time;
    let date = (packed >> 16) as u16;
    let time = packed as u16;
    let year = 1980 + ((date >> 9) & 0x7f);
    let month = ((date >> 5) & 0x0f) as u8;
    let day = (date & 0x1f) as u8;
    let hour = ((time >> 11) & 0x1f) as u8;
    let minute = ((time >> 5) & 0x3f) as u8;
    let second = ((time & 0x1f) * 2) as u8;
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 58
    {
        return None;
    }
    Some(FileTime {
        year,
        month,
        day,
        hour,
        minute,
        second,
    })
}

fn fixed_clock() -> Option<RtcTime> {
    Some(RtcTime {
        date: (2026, 1, 1),
        time: (0, 0, 0),
        milliseconds: 0,
        utc_offset_minutes: Some(0),
    })
}

fn map_error(error: Error) -> StorageError {
    match error {
        FsError::Device(error) => error,
        FsError::PathNotFound => StorageError::NotFound,
        FsError::AlreadyExists => StorageError::AlreadyExists,
        FsError::NotDirectory => StorageError::NotADirectory,
        FsError::IsDirectory => StorageError::IsADirectory,
        FsError::DirectoryNotEmpty => StorageError::DirectoryNotEmpty,
        FsError::NoSpace => StorageError::NoSpace,
        FsError::ReadOnly => StorageError::ReadOnly,
        FsError::InvalidPath => StorageError::InvalidPath,
        FsError::NameTooLong => StorageError::InvalidName,
        FsError::EndOfFile => StorageError::InvalidOffset,
        FsError::UnexpectedFileSystem
        | FsError::FileTooLarge
        | FsError::UnsupportedSectorSize
        | FsError::UnsupportedClusterSize
        | FsError::InvalidPartitionTable
        | FsError::PartitionNotFound
        | FsError::InvalidGpt
        | FsError::InvalidBootSector => StorageError::Unsupported,
        FsError::BufferTooSmall { .. }
        | FsError::InvalidUtf8
        | FsError::InvalidSectorSize
        | FsError::Corrupt
        | FsError::FileChainInvalid { .. }
        | FsError::BootGeometryCorrupt
        | FsError::RootDirectoryCorrupt
        | FsError::UpcaseTableCorrupt
        | FsError::UpcaseChecksumMismatch { .. }
        | FsError::UpcaseDescriptorInvalid { .. }
        | FsError::UpcaseChainInvalid { .. }
        | FsError::InvalidOpenOptions
        | FsError::AtomicReplaceUnsupported => StorageError::Io,
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;
    use alloc::vec::Vec;

    use exfat_embedded::blocking::quick_format;
    use exfat_embedded::{FileSystemType, Scratch};

    use super::*;

    struct MemDisk {
        sectors: Vec<[u8; 512]>,
    }

    impl MemDisk {
        fn new(count: usize) -> Self {
            Self {
                sectors: vec![[0u8; 512]; count],
            }
        }
    }

    impl BlockDevice for MemDisk {
        type Error = StorageError;

        fn sector_size(&self) -> usize {
            512
        }

        fn sector_count(&self) -> u64 {
            self.sectors.len() as u64
        }

        fn read_sector(&mut self, lba: u64, out: &mut [u8]) -> Result<(), StorageError> {
            let sector = self
                .sectors
                .get(lba as usize)
                .ok_or(StorageError::InvalidOffset)?;
            out.copy_from_slice(sector);
            Ok(())
        }

        fn write_sector(&mut self, lba: u64, data: &[u8]) -> Result<(), StorageError> {
            let sector = self
                .sectors
                .get_mut(lba as usize)
                .ok_or(StorageError::InvalidOffset)?;
            sector.copy_from_slice(data);
            Ok(())
        }

        fn flush(&mut self) -> Result<(), StorageError> {
            Ok(())
        }
    }

    fn formatted(kind: FileSystemType, sectors: usize) -> TfFileSystem<MemDisk> {
        let mut disk = MemDisk::new(sectors);
        let mut scratch = [0u8; 512];
        quick_format(&mut disk, &mut Scratch::new(&mut scratch), kind, |_, _| {}).unwrap();
        TfFileSystem::mount(disk).unwrap()
    }

    fn exercise(fs: &mut TfFileSystem<MemDisk>, kind: FileSystemType) {
        assert_eq!(fs.kind(), kind);
        assert!(fs.list("").unwrap().is_empty());
        assert_eq!(
            fs.stat("").unwrap(),
            StorageEntry {
                name: String::new(),
                is_dir: true,
                size: 0,
                modified: None,
            }
        );
        assert_eq!(fs.stat("missing"), Err(StorageError::NotFound));
        assert_eq!(fs.list("missing"), Err(StorageError::NotFound));

        fs.mkdir("logs").unwrap();
        assert_eq!(fs.mkdir("logs"), Err(StorageError::AlreadyExists));
        assert_eq!(fs.mkdir("missing/sub"), Err(StorageError::NotFound));
        assert_eq!(fs.mkdir(""), Err(StorageError::AlreadyExists));

        let name = "logs/2026 长文件名 recording.txt";
        assert_eq!(fs.write(name, 0, b"hello").unwrap(), 5);
        let meta = fs.stat(name).unwrap();
        assert_eq!(meta.name, "2026 长文件名 recording.txt");
        assert!(!meta.is_dir);
        assert_eq!(meta.size, 5);
        let mut buf = [0u8; 32];
        assert_eq!(fs.read(name, 0, &mut buf).unwrap(), 5);
        assert_eq!(&buf[..5], b"hello");
        assert_eq!(fs.read(name, 5, &mut buf).unwrap(), 0);
        assert_eq!(fs.read(name, 6, &mut buf), Err(StorageError::InvalidOffset));

        assert_eq!(fs.write(name, 0, b"hi").unwrap(), 2);
        assert_eq!(fs.stat(name).unwrap().size, 5);
        assert_eq!(fs.read(name, 0, &mut buf[..5]).unwrap(), 5);
        assert_eq!(&buf[..5], b"hillo");
        assert_eq!(fs.write(name, 2, b"abc").unwrap(), 3);
        assert_eq!(fs.read(name, 0, &mut buf[..5]).unwrap(), 5);
        assert_eq!(&buf[..5], b"hiabc");
        assert_eq!(fs.write(name, 5, b" extended").unwrap(), 9);
        assert_eq!(fs.stat(name).unwrap().size, 14);
        assert_eq!(fs.read(name, 5, &mut buf[..9]).unwrap(), 9);
        assert_eq!(&buf[..9], b" extended");
        assert_eq!(fs.write(name, 15, b"x"), Err(StorageError::InvalidOffset));
        assert_eq!(
            fs.write("logs/new-at-offset", 3, b"x"),
            Err(StorageError::InvalidOffset)
        );
        assert_eq!(fs.stat("logs/new-at-offset"), Err(StorageError::NotFound));
        assert_eq!(fs.append(name, b"!").unwrap(), 15);
        assert_eq!(fs.read(name, 14, &mut buf[..1]).unwrap(), 1);
        assert_eq!(&buf[..1], b"!");
        assert_eq!(fs.write("logs/empty", 0, b"").unwrap(), 0);
        assert_eq!(fs.stat("logs/empty").unwrap().size, 0);
        assert_eq!(fs.append("logs/fresh", b"new").unwrap(), 3);
        assert_eq!(fs.stat("logs/fresh").unwrap().size, 3);
        assert_eq!(fs.append("logs/fresh-empty", b"").unwrap(), 0);
        assert_eq!(fs.stat("logs/fresh-empty").unwrap().size, 0);

        assert_eq!(
            fs.read("logs", 0, &mut buf),
            Err(StorageError::IsADirectory)
        );
        assert_eq!(fs.write("logs", 0, b"x"), Err(StorageError::IsADirectory));
        assert_eq!(fs.append("logs", b"x"), Err(StorageError::IsADirectory));
        assert_eq!(fs.list(name), Err(StorageError::NotADirectory));
        assert_eq!(
            fs.write("logs/bad:name", 0, b"x"),
            Err(StorageError::InvalidName)
        );

        let entries = fs.list("logs").unwrap();
        let names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
        assert!(names.windows(2).all(|pair| pair[0] < pair[1]));

        fs.mkdir("dest").unwrap();
        assert_eq!(fs.rename(name, "logs/renamed.txt").unwrap(), ());
        assert_eq!(fs.stat(name), Err(StorageError::NotFound));
        assert_eq!(fs.stat("logs/renamed.txt").unwrap().size, 15);
        assert_eq!(
            fs.rename("logs/renamed.txt", "logs/renamed.txt").unwrap(),
            ()
        );
        assert_eq!(
            fs.rename("logs/renamed.txt", "logs/empty"),
            Err(StorageError::AlreadyExists)
        );
        assert_eq!(fs.rename("missing", "dest/x"), Err(StorageError::NotFound));
        fs.rename("logs/renamed.txt", "dest/renamed.txt").unwrap();
        assert_eq!(fs.stat("logs/renamed.txt"), Err(StorageError::NotFound));
        assert_eq!(fs.stat("dest/renamed.txt").unwrap().size, 15);

        fs.mkdir("tree").unwrap();
        fs.mkdir("tree/inner").unwrap();
        fs.write("tree/inner/a.txt", 0, b"abc").unwrap();
        fs.write("tree/b.txt", 0, b"defg").unwrap();
        assert_eq!(fs.remove("tree"), Err(StorageError::DirectoryNotEmpty));
        assert_eq!(
            fs.rename("tree", "tree/inner/x"),
            Err(StorageError::InvalidPath)
        );
        fs.mkdir("moved").unwrap();
        fs.rename("tree", "moved/tree").unwrap();
        assert_eq!(fs.stat("tree"), Err(StorageError::NotFound));
        assert_eq!(
            fs.read("moved/tree/inner/a.txt", 0, &mut buf[..3]).unwrap(),
            3
        );
        assert_eq!(&buf[..3], b"abc");
        assert_eq!(
            fs.remove("moved/tree"),
            Err(StorageError::DirectoryNotEmpty)
        );
        fs.remove("moved/tree/inner/a.txt").unwrap();
        fs.remove("moved/tree/inner").unwrap();
        fs.remove("moved/tree/b.txt").unwrap();
        fs.remove("moved/tree").unwrap();
        fs.remove("moved").unwrap();
        assert_eq!(fs.remove("moved"), Err(StorageError::NotFound));
        assert_eq!(fs.remove(""), Err(StorageError::InvalidPath));

        let space = fs.space().unwrap();
        assert!(space.total_bytes > 0);
        let free_before = space.free_bytes.unwrap();
        assert!(free_before <= space.total_bytes);
        let payload = vec![0x5a; 16_384];
        fs.write("big.bin", 0, &payload).unwrap();
        let after = fs.space().unwrap().free_bytes.unwrap();
        assert!(after < free_before);
        let mut read = vec![0u8; payload.len()];
        assert_eq!(fs.read("big.bin", 0, &mut read).unwrap(), payload.len());
        assert_eq!(read, payload);
    }

    #[test]
    fn exfat_operations() {
        let mut fs = formatted(FileSystemType::ExFat, 32_768);
        exercise(&mut fs, FileSystemType::ExFat);
    }

    #[test]
    fn fat32_operations() {
        let mut fs = formatted(FileSystemType::Fat32, 140_000);
        exercise(&mut fs, FileSystemType::Fat32);
    }
}
