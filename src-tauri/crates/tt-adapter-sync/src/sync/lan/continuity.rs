//! Event-driven, pull-only LAN continuity. Pairing, the HTTPS listener and
//! trust decisions belong to LAN sync. No scheduled task or UI job is started.
mod delta;
mod files;
mod plan;
mod policy;

use super::{peer_discovery::LanPeerDiscovery, store::LanPeerStore, transport::Remote};
use crate::json_file::{read_json_file, write_json_file};
use async_trait::async_trait;
use files::Files;
use plan::{Index, Link, Links, Pull};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::sync::{Mutex as AsyncMutex, OnceCell, Semaphore};
use tt_contracts::continuity::{ContinuitySelection, ContinuityStatus};
use tt_domain::errors::DomainError;
use tt_ports::continuity::{ContinuityEvents, ContinuityService};
use ttsync_contract::peer::DeviceId;

type Result<T> = std::result::Result<T, DomainError>;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    files: Index,
    links: Links,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileRequest {
    path: String,
    hash: String,
    prefix: Option<delta::Prefix>,
}

#[derive(Default, Serialize, Deserialize)]
struct Book {
    links: Links,
    // Write ahead for a new alias. A crash between file and index publication
    // must not turn an already delivered branch into another copy on restart.
    pending: Option<(String, Link)>,
}

impl Book {
    async fn load(p: &std::path::Path, local: &Index) -> Result<Self> {
        let mut b: Self = if p.is_file() {
            read_json_file(p).await?
        } else {
            Self::default()
        };
        if let Some((dest, link)) = b.pending.take()
            && local.get(&dest) == Some(&link.local_hash)
        {
            plan::bind(&mut b.links, dest, link);
        }
        Ok(b)
    }
}

#[derive(Clone)]
pub struct Continuity(Arc<Inner>);
struct Inner {
    store: LanPeerStore,
    discovery: LanPeerDiscovery,
    agent: String,
    gate: Arc<Semaphore>,
    events: Arc<dyn ContinuityEvents>,
    files: Arc<Mutex<Files>>,
    init: OnceCell<()>,
    config: AsyncMutex<()>,
    publication: AsyncMutex<()>,
    state: Mutex<State>,
}
#[derive(Default)]
struct Pending {
    browse: bool,
    all: bool,
    peers: BTreeMap<String, DeviceId>,
}
struct State {
    policy: policy::Policy,
    browse_when_idle: bool,
    status: ContinuityStatus,
    busy: bool,
    foreground: bool,
    epoch: u64,
    running: bool,
    pending: Pending,
}
impl State {
    fn ready(&self) -> bool {
        self.status.enabled && !self.busy && self.foreground
    }
    fn check(&self, epoch: u64) -> Result<()> {
        if self.ready() && self.epoch == epoch {
            Ok(())
        } else {
            Err(paused())
        }
    }
}
fn paused() -> DomainError {
    DomainError::Conflict("Continuity is not idle".into())
}
fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

impl Continuity {
    pub fn new(
        root: PathBuf,
        store: LanPeerStore,
        discovery: LanPeerDiscovery,
        agent: String,
        gate: Arc<Semaphore>,
        events: Arc<dyn ContinuityEvents>,
    ) -> Self {
        Self(Arc::new(Inner {
            store,
            discovery,
            agent,
            gate,
            events,
            files: Arc::new(Mutex::new(Files::new(root))),
            init: OnceCell::new(),
            config: AsyncMutex::new(()),
            publication: AsyncMutex::new(()),
            state: Mutex::new(State {
                policy: Default::default(),
                browse_when_idle: true,
                status: ContinuityStatus {
                    selection: Default::default(),
                    enabled: false,
                    state: "off".into(),
                    last_sync_ms: None,
                },
                busy: true,
                foreground: false,
                epoch: 0,
                running: false,
                pending: Pending::default(),
            }),
        }))
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.0.state.lock().expect("continuity state")
    }
    fn config_path(&self) -> PathBuf {
        self.0.store.state_dir().join("continuity.json")
    }
    async fn init(&self) -> Result<()> {
        self.0.init.get_or_try_init(|| self.restore()).await?;
        Ok(())
    }

    fn schedule(&self, only: Option<&DeviceId>, browse: bool) {
        let status = {
            let mut s = self.state();
            s.browse_when_idle |= browse;
            if !s.ready() {
                return;
            }
            let browse_now = std::mem::take(&mut s.browse_when_idle);
            s.pending.browse |= browse_now;
            match only {
                None => s.pending.all = true,
                Some(id) => {
                    s.pending.peers.insert(id.to_string(), id.clone());
                }
            }
            if s.running {
                return;
            }
            s.running = true;
            s.status.state = "syncing".into();
            s.status.clone()
        };
        self.0.events.status(status);
        let worker = self.clone();
        tokio::spawn(async move {
            worker.drain().await;
        });
    }

    async fn drain(&self) {
        loop {
            let (pending, epoch) = {
                let mut s = self.state();
                if !s.ready() {
                    s.running = false;
                    return;
                }
                (std::mem::take(&mut s.pending), s.epoch)
            };
            let outcome = self.sweep(pending, epoch).await;
            let status = {
                let mut s = self.state();
                if s.ready() && (s.pending.all || !s.pending.peers.is_empty()) {
                    continue;
                }
                s.running = false;
                if s.check(epoch).is_err() {
                    return;
                }
                s.status.state = outcome.into();
                if outcome == "synced" {
                    s.status.last_sync_ms = Some(now_ms())
                }
                s.status.clone()
            };
            self.0.events.status(status);
            return;
        }
    }

    async fn sweep(&self, pending: Pending, epoch: u64) -> &'static str {
        let Ok(peers) = self.0.store.load_paired_devices().await else {
            return "error";
        };
        let policy = self.state().policy.clone();
        if pending.browse && peers.iter().any(|peer| policy.authorized(&peer.grant)) {
            let _ = self.0.discovery.browse_once().await;
        }
        let mut state = "idle";
        for peer in peers {
            if !policy.authorized(&peer.grant) {
                continue;
            }
            let id = &peer.grant.device_id;
            if !pending.all && !pending.peers.contains_key(&id.to_string()) {
                continue;
            }
            if self.state().check(epoch).is_err() {
                break;
            }
            match self.pull(id, pending.all, epoch).await {
                Ok(()) => {
                    if state != "error" {
                        state = "synced"
                    }
                }
                Err(
                    DomainError::NotFound(_)
                    | DomainError::Transient(_)
                    | DomainError::AuthenticationError(_),
                ) => {
                    if state == "idle" {
                        state = "offline"
                    }
                }
                Err(DomainError::Conflict(_) | DomainError::Cancelled(_)) => {
                    if state == "idle" {
                        state = "waiting"
                    }
                }
                Err(e) => {
                    tracing::warn!(
                        "Continuity did not finish: {:?}",
                        std::mem::discriminant(&e)
                    );
                    state = "error";
                }
            }
        }
        state
    }

    async fn authorize(&self, peer: &DeviceId, epoch: u64) -> Result<PathBuf> {
        self.state().check(epoch)?;
        let grant = self.0.store.get_peer_grant(peer).await?;
        if !self.state().policy.authorized(&grant) {
            return Err(DomainError::AuthenticationError(
                "Read permission required".into(),
            ));
        }
        let key = policy::binding(&grant);
        self.state().check(epoch)?;
        Ok(self
            .0
            .store
            .state_dir()
            .join("continuity")
            .join(format!("{key}.json")))
    }

    async fn io<T: Send + 'static>(
        &self,
        op: impl FnOnce(&mut Files) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let files = self.0.files.clone();
        tokio::task::spawn_blocking(move || op(&mut files.lock().expect("continuity files")))
            .await
            .map_err(|e| DomainError::InternalError(e.to_string()))?
    }

    pub(super) async fn manifest(
        &self,
        peer: &DeviceId,
        request: super::transport::ManifestRequest,
    ) -> Result<Manifest> {
        let epoch = self.state().epoch;
        let p = self.authorize(peer, epoch).await?;
        let manifest = {
            let _guard = self.0.publication.lock().await;
            let mut policy = self.state().policy.clone();
            policy.selection.chats &= request.chats;
            policy.selection.characters &= request.characters;
            let files = self
                .io(move |fs| fs.scan_selected(policy.selection.chats, policy.selection.characters))
                .await?;
            let mut book = Book::load(&p, &files).await?;
            // The file digest already acknowledges unchanged, same-name
            // copies. Only changed or renamed entries need a second record.
            book.links.retain(|path, link| {
                files.get(path).is_some_and(|hash| {
                    path != &link.other || hash != &link.local_hash || hash != &link.other_hash
                })
            });
            Manifest {
                files,
                links: book.links,
            }
        };
        if p != self.authorize(peer, epoch).await? {
            return Err(paused());
        }
        // A reciprocal pull never requests another reciprocal pull.
        if request.reciprocal {
            self.schedule(Some(peer), false);
        }
        Ok(manifest)
    }

    pub async fn file(&self, peer: &DeviceId, req: FileRequest) -> Result<Vec<u8>> {
        let epoch = self.state().epoch;
        let p = self.authorize(peer, epoch).await?;
        if !self.state().policy.allows(&req.path) {
            return Err(DomainError::AuthenticationError(
                "Content not selected".into(),
            ));
        }
        let data = self
            .io(move |fs| {
                let bytes = fs.read(&req.path, &req.hash)?;
                Ok(delta::encode(bytes, req.prefix.as_ref()))
            })
            .await?;
        if p != self.authorize(peer, epoch).await? {
            return Err(paused());
        }
        Ok(data)
    }

    async fn pull(&self, peer: &DeviceId, reciprocal: bool, epoch: u64) -> Result<()> {
        let p = self.authorize(peer, epoch).await?;
        let remote = Remote::connect(&self.0.store, &self.0.discovery, peer, &self.0.agent).await?;
        self.state().check(epoch)?;
        let policy = self.state().policy.clone();
        let mut incoming = remote
            .selected_manifest(
                reciprocal,
                policy.selection.chats,
                policy.selection.characters,
            )
            .await?;
        incoming.check()?;
        incoming.files.retain(|path, _| policy.allows(path));
        incoming.links.retain(|path, _| policy.allows(path));
        let paired = self.0.store.get_paired_device(peer).await?;
        let label = match paired.platform.as_deref() {
            Some("ios") => "iPhone",
            Some("macos") => "Mac",
            Some("windows") => "Windows",
            Some("android") => "Android",
            _ => "其他设备",
        };
        let (mut book, transfers) = {
            let _guard = self.0.publication.lock().await;
            let local = self
                .io(move |fs| fs.scan_selected(policy.selection.chats, policy.selection.characters))
                .await?;
            let mut book = Book::load(&p, &local).await?;
            let before = book.links.clone();
            let transfers = plan::plan(&local, &mut book.links, &incoming, label)?;
            if before != book.links {
                self.state().check(epoch)?;
                write_json_file(&p, &book).await?;
            }
            (book, transfers)
        };
        let mut changed = Vec::new();
        let result = async {
            for item in transfers {
                self.state().check(epoch)?;
                let (data, link) = self.fetch(&remote, &item).await?;
                let _permit = self
                    .0
                    .gate
                    .clone()
                    .try_acquire_owned()
                    .map_err(|_| paused())?;
                let _guard = self.0.publication.lock().await;
                if p != self.authorize(peer, epoch).await? {
                    return Err(paused());
                }
                if item.fork {
                    book.pending = Some((item.dest.clone(), link.clone()));
                    write_json_file(&p, &book).await?;
                }
                let dest = item.dest.clone();
                let hash = link.local_hash.clone();
                let inner = self.clone();
                self.io(move |fs| {
                    inner.state().check(epoch)?;
                    fs.write(&dest, item.expected.as_deref(), &data, &hash, || {
                        inner.state().check(epoch)
                    })
                })
                .await?;
                changed.push(item.dest.clone());
                book.pending = None;
                plan::bind(&mut book.links, item.dest, link);
                write_json_file(&p, &book).await?;
            }
            Ok(())
        }
        .await;
        // Reconcile completed writes even if the link dropped midway through a batch.
        if !changed.is_empty() {
            self.0.events.changed(changed).await?;
        }
        result
    }

    async fn fetch(&self, remote: &Remote, item: &Pull) -> Result<(Vec<u8>, Link)> {
        let chat = item.source.starts_with("chats/");
        let mut req = FileRequest {
            path: item.source.clone(),
            hash: item.hash.clone(),
            prefix: None,
        };
        let mut local = Vec::new();
        if chat && let Some(previous) = item.expected.clone() {
            let dest = item.dest.clone();
            (local, req.prefix) = self
                .io(move |fs| {
                    let data = fs.read(&dest, &previous)?;
                    let prefix = delta::prefix(&data);
                    Ok((data, prefix))
                })
                .await?;
        }
        let raw = remote.file(req.clone()).await?;
        let fork = item.fork;
        let alias = item.source != item.dest;
        tokio::task::spawn_blocking(move || {
            let mut data = delta::decode(raw, &local, req.prefix.as_ref(), &req.hash)?;
            if chat {
                let id = if fork {
                    Some(uuid::Uuid::new_v4().to_string())
                } else if alias {
                    files::chat_integrity(&local)
                } else {
                    None
                };
                if let Some(id) = id {
                    data = files::fork_chat(&data, &id)?;
                }
            }
            let link = Link {
                other: req.path,
                local_hash: delta::digest(&data),
                other_hash: req.hash,
            };
            Ok((data, link))
        })
        .await
        .map_err(|e| DomainError::InternalError(e.to_string()))?
    }
}

#[async_trait]
impl ContinuityService for Continuity {
    async fn status(&self) -> Result<ContinuityStatus> {
        self.configure(None, None).await
    }

    async fn select(&self, selection: ContinuitySelection) -> Result<ContinuityStatus> {
        self.configure(None, Some(selection)).await
    }

    async fn enable(&self, enabled: bool) -> Result<ContinuityStatus> {
        self.configure(Some(enabled), None).await
    }

    async fn sync_now(&self) -> Result<ContinuityStatus> {
        self.init().await?;
        self.schedule(None, true);
        Ok(self.state().status.clone())
    }

    async fn activity(&self, busy: bool, foreground: bool) -> Result<ContinuityStatus> {
        self.init().await?;
        let (changed, ready, status) = {
            let mut s = self.state();
            let before = s.ready();
            if foreground && !s.foreground {
                s.browse_when_idle = true;
            }
            s.foreground = foreground;
            s.busy = busy;
            let ready = s.ready();
            if before != ready {
                s.epoch += 1;
                s.pending = Pending::default();
                s.status.state = if ready { "idle" } else { "waiting" }.into();
            }
            (before != ready, ready, s.status.clone())
        };
        if changed {
            self.0.events.status(status);
            if ready {
                self.schedule(None, false)
            }
        }
        Ok(self.state().status.clone())
    }
}
