use std::sync::Arc;

use serde::Serialize;
use tauri::{State, WebviewWindow};
use ttsync_contract::sync::{OverwritePolicy, SyncMode};

use crate::app::AppState;
use crate::presentation::commands::helpers::{
    ensure_ios_policy_allows, log_command, map_command_error,
};
use crate::presentation::commands::sync_pairing::{
    PairingPeer, ask_pairing_consent, ensure_pairing_consent,
};
use crate::presentation::errors::CommandError;
use tt_contracts::continuity::{ContinuitySelection, ContinuityStatus};
use tt_contracts::lan_discovery::LanDiscoveredDevice;
use tt_contracts::sync::{SyncJobReport, SyncOperationOptions};
use tt_domain::models::lan_sync::{LanPairTarget, LanSyncPairedDeviceSummary, LanSyncStatus};

fn ensure_lan_sync_allowed(app_state: &AppState) -> Result<(), CommandError> {
    ensure_ios_policy_allows(
        &app_state.ios_policy,
        app_state.ios_policy.capabilities.sync.lan,
        "sync.lan",
    )
}

#[tauri::command]
pub async fn continuity_status(
    app_state: State<'_, Arc<AppState>>,
) -> Result<ContinuityStatus, CommandError> {
    ensure_lan_sync_allowed(&app_state)?;
    app_state
        .services
        .lan
        .continuity_status()
        .await
        .map_err(map_command_error("Failed to get continuity status"))
}

#[tauri::command]
pub async fn continuity_select(
    app_state: State<'_, Arc<AppState>>,
    selection: ContinuitySelection,
) -> Result<ContinuityStatus, CommandError> {
    ensure_lan_sync_allowed(&app_state)?;
    app_state
        .services
        .lan
        .continuity
        .select(selection)
        .await
        .map_err(map_command_error("Failed to change continuity selection"))
}

#[tauri::command]
pub async fn continuity_enable(
    app_state: State<'_, Arc<AppState>>,
    enabled: bool,
) -> Result<ContinuityStatus, CommandError> {
    ensure_lan_sync_allowed(&app_state)?;
    app_state
        .services
        .lan
        .enable_continuity(enabled)
        .await
        .map_err(map_command_error("Failed to change continuity settings"))
}

#[tauri::command]
pub async fn lan_backup_archive(
    app_state: State<'_, Arc<AppState>>,
    device_id: String,
    action: tt_contracts::continuity::ArchiveAction,
) -> Result<tt_contracts::continuity::ArchiveReport, CommandError> {
    ensure_lan_sync_allowed(&app_state)?;
    app_state
        .services
        .lan
        .continuity
        .backup_archive(device_id, action)
        .await
        .map_err(map_command_error("Backup transfer failed"))
}

#[tauri::command]
pub async fn continuity_sync(
    app_state: State<'_, Arc<AppState>>,
    device_id: Option<String>,
) -> Result<ContinuityStatus, CommandError> {
    ensure_lan_sync_allowed(&app_state)?;
    app_state
        .services
        .lan
        .sync_continuity(device_id)
        .await
        .map_err(map_command_error("Failed to sync continuity changes"))
}

#[tauri::command]
pub async fn continuity_activity(
    app_state: State<'_, Arc<AppState>>,
    busy: bool,
    foreground: bool,
) -> Result<ContinuityStatus, CommandError> {
    ensure_lan_sync_allowed(&app_state)?;
    app_state
        .services
        .lan
        .continuity
        .activity(busy, foreground)
        .await
        .map_err(map_command_error("Failed to update continuity activity"))
}

#[tauri::command]
pub async fn lan_sync_get_status(
    app_state: State<'_, Arc<AppState>>,
) -> Result<LanSyncStatus, CommandError> {
    log_command("lan_sync_get_status");
    ensure_lan_sync_allowed(&app_state)?;

    app_state
        .services
        .lan
        .sync
        .get_status()
        .await
        .map_err(map_command_error("Failed to get LAN sync status"))
}

#[tauri::command]
pub async fn lan_sync_start_server(
    app_state: State<'_, Arc<AppState>>,
) -> Result<LanSyncStatus, CommandError> {
    log_command("lan_sync_start_server");
    ensure_lan_sync_allowed(&app_state)?;

    app_state
        .services
        .lan
        .start_server()
        .await
        .map_err(map_command_error("Failed to start LAN sync server"))
}

#[tauri::command]
pub async fn lan_sync_stop_server(app_state: State<'_, Arc<AppState>>) -> Result<(), CommandError> {
    log_command("lan_sync_stop_server");
    ensure_lan_sync_allowed(&app_state)?;

    app_state
        .services
        .lan
        .stop_server()
        .await
        .map_err(map_command_error("Failed to stop LAN sync server"))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LanSyncPairingCodeDto {
    pub code: String,
    pub expires_at_ms: u64,
}

#[tauri::command]
pub async fn lan_sync_create_pairing_code(
    app_state: State<'_, Arc<AppState>>,
) -> Result<LanSyncPairingCodeDto, CommandError> {
    log_command("lan_sync_create_pairing_code");
    ensure_lan_sync_allowed(&app_state)?;

    app_state
        .services
        .lan
        .create_pairing_code()
        .await
        .map(|(code, expires_at_ms)| LanSyncPairingCodeDto {
            code,
            expires_at_ms,
        })
        .map_err(map_command_error("Failed to create LAN pairing code"))
}

#[derive(Debug, Clone, Serialize)]
pub struct LanSyncPairedDeviceDto {
    pub device_id: String,
    pub device_name: String,
    pub platform: Option<String>,
    pub last_known_address: Option<String>,
    pub paired_at_ms: u64,
    pub last_sync_ms: Option<u64>,
}

impl From<LanSyncPairedDeviceSummary> for LanSyncPairedDeviceDto {
    fn from(device: LanSyncPairedDeviceSummary) -> Self {
        Self {
            device_id: device.device_id,
            device_name: device.device_name,
            platform: device.platform,
            last_known_address: device.last_known_address,
            paired_at_ms: device.paired_at_ms,
            last_sync_ms: device.last_sync_ms,
        }
    }
}

#[tauri::command]
pub async fn lan_sync_discover_devices(
    app_state: State<'_, Arc<AppState>>,
) -> Result<Vec<LanDiscoveredDevice>, CommandError> {
    log_command("lan_sync_discover_devices");
    ensure_lan_sync_allowed(&app_state)?;
    app_state
        .services
        .lan
        .sync
        .discover_devices()
        .await
        .map_err(map_command_error("Failed to discover LAN sync devices"))
}

#[tauri::command]
pub async fn lan_sync_connect_address(
    app_state: State<'_, Arc<AppState>>,
    address: String,
    locale: String,
    window: WebviewWindow,
) -> Result<(), CommandError> {
    log_command("lan_sync_connect_address");
    ensure_lan_sync_allowed(&app_state)?;
    let Some(target) = app_state
        .services
        .lan
        .sync
        .connect_address(&address)
        .await
        .map_err(map_command_error("Failed to connect to LAN device"))?
    else {
        return Ok(());
    };
    ensure_lan_pairing_consent(&window, &locale, &target, false).await?;
    app_state
        .services
        .lan
        .sync
        .pair(target)
        .await
        .map(|_| ())
        .map_err(map_command_error("Failed to connect to LAN device"))
}

#[tauri::command]
pub async fn lan_sync_set_device_name(
    app_state: State<'_, Arc<AppState>>,
    name: String,
) -> Result<(), CommandError> {
    log_command("lan_sync_set_device_name");
    ensure_lan_sync_allowed(&app_state)?;
    app_state
        .services
        .lan
        .sync
        .set_device_name(&name)
        .await
        .map_err(map_command_error("Failed to rename this device"))
}

#[tauri::command]
pub async fn lan_sync_pair_device(
    app_state: State<'_, Arc<AppState>>,
    device_id: String,
    verification_code: String,
    locale: String,
    window: WebviewWindow,
) -> Result<LanSyncPairedDeviceDto, CommandError> {
    log_command("lan_sync_pair_device");
    ensure_lan_sync_allowed(&app_state)?;
    let target = app_state
        .services
        .lan
        .sync
        .nearby_pair_target(&device_id)
        .await
        .map_err(map_command_error("Failed to pair LAN sync device"))?;
    ensure_lan_pairing_consent(&window, &locale, &target, true).await?;
    app_state
        .services
        .lan
        .sync
        .pair_with_code(target, verification_code)
        .await
        .map(LanSyncPairedDeviceDto::from)
        .map_err(map_command_error("Failed to pair LAN sync device"))
}

async fn ensure_lan_pairing_consent(
    window: &WebviewWindow,
    locale: &str,
    target: &LanPairTarget,
    uses_code: bool,
) -> Result<(), CommandError> {
    ensure_pairing_consent(
        window,
        locale,
        PairingPeer::LanDevice {
            name: target.device_name.as_deref(),
            host: &target.host,
            uses_code,
        },
    )
    .await
}

#[tauri::command]
pub async fn lan_sync_review_pairing(
    app_state: State<'_, Arc<AppState>>,
    request_id: String,
    locale: String,
    window: WebviewWindow,
) -> Result<(), CommandError> {
    log_command("lan_sync_review_pairing");
    ensure_lan_sync_allowed(&app_state)?;
    let service = &app_state.services.lan.sync;
    let request = service
        .claim_pairing_request(&request_id)
        .await
        .map_err(map_command_error("Failed to review LAN sync pairing"))?;
    let accepted = ask_pairing_consent(
        &window,
        &locale,
        PairingPeer::LanDevice {
            name: Some(&request.peer_device_name),
            host: &request.peer_ip,
            uses_code: request.code_verified,
        },
    )
    .await?;
    service
        .confirm_pairing(&request_id, accepted)
        .await
        .map_err(map_command_error("Failed to review LAN sync pairing"))
}

#[tauri::command]
pub async fn lan_sync_list_devices(
    app_state: State<'_, Arc<AppState>>,
) -> Result<Vec<LanSyncPairedDeviceDto>, CommandError> {
    log_command("lan_sync_list_devices");
    ensure_lan_sync_allowed(&app_state)?;

    app_state
        .services
        .lan
        .sync
        .list_paired_devices()
        .await
        .map(|devices| {
            devices
                .into_iter()
                .map(LanSyncPairedDeviceDto::from)
                .collect()
        })
        .map_err(map_command_error("Failed to list LAN sync devices"))
}

#[tauri::command]
pub async fn lan_sync_remove_device(
    app_state: State<'_, Arc<AppState>>,
    device_id: String,
) -> Result<(), CommandError> {
    log_command("lan_sync_remove_device");
    ensure_lan_sync_allowed(&app_state)?;

    app_state
        .services
        .lan
        .sync
        .remove_paired_device(&device_id)
        .await
        .map_err(map_command_error("Failed to remove LAN sync device"))?;
    app_state
        .services
        .lan
        .continuity
        .status()
        .await
        .map(|_| ())
        .map_err(map_command_error("Failed to refresh continuity selection"))
}

#[tauri::command]
pub async fn lan_sync_sync_from_device(
    app_state: State<'_, Arc<AppState>>,
    device_id: String,
    options: SyncOperationOptions,
) -> Result<SyncJobReport, CommandError> {
    log_command("lan_sync_sync_from_device");
    ensure_lan_sync_allowed(&app_state)?;

    app_state
        .services
        .lan
        .sync
        .sync_from_device(&device_id, options)
        .await
        .map_err(map_command_error("Failed to run LAN sync pull"))
}

#[tauri::command]
pub async fn lan_sync_push_to_device(
    app_state: State<'_, Arc<AppState>>,
    device_id: String,
    options: SyncOperationOptions,
) -> Result<SyncJobReport, CommandError> {
    log_command("lan_sync_push_to_device");
    ensure_lan_sync_allowed(&app_state)?;

    app_state
        .services
        .lan
        .sync
        .push_to_device(&device_id, options)
        .await
        .map_err(map_command_error("Failed to request LAN sync push"))
}

#[tauri::command]
pub async fn lan_sync_set_sync_mode(
    app_state: State<'_, Arc<AppState>>,
    mode: SyncMode,
    persist: bool,
) -> Result<(), CommandError> {
    log_command("lan_sync_set_sync_mode");
    ensure_lan_sync_allowed(&app_state)?;

    app_state
        .services
        .lan
        .sync
        .set_sync_mode(mode, persist)
        .await
        .map_err(map_command_error("Failed to set LAN sync mode"))
}

#[tauri::command]
pub async fn lan_sync_clear_sync_mode_override(
    app_state: State<'_, Arc<AppState>>,
) -> Result<(), CommandError> {
    log_command("lan_sync_clear_sync_mode_override");
    ensure_lan_sync_allowed(&app_state)?;

    app_state.services.lan.sync.clear_sync_mode_override().await;
    Ok(())
}

#[tauri::command]
pub async fn lan_sync_set_overwrite_policy(
    app_state: State<'_, Arc<AppState>>,
    overwrite_policy: OverwritePolicy,
) -> Result<(), CommandError> {
    log_command("lan_sync_set_overwrite_policy");
    ensure_lan_sync_allowed(&app_state)?;

    app_state
        .services
        .lan
        .sync
        .set_overwrite_policy(overwrite_policy)
        .await
        .map_err(map_command_error("Failed to set sync overwrite policy"))
}
