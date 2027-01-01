# AGENTS.md

Instructions for coding agents working in this repository. Claude Code loads
this file through `CLAUDE.md`, together with the TUI design guide
(`docs/architecture/tui-design.md`); Codex, and alter-zero itself
(`src/project_doc.rs`), read this file alone and stop at **32 KiB**, which a
unit test holds it under: rules live here, rationale lives in `docs/`.

**Read the `docs/` page for an area before you change it.** A source file's
header comment names its page by repo-root path; otherwise look the area up in
[`docs/README.md`](docs/README.md), which maps every folder, source directory,
slash command and key to its pages. What looks arbitrary in this code is usually
a bug someone already paid for, and the page says which.
[`CONTRIBUTING.md`](CONTRIBUTING.md) has the human-facing setup, the subtree
test suites and the commit style.

Alter Zero is an inline terminal coding agent: one Rust crate (edition 2024,
toolchain pinned by `rust-toolchain.toml`) of over 400k lines, with ~9,700 unit
tests beside the code and ~230 smoke phases. With no provider configured it runs
an **offline demo** (`stream::dummy`), which most UI work and the whole smoke
suite drive.

## Working style (standing instructions)

- **TDD is rigid.** No production code before a failing test you watched fail
  for the right reason (the feature missing, not a typo). Red → minimal Green →
  Refactor; code written before its test is deleted and re-derived from the
  test. A bug fix starts with the test that reproduces the bug. The one
  exception is the terminal I/O boundary, `src/main.rs` + `src/tui/`: verify it
  by running the app and smoke phases.
- **Design before implementing** a feature or non-trivial change: explore the
  code, ask clarifying questions one at a time, propose 2–3 approaches with a
  recommendation, agree on one, then write it into `docs/`. Trivial fixes skip
  the ceremony, never the failing test.
- **Docs move with the code.** A `docs/` page that no longer matches the code is
  a bug; update `docs/architecture/design.md` when behaviour changes,
  `docs/architecture/tui-design.md` when what the screen shares changes (a
  page, cell, band, glyph, colour role, key, hint or wording), and the user
  guide in `docs/guides/` when a user will notice the change. A new page
  goes in the folder whose code it covers, with a row in that folder's
  `README.md` and in `docs/README.md`'s A–Z table, and is named in the header
  comment of each file it explains. A new command, page or hook trigger joins
  every list its siblings are in: grep the README and `docs/` for a sibling's
  name (`/fork` for `/worktree`) and add the new one to each list that names
  it. Cite pages by repo-root path; moving one means updating every reference
  (`grep -rn 'docs/<folder>/<page>.md' .`).
- **Commits**: one logical change each, with a short imperative subject and a
  body saying what was wrong and why this fixes it. The human contributor is
  author and committer; no attribution trailers, assistant or tool names, or
  session links, in commits or pull requests. Branches are
  `<type>/<short-kebab-description>` (`feat/`, `fix/`, `perf/`, `docs/`, …).
  User-visible changes go in `CHANGELOG.md` under `[Unreleased]`; never bump the
  version or edit a released section.

## Run the smallest check that can fail

The full suite is the last step before a commit (CI runs it on every push), not
a "does it still work" button. After an edit, run the targeted check for what
you touched; widen only when the change crosses a boundary. Costs on a warm
`target/`, 8-core Apple-silicon Mac:

| Command | Cost | Run it |
| --- | --- | --- |
| `cargo check --lib` | ~6 s | to see whether it compiles |
| `cargo test --lib <module>::` | ~9 s after an edit, 0.4 s otherwise | **after every edit** — the default loop |
| `cargo test --lib` | ~44 s | for a full unit pass mid-change |
| `cargo test --test <name>` | 12–35 s | when a binary-facing seam changed (below) |
| `cargo fmt --check` · `cargo doc --no-deps --lib` | 2 s · 4 s | before commit; doc also after moving or renaming a public item |
| `cargo clippy --all-targets -- -D warnings` | ~23 s | before commit, or after a lint-visible change |
| `cargo test` | ~2 m 20 s | **once**, at the end |
| `scripts/smoke.sh <id>` | 2–20 s a phase | when the terminal boundary changed |
| `scripts/smoke.sh --changed` | a quarter of the suite, as a rule | before you finish such a change: the phases it can break (`docs/testing/smoke.md`) |
| `scripts/smoke.sh` (every phase) | minutes | only for `term.rs`, the event loop, rendering geometry |
| `cargo build --release`, `--example …` | 40–60 s, plus a second profile in `target/` | only when the task needs a release artifact |
| `cargo build --profile dist` | ~4½ min, ~2 GB, never incremental | only when the task is the shipped binary (`docs/performance/binary-size.md`) |

A filter matches every test whose path contains it, so `app::tests` covers all
of `src/app/` for the cost of one file: prefer one wider filter to two runs, and
pass several after `--` (`cargo test --lib -- app::tests::login term::`).
`--skip` is a substring too; nearly everything but the environment-dependent
modules is `cargo test --lib -- --skip pty:: --skip background::tests:: --skip llm::exec::`.

| You changed | Run |
| --- | --- |
| `src/app/<area>.rs` | `cargo test --lib app::tests::<area>` (tests often in `src/app/tests/<area>.rs`) |
| `src/ui/` | `cargo test --lib ui::`, plus a smoke phase if it is visible |
| `src/llm/` provider or wire | `cargo test --lib llm::`; its live test (`--ignored`, spends real tokens) only if the user asks |
| `providers.toml`, `src/llm/config.rs` | `cargo test --lib llm::config` (pins the shipped providers and `snake_case` spellings) |
| `src/tui/`, `src/main.rs` | `cargo build && scripts/smoke.sh --changed`; `cargo test --bin alter-zero` for the few pure helpers there |
| `src/term.rs` | `cargo test --lib term::`, then the smoke phases that paint the change |
| a public item moved or renamed, a `mod.rs` re-export | `cargo test --test api_surface` + `cargo doc --no-deps --lib` |
| `src/cli.rs`, `--help`, argument parsing | `cargo test --lib cli::` + `cargo test --test cli_help` |
| `src/headless.rs`, `src/tui/headless.rs`, anything `-p` reaches | `cargo test --lib headless::` + `cargo test --test headless` + `scripts/smoke.sh 153` |
| `src/pty/`, `src/subprocess.rs` | `cargo test --lib pty::` or `subprocess::`; `cargo test --test detached_exec` if the detach or the helper re-exec changed |
| `src/mcp/`, `src/llm/mcp/`, the `mcp` CLI | `cargo test --lib mcp::` (both modules) + `cargo test --test mcp_cli`; `--test mcp_tools_memory` when what is kept of a server's lists changed |
| `src/plugins/`, the `plugin` CLI | `cargo test --lib plugins::` + `cargo test --test plugin_cli` |
| `prompts/*.md` | the tests of the module that `include_str!`s it (`grep -rn 'prompts/<file>' src`) |
| `prompts/skills/`, `prompts/agents/` | `scripts/shipped_history.sh --check` + `cargo test --lib -- llm::skill:: llm::subagent::` |
| `build.rs`, `layout/`, `scripts/text_layout.sh`, `scripts/text_layout/` | `cargo test --test text_layout` (`ALTER_ZERO_TEXT_LAYOUT=1` relinks a dev binary with the layout and checks the section) |
| a per-turn, per-request or per-picture allocation | the matching `tests/*_memory.rs` gate |
| work at startup, a new always-on thread or channel | `cargo build --release`, then `scripts/text_layout.sh check target/release/alter-zero` (what newly runs that the layout's lists lack; CI runs it on `main`) and `measure` (`docs/performance/text-layout.md`) |
| what a keystroke waits behind (`src/frame.rs`, the loop's order, per-frame work) | unit tests count the work; time it with `cargo run --release --example latency_probe -- --scenario <shape>` (`docs/performance/input-latency.md`) |
| `scripts/smoke.sh`, `scripts/smoke/lib.sh` | `bash scripts/smoke/selftest.sh` (under a second) |
| `scripts/ci_test.sh`, a new `tests/live_*` or `tests/*_memory` file | `bash scripts/ci_test_selftest.sh` |
| `scripts/smoke/phases/` | `cargo build && scripts/smoke.sh <ids>`, by id |
| `scripts/`, `install.sh`, `npm/`, `telemetry/`, `docker/`, `aur/`, skill scripts | that subtree's own suite (`CONTRIBUTING.md` *Testing*), not `cargo test` |
| `docs/architecture/tui-design.md`, `AGENTS.md` | `cargo test --lib -- ui::tests::tui_design project_doc::` (the guide's names, inventory and size; this file's size) |
| any other `docs/` page, `CHANGELOG.md` | nothing; prose has no gate |

Also: `cargo run` (the offline demo, with no provider), `scripts/smoke.sh --list`
(select phases by id, range `50-60` or name substring),
`bash scripts/smoke/phases/<NNN-slug>.sh` (one phase, output live), and the
`examples/*_probe.rs` measurements, each named in the page it measures for.

Tests run 16 at a time (`.cargo/config.toml`), since many wait on real
seconds; `-- --test-threads=N` changes one run. What testing costs, and why:
`docs/testing/test-time.md`.
`cargo test` is offline and deterministic; keep it so. Every test that reaches
the network, a real clipboard or an X server is `#[ignore]`d
(`tests/live_*.rs`, `tests/clipboard_*.rs`, two in `tests/wire_history.rs`).
Never add `-- --ignored` to a routine run: those tests spend real tokens on the
key's account and overwrite the real pasteboard. Unit tests count work (builds,
scans, renders), never wall-clock time. Smoke phases each get their own tmux
server, config home, `$HOME`, temp tree and a scrubbed environment; a phase
polls for a state, never sleeps and hopes (`docs/testing/smoke.md`).

## The gate

Before you say the work is done:

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test                 # once, at the end
cargo doc --no-deps --lib
```

`Cargo.toml`'s `[lints]` denies `warnings`, `clippy::all` and `unsafe_code`, so a
warning fails a local build. A broken intra-doc link is therefore an error, and a
public item's docs may not link to a private one: after moving or narrowing an
item, qualify the link if its target is still public (`` [`x`](App::x) ``), else
demote it to a code span. CI (`.github/workflows/ci.yml`) runs the gate on Linux
and macOS, the smoke suite under tmux, and every subtree's suite.

## Linux vs macOS

The two compile different code (`cfg(target_os = "linux")`) and run different
tools (GNU and procps, or BSD). Know which you are on before diagnosing anything,
and say in the commit which platform you ran.

- **On a Mac, build the binary before `cargo test --lib`** (`cargo build`, or
  any `cargo test`). macOS has no `setsid`, so the terminal tests start their
  sessions through the built `alter-zero`'s helper
  (`subprocess::test_detach_helper`); without it ~46 tests fail with `no way to
  give the command a terminal of its own here` — the environment, not your change
  (`ls target/debug/alter-zero`). Rebuild after changing the helper
  (`subprocess::run_detached_exec_if_requested`). With the binary built, a Mac
  failure is real. CI's macOS job keeps `setsid` off `PATH` on purpose.
- **A green Mac run proves nothing about Linux-only code.** About 40 tests
  compile out there silently (`llm/exec.rs`, `pty/probe.rs`, `clipboard.rs`,
  `subprocess.rs`, `background.rs`, …): the `/proc` input probe, the streamed
  `image/png` clipboard read, `setsid -c` detaching, the Linux executor. The
  reverse: `clipboard/macos.rs` and `tests/clipboard_macos.rs` compile only on a
  Mac. A test of something every platform has stays `cfg(unix)`, with its
  Linux-only lines gated inside it.
- **A green Linux run proves nothing about BSD tools.** macOS `pkill` has no `-s`
  and its `-t` matches nothing (`ps -t` works), `ps` has no `sid`, `od` pads its
  columns, and there is no `timeout`, `nproc` or `grep -P`. Code and tests must
  not lean on the GNU forms.
- `scripts/smoke.sh` needs bash 4+ (`declare -A`); macOS `/bin/bash` is 3.2 and
  dies with `declare: -A: invalid option`. Check `bash --version` first.
- `Undefined symbols: … (.llvm.…)` after a branch switch is a stale incremental
  link: `cargo clean -p alter-zero`, never `rm -rf target/`.

## Architecture

- A **library** (`src/lib.rs`) holds the logic. **`src/main.rs`** is a thin shell
  (the detached-exec hook, CLI resolution, the viewport, the loop) over
  **`src/tui/`**, the binary-private tree: one `Session` struct (`tui/mod.rs`)
  whose handlers are `impl Session` blocks per area module, driving a tokio
  current-thread `select!` loop. `main.rs` reaches only
  `tui::startup::resolve_cli`, then `tui::event_loop::run`, or
  `tui::headless::run` for `-p`.
- **Pure and unit-tested:** `app/` (the `App` struct in `mod.rs`: state and
  `on_key`, one module per area), `ui/` (renderers, tested on a `Buffer` or
  `TestBackend`), `stream/` (the backend seam: `event` is the `StreamEvent`
  protocol, `source` the `ReplySource` trait, `cancel`, and `dummy/` the offline
  demo), `context`, `session`, `history`, `textarea`, `file_search`, `hooks/`,
  and the pure cores of `frame`, `paste` and `subprocess`.
- **The I/O boundary** (`src/tui/`, `src/main.rs`, `src/term.rs` — the custom
  inline viewport — the clipboard read, the session and history files) is
  verified by `scripts/smoke.sh`, not unit tests. Keep logic out of it: when it
  needs a decision, it calls a pure helper (`ui::live_height`, `ui::repin`,
  `ui::cursor_position`).
- **The real backend** is `src/llm/`: `LlmBackend` drives the agent tool loop
  (`llm::agent::run_agent`) over five wire formats, the providers' sign-ins, MCP
  and the tool executors (`llm::exec::ToolExecutor`).
- The library `mod.rs`es re-export their areas **by name, never a glob**;
  `tests/api_surface.rs` locks the public surface. Every file has a row in
  `docs/architecture/module-layout.md`.
- **Data flow:** one `select!` polls input first and a due draw tick second, then
  the reply channel and a dozen worker channels fairly. Every state change calls
  `frame.schedule_frame()`; the scheduler coalesces those into one draw (at most
  120 fps), a key press is drawn at once, and a draw books the next frame only
  for what moves with the clock alone (`ui::animation_frame_in`: 32 ms while a
  turn's status line animates, none for a still screen, so an idle app wakes
  no thread). Nothing slow runs between keystrokes: slow work goes to a
  worker that answers on a channel. Clocks and entropy are injected
  (`App::set_clock`, `App::set_status_times`, `App::set_pulse`, the `seed_*`
  methods); the pure core never reads a clock, so an unseeded `App` is
  deterministic (`docs/architecture/design.md` *Data flow*,
  `docs/performance/input-latency.md`, `docs/performance/idle-cpu.md`).

## The four invariants

Breaking one reintroduces a class of bug that is hard to see in a diff. Code
cites them as "AGENTS.md invariant N"; the full text, with the bugs behind each,
is `docs/architecture/design.md` *The four invariants*.

1. **One stdin reader, created after the init cursor query.** The `EventStream`
   is made only after `InlineViewport::init`'s synchronous cursor query; no other
   thread or task may read stdin, and any other question for the terminal rides
   in that one read (`term::query`). The detached-exec hook
   (`subprocess::run_detached_exec_if_requested`) stays the **first statement of
   `main()`**.
2. **Greedy word-wrap is prefix-stable** (`ui::wrap_text`): appending text
   changes only the last wrapped line, which is what lets `ui::StreamRender`
   commit completed lines to scrollback while a reply streams. A committed row
   never changes text or colour. Don't change the wrap or the markdown and
   highlight renderers without `ui::tests::stream_render`'s prefix-stability
   tests.
3. **The viewport is content-anchored** (top fixed): it grows down and scrolls
   the screen up only on overflow; never seat it at `screen.height - height`. A
   resize, `/clear`, rewind or resume is a **purge rebuild** (`term::reflow`:
   purge scrollback and screen, write the screen's rows and the region, one
   synchronized frame). `reflow_screen` owes the scrollback the rows above
   those and writes them between the frames that follow, the oldest first, so
   until they are in no frame may scroll a row off the top
   (`docs/architecture/scrollback-refill.md`). Reseat with
   `term::set_view_height` before a turn's final commits. An inline modal's
   one-way scrolls are answered by a purge rebuild when it closes or shrinks.
4. **Tool calls interleave with text, and overlays queue commits.** Flush the
   streaming segment before a tool or a thought ("flush before you interleave");
   at most one tool *runs*. `insert_before` only queues: under Ctrl+O or Ctrl+D
   the commits wait and the return's ordinary `draw` flushes them, with no purge,
   and quitting from an overlay is a return. Only an open agent session view or
   an active view flow defers commits (`commits_allowed`).

The startup banner is the one block repainted after it is written (its mascot,
`term::anchor`): it is put back to rest before anything scrolls, dropped when a
row leaves the screen or on a resize or `reflow`, and released once
`App::banner_is_live` is false. Every new path that writes rows goes through
`insert_before`, `draw` or `reflow`.

## The TUI's design language

Everything on screen speaks one design language, written down in
[`docs/architecture/tui-design.md`](docs/architecture/tui-design.md). Read it
before changing anything a user sees. The rules that drift first:

- **Build from the sibling.** Find the page, cell or band closest to yours in
  the guide's *Every page* inventory, read its builder, tests, `theme.rs`
  section and doc page, and build from the same helpers (`src/ui/model_view.rs`
  is every page's kit). Name the sibling in the new module's header; widen a
  helper rather than copy a builder, and alias a sibling's const rather than
  respell its words. Vocabulary no sibling has is a decision, recorded in the
  guide.
- **One glyph, one meaning**, always through its `theme.rs` const: `❯` where
  you are, `→` a picker's or band's selection, `●` a cell, `⎿` what hangs
  under it, `…` cut or under way, ` · ` between facts. Colours by role: dim
  for anything secondary, the accent for what is selected or acted on, green
  and red only for how something ended.
- **A composer-replacing page** is one line builder whose line count is its
  height, between rules that hug it (`assert_frame_hugs_content`): a title in
  the title dress (`ui::header::page_title_line`) over a dim line saying what
  a choice changes, blocks one blank row apart, detail under the list, and the
  hint last, in its family's dialect. On a short terminal it sheds rows the
  way its family does (`model_view::first_page_that_fits`) and flows its top
  into scrollback when it still doesn't fit (`docs/architecture/view-flow.md`).
  Without text entry it hides the cursor but keeps its seat.
- **A page owns every key**: ↑/↓ move and wrap, Enter acts, a digit picks,
  Esc clears the search, then goes back, then closes; Ctrl+C closes a page
  rather than quit (only the startup review and the open-elsewhere notice
  quit).
- **Words**: sentence case; no closing period on a title, row, hint or toast;
  under way reads `Running…`, settled reads in the past tense; name the
  negative and the fix.
- **Keep it true**: the commit that adds or changes any of the above updates
  the guide (a new page adds its *Every page* row); `cargo test --lib ui::`
  fails when the guide lags the code.

## Patterns to follow

- **Pure core, injected boundary.** State and decisions live in pure modules; the
  boundary injects clocks, entropy, environment and paths.
- **Derive, don't track.** The model's context (`context::context_messages`, from
  `history`), the `/settings` rows, the footer gauge and herdr's reported state
  are derived when needed, never kept as a second copy.
- **History only grows.** `history: Vec<HistoryItem>` is appended to; anything
  else (`/clear`, resume, backtrack, undo) bumps `App::history_generation`, which
  the caches key on, and repaints with a purge rebuild.
- **What the user sees and what the model reads** travel one way: model-facing
  text rides `ToolOutcome::context` → `StreamEvent::ToolAnswered` →
  `ToolCall::context_output`, a refusal `Approval::Reject` → `ToolRejected`, and
  the context replay and the rollout keep it. Don't add a parallel path.
- **Gates block the backend thread, never the loop.** Permission prompts,
  questions and hooks wait on the tool thread while polling the turn's
  `CancelToken`, so Esc always works.
- **Slow work runs on workers, and answers carry a round.** An answer from an
  older round, generation or epoch is dropped, never applied.
- **The request prefix stays cache-stable** (`docs/llm/prompt-caching.md`): the
  derived context leads with one `<system-reminder>` (instructions, skills, agent
  types) at a fixed position, and new text goes at the frontier, never ahead of
  what was already sent.
- **Rollouts are append-only JSONL, and old ones must still parse**: a new record
  field is optional and omitted when absent (`docs/sessions/`).
- **Config** is one JSON file per feature in the config home, per working
  directory under `projects`, stored as a diff from the defaults and written
  read-modify-write over what is on disk (`docs/config/per-directory-state.md`).
  An `ALTER_ZERO_*` variable seeds one run and is never saved, a `*_DIR` variable
  replaces its default, a numeric `0` means never or no limit, and a knob the
  host can't serve is *unavailable*: shown, refusing to change, never saved.
- **The offline demo is a real backend.** A scenario is a `SCENARIOS` entry, its
  turn function and its example prompt in the suite; every user-facing one ends
  on `handoff!()`; scripted calls resolve through the real executors' formatters
  (`docs/testing/dummy-backend.md`). Any backend implements `stream::ReplySource`
  the same way, with `DummyAi` as the template.

## Conventions

- **Styling is centralized.** Glyphs and geometry are `const`s in
  `src/ui/theme.rs`; every colour is an accessor reading the active theme's
  `Palette` (`src/ui/palette.rs`). A new colour is a new `Palette` role filled in
  **every** theme table, plus its accessor; never a `Color::Rgb` literal outside
  `palette.rs` (`docs/rendering/theme.md`).
- **Width is display columns**: `cols()`, never `chars().count()`. Every cell
  handed to the backend goes through `term::visible_cells` (wide-glyph shadows,
  image `Skip` cells, `Cell::cell_width()`) in every paint path.
- **The input line is a `textarea::TextArea`**, never a `String`: edit it through
  its methods, read it with `.text()`, size fields with
  `ui::layout::text_field_width`.
- **Resident memory is a feature**: the app idles in a terminal all day, and
  glibc keeps the pages a spike touched. Never build a `serde_json::Value` tree
  of a body you read a few fields from (`Vec<&RawValue>`, one record at a time),
  nor keep one for the session (`JsonText`: a tree is nine times its text);
  never decode a picture whole to make a small one; never allocate anything
  picture-sized per turn (attachments are encoded once, request bodies stream by
  reference through `llm::body::streamed_request`); bound network reads. The
  `tests/*_memory.rs` gates hold it (`docs/performance/memory.md`).
- **Pictures are reserved in `ui` and drawn at the boundary**: builders emit
  marked rows (`images::place`) and never open a file, `ImageStore::stamp` draws
  them in all four paint paths, and `fit_cells` must keep agreeing with
  `ratatui_image`'s `Resize::Fit` (`docs/rendering/images.md`).
- **A lifecycle-hook event** is one defaulted method on `llm::hooks::HookSink`
  plus one call site (`docs/extensions/hooks.md`).
- **Imports and dependencies**: crossterm only as `ratatui::crossterm` (its own
  `Cargo.toml` entry exists only for `event-stream`). Dependency features are cut
  to what the code reaches, with the reasons in `Cargo.toml`'s comments.
  `unsafe_code` is forbidden, so the terminal and the pty are reached through
  `rustix`'s safe wrappers, never `pre_exec`.
- **The app's name is `alter_zero::APP_NAME`.** Wording ported from another tool
  carries that tool's name; re-read it ("User answered Claude's questions:" was
  one).
- **Tool schema prose is short, concrete and direct**, since every word rides in
  every request that offers the tool: one sentence per parameter, no restated
  fallback (`file_tool_path_params_instruct_absolute_paths` pins the file tools').
- **The README is the front door**: what it is, why, how to start. A feature does
  not earn a README section, and reference needed only sometimes folds into a
  `<details><summary><strong>…</strong></summary>` block. The mechanism goes in
  `docs/`, a user-visible change in `CHANGELOG.md`, what leaves a machine in
  `TELEMETRY.md`.

## When you change X, also change Y

| Change | Also |
| --- | --- |
| a file under `prompts/skills/` or `prompts/agents/` | append its new hash to `prompts/shipped.sha256`, never removing a line; a new built-in skill file joins `BUILTIN_SKILL_FILES` (`docs/extensions/builtin-updates.md`) |
| `STATUS_VERBS` (`src/app/turn.rs`) | paste the `SUMMARY_RE`, `SUMMARY_TURN1…3` and `VERB_TURN1` lines the turn test prints into the smoke scripts (`docs/screen/status-indicator.md`) |
| a slash command | a `COMMANDS` entry, an effect arm in `App::run_selected_command`, a row in `docs/README.md`, its row in `docs/guides/commands-and-keys.md`, and its row in the README's *Slash commands* table |
| a slash command, a long option or subcommand, a `docs/guides/` page, a file `docs/guides/configuration.md` lists, a link or `/donate` address the app shows | the `alter-zero` skill (`prompts/skills/alter-zero/`), which names each, and its new hash; `cargo test --lib llm::skill::` says what it lacks |
| anything a user types or sees: a key, flag, setting, file location, `ALTER_ZERO_*` variable, sign-in, install or update step | the user guide in `docs/guides/` that describes it (`docs/guides/README.md` lists them) |
| code that newly runs at startup, as an MCP server connects, in every turn or in everyday use | regenerate `layout/idle-functions.txt` with `scripts/text_layout.sh profile`, never by hand; also at each release and toolchain bump |
| a C library newly linked from `Cargo.toml` | a `depends` entry in `aur/alter-zero/PKGBUILD` (`docs/distribution/aur.md`) |
| a new wall-clock (frame-budget) test | add it to that `PKGBUILD`'s `check()` skip list |
| any `PKGBUILD` | regenerate its `.SRCINFO`: `makepkg --printsrcinfo > .SRCINFO` |
| `docs/distribution/telemetry.md` | `TELEMETRY.md` with it |
| a page, cell, band or strip element a user sees | build it from its sibling (`docs/architecture/tui-design.md` *Every page*) and add or update its row there |
| a `Palette` role, or a glyph, size, key, hint or wording pages share | every theme table and the role's accessor for a colour; the rule in `docs/architecture/tui-design.md` (and a colour's row in `docs/rendering/theme.md`) |
| a new always-on behaviour that would perturb smoke phases | pin it off in `scripts/smoke/lib.sh`, as `ALTER_ZERO_TIPS=0` and `ALTER_ZERO_MASCOT_ANIMATION=0` are |
| a public item moved or renamed | `tests/api_surface.rs` and the intra-doc links to it |

The version is written in `Cargo.toml`, `Cargo.lock`, the README badge,
`CHANGELOG.md` and `npm/package.json`; only `scripts/release.sh prepare` changes
it.

## Don't

- Run the whole `cargo test` or smoke suite "to check" after a small edit, or
  leave two filtered runs where one wider filter does.
- `rm -rf target/` unless the user asks (it grows to ~10 GB and rebuilds for
  minutes), toggle `incremental`, or touch `[profile.*]` or `rust-toolchain.toml`
  to go faster; the pin keeps the gate reproducible.
- Run `scripts/release.sh prepare`, `build`, `npm` or `download`,
  `docker/build.sh`, `makepkg`, or anything else that bumps a version,
  publishes, builds images or pushes; those are the user's calls
  (`scripts/release.sh selftest` and `check` are the release tooling's own
  tests).
- Add `#[ignore]` to a failing test, or `#[allow(...)]` to silence a lint, to get
  green. Fix the cause or say you are blocked.
