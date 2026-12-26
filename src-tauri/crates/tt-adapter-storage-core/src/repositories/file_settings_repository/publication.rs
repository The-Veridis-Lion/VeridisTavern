//! A multi-section save becomes recoverable when its manifest is published.
//! Before that point no destination has changed. After it, reads and writes finish
//! the same replacements before using these settings, including after a restart.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tt_domain::errors::DomainError;

use super::fields::{DYNAMIC_THEME_FILE, NATIVE_FILE, SECTION_FILES};
use crate::file_system::{
    KeptOriginal, persist_bytes_file_blocking, persist_json_file_blocking, replace_file_blocking,
    replace_keeping_original_blocking,
};

type Hash = [u8; 32];

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Replacement {
    before: Option<Hash>,
    after: Hash,
}

pub(super) struct Change {
    name: &'static str,
    bytes: Vec<u8>,
    hashes: Replacement,
}

impl Change {
    pub(super) fn new(name: &'static str, bytes: Vec<u8>, before: Option<Hash>) -> Self {
        let after = hash(&bytes);
        Self {
            name,
            bytes,
            hashes: Replacement { before, after },
        }
    }

    pub(super) fn digest(&self) -> Hash {
        self.hashes.after
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    keep_originals: bool,
    files: BTreeMap<String, Replacement>,
}

// These locks also cover the blocking startup reader, which predates the repository.
// Only blocking settings operations hold them, never an async wait.
static USER: Mutex<()> = Mutex::new(());
static NATIVE: Mutex<()> = Mutex::new(());

pub(super) struct Publication<'a> {
    root: &'a Path,
    stage: PathBuf,
    names: &'static [&'static str],
    _guard: MutexGuard<'static, ()>,
}

impl<'a> Publication<'a> {
    pub(super) fn user(root: &'a Path) -> Result<Self, DomainError> {
        Self::open(root, "settings-user-publish", &SECTION_FILES, &USER)
    }

    pub(super) fn native(root: &'a Path) -> Result<Self, DomainError> {
        Self::open(
            root,
            "settings-native-publish",
            &[DYNAMIC_THEME_FILE, NATIVE_FILE],
            &NATIVE,
        )
    }

    fn open(
        root: &'a Path,
        directory: &str,
        names: &'static [&'static str],
        lock: &'static Mutex<()>,
    ) -> Result<Self, DomainError> {
        let access = Self {
            root,
            // The input .partial sessions in .staging/settings are discarded at startup.
            stage: root.join(".staging").join(directory),
            names,
            _guard: lock.lock().map_err(|_| {
                DomainError::InternalError("Settings publication lock poisoned".into())
            })?,
        };
        let path = access.stage.join("manifest.json");
        if let Some(bytes) = read(&path)? {
            let manifest: Manifest = serde_json::from_slice(&bytes).map_err(|error| {
                DomainError::InvalidData(format!(
                    "Invalid settings manifest {}: {error}",
                    path.display()
                ))
            })?;
            access.finish(&manifest, true)?;
            tracing::warn!(path = %path.display(), "Recovered interrupted settings publication");
        } else if access
            .stage
            .try_exists()
            .map_err(|error| io_error(&access.stage, error))?
        {
            // A crash before the manifest leaves only unpublished scratch files.
            access.discard_stage()?;
        }
        Ok(access)
    }

    pub(super) fn save(
        &self,
        files: impl IntoIterator<Item = (&'static str, Vec<u8>)>,
        keep_originals: bool,
    ) -> Result<(), DomainError> {
        let mut changed = Vec::new();
        for (name, bytes) in files {
            let original = read(&self.root.join(name))?;
            if original.as_deref() != Some(&bytes) {
                changed.push(Change::new(name, bytes, original.as_deref().map(hash)));
            }
        }
        self.save_changes(changed, keep_originals)
    }

    pub(super) fn save_changes(
        &self,
        changed: Vec<Change>,
        keep_originals: bool,
    ) -> Result<(), DomainError> {
        if changed.is_empty() {
            return Ok(());
        }
        if changed.len() == 1 {
            let Change { name, bytes, .. } = &changed[0];
            let target = self.root.join(name);
            if keep_originals {
                keep_and_replace(&target, bytes)?;
            } else {
                persist_bytes_file_blocking(&target, bytes)?;
            }
            return Ok(());
        }
        let manifest = self.prepare(changed, keep_originals)?;
        self.finish(&manifest, false)
    }

    fn prepare(&self, changed: Vec<Change>, keep_originals: bool) -> Result<Manifest, DomainError> {
        let mut manifest = Manifest {
            keep_originals,
            files: BTreeMap::new(),
        };
        let mut stage_dirs = BTreeSet::new();
        for Change {
            name,
            bytes,
            hashes,
        } in changed
        {
            let parent = Path::new(name)
                .parent()
                .expect("settings file has a parent");
            if hashes.before.is_none() {
                let dir = self.root.join(parent);
                fs::create_dir_all(&dir).map_err(|error| io_error(&dir, error))?;
            }
            if stage_dirs.insert(parent) {
                let dir = self.stage.join(parent);
                fs::create_dir_all(&dir).map_err(|error| io_error(&dir, error))?;
            }
            // Until the manifest is published, even a partial stage is disposable.
            // Sync the original writing handle without an extra rename inside the stage.
            let path = self.stage.join(name);
            let mut file = fs::File::create_new(&path).map_err(|error| io_error(&path, error))?;
            file.write_all(&bytes)
                .and_then(|()| file.sync_all())
                .map_err(|error| io_error(&path, error))?;
            manifest.files.insert(name.to_owned(), hashes);
        }
        persist_json_file_blocking(&self.stage.join("manifest.json"), &manifest)?;
        Ok(manifest)
    }

    fn finish(&self, manifest: &Manifest, recovering: bool) -> Result<(), DomainError> {
        // Only names from the repository's own file list are ever used as paths.
        if manifest.files.len() < 2
            || manifest
                .files
                .keys()
                .any(|name| !self.names.contains(&name.as_str()))
        {
            return Err(DomainError::InvalidData(format!(
                "Invalid settings file list in {}",
                self.stage.display()
            )));
        }
        let mut pending = Vec::new();
        for &name in self.names {
            let Some(file) = manifest.files.get(name) else {
                continue;
            };
            let target = self.root.join(name);
            let staged = self.stage.join(name);
            let current = read(&target)?.as_deref().map(hash);
            if current == Some(file.after) {
                continue;
            }
            if current != file.before {
                return Err(DomainError::Conflict(format!(
                    "Settings changed during publication: {}. Preserved pending files in {}",
                    target.display(),
                    self.stage.display()
                )));
            }
            if recovering && read(&staged)?.as_deref().map(hash) != Some(file.after) {
                return Err(DomainError::InvalidData(format!(
                    "Missing or damaged settings stage {}",
                    staged.display()
                )));
            }
            pending.push((staged, target));
        }
        // Check the entire pending set before modifying any remaining destination.
        for (staged, target) in pending {
            if manifest.keep_originals {
                let bytes = fs::read(&staged).map_err(|error| io_error(&staged, error))?;
                keep_and_replace(&target, &bytes)?;
            } else {
                replace_file_blocking(&staged, &target)?;
            }
        }
        let marker = self.stage.join("manifest.json");
        fs::remove_file(&marker).map_err(|error| io_error(&marker, error))?;
        if let Err(error) = self.discard_stage() {
            tracing::warn!(%error, "Failed to clean completed settings publication");
        }
        Ok(())
    }

    fn discard_stage(&self) -> Result<(), DomainError> {
        fs::remove_dir_all(&self.stage).map_err(|error| io_error(&self.stage, error))
    }
}

fn hash(bytes: &[u8]) -> Hash {
    Sha256::digest(bytes).into()
}

fn keep_and_replace(path: &Path, bytes: &[u8]) -> Result<(), DomainError> {
    if let Some(kept) = replace_keeping_original_blocking(path, KeptOriginal::SafeMode, bytes)? {
        tracing::info!("Safe mode kept {} as {}", path.display(), kept.display());
    }
    Ok(())
}

fn read(path: &Path) -> Result<Option<Vec<u8>>, DomainError> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(io_error(path, error)),
    }
}

fn io_error(path: &Path, error: std::io::Error) -> DomainError {
    DomainError::InternalError(format!("Settings publication {}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::super::fields::{APPEARANCE_FILE, CORE_FILE, LAYOUT_FILE, PRESETS_FILE};
    use super::super::{load_tauritavern_settings_blocking, tests::new_repository};
    use super::*;
    use serde_json::json;
    use tt_ports::repositories::settings_repository::SettingsRepository;

    // End the writer's lifetime after the first successful destination replacement.
    fn interrupt(access: Publication<'_>, files: &[(&'static str, serde_json::Value)]) -> PathBuf {
        let changes = files
            .iter()
            .map(|(name, value)| {
                let old = read(&access.root.join(name)).unwrap();
                Change::new(
                    name,
                    serde_json::to_vec(value).unwrap(),
                    old.as_deref().map(hash),
                )
            })
            .collect();
        access.prepare(changes, false).unwrap();
        let first = files[0].0;
        replace_file_blocking(&access.stage.join(first), &access.root.join(first)).unwrap();
        access.stage.clone()
    }

    #[tokio::test]
    async fn interrupted_settings_finish_before_cache_lookup_without_replacing_other_sections() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let prior = new_repository(root).load_user_settings().await.unwrap();
        interrupt(
            Publication::user(root).unwrap(),
            &[
                (APPEARANCE_FILE, json!({"power_user": {"theme": "Ocean"}})),
                (CORE_FILE, json!({"extension_settings": {"enabled": true}})),
            ],
        );
        fs::write(root.join(LAYOUT_FILE), br#"{"active_character":"Synced"}"#).unwrap();
        let repo = new_repository(root);
        repo.cleanup_orphaned_commit_staging().await;
        let first = repo.get_sillytavern_settings_signature().await.unwrap();
        let loaded = repo.load_user_settings().await.unwrap();
        assert_eq!(loaded.settings.data["active_character"], "Synced");
        assert_eq!(loaded.settings.data["power_user"]["theme"], "Ocean");
        assert_eq!(loaded.settings.data["extension_settings"]["enabled"], true);
        assert_ne!(loaded.revision, prior.revision);
        assert_eq!(
            first,
            repo.get_sillytavern_settings_signature().await.unwrap()
        );
        assert_eq!(
            loaded.revision,
            repo.load_user_settings().await.unwrap().revision
        );
    }

    #[tokio::test]
    async fn interrupted_native_settings_finish_before_startup_reads_the_profile() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let mut desired = new_repository(root)
            .load_tauritavern_settings()
            .await
            .unwrap();
        desired.chat_virtualization_enabled = true;
        let mut core = serde_json::to_value(&desired).unwrap();
        core.as_object_mut().unwrap().remove("dynamic_theme");
        interrupt(
            Publication::native(root).unwrap(),
            &[
                (DYNAMIC_THEME_FILE, json!({"day_theme":"Day"})),
                (NATIVE_FILE, core),
            ],
        );
        let startup = load_tauritavern_settings_blocking(root, &Default::default()).unwrap();
        assert!(startup.chat_virtualization_enabled);
        assert_eq!(startup.dynamic_theme.day_theme, "Day");
    }

    #[tokio::test]
    async fn recovery_rejects_external_edits_and_damaged_stages_before_replacing_more_files() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let repo = new_repository(root);
        repo.load_user_settings().await.unwrap();
        let core = root.join(CORE_FILE);
        let presets = root.join(PRESETS_FILE);
        let before = fs::read(&core).unwrap();
        let previous_presets = fs::read(&presets).unwrap();
        let stage = interrupt(
            Publication::user(root).unwrap(),
            &[
                (APPEARANCE_FILE, json!({"background": "sky"})),
                (PRESETS_FILE, json!({"max_context": 9999})),
                (CORE_FILE, json!({"extension_settings": {"version": 2}})),
            ],
        );
        let other = br#"{"extension_settings":{"version":3}}"#;
        fs::write(&core, other).unwrap();
        assert!(matches!(
            repo.load_user_settings().await,
            Err(DomainError::Conflict(_))
        ));
        assert_eq!(fs::read(&core).unwrap(), other);
        assert_eq!(fs::read(&presets).unwrap(), previous_presets);

        fs::write(&core, &before).unwrap();
        let staged = stage.join(CORE_FILE);
        let complete = fs::read(&staged).unwrap();
        fs::write(&staged, b"{}").unwrap();
        assert!(matches!(
            repo.load_user_settings().await,
            Err(DomainError::InvalidData(_))
        ));
        assert_eq!(fs::read(&core).unwrap(), before);
        assert_eq!(fs::read(&presets).unwrap(), previous_presets);
        fs::write(staged, complete).unwrap();
        let loaded = repo.load_user_settings().await.unwrap().settings.data;
        assert_eq!(loaded["max_context"], 9999);
        assert_eq!(loaded["extension_settings"]["version"], 2);
    }
}
