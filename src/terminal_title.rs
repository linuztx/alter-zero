//! The terminal title for interactive sessions (docs/screen/terminal-title.md).
//! Like the composer's thread label it names the main conversation. Only
//! the boundary in `src/tui/terminal_title.rs` writes to the terminal.

use serde::{Deserialize, Serialize};

/// Keep tab labels compact without shortening the saved conversation title.
const THREAD_MAX_CHARS: usize = 48;
const PROJECT_MAX_CHARS: usize = 24;

/// Seed the directory's Terminal title setting for one run.
pub const TERMINAL_TITLE_ENV: &str = "ALTER_ZERO_TERMINAL_TITLE";

/// What to show in the terminal's title bar.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Name the project even when the conversation has no title yet.
    #[default]
    ThreadAndProject,
    /// Only name the conversation, leaving the directory private.
    Thread,
    /// Leave the terminal's own title alone.
    Off,
}

impl Mode {
    /// Unknown overrides leave the saved setting alone.
    #[must_use]
    pub fn from_env(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "1" | "true" | "yes" | "on" | "thread_and_project" => Some(Self::ThreadAndProject),
            "thread" => Some(Self::Thread),
            "0" | "false" | "no" | "off" => Some(Self::Off),
            _ => None,
        }
    }

    pub(crate) fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::ThreadAndProject => "thread + project",
            Self::Thread => "thread only",
            Self::Off => "off",
        }
    }

    pub(crate) fn next(self) -> Self {
        match self {
            Self::ThreadAndProject => Self::Thread,
            Self::Thread => Self::Off,
            Self::Off => Self::ThreadAndProject,
        }
    }
}

/// Only the last directory component. A shell-like suffix containing '@'
/// would hide the entire title in Herdr Desktop's Agents list.
fn project(cwd: &str) -> Option<&str> {
    cwd.trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .filter(|name| !name.is_empty() && !name.contains('@'))
}

/// Keep terminal controls (especially BEL, ESC and ST) out of OSC 0. Drop
/// directional formatting but retain the joiners and selectors in emoji.
/// Stop at the first character that would exceed the limit.
fn part(input: &str, limit: usize) -> Option<String> {
    let mut text = String::new();
    let mut space = false;
    let mut left = limit;
    for ch in input.chars() {
        if ch.is_whitespace() || ch.is_control() {
            space = !text.is_empty();
            continue;
        }
        if matches!(
            ch,
            '\u{00ad}' | '\u{061c}' | '\u{200b}' | '\u{200e}' | '\u{200f}'
                | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}'
        ) {
            continue;
        }
        let needed = 1 + usize::from(space);
        if left < needed {
            if left == 0 {
                text.pop();
            }
            text.truncate(text.trim_end().len());
            text.push('…');
            break;
        }
        left -= needed;
        if space {
            text.push(' ');
            space = false;
        }
        text.push(ch);
    }
    (!text.is_empty()).then_some(text)
}

/// A single writer across worktree switches. Cache the inputs as well as
/// the label so a streaming tick neither rebuilds text nor emits bytes.
#[derive(Debug, Default)]
pub struct Titles {
    thread: Option<String>,
    cwd: Option<String>,
    shown: Option<String>,
}

impl Titles {
    /// Return bytes to write between frames, saving the old title once on
    /// the terminal's title stack. An absent title releases that stack slot.
    pub fn update(
        &mut self,
        mode: Mode,
        thread: Option<&str>,
        cwd: Option<&str>,
    ) -> Option<String> {
        let thread = if mode == Mode::Off { None } else { thread };
        let cwd = if mode == Mode::ThreadAndProject {
            cwd
        } else {
            None
        };
        if self.thread.as_deref() == thread && self.cwd.as_deref() == cwd {
            return None;
        }
        self.thread = thread.map(str::to_owned);
        self.cwd = cwd.map(str::to_owned);
        let thread = thread.and_then(|s| part(s, THREAD_MAX_CHARS));
        let project = cwd
            .and_then(project)
            .and_then(|s| part(s, PROJECT_MAX_CHARS));
        let wanted = match (thread, project) {
            (Some(t), Some(p)) => Some(format!("{t} | {p}")),
            (t, p) => t.or(p),
        };
        if wanted == self.shown {
            return None;
        }
        let save = if self.shown.is_none() {
            "\x1b[22;0t"
        } else {
            ""
        };
        self.shown = wanted;
        Some(match &self.shown {
            Some(title) => format!("{save}\x1b]0;{title}\x07"),
            // Clear first for terminals that don't support a title stack.
            None => "\x1b]0;\x07\x1b[23;0t".into(),
        })
    }

    /// Return the terminal to its original title on quit, if we set one.
    pub fn restore(&mut self) -> Option<String> {
        self.update(Mode::Off, None, None)
    }
}

#[cfg(test)]
mod tests;
