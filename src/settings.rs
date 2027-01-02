//! The `/settings` menu's pure model: which knobs the session exposes, what
//! values each cycles through, and the `settings.json` format they persist in
//! — **per working directory** ([`SettingsFile`], `docs/config/per-directory-state.md`).
//!
//! Everything here is data — no environment reads, no filesystem. The boundary
//! (`tui::config`) reads the file, picks the cwd's entry and applies the
//! `ALTER_ZERO_*` overrides, and hands the resulting [`SessionSettings`] to
//! `App`; the picker (`crate::app::SettingsPicker`) renders it and cycles it.
//! See `docs/config/settings.md`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::images::{DEFAULT_IMAGE_WIDTH, IMAGE_WIDTH_CHOICES};
use crate::llm::tool_search::ToolSearchMode;
use crate::permission::PermissionMode;
use crate::terminal_title::Mode as TerminalTitleMode;

/// The retry counts **Error retry** cycles through — 0 (never retry) up to a
/// stubborn 10, with the historical [`crate::llm::retry::MAX_RETRIES`] default
/// in the middle.
pub const RETRY_CHOICES: &[u32] = &[0, 1, 2, 3, 5, 10];

/// The tool-round ceilings **Max tool calls** cycles through. **`0` is no
/// limit** — and the default: a cap that trips mid-task leaves the model's
/// work half-done, and Esc already stops a turn. The rest are for those who
/// want a hard ceiling; [`crate::llm::agent::MAX_TOOL_ITERATIONS`] (the
/// library's own backstop) is among them.
pub const TOOL_CALL_CHOICES: &[usize] = &[0, 5, 10, 20, 50, 100];

/// What the **Max tool calls** row reads for `0`, which on its own would say
/// that a turn may run none.
pub const NO_LIMIT_LABEL: &str = "no limit";

/// The waits **Ask timeout** cycles through, in seconds: how long a question
/// waits on an idle user before the agent goes on without an answer
/// (`docs/tools/ask.md`). Ascending, with `0` — never — as the far end of them;
/// the default is [`crate::ask::DEFAULT_ASK_TIMEOUT`].
pub const ASK_TIMEOUT_CHOICES: &[u64] = &[5 * 60, 10 * 60, 20 * 60, 30 * 60, 60 * 60, 0];

/// What the **Ask timeout** and **Auto recap** rows read when no clock runs.
pub const ASK_TIMEOUT_NEVER_LABEL: &str = "never";

/// The waits **Auto recap** cycles through, in seconds: how long the user is
/// away before the conversation is recapped for them
/// (`docs/slash-commands/recap.md`). Laid out as [`ASK_TIMEOUT_CHOICES`] is,
/// with `0` — never — at the far end; the default is
/// [`crate::recap::DEFAULT_AUTO_RECAP`].
pub const AUTO_RECAP_CHOICES: &[u64] = &[5 * 60, 10 * 60, 30 * 60, 60 * 60, 0];

/// The sampling temperatures **Temperature** cycles through. `None` is
/// `default` — send no `temperature` at all and leave it to the provider.
pub const TEMPERATURE_CHOICES: &[Option<f32>] =
    &[None, Some(0.0), Some(0.3), Some(0.5), Some(0.7), Some(1.0)];

/// The label a `default` (provider-chosen) temperature shows.
pub const TEMPERATURE_DEFAULT_LABEL: &str = "default";

/// What a switch reads as on screen. `settings.json` keeps `true` and `false`.
pub const ON_LABEL: &str = "on";
/// [`ON_LABEL`]'s other side.
pub const OFF_LABEL: &str = "off";

/// What a row reads as when the boundary says the feature can't run at all in
/// this session (see [`SettingAvailability`]), whatever its stored value is:
/// [`SettingKey::unavailable_reason`] says why.
pub const UNAVAILABLE_LABEL: &str = "unavailable";

/// The headings `/settings` lists its rows under, in menu order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingGroup {
    /// What the screen shows.
    Display,
    /// How a turn runs.
    Agent,
    /// What fills the context window and what happens as it fills.
    Context,
    /// What the user adds to the agent, and its tools beside the built-in ones.
    Extensions,
    /// The app itself. Its rows are the user's own rather than a directory's
    /// ([`SettingKey::per_user`]).
    App,
}

impl SettingGroup {
    /// The heading.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Display => "Display",
            Self::Agent => "Agent",
            Self::Context => "Context",
            Self::Extensions => "Extensions",
            Self::App => "App",
        }
    }
}

/// One of the values a row offers ([`SessionSettings::choices`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingChoice {
    /// The value, in the words the value column has for it.
    pub text: String,
    /// Whether it is the one in force.
    pub current: bool,
    /// Whether it is the app's own default.
    pub default: bool,
}

/// One row of the `/settings` menu. The order here is the order they list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingKey {
    /// Hide the model's streamed chain-of-thought (`docs/rendering/thinking-stream.md`).
    HideThinking,
    /// Show every read, search and listing as its own tool cell instead of
    /// collapsing a run of them into one line (`docs/tools/tool-groups.md`).
    Verbose,
    /// Draw pictures inline in the conversation (`docs/rendering/images.md`).
    ShowImages,
    /// How wide, in columns, an inline picture may be (`docs/rendering/images.md`).
    ImageWidth,
    /// Downscale a large image before it is **sent to the model**
    /// (`docs/rendering/images.md`) — nothing to do with the display.
    AutoResizeImages,
    /// Let the banner mascot blink, move and nap while the conversation is
    /// empty (`docs/screen/mascot-animation.md`).
    AnimateMascot,
    /// Name the main conversation on the input box's rule, asking the model
    /// after every message (`docs/screen/thread-title.md`).
    ThreadTitle,
    /// Choose what names the terminal tab or window (`docs/screen/terminal-title.md`).
    TerminalTitle,
    /// How many times a failed request is retried (`llm::retry`); a lost
    /// connection is waited for instead, and `0` turns both off
    /// (`docs/llm/offline.md`).
    ErrorRetry,
    /// Offer `bash`/`read`/`write`/`edit`/`agent` to the model (`docs/tools/tools.md`).
    Tools,
    /// The session's permission posture — Shift+Tab's cycle (`docs/tools/permissions.md`).
    PermissionMode,
    /// Per-turn working-directory snapshots (`docs/sessions/checkpoint.md`).
    Checkpoints,
    /// Auto-run `/compact` past the context threshold (`docs/context/compact.md`).
    AutoCompact,
    /// How long the user is away before the conversation is recapped on its
    /// own (`docs/slash-commands/recap.md`); `never` leaves it to `/recap`.
    AutoRecap,
    /// Suggest the next message in the empty input box after a turn, asking
    /// the model for it (`docs/input/prompt-suggestion.md`).
    PromptSuggestions,
    /// Re-read the project's `AGENTS.md` each turn (`docs/context/project-doc.md`).
    ProjectDocs,
    /// Run the user's `hooks.json` lifecycle hooks (`docs/extensions/hooks.md`).
    Hooks,
    /// Offer the `skill` tool and inject the skill listing (`docs/extensions/skills.md`).
    Skills,
    /// Connect the MCP servers and offer their tools (`docs/extensions/mcp.md`) — the
    /// session-wide switch over the servers `/mcp` turns on and off one by
    /// one, each of which keeps its own state while this is off.
    Mcp,
    /// Offer the `imagegen` tool, which makes images with the stored ChatGPT
    /// Codex sign-in whatever provider the chat runs on (`docs/tools/imagegen.md`).
    ImageGen,
    /// Leave the MCP tools' schemas out of the request until the model
    /// searches for them: past the window's budget, always or never
    /// (`docs/tools/tool-search.md`).
    ToolSearch,
    /// The sampling temperature every request carries.
    Temperature,
    /// How many rounds of tool calls one turn may run (`0` = no limit).
    MaxToolCalls,
    /// How long a question waits on an idle user before the agent goes on
    /// without an answer (`docs/tools/ask.md`); `never` stops the clock.
    AskTimeout,
    /// Show what the maintainer announces or asks above the box, and ask the
    /// collector for it (`docs/distribution/announcements.md`). Persists **per
    /// user** (`announcements.json`), and only ever on while Telemetry is.
    Announcements,
    /// Hang a tip off the status line while a turn runs (`docs/screen/tips.md`).
    /// Persists **per user** (`tips.json`), beside the walk's position.
    Tips,
    /// Ask the repository once a day whether a newer release is out and say
    /// so under the banner (`docs/distribution/update.md`). Persists **per user**
    /// (`update.json`), like its neighbour.
    UpdateCheck,
    /// Send the anonymous daily usage ping (`docs/distribution/telemetry.md`). The one
    /// row that persists **per user** (`telemetry.json`), not per directory.
    Telemetry,
}

impl SettingKey {
    /// Every setting, in menu order: one [`SettingGroup`] after another.
    pub const ALL: &'static [Self] = &[
        Self::HideThinking,
        Self::Verbose,
        Self::ShowImages,
        Self::ImageWidth,
        Self::AutoResizeImages,
        Self::AnimateMascot,
        Self::ThreadTitle,
        Self::TerminalTitle,
        Self::Tools,
        Self::PermissionMode,
        Self::Checkpoints,
        Self::MaxToolCalls,
        Self::AskTimeout,
        Self::ErrorRetry,
        Self::Temperature,
        Self::AutoCompact,
        Self::AutoRecap,
        Self::PromptSuggestions,
        Self::ProjectDocs,
        Self::Hooks,
        Self::Skills,
        Self::Mcp,
        Self::ImageGen,
        Self::ToolSearch,
        Self::Announcements,
        Self::Tips,
        Self::UpdateCheck,
        Self::Telemetry,
    ];

    /// The heading this row is listed under.
    #[must_use]
    pub const fn group(self) -> SettingGroup {
        match self {
            Self::HideThinking
            | Self::Verbose
            | Self::ShowImages
            | Self::ImageWidth
            | Self::AutoResizeImages
            | Self::AnimateMascot
            | Self::ThreadTitle
            | Self::TerminalTitle => SettingGroup::Display,
            Self::Tools
            | Self::PermissionMode
            | Self::Checkpoints
            | Self::MaxToolCalls
            | Self::AskTimeout
            | Self::ErrorRetry
            | Self::Temperature => SettingGroup::Agent,
            Self::AutoCompact | Self::AutoRecap | Self::PromptSuggestions | Self::ProjectDocs => {
                SettingGroup::Context
            }
            Self::Hooks | Self::Skills | Self::Mcp | Self::ImageGen | Self::ToolSearch => {
                SettingGroup::Extensions
            }
            Self::Announcements | Self::Tips | Self::UpdateCheck | Self::Telemetry => {
                SettingGroup::App
            }
        }
    }

    /// Whether the row is the user's own, holding in every directory, rather
    /// than this directory's (`docs/config/per-directory-state.md`).
    #[must_use]
    pub const fn per_user(self) -> bool {
        matches!(self.group(), SettingGroup::App)
    }

    /// The name shown in the menu's left column.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::HideThinking => "Hide thinking",
            Self::Verbose => "Verbose output",
            Self::ShowImages => "Show images",
            Self::ImageWidth => "Image width",
            Self::AutoResizeImages => "Auto-resize images",
            Self::AnimateMascot => "Animate mascot",
            Self::ThreadTitle => "Thread title",
            Self::TerminalTitle => "Terminal title",
            Self::ErrorRetry => "Error retry",
            Self::Tools => "Tools",
            Self::PermissionMode => "Permission mode",
            Self::Checkpoints => "Checkpoints",
            Self::AutoCompact => "Auto compact",
            Self::AutoRecap => "Auto recap",
            Self::PromptSuggestions => "Prompt suggestions",
            Self::ProjectDocs => "Project docs",
            Self::Hooks => "Hooks",
            Self::Skills => "Skills",
            Self::Mcp => "MCP",
            Self::ToolSearch => "Tool search",
            Self::ImageGen => "Image generation",
            Self::Temperature => "Temperature",
            Self::MaxToolCalls => "Max tool calls",
            Self::AskTimeout => "Ask timeout",
            Self::Tips => "Show tips",
            Self::Announcements => "Announcements",
            Self::UpdateCheck => "Update check",
            Self::Telemetry => "Telemetry",
        }
    }

    /// The one-line explanation shown under the list for the highlighted row.
    #[must_use]
    pub const fn description(self) -> &'static str {
        match self {
            Self::HideThinking => {
                "Hide the model's chain-of-thought instead of streaming it above the composer"
            }
            Self::Verbose => {
                "A cell per read, search, command and scratchpad edit, not one collapsed line"
            }
            Self::ShowImages => {
                "Render pasted screenshots and image reads as pictures in the terminal"
            }
            Self::ImageWidth => "Preferred inline image width in terminal columns",
            Self::AutoResizeImages => {
                "Resize large images to 2000x2000 before sending them to the model"
            }
            Self::AnimateMascot => {
                "Let the banner mascot blink, move and nap while the conversation is empty"
            }
            Self::ThreadTitle => {
                "Name the conversation above the input box, asking the model after each message"
            }
            Self::TerminalTitle => {
                "Name the terminal tab or window after the thread, with or without the project"
            }
            Self::ErrorRetry => {
                "Retries before a failed request gives up — a lost connection is waited for"
            }
            Self::Tools => "Offer the bash, read, write, edit and agent tools to the model",
            Self::PermissionMode => {
                "Which tool calls ask before running — the same posture shift+tab cycles"
            }
            Self::Checkpoints => {
                "Snapshot the working directory each turn so a rewind restores the code"
            }
            Self::AutoCompact => {
                "Summarize the conversation on its own once the context window fills up"
            }
            Self::AutoRecap => {
                "How long you are away before the conversation is recapped for your return — any key restarts the wait"
            }
            Self::PromptSuggestions => {
                "Suggest your next message in the empty input box after each reply — tab takes it, typing hides it"
            }
            Self::ProjectDocs => "Load the project's AGENTS.md instructions into every request",
            Self::Hooks => {
                "Run the lifecycle hooks in ~/.alter-zero/hooks.json around tool calls and turns"
            }
            Self::Skills => {
                "Offer the model the SKILL.md skills found in .alter-zero/skills, .agents/skills and .claude/skills"
            }
            Self::Mcp => {
                "Connect the MCP servers and let the model call them — each server keeps its /mcp on/off"
            }
            Self::ToolSearch => {
                "Leave MCP tool schemas out of requests until the model searches for them — auto past 10k tokens or 5% of the window, whichever is smaller"
            }
            Self::ImageGen => {
                "Offer the imagegen tool, which makes and edits images with your ChatGPT sign-in"
            }
            Self::Temperature => "The sampling temperature sent with every request",
            Self::MaxToolCalls => "How many tool calls one turn may run before it stops",
            Self::AskTimeout => {
                "How long a question waits for your answer before the agent goes on without it — any key restarts the wait"
            }
            Self::Announcements => {
                "Show news and questions from the Alter Zero team above the input box — asked for once a day, and only an answer you send says anything back"
            }
            Self::Tips => {
                "Show a tip under the spinner once a turn has run a few seconds — a key or command worth knowing"
            }
            Self::UpdateCheck => {
                "Ask GitHub once a day whether a newer release is out and say so under the banner — one request that carries nothing about you"
            }
            Self::Telemetry => {
                "Send one anonymous ping a day (app version, OS, country) to count Alter Zero's users — never your prompts, files or keys"
            }
        }
    }

    /// Why the row is unavailable when it is
    /// ([`SessionSettings::is_available`]), and what would change that where
    /// the user can: what the page shows where the row's values would be, and
    /// what the toast's `Can't change …` ends on. `None` for a row every
    /// session can change.
    #[must_use]
    pub const fn unavailable_reason(self) -> Option<&'static str> {
        Some(match self {
            Self::ShowImages | Self::ImageWidth => "this terminal can't draw pictures",
            Self::TerminalTitle => {
                "titles can't be set from GNU Screen, or from Herdr with its reports off"
            }
            Self::PermissionMode => "tool permissions are off (ALTER_ZERO_PERMISSIONS=0)",
            Self::Checkpoints if cfg!(windows) => "they are not supported on Windows",
            Self::Checkpoints => "they need git, and a project directory small enough to snapshot",
            Self::Hooks => "no hook is configured (~/.alter-zero/hooks.json)",
            Self::Skills => "no skill is installed (/skills says where one goes)",
            Self::Mcp => "no MCP server is configured (/mcp says where one goes)",
            Self::ToolSearch => "no MCP server has tools to search for (/mcp says where one goes)",
            Self::ImageGen => "it needs a ChatGPT sign-in (/login, then Sign in with an account)",
            Self::Announcements => "Telemetry is off, or ALTER_ZERO_ANNOUNCEMENTS turned them off",
            Self::UpdateCheck => {
                "ALTER_ZERO_UPDATE_CHECK turned it off, or there is no home directory"
            }
            Self::Telemetry => {
                "DO_NOT_TRACK or ALTER_ZERO_TELEMETRY turned it off, or there is no home directory"
            }
            _ => return None,
        })
    }

    /// The toast that refuses to change the row while it is unavailable.
    #[must_use]
    pub fn refusal(self) -> String {
        // Phrased around the label rather than after it, so it reads for a
        // singular row and a plural one alike.
        let reason = self.unavailable_reason().unwrap_or_default();
        format!("Can't change {}: {reason}", self.label())
    }
}

/// Whether a feature can run in this session **at all** — the boundary's
/// verdict, injected at bootstrap (the `set_clock` pattern). A knob the host
/// can't honour (no `git` for checkpoints, no config home) reads
/// [`UNAVAILABLE_LABEL`], refuses to change, and is never persisted, so a session
/// that happened to run somewhere unsuitable doesn't teach the file a lie.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettingAvailability {
    /// Whether the checkpoint store is capable (root present, `git` on PATH,
    /// cwd project-scoped — `checkpoint::CheckpointStore::is_enabled` at
    /// construction).
    pub checkpoints: bool,
    /// Whether a `hooks.json` resolved **and** had something runnable in it
    /// (`docs/extensions/hooks.md`). Without one the row reports itself
    /// unavailable rather than offering a toggle that can never do anything.
    pub hooks: bool,
    /// Whether **any** skill loaded (`docs/extensions/skills.md`). With none the row
    /// reports itself unavailable rather than offering a toggle over an empty
    /// set.
    pub skills: bool,
    /// Whether **any** MCP server was declared — the user's `mcp.json` or a
    /// project's (`docs/extensions/mcp.md`). With none there is nothing to connect, so
    /// the row reports itself unavailable, the **Skills** rule.
    pub mcp: bool,
    /// Whether the active model loads a deferred tool itself
    /// (`docs/tools/tool-search.md` *Per wire*). Its built-in companions
    /// defer there, so the **Tool search** row has something to decide even
    /// with no MCP server.
    pub native_tools: bool,
    /// Whether a ChatGPT Codex sign-in is stored for the `imagegen` tool to
    /// make images with (`docs/tools/imagegen.md`). Without one there is no tool to
    /// offer, so the row reports itself unavailable.
    pub imagegen: bool,
    /// Whether this terminal can draw a picture at all (`docs/rendering/images.md`) —
    /// the boundary's `ImageStore`. Without one the display rows report
    /// themselves unavailable; **Auto-resize images** stays available either
    /// way, since it is about the request, not the screen.
    pub images: bool,
    /// Whether the session can write a terminal title
    /// (`docs/screen/terminal-title.md`). The composer can still show its own.
    pub terminal_title: bool,
    /// Whether there is a config home to keep an install id in
    /// (`docs/distribution/telemetry.md`). Without one a fresh random id per launch would
    /// count one person as many, so the row reports itself unavailable rather
    /// than offering a toggle that would miscount.
    pub telemetry: bool,
    /// Whether there is a config home to remember the day a check ran in
    /// (`docs/distribution/update.md`), and the environment did not forbid the check.
    /// Without one the row reports itself unavailable.
    pub update_check: bool,
    /// The same for what the maintainer announces
    /// (`docs/distribution/announcements.md`). The row also needs Telemetry
    /// on, which is the session's to say ([`SessionSettings::is_available`]).
    pub announcements: bool,
}

impl Default for SettingAvailability {
    /// Everything available — the unit-test and pre-bootstrap default.
    fn default() -> Self {
        Self {
            checkpoints: true,
            hooks: true,
            skills: true,
            mcp: true,
            native_tools: true,
            imagegen: true,
            images: true,
            terminal_title: true,
            telemetry: true,
            update_check: true,
            announcements: true,
        }
    }
}

/// The **Permission mode** row's availability isn't a host fact but a live
/// one — `App::permission_mode()` is `None` exactly while the gate is off — so
/// it rides in beside the blob rather than in [`SettingAvailability`]. That is
/// also why [`SessionSettings::value_text`] and
/// [`SessionSettings::is_available`] both take it: the posture deliberately
/// lives on `App`, and this module never keeps a second copy to drift from it.
type Mode = Option<PermissionMode>;

/// The live values behind the `/settings` menu.
///
/// Serialized to `~/.alter-zero/settings.json` with every field optional, so an
/// old, partial, or future file still loads and a value left at its default
/// stays off the wire. [`SettingAvailability`] is **not** persisted — it is a
/// fact about the host, re-derived every run.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionSettings {
    /// Hide the streamed chain-of-thought (default `true` — a directory
    /// showing it is what its entry records,
    /// `docs/rendering/thinking-stream.md`).
    #[serde(skip_serializing_if = "is_true")]
    pub hide_thinking: bool,
    /// Show every tool call as its own cell (default `false` — a run of
    /// reads, searches, listings, shell commands, session steps and MCP calls
    /// collapses into one line, Claude Code's default, `docs/tools/tool-groups.md`).
    #[serde(skip_serializing_if = "is_false")]
    pub verbose: bool,
    /// Draw pictures inline (default `true` — a terminal that can't draw one
    /// reports the row unavailable anyway).
    #[serde(skip_serializing_if = "is_true")]
    pub show_images: bool,
    /// An inline picture's width cap in columns (default
    /// [`DEFAULT_IMAGE_WIDTH`]).
    #[serde(skip_serializing_if = "is_default_image_width")]
    pub image_width: u16,
    /// Downscale a large image before sending it to the model (default
    /// `true`).
    #[serde(skip_serializing_if = "is_true")]
    pub auto_resize_images: bool,
    /// Animate the banner mascot while the conversation is empty (default
    /// `true` — a directory turning it off is what its entry records,
    /// `docs/screen/mascot-animation.md`).
    #[serde(skip_serializing_if = "is_true")]
    pub animate_mascot: bool,
    /// Ask the model for the main conversation's title after every message
    /// and show it on the input box's rule (default `true` — a directory
    /// turning it off is what its entry records, `docs/screen/thread-title.md`).
    #[serde(skip_serializing_if = "is_true")]
    pub thread_title: bool,
    /// What the terminal title shows (the thread and project by default,
    /// `docs/screen/terminal-title.md`).
    #[serde(skip_serializing_if = "TerminalTitleMode::is_default")]
    pub terminal_title: TerminalTitleMode,
    /// Retries per failed request (default 3).
    #[serde(skip_serializing_if = "is_default_retry")]
    pub error_retry: u32,
    /// Offer tools to the model (default `true`).
    #[serde(skip_serializing_if = "is_true")]
    pub tools: bool,
    /// Per-turn checkpoints (default `false` — a directory opts in: the
    /// session-start snapshot is a whole-cwd `git add -A` before the first
    /// frame, `docs/sessions/checkpoint.md`).
    #[serde(skip_serializing_if = "is_false")]
    pub checkpoints: bool,
    /// Auto-compaction past the context threshold (default `true`).
    #[serde(skip_serializing_if = "is_true")]
    pub auto_compact: bool,
    /// How long, in seconds, the user is away before the conversation is
    /// recapped on its own (default [`crate::recap::DEFAULT_AUTO_RECAP`]).
    /// `0` never recaps it unasked; `/recap` stays either way
    /// (`docs/slash-commands/recap.md`).
    #[serde(skip_serializing_if = "is_default_auto_recap")]
    pub auto_recap_secs: u64,
    /// Ask the model after every turn for the message the user is likely to
    /// send next, and show it dim in the empty input box (default `true` — a
    /// directory turning it off is what its entry records,
    /// `docs/input/prompt-suggestion.md`).
    #[serde(skip_serializing_if = "is_true")]
    pub prompt_suggestions: bool,
    /// Load `AGENTS.md` into the context (default `true`).
    #[serde(skip_serializing_if = "is_true")]
    pub project_docs: bool,
    /// Run the lifecycle hooks (default `true` — every hook still runs only
    /// once the user has trusted it in the startup review, codex's answer
    /// (`docs/config/config-review.md`); a directory turning them off is what its
    /// entry records, and a session with no such file reports the row
    /// unavailable either way).
    #[serde(skip_serializing_if = "is_true")]
    pub hooks: bool,
    /// Offer the `skill` tool and the listing (default `true` — a session
    /// that found no skills has nothing to offer anyway, and the row reports
    /// itself unavailable there).
    #[serde(skip_serializing_if = "is_true")]
    pub skills: bool,
    /// Connect the MCP servers and offer their tools (default `true` — the
    /// **Hooks** posture: on until a directory turns it off, which is what
    /// its entry records, `docs/extensions/mcp.md`). Off disconnects every server and
    /// leaves each one's own `/mcp` switch as it was.
    #[serde(skip_serializing_if = "is_true")]
    pub mcp: bool,
    /// Offer the `imagegen` tool and its skill (default `true` — the **MCP**
    /// posture: on until a directory turns it off; a session with no ChatGPT
    /// Codex sign-in reports the row unavailable either way,
    /// `docs/tools/imagegen.md`).
    #[serde(skip_serializing_if = "is_true")]
    pub imagegen: bool,
    /// Whether the MCP tools' schemas wait for a search: past the window's
    /// budget (`auto`, the default), always (`on`) or never (`off`,
    /// `docs/tools/tool-search.md`).
    #[serde(skip_serializing_if = "ToolSearchMode::is_auto")]
    pub tool_search: ToolSearchMode,
    /// The sampling temperature, or `None` for the provider's default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f32>,
    /// Tool rounds allowed per turn; `0` (the default) is no limit.
    #[serde(skip_serializing_if = "is_zero")]
    pub max_tool_calls: usize,
    /// How long, in seconds, a question waits on an idle user before the
    /// agent goes on without an answer (default
    /// [`crate::ask::DEFAULT_ASK_TIMEOUT`]); `0` never times out.
    #[serde(skip_serializing_if = "is_default_ask_timeout")]
    pub ask_timeout_secs: u64,
    /// Send the anonymous daily ping (default `true` — opt-out,
    /// `docs/distribution/telemetry.md`). **Never in `settings.json`**: an opt-out that
    /// applied only to the directory you happened to be in would be a
    /// surprise, so the value lives in `telemetry.json` beside the install
    /// id and the boundary seeds it from there (the `PermissionMode` pattern:
    /// a second door onto state another file owns).
    #[serde(skip, default = "on")]
    pub telemetry: bool,
    /// Ask once a day whether a newer release is out (default `true` —
    /// opt-out, `docs/distribution/update.md`). **Never in `settings.json`** either: a
    /// user preference kept in `update.json` beside the day of the last
    /// check, seeded from there by the boundary.
    #[serde(skip, default = "on")]
    pub update_check: bool,
    /// Hang a tip off the status line while a turn runs (default `true` —
    /// Claude Code's `spinnerTipsEnabled`, `docs/screen/tips.md`). **Never in
    /// `settings.json`**: whether you want tips is yours, not a project's,
    /// so the switch lives in `tips.json` beside the walk's position and the
    /// boundary seeds it from there (the `telemetry` pattern).
    #[serde(skip, default = "on")]
    pub tips: bool,
    /// Show what the maintainer announces or asks (default `true` — opt-out,
    /// `docs/distribution/announcements.md`). **Never in `settings.json`**:
    /// the user's own, kept in `announcements.json` and seeded from there.
    #[serde(skip, default = "on")]
    pub announcements: bool,
    /// What this host can actually run — never persisted, never cycled.
    #[serde(skip)]
    pub availability: SettingAvailability,
}

impl Default for SessionSettings {
    fn default() -> Self {
        Self {
            hide_thinking: true,
            verbose: false,
            show_images: true,
            image_width: DEFAULT_IMAGE_WIDTH,
            auto_resize_images: true,
            animate_mascot: true,
            thread_title: true,
            terminal_title: TerminalTitleMode::default(),
            error_retry: crate::llm::retry::MAX_RETRIES,
            tools: true,
            checkpoints: false,
            auto_compact: true,
            auto_recap_secs: crate::recap::DEFAULT_AUTO_RECAP.as_secs(),
            prompt_suggestions: true,
            project_docs: true,
            hooks: true,
            skills: true,
            mcp: true,
            imagegen: true,
            tool_search: ToolSearchMode::Auto,
            temperature: None,
            max_tool_calls: 0,
            ask_timeout_secs: crate::ask::DEFAULT_ASK_TIMEOUT.as_secs(),
            telemetry: true,
            update_check: true,
            tips: true,
            announcements: true,
            availability: SettingAvailability::default(),
        }
    }
}

impl SessionSettings {
    /// Whether the model's thinking is **shown** — the inverse of the row, and
    /// the phrasing every consumer wants (`docs/rendering/thinking-stream.md`).
    #[must_use]
    pub const fn show_thinking(&self) -> bool {
        !self.hide_thinking
    }

    /// Whether a picture is actually drawn: the **Show images** row **and**
    /// whether the terminal can draw one
    /// ([`checkpoints_active`](Self::checkpoints_active)'s twin,
    /// `docs/rendering/images.md`).
    #[must_use]
    pub const fn images_active(&self) -> bool {
        self.show_images && self.availability.images
    }

    /// Whether per-turn checkpoints actually snapshot: the knob **and** the
    /// host's verdict. The one place the two are combined.
    #[must_use]
    pub const fn checkpoints_active(&self) -> bool {
        self.checkpoints && self.availability.checkpoints
    }

    /// Whether lifecycle hooks actually run: the knob **and** whether there is
    /// a `hooks.json` with anything in it. The one place the two are combined
    /// ([`checkpoints_active`](Self::checkpoints_active)'s twin).
    #[must_use]
    pub const fn hooks_active(&self) -> bool {
        self.hooks && self.availability.hooks
    }

    /// Whether skills are actually offered: the knob **and** whether any
    /// loaded ([`hooks_active`](Self::hooks_active)'s twin).
    #[must_use]
    pub const fn skills_active(&self) -> bool {
        self.skills && self.availability.skills
    }

    /// Whether MCP actually runs: the knob **and** at least one declared
    /// server to connect ([`hooks_active`](Self::hooks_active)'s twin,
    /// `docs/extensions/mcp.md`).
    #[must_use]
    pub const fn mcp_active(&self) -> bool {
        self.mcp && self.availability.mcp
    }

    /// Whether image generation actually runs: the knob **and** a ChatGPT
    /// Codex sign-in to make images with ([`mcp_active`](Self::mcp_active)'s
    /// twin, `docs/tools/imagegen.md`).
    #[must_use]
    pub const fn imagegen_active(&self) -> bool {
        self.imagegen && self.availability.imagegen
    }

    /// Whether the `imagegen` tool reaches the wire:
    /// [`imagegen_active`](Self::imagegen_active) **and** tools at all — the
    /// one gate the tool and the skill that teaches it share, the
    /// [`skills_offered`](Self::skills_offered) rule.
    #[must_use]
    pub const fn imagegen_offered(&self) -> bool {
        self.tools && self.imagegen_active()
    }

    /// Whether the daily ping is actually sent: the knob **and** a config
    /// home to keep the install id in ([`hooks_active`](Self::hooks_active)'s
    /// twin, `docs/distribution/telemetry.md`).
    #[must_use]
    pub const fn telemetry_active(&self) -> bool {
        self.telemetry && self.availability.telemetry
    }

    /// Whether the daily update check actually runs: the knob **and** a
    /// config home to remember the day in (`docs/distribution/update.md`).
    #[must_use]
    pub const fn update_check_active(&self) -> bool {
        self.update_check && self.availability.update_check
    }

    /// Whether the collector is asked for announcements, and its answer
    /// shown: the knob, a config home to remember them in, **and** telemetry
    /// on. Off means that server is never contacted at all
    /// (`docs/distribution/announcements.md` *Turning it off*).
    #[must_use]
    pub const fn announcements_active(&self) -> bool {
        self.announcements && self.availability.announcements && self.telemetry_active()
    }

    /// Whether the `skill` tool actually reaches the wire:
    /// [`skills_active`](Self::skills_active) **and** tools at all.
    ///
    /// The one gate the listing and the tool set must share. `with_skills`
    /// already refuses without tools, so a listing gated on the Skills row
    /// alone would leave the `<system-reminder>` advertising a tool the
    /// request never carries — a dead end the model spends a round hunting
    /// for. Distinct from `skills_active` on purpose: that is the
    /// `/settings` **Skills** row's own value, which Tools must not rewrite.
    /// See `docs/extensions/skills.md`.
    #[must_use]
    pub const fn skills_offered(&self) -> bool {
        self.tools && self.skills_active()
    }

    /// How long a question waits on an idle user before it resolves
    /// unanswered (`docs/tools/ask.md`) — `None` when the row says `never`.
    #[must_use]
    pub const fn ask_timeout(&self) -> Option<std::time::Duration> {
        wait(self.ask_timeout_secs)
    }

    /// How long the user is away before the conversation is recapped on its
    /// own (`docs/slash-commands/recap.md`) — `None` when the row says
    /// `never`.
    #[must_use]
    pub const fn auto_recap(&self) -> Option<std::time::Duration> {
        wait(self.auto_recap_secs)
    }

    /// Whether `key` can be cycled at all in this session: the host's verdict
    /// ([`SettingAvailability`]) plus, for the permission row, whether there is
    /// a gate to cycle.
    #[must_use]
    pub const fn is_available(&self, key: SettingKey, mode: Mode) -> bool {
        match key {
            SettingKey::Checkpoints => self.availability.checkpoints,
            SettingKey::Hooks => self.availability.hooks,
            SettingKey::Skills => self.availability.skills,
            SettingKey::Mcp => self.availability.mcp,
            // Nothing to defer without a server, unless the model loads its
            // companions itself (docs/tools/tool-search.md).
            SettingKey::ToolSearch => self.availability.mcp || self.availability.native_tools,
            SettingKey::ImageGen => self.availability.imagegen,
            // The two display rows need a terminal that can draw; the payload
            // row does not (`docs/rendering/images.md`).
            SettingKey::ShowImages | SettingKey::ImageWidth => self.availability.images,
            SettingKey::TerminalTitle => self.availability.terminal_title,
            SettingKey::PermissionMode => mode.is_some(),
            // Nowhere to keep an install id = nothing to turn on.
            SettingKey::Telemetry => self.availability.telemetry,
            // Nowhere to remember the day a check ran, or forbidden for the run.
            SettingKey::UpdateCheck => self.availability.update_check,
            // The same, or telemetry is off and the collector with it.
            SettingKey::Announcements => self.availability.announcements && self.telemetry_active(),
            _ => true,
        }
    }

    /// The value column's text for `key`, or [`UNAVAILABLE_LABEL`] for a row
    /// this session can't act on, whatever its stored preference is, so the
    /// menu never advertises a toggle that does nothing. No two values of a row
    /// read alike: [`choices`](Self::choices), [`cycle`](Self::cycle) and
    /// [`step`](Self::step) know the one in force by this text.
    #[must_use]
    pub fn value_text(&self, key: SettingKey, mode: Mode) -> String {
        if !self.is_available(key, mode) {
            return UNAVAILABLE_LABEL.to_string();
        }
        match key {
            SettingKey::ImageWidth => self.image_width.to_string(),
            SettingKey::TerminalTitle => self.terminal_title.label().to_string(),
            SettingKey::PermissionMode => mode.unwrap_or_default().label().to_string(),
            SettingKey::MaxToolCalls => limit_text(self.max_tool_calls),
            SettingKey::AskTimeout => wait_text(self.ask_timeout_secs),
            SettingKey::ErrorRetry => self.error_retry.to_string(),
            SettingKey::Temperature => temperature_text(self.temperature),
            SettingKey::AutoRecap => wait_text(self.auto_recap_secs),
            SettingKey::ToolSearch => self.tool_search.label().to_string(),
            // Every other row is a switch.
            _ if self.switch(key) == Some(true) => ON_LABEL.to_string(),
            _ => OFF_LABEL.to_string(),
        }
    }

    /// The values `key` offers, in the order [`cycle`](Self::cycle) and
    /// [`step`](Self::step) walk them, with the one in force and the app's
    /// default marked. A value the menu does not offer (a hand-edited file, an
    /// `ALTER_ZERO_*` override) comes first, so there is always one in force.
    /// None for an unavailable row, which has nothing to change to.
    #[must_use]
    pub fn choices(&self, key: SettingKey, mode: Mode) -> Vec<SettingChoice> {
        if !self.is_available(key, mode) {
            return Vec::new();
        }
        let current = self.value_text(key, mode);
        let default = Self::default().value_text(key, Some(PermissionMode::default()));
        let mut texts: Vec<String> = if key == SettingKey::PermissionMode {
            PermissionMode::ALL.map(|m| m.label().to_string()).into()
        } else {
            let offered = self.offered(key);
            offered.iter().map(|s| s.value_text(key, mode)).collect()
        };
        if !texts.contains(&current) {
            texts.insert(0, current.clone());
        }
        texts
            .into_iter()
            .map(|text| SettingChoice {
                current: text == current,
                default: text == default,
                text,
            })
            .collect()
    }

    /// Advance `key` to its next value, from the last back to the first,
    /// returning `true` when something moved. [`SettingKey::PermissionMode`] is
    /// **not** handled here — it lives on `App` and the caller routes it
    /// through Shift+Tab's path — and an unavailable setting refuses.
    pub fn cycle(&mut self, key: SettingKey) -> bool {
        self.take_offered(key, |len, at| Some(at.map_or(0, |at| (at + 1) % len)))
    }

    /// Move `key` one value along the ones it offers, `forward` or back, and
    /// stop at either end: the page's strip has ends, where Enter's
    /// [`cycle`](Self::cycle) comes round. Returns whether anything moved, and
    /// refuses what the cycle refuses.
    pub fn step(&mut self, key: SettingKey, forward: bool) -> bool {
        self.take_offered(key, |len, at| step_along(len, at, forward))
    }

    /// Put `key` on the offered value `next` picks, handed how many there are
    /// and where the one in force stands among them: by the text the page
    /// shows for it, `None` for one the menu does not offer. `false`, with
    /// nothing changed, for a row this blob can't change and a `next` of
    /// `None`.
    fn take_offered(
        &mut self,
        key: SettingKey,
        next: impl Fn(usize, Option<usize>) -> Option<usize>,
    ) -> bool {
        let mode = Some(PermissionMode::default());
        if !self.is_available(key, mode) {
            return false;
        }
        let offered = self.offered(key);
        let current = self.value_text(key, mode);
        let at = offered
            .iter()
            .position(|settings| settings.value_text(key, mode) == current);
        let Some(next) = next(offered.len(), at).and_then(|next| offered.get(next)) else {
            return false;
        };
        *self = *next;
        true
    }

    /// The flag behind a row that is a switch, or `None` for one that offers
    /// more than on and off.
    const fn switch_mut(&mut self, key: SettingKey) -> Option<&mut bool> {
        Some(match key {
            SettingKey::HideThinking => &mut self.hide_thinking,
            SettingKey::Verbose => &mut self.verbose,
            SettingKey::ShowImages => &mut self.show_images,
            SettingKey::AutoResizeImages => &mut self.auto_resize_images,
            SettingKey::AnimateMascot => &mut self.animate_mascot,
            SettingKey::ThreadTitle => &mut self.thread_title,
            SettingKey::Tools => &mut self.tools,
            SettingKey::Checkpoints => &mut self.checkpoints,
            SettingKey::AutoCompact => &mut self.auto_compact,
            SettingKey::PromptSuggestions => &mut self.prompt_suggestions,
            SettingKey::ProjectDocs => &mut self.project_docs,
            SettingKey::Hooks => &mut self.hooks,
            SettingKey::Skills => &mut self.skills,
            SettingKey::Mcp => &mut self.mcp,
            SettingKey::ImageGen => &mut self.imagegen,
            SettingKey::Announcements => &mut self.announcements,
            SettingKey::Tips => &mut self.tips,
            SettingKey::UpdateCheck => &mut self.update_check,
            SettingKey::Telemetry => &mut self.telemetry,
            SettingKey::ImageWidth
            | SettingKey::TerminalTitle
            | SettingKey::PermissionMode
            | SettingKey::MaxToolCalls
            | SettingKey::AskTimeout
            | SettingKey::ErrorRetry
            | SettingKey::Temperature
            | SettingKey::AutoRecap
            | SettingKey::ToolSearch => return None,
        })
    }

    /// What a switch is at ([`switch_mut`](Self::switch_mut)).
    fn switch(&self, key: SettingKey) -> Option<bool> {
        let mut settings = *self;
        settings.switch_mut(key).copied()
    }

    /// These settings with `key` at each value it offers, in the menu's order:
    /// the one list the strip, the cycle and the step all read. Empty for
    /// [`SettingKey::PermissionMode`], whose value `App` keeps.
    fn offered(&self, key: SettingKey) -> Vec<Self> {
        fn each<T: Copy>(
            settings: &SessionSettings,
            values: &[T],
            set: impl Fn(&mut SessionSettings, T),
        ) -> Vec<SessionSettings> {
            values
                .iter()
                .map(|&value| {
                    let mut offered = *settings;
                    set(&mut offered, value);
                    offered
                })
                .collect()
        }
        match key {
            SettingKey::PermissionMode => Vec::new(),
            SettingKey::ImageWidth => each(self, IMAGE_WIDTH_CHOICES, |s, v| s.image_width = v),
            SettingKey::TerminalTitle => {
                each(self, &TerminalTitleMode::ALL, |s, v| s.terminal_title = v)
            }
            SettingKey::MaxToolCalls => each(self, TOOL_CALL_CHOICES, |s, v| s.max_tool_calls = v),
            SettingKey::AskTimeout => {
                each(self, ASK_TIMEOUT_CHOICES, |s, v| s.ask_timeout_secs = v)
            }
            SettingKey::ErrorRetry => each(self, RETRY_CHOICES, |s, v| s.error_retry = v),
            SettingKey::Temperature => each(self, TEMPERATURE_CHOICES, |s, v| s.temperature = v),
            SettingKey::AutoRecap => each(self, AUTO_RECAP_CHOICES, |s, v| s.auto_recap_secs = v),
            SettingKey::ToolSearch => each(self, &ToolSearchMode::ALL, |s, v| s.tool_search = v),
            _ => each(self, &[true, false], |s, on| {
                if let Some(flag) = s.switch_mut(key) {
                    *flag = on;
                }
            }),
        }
    }

    /// Copy **one** setting's value out of `live` — the read-modify-write the
    /// boundary saves through (`save_permissions`' pattern).
    ///
    /// This is what keeps an `ALTER_ZERO_*` override from *sticking*: the
    /// startup blob merges the environment over the file, so writing the whole
    /// merged blob back would silently persist an override the user set for
    /// one run. Instead the boundary keeps the file's own copy and moves
    /// across only the key the user actually cycled. Availability is a host
    /// fact and never travels.
    pub fn copy_value(&mut self, key: SettingKey, live: &Self) {
        match key {
            SettingKey::HideThinking => self.hide_thinking = live.hide_thinking,
            SettingKey::Verbose => self.verbose = live.verbose,
            SettingKey::ShowImages => self.show_images = live.show_images,
            SettingKey::ImageWidth => self.image_width = live.image_width,
            SettingKey::AutoResizeImages => self.auto_resize_images = live.auto_resize_images,
            SettingKey::AnimateMascot => self.animate_mascot = live.animate_mascot,
            SettingKey::ThreadTitle => self.thread_title = live.thread_title,
            SettingKey::TerminalTitle => self.terminal_title = live.terminal_title,
            SettingKey::ErrorRetry => self.error_retry = live.error_retry,
            SettingKey::Tools => self.tools = live.tools,
            SettingKey::Checkpoints => self.checkpoints = live.checkpoints,
            SettingKey::AutoCompact => self.auto_compact = live.auto_compact,
            SettingKey::AutoRecap => self.auto_recap_secs = live.auto_recap_secs,
            SettingKey::PromptSuggestions => self.prompt_suggestions = live.prompt_suggestions,
            SettingKey::ProjectDocs => self.project_docs = live.project_docs,
            SettingKey::Hooks => self.hooks = live.hooks,
            SettingKey::Skills => self.skills = live.skills,
            SettingKey::Mcp => self.mcp = live.mcp,
            SettingKey::ToolSearch => self.tool_search = live.tool_search,
            SettingKey::ImageGen => self.imagegen = live.imagegen,
            SettingKey::Temperature => self.temperature = live.temperature,
            SettingKey::MaxToolCalls => self.max_tool_calls = live.max_tool_calls,
            SettingKey::AskTimeout => self.ask_timeout_secs = live.ask_timeout_secs,
            // Not ours — the posture persists per project in permissions.json.
            SettingKey::PermissionMode => {}
            // Not ours either — the switch persists per user in telemetry.json
            // (`docs/distribution/telemetry.md`).
            SettingKey::Telemetry => {}
            // Nor this one — update.json (`docs/distribution/update.md`).
            SettingKey::UpdateCheck => {}
            // …nor this one — tips.json (`docs/screen/tips.md`).
            SettingKey::Tips => {}
            // …nor this one — announcements.json
            // (`docs/distribution/announcements.md`).
            SettingKey::Announcements => {}
        }
    }

    /// Parse a `settings.json` body, best-effort: malformed or empty JSON
    /// yields the defaults rather than an error, so a corrupt file never blocks
    /// startup (`llm::Settings::parse`'s posture).
    #[must_use]
    pub fn parse(text: &str) -> Self {
        serde_json::from_str(text).unwrap_or_default()
    }

    /// Serialize to pretty JSON for writing back to `settings.json`.
    #[must_use]
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_string())
    }
}

/// The `settings.json` file: one [`SessionSettings`] entry per working
/// directory over the **seed** a directory with no entry starts from
/// (`docs/config/per-directory-state.md`).
///
/// ```json
/// {
///   "hide_thinking": false,
///   "projects": {
///     "/home/user/project": { "hide_thinking": false, "error_retry": 5 }
///   }
/// }
/// ```
///
/// The top-level keys are the seed — and the whole of a file written before
/// settings were per directory, so a saved `settings.json` keeps applying
/// everywhere until a directory changes something of its own. Each entry is a
/// **whole** blob (a diff from the defaults, like the seed), never a layer over
/// the seed: the diff format cannot tell a `true` left at its default from one
/// deliberately chosen, so layering would have no way to say "back to the
/// default" in a directory whose seed says otherwise.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SettingsFile {
    /// The knobs a directory with no entry of its own starts from. Never
    /// rewritten by the app (edit it by hand to change what a new directory
    /// starts with); a fresh install's is the defaults.
    #[serde(flatten)]
    pub seed: SessionSettings,
    /// One entry per working directory (its absolute path). Omitted when
    /// empty, so a file with no entries is byte-for-byte the old shape.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub projects: BTreeMap<String, SessionSettings>,
}

impl SettingsFile {
    /// Parse a `settings.json` body, best-effort: malformed or empty JSON
    /// yields the defaults rather than an error, so a corrupt file never blocks
    /// startup ([`SessionSettings::parse`]'s posture).
    #[must_use]
    pub fn parse(text: &str) -> Self {
        serde_json::from_str(text).unwrap_or_default()
    }

    /// Serialize to pretty JSON for writing back.
    #[must_use]
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_string())
    }

    /// What a session in `project` starts with: the directory's own entry,
    /// else the seed. Availability is a host fact the boundary injects after.
    #[must_use]
    pub fn settings_for(&self, project: &str) -> SessionSettings {
        self.projects.get(project).copied().unwrap_or(self.seed)
    }

    /// Record one cycled knob for `project`: take its entry (else the seed),
    /// move across only `key`'s value from the `live` blob
    /// ([`SessionSettings::copy_value`] — so an `ALTER_ZERO_*` override merged
    /// in at startup never sticks), and keep the result as the directory's own
    /// entry. The entry stays even when it equals the defaults: dropping it
    /// would let the seed back in, and a directory that cycled a knob back to
    /// its default has chosen that default.
    pub fn record_value(&mut self, project: &str, key: SettingKey, live: &SessionSettings) {
        let mut entry = self.settings_for(project);
        entry.copy_value(key, live);
        self.projects.insert(project.to_string(), entry);
    }
}

/// `skip_serializing_if` predicates: a field still at its default stays off the
/// wire, so the file only ever records what the user actually changed.
#[allow(clippy::trivially_copy_pass_by_ref)] // serde hands these a reference
fn is_false(v: &bool) -> bool {
    !*v
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_true(v: &bool) -> bool {
    *v
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_default_retry(v: &u32) -> bool {
    *v == crate::llm::retry::MAX_RETRIES
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_default_image_width(v: &u16) -> bool {
    *v == DEFAULT_IMAGE_WIDTH
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero(v: &usize) -> bool {
    *v == 0
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_default_ask_timeout(v: &u64) -> bool {
    *v == crate::ask::DEFAULT_ASK_TIMEOUT.as_secs()
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_default_auto_recap(v: &u64) -> bool {
    *v == crate::recap::DEFAULT_AUTO_RECAP.as_secs()
}

/// The deserialized value of a field the file never carries — `telemetry`
/// is `#[serde(skip)]`, so a plain `Default` would read it as `false` and a
/// parsed blob would silently turn the ping off.
const fn on() -> bool {
    true
}

/// A wait of `secs` seconds — or none for `0`, the **Ask timeout** and
/// **Auto recap** rows' `never`.
const fn wait(secs: u64) -> Option<std::time::Duration> {
    if secs == 0 {
        None
    } else {
        Some(std::time::Duration::from_secs(secs))
    }
}

/// A wait's value text: as a limit reads (`10m`, `1h`, `1m 30s` —
/// [`crate::app::format_timeout`]), or `never` for `0`.
fn wait_text(secs: u64) -> String {
    if secs == 0 {
        ASK_TIMEOUT_NEVER_LABEL.to_string()
    } else {
        crate::app::format_timeout(secs.saturating_mul(1000))
    }
}

/// A ceiling's value text: the number, or `no limit` for `0`.
fn limit_text(limit: usize) -> String {
    if limit == 0 {
        NO_LIMIT_LABEL.to_string()
    } else {
        limit.to_string()
    }
}

/// A temperature's value text: `default` for `None`, else the number in full,
/// with one decimal place at least (`1.0`, `0.99`). Rounded, `0.99` would pass
/// for the `1.0` the row offers.
fn temperature_text(t: Option<f32>) -> String {
    t.map_or_else(
        || TEMPERATURE_DEFAULT_LABEL.to_string(),
        |t| format!("{t:?}"),
    )
}

/// One step along a strip of `len` values from the one at `at`, or `None` at
/// the end it would leave by. A value the strip does not offer is shown ahead
/// of it, so a step forward joins it at the front.
pub(crate) const fn step_along(len: usize, at: Option<usize>, forward: bool) -> Option<usize> {
    let next = match (at, forward) {
        (Some(at), true) => at + 1,
        (None, true) => 0,
        (Some(at), false) if at > 0 => at - 1,
        (_, false) => return None,
    };
    if next < len { Some(next) } else { None }
}

#[cfg(test)]
mod tests;
