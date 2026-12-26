//! Ends a test program that hangs on CI, and shows what it hung on
//! (`docs/tools/tty-detach.md` *Testing*).
//!
//! A test of real processes can wait for good: on one the system does not let
//! end, or on output nothing closes. `cargo test` then waits with it. At a desk
//! that is seen and stopped; a CI job runs on for hours, its log out of reach
//! until it is over, and on a machine that gives in first there never is one.
//! So on CI a test program that starts processes has [`LIMIT`]. Then it prints
//! what still runs, on a Mac with what each thread waits in, and ends. Which
//! test it was is in the log by then: the harness names each that takes more
//! than a minute.

use std::io::Write as _;
use std::process::Command;
use std::sync::Once;
use std::time::Duration;

/// How long a test program may run: over twice what the longest of them, the
/// unit tests, takes on the slowest machine, CI's Mac.
const LIMIT: Duration = Duration::from_secs(10 * 60);

/// How long the look at what still runs may take, the machine being what may
/// be stuck.
const LOOK: Duration = Duration::from_secs(60);

/// Lists the user's processes.
const LIST: &str = "ps x -ww -o pid,ppid,pgid,tty,stat,wchan,rss,time,etime,command";

/// Shows, on a Mac, where each thread is: of the test program, whose id is
/// `$0`, then of what it started.
const SAMPLE: &str = "for pid in $0 $(pgrep -P $0); do sample $pid 1 -file /dev/stdout; done 2>&1";

/// From the first call on, the test program has [`LIMIT`] to end, on CI. At a
/// desk it has all the time it wants: a test held at a breakpoint is not stuck.
pub fn watch() {
    static WATCHED: Once = Once::new();
    WATCHED.call_once(|| {
        if std::env::var_os("CI").is_some() {
            std::thread::spawn(|| {
                std::thread::sleep(LIMIT);
                end();
            });
        }
    });
}

/// Print what still runs, and end the test program.
fn end() {
    // Straight to stderr: the harness holds back what a test prints.
    let _ = writeln!(
        std::io::stderr(),
        "\nstill running after {} minutes, so this test program ends here\n",
        LIMIT.as_secs() / 60
    );
    // On a thread of its own, since starting a process may be what hangs.
    let (looking, looked) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || {
        let own = std::process::id().to_string();
        for look in [Some(LIST), cfg!(target_os = "macos").then_some(SAMPLE)] {
            let shell = |look| Command::new("sh").args(["-c", look, &own]).status();
            let _ = look.map(shell);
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
