//! What isn't working in this session, and how to fix it: the warning cell,
//! the footer's `⚠ N warnings` and the `/warnings` page all read the one list
//! kept here. See `docs/screen/warnings.md`.
//!
//! A warning is **derived, never raised by hand**: each [`Area`] says what is
//! wrong with it now, as often as it likes ([`Warnings::set`]), and a warning
//! leaves when its cause does. Nothing dismisses one. The list also knows
//! which warnings the transcript has already said ([`Warnings::say`]), so a
//! problem is announced once however often its area reports it, and again
//! only once it has gone and come back.
//!
//! `causes` words each problem — the title, what it costs, the fix — from
//! what the boundary read. Nothing here opens a file or asks a server.

use std::collections::BTreeMap;
use std::time::Duration;

mod causes;

pub use self::causes::{
    ConfigFile, FileFault, Loaded, NoModel, builtins_warning, checkpoints_warning, config_warning,
    doc_budget_warning, hooks_warning, load_warnings, mcp_config_warnings, mcp_warnings,
    model_warning, plugin_warnings, project_hooks_warning, provider_warnings, recording_warning,
    restart_warning, secrets_warning, trust_warning,
};

/// How long news waits for the MCP servers still connecting, so that what a
/// launch finds wrong is one cell rather than one a server.
pub const GATHER: Duration = Duration::from_secs(5);

/// How much longer news found `since` ago should wait to be said: nothing
/// once no server is `connecting`, or [`GATHER`] is over.
#[must_use]
pub fn gather_for(since: Duration, connecting: bool) -> Option<Duration> {
    GATHER
        .checked_sub(since)
        .filter(|left| connecting && !left.is_zero())
}

/// How bad it is: what `✘` and `⚠` say before a warning's title. The broken
/// come first wherever warnings are listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    /// Something the user set up is off.
    Broken,
    /// Something works less well than it could, or waits for the user.
    Attention,
}

/// The part of the session a warning is about. One area's report replaces
/// that area's last one and no other's, and the order here is the order they
/// are listed in, within a severity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Area {
    /// The conversation's own file.
    Recording,
    /// The model the session was meant to run.
    Model,
    /// `config.json`.
    Selection,
    /// `settings.json`.
    Settings,
    /// `permissions.json`.
    Permissions,
    /// `trust.json`.
    Trust,
    /// The user's `hooks.json`.
    Hooks,
    /// The project's `hooks.json`.
    ProjectHooks,
    /// `secrets.json`.
    Secrets,
    /// `providers.toml`.
    Providers,
    /// The `mcp.json` files.
    McpFiles,
    /// The MCP servers themselves.
    Mcp,
    /// The installed plugins.
    Plugins,
    /// The `SKILL.md` files.
    Skills,
    /// The `agents/*.md` files.
    Agents,
    /// The skills and agent types the app ships, as the launch writes them.
    Builtins,
    /// The project's `AGENTS.md`.
    Instructions,
    /// The checkpoint store.
    Checkpoints,
}

/// Where a warning is fixed: what Enter does on its row of the `/warnings`
/// page, and the command its row in the cell ends on.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Fix {
    /// The named server's page in `/mcp`.
    Mcp(String),
    /// `/plugins`, whose rows say which one didn't load.
    Plugins,
    /// `/login`.
    Login,
    /// `/model`.
    Model,
    /// The path of the file to edit, to copy.
    Copy(String),
    /// Nothing the app can open: the detail says what to do.
    Read,
}

impl Fix {
    /// The slash command that opens it, for a fix that has one.
    #[must_use]
    pub const fn command(&self) -> Option<&'static str> {
        match self {
            Self::Mcp(_) => Some("/mcp"),
            Self::Plugins => Some("/plugins"),
            Self::Login => Some("/login"),
            Self::Model => Some("/model"),
            Self::Copy(_) | Self::Read => None,
        }
    }
}

/// One thing that isn't working.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Warning {
    pub severity: Severity,
    /// What is wrong, in a few words: `linear needs a sign-in`.
    pub title: String,
    /// What the cell's row adds to the title when it lists several, led by
    /// its own punctuation: `, so your hooks are off`, `: not found`. Empty
    /// where the title says it all.
    pub tail: String,
    /// The whole of it — what it costs, where, and what to do — as
    /// sentences.
    pub detail: String,
    pub fix: Fix,
}

impl Warning {
    /// The warning on one row: the title and its tail.
    #[must_use]
    pub fn line(&self) -> String {
        format!("{}{}", self.title, self.tail)
    }

    /// The whole of it on one line, for where there is no cell and no page:
    /// a headless run's stderr. No control characters, which a terminal
    /// would obey: a checkout names its folders as it likes.
    #[must_use]
    pub fn in_full(&self) -> String {
        format!("{}. {}", self.title, self.detail)
            .chars()
            .filter(|c| !c.is_control())
            .collect()
    }

    /// Whether both say the same thing is wrong. The detail may have moved
    /// on (a file has grown) without there being anything new to say.
    fn is_same(&self, other: &Self) -> bool {
        self.title == other.title && self.tail == other.tail && self.fix == other.fix
    }
}

/// Every open warning, and which of them have been said.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Warnings {
    open: BTreeMap<Area, Vec<Entry>>,
}

/// A warning, and whether the transcript has said it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    warning: Warning,
    said: bool,
}

impl Warnings {
    /// What is wrong with `area` now, in place of whatever it last reported;
    /// nothing once it works. One it reported before keeps having been said.
    /// Returns whether that changed anything.
    pub fn set(&mut self, area: Area, warnings: Vec<Warning>) -> bool {
        let before = self.open.remove(&area).unwrap_or_default();
        let now: Vec<Entry> = warnings
            .into_iter()
            .map(|warning| {
                let said = before
                    .iter()
                    .any(|entry| entry.said && entry.warning.is_same(&warning));
                Entry { warning, said }
            })
            .collect();
        let changed = now != before;
        if !now.is_empty() {
            self.open.insert(area, now);
        }
        changed
    }

    /// What `area` last reported.
    #[must_use]
    pub fn of(&self, area: Area) -> Vec<&Warning> {
        self.open
            .get(&area)
            .into_iter()
            .flatten()
            .map(|entry| &entry.warning)
            .collect()
    }

    /// The entries in the order they are listed: the broken first, then by
    /// area.
    fn entries(&self) -> Vec<&Entry> {
        let mut entries: Vec<&Entry> = self.open.values().flatten().collect();
        entries.sort_by_key(|entry| entry.warning.severity);
        entries
    }

    /// Every open warning, the broken first.
    #[must_use]
    pub fn open(&self) -> Vec<&Warning> {
        self.entries().iter().map(|entry| &entry.warning).collect()
    }

    /// How many are open.
    #[must_use]
    pub fn count(&self) -> usize {
        self.open.values().map(Vec::len).sum()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.open.is_empty()
    }

    /// Whether any open warning has yet to be said.
    #[must_use]
    pub fn has_news(&self) -> bool {
        self.open.values().flatten().any(|entry| !entry.said)
    }

    /// The warnings nothing has said yet, in the order they are listed — and
    /// from here on they have been.
    pub fn say(&mut self) -> Vec<Warning> {
        let news = self
            .entries()
            .into_iter()
            .filter(|entry| !entry.said)
            .map(|entry| entry.warning.clone())
            .collect();
        for entry in self.open.values_mut().flatten() {
            entry.said = true;
        }
        news
    }

    /// The open warnings that have been said: what a screen laid out afresh
    /// shows again.
    #[must_use]
    pub fn said(&self) -> Vec<Warning> {
        self.entries()
            .into_iter()
            .filter(|entry| entry.said)
            .map(|entry| entry.warning.clone())
            .collect()
    }
}

#[cfg(test)]
mod tests;
