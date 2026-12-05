# Sessions

Conversations on disk: every session is recorded to a rollout JSONL file that
`/resume`, `--resume` and `--continue` load back, the records an analysis can
read from it, the filesystem checkpoints that let a rewind reset the code, and
the model a conversation remembers. And conversations at once: the live
sessions one alter-zero runs side by side, and the switch between them.

| Page | What it covers | Code |
| --- | --- | --- |
| [resume.md](resume.md) | Rollout files and the `/resume` picker | `src/session.rs`, `src/tui/recorder.rs`, `src/app/resume.rs`, `src/ui/resume_view.rs` |
| [rollout-records.md](rollout-records.md) | What each rollout line records about a call and a request: exit codes, durations, usage | `src/session.rs`, `src/tui/recorder.rs` |
| [checkpoint.md](checkpoint.md) | Filesystem checkpoints: a rewind or `/resume` resets the code, not just the transcript | `src/checkpoint.rs` |
| [session-model.md](session-model.md) | A conversation remembers the model it ran on across `/resume` | `src/llm/settings.rs`, `src/session.rs`, `src/tui/models.rs` |
| [live-sessions.md](live-sessions.md) | `← for agents`: several top-level sessions running at once, and switching between them | `src/tui/deck.rs`, `src/app/live_sessions.rs`, `src/ui/sessions_view.rs` |

Related: the command-line ways in (`--continue`, `--resume`) are
[cli/cli.md](../cli/cli.md).
