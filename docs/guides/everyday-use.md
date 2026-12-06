# Everyday use

The habits that make working with the agent smooth: writing requests, pointing
at files, running your own commands, pasting screenshots, steering a turn
that's already running, handing the agent a goal to see through, and reviewing
what changed. Every key is listed in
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

## Let the agent work toward a goal

For a job that takes more than one turn, give the agent a goal instead of a
message:

```
/goal Make the importer idempotent and cover it with tests
```

The agent starts at once, and whenever a turn ends with the goal unfinished,
the next one starts on its own. Each goal turn opens with a line such as
`◎ Goal turn 2 of 20`, and the footer counts them: `goal 2/20`. It stops when
the agent has checked the work against every part of the objective and reports
it done (`◎ Goal achieved · 2 turns · 1m 46s`), or reports that it needs you
(`◎ Goal blocked · needs your input — /goal resume retries it`).

- Your messages still come first: one you send or queue runs before the next
  goal turn, and the goal carries on after it.
- **Esc** pauses the goal as well as the turn, and so does a failed request.
  Three goal turns in a row in which the agent runs no tool block it. If
  `/goal` started the conversation, there is no message of yours to rewind
  to, so a second **Esc** quits; `alter-zero --resume` brings the goal back
  paused.
- A goal gets 20 turns; **Goal turns** in `/settings` changes that for the
  next goal, and `0` means no limit. On the last one the agent wraps up: what
  is done, what remains, and the next step. `/goal resume` grants another
  budget.
- `/goal pause`, `/goal resume` and `/goal clear` work mid-turn too: the
  running turn finishes, and the change applies from its end. `/goal` on its
  own shows the goal's status, the turns and time it has used, and the
  objective.
- A new `/goal <objective>` replaces the old one. An objective is text of up
  to 4,000 characters; for more, put the details in a file and point the goal
  at it. An objective that is just `pause`, `resume`, `clear` or `status`
  needs `--` before it: `/goal -- clear`.
- A goal needs the agent's tools, since the agent uses one to say it is done:
  with **Tools** off in `/settings`, `/goal` will not start or resume one, and
  turning them off pauses a running goal.
- `/clear` drops the goal. A rewind or `/resume` brings it back, paused if it
  was running, so nothing starts until you type `/goal resume`.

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
**Ctrl+B** (the hint `ctrl+b to run in background` appears after three
seconds). The command keeps running, the agent carries on, and the footer
counts it as `· 1 shell`.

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
- `/quit`, or **Ctrl+C** on an empty composer, quits. Alter Zero prints the
  `alter-zero --resume` command that brings the conversation back.

## Related

- [Commands and keys](commands-and-keys.md): every command and key, by where
  you are.
- [Permissions and safety](permissions-and-safety.md): what the agent may do
  without asking.
- [Sessions: save, resume, rewind](saving-and-resuming.md): coming back to a
  conversation, and keeping a long one within the context window.
