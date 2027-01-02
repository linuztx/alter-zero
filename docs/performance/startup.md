# Startup — the first frame as soon as the binary can draw it

## What is held

Starting the app is a wait every session pays, and it is paid again for every
`--continue`, every new pane and every script that opens one. A launch should
cost what its first frame needs and nothing more: work the first frame does
not show waits until after it, and work no launch needs is not done at all.

This page is what a launch costs, where the time goes, and what each fix
bought. Read it before "optimising" startup again: the obvious suspects are
measured below, and some of them cost nothing.

## Startup across configured coding harnesses

On 2026-12-21 we measured the time from launch to visible input in
milliseconds. We used the probes from `8a4cb17c` on an Intel Core i5-13420H
with Linux 7.3.6-17-omarchy x86_64 and tmux 3.8. The panes used
`TERM=tmux-256color`, `COLORTERM=truecolor` and `NO_COLOR=1`.
We disabled Alter Zero's mascot animation for these runs.

| Harness | Version | Round 1 (ms) | Round 2 (ms) | Round 3 (ms) | Median startup |
| --- | --- | ---: | ---: | ---: | ---: |
| Alter Zero | 0.24.0 | 19.188 | 13.576 | 22.752 | 19 ms |
| Claude Code | 2.1.345 | 387.869 | 381.415 | 370.845 | 381 ms |
| Codex CLI | 0.177.1 | 337.988 | 343.198 | 337.505 | 338 ms |
| OpenCode | 2.5.1 | 559.742 | 505.062 | 479.671 | 505 ms |

Run the following in a trusted Linux checkout with the
[idle CPU prerequisites](idle-cpu.md#idle-cpu-across-configured-coding-harnesses).

```bash
ALTER_ZERO_MASCOT_ANIMATION=0 python3 scripts/active_cpu.py
```

This uses the installed commands and your usual profiles. Startup may run
hooks or contact services. The probe types and clears a draft in a private
tmux pane. It never presses Enter.

Each of three rounds starts the four CLIs one at a time. In a fresh 120×36
pane, a helper inside the CPU accounting scope records a monotonic timestamp
just before executing the installed command. This includes any launcher on
`PATH` and excludes setting up tmux and the scope. Once the English prompt
appears, the probe sends `zqx` as literal text. Startup ends when those
characters appear in the composer. A visible prompt can precede working
input, so the echo matters. The time includes tmux input and screen capture
overhead, with a 5 ms pause between polls.

The probe clears the marker before measuring
[CPU while editing](input-latency.md#active-cpu-across-configured-coding-harnesses).
It reports the median startup time and median active CPU independently.
These are repeat launches with existing profiles and normal filesystem
caches. The first-frame probe below has a different endpoint.

## How it is measured

`examples/startup_probe.rs` is the terminal. It starts the release binary in
a pseudo-terminal of its own (`pty::spawn`), answers its startup questions
through the session emulator (`pty::screen::Screen`), and times each launch
from the spawn to three moments:

- **query**: the terminal is asked where its cursor is. The process is up,
  its arguments read and its runtime started; `InlineViewport::init` is
  asking.
- **frame**: the first frame that shows the banner.
- **ready**: the first frame whose footer names the model, with the
  composer under it taking keys. In every scenario below it is the first
  frame itself.
- **recall**: in the `history` scenario only, the first ↑, sent the moment
  the composer is up, answered with the newest entry: the input history in
  place, which the first frame no longer waits for.

Then it quits with Ctrl+C and launches again. Each scenario is a config home
of its own, which untimed launches (`--warmup`, two by default) bring to the
state a returning user's is in, the built-in skills written and the
checkpoint store made, before the timed ones (`--runs`, twenty by default).

Given `--bin` more than once, the probe compares builds: each has config
homes of its own, and their launches alternate, one of each in turn, so a
slow spell of the machine lands on every build alike. Compare builds that
way to read a step under a millisecond: two runs of the same build minutes
apart can differ by half of one.

```bash
cargo build --release && cargo run --release --example startup_probe -- --scenario all --runs 40
cargo run --release --example startup_probe -- \
    --bin /path/to/old/alter-zero --bin target/release/alter-zero
```

The scenarios:

| Scenario | What the launch has |
| --- | --- |
| `floor` | Not the app: the same spawn running `true` to its exit. The probe's own cost (a pseudo-terminal, `setsid`, a shell and `env`), to read the others net of |
| `demo` | No provider: the offline demo |
| `configured` | A stub provider on the loopback, added in the user's `providers.toml` beside the built-ins, with a key and a model, in a git checkout of 40 small files with an `AGENTS.md` |
| `history` | `configured`, with 10,000 entries of input history: the app's cap |
| `checkpoints` | `configured`, with checkpoints on, so the session-start snapshot runs |

Each launch's environment holds `PATH`, `TERM`, `LANG`, the config home and
the sessions directory, nothing of the user's. The built-in skills and agent
types are synced into that config home's own folders, as a real launch's
are: an `ALTER_ZERO_SKILLS_DIR` or `ALTER_ZERO_AGENTS_DIR` stands in for
them, and a launch keeps neither up to date, which kept the sync out of the
probe's numbers until it stopped setting them. What would leave the machine,
and what changes from one launch to the next, is off: the daily ping, the
update check, the announcements, the tips and the mascot's moves.

The probe answers whether a change helped. Where the time goes inside a
launch was found with temporary `Instant` marks along `main`,
`Session::bootstrap` and `ModelSession::resolve`, written to a file after
the first draw, and with valgrind's callgrind for instruction counts. Neither
is checked in: a mark is a line in a diff, and the probe is the number that
matters.

Everything here ran on one x86_64 Linux machine (an Intel Xeon at 2.1 GHz,
4 cores, 15 GB, kernel 6.18, rustc 1.94.1), with the release profile.

## Where a launch's time went

A hundred launches of each scenario, before any of the fixes below, in
milliseconds from the spawn. **In-process** is the median of each launch's
query-to-frame span: the work between the terminal's answer and the first
frame, which no spawn noise reaches.

| Scenario | Query | Frame (median) | Frame (p90) | In-process |
| --- | --- | --- | --- | --- |
| `floor` | | 5.70 | 6.71 | |
| `demo` | 6.93 | 12.44 | 14.73 | 5.64 |
| `configured` | 7.00 | 13.97 | 15.85 | 6.78 |
| `history` | 6.97 | 18.79 | 21.88 | 11.30 |
| `checkpoints` | 7.23 | 27.76 | 31.03 | 20.52 |

Net of the floor, a configured launch took 8.3 ms to its first frame: 1.3 ms
to the cursor query, the rest in the session's bootstrap. The time to the
query is the part a busy machine moves most, from one run to the next by
a millisecond or more; the in-process span moves least.

One configured launch traced step by step, on a config home that had been
used for a while (a provider signed in, skills, an MCP config):

| Step, in order | ms |
| --- | --- |
| `main` to the runtime up | 0.1 |
| `InlineViewport::init`: raw mode and the cursor query's round trip | 0.5 |
| The built-in skills synced, each file hashed twice | 0.65 |
| `providers.toml` and the env file, read for the `imagegen` tool | 0.3 |
| Skills, agents, plugins, hooks and the settings files loaded | 0.3 |
| The MCP manager made, its config sources read | 0.2 |
| The model resolved, `providers.toml` parsed again | 0.25 |
| The backend built | 0.85 |
| The workers started | 0.1 |
| `git --version`, run to learn whether checkpoints could work | 1.7 to 2.0 |
| The backend's model, tools and prompt copied into the app | 0.3 to 0.4 |
| The first draw | 0.25 to 0.35 |
| Everything else, about twenty steps | 0.5 |
| **Total, `main` to the first frame on screen** | **6.3 to 7.0** |

The marks cost a little themselves, and this config home held more than the
probe's: its in-process figure is the probe's `configured` one plus the
difference.

The two scenarios that stand out are not in the table: an input history at
its cap took 4.5 ms more to load, and checkpoints, when on, took 13.7 ms more
for a session-start snapshot of a store that already held the tree (a cold
store, the first launch in a directory, took about a third of a second for
the same 40 files).

## What each fix bought

A build after each fix, all of them compared in one run of the probe, a
hundred launches of each per scenario; in-process milliseconds (the
query-to-frame span), median:

| After | `demo` | `configured` | `history` | `checkpoints` |
| --- | --- | --- | --- | --- |
| Nothing: the baseline | 5.64 | 6.78 | 11.30 | 20.52 |
| `git` looked up on `PATH`, not run | 3.73 | 4.68 | 8.67 | 18.43 |
| The backend's tool set built once | 3.62 | 4.11 | 8.60 | 17.85 |
| `providers.toml` read once | 3.14 | 3.88 | 8.13 | 17.22 |
| The input history read on a thread | 3.24 | 3.71 | 4.10 | 17.44 |
| The built-ins compared, not hashed | 2.79 | 3.37 | 3.93 | 16.73 |

A configured launch's first frame came 13.97 ms after the spawn before
these and 10.22 ms after, and one with a full input history 18.79 ms
before and 11.62 ms after.

Three more followed, each a build on the one before, compared in a second
run with the baseline and the last build above, a hundred launches of each:

| After | `demo` | `configured` | `history` | `checkpoints` |
| --- | --- | --- | --- | --- |
| Nothing: the baseline | 5.07 | 6.76 | 10.79 | 20.29 |
| The fixes above | 2.58 | 3.40 | 4.00 | 16.92 |
| No `git maintenance` after a checkpoint commit | 2.33 | 3.27 | 3.62 | 14.68 |
| `git` run once before a store's first use | 2.35 | 3.30 | 3.59 | 16.43 |
| The backend's tool set assembled when first read | 2.37 | 2.71 | 2.99 | 15.76 |

The first two change only a launch with checkpoints on: in the other
columns they moved by up to 0.4 ms, which is this run's noise. Against the
baseline in the same run, a configured launch's first frame now comes
9.92 ms after the spawn instead of 13.69, and one with checkpoints on
22.86 ms after instead of 27.72.

### `git` is looked up on `PATH`, not run

Whether checkpoints can work at all depends on a `git` being there
(`docs/sessions/checkpoint.md`), and the bootstrap found out by running
`git --version`: in every launch in a project directory, with checkpoints
on or off, and they are off unless a directory opts in. That was a process
started and waited on, 1.7 to 2.0 ms and the largest single step of a
launch, to learn what a few `stat`s tell. `checkpoint::git_on_path` walks
`PATH`'s absolute entries for an executable `git`, the way `tool_shell`
finds `bash` (`subprocess::find_on_path`), and a launch never starts a
process to ask.

The spawn also told one thing the lookup does not: that the `git` it found
runs. A store that is on asks that once, before its first use
(`CheckpointStore::confirm_git`, at the top of `seed_checkpoints` or when the
`/settings` row turns checkpoints on), so a `git` that is there but broken,
such as macOS's `/usr/bin/git` before the command line tools are installed,
still makes the **Checkpoints** row unavailable instead of leaving snapshots
that record nothing. That puts the process back in a launch with
checkpoints on, 1.75 ms in the second run above; a launch with them off,
which is most of them, starts no process to ask.

### The backend's tool set is assembled once, when first read

Every attachment that enables a tool, `with_agents`, `with_tasks`,
`with_ask`, `with_skills`, `with_imagegen` and `with_mcp`, rebuilt the
backend's whole tool set: each schema made again, serialized again for the
`/context` page's definitions, and the client cloned with its old copy. The
boundary attaches four to six of them on every build, at startup before the
first frame and again at every `/model` switch, every `/settings` change
that rebuilds and every MCP flip, and nothing reads the set until later.
An attachment now records its handle and nothing more, and the set is
assembled the first time something reads it
(`LlmBackend::assemble_tool_set`, kept in a `OnceLock`): in a launch, the
`/context` gauge the loop refreshes at its first bottom, after the first
frame, or a `[PROMPT]`'s turn, which needs it sooner. An attachment after
that read empties it, and the next read assembles it again. A unit test
counts the assemblies. The set is built in one fixed order whatever order
the handles came in, so it is the same request prefix a provider's prompt
cache keys on (`docs/llm/prompt-caching.md`), and
`the_tool_set_is_the_same_whatever_order_its_tools_attach_in` holds it there.

A backend with agents, tasks, ask and a skill took 560 µs to build one
attachment at a time. It now takes 7 µs to build and 95 µs more to
assemble its set when first read. A launch runs that code cold, so it
bought more than that: the set built once rather than once per attachment
took 0.57 ms off `configured` in the first run, and assembling it after
the first frame 0.59 ms more in the second. The demo builds no backend.

### `providers.toml` is read once per launch

The provider table, built-ins and the user's layer, was parsed three times
before the first frame: to learn whether the ChatGPT sign-in the `imagegen`
tool uses is stored, to list every provider's key variable for the MCP
sources (a project's server may not have one expanded into its config), and
again to pick the model in `ModelSession::resolve`, which also read the key
store a second time. The built-ins alone are 21 KB of TOML and take 135 µs to
parse. `Session::bootstrap` now reads both once and hands them to the other
two, which saves two parses and a read, about 0.3 ms, in every launch: the
demo's too, which reads the table to learn that nothing is configured.
Nothing writes either file between the
reads, so the session sees the same table as before; a `/login` or a
`/model` still reads the file afresh (`ModelSession::reload_providers`).

### The input history is read on a thread

A long-time user's input history is at its cap, ten thousand entries, and
the bootstrap read it before anything else: 4.5 ms, the largest step of
their launch, for something the first frame does not show. Most of that is
not the JSON. Reading the file a line at a time, checking each line's UTF-8
and allocating each entry cost as much as parsing it, so a faster parser
would have saved under a millisecond of it.

The read now runs on a thread of its own
(`InputHistoryStore::load_in_background`), started early in
`Session::bootstrap`, and its entries are seeded the first time anything
may read or add to them (`Session::settle_input_history`): a terminal
event, a `[PROMPT]`, which is so recorded after them and never ahead, or
the shutdown, which so never cuts a compaction off part way. Each waits for
whatever of the read is left (`docs/input/history-persistence.md`).

A launch with a full history now reaches its first frame almost as soon as
one without: 4.10 ms in-process, against 3.71 for `configured` and 8.13
before. Even a ↑ sent the moment the composer is up comes back sooner,
13.49 ms from the spawn instead of 16.64, since the read overlapped the
bootstrap instead of preceding it. A launch with no history file pays only
the thread's start, too small to show, and a session idling with ten
thousand entries holds 20 to 30 KB more (`docs/performance/memory.md`).

### The built-ins are compared, not hashed

Every launch brings the built-in skills and agent types in the config home
up to date (`docs/extensions/builtin-updates.md`), which meant hashing all
of them twice: the binary's own copies, 240 KB, to learn this release's
hashes, and the copies on disk, to learn what they hold. Almost every launch
finds them exactly as this release wrote them, so both hashes said what a
comparison says. `build.rs` now takes this release's hashes as it builds the
binary (`builtins::built_hash`), and a copy on disk is first compared with
the binary's own; only one that differs is hashed. A launch with nothing to
sync hashes nothing, which a unit test counts.

That took 0.34 ms off a configured launch and 0.45 ms off the demo. What is
left of the sync, reading the copies and the record, takes about 0.1 ms.

### A checkpoint commit starts no maintenance

After a commit, git starts `git maintenance run --auto`, a second process
that decides whether the repository needs housekeeping, and a launch with
checkpoints on waited for it in the session-start snapshot, as every turn's
snapshot did after it. The checkpoint store never collects garbage
(`gc.auto=0`, so every snapshot stays reachable across a restore's reset),
which leaves that process nothing to do. The snapshot's commit now runs
with `-c maintenance.auto=false`, and a test traces the commit's children
to hold it (`a_snapshot_starts_no_git_maintenance`,
`docs/sessions/checkpoint.md`). That took 2.24 ms off a launch with
checkpoints on, more than the `git --version` above puts back.

## Considered and refused

- **The dynamic loader.** The binary is position-independent and starts with
  34,383 relative relocations, which `LD_DEBUG=statistics` puts at 265,000 to
  315,000 cycles, about 0.13 ms. A non-PIE build would skip them and give up
  address-space randomisation; 0.13 ms is not worth that.
- **Warming the syntax highlighter on a worker at startup.** The first
  highlighted block loads the grammars and the theme, 4.3 ms and 3.8 MB
  resident, and each language's first line compiles that grammar, about
  3 ms more (`docs/rendering/markdown.md`). Loading them on a worker at every
  launch would save the first of those once, and keep 3.8 MB more resident in
  every session, including the many that never show code
  (`docs/performance/memory.md`).
- **The checkpoint snapshot on a worker.** With checkpoints on, the
  session-start snapshot is most of what a launch spends in-process once the
  store holds the tree, 13.4 ms of 16.7 before its commit stopped starting
  maintenance: `git ls-files` to price it, then `add -A`, `commit` and
  `rev-parse`. On a worker it would overlap the first frame,
  but it is the record of the tree before the session touched it, so
  everything that can write to the tree would have to wait for it first: the
  first turn's tools, a `!` command, and the SessionStart hooks, which start
  as soon as the first frame is queued. A wait missed in any of them records
  the session's own edit as part of the tree it started from, and a rewind to
  the first message then keeps that edit. Checkpoints are off unless a
  directory turns them on, and a launch with them off runs no `git` at all,
  not even `git --version`.
