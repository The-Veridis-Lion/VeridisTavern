use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use tokio::sync::{Mutex, Notify};
use tokio::time::{Duration, sleep};
use tokio_util::sync::CancellationToken;
use ttsync_contract::peer::DeviceId;

use crate::services::sync_job_coordinator::SyncJobCoordinator;
use crate::services::sync_policy::{validate_scheduled_sync_rule, validate_sync_automation_config};
use tt_contracts::sync::{
    ResolvedSyncPolicy, SyncEndpointRef, SyncIntent, SyncJobReportResult, SyncJobRequest,
    SyncOperationOptions, SyncOrigin,
};
use tt_contracts::sync_automation::{
    SYNC_AUTOMATION_COLD_START_DELAY_SECS, ScheduledSyncRule, SyncAutomationConfig,
    SyncAutomationStatus, SyncAutomationTarget, SyncAutomationToastEvent, SyncAutomationToastLevel,
};
use tt_domain::errors::DomainError;
use tt_domain::models::lan_sync::LanServerSettings;
#[cfg(test)]
use tt_ports::sync_automation::{LoadedLanServerSettings, LoadedScheduledSyncRule};
pub use tt_ports::sync_automation::{
    SyncAutomationEndpointCatalog, SyncAutomationEventPublisher, SyncAutomationLanServerControl,
    SyncAutomationLanSettingsRepository, SyncAutomationRuleRepository,
};

pub struct SyncAutomationService {
    events: Arc<dyn SyncAutomationEventPublisher>,
    rule_repository: Arc<dyn SyncAutomationRuleRepository>,
    lan_settings_repository: Arc<dyn SyncAutomationLanSettingsRepository>,
    endpoint_catalog: Arc<dyn SyncAutomationEndpointCatalog>,
    lan_server: Arc<dyn SyncAutomationLanServerControl>,
    coordinator: Arc<SyncJobCoordinator>,
    config_lock: Mutex<()>,
    status: Mutex<SyncAutomationStatus>,
    notify: Notify,
}

impl SyncAutomationService {
    pub fn new(
        events: Arc<dyn SyncAutomationEventPublisher>,
        rule_repository: Arc<dyn SyncAutomationRuleRepository>,
        lan_settings_repository: Arc<dyn SyncAutomationLanSettingsRepository>,
        endpoint_catalog: Arc<dyn SyncAutomationEndpointCatalog>,
        lan_server: Arc<dyn SyncAutomationLanServerControl>,
        coordinator: Arc<SyncJobCoordinator>,
    ) -> Self {
        Self {
            events,
            rule_repository,
            lan_settings_repository,
            endpoint_catalog,
            lan_server,
            coordinator,
            config_lock: Mutex::new(()),
            status: Mutex::new(SyncAutomationStatus::default()),
            notify: Notify::new(),
        }
    }

    pub async fn run(self: Arc<Self>, cancel: CancellationToken) {
        self.start_lan_server_if_enabled().await;
        self.scheduler_loop(cancel).await;
    }

    pub async fn get_config(&self) -> Result<SyncAutomationConfig, DomainError> {
        let (rule, settings) = self.load_rule_and_settings().await?;
        Ok(SyncAutomationConfig::from_parts(settings.auto_start, rule))
    }

    pub async fn update_config(
        &self,
        config: SyncAutomationConfig,
    ) -> Result<SyncAutomationConfig, DomainError> {
        validate_sync_automation_config(&config)?;

        if config.lan_server_auto_start {
            self.lan_server.validate_allowed()?;
        }

        let rule = config.clone().into_rule();
        if let Some(server_device_id) = scheduled_server_id(&rule) {
            self.endpoint_catalog
                .validate_server(server_device_id, rule.sync_mode)
                .await?;
        }

        let _guard = self.config_lock.lock().await;
        let mut settings = self
            .lan_settings_repository
            .load_or_create_server_settings()
            .await?
            .settings;
        settings.auto_start = config.lan_server_auto_start;

        self.lan_settings_repository
            .save_server_settings(&settings)
            .await?;
        self.rule_repository.save_rule(&rule).await?;
        self.notify.notify_one();

        Ok(SyncAutomationConfig::from_parts(settings.auto_start, rule))
    }

    pub async fn get_status(&self) -> SyncAutomationStatus {
        self.status.lock().await.clone()
    }

    async fn load_rule_and_settings(
        &self,
    ) -> Result<(ScheduledSyncRule, LanServerSettings), DomainError> {
        // Never let a migration overwrite a concurrently saved TT-Sync rule.
        let _guard = self.config_lock.lock().await;
        let loaded_settings = self
            .lan_settings_repository
            .load_or_create_server_settings()
            .await?;
        let mut settings = loaded_settings.settings;
        let mut loaded = self.rule_repository.load_or_create_rule().await?;

        if let Some(auto_start) = loaded.legacy_lan_server_auto_start
            && loaded_settings.created
        {
            settings.auto_start = auto_start;
            self.lan_settings_repository
                .save_server_settings(&settings)
                .await?;
        }

        // Retire both canonical and pre-migration LAN schedules before validation.
        // The independent receiver preference still serves manual LAN transfers.
        if matches!(loaded.rule.target, Some(SyncAutomationTarget::Lan { .. })) {
            loaded.rule.enabled = false;
            loaded.rule.target = None;
            loaded.rewrite_canonical = true;
        } else if loaded.legacy_missing_sync_mode {
            loaded.rule.sync_mode = self
                .lan_settings_repository
                .load_manual_default_sync_mode()
                .await?;
        }

        validate_scheduled_sync_rule(&loaded.rule)?;

        if loaded.rewrite_canonical {
            self.rule_repository.save_rule(&loaded.rule).await?;
        }

        Ok((loaded.rule, settings))
    }

    async fn scheduler_loop(self: Arc<Self>, cancel: CancellationToken) {
        let mut next_run_at_ms = now_ms() + SYNC_AUTOMATION_COLD_START_DELAY_SECS * 1000;

        loop {
            let rule = match self.load_rule_and_settings().await {
                Ok((rule, _settings)) => rule,
                Err(error) => {
                    self.record_error(error.to_string()).await;
                    if wait_or_cancel(&cancel, Duration::from_secs(60)).await {
                        break;
                    }
                    continue;
                }
            };

            if scheduled_server_id(&rule).is_none() {
                self.set_next_run(None).await;
                tokio::select! {
                    _ = self.notify.notified() => {
                        let interval = self.load_rule_and_settings()
                            .await
                            .map(|(rule, _)| rule.interval_minutes)
                            .unwrap_or(rule.interval_minutes);
                        next_run_at_ms = now_ms() + interval_ms(interval);
                    }
                    _ = cancel.cancelled() => break,
                }
                continue;
            }

            self.set_next_run(Some(next_run_at_ms)).await;
            let wait_ms = next_run_at_ms.saturating_sub(now_ms());

            tokio::select! {
                _ = sleep(Duration::from_millis(wait_ms)) => {}
                _ = self.notify.notified() => {
                    let interval = self.load_rule_and_settings()
                        .await
                        .map(|(rule, _)| rule.interval_minutes)
                        .unwrap_or(rule.interval_minutes);
                    next_run_at_ms = now_ms() + interval_ms(interval);
                    continue;
                }
                _ = cancel.cancelled() => break,
            }

            let rule = match self.load_rule_and_settings().await {
                Ok((rule, _settings)) => rule,
                Err(error) => {
                    self.record_error(error.to_string()).await;
                    next_run_at_ms = now_ms() + 60_000;
                    continue;
                }
            };

            let completed = self.run_scheduled_upload(&rule).await;
            let next_rule = self
                .load_rule_and_settings()
                .await
                .map(|(rule, _settings)| rule)
                .unwrap_or(rule);
            next_run_at_ms = now_ms() + interval_ms(next_rule.interval_minutes);
            let scheduled_next_run_at_ms = scheduled_server_id(&next_rule).map(|_| next_run_at_ms);
            self.set_next_run(scheduled_next_run_at_ms).await;

            if completed {
                self.emit_toast_event(
                    SyncAutomationToastLevel::Info,
                    "Auto sync upload has completed as scheduled.",
                    None,
                    scheduled_next_run_at_ms,
                )
                .await;
            }
        }
    }

    async fn start_lan_server_if_enabled(&self) {
        let settings = match self.load_rule_and_settings().await {
            Ok((_rule, settings)) => settings,
            Err(error) => {
                self.record_error(error.to_string()).await;
                return;
            }
        };

        if !settings.auto_start {
            return;
        }

        if let Err(error) = self.lan_server.validate_allowed() {
            self.record_error(error.to_string()).await;
            self.emit_toast(
                SyncAutomationToastLevel::Warning,
                "LAN Sync auto-start failed.",
            )
            .await;
            return;
        }

        if let Err(error) = self.lan_server.start().await {
            self.record_error(error.to_string()).await;
            self.emit_toast(
                SyncAutomationToastLevel::Warning,
                "LAN Sync auto-start failed.",
            )
            .await;
        }
    }

    async fn run_scheduled_upload(&self, rule: &ScheduledSyncRule) -> bool {
        let Some(server_device_id) = scheduled_server_id(rule) else {
            return false;
        };
        let started_at_ms = now_ms();
        self.update_status(|status| {
            status.running = true;
            status.next_run_at_ms = None;
            status.last_attempt_at_ms = Some(started_at_ms);
            status.last_error = None;
            status.last_error_at_ms = None;
        })
        .await;

        let result = self.run_upload_job(server_device_id, rule).await;
        match result {
            Ok(()) => {
                let completed_at_ms = now_ms();
                self.update_status(|status| {
                    status.running = false;
                    status.last_success_at_ms = Some(completed_at_ms);
                    status.last_error = None;
                    status.last_error_at_ms = None;
                })
                .await;
                true
            }
            Err(error) => {
                let message = error.to_string();
                let failed_at_ms = now_ms();
                self.update_status(|status| {
                    status.running = false;
                    status.last_error_at_ms = Some(failed_at_ms);
                    status.last_error = Some(message.clone());
                })
                .await;
                self.emit_toast_with_detail(
                    SyncAutomationToastLevel::Warning,
                    "Auto sync upload failed.",
                    Some(message),
                )
                .await;
                false
            }
        }
    }

    async fn run_upload_job(
        &self,
        server_device_id: &str,
        rule: &ScheduledSyncRule,
    ) -> Result<(), DomainError> {
        self.endpoint_catalog
            .validate_server(server_device_id, rule.sync_mode)
            .await?;
        let server_device_id = parse_device_id(server_device_id)?;
        let overwrite_policy = self.lan_settings_repository.load_overwrite_policy().await?;
        let options = SyncOperationOptions {
            selection: rule.selection.clone(),
            overwrite_policy,
            require_bundle_zstd: rule.require_bundle_zstd,
        };

        let request = SyncJobRequest {
            endpoint: SyncEndpointRef::RemoteServer { server_device_id },
            intent: SyncIntent::ReplicateLocalToRemote,
            origin: SyncOrigin::Scheduled,
            policy: ResolvedSyncPolicy::Transfer {
                mode: rule.sync_mode,
                options,
            },
        };

        let report = self.coordinator.run(request).await;
        match report.result {
            SyncJobReportResult::Completed { .. } => Ok(()),
            SyncJobReportResult::RemoteRequestAccepted => Err(DomainError::InvalidData(
                "TT-Sync did not confirm upload completion".to_string(),
            )),
            SyncJobReportResult::Failed { message, .. } => Err(DomainError::InvalidData(message)),
        }
    }

    async fn set_next_run(&self, next_run_at_ms: Option<u64>) {
        self.update_status(|status| {
            status.next_run_at_ms = next_run_at_ms;
        })
        .await;
    }

    async fn record_error(&self, message: String) {
        let failed_at_ms = now_ms();
        self.update_status(|status| {
            status.running = false;
            status.last_error_at_ms = Some(failed_at_ms);
            status.last_error = Some(message);
        })
        .await;
    }

    async fn update_status(&self, update: impl FnOnce(&mut SyncAutomationStatus)) {
        let snapshot = {
            let mut status = self.status.lock().await;
            update(&mut status);
            status.clone()
        };
        self.events.publish_status(snapshot);
    }

    async fn emit_toast(&self, level: SyncAutomationToastLevel, message: impl Into<String>) {
        self.emit_toast_with_detail(level, message, None).await;
    }

    async fn emit_toast_with_detail(
        &self,
        level: SyncAutomationToastLevel,
        message: impl Into<String>,
        detail: Option<String>,
    ) {
        self.emit_toast_event(level, message, detail, None).await;
    }

    async fn emit_toast_event(
        &self,
        level: SyncAutomationToastLevel,
        message: impl Into<String>,
        detail: Option<String>,
        next_run_at_ms: Option<u64>,
    ) {
        let payload = SyncAutomationToastEvent {
            level,
            message: message.into(),
            detail,
            next_run_at_ms,
        };
        self.events.publish_toast(payload);
    }
}

fn scheduled_server_id(rule: &ScheduledSyncRule) -> Option<&str> {
    match &rule.target {
        Some(SyncAutomationTarget::Tt { server_device_id }) if rule.enabled => {
            Some(server_device_id)
        }
        _ => None,
    }
}

async fn wait_or_cancel(cancel: &CancellationToken, duration: Duration) -> bool {
    tokio::select! {
        _ = sleep(duration) => false,
        _ = cancel.cancelled() => true,
    }
}

fn parse_device_id(value: &str) -> Result<DeviceId, DomainError> {
    DeviceId::new(value.to_string()).map_err(|error| DomainError::InvalidData(error.to_string()))
}

fn interval_ms(interval_minutes: u16) -> u64 {
    u64::from(interval_minutes) * 60 * 1000
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::sync::Mutex as StdMutex;

    use crate::services::data_change_reconciler::DataChangeReconciler;
    use crate::services::sync_job_coordinator::{SyncJobEventPublisher, SyncJobExecutor};
    use crate::services::sync_policy::default_scheduled_sync_rule;
    use async_trait::async_trait;
    use tt_contracts::sync::{
        LocalAppliedChangeSummary, SyncExecutionFailure, SyncExecutionKind, SyncExecutionReport,
        SyncJob, SyncJobEvent, SyncJobSummary,
    };
    use ttsync_contract::sync::{OverwritePolicy, SyncMode};

    #[derive(Default)]
    struct RecordingEvents {
        statuses: StdMutex<Vec<SyncAutomationStatus>>,
        toasts: StdMutex<Vec<SyncAutomationToastEvent>>,
    }

    impl SyncAutomationEventPublisher for RecordingEvents {
        fn publish_status(&self, status: SyncAutomationStatus) {
            self.statuses.lock().unwrap().push(status);
        }

        fn publish_toast(&self, event: SyncAutomationToastEvent) {
            self.toasts.lock().unwrap().push(event);
        }
    }

    struct NoopJobEvents;

    impl SyncJobEventPublisher for NoopJobEvents {
        fn publish_sync_job(&self, _event: SyncJobEvent) {}
    }

    #[derive(Default)]
    struct MemoryRuleRepository(StdMutex<Vec<ScheduledSyncRule>>);

    #[async_trait]
    impl SyncAutomationRuleRepository for MemoryRuleRepository {
        async fn load_or_create_rule(&self) -> Result<LoadedScheduledSyncRule, DomainError> {
            let rule = self
                .0
                .lock()
                .unwrap()
                .last()
                .cloned()
                .unwrap_or_else(default_scheduled_sync_rule);
            Ok(LoadedScheduledSyncRule::new(rule))
        }

        async fn save_rule(&self, rule: &ScheduledSyncRule) -> Result<(), DomainError> {
            self.0.lock().unwrap().push(rule.clone());
            Ok(())
        }
    }

    struct NoopLanSettingsRepository(OverwritePolicy);

    #[async_trait]
    impl SyncAutomationLanSettingsRepository for NoopLanSettingsRepository {
        async fn load_or_create_server_settings(
            &self,
        ) -> Result<LoadedLanServerSettings, DomainError> {
            Ok(LoadedLanServerSettings {
                settings: LanServerSettings {
                    port: 55555,
                    auto_start: false,
                },
                created: false,
            })
        }

        async fn save_server_settings(
            &self,
            _settings: &LanServerSettings,
        ) -> Result<(), DomainError> {
            Ok(())
        }

        async fn load_manual_default_sync_mode(&self) -> Result<SyncMode, DomainError> {
            Ok(SyncMode::Incremental)
        }

        async fn load_overwrite_policy(&self) -> Result<OverwritePolicy, DomainError> {
            Ok(self.0)
        }
    }

    struct MigratingRuleRepository {
        saved_rules: StdMutex<Vec<ScheduledSyncRule>>,
    }

    impl MigratingRuleRepository {
        fn new() -> Self {
            Self {
                saved_rules: StdMutex::new(Vec::new()),
            }
        }
    }

    #[async_trait]
    impl SyncAutomationRuleRepository for MigratingRuleRepository {
        async fn load_or_create_rule(&self) -> Result<LoadedScheduledSyncRule, DomainError> {
            Ok(LoadedScheduledSyncRule {
                rule: ScheduledSyncRule {
                    interval_minutes: 15,
                    ..default_scheduled_sync_rule()
                },
                legacy_lan_server_auto_start: Some(true),
                legacy_missing_sync_mode: true,
                rewrite_canonical: true,
            })
        }

        async fn save_rule(&self, rule: &ScheduledSyncRule) -> Result<(), DomainError> {
            self.saved_rules.lock().unwrap().push(rule.clone());
            Ok(())
        }
    }

    struct MigratingLanSettingsRepository {
        saved_settings: StdMutex<Vec<LanServerSettings>>,
        created: bool,
    }

    impl MigratingLanSettingsRepository {
        fn new(created: bool) -> Self {
            Self {
                saved_settings: StdMutex::new(Vec::new()),
                created,
            }
        }
    }

    #[async_trait]
    impl SyncAutomationLanSettingsRepository for MigratingLanSettingsRepository {
        async fn load_or_create_server_settings(
            &self,
        ) -> Result<LoadedLanServerSettings, DomainError> {
            Ok(LoadedLanServerSettings {
                settings: LanServerSettings {
                    port: 55555,
                    auto_start: false,
                },
                created: self.created,
            })
        }

        async fn save_server_settings(
            &self,
            settings: &LanServerSettings,
        ) -> Result<(), DomainError> {
            self.saved_settings.lock().unwrap().push(settings.clone());
            Ok(())
        }

        async fn load_manual_default_sync_mode(&self) -> Result<SyncMode, DomainError> {
            Ok(SyncMode::Mirror)
        }

        async fn load_overwrite_policy(&self) -> Result<OverwritePolicy, DomainError> {
            Ok(OverwritePolicy::Exact)
        }
    }

    struct AllowEndpointCatalog;

    #[async_trait]
    impl SyncAutomationEndpointCatalog for AllowEndpointCatalog {
        async fn validate_server(
            &self,
            _server_device_id: &str,
            _mode: SyncMode,
        ) -> Result<(), DomainError> {
            Ok(())
        }
    }

    struct ReadyLanServer;

    #[async_trait]
    impl SyncAutomationLanServerControl for ReadyLanServer {
        fn validate_allowed(&self) -> Result<(), DomainError> {
            Ok(())
        }

        async fn start(&self) -> Result<(), DomainError> {
            Ok(())
        }
    }

    #[derive(Default)]
    struct OutcomeExecutor {
        jobs: Arc<StdMutex<Vec<SyncJob>>>,
    }

    #[async_trait]
    impl SyncJobExecutor for OutcomeExecutor {
        async fn execute(&self, job: SyncJob) -> Result<SyncExecutionReport, SyncExecutionFailure> {
            self.jobs.lock().unwrap().push(job.clone());
            if job.execution == SyncExecutionKind::RequestRemotePull {
                return Ok(SyncExecutionReport::remote_request_accepted());
            }

            Ok(SyncExecutionReport::completed(
                SyncJobSummary::new(1, 64, 0),
                LocalAppliedChangeSummary::default(),
            ))
        }
    }

    struct NoopReconciler;

    #[async_trait]
    impl DataChangeReconciler for NoopReconciler {
        async fn reconcile(&self, _reason: &str) -> Result<(), DomainError> {
            Ok(())
        }
    }

    fn service_with_repositories(
        rule_repository: Arc<dyn SyncAutomationRuleRepository>,
        lan_settings_repository: Arc<dyn SyncAutomationLanSettingsRepository>,
    ) -> SyncAutomationService {
        SyncAutomationService::new(
            Arc::new(RecordingEvents::default()),
            rule_repository,
            lan_settings_repository,
            Arc::new(AllowEndpointCatalog),
            Arc::new(ReadyLanServer),
            Arc::new(SyncJobCoordinator::new(
                Arc::new(OutcomeExecutor::default()),
                Arc::new(NoopReconciler),
                Arc::new(NoopJobEvents),
                Arc::new(tokio::sync::Semaphore::new(1)),
            )),
        )
    }

    fn service() -> SyncAutomationService {
        service_with_repositories(
            Arc::new(MemoryRuleRepository::default()),
            Arc::new(NoopLanSettingsRepository(OverwritePolicy::Exact)),
        )
    }

    #[tokio::test]
    async fn legacy_rule_migration_moves_auto_start_and_manual_mode() {
        let rule_repository = Arc::new(MigratingRuleRepository::new());
        let lan_settings_repository = Arc::new(MigratingLanSettingsRepository::new(true));
        let service =
            service_with_repositories(rule_repository.clone(), lan_settings_repository.clone());

        let config = service.get_config().await.expect("migrate config");

        assert!(config.lan_server_auto_start);
        assert_eq!(config.sync_mode, SyncMode::Mirror);
        assert_eq!(
            lan_settings_repository
                .saved_settings
                .lock()
                .unwrap()
                .last()
                .map(|settings| settings.auto_start),
            Some(true),
        );
        assert_eq!(
            rule_repository
                .saved_rules
                .lock()
                .unwrap()
                .last()
                .map(|rule| rule.sync_mode),
            Some(SyncMode::Mirror),
        );
    }

    fn old_lan_rule() -> ScheduledSyncRule {
        ScheduledSyncRule {
            enabled: true,
            sync_mode: SyncMode::Mirror,
            target: Some(SyncAutomationTarget::Lan {
                device_id: "11111111-1111-4111-8111-111111111111".to_string(),
            }),
            ..default_scheduled_sync_rule()
        }
    }

    #[tokio::test]
    async fn startup_retires_old_lan_mirror_once_without_scheduling_or_toasts() {
        let rules = Arc::new(MemoryRuleRepository::default());
        rules.save_rule(&old_lan_rule()).await.unwrap();
        let events = Arc::new(RecordingEvents::default());
        let mut service = service();
        service.rule_repository = rules.clone();
        service.events = events.clone();
        let service = Arc::new(service);
        let cancel = CancellationToken::new();
        cancel.cancel();
        service.clone().run(cancel).await;

        let config = service.get_config().await.unwrap();
        assert!(!config.auto_sync_enabled);
        assert!(config.target.is_none());
        assert_eq!(rules.0.lock().unwrap().len(), 2);
        let stored = rules.load_or_create_rule().await.unwrap().rule;
        assert!(!stored.enabled && stored.target.is_none());
        let statuses = events.statuses.lock().unwrap();
        assert!(!statuses.is_empty());
        assert!(statuses.iter().all(|s| !s.running
            && s.next_run_at_ms.is_none()
            && s.last_attempt_at_ms.is_none()
            && s.last_error.is_none()));
        assert!(events.toasts.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn lan_schedules_are_rejected_before_writing_receiver_or_backup_preferences() {
        let rules = Arc::new(MemoryRuleRepository::default());
        let settings = Arc::new(MigratingLanSettingsRepository::new(false));
        let service = service_with_repositories(rules.clone(), settings.clone());
        for enabled in [true, false] {
            let rule = ScheduledSyncRule {
                enabled,
                ..old_lan_rule()
            };
            let config = SyncAutomationConfig::from_parts(true, rule);
            assert!(matches!(
                service.update_config(config).await,
                Err(DomainError::InvalidData(_))
            ));
        }
        assert!(rules.0.lock().unwrap().is_empty());
        assert!(settings.saved_settings.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn stale_lan_rule_cannot_start_a_job_or_emit_an_automation_message() {
        let mut service = service();
        let events = Arc::new(RecordingEvents::default());
        service.events = events.clone();
        for sync_mode in [SyncMode::Mirror, SyncMode::Incremental] {
            let rule = ScheduledSyncRule {
                sync_mode,
                ..old_lan_rule()
            };
            assert!(!service.run_scheduled_upload(&rule).await);
        }
        assert!(events.statuses.lock().unwrap().is_empty());
        assert!(events.toasts.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn completed_transfer_updates_last_success() {
        let service = service();
        let rule = ScheduledSyncRule {
            enabled: true,
            target: Some(SyncAutomationTarget::Tt {
                server_device_id: "22222222-2222-4222-8222-222222222222".to_string(),
            }),
            ..default_scheduled_sync_rule()
        };

        let config = SyncAutomationConfig::from_parts(false, rule);
        service.update_config(config).await.unwrap();
        let stored = service.get_config().await.unwrap().into_rule();
        let result = service.run_scheduled_upload(&stored).await;
        let status = service.get_status().await;

        assert!(result);
        assert!(status.last_success_at_ms.is_some());
        assert!(status.last_request_accepted_at_ms.is_none());
        assert!(status.last_error.is_none());
    }

    #[tokio::test]
    async fn scheduled_job_uses_current_global_overwrite_policy() {
        let jobs = Arc::new(StdMutex::new(Vec::new()));
        let service = SyncAutomationService::new(
            Arc::new(RecordingEvents::default()),
            Arc::new(MemoryRuleRepository::default()),
            Arc::new(NoopLanSettingsRepository(OverwritePolicy::PreferNewer)),
            Arc::new(AllowEndpointCatalog),
            Arc::new(ReadyLanServer),
            Arc::new(SyncJobCoordinator::new(
                Arc::new(OutcomeExecutor { jobs: jobs.clone() }),
                Arc::new(NoopReconciler),
                Arc::new(NoopJobEvents),
                Arc::new(tokio::sync::Semaphore::new(1)),
            )),
        );
        let rule = ScheduledSyncRule {
            enabled: true,
            target: Some(SyncAutomationTarget::Tt {
                server_device_id: "22222222-2222-4222-8222-222222222222".to_string(),
            }),
            ..default_scheduled_sync_rule()
        };

        assert!(service.run_scheduled_upload(&rule).await);
        let job = jobs.lock().unwrap().pop().expect("scheduled job");
        assert!(matches!(job.endpoint, SyncEndpointRef::RemoteServer { .. }));
        assert!(matches!(job.origin, SyncOrigin::Scheduled));
        match job.policy {
            ResolvedSyncPolicy::Transfer { options, .. } => {
                assert_eq!(options.overwrite_policy, OverwritePolicy::PreferNewer);
            }
            other => panic!("unexpected policy: {other:?}"),
        }
    }
}
