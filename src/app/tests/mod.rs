//! Unit tests for [`crate::app`], split to mirror the module layout
//! (`docs/architecture/module-layout.md`).
//!
//! Every file here is a descendant of `crate::app`, so the tests keep the
//! same access to `App`'s private state that the single flat `mod tests`
//! had before the split.

// Re-exported (not just imported) so the area modules below reach the whole
// of `crate::app` — private items included — through their own `use super::*`.
pub(super) use super::*;

// ===== Ctrl+T thinking mode (docs/llm/reasoning.md) =====

use crate::llm::{ReasoningEffort, ServiceTier, SpeedState};
use crate::skills::{SkillInvocation, SkillMetadata};

mod agent;
mod archive;
mod ask;
mod background;
mod backtrack;
mod cd;
mod commands;
mod compact;
mod composer;
mod config_review;
mod context_usage;
mod discord;
mod donate;
mod drafts;
mod effort;
mod elicit;
mod export;
mod file_picker;
mod fork;
mod goal;
mod hooks_menu;
mod input_history;
mod keys;
mod login;
mod mascot;
mod mascot_motion;
mod mcp_menu;
mod mcp_prompts;
mod model_picker;
mod open_elsewhere;
mod permission;
mod persistent;
mod plugins_menu;
mod prompt_suggestion;
mod queue;
mod reasoning;
mod recap;
mod resume;
mod secrets;
mod settings;
mod skill_picker;
mod skills_menu;
mod spinner;
mod sponsor;
mod tasks;
mod theme;
mod thread_title;
mod tips;
mod tool_group;
mod tools;
mod turn;
mod types;
mod ultra;
mod usage;
mod views;
mod worktree;

pub(super) fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

/// The roles of the `Message` items in history, in order (tools/summaries
/// skipped).
pub(super) fn roles(app: &App) -> Vec<Role> {
    app.history
        .iter()
        .filter_map(|item| match item {
            HistoryItem::Message(m) => Some(m.role),
            _ => None,
        })
        .collect()
}

/// The `Message` at history index `i` (panics if it is not a message).
pub(super) fn message_at(app: &App, i: usize) -> &Message {
    match &app.history[i] {
        HistoryItem::Message(m) => m,
        _ => panic!("expected a message at history[{i}]"),
    }
}

// ===== ↑/↓ input history (shell-style recall — docs/input/input-history.md) =====

/// Submit `text` through the real Enter path so it gets recorded.
pub(super) fn submit(app: &mut App, text: &str) {
    app.input = TextArea::from_text(text);
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::Submit(text.to_string())
    );
}

/// A bare file match (no score) for the file-picker tests.
pub(super) fn fm(path: &str) -> FileMatch {
    FileMatch {
        path: path.to_string(),
        score: 0,
    }
}

/// A three-call parallel batch, as the header `name`/`args` summaries.
pub(super) fn ping_batch() -> Vec<ToolCallSummary> {
    ["ping google.com", "ping facebook.com", "ping x.com"]
        .iter()
        .map(|cmd| ToolCallSummary {
            name: "Bash".to_string(),
            args: (*cmd).to_string(),
        })
        .collect()
}

// --- tool-output view (Ctrl+O) ---

pub(super) fn ctrl(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
}

// --- message queue (docs/input/queue.md) ---

pub(super) fn alt(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::ALT)
}

/// A queued text batch with no attachments — most queue tests' shape.
pub(super) fn batch(texts: &[&str]) -> QueuedTurn {
    QueuedTurn::Messages {
        messages: texts.iter().map(|&text| text.into()).collect(),
        images: Vec::new(),
    }
}

// --- skills (docs/input/slash-skills.md, docs/input/skill-mentions.md) ---

/// A skill found on disk that the user and the model may both start.
pub(super) fn skill(name: &str, description: &str) -> SkillMetadata {
    SkillMetadata {
        name: name.to_string(),
        description: description.to_string(),
        dir: std::path::PathBuf::from("/skills").join(name),
        path: std::path::PathBuf::from("/skills")
            .join(name)
            .join(crate::skills::SKILL_FILE_NAME),
        plugin: None,
        mcp: None,
        invocation: SkillInvocation::default(),
    }
}

/// A skill marked `disable-model-invocation: true`: the user's to start.
pub(super) fn users_skill(name: &str) -> SkillMetadata {
    SkillMetadata {
        mcp: None,
        invocation: SkillInvocation {
            user: true,
            model: false,
        },
        ..skill(name, "Only when asked")
    }
}

/// A skill marked `user-invocable: false`: the model's to load.
pub(super) fn models_skill(name: &str) -> SkillMetadata {
    SkillMetadata {
        mcp: None,
        invocation: SkillInvocation {
            user: false,
            model: true,
        },
        ..skill(name, "Background knowledge")
    }
}

/// An app that knows `skills` (the boundary's `set_skills` injection).
pub(super) fn app_with_skills(skills: Vec<SkillMetadata>) -> App {
    let mut app = App::new();
    app.set_skills(skills);
    app
}

// --- slash-command palette ---

pub(super) fn type_str(app: &mut App, s: &str) {
    for c in s.chars() {
        app.on_key(key(KeyCode::Char(c)));
    }
}

// --- auto-compact + the context gauge (docs/context/compact.md) ---

pub(super) fn usage_of(total_input: u64, output: u64) -> crate::stream::TokenUsage {
    crate::stream::TokenUsage {
        input: total_input,
        output,
        cached: 0,
        cache_write: 0,
        ..crate::stream::TokenUsage::default()
    }
}

// --- timestamps (shown only in the Ctrl+O transcript; see docs/rendering/timestamps.md) ---

/// A fixed stub clock so timestamp behaviour is deterministic in tests.
pub(super) const STAMP: &str = "2026-06-09 02:32:05 PM";

// --- Ctrl+R history search: InputHistory::search / entry / resume_at
// (docs/input/history-search.md — codex's chat_composer_history search) ---

/// An InputHistory with `texts` recorded oldest → newest.
pub(super) fn history_of(texts: &[&str]) -> InputHistory {
    let mut history = InputHistory::default();
    for text in texts {
        history.record(text);
    }
    history
}

// --- Ctrl+R history search: the session over App (docs/input/history-search.md —
// codex's HistorySearchSession in chat_composer/history_search.rs) ---

/// An App with `texts` submitted (each its own finished-enough turn — the
/// submit helper records them), composer empty again.
pub(super) fn searchable_app(texts: &[&str]) -> App {
    let mut app = App::new();
    for text in texts {
        submit(&mut app, text);
    }
    app
}

/// Type `text` into the open search query through the real key path.
pub(super) fn type_query(app: &mut App, text: &str) {
    for c in text.chars() {
        app.on_key(key(KeyCode::Char(c)));
    }
}

// --- Esc-Esc backtrack: edit a previous message (docs/input/backtrack.md) ---

/// Run one full finished exchange (user → assistant → summary) so the app
/// ends idle again, exactly as a real completed turn leaves it.
pub(super) fn exchange(app: &mut App, user: &str, reply: &str) {
    app.record_user_message(user);
    app.begin_stream();
    app.push_chunk(reply);
    app.finish_stream();
    app.end_turn(1);
}

// ===== /resume session picker (docs/sessions/resume.md) =====

pub(super) fn summary(path: &str, preview: &str) -> crate::session::SessionSummary {
    crate::session::SessionSummary {
        path: PathBuf::from(path),
        updated_secs: 300,
        created_secs: 300,
        cwd: "/repo".into(),
        preview: preview.into(),
        ..crate::session::SessionSummary::default()
    }
}

/// An app with the picker open over one session per `(path, preview)`,
/// all recorded in the picker's own cwd (`/repo`).
pub(super) fn picker_app(sessions: &[(&str, &str)]) -> App {
    let mut app = App::new();
    app.open_resume_picker(
        sessions
            .iter()
            .map(|(path, preview)| summary(path, preview))
            .collect(),
        "/repo".into(),
    );
    app
}

/// Type `text` into the composer key by key.
pub(super) fn type_chars(app: &mut App, text: &str) {
    for c in text.chars() {
        app.on_key(key(KeyCode::Char(c)));
    }
}

// ===== /model picker (docs/llm/llm.md) =====

pub(super) fn model(id: &str, provider: &str, name: &str) -> ModelEntry {
    ModelEntry {
        id: id.into(),
        provider: provider.into(),
        display_name: name.into(),
        reasoning: None,
        vision: None,
        context: None,
        service_tiers: Vec::new(),
    }
}

/// An app with the model picker open (loaded) over the given models, the
/// first marked active.
pub(super) fn model_app(models: &[ModelEntry]) -> App {
    let mut app = App::new();
    let active = models.first().map(|m| m.id.clone()).unwrap_or_default();
    app.open_model_picker(active);
    app.set_models(models.to_vec());
    app
}

pub(super) fn sample_models() -> Vec<ModelEntry> {
    vec![
        model(
            "anthropic/claude-3.5-haiku",
            "openrouter",
            "Anthropic: Claude 3.5 Haiku",
        ),
        model(
            "anthropic/claude-fable-5",
            "openrouter",
            "Anthropic: Claude Fable 5",
        ),
        model(
            "moonshotai/kimi-k2.6",
            "openrouter",
            "MoonshotAI: Kimi K2.6",
        ),
    ]
}

/// The common support shape: the low/medium/high ladder, disableable.
pub(super) fn trio_support() -> ReasoningSupport {
    ReasoningSupport {
        efforts: vec![
            ReasoningEffort::Low,
            ReasoningEffort::Medium,
            ReasoningEffort::High,
        ],
        can_disable: true,
        default_effort: None,
        descriptions: None,
        can_persist: None,
        persistent_instructions: None,
        ultra_effort: None,
    }
}

pub(super) fn backtab() -> KeyEvent {
    key(KeyCode::BackTab)
}

// --- The `/login` API-key onboarding flow (docs/llm/llm.md). ---

pub(super) fn sample_choices() -> Vec<ProviderChoice> {
    vec![
        ProviderChoice {
            id: "a0_venice".into(),
            name: "Agent Zero API".into(),
            env_var: "A0_VENICE_API_KEY".into(),
            configured: false,
            description: String::new(),
            key_url: String::new(),
        },
        ProviderChoice {
            id: "openrouter".into(),
            name: "OpenRouter".into(),
            env_var: "OPENROUTER_API_KEY".into(),
            configured: true,
            description: String::new(),
            key_url: String::new(),
        },
        ProviderChoice {
            id: "together".into(),
            name: "Together AI".into(),
            env_var: "TOGETHER_API_KEY".into(),
            configured: false,
            description: String::new(),
            key_url: String::new(),
        },
    ]
}

/// The local server rows the boundary injects (`docs/providers/local-models.md`): LM
/// Studio, not yet pointed at, and Ollama, pointed at a box on the network —
/// both saving their address under a variable of their own — and a server
/// the user's own provider block fixes in place, with nothing to save.
pub(super) fn sample_locals() -> Vec<LocalChoice> {
    vec![
        LocalChoice {
            id: "lmstudio".into(),
            name: "LM Studio".into(),
            description: "Open models running in LM Studio.".into(),
            install_url: "https://lmstudio.ai/download".into(),
            configured: false,
            host_env: Some("LMSTUDIO_HOST".into()),
            host: "http://127.0.0.1:1234".into(),
            token_env: "LM_API_TOKEN".into(),
        },
        LocalChoice {
            id: "ollama".into(),
            name: "Ollama".into(),
            description: "Open models running locally.".into(),
            install_url: "https://ollama.com/download".into(),
            configured: true,
            host_env: Some("OLLAMA_HOST".into()),
            host: "gpu-box:11434".into(),
            token_env: "OLLAMA_HOST_API_KEY".into(),
        },
        LocalChoice {
            id: "vllm".into(),
            name: "vLLM".into(),
            description: String::new(),
            install_url: String::new(),
            configured: true,
            host_env: None,
            host: "http://localhost:8000/v1".into(),
            token_env: "VLLM_API_KEY".into(),
        },
    ]
}

/// Drive the flow to the local server list (the method step's third row).
pub(super) fn local_app() -> App {
    let mut app = login_app();
    app.on_key(key(KeyCode::Up)); // wraps to "Sign in with a local model"
    app.on_key(key(KeyCode::Enter));
    assert_eq!(app.key_onboarding.as_ref().unwrap().step, KeyStep::Local);
    app
}

/// Drive the flow to `id`'s server page.
pub(super) fn server_app(id: &str) -> App {
    let mut app = local_app();
    {
        let onboarding = app.key_onboarding.as_mut().unwrap();
        onboarding.selected = onboarding
            .local_matches()
            .iter()
            .position(|l| l.id == id)
            .unwrap();
    }
    app.on_key(key(KeyCode::Enter));
    assert_eq!(app.key_onboarding.as_ref().unwrap().step, KeyStep::Server);
    app
}

/// The server page's state, for the assertions.
pub(super) fn server_page(app: &App) -> &ServerPage {
    app.key_onboarding
        .as_ref()
        .and_then(|o| o.server.as_ref())
        .expect("a server page is open")
}

/// The subscription rows the boundary injects — one, GitHub Copilot.
pub(super) fn sample_subscriptions() -> Vec<SubscriptionChoice> {
    vec![SubscriptionChoice {
        id: "github_copilot".into(),
        name: "GitHub Copilot".into(),
        description: "Sign in with your GitHub account".into(),
        configured: true,
        kinds: vec![SigninKind::DeviceCode],
    }]
}

/// A subscription that offers **two** ways in — the browser (its default)
/// and a device code for a headless machine (`docs/providers/chatgpt.md`).
pub(super) fn chatgpt_subscription() -> SubscriptionChoice {
    SubscriptionChoice {
        id: "chatgpt_codex".into(),
        name: "ChatGPT Codex".into(),
        description: "Sign in with your ChatGPT Plus/Pro account".into(),
        configured: false,
        kinds: vec![SigninKind::BrowserLink, SigninKind::DeviceCode],
    }
}

/// `/login` open with GitHub Copilot *and* ChatGPT Codex on the subscription
/// list — Copilot first, so the existing walks keep their rows.
pub(super) fn login_app_with_chatgpt() -> App {
    let mut app = App::new();
    let mut subscriptions = sample_subscriptions();
    subscriptions.push(chatgpt_subscription());
    app.open_key_onboarding(
        sample_choices(),
        subscriptions,
        sample_locals(),
        "~/.alter-zero/.env",
    );
    app
}

/// Drive the flow to ChatGPT Codex's sign-in method choice.
pub(super) fn signin_method_app() -> App {
    let mut app = login_app_with_chatgpt();
    app.on_key(key(KeyCode::Enter)); // "Sign in with an account"
    app.on_key(key(KeyCode::Enter)); // ChatGPT Codex, the first by name
    assert_eq!(
        app.key_onboarding.as_ref().unwrap().step,
        KeyStep::SigninMethod
    );
    app
}

pub(super) fn login_app() -> App {
    let mut app = App::new();
    app.open_key_onboarding(
        sample_choices(),
        sample_subscriptions(),
        sample_locals(),
        "~/.alter-zero/.env",
    );
    app
}

/// Drive the flow to the API-key provider list (one step below the method).
pub(super) fn provider_app() -> App {
    let mut app = login_app();
    app.on_key(key(KeyCode::Down)); // "Sign in with an API key"
    app.on_key(key(KeyCode::Enter));
    assert_eq!(app.key_onboarding.as_ref().unwrap().step, KeyStep::Provider);
    app
}

/// Drive the flow to the GitHub Copilot device page.
pub(super) fn device_app() -> App {
    let mut app = login_app();
    app.on_key(key(KeyCode::Enter)); // "Sign in with an account"
    app.on_key(key(KeyCode::Enter)); // GitHub Copilot
    assert_eq!(app.key_onboarding.as_ref().unwrap().step, KeyStep::Device);
    app
}

/// Drive the flow to the key-entry step for the given provider id.
pub(super) fn key_app(provider_id: &str) -> App {
    let mut app = provider_app();
    let idx = sample_choices()
        .iter()
        .position(|p| p.id == provider_id)
        .unwrap();
    {
        let onboarding = app.key_onboarding.as_mut().unwrap();
        onboarding.selected = onboarding
            .matches()
            .iter()
            .position(|p| p.id == provider_id)
            .unwrap();
    }
    app.on_key(key(KeyCode::Enter));
    let onboarding = app.key_onboarding.as_ref().unwrap();
    assert_eq!(onboarding.step, KeyStep::Key);
    assert_eq!(onboarding.chosen, Some(idx));
    app
}

// --- background shells (docs/tools/background.md) ---

/// A registered running shell for the manager tests.
pub(super) fn app_with_shells(commands: &[&str]) -> App {
    let mut app = App::new();
    for (i, cmd) in commands.iter().enumerate() {
        app.bg_started(&format!("bash_{}", i + 1), cmd, None, true, None);
    }
    app
}

// ===== The Agent tool (docs/agents/agent-tool.md) =====

/// A two-agent batch announcement, the dummy demo's shape.
pub(super) fn agent_specs(background: bool) -> Vec<AgentSpec> {
    let spec = |id: &str, desc: &str, prompt: &str| AgentSpec {
        id: id.to_string(),
        description: desc.to_string(),
        agent_type: crate::agents::GENERAL_PURPOSE.to_string(),
        prompt: prompt.to_string(),
        background,
        call_id: None,
        arguments: None,
    };
    vec![
        spec(
            "a1",
            "Fetch Warsaw weather",
            "What is the weather in Warsaw?",
        ),
        spec(
            "a2",
            "Fetch Manila weather",
            "What is the weather in Manila?",
        ),
    ]
}
