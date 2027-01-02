# The smoke suite — `scripts/smoke.sh`

`scripts/smoke.sh` drives the real binary inside a real terminal (tmux) and
**asserts** on what it painted. It is the only automated coverage of the
terminal I/O boundary — `src/main.rs`, `src/tui/`, `term.rs` — so it polls
for the state it expects and exits non-zero on a mismatch, which lets it gate
a commit or a CI job. This page is the map of the suite's *structure*; what
each phase checks lives in the phase file's own header comment, and the
environment rules the fixture states are in `docs/architecture/design.md` ("The smoke
suite defines its own environment").

## Layout

```
scripts/smoke.sh              the runner: discovery, scheduling, logs, summary
scripts/smoke/lib.sh          the fixture + vocabulary every phase sources
scripts/smoke/selftest.sh     the readers' and the selector's own tests
scripts/smoke/phases/         one file per phase: NNN-slug.sh
  001-first-turn.sh
  005-bottom.sh
  …
  107b-imagetransmit.sh
  115-telemetry.sh
  116-update.sh
  117-fastmode.sh
  …
  121-slowstream.sh
```

A **phase** is one self-contained scenario: a file that sources the library,
calls `smoke_begin`, drives the app through its own tmux server and asserts
as it goes. The runner's job is only to find the files, run them — on a pool
of parallel workers — and report. Nothing about a phase lives anywhere but in
its file, which is what makes the suite extensible: adding coverage is adding
a file, and removing it is deleting one.

The suite used to be a single 12,000-line script that ran its 115 phases one
after another, shared one config home and one tmux server across all of
them, kept a 130-line cleanup function naming every session and temp dir by
hand, and checked the first 44 phases in one 1,200-line assertion block two
thousand lines below the drives it read from. Splitting it was mechanical
(every assertion survived verbatim); the structural changes are the ones
below.

## Running it

```bash
cargo build && scripts/smoke.sh          # everything, in parallel
scripts/smoke.sh -j 2                    # two workers
scripts/smoke.sh --serial                # one phase at a time, in phase order
scripts/smoke.sh 55 66 107b              # only these phases
scripts/smoke.sh 50-60 permission        # a range; a slug/title substring
scripts/smoke.sh --skip 115              # everything but
scripts/smoke.sh --failed                # re-run what failed last time
scripts/smoke.sh --changed               # what your branch can break, committed or not
scripts/smoke.sh --since HEAD~2          # the same, compared with any commit
scripts/smoke.sh --shard 1/3             # the first of three equal parts
scripts/smoke.sh --list                  # phases, tags, last durations
scripts/smoke.sh -v                      # every phase's whole log
scripts/smoke.sh target/release/alter-zero
bash scripts/smoke/phases/055-permission.sh   # ONE phase, output live
bash scripts/smoke/selftest.sh                # the readers + selector, no app, no tmux
```

`--list` and every selection go through the phase readers in `lib.sh`
(`smoke_phase_id`, `smoke_phase_slug`, `smoke_phase_title`,
`smoke_phase_tags`) and the selector built on them. Those are the suite's own
weak point: a reader that returns nothing does not fail, it selects the wrong
phases — a BSD-`sed` incompatibility in the `title` and `tags` readers left
every query matching the file-name slug alone, and took `serial` off the one
phase that needs it. `scripts/smoke/selftest.sh` pins them over fixture
headers in under a second. CI runs it before the phases under GNU `sed`, which
accepts the readers' old form, and again in a macOS job under BSD `sed`, the
one that rejected it. Touch `lib.sh` or `smoke.sh` and run it.

### The phases a change can break

The whole suite is minutes, and most changes can touch a fraction of it.
`--changed` runs that fraction: it compares the working tree with where the
branch left `origin/main` (`--since REF` names another base) and picks a phase
that

- **changed itself**, a new one included;
- **shares a page with the change**: the phase cites a page under `docs/` that
  the change edits, or that the header of a source file it touches cites (the
  first 40 lines, before and after). Naming the page is already the rule for
  both, so nothing has to be kept in step for this to work;
- **looks for words that went**: a quoted string the change took out of `src/`
  is in the phase. A hint or a title is waited for by phases about something
  else, which no page connects.

Replayed over the last 31 merges that changed source, with the phases as they
were before each, it picks 81 of the 87 phases those merges went on to edit
and takes a median 26 % of the suite's time (31 % on average). So it is what
to run as you go, not proof: CI runs every phase on every push. A change to
something every phase runs through (`term.rs`, the event loop, `lib.sh`,
`Cargo.toml`) can break one no page points to, so the runner names the file and
says to run them all once. A base it cannot find is an error, never an empty
selection that passes.

The runner prints one line per phase as it finishes — `ok`/`FAIL`, the
counter, id, slug and duration — and on a failure the phase's `FAIL:` lines
under it with the path of its log. Every phase's full log (each pane the
phase captured, under a `==== …` header, exactly what the old script printed
inline) lands in `target/smoke/logs/NNN-slug.log`; `target/smoke/times`
remembers each phase's duration so the next run schedules the longest first,
and `target/smoke/failed` feeds `--failed`. The exit status is 0 only when
every phase passed.

A phase run on its own writes the same log to the terminal and cleans up
after itself; `SMOKE_KEEP=1` (or `-k` on the runner) keeps its temp tree for
a post-mortem. `SMOKE_STARTUP_MS`, `SMOKE_JOBS`, `SMOKE_TIMEOUT`, `SMOKE_OUT`
and `SMOKE_BIN` are the environment spellings of the knobs.

## Isolation: per phase, not per suite

`smoke_begin` gives each phase, in a temp tree of its own (`$SMOKE_TMP`, one
`rm -rf` at exit):

- **its own tmux server** on its own socket — every `tmux …` call in a
  phase is a shell function routing to `-S $SMOKE_TMP/tmux.sock`, so two
  phases can never see each other's sessions or paste buffers, and the
  suite's `set-clipboard on` never reaches the developer's server;
- **its own config home** (`$SMOKE_CFG`), skills root and agents root, spelled
  into `$CFG_ENV` / `$CFG_ENV_NOHIST` / `$APP` exactly as before — so a
  standing permission rule, a `/model` choice or a `/settings` value one
  phase persists is invisible to every other (the old suite had to `rm -f`
  the shared `permissions.json` between the permission phases by hand);
- **its own sessions root** (`ALTER_ZERO_SESSIONS_DIR=$SMOKE_TMP/sessions`),
  spelled out even though the app now keeps rollouts under the config home:
  for a long time they fell back to `$HOME/.alter-zero/sessions` whatever the
  config dir was, and every run left a few hundred dummy-backend sessions in
  the developer's own `/resume` picker. `scripts/smoke.sh --sweep-leaked`
  lists what older runs left there (the offline backends' model names give
  them away); `--yes` deletes them;
- **`$HOME` moved into the tree** as well, so there is no path by which the
  binary under test — or tmux, or git, whatever a phase's own env string
  says — reaches the developer's home: `~/.alter-zero`, `~/.agents`,
  `~/.claude/skills`, `~/.tmux.conf` and `~/.gitconfig` all resolve to an
  empty directory that
  dies with the phase (the checkpoint store supplies its own git identity).
  A phase that tests HOME-relative behaviour sets its own;
- **a tmux server that reads no configuration file** (`-f /dev/null`): a
  developer's `default-terminal` or status-line settings would change what
  the app paints;
- **`$TMPDIR` pointed into the tree**, so a bare `mktemp -d` — and the app's
  own scratchpad — land inside it;
- the sanitized environment (`smoke_sanitize_env`: every `*_API_KEY`, every
  `ALTER_ZERO_*`, `OLLAMA_HOST`, `NO_COLOR`, the display variables unset;
  telemetry (and the announcements with it, which Phase 225 turns back on
  against a stand-in collector), the update check, the spinner tips, the banner mascot's
  animation (whose moves, dealt afresh every session, would put a different
  pose in every capture of a fresh screen and a frame in every byte count of
  an idle one —
  Phases 159 and 160 turn it back on, `docs/screen/mascot-animation.md`) and the project's
  `AGENTS.md` exported off; the permission mode exported `manual`, since a session starts
  in auto, where the dummy's writes never ask, and the prompt phases are
  about the prompt — Phase 64 unsets it to cover the default; and
  **Verbose output** exported on, since by default a run of reads, searches,
  listings, shell commands and MCP calls folds into one collapsed line and the
  phases assert on the per-call cells — Phases 146, 147, 177 and 178 unset it
  to cover the default,
  `docs/tools/tool-groups.md`; and **Auto recap** exported at never, since
  five minutes without a key would have a conversation recapped mid-phase on
  a machine slow enough to get there — Phases 179 and 206 set a wait of their
  own, and type the terminal's focus reports in, which a tmux nobody is
  attached to never sends, `docs/slash-commands/recap.md`; and **Prompt
  suggestions** exported off, since a suggestion in the empty box is not the
  bare prompt the phases wait for — Phase 221 turns it on,
  `docs/input/prompt-suggestion.md`), run before the
  phase's first launch, so a phase run on its own is as hermetic as one run by
  the suite.

That isolation is what makes the parallel runner *correct* rather than
merely fast: the phases were already independent scenarios on separate
sessions, but they shared a server and a config home, so "run them at once"
was not a safe transformation until each carried its own.

## The vocabulary (`scripts/smoke/lib.sh`)

| helper | what it does |
|---|---|
| `launch [-c DIR] [-w REGEX \| -n] SESSION COLS ROWS [CMD]` | `tmux new-session` sized as given (CMD defaults to `$APP`), then **waits for the composer prompt** instead of sleeping 0.4s and hoping. `-w` waits for another pattern, `-n` not at all (a shell pane, a `--help` run). |
| `submit SESSION TEXT` | type the text, pause `SMOKE_TYPE_SETTLE` (0.2s — an Enter riding straight on a key burst is read as part of a paste), press Enter |
| `keys SESSION KEY…` / `type_text SESSION TEXT` | `send-keys` with key names / literal text |
| `pane SESSION [capture opts]` | `capture-pane -p`; `-S -N` reaches scrollback, `-e` keeps the SGR escapes |
| `wait_for SECS SESSION [capture opts --] [grep opts] PATTERN` | poll until the pane matches; 1 on timeout |
| `wait_pane SECS SESSION … PATTERN` | the same wait, **printing the last capture** so the phase can assert on — and log — the frame that satisfied it |
| `wait_row SECS SESSION ROW TEXT` | until the pane's row ROW (1-based) reads exactly TEXT, trailing blanks trimmed, printing the last capture: the wait for a key that **moves** the screen (below) |
| `wait_settled SECS SESSION … PATTERN` | matches AND two identical samples 0.2s apart: the settled layout after a reply, not a mid-stream frame |
| `wait_summaries SECS SESSION COUNT [capture opts]` / `count_summaries CONTENT` | "the COUNTth turn settled": the committed turn summaries on screen, **whatever verbs they wear** (`SUMMARY_RE`, below) |
| `poll SECS COMMAND ARGS…` | the generic form for a compound condition |
| `wait_file` / `wait_gone` | a file that matches; a session whose app exited |
| `has CONTENT … PATTERN` / `lacks` / `pane_has SESSION …` | the predicates the waits are built on |
| `expect_has CONTENT [grep opts] PATTERN MESSAGE` / `expect_lacks` / `expect_eq` / `expect_ne` / `expect_file_has` | one assertion each: on a miss, `fail MESSAGE` |
| `fail MESSAGE` | record a failed check — `FAIL: Phase N — MESSAGE` on stderr — and keep going: a phase is a scenario, and the later checks usually say more about what broke |
| `note TITLE` / `dump TITLE CONTENT` | a `==== Phase N: TITLE ====` section marker (over a captured pane) in the log |
| `work_dir [NAME]` | a short working directory under the phase's isolated HOME, so the footer's workspace row renders the cwd as `~/{NAME}`. A phase asserting that row's path or the branch after it must launch in one, with `$APP_ABS`/`$BIN_ABS` |
| `smoke_on_exit CMD…` | run at teardown — a stub server to kill |
| `FOOTER_RE` / `footer_model_re CHAIN` / `footer_mode_re MODE` / `footer_end CAPTURE` | the session footer's rows (`docs/screen/footer.md`): the dummy's model row behind its `◆`; a model row whose names behind `◆` read exactly CHAIN — a model, its modes, its provider in parentheses and what follows (`stub-model \(stub\) · 1 MCP task`) — which a page naming the model on its own row (`stub-model · ≈…`) never matches; the workspace row, behind its `▸`, ending on a permission mode; the line number of the footer's last row, for "flush at the bottom" |
| `count_bare_prompts` / `count_rules` / `count_footers` / `count_msg_lines` | the "exactly one input box on screen" counters the resize phases share |

A turn's summary opens on its mark, then the past tense of the status verb it
ended on (`✻ Hatched for 3s`, `✻ Percolated for 1m 5s` —
`docs/screen/status-indicator.md`), and a turn that runs past 30s ends on a
later verb than it opened on. So a phase that waits for *a* turn to settle
matches `SUMMARY_RE`, the lib's pattern of the mark and every past tense
(`-E "^$SUMMARY_RE"`, or `wait_summaries` to count them), and only a phase that
must tell turns apart on one screen names a turn's own verb —
`SUMMARY_TURN1`…`3`, since a launch's turns end `Hatched`, `Percolated`,
`Tinkered`, … in order while each stays under 30s — and a phase that finds the
live status line by its word writes `"${VERB_TURN1}…"`, the word a launch's
first turn, an agent's and the `/spinner` preview open on.
A real session opens on a random verb, so the lib pins the suite's first one
to `VERB_TURN1` (`ALTER_ZERO_FIRST_VERB`, exported and in every launch
string) — a phase that builds its own launch string inherits the export.
`app::tests::turn` pins the pattern, its copies in the standalone scripts,
the per-turn names, `VERB_TURN1` and that export to the verb table, so a
verb added, dropped or reordered fails `cargo test` rather than a smoke
run.

A slash-palette row opens on the selection's `→ ` marker or the two-space
inset every other row wears, so a phase finds one by `PALETTE_ROW`
(`-E "${PALETTE_ROW}fast"` — the `/fast` row, highlighted or not) rather than
by a bare `^/`, which no row starts with any more and which would leave a
negative check passing whatever the palette showed.

Every timeout is a **cap**: a wait returns the moment the state holds, so
the suite runs at the app's speed on a fast machine and still passes on a
slow one. The rule the old script stated for itself still holds — *poll for
the state, never fixed-sleep and hope* — and the fixed sleeps that remain are
the ones that are part of the fixture (the 0.2s between typing and Enter; a
window a negative assertion needs to stay open; a pause that is the thing
being measured).

## Writing a phase

```bash
#!/usr/bin/env bash
# Phase 116 — the /foo page opens, lists its rows and closes on Esc
# smoke: tags=serial            ← only if the phase measures time
#
# Why this exists, what it drives, what it proves. The header comment is the
# phase's documentation; the runner's --list shows the first line.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

S116="${S}_foo"
launch "$S116" 100 30
submit "$S116" "/foo"
page="$(wait_pane 3 "$S116" -F "Foo rows")"
dump "the /foo page" "$page"
expect_has "$page" -F "❯ 1. First row" "the page did not list its first row"
expect_lacks "$page" -F "dummy_model_name" "the page did not displace the footer"
keys "$S116" Escape
wait_for 3 "$S116" -E "$FOOTER_RE" || fail "Esc did not close the page"
```

- Name the file `NNN-slug.sh` with the next free number; the id, slug and
  title all come from the file, so there is nothing to register anywhere.
  A letter suffix (`107b`) is for a phase that extends its neighbour.
- `S` is the session-name prefix; name every session `${S}_something` and
  give the phase its own sizes — the frame is whatever the scenario needs.
- Capture the panes you assert on and `dump` them: on a failure the log is
  the evidence, and the old script's habit of printing every capture is what
  made its failures diagnosable from a CI log alone.
- Everything the phase creates goes under `$SMOKE_TMP` (`mktemp -d` does
  this by itself); the harness removes the tree and kills the server, so a
  phase needs no cleanup code — the old suite's per-phase `kill-session`
  lines are harmless and can stay when a phase relaunches a session name.
- A phase that needs the app in a temp cwd passes `-c "$dir"` to `launch`
  and uses `$BIN_ABS`/`$APP_ABS`; one that re-enables checkpoints must do so
  only in such a cwd (docs/sessions/checkpoint.md — a restore runs `git clean`).
- **A phase that reads the footer's path or branch launches in `work_dir`.**
  Each phase's HOME is its own temp tree, so the repo cwd no longer
  abbreviates to `~/…`: it renders absolute, and the workspace row cuts it
  in its middle to keep the permission mode whole. An assertion on the path,
  or on the branch that shares its row, would then pass or fail on how deep
  the developer happened to clone. `~/work` is six columns wherever the repo
  lives. It cost more when the footer was one row: a 43-character checkout
  path cut `· 1 shell` to `· 1 sh…` at 80 columns, failing Phase 42 and
  silently timing out Phase 43's wait for the same text.
- **Anchor on the footer's rows, not on what used to sit beside them.** The
  model row opens on `◆` and ends on the model's provider,
  ` · N shells` or the gap before the gauge; the workspace row opens on `▸` and the cwd. A pattern that leans on a
  neighbour (`stub-model · ~/ctx`, from the one-row footer) times out the day
  the neighbour moves. `FOOTER_RE`, `footer_model_re` and `footer_mode_re`
  name each row by its own shape.
- **Wait for the row a key moves, not for text it brings into view.** A
  scroll or a step in a pager shows text that was often on screen already —
  the key before it left it there — so a `wait_for` that text returns before
  the key has landed, and the read after it races the key. The next key then
  goes out before the last one drew, and both can reach the app in one
  frame. Phase 157 failed both ways on a busy CI runner while passing every
  time on a fast machine: its → walk waited for a prompt, a reply and a call
  that were all on screen from the top, read a row one frame early, and sent
  keys fast enough that two → reached the pager between draws (which the app
  collapsed into one step until each press became a move of its own,
  `docs/rendering/transcript-navigation.md`). `wait_row` waits on the row the key is
  meant to change — the window's top row after a step, the row under a pin
  after a scroll — whose text holds only once every key has landed.
- **After a resize, wait for what only the new width paints.** tmux resizes
  its own screen at once, but it tells the app at most once per 250 ms a
  pane: a resize sooner after the last one waits for tmux's timer. Until
  then, the frame the app painted at the old width stays on the resized
  screen, cut and rewrapped by tmux, and it can pass a check that asks only
  for some text, or for its absence. The phase then runs on ahead of a
  resize the app hasn't been told about. Phase 188 narrowed right after a
  widening and failed about one run in two that way, its check passing on
  the chopped wide frame. Wait for rows that only a frame at the new width
  has, such as a line wrapped where that width wraps it, or a hint row
  whole.
- **Wait for a turn to start before waiting for it to end.** A settle loop that
  breaks on the *absence* of the status line samples before the first frame
  paints on a loaded machine, breaks at once and races the turn. Phases 58 to
  63 each open with `wait_for 20 … "esc to interrupt"` for that reason; Phase
  62 failed exactly that way in a full parallel run while passing alone.
- **One instance per conversation at a time.** The alter-zero recording a
  conversation holds it (`docs/sessions/session-lock.md`). A second instance
  on the same conversation shows it read-only under the open-elsewhere
  notice, and the keys it is sent, type-ahead included, are the notice's
  (`f` forks, `n` starts a new conversation, `q` quits). A phase that runs
  instances side by side gives each a conversation of its own: Phase 107e
  copies the sessions directory for each run. One that relaunches on a
  conversation waits for the last instance to be gone first (`wait_gone`, as
  Phase 118's `sm_quit` does), not a fixed sleep: a relaunch that wins the
  race against the old process's exit shows the notice.
- A phase whose assertion is a **measurement** — a latency, a byte count over
  a window — tags itself `# smoke: tags=serial` so the runner holds it until
  the parallel pool has drained and runs it alone.

## Speed

Two things make the suite faster than the monolith it replaced, and neither
changes what a phase checks:

1. **Parallelism.** The phases are independent by construction now, so the
   runner packs them onto `-j` workers — by default twice the CPU count,
   capped at eight — longest-known first. The suite is wait-bound, not
   CPU-bound: an app streaming at 45ms per chunk and a shell loop sampling it
   every 100ms use almost nothing, so the wall time divides by roughly the
   worker count until the longest phases (~40s each) bound it.
2. **Waiting for the state instead of a fixed time.** Every launch waits for
   the prompt rather than 0.4s and every poll samples at 100ms — a robustness
   gain more than a speed one (a slow machine no longer races a fixed sleep),
   and the two phases the faster fixture exposed as sampling-sensitive now
   wait for the row they go on to assert (31 accepts the `now` age a
   same-second picker shows; 105 waits for the details page's tail before
   reading it).

Measured on a 4-core machine driving the debug binary, the same 115 phases:

| run | wall time |
|---|---|
| the old monolithic script | 21m16s |
| `scripts/smoke.sh --serial` (one phase at a time) | 21m04s |
| `scripts/smoke.sh -j 4` | 5m16s |
| `scripts/smoke.sh -j 8` (the default here) | 2m38s |

The serial figure is the honest one: a phase's time is the dummy's own
streaming and the waits that are part of its fixture, so the polling launches
save about what the per-phase servers cost, and the packing is the whole
gain. A phase
that measures time (a latency, a byte count over a window) can tag itself
`# smoke: tags=serial` to run alone after the pool drains — none needed it at
`-j 8` on four cores, but the door is there for one that does.

**Across machines**, `--shard K/N` runs the Kth of N parts of the selection.
Phases are dealt out in turn, since neighbours are usually about one feature
and cost alike. CI splits the suite in three (`docs/distribution/release.md`
*CI*): one runner took 12 minutes, and from its phase times the parts come to
4 to 5 each. The selftest holds the parts to covering every phase exactly
once, because a phase in none of them would fail nothing.

## What the runner catches that a phase cannot

A phase keeps going after a failed check (the later checks say more), so its
exit status is the count of failed checks, not the last command's. The one
failure a phase cannot report on itself is a bash abort — an unbound
variable under `set -u`, a syntax error — which ends the script before its
remaining checks run; bash prints `file: line N: …` for those, and the runner
marks the phase failed when its log carries that line, whatever the exit
status said.
