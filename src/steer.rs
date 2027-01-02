//! The mid-turn queue's **delivery seam**: messages the user submitted while a
//! turn was already running, waiting to be folded into that turn's context at
//! its next round boundary. See `docs/input/queue.md`.
//!
//! One type, shared by both sides of the app, which is the point: the main
//! session's queue and a subagent session's queue are the *same* mechanism
//! seen twice. The event loop pushes ([`SteerQueue::push`]) and the agent
//! loop's own thread drains ([`SteerQueue::take`]) at the top of every round —
//! right after the previous round's tool results — so a message typed mid-turn
//! reaches the model **within that turn** instead of waiting for it to finish
//! (codex's steering; `run_agent`'s `pending_inputs` seam).
//!
//! It holds only what crosses the thread boundary. What the user *sees* — the
//! inset `❯ …` rows above the box — is the app's own mirror
//! ([`crate::app::App::steered`], [`crate::agents::AgentRun::queued`]), which
//! the delivery event ([`crate::stream::StreamEvent::Steered`]) turns into a
//! real user message once the model actually has it.
//!
//! The messages a turn *opens* on cross here too ([`SteerQueue::open_with`]):
//! they reach the backend joined into one prompt, and only the start of a
//! message runs a skill (`docs/input/slash-skills.md`).

use std::sync::{Arc, Mutex, Weak};
use std::task::Waker;

use crate::app::QueuedMessage;
use crate::persistent::TurnDeadline;
use crate::stream::CancelToken;
use crate::wake::{Armed, Wakes};

#[derive(Debug, Default)]
struct Pending {
    messages: Vec<QueuedMessage>,
    /// What the turn about to start opens on, a message each.
    opening: Vec<String>,
    /// What keeps its deadline, in persistent mode.
    deadline: Option<TurnDeadline>,
    // Only the running main turn owns its goal slot. An interrupted turn
    // cannot drain a new turn's update, and a finished one retains nothing.
    goal: Weak<GoalSlot>,
}

/// At most one goal edit awaits the next round. It belongs to this
/// particular turn, separate from the user's recallable messages.
#[derive(Debug)]
pub(crate) struct GoalSlot {
    cancel: CancelToken,
    note: Mutex<Option<String>>,
}

impl GoalSlot {
    /// Whether an edit waits for the turn, which is still there to read it.
    fn is_owed(&self) -> bool {
        !self.cancel.is_cancelled() && self.note.lock().is_ok_and(|note| note.is_some())
    }

    pub(crate) fn take(&self) -> Option<String> {
        self.note
            .lock()
            .ok()?
            .take()
            .filter(|_| !self.cancel.is_cancelled())
    }
}

/// A running turn's pending user messages — cloneable, and every clone is the
/// same queue (the [`crate::background::BackgroundRegistry`] shape). The
/// boundary keeps one and hands a clone to each backend build, so a `/model`
/// switch or a `/settings` change re-attaches the queue the loop is already
/// pushing into.
///
/// A poisoned lock (a panicked tool thread) is treated as an empty queue
/// rather than taken as a reason to bring the UI down: a lost mid-turn message
/// is recoverable — it stays in the app's mirror and dispatches as the next
/// turn — where a panic here is not.
#[derive(Clone, Default, Debug)]
pub struct SteerQueue {
    inner: Arc<Mutex<Pending>>,
    /// The wakers of what waits for something to come in
    /// ([`on_input`](SteerQueue::on_input)).
    arrivals: Wakes,
}

impl SteerQueue {
    /// An empty queue.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Bind before spawning the tool thread, so even an immediate edit
    /// reaches it through the queue shared by every backend rebuild.
    pub(crate) fn goal_turn(&self, cancel: &CancelToken) -> Arc<GoalSlot> {
        let slot = Arc::new(GoalSlot {
            cancel: cancel.clone(),
            note: Mutex::new(None),
        });
        if let Ok(mut pending) = self.inner.lock() {
            pending.goal = Arc::downgrade(&slot);
        }
        slot
    }

    /// The running turn's goal slot, while there is a turn with one.
    fn goal_slot(&self) -> Option<Arc<GoalSlot>> {
        self.inner.lock().ok()?.goal.upgrade()
    }

    pub(crate) fn steer_goal(&self, note: Option<String>) {
        if let Some(slot) = self.goal_slot()
            && let Ok(mut pending) = slot.note.lock()
        {
            *pending = note.filter(|_| !slot.cancel.is_cancelled());
        }
        self.arrivals.ring();
    }

    /// Say which messages the turn about to start opens on, a message each.
    /// Its prompt runs a queued batch together, and where each one began is
    /// what decides whether it runs a skill (`docs/input/slash-skills.md`).
    /// Replaces whatever an earlier turn left.
    pub fn open_with(&self, messages: Vec<String>) {
        if let Ok(mut pending) = self.inner.lock() {
            pending.opening = messages;
        }
    }

    /// The messages the turn sending `prompt` opens on, once. Empty unless
    /// they join into that very prompt: a turn nobody typed, or one whose
    /// opening never came, must not take another turn's for its own.
    #[must_use]
    pub fn take_opening(&self, prompt: &str) -> Vec<String> {
        let opening = self
            .inner
            .lock()
            .map(|mut pending| std::mem::take(&mut pending.opening))
            .unwrap_or_default();
        if opening.join("\n") == prompt {
            opening
        } else {
            Vec::new()
        }
    }

    /// Hand the turn about to start what gives it more time as it runs on, if
    /// it works to a deadline (`docs/llm/persistent-mode.md` *The time
    /// budget*). Replaces whatever an earlier turn left.
    pub(crate) fn set_deadline(&self, deadline: Option<TurnDeadline>) {
        if let Ok(mut pending) = self.inner.lock() {
            pending.deadline = deadline;
        }
    }

    /// What the turn that starts was handed, once.
    #[must_use]
    pub(crate) fn take_deadline(&self) -> Option<TurnDeadline> {
        self.inner.lock().ok()?.deadline.take()
    }

    /// Hand one message to the running turn — read at its next round boundary.
    pub fn push(&self, message: impl Into<QueuedMessage>) {
        if let Ok(mut pending) = self.inner.lock() {
            pending.messages.push(message.into());
        }
        self.arrivals.ring();
    }

    /// Drain every pending message, oldest first — what the agent loop calls
    /// once per round. Empty when nothing is waiting, which is the common case
    /// and costs one uncontended lock.
    #[must_use]
    pub fn take(&self) -> Vec<QueuedMessage> {
        self.inner
            .lock()
            .map(|mut pending| std::mem::take(&mut pending.messages))
            .unwrap_or_default()
    }

    /// Take back the **newest** still-undelivered message, for Alt+Up to pull
    /// it into the composer. `None` once the round boundary has taken it — the
    /// model has it, so there is nothing left to edit.
    #[must_use]
    pub fn take_last(&self) -> Option<QueuedMessage> {
        self.inner.lock().ok()?.messages.pop()
    }

    /// A message of the agent's has just reached the user: what waits here they
    /// sent before they could read it ([`QueuedMessage::crossed`]).
    pub(crate) fn cross(&self) {
        if let Ok(mut pending) = self.inner.lock() {
            for sent in &mut pending.messages {
                sent.crossed = true;
            }
        }
    }

    /// Wake `waker` whenever something comes in for the running turn — a
    /// message, an edit of its goal — until the guard drops: what ends a
    /// persistent turn's `sleep` early (`docs/llm/persistent-mode.md`).
    #[must_use = "the waker is disarmed as soon as the guard drops"]
    pub fn on_input(&self, waker: &Waker) -> Armed {
        self.arrivals.arm(waker)
    }

    /// Is anything waiting for the running turn's next round boundary — a
    /// message, or an edit of its goal?
    #[must_use]
    pub fn has_input(&self) -> bool {
        !self.is_empty() || self.goal_slot().is_some_and(|slot| slot.is_owed())
    }

    /// How many messages are waiting.
    #[must_use]
    pub fn len(&self) -> usize {
        self.inner
            .lock()
            .map_or(0, |pending| pending.messages.len())
    }

    /// Is nothing waiting?
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goal_edits_are_latest_only_and_separate_from_user_message_recall() {
        let queue = SteerQueue::new();
        let slot = queue.goal_turn(&CancelToken::new());
        queue.push("follow up");
        queue.steer_goal(Some("old".into()));
        queue.clone().steer_goal(Some("new".into()));
        assert_eq!(queue.take_last(), Some("follow up".into()));
        assert!(queue.is_empty());
        assert!(queue.take().is_empty());
        assert_eq!(slot.take().as_deref(), Some("new"));
        assert_eq!(slot.take(), None);
        queue.steer_goal(Some("withdrawn".into()));
        queue.steer_goal(None);
        assert_eq!(slot.take(), None);
    }

    #[test]
    fn an_abandoned_turn_never_sees_a_later_turns_goal() {
        let queue = SteerQueue::new();
        let token = CancelToken::new();
        let old = queue.goal_turn(&token);
        queue.steer_goal(Some("abandoned".into()));
        token.cancel();
        assert_eq!(old.take(), None);
        let current = queue.goal_turn(&CancelToken::new());
        assert_eq!(current.take(), None);
        queue.steer_goal(Some("new".into()));
        assert_eq!(old.take(), None);
        assert_eq!(current.take().as_deref(), Some("new"));
        let weak = Arc::downgrade(&current);
        drop(current);
        assert!(
            weak.upgrade().is_none(),
            "the queue never owns a finished turn"
        );
    }

    #[test]
    fn a_turn_is_handed_the_messages_it_opens_on_once() {
        // A queued batch goes out as one prompt (docs/input/queue.md), so
        // where each message starts has to travel beside it.
        let queue = SteerQueue::default();
        let handed_to_the_backend = queue.clone();
        queue.open_with(vec!["/commit".into(), "/deploy\nto staging".into()]);
        let prompt = "/commit\n/deploy\nto staging";
        assert_eq!(
            handed_to_the_backend.take_opening(prompt),
            ["/commit", "/deploy\nto staging"]
        );
        assert!(handed_to_the_backend.take_opening(prompt).is_empty());
    }

    #[test]
    fn an_opening_another_turn_left_is_dropped_unread() {
        // A backend that fails to start leaves its opening behind: a later turn
        // the app starts itself must not run what the user typed for that one.
        let queue = SteerQueue::default();
        queue.open_with(vec!["/deploy".into()]);
        assert!(queue.take_opening("").is_empty(), "nobody typed this turn");
        assert!(queue.take_opening("/deploy").is_empty(), "nor is it kept");
        queue.open_with(vec!["/deploy".into()]);
        queue.open_with(vec!["/commit".into()]);
        assert_eq!(queue.take_opening("/commit"), ["/commit"]);
    }

    #[test]
    fn an_opening_is_never_steered_nor_recalled() {
        let queue = SteerQueue::default();
        queue.open_with(vec!["/commit".into()]);
        assert!(queue.is_empty());
        assert_eq!(queue.take_last(), None);
        assert!(queue.take().is_empty());
        assert_eq!(queue.take_opening("/commit"), ["/commit"]);
    }

    /// Whether `bell` was rung since it was last looked at.
    fn rung(bell: &crate::wake::Bell) -> bool {
        bell.wait(Some(std::time::Duration::ZERO))
    }

    #[test]
    fn what_comes_in_for_the_turn_wakes_what_waits_on_it() {
        // A persistent turn's `sleep` ends early for a message, or an edit of
        // the goal it works on (docs/llm/persistent-mode.md).
        let queue = SteerQueue::new();
        let slot = queue.goal_turn(&CancelToken::new());
        let bell = crate::wake::Bell::new();
        let armed = queue.on_input(&bell.waker());
        assert!(!queue.has_input());
        assert!(!rung(&bell), "nothing has come in");

        // The loop's clone pushes; the tool thread's waits.
        queue.clone().push("also check Manila");
        assert!(rung(&bell));
        assert!(queue.has_input());
        assert_eq!(queue.take().len(), 1);
        assert!(!queue.has_input(), "the turn has read it");

        queue.clone().steer_goal(Some("Ship by Friday".into()));
        assert!(rung(&bell));
        assert!(queue.has_input());
        assert!(slot.take().is_some());
        assert!(!queue.has_input());

        drop(armed);
        queue.push("later");
        assert!(!rung(&bell), "a wait that is over hears no more");
    }

    #[test]
    fn a_goal_edit_a_finished_turn_left_is_no_input() {
        let queue = SteerQueue::new();
        let cancel = CancelToken::new();
        let slot = queue.goal_turn(&cancel);
        queue.steer_goal(Some("abandoned".into()));
        cancel.cancel();
        assert!(!queue.has_input(), "an interrupted turn reads no edit");
        drop(slot);
        assert!(!queue.has_input());
    }

    #[test]
    fn a_pushed_message_is_taken_once() {
        let queue = SteerQueue::default();
        queue.push("also check Manila");
        assert_eq!(queue.take(), ["also check Manila".into()]);
        assert!(queue.take().is_empty(), "drained once");
    }

    #[test]
    fn messages_are_taken_in_submission_order() {
        let queue = SteerQueue::default();
        queue.push("first");
        queue.push("second");
        assert_eq!(
            queue.take(),
            ["first".into(), "second".into()],
            "the round boundary reads them oldest first"
        );
    }

    #[test]
    fn a_clone_shares_one_queue() {
        let queue = SteerQueue::default();
        let handed_to_the_backend = queue.clone();
        queue.push("mid-turn note");
        assert_eq!(
            handed_to_the_backend.take(),
            ["mid-turn note".into()],
            "the boundary pushes and the agent thread drains one queue"
        );
    }

    #[test]
    fn take_last_reclaims_only_an_undelivered_message() {
        let queue = SteerQueue::default();
        queue.push("first");
        queue.push("second");
        assert_eq!(
            queue.take_last(),
            Some("second".into()),
            "Alt+Up pulls the newest still-undelivered message back"
        );
        assert_eq!(queue.take(), ["first".into()], "the older one stays");
        assert_eq!(queue.take_last(), None, "nothing left to reclaim");
    }

    #[test]
    fn is_empty_tracks_the_pending_set() {
        let queue = SteerQueue::default();
        assert!(queue.is_empty());
        queue.push("x");
        assert!(!queue.is_empty());
        let _ = queue.take();
        assert!(queue.is_empty());
    }
}
