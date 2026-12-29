//! User settings are exchanged as projections. The settings repository remains
//! the sole publisher of the real settings files.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::{Map, Value, json};
use tt_domain::errors::DomainError;
use tt_ports::repositories::settings_repository::{SettingsRepository, StoredUserSettings};

use super::{Result, delta::digest, write_json_file};

const CORE: &str = "settings/core.json";
const APPEARANCE: &str = "settings/appearance.json";
const PRESETS: &str = "settings/presets.json";
const LAYOUT: &str = "settings/layout.json";
const PERSONA: &str = "settings/persona-state.json";

pub(super) const PATHS: &[&str] = &[CORE, APPEARANCE, PRESETS, LAYOUT, PERSONA];

pub(super) fn dataset(path: &str) -> Option<&'static str> {
    match path {
        CORE => Some("settings.core"),
        APPEARANCE => Some("settings.appearance"),
        PRESETS => Some("settings.presets"),
        LAYOUT => Some("settings.layout"),
        PERSONA => Some("character.avatars"),
        _ => None,
    }
}

// Each leaf is explicitly allowed and transported independently. In
// particular, provider configuration and account/extension data share the
// underlying settings tree with these preferences.
#[derive(Clone, Copy)]
enum Shape {
    Boolean,
    Number,
    Text,
    NullOrText,
    Flag,
    TextList,
}

impl Shape {
    fn accepts(self, value: &Value) -> bool {
        match self {
            Self::Boolean => value.is_boolean(),
            Self::Number => value.is_number(),
            Self::Text => value.is_string(),
            Self::NullOrText => value.is_null() || value.is_string(),
            // Shipped legacy defaults use an empty string for a disabled switch.
            Self::Flag => value.is_boolean() || value.as_str() == Some(""),
            Self::TextList => value
                .as_array()
                .is_some_and(|values| values.iter().all(Value::is_string)),
        }
    }
}

use Shape::{Boolean, Flag, NullOrText, Number, Text, TextList};

type Fields = &'static [(Shape, &'static [&'static str])];

const CORE_FIELDS: Fields = &[
    (
        Boolean,
        &[
            "/swipes",
            "/power_user/always_force_name2",
            "/power_user/show_user_prompt_bias",
            "/power_user/collapse_newlines",
            "/power_user/pin_examples",
            "/power_user/strip_examples",
            "/power_user/trim_sentences",
            "/power_user/trim_spaces",
            "/power_user/auto_save_msg_edits",
            "/power_user/confirm_message_delete",
            "/power_user/auto_swipe",
            "/power_user/auto_scroll_chat_to_bottom",
            "/power_user/auto_fix_generated_markdown",
            "/power_user/spellcheck_enabled",
            "/power_user/allow_name1_display",
            "/power_user/allow_name2_display",
            "/power_user/prefer_character_prompt",
            "/power_user/prefer_character_jailbreak",
            "/power_user/quick_continue",
            "/power_user/quick_impersonate",
            "/power_user/continue_on_send",
            "/power_user/auto_continue/enabled",
            "/power_user/auto_continue/allow_chat_completions",
            "/power_user/enable_md_hotkeys",
            "/power_user/single_line",
            "/power_user/disable_group_trimming",
            "/power_user/restore_user_input",
            "/power_user/fuzzy_search",
            "/power_user/encode_tags",
            "/power_user/auto_load_chat",
            "/power_user/custom_stopping_strings_macro",
            "/world_info_settings/world_info_include_names",
            "/world_info_settings/world_info_recursive",
            "/world_info_settings/world_info_overflow_alert",
            "/world_info_settings/world_info_case_sensitive",
            "/world_info_settings/world_info_match_whole_words",
            "/world_info_settings/world_info_use_group_scoring",
        ],
    ),
    (
        Number,
        &[
            "/power_user/tokenizer",
            "/power_user/token_padding",
            "/power_user/send_on_enter",
            "/power_user/auto_swipe_minimum_length",
            "/power_user/auto_swipe_blacklist_threshold",
            "/power_user/auto_continue/target_length",
            "/power_user/chat_truncation",
            "/world_info_settings/world_info_depth",
            "/world_info_settings/world_info_min_activations",
            "/world_info_settings/world_info_min_activations_depth_max",
            "/world_info_settings/world_info_budget",
            "/world_info_settings/world_info_character_strategy",
            "/world_info_settings/world_info_budget_cap",
            "/world_info_settings/world_info_max_recursion_steps",
        ],
    ),
    (
        Text,
        &[
            "/power_user/user_prompt_bias",
            "/power_user/markdown_escape_strings",
            "/power_user/custom_stopping_strings",
        ],
    ),
    (TextList, &["/power_user/auto_swipe_blacklist"]),
];

const APPEARANCE_FIELDS: Fields = &[
    (
        Boolean,
        &[
            "/background/animation",
            "/power_user/fast_ui_mode",
            "/power_user/waifuMode",
            "/power_user/noShadows",
            "/power_user/timer_enabled",
            "/power_user/timestamps_enabled",
            "/power_user/timestamp_model_icon",
            "/power_user/mesIDDisplay_enabled",
            "/power_user/hideChatAvatars_enabled",
            "/power_user/message_token_count_enabled",
            "/power_user/message_ttft_enabled",
            "/power_user/message_token_rate_enabled",
            "/power_user/message_cache_enabled",
            "/power_user/expand_message_actions",
            "/power_user/hotswap_enabled",
            "/power_user/bogus_folders",
            "/power_user/zoomed_avatar_magnification",
            "/power_user/reduced_motion",
            "/power_user/compact_input_area",
            "/power_user/show_swipe_num_all_messages",
            "/power_user/click_to_edit",
        ],
    ),
    (
        Number,
        &[
            "/power_user/blur_strength",
            "/power_user/shadow_width",
            "/power_user/font_scale",
            "/power_user/avatar_style",
            "/power_user/chat_display",
            "/power_user/chat_width",
        ],
    ),
    (
        Text,
        &[
            "/background/fitting",
            "/background/sortOrder",
            "/power_user/theme",
            "/power_user/theme_fallback",
            "/power_user/main_text_color",
            "/power_user/italics_text_color",
            "/power_user/underline_text_color",
            "/power_user/quote_text_color",
            "/power_user/blur_tint_color",
            "/power_user/chat_tint_color",
            "/power_user/user_mes_blur_tint_color",
            "/power_user/bot_mes_blur_tint_color",
            "/power_user/shadow_color",
            "/power_user/border_color",
            "/power_user/toastr_position",
            "/power_user/custom_css",
            "/power_user/media_display",
        ],
    ),
    (
        Flag,
        &["/power_user/enableZenSliders", "/power_user/enableLabMode"],
    ),
];

const PRESET_FIELDS: Fields = &[
    (
        Boolean,
        &[
            "/power_user/max_context_unlocked",
            "/oai_settings/stream_openai",
            "/oai_settings/max_context_unlocked",
            "/oai_settings/wrap_in_quotes",
            "/oai_settings/use_sysprompt",
            "/oai_settings/squash_system_messages",
            "/oai_settings/show_thoughts",
            "/oai_settings/continue_prefill",
            "/power_user/instruct/enabled",
            "/power_user/instruct/wrap",
            "/power_user/instruct/macro",
            "/power_user/instruct/bind_to_context",
            "/power_user/instruct/system_same_as_user",
            "/power_user/instruct/sequences_as_stop_strings",
            "/power_user/context/use_stop_strings",
            "/power_user/context/names_as_stop_strings",
            "/power_user/sysprompt/enabled",
            "/power_user/reasoning/auto_parse",
            "/power_user/reasoning/add_to_prompts",
            "/power_user/reasoning/auto_expand",
            "/power_user/reasoning/show_hidden",
        ],
    ),
    (
        Number,
        &[
            "/amount_gen",
            "/max_context",
            "/oai_settings/temp_openai",
            "/oai_settings/freq_pen_openai",
            "/oai_settings/pres_pen_openai",
            "/oai_settings/top_p_openai",
            "/oai_settings/top_k_openai",
            "/oai_settings/min_p_openai",
            "/oai_settings/top_a_openai",
            "/oai_settings/repetition_penalty_openai",
            "/oai_settings/openai_max_context",
            "/oai_settings/openai_max_tokens",
            "/oai_settings/seed",
            "/oai_settings/n",
            "/power_user/instruct/names_behavior",
            "/power_user/context/story_string_position",
            "/power_user/context/story_string_depth",
            "/power_user/context/story_string_role",
            "/power_user/reasoning/max_additions",
        ],
    ),
    (
        Text,
        &[
            "/oai_settings/send_if_empty",
            "/oai_settings/impersonation_prompt",
            "/oai_settings/new_chat_prompt",
            "/oai_settings/new_group_chat_prompt",
            "/oai_settings/new_example_chat_prompt",
            "/oai_settings/continue_nudge_prompt",
            "/oai_settings/wi_format",
            "/oai_settings/group_nudge_prompt",
            "/oai_settings/scenario_format",
            "/oai_settings/personality_format",
            "/oai_settings/assistant_prefill",
            "/oai_settings/assistant_impersonation",
            "/oai_settings/reasoning_effort",
            "/oai_settings/verbosity",
            "/power_user/instruct/preset",
            "/power_user/instruct/input_sequence",
            "/power_user/instruct/input_suffix",
            "/power_user/instruct/output_sequence",
            "/power_user/instruct/output_suffix",
            "/power_user/instruct/system_sequence",
            "/power_user/instruct/system_suffix",
            "/power_user/instruct/last_system_sequence",
            "/power_user/instruct/first_input_sequence",
            "/power_user/instruct/first_output_sequence",
            "/power_user/instruct/last_input_sequence",
            "/power_user/instruct/last_output_sequence",
            "/power_user/instruct/story_string_prefix",
            "/power_user/instruct/story_string_suffix",
            "/power_user/instruct/stop_sequence",
            "/power_user/instruct/activation_regex",
            "/power_user/instruct/user_alignment_message",
            "/power_user/instruct/separator_sequence",
            "/power_user/context/preset",
            "/power_user/context/story_string",
            "/power_user/context/chat_start",
            "/power_user/context/example_separator",
            "/power_user/sysprompt/name",
            "/power_user/sysprompt/content",
            "/power_user/sysprompt/post_history",
            "/power_user/reasoning/name",
            "/power_user/reasoning/prefix",
            "/power_user/reasoning/suffix",
            "/power_user/reasoning/separator",
        ],
    ),
];

const LAYOUT_FIELDS: Fields = &[
    (
        Boolean,
        &[
            "/power_user/charListGrid",
            "/power_user/show_tag_filters",
            "/power_user/show_tag_filters_group_candidates",
            "/power_user/show_tag_filters_group_members",
        ],
    ),
    (
        Text,
        &[
            "/power_user/sort_field",
            "/power_user/sort_order",
            "/power_user/persona_sort_order",
            "/power_user/aux_field",
            // AccountStorage stores even numbers and booleans as strings.
            "/accountStorage/Characters_PerPage",
            "/accountStorage/Personas_PerPage",
            "/accountStorage/GroupMembers_PerPage",
            "/accountStorage/GroupCandidates_PerPage",
            "/accountStorage/WI_PerPage",
            "/accountStorage/Personas_GridView",
            "/accountStorage/characterSearchFormVisible",
            "/accountStorage/world_info_sort_order",
            "/accountStorage/DataBank_sortField",
            "/accountStorage/DataBank_sortOrder",
        ],
    ),
    (NullOrText, &["/power_user/sort_rule"]),
];

// Names, descriptions and bindings live in the PNG. Active/default Persona
// and its projected description belong to the profile using this device.
const PERSONA_FIELDS: Fields = &[(
    Boolean,
    &[
        "/power_user/persona_show_notifications",
        "/power_user/persona_auto_lock",
        "/power_user/persona_allow_multi_connections",
    ],
)];

fn invalid() -> DomainError {
    DomainError::InvalidData("Invalid continuity settings projection".into())
}

fn fields(path: &str) -> Result<Fields> {
    match path {
        CORE => Ok(CORE_FIELDS),
        APPEARANCE => Ok(APPEARANCE_FIELDS),
        PRESETS => Ok(PRESET_FIELDS),
        LAYOUT => Ok(LAYOUT_FIELDS),
        PERSONA => Ok(PERSONA_FIELDS),
        _ => Err(invalid()),
    }
}

type Projection = BTreeMap<String, Value>;

fn project(settings: &Value, fields: Fields) -> Projection {
    fields
        .iter()
        .flat_map(|(shape, paths)| paths.iter().map(move |&path| (shape, path)))
        .filter_map(|(shape, path)| {
            let value = settings.pointer(path)?;
            shape.accepts(value).then(|| (path.into(), value.clone()))
        })
        .collect()
}

fn encode(projection: &Projection) -> Result<Vec<u8>> {
    serde_json::to_vec(projection).map_err(|_| invalid())
}

fn decode(bytes: &[u8], fields: Fields) -> Result<Projection> {
    let projection: Projection = serde_json::from_slice(bytes).map_err(|_| invalid())?;
    let allowed = projection.iter().all(|(path, value)| {
        fields
            .iter()
            .any(|(shape, paths)| paths.contains(&path.as_str()) && shape.accepts(value))
    });
    if !allowed {
        return Err(invalid());
    }
    Ok(projection)
}

pub(super) async fn read(repo: &dyn SettingsRepository, path: &str) -> Result<Vec<u8>> {
    let fields = fields(path)?;
    let settings = repo.load_user_settings().await?;
    encode(&project(&settings.settings.data, fields))
}

pub(super) async fn read_all(repo: &dyn SettingsRepository) -> Result<BTreeMap<String, Vec<u8>>> {
    let settings = repo.load_user_settings().await?;
    PATHS
        .iter()
        .map(|&path| {
            let value = project(&settings.settings.data, fields(path)?);
            Ok((path.into(), encode(&value)?))
        })
        .collect()
}

pub(super) struct Applied {
    pub(super) projection: Vec<u8>,
    pub(super) baseline: Vec<u8>,
}

pub(super) async fn apply(
    repo: &dyn SettingsRepository,
    path: &str,
    incoming: &[u8],
    previous: Option<&[u8]>,
    expected_hash: &str,
    conflicts: &Path,
) -> Result<Applied> {
    let fields = fields(path)?;
    let incoming = decode(incoming, fields)?;
    let mut baseline = previous
        .map(|bytes| decode(bytes, fields))
        .transpose()?
        .unwrap_or_default();
    let mut stored = repo.load_user_settings().await?;
    let data = &mut stored.settings.data;
    let mut local = project(data, fields);
    if digest(&encode(&local)?) != expected_hash {
        return Err(DomainError::Conflict(
            "Local settings changed during continuity merge".into(),
        ));
    }

    let mut changed = false;
    let mut divergent = Map::new();
    for (key, remote) in incoming {
        let current = local.get(&key);
        let common = baseline.get(&key);
        if current == Some(&remote) {
            baseline.insert(key, remote);
        } else if current == common
            && (current.is_some() || data.pointer(&key).is_none())
            && set(data, &key, &remote)
        {
            // A missing value from the peer never deletes a local preference.
            // If the peer supplies a value and only it changed, the new value is
            // now shared. Keep the old baseline across genuinely divergent edits.
            changed = true;
            local.insert(key.clone(), remote.clone());
            baseline.insert(key, remote);
        } else if common != Some(&remote) {
            divergent.insert(key, json!({"local": current, "incoming": remote}));
        }
    }

    if !divergent.is_empty() {
        let bytes = serde_json::to_vec(&divergent).map_err(|_| invalid())?;
        let category = dataset(path).ok_or_else(invalid)?;
        let copy = conflicts.join(format!("{category}-{}.json", digest(&bytes)));
        if !tokio::fs::try_exists(&copy).await.map_err(|error| {
            DomainError::InternalError(format!(
                "Cannot check saved settings conflict: {}",
                error.kind()
            ))
        })? {
            write_json_file(&copy, &divergent).await?;
        }
    }
    if changed {
        publish(repo, stored).await?;
    }
    Ok(Applied {
        projection: encode(&local)?,
        baseline: encode(&baseline)?,
    })
}

fn set(data: &mut Value, path: &str, value: &Value) -> bool {
    let mut segments = path[1..].split('/');
    let leaf = segments.next_back().expect("preference path has a leaf");
    let mut parent = data;
    for segment in segments {
        let Some(object) = parent.as_object_mut() else {
            return false;
        };
        parent = object
            .entry(segment)
            .or_insert_with(|| Value::Object(Map::new()));
    }
    let Some(object) = parent.as_object_mut() else {
        return false;
    };
    object.insert(leaf.into(), value.clone());
    true
}

async fn publish(repo: &dyn SettingsRepository, mut stored: StoredUserSettings) -> Result<()> {
    // Avatar writes remain the responsibility of the card file merge. Do not
    // consume a legacy registry if an import has yet to migrate its entries.
    if tt_domain::models::persona::take_personas(&mut stored.settings.data)?
        .is_some_and(|personas| !personas.is_empty())
    {
        return Err(DomainError::Conflict("Persona migration is pending".into()));
    }
    let bytes = serde_json::to_vec(&stored.settings.data).map_err(|_| invalid())?;
    let commit = repo.begin_commit(Some(stored.revision)).await?;
    let id = &commit.session_id;
    let result = async {
        let mut offset = 0;
        for chunk in bytes.chunks(commit.max_frame_bytes as usize) {
            offset = repo.append_commit(id, offset, chunk).await?;
        }
        repo.finish_commit(id, offset).await?;
        Ok(())
    }
    .await;
    if result.is_err() {
        let _ = repo.abort_commit(id).await;
    }
    result
}

#[cfg(test)]
pub(in crate::sync::lan) fn test_repo(user: &Path) -> std::sync::Arc<dyn SettingsRepository> {
    use tt_adapter_storage_core::FileSettingsRepository;
    use tt_domain::models::settings::UserSettings;

    std::sync::Arc::new(FileSettingsRepository::new(
        user.to_path_buf(),
        UserSettings { data: json!({}) },
        Default::default(),
        Default::default(),
        4 * 1024 * 1024,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tt_domain::models::settings::UserSettings;

    #[tokio::test]
    async fn merges_changed_preferences_through_the_settings_repository() {
        let root = tempfile::tempdir().unwrap();
        let repo = test_repo(root.path());
        repo.save_user_settings(UserSettings {
            data: json!({
                "amount_gen": 200,
                "oai_settings": {
                    "temp_openai": 0.7,
                    "proxy_password": "local-only",
                    "custom_include_headers": "local-only",
                },
                "extension_settings": {"private": {"token": "local-only"}},
            }),
        })
        .await
        .unwrap();
        let local = read(repo.as_ref(), PRESETS).await.unwrap();
        assert_eq!(
            decode(&local, PRESET_FIELDS).unwrap(),
            BTreeMap::from([
                ("/amount_gen".into(), json!(200)),
                ("/oai_settings/temp_openai".into(), json!(0.7)),
            ])
        );

        let applied = apply(
            repo.as_ref(),
            PRESETS,
            br#"{"/amount_gen":100,"/oai_settings/temp_openai":0.8}"#,
            Some(br#"{"/amount_gen":100,"/oai_settings/temp_openai":0.7}"#),
            &digest(&local),
            &root.path().join("conflicts"),
        )
        .await
        .unwrap();
        let stored = repo.load_user_settings().await.unwrap().settings.data;
        assert_eq!(stored["amount_gen"], 200);
        assert_eq!(stored["oai_settings"]["temp_openai"], 0.8);
        assert_eq!(stored["oai_settings"]["proxy_password"], "local-only");
        assert_eq!(
            stored["oai_settings"]["custom_include_headers"],
            "local-only"
        );
        assert_eq!(
            stored["extension_settings"]["private"]["token"],
            "local-only"
        );
        assert_eq!(
            applied.baseline.as_slice(),
            br#"{"/amount_gen":100,"/oai_settings/temp_openai":0.8}"#
        );

        let revision = repo.load_user_settings().await.unwrap().revision;
        assert!(
            apply(
                repo.as_ref(),
                PRESETS,
                br#"{"/oai_settings/proxy_password":"remote"}"#,
                Some(&applied.baseline),
                &digest(&applied.projection),
                &root.path().join("conflicts"),
            )
            .await
            .is_err()
        );
        assert_eq!(repo.load_user_settings().await.unwrap().revision, revision);
    }

    #[tokio::test]
    async fn keeps_a_single_copy_of_divergent_preferences_across_retries() {
        let root = tempfile::tempdir().unwrap();
        let repo = test_repo(root.path());
        repo.save_user_settings(UserSettings {
            data: json!({"power_user": {"font_scale": 1.2}}),
        })
        .await
        .unwrap();
        let local = read(repo.as_ref(), APPEARANCE).await.unwrap();
        let conflicts = root.path().join("conflicts");
        let common = br#"{"/power_user/font_scale":1}"#;
        let remote = br#"{"/power_user/font_scale":1.3}"#;

        for _ in 0..2 {
            let applied = apply(
                repo.as_ref(),
                APPEARANCE,
                remote,
                Some(common),
                &digest(&local),
                &conflicts,
            )
            .await
            .unwrap();
            assert_eq!(applied.projection, local);
            assert_eq!(applied.baseline.as_slice(), common);
        }
        let list = std::fs::read_dir(&conflicts)
            .unwrap()
            .collect::<std::io::Result<Vec<_>>>()
            .unwrap();
        assert_eq!(list.len(), 1);
        let copy: Value = crate::json_file::read_json_file(&list[0].path())
            .await
            .unwrap();
        assert_eq!(
            copy["/power_user/font_scale"],
            json!({"local": 1.2, "incoming": 1.3})
        );
    }
}
