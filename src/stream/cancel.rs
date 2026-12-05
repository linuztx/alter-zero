//! The cancellation flag shared between the event loop and a running backend
//! (`docs/input/interrupt.md`), and the wakeup it sends whatever sleeps on it
//! (`docs/performance/idle-cpu.md`).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::task::Waker;

/// A cheap, cloneable cancellation flag shared between the event loop and a
/// running [`ReplySource`](super::ReplySource). The loop calls
/// [`CancelToken::cancel`] (e.g. on quit); a well-behaved backend polls
/// [`CancelToken::is_cancelled`] between chunks and stops promptly. A thread
/// that blocks for longer — on a question to the user, which can wait all
/// day — asks to be woken instead ([`CancelToken::wake_on_cancel`]), and
/// sleeps until it is.
#[derive(Debug, Clone, Default)]
pub struct CancelToken(Arc<Flag>);

#[derive(Debug, Default)]
struct Flag {
    cancelled: AtomicBool,
    /// What [`CancelToken::cancel`] wakes, once: each a thing a thread
    /// blocks in on the token's behalf ([`CancelToken::wake_on_cancel`]).
    wakers: Mutex<Vec<Waker>>,
}

impl CancelToken {
    /// A fresh, uncancelled token.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Request cancellation. Idempotent; observed by every clone, and wakes
    /// what waits on the token ([`wake_on_cancel`](Self::wake_on_cancel)).
    pub fn cancel(&self) {
        self.0.cancelled.store(true, Ordering::Relaxed);
        // Taken under the lock a registration checks the flag under: a
        // waker is either taken here or sees the flag and wakes itself.
        let wakers = std::mem::take(&mut *self.wakers());
        for waker in wakers {
            waker.wake();
        }
    }

    /// Has cancellation been requested?
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.0.cancelled.load(Ordering::Relaxed)
    }

    /// Wake `waker` when the token is cancelled — at once, if it already is.
    /// What lets a thread block on something else with no timeout, a gate's
    /// condvar, and still give up the moment its run is stopped, instead of
    /// waking every few milliseconds to look (`docs/performance/idle-cpu.md`).
    /// The token keeps one waker per thing woken: one that would wake the
    /// same thing as a waker it holds ([`Waker::will_wake`]) adds nothing.
    pub fn wake_on_cancel(&self, waker: &Waker) {
        {
            let mut wakers = self.wakers();
            if !self.is_cancelled() {
                if !wakers.iter().any(|held| held.will_wake(waker)) {
                    wakers.push(waker.clone());
                }
                return;
            }
        }
        waker.wake_by_ref();
    }

    fn wakers(&self) -> std::sync::MutexGuard<'_, Vec<Waker>> {
        self.0.wakers.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Two tokens are equal when they are the **same flag** — clones of one
/// another — never merely two flags in the same state: what a token means is
/// which run it stops.
impl PartialEq for CancelToken {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for CancelToken {}
