# Forking a conversation — continue in a copy

A **fork** is a new conversation that starts as a copy of another: the same
history and the same model, recorded to a rollout file of its own under a new
id. The original is left as it was, and from the fork point the two go their
own ways: nothing said in one reaches the other.

Two ways in:

- **`/fork`** copies the conversation on screen and carries on in the copy
  (`Session::fork_conversation`, below).
- **`f`** on the open-elsewhere notice copies a conversation another
  alter-zero holds (`Session::fork_session`, `docs/sessions/session-lock.md`).

The model has a fork of its own: the `fork` agent type starts a subagent from
a copy of the conversation, for a side task that reports back
(`docs/agents/fork-agent.md`). That copy lives in the agent's run and is
never recorded as a conversation.

## What codex does (findings)

- `/fork` is "fork the current chat" (`tui/src/slash_command.rs`). It is
  refused while a task runs (`available_during_task` is false for it), and a
  thread with no turn yet is refused with *A thread must contain at least one
  turn before it can be forked.* (`tui/src/app/event_dispatch.rs`). The TUI
  then attaches to the new thread in place of the old one and says *Fork
  created. You can continue here.* An optional argument names the fork; our
  palette takes no arguments, so ours has none.
- Its `SessionMeta` names the thread a fork was copied from:
  `forked_from_id: Option<ThreadId>`, written only when set
  (`protocol/src/protocol.rs`). The app server fills it from the source
  thread's id when it forks one (`thread_processor.rs`), and `codex exec
  --fork` reports it back (`exec/tests/suite/resume.rs` asserts
  `fork_meta["payload"]["forked_from_id"] == source_id`). It names the source
  by **id**, never by path.

## `/fork`

The palette row sits right after `/resume`, the other way to another
conversation: `/fork  Continue in a copy of this chat`. The pure core decides
whether it may run (`CommandEffect::Fork` in `App::run_selected_command`):

- **mid-turn** it is refused with a `/fork is disabled while a task is in
  progress` toast (`FORK_BUSY_NOTICE`): the copy would be cut in the middle of
  a reply still streaming into the original;
- **with nothing said** (`context::derives_conversation` is false) it is
  refused with `Nothing to fork` (`FORK_EMPTY_NOTICE`): a copy of nothing is a
  new conversation, which `/clear` already starts;
- otherwise it returns `Action::ForkConversation`, and the loop forks.

`Session::fork_conversation` then, in this order:

1. **Brings the original's file up to date** (`SessionRecorder::sync`), so it
   holds everything said in it before it is let go.
2. **Ends it for the hooks**: `SessionEnd(resume)`, the reason a `/resume`
   switching away gives, fired before the recorder moves on so the event names
   the conversation that ended (`docs/extensions/hooks.md`).
3. **Moves the recorder on** (`SessionRecorder::fork`): the original's lock is
   let go, so any alter-zero may resume it, and the next conversation starts
   under a new id naming the original (`start_fork`). The checkpoint chain
   comes along: the copy's history is the original's, so an Esc-Esc rewind in
   it restores the code against the same snapshots (`docs/sessions/checkpoint.md`).
   No request's usage comes along: the original's file already counts each one
   (`docs/sessions/rollout-records.md`), and an analysis summing the files
   would count it twice.
4. **Gives the copy pictures of its own** (`App::own_pictures` over
   `clipboard::own_image`): each pasted picture a message carries gets a hard
   link (else a copy) in this process's paste folder, and the message is
   pointed at it. Each conversation deletes the pictures its rewinds let go of
   (`docs/input/image-paste.md`), so a path the two shared would let a rewind
   in either one take the other's picture.
5. **Records the copy at once**: the second `sync` creates its file — meta
   with `forked_from`, the session's `model` line, the whole history, the
   checkpoint lines — so the copy exists on disk before its `SessionStart`
   names it, as codex's rule wants the file to exist before a hook runs.
6. **Begins it for the hooks**: `SessionStart(resume)`, the source a resumed
   conversation begins with.
7. Raises the `Forked into a new conversation` toast — the `f` fork's.

**Nothing on screen changes.** The transcript shown is the copy's, so there is
no purge rebuild and no repaint: the rows in scrollback stay exactly as they
were committed (invariant 2). What belongs to the session rather than to one
conversation carries on with the copy, since the copy is the conversation that
goes on: the model, the composer draft, background shells, the subagent roster
and its ids, the permission grants and the task list.

**The prompt cache carries over.** The copy's next request is the one the
original would have sent: the same tools, system prompt and messages, so the
provider's cached prefix serves it (`docs/llm/prompt-caching.md`). The one
exception is a conversation with pasted pictures: the model reads each
picture's path in its message (`[Image #1: {path}]`,
`paste::annotate_image_placeholders`), so the copy's new paths change the text
from the first picture on, and that request reads its prompt again from there.

### Why the copy carries on, and gets the new pictures

The conversation that goes on is the copy, as in codex: the original is left
where it was, under the id the exit hint and the `/resume` picker already know,
and a fork is a branch the user steps onto, not a snapshot filed away.

Pointing the *original's* file at new pictures instead would keep the copy's
paths, and so its cache, whole. It was turned down: it rewrites a file the
user is leaving, and the original would then name pictures it never had on
screen, while the `f` fork has no choice but to change the copy (the original
belongs to another process). One rule for both forks: the original is never
touched, and the copy takes new files.

## `f` on the open-elsewhere notice

The same fork, from a conversation that is not this process's to copy in
place (`docs/sessions/session-lock.md`). The file is re-read, the conversation
loaded and its recorded model restored, and the recorder starts the copy with
`start_fork` naming the original. Its checkpoint chain stays behind — those
snapshots are of a working tree another process owns — and a `fork` snapshot
of this one is taken at the fork point instead, so a rewind in the copy can
come back to it. The pictures are owned as `/fork` owns them, the screen is
repainted, and the same toast confirms it.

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
- The recorder carries it. `SessionRecorder::start_fork` starts the next
  conversation as `start_new` does, then names the original; the deferred
  create writes it into the meta of the file the fork's first `sync`
  materializes. A `/clear` in the fork then starts a conversation that is no
  copy of anything, so `start_new` clears it. A conversation never recorded
  has no file to name, so its fork names none.
- Nothing reads it back. Like the meta's `model` (`docs/sessions/session-model.md`),
  it is a fact about the file for whoever reads the rollouts later: which
  conversation this one grew out of.

## Tests

- `app::tests::fork`: the palette row and its place after `/resume`; idle
  `/fork` returns `Action::ForkConversation`, and mid-turn and with nothing
  said it is refused with its toast; `App::own_pictures` points each picture
  at the path given and moves the generation, keeps a path it was given none
  for, and moves nothing in a conversation without pictures.
- `session::tests::a_forks_meta_names_the_conversation_it_was_copied_from`
  and `a_conversation_no_fork_made_carries_no_forked_from`: the key round-trips,
  and is absent from every other meta line.
- `tui::recorder::tests`: `a_forks_file_names_the_conversation_it_copies`
  (a `/clear` after a fork names nothing),
  `a_fork_goes_on_in_a_file_of_its_own_naming_the_original` (the original
  left as it stood and let go; the copy held, its file the whole history, the
  checkpoints and no usage) and `a_fork_of_a_conversation_never_recorded_names_none`.
- `tui::resume::tests::a_fork_carries_pictures_of_its_own`: the copy's
  picture is a file of its own that outlives the original's.
- Smoke Phase 181: `/fork` refused with nothing said and mid-turn; then the
  transcript still on screen once, the copy's file naming the original, the
  original's file unchanged and free for another alter-zero to resume, the
  copy held, and the next turn in the copy's file only. Phase 180 covers `f`.
