use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use tokio::sync::Mutex as AsyncMutex;
use tokio::time::Instant;
use tt_contracts::lan_discovery::{LanDiscoveredDevice, LanDiscoveryAnnouncement};
use tt_domain::errors::DomainError;
use tt_domain::models::lan_sync::validate_device_name;
use tt_ports::lan_discovery::{LanDeviceDiscovery, LanDiscoveryHost};
use ttsync_contract::peer::DeviceId;

#[cfg(any(target_os = "macos", target_os = "ios"))]
#[path = "peer_discovery/apple.rs"]
mod backend;
#[cfg(any(target_os = "windows", target_os = "linux", target_os = "android"))]
#[path = "peer_discovery/mdns.rs"]
mod backend;

const SERVICE_TYPE: &str = "_tauritavern._tcp";
const MAX_DEVICES: usize = 128;
const MAX_ADDRESSES_PER_DEVICE: usize = 8;
const DISCOVERY_WINDOW: Duration = Duration::from_millis(1200);

#[derive(Clone)]
pub struct LanPeerDiscovery {
    inner: Arc<DiscoveryInner>,
    #[cfg(test)]
    disable_multicast: bool,
}

struct DiscoveryInner {
    peers: Mutex<Vec<LanDiscoveredDevice>>,
    runtime: AsyncMutex<DiscoveryRuntime>,
    host: Arc<dyn LanDiscoveryHost>,
}

// An HTTPS listener owns only its announcement. Browsers and address resolvers
// are scoped to a single query, even when that announcement stays registered.
#[derive(Default)]
struct DiscoveryRuntime {
    local: Option<LanDiscoveryAnnouncement>,
    backend: Option<backend::Backend>,
    last_scan: Option<Instant>,
}

impl DiscoveryRuntime {
    fn backend(&mut self) -> Result<&mut backend::Backend, DomainError> {
        if self.backend.is_none() {
            self.backend = Some(backend::start()?);
        }
        Ok(self.backend.as_mut().expect("started discovery backend"))
    }

    async fn release(&mut self, host: &dyn LanDiscoveryHost) -> Result<(), DomainError> {
        let stopped = match self.backend.take() {
            Some(mut running) => running.stop().await,
            None => Ok(()),
        };
        stopped.and(host.set_enabled(false).await)
    }

    async fn announce(&mut self, host: &dyn LanDiscoveryHost) -> Result<(), DomainError> {
        let Some(device) = self.local.clone() else {
            return Ok(());
        };
        host.set_enabled(true).await?;
        let result = match self.backend() {
            Ok(backend) => backend.announce(&device).await,
            Err(error) => Err(error),
        };
        if result.is_err() {
            // Keep the desired registration so a mobile resume can retry it.
            return result.and(self.release(host).await);
        }
        Ok(())
    }
}

impl LanPeerDiscovery {
    pub fn new(host: Arc<dyn LanDiscoveryHost>) -> Self {
        Self {
            #[cfg(test)]
            disable_multicast: false,
            inner: Arc::new(DiscoveryInner {
                peers: Mutex::new(Vec::new()),
                runtime: AsyncMutex::new(DiscoveryRuntime::default()),
                host,
            }),
        }
    }

    /// Keep loopback tests on the paired endpoint, even when a connection fails.
    #[cfg(test)]
    pub(super) fn without_multicast(mut self) -> Self {
        self.disable_multicast = true;
        self
    }

    pub async fn set_local_device(
        &self,
        device: LanDiscoveryAnnouncement,
    ) -> Result<(), DomainError> {
        validate_announcement(&device)?;
        let mut runtime = self.inner.runtime.lock().await;
        runtime.local = Some(device);
        #[cfg(test)]
        if self.disable_multicast {
            return Ok(());
        }
        runtime.announce(self.inner.host.as_ref()).await
    }

    pub(super) async fn local_port(&self) -> Option<u16> {
        self.inner
            .runtime
            .lock()
            .await
            .local
            .as_ref()
            .map(|d| d.port)
    }

    pub fn snapshot(&self) -> Vec<LanDiscoveredDevice> {
        self.inner
            .peers
            .lock()
            .expect("LAN discovery peer lock")
            .clone()
    }

    pub fn candidate_urls(&self, device_id: &DeviceId) -> Vec<String> {
        self.urls(device_id, None)
    }

    pub(super) fn paired_urls(&self, device_id: &DeviceId, pin: &str) -> Vec<String> {
        self.urls(device_id, Some(pin))
    }

    fn urls(&self, device_id: &DeviceId, pin: Option<&str>) -> Vec<String> {
        self.inner
            .peers
            .lock()
            .expect("LAN discovery peer lock")
            .iter()
            .find(|device| {
                &device.device_id == device_id && pin.is_none_or(|pin| device.spki_sha256 == pin)
            })
            .map(|device| device.base_urls.clone())
            .unwrap_or_default()
    }

    pub async fn stop(&self) -> Result<(), DomainError> {
        let mut runtime = self.inner.runtime.lock().await;
        runtime.local = None;
        // A query queued before shutdown must not restart multicast afterward.
        runtime.last_scan = Some(Instant::now());
        self.inner.publish(Vec::new());
        runtime.release(self.inner.host.as_ref()).await
    }

    /// Refresh the advertisement and Android multicast access after resume.
    pub async fn refresh(&self) -> Result<(), DomainError> {
        #[cfg(test)]
        if self.disable_multicast {
            return Ok(());
        }
        let mut runtime = self.inner.runtime.lock().await;
        // A suspended iOS app can retain a Registration whose Bonjour service
        // has disappeared. Updating TXT alone does not recreate that service.
        #[cfg(target_os = "ios")]
        if runtime.local.is_some() {
            runtime.backend.take();
        }
        runtime.announce(self.inner.host.as_ref()).await
    }

    pub(super) async fn browse_once(&self) -> Result<(), DomainError> {
        #[cfg(test)]
        if self.disable_multicast {
            return Ok(());
        }
        let requested = Instant::now();
        let inner = self.inner.clone();
        // The caller's deadline can expire mid-query. Finish cleanup even then,
        // including stop_browse and releasing a browse-only Android lock.
        tokio::spawn(async move { inner.scan(requested).await })
            .await
            .map_err(discovery_error)?
    }
}

#[async_trait]
impl LanDeviceDiscovery for LanPeerDiscovery {
    async fn refresh_if_started(&self) -> Result<(), DomainError> {
        self.refresh().await
    }

    async fn set_device_name(&self, name: &str) -> Result<(), DomainError> {
        validate_device_name(name)?;
        let mut runtime = self.inner.runtime.lock().await;
        if let Some(device) = runtime.local.as_mut() {
            device.device_name = name.to_string();
            runtime.announce(self.inner.host.as_ref()).await?;
        }
        Ok(())
    }

    async fn discover_devices(&self) -> Result<Vec<LanDiscoveredDevice>, DomainError> {
        self.browse_once().await?;
        Ok(self.snapshot())
    }
}

impl DiscoveryInner {
    async fn scan(&self, requested: Instant) -> Result<(), DomainError> {
        let mut runtime = self.runtime.lock().await;
        if runtime.last_scan.is_some_and(|end| end >= requested) {
            // Concurrent callers can share the query that just finished.
            return Ok(());
        }
        let temporary = runtime.backend.is_none();
        let scan = Scan::new(
            runtime
                .local
                .as_ref()
                .map(|device| device.device_id.clone()),
        );
        self.host.set_enabled(true).await?;
        let result = match runtime.backend() {
            Ok(backend) => backend.browse(&scan).await,
            Err(error) => Err(error),
        };
        let result = if temporary || result.is_err() {
            // A failed stop_browse must never leave a background query running.
            let released = runtime.release(self.host.as_ref()).await;
            if runtime.local.is_some() {
                // A failed registration keeps its intent, even when this scan
                // had to create a fresh backend after a permission prompt.
                runtime.announce(self.host.as_ref()).await?;
            }
            result.and(released)
        } else {
            result
        };
        result?;
        runtime.last_scan = Some(Instant::now());
        self.publish(scan.snapshot());
        Ok(())
    }

    fn publish(&self, devices: Vec<LanDiscoveredDevice>) {
        let mut peers = self.peers.lock().expect("LAN discovery peer lock");
        if *peers != devices {
            *peers = devices.clone();
            drop(peers);
            self.host.publish_changed(devices);
        }
    }
}

// Build each snapshot from scratch. Silent peers disappear on the next query,
// and a fresh scan never emits an intermediate "all gone"/"arrived" cycle.
struct Scan {
    local_id: Option<DeviceId>,
    peers: Mutex<PeerDirectory>,
}

impl Scan {
    fn new(local_id: Option<DeviceId>) -> Self {
        Self {
            local_id,
            peers: Mutex::new(PeerDirectory::default()),
        }
    }

    fn update(&self, source: &str, device: Option<(LanDiscoveryAnnouncement, Vec<Ipv4Addr>)>) {
        let mut peers = self.peers.lock().expect("LAN discovery scan lock");
        peers.remove_source(source);
        if let Some((device, addresses)) = device
            && self.local_id.as_ref() != Some(&device.device_id)
        {
            peers.record(source, device, addresses);
        }
    }

    fn snapshot(&self) -> Vec<LanDiscoveredDevice> {
        self.peers
            .lock()
            .expect("LAN discovery scan lock")
            .snapshot()
    }
}

async fn within_window(
    browser: impl Future<Output = Result<(), DomainError>>,
) -> Result<(), DomainError> {
    tokio::time::timeout(DISCOVERY_WINDOW, browser)
        .await
        .unwrap_or(Ok(()))
}

fn discovery_error(error: impl std::fmt::Display) -> DomainError {
    DomainError::Transient(format!("LAN device discovery failed: {error}"))
}

fn txt_properties(device: &LanDiscoveryAnnouncement) -> Vec<(&'static str, Vec<u8>)> {
    // Two fixed halves preserve the existing 64-character name limit within TXT's 255-byte entries.
    let mut name = device.device_name.chars();
    let first: String = name.by_ref().take(32).collect();
    let second: String = name.collect();
    vec![
        ("v", b"2".to_vec()),
        ("id", device.device_id.as_str().as_bytes().to_vec()),
        ("name", first.into_bytes()),
        ("name2", second.into_bytes()),
        (
            "platform",
            device
                .platform
                .as_deref()
                .unwrap_or_default()
                .as_bytes()
                .to_vec(),
        ),
        ("spki", device.spki_sha256.as_bytes().to_vec()),
    ]
}

fn decode_device<'a>(
    port: u16,
    property: impl Fn(&str) -> Option<&'a [u8]>,
) -> Result<LanDiscoveryAnnouncement, DomainError> {
    let text = |key: &str| {
        std::str::from_utf8(property(key).unwrap_or_default()).map_err(|error| {
            DomainError::InvalidData(format!("Invalid LAN discovery {key}: {error}"))
        })
    };
    if text("v")? != "2" {
        return Err(DomainError::InvalidData(
            "Unsupported LAN discovery version".to_string(),
        ));
    }
    let platform = text("platform")?;
    let device = LanDiscoveryAnnouncement {
        device_id: DeviceId::new(text("id")?.to_string())
            .map_err(|error| DomainError::InvalidData(error.to_string()))?,
        device_name: format!("{}{}", text("name")?, text("name2")?),
        platform: (!platform.is_empty()).then(|| platform.to_string()),
        port,
        spki_sha256: text("spki")?.to_string(),
    };
    validate_announcement(&device)?;
    Ok(device)
}

pub(crate) fn validate_announcement(device: &LanDiscoveryAnnouncement) -> Result<(), DomainError> {
    validate_device_name(&device.device_name)?;
    if device.port == 0
        || device
            .platform
            .as_ref()
            .is_some_and(|value| value.len() > 32 || !value.is_ascii())
        || device.spki_sha256.len() != 43
        || !device
            .spki_sha256
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err(DomainError::InvalidData(
            "Invalid LAN discovery announcement".to_string(),
        ));
    }
    Ok(())
}

#[derive(Default)]
struct PeerDirectory {
    devices: HashMap<DeviceId, SeenDevice>,
}

struct SeenDevice {
    device_name: String,
    platform: Option<String>,
    spki_sha256: String,
    sources: HashMap<String, Vec<String>>,
}

impl PeerDirectory {
    fn record(&mut self, source: &str, device: LanDiscoveryAnnouncement, addresses: Vec<Ipv4Addr>) {
        let mut base_urls = addresses
            .into_iter()
            .filter(|ip| !ip.is_unspecified() && !ip.is_multicast() && !ip.is_broadcast())
            .map(|ip| format!("https://{ip}:{}", device.port))
            .collect::<Vec<_>>();
        base_urls.sort_unstable();
        base_urls.dedup();
        base_urls.truncate(MAX_ADDRESSES_PER_DEVICE);
        if base_urls.is_empty()
            || (self.devices.len() == MAX_DEVICES && !self.devices.contains_key(&device.device_id))
        {
            return;
        }
        let peer = self
            .devices
            .entry(device.device_id)
            .or_insert_with(|| SeenDevice {
                device_name: device.device_name.clone(),
                platform: device.platform.clone(),
                spki_sha256: device.spki_sha256.clone(),
                sources: HashMap::new(),
            });
        if peer.spki_sha256 != device.spki_sha256 {
            // Never merge an address advertised under a different pin into
            // the candidates for a paired device with the same public ID.
            peer.sources.clear();
        }
        peer.device_name = device.device_name;
        peer.platform = device.platform;
        peer.spki_sha256 = device.spki_sha256;
        peer.sources.insert(source.to_string(), base_urls);
    }

    fn remove_source(&mut self, source: &str) {
        // Scan at most 128 peers instead of maintaining a second source-to-device index.
        self.devices.retain(|_, peer| {
            peer.sources.remove(source);
            !peer.sources.is_empty()
        });
    }

    fn snapshot(&self) -> Vec<LanDiscoveredDevice> {
        let mut devices = self
            .devices
            .iter()
            .map(|(device_id, peer)| {
                let mut base_urls = peer.sources.values().flatten().cloned().collect::<Vec<_>>();
                base_urls.sort_unstable();
                base_urls.dedup();
                base_urls.truncate(MAX_ADDRESSES_PER_DEVICE);
                LanDiscoveredDevice {
                    device_id: device_id.clone(),
                    device_name: peer.device_name.clone(),
                    platform: peer.platform.clone(),
                    base_urls,
                    spki_sha256: peer.spki_sha256.clone(),
                }
            })
            .collect::<Vec<_>>();
        devices.sort_by(|a, b| a.device_id.as_str().cmp(b.device_id.as_str()));
        devices
    }
}

#[cfg(test)]
mod tests;
