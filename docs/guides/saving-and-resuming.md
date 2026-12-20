# Sessions: save, resume, rewind

Every conversation is saved as you go, so you can close the terminal and pick
up where you stopped. This page covers resuming, rewinding to an earlier
message, forking, starting fresh, and keeping a long conversation within the
model's context window.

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
az --resume 18ed75c49fd574ee-28d6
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
| Starting up, to continue the latest conversation in this directory | `az -c` |
| Starting up, choosing from a list | `az -r` |
| Starting up, with the id from the exit hint | `az -r 18ed75c49fd574ee-28d6` |

The `/resume` picker lists the conversations recorded in this directory, most
recently updated first, one line each: how long ago it was updated (or
started, when you sort by **Created**), then its title, the name it had on the
input box's top border ([Everyday use](everyday-use.md#the-conversations-title)).
A conversation without a title, or any conversation while **Thread title** is
off in `/settings`, shows its first message instead. When the list holds
conversations from more than one directory, each line also names its
directory before the title.

- Type to search. The search matches each conversation's title, its first
  message, its branch, the start of its id (from four characters), and the
  part of its directory that sets it apart from the others listed.
- **↑/↓** (or **Ctrl+P**/**Ctrl+N**) move, and **PgUp**/**PgDn** move a page.
- **Ctrl+O** switches to two lines per conversation, and back: the title
  (or first message), with its age, the directory it ran in if that isn't
  this one or you list **All**, and the git branch it began on underneath.
  The picker remembers your choice for the directory.
- **Ctrl+E** expands the highlighted conversation: its id, when it started and
  was last updated, its directory and branch, and the last few lines of the
  conversation. **Ctrl+E** again folds it.
- **Ctrl+T** shows the highlighted conversation from start to finish, as
  **Ctrl+O** shows the one you're in, opened where it left off. Scroll it with
  **↑/↓**, **PgUp**/**PgDn** and **Home**/**End**, and jump between messages
  with **←/→**. **Enter** resumes it; **Esc** goes back to the list.
- **Tab** and then **←/→** switch between this directory, this repository
  (**Repo**) and **All** directories, between **Active** and **Archived**
  conversations, and between sorting by **Updated** and **Created**. **Repo**
  is offered inside a git checkout: it lists the conversations from any
  directory of the repository and any of its worktrees. Conversations
  recorded by 0.22.0 or earlier don't name their repository, so **Repo**
  lists them only if they ran inside this checkout's folder.
- **Ctrl+A** archives the highlighted conversation, to keep the list short:
  its file moves to `~/.alter-zero/sessions/archived/`, the search line says
  which one went, and it's listed under **Archived** instead. There,
  **Ctrl+A** puts it back, and **Enter** puts it
  back and resumes it. A conversation that is open in another terminal can't
  be archived or put back until it's closed there. To archive the
  conversation you're in, use [`/archive`](#archive-the-conversation).
- **Enter** resumes. **Esc** clears the search and keeps your place, then closes
  the picker.

`/resume` works between turns, not while one is running. The picker reads the
200 most recent conversations, and as many archived ones. It can't delete
one; to do that, delete its file. `-c` and `-r` with an id don't find an
archived conversation; put it back first, or give `-r` its file's path.

`-r` also accepts a unique start of an id, or a session file's path. To send a
message straight into the conversation you reopen, add it after the id. `-r`
takes the word after it as the id, so `az -r "fix the bug"` looks for a
session with that id:

```bash
az -c "now update the changelog"
az -r 18ed75c49fd574ee-28d6 "where did we leave the migration?"
```

What a resumed conversation brings back:

- The whole conversation, on screen and in the model's context. New turns are
  added to the same file.
- The conversation's [goal](everyday-use.md#set-a-goal), including its
  time and token counts. Reopening a conversation never starts work by
  itself. For active, paused, stalled or usage-limited goals, choose
  **Resume goal** to continue or press **Esc** to leave work stopped.
  If you supply a new prompt on the command line, work stays paused
  and your prompt runs without that question. You can run `/goal resume`
  later. A fork gets an independent copy.
- The model, thinking level and speed tier it was using, even if this
  directory now uses another. `ALTER_ZERO_PROVIDER` or `ALTER_ZERO_MODEL` in
  the environment win over it. If its provider is no longer signed in, you're
  told to run `/login`, and the session continues on the current model.
- With checkpoints on, your files as the session left them. That restore
  overwrites anything changed since, so see
  [checkpoints](permissions-and-safety.md#undo-file-changes-with-checkpoints)
  first.

Resuming doesn't change directory. Start Alter Zero in the project the
conversation belongs to.

### A conversation open in another terminal

A conversation is open in one Alter Zero at a time. If you resume one that is
still running in another terminal (`-c` picks the newest conversation, which
is often that one), you see it read-only, with this notice where the composer
was:

```
  🔒  This conversation is open in another app                      r to retry
      Close it there and press R to continue here.

  r retry · f fork · n new chat · esc other chats · q quit
```

| Key | What it does |
| --- | --- |
| **r** | Try again. Once you've closed the conversation in the other terminal, it opens here, with any turns added there since. Until then the notice stays and says *Still open in another app* |
| **f** | Fork it: continue here in a new conversation that starts as a copy. The other terminal keeps the original |
| **n** | Leave it to the other terminal and start a new, empty conversation here, as `/clear` does |
| **Esc** | Pick another conversation from `/resume` |
| **q**, **Ctrl+C** | Quit |

Nothing is sent, changed or saved while the notice is up. A message given on
the command line (`az -c "now update the changelog"`) waits in the
composer until the conversation opens here, or until **n** starts a new one
to send it in. A headless run (`-p`) can't wait, so it stops with an error
naming the conversation instead.

## Catch up with a recap

Between turns in the main conversation, type `/recap` on its own and
press **Enter**. In a subagent's view, press **Esc** on an empty composer
to return to the main conversation first.

You can keep typing while the dot in `● Recapping…` blinks. A blank
line separates it from the composer when space permits.
A new message, shell command, `/compact` or follow-up turn cancels
the pending recap. A brief notice explains why unless the new turn
has other feedback to show.

The **Recap** summarizes the task, recent progress and any blockers.
If you stopped a turn, the model can flag unfinished work even after
you reopen the conversation. **Next** appears for an open question,
an agreed step or a known way past a blocker.

A short note can accompany the summary. If the model takes the answer
back in that note, you may see `invalid model response`.

The recap stays in the saved transcript (**Ctrl+O**) and leaves the model's
context unchanged. To free up space, use [`/compact`](#keep-a-long-conversation-going).

### Choose a recap model

Each recap uses a separate request to your current model by default and
can count toward your usage. To use a faster or cheaper model for recaps
alone, set `ALTER_ZERO_RECAP_MODEL` to a model ID from the same provider
before starting Alter Zero. This applies to both manual and automatic
recaps for that run.

If you turned thinking off, a recap on the current model keeps it off.
A different recap model uses its own defaults. The request keeps provider
sampling and thinking settings, including local template switches such
as `enable_thinking`. OpenRouter Chat requests keep `top_a` and
`transforms`, even when you set `transforms` to `[]` to disable them.
Responses requests keep `text.verbosity`. Only [selected provider fields](../slash-commands/recap.md#what-the-model-receives)
pass through so the recap can use its own instructions and conversation excerpt.

The request includes text from up to eight recent exchanges and any
unanswered request. It skips tool output, images and reasoning. The
model has no tools for this request. The offline demo quotes the latest
exchange locally.

If a temporary error interrupts `/recap`, Alter Zero retries up to the
**Error retry** count in `/settings`. All attempts share a three-minute
limit. If the request still fails, a message above the composer explains
[what went wrong](troubleshooting.md#recap-failed).

### Automatic recaps

Automatic recaps are on by default. If your terminal reports focus
changes, Alter Zero can prepare a recap after the terminal has been out
of focus and the main conversation idle for 30 minutes. A turn finishing
while you're away restarts the wait. You need three successful turns in
the conversation and at least two since the last recap of either kind.

Automatic recaps pause while you view a subagent. Returning to the
terminal, pressing a key or pasting cancels a pending automatic recap.
For a temporary failure, Alter Zero silently tries once more after
30 seconds if you're still away. If the provider filters the reply,
the model declines or the request hits a size or token limit, automatic
work stops. You can still run `/recap` yourself.

To use only `/recap`, turn off **Automatic recaps** in `/settings` for this
directory or set `ALTER_ZERO_AUTO_RECAP=0` for one run.

## Rewind to an earlier message

**Esc Esc** on an empty composer takes back a message and everything after it
([how](everyday-use.md#rewind-to-an-earlier-message)). The message returns to
the composer, the agent forgets the removed part, and the saved file is
rewritten to match. Files on disk only go back with it when checkpoints are on.

## Fork a conversation

`/fork` lets you try another direction without losing the one you're in. You
carry on in a copy: a new conversation, with a session id of its own, that
starts with everything said so far. Nothing on screen changes, and *Forked into
a new conversation* confirms it. The original stays as it was when you forked,
and `/resume` brings it back.

The fork keeps what the conversation had: its model, its task list, and any
shells or agents still running, which report to the fork. With checkpoints on,
rewinding in the fork can still take your files back to a turn before it.

`/fork` works between turns, once you've sent a message. The two conversations
start with the same message, so the `/resume` picker shows the same preview for
both; the one you used last is listed first.

## Work in a separate worktree

`/worktree` moves the session into another checkout of the same git
repository, a git worktree, so two lines of work can go on side by side: the
agent can try something in one while your own checkout stays exactly as it was.
It opens a menu:

- **Continue this conversation** makes a new worktree and carries the
  conversation on there. The original stays saved where it was, and `/resume`
  there brings it back.
- **Start a new conversation** makes a new worktree and starts empty in it.
- **Browse worktrees** lists every checkout of the repository. Pick one to
  continue the conversation there, resume the latest conversation saved in it,
  start a new one there, copy its path, or remove it.

A new worktree checks out the commit you're on, with a detached HEAD, so
changes you haven't committed stay in your checkout; the menu says how many
there are. Run `git switch -c <name>` in the worktree when the work deserves a
branch. New worktrees go under `~/.alter-zero/worktrees` (set
`ALTER_ZERO_WORKTREES_DIR` to keep them elsewhere), and the session lands in
the same subdirectory you were in. Making one runs your git hooks and filters,
Git LFS included, as `git worktree add` would, and **Esc** or quitting cancels
it and removes what it made. They run without your terminal, so one that would
ask for something there, such as ssh wanting a key's passphrase for an LFS
download, fails instead: load the key into your ssh agent first.

After a switch the screen is redrawn with the new directory in the banner, and
a note tells the agent where it is now and where it was. What you saved for the
directory you started in, such as settings, permission rules and the model,
comes with you, along with the permission mode you picked with **Shift+Tab**.
The checkout's own hooks and MCP servers ask to be trusted again, since they
are other files. When you quit, the resume command Alter Zero prints starts
with `-C` and the worktree's path, since your shell is still where you
started.

**Remove** asks first, with Cancel as the default. It runs
`git worktree remove`, so git refuses a worktree with uncommitted or untracked
files and says so; ignored files, such as build output, go with it. The
repository's main checkout, and the one the session is in, can't be removed.

`/worktree` works between turns, but not while a background shell or a
subagent is running, since those run in the current checkout: stop them, or
let them finish, first.

## Start fresh

`/clear` starts a new conversation in a new file. The old one is kept and stays
in `/resume`. Your model, permission mode, rules and input history carry over.

## Archive the conversation

`/archive` starts fresh as `/clear` does, but puts the old conversation away:
its file moves to `~/.alter-zero/sessions/archived/`, and `/resume` lists it
under **Archived** instead of with the others. *Conversation archived — restore
it from /resume* confirms it.

It asks first. **No, don't archive** is highlighted, so **Enter** or **Esc**
keeps the conversation; **↓** and **Enter**, or **2**, archives it. While a
turn runs, the question says that archiving stops it, as `/clear` would.

To bring an archived conversation back, open `/resume`, switch to
**Archived**, and press **Enter** to put it back and resume it, or **Ctrl+A**
to only put it back. `/archive` works once you've sent a message; before that
there is *Nothing to archive*.

## See what fills the context

Every model reads a limited amount of text at once, its context window. Each
request carries the system prompt, your project instructions, the tools on
offer, and the conversation so far.

The footer's top row shows how full the window is at its right edge, for
example `▰▰▱▱▱▱▱▱ 48.2k/200k (24%)`. It turns amber from 75%, and red as
automatic compaction approaches.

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

Each launch gets a scratch folder for the agent's temporary scripts, data and
notes, so they stay out of your project:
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
