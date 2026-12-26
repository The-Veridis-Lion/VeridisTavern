use mdns_sd::{
    DaemonEvent, IfKind, Receiver, ServiceDaemon, ServiceEvent, ServiceInfo, TxtProperty,
};
use tt_contracts::lan_discovery::LanDiscoveryAnnouncement;
use tt_domain::errors::DomainError;

use super::{SERVICE_TYPE, Scan, decode_device, discovery_error, txt_properties, within_window};

pub(super) struct Backend {
    daemon: ServiceDaemon,
    monitor: Receiver<DaemonEvent>,
}

pub(super) fn start() -> Result<Backend, DomainError> {
    let daemon = ServiceDaemon::new().map_err(discovery_error)?;
    let monitor = match daemon.monitor() {
        Ok(monitor) => monitor,
        Err(error) => {
            let _ = daemon.shutdown();
            return Err(discovery_error(error));
        }
    };
    let backend = Backend { daemon, monitor };
    // The existing HTTPS listener and return-address selection use IPv4.
    backend
        .daemon
        .disable_interface(vec![IfKind::IPv6, IfKind::LoopbackV4])
        .map_err(discovery_error)?;
    Ok(backend)
}

impl Backend {
    pub(super) async fn browse(&mut self, scan: &Scan) -> Result<(), DomainError> {
        let name = format!("{SERVICE_TYPE}.local.");
        let events = self.daemon.browse(&name).map_err(discovery_error)?;
        let result = within_window(async {
            loop {
                // A permanently readable event queue must yield to the deadline.
                tokio::task::coop::consume_budget().await;
                tokio::select! {
                    result = events.recv_async() => {
                        match result.map_err(discovery_error)? {
                            ServiceEvent::ServiceResolved(service) => {
                                let device = decode_device(service.get_port(), |key| service.get_property_val(key).flatten());
                                let addresses = service.get_addresses_v4().into_iter().collect();
                                scan.update(service.get_fullname(), device.ok().map(|device| (device, addresses)));
                            }
                            ServiceEvent::ServiceRemoved(_, name) => scan.update(&name, None),
                            _ => {}
                        }
                    }
                    result = self.monitor.recv_async() => {
                        if let DaemonEvent::Error(_) = result.map_err(discovery_error)? {
                            // One interface failing does not invalidate the others.
                            tracing::warn!("LAN mDNS interface unavailable");
                        }
                    }
                }
            }
        }).await;
        // Dropping the receiver does not cancel mdns-sd's recurring queries.
        result.and(self.daemon.stop_browse(&name).map_err(discovery_error))
    }

    pub(super) async fn announce(
        &mut self,
        device: &LanDiscoveryAnnouncement,
    ) -> Result<(), DomainError> {
        let properties = txt_properties(device)
            .iter()
            .map(|(key, value)| TxtProperty::from((*key, value.as_slice())))
            .collect::<Vec<_>>();
        let service = ServiceInfo::new(
            &format!("{SERVICE_TYPE}.local."),
            device.device_id.as_str(),
            &format!("tt-{}.local.", device.device_id.as_str()),
            (),
            device.port,
            properties,
        )
        .map_err(discovery_error)?
        .enable_addr_auto();
        self.daemon.register(service).map_err(discovery_error)
    }

    pub(super) async fn stop(&mut self) -> Result<(), DomainError> {
        self.daemon
            .shutdown()
            .map_err(discovery_error)?
            .recv_async()
            .await
            .map_err(discovery_error)?;
        Ok(())
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        let _ = self.daemon.shutdown();
    }
}
