use std::io::{self, Write};
use std::path::{Path, PathBuf};

use tt_adapter_storage_core::file_system::replace_file_blocking;
use tt_domain::errors::DomainError;
use uuid::Uuid;
use sha2::{Digest, Sha256};
use crate::hashing::hex_lower;
use std::sync::Mutex;
static WORLD_PUBLICATION: Mutex<()> = Mutex::new(());

use super::{FileWorldInfoRepository, document};

impl FileWorldInfoRepository {
    pub async fn cleanup_orphaned_commit_staging(&self) {
        self.commit_sessions.cleanup_orphans().await;
    }

    pub(super) async fn publish_document(
        &self,
        target: PathBuf,
        json: Vec<u8>,
    ) -> Result<(), DomainError> {
        let directory = self.commit_sessions.directory().to_owned();
        tokio::task::spawn_blocking(move || {
            let document = document::Document::parse(&json).map_err(|error| {
                DomainError::InvalidData(format!("World info {}: {error}", target.display()))
            })?;
            let path = directory.join(format!("{}.publish", Uuid::new_v4()));
            let result = publish(&path, &target, document, None);
            if let Err(error) = std::fs::remove_file(&path)
                && error.kind() != io::ErrorKind::NotFound
            {
                tracing::warn!(
                    path = %path.display(), %error,
                    "Failed to clean world info publication stage"
                );
            }
            result
        })
        .await
        .map_err(task_error)?
    }
}

/// Every writer creates and atomically publishes the same validated document stage.
pub(super) fn publish(
    path: &Path,
    target: &Path,
    document: document::Document<'_>,
    expected: Option<&str>,
) -> Result<(), DomainError> {
    for parent in [path.parent(), target.parent()].into_iter().flatten() {
        std::fs::create_dir_all(parent).map_err(|error| io_error(parent, "create", error))?;
    }
    let mut file = std::fs::File::options()
        .create_new(true)
        .write(true)
        .open(path)
        .map_err(|error| io_error(path, "create", error))?;
    file.write_all(document.bytes())
        .map_err(|error| io_error(path, "write", error))?;
    drop(file);
    let _guard = WORLD_PUBLICATION.lock().map_err(|_| DomainError::InternalError("World publication unavailable".into()))?;
    if let Some(expected) = expected {
        let actual = match std::fs::read(target) {
            // A lost acknowledgement or a second identical edit is already durable.
            // Compare under the publication lock and leave the target untouched.
            Ok(bytes) if bytes == document.bytes() => return Ok(()),
            Ok(bytes) => hex_lower(&Sha256::digest(bytes)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => "missing".to_owned(),
            Err(error) => return Err(io_error(target, "read", error)),
        };
        if actual != expected {
            return Err(DomainError::Conflict("World book changed since it was opened; keep the local draft and reopen the current book".into()));
        }
    }
    replace_file_blocking(path, target)
}

pub(super) fn delete(path: &Path) -> Result<(), DomainError> {
    let _guard = WORLD_PUBLICATION.lock().map_err(|_| DomainError::InternalError("World publication unavailable".into()))?;
    std::fs::remove_file(path).map_err(|error| if error.kind() == io::ErrorKind::NotFound {
        DomainError::NotFound("World info file does not exist".into())
    } else { io_error(path, "delete", error) })
}

pub(super) fn io_error(path: &Path, operation: &str, error: io::Error) -> DomainError {
    DomainError::InternalError(format!(
        "Failed to {operation} world info file {}: {error}",
        path.display()
    ))
}

pub(super) fn task_error(error: tokio::task::JoinError) -> DomainError {
    DomainError::InternalError(format!("World info commit task failed: {error}"))
}

#[cfg(test)]
mod revision_tests {
    use super::*;

    #[test]
    fn stale_publication_preserves_the_existing_document() {
        let temp = tempfile::tempdir().unwrap();
        let target = temp.path().join("world.json");
        let original = br#"{"entries":{"0":{"content":"first"}}}"#;
        let remote = br#"{"entries":{"0":{"content":"remote"}}}"#;
        let stale = br#"{"entries":{"0":{"content":"stale"}}}"#;
        let original_revision = hex_lower(&Sha256::digest(original));
        publish(&temp.path().join("a.stage"), &target,
            document::Document::parse(original).unwrap(), Some("missing")).unwrap();
        publish(&temp.path().join("b.stage"), &target,
            document::Document::parse(remote).unwrap(), Some(&original_revision)).unwrap();
        publish(&temp.path().join("retry.stage"), &target,
            document::Document::parse(remote).unwrap(), Some(&original_revision)).unwrap();
        assert!(matches!(
            publish(&temp.path().join("new.stage"), &target,
                document::Document::parse(stale).unwrap(), Some("missing")),
            Err(DomainError::Conflict(_))
        ));
        assert!(matches!(
            publish(&temp.path().join("c.stage"), &target,
                document::Document::parse(stale).unwrap(), Some(&original_revision)),
            Err(DomainError::Conflict(_))
        ));
        assert_eq!(std::fs::read(&target).unwrap(), remote);
    }
}
