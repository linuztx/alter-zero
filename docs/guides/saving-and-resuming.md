# Sessions: save, resume, rewind

Every conversation is saved as you go, so you can close the terminal and pick
up where you stopped. This page covers resuming, rewinding to an earlier
message, starting fresh, running several sessions at once, and keeping a long
conversation within the model's context window.

## Every conversation is saved

A conversation is written to disk from its first message, under
`~/.alter-zero/sessions/`, one file per conversation, filed by date:

```text
~/.alter-zero/sessions/2026/12/02/rollout-2026-12-02T14-21-07-18ed75c49fd574ee-28d6.jsonl
```

The last part of the name, `18ed75c49fd574ee-28d6`, is the session id. Alter
Zero prints it when you quit:

```text
Resume this session with:
alter-zero --resume 18ed75c49fd574ee-28d6
```

The files are plain text and are never deleted for you, so they hold
everything you and the agent wrote, including any command output. Delete old
ones yourself if they hold anything sensitive. Images you paste are kept beside
them in `~/.alter-zero/image-cache/`, which is capped at 512 MiB; the oldest
sessions' images are removed first.

## Resume a conversation

| Where you are | How |
| --- | --- |
| In the app | `/resume`, then pick a conversation |
| Starting up, to continue the latest conversation in this directory | `alter-zero -c` |
| Starting up, choosing from a list | `alter-zero -r` |
| Starting up, with the id from the exit hint | `alter-zero -r 18ed75c49fd574ee-28d6` |

The `/resume` picker lists the conversations recorded in this directory, most
recently updated first.

- Type to search; the search matches the first message of each conversation.
- **Tab** and then **←/→** switch between this directory and **All** directories,
  and between sorting by **Updated** and **Created**.
- **Enter** resumes and **Esc** clears the search, then closes the picker.

`/resume` works between turns, not while one is running. The picker reads the
200 most recent conversations, and can't delete one; to do that, delete its
file.

`-r` also accepts a unique start of an id, or a session file's path. To send a
message straight into the conversation you reopen, add it after the id. `-r`
takes the word after it as the id, so `alter-zero -r "fix the bug"` looks for a
session with that id:

```bash
alter-zero -c "now update the changelog"
alter-zero -r 18ed75c49fd574ee-28d6 "where did we leave the migration?"
```

What a resumed conversation brings back:

- The whole conversation, on screen and in the model's context. New turns are
  added to the same file.
- The model, thinking level and speed tier it was using, even if this
  directory now uses another. `ALTER_ZERO_PROVIDER` or `ALTER_ZERO_MODEL` in
  the environment win over it. If its provider is no longer signed in, you're
  told to run `/login`, and the session continues on the current model.
- With checkpoints on, your files as the session left them. That restore
  overwrites anything changed since, so see
  [checkpoints](permissions-and-safety.md#undo-file-changes-with-checkpoints)
  first.

Resuming doesn't change directory. Start Alter Zero in the project the
conversation belongs to, and don't resume the same conversation in two
terminals at once.

## Rewind to an earlier message

**Esc Esc** on an empty composer takes back a message and everything after it
([how](everyday-use.md#rewind-to-an-earlier-message)). The message returns to
the composer, the agent forgets the removed part, and the saved file is
rewritten to match. Files on disk only go back with it when checkpoints are on.

## Start fresh

`/clear` starts a new conversation in a new file. The old one is kept and stays
in `/resume`. Your model, permission mode, rules and input history carry over.

## Several sessions at once

To start something new without stopping what is running, press **←** on an
empty composer. The footer shows `← for agents` when the key is ready. It
opens the **Agents** page, which lists every session running in this
terminal:

```text
 Agents

 Each one is a session of its own, and keeps working while you are in another.

 ❯ 1. ● fix the flaky login test                  working 42s
   2. ◯ write the migration                   waiting for you

 ↑↓ navigate  enter switch  n new  x close  esc back
```

**n** starts a new session and takes you there; the one you left keeps
working, its turn streaming, its commands running and its queued messages
going out. **Enter** or a session's number switches back, and the screen shows
that conversation as it stands, a reply still streaming included. **x** closes
the chosen session (not the one you are in), stopping its turn, shells and
agents. Up to nine can run at once.

Each session is a whole conversation of its own, with its own file, history,
permission prompts and scratchpad. A new one starts on the model of the
session you opened it from, and `/model` changes only the session you are in.
They share `/settings`, sign-ins, rules you save for the project, and the
working directory, so two sessions editing the same files can get in each
other's way.

When a session you are not looking at finishes a turn or needs an answer, a
toast says so, for example `Agent 2 finished · ← to switch`. Its permission
prompts and questions wait for you to switch to it, and a question doesn't
start its time limit until you see it.

Quitting stops every session and prints a way back to each one that was used:

```text
Resume these sessions with:
alter-zero --resume 18ed75c49fd574ee-28d6
alter-zero --resume 18ed75c4a1b06e2f-28d6
```

`/resume` doesn't list a session that is still open on the Agents page.

## See what fills the context

Every model reads a limited amount of text at once, its context window. Each
request carries the system prompt, your project instructions, the tools on
offer, and the conversation so far.

The footer shows how full the window is, for example `48.2k/200k (24.1%)`. It
turns amber from 75%, and red as automatic compaction approaches.

`/context` breaks the total down: the system prompt, the tools, MCP tools,
project docs, skills, agent types, secrets, MCP instructions and the messages
themselves, with the free space and the room kept for compaction. Pick a row
with **↑/↓** for its details. It also shows what your provider reported for the
last request, how much of it came from the prompt cache, and the totals since
launch. **Ctrl+D** shows the raw text that was sent.

If a model doesn't report its window size, as some local and custom providers
don't, there's no gauge and no automatic compaction. Set
`ALTER_ZERO_CONTEXT_WINDOW` to the size, in tokens, to get both.

## Keep a long conversation going

When the window fills up, older parts of the conversation are replaced by a
summary so the work can continue.

**Automatic compaction** is on unless you turn off **Auto compact** in
`/settings`. On a 200k-token window, a summary starts being written in the
background at about 110k tokens while the agent keeps working, and replaces
the older part of the conversation at about 170k (85%). You'll see
`Compacting in the background`, then `Summary ready · swaps in at 85%`, and
finally a line such as `● Context compacted · 170k → 82k tokens · 47s ·
background`. The thresholds scale with the window size.

**`/compact`** summarizes right away, between turns. It takes no instructions:
anything typed after it is sent as an ordinary message. To steer what summaries
keep, a `PreCompact` [hook](using-hooks.md) can add instructions.

What the model keeps after a compaction:

- your own recent messages, up to about 20,000 tokens of them
- the summary of everything else
- everything that happened after the compaction
- the system prompt, `AGENTS.md`, and the lists of skills, agents and secrets,
  which are sent fresh with every request

Older replies and tool output are replaced by the summary in the model's
context only. The transcript, **Ctrl+O** and the saved file keep everything,
and rewinding to a message from before the compaction brings the full context
back.

## The session scratchpad

Each session gets a scratch folder for the agent's temporary scripts, data
and notes, so they stay out of your project:
`$TMPDIR/alter-zero-<uid>/<session>/scratchpad/`, or under `/tmp` when `TMPDIR`
isn't set. Writing there never asks for approval, even in `manual` mode. Alter
Zero doesn't clean these folders up; your system's temporary-file cleanup
does. Set `ALTER_ZERO_SCRATCHPAD=0` to go without one, or
`ALTER_ZERO_SCRATCHPAD_DIR` to choose the folder.

## Related

- [Everyday use](everyday-use.md): interrupting, rewinding and steering.
- [Permissions and safety](permissions-and-safety.md#undo-file-changes-with-checkpoints):
  checkpoints, which make rewinding and resuming restore files too.
- [Connect a model](connecting-models.md#see-how-much-of-your-plan-is-left):
  `/usage` for subscription limits.
