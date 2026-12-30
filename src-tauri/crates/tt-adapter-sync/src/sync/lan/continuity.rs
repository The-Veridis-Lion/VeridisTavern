//! Event-driven LAN merge. Each side pulls under its own read grant. Pairing, the HTTPS listener and
//! trust decisions belong to LAN sync. No scheduled task or UI job is started.
pub(super) mod archive;
mod delta;
mod files;
mod groups;
pub(super) mod preferences;
mod scope;
pub use scope::native_dataset_ids;
use tt_ports::repositories::settings_repository::SettingsRepository;
mod plan;
mod policy;

use super::{peer_discovery::LanPeerDiscovery, store::LanPeerStore, transport::Remote};
use crate::json_file::{read_json_file, write_json_file};
use async_trait::async_trait;
use files::Files;
use plan::{Index, Link, Links, Pull};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) confirmed: Option<bool>,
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
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    preferences: BTreeMap<String, serde_json::Value>,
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
    settings: Arc<dyn SettingsRepository>,
    store_lock: Arc<AsyncMutex<()>>,
    archive: archive::Archive,
    store: LanPeerStore,
    discovery: LanPeerDiscovery,
    agent: String,
    gate: Arc<Semaphore>,
    events: Arc<dyn ContinuityEvents>,
    files: Arc<Mutex<Files>>,
    init: OnceCell<()>,
    config: AsyncMutex<()>,
    publication: AsyncMutex<()>,
    applying: AsyncMutex<()>,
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
        if self.foreground && !self.busy && self.epoch == epoch {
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
        backup_runtime: Arc<dyn tt_ports::settings::ChatBackupRuntime>,
        settings: Arc<dyn SettingsRepository>,
        store_lock: Arc<AsyncMutex<()>>,
    ) -> Self {
        Self(Arc::new(Inner {
            settings,
            store_lock,
            archive: archive::Archive::new(root.clone(), backup_runtime),
            store,
            discovery,
            agent,
            gate,
            events,
            files: Arc::new(Mutex::new(Files::new(root))),
            init: OnceCell::new(),
            config: AsyncMutex::new(()),
            publication: AsyncMutex::new(()),
            applying: AsyncMutex::new(()),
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

    pub(super) fn schedule(&self, only: Option<&DeviceId>, browse: bool) {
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
        let mut completed = 0;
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
            match self.pull(id, pending.all, epoch, None, false).await {
                Ok(true) => completed += 1,
                Ok(false) if state != "error" => state = "partial",
                Ok(false) => (),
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
        if completed > 0 && state != "error" {
            if pending.all && completed == policy.selection.device_ids.len() {
                return "synced";
            }
            return "partial";
        }
        state
    }

    pub(super) fn check_mode(&self, manual: bool) -> Result<()> {
        if !manual && !self.state().status.enabled {
            return Err(paused());
        }
        Ok(())
    }
    pub(super) async fn check_peer(&self, peer: &DeviceId) -> Result<u64> {
        let epoch = self.state().epoch;
        self.authorize(peer, epoch).await?;
        Ok(epoch)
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
        worlds: bool,
    ) -> Result<Manifest> {
        let epoch = self.state().epoch;
        let p = self.authorize(peer, epoch).await?;
        let manifest = {
            let _guard = self.0.publication.lock().await;
            let mut policy = self.state().policy.clone();
            let complete = (!request.chats || policy.selection.chats)
                && (!request.characters || policy.selection.characters)
                && (!worlds || policy.selection.worlds)
                && request
                    .datasets
                    .iter()
                    .all(|id| scope::selected(&policy.selection, id));
            policy.selection.chats &= request.chats;
            policy.selection.characters &= request.characters;
            policy.selection.worlds &= worlds;
            policy
                .selection
                .dataset_ids
                .retain(|id| request.datasets.contains(id));
            let selection = policy.selection.clone();
            let mut files = self.io(move |fs| fs.scan_scope(&selection)).await?;
            self.add_preferences(&policy, &mut files).await?;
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
                confirmed: Some(complete),
            }
        };
        if p != self.authorize(peer, epoch).await? {
            return Err(paused());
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
        if preferences::dataset(&req.path).is_some() {
            let bytes = preferences::read(self.0.settings.as_ref(), &req.path).await?;
            if delta::digest(&bytes) != req.hash || p != self.authorize(peer, epoch).await? {
                return Err(paused());
            }
            return Ok(delta::encode(bytes, None));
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

    async fn add_preferences(
        &self,
        policy: &policy::Policy,
        index: &mut Index,
    ) -> Result<BTreeMap<String, Vec<u8>>> {
        if !preferences::PATHS.iter().any(|path| policy.allows(path)) {
            return Ok(BTreeMap::new());
        }
        let mut docs = preferences::read_all(self.0.settings.as_ref()).await?;
        docs.retain(|path, _| policy.allows(path));
        for (path, data) in &docs {
            index.insert(path.clone(), delta::digest(data));
        }
        Ok(docs)
    }

    pub(super) async fn pull(
        &self,
        peer: &DeviceId,
        reciprocal: bool,
        epoch: u64,
        scope: Option<(&super::transport::ManifestRequest, bool)>,
        manual: bool,
    ) -> Result<bool> {
        let p = self.authorize(peer, epoch).await?;
        self.check_mode(manual)?;
        let mut remote =
            Remote::connect(&self.0.store, &self.0.discovery, peer, &self.0.agent).await?;
        remote.manual = manual;
        self.state().check(epoch)?;
        let mut policy = self.state().policy.clone();
        if let Some((request, worlds)) = scope {
            policy
                .selection
                .dataset_ids
                .retain(|id| request.datasets.contains(id));
            policy.selection.chats &= request.chats;
            policy.selection.characters &= request.characters;
            policy.selection.worlds &= worlds;
        }
        let incoming = remote
            .selected_manifest(reciprocal, &policy.selection)
            .await?;
        incoming.check()?;
        let mut confirmed = incoming.confirmed == Some(true);
        // A manifest request can itself trigger the partner's pull. Never take
        // the apply lock before that request, or block serving files with it.
        let _apply = self.0.applying.lock().await;
        if let Some(rejected) = self
            .apply(&remote, &policy, incoming, peer, &p, epoch)
            .await?
        {
            // A simultaneous pull can change a published revision after the
            // peer sends its manifest. Replan once against the current files
            // and links, without starting another reciprocal pull.
            self.state().check(epoch)?;
            let current = remote.selected_manifest(false, &policy.selection).await?;
            current.check()?;
            confirmed &= current.confirmed == Some(true);
            if current.files.get(&rejected.source) == Some(&rejected.hash)
                || self
                    .apply(&remote, &policy, current, peer, &p, epoch)
                    .await?
                    .is_some()
            {
                return Err(super::transport::changed());
            }
        }
        self.state().check(epoch)?;
        Ok(confirmed)
    }

    // Returns the rejected source revision if a peer refuses a file with 409.
    async fn apply(
        &self,
        remote: &Remote,
        policy: &policy::Policy,
        mut incoming: Manifest,
        peer: &DeviceId,
        p: &Path,
        epoch: u64,
    ) -> Result<Option<Pull>> {
        self.state().check(epoch)?;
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
        let (mut book, mut transfers, names, aliases, group_bases) = {
            let _guard = self.0.publication.lock().await;
            let selection = policy.selection.clone();
            let (mut local, bindings) = self
                .io(move |fs| {
                    let local = fs.scan_scope(&selection)?;
                    let bindings = if selection.worlds {
                        fs.bindings()
                    } else {
                        BTreeMap::new()
                    };
                    Ok((local, bindings))
                })
                .await?;
            let docs = self.add_preferences(policy, &mut local).await?;
            let mut book = Book::load(p, &local).await?;
            let before = book.links.clone();
            let mut transfers = plan::plan(&local, &mut book.links, &incoming, label)?;
            let mut updated = false;
            for (path, data) in docs {
                let Some(hash) = incoming.files.get(&path) else {
                    continue;
                };
                if hash == &local[&path] {
                    let value = serde_json::from_slice(&data).map_err(|_| paused())?;
                    if book.preferences.get(&path) != Some(&value) {
                        book.preferences.insert(path.clone(), value);
                        updated = true
                    }
                    book.links.insert(
                        path.clone(),
                        Link {
                            local_hash: hash.clone(),
                            other_hash: hash.clone(),
                            other: path,
                        },
                    );
                } else if !book
                    .links
                    .get(&path)
                    .is_some_and(|v| v.other_hash == *hash && v.local_hash == local[&path])
                {
                    transfers.push(Pull {
                        source: path.clone(),
                        dest: path.clone(),
                        expected: Some(local[&path].clone()),
                        hash: hash.clone(),
                        fork: false,
                    });
                }
            }
            let aliases = Arc::new(
                book.links
                    .iter()
                    .map(|(dest, l)| (&l.other, dest))
                    .chain(transfers.iter().map(|t| (&t.source, &t.dest)))
                    .filter(|(src, dest)| src != dest && incoming.files.contains_key(*src))
                    .map(|(src, dest)| (src.clone(), dest.clone()))
                    .collect::<BTreeMap<_, _>>(),
            );
            if aliases.keys().any(|p| p.starts_with("group chats/")) {
                let planned: BTreeSet<_> = transfers
                    .iter()
                    .filter(|item| item.source.starts_with("groups/"))
                    .map(|item| item.source.clone())
                    .collect();
                for (path, hash) in &local {
                    if !path.starts_with("groups/") || planned.contains(path) {
                        continue;
                    }
                    let Some(remote_hash) = incoming.files.get(path) else {
                        continue;
                    };
                    // The peer can acknowledge the group index before our
                    // copy has attached the transferred history to it.
                    if hash != remote_hash
                        && !book.links.get(path).is_some_and(|link| {
                            link.other == *path
                                && link.local_hash == *hash
                                && link.other_hash == *remote_hash
                        })
                    {
                        continue;
                    }
                    let (name, expected, map) = (path.clone(), hash.clone(), aliases.clone());
                    if self
                        .io(move |fs| groups::needs_merge(&fs.read(&name, &expected)?, &map))
                        .await?
                    {
                        transfers.push(Pull {
                            source: path.clone(),
                            dest: path.clone(),
                            expected: Some(hash.clone()),
                            hash: remote_hash.clone(),
                            fork: false,
                        });
                    }
                }
            }
            let names = plan::world_names(&book.links, &incoming, &transfers);
            // The card/chat may already have arrived before world sync was
            // enabled. Repair only shared, byte-identical files with a missing
            // exact binding. Never change a binding to an existing local book.
            if !names.is_empty() {
                for (path, name) in bindings {
                    if names.contains_key(&name)
                        && !local.contains_key(&format!("worlds/{name}.json"))
                        && let Some(hash) = local.get(&path)
                        && incoming.files.get(&path) == Some(hash)
                        && book.links.get(&path).is_some_and(|link| link.other == path)
                    {
                        transfers.push(Pull {
                            source: path.clone(),
                            dest: path,
                            hash: hash.clone(),
                            expected: Some(hash.clone()),
                            fork: false,
                        });
                    }
                }
            }
            if updated || before != book.links {
                self.state().check(epoch)?;
                write_json_file(p, &book).await?;
            }
            let group_bases: Index = local
                .into_iter()
                .filter(|(path, _)| {
                    path.starts_with("groups/")
                        && book.links.get(path).is_none_or(|v| v.other == *path)
                })
                .collect();
            (book, transfers, Arc::new(names), aliases, group_bases)
        };
        transfers.sort_by_key(|item| match item.dest.split('/').next() {
            Some("worlds") => 0,
            Some("groups") => 2,
            Some("settings") => 3,
            _ => 1,
        });
        let mut changed = Vec::new();
        let result = async {
            for mut item in transfers {
                self.state().check(epoch)?;
                let group_base = group_bases.get(&item.source);
                let Some((data, mut link)) = self
                    .fetch(
                        remote,
                        &mut item,
                        names.clone(),
                        aliases.clone(),
                        group_base,
                    )
                    .await?
                else {
                    return Ok(Some(item));
                };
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
                if preferences::dataset(&item.dest).is_some() {
                    let previous = book
                        .preferences
                        .get(&item.dest)
                        .map(serde_json::to_vec)
                        .transpose()
                        .map_err(|_| paused())?;
                    let expected = item.expected.as_deref().ok_or_else(paused)?;
                    let applied = preferences::apply(
                        self.0.settings.as_ref(),
                        &item.dest,
                        &data,
                        previous.as_deref(),
                        expected,
                        &p.with_extension("conflicts"),
                    )
                    .await?;
                    link.local_hash = delta::digest(&applied.projection);
                    if link.local_hash != expected {
                        changed.push(item.dest.clone());
                    }
                    book.preferences.insert(
                        item.dest.clone(),
                        serde_json::from_slice(&applied.baseline).map_err(|_| paused())?,
                    );
                    book.links.insert(item.dest, link);
                    write_json_file(p, &book).await?;
                    continue;
                }
                let _store_guard = if item.dest.starts_with("extension-store/") {
                    Some(self.0.store_lock.lock().await)
                } else {
                    None
                };
                if item.fork {
                    book.pending = Some((item.dest.clone(), link.clone()));
                    write_json_file(p, &book).await?;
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
                write_json_file(p, &book).await?;
            }
            Ok(None)
        }
        .await;
        // Reconcile completed writes even if the link dropped midway through a batch.
        if !changed.is_empty() {
            self.0.events.changed(changed).await?;
        }
        result
    }

    async fn fetch(
        &self,
        remote: &Remote,
        item: &mut Pull,
        names: Arc<BTreeMap<String, String>>,
        aliases: Arc<BTreeMap<String, String>>,
        group_base: Option<&String>,
    ) -> Result<Option<(Vec<u8>, Link)>> {
        let group_history = item.source.starts_with("group chats/");
        let group = item.source.starts_with("groups/");
        let chat = item.source.starts_with("chats/") || group_history;
        let mut req = FileRequest {
            path: item.source.clone(),
            hash: item.hash.clone(),
            prefix: None,
        };
        let mut local = Vec::new();
        if (chat || group)
            && let Some(previous) = item.expected.clone()
        {
            let dest = item.dest.clone();
            (local, req.prefix) = self
                .io(move |fs| {
                    let data = fs.read(&dest, &previous)?;
                    let prefix = if chat { delta::prefix(&data) } else { None };
                    Ok((data, prefix))
                })
                .await?;
        }
        let raw = match remote.file(req.clone()).await {
            Err(DomainError::Conflict(_)) => return Ok(None),
            result => result?,
        };
        if group
            && item.fork
            && let Some(hash) = group_base
        {
            let path = item.source.clone();
            let hash = hash.clone();
            let old = hash.clone();
            let candidate = self.io(move |fs| fs.read(&path, &old)).await?;
            let incoming = delta::decode(raw.clone(), &[], None, &req.hash)?;
            if groups::same_group_settings(&candidate, &incoming, &aliases)? {
                item.fork = false;
                item.dest = item.source.clone();
                item.expected = Some(hash);
                local = candidate;
            }
        }
        let fork = item.fork;
        let alias = item.source != item.dest;
        let dest = item.dest.clone();
        tokio::task::spawn_blocking(move || {
            let data = delta::decode(raw, &local, req.prefix.as_ref(), &req.hash)?;
            let mut data = if group && !local.is_empty() {
                groups::merge_chat_references(&local, data, &aliases)?
            } else if group || group_history {
                groups::remap(&req.path, &dest, data, &aliases)?
            } else if chat
                || req.path.starts_with("characters/")
                || req.path.starts_with("User Avatars/")
            {
                files::remap_world_references(&req.path, data, &names)?
            } else {
                scope::rename(&req.path, &dest, data)?
            };
            if chat && (!group_history || groups::has_chat_header(&data)?) {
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
            Ok(Some((data, link)))
        })
        .await
        .map_err(|e| DomainError::InternalError(e.to_string()))?
    }
}

#[async_trait]
impl ContinuityService for Continuity {
    async fn backup_archive(
        &self,
        device_id: String,
        action: tt_contracts::continuity::ArchiveAction,
    ) -> Result<tt_contracts::continuity::ArchiveReport> {
        self.archive_action(device_id, action).await
    }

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

    async fn merge_peer(&self, device_id: String) -> Result<ContinuityStatus> {
        self.init().await?;
        let peer = DeviceId::new(device_id).map_err(|_| paused())?;
        let epoch = self.check_peer(&peer).await?;
        let confirmed = self.pull(&peer, true, epoch, None, true).await?;
        let mut status = self.state().status.clone();
        status.state = if confirmed { "synced" } else { "partial" }.into();
        if confirmed {
            status.last_sync_ms = Some(now_ms())
        }
        Ok(status)
    }

    async fn activity(&self, busy: bool, foreground: bool) -> Result<ContinuityStatus> {
        self.init().await?;
        let (changed, ready, status) = {
            let mut s = self.state();
            let before = s.ready();
            let was_idle = s.foreground && !s.busy;
            if foreground && !s.foreground {
                s.browse_when_idle = true;
            }
            s.foreground = foreground;
            s.busy = busy;
            let ready = s.ready();
            if !s.status.enabled && was_idle != (foreground && !busy) {
                s.epoch += 1;
            }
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
