//! What a turn tells the model of the modes its conversation runs in,
//! persistent mode (`docs/llm/persistent-mode.md`) and a ChatGPT model's
//! `ultra` (`docs/llm/ultra.md`). Which of the notes the conversation heard
//! last is `crate::mode_notes`'s to say, and nothing here keeps it.

use super::*;
use crate::llm::reasoning::PersistentInstructions;
use crate::mode_notes::{self, CROSSED_LABEL, DEADLINE_LABEL, Mode, NO_DEADLINE_LABEL};
use crate::persistent::{LocalClock, TurnDeadline};
use crate::steer::SteerQueue;
use crate::{persistent, ultra};

/// What a running turn was told of the modes it works in.
#[derive(Debug, Default)]
pub(super) struct ToldInTurn {
    /// The note of each, as it was given.
    modes: Vec<(Mode, String)>,
    deadline: Option<String>,
}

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
        self.sync_deadline();
    }

    /// Give the turn that is opening its deadline, where the model's record
    /// gives turns in persistent mode time
    /// (`docs/llm/persistent-mode.md` *The time budget*). Where it is no
    /// longer known to, an earlier turn's is taken back: it may have passed.
    fn sync_deadline(&mut self) {
        // What was there before a resume or a rewind is no turn's that opens
        // after it, though all there is of it can look like one opening.
        let floor = self.undo_floor.min(self.history.len());
        if mode_notes::deadline_given(&self.history[floor..]) {
            return;
        }
        let earlier = mode_notes::deadline(&self.history).is_some();
        let given = self.turn_deadline().and_then(|turn| turn.note(earlier));
        let (label, text) = match given {
            Some(text) => (DEADLINE_LABEL, text),
            None if earlier => (NO_DEADLINE_LABEL, persistent::no_deadline()),
            None => return,
        };
        self.record_hook_note(label, &text, None);
    }

    /// The deadline of a turn that opens now.
    fn turn_deadline(&self) -> Option<TurnDeadline> {
        let record = self.persistent_record().filter(|_| self.is_persistent())?;
        TurnDeadline::opening(record, self.local_clock()?)
    }

    /// The host's clock, for what the model is told of the time.
    fn local_clock(&self) -> Option<LocalClock> {
        Some(LocalClock {
            now: self.unix_clock?,
            offset: self.local_offset.unwrap_or(|_| 0),
        })
    }

    /// What the model's own record has it told in persistent mode, once this
    /// session has read that.
    fn persistent_record(&self) -> Option<&PersistentInstructions> {
        let thinking = self.thinking.as_ref()?;
        thinking.support.persistent_instructions.as_deref()
    }

    /// Hand the turn about to start what gives it more time as it runs on:
    /// its own thread does, where the next request goes out.
    pub fn hand_deadline(&self, turn: &SteerQueue) {
        turn.set_deadline(self.turn_deadline());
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

    /// What the running turn was told of the modes it works in, for
    /// [`restate_mode_notes`](Self::restate_mode_notes): nothing between
    /// turns, where the next one opens on them.
    pub(super) fn told_in_turn(&self) -> ToldInTurn {
        if !self.turn_active() {
            return ToldInTurn::default();
        }
        let told = |mode| {
            let note = mode_notes::in_force(&self.history, mode)?;
            Some((mode, note.to_string()))
        };
        ToldInTurn {
            modes: Mode::ALL.into_iter().filter_map(told).collect(),
            deadline: mode_notes::deadline(&self.history).map(str::to_string),
        }
    }

    /// Put what the turn was `told` back behind a background summary that
    /// took it from the turn it landed in
    /// (`docs/context/background-compaction.md`). That turn runs on in the
    /// modes and with the model it opened in, whatever they are by now, and to
    /// its deadline.
    pub(super) fn restate_mode_notes(&mut self, told: ToldInTurn) {
        for (mode, note) in told.modes {
            if !mode_notes::told(&self.history, mode) {
                self.record_hook_note(mode.label(true), &note, None);
            }
        }
        if let Some(mut deadline) = told.deadline
            && mode_notes::deadline(&self.history).is_none()
        {
            if let Some(clock) = self.local_clock() {
                deadline = persistent::said_again(&deadline, clock);
            }
            self.record_hook_note(DEADLINE_LABEL, &deadline, None);
        }
    }

    /// Say which of the `messages` the next turn opens on the user had sent
    /// before they could read the agent's last one.
    pub fn note_crossed(&mut self, messages: &[QueuedMessage]) {
        if let Some(note) = crate::llm::send_message::crossed_note(messages) {
            self.record_hook_note(CROSSED_LABEL, &note, None);
        }
    }

    /// Take back the notes that the message just removed came with, down to
    /// `floor`, so an undone or rewound conversation is what it was before
    /// that message. The next turn says them again, where they still hold.
    pub(super) fn withdraw_mode_notes(&mut self, floor: usize) {
        let is_note = |item: &HistoryItem| {
            mode_notes::is_note(item)
                || matches!(item, HistoryItem::HookNote(note) if note.label == CROSSED_LABEL)
        };
        while self.history.len() > floor && self.history.last().is_some_and(is_note) {
            self.history.pop();
        }
    }
}
