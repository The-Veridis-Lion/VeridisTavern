//! Tavern Helper has independent scope switches and per-entry switches. Never
//! treat a previous consent prompt as an authorization to run a script.
use serde_json::{Map, Value};
use std::collections::HashMap;

fn entry(item: &Value, allow_folder: bool) -> Option<Value> {
    let kind = item.get("type")?.as_str()?;
    let mut result = Map::new();
    for key in ["type", "name", "id"] {
        result.insert(
            key.into(),
            Value::String(item.get(key)?.as_str()?.to_owned()),
        );
    }
    result.insert(
        "enabled".into(),
        Value::Bool(item["enabled"].as_bool().unwrap_or(false)),
    );
    match kind {
        "folder" if allow_folder => {
            result.insert("scripts".into(), definitions(item, false));
        }
        "script" => {
            let content = item.get("content")?.as_str()?;
            result.insert("content".into(), Value::String(content.to_owned()));
            // Tavern Sync's announcement is acknowledged on the host. Its
            // connection URL and other private script state stay there.
            if item["data"]["notify_for_character"] == true {
                result.insert("data".into(), serde_json::json!({"notify_for_character": true}));
            }
            if let Some(button) = item.get("button") {
                let buttons: Vec<_> = button["buttons"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|b| {
                        Some(serde_json::json!({
                            "name": b["name"].as_str()?,
                            "visible": b["visible"].as_bool().unwrap_or(true),
                        }))
                    })
                    .collect();
                result.insert(
                    "button".into(),
                    serde_json::json!({
                        "enabled": button["enabled"].as_bool().unwrap_or(true), "buttons": buttons
                    }),
                );
            }
        }
        _ => return None,
    }
    Some(Value::Object(result))
}

pub(super) fn definitions(src: &Value, allow_folder: bool) -> Value {
    Value::Array(
        src["scripts"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|item| entry(item, allow_folder))
            .collect(),
    )
}

pub(super) fn global(src: &Value) -> Value {
    let mut script = Map::new();
    for group in ["enabled", "popuped"] {
        let mut switches = Map::new();
        if group == "enabled" {
            switches.insert(
                "global".into(),
                Value::Bool(src[group]["global"].as_bool().unwrap_or(false)),
            );
        }
        for key in ["characters", "presets", "worldbooks"] {
            if let Some(names) = src[group][key].as_array() {
                let names = names
                    .iter()
                    .filter(|v| v.as_str().is_some_and(super::name))
                    .cloned()
                    .collect();
                switches.insert(key.into(), Value::Array(names));
            }
        }
        script.insert(group.into(), Value::Object(switches));
    }
    script.insert("scripts".into(), definitions(src, true));
    Value::Object(script)
}

/// Move existing definitions by ID, preserving executable source and private data.
/// The complete layout must contain every native identity exactly once.
pub(super) fn apply_layout(native: &mut Value, layout: &[Value]) -> Option<()> {
    fn index<'a>(items: &'a [Value], nodes: &mut HashMap<&'a str, &'a Value>) -> Option<()> {
        for item in items {
            if nodes.insert(item.get("id")?.as_str()?, item).is_some() {
                return None;
            }
            if item["type"] == "folder" {
                index(item.get("scripts")?.as_array()?, nodes)?;
            }
        }
        Some(())
    }

    fn merge(
        layout: &[Value],
        nodes: &mut HashMap<&str, &Value>,
        allow_folder: bool,
    ) -> Option<Vec<Value>> {
        layout
            .iter()
            .map(|item| {
                let requested = item.as_object()?;
                let kind = item.get("type")?.as_str()?;
                let id = item.get("id")?.as_str()?;
                let name = item.get("name")?.as_str()?;
                let enabled = item.get("enabled")?.as_bool()?;
                let previous = nodes.remove(id)?;
                if previous["type"] != kind || name.len() > 1024 {
                    return None;
                }
                let extra_key = match kind {
                    "folder" if allow_folder => "scripts",
                    "script" => "button",
                    _ => return None,
                };
                if requested.keys().any(|key| {
                    !["type", "id", "name", "enabled", extra_key].contains(&key.as_str())
                }) {
                    return None;
                }
                let mut updated = previous.as_object()?.clone();
                updated.insert("name".into(), Value::String(name.to_owned()));
                updated.insert("enabled".into(), Value::Bool(enabled));
                if kind == "folder" {
                    let children = merge(item.get("scripts")?.as_array()?, nodes, false)?;
                    updated.insert("scripts".into(), Value::Array(children));
                } else if let Some(button) = item.get("button") {
                    let enabled = button.get("enabled")?.as_bool()?;
                    let buttons = button
                        .get("buttons")?
                        .as_array()?
                        .iter()
                        .map(|entry| {
                            let name = entry.get("name")?.as_str()?;
                            let visible = entry.get("visible")?.as_bool()?;
                            let mut previous = previous["button"]["buttons"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .find(|button| button["name"] == name)
                                .and_then(Value::as_object)
                                .cloned()
                                .unwrap_or_default();
                            previous.insert("name".into(), Value::String(name.to_owned()));
                            previous.insert("visible".into(), Value::Bool(visible));
                            Some(Value::Object(previous))
                        })
                        .collect::<Option<Vec<_>>>()?;
                    let mut button = previous["button"].as_object().cloned().unwrap_or_default();
                    button.insert("enabled".into(), Value::Bool(enabled));
                    button.insert("buttons".into(), Value::Array(buttons));
                    updated.insert("button".into(), Value::Object(button));
                }
                Some(Value::Object(updated))
            })
            .collect()
    }

    let mut nodes = HashMap::new();
    index(native.as_array()?, &mut nodes)?;
    let updated = merge(layout, &mut nodes, true)?;
    if !nodes.is_empty() {
        return None;
    }
    *native = Value::Array(updated);
    Some(())
}
