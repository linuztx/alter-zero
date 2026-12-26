//! Ends a CI run whose tests hang, and says where
//! (`docs/tools/tty-detach.md` *Testing*).
//!
//! A test of real processes can wait for good: on one the system does not let
//! end, or on output nothing closes. `cargo test` then waits with it, without
//! a word. At a desk that is seen and stopped; a CI job runs on for hours, its
//! log out of reach until it is over, and on a machine that gives in first
//! there never is one. So a test that starts a process is watched from there
//! on, and once one has run for [`LIMIT`] the run ends, saying which were under
//! way, what else still ran, and on a Mac what each thread was waiting in.

use std::io::Write as _;
use std::process::Command;
use std::sync::{Mutex, MutexGuard, Once, PoisonError};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

/// How long a test may run once it has started its last process: three times
/// what the slowest takes on the slowest machine, CI's Mac.
const LIMIT: Duration = Duration::from_secs(180);

/// How long the look at what still runs may take, the machine being what may
/// be stuck.
const LOOK: Duration = Duration::from_secs(60);

/// A test that has started a process and has not ended.
struct UnderWay {
    thread: ThreadId,
    test: String,
    since: Instant,
}

fn under_way() -> MutexGuard<'static, Vec<UnderWay>> {
    static UNDER_WAY: Mutex<Vec<UnderWay>> = Mutex::new(Vec::new());
    UNDER_WAY.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Goes with the thread of a test, and takes the test off the list.
struct Ended(ThreadId);

impl Drop for Ended {
    fn drop(&mut self) {
        under_way().retain(|it| it.thread != self.0);
    }
}

thread_local! {
    static ENDED: Ended = Ended(std::thread::current().id());
}

/// Watch the test this thread runs, from now on.
pub(super) fn watch() {
    static WATCHING: Once = Once::new();
    let thread = std::thread::current();
    // The harness gives each test a thread named after it, by its path. Told to
    // run one at a time it runs them all on the main thread, where none is seen
    // to end; and a thread a test starts is no test.
    let Some(test) = thread.name().filter(|name| name.contains("::")) else {
        return;
    };
    ENDED.with(|_| {});
    let mut tests = under_way();
    tests.retain(|it| it.thread != thread.id());
    tests.push(UnderWay {
        thread: thread.id(),
        test: test.to_owned(),
        since: Instant::now(),
    });
    drop(tests);
    WATCHING.call_once(|| {
        if std::env::var_os("CI").is_some() {
            std::thread::spawn(|| {
                loop {
                    std::thread::sleep(Duration::from_secs(5));
                    let report = report(&under_way(), Instant::now());
                    if let Some(report) = report {
                        end_run(&report);
                    }
                }
            });
        }
    });
}

/// What to say of `tests` once one of them has run for [`LIMIT`] by `now`.
fn report(tests: &[UnderWay], now: Instant) -> Option<String> {
    let ran = |it: &UnderWay| now.duration_since(it.since);
    tests.iter().find(|it| ran(it) >= LIMIT)?;
    let mut report = "a test hangs, so this run ends here. Under way:".to_owned();
    for it in tests {
        report += &format!("\n  {} s  {}", ran(it).as_secs(), it.test);
    }
    Some(report)
}

/// Print `report`, look at what still runs, and end the run.
fn end_run(report: &str) {
    // Straight to stderr: the harness holds back what a test prints.
    let _ = writeln!(std::io::stderr(), "\n{report}\n");
    // On a thread of its own, since starting a process may be what hangs.
    let (looking, looked) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || {
        let columns = "pid,ppid,pgid,tty,stat,wchan,rss,time,etime,command";
        let _ = Command::new("ps")
            .args(["x", "-ww", "-o", columns])
            .status();
        if cfg!(target_os = "macos") {
            let own = std::process::id().to_string();
            let sample = [&own, "1", "-file", "/dev/stdout"];
            let _ = Command::new("sample").args(sample).status();
        }
        drop(looking);
    });
    let _ = looked.recv_timeout(LOOK);
    // cargo with it: a process with a thread the kernel will not let go of
    // never finishes exiting, and would be waited for.
    let cargo = rustix::process::getppid();
    for process in cargo.into_iter().chain([rustix::process::getpid()]) {
        let _ = rustix::process::kill_process(process, rustix::process::Signal::KILL);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_test_is_watched_until_it_ends() {
        let watched = || under_way().iter().any(|it| it.test == "a::stand_in");
        let test = std::thread::Builder::new().name("a::stand_in".to_owned());
        let seen = test.spawn(move || {
            watch();
            watch();
            watched()
        });
        assert!(seen.expect("starts").join().expect("ends"), "while it runs");
        assert!(!watched(), "and no longer");
    }

    #[test]
    fn a_thread_that_runs_no_test_is_not_watched() {
        let thread = std::thread::Builder::new().name("a worker".to_owned());
        let seen = thread.spawn(|| {
            watch();
            under_way().iter().any(|it| it.test == "a worker")
        });
        assert!(!seen.expect("starts").join().expect("ends"));
    }

    #[test]
    fn a_hang_is_told_with_every_test_under_way() {
        let begun = Instant::now();
        let test = |name: &str, after: u64| UnderWay {
            thread: std::thread::current().id(),
            test: name.to_owned(),
            since: begun + Duration::from_secs(after),
        };
        let tests = [test("the first", 0), test("the second", 60)];
        let report = |now: u64| report(&tests, begun + Duration::from_secs(now));
        assert_eq!(report(179), None);
        let told = report(180).expect("the first has run for the limit");
        assert!(
            told.ends_with("Under way:\n  180 s  the first\n  120 s  the second"),
            "{told}"
        );
        assert_eq!(super::report(&[], begun), None);
    }
}
