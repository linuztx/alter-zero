# Startup — what runs before the first frame

## What is held

A relaunch paints its first frame a few milliseconds after the terminal
answers its startup question. What runs before that frame is what the frame
needs; work that only matters later waits for later, and nothing on the way
starts another process unless a feature that is on needs one.

The work before the first frame is not hidden by anything: the terminal sits
in raw mode with a blank prompt row until it is done. Every launch pays it,
and a launch is something people do dozens of times a day.

## The probe

`examples/startup_probe.rs` is the terminal. It starts the real binary in a
pseudo-terminal, answers its startup query through the session emulator
(`pty::screen::Screen`), and times two moments from the spawn: **query**, when
the app's startup query arrives (the process is loaded, the runtime started,
raw mode on), and **frame**, the end of the first synchronized update after
the answer.

```bash
cargo build --release && cargo run --release --example startup_probe
cargo run --release --example startup_probe -- --offline --runs 41
cargo run --release --example startup_probe -- --env ALTER_ZERO_CHECKPOINTS=1
```

The spawn goes through `setsid`, a shell and `env`, which cost more than the
app's own startup. So every app launch is paired with a launch of a
**stand-in** just before it: the probe itself re-run as a program that puts
the terminal in raw mode, asks the same question and paints one empty frame
when it is answered. The report closes on the median of the per-pair
differences — the app's own time to its query, from the answer to its first
frame, and in all. Pairing is what makes the numbers repeatable: two separate
batches, minutes apart on a busy machine, drifted far enough apart to report a
negative time to the query.

Every launch shares one throwaway home and config home and starts in a small
generated project, after two warm-up launches that pay the first run's writes,
so what is timed is an ordinary relaunch. By default a provider is configured
(a stub on a closed loopback port; nothing on the way to the first frame calls
it); `--offline` times the offline demo, `--cwd DIR` starts somewhere else and
`--env KEY=VALUE` adds to the environment. Telemetry and the update check are
off, so nothing leaves the machine.

Everything below is the release binary on a 120×40 terminal, on a 4-core
x86-64 Linux container (glibc 2.39) whose `PATH` has 16 entries, `git` in the
14th. "Own" times are the probe's medians over 31 pairs.

## Where the time went

Before this work the app's own time was **5.7 ms**: 0.6 ms to its query and
5.1 ms from the answer to its first frame, with a provider configured and
checkpoints off (the default).

The part from `main` to the first frame was taken apart with timing marks put
in `tui::bootstrap` for the investigation (not kept). Of 5.9 ms there:

| Step | Median | What it was |
| --- | --- | --- |
| The `/settings` **Checkpoints** row's availability | 1.53 ms | `git --version`, spawned at every launch, checkpoints on or off |
| Building the backend | 0.87 ms | each of seven `LlmBackend::with_*` steps rebuilt the whole tool set: the schemas, their `ToolDefinition` strings, the client's copy |
| The built-in sync | 0.65 ms | a SHA-256 of every built-in skill and agent file, on disk and embedded, to find the few that changed |
| `providers.toml` and `.env` | 0.2 ms a read, three reads | read separately for image generation's provisional state, the MCP servers' protected environment, and the model session |
| The startup query's round trip | 0.37 ms | the terminal's answer; the probe answers at once, a real terminal at its own pace |
| MCP sources and manager | 0.27 ms | one of the three provider reads is in here |
| The backend's info for the footer and agent views | 0.28 ms | |
| The first draw | 0.24 ms | |
| Some forty other steps | 1.4 ms | none above 0.14 ms |

The 0.6 ms before the query is the loader and the runtime: mapping the
binary, the relocations a position-independent executable needs, tokio, the
CLI. The two ways to make the loader's share smaller were already weighed and
refused for reasons that have not changed: packed relative relocations need a
newer glibc than the release promises, and a fixed-address executable gives
up address-space randomisation (`docs/performance/binary-size.md`
*Linker settings*, `docs/performance/text-layout.md`).

## What each change bought

Each row is the probe's own-time median before and after the change, measured
back to back.

| Change | Before | After |
| --- | --- | --- |
| [Looking for git instead of running it](#looking-for-git-instead-of-running-it) | 5.7 ms | 3.8 ms |
| [Assembling the tool set once](#assembling-the-tool-set-once) | 3.5 ms | 2.5 ms |
| [Comparing the built-ins before hashing them](#comparing-the-built-ins-before-hashing-them) | 2.6 ms | 2.4 ms |

### Looking for git instead of running it

The `/settings` **Checkpoints** row says *unavailable* where checkpoints can't
run, and one reason is a missing `git`. That was decided by spawning
`git --version` at every launch — checkpoints on or off, and off is the
default — so the first frame waited on a fork, an `exec` that searched `PATH`
(13 failed tries before `/usr/bin` here), and git's own startup: 1.5 ms by the
trace, 1.9 ms by the probe.

Availability now *looks*: `checkpoint::git_on_path` walks `PATH` and asks
whether each directory holds an executable `git`, a `stat` apiece and no
process. Whether the git found actually runs is asked only of a store that is
on, once, before its first use: `CheckpointStore::confirm_git` at the top of
`seed_checkpoints`, or when the `/settings` knob turns checkpoints on in a
session that started with them off. A git that is there but does not run
retires the store as the pre-flight probe does, and the row goes unavailable;
a launch with checkpoints off starts no process at all. With checkpoints on
nothing changes: the one `git --version` moved from availability to first use
(`docs/sessions/checkpoint.md` *Wiring*).

The check that the gap was the spawn: with a `PATH` that holds no git, so that
neither build starts one, the two measured 4.1 and 3.9 ms.

### Assembling the tool set once

`LlmBackend` is built by a chain — `configure`, then a `with_*` step per
thing attached — and each step that offers a tool (`with_agents`,
`with_tasks`, `with_ask`, `with_skills`, `with_imagegen`, `with_mcp`) rebuilt
the whole tool set: every schema made again, every one serialized again for
the `/context` page's `ToolDefinition`s, and the client cloned with its old
`tools` array only to drop it. About 110 µs a step, and the boundary's chain
took five steps: 0.87 ms of every build, at startup and at every rebuild
after it (`/model`, a `/settings` knob, an MCP server connecting).

Now a step records what it attaches and empties the set
(`LlmBackend::tools_changed`); the set is assembled from everything attached
the first time anything reads it (`assemble_tool_set`, behind a `OnceLock`),
and a turn sends the client with it. Nothing on the way to the first frame
reads it: the loop's bottom-of-pass bookkeeping (`after_iteration`) does, so
on a launch the one assembly left runs after the first frame's draw. The
test counts assemblies (`a_backend_assembles_its_tool_set_once_however_many_tools_attach`).

The MCP servers' specs are taken from the manager at that first read rather
than when `with_mcp` ran. The boundary reads a new backend at the bottom of
the loop pass that built it, and a server set that moved after its
fingerprint was taken rebuilds
the backend at the next refresh, so the offered set is never left stale
(`docs/extensions/mcp.md` *The tool integration*).

### Comparing the built-ins before hashing them

Every launch brings the built-in skills and agent types on disk up to date
(`docs/extensions/builtin-updates.md`), and what tells an untouched copy from
an edit is the SHA-256 of what is on disk, looked up in the shipped history.
That hashed every file, about 240 KB of them, and then hashed this release's
own copies to compare: two passes at every launch, for files that on all but
the launch after an update hold exactly this release's bytes.

Now the plan hands the read this release's version of each file it ships
(`builtins::Shipped`), and the read compares as it goes: a file that holds
those bytes is known by the hash it was handed, and only a file that parts
from them is hashed, from the bytes the two shared. A relaunch hashes nothing
on disk, which the tests count (`an_ordinary_launch_hashes_no_file_on_disk`).
The skills' sync went from 0.50 ms to about 0.3 ms by a micro-measure, and
the probe's time from the answer to the first frame from 2.0 to 1.7 ms.

One pass is left, over this release's own copies, about 0.2 ms: the record
keeps each file's hash, so this release's hash must be known to see that the
record still holds it. The shipped history can't stand in for it — a release
that goes back to an older version of a file lists that version's hash where
it was first listed, not last, since the history never repeats a line. The
hashes could be made at build time, but only with a second build of `sha2`
for the build script in every release build, and a build script that does a
second, unrelated job (`build.rs` lays out the idle text and nothing else).
Not taken.
