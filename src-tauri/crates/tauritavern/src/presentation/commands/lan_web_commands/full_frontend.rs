//! Authenticated embedded assets for the experimental full browser host.
//! Only immutable app assets, never raw user files or arbitrary filesystem paths.
use super::{LanWeb, http::failure};
use std::{sync::Weak, time::Instant};
use tauri::{AppHandle, Manager};
use tt_adapter_http::lan_web::{WebRequest, WebResponse, frontend_assets::frontend_asset_path};
use uuid::Uuid;
use tt_adapter_http::lan_web::capability::{FRAME_BYTES, GZIP_FRAME_BYTES};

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
        headers: asset_headers(&path, &nonce, weak),
        body,
    })
}

// Only the helper's scriptable frames use this response. The parent, raw
// previews, application API and other plug-ins retain their separate policies.
const HELPER_FRAME: &str = "tauri/web-host/extension-frame.html";
const HELPER_FRAME_CSP: &str = concat!(
    "default-src 'none'; base-uri 'self'; object-src 'none'; frame-ancestors 'self'; form-action 'none'; ",
    "script-src 'self' blob: 'unsafe-inline' 'unsafe-eval' https://testingcf.jsdelivr.net/npm/ https://testingcf.jsdelivr.net/gh/ https://cdn.jsdelivr.net/npm/ https://cdn.jsdelivr.net/gh/ https://gcore.jsdelivr.net/gh/; ",
    "connect-src 'self' https://testingcf.jsdelivr.net/gh/ https://testingcf.jsdelivr.net/npm/ https://cdn.jsdelivr.net/gh/ https://cdn.jsdelivr.net/npm/ https://gcore.jsdelivr.net/gh/; ",
    "style-src 'self' 'unsafe-inline' https://fonts.googleapis.com https://fastly.jsdelivr.net/npm/ https://testingcf.jsdelivr.net https://cdn.jsdelivr.net; ",
    "img-src 'self' blob: data: https://files.catbox.moe https://i.postimg.cc https://testingcf.jsdelivr.net https://cdn.jsdelivr.net; ",
    "font-src 'self' data: https://fonts.gstatic.com https://fastly.jsdelivr.net/npm/ https://testingcf.jsdelivr.net https://cdn.jsdelivr.net; ",
    "worker-src 'self' blob:; media-src 'self' blob:; frame-src 'self' blob:"
);

// A theme can hide the built-in glyphs in favour of background images. Derive
// passive resource origins from the desktop theme at handoff, never chat HTML.
pub(super) fn theme_policy(css: &str) -> String {
    use std::collections::BTreeSet;
    let mut images = BTreeSet::new();
    let mut imports = BTreeSet::new();
    let mut fonts = BTreeSet::new();
    for (i, _) in css.match_indices("https://") {
        let prefix = css[..i].trim_end_matches(['\'', '"']).trim_end();
        let import = prefix
            .strip_suffix("url(")
            .unwrap_or(prefix)
            .trim_end()
            .ends_with("@import");
        if !import && !prefix.ends_with("url(") {
            continue;
        }
        let s = css[i..]
            .split(['"', '\'', ')', ' ', '\n', '\r'])
            .next()
            .unwrap_or("");
        let Ok(url) = url::Url::parse(s) else {
            continue;
        };
        let Some(host) = url.domain() else { continue };
        if !host.contains('.')
            || !url.username().is_empty()
            || url.password().is_some()
            || !host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
        {
            continue;
        }
        let origin = url.origin().ascii_serialization();
        if import {
            imports.insert(origin.clone());
            fonts.insert(origin);
        } else if url.path().ends_with(".woff2")
            || url.path().ends_with(".woff")
            || url.path().ends_with(".ttf")
        {
            fonts.insert(origin);
        } else {
            images.insert(origin);
        }
    }
    let mut policy = FULL_CSP.to_owned();
    for (kind, origins) in [
        ("img-src", images),
        ("style-src", imports),
        ("font-src", fonts),
    ] {
        if !origins.is_empty() {
            let list = origins.into_iter().take(24).collect::<Vec<_>>().join(" ");
            policy = policy.replace(&format!("{kind} 'self'"), &format!("{kind} 'self' {list}"));
        }
    }
    policy
}

pub(super) fn asset_headers(path: &str, nonce: &str, weak: &Weak<LanWeb>) -> Vec<(String, String)> {
    let mut headers: Vec<(String, String)> =
        vec![("Content-Security-Policy".into(), FULL_CSP.into())];
    if path == "index.html" {
        let policy = weak
            .upgrade()
            .and_then(|host| {
                host.lock()
                    .lease
                    .as_ref()
                    .map(|lease| lease.browser_theme_policy.clone())
            })
            .filter(|policy| !policy.is_empty())
            .unwrap_or_else(|| FULL_CSP.to_owned());
        headers[0].1 = policy.replace(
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
    let admitted = {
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
        lease.writer
    };
    let Some(parsed) = CapabilityRequest::parse(&request.body) else {
        return failure(400);
    };
    let mutation = parsed.capability.mutates();
    let continuation = matches!(&parsed.capability,
        Capability::WriteChunk(_) | Capability::WriteFinish(_) | Capability::WriteAbort(_)
    );
    let (writer, provider_profile, stream, browser_extensions, browser_commit) = {
        let mut session = host.lock();
        let Some(lease) = session
            .lease
            .as_mut()
            .filter(|l| l.writer == admitted && l.releasing.is_none())
        else {
            return failure(403);
        };
        lease.seen = Instant::now();
        if mutation {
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
            // The authenticated page serializes complete uploads with all other
            // mutations. A new top-level write supersedes an unfinished staging
            // file (e.g. the begin reply was lost). Reads never disturb it.
            if !mutation {
                None
            } else if continuation {
                lease.browser_commit.clone()
            } else {
                lease.browser_commit.take()
            },
        )
    };
    let mut library_changed = matches!(
        &parsed.capability,
        Capability::CharacterCreate(_)
            | Capability::CharacterEdit(_)
            | Capability::ThemeWrite(_)
            | Capability::QuickReplyWrite(_)
            | Capability::ReasoningWrite(_)
            | Capability::PersonaAvatarUpload(_)
            | Capability::CompletionPresetSave(_)
    ) || (matches!(&parsed.capability, Capability::WriteFinish(_))
        && browser_commit
            .as_ref()
            .is_some_and(|c| matches!(c.kind, super::session::CommitKind::World)));
    let _mutation_guard = mutation.then(|| FullMutationGuard {
        host: host.clone(),
        writer,
    });
    if !continuation && let Some(abandoned) = &browser_commit {
        abandoned.abort(app_state).await;
    }
    let _write_guard = if matches!(
        &parsed.capability,
        Capability::CharacterCreate(_)
            | Capability::SettingsPatch(_)
            | Capability::ThemeWrite(_)
            | Capability::QuickReplyWrite(_)
            | Capability::ReasoningWrite(_)
            | Capability::CompletionPresetSave(_)
            | Capability::CharacterEdit(_)
            | Capability::PersonaAvatarUpload(_)
            | Capability::UserFileUpload(_)
            | Capability::UserFileDelete(_)
            | Capability::ChatSelect(_)
            | Capability::GroupChatSelect(_)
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
    // Resolve reads, writes and history switches against the same group index.
    let listed_group = |id: Option<String>, chat_id: String| async move {
        let groups = services.group_service.get_all_groups().await.map_err(|_| 500u16)?;
        groups.into_iter().find(|g| {
            id.as_ref().is_none_or(|id| id == &g.id)
                && (g.chat_id == chat_id || g.chats.contains(&chat_id))
        }).ok_or(403)
    };
    // Opening a new card uses the initial chat name supplied by the native card.
    // Existing chats and other missing names keep the normal authorization path.
    let first_chat = |avatar: String, file: String| async move {
        use tt_application::dto::character_dto::GetCharacterChatsDto;
        use tt_domain::models::chat::normalize_chat_file_stem;
        let name = resolve_character(avatar).await?;
        let card = services.character_service.get_character(&name).await.ok()?;
        let initial_name = normalize_chat_file_stem(&card.chat)?;
        if file != card.chat
            && file != initial_name
            && file.strip_suffix(".jsonl") != Some(initial_name.as_str())
        {
            return None;
        }
        services
            .character_service
            .get_character_chats(GetCharacterChatsDto {
                name: name.clone(),
                simple: true,
            })
            .await
            .ok()?
            .is_empty()
            .then_some(name)
    };
    let compress = matches!(
        &parsed.capability,
        Capability::CharacterRead(_)
            | Capability::CharacterList(_)
            | Capability::WorldRead(_)
            | Capability::WorldList(_)
            | Capability::ChatRead(_)
            | Capability::GroupChatRead(_)
            | Capability::ChatList(_)
            | Capability::ChatSearch(_)
            | Capability::GroupSearch(_)
            | Capability::RecentChats(_)
            | Capability::RecentGroupChats(_)
            | Capability::GroupList(_)
            | Capability::SettingsRead(_)
            | Capability::CompletionPresetRead(_)
    );
    let value: Option<Value> = match parsed.capability {
        Capability::UserFileRead(v) => super::browser_files::read(app_state, &v.name).await,
        Capability::UserFileUpload(v) => {
            let result = super::browser_files::upload(app_state, &v.name, &v.data).await;
            if result.is_some() {
                if let Some(lease) = host.lock().lease.as_mut().filter(|l| l.writer == writer) {
                    lease.uploaded_files.insert(v.name);
                }
            }
            result
        }
        Capability::UserFileDelete(v) => {
            let allowed = host.lock().lease.as_ref().is_some_and(|l|
                l.writer == writer && l.uploaded_files.contains(&v.name));
            if !allowed { return failure(403); }
            let result = super::browser_files::delete(app_state, &v.name).await;
            if result.is_some() {
                if let Some(lease) = host.lock().lease.as_mut().filter(|l| l.writer == writer) {
                    lease.uploaded_files.remove(&v.name);
                }
            }
            result
        }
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
        Capability::CharacterCreate(v) => {
            match save_browser_character(&services.character_service, None, v).await {
                Ok(result) => Some(result),
                Err(response) => return response,
            }
        }
        Capability::CharacterEdit(mut v) => {
            let Some(avatar) = v.avatar_url.take() else { return failure(400); };
            let Some(name) = resolve_character(avatar).await else { return failure(403); };
            match save_browser_character(&services.character_service, Some(&name), v).await {
                Ok(result) => Some(result),
                Err(response) => return response,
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
        Capability::GroupChatRead(v) => {
            use tt_application::dto::chat_history_dto::ChatHistoryLocator;
            if let Err(status) = listed_group(None, v.chat_id.clone()).await {
                return failure(status);
            }
            let target = ChatHistoryLocator::Group { chat_id: v.chat_id };
            let mut reader = match services.chat_commit_service.open_payload_jsonl(target, false).await {
                Ok(Some(reader)) => reader,
                Ok(None) => return failure(404),
                Err(error) => return document_error(error),
            };
            // Forward native JSONL without parsing and reserializing every swipe.
            let mut bytes = Vec::new();
            let mut chunk = vec![0; 256 * 1024];
            loop {
                match reader.read(&mut chunk).await {
                    Ok(0) => break,
                    Ok(n) => bytes.extend_from_slice(&chunk[..n]),
                    Err(_) => return failure(500),
                }
            }
            match String::from_utf8(bytes) {
                Ok(text) => Some(Value::String(text)),
                Err(_) => return failure(422),
            }
        }
        Capability::ChatRead(v) => {
            if let Some(name) = listed_chat(v.avatar_url.clone(), v.file_name.clone()).await {
                services
                    .chat_service
                    .get_chat_payload(&name, &v.file_name)
                    .await
                    .ok()
                    .and_then(|v| serde_json::to_value(v).ok())
            } else {
                first_chat(v.avatar_url, v.file_name).await.map(|_| json!({}))
            }
        }
        Capability::GroupChatSelect(v) => {
            use tt_application::dto::chat_history_dto::ChatHistoryLocator;
            let mut group = match listed_group(Some(v.group_id), v.chat_id.clone()).await {
                Ok(group) => group,
                Err(status) => return failure(status),
            };
            if group.chat_id != v.chat_id {
                let target = ChatHistoryLocator::Group { chat_id: v.chat_id.clone() };
                match services.chat_commit_service.open_payload_jsonl(target, false).await {
                    Ok(Some(_)) => {}
                    Ok(None) => return failure(404),
                    Err(error) => return document_error(error),
                }
                group.chat_id = v.chat_id;
                if services.group_service.update_group(group.into()).await.is_err() {
                    return failure(500);
                }
            }
            Some(json!({"ok":true}))
        }
        Capability::ChatSelect(v) => {
            if listed_chat(v.avatar_url.clone(), v.file_name.clone())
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
            let commit = match services.world_info_service.begin_commit().await {
                Ok(commit) => commit,
                Err(e) => return document_error(e),
            };
            register_commit(
                app_state, &host, writer, super::session::CommitKind::World,
                commit.session_id, v.expected_size, commit.max_frame_bytes,
            ).await
        }
        Capability::ChatWriteBegin(v) => {
            use tt_adapter_http::lan_web::capability::ChatWriteTarget;
            use tt_application::dto::chat_history_dto::ChatHistoryLocator;
            use tt_ports::repositories::chat_commit_repository::ChatCommitOperation;
            let (target, exists) = match v.target {
                ChatWriteTarget::Character(c) => {
                    let (name, exists) = if let Some(name) = listed_chat(c.avatar_url.clone(), c.file_name.clone()).await {
                        (name, true)
                    } else if let Some(name) = first_chat(c.avatar_url, c.file_name.clone()).await {
                        (name, false)
                    } else {
                        return failure(403);
                    };
                    (ChatHistoryLocator::Character { character_id: name, file_name: c.file_name }, exists)
                }
                ChatWriteTarget::Group(g) => {
                    if let Err(status) = listed_group(None, g.chat_id.clone()).await {
                        return failure(status);
                    }
                    (ChatHistoryLocator::Group { chat_id: g.chat_id }, true)
                }
            };
            let commit = match services.chat_commit_service.begin(
                target,
                ChatCommitOperation::CheckedPayload { integrity: v.integrity, exists },
            ).await {
                Ok(commit) => commit,
                Err(e) => return document_error(e),
            };
            register_commit(
                app_state, &host, writer, super::session::CommitKind::Chat,
                commit.session_id, v.expected_size, commit.max_frame_bytes,
            ).await
        }
        Capability::WriteChunk(v) => {
            use super::session::CommitKind;
            use base64::Engine;
            if let Some(commit) =
                browser_commit.filter(|c| c.id.to_string() == v.commit && c.offset == v.offset)
                && (!v.gzip || matches!(commit.kind, CommitKind::Chat))
                && let Ok(data) = base64::engine::general_purpose::STANDARD.decode(&v.data)
                && let Some(bytes) = v.unpack(data, (commit.expected_size - v.offset).min(
                    frame_limit(commit.kind, v.gzip)
                ) as usize)
                && !bytes.is_empty()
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
                let offset = match offset {
                    Ok(offset) => offset,
                    Err(e) => return document_error(e),
                };
                let mut s = host.lock();
                let Some(c) = s.lease.as_mut()
                    .filter(|l| l.writer == writer && l.releasing.is_none())
                    .and_then(|l| l.browser_commit.as_mut())
                    .filter(|c| c.id == commit.id)
                else { return failure(409) };
                c.offset = offset;
                Some(json!({"offset":offset}))
            } else {
                return failure(409);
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
                let result = match commit.kind {
                    CommitKind::World => services
                        .world_info_service
                        .finish_commit(&commit.native_id, v.expected_size)
                        .await,
                    CommitKind::Chat => services
                        .chat_commit_service
                        .finish(
                            &commit.native_id,
                            v.expected_size,
                            CurrentCommitReason::Mutation,
                        )
                        .await,
                };
                if let Err(e) = result {
                    commit.abort(app_state).await;
                    return document_error(e);
                }
                Some(json!({"ok":true}))
            } else {
                return failure(409);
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
                return failure(409);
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
        Capability::PersonaList(_) => services
            .avatar_service
            .get_personas()
            .await
            .ok()
            .and_then(|v| serde_json::to_value(v).ok()),
        Capability::PersonaAvatarUpload(v) => {
            match upload_browser_persona_avatar(&services.avatar_service, v).await {
                Ok(value) => Some(value),
                Err(error) => return error,
            }
        }
        // Only get presence from the credential service. Full web never receives a native key ID or value.
        Capability::ProviderPresence(_) => services.secret_service.configured_secret_kinds().await.ok().map(|keys| {
            Value::Object(keys.into_iter().map(|key| {
                (key, json!([{ "id": "browser-provider", "value": "••••", "label": "", "active": true }]))
            }).collect())
        }),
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
                let Some(payload) = v.into_provider_payload(&plan) else {
                    return failure(403);
                };
                let streaming = payload
                    .get("stream")
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                let dto =
                    tt_application::dto::chat_completion_dto::ChatCompletionGenerateRequestDto {
                        payload,
                    };
                let id = Uuid::new_v4();
                let request_id = id.to_string();
                // Register before publishing the owner slot so revoke can cancel either mode.
                let request = if streaming {
                    None
                } else {
                    let Ok(request) = services.generation_runtime.register_request(&request_id)
                    else {
                        return failure(503);
                    };
                    Some(request)
                };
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
                if request.is_some() {
                    // The slot prevents a second generation. Release the mutation gate while
                    // waiting for the model so taking control back can cancel the request.
                    drop(_mutation_guard);
                }
                let result = match request {
                    Some(request) => services
                        .chat_completion_service
                        .generate_request(request, dto)
                        .await
                        .ok(),
                    None => services
                        .chat_completion_service
                        .start_stream(request_id.clone(), dto)
                        .await
                        .ok()
                        .map(|_| json!({"stream":id})),
                };
                let alive = {
                    let session = host.lock();
                    session.lease.as_ref().is_some_and(|l| {
                        l.writer == writer && l.releasing.is_none() && l.browser_stream == Some(id)
                    })
                };
                if streaming && result.is_some() && alive {
                    result
                } else {
                    if streaming {
                        services.generation_runtime.close_stream(&request_id).await;
                    }
                    let mut session = host.lock();
                    if let Some(lease) = session
                        .lease
                        .as_mut()
                        .filter(|l| l.writer == writer && l.browser_stream == Some(id))
                    {
                        lease.browser_stream = None;
                    }
                    result.filter(|_| alive)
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
        Capability::WorldList(_) => match services.world_info_service.list_world_info().await {
            Ok(payload) => match serde_json::from_slice(&payload.bytes) {
                Ok(Value::Array(worlds)) => Some(Value::Array(worlds)),
                _ => return failure(500),
            },
            Err(e) => return document_error(e),
        },
        Capability::WorldRead(v) => {
            let service = &services.world_info_service;
            let response = match v.cache_revision {
                Some(known) => service.get_cached_world_info(&v.name, &known, true).await,
                None => service.get_world_info_by_file_id(&v.name).await,
            };
            match response {
                Ok(payload) => match serde_json::from_slice(&payload.bytes) {
                    Ok(world) => Some(world),
                    Err(_) => return failure(500),
                },
                Err(e) => return document_error(e),
            }
        }
        Capability::WorldName(v) => match services.world_info_service
            .normalize_world_info_name(&v.name, v.import_filename) {
                Ok(name) => Some(json!({ "name": name })),
                Err(_) => return failure(400),
            },
        Capability::CompletionPresetRead(v) => services
            .preset_service
            .get_preset(&v.name, &tt_domain::models::preset::PresetType::OpenAI)
            .await
            .ok()
            .flatten()
            .map(|preset| tt_adapter_http::lan_web::capability::browser_preset(&preset.data)),
        Capability::CompletionPresetSave(v) => {
            match save_browser_completion_preset(&services.preset_service, v).await {
                Ok(value) => Some(value),
                Err(response) => return response,
            }
        }
        Capability::SettingsPatch(edit) => {
            let preset = if let Some(name) = edit.selected_preset() {
                let Ok(Some(preset)) = services.preset_service
                    .get_preset(name, &tt_domain::models::preset::PresetType::OpenAI).await
                else { return failure(404); };
                Some(preset.data)
            } else { None };
            let changed = match services.settings_service
                .update_user_settings(move |target| edit.apply(target, preset)).await {
                Ok(changed) => changed,
                Err(e) => return document_error(e),
            };
            library_changed = changed;
            Some(json!({"result":"ok"}))
        }
        Capability::ReasoningWrite(edit) => {
            use tt_domain::models::preset::PresetType;
            let service = &services.preset_service;
            let name = edit.data["name"].as_str().expect("validated template name").to_owned();
            let mut data = match service.get_preset(&name, &PresetType::Reasoning).await {
                Ok(Some(preset)) => preset.data,
                Ok(None) if edit.expected.is_none() => json!({}),
                Ok(None) => return failure(409),
                Err(_) => return failure(500),
            };
            let Some(fields) = data.as_object_mut() else { return failure(409) };
            if let Some(expected) = edit.expected {
                if ["prefix", "suffix", "separator"].iter().any(|&key|
                    fields.get(key).and_then(Value::as_str).unwrap_or_default() != expected[key]
                ) {
                    return failure(409);
                }
            } else if !fields.is_empty() {
                return failure(409);
            }
            // Preserve desktop-owned extension fields. Only the four validated strings change.
            fields.extend(edit.data.as_object().expect("validated template").clone());
            let Ok(preset) = service.create_preset(name, "reasoning", data) else { return failure(400) };
            if service.save_preset(&preset).await.is_err() { return failure(500); }
            Some(json!({"name": preset.name}))
        }
        Capability::ThemeWrite(edit) => {
            use tt_adapter_http::lan_web::capability::browser_theme;

            let name = edit.data["name"].as_str().expect("validated theme name");
            let mut stored = match services.theme_service.get_theme(name).await {
                Ok(stored) => stored,
                Err(_) => return failure(500),
            };
            if stored.as_ref().map(browser_theme) != edit.expected {
                return failure(409);
            }
            let theme = stored.get_or_insert_with(|| json!({}));
            theme
                .as_object_mut()
                .expect("validated theme shape")
                .extend(edit.data.as_object().expect("validated theme data").clone());
            if services
                .theme_service
                .save_theme(name, theme.clone())
                .await
                .is_err()
            {
                return failure(500);
            }
            Some(json!({ "ok": true, "theme": browser_theme(theme) }))
        }
        Capability::QuickReplyWrite(edit) => {
            let name = edit.data["name"].as_str().expect("validated Quick Reply name");
            let stored = match services.quick_reply_service.get_quick_reply_set(name).await {
                Ok(stored) => stored,
                Err(_) => return failure(500),
            };
            if stored != edit.expected {
                return failure(409);
            }
            if services
                .quick_reply_service
                .save_quick_reply_set(edit.data)
                .await
                .is_err()
            {
                return failure(500);
            }
            Some(json!({ "ok": true }))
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
        if library_changed && value.is_some() {
            if let Some(lease) = session.lease.as_mut().filter(|l| l.writer == writer) {
                lease.library_changed = true;
            }
        }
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

// Native errors can include paths and document contents. Only return their class.
fn document_error(error: tt_application::errors::ApplicationError) -> WebResponse {
    use tt_application::errors::ApplicationError::*;
    failure(match error {
        ValidationError(_) => 400,
        Unauthorized(_) | PermissionDenied(_) => 403,
        NotFound(_) => 404,
        Conflict(_) | Cancelled(_) => 409,
        RateLimited(_) => 429,
        Transient(_) => 503,
        _ => 500,
    })
}

async fn save_browser_completion_preset(
    service: &tt_application::services::preset_service::PresetService,
    request: tt_adapter_http::lan_web::capability::CompletionPresetSave,
) -> Result<serde_json::Value, WebResponse> {
    use tt_domain::models::preset::PresetType;

    // Let the same repository resolve canonical filenames and old aliases.
    if request.source.as_deref() != Some(request.name.as_str())
        && service
            .preset_exists(&request.name, &PresetType::OpenAI)
            .await
            .map_err(|_| failure(400))?
    {
        return Err(failure(409));
    }
    let mut data = match request.source.as_deref() {
        Some(name) => {
            service
                .get_preset(name, &PresetType::OpenAI)
                .await
                .map_err(|_| failure(409))?
                .ok_or_else(|| failure(404))?
                .data
        }
        None => serde_json::json!({}),
    };
    request.apply_to(&mut data).ok_or_else(|| failure(400))?;
    let preset = service
        .create_preset(request.name, "openai", data)
        .map_err(|_| failure(400))?;
    service
        .save_preset(&preset)
        .await
        .map_err(|_| failure(500))?;
    Ok(serde_json::json!({ "name": preset.name }))
}

async fn save_browser_character(
    service: &tt_application::services::character_service::CharacterService,
    name: Option<&str>,
    request: tt_adapter_http::lan_web::capability::CharacterSave,
) -> Result<serde_json::Value, WebResponse> {
    use tt_application::dto::character_dto::CreateWithAvatarDto;

    if let Some(name) = name
        && request.extensions_only()
    {
        let character = serde_json::from_value(request.character).map_err(|_| failure(400))?;
        service
            .update_character(name, character)
            .await
            .map_err(|_| failure(400))?;
        return Ok(serde_json::json!({ "ok": true }));
    }
    let staged = stage_browser_avatar(request.avatar).await?;
    let crop = browser_avatar_crop(request.crop);
    let avatar_path = staged.as_ref().map(|file| file.path());
    let save_error = |error: tt_application::errors::ApplicationError| {
        tracing::warn!(%error, "Browser character save failed");
        failure(400)
    };
    if let Some(name) = name {
        let character = serde_json::from_value(request.character).map_err(|_| failure(400))?;
        service
            .update_character_fields(name, character, avatar_path, crop.map(Into::into), true)
            .await
            .map_err(save_error)?;
        Ok(serde_json::json!({ "ok": true }))
    } else {
        let character = serde_json::from_value(request.character).map_err(|_| failure(400))?;
        let outcome = service
            .create_with_avatar(CreateWithAvatarDto {
                character,
                avatar_path: avatar_path.map(|path| path.to_string_lossy().into_owned()),
                crop,
            })
            .await
            .map_err(save_error)?;
        serde_json::to_value(outcome).map_err(|_| failure(500))
    }
}

async fn upload_browser_persona_avatar(
    service: &tt_application::services::avatar_service::AvatarService,
    request: tt_adapter_http::lan_web::capability::PersonaAvatarUpload,
) -> Result<serde_json::Value, WebResponse> {
    let file = stage_browser_avatar(Some(request.avatar))
        .await?
        .ok_or_else(|| failure(400))?;
    let avatar = service
        .upload_avatar(
            file.path(),
            request.overwrite_name,
            browser_avatar_crop(request.crop),
        )
        .await
        .map_err(|error| {
            tracing::warn!(%error, "Browser persona avatar upload failed");
            failure(400)
        })?;
    serde_json::to_value(avatar).map_err(|_| failure(500))
}

async fn stage_browser_avatar(
    avatar: Option<String>,
) -> Result<Option<tempfile::NamedTempFile>, WebResponse> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use tt_adapter_http::lan_web::capability::MAX_CREATE_AVATAR_BYTES;
    let Some(avatar) = avatar else {
        return Ok(None);
    };
    let bytes = STANDARD.decode(avatar).map_err(|_| failure(400))?;
    if bytes.is_empty() || bytes.len() > MAX_CREATE_AVATAR_BYTES {
        return Err(failure(400));
    }
    let file = tempfile::NamedTempFile::new().map_err(|_| failure(500))?;
    tokio::fs::write(file.path(), bytes)
        .await
        .map_err(|_| failure(500))?;
    Ok(Some(file))
}

fn browser_avatar_crop(
    crop: Option<tt_adapter_http::lan_web::capability::CharacterAvatarCrop>,
) -> Option<tt_application::dto::avatar_image_dto::ImageCropDto> {
    use tt_application::dto::avatar_image_dto::ImageCropDto;
    crop.map(|crop| ImageCropDto {
        x: crop.x,
        y: crop.y,
        width: crop.width,
        height: crop.height,
        want_resize: crop.want_resize,
    })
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

fn frame_limit(kind: super::session::CommitKind, gzip: bool) -> u64 {
    match kind {
        super::session::CommitKind::World => 128 * 1024,
        super::session::CommitKind::Chat if gzip => GZIP_FRAME_BYTES as u64,
        super::session::CommitKind::Chat => FRAME_BYTES as u64,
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
                serde_json::json!({
                    "commit": id,
                    "max_frame_bytes": max_frame_bytes.min(frame_limit(kind, false)),
                    "gzip_frame_bytes": max_frame_bytes.min(frame_limit(kind, true)),
                }),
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
