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
const COOKIE: &str = "__Host-vt=";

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
        409 => "Refresh the current chat before retrying",
        429 => "Please try again later",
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

fn matches_browser(req: &WebRequest, b: &Browser, tab: Uuid) -> bool {
    b.tab == tab
        && req
            .cookie
            .as_deref()
            .unwrap_or("")
            .split(';')
            .filter_map(|s| s.trim().strip_prefix(COOKIE))
            .eq([b.token.to_string().as_str()])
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
    let owner = s
        .lease
        .as_ref()
        .is_some_and(|l| l.ip == ip && l.releasing.is_none());
    if !post && path == "/status" {
        let same = s
            .browsers
            .get(&ip)
            .is_some_and(|b| matches_browser(r, b, tab));
        if owner
            && same
            && let Some(lease) = s.lease.as_mut()
        {
            lease.seen = now;
        }
        let busy = s.lease.is_some();
        let Some(b) = s.browser_status(ip, tab, same, now)? else {
            return Err(json_response(
                200,
                json!({"state":"busy","csrf":Uuid::new_v4()}),
            ));
        };
        let state = if owner {
            "approved"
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
            json!({"state":state,"code":b.pending.as_ref().map(|(c,_)|c),"csrf":b.csrf}),
        );
        if !same {
            out.headers.push((
                "Set-Cookie".into(),
                format!(
                    "{COOKIE}{}; Secure; HttpOnly; SameSite=Strict; Path=/",
                    b.token
                ),
            ));
        }
        return Err(out);
    }
    let b = s
        .browsers
        .get_mut(&ip)
        .filter(|b| matches_browser(r, b, tab))
        .ok_or_else(|| failure(403))?;
    if post && r.csrf.as_deref() != Some(b.csrf.to_string().as_str()) {
        return Err(failure(403));
    }
    if post && path == "/request" && s.lease.is_none() {
        b.request(now)?;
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

