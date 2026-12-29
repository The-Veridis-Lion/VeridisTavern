//! Leaf IDs come from the same TT-Sync catalog used by the scope dialog.
//! Only independently publishable data goes through the file merge.
use super::{ContinuitySelection, DomainError, Result, preferences};
use std::sync::LazyLock;
use ttsync_contract::dataset::{DATASET_POLICY_VERSION, DatasetSelection};
use ttsync_core::dataset::{ResolvedDatasetPolicy, is_excluded};

const FOLDERS: &[&str] = &[
    "chat.group.metadata",
    "chat.group.history",
    "character.avatars",
    "preset.openai",
    "preset.novelai",
    "preset.textgen",
    "preset.kobold",
    "prompt.instruct",
    "prompt.context",
    "prompt.sysprompt",
    "prompt.reasoning",
    "quick.replies",
    "ui.themes",
    "ui.moving",
    "media.backgrounds",
    "media.assets",
    "media.user_images",
    "user.files",
    "user.workflows",
    "extensions.store",
];
const CORE: &[&str] = &[
    "settings.core",
    "settings.appearance",
    "settings.layout",
    "settings.presets",
];
pub(super) static ROOTS: LazyLock<Vec<(&str, &str)>> = LazyLock::new(|| {
    FOLDERS
        .iter()
        .map(|&id| {
            let policy = ResolvedDatasetPolicy::from_selection(&DatasetSelection::new(
                DATASET_POLICY_VERSION,
                vec![id.into()],
            ))
            .expect("known TT-Sync dataset");
            let root = policy.scan_roots()[0];
            let prefix = if id == "extensions.store" {
                "_tauritavern/"
            } else {
                "default-user/"
            };
            (id, root.strip_prefix(prefix).expect("known data root"))
        })
        .collect()
});

pub fn native_dataset_ids() -> Vec<&'static str> {
    ["chat.character.history", "character.cards", "world.info"]
        .into_iter()
        .chain(CORE.iter().chain(FOLDERS).copied())
        .collect()
}
pub(super) fn validate(selection: &mut ContinuitySelection) -> Result<()> {
    let ids = &mut selection.dataset_ids;
    ids.sort();
    ids.dedup();
    if ids
        .iter()
        .any(|s| !FOLDERS.contains(&s.as_str()) && !CORE.contains(&s.as_str()))
        || ids.iter().any(|s| s == "chat.group.metadata")
            != ids.iter().any(|s| s == "chat.group.history")
        || (!selection.chats && !selection.characters && !selection.worlds && ids.is_empty())
    {
        return Err(DomainError::InvalidData(
            "Choose supported data for both devices".into(),
        ));
    }
    Ok(())
}

pub(super) fn selected(s: &ContinuitySelection, id: &str) -> bool {
    s.dataset_ids.iter().any(|item| item == id)
}
pub(super) fn allows(s: &ContinuitySelection, path: &str) -> bool {
    if path.starts_with("chats/") {
        return s.chats;
    }
    if path.starts_with("characters/") {
        return s.characters;
    }
    if path.starts_with("worlds/") {
        return s.worlds;
    }
    preferences::dataset(path)
        .or_else(|| file_dataset(path))
        .is_some_and(|id| selected(s, id))
}

fn store_component(value: &str) -> bool {
    !value.is_empty()
        && !value.starts_with('.')
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-.".contains(&c))
}
pub(super) fn file_dataset(path: &str) -> Option<&'static str> {
    if is_excluded(path) {
        return None;
    }
    let &(id, root) = ROOTS
        .iter()
        .find(|(_, root)| path.strip_prefix(root).is_some_and(|p| p.starts_with('/')))?;
    let rest = &path[root.len() + 1..];
    let ext = rest
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default();
    let image = matches!(
        ext.as_str(),
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "avif" | "bmp"
    );
    let media = image
        || matches!(
            ext.as_str(),
            "mp3" | "wav" | "flac" | "ogg" | "opus" | "mp4" | "webm" | "m4a" | "m4v" | "mov"
        );
    let ok = match id {
        "extensions.store" => {
            let parts = rest.split('/').collect::<Vec<_>>();
            parts.len() == 4
                && parts.iter().all(|p| store_component(p))
                && match parts[1] {
                    "kv" => parts[3].strip_suffix(".json").is_some_and(store_component),
                    "blobs" => true,
                    _ => false,
                }
        }
        "media.backgrounds" => media && !rest.contains('/'),
        "media.user_images" => image,
        "media.assets" => {
            media
                || matches!(
                    ext.as_str(),
                    "json" | "vrm" | "glb" | "gltf" | "bin" | "moc3" | "exp3" | "motion3"
                )
        }
        "user.files" => {
            media
                || matches!(
                    ext.as_str(),
                    "txt" | "md" | "pdf" | "epub" | "docx" | "csv" | "json" | "rtf" | "odt" | "tsv"
                )
        }
        "user.workflows" => ext == "json",
        "chat.group.history" => !rest.contains('/') && rest.ends_with(".jsonl"),
        "character.avatars" => !rest.contains('/') && rest.ends_with(".png"),
        _ => !rest.contains('/') && rest.ends_with(".json"),
    };
    ok.then_some(id)
}

fn credentials(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Object(o) => o.iter().any(|(k, v)| {
            let k = k.to_ascii_lowercase().replace(['-', '_'], "");
            (matches!(
                k.as_str(),
                "apikey"
                    | "password"
                    | "accesstoken"
                    | "refreshtoken"
                    | "authorization"
                    | "privatekey"
                    | "proxypassword"
                    | "clientsecret"
                    | "secretkey"
            ) && !v.is_null()
                && v.as_str() != Some(""))
                || credentials(v)
        }),
        serde_json::Value::Array(a) => a.iter().any(credentials),
        _ => false,
    }
}
pub(super) fn validate_payload(id: &str, path: &str, data: &[u8]) -> Result<()> {
    if id.starts_with("chat.group.") {
        return super::groups::validate(path, data);
    }
    if path.ends_with(".json") && !path.contains("/blobs/") {
        let invalid = || DomainError::InvalidData("Invalid or private document".into());
        let doc: serde_json::Value = serde_json::from_slice(data).map_err(|_| invalid())?;
        if credentials(&doc)
            || (!matches!(id, "extensions.store" | "user.files" | "media.assets")
                && !doc.is_object()
                && !doc.is_array())
        {
            return Err(invalid());
        }
    }
    Ok(())
}

// The preset loader prefers the embedded name over the file stem. Patch just
// that field, preserving unknown fields, literal numbers and prompt contents.
pub(super) fn rename(path: &str, dest: &str, mut data: Vec<u8>) -> Result<Vec<u8>> {
    if path == dest
        || !file_dataset(path).is_some_and(|id| {
            id.starts_with("preset.")
                || id.starts_with("prompt.")
                || matches!(id, "quick.replies" | "ui.themes" | "ui.moving")
        })
    {
        return Ok(data);
    }
    if let Ok(doc) = serde_json::from_slice::<
        std::collections::HashMap<&str, &serde_json::value::RawValue>,
    >(&data)
        && let Some(value) = doc.get("name")
        && value.get().starts_with('"')
        && let Some(stem) = dest
            .rsplit('/')
            .next()
            .and_then(|v| v.strip_suffix(".json"))
    {
        let start = value.get().as_ptr() as usize - data.as_ptr() as usize;
        let end = start + value.get().len();
        data.splice(start..end, serde_json::to_vec(stem).expect("string"));
    }
    Ok(data)
}
