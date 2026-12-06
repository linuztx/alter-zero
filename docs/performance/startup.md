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
the way a user adds one: a block in the config home's `providers.toml`, laid
over the built-in table every launch parses, naming a stub on a closed
loopback port that nothing on the way to the first frame calls. (A file
standing alone, `ALTER_ZERO_PROVIDERS_FILE`, would skip the built-in table
and time a launch nobody has.) `--offline` times the offline demo, `--cwd
DIR` starts somewhere else and `--env KEY=VALUE` adds to the environment.
The input history starts empty; `--history N` gives every launch N entries
of it, as a long-time user's has (the app keeps the newest 10,000).
Telemetry and the update check are off, so nothing leaves the machine.

A change is measured with `--against PATH`, which puts the build before it
in the stand-in's place: the two builds take turns going first, and the
report closes on the median difference between them. Two builds measured in
separate runs, each against the stand-in, were up to a millisecond apart from
one run to the next; in turns, within one run, they agree to a tenth.

```bash
cargo run --release --example startup_probe -- --bin new/alter-zero --against old/alter-zero
```

Everything below is the release binary on a 120×40 terminal, on a 4-core
x86-64 Linux container (glibc 2.39) whose `PATH` has 16 entries, `git` in the
14th. Every figure from the probe is a median over 41 pairs.

## Where the time went

Before this work the app's own time was **5.7 ms**, with a provider
configured and checkpoints off (the default): 0.6 ms to its query and the
rest from the answer to its first frame. It is **2.4 ms** now: the same
0.6 ms to the query, then 1.8 ms. Separate runs against the stand-in wander
— five over three sittings put this build at 2.3 to 3.0 ms and the one
before it at 5.7 to 6.3 ms — so the change itself is measured in turns
(`--against`): the build with this work paints its first frame **3.4 ms**
sooner, over 41 pairs and again over 101.

The part from `main` to the first frame was taken apart with timing marks put
in `tui::bootstrap` for the investigation (not kept). Of 6.0 ms there:

| Step | Median | What it was |
| --- | --- | --- |
| The `/settings` **Checkpoints** row's availability | 1.59 ms | `git --version`, spawned at every launch, checkpoints on or off |
| Building the backend | 0.89 ms | each of seven `LlmBackend::with_*` steps rebuilt the whole tool set: the schemas, their `ToolDefinition` strings, the client's copy |
| The built-in sync | 0.65 ms | a SHA-256 of every built-in skill and agent file, on disk and embedded, to find the few that changed |
| `providers.toml` and `.env` | 0.2–0.3 ms a read, three reads | read separately for image generation's provisional state, the MCP servers' protected environment, and the model session, each read parsing the built-in provider table |
| The startup query's round trip | 0.33 ms | the terminal's answer; the probe answers at once, a real terminal at its own pace |
| The backend's info for the footer and agent views | 0.30 ms | |
| MCP sources and manager | 0.29 ms | one of the three provider reads is in here |
| The first draw | 0.21 ms | |
| Some forty other steps | 1.2 ms | none above 0.17 ms |

The 0.6 ms before the query is the loader and the runtime: mapping the
binary, the relocations a position-independent executable needs, tokio, the
CLI. The two ways to make the loader's share smaller were already weighed and
refused for reasons that have not changed: packed relative relocations need a
newer glibc than the release promises, and a fixed-address executable gives
up address-space randomisation (`docs/performance/binary-size.md`
*Linker settings*, `docs/performance/text-layout.md`).

## What each change bought

Each row is the probe's `--against` median: the build with the change
against the build just before it, how much sooner it paints its first frame.
Every change is in the work after the terminal's answer.

| Change | First frame sooner by |
| --- | --- |
| [Looking for git instead of running it](#looking-for-git-instead-of-running-it) | 1.4 ms |
| [Assembling the tool set once](#assembling-the-tool-set-once) | 1.0 ms |
| [Comparing the built-ins before hashing them](#comparing-the-built-ins-before-hashing-them) | 0.1–0.2 ms |
| [Taking the built-ins' hashes at build time](#taking-the-built-ins-hashes-at-build-time) | 0.1–0.2 ms |
| [Reading the provider files once](#reading-the-provider-files-once) | 0.4 ms |
| [Reading the input history on a thread](#reading-the-input-history-on-a-thread) | 3.5 ms, with a full input history |
| [Checkpoints on: no git maintenance after a snapshot](#checkpoints-on) | 2.0 ms, with checkpoints on |

### Looking for git instead of running it

The `/settings` **Checkpoints** row says *unavailable* where checkpoints can't
run, and one reason is a missing `git`. That was decided by spawning
`git --version` at every launch — checkpoints on or off, and off is the
default — so the first frame waited on a fork, an `exec` that searched `PATH`
(13 failed tries before `/usr/bin` here), and git's own startup: 1.6 ms by the
trace, 1.4 ms by the probe.

Availability now *looks*: `checkpoint::git_available` walks `PATH`
(`git_on_path`) and asks whether each directory holds an executable `git`, a
`stat` apiece and no process, through `subprocess::find_on_path`, the lookup
the tool shell's `bash`, MCP server commands and herdr already use (absolute
entries only). Whether the git found actually runs (`checkpoint::git_runs`,
the one spawn) is asked only of a store that is on, once, before its first
use: `CheckpointStore::confirm_git` at the top of `seed_checkpoints`, or when
the `/settings` knob turns checkpoints on in a session that started with them
off. A git that is there but does not run retires the store as the pre-flight
probe does, and the row goes unavailable; a launch with checkpoints off starts
no process at all. With checkpoints on nothing changes: the one
`git --version` moved from availability to first use
(`docs/sessions/checkpoint.md` *Wiring*).

The check that the gap was the spawn: with a `PATH` that holds no git, so that
the old build's spawn fails at its first `exec`, the two builds are 0.04 ms
apart.

### Assembling the tool set once

`LlmBackend` is built by a chain — `configure`, then a `with_*` step per
thing attached — and each step that offers a tool (`with_agents`,
`with_tasks`, `with_ask`, `with_skills`, `with_imagegen`, `with_mcp`) rebuilt
the whole tool set: every schema made again, every one serialized again for
the `/context` page's `ToolDefinition`s, and the client cloned with its old
`tools` array only to drop it. About 110 µs a step, and the boundary's chain
took five steps: 0.9 ms of every build, at startup and at every rebuild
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
fingerprint was taken rebuilds the backend at the next refresh, so the
offered set is never left stale (`docs/extensions/mcp.md` *The tool
integration*).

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
the probe puts the first frame 0.1–0.2 ms sooner (two runs).

### Taking the built-ins' hashes at build time

That left one pass, over this release's own copies: the record keeps each
file's hash, so this release's hash must be known to see that the record
still holds it. The shipped history can't stand in for it — a release that
goes back to an older version of a file lists that version's hash where it
was first listed, not last, since the history never repeats a line.

`build.rs` now takes those hashes when it builds the binary: the length and
SHA-256 of every file under `prompts/skills` and `prompts/agents`, the
folders the built-ins are embedded from, in a table sorted by path that
`builtins::built_hash` searches. `plan_sync` takes this release's hash from
it, and hashes only a text the build never saw, which only a test hands it
(a path the table lacks, or a text of another length at one it has). A
relaunch now hashes nothing at all, which a test counts
(`a_relaunch_hashes_none_of_this_releases_own_copies`), and two tests hold
the table to the very bytes the binary embeds, so an edit the build missed
fails the suite instead of making every copy on disk read as the user's own.
The probe puts the first frame 0.1–0.2 ms sooner (0.12 and 0.21 ms in two
runs).

The price is at build time: `sha2` and its small dependencies are compiled
once more, for the build script, and `build.rs` has two jobs instead of one
(`docs/performance/text-layout.md` is the other).

### Reading the provider files once

`providers.toml` and the `/login` key store, `.env`, were read at three
points of every launch — for the skills walk's verdict on the `imagegen`
skill, which needs the ChatGPT sign-in; for the MCP servers' protected
variables; and by the model session — and each read parsed the built-in
provider table, 35 providers in 21 KB of TOML, before laying the user's file
over it: 0.16 ms a parse by a micro-measure.

Now bootstrap reads both once, before the walk (`tui::config::LaunchProviders`),
and hands them on: the walk, `load_mcp_sources` and `ModelSession::resolve`
start from the very same table, so they can no longer disagree about a file
that changed on disk mid-launch either. A re-read mid-session
(`ModelSession::reload_providers`, when `/login` or `/model` opens) reads the
file afresh, as before. The probe puts the first frame 0.4 ms sooner.

### Reading the input history on a thread

The trace above is of a launch with an empty input history, which is a first
run's. ↑ recall and Ctrl+R span every past session because bootstrap read
`history.jsonl` and seeded them before the first frame
(`docs/input/history-persistence.md`), and a long-time user's file sits at the
cap of 10,000 entries. Reading it — a line at a time, the UTF-8 checks, one
allocation per entry — is the largest step of such a launch: with
`--history 10000` the app's own time was 6.0 ms against 2.4 ms with none,
in one sitting.

Nothing on the first frame shows the history, so the read now runs on a
thread started at the top of bootstrap
(`InputHistoryStore::load_in_background`), and `Session::settle_input_history`
seeds the entries the first time anything may read or add to them: a
terminal event (↑, Ctrl+R and a send each start with one), the `[PROMPT]`
argument, recorded after the entries and never ahead of them, and the
shutdown, so the read and any compaction it started finish before the run's
own entries are appended. Each waits for whatever is left of the read, and
nothing once it is seeded. With 10,000 entries the first frame comes 3.5 ms
sooner (3.45 by the probe); with an empty history the two builds are within
the probe's noise (+0.06 ms).

The thread's malloc arena keeps what it touched beside the entries: a
session idling with 10,000 entries holds about 30 KB more anonymous memory,
44 KB with a 4.9 MB history of pasted logs (`docs/performance/memory.md`).

### Checkpoints on

With checkpoints on, a launch takes the session-start snapshot before its
first frame (`docs/sessions/checkpoint.md`): on a warm store that is five git
processes — `git --version` to confirm git runs, `git ls-files` for the size
probe, `git add -A`, `git commit` and `git rev-parse HEAD` — about 2 ms each.
`git commit` started a sixth, `git maintenance run --auto`, which has nothing
to do in a store that never collects garbage (`gc.auto=0`): the store's
commit now passes `-c maintenance.auto=false`, and git's own trace shows no
child (`a_snapshot_starts_no_git_maintenance`). The first frame comes 2.0 ms
sooner with checkpoints on (1.9 and 2.1 ms in two runs), and every turn's
end-of-turn snapshot is 2 ms cheaper too.

The app's own time with checkpoints on is 11.9 ms. What is left is the
snapshot itself, and it sits before the first frame on purpose: it records
the tree as it was before anything this session does, and nothing may write
the tree before it has. Taking it on a worker after the first frame would
leave the first frame at its checkpoints-off time, but every path that can
write the tree — a turn's tools, a `!` shell command, the SessionStart hooks
(which start in the background as soon as the first frame is queued), a
restore on `/resume` or a backtrack, `/clear`'s fresh snapshot — would have
to wait for it. A wait missed in any of them records the session's own edit
as part of the tree it started from, and a rewind to the first message then
keeps that edit. That is a change to the feature's design rather than to its
cost, and is not made here.

## What is left

Of the 2.4 ms the app now takes of its own, about 0.6 ms comes before the
query: the loader and the runtime (above). After the answer, by the trace
above, the largest steps are each a fraction of a millisecond, and none of
them starts a process or reads a file twice: the backend's info for the
footer and the Ctrl+D views (0.30 ms), the first draw (0.21 ms), the temp
tree and its sweep (0.17 ms) and the skills walk (0.14 ms); the built-ins'
sync now reads and compares, and hashes nothing.

Two larger moves are left for a design of their own. One is the
session-start snapshot with checkpoints on (above). The other is the startup
query: the app asks the terminal where the cursor is and waits for the
answer before the bootstrap begins (AGENTS.md invariant 1), so a terminal
slow to answer — one at the far end of an SSH connection — adds its whole
round trip to the first frame. Asking first and reading the answer only
where the first frame needs it would run the bootstrap while the answer
travels, but it reworks the one stdin read the invariant is about.

