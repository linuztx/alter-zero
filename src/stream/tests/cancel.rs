//! [`CancelToken`] — the shared stop flag (`docs/input/interrupt.md`).

use super::*;

#[test]
fn cancel_token_starts_uncancelled_and_latches() {
    let token = CancelToken::new();
    assert!(!token.is_cancelled());
    token.cancel();
    assert!(token.is_cancelled());
}

#[test]
fn cancel_token_clone_shares_the_same_flag() {
    let token = CancelToken::new();
    let clone = token.clone();
    token.cancel();
    assert!(clone.is_cancelled(), "a clone observes the cancellation");
}

/// A wake that counts itself: what a thread blocked on a token's behalf
/// asks the token to run ([`CancelToken::wake_on_cancel`]).
struct Count(std::sync::atomic::AtomicUsize);

impl std::task::Wake for Count {
    fn wake(self: std::sync::Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &std::sync::Arc<Self>) {
        self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
}

fn counter() -> (std::sync::Arc<Count>, std::task::Waker) {
    let count = std::sync::Arc::new(Count(std::sync::atomic::AtomicUsize::new(0)));
    (std::sync::Arc::clone(&count), std::task::Waker::from(count))
}

fn wakes(count: &Count) -> usize {
    count.0.load(std::sync::atomic::Ordering::Relaxed)
}

#[test]
fn cancelling_wakes_what_waits_on_the_token_once() {
    let token = CancelToken::new();
    let (count, waker) = counter();
    token.wake_on_cancel(&waker);
    // The same waiter asking again, as each wait on one gate does.
    token.wake_on_cancel(&waker.clone());
    assert_eq!(wakes(&count), 0, "nothing until the cancel");

    token.clone().cancel();
    assert_eq!(wakes(&count), 1, "a clone's cancel wakes it, once");
    token.cancel();
    assert_eq!(wakes(&count), 1, "a second cancel has nothing left to wake");
}

#[test]
fn a_wake_asked_of_a_cancelled_token_comes_at_once() {
    let token = CancelToken::new();
    token.cancel();
    let (count, waker) = counter();
    token.wake_on_cancel(&waker);
    assert_eq!(wakes(&count), 1);
}
