//! Published chat backup files exchanged by paired native devices.
use std::collections::HashMap;
use std::fs::{File, Metadata};
use std::io::{self, BufRead, BufReader, Read, Seek, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use sha2::{Digest, Sha256};
use tt_domain::{errors::DomainError, models::filename::sanitize_filename};

const SOURCE_DIR: &str = "backups";
const ARCHIVE_DIR: &str = "chat-backup-archive";
pub(super) const MAX_FILE: u64 = 128 * 1024 * 1024;
const MAX_DECODED: u64 = 512 * 1024 * 1024;
const MAX_RECORD: u64 = 64 * 1024 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Item {
    pub name: String,
    pub size: u64,
    pub hash: String,
}

pub(super) fn list(root: &Path) -> Result<Vec<String>, DomainError> {
    let Some(dir) = Dir::root(root)?.child(SOURCE_DIR, false)? else {
        return Ok(Vec::new());
    };
    let mut names = dir.names()?;
    names.sort_unstable();
    Ok(names)
}

pub(super) fn source(root: &Path, name: &str) -> Result<Item, DomainError> {
    let dir = source_dir(root, name)?;
    let mut file = dir.open(name)?.ok_or_else(not_found)?;
    let (size, hash) = fingerprint(&mut file)?;
    validate_jsonl(file, name)?;
    Ok(Item {
        name: name.to_owned(),
        size,
        hash,
    })
}

pub(super) fn load(root: &Path, item: &Item) -> Result<Vec<u8>, DomainError> {
    validate_item(item)?;
    let dir = source_dir(root, &item.name)?;
    let file = dir.open(&item.name)?.ok_or_else(not_found)?;
    if file.metadata().map_err(io_error)?.len() != item.size {
        return Err(changed());
    }
    let mut bytes = Vec::with_capacity(item.size as usize);
    file.take(item.size + 1)
        .read_to_end(&mut bytes)
        .map_err(io_error)?;
    verify_bytes(item, &bytes)?;
    Ok(bytes)
}

/// The caller serializes this with normal backup publication and rotation.
pub(super) fn remove_confirmed(root: &Path, item: &Item) -> Result<(), DomainError> {
    validate_item(item)?;
    match Dir::root(root)?.child(SOURCE_DIR, false)? {
        Some(dir) => dir.remove_confirmed(item),
        None => Ok(()),
    }
}

pub(super) fn receive(
    root: &Path,
    peer: &str,
    item: &Item,
    bytes: Option<&[u8]>,
) -> Result<bool, DomainError> {
    validate_item(item)?;
    let root = Dir::root(root)?;
    let Some(archive) = root.child(ARCHIVE_DIR, bytes.is_some())? else {
        return Ok(false);
    };
    let peer_name = hex(Sha256::digest(peer.as_bytes()));
    let Some(dir) = archive.child(&peer_name, bytes.is_some())? else {
        return Ok(false);
    };
    if let Some(file) = dir.open(&item.name)? {
        return confirmed(&root, &archive, &dir, item, file);
    }
    let Some(bytes) = bytes else {
        return Ok(false);
    };
    verify_bytes(item, bytes)?;
    validate_jsonl(bytes, &item.name)?;

    dir.publish(&item.name, bytes)?;
    let file = dir.open(&item.name)?.ok_or_else(changed)?;
    confirmed(&root, &archive, &dir, item, file)
}

fn confirmed(
    root: &Dir,
    archive: &Dir,
    dir: &Dir,
    item: &Item,
    mut file: File,
) -> Result<bool, DomainError> {
    verify_file(&mut file, item)?;
    validate_jsonl(file, &item.name)?;
    // Sync from the bottom up. A retry also completes directory durability
    // if the earlier operation published the file before losing its response.
    dir.flush()?;
    archive.flush()?;
    root.flush()?;
    Ok(true)
}

fn valid_name(name: &str) -> bool {
    name.starts_with("chat_")
        && (name.ends_with(".jsonl") || name.ends_with(".jsonl.zst"))
        && name.len() <= 255
        && !name.chars().any(char::is_control)
        && sanitize_filename(name) == name
}

fn validate_item(item: &Item) -> Result<(), DomainError> {
    if !valid_name(&item.name)
        || !(1..=MAX_FILE).contains(&item.size)
        || item.hash.len() != 64
        || !item
            .hash
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(DomainError::InvalidData(
            "Invalid chat backup name, size or digest".into(),
        ));
    }
    Ok(())
}

fn verify_bytes(item: &Item, bytes: &[u8]) -> Result<(), DomainError> {
    if bytes.len() as u64 != item.size || hex(Sha256::digest(bytes)) != item.hash {
        return Err(changed());
    }
    Ok(())
}

fn verify_file(file: &mut File, item: &Item) -> Result<(), DomainError> {
    if file.metadata().map_err(io_error)?.len() != item.size {
        return Err(changed());
    }
    let (size, hash) = fingerprint(file)?;
    if item.size != size || item.hash != hash {
        return Err(changed());
    }
    Ok(())
}

fn fingerprint(file: &mut File) -> Result<(u64, String), DomainError> {
    let size = file.metadata().map_err(io_error)?.len();
    if !(1..=MAX_FILE).contains(&size) {
        return Err(DomainError::InvalidData(
            "Chat backup exceeds the transfer limit or is empty".into(),
        ));
    }
    let mut digest = Sha256::new();
    let mut reader = BufReader::new((&mut *file).take(size + 1));
    let mut total = 0;
    loop {
        let data = reader.fill_buf().map_err(io_error)?;
        if data.is_empty() {
            break;
        }
        let read = data.len();
        digest.update(data);
        reader.consume(read);
        total += read as u64;
    }
    if total != size {
        return Err(changed());
    }
    file.rewind().map_err(io_error)?;
    Ok((size, hex(digest.finalize())))
}

fn hex(bytes: impl AsRef<[u8]>) -> String {
    use std::fmt::Write as _;
    let mut hex = String::with_capacity(64);
    for byte in bytes.as_ref() {
        write!(hex, "{byte:02x}").expect("write hex to String");
    }
    hex
}

fn validate_jsonl(reader: impl Read, name: &str) -> Result<(), DomainError> {
    if name.ends_with(".zst") {
        let mut decoder = zstd::stream::read::Decoder::new(reader).map_err(|_| unreadable())?;
        decoder.window_log_max(27).map_err(|_| unreadable())?;
        validate_records(decoder)
    } else {
        validate_records(reader)
    }
}

fn validate_records(reader: impl Read) -> Result<(), DomainError> {
    let mut reader = BufReader::new(reader);
    let mut line = Vec::new();
    let mut total = 0;
    let mut header = false;
    let mut bom_allowed = true;
    loop {
        line.clear();
        let len = (&mut reader)
            .take(MAX_RECORD + 1)
            .read_until(b'\n', &mut line)
            .map_err(|_| unreadable())? as u64;
        total += len;
        if len > MAX_RECORD || total > MAX_DECODED {
            return Err(DomainError::InvalidData(
                "Decoded chat backup exceeds the readable size limit".into(),
            ));
        }
        if len == 0 {
            return if header { Ok(()) } else { Err(unreadable()) };
        }
        let mut record = trim_json_whitespace(&line);
        if bom_allowed && let Some(rest) = record.strip_prefix(b"\xef\xbb\xbf") {
            record = trim_json_whitespace(rest);
            bom_allowed = false;
        }
        if record.is_empty() {
            continue;
        }
        if record.first() != Some(&b'{') {
            return Err(unreadable());
        }
        if !header {
            let fields: HashMap<String, &RawValue> =
                serde_json::from_slice(record).map_err(|_| unreadable())?;
            if !["user_name", "name", "chat_metadata"]
                .iter()
                .any(|key| fields.contains_key(*key))
            {
                return Err(unreadable());
            }
            header = true;
            bom_allowed = false;
        } else {
            // RawValue checks syntax and UTF-8 without allocating per message field.
            serde_json::from_slice::<&RawValue>(record).map_err(|_| unreadable())?;
        }
    }
}

fn trim_json_whitespace(mut bytes: &[u8]) -> &[u8] {
    while bytes
        .first()
        .is_some_and(|b| matches!(b, b' ' | b'\t' | b'\r' | b'\n'))
    {
        bytes = &bytes[1..];
    }
    while bytes
        .last()
        .is_some_and(|b| matches!(b, b' ' | b'\t' | b'\r' | b'\n'))
    {
        bytes = &bytes[..bytes.len() - 1];
    }
    bytes
}

fn source_dir(root: &Path, name: &str) -> Result<Dir, DomainError> {
    if !valid_name(name) {
        return Err(DomainError::InvalidData("Invalid chat backup name".into()));
    }
    Dir::root(root)?
        .child(SOURCE_DIR, false)?
        .ok_or_else(not_found)
}

use platform::Dir;

#[cfg(unix)]
mod platform {
    use super::*;
    use rustix::fs::{self, AtFlags, FileType, Mode, OFlags, RenameFlags};

    // Anchor all descendants and publication to open directories, even if a
    // local process changes an ancestor path while a transfer is running.
    pub(super) struct Dir(File);
    const DIRECTORY: OFlags = OFlags::DIRECTORY
        .union(OFlags::CLOEXEC)
        .union(OFlags::NOFOLLOW)
        .union(OFlags::RDONLY);

    impl Dir {
        pub(super) fn root(path: &Path) -> Result<Self, DomainError> {
            Ok(Self(
                fs::open(path, DIRECTORY, Mode::empty())
                    .map_err(error)?
                    .into(),
            ))
        }

        pub(super) fn child(&self, name: &str, create: bool) -> Result<Option<Self>, DomainError> {
            use rustix::io::Errno;

            if create
                && let Err(err) = fs::mkdirat(&self.0, name, Mode::RWXU)
                && err != Errno::EXIST
            {
                return Err(error(err));
            }
            match fs::openat(&self.0, name, DIRECTORY, Mode::empty()) {
                Ok(dir) => Ok(Some(Self(dir.into()))),
                Err(Errno::NOENT) => Ok(None),
                Err(Errno::LOOP | Errno::NOTDIR) => Err(unsafe_file()),
                Err(err) => Err(error(err)),
            }
        }

        pub(super) fn names(&self) -> Result<Vec<String>, DomainError> {
            let mut names = Vec::new();
            for entry in fs::Dir::read_from(&self.0).map_err(error)? {
                let entry = entry.map_err(error)?;
                let Ok(name) = entry.file_name().to_str() else {
                    continue;
                };
                if valid_name(name) && self.regular(name)? == Some(true) {
                    names.push(name.to_owned());
                }
            }
            Ok(names)
        }

        fn regular(&self, name: &str) -> Result<Option<bool>, DomainError> {
            match fs::statat(&self.0, name, AtFlags::SYMLINK_NOFOLLOW) {
                Ok(stat) => Ok(Some(
                    FileType::from_raw_mode(stat.st_mode) == FileType::RegularFile
                        && stat.st_nlink == 1,
                )),
                Err(rustix::io::Errno::NOENT) => Ok(None),
                Err(err) => Err(error(err)),
            }
        }

        pub(super) fn open(&self, name: &str) -> Result<Option<File>, DomainError> {
            use std::os::unix::fs::MetadataExt;

            match self.regular(name)? {
                None => return Ok(None),
                Some(false) => return Err(unsafe_file()),
                Some(true) => (),
            }
            let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
            let file = match fs::openat(&self.0, name, flags, Mode::empty()) {
                Ok(file) => File::from(file),
                Err(rustix::io::Errno::NOENT) => return Ok(None),
                Err(err) => return Err(error(err)),
            };
            let meta = file.metadata().map_err(io_error)?;
            if !meta.is_file() || meta.nlink() != 1 {
                return Err(unsafe_file());
            }
            Ok(Some(file))
        }

        pub(super) fn publish(&self, name: &str, bytes: &[u8]) -> Result<(), DomainError> {
            let temp = format!(".archive-{}", uuid::Uuid::new_v4().simple());
            let flags =
                OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC | OFlags::NOFOLLOW;
            let mut file = File::from(
                fs::openat(&self.0, temp.as_str(), flags, Mode::RUSR | Mode::WUSR)
                    .map_err(error)?,
            );
            let result = (|| {
                file.write_all(bytes).map_err(io_error)?;
                file.sync_all().map_err(io_error)?;
                match fs::renameat_with(
                    &self.0,
                    temp.as_str(),
                    &self.0,
                    name,
                    RenameFlags::NOREPLACE,
                ) {
                    Ok(()) => Ok(true),
                    Err(rustix::io::Errno::EXIST) => Ok(false),
                    Err(err) => Err(error(err)),
                }
            })();
            match result {
                Ok(true) => Ok(()),
                Ok(false) => self.remove(&temp),
                Err(err) => {
                    let _ = self.remove(&temp);
                    Err(err)
                }
            }
        }

        fn remove(&self, name: &str) -> Result<(), DomainError> {
            fs::unlinkat(&self.0, name, AtFlags::empty()).map_err(error)
        }

        pub(super) fn remove_confirmed(&self, item: &Item) -> Result<(), DomainError> {
            let Some(mut file) = self.open(&item.name)? else {
                return Ok(());
            };
            let before = file.metadata().map_err(io_error)?;
            verify_file(&mut file, item)?;
            // Verify that the directory entry still names the file we hashed.
            // The repository lock excludes its own writes throughout the check.
            let current = self.open(&item.name)?.ok_or_else(changed)?;
            if !same_revision(&before, &current.metadata().map_err(io_error)?)? {
                return Err(changed());
            }
            self.remove(&item.name)?;
            self.flush()
        }

        pub(super) fn flush(&self) -> Result<(), DomainError> {
            self.0.sync_all().map_err(io_error)
        }
    }

    fn error(err: rustix::io::Errno) -> DomainError {
        io_error(err.into())
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::fs::{self, OpenOptions};
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use std::os::windows::io::AsRawHandle;
    use std::path::PathBuf;
    use std::sync::Arc;

    // Disallow directory deletion while descendants are being used, so a
    // junction cannot replace an already validated directory.
    pub(super) struct Dir {
        path: PathBuf,
        handles: Vec<Arc<File>>,
    }

    const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const REPARSE_POINT: u32 = 0x400;
    const MOVEFILE_WRITE_THROUGH: u32 = 0x8;
    const GENERIC_READ: u32 = 0x8000_0000;
    const DELETE: u32 = 0x1_0000;
    const FILE_SHARE_READ: u32 = 0x1;
    const FILE_DISPOSITION_INFO: u32 = 4;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
        fn SetFileInformationByHandle(
            handle: *mut std::ffi::c_void,
            class: u32,
            information: *const std::ffi::c_void,
            size: u32,
        ) -> i32;
    }

    impl Dir {
        pub(super) fn root(path: &Path) -> Result<Self, DomainError> {
            Self::hold(path.to_owned(), Vec::new())?.ok_or_else(not_found)
        }

        pub(super) fn child(&self, name: &str, create: bool) -> Result<Option<Self>, DomainError> {
            let path = self.path.join(name);
            if create
                && let Err(err) = fs::create_dir(&path)
                && err.kind() != io::ErrorKind::AlreadyExists
            {
                return Err(io_error(err));
            }
            Self::hold(path, self.handles.clone())
        }

        fn hold(path: PathBuf, mut parents: Vec<Arc<File>>) -> Result<Option<Self>, DomainError> {
            let handle = OpenOptions::new()
                .read(true)
                .share_mode(3)
                .custom_flags(BACKUP_SEMANTICS | OPEN_REPARSE_POINT)
                .open(&path);
            let Some(handle) = optional_file(handle)? else {
                return Ok(None);
            };
            let meta = handle.metadata().map_err(io_error)?;
            if !meta.is_dir() || meta.file_attributes() & REPARSE_POINT != 0 {
                return Err(unsafe_file());
            }
            parents.push(Arc::new(handle));
            Ok(Some(Self {
                path: path.canonicalize().map_err(io_error)?,
                handles: parents,
            }))
        }

        pub(super) fn names(&self) -> Result<Vec<String>, DomainError> {
            let mut names = Vec::new();
            for entry in fs::read_dir(&self.path).map_err(io_error)? {
                let entry = entry.map_err(io_error)?;
                let Ok(name) = entry.file_name().into_string() else {
                    continue;
                };
                if valid_name(&name) {
                    match fs::symlink_metadata(entry.path()) {
                        Ok(meta) if regular(&meta) => names.push(name),
                        Ok(_) => (),
                        Err(err) if err.kind() == io::ErrorKind::NotFound => (),
                        Err(err) => return Err(io_error(err)),
                    }
                }
            }
            Ok(names)
        }

        pub(super) fn open(&self, name: &str) -> Result<Option<File>, DomainError> {
            let file = OpenOptions::new()
                .read(true)
                .custom_flags(BACKUP_SEMANTICS | OPEN_REPARSE_POINT)
                .open(self.path.join(name));
            let Some(file) = optional_file(file)? else {
                return Ok(None);
            };
            if !regular(&file.metadata().map_err(io_error)?) {
                return Err(unsafe_file());
            }
            Ok(Some(file))
        }

        pub(super) fn publish(&self, name: &str, bytes: &[u8]) -> Result<(), DomainError> {
            let path = self
                .path
                .join(format!(".archive-{}", uuid::Uuid::new_v4().simple()));
            let mut file = OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&path)
                .map_err(io_error)?;
            let temp = tempfile::TempPath::try_from_path(path).map_err(io_error)?;
            file.write_all(bytes).map_err(io_error)?;
            file.sync_all().map_err(io_error)?;
            drop(file);
            let nul_terminated = |path: &Path| {
                path.as_os_str()
                    .encode_wide()
                    .chain([0])
                    .collect::<Vec<_>>()
            };
            let from = nul_terminated(&temp);
            let to = nul_terminated(&self.path.join(name));
            // Both buffers contain NUL-terminated absolute paths. The flags
            // request write-through publication and do not permit replacement.
            if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), MOVEFILE_WRITE_THROUGH) } == 0 {
                let err = io::Error::last_os_error();
                if err.kind() != io::ErrorKind::AlreadyExists {
                    return Err(io_error(err));
                }
            }
            Ok(())
        }

        pub(super) fn remove_confirmed(&self, item: &Item) -> Result<(), DomainError> {
            let file = OpenOptions::new()
                .access_mode(GENERIC_READ | DELETE)
                .share_mode(FILE_SHARE_READ)
                .custom_flags(BACKUP_SEMANTICS | OPEN_REPARSE_POINT)
                .open(self.path.join(&item.name));
            let Some(mut file) = optional_file(file)? else {
                return Ok(());
            };
            if !regular(&file.metadata().map_err(io_error)?) {
                return Err(unsafe_file());
            }
            verify_file(&mut file, item)?;
            let delete_file: u8 = 1;
            // FILE_DISPOSITION_INFO contains one BOOLEAN. The handle has
            // delete access and denies writes and replacement before close.
            let marked = unsafe {
                SetFileInformationByHandle(
                    file.as_raw_handle(),
                    FILE_DISPOSITION_INFO,
                    (&raw const delete_file).cast(),
                    1,
                )
            };
            if marked == 0 {
                return Err(io_error(io::Error::last_os_error()));
            }
            Ok(())
        }

        pub(super) fn flush(&self) -> Result<(), DomainError> {
            Ok(()) // Windows publication requests write-through itself.
        }
    }

    fn optional_file(result: io::Result<File>) -> Result<Option<File>, DomainError> {
        match result {
            Ok(file) => Ok(Some(file)),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(io_error(err)),
        }
    }

    fn regular(meta: &Metadata) -> bool {
        meta.is_file() && meta.file_attributes() & REPARSE_POINT == 0
    }
}

#[cfg(unix)]
fn same_revision(before: &Metadata, after: &Metadata) -> Result<bool, DomainError> {
    use std::os::unix::fs::MetadataExt;
    if (
        before.dev(),
        before.ino(),
        before.ctime(),
        before.ctime_nsec(),
    ) != (after.dev(), after.ino(), after.ctime(), after.ctime_nsec())
    {
        return Ok(false);
    }
    Ok(before.len() == after.len()
        && before.modified().map_err(io_error)? == after.modified().map_err(io_error)?)
}

fn not_found() -> DomainError {
    DomainError::NotFound("Local chat backup no longer exists".into())
}

fn changed() -> DomainError {
    DomainError::Conflict("A chat backup has different contents. The local copy was kept.".into())
}

fn unsafe_file() -> DomainError {
    DomainError::InvalidData(
        "Chat backup path must refer to a regular file in its backup directory".into(),
    )
}

fn unreadable() -> DomainError {
    DomainError::InvalidData("Chat backup cannot be read as chat JSONL".into())
}

fn io_error(error: io::Error) -> DomainError {
    DomainError::InternalError(format!("Chat backup file access failed: {}", error.kind()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const RAW: &str = "chat_群聊_20261227-213000.jsonl";
    const ZST: &str = "chat_角色_20261227-213000.jsonl.zst";
    const CHAT: &[u8] =
        b"\xef\xbb\xbf\r\n{\"chat_metadata\":{}}\r\n\r\n{\"mes\":\"saved conversation\"}";

    fn item(name: &str, bytes: &[u8]) -> Item {
        Item {
            name: name.into(),
            size: bytes.len() as u64,
            hash: hex(Sha256::digest(bytes)),
        }
    }

    #[test]
    fn archives_raw_and_zstd_independently_of_rotation_and_retries() {
        let phone = tempfile::tempdir().unwrap();
        let desktop = tempfile::tempdir().unwrap();
        let source_dir = phone.path().join(SOURCE_DIR);
        fs::create_dir(&source_dir).unwrap();
        let zst = zstd::stream::encode_all(CHAT, 1).unwrap();
        fs::write(source_dir.join(RAW), CHAT).unwrap();
        fs::write(source_dir.join(ZST), &zst).unwrap();
        fs::write(source_dir.join(".tmp-chat-backup-compressing"), CHAT).unwrap();
        fs::create_dir(source_dir.join("chat_folder.jsonl")).unwrap();
        assert_eq!(list(phone.path()).unwrap().len(), 2);

        for name in [RAW, ZST] {
            let item = source(phone.path(), name).unwrap();
            let bytes = load(phone.path(), &item).unwrap();
            assert!(!receive(desktop.path(), "phone", &item, None).unwrap());
            assert!(receive(desktop.path(), "phone", &item, Some(&bytes)).unwrap());
            assert!(receive(desktop.path(), "phone", &item, None).unwrap());
            assert!(receive(desktop.path(), "phone", &item, Some(&bytes)).unwrap());
            assert!(!receive(desktop.path(), "another-phone", &item, None).unwrap());
            remove_confirmed(phone.path(), &item).unwrap();
            remove_confirmed(phone.path(), &item).unwrap();
            assert!(receive(desktop.path(), "phone", &item, None).unwrap());
        }
        assert!(list(phone.path()).unwrap().is_empty());
        assert!(list(desktop.path()).unwrap().is_empty());
    }

    #[test]
    fn changed_source_and_same_name_target_survive_conflict() {
        let phone = tempfile::tempdir().unwrap();
        let desktop = tempfile::tempdir().unwrap();
        let source_dir = phone.path().join(SOURCE_DIR);
        fs::create_dir(&source_dir).unwrap();
        fs::write(source_dir.join(RAW), CHAT).unwrap();
        let first = source(phone.path(), RAW).unwrap();
        assert!(receive(desktop.path(), "phone", &first, Some(CHAT)).unwrap());
        let other = b"{\"chat_metadata\":{}}\n{\"mes\":\"edited\"}";
        fs::write(source_dir.join(RAW), other).unwrap();
        let changed_item = source(phone.path(), RAW).unwrap();
        assert!(matches!(
            load(phone.path(), &first),
            Err(DomainError::Conflict(_))
        ));
        assert!(matches!(
            remove_confirmed(phone.path(), &first),
            Err(DomainError::Conflict(_))
        ));
        assert!(matches!(
            receive(desktop.path(), "phone", &changed_item, Some(other)),
            Err(DomainError::Conflict(_))
        ));
        assert_eq!(fs::read(source_dir.join(RAW)).unwrap(), other);
        assert!(receive(desktop.path(), "phone", &first, None).unwrap());
    }

    #[test]
    fn invalid_or_truncated_payload_never_becomes_an_archive() {
        let desktop = tempfile::tempdir().unwrap();
        let mut truncated = zstd::stream::encode_all(CHAT, 1).unwrap();
        truncated.pop();
        for (name, bytes) in [
            (ZST, truncated.as_slice()),
            (RAW, b"{\"chat_metadata\":{}}\n{broken"),
        ] {
            let item = item(name, bytes);
            assert!(matches!(
                receive(desktop.path(), "phone", &item, Some(bytes)),
                Err(DomainError::InvalidData(_))
            ));
            assert!(!receive(desktop.path(), "phone", &item, None).unwrap());
        }
        let invalid = item("chat_../separate.jsonl", CHAT);
        assert!(matches!(
            receive(desktop.path(), "phone", &invalid, Some(CHAT)),
            Err(DomainError::InvalidData(_))
        ));
    }

    #[cfg(unix)]
    #[test]
    fn symbolic_links_are_not_sources_or_archive_directories() {
        use std::os::unix::fs::symlink;

        let local = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let source_dir = local.path().join(SOURCE_DIR);
        fs::create_dir(&source_dir).unwrap();
        fs::write(other.path().join(RAW), CHAT).unwrap();
        symlink(other.path().join(RAW), source_dir.join(RAW)).unwrap();
        symlink(other.path(), local.path().join(ARCHIVE_DIR)).unwrap();
        assert!(list(local.path()).unwrap().is_empty());
        assert!(matches!(
            source(local.path(), RAW),
            Err(DomainError::InvalidData(_))
        ));
        let item = item(RAW, CHAT);
        assert!(matches!(
            remove_confirmed(local.path(), &item),
            Err(DomainError::InvalidData(_))
        ));
        assert!(matches!(
            receive(local.path(), "phone", &item, Some(CHAT)),
            Err(DomainError::InvalidData(_))
        ));
        assert_eq!(fs::read(other.path().join(RAW)).unwrap(), CHAT);
    }
}
