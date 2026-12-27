//! Read-only continuity requests over the paired LAN peer's HTTPS session.

use std::time::Duration;

use reqwest::{Client, Response, StatusCode, header};
use serde::{Deserialize, Serialize};
use tt_domain::errors::DomainError;
use tt_domain::models::lan_sync::{LanSyncIdentity, LanSyncPairedDevice};
use ttsync_contract::canonical::CanonicalRequest;
use ttsync_contract::peer::DeviceId;
use ttsync_contract::session::{
    HEADER_DEVICE_ID, HEADER_NONCE, HEADER_SIGNATURE, HEADER_TIMESTAMP_MS, SessionOpenRequest,
    SessionOpenResponse,
};
use ttsync_core::crypto::{random_base64url, sha256_base64url, sign_ed25519_b64url};
use ttsync_http::client::{build_pinned_rustls_config, validate_https_origin};
use url::Url;

use super::LanStatusResponse;
use super::client::{locate_peer, validate_peer_status};
use super::continuity::{FileRequest, Manifest};
use super::peer_discovery::LanPeerDiscovery;
use super::store::LanPeerStore;
use crate::sync_transfer::now_ms;

pub(super) const MANIFEST_PATH: &str = "/v2/lan/continuity/manifest";
pub(super) const FILE_PATH: &str = "/v2/lan/continuity/file";
pub(super) const SESSION_PATH: &str = "/v2/session/open";
pub(super) const MANIFEST_LIMIT: usize = 16 * 1024 * 1024;
// One frame tag and up to four bytes for the length of a replacement header.
pub(super) const FILE_LIMIT: usize = 128 * 1024 * 1024 + 5;
pub(super) const VERIFIED_PAIR_PATH: &str = "/v2/lan/pair/verified";
pub(super) const CONTROL_LIMIT: usize = 64 * 1024;
pub(super) const JSON: &str = "application/json";
pub(super) const BINARY: &str = "application/octet-stream";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ManifestRequest {
    pub reciprocal: bool,
    pub chats: bool,
    pub characters: bool,
}

pub(super) struct Remote {
    store: LanPeerStore,
    paired: LanSyncPairedDevice,
    client: Client,
    origin: Url,
    session: SessionOpenResponse,
}

impl Remote {
    pub async fn connect(
        store: &LanPeerStore,
        discovery: &LanPeerDiscovery,
        peer: &DeviceId,
        product_user_agent: &str,
    ) -> Result<Self, DomainError> {
        let paired = readable_peer(store, peer).await?;
        let client = pinned_client(&paired.spki_sha256, product_user_agent)?;
        let pin = &paired.spki_sha256;
        let http = &client;
        let (origin, _) = locate_peer(&paired, discovery, false, |address| async move {
            validate_https_origin(&address).map_err(|_| denied())?;
            let mut origin = Url::parse(&address).map_err(|_| denied())?;
            origin.set_path("/v2/status");
            let response = http
                .get(origin.clone())
                .timeout(Duration::from_secs(2))
                .send()
                .await
                .map_err(|_| unavailable())?;
            let body = read_limited(response, JSON, CONTROL_LIMIT).await?;
            let status: LanStatusResponse = serde_json::from_slice(&body).map_err(|_| invalid())?;
            validate_peer_status(&status, Some(peer))?;
            if !status.status.ok || status.status.spki_sha256.as_ref() != Some(pin) {
                return Err(denied());
            }
            origin.set_path("/");
            Ok(origin)
        })
        .await?;
        let identity = store
            .load_or_create_identity()
            .await
            .map_err(|_| denied())?;
        let session = open_session(&client, &origin, &identity).await?;
        let remote = Self {
            store: store.clone(),
            paired,
            client,
            origin,
            session,
        };
        remote.check_access().await?;
        Ok(remote)
    }

    #[cfg(test)]
    pub async fn manifest(&self, reciprocal: bool) -> Result<Manifest, DomainError> {
        self.selected_manifest(reciprocal, true, true).await
    }

    pub async fn selected_manifest(
        &self,
        reciprocal: bool,
        chats: bool,
        characters: bool,
    ) -> Result<Manifest, DomainError> {
        let body = self
            .read(
                MANIFEST_PATH,
                &ManifestRequest {
                    reciprocal,
                    chats,
                    characters,
                },
                JSON,
                MANIFEST_LIMIT,
            )
            .await?;
        serde_json::from_slice(&body).map_err(|_| invalid())
    }

    pub async fn file(&self, request: FileRequest) -> Result<Vec<u8>, DomainError> {
        self.read(FILE_PATH, &request, BINARY, FILE_LIMIT).await
    }

    async fn check_access(&self) -> Result<(), DomainError> {
        let current = readable_peer(&self.store, &self.paired.grant.device_id).await?;
        if !self.session.granted_permissions.read
            || self.session.expires_at_ms <= now_ms()
            || current.spki_sha256 != self.paired.spki_sha256
            || current.grant.public_key != self.paired.grant.public_key
            || current.grant.paired_at_ms != self.paired.grant.paired_at_ms
        {
            return Err(denied());
        }
        Ok(())
    }

    async fn read(
        &self,
        path: &str,
        request: &impl Serialize,
        content_type: &str,
        limit: usize,
    ) -> Result<Vec<u8>, DomainError> {
        self.check_access().await?;
        let response = self
            .client
            .post(self.origin.join(path).map_err(|_| invalid())?)
            .bearer_auth(self.session.session_token.as_str())
            .json(request)
            .send()
            .await
            .map_err(|_| unavailable())?;
        let body = read_limited(response, content_type, limit).await?;
        self.check_access().await?;
        Ok(body)
    }
}

async fn readable_peer(
    store: &LanPeerStore,
    peer: &DeviceId,
) -> Result<LanSyncPairedDevice, DomainError> {
    let paired = store.get_paired_device(peer).await.map_err(|_| denied())?;
    if !paired.grant.permissions.read || paired.spki_sha256.is_empty() {
        return Err(denied());
    }
    Ok(paired)
}

// SyncClientOptions does not expose redirect policy. Keep the native TT-Sync
// verifier and signed session contract, including for the initial probe.
pub(super) fn pinned_client(pin: &str, user_agent: &str) -> Result<Client, DomainError> {
    super::server::install_rustls_crypto_provider();
    let mut tls = build_pinned_rustls_config(pin).map_err(|_| denied())?;
    tls.alpn_protocols = vec![b"http/1.1".to_vec()];
    Client::builder()
        .tls_backend_preconfigured(tls)
        .http1_only()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(120))
        .user_agent(user_agent)
        .build()
        .map_err(|_| unavailable())
}

async fn open_session(
    client: &Client,
    origin: &Url,
    identity: &LanSyncIdentity,
) -> Result<SessionOpenResponse, DomainError> {
    let body = serde_json::to_vec(&SessionOpenRequest {
        device_id: identity.device_id.clone(),
    })
    .map_err(|_| invalid())?;
    let timestamp = now_ms();
    let nonce = random_base64url(12);
    let request = CanonicalRequest::new(
        identity.device_id.clone(),
        timestamp,
        nonce.clone(),
        "POST".into(),
        SESSION_PATH.into(),
        sha256_base64url(&body),
    )
    .map_err(|_| denied())?;
    let signature =
        sign_ed25519_b64url(&identity.ed25519_seed, &request.to_bytes()).map_err(|_| denied())?;
    let mut signature = header::HeaderValue::from_str(&signature).map_err(|_| denied())?;
    signature.set_sensitive(true);
    let response = client
        .post(origin.join(SESSION_PATH).map_err(|_| invalid())?)
        .timeout(Duration::from_secs(10))
        .header(HEADER_DEVICE_ID, identity.device_id.as_str())
        .header(HEADER_TIMESTAMP_MS, timestamp)
        .header(HEADER_NONCE, nonce)
        .header(HEADER_SIGNATURE, signature)
        .header(header::CONTENT_TYPE, JSON)
        .body(body)
        .send()
        .await
        .map_err(|_| unavailable())?;
    let body = read_limited(response, JSON, CONTROL_LIMIT).await?;
    serde_json::from_slice(&body).map_err(|_| invalid())
}

pub(super) async fn read_limited(
    mut response: Response,
    content_type: &str,
    limit: usize,
) -> Result<Vec<u8>, DomainError> {
    match response.status() {
        StatusCode::OK => {}
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => return Err(denied()),
        StatusCode::CONFLICT => {
            return Err(DomainError::Conflict("Continuity data changed".into()));
        }
        StatusCode::NOT_FOUND => {
            return Err(DomainError::NotFound("Continuity unavailable".into()));
        }
        status
            if status.is_server_error()
                || matches!(
                    status,
                    StatusCode::TOO_MANY_REQUESTS | StatusCode::REQUEST_TIMEOUT
                ) =>
        {
            return Err(unavailable());
        }
        _ => return Err(invalid()),
    }
    if response
        .headers()
        .get(header::CONTENT_TYPE)
        .map(|v| v.as_bytes())
        != Some(content_type.as_bytes())
        || response
            .content_length()
            .is_some_and(|len| len > limit as u64)
    {
        return Err(invalid());
    }
    let mut bytes = Vec::with_capacity(response.content_length().unwrap_or(0) as usize);
    while let Some(chunk) = response.chunk().await.map_err(|_| unavailable())? {
        if chunk.len() > limit - bytes.len() {
            return Err(invalid());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

fn denied() -> DomainError {
    DomainError::AuthenticationError("Continuity access denied".into())
}

fn invalid() -> DomainError {
    DomainError::InvalidData("Invalid continuity response".into())
}

fn unavailable() -> DomainError {
    DomainError::Transient("Cannot reach continuity peer".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stream(status: StatusCode) -> Response {
        let body = axum::body::Body::from("private").into_data_stream();
        axum::http::Response::builder()
            .status(status)
            .header(header::CONTENT_TYPE, BINARY)
            .body(reqwest::Body::wrap_stream(body))
            .unwrap()
            .into()
    }

    #[tokio::test]
    async fn unknown_lengths_obey_the_same_inclusive_limit() {
        let body = stream(StatusCode::OK);
        assert_eq!(body.content_length(), None);
        assert_eq!(read_limited(body, BINARY, 7).await.unwrap(), b"private");
        assert!(
            read_limited(stream(StatusCode::OK), BINARY, 6)
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn never_accept_redirects_or_echo_remote_error_text() {
        for status in [
            StatusCode::TEMPORARY_REDIRECT,
            StatusCode::FORBIDDEN,
            StatusCode::NOT_FOUND,
        ] {
            let error = read_limited(stream(status), BINARY, 7).await.unwrap_err();
            assert!(!error.to_string().contains("private"));
        }
        assert!(read_limited(stream(StatusCode::OK), JSON, 7).await.is_err());
    }
}
