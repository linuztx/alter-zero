//! The cancellation flag shared between the event loop and a running backend
//! (`docs/input/interrupt.md`).

use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// A cheap, cloneable cancellation flag shared between the event loop and a
/// running [`ReplySource`](super::ReplySource). The loop calls
/// [`CancelToken::cancel`] (e.g. on quit); a well-behaved backend polls
/// [`CancelToken::is_cancelled`] between chunks and stops promptly.
///
/// A thread that would rather **sleep** than poll — the permission and
/// question gates, parked for as long as a prompt waits on the user — arms a
/// wake with [`CancelToken::on_cancel`] and is woken by the cancel itself,
/// whoever calls it (`docs/performance/idle.md`).
#[derive(Clone, Default)]
pub struct CancelToken(Arc<Flag>);

/// What every clone of a token shares: the flag, and the wakes armed on it.
#[derive(Default)]
struct Flag {
    cancelled: AtomicBool,
    wakes: Mutex<Wakes>,
}

/// The wakes [`CancelToken::cancel`] runs, each under the id its
/// [`OnCancel`] guard takes back.
#[derive(Default)]
struct Wakes {
    next: u64,
    armed: Vec<(u64, Wake)>,
}

type Wake = Box<dyn Fn() + Send + Sync>;

impl CancelToken {
    /// A fresh, uncancelled token.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Request cancellation. Idempotent; observed by every clone. Runs every
    /// wake armed on the token ([`on_cancel`](Self::on_cancel)), once, on
    /// the calling thread, after the flag is set and with no lock held.
    pub fn cancel(&self) {
        self.0.cancelled.store(true, Ordering::Relaxed);
        let armed = std::mem::take(&mut self.wakes().armed);
        for (_, wake) in armed {
            wake();
        }
    }

    /// Has cancellation been requested?
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.0.cancelled.load(Ordering::Relaxed)
    }

    /// Arm `wake` to run when the token is cancelled — at once, here, if it
    /// already is — until the returned guard drops. What lets a thread block
    /// with no timeout and still hear a cancel that knows nothing of it: the
    /// wake nudges whatever it sleeps on, and the woken thread reads
    /// [`is_cancelled`](Self::is_cancelled). It runs on the cancelling
    /// thread, so it must be quick and must not wait on that thread.
    #[must_use = "the wake is disarmed as soon as the guard drops"]
    pub fn on_cancel(&self, wake: impl Fn() + Send + Sync + 'static) -> OnCancel {
        let mut wakes = self.wakes();
        // Read under the same lock `cancel` takes the wakes with: either it
        // has not taken them yet, and will run this one, or the flag it set
        // first is already visible here.
        if self.is_cancelled() {
            drop(wakes);
            wake();
            return OnCancel {
                token: self.clone(),
                id: None,
            };
        }
        let id = wakes.next;
        wakes.next += 1;
        wakes.armed.push((id, Box::new(wake)));
        OnCancel {
            token: self.clone(),
            id: Some(id),
        }
    }

    fn wakes(&self) -> MutexGuard<'_, Wakes> {
        self.0.wakes.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl fmt::Debug for CancelToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("CancelToken")
            .field(&self.is_cancelled())
            .finish()
    }
}

/// A wake armed on a [`CancelToken`] ([`CancelToken::on_cancel`]); dropping
/// it disarms the wake, so a wait that ended for another reason leaves
/// nothing behind on the token.
#[must_use = "the wake is disarmed as soon as the guard drops"]
pub struct OnCancel {
    token: CancelToken,
    id: Option<u64>,
}

impl Drop for OnCancel {
    fn drop(&mut self) {
        if let Some(id) = self.id {
            self.token.wakes().armed.retain(|(armed, _)| *armed != id);
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    fn counter() -> (Arc<AtomicUsize>, impl Fn() + Send + Sync + 'static) {
        let count = Arc::new(AtomicUsize::new(0));
        let hits = Arc::clone(&count);
        (count, move || {
            hits.fetch_add(1, Ordering::SeqCst);
        })
    }

    #[test]
    fn a_cancel_wakes_what_waits_on_the_token() {
        // What lets a thread park with no timeout and still hear a cancel
        // that knows nothing of it — the permission and question gates
        // (docs/performance/idle.md). Every clone is the same token.
        let token = CancelToken::new();
        let (woken, wake) = counter();
        let _armed = token.on_cancel(wake);
        assert_eq!(woken.load(Ordering::SeqCst), 0, "not before the cancel");
        token.clone().cancel();
        assert_eq!(woken.load(Ordering::SeqCst), 1);
        token.cancel();
        assert_eq!(
            woken.load(Ordering::SeqCst),
            1,
            "once, however often it trips"
        );
    }

    #[test]
    fn a_token_already_cancelled_wakes_at_once() {
        // A wait that arms after the cancel must not park for a wake that
        // already happened.
        let token = CancelToken::new();
        token.cancel();
        let (woken, wake) = counter();
        let _armed = token.on_cancel(wake);
        assert_eq!(woken.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_disarmed_wake_never_runs() {
        // The wait is over (its decision came): dropping the guard takes the
        // wake back, so a later cancel neither runs it nor keeps it alive.
        let token = CancelToken::new();
        let (woken, wake) = counter();
        drop(token.on_cancel(wake));
        let (kept, keep) = counter();
        let _armed = token.on_cancel(keep);
        token.cancel();
        assert_eq!(woken.load(Ordering::SeqCst), 0);
        assert_eq!(
            kept.load(Ordering::SeqCst),
            1,
            "the other wait still hears it"
        );
        assert_eq!(Arc::strong_count(&woken), 1, "the dropped wake was freed");
    }

    #[test]
    fn a_cancel_from_another_thread_wakes_the_waiter() {
        let token = CancelToken::new();
        let (tx, rx) = std::sync::mpsc::channel();
        let _armed = token.on_cancel(move || {
            let _ = tx.send(());
        });
        let canceller = token.clone();
        std::thread::spawn(move || canceller.cancel());
        assert!(
            rx.recv_timeout(std::time::Duration::from_secs(10)).is_ok(),
            "the wake ran on the cancelling thread"
        );
    }
}
