//! Desktop-only bridge. The browser never has a Tauri command channel.
//! All durable work remains in the single desktop chat engine.
mod browser_files;
pub(crate) mod certificate;
pub(crate) mod devices;
mod full_frontend;
mod http;
mod key_manager;
pub(crate) mod resume;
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
pub(crate) struct LanWeb(Mutex<Session>, tokio::sync::Mutex<()>);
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
    #[serde(default)]
    http: bool,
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
    let scheme = if config.http { "http" } else { "https" };
    let origin = format!("{scheme}://{}:{}", config.address, config.port);
    let warning = if config.http {
        "HTTP 不加密。网络中的其他人可能读取或篡改聊天和设备凭据。仅限可信家庭网络。\nHTTP is unencrypted. Others on the network could read or change chats and device credentials. Use only on a trusted home network."
    } else if host.lock().prepared.is_some() {
        "重启后将复用这个网络地址和证书。关闭网页访问即可取消。\nHTTPS will restart with this address and certificate. Stop web access to disable it."
    } else {
        "请仅在可信的私人网络上使用。\nUse only on a trusted private network."
    };
    confirm(&window,format!("开启 / Start {origin}/ ?\n{warning}\n已配对浏览器可自动连接。Paired browsers may reconnect automatically.")).await?;
    let access = if config.http {
        None
    } else {
        let cert = host.lock().prepared.clone();
        match cert {
            Some(cert) => Some(resume::Access::new(&config, &cert).await?),
            None => None,
        }
    };
    start_server(window, host, config, access).await
}

async fn start_server(
    window: WebviewWindow,
    host: Host<'_>,
    config: Config,
    access: Option<resume::Access>,
) -> Result<Status, String> {
    let scheme = if config.http { "http" } else { "https" };
    let origin = format!("{scheme}://{}:{}", config.address, config.port);
    let qr = QrCode::new(format!("{origin}/"))
        .map_err(|_| "Invalid address")?
        .render::<svg::Color>()
        .build();
    let file = resume::path(&window)?;
    devices::load(&window, &host).await?;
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
            if !config.http && s.choices.get(kind) != Some(path) {
                return Err("Choose the certificate files on this computer".into());
            }
        }
        s.instance = instance;
        s.starting = true;
        s.prepared.clone()
    };
    let weak = Arc::downgrade(host.inner());
    let errors = weak.clone();
    let frontend_app = window.app_handle().clone();
    #[cfg(windows)]
    let app = window.app_handle().clone();
    let handler = move |r: tt_adapter_http::lan_web::WebRequest| {
        let weak = weak.clone();
        let app = frontend_app.clone();
        async move {
            if r.path == "/capability" {
                return full_frontend::capability(&app, &weak, instance, r).await;
            }
            if matches!(r.path.as_str(), "/key-manager" | "/key-manager/api") {
                let Some(state) = app.try_state::<Arc<AppState>>() else {
                    return http::failure(503);
                };
                return key_manager::handle(&state.services.secret_service, &weak, instance, r)
                    .await;
            }
            if let Some(response) = full_frontend::asset(&app, &weak, instance, &r) {
                return response;
            }
            http::handle(weak, instance, r).await
        }
    };
    let on_failure = move |error| {
        if let Some(h) = errors.upgrade() {
            let mut s = h.lock();
            if s.instance == instance {
                s.stop(Some(error));
                drop(s);
                #[cfg(windows)]
                crate::presentation::windows_tray::show_web_status(&app, false);
            }
        }
    };
    let bound = if config.http {
        tt_adapter_http::lan_web::start_http(config.address, config.port, handler, on_failure).await
    } else {
        start(
            WebConfig {
                address: config.address,
                port: config.port,
                certificate: config.certificate.into(),
                private_key: config.private_key.into(),
                trusted_ca: config.trusted_ca.into(),
                prepared,
            },
            handler,
            on_failure,
        )
        .await
    };
    {
        let mut s = host.lock();
        if s.instance != instance {
            return Err("Start cancelled".into());
        }
        s.starting = false;
        let server = bound?;
        s.remember_access(file, access.as_ref())?;
        s.running = Some(server);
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
    let (instance, full_frontend, remembered) = {
        let s = host.lock();
        let b = s.browsers.get(&ip).ok_or("Request expired")?;
        (s.instance, b.full_frontend, b.remembered(&s.devices))
    };
    let gate = if approve {
        if !remembered {
            let message = if full_frontend {
                format!(
                    "{ip} · {code}\n请核对验证码。允许这个浏览器使用角色、聊天、世界书、已安装扩展和电脑模型，并记住此设备？可能产生模型费用。可在跨设备接续中撤销。\nMatch the code. Remember this browser and allow access to chats, cards, lorebooks, extensions and the desktop model? Model charges may apply. Revoke under Continuity."
                )
            } else {
                format!(
                    "{ip} · {code}\n请核对验证码。允许查看、编辑和发送消息？可能产生模型费用。\nMatch the code. Allow reading, editing and sending? Model charges may apply."
                )
            };
            confirm(&window, message).await?;
        }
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
    let path = devices::path(&window)?;
    devices::decide(&host, &path, instance, ip, &code, gate, remembered).await?;
    if approve {
        window.state::<Arc<PageGeneration>>().advance();
    }
    Ok(host.lock().status(addresses))
}

#[tauri::command]
pub(crate) async fn lan_web_full_ready(
    host: Host<'_>,
    writer: Uuid,
    plan: Option<Value>,
    theme_css: Option<String>,
    app_state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    use tt_application::dto::chat_completion_dto::ChatCompletionGenerateRequestDto;
    use tt_application::services::user_grants::UserGrants;
    use tt_domain::models::endpoint_url::http_origin;
    // The desktop's active provider may reuse only its previously approved endpoint.
    let profile = if let Some(plan) = plan {
        let Some(payload) = plan.as_object().cloned() else {
            return Err("Invalid provider plan".into());
        };
        if payload.contains_key("messages")
            || payload.contains_key("tools")
            || payload.contains_key("tool_choice")
        {
            return Err("Invalid provider plan".into());
        }
        let dto = ChatCompletionGenerateRequestDto { payload };
        let endpoint = app_state
            .services
            .chat_completion_service
            .resolve_generate_user_endpoint(&dto)
            .map_err(|_| "Invalid desktop provider")?;
        if let Some(endpoint) = endpoint {
            let origin = http_origin(&endpoint).map_err(|_| "Invalid desktop provider")?;
            if !app_state
                .services
                .user_endpoint_access_service
                .is_allowed(&origin)
                .await
            {
                return Err("Connect and approve the provider on the computer first".into());
            }
        }
        Some((Uuid::new_v4(), plan))
    } else {
        None
    };
    let extensions = app_state
        .services
        .extension_service
        .get_extensions()
        .await
        .map_err(|_| "Cannot enumerate installed extensions")?
        .into_iter()
        .filter_map(|e| e.name.strip_prefix("third-party/").map(str::to_owned))
        .collect();
    let mut session = host.lock();
    let lease = session
        .lease
        .as_mut()
        .filter(|l| l.writer == writer && l.full_frontend && l.releasing.is_none() && !l.full_ready)
        .ok_or("Session ended")?;
    lease.provider_profile = profile;
    lease.browser_theme_policy =
        full_frontend::theme_policy(theme_css.as_deref().unwrap_or_default());
    lease.browser_extensions = extensions;
    lease.full_ready = true;
    Ok(())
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
    {
        let mut s = host.lock();
        s.paused = s
            .lease
            .as_ref()
            .and_then(|l| s.browsers.get(&l.ip))
            .and_then(|b| b.device.clone());
        s.release(true);
    }
    host.status()
}

#[tauri::command]
pub(crate) async fn lan_web_stop(window: WebviewWindow, host: Host<'_>) -> Result<Status, String> {
    host.disable_access();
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
    app_state: State<'_, Arc<AppState>>,
) -> Result<bool, String> {
    let generation = window.state::<Arc<PageGeneration>>();
    release_browser_state(host.inner(), writer, app_state.inner(), generation.inner()).await
}

async fn release_browser_state(
    host: &LanWeb,
    writer: Uuid,
    app_state: &AppState,
    generation: &PageGeneration,
) -> Result<bool, String> {
    let (stream, commit) = {
        let mut s = host.lock();
        if !s
            .lease
            .as_ref()
            .is_some_and(|l| l.writer == writer && l.releasing.is_some())
        {
            return Err("Session changed".into());
        }
        if s.commits != 0 || s.lease.as_ref().is_some_and(|l| l.full_mutating) {
            return Err("Wait for disk operation".into());
        }
        let l = s.lease.as_mut().expect("validated lease");
        (l.browser_stream.take(), l.browser_commit.take())
    };
    if let Some(id) = stream {
        let id = id.to_string();
        app_state.services.generation_runtime.cancel_request(&id);
        app_state
            .services
            .generation_runtime
            .close_stream(&id)
            .await;
    }
    if let Some(commit) = commit {
        commit.abort(app_state).await;
    }
    let mut s = host.lock();
    if !s
        .lease
        .as_ref()
        .is_some_and(|l| l.writer == writer && l.releasing.is_some())
    {
        return Err("Session changed".into());
    }
    generation.advance();
    Ok(s.lease.take().is_some_and(|l| l.library_changed))
}
