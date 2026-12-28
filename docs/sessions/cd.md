# /cd — move the session to another directory

`/cd <path>` moves the session into another directory without quitting and
launching again. The conversation comes along, so a question that turns out
to belong in another project, or deeper in this one, carries on there.

`/worktree` (`docs/sessions/worktree.md`) is the same move into another
checkout of the repository, which it can also make. `-C` (`docs/cli/cli.md`)
is the same directory chosen at launch.

## What the user sees

| Typed | Goes to |
| --- | --- |
| `/cd ~/dev/api` | that directory |
| `/cd src`, `/cd ../api` | a path from the session's directory |
| `/cd` | the home directory |
| `/cd -` | the directory the session was in before |

Everything after the command is one path, so a name with spaces needs no
quotes: `/cd ~/My Project`. A path in quotes, or with its spaces escaped, is
read too. That is how a folder dropped on the terminal arrives. A directory
called `-` or `~` is `./-` or `./~`.

In the palette, `/cd` typed in full and Enter goes home, as it does in a
shell. Picked from the list before it is typed in full, it is written into
the box as `/cd `, ready for a path: whoever picks **Change the working
directory** from a list means to say where. Tab always writes it in.

### The directories under the path

Once a space follows the command, the directories the path can go on to are
listed under the box, in the palette's band, as `/goal`'s controls are:

```text
❯ /cd ../a
─────────────
  api/
  app/
  (0/2)
```

- **Typing** narrows them by their first letters, whatever their case. Each
  `/` lists the next folder. Hidden ones appear once the name begins with a
  dot, and links to directories are listed as what they lead to.
- **Tab** writes in the first one and goes on into it. `..` and `~` are gone
  into the same way.
- **↑/↓** and Ctrl+P/N pick a row, wrapping at the ends. Tab then writes that
  one in, and Enter goes there.
- **Enter** with no row picked goes where the path says, so `/cd ` and Enter
  still goes home.
- **Esc** puts the band away until the next edit.

The band is there while the caret is at the end of the path. It closes where
no directory goes on from what is typed, and gives way to a recalled command,
to Ctrl+R, and to the `@` and `$` pickers. It works while a turn runs, so the
command can be ready by the time the turn is over.

### Where it lands

The screen is then rebuilt with the banner on top, naming the new directory.
The conversation follows, with a cyan notice at its end that the model reads
too:

```text
Working directory changed to /home/me/dev/api. Paths and command output above
refer to the previous working directory, /home/me/dev/app.
```

Before the user has said anything there is no conversation to bring. A new
one opens there, and a toast says so (`Working directory changed to
~/dev/api`).

What can't happen is said in a toast, and the command stays in the box to be
corrected or sent later:

| Toast | When |
| --- | --- |
| `Can't change directory: no directory at ~/dev/nope` | nothing is there, or a file is |
| `Can't change directory: no permission to enter ~/private` | the directory can't be entered |
| `Can't change directory: no home directory is set` | `~` is asked for and there is none |
| `Can't change directory: no previous directory yet` | `/cd -` before the first move |
| `/cd is disabled while a task is in progress` | a turn is running |
| `/cd is disabled while background shells or agents are running` | one is |
| `/cd is disabled while MCP tasks are running` | an MCP server runs a task |

`Already in ~/dev/app` answers a path that leads back to the directory the
session is in. Nothing restarts, and the command leaves the box.

A directory on a network share can be slow to answer, and never does while its
server is gone. After 400 ms the strip says that the move is under way:

```text
● Changing directory… (esc to interrupt)

──────────────────────
❯ /cd ~/share/photos
──────────────────────
```

The session goes there once the directory answers, if the command is still in
the box as it was sent. An edit calls the move off, and so do **Esc**, which
leaves the command in the box, and **Ctrl+C**, which clears it. The directory
answering later then changes nothing.

## What codex does (findings)

Checked against `openai/codex` `codex-rs/tui`:

- **`/cd`** is `SlashCommand::Cd` (`src/slash_command.rs`), "change the
  current working directory". The rest of the line is one path, read against
  the session's directory, with `~` expanded. A bare `/cd` is `/cd ~`
  (`src/chatwidget/slash_dispatch.rs`).
- **It needs an idle session**: no turn, no queued message, no background
  terminal, no running agent (`src/chatwidget/working_directory.rs`). A
  refusal keeps the draft.
- **A conversation is forked into the new directory**, and one without
  history is replaced by a new one there (`src/app/working_directory.rs`).
  The configuration is loaded again for the directory. A fork keeps the
  permissions it had, and a new conversation starts on the directory's own.
  A directory whose trust was never decided is asked about first.

This is that command. `/cd -`, the directories listed under the path, the
notice the model reads and the rules below for what a directory remembers are
this app's: codex takes the path as it is typed.

## Decisions

### It is /worktree's switch

The directory decides about fifteen things at startup, from the system
prompt's `CWD` line to the hooks, the MCP servers and the checkpoint store.
So a move ends the session and starts it again in the new directory, in the
same process and on the same screen, as `/worktree` does
(`docs/sessions/worktree.md` *The session restarts in the new directory*).
What crosses, how the conversation is forked and what its hooks are told are
the same there and here, and live in one module (`src/tui/switch.rs`).

Everything that can fail is checked before the session ends: the path is
resolved, is a directory, and can be entered. A move that is refused leaves
the session untouched.

### Reading the path

The path is tried exactly as typed first. Only when no directory has that
name is it read as a shell would read one word, with its quotes and its
backslash escapes taken off. A directory whose name really holds a quote or a
backslash is therefore still reached by typing it. On Windows a backslash
separates folders and is never an escape.

`..` is left to the filesystem. Read lexically, it would be wrong where the
directory it leaves is a symbolic link. The session then runs in the resolved
directory, which is also what a launch there reports. Windows is the
exception: its resolved form, `\\?\C:\…`, is one that many programs refuse,
so there the path is only made absolute.

### No directory is marked until the user picks one

The other choices listed under the box open with the first one marked, because
Enter or Tab takes it. Here what is typed is often a directory already, with
others under it or beside it: `/cd src/` lists `src/app/`, and `/cd src` lists
`src-gen/` too. A marked row would either be where Enter goes, which would send
`/cd src/` into `src/app`, or it would not, and mislead. So a row is marked
only once ↑/↓ have picked it, the counter reads 0 until then, and what is
marked is always where Enter goes. An edit lets go of the pick, since it
changes the path.

### Each folder is read once, off the loop

The folder the path has reached is read on a thread of its own
(`Session::read_cd_folder`), so a disk that is slow to answer holds up neither
the keys nor the `@` picker's worker. The names are kept while the path stays
in that folder, and typing filters them without reading again. The answer
comes back on a channel that belongs to the read, as a recap's does, so a
folder the path has left has nowhere to answer, and a session with no `/cd` in
its box holds nothing for one. Until the next folder is read the band keeps
its rows, and takes no pick from them, rather than close and open again.

At most 10,000 directories are listed from one folder, and the count then says
that there are more (`(0/10000+)`), as the `@` picker's does. A name that
would not mean itself once written into the path is left out: `~`, one that
begins with a space, and one with control characters.

### The directory is looked at off the loop

Whether a directory is there, can be entered and is in the same repository
takes a dozen reads. A healthy disk answers them all in about a millisecond. A
share whose server is gone answers none of them until it is back, and an app
that waits with it takes no key and draws no frame, then makes a move nobody
wants any more. So a thread of its own looks (`Session::change_directory`),
and the session moves when it answers (`Session::on_cd_reached`). What needs no
disk to say, that there is no home directory or nothing to go back to, is said
at once.

- **The command stands while the box holds it as it was sent**
  (`App::cd_stands`), and its answer counts only then. An edit lets go of it
  for good: written again, it still has to be sent. Enter on one that stands
  asks nothing twice. The answer comes back on a channel that belongs to the
  look, as a folder's does, so once another `/cd` is sent the one before it
  has nowhere to answer.
- **What is typed right behind the command is for wherever it leads**, as it is
  behind a shell's `cd`. The command is in the box until the directory
  answers, so a key taken before that would edit it: the next message would
  end up in the path, and the move would be off. The look therefore has a head
  start of 400 ms (`CD_HEAD_START`), in which the loop leaves the keys in the
  terminal (`Session::keys_from`). `/worktree`'s read has the same one
  (`docs/sessions/worktree.md` *The page waits for the read*). Past it the
  disk is slow, so the row appears and the keys come first again.
- **The gates are asked again** with the answer, since a slow one leaves time
  for something to start.
- **The answer waits for the box** while Ctrl+O, Ctrl+D or Ctrl+R has the
  screen or the keys (`App::cd_can_land`), rather than take the session away
  from what is being read.

The row is the recap's (`docs/slash-commands/recap.md`) with the key that
stops it: the `?` list, which names that key for a recap, doesn't open over a
draft. The rest of the move is a launch in the new directory, and waits for its
disk as any launch does.

### What a move waits for

The working directory belongs to the whole process, so nothing that resolves
a relative path may be running when it changes. `/cd` waits for what
`/worktree` waits for: the turn, the background shells, the subagents and the
tasks MCP servers run (`docs/extensions/mcp-tasks.md`), whose results the
servers started anew would not have. Stopping them is the user's to decide.

A `/cd` typed while a turn runs is still a command. Enter says why it has to
wait, and so does Tab where it has nothing to write in, and neither hands the
text to the model as a message.

### The conversation comes along

It is carried whenever the user has said something in it, by the rule `/fork`
goes by (`session::preview_of`), into a file of its own recorded in the new
directory. The one left behind stays whole, under the directory it ran in.
`/worktree` asks whether to continue or to start fresh, since a new checkout
is often for new work. `/cd` doesn't ask: `/clear` starts fresh in either
directory.

### Which project's choices apply

Settings, permission rules, the `/model` choice, the looks, and the skills,
plugins and MCP servers a user turned off are kept per directory
(`docs/config/per-directory-state.md`), under the directory the session's work
in the project began in (`Session::started_in`).

- **A move within the repository keeps that key**: into a subdirectory, up to
  the top, or into another worktree. It is the same project, and a user who
  has allowed `cargo test` should not be asked again for having moved into
  `src/`.
- **Any other move takes up the new directory's own**, as a launch there
  would. Keeping the old key would let commands allowed in one project run
  unasked in another, and would save a setting changed in the new project
  under the old one.
- **Going back takes up the key the session had there.** From a worktree out
  to another project and back with `/cd -`, the worktree is the project's
  again rather than a directory nobody has set up.

**The repository says which checkouts are its own**, not the checkout
(`git_info::same_repository`). A folder someone else made, an unpacked archive
for one, can hold a `.git` that names any repository. Believed, it would take
the project's mode and allowed commands into a folder whose `AGENTS.md` its
author wrote. What the repository itself holds doesn't come with a folder: the
main checkout is the one its git directory lies in, and `git worktree add`
leaves the path of each linked worktree in there. Both are read from files,
without running git.

A checkout that its repository has no record of is a project by itself. That is
the main one where the git directory is kept elsewhere: a submodule's, or one
made with `--separate-git-dir`. A move inside it keeps the key, and a move
between it and its linked worktrees doesn't.

A conversation that comes along keeps the model its file names, as a resumed
one does (`docs/sessions/session-model.md`), so the saved `/model` choice only
decides for a new one.

What is read from disk always comes from the new directory: its `AGENTS.md`,
its skills and agents, its `.alter-zero/` layer. Hooks and MCP servers that
were never reviewed there go through the startup review as the session lands
(`docs/config/config-review.md`).

### The permission mode is never loosened for a conversation

Within the project the mode the user cycled to stays. In another project:

- A **new** conversation starts in the mode a launch there would: the run's
  `--permission-mode`, else the mode saved for the directory, else auto.
- A conversation that **comes along** keeps its mode unless that launch would
  start in a stricter one, which then wins. Master mode allowed for one
  project does not follow the conversation into a project kept on manual, and
  a conversation held to manual is not let loose by moving it.

The mode carried is the run's and is saved for neither directory, as a
`/worktree` switch's is not.

In auto mode what the user asked for is what clears a command, so the reviewer
is told of the move too, at the same point of the conversation
(`docs/tools/permissions.md` *The session so far*). "Run deploy.sh", said in
the old directory, doesn't clear the new one's.

### Going back

Every move remembers the directory it left, `/worktree`'s included, so
`/cd -` also leaves a worktree. Twice returns to where it began, as in a
shell. It is remembered for the run. After a restart there is none.

### What the input history keeps

A `/cd` with a path is recorded once it has gone through, so ↑ and Ctrl+R
bring it back in any later session. A bare `/cd` is not, like the palette's
other commands.

## Code

| Piece | Where |
| --- | --- |
| What a typed path names: `~`, `-`, a relative path, quotes and escapes; which directories go on from it | `src/cd.rs` (pure) |
| The command in the composer: its keys, its gates, how long it stands, the band's state, the draft it keeps or takes | `src/app/cd.rs` (pure), its row in `src/app/commands.rs` |
| The band's rows | `src/ui/menu.rs` (`directory_lines`) |
| The row of a directory slow to answer | `src/ui/live.rs` (`changing_directory_lines`) |
| Reading a folder and looking at a directory, each on a thread; the project it is in, and the move | `src/tui/cd.rs` |
| What the keys and the answer wait for | `src/tui/event_loop.rs` (`drive`) |
| Ending one session and starting the next, and the permission mode it starts in | `src/tui/switch.rs`, `src/tui/event_loop.rs` (`run`) |
| The notice, one sentence with `/worktree`'s | `src/app/worktree.rs` (`moved_notice`) |

## Tests

- `cd::tests`: where each form goes, the literal path tried before its
  unquoted reading, no home and no previous directory; which names go on from
  what is typed, and which can be written in.
- `app::tests::cd`: the palette row, the gates, the keys mid-turn and in an
  agent's view, and the draft kept by a refusal and taken by a move; how long
  a command sent stands, what lets go of it and what holds its answer up; the
  band as the path is typed, its keys, and an answer for a folder the path has
  left dropped.
- `ui::tests::menu`: the band's rows, its counter, its window and its widths.
- `ui::tests::live`, `ui::tests::animation` and `ui::tests::blink`: when the
  row of a slow directory appears, its widths, its blink and the frames it
  books.
- `permission::tests`: the stricter of two modes.
- `tui::git_info::tests` (`cargo test --bin alter-zero`): the checkouts that a
  repository has on record, and the folders that only say they are one of them.
- `tui::cd::tests` and `tui::switch::tests` (the same run):
  the directories read from a folder; a missing directory, a file and one that
  can't be entered refused in words; a symbolic link followed; a slow disk
  asked off the loop, and how long a key waits for it; which key a move keeps;
  the mode it lands in.
- Smoke phase 214 (`scripts/smoke/phases/214-cd.sh`) is refused while a turn
  runs, then moves the conversation into a subdirectory of its repository, out
  into a directory whose name has a space and whose `.git` says that it is the
  repository's, picked from the band, and back with `/cd -`, the next message
  typed right behind it. It checks the footer, the notice, each copy's file and
  the original's, that a path that isn't there leaves the command in the box,
  that a `!` command runs in the new directory, the input history and the exit
  hint. A setting and the permission mode follow the session within the
  repository; out of it the directory's own setting and stricter mode apply,
  and going back doesn't loosen the mode. Last, a bare `/cd` goes home before
  anything is said, and there a path completed with Tab is followed, both in
  the run's `--permission-mode`.
- Smoke phase 215 (`scripts/smoke/phases/215-deadshare.sh`) moves to a share
  whose server is gone, which a library loaded ahead of libc stands in for (so
  on Linux only, with a C compiler). A letter typed and Esc each let go of the
  move, the server coming back then moves nothing, and an answer that arrives
  under the transcript waits for it to close.
