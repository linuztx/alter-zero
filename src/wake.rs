//! What a thread waiting on something that changes sleeps on — its own
//! [`Bell`] — and the [`Wakes`] a source wakes every time it changes, so the
//! wait blocks with no timeout and still hears every change
//! (`docs/performance/idle-cpu.md`).

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::task::{Wake, Waker};
use std::time::Duration;

/// One waiting thread's own wake flag: [`ring`](Bell::ring) raises it, and
/// [`wait`](Bell::wait) sleeps until it is raised, then lowers it. A ring
/// that comes before the wait is kept, so a waiter that arms its bell, looks
/// at what it waits on, then waits, never sleeps through a change that
/// landed in between. The thread's own park token would do the same, but
/// anything else the thread runs may take it; nothing takes this one.
#[derive(Clone, Debug, Default)]
pub struct Bell(Arc<Rung>);

#[derive(Debug, Default)]
struct Rung {
    rung: Mutex<bool>,
    woken: Condvar,
}

impl Rung {
    fn ring(&self) {
        *self.rung.lock().unwrap_or_else(PoisonError::into_inner) = true;
        self.woken.notify_all();
    }
}

/// A bell's waker rings it: what a source wakes ([`Wakes::arm`], a cancel
/// token's `wake_on_cancel`) is the bell itself.
impl Wake for Rung {
    fn wake(self: Arc<Self>) {
        self.ring();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.ring();
    }
}

impl Bell {
    /// A bell nobody has rung.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Wake the thread waiting on this bell or, if it is not waiting yet,
    /// its next wait. Quick, and waits on nothing but the bell itself.
    pub fn ring(&self) {
        self.0.ring();
    }

    /// A waker that rings this bell, for the sources the wait arms on.
    #[must_use]
    pub fn waker(&self) -> Waker {
        Waker::from(Arc::clone(&self.0))
    }

    /// Sleep until the bell rings — at once if it rang since the last wait —
    /// or until `limit` passes (`None`: no limit). Returns whether it rang.
    /// The caller looks again either way: a ring says something changed,
    /// not what.
    pub fn wait(&self, limit: Option<Duration>) -> bool {
        let mut rung = self.0.rung.lock().unwrap_or_else(PoisonError::into_inner);
        match limit {
            None => {
                while !*rung {
                    rung = self
                        .0
                        .woken
                        .wait(rung)
                        .unwrap_or_else(PoisonError::into_inner);
                }
            }
            Some(limit) => {
                rung = self
                    .0
                    .woken
                    .wait_timeout_while(rung, limit, |rung| !*rung)
                    .unwrap_or_else(PoisonError::into_inner)
                    .0;
            }
        }
        std::mem::take(&mut *rung)
    }
}

/// The wakers armed on one source — the agent registry, the Ctrl+B latch, a
/// cancel token — woken together every time it changes. Cloning shares the
/// list.
#[derive(Clone, Debug, Default)]
pub struct Wakes(Arc<Mutex<Armory>>);

#[derive(Debug, Default)]
struct Armory {
    next: u64,
    armed: Vec<(u64, Waker)>,
}

impl Wakes {
    /// Wake `waker` at every change from now until the returned guard drops.
    #[must_use = "the waker is disarmed as soon as the guard drops"]
    pub fn arm(&self, waker: &Waker) -> Armed {
        let mut armory = self.armory();
        let id = armory.next;
        armory.next += 1;
        armory.armed.push((id, waker.clone()));
        Armed {
            wakes: self.clone(),
            id,
        }
    }

    /// Something changed: wake every armed waker. They are woken with the
    /// list unlocked — a waker runs code of its own (a gate's takes the
    /// gate's lock), and one woken under this lock would deadlock with a
    /// waiter that arms or disarms here while it holds what the waker takes.
    pub fn ring(&self) {
        let armed: Vec<Waker> = self
            .armory()
            .armed
            .iter()
            .map(|(_, waker)| waker.clone())
            .collect();
        for waker in armed {
            waker.wake();
        }
    }

    fn armory(&self) -> MutexGuard<'_, Armory> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A waker armed on a source ([`Wakes::arm`]); dropping it disarms the
/// waker, so a wait that is over leaves nothing behind on the source.
#[must_use = "the waker is disarmed as soon as the guard drops"]
#[derive(Debug)]
pub struct Armed {
    wakes: Wakes,
    id: u64,
}

impl Drop for Armed {
    fn drop(&mut self) {
        let id = self.id;
        self.wakes.armory().armed.retain(|(armed, _)| *armed != id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::task::{Wake, Waker};
    use std::time::Duration;

    #[test]
    fn a_ring_before_the_wait_is_kept_for_it() {
        // A waiter arms its bell, looks at what it waits on, then waits: a
        // change that lands between the look and the wait must not be lost.
        let bell = Bell::new();
        bell.ring();
        assert!(bell.wait(None), "the wait returns at once");
        assert!(
            !bell.wait(Some(Duration::ZERO)),
            "and the wait lowered the bell"
        );
    }

    #[test]
    fn a_ring_from_another_thread_wakes_the_waiter() {
        let bell = Bell::new();
        let (tx, rx) = std::sync::mpsc::channel();
        {
            let bell = bell.clone();
            std::thread::spawn(move || {
                let _ = tx.send(bell.wait(None));
            });
        }
        bell.ring();
        assert_eq!(rx.recv_timeout(Duration::from_secs(10)), Ok(true));
    }

    #[test]
    fn a_wait_with_a_limit_gives_up_unrung() {
        assert!(!Bell::new().wait(Some(Duration::from_millis(1))));
    }

    #[test]
    fn a_bells_waker_rings_it() {
        // What a source wakes — a registry's `Wakes`, a cancel token — is
        // the bell itself.
        let bell = Bell::new();
        bell.waker().wake_by_ref();
        assert!(bell.wait(Some(Duration::ZERO)));
        bell.waker().wake();
        assert!(bell.wait(Some(Duration::ZERO)), "by value as by reference");
    }

    /// A waker that counts its wakes.
    struct Count(AtomicUsize);

    impl Wake for Count {
        fn wake(self: Arc<Self>) {
            self.wake_by_ref();
        }

        fn wake_by_ref(self: &Arc<Self>) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn counter() -> (Arc<Count>, Waker) {
        let count = Arc::new(Count(AtomicUsize::new(0)));
        (Arc::clone(&count), Waker::from(count))
    }

    fn wakes(count: &Count) -> usize {
        count.0.load(Ordering::Relaxed)
    }

    #[test]
    fn a_source_wakes_every_waker_armed_on_it_until_its_guard_drops() {
        let source = Wakes::default();
        let (kept, kept_waker) = counter();
        let (dropped, dropped_waker) = counter();
        let _kept = source.arm(&kept_waker);
        drop(source.arm(&dropped_waker));
        source.ring();
        assert_eq!(wakes(&kept), 1);
        assert_eq!(wakes(&dropped), 0, "a disarmed waker stays quiet");
        assert_eq!(
            Arc::strong_count(&dropped),
            2,
            "and the source let go of it"
        );
        source.ring();
        assert_eq!(
            wakes(&kept),
            2,
            "an armed waker is woken at every change, not only the first"
        );
    }

    /// A waker that touches its source from inside the wake, as a woken
    /// waiter that disarms or re-arms does.
    struct Rearm {
        source: Wakes,
        woke: AtomicUsize,
    }

    impl Wake for Rearm {
        fn wake(self: Arc<Self>) {
            self.wake_by_ref();
        }

        fn wake_by_ref(self: &Arc<Self>) {
            drop(self.source.arm(Waker::noop()));
            self.woke.fetch_add(1, Ordering::Relaxed);
        }
    }

    #[test]
    fn a_source_wakes_with_its_list_unlocked() {
        // A waker runs code of its own — a gate's takes the gate's lock — so
        // waking under the source's lock would deadlock any waiter that arms
        // or disarms while it holds what the waker takes.
        let source = Wakes::default();
        let rearm = Arc::new(Rearm {
            source: source.clone(),
            woke: AtomicUsize::new(0),
        });
        let _armed = source.arm(&Waker::from(Arc::clone(&rearm)));
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            source.ring();
            let _ = tx.send(());
        });
        assert!(
            rx.recv_timeout(Duration::from_secs(10)).is_ok(),
            "the ring came back: nothing was woken under the source's lock"
        );
        assert_eq!(rearm.woke.load(Ordering::Relaxed), 1);
    }
}
