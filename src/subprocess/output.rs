//! Reading a command's output, and knowing when it is over
//! (`docs/tools/bash-tools.md` *When the output ends*).
//!
//! A pipe or a terminal ends when the last process holding it lets go, and
//! that need not be one of the command's: `setsid server &` starts a process
//! in a session of its own, which stops for nothing the command does and
//! keeps the command's output open for as long as it runs. So the threads
//! that read it hear that the command itself is over ([`Over`]), take what it
//! left there, and end.

use std::io::Read;
use std::sync::mpsc;
use std::time::Duration;

use super::ShellChild;
use crate::background::OUTPUT_QUEUE_CHUNKS;

/// Hears that a command is over: what was left of it was ended and reaped
/// ([`kill_process_group`](super::kill_process_group)), or nobody has its
/// [`ShellChild`] any more.
///
/// The signal is a pipe that closes. Its writing end is kept where the child
/// keeps that of a piped stdin: a command reads `/dev/null` or a terminal, so
/// the place is free; the child lets go of what is there as it is waited for
/// ([`std::process::Child::wait`]), the last thing the kill of its group
/// does; and it goes wherever the child goes, to the background with a Ctrl+B
/// included. Nothing is ever heard of a child that has a stdin of its own,
/// nor off Unix, where the job object that ends a command's processes closes
/// what they held.
#[derive(Clone, Debug, Default)]
pub struct Over {
    #[cfg(unix)]
    signal: Option<std::sync::Arc<std::io::PipeReader>>,
}

impl Over {
    /// What hears that `child` is over. Asked once for each child: a second
    /// one would hear nothing.
    #[cfg(unix)]
    #[must_use]
    pub fn of(child: &mut ShellChild) -> Self {
        if child.stdin.is_some() {
            return Self::default();
        }
        // Without one the readers wait for the end of the output, as they
        // would for a command that starts nothing.
        let Ok((signal, held)) = std::io::pipe() else {
            return Self::default();
        };
        let held = std::os::fd::OwnedFd::from(held);
        child.stdin = Some(std::process::ChildStdin::from(held));
        Self {
            signal: Some(std::sync::Arc::new(signal)),
        }
    }

    #[cfg(not(unix))]
    #[must_use]
    pub fn of(_child: &mut ShellChild) -> Self {
        Self::default()
    }

    /// Wait until `file` has one of `events`, or has ended, or the command is
    /// over: what the file has, and whether the command is over.
    ///
    /// # Errors
    /// The system would not wait.
    #[cfg(unix)]
    pub(crate) fn wait_for(
        &self,
        file: &impl std::os::fd::AsFd,
        events: rustix::event::PollFlags,
    ) -> std::io::Result<(rustix::event::PollFlags, bool)> {
        use rustix::event::{PollFd, PollFlags, poll};
        let asked = PollFd::new(file, events);
        let mut asked = match self.signal.as_deref() {
            Some(signal) => vec![asked, PollFd::new(signal, PollFlags::IN)],
            None => vec![asked],
        };
        loop {
            match poll(&mut asked, None) {
                Ok(_) => {}
                Err(rustix::io::Errno::INTR) => continue,
                Err(err) => return Err(err.into()),
            }
            let over = asked.get(1).is_some_and(|it| !it.revents().is_empty());
            return Ok((asked[0].revents(), over));
        }
    }

    /// Wait for more of `output`: `false` once the command is over with all
    /// it left there read. Where nothing says so, the read itself waits.
    #[cfg(unix)]
    fn more(&self, output: &impl std::os::fd::AsFd) -> bool {
        self.signal.is_none()
            || !matches!(
                self.wait_for(output, rustix::event::PollFlags::IN),
                Ok((seen, true)) if seen.is_empty()
            )
    }
}

/// Read what `child` prints, its two pipes each on a thread of its own — so
/// that a command filling one is not held up by the other — into chunks, in
/// the order they arrive. The channel ends with the command's output, or
/// where a process outside the command keeps that open, once the command is
/// over ([`Over`]).
pub fn read_output(child: &mut ShellChild) -> mpsc::Receiver<Vec<u8>> {
    let over = Over::of(child);
    // A few chunks deep: a command printing faster than they are folded waits
    // for room rather than queueing the difference
    // (docs/performance/memory.md).
    let (tx, rx) = mpsc::sync_channel(OUTPUT_QUEUE_CHUNKS);
    if let Some(pipe) = child.stdout.take() {
        let (over, tx) = (over.clone(), tx.clone());
        std::thread::spawn(move || forward(pipe, &over, &tx));
    }
    if let Some(pipe) = child.stderr.take() {
        std::thread::spawn(move || forward(pipe, &over, &tx));
    }
    rx
}

/// Send what `output` holds to `tx` in chunks, until it ends — or the command
/// is over, as far as `over` hears — or nobody takes them any more.
#[cfg(unix)]
pub(crate) fn forward(
    output: impl Read + std::os::fd::AsFd,
    over: &Over,
    tx: &mpsc::SyncSender<Vec<u8>>,
) {
    send_chunks(output, |output| over.more(output), tx);
}

#[cfg(not(unix))]
pub(crate) fn forward(output: impl Read, _over: &Over, tx: &mpsc::SyncSender<Vec<u8>>) {
    send_chunks(output, |_| true, tx);
}

/// [`forward`], with `more` waiting for what there is to read.
fn send_chunks<R: Read>(
    mut output: R,
    mut more: impl FnMut(&R) -> bool,
    tx: &mpsc::SyncSender<Vec<u8>>,
) {
    let mut chunk = vec![0u8; 64 * 1024];
    while more(&output) {
        match output.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                if tx.send(chunk[..n].to_vec()).is_err() {
                    break;
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
}

/// How much [`rest_of_output`] takes at most: more than a command can leave
/// behind it — the queue ([`OUTPUT_QUEUE_CHUNKS`] of 64 KB), what each reader
/// has in hand, and two pipes, of a megabyte each if it made them that large.
/// There is no end of it only where another process prints on.
const REST_MAX: usize = 4 * 1024 * 1024;

/// How long [`rest_of_output`] waits for a reader that says nothing — one
/// that cannot hear of the end ([`Over`]) and is kept by another process.
const REST_WAIT: Duration = Duration::from_secs(1);

/// Hand on what a command that is over printed up to its end, which its
/// readers may still be taking in: they end by themselves once they have
/// ([`read_output`]). `rx` ends with this, so a reader whose output another
/// process still fills stops here too.
pub fn rest_of_output(rx: mpsc::Receiver<Vec<u8>>, mut take: impl FnMut(&[u8])) {
    let mut taken = 0;
    while taken < REST_MAX
        && let Ok(chunk) = rx.recv_timeout(REST_WAIT)
    {
        taken += chunk.len();
        take(&chunk);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `output` sends, read on a thread of its own as in the app.
    fn sent(output: impl Read + Send) -> Vec<Vec<u8>> {
        let (tx, rx) = mpsc::sync_channel(OUTPUT_QUEUE_CHUNKS);
        std::thread::scope(|scope| {
            scope.spawn(move || send_chunks(output, |_| true, &tx));
            rx.into_iter().collect()
        })
    }

    /// Serves its chunks one a read, a signal landing before the first of
    /// them; then its end.
    struct Interrupted {
        reads: usize,
        chunks: &'static [&'static [u8]],
    }

    impl Read for Interrupted {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            self.reads += 1;
            if self.reads == 1 {
                return Err(std::io::ErrorKind::Interrupted.into());
            }
            let Some((first, rest)) = self.chunks.split_first() else {
                return Ok(0);
            };
            self.chunks = rest;
            buf[..first.len()].copy_from_slice(first);
            Ok(first.len())
        }
    }

    #[test]
    fn output_is_sent_as_it_is_read_and_a_signal_is_not_its_end() {
        let output = Interrupted {
            reads: 0,
            chunks: &[b"one\n", b"two"],
        };
        assert_eq!(sent(output), [b"one\n".to_vec(), b"two".to_vec()]);
        assert!(sent(std::io::empty()).is_empty(), "nothing is not a chunk");
    }

    #[test]
    fn a_reader_nobody_takes_from_any_more_stops() {
        let (tx, rx) = mpsc::sync_channel(1);
        drop(rx);
        // It would read this for ever.
        send_chunks(std::io::repeat(b'y'), |_| true, &tx);
    }

    #[test]
    fn the_rest_of_an_output_is_all_that_was_sent_but_not_without_end() {
        let (tx, rx) = mpsc::sync_channel(4);
        for chunk in ["a", "b", "c"] {
            tx.send(chunk.into()).expect("room");
        }
        drop(tx);
        let mut rest = Vec::new();
        rest_of_output(rx, |chunk| rest.extend_from_slice(chunk));
        assert_eq!(rest, b"abc");

        // Another process prints on, its reader deaf to the command's end:
        // no more is taken than a command can have left, and the reader is
        // let go with it.
        let (tx, rx) = mpsc::sync_channel(4);
        let reader = std::thread::spawn(move || {
            send_chunks(std::io::repeat(b'y'), |_| true, &tx);
        });
        let mut taken = 0;
        rest_of_output(rx, |chunk| taken += chunk.len());
        assert!((REST_MAX..REST_MAX + 64 * 1024).contains(&taken), "{taken}");
        reader.join().expect("the reader stops");
    }

    #[cfg(unix)]
    #[test]
    fn a_long_output_is_read_to_its_last_byte_after_the_command_is_over() {
        // More than the pipes and the queue hold together, so that much of it
        // is read once the command has ended.
        let mut child = crate::subprocess::spawn_detached_shell(
            crate::subprocess::test_detach_helper(),
            "head -c 3000000 /dev/zero; printf end; head -c 1000000 /dev/zero >&2",
        )
        .expect("spawns");
        let rx = read_output(&mut child);
        let mut taken = Vec::new();
        while child.try_wait().expect("waits").is_none() {
            if let Ok(chunk) = rx.recv_timeout(Duration::from_millis(1)) {
                taken.extend(chunk);
            }
        }
        crate::subprocess::kill_process_group(&mut child);
        rest_of_output(rx, |chunk| taken.extend_from_slice(chunk));
        assert_eq!(taken.len(), 4_000_003);
        assert!(taken.windows(3).any(|three| three == b"end"));
    }

    #[cfg(unix)]
    #[test]
    fn a_child_with_a_stdin_of_its_own_keeps_it() {
        // A hook reads its event there (`llm::hooks`).
        let mut child = crate::subprocess::spawn_shell_with(
            crate::subprocess::test_detach_helper(),
            "cat",
            |cmd| {
                cmd.stdin(std::process::Stdio::piped());
            },
        )
        .expect("spawns");
        let rx = read_output(&mut child);
        let mut stdin = child.stdin.take().expect("its own stdin");
        std::io::Write::write_all(&mut stdin, b"payload").expect("writes");
        drop(stdin);
        let mut read = Vec::new();
        for chunk in &rx {
            read.extend(chunk);
        }
        crate::subprocess::kill_process_group(&mut child);
        assert_eq!(read, b"payload");
    }
}
