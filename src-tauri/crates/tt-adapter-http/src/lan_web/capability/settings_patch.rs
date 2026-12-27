use super::{completion_preset, name};
use serde::Deserialize;
use serde_json::{Map, Value, json};

pub(super) const COMMON: &[&str] = &[
    "username",
    "user_avatar",
    "active_character",
    "active_group",
    "amount_gen",
    "max_context",
    "firstRun",
    "background",
    "swipes",
    "tags",
    "tag_map",
    "world_info_settings",
];
pub(super) const POWER: &[&str] = &[
    "theme",
    "fast_ui_mode",
    "theme_bindings",
    "theme_fallback",
    "border_color",
    "toastr_position",
    "reduced_motion",
    "expand_message_actions",
    "compact_input_area",
    "timestamp_model_icon",
    "message_token_count_enabled",
    "timer_enabled",
    "show_swipe_num_all_messages",
    "media_display",
    "avatar_style",
    "chat_display",
    "chat_width",
    "font_scale",
    "blur_strength",
    "shadow_width",
    "main_text_color",
    "italics_text_color",
    "underline_text_color",
    "quote_text_color",
    "chat_tint_color",
    "blur_tint_color",
    "user_mes_blur_tint_color",
    "bot_mes_blur_tint_color",
    "shadow_color",
    "custom_css",
    "noShadows",
    "waifuMode",
    "auto_fix_generated_markdown",
    "markdown_escape_strings",
    "send_on_enter",
    "timestamps_enabled",
    "mesIDDisplay_enabled",
    "hideChatAvatars_enabled",
    "auto_scroll_chat_to_bottom",
    "auto_load_chat",
    "personas",
    "persona_descriptions",
    "persona",
    "default_persona",
    "persona_description",
    "persona_description_position",
    "persona_description_depth",
    "persona_description_role",
    "persona_description_lorebook",
    "tokenizer",
    "token_padding",
    "collapse_newlines",
    "strip_examples",
    "pin_examples",
    "trim_sentences",
    "custom_stopping_strings",
    "custom_stopping_strings_macro",
];
pub(super) const REASONING: &[&str] = &[
    "name",
    "prefix",
    "suffix",
    "separator",
    "auto_parse",
    "auto_expand",
    "show_hidden",
    "add_to_prompts",
    "max_additions",
];

const RENDER: &[&str] = &[
    "enabled",
    "allow_streaming",
    "use_blob_url",
    "use_cleanup_protector",
    "use_message_recovery",
    "optimize_hljs",
    "depth_ignore_hidden",
    "collapse_code_block",
];
const GROUP_SWITCHES: &[&str] = &[
    "entryGroupingEnabled",
    "presetListGroupingEnabled",
    "regexScriptGroupingEnabled",
    "worldbookEntryGroupingEnabled",
    "worldbookGroupingEnabled",
];

pub(super) fn project_groups(transfer: &Value) -> Value {
    let mut switches = Map::new();
    for &key in GROUP_SWITCHES {
        if let Some(flag) = transfer["transferToolsSettings"][key].as_bool() {
            switches.insert(key.into(), flag.into());
        }
    }
    let mut view = json!({"transferToolsSettings": switches});
    if let Some(groups) = transfer["presetListGroupingState"].as_object() {
        for key in ["groups", "order", "collapsed"] {
            if let Some(value) = groups.get(key) {
                view["presetListGroupingState"][key] = value.clone();
            }
        }
    }
    view
}

fn completion_fields() -> impl Iterator<Item = &'static str> {
    completion_preset::PRESET_FIELDS
        .iter()
        .copied()
        .chain(completion_preset::SAMPLER_FIELDS.iter().map(|pair| pair.1))
        .chain(["preset_settings_openai"])
}

pub(super) fn editable() -> Value {
    json!({
        "common": COMMON.iter().filter(|&&k| k != "firstRun").collect::<Vec<_>>(),
        "power_user": POWER,
        "oai_settings": completion_fields().collect::<Vec<_>>(),
        "reasoning": REASONING,
        "render": RENDER,
        "macro": ["enabled"],
        "presetTransfer": ["presetListGroupingState", "transferToolsSettings"]
    })
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SettingsPatch {
    common: Map<String, Value>,
    power_user: Map<String, Value>,
    reasoning: Map<String, Value>,
    oai_settings: Map<String, Value>,
    #[serde(rename = "presetTransfer")]
    preset_transfer: Map<String, Value>,
    render: Map<String, Value>,
    #[serde(rename = "macro")]
    macros: Map<String, Value>,
    global: Option<bool>,
    scopes: Vec<ScopeChange>,
    script_layout: Option<Vec<Value>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ScopeChange {
    scope: String,
    id: String,
    enabled: bool,
}

impl SettingsPatch {
    pub(super) fn valid(&self) -> bool {
        let safe_avatar =
            |v: &Value| v.is_null() || v.as_str().is_some_and(|id| id.is_empty() || name(id));
        self.common
            .keys()
            .all(|k| k != "firstRun" && COMMON.contains(&k.as_str()))
            && self.common.get("user_avatar").is_none_or(safe_avatar)
            && self
                .power_user
                .get("default_persona")
                .is_none_or(safe_avatar)
            && self.power_user.keys().all(|k| POWER.contains(&k.as_str()))
            && ["personas", "persona_descriptions"].iter().all(|&k| {
                self.power_user.get(k).is_none_or(|v| {
                    v.as_object()
                        .is_some_and(|map| map.keys().all(|id| name(id) && id.ends_with(".png")))
                })
            })
            && self.reasoning.iter().all(|(k, v)| {
                REASONING.contains(&k.as_str())
                    && (v.is_string() || v.is_boolean() || v.is_number())
            })
            && self
                .oai_settings
                .keys()
                .all(|k| completion_fields().any(|field| field == k))
            && self
                .oai_settings
                .get("preset_settings_openai")
                .is_none_or(|v| v.as_str().is_some_and(name))
            && self.preset_transfer.keys().all(|k| {
                matches!(
                    k.as_str(),
                    "transferToolsSettings" | "presetListGroupingState"
                )
            })
            && self.scopes.iter().all(|v| {
                matches!(v.scope.as_str(), "characters" | "presets" | "worldbooks") && name(&v.id)
            })
            && self
                .macros
                .iter()
                .all(|(k, v)| k == "enabled" && v.is_boolean())
            && self.render.iter().all(|(k, v)| {
                if k == "collapse_code_block" {
                    matches!(v.as_str(), Some("all" | "none" | "frontend_only"))
                } else {
                    RENDER.contains(&k.as_str()) && v.is_boolean()
                }
            })
    }

    pub fn selected_preset(&self) -> Option<&str> {
        self.oai_settings.get("preset_settings_openai")?.as_str()
    }

    pub fn apply(self, target: &mut Value, preset: Option<Value>) -> Option<()> {
        target.as_object_mut()?.extend(self.common);
        for (key, value) in self.power_user {
            target["power_user"][key] = value;
        }
        for (key, value) in self.reasoning {
            target["power_user"]["reasoning"][key] = value;
        }
        if self.global.is_some()
            || self.script_layout.is_some()
            || !self.scopes.is_empty()
            || !self.render.is_empty()
            || !self.macros.is_empty()
        {
            let helper = target.pointer_mut("/extension_settings/tavern_helper")?;
            for (key, value) in self.render {
                helper["render"][key] = value;
            }
            for (key, value) in self.macros {
                helper["macro"][key] = value;
            }
            let scripts = &mut helper["script"];
            if let Some(enabled) = self.global {
                scripts["enabled"]["global"] = enabled.into();
            }
            if let Some(layout) = self.script_layout {
                super::helper_scripts::apply_layout(&mut scripts["scripts"], &layout)?;
            }
            for change in self.scopes {
                let scope = change.scope.as_str();
                // A scope the desktop has never approved must not gain consent on a background save.
                if change.enabled
                    && !scripts["popuped"][scope]
                        .as_array()
                        .is_some_and(|names| names.iter().any(|id| id == &change.id))
                {
                    return None;
                }
                let names = scripts["enabled"][scope].as_array_mut()?;
                names.retain(|id| id != &change.id);
                if change.enabled {
                    names.push(change.id.into());
                }
            }
        }
        if !self.preset_transfer.is_empty() {
            let groups = project_groups(&Value::Object(self.preset_transfer));
            for (section, entries) in groups.as_object()? {
                for (key, value) in entries.as_object()? {
                    target["extension_settings"]["presetTransfer"][section][key] = value.clone();
                }
            }
        }
        // Restore the native preset's complete extension data, including private
        // script state omitted from the browser, before applying slider overrides.
        if let Some(mut preset) = preset {
            for &key in completion_preset::PRESET_FIELDS
                .iter()
                .chain([&"extensions"])
            {
                if let Some(value) = preset.get_mut(key) {
                    target["oai_settings"][key] = value.take();
                } else if key == "extensions" {
                    target["oai_settings"][key] = json!({});
                }
            }
            for &(key, field) in completion_preset::SAMPLER_FIELDS {
                if let Some(value) = preset.get_mut(key) {
                    target["oai_settings"][field] = value.take();
                }
            }
        }
        for (key, value) in self.oai_settings {
            target["oai_settings"][key] = value;
        }
        Some(())
    }
}
