# Forking a conversation — continue in a copy

A **fork** is a new conversation that starts as a copy of another: the same
history and the same model, recorded to a rollout file of its own under a new
id. The original is left as it was, and from the fork point the two go their
own ways: nothing said in one reaches the other.

One key forks today: **`f`** on the open-elsewhere notice, when the
conversation you opened is held by another alter-zero
(`docs/sessions/session-lock.md`, `Session::fork_session`).

## What codex does (findings)

- Its `SessionMeta` names the thread a fork was copied from:
  `forked_from_id: Option<ThreadId>`, written only when set
  (`protocol/src/protocol.rs`). The app server fills it from the source
  thread's id when it forks one (`thread_processor.rs`), and `codex exec
  --fork` reports it back (`exec/tests/suite/resume.rs` asserts
  `fork_meta["payload"]["forked_from_id"] == source_id`).
- It names the source by **id**, never by path.

## The record

The fork's file names the conversation it was copied from in its
`session_meta` line:

```json
{"timestamp":"2026-12-06T10:00:00.000Z","type":"session_meta","payload":{"id":"def456","timestamp":"2026-12-06T10:00:00.000Z","cwd":"/repo","model":"gpt-4o-mini","originator":"alter-zero","version":"0.9.0","forked_from":"abc123"}}
```

- `SessionMeta::forked_from` holds the original's **id**: its meta's `id`,
  the one its file name and the hook payloads carry. A path would not do: it
  moves with the date folders (`docs/sessions/resume.md`), the id does not.
- It is optional and omitted when absent (`serde(default,
  skip_serializing_if)`), the contract every new rollout field keeps: a
  conversation no fork made writes exactly the line it always wrote, and an
  older build reads a fork's file as any other, since the meta's parse
  ignores a key it does not know.
- The recorder carries it. `Recorder::start_fork` starts the next
  conversation as `start_new` does, then names the original; the deferred
  create writes it into the meta of the file the fork's first `sync`
  materializes. A `/clear` in the fork then starts a conversation that is no
  copy of anything, so `start_new` clears it.
- Nothing reads it back. Like the meta's `model` (`docs/sessions/session-model.md`),
  it is a fact about the file for whoever reads the rollouts later: which
  conversation this one grew out of.

## Tests

- `session::tests::a_forks_meta_names_the_conversation_it_was_copied_from`
  and `a_conversation_no_fork_made_carries_no_forked_from`: the key round-trips,
  and is absent from every other meta line.
- `tui::recorder::tests::a_forks_file_names_the_conversation_it_copies`: a
  fork's file names the original, and a `/clear` after it starts a file that
  names nothing.
