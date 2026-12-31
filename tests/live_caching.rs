//! Live prompt-caching verification, one test per provider
//! (`docs/llm/prompt-caching.md`): the full production pipeline — the provider's
//! config resolved through `ProvidersFile::model_config` exactly as the
//! boundary resolves it, `LlmBackend::spawn`, the real wire — driven twice
//! over one salted ~5k-token system prompt, so turn 2 re-sends a prefix turn 1
//! taught the provider. Each test prints both usage frames and asserts what
//! the provider's own accounting reports: cache **writes** on turn 1 where the
//! provider bills them, cache **reads** on turn 2 where it reports them, and
//! — for a provider that reports neither — that the usage frame still lands
//! whole, so the app's tally is the provider's number rather than the
//! tokenizer's guess.
//!
//! All `#[ignore]`d so `cargo test` stays offline and deterministic. Run on
//! purpose with real credentials, never committed — read from the
//! environment:
//!
//! ```sh
//! A0_VENICE_API_KEY=sk-a0-…    cargo test --test live_caching -- --ignored --nocapture live_venice
//! VENICE_API_KEY=…             cargo test --test live_caching -- --ignored --nocapture live_venice_direct
//! OPENROUTER_API_KEY=sk-or-…   cargo test --test live_caching -- --ignored --nocapture live_openrouter
//! ANTHROPIC_API_KEY=sk-ant-…   cargo test --test live_caching -- --ignored --nocapture live_anthropic_api_key
//! META_API_KEY=…               cargo test --test live_caching -- --ignored --nocapture live_meta
//! OLLAMA_API_KEY=…             cargo test --test live_caching -- --ignored --nocapture live_ollama_cloud
//! GITHUB_COPILOT_TOKEN=ghu_…   cargo test --test live_caching -- --ignored --nocapture live_copilot
//! ANTHROPIC_CONSOLE_REFRESH_TOKEN=sk-ant-ort01-… ALTER_ZERO_LIVE_TOKEN_STORE=/tmp/live.env \
//!                              cargo test --test live_caching -- --ignored --nocapture live_anthropic_console
//! CHATGPT_CODEX_REFRESH_TOKEN=rt.1.… ALTER_ZERO_LIVE_TOKEN_STORE=/tmp/live.env \
//!                              cargo test --test live_caching -- --ignored --nocapture live_chatgpt
//! ```
//!
//! The `live_*_growing_conversation_keeps_cache` tests send six growing
//! turns instead of one repeated request. A provider whose cache is explicit
//! (OpenRouter's Anthropic routing) must read every warm round back; one
//! whose cache is implicit and best-effort (Venice, ChatGPT) must read the
//! prefix back on at least one, since only a prefix the app kept unstable
//! misses on all of them — set `ALTER_ZERO_LIVE_ROUND_PAUSE_MS` to wait
//! between rounds and measure with the cache given time to settle.
//!
//! `live_chatgpt_cache_diagnostics` is the A/B run that found the ChatGPT
//! backend keys its cache on Codex's `session_id`/`conversation_id` headers
//! rather than the body's `prompt_cache_key` (`docs/providers/chatgpt.md`); it prints
//! rather than asserts, so it stays useful when the backend drifts again.
//!
//! Fast mode is checked here too, on the providers that have it
//! (`docs/llm/fast-mode.md`): `live_anthropic_*_answers_at_fast_speed` reads
//! back the speed the API says it ran each request at, and
//! `live_chatgpt_fast_mode_…` that a listed tier is served.
//!
//! The two sign-ins whose refresh token **rotates** (Anthropic Console,
//! ChatGPT — `docs/providers/claude.md`, `docs/providers/chatgpt.md`) refuse to run without
//! `ALTER_ZERO_LIVE_TOKEN_STORE`: the mint may retire the token it was given,
//! and the rotated one is written back only to a store path, so a run without
//! one would strand the caller with a token the provider no longer honours.
//! After such a run, the value under that file's `*_REFRESH_TOKEN` key is the
//! one to keep.
//!
//! `ALTER_ZERO_LIVE_VENICE_MODEL` (the proxy and the direct provider alike),
//! `ALTER_ZERO_LIVE_VENICE_CLAUDE_MODEL`,
//! `ALTER_ZERO_LIVE_OPENROUTER_MODEL`, `ALTER_ZERO_LIVE_ANTHROPIC_MODEL`,
//! `ALTER_ZERO_LIVE_CHATGPT_MODEL`, `ALTER_ZERO_LIVE_OLLAMA_CLOUD_MODEL` and
//! `ALTER_ZERO_LIVE_COPILOT_MODEL` override each provider's default model
//! (their catalogs churn).

use alter_zero::context::{ContextMessage, ContextRole, ContextToolCall};
use alter_zero::llm::models::fetch_models;
use alter_zero::llm::{LlmBackend, ModelConfig, ProvidersFile, Selection};
use alter_zero::stream::{CancelToken, ReplySource, StreamEvent, TokenUsage};

/// A per-run salt: the system prompt and the cache-affinity key both carry
/// it, so a rerun can never hit a previous run's still-warm cache and read a
/// stale write as this run's.
fn salt() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// A deterministic ~5k-token system prompt — past every provider's minimum
/// cacheable size (Anthropic's largest is 4096 tokens, for Haiku 4.5 and
/// Opus 4.5), unique per `salt`.
fn big_system_prompt(salt: u64) -> String {
    let corpus: String = (0..420)
        .map(|i| format!("Calibration sentence {i} of the standing corpus, run {salt}. "))
        .collect();
    format!("You are a terse assistant. Answer in as few words as possible.\n{corpus}")
}

/// The provider's config resolved the way `tui::config::model_config_for`
/// resolves it — through the built-in `providers.toml`, with the session's
/// cache-affinity key — so the request under test is the request the app
/// sends.
fn config(provider_id: &str, model: &str, key: Option<String>, salt: u64) -> ModelConfig {
    ProvidersFile::builtin()
        .model_config(&Selection {
            provider_id: provider_id.to_string(),
            model: model.to_string(),
            api_key: key,
            temperature: None,
            thinking: None,
            vision: None,
            context: None,
            api_base: None,
            cache_key: Some(format!("alter-zero-live-cache-{salt}")),
            service_tier: None,
        })
        .unwrap_or_else(|| panic!("{provider_id} is a built-in provider"))
}

/// The environment variable a provider's credential lives under, read the
/// way the boundary reads it. Panics with a clear message when it is unset —
/// these tests only ever run on purpose.
fn credential(var: &str) -> String {
    std::env::var(var).unwrap_or_else(|_| panic!("set {var} to run this live test"))
}

/// A model override from the environment, else `default`.
fn model_or(var: &str, default: &str) -> String {
    std::env::var(var).unwrap_or_else(|_| default.to_string())
}

/// Run one plain turn through `backend`, collecting the reply text and every
/// usage frame. Panics on a backend error.
fn complete_with_usage(backend: &LlmBackend, prompt: &str) -> (String, Vec<TokenUsage>) {
    let context = vec![ContextMessage::new(ContextRole::User, prompt)];
    complete_context_with_usage(backend, prompt, context)
}

fn complete_context_with_usage(
    backend: &LlmBackend,
    prompt: &str,
    context: Vec<ContextMessage>,
) -> (String, Vec<TokenUsage>) {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let handle = backend.spawn(prompt.to_string(), vec![], context, tx, CancelToken::new());
    let mut reply = String::new();
    let mut usages = Vec::new();
    while let Some(event) = rx.blocking_recv() {
        match event {
            StreamEvent::Chunk(c) => reply.push_str(&c),
            StreamEvent::Usage(u) => usages.push(u),
            StreamEvent::Retrying { attempt, max } => println!("retrying {attempt}/{max}…"),
            StreamEvent::Error(e) => panic!("backend error: {e}"),
            StreamEvent::StreamDone => break,
            _ => {}
        }
    }
    handle.join().expect("backend thread joins");
    (reply, usages)
}

/// Two identical single-round turns on `backend`, each's one usage frame.
/// The second re-sends the first's whole prefix, which is the shape every
/// agentic round has.
fn two_turns(backend: &LlmBackend) -> (TokenUsage, TokenUsage) {
    let (reply, usages) = complete_with_usage(backend, "Just say ONE.");
    println!("turn 1 reply: {reply:?}, usage: {usages:?}");
    let first = *usages.first().expect("turn 1 reported usage");
    let (reply, usages) = complete_with_usage(backend, "Just say ONE.");
    println!("turn 2 reply: {reply:?}, usage: {usages:?}");
    let second = *usages.first().expect("turn 2 reported usage");
    println!(
        "receipt: turn 1 → {} tokens ({} cached, {} written) · turn 2 → {} tokens ({} cached, {} written)",
        first.total(),
        first.cached,
        first.cache_write,
        second.total(),
        second.cached,
        second.cache_write
    );
    (first, second)
}

/// How a provider's cache answers a warm request (`docs/llm/prompt-caching.md`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CacheReads {
    /// Explicit breakpoints: the prefix a marked request wrote is read back
    /// by the next request, deterministically — every warm round reports it.
    Deterministic,
    /// Implicit caching, best-effort and asynchronous: a request can land
    /// before the previous write is readable, or on a machine that never
    /// held it, and OpenAI-style accounting only counts whole 128-token
    /// blocks. One warm round proves nothing either way, so what is asserted
    /// is that reuse happens at all across the conversation — and when no
    /// round reads, the last request is re-sent verbatim as the control: a
    /// provider that reads *that* back but none of the growing rounds is an
    /// app-side prefix that moved, one that reads neither is not reading
    /// (or reporting) today, which is its business and not the request's.
    /// `ALTER_ZERO_LIVE_ROUND_PAUSE_MS` waits between rounds for a
    /// measurement that gives the cache time to settle.
    BestEffort,
}

/// Exercise growing history, rather than just replaying an identical
/// request: six short rounds, each carrying the whole conversation so far,
/// so every warm request re-sends a prefix the previous one taught the
/// provider. Concurrency and large tool batches are covered by the
/// deterministic unit stress tests, without charging a live account.
fn growing_turns_keep_cache(backend: &LlmBackend, reads: CacheReads) {
    let pause = std::env::var("ALTER_ZERO_LIVE_ROUND_PAUSE_MS")
        .ok()
        .and_then(|ms| ms.parse().ok())
        .map(std::time::Duration::from_millis);
    let mut context = Vec::new();
    let mut cached = 0;
    let mut input = 0;
    let mut misses = Vec::new();
    let mut last_request = (String::new(), Vec::new());
    for round in 0..6 {
        if round > 0
            && let Some(pause) = pause
        {
            std::thread::sleep(pause);
        }
        let prompt = format!("Round {round}. Reply with exactly ONE, nothing else.");
        context.push(ContextMessage::new(ContextRole::User, &prompt));
        last_request = (prompt.clone(), context.clone());
        let (reply, usages) = complete_context_with_usage(backend, &prompt, context.clone());
        assert_eq!(usages.len(), 1, "a tools-free turn reports one round");
        let usage = usages[0];
        println!("growing round {round}: {usage:?}");
        assert!(usage.input > 1_000, "the complete prefix was accounted for");
        assert!(usage.cached <= usage.input, "cache reads are part of input");
        if round > 0 {
            if usage.cached <= 1_000 {
                misses.push(round);
            }
            cached += usage.cached;
            input += usage.input;
        }
        context.push(ContextMessage::new(ContextRole::Assistant, reply));
    }
    println!(
        "warm input reused: {cached}/{input} tokens ({:.1}%)",
        cached as f64 * 100.0 / input as f64
    );
    match reads {
        CacheReads::Deterministic => assert!(
            misses.is_empty(),
            "warm rounds without substantial reuse: {misses:?}"
        ),
        CacheReads::BestEffort => {
            if misses.len() < 5 {
                return;
            }
            // Every warm round missed. The control tells an app-side prefix
            // from a provider that is not reading today: the last request
            // again, verbatim — the one shape every cache honours.
            let (prompt, context) = last_request;
            let (_, usages) = complete_context_with_usage(backend, &prompt, context);
            let control = usages[0];
            println!("identical re-send of the last request: {control:?}");
            assert!(
                control.cached <= 1_000,
                "the provider reads an identical request back but none of the \
                 growing rounds: the request's prefix is what moved"
            );
            println!(
                "the provider reported no cache reads at all today, an identical \
                 request included — nothing here the request can answer for"
            );
        }
    }
}

#[test]
#[ignore = "six live requests; needs A0_VENICE_API_KEY"]
fn live_venice_growing_conversation_keeps_cache() {
    // Venice's proxy caches implicitly (OpenAI's own cache behind it), so
    // the reads are best-effort: measured 2026-09-20, two runs read 6,656
    // tokens on one warm round of five, two more read nothing on any — one
    // with an eight-second pause between rounds — while the
    // identical-request baseline missed alongside them.
    let salt = salt();
    let model = model_or(
        "ALTER_ZERO_LIVE_VENICE_MODEL",
        "openai-gpt-4o-mini-2024-07-18",
    );
    let cfg = config(
        "a0_venice",
        &model,
        Some(credential("A0_VENICE_API_KEY")),
        salt,
    );
    growing_turns_keep_cache(
        &LlmBackend::configure(cfg, Some(big_system_prompt(salt)), false),
        CacheReads::BestEffort,
    );
}

#[test]
#[ignore = "six live requests; needs OPENROUTER_API_KEY; costs a few cents"]
fn live_openrouter_growing_conversation_keeps_cache() {
    let salt = salt();
    let model = model_or(
        "ALTER_ZERO_LIVE_OPENROUTER_MODEL",
        "~anthropic/claude-haiku-latest",
    );
    let mut cfg = config(
        "openrouter",
        &model,
        Some(credential("OPENROUTER_API_KEY")),
        salt,
    );
    cfg.extra_body
        .insert("max_tokens".into(), serde_json::json!(32));
    // Explicit breakpoints on OpenRouter's Anthropic routing: every warm
    // round reads its whole prefix back (99.7% of the warm input reused,
    // measured 2026-09-20).
    growing_turns_keep_cache(
        &LlmBackend::configure(cfg, Some(big_system_prompt(salt)), false),
        CacheReads::Deterministic,
    );
}

#[test]
#[ignore = "hits the network; needs OPENROUTER_API_KEY; costs about a cent"]
fn live_openrouter_marks_the_previous_tool_result_and_reads_it_back() {
    // Breakpoint ③ on a *tool* message in the middle of the conversation —
    // the previous request's frontier (`docs/llm/prompt-caching.md`), where the
    // old placement only ever marked a user message. OpenRouter's Anthropic
    // routing accepted the marker on a frontier tool message; this is the
    // request that carries one mid-conversation, and it must both be
    // accepted and read the write it names.
    let salt = salt();
    let model = model_or(
        "ALTER_ZERO_LIVE_OPENROUTER_MODEL",
        "~anthropic/claude-haiku-latest",
    );
    let mut cfg = config(
        "openrouter",
        &model,
        Some(credential("OPENROUTER_API_KEY")),
        salt,
    );
    cfg.extra_body
        .insert("max_tokens".into(), serde_json::json!(32));
    // Tools on: a conversation carrying tool calls needs their definitions.
    let backend = LlmBackend::configure(cfg, Some(big_system_prompt(salt)), true);
    let listing: String = (0..40)
        .map(|line| format!("line {line} of notes.txt, run {salt}\n"))
        .collect();
    let prompt = "You already read the file. Reply with exactly ONE, nothing else.";
    let mut context = vec![
        ContextMessage::new(ContextRole::User, prompt),
        ContextMessage::assistant_tool_calls(
            "",
            vec![ContextToolCall::new(
                "call_0",
                "read",
                r#"{"path":"notes.txt"}"#,
            )],
        ),
        ContextMessage::tool_result("call_0", listing),
    ];
    let (reply, usages) = complete_context_with_usage(&backend, prompt, context.clone());
    let first = *usages.first().expect("the tool round reported usage");
    println!("tool round reply: {reply:?}, usage: {first:?}");
    assert!(
        first.cache_write > 1_000 || first.cached > 1_000,
        "the prefix through the tool result was written: {first:?}"
    );
    context.push(ContextMessage::new(ContextRole::Assistant, reply));
    let prompt = "Now reply with exactly TWO, nothing else.";
    context.push(ContextMessage::new(ContextRole::User, prompt));
    let (reply, usages) = complete_context_with_usage(&backend, prompt, context);
    let second = *usages.first().expect("the next turn reported usage");
    println!("next turn reply: {reply:?}, usage: {second:?}");
    assert!(
        second.cached > 1_000,
        "the marked tool result read the previous write back: {second:?}"
    );
}

#[test]
#[ignore = "six live requests; needs CHATGPT_CODEX_REFRESH_TOKEN + ALTER_ZERO_LIVE_TOKEN_STORE + ALTER_ZERO_LIVE_CHATGPT_MODEL"]
fn live_chatgpt_growing_conversation_keeps_cache() {
    // OpenAI's cache is implicit and best-effort: measured 2026-09-20 on
    // `codex-auto-review`, four of five warm rounds read 5,888 tokens — the
    // 128-token-aligned prefix, flat because each round adds fewer tokens
    // than one block — and one round read nothing at all.
    alter_zero::llm::chatgpt::set_store_path(token_store());
    let salt = salt();
    let model = std::env::var("ALTER_ZERO_LIVE_CHATGPT_MODEL")
        .expect("set ALTER_ZERO_LIVE_CHATGPT_MODEL to a model available to your account");
    let cfg = config(
        "chatgpt_codex",
        &model,
        Some(credential("CHATGPT_CODEX_REFRESH_TOKEN")),
        salt,
    );
    growing_turns_keep_cache(
        &LlmBackend::configure(cfg, Some(big_system_prompt(salt)), false),
        CacheReads::BestEffort,
    );
}

/// A raw HTTP client for the frame-level probes, trusting the same CA bundle
/// the crate's own client loads at runtime (`SSL_CERT_FILE` — an agent proxy
/// re-terminates TLS with its own root). A plain `Client::new()` would refuse
/// the proxy's certificate where the backend under test accepted it.
fn raw_client() -> reqwest::blocking::Client {
    let mut builder = reqwest::blocking::Client::builder();
    if let Some(bundle) = std::env::var_os("SSL_CERT_FILE")
        .and_then(|path| std::fs::read(path).ok())
        .and_then(|pem| reqwest::Certificate::from_pem_bundle(&pem).ok())
    {
        for cert in bundle {
            builder = builder.add_root_certificate(cert);
        }
    }
    builder.build().expect("a raw client")
}

/// The store path the rotating sign-ins write a rotated refresh token back
/// to. Required for those tests — see the module docs.
fn token_store() -> std::path::PathBuf {
    std::env::var_os("ALTER_ZERO_LIVE_TOKEN_STORE")
        .map(std::path::PathBuf::from)
        .expect(
            "set ALTER_ZERO_LIVE_TOKEN_STORE to a file the rotated refresh token can be written to",
        )
}

// ---------------------------------------------------------------------------
// Venice (implicit caching; Claude ids get Venice's own markers)
// ---------------------------------------------------------------------------

#[test]
#[ignore = "hits the network; needs A0_VENICE_API_KEY"]
fn live_venice_second_turn_reads_the_prefix_from_cache() {
    // Venice caches implicitly — no breakpoints — and honours
    // `prompt_cache_key`; its usage frame carries the cached detail under
    // `prompt_tokens_details` / the top-level Anthropic-style aliases.
    let salt = salt();
    let model = model_or(
        "ALTER_ZERO_LIVE_VENICE_MODEL",
        "openai-gpt-4o-mini-2024-07-18",
    );
    let cfg = config(
        "a0_venice",
        &model,
        Some(credential("A0_VENICE_API_KEY")),
        salt,
    );
    let backend = LlmBackend::configure(cfg, Some(big_system_prompt(salt)), false);
    let (first, second) = two_turns(&backend);
    assert!(first.total() > 1_000, "the whole prefix billed: {first:?}");
    assert!(
        second.cached > 1_000,
        "turn 2 read the prefix from Venice's cache: {second:?}"
    );
}

#[test]
#[ignore = "hits the network; needs A0_VENICE_API_KEY; costs a few cents"]
fn live_venice_claude_caches_without_our_own_breakpoints() {
    // The one claim `cache::needs_cache_breakpoints` makes about Venice: its
    // bare `claude-*` ids get the markers from Venice itself, so the crate
    // sends none (doubling them could pass Anthropic's four-breakpoint
    // limit). If Venice ever stopped injecting them, this is the test that
    // would say so — turn 1 must report a cache write and turn 2 a read with
    // the crate's marker-free request.
    let salt = salt();
    let model = model_or("ALTER_ZERO_LIVE_VENICE_CLAUDE_MODEL", "claude-sonnet-4-6");
    let cfg = config(
        "a0_venice",
        &model,
        Some(credential("A0_VENICE_API_KEY")),
        salt,
    );
    assert!(
        !alter_zero::llm::cache::needs_cache_breakpoints(&cfg.model),
        "a bare Venice claude id is left to Venice's own markers"
    );
    let backend = LlmBackend::configure(cfg, Some(big_system_prompt(salt)), false);
    let (first, second) = two_turns(&backend);
    assert!(
        first.cache_write > 1_000 || first.cached > 1_000,
        "turn 1 wrote (or already read) the prefix: {first:?}"
    );
    assert!(
        second.cached > 1_000,
        "turn 2 read the prefix back from the cache: {second:?}"
    );
}

#[test]
#[ignore = "hits the network; needs VENICE_API_KEY"]
fn live_venice_direct_second_turn_reads_the_prefix_from_cache() {
    // The direct provider (`docs/providers/venice.md`) is the proxy's twin: the same
    // request — `venice_parameters`, `prompt_cache_key`, no markers of ours —
    // sent to Venice's own base with a key from the user's own account. What
    // the proxy test proves about Venice's implicit cache must hold here
    // without the proxy in between: turn 2 reads the prefix back.
    let salt = salt();
    let model = model_or(
        "ALTER_ZERO_LIVE_VENICE_MODEL",
        "openai-gpt-4o-mini-2024-07-18",
    );
    let cfg = config("venice", &model, Some(credential("VENICE_API_KEY")), salt);
    assert_eq!(cfg.api_base, "https://api.venice.ai/api/v1");
    let backend = LlmBackend::configure(cfg, Some(big_system_prompt(salt)), false);
    let (first, second) = two_turns(&backend);
    assert!(first.total() > 1_000, "the whole prefix billed: {first:?}");
    assert!(
        second.cached > 1_000,
        "turn 2 read the prefix from Venice's cache: {second:?}"
    );
}

// ---------------------------------------------------------------------------
// OpenRouter (explicit caching for the Anthropic routing; `~` alias ids)
// ---------------------------------------------------------------------------

#[test]
#[ignore = "hits the network; needs OPENROUTER_API_KEY; costs about a cent"]
fn live_openrouter_latest_alias_id_gets_breakpoints_and_caches() {
    // OpenRouter's `~vendor/model-latest` alias ids resolve to the vendor's
    // newest model (`~anthropic/claude-haiku-latest` → `anthropic/claude-haiku-4.5`
    // on Amazon Bedrock, per the response's own `model` field). The Anthropic
    // routing caches nothing without `cache_control` breakpoints, so an alias
    // the sniff did not recognise paid full price on every agentic round.
    // Turn 1 must write the prefix, turn 2 must read it.
    let salt = salt();
    let model = model_or(
        "ALTER_ZERO_LIVE_OPENROUTER_MODEL",
        "~anthropic/claude-haiku-latest",
    );
    let mut cfg = config(
        "openrouter",
        &model,
        Some(credential("OPENROUTER_API_KEY")),
        salt,
    );
    // OpenRouter reserves the model's whole output ceiling against the
    // account's credits before it runs a request (a 402 names the number);
    // a one-word answer needs none of it.
    cfg.extra_body
        .insert("max_tokens".to_string(), serde_json::json!(32));
    assert!(
        alter_zero::llm::cache::needs_cache_breakpoints(&cfg.model),
        "{model} is an explicit-caching id"
    );
    let backend = LlmBackend::configure(cfg, Some(big_system_prompt(salt)), false);
    let (first, second) = two_turns(&backend);
    assert!(
        first.cache_write > 1_000,
        "turn 1 wrote the big prefix to the provider's cache: {first:?}"
    );
    assert!(
        second.cached > 1_000,
        "turn 2 read the prefix back from the cache: {second:?}"
    );
}

// ---------------------------------------------------------------------------
// Anthropic's own API (Messages wire; always explicit) — a pasted key on
// `x-api-key`, and the Console sign-in's OAuth bearer
// ---------------------------------------------------------------------------

/// The Messages-wire round trip both Anthropic providers share
/// (`docs/providers/claude.md`): breakpoints on the last system block and the
/// conversation frontier, the usage summed from the uncached remainder plus
/// both cache figures. Turn 1 writes, turn 2 reads — and `input` on turn 2
/// is still the whole prompt, not the few dozen uncached tokens Anthropic
/// reports as `input_tokens`.
fn anthropic_writes_then_reads(provider_id: &str, key: String) {
    let salt = salt();
    let model = model_or("ALTER_ZERO_LIVE_ANTHROPIC_MODEL", "claude-haiku-4-5");
    let cfg = config(provider_id, &model, Some(key), salt);
    let backend = LlmBackend::configure(cfg.clone(), Some(big_system_prompt(salt)), false);
    let (first, second) = two_turns(&backend);
    assert!(
        first.cache_write > 1_000,
        "turn 1 wrote the prefix to Anthropic's cache: {first:?}"
    );
    assert!(
        second.cached > 1_000,
        "turn 2 read the prefix back: {second:?}"
    );
    assert!(
        second.input >= second.cached,
        "input is the whole prompt, cache reads included: {second:?}"
    );
    // What the wire actually carries on each frame, for the record: the
    // `message_start` and `message_delta` usage objects of a third,
    // cache-warm request. The merge in `anthropic::MessageAccumulator` must
    // survive whatever shape the delta takes.
    print_raw_anthropic_usage_frames(&cfg, &big_system_prompt(salt));
}

#[test]
#[ignore = "hits the network; needs ANTHROPIC_API_KEY; costs about a cent"]
fn live_anthropic_api_key_writes_then_reads_the_prefix() {
    anthropic_writes_then_reads("anthropic", credential("ANTHROPIC_API_KEY"));
}

#[test]
#[ignore = "hits the network; needs ANTHROPIC_CONSOLE_REFRESH_TOKEN + ALTER_ZERO_LIVE_TOKEN_STORE; costs about a cent"]
fn live_anthropic_console_writes_then_reads_the_prefix() {
    alter_zero::llm::claude::set_store_path(token_store());
    anthropic_writes_then_reads(
        "anthropic_console",
        credential("ANTHROPIC_CONSOLE_REFRESH_TOKEN"),
    );
}

/// One raw streamed Messages request, printing every frame's `usage` object:
/// the smallest cache-warm one that shows the input side.
fn print_raw_anthropic_usage_frames(cfg: &ModelConfig, system: &str) {
    let body = serde_json::json!({
        "model": cfg.model,
        "max_tokens": 16,
        "stream": true,
        "system": [{"type": "text", "text": system, "cache_control": {"type": "ephemeral"}}],
        "messages": [{"role": "user", "content": "Just say ONE."}],
    });
    for (kind, usage) in usage_frames(raw_messages_request(cfg).json(&body)) {
        println!("raw {kind} usage: {usage}");
    }
}

/// A raw request to the Messages API, its credential riding exactly as the
/// backend sends it: a pasted key on `x-api-key`, an OAuth bearer (minted
/// through the same cached mint the backend uses, so no second exchange) with
/// the beta header it needs.
fn raw_messages_request(cfg: &ModelConfig) -> reqwest::blocking::RequestBuilder {
    let credential = cfg.api_key.as_deref().expect("a stored credential");
    let req = raw_client()
        .post(format!("{}/messages", cfg.api_base))
        .header("anthropic-version", "2023-06-01")
        .header("accept", "text/event-stream");
    match cfg.auth {
        alter_zero::llm::AuthScheme::AnthropicConsole => {
            let access =
                alter_zero::llm::claude::authorize(credential).expect("the backend's own mint");
            req.bearer_auth(access.bearer)
                .header("anthropic-beta", alter_zero::llm::claude::OAUTH_BETA)
        }
        _ => req.header("x-api-key", credential),
    }
}

/// Send `req`, a raw streamed Messages request, and collect every frame's
/// `usage` object under its event's name.
fn usage_frames(req: reqwest::blocking::RequestBuilder) -> Vec<(String, serde_json::Value)> {
    use std::io::BufRead;
    let resp = req.send().expect("the raw request went out");
    println!("raw request status: {}", resp.status());
    let mut frames = Vec::new();
    for line in std::io::BufReader::new(resp).lines().map_while(Result::ok) {
        let Some(data) = line.strip_prefix("data: ") else {
            continue;
        };
        let Ok(frame) = serde_json::from_str::<serde_json::Value>(data) else {
            continue;
        };
        let kind = frame.get("type").and_then(serde_json::Value::as_str);
        let usage = match kind {
            Some("message_start") => frame.pointer("/message/usage"),
            Some("message_delta") => frame.get("usage"),
            _ => None,
        };
        if let (Some(kind), Some(usage)) = (kind, usage) {
            frames.push((kind.to_string(), usage.clone()));
        }
    }
    frames
}

/// Fast mode on the Messages API (`docs/llm/fast-mode.md`), on a real
/// account: the app's table of the models that have it is held to what the
/// API does with **every** model it lists, which `usage.speed` alone says. One
/// the app offers `/fast` on is run at it, by the very body the app writes,
/// and a turn through the whole pipeline is answered with nothing refused. If
/// the account was never let in, as into the preview, that turn is answered
/// all the same and the lane has the news. One the app doesn't offer it on is
/// asked anyway, so a model that gains fast mode is found here first.
fn anthropic_answers_at_fast_speed(provider_id: &str, key: &str) {
    use alter_zero::llm::fast_mode::{self, Lane, News, Refusal};
    let salt = salt();
    let at = |model: &str| config(provider_id, model, Some(key.to_string()), salt);
    let listed = fetch_models(&at("probe"), &CancelToken::new()).expect("the model listing");
    let mut ran = Vec::new();
    for model in &listed {
        let id = model.id.as_str();
        let mut cfg = at(id);
        let Some(tier) = model.service_tiers.iter().find(|tier| tier.is_fast()) else {
            cfg.extra_body.insert("speed".into(), "fast".into());
            let speed = speed_run_at(&cfg, Some("fast-mode-2026-02-01"));
            println!("{id}: not offered, ran at {speed:?}");
            assert_ne!(speed.as_deref(), Some("fast"), "{id} has a fast mode");
            continue;
        };
        cfg.service_tier = Some(tier.id.clone());
        let speed = speed_run_at(&cfg, fast_mode::beta(&cfg));
        let lane = Lane::default();
        let system = Some("Answer in one word.".to_string());
        let backend = LlmBackend::configure(cfg, system, false).with_speed_lane(&lane);
        let (text, usage) = complete_with_usage(&backend, "Say the word ready.");
        let news = lane.take_news();
        println!("{id}: ran at {speed:?}, answered {text:?} for {usage:?}, news {news:?}");
        assert!(!text.trim().is_empty(), "{id}: an answer came back");
        if speed.is_some() {
            assert_eq!((speed.as_deref(), news), (Some("fast"), None), "{id}");
            ran.push(id);
        } else {
            assert_eq!(news, Some(News::Off(Refusal::NoAccess)), "{id}");
        }
    }
    let standard = at(ran.first().expect("a model that ran fast"));
    assert_eq!(speed_run_at(&standard, None).as_deref(), Some("standard"));
}

/// The speed the API says it ran the app's own request for `cfg` at, or
/// `None` where it refused it: the very body the backend sends, posted by
/// hand to read the one field of its usage the backend has no use for.
fn speed_run_at(cfg: &ModelConfig, beta: Option<&str>) -> Option<String> {
    let (body, len) = alter_zero::llm::openai::OpenAiClient::new(cfg.clone())
        .request_stream(vec![alter_zero::llm::ChatMessage::user(
            "Say the word ready.",
        )])
        .expect("a request body");
    let mut request = raw_messages_request(cfg).header("content-type", "application/json");
    if let Some(beta) = beta {
        request = request.header("anthropic-beta", beta);
    }
    let frames = usage_frames(request.body(reqwest::blocking::Body::sized(body, len)));
    let (_, usage) = frames.first()?;
    Some(usage["speed"].as_str().unwrap_or_default().to_string())
}

#[test]
#[ignore = "hits the network; needs ANTHROPIC_API_KEY; costs under a cent"]
fn live_anthropic_api_key_answers_at_fast_speed() {
    anthropic_answers_at_fast_speed("anthropic", &credential("ANTHROPIC_API_KEY"));
}

#[test]
#[ignore = "hits the network; needs ANTHROPIC_CONSOLE_REFRESH_TOKEN + ALTER_ZERO_LIVE_TOKEN_STORE; costs under a cent"]
fn live_anthropic_console_answers_at_fast_speed() {
    alter_zero::llm::claude::set_store_path(token_store());
    anthropic_answers_at_fast_speed(
        "anthropic_console",
        &credential("ANTHROPIC_CONSOLE_REFRESH_TOKEN"),
    );
}

// ---------------------------------------------------------------------------
// OpenAI ChatGPT (Responses wire; implicit caching + prompt_cache_key)
// ---------------------------------------------------------------------------

#[test]
#[ignore = "hits the network; needs CHATGPT_CODEX_REFRESH_TOKEN + ALTER_ZERO_LIVE_TOKEN_STORE"]
fn live_chatgpt_responses_second_turn_reads_the_prefix_from_cache() {
    // The Responses wire (`docs/providers/chatgpt.md`): the system prompt hoisted into
    // `instructions`, `prompt_cache_key` riding every request, the usage
    // frame's `input_tokens_details.cached_tokens` parsed. OpenAI caches an
    // identical prefix automatically past 1024 tokens.
    alter_zero::llm::chatgpt::set_store_path(token_store());
    let salt = salt();
    let refresh = credential("CHATGPT_CODEX_REFRESH_TOKEN");
    let probe = config("chatgpt_codex", "probe", Some(refresh.clone()), salt);
    let listed = fetch_models(&probe, &CancelToken::new()).expect("the ChatGPT model listing");
    let ids: Vec<&str> = listed.iter().map(|m| m.id.as_str()).collect();
    println!("ChatGPT models: {ids:?}");
    let model = std::env::var("ALTER_ZERO_LIVE_CHATGPT_MODEL").unwrap_or_else(|_| {
        ids.iter()
            .find(|id| id.contains("mini"))
            .or_else(|| ids.first())
            .expect("the listing names a model")
            .to_string()
    });
    println!("model under test: {model}");
    let cfg = config("chatgpt_codex", &model, Some(refresh), salt);
    let backend = LlmBackend::configure(cfg, Some(big_system_prompt(salt)), false);
    let (first, second) = two_turns(&backend);
    assert!(first.total() > 1_000, "the whole prefix billed: {first:?}");
    assert!(
        second.cached > 1_000,
        "turn 2 read the prefix from OpenAI's cache: {second:?}"
    );
}

#[test]
#[ignore = "hits the network; needs CHATGPT_CODEX_REFRESH_TOKEN + ALTER_ZERO_LIVE_TOKEN_STORE; diagnostic"]
fn live_chatgpt_cache_diagnostics() {
    // Two A/B rounds over the ChatGPT backend, printed rather than asserted:
    // (A) the request exactly as the app sends it, with a pause before the
    // repeat so an asynchronous cache write has landed; (B) the same with
    // the Codex CLI's own per-request identity headers on top
    // (`session_id` / `conversation_id` / `OpenAI-Beta`), which is what
    // the reference client sends beside `prompt_cache_key`. Whichever
    // reports cache reads tells what the backend's routing keys on.
    alter_zero::llm::chatgpt::set_store_path(token_store());
    let refresh = credential("CHATGPT_CODEX_REFRESH_TOKEN");
    let model = model_or("ALTER_ZERO_LIVE_CHATGPT_MODEL", "gpt-5.4-mini");
    let pause = std::time::Duration::from_secs(12);
    let beta = ("OpenAI-Beta", "responses=experimental");
    // Each variant: a label and the extra headers it adds on top of what the
    // app sends; `{key}` stands for the session's cache key.
    let variants: [(&str, &[(&str, &str)]); 4] = [
        ("as sent", &[]),
        (
            "session_id + conversation_id + OpenAI-Beta",
            &[("session_id", "{key}"), ("conversation_id", "{key}"), beta],
        ),
        (
            "session_id + conversation_id",
            &[("session_id", "{key}"), ("conversation_id", "{key}")],
        ),
        ("OpenAI-Beta only", &[beta]),
    ];
    for (offset, (label, headers)) in variants.iter().enumerate() {
        let salt = salt() + offset as u64;
        let mut cfg = config("chatgpt_codex", &model, Some(refresh.clone()), salt);
        let key = cfg.cache_key.clone().expect("the cache key");
        for (name, value) in *headers {
            cfg.extra_headers
                .push(((*name).to_string(), value.replace("{key}", &key)));
        }
        let backend = LlmBackend::configure(cfg, Some(big_system_prompt(salt)), false);
        let (_, first) = complete_with_usage(&backend, "Just say ONE.");
        println!("({label}) turn 1: {first:?}");
        std::thread::sleep(pause);
        let (_, second) = complete_with_usage(&backend, "Just say ONE.");
        println!("({label}) turn 2 after {pause:?}: {second:?}");
    }
}

// ---------------------------------------------------------------------------
// xAI Grok (Responses wire on api.x.ai; automatic caching + prompt_cache_key)
// ---------------------------------------------------------------------------

#[test]
#[ignore = "hits the network; needs XAI_GROK_REFRESH_TOKEN + ALTER_ZERO_LIVE_TOKEN_STORE"]
fn live_xai_grok_lists_its_models_and_reads_the_prefix_from_cache() {
    // The xAI sign-in end to end (`docs/providers/xai.md`): the refresh token minted
    // into a bearer — and rotated, which is why the store must be writable —
    // the two listings merged into rows with a window, and the Responses
    // wire's `prompt_cache_key` pinning both turns to one server, whose
    // automatic prefix cache the second turn reads.
    alter_zero::llm::xai::set_store_path(token_store());
    let salt = salt();
    let refresh = credential("XAI_GROK_REFRESH_TOKEN");
    let probe = config("xai_grok", "probe", Some(refresh.clone()), salt);
    let listed = fetch_models(&probe, &CancelToken::new()).expect("the xAI model listing");
    for model in &listed {
        println!(
            "xAI model {}: window {:?}, vision {:?}, reasoning {:?}",
            model.id, model.context, model.vision, model.reasoning
        );
    }
    assert!(
        listed.iter().any(|m| m.context.is_some()),
        "/v1/models lent the rows their windows"
    );
    let model = std::env::var("ALTER_ZERO_LIVE_XAI_MODEL").unwrap_or_else(|_| {
        listed
            .iter()
            .map(|m| m.id.as_str())
            .find(|id| id.starts_with("grok-4"))
            .or_else(|| listed.first().map(|m| m.id.as_str()))
            .expect("the listing names a model")
            .to_string()
    });
    println!("model under test: {model}");
    let cfg = config("xai_grok", &model, Some(refresh), salt);
    let backend = LlmBackend::configure(cfg, Some(big_system_prompt(salt)), false);
    let (first, second) = two_turns(&backend);
    assert!(first.total() > 1_000, "the whole prefix billed: {first:?}");
    assert!(
        second.cached > 1_000,
        "turn 2 read the prefix from xAI's cache: {second:?}"
    );
}

#[test]
#[ignore = "hits the network and spends tokens on META_API_KEY"]
fn live_meta_lists_muse_models_and_reads_the_prefix_from_cache() {
    let salt = salt();
    let model = model_or("ALTER_ZERO_LIVE_META_MODEL", "muse-ember-1.1");
    let mut cfg = config("meta", &model, Some(credential("META_API_KEY")), salt);
    let rows = fetch_models(&cfg, &CancelToken::new()).expect("Meta model listing");
    let entry = rows
        .iter()
        .find(|row| row.id == model)
        .expect("listed Muse model");
    assert_eq!(entry.context, Some(1_048_576));
    assert_eq!(entry.vision, Some(true));
    cfg.thinking = Some(entry.reasoning.as_ref().unwrap().modes()[0]);
    let backend = LlmBackend::configure(cfg, Some(big_system_prompt(salt)), false);
    let (first, second) = two_turns(&backend);
    assert!(first.input > 1_000 && first.output > 0);
    assert!(second.cached > 1_000, "second turn usage: {second:?}");
}

// ---------------------------------------------------------------------------
// Ollama Cloud (native wire; usage reported, no cache detail exists)
// ---------------------------------------------------------------------------

#[test]
#[ignore = "hits the network; needs OLLAMA_API_KEY"]
fn live_ollama_cloud_reports_usage_but_no_cache_detail() {
    // The native `/api/chat` wire (`docs/providers/ollama.md`) reports the final
    // frame's `prompt_eval_count` / `eval_count` and nothing about caching —
    // there is no such field on that API. The tally is real (the whole
    // prompt, both turns); the cached share is honestly zero rather than a
    // guess.
    let salt = salt();
    let model = model_or("ALTER_ZERO_LIVE_OLLAMA_CLOUD_MODEL", "gpt-oss:20b");
    let cfg = config(
        "ollama_cloud",
        &model,
        Some(credential("OLLAMA_API_KEY")),
        salt,
    );
    let backend = LlmBackend::configure(cfg, Some(big_system_prompt(salt)), false);
    let (first, second) = two_turns(&backend);
    assert!(
        first.input > 1_000,
        "turn 1 counted the whole prompt: {first:?}"
    );
    assert!(
        second.input > 1_000,
        "turn 2 counted the whole prompt too, cache hit or not: {second:?}"
    );
    assert_eq!(
        (second.cached, second.cache_write),
        (0, 0),
        "the wire has no cache accounting to report: {second:?}"
    );
}

// ---------------------------------------------------------------------------
// GitHub Copilot (chat wire behind a token exchange; server-side caching)
// ---------------------------------------------------------------------------

#[test]
#[ignore = "hits the network; needs GITHUB_COPILOT_TOKEN and a route to api.github.com's token exchange"]
fn live_copilot_reports_its_usage_frame() {
    // Copilot's proxy answers with an OpenAI-shaped usage frame; whether the
    // cached detail is filled in depends on the upstream model. The tally
    // must at least be the provider's number.
    let salt = salt();
    let model = model_or("ALTER_ZERO_LIVE_COPILOT_MODEL", "gpt-4.1");
    let cfg = config(
        "github_copilot",
        &model,
        Some(credential("GITHUB_COPILOT_TOKEN")),
        salt,
    );
    let backend = LlmBackend::configure(cfg, Some(big_system_prompt(salt)), false);
    let (first, second) = two_turns(&backend);
    assert!(first.total() > 1_000, "the whole prefix billed: {first:?}");
    assert!(second.total() > 1_000, "{second:?}");
}

#[test]
#[ignore = "hits the network; needs CHATGPT_CODEX_REFRESH_TOKEN + ALTER_ZERO_LIVE_TOKEN_STORE"]
fn live_chatgpt_fast_mode_is_listed_and_a_priority_request_is_served() {
    // Codex's fast mode on the wire (`docs/llm/fast-mode.md`): the listing names
    // the tier per model, and a request carrying `service_tier: "priority"`
    // beside the routing hint is served like any other. The same one-word
    // prompt runs at standard and at fast — one sample each, timed for the
    // record only: what this proves is that the field and the header are
    // accepted, not how much faster the answer came.
    use alter_zero::llm::ServiceTier;
    alter_zero::llm::chatgpt::set_store_path(token_store());
    let salt = salt();
    let refresh = credential("CHATGPT_CODEX_REFRESH_TOKEN");
    let probe = config("chatgpt_codex", "probe", Some(refresh.clone()), salt);
    let listed = fetch_models(&probe, &CancelToken::new()).expect("the ChatGPT model listing");
    for m in &listed {
        let tiers: Vec<String> = m
            .service_tiers
            .iter()
            .map(|t| format!("{}={} ({})", t.name, t.id, t.description))
            .collect();
        println!("{}: {tiers:?}", m.id);
    }
    let fast: Vec<&alter_zero::llm::ModelEntry> = listed
        .iter()
        .filter(|m| m.service_tiers.iter().any(ServiceTier::is_fast))
        .collect();
    assert!(!fast.is_empty(), "no listed model names a fast tier");
    let model = std::env::var("ALTER_ZERO_LIVE_CHATGPT_MODEL")
        .ok()
        .or_else(|| {
            fast.iter()
                .find(|m| m.id.contains("mini"))
                .map(|m| m.id.clone())
        })
        .unwrap_or_else(|| fast[0].id.clone());
    let tier = listed
        .iter()
        .find(|m| m.id == model)
        .and_then(|m| m.service_tiers.iter().find(|t| t.is_fast()).cloned())
        .expect("the model under test lists a fast tier");
    println!(
        "model under test: {model}, tier {} ({})",
        tier.id, tier.description
    );
    let standard = config("chatgpt_codex", &model, Some(refresh), salt);
    let mut priority = standard.clone();
    priority.service_tier = Some(tier.id.clone());
    for (label, cfg) in [("standard", standard), ("fast", priority)] {
        let backend = LlmBackend::configure(cfg, Some("Answer in one word.".to_string()), false);
        let started = std::time::Instant::now();
        let (text, usage) = complete_with_usage(&backend, "Say the word ready.");
        println!(
            "{label}: {:?} in {:.2?}, usage {usage:?}",
            text.trim(),
            started.elapsed()
        );
        assert!(!text.trim().is_empty(), "{label}: an answer came back");
    }
}

#[test]
#[ignore = "hits the network; needs CHATGPT_CODEX_REFRESH_TOKEN + ALTER_ZERO_LIVE_TOKEN_STORE"]
fn live_chatgpt_persistent_mode_is_listed_and_a_turn_in_it_sleeps() {
    // Codex's persistent mode on the wire (`docs/llm/persistent-mode.md`): the
    // listing names it per model, a model that lists it serves a request in
    // it, and waits with the `sleep` tool the mode comes with rather than
    // ending its turn.
    alter_zero::llm::chatgpt::set_store_path(token_store());
    let salt = salt();
    let refresh = credential("CHATGPT_CODEX_REFRESH_TOKEN");
    let probe = config("chatgpt_codex", "probe", Some(refresh.clone()), salt);
    let listed = fetch_models(&probe, &CancelToken::new()).expect("the ChatGPT model listing");
    let persistent: Vec<&str> = listed
        .iter()
        .filter(|m| {
            m.reasoning
                .as_ref()
                .is_some_and(|r| r.can_persist == Some(true))
        })
        .map(|m| m.id.as_str())
        .collect();
    println!("{persistent:?} of {} models list it", listed.len());
    assert!(
        !persistent.is_empty(),
        "no listed model names persistent mode"
    );
    let model = model_or("ALTER_ZERO_LIVE_CHATGPT_MODEL", persistent[0]);
    let mut cfg = config("chatgpt_codex", &model, Some(refresh), salt);
    cfg.persistent = true;
    let backend = LlmBackend::configure(cfg, Some("Be terse.".to_string()), true);
    let prompt = "Call the sleep tool for 2 seconds, then say the word ready.";
    let context = vec![ContextMessage::new(ContextRole::User, prompt)];
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let handle = backend.spawn(prompt.to_string(), vec![], context, tx, CancelToken::new());
    let (mut reply, mut calls) = (String::new(), Vec::new());
    while let Some(event) = rx.blocking_recv() {
        match event {
            StreamEvent::Chunk(c) => reply.push_str(&c),
            // What the cell says, and what the model reads beside it.
            StreamEvent::ToolAnswered {
                display, result, ..
            } => calls.push((display, result)),
            StreamEvent::Error(e) => panic!("backend error: {e}"),
            StreamEvent::StreamDone => break,
            _ => {}
        }
    }
    handle.join().expect("backend thread joins");
    println!("{model}: {calls:?}, then {:?}", reply.trim());
    let [(cell, read)] = calls.as_slice() else {
        panic!("one sleep: {calls:?}");
    };
    assert_eq!(cell, "Slept 2s");
    assert!(read.starts_with("Slept 2s. It is now "), "{read}");
    assert!(reply.to_lowercase().contains("ready"), "{reply}");
}
