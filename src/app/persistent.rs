//! `/persistent` in the session's state (`docs/llm/persistent-mode.md`): the
//! toggle and its notice. The rules are `llm::persistent`'s, and the notes that
//! tell the model of the mode are `app::mode_notes`'. Built from the speed
//! tiers' half of `app::mod`.

use super::*;

impl App {
    /// Inject the active model's persistent mode (a `/model` switch, the
    /// startup seed, a resume or the capability probe) — `None` for a model
    /// that does not offer it, which takes `/persistent` out of the palette.
    pub fn set_persistent(&mut self, persistent: Option<PersistentState>) {
        self.persistent = persistent;
    }

    /// Whether the session has persistent mode on.
    #[must_use]
    pub fn persistent_on(&self) -> bool {
        self.persistent.as_ref().is_some_and(|state| state.on)
    }

    /// `/persistent`: turn the mode on, or back off, and hand the loop the
    /// state it moved to. The row exists only while the model offers the
    /// mode, so a state that is gone is a no-op, as a tier's is.
    pub(super) fn toggle_persistent(&mut self) -> Action {
        match self.persistent.as_mut() {
            Some(state) => {
                state.on = !state.on;
                Action::SetPersistent(state.on)
            }
            None => Action::None,
        }
    }

    /// A thinking level was chosen, or the conversation cleared: the mode
    /// ends. Whether it was on.
    pub(super) fn leave_persistent(&mut self) -> bool {
        let was_on = self.persistent_on();
        if let Some(state) = self.persistent.as_mut() {
            state.on = false;
        }
        was_on
    }

    /// The toast that confirms a toggle: the level's own line where the
    /// model's record gave one, as a speed tier's repeats its own.
    #[must_use]
    pub fn persistent_notice(&self) -> String {
        match self.persistent.as_ref().filter(|state| state.on) {
            Some(state) if !state.support.description.is_empty() => {
                format!("Persistent mode: on — {}", state.support.description)
            }
            Some(_) => "Persistent mode: on".to_string(),
            None => "Persistent mode: off".to_string(),
        }
    }
}
