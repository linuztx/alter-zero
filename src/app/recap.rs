//! The conversation recap on [`App`] (`docs/sessions/recap.md`): the request
//! `/recap` or the automatic recap asks, the refusals, the round and the
//! conversation state that keep only a fresh answer, and when the automatic
//! one is due. The request itself — what it carries, how an answer is read —
//! is the pure [`crate::recap`]; the thread that asks and the timer are the
//! boundary's.

use std::time::Instant;

use super::*;
use crate::recap::{AutoRecap, RecapAnswer, RecapProgress, RecapRequest, Speaker, recap_notice};

/// The toast when `/recap` is run while a turn is active: the recap would
/// describe a conversation still moving.
pub const RECAP_BUSY_NOTICE: &str = "/recap is disabled while a task is in progress";

/// The toast when there is nothing of the user's to recap.
pub const RECAP_EMPTY_NOTICE: &str = "Nothing to recap";

/// The toast when `/recap` is run while a recap is being written.
pub const RECAP_RUNNING_NOTICE: &str = "A recap is already being written";

/// Why an automatic recap is not asked with the **Automatic recap** row off.
/// Never shown: the automatic recap has no one to tell.
pub const RECAP_OFF_NOTICE: &str = "Automatic recap is off";

/// What asked for a recap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecapTrigger {
    /// `/recap`: shows a row while it is written, and says why it failed.
    Manual,
    /// The terminal was left unfocused: silent until it lands, retried once.
    Automatic,
}

/// What an answer does once it lands ([`App::apply_recap`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecapOutcome {
    /// Commit this text as the recap's local notice.
    Show(String),
    /// The request failed: a manual one says so, an automatic one waits to
    /// retry.
    Failed {
        /// What asked for it.
        trigger: RecapTrigger,
        /// Why it failed.
        reason: String,
    },
    /// Not the request in flight, or about a conversation that has moved on.
    Dropped,
}

/// What [`App`] keeps of the recap.
#[derive(Debug, Default)]
pub(super) struct RecapState {
    /// Rounds handed out so far; the next request's is one more.
    rounds: u64,
    /// The request in flight, if any.
    asked: Option<Asked>,
    /// When an automatic recap is due.
    auto: AutoRecap,
    /// When a failed automatic recap tries again.
    retry_at: Option<Instant>,
    /// An automatic recap failed and its retry did too: none is asked
    /// again until the conversation moves or the user comes and goes.
    gave_up: bool,
}

/// The request in flight, and the conversation it was asked about.
#[derive(Debug)]
struct Asked {
    round: u64,
    trigger: RecapTrigger,
    epoch: u64,
    generation: u64,
    len: usize,
}

impl App {
    /// How far the conversation has come, derived from its history: every
    /// turn summary is a finished turn, and a recap's cell
    /// ([`is_recap_notice`](crate::recap::is_recap_notice)) restarts the
    /// count since the newest recap. Derived, so a resume, a rewind and
    /// `/clear` need no bookkeeping.
    #[must_use]
    pub fn recap_progress(&self) -> RecapProgress {
        let mut progress = RecapProgress::default();
        for item in &self.history {
            match item {
                HistoryItem::Summary(_) => {
                    progress.completed_turns += 1;
                    if let Some(since) = progress.since_recap.as_mut() {
                        *since += 1;
                    }
                }
                HistoryItem::Message(m)
                    if m.role == Role::Local && crate::recap::is_recap_notice(&m.text) =>
                {
                    progress.since_recap = Some(0);
                }
                _ => {}
            }
        }
        progress
    }

    /// The request for a recap of the conversation — the user's messages and
    /// the replies, never tools, thoughts or notices — under a new round, the
    /// only one whose answer will apply.
    ///
    /// # Errors
    /// The toast saying why none is asked: a turn is running, a recap is
    /// already being written, the **Automatic recap** row is off (for an
    /// automatic one), or nothing of the user's is there to recap.
    pub fn recap_request(&mut self, trigger: RecapTrigger) -> Result<RecapRequest, &'static str> {
        if self.turn_active() {
            return Err(RECAP_BUSY_NOTICE);
        }
        if self.recap.asked.is_some() {
            return Err(RECAP_RUNNING_NOTICE);
        }
        if trigger == RecapTrigger::Automatic && !self.settings.auto_recap {
            return Err(RECAP_OFF_NOTICE);
        }
        let entries = self.history.iter().filter_map(|item| match item {
            HistoryItem::Message(m) if m.role.is_user() => Some((Speaker::User, m.text.as_str())),
            HistoryItem::Message(m) if m.role == Role::Assistant => {
                Some((Speaker::Assistant, m.text.as_str()))
            }
            _ => None,
        });
        let round = self.recap.rounds + 1;
        let request = RecapRequest::new(round, entries).ok_or(RECAP_EMPTY_NOTICE)?;
        self.recap.rounds = round;
        self.recap.retry_at = None;
        self.recap.asked = Some(Asked {
            round,
            trigger,
            epoch: self.history_epoch,
            generation: self.history_generation,
            len: self.history.len(),
        });
        Ok(request)
    }

    /// Whether a recap is being written.
    #[must_use]
    pub const fn recap_in_flight(&self) -> bool {
        self.recap.asked.is_some()
    }

    /// Whether a `/recap` is being written — what the strip's row shows. An
    /// automatic recap is written unseen: the user is away.
    #[must_use]
    pub fn recap_pending(&self) -> bool {
        self.recap
            .asked
            .as_ref()
            .is_some_and(|asked| asked.trigger == RecapTrigger::Manual)
    }

    /// Apply a recap's answer landing at `now`. Only the request in flight
    /// is answered, and only while its conversation is as it was asked
    /// about — same epoch, same history, no turn running — so a recap never
    /// describes a conversation that has moved on. A failed automatic recap
    /// books its one retry.
    pub fn apply_recap(&mut self, answer: RecapAnswer, now: Instant) -> RecapOutcome {
        if self
            .recap
            .asked
            .as_ref()
            .is_none_or(|asked| asked.round != answer.round)
        {
            return RecapOutcome::Dropped;
        }
        let Some(asked) = self.recap.asked.take() else {
            return RecapOutcome::Dropped;
        };
        let fresh = asked.epoch == self.history_epoch
            && asked.generation == self.history_generation
            && asked.len == self.history.len()
            && !self.turn_active();
        if !fresh {
            return RecapOutcome::Dropped;
        }
        match answer.recap {
            Ok(recap) => RecapOutcome::Show(recap_notice(&recap)),
            Err(reason) => {
                if asked.trigger == RecapTrigger::Automatic {
                    let mark = asked.generation.wrapping_shl(32) ^ asked.len as u64;
                    self.recap.retry_at = self.recap.auto.retry_deadline(mark, now);
                    self.recap.gave_up = self.recap.retry_at.is_none();
                }
                RecapOutcome::Failed {
                    trigger: asked.trigger,
                    reason,
                }
            }
        }
    }

    /// Forget the request in flight — a turn started, the conversation was
    /// cleared or replaced: its answer will not apply.
    pub fn forget_recap(&mut self) {
        self.recap.asked = None;
    }

    /// The terminal lost focus at `now`.
    pub fn recap_focus_lost(&mut self, now: Instant) {
        self.recap.auto.focus_lost(now);
    }

    /// The terminal has focus again — said by the terminal, or proved by a
    /// key. An automatic request in flight is dropped (the user is back
    /// before it was needed) and its retry with it; whether one was, so the
    /// boundary stops its thread. A `/recap` keeps going.
    pub fn recap_focus_gained(&mut self) -> bool {
        self.recap.auto.focus_gained();
        self.recap.retry_at = None;
        self.recap.gave_up = false;
        self.recap
            .asked
            .take_if(|asked| asked.trigger == RecapTrigger::Automatic)
            .is_some()
    }

    /// The conversation moved at `now`: a turn ended, or a conversation was
    /// loaded. The automatic recap's wait restarts from here.
    pub fn recap_activity(&mut self, now: Instant) {
        self.recap.auto.activity(now);
        self.recap.gave_up = false;
    }

    /// Whether an automatic recap should be asked at `now`: the row is on,
    /// nothing runs, and the wait is over — or a failed one's retry is due.
    #[must_use]
    pub fn auto_recap_due(&self, now: Instant) -> bool {
        if !self.auto_recap_may_run() {
            return false;
        }
        match self.recap.retry_at {
            Some(at) => now >= at,
            None => self.recap.auto.is_due(self.recap_progress(), now),
        }
    }

    /// When the boundary should next look whether a recap is due — `None`
    /// while none can be, so an idle app books no frame for it.
    #[must_use]
    pub fn next_recap_check(&self) -> Option<Instant> {
        if !self.auto_recap_may_run() {
            return None;
        }
        self.recap
            .retry_at
            .or_else(|| self.recap.auto.deadline(self.recap_progress()))
    }

    /// The row is on, the terminal is unfocused (checked before anything
    /// scans the history, so a focused app's draw ticks cost nothing), no
    /// turn runs, no recap is being written, and the last automatic one was
    /// not given up on.
    fn auto_recap_may_run(&self) -> bool {
        self.settings.auto_recap
            && self.recap.auto.is_unfocused()
            && !self.turn_active()
            && self.recap.asked.is_none()
            && !self.recap.gave_up
    }
}
