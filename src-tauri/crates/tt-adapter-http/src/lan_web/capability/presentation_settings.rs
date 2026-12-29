use serde::Deserialize;
use serde_json::Value;
use tt_domain::models::filename::sanitize_filename;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PresentationSettingsWrite {
    pub expected: Option<Value>,
    pub data: Value,
}

fn asset_name(value: &Value) -> bool {
    value.as_str().is_some_and(|name| {
        let filename = format!("{name}.json");
        !name.trim().is_empty() && sanitize_filename(&filename) == filename
    })
}

fn color(value: &Value) -> bool {
    value.as_str().is_some_and(|color| {
        if let Some(hex) = color.strip_prefix('#') {
            return matches!(hex.len(), 3 | 4 | 6 | 8)
                && hex.bytes().all(|b| b.is_ascii_hexdigit());
        }
        if let Some((function, args)) = color.split_once('(') {
            return matches!(function, "rgb" | "rgba" | "hsl" | "hsla")
                && args.strip_suffix(')').is_some_and(|args| {
                    args.bytes()
                        .all(|b| b.is_ascii_digit() || b",.% /+-".contains(&b))
                });
        }
        !color.is_empty() && color.len() < 32 && color.bytes().all(|b| b.is_ascii_alphabetic())
    })
}

pub fn browser_theme(data: &Value) -> Value {
    Value::Object(
        data.as_object()
            .into_iter()
            .flatten()
            .filter(|(key, value)| match key.as_str() {
                "name" => asset_name(value),
                "main_text_color"
                | "italics_text_color"
                | "underline_text_color"
                | "quote_text_color"
                | "blur_tint_color"
                | "chat_tint_color"
                | "user_mes_blur_tint_color"
                | "bot_mes_blur_tint_color"
                | "shadow_color"
                | "border_color" => color(value),
                "blur_strength" | "shadow_width" | "font_scale" | "avatar_style"
                | "chat_display" | "chat_width" => value.is_number(),
                "media_display" => matches!(value.as_str(), Some("list" | "gallery")),
                "toastr_position" => value.as_str().is_some_and(|position| {
                    matches!(
                        position,
                        "toast-top-left"
                            | "toast-top-center"
                            | "toast-top-right"
                            | "toast-top-full-width"
                            | "toast-bottom-left"
                            | "toast-bottom-center"
                            | "toast-bottom-right"
                            | "toast-bottom-full-width"
                    )
                }),
                "enableZenSliders" | "enableLabMode" => {
                    value.is_boolean() || matches!(value.as_str(), Some("true" | "false"))
                }
                "fast_ui_mode"
                | "waifuMode"
                | "noShadows"
                | "timer_enabled"
                | "timestamps_enabled"
                | "timestamp_model_icon"
                | "mesIDDisplay_enabled"
                | "hideChatAvatars_enabled"
                | "message_token_count_enabled"
                | "message_ttft_enabled"
                | "message_token_rate_enabled"
                | "message_cache_enabled"
                | "expand_message_actions"
                | "hotswap_enabled"
                | "bogus_folders"
                | "zoomed_avatar_magnification"
                | "reduced_motion"
                | "compact_input_area"
                | "show_swipe_num_all_messages"
                | "click_to_edit" => value.is_boolean(),
                _ => false,
            })
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect(),
    )
}

fn plain_reply(record: &Value) -> bool {
    record.as_object().is_some_and(|record| {
        record.get("id").and_then(Value::as_u64).is_some()
            && record.get("message").and_then(Value::as_str).is_some()
            && record.iter().all(|(key, value)| match key.as_str() {
                "id" => value.as_u64().is_some(),
                "message" => value.as_str().is_some_and(|text| {
                    !text.trim_start().starts_with('/')
                        && !text.contains('<')
                        && !text.contains("{{")
                }),
                "icon" => value.as_str().is_some_and(|icon| {
                    icon.bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte))
                }),
                "label" | "title" => value.is_string(),
                "showLabel" | "preventAutoExecute" | "isHidden" => value.is_boolean(),
                "contextList" => value.as_array().is_some_and(Vec::is_empty),
                "automationId" => value.as_str() == Some(""),
                "executeOnStartup"
                | "executeOnUser"
                | "executeOnAi"
                | "executeOnChatChange"
                | "executeOnGroupMemberDraft"
                | "executeOnNewChat"
                | "executeBeforeGeneration" => value.as_bool() == Some(false),
                _ => false,
            })
    })
}

pub fn browser_quick_reply(data: &Value) -> bool {
    data.as_object().is_some_and(|set| {
        set.get("version").and_then(Value::as_u64) == Some(2)
            && set.get("name").is_some_and(asset_name)
            && set.get("qrList").and_then(Value::as_array).is_some()
            && set.iter().all(|(key, value)| match key.as_str() {
                "version" | "name" => true,
                "idIndex" => value.as_u64().is_some(),
                "qrList" => value
                    .as_array()
                    .is_some_and(|list| list.iter().all(plain_reply)),
                "disableSend" | "placeBeforeInput" | "onlyBorderColor" => value.is_boolean(),
                "injectInput" => value.as_bool() == Some(false),
                "color" => color(value),
                _ => false,
            })
    })
}

impl PresentationSettingsWrite {
    pub(super) fn valid_reasoning(&self) -> bool {
        let valid = |v: &Value| {
            v.as_object().is_some_and(|fields| fields.len() == 4)
                && v.get("name").is_some_and(asset_name)
                && ["prefix", "suffix", "separator"].iter().all(|key| v[*key].is_string())
        };
        valid(&self.data) && self.expected.as_ref().is_none_or(|old| {
            valid(old) && old["name"] == self.data["name"]
        })
    }

    pub(super) fn valid_theme(&self) -> bool {
        self.data.get("name").is_some_and(asset_name)
            && browser_theme(&self.data) == self.data
            && self.expected.as_ref().is_none_or(|old| {
                old.get("name") == self.data.get("name") && browser_theme(old) == *old
            })
    }

    pub(super) fn valid_quick_reply(&self) -> bool {
        browser_quick_reply(&self.data)
            && self.expected.as_ref().is_none_or(|old| {
                old.get("name") == self.data.get("name") && browser_quick_reply(old)
            })
    }
}
