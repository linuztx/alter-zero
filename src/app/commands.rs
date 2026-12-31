//! The slash-command palette: the [`COMMANDS`] registry, the `/token` filter
//! behind it, and the [`App`](super::App) side of opening, scrolling, and
//! running the highlighted command.
//!
//! Each command's behaviour is documented where the feature lives —
//! `docs/slash-commands/copy.md`, `docs/slash-commands/init.md`, `docs/slash-commands/goal.md`,
//! `docs/context/compact.md`, `docs/sessions/resume.md`,
//! `docs/sessions/fork.md` — and a mid-turn rejection surfaces as a toast
//! rather than a scrollback bullet (`docs/screen/toast.md`).
//!
//! The registry is static, but the palette is not quite: the active model's
//! **speed tiers** each get a row of their own — `/fast`, `/ultrafast`,
//! whatever the listing names — spliced in after `/model` by
//! [`App::commands`], codex's `SlashCommandItem::ServiceTier`
//! (`docs/llm/fast-mode.md`). Nothing about a tier is hardcoded here: the rows
//! are built from what the record said, so a tier the backend adds tomorrow
//! is a command the day it is listed.
//!
//! A model that lists **persistent mode** gets `/persistent` behind them, by
//! the same rule (`docs/llm/persistent-mode.md`).
//!
//! The **skills** a user may start follow. A row of theirs runs nothing: it
//! fills in `/name `, and the message that opens is what starts the skill
//! (`docs/input/slash-skills.md`). Last come the prompts the session's MCP
//! servers offer (`docs/extensions/mcp-prompts.md`).

use std::borrow::Cow;
use std::sync::Arc;

use super::*;
use crate::llm::persistent::PERSISTENT_LABEL;
use crate::mcp::McpPromptCommand;
use crate::skills::{SkillError, SkillMetadata, opening_skill_name, unloaded_skill_error};

/// The toast shown when `/copy` writes the last response to the clipboard —
/// codex's info event, verbatim. See `docs/slash-commands/copy.md`.
pub const COPY_OK_NOTICE: &str = "Copied last message to clipboard";

/// The toast shown when `/copy` finds no assistant response to copy — codex's
/// wording, but not its error kind: nothing failed, so it is the
/// [`Action::Toast`] `/export` and `/compact` raise when they have nothing to
/// act on. See `docs/slash-commands/copy.md`, `docs/screen/toast.md`.
pub const COPY_EMPTY_NOTICE: &str = "No agent response to copy";

/// The transient toast shown when `/resume` is run while a turn is active —
/// codex blocks the command mid-task (`slash_command_blocked_by_active_task`)
/// instead of racing the stream (it would swap the whole conversation). Shown as
/// an [`Action::Toast`] rather than a committed message — a soft rejection the
/// user needn't keep. See `docs/sessions/resume.md` / `docs/screen/toast.md`.
pub const RESUME_BUSY_NOTICE: &str = "/resume is disabled while a task is in progress";

/// The transient toast shown when `/fork` is run while a turn is active —
/// codex refuses its `/fork` mid-task too: the copy would be taken of a
/// conversation the stream is still writing. The `/resume` toast pattern.
/// See `docs/sessions/fork.md` / `docs/screen/toast.md`.
pub const FORK_BUSY_NOTICE: &str = "/fork is disabled while a task is in progress";

/// The transient toast shown when `/fork` finds nothing to fork: no input of
/// the user's yet (`session::preview_of`). Codex wants a turn before it
/// forks, and a conversation without one never lists in `/resume`, so
/// neither it nor its copy could be found again. See `docs/sessions/fork.md`.
pub const FORK_EMPTY_NOTICE: &str = "Nothing to fork";

/// Codex's `/init` prompt (`prompts/init.md`, its `prompt_for_init_command.md`
/// shortened): generate an `AGENTS.md` contributor guide — never overwriting an
/// existing one. Submitted as a **regular user turn** ([`Action::Submit`]), so
/// the model's agentic tool loop does the exploring and writing; the prompt is
/// the whole feature. See `docs/slash-commands/init.md`.
pub const INIT_PROMPT: &str = include_str!("../../prompts/init.md");

/// The transient toast shown when `/init` is run while a turn is active —
/// codex disables it during a task (`available_during_task`); submitting would
/// race the running stream with a second turn. The `/compact` toast pattern.
/// See `docs/slash-commands/init.md` / `docs/screen/toast.md`.
pub const INIT_BUSY_NOTICE: &str = "/init is disabled while a task is in progress";

/// The transient toast shown when `/compact` is run while a turn is active —
/// codex disables it during a task (`available_during_task`); ours rejects with
/// the `/resume` toast pattern. See `docs/context/compact.md` / `docs/screen/toast.md`.
pub const COMPACT_BUSY_NOTICE: &str = "/compact is disabled while a task is in progress";

/// The transient toast shown when `/compact` finds nothing to summarize — an
/// empty conversation would send the bare summarization prompt to the model
/// and "summarize" nothing. See `docs/context/compact.md`.
pub const COMPACT_EMPTY_NOTICE: &str = "Nothing to compact";

/// What running a slash command does. The palette dispatches one of these on
/// select; `App::run_selected_command` turns it into an [`Action`] for the loop.
/// Wiring a stub up later is just swapping its effect here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandEffect {
    /// Clear the conversation history (`/clear`).
    Clear,
    /// Copy the last assistant response to the clipboard (`/copy`) — the
    /// confirmation surfaces as a toast, not a scrollback message. See
    /// `docs/slash-commands/copy.md` / `docs/screen/toast.md`.
    Copy,
    /// Open the read-only `/export` page: the whole conversation as plain
    /// text, copied to the clipboard or saved to a file in the cwd —
    /// `/copy`'s sibling. Works **mid-turn** like `/donate` (it only
    /// replaces the composer; the export carries the live tail exactly as
    /// Ctrl+O shows it) — or, with nothing recorded, rejects with an
    /// [`EXPORT_EMPTY_NOTICE`] toast. See `docs/slash-commands/export.md`.
    Export,
    /// Run codex's `/init`: submit the canned [`INIT_PROMPT`] as a regular
    /// user turn asking the model to generate an `AGENTS.md` contributor
    /// guide (`docs/slash-commands/init.md`) — or reject with an [`INIT_BUSY_NOTICE`] toast
    /// while a turn is active (codex's `available_during_task` is `false`).
    Init,
    /// Run codex's `/compact`: a summarization turn whose reply becomes the
    /// context bridge (`docs/context/compact.md`) — or reject with a
    /// [`COMPACT_BUSY_NOTICE`] toast while a turn is active (codex disables
    /// it mid-task) / a [`COMPACT_EMPTY_NOTICE`] toast when the derived
    /// context is empty.
    Compact,
    /// Open the read-only `/context` page: what fills the context window,
    /// by category, and what the provider said about the last request and
    /// the cache. Works **mid-turn** like `/donate` — it only replaces the
    /// composer, and it is live. See `docs/context/context-usage.md`.
    Context,
    /// Open the read-only `/usage` page: every signed-in subscription's
    /// usage against its plan, read off the providers. Works **mid-turn**
    /// like `/context` — it only replaces the composer, and it is live. See
    /// `docs/slash-commands/usage.md`.
    Usage,
    /// Ask whether to put the conversation away (`/archive`): the
    /// confirmation page opens, and its Yes has the loop move the file to
    /// the archive and start a new conversation as `/clear` does. Works
    /// **mid-turn**, the page warning that the turn will stop; rejected
    /// with an [`ARCHIVE_EMPTY_NOTICE`] toast before the user has said
    /// anything. See `docs/sessions/archive.md`.
    Archive,
    /// Write where the work stands and what is next (`/recap`): one request
    /// of its own beside the conversation, whose answer lands as a cell only
    /// the user reads. Rejected with a [`RECAP_BUSY_NOTICE`] toast while a
    /// turn is active, a [`RECAP_RUNNING_NOTICE`] one while a recap is being
    /// written, a [`RECAP_EMPTY_NOTICE`] one before the user has said
    /// anything, and a [`RECAP_AGENT_VIEW_NOTICE`] one in an agent's session.
    /// See `docs/slash-commands/recap.md`.
    Recap,
    /// Open the `/resume` session picker — or reject with a
    /// [`RESUME_BUSY_NOTICE`] toast while a turn is active (codex blocks it
    /// mid-task; it swaps the whole conversation). See `docs/sessions/resume.md`.
    Resume,
    /// Continue in a copy of the conversation (`/fork`, codex's): the loop
    /// records it on to a file of its own under a new id, and the original
    /// stays as it was at the fork, to `/resume`. Rejected with a
    /// [`FORK_BUSY_NOTICE`] toast while a turn is active, and with a
    /// [`FORK_EMPTY_NOTICE`] one before the user has said anything. See
    /// `docs/sessions/fork.md`.
    Fork,
    /// Move the session into another checkout of the repository — a new git
    /// worktree or one that exists — or browse and remove them (`/worktree`).
    /// Rejected with a [`WORKTREE_BUSY_NOTICE`] toast while a turn is active,
    /// a [`WORKTREE_BACKGROUND_NOTICE`] one while a background shell or
    /// subagent runs and a [`WORKTREE_TASKS_NOTICE`] one while an MCP server
    /// runs a task. See `docs/sessions/worktree.md`.
    Worktree,
    /// Move the session to another directory (`/cd <path>`), the conversation
    /// with it: home when no path is typed. Rejected as `/worktree` is, with
    /// a [`CD_BUSY_NOTICE`], a [`CD_BACKGROUND_NOTICE`] or a
    /// [`CD_TASKS_NOTICE`] toast. See `docs/sessions/cd.md`.
    Cd,
    /// Review the working tree and index in a full-screen Git diff viewer.
    Diff,
    /// View or set the conversation's goal. Tab offers its control words
    /// in the palette band. See `docs/slash-commands/goal.md`.
    Goal,
    /// Open the inline `/model` picker. Works **mid-turn** — it only replaces the
    /// composer, never the running turn (which streams on its own thread); a
    /// switch only rebinds the *next* turn's backend. See `docs/llm/llm.md` /
    /// `docs/screen/toast.md`.
    Model,
    /// Toggle one of the active model's **speed tiers** — codex's per-tier
    /// commands, `/fast`, `/ultrafast`, … (`docs/llm/fast-mode.md`). The row
    /// exists only while the model's record lists the tier, and running it
    /// selects the tier — or, when it is the selection already, standard —
    /// riding the *next* request as `service_tier`, so it works mid-turn
    /// exactly as Ctrl+T does. The tier rides the effect so the row is
    /// self-describing: it is the one effect no static registry entry
    /// carries, since the rows are built from the listing.
    ServiceTier(ServiceTier),
    /// Turn persistent mode on or off (`/persistent`), on a model whose
    /// record lists it. A tier's row in every way: spliced in behind
    /// `/model`, works mid-turn, applies from the next turn. See
    /// `docs/llm/persistent-mode.md`.
    Persistent,
    /// Open the `/effort` page: the active model's thinking levels as a
    /// slider — Ctrl+T's cycle laid out, with what each level is for and
    /// the model's default marked. Works **mid-turn** like `/model`; on a
    /// model with no thinking it answers with Ctrl+T's toast instead. See
    /// `docs/slash-commands/effort.md`.
    Effort,
    /// Open the inline `/login` API-key onboarding flow. Works **mid-turn** like
    /// `/model` — saving a key never touches the running turn. See `docs/llm/llm.md`
    /// / `docs/screen/toast.md`.
    Login,
    /// Choose a saved credential to remove between turns (docs/providers/logout.md).
    Logout,
    /// Open the inline `/settings` menu — the session's togglable knobs.
    /// Works **mid-turn** like `/model`: it only replaces the composer, and a
    /// change that rebuilds the backend rebinds the *next* turn. See
    /// `docs/config/settings.md`.
    Settings,
    /// Open the read-only `/hooks` browser over the configured lifecycle
    /// hooks. Works **mid-turn** like `/model` — browsing touches nothing.
    /// See `docs/extensions/hooks-menu.md`.
    Hooks,
    /// Open the inline `/skills` browser: every discovered skill, each one
    /// enable/disable-able. Works **mid-turn** like `/hooks` — the menu only
    /// replaces the composer, and a toggle binds the *next* turn's request.
    /// See `docs/extensions/skills.md`.
    Skills,
    /// Open the inline `/theme` picker: the colour themes, previewed on real
    /// cells. Works **mid-turn** like `/settings` — it only replaces the
    /// composer. See `docs/rendering/theme.md`.
    Theme,
    /// Open the inline `/mascot` picker: the banner mascots, previewed live.
    /// Works **mid-turn** like `/settings` — it only replaces the composer.
    /// See `docs/screen/mascot.md`.
    Mascot,
    /// Open the inline `/spinner` picker: the status line's spinner styles,
    /// previewed live. Works **mid-turn** like `/mascot` — it only replaces
    /// the composer. See `docs/screen/spinner.md`.
    Spinner,
    /// Open the inline `/mcp` manager: every declared MCP server, its live
    /// status, tools, and the authenticate/reconnect/disable operations.
    /// Works **mid-turn** like `/hooks` — it only replaces the composer;
    /// connection work runs on worker threads either way. See `docs/extensions/mcp.md`.
    Mcp,
    /// Open the `/plugins` page: the plugins of the added marketplaces, to
    /// install, update, toggle and remove, and the marketplaces themselves.
    /// Works **mid-turn** like `/mcp` — it only replaces the composer, and
    /// every operation runs on a worker. See `docs/extensions/plugins.md`.
    Plugins,
    /// Open the read-only `/donate` page: the project's crypto donation
    /// addresses, each one copyable. Works **mid-turn** like `/hooks` — it
    /// only replaces the composer. See `docs/slash-commands/donate.md`.
    Donate,
    /// Open the read-only `/sponsor` page: the developer's sponsor page and
    /// contact address, each copyable. Works **mid-turn** like `/donate`.
    /// See `docs/slash-commands/sponsor.md`.
    Sponsor,
    /// Open the read-only `/discord` page: the invite to the Alter Zero
    /// Discord server, copyable. Works **mid-turn** like `/sponsor`. See
    /// `docs/slash-commands/discord.md`.
    Discord,
    /// Open the `/secrets` page: the user's secrets — credentials the agent
    /// uses by placeholder without ever seeing the value — to add, edit and
    /// delete. Works **mid-turn** like `/skills`: it only replaces the
    /// composer, and a change reaches the very next tool call. See
    /// `docs/slash-commands/secrets.md`.
    Secrets,
    /// Exit the app (`/quit` — codex's `/quit`/`/exit`, "exit Codex").
    Quit,
    /// Fill in a skill's `/name `. The message it opens is what starts the
    /// skill, so the row itself runs nothing (`docs/input/slash-skills.md`).
    Skill,
    /// The same for a skill an MCP server offers (`/server:skill`), whose
    /// row says so (`docs/extensions/mcp-skills.md`).
    McpSkill,
    /// Run a prompt an MCP server offers (`/server:prompt`), or write it
    /// into the box when it still needs an argument. See
    /// `docs/extensions/mcp-prompts.md`.
    McpPrompt(Arc<McpPromptCommand>),
}

/// One entry in the slash-command palette: how it shows (`name`/`description`)
/// and what it does (`effect`). The static registry ([`COMMANDS`]) holds the
/// **built-in** rows, borrowed for the program's life; a **tier** row
/// ([`SlashCommand::tier`]) is built per session from what the active
/// model's listing says, and a **skill's** ([`SlashCommand::skill`]) from
/// what was found on disk or an MCP server lists. Those own their strings —
/// hence the `Cow`s, which let one type serve all three without the registry
/// giving up being a `const`.
/// Adding a built-in command is a one-line addition to [`COMMANDS`]; the
/// palette, filtering, and scrolling don't change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlashCommand {
    /// The command name **without** the leading slash (e.g. `"clear"`),
    /// lowercase but for a plugin's skill, which keeps its author's capitals.
    pub name: Cow<'static, str>,
    /// A one-line description shown dimmed beside the name in the palette.
    pub description: Cow<'static, str>,
    /// What selecting it does.
    pub effect: CommandEffect,
}

impl SlashCommand {
    /// A built-in row — what the [`COMMANDS`] table is made of.
    #[must_use]
    pub const fn builtin(
        name: &'static str,
        description: &'static str,
        effect: CommandEffect,
    ) -> Self {
        Self {
            name: Cow::Borrowed(name),
            description: Cow::Borrowed(description),
            effect,
        }
    }

    /// The row for one speed tier the active model lists — codex's
    /// `ServiceTierCommand`: named by [`ServiceTier::command_name`] (`fast`,
    /// `ultrafast`), described by the backend's own cost statement for the
    /// tier (`1.5x speed, increased usage` — the price of the speed said
    /// where it is bought, which is the half a user cannot see coming) or,
    /// when the record gave none, `Toggle {label} mode`, and carrying the
    /// tier as its effect. `None` for a tier whose name leaves no palette
    /// token at all.
    #[must_use]
    pub fn tier(tier: &ServiceTier) -> Option<Self> {
        let name = tier.command_name();
        if name.is_empty() {
            return None;
        }
        let description = if tier.description.is_empty() {
            format!("Toggle {} mode", tier.label())
        } else {
            tier.description.clone()
        };
        Some(Self {
            name: Cow::Owned(name),
            description: Cow::Owned(description),
            effect: CommandEffect::ServiceTier(tier.clone()),
        })
    }

    /// The row for persistent mode on a model that lists it: the record's own
    /// line for the level, or `Toggle persistent mode` when it gave none, and
    /// what Enter does once the mode is on.
    #[must_use]
    pub fn persistent(state: &PersistentState) -> Self {
        let description = if state.on {
            Cow::Borrowed("Turn persistent mode off")
        } else if state.support.description.is_empty() {
            Cow::Borrowed("Toggle persistent mode")
        } else {
            Cow::Owned(state.support.description.clone())
        };
        Self {
            name: Cow::Borrowed(PERSISTENT_LABEL),
            description,
            effect: CommandEffect::Persistent,
        }
    }

    /// The row that names one skill. Its description was written for the
    /// model and may be a YAML block of several lines; the row is one.
    #[must_use]
    pub fn skill(skill: &SkillMetadata) -> Self {
        let words: Vec<&str> = skill.description.split_whitespace().collect();
        Self {
            name: Cow::Owned(skill.name.clone()),
            description: Cow::Owned(words.join(" ")),
            effect: if skill.mcp.is_some() {
                CommandEffect::McpSkill
            } else {
                CommandEffect::Skill
            },
        }
    }

    /// The row for a prompt an MCP server offers, described by the first
    /// line of what the server says it does.
    #[must_use]
    pub fn prompt(command: &Arc<McpPromptCommand>) -> Self {
        Self {
            name: Cow::Owned(command.name.clone()),
            description: Cow::Owned(command.summary().to_string()),
            effect: CommandEffect::McpPrompt(Arc::clone(command)),
        }
    }
}

/// Does a message that opens with `/` and `skill`'s name start it
/// (`docs/input/slash-skills.md` *The rules*)? Not a skill the model alone may
/// start, nor one a built-in command shares its name with: the command keeps
/// it, whatever its letter case, as it does in the palette.
#[must_use]
pub(crate) fn starts_by_name(skill: &SkillMetadata) -> bool {
    skill.invocation.user && !is_builtin(&skill.name)
}

/// Is the file `error` is about in a folder called `name`? A file nothing
/// could be read from names no skill but the one its folder is called.
fn in_folder(error: &SkillError, name: &str) -> bool {
    let folder = error.path.parent().and_then(std::path::Path::file_name);
    folder.is_some_and(|folder| folder.eq_ignore_ascii_case(name))
}

/// Is `name` a built-in command's?
fn is_builtin(name: &str) -> bool {
    COMMANDS
        .iter()
        .any(|command| command.name.eq_ignore_ascii_case(name))
}

/// The built-in slash commands, in the order they list in the palette. Adding
/// a command is a one-line entry here plus an effect arm in
/// `run_selected_command`; the palette, filtering, and scrolling don't change.
/// The speed-tier rows are deliberately **not** here: they are what the
/// active model lists, spliced in after `/model` by [`App::commands`].
pub const COMMANDS: &[SlashCommand] = &[
    SlashCommand::builtin("clear", "Clear the conversation", CommandEffect::Clear),
    SlashCommand::builtin(
        "copy",
        "Copy the last response to the clipboard",
        CommandEffect::Copy,
    ),
    // `/copy`'s sibling: the whole conversation, to the clipboard or a file.
    SlashCommand::builtin(
        "export",
        "Copy or save the conversation as plain text",
        CommandEffect::Export,
    ),
    // Codex says "…with instructions for Codex" — the palette keeps its
    // descriptions concise and product-name-free.
    SlashCommand::builtin(
        "init",
        "Create an AGENTS.md contributor guide",
        CommandEffect::Init,
    ),
    // Codex's wording ("summarize conversation to prevent hitting the
    // context limit") was the palette's longest row; this says the same
    // thing inside the standard 80-column description room.
    SlashCommand::builtin(
        "compact",
        "Summarize the conversation to free up context",
        CommandEffect::Compact,
    ),
    // The window's two commands sit together: the one that frees it, then
    // the one that shows what fills it (`/init` keeps codex's place right
    // before `/compact`).
    SlashCommand::builtin(
        "context",
        "Show what fills the context window",
        CommandEffect::Context,
    ),
    // …and, beside them, what is left of the plan those windows bill to.
    SlashCommand::builtin(
        "usage",
        "Show your subscriptions' usage limits",
        CommandEffect::Usage,
    ),
    // The command that puts a conversation away, beside the one that brings
    // it back (docs/sessions/archive.md). Nothing else starts with `a`.
    SlashCommand::builtin(
        "archive",
        "Archive the conversation and start a new one",
        CommandEffect::Archive,
    ),
    SlashCommand::builtin("resume", "Resume a saved chat", CommandEffect::Resume),
    // …and the command that says where its work stands
    // (docs/slash-commands/recap.md). Behind /resume, whose `/re` it shares.
    SlashCommand::builtin(
        "recap",
        "Recap where the work stands and what is next",
        CommandEffect::Recap,
    ),
    // The active model's speed tiers list right after this row
    // (`App::commands`).
    SlashCommand::builtin("model", "Switch the active model", CommandEffect::Model),
    // …then, behind them, the model's other qualifier: how hard it thinks.
    SlashCommand::builtin(
        "effort",
        "Choose the thinking effort",
        CommandEffect::Effort,
    ),
    // Codex lists its fork right after /resume, but its tier commands come
    // first: here they follow /model, so a /fork beside /resume would take
    // the `/f` + Enter that toggles /fast (docs/sessions/fork.md).
    SlashCommand::builtin(
        "fork",
        "Continue in a copy of the current chat",
        CommandEffect::Fork,
    ),
    SlashCommand::builtin(
        "worktree",
        "Work in a separate git worktree of this repository",
        CommandEffect::Worktree,
    ),
    // The same move to any directory. Behind the other `/c` commands, so
    // `/c` and Enter still clear (docs/sessions/cd.md).
    SlashCommand::builtin("cd", "Change the working directory", CommandEffect::Cd),
    SlashCommand::builtin("diff", "Review Git changes", CommandEffect::Diff),
    SlashCommand::builtin(
        "goal",
        "Set or view the goal for a long-running task",
        CommandEffect::Goal,
    ),
    SlashCommand::builtin(
        "login",
        "Sign in, add an API key, or connect a local model",
        CommandEffect::Login,
    ),
    SlashCommand::builtin(
        "logout",
        "Remove a saved API key or OAuth sign-in",
        CommandEffect::Logout,
    ),
    SlashCommand::builtin("settings", "Open settings menu", CommandEffect::Settings),
    SlashCommand::builtin("theme", "Choose the colour theme", CommandEffect::Theme),
    SlashCommand::builtin("mascot", "Choose the banner mascot", CommandEffect::Mascot),
    SlashCommand::builtin(
        "spinner",
        "Choose the status spinner style",
        CommandEffect::Spinner,
    ),
    SlashCommand::builtin(
        "hooks",
        "Browse hooks and trust or stop trusting each one",
        CommandEffect::Hooks,
    ),
    SlashCommand::builtin(
        "skills",
        "Browse skills and enable or disable each one",
        CommandEffect::Skills,
    ),
    SlashCommand::builtin("mcp", "Manage MCP servers", CommandEffect::Mcp),
    SlashCommand::builtin(
        "plugins",
        "Browse, install and manage plugins",
        CommandEffect::Plugins,
    ),
    SlashCommand::builtin(
        "donate",
        "Support the project with a crypto donation",
        CommandEffect::Donate,
    ),
    SlashCommand::builtin(
        "sponsor",
        "Sponsor the developer or get in touch",
        CommandEffect::Sponsor,
    ),
    // …and, beside the two pages that ask for support, the one that asks
    // the reader in.
    SlashCommand::builtin(
        "discord",
        "Join the community on Discord",
        CommandEffect::Discord,
    ),
    SlashCommand::builtin(
        "secrets",
        "Store credentials the agent uses but never sees",
        CommandEffect::Secrets,
    ),
    SlashCommand::builtin("quit", "Exit the app", CommandEffect::Quit),
];

/// The open slash-command palette: which match row is highlighted. The matches
/// themselves are derived from the input on demand ([`matching_commands`]); only
/// the highlight is stored. `None` on [`App`] means the palette is closed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandMenu {
    /// Index of the highlighted command within the current filtered matches.
    pub selected: usize,
}

/// The slash-command query in `input`, if it is a **bare command token**: a
/// leading `/` followed by no whitespace (so `/`, `/cl`, `/clear` qualify, but
/// `ask /clear`, `/clear me`, and `/a\nb` do not — a space or newline ends it)
/// and by no second `/`, which makes it a path: `/etc/hosts` is a message.
/// After a `:` it is part of an MCP prompt's name, `/notes:daily/plan`
/// (`docs/extensions/mcp-prompts.md`).
/// `Some("")` for a lone `/` (lists everything). Codex's repeated-o
/// spelling of `/goal` highlights the same row as the short spelling.
#[must_use]
pub fn command_query(input: &str) -> Option<&str> {
    let rest = input.strip_prefix('/')?;
    let is_path = rest
        .split_once('/')
        .is_some_and(|(first, _)| !first.contains(':'));
    if is_path || rest.contains(char::is_whitespace) {
        None
    } else if rest.len() > "goal".len() && goal_suffix(input) == Some("") {
        Some("goal")
    } else {
        Some(rest)
    }
}

/// Enter and Tab share the same vocabulary. The order is the one displayed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GoalControl {
    Clear,
    Edit,
    Pause,
    Resume,
}

impl GoalControl {
    const ALL: &[Self] = &[Self::Clear, Self::Edit, Self::Pause, Self::Resume];

    pub(crate) const fn word(self) -> &'static str {
        match self {
            Self::Clear => "clear",
            Self::Edit => "edit",
            Self::Pause => "pause",
            Self::Resume => "resume",
        }
    }

    pub(super) fn parse(argument: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|c| c.word().eq_ignore_ascii_case(argument))
    }
}

/// Only a leading command accepts arguments. Like Codex, accept one or
/// more o's in goal. Preserve whitespace and byte positions for Tab.
fn goal_suffix(input: &str) -> Option<&str> {
    let (start, tail) = input.split_at_checked("/go".len())?;
    if !start.eq_ignore_ascii_case("/go") {
        return None;
    }
    let (end, rest) = tail
        .trim_start_matches(['o', 'O'])
        .split_at_checked("al".len())?;
    (end.eq_ignore_ascii_case("al") && (rest.is_empty() || rest.starts_with(char::is_whitespace)))
        .then_some(rest)
}

/// The command's byte length and literal argument on submission.
pub(super) fn goal_args(input: &str) -> Option<(usize, &str)> {
    let suffix = goal_suffix(input)?;
    Some((input.len() - suffix.len(), suffix.trim()))
}

/// The same live matches drive the palette, navigation and Tab. The prefix
/// for filtering stops at the caret, but Tab replaces the entire word.
pub(crate) struct GoalCompletions {
    pub(crate) choices: &'static [GoalControl],
    pub(crate) selected: usize,
    range: Range<usize>,
}

/// The rows of `commands` that `query` finds, ignoring letter case — the
/// palette's filter over [`App::commands`]. A row is found by the start of
/// its name or of any part after a `:`: `/gre` finds a plugin's skill
/// `hello:greet`. They keep their order, but for a name typed in full, which
/// comes first: Enter acts on that row, and one skill's name is often how
/// another's begins. An empty query matches everything.
///
/// So does a prompt typed in full without its server's name, though only
/// ahead of the other prompts: a server must not change what `/c` and Enter
/// run.
#[must_use]
pub fn matching_commands<'a>(commands: &'a [SlashCommand], query: &str) -> Vec<&'a SlashCommand> {
    let opens = |text: &str| {
        text.get(..query.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(query))
    };
    let mut found: Vec<&SlashCommand> = commands
        .iter()
        .filter(|c| {
            opens(&c.name)
                || c.name
                    .match_indices(':')
                    .any(|(at, _)| opens(&c.name[at + 1..]))
        })
        .collect();
    // Stable, so only those rows move.
    found.sort_by_key(|c| match &c.effect {
        _ if c.name.eq_ignore_ascii_case(query) => 0,
        CommandEffect::McpPrompt(prompt) if prompt.own_name().eq_ignore_ascii_case(query) => 2,
        CommandEffect::McpPrompt(_) => 3,
        _ => 1,
    });
    found
}

impl App {
    /// The palette's rows for this session: [`COMMANDS`] with one row per
    /// speed tier the active model lists spliced in **right after `/model`**
    /// — where codex inserts its tier commands, a tier being a fact about
    /// the model just switched to (`docs/llm/fast-mode.md`). Built from
    /// [`App::speed`] on demand rather than stored, so the rows can never
    /// disagree with the state the footer and the next request read; a
    /// built-in's clone is a borrowed pointer copy, so a keystroke's rebuild
    /// costs nothing. A tier whose name leaves no palette token, or whose
    /// name is a listed command's already — a built-in must never be
    /// shadowed, `/model` being the door to everything else — gets no row.
    ///
    /// The skills a user may start come after all of them, in the order they
    /// were found, so a prefix that reached a command before any skill was
    /// installed still does: `/com` and Enter run `/compact`, not `/commit`.
    /// One whose name is a command's gets no row either, not even where that
    /// command has none itself, as `/goal` has none in an agent's view.
    ///
    /// The MCP servers' prompts are last, where a server that connects or
    /// changes its list moves no other row. An agent's session has none of
    /// them, nor `/goal`: both start the main conversation's turns.
    #[must_use]
    pub fn commands(&self) -> Vec<SlashCommand> {
        let tiers = self
            .speed
            .as_ref()
            .map_or(&[][..], |speed| speed.tiers.as_slice());
        let mut commands: Vec<SlashCommand> = Vec::with_capacity(COMMANDS.len() + tiers.len());
        for command in COMMANDS {
            if command.effect == CommandEffect::Goal && self.agent_view.is_some() {
                continue;
            }
            commands.push(command.clone());
            if command.effect != CommandEffect::Model {
                continue;
            }
            let persistent = self.persistent.as_ref().map(SlashCommand::persistent);
            for row in tiers
                .iter()
                .filter_map(SlashCommand::tier)
                .chain(persistent)
            {
                let taken = |c: &SlashCommand| c.name == row.name;
                if !COMMANDS.iter().any(taken) && !commands.iter().any(taken) {
                    commands.push(row);
                }
            }
        }
        for skill in self.skills.iter().filter(|skill| starts_by_name(skill)) {
            let listed = |c: &SlashCommand| c.name.eq_ignore_ascii_case(&skill.name);
            if !commands.iter().any(listed) {
                commands.push(SlashCommand::skill(skill));
            }
        }
        if self.agent_view.is_none() {
            let prompts = self.mcp_prompts.commands().iter();
            commands.extend(
                prompts
                    .filter(|prompt| self.startable_skill(&prompt.name).is_none())
                    .map(SlashCommand::prompt),
            );
        }
        commands
    }

    /// The names of the skills `texts` start, each message the one it opens on
    /// (`docs/input/slash-skills.md`).
    #[must_use]
    pub fn skills_started_by(&self, texts: &[String]) -> Vec<String> {
        texts
            .iter()
            .filter_map(|text| self.startable_skill(opening_skill_name(text)?))
            .map(|skill| skill.name.clone())
            .collect()
    }

    /// The listed skill that a message opening with `/` and `name` starts.
    pub(super) fn startable_skill(&self, name: &str) -> Option<&SkillMetadata> {
        self.skills
            .iter()
            .find(|skill| skill.name.eq_ignore_ascii_case(name) && starts_by_name(skill))
    }

    /// Why a turn that opens on `texts` can't be sent: one of them runs a
    /// skill that is not there to run (`docs/input/slash-skills.md` *When a
    /// skill does not load*). It was among `had` before the turn looked for
    /// skills again, or its file is one of the `broken` ones that look found.
    /// A name that is neither is a word like any other.
    #[must_use]
    pub fn missing_skill(
        &self,
        texts: &[String],
        had: &[String],
        broken: &[SkillError],
    ) -> Option<String> {
        // The knobs alone: a user's only skill going makes skills unavailable.
        if !(self.settings.tools && self.settings.skills) {
            return None;
        }
        texts.iter().find_map(|text| {
            let name = opening_skill_name(text)?;
            if is_builtin(name) || self.startable_skill(name).is_some() {
                return None;
            }
            let why = match broken.iter().find(|error| in_folder(error, name)) {
                Some(error) => &error.message,
                None if had.iter().any(|had| had.eq_ignore_ascii_case(name)) => {
                    "no skill you can start has that name any more"
                }
                None => return None,
            };
            Some(unloaded_skill_error(name, why))
        })
    }

    /// Re-derive the palette after an edit. Opens it when the input *becomes* a
    /// command token, clamps the highlight when the filter narrows, and closes it
    /// when the input stops being a command token. The `had_query` flag (the state
    /// *before* the edit) makes Esc sticky: once dismissed, editing within the same
    /// token won't reopen the palette — only leaving and re-entering command mode
    /// (a None→Some transition) does.
    pub(super) fn refresh_command_menu(&mut self, had_query: bool) {
        self.goal_selection = None;
        self.prompt_band_hidden = false;
        self.refresh_cd_band();
        // In shell mode the whole draft is a literal command — a leading `/`
        // there (e.g. `!/usr/bin/env`) is a path, never the palette. In an
        // agent chat even bare `/goal` belongs to the agent as a message.
        if self.shell_mode
            || (self.agent_view.is_some() && goal_suffix(self.input.text()) == Some(""))
        {
            self.command_menu = None;
            return;
        }

        match command_query(self.input.text()) {
            None => {
                self.command_menu = None;
                self.goal_selection = self.is_goal_command().then_some(0);
            }
            Some(query) => {
                let matches = matching_commands(&self.commands(), query).len();
                match &mut self.command_menu {
                    Some(menu) => menu.selected = menu.selected.min(matches.saturating_sub(1)),
                    // Just entered command mode → open at the top.
                    None if !had_query => self.command_menu = Some(CommandMenu { selected: 0 }),
                    // Dismissed earlier and still in the same token → stay closed.
                    None => {}
                }
            }
        }
    }

    pub(super) fn is_goal_command(&self) -> bool {
        !self.shell_mode && self.agent_view.is_none() && goal_suffix(self.input.text()).is_some()
    }

    /// Codex limits positional completion to the first argument on line one.
    /// Recheck the caret even on a bare cursor move. History browsing and
    /// mention pickers keep their own keys.
    pub(crate) fn goal_completions(&self) -> Option<GoalCompletions> {
        let selected = self.goal_selection?;
        if self.shell_mode
            || self.agent_view.is_some()
            || self.history_search.is_some()
            || self.should_browse_history()
            || self.file_search.is_some()
            || self.skill_band_active()
        {
            return None;
        }
        let line = self.input.text().split('\n').next()?;
        let suffix = goal_suffix(line)?;
        let args = suffix.trim_start();
        let start = line.len() - args.len();
        let end = start + args.find(char::is_whitespace).unwrap_or(args.len());
        let cursor = self.input.cursor();
        if suffix.is_empty() || !(start..=end).contains(&cursor) {
            return None;
        }
        let range = start..end;
        if (!self.pasted.is_empty() || !self.images.is_empty())
            && self.widen_over_placeholders(range.clone()) != range
        {
            return None;
        }
        let prefix = &line[start..cursor];
        // The control words are ordered, so matching prefixes form a
        // single slice. Rendering the band needs no new list of words.
        let matches = |control: &GoalControl| {
            control
                .word()
                .get(..prefix.len())
                .is_some_and(|word| word.eq_ignore_ascii_case(prefix))
        };
        let start = GoalControl::ALL.iter().position(matches)?;
        let end = GoalControl::ALL.iter().rposition(matches)?;
        let choices = &GoalControl::ALL[start..=end];
        Some(GoalCompletions {
            selected: selected.min(choices.len() - 1),
            choices,
            range,
        })
    }

    pub(super) fn move_goal_selection(&mut self, delta: isize) -> bool {
        let Some(menu) = self.goal_completions() else {
            return false;
        };
        self.goal_selection = Some(wrap_step(menu.selected, menu.choices.len(), delta));
        true
    }

    pub(super) fn complete_goal_control(&mut self) -> Action {
        if let Some(menu) = self.goal_completions() {
            self.input
                .replace_range(menu.range, menu.choices[menu.selected].word());
            self.goal_selection = None;
        }
        Action::None
    }

    /// Move the palette highlight one step over the current matches, wrapping
    /// at the ends (`wrap_step` — ↓ past the last command comes back to the
    /// first, ↑ from the first to the last).
    pub(super) fn move_command_selection(&mut self, delta: isize) {
        let Some(query) = command_query(self.input.text()) else {
            return;
        };
        let matches = matching_commands(&self.commands(), query).len();
        if let Some(menu) = &mut self.command_menu {
            menu.selected = wrap_step(menu.selected, matches, delta);
        }
    }

    /// The command currently highlighted in the palette, if one is (the palette is
    /// open and the query matches at least one command) — its own copy, since
    /// a tier row is built per call ([`App::commands`]).
    #[must_use]
    pub fn highlighted_command(&self) -> Option<SlashCommand> {
        let menu = self.command_menu.as_ref()?;
        let query = command_query(self.input.text())?;
        matching_commands(&self.commands(), query)
            .get(menu.selected)
            .map(|command| (*command).clone())
    }

    /// Is the draft the highlighted skill's whole name? Then there is nothing
    /// left to fill in, and Enter treats it as the message it is.
    pub(super) fn skill_named_in_full(&self) -> bool {
        self.highlighted_command().is_some_and(|row| {
            matches!(row.effect, CommandEffect::Skill | CommandEffect::McpSkill)
                && command_query(self.input.text())
                    .is_some_and(|name| name.eq_ignore_ascii_case(&row.name))
        })
    }

    /// Run the highlighted command: consume the input, close the palette, and
    /// dispatch its effect as an [`Action`] for the loop. `Action::None` if no
    /// command is highlighted (an empty query).
    pub(super) fn run_selected_command(&mut self, key: KeyCode) -> Action {
        let Some(cmd) = self.highlighted_command() else {
            // No row, but a server the session knows: say why it can't run.
            return self.explain_prompt_refusal();
        };
        let effect = cmd.effect;
        if let CommandEffect::McpPrompt(command) = &effect {
            return self.choose_prompt(command, key);
        }
        if effect == CommandEffect::Cd {
            return self.choose_cd(key);
        }
        if key == KeyCode::Tab && effect == CommandEffect::Goal {
            self.input.set_text("/goal ");
            self.refresh_command_menu(true);
            return Action::None;
        }
        self.input.clear();
        self.command_menu = None;
        match effect {
            CommandEffect::Goal => self.goal_summary(),
            CommandEffect::Skill | CommandEffect::McpSkill => {
                self.input.set_text(&format!("/{} ", cmd.name));
                Action::None
            }
            CommandEffect::Diff => Action::OpenDiffReview,
            CommandEffect::Clear => {
                self.clear_conversation();
                Action::Clear
            }
            CommandEffect::Copy => match self.last_assistant_text() {
                Some(text) => Action::Copy(text),
                // Nothing to copy yet is /export's and /compact's empty case —
                // a soft rejection, never a red failure. docs/screen/toast.md.
                None => Action::Toast(COPY_EMPTY_NOTICE.to_string()),
            },
            CommandEffect::Export => {
                // /export works mid-turn like /donate: a read-only page that
                // only replaces the composer, over two const rows — nothing
                // to fetch, so the pure open happens right here. An empty
                // conversation has nothing to export (the /compact rule):
                // a toast, never an empty file. docs/slash-commands/export.md.
                if self.export_available() {
                    self.open_export_picker();
                    Action::OpenExportPicker
                } else {
                    Action::Toast(EXPORT_EMPTY_NOTICE.to_string())
                }
            }
            CommandEffect::Context => {
                // /context works mid-turn like /donate: a read-only page that
                // only replaces the composer. The pure open counts what App
                // holds right here; the boundary then hands it the tool set
                // the backend sends and keeps it live (docs/context/context-usage.md).
                self.open_context_usage();
                Action::OpenContextUsage
            }
            CommandEffect::Usage => {
                // /usage works mid-turn like /context: a read-only page that
                // only replaces the composer. Which subscriptions are signed
                // in is the boundary's to know, so the loop opens the page
                // over them and reads each one — or toasts that none is
                // (docs/slash-commands/usage.md).
                Action::OpenUsagePage
            }
            CommandEffect::Init => {
                // Codex's /init is submit_user_message(INIT_PROMPT): the canned
                // prompt rides the normal Submit → start_turn path — echoed as
                // the user ❯ message, recorded, checkpointed — and the model's
                // tool loop generates AGENTS.md. Trimmed because the file's
                // final newline would wrap into an empty last line that
                // message_lines pads into a stray full-width dark row under
                // the ❯ cell (codex trims the same way at render time). Mid-turn
                // it is disabled like /compact (codex's available_during_task =
                // false); the ↑ recall history is untouched (the user typed
                // "/init", not the prompt). See docs/slash-commands/init.md.
                if self.turn_active() {
                    Action::Toast(INIT_BUSY_NOTICE.to_string())
                } else {
                    Action::Submit(INIT_PROMPT.trim_end().to_string())
                }
            }
            CommandEffect::Compact => {
                // Codex disables /compact while a task runs (the summarize
                // request would race the stream over the same history); the
                // rejection is a transient toast like /resume's. An empty
                // derived context has nothing to summarize. See
                // docs/context/compact.md / docs/screen/toast.md.
                if self.turn_active() {
                    Action::Toast(COMPACT_BUSY_NOTICE.to_string())
                } else if !crate::context::derives_conversation(&self.history) {
                    Action::Toast(COMPACT_EMPTY_NOTICE.to_string())
                } else {
                    Action::Compact
                }
            }
            CommandEffect::Archive => {
                // Asked first, since it takes the conversation off the
                // screen. Mid-turn it opens too: like /clear it stops the
                // turn, which the page says before anything happens. With
                // no input of the user's there is nothing /resume could
                // list, archived or not (/fork's rule). The *loop* moves
                // the file only on a Yes (docs/sessions/archive.md).
                if crate::session::preview_of(&self.history).is_none() {
                    Action::Toast(ARCHIVE_EMPTY_NOTICE.to_string())
                } else {
                    self.open_archive_confirm();
                    Action::OpenArchiveConfirm
                }
            }
            // Asked beside the conversation, never as a turn: its request is
            // built here and the *loop* sends it (docs/slash-commands/recap.md).
            CommandEffect::Recap => self.run_recap(),
            CommandEffect::Resume => {
                // Codex blocks /resume while a task runs (it swaps the whole
                // conversation, racing the stream); the rejection is a transient
                // toast. Idle, the *loop* scans the sessions dir and opens the
                // picker. See docs/sessions/resume.md / docs/screen/toast.md.
                if self.turn_active() {
                    Action::Toast(RESUME_BUSY_NOTICE.to_string())
                } else {
                    Action::OpenResumePicker
                }
            }
            CommandEffect::Fork => {
                // Codex refuses /fork while a task runs, and before there is
                // a turn to fork. Idle, the *loop* moves the recording on to
                // a file of its own; the conversation shown is the fork, so
                // nothing here changes (docs/sessions/fork.md).
                if self.turn_active() {
                    Action::Toast(FORK_BUSY_NOTICE.to_string())
                } else if crate::session::preview_of(&self.history).is_none() {
                    Action::Toast(FORK_EMPTY_NOTICE.to_string())
                } else {
                    Action::ForkConversation
                }
            }
            CommandEffect::Worktree => {
                // The session moves directory: refused while anything that
                // resolves a path runs. Idle, the page opens and the *loop*
                // reads the repository (docs/sessions/worktree.md).
                match self.worktree_refusal() {
                    Some(notice) => Action::Toast(notice.to_string()),
                    None => self.open_worktree_page(),
                }
            }
            CommandEffect::Model => {
                // /model works mid-turn: it only replaces the composer with the
                // inline picker, never the running turn (which streams on its own
                // thread). Selecting rebinds only the *next* turn's backend. The
                // *loop* fetches the model list. See docs/llm/llm.md / docs/screen/toast.md.
                Action::OpenModelPicker
            }
            CommandEffect::Effort => {
                // /effort works mid-turn like /model: the page only replaces
                // the composer, and a confirmed level rides the next request.
                // The stops are derived from the thinking state App already
                // holds, so the pure open happens right here — and a model
                // with no thinking has no ladder to show, which is Ctrl+T's
                // toast rather than an empty page (docs/slash-commands/effort.md).
                if self.open_effort_picker() {
                    Action::OpenEffortPicker
                } else {
                    Action::Toast(self.no_thinking_notice())
                }
            }
            CommandEffect::ServiceTier(tier) => {
                // A tier's command works mid-turn like Ctrl+T: the pure state
                // toggles at once and the *loop* rebinds only the next turn's
                // backend, persists, and toasts (docs/llm/fast-mode.md). The row
                // exists only while the model lists the tier, so there is no
                // "unsupported" case to explain.
                self.toggle_speed_tier(&tier)
            }
            // The mode's row exists only while the model lists it, and works
            // mid-turn, as a tier's does (docs/llm/persistent-mode.md).
            CommandEffect::Persistent => self.toggle_persistent(),
            CommandEffect::Login => {
                // /login works mid-turn like /model — saving a key never touches
                // the running turn. The *loop* builds the provider choices and
                // opens the onboarding inline. See docs/llm/llm.md / docs/screen/toast.md.
                Action::OpenKeyOnboarding
            }
            CommandEffect::Logout if self.turn_active() => Action::Toast(login::LOGOUT_BUSY.into()),
            CommandEffect::Logout => Action::OpenLogout,
            CommandEffect::Settings => {
                // /settings works mid-turn for the same reason: it replaces
                // only the composer, and a change that rebuilds the backend
                // rebinds the *next* turn (the running one streams on its own
                // thread). See docs/config/settings.md.
                Action::OpenSettings
            }
            CommandEffect::Hooks => {
                // /hooks works mid-turn too — a read-only browse of the
                // hooks config touches nothing running. The *loop* digests
                // the runner's parsed hooks.json into the overview and opens
                // the menu (the /resume data-injection seam). See
                // docs/extensions/hooks-menu.md.
                Action::OpenHooksMenu
            }
            CommandEffect::Skills => {
                // /skills works mid-turn too — browsing and toggling touch
                // nothing running; a change binds the next turn's request.
                // The *loop* takes the registry's snapshot and opens the menu
                // over it, so the rows can never disagree with what the model
                // is offered. docs/extensions/skills.md.
                Action::OpenSkillsMenu
            }
            CommandEffect::Theme => {
                // /theme works mid-turn like /mascot: it only replaces the
                // composer, and a switch purge-rebuilds the screen in the new
                // palette without touching the running turn. The catalog is
                // a const — nothing to fetch, so the pure open happens right
                // here. docs/rendering/theme.md.
                self.open_theme_picker();
                Action::OpenThemePicker
            }
            CommandEffect::Mascot => {
                // /mascot works mid-turn like /settings: it only replaces the
                // composer, and a switch repaints the banner without touching
                // the running turn. The catalog is a const — nothing to
                // fetch, so the pure open happens right here. docs/screen/mascot.md.
                self.open_mascot_picker();
                Action::OpenMascotPicker
            }
            CommandEffect::Spinner => {
                // /spinner works mid-turn like /mascot: it only replaces the
                // composer, and the switch reaches the running turn's status
                // line on the very next frame. The catalog is a const —
                // nothing to fetch, so the pure open happens right here.
                // docs/screen/spinner.md.
                self.open_spinner_picker();
                Action::OpenSpinnerPicker
            }
            CommandEffect::Mcp => {
                // /mcp works mid-turn too — it only replaces the composer,
                // and every connection op runs on a worker thread. The *loop*
                // snapshots the live manager and opens the menu over it
                // (docs/extensions/mcp.md).
                Action::OpenMcpMenu
            }
            CommandEffect::Plugins => {
                // /plugins works mid-turn like /mcp: the page only replaces
                // the composer and its operations run on a worker. Whether
                // the session loads plugins is the boundary's to know, so the
                // *loop* opens the page and reads the catalog
                // (docs/extensions/plugins.md).
                Action::OpenPluginsMenu
            }
            CommandEffect::Donate => {
                // /donate works mid-turn like /hooks: a read-only page that
                // only replaces the composer. The catalog is a const —
                // nothing to fetch, so the pure open happens right here.
                // docs/slash-commands/donate.md.
                self.open_donate_picker();
                Action::OpenDonatePicker
            }
            CommandEffect::Sponsor => {
                // /sponsor works mid-turn like /donate: a read-only page
                // over a const catalog, opened right here. docs/slash-commands/sponsor.md.
                self.open_sponsor_page();
                Action::OpenSponsorPage
            }
            CommandEffect::Discord => {
                // /discord works mid-turn like /sponsor: a read-only page
                // over a const invite, opened right here. docs/slash-commands/discord.md.
                self.open_discord_page();
                Action::OpenDiscordPage
            }
            CommandEffect::Secrets => {
                // /secrets works mid-turn like /skills: the page only
                // replaces the composer, and a save reaches the next tool
                // call through the shared store. The pure open happens here;
                // the *loop* reloads the file and injects what the page may
                // know. docs/slash-commands/secrets.md.
                self.open_secrets_page();
                Action::OpenSecretsPage
            }
            CommandEffect::Quit => Action::Quit,
            // Chosen above: they may stay in the box.
            CommandEffect::Cd | CommandEffect::McpPrompt(_) => Action::None,
        }
    }
}
