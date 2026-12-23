//! The conversation recap on [`App`]: who asked for the one being written,
//! the round and the history epoch that keep its answer with the conversation
//! it is about, and whether one nobody asked for is wanted now. The request
//! itself — what it carries, how an answer is read, how long the wait is — is
//! the pure [`crate::recap`]; the thread that asks, the timer and the
//! terminal's focus are the boundary's. See `docs/slash-commands/recap.md`.

use super::*;
use crate::recap::{Recap, RecapAnswer, RecapRequest, RecapTrigger, worth_recapping};

/// The toast `/recap` raises while a turn is active — the `/compact` rule:
/// what it would tell is still being written.
pub const RECAP_BUSY_NOTICE: &str = "/recap is disabled while a task is in progress";

/// The toast `/recap` raises before the user has said anything to the agent.
pub const RECAP_EMPTY_NOTICE: &str = "Nothing to recap";

/// The toast a second `/recap` raises while the first is being written.
pub const RECAP_RUNNING_NOTICE: &str = "A recap is already being written";

/// The toast a turn nobody typed raises over the `/recap` it stops.
pub const RECAP_OVERTAKEN_NOTICE: &str = "Recap stopped: the agent is back at work";

/// What came of a recap's answer ([`App::apply_recap`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecapOutcome {
    /// It answers a request that was let go of: nothing is recorded, and
    /// nothing is said.
    Stale,
    /// It is the history's newest item now, stamped: the boundary commits it,
    /// and records one nobody asked for without calling it a use of the
    /// conversation.
    Landed(RecapTrigger, Recap),
    /// There is no recap, for the reason given. Said only to a user who
    /// asked for one.
    Failed(RecapTrigger, String),
}

/// What [`App`] keeps of the recap: whether its user is away, and the one
/// request whose answer may still land.
#[derive(Debug, Default)]
pub(super) struct RecapState {
    /// The terminal is out of focus, and nothing was typed in it since.
    away: bool,
    asked: Option<Asked>,
    /// Rounds handed out so far; the next request's is one more.
    rounds: u64,
}

/// The request being written, as [`App`] remembers it.
#[derive(Debug, Clone, Copy)]
struct Asked {
    round: u64,
    trigger: RecapTrigger,
    /// The history epoch it was asked in: a `/clear`, a `/resume` or a
    /// rewind moves it on, and the answer tells a conversation that is gone.
    epoch: u64,
}

impl App {
    /// Say whether the user is away: the terminal lost its focus, or it came
    /// back or something was typed — for some terminals never say that it did.
    /// A recap nobody asked for is let go with the absence it was for.
    pub fn set_away(&mut self, away: bool) {
        self.recap.away = away;
        if !away {
            self.recap.asked = self
                .recap
                .asked
                .filter(|asked| asked.trigger == RecapTrigger::Command);
        }
    }

    /// Whether the user is away ([`set_away`](Self::set_away)): what a
    /// `/worktree` switch hands on, for the terminal says it once.
    #[must_use]
    pub const fn is_away(&self) -> bool {
        self.recap.away
    }

    /// How long to wait for a recap nobody asked for, while one is wanted —
    /// what its timer runs on ([`AwayTimer`](crate::recap::AwayTimer)): the
    /// **Auto recap** row's wait, `None` where it says never. One is wanted
    /// while the user is away, nothing is left to happen, and the
    /// conversation has moved on since it was last told
    /// ([`worth_recapping`]).
    #[must_use]
    pub fn recap_wait(&self) -> Option<Duration> {
        self.settings
            .auto_recap()
            .filter(|_| self.recap.away && self.at_rest() && worth_recapping(&self.history))
    }

    /// Nothing runs and nothing is about to: no turn, no subagent whose end
    /// would start one, and a conversation that is this process's to carry on
    /// — not another's shown read-only, nor one whose startup review is still
    /// to be answered.
    fn at_rest(&self) -> bool {
        !self.turn_active()
            && self.open_elsewhere.is_none()
            && self.config_review.is_none()
            && !self.agents().iter().any(crate::herdr::agent_busy)
    }

    /// The request for a recap nobody asked for, once its wait is over.
    /// `None` when it is not wanted after all, or one is being written.
    pub fn away_recap_request(&mut self) -> Option<RecapRequest> {
        if self.recap_stands() || self.recap_wait().is_none() {
            return None;
        }
        self.recap_request(RecapTrigger::Away)
    }

    /// `/recap`: ask for one now, however short the conversation — or say why
    /// not.
    pub(super) fn run_recap(&mut self) -> Action {
        let refusal = if self.turn_active() {
            RECAP_BUSY_NOTICE
        } else if self.recapping() {
            RECAP_RUNNING_NOTICE
        } else if let Some(request) = self.recap_request(RecapTrigger::Command) {
            return Action::Recap(request);
        } else {
            RECAP_EMPTY_NOTICE
        };
        Action::Toast(refusal.to_string())
    }

    /// A request over the conversation as it stands, under a new round — the
    /// only one whose answer will land. `None` before the user has said
    /// anything to the agent.
    fn recap_request(&mut self, trigger: RecapTrigger) -> Option<RecapRequest> {
        let round = self.recap.rounds + 1;
        let request =
            RecapRequest::new(round, trigger, &self.history)?.titled(self.recorded_thread_title());
        self.recap.rounds = round;
        self.recap.asked = Some(Asked {
            round,
            trigger,
            epoch: self.history_epoch,
        });
        Some(request)
    }

    /// Whether the recap being written may still land: in the conversation it
    /// was asked about, and — unless the user asked for it — only while it is
    /// still wanted ([`recap_wait`](Self::recap_wait)), which a user who
    /// came back does not. The boundary stops the request once it may not.
    #[must_use]
    pub fn recap_stands(&self) -> bool {
        self.recap.asked.is_some_and(|asked| {
            asked.epoch == self.history_epoch
                && match asked.trigger {
                    RecapTrigger::Command => true,
                    RecapTrigger::Away => self.recap_wait().is_some(),
                }
        })
    }

    /// Whether a recap the user asked for is being written: the strip has a
    /// row for it, and Esc lets go of it. One nobody asked for shows nothing
    /// until it lands.
    #[must_use]
    pub fn recapping(&self) -> bool {
        self.recap
            .asked
            .is_some_and(|asked| asked.trigger == RecapTrigger::Command)
            && self.recap_stands()
    }

    /// Let go of the recap being written: Esc, or a turn starting, whose
    /// conversation it no longer tells.
    pub fn drop_recap(&mut self) {
        self.recap.asked = None;
    }

    /// [`drop_recap`](Self::drop_recap) for a turn that starts by itself, as
    /// when a background agent finishes: the user did nothing to stop the
    /// `/recap` they are waiting for, so this hands back what to tell them.
    pub fn overtake_recap(&mut self) -> Option<&'static str> {
        let asked = self.recapping();
        self.drop_recap();
        asked.then_some(RECAP_OVERTAKEN_NOTICE)
    }

    /// Take a recap's answer. One that lands is recorded where the
    /// conversation stands, stamped like every item, for the boundary to
    /// commit; the history only grows by it, and nothing the model is sent
    /// changes.
    pub fn apply_recap(&mut self, answer: RecapAnswer) -> RecapOutcome {
        let stands = self.recap_stands();
        let Some(asked) = self
            .recap
            .asked
            .take_if(|asked| asked.round == answer.round)
            .filter(|_| stands)
        else {
            return RecapOutcome::Stale;
        };
        match answer.recap {
            Ok(mut recap) => {
                recap.timestamp = self.now_stamp();
                self.history.push(HistoryItem::Recap(recap.clone()));
                RecapOutcome::Landed(asked.trigger, recap)
            }
            Err(reason) => RecapOutcome::Failed(asked.trigger, reason),
        }
    }
}
