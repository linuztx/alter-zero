//! Live llama.cpp integration tests (`docs/providers/llama-cpp.md`) — the
//! full production pipeline against a real `llama-server`: the `/v1/models` +
//! `/props` listing, `LlmBackend::spawn` → the chat-completions stream →
//! `StreamEvent`s, with thinking on and off, a tool round, an image, the
//! refusals it explains, and a router loading a model on its first request.
//!
//! All `#[ignore]`d so `cargo test` stays offline and deterministic. Run
//! explicitly against a server of your own — any chat model does; one that
//! thinks, calls tools and sees images has every test do something:
//!
//! ```sh
//! llama-server -m model.gguf --mmproj mmproj.gguf --ctx-size 32768
//! cargo test --test live_llamacpp -- --ignored --nocapture
//! ```
//!
//! `LLAMACPP_HOST` points them at another server, with `LLAMACPP_API_KEY` where
//! it wants a key, and `ALTER_ZERO_LIVE_LLAMACPP_MODEL` names the model on a
//! router (default: the first listed). What a server cannot be asked — an
//! image of a model that is blind, a router's unloaded model of a server
//! running one — is printed as skipped.

use std::path::PathBuf;

use alter_zero::context::{ContextMessage, ContextRole};
use alter_zero::llm::local::base_from_host;
use alter_zero::llm::models::fetch_models;
use alter_zero::llm::{
    LlmBackend, LlmError, ModelConfig, ModelEntry, ProvidersFile, Selection, ThinkingMode,
};
use alter_zero::stream::{CancelToken, ReplySource, StreamEvent, TokenUsage};

/// The built-in provider's config for `model`, pointed where the boundary
/// would point it.
fn config(model: &str, thinking: Option<ThinkingMode>, context: Option<u64>) -> ModelConfig {
    let providers = ProvidersFile::builtin();
    let own = providers
        .get("llamacpp")
        .expect("llama.cpp ships")
        .kwargs
        .api_base
        .clone();
    providers
        .model_config(&Selection {
            provider_id: "llamacpp".to_string(),
            model: model.to_string(),
            api_key: std::env::var("LLAMACPP_API_KEY").ok(),
            temperature: Some(0.0),
            thinking,
            vision: None,
            context,
            api_base: std::env::var("LLAMACPP_HOST")
                .ok()
                .map(|host| base_from_host(&host, &own)),
            cache_key: None,
            service_tier: None,
        })
        .expect("llama.cpp is a built-in provider")
}

fn listing() -> Vec<ModelEntry> {
    fetch_models(&config("", None, None), &CancelToken::new()).expect("the listing")
}

/// The model under test, as the listing describes it.
fn model() -> ModelEntry {
    let named = std::env::var("ALTER_ZERO_LIVE_LLAMACPP_MODEL").ok();
    listing()
        .into_iter()
        .find(|row| named.as_ref().is_none_or(|id| row.id == *id))
        .expect("the server lists the model")
}

fn backend(row: &ModelEntry, thinking: Option<ThinkingMode>, tools: bool) -> LlmBackend {
    LlmBackend::configure(
        config(&row.id, thinking, row.context),
        Some("You are a terse assistant. Answer in as few words as possible.".to_string()),
        tools,
    )
}

/// The quickest mode `row` offers: what a test not about thinking runs in.
fn quick(row: &ModelEntry) -> Option<ThinkingMode> {
    row.reasoning.as_ref().map(|support| support.modes()[0])
}

/// Everything one turn streamed, in order.
fn run(backend: &LlmBackend, prompt: &str, images: Vec<PathBuf>) -> Vec<StreamEvent> {
    let mut context = vec![ContextMessage::new(ContextRole::User, prompt)];
    context[0].images = images.clone();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let handle = backend.spawn(prompt.to_string(), images, context, tx, CancelToken::new());
    let mut events = Vec::new();
    while let Some(event) = rx.blocking_recv() {
        let done = matches!(event, StreamEvent::StreamDone | StreamEvent::Error(_));
        events.push(event);
        if done {
            break;
        }
    }
    handle.join().expect("backend thread joins");
    events
}

/// The reply text out of a turn's events; panics on a backend error.
fn reply_text(events: &[StreamEvent]) -> String {
    let mut text = String::new();
    for event in events {
        match event {
            StreamEvent::Chunk(chunk) => text.push_str(chunk),
            StreamEvent::Error(e) => panic!("backend error: {e}"),
            _ => {}
        }
    }
    text
}

fn thought(events: &[StreamEvent]) -> String {
    events
        .iter()
        .filter_map(|event| match event {
            StreamEvent::ThinkingChunk(text) => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

fn usages(events: &[StreamEvent]) -> Vec<TokenUsage> {
    events
        .iter()
        .filter_map(|event| match event {
            StreamEvent::Usage(usage) => Some(*usage),
            _ => None,
        })
        .collect()
}

/// Is this a router's model that is not loaded, whose thinking nobody can
/// read yet?
fn unread(row: &ModelEntry) -> bool {
    row.reasoning
        .as_ref()
        .is_some_and(|support| support.descriptions.is_none())
}

#[test]
#[ignore = "needs a running llama-server"]
fn live_listing_names_models_and_the_windows_they_run_with() {
    let rows = listing();
    for row in &rows {
        println!(
            "{:<40} vision={:?} context={:?} reasoning={:?}",
            row.id, row.vision, row.context, row.reasoning
        );
    }
    assert!(!rows.is_empty(), "the server lists a model");
    for row in &rows {
        assert_eq!(row.provider, "llamacpp");
        // A router started without `--ctx-size` cannot tell a model's window
        // before it has loaded it.
        assert!(
            row.context.is_some() || unread(row),
            "{} has no window",
            row.id
        );
        assert!(row.vision.is_some(), "{} says nothing of images", row.id);
    }
}

#[test]
#[ignore = "needs a running llama-server"]
fn live_thinking_is_streamed_when_on_and_absent_when_off() {
    let row = model();
    let Some(support) = row.reasoning.clone() else {
        println!("skipped: {} does not think", row.id);
        return;
    };
    let on = run(
        &backend(&row, Some(support.default_mode()), false),
        "Say hi in two words.",
        vec![],
    );
    println!(
        "thought {} chars: {:?}",
        thought(&on).len(),
        reply_text(&on)
    );
    assert!(!thought(&on).is_empty(), "it thinks by default");
    assert!(!reply_text(&on).trim().is_empty());
    assert!(
        !reply_text(&on).contains("<think>"),
        "a thought is no reply"
    );
    let usage = usages(&on);
    assert_eq!(usage.len(), 1, "one round, one usage frame: {usage:?}");
    assert!(usage[0].input > 0 && usage[0].output > 0, "{usage:?}");
    if !support.can_disable {
        println!("skipped: {} has no off switch", row.id);
        return;
    }
    let off = run(
        &backend(&row, Some(ThinkingMode::Off), false),
        "Say hi in two words.",
        vec![],
    );
    println!("off: {:?}", reply_text(&off));
    assert_eq!(thought(&off), "", "reasoning_effort: none silences it");
    assert!(!reply_text(&off).trim().is_empty());
}

#[test]
#[ignore = "needs a running llama-server with a tool-calling model"]
fn live_tool_round_trip() {
    let row = model();
    // Thinking stays on: a small model picks the right tool of a dozen
    // reliably only after reasoning about it.
    let thinking = row.reasoning.as_ref().map(|support| support.default_mode());
    let events = run(
        &backend(&row, thinking, true),
        "Run the shell command `echo alter-zero-live-ok` with the bash tool, then reply \
         with exactly what it printed.",
        vec![],
    );
    let text = reply_text(&events);
    println!("reply: {text:?}");
    let started: Vec<String> = events
        .iter()
        .filter_map(|event| match event {
            StreamEvent::ToolStart { name, args, .. } => Some(format!("{name}({args})")),
            _ => None,
        })
        .collect();
    println!("tool calls: {started:?}");
    assert!(
        started
            .iter()
            .any(|call| call.to_ascii_lowercase().starts_with("bash(")),
        "the model called bash: {started:?}"
    );
    assert!(
        events
            .iter()
            .any(|event| matches!(event, StreamEvent::ToolEnd { ok: true, .. })),
        "the call ran and succeeded"
    );
    assert!(text.contains("alter-zero-live-ok"), "{text:?}");
    let usage = usages(&events);
    println!("usage: {usage:?}");
    assert!(usage.len() >= 2, "a tool round and an answer round");
}

#[test]
#[ignore = "needs a running llama-server with a model that sees"]
fn live_image_round_on_a_vision_model() {
    let row = model();
    if row.vision != Some(true) {
        println!("skipped: {} does not see", row.id);
        return;
    }
    let path = std::env::temp_dir().join(format!(
        "alter-zero-live-llamacpp-red-{}.png",
        std::process::id()
    ));
    image::RgbImage::from_pixel(64, 64, image::Rgb([0xff, 0x00, 0x00]))
        .save(&path)
        .expect("write the png");
    let events = run(
        &backend(&row, quick(&row), false),
        "What colour fills this image?",
        vec![path.clone()],
    );
    std::fs::remove_file(&path).ok();
    let text = reply_text(&events);
    println!("reply: {text:?}");
    assert!(text.to_ascii_lowercase().contains("red"), "{text:?}");
}

#[test]
#[ignore = "needs a running llama-server"]
fn live_a_prompt_too_long_for_the_window_says_how_to_start_the_server() {
    let row = model();
    let window = usize::try_from(row.context.expect("a window")).expect("fits");
    // A token or more to a word, and refused before any of it is read.
    let prompt = "window ".repeat(window + window / 4);
    let events = run(&backend(&row, quick(&row), false), &prompt, vec![]);
    let Some(StreamEvent::Error(reason)) = events.last() else {
        panic!("a prompt with no room for it fails the turn");
    };
    println!("{reason}");
    assert!(reason.contains(&format!("{window} tokens")), "{reason}");
    assert!(reason.contains("--ctx-size"), "{reason}");
}

#[test]
#[ignore = "needs a running llama-server started with --api-key"]
fn live_a_guarded_server_refuses_a_listing_without_its_key() {
    let mut cfg = config("", None, None);
    if cfg.api_key.is_none() {
        println!("skipped: LLAMACPP_API_KEY is not set");
        return;
    }
    fetch_models(&cfg, &CancelToken::new()).expect("its key opens it");
    for key in [None, Some("wrong".to_string())] {
        cfg.api_key = key;
        let refused = fetch_models(&cfg, &CancelToken::new());
        assert!(
            matches!(refused, Err(LlmError::Api { status: 401, .. })),
            "{refused:?}"
        );
    }
}

#[test]
#[ignore = "needs a running llama-server started with no model (a router)"]
fn live_a_routers_model_is_read_once_a_turn_has_loaded_it() {
    let Some(row) = listing().into_iter().find(unread) else {
        println!("skipped: no model waits to be loaded");
        return;
    };
    println!("loading {}", row.id);
    let events = run(
        &backend(&row, Some(ThinkingMode::Off), false),
        "Say hi in two words.",
        vec![],
    );
    println!("reply: {:?}", reply_text(&events));
    let loaded = listing()
        .into_iter()
        .find(|listed| listed.id == row.id)
        .expect("still listed");
    println!("read: {:?} {:?}", loaded.context, loaded.reasoning);
    assert!(!unread(&loaded), "its props are there to read now");
    assert!(loaded.context.is_some(), "and so is its window");
}
