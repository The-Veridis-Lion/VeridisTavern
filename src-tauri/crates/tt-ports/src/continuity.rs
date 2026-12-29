use async_trait::async_trait;
use tt_contracts::continuity::{ContinuitySelection, ContinuityStatus};
use tt_domain::errors::DomainError;

#[async_trait]
pub trait ContinuityService: Send + Sync {
    async fn backup_archive(
        &self,
        device_id: String,
        action: tt_contracts::continuity::ArchiveAction,
    ) -> Result<tt_contracts::continuity::ArchiveReport, DomainError>;
    async fn status(&self) -> Result<ContinuityStatus, DomainError>;
    async fn select(&self, selection: ContinuitySelection)
    -> Result<ContinuityStatus, DomainError>;
    async fn enable(&self, enabled: bool) -> Result<ContinuityStatus, DomainError>;
    async fn activity(&self, busy: bool, foreground: bool)
    -> Result<ContinuityStatus, DomainError>;
    async fn sync_now(&self) -> Result<ContinuityStatus, DomainError>;
    async fn merge_peer(&self, device_id: String) -> Result<ContinuityStatus, DomainError>;
}

#[async_trait]
pub trait ContinuityEvents: Send + Sync {
    fn status(&self, status: ContinuityStatus);
    async fn changed(&self, paths: Vec<String>) -> Result<(), DomainError>;
}
