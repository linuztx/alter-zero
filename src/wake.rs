//! What a thread waiting on something that changes sleeps on — its own
//! [`Bell`] — and the [`Wakes`] a source rings when it changes, so the wait
//! blocks with no timeout and still hears every change
//! (`docs/performance/idle.md`).

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// One waiting thread's own wake flag: [`ring`](Bell::ring) raises it, and
/// [`wait`](Bell::wait) sleeps until it is raised, then lowers it. A ring
/// that comes before the wait is kept, so a waiter that arms its bell, looks
/// at what it waits on, then waits, never sleeps through a change that
/// landed in between. The thread's own park token would do the same, but
/// anything else that thread runs may take it; nothing takes this one.
#[derive(Clone, Default)]
pub struct Bell(Arc<Rung>);

#[derive(Default)]
struct Rung {
    rung: Mutex<bool>,
    woken: Condvar,
}

impl Bell {
    /// A bell nobody has rung.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Wake the thread waiting on this bell or, if it is not waiting yet,
    /// its next wait. Quick, and waits on nothing but the bell itself, so a
    /// source may ring it under its own lock.
    pub fn ring(&self) {
        *self.rung() = true;
        self.0.woken.notify_all();
    }

    /// A wake that rings this bell, for a source that takes a closure
    /// rather than a bell ([`CancelToken::on_cancel`](crate::stream::CancelToken::on_cancel)).
    pub fn ringer(&self) -> impl Fn() + Send + Sync + 'static {
        let bell = self.clone();
        move || bell.ring()
    }

    /// Sleep until the bell rings, at once if it rang since the last wait,
    /// or until `limit` passes (`None`: no limit). Returns whether it rang.
    /// The caller looks again either way: a ring says something changed,
    /// not what.
    pub fn wait(&self, limit: Option<Duration>) -> bool {
        let mut rung = self.rung();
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

    fn rung(&self) -> MutexGuard<'_, bool> {
        self.0.rung.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The bells waiting on one source — a registry, a latch — rung together
/// every time it changes. Cloning shares the list.
#[derive(Clone, Default)]
pub struct Wakes(Arc<Mutex<Armory>>);

#[derive(Default)]
struct Armory {
    next: u64,
    armed: Vec<(u64, Bell)>,
}

impl Wakes {
    /// Ring `bell` at every change from now until the returned guard drops.
    #[must_use = "the bell is disarmed as soon as the guard drops"]
    pub fn arm(&self, bell: &Bell) -> Armed {
        let mut armory = self.armory();
        let id = armory.next;
        armory.next += 1;
        armory.armed.push((id, bell.clone()));
        Armed {
            wakes: self.clone(),
            id,
        }
    }

    /// Something changed: ring every armed bell.
    pub fn ring(&self) {
        for (_, bell) in &self.armory().armed {
            bell.ring();
        }
    }

    fn armory(&self) -> MutexGuard<'_, Armory> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A bell armed on a source ([`Wakes::arm`]); dropping it disarms the bell,
/// so a wait that is over leaves nothing behind on the source.
#[must_use = "the bell is disarmed as soon as the guard drops"]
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
    fn a_source_rings_every_bell_armed_on_it_until_its_guard_drops() {
        let wakes = Wakes::default();
        let (kept, dropped) = (Bell::new(), Bell::new());
        let _kept = wakes.arm(&kept);
        drop(wakes.arm(&dropped));
        wakes.ring();
        assert!(kept.wait(Some(Duration::ZERO)));
        assert!(
            !dropped.wait(Some(Duration::ZERO)),
            "a disarmed bell stays quiet"
        );
        wakes.ring();
        assert!(
            kept.wait(Some(Duration::ZERO)),
            "an armed bell rings at every change, not only the first"
        );
    }
}
