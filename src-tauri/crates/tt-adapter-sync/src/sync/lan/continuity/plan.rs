//! One mapping per peer and actual file name. A branch can be "the current
//! chat" here and a named alternative over there. Revisions are byte hashes,
//! not wall-clock times (and a fork has a different local chat integrity).
use super::{DomainError, Manifest, Result, files::validate_path};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(super) struct Link {
    pub other: String,
    pub local_hash: String,
    pub other_hash: String,
}

impl Link {
    fn reverse(&self, path: &str) -> Self {
        Self {
            other: path.into(),
            local_hash: self.other_hash.clone(),
            other_hash: self.local_hash.clone(),
        }
    }
}

pub(super) type Links = BTreeMap<String, Link>;
pub(super) type Index = BTreeMap<String, String>;

fn world(path: &str) -> Option<&str> {
    path.strip_prefix("worlds/")?.strip_suffix(".json")
}

pub(super) fn world_names(
    links: &Links,
    remote: &Manifest,
    pulls: &[Pull],
) -> BTreeMap<String, String> {
    links
        .iter()
        .map(|(local, link)| (&link.other, local))
        .chain(pulls.iter().map(|item| (&item.source, &item.dest)))
        .filter(|(source, dest)| source != dest && remote.files.contains_key(*source))
        .filter_map(|(source, dest)| Some((world(source)?.to_owned(), world(dest)?.to_owned())))
        .collect()
}

#[derive(Debug)]
pub(super) struct Pull {
    pub source: String,
    pub hash: String,
    pub dest: String,
    pub expected: Option<String>,
    pub fork: bool,
}

fn matches_kind(a: &str, b: &str) -> bool {
    if a.starts_with("settings/") {
        return a == b;
    }
    a.rsplit_once('/').map(|t| t.0) == b.rsplit_once('/').map(|t| t.0)
}

fn hash_ok(hash: &str) -> bool {
    hash.len() == 64 && hash.bytes().all(|v| v.is_ascii_hexdigit())
}

impl Manifest {
    pub(super) fn check(&self) -> Result<()> {
        for (path, hash) in &self.files {
            validate_path(path)?;
            if !hash_ok(hash) {
                return Err(DomainError::InvalidData("Invalid file revision".into()));
            }
        }
        let mut seen = BTreeSet::new();
        for (path, link) in &self.links {
            validate_path(&link.other)?;
            if !self.files.contains_key(path)
                || !matches_kind(path, &link.other)
                || !seen.insert(&link.other)
                || !hash_ok(&link.local_hash)
                || !hash_ok(&link.other_hash)
            {
                return Err(DomainError::InvalidData(
                    "Invalid continuity mapping".into(),
                ));
            }
        }
        Ok(())
    }
}

fn branch(path: &str, device: &str, reserved: &mut BTreeSet<String>) -> Result<String> {
    let (dir, name) = path.rsplit_once('/').expect("validated path");
    let (stem, ext) = name.rsplit_once('.').unwrap_or((name, ""));
    for i in 1..=10000 {
        let suffix = if i == 1 {
            String::new()
        } else {
            format!(" ({i})")
        };
        if dir == "groups" {
            let digest = super::delta::digest(format!("{path}:{device}:{i}").as_bytes());
            let number = u64::from_str_radix(&digest[..13], 16).expect("hex digest");
            let dest = format!("groups/{number}.json");
            if reserved.insert(dest.clone()) {
                return Ok(dest);
            }
            continue;
        }
        let label = if dir.starts_with("extension-store/") {
            format!(
                "-{}-{i}{}",
                &super::delta::digest(device.as_bytes())[..8],
                if ext.is_empty() {
                    String::new()
                } else {
                    format!(".{ext}")
                }
            )
        } else {
            format!(" · 来自 {device}{suffix}.{ext}")
        };
        if label.len() > 234 {
            return Err(DomainError::InvalidData("Invalid branch suffix".into()));
        }
        let mut base = stem.to_string();
        while base.len() + label.len() > 235 {
            base.pop();
        }
        let dest = format!("{dir}/{base}{label}");
        validate_path(&dest)?;
        if reserved.insert(dest.to_lowercase()) {
            return Ok(dest);
        }
    }
    Err(DomainError::Conflict(
        "No available name for this branch".into(),
    ))
}

pub(super) fn bind(links: &mut Links, dest: String, value: Link) {
    if links.get(&dest) == Some(&value) {
        return;
    }
    if links.get(&dest).is_none_or(|old| old.other != value.other) {
        links.retain(|_, old| old.other != value.other);
    }
    links.insert(dest, value);
}

// Reserve existing crossed names before matching by filename. This makes two
// simultaneous or sequential pulls resolve the same way, including after restart.
pub(super) fn plan(
    local: &Index,
    links: &mut Links,
    remote: &Manifest,
    device: &str,
) -> Result<Vec<Pull>> {
    remote.check()?;
    // Even a case-sensitive source can contain two names that land on a single
    // Windows path. Allocate aliases for both existing and in-flight collisions.
    let mut occupied: BTreeSet<_> = local.keys().map(|path| path.to_lowercase()).collect();
    let mut reserved: BTreeSet<_> = local
        .keys()
        .chain(remote.files.keys())
        .map(|k| k.to_lowercase())
        .collect();
    let mut pairs = BTreeMap::new();
    let mut used = BTreeSet::new();
    // A device can fork an already named copy before its partner fetches
    // the manifest. Prefer mappings proven by *both* current revisions over
    // an old link whose two histories have just diverged.
    for (r, claim) in &remote.links {
        let l = &claim.other;
        if l != r
            && local.get(l) == Some(&claim.other_hash)
            && remote.files.get(r) == Some(&claim.local_hash)
        {
            pairs.insert(r.clone(), l.clone());
            used.insert(l.clone());
        }
    }
    for (l, link) in links.iter() {
        if l != &link.other
            && !used.contains(l)
            && !pairs.contains_key(&link.other)
            && remote.files.contains_key(&link.other)
        {
            pairs.insert(link.other.clone(), l.clone());
            used.insert(l.clone());
        }
    }
    for (r, claim) in &remote.links {
        let l = &claim.other;
        if l != r
            && !pairs.contains_key(r)
            && !used.contains(l)
            && local.contains_key(l)
            && (local.get(l) == Some(&claim.other_hash)
                || remote.files.get(r) == Some(&claim.local_hash)
                || links.get(l).is_some_and(|old| old.other == *r))
        {
            pairs.insert(r.clone(), l.clone());
            used.insert(l.clone());
        }
    }
    let before = links.clone();
    let mut pulls = Vec::new();
    for (r, hash) in &remote.files {
        if r.starts_with("settings/") {
            continue;
        }
        let l = pairs.get(r).unwrap_or(r);
        let taken = !pairs.contains_key(r)
            && (used.contains(l) || before.get(l).is_some_and(|x| x.other != *r));
        let own = before.get(l).filter(|x| x.other == *r);
        let claim = remote
            .links
            .get(r)
            .filter(|x| x.other == *l)
            .map(|x| x.reverse(r));
        let current = local.get(l);
        let mut fork = taken;
        if !taken {
            if let Some(h) = current {
                let revision = Link {
                    other: r.clone(),
                    local_hash: h.clone(),
                    other_hash: hash.clone(),
                };
                if h == hash || own == Some(&revision) || claim.as_ref() == Some(&revision) {
                    if own != Some(&revision) {
                        // New, equal, same-name files have no previous alias to unlink.
                        if l == r && own.is_none() {
                            links.insert(l.clone(), revision);
                        } else {
                            bind(links, l.clone(), revision);
                        }
                    }
                    continue;
                }
                // A peer can acknowledge a newer shared revision before our
                // next pull. Never let a suggested alias replace an unrelated file.
                let base = claim
                    .as_ref()
                    .filter(|x| x.local_hash == *h || x.other_hash == *hash)
                    .or(own);
                if let Some(base) = base {
                    if base.other_hash == *hash {
                        bind(links, l.clone(), base.clone());
                        continue;
                    }
                    fork = base.local_hash != *h || (own.is_none() && l != r);
                } else {
                    fork = true;
                }
            } else if let Some(old) = own {
                // A local deletion does not delete the other copy or bring the
                // unchanged file straight back. A new remote version is rescued.
                if old.other_hash == *hash {
                    continue;
                }
                fork = true;
            }
        }
        if current.is_none() && !occupied.insert(l.to_lowercase()) {
            fork = true;
        }
        let dest = if fork {
            branch(l, device, &mut reserved)?
        } else {
            l.clone()
        };
        pulls.push(Pull {
            source: r.clone(),
            hash: hash.clone(),
            expected: local.get(&dest).cloned(),
            dest,
            fork,
        });
    }
    Ok(pulls)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn three_world_names_cross_case_insensitive_boundary_and_back() {
        let names = [
            "worlds/Bimbo.json",
            "worlds/BIMBO.json",
            "worlds/BIMBO (1).json",
        ];
        let phone: Index = names
            .iter()
            .enumerate()
            .map(|(i, n)| (n.to_string(), format!("{i:064x}")))
            .collect();
        let remote = Manifest {
            files: phone.clone(),
            links: Links::new(),
            confirmed: None,
        };
        // The old peer deserializes the same response without new fields.
        assert!(
            serde_json::to_value(&remote)
                .unwrap()
                .get("confirmed")
                .is_none()
        );
        for mut pc in [
            Index::new(),
            Index::from([
                (names[0].into(), phone[names[0]].clone()),
                (names[2].into(), phone[names[2]].clone()),
            ]),
        ] {
            let mut links = Links::new();
            let pulls = plan(&pc, &mut links, &remote, "iPhone").unwrap();
            let mapped = world_names(&links, &remote, &pulls);
            assert_eq!(mapped.len(), 1);
            for item in pulls {
                assert!(pc.insert(item.dest.clone(), item.hash.clone()).is_none());
                bind(
                    &mut links,
                    item.dest,
                    Link {
                        other: item.source,
                        local_hash: item.hash.clone(),
                        other_hash: item.hash,
                    },
                );
            }
            assert_eq!(
                pc.keys()
                    .map(|n| n.to_lowercase())
                    .collect::<BTreeSet<_>>()
                    .len(),
                3
            );
            assert!(plan(&pc, &mut links, &remote, "iPhone").unwrap().is_empty());
            let reply = Manifest {
                files: pc,
                links,
                confirmed: Some(true),
            };
            assert!(
                plan(&phone, &mut Links::new(), &reply, "Windows")
                    .unwrap()
                    .is_empty()
            );
        }
    }
}
