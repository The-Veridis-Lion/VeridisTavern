//! Typed browser capabilities. Never accept a native command name or arbitrary destination.
use serde::{Deserialize, Serialize};
use serde_json::Value;

mod completion_preset;
pub use completion_preset::browser_preset;
mod helper_scripts;
mod presentation_settings;
pub use presentation_settings::{PresentationSettingsWrite, browser_quick_reply, browser_theme};
mod settings_patch;
pub use settings_patch::SettingsPatch;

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
    ThemeWrite(PresentationSettingsWrite),
    QuickReplyWrite(PresentationSettingsWrite),
    ReasoningWrite(PresentationSettingsWrite),
    SettingsPatch(SettingsPatch),
    CompletionPresetRead(WorldRef),
    CompletionPresetSave(CompletionPresetSave),
    CharacterList(Empty),
    CharacterRead(CharacterRef),
    CharacterCreate(CharacterSave),
    CharacterEdit(CharacterSave),
    ChatList(ChatListRef),
    ChatSearch(ChatSearch),
    GroupSearch(GroupSearch),
    RecentChats(RecentChats),
    RecentGroupChats(RecentGroupChats),
    GroupList(Empty),
    AvatarList(Empty),
    PersonaList(Empty),
    PersonaAvatarUpload(PersonaAvatarUpload),
    ProviderPresence(Empty),
    BackgroundList(Empty),
    BackgroundFolderList(Empty),
    BackgroundMetadata(BackgroundMetadata),
    ExtensionsList(Option<()>),
    ChatRead(ChatRef),
    GroupChatRead(PinnedGroup),
    GroupChatSelect(GroupChatSelection),
    ChatSelect(ChatRef),
    ChatWriteBegin(ChatWriteBegin),
    WriteChunk(WriteChunk),
    WriteFinish(WriteFinish),
    WriteAbort(WriteAbort),
    WorldRead(WorldReadRequest),
    WorldList(Empty),
    WorldName(WorldName),
    WorldWriteBegin(WorldWriteBegin),
    UserFileRead(UserFileRef),
    UserFileUpload(UserFileUpload),
    UserFileDelete(UserFileRef),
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
pub struct WorldName {
    pub name: String,
    pub import_filename: bool,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UserFileRef {
    pub name: String,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UserFileUpload {
    pub name: String,
    pub data: String,
}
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

pub const MAX_CREATE_AVATAR_BYTES: usize = 320 * 1024;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CharacterSave {
    pub avatar_url: Option<String>,
    pub character: Value,
    pub avatar: Option<String>,
    pub crop: Option<CharacterAvatarCrop>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CharacterAvatarCrop {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub want_resize: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PersonaAvatarUpload {
    pub avatar: String,
    pub overwrite_name: Option<String>,
    pub crop: Option<CharacterAvatarCrop>,
}

impl CharacterSave {
    pub fn extensions_only(&self) -> bool {
        self.character
            .as_object()
            .is_some_and(|c| c.len() == 1 && c.get("extensions").is_some_and(Value::is_object))
            && self.avatar.is_none()
            && self.crop.is_none()
    }

    fn valid(&self) -> bool {
        if self.avatar_url.is_some() && self.extensions_only() {
            return true;
        }
        self.character
            .get("name")
            .and_then(Value::as_str)
            .is_some_and(name)
            && ["file_name", "json_data", "chat"]
                .into_iter()
                .all(|key| self.character.get(key).is_none())
            && self.avatar.as_ref().is_none_or(|data| {
                !data.is_empty() && data.len() <= MAX_CREATE_AVATAR_BYTES.div_ceil(3) * 4
            })
            && self
                .crop
                .as_ref()
                .is_none_or(|crop| self.avatar.is_some() && crop.width > 0 && crop.height > 0)
    }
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
pub struct GroupChatSelection {
    pub group_id: String,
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
#[serde(untagged)]
pub enum ChatWriteTarget {
    Character(ChatRef),
    Group(PinnedGroup),
}

#[derive(Debug, Deserialize)]
pub struct ChatWriteBegin {
    #[serde(flatten)]
    pub target: ChatWriteTarget,
    pub integrity: String,
    pub expected_size: u64,
}
// Allow for base64 and the RPC envelope within the normal 512 KiB body.
pub const FRAME_BYTES: usize = 360 * 1024;
pub const GZIP_FRAME_BYTES: usize = 1024 * 1024;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WriteChunk {
    #[serde(default)]
    pub gzip: bool,
    pub commit: String,
    pub offset: u64,
    pub data: String,
}

impl WriteChunk {
    pub fn unpack(&self, bytes: Vec<u8>, limit: usize) -> Option<Vec<u8>> {
        use std::io::Read;
        if !self.gzip {
            return (bytes.len() <= limit).then_some(bytes);
        }
        let mut decoder = flate2::bufread::GzDecoder::new(bytes.as_slice());
        let mut out = Vec::new();
        (&mut decoder)
            .take(limit as u64 + 1)
            .read_to_end(&mut out)
            .ok()?;
        (out.len() <= limit && decoder.into_inner().is_empty()).then_some(out)
    }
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
pub struct WorldReadRequest {
    pub name: String,
    #[serde(default)]
    pub cache_revision: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldRef {
    pub name: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompletionPresetSave {
    pub name: String,
    pub source: Option<String>,
    pub changes: serde_json::Map<String, Value>,
    pub script_layout: Option<Vec<Value>>,
}

impl CompletionPresetSave {
    pub fn apply_to(&self, native: &mut Value) -> Option<()> {
        if let Some(layout) = &self.script_layout {
            let scripts = native.pointer_mut("/extensions/tavern_helper/scripts")?;
            return helper_scripts::apply_layout(scripts, layout);
        }
        completion_preset::apply_browser_edits(native, &self.changes)
    }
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
    pub parameters: Option<serde_json::Map<String, Value>>,
}

impl GenerationStart {
    pub fn into_provider_payload(self, plan: &Value) -> Option<serde_json::Map<String, Value>> {
        let mut payload = plan.as_object()?.clone();
        if let Some(parameters) = self.parameters {
            Self::apply_request_parameters(&mut payload, parameters);
        }
        payload.insert("messages".into(), Value::Array(self.messages));
        Some(payload)
    }

    fn apply_request_parameters(
        payload: &mut serde_json::Map<String, Value>,
        mut parameters: serde_json::Map<String, Value>,
    ) {
        // Keep authentication, endpoints, routing and provider overrides in the native plan.
        // The browser rebuilds these fields for the current chat. Their absence is meaningful.
        for key in [
            "type",
            "temperature",
            "frequency_penalty",
            "presence_penalty",
            "top_p",
            "top_k",
            "top_a",
            "min_p",
            "repetition_penalty",
            "logit_bias",
            "stop",
            "include_reasoning",
            "reasoning_effort",
            "verbosity",
            "seed",
            "assistant_prefill",
            "json_schema",
            "user_name",
            "char_name",
            "group_names",
        ] {
            if let Some(value) = parameters.remove(key) {
                payload.insert(key.into(), value);
            } else {
                payload.remove(key);
            }
        }
        if let Some(stream) = parameters.remove("stream") {
            payload.insert("stream".into(), stream);
        }
        // Preserve the desktop's ceiling even if a phone-side script changes response length.
        for key in ["max_tokens", "max_completion_tokens"] {
            if let (Some(maximum), Some(requested)) = (
                payload.get(key).and_then(Value::as_u64),
                parameters.get(key).and_then(Value::as_u64),
            ) {
                payload.insert(key.into(), Value::from(maximum.min(requested)));
            }
        }
    }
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
        if body.len() > super::request::DOCUMENT_LIMIT {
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
        if body.len() > super::request::BODY_LIMIT
            && !matches!(
                obj["operation"].as_str()?,
                "settingsPatch"
                    | "completionPresetSave"
                    | "generationStart"
                    | "characterEdit"
                    | "characterCreate"
                    | "userFileUpload"
            )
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
            Self::ThemeWrite(v) => v.valid_theme(),
            Self::QuickReplyWrite(v) => v.valid_quick_reply(),
            Self::ReasoningWrite(v) => v.valid_reasoning(),
            Self::CharacterRead(v) => name(&v.avatar_url),
            Self::PersonaAvatarUpload(v) => {
                v.overwrite_name.as_deref().is_none_or(name)
                    && !v.avatar.is_empty()
                    && v.avatar.len() <= MAX_CREATE_AVATAR_BYTES.div_ceil(3) * 4
                    && v.crop
                        .as_ref()
                        .is_none_or(|crop| crop.width > 0 && crop.height > 0)
            }
            Self::CharacterCreate(v) => v.avatar_url.is_none() && v.valid(),
            Self::CharacterEdit(v) => v.avatar_url.as_deref().is_some_and(name) && v.valid(),
            Self::ChatList(v) => name(&v.avatar_url),
            Self::ChatRead(v) | Self::ChatSelect(v) => name(&v.avatar_url) && name(&v.file_name),
            Self::GroupChatRead(v) => name(&v.chat_id),
            Self::GroupChatSelect(v) => name(&v.group_id) && name(&v.chat_id),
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
            Self::WorldRead(v) => name(&v.name) && v.cache_revision.as_deref().is_none_or(|known|
                known.is_empty() || known == "missing" ||
                known.len() == 64 && known.bytes().all(|b| b.is_ascii_hexdigit())),
            Self::CompletionPresetRead(v) => name(&v.name),
            Self::WorldName(v) => !v.name.is_empty() && v.name.len() <= 1024,
            Self::UserFileRead(v) | Self::UserFileDelete(v) => name(&v.name),
            Self::UserFileUpload(v) => {
                name(&v.name)
                    && !v.data.is_empty()
                    && v.data.len() <= (8 * 1024 * 1024_usize).div_ceil(3) * 4
            }
            Self::SettingsPatch(v) => v.valid(),
            Self::CompletionPresetSave(v) => {
                name(&v.name)
                    && !v.name.trim().is_empty()
                    && v.source.as_deref().is_none_or(name)
                    && if v.script_layout.is_some() {
                        v.source.as_deref() == Some(v.name.as_str()) && v.changes.is_empty()
                    } else {
                        !v.changes.is_empty()
                    }
            }
            Self::WorldWriteBegin(v) => (1..=32 * 1024 * 1024).contains(&v.expected_size),
            Self::PreviewCreate(v) => !v.html.is_empty() && v.html.len() <= 256 * 1024,
            Self::ChatWriteBegin(v) => {
                let valid_target = match &v.target {
                    ChatWriteTarget::Character(c) => name(&c.avatar_url) && name(&c.file_name),
                    ChatWriteTarget::Group(g) => name(&g.chat_id),
                };
                valid_target
                    && !v.integrity.is_empty()
                    && v.integrity.len() <= 1024
                    && v.expected_size > 0
                    && v.expected_size <= 32 * 1024 * 1024
            }
            Self::WriteChunk(v) => {
                uuid(&v.commit)
                    && v.data.len() <= FRAME_BYTES.div_ceil(3) * 4
                    && v.offset <= 32 * 1024 * 1024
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
                    && v.parameters
                        .as_ref()
                        .and_then(|p| p.get("stream"))
                        .is_none_or(Value::is_boolean)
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
            Self::CharacterCreate(_)
                | Self::UserFileUpload(_)
                | Self::UserFileDelete(_)
                | Self::CharacterEdit(_)
                | Self::SettingsPatch(_)
                | Self::ThemeWrite(_)
                | Self::QuickReplyWrite(_)
                | Self::ReasoningWrite(_)
                | Self::CompletionPresetSave(_)
                | Self::PersonaAvatarUpload(_)
                | Self::ChatSelect(_)
                | Self::GroupChatSelect(_)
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
    for &key in settings_patch::COMMON {
        if let Some(v) = input.get(key) {
            out.insert(key.to_owned(), v.clone());
        }
    }
    out.insert("firstRun".into(), Value::Bool(false));
    if input.get("main_api").and_then(Value::as_str) == Some("openai") {
        out.insert("main_api".into(), Value::String("openai".into()));
    }
    // Visual/prompt conventions and persona records only. Native provider credentials,
    // request proxy, API URL, auth headers and arbitrary plugin settings are omitted.
    if let (Some(dst), Some(src)) = (
        out.get_mut("power_user").and_then(Value::as_object_mut),
        input.get("power_user").and_then(Value::as_object),
    ) {
        for &key in settings_patch::POWER {
            if let Some(v) = src.get(key) {
                dst.insert(key.to_owned(), v.clone());
            }
        }
    }
    if let (Some(dst), Some(src)) = (
        out.get_mut("power_user").and_then(Value::as_object_mut),
        incoming
            .pointer("/power_user/reasoning")
            .and_then(Value::as_object),
    ) {
        let keys = settings_patch::REASONING.iter().copied();
        let reasoning = keys
            .into_iter()
            .filter_map(|key| {
                src.get(key)
                    .filter(|v| v.is_string() || v.is_boolean() || v.is_number())
                    .map(|v| (key.to_owned(), v.clone()))
            })
            .collect();
        dst.insert("reasoning".into(), Value::Object(reasoning));
    }
    if let (Some(dst), Some(src)) = (
        out.get_mut("extension_settings")
            .and_then(Value::as_object_mut),
        input.get("extension_settings").and_then(Value::as_object),
    ) {
        // Expose the helper's executable definitions and scope decisions, never
        // its private variable stores, listener configuration or account data.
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
                                        && matches!(
                                            v.as_str(),
                                            Some("all" | "none" | "frontend_only")
                                        ))
                            })
                            .map(|(k, v)| (k.clone(), v.clone()))
                            .collect();
                        fields.insert(section.to_owned(), Value::Object(safe));
                    }
                }
                if let Some(script) = value.get("script") {
                    fields.insert("script".into(), helper_scripts::global(script));
                }
                if let Some(enabled) = value.get("enabled_extension").and_then(Value::as_bool) {
                    fields.insert("enabled_extension".into(), Value::Bool(enabled));
                }
                dst.insert(key.to_owned(), Value::Object(fields));
            }
        }
        if let Some(transfer) = src.get("presetTransfer") {
            dst.insert(
                "presetTransfer".into(),
                settings_patch::project_groups(transfer),
            );
        }
        if let Some(options) = src.get("mvu_settings") {
            // MVU announces migrations again when these already-set flags are absent.
            // Its settings also contain extra-model credentials, so project individual flags.
            let mut mvu = serde_json::Map::new();
            for (section, keys) in [
                (
                    "通知",
                    &[
                        "MVU框架加载成功",
                        "变量初始化成功",
                        "变量更新出错",
                        "额外模型解析中",
                    ][..],
                ),
                (
                    "internal",
                    &[
                        "已提醒更新了配置界面",
                        "已提醒自动清理旧变量功能",
                        "已提醒更新了API温度等配置",
                        "已默认开启自动清理旧变量功能",
                        "已提醒内置破限",
                        "已提醒额外模型同时请求",
                    ][..],
                ),
            ] {
                let flags: serde_json::Map<_, _> = keys
                    .iter()
                    .filter_map(|&key| {
                        let value = options.get(section)?.get(key)?.as_bool()?;
                        Some((key.to_owned(), Value::Bool(value)))
                    })
                    .collect();
                if !flags.is_empty() {
                    mvu.insert(section.to_owned(), Value::Object(flags));
                }
            }
            if !mvu.is_empty() {
                dst.insert("mvu_settings".into(), Value::Object(mvu));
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
    if let Some(themes) = aggregate["themes"].as_array() {
        result.insert(
            "browserThemeBaselines".into(),
            Value::Array(themes.iter().map(browser_theme).collect()),
        );
    }
    if let Some(sets) = aggregate["quickReplyPresets"].as_array() {
        result.insert(
            "browserQuickReplyBaselines".into(),
            Value::Array(
                sets.iter()
                    .filter(|set| browser_quick_reply(set))
                    .cloned()
                    .collect(),
            ),
        );
    }
    if let Some(dst) = out.get_mut("oai_settings") {
        completion_preset::project(
            dst,
            input.get("oai_settings").unwrap_or(&incoming),
            aggregate,
            &mut result,
        )?;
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
    result.insert("editable".into(), settings_patch::editable());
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
        result
            .entry(key.to_owned())
            .or_insert_with(|| Value::Array(vec![]));
    }
    Some(Value::Object(result))
}
