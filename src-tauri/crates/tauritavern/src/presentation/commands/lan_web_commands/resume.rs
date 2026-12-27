//! Remember an approved local HTTPS listener, never its session, key or writer.
use super::{Config, Host, LanWeb, Status, certificate, devices, session::Session, start_server};
use serde::{Deserialize, Serialize};
use std::{
    net::Ipv4Addr,
    path::{Path, PathBuf},
};
use tauri::WebviewWindow;
use tt_adapter_http::lan_web::{PreparedCertificate, private_network};
use tt_adapter_storage_core::file_system::{persist_json_file_blocking, read_json_file};
use tt_domain::errors::DomainError;

#[derive(Debug, Serialize, Deserialize, PartialEq)]
pub(super) struct Access {
    address: Ipv4Addr,
    port: u16,
    network: (String, u8),
    fingerprint: String,
}

impl Access {
    pub(super) async fn new(config: &Config, cert: &PreparedCertificate) -> Result<Self, String> {
        Ok(Self {
            address: config.address,
            port: config.port,
            network: private_network(config.address).await?,
            fingerprint: cert.fingerprint.clone(),
        })
    }
}

pub(super) fn path(window: &WebviewWindow) -> Result<PathBuf, String> {
    Ok(devices::path(window)?.with_extension("access.json"))
}

async fn read(file: &Path) -> Result<Option<Access>, String> {
    match read_json_file(file).await {
        Ok(access) => Ok(Some(access)),
        Err(DomainError::NotFound(_)) => Ok(None),
        Err(e) => Err(format!("Cannot read saved web access: {e}")),
    }
}

impl Session {
    pub(super) fn remember_access(
        &mut self,
        file: PathBuf,
        access: Option<&Access>,
    ) -> Result<(), String> {
        if let Some(access) = access {
            persist_json_file_blocking(&file, access)
                .map_err(|e| format!("Cannot save web access: {e}"))?;
            self.resume_file = Some(file);
        } else {
            self.forget_access()?;
        }
        Ok(())
    }

    fn forget_access(&mut self) -> Result<(), String> {
        if let Some(file) = &self.resume_file {
            if let Err(e) = std::fs::remove_file(file)
                && e.kind() != std::io::ErrorKind::NotFound
            {
                return Err(format!("Cannot disable automatic web access: {e}"));
            }
            self.resume_file = None;
        }
        Ok(())
    }
}

impl LanWeb {
    // Only the two explicit stop buttons opt out. Exiting, reloading the
    // desktop, losing Wi-Fi and ending a phone session retain the preference.
    pub(crate) fn disable_access(&self) {
        let mut session = self.lock();
        let error = session.forget_access().err();
        session.stop(error);
    }
}

async fn restore(window: WebviewWindow, host: Host<'_>) -> Result<(), String> {
    let file = path(&window)?;
    let Some(saved) = read(&file).await? else {
        return Ok(());
    };
    host.lock().resume_file = Some(file);
    let cert = certificate::lan_web_lookup_certificate(window.clone(), host.clone(), saved.address)
        .await?
        .ok_or(
            "原 HTTPS 证书不可用。请检查电脑地址和证书。 / Saved HTTPS certificate unavailable.",
        )?;
    let config = Config {
        address: saved.address,
        port: saved.port,
        http: false,
        certificate: cert.certificate.to_string_lossy().into_owned(),
        private_key: cert.private_key.to_string_lossy().into_owned(),
        trusted_ca: cert.trusted_ca.to_string_lossy().into_owned(),
    };
    if Access::new(&config, &cert).await? != saved {
        return Err("网络或证书已变更，网页访问未开启。 / Network or certificate changed. Web access remains off.".into());
    }
    start_server(window, host, config, Some(saved)).await?;
    Ok(())
}

#[tauri::command]
pub(crate) async fn lan_web_resume(
    window: WebviewWindow,
    host: Host<'_>,
) -> Result<Status, String> {
    if host.lock().running.is_none()
        && let Err(error) = restore(window, host.clone()).await
    {
        host.lock().error = Some(error);
    }
    host.status()
}
