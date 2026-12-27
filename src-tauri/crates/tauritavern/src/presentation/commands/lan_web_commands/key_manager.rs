//! HTTPS-only top-level secret manager. No key mutations share the full web API.
use std::{
    sync::Weak,
    time::{Duration, Instant},
};

use serde::Deserialize;
use serde_json::json;
use tt_adapter_http::lan_web::{WebRequest, WebResponse};
use tt_application::services::secret_service::{SecretService, is_known_api_key};
use uuid::Uuid;

use super::{
    LanWeb,
    http::{failure, matches_cookie},
    session::Session,
};

const GRANT_TTL: Duration = Duration::from_secs(600);
const PAGE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../src/tauri/web-host/key-manager.html"
));
const SCRIPT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../src/tauri/web-host/key-manager.mjs"
));

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum KeyAction {
    List {
        key: String,
    },
    Add {
        key: String,
        label: String,
        value: String,
    },
    Replace {
        key: String,
        id: String,
        value: String,
    },
    Select {
        key: String,
        id: String,
    },
    Rename {
        key: String,
        id: String,
        label: String,
    },
    Delete {
        key: String,
        id: String,
    },
}

impl KeyAction {
    fn key(&self) -> &str {
        match self {
            Self::List { key }
            | Self::Add { key, .. }
            | Self::Replace { key, .. }
            | Self::Select { key, .. }
            | Self::Rename { key, .. }
            | Self::Delete { key, .. } => key,
        }
    }

    fn target(&self) -> Option<&str> {
        match self {
            Self::Replace { id, .. }
            | Self::Select { id, .. }
            | Self::Rename { id, .. }
            | Self::Delete { id, .. } => Some(id),
            _ => None,
        }
    }

    fn valid(&self) -> bool {
        fn label_ok(value: &str) -> bool {
            value.len() <= 240 && !value.chars().any(char::is_control)
        }
        fn value_ok(value: &str) -> bool {
            !value.trim().is_empty() && value.len() <= 8192 && !value.chars().any(char::is_control)
        }
        is_known_api_key(self.key())
            && match self {
                Self::Add { label, value, .. } => label_ok(label) && value_ok(value),
                Self::Replace { value, .. } => value_ok(value),
                Self::Rename { label, .. } => label_ok(label) && !label.trim().is_empty(),
                _ => true,
            }
    }
}

fn owner(session: &mut Session, instance: Uuid, request: &WebRequest) -> Option<Uuid> {
    let std::net::IpAddr::V4(ip) = request.peer else {
        return None;
    };
    session.expire(Instant::now());
    if session.instance != instance
        || !session.secure()
        || (request.method == "POST" && request.origin != session.origin)
        || !matches_cookie(request, session.browsers.get(&ip)?, true)
    {
        return None;
    }
    let lease = session.lease.as_mut().filter(|lease| {
        lease.ip == ip && lease.full_frontend && lease.full_ready && lease.releasing.is_none()
    })?;
    Some(lease.writer)
}

pub(super) async fn handle(
    service: &SecretService,
    weak: &Weak<LanWeb>,
    instance: Uuid,
    request: WebRequest,
) -> WebResponse {
    let Some(host) = weak.upgrade() else {
        return failure(503);
    };

    if request.path == "/key-manager" && request.method == "GET" {
        // Fetch and iframe requests never receive the grant. COOP separates
        // the top-level document from an opener running full-web plug-ins.
        if !request.top_level_navigation {
            return failure(403);
        }
        let grant = Uuid::new_v4();
        {
            let mut session = host.lock();
            if owner(&mut session, instance, &request).is_none() {
                return failure(403);
            }
            let lease = session.lease.as_mut().expect("owner verified");
            lease.key_manager_grant = Some((grant, Instant::now()));
            lease.seen = Instant::now();
        }
        let nonce = Uuid::new_v4().simple().to_string();
        let html = PAGE
            .replace("VT_KEY_GRANT", &grant.to_string())
            .replace("VT_SCRIPT_NONCE", &nonce)
            .replace("VT_KEY_SCRIPT", SCRIPT);
        return WebResponse {
            status: 200,
            content_type: "text/html; charset=utf-8".into(),
            headers: vec![
                ("Cross-Origin-Opener-Policy".into(), "same-origin".into()),
                (
                    "Content-Security-Policy".into(),
                    format!(
                        "default-src 'none'; script-src 'nonce-{nonce}'; style-src 'unsafe-inline'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'; object-src 'none'"
                    ),
                ),
            ],
            body: html.into_bytes(),
        };
    }
    if request.path != "/key-manager/api" || request.method != "POST" {
        return failure(403);
    }
    let writer = {
        let mut session = host.lock();
        let Some(writer) = owner(&mut session, instance, &request) else {
            return failure(403);
        };
        let lease = session.lease.as_mut().expect("owner verified");
        let valid = lease.key_manager_grant.is_some_and(|(grant, issued)| {
            issued.elapsed() < GRANT_TTL
                && request.csrf.as_deref() == Some(grant.to_string().as_str())
        });
        if !valid {
            return failure(403);
        }
        lease.seen = Instant::now();
        writer
    };
    if request.body.len() > 16 * 1024 {
        return failure(400);
    }
    let Ok(action) = serde_json::from_slice::<KeyAction>(&request.body) else {
        return failure(400);
    };
    if !action.valid() {
        return failure(400);
    }
    let key = action.key().to_owned();
    if !matches!(action, KeyAction::List { .. }) {
        let Ok(_guard) = host.begin_write(Some(writer.to_string().as_str())) else {
            return failure(403);
        };
        if let Some(id) = action.target() {
            let Ok(entries) = service.api_key_metadata(&key).await else {
                return failure(503);
            };
            if !entries.iter().any(|entry| entry.id == id) {
                return failure(404);
            }
        }
        let result = match action {
            KeyAction::Add { label, value, .. } => service
                .write_secret(
                    &key,
                    value.trim(),
                    (!label.trim().is_empty()).then(|| label.trim()),
                )
                .await
                .map(|_| ()),
            KeyAction::Replace { id, value, .. } => {
                service.replace_api_key_value(&key, &id, value.trim()).await
            }
            KeyAction::Select { id, .. } => service.rotate_secret(&key, &id).await,
            KeyAction::Rename { id, label, .. } => {
                service.rename_secret(&key, &id, label.trim()).await
            }
            KeyAction::Delete { id, .. } => service.delete_secret(&key, Some(&id)).await,
            KeyAction::List { .. } => unreachable!("list never mutates"),
        };
        if result.is_err() {
            return failure(503);
        }
        if let Some(lease) = host
            .lock()
            .lease
            .as_mut()
            .filter(|lease| lease.writer == writer)
        {
            lease.library_changed = true;
        }
    }
    let Ok(entries) = service.api_key_metadata(&key).await else {
        return failure(503);
    };
    {
        let mut session = host.lock();
        if owner(&mut session, instance, &request) != Some(writer) {
            return failure(403);
        }
    }
    WebResponse {
        status: 200,
        content_type: "application/json; charset=utf-8".into(),
        headers: vec![],
        body: json!({"keys": entries}).to_string().into_bytes(),
    }
}
