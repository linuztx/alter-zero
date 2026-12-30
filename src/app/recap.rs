//! The conversation recap on [`App`]: who asked for the one being written,
//! the round and the history epoch that keep its answer with the conversation
//! it is about, and whether one nobody asked for is wanted now. The request
//! itself — what it carries, how an answer is read, how long the wait is — is
//! the pure [`crate::recap`]; the thread that asks, the timer and the
//! terminal's focus are the boundary's. See `docs/slash-commands/recap.md`.

use super::*;
use crate::recap::{NoRecap, Recap, RecapAnswer, RecapRequest, RecapTrigger, worth_recapping};

/// The toast `/recap` raises while a turn is active — the `/compact` rule:
/// what it would tell is still being written.
pub const RECAP_BUSY_NOTICE: &str = "/recap is disabled while a task is in progress";

/// The toast `/recap` raises in an agent's session view: what it would tell,
/// and where it would land, is the conversation that view covers. The row is
/// listed there all the same, since the text of one that is not is sent to the
/// agent.
pub const RECAP_AGENT_VIEW_NOTICE: &str = "/recap works in the main conversation";

/// The toast `/recap` raises before the user has said anything to the agent.
pub const RECAP_EMPTY_NOTICE: &str = "Nothing to recap";

/// The toast a second `/recap` raises while the first is being written.
pub const RECAP_RUNNING_NOTICE: &str = "A recap is already being written";

/// The toast over a `/recap` that something else stopped by starting.
pub const RECAP_OVERTAKEN_NOTICE: &str = "Recap stopped: the conversation has moved on";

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
    Failed(RecapTrigger, NoRecap),
}

/// What [`App`] keeps of the recap: the one request whose answer may still
/// land.
#[derive(Debug, Default)]
pub(super) struct RecapState {
    asked: Option<Asked>,
    /// Rounds handed out so far; the next request's is one more.
    rounds: u64,
    /// Something started and stopped a `/recap`, which its user is still to
    /// be told.
    overtaken: bool,
}

/// The request being written, as [`App`] remembers it.
#[derive(Debug, Clone, Copy)]
struct Asked {
    round: u64,
    trigger: RecapTrigger,
    /// The history epoch it was asked in: a `/clear`, a `/resume` or a
    /// rewind moves it on, and the answer tells a conversation that is gone.
    epoch: u64,
    /// How long it has been written for, as the boundary last read it
    /// ([`App::set_recap_elapsed`]).
    elapsed: Duration,
}

impl App {
    /// How long to wait for a recap nobody asked for, while one is wanted:
    /// the **Auto recap** row's wait, or `None` where it says never. One is
    /// wanted while nothing is left to happen and the conversation has moved
    /// on since it was last told ([`worth_recapping`]). Whether the user is
    /// away is the timer's to say ([`AwayTimer`](crate::recap::AwayTimer)).
    #[must_use]
    pub fn recap_wait(&self) -> Option<Duration> {
        self.settings
            .auto_recap()
            .filter(|_| self.at_rest() && worth_recapping(&self.history))
    }

    /// Nothing runs and nothing is about to: no turn, no subagent whose end
    /// would start one, and a conversation that is this process's to carry on
    /// — not another's shown read-only, nor one whose startup review is still
    /// to be answered.
    pub(super) fn at_rest(&self) -> bool {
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
        let refusal = if self.agent_view.is_some() {
            RECAP_AGENT_VIEW_NOTICE
        } else if self.turn_active() {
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
        let request = RecapRequest::new(round, trigger, &self.history, self.goal())?
            .titled(self.recorded_thread_title());
        self.recap.rounds = round;
        self.recap.asked = Some(Asked {
            round,
            trigger,
            epoch: self.history_epoch,
            elapsed: Duration::ZERO,
        });
        Some(request)
    }

    /// Whether the recap being written may still land: in the conversation it
    /// was asked about, and — unless the user asked for it — only while one
    /// is wanted at all ([`recap_wait`](Self::recap_wait)). The boundary
    /// stops the request once it may not.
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

    /// Inject how long the recap has been written for: before a draw (the
    /// [`set_status_times`](Self::set_status_times) pattern), and once more
    /// as its answer comes, which is how long it took.
    pub fn set_recap_elapsed(&mut self, elapsed: Duration) {
        if let Some(asked) = &mut self.recap.asked {
            asked.elapsed = elapsed;
        }
    }

    /// How long the recap the user asked for has been written for — the
    /// clock on the strip's row for it — or `None` where that row does not
    /// show ([`recapping`](Self::recapping)).
    #[must_use]
    pub fn recap_elapsed(&self) -> Option<Duration> {
        self.recap
            .asked
            .filter(|_| self.recapping())
            .map(|asked| asked.elapsed)
    }

    /// Let go of the recap being written: Esc.
    pub fn drop_recap(&mut self) {
        self.recap.asked = None;
    }

    /// Let go of the recap being written because something is starting, whose
    /// conversation it would no longer tell: a turn, a `!` command, a
    /// `/compact`. Whoever asked for one is waiting for it, and may have done
    /// nothing — a subagent's end starts a turn by itself — so they are told
    /// ([`take_overtaken_recap`](Self::take_overtaken_recap)).
    pub(super) fn overtake_recap(&mut self) {
        self.recap.overtaken |= self.recapping();
        self.drop_recap();
    }

    /// Whether to say now that a `/recap` was stopped
    /// ([`RECAP_OVERTAKEN_NOTICE`]): `true` once for each. Asked at every
    /// loop bottom. What stopped it may have raised a notice of its own by
    /// then, a secret kept from the agent or a skill that will not load, and
    /// there is room for one: that one stands.
    pub fn take_overtaken_recap(&mut self) -> bool {
        let raised = std::mem::take(&mut self.toast_raised);
        std::mem::take(&mut self.recap.overtaken) && !raised
    }

    /// Let go of a recap nobody asked for: its user typed something, and is
    /// at work in the conversation it would tell. The focus coming back is no
    /// reason to — they came for just that, and it is about to land.
    pub fn drop_unasked_recap(&mut self) {
        self.recap
            .asked
            .take_if(|asked| asked.trigger == RecapTrigger::Away);
    }

    /// Take a recap's answer. One that lands is recorded where the
    /// conversation stands, stamped like every item and with how long it
    /// took ([`set_recap_elapsed`](Self::set_recap_elapsed)), for the boundary
    /// to commit; the history only grows by it, and nothing the model is sent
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
                recap.secs = asked.elapsed.as_secs();
                self.history.push(HistoryItem::Recap(recap.clone()));
                RecapOutcome::Landed(asked.trigger, recap)
            }
            Err(none) => RecapOutcome::Failed(asked.trigger, none),
        }
    }
}
