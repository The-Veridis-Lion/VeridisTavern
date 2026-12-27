use std::sync::Arc;

use async_trait::async_trait;
use ttsync_contract::sync::SyncMode;

use tt_application::services::tt_sync_service::TtSyncService;
use tt_domain::errors::DomainError;
use tt_ports::sync_automation::SyncAutomationEndpointCatalog;

pub(in crate::app::composition) fn sync_automation_endpoint_catalog(
    tt_sync_service: Arc<TtSyncService>,
) -> Arc<dyn SyncAutomationEndpointCatalog> {
    Arc::new(ServiceSyncAutomationEndpointCatalog { tt_sync_service })
}

struct ServiceSyncAutomationEndpointCatalog {
    tt_sync_service: Arc<TtSyncService>,
}

#[async_trait]
impl SyncAutomationEndpointCatalog for ServiceSyncAutomationEndpointCatalog {
    async fn validate_server(
        &self,
        server_device_id: &str,
        mode: SyncMode,
    ) -> Result<(), DomainError> {
        let servers = self.tt_sync_service.list_servers().await?;
        let server = servers
            .iter()
            .find(|server| server.server_device_id.as_str() == server_device_id)
            .ok_or_else(|| {
                DomainError::NotFound(format!("TT-Sync server not found: {server_device_id}"))
            })?;
        if !server.permissions.write {
            return Err(DomainError::AuthenticationError(
                "TT-Sync server does not grant write permission".to_string(),
            ));
        }
        if mode == SyncMode::Mirror && !server.permissions.mirror_delete {
            return Err(DomainError::AuthenticationError(
                "TT-Sync server does not grant mirror_delete permission".to_string(),
            ));
        }
        Ok(())
    }
}
