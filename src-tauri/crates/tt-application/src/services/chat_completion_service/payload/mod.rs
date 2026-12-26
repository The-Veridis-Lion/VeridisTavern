use serde_json::{Map, Value};

use crate::errors::ApplicationError;
use tt_domain::errors::DomainError;
use tt_ports::repositories::chat_completion_repository::ChatCompletionSource;

use super::OPENCODE_STABLE_CHAT_ID_FIELD;
use super::additional_parameters::AdditionalParameters;
use super::exchange::ChatCompletionProviderFormat;
use super::opencode::{self, OpenCodeApiFormat};

mod aws_bedrock;
mod chutes;
mod claude;
mod cohere;
mod content_parts;
mod custom;
mod deepseek;
mod extension_fields;
mod gemini_interactions;
mod makersuite;
mod minimax;
mod moonshot;
mod nanogpt;
mod openai;
mod openai_reasoning;
mod openai_responses;
mod openrouter;
mod prompt_post_processing;
mod shared;
mod tool_calls;
mod tool_choice;
mod vertexai;
mod workers_ai;
mod xai;
mod zai;

pub(super) fn build_payload(
    source: ChatCompletionSource,
    payload: Map<String, Value>,
    custom_prompt_placeholder: Result<&str, &DomainError>,
    additional_parameters: &AdditionalParameters,
) -> Result<(String, Value), ApplicationError> {
    let mut payload = payload;
    // Capture provider controls before wire builders discard internal fields.
    let format = ChatCompletionProviderFormat::from_payload(source, &payload)?;
    let custom_compat = source == ChatCompletionSource::Custom
        && format == ChatCompletionProviderFormat::OpenAiCompatible;
    let deepseek_options = deepseek::RequestOptions::from_payload(source, &payload)?;
    let opencode_format = (source == ChatCompletionSource::OpenCode)
        .then(|| opencode::format_from_payload(&payload))
        .transpose()?;
    payload.remove(OPENCODE_STABLE_CHAT_ID_FIELD);
    if opencode_format.is_some() {
        payload.remove("opencode_endpoint");
        payload.remove("opencode_api_format");
    }

    extension_fields::project_extension_fields(&mut payload, source, format)?;

    if !matches!(source, ChatCompletionSource::DeepSeek) {
        let placeholder = if custom_compat {
            custom_prompt_placeholder
        } else {
            Ok(prompt_post_processing::PROMPT_PLACEHOLDER)
        };
        prompt_post_processing::apply_custom_prompt_post_processing(&mut payload, placeholder)?;
    }

    let nonempty_array = |key| {
        payload
            .get(key)
            .and_then(Value::as_array)
            .is_some_and(|entries| !entries.is_empty())
    };
    let has_stop = nonempty_array("stop");
    let has_tools = nonempty_array("tools");
    let has_schema = payload.get("json_schema").is_some_and(Value::is_object);

    let (endpoint, mut body) = match source {
        ChatCompletionSource::OpenAi if format == ChatCompletionProviderFormat::OpenAiResponses => {
            openai_reasoning::prepare_openai_reasoning_request(&mut payload);
            openai_responses::build(payload)
        }
        ChatCompletionSource::OpenAi
        | ChatCompletionSource::Groq
        | ChatCompletionSource::SiliconFlow
        | ChatCompletionSource::Pollinations => openai::build(payload),
        ChatCompletionSource::OpenCode => {
            match opencode_format.expect("OpenCode format resolved") {
                OpenCodeApiFormat::OpenAiCompat => openai::build_chat(payload),
                OpenCodeApiFormat::OpenAiResponses => openai_responses::build(payload),
                OpenCodeApiFormat::ClaudeMessages => claude::build_passthrough(payload),
                OpenCodeApiFormat::Gemini => makersuite::build(payload),
            }
        }
        ChatCompletionSource::DeepSeek => deepseek::build(payload),
        ChatCompletionSource::Cohere => Ok(cohere::build(payload)?),
        ChatCompletionSource::Moonshot => moonshot::build(payload),
        ChatCompletionSource::NanoGpt => nanogpt::build(payload),
        ChatCompletionSource::Chutes => chutes::build(payload),
        ChatCompletionSource::Xai => xai::build(payload),
        ChatCompletionSource::WorkersAi => workers_ai::build(payload),
        ChatCompletionSource::OpenRouter => openrouter::build(payload),
        ChatCompletionSource::Zai => zai::build(payload),
        ChatCompletionSource::MiniMax => minimax::build(payload),
        ChatCompletionSource::Custom => custom::build(payload),
        ChatCompletionSource::Claude => Ok(claude::build(payload)?),
        ChatCompletionSource::AwsBedrock => Ok(aws_bedrock::build(payload)?),
        ChatCompletionSource::Makersuite => Ok(makersuite::build(payload)?),
        ChatCompletionSource::VertexAi => Ok(vertexai::build(payload)?),
    }?;

    if endpoint == "/chat/completions"
        && let Some(options) = deepseek_options
    {
        options.apply(body.as_object_mut().expect("wire builders return objects"));
    }
    let mut resolved_after_include = Vec::new();
    if custom_compat && endpoint == "/chat/completions" {
        // ST merges Custom includes before resolving these standard fields.
        resolved_after_include.extend(
            [
                ("reasoning_effort", body.get("reasoning_effort").is_some()),
                ("verbosity", body.get("verbosity").is_some()),
                ("stop", has_stop),
                ("tools", has_tools),
                ("tool_choice", has_tools),
                ("response_format", has_schema),
            ]
            .into_iter()
            .filter_map(|(field, resolved)| resolved.then_some(field)),
        );
    } else if custom_compat && endpoint == "/completions" && has_stop {
        resolved_after_include.push("stop");
    }
    additional_parameters.apply_body_overrides(&mut body, &resolved_after_include)?;
    Ok((endpoint, body))
}

#[cfg(test)]
fn build_test_payload(
    source: ChatCompletionSource,
    payload: Map<String, Value>,
) -> Result<(String, Value), ApplicationError> {
    build_payload(
        source,
        payload,
        Ok(prompt_post_processing::PROMPT_PLACEHOLDER),
        &AdditionalParameters::default(),
    )
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::AdditionalParameters;
    use super::build_test_payload as build_payload;
    use tt_ports::repositories::chat_completion_repository::ChatCompletionSource;

    #[test]
    fn custom_chat_preserves_st_tool_history_placeholder_and_override_order() {
        for (model, placeholder, excluded, expected_effort) in [
            (
                "gpt-5",
                "A synthetic starting prompt",
                "- top_p",
                Some("minimal"),
            ),
            ("gateway/unknown", "", "- top_p", Some("manual")),
            (
                "gpt-5",
                "A synthetic starting prompt",
                "- reasoning_effort\n- stream_options",
                None,
            ),
        ] {
            let payload = json!({
                "chat_completion_source": "custom",
                "model": model,
                "stream": true,
                "max_tokens": 65000,
                "top_p": 1,
                "stop": ["structured"],
                "reasoning_effort": "min",
                "custom_prompt_post_processing": "strict_tools",
                "custom_include_body": "reasoning_effort: manual\nstream_options: {include_usage: false}\nstop: [override]\ntools: []\ntool_choice: none",
                "custom_exclude_body": excluded,
                "messages": [
                    {"role": "system", "content": "System"},
                    {"role": "assistant", "content": "Call", "tool_calls": [
                        {"id": "tool1", "type": "function", "function": {"name": "f", "arguments": "{}"}}
                    ]},
                    {"role": "tool", "content": "Result", "tool_call_id": "tool1"},
                    {"role": "user", "content": "Proceed"}
                ],
                "tools": [{"type":"function","function":{"name":"f","parameters":{"type":"object"}}}]
            })
            .as_object()
            .unwrap()
            .clone();
            let additions = AdditionalParameters::from_payload(&payload).unwrap();
            let (endpoint, body) = super::build_payload(
                ChatCompletionSource::Custom,
                payload,
                Ok(placeholder),
                &additions,
            )
            .unwrap();

            assert_eq!(endpoint, "/chat/completions");
            assert_eq!(body["max_tokens"], 65000);
            assert_eq!(
                body.get("reasoning_effort").and_then(Value::as_str),
                expected_effort
            );
            assert_eq!(body["stop"], json!(["structured"]));
            assert_eq!(body["tools"][0]["function"]["name"], "f");
            assert!(body.get("tool_choice").is_none());
            if expected_effort.is_some() {
                assert_eq!(body["stream_options"], json!({"include_usage":false}));
                assert!(body.get("top_p").is_none());
            } else {
                assert!(body.get("stream_options").is_none());
            }
            assert_eq!(
                body["messages"][1],
                json!({"role":"user", "content":placeholder})
            );
            assert_eq!(body["messages"][2]["tool_calls"][0]["id"], "tool1");
            assert_eq!(
                body["messages"][3],
                json!({"role":"tool", "content":"Result", "tool_call_id":"tool1"})
            );
        }
    }

    #[test]
    fn invalid_placeholder_configuration_only_rejects_requests_inserting_it() {
        let error = super::DomainError::InvalidData("Invalid test config.yaml".into());
        for (source, first_role, rejected) in [
            (ChatCompletionSource::Custom, "user", false),
            (ChatCompletionSource::Custom, "system", true),
            (ChatCompletionSource::OpenAi, "system", false),
        ] {
            let payload = json!({
                "chat_completion_source": source.key(),
                "model": "synthetic",
                "custom_prompt_post_processing": "strict_tools",
                "messages": [{"role":first_role,"content":"Synthetic prompt"}],
            });
            let result = super::build_payload(
                source,
                payload.as_object().unwrap().clone(),
                Err(&error),
                &AdditionalParameters::default(),
            );
            assert_eq!(result.is_err(), rejected, "{source:?} / {first_role}");
            if rejected {
                assert!(matches!(
                    result,
                    Err(super::ApplicationError::ValidationError(_))
                ));
            }
        }
    }

    #[test]
    fn custom_legacy_completions_keeps_st_sampling_fields() {
        let payload = json!({
            "chat_completion_source": "custom",
            "model": "gpt-3.5-turbo-instruct",
            "messages": "Synthetic prompt",
            "top_k": 12,
            "max_completion_tokens": 50,
            "stop": ["structured"],
            "logprobs": 2,
            "top_logprobs": 99,
            "custom_include_body": "stop: [manual]"
        });
        let payload = payload.as_object().unwrap().clone();
        let additions = AdditionalParameters::from_payload(&payload).unwrap();
        let (endpoint, body) = super::build_payload(
            ChatCompletionSource::Custom,
            payload,
            Ok(super::prompt_post_processing::PROMPT_PLACEHOLDER),
            &additions,
        )
        .unwrap();
        assert_eq!(endpoint, "/completions");
        assert_eq!(body["prompt"], "Synthetic prompt");
        assert_eq!(body["top_k"], 12);
        assert_eq!(body["max_completion_tokens"], 50);
        assert_eq!(body["stop"], json!(["structured"]));
        assert_eq!(body["logprobs"], 2);
        assert!(body.get("top_logprobs").is_none());
    }

    #[test]
    fn converted_tool_call_history_replays_unusable_arguments_as_an_empty_object() {
        let error = "## Tool error\n\nRequest rejected";
        for arguments in ["null", "[1,2]", r#"{"path":"#] {
            for (format, arguments_path, error_path) in [
                ("openai_responses", "/input/1/arguments", "/input/2/output"),
                (
                    "claude_messages",
                    "/messages/1/content/0/input",
                    "/messages/2/content/0/content",
                ),
                (
                    "gemini_generate_content",
                    "/contents/1/parts/0/functionCall/args",
                    "/contents/2/parts/0/functionResponse/response/content",
                ),
                (
                    "gemini_interactions",
                    "/input/1/arguments",
                    "/input/2/result/0/text",
                ),
            ] {
                let payload = json!({
                    "chat_completion_source": "custom",
                    "custom_api_format": format,
                    "model": "test-model",
                    "tools": [{ "type": "function", "function": {
                        "name": "read_file", "parameters": { "type": "object" }
                    } }],
                    "messages": [
                        { "role": "user", "content": "Read a file" },
                        { "role": "assistant", "tool_calls": [{
                            "id": "call_1", "type": "function",
                            "function": { "name": "read_file", "arguments": arguments }
                        }] },
                        { "role": "tool", "tool_call_id": "call_1", "content": error }
                    ]
                });
                let (_, upstream) = build_payload(
                    ChatCompletionSource::Custom,
                    payload.as_object().unwrap().clone(),
                )
                .unwrap();
                let replay = upstream
                    .pointer(arguments_path)
                    .unwrap_or_else(|| panic!("{format} missing {arguments_path}: {upstream}"));
                let replay = match replay.as_str() {
                    Some(encoded) => serde_json::from_str::<Value>(encoded).unwrap(),
                    None => replay.clone(),
                };
                assert_eq!(replay, json!({}), "{format}: {arguments}");
                assert_eq!(
                    upstream.pointer(error_path),
                    Some(&json!(error)),
                    "{format}"
                );
            }
        }
    }

    #[test]
    fn each_format_receives_only_the_extension_fields_it_reads() {
        let call = |id: &str, signature: Option<&str>| {
            let mut call = json!({
                "id": id, "type": "function",
                "function": { "name": "weather", "arguments": "{\"city\":\"Paris\"}" }
            });
            if let Some(signature) = signature {
                call["signature"] = json!(signature);
            }
            call
        };
        let messages = json!([
            { "role": "user", "content": "Weather?" },
            {
                "role": "assistant",
                "content": "",
                "tool_calls": [call("call_1", None)],
                "native": {
                    "claude": { "content": [{
                        "type": "tool_use", "id": "call_1", "name": "weather",
                        "input": { "city": "claude-native" }
                    }] },
                    "gemini": { "content": { "role": "model", "parts": [{
                        "functionCall": { "id": "call_1", "name": "weather",
                                          "args": { "city": "gemini-native" } },
                        "thoughtSignature": "gemini-native-sig"
                    }] } },
                    "gemini_interactions": { "steps": [{
                        "type": "function_call", "id": "call_1", "name": "weather",
                        "arguments": { "city": "interactions-native" }, "signature": "opaque"
                    }] },
                    "openai_responses": { "responseId": "resp_1", "output": [{
                        "type": "function_call", "call_id": "call_1", "name": "weather",
                        "arguments": "{\"city\":\"responses-native\"}"
                    }] }
                }
            },
            { "role": "tool", "tool_call_id": "call_1", "content": "Sunny" },
            {
                "role": "assistant",
                "content": "And Rome?",
                "signature": "message-sig",
                "custom_field": "kept-field",
                "tool_calls": [call("call_2", Some("call-sig"))]
            },
            { "role": "tool", "tool_call_id": "call_2", "content": "Cloudy" }
        ]);
        let markers = [
            "claude-native",
            "gemini-native",
            "interactions-native",
            "responses-native",
            "message-sig",
            "call-sig",
            "kept-field",
        ];
        for (format, present) in [
            ("openai_compat", &["kept-field"][..]),
            ("claude_messages", &["claude-native"][..]),
            ("openai_responses", &["responses-native"][..]),
            (
                "gemini_generate_content",
                &["gemini-native", "message-sig", "call-sig"][..],
            ),
            (
                "gemini_interactions",
                &["interactions-native", "call-sig"][..],
            ),
        ] {
            let payload = json!({
                "chat_completion_source": "custom",
                "custom_api_format": format,
                "model": "test-model",
                "tools": [{ "type": "function", "function": {
                    "name": "weather", "parameters": { "type": "object" }
                } }],
                "messages": messages.clone()
            });
            let (_, upstream) = build_payload(
                ChatCompletionSource::Custom,
                payload.as_object().unwrap().clone(),
            )
            .unwrap();
            let upstream = upstream.to_string();
            for marker in markers {
                assert_eq!(
                    upstream.contains(marker),
                    present.contains(&marker),
                    "{format}: {marker} in {upstream}"
                );
            }
        }
    }

    #[test]
    fn openrouter_sends_signatures_as_reasoning_details() {
        let payload = json!({
            "chat_completion_source": "openrouter",
            "model": "google/gemini-3.5-flash",
            "messages": [
                { "role": "user", "content": "Weather?" },
                {
                    "role": "assistant",
                    "content": "Checking",
                    "signature": "text-sig",
                    "reasoning_details": [{ "type": "reasoning.text", "text": "Plan", "index": 0 }],
                    "native": { "gemini": { "content": { "role": "model", "parts": [] } } },
                    "tool_calls": [{
                        "id": "call_1", "type": "function", "signature": "call-sig",
                        "function": { "name": "weather", "arguments": "{}" }
                    }]
                },
                { "role": "tool", "tool_call_id": "call_1", "content": "Sunny" }
            ]
        });
        let (_, upstream) = build_payload(
            ChatCompletionSource::OpenRouter,
            payload.as_object().unwrap().clone(),
        )
        .unwrap();
        let message = &upstream["messages"][1];

        assert_eq!(
            message["reasoning_details"],
            json!([
                { "type": "reasoning.text", "text": "Plan", "index": 0 },
                { "index": 1, "id": "signature-1", "type": "reasoning.encrypted",
                  "data": "text-sig", "format": "google-gemini-v1" },
                { "index": 2, "id": "call_1", "type": "reasoning.encrypted",
                  "data": "call-sig", "format": "google-gemini-v1" }
            ])
        );
        assert!(message.get("signature").is_none());
        assert!(message.get("native").is_none());
        assert!(message["tool_calls"][0].get("signature").is_none());
    }

    #[test]
    fn claude_leaves_additional_body_overrides_to_service_layer() {
        let payload = json!({
            "chat_completion_source": "claude",
            "model": "claude-sonnet-4-5",
            "messages": [{"role": "user", "content": "hello"}],
            "stream": true,
            "custom_include_body": "{\"metadata\":{\"feature\":\"override\"}}",
            "custom_exclude_body": "[\"stream\"]"
        })
        .as_object()
        .cloned()
        .expect("payload must be object");

        let (_, upstream) =
            build_payload(ChatCompletionSource::Claude, payload).expect("payload should build");
        let body = upstream.as_object().expect("body must be object");

        assert!(body.get("metadata").is_none());
        assert_eq!(
            body.get("stream").and_then(serde_json::Value::as_bool),
            Some(true)
        );
    }

    #[test]
    fn openai_gpt_6_family_uses_responses_api_with_model_effort_levels() {
        for (model, minimum_effort) in [
            ("gpt-6-astra", "low"),
            ("gpt-6-sol", "none"),
            ("gpt-6-luna", "none"),
            ("gpt-6.1-sol", "low"),
            ("gpt-6.1-terra", "none"),
            ("gpt-6.2-astra", "low"),
            ("gpt-6.2-sol", "low"),
        ] {
            for (effort, expected) in [("min", minimum_effort), ("max", "max")] {
                let payload = json!({
                    "model": model,
                    "messages": [{"role": "user", "content": "hello"}],
                    "temperature": 0.7,
                    "reasoning_effort": effort
                })
                .as_object()
                .cloned()
                .expect("payload must be object");

                let (endpoint, upstream) = build_payload(ChatCompletionSource::OpenAi, payload)
                    .expect("payload should build");

                assert_eq!(endpoint, "/responses", "{model}");
                assert_eq!(upstream["model"], model);
                assert_eq!(
                    upstream["reasoning"]["effort"], expected,
                    "{model} {effort}"
                );
                assert_eq!(
                    upstream.get("temperature").is_some(),
                    expected == "none",
                    "{model} {effort}"
                );
            }
        }
    }

    #[test]
    fn opencode_selects_existing_wire_adapter_explicitly() {
        for (format, endpoint, model) in [
            (
                "openai_compat",
                "/chat/completions",
                "gpt-3.5-turbo-instruct",
            ),
            ("openai_responses", "/responses", "gateway/deepseek-v4-pro"),
            ("claude_messages", "/messages", "gateway/deepseek-v4-pro"),
            ("gemini", "/generateContent", "gateway/deepseek-v4-pro"),
        ] {
            let payload = json!({
                "chat_completion_source": "opencode",
                "opencode_endpoint": "zen",
                "opencode_api_format": format,
                "model": model,
                "messages": [{"role": "user", "content": "hello"}],
                "stream": false
            })
            .as_object()
            .cloned()
            .unwrap();

            let (actual_endpoint, upstream) =
                build_payload(ChatCompletionSource::OpenCode, payload).unwrap();
            assert_eq!(actual_endpoint, endpoint);
            assert!(upstream.get("thinking").is_none(), "{format}");
        }
    }

    #[test]
    fn custom_openai_responses_replays_native_function_call_through_payload_boundary() {
        let payload = json!({
            "chat_completion_source": "custom",
            "custom_api_format": "openai_responses",
            "model": "gateway/deepseek-v4-pro",
            "reasoning_effort": "medium",
            "messages": [
                { "role": "user", "content": "hi" },
                {
                    "role": "assistant",
                    "content": "",
                    "native": {
                        "openai_responses": {
                            "responseId": "resp_1",
                            "output": [{
                                "id": "fc_1",
                                "type": "function_call",
                                "call_id": "call_1",
                                "name": "workspace_write_file",
                                "arguments": "{\"path\":\"output/main.md\",\"content\":\"hi\"}"
                            }]
                        }
                    }
                },
                { "role": "tool", "tool_call_id": "call_1", "content": "ok" }
            ]
        })
        .as_object()
        .cloned()
        .expect("payload must be object");

        let (endpoint, upstream) =
            build_payload(ChatCompletionSource::Custom, payload).expect("payload should build");

        assert_eq!(endpoint, "/responses");
        assert_eq!(upstream["reasoning"]["effort"], "medium");
        assert!(upstream.get("thinking").is_none());
        assert!(upstream.get("reasoning_effort").is_none());
        let input = upstream
            .get("input")
            .and_then(Value::as_array)
            .expect("responses input should exist");
        assert_eq!(input[1]["type"], "function_call");
        assert_eq!(input[1]["call_id"], "call_1");
        assert_eq!(input[2]["type"], "function_call_output");
        assert_eq!(input[2]["call_id"], "call_1");
    }

    #[test]
    fn compat_deepseek_preserves_explicit_parameters() {
        for (source, model, effort) in [
            (
                ChatCompletionSource::Custom,
                " GO/deepseek-flash ",
                "provider-specific",
            ),
            (
                ChatCompletionSource::OpenCode,
                "OR/DeepSeek-v4.1-flash",
                "medium",
            ),
        ] {
            let payload = json!({
                "chat_completion_source": source.key(),
                "model": model,
                "messages": [{"role": "user", "content": "hello"}],
                "reasoning_effort": effort,
                "temperature": 1.2,
                "top_p": 0.7,
                "presence_penalty": 0.1,
                "frequency_penalty": 0.2
            });
            let (_, body) = build_payload(source, payload.as_object().unwrap().clone()).unwrap();

            assert_eq!(body["thinking"]["type"], "enabled", "{source:?}");
            assert_eq!(body["reasoning_effort"], effort, "{source:?}");
            assert_eq!(body["temperature"], 1.2);
            assert_eq!(body["top_p"], 0.7);
            assert_eq!(body["presence_penalty"], 0.1);
            assert_eq!(body["frequency_penalty"], 0.2);
        }
    }

    #[test]
    fn deepseek_repairs_tool_continuations_without_overwriting_reasoning() {
        for (source, reasoning) in [
            (ChatCompletionSource::DeepSeek, Value::Null),
            (
                ChatCompletionSource::Custom,
                json!("  original\nreasoning  "),
            ),
            (
                ChatCompletionSource::OpenCode,
                json!("  original\nreasoning  "),
            ),
        ] {
            let payload = json!({
                "chat_completion_source": source.key(),
                "model": "deepseek-v4-flash",
                "messages": [
                    {"role": "user", "content": "weather"},
                    {"role": "assistant", "content": "I'll check.", "reasoning_content": reasoning},
                    {"role": "user", "content": "please do"},
                    {"role": "assistant", "content": "", "tool_calls": [{
                        "id": "call_1", "type": "function",
                        "function": {"name": "weather", "arguments": "{}"}
                    }]},
                    {"role": "tool", "tool_call_id": "call_1", "content": "cloudy"}
                ],
                "tools": [{"type": "function", "function": {"name": "weather", "parameters": {
                    "type": "object", "properties": {}, "required": []
                }}}]
            });
            let (_, body) = build_payload(source, payload.as_object().unwrap().clone()).unwrap();

            assert_eq!(
                body["messages"][1].get("reasoning_content"),
                Some(&reasoning),
                "{source:?}"
            );
            assert_eq!(
                body["messages"][3].get("reasoning_content"),
                Some(&json!(""))
            );
            assert_eq!(
                body["tools"][0]["function"]["parameters"],
                json!({"type": "object", "properties": {}})
            );
            assert!(body.get("reasoning_effort").is_none());
        }
    }

    #[test]
    fn compat_deepseek_respects_disabled_thinking() {
        let payload = json!({
            "chat_completion_source": "opencode",
            "model": "deepseek-v4-pro",
            "include_reasoning": false,
            "reasoning_effort": "medium",
            "messages": [
                {"role": "user", "content": "weather"},
                {"role": "assistant", "content": "I'll check."}
            ],
            "tools": [{"type": "function", "function": {"name": "weather", "parameters": {"type": "object"}}}]
        });
        let (_, body) = build_payload(
            ChatCompletionSource::OpenCode,
            payload.as_object().unwrap().clone(),
        )
        .unwrap();

        assert_eq!(body["thinking"]["type"], "disabled");
        assert_eq!(body["reasoning_effort"], "medium");
        assert!(body["messages"][1].get("reasoning_content").is_none());
    }

    #[test]
    fn deepseek_compat_does_not_affect_other_sources_or_model_families() {
        for (source, model) in [
            (ChatCompletionSource::Custom, "deepseek-chat"),
            (ChatCompletionSource::OpenRouter, "deepseek/deepseek-v4-pro"),
        ] {
            let payload = json!({
                "chat_completion_source": source.key(),
                "model": model,
                "messages": [{"role": "user", "content": "hello"}],
                "include_reasoning": true
            });
            let (_, body) = build_payload(source, payload.as_object().unwrap().clone()).unwrap();
            assert!(body.get("thinking").is_none(), "{source:?}: {model}");
        }
    }

    #[test]
    fn post_processing_folds_speaker_names_and_keeps_tool_messages_whole() {
        for (format, speech, result_path, result) in [
            (
                "openai_compat",
                "/messages/0/content",
                "/messages/1",
                json!({ "role": "tool", "tool_call_id": "call_state", "name": "read_state", "content": "hp: 3" }),
            ),
            (
                "gemini_generate_content",
                "/contents/0/parts/0/text",
                "/contents/0/parts/1",
                json!({ "functionResponse": { "name": "read_state", "response": { "content": "hp: 3" } } }),
            ),
            (
                "gemini_interactions",
                "/input/0/content/0/text",
                "/input/1",
                json!({ "type": "function_result", "name": "read_state", "call_id": "call_state",
                        "result": [{ "type": "text", "text": "hp: 3" }] }),
            ),
        ] {
            let payload = json!({
                "chat_completion_source": "custom",
                "custom_api_format": format,
                "custom_prompt_post_processing": "semi_tools",
                "model": "test-model",
                "messages": [
                    { "role": "user", "name": "Alice", "content": "How is Mara?" },
                    { "role": "tool", "tool_call_id": "call_state", "name": "read_state", "content": "hp: 3" }
                ]
            });
            let (_, upstream) = build_payload(
                ChatCompletionSource::Custom,
                payload.as_object().unwrap().clone(),
            )
            .unwrap();
            assert_eq!(
                upstream.pointer(speech),
                Some(&json!("Alice: How is Mara?")),
                "{format}: {upstream}"
            );
            assert_eq!(
                upstream.pointer(result_path),
                Some(&result),
                "{format}: {upstream}"
            );
        }
    }
}
