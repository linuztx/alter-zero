//! Subagent **definitions** — the `agents/*.md` files behind the `agent`
//! tool's `subagent_type` (`docs/agents/subagents.md`).
//!
//! [`crate::agents`] is the *roster* (a launched agent's live state);
//! this is where a type comes from: YAML frontmatter naming it, describing
//! it, optionally pinning a model and an allowlist of tools, over an optional
//! markdown body that replaces the persona for that type.
//!
//! Everything here is pure — the parse ([`parse_agent`]), the tool allowlist
//! ([`AgentTools::allows`]), the budgeted listing the model chooses from
//! ([`agent_listing`]) and the `<system-reminder>` sections it rides in
//! ([`agent_section`], [`listing_sections`]), the system-prompt composition
//! ([`system_prompt_for`]) and the shared [`SubagentRegistry`] handle. The
//! filesystem walk and the seeding of the built-in defaults live in
//! [`crate::llm::subagent`]. One built-in type has no file: the fork
//! ([`fork_definition`], `docs/agents/fork-agent.md`), whose name no file may
//! take.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use crate::frontmatter::{self, FileError};

/// The directory an agent definition lives in, under a root
/// (`~/.alter-zero/agents`, `{project}/.alter-zero/agents`).
pub const AGENTS_DIR_NAME: &str = "agents";

/// The extension an agent definition file carries.
pub const AGENT_FILE_EXT: &str = "md";

/// The longest name an agent type may carry — [`crate::skills`]' rule, for
/// the same reason: it has to be printable, matchable and typeable.
pub const MAX_AGENT_NAME_LEN: usize = 64;

/// The `model:` value meaning "run this type on the session's own model".
/// The seeded files write it rather than omitting the key: a key that is
/// *there* is a key you can edit without reading the docs first.
pub const INHERIT_MODEL: &str = "inherit";

/// The `tools:` value (and the listing's rendering) meaning every tool.
pub const ALL_TOOLS: &str = "*";

/// The listing's header inside the `<system-reminder>` — the skills header's
/// sibling ([`crate::skills::SKILL_LISTING_HEADER`]).
pub const AGENT_LISTING_HEADER: &str = "Available agent types for the Agent tool:";

/// The `subagent_type` of a **fork**: a copy of the lead that starts with its
/// whole conversation, on its model, prompt and tools, and carries out one
/// directive (`docs/agents/fork-agent.md`). Built in, with no file
/// ([`fork_definition`]), and reserved: no file may claim the name.
pub const FORK_AGENT_TYPE: &str = "fork";

/// The fork's pitch in the listing: what sets it apart from every other type,
/// and how a directive to it differs from a briefing.
const FORK_DESCRIPTION: &str = "A copy of you that starts with this whole conversation and \
     carries out one directive on its own, returning a concise report. Use it for side work \
     that needs what you already know; give it a short directive, not a full briefing.";

/// The fork type's definition (`docs/agents/fork-agent.md`): every tool, the
/// session's model, and no body. A fork runs on the lead's own system prompt
/// and tool set whatever its definition says, so there is nothing a file
/// could change about it that would still be a fork: it has none, and
/// [`parse_agent`] refuses a file that claims its name.
#[must_use]
pub fn fork_definition() -> AgentDefinition {
    AgentDefinition {
        name: FORK_AGENT_TYPE.to_string(),
        description: FORK_DESCRIPTION.to_string(),
        model: AgentModel::Inherit,
        tools: AgentTools::All,
        system_prompt: None,
        path: None,
    }
}

/// Does `name` select the fork type? Trimmed and case-folded, as
/// [`SubagentRegistry::find`] matches it.
#[must_use]
pub fn is_fork(name: &str) -> bool {
    name.trim().eq_ignore_ascii_case(FORK_AGENT_TYPE)
}

/// A definition file that could not be read or parsed. Collected rather than
/// thrown: one bad agent file must not cost a session the rest.
pub type AgentFileError = FileError;

/// The errors in `current` whose file `reported` has not already raised — the
/// per-turn rescan's toast filter ([`crate::skills::unreported_errors`]'s
/// twin, and the same rule: loud once, then quiet until it changes).
#[must_use]
pub fn unreported_errors(
    reported: &std::collections::BTreeSet<PathBuf>,
    current: &[AgentFileError],
) -> Vec<AgentFileError> {
    frontmatter::unreported(reported, current)
}

/// Which model a subagent type runs on.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum AgentModel {
    /// The session's own model — `model: inherit`, or no `model:` at all.
    #[default]
    Inherit,
    /// A provider model id to run this type on instead.
    Named(String),
}

impl AgentModel {
    /// Read a `model:` value: `inherit` (or a blank) is [`Self::Inherit`].
    #[must_use]
    pub fn parse(value: &str) -> Self {
        let value = value.trim();
        if value.is_empty() || value.eq_ignore_ascii_case(INHERIT_MODEL) {
            Self::Inherit
        } else {
            Self::Named(value.to_string())
        }
    }

    /// The model id to switch to, or `None` to inherit.
    #[must_use]
    pub fn named(&self) -> Option<&str> {
        match self {
            Self::Inherit => None,
            Self::Named(model) => Some(model),
        }
    }
}

/// Which tools a subagent type is offered.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum AgentTools {
    /// No `tools:` key (or a bare `*`) — every tool the session has.
    #[default]
    All,
    /// The allowlist as the file wrote it: built-in display names
    /// (`Bash`, `Read`, …), MCP wire names, and `*`-suffixed globs.
    Only(Vec<String>),
}

impl AgentTools {
    /// Read a `tools:` value. Tolerant of the three spellings a file may use
    /// — `Bash, Read`, `[Bash, Read]`, and a YAML block sequence (which the
    /// frontmatter scanner folds to `- Bash - Read`) — because the difference
    /// is the author's habit, not an intent.
    #[must_use]
    pub fn parse(value: &str) -> Self {
        let entries: Vec<String> = value
            .split([',', '\n'])
            .flat_map(|part| part.split_whitespace())
            .map(|entry| {
                // Brackets and quotes at either end are punctuation; a `-` is
                // only ever a YAML sequence dash, which is at the FRONT — a
                // trailing one belongs to the name (an MCP tool may well be
                // spelled with hyphens).
                entry
                    .trim_matches(['[', ']', '"', '\''])
                    .trim_start_matches('-')
                    .trim()
            })
            .filter(|entry| !entry.is_empty())
            .map(str::to_string)
            .collect();
        if entries.is_empty() || entries.iter().any(|entry| entry == ALL_TOOLS) {
            return Self::All;
        }
        Self::Only(entries)
    }

    /// Is the tool whose **wire** name is `name` (`bash`, `read`,
    /// `mcp__deepwiki__ask_question`) in this allowlist?
    ///
    /// Case-insensitive — the file writes `Bash` and the wire says `bash` —
    /// and a trailing `*` globs, so one `mcp__deepwiki__*` entry covers a
    /// whole server's tools.
    #[must_use]
    pub fn allows(&self, name: &str) -> bool {
        let Self::Only(entries) = self else {
            return true;
        };
        let name = name.trim().to_ascii_lowercase();
        let listed = |name: &str| {
            entries.iter().any(|entry| {
                let entry = entry.trim().to_ascii_lowercase();
                match entry.strip_suffix('*') {
                    Some(prefix) => name.starts_with(prefix),
                    None => entry == name,
                }
            })
        };
        use crate::llm::tools::{POWERSHELL_TOOL, is_bash_family, is_powershell_family};
        // Shell grants include their companions. An existing Bash grant
        // carries across to the Windows native shell family; an explicit
        // PowerShell grant does not grant Bash (`docs/architecture/windows.md`).
        listed(&name)
            || (is_bash_family(&name) && listed("bash"))
            || (is_powershell_family(&name) && (listed("bash") || listed(POWERSHELL_TOOL)))
    }

    /// Whether this set reaches a tool that expands secret placeholders
    /// (`crate::secrets::expands_placeholders`) — what decides whether a
    /// subagent of the type is briefed on the user's secrets
    /// (`docs/slash-commands/secrets.md`).
    #[must_use]
    pub fn reaches_secrets(&self) -> bool {
        let Self::Only(entries) = self else {
            return true;
        };
        let offered = crate::llm::tools::TOOL_NAMES
            .into_iter()
            .filter(|tool| crate::secrets::expands_placeholders(tool));
        // The legacy input tool remains callable on Unix, not in the catalog.
        let legacy = (!cfg!(windows)).then_some(crate::llm::tools::BASH_SESSION_TOOL_NAME);
        offered.chain(legacy).any(|tool| self.allows(tool))
            || entries.iter().any(|entry| {
                entry
                    .trim()
                    .to_ascii_lowercase()
                    .starts_with(crate::mcp::MCP_TOOL_PREFIX)
            })
    }

    /// How the listing renders this set: `*`, the allowlist as written, or
    /// `none` for a list that names no tool — a plugin agent's, translated
    /// down to nothing (`docs/extensions/plugins.md`).
    #[must_use]
    pub fn summary(&self) -> String {
        match self {
            Self::All => ALL_TOOLS.to_string(),
            Self::Only(entries) if entries.is_empty() => "none".to_string(),
            Self::Only(entries) => entries.join(", "),
        }
    }
}

/// One subagent type: what the model chooses from, and what its run is built
/// out of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentDefinition {
    /// The `subagent_type` the model passes — the frontmatter's `name`, else
    /// the file's stem.
    pub name: String,
    /// The one-line pitch in the listing (already capped).
    pub description: String,
    /// The model this type runs on ([`AgentModel::Inherit`] by default).
    pub model: AgentModel,
    /// The tools this type is offered ([`AgentTools::All`] by default).
    pub tools: AgentTools,
    /// The body: this type's own system prompt, replacing the persona.
    /// `None` when the file is frontmatter only.
    pub system_prompt: Option<String>,
    /// The file it was read from — what an error names, and what a later
    /// browser would open. `None` for a compiled-in fallback, which has no
    /// file: a synthetic path there would name something that isn't on disk.
    pub path: Option<PathBuf>,
}

impl AgentDefinition {
    /// Is this the copy the binary carries rather than a file on disk? True
    /// only when the walk found no file of this name anywhere
    /// (`llm::subagent::with_builtins`).
    #[must_use]
    pub const fn is_builtin(&self) -> bool {
        self.path.is_none()
    }
}

/// Why an agent file was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentParseError {
    /// No `---`-delimited frontmatter block opened *and* closed the file.
    MissingFrontmatter,
    /// No `description` — the only thing the model sees before launching,
    /// so a type without one could never be chosen on purpose.
    MissingDescription,
    /// A name that could not be printed, matched, or passed as a
    /// `subagent_type`.
    InvalidName(String),
    /// The name of a built-in type no file may define — [`FORK_AGENT_TYPE`],
    /// as the file spelled it.
    ReservedName(String),
}

impl std::fmt::Display for AgentParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingFrontmatter => write!(f, "missing YAML frontmatter delimited by ---"),
            Self::MissingDescription => write!(f, "missing field `description`"),
            Self::InvalidName(reason) => write!(f, "invalid name: {reason}"),
            Self::ReservedName(name) => {
                write!(f, "the name `{name}` is taken by a built-in agent type")
            }
        }
    }
}

/// Is `name` usable as an agent type — safe to print, to match a
/// `subagent_type` argument against, and to name in the listing? Letters,
/// digits and underscores in `-`-joined segments, at most
/// [`MAX_AGENT_NAME_LEN`] long.
///
/// Slightly looser than [`crate::skills::validate_skill_name`]: uppercase is
/// allowed, because an ecosystem agent file may well be `Explore.md` and the
/// lookup folds case anyway.
///
/// # Errors
/// Returns the reason the name was refused.
pub fn validate_agent_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("empty".to_string());
    }
    if name.chars().count() > MAX_AGENT_NAME_LEN {
        return Err(format!(
            "exceeds maximum length of {MAX_AGENT_NAME_LEN} characters"
        ));
    }
    if name.split('-').any(|segment| {
        segment.is_empty()
            || !segment
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_')
    }) {
        return Err("expected letters, digits and underscores in `-`-joined segments".to_string());
    }
    Ok(())
}

/// Parse one agent definition file. `default_name` (the file's stem, or the
/// type name for a compiled-in one) is the `name` when the frontmatter omits
/// it; the [`path`](AgentDefinition::path) is stamped by the walk that read
/// the file, so what comes out of here is always `None` — a built-in has no
/// file, and inventing one would name something that isn't on disk.
///
/// Unknown frontmatter keys are **ignored, not rejected** (the `SKILL.md`
/// rule): a file authored for another tool carries keys we do not model, and
/// refusing to load over one would lock the ecosystem out.
///
/// # Errors
/// [`AgentParseError`] when the frontmatter is absent, the description is
/// missing, or the resolved name is unusable.
pub fn parse_agent(contents: &str, default_name: &str) -> Result<AgentDefinition, AgentParseError> {
    let (block, body) = frontmatter::split(contents).ok_or(AgentParseError::MissingFrontmatter)?;
    let fields = frontmatter::scalars(&block);

    let name = frontmatter::field(&fields, "name")
        .map(str::to_string)
        .unwrap_or_else(|| default_name.to_string());
    validate_agent_name(&name).map_err(AgentParseError::InvalidName)?;
    // The fork is a copy of the lead, not a definition (docs/agents/fork-agent.md):
    // a file claiming its name would shadow it with an ordinary agent.
    if is_fork(&name) {
        return Err(AgentParseError::ReservedName(name));
    }

    let description = frontmatter::field(&fields, "description")
        .map(str::to_string)
        .ok_or(AgentParseError::MissingDescription)?;

    let body = body.trim_matches(['\n', '\r']).trim_end().to_string();
    Ok(AgentDefinition {
        name,
        description: frontmatter::truncate_chars(
            &description,
            crate::skills::MAX_LISTING_DESC_CHARS,
        ),
        model: frontmatter::field(&fields, "model").map_or(AgentModel::Inherit, AgentModel::parse),
        tools: frontmatter::field(&fields, "tools").map_or(AgentTools::All, AgentTools::parse),
        system_prompt: (!body.is_empty()).then_some(body),
        // The walk stamps the file it read this from; a built-in keeps
        // `None`, which is what `is_builtin` reads.
        path: None,
    })
}

/// The `- name: description (Tools: …)` rows the model chooses a type from,
/// within `budget` characters.
///
/// Over budget the descriptions are trimmed to an even share, then dropped
/// for names alone — but a *type* is never dropped, exactly as a skill isn't:
/// one the model cannot see is one it cannot launch. The `(Tools: …)` suffix
/// survives the trim: which tools a type has is the other half of choosing
/// it, and it is short.
#[must_use]
pub fn agent_listing(agents: &[AgentDefinition], budget: usize) -> String {
    if agents.is_empty() {
        return String::new();
    }
    let suffixes: Vec<String> = agents
        .iter()
        .map(|agent| format!(" (Tools: {})", agent.tools.summary()))
        .collect();
    let row = |agent: &AgentDefinition, description: &str, suffix: &str| {
        if description.is_empty() {
            format!("- {}{suffix}", agent.name)
        } else {
            format!("- {}: {description}{suffix}", agent.name)
        }
    };
    let full: Vec<String> = agents
        .iter()
        .zip(&suffixes)
        .map(|(agent, suffix)| row(agent, &agent.description, suffix))
        .collect();
    let total: usize =
        full.iter().map(|r| r.chars().count()).sum::<usize>() + full.len().saturating_sub(1);
    if total <= budget {
        return full.join("\n");
    }
    // `- ` + `: ` is the four characters of overhead each name carries,
    // beside its own length and its tools suffix.
    let overhead: usize = agents
        .iter()
        .zip(&suffixes)
        .map(|(agent, suffix)| agent.name.chars().count() + suffix.chars().count() + 4)
        .sum::<usize>()
        + agents.len().saturating_sub(1);
    let max_desc = budget.saturating_sub(overhead) / agents.len();
    if max_desc < MIN_DESC_LEN {
        return agents
            .iter()
            .zip(&suffixes)
            .map(|(agent, suffix)| row(agent, "", suffix))
            .collect::<Vec<_>>()
            .join("\n");
    }
    agents
        .iter()
        .zip(&suffixes)
        .map(|(agent, suffix)| {
            row(
                agent,
                &frontmatter::truncate_chars(&agent.description, max_desc),
                suffix,
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Below this, a trimmed description says nothing useful and the listing
/// degrades to names only instead ([`crate::skills`]' rule).
const MIN_DESC_LEN: usize = 20;

/// The agent listing's share of the reminder's character budget: whatever the
/// skills section ahead of it did not spend.
///
/// The reminder is **one** leading fragment, so it gets **one** budget
/// ([`crate::skills::listing_budget`], 1% of the model's context window):
/// handing each section the whole of it would put 2% of the window in front
/// of every turn. Spent skills-first because they are listed first and there
/// are far more of them; a starved agent section still names every type and
/// its tools, since [`agent_listing`] degrades rather than dropping an entry
/// the model would then be unable to launch.
#[must_use]
pub fn agent_budget(total: usize, skill_listing: &str) -> usize {
    total.saturating_sub(skill_listing.chars().count())
}

/// The agent-types section of the `<system-reminder>` ([`crate::reminder`]):
/// the header over the listing, empty when there is no listing — the offline
/// dummy, or a session whose `agent` tool is withheld, names no types.
#[must_use]
pub fn agent_section(listing: &str) -> String {
    let listing = listing.trim();
    if listing.is_empty() {
        return String::new();
    }
    format!("{AGENT_LISTING_HEADER}\n\n{listing}")
}

/// The **listing sections** of the session's `<system-reminder>`: the skills
/// the `Skill` tool can load, then the types the `Agent` tool can launch —
/// either optional, empty when both are. Rendered at the boundary into
/// `App::listings`, and wrapped by `crate::context::context_messages_full`
/// behind the project's instructions section into the one block the context
/// leads with.
///
/// One block rather than one per roster because they are one kind of thing
/// (what this session can reach that the tool schemas don't already name)
/// and because both are re-rendered per turn: a second fragment would be a
/// second place the prompt-cache prefix can shift (`docs/agents/subagents.md`).
#[must_use]
pub fn listing_sections(skill_listing: &str, agent_listing: &str) -> String {
    crate::reminder::join_sections(&[
        &crate::skills::skill_section(skill_listing),
        &agent_section(agent_listing),
    ])
}

/// The system prompt a launched subagent of this type carries.
///
/// `base` is the session's own assembled prompt (persona → environment →
/// scratchpad) and `context` is the runtime half of it alone (environment →
/// scratchpad). A definition **with** a body replaces the persona and keeps
/// the context: the date, the os, the user, the cwd and the scratchpad are
/// facts about this session, not personality, and an agent that doesn't know
/// them writes into `/tmp` and guesses the year. A definition without one is
/// exactly what every subagent got before this feature: the session's
/// prompt, plus the note.
///
/// `note` (`prompts/subagent.md`) always closes it — it is what tells the
/// agent its final message is the caller's result. `None` only when there is
/// nothing at all to say, which is the empty-`ALTER_ZERO_SYSTEM_PROMPT`
/// contract (`docs/context/context.md`).
#[must_use]
pub fn system_prompt_for(
    definition: Option<&AgentDefinition>,
    base: Option<&str>,
    context: Option<&str>,
    note: &str,
) -> Option<String> {
    let override_prompt = definition.and_then(|def| def.system_prompt.as_deref());
    let mut parts: Vec<&str> = Vec::new();
    match override_prompt {
        Some(body) => {
            parts.push(body);
            parts.extend(context);
        }
        None => parts.extend(base),
    }
    parts.push(note);
    let joined = parts
        .into_iter()
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
    (!joined.is_empty()).then_some(joined)
}

/// The recoverable error an `agent` call with an unknown `subagent_type`
/// resolves as: the model corrects itself in the same round instead of
/// silently getting a general-purpose agent it didn't ask for.
#[must_use]
pub fn unknown_agent_message(name: &str, available: &[String]) -> String {
    if available.is_empty() {
        return format!("Unknown agent type \"{name}\": no agent types are available.");
    }
    format!(
        "Unknown agent type \"{name}\". Available types: {}",
        available.join(", ")
    )
}

/// The recoverable error a call to a tool this type's `tools:` allowlist
/// withholds resolves as.
///
/// The allowlist is enforced where a call **runs**, not only where the specs
/// are offered: a model can name a tool it was never given — some providers
/// pass one straight through — and "the spec wasn't in the list" is not an
/// answer a `tools: Bash, Read` agent's `write` call should get. Recoverable
/// rather than fatal, so the agent picks another way in the same round.
#[must_use]
pub fn withheld_tool_message(tool: &str, agent_type: &str) -> String {
    format!(
        "The {tool} tool is not available to the {agent_type} agent.          Use one of the tools you were given, or report what you could not do."
    )
}

/// The discovered definitions, shared between the boundary that found them,
/// the launcher that builds a run out of one, and the loop that renders the
/// listing — [`crate::skills::SkillRegistry`]'s shape: one lock, cloned by
/// handle, so a per-turn rescan is a `replace` everyone already sees.
#[derive(Debug, Clone, Default)]
pub struct SubagentRegistry {
    state: Arc<Mutex<Vec<AgentDefinition>>>,
}

impl SubagentRegistry {
    /// A registry holding `agents`, in precedence order.
    #[must_use]
    pub fn new(agents: Vec<AgentDefinition>) -> Self {
        Self {
            state: Arc::new(Mutex::new(agents)),
        }
    }

    /// Every definition, in precedence order.
    #[must_use]
    pub fn snapshot(&self) -> Vec<AgentDefinition> {
        self.lock().clone()
    }

    /// Swap the discovered set — a rescan.
    pub fn replace(&self, agents: Vec<AgentDefinition>) {
        *self.lock() = agents;
    }

    /// The definition `name` selects, tolerating case and stray whitespace:
    /// the model writes the type back from a listing it read a turn ago.
    #[must_use]
    pub fn find(&self, name: &str) -> Option<AgentDefinition> {
        let wanted = name.trim().to_ascii_lowercase();
        self.lock()
            .iter()
            .find(|agent| agent.name.to_ascii_lowercase() == wanted)
            .cloned()
    }

    /// Every type's name, in order — what an unknown-type error lists.
    #[must_use]
    pub fn names(&self) -> Vec<String> {
        self.lock().iter().map(|agent| agent.name.clone()).collect()
    }

    /// Was nothing found at all?
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.lock().is_empty()
    }

    /// The [`agent_listing`] within `budget`.
    #[must_use]
    pub fn listing(&self, budget: usize) -> String {
        agent_listing(&self.snapshot(), budget)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<AgentDefinition>> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(contents: &str) -> AgentDefinition {
        parse_agent(contents, "explore").expect("parses")
    }

    // ===== the file =====

    #[test]
    fn a_bash_grant_brings_its_session_tools_along() {
        // A command `bash` started and left running is continued with
        // `bashsend`, `bashwait` and `bashkill`, and found with `bashlist`,
        // so an allowlist granting `Bash` grants them too — a type that may
        // start a command may finish it (docs/tools/bash-tools.md). Without `Bash`
        // there is no session to continue, so they are not offered alone.
        let tools = AgentTools::parse("Bash, Read");
        for companion in [
            "bashsend",
            "bashwait",
            "bashkill",
            "bashlist",
            "bash_session",
        ] {
            assert!(tools.allows(companion), "{companion}");
            assert!(!AgentTools::parse("Read").allows(companion), "{companion}");
            assert!(AgentTools::All.allows(companion), "{companion}");
        }
        // Named alone, by wire name or by the display name a cell shows.
        assert!(AgentTools::parse("bashwait").allows("bashwait"));
        assert!(AgentTools::parse("BashWait").allows("bashwait"));
        assert!(!AgentTools::parse("BashWait").allows("bash"));
        assert!(!tools.allows("bashful"), "a prefix is not the family");
    }

    #[test]
    fn bash_and_powershell_grants_cover_the_native_shell_family() {
        for grant in ["Bash", "PowerShell"] {
            let tools = AgentTools::parse(grant);
            for name in [
                "powershell",
                "powershellwait",
                "powershellkill",
                "powershelllist",
            ] {
                assert!(tools.allows(name), "{grant} must grant {name}");
            }
            assert!(!tools.allows("powershellsend"));
            assert!(!tools.allows("powershellfoo"));
        }
        let explicit = AgentTools::parse("PowerShell");
        assert!(
            !explicit.allows("bash"),
            "an explicit PowerShell grant is dialect-specific"
        );
        assert!(!explicit.allows("bashsend"));
        assert_eq!(explicit.reaches_secrets(), cfg!(windows));
        let wait_only = AgentTools::parse("PowerShellWait");
        assert!(wait_only.allows("powershellwait"));
        assert!(!wait_only.allows("powershell"));
        assert!(!wait_only.reaches_secrets());
    }

    #[test]
    fn a_type_reaches_secrets_through_any_tool_that_expands_them() {
        // A subagent is briefed on the user's secrets when its tools can use
        // a placeholder (docs/slash-commands/secrets.md): the shell family, the file tools,
        // an MCP tool. A type that can only plan or load skills cannot.
        assert!(AgentTools::All.reaches_secrets());
        for tools in [
            "Bash",
            "Read",
            "Write",
            "Edit",
            "mcp__deepwiki__*",
            "mcp__gh__issue",
        ] {
            assert!(AgentTools::parse(tools).reaches_secrets(), "{tools}");
        }
        assert_eq!(
            AgentTools::parse("bashsend").reaches_secrets(),
            !cfg!(windows)
        );
        for tools in ["Skill", "TaskCreate, TaskUpdate", "Agent"] {
            assert!(!AgentTools::parse(tools).reaches_secrets(), "{tools}");
        }
    }

    #[test]
    fn reads_the_name_description_model_and_tools_over_the_body() {
        let def = parse(
            "---\nname: reviewer\ndescription: Reviews a diff.\nmodel: kimi-k3\n\
             tools: Bash, Read, mcp__deepwiki__*\n---\n\nYou are a reviewer.\n",
        );
        assert_eq!(def.name, "reviewer");
        assert_eq!(def.description, "Reviews a diff.");
        assert_eq!(def.model, AgentModel::Named("kimi-k3".to_string()));
        assert_eq!(
            def.tools,
            AgentTools::Only(vec![
                "Bash".to_string(),
                "Read".to_string(),
                "mcp__deepwiki__*".to_string()
            ])
        );
        assert_eq!(def.system_prompt.as_deref(), Some("You are a reviewer."));
        assert!(def.is_builtin(), "the walk stamps the path, not the parse");
    }

    #[test]
    fn the_name_defaults_to_the_files_own_stem() {
        let def = parse("---\ndescription: Explores.\n---\n");
        assert_eq!(def.name, "explore");
    }

    #[test]
    fn an_omitted_model_and_tools_inherit_everything() {
        let def = parse("---\ndescription: Does things.\n---\n");
        assert_eq!(def.model, AgentModel::Inherit);
        assert_eq!(def.tools, AgentTools::All);
        assert_eq!(
            def.system_prompt, None,
            "a frontmatter-only file overrides no prompt"
        );
    }

    #[test]
    fn inherit_is_spelled_out_rather_than_omitted() {
        assert_eq!(
            parse("---\ndescription: d\nmodel: inherit\n---\n").model,
            AgentModel::Inherit
        );
        assert_eq!(
            parse("---\ndescription: d\nmodel: INHERIT\n---\n").model,
            AgentModel::Inherit
        );
    }

    #[test]
    fn comments_document_the_optional_keys_without_becoming_fields() {
        // The seeded files carry `#` comments explaining `tools:`; the parse
        // must skip them — a comment that parsed as a field would show up in
        // the listing.
        let def = parse(
            "---\ndescription: d\n# tools: Bash, Read — omit for every tool\nname: explore\n---\n",
        );
        assert_eq!(def.tools, AgentTools::All);
        assert_eq!(def.name, "explore");
    }

    #[test]
    fn unknown_keys_are_ignored_not_rejected() {
        let def = parse("---\ndescription: d\ncolor: blue\nallowed-tools: Bash\n---\n");
        assert_eq!(def.description, "d");
    }

    #[test]
    fn a_file_without_frontmatter_or_description_is_refused() {
        assert_eq!(
            parse_agent("no frontmatter", "x"),
            Err(AgentParseError::MissingFrontmatter)
        );
        assert_eq!(
            parse_agent("---\nname: x\n---\nbody", "x"),
            Err(AgentParseError::MissingDescription)
        );
    }

    #[test]
    fn an_unusable_name_is_refused() {
        let err = parse_agent("---\nname: not a name\ndescription: d\n---\n", "x");
        assert!(
            matches!(err, Err(AgentParseError::InvalidName(_))),
            "{err:?}"
        );
        assert!(validate_agent_name("general-purpose").is_ok());
        assert!(
            validate_agent_name("Explore").is_ok(),
            "uppercase is allowed"
        );
        assert!(validate_agent_name("-lead").is_err());
        assert!(validate_agent_name("").is_err());
    }

    #[test]
    fn a_long_description_is_capped_for_the_listing() {
        let long = "x".repeat(crate::skills::MAX_LISTING_DESC_CHARS + 50);
        let def = parse(&format!("---\ndescription: {long}\n---\n"));
        assert_eq!(
            def.description.chars().count(),
            crate::skills::MAX_LISTING_DESC_CHARS
        );
        assert!(def.description.ends_with('…'));
    }

    // ===== the tools allowlist =====

    #[test]
    fn an_allowlist_admits_its_own_names_case_insensitively() {
        let tools = AgentTools::parse("Bash, Read");
        assert!(tools.allows("bash"));
        assert!(tools.allows("read"));
        assert!(!tools.allows("write"));
        assert!(!tools.allows("edit"));
        assert!(!tools.allows("skill"));
    }

    #[test]
    fn a_star_suffix_globs_a_whole_mcp_server() {
        let tools = AgentTools::parse("Read, mcp__deepwiki__*");
        assert!(tools.allows("mcp__deepwiki__ask_question"));
        assert!(tools.allows("mcp__deepwiki__read_wiki_structure"));
        assert!(!tools.allows("mcp__other__tool"));
        assert!(AgentTools::parse("mcp__*").allows("mcp__other__tool"));
    }

    #[test]
    fn an_omitted_or_starred_list_admits_everything() {
        assert!(AgentTools::All.allows("write"));
        assert_eq!(AgentTools::parse(""), AgentTools::All);
        assert_eq!(AgentTools::parse("*"), AgentTools::All);
        assert!(AgentTools::parse("*").allows("mcp__x__y"));
    }

    #[test]
    fn a_yaml_sequence_reads_like_the_comma_list() {
        // The frontmatter scanner folds a block sequence onto its key, and a
        // flow sequence arrives with brackets: both are the same intent.
        assert_eq!(
            AgentTools::parse("- Bash - Read"),
            AgentTools::parse("Bash, Read")
        );
        assert_eq!(
            AgentTools::parse("[Bash, Read]"),
            AgentTools::parse("Bash, Read")
        );
    }

    #[test]
    fn a_hyphenated_tool_name_survives_the_sequence_dash_strip() {
        let tools = AgentTools::parse("- mcp__srv__do-it - Read");
        assert!(tools.allows("mcp__srv__do-it"), "{tools:?}");
        assert!(tools.allows("read"));
    }

    #[test]
    fn the_summary_is_the_allowlist_as_written() {
        assert_eq!(AgentTools::All.summary(), "*");
        assert_eq!(AgentTools::parse("Bash, Read").summary(), "Bash, Read");
    }

    // ===== the listing =====

    fn defs() -> Vec<AgentDefinition> {
        vec![
            parse_agent(
                "---\nname: general-purpose\ndescription: Does anything.\n---\n",
                "general-purpose",
            )
            .unwrap(),
            parse_agent(
                "---\nname: explore\ndescription: Searches.\ntools: Bash, Read\n---\n",
                "explore",
            )
            .unwrap(),
        ]
    }

    #[test]
    fn the_listing_names_each_type_with_its_tools() {
        assert_eq!(
            agent_listing(&defs(), 8_000),
            "- general-purpose: Does anything. (Tools: *)\n\
             - explore: Searches. (Tools: Bash, Read)"
        );
        assert_eq!(agent_listing(&[], 8_000), "");
    }

    #[test]
    fn a_tight_budget_trims_descriptions_before_dropping_a_type() {
        let mut long = defs();
        long[0].description = "a".repeat(200);
        long[1].description = "b".repeat(200);
        let listing = agent_listing(&long, 200);
        assert_eq!(listing.lines().count(), 2, "every type still listed");
        assert!(listing.contains('…'), "descriptions trimmed: {listing}");
        assert!(
            listing.contains("(Tools: Bash, Read)"),
            "tools survive: {listing}"
        );
    }

    #[test]
    fn an_impossible_budget_degrades_to_names_and_tools() {
        let mut long = defs();
        long[0].description = "a".repeat(200);
        long[1].description = "b".repeat(200);
        let listing = agent_listing(&long, 90);
        assert_eq!(
            listing,
            "- general-purpose (Tools: *)\n- explore (Tools: Bash, Read)"
        );
    }

    // ===== the reminder =====

    #[test]
    fn the_two_sections_share_one_budget_rather_than_spending_it_twice() {
        // The reminder is ONE leading fragment, so its budget is one budget:
        // giving each section the full 1% would put 2% of the window in front
        // of every turn.
        assert_eq!(agent_budget(1_000, "- dataviz: Charts."), 1_000 - 18);
        assert_eq!(agent_budget(10, "- dataviz: Charts."), 0, "skills-first");
        assert_eq!(agent_budget(1_000, ""), 1_000, "no skills, no spend");
        // …and a starved agent section still lists every type, by name and
        // tools — the degradation `agent_listing` already guarantees.
        let listing = agent_listing(&defs(), agent_budget(10, "- dataviz: Charts."));
        assert_eq!(listing.lines().count(), 2, "{listing}");
        assert!(listing.contains("general-purpose"), "{listing}");
    }

    #[test]
    fn agent_section_heads_the_listing_and_is_empty_without_one() {
        assert_eq!(
            agent_section("- explore: Searches. (Tools: Bash, Read)"),
            "Available agent types for the Agent tool:\n\n\
             - explore: Searches. (Tools: Bash, Read)"
        );
        assert_eq!(agent_section(""), "");
        assert_eq!(agent_section(" \n"), "");
    }

    #[test]
    fn listing_sections_carries_both_sections_in_order() {
        // Skills first, then the types — the order the reminder reads them
        // in, behind the project instructions (`crate::reminder`); no
        // wrapper here, since the wrapping is the reminder's own job.
        let rendered = listing_sections("- dataviz: Charts.", &agent_listing(&defs(), 8_000));
        assert_eq!(
            rendered,
            "The following skills are available for use with the Skill tool:\n\n\
             - dataviz: Charts.\n\n\
             Available agent types for the Agent tool:\n\n\
             - general-purpose: Does anything. (Tools: *)\n\
             - explore: Searches. (Tools: Bash, Read)"
        );
        assert!(!rendered.contains("<system-reminder>"), "{rendered}");
    }

    #[test]
    fn either_section_may_be_absent_and_both_absent_is_empty() {
        let agents_only = listing_sections("", "- explore: Searches. (Tools: Bash, Read)");
        assert!(!agents_only.contains("Skill tool"), "{agents_only}");
        assert!(
            agents_only.starts_with(AGENT_LISTING_HEADER),
            "{agents_only}"
        );
        let skills_only = listing_sections("- dataviz: Charts.", "");
        assert!(!skills_only.contains(AGENT_LISTING_HEADER), "{skills_only}");
        assert_eq!(listing_sections("", ""), "");
        assert_eq!(listing_sections("   ", "\n"), "");
    }

    #[test]
    fn the_skills_only_reminder_is_still_the_one_subagents_get() {
        // `skills::listing_message` and a skills-only reminder are the same
        // bytes — a subagent has no `agent` tool, so it gets the skills
        // section alone and must not drift from the lead's wording.
        assert_eq!(
            crate::skills::listing_message("- dataviz: Charts."),
            crate::reminder::reminder_message(&[&listing_sections("- dataviz: Charts.", "")])
        );
    }

    // ===== the system prompt =====

    #[test]
    fn a_body_replaces_the_persona_but_keeps_the_runtime_context() {
        let def = parse("---\ndescription: d\n---\nYou are the explorer.\n");
        let prompt = system_prompt_for(
            Some(&def),
            Some("PERSONA\n\n## Environment\ncwd: /repo"),
            Some("## Environment\ncwd: /repo"),
            "SUBAGENT NOTE",
        );
        assert_eq!(
            prompt.as_deref(),
            Some("You are the explorer.\n\n## Environment\ncwd: /repo\n\nSUBAGENT NOTE")
        );
    }

    #[test]
    fn no_body_keeps_the_sessions_own_prompt_and_the_note() {
        let def = parse("---\ndescription: d\n---\n");
        assert_eq!(
            system_prompt_for(Some(&def), Some("BASE"), Some("CTX"), "NOTE").as_deref(),
            Some("BASE\n\nNOTE")
        );
        assert_eq!(
            system_prompt_for(None, Some("BASE"), Some("CTX"), "NOTE").as_deref(),
            Some("BASE\n\nNOTE")
        );
    }

    #[test]
    fn a_session_with_no_system_prompt_sends_only_the_note() {
        assert_eq!(
            system_prompt_for(None, None, None, "NOTE").as_deref(),
            Some("NOTE")
        );
        assert_eq!(system_prompt_for(None, None, None, "  "), None);
    }

    // ===== the registry =====

    #[test]
    fn the_registry_finds_a_type_by_name_case_folded() {
        let registry = SubagentRegistry::new(defs());
        assert_eq!(
            registry.find("explore").map(|a| a.name),
            Some("explore".to_string())
        );
        assert_eq!(
            registry.find(" Explore ").map(|a| a.name),
            Some("explore".to_string())
        );
        assert!(registry.find("nope").is_none());
        assert_eq!(registry.names(), vec!["general-purpose", "explore"]);
        assert!(!registry.is_empty());
    }

    #[test]
    fn a_rescan_replaces_the_set_everyone_holds() {
        let registry = SubagentRegistry::new(defs());
        let handle = registry.clone();
        registry.replace(vec![]);
        assert!(handle.is_empty(), "the clone sees the rescan");
        assert_eq!(handle.listing(8_000), "");
    }

    #[test]
    fn a_withheld_tool_names_itself_and_the_type_that_lacks_it() {
        let message = withheld_tool_message("write", "explore");
        assert!(message.starts_with("The write tool is not available to the explore agent."));
    }

    #[test]
    fn an_unknown_type_lists_the_ones_that_exist() {
        let registry = SubagentRegistry::new(defs());
        assert_eq!(
            unknown_agent_message("reviewer", &registry.names()),
            "Unknown agent type \"reviewer\". Available types: general-purpose, explore"
        );
        assert_eq!(
            unknown_agent_message("x", &[]),
            "Unknown agent type \"x\": no agent types are available."
        );
    }

    // ===== the fork type =====

    #[test]
    fn the_fork_type_is_built_in_and_inherits_the_leads_model_tools_and_prompt() {
        // A fork is a copy of the lead (docs/agents/fork-agent.md): it runs on
        // the lead's model, tools and prompt by definition, so nothing a file
        // could say about it would still describe a fork.
        let fork = fork_definition();
        assert_eq!(fork.name, FORK_AGENT_TYPE);
        assert!(fork.is_builtin(), "no file backs it");
        assert_eq!(fork.model, AgentModel::Inherit);
        assert_eq!(fork.tools, AgentTools::All);
        assert_eq!(fork.system_prompt, None, "no persona of its own");
        assert!(validate_agent_name(&fork.name).is_ok());
        assert!(
            fork.description.chars().count() <= crate::skills::MAX_LISTING_DESC_CHARS,
            "{}",
            fork.description
        );
        assert!(
            fork.description.contains("whole conversation"),
            "the listing says what sets it apart: {}",
            fork.description
        );
    }

    #[test]
    fn a_type_is_the_fork_however_the_model_spells_it() {
        // The registry's lookup folds case and trims (`SubagentRegistry::find`),
        // so whatever selects the fork's definition is a fork.
        assert!(is_fork(FORK_AGENT_TYPE));
        assert!(is_fork(" Fork "));
        assert!(!is_fork(crate::agents::GENERAL_PURPOSE));
        assert!(!is_fork("forked"));
    }

    #[test]
    fn a_file_cannot_define_the_fork_type() {
        // The name is reserved: a file claiming it by its stem or its
        // frontmatter, in any case, is refused, and the walk raises the error
        // in the startup toast rather than shadowing the built-in.
        for (contents, stem, claimed) in [
            ("---\ndescription: Mine.\n---\n", "fork", "fork"),
            (
                "---\nname: Fork\ndescription: Mine.\n---\n",
                "helper",
                "Fork",
            ),
        ] {
            let error = parse_agent(contents, stem).expect_err("reserved");
            assert_eq!(error, AgentParseError::ReservedName(claimed.to_string()));
            assert!(error.to_string().contains("built-in"), "{error}");
        }
    }
}
