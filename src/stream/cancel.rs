//! The cancellation flag shared between the event loop and a running backend
//! (`docs/input/interrupt.md`), and the wakeup it sends whatever sleeps on it
//! (`docs/performance/idle-cpu.md`).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::Waker;

use crate::wake::{Armed, Wakes};

/// A cheap, cloneable cancellation flag shared between the event loop and a
/// running [`ReplySource`](super::ReplySource). The loop calls
/// [`CancelToken::cancel`] (e.g. on quit); a well-behaved backend polls
/// [`CancelToken::is_cancelled`] between chunks and stops promptly. A thread
/// that blocks for longer — on a question to the user, which can wait all
/// day, or on its agents — asks to be woken instead
/// ([`CancelToken::wake_on_cancel`]), and sleeps until it is.
#[derive(Debug, Clone, Default)]
pub struct CancelToken(Arc<Flag>);

#[derive(Debug, Default)]
struct Flag {
    cancelled: AtomicBool,
    /// What [`CancelToken::cancel`] wakes: each a thing a thread blocks in
    /// on the token's behalf, for as long as it does
    /// ([`CancelToken::wake_on_cancel`]).
    wakes: Wakes,
}

impl CancelToken {
    /// A fresh, uncancelled token.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Request cancellation. Idempotent; observed by every clone. The call
    /// that trips the token wakes what waits on it
    /// ([`wake_on_cancel`](Self::wake_on_cancel)).
    pub fn cancel(&self) {
        if !self.0.cancelled.swap(true, Ordering::Relaxed) {
            self.0.wakes.ring();
        }
    }

    /// Has cancellation been requested?
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.0.cancelled.load(Ordering::Relaxed)
    }

    /// Wake `waker` when the token is cancelled — at once, if it already is
    /// — for as long as the returned guard lives. What lets a thread block
    /// on something else with no timeout, a gate's condvar or a
    /// [`Bell`](crate::wake::Bell) of its own, and still give up the moment
    /// its run is stopped, instead of waking every few milliseconds to look
    /// (`docs/performance/idle-cpu.md`). The wait holds the guard for as
    /// long as it waits, so one that is over leaves nothing on the token.
    #[must_use = "the waker is disarmed as soon as the guard drops"]
    pub fn wake_on_cancel(&self, waker: &Waker) -> Armed {
        let armed = self.0.wakes.arm(waker);
        // Armed first, then the look: a cancel that trips the token after
        // the arm wakes it with the rest, and one that tripped it before is
        // seen here — the lock the arm and the cancel's wake both take
        // orders the two.
        if self.is_cancelled() {
            waker.wake_by_ref();
        }
        armed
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
