use std::sync::Arc;

use serde::Serialize;
use tauri::State;
use tt_contracts::sync::{MirrorDownloadPreview, SyncEndpointRef, SyncOperationOptions};
use ttsync_contract::dataset::DATASET_POLICY_VERSION;
use ttsync_core::dataset::{
    supported_dataset_ids, supported_profile_ids, tauri_tavern_default_selection,
};

use crate::app::AppState;
use crate::presentation::commands::helpers::{
    ensure_ios_policy_allows, log_command, map_command_error,
};
use crate::presentation::errors::CommandError;

#[derive(Debug, Clone, Serialize)]
pub struct SyncDatasetCatalogDto {
    pub native_dataset_ids: Vec<&'static str>,
    pub policy_version: u32,
    pub supported_dataset_ids: Vec<String>,
    pub supported_profile_ids: Vec<String>,
    pub default_dataset_ids: Vec<String>,
}

#[tauri::command]
pub async fn sync_get_dataset_catalog() -> SyncDatasetCatalogDto {
    log_command("sync_get_dataset_catalog");
    SyncDatasetCatalogDto {
        native_dataset_ids: tt_adapter_sync::sync::lan::continuity::native_dataset_ids(),
        policy_version: DATASET_POLICY_VERSION,
        supported_dataset_ids: supported_dataset_ids(),
        supported_profile_ids: supported_profile_ids(),
        default_dataset_ids: tauri_tavern_default_selection().dataset_ids,
    }
}

#[tauri::command]
pub async fn sync_preview_mirror_download(
    app_state: State<'_, Arc<AppState>>,
    endpoint: SyncEndpointRef,
    options: SyncOperationOptions,
) -> Result<MirrorDownloadPreview, CommandError> {
    log_command("sync_preview_mirror_download");
    if matches!(endpoint, SyncEndpointRef::LanPeer { .. }) {
        ensure_ios_policy_allows(
            &app_state.ios_policy,
            app_state.ios_policy.capabilities.sync.lan,
            "sync.lan",
        )?;
    }
    app_state
        .services
        .sync_job_coordinator
        .preview_mirror_download(endpoint, options)
        .await
        .map_err(map_command_error("Failed to preview mirror download"))
}
