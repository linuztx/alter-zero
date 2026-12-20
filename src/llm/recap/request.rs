//! Model, provider settings and schema policy for one isolated recap.
//! Like the classifier, start from the session's provider without its tools.
//! See docs/slash-commands/recap.md and docs/llm/llm.md.

use serde_json::{Value, json};

use crate::llm::openai::DEFAULT_API_BASE;
use crate::llm::tool_search::{self, NativeWire};
use crate::llm::{LlmError, ModelConfig, ThinkingMode, WireApi, classifier, local, ollama};

/// The common JSON schema, in the form the selected endpoint accepts.
/// A compatible chat wire alone says nothing about schema support. An
/// unknown gateway gets the same instructions and local validation.
fn recap_format(cfg: &ModelConfig) -> Option<(&'static str, Value)> {
    let base = match cfg.api_base.trim() {
        "" => DEFAULT_API_BASE,
        base => base,
    };
    let url = url::Url::parse(base).ok()?;
    let schema = || {
        json!({
            "type": "object",
            "properties": {
                "summary": {"type": "string"},
                "next_action": {"type": ["string", "null"]}
            },
            "required": ["summary", "next_action"],
            "additionalProperties": false
        })
    };
    match (cfg.wire_api, url.host_str()?) {
        (WireApi::Chat, "api.openai.com") => Some((
            "response_format",
            json!({
                "type": "json_schema",
                "json_schema": {"name": "conversation_recap", "strict": true, "schema": schema()}
            }),
        )),
        (WireApi::Responses, "api.openai.com" | "chatgpt.com") => Some((
            "text",
            json!({
                "format": {"type": "json_schema", "name": "conversation_recap", "strict": true, "schema": schema()}
            }),
        )),
        // Structured output and native tool search both start at Claude 4.5
        // on the direct Messages API.
        (WireApi::Anthropic, _) if tool_search::native_wire(cfg) == Some(NativeWire::Messages) => {
            Some((
                "output_config",
                json!({"format": {"type": "json_schema", "schema": schema()}}),
            ))
        }
        (WireApi::Ollama, _) if ollama::is_local_base(base) => Some(("format", schema())),
        _ => None,
    }
}

/// An isolated side request (`docs/slash-commands/recap.md`). A provider
/// that would strip the prompt or disable our storage safeguard cannot
/// run a recap. Optional fields still follow its ordinary `drop_params`.
pub(in crate::llm) fn config(
    session: &ModelConfig,
    model_override: Option<&str>,
) -> Option<ModelConfig> {
    let mut cfg = classifier::verdict_config(session, model_override);
    // An omitted mode can turn thinking back on, notably on Ollama.
    // Another model may not offer Off. Never borrow the session's
    // effort ladder or priority tier for this side request.
    let off = cfg.model == session.model && session.thinking == Some(ThinkingMode::Off);
    if off {
        cfg.thinking = session.thinking;
    }
    let required: &[&str] = match cfg.wire_api {
        WireApi::Chat | WireApi::Ollama => &["messages"],
        WireApi::Responses => &["input", "instructions", "store"],
        WireApi::Anthropic => &["messages", "system", "max_tokens"],
        WireApi::CloudCode => &["contents", "systemInstruction"],
    };
    if cfg
        .drop_params
        .iter()
        .any(|key| required.contains(&key.as_str()))
    {
        return None;
    }

    retain_provider_settings(&mut cfg, off);
    cfg.cache_key = None;
    cfg.extra_headers.retain(|(name, _)| {
        !matches!(
            name.to_ascii_lowercase().replace('_', "-").as_str(),
            "session-id" | "conversation-id" | "x-session-id" | "x-conversation-id" | "x-initiator"
        )
    });
    if let Some((key, format)) = recap_format(&cfg)
        && !cfg.drop_params.iter().any(|dropped| dropped == key)
    {
        cfg.extra_body.insert(key.into(), format);
    }
    // Responses shares the text object between our schema and provider
    // verbosity. Copy only the supported setting, never a provider format.
    if cfg.wire_api == WireApi::Responses
        && !cfg.drop_params.iter().any(|field| field == "text")
        && let Some(level @ ("low" | "medium" | "high")) = session
            .extra_body
            .get("text")
            .and_then(|text| text["verbosity"].as_str())
    {
        cfg.extra_body.entry("text").or_insert_with(|| json!({}))["verbosity"] = json!(level);
    }
    Some(cfg)
}

/// Keep routing, privacy, limits and sampling. Provider settings can
/// overwrite even the model, instructions, tools and storage policy,
/// so only carry known controls. Let each wire spell Off itself.
fn retain_provider_settings(cfg: &mut ModelConfig, off: bool) {
    // Some local servers read their thinking switch from the template.
    let keep_switch = |name: &str, value: &mut Value| {
        if !value.is_boolean() {
            return false;
        }
        if off {
            *value = json!(name == "disable_thinking");
        }
        true
    };
    cfg.extra_body.retain(|key, value| match key.as_str() {
        "provider"
        | "safety_identifier"
        | "max_tokens"
        | "max_completion_tokens"
        | "max_output_tokens"
        | "temperature"
        | "top_p"
        | "top_k"
        | "min_p"
        | "seed"
        | "frequency_penalty"
        | "presence_penalty"
        | "repetition_penalty" => true,
        // An empty list explicitly disables OpenRouter's default transform.
        "transforms" if cfg.wire_api == WireApi::Chat => value
            .as_array()
            .is_some_and(|names| names.iter().all(Value::is_string)),
        "top_a" if cfg.wire_api == WireApi::Chat => value.is_number(),
        "reasoning" | "reasoning_effort" => !off,
        "enable_thinking" | "disable_thinking" => keep_switch(key, value),
        "thinking" | "think" if off && cfg.wire_api == WireApi::Chat => {
            keep_switch(key, value) || value["type"] == "disabled"
        }
        "thinking" | "think" => !off,
        "chat_template_kwargs" => value.as_object_mut().is_some_and(|params| {
            params.retain(|name, value| {
                matches!(
                    name.as_str(),
                    "enable_thinking" | "thinking" | "disable_thinking"
                ) && keep_switch(name, value)
            });
            !params.is_empty()
        }),
        "options" | "keep_alive" => cfg.wire_api == WireApi::Ollama,
        "venice_parameters" => value.as_object_mut().is_some_and(|params| {
            params.retain(|name, value| {
                (name == "include_venice_system_prompt" && value == false)
                    || (name == "disable_thinking" && keep_switch(name, value))
            });
            // The chat builder recognizes Venice by this table.
            !params.is_empty() || off
        }),
        _ => false,
    });
}

/// Local servers may only describe the loaded context limit in words.
/// Ignore unknown envelopes and any input echoed beside an error.
pub(in crate::llm) fn local_context_overflow(cfg: &ModelConfig, body: &str) -> bool {
    cfg.auth.key_optional()
        && tool_search::error_words(body)
            .iter()
            .any(|part| !part.trim_start().starts_with(['{', '[']) && local::context_overflow(part))
}

/// A provider can reject the entire Responses `text` parameter or just
/// the nested `text.format` schema.
enum Refusal {
    Parameter,
    Format,
}

/// Remove a refused schema at most once. The provider may support
/// Responses verbosity even when it rejects just the format.
pub(in crate::llm) fn retry_without_schema(cfg: &mut ModelConfig, error: &LlmError) -> bool {
    let (key, field) = match cfg.wire_api {
        WireApi::Chat => ("response_format", "response_format"),
        WireApi::Responses => ("text", "text.format"),
        WireApi::Anthropic => ("output_config", "output_config"),
        WireApi::Ollama => ("format", "format"),
        WireApi::CloudCode => return false,
    };
    let Some(value) = cfg.extra_body.get_mut(key) else {
        return false;
    };
    if cfg.wire_api == WireApi::Responses && value.get("format").is_none() {
        return false;
    }
    let Some(refused) = schema_refusal(error, key, field) else {
        return false;
    };
    if matches!(refused, Refusal::Format)
        && cfg.wire_api == WireApi::Responses
        && let Some(text) = value.as_object_mut()
    {
        text.remove("format");
        if !text.is_empty() {
            return true;
        }
    }
    cfg.extra_body.remove(key);
    true
}

fn schema_refusal(error: &LlmError, key: &str, field: &str) -> Option<Refusal> {
    let LlmError::Api { status, body } = error else {
        return None;
    };
    if *status == 0 && key == "text" {
        return responses_refusal(body);
    }
    if !matches!(status, 400 | 422) {
        return None;
    }

    // The provider's parameter path is more specific than the prose. It
    // may name all of text even when the message mentions text.format.
    #[derive(serde::Deserialize)]
    struct Body {
        error: Option<Parameter>,
        message: Option<String>,
        detail: Option<String>,
    }
    #[derive(serde::Deserialize)]
    struct Parameter {
        param: String,
        message: Option<String>,
    }
    if let Ok(parsed) = serde_json::from_str::<Body>(body) {
        if let Some(error) = parsed.error {
            if let Some(message) = error.message.or(parsed.message)
                && !refusal_reason(key, &message.to_ascii_lowercase())
            {
                return None;
            }
            let param = error.param.trim();
            return if param == key {
                Some(Refusal::Parameter)
            } else if param == field
                || param
                    .strip_prefix(field)
                    .is_some_and(|s| s.starts_with('.'))
            {
                Some(Refusal::Format)
            } else {
                None
            };
        }
        // ChatGPT may send a detail string instead of an error or message.
        if key == "text"
            && parsed.message.is_none()
            && let Some(detail) = parsed.detail
        {
            return responses_refusal(&detail);
        }
    }
    tool_search::error_words(body).iter().find_map(|part| {
        let part = part.trim().to_ascii_lowercase();
        // Never infer a refusal from an envelope echoing input.
        if part.starts_with(['{', '[']) {
            return None;
        }
        part.split(". ").find_map(|sentence| {
            if !refusal_reason(key, sentence) {
                return None;
            }
            // On Responses, “text” alone is ordinary prose. Accept the
            // top-level name only where the error calls it a parameter.
            if sentence.split_once("parameter:").is_some_and(|(_, name)| {
                name.trim()
                    .trim_end_matches('.')
                    .trim_matches(['\'', '"', '`'])
                    == key
            }) {
                return Some(Refusal::Parameter);
            }
            (tool_search::names_word(sentence, field)
                || tool_search::names_word(sentence, "json_schema"))
            .then_some(Refusal::Format)
        })
    })
}

fn refusal_reason(key: &str, sentence: &str) -> bool {
    // Ollama's bare "format" can also mean the model name or a date.
    (key != "format" && sentence.contains("invalid"))
        || [
            "unsupported",
            "not supported",
            "does not support",
            "unknown",
            "unrecognized",
            "not permitted",
            "not allowed",
            "invalid format",
            "cannot unmarshal",
        ]
        .iter()
        .any(|reason| sentence.contains(reason))
}

/// Without a status or parameter, require a direct refusal. A failure
/// naming a model or key can mention the requested format incidentally.
fn responses_refusal(message: &str) -> Option<Refusal> {
    let message = message.trim().trim_end_matches('.').to_ascii_lowercase();
    let quotes = ['\'', '"', '`'];
    if let Some((reason, name)) = message.split_once("parameter:") {
        if !matches!(reason.trim(), "unsupported" | "unknown" | "unrecognized") {
            return None;
        }
        return match name.trim().trim_matches(quotes) {
            "text" => Some(Refusal::Parameter),
            "text.format" => Some(Refusal::Format),
            _ => None,
        };
    }
    let name = message.strip_prefix("unsupported ").or_else(|| {
        message
            .split_once(" is not supported")
            .map(|(name, _)| name)
    })?;
    matches!(name.trim_matches(quotes), "text.format" | "json_schema").then_some(Refusal::Format)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::{ChatMessage, openai::OpenAiClient};

    #[test]
    fn a_recap_selects_the_requested_model_and_overrides_provider_formats() {
        let mut cfg = ModelConfig::fallback();
        for key in [
            "model",
            "response_format",
            "stream",
            "service_tier",
            "plugins",
        ] {
            cfg.extra_body.insert(key.into(), json!("override"));
        }
        let messages = [ChatMessage::user("Recent conversation")];
        for (model, expected) in [
            (Some(" gpt-5-mini "), "gpt-5-mini"),
            (Some(" "), "gpt-4o-mini"),
        ] {
            let body = OpenAiClient::new(config(&cfg, model).unwrap()).build_payload(&messages);
            assert_eq!(body["model"], expected);
            assert_eq!(body["stream"], true);
            assert!(body.get("service_tier").is_none());
            assert!(body.get("plugins").is_none());
            assert_eq!(body["response_format"]["type"], "json_schema");
            let format = &body["response_format"]["json_schema"];
            assert_eq!(format["strict"], true);
            assert_eq!(
                format["schema"]["required"],
                json!(["summary", "next_action"])
            );
            assert_eq!(format["schema"]["additionalProperties"], false);
            assert_eq!(
                format["schema"]["properties"]["next_action"]["type"],
                json!(["string", "null"])
            );
        }
        assert_eq!(
            OpenAiClient::new(cfg).build_payload(&messages)["response_format"],
            "override"
        );
    }

    #[test]
    fn a_recap_keeps_provider_sampling_and_thinking_controls_without_template_instructions() {
        let mut cfg = ModelConfig::fallback();
        cfg.api_base = "http://localhost:8000/v1".into();
        cfg.extra_body.insert(
            "chat_template_kwargs".into(),
            json!({"enable_thinking":false, "system":"other task", "tools":["search"]}),
        );
        cfg.extra_body.insert("temperature".into(), json!(0.25));
        cfg.extra_body.insert("top_p".into(), json!(0.8));
        cfg.extra_body.insert("seed".into(), json!(123));
        cfg.drop_params = vec!["seed".into()];
        for (key, value) in [
            ("reasoning", json!({"enabled":false})),
            ("thinking", json!({"type":"disabled"})),
            ("think", json!(false)),
            ("enable_thinking", json!(false)),
            ("disable_thinking", json!(true)),
            ("reasoning_effort", json!("none")),
        ] {
            let mut provider = cfg.clone();
            provider.extra_body.insert(key.into(), value.clone());
            let recap = config(&provider, None).unwrap();
            let body = OpenAiClient::new(recap).build_payload(&[]);
            assert_eq!(body[key], value);
            assert_eq!(
                body["chat_template_kwargs"],
                json!({"enable_thinking":false})
            );
            assert_eq!(body["temperature"], 0.25);
            assert_eq!(body["top_p"], 0.8);
            assert!(body.get("seed").is_none());
        }
    }

    #[test]
    fn a_recap_honours_thinking_off_on_the_same_model_only() {
        let mut cfg = ModelConfig::fallback();
        cfg.wire_api = WireApi::Ollama;
        cfg.model = "qwen3".into();
        cfg.thinking = Some(ThinkingMode::Off);
        for model in [None, Some(" qwen3 ")] {
            let recap = config(&cfg, model).unwrap();
            let body = crate::llm::ollama::build_payload(&recap, &[], &[]);
            assert_eq!(body["think"], false);
        }
        let other = config(&cfg, Some("gpt-oss")).unwrap();
        let body = crate::llm::ollama::build_payload(&other, &[], &[]);
        assert!(body.get("think").is_none());

        cfg.extra_body.insert("think".into(), json!(true));
        let recap = config(&cfg, None).unwrap();
        let body = crate::llm::ollama::build_payload(&recap, &[], &[]);
        assert_eq!(body["think"], false);
    }

    #[test]
    fn a_recap_keeps_thinking_off_even_when_provider_defaults_enable_it() {
        let mut cfg = ModelConfig::fallback();
        cfg.thinking = Some(ThinkingMode::Off);
        cfg.extra_body.insert(
            "venice_parameters".into(),
            json!({"enable_web_search":"auto", "disable_thinking":false}),
        );
        let recap = config(&cfg, None).unwrap();
        let body = OpenAiClient::new(recap).build_payload(&[]);
        assert_eq!(body["reasoning"], json!({"enabled":false}));
        assert_eq!(body["venice_parameters"], json!({"disable_thinking":true}));

        cfg.extra_body.clear();
        cfg.wire_api = WireApi::Anthropic;
        cfg.extra_body
            .insert("thinking".into(), json!({"type":"adaptive"}));
        let recap = config(&cfg, None).unwrap();
        let body = crate::llm::anthropic::build_payload(&recap, &[], &[]);
        assert_eq!(body["thinking"], json!({"type":"disabled"}));
    }

    #[test]
    fn a_local_recap_turns_off_thinking_in_the_providers_template_too() {
        let mut cfg = ModelConfig::fallback();
        cfg.api_base = "http://localhost:8000/v1".into();
        cfg.thinking = Some(ThinkingMode::Off);
        cfg.reasoning_param = crate::llm::ReasoningParam::ReasoningEffort;
        cfg.extra_body.insert(
            "chat_template_kwargs".into(),
            json!({"enable_thinking":true}),
        );
        cfg.extra_body
            .insert("disable_thinking".into(), json!(false));
        cfg.extra_body
            .insert("reasoning".into(), json!({"effort":"high"}));
        let recap = config(&cfg, None).unwrap();
        let body = OpenAiClient::new(recap).build_payload(&[]);
        assert_eq!(
            body["chat_template_kwargs"],
            json!({"enable_thinking":false})
        );
        assert_eq!(body["disable_thinking"], true);
        assert_eq!(body["reasoning_effort"], "none");
        assert!(body.get("reasoning").is_none());
    }

    #[test]
    fn a_recap_formats_only_wires_that_support_a_schema() {
        let mut cfg = ModelConfig::fallback();
        cfg.wire_api = WireApi::Responses;
        cfg.api_base = "https://chatgpt.com".into();
        let responses = config(&cfg, None).unwrap();
        let body = crate::llm::responses::build_payload(&responses, &[], &[]);
        let format = &body["text"]["format"];
        assert_eq!(format["type"], "json_schema");
        assert_eq!(format["strict"], true);
        let schema = &format["schema"];
        assert_eq!(schema["properties"]["summary"]["type"], "string");
        cfg.wire_api = WireApi::Anthropic;
        cfg.api_base = "https://api.anthropic.com/v1".into();
        cfg.model = "claude-sonnet-4-6".into();
        let messages = config(&cfg, None).unwrap();
        let body = crate::llm::anthropic::build_payload(&messages, &[], &[]);
        // Messages expects the schema directly under output_config.format,
        // without the Responses wire's name and strict fields.
        assert_eq!(
            body["output_config"],
            json!({"format":{"type":"json_schema", "schema":schema}})
        );
        cfg.wire_api = WireApi::Ollama;
        cfg.api_base = "http://localhost:11434".into();
        let ollama = config(&cfg, None).unwrap();
        let body = crate::llm::ollama::build_payload(&ollama, &[], &[]);
        assert_eq!(body["format"]["required"], schema["required"]);
    }

    #[test]
    fn a_recap_is_prompt_only_on_unknown_hosts_or_when_the_format_is_dropped() {
        let mut cfg = ModelConfig::fallback();
        cfg.api_base = "https://api.openai.com.example.org/v1".into();
        for key in [
            "response_format",
            "format",
            "output_config",
            "text",
            "generationConfig",
            "toolConfig",
            "web_search",
            "include",
            "plugins",
            "parallel_tool_calls",
        ] {
            cfg.extra_body.insert(key.into(), json!("unrelated"));
        }
        for wire in [
            WireApi::Chat,
            WireApi::Responses,
            WireApi::Anthropic,
            WireApi::CloudCode,
        ] {
            cfg.wire_api = wire;
            let recap = config(&cfg, None).unwrap();
            assert!(recap.extra_body.is_empty(), "{:?}", recap.extra_body);
        }
        cfg.api_base = "https://api.openai.com/v1".into();
        cfg.wire_api = WireApi::Chat;
        cfg.drop_params = vec!["response_format".into(), "stream_options".into()];
        let recap = config(&cfg, None).unwrap();
        let body = OpenAiClient::new(recap).build_payload(&[ChatMessage::user("history")]);
        assert!(body.get("response_format").is_none());
        assert!(body.get("stream_options").is_none());
        cfg.wire_api = WireApi::Responses;
        for field in ["instructions", "store", "input"] {
            cfg.drop_params = vec![field.into()];
            assert!(config(&cfg, None).is_none());
        }
    }

    #[test]
    fn a_recap_keeps_routing_and_privacy_without_a_session_or_billing_override() {
        let mut cfg = ModelConfig::fallback();
        cfg.api_base = "https://openrouter.ai/api/v1".into();
        cfg.cache_key = Some("active-chat".into());
        let routing = json!({"data_collection":"deny","zdr":true,"only":["Venice"]});
        cfg.extra_body.insert("provider".into(), routing.clone());
        cfg.extra_body
            .insert("session_id".into(), json!("other-chat"));
        cfg.extra_headers = vec![
            ("X-Initiator".into(), "user".into()),
            ("Conversation_ID".into(), "other-chat".into()),
            ("X-Proxy-Key".into(), "secret".into()),
        ];
        let recap = config(&cfg, None).unwrap();
        assert_eq!(
            recap.extra_headers,
            [("X-Proxy-Key".into(), "secret".into())]
        );
        let body = OpenAiClient::new(recap).build_payload(&[]);
        assert_eq!(body["provider"], routing);
        assert!(body.get("session_id").is_none());
        assert!(body.get("prompt_cache_key").is_none());
    }

    #[test]
    fn a_chat_recap_keeps_transform_choices_and_top_a_without_plugins() {
        let mut cfg = ModelConfig::fallback();
        cfg.api_base = "https://openrouter.ai/api/v1".into();
        cfg.extra_body.insert("top_a".into(), json!(0.3));
        cfg.extra_body
            .insert("plugins".into(), json!([{"id":"web"}]));
        let payload =
            |cfg: &ModelConfig| OpenAiClient::new(config(cfg, None).unwrap()).build_payload(&[]);
        for transforms in [json!(["middle-out"]), json!([])] {
            cfg.extra_body
                .insert("transforms".into(), transforms.clone());
            let body = payload(&cfg);
            assert_eq!(body["transforms"], transforms);
            assert_eq!(body["top_a"], 0.3);
            assert!(body.get("plugins").is_none());
        }
        cfg.drop_params = vec!["transforms".into(), "top_a".into()];
        let body = payload(&cfg);
        assert!(body.get("transforms").is_none());
        assert!(body.get("top_a").is_none());
    }

    #[test]
    fn a_recap_only_accepts_well_formed_chat_controls() {
        let mut cfg = ModelConfig::fallback();
        cfg.extra_body.insert(
            "transforms".into(),
            json!(["middle-out", {"prompt":"replace"}]),
        );
        cfg.extra_body.insert("top_a".into(), json!("high"));
        let body = config(&cfg, None).unwrap().extra_body;
        assert!(!body.contains_key("transforms"));
        assert!(!body.contains_key("top_a"));
        cfg.wire_api = WireApi::Responses;
        cfg.extra_body.insert("transforms".into(), json!([]));
        cfg.extra_body.insert("top_a".into(), json!(0.3));
        let body = config(&cfg, None).unwrap().extra_body;
        assert!(!body.contains_key("transforms"));
        assert!(!body.contains_key("top_a"));
    }

    #[test]
    fn a_chatgpt_recap_retries_a_schema_rejection_in_detail_or_the_stream_once() {
        let mut cfg = ModelConfig::fallback();
        cfg.api_base = "https://chatgpt.com/backend-api/codex".into();
        cfg.wire_api = WireApi::Responses;
        cfg.auth = crate::llm::AuthScheme::ChatGptCodex;
        for (status, body) in [
            (400, r#"{"detail":"Unsupported parameter: text"}"#),
            (422, r#"{"detail":"Unsupported parameter: 'text.format'."}"#),
            // The Responses reader reports an in-band failure as status zero.
            (0, "Unsupported parameter: text.format"),
            (0, "text.format is not supported"),
            (0, "'text.format' is not supported with this model."),
        ] {
            let mut recap = config(&cfg, Some("gpt-5")).unwrap();
            let error = LlmError::Api {
                status,
                body: body.into(),
            };
            assert!(retry_without_schema(&mut recap, &error), "{error:?}");
            assert!(!retry_without_schema(&mut recap, &error));
            assert!(
                crate::llm::responses::build_payload(&recap, &[], &[])
                    .get("text")
                    .is_none()
            );
        }
        let mut recap = config(&cfg, Some("gpt-5")).unwrap();
        for (status, body) in [
            (401, r#"{"detail":"Unsupported parameter: text"}"#),
            (403, "Unsupported parameter: text.format"),
            (
                400,
                r#"{"detail":"Invalid API key","request":{"text":{"format":{"type":"json_schema"}}}}"#,
            ),
            (422, r#"{"detail":{"input":"Unsupported parameter: text"}}"#),
            (
                400,
                r#"{"error":"Invalid API key","detail":"Unsupported parameter: text"}"#,
            ),
            (400, r#"{"detail":"text"}"#),
            (0, "text.format"),
            (0, "Invalid credentials for text.format"),
            (0, "Unknown API key for json_schema"),
            (0, "Unsupported model for text.format"),
            (0, "Unsupported model for generating text"),
        ] {
            let error = LlmError::Api {
                status,
                body: body.into(),
            };
            assert!(!retry_without_schema(&mut recap, &error), "{error:?}");
        }
    }

    #[test]
    fn a_recap_schema_retry_uses_the_wire_field_and_stays_on_the_same_model() {
        for (wire, base, model, key, reason) in [
            (
                WireApi::Responses,
                "https://chatgpt.com",
                "gpt-5",
                "text",
                "Unsupported parameter: text",
            ),
            (
                WireApi::Responses,
                "https://api.openai.com/v1",
                "gpt-5",
                "text",
                "text.format is not supported",
            ),
            (
                WireApi::Anthropic,
                "https://api.anthropic.com/v1",
                "claude-haiku-4-5",
                "output_config",
                "output_config.format: Extra inputs are not permitted",
            ),
            (
                WireApi::Ollama,
                "http://127.0.0.1:11434",
                "qwen",
                "format",
                "Unsupported format",
            ),
        ] {
            let mut cfg = ModelConfig::fallback();
            cfg.api_base = base.into();
            cfg.wire_api = wire;
            let mut recap = config(&cfg, Some(model)).unwrap();
            assert!(recap.extra_body.contains_key(key));
            assert!(!retry_without_schema(
                &mut recap,
                &LlmError::Api {
                    status: 400,
                    body: "Invalid model name format".into(),
                }
            ));
            assert!(!retry_without_schema(
                &mut recap,
                &LlmError::Api {
                    status: 400,
                    body: "Unsupported model for generating text".into(),
                }
            ));
            assert!(retry_without_schema(
                &mut recap,
                &LlmError::Api {
                    status: 422,
                    body: reason.into()
                }
            ));
            assert!(!recap.extra_body.contains_key(key));
            assert_eq!(recap.model, model);
        }
    }

    #[test]
    fn a_recap_rejects_provider_overrides_of_the_prompt_or_history() {
        let mut cfg = ModelConfig::fallback();
        cfg.api_base = "https://gateway.example/v1".into();
        for key in [
            "prompt",
            "input",
            "inputs",
            "messages",
            "system",
            "instructions",
            "conversation",
            "conversation_id",
            "previous_response_id",
            "context",
            "contents",
            "systemInstruction",
            "system_instruction",
            "cachedContent",
            "cached_content",
        ] {
            cfg.extra_body.insert(key.into(), json!("other chat"));
        }
        cfg.extra_body.insert("store".into(), json!(true));
        let recap = config(&cfg, None).unwrap();
        assert!(recap.extra_body.is_empty(), "{:?}", recap.extra_body);
    }

    #[test]
    fn a_missing_parameter_is_not_a_schema_refusal() {
        for (wire, parameter) in [
            (WireApi::Responses, "text"),
            (WireApi::Responses, "text.format"),
            (WireApi::Chat, "response_format"),
        ] {
            let mut cfg = ModelConfig::fallback();
            cfg.wire_api = wire;
            let mut recap = config(&cfg, None).unwrap();
            let message = format!("Missing required parameter: '{parameter}'.");
            for body in [
                json!({"error":{"param":parameter, "message":message}}).to_string(),
                message,
            ] {
                let error = LlmError::Api { status: 400, body };
                assert!(!retry_without_schema(&mut recap, &error), "{error:?}");
            }
        }
    }

    #[test]
    fn a_schema_retry_follows_the_rejected_parameter_over_conflicting_prose() {
        let mut cfg = ModelConfig::fallback();
        cfg.wire_api = WireApi::Responses;
        cfg.extra_body
            .insert("text".into(), json!({"verbosity":"low"}));
        for (param, mentioned, retry, keep_text) in [
            ("text", "text.format", true, false),
            ("text.format", "text", true, true),
            ("model", "text", false, true),
        ] {
            let mut recap = config(&cfg, None).unwrap();
            let error = LlmError::Api {
                status: 400,
                body: json!({"error":{
                    "param":param,
                    "message":format!("Unsupported parameter: {mentioned}")
                }})
                .to_string(),
            };
            assert_eq!(retry_without_schema(&mut recap, &error), retry, "{error:?}");
            assert_eq!(
                recap.extra_body.contains_key("text"),
                keep_text,
                "{error:?}"
            );
        }
    }

    #[test]
    fn a_responses_recap_preserves_only_verbosity_across_a_schema_retry() {
        let mut cfg = ModelConfig::fallback();
        cfg.wire_api = WireApi::Responses;
        let refusal = LlmError::Api {
            status: 400,
            body: "Unsupported parameter: text.format".into(),
        };
        for level in ["low", "medium", "high"] {
            cfg.extra_body.insert(
                "text".into(),
                json!({"verbosity":level, "format":{"type":"text"}, "input":"other task"}),
            );
            let mut recap = config(&cfg, None).unwrap();
            let body = crate::llm::responses::build_payload(&recap, &[], &[]);
            assert_eq!(body["text"]["verbosity"], level);
            assert_eq!(body["text"]["format"]["type"], "json_schema");
            assert!(body["text"].get("input").is_none());
            assert!(retry_without_schema(&mut recap, &refusal));
            let plain = crate::llm::responses::build_payload(&recap, &[], &[]);
            assert_eq!(plain["text"], json!({"verbosity":level}));
            assert!(!retry_without_schema(&mut recap, &refusal));
        }
        let mut recap = config(&cfg, None).unwrap();
        assert!(retry_without_schema(
            &mut recap,
            &LlmError::Api {
                status: 400,
                body: r#"{"detail":"Unsupported parameter: text"}"#.into(),
            }
        ));
        assert!(!recap.extra_body.contains_key("text"));
    }

    #[test]
    fn a_prompt_only_recap_keeps_valid_verbosity_without_enabling_a_retry() {
        let mut cfg = ModelConfig::fallback();
        cfg.api_base = "https://proxy.example/v1".into();
        cfg.wire_api = WireApi::Responses;
        cfg.extra_body.insert(
            "text".into(),
            json!({"verbosity":"low", "format":{"type":"json_schema"}}),
        );
        let mut recap = config(&cfg, None).unwrap();
        assert_eq!(
            recap.extra_body.get("text"),
            Some(&json!({"verbosity":"low"}))
        );
        assert!(!retry_without_schema(
            &mut recap,
            &LlmError::Api {
                status: 400,
                body: "Unsupported parameter: text".into(),
            }
        ));
        for level in [json!("invalid"), json!({"input":"other task"}), json!(1)] {
            cfg.extra_body
                .insert("text".into(), json!({"verbosity":level}));
            let recap = config(&cfg, None).unwrap();
            assert!(!recap.extra_body.contains_key("text"));
        }
        cfg.drop_params = vec!["text".into()];
        cfg.extra_body
            .insert("text".into(), json!({"verbosity":"low"}));
        let recap = config(&cfg, None).unwrap();
        let body = crate::llm::responses::build_payload(&recap, &[], &[]);
        assert!(body.get("text").is_none());
    }
}
