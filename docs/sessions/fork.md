# /fork — continue in a copy of the conversation

`/fork` lets the user try a different direction without losing the one they
are in. The conversation on screen carries on in a **copy**: a new
conversation, recorded to a file of its own under a new id. The original stays
on disk exactly as it was at the fork, so `/resume` brings it back. Nothing on
screen changes, since the copy is the conversation the user is already looking
at. A `Forked into a new conversation` toast confirms it.

Before this, the only way to branch was to rewind (Esc Esc,
`docs/input/backtrack.md`). A rewind cuts the conversation, so the turns after
the rewind point were lost. The open-elsewhere notice's `f` could already fork,
but only a conversation another alter-zero holds
(`docs/sessions/session-lock.md`).

The agent-side twin, a subagent that starts with the whole conversation, is
the `fork` agent type (`docs/agents/fork-agent.md`).

## What codex does (findings)

Checked against `openai/codex` `codex-rs`:

- **`/fork`** is `SlashCommand::Fork` (`tui/src/slash_command.rs`), described
  as "fork the current chat". It lists right after `/resume`. Codex puts its
  tier commands after `/model`, which lists before both. An optional argument
  names the new thread.
- **Refused mid-task.** It is not `available_during_task`. Run while a turn is
  active, it says `'/fork' is disabled while a task is in progress.`
- **Refused when empty.** A thread with no turn answers
  `A thread must contain at least one turn before it can be forked.`
- **The original is untouched.** The fork reads the source thread's rollout
  items and starts a new thread whose history is those items
  (`InitialHistory::Forked`). The new file's `session_meta` records
  `forked_from_id`. The source keeps its file and stays resumable.
- **The screen.** The new thread opens in place, under `• Thread forked from
  {id}` and `• Fork created. You can continue here.`
- **Hooks.** Codex's `SessionStart` gains a `fork` source
  (`hooks/src/events/session_start.rs`). Its `SessionEnd` reason is `other` for
  every switch.

## What we build

The same command. The conversation on screen is the fork, and the original is
left behind on disk. Codex does the reverse: it reloads the copy into a new
view. Keeping the screen as it is matters here for two reasons. The
conversation's request prefix stays byte-identical, so the fork's next request
reads the prompt cache the original wrote (`docs/llm/prompt-caching.md`). And
nothing needs a purge rebuild, because no committed row changes.

### The command (src/app/commands.rs, pure)

`/fork` is `CommandEffect::Fork`, described as `Continue in a copy of the
current chat`. Its arm in `App::run_selected_command` answers:

- `Action::Toast(FORK_BUSY_NOTICE)` (`/fork is disabled while a task is in
  progress`) while a turn is active, as `/resume` does;
- `Action::Toast(FORK_EMPTY_NOTICE)` (`Nothing to fork`) when the user has
  said nothing yet. The rule is `session::preview_of`, the one `/resume`
  lists by: a conversation with no input of the user's never lists, so
  neither it nor its copy could be found again;
- `Action::ForkConversation` otherwise. The App changes nothing: no history
  item, no generation bump, no repaint.

The row lists **after `/effort`**, not beside `/resume` as codex's does. The
active model's speed tiers are spliced in right after `/model`
(`App::commands`, `docs/llm/fast-mode.md`), and the palette filters by
prefix, with Enter running the first match. A `/fork` listed before `/model`
would take the `/f` + Enter that toggles `/fast`.

### The loop (src/tui/resume.rs, src/tui/recorder.rs)

`Session::fork_conversation` runs at the boundary:

1. `SessionEnd(resume)` for the original (`ModelSession::end_conversation`),
   before the recorder moves on, so the event names it. It is the reason a
   `/resume` gives for leaving a conversation for another.
2. `SessionRecorder::fork` records the fork:
   1. It **syncs** the original, so its file holds every item up to the fork.
   2. It **gives the original pictures of its own** (below).
   3. It **moves on** as `/clear` does (`start_fork`, which is `start_new`
      plus one field): the original's lock is let go, so another
      alter-zero, or this one's `/resume`, can take it. The fork gets a new
      id, and its meta line names the original (`forked_from`, below).
   4. It **carries the conversation over.** The checkpoint chain comes along,
      so a backtrack in the fork still restores the working tree to a turn
      before the fork (`docs/sessions/checkpoint.md`). History indices are
      unchanged, so every checkpoint still points at the right item. A model
      record the session could not honour (`SessionRecorder::kept`,
      `docs/sessions/session-model.md`) is kept too: the fork is the same
      conversation, so it names the same model. The usage lines stay with
      the original, whose requests they were
      (`docs/sessions/rollout-records.md`). Copying them would count every
      request before the fork twice. The fork gets an independent copy of
      the current goal with its status, usage counters and budget
      (`docs/slash-commands/goal.md`). `/fork` keeps the goal's state as
      it is, since the conversation goes on here; only a fork of a
      read-only session pauses it (below). Editing or clearing the copy
      leaves the original alone. The background shells that have ended come
      along too, and the ↓ manager goes on listing them
      (`docs/tools/background.md`). The thread title comes along, and the
      fork's file names it last, after the history it copies, where the
      `/resume` listing reads it (`docs/screen/thread-title.md`).
   5. It **syncs again**, which writes the fork's whole file now rather than
      at the next turn. The `SessionStart` that announces the fork then names
      its `transcript_path`, and a quit right after the fork leaves the fork
      resumable.
3. `SessionStart(resume)` for the fork (`ModelSession::begin_conversation`),
   the source the open-elsewhere `f` fork gives. These are Claude Code's
   sources (`startup`, `resume`, `clear`), and Claude Code starts a forked
   session (`--fork-session`) as `resume`. Codex's `fork` source is not one
   a Claude Code hook knows.
4. The `Forked into a new conversation` toast (`FORKED_NOTICE`, shared with
   `f`).

Everything else carries on into the fork untouched, because the fork *is* the
live conversation: the task list, the permission grants, the background
shells and agents, the tasks MCP servers go on with. One begun before the fork
reports into the fork. The original's file is not written again.

The goal carries on too: an active goal stays active. `f` is the
exception. Its copy becomes writable in place of another process's
conversation, so it restores the goal as a writable resume does
(`restore_goal`): an active goal is paused, and a stop the original saved
before its running turn read it is written into the copy's history.

### Pictures

Each conversation deletes the pasted pictures its rewinds and edits let go of
(`docs/input/image-paste.md`). If the original and the fork named the same
file, a rewind in either one would delete a picture the other still sends.
`f` solves this by giving the *copy* files of its own (`own_pictures`).

`/fork` gives the *original* files of its own instead. The paths ride in the
model's prompt (`[Image #1: /…/1.png]`, `paste::annotate_image_placeholders`),
so retargeting the history on screen would change the request prefix at the
first picture and cost the fork its cached prompt. Instead, before the
recorder moves on, each picture the original's messages carry gets a new name
through `clipboard::own_image`, in this process's paste folder: a hard link
where the filesystem allows one (no byte copied, and removing either name
leaves the other whole), else a copy. The original's file is then rewritten to
name those files (`SessionRecorder::part_pictures`, atomic like every rewrite).
The rewrite clones only the messages that carry a picture; every other item is
serialized from the history as it is. A picture already gone keeps its path,
and a conversation with no pictures is not rewritten at all.

### The record of what a fork copied

A fork's `session_meta` line carries `forked_from`, the id of the
conversation it is a copy of, as codex's carries `forked_from_id`. Without
it, nothing on disk says how two files that open on the same history are
related, or which of them is the original. Both forks write it: `/fork`
names the conversation it leaves behind, and the open-elsewhere `f` names
the one another alter-zero holds (`docs/sessions/session-lock.md`).

`SessionRecorder::start_fork` sets it and `start_new` clears it, so a `/clear`
in the fork starts a conversation that names nothing. The field is optional
and omitted when absent (`session::SessionMeta`): every other file is written
exactly as before, and an older build reads a fork's file as any other.
Nothing in alter-zero reads it back yet; it is there for whoever reads the
rollouts.

## Known divergences from codex

- **No name argument.** `/fork` takes no arguments. The `/resume` picker
  initially lists both conversations under the same title or first message,
  the most recently updated first.
- **No transcript line.** Codex writes two info cells. Here a toast says it,
  because a committed line would either be lost on the next purge rebuild or,
  recorded as a `system` history item, reach the model as a `[system]` note.

## Testing

- `src/app/tests/fork.rs`: the busy and empty refusals, and an idle `/fork`
  that hands the loop `Action::ForkConversation` with history and generation
  unchanged. `src/app/tests/commands.rs`
  (`slash_f_still_reaches_the_first_tier_ahead_of_fork`) pins the palette
  order.
- `src/session.rs`: a meta line's `forked_from` round-trips, and a
  conversation no fork made carries none.
- `src/tui/recorder.rs`: the original left whole and let go, the fork's file
  written at once with the checkpoints and without the usage, naming the
  original, the pictures parted, and a kept model record and the finished
  background shells carried over;
  `start_fork` names the original and the `/clear` after it names nothing.
- Smoke phase `181-fork.sh`: a `/fork` in the offline demo leaves two
  rollouts with the same transcript, the fork's meta naming the original,
  both listed by `/resume`, and the next turn lands only in the fork. Phase
  `180-openelsewhere.sh` checks that `f`'s fork names the original too.
