//! Typed browser capabilities. Never accept a native command name or arbitrary destination.
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CapabilityRequest {
    pub id: String,
    #[serde(flatten)]
    pub capability: Capability,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "operation", content = "payload", rename_all = "camelCase")]
pub enum Capability {
    Version(Option<()>),
    SettingsRead(Empty),
    CharacterList(Empty),
    CharacterRead(CharacterRef),
    ChatList(ChatListRef),
    ChatSearch(ChatSearch),
    GroupSearch(GroupSearch),
    RecentChats(RecentChats),
    RecentGroupChats(RecentGroupChats),
    GroupList(Empty),
    AvatarList(Empty),
    ProviderPresence(Empty),
    BackgroundList(Empty),
    BackgroundFolderList(Empty),
    BackgroundMetadata(BackgroundMetadata),
    ExtensionsList(Option<()>),
    ChatRead(ChatRef),
    ChatSelect(ChatRef),
    ChatWriteBegin(ChatWriteBegin),
    WriteChunk(WriteChunk),
    WriteFinish(WriteFinish),
    WriteAbort(WriteAbort),
    WorldRead(WorldRef),
    WorldWriteBegin(WorldWriteBegin),
    PreviewCreate(PreviewCreate),
    TokenBatch(TokenBatch),
    TokenPrefixes(TokenPrefixes),
    GenerationStatus(GenerationStatus),
    GenerationStart(GenerationStart),
    GenerationRead(StreamRead),
    GenerationClose(StreamRef),
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Empty {}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BackgroundMetadata {
    pub prefix: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CharacterRef {
    pub avatar_url: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChatListRef {
    pub avatar_url: String,
    pub simple: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TokenBatch {
    pub requests: Vec<TokenBatchItem>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TokenBatchItem {
    pub messages: Vec<Value>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TokenPrefixes {
    pub base: String,
    pub suffixes: Vec<String>,
    pub stop_at: Option<usize>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChatSearch {
    pub character_filter: Option<String>,
    pub query: Option<String>,
    #[serde(default)]
    pub include_metadata: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GroupSearch {
    pub chat_ids: Vec<String>,
    pub query: Option<String>,
    #[serde(default)]
    pub include_metadata: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecentChats {
    pub include_metadata: bool,
    pub max_entries: u64,
    pub pinned: Vec<PinnedChat>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PinnedChat {
    pub character_name: String,
    pub file_name: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecentGroupChats {
    pub include_metadata: bool,
    pub max_entries: u64,
    pub chat_ids: Vec<String>,
    pub pinned: Vec<PinnedGroup>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PinnedGroup {
    pub chat_id: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldWriteBegin {
    pub expected_size: u64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChatRef {
    pub avatar_url: String,
    pub file_name: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChatWriteBegin {
    pub avatar_url: String,
    pub file_name: String,
    pub integrity: String,
    pub expected_size: u64,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WriteChunk {
    pub commit: String,
    pub offset: u64,
    pub data: String,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WriteFinish {
    pub commit: String,
    pub expected_size: u64,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WriteAbort {
    pub commit: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreviewCreate {
    pub html: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldRef {
    pub name: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GenerationStatus {
    pub profile: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GenerationStart {
    pub profile: String,
    pub messages: Vec<Value>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StreamRead {
    pub stream: String,
    pub after: u64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StreamRef {
    pub stream: String,
}

/// Names are identifiers, never paths. Native services must still verify the
/// identifier against the approved session's enumerated character/chat/world index.
fn name(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 1024
        && value != "."
        && value != ".."
        && !value
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\' | ':' | '\0'))
}

fn uuid(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}

impl CapabilityRequest {
    pub fn parse(body: &[u8]) -> Option<Self> {
        if body.len() > 512 * 1024 {
            return None;
        }
        // Verify envelope before decoding the tagged operation. No extra properties.
        let obj: Value = serde_json::from_slice(body).ok()?;
        let fields = obj.as_object()?;
        if fields.len() != 3
            || !["id", "operation", "payload"]
                .iter()
                .all(|k| fields.contains_key(*k))
        {
            return None;
        }
        let request: Self = serde_json::from_value(obj).ok()?;
        (uuid(&request.id) && request.capability.valid()).then_some(request)
    }
}

impl Capability {
    fn valid(&self) -> bool {
        match self {
            Self::CharacterRead(v) => name(&v.avatar_url),
            Self::ChatList(v) => name(&v.avatar_url),
            Self::ChatRead(v) | Self::ChatSelect(v) => name(&v.avatar_url) && name(&v.file_name),
            Self::ChatSearch(v) => {
                v.character_filter.as_deref().is_none_or(name)
                    && v.query.as_ref().is_none_or(|q| q.len() <= 4096)
            }
            Self::GroupSearch(v) => {
                v.chat_ids.iter().all(|id| name(id))
                    && v.query.as_ref().is_none_or(|q| q.len() <= 4096)
            }
            Self::RecentChats(v) => v
                .pinned
                .iter()
                .all(|p| name(&p.character_name) && name(&p.file_name)),
            Self::RecentGroupChats(v) => {
                v.chat_ids.iter().all(|id| name(id)) && v.pinned.iter().all(|p| name(&p.chat_id))
            }
            Self::WorldRead(v) => name(&v.name),
            Self::WorldWriteBegin(v) => (1..=32 * 1024 * 1024).contains(&v.expected_size),
            Self::PreviewCreate(v) => !v.html.is_empty() && v.html.len() <= 256 * 1024,
            Self::ChatWriteBegin(v) => {
                name(&v.avatar_url)
                    && name(&v.file_name)
                    && !v.integrity.is_empty()
                    && v.integrity.len() <= 1024
                    && v.expected_size > 0
                    && v.expected_size <= 32 * 1024 * 1024
            }
            Self::WriteChunk(v) => {
                uuid(&v.commit) && v.data.len() <= 180 * 1024 && v.offset <= 32 * 1024 * 1024
            }
            Self::WriteFinish(v) => uuid(&v.commit) && v.expected_size <= 32 * 1024 * 1024,
            Self::WriteAbort(v) => uuid(&v.commit),
            Self::TokenBatch(v) => v.requests.len() <= 4096,
            Self::TokenPrefixes(v) => v.suffixes.len() <= 4096,
            Self::GenerationStatus(v) => uuid(&v.profile),
            Self::GenerationRead(v) => uuid(&v.stream),
            Self::GenerationClose(v) => uuid(&v.stream),
            Self::GenerationStart(v) => {
                uuid(&v.profile)
                    && !v.messages.is_empty()
                    && v.messages.len() <= 10000
                    && v.messages.iter().all(|m| {
                        let Some(o) = m.as_object() else {
                            return false;
                        };
                        o.keys()
                            .all(|k| matches!(k.as_str(), "role" | "content" | "name"))
                            && o.get("role")
                                .and_then(Value::as_str)
                                .is_some_and(|r| matches!(r, "user" | "assistant" | "system"))
                            && o.get("content").and_then(Value::as_str).is_some()
                    })
            }
            _ => true,
        }
    }

    pub fn mutates(&self) -> bool {
        matches!(
            self,
            Self::ChatSelect(_)
                | Self::ChatWriteBegin(_)
                | Self::WorldWriteBegin(_)
                | Self::WriteChunk(_)
                | Self::WriteFinish(_)
                | Self::WriteAbort(_)
                | Self::GenerationStart(_)
                | Self::GenerationClose(_)
        )
    }
}

/// Remote state can expose availability only. Never use native SecretStateDto.value.
#[derive(Debug, Serialize)]
pub struct ProviderPresence {
    pub configured: bool,
}


/// Positive projection: defaults are public build-time settings. Only explicitly
/// audited presentation/card fields are copied from private native settings.
pub fn project_browser_settings(defaults: &Value, aggregate: &Value) -> Option<Value> {
    let raw = aggregate.get("settings")?.as_str()?;
    let incoming: Value = serde_json::from_str(raw).ok()?;
    let mut settings = defaults.clone();
    let out = settings.as_object_mut()?;
    let input = incoming.as_object()?;
    for key in [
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
    ] {
        if let Some(v) = input.get(key) {
            out.insert(key.to_owned(), v.clone());
        }
    }
    out.insert("firstRun".into(), Value::Bool(false));
    // Visual/prompt conventions and persona records only. Native provider credentials,
    // request proxy, API URL, auth headers and arbitrary plugin settings are omitted.
    if let (Some(dst), Some(src)) = (
        out.get_mut("power_user").and_then(Value::as_object_mut),
        input.get("power_user").and_then(Value::as_object),
    ) {
        for key in [
            "theme",
            "fast_ui_mode",
            "theme_bindings",
            "theme_fallback",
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
            "tokenizer",
            "token_padding",
            "collapse_newlines",
            "strip_examples",
            "pin_examples",
            "trim_sentences",
        ] {
            if let Some(v) = src.get(key) {
                dst.insert(key.to_owned(), v.clone());
            }
        }
    }
    if let (Some(dst), Some(src)) = (
        out.get_mut("extension_settings")
            .and_then(Value::as_object_mut),
        input.get("extension_settings").and_then(Value::as_object),
    ) {
        // Only the display options and feature flags. Never copy script libraries,
        // global variables, listener URLs or other extension-owned private data.
        for (key, sections) in [
            ("tavern_helper", &["render", "macro"][..]),
            ("TavernHelper", &["render", "macro"][..]),
        ] {
            if let Some(value) = src.get(key).and_then(Value::as_object) {
                let mut fields = serde_json::Map::new();
                for &section in sections {
                    if let Some(options) = value.get(section).and_then(Value::as_object) {
                        let safe = options
                            .iter()
                            .filter(|(k, v)| {
                                v.is_boolean()
                                    || v.is_number()
                                    || (*k == "collapse_code_block"
                                        && matches!(v.as_str(), Some("all" | "none" | "rendered")))
                            })
                            .map(|(k, v)| (k.clone(), v.clone()))
                            .collect();
                        fields.insert(section.to_owned(), Value::Object(safe));
                    }
                }
                // Preserve explicit, per-character script decisions. Never export
                // global/preset scripts, variables or their enable switches.
                if let Some(script) = value.get("script") {
                    let mut decisions = serde_json::Map::new();
                    for key in ["enabled", "popuped"] {
                        if let Some(avatars) = script
                            .get(key)
                            .and_then(|v| v.get("characters"))
                            .and_then(Value::as_array)
                        {
                            let characters: Vec<_> = avatars
                                .iter()
                                .filter_map(Value::as_str)
                                .filter(|v| name(v))
                                .collect();
                            decisions.insert(
                                key.into(),
                                serde_json::json!({ "characters": characters, "global": false }),
                            );
                        }
                    }
                    if !decisions.is_empty() {
                        fields.insert("script".into(), Value::Object(decisions));
                    }
                }
                if let Some(enabled) = value.get("enabled_extension").and_then(Value::as_bool) {
                    fields.insert("enabled_extension".into(), Value::Bool(enabled));
                }
                dst.insert(key.to_owned(), Value::Object(fields));
            }
        }
        if let Some(options) = src.get("EjsTemplate").and_then(Value::as_object) {
            let safe = options
                .iter()
                .filter(|(_, v)| v.is_boolean() || v.is_number())
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            dst.insert("EjsTemplate".into(), Value::Object(safe));
        }
        if let Some(regex) = src.get("regex") {
            dst.insert("regex".into(), regex.clone());
        }
        // Never activate a plugin the desktop explicitly disabled.
        if let Some(disabled) = src.get("disabledExtensions").and_then(Value::as_array) {
            dst.insert(
                "disabledExtensions".into(),
                Value::Array(
                    disabled
                        .iter()
                        .filter(|v| {
                            v.as_str().is_some_and(|s| {
                                !s.is_empty() && s.len() <= 1024 && !s.chars().any(char::is_control)
                            })
                        })
                        .cloned()
                        .collect(),
                ),
            );
        }
        if let Some(allowed) = src.get("character_allowed_regex") {
            dst.insert("character_allowed_regex".into(), allowed.clone());
        }
        if let Some(allowed) = src.get("preset_allowed_regex") {
            dst.insert("preset_allowed_regex".into(), allowed.clone());
        }
        if let Some(code) = src.get("code_render").and_then(Value::as_object) {
            dst.insert("code_render".into(),serde_json::json!({"enabled":code.get("enabled").and_then(Value::as_bool).unwrap_or(false),"replace_last_message_by_default":code.get("replace_last_message_by_default").and_then(Value::as_bool).unwrap_or(false)}));
        }
    }
    // Do not copy native aggregate's connection presets, account state or arbitrary extension data.
    let mut result = serde_json::Map::new();
    for key in [
        "themes",
        "movingUIPresets",
        "quickReplyPresets",
        "instruct",
        "context",
        "sysprompt",
        "reasoning",
        "world_names",
    ] {
        if let Some(v) = aggregate.get(key) {
            result.insert(key.to_owned(), v.clone());
        }
    }
    result.insert(
        "settings".into(),
        Value::String(serde_json::to_string(&settings).ok()?),
    );
    result.insert(
        "enable_extensions".into(),
        Value::Bool(
            aggregate
                .get("enable_extensions")
                .and_then(Value::as_bool)
                .unwrap_or(true),
        ),
    );
    result.insert("enable_extensions_auto_update".into(), Value::Bool(false));
    result.insert("enable_accounts".into(), Value::Bool(false));
    for key in [
        "koboldai_settings",
        "koboldai_setting_names",
        "novelai_settings",
        "novelai_setting_names",
        "openai_settings",
        "openai_setting_names",
        "textgenerationwebui_presets",
        "textgenerationwebui_preset_names",
    ] {
        result.insert(key.to_owned(), Value::Array(vec![]));
    }
    Some(Value::Object(result))
}

