use std::sync::Arc;

use tokio::sync::Semaphore;

use tt_adapter_storage_core::file_system::DataDirectory;
use tt_adapter_sync::sync::lan::continuity::Continuity;
use tt_adapter_sync::{
    AxumLanServerControl, HttpLanPairingClient, HttpTtPairingClient, InfrastructureSyncJobExecutor,
    LanPeerDiscovery, LanPeerStore, LanSyncStore, LocalLanAddressDiscovery, SyncAutomationStore,
    TtSyncRuntime,
};
use tt_application::services::lan_sync_service::{
    LanInboundService, LanSyncRuntimeState, LanSyncService,
};
use tt_application::services::sync_automation_service::SyncAutomationService;
use tt_application::services::sync_job_coordinator::SyncJobCoordinator;
use tt_application::services::tt_sync_service::TtSyncService;
use tt_domain::ios_policy::IosPolicyActivationReport;
use tt_ports::lan_sync::{LanPeerRepository, LanServerControl, LanSyncSettingsRepository};

use super::super::{HostEnvironment, adapters};
use crate::app::LanServer;

pub(super) struct SyncServices {
    pub(super) lan: Arc<LanServer>,
    pub(super) sync_job_coordinator: Arc<SyncJobCoordinator>,
    pub(super) tt_sync_service: Arc<TtSyncService>,
    pub(super) sync_automation_service: Arc<SyncAutomationService>,
}

pub(super) fn build(
    environment: &HostEnvironment,
    data_directory: &DataDirectory,
    backup_runtime: Arc<dyn tt_ports::settings::ChatBackupRuntime>,
    settings: Arc<dyn tt_ports::repositories::settings_repository::SettingsRepository>,
    store_lock: Arc<tokio::sync::Mutex<()>>,
    data_change_reconciler: Arc<adapters::ServiceCacheReconciler>,
    ios_policy: &IosPolicyActivationReport,
    local_mutation_gate: Arc<Semaphore>,
    database: Arc<dyn tt_ports::database::DatabaseFileAccess>,
) -> SyncServices {
    let product_user_agent = crate::product::USER_AGENT;
    let lan_runtime_state = Arc::new(LanSyncRuntimeState::new());
    let lan_settings_store = Arc::new(LanSyncStore::new(
        data_directory.default_user().to_path_buf(),
    ));
    let lan_peer_store = LanPeerStore::new(
        data_directory.default_user().to_path_buf(),
        crate::platform::identity::HOST_IDENTITY.platform,
    );
    let lan_settings_repository: Arc<dyn LanSyncSettingsRepository> = lan_settings_store.clone();
    let lan_peer_repository: Arc<dyn LanPeerRepository> = Arc::new(lan_peer_store.clone());
    let sync_job_events = environment.sync_job_events.clone();
    let pairing_approval = environment.pairing_approval.clone();
    let lan_discovery = LanPeerDiscovery::new(environment.lan_discovery_host.clone());
    let lan_sync_allowed = ios_policy.capabilities.sync.lan;
    let continuity = Arc::new(Continuity::new(
        data_directory.default_user().to_path_buf(),
        lan_peer_store.clone(),
        lan_discovery.clone(),
        product_user_agent.to_string(),
        local_mutation_gate.clone(),
        data_change_reconciler.clone(),
        backup_runtime,
        settings,
        store_lock,
    ));
    let tt_runtime = Arc::new(TtSyncRuntime::new(
        data_directory.root().to_path_buf(),
        data_directory.default_user().to_path_buf(),
    ));
    let sync_job_executor = Arc::new(InfrastructureSyncJobExecutor::new(
        data_directory.root().to_path_buf(),
        sync_job_events.clone(),
        lan_peer_store.clone(),
        lan_discovery.clone(),
        tt_runtime.clone(),
        product_user_agent,
        database.clone(),
        crate::platform::identity::HOST_IDENTITY.kind,
    ));
    let sync_job_coordinator = Arc::new(SyncJobCoordinator::new(
        sync_job_executor,
        data_change_reconciler,
        sync_job_events,
        local_mutation_gate,
    ));
    let lan_inbound_service = Arc::new(LanInboundService::new(
        lan_runtime_state.clone(),
        lan_settings_repository.clone(),
        lan_peer_repository.clone(),
        sync_job_coordinator.clone(),
        pairing_approval.clone(),
    ));
    let lan_server_control = AxumLanServerControl::new(
        data_directory.root().to_path_buf(),
        lan_peer_store,
        lan_inbound_service,
        environment.lan_server_events.clone(),
        lan_discovery.clone(),
        database,
    );
    let lan_server_control: Arc<dyn LanServerControl> = Arc::new(if lan_sync_allowed {
        lan_server_control.with_continuity(continuity.clone())
    } else {
        lan_server_control
    });
    let lan_sync_service = Arc::new(LanSyncService::new(
        lan_runtime_state,
        lan_settings_repository,
        lan_peer_repository,
        lan_server_control.clone(),
        Arc::new(LocalLanAddressDiscovery),
        Arc::new(lan_discovery),
        Arc::new(HttpLanPairingClient::new(product_user_agent)),
        pairing_approval,
        sync_job_coordinator.clone(),
    ));
    let tt_sync_service = Arc::new(TtSyncService::new(
        tt_runtime.clone(),
        Arc::new(HttpTtPairingClient::new(product_user_agent)),
        sync_job_coordinator.clone(),
    ));
    let lan = Arc::new(LanServer::new(
        lan_sync_service,
        lan_server_control,
        continuity,
        lan_settings_store.clone(),
        lan_sync_allowed,
    ));
    let sync_automation_service = Arc::new(SyncAutomationService::new(
        environment.sync_automation_events.clone(),
        Arc::new(SyncAutomationStore::new(
            data_directory.default_user().to_path_buf(),
        )),
        lan_settings_store,
        adapters::sync_automation_endpoint_catalog(tt_sync_service.clone()),
        lan.clone(),
        sync_job_coordinator.clone(),
    ));

    SyncServices {
        lan,
        sync_job_coordinator,
        tt_sync_service,
        sync_automation_service,
    }
}
