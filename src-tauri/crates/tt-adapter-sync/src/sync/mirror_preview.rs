use std::collections::HashMap;
use std::path::Path;

use tt_contracts::sync::{MirrorDownloadPreview, SyncOperationOptions};
use tt_domain::errors::DomainError;
use ttsync_contract::manifest::ManifestV2;
use ttsync_contract::peer::DeviceId;
use ttsync_contract::plan::SyncPlan;
use ttsync_contract::sync::{OVERWRITE_POLICY_FEATURE_V1, OverwritePolicy, SyncMode};
use ttsync_core::bundle::{FEATURE_BUNDLE_V1, FEATURE_ZSTD_V1};
use ttsync_core::dataset::ResolvedDatasetPolicy;
use ttsync_core::plan::validate_plan_scope;
use ttsync_http::client::SyncClient;

use super::http_client::{ensure_dataset_scope_v1, sync_error_to_domain};
use crate::tt_sync::fs::scan_manifest_with_policy;

pub(super) async fn download(
    client: SyncClient,
    root: &Path,
    device_id: &DeviceId,
    seed: &str,
    options: SyncOperationOptions,
) -> Result<MirrorDownloadPreview, DomainError> {
    let policy =
        ResolvedDatasetPolicy::from_selection(&options.selection).map_err(sync_error_to_domain)?;
    let status = client.status().await.map_err(sync_error_to_domain)?;
    ensure_dataset_scope_v1(&status, "Sync source")?;
    if options.overwrite_policy == OverwritePolicy::PreferNewer
        && !status
            .features
            .iter()
            .any(|value| value == OVERWRITE_POLICY_FEATURE_V1)
    {
        return Err(DomainError::InvalidData(
            "Sync source does not support prefer-newer overwrite policy".into(),
        ));
    }
    if options.require_bundle_zstd
        && ![FEATURE_BUNDLE_V1, FEATURE_ZSTD_V1]
            .iter()
            .all(|feature| status.features.iter().any(|value| value == *feature))
    {
        return Err(DomainError::InvalidData(
            "Sync source does not support compressed bundle downloads".into(),
        ));
    }

    let session = client
        .open_session(device_id, seed)
        .await
        .map_err(sync_error_to_domain)?;
    if !session.granted_permissions.read || !session.granted_permissions.mirror_delete {
        return Err(DomainError::AuthenticationError(
            "Mirror download is not granted by the source".into(),
        ));
    }
    // Use the saved target files without opening, closing, or replacing a live database.
    let target = scan_manifest_with_policy(root.to_path_buf(), policy.clone()).await?;
    let plan = client
        .pull_plan(
            &session.session_token,
            SyncMode::Mirror,
            options.overwrite_policy,
            options.selection,
            target.clone(),
        )
        .await
        .map_err(sync_error_to_domain)?;
    // Discard the preview plan without ever requesting transfer or committing it.
    if let Err(error) = client.abort(&session.session_token, &plan.plan_id).await {
        if policy
            .selection()
            .dataset_ids
            .iter()
            .any(|id| id == ttsync_core::database::DATASET_ID)
        {
            return Err(sync_error_to_domain(error));
        }
        tracing::warn!("Release mirror download preview: {error}");
    }
    summarize(plan, &target, &policy)
}

fn summarize(
    plan: SyncPlan,
    target: &ManifestV2,
    policy: &ResolvedDatasetPolicy,
) -> Result<MirrorDownloadPreview, DomainError> {
    validate_plan_scope(&plan, policy).map_err(sync_error_to_domain)?;
    let target_sizes: HashMap<&str, u64> = target
        .entries
        .iter()
        .map(|entry| (entry.path.as_str(), entry.size_bytes))
        .collect();
    let mut delete_bytes = 0_u64;
    let mut local_only_chats = Vec::new();
    for path in &plan.delete {
        let path = path.as_str();
        let size = target_sizes.get(path).ok_or_else(|| {
            DomainError::InvalidData(
                "Mirror plan removes a file outside the target manifest".into(),
            )
        })?;
        delete_bytes = delete_bytes
            .checked_add(*size)
            .ok_or_else(|| DomainError::InvalidData("Mirror plan deletion size overflow".into()))?;
        let chat = path
            .strip_prefix("default-user/chats/")
            .or_else(|| path.strip_prefix("default-user/group chats/"))
            .and_then(|name| name.strip_suffix(".jsonl"));
        if let Some(chat) = chat {
            local_only_chats.push(chat.to_owned());
        }
    }
    local_only_chats.sort_unstable();
    Ok(MirrorDownloadPreview {
        transfer_files: plan.files_total,
        transfer_bytes: plan.bytes_total,
        delete_files: plan.delete.len(),
        delete_bytes,
        local_only_chats,
    })
}
