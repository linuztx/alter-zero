//! The terminal's own title (`docs/screen/terminal-title.md`): the
//! conversation's title and the project's name, `Fix the wrap bug |
//! alter-zero`, written as an OSC 0 escape so a terminal tab, a window
//! switcher, tmux's pane title and herdr's agents list name the session the
//! way they name Codex's and Claude Code's.
//!
//! This is the pure half: what the title says ([`title`], [`text`]), how
//! a part is cleaned and cut ([`sanitize`]), the escapes, and [`Titles`],
//! which turns the title the app wants into the bytes to write only when it
//! changed, and puts the terminal's own title back on the way out. The
//! boundary (`src/tui/terminal_title.rs`) writes those bytes between frames.

use crate::app::App;

/// Between the conversation's title and the project's name, as Codex
/// joins its title's parts (herdr's readers split on it).
pub const SEPARATOR: &str = " | ";

/// The most characters the conversation's title keeps (Codex's cap).
pub const THREAD_MAX_CHARS: usize = 48;

/// The most characters the project's name keeps (Codex's cap).
pub const PROJECT_MAX_CHARS: usize = 24;

/// What a cut part ends on: one character, never `...`.
const ELLIPSIS: char = '…';

/// Save the terminal's own title on its title stack (XTWINOPS 22), before
/// the first title is written, so the quit can put it back.
pub const PUSH: &str = "\x1b[22;0t";

/// Put the saved title back (XTWINOPS 23). A terminal without a title
/// stack ignores it and keeps the empty title written before it.
pub const POP: &str = "\x1b[23;0t";

/// The variable that seeds the `/settings` **Terminal title** row for a
/// run, never saved.
pub const TERMINAL_TITLE_ENV: &str = "ALTER_ZERO_TERMINAL_TITLE";

/// The title the session wants now, or `None` for none: the **Terminal
/// title** row off, or nothing yet to name (no working directory known).
/// The conversation's title is the one the input box's rule shows, so the
/// **Thread title** row off leaves the project's name alone.
#[must_use]
pub fn title(app: &App) -> Option<String> {
    if !app.settings().terminal_title {
        return None;
    }
    text(
        app.thread_title(),
        app.session.as_ref().map(|info| info.cwd.as_str()),
    )
}

/// `{thread} | {project}`, or one of them alone when the other is missing
/// or cleans away to nothing; `None` when both do.
#[must_use]
pub fn text(thread: Option<&str>, cwd: Option<&str>) -> Option<String> {
    let thread = thread
        .map(|t| sanitize(t, THREAD_MAX_CHARS))
        .filter(|t| !t.is_empty());
    let project = cwd
        .map(|c| sanitize(project_name(c), PROJECT_MAX_CHARS))
        .filter(|p| !p.is_empty());
    match (thread, project) {
        (Some(t), Some(p)) => Some(format!("{t}{SEPARATOR}{p}")),
        (Some(one), None) | (None, Some(one)) => Some(one),
        (None, None) => None,
    }
}

/// The project's name: the last part of the working directory as the
/// footer shows it (`~/src/alter-zero` → `alter-zero`), `~` for home.
#[must_use]
pub fn project_name(cwd: &str) -> &str {
    let trimmed = cwd.trim_end_matches(['/', '\\']);
    if trimmed.is_empty() {
        return cwd;
    }
    trimmed.rsplit(['/', '\\']).next().unwrap_or(trimmed)
}

/// One line of at most `max` characters that cannot end or bend the escape
/// it rides in: control characters and invisible or reordering format
/// characters dropped, every run of whitespace one space, the ends trimmed,
/// and a longer line cut on `…`.
#[must_use]
pub fn sanitize(part: &str, max: usize) -> String {
    let mut words: Vec<String> = Vec::new();
    let mut word = String::new();
    for ch in part.chars() {
        if ch.is_whitespace() {
            if !word.is_empty() {
                words.push(std::mem::take(&mut word));
            }
        } else if !is_hidden(ch) {
            word.push(ch);
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    let line = words.join(" ");
    if line.chars().count() <= max {
        return line;
    }
    let mut cut: String = line.chars().take(max.saturating_sub(1)).collect();
    cut.truncate(cut.trim_end().len());
    cut.push(ELLIPSIS);
    cut
}

/// A character a title must not carry: a control character, or one that
/// draws nothing or reorders what follows (the Trojan Source set).
fn is_hidden(ch: char) -> bool {
    ch.is_control()
        || matches!(
            ch,
            '\u{00AD}'
                | '\u{034F}'
                | '\u{061C}'
                | '\u{180E}'
                | '\u{200B}'..='\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2060}'..='\u{206F}'
                | '\u{FE00}'..='\u{FE0F}'
                | '\u{FEFF}'
        )
}

/// The escape that sets the terminal's title (OSC 0, ended by BEL, which
/// every terminal and tmux read).
#[must_use]
pub fn set_escape(title: &str) -> String {
    format!("\x1b]0;{title}\x07")
}

/// The terminal's title as the session last wrote it, turning the title it
/// wants into the bytes to write.
#[derive(Debug, Default)]
pub struct Titles {
    /// The title last written, `None` before the first or once taken back.
    shown: Option<String>,
}

impl Titles {
    /// The bytes that make the terminal show `wanted`, or `None` when it
    /// already does. The first title saves the terminal's own before it;
    /// `None` after a title puts that one back.
    pub fn update(&mut self, wanted: Option<String>) -> Option<String> {
        if wanted == self.shown {
            return None;
        }
        let escape = match &wanted {
            Some(title) if self.shown.is_none() => format!("{PUSH}{}", set_escape(title)),
            Some(title) => set_escape(title),
            None => restore_escape(),
        };
        self.shown = wanted;
        Some(escape)
    }

    /// The bytes that hand the terminal its own title back on the way out,
    /// or `None` when the session never wrote one.
    pub fn restore(&mut self) -> Option<String> {
        self.shown.take().map(|_| restore_escape())
    }
}

/// An empty title, then the saved one off the stack: a terminal with no
/// title stack is left with none rather than the session's.
fn restore_escape() -> String {
    format!("{}{POP}", set_escape(""))
}

#[cfg(test)]
mod tests;
