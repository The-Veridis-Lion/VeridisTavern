use std::sync::Arc;

use tauri::{Manager, ResourceId, Runtime, State, Webview, WebviewWindow};

use crate::app::AppState;
use crate::app::dev_observability::DevObservabilityHub;
use crate::presentation::commands::byte_reader_commands::ByteResource;
use crate::presentation::commands::chunk_body::{chunk_bytes_from_request, commit_headers};
use crate::presentation::commands::helpers::{
    ensure_ios_policy_allows, log_command, map_command_error,
};
use crate::presentation::commands::keys_exposure::ensure_keys_exposure_consent;
use crate::presentation::commands::request_proxy::ensure_request_proxy_consent;
use crate::presentation::errors::CommandError;
use tt_application::dto::settings_dto::{
    RequestProxySettingsDto, SettingsSnapshotDto, TauriTavernSettingsDto,
    UpdateTauriTavernSettingsDto, UserSettingsDto, UserSettingsRevisionDto,
    UserSettingsSaveResultDto,
};
use tt_application::services::host_resource_service::HostResourceService;
use tt_contracts::byte_commit::CommitBegin;
use tt_contracts::chat::ChatBackupStorageStats;
use tt_domain::models::settings::RequestProxySettings;
use tt_domain::errors::DomainError;
use tt_ports::byte_reader::ByteReader;

/// The first document can paint before AppState exists. Keep recovery launches unstyled.
#[tauri::command]
pub async fn get_startup_splash_css(
    paths: State<'_, crate::infrastructure::paths::RuntimePaths>,
    safe_mode: State<'_, Arc<crate::app::SafeMode>>,
) -> Result<Option<String>, CommandError> {
    if safe_mode.rescue_requested() || safe_mode.prompt().is_some() {
        return Ok(None);
    }
    let user_root = paths.data_root.join("default-user");
    Ok(tt_adapter_storage_core::FileSettingsRepository::startup_css(&user_root).await)
}

#[tauri::command]
pub async fn get_tauritavern_settings(
    app_state: State<'_, Arc<AppState>>,
) -> Result<TauriTavernSettingsDto, CommandError> {
    log_command("get_tauritavern_settings");

    app_state
        .services
        .settings_service
        .get_tauritavern_settings()
        .await
        .map_err(map_command_error("Failed to get VeridisTavern settings"))
}

#[tauri::command]
pub async fn get_chat_backup_storage_stats(
    app_state: State<'_, Arc<AppState>>,
) -> Result<Option<ChatBackupStorageStats>, CommandError> {
    log_command("get_chat_backup_storage_stats");

    app_state
        .services
        .settings_service
        .get_chat_backup_storage_stats()
        .await
        .map_err(map_command_error("Failed to get chat backup storage stats"))
}

#[cfg(target_os = "windows")]
#[tauri::command]
pub async fn update_tauritavern_settings(
    dto: UpdateTauriTavernSettingsDto,
    app_state: State<'_, Arc<AppState>>,
    observability: State<'_, Arc<DevObservabilityHub>>,
    host_resources: State<'_, Arc<HostResourceService>>,
    tray_state: State<'_, Arc<crate::presentation::windows_tray::WindowsTrayState>>,
) -> Result<TauriTavernSettingsDto, CommandError> {
    log_command("update_tauritavern_settings");

    let agent_retention_settings_updated = has_agent_retention_settings_update(&dto);

    let settings = app_state
        .services
        .settings_service
        .update_tauritavern_settings(dto)
        .await
        .map_err(map_command_error("Failed to update VeridisTavern settings"))?;

    tray_state.set_close_to_tray_on_close(settings.close_to_tray_on_close);
    host_resources.set_avatar_persona_original_images_enabled(
        settings.avatar_persona_original_images_enabled,
    );

    observability.apply_llm_api_log_retention(settings.dev.llm_api_keep);

    if agent_retention_settings_updated {
        app_state
            .services
            .agent_run_retention_automation_service
            .notify_settings_changed();
    }

    Ok(settings)
}

#[cfg(not(target_os = "windows"))]
#[tauri::command]
pub async fn update_tauritavern_settings(
    dto: UpdateTauriTavernSettingsDto,
    app_state: State<'_, Arc<AppState>>,
    observability: State<'_, Arc<DevObservabilityHub>>,
    host_resources: State<'_, Arc<HostResourceService>>,
) -> Result<TauriTavernSettingsDto, CommandError> {
    log_command("update_tauritavern_settings");

    let agent_retention_settings_updated = has_agent_retention_settings_update(&dto);

    let settings = app_state
        .services
        .settings_service
        .update_tauritavern_settings(dto)
        .await
        .map_err(map_command_error("Failed to update VeridisTavern settings"))?;

    host_resources.set_avatar_persona_original_images_enabled(
        settings.avatar_persona_original_images_enabled,
    );

    observability.apply_llm_api_log_retention(settings.dev.llm_api_keep);

    if agent_retention_settings_updated {
        app_state
            .services
            .agent_run_retention_automation_service
            .notify_settings_changed();
    }

    Ok(settings)
}

#[tauri::command]
pub async fn set_keys_exposure(
    allowed: bool,
    locale: String,
    app_state: State<'_, Arc<AppState>>,
    window: WebviewWindow,
) -> Result<(), CommandError> {
    log_command(format!("set_keys_exposure {allowed}"));

    if allowed {
        ensure_keys_exposure_consent(&window, &locale).await?;
    }
    app_state
        .services
        .settings_service
        .set_keys_exposure(allowed)
        .await
        .map_err(map_command_error("Failed to set keys exposure"))
}

#[tauri::command]
pub async fn set_request_proxy(
    settings: RequestProxySettingsDto,
    locale: String,
    app_state: State<'_, Arc<AppState>>,
    window: WebviewWindow,
) -> Result<(), CommandError> {
    log_command("set_request_proxy");

    let proxy = RequestProxySettings::from(settings);
    if proxy.enabled {
        ensure_ios_policy_allows(
            &app_state.ios_policy,
            app_state.ios_policy.capabilities.network.request_proxy,
            "network.request_proxy",
        )?;
    }
    if let Some(server) = proxy
        .proxy_url()
        .map_err(map_command_error("Failed to set request proxy"))?
    {
        ensure_request_proxy_consent(&window, &locale, &server).await?;
    }
    app_state
        .services
        .settings_service
        .set_request_proxy(proxy)
        .await
        .map_err(map_command_error("Failed to set request proxy"))
}

#[tauri::command]
pub async fn begin_settings_commit(
    expected_revision: Option<UserSettingsRevisionDto>,
    app_state: State<'_, Arc<AppState>>,
) -> Result<CommitBegin, CommandError> {
    app_state
        .services
        .settings_service
        .begin_commit(expected_revision)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn append_settings_commit_chunk(
    request: tauri::ipc::Request<'_>,
    app_state: State<'_, Arc<AppState>>,
) -> Result<u64, CommandError> {
    let (session_id, offset) = commit_headers(&request)?;
    let bytes = chunk_bytes_from_request(&request)?;
    app_state
        .services
        .settings_service
        .append_commit(session_id, offset, &bytes)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn finish_settings_commit(
    session_id: String,
    expected_size: u64,
    app_state: State<'_, Arc<AppState>>,
) -> Result<UserSettingsSaveResultDto, CommandError> {
    app_state
        .services
        .settings_service
        .finish_commit(&session_id, expected_size)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn abort_settings_commit(
    session_id: String,
    app_state: State<'_, Arc<AppState>>,
) -> Result<(), CommandError> {
    app_state
        .services
        .settings_service
        .abort_commit(&session_id)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn get_world_info_names(app_state: State<'_, Arc<AppState>>) -> Result<Vec<String>, CommandError> {
    app_state.services.settings_service.get_world_info_names().await
        .map_err(map_command_error("Failed to list world info names"))
}

#[tauri::command]
pub async fn get_sillytavern_settings(
    app_state: State<'_, Arc<AppState>>,
) -> Result<tauri::ipc::Response, CommandError> {
    let result = app_state
        .services
        .settings_service
        .get_sillytavern_settings()
        .await
        .map_err(map_command_error("Failed to get SillyTavern settings"))?;
    Ok(tauri::ipc::Response::new(result.bytes.to_vec()))
}

// The aggregate is immutable. Avoid a second whole-payload Vec and the
// single potentially huge WKWebView IPC response on native iOS.
const SETTINGS_READ_CHUNK_BYTES: usize = 128 * 1024;

struct SettingsSnapshotState {
    bytes: Option<Arc<Vec<u8>>>,
    position: usize,
    last_read: tokio::time::Instant,
    expired: bool,
}

struct SettingsSnapshotReader {
    state: Arc<std::sync::Mutex<SettingsSnapshotState>>,
}
impl SettingsSnapshotReader {
    fn new(bytes: Arc<Vec<u8>>, idle_timeout: std::time::Duration) -> Self {
        let state = Arc::new(std::sync::Mutex::new(SettingsSnapshotState {
            bytes: Some(bytes), position: 0, last_read: tokio::time::Instant::now(), expired: false,
        }));
        // A WebContent process termination can prevent JS from closing its
        // resource, although the native host lives on. Do not retain the old
        // settings aggregate indefinitely. The task itself owns only Weak.
        let weak = Arc::downgrade(&state);
        tokio::spawn(async move {
            let mut deadline = tokio::time::Instant::now() + idle_timeout;
            loop {
                tokio::time::sleep_until(deadline).await;
                let Some(state) = weak.upgrade() else { break; };
                let mut state = state.lock().expect("settings snapshot lock");
                if state.bytes.is_none() { break; }
                deadline = state.last_read + idle_timeout;
                if tokio::time::Instant::now() >= deadline {
                    state.bytes = None;
                    state.expired = true;
                    break;
                }
            }
        });
        Self { state }
    }
}
#[async_trait::async_trait]
impl ByteReader for SettingsSnapshotReader {
    async fn read(&mut self, buffer: &mut [u8]) -> Result<usize, DomainError> {
        let mut state = self.state.lock().expect("settings snapshot lock");
        if state.expired {
            return Err(DomainError::Cancelled("Settings read expired; reopen settings".to_owned()));
        }
        let Some(bytes) = state.bytes.as_ref() else { return Ok(0); };
        let position = state.position;
        let count = buffer.len().min(bytes.len() - position);
        buffer[..count].copy_from_slice(&bytes[position..position + count]);
        let finished = position + count == bytes.len();
        state.position += count;
        state.last_read = tokio::time::Instant::now();
        if finished { state.bytes = None; }
        Ok(count)
    }
}

/// Existing settings response ABI remains unchanged for other native hosts
/// and LAN clients. The iOS fetch route consumes this local resource instead.
#[tauri::command]
pub async fn open_sillytavern_settings_json<R: Runtime>(
    webview: Webview<R>,
    app_state: State<'_, Arc<AppState>>,
) -> Result<ResourceId, CommandError> {
    let result = app_state.services.settings_service.get_sillytavern_settings().await
        .map_err(map_command_error("Failed to open SillyTavern settings"))?;
    let reader = SettingsSnapshotReader::new(result.bytes, std::time::Duration::from_secs(120));
    Ok(webview.resources_table().add(ByteResource::new(Box::new(reader), SETTINGS_READ_CHUNK_BYTES)))
}

#[cfg(test)]
mod settings_snapshot_reader_tests {
    use super::*;
    use std::time::Duration;
    #[tokio::test]
    async fn settings_reader_delivers_exact_shared_bytes_and_releases_at_eof() {
        let original = Arc::new(("世界\"🙂".repeat(128_000)).into_bytes());
        let weak = Arc::downgrade(&original);
        let mut reader = SettingsSnapshotReader::new(original.clone(), Duration::from_secs(2));
        let mut output = Vec::new();
        let mut buffer = vec![0; SETTINGS_READ_CHUNK_BYTES];
        loop {
            let count = reader.read(&mut buffer).await.unwrap();
            if count == 0 { break; }
            assert!(count <= SETTINGS_READ_CHUNK_BYTES);
            output.extend_from_slice(&buffer[..count]);
        }
        assert_eq!(output.as_slice(), original.as_slice());
        drop(original);
        assert!(weak.upgrade().is_none());
    }
    #[tokio::test]
    async fn abandoned_reader_expires_without_holding_snapshot() {
        let original = Arc::new(vec![17; 256 * 1024]);
        let weak = Arc::downgrade(&original);
        let mut reader = SettingsSnapshotReader::new(original, Duration::from_millis(20));
        tokio::time::timeout(Duration::from_secs(2), async {
            while weak.upgrade().is_some() { tokio::time::sleep(Duration::from_millis(8)).await; }
        }).await.unwrap();
        assert!(matches!(reader.read(&mut [0; 64]).await, Err(DomainError::Cancelled(_))));
    }
    #[tokio::test]
    async fn dropping_reader_releases_snapshot_immediately() {
        let original = Arc::new(vec![17; 256 * 1024]);
        let weak = Arc::downgrade(&original);
        let reader = SettingsSnapshotReader::new(original, Duration::from_secs(120));
        drop(reader);
        assert!(weak.upgrade().is_none());
    }
}

#[tauri::command]
pub async fn create_settings_snapshot(
    app_state: State<'_, Arc<AppState>>,
) -> Result<(), CommandError> {
    log_command("create_settings_snapshot");

    app_state
        .services
        .settings_service
        .create_snapshot()
        .await
        .map_err(map_command_error("Failed to create settings snapshot"))
}

#[tauri::command]
pub async fn get_settings_snapshots(
    app_state: State<'_, Arc<AppState>>,
) -> Result<Vec<SettingsSnapshotDto>, CommandError> {
    log_command("get_settings_snapshots");

    app_state
        .services
        .settings_service
        .get_snapshots()
        .await
        .map_err(map_command_error("Failed to get settings snapshots"))
}

#[tauri::command]
pub async fn load_settings_snapshot(
    name: String,
    app_state: State<'_, Arc<AppState>>,
) -> Result<UserSettingsDto, CommandError> {
    log_command(format!("load_settings_snapshot - {}", name));

    app_state
        .services
        .settings_service
        .load_snapshot(&name)
        .await
        .map_err(map_command_error("Failed to load settings snapshot"))
}

#[tauri::command]
pub async fn restore_settings_snapshot(
    name: String,
    app_state: State<'_, Arc<AppState>>,
) -> Result<(), CommandError> {
    log_command(format!("restore_settings_snapshot - {}", name));

    app_state
        .services
        .settings_service
        .restore_snapshot(&name)
        .await
        .map_err(map_command_error("Failed to restore settings snapshot"))
}

fn has_agent_retention_settings_update(dto: &UpdateTauriTavernSettingsDto) -> bool {
    dto.agent
        .as_ref()
        .and_then(|agent| agent.retention.as_ref())
        .is_some()
}
