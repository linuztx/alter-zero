//! What a turn tells the model of the modes its conversation runs in,
//! persistent mode (`docs/llm/persistent-mode.md`) and a ChatGPT model's
//! `ultra` (`docs/llm/ultra.md`). Which of the notes the conversation heard
//! last is `crate::mode_notes`'s to say, and nothing here keeps it.

use super::*;
use crate::mode_notes::{self, Mode};
use crate::{persistent, ultra};

impl App {
    /// Whether the model is to hand work to subagents unasked: at a ChatGPT
    /// model's `ultra`, unless persistent mode stands in the level's place or
    /// the **Tools** setting withholds `agent` with the rest.
    #[must_use]
    pub fn delegates(&self) -> bool {
        let ultra = |state: &ThinkingState| state.support.delegates(state.mode);
        self.settings.tools && !self.is_persistent() && self.thinking.as_ref().is_some_and(ultra)
    }

    fn in_mode(&self, mode: Mode) -> bool {
        match mode {
            Mode::Persistent => self.is_persistent(),
            Mode::Delegation => self.delegates(),
        }
    }

    /// Tell the conversation what its modes are now, where it was last told
    /// otherwise: the line that takes back the instructions of one that
    /// ended, then the instructions of one that began, or other ones of one
    /// that goes on. Called as a turn opens, before its message is recorded,
    /// and again as its request is derived, for the turns that open on none.
    pub fn sync_mode_notes(&mut self) {
        for on in [false, true] {
            for mode in Mode::ALL {
                if self.in_mode(mode) == on && mode_notes::told(&self.history, mode) != on {
                    self.record_mode_note(mode, on);
                }
            }
        }
        if self.is_persistent()
            && let Some(record) = self.persistent_record()
            && let Some(told) = mode_notes::in_force(&self.history, Mode::Persistent)
            && let Some(text) = persistent::replacement(told, record)
        {
            self.record_hook_note(Mode::Persistent.label(true), &text, None);
        }
    }

    /// What the model's own record has it told in persistent mode, once this
    /// session has read that.
    fn persistent_record(&self) -> Option<&str> {
        let thinking = self.thinking.as_ref()?;
        thinking.support.persistent_instructions.as_deref()
    }

    /// Say `mode` went `on`, or off, at the end of the conversation — with
    /// nothing inline: the toast and the footer say so to the user, and the
    /// Ctrl+O transcript shows what the model was told.
    fn record_mode_note(&mut self, mode: Mode, on: bool) {
        let text = match mode {
            Mode::Persistent => persistent::note(on, self.persistent_record()),
            Mode::Delegation => ultra::note(on),
        };
        self.record_hook_note(mode.label(on), &text, None);
    }

    /// The modes the running turn works by, for
    /// [`restate_mode_notes`](Self::restate_mode_notes): none between turns,
    /// where the next one opens on them.
    pub(super) fn modes_in_turn(&self) -> Vec<Mode> {
        Mode::ALL
            .into_iter()
            .filter(|mode| self.turn_active() && mode_notes::told(&self.history, *mode))
            .collect()
    }

    /// Put the instructions of `modes` back behind a background summary that
    /// took them from the turn it landed in
    /// (`docs/context/background-compaction.md`). That turn runs on in the
    /// modes it opened in, whatever they are by now.
    pub(super) fn restate_mode_notes(&mut self, modes: &[Mode]) {
        for &mode in modes {
            if !mode_notes::told(&self.history, mode) {
                self.record_mode_note(mode, true);
            }
        }
    }

    /// Take back the notes that the message just removed came with, down to
    /// `floor`, so an undone or rewound conversation is what it was before
    /// that message. The next turn says them again, where they still hold.
    pub(super) fn withdraw_mode_notes(&mut self, floor: usize) {
        while self.history.len() > floor && self.history.last().is_some_and(mode_notes::is_note) {
            self.history.pop();
        }
    }
}
