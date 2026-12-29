use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use tt_ports::database::DatabaseFileAccess;

use async_trait::async_trait;
use tokio::sync::Mutex;

use crate::sync::lan::continuity::Continuity;
use crate::sync::lan::peer_discovery::LanPeerDiscovery;
use crate::sync::lan::server::{LanSyncServerHandle, spawn_with_continuity};
use crate::sync::lan::store::LanPeerStore;
use tt_contracts::lan_discovery::LanDiscoveryAnnouncement;
use tt_domain::errors::DomainError;
use tt_ports::lan_sync::{
    LanInboundRequestHandler, LanServerControl, LanServerEvents, LanServerInfo,
};

pub struct AxumLanServerControl {
    sync_root: PathBuf,
    store: LanPeerStore,
    inbound: Arc<dyn LanInboundRequestHandler>,
    events: Arc<dyn LanServerEvents>,
    discovery: LanPeerDiscovery,
    server: Mutex<Option<LanSyncServerHandle>>,
    database: Arc<dyn DatabaseFileAccess>,
    continuity: Option<Arc<Continuity>>,
}

impl AxumLanServerControl {
    pub fn new(
        sync_root: PathBuf,
        store: LanPeerStore,
        inbound: Arc<dyn LanInboundRequestHandler>,
        events: Arc<dyn LanServerEvents>,
        discovery: LanPeerDiscovery,
        database: Arc<dyn DatabaseFileAccess>,
    ) -> Self {
        Self {
            database,
            sync_root,
            store,
            inbound,
            events,
            discovery,
            server: Mutex::new(None),
            continuity: None,
        }
    }

    pub fn with_continuity(mut self, continuity: Arc<Continuity>) -> Self {
        self.continuity = Some(continuity);
        self
    }

    async fn ensure_listening(
        &self,
        server: &mut Option<LanSyncServerHandle>,
        port: u16,
    ) -> Result<LanServerInfo, DomainError> {
        let identity = self.store.load_or_create_identity().await?;
        if let Some(handle) = server.as_mut() {
            // axum-server retries accept errors internally. Even an unfinished
            // task can have lost its socket while iOS suspended the app.
            if handle.is_running() {
                let client = super::transport::pinned_client(&handle.spki_sha256, "VeridisTavern")?;
                let address = format!("https://127.0.0.1:{}", handle.addr.port());
                if super::transport::verified_origin(
                    &client,
                    address,
                    &handle.spki_sha256,
                    &identity.device_id,
                )
                .await
                .is_ok()
                {
                    return Ok(handle.info());
                }
                handle.retire().await;
            }
            tracing::warn!("Restoring unavailable LAN listener on port {port}");
        }

        let addr = SocketAddr::from((Ipv4Addr::UNSPECIFIED, port));
        let handle = spawn_with_continuity(
            addr,
            self.sync_root.clone(),
            self.store.clone(),
            self.inbound.clone(),
            self.events.clone(),
            self.database.clone(),
            self.continuity.clone(),
        )
        .await?;
        let info = handle.info();
        *server = Some(handle);
        tracing::info!("LAN listener ready on port {}", info.port);
        if let Err(error) = self
            .discovery
            .set_local_device(LanDiscoveryAnnouncement {
                device_id: identity.device_id,
                device_name: identity.device_name,
                platform: Some(identity.platform),
                port: info.port,
                spki_sha256: info.spki_sha256.clone(),
            })
            .await
        {
            tracing::warn!("LAN HTTPS server is running, but discovery is unavailable: {error}");
        }
        Ok(info)
    }
}

#[async_trait]
impl LanServerControl for AxumLanServerControl {
    async fn start(&self, port: u16) -> Result<LanServerInfo, DomainError> {
        let mut server = self.server.lock().await;
        self.ensure_listening(&mut server, port).await
    }

    async fn recover_if_started(&self) -> Result<(), DomainError> {
        // A deliberately stopped listener has no slot. Never turn it back on.
        let mut server = self.server.lock().await;
        if let Some(port) = server.as_ref().map(|s| s.addr.port()) {
            self.ensure_listening(&mut server, port).await?;
        }
        Ok(())
    }

    async fn stop(&self) -> Result<(), DomainError> {
        let mut server = self.server.lock().await;
        if let Some(mut handle) = server.take()
            && handle.is_running()
        {
            handle.retire().await;
        }
        if let Err(error) = self.discovery.stop().await {
            tracing::warn!("Failed to release LAN discovery resources: {error}");
        }
        Ok(())
    }

    async fn running_info(&self) -> Option<LanServerInfo> {
        self.server
            .lock()
            .await
            .as_ref()
            .filter(|s| s.is_running())
            .map(LanSyncServerHandle::info)
    }
}
