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

## What the user sees

`/worktree` takes no argument. It opens a page in place of the composer, the
way `/export` and `/resume` do (`docs/architecture/view-flow.md`). The page
reads the repository first. That takes a few milliseconds, and the page says
`Reading the repository…` while it does. Then:

```text
 Worktrees  ~/dev/app · main at 3f2c1d9
 ❯ 1. Continue this conversation  in a new worktree at 3f2c1d9
   2. Start a new conversation    in a new worktree at 3f2c1d9
   3. Browse worktrees            2 checkouts of this repository
 A new worktree starts at HEAD; the 2 uncommitted changes here stay here.
 ↑↓ select · enter choose · esc close
```

- **Continue this conversation** makes a new worktree and carries on with this
  conversation there.
- **Start a new conversation** makes a new worktree and starts empty there.
- **Browse worktrees** lists every checkout of the repository: the main one
  first, then the linked ones in git's order.

The last line spells out the one thing that surprises people: a new worktree
is checked out at the commit HEAD names, so changes that are not committed
stay in the checkout they were made in. With nothing uncommitted it says so
instead (`A new worktree starts at HEAD.`).

While git makes the checkout the page shows `Creating a worktree at 3f2c1d9…`.
Esc cancels it: the page closes, and the half-made checkout is removed once git
stops.

### Browsing

```text
 Worktrees of app
 ❯ ~/dev/app                                main · this checkout
   ~/.alter-zero/worktrees/1a2b/app         detached at 3f2c1d9 · 2 changed · "Fix the login form" 2h ago
   ~/dev/app-release                        release/2.0 · locked
 ↑↓ select · enter open · esc back
```

Each row is a checkout: its directory, then what it has checked out (a branch,
or `detached at` a commit), how many files have changes, and the newest
conversation recorded in it, with its age. A checkout git can no longer find
shows `missing`, and one locked with `git worktree lock` shows `locked`.

Enter opens the checkout's actions:

```text
 ~/.alter-zero/worktrees/1a2b/app
 ❯ 1. Continue this conversation there
   2. Resume "Fix the login form"     2h ago
   3. Start a new conversation there
   4. Copy its path
   5. Remove this worktree
 ↑↓ select · enter choose · esc back
```

An action that can't apply to the row is shown dimmed, with the reason, and
Enter and its digit do nothing:

- the checkout the session is in can't be switched to or removed (`this
  checkout`);
- the main checkout can't be removed (`it holds the repository`);
- a locked checkout can't be removed (`locked`), and a missing one can't be
  switched to (`missing`);
- **Resume** is there only when a conversation was recorded in that checkout.

**Remove** asks first, and Cancel is the default answer:

```text
 Remove ~/.alter-zero/worktrees/1a2b/app?
 Its ignored files, such as build output and .env files, go with it.
 2 commits on no branch would be lost.
 ❯ 1. Cancel
   2. Remove this worktree
```

The line about lost commits appears only when the checkout's detached HEAD
has commits no branch, tag or remote branch reaches. Removal runs
`git worktree remove` without `--force`, so git still refuses a checkout with
modified or untracked files, and its own words say why. A removed checkout
leaves the list at once; a missing one is forgotten with `git worktree prune`.

Esc steps back one screen: from the actions to the list, from the list to the
menu, and from the menu out. Ctrl+C closes the page from anywhere. Digits pick
a numbered row.

### After a switch

The screen is rebuilt in place (a purge rebuild, `term::reflow`) with the
banner on top, now naming the new directory, and a cyan notice:

```text
Working directory changed to ~/.alter-zero/worktrees/1a2b/app: a new worktree
at 3f2c1d9 (detached HEAD). Changes not committed in ~/dev/app were not copied.
```

The way back is the same page: **Browse worktrees** lists the main checkout
first.

## Decisions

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
the way a quit does, changes the process's working directory, and builds the
next session with `Session::bootstrap`, the same function a launch uses.
Everything the directory decides is therefore decided the way a launch decides
it, with no second code path to keep in step.

A few things carry across instead of being rebuilt:

- **The `EventStream`.** It is the one stdin reader (AGENTS.md invariant 1).
  It is handed to the next session, never made again.
- **The terminal.** The same `InlineViewport`; the first paint is a purge
  rebuild, not a launch's `insert_before`, so the old session's rows go.
- **The herdr pane** (`docs/cli/herdr.md`), which would otherwise be released
  and claimed again.
- **The permission mode** the user had cycled to, and the system prompt flags
  the run was started with.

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

Three things differ from `/fork`:

- **Checkpoints don't carry.** The chain belongs to the old directory's store
  (`docs/sessions/checkpoint.md`), so the fork's file starts without it. A
  snapshot of the new checkout is taken at the switch, so a rewind there can
  return to the point the conversation arrived.
- **The model is told.** A `[system]` note goes into the conversation: the old
  and new directories, the commit, and that uncommitted changes were not
  copied. The history is full of the old checkout's paths, and without the
  note the model keeps using them.
- **The prompt cache misses once.** The system prompt's `CWD` line changes, so
  the first request after the switch rewrites the cached prefix. That is the
  cost of the directory changing, paid once.

**Resume** in the browser loads the newest conversation recorded in that
checkout, as `--resume` would. A conversation counts as the checkout's when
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
top. A creation that fails part way removes what it made.

Git runs the checkout as it would for the user: their filters (Git LFS
included) and their `post-checkout` hook run. Nothing can prompt
(`GIT_TERMINAL_PROMPT=0`, stdin closed), a git that inherited `GIT_DIR` or
`GIT_WORK_TREE` from whatever launched the app is not misled by it, and
`core.fsmonitor` is off so no daemon starts in the new directory. To leave
LFS files as pointers, set `GIT_LFS_SKIP_SMUDGE=1` before launching.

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
  decides that, from the background manager or the agent roster.

The working directory is shared by the whole process, so these gates are what
make the change safe: nothing that resolves a relative path is running when
it moves.

The page also refuses, in its place of the menu, when the directory is not in
a git repository, when git is missing, and when the repository has no commit
yet (`git worktree add` needs one).

### Per-directory state starts fresh

Settings, permission rules, the `/model` choice, and the skills, plugins and
MCP servers a user turned off are kept per working directory
(`docs/config/per-directory-state.md`), and a new checkout is a new directory.
So a new worktree starts on the defaults, and the project's `.alter-zero/`
hooks and MCP servers go through the startup review again
(`docs/config/config-review.md`). The mode the user cycled to with Shift+Tab
carries, since that is the run's, not the directory's.

### The exit hint names the directory

After a switch, the shell the user launched from is still in the old
directory. The exit hint therefore names the session's directory whenever it
differs from the one the app was launched in:
`alter-zero -C ~/.alter-zero/worktrees/1a2b/app --resume <id>`. A `-C` launch
gets the same, since it had the same problem.

## Code

| Piece | Where |
| --- | --- |
| `git worktree list --porcelain` parsing, the layout under `<worktrees>`, the rows' text, a conversation's checkout | `src/worktree.rs` (pure) |
| The page: screens, keys, the actions it emits, the answers it takes | `src/app/worktree.rs` (pure) |
| Its rendering | `src/ui/worktree_view.rs` (pure) |
| The git runs on a worker, the round-checked answers, the switch | `src/tui/worktree.rs` |
| Ending one session and starting the next | `src/tui/event_loop.rs`, `src/tui/bootstrap.rs` |
| The checkpoint exemption | `src/checkpoint.rs` (`cwd_scope`) |
| The exit hint's `-C` | `src/cli.rs` (`resume_hint`), `src/main.rs` |

The git work runs on a worker thread and answers on the loop's
`worktree_rx` with the round it was asked under. The page bumps its round
whenever it moves on, so an answer that arrives after Esc, or after a newer
request, is dropped (AGENTS.md *Slow work runs on workers*). A dropped
creation is rolled back.

## Tests

- `worktree::tests`: the porcelain parser (git's documented example,
  `-z` output, paths with spaces, unknown attributes), the layout and the
  managed-checkout check, a checkout's name (a bare repository's included), a
  conversation's checkout.
- `app::tests::worktree`: the gates, every screen's keys, Esc stepping back,
  the dimmed actions, stale answers dropped.
- `ui::tests::worktree_view`: each screen hugs its rules and sheds rows on a
  short terminal.
- `checkpoint::tests`: the exemption, and the state dir still refused around
  it.
- `cli::tests`: the exit hint with and without `-C`.
- The smoke phase `worktree` makes a repository, creates a worktree from the
  menu, checks the session moved and the notice, browses back to the main
  checkout, and removes the worktree.
