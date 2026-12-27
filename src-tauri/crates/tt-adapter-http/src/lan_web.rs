//! Explicit, single-interface HTTP or HTTPS transport. Browser permissions live in the host.
pub mod capability;
pub mod frontend_assets;
mod identity;
mod request;
mod tls;

pub use identity::{PreparedCertificate, lookup_certificate, prepare_certificate};

use std::{
    convert::Infallible,
    io::ErrorKind,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::PathBuf,
    sync::Arc,
    time::Duration,
};

use axum_server::{accept::Accept, tls_rustls::RustlsAcceptor};
use hyper::{server::conn::http1, service::service_fn};
use hyper_util::rt::{TokioIo, TokioTimer};
use if_addrs::{IfAddr, Ifv4Addr, Interface};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    net::{TcpListener, TcpStream},
    sync::broadcast,
    task::{AbortHandle, JoinSet},
    time::{interval, timeout},
};
use x509_parser::certificate::Validity;

const MAX_CONNECTIONS: usize = 32;

pub struct WebConfig {
    pub address: Ipv4Addr,
    pub port: u16,
    pub certificate: PathBuf,
    pub private_key: PathBuf,
    pub trusted_ca: PathBuf,
    pub prepared: Option<PreparedCertificate>,
}

pub struct WebRequest {
    pub peer: IpAddr,
    pub method: String,
    pub path: String,
    pub origin: Option<String>,
    pub cookie: Option<String>,
    pub csrf: Option<String>,
    pub tab: Option<String>,
    pub from_frontend: bool,
    pub top_level_navigation: bool,
    pub browser_name: &'static str,
    pub range: Option<String>,
    pub body: Vec<u8>,
}

pub struct WebResponse {
    pub status: u16,
    pub content_type: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

pub struct WebServer {
    task: AbortHandle,
    disconnect: broadcast::Sender<IpAddr>,
}

impl WebServer {
    pub fn stop(&self) {
        self.task.abort();
    }

    /// Revoke permissions in the host before dropping the peer's open connections.
    pub fn disconnect(&self, ip: IpAddr) {
        let _ = self.disconnect.send(ip);
    }
}

impl Drop for WebServer {
    fn drop(&mut self) {
        self.stop();
    }
}

struct Endpoint {
    authority: String,
    origin: String,
    dates: Vec<Validity>,
    static_cache: Arc<request::StaticCache>,
}

impl Endpoint {
    fn new(address: SocketAddr, secure: bool, dates: Vec<Validity>) -> Self {
        let (scheme, default_port) = if secure { ("https", 443) } else { ("http", 80) };
        let authority = if address.port() == default_port {
            address.ip().to_string()
        } else {
            address.to_string()
        };
        Self {
            origin: format!("{scheme}://{authority}"),
            authority,
            dates,
            static_cache: Arc::default(),
        }
    }

    fn valid(&self) -> bool {
        self.dates.iter().all(Validity::is_valid)
    }
}

fn interfaces() -> Result<Vec<Interface>, String> {
    let mut interfaces =
        if_addrs::get_if_addrs().map_err(|e| format!("Cannot inspect LAN adapters: {e}"))?;
    interfaces.retain(|i| {
        i.is_oper_up() && !i.is_p2p()
            && matches!(&i.addr, IfAddr::V4(v4) if v4.ip.is_private() && (1..=30).contains(&v4.prefixlen))
    });
    Ok(interfaces)
}

// Binding a single local IP does not exclude traffic routed from a different
// private network. Check the actual socket peer against this adapter's prefix.
fn local_peer(lan: &Ifv4Addr, peer: IpAddr) -> bool {
    let IpAddr::V4(ip) = peer else { return false };
    if !ip.is_private() || ip == lan.ip || !(1..=30).contains(&lan.prefixlen) {
        return false;
    }
    let mask = u32::MAX << (32 - lan.prefixlen);
    let network = u32::from(lan.ip) & mask;
    let remote = u32::from(ip);
    remote & mask == network && remote != network && remote != (network | !mask)
}

pub fn private_ipv4_addresses() -> Result<Vec<Ipv4Addr>, String> {
    let mut addresses: Vec<_> = interfaces()?
        .into_iter()
        .filter_map(|i| match i.ip() {
            IpAddr::V4(ip) => Some(ip),
            IpAddr::V6(_) => None,
        })
        .collect();
    addresses.sort_unstable();
    addresses.dedup();
    Ok(addresses)
}

async fn selected_interface(address: Ipv4Addr) -> Result<Interface, String> {
    tokio::task::spawn_blocking(move || {
        let mut matches = interfaces()?.into_iter().filter(|i| i.ip() == address);
        let interface = matches
            .next()
            .ok_or_else(|| format!("LAN address {address} is unavailable"))?;
        if matches.next().is_some() {
            return Err(format!("Multiple adapters share LAN address {address}"));
        }
        Ok(interface)
    })
    .await
    .map_err(|e| format!("Cannot check LAN adapter: {e}"))?
}

/// The approved IP must still belong to the same adapter and subnet.
pub async fn private_network(address: Ipv4Addr) -> Result<(String, u8), String> {
    let adapter = selected_interface(address).await?;
    let IfAddr::V4(v4) = adapter.addr else {
        return Err("Select a private IPv4 LAN adapter".into());
    };
    Ok((adapter.name, v4.prefixlen))
}

/// Start only after verifying an explicit CA, server identity and a live private address.
/// A runtime failure tears down the listener and connections before notifying the host.
pub async fn start<F, Fut>(
    config: WebConfig,
    handler: F,
    on_failure: impl FnOnce(String) + Send + 'static,
) -> Result<WebServer, String>
where
    F: Fn(WebRequest) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = WebResponse> + Send + 'static,
{
    validate_address(config.address, config.port)?;
    let interface = selected_interface(config.address).await?;
    let (tls, dates) = tls::load(&config).await?;
    start_listener(
        interface,
        config.port,
        Some(tls),
        dates,
        handler,
        on_failure,
    )
    .await
}

/// Start plaintext HTTP only when explicitly selected by the host.
pub async fn start_http<F, Fut>(
    address: Ipv4Addr,
    port: u16,
    handler: F,
    on_failure: impl FnOnce(String) + Send + 'static,
) -> Result<WebServer, String>
where
    F: Fn(WebRequest) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = WebResponse> + Send + 'static,
{
    validate_address(address, port)?;
    let interface = selected_interface(address).await?;
    start_listener(interface, port, None, Vec::new(), handler, on_failure).await
}

fn validate_address(address: Ipv4Addr, port: u16) -> Result<(), String> {
    if !address.is_private() || port == 0 {
        return Err("Select a private LAN IPv4 address and a fixed nonzero port".into());
    }
    Ok(())
}

async fn start_listener<F, Fut>(
    interface: Interface,
    port: u16,
    tls: Option<RustlsAcceptor>,
    dates: Vec<Validity>,
    handler: F,
    on_failure: impl FnOnce(String) + Send + 'static,
) -> Result<WebServer, String>
where
    F: Fn(WebRequest) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = WebResponse> + Send + 'static,
{
    let IfAddr::V4(lan) = interface.addr.clone() else {
        return Err("Select a private IPv4 LAN adapter".into());
    };
    let address = lan.ip;
    let protocol = if tls.is_some() { "HTTPS" } else { "HTTP" };
    let socket = SocketAddr::new(address.into(), port);
    let listener = TcpListener::bind(socket)
        .await
        .map_err(|e| format!("Cannot bind {protocol} on {socket}: {e}"))?;
    let endpoint = Arc::new(Endpoint::new(socket, tls.is_some(), dates));
    let handler = Arc::new(handler);
    let (disconnect, _) = broadcast::channel(MAX_CONNECTIONS);
    let events = disconnect.clone();
    let task = tokio::spawn(async move {
        let mut connections = JoinSet::new();
        let mut recheck = interval(Duration::from_secs(2));
        let reason = loop {
            tokio::select! {
                _ = recheck.tick() => {
                    if !endpoint.valid() {
                        break "The HTTPS certificate is no longer valid".to_owned();
                    }
                    match selected_interface(address).await {
                        Ok(current) if current == interface => {}
                        Ok(_) => break format!("LAN adapter for {address} changed"),
                        Err(e) => break e,
                    }
                }
                _ = connections.join_next(), if !connections.is_empty() => {}
                accepted = listener.accept(), if connections.len() < MAX_CONNECTIONS => {
                    match accepted {
                        Ok((socket, peer)) if local_peer(&lan, peer.ip()) => {
                            connections.spawn(serve_connection(socket, peer.ip(), tls.clone(), endpoint.clone(), handler.clone(), events.subscribe()));
                        }
                        Ok(_) => {}
                        Err(e) if matches!(e.kind(), ErrorKind::ConnectionAborted | ErrorKind::ConnectionReset | ErrorKind::Interrupted) => {}
                        Err(e) => break format!("{protocol} listener failed: {e}"),
                    }
                }
            }
        };
        drop(listener);
        connections.shutdown().await;
        on_failure(reason);
    });
    Ok(WebServer {
        task: task.abort_handle(),
        disconnect,
    })
}

async fn serve_connection<F, Fut>(
    socket: TcpStream,
    peer: IpAddr,
    tls: Option<RustlsAcceptor>,
    endpoint: Arc<Endpoint>,
    handler: Arc<F>,
    mut events: broadcast::Receiver<IpAddr>,
) where
    F: Fn(WebRequest) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = WebResponse> + Send,
{
    let revoked = async {
        // A receiver that fell behind may have missed its own revocation.
        while let Ok(ip) = events.recv().await {
            if ip == peer {
                break;
            }
        }
    };
    let serve = async {
        if let Some(tls) = tls {
            if let Ok((stream, ())) = tls.accept(socket, ()).await {
                serve_http(stream, peer, &endpoint, &*handler).await;
            }
        } else {
            serve_http(socket, peer, &endpoint, &*handler).await;
        }
    };
    tokio::select! {
        biased;
        _ = revoked => {}
        _ = serve => {}
    }
}

async fn serve_http<F, Fut>(
    stream: impl AsyncRead + AsyncWrite + Unpin,
    peer: IpAddr,
    endpoint: &Endpoint,
    handler: &F,
) where
    F: Fn(WebRequest) -> Fut,
    Fut: Future<Output = WebResponse>,
{
    let service = service_fn(|request| async {
        Ok::<_, Infallible>(request::respond(endpoint, peer, request, handler).await)
    });
    let connection = http1::Builder::new()
        .timer(TokioTimer::new())
        .header_read_timeout(Duration::from_secs(10))
        .max_headers(64)
        .max_buf_size(32 * 1024)
        .serve_connection(TokioIo::new(stream), service);
    tokio::pin!(connection);
    if timeout(Duration::from_secs(240), connection.as_mut())
        .await
        .is_err()
    {
        // Retire a long-lived connection without cutting off a save already accepted.
        // Revocation still interrupts both the request and this bounded drain.
        connection.as_mut().graceful_shutdown();
        let _ = timeout(Duration::from_secs(210), connection).await;
    }
}
