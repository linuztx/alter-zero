//! Terminal titles at the I/O boundary (docs/screen/terminal-title.md).
//! Like the herdr-core status, write only between flushed frames.

use alter_zero::terminal_title::Titles;

use super::Session;
use super::herdr::HerdrReporter;

/// Run once after the first interactive frame. GNU Screen truncates
/// Unicode to bytes, which can turn text into terminal controls. TERM
/// alone is ambiguous because tmux also uses "screen".
pub(crate) fn start(herdr: Option<&HerdrReporter>) -> Option<Titles> {
    (std::env::var_os("STY").is_none() && HerdrReporter::allows_title(herdr)).then(Titles::default)
}

impl Session<'_> {
    /// A title can arrive without any change to the turn's status.
    pub(crate) fn sync_terminal_title(&mut self) {
        let Some(titles) = &mut self.titles else {
            return;
        };
        if let Some(escape) = titles.update(
            self.app.settings().terminal_title,
            self.app.thread_title(),
            self.app.session.as_ref().map(|info| info.cwd.as_str()),
        ) {
            // A failed write is the terminal gone, which the next paint reports.
            let _ = self.term.write_escape(&escape);
        }
    }

    /// Restore the shell's title on quit, including a loop error.
    pub(crate) fn restore_terminal_title(&mut self) {
        if let Some(escape) = self.titles.as_mut().and_then(Titles::restore) {
            let _ = self.term.write_escape(&escape);
        }
    }
}
