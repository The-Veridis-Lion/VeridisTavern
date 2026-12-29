use crate::chat_jsonl::{parse_header_integrity, read_header_record_async};
use crate::commit_stage::{CommitSession, CommitStage};
use std::path::{Path, PathBuf};

use crate::file_system::persist_file;
use async_trait::async_trait;
use sha2::{Digest, Sha256};
use tokio::fs;
use tt_contracts::byte_commit::CommitBegin;
use tt_domain::errors::DomainError;
use tt_ports::repositories::chat_commit_repository::{
    ChatCommitOperation, ChatCommitRepository, ChatCommitTarget,
};

use super::integrity::verify_integrity_match;
use super::{ContentSignature, FileChatRepository};

// Keep digest semantics deterministic in unit tests; production only hashes on hardware backends.
#[cfg(test)]
fn new_content_hasher() -> Option<Sha256> {
    Some(Sha256::new())
}

#[cfg(all(not(test), target_arch = "aarch64", not(target_os = "windows")))]
fn new_content_hasher() -> Option<Sha256> {
    std::arch::is_aarch64_feature_detected!("sha2").then(Sha256::new)
}

#[cfg(all(not(test), any(target_arch = "x86", target_arch = "x86_64")))]
fn new_content_hasher() -> Option<Sha256> {
    (std::arch::is_x86_feature_detected!("sha")
        && std::arch::is_x86_feature_detected!("sse2")
        && std::arch::is_x86_feature_detected!("ssse3")
        && std::arch::is_x86_feature_detected!("sse4.1"))
    .then(Sha256::new)
}

#[cfg(all(
    not(test),
    not(any(
        all(target_arch = "aarch64", not(target_os = "windows")),
        target_arch = "x86",
        target_arch = "x86_64"
    ))
))]
fn new_content_hasher() -> Option<Sha256> {
    None
}

#[derive(PartialEq)]
struct Revision(Option<(u64, std::time::SystemTime)>);

impl Revision {
    async fn read(path: &Path) -> Result<Self, DomainError> {
        use super::windowed_payload_io::{
            map_existing_metadata_error, read_existing_payload_metadata,
        };
        match read_existing_payload_metadata(path).await {
            Ok(meta) => Ok(Self(Some((
                meta.len(),
                meta.modified()
                    .map_err(|e| map_existing_metadata_error(path, e))?,
            )))),
            Err(DomainError::NotFound(_)) => Ok(Self(None)),
            Err(error) => Err(error),
        }
    }
}

pub(super) struct CommitMetadata {
    revision: Option<Revision>,
    target: ChatCommitTarget,
    target_path: PathBuf,
    operation: ChatCommitOperation,
    content_hasher: Option<(u64, Sha256)>,
}

impl FileChatRepository {
    pub async fn cleanup_orphaned_chat_commit_staging(&self) {
        self.chat_commit_sessions.cleanup_orphans().await;
    }

    pub(super) async fn resolve_chat_commit_target(
        &self,
        target: &ChatCommitTarget,
    ) -> Result<PathBuf, DomainError> {
        match target {
            ChatCommitTarget::Character {
                character_id,
                file_name,
            } => {
                self.resolve_character_chat_path(character_id, file_name)
                    .await
            }
            ChatCommitTarget::Group { chat_id } => self.get_group_chat_path(chat_id),
        }
    }

    /// Drops cached reads of a chat whose file was just replaced.
    pub(super) async fn invalidate_chat_caches(
        &self,
        target: &ChatCommitTarget,
        path: &Path,
    ) -> Result<(), DomainError> {
        if let ChatCommitTarget::Character {
            character_id,
            file_name,
        } = target
        {
            let cache_key = self.get_cache_key(character_id, file_name)?;
            self.memory_cache.lock().await.remove(&cache_key);
        }
        self.remove_summary_cache_for_path(path).await;
        Ok(())
    }

    async fn commit_payload_stage(
        &self,
        target_path: &Path,
        stage: CommitStage,
        operation: ChatCommitOperation,
        revision: Option<Revision>,
        content_hasher: Option<(u64, Sha256)>,
    ) -> Result<(), DomainError> {
        let CommitStage {
            path,
            file,
            accepted_offset,
        } = stage;
        // Only the header is interpreted here; body validation belongs to readers.
        let incoming_integrity = {
            let mut reader = tokio::io::BufReader::new(
                super::windowed_payload_io::open_existing_payload_file(&path).await?,
            );
            let (header, _) = read_header_record_async(&mut reader)
                .await?
                .ok_or_else(|| {
                    DomainError::InvalidData("Chat payload must contain a header".into())
                })?;
            parse_header_integrity(&header)?
        };

        let content_signature = content_hasher.map(|(epoch, hasher)| {
            (
                epoch,
                ContentSignature {
                    byte_len: accepted_offset,
                    sha256: hasher.finalize().into(),
                },
            )
        });

        let _write_guard = self.acquire_payload_mutation_lock(target_path).await;
        if let ChatCommitOperation::CheckedPayload { integrity, .. } = &operation {
            if incoming_integrity.as_ref() != Some(integrity)
                || Some(Revision::read(target_path).await?) != revision
            {
                return Err(DomainError::Conflict("Chat changed during upload".into()));
            }
        }
        if !matches!(operation, ChatCommitOperation::Payload { force: true }) {
            let existing_integrity = self.read_chat_integrity_if_exists(target_path).await?;
            verify_integrity_match(existing_integrity.as_deref(), incoming_integrity.as_deref())?;
        }
        persist_file(file, &path, target_path).await?;
        if let Some((epoch, signature)) = content_signature {
            self.record_current_content_signature(target_path, epoch, signature)
                .await;
        }
        Ok(())
    }
}

#[async_trait]
impl ChatCommitRepository for FileChatRepository {
    async fn open_payload_jsonl(
        &self,
        target: ChatCommitTarget,
    ) -> Result<Box<dyn tt_ports::byte_reader::ByteReader>, DomainError> {
        let path = self.resolve_chat_commit_target(&target).await?;
        super::payload_reader::open_jsonl(&path).await
    }

    async fn open_payload_json(
        &self,
        target: ChatCommitTarget,
    ) -> Result<Box<dyn tt_ports::byte_reader::ByteReader>, DomainError> {
        let path = self.resolve_chat_commit_target(&target).await?;
        super::payload_reader::open_json_array(&path).await
    }

    async fn begin(
        &self,
        target: ChatCommitTarget,
        operation: ChatCommitOperation,
    ) -> Result<CommitBegin, DomainError> {
        let target_path = self.resolve_chat_commit_target(&target).await?;
        if let Some(parent) = target_path.parent() {
            fs::create_dir_all(parent).await.map_err(|error| {
                DomainError::InternalError(format!(
                    "Failed to create chat payload directory {}: {}",
                    parent.display(),
                    error
                ))
            })?;
        }
        let revision = if let ChatCommitOperation::CheckedPayload { integrity, exists } = &operation
        {
            let _guard = self.acquire_payload_snapshot_lock(&target_path).await;
            let revision = Revision::read(&target_path).await?;
            if revision.0.is_some() != *exists {
                return Err(DomainError::Conflict("Chat identity changed".into()));
            }
            if *exists {
                let stored = self.read_chat_integrity_from_path(&target_path).await?;
                // Legacy groups get their first identity on open. Bind it only
                // if the same file revision survives through the final frame.
                let first_group_save =
                    stored.is_none() && matches!(target, ChatCommitTarget::Group { .. });
                if !first_group_save && stored.as_ref() != Some(integrity) {
                    return Err(DomainError::Conflict("Chat identity changed".into()));
                }
            }
            Some(revision)
        } else {
            None
        };
        let should_hash = self
            .backup_policy
            .try_read()
            .is_ok_and(|policy| policy.automatic_enabled && !policy.history_disabled());
        let content_hasher = if should_hash
            && matches!(
                operation,
                ChatCommitOperation::Payload { .. } | ChatCommitOperation::CheckedPayload { .. }
            ) {
            match new_content_hasher() {
                Some(hasher) => Some((self.current_content_signature_epoch().await, hasher)),
                None => None,
            }
        } else {
            None
        };
        self.chat_commit_sessions
            .begin(CommitMetadata {
                revision,
                target,
                target_path,
                operation,
                content_hasher,
            })
            .await
    }

    async fn append(
        &self,
        session_id: &str,
        offset: u64,
        bytes: &[u8],
    ) -> Result<u64, DomainError> {
        self.chat_commit_sessions
            .append(session_id, offset, bytes, |metadata| {
                if let Some((_, hasher)) = metadata.content_hasher.as_mut() {
                    hasher.update(bytes);
                }
            })
            .await
    }

    async fn finish(
        &self,
        session_id: &str,
        expected_size: u64,
    ) -> Result<ChatCommitTarget, DomainError> {
        self.chat_commit_sessions
            .finish(session_id, expected_size, |session| async move {
                let CommitSession { stage, metadata } = session;
                let CommitMetadata {
                    revision,
                    target,
                    target_path,
                    operation,
                    content_hasher,
                } = metadata;
                let stage_path = stage.path.clone();
                let publish_path = stage.publish_path();
                match operation {
                    ChatCommitOperation::Payload { .. }
                    | ChatCommitOperation::CheckedPayload { .. } => {
                        self.commit_payload_stage(
                            &target_path,
                            stage,
                            operation,
                            revision,
                            content_hasher,
                        )
                        .await?
                    }
                    ChatCommitOperation::Metadata => {
                        drop(stage.file);
                        self.commit_metadata_stage(&target_path, &stage_path, &publish_path, None)
                            .await?
                    }
                    ChatCommitOperation::MetadataExtension { namespace } => {
                        drop(stage.file);
                        self.commit_metadata_stage(
                            &target_path,
                            &stage_path,
                            &publish_path,
                            Some(namespace),
                        )
                        .await?
                    }
                };
                self.invalidate_chat_caches(&target, &target_path).await?;
                Ok(target)
            })
            .await
    }

    async fn abort(&self, session_id: &str) -> Result<(), DomainError> {
        self.chat_commit_sessions.abort(session_id).await
    }
}
