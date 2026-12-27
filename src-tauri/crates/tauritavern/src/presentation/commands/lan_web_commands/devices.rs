//! A remembered browser is allowed to request a new handoff. It never owns
//! the desktop's writer permit, session CSRF or provider profile across visits.
use super::{Host, LanWeb};
use crate::infrastructure::paths::RuntimePaths;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    net::Ipv4Addr,
    path::{Path, PathBuf},
};
use tauri::{Manager, WebviewWindow};
use tokio::sync::OwnedSemaphorePermit;
use tt_adapter_storage_core::file_system::{persist_json_file, read_json_file};
use tt_domain::errors::DomainError;
use uuid::Uuid;

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Device {
    pub name: String,
    pub secure: bool,
}
pub(super) type Devices = BTreeMap<String, Device>;

#[derive(Serialize)]
pub(crate) struct DeviceView {
    id: String,
    name: String,
    secure: bool,
    connected: bool,
}

fn digest(data: &[u8]) -> String {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    URL_SAFE_NO_PAD.encode(Sha256::digest(data))
}
pub(super) fn id(proof: Uuid) -> String {
    digest(proof.as_bytes())
}

pub(super) fn path(window: &WebviewWindow) -> Result<PathBuf, String> {
    let local = window
        .path()
        .app_local_data_dir()
        .map_err(|e| e.to_string())?;
    let root = window.state::<RuntimePaths>();
    // Keep browser grants out of synced content and scope them to this data root.
    Ok(local.join("lan-web-devices").join(format!(
        "{}.json",
        digest(root.data_root.as_os_str().as_encoded_bytes())
    )))
}

pub(super) async fn read(file: &Path) -> Result<Devices, String> {
    match read_json_file(file).await {
        Ok(devices) => Ok(devices),
        Err(DomainError::NotFound(_)) => Ok(Devices::new()),
        Err(e) => Err(format!("Cannot read paired browsers: {e}")),
    }
}
pub(super) async fn load(window: &WebviewWindow, host: &LanWeb) -> Result<(), String> {
    let _lock = host.1.lock().await;
    let devices = read(&path(window)?).await?;
    host.lock().devices = devices;
    Ok(())
}

#[tauri::command]
pub(crate) async fn lan_web_devices(
    window: WebviewWindow,
    host: Host<'_>,
) -> Result<Vec<DeviceView>, String> {
    load(&window, &host).await?;
    let s = host.lock();
    let connected = s
        .lease
        .as_ref()
        .filter(|l| l.releasing.is_none())
        .and_then(|l| s.browsers.get(&l.ip))
        .and_then(|b| b.device.as_ref());
    Ok(s.devices
        .iter()
        .map(|(id, device)| DeviceView {
            id: id.clone(),
            name: device.name.clone(),
            secure: device.secure,
            connected: connected == Some(id),
        })
        .collect())
}

#[tauri::command]
pub(crate) async fn lan_web_forget(
    window: WebviewWindow,
    host: Host<'_>,
    id: String,
) -> Result<(), String> {
    forget(&host, &path(&window)?, &id).await
}
pub(super) async fn forget(host: &LanWeb, file: &Path, id: &str) -> Result<(), String> {
    let _lock = host.1.lock().await;
    let mut devices = read(file).await?;
    devices.remove(id);
    persist_json_file(file, &devices)
        .await
        .map_err(|e| format!("Cannot forget browser: {e}"))?;
    let mut s = host.lock();
    s.devices = devices;
    if s.lease
        .as_ref()
        .and_then(|l| s.browsers.get(&l.ip))
        .is_some_and(|b| b.device.as_deref() == Some(id))
    {
        s.release(true);
    }
    s.browsers.retain(|_, b| b.device.as_deref() != Some(id));
    Ok(())
}

pub(super) async fn decide(
    host: &LanWeb,
    file: &Path,
    instance: Uuid,
    ip: Ipv4Addr,
    code: &str,
    gate: Option<OwnedSemaphorePermit>,
    auto: bool,
) -> Result<(), String> {
    let _lock = host.1.lock().await;
    let (writer, proof, device_id, devices) = {
        let mut s = host.lock();
        if s.instance != instance {
            return Err("Request expired".into());
        }
        let b = s.browsers.get(&ip).ok_or("Request expired")?;
        if auto && !b.remembered(&s.devices) {
            return Err("Browser authorization changed".into());
        }
        let enroll = gate.is_some() && b.full_frontend && !auto;
        let name = b.name.clone();
        s.decide(ip, code, gate)?;
        if !enroll {
            return Ok(());
        }
        let writer = s.lease.as_ref().ok_or("Request expired")?.writer;
        let proof = Uuid::new_v4();
        let device_id = id(proof);
        let mut devices = s.devices.clone();
        devices.insert(
            device_id.clone(),
            Device {
                name,
                secure: s.secure(),
            },
        );
        (writer, proof, device_id, devices)
    };
    // The browser cannot use the lease until the desktop finishes full_ready.
    let result = persist_json_file(file, &devices).await;
    let mut s = host.lock();
    if let Err(error) = result {
        if s.lease.as_ref().is_some_and(|l| l.writer == writer) {
            s.lease = None;
            s.browsers.remove(&ip);
        }
        return Err(format!("Cannot remember browser: {error}"));
    }
    s.devices = devices;
    if s.instance != instance
        || !s
            .lease
            .as_ref()
            .is_some_and(|l| l.writer == writer && l.releasing.is_none())
    {
        if s.lease.as_ref().is_some_and(|l| l.writer == writer) {
            s.lease = None;
        }
        return Err("Request expired".into());
    }
    let browser = s.browsers.get_mut(&ip).ok_or("Request expired")?;
    browser.device = Some(device_id);
    browser.issue = Some(proof);
    Ok(())
}
