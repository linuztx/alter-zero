# Everyday use

The habits that make working with the agent smooth: writing requests, pointing
at files, running your own commands, pasting screenshots, steering a turn
that's already running, and reviewing what changed. Every key is listed in
[Commands and keys](commands-and-keys.md); this page shows when to reach for
them.

## Write a request

Type in the composer and press **Enter** to send. To start a new line instead,
press **Shift+Enter**, **Alt+Enter** or **Ctrl+J**. Shift+Enter needs a
terminal that reports it, such as kitty or Ghostty; Ctrl+J works in every
terminal.

The composer edits like a shell prompt: **Ctrl+A** and **Ctrl+E** jump to the
start and end of the line, **Alt+B** and **Alt+F** move by word, **Ctrl+W**
deletes the word before the cursor, and **Ctrl+U** and **Ctrl+K** delete to the
start or end of the line.

A paste longer than 1,000 characters shows as a placeholder such as
`[Pasted Content 4210 chars]`, so a log or a stack trace doesn't bury what you
type around it. The whole text is sent, and one **Backspace** removes the
whole paste.

**↑** and **↓** on an empty composer bring back earlier messages, and **Ctrl+R**
searches them as you type. The history is shared by all your sessions and
folders.

## Point at files with `@`

Type `@` followed by part of a file name. A picker lists matching files and
folders under the working directory; **↑/↓** choose and **Tab** or **Enter**
inserts the path:

```text
❯ Why does @src/parser/lexer.rs reject tabs?
```

The path is plain text in your message. Nothing is attached: the agent reads
the file itself if it needs to. The picker skips hidden files and folders and
anything inside `node_modules` or `target`, and it doesn't read `.gitignore`.

## Ask for a skill with `$`

Type `$` to list your enabled skills and pick one, for example
`$web-search what changed in the latest Rust release?`. The agent is pointed
at that skill and loads its instructions before it starts. [Skills](using-skills.md) covers the
built-in ones and writing your own.

## Run a command yourself with `!`

Start a line with `!` to run a shell command without involving the model. The
prompt turns red and the footer shows `Shell mode`:

```text
! git log --oneline -5
```

The command runs in the working directory with `sh -c` on Linux and macOS,
or with Windows PowerShell on a native Windows build. Its output appears in the
conversation. The agent sees it along with your next message, so `!npm test`
followed by "fix what failed" works.

On Windows, try `!Get-ChildItem`. The agent also uses PowerShell instead of
Bash. It can wait on or stop background jobs, but it can't type into a Windows
child process; use a separate terminal for prompts, REPLs and full-screen tools.

The command has no terminal input, so programs that prompt, such as `sudo` or
an `ssh` password, fail at once. Run those in another terminal. **Backspace**
or **Esc** on an empty `!` line leaves shell mode.

## Paste a screenshot

Copy an image and press **Ctrl+V** in the composer (**Alt+V** and
**Ctrl+Alt+V** work too, for terminals that keep Ctrl+V for themselves). It
appears as `[Image #1]`, and the picture is shown under your message once you
send it.

- On macOS, use **Ctrl+V**: Cmd+V belongs to the terminal's own Paste menu.
- A file copied in your file manager pastes as that image.
- No clipboard tools need installing, but there must be a desktop clipboard to
  read. Over SSH or inside a container there usually isn't one: save the image
  somewhere the agent can reach and ask it to read that path instead.
- The model must accept images. If it can't, Alter Zero warns you when you
  paste, and you can switch models with `/model`.

Pictures are drawn as real images in kitty, Ghostty, iTerm2, WezTerm and other
terminals that support an image protocol, and as coloured block characters
everywhere else. To get real images inside tmux, see
[Troubleshooting](troubleshooting.md).

## Steer the agent while it works

You can keep typing while a turn runs:

- **Enter** hands your message to the running turn. It waits above the
  composer and reaches the agent after its current step, so "use the helper in
  `utils.ts` instead" lands before the next file is written.
- **Tab** queues your message as the next turn instead, to run once this one
  finishes.
- **Alt+↑** on an empty composer pulls the last queued message back so you can
  edit it.
- **Esc** interrupts the turn. The partial reply stays, any running tool call
  is marked `Interrupted by user`, and the next queued message, if any, starts
  straight away. If you interrupt before anything happened, your message comes
  back to the composer.

Slash commands run at once, even mid-turn: `/model`, `/effort`, **Ctrl+T** and
**Shift+Tab** take effect from the agent's next request.

## Keep the agent working toward a goal

For work that takes more than one turn, give the agent a goal:

```
/goal Port the upload client to the new API, with its tests passing
```

The agent starts at once and keeps going on its own, turn after turn, until
it has checked its work against the objective and marks the goal achieved.
While it works, the status line shows `Pursuing goal` and how long it has been
at it.

Type `/goal` and a space to see the controls; **Tab** completes the
highlighted one:

- `/goal pause` stops new turns; the one running finishes. `/goal resume`
  picks the goal back up.
- `/goal edit` changes the objective and keeps what the goal has used so far.
- `/goal clear` removes the goal.
- `/goal` on its own shows the goal, the time and tokens it has used, and the
  controls that apply.

**Esc** while the agent works stops the turn and pauses the goal. A new goal
over one that isn't finished asks before it replaces it. If the agent gets
stuck, because a turn fails or three turns in a row do nothing, the goal stops
and reads `Goal stalled (/goal resume)`. To cap what a goal may spend, ask the
agent to set the goal for you with a token budget instead of typing `/goal`.

The goal is saved with the conversation. `/resume`, `--continue` and
`--resume` bring it back paused, so nothing runs until you type
`/goal resume`.

## Rewind to an earlier message

To take back a message, and everything after it, press **Esc** twice on an
empty composer. The first press shows `esc again to edit previous message`; the
second opens the transcript with your last message highlighted.

- **Esc** or **←** moves to an older message, **→** to a newer one.
- **Enter** rewinds to the highlighted message: it and everything after it are
  removed, and its text returns to the composer to edit and send again.
- **q** cancels.

The agent forgets the removed part of the conversation, but **files on disk are
not changed**. To have a rewind put your files back too, turn on checkpoints:
see [Permissions and safety](permissions-and-safety.md#undo-file-changes-with-checkpoints).

## Look closer at what happened

The conversation keeps tool calls short: a run of reads, searches and commands
folds into one line such as
`Read 1 file, listed 1 directory (ctrl+o to expand)`, and long output is cut
after a few lines.

- **Ctrl+O** opens the full transcript with every call and its whole output.
  **↑/↓** scroll, **←/→** jump between entries, and **q** closes it.
- **Ctrl+D** shows exactly what is sent to the model. **Tab** switches to what
  the `auto` mode reviewer sees.
- `/context` breaks down what fills the context window
  ([Sessions](saving-and-resuming.md#see-what-fills-the-context)).
- **Verbose output** in `/settings` gives every call its own cell, and
  **Hide thinking** collapses the model's reasoning.

Finished output is part of your terminal's own scrollback, so scroll it with
your terminal as usual.

## Run things in the background

A long command doesn't have to hold up the conversation. While it runs, press
**Ctrl+B**. After three seconds the command shows `ctrl+b to run in background`
on the same row if there's room; the shortcut works right away, even if the
hint is hidden. The command keeps running, the agent carries on, and the
footer counts it as `· 1 shell`.

- **↓** on an empty composer highlights that count, and **Enter** opens the
  list. Pick a shell to see its live output; **x** stops it.
- When it finishes, a line such as
  `● Background command "Run the dev server" completed (exit code 0)` says so,
  and the agent is told.
- **Ctrl+B** also sends a running group of subagents to the background.
- Background shells end when you quit or run `/clear`.

## Answer the agent's questions

Sometimes the agent stops to ask, with a few options to choose from. Use **↑/↓**
and **Enter** to answer, **Tab** to move between questions, or pick
**Type something.** to answer in your own words. **Esc** declines. A question
nobody answers times out after 10 minutes; change that with **Ask timeout** in
`/settings`.

## Follow its progress

While a turn runs, the status line above the composer shows how long it has
been working, the tokens moving each way, and `esc to interrupt`. Multi-step
work gets a checklist under it: `◼` marks the step in progress, `◻` the steps
waiting, and `✔` the finished ones. A tip may appear after a few seconds; turn
those off with **Show tips** in `/settings`.

## The conversation's title

After each message you send, the model is asked for a short title, beside the
turn, and it appears on the input box's top border:

```
──────────────────────────────────────── Current world chess champion ─
❯
───────────────────────────────────────────────────────────────────────
```

The title stays while you stay on the subject and changes when you move to
something else. One too long for half the border is cut short with `…`.
`/clear` and a rewind start over without one. The title is saved with the
conversation, so `--continue`, `--resume` and `/resume` bring it back, and
`/fork` keeps it. The `/resume` picker lists each conversation under its
title, and still finds it when you search for what you first asked
([Sessions](saving-and-resuming.md#resume-a-conversation)). In an agent's view
the border names that agent instead.

Each title is a small extra request to your model, which GitHub Copilot does
not bill as a premium request. Turn titles off with
**Thread title** in `/settings`, or name a cheaper model from the same provider
with `ALTER_ZERO_THREAD_TITLE_MODEL`. While titles are off, `/resume` lists
conversations by their first message.

## Review and share the work

- `/diff` opens your Git changes, staged, unstaged and untracked, in a
  full-screen viewer. **1**–**4** filter them, **/** searches file names,
  **[** and **]** move between files, **n** and **N** between hunks, and **q**
  closes it. It only reads; it never stages or changes anything.
- `/copy` copies the agent's last reply as Markdown. It reaches your clipboard
  over SSH and inside tmux too.
- `/export` copies the whole conversation as plain text, or saves it as
  `conversation-YYYY-MM-DD-HHMMSS.txt` in the working directory.
- Links in replies are clickable in terminals that support it, and so is the
  file path in a `Read`, `Write` or `Edit` header.

## Start over or stop

- `/clear` empties the conversation and starts a new saved session. The old one
  stays available in `/resume`. It also stops background shells and subagents,
  but keeps your draft, your input history, the model and the permission mode.
- `/archive` starts over the same way once you confirm, and files the old
  conversation under **Archived** in `/resume`
  ([more](saving-and-resuming.md#archive-the-conversation)).
- `/quit`, or **Ctrl+C** on an empty composer, quits. Alter Zero prints the
  `az --resume` command that brings the conversation back.

## Related

- [Commands and keys](commands-and-keys.md): every command and key, by where
  you are.
- [Permissions and safety](permissions-and-safety.md): what the agent may do
  without asking.
- [Sessions: save, resume, rewind](saving-and-resuming.md): coming back to a
  conversation, and keeping a long one within the context window.
