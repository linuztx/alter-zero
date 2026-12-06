# Sessions

Conversations on disk: every session is recorded to a rollout JSONL file that
`/resume`, `--resume` and `--continue` load back, the records an analysis can
read from it, the filesystem checkpoints that let a rewind reset the code, the
model a conversation remembers, and the lock that keeps one process writing
each conversation.

| Page | What it covers | Code |
| --- | --- | --- |
| [resume.md](resume.md) | Rollout files and the `/resume` picker | `src/session.rs`, `src/tui/recorder.rs`, `src/app/resume.rs`, `src/ui/resume_view.rs` |
| [rollout-records.md](rollout-records.md) | What each rollout line records about a call and a request: exit codes, durations, usage | `src/session.rs`, `src/tui/recorder.rs` |
| [session-lock.md](session-lock.md) | One writer per conversation: the lock a recording process holds, and the read-only view another process gets — the `This conversation is open in another app` notice, retry, fork | `src/session_lock.rs`, `src/tui/recorder.rs`, `src/tui/open_elsewhere.rs`, `src/app/open_elsewhere.rs`, `src/ui/open_elsewhere_view.rs`, `scripts/smoke/phases/180-sessionlock.sh` |
| [checkpoint.md](checkpoint.md) | Filesystem checkpoints: a rewind or `/resume` resets the code, not just the transcript | `src/checkpoint.rs` |
| [session-model.md](session-model.md) | A conversation remembers the model it ran on across `/resume` | `src/llm/settings.rs`, `src/session.rs`, `src/tui/models.rs` |

Related: the command-line ways in (`--continue`, `--resume`) are
[cli/cli.md](../cli/cli.md).
