use serde_json::{Map, Value};

// Chat completion settings shared by the prompt builder and parameter controls.
// Presets use different keys for the legacy sampler fields.
pub(super) const SAMPLER_FIELDS: &[(&str, &str)] = &[
    ("temperature", "temp_openai"),
    ("frequency_penalty", "freq_pen_openai"),
    ("presence_penalty", "pres_pen_openai"),
    ("top_p", "top_p_openai"),
    ("top_k", "top_k_openai"),
    ("min_p", "min_p_openai"),
    ("top_a", "top_a_openai"),
    ("repetition_penalty", "repetition_penalty_openai"),
];

pub(super) const PRESET_FIELDS: &[&str] = &[
    "openai_max_context",
    "openai_max_tokens",
    "max_context_unlocked",
    "stream_openai",
    "prompts",
    "prompt_order",
    "send_if_empty",
    "impersonation_prompt",
    "new_chat_prompt",
    "new_group_chat_prompt",
    "new_example_chat_prompt",
    "continue_nudge_prompt",
    "group_nudge_prompt",
    "wi_format",
    "scenario_format",
    "personality_format",
    "names_behavior",
    "bias_preset_selected",
    "assistant_prefill",
    "assistant_impersonation",
    "use_sysprompt",
    "claude_fast_mode",
    "squash_system_messages",
    "continue_prefill",
    "continue_postfix",
    "show_thoughts",
    "reasoning_effort",
    "verbosity",
    "seed",
    "n",
];

const SESSION_FIELDS: &[&str] = &[
    "chat_completion_source",
    "custom_api_format",
    "opencode_api_format",
    "bias_presets",
    "custom_prompt_post_processing",
    "openai_model",
    "opencode_model",
    "claude_model",
    "google_model",
    "vertexai_model",
    "openrouter_model",
    "ai21_model",
    "mistralai_model",
    "custom_model",
    "cohere_model",
    "perplexity_model",
    "groq_model",
    "siliconflow_model",
    "minimax_model",
    "aws_bedrock_model",
    "electronhub_model",
    "chutes_model",
    "nanogpt_model",
    "deepseek_model",
    "aimlapi_model",
    "xai_model",
    "pollinations_model",
    "cometapi_model",
    "moonshot_model",
    "fireworks_model",
    "azure_openai_model",
    "zai_model",
    "workers_ai_model",
];

fn copy_fields(src: &Value, dst: &mut Map<String, Value>, fields: &[&str]) {
    for &key in fields {
        if let Some(value) = src.get(key) {
            dst.insert(key.into(), value.clone());
        }
    }
}

fn preset_extensions(src: &Value) -> Value {
    let mut dst = Map::new();
    copy_fields(src, &mut dst, &["regex_scripts", "entryGrouping"]);
    if let Some(helper) = src.get("tavern_helper") {
        dst.insert(
            "tavern_helper".into(),
            serde_json::json!({
                "scripts": super::helper_scripts::definitions(helper, true)
            }),
        );
    }
    if let Some(toolkit) = src.get("baibaiToolkit") {
        let mut grouping = Map::new();
        copy_fields(
            toolkit,
            &mut grouping,
            &["presetPromptGroups", "regexGroups"],
        );
        dst.insert("baibaiToolkit".into(), Value::Object(grouping));
    }
    if let Some(omit) = src.pointer("/tauritavern/omit_params") {
        dst.insert(
            "tauritavern".into(),
            serde_json::json!({"omit_params": omit}),
        );
    }
    Value::Object(dst)
}

pub fn browser_preset(preset: &Value) -> Value {
    let mut exported = Map::new();
    copy_fields(preset, &mut exported, PRESET_FIELDS);
    for &(key, _) in SAMPLER_FIELDS {
        copy_fields(preset, &mut exported, &[key]);
    }
    if let Some(extensions) = preset.get("extensions") {
        exported.insert("extensions".into(), preset_extensions(extensions));
    }
    Value::Object(exported)
}

pub(super) fn apply_browser_edits(native: &mut Value, changes: &Map<String, Value>) -> Option<()> {
    let native = native.as_object_mut()?;
    for key in PRESET_FIELDS
        .iter()
        .copied()
        .chain(SAMPLER_FIELDS.iter().map(|&(key, _)| key))
    {
        if let Some(value) = changes.get(key) {
            native.insert(key.into(), value.clone());
        }
    }
    let Some(extensions) = changes
        .get("extensions")
        .and_then(Value::as_object)
        .filter(|extensions| !extensions.is_empty())
    else {
        return Some(());
    };
    let destination = native
        .entry("extensions")
        .or_insert_with(|| Value::Object(Map::new()));
    let destination = destination.as_object_mut()?;
    for key in ["regex_scripts", "entryGrouping"] {
        if let Some(value) = extensions.get(key) {
            destination.insert(key.into(), value.clone());
        }
    }
    for (key, fields) in [
        ("baibaiToolkit", &["presetPromptGroups", "regexGroups"][..]),
        ("tauritavern", &["omit_params"][..]),
    ] {
        if let Some(value) = extensions.get(key) {
            let target = destination
                .entry(key)
                .or_insert_with(|| Value::Object(Map::new()));
            copy_fields(value, target.as_object_mut()?, fields);
        }
    }
    Some(())
}

pub(super) fn project(
    dst: &mut Value,
    src: &Value,
    aggregate: &Value,
    result: &mut Map<String, Value>,
) -> Option<()> {
    let dst = dst.as_object_mut()?;
    let selected = src.get("preset_settings_openai").and_then(Value::as_str);
    let preset = selected.and_then(|name| {
        let index = aggregate
            .get("openai_setting_names")?
            .as_array()?
            .iter()
            .position(|entry| entry.as_str() == Some(name))?;
        let text = aggregate.get("openai_settings")?.get(index)?.as_str()?;
        serde_json::from_str::<Value>(text)
            .ok()
            .filter(Value::is_object)
    });
    let mut presets = Vec::new();
    let mut names = Vec::new();
    if let Some(preset) = &preset {
        presets.push(Value::String(browser_preset(preset).to_string()));
        names.push(Value::String(selected?.to_owned()));
    }
    // Keep multi-megabyte inactive presets off the startup path.
    for name in aggregate["openai_setting_names"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        if Some(name) != selected && super::name(name) {
            names.push(Value::String(name.to_owned()));
            presets.push(Value::String(r#"{"__vtDeferred":true}"#.to_owned()));
        }
    }
    result.insert("openai_settings".into(), Value::Array(presets));
    result.insert("openai_setting_names".into(), Value::Array(names));

    // A loaded session can have slider and prompt edits beyond the saved preset.
    // Reuse those effective values and fill missing fields for older settings.
    if let Some(preset) = &preset {
        copy_fields(preset, dst, PRESET_FIELDS);
    }
    copy_fields(src, dst, PRESET_FIELDS);
    copy_fields(src, dst, SESSION_FIELDS);
    for &(preset_key, settings_key) in SAMPLER_FIELDS {
        if let Some(value) = src
            .get(settings_key)
            .or_else(|| preset.as_ref()?.get(preset_key))
        {
            dst.insert(settings_key.into(), value.clone());
        }
    }
    if let Some(name) = selected {
        dst.insert("preset_settings_openai".into(), Value::String(name.into()));
    }
    if let Some(extensions) = src
        .get("extensions")
        .or_else(|| preset.as_ref()?.get("extensions"))
    {
        dst.insert("extensions".into(), preset_extensions(extensions));
    }
    // The connection is managed by the desktop for the lifetime of this lease.
    dst.insert("bind_preset_to_connection".into(), Value::Bool(false));
    Some(())
}
