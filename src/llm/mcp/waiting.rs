//! What a request to an MCP server waits on (`docs/extensions/mcp.md`
//! *Requests beside each other*).
//!
//! A connection carries several requests at once — a tool call, a listing,
//! a subagent's call beside them — so each waits for its own answer
//! ([`Answers`]) and for no longer than its own [`Budget`].
//!
//! A wait sleeps until there is something to see — its answer, the turn
//! cancelled, its time up — so a call that runs for minutes wakes no thread
//! (`docs/performance/idle-cpu.md`).

use std::collections::HashMap;
use std::sync::mpsc;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::stream::CancelToken;
use crate::wake::Bell;

use super::transport::TransportError;

/// What one request may take: its time, and no longer than the turn it
/// belongs to.
pub struct Budget<'a> {
    time: Duration,
    cancel: &'a CancelToken,
    started: Instant,
}

impl<'a> Budget<'a> {
    pub fn new(time: Duration, cancel: &'a CancelToken) -> Self {
        Self {
            time,
            cancel,
            started: Instant::now(),
        }
    }

    /// What is left of it.
    #[must_use]
    pub fn left(&self) -> Duration {
        self.time.saturating_sub(self.started.elapsed())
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
        let _cancelled = self.cancel.wake_on_cancel(&slot.bell.waker());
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
            let left = self.left();
            if left.is_zero() {
                return Err(TransportError::Timeout);
            }
            slot.bell.wait(Some(left));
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

/// What answers one request.
pub type Answer = Result<Value, TransportError>;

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

    /// How many requests have been given an id.
    #[cfg(test)]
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
        Budget::new(time, &CancelToken::new()).wait(slot)?
    }

    // ===== the answers =====

    #[test]
    fn each_request_gets_its_own_answer_in_any_order() {
        let answers = Answers::default();
        let (first, one) = answers.expect();
        let (second, two) = answers.expect();
        assert_eq!((first, second), (1, 2));
        answers.bring(second, Ok(json!("two")));
        answers.bring(first, Ok(json!("one")));
        assert_eq!(wait_for(&one, LONG), Ok(json!("one")));
        assert_eq!(wait_for(&two, LONG), Ok(json!("two")));
    }

    /// A late answer is nobody's, and never the next request's; one that
    /// came too soon waits for its request, and only so many do.
    #[test]
    fn late_answers_are_dropped_and_early_ones_kept() {
        let answers = Answers::default();
        let (id, slot) = answers.expect();
        answers.forget(id);
        answers.bring(id, Ok(json!("late")));
        assert!(matches!(
            wait_for(&slot, LONG),
            Err(TransportError::Failed(_))
        ));
        answers.bring(2, Ok(json!("early")));
        let (id, slot) = answers.expect();
        assert_eq!(id, 2);
        assert_eq!(wait_for(&slot, LONG), Ok(json!("early")));
        for id in 100..200 {
            answers.bring(id, Ok(Value::Null));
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
        answers.bring(first, Ok(json!(1)));
        assert_eq!(wait_for(&one, LONG), Ok(json!(1)));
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
        let thread = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            canceller.cancel();
        });
        let given_up = Budget::new(LONG, &cancel).wait(&slot);
        assert_eq!(given_up, Err(TransportError::Cancelled));
        thread.join().expect("the canceller");
    }

    #[test]
    fn a_pause_needs_room_after_it() {
        let cancel = CancelToken::new();
        let budget = Budget::new(Duration::from_millis(50), &cancel);
        assert_eq!(budget.pause(Duration::from_millis(1)), Ok(true));
        assert_eq!(budget.pause(LONG), Ok(false));
        cancel.cancel();
        assert_eq!(
            Budget::new(LONG, &cancel).pause(Duration::from_millis(1)),
            Err(TransportError::Cancelled)
        );
    }
}
