//! Desktop-only bridge. The browser never has a Tauri command channel.
//! All durable work remains in the single desktop chat engine.
pub(crate) mod certificate;
mod http;
mod session;

use crate::app::AppState;
use qrcode::{QrCode, render::svg};
use serde::Deserialize;
use serde_json::Value;
use session::Session;
pub(crate) use session::Status;
use std::{
    net::Ipv4Addr,
    sync::{Arc, Mutex, MutexGuard},
    time::Instant,
};
use tauri::{Manager, State, WebviewWindow};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
use tokio::sync::oneshot;
use tt_adapter_http::lan_web::{WebConfig, private_ipv4_addresses, start};
use tt_adapter_storage_core::commit_stage::PageGeneration;
use uuid::Uuid;

#[derive(Default)]
pub(crate) struct LanWeb(Mutex<Session>);
type Host<'a> = State<'a, Arc<LanWeb>>;

impl LanWeb {
    fn lock(&self) -> MutexGuard<'_, Session> {
        self.0.lock().expect("LAN web state unavailable")
    }

    pub(crate) fn shutdown(&self) {
        self.lock().stop(None);
    }

    pub(crate) fn reset_page(&self) {
        let mut s = self.lock();
        s.stop(None);
        s.choices.clear();
        s.prepared = None;
        s.lease = None;
    }

    fn status(&self) -> Result<Status, String> {
        match private_ipv4_addresses() {
            Ok(addresses) => Ok(self.lock().status(addresses)),
            Err(error) => {
                let mut info = self.lock().status(Vec::new());
                info.error.get_or_insert(error);
                Ok(info)
            }
        }
    }

    pub(crate) fn blocks(&self, command: &str) -> bool {
        matches!(
            command,
            "pick_data_root"
                | "import_data_archive_from_picker"
                | "install_extension"
                | "update_extension"
                | "delete_extension"
                | "switch_extension_branch"
                | "move_extension"
                | "start_agent_run"
                | "resume_agent_run"
                | "resolve_agent_chat_commit"
                | "create_chat"
                | "rename_chat"
                | "delete_chat"
                | "import_chat"
                | "import_character_chats"
                | "restore_character_chat_backup"
                | "delete_group_chat"
                | "rename_group_chat"
                | "restore_group_chat_backup"
                | "import_group_chat_payload"
                | "restore_settings_snapshot"
        ) && self.lock().lease.is_some()
    }

    pub(crate) fn begin_write(self: &Arc<Self>, token: Option<&str>) -> Result<WriteGuard, String> {
        let mut s = self.lock();
        s.expire(Instant::now());
        let valid = match s.lease.as_ref() {
            Some(l) => l.releasing != Some(true) && token == Some(l.writer.to_string().as_str()),
            None => token.is_none(),
        };
        if !valid {
            return Err("Chat control changed. Reload this chat.".into());
        }
        s.commits += 1;
        Ok(WriteGuard(self.clone()))
    }
}

// Never switch writers in the middle of a disk operation.
pub(crate) struct WriteGuard(Arc<LanWeb>);
impl Drop for WriteGuard {
    fn drop(&mut self) {
        self.0.lock().commits -= 1;
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Config {
    address: Ipv4Addr,
    port: u16,
    certificate: String,
    private_key: String,
    trusted_ca: String,
}

async fn confirm(window: &WebviewWindow, message: String) -> Result<(), String> {
    let (tx, rx) = oneshot::channel();
    window
        .dialog()
        .message(message)
        .parent(window)
        .title("VeridisTavern · 局域网网页访问 / LAN web")
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom(
            "允许 / Allow".into(),
            "取消 / Cancel".into(),
        ))
        .show(move |yes| {
            let _ = tx.send(yes);
        });
    if rx.await.unwrap_or(false) {
        Ok(())
    } else {
        Err("Cancelled".into())
    }
}

#[tauri::command]
pub(crate) async fn lan_web_pick_file(
    window: WebviewWindow,
    host: Host<'_>,
    kind: String,
) -> Result<Option<String>, String> {
    if !matches!(kind.as_str(), "certificate" | "privateKey" | "trustedCa") {
        return Err("Unknown file type".into());
    }
    let (tx, rx) = oneshot::channel();
    window
        .dialog()
        .file()
        .set_parent(&window)
        .add_filter("PEM", &["pem", "crt", "cer", "key"])
        .pick_file(move |p| {
            let _ = tx.send(p);
        });
    let Some(file) = rx.await.map_err(|_| "Picker closed")? else {
        return Ok(None);
    };
    let path = file.into_path().map_err(|_| "Select a local file")?;
    let value = path.to_str().ok_or("Invalid file path")?.to_owned();
    if !path.is_absolute() || value.starts_with("\\\\") || !path.is_file() {
        return Err("Select a local file".into());
    }
    let mut session = host.lock();
    if session.prepared.take().is_some() {
        session.choices.clear();
    }
    session.choices.insert(kind, value.clone());
    Ok(Some(value))
}

#[tauri::command]
pub(crate) async fn lan_web_start(
    window: WebviewWindow,
    host: Host<'_>,
    config: Config,
) -> Result<Status, String> {
    if !config.address.is_private() || config.port < 1024 {
        return Err("Use a private IPv4 address and a port from 1024 to 65535".into());
    }
    let origin = format!("https://{}:{}", config.address, config.port);
    let qr = QrCode::new(format!("{origin}/"))
        .map_err(|_| "Invalid address")?
        .render::<svg::Color>()
        .build();
    confirm(&window,format!("开启 {origin}/ ？每台手机仍须本机确认。请仅在可信的私人网络上使用。\nStart on this private network? Each phone still needs approval.")).await?;
    let instance = Uuid::new_v4();
    let prepared = {
        let mut s = host.lock();
        if s.running.is_some() || s.starting || s.lease.is_some() {
            return Err("Already running or busy".into());
        }
        for (kind, path) in [
            ("certificate", &config.certificate),
            ("privateKey", &config.private_key),
            ("trustedCa", &config.trusted_ca),
        ] {
            if s.choices.get(kind) != Some(path) {
                return Err("Choose the certificate files on this computer".into());
            }
        }
        s.instance = instance;
        s.starting = true;
        s.prepared.clone()
    };
    let weak = Arc::downgrade(host.inner());
    let errors = weak.clone();
    #[cfg(windows)]
    let app = window.app_handle().clone();
    let bound = start(
        WebConfig {
            address: config.address,
            port: config.port,
            certificate: config.certificate.into(),
            private_key: config.private_key.into(),
            trusted_ca: config.trusted_ca.into(),
            prepared,
        },
        move |r| http::handle(weak.clone(), instance, r),
        move |error| {
            if let Some(h) = errors.upgrade() {
                let mut s = h.lock();
                if s.instance == instance {
                    s.stop(Some(error));
                    drop(s);
                    #[cfg(windows)]
                    crate::presentation::windows_tray::show_web_status(&app, false);
                }
            }
        },
    )
    .await;
    {
        let mut s = host.lock();
        if s.instance != instance {
            return Err("Start cancelled".into());
        }
        s.starting = false;
        s.running = Some(bound?);
        s.origin = Some(origin);
        s.qr = Some(qr);
        s.error = None;
    }
    #[cfg(windows)]
    crate::presentation::windows_tray::show_web_status(window.app_handle(), true);
    host.status()
}

#[tauri::command]
pub(crate) async fn lan_web_status(host: Host<'_>) -> Result<Status, String> {
    host.status()
}

#[tauri::command]
pub(crate) async fn lan_web_decide(
    window: WebviewWindow,
    host: Host<'_>,
    app_state: State<'_, Arc<AppState>>,
    ip: Ipv4Addr,
    code: String,
    approve: bool,
) -> Result<Status, String> {
    if code.len() != 6 || !code.bytes().all(|c| c.is_ascii_digit()) {
        return Err("Invalid code".into());
    }
    let instance = host.lock().instance;
    let gate = if approve {
        confirm(&window,format!("{ip}  ·  {code}\n请核对手机上的数字。允许此手机查看、编辑聊天并使用电脑上的模型发送消息？可能产生模型费用。\nMatch the code on the phone. Allow reading, editing and sending via this computer? Model charges may apply.")).await?;
        Some(
            app_state
                .services
                .local_mutation_gate
                .clone()
                .try_acquire_owned()
                .map_err(|_| "Sync or restore in progress")?,
        )
    } else {
        None
    };
    let addresses = private_ipv4_addresses()?;
    let mut s = host.lock();
    if instance != s.instance {
        return Err("Request expired".into());
    }
    s.decide(ip, &code, gate)?;
    if approve {
        window.state::<Arc<PageGeneration>>().advance();
    }
    Ok(s.status(addresses))
}

#[tauri::command]
pub(crate) async fn lan_web_next(host: Host<'_>, writer: Uuid) -> Result<Value, String> {
    Ok(host.lock().next(writer))
}

#[tauri::command]
pub(crate) async fn lan_web_complete(
    host: Host<'_>,
    ticket: Uuid,
    result: Value,
    error: bool,
) -> Result<(), String> {
    let job = {
        let mut s = host.lock();
        s.expire(Instant::now());
        let l = s.lease.as_mut().ok_or("Session ended")?;
        if !l
            .pending
            .as_ref()
            .is_some_and(|j| j.ticket == ticket && j.action.is_none())
        {
            return Err("Request expired".into());
        }
        l.pending.take().ok_or("Request expired")?
    };
    let reply = http::complete(result, error, job.range.as_deref(), job.media);
    let _ = job.return_to.send(reply);
    Ok(())
}

#[tauri::command]
pub(crate) async fn lan_web_revoke(host: Host<'_>) -> Result<Status, String> {
    host.lock().release(true);
    host.status()
}

#[tauri::command]
pub(crate) async fn lan_web_stop(window: WebviewWindow, host: Host<'_>) -> Result<Status, String> {
    host.shutdown();
    #[cfg(windows)]
    crate::presentation::windows_tray::show_web_status(window.app_handle(), false);
    let _ = window;
    host.status()
}

#[tauri::command]
pub(crate) async fn lan_web_released(
    window: WebviewWindow,
    host: Host<'_>,
    writer: Uuid,
) -> Result<(), String> {
    let mut s = host.lock();
    if !s
        .lease
        .as_ref()
        .is_some_and(|l| l.writer == writer && l.releasing.is_some())
    {
        return Err("Session changed".into());
    }
    if s.commits != 0 {
        return Err("Wait for disk operation".into());
    }
    window.state::<Arc<PageGeneration>>().advance();
    s.lease = None;
    Ok(())
}
