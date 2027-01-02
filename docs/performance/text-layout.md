# The idle text layout — the code a session keeps in memory is the code it runs

A session at rest — launched, nothing typed, no MCP server — is the state
this app spends most of its life in, and its resident memory there is the
number `docs/performance/memory.md` exists to keep small. Measuring what the plugin
system (`docs/extensions/plugins.md`) costs there turned up something that had nothing
to do with plugins: **most of an idle session's memory is the binary's own
code, an idle session runs about a megabyte and a half of it, and eight to
ten megabytes of it were resident anyway** — a figure that moved by a
megabyte whenever a change shifted where the linker put things, the plugin
system's own code included, none of which runs in a session without a
plugin. This page is that measurement, the fix, and what the fix leaves.

The fix is one linker script. The functions an idle session runs are listed
in `layout/idle-functions.txt`; `build.rs` has the linker put them side by
side in a section of their own, `.text.idle`, ahead of the rest of the code.
The original comparison below measured that change against no layout at
all. [Selecting generic functions by type](#selecting-generic-functions-by-type)
measures the next change against a binary that already had the layout, and
[With MCP servers](#with-mcp-servers), [In use](#in-use) and
[Resumed, and in everyday use](#resumed-and-in-everyday-use) what the list has
taken in since: the code of a session that is not empty any more.

## The measurement

The original layout comparison ran on one x86_64 Linux machine (4 cores,
15 GB, kernel 6.18, ext4, rustc 1.94.1 linking with its bundled `rust-lld`), with
`scripts/text_layout.sh`, which is checked in so the numbers can be taken
again:

- **A session at rest, in the state sessions are really in.** A list
  profiled on an empty config home works there — the figure falls by five
  megabytes — and on a config home that has been used it falls by two. A
  session with a provider signed in to runs a different
  startup from the offline demo's — a real backend, an HTTP client, the
  key store, half a dozen state files' readers — and those functions,
  unlisted, were as scattered as ever. So the script makes the state it
  measures, by driving the binary under test through a short session of
  its own, and no file in it is in a format the script knows:
  - **a configured session** — the state nearly every session is in: a
    provider with a key and a model that thinks chosen from its listing, a
    turn taken, a theme, a setting and a permission mode changed, in a git
    checkout with an `AGENTS.md`;
  - **a first run** — an empty config home and the offline demo backend;
  - **with plugins** — the configured session with a plugin on that brings
    a skill, a command, an agent and a hook, the hook trusted in the review;
  - **the first launch of a day** — the configured session as it sends the
    telemetry ping, checks for an update and says there is one, and hears
    something new from the Alter Zero team;
  - **with MCP servers** — the configured session with four servers
    connected: one it starts, and three over HTTPS, signed in to, open to
    anyone and with a key ([With MCP servers](#with-mcp-servers));
  - **a resumed conversation** — the configured session started with
    `--continue`, going on with the two turns below
    ([Resumed, and in everyday use](#resumed-and-in-everyday-use));
  - **after two turns** — the configured session once the agent has thought,
    read, written, edited and run something and answered in markdown, `/` was
    opened and closed, and the next message was answered ([In use](#in-use)):
    one with a provider spoken to in Chat Completions, one in Anthropic's
    format and one in OpenAI's Responses;
  - **with the agent's other tools** — the first of those, once the agent has
    kept a checklist, loaded a skill, started another agent, run three calls
    side by side, asked a question and left a command running;
  - **with an MCP tool** — the session with the four servers after two turns,
    once the agent has looked up two of their tools and used them;
  - **in everyday use** — the session after two turns, once its user has done
    what users do beside sending messages
    ([Resumed, and in everyday use](#resumed-and-in-everyday-use)).

  Nothing leaves the machine: a stub on the loopback is the provider, the
  telemetry collector, the release page and the MCP servers, over HTTPS as
  they all are. What the first launch does once a day (the ping, the update
  check, the look for announcements) lands there, so the launches that are
  measured find it done, as a session that is not the day's first does. Each launch is in a 120×40 pane of a private tmux
  server, in an environment holding `PATH`, `TERM` and nothing of the
  user's. `measure` waits for the banner, then eight seconds, reads `VmRSS`,
  `RssAnon` and `RssFile` from `/proc/{pid}/status` and the resident part
  of the binary's executable mapping from `/proc/{pid}/smaps`, and reports
  the median of five launches.
- **In both states a binary's file can be in.** How much of a mapped file
  is resident depends on how it reached the page cache. A fault maps the
  whole block of cache the page sits in (and, where blocks are small, the
  sixteen pages around it — the kernel's fault-around), and a file **read
  from disk** sits in larger blocks than one **just written**. A binary
  just installed is in the second state and the same binary after a reboot
  is in the first, so `measure` takes both: once on a fresh copy, once after
  dropping that copy's cache and reading it back. They differ by a megabyte
  or two, which is why two builds measured in different cache states cannot
  be compared at all.
- **What an idle session runs.** `scripts/text_layout.sh profile` runs the
  same launches under valgrind's callgrind for 150 seconds, long enough for
  the banner mascot's nap (`docs/screen/mascot-animation.md`), and lists every
  function that executed.
- **Whose pages are resident.** The present bit of every page of the
  executable mapping (`/proc/{pid}/pagemap`), joined to the symbol table.

## Where an idle session's memory is

The shipped binary (`dist` profile, `docs/performance/binary-size.md`) laid out the
linker's default way — `ALTER_ZERO_TEXT_LAYOUT=0` — in a configured session:

| A configured session at rest, read from disk | Resident |
|---|---|
| The binary's code | 10.44 MB |
| The rest of what is file-backed — the binary's constants, relocations and unwind tables, the shared C library and its kin | 4.31 MB |
| Anonymous — the heap, the stacks, the data the loader relocates | 1.11 MB |
| **Total** | **15.86 MB** |

Most of it is the binary's code. And callgrind's answer to how much code a
configured session needs at rest, out of the binary's 12.3 MB of it:
**874 functions, 1.43 MB**. (A first run needs 746 functions and 1.18 MB;
the `release` build, which inlines less, 1,614 functions and 1.25 MB out of
14.1 MB.)

## Why eight megabytes are resident for the one and a half that run

Memory is resident by the page, and the kernel maps more than the page that
faulted: the sixteen pages around it at least, the whole cache block where
blocks are large. So what decides how much code is resident is not how much
runs but **how scattered it is** — and the linker's default order is the
order its inputs arrive in, crate by crate and codegen unit by codegen
unit, which scatters what an idle session runs across all twelve megabytes.
Nearly every 64 kB window of the code has something in it that ran once at
startup, so nearly every window is resident.

Two consequences follow, and the second was measured before the cause was
understood:

- **Code is resident whether it runs or not.** Nearly all of the code a
  session at rest never runs — the providers it is not signed in to, the
  pickers it has not opened, the plugin system with no plugin installed —
  sits between functions that did run once, so its pages come in with
  theirs.
- **The figure moves with any change.** The plugin system added 0.6 MB of
  code to the `release` binary (13.5 to 14.1 MB), none of which a session
  with no plugin runs, and a configured session's idle figure rose by
  0.55 MB just written and 0.95 MB read from disk (14.75 to 15.30, 16.11
  to 17.06 MB). That was not a cost of the code added. It was where the
  linker happened to put the next thing.

That second one is why this is fixed here rather than worked around per
feature: a budget measured in resident megabytes cannot be kept against a
layout that hands out a megabyte at random.

## The layout

rustc gives every function an input section of its own —
`.text.{mangled name}`, `.text.unlikely.{mangled name}` for one marked cold
— so a linker script can gather functions by name. The one `build.rs`
writes (`layout/script.rs` is the generator; `build.rs`'s other job, the
built-ins' hashes, is in `docs/extensions/builtin-updates.md`) is short:

```
SECTIONS
{
  .text.idle :
  {
    /* configured first-run plugins daily mcp resumed … everyday */
    *(
      ".text._ZN4core3fmt5write17h*" ".text.unlikely._ZN4core3fmt5write17h*"
      …
    )
    /* configured plugins daily mcp resumed … everyday */
    *( … )
    /* first-run */
    *( … )
    …
  }
}
INSERT BEFORE .text;
```

`INSERT` makes it an addition to the linker's default script rather than a
replacement, so everything not named is laid out exactly as it was. GNU ld
and lld both read it. A pattern that matches nothing is not an error, and
the cold twin of each pattern matters: an idle session runs plenty of
functions marked cold (a vector's first growth is one), and the first
version of the list, without it, left 67 of them where they were.

**The list** is `layout/idle-functions.txt`, written by
`scripts/text_layout.sh profile` from the two builds people run — `release`
and `dist`, whose function names differ where one inlined what the other
did not — as the union of what each executed. Linux builds from the checkout
use Rust's **v0** symbol names (`.cargo/config.toml`). They spell out the
type arguments, so a startup JSON reader can sit with the other startup
code without bringing every other JSON reader along. The profile keeps the
types but masks the crate disambiguators (`Cs…_`) and short base-62
backreferences (`B…_`) whose offsets can move when a hash changes length.
A final `*` covers optional local suffixes such as `.llvm.123` and `.6455`.

v0 also numbers a module's `impl` blocks (`Ms0_`) and a function's closures
(`s_0`) by their place. One more ahead of them renames every function in the
block, though none of them changed and none is new, so these numbers are
masked as well. v0.25.0's list lacked 117 of the functions the next version's
`release` build runs at rest, 74 KB of them; masked, it lacks the 73 that are
new to it. The mask takes nothing else along.

LLVM sometimes gives several names to one body. Callgrind can report
`Instant::checked_add`, for example, when the input section is named for
`SystemTime::checked_add`. The generator uses `nm -S` to include all names
at the same address and size, counting their bytes once. Without that step
twelve of the configured `release` session's shared bodies stayed scattered
outside `.text.idle` even though their reported names were listed.

**The fallback** is `layout/idle-functions-legacy.txt`. Cargo's environment
flags can replace the checkout's flags, and a package built from another
working directory may not read them. `build.rs` uses the flags Cargo actually
passed, not the presence of the config file, to choose the list. Both
`-Csymbol-mangling-version=v0` and `--codegen=symbol-mangling-version=v0`
select the v0 list, whether joined or split. The last mangling option wins.
Legacy Rust names end in `17h{16 hex}E`; only that hash distinguishes
instances, and it changes with the crate version. Keep the old
path-and-wildcard layout for these builds and for the precompiled standard
library in a v0 build. Neither layout changes which code is linked or when
anything runs.

**The list is in groups, and a group is one run of code.** A linker places
the sections one input statement matches together, so each `[group]` of the
list is a statement of its own, in the list's order. A group is what the same
scenarios run, and is named by them: `[mcp mcp-tools]` is what only a session
with servers does, `[everyday]` what no other session here does. They come in
the order of the scenarios above, what all of them run first and those with the
most in common side by side. So a session touches the groups that name it, and
one that runs a part of what another adds keeps that part and not the whole. A
feature that is not always on joins as a scenario of its own in the script.

In the v0 profile a configured session runs 2,402 patterns. A first run adds 42,
plugins 285, the day's first launch 1,498, MCP servers 712, a resumed
conversation 914, two turns 1,304, the two other formats 61 and 38, the agent's
other tools 618, an MCP tool 109 and everyday use 528. That makes 71 groups. The
nine largest hold 85% of it. Just over half of them are of four functions or
fewer, most of which run on one timing and not on another, and cost nothing.

Each scenario had two groups before: what a later one runs as well, and what it
alone does. That is too coarse for twelve. What two turns run would be spread
over all that the agent's other tools and everyday use add, and every session in
use would keep 0.4 to 0.5 MB more, by the sizes in the profile and windows of
64 kB.

**The build script** asks for the script on the `alter-zero` binary's link
(`cargo::rustc-link-arg-bins`: `-T {script}`, never on a test or an
example), and stands aside where it does not apply:

| Build | Laid out? |
|---|---|
| `cargo build --release`, `--profile dist`, a Linux target | yes |
| a `dev` build (`cargo build`, `cargo test`) | no — the script adds some thirteen seconds to a link on four cores, for a binary nobody leaves idling |
| macOS | no — another object format; its linker orders by exact symbol names, which change with every build |
| `-fuse-ld=gold` / `mold` in the flags | no, with a warning — gold has no `INSERT`, mold reads no `SECTIONS` |
| `ALTER_ZERO_TEXT_LAYOUT=0` | no; `=1` lays a `dev` build out too |

The binary behaves the same either way. Only where its functions sit
differs.

## What the original layout bought

`scripts/text_layout.sh measure`, the median of five launches (three for a
first run), megabytes resident at rest — just written, then read from disk —
and, after them, how much of that is the binary's code.

**A configured session**, the state nearly every session is in:

| | Just written | Read from disk | Of which its code |
|---|---|---|---|
| `release`, `main` before the plugin system | 14.75 | 16.11 | 9.33 / 10.06 |
| `release`, with the plugin system, default order | 15.30 | 17.06 | 9.99 / 11.07 |
| `release`, with the plugin system, laid out | **9.38** | **10.22** | 4.03 / 4.32 |
| `dist`, with the plugin system, default order | 13.96 | 15.86 | 9.00 / 10.44 |
| `dist`, with the plugin system, laid out | **8.02** | **8.90** | 3.07 / 3.30 |

**A first run** — an empty config home, the offline demo:

| | Just written | Read from disk | Of which its code |
|---|---|---|---|
| `release`, `main` before the plugin system | 14.20 | 15.73 | 9.09 / 10.11 |
| `release`, with the plugin system, default order | 14.49 | 16.57 | 9.45 / 10.88 |
| `release`, with the plugin system, laid out | **8.91** | **9.98** | 3.84 / 4.13 |
| `dist`, with the plugin system, default order | 12.88 | 15.18 | 8.09 / 9.94 |
| `dist`, with the plugin system, laid out | **7.84** | **8.51** | 3.09 / 3.30 |

**With a plugin on** (a skill, a command, an agent and a trusted hook; no
`main` row, which has no plugins):

| | Just written | Read from disk | Of which its code |
|---|---|---|---|
| `release`, default order | 15.60 | 17.22 | 10.09 / 11.02 |
| `release`, laid out | **9.65** | **10.44** | 4.15 / 4.32 |
| `dist`, default order | 14.39 | 16.42 | 9.32 / 10.76 |
| `dist`, laid out | **8.29** | **9.08** | 3.13 / 3.31 |

`.text.idle` is 3.1 MB in the `dist` binary and 4.0 MB in the `release`
one, so the code resident at rest is now about the section, where it was
most of the binary. The anonymous part is the same in every row of a table:
the layout moves no data.

The "default order" rows are what the plugin system would have shipped as:
its code is in them, unlaid, and the figure is above `main`'s by whatever
the linker's order happened to cost that day.

## What the original layout cost

- **Link time.** Rebuilding the `release` binary after an edit to
  `src/main.rs`: 1.07 s without the script, 1.84 s with it (rustc's bundled
  `rust-lld`). In a `dev` build, which has more functions left to match,
  1.35 s and 2.64 s — the reason `dev` builds are left alone. The script
  has one statement per group rather than per function: a linker walks its
  input sections once per statement, so all the patterns of a group share
  one walk.
- **Binary size.** 8 bytes in `release`, 72 in `dist`.
- **Nothing at run time.** The same functions, in a different order. If
  anything the ones that run together now share pages and TLB entries.

## When a small sort brings in a large one

Two new files in `BUILTIN_SKILL_FILES` took the list from 20 to 22.
`builtins::plan_sync` collected the files' states into a `BTreeMap` at
startup. On the pinned Rust toolchain that collects into a vector and
stable-sorts it, switching from insertion sort to driftsort above 20
entries. Callgrind traced one call to `driftsort_main` to this collection,
not to the mascot. In a Linux x86_64 `release` build the five new sort
patterns brought 486,007 bytes into `.text.idle` for 6,102 bytes of
functions that ran. The three `sort::stable` patterns matched 86 instances
each.

The planner now inserts the states directly. This keeps the same lookups
and read order without a bulk sort. Regenerating the profile also brought
the mascot's entrance and the footer's `cwd_spans` into the idle section.
`tests/text_layout.rs` flags a profile that brings the large stable sort
back. Check the caller then, rather than filtering out sort symbols: the
list must describe what really runs.

The sync change and the refreshed layout together, against `085b5044`
(x86_64 Linux 7.3, Btrfs, rustc 1.94.1). These are medians of nine
configured launches per build with the mascot on, using the fixture and
eight-second wait above but alternating builds and taking a fresh copy on
disk for **each** launch. The `v0.22.0` tag measured 11,400 KiB RSS in
`release` under the same conditions.

| Build | `.text.idle` (KiB) | Idle RSS (KiB) | Anonymous (KiB) |
|---|---:|---:|---:|
| `release` | 5,124 → 4,650 | 12,952 → 11,456 | 1,440 → 1,440 |
| `dist` | 4,000 → 3,510 | 11,336 → 10,040 | 1,208 → 1,208 |

The saving is in file-backed pages, not the heap. RSS can fall by more
than the section shrank because the newly grouped functions no longer
bring in the pages that used to surround them. The exact saving depends
on the page cache; it is not a test threshold.

## Selecting generic functions by type

Legacy names differ only in the hash for many instances of one generic
function. In `release`, 12 of the 139 JSON struct decoders and 4 of the
93 thread spawners ran in a configured session, but whole families ended
up on the startup pages. The v0 profile selects by type instead. In `dist`
the configured trace matched 1,709 KiB of bodies and their patterns took
an estimated 1,759 KiB, against 1,708 and 3,184 KiB with legacy names.
These are symbol-size estimates, not RSS: multiple local definitions can
share a name, and `.text.idle` also includes the other scenarios.

Against `d4c228ab` on Linux x86_64 (kernel 7.3, Btrfs, rustc 1.94.1), the
same alternating fresh-copy procedure as for the sort above gave these
medians. Each configured row uses nine pairs, the other rows three pairs
each. The mascot was on. The earlier 10,040 KiB reading is not the baseline
for this run: even copies of the same file vary with the page cache.

| Build and session | `.text.idle` (KiB) | Idle RSS (KiB) | Anonymous (KiB) |
|---|---:|---:|---:|
| `dist`, configured | 3,510 → 2,020 | 10,092 → **8,496** | 1,208 → 1,216 |
| `release`, configured | 4,650 → 1,955 | 11,308 → **8,984** | 1,444 → 1,444 |
| `dist`, first run | 3,510 → 2,020 | 9,940 → 8,212 | 1,096 → 1,096 |
| `dist`, with plugins | 3,510 → 2,020 | 10,192 → 8,612 | 1,248 → 1,248 |

The configured `dist` median fell **15.8%**, from 9.86 to **8.30 MiB**;
the nine new readings ranged from 8.01 to 8.81 MiB. The resident executable
mapping alone fell from 3,768 to 2,236 KiB. In a separate check with
`scripts/text_layout.sh measure --runs 3` on Btrfs, the medians after
reading back from disk were 9,244 → 7,644 KiB. Neither cache state sets a
ceiling for other machines or configurations.

The trade-off is longer names in the unmapped symbol table, about 544 KiB
more on disk for `dist` (`docs/performance/binary-size.md`). The Linux
flag applies to dependencies and development builds too, but the linker
script still runs only for the builds in the table above. This needs no
change to startup work, provider or plugin discovery, or the mascot.

## What a stale list costs

v0.25.0's list was taken the day before its release. In the tree after it the
list was taken once more, and then came a few more features that do something
at startup: `/cd`'s band, the classifier's record of the session, the strip's
floor, more of MCP. **Sixteen functions, 11 KB of them**, ran in an idle
session from outside `.text.idle`. Each sat in a 64 or 128 kB window of its
own, and the windows came to 1.4 MB (`dist` builds, a configured session at
rest, KiB, medians of five):

| | Its code, resident | of it outside `.text.idle` | RSS |
|---|---:|---:|---:|
| v0.24.0 | 2,080 | 164 | 7,596 |
| v0.25.0 | 2,060 | 120 | 7,532 |
| the tree after it | 3,620 | 1,556 | 9,176 |
| with the lists taken again | 2,128 | 80 | 7,704 |

Read back from disk, where the windows are larger, the tree after it took 11.2 MB
and takes 8.3. A `release` build, the one people make from source, fared worse.
It inlines less, so it has more functions to miss: 34 of them, 32 KB, the event
loop's own among them. It took 10.7 MB just written and 13.9 MB read back from
disk, where v0.25.0's takes 8.0 and 8.5, and takes 7.9 and 8.7 with the lists
taken again. (The sessions measured here were not quite like people's yet, whose
take more: *A list is as good as its fixture*.)

Nothing said so: the list is valid and the section is in the binary either
way, and the memory is only seen by someone who measures. So the script now
says which functions a list lacks. `check` runs a session of each scenario
under callgrind, side by side, which takes under two minutes on four cores. It
names what ran outside the section that the list doesn't have, and `measure`
reports how much of the code is resident out there. One missing function is no
failure, since each costs a window and some run on one timing in ten. More than
eight windows in a scenario are.

CI runs `check` over a `release` build (`.github/workflows/idle-layout.yml`), on
every push to `main` and on a pull request that changes the lists or what takes
them. On any other it doesn't: one that adds a function to the startup would
have to take the profile again to pass, and two that did would conflict over the
lists.

It has to be the build people make. The `release` profile is incremental, and
the job's cache action sets `CARGO_INCREMENTAL=0`, as CI does for its other jobs.
rustc then compiles the crate in 16 units instead of 256, so other functions are
inlined and other ones are left to be called. The job's first run was over such a
build. It counted 123 functions the list lacks at rest, in 32 windows, and 316
after two turns, in 66, though the profile had just been taken. Whoever builds
with the variable set does pay for them: that build takes 10.5 MB at rest and
21.7 after two turns, where the usual one takes 8.0 and 17.1.

`profile` had a fault of its own, which `check` brought to light. It looked
the session up by its command line and found the tmux server, which had been
told the same words, so the dump it asked for never came. What it read was the
one callgrind writes as the session ends, with the way out in it. The dump has
to be asked for in the session's own environment, too: valgrind listens on a
pipe with the user in its name, and the session's environment names none.

## With MCP servers

A session with MCP servers was in none of the scenarios, and *What it leaves*
said so. It is not a small thing to leave out. It runs a TLS client, an HTTP
client and all that reads what a server offers, about as many functions again
as the rest of the startup, and none of them were together. With one stdio
server 5.3 MB of code was resident, and with one over HTTPS 7.4 to 7.7 MB, in
v0.24.0 as in v0.25.0, where a session without any had 2 MB.

The scenario connects what such sessions connect:

- **A server it starts**, given an environment variable.
- **One the user has signed in to**, whose token has run out since, as it has
  at a day's first launch: the session renews it and keeps the new one. It
  speaks today's protocol, the others the one before.
- **One open to anyone**, which is asked how it is signed in to all the same,
  and sends its answers as events, in chunks, under a session id. It is up after
  the others, since servers don't come up together, and what the session had
  made of their tools is made again.
- **One with a key** in an `Authorization` header.
- **Certificates like a real server's**: a chain of three, with an RSA, a P-384
  and a P-256 key, since each kind is other code to verify.
- **A hundred and twenty tools**, which is more than a request takes along, so
  the session keeps the catalog `toolsearch` loads from
  (`docs/tools/tool-search.md`), and instructions, prompts and resources beside
  them.

Each session shows its `/mcp` page once it has been looked at, and the script
stops unless the four read `✔ connected`: a list taken from servers that failed
would look like any other. **`profile` looks at three such sessions of each
binary**, because some of what one runs hangs on which of its threads gets
there first. Each is watched past half a minute, when the connections nobody
uses are closed.

**Look at what the servers leave out.** The group had passed for whole with three
of the four in it. The fourth, signed in to, brought some forty functions more,
59 KB of them, which every session with a hosted server like it would have run
from outside the group.

With more than twenty tools the manager's specs, its fingerprint and
`toolsearch`'s catalog each called for the large stable sort (*When a small
sort brings in a large one*). Each entry goes to its place as it comes now.

RSS at rest, `dist` builds (KiB, medians of five, for the 300 tools of 25):

| | v0.25.0 | Before | After |
|---|---:|---:|---:|
| One stdio server, 5 tools | 11,160 | 12,752 | 8,976 |
| One over HTTPS, 5 tools | 13,928 | 15,344 | 10,460 |
| Two over HTTPS, 90 tools | 16,812 | 18,032 | 11,116 |
| One over HTTPS, 300 tools | 21,476 | 23,096 | 11,780 |
| of which its code | 7,712 | 9,184 | 4,116 |
| The scenario's four, just written | 17,956 | 18,500 | 12,028 |
| The scenario's four, read from disk | 21,220 | 22,868 | 12,848 |

The last two rows are the script's own (`measure --mcp`). A session with many
tools has a smaller heap as well (`docs/performance/memory.md` *An MCP server's
tools*), which is the other half of what it saves. The TLS library's
hand-written assembly stays where it is: an object of it is one section, which
no pattern can split.

## In use

A session is at rest between turns too, and that is where it is for most of
its life. A turn runs more than twice the code the startup does, and what it
adds was in no list. So a session that had taken one kept most of the
program: in v0.25.0 11.8 MB of its 14.1 MB of code in a binary just written and
13.2 MB in one read from disk, and v0.24.0 as much. The first launch of a day
is the same on a smaller scale: it checks for an update and sends the telemetry
ping, each over HTTPS, and keeps what that took.

What a turn runs depends on how it goes, so the scenario's are as a user's:

- **In auto mode**, where a session is until it is told otherwise. A model is
  asked about a command before the command runs.
- **The model's words come a few at a time**, so a file is drawn while it is
  being written, and a command's output while it runs.
- **The next message** takes the first turn along, with its calls and their
  results. That is 25 functions the first turn doesn't run, in 15 windows.
- **After a pause** that message finds its connection closed, and resumes the
  TLS session on a new one. `profile` sends one more when it has waited.
- **Beside the conversation** the model is asked for its title and for the
  message its user is likely to send next, and gives both.
- **In three formats**, a session each: Chat Completions, Anthropic's, which a
  Claude sign-in or key is spoken to in, and OpenAI's Responses, which a ChatGPT
  one is. What writes and reads each is some forty functions of its own, 46 KB
  of them. The list first had the first format's alone. With the other two in it
  a session in one of them takes 0.6 to 0.8 MB less, and about 1 MB less read
  from disk. In a `release` build it is 1.6 to 1.9 MB, and 3.3 to 3.5.

**Callgrind makes a session some fifty times slower, and the stub slows down
with it.** At the pace it has otherwise, a whole call could be there at once.
Nothing was drawn on the way then, and the eleven functions that draw were
missing from the list. With the next message's twenty-five they kept 2.1 MB of a
`release` build around them, and 3.9 MB once it was read back from disk, where a
single function can keep a block of 1.3 MB. What found them was a session at full
speed with a breakpoint on each function outside the section. In one laid out by
the present lists that stops at `_start`, in cryptography picked by what the
processor can do (callgrind's can do less than most), and at one or two small
functions more. Some of what hangs on which thread is first comes up in no look.
And with several servers the standard library's record of its threads is
rebalanced from the other end: callgrind gives each new thread a higher address,
Linux a lower one.

The highlighter sorts a theme's scopes, which are more than twenty, so two
turns do need the large stable sort (*When a small sort brings in a large
one*). By type that is one copy of it. With legacy names all of them come
along.

RSS (`dist` builds, KiB, `measure`'s medians of three, just written and read from
disk):

| | v0.25.0 | Before | After |
|---|---:|---:|---:|
| The first launch of a day, just written | 14,460 | 15,440 | 9,780 |
| The first launch of a day, read from disk | 17,500 | 18,136 | 10,328 |
| After two turns, Chat Completions, just written | 23,784 | 25,116 | 16,936 |
| After two turns, Chat Completions, read from disk | 25,708 | 27,208 | 17,468 |
| of which its code | 13,476 | 15,160 | 5,456 |
| After two turns, Anthropic's format, just written | 24,256 | 25,856 | 17,456 |
| After two turns, Anthropic's format, read from disk | 26,108 | 28,080 | 18,296 |
| After two turns, Responses, just written | 24,220 | 25,628 | 17,384 |
| After two turns, Responses, read from disk | 25,880 | 27,708 | 17,928 |

## Resumed, and in everyday use

Two turns are a start, and what comes after them was in no scenario. Whatever
the agent or its user did for the first time brought in code from all over the
program, and the code stayed: 1.0 MB more of a `dist` build for a turn stopped
with Esc, 0.8 MB for a file named with `@`, 2.3 MB of a `release` build for a
command left running. Nor was a conversation that is gone on with. `--continue`
reads the rollout, takes its records over and draws the conversation from its
first line, its code highlighted, and such a session took nearly what it had
taken in v0.24.0.

Four sessions stand for that now. What each ran that the list lacked, in a
`release` build:

| | Functions | Their size | Windows |
|---|---:|---:|---:|
| A resumed conversation | 174 | 178 KB | 56 |
| The agent's other tools: a checklist, a skill, another agent, three calls side by side, a question, a command left running | 556 | 517 KB | 108 |
| Two MCP tools, looked up and called | 126 | 135 KB | 56 |
| Everyday use | 579 | 427 KB | 98 |

**Everyday use** is what people do beside sending messages. The terminal is
resized, the transcript opened with Ctrl+O and the picker with `/model`, a `!`
command run, a message taken back before anything came. The permission mode is
changed, a command allowed in it and stopped with Esc. A message that names a
file is sent while a turn runs, and the window is left until the recap comes. A
paste, Ctrl+R, `?`, `/settings`, `/context`, `/diff`, `/resume`, `/compact`,
`/clear` and the prompt history came to 0.4 MB each at most and are left out.

**Every step waits for what the last one leads to**, since callgrind makes a
session fifty times slower. Where a step has to come while the model is at work,
the work waits for the script: a command runs until there is a file, and a
message is taken back from a model that says nothing for ten minutes.

RSS (`dist` builds, KiB, `measure`'s medians of three), and in brackets how much
of the binary's code is resident outside the section:

| | v0.25.0 | Before | After |
|---|---:|---:|---:|
| A resumed conversation, just written | 18,820 | 18,072 (3,500) | 13,804 (144) |
| A resumed conversation, read from disk | 22,348 | 21,256 (5,760) | 14,488 (200) |
| After two turns, just written | 23,716 | 17,860 (972) | 17,188 (336) |
| After two turns, read from disk | 25,576 | 19,140 (1,804) | 18,048 (592) |
| With the agent's other tools, just written | 24,684 | 23,140 (5,604) | 18,348 (336) |
| With the agent's other tools, read from disk | 26,340 | 24,756 (6,828) | 19,300 (592) |
| With MCP tools used, just written | 27,912 | 22,176 (3,224) | 19,760 (464) |
| With MCP tools used, read from disk | 29,872 | 24,040 (4,684) | 20,560 (848) |
| In everyday use, just written | 25,264 | 23,160 (5,732) | 18,492 (464) |
| In everyday use, read from disk | 26,792 | 25,900 (7,928) | 20,012 (1,240) |

A `release` build saves more: in everyday use 26,032 fell to 19,344 KiB just
written, and 28,324 to 20,704 read from disk. The sessions at rest take what they
took. Most of what is left outside is the TLS library's assembly.

## A list is as good as its fixture

`check` compares a list with sessions like those the list was taken from. What
they leave out is missing from both, and nothing says so. So the fixture is like
what people have, down to what looks like detail:

- **A model that thinks**, as nearly all do.
- **A checkout with a commit and a branch.** An empty `.git` was enough to pass
  for one, and the footer had no branch to show.
- **Two terminals.** Most have to be asked which they are. A few say so in
  `TERM_PROGRAM`, and that is other code. The first run is in one of those, in a
  small window the project's name doesn't fit.
- **A host whose name is not of letters alone**, as the telemetry collector's
  isn't. It takes 11 KB of other code to read. The stub's collector goes by its
  address, which takes the same.
- **An update to be told of**, and proof that it was: a day whose check failed is
  noted like any other.
- **A question from the Alter Zero team**, which a configured session has
  skipped and a first run hasn't, and something new on another day. It is read
  from its file at every launch for as long as it is out.
- **Tools whose arguments are written as the TypeScript SDK writes them, as the
  Python one does and by hand**, each with its keys in another order.
- **A model that answers what it is asked beside the conversation.** The stub
  said `Stub reply 1.` to that too, which is no title and no suggestion, so
  nothing that reads, shows and saves them ran: 27 functions, in 13 windows of
  a `release` build.
- **A provider with an address of each kind**, as most have. A connection to it
  is made another way, which is two functions more. `localhost` has both where
  `/etc/hosts` gives it both, and `profile` stops where it doesn't.

The first two and the terminal that says which it is were missing from the first
list on. They hid 19 functions that a configured session runs at rest, 10 KB of
them, in 13 windows of a `release` build. With all the rest listed that build
took 9.8 MB for them just written and 12.0 MB read from disk, and takes 7.9 and
8.7 with these listed too. What people have, then, is this (a configured session
at rest, KiB, medians of three):

| | v0.24.0 | v0.25.0 | Before | After |
|---|---:|---:|---:|---:|
| `dist`, just written | 8,160 | 8,912 | 9,864 | 7,640 |
| `dist`, read from disk | 10,820 | 11,620 | 13,448 | 8,488 |
| `release`, just written | 9,652 | 9,816 | 12,060 | 8,100 |
| `release`, read from disk | 11,496 | 12,060 | 16,204 | 8,864 |

What was tried and added nothing: kitty's and GNOME's terminals, skills and
instructions of the user's own, and a long prompt history.
`the_profiled_sessions_are_like_peoples` in `tests/text_layout.rs` wants one
function of each thing above that has one.

## What it leaves

**It is one profile of twelve states.** A session with hooks of its own, or
signed in to a provider whose sign-in has a startup step of its own, runs
functions no scenario here ran; they sit in the ordinary code, as everything
did before. So does the code of most pages once one has been opened, and what
speaks Ollama's format or Google's. The scenarios are the script's
(`scenario_configured` and its kin); one more is one more function there and
one more row in `scripts/text_layout/lists.py`.

**A stale list degrades, it does not break.** A listed function that no
longer exists matches nothing. A function that newly runs at startup and is
not listed sits in the ordinary code and costs what any scattered function
costs — a 64 kB window, or a whole block of the cache in a file read from
disk — until the list is taken again, so the figure creeps back toward the
old one a window at a time rather than falling off a cliff.
Take both lists again after a change to what the scenarios run, at each release
and after a toolchain bump; `check` says whether it is due. Start without
`RUSTFLAGS` or `CARGO_ENCODED_RUSTFLAGS` set:

```bash
scripts/text_layout.sh profile               # checkout default: v0
RUSTFLAGS='' scripts/text_layout.sh profile  # legacy fallback
cargo build --release                        # link the default again
cargo build --profile dist --locked
scripts/text_layout.sh measure target/release/alter-zero target/dist/alter-zero
```

`profile` inspects both binaries, including with `--no-build`. It looks for
v0 names containing the application crate, not just any `_R` symbol (even
legacy binaries have v0 allocator shims). It refuses a mixed pair rather
than writing a union of the two formats over either list.

What cannot degrade quietly is the mechanism: `tests/text_layout.rs` checks
the list's form and the generator in every run of the gate, and, where the
binary under test was laid out, that `.text.idle` is really in it, ahead of
`.text`, executable and holding a plausible share of the code. CI's smoke
job forces the layout onto its `dev` build (`ALTER_ZERO_TEXT_LAYOUT=1`) so
that check runs on every pull request and the suite drives a binary linked
the way a shipped one is. A toolchain that mangled names another way would
show up there as a near-empty section.

**The rest of what is resident stays.** In the original comparison a
configured session of `dist`, read from disk, had 3.30 MB of code, 4.49 MB
of other file-backed pages and 1.11 MB anonymous. Two parts of the binary's
file were looked at:

- `.rela.dyn` (0.47 MB; 0.78 MB in `release`) is read whole by the dynamic
  loader at startup, and `.data.rel.ro` (0.35 MB; 0.53 MB) is written by it
  — the price of a position-independent executable. Packed relative
  relocations (`-z pack-relative-relocs`) would shrink the first to a few
  tens of kilobytes, but a binary linked with them needs glibc 2.36 and the
  release is built against 2.35 on purpose (`docs/distribution/release.md`). A
  fixed-address executable would need neither section, and would give up
  address-space randomisation for the program's own code. Both refused.
- `.rodata` has no stable names to order by.

## Regenerating, and looking

```bash
scripts/text_layout.sh profile [--idle SECS] [--no-build] [--names DIR]
scripts/text_layout.sh check [--windows N] [--SCENARIO]… BINARY…   # what ran that the list lacks
scripts/text_layout.sh measure [--runs N] [--SCENARIO] BINARY…     # --configured, --first-run, --plugins, --daily, --mcp, --resumed, --turns, --anthropic, --responses, --tools, --mcp-tools, --everyday
scripts/text_layout.sh measure --config-home DIR [--env KEY=VALUE]… BINARY…   # your own config home, copied
scripts/text_layout.sh section BINARY…    # .text.idle beside the rest of the code
ALTER_ZERO_TEXT_LAYOUT=0 cargo build --release   # the same build without it, to compare
ALTER_ZERO_TEXT_LAYOUT=1 cargo test --test text_layout   # the binary check, on a dev build
```

`profile` and `check` need valgrind, and everything tmux, python3, git, openssl
and binutils. Sessions are run side by side, each with a stub and a tmux server
of its own: a `profile` is sixteen of each build, eight minutes once the two are
built.
