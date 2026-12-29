use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    sync::Weak,
    time::{Duration, Instant},
};
use tt_adapter_http::lan_web::{WebRequest, WebResponse};
use uuid::Uuid;

use super::{
    LanWeb,
    session::{Browser, Session},
};

const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src blob:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'; object-src 'none'";
fn cookie_name(secure: bool, device: bool) -> &'static str {
    match (secure, device) {
        (true, false) => "__Host-vt=",
        (true, true) => "__Host-vt-device=",
        (false, false) => "vt-http=",
        (false, true) => "vt-http-device=",
    }
}
fn cookie(req: &WebRequest, secure: bool, device: bool) -> Option<Uuid> {
    let mut values = req
        .cookie
        .as_deref()?
        .split(';')
        .filter_map(|s| s.trim().strip_prefix(cookie_name(secure, device)));
    let value = values.next()?.parse().ok()?;
    values.next().is_none().then_some(value)
}
pub(super) fn matches_cookie(req: &WebRequest, b: &Browser, secure: bool) -> bool {
    cookie(req, secure, false) == Some(b.token)
}
fn set_cookie(out: &mut WebResponse, value: Uuid, secure: bool, device: bool) {
    let name = cookie_name(secure, device);
    let secure = if secure { " Secure;" } else { "" };
    let age = if device { "; Max-Age=31536000" } else { "" };
    out.headers.push((
        "Set-Cookie".into(),
        format!("{name}{value};{secure} HttpOnly; SameSite=Strict; Path=/{age}"),
    ));
}

fn response(status: u16, mime: &str, body: Vec<u8>) -> WebResponse {
    WebResponse {
        status,
        content_type: mime.to_owned(),
        headers: vec![("Content-Security-Policy".into(), CSP.into())],
        body,
    }
}

fn json_response(status: u16, value: Value) -> WebResponse {
    response(
        status,
        "application/json; charset=utf-8",
        value.to_string().into_bytes(),
    )
}

pub(super) fn failure(status: u16) -> WebResponse {
    let error = match status {
        401 | 403 => "Access denied",
        404 => "Item not found",
        409 => "This edit no longer matches the current state",
        429 => "Please try again later",
        500 => "The computer could not complete the operation",
        503 | 504 => "Computer unavailable",
        _ => "Invalid request",
    };
    json_response(status, json!({"error":error}))
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
enum Action {
    Snapshot {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after: Option<Uuid>,
    },
    Open {
        character: String,
        chat: String,
    },
    Send {
        text: String,
        revision: String,
    },
    Stop {},
    Edit {
        index: u32,
        text: String,
        revision: String,
    },
    Swipe {
        index: u32,
        delta: i8,
        revision: String,
    },
}

fn parse_action(body: &[u8]) -> Option<(Uuid, Value)> {
    if body.len() > 512 * 1024 {
        return None;
    }
    let mut obj: Value = serde_json::from_slice(body).ok()?;
    let id = serde_json::from_value(obj.as_object_mut()?.remove("id")?).ok()?;
    let action: Action = serde_json::from_value(obj).ok()?;
    match &action {
        Action::Swipe { delta, .. } if !matches!(delta, 1 | -1) => return None,
        Action::Send { text, .. }
            if text.trim().is_empty() || text.trim_start().starts_with('/') =>
        {
            return None;
        }
        Action::Open { character, chat }
            if character.is_empty() || character.len() > 1024 || chat.len() > 1024 =>
        {
            return None;
        }
        _ => (),
    }
    Some((id, serde_json::to_value(action).ok()?))
}

fn media(value: Value, range: Option<&str>) -> Option<WebResponse> {
    let mime = value["mime"].as_str()?;
    if !matches!(
        mime,
        "image/png" | "image/jpeg" | "image/gif" | "image/webp"
    ) {
        return None;
    }
    let encoded = value["base64"].as_str()?;
    if encoded.len() > 12 * 1024 * 1024 {
        return None;
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .ok()?;
    let len = bytes.len();
    if len == 0 || len > 8 * 1024 * 1024 {
        return None;
    }
    let mut result = if let Some(range) = range {
        let (a, b) = range.strip_prefix("bytes=")?.split_once('-')?;
        let (start, end) = if a.is_empty() {
            (len.saturating_sub(b.parse().ok()?), len - 1)
        } else {
            (
                a.parse().ok()?,
                if b.is_empty() {
                    len - 1
                } else {
                    b.parse::<usize>().ok()?.min(len - 1)
                },
            )
        };
        if start > end {
            return None;
        }
        let mut result = response(206, mime, bytes[start..=end].to_vec());
        result
            .headers
            .push(("Content-Range".into(), format!("bytes {start}-{end}/{len}")));
        result
    } else {
        response(200, mime, bytes)
    };
    result
        .headers
        .push(("Accept-Ranges".into(), "bytes".into()));
    Some(result)
}

pub(super) fn complete(
    result: Value,
    error: bool,
    range: Option<&str>,
    is_media: bool,
) -> WebResponse {
    if error {
        return failure(409);
    }
    if is_media {
        return media(result, range).unwrap_or_else(|| failure(416));
    }
    if result["revision"].is_string() && result["messages"].is_array() {
        json_response(200, result)
    } else {
        failure(503)
    }
}

type Reply = tokio::sync::oneshot::Receiver<WebResponse>;

fn route(s: &mut Session, instance: Uuid, r: &WebRequest) -> Result<Reply, WebResponse> {
    let now = Instant::now();
    s.expire(now);
    let std::net::IpAddr::V4(ip) = r.peer else {
        return Err(failure(403));
    };
    // The HTTPS listener already restricts the socket peer to its selected
    // subnet. Neither request JSON nor forwarded headers supply an identity.
    if instance != s.instance || s.origin.is_none() || !ip.is_private() {
        return Err(failure(403));
    }
    let path = r.path.as_str();
    let post = r.method == "POST";
    if (post || r.origin.is_some()) && r.origin != s.origin {
        return Err(failure(403));
    }
    if !post {
        if r.method != "GET" {
            return Err(failure(405));
        }
        macro_rules! asset {
            ($file:literal,$mime:literal) => {
                Err(response(
                    200,
                    $mime,
                    include_bytes!(concat!(
                        env!("CARGO_MANIFEST_DIR"),
                        "/../../../src/tauri/lan-web/",
                        $file
                    ))
                    .to_vec(),
                ))
            };
        }
        match path {
            "/" => return asset!("phone.html", "text/html; charset=utf-8"),
            "/phone.js" => return asset!("phone.js", "text/javascript; charset=utf-8"),
            "/phone.css" => return asset!("phone.css", "text/css; charset=utf-8"),
            _ => (),
        }
    }
    let tab = r
        .tab
        .as_deref()
        .and_then(|v| v.parse::<Uuid>().ok())
        .ok_or_else(|| failure(403))?;
    let secure = s.secure();
    let owner = s
        .lease
        .as_ref()
        .is_some_and(|l| l.ip == ip && l.releasing.is_none());
    if !post && path == "/status" {
        let same = s
            .browsers
            .get(&ip)
            .is_some_and(|b| b.tab == tab && matches_cookie(r, b, secure));
        if owner
            && same
            && let Some(lease) = s.lease.as_mut()
        {
            lease.seen = now;
        }
        let busy = s.lease.is_some();
        let known = cookie(r, secure, true)
            .map(super::devices::id)
            .filter(|id| s.devices.get(id).is_some_and(|d| d.secure == secure));
        let profile = s
            .lease
            .as_ref()
            .filter(|l| owner && same && l.full_ready)
            .and_then(|l| l.provider_profile.as_ref())
            .map(
                |(id, v)| json!({"id":id,"source":v["chat_completion_source"],"model":v["model"]}),
            );
        let waiting_full = s
            .lease
            .as_ref()
            .is_some_and(|l| l.full_frontend && !l.full_ready);
        let Some(b) = s.browser_status(ip, tab, same, now)? else {
            return Err(json_response(
                200,
                json!({"state":"busy","csrf":Uuid::new_v4()}),
            ));
        };
        let issued = b.issue;
        let code = b.pending.as_ref().map(|(c, _)| c.clone());
        let csrf = b.csrf;
        let token = b.token;
        let state = if owner {
            if waiting_full { "pending" } else { "approved" }
        } else if busy {
            "busy"
        } else if b.pending.is_some() {
            "pending"
        } else if b.denied {
            "denied"
        } else {
            "idle"
        };
        let mut out = json_response(
            200,
            json!({"state":state,"code":code,"csrf":csrf,"fullProfile":profile,"remembered":known.is_some(),"paused":known.is_some()&&known==s.paused,"platform":if r.browser_name.starts_with("Android"){"android"}else{"ios"}}),
        );
        if !same {
            set_cookie(&mut out, token, secure, false);
        }
        if state == "approved"
            && let Some(proof) = issued
        {
            if known.is_none() {
                set_cookie(&mut out, proof, secure, true);
            } else if let Some(browser) = s.browsers.get_mut(&ip) {
                browser.issue = None;
            }
        }
        return Err(out);
    }
    let b = s
        .browsers
        .get_mut(&ip)
        .filter(|b| b.tab == tab && matches_cookie(r, b, secure))
        .ok_or_else(|| failure(403))?;
    if post && r.csrf.as_deref() != Some(b.csrf.to_string().as_str()) {
        return Err(failure(403));
    }
    if post && matches!(path, "/request" | "/request/full") && s.lease.is_none() {
        let full = path == "/request/full";
        if b.pending.is_some() && b.full_frontend != full {
            return Err(failure(409));
        }
        if b.pending.is_none() && full {
            b.device = cookie(r, secure, true)
                .map(super::devices::id)
                .filter(|id| s.devices.get(id).is_some_and(|d| d.secure == secure));
            b.name = b
                .device
                .as_ref()
                .and_then(|id| s.devices.get(id))
                .map(|d| d.name.clone())
                .unwrap_or_else(|| r.browser_name.into());
        }
        b.request(now)?;
        b.full_frontend = full;
        return Err(json_response(200, json!({})));
    }
    if !owner {
        return Err(failure(403));
    }
    if post && path == "/end" {
        s.release(false);
        return Err(json_response(200, json!({"state":"ending"})));
    }
    let l = s.lease.as_mut().ok_or_else(|| failure(403))?;
    if l.full_frontend {
        return Err(failure(403));
    }
    let (id, action) = if post && path == "/action" {
        parse_action(&r.body).ok_or_else(|| failure(400))?
    } else if !post && path.starts_with("/media/") {
        let id = path[7..].parse::<Uuid>().map_err(|_| failure(404))?;
        (Uuid::new_v4(), json!({"kind":"media","id":id}))
    } else {
        return Err(failure(404));
    };
    l.seen = now;
    let media = action["kind"] == "media";
    let rx = l.enqueue(id, action)?;
    if let Some(job) = l.pending.as_mut() {
        job.media = media;
        job.range = r.range.clone();
    }
    Ok(rx)
}

pub(super) async fn handle(weak: Weak<LanWeb>, instance: Uuid, r: WebRequest) -> WebResponse {
    let Some(host) = weak.upgrade() else {
        return failure(503);
    };
    let (rx, writer) = {
        let mut session = host.lock();
        match route(&mut session, instance, &r) {
            Err(reply) => return reply,
            Ok(rx) => (rx, session.lease.as_ref().map(|l| l.writer)),
        }
    };
    let reply = tokio::time::timeout(Duration::from_secs(120), rx).await;
    let mut session = host.lock();
    if session.instance != instance
        || session
            .lease
            .as_ref()
            .filter(|l| l.releasing.is_none())
            .map(|l| l.writer)
            != writer
    {
        return failure(403);
    }
    match reply {
        Ok(Ok(resp)) => resp,
        _ => {
            session.release(true);
            failure(504)
        }
    }
}

