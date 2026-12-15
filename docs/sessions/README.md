# Sessions

Use `/agents` to share control of a running conversation. The original
process holds the lock and records the session to a rollout JSONL file.
`/resume`, `--resume` and `--continue` load it back, `/fork` copies it
and `/archive` puts it away.

These pages also cover the records an analysis can read, checkpoints
that let a rewind reset the code, the model a conversation remembers
and moving a session to another checkout with `/worktree`.

| Page | What it covers | Code |
| --- | --- | --- |
| [agent-center.md](agent-center.md) | Switch between running sessions and share control from another terminal | `src/app/agent_center.rs`, `src/ui/agent_center_view.rs`, `src/tui/agent_center/`, `src/term/` |
| [resume.md](resume.md) | Rollout files and the `/resume` picker | `src/session.rs`, `src/tui/recorder.rs`, `src/app/resume.rs`, `src/ui/resume_view.rs` |
| [fork.md](fork.md) | `/fork`: continue in a copy of the conversation, the original kept to resume | `src/app/commands.rs`, `src/tui/recorder.rs`, `src/tui/resume.rs` |
| [archive.md](archive.md) | `/archive`: put the conversation away, asked first, and start a new one | `src/app/archive.rs`, `src/ui/archive_view.rs`, `src/tui/actions.rs`, `src/tui/recorder.rs`, `src/tui/resume.rs` |
| [rollout-records.md](rollout-records.md) | What each rollout line records about a call and a request: exit codes, durations, usage | `src/session.rs`, `src/tui/recorder.rs` |
| [checkpoint.md](checkpoint.md) | Filesystem checkpoints: a rewind or `/resume` resets the code, not just the transcript | `src/checkpoint.rs` |
| [session-model.md](session-model.md) | A conversation remembers the model it ran on across `/resume` | `src/llm/settings.rs`, `src/session.rs`, `src/tui/models.rs` |
| [session-lock.md](session-lock.md) | One writer per conversation, the read-only view and the shortcut to its live owner | `src/tui/session_lock.rs`, `src/tui/recorder.rs`, `src/tui/resume.rs`, `src/app/open_elsewhere.rs`, `src/ui/open_elsewhere_view.rs` |
| [worktree.md](worktree.md) | `/worktree`: continue or start a conversation in a separate git worktree, browse and remove checkouts | `src/worktree.rs`, `src/app/worktree.rs`, `src/ui/worktree_view.rs`, `src/tui/worktree.rs`, `src/tui/event_loop.rs`, `src/env_paths.rs` |

Related: the command-line ways in (`--continue`, `--resume`) are
[cli/cli.md](../cli/cli.md).
