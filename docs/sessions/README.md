# Sessions

Conversations on disk: every session is recorded to a rollout JSONL file that
`/resume`, `--resume` and `--continue` load back, `/fork` copies and
`/archive` puts away, the records an analysis can read from it, the
filesystem checkpoints that let a rewind reset the code, the model a
conversation remembers, the lock that keeps a conversation to one
alter-zero at a time, the recap that catches you up on where a
conversation stands, and `/worktree`, which moves the session into another
checkout of the repository.

| Page | What it covers | Code |
| --- | --- | --- |
| [resume.md](resume.md) | Rollout files and the `/resume` picker | `src/session.rs`, `src/tui/recorder.rs`, `src/app/resume.rs`, `src/ui/resume_view.rs` |
| [fork.md](fork.md) | `/fork`: continue in a copy of the conversation, the original kept to resume | `src/app/commands.rs`, `src/tui/recorder.rs`, `src/tui/resume.rs` |
| [archive.md](archive.md) | `/archive`: put the conversation away, asked first, and start a new one | `src/app/archive.rs`, `src/ui/archive_view.rs`, `src/tui/actions.rs`, `src/tui/recorder.rs`, `src/tui/resume.rs` |
| [rollout-records.md](rollout-records.md) | What each rollout line records about a call and a request: exit codes, durations, usage | `src/session.rs`, `src/tui/recorder.rs` |
| [checkpoint.md](checkpoint.md) | Filesystem checkpoints: a rewind or `/resume` resets the code, not just the transcript | `src/checkpoint.rs` |
| [session-model.md](session-model.md) | A conversation remembers the model it ran on across `/resume` | `src/llm/settings.rs`, `src/session.rs`, `src/tui/models.rs` |
| [session-lock.md](session-lock.md) | One alter-zero per conversation: the lock, and the read-only view under the open-elsewhere notice | `src/tui/session_lock.rs`, `src/tui/recorder.rs`, `src/tui/resume.rs`, `src/app/open_elsewhere.rs`, `src/ui/open_elsewhere_view.rs` |
| [recap.md](recap.md) | `/recap` and the automatic recap: a model-written catch-up on where the conversation stands, committed as a notice | `prompts/recap.md`, `src/recap.rs`, `src/llm/recap.rs`, `src/stream/dummy/recap.rs`, `src/app/recap.rs`, `src/ui/recap_row.rs`, `src/tui/recap.rs` |
| [worktree.md](worktree.md) | `/worktree`: continue or start a conversation in a separate git worktree, browse and remove checkouts | `src/worktree.rs`, `src/app/worktree.rs`, `src/ui/worktree_view.rs`, `src/tui/worktree.rs`, `src/tui/event_loop.rs`, `src/env_paths.rs` |

Related: the command-line ways in (`--continue`, `--resume`) are
[cli/cli.md](../cli/cli.md).
