//! The pairing list also serves legacy manual transfers. Never infer consent
//! to automatic transfers from membership in that list or a previous pairing.
use super::{
    Continuity, ContinuitySelection, ContinuityStatus, Pending, Result, delta, read_json_file,
    write_json_file,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use tt_domain::errors::DomainError;
use ttsync_contract::peer::PeerGrant;

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Policy {
    pub enabled: bool,
    pub selection: ContinuitySelection,
    bindings: BTreeMap<String, String>,
}

pub(super) fn binding(grant: &PeerGrant) -> String {
    delta::digest(
        format!(
            "{}:{}:{}",
            grant.device_id,
            grant.paired_at_ms,
            delta::digest(&grant.public_key)
        )
        .as_bytes(),
    )
}

impl Policy {
    pub(super) fn authorized(&self, grant: &PeerGrant) -> bool {
        grant.permissions.read
            && self.bindings.get(&grant.device_id.to_string()) == Some(&binding(grant))
    }
    pub(super) fn allows(&self, path: &str) -> bool {
        (self.selection.chats && path.starts_with("chats/"))
            || (self.selection.characters && path.starts_with("characters/"))
    }
}

impl Continuity {
    pub(super) async fn restore(&self) -> Result<()> {
        let p = self.config_path();
        if !p.is_file() {
            return Ok(());
        }
        // An early local preview persisted a bool with no device selection.
        // A legacy switch cannot authorize any transfers.
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Saved {
            Current(Policy),
            Preview(bool),
        }
        let policy = match read_json_file::<Saved>(&p).await? {
            Saved::Current(mut policy) => {
                self.prune(&mut policy).await?;
                policy
            }
            Saved::Preview(_enabled) => Policy::default(),
        };
        let mut s = self.state();
        s.status.enabled = policy.enabled;
        s.status.selection = policy.selection.clone();
        s.status.state = if policy.enabled { "waiting" } else { "off" }.into();
        s.policy = policy;
        Ok(())
    }

    async fn prune(&self, policy: &mut Policy) -> Result<()> {
        if policy.bindings.is_empty() {
            policy.selection.device_ids.clear();
            return Ok(());
        }
        let peers = self.0.store.load_paired_devices().await?;
        policy.bindings.retain(|id, tag| {
            policy.selection.device_ids.contains(id)
                && peers.iter().any(|p| {
                    p.grant.device_id.as_str() == id
                        && p.grant.permissions.read
                        && binding(&p.grant) == *tag
                })
        });
        policy
            .selection
            .device_ids
            .retain(|id| policy.bindings.contains_key(id));
        Ok(())
    }

    pub(super) async fn configure(
        &self,
        enabled: Option<bool>,
        selection: Option<ContinuitySelection>,
    ) -> Result<ContinuityStatus> {
        self.init().await?;
        let _guard = self.0.config.lock().await;
        let mut next = self.state().policy.clone();
        if let Some(enable) = enabled {
            next.enabled = enable;
        }
        if let Some(mut choice) = selection {
            if !choice.chats && !choice.characters {
                return Err(DomainError::InvalidData(
                    "Select chats or characters".into(),
                ));
            }
            choice.device_ids.sort();
            choice.device_ids.dedup();
            let peers = self.0.store.load_paired_devices().await?;
            next.bindings.clear();
            for id in &choice.device_ids {
                let grant = &peers
                    .iter()
                    .find(|p| p.grant.device_id.as_str() == id && p.grant.permissions.read)
                    .ok_or_else(|| DomainError::InvalidData("Select a paired device".into()))?
                    .grant;
                next.bindings.insert(id.clone(), binding(grant));
            }
            next.selection = choice;
        } else if enabled != Some(false) {
            self.prune(&mut next).await?;
        }
        if self.state().policy != next {
            write_json_file(&self.config_path(), &next).await?;
            let status = {
                let mut s = self.state();
                s.epoch += 1;
                s.pending = Pending::default();
                s.status.enabled = next.enabled;
                if s.status.selection != next.selection {
                    s.status.last_sync_ms = None;
                }
                s.status.selection = next.selection.clone();
                s.status.state = if next.enabled { "waiting" } else { "off" }.into();
                s.policy = next;
                s.status.clone()
            };
            self.0.events.status(status);
            self.schedule(None, true);
        }
        Ok(self.state().status.clone())
    }
}
