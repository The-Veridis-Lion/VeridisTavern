use crate::byte_reader::ByteReader;
use async_trait::async_trait;
use tt_contracts::byte_commit::CommitBegin;
use tt_domain::errors::DomainError;

/// What the staged JSON changes. Transport and publication share one lifecycle.
pub enum ChatCommitOperation {
    /// Replace the complete JSONL.
    Payload { force: bool },
    /// Reject an identity mismatch or a change during a remote upload.
    CheckedPayload { integrity: String, exists: bool },
    /// Replace `chat_metadata` on an existing file, retaining header fields and body bytes.
    Metadata,
    /// Set one namespace on the latest disk metadata; a staged JSON null deletes it.
    MetadataExtension { namespace: String },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ChatCommitTarget {
    Character {
        character_id: String,
        file_name: String,
    },
    Group {
        chat_id: String,
    },
}

/// Target-addressed chat file reads and atomic payload or metadata commits.
#[async_trait]
pub trait ChatCommitRepository: Send + Sync {
    /// The file's bytes as stored, bounded by its size when opened.
    async fn open_payload_jsonl(
        &self,
        target: ChatCommitTarget,
    ) -> Result<Box<dyn ByteReader>, DomainError>;

    /// The file's records as one JSON array.
    async fn open_payload_json(
        &self,
        target: ChatCommitTarget,
    ) -> Result<Box<dyn ByteReader>, DomainError>;

    async fn begin(
        &self,
        target: ChatCommitTarget,
        operation: ChatCommitOperation,
    ) -> Result<CommitBegin, DomainError>;

    async fn append(&self, session_id: &str, offset: u64, bytes: &[u8])
    -> Result<u64, DomainError>;

    async fn finish(
        &self,
        session_id: &str,
        expected_size: u64,
    ) -> Result<ChatCommitTarget, DomainError>;

    /// Aborting an absent or already-consumed session is a successful no-op.
    async fn abort(&self, session_id: &str) -> Result<(), DomainError>;
}
