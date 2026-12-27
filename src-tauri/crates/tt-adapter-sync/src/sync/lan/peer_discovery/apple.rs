use std::collections::{HashMap, HashSet};
use std::time::Duration;

use async_dnssd::{
    BrowseData, BrowseResult, BrowsedFlags, RegisterData, Registration, ResolveResult,
    ResolvedHostFlags, ScopedSocketAddr, TxtRecord,
};
use futures_util::future::{AbortHandle, Abortable};
use futures_util::stream::FuturesUnordered;
use futures_util::{StreamExt, TryStreamExt};
use tt_contracts::lan_discovery::LanDiscoveryAnnouncement;
use tt_domain::errors::DomainError;

use super::{
    MAX_DEVICES, SERVICE_TYPE, Scan, decode_device, discovery_error, txt_properties, within_window,
};

pub(super) struct Backend {
    registration: Option<(u16, Registration)>,
}

pub(super) fn start() -> Result<Backend, DomainError> {
    Ok(Backend { registration: None })
}

impl Backend {
    pub(super) async fn browse(&mut self, scan: &Scan) -> Result<(), DomainError> {
        // Dropping the window also drops every outstanding Bonjour resolve.
        within_window(browse(scan)).await
    }

    pub(super) async fn announce(
        &mut self,
        device: &LanDiscoveryAnnouncement,
    ) -> Result<(), DomainError> {
        let mut txt = TxtRecord::new();
        for (key, value) in txt_properties(device) {
            txt.set_value(key.as_bytes(), &value)
                .map_err(|error| discovery_error(format!("{error:?}")))?;
        }
        if let Some((port, registration)) = &self.registration
            && *port == device.port
        {
            return registration
                .get_default_txt_record()
                .update_record(txt.rdata(), 0)
                .map_err(discovery_error);
        }
        self.registration = None;
        let registering = async_dnssd::register_extended(
            SERVICE_TYPE,
            device.port,
            RegisterData {
                name: Some(device.device_id.as_str()),
                domain: Some("local."),
                txt: txt.rdata(),
                ..Default::default()
            },
        )
        .map_err(discovery_error)?;
        // A permission prompt or failed registration must not hold up the HTTPS server.
        let (registration, _) = tokio::time::timeout(Duration::from_secs(3), registering)
            .await
            .map_err(|_| discovery_error("Timed out announcing this device"))?
            .map_err(discovery_error)?;
        self.registration = Some((device.port, registration));
        Ok(())
    }

    pub(super) async fn stop(&mut self) -> Result<(), DomainError> {
        self.registration = None;
        Ok(())
    }
}

async fn browse(scan: &Scan) -> Result<(), DomainError> {
    let mut browser = async_dnssd::browse_extended(
        SERVICE_TYPE,
        BrowseData {
            domain: Some("local."),
            ..Default::default()
        },
    );
    let mut handles = HashMap::<String, AbortHandle>::new();
    let mut services = FuturesUnordered::new();
    loop {
        tokio::task::coop::consume_budget().await;
        tokio::select! {
            result = browser.try_next() => {
                let service = result.map_err(discovery_error)?
                    .ok_or_else(|| discovery_error("Bonjour browser stopped"))?;
                let source = format!("{}@{}", service.service_name, service.interface.into_raw());
                if !service.flags.contains(BrowsedFlags::ADD) {
                    if let Some(handle) = handles.remove(&source) {
                        handle.abort();
                    }
                    scan.update(&source, None);
                } else if !handles.contains_key(&source) && handles.len() < MAX_DEVICES {
                    let (handle, registration) = AbortHandle::new_pair();
                    handles.insert(source.clone(), handle);
                    services.push(Abortable::new(async move {
                        let result = watch_service(service, &source, scan).await;
                        (source, result)
                    }, registration));
                }
            }
            Some(result) = services.next(), if !services.is_empty() => {
                if let Ok((source, result)) = result {
                    handles.remove(&source);
                    scan.update(&source, None);
                    if result.is_err() {
                        tracing::warn!("Cannot resolve Bonjour service");
                    }
                }
            }
        }
    }
}

async fn watch_service(
    service: BrowseResult,
    source: &str,
    scan: &Scan,
) -> Result<(), DomainError> {
    let mut resolving = service.resolve();
    let mut resolved = resolving
        .try_next()
        .await
        .map_err(discovery_error)?
        .ok_or_else(|| discovery_error("Bonjour service resolution stopped"))?;
    let mut device = decode_resolved(&resolved)?;
    let mut addresses = resolved.resolve_socket_address();
    let mut ips = HashSet::new();
    loop {
        tokio::task::coop::consume_budget().await;
        tokio::select! {
            result = resolving.try_next() => {
                let next = result.map_err(discovery_error)?
                    .ok_or_else(|| discovery_error("Bonjour service resolution stopped"))?;
                device = decode_resolved(&next)?;
                if next.host_target != resolved.host_target || next.port != resolved.port {
                    ips.clear();
                    addresses = next.resolve_socket_address();
                }
                resolved = next;
            }
            result = addresses.try_next() => {
                let address = result.map_err(discovery_error)?
                    .ok_or_else(|| discovery_error("Bonjour address resolution stopped"))?;
                let ScopedSocketAddr::V4 { address: ip, .. } = address.address else { continue };
                if address.flags.contains(ResolvedHostFlags::ADD) {
                    ips.insert(ip);
                } else {
                    ips.remove(&ip);
                }
            }
        }
        scan.update(
            source,
            Some((device.clone(), ips.iter().copied().collect())),
        );
    }
}

fn decode_resolved(service: &ResolveResult) -> Result<LanDiscoveryAnnouncement, DomainError> {
    let txt = TxtRecord::parse(&service.txt)
        .ok_or_else(|| DomainError::InvalidData("Invalid Bonjour TXT record".to_string()))?;
    decode_device(service.port, |key| txt.get(key.as_bytes()).flatten())
}
