//! One listener serves manual LAN sync and continuity.
//! Only a listener opened solely for continuity is released with that switch.

use std::sync::Arc;

use async_trait::async_trait;
use tokio::sync::Mutex;
use tt_application::services::lan_sync_service::LanSyncService;
use tt_contracts::continuity::ContinuityStatus;
use tt_domain::errors::DomainError;
use tt_domain::models::lan_sync::LanSyncStatus;
use tt_ports::continuity::ContinuityService;
use tt_ports::lan_sync::LanServerControl;
use tt_ports::sync_automation::SyncAutomationLanServerControl;

enum Ownership {
    Independent,
    Continuity,
    ShuttingDown,
}

pub(crate) struct LanServer {
    pub(crate) sync: Arc<LanSyncService>,
    pub(crate) continuity: Arc<dyn ContinuityService>,
    listener: Arc<dyn LanServerControl>,
    allowed: bool,
    ownership: Mutex<Ownership>,
}

impl LanServer {
    pub(crate) fn new(
        sync: Arc<LanSyncService>,
        listener: Arc<dyn LanServerControl>,
        continuity: Arc<dyn ContinuityService>,
        allowed: bool,
    ) -> Self {
        Self {
            sync,
            continuity,
            listener,
            allowed,
            ownership: Mutex::new(Ownership::Independent),
        }
    }

    async fn transition(&self) -> Result<tokio::sync::MutexGuard<'_, Ownership>, DomainError> {
        self.validate_allowed()?;
        let guard = self.ownership.lock().await;
        if matches!(*guard, Ownership::ShuttingDown) {
            return Err(DomainError::cancelled("LAN sync is shutting down"));
        }
        Ok(guard)
    }

    pub(crate) async fn start_server(&self) -> Result<LanSyncStatus, DomainError> {
        let mut owner = self.transition().await?;
        let status = self.sync.start_server().await?;
        *owner = Ownership::Independent;
        Ok(status)
    }

    pub(crate) async fn stop_server(&self) -> Result<(), DomainError> {
        let mut owner = self.transition().await?;
        // A deliberate LAN stop must not be undone by the next status request.
        // Close the listener even when saving the preference fails.
        let disabled = self.continuity.enable(false).await;
        self.sync.stop_server().await?;
        *owner = Ownership::Independent;
        disabled.map(|_| ())
    }

    pub(crate) async fn shutdown(&self) -> Result<(), DomainError> {
        *self.ownership.lock().await = Ownership::ShuttingDown;
        if self.allowed
            && let Err(error) = self.continuity.activity(true, false).await
        {
            tracing::warn!("Failed to pause continuity on exit: {error}");
        }
        self.sync.shutdown().await
    }

    async fn ensure_listener(&self, owner: &mut Ownership) -> Result<(), DomainError> {
        if self.listener.running_info().await.is_none() {
            if let Err(error) = self.sync.start_server().await {
                // start_server also reads status after binding. A failed read
                // must not leave an unclaimed port behind.
                if self.listener.running_info().await.is_some() {
                    self.sync.stop_server().await?;
                }
                return Err(error);
            }
            *owner = Ownership::Continuity;
        }
        Ok(())
    }

    pub(crate) async fn continuity_status(&self) -> Result<ContinuityStatus, DomainError> {
        let mut owner = self.transition().await?;
        let status = self.continuity.status().await?;
        if status.enabled {
            self.ensure_listener(&mut owner).await?;
        }
        Ok(status)
    }

    pub(crate) async fn enable_continuity(
        &self,
        enabled: bool,
    ) -> Result<ContinuityStatus, DomainError> {
        let mut owner = self.transition().await?;
        if enabled {
            self.ensure_listener(&mut owner).await?;
        }
        let result = self.continuity.enable(enabled).await;
        // A rejected opt-in releases its temporary port. A failed opt-out
        // leaves the existing service available until the switch is saved.
        let release = match &result {
            Ok(status) => !status.enabled,
            Err(_) => enabled,
        };
        if release && matches!(*owner, Ownership::Continuity) {
            self.sync.stop_server().await?;
            *owner = Ownership::Independent;
        }
        result
    }
}

#[async_trait]
impl SyncAutomationLanServerControl for LanServer {
    fn validate_allowed(&self) -> Result<(), DomainError> {
        if !self.allowed {
            return Err(DomainError::InvalidData(
                "LAN Sync is not allowed by the current platform policy".to_string(),
            ));
        }
        Ok(())
    }

    async fn start(&self) -> Result<(), DomainError> {
        self.start_server().await.map(|_| ())
    }
}
