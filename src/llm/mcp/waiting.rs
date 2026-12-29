//! What a request to an MCP server waits on (`docs/extensions/mcp.md`
//! *Requests beside each other*).
//!
//! A connection carries several requests at once — a tool call, a listing,
//! the questions a task is asked after with — so each waits for its own
//! answer ([`Answers`]) and for no longer than its own [`Budget`]. The time
//! the user takes over something the server asked them is theirs, not the
//! server's: a budget stands still while the connection's [`Clock`] is
//! held.
//!
//! A wait sleeps until there is something to see — its answer, the turn
//! cancelled, the clock let go — so a question left on the screen all day
//! wakes no thread (`docs/performance/idle-cpu.md`).

use std::collections::HashMap;
use std::sync::mpsc;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::Waker;
use std::time::{Duration, Instant};

use crate::json_text::JsonText;
use crate::stream::CancelToken;
use crate::wake::{Armed, Bell, Wakes};

use super::transport::TransportError;

/// A connection's clock, which its requests' budgets run on.
#[derive(Clone, Default)]
pub struct Clock(Arc<Hands>);

#[derive(Default)]
struct Hands {
    held: Mutex<HeldTime>,
    /// The waits to wake when the clock stops or goes on: each has to work
    /// out again when its budget is spent.
    wakes: Wakes,
}

#[derive(Default)]
struct HeldTime {
    /// How many are holding it now.
    holders: usize,
    /// Since when, while anyone is.
    since: Option<Instant>,
    /// How long it stood still before that.
    total: Duration,
}

impl HeldTime {
    fn at(&self, now: Instant) -> Duration {
        self.total
            + self
                .since
                .map_or(Duration::ZERO, |since| now.saturating_duration_since(since))
    }
}

impl Clock {
    /// Stop the clock until what this returns is dropped.
    #[must_use = "the clock goes on as soon as the hold drops"]
    pub fn hold(&self) -> Hold {
        self.hold_at(Instant::now());
        Hold(self.clone())
    }

    fn hold_at(&self, now: Instant) {
        {
            let mut held = lock(&self.0.held);
            held.holders += 1;
            held.since.get_or_insert(now);
        }
        self.0.wakes.ring();
    }

    fn release_at(&self, now: Instant) {
        {
            let mut held = lock(&self.0.held);
            held.holders = held.holders.saturating_sub(1);
            if held.holders == 0 {
                held.total = held.at(now);
                held.since = None;
            }
        }
        self.0.wakes.ring();
    }

    /// Does it stand still now?
    #[must_use]
    pub fn is_held(&self) -> bool {
        self.held(Instant::now()).1
    }

    /// How many are holding it now.
    #[must_use]
    pub fn holders(&self) -> usize {
        lock(&self.0.held).holders
    }

    /// How long it has stood still in all, and whether it does now.
    fn held(&self, now: Instant) -> (Duration, bool) {
        let held = lock(&self.0.held);
        (held.at(now), held.since.is_some())
    }
}

/// A stop of a [`Clock`], for as long as this lives.
pub struct Hold(Clock);

impl Drop for Hold {
    fn drop(&mut self) {
        self.0.release_at(Instant::now());
    }
}

/// What one request may take: its time by the connection's clock, and no
/// longer than the turn it belongs to.
pub struct Budget<'a> {
    time: Duration,
    clock: &'a Clock,
    cancel: &'a CancelToken,
    started: Instant,
    /// How long the clock had stood still before.
    held: Duration,
}

impl<'a> Budget<'a> {
    pub fn new(time: Duration, clock: &'a Clock, cancel: &'a CancelToken) -> Self {
        let started = Instant::now();
        Self {
            time,
            clock,
            cancel,
            started,
            held: clock.held(started).0,
        }
    }

    /// What is left of it.
    #[must_use]
    pub fn left(&self) -> Duration {
        self.left_at(Instant::now()).0
    }

    /// When to look at it again if nothing happens before: once it is
    /// spent, and never while its clock stands still.
    #[must_use]
    pub fn runs_out_in(&self) -> Option<Duration> {
        let (left, still) = self.left_at(Instant::now());
        (!still).then_some(left)
    }

    /// Wake `waker` when its clock stops or goes on, until the guard drops.
    #[must_use = "the waker is disarmed as soon as the guard drops"]
    pub fn on_clock(&self, waker: &Waker) -> Armed {
        self.clock.0.wakes.arm(waker)
    }

    fn left_at(&self, now: Instant) -> (Duration, bool) {
        let (held, still) = self.clock.held(now);
        let spent = now
            .saturating_duration_since(self.started)
            .saturating_sub(held.saturating_sub(self.held));
        (self.time.saturating_sub(spent), still)
    }

    /// Has it been given up, by the user or by the clock?
    pub fn check(&self) -> Result<(), TransportError> {
        if self.cancel.is_cancelled() {
            Err(TransportError::Cancelled)
        } else if self.left().is_zero() {
            Err(TransportError::Timeout)
        } else {
            Ok(())
        }
    }

    /// Wait for what `slot` brings.
    pub fn wait<T>(&self, slot: &Slot<T>) -> Result<T, TransportError> {
        let waker = slot.bell.waker();
        let _cancelled = self.cancel.wake_on_cancel(&waker);
        let _clock = self.on_clock(&waker);
        loop {
            if self.cancel.is_cancelled() {
                return Err(TransportError::Cancelled);
            }
            match slot.brought.try_recv() {
                Ok(value) => return Ok(value),
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    return Err(TransportError::Failed(
                        "the server closed the connection".to_string(),
                    ));
                }
            }
            if self.left().is_zero() {
                return Err(TransportError::Timeout);
            }
            slot.bell.wait(self.runs_out_in());
        }
    }

    /// Wait out `pause` before a request goes again. `Ok(false)` when what
    /// is left has no room for the pause and a request after it.
    pub fn pause(&self, pause: Duration) -> Result<bool, TransportError> {
        if self.left() <= pause {
            return Ok(false);
        }
        let bell = Bell::new();
        let _cancelled = self.cancel.wake_on_cancel(&bell.waker());
        bell.wait(Some(pause));
        if self.cancel.is_cancelled() {
            return Err(TransportError::Cancelled);
        }
        Ok(true)
    }
}

/// Where a wait finds what it waits for, sent once through its [`Reply`].
pub struct Slot<T> {
    brought: mpsc::Receiver<T>,
    bell: Bell,
}

/// The way to a [`Slot`]. Dropped unused, it ends the wait: nothing is
/// coming.
pub struct Reply<T> {
    way: Option<mpsc::Sender<T>>,
    bell: Bell,
}

impl<T> Slot<T> {
    /// Wait for what it brings with no budget — the user is being asked —
    /// and no longer than the turn lasts. `None` when nothing is coming.
    pub fn wait(&self, cancel: &CancelToken) -> Result<Option<T>, TransportError> {
        let _cancelled = cancel.wake_on_cancel(&self.bell.waker());
        loop {
            if cancel.is_cancelled() {
                return Err(TransportError::Cancelled);
            }
            match self.brought.try_recv() {
                Ok(value) => return Ok(Some(value)),
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => return Ok(None),
            }
            self.bell.wait(None);
        }
    }
}

/// A slot and the way to it.
#[must_use]
pub fn slot<T>() -> (Reply<T>, Slot<T>) {
    let (way, brought) = mpsc::channel();
    let bell = Bell::new();
    let reply = Reply {
        way: Some(way),
        bell: bell.clone(),
    };
    (reply, Slot { brought, bell })
}

impl<T> Reply<T> {
    pub fn give(mut self, value: T) {
        if let Some(way) = self.way.take() {
            let _ = way.send(value);
        }
    }
}

impl<T> Drop for Reply<T> {
    fn drop(&mut self) {
        // The way first: a wait the bell wakes has to find it gone.
        drop(self.way.take());
        self.bell.ring();
    }
}

/// What answers one request, its result still the text it came as: the
/// thread that reads a server hands it on unread, and whoever asked reads it.
pub type Answer = Result<JsonText, TransportError>;

/// How many answers are kept for requests not made yet. A server that
/// speaks before it is spoken to is a fixture, or broken.
const MAX_EARLY: usize = 8;

/// The requests waiting on a connection that brings every answer down one
/// stream, for the thread that reads it to hand each its own.
#[derive(Default)]
pub struct Answers(Mutex<Table>);

#[derive(Default)]
struct Table {
    /// The last id given out.
    last: u64,
    waiting: HashMap<u64, Reply<Answer>>,
    early: HashMap<u64, Answer>,
    /// The stream has ended, and no more answers are coming.
    closed: bool,
}

impl Answers {
    /// The next request's id, and where its answer will be.
    #[must_use]
    pub fn expect(&self) -> (u64, Slot<Answer>) {
        let (reply, slot) = slot();
        let mut table = lock(&self.0);
        table.last += 1;
        let id = table.last;
        match table.early.remove(&id) {
            Some(answer) => reply.give(answer),
            None if table.closed => drop(reply),
            None => {
                table.waiting.insert(id, reply);
            }
        }
        (id, slot)
    }

    /// An id for a request whose answer nobody waits for.
    #[must_use]
    pub fn unanswered(&self) -> u64 {
        let mut table = lock(&self.0);
        table.last += 1;
        table.last
    }

    /// How many requests have been given an id: what a test with a scripted
    /// `sh` server waits on.
    #[cfg(all(test, unix))]
    pub fn sent(&self) -> u64 {
        lock(&self.0).last
    }

    /// Stop waiting for `id`: an answer that still comes is dropped.
    pub fn forget(&self, id: u64) {
        lock(&self.0).waiting.remove(&id);
    }

    /// Hand `answer` to the request it is for.
    pub fn bring(&self, id: u64, answer: Answer) {
        let mut table = lock(&self.0);
        if let Some(reply) = table.waiting.remove(&id) {
            drop(table);
            reply.give(answer);
        } else if id > table.last && table.early.len() < MAX_EARLY {
            table.early.insert(id, answer);
        }
    }

    /// An error the server tied to no request. It is about the one that
    /// waits, when only one does; between several there is no telling, and
    /// failing the wrong one would be worse than letting its budget run out.
    pub fn blame(&self, error: TransportError) {
        let mut table = lock(&self.0);
        if table.waiting.len() != 1 {
            return;
        }
        let Some(id) = table.waiting.keys().next().copied() else {
            return;
        };
        let reply = table.waiting.remove(&id);
        drop(table);
        if let Some(reply) = reply {
            reply.give(Err(error));
        }
    }

    /// The stream has ended: end every wait, and each one after.
    pub fn close(&self) {
        let mut table = lock(&self.0);
        table.closed = true;
        let waiting = std::mem::take(&mut table.waiting);
        drop(table);
        drop(waiting);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const LONG: Duration = Duration::from_secs(60);

    fn wait_for(slot: &Slot<Answer>, time: Duration) -> Answer {
        Budget::new(time, &Clock::default(), &CancelToken::new()).wait(slot)?
    }

    // ===== the answers =====

    /// A wait looks at its budget again when it is spent, and not at all
    /// while the clock stands still: a question can be up all day.
    #[test]
    fn a_budget_runs_out_only_while_its_clock_goes() {
        let (clock, cancel) = (Clock::default(), CancelToken::new());
        let budget = Budget::new(Duration::from_secs(60), &clock, &cancel);
        assert!(
            budget
                .runs_out_in()
                .is_some_and(|left| left <= Duration::from_secs(60))
        );
        let hold = clock.hold();
        assert!(clock.is_held());
        assert_eq!(budget.runs_out_in(), None);
        drop(hold);
        assert!(!clock.is_held());
        assert!(budget.runs_out_in().is_some());
    }

    #[test]
    fn each_request_gets_its_own_answer_in_any_order() {
        let answers = Answers::default();
        let (first, one) = answers.expect();
        let (second, two) = answers.expect();
        assert_eq!((first, second), (1, 2));
        answers.bring(second, Ok(json!("two").into()));
        answers.bring(first, Ok(json!("one").into()));
        assert_eq!(wait_for(&one, LONG), Ok(json!("one").into()));
        assert_eq!(wait_for(&two, LONG), Ok(json!("two").into()));
    }

    /// A late answer is nobody's, and never the next request's; one that
    /// came too soon waits for its request, and only so many do.
    #[test]
    fn late_answers_are_dropped_and_early_ones_kept() {
        let answers = Answers::default();
        let (id, slot) = answers.expect();
        answers.forget(id);
        answers.bring(id, Ok(json!("late").into()));
        assert!(matches!(
            wait_for(&slot, LONG),
            Err(TransportError::Failed(_))
        ));
        answers.bring(2, Ok(json!("early").into()));
        let (id, slot) = answers.expect();
        assert_eq!(id, 2);
        assert_eq!(wait_for(&slot, LONG), Ok(json!("early").into()));
        for id in 100..200 {
            answers.bring(id, Ok(json!(null).into()));
        }
        assert_eq!(lock(&answers.0).early.len(), MAX_EARLY);
    }

    #[test]
    fn an_error_with_no_id_is_the_only_waiting_requests() {
        let error = || TransportError::Failed("parse error".to_string());
        let answers = Answers::default();
        answers.blame(error());
        let (_, alone) = answers.expect();
        answers.blame(error());
        assert_eq!(wait_for(&alone, LONG), Err(error()));
        let (first, one) = answers.expect();
        let (_, two) = answers.expect();
        answers.blame(error());
        assert_eq!(
            wait_for(&two, Duration::from_millis(5)),
            Err(TransportError::Timeout)
        );
        answers.bring(first, Ok(json!(1).into()));
        assert_eq!(wait_for(&one, LONG), Ok(json!(1).into()));
    }

    #[test]
    fn a_stream_that_ended_ends_every_wait() {
        let answers = Answers::default();
        let (_, before) = answers.expect();
        answers.close();
        let (_, after) = answers.expect();
        for slot in [before, after] {
            let error = wait_for(&slot, LONG).expect_err("nothing is coming");
            assert!(error.to_string().contains("closed the connection"));
        }
    }

    // ===== the wait =====

    /// Woken by the cancel itself rather than looking for it: the wait has
    /// a minute to go, and no reason of its own to wake.
    #[test]
    fn a_cancelled_turn_ends_the_wait() {
        let cancel = CancelToken::new();
        let (_reply, slot) = slot::<()>();
        let canceller = cancel.clone();
        let clock = Clock::default();
        let _still = clock.hold();
        let thread = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            canceller.cancel();
        });
        let given_up = Budget::new(LONG, &clock, &cancel).wait(&slot);
        assert_eq!(given_up, Err(TransportError::Cancelled));
        thread.join().expect("the canceller");
    }

    #[test]
    fn a_pause_needs_room_after_it() {
        let (clock, cancel) = (Clock::default(), CancelToken::new());
        let budget = Budget::new(LONG, &clock, &cancel);
        assert_eq!(budget.pause(Duration::from_millis(1)), Ok(true));
        assert_eq!(budget.pause(LONG), Ok(false));
        cancel.cancel();
        assert_eq!(
            Budget::new(LONG, &clock, &cancel).pause(Duration::from_millis(1)),
            Err(TransportError::Cancelled)
        );
    }

    /// The wait for the user, which has no budget: it ends with what they
    /// say, with nothing if nobody can say anything any more, or with the
    /// turn.
    #[test]
    fn a_wait_for_the_user_ends_with_their_word_or_the_turn() {
        let cancel = CancelToken::new();
        let (reply, answered) = slot();
        let thread = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            reply.give(7);
        });
        assert_eq!(answered.wait(&cancel), Ok(Some(7)));
        thread.join().expect("the answer");

        let (reply, left_alone) = slot::<()>();
        drop(reply);
        assert_eq!(left_alone.wait(&cancel), Ok(None));

        let (_reply, open) = slot::<()>();
        let canceller = cancel.clone();
        let thread = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            canceller.cancel();
        });
        assert_eq!(open.wait(&cancel), Err(TransportError::Cancelled));
        thread.join().expect("the canceller");
    }

    // ===== the clock =====

    /// Time by a clock that is told what time it is.
    #[test]
    fn a_budget_stands_still_while_the_user_is_asked() {
        let (clock, cancel) = (Clock::default(), CancelToken::new());
        let budget = Budget::new(Duration::from_secs(10), &clock, &cancel);
        let at = |seconds| budget.started + Duration::from_secs(seconds);
        let left = |seconds| budget.left_at(at(seconds)).0.as_secs();
        assert_eq!(left(4), 6);
        clock.hold_at(at(4));
        assert_eq!(left(100), 6);
        // Two questions at once: it goes on once both are answered.
        clock.hold_at(at(100));
        clock.release_at(at(200));
        assert_eq!(left(300), 6);
        clock.release_at(at(300));
        assert_eq!(left(303), 3);
        assert_eq!(left(400), 0);
    }

    /// What was held before a request began is no time of its own.
    #[test]
    fn a_budget_begins_with_all_its_time() {
        let (clock, cancel) = (Clock::default(), CancelToken::new());
        let now = Instant::now();
        clock.hold_at(now - Duration::from_secs(30));
        clock.release_at(now - Duration::from_secs(10));
        let budget = Budget::new(Duration::from_secs(10), &clock, &cancel);
        let later = budget.started + Duration::from_secs(4);
        assert_eq!(budget.left_at(later).0, Duration::from_secs(6));
    }

    /// The wait itself: far past its time while the clock stands still, and
    /// over soon after it goes on.
    #[test]
    fn a_wait_outlasts_its_time_while_the_clock_is_held() {
        let (clock, cancel) = (Clock::default(), CancelToken::new());
        let hold = clock.hold();
        let (reply, slot) = slot();
        let thread = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(60));
            reply.give(7);
        });
        let budget = Budget::new(Duration::from_millis(5), &clock, &cancel);
        assert_eq!(budget.wait(&slot), Ok(7));
        thread.join().expect("the answer");
        drop(hold);
        let (_reply, never) = super::slot::<()>();
        assert_eq!(budget.wait(&never), Err(TransportError::Timeout));
    }
}
