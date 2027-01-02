//! The reply backend and everything that selects it (`docs/llm/llm.md`).
//!
//! [`ModelSession`] owns the answer to "who replies, and how": the provider
//! table, the resolved key, the active model, its reasoning mode
//! (`docs/llm/reasoning.md`), its image support and context window
//! (`docs/tools/tools.md`, `docs/context/compact.md`) — plus the `Box<dyn ReplySource>` all
//! of that resolves to. It exists because those knobs move **together**:
//! `/model`, `/login`, Ctrl+T and the startup capability probe each rebuild
//! the backend from the same set, and a rebuild that forgot part of it used to
//! silently drop the `agent` tool and stop asking permission for the rest of
//! the session.
//!
//! Two rules hold here:
//!
//! - **Every rebuild goes through [`ModelSession::rebuild`]**, which re-attaches
//!   the whole shared set (background registry, subagent registry, permission
//!   gate) — the reason those handles are *owned* here as clones rather than
//!   passed in per call.
//! - **The environment wins, and never sticks.** An `ALTER_ZERO_PROVIDER` /
//!   `ALTER_ZERO_MODEL` selection is used but never written back to
//!   `config.json`, so persisting its reasoning state can't hijack the saved
//!   default (see [`ModelSession::persist`]).
//! - **The selection is the working directory's.** `config.json` keeps one
//!   entry per cwd (`docs/config/per-directory-state.md`): a `/model` switch here
//!   is this directory's from now on, and a directory launched in for the
//!   first time takes the last selection made anywhere and pins it as its own
//!   at startup — so a switch elsewhere never moves it afterwards.
//! - **…and then the session's own.** The directory's entry is what a *new*
//!   session starts on; the conversation's rollout records the model it
//!   actually runs ([`ModelSession::session_selection`]), and a resume
//!   brings that back through [`ModelSession::restore`] without writing
//!   `config.json` (`docs/sessions/session-model.md`) — so two instances in one
//!   directory each keep their own model.
//!
//! The dummy backend is the fallback throughout, so the app always runs
//! offline. Removing the active credential restores the same offline
//! backend (docs/providers/logout.md).

use std::path::Path;
use std::time::{Duration, Instant};

use alter_zero::agents::AgentRegistry;
use alter_zero::app::{
    LocalChoice, LogoutChoice, ProviderChoice, ProviderLoad, ServerTest, SubscriptionChoice,
    ThinkingState, ToastKind, UsageTarget,
};
use alter_zero::background::BackgroundRegistry;
use alter_zero::llm::classifier::ClassifierLog;
use alter_zero::llm::config::Provider;
use alter_zero::llm::fast_mode::{self, Lane, News};
use alter_zero::llm::model_cache::{CachedListing, FetchLedger, FetchPlan, Freshness};
use alter_zero::llm::tool_search::ToolSearchMode;
use alter_zero::llm::{
    self, AuthScheme, EnvFile, LlmBackend, ModelChoice, ModelConfig, ModelEntry, ModelSelection,
    ProvidersFile, ReasoningSupport, STANDARD_LABEL, ServiceTier, SpeedSettings, SpeedState,
    ThinkingMode,
};
use alter_zero::permission::PermissionGate;
use alter_zero::settings::SessionSettings;
use alter_zero::stream::{self, DummyAi, ReplySource};
use alter_zero::ui;

use super::turn::InFlight;
use super::workers::{
    ModelFetch, ModelFetchJob, Probe, ProbeFetch, spawn_model_fetch, spawn_probe_fetch,
};
use super::{Session, config};

/// A model's capabilities as the loop tracks them: its reasoning support (and
/// the mode the Ctrl+T cycle starts at), whether it can see images, and how
/// big its context window is. `None` anywhere means "unknown" — the startup
/// probe finds out, and until it does the loop stays optimistic.
type Thinking = (ReasoningSupport, ThinkingMode);

/// What a request asks for in the thinking state `thinking`
/// ([`ReasoningSupport::requested`]).
fn requested(thinking: Option<&Thinking>) -> Option<ThinkingMode> {
    thinking.map(|(support, mode)| support.requested(*mode))
}

/// A `/model` round as [`ModelSession::model_round`] plans it: what the
/// picker shows of every configured provider at once, and the fetches it
/// starts — each with its own ticket and cancel flag from the ledger
/// (`docs/llm/model-cache.md`).
pub(crate) struct ModelRound {
    pub(crate) loads: Vec<ProviderLoad>,
    pub(crate) jobs: Vec<ModelFetchJob>,
}

/// What the offline demo shares with the session.
struct DemoParts<'a> {
    scratchpad: Option<&'a Path>,
    agents: &'a AgentRegistry,
    steer: &'a alter_zero::steer::SteerQueue,
    registry: &'a BackgroundRegistry,
    skills: &'a alter_zero::skills::SkillRegistry,
    mcp: Option<&'a alter_zero::llm::mcp::McpManager>,
    ask: Option<&'a alter_zero::ask::AskGate>,
    permissions: Option<&'a PermissionGate>,
}

/// The offline demo, at startup or after signing out of the active provider.
fn offline_backend(session: &DemoParts<'_>) -> Box<dyn ReplySource> {
    // The subagent registry rides the dummy too: the "subagent"
    // demo streams a launched agent's own round on that channel,
    // which is the only offline way to drive the agent session
    // view (`docs/agents/agent-view-streaming.md`).
    let dummy = DummyAi::with_startup_delay(config::startup_delay())
        // …and the per-chunk pace, so `ALTER_ZERO_CHUNK_DELAY_MS`
        // makes the demo stream as slowly as a struggling model
        // (docs/architecture/slow-stream.md).
        .with_chunk_delay(config::chunk_delay())
        // …and the session's scratchpad, where its scratchpad demo
        // writes (docs/tools/tool-groups.md *Scratchpad edits*).
        .with_scratchpad(session.scratchpad.map(Path::to_path_buf))
        .with_agents(session.agents.clone())
        // …and the mid-turn queue, so the offline demo takes a
        // queued message once its tool round resolves, exactly as
        // a real round boundary does (docs/input/queue.md) — and the
        // notice board beside it, so a background notice that
        // lands mid-turn settles where the turn reads it
        // (docs/tools/background.md).
        .with_steer(session.steer.clone())
        .with_background(session.registry.clone())
        // …and the session's skills, for a message that opens on one's name
        // (docs/testing/dummy-backend.md *A skill started by its name*), a
        // server's among them.
        .with_skills(session.skills.clone());
    let dummy = match session.mcp {
        Some(servers) => dummy.with_mcp(servers.clone()),
        None => dummy,
    };
    // The asking demo only where somebody can answer it.
    let dummy = match session.ask {
        Some(gate) => dummy.with_ask(gate.clone()),
        None => dummy,
    };
    Box::new(match session.permissions {
        Some(gate) => dummy.with_permissions(gate.clone()),
        None => dummy,
    })
}

/// The reply backend plus the configuration that chose it.
pub(crate) struct ModelSession {
    /// The provider table: the built-ins with the user's own `providers.toml`
    /// laid over them, or `ALTER_ZERO_PROVIDERS_FILE` alone
    /// (`docs/providers/user-providers.md`). Re-read whenever `/login` or `/model`
    /// opens, so a provider added mid-session is there without a restart.
    providers: ProvidersFile,
    /// What the startup read found wrong with the provider file, held for
    /// bootstrap's toast ([`Self::take_provider_issues`]).
    provider_issues: Vec<String>,
    /// The user home, so a re-read names the provider file `~`-relative the way
    /// the startup read does.
    home: Option<std::path::PathBuf>,
    /// The `.env` key store the `/login` flow writes, and its path. Keys live
    /// in this map rather than the process env — `set_var` is `unsafe`, which
    /// this crate forbids.
    env_file: EnvFile,
    env_file_path: Option<std::path::PathBuf>,
    /// The `~`-relative `.env` path shown in the `/login` provider-step hint,
    /// so it names the real file even under an `ALTER_ZERO_ENV_FILE` override.
    env_path_display: String,
    /// `config.json`'s path; `None` disables persistence (no config home).
    settings_path: Option<std::path::PathBuf>,
    /// The working directory as `config.json` keys its entries — which entry
    /// this session reads and writes (`docs/config/per-directory-state.md`).
    project: String,
    /// The (provider, model) pair `config.json` currently records **for this
    /// directory**. Thinking / vision / context writes attach to **this** pair
    /// only.
    persisted_selection: Option<(String, String)>,
    /// The sampling temperature riding every request — seeded from
    /// `ALTER_ZERO_TEMPERATURE`, then owned by the `/settings` **Temperature**
    /// knob (`docs/config/settings.md`).
    temperature: Option<f32>,
    /// Whether the `bash`/`read`/`write`/`edit`/`agent` tools are offered —
    /// seeded from `ALTER_ZERO_TOOLS`, then owned by the `/settings` **Tools**
    /// knob. Every rebuild reads it, so a switch mid-session sticks.
    tools: bool,
    /// The retry budget every round carries — the `/settings` **Error retry**
    /// knob (`docs/config/settings.md`).
    max_retries: u32,
    /// The tool-round ceiling every turn carries — the `/settings` **Max tool
    /// calls** knob, `0` (the default) being no limit at all.
    max_tool_calls: usize,
    /// Whether the MCP tools defer past the window's budget, always or
    /// never — the `/settings` **Tool search** knob
    /// (`docs/tools/tool-search.md`). Every rebuild reads it.
    tool_search: ToolSearchMode,
    /// The persona + environment system prompt every rebuild inherits.
    system_prompt: Option<String>,
    /// Its runtime half alone — the environment and scratchpad blocks — for a
    /// subagent definition whose body replaces the persona
    /// (`docs/agents/subagents.md`). Resolved once at startup beside it, so every
    /// rebuild inherits it by clone.
    prompt_context: Option<String>,
    /// `ALTER_ZERO_STALL_MS` — the test-only wedged backend (`docs/input/interrupt.md`).
    stall_ms: Option<u64>,
    /// `ALTER_ZERO_CONTEXT_WINDOW`, which outranks whatever a provider reports.
    env_context_window: Option<u64>,
    /// The `ALTER_ZERO_PROVIDER` / `ALTER_ZERO_MODEL` pins, read once: they
    /// decide the startup selection, and outrank a resumed conversation's
    /// recorded model the same way (`docs/sessions/session-model.md`).
    env_provider: Option<String>,
    env_model: Option<String>,
    /// The live selection: which provider, which model, what it can do.
    active_provider: Option<String>,
    active_model: String,
    active_vision: Option<bool>,
    active_context: Option<u64>,
    /// The thinking mode the live backend was built with, so a rebuild the
    /// user didn't ask for (a `/settings` knob) carries it forward instead of
    /// silently dropping the Ctrl+T choice (`docs/llm/reasoning.md`). It is
    /// what the requests ask for ([`requested`]), so never a ChatGPT model's
    /// `ultra`.
    active_thinking: Option<ThinkingMode>,
    /// Whether the conversation's requests run in persistent mode
    /// (`docs/llm/persistent-mode.md`). [`Self::rebuild`] puts it on every
    /// backend the session builds, so no rebuild can drop it; the one-off
    /// backends are built past it, at the level behind the mode. It is never
    /// saved to `config.json`, only to the conversation's own record.
    persistent: bool,
    /// The speed tiers the active model lists and the `/fast` selection
    /// riding its requests (`docs/llm/fast-mode.md`) — `None` when it lists
    /// none (or the support is not yet known: the probe finds out). Tracked
    /// for `active_thinking`'s reason: a rebuild the user didn't ask for must
    /// carry the tier forward.
    active_speed: Option<SpeedState>,
    /// Whether [`Self::active_speed`] is **known** rather than merely absent —
    /// learned from the saved blob, a `/model` switch or the probe's answer.
    /// `persist` writes the speed blob only then
    /// (`SpeedSettings::recorded`): a persist that ran before the probe
    /// answered used to write the empty "lists no tier" marker, which the
    /// next launch read as a reason never to probe again.
    speed_known: bool,
    /// The session's own selection — the pair the live backend runs plus
    /// what the session knows about it — which the rollout records so a
    /// resume brings the conversation back on it (`docs/sessions/session-model.md`).
    /// `None` on the dummy (and the stalled test backend).
    session_selection: Option<ModelSelection>,
    /// The backend itself — the dummy unless a real provider/model/key resolved.
    backend: Box<dyn ReplySource>,
    /// Whether [`Self::backend`] is a **real** model rather than the dummy (or
    /// the stalled test backend).
    ///
    /// This has to be tracked, not re-derived: `ModelConfig::is_usable` only
    /// proves that a *key* resolved, so a configured provider with no model
    /// selected still yields a "usable" config — for `active_model`, which is
    /// then whatever the dummy answers as. Deriving a one-off backend from that
    /// sent `POST /chat/completions` for `dummy_model_name` and failed the turn
    /// (`Self::compact_backend`).
    real_backend: bool,
    /// The shared attachment set every rebuild must re-attach (see the module
    /// doc). Cheap `Arc` clones of the loop's own registries.
    registry: BackgroundRegistry,
    agents: AgentRegistry,
    /// The session's mid-turn message queue (`docs/input/queue.md`) — re-attached
    /// on every rebuild like the registries, so a `/model` switch or a
    /// `/settings` change never leaves the loop pushing into a queue no
    /// backend is draining.
    steer: alter_zero::steer::SteerQueue,
    /// Background compaction's slot (`docs/context/background-compaction.md`) —
    /// re-attached on every rebuild like the steer queue, so a turn started
    /// on the backend a `/model` switch built still compacts against the
    /// session's one job.
    compaction: alter_zero::compaction::CompactionSlot,
    /// How far refusals have stepped native tool loading, per provider and
    /// model (`docs/tools/tool-search.md` *When a wire refuses*) — re-attached
    /// on every rebuild, so a refusal one build paid for is not paid again by
    /// the next.
    native_levels: alter_zero::llm::tool_search::NativeLevels,
    /// Whether the active model's requests may go at their speed tier
    /// (`docs/llm/fast-mode.md` *When a fast request is refused*) —
    /// re-attached on every rebuild and shared with the turn already running,
    /// so a refusal, or `/fast` turned off, holds for the next request of
    /// them all. A new one for each model the session moves to: a limit is
    /// its model's.
    speed_lane: Lane,
    /// What auto mode's classifier is told of the conversation
    /// (`docs/tools/permissions.md` *Where the context comes from*) — derived
    /// before each turn, and re-attached on every rebuild, so a `/model`
    /// switch forgets nothing the user said.
    classifier_log: ClassifierLog,
    permissions: Option<PermissionGate>,
    /// The `AskUserQuestion` gate — `None` in a headless run, where nobody
    /// could answer, so the tool is never offered (`docs/cli/headless.md`).
    ask: Option<alter_zero::ask::AskGate>,
    /// A headless run's reply budget (`--max-turns`, `docs/cli/headless.md`),
    /// re-attached on every rebuild like the registries; `None` in the TUI.
    round_budget: Option<alter_zero::llm::agent::RoundBudget>,
    /// The shared task list (docs/tools/task-tools.md) — enables the four task
    /// tools on every rebuild.
    tasks: alter_zero::tasks::TaskRegistry,
    /// The subagent definitions (`docs/agents/subagents.md`) — the shared handle
    /// every rebuild re-attaches, so a type the per-turn rescan found is
    /// launchable without one.
    subagents: alter_zero::subagents::SubagentRegistry,
    /// The discovered skills (`docs/extensions/skills.md`) — enables the `skill` tool on
    /// every rebuild, held even when the `/settings` **Skills** row is off so
    /// turning it back on needs no rescan. `skills_enabled` is the knob.
    skills: alter_zero::skills::SkillRegistry,
    /// Whether the `skill` tool is offered at all — the `/settings` **Skills**
    /// knob, read by every rebuild so a mid-session switch sticks.
    skills_enabled: bool,
    /// Whether the **live** backend was built with the `skill` tool on it.
    ///
    /// Tracked rather than re-derived, because it is the *last build's*
    /// verdict: [`Self::refresh_skills`] runs on every turn now (the per-turn
    /// rescan) and only the turns where this disagrees with
    /// [`Self::skills_offered`] need a rebuild. Re-deriving both sides would
    /// make them equal by construction and rebuild either never or always.
    skills_attached: bool,
    /// The `imagegen` tool's setup (`docs/tools/imagegen.md`) — the shared ChatGPT
    /// Codex sign-in, kept current here, and where images are saved. Offered
    /// whatever provider the session runs on, while the sign-in is stored and
    /// [`Self::imagegen_enabled`] is on.
    imagegen: Option<alter_zero::llm::imagegen::ImagegenSetup>,
    /// The `/settings` **Image generation** row (`docs/tools/imagegen.md`), read by
    /// every build so a mid-session switch sticks.
    imagegen_enabled: bool,
    /// Whether the **live** backend was built with the `imagegen` tool — the
    /// last build's verdict, tracked for [`Self::refresh_imagegen`] exactly as
    /// `skills_attached` is for the skills.
    imagegen_attached: bool,
    /// The session's MCP manager (`docs/extensions/mcp.md`) — `None` when the feature is
    /// off. Re-attached on every rebuild like the registries above; the
    /// tracked `mcp_fingerprint` is the *last build's* offered wire-name set,
    /// so [`Self::refresh_mcp`] rebuilds only when a connection change
    /// actually flipped what the request carries.
    mcp: Option<alter_zero::llm::mcp::McpManager>,
    mcp_fingerprint: Vec<String>,
    /// The user's lifecycle hooks (`docs/extensions/hooks.md`), re-attached on every
    /// rebuild like the registries above. Held as the *setup* rather than a
    /// built sink because a payload names the model, and a `/model` switch
    /// must not leave a stale name on the wire — `session_backend` builds the
    /// sink from the config it is handed.
    hooks: Option<HookSetup>,
    /// Whether the startup review is holding `SessionStart` back
    /// (`docs/config/config-review.md`): its sources stay queued until
    /// [`Self::release_session_start`], so a hook trusted on the review's
    /// first page still hears the `startup` it was configured for.
    session_start_held: bool,
    /// The `/model` list fetches still out, one live ticket per provider
    /// (`docs/llm/model-cache.md`): a fetch outlives the picker that started it,
    /// a reopen waits on it, and a `/login` save retires it.
    fetch_ledger: FetchLedger,
    /// Whether a capability probe is still outstanding — the gate on its
    /// `select!` branch. Cleared by its result, or by a `/model` switch that
    /// learned the same facts first-hand.
    probe_pending: bool,
    /// The round of the last capability probe queued. An answer from an
    /// earlier one — to a question a switch made moot — is dropped.
    probe_round: u64,
    /// The thinking state [`Self::resolve`] recovered from `config.json`, handed
    /// to `App` once at bootstrap.
    thinking_seed: Option<Thinking>,
    /// The capability probe waiting to be spawned: the active provider's **id**
    /// (its answer is matched against `active_provider`) and the config to
    /// fetch with. Taken once.
    probe: Option<Probe>,
}

impl ModelSession {
    /// Resolve the whole model configuration from the environment, the saved
    /// selection and the provider table, and build the backend it names. The
    /// precedence is dotenv's: a real env var beats `config.json`, which beats
    /// the provider file's default. `project` is the per-directory key the
    /// selection is saved under (`Session::started_in`); the system prompt
    /// names `cwd`.
    #[allow(clippy::too_many_arguments)] // the loop's full shared-attachment set
    pub(crate) fn resolve(
        cwd: &Path,
        project: &str,
        home: Option<&Path>,
        // `providers.toml` (the table and what was wrong with the user's
        // layer) and the key store, as bootstrap read them for the launch
        // (docs/performance/startup.md).
        (providers, provider_issues): (ProvidersFile, Vec<String>),
        env_file: EnvFile,
        scratchpad: Option<&Path>,
        registry: &BackgroundRegistry,
        agents: &AgentRegistry,
        steer: &alter_zero::steer::SteerQueue,
        compaction: &alter_zero::compaction::CompactionSlot,
        permissions: Option<&PermissionGate>,
        ask: Option<&alter_zero::ask::AskGate>,
        tasks: &alter_zero::tasks::TaskRegistry,
        skills: &alter_zero::skills::SkillRegistry,
        subagents: &alter_zero::subagents::SubagentRegistry,
        mcp: Option<&alter_zero::llm::mcp::McpManager>,
        settings: &SessionSettings,
        hooks: Option<HookSetup>,
        round_budget: Option<&alter_zero::llm::agent::RoundBudget>,
        system_prompt_flags: &super::startup::SystemPromptFlags,
        imagegen: Option<alter_zero::llm::imagegen::ImagegenSetup>,
    ) -> Self {
        // The persistent API-key store, `env_file`: `.env` in the config home
        // (or `ALTER_ZERO_ENV_FILE`), written by the `/login` flow and
        // consulted during key resolution (a real process env var still wins).
        let env_file_path = config::env_file_path();
        // OpenAI rotates a refresh token as it is used, and the rotation
        // happens deep on a backend thread with no path in hand — so tell the
        // module where the store is, once. Without this the retired token
        // stays on disk and the next launch is a forced re-login
        // (`docs/providers/chatgpt.md`).
        if let Some(path) = &env_file_path {
            llm::chatgpt::set_store_path(path.clone());
        }
        // And where its sign-in flows go, when the environment points them
        // somewhere other than OpenAI's own auth server — read here, at the
        // boundary, and handed in once (`docs/providers/chatgpt.md`).
        if let Some(issuer) = config::openai_issuer() {
            llm::chatgpt::set_issuer(issuer);
        }
        // Anthropic rotates its refresh token the same way, and the write-back
        // happens just as deep on a backend thread (`docs/providers/claude.md`).
        if let Some(path) = &env_file_path {
            llm::claude::set_store_path(path.clone());
        }
        // Cline's account sign-in rotates one too, and talks to two hosts —
        // WorkOS and Cline's own API — each overridable for the smoke
        // suite's local stand-in (`docs/providers/cline.md`).
        if let Some(path) = &env_file_path {
            llm::cline::set_store_path(path.clone());
        }
        if let Some(base) = config::cline_auth_base() {
            llm::cline::set_auth_base(base);
        }
        if let Some(base) = config::cline_api_base() {
            llm::cline::set_api_base(base);
        }
        // xAI's refresh tokens are single-use — every mint rotates one — and
        // its sign-in talks to one auth host, overridable for the smoke
        // suite's local stand-in (`docs/providers/xai.md`).
        if let Some(path) = &env_file_path {
            llm::xai::set_store_path(path.clone());
        }
        if let Some(issuer) = config::xai_issuer() {
            llm::xai::set_issuer(issuer);
        }
        // Google's refresh token can rotate too, and the Antigravity sign-in
        // reads three overrides: its OAuth host (the smoke suite's stub), the
        // `User-Agent` the backend gates its catalog on, and a project to
        // bill (`docs/providers/antigravity.md`).
        if let Some(path) = &env_file_path {
            llm::antigravity::set_store_path(path.clone());
        }
        if let Some(base) = config::google_oauth_base() {
            llm::antigravity::set_oauth_base(base);
        }
        if let Some(agent) = config::antigravity_user_agent() {
            llm::antigravity::set_user_agent(agent);
        }
        if let Some(project) = config::antigravity_project() {
            llm::antigravity::set_project(project);
        }
        // GitHub's REST API — Copilot's token exchange and the `/usage`
        // quota read — overridable the same way (docs/slash-commands/usage.md).
        if let Some(base) = config::github_api_base() {
            llm::copilot::set_github_api(base);
        }
        // The persisted `/model` selection (`~/.alter-zero/config.json`), per
        // working directory (docs/config/per-directory-state.md): this directory's
        // own entry, or — launched in for the first time — the last selection
        // made anywhere, pinned as this directory's own right here so a later
        // switch elsewhere never moves it.
        let project = project.to_string();
        let settings_path = config::settings_file_path();
        // A ChatGPT model's `ultra` starts no new conversation, though an
        // older build kept it here (docs/llm/ultra.md).
        let saved = config::adopt_selection(settings_path.as_deref(), &project).map(|saved| {
            if providers.lists_codex_modes(&saved.provider) {
                saved.without_ultra()
            } else {
                saved
            }
        });
        let saved_provider = saved.as_ref().map(|s| s.provider.clone());
        // The `/settings` knobs the backend is built around — already merged
        // with their `ALTER_ZERO_*` overrides by the caller
        // (`config::apply_setting_overrides`, docs/config/settings.md).
        let temperature = settings.temperature;
        let tools = settings.tools;
        let max_retries = settings.error_retry;
        let max_tool_calls = settings.max_tool_calls;
        let tool_search = settings.tool_search;
        // The **Skills** knob and the discovered set are separate: an empty
        // registry attaches nothing either way, but holding it through an off
        // spell means turning the row back on needs no rescan.
        let skills_enabled = settings.skills;
        let skills = skills.clone();
        let subagents = subagents.clone();
        let system_prompt =
            config::system_prompt(cwd, scratchpad, system_prompt_flags).map(|prompt| {
                // A headless run — the one session that carries a reply budget —
                // tells the model nobody is watching (docs/cli/headless.md).
                if round_budget.is_some() {
                    llm::backend::augment_with_headless(&prompt)
                } else {
                    prompt
                }
            });
        // The runtime half alone, for an agent definition whose body replaces
        // the persona (docs/agents/subagents.md).
        let prompt_context = config::prompt_context(cwd, scratchpad);
        // The provider the /model picker lists from and switches within: env,
        // else the saved selection, else the file's default.
        // Read as this build spells it: a shell still exporting the ChatGPT
        // Codex provider's old id pins the same provider (`docs/providers/chatgpt.md`).
        let env_provider = std::env::var("ALTER_ZERO_PROVIDER")
            .ok()
            .filter(|s| !s.is_empty())
            .map(|id| llm::chatgpt::canonical_provider_id(&id).to_string());
        let active_provider = env_provider
            .clone()
            .or_else(|| saved_provider.clone())
            .or_else(|| providers.default_provider());
        // The saved provider/model are ONE selection: pairing the saved model
        // with a *different* (env-overridden) provider would ask that provider
        // for a model it may not serve, so the saved model applies only when
        // the resolved provider is the one it was saved with.
        let saved_model = saved
            .as_ref()
            .map(|s| s.model.clone())
            .filter(|_| active_provider == saved_provider);
        let env_model_pin = std::env::var("ALTER_ZERO_MODEL")
            .ok()
            .filter(|s| !s.is_empty());
        let env_model = env_model_pin.clone().or(saved_model);
        let stall_ms = config::stall_ms();
        let env_context_window = config::context_window_override();
        // The saved thinking blob describes the saved (provider, model)
        // pairing — like saved_model it applies only when that exact selection
        // resolved. Outer None = support unknown (the probe below finds out);
        // Some(None) = known non-reasoner; Some(Some(state)) = seed the
        // Ctrl+T cycle. See docs/llm/reasoning.md.
        let selection_is_saved = active_provider == saved_provider
            && env_model.is_some()
            && env_model == saved.as_ref().map(|s| s.model.clone());
        let saved_thinking: Option<Option<Thinking>> = saved
            .as_ref()
            .and_then(|s| s.thinking.as_ref())
            .filter(|_| selection_is_saved)
            .map(llm::ThinkingSettings::to_seed);
        let startup_thinking = saved_thinking.clone().flatten();
        // The saved model's image-input support and context window — like
        // saved_thinking they apply only to that exact selection; `None` =
        // unknown (the probe finds out).
        let saved_vision: Option<bool> = saved
            .as_ref()
            .and_then(|s| s.vision)
            .filter(|_| selection_is_saved);
        let saved_context: Option<u64> = saved
            .as_ref()
            .and_then(|s| s.context)
            .filter(|_| selection_is_saved);
        // The saved speed blob (docs/llm/fast-mode.md) — the same rule: None =
        // unknown (the probe finds out), the empty blob = a model known to
        // list no tier, else the tiers and the /fast choice to seed from.
        // Read as what the model offers now: on the Messages wire that is
        // never unknown, and never what an older version saved.
        let recorded_speed: Option<SpeedSettings> = saved
            .as_ref()
            .and_then(|s| s.speed.clone())
            .filter(|_| selection_is_saved);
        let saved_speed = match active_provider.as_deref().zip(env_model.as_deref()) {
            Some((provider, model)) => speed_offered(&providers, provider, model, recorded_speed),
            None => recorded_speed,
        };
        let startup_speed: Option<SpeedState> =
            saved_speed.as_ref().and_then(SpeedSettings::to_state);

        // A real model activates only when a provider, a model and a key all
        // resolve — and `ALTER_ZERO_DUMMY` isn't forcing the dummy. Anything else
        // falls back to the dummy, so the app always runs offline.
        let real_config = (!config::dummy_forced())
            .then(|| active_provider.as_deref().zip(env_model.as_deref()))
            .flatten()
            .and_then(|(provider, model)| {
                config::model_config_for(
                    &providers,
                    &env_file,
                    provider,
                    model,
                    temperature,
                    requested(startup_thinking.as_ref()),
                    saved_vision,
                    // The window the first request is built with — the env
                    // override outranking the saved one, as the gauge's own
                    // `context_window` reads them (docs/providers/ollama.md).
                    env_context_window.or(saved_context),
                    startup_speed.as_ref().and_then(|s| s.tier.clone()),
                )
            })
            .filter(ModelConfig::is_usable);
        // Whether the *real* backend activated (vs the dummy fallback) — the
        // capability state and its probe only make sense against a live provider.
        // `ALTER_ZERO_STALL_MS` preempts both with the test-only wedged backend.
        let real_backend = stall_ms.is_none() && real_config.is_some();
        // The session's own selection (docs/sessions/session-model.md): the pair the
        // real backend runs, with the facts the file recorded for it when
        // they apply — an unknown fact stays unknown, so a resume probes for
        // it exactly as this launch does.
        let session_selection = real_backend
            .then(|| active_provider.as_deref().zip(env_model.as_deref()))
            .flatten()
            .map(|(provider, model)| {
                ModelSelection::new(provider, model)
                    .with_thinking(
                        saved
                            .as_ref()
                            .and_then(|s| s.thinking.clone())
                            .filter(|_| selection_is_saved),
                    )
                    .with_vision(saved_vision)
                    .with_context(saved_context)
                    // …and the /fast state, so a resume comes back on the
                    // tier the conversation was running (docs/llm/fast-mode.md).
                    .with_speed(saved_speed.clone())
            });
        // The ChatGPT Codex sign-in the `imagegen` tool makes images with,
        // whatever provider this session runs on (docs/tools/imagegen.md).
        if let Some(setup) = &imagegen {
            setup
                .signin
                .set(chatgpt_signin_config(&providers, &env_file, temperature));
        }
        let imagegen_enabled = settings.imagegen;
        let imagegen_offered = real_backend
            && tools
            && imagegen_enabled
            && imagegen
                .as_ref()
                .is_some_and(|setup| setup.signin.get().is_some());
        let native_levels = alter_zero::llm::tool_search::NativeLevels::default();
        let speed_lane = Lane::default();
        let classifier_log = ClassifierLog::new();
        let backend: Box<dyn ReplySource> = match (stall_ms, real_config) {
            (Some(ms), _) => Box::new(stream::StallAi::new(Duration::from_millis(ms))),
            (None, Some(cfg)) => Box::new(session_backend(
                cfg,
                system_prompt.clone(),
                prompt_context.clone(),
                tools,
                max_retries,
                max_tool_calls,
                tool_search,
                registry,
                agents,
                steer,
                compaction,
                &native_levels,
                &speed_lane,
                &classifier_log,
                permissions,
                ask,
                tasks,
                skills_enabled.then_some(&skills),
                &subagents,
                mcp,
                hooks.as_ref(),
                round_budget,
                imagegen.as_ref().filter(|_| imagegen_offered),
            )),
            (None, None) => offline_backend(&DemoParts {
                scratchpad,
                agents,
                steer,
                registry,
                skills: &skills,
                mcp,
                ask,
                permissions,
            }),
        };
        // The active model tracks what the backend actually answers as, so a
        // dummy fallback shows `dummy_model_name`.
        let active_model = backend.model_name();
        // The capability probe (docs/llm/reasoning.md, docs/tools/tools.md): when the
        // real backend is active but the saved settings don't say whether its
        // model reasons or sees images (an env-selected model, or the first run
        // since the upgrade that added the blob), fetch the provider's
        // `/models` once in the background and read the record out of it. A
        // ladder saved before its levels' descriptions were kept is asked
        // about the same way, once (docs/slash-commands/effort.md), and a
        // server the user runs at every launch: it may have been started
        // differently since (docs/providers/local-models.md).
        let probe = (real_backend
            && (llm::reasoning::probe_due(
                saved_thinking.as_ref(),
                active_provider
                    .as_deref()
                    .is_some_and(|provider| providers.lists_codex_modes(provider)),
            ) || saved_vision.is_none()
                || saved_speed.is_none()
                || active_provider
                    .as_deref()
                    .and_then(|id| providers.get(id))
                    .is_some_and(Provider::facts_move)))
        .then(|| active_provider.as_deref().zip(env_model.as_deref()))
        .flatten()
        .map(|(p, m)| probe_of(&providers, &env_file, p, m, temperature, 0));
        Self {
            providers,
            provider_issues,
            home: home.map(Path::to_path_buf),
            env_path_display: env_file_path
                .as_deref()
                .map_or_else(String::new, |path| ui::display_cwd(path, home)),
            env_file,
            env_file_path,
            settings_path,
            project,
            persisted_selection: saved
                .as_ref()
                .map(|s| (s.provider.clone(), s.model.clone())),
            temperature,
            tools,
            max_retries,
            max_tool_calls,
            tool_search,
            system_prompt,
            prompt_context,
            stall_ms,
            env_context_window,
            env_provider,
            env_model: env_model_pin,
            active_provider,
            active_model,
            active_vision: real_backend.then_some(saved_vision).flatten(),
            active_context: real_backend.then_some(saved_context).flatten(),
            active_thinking: requested(startup_thinking.as_ref()),
            // A launch starts out of the mode, whatever the last one was in.
            persistent: false,
            active_speed: real_backend.then_some(startup_speed).flatten(),
            speed_known: real_backend && saved_speed.is_some(),
            session_selection,
            backend,
            real_backend,
            registry: registry.clone(),
            agents: agents.clone(),
            steer: steer.clone(),
            compaction: compaction.clone(),
            native_levels,
            speed_lane,
            classifier_log,
            permissions: permissions.cloned(),
            ask: ask.cloned(),
            round_budget: round_budget.cloned(),
            tasks: tasks.clone(),
            subagents,
            // What the backend built just above was handed: the same three
            // gates, so the first `refresh_skills` measures a real change
            // rather than the difference between two spellings of "on".
            skills_attached: real_backend && tools && skills_enabled && skills.has_enabled(),
            skills,
            skills_enabled,
            imagegen,
            imagegen_enabled,
            imagegen_attached: imagegen_offered,
            mcp_fingerprint: mcp
                .map(alter_zero::llm::mcp::McpManager::fingerprint)
                .unwrap_or_default(),
            mcp: mcp.cloned(),
            hooks,
            fetch_ledger: FetchLedger::default(),
            probe_pending: probe.is_some(),
            probe_round: 0,
            session_start_held: false,
            thinking_seed: real_backend.then_some(startup_thinking).flatten(),
            probe,
        }
    }

    // ----- what the loop reads -----

    /// The backend a turn spawns on.
    pub(crate) fn backend(&self) -> &dyn ReplySource {
        self.backend.as_ref()
    }

    /// The log every backend reviews this session's actions against. The loop
    /// writes it from the conversation; a running turn's thread adds to it.
    pub(crate) fn classifier_log(&self) -> &ClassifierLog {
        &self.classifier_log
    }

    /// Whether a real model answers — not the offline demo — which a
    /// headless run requires unless the demo was asked for
    /// (`docs/cli/headless.md`).
    pub(crate) const fn is_real(&self) -> bool {
        self.real_backend
    }

    /// The model id the footer shows (`docs/screen/footer.md`).
    pub(crate) fn model_name(&self) -> String {
        self.backend.model_name()
    }

    /// The active model's id as the *selection* names it — what a rebuild and
    /// the `/model` picker's "current" marker key off.
    pub(crate) fn active_model(&self) -> &str {
        &self.active_model
    }

    /// The footer gauge + auto-compact window: the env override wins, else the
    /// active model's known window (`docs/context/compact.md`).
    pub(crate) fn context_window(&self) -> Option<u64> {
        self.env_context_window.or(self.active_context)
    }

    /// The window a **subagent's** gauge runs against
    /// (`docs/agents/agent-context-gauge.md`): a type that inherits the model shares
    /// [`context_window`](Self::context_window), while one pinned to another
    /// model has a window this session never learned — the listing is read
    /// for the *selected* model only — so only the `ALTER_ZERO_CONTEXT_WINDOW`
    /// override answers there, and `None` hides that view's gauge exactly as
    /// an unknown window hides the main one.
    pub(crate) fn agent_context_window(&self, inherits: bool) -> Option<u64> {
        if inherits {
            self.context_window()
        } else {
            self.env_context_window
        }
    }

    /// Whether the active model is known **not** to accept images — the Ctrl+V
    /// paste warning's gate (`docs/tools/tools.md`).
    pub(crate) fn is_blind(&self) -> bool {
        self.active_vision == Some(false)
    }

    /// Is this the test-only stalled backend? It ignores scripted replies, so
    /// `/compact` and auto-compaction opt out (`docs/input/interrupt.md`).
    pub(crate) fn is_stalled_test_backend(&self) -> bool {
        self.stall_ms.is_some()
    }

    /// Is a capability probe still outstanding? Gates its `select!`
    /// branch, so a late result can't undo a `/model` switch that raced it.
    pub(crate) fn probe_pending(&self) -> bool {
        self.probe_pending
    }

    /// The `~`-relative `.env` path the `/login` hint names.
    pub(crate) fn env_path_display(&self) -> &str {
        &self.env_path_display
    }

    /// What the startup read found wrong with the provider file, for
    /// bootstrap's toast — taken once (`docs/providers/user-providers.md`).
    pub(crate) fn take_provider_issues(&mut self) -> Vec<String> {
        std::mem::take(&mut self.provider_issues)
    }

    /// Re-read the provider table, so the page about to open is built from
    /// the file as it is now — a provider written mid-session, by hand or by
    /// the agent itself, is there without a restart (`docs/providers/user-providers.md`).
    ///
    /// The live backend is untouched: it was built from a resolved config and
    /// keeps streaming on it. Only what reads the table next — the page, a
    /// pick from it, a later rebuild — sees the change. A file saved
    /// half-edited must not take the running model's provider with it, since
    /// every rebuild (a `/settings` knob, Ctrl+T) resolves it again and one
    /// gone from the table is a rebuild skipped without a word: a file that
    /// can't be used at all leaves the whole table as it was, and one that
    /// can keeps the active provider's definition whenever it no longer
    /// gives a usable one.
    ///
    /// Returns everything wrong with the file, every time: a problem said
    /// once at startup is easily lost under the next toast, and the moment
    /// someone opens the page their provider is missing from is the moment
    /// to say it again.
    pub(crate) fn reload_providers(&mut self) -> Vec<String> {
        let in_use = self
            .active_provider
            .as_deref()
            .and_then(|id| Some((id, self.providers.get(id)?)));
        match config::load_providers(self.home.as_deref(), in_use) {
            Ok((providers, issues)) => {
                self.providers = providers;
                self.sync_imagegen_signin();
                issues
            }
            Err(reason) => vec![format!("{reason} — keeping the providers already loaded")],
        }
    }

    /// The environment variable a provider's key is read from — the "run
    /// /login to set X" hint.
    pub(crate) fn key_env(&self, provider: &str) -> String {
        config::key_env_name(&self.providers, provider)
    }

    /// The **API-key** rows the `/login` flow shows, each tagged with whether
    /// a key already resolves. A subscription provider is not among them —
    /// there is no key to paste for one (`docs/providers/copilot.md`).
    pub(crate) fn provider_choices(&self) -> Vec<ProviderChoice> {
        config::provider_choices(&self.providers, &self.env_file)
    }

    /// The **subscription** rows the `/login` flow shows, each tagged with
    /// whether it is already signed in.
    pub(crate) fn subscription_choices(&self) -> Vec<SubscriptionChoice> {
        config::subscription_choices(&self.providers, &self.env_file)
    }

    /// The **local model** rows the `/login` flow shows — the servers whose
    /// key is optional — each with the address in force
    /// (`docs/providers/local-models.md`).
    pub(crate) fn local_choices(&self) -> Vec<LocalChoice> {
        config::local_choices(&self.providers, &self.env_file)
    }

    /// What a `/login` connection test of a local server talks to: the
    /// provider's config with the tested address in place of whatever its
    /// variable holds — completed by the same grammar every request is — and
    /// the token typed for it, else whichever one already resolves, the way a
    /// real request would send it. The provider's label rides along for the
    /// verdict's sentences, and its own address as the example a typo is
    /// answered with. `None` when the provider left the table. See
    /// `docs/providers/local-models.md`.
    pub(crate) fn local_test_config(
        &self,
        provider: &str,
        test: &ServerTest,
    ) -> Option<(String, String, ModelConfig)> {
        let definition = self.providers.get(provider)?;
        let sel = llm::Selection {
            provider_id: provider.to_string(),
            api_key: test
                .token
                .clone()
                .or_else(|| config::resolve_api_key(&self.providers, &self.env_file, provider)),
            // A server its block fixes in place is tested where it is.
            api_base: definition.api_base_env.as_ref().map(|_| test.host.clone()),
            ..llm::Selection::default()
        };
        let cfg = self.providers.model_config(&sel)?;
        Some((
            definition.name.clone(),
            config::own_address(definition),
            cfg,
        ))
    }

    /// Does a variable exported in the process environment override what
    /// `/login` just saved for it in `.env`? The environment is read first
    /// (`config::resolve_env`), so an exported value meaning anything else is
    /// what every request uses. A host is compared as the server it names
    /// (`localhost:1234` and `http://localhost:1234/v1` are one address), a
    /// token as typed. See `docs/providers/local-models.md`.
    pub(crate) fn exported_overrides(&self, provider: &str, var: &str, saved: &str) -> bool {
        let Some(exported) = std::env::var(var).ok().filter(|v| !v.is_empty()) else {
            return false;
        };
        let host_var = self
            .providers
            .get(provider)
            .and_then(|p| p.api_base_env.as_deref());
        if host_var != Some(var) {
            return exported != saved;
        }
        let base = |host: &str| {
            let test = ServerTest {
                host: host.to_string(),
                token: None,
            };
            self.local_test_config(provider, &test)
                .map(|(_, _, cfg)| cfg.api_base)
        };
        base(&exported) != base(saved)
    }

    /// The sign-in behind a `/login` subscription row: the provider's auth
    /// scheme, or `None` for one that is keyed rather than signed in to. What
    /// decides whether a row starts a sign-in at all, and which one.
    pub(crate) fn subscription_auth(&self, provider: &str) -> Option<AuthScheme> {
        self.providers
            .get(provider)
            .map(|p| p.auth)
            .filter(|auth| auth.is_subscription())
    }

    /// A subscription provider's configured base — the host its sign-in sets
    /// the account up on (`docs/providers/antigravity.md`).
    pub(crate) fn subscription_base(&self, provider: &str) -> Option<String> {
        self.providers
            .get(provider)
            .filter(|p| p.auth.is_subscription())
            .map(|p| p.kwargs.api_base.trim().to_string())
            .filter(|base| !base.is_empty())
    }

    /// Is this provider signed in to rather than keyed?
    pub(crate) fn is_subscription(&self, provider: &str) -> bool {
        self.subscription_auth(provider).is_some()
    }

    /// The active provider id, for the `/model` picker's "switch within this
    /// provider" default.
    pub(crate) fn active_provider(&self) -> Option<&str> {
        self.active_provider.as_deref()
    }

    /// The provider the footer names behind the model (`docs/screen/footer.md`):
    /// the active one while its model answers, none for the offline demo, even
    /// where a provider is configured but no model of it is.
    fn serving_provider(&self) -> Option<&str> {
        self.active_provider().filter(|_| self.real_backend)
    }

    /// The thinking state recovered from `config.json`, handed to `App` once.
    pub(crate) fn take_thinking_seed(&mut self) -> Option<Thinking> {
        self.thinking_seed.take()
    }

    /// The active model's speed state — what `App::set_speed` is fed after
    /// every switch, probe and startup (`docs/llm/fast-mode.md`). `None` when the
    /// model lists no tier or none is known yet.
    pub(crate) fn speed_state(&self) -> Option<SpeedState> {
        self.active_speed.clone()
    }

    /// The selected speed tier's wire id — what every rebuild threads into
    /// the request (`None` = standard).
    fn active_tier(&self) -> Option<String> {
        self.active_speed.as_ref().and_then(|s| s.tier.clone())
    }

    /// What is left at `now` of a pause on the selected speed tier, if it is
    /// being refused (`docs/llm/fast-mode.md` *When a fast request is
    /// refused*).
    pub(crate) fn speed_paused_for(&self, now: Instant) -> Option<Duration> {
        self.speed_lane.paused_for(now)
    }

    /// What the user has yet to be told of a refused fast request, once.
    pub(crate) fn take_speed_news(&self) -> Option<News> {
        self.speed_lane.take_news()
    }

    /// The capability probe to spawn, if one is queued.
    pub(crate) fn take_probe(&mut self) -> Option<Probe> {
        self.probe.take()
    }

    /// Queue a fresh look at the active model where the server's word on it
    /// can have moved ([`Provider::facts_move`]). One still out answers for
    /// both.
    pub(crate) fn queue_fact_refresh(&mut self) {
        let moves = self
            .active_provider
            .as_deref()
            .and_then(|provider| self.providers.get(provider))
            .is_some_and(Provider::facts_move);
        if self.real_backend && moves {
            self.probe_active();
        }
    }

    /// Queue a probe of `provider`'s listing for `model`, in a round of its
    /// own, when one is `due`, for the caller to spawn
    /// ([`take_probe`](Self::take_probe)). Due or not, it replaces one queued
    /// or in flight for the model before.
    fn queue_probe(&mut self, provider: &str, model: &str, due: bool) {
        self.probe = None;
        self.probe_pending = due;
        if due {
            self.probe_round += 1;
            self.probe = Some(probe_of(
                &self.providers,
                &self.env_file,
                provider,
                model,
                self.temperature,
                self.probe_round,
            ));
        }
    }

    /// Queue the capability probe for the model in use, for a fact this
    /// session is missing — unless one is under way, whose answer has it too.
    fn probe_active(&mut self) {
        if self.probe_pending {
            return;
        }
        let model = self.active_model.clone();
        if let Some(provider) = self.active_provider.clone() {
            self.queue_probe(&provider, &model, true);
        }
    }

    // ----- rebuilding -----

    /// The resolved config for a provider/model with the given capabilities,
    /// or `None` when the provider isn't in the table. `context` is the
    /// window a request is built with — the env override outranks it here
    /// exactly as it outranks the gauge (`docs/providers/ollama.md`).
    fn config_for(
        &self,
        provider: &str,
        model: &str,
        thinking: Option<ThinkingMode>,
        vision: Option<bool>,
        context: Option<u64>,
        service_tier: Option<String>,
    ) -> Option<ModelConfig> {
        config::model_config_for(
            &self.providers,
            &self.env_file,
            provider,
            model,
            self.temperature,
            thinking,
            vision,
            self.env_context_window.or(context),
            service_tier,
        )
    }

    /// Does this provider's wire **send** the context window? Only Ollama's
    /// (`options.num_ctx`), so only there does learning the window change
    /// what a request looks like.
    fn wire_sends_context(&self, provider: &str) -> bool {
        self.providers
            .get(provider)
            .is_some_and(|p| p.wire_api == llm::WireApi::Ollama)
    }

    /// Rebuild the backend for `cfg` with the **full** shared attachment set —
    /// the background registry, the subagent registry (enabling the `agent`
    /// tool) and the permission gate. Every (re)build in the session goes
    /// through here: the initial pick and each rebind (a `/model` switch, a
    /// Ctrl+T thinking change, the capability probe) alike — and leaves it in
    /// the mode the session is in ([`Self::persistent`]).
    fn rebuild(&mut self, mut cfg: ModelConfig) {
        // …put aside while the model is offered no tools, as
        // `App::is_persistent` has it (docs/llm/persistent-mode.md).
        cfg.persistent = self.persistent && self.tools;
        // Recorded here because this is the one place a backend is actually
        // built — `set_tools`, a `/model` switch and a skill toggle all land
        // on it, and any of them can change the verdict.
        self.skills_attached = self.skills_offered();
        self.imagegen_attached = self.imagegen_offered();
        self.mcp_fingerprint = self
            .mcp
            .as_ref()
            .map(alter_zero::llm::mcp::McpManager::fingerprint)
            .unwrap_or_default();
        self.backend = Box::new(session_backend(
            cfg,
            self.system_prompt.clone(),
            self.prompt_context.clone(),
            self.tools,
            self.max_retries,
            self.max_tool_calls,
            self.tool_search,
            &self.registry,
            &self.agents,
            &self.steer,
            &self.compaction,
            &self.native_levels,
            &self.speed_lane,
            &self.classifier_log,
            self.permissions.as_ref(),
            self.ask.as_ref(),
            &self.tasks,
            self.skills_enabled.then_some(&self.skills),
            &self.subagents,
            self.mcp.as_ref(),
            self.hooks.as_ref(),
            self.round_budget.as_ref(),
            self.imagegen.as_ref().filter(|_| self.imagegen_attached),
        ));
    }

    /// Rebuild the *current* selection's backend — what every `/settings` knob
    /// that changes the request's shape needs. A no-op on the dummy (there is
    /// no request to reshape) and on a selection whose config isn't usable.
    /// See `docs/config/settings.md`.
    fn rebuild_current(&mut self) {
        if !self.real_backend {
            return;
        }
        if let Some(provider) = self.active_provider.clone()
            && let Some(cfg) = self
                .config_for(
                    &provider,
                    &self.active_model.clone(),
                    self.active_thinking,
                    self.active_vision,
                    self.active_context,
                    self.active_tier(),
                )
                .filter(ModelConfig::is_usable)
        {
            self.rebuild(cfg);
        }
    }

    /// Rebuild the backend when its tool split no longer says what its
    /// requests send: a refusal stepped native loading down past deferring
    /// the companions, which since ride every request whole
    /// (`docs/tools/tool-search.md` *When a wire refuses*). The session's
    /// native levels ride the rebuild, so it starts where the refusal left
    /// it; `refresh_imagegen`'s posture.
    pub(crate) fn refresh_tool_split(&mut self) {
        if self.backend().tool_split_is_stale() {
            self.rebuild_current();
        }
    }

    /// The `/settings` **Tools** knob: offer (or withhold) the tool set from
    /// here on. See `docs/config/settings.md`.
    pub(crate) fn set_tools(&mut self, tools: bool) {
        self.tools = tools;
        self.rebuild_current();
    }

    /// Whether the session runs its hooks at all — the `/settings` **Hooks**
    /// row (`docs/extensions/hooks.md`). What it runs is the trusted share of the
    /// configured hooks (`docs/config/config-review.md`).
    pub(crate) fn hooks_enabled(&self) -> bool {
        self.hooks.as_ref().is_some_and(|setup| setup.enabled)
    }

    /// Swap the parsed hooks config the session runs — the trust seam
    /// (`docs/config/config-review.md`): every review answer and `/hooks` toggle
    /// rebinds the trusted share of the user's and the project's hooks. The
    /// setup exists even over an empty file so this can swap one in. The
    /// rebuild carries it into the next backend build; the live handles
    /// (gate, transcript, SessionStart sources) ride along untouched.
    pub(crate) fn set_hooks_file(&mut self, file: alter_zero::hooks::HooksFile) {
        if let Some(setup) = self.hooks.as_mut() {
            setup.file = std::sync::Arc::new(file);
        }
        self.rebuild_current();
    }

    /// Queue a `SessionStart` source (`startup` / `resume` / `clear`) — fired
    /// by the next [`fire_session_start`](Self::fire_session_start), or the
    /// next turn's drain when the session had no hooks or real backend to
    /// fire it on (`docs/extensions/hooks.md`). A no-op without hooks.
    fn queue_session_source(&self, source: &str) {
        if let Some(setup) = &self.hooks
            && let Ok(mut sources) = setup.handles.sources.lock()
        {
            sources.push(source.to_string());
        }
    }

    /// The sink the **boundary's** events fire on (`docs/extensions/hooks.md`): `None`
    /// without a real backend — the offline demo runs no hooks, so it fires
    /// no boundary events either — or without hooks to run.
    fn boundary_hooks(&self) -> Option<alter_zero::llm::hooks::CommandHooks> {
        if !self.real_backend {
            return None;
        }
        self.hooks
            .as_ref()
            .and_then(|setup| setup.command_hooks(&self.model_name()))
    }

    /// Fire the queued `SessionStart` sources now, in the background —
    /// Claude Code's timing: the user can type at once, and the first turn
    /// waits for the hooks so their context still lands (`docs/extensions/hooks.md`).
    /// Without hooks or a real backend the sources stay queued for the first
    /// turn that has both.
    pub(crate) fn fire_session_start(&self) {
        if self.session_start_held {
            return;
        }
        if let Some(hooks) = self.boundary_hooks() {
            hooks.fire_session_start();
        }
    }

    /// Hold `SessionStart` while the startup review asks what may run
    /// (`docs/config/config-review.md`): every fire leaves its sources queued.
    pub(crate) fn hold_session_start(&mut self) {
        self.session_start_held = true;
    }

    /// The review answered: fire what was held, with the hooks it trusted.
    pub(crate) fn release_session_start(&mut self) {
        self.session_start_held = false;
        self.fire_session_start();
    }

    /// The conversation is ending — `reason` `clear` (a `/clear`), `resume`
    /// (a `/resume` switching away) or `prompt_input_exit` (a quit):
    /// `SessionEnd`, naming the conversation that ends, so call it **before**
    /// the recorder moves on. Any `SessionStart` context no turn read is
    /// forgotten first. A conversation whose `SessionStart` never fired —
    /// still queued: hooks off, no real backend yet, a bare `--resume` boot
    /// still in its picker — never started for the hooks, so its end is not
    /// announced either, and its pending source goes with it. Bounded inside
    /// the sink (2 s for the whole event), so no path can hang on a hook.
    pub(crate) fn end_conversation(&self, reason: &str) {
        use alter_zero::llm::hooks::HookSink;
        let Some(setup) = &self.hooks else {
            return;
        };
        setup.handles.discard_session_start();
        let never_started = setup
            .handles
            .sources
            .lock()
            .map(|mut queue| {
                let pending = !queue.is_empty();
                queue.clear();
                pending
            })
            .unwrap_or(false);
        if never_started {
            return;
        }
        if let Some(hooks) = self.boundary_hooks() {
            hooks.session_end(reason);
        }
    }

    /// The conversation that replaced it began: `SessionStart` with `source`,
    /// in the background — call it **after** the recorder moved on, so the
    /// event names the new conversation.
    pub(crate) fn begin_conversation(&self, source: &str) {
        self.queue_session_source(source);
        self.fire_session_start();
    }

    /// Replace every pending source with `source` — the boot path's variant:
    /// a `--continue`/`--resume` boot crossed a *resume* boundary, not the
    /// startup one bootstrap seeded before it knew (`docs/extensions/hooks.md`).
    pub(crate) fn set_session_source(&self, source: &str) {
        if let Some(setup) = &self.hooks
            && let Ok(mut sources) = setup.handles.sources.lock()
        {
            sources.clear();
            sources.push(source.to_string());
        }
    }

    /// Mark the next spawned turn as **loop-initiated** (a background
    /// completion's follow-up): its prompt is synthesized, so the
    /// `UserPromptSubmit` hook must not fire for it (`docs/extensions/hooks.md`).
    pub(crate) fn mark_synthetic_turn(&self) {
        self.set_synthetic_turn(true);
    }

    /// Drop a synthetic-turn mark nobody consumed — called before every
    /// **user** turn. Only a sink running the turn's hooks consumes the mark,
    /// so one set while hooks were off (or on the offline demo, which runs
    /// none) used to outlive its turn and silence the user's next real
    /// prompt's `UserPromptSubmit` (`docs/extensions/hooks.md`).
    pub(crate) fn clear_synthetic_turn(&self) {
        self.set_synthetic_turn(false);
    }

    fn set_synthetic_turn(&self, synthetic: bool) {
        if let Some(setup) = &self.hooks {
            setup
                .handles
                .synthetic_turn
                .store(synthetic, std::sync::atomic::Ordering::SeqCst);
        }
    }

    /// The `/settings` **Hooks** knob: run the user's lifecycle hooks, or
    /// don't. The backend is rebuilt so the next turn genuinely stops (or
    /// starts) consulting them — there is no second copy of the flag to drift.
    pub(crate) fn set_hooks(&mut self, enabled: bool) {
        if let Some(setup) = self.hooks.as_mut() {
            setup.enabled = enabled;
        }
        self.rebuild_current();
    }

    /// The `/settings` **Skills** knob: whether the `skill` tool and the
    /// listing are offered from here on (`docs/extensions/skills.md`).
    pub(crate) fn set_skills(&mut self, enabled: bool) {
        self.skills_enabled = enabled;
        self.rebuild_current();
    }

    /// Whether a build right now would put the `agent` spec on the wire — the
    /// gate the agent-type listing rides (`docs/agents/subagents.md`). The registry
    /// is attached to every real build, so this is the tools knob plus the
    /// dummy, which scripts its agent demo rather than being offered a spec.
    pub(crate) fn agents_offered(&self) -> bool {
        self.real_backend && self.tools
    }

    /// Whether a build right now would put the `skill` spec on the wire: the
    /// three gates `with_skills` applies (tools at all, the `/settings`
    /// **Skills** row, and something actually enabled), plus the dummy — which
    /// is never handed the registry, so it can never be out of date.
    fn skills_offered(&self) -> bool {
        self.real_backend && self.tools && self.skills_enabled && self.skills.has_enabled()
    }

    /// Re-attach the registry after its contents moved — the `/skills` menu
    /// turning a skill on or off, or the per-turn rescan finding (or losing)
    /// one. The handle is shared, so the executor and the listing already saw
    /// the change; this is only about the **tool set**, which is decided when
    /// `with_skills` runs: turning the last skill off has to withdraw the spec
    /// rather than leave a tool that can only fail (`docs/extensions/skills.md`).
    ///
    /// Rebuilds only when that verdict actually flips. Toggling one of five
    /// skills changes nothing about the request's shape, and this runs every
    /// turn — an unconditional rebuild would re-derive the whole backend on
    /// each one for nothing.
    pub(crate) fn refresh_skills(&mut self) {
        if self.skills_offered() != self.skills_attached {
            self.rebuild_current();
        }
    }

    /// Whether a build right now would put the `imagegen` spec on the wire
    /// (`docs/tools/imagegen.md`): tools at all, a real backend, the **Image
    /// generation** row on, and the ChatGPT Codex sign-in stored — whatever
    /// provider the session itself runs on. Also what the skills walk
    /// withholds the seeded `imagegen` skill by.
    pub(crate) fn imagegen_offered(&self) -> bool {
        self.real_backend && self.tools && self.imagegen_enabled && self.chatgpt_signed_in()
    }

    /// Whether a ChatGPT Codex sign-in is stored for the tool to make images
    /// with — the **Image generation** row's availability.
    pub(crate) fn chatgpt_signed_in(&self) -> bool {
        self.imagegen
            .as_ref()
            .is_some_and(|setup| setup.signin.get().is_some())
    }

    /// The `/settings` **Image generation** row (`docs/tools/imagegen.md`): rebuilds
    /// only when the tool set changes, since a rebuild costs the retained
    /// prompt prefix.
    pub(crate) fn set_imagegen(&mut self, enabled: bool) {
        self.imagegen_enabled = enabled;
        if self.imagegen_offered() != self.imagegen_attached {
            self.rebuild_current();
        }
    }

    /// Bring the tool's shared sign-in up to date with the key store — a
    /// `/login` save, a provider reload — so the next call makes its image
    /// with the account just signed in to, without a rebuild.
    pub(crate) fn sync_imagegen_signin(&self) {
        if let Some(setup) = &self.imagegen {
            setup.signin.set(chatgpt_signin_config(
                &self.providers,
                &self.env_file,
                self.temperature,
            ));
        }
    }

    /// Re-check the `imagegen` tool at a turn start: the sign-in brought up
    /// to date, and the backend rebuilt only when that flips whether the tool
    /// is offered — a sign-in mid-session turns it on for the next turn
    /// (`docs/tools/imagegen.md`, `refresh_skills`'s posture).
    pub(crate) fn refresh_imagegen(&mut self) {
        self.sync_imagegen_signin();
        if self.imagegen_offered() != self.imagegen_attached {
            self.rebuild_current();
        }
    }

    /// Re-attach the MCP manager after its connections moved — a server
    /// connected, failed, was disabled or re-authenticated (`docs/extensions/mcp.md`).
    /// The handle is shared (the executor already routes through the live
    /// connections); this is only about the **tool set**, which the backend
    /// takes from the manager when it assembles it, at the build's first read
    /// (`docs/performance/startup.md`) — so it rebuilds only when the offered
    /// wire-name set actually changed (`refresh_skills`'s exact posture,
    /// fingerprinted because the set is a list rather than a bool).
    pub(crate) fn refresh_mcp(&mut self) {
        let Some(manager) = &self.mcp else { return };
        if manager.fingerprint() != self.mcp_fingerprint {
            self.rebuild_current();
        }
    }

    /// The `/settings` **Error retry** knob: how many times a failed request
    /// is retried from here on.
    pub(crate) fn set_max_retries(&mut self, max_retries: u32) {
        self.max_retries = max_retries;
        self.rebuild_current();
    }

    /// The `/settings` **Temperature** knob: `None` sends no `temperature` at
    /// all and leaves it to the provider.
    pub(crate) fn set_temperature(&mut self, temperature: Option<f32>) {
        self.temperature = temperature;
        self.rebuild_current();
    }

    /// The `/settings` **Max tool calls** knob: how many tool rounds a turn may
    /// run, `0` being no limit.
    pub(crate) fn set_max_tool_calls(&mut self, max_tool_calls: usize) {
        self.max_tool_calls = max_tool_calls;
        self.rebuild_current();
    }

    /// The `/settings` **Tool search** knob: whether the MCP tools defer past
    /// the window's budget, always or never (`docs/tools/tool-search.md`).
    /// The rebuild changes the next request's `tools` once, a prefix rewrite
    /// the user asked for, like a `/model` switch.
    pub(crate) fn set_tool_search(&mut self, mode: ToolSearchMode) {
        self.tool_search = mode;
        self.rebuild_current();
    }

    /// Switch to a `/model` picker row: rebuild the backend for the chosen
    /// provider/model and adopt its capabilities, persisting the choice so it
    /// is the default next run. `false` when the config isn't usable (no key) —
    /// the current backend then stands, and the caller says so. What the row
    /// leaves open is probed for: the caller spawns
    /// [`take_probe`](Self::take_probe).
    pub(crate) fn switch_to(
        &mut self,
        provider: &str,
        id: &str,
        thinking: Option<&Thinking>,
        vision: Option<bool>,
        context: Option<u64>,
        service_tiers: Vec<ServiceTier>,
    ) -> bool {
        let mode = requested(thinking);
        // The /fast choice carries across the switch when the new model
        // offers the same tier — codex keeps its configured tier for any
        // model that supports it — and falls back to standard otherwise
        // (docs/llm/fast-mode.md). The picked row may be an older version's,
        // out of the listing cache, so what it offers is asked again.
        let tiers = match self.providers.get(provider) {
            Some(provider) => fast_mode::offered(provider.wire_api, id, service_tiers),
            None => service_tiers,
        };
        let speed = SpeedState::new(tiers, self.active_tier());
        let tier = speed.as_ref().and_then(|s| s.tier.clone());
        let Some(cfg) = self
            .config_for(provider, id, mode, vision, context, tier)
            .filter(ModelConfig::is_usable)
        else {
            return false;
        };
        // Persistent mode comes along only to a model that lists it.
        self.persistent = llm::reasoning::stays_persistent(self.persistent, thinking);
        self.speed_lane = Lane::default();
        self.rebuild(cfg);
        // The picked row names a model the provider serves, so from here on the
        // one-off backends may derive from it.
        self.real_backend = true;
        self.active_provider = Some(provider.to_string());
        self.active_model = id.to_string();
        self.active_vision = vision;
        self.active_context = context;
        self.active_thinking = mode;
        self.active_speed = speed;
        self.speed_known = true;
        // The switch knows its support first-hand — a still-in-flight probe is
        // stale — but for codex's modes, when the row is from a list kept
        // before those were read (docs/llm/persistent-mode.md,
        // docs/llm/ultra.md).
        let unsaid = thinking.is_some_and(|(support, _)| {
            support.owes_codex_modes(self.providers.lists_codex_modes(provider))
        });
        self.queue_probe(provider, id, unsaid);
        self.persisted_selection = Some((provider.to_string(), id.to_string()));
        let selection = ModelSelection::new(provider, id)
            .with_thinking(Some(config::thinking_settings_of(
                thinking.map(|(support, mode)| (support, *mode)),
            )))
            .with_vision(vision)
            .with_context(context)
            .with_speed(SpeedSettings::recorded(true, self.active_speed.as_ref()));
        // This directory's choice from now on — and the last one made
        // anywhere, which is what the next new directory starts with.
        config::save_selection(self.settings_path.as_deref(), &self.project, &selection);
        // …and this session's own, which its rollout records
        // (docs/sessions/session-model.md).
        self.session_selection = Some(selection.with_persistent(self.persistent));
        // A session that ran the offline demo until now — a `/login`, then a
        // pick — has its `startup` still queued: it fires now, on the backend
        // that makes it real (docs/extensions/hooks.md). A no-op for one already real.
        self.fire_session_start();
        true
    }

    /// Bring a resumed conversation back on the model its rollout recorded
    /// (`docs/sessions/session-model.md`): a [`switch_to`](Self::switch_to) minus the
    /// `config.json` write — a resume chooses nothing, and the directory's
    /// entry stays what a *new* session starts on. The recorded thinking
    /// mode, vision and window ride the rebuild; a fact the record never
    /// learned (a session recorded before its probe answered) is probed for
    /// again, the startup rule — the caller spawns
    /// [`take_probe`](Self::take_probe).
    ///
    /// Refused when an environment pin outranks the record (the startup
    /// precedence, `llm::env_outranks`) or when no usable config resolves
    /// for it (the provider is not in the table, or its key is gone); the
    /// session then keeps the model it has.
    pub(crate) fn restore(&mut self, recorded: &ModelSelection) -> Restore {
        if llm::env_outranks(
            self.env_provider.as_deref(),
            self.env_model.as_deref(),
            recorded,
        ) {
            return Restore::Pinned;
        }
        // Its `/fast` state read as what the model offers now, as the
        // startup seed is (docs/llm/fast-mode.md): a conversation recorded
        // before fast mode came to its model gets the command with it.
        let speed = speed_offered(
            &self.providers,
            &recorded.provider,
            &recorded.model,
            recorded.speed.clone(),
        );
        let recorded = &recorded.clone().with_speed(speed);
        // Already on exactly this — the common `--continue` in a directory
        // whose entry the conversation ran on: nothing to rebuild, and a
        // probe still queued for it stays queued rather than being replaced
        // by an identical one. The whole selection is compared, not the
        // pair: a record carrying another Ctrl+T mode still restores.
        if self.session_selection.as_ref() == Some(recorded) {
            return Restore::AlreadyActive;
        }
        // Outer None = support unknown (probe); Some(None) = a known
        // non-reasoner; Some(Some(state)) = seed the Ctrl+T cycle.
        let thinking: Option<Option<Thinking>> = recorded
            .thinking
            .as_ref()
            .map(llm::ThinkingSettings::to_seed);
        let seed = thinking.clone().flatten();
        let mode = requested(seed.as_ref());
        // The recorded `/fast` state the same way (docs/llm/fast-mode.md): the
        // blob's tiers and the tier chosen among them, `None` while the
        // record never learned any — so a conversation switched to fast
        // comes back on it rather than silently at standard speed.
        let speed = recorded.speed.as_ref().and_then(SpeedSettings::to_state);
        let tier = speed.as_ref().and_then(|s| s.tier.clone());
        let Some(cfg) = self
            .config_for(
                &recorded.provider,
                &recorded.model,
                mode,
                recorded.vision,
                recorded.context,
                tier,
            )
            .filter(ModelConfig::is_usable)
        else {
            return Restore::Unusable;
        };
        // The mode the conversation was left in, which its record alone keeps
        // (docs/llm/persistent-mode.md).
        self.persistent = llm::reasoning::stays_persistent(recorded.persistent_mode, seed.as_ref());
        self.speed_lane = Lane::default();
        self.rebuild(cfg);
        self.real_backend = true;
        self.active_provider = Some(recorded.provider.clone());
        self.active_model = recorded.model.clone();
        self.active_vision = recorded.vision;
        self.active_context = recorded.context;
        self.active_thinking = mode;
        self.active_speed = speed;
        self.speed_known = recorded.speed.is_some();
        self.session_selection = Some(recorded.clone().with_persistent(self.persistent));
        // What the record never learned, the probe finds out — the startup
        // rule (docs/llm/reasoning.md, docs/tools/tools.md, docs/llm/fast-mode.md).
        let due = llm::reasoning::probe_due(
            thinking.as_ref(),
            self.providers.lists_codex_modes(&recorded.provider),
        ) || recorded.vision.is_none()
            || recorded.speed.is_none()
            || self
                .providers
                .get(&recorded.provider)
                .is_some_and(Provider::facts_move);
        self.queue_probe(&recorded.provider, &recorded.model, due);
        Restore::Restored(seed)
    }

    /// The session's own selection, for the rollout's `model` record
    /// (`docs/sessions/session-model.md`); `None` on the dummy.
    pub(crate) fn session_selection(&self) -> Option<&ModelSelection> {
        self.session_selection.as_ref()
    }

    /// Rebind the *next* turn's backend to the level and the modes the
    /// conversation runs in (`App::thinking`), where its requests ask for
    /// another: a level was chosen or `/persistent` switched, or another
    /// conversation took the place of the one that was in them
    /// (`docs/llm/persistent-mode.md`, `docs/llm/ultra.md`). The running turn
    /// streams on its own thread, untouched (the `/model` pattern). The
    /// session's own record says where they are now, so a resume comes back
    /// there; what a new session starts on is [`persist`](Self::persist)'s.
    /// A no-op for a model with no levels, and for the dummy, which has no
    /// request to carry one.
    pub(crate) fn follow(&mut self, thinking: Option<&ThinkingState>) {
        let Some(state) = thinking.filter(|_| self.real_backend) else {
            return;
        };
        let asked = Some(state.requested());
        if self.active_thinking != asked || self.persistent != state.persistent {
            self.active_thinking = asked;
            self.persistent = state.persistent;
            self.rebuild_current();
        }
        self.session_selection = self.session_selection.take().map(|selection| {
            selection
                .with_level(state.mode)
                .with_persistent(state.persistent)
        });
    }

    /// Rebind the *next* turn's backend so a `/fast` selection rides its
    /// request (`docs/llm/fast-mode.md`) — [`follow`](Self::follow)'s twin. The running
    /// turn streams on its own thread, untouched by a tier turned on; one
    /// turned **off** reaches its next request through the lane, since each
    /// is billed at the tier's rate. `tier` is the selected tier's wire id,
    /// `None` for standard; a model listing no tier has no state to move and
    /// is left alone.
    pub(crate) fn rebind_speed(&mut self, tier: Option<String>) {
        if !self.real_backend {
            return; // nothing to rebind: the dummy has no request to carry a tier
        }
        let Some(speed) = self.active_speed.as_mut() else {
            return;
        };
        speed.tier = tier;
        if speed.tier.is_some() {
            self.speed_lane.open();
        } else {
            self.speed_lane.close();
        }
        if let Some(provider) = self.active_provider.clone()
            && let Some(cfg) = self
                .config_for(
                    &provider,
                    &self.active_model.clone(),
                    self.active_thinking,
                    self.active_vision,
                    self.active_context,
                    self.active_tier(),
                )
                .filter(ModelConfig::is_usable)
        {
            self.rebuild(cfg);
        }
    }

    /// Persist what the user just `chosen` of the model in use beside it, or,
    /// for `None`, what a listing just said of it. Only writes onto the pair
    /// `config.json` already records for this directory: an env-overridden
    /// selection never writes back (env always wins, never sticks), so
    /// persisting its thinking would hijack the saved default. And only that
    /// much, since the entry is what a new session starts on: the level and the
    /// speed a conversation came back at are its own
    /// (`Settings::record_capabilities`). The session's own record follows
    /// whole either way (`docs/sessions/session-model.md`): a resumed
    /// conversation on a model other than the entry's still keeps its facts
    /// fresh in its rollout.
    pub(crate) fn persist(
        &mut self,
        thinking: Option<&ThinkingState>,
        chosen: Option<ModelChoice>,
    ) {
        if !self.real_backend {
            return; // the dummy has no selection to describe
        }
        let Some(provider) = self.active_provider.clone() else {
            return;
        };
        let selection = ModelSelection::new(&provider, &self.active_model)
            .with_thinking(Some(config::thinking_settings_of(
                thinking.map(|state| (&state.support, state.mode)),
            )))
            .with_vision(self.active_vision)
            .with_context(self.active_context)
            // Nothing at all while the tiers are still unknown — the empty
            // blob would stop the next launch's probe
            // (`SpeedSettings::recorded`, docs/llm/fast-mode.md).
            .with_speed(SpeedSettings::recorded(
                self.speed_known,
                self.active_speed.as_ref(),
            ));
        if self
            .persisted_selection
            .as_ref()
            .is_some_and(|(p, m)| *p == provider && *m == self.active_model)
        {
            config::save_capabilities(
                self.settings_path.as_deref(),
                &self.project,
                &selection,
                chosen,
            );
        }
        self.session_selection = Some(selection.with_persistent(self.persistent));
    }

    /// Apply a capability probe's answer for `provider` (`docs/llm/reasoning.md`,
    /// `docs/tools/tools.md`): read the active model's record, adopt its reasoning /
    /// vision / context, and rebind the next turn's backend when that changes
    /// what a request looks like. `known` is the thinking state the session
    /// holds (`App::thinking`): the mode chosen in it outlives a fresh ladder
    /// that still offers it (`llm::reasoning::after_probe`). Returns the
    /// thinking state for `App`, which the caller then
    /// [`persist`](Self::persist)s, so later startups seed from the file
    /// instead of probing — or `None` with nothing touched where the answer is
    /// no news: for a provider that is no longer active, or exactly what the
    /// session has recorded and holds, as a local server's is after most turns.
    ///
    /// A listing that **does not name the model** — an alias the provider
    /// resolves, a model since delisted — says nothing about it, so what the
    /// session already knows of its ladder, its sight, its window and its
    /// tiers stands. The probe now also runs for a state that was known
    /// (`docs/slash-commands/effort.md` *An older file learns them once*), and reading
    /// "not listed" as "has none of these" would cost such a model its
    /// Ctrl+T ladder and its context gauge.
    pub(crate) fn apply_probe(
        &mut self,
        provider: &str,
        models: &[ModelEntry],
        known: Option<Thinking>,
    ) -> Option<Option<Thinking>> {
        if self.active_provider.as_deref() != Some(provider) {
            return None;
        }
        let read = self
            .session_selection
            .as_ref()
            .and_then(|selection| selection.thinking.as_ref())
            .map(llm::ThinkingSettings::to_seed);
        let entry = models.iter().find(|m| m.id == self.active_model);
        // A llama.cpp router's record of a model at rest says nothing of its
        // thinking, and still names the window and the sight it will have.
        let thinking = match entry.map(|entry| entry.reasoning.clone()) {
            Some(record) if llm::reasoning::stands(read.as_ref(), record.as_ref()) => known.clone(),
            record => llm::reasoning::after_probe(known.clone(), record),
        };
        // A record silent on a fact takes nothing back: LM Studio names a
        // window only while the model is loaded.
        let vision = entry.and_then(|entry| entry.vision).or(self.active_vision);
        let context = entry
            .and_then(|entry| entry.context)
            .or(self.active_context);
        // The listed speed tiers, keeping the current /fast choice only when
        // the record still offers it (docs/llm/fast-mode.md).
        let speed = match entry {
            Some(entry) => SpeedState::new(entry.service_tiers.clone(), self.active_tier()),
            None => self.active_speed.clone(),
        };
        // Persistent mode goes with a record that no longer lists it, as the
        // tier does.
        let persistent = llm::reasoning::stays_persistent(self.persistent, thinking.as_ref());
        let learned = ModelSelection::new(provider, &self.active_model)
            .with_thinking(Some(config::thinking_settings_of(
                thinking.as_ref().map(|(support, mode)| (support, *mode)),
            )))
            .with_vision(vision)
            .with_context(context)
            .with_speed(SpeedSettings::recorded(true, speed.as_ref()))
            .with_persistent(persistent);
        // What the model is told in persistent mode is in no record, so what
        // the session holds is compared as well (docs/llm/persistent-mode.md).
        if self.session_selection.as_ref() == Some(&learned) && thinking == known {
            return None;
        }
        let tier = speed.as_ref().and_then(|s| s.tier.clone());
        // Rebind when something actually changes a request, whichever way it
        // moved — a server restarted with other abilities gains and loses
        // them alike: a thinking mode to ride it, or one it no longer takes;
        // a known-blind model whose attachments must degrade, or one that
        // sees again (Some(true)/None both attach — nothing to rebind for
        // between them); a selected tier or persistent mode the record no
        // longer lists; or — on the one wire that sends it — a window now known
        // (docs/providers/ollama.md). A new window
        // also moves `auto` tool search's budget: MCP servers that connected
        // first were split against the 10,000-token cap alone
        // (docs/tools/tool-search.md *When tools defer*).
        let splits_again = self.tool_search.splits_again(
            self.env_context_window.is_some(),
            self.active_context,
            context,
        );
        let window_matters =
            (context.is_some() && self.wire_sends_context(provider)) || splits_again;
        let tier_dropped = tier != self.active_tier();
        let mode = requested(thinking.as_ref());
        let blind = |vision: Option<bool>| vision == Some(false);
        let mode_dropped = persistent != self.persistent;
        self.persistent = persistent;
        if (mode != self.active_thinking
            || blind(vision) != blind(self.active_vision)
            || window_matters
            || tier_dropped
            || mode_dropped)
            && let Some(cfg) = self
                .config_for(
                    provider,
                    &self.active_model.clone(),
                    mode,
                    vision,
                    context,
                    tier,
                )
                .filter(ModelConfig::is_usable)
        {
            self.rebuild(cfg);
        }
        self.active_vision = vision;
        self.active_context = context;
        self.active_thinking = mode;
        self.active_speed = speed;
        self.speed_known = true;
        Some(thinking)
    }

    /// The one-off **tools-free** backend a `/compact` turn runs on (codex
    /// sends the summarize request with no tools): the summarizer's **own**
    /// system prompt (`context::COMPACT_SYSTEM_PROMPT`), never the agent's
    /// persona, environment and scratchpad blocks, and no background-notice
    /// injection. See `docs/context/compact.md` and `docs/context/background-compaction.md`
    /// *What the summarizer reads*.
    ///
    /// `None` whenever the session itself isn't talking to a real model — the
    /// dummy, `ALTER_ZERO_DUMMY`, or the stalled test backend — and the caller
    /// then falls back to the session backend (the dummy scripts a text-only
    /// canned summary). That single [`Self::real_backend`] check is load-bearing:
    /// gating on a *usable config* instead only proved a key had resolved, so a
    /// configured provider with no model selected summarized against
    /// `dummy_model_name` and failed the turn with an HTTP error.
    pub(crate) fn compact_backend(
        &self,
        thinking: Option<ThinkingMode>,
        auto: bool,
    ) -> Option<LlmBackend> {
        if !self.real_backend {
            return None;
        }
        self.active_provider
            .as_deref()
            .and_then(|provider| {
                self.config_for(
                    provider,
                    &self.active_model,
                    thinking,
                    self.active_vision,
                    self.active_context,
                    self.active_tier(),
                )
            })
            .filter(ModelConfig::is_usable)
            .map(|cfg| {
                let model = cfg.model.clone();
                let mut backend = LlmBackend::configure(
                    cfg,
                    Some(alter_zero::context::COMPACT_SYSTEM_PROMPT.to_string()),
                    /*tools_enabled=*/ false,
                )
                // The summary runs at the session's speed, and stops with it
                // (docs/llm/fast-mode.md).
                .with_speed_lane(&self.speed_lane);
                // The compact events (docs/extensions/hooks.md): PreCompact's context
                // becomes extra summarization instructions, PostCompact hears
                // the summary — via the wrapper, so the ordinary session
                // events (UserPromptSubmit, Stop, the source drain) can never
                // fire for a summarization turn.
                if let Some(inner) = self
                    .hooks
                    .as_ref()
                    .and_then(|setup| setup.command_hooks(&model))
                {
                    backend = backend.with_hooks(std::sync::Arc::new(
                        alter_zero::llm::hooks::CompactHooks::new(inner, auto),
                    ));
                }
                backend
            })
    }

    // ----- the `/model` fetch and the `/login` key write -----

    /// Plan a `/model` round at `now` (Unix seconds): for **every**
    /// configured provider, what the picker shows of it at once — its kept
    /// listing, unless that was read from somewhere else — and what is done
    /// about its list (`llm::model_cache::plan`, `docs/llm/model-cache.md`): a
    /// fetch already out for it from the same source is waited on, a fresh
    /// kept list is left as it is unless `force` (Ctrl+R) says ask anyway,
    /// and anything else — a stale list, a server the user runs, nothing
    /// kept — starts a fetch, superseding one out from another source.
    /// Empty when no provider is configured, and the caller points the user
    /// at `/login` instead. The fetches run in parallel and outlive the
    /// picker; the picker merges each as it lands.
    pub(crate) fn model_round(&mut self, now: i64, force: bool) -> ModelRound {
        let dir = config::model_cache_dir();
        // Every provider with a resolving credential — a pasted key *or* a
        // subscription's stored token. `provider_choices` answers a different
        // question (which providers `/login` offers a key field for), and
        // fetching from that list would leave a signed-in GitHub Copilot with
        // no models in the picker at all (`docs/providers/copilot.md`).
        let mut round = ModelRound {
            loads: Vec::new(),
            jobs: Vec::new(),
        };
        for choice in config::all_provider_choices(&self.providers, &self.env_file)
            .into_iter()
            .filter(|c| c.configured)
        {
            let cfg = self.config_for(&choice.id, &self.active_model, None, None, None, None);
            // No config, no source: its fetch reports why, as it always did.
            let source = cfg
                .as_ref()
                .map(llm::model_cache::listing_source)
                .unwrap_or_default();
            let self_hosted = cfg.as_ref().is_some_and(llm::model_cache::is_self_hosted);
            let kept = dir.as_deref().filter(|_| cfg.is_some()).and_then(|dir| {
                let listing = config::load_model_listing(dir, &choice.id)?;
                let freshness = llm::model_cache::freshness(
                    &listing,
                    &source,
                    env!("CARGO_PKG_VERSION"),
                    now,
                    self_hosted,
                );
                (freshness != Freshness::Unusable).then_some((listing, freshness))
            });
            // A fetch out that this open will not wait on is retired, so it
            // cannot land over the list kept here instead.
            let out = self.fetch_ledger.await_or_retire(&choice.id, &source, now);
            let plan = llm::model_cache::plan(kept.as_ref().map(|(_, f)| *f), out, force);
            if plan == FetchPlan::Start {
                let (ticket, cancel) = self.fetch_ledger.issue(&choice.id, &source, now);
                round.jobs.push(ModelFetchJob {
                    provider: choice.id.clone(),
                    ticket,
                    cfg,
                    cancel,
                });
            }
            let (listed_at, models) = kept.map_or((None, Vec::new()), |(listing, _)| {
                (Some(listing.fetched_at), listing.models)
            });
            round.loads.push(ProviderLoad {
                id: choice.id,
                name: choice.name,
                source,
                listed_at,
                models,
                fetch: plan != FetchPlan::Keep,
            });
        }
        round
    }

    /// The signed-in subscriptions the `/usage` page reads (`docs/slash-commands/usage.md`):
    /// every provider `/login` lists under *Sign in with an account* whose stored
    /// credential resolves, by name, each with the config its read resolves
    /// its credential through, its own usage page — and whether it is the
    /// one the session is running on, which the dummy never is.
    pub(crate) fn usage_targets(&self) -> Vec<(UsageTarget, ModelConfig)> {
        let mut targets: Vec<(UsageTarget, ModelConfig)> =
            config::subscription_choices(&self.providers, &self.env_file)
                .into_iter()
                .filter(|choice| choice.configured)
                .filter_map(|choice| {
                    let cfg =
                        self.config_for(&choice.id, &self.active_model, None, None, None, None)?;
                    let in_use = self.real_backend
                        && self.active_provider.as_deref() == Some(choice.id.as_str());
                    Some((
                        UsageTarget {
                            provider: choice.id,
                            name: choice.name,
                            in_use,
                            dashboard: llm::usage::dashboard_url(cfg.auth).map(str::to_string),
                        },
                        cfg,
                    ))
                })
                .collect();
        targets.sort_by_key(|(target, _)| target.name.to_lowercase());
        targets
    }

    /// A `/model` fetch landed: the source it read when it is still its
    /// provider's live fetch (the ticket closes), else `None` — superseded
    /// by a newer fetch, or retired by a `/login` save — and its answer is
    /// neither kept nor shown (`docs/llm/model-cache.md`).
    pub(crate) fn settle_model_fetch(&mut self, provider: &str, ticket: u64) -> Option<String> {
        self.fetch_ledger.settle(provider, ticket)
    }

    /// Cancel every `/model` fetch still out — the app is quitting. Closing
    /// the picker does not: a fetch outlives it, its list kept when it lands.
    pub(crate) fn cancel_model_fetches(&mut self) {
        self.fetch_ledger.cancel_all();
    }

    /// The answer to the probe sent in `round` arrived: clear the gate and
    /// say whether it is the one being waited for. An earlier round's leaves
    /// the gate to the probe still out.
    pub(crate) fn settle_probe(&mut self, round: u64) -> bool {
        let awaited = round == self.probe_round;
        if awaited {
            self.probe_pending = false;
        }
        awaited
    }

    /// Persist an API key to the `.env` store and refresh the in-memory copy,
    /// so the next `/model` fetch or switch resolves it immediately. The value
    /// never enters the process env — `set_var` is `unsafe`, which this crate
    /// forbids. `Err` carries the message the caller shows.
    pub(crate) fn save_api_key(&mut self, env_var: &str, key: &str) -> Result<(), String> {
        let Some(path) = self.env_file_path.as_deref() else {
            return Err(
                "No credential file configured — set ALTER_ZERO_ENV_FILE or ALTER_ZERO_CONFIG_DIR"
                    .into(),
            );
        };
        let updated = EnvFile::update(path, env_var, key)
            .map_err(|e| format!("Couldn't write {}: {e}", path.display()))?;
        let stale = config::providers_reading(&self.providers, env_var);
        self.credentials_changed(EnvFile::parse(&updated), &stale);
        Ok(())
    }

    /// A picker must distinguish a missing file from one we cannot read.
    pub(crate) fn logout_choices(&mut self) -> Result<Vec<LogoutChoice>, String> {
        if let Some(path) = &self.env_file_path {
            self.env_file = match std::fs::read_to_string(path) {
                Ok(text) => EnvFile::parse(&text),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => EnvFile::default(),
                Err(e) => return Err(format!("Couldn't read {}: {e}", path.display())),
            };
        }
        let mut rows = LogoutChoice::from_providers(&self.providers, &self.env_file, |var| {
            std::env::var(var).is_ok_and(|value| !value.is_empty())
        });
        // The row the session's real model runs on says so, and its question
        // warns of the switch to the offline demo (docs/providers/logout.md).
        let active = self.active_provider.clone().filter(|_| self.real_backend);
        for row in &mut rows {
            row.in_use = active
                .as_ref()
                .is_some_and(|id| self.signed_in_by(row).contains(id));
        }
        Ok(rows)
    }

    /// The providers `choice`'s credential signs in: every provider reading
    /// its variable, or, for the shared key, those that take it and have no
    /// key of their own. What a sign-out retires and what "in use" is checked against,
    /// so the row and the sign-out never disagree.
    fn signed_in_by(&self, choice: &LogoutChoice) -> Vec<String> {
        if choice.env_var == "ALTER_ZERO_API_KEY" {
            self.providers
                .ids()
                .into_iter()
                .filter(|id| config::takes_shared_key(&self.providers, id))
                .filter(|id| {
                    let key = self.key_env(id);
                    key == choice.env_var
                        || !LogoutChoice::variables(&key)
                            .any(|var| config::resolve_env(&self.env_file, var).is_some())
                })
                .collect()
        } else {
            config::providers_reading(&self.providers, &choice.env_var)
        }
    }

    /// Remove the confirmed entries together. Return whether the session
    /// fell back to the offline demo, so the caller resets the footer too.
    pub(crate) fn logout(&mut self, choice: &LogoutChoice) -> Result<bool, String> {
        let path = self
            .env_file_path
            .as_deref()
            .ok_or("No credential file configured")?;
        let keys: Vec<_> = LogoutChoice::variables(&choice.env_var).collect();
        let updated = self
            .env_file
            .remove(path, &keys)
            .map_err(|e| format!("Couldn't update {}: {e}", path.display()))?
            .ok_or("Sign-in changed — reopen /logout and try again")?;
        // A generic key is shared only by providers without a key of
        // their own. Never send a turn to an unrelated fallback account.
        let stale = self.signed_in_by(choice);
        // The shell's copy keeps the session signed in, and may present
        // what the saved one rotated into: that chain stays.
        let exported = choice
            .exported
            .as_deref()
            .and_then(|var| std::env::var(var).ok())
            .filter(|value| !value.is_empty());
        for auth in stale.iter().filter_map(|id| self.subscription_auth(id)) {
            for key in &choice.saved {
                let Some(token) = self.env_file.get(key) else {
                    continue;
                };
                if auth == AuthScheme::MetaMuse {
                    // Meta holds its cache lock across the mint request.
                    let (identity, kept) = (token.to_owned(), exported.clone());
                    std::thread::spawn(move || {
                        llm::auth::forget_removed(auth, &identity, kept.as_deref());
                    });
                } else {
                    llm::auth::forget_removed(auth, token, exported.as_deref());
                }
            }
        }
        let active = self.real_backend
            && self
                .active_provider
                .as_ref()
                .is_some_and(|id| stale.contains(id));
        self.credentials_changed(updated, &stale);
        if active {
            if choice.exported.is_some() {
                self.rebuild_current();
            } else {
                self.use_offline_demo();
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Invalidate both kept and in-flight listings built for the old
    /// account or server (docs/llm/model-cache.md).
    fn credentials_changed(&mut self, updated: EnvFile, stale: &[String]) {
        self.env_file = updated;
        for provider in stale {
            self.fetch_ledger.retire(provider);
        }
        if let Some(dir) = config::model_cache_dir() {
            config::forget_model_listings(&dir, stale);
        }
        self.sync_imagegen_signin();
    }

    /// Drop the backend that owns the key, including all one-off request
    /// capabilities. Leave the directory's saved selection untouched.
    fn use_offline_demo(&mut self) {
        self.backend = offline_backend(&DemoParts {
            scratchpad: self
                .hooks
                .as_ref()
                .and_then(|hooks| hooks.scratchpad_dir.as_deref()),
            agents: &self.agents,
            steer: &self.steer,
            registry: &self.registry,
            skills: &self.skills,
            mcp: self.mcp.as_ref(),
            ask: self.ask.as_ref(),
            permissions: self.permissions.as_ref(),
        });
        self.real_backend = false;
        self.active_provider = None;
        self.active_model = self.backend.model_name();
        self.active_vision = None;
        self.active_context = None;
        self.active_thinking = None;
        self.persistent = false;
        self.active_speed = None;
        self.speed_known = false;
        self.session_selection = None;
        self.skills_attached = false;
        self.imagegen_attached = false;
        self.probe_pending = false;
        self.probe = None;
    }
}

/// What [`ModelSession::restore`] did about a resumed conversation's
/// recorded model (`docs/sessions/session-model.md`).
pub(crate) enum Restore {
    /// The session now runs the record; the Ctrl+T seed for `App` (`None`
    /// = the model has no thinking, or its support is still unknown and a
    /// probe is queued).
    Restored(Option<Thinking>),
    /// The session was already running exactly the record — nothing was
    /// rebuilt, and nothing needs syncing.
    AlreadyActive,
    /// An environment pin outranks the record — the session keeps the
    /// pinned model, silently: the pin is the user's own doing.
    Pinned,
    /// No usable config resolves for the record — the session keeps the
    /// model it has, and the caller says why.
    Unusable,
}

/// What a resume did about the recorded model
/// ([`Session::restore_session_model`], `docs/sessions/session-model.md`).
pub(crate) struct ModelRestore {
    /// The session now runs the record — what the recorder is told, so a
    /// record it could not honour is kept rather than overwritten by the
    /// fallback.
    pub(crate) honoured: bool,
    /// Why it could not — the toast the caller raises **last**, so the
    /// actionable failure outranks the checkpoint confirmation it would
    /// otherwise share the row with.
    pub(crate) failure: Option<String>,
}

/// Build a session [`LlmBackend`] with the **full shared attachment set** —
/// Everything the boundary knows about the user's lifecycle hooks
/// (`docs/extensions/hooks.md`), held so that **every** backend rebuild re-attaches them —
/// the registries' pattern, and for the same reason: a rebuild that dropped
/// them would silently stop guarding for the rest of the session.
///
/// The *sink* is built per rebuild rather than stored, because a payload
/// carries the model name and a `/model` switch must not leave a stale one on
/// the wire.
#[derive(Debug, Clone)]
pub(crate) struct HookSetup {
    /// The parsed `hooks.json`.
    pub(crate) file: std::sync::Arc<alter_zero::hooks::HooksFile>,
    /// The session's startup id — the payload's `session_id` until the
    /// recorder publishes the conversation's (which is this same id for a
    /// fresh session's first conversation, `docs/extensions/hooks.md`).
    pub(crate) session_id: String,
    /// Where handlers run.
    pub(crate) cwd: std::path::PathBuf,
    /// What `*_PROJECT_DIR` points at: the project root
    /// (`trust::hooks_project_dir`), the `cwd` outside a repository.
    pub(crate) project_dir: std::path::PathBuf,
    /// The tty-detach helper, so a hook child is severed from the terminal
    /// like every other shell child (`docs/tools/tty-detach.md`).
    pub(crate) detach_helper: Option<std::path::PathBuf>,
    /// The `/settings` **Hooks** row. `false` attaches nothing, so toggling it
    /// off mid-session genuinely stops running them.
    pub(crate) enabled: bool,
    /// The live handles — the gate (a Ctrl+T cycle reaches the very next
    /// payload), the conversation the recorder publishes, the queued and the
    /// background SessionStart, and the synthetic-turn mark — shared into
    /// every sink built, surviving each rebuild (`docs/extensions/hooks.md`).
    pub(crate) handles: alter_zero::llm::hooks::HookHandles,
    /// The session's scratchpad, for the payloads' `scratchpad_dir` — `None`
    /// when the session has none (`docs/tools/scratchpad.md`).
    pub(crate) scratchpad_dir: Option<std::path::PathBuf>,
    /// The user's home, which a refused call's cell names its hook's
    /// `hooks.json` from — `~/.alter-zero/hooks.json`, as the startup review
    /// names it (`docs/extensions/hooks.md` *What the user sees*).
    pub(crate) home: Option<std::path::PathBuf>,
}

impl HookSetup {
    /// The sink for a backend answering as `model`, or `None` when hooks are
    /// switched off (or the file had nothing runnable).
    fn sink(&self, model: &str) -> Option<std::sync::Arc<dyn alter_zero::llm::hooks::HookSink>> {
        self.command_hooks(model).map(|hooks| {
            std::sync::Arc::new(hooks) as std::sync::Arc<dyn alter_zero::llm::hooks::HookSink>
        })
    }

    /// The concrete sink [`sink`](Self::sink) wraps — what the compact turn
    /// wraps in its own `CompactHooks` instead and the boundary fires its
    /// session events on (`docs/extensions/hooks.md`) — so they can never build
    /// different payloads.
    pub(crate) fn command_hooks(
        &self,
        model: &str,
    ) -> Option<alter_zero::llm::hooks::CommandHooks> {
        if !self.enabled {
            return None;
        }
        let context = alter_zero::hooks::HookContext {
            session_id: self.session_id.clone(),
            // Resolved live per payload from the shared cell / the gate —
            // these are only the fall-backs when neither handle answers.
            transcript_path: None,
            cwd: self.cwd.display().to_string(),
            model: model.to_string(),
            permission_mode: None,
            agent_id: None,
            agent_type: None,
            scratchpad_dir: self
                .scratchpad_dir
                .as_ref()
                .map(|dir| dir.display().to_string()),
        };
        alter_zero::llm::hooks::CommandHooks::new(
            std::sync::Arc::clone(&self.file),
            context,
            self.detach_helper.clone(),
            self.cwd.clone(),
            self.handles.clone(),
        )
        .map(|hooks| {
            hooks
                .with_project_dir(self.project_dir.clone())
                .with_home(self.home.clone())
        })
    }
}

/// The speed blob `recorded` for `model` on `provider`, read as what the model
/// offers now on that provider's wire (`SpeedSettings::resolved`,
/// `docs/llm/fast-mode.md` *Where the state comes from*).
fn speed_offered(
    providers: &llm::ProvidersFile,
    provider: &str,
    model: &str,
    recorded: Option<SpeedSettings>,
) -> Option<SpeedSettings> {
    match providers.get(provider) {
        Some(provider) => SpeedSettings::resolved(recorded, provider.wire_api, model),
        None => recorded,
    }
}

/// The ChatGPT Codex sign-in as a config the `imagegen` tool can mint with
/// (`docs/tools/imagegen.md`) — `None` while no token is stored under the
/// provider's own variable.
fn chatgpt_signin_config(
    providers: &llm::ProvidersFile,
    env_file: &llm::EnvFile,
    temperature: Option<f32>,
) -> Option<ModelConfig> {
    let provider = config::chatgpt_signin_id(providers, env_file)?;
    config::model_config_for(
        providers,
        env_file,
        &provider,
        alter_zero::llm::imagegen::IMAGE_MODEL,
        temperature,
        None,
        None,
        None,
        None,
    )
    .filter(ModelConfig::is_usable)
}

/// the background-shell registry, the subagent registry (enabling the `agent`
/// tool), and the permission gate. Every backend (re)build in the session goes
/// through this: the initial pick and each rebind (a `/model` switch, a
/// Ctrl+T thinking change, the startup probe) alike — a rebuild that
/// attached only part of the set silently lost the `agent` tool and stopped
/// asking permission for the rest of the session (the bug this helper fixes).
#[allow(clippy::too_many_arguments)] // a flat list of the knobs a build needs
fn session_backend(
    cfg: ModelConfig,
    system_prompt: Option<String>,
    prompt_context: Option<String>,
    tools: bool,
    max_retries: u32,
    max_tool_calls: usize,
    tool_search: ToolSearchMode,
    registry: &BackgroundRegistry,
    agents: &AgentRegistry,
    steer: &alter_zero::steer::SteerQueue,
    compaction: &alter_zero::compaction::CompactionSlot,
    native_levels: &alter_zero::llm::tool_search::NativeLevels,
    speed_lane: &Lane,
    classifier_log: &ClassifierLog,
    permissions: Option<&PermissionGate>,
    ask: Option<&alter_zero::ask::AskGate>,
    tasks: &alter_zero::tasks::TaskRegistry,
    skills: Option<&alter_zero::skills::SkillRegistry>,
    subagents: &alter_zero::subagents::SubagentRegistry,
    mcp: Option<&alter_zero::llm::mcp::McpManager>,
    hooks: Option<&HookSetup>,
    round_budget: Option<&alter_zero::llm::agent::RoundBudget>,
    imagegen: Option<&alter_zero::llm::imagegen::ImagegenSetup>,
) -> LlmBackend {
    // Captured before `configure` consumes the config: the hooks payload
    // names the model that is about to answer (docs/extensions/hooks.md).
    let model = cfg.model.clone();
    // `configure` rather than `with_system_prompt`: the tool toggle is the
    // `/settings` **Tools** knob now (seeded from `ALTER_ZERO_TOOLS`), so it
    // is passed in rather than re-read from the environment per build
    // (`docs/config/settings.md`).
    let mut backend = LlmBackend::configure(cfg, system_prompt, tools)
        .with_max_retries(max_retries)
        .with_max_tool_calls(max_tool_calls)
        // The **Tool search** row, before the MCP tools attach: whether
        // their schemas wait for a search (docs/tools/tool-search.md).
        .with_tool_search(tool_search)
        // …and how far refusals stepped loading them natively, kept over
        // every rebuild (docs/tools/tool-search.md *When a wire refuses*).
        .with_native_levels(native_levels)
        // …and whether its requests may go at their speed tier, shared with
        // the turn this build replaces (docs/llm/fast-mode.md).
        .with_speed_lane(speed_lane)
        // What a review is told of the conversation, kept over every rebuild
        // (docs/tools/permissions.md *Where the context comes from*).
        .with_classifier_log(classifier_log.clone())
        // The runtime half of the prompt, for a subagent definition whose
        // body replaces the persona (docs/agents/subagents.md).
        .with_prompt_context(prompt_context)
        .with_background(registry.clone())
        .with_agents(agents.clone())
        // The subagent definitions the `agent` tool's types come from
        // (docs/agents/subagents.md) — the shared handle, so the per-turn rescan
        // reaches this backend without a rebuild.
        .with_subagents(subagents.clone())
        // The mid-turn message queue (docs/input/queue.md): every build drains the
        // same one, so a message queued against the turn a `/model` switch
        // replaced still reaches its successor.
        .with_steer(steer.clone())
        // Background compaction's slot (docs/context/background-compaction.md): the
        // turn checks it at every round top — the main session's alone, a
        // subagent's loop never sees it.
        .with_compaction(compaction.clone())
        // The shared task list (docs/tools/task-tools.md): enables the four task
        // tools — always attached; the checklist is the session's, so every
        // rebuild re-binds the same registry.
        .with_tasks(tasks.clone());
    // Only the interactive session answers questions and goal requests
    // (docs/tools/ask.md, docs/slash-commands/goal.md). Both stay available
    // when permission prompts are disabled.
    if let Some(ask) = ask {
        backend = backend.with_ask(ask.clone()).with_goals();
    }
    // A headless run's reply budget (`--max-turns`, docs/cli/headless.md): every
    // request the lead sends counts against it, over every rebuild.
    if let Some(budget) = round_budget {
        backend = backend.with_round_budget(budget.clone());
    }
    // The discovered skills (docs/extensions/skills.md): enables the `skill` tool, and
    // rides every rebuild so a `/model` switch keeps them. `None` is the
    // `/settings` **Skills** row off; an empty registry attaches nothing.
    if let Some(skills) = skills {
        backend = backend.with_skills(skills.clone());
    }
    // The `imagegen` tool (docs/tools/imagegen.md): images made with the ChatGPT
    // Codex sign-in, whatever provider answers — attached while it is stored,
    // and `refresh_imagegen` re-runs this build when that changes.
    if let Some(setup) = imagegen {
        backend = backend.with_imagegen(setup.clone());
    }
    // The MCP servers' tools (docs/extensions/mcp.md): one `mcp__server__tool` spec per
    // connected server's tool — a manager with nothing connected attaches
    // nothing, and `refresh_mcp` re-runs this build when that changes.
    if let Some(manager) = mcp {
        backend = backend.with_mcp(manager.clone());
    }
    // The tool-permission gate (docs/tools/permissions.md) — absent when
    // `ALTER_ZERO_PERMISSIONS` is falsy, and every tool then runs unasked.
    if let Some(gate) = permissions {
        backend = backend.with_permissions(gate.clone());
    }
    // The user's lifecycle hooks (docs/extensions/hooks.md). Built here, per rebuild, so
    // the payload's `model` is whatever is about to answer — a `/model` switch
    // cannot leave a stale name on the wire. `None` (no file, nothing runnable
    // in it, or the `/settings` **Hooks** row off) leaves the backend's no-op
    // sink in place and costs nothing.
    if let Some(sink) = hooks.and_then(|setup| setup.sink(&model)) {
        backend = backend.with_hooks(sink);
    }
    // The user's secrets (docs/slash-commands/secrets.md) ride the shell registry every
    // runner already shares, so every rebuild re-attaches the one store and
    // a `/secrets` save reaches the next tool call without a rebuild.
    if let Some(secrets) = registry.secrets() {
        backend = backend.with_secrets(secrets.clone());
    }
    backend
}

/// A capability probe of `provider`'s listing for `model`, sent in `round`:
/// the config a request would use, with none of the facts it is to find out.
fn probe_of(
    providers: &ProvidersFile,
    env_file: &EnvFile,
    provider: &str,
    model: &str,
    temperature: Option<f32>,
    round: u64,
) -> Probe {
    Probe {
        round,
        provider: provider.to_string(),
        cfg: config::model_config_for(
            providers,
            env_file,
            provider,
            model,
            temperature,
            None,
            None,
            None,
            None,
        ),
    }
}

// ===== the loop's `/model`, `/login`, Ctrl+T and probe arms =====

impl Session<'_> {
    /// Push the active backend's identity into `App`: the footer's model name,
    /// the system prompts the Ctrl+D view shows, and the context-window gauge.
    /// Run after any switch that changes which model answers.
    pub(crate) fn sync_backend_info(&mut self) {
        let name = self.models.model_name();
        self.app.set_session_info(name, self.cwd_display.clone());
        let provider = self.models.serving_provider().map(str::to_string);
        self.app.set_model_provider(provider);
        // The backend's system prompt rides into App so the Ctrl+D view shows the
        // whole context window (docs/context/context.md). None for the dummy. The
        // subagent variant (the main prompt + the subagent note) rides beside it
        // so an agent session view's Ctrl+D shows what a launched agent is
        // actually sent (docs/agents/agent-tool.md).
        let prompt = self.models.backend().system_prompt();
        self.app.set_system_prompt(prompt);
        // The classifier's rubric rides beside it for the Ctrl+D classifier
        // page (docs/tools/permissions.md). None for the dummy, which has no
        // classifier.
        let classifier_prompt = self.models.backend().classifier_system_prompt();
        self.app.set_classifier_system_prompt(classifier_prompt);
        self.sync_agent_view_context();
        // The footer gauge + auto-compact window (docs/context/compact.md).
        let window = self.models.context_window();
        self.app.set_context_window(window);
        // The skill listing is budgeted off that same window (1% of it, in
        // characters), so it is re-rendered here rather than once at startup:
        // a `/model` switch to a roomier model widens the listing with it.
        self.sync_listings();
    }

    /// Push the **viewed** subagent type's system prompt *and its briefing*
    /// into `App`, so an agent session view's Ctrl+D shows what *that* agent
    /// was sent — its definition's own body when it has one, and the skills
    /// `<system-reminder>` its fresh context opened on (`docs/agents/subagents.md`).
    /// With no view open the default type answers, which is what a launch
    /// with no `subagent_type` gets.
    ///
    /// Run beside every `sync_backend_info` and on entering a view: both are
    /// per type — a type whose `tools:` withholds `Skill` is briefed with
    /// nothing — so a single startup read would show the wrong pair for every
    /// other type.
    pub(crate) fn sync_agent_view_context(&mut self) {
        let agent_type = self.app.viewed_agent().map_or_else(
            || alter_zero::agents::GENERAL_PURPOSE.to_string(),
            |agent| agent.agent_type.clone(),
        );
        let prompt = self.models.backend().agent_system_prompt(&agent_type);
        let briefing = self.models.backend().agent_system_reminder(&agent_type);
        self.app.set_agent_system_prompt(prompt);
        self.app.set_agent_system_reminder(briefing);
        // The view's footer, too, is the viewed type's: the model it runs on
        // when its definition pins one, and the window its context gauge runs
        // against — the session's for an inheriting type, unknown (no gauge)
        // for a pinned one (`docs/agents/agent-context-gauge.md`).
        let pinned = self.models.backend().agent_model(&agent_type);
        let window = self.models.agent_context_window(pinned.is_none());
        self.app.set_agent_context_window(window);
        self.app.set_agent_model(pinned);
    }

    /// Render the session's `<system-reminder>` **listing sections** into
    /// `App` (`subagents::listing_sections` → `App::listings`), so the one
    /// block the derived context leads with carries them behind the
    /// project's AGENTS.md instructions (`docs/extensions/skills.md`,
    /// `docs/agents/subagents.md`; the wrapping is `context::context_messages_full`'s).
    ///
    /// Two sections, gated separately because they are two different tools:
    ///
    /// - **skills** — `None` when no skill loaded, the `/settings` **Skills**
    ///   row is off, **or tools are off at all**: the listing and the tool set
    ///   share one gate (`skills_offered`), since a reminder naming a tool the
    ///   request never carries is worse than no reminder.
    /// - **agent types** — the same rule one tool over: they ride exactly when
    ///   the `agent` tool does (`agents_offered`). The offline dummy scripts
    ///   its agent demo rather than being handed a spec, so it sends no agent
    ///   section and an offline context is byte-identical to before the
    ///   definitions existed.
    ///
    /// The composer's `$` picker rides the skills gate: the **enabled**
    /// snapshot goes into `App` beside the reminder (`App::set_skills`), so
    /// the picker can only ever complete a mention the listing names and the
    /// registry's lookup will honour (`docs/input/skill-mentions.md`). Every site
    /// that changes what is offered — the per-turn rescan, a `/skills`
    /// toggle, the `/settings` Skills/Tools rows, a `/model` switch — already
    /// funnels through here, which is what keeps the two in step.
    pub(crate) fn sync_listings(&mut self) {
        // The budget is 1% of the model's context window in characters, so
        // this is re-rendered here rather than once at startup: a `/model`
        // switch to a roomier model widens both listings with it. **One**
        // budget for the whole reminder, spent skills-first and the remainder
        // to the agents (`subagents::agent_budget`) — one fragment, one 1%.
        let window = self
            .models
            .context_window()
            .and_then(|w| usize::try_from(w).ok());
        let budget = alter_zero::skills::listing_budget(window);
        let skills_offered = self.app.settings().skills_offered();
        let skills = if skills_offered {
            self.skill_registry.listing(budget)
        } else {
            String::new()
        };
        let agents = if self.models.agents_offered() {
            self.subagents
                .listing(alter_zero::subagents::agent_budget(budget, &skills))
        } else {
            String::new()
        };
        // The user's secrets (docs/slash-commands/secrets.md), last: they change least
        // often, and every section behind a changed one re-renders into the
        // prompt cache. Gated on Tools — a placeholder only ever becomes a
        // value inside a tool call.
        let secrets = if self.app.settings().tools {
            self.secrets.listing()
        } else {
            String::new()
        };
        // The connected MCP servers' own instructions (docs/extensions/mcp.md), after
        // the secrets: servers connect after the first frame and come and
        // go, and only what follows a changed section re-renders into the
        // prompt cache. Gated on Tools, as their tools are.
        let mcp_instructions = if self.app.settings().tools {
            alter_zero::mcp::instructions_section(&self.mcp.instructions(&|_| true))
        } else {
            String::new()
        };
        // …and the skills they offer, in a section of their own
        // (docs/extensions/mcp-skills.md), from what the ones found here and
        // the agents left of the budget.
        let served_skills = if skills_offered {
            let left = alter_zero::subagents::agent_budget(budget, &skills);
            let left = alter_zero::subagents::agent_budget(left, &agents);
            self.skill_registry.served_section(left)
        } else {
            String::new()
        };
        // The names of the tools the request leaves out for `toolsearch` to
        // load (docs/tools/tool-search.md), from the backend that left them
        // out: last, right after the servers' own sections — all three move
        // with the servers, and the names follow the servers' own words on
        // how to use them. `refresh_mcp` has rebuilt the backend before any
        // MCP change gets here.
        let deferred = self
            .models
            .backend()
            .deferred_tool_listing(alter_zero::llm::tool_search::listing_budget(window));
        let listings = alter_zero::reminder::join_sections(&[
            &alter_zero::subagents::listing_sections(&skills, &agents),
            &alter_zero::secrets::secret_section(&secrets),
            &mcp_instructions,
            &served_skills,
            &deferred,
        ]);
        self.app
            .set_listings((!listings.is_empty()).then_some(listings));
        self.app.set_skills(if skills_offered {
            self.skill_registry.enabled()
        } else {
            Vec::new()
        });
        // …and the prompts the servers offer, each a slash command
        // (docs/extensions/mcp-prompts.md).
        self.app.set_mcp_prompts(self.mcp.prompt_servers());
        // …and the resources, which `@` names beside the files
        // (docs/extensions/mcp-resources.md).
        self.app.set_resource_mentions(self.mcp.resource_mentions());
    }

    /// Say that the provider file had problems — the skills toast's rule
    /// (`docs/providers/user-providers.md`): a provider the user wrote that silently
    /// never appears makes "my provider isn't in /login" and "I typo'd the
    /// file" read as two unrelated problems. One row names the first issue;
    /// the rest are counted.
    pub(crate) fn report_provider_issues(&mut self, issues: &[String]) {
        let Some(first) = issues.first() else {
            return;
        };
        let more = issues.len() - 1;
        let tail = if more > 0 {
            format!(" (+{more} more)")
        } else {
            String::new()
        };
        self.toast(format!("{first}{tail}"), ToastKind::Error);
    }

    /// Re-read the provider file before a page built from it opens —
    /// `/login`'s lists and `/model`'s fetch — and say what is wrong with it
    /// (`docs/providers/user-providers.md`).
    pub(crate) fn reload_providers(&mut self) {
        let issues = self.models.reload_providers();
        self.report_provider_issues(&issues);
    }

    /// `/model` from an idle composer (`docs/llm/llm.md`): open the inline picker (it
    /// replaces the composer — no alternate screen) and fetch every configured
    /// provider's list off-thread in parallel; the picker shows each as it lands
    /// and merges them into one list. With none configured, skip the fetch and
    /// point the user at `/login` instead. The provider file is re-read first,
    /// so a provider added since startup is fetched too.
    pub(crate) fn open_model_picker(&mut self) {
        self.reload_providers();
        let current = self.models.active_model().to_string();
        self.app.open_model_picker(current);
        if let Some(provider) = self.models.active_provider() {
            self.app.set_active_provider(provider);
        }
        self.load_model_lists(false);
    }

    /// Ctrl+R in the picker (`docs/llm/model-cache.md`): ask every configured
    /// provider for its list again, whatever the cache says, the rows on
    /// screen staying put until each answer replaces its own. The provider
    /// file is re-read first, as an open does, so a provider added or
    /// removed since is fetched or dropped.
    pub(crate) fn refresh_model_picker(&mut self) {
        if self.app.model_picker.is_none() {
            return;
        }
        self.reload_providers();
        self.load_model_lists(true);
    }

    /// Lay a round over the open picker — the kept lists at once, the
    /// fetches the round starts on their workers — or, with no provider
    /// configured, point the user at `/login`.
    fn load_model_lists(&mut self, force: bool) {
        let now = super::host::unix_secs_signed();
        let ModelRound { loads, jobs } = self.models.model_round(now, force);
        if loads.is_empty() {
            self.app.set_models_needs_login();
            return;
        }
        self.app.set_model_picker_now(now);
        self.app.begin_model_round(loads);
        for job in jobs {
            spawn_model_fetch(job, self.model_tx.clone());
        }
        self.frame.schedule_frame();
    }

    /// Enter on a picker row: rebuild the backend for the chosen provider/model
    /// (`docs/llm/llm.md`). The picker is already closed (`on_key` did it) and its
    /// fetches run on; switch if the config is usable (has a key), else keep
    /// the current backend. The outcome is a transient toast — a mid-turn switch
    /// must not split the streaming reply in scrollback (`docs/screen/toast.md`).
    pub(crate) fn select_model(
        &mut self,
        provider: &str,
        id: &str,
        reasoning: Option<ReasoningSupport>,
        vision: Option<bool>,
        context: Option<u64>,
        service_tiers: Vec<ServiceTier>,
    ) {
        // The picked entry's reasoning support seeds the Ctrl+T cycle at its
        // default mode (medium where offered) — docs/llm/reasoning.md.
        let thinking = reasoning.map(|support| {
            let mode = support.default_mode();
            (support, mode)
        });
        let persistent = self.app.wants_persistent();
        if self.models.switch_to(
            provider,
            id,
            thinking.as_ref(),
            vision,
            context,
            service_tiers,
        ) {
            self.sync_backend_info();
            self.app.set_thinking(thinking);
            // …and its listed speed tiers seed /fast (docs/llm/fast-mode.md).
            let speed = self.models.speed_state();
            self.app.set_speed(speed);
            // The mode comes along where the new model has it, which a row from
            // a list an older build kept leaves to the probe
            // (docs/llm/persistent-mode.md).
            self.follow_modes();
            // The pick is this conversation's model from here on — its
            // rollout records it (docs/sessions/session-model.md).
            self.record_session_model(true);
            self.spawn_pending_probe();
            self.app
                .hold_persistent(persistent && self.models.probe_pending());
            self.toast(format!("Switched model to {id}"), ToastKind::Info);
        } else {
            let fix = self.login_fix(provider);
            self.toast(format!("Can't switch to {id}: {fix}"), ToastKind::Error);
        }
    }

    /// The `/login` step that would make `provider` usable — the wording a
    /// refused `/model` pick and a refused resume share. A subscription has
    /// no env var to "set" — you sign in to it, and naming
    /// GITHUB_COPILOT_TOKEN would send the user looking for a key to paste
    /// that does not exist (`docs/providers/copilot.md`). A host-configured provider
    /// never lands here: no key, no refusal.
    fn login_fix(&self, provider: &str) -> String {
        if self.models.is_subscription(provider) {
            "run /login and sign in".to_string()
        } else {
            format!("run /login to set {}", self.models.key_env(provider))
        }
    }

    /// Mirror the session's model selection into the recorder
    /// (`docs/sessions/session-model.md`), after every site that moves it or learns
    /// about it: a `/model` pick (`chosen`, which also overrides a kept
    /// record), a level, speed tier or persistent mode switched, the probe's
    /// answer, a resume, a new conversation, a sign-out that leaves the
    /// session on the offline demo. The recorder
    /// flushes a changed selection as the rollout's next `model` line at the
    /// loop bottom.
    pub(crate) fn record_session_model(&mut self, chosen: bool) {
        let name = self.models.model_name();
        let selection = self.models.session_selection().cloned();
        if chosen {
            self.recorder.pick_model(&name, selection);
        } else {
            self.recorder.set_model(&name, selection);
        }
    }

    /// Bring a resumed conversation back on the model its rollout recorded
    /// (`docs/sessions/session-model.md`) — the `/resume` picker's arm and the
    /// `--continue`/`--resume` boot alike. On a restore the footer, the
    /// Ctrl+D prompts, the context gauge and the Ctrl+T seed follow, and a
    /// probe is spawned for whatever the record never learned. `None` (a
    /// file with no record) restores nothing.
    pub(crate) fn restore_session_model(
        &mut self,
        recorded: Option<&ModelSelection>,
    ) -> ModelRestore {
        let restore = recorded.map_or(
            ModelRestore {
                honoured: false,
                failure: None,
            },
            |recorded| self.restore_recorded_model(recorded),
        );
        // The mode is the conversation's own: the one it was left in, on its
        // model or on the session's, never that of the one before it. A model
        // out of the environment may be one nobody has asked about yet, so the
        // answer decides (docs/llm/persistent-mode.md).
        let persistent = recorded.is_some_and(|recorded| recorded.persistent_mode);
        self.app.set_persistent(persistent);
        self.follow_modes();
        self.spawn_pending_probe();
        self.app
            .hold_persistent(persistent && self.models.probe_pending());
        restore
    }

    /// Have the *next* turn's backend and the session's own record follow the
    /// level and the modes the conversation is in by now
    /// ([`ModelSession::follow`]).
    pub(crate) fn follow_modes(&mut self) {
        self.models.follow(self.app.thinking.as_ref());
    }

    /// [`restore_session_model`](Self::restore_session_model) for a file that
    /// names a model.
    fn restore_recorded_model(&mut self, recorded: &ModelSelection) -> ModelRestore {
        match self.models.restore(recorded) {
            Restore::Restored(thinking) => {
                self.sync_backend_info();
                self.app.set_thinking(thinking);
                // …and the tier it was running, so the footer and `/fast`
                // agree with the request (docs/llm/fast-mode.md).
                let speed = self.models.speed_state();
                self.app.set_speed(speed);
                ModelRestore {
                    honoured: true,
                    failure: None,
                }
            }
            Restore::AlreadyActive => {
                // But for a level of its own, which the conversation before
                // took with it (docs/llm/ultra.md).
                let recorded = recorded.thinking.as_ref();
                if let Some((_, mode)) = recorded.and_then(llm::ThinkingSettings::to_seed) {
                    self.app.set_level(mode);
                }
                ModelRestore {
                    honoured: true,
                    failure: None,
                }
            }
            Restore::Pinned => ModelRestore {
                honoured: false,
                failure: None,
            },
            Restore::Unusable => ModelRestore {
                honoured: false,
                failure: Some(format!(
                    "Can't resume on {}: {}",
                    recorded.model,
                    self.login_fix(&recorded.provider)
                )),
            },
        }
    }

    /// Spawn the capability probe [`ModelSession`] has queued, if any — at
    /// bootstrap, after a resume onto a model whose facts the record never
    /// learned (`docs/sessions/session-model.md`), and after a pick from a list
    /// that left one open — or the one a conversation in persistent mode owes
    /// (`docs/llm/persistent-mode.md`).
    pub(crate) fn spawn_pending_probe(&mut self) {
        if self.app.owes_persistent_instructions() {
            self.models.probe_active();
        }
        self.spawn_queued_probe();
    }

    /// Spawn the probe that is queued, if one is. Its answer lands on
    /// `probe_rx`, gated by `probe_pending`.
    fn spawn_queued_probe(&mut self) {
        if let Some(probe) = self.models.take_probe() {
            spawn_probe_fetch(probe, self.probe_tx.clone());
        }
    }

    /// Read a local server's word on the active model again, at a turn's end
    /// (`docs/providers/local-models.md` *Facts that move*): the turn may have
    /// had it load the model, and the user may have restarted it with a larger
    /// window. A headless run ends with its turn, and asks at launch alone.
    pub(crate) fn refresh_model_facts(&mut self) {
        if self.headless {
            return;
        }
        self.models.queue_fact_refresh();
        self.spawn_queued_probe();
    }

    /// Ctrl+T advanced the thinking mode, or the `/effort` page confirmed one
    /// (the pure state already moved — `docs/llm/reasoning.md`, `docs/slash-commands/effort.md`).
    /// Rebind the *next* turn's backend so the mode rides its request (the
    /// running turn streams on its own thread, untouched — the `/model`
    /// pattern), persist the choice beside the model selection, and confirm
    /// with a transient toast, which repeats the provider's own line for the
    /// level where the model's record gave one (`App::thinking_notice`).
    pub(crate) fn set_thinking(&mut self, mode: ThinkingMode) {
        self.follow_modes();
        self.keep_model_state(Some(ModelChoice::Level));
        self.toast(self.app.thinking_notice(mode), ToastKind::Info);
    }

    /// Keep what the user just `chosen` of the model, or what a listing said
    /// of it ([`ModelSession::persist`]): beside the selection in
    /// `config.json`, and with the rest of its state in the conversation's own
    /// file, whose record a resume comes back on
    /// (`docs/sessions/session-model.md`).
    fn keep_model_state(&mut self, chosen: Option<ModelChoice>) {
        self.models.persist(self.app.thinking.as_ref(), chosen);
        self.record_session_model(false);
    }

    /// A tier's palette command toggled the speed tier (the pure state
    /// already moved — `docs/llm/fast-mode.md`). Adopt it
    /// ([`adopt_speed`](Self::adopt_speed)), and confirm with a transient
    /// toast that repeats the backend's own cost statement for the tier —
    /// `Speed: fast — 1.5x speed, increased usage` — since the price of the
    /// speed is worth saying where it is bought.
    pub(crate) fn set_speed(&mut self, tier: Option<ServiceTier>) {
        self.adopt_speed(tier.as_ref().map(|t| t.id.clone()));
        let text = match &tier {
            Some(tier) if !tier.description.is_empty() => {
                format!("Speed: {} — {}", tier.label(), tier.description)
            }
            Some(tier) => format!("Speed: {}", tier.label()),
            None => format!("Speed: {STANDARD_LABEL}"),
        };
        self.toast(text, ToastKind::Info);
    }

    /// `/persistent` switched the mode, or a Ctrl+T press left it for the
    /// level behind it (the pure state already moved —
    /// `docs/llm/persistent-mode.md`). Rebind the *next* turn's backend, let
    /// the conversation's file record it, ask the listing what the model is
    /// told in the mode, and confirm with a transient toast.
    pub(crate) fn set_persistent(&mut self) {
        self.follow_modes();
        self.record_session_model(false);
        self.spawn_pending_probe();
        // A turn that still waits to send its request takes the switch along.
        let under_way = matches!(self.inflight, Some(InFlight::Running(..)));
        self.toast(self.app.persistent_notice(under_way), ToastKind::Info);
    }

    /// Make the speed tier `App` now holds the session's: rebind the *next*
    /// turn's backend so it rides the request (the Ctrl+T pattern), and keep
    /// it as any switch is kept.
    fn adopt_speed(&mut self, tier: Option<String>) {
        self.models.rebind_speed(tier);
        self.keep_model_state(Some(ModelChoice::Speed));
    }

    /// Say what became of a fast request the API refused, whose turn went on
    /// at standard speed (`docs/llm/fast-mode.md` *When a fast request is
    /// refused*): a pause, or fast mode turned off, which the session then
    /// adopts as it would `/fast`'s. Asked at the loop bottom, as the refusal
    /// is the backend threads' to meet, a subagent's as much as the turn's.
    pub(crate) fn sync_speed_lane(&mut self) {
        let Some(news) = self.models.take_speed_news() else {
            return;
        };
        let toast = self.app.speed_refused(news);
        if matches!(news, News::Off(_)) {
            self.adopt_speed(None);
        }
        self.toast(toast.text, toast.kind);
        self.frame.schedule_frame();
    }

    /// Persist a key to the `.env` store and confirm — or report why it couldn't
    /// be written. The in-memory copy refreshes with it, so the next `/model`
    /// fetch or switch resolves it immediately.
    pub(crate) fn save_api_key(&mut self, provider: &str, env_var: &str, key: &str) {
        match self.models.save_api_key(env_var, key) {
            Ok(()) => self.toast(
                format!("Saved {env_var} — run /model to use {provider}"),
                ToastKind::Info,
            ),
            Err(reason) => self.toast(reason, ToastKind::Error),
        }
    }

    /// A capability probe answered (`docs/llm/reasoning.md`,
    /// `docs/tools/tools.md`): adopt the active model's reasoning / image / context
    /// facts, rebind the next turn's backend if that changes a request, and
    /// persist — so later startups seed from the file instead of probing. A
    /// `/model` switch that raced the probe already knows those facts first-hand
    /// and wins; a failed fetch just leaves the support unknown (no toast — this
    /// is background bookkeeping the user never asked for).
    pub(crate) fn apply_capability_probe(&mut self, answer: ProbeFetch) {
        if !self.models.settle_probe(answer.round) {
            return;
        }
        // What the session holds of the model's thinking: the mode chosen in
        // it survives the fresh ladder (docs/slash-commands/effort.md).
        let known = self
            .app
            .thinking
            .as_ref()
            .map(|t| (t.support.clone(), t.mode));
        let learned = answer
            .result
            .ok()
            .and_then(|entries| self.models.apply_probe(&answer.provider, &entries, known));
        let Some(thinking) = learned else {
            // Nothing more will say whether the model has persistent mode.
            self.app.hold_persistent(false);
            return;
        };
        self.app.set_thinking(thinking);
        // …persistent mode among them, where a conversation left in it had to
        // hear that its model has it (docs/llm/persistent-mode.md).
        self.follow_modes();
        // The listed speed tiers, for /fast (docs/llm/fast-mode.md).
        let speed = self.models.speed_state();
        self.app.set_speed(speed);
        let window = self.models.context_window();
        self.app.set_context_window(window);
        // …and the listings: their budget follows the window, and a
        // window learned late may have split the tools again
        // (docs/tools/tool-search.md *When tools defer*).
        self.sync_listings();
        // An inheriting subagent's gauge shares that window
        // (`docs/agents/agent-context-gauge.md`).
        self.sync_agent_view_context();
        // …and the files learn the same facts, the session's own record
        // included (docs/sessions/session-model.md).
        self.keep_model_state(None);
        self.frame.schedule_frame();
    }
}

impl Session<'_> {
    /// A finished `/model` fetch from one provider's worker thread
    /// (`docs/llm/model-cache.md`). Dropped whole unless it is still the
    /// provider's live fetch — a newer one superseded it, or a `/login` save
    /// retired it because it was read with the credential that save
    /// replaced. A live listing is kept **here, on the loop** — the thread a
    /// `/login` save runs on, so the two can never interleave and a list
    /// read with an old key can never be written after the save that dropped
    /// it — then merged into the open picker, which takes it when it waits
    /// on that provider: replacing the provider's rows, or recording the
    /// failure beside the rows it still shows.
    pub(crate) fn on_model_fetch(&mut self, fetch: ModelFetch) {
        let ModelFetch {
            provider,
            ticket,
            listed_at,
            result,
        } = fetch;
        let Some(source) = self.models.settle_model_fetch(&provider, ticket) else {
            return;
        };
        let result = match (result, config::model_cache_dir()) {
            (Ok(models), Some(dir)) => {
                let listing = CachedListing {
                    fetched_at: listed_at,
                    app_version: env!("CARGO_PKG_VERSION").to_string(),
                    source,
                    models,
                };
                config::store_model_listing(&dir, &provider, &listing);
                Ok(listing.models)
            }
            (result, _) => result,
        };
        self.app.finish_model_fetch(&provider, result, listed_at);
        self.frame.schedule_frame();
    }
}
