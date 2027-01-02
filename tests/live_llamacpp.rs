//! Exercise the built-in provider against a running llama-server, like
//! `live_ollama` (docs/providers/local-models.md). No tools are executed.
//!
//! ```sh
//! llama-server -m model.gguf --alias coder --port 8090
//! LLAMACPP_HOST=127.0.0.1:8090 cargo test --test live_llamacpp -- --ignored
//! ```
//!
//! Set `ALTER_ZERO_MODEL` to choose a router entry and `LLAMACPP_API_KEY`
//! when the server requires a token.

use alter_zero::llm::models::fetch_models;
use alter_zero::llm::openai::OpenAiClient;
use alter_zero::llm::{ChatMessage, ProvidersFile, Selection};
use alter_zero::stream::CancelToken;

#[test]
#[ignore = "needs llama-server with a chat model"]
fn listed_model_streams_a_reply_and_reports_usage() {
    let cancel = CancelToken::new();
    let mut cfg = ProvidersFile::builtin()
        .model_config(&Selection {
            provider_id: "llamacpp".into(),
            api_base: std::env::var("LLAMACPP_HOST").ok(),
            api_key: std::env::var("LLAMACPP_API_KEY").ok(),
            temperature: Some(0.0),
            ..Selection::default()
        })
        .expect("llama.cpp is a built-in provider");
    let models = fetch_models(&cfg, &cancel).expect("list llama-server models");
    let model = match std::env::var("ALTER_ZERO_MODEL") {
        Ok(id) => models.iter().find(|m| m.id == id).expect("model listed"),
        Err(_) => {
            assert_eq!(models.len(), 1, "set ALTER_ZERO_MODEL for a router");
            &models[0]
        }
    };
    cfg.model.clone_from(&model.id);
    cfg.extra_body.insert("max_tokens".into(), 64.into());
    let mut streamed = String::new();
    let reply = OpenAiClient::new(cfg)
        .stream_chat(
            vec![ChatMessage::user("Say hello in one short sentence.")],
            &cancel,
            |delta| streamed.push_str(&delta.response),
        )
        .expect("stream chat completions");
    assert!(!streamed.trim().is_empty(), "{reply:?}");
    assert_eq!(streamed, reply.text.response);
    let usage = reply.usage.expect("final usage frame");
    assert!(usage.input > 0 && usage.output > 0, "{usage:?}");
}
