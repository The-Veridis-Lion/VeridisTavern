use std::net::Ipv4Addr;

use tauri::{Manager, WebviewWindow};
use tauri_plugin_dialog::DialogExt;
use tokio::sync::oneshot;
use tt_adapter_http::lan_web::{PreparedCertificate, lookup_certificate, prepare_certificate};

use super::Host;
use crate::infrastructure::paths::RuntimePaths;

#[tauri::command]
pub(crate) async fn lan_web_prepare_certificate(
    window: WebviewWindow,
    host: Host<'_>,
    address: Ipv4Addr,
) -> Result<PreparedCertificate, String> {
    resolve_certificate(window, host, address, true)
        .await?
        .ok_or("Certificate preparation did not create an identity".into())
}

#[tauri::command]
pub(crate) async fn lan_web_lookup_certificate(
    window: WebviewWindow,
    host: Host<'_>,
    address: Ipv4Addr,
) -> Result<Option<PreparedCertificate>, String> {
    resolve_certificate(window, host, address, false).await
}

async fn resolve_certificate(
    window: WebviewWindow,
    host: Host<'_>,
    address: Ipv4Addr,
    create: bool,
) -> Result<Option<PreparedCertificate>, String> {
    let instance = {
        let s = host.lock();
        if s.running.is_some() || s.starting || s.lease.is_some() {
            return Err("Stop web access before preparing a new identity".into());
        }
        s.instance
    };
    // Even a portable install keeps its server key in this user's local OS
    // profile, outside the relocatable data tree used by archives and sync.
    let local = window
        .path()
        .app_local_data_dir()
        .map_err(|e| e.to_string())?;
    let data_root = window.state::<RuntimePaths>().data_root.clone();
    let files = if create {
        Some(prepare_certificate(local, data_root, address).await?)
    } else {
        lookup_certificate(local, data_root, address).await?
    };
    let mut s = host.lock();
    if s.instance != instance || s.starting || s.running.is_some() {
        return Err("Web access changed while preparing the certificate".into());
    }
    let Some(files) = files else {
        s.choices.clear();
        s.prepared = None;
        return Ok(None);
    };
    if !create
        && s.prepared.as_ref().is_some_and(|previous| {
            previous.address == address && previous.fingerprint != files.fingerprint
        })
    {
        return Err("The prepared root certificate changed. Check its fingerprint again.".into());
    }
    let mut choices = std::collections::BTreeMap::new();
    for (kind, path) in [
        ("certificate", &files.certificate),
        ("privateKey", &files.private_key),
        ("trustedCa", &files.trusted_ca),
    ] {
        choices.insert(
            kind.to_string(),
            path.to_str()
                .ok_or("Invalid local certificate path")?
                .to_owned(),
        );
    }
    s.choices = choices;
    s.prepared = Some(files.clone());
    Ok(Some(files))
}

#[tauri::command]
pub(crate) async fn lan_web_export_certificate(
    window: WebviewWindow,
    host: Host<'_>,
    address: Ipv4Addr,
) -> Result<bool, String> {
    let files = host
        .lock()
        .prepared
        .as_ref()
        .filter(|files| files.address == address)
        .cloned()
        .ok_or("Prepare the certificate for this address first")?;
    let (tx, rx) = oneshot::channel();
    window
        .dialog()
        .file()
        .set_parent(&window)
        .set_file_name(format!("VeridisTavern-{address}-root.cer"))
        .add_filter("Public CA certificate", &["cer"])
        .save_file(move |file| {
            let _ = tx.send(file);
        });
    let Some(file) = rx.await.map_err(|_| "Certificate save dialog closed")? else {
        return Ok(false);
    };
    files
        .export_root(file.into_path().map_err(|_| "Select a local file")?)
        .await?;
    Ok(true)
}
