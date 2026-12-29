//! Manual, one-way backup copy or transfer. A paired reader needs a separate, per-pairing
//! opt-in on the desktop, even if continuity or mirror sync is already enabled.
use super::{Continuity, DeviceId, DomainError, Remote, Result, policy};
use crate::sync::lan::archive_files::{self as files, Item};
use std::{path::PathBuf, sync::Arc};
use tokio::sync::Mutex;
use tt_contracts::continuity::{ArchiveAction, ArchiveReport};
use tt_ports::settings::ChatBackupRuntime;

pub(super) struct Archive {
    root: PathBuf,
    runtime: Arc<dyn ChatBackupRuntime>,
    transfer: Mutex<()>,
    receive: Mutex<()>,
}

impl Archive {
    pub(super) fn new(root: PathBuf, runtime: Arc<dyn ChatBackupRuntime>) -> Self {
        Self {
            root,
            runtime,
            transfer: Mutex::new(()),
            receive: Mutex::new(()),
        }
    }
}

fn denied() -> DomainError {
    DomainError::AuthenticationError("Backup transfer is not enabled for this device".into())
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| DomainError::InternalError(e.to_string()))?
}

impl Continuity {
    async fn permit_path(&self, peer: &DeviceId) -> Result<PathBuf> {
        let store = &self.0.store;
        let platform = store.load_or_create_identity().await?.platform;
        let device = store.get_paired_device(peer).await?;
        let grant = device.grant;
        if !matches!(platform.as_str(), "windows" | "macos" | "linux")
            || !matches!(device.platform.as_deref(), Some("ios" | "android" | "ohos"))
            || !grant.permissions.read
        {
            return Err(denied());
        }
        Ok(store
            .state_dir()
            .join("archive-permits")
            .join(policy::binding(&grant)))
    }

    pub(crate) async fn check_archive_receiver(&self, peer: &DeviceId) -> Result<()> {
        if !self.permit_path(peer).await?.is_file() {
            return Err(denied());
        }
        Ok(())
    }

    pub(in crate::sync::lan) async fn accept_archive(
        &self,
        peer: &DeviceId,
        item: Item,
        body: axum::body::Bytes,
    ) -> Result<Option<Item>> {
        let _guard = self.0.archive.receive.lock().await;
        self.check_archive_receiver(peer).await?;
        let root = self.0.archive.root.clone();
        let sender = peer.to_string();
        blocking(move || {
            let saved = files::receive(&root, &sender, &item, (!body.is_empty()).then_some(&body))?;
            Ok(saved.then_some(item))
        })
        .await
    }

    pub(super) async fn archive_action(
        &self,
        id: String,
        action: ArchiveAction,
    ) -> Result<ArchiveReport> {
        let peer = DeviceId::new(id).map_err(|_| denied())?;
        if matches!(action, ArchiveAction::Copy | ArchiveAction::Transfer) {
            return self
                .transfer_backups(&peer, matches!(action, ArchiveAction::Transfer))
                .await;
        }
        let _guard = self.0.archive.receive.lock().await;
        let path = self.permit_path(&peer).await?;
        match action {
            ArchiveAction::Allow => super::write_json_file(&path, &true).await?,
            ArchiveAction::Revoke if path.is_file() => tokio::fs::remove_file(&path)
                .await
                .map_err(|e| DomainError::InternalError(e.to_string()))?,
            _ => {}
        }
        Ok(ArchiveReport {
            allowed: path.is_file(),
            ..Default::default()
        })
    }

    async fn transfer_backups(
        &self,
        peer: &DeviceId,
        release_local: bool,
    ) -> Result<ArchiveReport> {
        let platform = self.0.store.load_or_create_identity().await?.platform;
        if !matches!(platform.as_str(), "ios" | "android" | "ohos") {
            return Err(denied());
        }
        let archive = &self.0.archive;
        let _guard = archive
            .transfer
            .try_lock()
            .map_err(|_| DomainError::Conflict("Transfer already running".into()))?;
        let device = self.0.store.get_paired_device(peer).await?;
        if !matches!(
            device.platform.as_deref(),
            Some("windows" | "macos" | "linux")
        ) {
            return Err(denied());
        }
        let root = archive.root.clone();
        let names = blocking(move || files::list(&root)).await?;
        let mut report = ArchiveReport {
            retained: names.len(),
            ..Default::default()
        };
        if names.is_empty() {
            return Ok(report);
        }
        let remote = Remote::connect(&self.0.store, &self.0.discovery, peer, &self.0.agent).await?;
        for name in names {
            let root = archive.root.clone();
            let item = match blocking(move || files::source(&root, &name)).await {
                Ok(item) => item,
                Err(_) => {
                    report.issue = Some("source");
                    continue;
                }
            };
            match self.archive_one(&remote, &item).await {
                Ok(true) => report.transferred += 1,
                Ok(false) => report.reused += 1,
                Err(DomainError::Conflict(_)) => {
                    report.conflicts += 1;
                    continue;
                }
                Err(DomainError::AuthenticationError(_)) => {
                    report.issue = Some("denied");
                    break;
                }
                Err(DomainError::NotFound(_)) => {
                    report.issue = Some("unsupported");
                    break;
                }
                Err(_) => {
                    report.issue = Some("interrupted");
                    break;
                }
            }
            if !release_local {
                continue;
            }
            // Never delete on mere acceptance, timeout, or a superseded pairing.
            let root = archive.root.clone();
            let checked = item.clone();
            let remove = Box::new(move || files::remove_confirmed(&root, &checked));
            if archive
                .runtime
                .remove_archived_backup(item.name, remove)
                .await
                .is_ok()
            {
                report.freed_bytes += item.size;
                report.retained -= 1;
            } else {
                report.issue = Some("source");
            }
        }
        Ok(report)
    }

    async fn archive_one(&self, remote: &Remote, item: &Item) -> Result<bool> {
        if remote.archive(item, None).await? {
            return Ok(false);
        }
        let root = self.0.archive.root.clone();
        let descriptor = item.clone();
        let bytes = blocking(move || files::load(&root, &descriptor)).await?;
        if !remote.archive(item, Some(bytes)).await? {
            return Err(denied());
        }
        Ok(true)
    }
}
