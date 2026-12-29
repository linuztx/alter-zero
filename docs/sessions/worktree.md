# /worktree — work in a separate checkout of the repository

`/worktree` moves the session into another checkout of the same git
repository. It can make a new checkout or switch to one that already exists,
and it can bring the conversation along or start a fresh one there. The
original checkout is left exactly as it was, so two lines of work can go on
side by side without stashing, and an agent can try something risky where it
can't disturb the tree the user is editing.

A checkout here is a git worktree (`git worktree add`): a second working
directory that shares the repository's history and objects. The new ones
`/worktree` makes live under the config home, so they stay out of the user's
project folders.

`/cd` (`docs/sessions/cd.md`) moves the session into any directory by the same
switch. Everything below about what a switch ends, builds and carries is true
of both.

## What the user sees

`/worktree` takes no argument. It opens a page in place of the composer, the
way `/export` and `/resume` do (`docs/architecture/view-flow.md`). The
repository is read first. That takes a few milliseconds, and the composer
stays until it is done; only a read still going after 400 ms gets a page of
its own, `Reading the repository…`, that Esc closes (*The page waits for the
read*, below). Then:

```text
 Worktrees
 ~/dev/app · main at 3f2c1d9
 A new worktree checks out 3f2c1d9 with a detached HEAD. The uncommitted
 changes here (2 files) stay here.
 ❯ 1. Continue this conversation
   2. Start a new conversation
   3. Browse worktrees
 Makes the worktree and carries this conversation into it. It stays saved here too.
 ↑↓ navigate  enter select  esc close
```

- **Continue this conversation** makes a new worktree and carries on with this
  conversation there. Before the first message there is nothing to carry: the
  row is dimmed (`nothing to continue yet`) and the highlight starts on the
  next one.
- **Start a new conversation** makes a new worktree and starts empty there.
- **Browse worktrees** lists every checkout of the repository.

The line under the header spells out the one thing that surprises people: a
new worktree is checked out at the commit HEAD names, so changes that are not
committed stay in the checkout they were made in. With nothing uncommitted only
its first sentence is shown. The line under the rows describes the highlighted
one.

While git makes the checkout the page shows `Creating a worktree at 3f2c1d9…`.
Esc cancels it: git is stopped, the half-made checkout is removed, and the page
goes back to the menu. A creation that fails goes back to the menu too, with
git's own words in red under the rows until the next key.

### Browsing

```text
 Worktrees
 The 2 checkouts of this repository, the main one first.
   ~/dev/app  main · this checkout · 2 changed
 ❯ ~/.alter-zero/worktrees/1a2b/app  detached at 3f2c1d9
 Latest conversation: "Fix the login form", 2h ago.
 ↑↓ navigate  enter open  esc back
```

Each row is a checkout: its directory, then what it has checked out (a branch,
`detached at` a commit, or `bare`), `this checkout` for the session's own,
`missing` for one git can no longer find, `locked` for one locked with
`git worktree lock`, and how many files have changes. The highlight starts on
the first checkout the session is not in. The line under the rows gives the
highlighted checkout's details: why it is missing or locked when git recorded a
reason, the newest conversation recorded in it with its age, and how many
commits only its detached HEAD reaches. A conversation goes by the name the
`/resume` picker lists it under: its thread title, read from its file's tail
while **Thread title** is on in `/settings`, or else its first message
(`docs/screen/thread-title.md`).

Enter opens the checkout's actions:

```text
 Worktrees
 ~/.alter-zero/worktrees/1a2b/app · detached at 3f2c1d9
 ❯ 1. Continue this conversation there
   2. Resume its latest conversation
   3. Start a new conversation there
   4. Copy its path
   5. Remove this worktree
 Moves the session to this checkout and carries this conversation on there.
 ↑↓ navigate  enter select  esc back
```

An action that can't apply is dimmed, with the reason in brackets after it,
and Enter and its digit do nothing:

- the checkout the session is in can't be switched to or removed (`this
  checkout`);
- the main checkout can't be removed (`it holds the repository`);
- a locked checkout can't be removed (`locked`), a missing one can't be
  switched to (`missing`), and a bare repository has nothing to switch to (`no
  files checked out`);
- **Continue** needs something said (`nothing to continue yet`);
- **Resume** is listed only when a conversation other than the one on screen
  was recorded in that checkout.

**Copy its path** puts the checkout's directory on the clipboard, says so in a
toast, and leaves the page open.

**Remove** asks first, and Cancel is the default answer:

```text
 Remove this worktree?
 ~/.alter-zero/worktrees/1a2b/app
 Its ignored files, such as build output and .env files, go with it.
 2 commits on no branch would be lost.
 ❯ 1. Cancel
   2. Remove this worktree
 ↑↓ navigate  enter select  esc cancel
```

The line about lost commits appears only when the checkout's detached HEAD
has commits no branch, tag or remote branch reaches. For a missing checkout
the warning reads `Its directory is gone already: git forgets the checkout.`
Removal runs `git worktree remove` without `--force`, so git still refuses a
checkout with modified or untracked files, and its own words say why, in red
under the actions. For a missing checkout the same command only forgets it.
A removed checkout leaves the list at once, and the bucket directory
`/worktree` made it in goes with it. While a removal runs only Ctrl+C does
anything: the page closes, the removal finishes on its own, and a toast says
how it went.

Esc steps back one screen: from the actions to the list, from the list to the
menu, and from the menu out. Ctrl+C closes the page from anywhere. Digits pick
a numbered row on the menu, the actions and the confirmation.

When the repository can't be read (the directory is not in a git repository,
git can't be run, or the repository has no commit yet) a toast says why and
the composer is as it was. A page that had opened on a slow read closes.

### After a switch

The screen is rebuilt in place (a purge rebuild, `term::reflow`) with the
banner on top, now naming the new directory. A continued conversation follows
it, with a cyan notice at its end that the model reads too:

```text
Working directory changed to /home/me/.alter-zero/worktrees/1a2b/app/src: a
new worktree of this repository at 3f2c1d9 (detached HEAD). Changes not
committed in /home/me/dev/app were not copied. Paths and command output above
refer to the previous working directory, /home/me/dev/app/src. Create a branch
(git switch -c <name>) before committing work you want to keep.
```

Its paths are absolute, because the model resolves paths against them. The
sentence about changes is there only when the checkout left behind had some,
and the advice to make a branch only when the new directory is on none. A
switch to a checkout that exists says `another checkout of this repository
(main).` after the colon. A new conversation opens on an empty screen with a
toast instead (`Working directory changed to
~/.alter-zero/worktrees/1a2b/app/src`), and a resumed one with the notices any
resume shows.

The way back is the same page: **Browse worktrees** lists the main checkout
first.

## Decisions

### The page waits for the read

The page used to open on `Reading the repository…` the moment the command
ran. Outside a repository git says so in a few milliseconds, so the composer
gave way to a page and was back in the next frame: a flicker, over a toast
that was the whole answer. In a repository the short page flashed too, on its
way to the menu.

So the read has a head start of 400 ms (`WORKTREE_HEAD_START`), as a `/cd`'s
directory has (`docs/sessions/cd.md` *The directory is looked at off the
loop*). The page is open from the start, but until the repository answers or
the head start is over it isn't shown (`App::worktree_page_shown`): the
composer is drawn, at its own height, with its caret. The draw tick books the
one frame the page would appear in (`App::worktree_page_in`).

The keys wait in the terminal meanwhile (`Session::keys_from`). With the
composer on screen, one the hidden page swallowed would be lost without a
sign; held, it goes to the menu, or into the box when there is none.

### The session restarts in the new directory

The working directory is read once at startup and copied into about fifteen
places: the system prompt's `CWD` line, the permission rules, the project's
hooks and MCP servers, skills, agents, plugins, the checkpoint store, the `@`
file search, the path display, the recorder's meta line, and more. Most of
them never look again. Patching each copy when the directory changes would be
fifteen chances to miss one, and every new feature would add another.

So a switch **ends the session and starts it again** in the new directory,
inside the same process and on the same screen. `event_loop::run` drives a
session to its end, and when that end is a switch, it takes the session apart
the way a quit does (`Session::wind_down`, which a quit's `shutdown` runs too),
changes the process's working directory (`Session::hand_over`), and builds the
next session with `Session::bootstrap`, the same function a launch uses.
Everything the directory decides is therefore decided the way a launch decides
it, with no second code path to keep in step.

A few things carry across instead of being rebuilt:

- **The `EventStream`.** It is the one stdin reader (AGENTS.md invariant 1).
  It is handed to the next session, never made again.
- **The terminal.** The same `InlineViewport`; the first paint is a purge
  rebuild, not a launch's `insert_before`, so the old session's rows go.
- **The herdr pane** (`docs/cli/herdr.md`), which would otherwise be released
  and claimed again. Its resume command starts in the new directory from the
  next session's first report on, as the exit hint does.
- **The permission mode** the user had cycled to, as the next session's seed
  the way `--permission-mode` seeds a launch, and the system prompt flags the
  run was started with.
- **The directory the run started in** (`Session::started_in`), which every
  per-directory file stays keyed on (*Per-directory state stays with the
  starting directory*, below), and the directory left, for `/cd -`
  (`Session::previous`).
- **The wait for a recap** (`Session::recap_timer`), with what the terminal
  has said of its focus. It reports losing it once, and whoever steps away
  while git works is still owed their recap in the new session
  (`docs/slash-commands/recap.md`).

The startup work that is about the process and not the directory is skipped:
the telemetry ping and the update check already ran.

### Continuing a conversation is a fork

Continuing the conversation in another checkout writes it to a **new
conversation file**, as `/fork` does (`docs/sessions/fork.md`), whose meta
line records the new directory. The conversation the user left stays on disk,
whole, recorded in the directory it ran in, so `/resume` there brings it back.
A conversation file records one directory, and `--continue` and the
`/resume` picker's directory filter find a conversation by it; a file that
changed directory part way would be lost to both.

Four things differ from `/fork`:

- **Checkpoints don't carry.** The chain belongs to the old directory's store
  (`docs/sessions/checkpoint.md`), so the fork's file starts without it. The
  snapshot every session takes of its directory as it starts is recorded as
  the point the conversation arrived, so a rewind there can return to it.
- **The model is told.** The notice goes into the conversation as a `[system]`
  note: the new directory, what it is, when the old checkout had changes that
  they were not copied from it, and that the paths and output so far belong to
  the directory it names as the previous one. The history is full of the old
  checkout's paths, and without the note the model keeps using them, editing
  the checkout the user left. On a detached HEAD it also says to make a branch
  before committing: a commit on no branch is reachable from nothing once the
  checkout moves on. Auto mode's reviewer reads it as well
  (`docs/tools/permissions.md` *The session so far*).
- **The prompt cache misses once.** The system prompt's `CWD` line changes, so
  the first request after the switch rewrites the cached prefix. That is the
  cost of the directory changing, paid once.
- **The copy gets pictures of its own.** `/fork` gives the original new files
  for its pasted pictures, because the copy's paths ride in its cached prompt.
  With that cache missed anyway, the carried copy is the one given files of its
  own (`own_pictures`, as `f` on the open-elsewhere notice does), and the
  original's file is left as it was (`docs/input/image-paste.md`).

The conversation keeps the model it was on, as a resumed one does, its title
(`docs/screen/thread-title.md`) and its finished background shells
(`docs/tools/background.md`), which the copy's file records as it lands.

**Resume** in the browser loads the newest conversation recorded in that
checkout, as `--resume` would, and the session lands in the directory it was
recorded in. A conversation counts as the checkout's when
the directory it was recorded in is the checkout or one inside it; where
checkouts nest, the deepest one claims it.

For the hooks (`docs/extensions/hooks.md`), continuing or resuming ends the
old conversation with `SessionEnd` reason `resume` and begins the next with
`SessionStart` source `resume`. A new conversation ends the old one with
`clear` and starts with `startup`, because a session starting in a directory
is what `startup` hooks prepare for.

### New worktrees are detached at HEAD, under the config home

A new checkout is `git worktree add --detach <dir> <commit>`, at the commit
HEAD names. No branch is made, so nothing is named twice and nothing needs
cleaning up beside the directory. The user can `git switch -c` in it whenever
the work deserves a name.

It goes to `<worktrees>/<bucket>/<name>`:

- `<worktrees>` is `ALTER_ZERO_WORKTREES_DIR`, else `worktrees/` under the
  config home (`~/.alter-zero/worktrees`).
- `<bucket>` is four random hex digits, claimed with an atomic `mkdir`, so
  two sessions never pick the same one.
- `<name>` is the main checkout's directory name. Tools that name a project
  after its directory (a build's output names, an editor's title, a compose
  project) then see the same name in every checkout. A bare repository's main
  entry is its git directory, so its project's name is used: `app.git` gives
  `app`, and so do `app/.bare` and `app/.git`.

The session lands in the same subdirectory it was in (`git rev-parse
--show-prefix`), when the commit has that directory, else at the checkout's
top. A creation that fails part way removes what it made
(`git worktree remove --force --force`, then the bucket). Nothing runs
`git worktree prune`: it would also forget the user's own checkouts on a disk
that is not mounted.

Git runs the checkout as it would for the user: their filters (Git LFS
included) and their `post-checkout` hook run. Nothing can prompt
(`GIT_TERMINAL_PROMPT=0`, stdin closed), a git that inherited `GIT_DIR` or
`GIT_WORK_TREE` from whatever launched the app is not misled by it, and
`core.fsmonitor` is off so no daemon starts in the new directory. The reads
run in the C locale so their output parses the same everywhere; the checkout
runs in the user's, which their hooks and filters see. To leave LFS files as
pointers, set `GIT_LFS_SKIP_SMUDGE=1` before launching.

Every git starts detached from the terminal, in a session of its own, through
the tiers every shell child goes through (`docs/tools/tty-detach.md`). A hook,
filter or helper that opens `/dev/tty` to ask something (ssh wanting a
passphrase for an LFS download, a hook's `exec < /dev/tty`) fails at once.
In the terminal's session it would draw over the screen and read the user's
keys, or be stopped by the terminal and hold the checkout until Esc. The tiers
start a shell line, so git's arguments reach it through the environment,
unquoted and any bytes, and are unset before git starts. `git` itself is the
first one on `PATH`, skipping relative entries, so a `git` file in a
repository is never what runs. Windows has no terminal session to leave: there
git starts directly, its program and arguments intact, with no console window
and in a Job Object of its own (`docs/architecture/windows.md`).

Every run has a time limit (15 seconds for a read, 30 minutes for a
checkout, 5 minutes for a removal) and leads its own process group. Stopping
one, for Esc or the limit, sends SIGTERM to the whole group, hooks and filters
included, and SIGKILL two seconds later. On Windows it ends the job, which
takes everything git started with it. Its output is read on the side and kept
to a bound, so a chatty hook can neither block git nor fill memory.

A session's end, a quit or a switch, waits up to three seconds for a stopped
creation to finish stopping git and removing what it made, and for a discarded
checkout to go (`Session::settle_worktree_jobs`). git runs detached and
outlives the app, but the worker that stops it does not: a quit right behind a
cancel would leave git to finish a checkout that nothing then removes.

Checkpoints refuse the config home and everything under it
(`checkpoint::cwd_scope`), because a restore's `git clean` there would delete
other sessions' records. A checkout under `<worktrees>/<bucket>/<name>` is
exempt: it is a project, not state. `<worktrees>` and a bucket are still
refused.

### What a switch waits for

`/worktree` is refused, with a toast, while:

- a turn is running (`/worktree is disabled while a task is in progress`), as
  `/resume` and `/fork` are;
- a background shell or a subagent is still running
  (`/worktree is disabled while background shells or agents are running`).
  They run in this checkout, and a switch would have to kill them; the user
  decides that, from the background manager or the agent roster;
- an MCP server goes on with a task
  (`/worktree is disabled while MCP tasks are running`). The switch starts the
  session's servers anew, and its result would have nobody to come to
  (`docs/extensions/mcp-tasks.md`).

The working directory is shared by the whole process, so these gates are what
make the change safe: nothing that resolves a relative path is running when
it moves.

The switch checks both again as it happens, since a shell can start while
the page is open. When the directory a switch would land in has gone since
the page read it, the switch is refused with an error toast.

The page closes with a toast in place of the menu when the directory is not in
a git repository, when git can't be run, and when the repository has no commit
yet (`git worktree add` needs one).

### Per-directory state stays with the starting directory

Settings, permission rules and mode, the `/model` choice, the mascot, the
spinner and the `/resume` picker's density, and the skills, plugins and MCP
servers a user turned off are kept per directory
(`docs/config/per-directory-state.md`). They are the project's, and
another checkout of the repository is the same project. Keyed on the new
directory, every new worktree would start on the defaults, asking again for
every command the user had allowed, and each file would gain an entry for a
directory that is gone once the checkout is removed.

So every session of a run reads and writes them under the directory the run
started in (`Session::started_in`, handed across a switch in `Carried`), while
everything read from disk comes from the new checkout: its `AGENTS.md`, its
skills and agents, its `.alter-zero/` layer, its marketplaces. A setting
changed in a worktree is the starting directory's, and a run started in a
worktree keeps that worktree's choices even after a switch to the main
checkout. A later launch keys on wherever it starts, as any launch does.
`/cd` moves the key too when it leaves the repository, since that is another
project (`docs/sessions/cd.md` *Which project's choices apply*).

Trust is not per-directory state. The startup review keys what the user
decided by the absolute path of each file (`docs/config/config-review.md`), so
the new checkout's `.alter-zero/` hooks and MCP servers, at paths of their
own, go through the review again. The mode the user cycled to with Shift+Tab
carries as the run's own, and a continued conversation keeps its model.

### Path variables stay where the run started

`ALTER_ZERO_CONFIG_DIR`, `ALTER_ZERO_SESSIONS_DIR` and the other path
variables (`docs/guides/configuration.md` *Environment variables*) are read
each time they are needed, and a relative value is a path from the working
directory. Before `/worktree`, that was the directory the run started in for
the whole run. A switch moves it, so a relative config home would be read
again in the new checkout: a different, empty one, without the settings, the
sign-ins or the pool, and the conversations would be recorded where no
`/resume` looks. A worktree made from that worktree would go to a pool inside
it.

So the run pins the directory it starts in, after `-C`
(`env_paths::anchor`, in `startup::prepare`), and every path variable is read
through `env_paths::var`, which reads a relative value against that
directory. An absolute value is used as it is, and an empty one is left to
each reader to judge, as before. A `..` step is kept for the filesystem to
resolve: read lexically, it would be wrong where the directory it leaves is a
symbolic link. The `mcp`, `plugin` and `update` subcommands pin nothing: they
never move, so the working directory they read against is already the one
they started in.

### The exit hint names the directory

After a switch, the shell the user launched from is still in the old
directory. The exit hint therefore names the session's directory whenever it
differs from the one the app was launched in:
`alter-zero -C ~/.alter-zero/worktrees/1a2b/app --resume <id>`. A `-C` launch
gets the same, since it had the same problem.

## Code

| Piece | Where |
| --- | --- |
| `git worktree list --porcelain` parsing, the layout under `<worktrees>`, a checkout's name, a conversation's checkout, the status count | `src/worktree.rs` (pure) |
| The page: screens, keys, the actions it emits, the answers it takes | `src/app/worktree.rs` (pure) |
| Its rendering | `src/ui/worktree_view.rs` (pure), its strings in `src/ui/theme.rs` |
| The git runs on workers, the round-checked answers, the check of a switch | `src/tui/worktree.rs` |
| Ending one session and starting the next, for `/cd` too: what crosses, the hand-over, the landing | `src/tui/switch.rs`, `src/tui/event_loop.rs` (`run`, `drive`), `src/tui/bootstrap.rs` (`bootstrap`, `wind_down`) |
| The key per-directory state stays on | `src/tui/mod.rs` (`Session::started_in`), carried in `src/tui/switch.rs` (`Carried`) |
| Where new checkouts go | `src/tui/config.rs` (`worktrees_root`) |
| A relative path variable, read against the starting directory | `src/env_paths.rs` (`anchor`, `var`), pinned in `src/tui/startup.rs` (`prepare`) |
| The checkpoint exemption | `src/checkpoint.rs` (`cwd_scope`) |
| The exit hint's `-C` | `src/cli.rs` (`resume_hint`), `src/main.rs` |

The git work runs on a worker thread and answers on the loop's
`worktree_rx` with the round it was asked under. The page bumps its round
whenever it moves on, so an answer that arrives after Esc, or after a newer
request, is dropped (AGENTS.md *Slow work runs on workers*). A checkout made
for a page that moved on is rolled back, but only when it is one
`/worktree` manages, in its own bucket.

## Tests

- `worktree::tests`: the porcelain parser (git's documented example, `-z`
  output, paths with spaces, unknown attributes), the layout and the
  managed-checkout check, a checkout's name (a bare repository's included), a
  conversation's checkout, the status count.
- `app::tests::worktree`: the gates, every screen's keys, Esc stepping back,
  the dimmed actions, where a switch lands, stale answers dropped and a late
  checkout discarded, the read's head start.
- `ui::tests::worktree_view`: each screen hugs its rules, stacks no blank
  rows and sheds rows on a short terminal; what each line says; the composer
  drawn cell for cell while the read has its head start.
- `checkpoint::tests`: the exemption, and the state dir still refused around
  it.
- `env_paths::tests`: a relative value read against the pinned directory,
  its `.` steps dropped and its `..` steps kept; an absolute or empty value,
  or one read with nothing pinned, left as it is.
- `cli::tests`: the exit hint with and without `-C`.
- `tui::worktree::tests` (`cargo test --bin alter-zero`): on Unix, a
  detached run hands its program awkward words, its environment and its
  directory unchanged and leaves no carrier variable behind; everywhere, a
  missing git is the page's "could not be run".
- Smoke phase 183 (`scripts/smoke/phases/183-worktree.sh`) makes a
  repository whose `post-checkout` hook reaches for the terminal, continues a
  conversation in a new worktree, checks the hook found none, that the
  starting directory's `/settings` value holds there and that no config file
  gained an entry for it, the notice, the fork's file and where the checkout
  went, resumes the first conversation back in the main checkout, and removes
  the worktree. Outside a repository it checks that the toast says why, that
  the bytes sent to the terminal hold no page, and that text typed right
  behind the command is in the box; then, with a git that takes over a
  second, that the page waits and closes with the same toast. With
  checkpoints on it checks that a new worktree gets a checkpoint store of its
  own. With the config home and the conversations
  named relative to the starting directory, it switches twice and checks the
  setting held, the second worktree joined the first in the pool, its
  conversation was recorded with the others, and no second state directory
  appeared. Last, in a repository whose `post-checkout` hook sleeps, it sends
  two Ctrl+C in one read while the hook runs, closing the page and quitting,
  and checks that once the app has exited neither the pool nor git keeps the
  checkout.
- Smoke phase 184 (`scripts/smoke/phases/184-threadtitle.sh`) ends by
  continuing a titled conversation in a new worktree, and checks that the
  title is on the composer's rule as the copy lands and in the copy's file.
