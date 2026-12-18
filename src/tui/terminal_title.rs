//! The terminal's title at the boundary (`docs/screen/terminal-title.md`):
//! reading the title the session wants off `App` at every loop bottom and
//! writing it, between frames, when it changed — and handing the terminal
//! its own title back on the way out. What the title says and when it is
//! written are `alter_zero::terminal_title`'s; this only writes the bytes.

use alter_zero::terminal_title;

use alter_zero::terminal_title::Titles;

use super::Session;

/// The session's titles: none at all under GNU Screen (`STY` set), which
/// cuts a title by bytes (`Titles::off`). tmux keeps `TERM=screen` too, so
/// `TERM` cannot tell them apart.
pub(crate) fn titles() -> Titles {
    if std::env::var_os("STY").is_some() {
        Titles::off()
    } else {
        Titles::default()
    }
}

impl Session<'_> {
    /// Write the title the session wants now (`terminal_title::source`), when
    /// it differs from the last one written — run at every loop bottom,
    /// beside the herdr sync, and once at the end of bootstrap. A compare and
    /// nothing else on the common path; nothing at all in a headless run.
    pub(crate) fn sync_terminal_title(&mut self) {
        if self.headless {
            return;
        }
        if let Some(escape) = self.titles.sync(terminal_title::source(&self.app)) {
            // Written where every paint has flushed, so it never lands
            // inside a frame. A failed write is the terminal gone, which the
            // next paint reports.
            let _ = self.term.write_escape(&escape);
        }
    }

    /// Give the terminal back the title it had before the session's first,
    /// on the way out — nothing when the session never wrote one.
    pub(crate) fn restore_terminal_title(&mut self) {
        if let Some(escape) = self.titles.restore() {
            let _ = self.term.write_escape(&escape);
        }
    }
}
