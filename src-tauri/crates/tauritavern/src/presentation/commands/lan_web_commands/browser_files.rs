//! The browser exchanges file bytes as data, never as executable same-origin assets.
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::path::PathBuf;
use tokio::{fs, io::AsyncWriteExt};

use super::super::file_commands::validate_upload_name;
use crate::app::AppState;

const MAX_BYTES: usize = 8 * 1024 * 1024;

fn valid_name(name: &str) -> bool {
    if validate_upload_name(name).ok().as_deref() != Some(name) || name.ends_with('.') {
        return false;
    }
    // Windows device names also refer to devices when followed by an extension.
    let stem = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        && !(stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && matches!(stem.as_bytes()[3], b'1'..=b'9'))
}

async fn root(state: &AppState) -> Option<PathBuf> {
    let dir = state
        .services
        .user_directory_service
        .get_default_user_directory()
        .await
        .ok()?;
    Some(PathBuf::from(dir.files))
}

async fn existing_file(root: &PathBuf, name: &str) -> Option<PathBuf> {
    let path = root.join(name);
    let meta = fs::symlink_metadata(&path).await.ok()?;
    if !meta.is_file() || meta.file_type().is_symlink() || meta.len() > MAX_BYTES as u64 {
        return None;
    }
    let canonical = fs::canonicalize(&path).await.ok()?;
    (canonical.parent() == Some(fs::canonicalize(root).await.ok()?.as_path())).then_some(canonical)
}

pub(super) async fn read(state: &AppState, name: &str) -> Option<Value> {
    if !valid_name(name) {
        return None;
    }
    let path = existing_file(&root(state).await?, name).await?;
    let bytes = fs::read(path).await.ok()?;
    if bytes.len() > MAX_BYTES {
        return None;
    }
    Some(json!({"data": STANDARD.encode(bytes)}))
}

pub(super) async fn upload(state: &AppState, name: &str, data: &str) -> Option<Value> {
    if !valid_name(name) {
        return None;
    }
    let bytes = STANDARD.decode(data).ok()?;
    if bytes.is_empty() || bytes.len() > MAX_BYTES {
        return None;
    }
    let root = root(state).await?;
    fs::create_dir_all(&root).await.ok()?;
    let path = fs::canonicalize(&root).await.ok()?.join(name);
    // Never replace an existing file or follow an existing symlink.
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .await
        .ok()?;
    if file.write_all(&bytes).await.is_err() || file.flush().await.is_err() {
        drop(file);
        let _ = fs::remove_file(path).await;
        return None;
    }
    Some(json!({"path": format!("/users/files/{name}")}))
}

pub(super) async fn delete(state: &AppState, name: &str) -> Option<Value> {
    if !valid_name(name) {
        return None;
    }
    let path = existing_file(&root(state).await?, name).await?;
    fs::remove_file(path).await.ok()?;
    Some(json!({"ok": true}))
}
