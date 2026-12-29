//! Group definitions index JSONL payloads by filename stem. Keep that index
//! usable when a peer's history needs a different name on this device.
use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use serde_json::{Value, value::RawValue};
use tt_domain::models::group::Group;

use super::{DomainError, Result, files};

type Object<'a> = BTreeMap<String, &'a RawValue>;
type Names = BTreeMap<String, String>;

const GROUPS: &str = "groups/";
const CHATS: &str = "group chats/";
const CARDS: &str = "characters/";
const WORLDS: &str = "worlds/";

fn invalid() -> DomainError {
    DomainError::InvalidData("Invalid group or group chat continuity data".into())
}

fn json(value: impl Serialize) -> Result<String> {
    serde_json::to_string(&value).map_err(|_| invalid())
}

fn object(data: &str) -> Result<Object<'_>> {
    serde_json::from_str(data).map_err(|_| invalid())
}

fn file_stem<'a>(path: &'a str, dir: &str, ext: &str) -> Option<&'a str> {
    path.strip_prefix(dir)?.strip_suffix(ext)
}

fn mapped_name(names: &Names, dir: &str, name: &str, ext: &str) -> Option<String> {
    let path = names.get(&format!("{dir}{name}{ext}"))?;
    Some(file_stem(path, dir, ext)?.to_owned())
}

fn lookup_chat(names: &Names, id: &str) -> String {
    mapped_name(names, CHATS, id, ".jsonl").unwrap_or_else(|| id.to_owned())
}

fn lookup_member(names: &Names, name: &str) -> String {
    mapped_name(names, CARDS, name, "").unwrap_or_else(|| name.to_owned())
}

fn file_id(value: &RawValue) -> Result<String> {
    serde_json::from_str::<String>(value.get())
        .or_else(|_| serde_json::from_str::<u64>(value.get()).map(|n| n.to_string()))
        .or_else(|_| serde_json::from_str::<i64>(value.get()).map(|n| n.to_string()))
        .map_err(|_| invalid())
}

struct Document<'a> {
    text: &'a str,
    fields: Object<'a>,
    id: String,
    current: String,
    chats: Vec<String>,
    past: Object<'a>,
}

impl<'a> Document<'a> {
    fn read(bytes: &'a [u8]) -> Result<Self> {
        let text = std::str::from_utf8(bytes).map_err(|_| invalid())?;
        let fields = object(text)?;
        let id = file_id(fields.get("id").ok_or_else(invalid)?)?;
        files::validate_path(&format!("{GROUPS}{id}.json"))?;
        let past = fields
            .get("past_metadata")
            .map(|raw| object(raw.get()))
            .transpose()?
            .unwrap_or_default();
        let mut chats: Vec<String> = fields
            .get("chats")
            .map(|raw| {
                let entries: Vec<&RawValue> =
                    serde_json::from_str(raw.get()).map_err(|_| invalid())?;
                entries.into_iter().map(file_id).collect::<Result<_>>()
            })
            .transpose()?
            .unwrap_or_default();
        let current = fields
            .get("chat_id")
            .map(|value| file_id(value))
            .transpose()?
            .filter(|current| !current.is_empty())
            .or_else(|| chats.last().cloned())
            .unwrap_or_else(|| id.clone());
        if !chats.contains(&current) {
            chats.push(current.clone());
        }
        for chat in chats
            .iter()
            .map(String::as_str)
            .chain(past.keys().map(String::as_str))
        {
            files::validate_path(&format!("{CHATS}{chat}.jsonl"))?;
        }
        Ok(Self {
            text,
            fields,
            id,
            current,
            chats,
            past,
        })
    }

    fn patch(&self, updates: BTreeMap<&str, String>) -> Result<Vec<u8>> {
        let mut edits = Vec::new();
        let mut missing = String::new();
        for (key, value) in updates {
            if let Some(raw) = self.fields.get(key) {
                if raw.get() != value {
                    let start = raw.get().as_ptr() as usize - self.text.as_ptr() as usize;
                    edits.push((start, start + raw.get().len(), value));
                }
            } else {
                missing.push_str(&format!("\"{key}\":{value},"));
            }
        }
        if !missing.is_empty() {
            let start = self.text.find('{').ok_or_else(invalid)? + 1;
            edits.push((start, start, missing));
        }
        edits.sort_by_key(|(start, _, _)| *start);
        let mut result = Vec::with_capacity(self.text.len());
        let mut end = 0;
        for (start, next, value) in edits {
            result.extend_from_slice(&self.text.as_bytes()[end..start]);
            result.extend_from_slice(value.as_bytes());
            end = next;
        }
        result.extend_from_slice(&self.text.as_bytes()[end..]);
        Ok(result)
    }
}

/// Older SillyTavern exports can begin directly with a group message.
pub(super) fn has_chat_header(bytes: &[u8]) -> Result<bool> {
    let text = std::str::from_utf8(bytes).map_err(|_| invalid())?;
    let first = text
        .trim_start()
        .trim_start_matches('\u{feff}')
        .trim_start()
        .lines()
        .next()
        .ok_or_else(invalid)?;
    let fields = object(first)?;
    Ok(fields.contains_key("chat_metadata") || !fields.contains_key("mes"))
}

pub(super) fn validate(path: &str, data: &[u8]) -> Result<()> {
    if path.starts_with(CHATS) {
        if has_chat_header(data)? {
            return files::validate_chat(data).map(|_| ());
        }
        let text = std::str::from_utf8(data).map_err(|_| invalid())?;
        for line in text
            .trim_start()
            .trim_start_matches('\u{feff}')
            .lines()
            .map(str::trim)
        {
            if line.is_empty() {
                continue;
            }
            let row = object(line)?;
            if let Some(extra) = row.get("extra")
                && extra.get().starts_with('{')
                && object(extra.get())?
                    .get("veridis_incomplete")
                    .is_some_and(|value| value.get() == "true")
            {
                return Err(invalid());
            }
        }
        return Ok(());
    }

    let doc = Document::read(data)?;
    if file_stem(path, GROUPS, ".json") != Some(doc.id.as_str()) {
        return Err(invalid());
    }
    native_group(data, &doc).map(|_| ())
}

// Validate against the native schema after projecting the fields supported by
// its legacy loader. The original document is retained for transport.
fn native_group(data: &[u8], doc: &Document<'_>) -> Result<Group> {
    let mut model: Value = serde_json::from_slice(data).map_err(|_| invalid())?;
    let group = model.as_object_mut().ok_or_else(invalid)?;
    group.insert("id".into(), Value::String(doc.id.clone()));
    group.insert("chat_id".into(), Value::String(doc.current.clone()));
    group.insert(
        "chats".into(),
        serde_json::to_value(&doc.chats).map_err(|_| invalid())?,
    );
    if let Some(strategy) = group.get_mut("activation_strategy") {
        match strategy {
            Value::Null => *strategy = 0.into(),
            Value::Bool(enabled) => *strategy = i32::from(*enabled).into(),
            _ => {}
        }
    }
    for field in ["date_added", "date_last_chat"] {
        if let Some(Value::Number(number)) = group.get_mut(field)
            && number.is_f64()
            && let Some(value) = number.as_f64()
            && (i64::MIN as f64..=i64::MAX as f64).contains(&value)
        {
            *number = (value as i64).into();
        }
    }
    serde_json::from_value::<Group>(model).map_err(|_| invalid())
}

fn world_names(names: &Names) -> Names {
    names
        .iter()
        .filter_map(|(source, dest)| {
            Some((
                file_stem(source, WORLDS, ".json")?.to_owned(),
                file_stem(dest, WORLDS, ".json")?.to_owned(),
            ))
        })
        .collect()
}

fn remap_metadata(raw: &RawValue, worlds: &Names) -> Result<String> {
    let text = raw.get();
    if !text.starts_with('{') || worlds.is_empty() {
        return Ok(text.to_owned());
    }
    let fields = object(text)?;
    if let Some(world) = fields.get("world_info")
        && let Ok(name) = serde_json::from_str::<String>(world.get())
        && let Some(dest) = worlds.get(&name)
    {
        let start = world.get().as_ptr() as usize - text.as_ptr() as usize;
        let mut updated = text.to_owned();
        updated.replace_range(start..start + world.get().len(), &json(dest)?);
        return Ok(updated);
    }
    Ok(text.to_owned())
}

fn encode_past(past: BTreeMap<String, String>) -> Result<String> {
    // RawValue preserves number precision and extension payload representation.
    let values = past
        .into_iter()
        .map(|(key, value)| Ok((key, RawValue::from_string(value).map_err(|_| invalid())?)))
        .collect::<Result<BTreeMap<_, _>>>()?;
    json(values)
}

fn remap_group(
    doc: &Document<'_>,
    dest_id: &str,
    names: &Names,
    local: Option<&Document<'_>>,
) -> Result<Vec<u8>> {
    let worlds = world_names(names);
    let remote_current = lookup_chat(names, &doc.current);
    let current = local.map_or(remote_current.as_str(), |local| local.current.as_str());
    let mut chats = local.map_or_else(Vec::new, |local| local.chats.clone());
    let mut known: BTreeSet<_> = chats.iter().cloned().collect();
    for chat in &doc.chats {
        let target = lookup_chat(names, chat);
        if known.insert(target.clone()) {
            chats.push(target);
        }
    }

    let mut updates = BTreeMap::new();
    if dest_id != doc.id {
        updates.insert("id", json(dest_id)?);
        const LABEL: &str = " · 同步分支";
        let already_labeled = local.is_none()
            || local.is_some_and(|local| {
                local
                    .fields
                    .get("name")
                    .and_then(|raw| serde_json::from_str::<String>(raw.get()).ok())
                    .is_some_and(|name| name.ends_with(LABEL))
            });
        if already_labeled
            && let Some(raw) = doc.fields.get("name")
            && let Ok(name) = serde_json::from_str::<String>(raw.get())
            && !name.ends_with(LABEL)
        {
            updates.insert("name", json(format!("{name}{LABEL}"))?);
        }
    }
    let stored_current = doc
        .fields
        .get("chat_id")
        .and_then(|raw| serde_json::from_str::<String>(raw.get()).ok());
    if stored_current.as_deref() != Some(current) {
        updates.insert("chat_id", json(current)?);
    }
    let stored_chats = doc
        .fields
        .get("chats")
        .and_then(|raw| serde_json::from_str::<Vec<String>>(raw.get()).ok());
    if stored_chats.as_ref() != Some(&chats) {
        updates.insert("chats", json(chats)?);
    }
    for field in ["members", "disabled_members"] {
        if let Some(raw) = doc.fields.get(field) {
            let members: Vec<String> = serde_json::from_str(raw.get()).map_err(|_| invalid())?;
            let mapped: Vec<_> = members
                .iter()
                .map(|name| lookup_member(names, name))
                .collect();
            if mapped != members {
                updates.insert(field, json(mapped)?);
            }
        }
    }

    let initial_past: BTreeMap<_, _> = doc
        .past
        .iter()
        .map(|(key, raw)| (key.clone(), raw.get().to_owned()))
        .collect();
    let mut past = BTreeMap::new();
    for (id, raw) in &doc.past {
        past.insert(lookup_chat(names, id), remap_metadata(raw, &worlds)?);
    }
    let remote_metadata = doc
        .fields
        .get("chat_metadata")
        .map(|raw| remap_metadata(raw, &worlds))
        .transpose()?;
    if let Some(local) = local {
        // Group chat metadata in the JSONL remains authoritative. Retain the
        // local display selection and its fallback metadata in the index.
        for (id, raw) in &local.past {
            past.entry(id.clone())
                .or_insert_with(|| raw.get().to_owned());
        }
        if remote_current != current
            && let Some(metadata) = remote_metadata
        {
            past.insert(remote_current, metadata);
        }
        let local_metadata = local
            .fields
            .get("chat_metadata")
            .map_or("{}", |raw| raw.get());
        if doc.fields.get("chat_metadata").map(|raw| raw.get()) != Some(local_metadata) {
            updates.insert("chat_metadata", local_metadata.to_owned());
        }
    } else if let Some(metadata) = remote_metadata
        && doc.fields.get("chat_metadata").map(|raw| raw.get()) != Some(metadata.as_str())
    {
        updates.insert("chat_metadata", metadata);
    }
    if past != initial_past {
        updates.insert("past_metadata", encode_past(past)?);
    }
    doc.patch(updates)
}

pub(super) fn remap(path: &str, dest: &str, data: Vec<u8>, names: &Names) -> Result<Vec<u8>> {
    if let Some(id) = file_stem(dest, GROUPS, ".json") {
        return remap_group(&Document::read(&data)?, id, names, None);
    }
    if path.starts_with(CHATS) {
        if has_chat_header(&data)? {
            return files::remap_world_references("chats/", data, &world_names(names));
        }
        // The native group viewer always consumes the first row as its header.
        // Install an empty header for old exports without sacrificing message 1.
        let chat = std::str::from_utf8(&data).map_err(|_| invalid())?;
        let chat = chat
            .trim_start()
            .trim_start_matches('\u{feff}')
            .trim_start();
        let mut normalized =
            b"{\"chat_metadata\":{},\"user_name\":\"unused\",\"character_name\":\"unused\"}\n"
                .to_vec();
        normalized.extend_from_slice(chat.as_bytes());
        return Ok(normalized);
    }
    Ok(data)
}

pub(super) fn needs_merge(data: &[u8], names: &Names) -> Result<bool> {
    let doc = Document::read(data)?;
    Ok(doc.chats.iter().any(|id| {
        mapped_name(names, CHATS, id, ".jsonl").is_some_and(|dest| !doc.chats.contains(&dest))
    }))
}

pub(super) fn merge_chat_references(
    local: &[u8],
    incoming: Vec<u8>,
    names: &Names,
) -> Result<Vec<u8>> {
    let local = Document::read(local)?;
    remap_group(&Document::read(&incoming)?, &local.id, names, Some(&local))
}

fn settings_only(group: Group) -> Result<Value> {
    let mut value = serde_json::to_value(group).map_err(|_| invalid())?;
    let fields = value.as_object_mut().ok_or_else(invalid)?;
    for key in [
        "id",
        "chat_id",
        "chats",
        "chat_metadata",
        "past_metadata",
        "date_added",
        "create_date",
        "chat_size",
        "date_last_chat",
    ] {
        fields.remove(key);
    }
    Ok(value)
}

/// Navigation and history changes update the same manifest as editing the
/// group itself. Only the latter should create a separate group on conflict.
pub(super) fn same_group_settings(local: &[u8], incoming: &[u8], names: &Names) -> Result<bool> {
    let local_doc = Document::read(local)?;
    let inbound = remap_group(
        &Document::read(incoming)?,
        &local_doc.id,
        names,
        Some(&local_doc),
    )?;
    let local_settings = settings_only(native_group(local, &local_doc)?)?;
    let incoming_settings = settings_only(native_group(&inbound, &Document::read(&inbound)?)?)?;
    Ok(local_settings == incoming_settings)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GROUP: &str = "groups/1720010000000.json";
    const INCOMING: &[u8] = br#"{"id":"1720010000000","name":"Fixture","members":["Eve.png"],"disabled_members":["Eve.png"],"chat_id":"start","chats":["start","incoming-only"],"chat_metadata":{"world_info":"BIMBO","opaque":9007199254740993},"past_metadata":{"incoming-only":{"world_info":"BIMBO"}},"extension":{"label":"start","opaque":9007199254740993}}"#;

    fn names() -> Names {
        Names::from([
            (
                "group chats/start.jsonl".into(),
                "group chats/start from peer.jsonl".into(),
            ),
            (
                "group chats/incoming-only.jsonl".into(),
                "group chats/incoming-copy.jsonl".into(),
            ),
            (
                "characters/Eve.png".into(),
                "characters/Eve paired.png".into(),
            ),
            (
                "worlds/BIMBO.json".into(),
                "worlds/BIMBO paired.json".into(),
            ),
        ])
    }

    #[test]
    fn a_received_group_lists_remapped_current_and_historical_payloads() {
        validate(GROUP, INCOMING).unwrap();
        let dest = "groups/1720010000001.json";
        let renamed = remap(GROUP, dest, INCOMING.to_vec(), &names()).unwrap();
        validate(dest, &renamed).unwrap();
        let model: Group = serde_json::from_slice(&renamed).unwrap();
        assert_eq!(model.id, "1720010000001");
        assert_eq!(model.name, "Fixture · 同步分支");
        assert_eq!(model.chat_id, "start from peer");
        assert_eq!(model.chats, ["start from peer", "incoming-copy"]);
        assert_eq!(model.members, ["Eve paired.png"]);
        assert_eq!(model.disabled_members, ["Eve paired.png"]);
        assert_eq!(model.chat_metadata["world_info"], "BIMBO paired");
        assert_eq!(
            model.past_metadata["incoming-copy"]["world_info"],
            "BIMBO paired"
        );
        assert_eq!(
            model.additional["extension"]["opaque"].as_u64(),
            Some(9007199254740993)
        );
    }

    #[test]
    fn a_shared_group_keeps_both_sides_history_and_the_local_current_chat() {
        let local = br#"{"id":"1720010000000","name":"Fixture","chat_id":"start","chats":["start","local-only"],"chat_metadata":{"origin":"local"},"past_metadata":{"local-only":{"origin":"local"}}}"#;
        assert!(needs_merge(local, &names()).unwrap());
        let merged = merge_chat_references(local, INCOMING.to_vec(), &names()).unwrap();
        validate(GROUP, &merged).unwrap();
        let model: Group = serde_json::from_slice(&merged).unwrap();
        assert_eq!(model.chat_id, "start");
        assert_eq!(
            model.chats,
            ["start", "local-only", "start from peer", "incoming-copy"]
        );
        assert_eq!(model.chat_metadata["origin"], "local");
        assert_eq!(model.past_metadata["local-only"]["origin"], "local");
        assert_eq!(
            model.past_metadata["start from peer"]["world_info"],
            "BIMBO paired"
        );
        assert!(!needs_merge(&merged, &names()).unwrap());
        assert_eq!(
            merged,
            merge_chat_references(&merged, INCOMING.to_vec(), &names()).unwrap()
        );
    }

    #[test]
    fn group_navigation_changes_do_not_count_as_a_roster_or_settings_conflict() {
        let local = br#"{"id":"1720010000000","name":"Fixture","members":["Eve paired.png"],"disabled_members":["Eve paired.png"],"chat_id":"other","chats":["other"],"auto_mode_delay":5,"date_last_chat":1700100001,"chat_metadata":{"origin":"local"},"extension":{"label":"start","opaque":9007199254740993}}"#;
        assert!(same_group_settings(local, INCOMING, &names()).unwrap());
        let roster_changed = br#"{"id":"1720010000000","name":"Fixture","members":["Another.png"],"chat_id":"start","chats":["start"]}"#;
        assert!(!same_group_settings(local, roster_changed, &names()).unwrap());
    }

    #[test]
    fn accepts_native_and_legacy_group_chats_while_excluding_interrupted_messages() {
        let path = "group chats/start.jsonl";
        let legacy = b"{\"name\":\"Character\",\"mes\":\"old export\"}\n";
        let modern = b"{\"user_name\":\"unused\",\"character_name\":\"unused\",\"chat_metadata\":{\"integrity\":\"group-1\",\"world_info\":\"BIMBO\"}}\n{\"name\":\"Character\",\"mes\":\"BIMBO\"}\n";
        for data in [legacy.as_slice(), modern.as_slice()] {
            validate(path, data).unwrap();
        }
        assert!(!has_chat_header(legacy).unwrap());
        assert!(has_chat_header(modern).unwrap());
        let normalized = remap(path, path, legacy.to_vec(), &names()).unwrap();
        assert!(has_chat_header(&normalized).unwrap());
        assert!(normalized.ends_with(legacy));
        let renamed = remap(path, path, modern.to_vec(), &names()).unwrap();
        assert_eq!(
            files::world_reference("chats/", &renamed)
                .unwrap()
                .as_deref(),
            Some("BIMBO paired")
        );
        assert!(renamed.ends_with(b"{\"name\":\"Character\",\"mes\":\"BIMBO\"}\n"));
        assert!(
            validate(
                path,
                b"{\"mes\":\"draft\",\"extra\":{\"veridis_incomplete\":true}}"
            )
            .is_err()
        );
        assert!(validate("groups/wrong-id.json", INCOMING).is_err());
        assert!(
            validate(
                GROUP,
                br#"{"id":"1720010000000","name":"Fixture","chat_id":"../escape","chats":[]}"#
            )
            .is_err()
        );
    }
}
