//! Narrow, blocking filesystem boundary for paired-device continuity.
//! Only complete, published character cards, single-character chats and lorebooks cross it.
use std::collections::{BTreeMap, HashMap};
use std::fs::{File, Metadata};
use std::io::{self, Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, value::RawValue};
use tt_domain::errors::DomainError;
use tt_domain::models::chat::normalize_chat_file_name;
use tt_domain::models::filename::sanitize_filename;

use super::{ContinuitySelection, delta::digest as hash, preferences, scope};
use platform::Dir;

mod references;
pub(super) use references::remap_world_references;
#[cfg(test)]
pub(super) use references::world_reference;

const LIMIT: usize = 128 * 1024 * 1024;

fn invalid() -> DomainError {
    DomainError::InvalidData("Invalid continuity file, path or content".into())
}

fn changed() -> DomainError {
    DomainError::Conflict("Local continuity file changed. Refresh before retrying.".into())
}

fn io_error(error: io::Error) -> DomainError {
    match error.kind() {
        io::ErrorKind::AlreadyExists | io::ErrorKind::NotFound => changed(),
        _ => DomainError::InternalError(format!("Continuity file access failed: {}", error.kind())),
    }
}

fn safe_component(part: &str) -> bool {
    if part.is_empty()
        || part.starts_with('.')
        || part.chars().any(char::is_control)
        || sanitize_filename(part) != part
    {
        return false;
    }
    // Win32 treats device names as reserved even with an extension.
    let device = part
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    !matches!(
        device.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$"
    ) && !device
        .strip_prefix("COM")
        .or_else(|| device.strip_prefix("LPT"))
        .is_some_and(|n| {
            matches!(n, "¹" | "²" | "³") || (n.len() == 1 && n.as_bytes()[0].is_ascii_digit())
        })
}

pub(super) fn validate_path(path: &str) -> Result<(), DomainError> {
    if preferences::dataset(path).is_some() {
        return Ok(());
    }
    if scope::file_dataset(path).is_some() {
        return (path.len() <= 1024
            && path.split('/').count() <= 16
            && path.split('/').all(safe_component))
        .then_some(())
        .ok_or_else(invalid);
    }
    let mut parts = path.split('/');
    let valid = match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some("characters"), Some(card), None, None) => {
            card.strip_suffix(".png").is_some_and(safe_component) && safe_component(card)
        }
        (Some("chats"), Some(owner), Some(chat), None) => {
            safe_component(owner)
                && safe_component(chat)
                && normalize_chat_file_name(chat).as_deref() == Some(chat)
        }
        (Some("worlds"), Some(book), None, None) => book.ends_with(".json") && safe_component(book),
        _ => false,
    };
    valid.then_some(()).ok_or_else(invalid)
}

type Object<'a> = HashMap<String, &'a RawValue>;

struct Header<'a> {
    raw: &'a str,
    fields: Object<'a>,
    metadata: Object<'a>,
}

/// The storage grammar allows a BOM, empty lines, legacy headers without metadata
/// and a final record without a newline. Never consume a message as the header.
fn header(text: &str) -> Result<Header<'_>, DomainError> {
    let trim = [' ', '\t', '\r', '\n'];
    let first = text.trim_start_matches(trim);
    let raw = first
        .strip_prefix('\u{feff}')
        .unwrap_or(first)
        .trim_start_matches(trim)
        .split('\n')
        .next()
        .unwrap_or_default()
        .trim_end_matches(trim);
    let fields: Object<'_> = serde_json::from_str(raw).map_err(|_| invalid())?;
    if fields.contains_key("mes") && !fields.contains_key("chat_metadata") {
        return Err(invalid());
    }
    let metadata: Object<'_> = match fields.get("chat_metadata") {
        Some(x) if x.get() != "null" => serde_json::from_str(x.get()).map_err(|_| invalid())?,
        _ => HashMap::new(),
    };
    if let Some(id) = metadata.get("integrity") {
        let id: String = serde_json::from_str(id.get()).map_err(|_| invalid())?;
        if !safe_component(&id) {
            return Err(invalid());
        }
    }
    Ok(Header {
        raw,
        fields,
        metadata,
    })
}

pub(super) fn chat_integrity(data: &[u8]) -> Option<String> {
    let h = header(std::str::from_utf8(data).ok()?).ok()?;
    serde_json::from_str(h.metadata.get("integrity")?.get()).ok()
}

/// Patch only the value (or insert the missing member). Re-serializing arbitrary
/// extension metadata can change number precision, escapes and field order.
pub(super) fn fork_chat(data: &[u8], id: &str) -> Result<Vec<u8>, DomainError> {
    if data.len() > LIMIT || !safe_component(id) {
        return Err(invalid());
    }
    let text = std::str::from_utf8(data).map_err(|_| invalid())?;
    let h = header(text)?;
    let id = serde_json::to_string(id).map_err(|_| invalid())?;
    let (span, replacement) = if let Some(previous) = h.metadata.get("integrity") {
        (previous.get(), id)
    } else if let Some(metadata) = h.fields.get("chat_metadata") {
        let raw = metadata.get();
        if raw == "null" {
            (raw, format!(r#"{{"integrity":{id}}}"#))
        } else {
            let separator = if h.metadata.is_empty() { "" } else { "," };
            (&raw[1..1], format!(r#""integrity":{id}{separator}"#))
        }
    } else {
        let separator = if h.fields.is_empty() { "" } else { "," };
        (
            &h.raw[1..1],
            format!(r#""chat_metadata":{{"integrity":{id}}}{separator}"#),
        )
    };
    let start = span.as_ptr() as usize - text.as_ptr() as usize;
    let len = data.len() - span.len() + replacement.len();
    if len > LIMIT {
        return Err(invalid());
    }
    let mut out = Vec::with_capacity(len);
    out.extend_from_slice(&data[..start]);
    out.extend_from_slice(replacement.as_bytes());
    out.extend_from_slice(&data[start + span.len()..]);
    Ok(out)
}

pub(super) fn validate_chat(data: &[u8]) -> Result<Option<String>, DomainError> {
    let text = std::str::from_utf8(data).map_err(|_| invalid())?;
    let h = header(text)?;
    let end = h.raw.as_ptr() as usize - text.as_ptr() as usize + h.raw.len();
    for line in text[end..].split('\n') {
        let line = line.trim_matches([' ', '\t', '\r']);
        if line.is_empty() {
            continue;
        }
        if !line.starts_with('{') || serde_json::from_str::<&RawValue>(line).is_err() {
            return Err(invalid());
        }
        // The UI may persist the interrupted text locally. A restart must
        // not turn that draft into a completed turn on another device.
        if line.contains("veridis_incomplete")
            && serde_json::from_str::<Value>(line)
                .map_err(|_| invalid())?
                .pointer("/extra/veridis_incomplete")
                == Some(&Value::Bool(true))
        {
            return Err(invalid());
        }
    }
    Ok(h.metadata
        .get("world_info")
        .and_then(|v| serde_json::from_str::<String>(v.get()).ok())
        .filter(|name| !name.is_empty()))
}

// Cards written by the app use tEXt after IDAT. Honor v3 before v2, including
// the compressed and international text variants accepted by the card reader.
fn card_text(info: &png::Info<'_>) -> Result<String, DomainError> {
    for key in ["ccv3", "chara"] {
        if let Some(t) = info
            .uncompressed_latin1_text
            .iter()
            .find(|t| t.keyword.eq_ignore_ascii_case(key))
        {
            return Ok(t.text.clone());
        }
        if let Some(t) = info
            .compressed_latin1_text
            .iter()
            .find(|t| t.keyword.eq_ignore_ascii_case(key))
        {
            let mut t = t.clone();
            t.decompress_text_with_limit(LIMIT).map_err(|_| invalid())?;
            return t.get_text().map_err(|_| invalid());
        }
        if let Some(t) = info
            .utf8_text
            .iter()
            .find(|t| t.keyword.eq_ignore_ascii_case(key))
        {
            let mut t = t.clone();
            t.decompress_text_with_limit(LIMIT).map_err(|_| invalid())?;
            return t.get_text().map_err(|_| invalid());
        }
    }
    Err(invalid())
}

fn card_reader(data: &[u8], incoming: bool) -> Result<png::Reader<Cursor<&[u8]>>, DomainError> {
    let mut decoder =
        png::Decoder::new_with_limits(Cursor::new(data), png::Limits { bytes: LIMIT });
    decoder.set_ignore_iccp_chunk(true);
    let mut reader = decoder.read_info().map_err(|_| invalid())?;
    if reader.output_buffer_size().is_none_or(|size| size > LIMIT) {
        return Err(invalid());
    }
    // Verify incoming pixels without allocating an entire bitmap. Scanning an
    // existing library only needs chunk integrity and the embedded card.
    if incoming {
        while reader.next_row().map_err(|_| invalid())?.is_some() {}
    }
    reader.finish().map_err(|_| invalid())?;
    Ok(reader)
}

fn validate_card(data: &[u8], incoming: bool) -> Result<Option<String>, DomainError> {
    let reader = card_reader(data, incoming)?;
    let encoded = card_text(reader.info())?;
    let decoded = STANDARD.decode(encoded.trim()).map_err(|_| invalid())?;
    let card: Value = serde_json::from_slice(&decoded).map_err(|_| invalid())?;
    if ![card.pointer("/data/name"), card.get("name")]
        .into_iter()
        .any(|name| {
            name.and_then(Value::as_str)
                .is_some_and(|s| !s.trim().is_empty())
        })
    {
        return Err(invalid());
    }
    Ok(card
        .pointer("/data/extensions/world")
        .and_then(Value::as_str)
        .filter(|name| !name.is_empty())
        .map(str::to_owned))
}

fn validate_data(path: &str, data: &[u8], incoming: bool) -> Result<Option<String>, DomainError> {
    if data.is_empty() || data.len() > LIMIT {
        return Err(invalid());
    }
    if path.starts_with("User Avatars/") {
        card_reader(data, incoming)?;
        references::persona_world(data)
    } else if let Some(id) = scope::file_dataset(path) {
        scope::validate_payload(id, path, data)?;
        Ok(None)
    } else if path.starts_with("characters/") {
        validate_card(data, incoming)
    } else if path.starts_with("worlds/") {
        let book: Object<'_> = serde_json::from_slice(data).map_err(|_| invalid())?;
        // SillyTavern reads an entry map, and can also read an entry array.
        // Borrow the entries to preserve imported formats and opaque plugin data.
        book.get("entries")
            .filter(|entries| entries.get().starts_with(['{', '[']))
            .map(|_| None)
            .ok_or_else(invalid)
    } else {
        validate_chat(data)
    }
}

#[derive(Clone, PartialEq, Eq)]
struct Stamp {
    len: u64,
    modified: SystemTime,
    created: Option<SystemTime>,
    #[cfg(unix)]
    identity: (u64, u64, i64, i64),
}

impl Stamp {
    fn for_file(file: &File) -> Result<Self, DomainError> {
        let meta = file.metadata().map_err(io_error)?;
        if !platform::regular(&meta) {
            return Err(invalid());
        }
        Self::for_metadata(&meta).map_err(io_error)
    }

    fn for_metadata(meta: &Metadata) -> io::Result<Self> {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        Ok(Self {
            len: meta.len(),
            modified: meta.modified()?,
            created: meta.created().ok(),
            #[cfg(unix)]
            identity: (meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec()),
        })
    }
}

fn snapshot(file: &File, stamp: &Stamp) -> Result<Vec<u8>, DomainError> {
    if !(1..=LIMIT as u64).contains(&stamp.len) {
        return Err(invalid());
    }
    let mut data = Vec::with_capacity(stamp.len as usize);
    file.take(stamp.len + 1)
        .read_to_end(&mut data)
        .map_err(io_error)?;
    if data.len() as u64 != stamp.len || Stamp::for_file(file)? != *stamp {
        return Err(changed());
    }
    Ok(data)
}

#[derive(Clone)]
struct Revision {
    digest: String,
    world: Option<String>,
}

pub(super) struct Files {
    root: PathBuf,
    // Negative entries keep malformed/unsupported local files from being
    // decoded over and over. Never use this cache as a write precondition.
    cache: BTreeMap<String, (Stamp, Option<Revision>)>,
}

impl Files {
    pub(super) fn new(root: PathBuf) -> Self {
        Self {
            root,
            cache: BTreeMap::new(),
        }
    }

    #[cfg(test)]
    fn scan(&mut self) -> Result<BTreeMap<String, String>, DomainError> {
        self.scan_selected(true, true, true)
    }

    #[cfg(test)]
    fn scan_selected(
        &mut self,
        chats: bool,
        characters: bool,
        worlds: bool,
    ) -> Result<BTreeMap<String, String>, DomainError> {
        self.scan_scope(&ContinuitySelection {
            chats,
            characters,
            worlds,
            ..Default::default()
        })
    }

    fn base(&self, path: &str, create: bool) -> Result<Dir, DomainError> {
        if path == "extension-store" || path.starts_with("extension-store/") {
            let parent = self.root.parent().ok_or_else(invalid)?;
            return Dir::root(parent)
                .and_then(|dir| dir.child("_tauritavern", create))
                .map_err(io_error);
        }
        Dir::root(&self.root).map_err(io_error)
    }

    pub(super) fn scan_scope(
        &mut self,
        s: &ContinuitySelection,
    ) -> Result<BTreeMap<String, String>, DomainError> {
        let root = Dir::root(&self.root).map_err(io_error)?;
        let mut next = BTreeMap::new();
        let mut collect = |dir: &Dir, prefix: &str| -> Result<(), DomainError> {
            for (name, listed_stamp) in dir.entries(false).map_err(io_error)? {
                let relative = format!("{prefix}/{name}");
                if validate_path(&relative).is_err() {
                    continue;
                }
                // Windows gets this metadata from FindNextFile without opening
                // every chat and card again. Unix uses no-follow descriptors.
                let mut file = None;
                let stamp = if let Some(s) = listed_stamp {
                    s
                } else {
                    let opened = dir.open(&name).map_err(io_error)?;
                    let stamp = match Stamp::for_file(&opened) {
                        Err(DomainError::InvalidData(_)) => continue,
                        other => other?,
                    };
                    file = Some(opened);
                    stamp
                };
                let digest = match self.cache.get(&relative) {
                    Some((known, digest)) if *known == stamp => digest.clone(),
                    _ if !(1..=LIMIT as u64).contains(&stamp.len) => None,
                    _ => {
                        let file = match file {
                            Some(file) => file,
                            None => dir.open(&name).map_err(io_error)?,
                        };
                        let data = snapshot(&file, &stamp)?;
                        validate_data(&relative, &data, false)
                            .ok()
                            .map(|world| Revision {
                                digest: hash(&data),
                                world,
                            })
                    }
                };
                next.insert(relative, (stamp, digest));
            }
            Ok(())
        };
        if s.characters
            && let Some(cards) = root.existing_child("characters")?
        {
            collect(&cards, "characters")?;
        }
        if s.chats
            && let Some(chats) = root.existing_child("chats")?
        {
            for (owner, _) in chats.entries(true).map_err(io_error)? {
                if safe_component(&owner)
                    && let Some(dir) = chats.existing_child(&owner)?
                {
                    collect(&dir, &format!("chats/{owner}"))?;
                }
            }
        }
        if s.worlds
            && let Some(worlds) = root.existing_child("worlds")?
        {
            collect(&worlds, "worlds")?;
        }
        for &(id, prefix) in scope::ROOTS.iter() {
            if !scope::selected(s, id) {
                continue;
            }
            let mut dir = if id == "extensions.store" {
                let parent = self.root.parent().ok_or_else(invalid)?;
                let Some(base) = Dir::root(parent)
                    .map_err(io_error)?
                    .existing_child("_tauritavern")?
                else {
                    continue;
                };
                Some(base)
            } else {
                Some(Dir::root(&self.root).map_err(io_error)?)
            };
            for part in prefix.split('/') {
                let Some(d) = dir else { break };
                dir = d.existing_child(part)?;
            }
            let Some(dir) = dir else { continue };
            let nested = matches!(
                id,
                "user.files"
                    | "user.workflows"
                    | "media.user_images"
                    | "media.assets"
                    | "extensions.store"
            );
            let mut stack = vec![(dir, prefix.to_owned())];
            while let Some((dir, path)) = stack.pop() {
                collect(&dir, &path)?;
                if nested && path.split('/').count() < 15 {
                    for (name, _) in dir.entries(true).map_err(io_error)? {
                        if safe_component(&name)
                            && !ttsync_core::dataset::is_excluded(&name)
                            && let Some(child) = dir.existing_child(&name)?
                        {
                            stack.push((child, format!("{path}/{name}")));
                        }
                    }
                }
            }
        }
        let index = next
            .iter()
            .filter_map(|(path, (_, digest))| {
                digest.as_ref().map(|h| (path.clone(), h.digest.clone()))
            })
            .collect();
        self.cache.retain(|path, _| !scope::allows(s, path));
        self.cache.append(&mut next);
        Ok(index)
    }

    pub(super) fn bindings(&self) -> BTreeMap<String, String> {
        self.cache
            .iter()
            .filter_map(|(path, (_, entry))| Some((path.clone(), entry.as_ref()?.world.clone()?)))
            .collect()
    }

    fn parent<'a>(&self, path: &'a str, create: bool) -> Result<(Dir, &'a str), DomainError> {
        validate_path(path)?;
        let (parent, name) = path.rsplit_once('/').ok_or_else(invalid)?;
        if preferences::dataset(path).is_some() {
            return Err(invalid());
        }
        let mut dir = self.base(path, create)?;
        for part in parent.split('/') {
            dir = dir.child(part, create).map_err(io_error)?;
        }
        Ok((dir, name))
    }

    pub(super) fn read(&self, path: &str, expected_hash: &str) -> Result<Vec<u8>, DomainError> {
        let (dir, name) = self.parent(path, false)?;
        let file = dir.open(name).map_err(io_error)?;
        let data = snapshot(&file, &Stamp::for_file(&file)?)?;
        if hash(&data) != expected_hash {
            return Err(changed());
        }
        validate_data(path, &data, false)?;
        Ok(data)
    }

    pub(super) fn write(
        &mut self,
        path: &str,
        expected: Option<&str>,
        data: &[u8],
        expected_hash: &str,
        check: impl FnOnce() -> Result<(), DomainError>,
    ) -> Result<(), DomainError> {
        validate_path(path)?;
        if data.len() > LIMIT || hash(data) != expected_hash {
            return Err(invalid());
        }
        validate_data(path, data, true)?;
        let (dir, name) = self.parent(path, expected.is_none())?;
        // Stage beside the target, then re-open the published file under the
        // held parent immediately before rename. Creates must never replace.
        self.cache.remove(path);
        dir.publish(name, data, expected.is_some(), || {
            if let Some(prior) = expected {
                let file = dir.open(name).map_err(io_error)?;
                let stamp = Stamp::for_file(&file)?;
                if hash(&snapshot(&file, &stamp)?) != prior
                    || Stamp::for_file(&dir.open(name).map_err(io_error)?)? != stamp
                {
                    return Err(changed());
                }
            }
            // Recheck foreground state and user activity after any expensive
            // validation, staging and local hash computation, just before commit.
            check()
        })
    }
}

impl Dir {
    fn existing_child(&self, name: &str) -> Result<Option<Self>, DomainError> {
        match self.child(name, false) {
            Ok(dir) => Ok(Some(dir)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(io_error(e)),
        }
    }
}

#[cfg(unix)]
mod platform {
    use super::*;
    use rustix::fs::{self, AtFlags, FileType, Mode, OFlags};
    use std::os::unix::fs::MetadataExt;

    // All subsequent operations use directory descriptors. Replacing an
    // ancestor with a symlink cannot redirect a pending read or publication.
    pub(super) struct Dir(File);
    const FLAGS: OFlags = OFlags::DIRECTORY
        .union(OFlags::CLOEXEC)
        .union(OFlags::NOFOLLOW)
        .union(OFlags::RDONLY);

    pub(super) fn regular(meta: &Metadata) -> bool {
        meta.is_file() && meta.nlink() == 1
    }

    impl Dir {
        pub(super) fn root(path: &Path) -> io::Result<Self> {
            Ok(Self(fs::open(path, FLAGS, Mode::empty())?.into()))
        }

        pub(super) fn child(&self, name: &str, create: bool) -> io::Result<Self> {
            if create
                && let Err(e) = fs::mkdirat(&self.0, name, Mode::RWXU)
                && e != rustix::io::Errno::EXIST
            {
                return Err(e.into());
            }
            Ok(Self(
                fs::openat(&self.0, name, FLAGS, Mode::empty())?.into(),
            ))
        }

        pub(super) fn entries(
            &self,
            directories: bool,
        ) -> io::Result<Vec<(String, Option<Stamp>)>> {
            let mut names = Vec::new();
            for entry in fs::Dir::read_from(&self.0)? {
                let entry = entry?;
                let Ok(name) = entry.file_name().to_str() else {
                    continue;
                };
                if name.starts_with('.') {
                    continue;
                }
                let mut kind = entry.file_type();
                if kind == FileType::Unknown {
                    let stat = fs::statat(&self.0, name, AtFlags::SYMLINK_NOFOLLOW)?;
                    kind = FileType::from_raw_mode(stat.st_mode);
                }
                if kind
                    == if directories {
                        FileType::Directory
                    } else {
                        FileType::RegularFile
                    }
                {
                    names.push((name.to_owned(), None));
                }
            }
            Ok(names)
        }

        pub(super) fn open(&self, name: &str) -> io::Result<File> {
            let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
            Ok(fs::openat(&self.0, name, flags, Mode::empty())?.into())
        }

        pub(super) fn publish(
            &self,
            name: &str,
            data: &[u8],
            replace: bool,
            check: impl FnOnce() -> Result<(), DomainError>,
        ) -> Result<(), DomainError> {
            let tmp = format!(".continuity-{}", uuid::Uuid::new_v4());
            let flags =
                OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC | OFlags::NOFOLLOW;
            let mut staged = File::from(
                fs::openat(&self.0, tmp.as_str(), flags, Mode::RUSR | Mode::WUSR)
                    .map_err(|e| io_error(e.into()))?,
            );
            let result = (|| {
                staged.write_all(data).map_err(io_error)?;
                staged.sync_all().map_err(io_error)?;
                check()?;
                if replace {
                    fs::renameat(&self.0, tmp.as_str(), &self.0, name)
                } else {
                    fs::renameat_with(
                        &self.0,
                        tmp.as_str(),
                        &self.0,
                        name,
                        fs::RenameFlags::NOREPLACE,
                    )
                }
                .map_err(|e| io_error(e.into()))
            })();
            if result.is_err() {
                let _ = fs::unlinkat(&self.0, tmp.as_str(), AtFlags::empty());
            }
            result
        }
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::fs::{self, OpenOptions};
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use std::sync::Arc;

    // Keep each directory handle open without FILE_SHARE_DELETE, preventing
    // junction swaps between validation and path-based Windows operations.
    pub(super) struct Dir {
        path: PathBuf,
        parents: Vec<Arc<File>>,
    }
    const REPARSE_POINT: u32 = 0x400;
    const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const BACKUP_SEMANTICS: u32 = 0x0200_0000;

    pub(super) fn regular(meta: &Metadata) -> bool {
        meta.is_file() && meta.file_attributes() & REPARSE_POINT == 0
    }

    impl Dir {
        fn hold(path: PathBuf, mut parents: Vec<Arc<File>>) -> io::Result<Self> {
            let handle = OpenOptions::new()
                .read(true)
                .share_mode(3)
                .custom_flags(BACKUP_SEMANTICS | OPEN_REPARSE_POINT)
                .open(&path)?;
            let meta = handle.metadata()?;
            if !meta.is_dir() || meta.file_attributes() & REPARSE_POINT != 0 {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            parents.push(Arc::new(handle));
            Ok(Self { path, parents })
        }

        pub(super) fn root(path: &Path) -> io::Result<Self> {
            Self::hold(path.to_owned(), Vec::new())
        }

        pub(super) fn child(&self, name: &str, create: bool) -> io::Result<Self> {
            let path = self.path.join(name);
            if create
                && let Err(e) = fs::create_dir(&path)
                && e.kind() != io::ErrorKind::AlreadyExists
            {
                return Err(e);
            }
            Self::hold(path, self.parents.clone())
        }

        pub(super) fn entries(
            &self,
            directories: bool,
        ) -> io::Result<Vec<(String, Option<Stamp>)>> {
            let mut names = Vec::new();
            for entry in fs::read_dir(&self.path)? {
                let entry = entry?;
                let meta = entry.metadata()?;
                if meta.file_attributes() & REPARSE_POINT == 0
                    && (if directories {
                        meta.is_dir()
                    } else {
                        meta.is_file()
                    })
                    && let Ok(name) = entry.file_name().into_string()
                {
                    let stamp = if directories {
                        None
                    } else {
                        Some(Stamp::for_metadata(&meta)?)
                    };
                    names.push((name, stamp));
                }
            }
            Ok(names)
        }

        pub(super) fn open(&self, name: &str) -> io::Result<File> {
            OpenOptions::new()
                .read(true)
                .custom_flags(OPEN_REPARSE_POINT)
                .open(self.path.join(name))
        }

        pub(super) fn publish(
            &self,
            name: &str,
            data: &[u8],
            replace: bool,
            check: impl FnOnce() -> Result<(), DomainError>,
        ) -> Result<(), DomainError> {
            let target = self.path.join(name);
            let mut temp = tempfile::NamedTempFile::new_in(&self.path).map_err(io_error)?;
            temp.write_all(data).map_err(io_error)?;
            temp.as_file().sync_all().map_err(io_error)?;
            check()?;
            let result = if replace {
                temp.persist(target)
            } else {
                temp.persist_noclobber(target)
            };
            result.map(|_| ()).map_err(|e| io_error(e.error))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const PATH: &str = "chats/旅人 #2/第一夜.jsonl";
    const STORY: &[u8] = b"{\"chat_metadata\":{\"integrity\":\"old\"}}\n{\"mes\":\"hey\"}\n";
    const CARD: &str = "characters/旅人 #2.png";

    fn png_card() -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut out, 1, 1);
            encoder
                .add_text_chunk("chara".into(), STANDARD.encode(r#"{"name":"Eve"}"#))
                .unwrap();
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(&[0]).unwrap();
        }
        out
    }

    #[test]
    fn limits_dataset_to_published_single_chats_and_real_character_cards() {
        let root = tempfile::tempdir().unwrap();
        let mut files = Files::new(root.path().to_owned());
        let card = png_card();
        files
            .write(CARD, None, &card, &hash(&card), || Ok(()))
            .unwrap();
        files
            .write(PATH, None, STORY, &hash(STORY), || Ok(()))
            .unwrap();
        fs::write(root.path().join("characters/image.png"), b"not a character").unwrap();
        fs::write(root.path().join("chats/旅人 #2/.temporary.jsonl"), STORY).unwrap();
        fs::write(root.path().join("chats/旅人 #2/corrupt.jsonl"), b"{}\n[1]").unwrap();
        assert_eq!(
            files.scan().unwrap(),
            BTreeMap::from([(CARD.into(), hash(&card)), (PATH.into(), hash(STORY))])
        );
        assert_eq!(
            files.scan_selected(true, false, false).unwrap(),
            BTreeMap::from([(PATH.into(), hash(STORY))])
        );
        assert_eq!(
            files.scan_selected(false, true, false).unwrap(),
            BTreeMap::from([(CARD.into(), hash(&card))])
        );
        assert_eq!(files.read(CARD, &hash(&card)).unwrap(), card);
        assert_eq!(files.read(PATH, &hash(STORY)).unwrap(), STORY);
        for unsafe_path in [
            "characters/COM2.png",
            "characters/nul .png",
            "characters/.png",
            "characters/a.png:ads.png",
            "characters/a\\b.png",
            "chats/../x.jsonl",
            "chats/a/.tauritavern/x.jsonl",
            "group chats/sub/x.jsonl",
            "chats/dir./x.jsonl",
            "/characters/a.png",
            "characters/C:/x.png",
            "chats/a.b/.x.jsonl",
            "chats/.tauritavern/x.jsonl",
        ] {
            assert!(validate_path(unsafe_path).is_err(), "{unsafe_path}");
        }
        for bad in [&card[..card.len() - 12], b"\x89PNG\r\n\x1a\n"] {
            assert!(
                files
                    .write("characters/fake.png", None, bad, &hash(bad), || Ok(()))
                    .is_err()
            );
        }
    }

    #[test]
    fn syncs_only_safe_published_lorebooks_when_selected() {
        let root = tempfile::tempdir().unwrap();
        let mut files = Files::new(root.path().to_owned());
        let valid = [
            (
                "worlds/独立世界书 .json",
                br#"{"entries":{"9":{"content":"\ud800"}},"extension":9007199254740993}"#
                    .as_slice(),
            ),
            ("worlds/BIMBO (1).json", br#"{"entries":[]}"#.as_slice()),
        ];
        for (path, data) in valid {
            files
                .write(path, None, data, &hash(data), || Ok(()))
                .unwrap();
        }
        fs::write(
            root.path().join("worlds/broken.json"),
            b"{\"entries\":null}",
        )
        .unwrap();
        fs::write(
            root.path().join("worlds/unrelated.json"),
            b"{\"secret\":{}}",
        )
        .unwrap();
        assert_eq!(
            files.scan_selected(false, false, true).unwrap(),
            valid
                .into_iter()
                .map(|(path, data)| (path.into(), hash(data)))
                .collect()
        );
        assert!(files.scan_selected(true, true, false).unwrap().is_empty());
        for (path, data) in valid {
            assert_eq!(files.read(path, &hash(data)).unwrap(), data);
        }
        for path in [
            "worlds/sub/book.json",
            "worlds/../secret.json",
            "worlds/.hidden.json",
            "worlds/CON .json",
            "worlds/book:alt.json",
            "worlds/old.json.bak",
        ] {
            assert!(validate_path(path).is_err(), "{path}");
        }
    }

    #[test]
    fn stale_writers_cannot_use_manifest_cache_to_replace_a_local_edit() {
        let root = tempfile::tempdir().unwrap();
        let mut files = Files::new(root.path().to_owned());
        files
            .write(PATH, None, STORY, &hash(STORY), || Ok(()))
            .unwrap();
        let prior = files.scan().unwrap()[PATH].clone();
        let target = root.path().join(PATH);
        let old_time =
            filetime::FileTime::from_last_modification_time(&fs::metadata(&target).unwrap());
        let edit = fork_chat(STORY, "new").unwrap();
        fs::write(&target, &edit).unwrap();
        filetime::set_file_mtime(&target, old_time).unwrap();
        assert!(files.read(PATH, &prior).is_err());
        assert!(
            files
                .write(PATH, Some(&prior), STORY, &prior, || Ok(()))
                .is_err()
        );
        assert_eq!(files.scan().unwrap()[PATH], hash(&edit));
        assert!(files.write(PATH, None, STORY, &prior, || Ok(())).is_err());
        assert_eq!(fs::read(&target).unwrap(), edit);
        assert!(
            files
                .write(PATH, Some(&hash(&edit)), STORY, "bad hash", || Ok(()))
                .is_err()
        );
        files
            .write(PATH, Some(&hash(&edit)), STORY, &prior, || Ok(()))
            .unwrap();
        assert_eq!(fs::read(target).unwrap(), STORY);
    }

    #[test]
    fn resuming_an_edit_while_staging_cancels_publication_without_leaving_files() {
        let root = tempfile::tempdir().unwrap();
        let mut files = Files::new(root.path().to_owned());
        let busy = || Err(DomainError::Cancelled("User resumed editing".into()));
        let edited = fork_chat(STORY, "edited").unwrap();
        assert!(matches!(
            files.write(PATH, None, STORY, &hash(STORY), busy),
            Err(DomainError::Cancelled(_))
        ));
        assert!(!root.path().join(PATH).exists());
        files
            .write(PATH, None, STORY, &hash(STORY), || Ok(()))
            .unwrap();
        assert!(matches!(
            files.write(PATH, Some(&hash(STORY)), &edited, &hash(&edited), busy),
            Err(DomainError::Cancelled(_))
        ));
        assert_eq!(fs::read(root.path().join(PATH)).unwrap(), STORY);
        assert_eq!(
            fs::read_dir(root.path().join("chats/旅人 #2"))
                .unwrap()
                .count(),
            1
        );
    }

    #[test]
    fn fork_only_changes_identity_even_with_legacy_headers_and_extension_metadata() {
        let original = " \u{feff}\r\n { \"flag\":1.50000, \"chat_metadata\" : {\"integrity\": \"old\", \"extra\": [1,2]} }\r\n\r\n {\"mes\":\"旅人\"}";
        let fork = fork_chat(original.as_bytes(), "new").unwrap();
        assert_eq!(fork, original.replace("old", "new").as_bytes());
        assert_eq!(chat_integrity(&fork).as_deref(), Some("new"));
        for h in [
            "{}",
            "{\"chat_metadata\":null}",
            "{\"chat_metadata\":{\"x\":1}}",
            "{\"user_name\":\"U\"}",
        ] {
            let data = format!("{h}\n{{\"mes\":\"hello\"}}");
            let fork = fork_chat(data.as_bytes(), "fresh").unwrap();
            assert_eq!(chat_integrity(&fork).as_deref(), Some("fresh"));
            assert!(fork.ends_with(b"\n{\"mes\":\"hello\"}"));
        }
        assert!(fork_chat(b"{\"mes\":\"hello\"}", "fresh").is_err());
    }

    #[test]
    fn incomplete_generations_stay_local_after_restart() {
        assert!(
            validate_chat(
                br#"{"chat_metadata":{}}
{"mes":"draft","extra":{"veridis_incomplete":true}}"#
            )
            .is_err()
        );
        assert!(
            validate_chat(
                br#"{"chat_metadata":{}}
{"mes":"veridis_incomplete","extra":{}}"#
            )
            .is_ok()
        );
    }

    #[cfg(unix)]
    #[test]
    fn no_external_reads_or_writes_through_directory_or_file_links() {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let mut files = Files::new(root.path().to_owned());
        let outside_chat = outside.path().join("第一夜.jsonl");
        fs::write(&outside_chat, STORY).unwrap();
        let dir = root.path().join("chats/旅人 #2");
        fs::create_dir(root.path().join("chats")).unwrap();
        symlink(outside.path(), &dir).unwrap();
        assert!(files.scan().unwrap().is_empty());
        assert!(files.read(PATH, &hash(STORY)).is_err());
        assert!(
            files
                .write(PATH, Some(&hash(STORY)), b"{}", &hash(b"{}"), || Ok(()))
                .is_err()
        );
        fs::remove_file(&dir).unwrap();
        fs::create_dir(&dir).unwrap();
        symlink(&outside_chat, root.path().join(PATH)).unwrap();
        assert!(files.scan().unwrap().is_empty());
        assert!(files.read(PATH, &hash(STORY)).is_err());
        assert!(
            files
                .write(PATH, Some(&hash(STORY)), b"{}", &hash(b"{}"), || Ok(()))
                .is_err()
        );
        assert_eq!(fs::read(outside_chat).unwrap(), STORY);
    }
}
