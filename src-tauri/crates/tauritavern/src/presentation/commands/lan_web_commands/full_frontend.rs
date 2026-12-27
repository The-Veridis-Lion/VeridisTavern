//! Authenticated embedded assets for the experimental full browser host.
//! Only immutable app assets, never raw user files or arbitrary filesystem paths.
use super::{LanWeb, http::failure};
use std::{sync::Weak, time::Instant};
use tauri::{AppHandle, Manager};
use tt_adapter_http::lan_web::{WebRequest, WebResponse, frontend_assets::frontend_asset_path};
use uuid::Uuid;

pub(super) const FULL_CSP: &str = "default-src 'none'; script-src 'self' 'unsafe-eval'; style-src 'self' 'unsafe-inline'; connect-src 'self'; img-src 'self' blob: data:; font-src 'self'; manifest-src 'self'; worker-src 'self' blob:; media-src 'self' blob:; object-src 'none'; base-uri 'self'; form-action 'none'; frame-src 'self' blob:; frame-ancestors 'none'";

pub(super) fn entry_redirect() -> WebResponse {
    WebResponse {
        status: 303,
        content_type: "text/plain".into(),
        headers: vec![("Location".into(), "/".into())],
        body: vec![],
    }
}
pub(super) fn asset(
    app: &AppHandle,
    weak: &Weak<LanWeb>,
    instance: Uuid,
    request: &WebRequest,
) -> Option<WebResponse> {
    if request.method != "GET" {
        return None;
    }
    if request.path.starts_with("/vt-preview/") {
        return Some(preview_asset(weak, instance, request));
    }
    let path = frontend_asset_path(&request.path);
    let raw_path = request.path.split('?').next()?;
    let dynamic = tt_application::services::host_resource_service::is_host_resource_path(raw_path);
    if path.is_none() && !dynamic {
        return None;
    }
    if let Err(response) = authorize_asset(weak, instance, request, dynamic) {
        return Some(if path.as_deref() == Some("index.html") {
            entry_redirect()
        } else {
            response
        });
    }
    if dynamic {
        use tt_application::services::host_resource_service::HostResourceService;
        let Some(resources) = app.try_state::<std::sync::Arc<HostResourceService>>() else {
            return Some(failure(503));
        };
        return serve_dynamic(resources.inner(), request);
    }
    let path = path?;
    // Tauri asset resolver uses embedded immutable assets in release. Dev fallback
    // is explicitly limited by frontend_asset_path's canonical allowlist.
    let Some(asset) = app.asset_resolver().get(path.clone()) else {
        return Some(failure(404));
    };
    let nonce = Uuid::new_v4().simple().to_string();
    let body = if path == "index.html" {
        match render_full_html(asset.bytes, &nonce) {
            Some(v) => v,
            None => return Some(failure(500)),
        }
    } else {
        asset.bytes
    };
    Some(WebResponse {
        status: 200,
        content_type: if path.ends_with(".mjs") {
            "text/javascript; charset=utf-8".into()
        } else {
            asset.mime_type
        },
        headers: asset_headers(&path, &nonce),
        body,
    })
}

// Only the helper's scriptable frames use this response. The parent, raw
// previews, application API and other plug-ins retain their separate policies.
const HELPER_FRAME: &str = "tauri/web-host/extension-frame.html";
const HELPER_FRAME_CSP: &str = concat!(
    "default-src 'none'; base-uri 'self'; object-src 'none'; frame-ancestors 'self'; form-action 'none'; ",
    "script-src 'self' blob: 'unsafe-inline' 'unsafe-eval' https://testingcf.jsdelivr.net/npm/ https://testingcf.jsdelivr.net/gh/ https://cdn.jsdelivr.net/npm/ https://cdn.jsdelivr.net/gh/; ",
    "connect-src 'self' https://testingcf.jsdelivr.net/gh/ https://testingcf.jsdelivr.net/npm/ https://cdn.jsdelivr.net/gh/ https://cdn.jsdelivr.net/npm/; ",
    "style-src 'self' 'unsafe-inline' https://fonts.googleapis.com https://fastly.jsdelivr.net/npm/ https://testingcf.jsdelivr.net https://cdn.jsdelivr.net; ",
    "img-src 'self' blob: data: https://files.catbox.moe https://i.postimg.cc https://testingcf.jsdelivr.net https://cdn.jsdelivr.net; ",
    "font-src 'self' data: https://fonts.gstatic.com https://fastly.jsdelivr.net/npm/ https://testingcf.jsdelivr.net https://cdn.jsdelivr.net; ",
    "worker-src 'self' blob:; media-src 'self' blob:; frame-src 'self' blob:"
);

pub(super) fn asset_headers(path: &str, nonce: &str) -> Vec<(String, String)> {
    let mut headers: Vec<(String, String)> =
        vec![("Content-Security-Policy".into(), FULL_CSP.into())];
    if path == "index.html" {
        headers[0].1 = FULL_CSP.replace(
            "script-src 'self'",
            &format!("script-src 'self' blob: 'nonce-{nonce}'"),
        );
    } else if path == HELPER_FRAME {
        headers[0].1 = HELPER_FRAME_CSP.into();
    } else {
        headers.push(("X-VT-Static".into(), "1".into()));
    }
    headers
}

// Only one-time unguessable documents created by an approved browser. These
// pages have an opaque sandbox origin and no network or privileged native APIs.
const PREVIEW_CSP: &str = "sandbox allow-scripts; default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:; media-src data: blob:; connect-src 'none'; object-src 'none'; base-uri 'none'; form-action 'none'; frame-src 'none'; frame-ancestors 'self'";
pub(super) fn preview_asset(
    weak: &Weak<LanWeb>,
    instance: Uuid,
    request: &WebRequest,
) -> WebResponse {
    let Ok(id) = Uuid::parse_str(request.path.strip_prefix("/vt-preview/").unwrap_or("")) else {
        return failure(404);
    };
    if request.method != "GET" {
        return failure(403);
    }
    let Some(host) = weak.upgrade() else {
        return failure(503);
    };
    let mut s = host.lock();
    let now = Instant::now();
    s.expire(now);
    let std::net::IpAddr::V4(ip) = request.peer else {
        return failure(403);
    };
    if s.instance != instance
        || s.origin.is_none()
        || request
            .origin
            .as_ref()
            .is_some_and(|o| o != "null" && Some(o) != s.origin.as_ref())
    {
        return failure(403);
    }
    let Some(browser) = s.browsers.get(&ip) else {
        return failure(403);
    };
    let matched = super::http::matches_cookie(request, browser, s.secure());
    if !matched {
        return failure(403);
    }
    let Some(lease) = s
        .lease
        .as_mut()
        .filter(|l| l.ip == ip && l.full_ready && l.full_frontend && l.releasing.is_none())
    else {
        return failure(403);
    };
    let Some((expires, html)) = lease.browser_previews.remove(&id) else {
        return failure(404);
    };
    if now > expires {
        return failure(404);
    }
    WebResponse {
        status: 200,
        content_type: "text/html;charset=utf-8".into(),
        headers: vec![
            ("Content-Security-Policy".into(), PREVIEW_CSP.into()),
            ("Cache-Control".into(), "no-store".into()),
            ("Referrer-Policy".into(), "no-referrer".into()),
            ("X-Content-Type-Options".into(), "nosniff".into()),
        ],
        body: html.into_bytes(),
    }
}
pub(super) fn authorize_asset(
    weak: &Weak<LanWeb>,
    instance: Uuid,
    request: &WebRequest,
    dynamic: bool,
) -> Result<(), WebResponse> {
    let raw_path = request.path.split('?').next().ok_or_else(|| failure(400))?;
    let Some(host) = weak.upgrade() else {
        return Err(failure(503));
    };
    {
        let mut session = host.lock();
        let now = Instant::now();
        session.expire(now);
        let std::net::IpAddr::V4(ip) = request.peer else {
            return Err(failure(403));
        };
        if session.instance != instance
            || session.origin.is_none()
            || request
                .origin
                .as_ref()
                .is_some_and(|o| Some(o) != session.origin.as_ref())
        {
            return Err(failure(403));
        }
        let Some(lease) = session
            .lease
            .as_ref()
            .filter(|l| l.ip == ip && l.releasing.is_none() && l.full_frontend && l.full_ready)
        else {
            return Err(failure(403));
        };
        if raw_path.starts_with("/scripts/extensions/third-party/") {
            let Ok(Some(parsed)) =
                tt_contracts::client_asset_paths::parse_third_party_asset_request_path(raw_path)
            else {
                return Err(failure(403));
            };
            if !lease.browser_extensions.contains(&parsed.extension_folder) {
                return Err(failure(403));
            }
        }
        let Some(browser) = session.browsers.get(&ip) else {
            return Err(failure(403));
        };
        let matched = super::http::matches_cookie(request, browser, session.secure());
        if !matched
            || (!request.from_frontend
                && frontend_asset_path(raw_path).as_deref() == Some(HELPER_FRAME))
            || (dynamic
                && !request.from_frontend
                && request.tab.as_deref() != Some(browser.tab.to_string().as_str()))
        {
            return Err(failure(403));
        }
    }
    Ok(())
}
pub(super) fn serve_dynamic(
    resources: &tt_application::services::host_resource_service::HostResourceService,
    request: &WebRequest,
) -> Option<WebResponse> {
    let raw_path = request.path.split('?').next()?;
    use tt_application::services::host_resource_service::HostResourceDeliveryCapabilities;
    use tt_contracts::client_asset_paths::{
        UserDataAssetKind, parse_third_party_asset_request_path, parse_user_data_asset_request_path,
    };
    // Reuse the app's existing canonical resource service, but deliberately
    // narrow browser-readable resources to installed extension code and media.
    let extension = raw_path.starts_with("/scripts/extensions/third-party/");
    if extension {
        let Ok(Some(p)) = parse_third_party_asset_request_path(raw_path) else {
            return Some(failure(403));
        };
        if !p
            .relative_path
            .extension()
            .and_then(|x| x.to_str())
            .is_some_and(|e| {
                matches!(
                    e,
                    "js" | "mjs"
                        | "css"
                        | "html"
                        | "json"
                        | "png"
                        | "jpg"
                        | "jpeg"
                        | "webp"
                        | "gif"
                        | "svg"
                        | "woff"
                        | "woff2"
                        | "ttf"
                        | "wasm"
                )
            })
        {
            return Some(failure(403));
        }
        // Never expose arbitrary extension configuration JSON or dotfiles.
        if p.relative_path
            .components()
            .any(|c| c.as_os_str().to_string_lossy().starts_with('.'))
        {
            return Some(failure(403));
        }
        if p.relative_path.extension().and_then(|x| x.to_str()) == Some("json")
            && p.relative_path != std::path::Path::new("manifest.json")
            && !matches!(
                p.relative_path.parent().and_then(|p| p.to_str()),
                Some("i18n" | "locales")
            )
        {
            return Some(failure(403));
        }
    } else if raw_path != "/thumbnail" && raw_path != "/css/user.css" {
        let Ok(Some(p)) = parse_user_data_asset_request_path(raw_path) else {
            return Some(failure(403));
        };
        if matches!(p.kind, UserDataAssetKind::UserFile) {
            return Some(failure(403));
        }
    }
    let mut req = tauri::http::Request::builder()
        .method("GET")
        .uri(&request.path);
    if let Some(range) = &request.range {
        req = req.header("range", range);
    }
    let Ok(req) = req.body(Vec::new()) else {
        return Some(failure(400));
    };
    let Some(response) = resources.try_serve(
        &req,
        HostResourceDeliveryCapabilities::new(false)
            .with_max_third_party_asset_bytes(16 * 1024 * 1024),
    ) else {
        return Some(failure(404));
    };
    let (parts, body) = response.into_parts();
    let mime = parts
        .headers
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("application/octet-stream")
        .to_owned();
    if !extension
        && raw_path != "/css/user.css"
        && !["image/", "audio/", "video/"]
            .iter()
            .any(|p| mime.starts_with(p))
    {
        return Some(failure(403));
    }
    let Some(body) = body.into_bytes() else {
        return Some(failure(413));
    };
    if body.len() > 16 * 1024 * 1024 {
        return Some(failure(413));
    }
    let mut headers: Vec<(String, String)> =
        vec![("Content-Security-Policy".into(), FULL_CSP.into())];
    if extension && request.range.is_none() {
        headers.push(("X-VT-Compress".into(), "1".into()));
    }
    for key in ["content-range", "accept-ranges"] {
        if let Some(v) = parts.headers.get(key).and_then(|v| v.to_str().ok()) {
            headers.push((key.into(), v.into()));
        }
    }
    Some(WebResponse {
        status: parts.status.as_u16(),
        content_type: mime,
        headers,
        body,
    })
}

pub(super) fn render_full_html(bytes: Vec<u8>, nonce: &str) -> Option<Vec<u8>> {
    let mut html = String::from_utf8(bytes).ok()?;
    // Relative resources already resolve from the root at /full. A base
    // pointing to / makes jQuery UI treat local #tabs as remote documents,
    // injecting another copy of the app into the background settings panel.
    html = html.replace(
        r#"<base href="/">"#,
        r#"<link rel="preload" as="script" href="/dist/lan-modules.js">
    <link rel="preload" as="script" href="/dist/lib.core.bundle.js" crossorigin>"#,
    );
    // Import maps must precede every module, including the bundled polyfills.
    let first_module = html.find(r#"<script type="module""#)?;
    html.insert_str(
        first_module,
        &format!(r#"<script nonce="{nonce}" src="/dist/lan-modules.js"></script>"#),
    );
    let start = html.find("<script>")?;
    let end = html[start..].find("</script>")?;
    html.replace_range(
        start..start + end + 9,
        &format!(r#"<meta name="vt-frame-nonce" content="{nonce}">"#),
    );
    let old = "<script type=\"module\" src=\"init.js\"></script>";
    if !html.contains(old) {
        return None;
    }
    Some(
        html.replace(
            old,
            "<script type=\"module\" src=\"/tauri/web-host/remote-bootstrap.mjs\"></script>",
        )
        .into_bytes(),
    )
}

// The same writer lease gates reads, streamed generation and chat commits.
pub(super) async fn capability(
    app: &AppHandle,
    weak: &Weak<LanWeb>,
    instance: Uuid,
    request: WebRequest,
) -> WebResponse {
    let Some(app_state) = app.try_state::<std::sync::Arc<crate::app::AppState>>() else {
        return failure(503);
    };
    capability_with_state(app_state.inner(), weak, instance, request).await
}
pub(crate) async fn capability_with_state(
    app_state: &crate::app::AppState,
    weak: &Weak<LanWeb>,
    instance: Uuid,
    request: WebRequest,
) -> WebResponse {
    use serde_json::{Value, json};
    use tt_adapter_http::lan_web::capability::{Capability, CapabilityRequest};
    let Some(host) = weak.upgrade() else {
        return failure(503);
    };
    let Some(parsed) = CapabilityRequest::parse(&request.body) else {
        return failure(400);
    };
    let (writer, provider_profile, stream, browser_extensions, browser_commit) = {
        let mut session = host.lock();
        let now = Instant::now();
        session.expire(now);
        let std::net::IpAddr::V4(ip) = request.peer else {
            return failure(403);
        };
        let Some(browser) = session.browsers.get(&ip) else {
            return failure(403);
        };
        let cookie = super::http::matches_cookie(&request, browser, session.secure());
        if session.instance != instance
            || request.method != "POST"
            || request.origin != session.origin
            || !cookie
            || request.tab.as_deref() != Some(browser.tab.to_string().as_str())
            || request.csrf.as_deref() != Some(browser.csrf.to_string().as_str())
        {
            return failure(403);
        }
        let Some(lease) = session
            .lease
            .as_mut()
            .filter(|l| l.ip == ip && l.releasing.is_none() && l.full_frontend && l.full_ready)
        else {
            return failure(403);
        };
        lease.seen = now;
        if parsed.capability.mutates() {
            if lease.full_mutating
                || lease.used.len() >= 4096
                || !lease
                    .used
                    .insert(Uuid::parse_str(&parsed.id).expect("validated UUID"))
            {
                return failure(409);
            }
            lease.full_mutating = true;
        }
        (
            lease.writer,
            lease.provider_profile.clone(),
            lease.browser_stream,
            lease.browser_extensions.clone(),
            lease.browser_commit.clone(),
        )
    };
    let mutation = parsed.capability.mutates();
    let _mutation_guard = mutation.then(|| FullMutationGuard {
        host: host.clone(),
        writer,
    });
    let _write_guard = if matches!(
        &parsed.capability,
        Capability::ChatSelect(_)
            | Capability::ChatWriteBegin(_)
            | Capability::WorldWriteBegin(_)
            | Capability::WriteChunk(_)
            | Capability::WriteFinish(_)
            | Capability::WriteAbort(_)
    ) {
        match host.begin_write(Some(writer.to_string().as_str())) {
            Ok(g) => Some(g),
            Err(_) => return failure(403),
        }
    } else {
        None
    };
    let services = &app_state.services;
    // Each ID is resolved against the repository's listed cards instead of being a path.
    let resolve_character = |avatar: String| async move {
        let list = services
            .character_service
            .get_all_characters(true)
            .await
            .ok()?;
        let character = list.into_iter().find(|c| c.avatar == avatar)?;
        character.avatar.strip_suffix(".png").map(str::to_owned)
    };
    let listed_chat = |avatar: String, file: String| async move {
        let name = resolve_character(avatar).await?;
        let chats = services
            .character_service
            .get_character_chats(tt_application::dto::character_dto::GetCharacterChatsDto {
                name: name.clone(),
                simple: true,
            })
            .await
            .ok()?;
        chats
            .iter()
            .any(|c| c.file_name == file || c.file_name.strip_suffix(".jsonl") == Some(&file))
            .then_some(name)
    };
    let compress = matches!(
        &parsed.capability,
        Capability::CharacterRead(_)
            | Capability::CharacterList(_)
            | Capability::WorldRead(_)
            | Capability::ChatRead(_)
            | Capability::ChatList(_)
            | Capability::ChatSearch(_)
            | Capability::GroupSearch(_)
            | Capability::RecentChats(_)
            | Capability::RecentGroupChats(_)
            | Capability::GroupList(_)
    );
    let value: Option<Value> = match parsed.capability {
        Capability::Version(_) => {
            super::super::bridge::get_client_version()
                .ok()
                .and_then(|mut version| {
                    version.app_updates_enabled = false;
                    serde_json::to_value(version).ok()
                })
        }
        Capability::CharacterList(_) => services
            .character_service
            .get_all_characters(true)
            .await
            .ok()
            .and_then(|v| serde_json::to_value(v).ok()),
        Capability::CharacterRead(v) => {
            if let Some(name) = resolve_character(v.avatar_url).await {
                services
                    .character_service
                    .get_character(&name)
                    .await
                    .ok()
                    .and_then(|v| serde_json::to_value(v).ok())
            } else {
                None
            }
        }
        Capability::ChatSearch(v) => {
            let filter = v.character_filter.as_deref();
            match v.query {
                Some(query) => services.chat_service.search_chats(&query, filter).await,
                None => {
                    services
                        .chat_service
                        .list_chat_summaries(filter, v.include_metadata)
                        .await
                }
            }
            .ok()
            .and_then(|v| serde_json::to_value(v).ok())
        }
        Capability::GroupSearch(v) => {
            let ids = Some(v.chat_ids.as_slice());
            match v.query {
                Some(query) => {
                    services
                        .group_chat_service
                        .search_group_chats(&query, ids)
                        .await
                }
                None => {
                    services
                        .group_chat_service
                        .list_group_chat_summaries(ids, v.include_metadata)
                        .await
                }
            }
            .ok()
            .and_then(|v| serde_json::to_value(v).ok())
        }
        Capability::RecentChats(v) => {
            use tt_application::dto::chat_dto::PinnedCharacterChatDto;
            let pinned = v
                .pinned
                .into_iter()
                .map(|p| {
                    PinnedCharacterChatDto {
                        character_name: p.character_name,
                        file_name: p.file_name,
                    }
                    .into()
                })
                .collect::<Vec<_>>();
            services
                .chat_service
                .list_recent_chat_summaries(
                    None,
                    v.include_metadata,
                    v.max_entries.min(10000) as usize,
                    &pinned,
                )
                .await
                .ok()
                .and_then(|v| serde_json::to_value(v).ok())
        }
        Capability::RecentGroupChats(v) => {
            use tt_application::dto::chat_dto::PinnedGroupChatDto;
            let pinned = v
                .pinned
                .into_iter()
                .map(|p| PinnedGroupChatDto { chat_id: p.chat_id }.into())
                .collect::<Vec<_>>();
            services
                .group_chat_service
                .list_recent_group_chat_summaries(
                    Some(&v.chat_ids),
                    v.include_metadata,
                    v.max_entries.min(10000) as usize,
                    &pinned,
                )
                .await
                .ok()
                .and_then(|v| serde_json::to_value(v).ok())
        }
        Capability::ChatList(v) => {
            if let Some(name) = resolve_character(v.avatar_url).await {
                services.character_service.get_character_chats(tt_application::dto::character_dto::GetCharacterChatsDto{name,simple:v.simple}).await.ok().map(|v|Value::Array(v.into_iter().map(|c|json!({"file_name":c.file_name,"file_size":c.file_size,"chat_items":c.chat_items,"mes":c.last_message,"last_mes":c.last_message_date})).collect()))
            } else {
                None
            }
        }
        Capability::ChatRead(v) => {
            if let Some(name) = listed_chat(v.avatar_url, v.file_name.clone()).await {
                services
                    .chat_service
                    .get_chat_payload(&name, &v.file_name)
                    .await
                    .ok()
                    .and_then(|v| serde_json::to_value(v).ok())
            } else {
                None
            }
        }
        Capability::ChatSelect(v) => {
            if browser_commit.is_none()
                && listed_chat(v.avatar_url.clone(), v.file_name.clone())
                    .await
                    .is_some()
            {
                services
                    .character_service
                    .persist_character_chat_selection(
                        tt_application::dto::character_dto::PersistCharacterChatSelectionDto {
                            avatar: v.avatar_url,
                            chat: v.file_name,
                        },
                    )
                    .await
                    .ok()
                    .map(|()| json!({"ok":true}))
            } else {
                None
            }
        }
        Capability::WorldWriteBegin(v) => {
            if browser_commit.is_some() {
                None
            } else if let Ok(commit) = services.world_info_service.begin_commit().await {
                register_commit(
                    app_state,
                    &host,
                    writer,
                    super::session::CommitKind::World,
                    commit.session_id,
                    v.expected_size,
                    commit.max_frame_bytes,
                )
                .await
            } else {
                None
            }
        }
        Capability::ChatWriteBegin(v) => {
            use tt_application::dto::chat_history_dto::ChatHistoryLocator;
            use tt_ports::repositories::chat_commit_repository::ChatCommitOperation;
            if browser_commit.is_some() {
                None
            } else if let Some(name) = listed_chat(v.avatar_url, v.file_name.clone()).await {
                let current = services
                    .chat_service
                    .get_chat_payload(&name, &v.file_name)
                    .await
                    .ok();
                if current
                    .as_ref()
                    .and_then(|c| c.first())
                    .and_then(|h| h.pointer("/chat_metadata/integrity"))
                    .and_then(Value::as_str)
                    .is_none_or(|i| i != v.integrity)
                {
                    None
                } else if let Ok(commit) = services
                    .chat_commit_service
                    .begin(
                        ChatHistoryLocator::Character {
                            character_id: name,
                            file_name: v.file_name,
                        },
                        ChatCommitOperation::Payload { force: false },
                    )
                    .await
                {
                    register_commit(
                        app_state,
                        &host,
                        writer,
                        super::session::CommitKind::Chat,
                        commit.session_id,
                        v.expected_size,
                        commit.max_frame_bytes,
                    )
                    .await
                } else {
                    None
                }
            } else {
                None
            }
        }
        Capability::WriteChunk(v) => {
            use super::session::CommitKind;
            use base64::Engine;
            if let Some(commit) =
                browser_commit.filter(|c| c.id.to_string() == v.commit && c.offset == v.offset)
                && let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(v.data)
                && !bytes.is_empty()
                && bytes.len() <= 128 * 1024
                && v.offset + bytes.len() as u64 <= commit.expected_size
            {
                let offset = match commit.kind {
                    CommitKind::World => {
                        services
                            .world_info_service
                            .append_commit(&commit.native_id, v.offset, &bytes)
                            .await
                    }
                    CommitKind::Chat => {
                        services
                            .chat_commit_service
                            .append(&commit.native_id, v.offset, &bytes)
                            .await
                    }
                };
                if let Ok(offset) = offset {
                    let mut s = host.lock();
                    if let Some(c) = s
                        .lease
                        .as_mut()
                        .filter(|l| l.writer == writer)
                        .and_then(|l| l.browser_commit.as_mut())
                        .filter(|c| c.id == commit.id)
                    {
                        c.offset = offset;
                    }
                    Some(json!({"offset":offset}))
                } else {
                    None
                }
            } else {
                None
            }
        }
        Capability::WriteFinish(v) => {
            use super::session::CommitKind;
            use tt_application::dto::chat_history_dto::CurrentCommitReason;
            if let Some(commit) = browser_commit.filter(|c| {
                c.id.to_string() == v.commit
                    && c.expected_size == v.expected_size
                    && c.offset == v.expected_size
            }) {
                {
                    let mut s = host.lock();
                    if let Some(l) = s.lease.as_mut().filter(|l| l.writer == writer) {
                        l.browser_commit = None;
                    }
                }
                let ok = match commit.kind {
                    CommitKind::World => services
                        .world_info_service
                        .finish_commit(&commit.native_id, v.expected_size)
                        .await
                        .is_ok(),
                    CommitKind::Chat => services
                        .chat_commit_service
                        .finish(
                            &commit.native_id,
                            v.expected_size,
                            CurrentCommitReason::Mutation,
                        )
                        .await
                        .is_ok(),
                };
                if ok {
                    Some(json!({"ok":true}))
                } else {
                    commit.abort(app_state).await;
                    None
                }
            } else {
                None
            }
        }
        Capability::WriteAbort(v) => {
            if let Some(commit) = browser_commit.filter(|c| c.id.to_string() == v.commit) {
                {
                    let mut s = host.lock();
                    if let Some(l) = s.lease.as_mut().filter(|l| l.writer == writer) {
                        l.browser_commit = None;
                    }
                }
                commit.abort(app_state).await;
                Some(json!({}))
            } else {
                None
            }
        }
        Capability::GroupList(_) => {
            services
                .group_service
                .get_all_groups()
                .await
                .ok()
                .and_then(|v| {
                    serde_json::to_value(
                        v.into_iter()
                            .map(tt_application::dto::group_dto::GroupDto::from)
                            .collect::<Vec<_>>(),
                    )
                    .ok()
                })
        }
        Capability::AvatarList(_) => services
            .avatar_service
            .get_avatars()
            .await
            .ok()
            .and_then(|v| serde_json::to_value(v).ok()),
        // No values, secret IDs, labels or native allow_keys_exposure response.
        Capability::ProviderPresence(_) => {
            // Availability only; synthetic IDs, masks and labels. Actual value
            // is never read/serialized, and native selected secret ID stays in the plan.
            services.secret_service.read_secret_state().await.ok().map(|state|{
                Value::Object(state.states.into_iter().filter_map(|(key,entries)|{
                    if entries.is_some_and(|v|!v.is_empty()){
                        Some((key,json!([{"id":"browser-provider","value":"••••","label":"Managed on computer","active":true}])))
                    }else{None}
                }).collect())
            })
        }
        Capability::PreviewCreate(v) => {
            let now = Instant::now();
            let mut s = host.lock();
            if let Some(lease) = s
                .lease
                .as_mut()
                .filter(|l| l.writer == writer && l.releasing.is_none())
            {
                lease
                    .browser_previews
                    .retain(|_, (expires, _)| *expires > now);
                if lease.browser_previews.len() >= 32 {
                    None
                } else {
                    let id = Uuid::new_v4();
                    lease
                        .browser_previews
                        .insert(id, (now + std::time::Duration::from_secs(300), v.html));
                    Some(json!({"path":format!("/vt-preview/{id}")}))
                }
            } else {
                None
            }
        }
        Capability::TokenBatch(v) => {
            use tt_application::dto::tokenization_dto::{
                OpenAiTokenCountBatchItemDto, OpenAiTokenCountBatchRequestDto,
            };
            let model = provider_model(&provider_profile);
            let requests = v
                .requests
                .into_iter()
                .map(|item| OpenAiTokenCountBatchItemDto {
                    messages: item.messages,
                })
                .collect();
            services
                .tokenization_service
                .count_openai_tokens_batch(OpenAiTokenCountBatchRequestDto { model, requests })
                .await
                .ok()
                .and_then(|v| serde_json::to_value(v).ok())
        }
        Capability::TokenPrefixes(v) => {
            use tt_application::dto::tokenization_dto::OpenAiTokenPrefixCountRequestDto;
            let model = provider_model(&provider_profile);
            let dto = OpenAiTokenPrefixCountRequestDto {
                model,
                base: v.base,
                suffixes: v.suffixes,
                stop_at: v.stop_at,
            };
            services
                .tokenization_service
                .count_openai_token_prefixes(dto)
                .await
                .ok()
                .and_then(|v| serde_json::to_value(v).ok())
        }
        Capability::GenerationStatus(v) => provider_profile
            .as_ref()
            .filter(|(id, _)| id.to_string() == v.profile)
            .map(|(_, plan)| json!({"data":[{"id":plan["model"]}]})),
        Capability::GenerationStart(v) => {
            if stream.is_some() {
                None
            } else if let Some((_, plan)) =
                provider_profile.filter(|(id, _)| id.to_string() == v.profile)
            {
                let mut payload = plan.as_object().cloned().unwrap_or_default();
                payload.insert("messages".into(), Value::Array(v.messages));
                payload.insert("stream".into(), Value::Bool(true));
                let id = Uuid::new_v4();
                // Record ownership before starting. A revoke will close the stream.
                {
                    let mut session = host.lock();
                    let Some(lease) = session
                        .lease
                        .as_mut()
                        .filter(|l| l.writer == writer && l.releasing.is_none())
                    else {
                        return failure(403);
                    };
                    lease.browser_stream = Some(id);
                }
                let start=services.chat_completion_service.start_stream(id.to_string(),tt_application::dto::chat_completion_dto::ChatCompletionGenerateRequestDto{payload}).await;
                let alive = {
                    let session = host.lock();
                    session.lease.as_ref().is_some_and(|l| {
                        l.writer == writer && l.releasing.is_none() && l.browser_stream == Some(id)
                    })
                };
                if start.is_ok() && alive {
                    Some(json!({"stream":id}))
                } else {
                    services
                        .generation_runtime
                        .close_stream(&id.to_string())
                        .await;
                    let mut session = host.lock();
                    if let Some(lease) = session
                        .lease
                        .as_mut()
                        .filter(|l| l.writer == writer && l.browser_stream == Some(id))
                    {
                        lease.browser_stream = None;
                    }
                    None
                }
            } else {
                None
            }
        }
        Capability::GenerationRead(v) => {
            if let Some(id) = stream.filter(|id| id.to_string() == v.stream) {
                services
                    .generation_runtime
                    .read_stream(&id.to_string(), v.after)
                    .await
                    .ok()
                    .and_then(|v| serde_json::to_value(v).ok())
                    .map(|mut v| {
                        if let Some(events) = v["events"].as_array_mut() {
                            for e in events {
                                if e["type"] == "error" {
                                    e["message"] = json!("Generation failed on computer");
                                    if let Some(obj) = e.as_object_mut() {
                                        obj.remove("details");
                                    }
                                }
                            }
                        }
                        v
                    })
            } else {
                None
            }
        }
        Capability::GenerationClose(v) => {
            if let Some(id) = stream.filter(|id| id.to_string() == v.stream) {
                services
                    .generation_runtime
                    .close_stream(&id.to_string())
                    .await;
                let mut session = host.lock();
                if let Some(lease) = session
                    .lease
                    .as_mut()
                    .filter(|l| l.writer == writer && l.browser_stream == Some(id))
                {
                    lease.browser_stream = None;
                }
                Some(json!({}))
            } else {
                None
            }
        }
        Capability::BackgroundList(_) => services
            .image_metadata_service
            .get_background_list_entries()
            .await
            .ok()
            .map(|images| json!({"images":images})),
        Capability::BackgroundFolderList(_) => services
            .image_metadata_service
            .get_background_folders()
            .await
            .ok()
            .and_then(|v| serde_json::to_value(v).ok()),
        Capability::BackgroundMetadata(v) => services
            .image_metadata_service
            .get_all_background_metadata(v.prefix.as_deref())
            .await
            .ok()
            .and_then(|v| serde_json::to_value(v).ok()),
        Capability::ExtensionsList(_) => {
            use tt_domain::models::extension::ExtensionType;
            services
                .extension_service
                .get_extensions()
                .await
                .ok()
                .map(|entries| {
                    let installed = entries.into_iter().filter_map(|entry| {
                        let kind = if matches!(entry.extension_type, ExtensionType::System) {
                            "system"
                        } else if browser_extensions
                            .contains(entry.name.strip_prefix("third-party/")?)
                        {
                            "local"
                        } else {
                            return None;
                        };
                        Some(json!({"name":entry.name,"type":kind}))
                    });
                    Value::Array(installed.collect())
                })
        }
        Capability::WorldRead(v) => {
            let list = services
                .world_info_service
                .list_world_info()
                .await
                .ok()
                .and_then(|v| serde_json::from_slice::<Value>(&v.bytes).ok());
            if list.as_ref().and_then(Value::as_array).is_some_and(|l| {
                l.iter()
                    .any(|item| item["name"].as_str() == Some(v.name.as_str()))
            }) {
                services
                    .world_info_service
                    .get_world_info(&v.name)
                    .await
                    .ok()
                    .and_then(|v| serde_json::from_slice::<Value>(&v.bytes).ok())
            } else {
                None
            }
        }
        // Native user settings can contain API credentials and plugin secrets.
        Capability::SettingsRead(_) => {
            let defaults = serde_json::from_str::<Value>(include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../../default/content/settings.json"
            )))
            .ok();
            let aggregate = services
                .settings_service
                .get_sillytavern_settings()
                .await
                .ok()
                .and_then(|v| serde_json::from_slice::<Value>(&v.bytes).ok());
            defaults.zip(aggregate).and_then(|(d, a)| {
                tt_adapter_http::lan_web::capability::project_browser_settings(&d, &a)
            })
        }
    };
    {
        let mut session = host.lock();
        session.expire(Instant::now());
        if session.instance != instance
            || !session
                .lease
                .as_ref()
                .is_some_and(|l| l.writer == writer && l.releasing.is_none())
        {
            return failure(403);
        }
    }
    let Some(value) = value else {
        return failure(403);
    };
    let headers = if compress {
        vec![("X-VT-Compress".into(), "1".into())]
    } else {
        vec![]
    };
    WebResponse {
        status: 200,
        content_type: "application/json".into(),
        headers,
        body: value.to_string().into_bytes(),
    }
}

struct FullMutationGuard {
    host: std::sync::Arc<LanWeb>,
    writer: Uuid,
}
impl Drop for FullMutationGuard {
    fn drop(&mut self) {
        let mut session = self.host.lock();
        if let Some(lease) = session.lease.as_mut().filter(|l| l.writer == self.writer) {
            lease.full_mutating = false;
        }
    }
}

impl super::session::BrowserCommit {
    pub(super) async fn abort(&self, app_state: &crate::app::AppState) {
        use super::session::CommitKind;
        let services = &app_state.services;
        match self.kind {
            CommitKind::World => {
                let _ = services
                    .world_info_service
                    .abort_commit(&self.native_id)
                    .await;
            }
            CommitKind::Chat => {
                let _ = services.chat_commit_service.abort(&self.native_id).await;
            }
        }
    }
}

async fn register_commit(
    app_state: &crate::app::AppState,
    host: &LanWeb,
    writer: Uuid,
    kind: super::session::CommitKind,
    native_id: String,
    expected_size: u64,
    max_frame_bytes: u64,
) -> Option<serde_json::Value> {
    let id = Uuid::new_v4();
    let commit = super::session::BrowserCommit {
        id,
        kind,
        native_id,
        expected_size,
        offset: 0,
    };
    {
        let mut s = host.lock();
        if let Some(l) = s
            .lease
            .as_mut()
            .filter(|l| l.writer == writer && l.releasing.is_none())
        {
            l.browser_commit = Some(commit);
            return Some(
                serde_json::json!({"commit":id,"max_frame_bytes":max_frame_bytes.min(128*1024)}),
            );
        }
    }
    commit.abort(app_state).await;
    None
}

// The browser cannot select a different tokenizer or cause arbitrary model lookups.
fn provider_model(profile: &Option<(Uuid, serde_json::Value)>) -> String {
    profile
        .as_ref()
        .and_then(|(_, plan)| plan["model"].as_str())
        .unwrap_or_default()
        .to_owned()
}
