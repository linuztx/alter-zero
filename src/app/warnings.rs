//! The open warnings as the screen's own: the footer's count and the step ↓
//! takes onto it, and the `/warnings` page. See `docs/screen/warnings.md`.
//!
//! The count is the footer's second indicator, built from the shell one
//! ([`super::background`]): ↓ from an idle composer lights it, Enter opens
//! the page it points at, and anything else puts it out. The page is the
//! `/hooks` menu's sibling ([`super::hooks_menu`]): a composer-replacing list
//! with **no text entry**, the hardware cursor hidden while its seat tracks
//! the highlighted `❯`, every key owned while open. Enter goes where the
//! highlighted warning is fixed. Nothing here dismisses one: the list is the
//! session's ([`crate::warnings`]), which drops a warning with its cause.

use super::*;
use crate::warnings::{Area, Fix, Warning, Warnings};

/// The toast `/warnings` answers with when everything works.
pub const NO_WARNINGS_NOTICE: &str = "No warnings";

/// The open `/warnings` page's state (`None` on [`App`] when closed): which
/// warning the `❯` sits on. The rows are derived from the list on every
/// frame.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WarningsPage {
    /// Index of the highlighted row within [`Warnings::open`].
    pub selected: usize,
}

impl App {
    /// What isn't working now.
    #[must_use]
    pub const fn warnings(&self) -> &Warnings {
        &self.warnings
    }

    /// What is wrong with `area` now, in place of what it last reported
    /// ([`Warnings::set`]). An open page's highlight stays on its warning, or
    /// on a real row where that one is fixed, and the footer's goes with the
    /// last of them. Returns whether that changed anything.
    pub fn set_warnings(&mut self, area: Area, warnings: Vec<Warning>) -> bool {
        let lit = self.highlighted_warning().cloned();
        let changed = self.warnings.set(area, warnings);
        if self.warnings.is_empty() {
            self.warnings_focus = false;
        }
        if let Some(page) = self.warnings_page.as_mut().filter(|_| changed) {
            let open = self.warnings.open();
            // Two can go by one title, never with one fix.
            let kept = lit.and_then(|lit| {
                open.iter()
                    .position(|one| one.title == lit.title && one.fix == lit.fix)
            });
            page.selected = kept.unwrap_or(page.selected.min(open.len().saturating_sub(1)));
        }
        changed
    }

    /// Whether the conversation can take a warning cell now: it is on screen
    /// and not in the middle of a sentence, nor between a `!` command and
    /// its output, a review isn't asking what may run, and no page that
    /// lists the same trouble is open.
    #[must_use]
    pub fn warnings_can_be_said(&self) -> bool {
        let listed =
            self.warnings_page.is_some() || self.mcp_menu.is_some() || self.plugins_menu.is_some();
        let mid_sentence = self
            .streaming_text()
            .is_some_and(|text| !text.trim().is_empty());
        let shell_runs = self.status.as_ref().is_some_and(|status| status.shell);
        !self.view.is_overlay()
            && self.agent_view.is_none()
            && self.config_review.is_none()
            && !shell_runs
            && !listed
            && !mid_sentence
    }

    /// The warnings the transcript has yet to say, which it is about to
    /// ([`Warnings::say`]).
    pub fn take_warning_news(&mut self) -> Vec<Warning> {
        self.warnings.say()
    }

    /// Open the `/warnings` page, the highlight on the worst. Abandons any
    /// `?` band / palette / picker (they share the composer the page takes
    /// over) — every page's open rule.
    pub fn open_warnings_page(&mut self) {
        self.shortcuts_open = false;
        self.command_menu = None;
        self.file_search = None;
        self.skill_picker = None;
        self.backtrack = Backtrack::default();
        self.warnings_focus = false;
        self.warnings_page = Some(WarningsPage::default());
    }

    /// Dismiss the page (Esc, Ctrl+C, a fix opening in its place): the
    /// composer returns. No view change — it was never an overlay.
    pub fn close_warnings_page(&mut self) {
        self.warnings_page = None;
    }

    /// The warning the page's `❯` is on, if the page is open and lists one.
    #[must_use]
    pub fn highlighted_warning(&self) -> Option<&Warning> {
        let page = self.warnings_page.as_ref()?;
        self.warnings.open().get(page.selected).copied()
    }

    /// Is the footer's warning count lit, waiting for Enter?
    #[must_use]
    pub const fn warnings_focused(&self) -> bool {
        self.warnings_focus
    }

    /// Should ↓ light up the footer's warning count? The shell indicator's
    /// rule ([`background_focusable`](App::background_focusable)): from an
    /// idle-looking composer, and only with a count to land on.
    pub(super) fn warnings_focusable(&self) -> bool {
        !self.warnings.is_empty()
            && self.input.is_empty()
            && !self.shell_mode
            && self.command_menu.is_none()
            && self.file_search.is_none()
    }

    /// Keys while the footer's warning count is lit — the shell indicator's
    /// contract ([`on_key_background_focus`](App::on_key_background_focus)),
    /// whose neighbour it is: `Enter` opens the page, `Esc` and `Ctrl+C` put
    /// it out, `↑` steps back onto the shells and `↓` on into the roster,
    /// where there is either. `None` for every other key: the highlight
    /// clears and the key does its normal job.
    pub(super) fn on_key_warnings_focus(&mut self, key: KeyEvent) -> Option<Action> {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.warnings_focus = false;
            return Some(Action::None);
        }
        match key.code {
            KeyCode::Enter
                if !key
                    .modifiers
                    .intersects(KeyModifiers::ALT | KeyModifiers::SHIFT) =>
            {
                self.open_warnings_page();
                Some(Action::OpenWarningsPage)
            }
            KeyCode::Down => {
                if self.agent_selectable() {
                    self.warnings_focus = false;
                    self.agent_selection = Some(self.agent_selection_start());
                }
                Some(Action::None)
            }
            KeyCode::Up => {
                self.warnings_focus = false;
                self.background_focus = self.background_focusable();
                Some(Action::None)
            }
            KeyCode::Esc => {
                self.warnings_focus = false;
                Some(Action::None)
            }
            _ => {
                self.warnings_focus = false;
                None
            }
        }
    }

    /// Keys while the `/warnings` page is open. Owns **every** key (routed
    /// at the top of [`on_key`]): ↑/↓ move wrapping at the ends, Home/End
    /// jump, Enter goes where the highlighted warning is fixed, Esc and
    /// Ctrl+C close.
    ///
    /// [`on_key`]: App::on_key
    pub(super) fn on_key_warnings_page(&mut self, key: KeyEvent) -> Action {
        let ctrl_c =
            key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c');
        if ctrl_c || key.code == KeyCode::Esc {
            self.close_warnings_page();
            return Action::CloseWarningsPage;
        }
        if key.code == KeyCode::Enter {
            return self.fix_highlighted_warning();
        }
        let len = self.warnings.count();
        let Some(page) = self.warnings_page.as_mut().filter(|_| len > 0) else {
            return Action::None;
        };
        match key.code {
            KeyCode::Up => page.selected = wrap_step(page.selected, len, -1),
            KeyCode::Down => page.selected = wrap_step(page.selected, len, 1),
            KeyCode::Home => page.selected = 0,
            KeyCode::End => page.selected = len - 1,
            _ => {}
        }
        Action::None
    }

    /// Enter on the page: the page of the app's that fixes the highlighted
    /// warning takes this one's place. A path is copied with the page left
    /// open, for the detail it is copied to follow; one with nothing to open
    /// has said what to do.
    fn fix_highlighted_warning(&mut self) -> Action {
        let Some(fix) = self.highlighted_warning().map(|one| one.fix.clone()) else {
            return Action::None;
        };
        let action = match fix {
            Fix::Copy(path) => return Action::CopyWarningPath(path),
            Fix::Read => return Action::None,
            Fix::Mcp(server) => Action::OpenMcpServer(server),
            Fix::Plugins => Action::OpenPluginsMenu,
            Fix::Login => Action::OpenKeyOnboarding,
            Fix::Model => Action::OpenModelPicker,
        };
        self.close_warnings_page();
        action
    }
}
