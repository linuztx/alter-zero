//! The terminal's own title (`docs/screen/terminal-title.md`): the
//! conversation's title and the project's name, `Fix the wrap bug |
//! alter-zero`, written as an OSC 0 escape so a terminal tab, a window
//! switcher, tmux's pane title and herdr's agents list name the session the
//! way they name Codex's and Claude Code's.
//!
//! This is the pure half: what the title says ([`source`], [`text`]), how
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

/// `{thread} | {project}`, or one of them alone when the other is missing
/// or cleans away to nothing; `None` when both do. A project whose name
/// holds `@` gives way to a thread title: Herdr skips a title with `@` in
/// it as a shell's `user@host`, which would hide the conversation's.
#[must_use]
pub fn text(thread: Option<&str>, cwd: Option<&str>) -> Option<String> {
    let thread = thread
        .map(|t| sanitize(t, THREAD_MAX_CHARS))
        .filter(|t| !t.is_empty());
    let project = cwd
        .map(|c| sanitize(project_name(c), PROJECT_MAX_CHARS))
        .filter(|p| !p.is_empty());
    match (thread, project) {
        (Some(t), Some(p)) if p.contains('@') => Some(t),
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
/// it rides in, cleaned as every thread title is
/// ([`clean_title`](crate::thread_title::clean_title): control characters
/// spaced out, bidi controls dropped, whitespace collapsed), a longer line
/// cut on `…` against its word. Empty when nothing is left.
#[must_use]
pub fn sanitize(part: &str, max: usize) -> String {
    let Some(line) = crate::thread_title::clean_title(part) else {
        return String::new();
    };
    if line.chars().count() <= max {
        return line;
    }
    let mut cut: String = line.chars().take(max.saturating_sub(1)).collect();
    cut.truncate(cut.trim_end().len());
    cut.push(ELLIPSIS);
    cut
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
    /// What the last title was built from.
    from: Option<Built>,
    /// How many titles were built: what the tests count.
    builds: usize,
    /// Never write a title ([`Titles::off`]).
    off: bool,
}

/// What a title is built from, read off the app without copying it.
#[derive(Debug, Clone, Copy)]
pub struct Source<'a> {
    /// The **Terminal title** row.
    on: bool,
    /// The conversation's title.
    thread: Option<&'a str>,
    /// The session's working directory.
    cwd: Option<&'a str>,
}

/// What the session's title is built from now.
#[must_use]
pub fn source(app: &App) -> Source<'_> {
    Source {
        on: app.settings().terminal_title,
        thread: app.thread_title(),
        cwd: app.session.as_ref().map(|info| info.cwd.as_str()),
    }
}

impl Source<'_> {
    /// The title the session wants, or `None` for none: the **Terminal
    /// title** row off, or nothing yet to name (no working directory
    /// known). The conversation's title is the one the input box's rule
    /// shows, so the **Thread title** row off leaves the project's name
    /// alone.
    #[must_use]
    pub fn wanted(&self) -> Option<String> {
        self.on.then(|| text(self.thread, self.cwd)).flatten()
    }
}

/// A [`Source`] kept: what the last title was built from.
#[derive(Debug)]
struct Built {
    on: bool,
    thread: Option<String>,
    cwd: Option<String>,
}

impl Built {
    fn of(source: &Source<'_>) -> Self {
        Self {
            on: source.on,
            thread: source.thread.map(str::to_owned),
            cwd: source.cwd.map(str::to_owned),
        }
    }

    fn is(&self, source: &Source<'_>) -> bool {
        self.on == source.on
            && self.thread.as_deref() == source.thread
            && self.cwd.as_deref() == source.cwd
    }
}

impl Titles {
    /// Titles that never write: for a terminal under GNU Screen (`STY`
    /// set), which cuts a title by bytes, so a character split there can
    /// reach the terminal as control bytes.
    #[must_use]
    pub fn off() -> Self {
        Self {
            off: true,
            ..Self::default()
        }
    }

    /// The bytes that make the terminal show what `source` says, or `None`
    /// when it already does. The title is built only when what it is built
    /// from changed, so the loop's common call is a compare.
    pub fn sync(&mut self, source: Source<'_>) -> Option<String> {
        if self.off || self.from.as_ref().is_some_and(|from| from.is(&source)) {
            return None;
        }
        self.from = Some(Built::of(&source));
        self.builds += 1;
        self.update(source.wanted())
    }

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
