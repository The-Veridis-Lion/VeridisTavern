use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    net::Ipv4Addr,
    time::{Duration, Instant},
};
use tokio::sync::{OwnedSemaphorePermit, oneshot};
use tt_adapter_http::lan_web::{PreparedCertificate, WebResponse, WebServer};
use uuid::Uuid;

use super::http::failure;

const MAX_BROWSERS: usize = 32;
const BROWSER_IDLE: Duration = Duration::from_secs(300);
const REQUEST_INTERVAL: Duration = Duration::from_secs(5);

#[derive(Default)]
pub(super) struct Session {
    pub instance: Uuid,
    pub running: Option<WebServer>,
    pub resume_file: Option<std::path::PathBuf>,
    pub origin: Option<String>,
    pub qr: Option<String>,
    pub devices: super::devices::Devices,
    pub paused: Option<String>,
    pub browsers: BTreeMap<Ipv4Addr, Browser>,
    pub lease: Option<Lease>,
    pub error: Option<String>,
    pub choices: BTreeMap<String, String>,
    pub prepared: Option<PreparedCertificate>,
    pub starting: bool,
    pub commits: usize,
}

pub(super) struct Browser {
    pub token: Uuid,
    pub device: Option<String>,
    pub name: String,
    pub issue: Option<Uuid>,
    pub tab: Uuid,
    pub csrf: Uuid,
    pub pending: Option<(String, Instant)>,
    pub denied: bool,
    pub full_frontend: bool,
    seen: Instant,
    requested: Option<Instant>,
}

impl Browser {
    pub fn remembered(&self, devices: &super::devices::Devices) -> bool {
        self.full_frontend
            && self
                .device
                .as_ref()
                .is_some_and(|id| devices.contains_key(id))
    }
    fn new(tab: Uuid, now: Instant, requested: Option<Instant>) -> Self {
        Self {
            token: Uuid::new_v4(),
            device: None,
            name: "Web".into(),
            issue: None,
            tab,
            csrf: Uuid::new_v4(),
            pending: None,
            denied: false,
            full_frontend: false,
            seen: now,
            requested,
        }
    }

    pub fn request(&mut self, now: Instant) -> Result<(), WebResponse> {
        if self.pending.is_some() {
            return Ok(());
        }
        if self
            .requested
            .is_some_and(|t| now.duration_since(t) < REQUEST_INTERVAL)
        {
            return Err(failure(429));
        }
        self.requested = Some(now);
        self.seen = now;
        self.denied = false;
        let code = format!("{:06}", Uuid::new_v4().as_u128() % 1_000_000);
        self.pending = Some((code, now));
        Ok(())
    }
}

pub(super) struct Job {
    pub ticket: Uuid,
    pub media: bool,
    pub range: Option<String>,
    pub action: Option<Value>,
    pub return_to: oneshot::Sender<WebResponse>,
}

#[derive(Clone, Copy)]
pub(super) enum CommitKind {
    Chat,
    World,
}

#[derive(Clone)]
pub(super) struct BrowserCommit {
    pub kind: CommitKind,
    pub id: Uuid,
    pub native_id: String,
    pub expected_size: u64,
    pub offset: u64,
}
pub(super) struct Lease {
    pub ip: Ipv4Addr,
    pub writer: Uuid,
    pub full_frontend: bool,
    pub full_ready: bool,
    pub full_mutating: bool,
    pub library_changed: bool,
    pub provider_profile: Option<(Uuid, Value)>,
    pub browser_stream: Option<Uuid>,
    pub browser_extensions: HashSet<String>,
    pub browser_theme_policy: String,
    pub browser_commit: Option<BrowserCommit>,
    pub browser_previews: HashMap<Uuid, (Instant, String)>,
    pub uploaded_files: HashSet<String>,
    pub key_manager_grant: Option<(Uuid, Instant)>,
    pub since: Instant,
    pub seen: Instant,
    pub releasing: Option<bool>,
    pub pending: Option<Job>,
    pub used: HashSet<Uuid>,
    pub _gate: OwnedSemaphorePermit,
}

impl Lease {
    pub fn enqueue(
        &mut self,
        id: Uuid,
        action: Value,
    ) -> Result<oneshot::Receiver<WebResponse>, WebResponse> {
        if self.pending.is_some() || self.releasing.is_some() {
            return Err(failure(409));
        }
        // Keep IDs for the entire grant. A lost response must be reconciled by
        // reading a fresh snapshot; never replay a possibly committed mutation.
        if !matches!(action["kind"].as_str(), Some("snapshot" | "media")) {
            if self.used.len() >= 4096 {
                return Err(failure(429));
            }
            if !self.used.insert(id) {
                return Err(failure(409));
            }
        }
        let (tx, rx) = oneshot::channel();
        self.pending = Some(Job {
            media: false,
            range: None,
            ticket: Uuid::new_v4(),
            action: Some(action),
            return_to: tx,
        });
        Ok(rx)
    }
}

#[derive(Serialize)]
pub(crate) struct Status {
    running: bool,
    resume_pending: bool,
    fingerprint: Option<String>,
    addresses: Vec<Ipv4Addr>,
    url: Option<String>,
    qr: Option<String>,
    pending: Vec<Value>,
    owner: Option<Ipv4Addr>,
    busy: bool,
    pub(super) error: Option<String>,
    writer: Option<Uuid>,
    full_frontend: bool,
}

impl Session {
    pub fn secure(&self) -> bool {
        self.origin
            .as_deref()
            .is_some_and(|s| s.starts_with("https://"))
    }

    /// A status poll can bootstrap a browser but cannot grant access. Never let
    /// a different tab or a reassigned IP replace a pending or approved browser.
    pub fn browser_status(
        &mut self,
        ip: Ipv4Addr,
        tab: Uuid,
        same: bool,
        now: Instant,
    ) -> Result<Option<&Browser>, WebResponse> {
        if !same {
            let existing = self.browsers.get(&ip);
            if self.lease.is_some() || existing.is_some_and(|b| b.pending.is_some()) {
                return Ok(None);
            }
            if (existing.is_none() && self.browsers.len() >= MAX_BROWSERS)
                || existing.is_some_and(|b| now.duration_since(b.seen) < Duration::from_secs(1))
            {
                return Err(failure(429));
            }
            // Rotating a cookie or tab must not reset the per-peer request limit.
            let requested = existing.and_then(|b| b.requested);
            self.browsers.insert(ip, Browser::new(tab, now, requested));
        }
        let browser = self.browsers.get_mut(&ip).ok_or_else(|| failure(403))?;
        browser.seen = now;
        Ok(Some(browser))
    }

    pub fn status(&mut self, addresses: Vec<Ipv4Addr>) -> Status {
        self.expire(Instant::now());
        Status {
            running: self.running.is_some(),
            resume_pending: self.running.is_none() && self.resume_file.is_some(),
            fingerprint: self.prepared.as_ref().filter(|_| self.secure()).map(|c| c.fingerprint.clone()),
            addresses,
            url: self.origin.as_ref().map(|s| format!("{s}/")),
            qr: self.qr.clone(),
            pending: self
                .browsers
                .iter()
                .filter_map(|(ip, b)| {
                    b.pending
                        .as_ref()
                        .map(|(code, _)| json!({"ip":ip,"code":code,"remembered":b.remembered(&self.devices),"name":b.name}))
                })
                .collect(),
            owner: self.lease.as_ref().map(|l| l.ip),
            busy: self.starting
                || self
                    .lease
                    .as_ref()
                    .is_some_and(|l| l.releasing.is_some() || l.pending.is_some()),
            error: self.error.clone(),
            writer: self.lease.as_ref().map(|l| l.writer),
            full_frontend: self.lease.as_ref().is_some_and(|l|l.full_frontend),
        }
    }

    pub fn expire(&mut self, now: Instant) {
        let owner = self.lease.as_ref().map(|lease| lease.ip);
        self.browsers.retain(|ip, b| {
            if b.pending
                .as_ref()
                .is_some_and(|(_, t)| now.duration_since(*t) >= Duration::from_secs(90))
            {
                b.pending = None;
                b.denied = true;
            }
            Some(*ip) == owner || now.duration_since(b.seen) < BROWSER_IDLE
        });
        if self.lease.as_ref().is_some_and(|l| {
            l.releasing.is_none()
                && (now.duration_since(l.seen) >= Duration::from_secs(90)
                    || (!l.full_frontend
                        && now.duration_since(l.since) >= Duration::from_secs(3600)))
        }) {
            self.release(true);
        }
    }

    pub fn decide(
        &mut self,
        ip: Ipv4Addr,
        code: &str,
        gate: Option<OwnedSemaphorePermit>,
    ) -> Result<(), String> {
        let now = Instant::now();
        self.expire(now);
        if self.origin.is_none()
            || self.lease.is_some()
            || self
                .browsers
                .get(&ip)
                .and_then(|b| b.pending.as_ref())
                .is_none_or(|(c, _)| c != code)
        {
            return Err("Request expired".into());
        }
        if gate.is_some() && self.commits != 0 {
            return Err("Finish saving on the computer first".into());
        }
        let full_frontend = self.browsers.get(&ip).is_some_and(|b| b.full_frontend);
        for (peer, b) in &mut self.browsers {
            if *peer == ip || gate.is_some() {
                b.denied = b.pending.take().is_some() && (*peer != ip || gate.is_none());
            }
        }
        if let Some(permit) = gate {
            self.paused = None;
            self.lease = Some(Lease {
                ip,
                writer: Uuid::new_v4(),
                full_frontend,
                full_ready: false,
                full_mutating: false,
                library_changed: false,
                provider_profile: None,
                browser_stream: None,
                browser_extensions: HashSet::new(),
                browser_theme_policy: String::new(),
                browser_commit: None,
                browser_previews: HashMap::new(),
                uploaded_files: HashSet::new(),
                key_manager_grant: None,
                since: now,
                seen: now,
                releasing: None,
                pending: None,
                used: HashSet::new(),
                _gate: permit,
            });
        }
        Ok(())
    }

    pub fn release(&mut self, force: bool) {
        if let Some(l) = &mut self.lease {
            if let Some(job) = l.pending.take() {
                let _ = job.return_to.send(failure(403));
            }
            l.releasing = Some(force || l.releasing == Some(true));
            self.browsers.remove(&l.ip);
            if force && let Some(server) = &self.running {
                server.disconnect(l.ip.into());
            }
        }
    }

    pub fn stop(&mut self, error: Option<String>) {
        self.release(true);
        self.starting = false;
        self.instance = Uuid::new_v4();
        self.origin = None;
        self.qr = None;
        self.browsers.clear();
        self.paused = None;
        self.error = error;
        if let Some(server) = self.running.take() {
            server.stop();
        }
    }

    pub fn next(&mut self, writer: Uuid) -> Value {
        self.expire(Instant::now());
        let Some(l) = self.lease.as_mut().filter(|l| l.writer == writer) else {
            return json!({"kind":"closed"});
        };
        if let Some(force) = l.releasing {
            return json!({"kind":"release","force":force});
        }
        if let Some(job) = &mut l.pending
            && let Some(action) = job.action.take()
        {
            return json!({"kind":"action","ticket":job.ticket,"action":action});
        }
        Value::Null
    }
}
