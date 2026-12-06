# Sessions

Conversations on disk: every session is recorded to a rollout JSONL file that
`/resume`, `--resume` and `--continue` load back, the records an analysis can
read from it, the filesystem checkpoints that let a rewind reset the code, the
model a conversation remembers, the lock that keeps a conversation to one
alter-zero at a time, and the forks that continue one in a copy.

| Page | What it covers | Code |
| --- | --- | --- |
| [resume.md](resume.md) | Rollout files and the `/resume` picker | `src/session.rs`, `src/tui/recorder.rs`, `src/app/resume.rs`, `src/ui/resume_view.rs` |
| [rollout-records.md](rollout-records.md) | What each rollout line records about a call and a request: exit codes, durations, usage | `src/session.rs`, `src/tui/recorder.rs` |
| [checkpoint.md](checkpoint.md) | Filesystem checkpoints: a rewind or `/resume` resets the code, not just the transcript | `src/checkpoint.rs` |
| [session-model.md](session-model.md) | A conversation remembers the model it ran on across `/resume` | `src/llm/settings.rs`, `src/session.rs`, `src/tui/models.rs` |
| [session-lock.md](session-lock.md) | One alter-zero per conversation: the lock, and the read-only view under the open-elsewhere notice | `src/tui/session_lock.rs`, `src/tui/recorder.rs`, `src/tui/resume.rs`, `src/app/open_elsewhere.rs`, `src/ui/open_elsewhere_view.rs` |
| [fork.md](fork.md) | Forks: `/fork` and the open-elsewhere `f` continue in a copy of a conversation, and the `forked_from` the copy's file records | `src/app/commands.rs`, `src/app/resume.rs`, `src/session.rs`, `src/tui/recorder.rs`, `src/tui/resume.rs` |

Related: the command-line ways in (`--continue`, `--resume`) are
[cli/cli.md](../cli/cli.md).
