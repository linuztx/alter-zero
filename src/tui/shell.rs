//! The `!` shell runner: one local command run as a turn.
//!
//! [`spawn_shell_command`] is the whole module's point — a background thread
//! that runs `sh -c {command}` and reports on the **reply channel**, as a
//! `ToolEnd`/`StreamDone` pair. Riding the same channel a model reply uses is
//! what makes the status strip, the Esc interrupt, the resize repaint and the
//! Ctrl+B hand-off work on a `!` command with no special cases anywhere else
//! (`docs/input/shell-command.md`).
//!
//! Three rules the runner obeys, each learned from a bug:
//!
//! - **Never block on a pipe.** Both pipes are read on threads of their own
//!   ([`read_output`]), so a chatty command can't fill a buffer and hang
//!   forever instead of exiting, and a process that outlives it with a pipe
//!   still open holds nobody up.
//! - **Bound the memory.** What the wait loop *keeps* is capped as it arrives
//!   ([`append_capped`]), so `! tree ~/` can't spike RSS — the dropped tail is
//!   gone, and the cell says so with a `…`.
//! - **Kill the group, not the child.** What a command backgrounded stops with
//!   it, so every exit path goes through [`kill_process_group`].
//!
//! This is I/O boundary code, verified by `scripts/smoke.sh` (Phase 19) — with
//! one exception: the cap at the bottom is pure enough to unit-test, and it is
//! (see the tests module).

use std::thread::JoinHandle;
use std::time::Duration;

use alter_zero::background::BackgroundRegistry;
use alter_zero::stream::{CancelToken, StreamEvent};
use alter_zero::subprocess::{kill_process_group, read_output, rest_of_output};

/// Run `command` under `sh -c` on a background thread, streaming the result back
/// on the reply channel as a `ToolEnd`/`StreamDone` pair (the command was
/// already shown as the running tool by [`App::begin_shell`](alter_zero::app::App::begin_shell)). Reader threads
/// drain stdout/stderr so a chatty command can't deadlock on a full pipe,
/// forwarding raw chunks the wait loop merges **in arrival order** into a
/// capped buffer (`read_capped`'s memory bound, the `llm::exec` merge shape);
/// the loop polls `cancel` so an Esc interrupt kills the child and reaps it,
/// and the registry's Ctrl+B latch so a running command can be **adopted into
/// the background** mid-run — resolving as `ToolBackgrounded` instead
/// (docs/tools/background.md). The child leads its own process group (like the
/// model-bash executor), so kills reap backgrounded grandchildren too. A
/// non-zero exit appends `[exit status: N]` and resolves the cell red. The
/// I/O boundary — verified by `scripts/smoke.sh` (Phase 19), not unit tests.
/// See `docs/input/shell-command.md`.
pub(crate) fn spawn_shell_command(
    command: String,
    tx: tokio::sync::mpsc::UnboundedSender<StreamEvent>,
    cancel: CancelToken,
    registry: BackgroundRegistry,
) -> JoinHandle<()> {
    std::thread::spawn(move || {
        // A Ctrl+B pressed before this command started belongs to nothing.
        registry.clear_background_request();
        // Group + terminal membership (and stdio) come from
        // `subprocess::spawn_detached_shell`: its own process group so a kill
        // (Esc, quit, the registry) reaps the whole tree, and no controlling
        // terminal, so a password prompt (`! sudo …`) fails fast instead of
        // writing over the TUI (the `llm::exec` pattern; see
        // `subprocess`, docs/input/shell-command.md).
        // The user's secrets (docs/slash-commands/secrets.md): a placeholder in the command
        // runs as its value — the one copy that ever holds it — while the
        // cell, the history and a Ctrl+B hand-off keep the command as typed.
        // A placeholder naming nothing stored runs nothing: the cell says
        // which secrets there are.
        let secrets = registry.secrets().cloned();
        let expanded = match secrets
            .as_ref()
            .map(|secrets| secrets.expand_checked(&command))
        {
            Some(Err(refusal)) => {
                let _ = tx.send(StreamEvent::ToolEnd {
                    output: refusal,
                    ok: false,
                    truncated: false,
                    // Nothing ran: the command named a secret that is not
                    // stored (docs/sessions/rollout-records.md).
                    run: alter_zero::stream::ToolRun::refused(
                        alter_zero::stream::ToolErrorKind::ToolError,
                    ),
                });
                let _ = tx.send(StreamEvent::StreamDone);
                return;
            }
            Some(Ok(expanded)) => Some(expanded),
            None => None,
        };
        let mut child = match alter_zero::subprocess::spawn_detached_shell(
            registry.detach_helper().as_deref(),
            expanded.as_deref().unwrap_or(&command),
        ) {
            Ok(child) => child,
            Err(err) => {
                let _ = tx.send(StreamEvent::ToolEnd {
                    output: format!("failed to run command: {err}"),
                    ok: false,
                    truncated: false,
                    run: alter_zero::stream::ToolRun::refused(
                        alter_zero::stream::ToolErrorKind::ToolError,
                    ),
                });
                let _ = tx.send(StreamEvent::StreamDone);
                return;
            }
        };

        // Both pipes are read on threads of their own, so a command that
        // writes more than a pipe holds can't block (and thus never exit)
        // while we wait; the loop below *caps* what it retains so a command
        // with huge output (e.g. `tree ~/`) can't spike memory.
        let cap = SHELL_OUTPUT_MAX_BYTES;
        let chunk_rx = read_output(&mut child);

        // The command's runtime, from its spawn to its exit — what the
        // rollout's `tool` line records (docs/sessions/rollout-records.md).
        let started = std::time::Instant::now();
        let ran_for = || Some(alter_zero::stream::ToolRun::millis(started.elapsed()));
        let mut combined: Vec<u8> = Vec::new();
        let mut truncated = false;
        // Wait for the child, polling so an Esc interrupt (cancel) or a Ctrl+B
        // background request acts promptly.
        let status = loop {
            for chunk in chunk_rx
                .try_iter()
                .take(alter_zero::background::OUTPUT_QUEUE_CHUNKS)
            {
                append_capped(&mut combined, &chunk, cap, &mut truncated);
            }
            if cancel.is_cancelled() {
                // The interrupt path (App::interrupt_turn) owns the UI from
                // here — resolve the tool failed, commit the notice. Kill the
                // whole group (a reparented grandchild would otherwise run
                // on), send nothing, and return at once so the quit path's
                // bounded wait unblocks promptly. The readers end with the
                // command.
                kill_process_group(&mut child);
                return;
            }
            // Ctrl+B: hand the run to the background registry mid-flight —
            // it replays what we read so far and keeps streaming from our
            // pipe channel. The cell resolves as backgrounded; the shell turn
            // ends with no summary as usual (docs/tools/background.md).
            if registry.take_background_request() {
                let task = registry.adopt(
                    &command,
                    None,
                    false,
                    alter_zero::background::Handoff {
                        child,
                        chunk_rx,
                        prior: combined,
                        started,
                    },
                );
                let _ = tx.send(StreamEvent::ToolBackgrounded {
                    id: task.id.clone(),
                    output: "[moved to background; the final output will follow when it completes]"
                        .to_string(),
                    run: alter_zero::stream::ToolRun {
                        duration_ms: ran_for(),
                        ..alter_zero::stream::ToolRun::default()
                    },
                });
                let _ = tx.send(StreamEvent::StreamDone);
                return;
            }
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => match chunk_rx.recv_timeout(SHELL_POLL_INTERVAL) {
                    Ok(chunk) => append_capped(&mut combined, &chunk, cap, &mut truncated),
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                        std::thread::sleep(SHELL_POLL_INTERVAL);
                    }
                },
                Err(err) => {
                    kill_process_group(&mut child);
                    let _ = tx.send(StreamEvent::ToolEnd {
                        output: format!("error waiting on command: {err}"),
                        ok: false,
                        truncated: false,
                        run: alter_zero::stream::ToolRun {
                            duration_ms: ran_for(),
                            ..alter_zero::stream::ToolRun::refused(
                                alter_zero::stream::ToolErrorKind::ToolError,
                            )
                        },
                    });
                    let _ = tx.send(StreamEvent::StreamDone);
                    return;
                }
            }
        };
        // Even on a clean exit, reap any process the command backgrounded: it
        // stops with the command. Then take whatever the readers have not
        // handed over yet.
        kill_process_group(&mut child);
        rest_of_output(chunk_rx, |chunk| {
            append_capped(&mut combined, chunk, cap, &mut truncated);
        });

        // What a terminal would have shown (`pty::fold`): a `\r` progress bar
        // once, finished, and no colour escapes — the cell and the model's
        // context read the text, not the frames that drew it
        // (docs/input/shell-command.md). Lossy UTF-8: a command may emit non-UTF-8
        // bytes; the cap may also cut a multi-byte char (→ one U+FFFD).
        let mut fold = alter_zero::pty::fold::Fold::with_line_cap(cap);
        fold.feed(&combined);
        truncated |= fold.overflowed();
        let mut output = fold.finish();
        // …and what the command printed is redacted before anything reads
        // it — as a cut tail when the cap bit, since a cut through a value
        // leaves its first half behind (docs/slash-commands/secrets.md).
        if let Some(secrets) = &secrets {
            output = if truncated {
                secrets.redact_cut_tail(&output)
            } else {
                secrets.redact(&output)
            };
        }
        let ok = status.success();
        if !ok {
            let code = status
                .code()
                .map_or_else(|| "signal".to_string(), |c| c.to_string());
            if !output.is_empty() && !output.ends_with('\n') {
                output.push('\n');
            }
            output.push_str(&format!("[exit status: {code}]"));
        }
        let _ = tx.send(StreamEvent::ToolEnd {
            output,
            ok,
            truncated,
            run: alter_zero::stream::ToolRun {
                exit_code: status.code(),
                duration_ms: ran_for(),
                error_kind: (!ok).then_some(alter_zero::stream::ToolErrorKind::ToolError),
                started_by_user: false,
            },
        });
        let _ = tx.send(StreamEvent::StreamDone);
    })
}

/// Append `chunk` to the capped `buf`, marking `truncated` when the cap bites —
/// bounds peak memory regardless of how much a command emits (codex's
/// `append_capped` pattern; see `docs/input/shell-command.md`).
fn append_capped(buf: &mut Vec<u8>, chunk: &[u8], cap: usize, truncated: &mut bool) {
    if buf.len() < cap {
        let take = (cap - buf.len()).min(chunk.len());
        buf.extend_from_slice(&chunk[..take]);
        if take < chunk.len() {
            *truncated = true;
        }
    } else if !chunk.is_empty() {
        *truncated = true;
    }
}

/// How often [`spawn_shell_command`] polls a running child for completion while
/// watching for an interrupt — short enough that Esc kills it promptly.
pub(crate) const SHELL_POLL_INTERVAL: Duration = Duration::from_millis(20);

/// How long the quit path waits for the shell runner to observe the cancel
/// and kill/reap its child before the process exits. Bounded — a wedged kill
/// can't stall the quit — and comfortably above [`SHELL_POLL_INTERVAL`] plus
/// the kill/wait syscalls.
pub(crate) const SHELL_QUIT_KILL_WINDOW: Duration = Duration::from_millis(250);

/// A `!` shell command retains at most this many bytes of output in memory; the
/// rest is drained and dropped (the cell appends a `…` marker). This caps peak
/// memory so a command with huge output (`tree ~/`) can't spike RSS — the
/// previous "save the full output to a file" approach still read everything into
/// memory first, which is what we're avoiding (codex caps in memory too). See
/// `docs/input/shell-command.md`.
const SHELL_OUTPUT_MAX_BYTES: usize = 100_000;

#[cfg(test)]
mod tests {
    use super::append_capped;

    /// What the runner keeps of an output read as `chunks`, and whether it
    /// left any of it out.
    fn capped(chunks: &[&[u8]], cap: usize) -> (Vec<u8>, bool) {
        let mut kept = Vec::new();
        let mut truncated = false;
        for chunk in chunks {
            append_capped(&mut kept, chunk, cap, &mut truncated);
        }
        (kept, truncated)
    }

    #[test]
    fn an_output_landing_exactly_at_the_cap_is_not_truncated() {
        // Nothing was dropped, so the cell must not gain a `…` marker.
        assert_eq!(capped(&[], 10), (vec![], false));
        assert_eq!(capped(&[&[b'a'; 10]], 10), (vec![b'a'; 10], false));
        assert_eq!(
            capped(&[b"abcd", b"", b"ef"], 6),
            (b"abcdef".to_vec(), false)
        );
    }

    #[test]
    fn one_byte_over_the_cap_truncates_to_exactly_the_cap() {
        assert_eq!(capped(&[&[b'a'; 11]], 10), (vec![b'a'; 10], true));
    }

    #[test]
    fn a_mid_chunk_cut_keeps_the_head_and_marks_truncation() {
        // One read brings 8 bytes but only 5 fit under the cap: the head is
        // retained byte-for-byte and the cut inside the chunk flags truncated.
        assert_eq!(capped(&[b"abcdefgh"], 5), (b"abcde".to_vec(), true));
    }

    #[test]
    fn chunks_past_the_cap_retain_nothing() {
        // The first chunk lands exactly at the cap (no mid-chunk cut), so only
        // the later chunks can flag that something was dropped.
        assert_eq!(
            capped(&[b"abcd", b"efgh", b"ijkl"], 4),
            (b"abcd".to_vec(), true)
        );
    }
}
