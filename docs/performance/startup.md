# Startup — the first frame as soon as the binary can draw it

## What is held

Starting the app is a wait every session pays, and it is paid again for every
`--continue`, every new pane and every script that opens one. A launch should
cost what its first frame needs and nothing more: work the first frame does
not show waits until after it, and work no launch needs is not done at all.

This page is what a launch costs, where the time goes, and what each fix
bought. Read it before "optimising" startup again: the obvious suspects are
measured below, and some of them cost nothing.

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
  frame itself: nothing the composer needs arrives later.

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

Each launch's environment holds `PATH`, `TERM`, `LANG` and the app's own
directory variables, nothing of the user's. What would leave the machine, and
what changes from one launch to the next, is off: the daily ping, the update
check, the tips and the mascot's moves.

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
| `floor` | | 5.62 | 6.53 | |
| `demo` | 7.16 | 11.74 | 14.29 | 4.66 |
| `configured` | 6.61 | 12.26 | 14.62 | 5.59 |
| `history` | 6.74 | 16.75 | 20.28 | 9.49 |
| `checkpoints` | 6.88 | 26.02 | 30.70 | 19.14 |

Net of the floor, a configured launch took 6.6 ms to its first frame: a
millisecond to the cursor query, the rest in the session's bootstrap.

One configured launch traced step by step, on a config home that had been
used for a while (a provider signed in, skills, an MCP config):

| Step, in order | ms |
| --- | --- |
| `main` to the runtime up | 0.1 |
| `InlineViewport::init`: raw mode and the cursor query's round trip | 0.5 |
| The built-in skills checked against the binary's own copies | 0.65 |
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
its cap took 3.9 ms more to load, and checkpoints, when on, took 13.5 ms more
for a session-start snapshot of a store that already held the tree (a cold
store, the first launch in a directory, took about a third of a second for
the same 40 files).

## What each fix bought

A build after each fix, all of them compared in one run of the probe, a
hundred launches of each per scenario; in-process milliseconds (the
query-to-frame span), median:

| After | `demo` | `configured` | `history` | `checkpoints` |
| --- | --- | --- | --- | --- |
| Nothing: the baseline | 4.66 | 5.59 | 9.49 | 19.14 |
| `git` looked up on `PATH`, not run | 2.73 | 3.60 | 7.15 | 17.44 |
| The backend's tool set built once | 2.78 | 3.39 | 7.42 | 17.57 |
| `providers.toml` read once | 2.28 | 2.97 | 6.74 | 16.63 |

A configured launch's first frame came 12.26 ms after the spawn before
these and 9.72 ms after: 4.1 ms past the floor instead of 6.6.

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
runs. The first snapshot tells that now, and only a session with
checkpoints on takes one. A `git` that is there but broken, such as macOS's
`/usr/bin/git` before the command line tools are installed, used to make
the **Checkpoints** row unavailable; now the row can be turned on and the
snapshots record nothing, the way they do when git fails for any other
reason. A launch with checkpoints off, which is most of them, no longer runs
that stand-in at all.

### The backend's tool set is built once per build

Every attachment that enables a tool, `with_agents`, `with_tasks`,
`with_ask`, `with_skills`, `with_imagegen` and `with_mcp`, rebuilt the
backend's whole tool set: each schema made again, serialized again for the
`/context` page's definitions, and the client cloned with its old copy. The
boundary attaches four to six of them on every build, at startup before the
first frame and again at every `/model` switch, every `/settings` change
that rebuilds and every MCP flip. `LlmBackend::with_tool_attachments` takes
them in one call and builds the set once; a unit test counts the builds.
The set it builds is the one the single attachments build, in the same
order and serialized the same, which is the request prefix a provider's
prompt cache keys on (`docs/llm/prompt-caching.md`).

A backend with agents, tasks, ask and a skill took 560 µs to build one
attachment at a time and takes 185 µs now, `configure`'s own set and the
attachments' together. A step that small is inside one run's noise: the
demo, which builds no `LlmBackend`, moved 0.05 ms the wrong way, and
`history` 0.3 ms.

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
