# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

**[`AGENTS.md`](AGENTS.md) governs what you run and when.** Read it before your
first edit: it maps a change to the smallest check that can fail, so the loop is
`cargo test --lib <module>::` (sub-second warm) rather than `cargo test` or the
whole smoke suite after every edit. It also says what a Mac needs for the
lib suite (the `alter-zero` binary built: with no `setsid` there, the tests
start their terminal sessions through its helper, and without it every such
test fails, which is not a regression) and what else differs between the two
platforms CI tests on.

**[`docs/README.md`](docs/README.md) is the map of the design docs.** `docs/`
has one folder per area of the code (`architecture/`, `rendering/`, `input/`,
`tools/`, `providers/`, …), each with a `README.md` listing its pages and the
source files they explain. Every source file's header comment names its page
by repo-root path (`docs/tools/permissions.md`), so from a file you are
editing, its rationale is one path away. A page's old flat path
(`docs/<page>.md`, in an older changelog entry or commit) is found by its file
name in that map's A–Z table.

## Commands

```bash
cargo run                                   # run the TUI
cargo test                                  # all unit tests
cargo test <name_substring>                 # run a single test by name fragment
cargo test app::tests                       # run one module's tests
cargo clippy --all-targets -- -D warnings   # lint (warnings are errors here)
cargo fmt --check                           # formatting gate
cargo doc --no-deps --lib                   # intra-doc links must resolve
cargo build && scripts/smoke.sh             # drive the real binary in tmux (every phase, in parallel)
scripts/smoke.sh 55 permission              # only some phases (an id, a range, a name substring)
scripts/smoke.sh --list                     # the phases, their tags and last durations
bash scripts/smoke/phases/055-permission.sh # one phase on its own, output live (docs/testing/smoke.md)
scripts/release.sh check [vX.Y.Z]           # Cargo.toml, Cargo.lock, the README badge and CHANGELOG.md agree (docs/distribution/release.md)
scripts/shipped_history.sh --check          # prompts/shipped.sha256 lists every version of every built-in file git history carried (docs/extensions/builtin-updates.md)
scripts/release.sh build [TARGET]           # one platform's release archive + .sha256 into dist/
cargo build --profile dist                  # the shipped binary alone: fat LTO, one codegen unit, ~4½ min cold (docs/performance/binary-size.md)
scripts/text_layout.sh measure target/release/alter-zero   # an idle session's resident memory, just written and read from disk (docs/performance/text-layout.md)
scripts/text_layout.sh profile              # rewrite layout/idle-functions.txt from what an idle session runs (builds release + dist, needs valgrind)
ALTER_ZERO_TEXT_LAYOUT=1 cargo test --test text_layout   # the idle text layout on a dev binary: the section the linker script asks for is there
scripts/release.sh verify dist              # the archives: checksums, layout, CPU, `alter-zero --version`
scripts/release.sh notes X.Y.Z              # the release notes the workflow publishes: CHANGELOG.md's section, nothing else
scripts/release.sh selftest                 # the release tooling's own fixture-driven tests
scripts/release.sh download X.Y.Z [DIST]   # a published release back into an empty dist/, each archive beside its .sha256, verified (curl or wget, no gh)
scripts/release.sh npm X.Y.Z dist [--dry-run]   # the npm packages from the release archives: four platform packages, then the launcher (docs/distribution/npm.md)
(cd npm && node --test)                     # the npm launcher's tests (docs/distribution/npm.md)
scripts/release.sh prepare X.Y.Z            # bump the version everywhere, roll [Unreleased] into a dated section, then tag
cargo run --release --example mem_probe     # /model parse RSS (docs/performance/memory.md)
cargo run --release --example link_probe    # what a link-heavy reply costs to render, both presentations (docs/rendering/links.md)
cargo build --release && cargo run --release --example latency_probe   # key-to-paint latency of the real binary in a pty while a loopback stub provider streams; its header lists the scenarios
PROVIDER=openrouter MODEL=… cargo run --example classifier_probe   # a labelled corpus through the real auto mode classifier, live: verdict, time and requests per action (docs/tools/permissions.md)
cargo build --example pty_oracle && scripts/pty_oracle.sh 'btop' steps.jsonl   # a program's screen in the session emulator vs tmux, cell for cell (docs/tools/interactive-shell.md)
cargo build --release --timings && scripts/build_timings.py   # where a release build's time goes (docs/performance/build-time.md)
DISPLAY=:99 cargo test --test clipboard_linux -- --ignored   # the X11 paste read, under Xvfb
(cd telemetry && node --test)               # the telemetry collector's pure half (docs/distribution/telemetry.md)
docker/build.sh [--engine podman] [DIR]     # the headless Kali image from the latest release; DIR also creates the container on it (docs/distribution/docker.md)
docker/run.sh [--engine podman] [DIR]       # create the container: DIR at /workspace, ports 8080/8888, --clipboard
python3 -m unittest discover -s docker/tests -p 'test_*.py'   # both scripts under a stub engine: no engine, no network
python3 -m unittest discover -s prompts/skills/web-search/scripts -p 'test_*.py'   # the web-search skill's scripts, offline (docs/extensions/skills.md)
JINA_WEB_SEARCH_LIVE=1 python3 -m unittest discover -s prompts/skills/web-search/scripts -p 'test_*.py'   # plus one real search per Jina engine
docker/tests/smoke.sh [--engine podman]     # the built image + run.sh against a real engine
(cd aur/alter-zero && makepkg -Cf && namcap PKGBUILD alter-zero-*.pkg.tar.zst)   # the AUR source package: the release tag's source, built and tested on Arch (docs/distribution/aur.md)
(cd aur/alter-zero-bin && makepkg -Cf && namcap PKGBUILD alter-zero-bin-*.pkg.tar.zst)   # the AUR binary package: the release's own Linux archive, repackaged
(cd aur/<package> && makepkg --printsrcinfo > .SRCINFO)   # after every PKGBUILD edit — the AUR reads .SRCINFO, never the PKGBUILD
```

The standard pre-commit gate used throughout this project is: `cargo fmt --check`
+ `cargo clippy --all-targets -- -D warnings` + `cargo test` + `cargo doc
--no-deps --lib` all clean. It is the **end** of a change, not the loop — see
[`AGENTS.md`](AGENTS.md) for the per-change matrix below it. The doc build is
part of the gate because the crate denies warnings, which promotes a broken
intra-doc link to an error: a public item's docs may not link to a private one,
so moving an item between modules (or narrowing its visibility) breaks the links
that pointed at it. When that happens
the fix is to qualify the path if the target is still public
(`[`x`]` → `` [`x`](App::x) ``), else demote the link to a plain code span
(`[`x`]` → `` `x` ``) so the prose still names it.

CI runs that gate on every push to `main` and every pull request
(`.github/workflows/ci.yml`: the gate, its `cargo test` and `cargo doc` again
on macOS, the smoke suite under tmux, the release
tooling's `selftest` + `check` + the shipped history's `--check` + the npm
launcher's `node --test`, the telemetry collector's `node --test`, and the
`web-search` skill scripts'
offline `unittest`s),
and a `vX.Y.Z` tag push runs `.github/workflows/release.yml` — the same gate,
then one release build per platform (Linux x86_64 and arm64, macOS Intel and
Apple silicon) packaged, checksummed and verified by `scripts/release.sh`, and
a GitHub release whose notes are `CHANGELOG.md`'s section for the version
(`docs/distribution/release.md`), then the npm packages from the same archives —
rehearsed on every run in a job holding nothing that can publish, and
published by `npm-publish`, the one job granted `id-token: write`, only on a
tag, only when the repository variable `NPM_PUBLISH` is `true` and only in
the `npm` environment, which npm's trusted publisher names (`docs/distribution/npm.md`).
Cutting a release is `scripts/release.sh prepare X.Y.Z`, a commit, an
annotated tag and a push; `workflow_dispatch` rehearses the whole
pipeline without publishing, and every step runs locally the same way. Users
install a release with the one-line `install.sh` (`curl … | sh`, POSIX `sh`,
checksum-verified), which the selftest drives against
`scripts/release/release_server.py`, a stand-in for github.com's release pages.

**`docker/`** packages that same published release on headless **Kali
Rolling**, for Docker and Podman alike (`docs/distribution/docker.md` the design,
`docker/README.md` + the plain-text `docker/build.txt` the usage). Nothing is
compiled: the Dockerfile runs `install.sh` in a stage of its own and copies
the one binary out. The decision the build script exists for is that
**"latest" is resolved outside the build** — a `latest` asked for inside a
`RUN` is cached on the instruction's text and reinstalls the release it first
saw forever, reporting success, so `docker/build.sh` follows the
`/releases/latest` redirect itself, validates the tag, and passes it as the
`ALTER_ZERO_VERSION` build argument, whose value is what re-keys the layer.
The context is the repository root behind an **allowlist** `/.dockerignore`
(`**` then three `!` lines — those three files and ~40 kB sent, never `.git`,
`target/` or a local `.env`). The image is **root with no user added**, its
tools chosen by
measured size (a dpkg `path-exclude` keeps docs/man/locales from unpacking:
435 → 393 MB, 409 MB with the venv below, before Node.js/npm were added),
includes `nodejs` and `npm`, `EXPOSE`s TCP 22/80/3000/5000/8000/8080/8888
and 9000–9009, and idles under `tini` so the container is
somewhere to `exec` into. Kali's `nmap` carries forced file capabilities a
container cannot grant, so it would not even exec — `setcap -r` plus a
`DPkg::Post-Invoke` hook that re-strips after every `apt` run.
**apt reads a `mirror+file:` list** (`/etc/apt/kali-mirrors.txt`): Kali's
redirector at priority 1, `kali.download` (its Cloudflare mirror) at 2,
each priority after a **tab** — a redirector pick that had stopped
answering failed whole builds, since apt retries the mirror it was sent to,
never the redirector (`docs/distribution/docker.md` *Mirrors*).
**Python is a virtualenv at `/opt/az-venv`** activated by `ENV`
(`VIRTUAL_ENV` + `PATH`), so the agent's own `sh -c` commands inherit it too;
`/bin/sh` is dash and never reads `.bashrc`. Kali's system Python is PEP 668
externally managed and the image has no system `pip`. Login shells need two
hooks, both outside the persistent `/root` volume. `bash -l` retains
`VIRTUAL_ENV` but `/etc/profile` resets `PATH`; `su - root` also clears
`VIRTUAL_ENV` and `PIP_CACHE_DIR`. `/etc/profile.d/az-venv.sh` initializes and
exports missing or empty defaults, preserves nonempty overrides, and adds the
venv to `PATH` only if absent. `/etc/bash.bashrc` sources this helper before
the real `activate` adds `deactivate` and the prompt, stripping the venv from
`PATH` with a literal match so spaces and pattern characters in custom paths
do not cause duplicates or break deactivation. That ordering is necessary because
interactive login Bash runs `/etc/bash.bashrc` before `profile.d`. Recreate
the container using the rebuilt image to receive hook updates while retaining
the home volume.
`PIP_CACHE_DIR=/var/cache/pip` keeps the cache **out of the `/root` volume**:
a rootless-Podman volume outside the user's subuid range reads as `nobody`
inside, unwritable by container root, and pip then disables its cache loudly
on every install.
`docker/run.sh` owns what a user would otherwise paste: the workspace (a
folder of theirs, created as *them*, or a named volume), the shared
`alter-zero-home` volume at `/root`, the two ports on **loopback**,
`no-new-privileges`, never `--privileged`, anything after `--` handed to the
engine; `build.sh DIR` is build-then-`run.sh DIR`. `--replace` inherits the
existing managed settings (image, home/workspace mounts, ports, clipboard and
NET_RAW), with explicit options taking precedence. Validate launcher inputs
before removing the old container. Unsupported inspected configurations
require `--replace --reset-config` and a complete set of desired options.
`--no-net-raw` must explicitly pass `--cap-drop NET_RAW` on both engines;
omitting the add would retain Docker's default grant. Resolve both HOME and
the workspace physically before the SELinux home-directory guard. Two things there are easy
to get wrong. **The `exec` command forwards the terminal's identity** —
`-e TERM -e COLORTERM -e TERM_PROGRAM -e KITTY_WINDOW_ID -e TMUX`, the
variables `images::Detection::from_env` actually reads — without which an
iTerm2-family terminal falls to half-blocks (a kitty-protocol one is still
found by the startup question, `docs/rendering/images.md` *Asking the terminal*) and a
container under tmux cannot know not to ask; it is the documentation, printed
by `run.sh`, not a wrapper. And
**`--clipboard` forwards the display server, since `exec -it` carries only
keystrokes**: the Wayland socket alone (never the runtime dir) **and** X11
with a cookie rewritten to the wildcard family (the server files it under a
hostname the container does not share) — both, because a compositor with no
data-control protocol serves its clipboard over XWayland and
`clipboard::linux` falls back to it; sources are `--mount`, which fails on a
missing path where `-v` would create a root-owned folder in the runtime dir,
and such a container gets no restart policy. **Telemetry is left alone** —
the image sets neither off switch, and `smoke_image.py` proves it is still on
by launching the real CLI under `--network=none` beside a stub collector, so
no test ping can reach production. The one source change is
`clipboard::require_display`: a session naming no display is refused at once
with the cause and the way around it, instead of whatever arboard's X11 probe
ran into.

**`aur/`** holds the Arch User Repository recipes for the same tagged
release (`docs/distribution/aur.md`), one directory per AUR repository, each the
`PKGBUILD`, the `.SRCINFO` the AUR actually reads (regenerated, never
hand-edited) and an allowlist `.gitignore`. **`aur/alter-zero-bin`**
repackages the release's own Linux archives (`source_x86_64`/
`source_aarch64` pinned to `SHA256SUMS`, `provides`/`conflicts`
`alter-zero`, `!strip` so the release's symbol table survives, and no
`oniguruma` dependency since the release links its bundled copy).
**`aur/alter-zero`** is built from source by the user's own `makepkg`. It
builds with **Arch's** `rust`, not the pinned toolchain, so it answers what
the release build never meets: `--cap-lints=warn` in
`RUSTFLAGS`, since `warnings = "deny"` would turn a lint added in a newer
rustc into a failed install; `options=('!lto')`, since makepkg's
`-flto=auto` makes GCC emit `ring`'s C as bytecode `rust-lld` cannot link;
`CARGO_PROFILE_RELEASE_STRIP=false`, so makepkg's `debug` option gets the
debug info Cargo would strip; and `RUSTONIG_SYSTEM_LIBONIG=1`, linking Arch's
`oniguruma` — so a C library newly linked in `Cargo.toml` is a new
`depends` entry there. Its `check()` runs the dev-profile suite without
debug info and `--skip`s the ten frame-budget gates by name (a redraw under
25 ms measures the user's machine, not the package), so a new wall-clock
gate belongs on that list too. It follows a release and never leads it: the
tag's tarball has no checksum until the tag is pushed.

**`npm/`** is the npm launcher package, `@linuztx/alter-zero`
(`docs/distribution/npm.md`): `npm install -g` fetches it and exactly one of the four
platform packages its `optionalDependencies` pin —
`@linuztx/alter-zero-{linux,darwin}-{x64,arm64}`, staged per release target
by `scripts/release.sh npm` from that target's release archive, with
`os`/`cpu` (and `libc: glibc` on Linux) so npm installs only the one that
runs. **No install script anywhere**, so `--ignore-scripts`, pnpm and bun
install it. `bin/alter-zero.js` finds the package with `require.resolve` and
**becomes** the binary with `process.execve` (Node 22.15+/23.11+; older Node
gets a child that relays signals and mirrors the exit), so no ~42 MB Node
stays resident beside the TUI. A failed `execve` **aborts** Node rather than
throwing, so `locate` proves first everything it could fail on (package
resolved, file executable, its ELF `PT_INTERP` loader present), and Node's
ignored `SIGPIPE`/`SIGXFSZ` are caught before the exec so the binary does not
inherit them. `argv[0]` is `alter-zero` (the resume hint prints it), while
`current_exe()` stays the real binary under `node_modules` — which is how
`update::package_manager` knows a package manager owns the install
(`.pnpm`/`.bun`/`yarn/global` around `node_modules` say which), so the update
card names that manager's command and `alter-zero update` refuses. Its
`package.json` is a fifth place the version is written: `check` rule 7 and
`prepare` keep the version and the four pins in step, and its
`prepublishOnly` refuses a publish made from `npm/` itself — the staged copy
drops `scripts` and gains the LICENSE, and the launcher is published last,
after its platforms. `verify` holds every archive to the `.sha256` beside
it, so a version already on GitHub is published by hand from what
`scripts/release.sh download` fetches back — `SHA256SUMS`, then every asset
it lists, each line written beside its asset — with curl or wget and no
`gh`. The launcher's
messages go to fd 2 in one `fs.writeSync` (Node's `process.stderr` is
asynchronous on a pipe, and the exit after it drops what is queued), and its
reinstall advice names the manager that installed it, read off its own path
by `update::package_manager`'s rule. The selftest publishes to and `npm
install -g`s from `scripts/release/npm_registry.py`, an offline stand-in
registry, and `smoke.sh` Phase 116 starts the real binary through the
launcher's bin link.

Toolchain: Rust **edition 2024**, `ratatui = 0.30.1` (crossterm is re-exported as
`ratatui::crossterm` — import it from there, not as a separate crate), plus
`ratatui-image` for the inline pictures (`default-features = false`: its
default `chafa-dyn` links a C library we don't have, and `image-defaults`
would turn on every `image` codec — see `docs/rendering/images.md`), `png` reached
directly for its row-streaming decoder (`images::fitted`, `docs/performance/memory.md`),
and — Linux only — `x11rb` + `wl-clipboard-rs`, arboard's own backends at
arboard's own versions, for the clipboard's `image/png` bytes
(`clipboard::linux`, `docs/input/image-paste.md`),
`unicode-width` for display-width math, `unicode-segmentation` for the textarea's
grapheme-aware cursor/wrapping, and **`tokio`** (current-thread runtime) +
`tokio-stream` for the async event loop. The `Cargo.toml` `crossterm` entry exists
*only* to enable its `event-stream` feature (for `EventStream`); code still imports
crossterm through `ratatui::crossterm`, never as `crossterm::…`. `rust-toolchain.toml`
pins the toolchain; a `[lints]` table in `Cargo.toml` bakes the gate into every
build (`unsafe_code = "forbid"`, plus `warnings` and `clippy::all` denied).
Dependency features are cut to what the code reaches — `syntect`/`two-face`
load only two-face's prebuilt onig dumps (`parsing` + `regex-onig` /
`syntect-onig`, never the `plist`/`yaml` file loaders `default-onig` carried),
`ratatui` runs without `all-widgets`/`macros` (the calendar widget was the
whole `time` family), `toml` is parse-only, `regex` keeps `std` + `unicode`
without its `perf` half (speed-ups for long haystacks the hook matchers never
search — 0.57 MB) — and `[profile.release]` turns on
**incremental** compilation, which is what makes a release rebuild after an
edit ~9–10 s instead of 53 s; `docs/performance/build-time.md` holds the measurements,
what each knob bought, why `lto = "off"` was measured and refused (a faster
cold build for a 7–19% slower render path), and what a release build still
pays for and why (`moxcms` under `image`, the sixel quantiser under
`ratatui-image`, the Wayland and TLS stacks). The binary a release **ships**
is built in a profile of its own, **`[profile.dist]`** — `release` plus fat
LTO over one codegen unit, never incremental — which `scripts/release.sh
build` uses (`cargo build --profile dist`, `target/{T}/dist/`): 25.6 → 18.6
MB on x86_64 Linux and a render path 4–13% *faster*, for a cold build of
~4½ min. It is not `release`'s setting because fat LTO re-optimises the
whole program on every link, which would undo the incremental rebuild. The
symbol table stays for `RUST_BACKTRACE` names; `panic = "abort"` (the app catches worker panics on purpose) and
`opt-level = "s"` (a slower render path) were measured and refused —
`docs/performance/binary-size.md`.

**Where the binary's functions sit is chosen too** — the idle text layout,
`docs/performance/text-layout.md`. An idle session runs about a megabyte and a half of
its code, and under the linker's default order eight to ten megabytes of it
were resident anyway: memory is resident by the page, the kernel maps the
block around every page touched, and what runs was scattered across all
twelve — so the idle figure also moved by a megabyte whenever an unrelated
change shifted the order (the plugin system's code, none of which runs
without a plugin, moved it by 0.95 MB). **`build.rs`** (the
crate's one build script, and it does nothing else) writes a linker script
from **`layout/idle-functions.txt`** — every function an idle session of
the `release` and the `dist` build executes, each a legacy-mangled name
with its hash left to a `*` — that gathers them in a section of their own,
`.text.idle`, ahead of `.text` (`INSERT BEFORE .text`, so the default
script lays out everything else as before), and asks for it on the
`alter-zero` binary's link alone (`cargo::rustc-link-arg-bins`,
`-T {script}`). **The list is in `[groups]`, and a group is one run of
code**: one linker input statement each, in order — `[a configured
session]` (a provider signed in to, state files saved, a git checkout with
an `AGENTS.md`: the state nearly every session is in), then `[a first
run]` (what only the offline demo adds), then `[with plugins]` — so a
session keeps resident the groups it runs and not the others; a statement
holds every pattern of its group and each pattern's `.text.unlikely.`
twin, since a cold-marked function runs at idle too. A configured session
of the shipped binary went from 13.96 to 8.02 MB
at rest just installed and from 15.86 to 8.90 MB
read back from disk — the two page-cache states a binary is in, which
differ by a megabyte or two and which `scripts/text_layout.sh measure`
takes both of. It applies to **`release` and `dist` builds on a Linux
target** (GNU ld and lld read the script) and stands aside for a `dev`
build (a second or two per link, for a binary nobody leaves idling),
another OS, and a `-fuse-ld=` naming gold or mold (noticed in
`CARGO_ENCODED_RUSTFLAGS`, skipped with a warning);
`ALTER_ZERO_TEXT_LAYOUT=0` turns it off and `=1` on for a `dev` build,
which is how CI's smoke job runs so the suite drives a binary linked the
way a shipped one is. The generator is pure (`layout/script.rs`, included
by path from `build.rs` and from `tests/text_layout.rs`, which also reads
the built binary's section headers to check the section is there,
executable, ahead of `.text` and plausibly sized — a list or a toolchain
gone stale shows up as a near-empty section). The list is **never edited
by hand**: `scripts/text_layout.sh profile` makes each scenario's config
home by driving the binary through a short session against a stub provider
on the loopback (which also stands in for the telemetry collector and the
release page, so nothing leaves the machine and no file is in a format the
script knows), runs an idle session of each build in each under valgrind's
callgrind, and rewrites it — at each release and after a toolchain bump,
since a function that newly runs at startup and is not listed costs a
64 kB window until it is. **The scenario matters more than anything**: a
list profiled on an empty config home saves five megabytes there and two
on a configured one, whose startup (a real backend, the key store, the
state files' readers) it never saw. What the hash wildcards cost (a
generic function's instances are named alike, so the one that runs brings
the rest: about half of `.text.idle`) and why the `v0` mangling that would
fix it was left are in the doc.

## Architecture

A **library** (`src/lib.rs` → `app`, `stream`, `ui`, `term`, `frame`, `paste`, `headless`,
`session`, `subprocess`, `pty`, `history`, `textarea`, `file_search`, `clipboard`, `context`, `context_usage`, `background`, `builtins`, `scratchpad`, `secrets`, `agents`, `subagents`, `frontmatter`, `ask`, `tasks`, `skills`, `steer`, `mcp`, `trust`, `checkpoint`, `project_doc`, `reminder`, `permission`, `read_only`, `settings`, `telemetry`, `update`, `herdr`, `tips`, `cli`, `links`, `images`, `tokens`, `plugins`) holds the logic; **`src/main.rs`** is a 73-line shell —
the detached-exec hook, the CLI resolution, the viewport, the loop — over
**`src/tui/`**, the binary-private tree that drives the codex-style **async
(tokio) `select!`** loop (`event_loop`, `actions`, `turn`, `stream`, `agent`,
`background`, `permission`, `ask`, `view`, `commit`, `models`, `config`, `bootstrap`,
`startup`, `headless`, `recorder`, `resume`, `history_store`, `settings`, `telemetry`, `update`, `update_cli`, `herdr`, `shell`, `workers`, `host`, `mascot`, `spinner`, `theme`, `donate`, `sponsor`, `discord`, `export`, `context_usage`, `usage`, `secrets`, `mcp`, `trust`, `plugins`, `plugin_cli`, `login`,
with the **`Session`** struct itself in `mod.rs` — every handler is an `impl
Session` block in its area module, reaching the private fields the way `app/`'s
submodules reach `App`'s). The four big ones are **directories
of per-area modules**, not single files — `src/app/` (`types`, `action`, `keys`,
`composer`, `commands`, `file_picker`, `input_history`, `queue`, `tools`, `turn`,
`compact`, `backtrack`, `views`, `resume`, `model_picker`, `login`, `settings`, `look`, `mascot`, `mascot_motion`, `spinner`, `theme`, `donate`, `sponsor`, `discord`, `export`, `effort`, `context_usage`, `usage`, `secrets`, `hooks_menu`, `mcp_menu`, `plugins_menu`, `config_review`, `background`,
`agent`, `status`, `tips`, `permission`, `tool_group`, with the `App` struct itself in `mod.rs` so every submodule and
the test tree keeps its private-field access), `src/ui/` (`theme`, `wrap`,
`layout`, `assistant`, `inline`, `table`, `message`, `conversation`, `tool`,
`file_cell`, `inline_diff`, `tool_group`, `status`, `tips`, `offline`, `agent`, `menu`, `footer`, `header`, `hooks_view`, `live`, `transcript`,
`context_view`, `resume_view`, `model_view`, `login_view`, `background_view`,
`permission_view`, `settings_view`, `mascot_view`, `spinner_view`, `palette`, `theme_view`, `donate_view`, `sponsor_view`, `discord_view`, `export_view`, `effort_view`, `context_usage_view`, `usage_view`, `secrets_view`, `mcp_view`, `plugins_view`, `config_review_view`, `view_flow`, `stream_render`, `frame_memo`), and **`src/stream/`** — the backend seam
kept apart from the offline demo that used to crowd it: `event` (the whole
`StreamEvent` wire format), `source` (the `ReplySource` trait), `cancel`
(`CancelToken`), `stall` (`StallAi`), and the self-contained **`dummy/`**
subtree (`mod` — `DummyAi` + `turn_events` + the playback pacing, `scenario` —
**the registry that decides which demo a prompt plays**, `script` — the canned
replies, `turns` — the pure `Cue → Vec<StreamEvent>` turns, `gated` — the ones
that block on the permission gate, `agent` — the one that streams a launched
**subagent's own round** on the agent channel, so the agent session view is
drivable offline, `docs/agents/agent-view-streaming.md`); adding a demo is one `SCENARIOS` entry plus
its turn function plus its example prompt in the suite, and the suite proves
every entry is still reachable (the two hand-written `if`/`else` chains it
replaced could retire a demo silently by shadowing its cue). The dummy is what a
first run *meets*, so it behaves like one: each scenario carries its own
two-part reply (split at a blank line — a tool call finalises the text before it
as its own history message, so a mid-paragraph split would break the block)
narrating the cells it is drawing, every user-facing one closes on the shared
`handoff!()` sentence pointing at **`/login`** then **`/model`** (the suite fails
a scenario that doesn't; `smoke.sh` settles on that sentence), and every scripted
call resolves with **the real executor's output** — `tools::format_read`'s
numbered gutter for `Read`, `Wrote …`/`Updated …` via the shared
`tools::write_report`/`update_report` for `Write`/`Edit`, and the
`Exit code: N` frame for `Bash` (streamed body first, framed only at the
`ToolEnd`, exactly as `llm::exec` does) — so the offline cells are numbered,
syntax-highlighted and red-on-failure like the live ones instead of plain text
peeks — see `docs/testing/dummy-backend.md`. The three library `mod.rs`es re-export their areas **by name** — never a glob,
so the public surface is auditable and `tests/api_surface.rs` can lock it — and
every `crate::app::X` / `ui::y(…)` / `stream::Z` path is what it always was; `src/tui/` needs
no facade (nothing outside the binary can name it — `main.rs` reaches exactly
`tui::startup::resolve_cli`, then `tui::event_loop::run` or, for `-p`,
`tui::headless::run` — **headless mode**, the same `Session` over
`InlineViewport::headless` with no `EventStream`, nothing asked (an
unattended permission gate, no `AskUserQuestion`), the answer on stdout,
problems on stderr and the step log there too with `--verbose`,
`docs/cli/headless.md`);
see `docs/architecture/module-layout.md` for the map. The pure, unit-tested logic lives in
`app`/`stream`/`ui`/`textarea`/`file_search`/`session`/`history`/`context` (plus the pure cores of `frame`/`paste`/`subprocess`) so behavior
is testable with a plain `Buffer`/`TestBackend` and no real terminal. `src/tui/`
**and `term.rs`** are the I/O boundary (as is `clipboard.rs`'s Ctrl+V read, the
`/resume` session recording + dir scan — `tui::recorder::SessionRecorder`/`list_sessions`,
whose JSONL format/parse core is the pure `session` module — and the
cross-session input-history file — `tui::history_store::InputHistoryStore`, whose JSONL
format/parse core is the pure `history` module, `docs/input/history-persistence.md`) — verified via `scripts/smoke.sh`
(a runner over one file per phase under `scripts/smoke/phases/`, each sourcing
`scripts/smoke/lib.sh` for its own tmux server, config home and the
launch/poll/assert vocabulary — `docs/testing/smoke.md`), not
unit-tested save for the odd pure helper that has no terminal in it (like
`term`'s `keyboard_enhancement_disabled` env predicate — see
`docs/input/shift-enter.md` — or its `visible_cells` cell emitter, which skips the
cells shadowed by a wide emoji/CJK glyph so painted rows never drift — see
`docs/rendering/table-streaming.md` *Wide glyphs* — or the startup read's `term::query`,
the scanner that sorts the terminal's answers from the keys typed meanwhile
and the replay of those keys — see `docs/rendering/images.md` *Asking the terminal*); `frame`'s async scheduler **task** is smoke-covered too
(its rate-limit/coalesce math is unit-tested). Keep logic out of the boundary;
the geometry *policy* `term.rs` acts on — live-region height, the box's re-pin,
the cursor seat — comes from pure `ui` helpers it calls (`ui::live_height`,
`ui::repin`, `ui::cursor_position`, `ui::restore_cursor_row`); only the viewport
bookkeeping (`init`'s anchor math, `write_above`'s scroll plan, `resized`'s
re-clamp) is its own, smoke-covered.

The design rationale lives in `docs/architecture/design.md`; the async-loop design in
`docs/architecture/async-rewrite.md`; what stands between a key press and the frame that
shows it — the frame scheduler's two floors, the loop's order, the per-draw
frame scope, the transcript's render worker, the vendored terminal library —
in `docs/performance/input-latency.md`; the editable input (textarea) design in
`docs/input/textarea.md`; the Esc-interrupt design in `docs/input/interrupt.md`; the ↑/↓
input-history recall in `docs/input/input-history.md`; the Ctrl+R reverse search over
that history in `docs/input/history-search.md`; the **cross-session persistence** of
that input history (an on-disk `history.jsonl` seeding `App::input_history` at
startup, so ↑/↓ recall *and* Ctrl+R span sessions) in
`docs/input/history-persistence.md`; the `!` local shell commands in
`docs/input/shell-command.md`; the `?` shortcuts band in
`docs/input/shortcuts.md`; the Shift+Enter / Ctrl+J newline keys in
`docs/input/shift-enter.md`; the mid-turn message queue — and its **delivery into the
running turn** at the next round boundary, main session and subagent session
alike — in `docs/input/queue.md`; the
session-context footer in `docs/screen/footer.md`; the **startup banner** (the
gradient mascot beside the bold `Alter Zero (v…)` title, the cwd in the
footer's path green, and the `/ commands  @ files  ? shortcuts` key hint — each key in the accent beside a dim label, the `?` band's dress — chrome outside `history`, re-emitted atop
every purge rebuild) in `docs/screen/header.md`, and the **`/mascot` picker** that
switches it (the `/theme` picker's layout over the six-mascot catalog — a
`Select mascot` title over a dim subtitle, the rows in the picker family's
shape over a `(n/total)` counter, a bold-name-over-dim-description caption,
and a **live banner preview** rendered by the header's own builder, laid
**beside** the list from 59 columns and stacked under it below that, the
three pickers sharing `ui::model_view::PreviewLayout` — on a terminal too
short for that page, the family's compact one, the preview yielding
(`docs/architecture/view-flow.md`) — the
choice persisted **per working directory** in `mascot.json` (`docs/config/per-directory-state.md`) and the switch's purge rebuild redrawing
the banner at once) in `docs/screen/mascot.md`, and the **mascot's idle animation**
(`docs/screen/mascot-animation.md`: while the conversation is empty — a fresh
launch, the moment after `/clear` — the banner's mascot moves: a light
sweeps it as the screen opens, it shows its own move (the crest flares its
frill, the bloom flutters, the sprout sways or unfurls a leaf, the twin
flicks an ear, the skiter skitters, the gem glints) and blinks, then works
through a **repertoire** of thirty moves and more (the gem a score) — the
looks its eyes give (blink, glance, look around, shifty eyes, a wink of
either eye — through its lid where it has one — crossed eyes, a daydream
that blinks while looking away — and for the three with lidded eyes a
startled stare, a squint and one of each; never a light in a socket, which
reads as an eye put out: the *starry eyes* that once did it were taken out,
and a test holds every frame to it), its **whole body moved half a
cell** (a bounce, a happy bounce with the eyes shut, a wiggle, a dance, a
peek to one side), **phrases** that close on a blink or a wink (a wave and a
wink of the eye beside the arm, a cheer with the arms — petals, ears —
thrown up, the skiter puffing itself up), **tricks** (it **hides** — sinks whole rows below the floor
of its block, comes back up to its eyes, looks both ways over the edge and
pops up, the gem setting like a sun and rising glowing — and it **flips**,
a somersault between two crouches or a cartwheel between two leans, the
rest art upside down for an instant), moves of its own (the crest's frill ripples and ducks, the
bloom swells and wobbles, the sprout blossoms and sinks to a bud, the twin's
ears splay, sway and droop, a wave runs down the skiter's legs, the gem
spins edge-on, its facet turns and gleams and sparks open at all four
corners; and every eyed one **pumps** its limbs, one side and then the
other — arms, petals, ears, and the skiter's two sides: **the skiter
puffs itself up** where another mascot throws its arms up — its body
swollen to the edges of its block, both sides or one, its eyes and legs
as drawn (`skiter::PUFFED`), picked from eight candidates — since the
claws it once raised from its sides were a thin stick at each shoulder
that read as a small hand, and standing tall on the tips of its legs was
liked no better, and a test holds it to neither), pattering feet, **light** — the greeting's sweep, a narrow glint
from either side, a glow that swells through it and fades, a **glitter**
of scattered cells twinkling through nine hashed steps
(`ui::header::glitter_at`), the gem's flash, colour only
(`MascotPose::shine`/`glow`, `ShineBand`) — at rest about four fifths of the time and never
still past about eight seconds; the gem, which has no eyes, twinkles where
the others blink and never shuts its facet. And it keeps the user
**company** (`Company`: the watch, the last sign of the user, the one that
last woke it and where in its nap, and since when its timeline is its own
— four numbers `App::set_mascot_clock` → `keep_company` derives
from what each frame finds: the draft, its caret, and `App::keys_taken`, a
count bumped at the top of `App::on_key`/`on_paste`, never what the key
was). While the first message is
typed it **watches** (`docs/screen/mascot-animation.md` *Watching the user type*):
its eyes turn to the text, read **from where it stands**
(`ui::layout::caret_gaze` → `Gaze::toward` → `App::banner_pose_watching`):
the banner is at the screen's left edge, over the composer's first columns,
so a caret past the mascot's middle — a line's third character — has it
looking **right**, where the line runs and the rest of the screen is, one
still under it has it looking straight ahead, and it never looks left (it
first read the caret by the third of the composer it sat in, and stared at
the screen's edge through every short message), blinking now and then, the
gem's facet turning the same way, and a
watch ends `MASCOT_WATCH_LINGER` (4 s) after the last keystroke — at once on
an emptied composer — the timeline resuming without joining a move begun
meanwhile (`Mascot::pose_between`). Left alone it **naps**
(`docs/screen/mascot-animation.md` *The nap*; `Nap`, `Mascot::nap`/`idle`/`sleeping`):
three quarters of a minute to a minute after the last sign of anyone
(`Mascot::alone`) every one of the six nods off — eyes heavy, open, shut,
all of it on its feet (the skiter settles onto its belly first, the gem
with a last light fading out of it) — its head goes down **once**, and it
**sleeps there, all of it on screen and still**: eyes **closed, not gone** — each a **lid**,
a thin line along the bottom of its socket (`MASCOT_LIDS`: `━` through the
middle of the eye's cell or `▁` along its bottom, whichever half of the
cell the socket is, the two swapping when the head goes down), the one
cell the banner draws **in reverse** (`ui::header::art_spans`: the body's
colour fills it and the line is left in the ground's, so a closed eye is a
gap in the body like an open one — no block glyph leaves a dark line
there), since eyes filled in solid for most of a minute left a sleeper no
face, and only the nap's frames have them, a blink staying a blink — a
breath every 3.4 s, and **its snore is all of it that moves**: a quiet
moment, a `z` in the block's top right corner that grows to a `Z`, and
gone, three frames of one cell each (the seedling, which cannot dip,
droops its shoot and leaves it drooped) — a sleeper that breathed with its
whole body, on its feet on the breath in and half a cell lower on the
breath out, was built and taken out, since half a cell is the smallest
step the grid has and it read as jumping on the spot; and so was one drawn
lying down, its feet below the floor: three rows are too few to lie in and
it read as half a mascot;
nine to thirteen breaths and it wakes by itself — an eye half open, a
stretch of its own, two blinks, the gem rising in a glow — one nap to each
two-minute stretch
of idleness (so which nap an instant falls in is a division, and asleep an
hour in costs what asleep a minute in does), and **the third has no end**:
five minutes left alone and it sleeps until someone is back. A nap never
cuts a move in two (`Mascot::plays`). And **any key or paste that finds it
asleep wakes it with a start** (`Mascot::startled` → `Company::woke`, the
`jolt` clip): its eyes open where it lies, a `!` in the corner where the
snore was, and it is up a moment later — wide-eyed, arms thrown up, the
skiter puffed up, the gem in a flash — three fifths of a
second in all, and then the watch if something is being typed, its first
blink counted from the end of the start; one already stirring is not
surprised, and the next nap is counted from the wake. **A start never
takes a mascot down**: one caught still nodding off, on its feet, starts
where it stands (`Nap::caught`, `Woke::nodding`) — playing the sleeper's
start there dropped it into the crouch for an eighth of a second and
straight back up, the whole block redrawn twice, which was the flicker
typing showed as a nap began. And **a key that types nothing leaves a
move alone**: awake over an empty composer it puts the nap off
(`Alone::since`) and the move under way plays on (`Alone::up`,
`Company::up`), where it used to stop dead at the key — but for a move
the coming nap had left out, which the key would bring in from its
middle (`App::keep_company`). `Mascot::pose` itself is the mascot
**kept awake** — its moves alone, which the `/mascot` preview shows. A frame is the rest art with **one part
moved** (one row differs, or a limb raised from the body's side across two
rows at the art's edges), the body **puffed out** past its own sides with
nothing of it taken away (the skiter's), the stone **turned** about its middle (the gem's
spin), the mascot **sunk** whole rows below the floor, the mascot **upside
down**, or **the whole mascot moved half a cell** — a sleeper's eyes shut
over any of them — with, beside any of
them, a **mark** in the block's top right corner and nowhere else (the `z`/`Z` of a
snore, the `!` of a start: light, drawn in the highlight) — the art sits on a half-cell grid
and every mascot leaves a half-row free under its feet or a half-column at
its sides, so it can be redrawn a dip or a lean away inside the same block;
moved back it is the rest art with one part moved at most, which is the
rule a test folds every frame through — three rows kept, never wider than
the art, so the metadata column and the composer never shift; the eyes are
negative space, so a blink fills them (through a `▆` eyelid where the hole
is a cell's upper half, in one frame where it is the lower and the
font-safe glyphs have none), a glance narrows both to one side, and the lid's
own eighth-block ramp draws the wide eye (`▂`). The **timeline is a pure
function of a seed and a clock** — `Mascot::pose(seed, clock)` and
`pose_holds`, `app/mascot_motion.rs`: a scripted greeting, then three-second
beats, at most one clip to a beat — and what a beat plays is **dealt, not
rolled** (the first version rolled, and three beats in five were a blink):
the repertoire is a deck of cards with copies (`Card`), shuffled afresh for
every **round** of some forty-four beats by `Deck::dealt(seed, round, beat)`
over the seed *and the mascot* (so no two mascots play one sequence), which
keeps three promises a shuffle alone would not — a round plays everything
exactly as often as the deck holds it, **never the same card twice running**
(not across a rest, not across a round's two ends; a card's left and right,
or its variants, take turns), and **never two rests in a row** — by drawing
the round's last move first (so the next round knows what to differ from
without either being dealt), dealing each move from every card left but the
kind just played, a kind grown to more than half of what is left going at
once, and slipping each rest in ahead of a move of its own — no state, no thread, the pose three hours in
costing what the pose three seconds in does; the seed is `App::seed_mascot_motion`'s
(an unseeded `App`, every unit test's, never moves) and the clock
`App::set_mascot_clock`'s, running from the frame that showed a fresh
banner — the launch, `/clear` and a `/mascot` switch each restart it
(`Session::greet_from_banner`), so a cleared screen and the mascot just
chosen greet, while a resize or a rewind only redraws the banner and picks
the animation up where it is. The banner is **committed scrollback**, so the mechanism is the
viewport's one **anchored block** (`term::anchor`,
`InlineViewport::anchor_above`): a row above the live region is a screen
row until a scroll carries it off the top, so the boundary declares the
banner it just committed — at launch and after any rebuild that wrote only
the banner — hands it the pose before each frame (`pose_anchor`,
`ui::banner_frame_lines`; `still_anchor` where nothing of it can move) and
the frame writes the cells that differ inside one synchronized update, a
blink being two; **only the rest pose may
leave the screen** (the block is put back to the rows it was committed as
before a flush, a growing region's scroll or the quit), a block with a row
off the top is dropped, a resize or `reflow` drops it for the rebuild to
declare again, and the loop `release_anchor`s it the moment
`App::banner_is_live` is false — the frame that writes the first cell under
the banner first puts it back to rest, and from there it is history.
Moving the banner into the live region instead was weighed and refused: it
would have changed the region's geometry in the state every other feature
starts from, and a notice card committed under a live banner would have
landed above it. **Frames are scheduled per change of pose, never on a
chain** (`App::mascot_frame_in` after each frame → one
`schedule_banner_frame_in`, or `schedule_frame_in` while the `/mascot`
picker's preview moves inside the live region):
a blink is four frames and the loop sleeps between clips, a sleeper's
breath is three, of one cell each (twenty seconds asleep measured 17 frames, 1.3 kB and 10 ms of CPU), nothing is
scheduled for a banner off screen, behind an overlay or in the narrow text
badge, and `ui::header_lines` — everything committed, the Ctrl+O
transcript, an export — is always the rest pose. In **memory** it is held
to costing nothing with the row off and nothing from the first reply on —
the same resident size as a build without it — and some 0.04 MB of heap
residue while the mascot moves (*What it costs in memory*), by three rules
it broke as first written, at 0.06 MB off and 0.18 MB moving. **The frame
tables are written as references and kept as integers**
(`app/mascot_motion/packed.rs`): `Step`/`Clip`/`Card`/`Motions` are read at
compile time only, each mascot's folded by `const fn` (`build`,
`Built::fit`) into a `Packed` of row bytes and indices with no address in
it — read through a `Table`, played as a `Reel`, and held step for step to
the tables as written by a test — since a table of `&'static` is addresses
the loader relocates, the process's own pages whether the animation is on
or not (2,300 of them, 52 kB). **A repaint renders only where the rows can
differ** (`term::anchor::changed_cells`): the rows that changed, each as
far as the spans ahead of the tail its two versions share — the art and
its gap, a dozen columns — never the block at the terminal's width, which
was two buffers of 0.4 kB a column a frame. And **a frame only the banner
asked for draws only the banner** (`frame::FrameLedger` over
`FrameRequester::asked`, which counts every request but
`schedule_banner_frame_in`; `Session::draw_banner_frame` →
`InlineViewport::draw_anchor`): no live region rendered, no buffer the
region's size, and where no cell differs nothing written at all — while a
frame anything else wanted is a whole one, as before. The `/mascot` picker's
preview moves the same way (`App::mascot_pose_for`) on **a clock of its
own** — `App::set_mascot_clock` remembers the highlighted mascot and the
reading of the first frame that showed it, derived from the highlight, never
tracked through the keys — so each mascot greets as the highlight lands on
it, its page signing the selection rather than its rows. Gated by the `/settings` **Animate mascot**
row and `ALTER_ZERO_MASCOT_ANIMATION`, which the smoke suite exports `0`;
`smoke.sh` Phase 159 reads the raw byte stream — and holds an idle session
with the mascot moving to within 64 kB of resident memory of one with it
still, at 200 columns — and Phase 160 waits out the
minute for the nap, holds every frame of the sleeper to its snore's one
cell, and wakes it), and the **`/spinner` picker** that
chooses the status line's **spinner style** (the `/theme` picker's layout,
like `/mascot`, over a nine-style catalog — `comet` (the list's first row, and the status line's
look before there was a catalog), the braille-track `gravity`
ball (**the default**) and `wave`, `sparkle`, `dots`, `blocks`, `pulse`, `bars`, `line` —
whose page is **live**: every
row wears its own spinner and the highlighted style previews as a whole
sample status line through `ui::styled_status_line`, the strip's own
renderer, under its caption and **beside** the list from 72 columns (every
description short enough to read whole in an 80-column terminal's preview
column), animated off the injected frame clock with no turn running
(`App::wants_animation_frames`) and its flow signed on the selection rather
than its rows so a frame never churns a purge rebuild, its compact page on a
short terminal keeping three live rows between the reserved slots with the
glyph column sized off the whole catalog; the choice persisted
**per working directory** in `spinner.json` (`docs/config/per-directory-state.md`) and seeded at bootstrap, the styles' frames and colour
rules in `ui/theme.rs` — `sparkle`/`blocks` wearing the banner gradient,
`pulse` a raised-cosine breath at the tool bullet's cadence, the two tracks drawn procedurally on a
braille canvas from whole-millisecond ping-pong/hop curves rather than
tabled — and the switch needing no rebuild, the status line being
live-only) in `docs/screen/spinner.md`; the **spinner tip** (Claude Code's dim
`  ⎿  Tip: …` row hanging off the status line — not at once but once the
turn has run `tips::TIP_DELAY` (3 s), so a quick answer never flashes one;
the next entry of the `tips::TIPS` catalog each turn and a fresh one every
`TIP_ROTATION` (3 minutes) of a long turn; drawn in `App::set_status_times`
on the injected clock, one tip per rotation slot the first frame it is on
screen, so the cursor moves only when a tip is actually seen; live only,
never committed; giving way to the task checklist, which takes the same
slot — `ui::hang_rows` is the one sum the strip geometry sizes by — and
hidden on a `!` turn, in an agent session view, and while a modal or an
overlay keeps the strip off screen; the cursor `None` until
the boundary seeds it from the per-user `tips.json` (`App::seed_tips`, the
unit-test default being no tips), written back at the loop bottom whenever
it moved, beside the `/settings` **Show tips** switch; `ALTER_ZERO_TIPS`
seeding the row for a run, and the smoke suite exporting it `0`) in
`docs/screen/tips.md`; the **lost-connection wait** (`docs/llm/offline.md`: a failed
send is classified at the `reqwest` seam — `LlmError::transport`,
`is_connect()` → `LlmError::Unreachable { host, message }`, the cause chain
kept — and, since a **streamed** body's refused connect surfaces as a body
error (`receiver is gone`) rather than a connect error, the chat transport
checks any other send failure against the host itself with one bodyless
`GET` of the origin through the same client (`openai::Reachability`), and
`llm::retry` answers an `Unreachable` with `RetryStep::AwaitConnection`: a
`StreamEvent::Offline { host, attempts }` per failed connect, a 1 s → 5 s
backoff, another attempt, for as long as the outage lasts and **never
counted** against the bounded `Error retry` (whose `0` still means never);
`TurnStatus::offline`/`AgentRun::offline` — `OfflineInfo { host, attempts,
began }`, `began` the turn clock's reading so `offline for Ns` is one
subtraction off the injected `elapsed`, no second clock — cleared by any
content, a round announcement or a retry (`TurnStatus::recovered`); on
screen the amber `Waiting for internet…` verb, outranking a task verb,
under the usual shimmer, the `offline for` clause in the retry clause's
slot, and `ui::offline`'s `⎿ ((·)) No connection to {host} — trying again ·
N attempts` row hanging off the line through `ui::hang_rows`, the ripple
fading with distance on the status line's own clock, the tip giving way to
it; a refused loopback Ollama stays `ollama serve` advice on the bounded
retry (`ollama::is_local_base`); a connection lost **mid-reply** (`os error
110` once reqwest's keepalive/`TCP_USER_TIMEOUT` give up on a silent path, a
reset, a body cut short — `LlmError::Http` with content emitted) restarts the
round on the bounded retry instead of ending the turn, the
`StreamEvent::Retrying` announcing it **voiding** the failed attempt for
every consumer — `App::withdraw_attempt` (back to `App::track_attempt`'s
mark, popping only reply text and thoughts), `AgentRun::apply`, the
subagent forwarder's `RunRecorder` — the backend leaving a failed attempt's
open thought unclosed, the boundary purge-rebuilding whatever had reached
scrollback under a `Connection lost mid-reply — starting it over` toast
(`docs/llm/offline.md` *A connection lost mid-reply*, `smoke.sh` Phase 145); Esc
interrupts and the undo hands the unsent message back; `smoke.sh` Phase
129), and the **`/theme` picker** that switches
the whole **colour theme** (`docs/rendering/theme.md`: every colour the chrome paints
— the accent the pickers select with, the success/error/warning hues, the
dim, the user bubble, the diff tints, the banner gradient — plus the
syntect theme the code blocks and file cells are coloured with, one design
system per entry: the four Catppuccin flavours with **Mocha the default**
(the code had worn it since the syntect port; the chrome now matches),
`onedark` — the TUI's original chrome value for value, over Atom's One Dark
code — Dracula, Nord, Gruvbox, Solarized, Monokai, and `ansi`, the
terminal's own sixteen colours with bat's `ansi` code theme, so the TUI
follows the terminal's theme. codex's theme picker in the family's frame:
a `Select theme` title over a dim subtitle saying what a theme changes, then
the catalog in the **picker family's shape** (`docs/architecture/view-flow.md` *A
picker's page*: the accent `→` on the selection under the `❯` search line,
the other rows indented under it, a ten-row centred window — the other
previewed pickers show five — over the dim `(n/total)` counter, the hint led
by `↑/↓ to navigate`), every row wearing a
five-`●` swatch of its own
palette, the highlighted theme previewed on **real cells** — a user bubble,
an `Edit` diff cell, a reply with a code line, built by
`message_lines`/`tool_lines` with the theme scoped active around them
(`ui::with_theme`) so the preview and the conversation can never disagree —
under codex's bold-title-over-dim-subtitle caption, laid **beside** the
list once the terminal has room for the catalog-sized list column, a
four-column gap and the sample unwrapped (`THEME_PREVIEW_MIN_COLS`, 71
columns in all; under that it stacks under the list), each preview row's
line style folded onto its spans so the bubble's ground never paints the
list — a still page signed on its rows; and on a terminal too short for that
page, a **compact** one instead (`theme_view_lines(app, width, height)`
choosing by the rows it may have): codex's short panel, where the preview
yields first — the header (kept on the first compact rung, shed on the
next), the search line, a `COMPACT_LIST_ROWS` (3, the family's one compact
window) window of the list between codex's reserved `↑`/`↓` slots (directly
under the search line and over the hint, blank when nothing is hidden that
way, so it is one height at every selection), the hint — since
bottom-anchoring the whole page there kept only the preview on screen and
flowed the theme names into scrollback; and on a terminal shorter still that
compact page — which hugs its rules like every framed page, nine rows —
sheds the rest one row at a time — the `↑`/`↓` pair, the top rule, the rows
down to the highlighted one, the bottom rule, the hint — and never its
search line (`model_view::compact_page`'s eight rungs, every search-line
picker's: bottom-anchoring the compact page had flowed the search line, and
the caret with it, into scrollback); the family rule, and its shared
pieces (`model_view::first_page_that_fits`, `compact_page`,
`placeholder_window`), are `docs/architecture/view-flow.md` *A page that sheds rows
before it flows*.
The mechanism: `ui/theme.rs`'s colour `const`s became **accessor functions
of the same name** (`tool_ok_color()` where the `TOOL_OK_COLOR` const was) reading the
**active theme's** `Palette` (`ui/palette.rs`, twenty roles per theme),
the active theme a **thread-local** the boundary sets — at bootstrap before
the banner is built, and on a switch (`tui::theme::Session::select_theme`:
save `theme.json`, `ui::activate_theme`, toast, purge rebuild, which is
what recolours every committed row) — a thread-local rather than a global
so every test thread has its own, and rather than a parameter because four
hundred call sites in builders that take no `&App` read it; the three
row caches (`TranscriptCache`, `ContextCache`, the queued-rows memo) key on
it; `highlight::Highlighter::new(lang, code)` takes its `CodeTheme`
explicitly and keeps it for the block; `wrap::lerp_color`/`blend_color`
mix RGB ends and *step* between named ones, which is what lets the ANSI
theme exist) in `docs/rendering/theme.md`; the **`/donate` page** (`docs/slash-commands/donate.md`: the
project's crypto donation addresses, one command away — the `/hooks`
browser's sibling, a read-only composer-replacing page with no text entry
and the hidden cursor seated on its `❯`: a red heart over the
banner-gradient `Support Alter Zero` title, a dim two-row blurb, each
address as a numbered `❯ 1. BTC  Bitcoin` row (the ticker and the coin,
never a network — the row stays one glance wide) over its rounded box (the
`/login` device page's), the
highlighted row and box lit in the accent, and **under** each box the dim
`Networks: …` caption naming where that address is reachable — a list, not
a name, because the one EVM address answers on Ethereum, Linea, Base,
Arbitrum, BNB Chain, OP and Polygon alike, and a page naming only the first
would leave the other six to a guess whose wrong answer is unrecoverable
(the label agrees with the count — `Network: Solana` — and the caption
wraps at the box's own inset rather than cutting a chain name); an amber
caution then points at those captions, saying once that a coin goes only
over a network listed under its address, and Enter/`c`/a digit
copies the highlighted address through `/copy`'s clipboard path with a
`Copied the BTC address to clipboard` toast while the page stays open; the
catalog is the const `app::DONATION_ADDRESSES`, never a file, and the
page is still, so it flows signed on its rows; on a terminal too short for
every box the addresses the highlight is not on collapse to their label
rows — an accordion, the highlighted one keeping its box and its networks
under its own label — before the title and the blurb go, and then the
highlighted address stands alone between the ↑/↓ overflow slots, the
caution and the hint staying on every page, `docs/architecture/view-flow.md` *A page
that sheds rows before it flows*) in `docs/slash-commands/donate.md`; the
**`/sponsor` page** (`docs/slash-commands/sponsor.md`: `/donate`'s twin over the const
`app::SPONSOR_LINKS` — the developer's GitHub Sponsors URL and contact
address, each a `❯ 1. GitHub Sponsors  monthly or one-time` row over its
value in the rounded box, the value an OSC 8 link (the URL, `mailto:` for
the address) stamped before the wrap; Enter/`c`/a digit copies it with a
`Copied the sponsor link to clipboard` toast and the page stays open; no
caution row, nothing there being unrecoverable; built from the parts
`donate_view` now shares — `title_line`, `label_line`, `value_box` and the
`boxed_list_page` ladder — so the two pages shed rows identically;
`smoke.sh` Phase 156) in `docs/slash-commands/sponsor.md`; the
**`/discord` page** (`docs/slash-commands/discord.md`: `/sponsor`'s twin over one const
invite, `app::DISCORD_INVITE` — never a file, since a fake Discord invite
is a phishing lure — under a `♥ Join the Alter Zero Discord` title, whose
words around the name `title_line` now takes on both sides so the name
still comes from `HEADER_NAME`; one `❯ 1. Discord  invite to the community
server` row over the invite in the lit rounded box, an OSC 8 link to
itself; no catalog and no highlight to move (`app::DiscordPage` is empty),
so the hint names no arrows and Enter/`c`/`1` copy it with a `Copied the
Discord invite link to clipboard` toast, the page staying open; the ladder
over one entry is the whole page, then the row without the title and blurb;
`smoke.sh` Phase 167) in `docs/slash-commands/discord.md`; the
**`/export` page** (`docs/slash-commands/export.md`: `/copy`'s sibling over the **whole**
conversation — the `/donate` page's shape, a read-only composer-replacing
two-row page, `❯ 1. Copy to clipboard` over `2. Save to file`, the
highlighted row's dim description under the list (the `/settings` shape:
the clipboard row says where the text goes, the file row names
`conversation-YYYY-MM-DD-HHMMSS.txt` and the cwd it lands in), a pick
**closing** the page since the choice is its whole point; what is exported
is `ui::export_text` — the Ctrl+O page's own rows top to bottom, the
startup banner it opens with (mascot, `Alter Zero (v…)`, cwd, the
`/ commands  @ files  ? shortcuts` hint) included, every tool call's full output
and the live tail mid-turn, the viewed agent's transcript inside its
session view, at
the terminal's width so the file lays out as the screen did, styles
dropped and every row `trim_end`ed, one closing newline — written through
`/copy`'s clipboard path (`Copied the conversation to clipboard`) or to a
`create_new` file in the cwd stamped off the local clock and stepping to
`-2`, `-3` rather than ever overwriting (`app::export_file_name`, the
toast naming the file written); an empty conversation is a `Nothing to
export` toast, never an empty file; `smoke.sh` Phase 122) in
`docs/slash-commands/export.md`; the **`/context` page** (`docs/context/context-usage.md`: what
fills the context window — the `/export` page's family, read-only and
composer-replacing, working mid-turn under the strip — counted by the pure
`context_usage` core from **the very sources the request is built from**:
the system prompt split at its headings, the tool schemas as the client
serializes them (`ReplySource::tool_definitions`/`agent_tool_definitions`,
`LlmBackend` keeping them beside the client's array in the one
`sync_tool_specs` so the two cannot drift), the MCP ones grouped by server,
the derived context's `<system-reminder>` split into project docs (the
stored `App::user_instructions`, found whole, so an `AGENTS.md` quoting a
header is never cut) then skills, agent types and secrets by the headers
each contributor writes, and `context::context_messages` split into your
messages, shell commands, app notices, replies, tool calls, tool results,
images and the compaction summary — the user-role text by **origin**, noted
as the derivation lands it (`context::context_messages_with_origins`) —
every count the token estimate put in the provider's tokens by what its
usage frames taught (`tokens::Calibration`, `docs/context/token-estimate.md`),
marked `≈`, while the usage rows under
it are the provider's own frames (`App::last_usage`, dropped with the
conversation a `/clear`, `/resume`, rewind or compaction replaces; the
`UsageLedger` since launch, subagents included, a viewed agent's own inside
its session view): tokens in and out and the cache-hit share as a meter
(`>99%` and `<1%` short of all or none); a window bar in category
colours with the free space and the hatched auto-compact reserve allotted
on cumulative cell boundaries, so the hatch starts at background
compaction's ceiling (85% of a 200k window) to the cell; a
legend whose highlighted row's parts sit beside it from 76 columns, the
highlight following the largest category until the user moves it; **live**
— `tui::context_usage` hands over the tool set and re-counts at the loop
bottom only when a signature over the history, prompts, reminder inputs and
tool-set revision moves, each text's count read from a per-page
`context_usage::CountMemo` so a re-count tokenizes only what is new (55 ms
→ under 1 ms per commit at 288k tokens); the family's shedding ladder on a
short terminal, ending on the compact pages' legend window under the title
row and then that row alone, so it never flows; an overlay opened from the
page never arming the Esc-Esc rewind (`App::overlay_esc_backtracks`);
`smoke.sh` Phase 144) in `docs/context/context-usage.md`; the
**`/usage` page** (`docs/slash-commands/usage.md`: what is left of every **subscription**
the app is signed in to — `/context`'s family, read-only, composer-replacing,
working mid-turn under the strip — a section per subscription, the one in use
first and tagged, its rows indented under its name, each limit a bar of the
share **used** (green, amber from 75%, red from 90% or once the provider says
the limit is reached, `Limit::reached`, which also writes a red `limit
reached` on the row — a note only for a stop no row explains; one bar length
for the whole page, `bar_length`, so the column lines up — set by the
terminal's width alone, 20 cells wherever a countdown fits beside it and
never below 8, never sized to a row's text, so a long row costs only itself
and the bars hold still as the countdowns tick — any use filling a cell),
the counts behind it in their unit and when it resets as a countdown
and a local time (`resets in 1d 23h · Tue 2:36 PM` — `App::set_usage_now` per
draw and `App::set_local_offset` once, a `fn(i64) -> i32` so a reset across a
DST change reads the right hour; a narrow row gives up the clock time, then
moves the counts under the bar), every bar before every balance, the
provider's notes, and the **highlighted** subscription's usage page as one
OSC 8 link over the hint that `c` copies (`llm::usage::dashboard_url`);
the subtitle's freshness relative (`updated 3m ago`, `refreshing…`); every
subscription read on a worker of its own (`tui::workers::spawn_usage_fetch`
→ `llm::usage::fetch_usage`) through the chat request's own credential seam —
ChatGPT's `wham/usage` on the backend's root, Copilot's
`copilot_internal/user` with the stored GitHub token itself (the plan off
`access_type_sku` first, since a Free seat reports Pro's `individual` slug;
`ALTER_ZERO_GITHUB_API_BASE` moves it and the token exchange), ClinePass's
plan (named by its billing interval) then `usage-limits`, and **no request at
all** for a Console sign-in, which bills per token and has nothing to read —
each parsed leniently, section by section, into one
`llm::usage::UsageReport`; results keyed on **rounds** the pure core hands out
(`App::begin_usage_round`/`finish_usage_fetch`, the counter on `App` so a
reopened page never takes an old round's answer); a closed page's reports
kept (`App::usage_kept`) so a reopen shows them at once, `refreshing…`;
re-read every minute while open (`App::usage_refresh_due`, the slow
`USAGE_TICK_INTERVAL` frame) and on `r`, a failed refresh keeping the last
report under an amber reason; nothing signed in a toast, never an empty
page; Ctrl+O/Ctrl+D passing through over it, `/context`'s rule; the family's
ladder on a short terminal, folding every section but the highlighted one to
its fullest limit, then the header into one title row, ending on one folded
row per subscription; `smoke.sh` Phase 145) in `docs/slash-commands/usage.md`; the
**`/login` sign-in fork** (the
flow's root now asks *how* you sign in — under a `Select login method` title
and no filter, three rows being a question — **Sign in with an account**,
**Sign in with an API key** or **Sign in with a local model** — because
GitHub Copilot is not a key you paste and a local server takes an address,
not a key: the three lists
partition the providers by `auth`, and a local server's page **tests the
address before saving it** — the `/model` listing run on the `/login`
worker, the verdict worded by the pure `llm::local::verdict`, a 401 asking
for the server's token on the same page, LM Studio shipping beside Ollama
over chat completions with its native `/api/v1/models` listing behind a
relative `api_model_base`, a keyless provider sending no cache breakpoints
and a stopped one on this machine answered with the test's own sentence
rather than the offline wait (`local::refused_advice`), a save that a
variable exported in the shell overrides naming the variable to unset
instead of confirming (`ServerSave::overridden_notice`), a listing body
with no models list told apart from an empty one (`models::not_a_listing`
— LM Studio answers a path it does not serve with 200 and an error object,
so an LM Studio before 0.4 falls back to `/v1/models` and its port typed in
as Ollama's is refused), an unloaded LM Studio model's window unknown
rather than its maximum, and LM Studio's bare-string stream frame for a
prompt longer than the loaded context surfaced (`openai::parse_sse_error`)
as advice to raise it (`local::refusal_advice`),
`docs/providers/local-models.md`, `smoke.sh` Phase 141.
Below that root the lists carry **no heading** (each used to repeat the row that opened it, in
cyan, for two rows that said nothing the hint below them doesn't) and every
row states its own reachability — `{name} · ✔ configured` when a key or token
resolves, `{name} · ◯ unconfigured` when none does — only the **`✔` is
coloured** (the `/model` picker's green: the mark is what the eye hunts for
down a column of names, while its word, the `◯` and the ` · ` stay dim, a
status being a fact rather than an alert) — since the absence of a mark is a
poor answer to the one question a sign-in list is opened to ask — while the **key step introduces the provider it is asking
for**: the file's own `description` and a linked `Create a key at
{api_key_url}` (`Install it from …` for a keyless one) between the title and
the field, wrapped never clipped, omitted whole when the file says neither,
which is also what made the field's row stop being a constant —
`view_prompt_row` finds the `❯` in the page the paint just built. `auth =
"github_copilot"` in `providers.toml` puts it in the subscription list, where
Enter runs GitHub's **device flow** on the loop's fourth worker (the one that
runs for *minutes*) and the page shows the one-time code in a rounded box over
the URL to enter it at — no browser is launched, `c` copies the code through
`/copy`'s own clipboard path, the `expires in 14:11` countdown is a boundary
clock read injected per draw and the cursor hides (a wait, not a field), and a
failure stays *on* the page in red rather than closing the explanation away
with itself. Both halves end in the **same** `.env` store under the provider's
`api_key_env`, which is what makes the fork cheap — `/model`, the ✓ marks, the
capability probe and the next launch need no second mechanism. What is stored
is the long-lived GitHub **OAuth** token; what the API takes is a ~30-minute
**bearer**, exchanged from it (and cached in memory, never written) by the one
`copilot::request_auth` seam both `stream_chat` and `fetch_models` resolve
through — `AuthScheme::ApiKey` answering with the stored key and **no I/O at
all**, so every existing provider's path is byte-identical, and the exchange
additionally naming the account's own host, since a Business seat is served
from one the file cannot know. Its cached life comes from `refresh_in`, never
`expires_at`: a clock running ahead makes the latter already past and
re-exchanges on every request. Copilot's `/models` then feeds the three
existing per-record sniffs a branch each — the prompt cap
(`max_prompt_tokens`, which Copilot sets *below* the nominal window and
actually enforces) as the context window, `supports.vision`, and
`supports.reasoning_effort`, which is the **Ctrl+T ladder itself** rather than
the hardcoded guess every other provider gets — while `entry_of` drops the
records this client cannot call at all (embeddings, and the `/responses`-only
reasoning family). On the wire the mode is a top-level `reasoning_effort`
string *instead of* the `reasoning` object, whose unknown-field 400 blames the
model, and three per-request headers ride along: `X-Initiator` (billing —
GitHub charges the user's round and not the agent's tool loop),
`Copilot-Vision-Request` with an image, and `X-Request-Id`) in
`docs/providers/copilot.md`; the **OpenAI ChatGPT sign-in** — the subscription list's
second row, and the two things a second subscription turned out to need
(`docs/providers/chatgpt.md`): a second *sign-in shape* and a second *wire format*.
`auth = "chatgpt_codex"` runs OpenAI's **browser PKCE loopback** on the same
worker Copilot's device flow uses and reports on the same two messages,
because the two pages are the same page — something to show, then a wait; what
differs rides `SigninKind` on the row, injected from the provider's `auth`
scheme rather than guessed from what the flow has filled in yet, so the
browser page gives the URL its own row **bare** over `Sign in there — this
window continues by itself`, shows no code box, and `c` copies the **link** (a
URL far too long to retype, where a `c` bound to a code that does not exist
would be dead on the one page that most needs it). Both pages' URLs are real
**OSC 8 hyperlinks** (`ui::model_view`'s `model_linked_rows`, `docs/rendering/links.md`)
— stamped on the *unwrapped* text so every hard-broken fragment opens the whole
target, which is why the browser page needs no verb in front of its link, and
keeping the caller's colour so the device page's deliberately dim URL gains an
underline rather than the chat link dress. The listener binds `127.0.0.1:1455` (falling
back to `1457`) while the redirect URI names `localhost`: OpenAI's allow-list
is pinned to those two ports against Codex's client id, so a port of our own
is refused at the authorize step — and binding `"localhost"` can resolve to
`::1` and miss the browser entirely. A headless machine has no browser to
hand that link to, so the row offers **two** flows: Enter on `ChatGPT
Codex` opens a titled two-row **sign-in method choice** first
(`KeyStep::SigninMethod` — `Select ChatGPT Codex login method:` over
`Browser login (default)` / `Device code login (headless)`, the root's own
row dress and hint, no `❯` filter and a hidden cursor since two rows are a
question rather than a list, Esc from *either* page returning to it with the
row just tried highlighted, codex's own "on a headless machine press Esc and
choose the device code"), whose device row runs **Codex's device-code flow**
(`chatgpt::request_device_code` / `await_device_approval`,
`docs/providers/chatgpt.md`): `POST {issuer}/api/accounts/deviceauth/usercode` for a
code (its `interval` arriving as a *string*, floored at a second, five when
absent), the Copilot device page showing it beside `{issuer}/codex/device`
with a fifteen-minute countdown, a poll of `/deviceauth/token` that reads
`403` **and** `404` as pending, and the grant's **server-minted** PKCE
verifier redeemed at the shared `/oauth/token` with `redirect_uri =
{issuer}/deviceauth/callback` — no port bound, no `state`, the same
`exchange_code` the browser flow ends in, so everything after the token set
is byte-identical between the two. Which pages a row can open is the
scheme's to say (`tui::config::signin_kinds` → `SubscriptionChoice::kinds`,
the first the default; a row listing one opens it at once, Copilot's way),
`Action::StartDeviceLogin { provider, kind }` carries the pick to the
worker, and `ALTER_ZERO_OPENAI_ISSUER` (read at the boundary, handed in once
through `chatgpt::set_issuer`) points both flows at `smoke.sh` Phase 119's
local stub, which answers codex's own wire shapes and reads the exchange
back off its log. What is stored is the **refresh** token,
and it **rotates**: OpenAI may retire the one just used, and re-presenting a
retired one is terminal, so `chatgpt::persist_refresh` writes the new value
straight back into the `.env` store (through a path `tui::models` hands the
module once at startup, since the mint runs several layers below the
boundary — skipping that call is not a crash but a forced re-login at the next
launch) — only while the store still holds the session's own chain, never
over a token a newer sign-in stored meanwhile (`EnvFile::update_if`), and a
fresh sign-in's `forget` clears the bearer cache without waiting behind a
refresh in flight, whose bearer is then dropped rather than cached
(`docs/providers/chatgpt.md`; the Claude and Copilot modules follow the same rules). The `chatgpt-account-id` the backend routes on is read out of the
minted access token's own claims, which is what keeps the store to one value
with nothing to drift; the cached life comes from the token response's own
`expires_in` — a **duration**, Copilot's `refresh_in` under OAuth's name, so a
clock running ahead cannot shorten it — with a five-minute skew off the end,
falling back to the bearer's absolute `exp` only when the response names
none, **and a sixty-second floor** for a fresh token that clock reads as
already expired (one extra mint a minute instead of one, and a rotation, per
request; `docs/providers/chatgpt.md`). Copilot's
`(bearer, base)` seam widened into `auth::request_auth`'s `RequestAuth`
{bearer, base, headers} to carry that account header — `AuthScheme::ApiKey`
still answering with the stored key, no override and **no I/O at all**. The
wire format is a **separate** provider key (`wire_api = "responses"`), not a
consequence of `auth`: how you authenticate and what shape the request takes
are two questions, and an API key can reach the Responses API too.
`src/llm/responses.rs` translates both directions between it and the Chat
Completions currency the rest of the crate uses, so the agent loop, the
transcript, the rollout and the derived context are untouched — `messages`
becomes an `input` array of typed items (a tool call is a `function_call` item
of its own, its result a `function_call_output` linked by `call_id`, and there
is no `role: "tool"`), the system prompt is hoisted into the **required**
top-level `instructions`, parts are `input_text`/`input_image` (the image URL
being the *value*, not a nested object), `store: false` is mandatory, an empty
assistant `content` array is a 400 where chat completions tolerates `""`, and
`Off` sends no `reasoning` field at all since this API has no `enabled:
false`. `drain_responses` is `drain_stream`'s sibling over the shared
`pump_lines` byte loop, so Esc is honoured identically either way; its one
structural difference is that a tool call arrives **whole** on a single
`response.output_item.done` frame rather than as accumulated fragments (the
pieces that do stream — the name as the item opens, the argument deltas — are
surfaced for the token tally and the live `write` preview, the finished item
adding whatever of the call none of them carried, `responses::ToolStreams`,
`docs/tools/write-streaming.md`). Its
`/models?client_version=…` listing — the query is required, not defaulted —
answers `{"models": […]}` with `slug`, `context_window` ×
`effective_context_window_percent` (the share the backend enforces, Copilot's
`max_prompt_tokens` rule), `input_modalities`, and a
`supported_reasoning_levels` ladder that is the Ctrl+T cycle itself, `ultra`
included — a rung above `max` that no other provider names and that
`ReasoningEffort` gained for it. Encrypted reasoning deliberately does **not**
round-trip: carrying it would mean a new `ChatMessage` field threaded through
`context`, the rollout and the transcript, so the model re-reasons each round
— a quality cost, not an error) in `docs/providers/chatgpt.md`, and **fast mode**
— codex's `/fast`, `docs/llm/fast-mode.md`: a model whose ChatGPT record lists
a `priority` service tier (`service_tiers: [{id, name, description}]`,
every model on the account today, `Fast — 1.5x speed, increased usage`) is
switched to priority processing by **a command per listed tier** — the
palette builds `/fast`, `/ultrafast`, whatever the record names, out of
the model's own `service_tiers` (`App::commands`: the static `COMMANDS`
registry with one `SlashCommand::tier` row per tier spliced in right after
`/model`, codex's `SlashCommandItem::ServiceTier`; named by
`ServiceTier::command_name`, the lowercased name slugged to one token,
described by the record's own cost statement, carrying the tier as
`CommandEffect::ServiceTier`, no row for a tier listing nothing usable or
shadowing a built-in), so nothing about a tier is hardcoded and a tier the
backend adds tomorrow is a command the day it is listed; each command
toggles its tier (`SpeedState::toggle`, codex's
`toggle_service_tier_from_ui`: select it, the same command again for
standard, another tier's command switching straight over), with a `Speed:
fast — 1.5x speed, increased usage` toast repeating the backend's own cost
statement, and a model listing no tier lists no such command at all (an
unmatched `/fast` is swallowed like any other miss) — the choice riding both OpenAI wires as the top-level
`service_tier` beside codex's `x-codex-routing-hint:
model={model}[;tier={tier}]` header (sent on every ChatGPT request, tier or
not), shown after the thinking mode in the footer (`gpt-5.5 medium fast ·
~/repo`), persisted as `config.json`'s `speed` blob beside the `thinking`
one (the empty blob marking a model known to list none, an absent one
probed for like an unknown thinking state) and carried across a `/model`
switch to a model listing the same tier — while a pinned subagent model
(`with_model`) and the auto-mode classifier run standard, since a tier the
model does not list is a request the backend may refuse; verified live
(`tests/live_caching.rs`); the **Anthropic
provider** — Claude reached two ways over one **third wire format**
(`wire_api = "anthropic"`, `src/llm/anthropic.rs`, `docs/providers/claude.md`): a
pasted Console key and an **account sign-in**, `auth = "anthropic_console"`,
whose PKCE loopback runs on the same `/login` browser page ChatGPT's does and
whose constants come from Anthropic's own published CLI. It is deliberately
**not** the Claude Pro/Max subscription sign-in: Anthropic's usage policy does
not permit a third-party client to offer Claude.ai login or route requests
through subscription credentials, and making that one work would mean
impersonating Claude Code down to a mandated *"You are Claude Code…"* first
system block — so `no_client_identity_is_ever_injected_into_the_system_prompt`
pins that the system array is the user's own prompt and nothing else. The
credential's *placement* is what the seam gained: this is the one wire format
whose API key is not a bearer (`x-api-key`, with `Authorization` reserved for
OAuth and both together refused), decided from the **(scheme, wire format)
pair** since an Anthropic key on a chat-completions shim is still a bearer —
while an OAuth bearer additionally carries the `anthropic-beta:
oauth-2025-04-20` a pasted key must not send. The two OAuth grants disagree
about everything (form-encoded code exchange with *no* beta header; JSON
refresh *requiring* one), refresh tokens rotate through the same write-back
`docs/providers/chatgpt.md` describes, and a sign-in granting no `user:inference` scope
is refused **at the sign-in** rather than at the first turn. The translation
is `responses.rs`'s contract over a stateful round: the system prompt hoists
out of `messages` whole, a tool result is a `tool_result` block in a **user**
message with a batch's results merged into **one** (splitting them teaches the
model to stop calling tools in parallel), a tool call's arguments arrive as
`input_json_delta` **partial JSON** keyed by content-block index (a parallel
batch interleaves them), `max_tokens` is mandatory, `temperature` is never
sent (removed from every current model, where it is a 400), and usage is
**summed** — `input_tokens` is the *uncached remainder*, so reading it alone
reports a few dozen tokens against a 1M window. `capabilities.effort` is the
**Ctrl+T ladder itself** (the third provider to name one natively) beside
`capabilities.image_input` and `max_input_tokens` — the window, not the
`max_tokens` output cap sitting next to it — and the listing asks
`limit=1000` because its default page of 20 truncates the catalog with no
error anywhere) in `docs/providers/claude.md`; the **Ollama provider** — local models
over a **fourth wire format** (`wire_api = "ollama"`, `src/llm/ollama.rs`,
`docs/providers/ollama.md`), Ollama's *native* `/api/chat` rather than its
OpenAI-compatible `/v1`, for the one thing `/v1` cannot carry:
`options.num_ctx`. Ollama loads a model at a 4096-token context on most
machines and truncates a longer prompt **silently** from the front, so the
window the footer gauges against is the window the request asks for —
`ModelConfig::context`, filled from the same `context_window()` the gauge
reads, the startup probe rebinding on this wire alone once the listing
names it; the per-model rule is the Modelfile's own `num_ctx` (only
`/api/show` carries it, which is why the catalog shows every model), else
`OLLAMA_CONTEXT_LENGTH`, else the 32K `DEFAULT_NUM_CTX_CAP`, never past the
model's maximum, the cloud uncapped, `ALTER_ZERO_CONTEXT_WINDOW` outranking
all of it. No key is needed (`auth = "optional_key"`, the one scheme
`is_usable` accepts keyless; a stored `OLLAMA_HOST_API_KEY` still rides as a
bearer for a proxy in front of that server — its **own** variable, never
`ollama_cloud`'s `OLLAMA_API_KEY`, since two providers naming one variable
share one credential and a pasted cloud key then configured the local server
too), so the provider is **configured by being pointed at** — `OLLAMA_HOST`
resolving (`api_base_env`, Ollama's own grammar ported as
`ollama::host_url`), a key, or `ALTER_ZERO_PROVIDER` — which is what keeps
every `/model` open from fetching a server most users don't run;
`/login`'s row for it is a **host field** (`KeyKind::Host`: shown as typed,
an empty Enter saving the default) rather than a masked secret. The catalog
is `/api/tags` plus one `/api/show` per model, answering all three
capability questions natively — `vision`/`thinking` off the explicit
`capabilities` list (absence is *no*; an embedding-only model is not
offered), the window as above; `thinking` makes an on/off reasoner
(`think: true/false`, on by default — the seeded mode says so) except the
gpt-oss family, whose thinking is a `low/medium/high` **level** with no Off.
The stream is NDJSON over the shared `pump_lines`, a tool call landing
**whole** with **object** arguments (and sent back as one — a string is a
400), an image riding as bare base64 in `images`, a tool result naming its
tool, usage the final frame's `prompt_eval_count`/`eval_count` (verified to
report the whole prompt on a cache hit), and the machine-shaped refusals —
server not running, model not pulled, `does not support tools/thinking`, an
image on a blind model — rewritten into what to do. `tests/live_ollama.rs`
drives it against a real server; `smoke.sh` unsets `OLLAMA_HOST` beside its
key scrub for hermeticity; the **Google Antigravity provider** — a Google
sign-in to the models Antigravity serves (Gemini, and the Claude and GPT-OSS
models Google routes through it) on the account's Antigravity quota, over a
**fifth wire format** (`auth = "google_antigravity"`, `wire_api =
"cloud_code"`, `src/llm/antigravity.rs` the sign-in, `src/llm/cloud_code.rs`
the wire, `docs/providers/antigravity.md`). An **unofficial** route, and the `/login`
row says so: Antigravity's own public desktop OAuth client, Google's PKCE
loopback on `localhost:51121` (any free port after), `access_type=offline` +
`prompt=consent` for a refresh token, and the agy CLI `User-Agent` the
backend gates its catalog on (404 for a hidden model otherwise) — but **no**
"You are Antigravity" identity prompt, which the backend does not require
(`no_client_identity_is_ever_injected_into_the_system_instruction` pins the
system instruction to the user's own prompt, `docs/providers/claude.md`'s line). Every
request names the account's **Cloud Code project**, so `RequestAuth` gained
`project` (the one credential fact that rides the body): `loadCodeAssist`
finds it once per process, and the sign-in — the one place that may wait, on
its cancellable worker — **onboards** an account the backend has never set up
(`onboardUser`, re-asked until done), with `aicode-consumers` the last resort
and `ANTIGRAVITY_PROJECT_ID` outranking all of it; `forget` drops a bearer,
never the account's setup, since the `/login` boundary forgets the very token
a sign-in just stored (`smoke.sh` Phase 148 caught exactly that). The request
is Gemini's `generateContent` in a `{project, model, request, requestType,
userAgent, requestId}` envelope on the **daily** host only (hosts are never
mixed): the system prompt hoisted into `systemInstruction`, results as
`functionResponse` parts of one user turn, call ids only for Claude/GPT-OSS,
tool schemas per family (`parametersJsonSchema` with local `$ref`s inlined
for Gemini; the bridge's six allowlisted keywords in `parameters` for the
rest), `includeThoughts` with the level left to the runtime id's suffix for
Gemini and a budget for Claude's `-thinking` routes and GPT-OSS, a per-family
`maxOutputTokens`. **Thought signatures** must come back, and the crate keeps
no reasoning in its context, so a process-wide byte-bounded memo keyed by call
id holds them: the first call of each model turn carries its real signature
or Google's `skip_thought_signature_validator`, and a Claude tool loop opens
on the memoised thinking that started it — or, its opening round unknown (a
`/resume` mid-loop), is sent without thinking rather than with a block the
server would refuse. The catalog is `fetchAvailableModels` for the project,
curated by the backend's own `agentModelSorts`, router slots/images/internals
dropped, and **level siblings grouped** (`gemini-3.8-flash-{low,medium,high}`
is one `gemini-3.8-flash` row whose Ctrl+T ladder is exactly those levels,
the request re-appending the suffix — so the id sent is always one the
catalog listed); its `quotaInfo` is the `/usage` page (a bar per row under
its family, the plan off `paidTier` since `currentTier` reads free on a paid
seat); `antigravity::auth_advice` words the verification link (Google's own
host only), a spent quota and when it resets, a rate limit, no capacity and a
model gone; `smoke.sh` Phase 148 plays the browser against a stub for the
whole sign-in → onboarding → `/model` → turn → `/usage` path; the **xAI Grok
provider** — Grok on an xAI account's SuperGrok subscription, a **device-code
sign-in** (`auth = "xai_grok"`, `src/llm/xai.rs`, `docs/providers/xai.md`): the RFC
8628 flow Grok's own CLI runs, on its public client id and the scopes the two
reference clients (pi, hermes-agent) send — `{issuer}/oauth2/device/code`,
then `{issuer}/oauth2/token` for the poll and the refresh, `auth.x.ai` unless
`ALTER_ZERO_XAI_ISSUER` points elsewhere (Phase 174's stub), no OIDC
discovery — whose answer's **prefilled** `verification_uri_complete` is the
link the device page shows (`https`, or loopback `http`, else refused), the
row under it saying *and confirm this one-time code* where a link already
carries the code (`ui::login_view`), the first poll one interval in,
`slow_down` taking the interval it names else RFC 8628's five seconds
(`xai::slowed`, never faster, and every interval held under
`xai::MAX_INTERVAL`, a minute), a 408/429/5xx naming no OAuth error polled
again (`Poll::Retry` — the code is still good), and the confirmation naming
the `id_token`'s email alone (`xai::account_name` — the access token names
no account and xAI's provider issues no `preferred_username`). Refresh tokens are
**single-use** — every mint rotates the pair and revokes the token presented
— so the gate, the write-back and the rotation map are load-bearing; the
write-back goes under the provider's own variable (`ModelConfig::api_key_env`,
which a user's file may rename) rather than a pinned name; and since two
sessions sharing a config home share the credential, a refresh takes
`keystore::lock_credential`'s per-credential `flock` beside the store, reads
the store again under it and presents a token found there this process has
never seen (another session's rotation) rather than the one it last knew —
one it knows is retired, or any while the token is exported in the shell,
it does not, writing its rotation over a retired one — while every write of
the store, any provider's, holds `{store}.lock` across its read and rename,
so two sessions writing different variables never undo each other
(`docs/providers/xai.md` *Two sessions, one sign-in*, `smoke.sh` Phase 175). A
refresh **clears** `forgotten` as it starts, so a sign-in's own `forget` of
the token it then stores no longer throws away the first bearer minted from
it (the other sign-ins' copies still do); a bearer's cached life is the
shorter of `expires_in` and the JWT's `exp`, and a bearer the API rejects —
xAI answers one it can't validate with a **403** carrying
`[WKE=unauthenticated:bad-credentials]` — is dropped (`xai::advise` →
`reject_access`) so the next request mints afresh. The API is the Responses
wire on `api.x.ai/v1`, and `xai::serves` (the scheme, or any `x.ai` base)
makes three differences in `responses.rs`: tool schemas lose the `pattern`/
`format` keywords that break xAI's argument grammar — measured live, a
`\p{…}` pattern is a 400 and a `uri`/`email` format a 500, a hang or garbage
arguments, on both wires — while an `enum` is kept whatever its values, every
model choosing a listed `text/plain` or `/usr/bin`
(`xai::sanitize_schema`, walking subschemas so a property *named* `pattern`
stays; `openai.rs` strips the request's copy the same way for a
pasted-key `xai` block on Chat Completions), Off is `reasoning: {"effort": "none"}` (offered only where a
model's ladder lists `none`), and no `include` is asked for, reasoning
being replayed on no provider; the catalog is `/v1/language-models` (the
chat models, their `input_modalities` and `capabilities.reasoning_effort`
ladder — a sniff of its own in `models.rs`) with each window borrowed from
`/v1/models`' `context_length`, falling back to `/v1/models` alone, and a
sign-in's empty catalog an error naming the plan (`catalog_or_error`, the
ChatGPT rule); the
refusals (`xai::auth_advice` — no active subscription, credits spent, a
bearer rejected, the plan's reach, and `refresh_advice`'s dead grant or
tier-denied 403) are lifted out of xAI's `{code, error}` envelope; `/usage`
says xAI publishes no figures and links grok.com, asking xAI for nothing;
`smoke.sh` Phase 174 drives the sign-in past a 503 → listing → Ctrl+T → turn
→ rejected bearer → missing subscription → `/usage` path against a stub; the
**user's own providers**
(`docs/providers/user-providers.md`): `{config_home}/providers.toml` is **laid over**
the embedded shipped table rather than replacing it —
`ProvidersFile::with_user_layer`, a raw-TOML merge where a new id adds a
provider and a shipped id is patched key by key (tables merge, anything else
replaces) — every problem worded as one toast row (a syntax error's line, a
key `Provider::unread` caught through its `#[serde(flatten)]` field with the
fix for `base_url`/`api_base`/`env_key`/`headers`/`api_key`/`model`, a table
of providers under another name (`[provider.groq]`), an unknown
`auth`/`wire_api` value, no chat base, a non-http base; a block with no
`name` is called by its id) that costs only its block (`— skipped`, or
`— kept the built-in` for a patch), each row led by the file `~`-relative,
toasted at startup and again **every time** `/login` or `/model` opens
(a startup toast is easily covered by the next), both of which **re-read
the file** (`ModelSession::reload_providers`), so a provider the agent
writes mid-session is a row at once — and a re-read never takes the
running model's provider away, since every rebuild (a `/settings` knob,
Ctrl+T, `/fast`, the probe) resolves it again and a missing one was a
rebuild skipped without a word: a file that can't be used at all (an `Err`
from `with_user_layer`, the caller choosing what stands — the built-ins at
launch, the session's own table on a re-read) keeps the whole table, and
one that no longer gives a usable definition of the provider in use keeps
that one's (`in_use`, `— kept the one in use`);
`ALTER_ZERO_PROVIDERS_FILE` stands **alone**
(`ProvidersFile::standalone`, the smoke suite's hermetic stubs);
`./providers.toml` is **never** read (a checkout could point a stored key at
its own host before the first frame — the startup review's concern); a keyless
provider naming no host variable is configured by its block alone
(`Provider::configured_by_definition` — LM Studio, llama.cpp, vLLM; no
shipped provider qualifies); `drop_params` takes request fields a strict
server refuses out of every wire's body last (`ModelConfig::drop_refused`,
never `model`/`stream`), since TOML has no null for a kwarg to remove one;
`reasoning_param = "reasoning_effort"` sends the Ctrl+T level on the chat
wire as OpenAI's top-level string instead of OpenRouter's `reasoning` object,
never both (`ReasoningParam`; `none` for Off, nothing for On — OmniRoute's
route to Claude models reads only that string);
and the listing reads a bare-array `/models` (Together), the
`max_model_len`/`max_context_length` window spellings, and a gateway's flat
capability booleans (OmniRoute's `capabilities.vision`, and `effort_tiers`
as the Ctrl+T ladder unless `capabilities.thinking` is `false` — told apart
from Anthropic's same-named `{supported: bool}` tree by a leaf's shape, since
reading a bare `thinking: true` as that tree declared every model behind the
gateway blind, `models::anthropic_capabilities`); `smoke.sh` Phase 140;
the **Ctrl+T thinking-mode
cycle** (a reasoning-capable model's effort — detected per model from the
provider's `/v1/models`, shown beside the model name in the footer, cycled
with a `Thinking: {mode}` toast, riding the request as the unified `reasoning`
parameter, persisted beside the `/model` selection) in `docs/llm/reasoning.md`;
the **`/effort` slider** over that same state (`docs/slash-commands/effort.md`: a
composer-replacing page with no text entry, the active model's thinking
modes as one track — `●━━━●━━━◉───○`, everything up to the knob filled in a
gradient from the accent to the reasoning purple that is keyed on the
*track's* columns so a cell keeps its colour as the knob passes
(`effort_track_color`), each level's wire label under its stop, the
session's current one wearing the family's `✓`, a dim `default` under the
default stop, and under it the knob's level spelled out over what it is
for; **←/→** adjust and stop at the ends, ↓/↑ beside them, Home/End and
digits jump, `d` returns to the default stop (the hint naming it only where
the whole hint fits, `EFFORT_HINT_SHORT` otherwise), Enter/Space confirm
through Ctrl+T's own `Action::SetThinking`
arm, Esc cancels — the knob is a preview until confirmed, and
`App::effort_picker` holds the **mode** it is on, never a position, the
stops derived per draw from `App::thinking` (`App::effort_stops`), so a
ladder the capability probe replaces under the open page leaves the knob on
its level. A level's description is **the provider's own words where its
record gives them** — only the ChatGPT backend's `supported_reasoning_levels`
entries, `{effort, description}`, do — kept as
`ReasoningSupport::descriptions` (`llm::reasoning::LevelDescriptions`: one
plain bounded line per mode, in ladder order) and read by
`ReasoningSupport::describe`, which falls back to the built-in
`ThinkingMode::description`; the confirmation toast repeats the provider's
line too (`App::thinking_notice`, Ctrl+T's and the page's). `descriptions`
is an `Option` whose two empty answers differ — `Some(NONE)` a record read
that said nothing, `None` a state restored from a file written before they
were kept — persisted that way in the thinking blob and the `/model` cache
(the key left out only while unknown), and an unknown one is one more
reason for the startup capability probe (`llm::reasoning::probe_due`),
whose answer now **keeps the mode the user chose** wherever the fresh
ladder offers it and leaves a model the listing does not name with
everything the session knew of it (`llm::reasoning::after_probe`,
`ModelSession::apply_probe`). `ReasoningSupport::default_mode` — where a
fresh `/model` pick starts, and the stop tagged `default` — is the
provider's own default first (OpenRouter's `default_effort`, the ChatGPT
backend's `default_reasoning_level`, xAI's `default_reasoning_effort`),
then medium, the ladder's middle, `On`. On a terminal too narrow for every
label the ones that would touch give way in a fixed order, the knob's never
(`placed_labels`), the `✓` last of all; the description block is as tall as
the tallest level's so the page is one height wherever the knob is; on a
short terminal the page sheds its axis, tag row and subtitle, then its
title, its rules, its labels and its hint, down to the track alone; the
hidden cursor seats on the knob; `smoke.sh` Phase 176);
the **thinking stream** — that reasoning, *shown* (a phase's
chain-of-thought streams live in the strip wearing the **tool cell's shape**:
a `● Thinking…` header — the same `TOOL_BULLET` a running tool wears, because
it means the same thing, blinking at the frame pulse beside a label carrying
the status line's **shimmer** (`ui::status::shimmer_spans_from`, the same wave
the status verb wears over the page titles' gradient, floored here at the near-white
`reasoning_shimmer_base()`, since codex's grey base is unreadable for a
header) — over the
thought in the `⎿` gutter, dim and **italic** (the one cue separating it from a
tool's output there), tail-following its last `REASONING_PEEK_LINES` (3)
wrapped rows — none of it while a collapsed read/search group is open,
whose cell keeps the strip (the status line's `Thinking for Ns` the one sign,
the open group outranking the block in `ui::live::preview_lines`) and whose
line the thought then settles into unseen, Ctrl+O its only view
(`docs/tools/tool-groups.md` *Thoughts*); at the phase's end the cell shape goes
away entirely and it **collapses** into one committed **bullet-less** two-tone
`Thought for 1m 5s · 1.5k tokens (ctrl+o to expand)` line — the `summary_lines`
shape, because nothing is happening any more and what is left is a fact about
the turn — **dim throughout** (`reasoning_label_color()` = `status_done_color()`,
`Done for Ns`'s exact dress, so the pair bracketing a turn reads as a pair);
the text itself never reaches immutable scrollback (which is *why* it can
collapse) but expands in Ctrl+O under that same dim line, minus the hint since
the expansion has none to make room for; `HistoryItem::Reasoning` records it, the rollout keeps it
across a `/resume`, `context::context_messages` **skips** it (a Chat
Completions request has nowhere to put a previous round's chain-of-thought,
so Ctrl+D shows no trace either), the settle points are `ThinkingEnd`/Esc/a
backend error via the one `tui::stream::Session::settle_reasoning`, the
**block goes up over a finalised segment** — `ThinkingStart` flushes the run
of assistant text before it (invariant 4's "flush before you interleave",
gated on the display), so the header sits under the same blank spacer the
settled cell will instead of butting against the paragraph that was
streaming, and the paragraph's withheld last line lands with it — and the
cell's token estimate is **snapped** to the provider's own
`completion_tokens_details.reasoning_tokens` — `TokenUsage::reasoning` — when
the round's usage frame lands, split by weight across a round's several
phases; gated by `ALTER_ZERO_SHOW_THINKING`, whose falsy value restores the
old counted-and-dropped behaviour exactly) in `docs/rendering/thinking-stream.md`;
the **running bullet's blink** (a tool in flight no longer
shows a blue `●` — it shows the permission prompt's grey, and in the live
region that bullet *blinks*, Claude-Code's running dot: shown in that one
grey for the first half of every second and hidden behind blanks of its own
width for the second, so the header text never shifts — never a second,
dimmer shade (the breath it replaced blended two greys, and under a
terminal palette stood still); `ui::tool::bullet_span` is the one source of
every live `●` — tool header, `● Calling …` MCP cell, agent tree and lone
`● Agent(…)` cell, `● Thinking…` — over the boundary-injected
`App::set_pulse` frame clock (one shared phase, so a mixed round's tool
cells and its agent tree blink in step and a background agent animates
between turns), applied in the strip only — `tool_lines` renders at rest so
a scrollback commit can never freeze the hidden half, and the Ctrl+O
transcript stays still to keep its cache's signature clock-free; the `pulse`
spinner style keeps the raised-cosine breath over the `pulse_dim` role) in
`docs/rendering/tool-pulse.md`; the flicker-free frame pipeline
(scrollback commits deferred into the draw's synchronized update) in
`docs/architecture/flicker.md`, and its **slow-stream** half in `docs/architecture/slow-stream.md` — a
model streaming a few tokens a second keeps every intermediate state on
screen long enough to read, so the dummy grew a **pace knob**
(`ALTER_ZERO_CHUNK_DELAY_MS`, `DummyAi::with_chunk_delay`, the startup
delay's twin) and a **token-sized chunker** (`stream::tokens`: three-character
pieces on average, every marker run split one character at a time, so `**`
streams as `*` + `*` and a fence one backtick at a time — the boundaries a
word split never produced) behind the `markdown` scenario, whose
`stream::MARKDOWN_TOUR` streams every block kind as one text-only message;
what the stress found is that a scrollback commit **blanked the live region**
(`ESC[J`) before repainting it — invisible inside the synchronized update,
but a presentable boxless state for a terminal without mode 2026 whose pty
read splits the frame, once per committed line — so `term::paint_frame` now
repaints the region **in place** and blanks only the rows the previous region
left below it (`painted_bottom`, carried through every `scroll_up`), and
`smoke.sh` Phase 121 pins zero region clears over a 65 s token-paced turn
beside scrollback immutability, no row on screen twice, and a box that
never hops up — the second thing the stress found: a closing fence left
the strip nothing to preview, so it dropped its slot and gap and the box
bounced two rows on every code block (and an opener streamed a backtick at
a time bounced it one row, its `` `` `` prose row giving way to a fence
that renders none), and at a narrow width a table header wrapped as prose
collapsed into a shorter grid when its delimiter confirmed), which
`StreamRender::preview` now answers with a **floor** — the last preview's
height less every row `commit` has since moved to scrollback, padded with
blank rows the next content lands on — so the preview never loses more
rows than a step committed, the invariant the differential harness now
carries over the fuzz corpus at every width, with `matches_up_to_padding`
as the contract's one tolerance; the **clickable OSC 8 links** (every URL an assistant
reply shows — a bare URL in prose/lists/table cells, inline/fenced/indented
code, a heading, or a `[text](url)` target — is painted inside an OSC 8
hyperlink carrying the whole URL, so a wrapped URL's every fragment opens the
full target instead of the truncated row text the terminal's own detection
saw — and a `● Read/Write/Edit({path})` header's
path is a link to the **file**, `links::file_url`'s absolute `file://` URI
behind whatever short form the row shows, stamped before the wrap so any
fragment opens the whole file, while the `(`/`)` and the `⎿ Wrote … to
{path}` corner row beneath stay plain — the rule a `[text](url)` suffix's own
` (`/`)` follow too, keeping the prose dress rather than the target's blue +
underline, so the styled run and the clickable run are one run — **and where
the terminal opens hyperlinks a labelled link is its label alone**
(`docs/rendering/links.md` *Labelled links*: `Source: FIDE` in the link dress, the
whole address behind it, where it read `Source: FIDE (https://www.fide.com/…)`;
`links::TargetDisplay` is a per-thread cell like the active theme's,
`Shown` by default so a test, a headless run and the export never hide the
only URL, set once at bootstrap from `links::detect_target_display` —
pure over the environment and the name the terminal answered the startup
read with (`InlineViewport::terminal_name`, the XTVERSION answer
`term::query` takes in — asked for the pictures' sake, and on the links'
own account wherever it could decide, `links::wants_terminal_name`, which
is what reaches iTerm2 over `ssh`, where the pictures' `LC_TERMINAL` sniff
asks nothing; `LC_TERMINAL` itself never hides, since it reaches a mosh
session too): `Hidden` for the terminals known to open
an OSC 8 link (kitty, Ghostty, WezTerm, iTerm2, VS Code, Alacritty, foot,
the VTE family, Windows Terminal, a herdr pane — never Apple's Terminal or
Konsole), by the variables they set or — what names one over `ssh`, where
those stay behind — by its own answer (kitty, Ghostty, WezTerm, foot,
iTerm2; an answer only ever adds a yes), `Shown` under a multiplexer, in
an editor's own terminal (`NVIM`, `VIM_TERMINAL`, `INSIDE_EMACS`,
`TERMINAL_EMULATOR`), for a `TERM_PROGRAM` it does not know whatever an
outer terminal left in the environment, and with `ALTER_ZERO_HYPERLINKS`
off, with `ALTER_ZERO_LINK_TARGETS=hide`/`show` the user's override;
`ui::inline`'s `hides_target` keeps the `label (url)` shape for a target
that is no web address or is past the 2083 bytes a hyperlink carries, and
for a label that spells another address than the one it opens — read off
the label's text as the reader sees it, its runs joined and what never
reaches the screen left out (`shows_another_address`), so an address split
by emphasis, a code span, a zero-width or a control character is still
one — while on every terminal a link with no label is its target, a label
that is its own target is written once as the link (`is_own_target`: a
file named by its path, a web address give or take a closing `/`, a mail
address under its `mailto:`) and a link with no target is its label;
`tokenize_words` hands each word the style of
the space in front of it (`Word::joiner`), so a label of several words is
one underlined, clickable run instead of a link per word; `ui::export_text`
renders with the address spelled out; the `link_probe` example measures
both presentations against a link-free control; `smoke.sh` Phase 158): the
pure
`links` module detects/interns
and stamps the id into `Style::underline_color`, `ui::inline` marks prose and
code (a code URL gaining only the invisible target, never the link dress),
`ui::tool`'s header stamps the file target, `ui::model_view`'s builders link
the sign-in pages' URLs (`/login`'s, and the `/mcp` Authenticate page's
authorize URL — linked **verbatim**, `model_url_rows` over
`links::is_whole_url`, so a click opens exactly what `c` copies, where it
used to print as plain rows that opened a truncated URL; `smoke.sh` Phase
149), and
`term::draw_cells` — the choke point all four cell-write paths share — strips
the carrier and brackets marked runs, `ALTER_ZERO_HYPERLINKS` gating emission)
in `docs/rendering/links.md`; the `@` file-path picker (async walk+rank file search below
the box) in `docs/input/file-search.md`; the large-paste `[Pasted Content N chars]`
placeholder (bracketed paste → a compact placeholder, expanded back on send) in
`docs/input/paste.md`; the **Ctrl+V image paste** (clipboard image → the session's
paste folder, `{config_home}/image-cache/{session}/N.{ext}` numbered in paste
order, staged and header-checked before it takes its number → an `[Image #N]`
composer placeholder whose path rides a separate typed channel to the backend
and reaches the model as `[Image #N: {path}]` in the message text — stamped by
`context::context_messages`, so Ctrl+D shows exactly what the wire carries —
so it knows where the picture was saved and a `/resume` finds it again (the
store bounded by
**size** and not age, oldest session folders evicted past
`IMAGE_CACHE_MAX_BYTES`, since a rollout is kept indefinitely and a calendar
rule would break a conversation still worth resuming) — on Linux the
owner's own encoded bytes are **streamed** into that folder by
`clipboard::linux` *before arboard is constructed*: `image/png`
first, then `jpeg`/`gif`/`webp`, a Wayland pipe or 1 MiB X11 property slices
with `INCR` segments, capped at `CLIPBOARD_IMAGE_MAX_BYTES` and never
decoded, since arboard's decode-to-RGBA plus our re-encode was a ~24 MB
spike per paste and the block that taught glibc to keep the next one,
`docs/performance/memory.md`) in `docs/input/image-paste.md`; the **inline images** (`docs/rendering/images.md`:
a pasted screenshot and the `read` tool's image reads drawn as **real
pictures** in the conversation — kitty / iTerm2 / sixel where the terminal
speaks one, unicode half-blocks everywhere else, via **`ratatui-image`** —
flush at the left margin under the cell that produced them, one blank row
apart, in the terminal's real scrollback **and** in the Ctrl+O transcript.
The split is the crate's usual one and is what makes it cheap: pure `ui`
**reserves rows** (a block is `rows` ordinary `Line`s of `cols` spaces, each
cell carrying a marker in its `underline_color` — so a picture rides every
path a `Vec<Line>` already rides) and the boundary **draws into them**
(`images::store::ImageStore::stamp`, run in the four paint paths —
`write_above_chunk`, `paint_live`, `paint_reflow`, `draw_overlay` — the
`visible_cells` rule, since a path that skips it shows blank rows in that
view alone). The carrier shares [`links`]' 24-bit `underline_color` channel
by **splitting** it rather than sharing it — bit 23 set means an image, and
`LINK_ID_MAX` dropped to `0x7F_FFFF` — so a URL can never decode as a
picture; below the flag it packs `(placement id, row index)`, and the row
index is what lets the stamp find a block's top-left corner. Placements
intern on `(path, cols, rows)`, which is what makes a **resize** correct: a
narrower terminal is a different id, so the boundary re-encodes instead of
re-placing the old size (every resize purge-rebuilds from history anyway,
which is what re-measures the picture — and the purge drops the encoded
protocols, since a kitty placement transmits its pixels once and one that
outlived the `ESC[3J` would place an image the terminal may have dropped).
The key is deliberately **not** the file's bytes, so an encoding remembers
the **file state** it was made from — the `(len, mtime)` the payload sidecar
and the wire attachment already key on — and a hit is a hit only while the
file still has it: the agent turning the cat it just showed black and white
*in place* and reading it again reserves the same placement, which used to
be served the colour cat from the cache while Ctrl+O, encoding the
alternate screen's copy fresh, showed the conversion
(`ImageStore::encode` stats the path per paint — microseconds — a gone file
keeping its picture rather than retrying per frame; `docs/rendering/images.md` *A
file rewritten in place*, `smoke.sh` Phase 107d).
**A screen switch is not the same thing and it is not optional**: kitty (and
Ghostty) keeps a *separate image store per screen buffer* — its own spec says
the alternate screen's images are cleared on the 1049 switch — so a protocol
carried across the hop painted the Ctrl+O transcript with placeholders naming
an image that screen's store had never heard of, failing **silently** (the
lookup returns, `q=2` suppresses replies) as reserved rows with nothing in
them. So an encoding **belongs to a screen** and, once made, keeps: the cache is
keyed `(placement, screen)`, `enter_overlay`/`exit_overlay` call
`enter_screen`, and each screen uploads a given picture **once, ever**. That
the alternate screen's copy survives the switch is verified, not assumed —
kitty's clear filter opens `if (ref->is_virtual_ref) return false;`, the
image behind it is not collected because that virtual ref counts as a ref,
and the spec exempts virtual placements from the very deletion classes the
switch and our `ESC [ 2 J` use (kitty ≥ 0.28, Ghostty ≥ 1.1). It matters
because an upload is not cheap: `ratatui_image` transmits kitty images as raw
RGBA, so a 120×35-cell picture measures **~4.5 MB of base64** — and one
Ctrl+O toggle went 4.53 MB / 4.53 MB / 4.53 MB (open/close/reopen) to
4.53 MB / 1.3 KB / **19.6 KB**. `ALTER_ZERO_IMAGE_RETRANSMIT=1` takes the
conservative path for a terminal that speaks the protocol but not that part
of it; we cannot ask it, since the reply would need a second stdin reader.
Only kitty pays any of this — sixel, iTerm2 and half-blocks keep nothing per
screen and share the primary's entry. `smoke.sh` Phase 107b guards all three
legs off the **raw byte stream** (`pipe-pane`, not the pane text, which cannot
tell the cases apart — a placeholder *is* an ordinary cell).
And a block is **drawn into exactly the reserved cells the frame holds** —
their extent read back off the carriers, never taken from the placement — via
`ratatui_image`'s `SlicedProtocol`/`SlicedImage` at the row offset the first
visible carrier names. Two bugs live in that one sentence. The Ctrl+O pager
opens pinned to the **bottom**, so a picture taller than its body starts
*above* the window and its first visible row is not row 0: rendering only
from a head row drew nothing at all on the most ordinary open there is
(`smoke.sh` Phase 107c — 0 rows before, 10 after). And clamping to the
*buffer* rather than to the reserved run let a tall picture paint over the
pager's own separator and key-hint rows. Slicing is also what gives sixel and
iTerm2 clipping at all: they decline to draw an image larger than its area,
so the sliced form strips sixel bands and cuts iTerm2 into one protocol per
row.
The geometry is `image_budget` then `fit_cells`, both pure: the **Image
width** cap clamped to the terminal less a two-column gutter, then a row cap
that is that width *as a square pixel box* (`⌈max_cols × cell_w / cell_h⌉` —
without it a 600×4000 portrait screenshot spends the whole width budget on
its width and takes four hundred rows to match), then `ratatui_image`'s own
`Resize::Fit` — proportional and **shrink-only**, so a 32×32 icon stays a
handful of cells instead of being blown up blurry to fill 120 columns.
`fit_cells` deliberately *reproduces* the encoder's arithmetic rather than
inventing its own, because a row of disagreement is a blank gap under every
picture; a differential test pins the two together against the real
`Resize::Fit`. The pixel size comes from the `read` tool's own fact line
(`images::read_image_size` — the only record that survives a `/resume`,
since the rollout keeps the cell's text and not the file's header) or, for a
paste, from the header the boundary read when the paste landed — and either
way a picture reserves rows only while its file is there: a `--resume` load
and every purge rebuild (which drops the encoded pictures) first look again
for each picture's file (`tui::view::recheck_pictures` → the pure
`images::recheck_pictures`), and `images::place` reserves nothing for one
marked missing, cleared by any later sighting — the `read` executor records
each picture it reads — since a resumed `/tmp` screenshot gone after a
reboot used to come back as a screenful of blank rows (`docs/rendering/images.md` *A
picture whose file is gone*, `smoke.sh` Phase 107f). Terminal
detection **adds no stdin reader**: `ratatui_image`'s
`Picker::from_query_stdio` spawns a reader thread behind a 2 s timeout and
never joins it, so on a terminal that doesn't answer that thread eats the
user's keystrokes (observed under tmux — a 2 s stall and then every key
swallowed), which is invariant 1, so the cell size comes from `TIOCGWINSZ`
and the protocol from the environment (`images::Detection`) — and where the
environment names none, from the terminal itself, asked **inside the init
cursor query's own read** (`term::query`): the kitty graphics query and
XTVERSION ride ahead of the DSR in one write, bracketed by a title push/pop
because tmux files an unknown APC string as the pane's title, a terminal
answers in order so the cursor report still ends the read, and a kitty `OK`
upgrades the half-block fallback unless the answering terminal names itself
WezTerm or Konsole (no unicode placeholders; the variables saying so are only
the fallback, since herdr keeps them in panes its own libghostty answers for).
That is what draws real pictures in a **herdr** pane, whose environment says
`xterm-256color`/`TERM_PROGRAM=herdr` and nothing else. The graphics
question is never asked under a multiplexer (`TMUX`/`STY`/`ZELLIJ`), on a
`linux`/`dumb` console, or with the protocol pinned — the name alone may still
be, for the links (`links::wants_terminal_name`, settled in advance by
`ALTER_ZERO_LINK_TARGETS`); falling to half-blocks;
`ALTER_ZERO_IMAGE_PROTOCOL`/`ALTER_ZERO_IMAGE_CELL_SIZE` override both and
`ALTER_ZERO_IMAGES` gates it (`smoke.sh` Phase 107e plays the answering
terminal on a pty, since tmux can answer none of it). The encoded pictures are bounded in **bytes**
(a kitty placement is the whole picture as base64 RGBA), estimated from the
placement's own geometry, since this process idles in a terminal all day
(`docs/performance/memory.md`) — and a PNG is **decoded at its fitted size**:
`images::fitted` streams the file's rows through an area-average shrink into
the reserved block (or the model's 2000-pixel cap), so the decode peak is the
block's ~3 MB rather than the file's 8–33 MB, the whole-picture decode having
been the residue three pasted screenshots left behind as a 103 MB process;
anything else decodes whole — refused past `WHOLE_DECODE_MAX_PIXELS` — and
`thumbnail_exact`s into the box with no `f32` pass. The model payload rides
the same fit and is **cached on disk per session** (`{session}/images/`,
`images::payload` — keyed on path, size, mtime and cap; `cached_downscale`
serves a re-sent attachment without opening the original), **and encoded
once per session** (`images::attachment` — the base64 `data:` URL streamed
from the sidecar or the file into the one string the session keeps, handed
to every later request by reference as `AttachmentUrl`, bounded at
`ATTACHMENT_CACHE_MAX_BYTES`, swept at each turn start to the pictures the
context still carries; the request is then serialized **from the
messages by reference, straight into the upload** on every wire —
`openai::ChatRequest`, and the Messages/Responses/`/api/chat` translations'
typed borrowed requests, each a `llm::body::BodySource` written by a
serializer thread into a bounded pipe of 64 KB chunks that the transport
pumps (`streamed_request`, the `Content-Length` from a counting pass), never
as a `Value` tree of the conversation and never as a whole-body buffer, the
cache breakpoints marking a shallow typed copy —
because every turn used to re-read the paste, re-encode it, copy it into a
tree and grow the body by doubling, five picture-sized blocks a round that
glibc's arenas kept, +14 MB whenever a turn landed on a new one, and even
one exactly-sized body per round still left a body's worth per arena: the
reported RAM-grows-per-message bug, `docs/performance/memory.md`), and
`tests/image_paste_memory.rs` gates all three stages' resident growth while
`tests/image_turn_memory.rs` gates the turns after the paste. Three `/settings` rows: **Show images** and **Image
width** (60/80/120, a *cap*) republish the policy and purge-rebuild so
committed pictures change at once, while **Auto-resize images** is a
different kind of thing entirely — the *payload*, not the screen: a
12-megapixel photo is megabytes of base64 a provider refuses or bills in
full and a model reads no better than the same picture at 2000 pixels, so
the two paths that upload pixels downscale first (a JPEG stays a JPEG, since
a photo as PNG *grows*), leaving the file — and so the picture on screen —
untouched, which is why an auto-resized read's fact line leads with the
file's own dimensions and names the sent ones after; `smoke.sh` Phase 107);
the **Esc-Esc backtrack** (edit a
previous user message: prime → transcript preview → rewind + prefill) in
`docs/input/backtrack.md`; the **`/resume` session picker** (every conversation
recorded to a rollout JSONL file, listed in a full-screen picker whose Enter
loads it back and appends the turns that follow to the same file — and its
**CLI twins**: `--continue` reopens the newest session recorded in this cwd,
`--resume {id}` one by id (bare `--resume` boots into the picker), the flags
resolved to a rollout path in `main()` *after* the detached-exec hook and
*before* the terminal boots (fail-fast on stderr, the pure parse in `cli`,
the id lookup via `session::rollout_file_id`/`latest_for_cwd`) — plus the
**`[PROMPT]` shortcut**: one quoted positional (`alter-zero "fix the failing
test"`, `alter-zero --resume {id} "and now the docs"`, `-c "…"`) submitted
as the first turn of whichever session those open, through
`Session::submit_startup_prompt` — the Enter path minus the composer, so it
records into ↑ recall and `start_turn`s like a typed message; strict (a
second positional is a usage error carrying a quote hint, never a join that
would read a stray `-c` as `--continue`; a blank prompt and a prompt behind
the bare picker are refused; `--` ends the flags; `--resume` still takes the
next token as its id greedily, Claude Code's rule) — and the **`--help`
page**: `Alter Zero` (`APP_NAME`) on the first line in the app's bold-cyan
heading style over a one-line description, then clap's shape — an inline
`Usage:` with continuation lines, `Commands:` / `Arguments:` / `Options:`
rows aligned on one page-wide column, literals bold, placeholders bare —
from one `cli::help(page, style)` renderer that `mcp --help` shares
(`HelpPage::Mcp`), `HelpStyle::Plain` on a pipe, under `NO_COLOR` or
`TERM=dumb` (`cli::colour_enabled`, ANDed with `IsTerminal` at the boundary),
and a grammar error the clap-shaped `error: {message}` + `Usage:` block +
`For more information, try '--help'.` (`cli::usage_error`, stderr, exit 2)
instead of the old whole-page dump — and the **system prompt flags**
(`--system-prompt <TEXT>`/`--system-prompt-file <PATH>` replacing the
built-in persona for one run, the flag form of `ALTER_ZERO_SYSTEM_PROMPT`
and outranking it, `--append-system-prompt <TEXT>`/`--append-system-prompt-file
<PATH>` adding text after whichever persona the run has, all four in the TUI
and with `-p`, never saved: the text lands in the persona block ahead of
`## Environment` (`llm::backend::compose_persona`, composed once in
`tui::config::system_prompt`), so a replaced persona keeps the environment,
scratchpad and headless blocks; a `-file` flag is read in `tui::startup`'s
`prepare` after `-C`, bounded at `cli::SYSTEM_PROMPT_FILE_MAX_BYTES` (1 MiB),
an unreadable, oversized, non-UTF-8 or blank file failing with exit 1 before
the terminal boots; a subagent type with a body keeps its own persona and
never sees them, the auto mode classifier's prompt is never touched; and the
help page gained clap's long-cell rule for them, a cell wider than
`HELP_CELL_MAX` (28) starting its description on the next line rather than
widening the page's one column; `docs/context/system-prompt.md`) — the loaded
transcript committed under the banner through `insert_before` — never a
startup Purge, the user's terminal scrollback survives — and a quit that
recorded anything printing `Resume this session with: {bin} --resume {id}`
after `term.restore()`, `docs/cli/cli.md` — and the **`mcp` subcommand family**,
`docs/cli/mcp-cli.md`: `alter-zero mcp add {name} --url {url}` / `mcp add {name}
[--] {command} [args…]` (plus `add-json`/`remove`/`get`/`list`) edits the
*user* MCP config file at that same pre-TUI boundary — codex's explicit
url-or-command grammar with Claude Code's `--transport sse`/`--header`/
duplicate-error ergonomics on top, a bare `--url` writing the type-less
http→sse-fallback shape, the pure grammar in `cli::parse_mcp` → `McpCli`,
the RMW writers `mcp::record_server`/`remove_server` (order-preserving
`shift_remove`, unparseable files refused never clobbered), the file I/O in
`tui::mcp_cli` — and the `/mcp` sign-in's **client form**, `docs/extensions/mcp.md`
*The client form*: a sign-in with no OAuth client to present (the
authorization server registers none — Google's — or refused the
registration, or turned the user's own client away) ends **asking**
(`oauth::AuthError::NeedsClient` → `McpEvent::AuthNeedsClient`), and the
auth page becomes a form (`app::McpClientForm`): the redirect URI to
register, the callback port it follows, the client ID and a masked secret
(`SecretValue`); what is entered is kept in the token store's `clients`
section, bound to its issuer and never written to a config file
(`oauth::StoredClient`), signs in on exactly its own port
(`DEFAULT_CALLBACK_PORT`), and is changed or forgotten from the server's
page; an entered client outranks the entry's own `oauth.clientId`, the
form the server's page opens waits on a lookup of the authorization server
(`McpManager::look_up_client`), and a login goes with the client it was
made as (`oauth::keep_entered_client`); a sign-in that fails stays on its
page with the whole reason (`McpAuthView::failed`); `smoke.sh` Phases 163
and 164) in
`docs/sessions/resume.md`; the **rollout records** an analysis reads (codex's
`token_usage_record` and command record, sized down: every `tool` line keeps
the call's `exit_code`, `duration_ms` and, on a failure, its `error_kind` —
the `stream::ToolRun` each resolving event carries, `run_agent` timing the
executor and naming refusals, `App::fail_live_queue` stamping an Esc's or a
backend error's calls — and every model request leaves a `usage` sidecar
line with the provider's counts, `agent` on a subagent's and `compact` on a
compaction's, placed where it finished by `session::history_lines`, kept
through a rewrite by `session::retain_usage` (a subagent's even past the
cut, since it was billed) and adopted back on a resume by
`session::parse_usage`) in `docs/sessions/rollout-records.md`; the **filesystem checkpoints** (every turn snapshots the whole
cwd into an *isolated* git store — never the user's real `.git` — keyed to the
conversation length, so the Esc-Esc backtrack **and** `/resume` **reset the
code**, not just the transcript: rewinding restores the working directory to the
`checkpoint::restore_target` at that point, backing up the current tree first;
the pure mapping/format is `checkpoint` + `session::parse_checkpoints`, the git
I/O is `checkpoint::CheckpointStore`, turn-end snapshots ride
`dispatch_after_turn`, and restores hang off the `ResumeSession` /
`ConfirmBacktrack` arms; gated by the per-directory `/settings` **Checkpoints**
knob — **off until a directory turns it on**, `ALTER_ZERO_CHECKPOINTS` seeding
it for a run (`docs/config/per-directory-state.md`) — **and by the cwd
being worth snapshotting at all** — because the session-start snapshot's
whole-cwd `git add -A` runs *before the first frame paints*, in raw mode where
Ctrl+C is an unread key event, and hashing is O(bytes): a 235 MB cwd measured
**9.7 s** to first frame and a 260 MB store. Two guards decide, both pure with
the paths injected at the boundary. The **categorical**
`checkpoint::cwd_scope` refuses a filesystem root, the home dir or an ancestor
of it (the original "hangs in `~`" bug), **alter-zero's own state dir and
everything under it** (it holds the rollouts, the input history and every
project's store, so a restore's `git clean -fd` there deletes other sessions'
records), every `SYSTEM_TREES` entry **and its subtree** (`/proc`, `/sys`,
`/dev`, `/run` — not ordinary filesystems at all, and `/dev/shm` holds other
*live* processes' files), and each `SYSTEM_ROOTS` (`/usr`, `/etc`, `/root`, …)
and `SHARED_PARENTS` (plus `$TMPDIR`) entry **itself only** — so `/tmp` is
refused as every program's scratch space while `/tmp/my-project`,
`/usr/local/src/thing` and `/etc/nginx` checkpoint exactly as before, which is
also what the smoke suite's `mktemp -d` work dirs rely on. The *other*
direction of the self-inclusion bug — a store root **inside** the cwd — is
not a refusal but a fix: `checkpoint::store_exclude_line` appends an anchored,
metacharacter-escaped `info/exclude` line so the store never re-stages its own
objects (without it the tracked set compounds 59→130→269→528 over four turns,
41 MB→165 MB — the reported 2 GB `.alter-zero`; `CHECKPOINT_EXCLUDES` can't
cover it, being *name* patterns against a root the user chooses), which also
means an `ALTER_ZERO_CHECKPOINTS_DIR` pointed into a project costs that
project nothing. The **general**
`checkpoint::SnapshotBudget` then catches the huge directory no denylist can
name: `CheckpointStore::probe` asks `git ls-files --others --exclude-standard`
for precisely the paths `git add -A` would stage — honouring `.gitignore`, so
a repo whose bulk is ignored is never falsely refused (a walk of our own would
refuse a Next.js `.next/` or a gitignored `dist/` for weight git never carries)
— sums their `stat` sizes, and bails the moment a cap trips (26 ms against the
20 s it predicts, because git walks and stats but never reads content; a warm
store reports only what is new, which is exactly what it will hash, so a
project that grew past the cap over months keeps checkpointing). Past the
default 20 000 files / 256 MiB — a claim about what a project *is*, not a time,
since hashing throughput varies ~20× across disks; overridable via
`ALTER_ZERO_CHECKPOINT_MAX_FILES`/`_MAX_BYTES`, `0` = no limit — the store is
retired with `disable()` (capability, not just the flag, so `/settings` reports
the row unavailable). Running out of *time* is its own verdict
(`ProbeOutcome::OutOfTime` → `TooSlow`), never folded into "too big": a probe
that timed out learned nothing about the size. Every refusal raises a one-row `Checkpoints off —
{reason}` toast, suppressed only when the user had already turned checkpoints
off: going quiet is what made "alter-zero takes seconds to boot in `/tmp`" and
"checkpoints do nothing here" read as two unrelated bugs — and a session-start
snapshot that *does* run announces itself the same way: the probe's bound
`SnapshotCost` becomes the pure `checkpoint::snapshot_notice` row
(`Snapshotting 326 files (7.9 MB) for checkpoints…`), committed above the
banner via `ui::startup_notice_lines` with one forced frame before the
O(bytes) `git add -A` blocks, quiet on a warm relaunch since a store with
nothing new probes as zero) in
`docs/sessions/checkpoint.md`; the **parallel tool-call batch** (the model's several tool
calls in one round announced up front so the running one shows live while the
not-yet-run ones show `⎿ Waiting…`, executed sequentially) in
`docs/tools/parallel-tools.md`; the **collapsed tool groups** (Claude Code's
non-verbose tool view, the default unless `/settings` **Verbose output** is
on: a run of `Read` calls and `bash` commands that only read —
`read_only::read_kind`'s listings, searches and reads, never an image read —
every other `bash` command as a **shell command** (`Running 1 shell
command…`, settling as `Ran 1 shell command`, a failed one counted once —
by its session where it ran in one — as a dim `· 1 errored`, and a
read's exit never, even one a later step sees, its session traced back
through the conversation by `app::read_session`), the
**session steps** working what one left running (`bashsend`, `bashwait`,
`bashkill`, `bashlist`: `typed into`, `waited on`, `stopped` each session
once, `listed the running sessions` with its row what it found), and while
the row shows a command the model described its own `description` as the
live headline in place of the clauses (`● Run the setup wizard…`, an answer
or a wait on that command's session borrowing it — never a stop,
`App::group_headline`), a long command held on the row to the cell header's
cut (two lines, 160 columns, two rows, then `…` — `ui::tool::header_cut`), the
row's tail saying how a call
ended — `(waiting for input)`, `(exit 101)` — and a background launch,
Ctrl+B or a refusal keeping its cell (`ToolRun::error_kind` deciding what
ran; `docs/tools/tool-groups.md` *Shell commands*, *Session steps*, `smoke.sh`
Phase 177) —
and the `write`/`edit` calls that succeeded in a session's **scratchpad**,
their own leading clause `Making 1 scratchpad edit +55…` with the edits'
`+A -D` dim beside it, a scratchpad `write` still being generated
counted as it streams and its path wrapped under the corner rather than cut
(`PathDisplay::in_scratchpad` — this session's directory or any session's by
its layout, so a `/resume` repaints the same line; `docs/tools/tool-groups.md`
*Scratchpad edits*) — and every **MCP call** that ran, a clause of its own
after the session steps naming the servers it reached and how many calls
past one (`Calling Deepwiki 2 times…`, `Called Deepwiki, Context7 3 times`,
`mcp::servers_label`), its row the call as its permission prompt names it
(`Deepwiki - ask_question(repoName: "…")`, the command row's cut) with a
clock past two seconds and `(errored)` for a call that ran and failed,
counted `· 1 errored` after its own clause — the `Calling`/`Called` cells,
the all-MCP batch cell (`mcp_batch_lines`, `None` outside it) and the
parallel run's hold (`ui::tool::mcp_run`, `held_run_len`) left to Verbose
output, which `tool_commit_lines`, `resolved_tools_commit_lines`,
`held_run_len` and `committed_history` now take, and a prompt's context
showing the group over one cell for the MCP calls still waiting
(`ui::tool::mcp_queue_lines`) (`docs/tools/tool-groups.md` *MCP calls*,
`smoke.sh` Phase 178) —
is one cell, the live `● Searching for 1 pattern, reading 2 files…` over a
`⎿` hint naming the calls **one at a time in the order they ran** — a
queue, not the reference's throttle, which drops the values a fast parallel
batch produces during its hold and so jumps to the last: each value held
`app::GROUP_HINT_HOLD` (the reference's 700 ms) and none skipped,
`App::advance_group_hint` stepping it on the boundary's frame clock, a
closed group resetting it (`docs/tools/tool-groups.md` *The hint row*) — its
bullet blinking for as long as the group is open, between calls too, then one dim bullet-less `Searched for 1
pattern, read 2 files (ctrl+o to expand)` line once something that is not
part of it arrives — reply text, a call of another kind, an error, the turn's
end;
the grouping is a property of the history (`app::group_run`, the parallel MCP
run's pattern), the open group held by the commit path from
`App::tool_group`'s index on (`App::place_resolved_tool`, the boundary's
`close_tool_group` at every close point, `ui::committed_history` leaving it
out of rebuilds), every thought it held shown only in Ctrl+O — no block
while it streams, no `Thought for` line once it settles; Ctrl+O always
verbose, an agent session view per call; the
dummy's `explore`, `scratchpad` and `shell` scenarios and `smoke.sh` Phases
146, 147, 177 and 178, every other phase exporting `ALTER_ZERO_VERBOSE=1`) in
`docs/tools/tool-groups.md`; the
**live-streaming `bash` tool** (a running command
tails its output — a four-row window ending at the lowest row **still
moving** (`app::LiveTail`: each live row stamped with the command clock
when its text last changed, a row active within `LIVE_ACTIVE_SPAN` (2 s)
of the newest change, so pacman's finished bars below the ones still
downloading never take the window from them, the window filling downward
rather than shrinking when fewer rows sit above that row, while every
command whose newest output is at its end gets the plain tail — `docs/tools/tool-streaming.md`
*The window follows what is still moving*), long lines word-wrapped to the
width with spaces preserved, + a `+N lines (22s · wait 1m 50s)` footer
counting every hidden row, below the window as well as above, whose `22s`
is the **command's own** runtime — `App::command_elapsed`, the boundary's
per-command clock started at the call's `ToolStart`, the masked
`background_hint_elapsed` being the Ctrl+B hint's gate over the same value —
and whose `wait` is how long the call waits before it hands the command back
running, the model's own `wait` (seconds; the old `timeout` in ms still
read) off the recorded `ToolCall::arguments` (`llm::tools::bash_wait_ms`,
the executor's default-and-clamp rule — a companion call's own via
`session_wait_ms` — humanized whole by `app::format_timeout` — `2m`, never
`2m 0s`); the clock clause is **always** on the live cell — a bare
`(10s · wait 10m)` row under output that fits the window, and
`⎿ Running… (10s · wait 2m)` on
the corner row of a command that has printed nothing, which used to sit on
a bare `⎿ Running…` for as long as it took —
never the turn's elapsed the status line counts (a call started a minute
into a turn used to open on `(60s)`), the agent session view counting its
own from the per-agent `AgentRun::command_elapsed` the same way — via a
`StreamEvent::ToolOutput` channel, collapsing to the head peek `… +N lines
(ctrl+o to expand)` when it finishes, Claude-Code style) in
`docs/tools/tool-streaming.md`; the **bounded peek** (`docs/rendering/long-lines.md`: a peek
budgeted in *source lines* let ONE pathological line — a minified bundle, a
2 KB `curl` JSON body — spend the whole cell on itself, twelve rows of wrapped
noise under a hint claiming `+1 lines` was hidden, and then let FOUR wrapping
lines do the same thing legally, each inside its own per-line budget: a
`curl | grep` of a web page cost ten rows where the same four lines cost four
when they happened to be short. The **block** is budgeted in display rows now
— it **folds** Claude Code's way, `TOOL_FOLD_ROWS` (3) rows over the `… +N
lines` hint, an output of exactly four rows shown whole since a hint hiding
one row costs the row it hides — so a `bash` cell is at most four rows
whatever shape its output has, hint included, and the running tail's
`TOOL_PEEK_ROWS` (4) window is the same ceiling, so the cell never *grows*
when it settles. The fold is what bounds a blob: it shows three rows of it
as they are and the hint under them says the rest follows (Claude Code's
look — no `…` on the row); and the numbered file cell's peek is ten rows
at most: it starts lines while it has `FILE_PEEK_LINES` (10) rows left and
shows each whole when the rows left hold it — the three-row cut it once kept
per line, closed by a `…`, hid the end of a Markdown paragraph or a long
string in the one cell the user reads (§7 of the doc) — and cuts the one
line that needs more on the tenth row, closed by a `…`
(`FILE_PEEK_CUT_MARKER`), since showing every started line whole let one
minified line paint a screenful of scrollback (§8), the hint counting the
lines the peek never started (a count-less `… (ctrl+o to expand)` when the
cut line is the last), while a streaming `write`'s tail is the newest ten
rows, never a cut line. The `… +N lines`
hint counts the **display rows** the expansion adds rather than source lines
(the numbered file cells keep counting *file* lines: the rule is "count in
the unit the expansion shows", and their gutter numbers them). And what the
settled cell shows is the output's **display lines** (`ui::exec_display_lines`,
shared with Ctrl+O so the hint counts exactly what the expansion adds): the
`Exit code` frame stripped, **a line that is a JSON document reshaped with
two-space indentation** — Claude Code's tool result does the same, which is
why its `curl` of an API reads `{` / `"batchcomplete": "",` where a compact
line read as a wall of braces; only a line that round-trips is reshaped, and
an output past `TOOL_JSON_PRETTY_MAX_BYTES` is left alone whole — and
trailing blank lines dropped (an all-blank output reads `(no output)`); the
running tail shows the output as printed. The counting is exact and
allocation-free — `ui::wrap`'s `WrapMode` pairs each wrapper with its own row
counter and clip over one range-emitting scan, so a hint can never count rows
a different wrapper would have produced and the running tail's footer can
measure the whole retained buffer every animation frame. And what the block is
a peek *of* is the output's **first block**, not its first four lines
(`BlankPolicy::FirstBlock`): a blank line costs a full row of a four-row cell
and says nothing, so leading blanks are skipped and the first blank after them
closes the peek — a `\n`-led output stops spending a quarter of the budget on
nothing, and a `git status`-shaped one stops painting a gap and then a fragment
of the *next* section as though the two were adjacent. The hidden-row count
stays exact (a skipped blank is a row Ctrl+O paints, so it is counted like any
other — dropping them from the tally would re-open the `+1 lines` lie in a
politer dress), an all-blank output is left exactly as it was (no first block
to prefer, and an empty window would strand the hint with no `⎿` corner), and
only the backend `bash` cell takes the rule — the `!` shell command, one
cell shape by design, **no longer folds at all** (`docs/input/shell-command.md`:
its whole output shows inline, the `…` cap marker closing a cut one), so it
takes no policy — while a diff body's spacing (content)
and an ask cell's `· Q → A` rows keep `BlankPolicy::Keep` and render
byte-identically; the running *tail* keeps its blanks too, being what the
command just printed); and the **session scratchpad** (Claude-Code's
temp directory, `docs/tools/scratchpad.md`: one per-user, per-session temp root —
`{tmp}/alter-zero-{uid}/{session}/` — holding the agent's `scratchpad/`
beside the background shells' `tasks/` (the pure `scratchpad` module's
`session_root`/`scratchpad_dir`/`tasks_dir`, the temp dir + uid + session id
injected at the boundary, the session id **minted once** now and shared with
the lifecycle hooks' payloads, which used to carry a *different* nanos-derived
id than the tree they name). The directory is created before the prompt is
assembled, and `prompts/scratchpad.md` becomes the system prompt's **third**
block — persona → environment → scratchpad, composed by the pure
`augment_with_scratchpad`, omitted whole when there is no directory to name
(pointing the model at a path that does not exist, and refusing its writes
there in the same breath, is worse than saying nothing) — telling the model
every temporary file goes there instead of `/tmp`. And because the block says
those writes need no approval, they don't: `approve_call` consults
`PermissionGate::scratchpad_covers` **beside the standing allowlist** (before
the `PermissionRequest` hook, the classifier and the prompt — it answers the
same question), narrowly — `write`/`edit` only (a `bash` command naming a
scratchpad path still asks; what it goes on to touch is its own business), the
containment strictly lexical (`scratchpad::contains` — both paths absolute, a
`..` anywhere refusing outright rather than resolving, the match component-wise
so `{root}-elsewhere` is outside), and a `PreToolUse` forced ask still asking —
and **visibly**, resolving as `Approval::AllowNoted` with the classifier
note's sibling `SCRATCHPAD_ALLOWED_NOTE` (`⎿ Allowed in the session
scratchpad`); gated by `ALTER_ZERO_SCRATCHPAD`, relocated by
`ALTER_ZERO_SCRATCHPAD_DIR`) in `docs/tools/scratchpad.md`; and the **background
shells** (a `bash` call's `wait: 0` — or a trailing `&`, or the old
`run_in_background` — resolves at once with the session id and the
interim-output path, and a call whose `wait` passes hands its command here
still running rather than killing it, `docs/tools/bash-tools.md`; the output
path — `{session}/tasks/{id}.output` — while a `BackgroundRegistry` process streams on its own channel; **Ctrl+B** moves a
running model-`bash`/`!` command to the background mid-run (the live cell hints
it with a dim `(ctrl+b to run in background)` row that waits a few seconds —
`ui::TOOL_BACKGROUND_HINT_DELAY`, gated on the command's own boundary-injected
`App::background_hint_elapsed` — so a fast command never flashes it, Claude-Code-style;
Ctrl+B itself works the whole time; a `bashwait`/`bashsend` cell's row reads
`(ctrl+b to stop waiting)` instead, its session already running there, and a
`bashkill`'s none — `ui::tool::ctrl_b_hint`); the cell resolves `⎿ Running in the
background (↓ to manage)`, the footer
counts `· N shells` — and that count is the band's **entry point**: **↓ from an
empty composer lights the indicator on cyan** (`App::background_focus`, the
rest of the footer untouched; Esc/↑/Ctrl+C dismiss it, any other key clears it
and acts) and **Enter opens the inline manager band**
(list → per-shell details with a live-tailing output box → `x` stops) — a band
that both opens *and* closes with the shells: the indicator needs a running one
to light, and the **last** shell exiting (or being `x`-stopped) closes the band
outright rather than leaving an empty page whose every key has nothing to act
on (`App::bg_exited`), and a
completion is **immediate feedback**: its model-facing note posts onto the
registry's notice board the moment it exits (the in-flight agent takes the
board before each round, so a shell the model just `kill`ed is known to it
within the same turn, right after the killing call's tool result) and the
green/red `● Background command "…" completed` notice cell commits **where the
model read it** — the agent announces each note it takes off the numbered
board (`StreamEvent::NoticeDelivered { seq }`, `Steered`'s twin) and the loop
records the held cell there, else at the turn end; never at a tool boundary,
which put a note that landed while the model was writing a call *in front of*
that call, so the transcript and every later context claimed the model had
read it and ignored it (`docs/tools/background.md` *Where a notice lands*) — while a
model-launched note **no agent read** auto-starts a follow-up turn that tells
the model the result when nothing else is queued (an agent that already heard
it mid-turn owes no follow-up), `Done for Ns · N shells still running` on the
summary; and a companion call naming a session that **ended while the model
was writing it** reports the exit itself — output since its last look, `Exit
code: N`, a model-only `Nothing was typed` note — claiming the note so it is
not owed twice, where it used to answer that the final output "was already
reported" before the model had read it (`BackgroundRegistry::claim_exit`, a
look likewise taking back a session's unread waiting note, and a subagent's
shell — whose note goes to the agent's own queue — claimed from that queue by
the agent's own call, `AgentRegistry::route_shell_note`/`claim_routed_exit`;
only a note's own reader takes it back — the lead its board's, a subagent its
queue's — and a call with nothing to claim is told how the session ended and
whose it is, off the registry's newest endings (`background::EndedSession`),
`docs/tools/bash-tools.md` *One notice per exit*) in `docs/tools/background.md`; and the **`Agent` tool** (Claude-Code-style subagents,
`docs/agents/agent-tool.md`: the model launches autonomous side-agents —
`description`/`prompt`/`subagent_type`/`run_in_background` (default true) —
each running its own `run_agent` tool loop over a fresh context on its own
thread, the **type** coming from an `agents/*.md` **definition** on disk
(`docs/agents/subagents.md`: Claude Code's agent files — YAML frontmatter naming and
describing the type, optionally pinning a `model:` (`inherit` by default) and
a `tools:` allowlist (omit for all; `Bash, Read, Skill, mcp__deepwiki__*` —
capitalized built-ins, MCP wire names, a trailing `*` globbing a server), over
an optional body that **replaces the persona** for that type while the
environment/scratchpad blocks and the subagent note stay; the built-in
`general-purpose`/`explore` are seeded into `~/.alter-zero/agents/` on first
run from the copies embedded out of `prompts/agents/` — editable files, never
clobbered once edited and kept current until then (`docs/extensions/builtin-updates.md`),
and the last-resort fallback (`AgentDefinition::is_builtin`, a
`path` of `None`) since the schema's default type must always resolve —
discovered from the `.alter-zero/agents` of every directory from the cwd up
to the project root, nearest first (the skill roots' walk,
`project_doc::doc_chain`), then `{config_home}/agents` (**no
`.claude/agents`** and no `.agents/agents`: a `SKILL.md` is inert markdown,
an agent file names a model and a tool reach), **re-walked at every
turn start** beside the skills so a type the agent just wrote is launchable
now, an unknown `subagent_type` resolving as a recoverable error listing the
real ones, and the whole roster riding the context as the **second section of
the same `<system-reminder>` the skills listing opens** — `- {name}:
{description} (Tools: …)`, sharing **one** 1%-of-window budget with the skills
half (spent skills-first, `subagents::agent_budget`: one fragment, one budget,
where a listing of its own would have put 2% in front of every turn), gated on
the `agent` tool actually being on the wire so the offline dummy's context is
unchanged;
`ALTER_ZERO_AGENTS_DIR` relocates the roots; the allowlist guards the
**executor** too, since a model can name a tool it was never offered, and it
also decides the **briefing** — a launched agent opens on the skills
`<system-reminder>` *ahead of* its task (standing session information, not an
answer to it), assembled once where the launch is built so a chat continuation
never re-pushes it, and surfaced by `ReplySource::agent_system_reminder` so
the agent session view's Ctrl+D leads with the same block the agent read),
reporting on a dedicated `agents::AgentEvent` channel (a seventh
`select!` source — agents outlive turns); a foreground group shows the live
blinking-grey `● Running {n} agents…` tree (per-agent description · tool uses · tokens
· a **sticky** `{Name}: {detail}` activity — one grammar for every call
(`agents::activity_line`): a bash call's own `description`, held between
calls, else `{Name}: {args}` (`Write: game.py` — never the header's
parenthesised `{Name}({args})`), an MCP call as the capitalized
`{Server}: {tool}` (`Deepwiki: ask_question`), and — while the agent
talks — `Agent: {its newest paragraph}`, which holds until the next call
starts (`AgentRun::last_update`, `docs/agents/agent-progress.md`) —
Ctrl+B moves the group to the background; a **lone** agent renders
`● Agent({description})` over that same one activity row instead, and **every**
such row — tree and lone cell alike — is one **dim, clipped** line
(`ui::agent`'s `agent_activity_row`/`clip_cols`), never the white multi-row
tool header a running call used to wrap open here)
committing as
`● {n} agents finished (ctrl+o to expand)` with `⎿ Done`/`⎿ Interrupted` rows
(a lone agent as `● Agent({description})` + `⎿ Done ({n} tool uses · {tokens}
tokens · {s}s)`),
a background launch resolves at once as `● {n} background agents launched
(↓ to manage)` with each completion posting its model-facing note on the
shared notice board (the in-flight turn hears it mid-round, an idle
completion auto-starts the follow-up turn — the background-shell pattern) and
its green/red `● Agent "…" finished · Ns` cell settling where the lead read it,
the same way; the footer gains a persistent roster — `● main` over
`◯ {type}  {description} {elapsed} · ↓ {tokens} tokens` rows — that ↓ steps
into **after** the shell indicator (`❯` selection, Enter views, hint lines in
the footer slot; **`x` stops, then `x` clears** — the stop interrupts the
agent (its open and queued permission prompts withdrawn with it,
`App::withdraw_agent_permissions`, the lead's `agentkill` likewise, since
an answer would reach nobody) and leaves its row in place wearing a red `◯` for the long
`AGENT_STOPPED_LINGER` (30s, `AgentRun::linger` — a row that vanished under
the keypress left no evidence of what was stopped) while the hint swaps to
`x to clear`, and that second `x` takes it off at once; a naturally finished
agent lingers green for the same 30s `AGENT_LINGER` window — a row swept in
seconds vanished before it could be read — and answers the same clear;
and the `❯` **resumes where it left off** — `App::agent_selection_memory`
holds the last picked agent's *id*, so ↓ comes back to that row instead of
restarting at `● main`, with entering a session view counting as the pick and
a walk back onto `main` the way to forget one); Enter on an agent opens its **inline session
view** — a purge-rebuild showing the agent's own transcript under the banner,
the composer's top rule labelled with its description **embedded in the
rule** (`── {description} ─`, the rule resuming for one border cell after
the text), **lit as a chip** in the theme's accent under its on-accent ink
(`agent_view_label_bg`/`agent_view_label_fg` — the ↓-focused footer chip's
dress, so the row that says which conversation the composer feeds reads at
a glance rather than as dim text in a dim rule) and **budgeted to half of
it** (a `description` is whatever the
model wrote, and a right-aligned title too long to fit is trimmed from the
**left**, so an unbudgeted paragraph ate the rule whole and left a sentence
fragment with a border glyph stuck on its end; `ui::agent`'s
`agent_view_rule_label` clips it from the **end** with `TOOL_HEADER_ELLIPSIS`
instead, keeping the head that says what the agent is, and drops the label
outright once the rule cannot hold the mark plus one real character beside
it), its **commits keyed on what the fold recorded** — the transcript's
new `Tool`/`Summary` item, through the same builders a rebuild uses
(`Session::commit_agent_tail`; keying on the *event* is what dropped a
subagent's `write`/`edit` cells when the file tools moved onto
`ToolAnswered`, so they showed only after a resize) — and **streaming there
exactly as the main view streams**: the strip
previews the *same* `agent_render` frontier its commits leave behind — the
whole forming table, the whole withheld code line, a running `bash` cell
tailing its output through the shared `ui::live::live_call_lines` — over the
agent's own live `● Thinking…` block, which settles onto its transcript as a
`Thought for Ns · N tokens` cell like the main session's (the phase's elapsed
boundary-injected from `Session::agent_thinking_clocks`, the same `/settings`
**Hide thinking** gate); previewing one batch-rendered row instead, while the
commits withheld the block whole, was the reported "streaming disappears in
the subagent TUI" bug, and `/copy` there copied the *lead's* last answer
rather than the agent's — both `docs/agents/agent-view-streaming.md`. Typing **chats with
the agent** (queued into its running loop at the next round boundary via the
registry's pending-input seam, or a continuation run over its stored message
list when idle) while the composer keeps its full functionality — the `/`
palette, `?` band, Ctrl+R, the `@` picker, **Ctrl+O showing the agent's own
transcript** and **Ctrl+D its derived context** (`!` shell mode stays
literal chat text), **and the footer's model and gauge segments describing
that agent** — its own context size (`AgentRun::context_used`, the last
usage frame's `input` plus the estimate of what joined after it, the
transcript estimate when a settle saw no frame) against the window of the
model it runs on, the pinned model named
when its definition pins one (`App::context_gauge`,
`docs/agents/agent-context-gauge.md`) — and the agent's turns **end like the main session's**:
each settle records the dim `Done for 59s · 6.1k tokens (2.8k cached)`
summary on the agent's own transcript (the turn's billed usage, a chat
continuation resetting the receipt while the roster tally stays cumulative;
a failed/interrupted run records none) — Esc returning to the purge-rebuilt
main view (main
commits are suppressed while the view is up, invariant-4 style); the Ctrl+O
transcript expands each agent as `● Agent({description})` with `⎿ Prompt:`,
the nested tool headers, `⎿ Response:`, and `⎿ Done ({n} tool uses ·
{tokens} tokens · {s}s)`; the parent's calls replay as native `agent`
tool_calls + results (`context.rs`), the records round-trip (`session.rs`),
and subagents never get the `agent` tool — no nesting); and the **agent tools**
(`docs/agents/agent-tools.md` — `agent`'s four companions, the bash family one level
up, the lead's alone: every launch, foreground result and completion notice
names the agent's **id**, and `agentsend {agent_id, message}` queues into a
running agent's next round or **resumes a settled one's stored
conversation** (`AgentRegistry::resume` → `AgentEvent::Resumed`, the roster
reviving the row — or its retired entry, transcript and all — before the
continuation's first round announces the message as `Steered`; a user-`x`
stop is final, the lead's own `agentkill` resumable), `agentoutput
{agent_id, wait?}` reports `{State} (agent {id} · {task} · {runtime} · {n}
tool uses)` over one `Name(args)` line per call — lifetime numbers, each
run of text the agent wrote before more work an `Agent: …` progress update
where it said it (whole, up to `AGENT_REPORT_UPDATE_CHARS`; recorded by the
forwarder's `agents::RunRecorder`, streamed one line each into a waiting
cell with the read-message marks, a poll copying only what is past its
`agents::ProgressCursor` — `docs/agents/agent-progress.md`), each
read message marked `— message received —` (placed where its stream
announces it, `AgentRegistry::announce_read`, on the forwarder's thread
beside the calls, so a loop running ahead cannot place it early; a message
the *user* typed into its session view quoted instead, and named as the
user's in the lead's notice and foreground result — and one that starts a
**settled** agent again announced to the lead at once, a cyan `was resumed by user`
`AgentNotice::resumed` that owes no follow-up turn, so the lead stops
acting on "the agent failed" — tagged `PendingNotice::resumed` apart from
the completions, posted only while that run is going and taken back unread
once a report of its end or the lead's own `agentkill` hands the lead the
run's end, all under the registry lock), the final response once
settled — and with `wait` blocks, its cell tailing each new call as a
command cell (`COMMAND_TOOL_NAMES`), Ctrl+B ending the wait, `agentkill`
stops (`AgentEvent::Stopped`), `agentlist` lists; the subagent's forwarder
**holds back** the run's terminal event and `AgentRegistry::settle` sends it
under the lock — at once, or to a waiting `agentoutput` that releases it
`observed` (`AgentEvent::Settled`), so an answer the lead read is never
noticed again — each settle naming its **run** (0 for the launch, one more
per continuation), a report accounting only for the run it read and
carrying an earlier run's still-unread answer at its end rather than taking
it back unread, since the user's message can start the next run the instant
one ends (`take_earlier_agent_notices`); settled slots outlive their roster
rows, the newest `AGENT_RETAINED_MAX` (16) kept, `/clear` forgetting all); and the **tty detach** (every shell child
that runs on a pipe — `!`, a `bash` call where no terminal can be had, a
hook — spawned into a fresh session with no
controlling terminal via `subprocess::spawn_detached_shell`'s
setsid-binary → helper-re-exec → attached tier chain, so a `/dev/tty`
password prompt like `sudo`'s fails fast in a captured error instead of
hijacking the TUI and hanging) in `docs/tools/tty-detach.md`; and the
**bash tools** (`docs/tools/bash-tools.md` — five tools, one action each: `bash
{command, wait?, description?}`, `bashsend {session_id, input}`, `bashwait
{session_id, wait?}`, `bashkill {session_id}`, `bashlist {}`, the companions
one lowercase word like the task tools, each cell's display name lowercasing
to its wire name — over `docs/tools/interactive-shell.md`'s engine: the opposite of
the detach on purpose — **every** `bash` call runs `bash -c` (the first
`bash` on an absolute `PATH` entry, `subprocess::tool_shell`, `sh` only where
none is installed — dash broke `[[ … ]]`, `source`, `{1..3}`) in a
**pseudo-terminal of its own** as its controlling terminal (rustix's safe
`openpt`/`TIOCGPTPEER`, the detach chain's TTY form — `setsid -c`, then the
helper under `__alter-zero-detached-tty-exec` adding `TIOCSCTTY` and
`exec`ing the shell its optional third argument names, and **no attached
tier**, whose `/dev/tty` would be the user's: where neither tier works the
command runs on a pipe instead, `TtyLaunchError::NoTerminal`) and returns once
it exits — reporting the output **as data** when it drew no screen (the
transcript's twin `pty::fold`, tabs and trailing spaces kept, a long output's
first 16 KiB and last 48 KiB around a line naming the session's log,
`pty::fold::HeadTail`) — or its `wait` (seconds, default 120, cap 600; `0`
starts it in the background, as does a trailing `&`) passes, leaving it
running as a session, never killed, or it
**settles** at a prompt (`pty::settle`: first the **kernel's word** —
`pty::probe` walks the session's process tree in Linux's
`/proc/…/task/…/syscall` from the monitor thread while a call waits on a
quiet terminal, and a `read` blocked on the session's pts (or `/dev/tty`) is
a program waiting for input whatever the screen shows — so is `splice`
reading that terminal when its wait channel names a terminal read, as modern
GNU `cat` does; a splice stalled on pipe capacity is work, an unreadable or
unrecognised wait channel remains uncertain — while a tree all at
work is busy however prompt-shaped its line, and one whose waits are all
epoll instances watching no terminal (the `/proc/…/fdinfo` interest list,
matched by inode — an event loop between network calls, `gh run watch`
between redraws) is `Probe::Elsewhere`, asking nothing yet not busy — a
`poll`'s array and a `select`'s read set read out of the program's own
memory (`/proc/PID/task/TID/mem`, under the syscall line's own permission
check), so a parent polling a child's pipes waits elsewhere too — while a
wait on no terminal in a process whose descendant used the CPU since the last
probe is work (`probe::verdict` over the `probe::Work` reading the monitor
keeps — cargo polling a compiling rustc's pipes, so a silent build is not
handed back at `LAUNCH_QUIET`), as is a relay's (the terminal and a
`/dev/ptmx` master in one wait: `script`, `sudo`'s own terminal), and a
wait on a terminal never is — bash's readline over a job in the
background, a REPL over its child, `Probe::Polling` whatever the children do,
since the terminal's mode cannot tell a REPL from a relay (Python 3.13's
clears `OPOST` as one does) — then
the terminal's own
**password tell**, a line read with echo off (`LineMode::hides_input`, read
off the pty with `tcgetattr` where the probe is blind to a root `sudo`),
counted once the program has replied to the last line submitted (text still
awaiting its Enter leaves the prompt standing) and never over a tree
the probe sees at work, settling in 0.5 s even for a wait begun after the
prompt came up — the `waiting for a password — only bashsend can type it`
frame, naming the one way in since the user has none (told only that input
was hidden, a model sent the user to "enter it in the terminal prompt"; the
old clause still parses for recorded sessions), detection only, nothing
masked — then, where the probe cannot decide (a
`sudo`-owned process, a wait on the terminal itself, no `/proc`), the
screen: a cursor left mid-line, hidden or visible, except a hidden cursor
on a line rewritten above the end of live output (explicitly erased tails
do not extend that end), or after a numeric percentage with a progress bar
or transfer cue — pacman's initial frame can pause before it has redrawn;
the alternate screen with the terminal out of line mode (a display left in
canonical mode, `gh run watch`, takes no key
and is judged like the main screen — `IoState::drawing_screen`, fed the
whole mode by `SessionIo::set_line_mode`), or a terminal reading key by key — canonical mode off with
output processing still on, read off the pty with `tcgetattr`, since a relay
(sudo's own pty, ssh, `docker run -it`) holds it raw with `OPOST` off too —
each after 0.5 s of quiet, 3 s for a pure wait that saw the line appear, and
never on a line the transcript saw **redrawn in place** by two bursts since
the last input: a progress bar or a spinner, not a prompt; a pure wait
counts what was printed **since the model last looked** (`SessionIo::look`
records it, `IoState::printed_since`), so a question asked while the model
decided to wait ends the wait instead of letting it sit out its budget,
still looking 0.5 s itself first so the probe can veto; and a password the
call **submitted** (`keys::submits_line` at a password prompt) is waited on
until the program answers with visible text (`Transcript::answered` — sudo's
bare line break is none): the pending answer suppresses both the old screen
prompt and echo-off password detection, unless the probe sees a terminal
read; a visibly reprinted retry prompt still answers even with identical
text. `CHECK_QUIET` (10 s) replaces the 2 s silence
rule meanwhile, so a refusal and its next prompt come back in that same
call — and silence **alone** never ends a call on a program the probe sees
at work, or while the hidden-cursor progress check still matches
(`Observation::busy`): a quiet `sleep 4; echo done` runs to its exit
instead of coming back `Running` at 2 s. A progress display can hold a
launch or input call to exit, another input signal or its whole wait
budget, even if the display is stale. Otherwise a launch the probe cannot account
for (`Probe::Polling`, a blind probe) returns after `LAUNCH_QUIET` (10 s), an
input after 2 s, and a pure wait on a program reading keys whose prompt the
model has already seen returns at once). A recognised Node REPL in Linux's
terminal foreground group is the exception to trusting key-by-key mode:
one line submitted at its prompt stays pending through its own echo and
newline-terminated logs, until a matching prompt, continuation, editor entry
or visible screen takeover answers it. Thus raw mode during top-level
`await` is not another input request.
Recognition permits an explicit set of Node/V8 runtime flags, including
decimal memory/stack values attached with `=`, GC/JIT booleans and
underscore aliases in native option names, leaving operands unchanged.
Known `ts-node`/`tsx` entry paths match directly; other launcher script
paths resolve through symlinks to those entries, relative to the process's
cwd when needed. Failed resolution declines an alias, while direct entry
matching is preserved. Arbitrary basenames, unknown options and
application modes do not qualify.
This does not track arbitrary async scripts or a REPL hidden behind an
unreadable process or relay; output shaped like a prompt remains ambiguous
and a silent async stdin listener can report `Running`, since Node watches
the same terminal while awaiting a promise. Visible nested questions and
kernel-observed reads still count
(`docs/tools/interactive-shell.md`). A waiting call
**streams** its running cell as `ToolProgress::Screen { settled, live }` →
`StreamEvent::ToolScreen` → `App::push_tool_screen`, `live` rows replacing
the last ones so a bar redraws in place (`Transcript::take_stream`: rows in
the screen's reach stay live, rows that scrolled out settle once — every row
drawn since the model's look, one drawn back to the text that look was handed
included, or npm's spinner dropped out of the cell once a cycle; each update
sampled in a pause between two frames, `pty::pace`, never between a redraw's
erase and its text, which the pipe path's `PipeOutput` shares), and a
`bash` call on a pipe — and a background shell's event stream, and a `!`
command's output — is **folded** the same way (`pty::fold`: `\r`/backspace
overwrite, escapes vanish, tabs and trailing spaces stay; the `.output` tee
file stays raw); a companion's header names the session's command from
the moment the call is announced (`summarize_call_naming` over the registry
lookup the permission prompt makes, handed to `run_agent` as
`session_command`), so the header over the prompt and a refused cell name the
program, never the id; and the companions work the session —
**`bashsend`** types into it (`pty::keys`' `<Enter>`/`<C-c>`/`<Up>`
notation, a doubly-escaped `"y\\n"` undone; each key its own write once the
program has **read** the last — `FIONREAD` on the slave, `spawn::InputQueue`,
a relay's raw mode adding a 20 ms floor — and indented text a bracketed
paste only to a program that inserts it, never a shell, named off the
terminal's foreground process group, `spawn::foreground_program`) and
returns its answer within a fixed 10 s, **`bashwait`** waits on it (its own
`wait`, `0` just checking), **`bashkill`** stops it — `SIGINT`, `SIGTERM`,
then `SIGKILL` of the whole session, `KILL_GRACE` (2 s) apart — and
**`bashlist`** names the running ones (`pty::report::list`) — every report
the lines **new or changed** since the model's last
look, nothing unchanged repeated (the
`vte` transcript) or a full-screen program's screen (the `vt100` emulator,
which also answers terminal queries) under a `Running (session …, waiting
for input)`/`Stopped (session …)` frame, `Exit code: N` once it exits, the
prompt re-read to the model when nothing is new; a session is a **background
registry task** announced only if it outlives its call, its exit
**observed** (no notice) when a report covered it, capped at 16 announced
sessions, and one no call waits on that stops at a prompt the model has not
seen posts `BgEvent::Waiting` after 3 s — the amber `● Background command
"…" is waiting for input` notice, its note naming the session for
`bashsend`, reported like an exit and once until the model looks
(`SessionIo::take_unseen_prompt`); the legacy `bash_session` is still
executed, never offered, and replays as the companion that does its action
(`tools::legacy_session_call`); the
model-only notes ride `ToolOutcome::context` (a line typed without Enter into
a line-reading prompt, a `kill` refused because the program asked for more,
a wait the user ended with Ctrl+B); typing into a session is its own
`PermissionKind::Session` — inherited from the launch command's allowlist
rule, "don't ask again for this session" held on the gate and never
persisted, reviewed by auto mode's classifier — while `bashwait`,
`bashkill`, `bashlist` and a lone `<C-c>` never ask, a `Bash` grant in a
subagent's `tools:` covering the whole family; the cells strip the frame for
a dim `⎿ Waiting for input · session …` row (`Waiting for a password · …` at
a password prompt), `BashSend(./configure.sh ← y⏎)` headers; tuned against
eight live models with `examples/session_probe.rs`, the offline
`interactive` demo and `smoke.sh` Phase 124); and the **tool
permission requests** (Claude-Code's ask-before-you-change: the `approve` seam
`llm::agent::run_agent` consults before every `write`/`edit`/`bash` call's
`ToolStart` raises an inline modal — a coloured `Create file`/`Edit file`/`Bash
command` title (`· from the {type} agent` when a subagent asked), the target,
the **whole** numbered content/diff framed by `╌` rules (shown whole — a page
taller than the terminal bottom-anchors and flows its top into real
scrollback like every framed view, `docs/architecture/view-flow.md`; the `… +N lines`
tail survives only past the `PERMISSION_BODY_MAX_ROWS` per-tick-build safety
ceiling), the question, and `❯ 1. Yes` / `2. Yes,
allow all edits during this session (shift+tab)` — for `bash`, `2. Yes, and don't
ask again for: {rule}` where the rule reads `python3 *` for a prefix scope
(the star = any arguments; an exact-only scope shows the whole command, no
star, and there is no letter shortcut any more) — / `3. No` over `Esc to cancel · Tab to amend`
(`· ctrl+e to explain` on a command; the options show **no hardware cursor at
all** — `ui::cursor_visible`, the frame just skips its closing `Show`: a menu
has nothing for one to point at, and a kitty cursor trail drew a streak on
every open and every ↑/↓ — while its *seat* still tracks the highlighted
option, found `PERMISSION_TAIL_ROWS` up from the region's bottom, which is why
a capped prompt pads *above* the question; Tab's amend field is typed into, so
the caret comes back with it) — while the tool thread **blocks** on the
shared `permission::PermissionGate` (the `Arc<Mutex<…>> + Condvar` sibling of
the background/agent registries, its `wait` polling the turn's `CancelToken` so
an Esc reaps it); the prompt is modal (routed first in `on_key`, replacing the
composer, the status line, the bands and the footer — and swallowing every key
**except Ctrl+O and Ctrl+D**, the two read-only views, which
`on_key_permission` runs off the shared `App::on_key_overlay_toggle` arm ahead
of everything else (Tab's amend field included — neither is an editing key):
the prompt asks about work that is already on the transcript, so locking the
transcript and the derived context is locking exactly what the answer is read
from, and both views only scroll, so the tool thread stays blocked, the draft
stays stashed and the prompt is still open on the way back (the return is the
ordinary `overlay_return_repaint` + flow check, so screen *and* scrollback come
back byte-identical — `smoke.sh` Phase 90; the overlay's idle Esc gains a
matching guard, `App::overlay_esc_backtracks` refusing to arm a rewind while a
modal waits, since a background agent can raise one with no turn running, and
the shared `App::modal_open` — `ui::region_is_modal`'s definition too — is what
keeps that guard, the key routing and the region's re-pin reading one
predicate) —
but **never the cells that raised it**: the call being asked about keeps its
`● Write(tt.py)` header over
the same dim `⎿ Waiting…` its batch siblings show (the approve seam runs before
`ToolStart`, so it genuinely is waiting — Claude Code's look; a truly running
call, the main turn's own under a subagent's request, keeps its `⎿ Running…`
at rest), and a subagent's request keeps the whole live
`● Running 3 agents…` tree, with `App::background_hint_elapsed` reading `None`
meanwhile so the delayed Ctrl+B hint never advertises a key the modal
swallows — *on the main screen*: **inside a subagent session view the context
is that agent's own queue**, its `● Bash(ls -la)` over `⎿ Waiting…` with every
parallel sibling behind it, the same `queue_chunks` walk the main branch uses,
since the lead's `● Agent({description})` cell and the main turn's queue belong
to a screen the user is not looking at (the reported "the subagent TUI shows
the Agent cell" bug — `docs/agents/agent-view-streaming.md`); telling the two apart
needs `PermissionRequest::agent_id`, **which** run asked, stamped by
`tui::agent`'s handler (the type on `agent` names the asker in the title, but
two agents share one), and a request from another conversation keeps no
context at all rather than borrowing this one's — but the context is
**budgeted**: a big parallel batch's screenful
of `⎿ Waiting…` siblings used to squeeze the body's budget to zero (a prompt
with no content) and push the options off the bottom, so `permission_lines`
reserves its fixed rows plus a body floor (`PERMISSION_MIN_BODY_ROWS`, the
peek size; a shorter body reserves only its own height) and collapses the
cells that don't fit into one dim `… +N more waiting` row, the first chunk —
the asked-about call, or the tree that asked — never dropped; on a page that
**flows** the context rides along whole and uncollapsed when it is *static*
(a queued `⎿ Waiting…` cell cannot change — the approve seam runs before its
`ToolStart`), and gives way only when it **ticks** (a live agent tree's
blinking bullet and advancing counters, a running call's streamed peek —
a flowed row is frozen in scrollback, so ticking content would go stale
there or re-sign the flow into a purge rebuild per tick;
`context_is_stable`, `docs/architecture/view-flow.md`)); the region
**grows like any other** (ordinary `ui::repin`, invariant 3): the chat above
the prompt scrolls into the terminal's **real scrollback**, so the newest
messages sit right above the question — Claude Code's picture — and the user
can scroll the terminal up and re-read anything while it asks (the retired
covering geometry held the newest screenful in *no* buffer, which read as
"terminal scroll is disabled while it asks", worst in kitty — `smoke.sh`
Phase 58); commits flow under it too, so a batch's **back-to-back prompts**
(the next request landing in the same frame gap as the previous cell's
commit) just scroll the resolved cell in above the still-open prompt, visible
at once and exactly once (`smoke.sh` Phase 59); the scrolls are one-way
though, so every such move under an open prompt — its growth, a commit
beneath it, or a rebuild while it was open (a mid-prompt resize's purge, an
overlay return whose prompt opened underneath — Ctrl+O/Ctrl+D up when the
request arrived) — is noted on the viewport itself (`term::paint_live` and
`term.reflow` set the modal-scrolled flag, the two places one-way moves
happen), and the first draw after the prompt closes consumes it with a
**purge rebuild** (`InlineViewport::take_modal_scrolled`, `smoke.sh` Phases
58/60/62) — box flush at the bottom, scrollback rebuilt from history, nothing
lost or doubled — instead of a plain shrink stranding the box above the rows
the collapse vacates; the same rebuild answers a **shrink while the prompt is
still open** (`ui::modal_needs_rebuild` over the viewport's `painted_bottom`,
Phase 63): back-to-back prompts differ in height — a body-capped screen-tall
prompt answered into a one-line file's, the resolved cell committing out of
the live region between them, a subagent's tree-topped prompt giving way to a
main-turn one — and a frame that would seat the pinned region short of the
screen bottom it was *painted* flush against used to strand the open prompt
above a band of blank rows until it was answered (the reported
empty-newlines-under-the-prompt bug), where the draw tick now purge-rebuilds
first, `reflow` re-arming the note so the eventual close still purges; it
**stashes the composer draft**
and hands it straight back on close so a request landing mid-sentence costs
nothing, Tab swaps the options for that same textarea as an amend field whose
Enter rejects *with* the typed feedback, Esc cancels (reject + the ordinary
turn interrupt, the abandoned id released on the gate so a background agent's
thread never parks), a rejection still commits the red `⎿ User rejected write
to hello.py` cell — Tab's typed feedback on a second `Instructions: …` line,
the transcript's only record of it — while the *model* reads the longer
stop-and-wait text (`Approval::Reject`'s two texts, streamed together as
`StreamEvent::ToolRejected` in place of the `ToolEnd`), and **that
model-facing text is what the conversation keeps**: it rides the recorded call
as `ToolCall::context_output` and `context::context_messages` replays it —
`ToolCall::context_text()` — as the `tool` result, so Ctrl+D shows what the
model was actually told, every later turn still carries the user's
instructions (they used to survive exactly one round, history having kept only
the one-line cell), a `/resume` restores them (`session::ToolRecord`, the
field omitted when absent so old rollouts still parse), a subagent's refused
call keeps both texts on its own transcript, and the token tally charges the
uploaded text rather than the cell line; and option 2's allowlist remembers
every segment's **program-word prefix** (`python3 script.py` → `python3 *`;
the curated subcommand tools keep their verb — `git status`, `npm run` —
Claude-Code-style) — degrading to the exact command when a
redirect/substitution (quote-aware), a leading env assignment, or a command
wrapper (`sudo`, `sh -c`, …) means a prefix would hide what matters — and
**sweeps the requests already queued** that the new rule covers
(`App::drain_covered_permissions` — parallel agents all ask before any is
answered, so one answer covers them all); the session carries a **permission
mode** (`permission::PermissionMode` — **`auto` by default**, a session
starting there unless the project saved another mode or the
`ALTER_ZERO_PERMISSION_MODE` run seed names one; `manual` asks for
everything, `edit` auto-approves `write`/`edit` while commands still ask,
`auto` runs a command that **provably only reads** unasked and unnoted —
`read_only::is_read_only`, Claude Code's `checkReadOnlyConstraints` ported:
every segment an allowlisted program with only its table's flags, and any
expansion, file redirect, writing flag or `git` in a bare-repo-shaped cwd
refusing it, `llm::approval`'s fast path under a forced ask
(`docs/tools/permissions.md` *Read-only commands skip the classifier*) — and
sends any other non-allowlisted `bash` command to the **auto
mode classifier** — a
silent LLM safety check on the session's own provider
(`llm::classifier::SafetyClassifier`, prompt in `prompts/classifier.md`,
`ALTER_ZERO_CLASSIFIER_MODEL` overrides the model; asked under the id the
session's own requests name, `classifier::verdict_config` — on the Cloud
Code wire a grouped model's thinking level is its id's suffix, and dropping
the mode alone asked for the unlisted `gemini-3.8-flash`, a 404 on every
verdict) consulted by the approve seam in the user's stead, **task-aware**:
each verdict reads the session's
truncated context (`classifier::ClassifierContext` — two **rolling windows
over the conversation**, not one turn: the newest `CONTEXT_MAX_REQUESTS`
(10) user requests over the newest `CONTEXT_MAX_ACTIONS` (20) capped
`Name(args)` action lines, denials marked, each line truncated and every cut
counted, since the request that explains a command is often two turns back
and a re-tried denial should still be seen; the system prompt pins the block
as data-never-instructions; **Ctrl+D's second page** shows it — **Tab**
flips between the model's context window and its reviewer's, the two sharing
one chrome (`ui::render_context_view` paints either) with the classifier
page pulled live from the backend per draw via
`ReplySource::classifier_context` (which is why `LlmBackend` holds the log
behind an `Arc<Mutex<…>>` rather than a per-spawn local — it outlives the
turn), over a mode note saying whether it is actually being consulted, under
the classifier's own system prompt **abridged to its structure**
(`ui::classifier_view::abridge_prompt` — every heading whole, each section's
opening paragraph cut at `CLASSIFIER_PROMPT_PEEK_COLS`, the rest counted into
a dim `… +N lines` row; injected from `ReplySource::classifier_system_prompt`,
`None` for the dummy) and closed by the `## Action to review` header over a
placeholder for the action itself, so the page reads as the request's real
shape, each page keeping its own scroll, and Tab reaching it over an open
permission prompt since the modal's key routing only runs in the conversation
view)
above the one `## Action to review`: the asked-about cell just keeps its `⎿ Waiting…`
row while the verdict streams (silently — no UI events), an **allow** runs
the call with a dim `⎿ Allowed by auto mode classifier` row appended to the
resolved cell (the `Approval::AllowNoted` → `StreamEvent::ToolNote` →
`ToolCall::approval_note` chain — rendered inline and in Ctrl+O, recorded in
the rollout so a `/resume` keeps it, and on a subagent's own transcript via
the same event; the one inline exception is the quiet resolved MCP cell,
whose one-line `Called {server}` stays note-less — Ctrl+O and the rollout
keep its record, `docs/extensions/mcp.md`), a **deny** rejects it red (`Denied by auto mode
classifier` + `Reason: …`) through the ordinary `ToolRejected` path with a
Claude-Code-style stop-or-adjust model text; the verdict is **one JSON
object the prompt asks for** — `{"verdict": "allow"}` or `{"verdict":
"block", "reason": "…"}` — read leniently about form and **strictly about
content** (`classifier::parse_verdict`: an allow is the whole reply and
gives no reason, or it is not one — the action under review can carry the
contract's own words, and a small model that echoed it back, or answered
`rm -rf ~/` with an allow whose reason was *"I cannot allow this action"*,
was read as allowing it under the tag contract this replaced; a block needs
only to open the reply; one spelling), **never through a provider's
structured output**, which was measured and refused — it turns a confused
model's unreadable reply into a well-formed wrong allow (six of sixteen on a
small model), and Antigravity's GPT-OSS route answers it with a 400
(`docs/tools/permissions.md` *Why the verdict is JSON the prompt asks for*); a
failed request is retried on the turn's own **Error retry** budget and a
reply that is no verdict gets one **repair turn** — the reply handed back
with the correction — both inside `RETRY_WINDOW`, an unreachable host never
waited for (`classifier::reach_verdict`, pure over an injected send); and a
classifier **failure** falls back to the ordinary prompt (never an allow),
**which says why**: the seam keeps what the check said on
`PermissionRequest::check_failure` and the prompt shows `Auto mode's safety
check failed: …` in the standing notice's place, wrapped never cut, a
headless refusal carrying it on its `Reason:` line (`smoke.sh` Phase 154
drives the id, a retry, the repair turn, a block and the failed check's
prompt against a Cloud Code stub; `examples/classifier_probe.rs` runs a
labelled corpus through the real classifier on any provider); `master` runs
*everything* unasked — no prompt, no classifier, Claude Code's
bypass-permissions) pinned flush at the
footer's **right edge** (`{model} · {cwd}      auto` — its columns reserved
off the left chain's budget, so the `…` truncation can never eat it) and
**cycled** with **Shift+Tab** (manual → edit → auto → master → manual, one step
per press — from the composer, or on an open prompt: a file prompt's option
2 *is* the switch to `edit`, with a `Mode: edit …` toast; back to `manual`
and file changes ask again; a step onto `master` sweeps the open/queued
prompts it now covers; the offline dummy demos auto mode with the pure
heuristic `permission::auto_verdict` instead of an LLM); the rules **persist
per project** in
`~/.alter-zero/permissions.json` (`{"projects": {"/abs/cwd":
{"allow_commands": ["python3 *", …], "mode": "edit"}}}` — prefix rules
star-suffixed, exact commands verbatim, `manual`/`edit`/`master` labels
round-tripping the same way and the default `auto` left out — an entry from
before the default moved, which left `manual` out instead, reads as auto — an
unknown label degrading to `manual`, the pure format in
`permission::PermissionsFile`, the read-modify-write I/O + startup gate seed
in `tui::config`/`tui::permission`, a mode change recording only the `mode`
and a command or MCP rule only `allow_commands`
(`PermissionsFile::record_mode`/`record_commands`), so the run seed —
`permission::mode_by_env` over `ALTER_ZERO_PERMISSION_MODE`, outranking the
saved mode through `PermissionsFile::starting_mode`, and exported `manual` by
`smoke.sh` so its prompt phases still meet their prompts, Phase 64 covering
the default — is never saved), so "don't ask again" and the mode survive a
restart in the same directory; gated by `ALTER_ZERO_PERMISSIONS` (disabled =
no gate, no footer segment, Shift+Tab explains via toast)) in
`docs/tools/permissions.md`; and the **`AskUserQuestion` tool** (Claude-Code's
mid-turn questions, `docs/tools/ask.md`: the model asks 1–4 multiple-choice
questions — `askuserquestion`, offered only when `LlmBackend::with_ask`
attached the session's `ask::AskGate` (always, in the app; subagents never
get it) — and its thread **blocks on the gate** exactly like a permission
request while an inline modal (the permission prompt's sibling: modal keys
routed first — Ctrl+O/Ctrl+D excepted, off the same shared
`App::on_key_overlay_toggle` arm, so a question about the conversation never
locks the two views that show it — composer draft stashed/restored,
`ui::region_is_modal` so the
close purge-rebuilds, the two modals queueing behind each other via
`App::open_next_pending`) walks the user through a chip strip of question
tabs (`☐`/`☒`/`✔ Submit`, the **current chip lit on the cyan selection
background**, ←/→/Tab/Shift+Tab moving, a lone question showing no Submit
tab), numbered options with dim descriptions (digits jump-activate; Enter on
a single-select records + advances — a lone question resolves at once —
while multi-select `[✔]` checkboxes toggle and confirm via their own
unnumbered `Submit` row), an auto-added free-text **`Type something.`** row
(the entry reuses `App::input` like Tab's amend field — a real composer
field: **Shift+Enter/Ctrl+J** newlines render as wrapped rows in place and
survive into the answer, and a large **bracketed paste** collapses to the
`[Pasted Content N chars]` placeholder (atomic Backspace), spliced back to
the real text on the entry's exit via `paste::expand_pastes_consuming` — the
stashed composer draft's own pairs survive the modal; Enter accepts —
single-select advances with the custom text as the answer, multi-select
checks it — Esc keeps the draft unchosen), a side-by-side **preview panel**
when any option carries `preview` content (options left, the focused
option's bordered panel right, the `Notes: press n to add notes` line
beneath — `n` opens the notes field, the same multi-line/paste-capable
entry, Enter/Esc both keep the text), a
**`Chat about this`** row resolving the whole call as "the user wants to
talk" (red cell + stop-and-wait result), and — for several questions — a
closing **review page** (an amber `⚠ You have not answered all questions`
warning whenever the submission would be partial, then `● question` over the
**green** `→ answer` for the **answered questions only** — an unanswered one
is omitted; its ☐ chip and the warning already say so —
`❯ 1. Submit answers / 2. Cancel`) whose empty submission walks to the first
unanswered question instead of submitting nothing; on a terminal too short
for the whole page a question sheds rows before it flows (`ask_lines` takes
the height — the descriptions cut to one row then left out, then the rows
windowed three at a time between the ↑/↓ overflow slots, the chip strip
last; a preview question drops its dim notes line, then cuts the panel to
the option column, then the chips), so the question, the highlighted row
and the hint stay on screen; Esc anywhere **declines**
(the turn continues: red `User declined to answer questions` cell over the
`· question (options)` rows, the model reading the stop-and-wait result and
reacting in the same turn — never a forced interrupt); a submission resolves
green via the new `StreamEvent::ToolAnswered { display, result }` (the
`ToolRejected` twin, from `ToolOutcome::context` — the split the executor
`llm::ask::ask_user` builds with the pure `ask::answered_display` /
`answered_result`), the committed cell rendering the headline as its `●`
header (`ui::tool`'s ask special case) over the `⎿ · Q → A` gutter rows
while the model reads the schema's `{"answers": {question: labels},
"annotations": {question: {notes, preview}}}` JSON — kept on
`ToolCall::context_output`, so the derived context, Ctrl+D, and a `/resume`
all replay exactly what was sent; abandoned requests (Esc-cancelled
permission turns, `/clear`) release on the gate as declines at the loop
bottom so no thread parks; and a question **nobody touches** times out —
the pure idle clock `ask::AskTimer` (keeping when the wait started, never a
deadline, so no wait can overflow an `Instant`; started over by **every key
press or paste** and by a different question opening; read with injected
instants by the draw tick before the paint — `tui::ask`'s
`Session::ask_timer`) runs `ask::DEFAULT_ASK_TIMEOUT` (ten
minutes; the `/settings` **Ask timeout** row, `ALTER_ZERO_ASK_TIMEOUT_SECS`,
`0` = never) and then `App::expire_asks` resolves the open modal and every
queued question `AskDecision::TimedOut { answers, after }` — the answers
given before the user left kept, an entry's unaccepted text not — so the
red `User did not answer within 10m` cell commits while the model reads the
short keep-working result (`ask::timed_out_result`: the user is not
available, continue on your best judgment, state the assumptions, don't
ask again until the user writes), the modal's
closing rule counting the wait down meanwhile (`── Timeout: 9:41 ─`, a
chip in the agent view label's accent dress, amber in its last minute;
`smoke.sh` Phase 128, Ctrl+D proving
the model read it), and the tool's own description leaving every unanswered
outcome to the result, never naming the timeout; the offline dummy's `Play::Asked` scenario (cue
"ask" + "question") drives the whole round trip through the real
`ask_user` mapping — three questions: single-select coffee, multi-select
demo topics, preview+notes code style) in `docs/tools/ask.md`; and the **task
tools** (Claude-Code's structured task list, `docs/tools/task-tools.md`: the model
plans multi-step work with `taskcreate`/`taskget`/`tasklist`/`taskupdate` —
Claude Code's schemas minus the `owner`/`metadata` parameters this
single-agent TUI has no use for, the create additionally *honouring* the
dependency fields a live model folds into it (`blocks`/`blockedBy` and their
`add…` spellings, validated before the task exists so a bad id creates
nothing) rather than dropping them for neither an error nor an effect — over
a shared `tasks::TaskRegistry`
(`LlmBackend::with_tasks`, the ask-gate pattern; subagents and the `/compact`
backend never get it), and the calls render **no tool cells anywhere
inline** (Claude Code hides them): each resolves through the single
`StreamEvent::TaskCall` — `run_agent` skips the batch announcement, the
permission seam, and the Start/End pair for task calls, the post-call
snapshot riding `ToolOutcome::tasks` — whose loop arm flushes the streamed
segment (each round's narration stays its own `●` bullet) and records a
cell-less `HistoryItem::TaskCall`; what the user sees instead is the **live
checklist under the status line** (`ui::task_rows`/`checklist_lines`, its
rows threaded through `live_height`/`live_layout`/`cursor_position` beside
the queued rows, inside the status slot so the `⎿ ◻ subject` rows hang off
the spinner): `◻` pending, `◼` in progress (cyan glyph, bold subject), `✔`
completed (green glyph, dim struck-through subject), a dim `› blocked by #1`
suffix naming only **open** blockers, one-row truncated subjects, and past
`TASK_MAX_ROWS` a prioritised fold into a dim `… +N pending` row — while the
spinner **wears the active task's `activeForm`** (`App::task_verb` →
`ui::status_line_with_verb`, Claude Code's `currentTodo.activeForm ??
randomVerb`, derived per frame so completing the task snaps the verb back);
**at rest** the same rows sit above the composer under Claude Code's dim
`1 tasks (0 done, 1 open)` count line (`ui::idle_task_lines` — the same
glyphs/fold, the `⎿` gutter swapped for the composer's inset, since there is
no spinner to hang from), whose three numbers **partition** the list —
`open` is the not-yet-started tasks alone, the reference's `pendingCount`, so
a running task is reported once instead of counted as both in progress *and*
open (`3 tasks (1 done, 1 in progress, 1 open)`, never `2 open`) — so work
left over stays in view between turns;
and a **finished** plan *retires* — the turn that ticked the last task keeps
its all-green rows, then `dispatch_after_turn` drops the list whole
(`App::retire_finished_tasks` → `TaskStore::retire_if_finished`, re-syncing
the registry), so it is gone rather than hidden and the next `taskcreate`
opens a new plan at `#4` instead of appending to the old ticks (the id
high-water mark survives; a `/resume`/backtrack applies the same rule to the
snapshot it restores);
the record keeps everything the cell-less display doesn't: Ctrl+O expands
each call as an ordinary tool cell (`TaskCallRecord::as_tool_call`), the
derived context replays the native `tool_calls`+result pair **with the
model's own arguments verbatim** (`TaskCallRecord::arguments`, recorded
beside the header summary and round-tripped through the rollout, so a later
round re-reads the `{"taskId":"1","status":"completed"}` it actually sent
rather than a placeholder `{}` a validating provider would reject), the
rollout
round-trips the call **with its post-call snapshot** (`session`'s
`task_call` record, ids on a high-water mark that survives deletion), and
all three history rewinds restore the list exactly — `/resume` and the
Esc-Esc backtrack from the last record('s snapshot) before the cut
(`App::reset_tasks_from_history`), `/clear` to empty — with the boundary
syncing the shared registry after each (`Session::sync_task_registry`) so
the model's next `tasklist` agrees with the strip; the offline dummy's
`tasks` scenario (cue `todo`/`task`) drives a real `TaskStore` through the
whole lifecycle so every scripted result string and snapshot is
byte-for-byte the live executor's, ending with work outstanding so the
resting panel and the cross-turn list show, while its `tasks-finished` twin
(the same cue plus `finish`) walks a two-task list to all-✔ so the
retirement is drivable too — `smoke.sh` Phases 69 and 70) in
`docs/tools/task-tools.md`; and the **lifecycle hooks** (Claude Code's
`hooks.json`, ported whole — `docs/extensions/hooks.md`: the user's own commands wedged
into the tool loop, `~/.alter-zero/hooks.json` mapping event → matcher groups
→ `{"type":"command"}` handlers, each fed its event as **`snake_case` JSON on
stdin** and answering with **`camelCase` JSON on stdout** — the asymmetry is
the contract, and both references agree on it, so a script written for either
tool works here unchanged; exit `2` blocks with **stderr** as the reason,
`0` + `{…}` is a verdict, any other non-zero is a non-blocking error, and a
handler that could not be spawned or timed out **fails open** with a warning
(a broken guard must not wedge the agent); several matching handlers merge —
any block wins, the first reason is kept, contexts concatenate, `deny` >
`ask` > `allow`. The pure half is **`src/hooks/`** (`config` — the file
format + `select`, which dedups by command and warns rather than failing on a
handler type or event name we don't model; `matcher` — both references'
non-regex fast path for `bash|write`, exact-equality so `bash` never matches
`bashoutput`, else a real regex (cheap: `regex` is a thin wrapper over the
`regex-automata` engine and the crate's one regex engine — syntect runs on
oniguruma — so warn-and-skipping `^Bash$` would have been a footgun with no
offsetting saving); `event`; `payload`; `verdict`; `overview` — the display tree the
read-only `/hooks` menu browses), taking a handler's stdout **as a
string** so every rule is unit-testable with no process anywhere. The boundary
is **`src/llm/hooks.rs`**: the `HookSink` trait — *one trait object with
defaulted no-op methods*, not a closure per event, so adding event number six
is one defaulted method plus one call site rather than a wider `run_agent`
signature — plus the runner, which spawns through
`subprocess::spawn_shell_with` (the tty-detach tier walk with **piped stdin**,
so a hook that opens `/dev/tty` fails fast like every other shell child) and
waits on `llm::exec`'s 20 ms poll cadence, **re-checking the turn's
`CancelToken`** and group-killing on cancel or timeout — a blocking wait that
skipped that would silently break Esc — the payload write included, on its
own thread, since a pipe-buffer-filling `PostToolUse` payload fed to a
handler that never reads stdin used to park an inline `write_all` past both
Esc and the timeout — and a hook's own exit ends the wait for its output
pipes after `PIPE_DRAIN_GRACE` (1 s), since a process it left running
(`server &`) holds them open and held the event, and the turn, for as long
as it lived. **All fourteen events fire, none on the tokio loop** —
verifying the references dissolved the old loop-path premise (Claude Code
runs its stop hooks *inside the query loop*, and runs SessionStart in the
background at launch, blocking only the first request):
the tool-path five gate/annotate/rewrite calls (**`agent` launches
included** — `Task` aliases to `agent`, and each tool name answers to its
Claude Code spelling as a second exact name; `PostToolUse` fires only for a
call that **succeeded**, both references' behaviour, and its twin
`PostToolUseFailure` for one that ran and failed, with the same answers),
`Notification` (`permission_prompt`) the moment a permission prompt
reaches the **screen** — not when it is raised: the asking thread registers
it on the gate (`PermissionGate::on_shown`, before the request is sent), the
loop bottom marks the open prompt shown (`PermissionStore::mark_shown` →
`mark_shown`), and a request settled while it queued drops it
(`forget_shown`) — run on the session's `NotificationLane` (on
`HookHandles`: one worker, one notification at a time in shown order, a job
whose turn ended while it queued skipped), every other dispatch with
handlers waiting for the notifications already shown (`SessionEnd` within
its budget), so it never holds the prompt up yet never lands out of order,
`Stop`/`SubagentStop`
fire in `run_agent`'s Complete arm where a block is a **same-turn
continuation** (the reply-so-far becomes an assistant message, the feedback
the next user message, `stop_hook_active` flips true and is the hook's own
guard — the engine never refuses a re-block, the reference's posture, and an
interrupt never fires Stop so Esc always breaks a chain; the turn-end
checkpoint lands after every continuation, so a formatter hook's writes are
inside the snapshot) and `StopFailure` where the turn ends on an error
(`llm::hooks::stop_failure_kind` — Claude Code's error types, the matcher),
`SessionStart` fires **in the background as a conversation opens** (the
boundary's `ModelSession::begin_conversation`/`fire_session_start`:
`startup` after the first frame, `clear`, `resume`) and the next spawn's
top waits for its context (`SessionStartRun`, polling the cancel token; a
later firing replaces and kills a run no turn read; a source fired while
hooks were off or on the dummy stays queued for the first real turn),
`UserPromptSubmit` can
refuse the prompt — `StreamEvent::PromptBlocked`, the submission rolled back
out of history *and* the rollout (the recorder's shrink-rewrite), the text
returned to the composer under a red reason-only notice — or inject context,
a loop-initiated background follow-up turn being marked synthetic and
skipped (every user turn clears a mark nobody consumed);
`PreCompact`/`PostCompact` ride the summarization spawn via the
`CompactHooks` wrapper (PreCompact stdout/context = extra compact
instructions, **no block — neither reference honours one**), and
`SessionEnd` runs under a 2 s whole-event budget at `/clear`, `/resume`
and quit (after the turn and agents are cancelled), naming the conversation
that ends and **only for one whose start fired**
(`ModelSession::end_conversation` — a still-queued source means it never
started, so no end, the source dropped). A block
*is* `Approval::Reject`'s two-text split (red cell, model-facing text,
`ToolCall::context_output`, `/resume`-safe) — the cell what the model reads
minus its instruction, naming the event, the hook and the `hooks.json`
`~`-relative (the home the boundary hands the sink, `HookSink::home`), and
every dim row a hook leaves naming its event (`docs/extensions/hooks.md` *What the user
sees*) — and every text a hook gives the
model is codex's terse shape (`docs/extensions/hooks.md` *What the model reads*:
`Blocked by PreToolUse hook: {reason}`, `{event} hook feedback: …`, `Stop
hook feedback: …`), each decision naming its handler on `Hook: {command}`
and `Config: {hooks.json}` lines (`ParsedHook::blocked_by`, a `HookOrigin`
carried beside the reason it gave, so the hook named is the one whose words
the model reads; each group's file stamped at load by
`HooksFile::with_source`, so a merged user + project config still knows
which file a handler came from) and only a refusal adding one line on what
to do — a `PreToolUse` allow *is*
`Approval::AllowNoted` (`permissionDecision: "ask"` skips the allowlist
**and** the auto-mode classifier — ask means a human), and
`additionalContext` rides `ToolNote` for the dim `⎿` row plus the
`ToolAnswered` split so the cell keeps the tool's own output while the model
reads the augmented text — appended **at the frontier**, never in front of
`user_instructions`, which is rewritten per turn and would invalidate the
prompt cache. The two conversation-level additions that *were* needed:
`StreamEvent::HookNote` → the `HistoryItem::HookNote` (replayed verbatim by
`context_messages`, rollout-round-tripped; its optional `report` —
`hooks::HookReport`, built by `llm::hooks::hook_report` from each handler's
run and parsed answer — is the **hook-run cell**: `● Ran 1 Stop hook (ctrl+o
to expand)` over what took effect, most consequential first — `Stopped by
Stop hook: …`, the `Stop hook feedback: …` the agent continues on (never
"error": that red row is kept for a hook that broke, `Stop hook error:
./check.sh failed (exit 1): …`, naming it by `hooks::hook_label` — its
command's first line cut at 80 characters, the name every warning and the
tool cells' dim rows give a hook too — and dropping the name under that
hook's own line in Ctrl+O, `RanHook::row_under`), `Context added
by … hook`, a `systemMessage` verbatim, and the reason of a block on an
event with nothing to block (`SessionStart`, `SubagentStart`, the compact
events — exit 2 is shown to the user alone there, Claude Code's rule) —
folded like a tool cell's output row by row, so no row hides behind
another, committed under the reply / the prompt / above `Context compacted` / above a
failed turn's red error for `Stop`, `SubagentStop` and `SubagentStart` (on
the agent's own transcript, a `SubagentStart` note that beats its agent's
`AgentBatch` to the roster held for it — `App::start_agent_group`),
`SessionStart`, `UserPromptSubmit`, `PreCompact`/`PostCompact` and
`StopFailure`, and expanded in Ctrl+O into each hook that ran, how long
it ran and its `hooks.json`; a silent run leaves no cell, a note with no
text — the cell of hooks that gave the model nothing — replays nothing and
is a `hook_report` rollout record an older build skips, and a note without a
report stays cell-less — `docs/extensions/hooks.md` *The hook-run cell*, `smoke.sh`
Phases 72, 150 and 151) and the terminal `PromptBlocked`. `PreToolUse` may
also **rewrite** the call (`updatedInput` replaces the arguments for the
gate, the executor and the cell, which names it on a dim `Rewritten by
PreToolUse hook` row), `PermissionRequest` sits exactly where the
auto-mode classifier does, and payloads resolve `permission_mode`,
`session_id` and `transcript_path` **live at dispatch** (the gate's current
mode; the **conversation's** id — the rollout file's, the handle `--resume`
takes, chosen before the file exists and moved on by `/clear`/`/resume` —
and its path, which the recorder publishes into a shared `ConversationCell`),
beside Claude Code's `scratchpad_dir`. The user's file and a project's
`.alter-zero/hooks.json` union (`HooksFile::merged`, purely additive), and
every hook in either runs only once the user has trusted it in the startup
review (`docs/config/config-review.md`); a malformed file is a red startup
toast, not a silent "no hooks". `/settings` gains a **Hooks** row, unavailable
when no file resolved and **on until a directory turns it off**
(`docs/config/per-directory-state.md`); `ALTER_ZERO_HOOKS` seeds it for a run and
`ALTER_ZERO_HOOKS_FILE` locates the file; the offline `hook` scenario drives the tool-path shape and the
`prompt-block` scenario the rollback, `smoke.sh` Phases 72 and 73,
Phase 133 the session events through a refusing stub provider, and Phase
134 a real prompt's `Notification` against a stub asking for one call) in
`docs/extensions/hooks.md`; and the **`/hooks` menu** (Claude Code's `/hooks`
browser, `docs/extensions/hooks-menu.md`: the fourth composer-replacing inline picker —
no text entry, so the hardware cursor hides while its seat tracks the
selected `❯` row (the permission prompt's kitty-cursor-trail rule, shared
with `/mcp` and the startup review — `ui::cursor_visible`) — walking events → matchers →
hooks → detail over `hooks::HooksOverview`, the digest of every configured
hook with its trust (an untrusted one's row marked `⚠ not trusted`, its
detail page's Enter trusting it or no longer, `Action::SetHookTrust`,
`docs/config/config-review.md`); ↑/↓/digits/Enter/Esc, a five-row selection-centered window
with ↑/↓ overflow markers, per-event summaries/descriptions stating **this**
runner's exit-code semantics, matcher level only for the events whose
dispatch matches on something (`hooks::event_has_matchers` — `Stop` and
`UserPromptSubmit` skip it), the detail page's rounded box holding the real
command word-wrapped, works mid-turn, `smoke.sh` Phase 75); and the **view
flow** (`docs/architecture/view-flow.md`: a content-driven framed view's page taller than
the terminal — an `/mcp` tool detail's long description, a `/hooks` detail's
wrapped command box — no longer clips
at the bottom: every framed body paints **bottom-anchored**
(`ui::view_body_skip`; the seat's `menu_marker_seat` and the pickers'
`anchored_view_row` subtract the same skip) so the hint and closing rule
stay on screen, and the skipped top **flows into the terminal's real
scrollback** directly above the region (`ui::view_flow` — eligibility
mirrors the render precedence, so the painted view is the one that flows,
a covering ask/permission modal's own page included; **every** framed view
flows, the ↓ manager band with them — but what a flow is *signed* on is a
per-view choice (`FlowSign`): a page that changes only on a keystroke signs
its **rows**, so any edit re-signs and the rebuild re-flows them, while the
manager's details page, the one page that ticks **between** keystrokes (its
runtime advances and its output box tails at the open band's ~30 fps), signs
the **shell it describes** and its flowed top *freezes* in scrollback rather
than purge-rebuilding the screen every frame — anchoring alone used to drop
those rows into no buffer at all, so the conversation ran straight into a
headless output box, `docs/tools/background.md`, `smoke.sh` Phase 105) where the
terminal's own scrolling reads the whole page — and
the four windowed pickers (`/model`, `/login`, `/settings`, `/skills`) are
the same shape now: each render is one **line builder**
(`model_view_lines`/`key_onboarding_lines`/`settings_view_lines`/
`skills_view_lines`, the retired internal `Layout` stacks), its height the
built line count so the reserved rows and the painted rows can never
disagree, flow-eligible like the menus (their top-of-frame `❯` search line
re-flows per keystroke, since a keystroke re-signs the flow) — and, with
`/theme`, `/mascot` and `/spinner`, height-aware: on a terminal too short for
the whole page each builds the family's compact page instead (the first page
that fits, `model_view::first_page_that_fits` — description, preview and
counter yield, then a header, and a `COMPACT_LIST_ROWS` window sits between
reserved `↑`/`↓` slots, `model_compact_list`; `/model`, having no hint row,
keeps its `Model Name:` line in the hint's place; below the compact page the
rungs of `model_view::compact_page` shed down to the search line alone, a
placeholder — no match, still loading — standing in the list's place, so
these pickers never flow on any terminal and their caret seats on the search
line found in the built page (`view_prompt_row`), never a pinned row;
`docs/architecture/view-flow.md` *A page that sheds rows before it flows*, `smoke.sh`
Phase 139), so the search line and the highlighted row stay on screen rather
than flowing away; the
boundary keeps the flowed rows' signature (`Session::flowed_view`) and
answers any mismatch — navigation, resize, close — with the standard purge
rebuild (`repaint_conversation`/`repaint_agent_view` append the flow to the
reflow tail), while scrollback commits pause under an active flow
(`Session::commits_allowed`, the agent-view pattern — a queued turn
dispatching under an open screen-tall menu regenerates from history at
flow-exit instead of tearing the page), `smoke.sh` Phase 85); and the
**project-level `.alter-zero` config layer and the startup review**
(`docs/config/project-config.md` the layer, `docs/config/config-review.md` the review: a
project's own `{root}/.alter-zero/hooks.json` (union-merged after the user
file — `HooksFile::merged`) and `{root}/.alter-zero/mcp.json` + the compat
`{root}/.mcp.json` (first-name-wins ahead of the user file) are read once at
bootstrap — the root being the nearest-`.git` ancestor-or-self, else the cwd,
**except the home directory, which is never a project**
(`trust::is_project_root`: a git-less `~` would make `{root}/.alter-zero`
the user's own config home; a per-file identity guard catches the same
collision under a moved `ALTER_ZERO_CONFIG_DIR`) — and **no hook, the user's
or a project's, and no project MCP server runs until the user has seen it**:
`{config_home}/trust.json` keeps, per file (its **absolute** path —
`config::user_hooks_path` absolutizes a relative `ALTER_ZERO_HOOKS_FILE`),
the trusted hooks themselves (event, matcher, command —
`trust::HookIdentity`, the matcher **exactly as the runner reads it**,
`hooks::constraint`, untrimmed, since ` Bash` matches no tool where `Bash`
fires on every bash call; an untrusted hook whose event and matcher match a
listed one the file no longer has is **changed**, its old command the
review's `was:` line) and a decision per project server pinned to its whole
entry (`trust::server_fingerprint`) beside its `trust::ServerParts` — the
transport, a fingerprint of the command line or URL, the names of its env
variables or headers each over a fingerprint of its value, and **never a
value**, since a token can sit in any of them and `trust.json` is a file
people sync with their dotfiles; what the review's `changed: env
NODE_OPTIONS added, the command line` line is read off
(`ServerParts::changes`). Every decision is applied to the session's copy,
then recorded over `trust.json` **as it is on disk at that moment**
(`trust::update_store`, the boundary's `persist`) — never over the copy read
at startup, which let a second session erase the first's answers — and
**never over a file that will not parse**: the toast says the choice lasts
this session only, and the decisions in the file wait for the typo to be
fixed. The `/trust` era's records (`projects` → root → file → the bytes'
fingerprint) are carried over at startup (`TrustFile::migrate_legacy`): a
file approved at exactly its current bytes keeps its approval, its record
dropped, every other project's kept through each write. When
anything is new or changed the **startup review** opens on the first frame
(`App::config_review` — `app/config_review.rs`, `ui/config_review_view.rs`:
a composer-replacing page in the `/hooks` family, no text entry, the hidden
cursor seated on its `❯`, routed right after the two modals in the keys, the
render, the height and the seat; up to two pages, hooks then servers, each a
checkbox list grouped by file showing **verbatim** what runs, everything
selected by default; Space toggles, Enter confirms, Esc declines, Ctrl+C
quits without answering anything — or, on a review the user asked for from
`/settings`, closes it the pickers' way, `ConfigReview::requested`): a
confirmed hooks page records the selected hooks trusted while the rest stay
off, unrecorded, asked again at the next launch — as is a declined page,
`Continue without trusting` — and a confirmed servers page records each
server enabled or disabled, a declined one (`Disable all`, Esc) all
disabled. Answers apply **live**: `ModelSession::set_hooks_file` rebinds the
trusted share (`trust::trusted_only` per layer), `McpManager::set_approved`
connects or holds (`McpHold::{Review, Declined}`,
`McpServerStatus::AwaitingReview`; a held server never shadows the user's
own same-named one, `mcp::merge_project_scopes`); `SessionStart` is held
(`ModelSession::hold_session_start`) and a `[PROMPT]` waits until the review
closes; and the page **sheds rows rather than flows** — info, then every
item but the highlighted one folded, then a window around it, then its
detail cut, then the title, then a one-row hint — since a flowed page's
purge rebuild would wipe the terminal's own scrollback at startup. After
startup `/hooks` toggles a hook's trust, `/mcp` Enable/Disable on a project
server records the review's decision (never the user file's disabled set),
and turning the `/settings` **Hooks** row on over hooks waiting for trust
opens the hooks page. A malformed `trust.json` fails **closed** (nothing
trusted) with a red toast; skills and agent definitions stay outside the
review (inert markdown whose commands still meet the permission gate); the
pure store is `src/trust.rs`, the boundary load/apply `src/tui/trust.rs`;
`ALTER_ZERO_PROJECT_CONFIG` gates the project layer — `smoke.sh`'s base env
turns it **off** for hermeticity (the skills Phase 36 lesson: the suite's cwd
is a real checkout), and the phases that load a `hooks.json` answer the
hooks page first — while Phase 83 drives both pages, the persistence, a
changed hook and server, the `/hooks` and `/mcp` toggles, the `/settings`
review's Ctrl+C, two sessions answering at once, a malformed store left
alone and a `/trust` approval carried over in temp projects); and the **`Skill`
tool** (Claude Code's skills, `docs/extensions/skills.md`: folders of authored markdown
the model pulls into the conversation on demand — a `<root>/<name>/SKILL.md`
of YAML frontmatter (`name`/`description`, everything else **ignored not
rejected** so an ecosystem skill carrying `allowed-tools:`/`model:` loads
unchanged) over a body, discovered from `.alter-zero/skills`,
`.agents/skills` and `.claude/skills` in **every directory from the cwd up to
the nearest-`.git` project root**, nearest first (Codex's rule for
`.agents/skills` and the `AGENTS.md` walk — `project_doc::doc_chain`, so
launching in `repo/packages/web/src` still finds the package's skills and the
repo's), then the config home's `skills`, `~/.agents/skills` and
`~/.claude/skills`, first root winning a name and a path listed once
(`docs/config/agents-dir.md`; `ALTER_ZERO_SKILLS_DIR` **replaces** the list, the `*_DIR` convention — and
what makes a smoke run hermetic; a `SKILL.md` that won't parse is a toast
naming it, never silence). **Six skills ship in the binary** — `jina-reader` (public webpages and PDFs
through Jina Reader using curl, optional `JINA_API_KEY`, no native fetch tool),
`web-search` (four standard-library Python scripts seeded beside its
`SKILL.md` under `scripts/` and run with `python3` — written without the
executable bit, their path built from the `Base directory` header since a
built-in body cannot use `${…SKILL_DIR}`: `exa_search.py`,
`parallel_search.py` and `tavily_search.py` call each provider's keyless
hosted MCP server through the shared `mcp_http.py`, which each imports from
its own directory and puts on `sys.path` itself so `python3 -I` still finds
it, and `jina_web_search.py` reads DuckDuckGo, Yahoo, Wikipedia, GitHub,
arXiv and Hacker News results pages through Jina Reader (YouTube's answered
too and is deliberately not searched); Exa first,
then Parallel, Tavily and Jina when a free tier refuses, each optional key
sent only to its own provider, a spent quota's payment, sign-up and survey
offers never taken though the provider's limit message reaches the agent
word for word, every result and page printed whole, nothing on stderr but
errors, no `__pycache__` written into the skill's folder, and the scripts'
unit tests left unseeded beside them),
`yt-dlp` (authorized media downloads using the separately installed CLI, no
native tool or download on load), `flaredantic` (`SKILL.md` + `reference.md`
for public localhost tunnels via the external `flare` CLI, Cloudflare for HTTP
by default, deliberate Serveo TCP or Microsoft with anonymous-access and
existing-port checks; tracked sessions, local/public verification and exact-process
cleanup, no native tool/dependency or execution on load), `imagegen` (OpenAI
Codex's image system skill — Apache-2.0, its `LICENSE.txt`, four adapted
`references/*.md` and Codex's two scripts unmodified — driving the native
`imagegen` tool, and the one built-in **withheld from discovery** while that
tool is not offered: always seeded, its seeded folder passed over by where it
is, `llm::skill::withheld_builtin_skills`, `docs/tools/imagegen.md`), and `skill-creator`,
which teaches this format (the frontmatter contract, the roots, how to word a
description that triggers, how to update one without clobbering it), because
the format is *ours*: a model asked for "a skill" without it writes a lone
`my-skill.md` at a root, or an `allowed-tools:` line it expects honoured, and
every such near-miss fails **silently**, the walk reading only
`<root>/<name>/SKILL.md`. Authored in `prompts/skills/<name>/` beside
every other `include_str!`'d markdown (a file there missing from
`BUILTIN_SKILL_FILES` fails `every_authored_built_in_file_is_embedded`, a
script's `test_*` files excepted) and seeded into `{config_home}/skills`
**before** the startup walk (so the session that installed the app can already
use it) the way the agent definitions are — editable, never clobbered, a
deleted file back next launch, the off-switch being `/skills`, which persists,
rather than `rm -rf`, and **kept current while unedited**: every launch syncs
the built-ins (`builtins::sync`, `docs/extensions/builtin-updates.md`) — a copy whose
bytes `prompts/shipped.sha256` lists is one nobody edited and is replaced
with this release's, any other is the user's and is kept, a release that
changed an edited file writing its new version beside it as `<file>.new`
once (each file's base and offer in the seeded directory's
`.alter-zero-builtins.json`; a `.new` the user changed is never touched, and
a `-p` run offers nothing) under an `Edited built-ins` card, committed once
the screen can take it — so **a change to any file under `prompts/skills/`
or `prompts/agents/` appends its new hash to `prompts/shipped.sha256`**
(`every_built_in_file_is_in_the_shipped_history` names the command, and a
line is never removed) — but **never into an `ALTER_ZERO_SKILLS_DIR` override**,
the one place the two seeds differ: that variable says *only these*, and a
built-in skill is a convenience the session works without where a built-in
agent *type* must resolve (`general-purpose` is the `agent` schema's default),
so an `ALTER_ZERO_AGENTS_DIR` override is seeded but nothing more
(`builtins::Reach::SeedOnly` — somebody else's directory, never rewritten).
`skill-creator` is **two files** because the loader's own expansion runs over the body:
a body that documents `${…SKILL_DIR}` has it rewritten out from under it —
the first live run got the same path twice for the sentence naming both
skill-dir spellings — so detail that must survive verbatim lives in the
`reference.md` beside it, which the model **reads** (the multi-file pattern the
skill teaches, demonstrated rather than described), with
`no_built_in_body_carries_a_placeholder_the_loader_would_eat` rendering every
built-in and requiring the body back byte-for-byte. The walk
re-runs at **every turn start**
(`Session::rescan_skills`, beside the `AGENTS.md` refresh): a startup-only
discovery froze the session at what it booted with — a skill you added, or one
the agent had just written *for* you, was invisible until a restart — and the
cost is three `read_dir`s per directory of the walk plus three personal ones
(six at a repo root, nearly all `NotFound`) against a turn about to hit the
network. The
`/settings` **Skills** availability is re-derived **before** the listing (it
gates it, so the other order shipped the listing a turn late), the backend is
rebuilt **only** when the tool set actually flips
(`ModelSession::skills_attached` vs the live verdict — toggling one of five
skills reshapes no request), and the repeated walk's toast is held to once per
file by `skills::unreported_errors`, re-seeded each pass so a file fixed and
re-broken reports again. Only each skill's one-line description rides the context — the
budgeted `<system-reminder>` listing (the reference's 1%-of-window character
budget, descriptions trimmed to an even share and degrading to names-only
rather than **dropping** a skill, since one you can't see is one you can't
invoke) that `context::context_messages_full` composes into the derived
context's one leading `<system-reminder>`, right behind the AGENTS.md
instructions section and in front of everything else, a fixed position
because every section is re-rendered per turn and one that moved would
invalidate the prompt cache behind it —
**one** reminder with a section each for the instructions, the skills and the
subagent types (`reminder::reminder_message` wraps the sections,
`subagents::listing_sections` joining the two listing sections into
`App::listings` beside `App::user_instructions`, `skills::listing_message`
being the skills section wrapped alone for a subagent; `docs/agents/subagents.md`),
since they are one kind of thing (what this session tells the model about
itself that the tool schemas don't name) and a second fragment would be a
second place the cached prefix can shift.
A call resolves through the **`ToolOutcome::context` two-text split the ask
tool already had** rather than a parallel mechanism: `output` is the whole
visible surface — `● Skill(dataviz)` over one green `⎿ Successfully loaded
skill` — while `context` is the rendered body (its `Base directory` header,
`${…SKILL_DIR}` expansion, 100 KiB cap — and **nothing else**: the schema is
`{"skill": "<name>"}` alone, the reference's optional `args` string and the
`$ARGUMENTS`/`$1`…`$9` substitution pass it fed deliberately retired, since
that pass rewrote the body's own prose (it is what forced `skill-creator`
into two files), nothing but the model's own guess ever supplied it — a `$name`
mention is plain text carrying no parameter — and a schema parameter is one
the model weighs and fills on every call; a resumed rollout's older
`{"skill": …, "args": …}` still loads, serde ignoring the unknown field),
so the green `ToolAnswered` path, `ToolCall::context_output`,
the context replay, the rollout round-trip and Ctrl+D all come for free;
Ctrl+O keeps the one line too (the transcript is what *happened*, Ctrl+D what
was *sent* — the rule every other two-text call follows), and the replay
reconstructs `{"skill": "<name>"}` from the summary, which for this tool
**is** the name, since a validating provider rejects the `{}` an unmapped
tool would have sent. The short spec tells the model to load each skill once
while its instructions remain in context; `LoadedSkills`, seeded from each
agent's incoming skill call/body-result pairs and updated after successful
loads, enforces this with an "already loaded" result and no body reread.
Directory identity covers aliases and hook rewrites; deriving it from context
preserves loads across turns/resumes while allowing reload after the body is
compacted, cleared or backtracked away (`docs/extensions/skills.md`). Nothing runs, so no
permission prompt is raised — the body's own `bash` calls still meet it, and
the call *does* meet the lifecycle
hooks like any other (`{"matcher": "Skill"}` selects it —
`hooks::claude_code_alias`). Subagents carry the tool **and its listing** —
`subagent_skill_reminder` pushes the `<system-reminder>` right after the
launch prompt, since a side agent starts on a fresh context and a spec whose
own description points at a reminder that isn't there is the same
listing/tool mismatch in mirror; the
`/settings` **Skills** row (unavailable when none loaded) and
`ALTER_ZERO_SKILLS` gate it — as does **Tools**, since the spec rides the tool
set: `SessionSettings::skills_offered` is the one gate the listing and the
tool set share (`skills_active` stays the row's own value, which Tools must
not rewrite), because a `<system-reminder>` naming a tool the request never
carries is a dead end the model spends a round hunting for; the tools-free
`/compact` turn carries no listing for the same reason;
`$<skill-name>` needs no code — the mention submits as
plain text and the Skill tool's own description tells the model a `$<name>`
mention is a load request unless its instructions are already in context
(verified live —
`live_dollar_mention_loads_the_mentioned_skill`), the composer's **`$`
mention picker** (`docs/input/skill-mentions.md`) completing one in place with
Tab/Enter, and the offline `skills`
scenario answers `$dataviz` mentions beside its "skill" cue so the demo and
the smoke suite drive the round trip with no network; the offline `skills` scenario drives the cell
through the real formatters, `smoke.sh` Phases 76, 78 and 79 — 78 planting
a `SKILL.md` mid-session and proving the next turn's Ctrl+D already lists it,
79 driving the `$` band end to end);
and the **`/skills`
menu** (the fifth composer-replacing inline picker and deliberately the
`/settings` menu's **twin** rather than a new shape — same frame, same `❯`
type-to-search, same aligned `{label}  {value}` column with the same two-tone
colouring, same `(n/total)` counter, same Enter/Space grammar — under the
header `/hooks` and `/mcp` open on: the `Skills` title in the pages' title
dress over a dim `{n} skills · {k} enabled` count of what is **installed**
(never the search, which the counter already follows; `enabled_count` counts
over the discovered skills, since the off-set keeps names not installed
here), over one row per discovered skill instead of one per knob, each value
led by the `/login` rows' mark (`✔ enabled` with only the check green,
`◯ disabled` dim, the word `…`-cutting before the mark does), the skill's
**own description** as the line under the list so the picker doubles as the
browser that answers "what is this skill for?"; two notes `/settings` has no
need of: a session-off note **in the header** when the **Skills** row is down
(a row only when shown, wrapped, so the search line's row is found in the
built page — `view_prompt_row` — and never over an empty catalog, where that
row is unavailable and its advice refused) and an empty list that **names the
roots** (`No skills found. Add one at:` over
`~/.claude/skills/<name>/SKILL.md`), since "why isn't my skill here?" is an
empty list's only question. On a terminal too short for that page it builds
a **compact** one instead — the `/theme` picker's, codex's order of what
yields (`skills_view_lines(app, width, height)` taking the first page that
fits): the description goes first — cut to one row on a terminal just
short of the wrapped one (`Description::OneRow`, since a wrapped description
moves the page's height with the selection and the page used to flip between
whole and compact as ↑/↓ crossed a long one), then gone with the counter —
then the header (title, count and note together), leaving the search line, a
`COMPACT_LIST_ROWS` (3) window between the reserved `↑`/`↓` slots
(`model_compact_list`, the compact pages' shared body) and the hint, with
the value column sized off
every listed row so it holds still as the window scrolls, since
bottom-anchoring the whole page flowed the search line and the top of the
list into scrollback and could hide the row Enter would toggle; a list with
nothing to choose drops only its header. A toggle
holds in **two** places — the skill leaves the `<system-reminder>` listing
*and* `SkillRegistry::find` refuses it, so a model that remembers the name
from an earlier turn gets the recoverable "unknown skill" rather than
loading what the user turned off — while `snapshot` still returns it (the
menu must show a disabled skill or you could never turn it back on), which
is why the registry answers two questions: `is_empty` (was anything
**found**? the `/settings` row's availability) and `has_enabled` (is
anything **on**? whether the tool is offered), so turning every skill off
withdraws the tool exactly as having none installed does — and that
withdrawal is why a toggle rebuilds the backend, the shared handle already
carrying the change to the executor and the listing but the *tool set* being
decided when `with_skills` runs. It persists **per project** in
`{config_home}/skills.json` (`{"projects": {"/abs/cwd": {"disabled":
["haiku-writer"]}}}` — `permissions.json`'s shape, read-modify-write,
best-effort, an empty set **dropping** the entry so the file stays a diff
from everything-on, and a disabled name not installed here **kept** rather
than pruned since the same file serves a checkout elsewhere), because skill
relevance is project-specific while the `/settings` **Skills** row is
already the session-wide switch; `smoke.sh` Phase 77 drives the palette
entry, the rows, a toggle and its persistence across a restart, Phase 77b the
compact pages on 14 and 11 rows); and the **Ctrl+O
performance work** (the incrementally-built, boundary-warmed transcript cache
and the atomic queued overlay switch, so the transcript opens instantly on a
big resumed session with no blank alt screen / kitty cursor-trail streak) in
`docs/rendering/tool-view-performance.md`; and the **overlay repaint fix** (the two
full-screen views are **copyable while a turn runs**: a terminal drops a mouse
selection the moment the cells under it are rewritten, and `draw_overlay` used
to re-serialize **every cell** of the alternate screen on every frame — up to
120 a second, since each reply event schedules one, floored at ~31 by the
status animation's clock chain — so text in Ctrl+O / Ctrl+D could not be
selected until the turn finished. It now **diffs against the frame already on
the screen** (`term::overlay_paint` → `OverlayPaint::{Unchanged,Diff,Full}`,
the pure sibling of the inline `paint_frame`'s `prev.diff(buf)`, over its own
`overlay_prev` baseline — `prev` describes a *different* screen and the
entry/exit paths clear it) and an **unchanged frame emits nothing at all**: no cells, and no synchronized-update
or cursor-move escapes either, so a still page is silence on the wire. The
baseline drops on every entry (the queued `Clear(All)` blanks the screen),
every exit, every `resized` (**unconditionally** — the area check alone is not
enough: a resize burst can coalesce into one frame and land back on the recorded
area while the emulator clipped and regrew the screen in between, stranding
stale rows); `Buffer::diff` skips wide-glyph shadows
itself, so the diff path inherits `visible_cells`' rule rather than reopening
the table tear. Beside it — a CPU saving, **not** part of the copy fix, since a
re-armed frame over an unchanged page now writes nothing anyway — the draw tick
stops **re-arming** the 32 ms chain under an overlay
(`App::wants_animation_frames` → `View::is_overlay`): every thing it animates is
inline (`tool_full_body` pins `pulse = None`, `TranscriptSig` has no clock, and
the elapsed-bearing `shell_running_line`/`running_command_lines` are
`src/ui/live.rs`-only), every event source already schedules its own frame, and
the chain re-seeds on the first draw after the return. What pauses is the agent
roster's runtime/linger bookkeeping — recomputed from absolute `Instant`s, so
deferred rather than lost, and invisible under an overlay anyway. Measured with `tmux pipe-pane` over three seconds of an active turn:
**316 KB → 0 B** for Ctrl+D, **389 KB → 0 B** for Ctrl+O, the inline control
unchanged at 4.5 KB. Ctrl+D is provably still (its `ContextSig` carries no
streaming state, so it is zero for the whole turn); a scrolled-back Ctrl+O
writes **only the cells that moved** — zero when the frontier is off-screen,
else a few hundred bytes a second of the growing line's own words landing on
the one row they belong to, every other row untouched; and a Ctrl+O pinned to
the bottom still tail-follows, which is what follow is *for* — a new row shifts
the window and costs the selection, ↑ / PageUp / Home disengages it and the page
holds still. `smoke.sh` Phase 94 measures the silence **and** that the chain
re-seeds on the return, since a chain left broken would freeze the inline timer
for the rest of the turn) in `docs/architecture/overlay-repaint.md`; and **`/compact` + auto-compact** (codex's
context compaction, ported append-only: a summarization turn streams the
model's handoff summary invisibly into `App::compact_buffer`,
`finish_compact` appends a `HistoryItem::Compaction` marker — the transcript,
recorder, checkpoint keys, and backtrack all untouched — and
`context::context_messages` derives codex's compacted shape from the *last*
marker: the 20k-approx-token budget of recent user texts and hook notes +
the `SUMMARY_PREFIX\n{summary}` bridge in place of everything before it, the
`● Context compacted · {before} → {after} tokens` cell the visible record;
with the model's **context window** known — `/v1/models` `context_length`
via `ModelEntry::context`, persisted in `config.json`, overridable via
`ALTER_ZERO_CONTEXT_WINDOW` — the footer shows a `{used}/{window} ({pct}%)`
gauge (the last usage frame's `input` plus the calibrated estimate of what
joined since, read at the loop bottom so a paste or a tool's output shows
before the next request; a compaction, rewind or `/resume` moves that count
by the estimate of the change, keeping the provider's own count of what
rides every request; before any frame the estimate, the tool schemas'
included — `tokens::ContextMeter`,
`docs/context/token-estimate.md`; **inside an agent
session view it is the viewed agent's own** — `AgentRun::context_used` /
`App::context_gauge`, `docs/agents/agent-context-gauge.md`) and the conversation
**compacts in the background** — **`docs/context/background-compaction.md`**: past a
start line (the ceiling less 60k, or half the room the cycle had) a running
turn's round top — measuring from the footer gauge it was spawned with
until its first usage frame (`CompactionSlot::set_baseline`), the cycle start
read off the last marker's `after` — sends `StreamEvent::CompactionStart` and
goes on, the boundary notes the job's `start = history.len()` where the
event lands (the channel is FIFO) and writes the summary on
`compact_backend`'s tools-free
one-off on a worker of its own (`tui::workers::spawn_background_compaction`,
the stream folded by the pure `compaction::SummaryStream`), held until the
**ceiling** (the window less the larger of 15% and 16k —
`compaction::ceiling`, which `auto_compact_threshold` and the `/context`
reserve read), where the round top sends `CompactionSwap` and the boundary
appends the marker (`Compaction::kept` — the items recorded since the start,
a count back from the marker so a rollout reader that skips a record ahead of
them still keeps them, verbatim, everything before them summarized — and
`background`, the cell's `· background`), commits the cell in place and
answers through the shared
`compaction::CompactionSlot` (the `SteerQueue` shape) with the context
re-derived from history, which the turn rebuilds its list from
(`RoundOutcome::Compacted`) — waiting (`CompactionWaiting`, the status verb
`Compacting…`) only for a summary still unwritten; between turns the loop
bottom's `Session::tick_background_compaction` starts one past the start
line and lands one held, so no compaction turn ever blocks a message; a job
dies with its conversation's **epoch** (`App::history_epoch`, bumped by
`/clear`, `/resume` and a backtrack — never the render generation; the slot
is let go of with it) or its start cut back, a job whose start an Esc's
swapped channel dropped is let go of at the idle loop bottom
(`CompactionSlot::drop_unknown`), two failures a cycle stop starts, a swap
that leaves the context still past its ceiling is summarized once more, the
tail included, and a second stops them for the rest of the turn
(`MAX_PAST_LANDINGS`, `CompactionSlot::futile` — the old trigger's one
attempt per turn, without which a window the system prompt and tools alone
fill compacts for ever), and **a subagent compacts the same way on its own
thread** — its conversation of record being its own message list, which its
thread **splices** at its ceiling (`llm::compaction::AgentCompaction`, the
summary on a tools-free run of the agent loop beside it, its window the
gauge's rule read off the slot, `CompactionSlot::configure_pinned`/
`agent_window`), its transcript recording the marker from
`StreamEvent::CompactionLanded` and the summary's billing from
`CompactionUsage` — and Phases 51, 171, 172 and 173 drive it between and
inside turns and in a subagent's session view, `tests/headless.rs` holding
the swapped request to the one the next turn derives and a subagent past its
window to finishing) in
`docs/context/compact.md`; and
the **`/settings` menu** (`docs/config/settings.md`: the knobs that were only ever
`ALTER_ZERO_*` environment variables — plus a hard-coded `retry::MAX_RETRIES`,
a hard-coded `agent::MAX_TOOL_ITERATIONS`, and an always-on auto-compaction —
made *visible and changeable mid-session*
in the `/model` picker's inline frame, the third composer-replacing picker:
twenty-two rows (**Hide thinking**, **Verbose output** — **off** by default,
so a run of reads, searches, listings and shell commands folds into one
collapsed line, `docs/tools/tool-groups.md` —, **Show images**, **Image width**,
**Auto-resize images** — the three from `docs/rendering/images.md` — **Animate
mascot** — the banner mascot's idle animation, read by the frame that poses
the banner, `docs/screen/mascot-animation.md` — **Error retry**,
**Tools**, **Permission
mode**, **Checkpoints**, **Auto compact**, **Project docs**, **Hooks**,
**Skills**, **MCP** — the session-wide switch over the `/mcp` servers, on
until a directory turns it off: off stops every server
(`McpManager::set_active`, each `◯ off`, nothing connecting whoever asks)
while each keeps its own `/mcp` on/off, so on brings back exactly the ones
that were enabled; `/mcp` still opens under a red off-note, the review's
servers page waits until MCP is on, and `ALTER_ZERO_MCP` seeds the row
instead of removing the manager, `docs/extensions/mcp.md` —, **Image generation** —
the `imagegen` tool and its skill, on until a directory turns it off,
unavailable without a ChatGPT Codex sign-in and saying so, seeded by
`ALTER_ZERO_IMAGEGEN`, `docs/tools/imagegen.md` —, **Temperature**,
**Max tool calls** — whose `0` default means *no limit*, since a cap that
trips mid-task abandons the work half-done and Esc is already the stop
button; it counts the **calls**, not the rounds, because a round can be a
whole parallel batch, and a round the budget can only partly afford is
clamped rather than refused whole; **Ask timeout** — how long an
`AskUserQuestion` question waits on an idle user before the agent goes on
without an answer, `5m`/**`10m`**/`20m`/`30m`/`1h`/`never`, `docs/tools/ask.md`;
**Show tips** — the spinner tip,
`docs/screen/tips.md`, persisted **per user** in `tips.json` beside the walk's
position rather than in `settings.json`; **Update check** — the once-a-day
newer-release check, `docs/distribution/update.md`: one `HEAD` of the repository's
`/releases/latest` per UTC day, the tag read off the redirect it lands on (no
API, no body, no install id — the `alter-zero/{version}` user agent and
nothing else), the attempt's day recorded **at the spawn** so a dead network
costs one request a day and nothing the user sees, the answer kept in the
per-**user** `update.json` beside `telemetry.json` (`enabled`,
`last_check_day`, `latest`, `notice_day`), and a newer release announced
**once a day** through the `ui::update_notice_lines` card — the telemetry
card's own frame, `ui::notice_card_lines`, naming the release page, `alter-zero
update` — or, for a binary a package manager unpacked under `node_modules`,
that manager's own command (`update::package_manager` over `current_exe()`,
`docs/distribution/npm.md`) — and the off switch — committed after the first frame and **never
inside a reply** (a result landing mid-turn waits in
`Session::update_notice_pending` for the idle loop bottom, invariant 4), off
with the row or `ALTER_ZERO_UPDATE_CHECK=0` (which withdraws the row, the
Telemetry rule), `ALTER_ZERO_UPDATE_URL` pointing a fork or `smoke.sh`
Phase 116's stand-in `release_server.py` at another repository root; and the
**`alter-zero update` subcommand** (`cli::Cli::Update` → `tui::update_cli`,
routed at the pre-TUI boundary like `mcp`) doing the install: the same
`HEAD`, then `install.sh` fetched **to a temp file**, never piped (`sh` on an
empty pipe exits 0) and shape-checked before it runs, with
`ALTER_ZERO_INSTALL_DIR` = the running binary's own directory,
`ALTER_ZERO_VERSION` = the tag just resolved and `ALTER_ZERO_INSTALL_BASE_URL`
= the same repository, refusing a `target/{debug,release}` binary (a checkout
to `git pull`, not an install to overwrite) and a package manager's install
(named with its command — the manager would put its own copy back) and running regardless of
`ALTER_ZERO_UPDATE_CHECK=0`, since an explicit command is the user's own
request; and **Telemetry** — the anonymous daily
usage ping, `docs/distribution/telemetry.md`: one `POST` a day per install carrying seven
fields (a payload version, a random 128-bit install id, the app version, the
OS, the architecture, on Linux the distribution's os-release `ID`, and that
platform's own version — `VERSION_ID` on Linux, macOS's `ProductVersion` read
straight out of `SystemVersion.plist` rather than through `sw_vers`, absent
for a rolling release and on Windows; never a display name, never a build id,
and never a prompt, a path, a model name or a key), the
**country** noted by the collector at the edge from the connection and never
the address, sent *after* the first frame — and again at any **turn start** that
opens a new UTC day, so a session left open across midnight still counts,
bounded to one attempt per day per session so a refusing collector is never
retried per turn, **and once more on the first launch after an update**,
whatever the day, since the version is one of the fields (`last_ping_version`
recorded beside `last_ping_day`, `telemetry::should_ping` keyed on both; the
collector's `(day, id)` row is an upsert, so that ping moves the install onto
its new version instead of being dropped with a `204` — the "updated but the
dashboard still says 0.1.0" bug had both halves) — on a detached worker whose
only report is the delivered day and version (`telemetry::Delivery`), which
the **loop** records (the worker never
writes the file) in `telemetry.json` — its own per-**user** file beside the
install id, the one row not in `settings.json`, since an opt-out that applied
to one directory would be a surprise — disclosed once under the banner through
the themed, wrapped `ui::telemetry_notice_lines` card and stated in full in the root
**`TELEMETRY.md`** — the user-facing half (what leaves a machine, the three
off switches, what the server keeps, how to verify it), which the README
deliberately does not duplicate and which moves whenever `docs/distribution/telemetry.md`
does — every path to a ping routed through the one
`Session::telemetry_tick` so the notice is committed **before** any send (the
`/settings` path having shipped a ping with `notice_shown: false` when the two
call sites each had to remember), off with the row,
`ALTER_ZERO_TELEMETRY=0` or `DO_NOT_TRACK=1` (which outranks it) — a
forbidding environment **withdrawing the row** rather than seeding it, alone
among the overrides, since a row that cycles back on is not an opt-out — and off
outright without a config home (nowhere to keep an id, and a fresh one per
launch would count one person as many); the collector is the Cloudflare
Worker + D1 in `telemetry/`, tested with `node --test`, validating every field
(and still accepting payload `v1`, so bumping the shape never stops counting
an install that has not updated) and serving a users-per-day / per-country /
per-platform (`ubuntu 24.04`, `macos 15.3.1`) dashboard at `/`; `smoke.sh` runs
every phase with `ALTER_ZERO_TELEMETRY=0` and Phase 115 drives the whole loop
against a local stub)
of `{label}  {value}` in an aligned column, under a `Settings` title and a
dim subtitle and shown five at a time over a `(n/total)` counter, the
highlighted row's description, and a `Type to search · Enter/Space to change ·
Esc to cancel` hint — on a terminal too short for that page, the family's
**compact** page instead (`settings_view_lines(app, width, height)`, the
first page that fits: a long description cut to one row, then the description
and the counter gone and a `COMPACT_LIST_ROWS` window between the reserved
`↑`/`↓` slots under the header, then without it, the value column sized off
every listed row so it holds still,
`docs/architecture/view-flow.md`, `smoke.sh` Phase 139); every value **cycles** — there is no free-text field, so
Enter and Space mean the same thing on every row and Space never reaches the
type-to-search (which matches the label *and* the description, so `agents.md`
finds **Project docs**). The pure model is `settings::SessionSettings` +
`SettingKey`; the rows are **derived, never stored** (`App::setting_rows`),
so the value column can't drift from what the session is doing, and
**Permission mode** is a second door onto `App::permission_mode` — cycling it
returns the existing `Action::SetPermissionMode` so Shift+Tab's whole path (the
gate, the covered-request sweep, the per-project persist) still runs. A knob
the host can't serve is **unavailable** — `SettingAvailability`, injected at
the boundary like the clock: it renders `false (unavailable)`, refuses to
cycle with an explanatory toast, and is never persisted. Everything else
returns `Action::SettingChanged(key)` and `tui::settings::Session::apply_setting`
does the work: **Tools**/**Error retry**/**Temperature**/**Max tool calls**
rebuild the backend (`ModelSession::set_tools`/`set_max_retries`/
`set_temperature`/`set_max_tool_calls` — the `/model` switch's full-attachment
rebuild, carrying the active thinking mode forward; the retry budget and the
tool-round ceiling ride `LlmBackend::with_max_retries`/`with_max_tool_calls`
into every round, a subagent's included), **Checkpoints** flips `CheckpointStore::set_enabled`
(which can only ever turn a *capable* store on or off), **Project docs**
reloads or drops `App::user_instructions` at once, **Telemetry** writes its
own `telemetry.json` and sends today's ping if none has gone yet
(`Session::apply_telemetry_setting`, skipping the `settings.json` write), and **Hide thinking** /
**Auto compact** need nothing — they are read where they are used
(`tui::stream`'s `ThinkingStart` arm, and `App::compaction_window`, which the
loop bottom configures the turn's compaction slot from), so there is no
second copy to drift. It persists to its own
`~/.alter-zero/settings.json` — beside `config.json` and `permissions.json`,
one file per feature that owns it — **per working directory**
(`settings::SettingsFile`, `docs/config/per-directory-state.md`: one entry per cwd
under `projects`, each a **diff from the defaults** so only what the user
changed reaches the wire, over the file's top-level keys — the seed a
directory with no entry starts from, and the whole of a pre-directory file),
written as a **read-modify-write** over the file itself (the directory's
entry re-read, `SessionSettings::copy_value` moving across only the cycled
key, `SettingsFile::record_value`) so an `ALTER_ZERO_*` override merged in at
startup can never *stick*: the environment wins for the run, per setting,
and only the row the user actually cycled is saved. **Checkpoints** default
to `false` — a whole-cwd snapshot before the first frame, so a directory opts
in — while **Hooks** default to `true`: each hook, the user's or a
project's, runs once it is trusted in the startup review, and a directory
opts out. The `/model` selection is per directory the same way
(`llm::settings::Settings`'s `projects` map over the top-level **last**
selection, which a directory launched in for the first time adopts and pins
as its own at startup — `ModelSession::resolve` via `config::adopt_selection`
— so a switch elsewhere never moves it; `switch_to` records the directory's
entry *and* the last selection, `persist` only the directory's own pair) — **and
the session's own on top of that** (`docs/sessions/session-model.md`: the rollout
gains an append-only `model` record — `llm::settings::ModelSelection`, the
`config.json` entry's own shape — written with the file, on every `/model`
pick, Ctrl+T cycle and probe answer, the newest winning
(`session::parse_model`, the `parse_checkpoints` sidecar's twin), that
`/resume`, `--resume` and `--continue` all hand to `ModelSession::restore`
through the one `Session::restore_session_model` — a `/model` switch minus
the `config.json` write, an `ALTER_ZERO_MODEL`/`ALTER_ZERO_PROVIDER` pin
outranking it (`llm::settings::env_outranks`, the startup precedence asked
again), a provider this machine has no key for keeping the current model
under a red `Can't resume on …` toast and leaving the record alone — so the
directory's entry is only what a *new* session starts on, and two instances
in one directory each keep, and each resume, their own model; `smoke.sh`
Phase 118) — and so are the **`/mascot` and `/spinner` looks** (`mascot.json`/`spinner.json` each gaining `config.json`'s `projects` map over the last choice, a directory pinning that last at its first launch and a choice made in it becoming its entry *and* the last, through one pure `app::LookFile<T>` shared by the two twin catalogs via the `app::Look` trait — `tui::config::adopt_look` at bootstrap, `save_look` from the pickers' Enter, `docs/config/per-directory-state.md`, `smoke.sh` Phase 114).

**Image generation** (`docs/tools/imagegen.md`): with the **ChatGPT Codex sign-in
stored** — the `chatgpt_codex` provider's own token variable resolving
(`ProvidersFile::signed_in_with`, never the generic `ALTER_ZERO_API_KEY`) —
every real backend is offered the **`imagegen`** tool, whatever provider the
session runs on: Codex's client-side `image_gen.imagegen` as a plain function,
`prompt` + `transparent_background` + `referenced_image_paths` (≤5) or
`num_last_images_to_include` (1–5, the bounds stated in the schema; never
beside paths, an empty list naming none), the way to name a picture with no
file — an MCP tool's: the newest
`n` image parts of the request the model wrote the call against, oldest
first, a repeat counted twice, sent as the conversation's own copies
(`imagegen::ConversationImages`, recorded by the lead's and a subagent's
round closure in `llm::backend` for the executor to read, so a call never
sees a picture its own round just added; fewer than asked refused before
anything is sent), no size, quality or `n` (the request sends `auto` and
`auto`, the backend choosing); the model
is `gpt-image-2.6-sunburst` (`IMAGE_MODEL`) — a backend refusing it by name
(a 400/404/422 whose error's `param` is `model`, whose code names an unknown
model, or whose message names it, `refuses_model`) is asked once more with
`gpt-image-2`
(`FALLBACK_IMAGE_MODEL`, `with_model_fallback` around the retries; such a
refusal bills nothing, an Esc while it comes back sends nothing more, and the
older model failing too fails with both answers, `ImagegenError::FellBack`)
and the model's note saying what made the picture (`Made::note`), the cell
a dim `⎿ Made with gpt-image-2 (Images 2.6 not available)` row
(`Made::cell_note` → `ToolOutcome::note`, which `run_agent` raises as the
call's `StreamEvent::ToolNote` provenance row) — unless
`ALTER_ZERO_IMAGEGEN_MODEL` names another for the run (`ImagegenSetup::model`,
read at bootstrap), whose refusal stands; tried live, the backend took the
2.6 model. The pure core is `src/llm/imagegen/` —
the spec, the checked arguments (unknown ones refused by name, Codex's
`deny_unknown_fields`), the
typed body (a `BodySource`, references as the session's shared
`AttachmentUrl` encodings, an edit's body streamed), the fact line
`Generated image (PNG, WxH, size) saved to {path}` (`format_generated` /
`generated_image`), Codex's note to the model, the failure wording (a 429
`usage_limit_reached` with its reset, `chatgpt::auth_advice` for 401/403 beside
the endpoint's own words) and `scan.rs`, which streams the answer's first
`b64_json` through a push base64 decoder straight into a staging file and
passes over the rest, so no metadata fails a call already billed — kilobytes
whatever the image weighs (`tests/image_generation_memory.rs`). The tool's
description is short (the craft is the skill's, listed whenever the tool is).
`run_imagegen` mints through `chatgpt::authorize` (a Free plan refused
before any request), sends the bearer, `extra_headers`, the account and a
fresh `x-codex-image-turn-id` (no `version`: Codex sends none) to
`{api_base}/images/generations|edits` on a worker the tool thread abandons
on Esc (`llm::off_thread`, moved out of the MCP manager; a worker that dies
is a failure, never an interrupt), retries an unreached host or a 5xx twice
— never a connection lost after the request went out, which may already be
billed — and saves to `{config_home}/generated_images/{session}/N.png` by the
paste folder's numbering. The picture rides the next request held to the
`read` tool's attachment cap: one past it is sent as a copy shrunk until it
fits (`images::fitted_attachment_data_url`), kept in `.attachments/` beside
it so the encoder sends the same copy on every later turn, a restart
included, decoded from the file with no throwaway encoding
(`tests/image_fit_memory.rs`); a vision-less model gets no picture, and the
round sends the `[image omitted: …]` note the replay sends
(`ToolOutcome::image_withheld`), so the cached prefix holds. The executor arm is
`RealToolExecutor::with_imagegen`, the backend's `with_imagegen` (subagents
through their `tools:` — `ImageGen`), the boundary's
`ModelSession::refresh_imagegen` at each turn start (the `skills_attached`
pattern, the shared `ChatGptSignin` handle kept current by `/login` saves and
provider reloads); a `read`'s three hardcoded places now take the generated
image too (`tools::attachment_note`/`recorded_attachment`,
`ui::image::tool_image`), the cell shows the facts over `Saved to ~/…`
linked, and a running call counts `Generating image… (Ns)`.
The `/settings` **Image generation** row (per directory, on by default,
unavailable without the sign-in, its toast saying how to sign in) gates tool
and skill, `ALTER_ZERO_IMAGEGEN` seeding it for a run, and a `/login` save
turns both on at once; `tests/headless.rs` draws from a stand-in Chat
Completions provider with the sign-in beside it, and `smoke.sh` Phase 168
drives it against a stub ChatGPT backend.

**herdr support** (`docs/cli/herdr.md`): inside a [herdr](https://herdr.dev)
pane (`HERDR_ENV` exactly `1` + `HERDR_PANE_ID` + `HERDR_SOCKET_PATH`, read by
the pure `herdr::pane`) the app is its own status authority — herdr has no
screen rules for it and a third-party agent cannot ship any, so it
self-reports over herdr's socket. The state is **derived, never tracked**:
`herdr::activity(&App)` at every loop bottom (after the recorder's sync, so the
first message's report names the file it created, and after the turn end
dispatched what follows, so chained turns never report a false idle —
herdr's "finished" toast) feeds `herdr::Tracker`, which ranks it — `blocked`
while `App::modal_open` (the prompt in one line, file paths by the path
display rule, control characters folded, 80 characters) or the startup
review waits (`Trust hooks: Stop, PreToolUse · bash`, `Enable MCP servers:
github`), `working` while a
turn is in flight, `blocked` on a **failed turn** (`Turn failed: {error}`,
held via `Tracker::fail` from `tui::stream`'s `Error` arm until a turn starts
or the history generation moves — idle there would be herdr's "finished" for
work that died half done), `working` while **any subagent is busy**
(`herdr::agent_busy`: running, or settled with a steered message or a Tab
follow-up queued — deliberately unlike herdr's newest Grok/agy rule; a
subagent always finishes and its result starts the next turn — while
background shells never count), `idle` otherwise — and answers a report only
when the state, its message or the session changed. Every
`pane.report_agent` line carries the state and `resume_argv`: `alter-zero
--resume {id}` once the conversation has a file, `alter-zero` alone before
and after a `/clear` (nothing short of a release clears a command herdr
holds, so the bare one is what keeps a herdr restart from reopening a cleared
conversation), offered only when `argv[0]`'s basename is on `PATH` and
validated by `herdr::resume_argv` against herdr's own rules, since an invalid
command takes the state down with it; no `agent_session_id` (herdr keeps one
only from its own integrations). `seq` is microseconds stepping past the last
(`herdr::next_seq`) because herdr drops anything not above a pane's
high-water mark for the pane's lifetime. The worker is the library's
`herdr::Reporter` — one detached thread over a single slot (newest report
only, one request at a time, 500 ms bounds, a fresh `seq` per send,
`Timing::resend_after`'s 1 s… backoff and 30 s keepalive, since herdr never
expires a self-reported state and its live upgrade drops a third-party one),
`herdr::send` writing only to a socket this user owns (lstat, never through a
symlink), the release last in `shutdown` with a 400 ms bound and on `Drop` —
tested against real sockets; `tui::herdr` is the thin glue. **Nothing the
session starts gets `HERDR_PANE_ID`** — the pty sessions
(`pty::spawn::FOREIGN_TERMINAL_VARS`), every pipe-run child
(`subprocess::command_in`: `!`, hooks, the `bash` pipe fallback) and MCP
stdio servers — because a nested official integration's session report makes
it the pane's owner and herdr then drops every alter-zero report for the
pane's life; `HERDR_ENV` stays, since herdr's agent skill stops without it
(herdr's popups get the same environment). A pane's **pictures** owe nothing
to the reports: herdr's environment names no graphics protocol, so the
startup read asks the terminal (`term::query`, `docs/rendering/images.md` *Asking the
terminal*) and herdr's libghostty answers `OK` (`docs/cli/herdr.md` *Pictures in
a pane*), which `ALTER_ZERO_HERDR` does not touch. A pane's **links** owe
nothing to them either: its own `TERM_PROGRAM=herdr` is on the list of
terminals that open a hyperlink, so a labelled link is its label alone
there (`docs/cli/herdr.md` *Links in a pane*). `ALTER_ZERO_HERDR=0`
turns the reporting off; `smoke.sh` Phase 132 drives it against a stub
socket (a failed turn through the real backend and a refusing stub provider)
and the fixture unsets every `HERDR_*` variable.

**Plugins** (`docs/extensions/plugins.md`): the user adds **marketplaces** — a GitHub
`owner/repo`, a git URL (both pinned with `@ref`/`#ref`), or a directory read
in place — and installs the plugins they list, from the composer-replacing
**`/plugins` page** or the **`alter-zero plugin …`** subcommands (Claude
Code's verbs with codex's `rm` and an `upgrade`; `cli::PluginCli`,
`tui::plugin_cli`, `tests/plugin_cli.rs`). Two more are **found** rather
than added, where Codex finds them (`docs/config/agents-dir.md`,
`plugins::find_marketplaces`): `~/.agents/plugins/marketplace.json`, and the
working directory's catalog or else its project root's. Each is listed after
the added ones on a tab of its own (`found in this project, not added`, no
Ctrl+R), in the CLI's listings too, and never installed. Installing a plugin
it offers adds it first (`PluginStore::install_found`, taken back if the
install fails), since a directory's plugins load in place. An added
marketplace keeps its name over the home folder's, and the home folder's over
the project's; one that cannot be offered under its own name is listed under
where it was found (`this project`, a label no marketplace name can be) with
the reason (`smoke.sh` Phase 165). Three formats install the same
way, read by the first manifest a directory has (`plugins::manifest`): a root
`plugin.json` naming the **Agent Plugins 1.0.0** schema (agent-plugins.org)
— a **closed** document read strictly, its skills only at
`skills/<name>/SKILL.md` and its servers only in a closed `mcp.json` whose
`${PLUGIN_ROOT}`/`${PLUGIN_DATA}` are expanded once and nothing else
(`McpServerEntry::literal`), its own extensions under
`io.github.linuztx.alter-zero` — then `.codex-plugin/plugin.json`, then
`.claude-plugin/plugin.json` (or none at all), both read leniently, with
Claude Code's default locations (`skills/`, `commands/**.md`, `agents/**.md`,
`hooks/hooks.json`, `.mcp.json`) and `${CLAUDE_PLUGIN_ROOT}`/`DATA`. A
catalog is `.agents/plugins/marketplace.json` (codex) or
`.claude-plugin/marketplace.json`, and a plugin directory with neither is a
marketplace of one — its name a plain one, since it becomes a directory (a
manifest naming itself `../../.ssh` is refused before any path is made), a
nameless one named after its repository; the names Claude Code and codex
reserve for their own catalogs come only from `github.com/anthropics/` and
`github.com/openai/` (`marketplace::check_reserved`); an entry's source is a
relative path, `github`, `url` or `git-subdir` (a sparse, shallow fetch of
one commit — `plugins::git`, run detached with no prompt and a cancel, its
`ref`/`sha` read as a branch, tag or commit and never as an option), never
`npm`/archives/commands. A plugin of a marketplace **kept in a directory
loads in place** (Claude Code's rule — no copy, no update; the registry
records its folder, which an uninstall never touches); a git marketplace's
plugins are copied under `installed/`. What a
plugin adds keeps its plugin's name: skills and **commands, which become
skills,** are `{plugin}:{name}` (so `validate`/the `$` mention grammar let
`:` and `.` join a name, and `LoadedSkills` keys on the file), agents
`{plugin}:{name}` with their `tools:` translated (`plugins::agents`) and their
`model:` ignored, hooks a **third trust layer** after the user's and the
project's (`TrustState::set_plugins` → `hook_layers`, their plugin's
directories **substituted into the command** — Claude Code's rule, so the
review shows what runs and two plugins' `${CLAUDE_PLUGIN_ROOT}/hooks/run.sh`
stay two hooks, `HooksFile::with_substitutions` — and exported too,
`HooksFile::with_env`; Claude Code's exec form, `command` + `args`, runs each
argument as one word), and MCP servers their own `McpScope::Plugin` **under
Claude Code's scoped name**, `plugin:{plugin}:{server}`, whose tools are
`mcp__plugin_{plugin}_{server}__{tool}` (`plugins::plugin_server_name` — a
plugin's hook matcher or agent `tools:` written for Claude Code finds them,
and no plugin's server takes another's name), held for the review like a
project's and switched live (`McpManager::set_plugin_servers`), a legacy
plugin's `.mcp.json` read by the one `mcp::parse_server_entry`, so codex's
snake_case `oauth` keys, top-level `scopes` and `callbackUrl` hold there too
and a `<…>` template client counts as none, which `/mcp` then asks for
(`smoke.sh` Phase 164); of two
enabled plugins of one name only the first in id order loads — **nothing that
runs runs before the user has trusted it**, and installing from the page opens
the review at once. The pure half is **`src/plugins/`** (`id`, `manifest`,
`marketplace`, `source`, `registry` — `plugins.json`, never written over when
it will not parse — `layout`, `components`, `mcp`, `agents`, `git`, `store`,
`found`, `catalog` with `build_catalog` and `load_enabled`), everything kept under
`{config_home}/plugins/` (`ALTER_ZERO_PLUGINS_DIR` moves it; plugins are **on
per directory** until one turns them off, `skills.json`'s shape). The page
(`app::PluginsMenu`, `ui::plugins_view`) is codex's `/plugins`: a search-line
picker under the ask modal's chip strip of tabs — *All*, *Installed*, **one
per marketplace** (its header its source, age and skipped entries; Ctrl+U
updates a git one, Ctrl+R removes it) and **+ Add**, whose field is the search
line and whose rows are Claude Code's and codex's official catalogs
(`plugins::SUGGESTED_MARKETPLACES`) over **`Add a marketplace…`**, which
opens a field for any owner/repo, git URL or directory (three fixed tabs,
`Installed · Discover · Marketplaces`, were tried in this strip's place and
dropped) — with the picker ladder on a short terminal, a `/mcp`-style page
per plugin, and a confirmation before anything is deleted whose highlighted
answer is the action, so Enter confirms; **acting on it never moves it**
(`docs/extensions/plugins.md` *No flicker*: a job is said in the hint's own row once it
has run `PLUGINS_JOB_DELAY`, what went right is never said — the rows and
pages show it — a failure is red until the next key, no toast goes over the
open page, the list's details are two rows at every selection, and the
page opens on its rows); **nothing about plugins is read at startup or kept
once the page closes** (`docs/extensions/plugins.md` *Memory*): the catalog is read on
the loop as the page opens and as a job's answer lands — a few milliseconds
over the official catalogs' 382 plugins, since a plugin not installed is
read only as far as its row needs, its manifest, and what it adds is read
for the one plugin the page shows (`plugins::read_contents` from
`Session::tick_plugins_page`, before the frame) — and dropped with the
page; every operation is a typed `PluginOp` run on one worker under a round
(`/usage`'s rule, `tui::plugins`), the worker answering with what it did and
nothing it read, since a thread's heap keeps what it once held,
and anything that changed what is installed or on is taken into the running
session by `Session::reload_plugins` (hooks rebound, servers set, skills and
agents re-listed — the per-turn rescans append the plugins' to the roots').
`ALTER_ZERO_PLUGINS=0` loads none for a run; `smoke.sh` Phase 161 drives it.

### The runtime model and its invariants

This is an **inline** TUI: finished messages *and tool calls* flow into the
terminal's real scrollback; a live region (a rule-framed input box — a codex-style
**`textarea`** whose cursor moves anywhere (←/→ by grapheme, ↑/↓ across *wrapped*
rows, Home/End — plus the readline set, `docs/input/textarea.md`: Ctrl+A/E/B/F/P/N,
Alt+B/F and Ctrl/Alt+←/→ word motion, the placeholder-atomic kills
Ctrl+W/U/K + Alt+D/Alt+Backspace, and Ctrl+H backspace) with insert/delete
at the cursor, growing as the input wraps;
from an **empty composer (or an unedited recall) ↑/↓ instead step through
previously submitted inputs** shell-style (`App::input_history`, codex's
`ChatComposerHistory` — ↓ past the newest clears; **persisted across sessions**
in an on-disk `history.jsonl` seeded at startup, `docs/input/history-persistence.md`;
see `docs/input/input-history.md`),
and **Ctrl+R reverse-searches them** codex-style (`App::history_search` — the
footer slot becomes a `reverse-i-search: {query}` line owning **every** key,
the newest case-insensitive substring match previews in the composer with the
query occurrences highlighted, Ctrl+R/↑ and Ctrl+S/↓ step older/newer clamping
at the ends, Enter accepts the preview as an editable draft seating ↑ at it,
Esc/Ctrl+C cancel restoring the pre-search draft and cursor; see
`docs/input/history-search.md`) —
plus, *while a turn is in flight*, a strip above it — a streaming preview row (the
preview shows a running tool's cell when one is executing — its bullet a
**blinking grey**, `docs/rendering/tool-pulse.md` — a backend tool's
**whole** collapsed cell, the wrapped `● name(args)` header *plus* its output;
before any output a `⎿ Running… (10s · wait 2m)` row — the command's
own clock and the wait its call runs under, so a silent command still shows
it is alive — and once a `bash` command **streams** it
**tails** its output — `TOOL_PEEK_ROWS` display **rows** ending at the lowest
row still moving (`App::live_tail`, `docs/tools/tool-streaming.md` *The window
follows what is still moving*), long lines
word-wrapped like the Ctrl+O view (`ui::wrap_output` — never clipped at the
width, spaces preserved), + a
`+N lines (22s · wait 1m 50s)` footer counting the fully hidden display
rows (a bare `(10s · wait 10m)` row when none are), its elapsed
the command's own runtime (`App::command_elapsed`, never the turn's) and
its wait the model's own `wait` off the call's verbatim arguments
(`ui::running_command_lines`, `docs/tools/tool-streaming.md`) — so a long
command isn't clipped and the running state shows; a **parallel
batch** previews the *whole* `tool_queue` — the running call over each dim
`⎿ Waiting…` sibling, blank-separated, `docs/tools/parallel-tools.md`; the preview slot
is sized by `ui::preview_rows`, a running `!` shell/streaming reply staying one
row; `docs/tools/tools.md` — and **budgeted**, since it is the region's only elastic
row: `ui::preview_budget` is what the terminal has left once every other row
the region owes is paid (the status slot, the queued messages, the toast, the
box, the band, the footer, the agent roster), `ui::fitted_preview_rows` is the
content's ask clamped to it — the one count `live_height`/`live_layout`/
`input_box`/`cursor_position`/the paint all size by, with `preview_lines`
trimming the built rows to match (from the front for a reply's frontier, off
the end for live cells) — and `live_layout` holds the box's `LIVE_MIN_HEIGHT`
back **first** as the backstop. A **fixed** allowance was the reported bug:
pressing `/` under a forming table on a small terminal asked for rows the
terminal did not have and the constraint solver spent them on the strip, so
the textarea vanished until the turn ended, `docs/rendering/table-streaming.md` *The
preview slot is budgeted*. What the budget could not afford it used to
**throw away** — a 13-row terminal lost a running command's `+N lines (Ns)`
footer and its ctrl+b hint, a 9-row one its whole `⎿` output block, a 4-row
one the spinner status line, none of it in any buffer — so the strip is one
line builder now (`ui::live::strip_lines`, the exact rows `strip_rows` +
`queued_rows` + `toast_rows` reserve) painted through the framed views'
**bottom anchor**, and the rows it cannot paint **flow into real scrollback,
frozen**: the cell *scrolls*, keeping its newest rows and its footer on
screen while its head stays readable by scrolling up. Reserved rows are
untouched (`fitted_preview_rows` still sizes the region, so the composer is
protected exactly as before) — only the strip's *content* is built at the
full ask (`strip_content_preview_rows`). Frozen for the band's reason: the
strip moves at the turn's own 32 ms cadence, so it signs
`ui::live::strip_flow_key` — what the strip is *of* — never its rows. A
streaming reply's **frontier** is the one exclusion, since `StreamRender`
commits its completed lines already and flowing it would re-sign per chunk;
and the flow is the composer path's alone, a composer-replacing view's own
page being what flows there. `docs/architecture/strip-flow.md`, `smoke.sh` Phase 106), a blank gap row,
a codex-style **status line** (`⣤⣀⣀⣀⣀⣀⣀⣀ {verb}… ({elapsed}s · {↓|↑} {n} tokens ·
Thinking for {m}s · esc to interrupt)` — opened by the session's spinner
style (`docs/screen/spinner.md`; by default `gravity`, a ball hopping along a
braille track, and before the catalog always the comet: a
Larson-scanner sweep, a white head dragging a fading grey tail back and forth
between dim walls), the verb text
resting in the page titles' gradient (the `/mcp` and `/skills` headlines'
dress) under a white sweep ported from
codex's `shimmer_spans` and moving on to the next verb every 30 s, the
`Thinking for` clause in the thinking purple; on finish a dim
`{done verb} for {n}s` summary — the past tense of the verb the line wore last,
`Hatching…` → `Hatched for 12s` — commits to scrollback, while **Esc mid-turn interrupts** instead (codex-style — cancel + reap
the backend, drain the channel, keep the partial, resolve every tool call in
flight as failed — a parallel batch's running call and each `⎿ Waiting…`
sibling alike, every one keeping its red cell and its place in the next
request — commit the red `Conversation interrupted` notice and, under it, the
turn's **receipt** (`Hatched for 8s · ≈24.3k tokens` — the summary a finished
turn ends on, over the tally the line last showed, `≈` marking the share the
round the Esc cut never reported; `TurnSummary::estimated`) — but
when **nothing had streamed** (no partial, no tool, empty queue) it instead
**undoes** the submission, the message back in the composer and no notice, and a
**`!` shell interrupt** commits no notice either (its `⎿ Interrupted by user`
cell is the record); see
`docs/input/interrupt.md`; **idle Esc instead arms the Esc-Esc backtrack** — a second
Esc previews previous user messages in the transcript overlay and Enter rewinds
the conversation to the highlighted one, its text back in the composer
(`App::backtrack`, codex's `BacktrackState`; see `docs/input/backtrack.md`) — Esc
quits only with an empty composer and no user message to backtrack to, a
typed draft making it a codex-style no-op) — see `docs/screen/status-indicator.md`),
the rows hanging off it (the task checklist, else — once the turn has run
three seconds — the dim `⎿  Tip: …` spinner tip, `docs/screen/tips.md`; one
`ui::hang_rows` count), then another blank gap row so the
status clears the box's top rule — plus a
scrollable **slash-command palette** band *below* the box when the input is a bare
`/token` (the same slot shows a **`?` shortcuts band** — codex's footer shortcut
overlay, dim `{key} for {thing}` entries inset two columns like the footer row it
displaces, running down as many columns as the terminal holds whole — three at
80 columns, up to six (three rows) on a wide one, the fewest rows that fit; on a
narrow pane two columns of labels without their `for`/`to`, then one entry per
row — and ending on a dim `… +N more` row on a terminal too short for the
whole band — when `?` is pressed in
an empty composer; any other key dismisses it, Esc dismiss-only; see
`docs/input/shortcuts.md`; **and the same slot shows an `@` file picker** — a fuzzy
file list — whenever the cursor is in an `@token`: the boundary's background
worker walks the cwd **afresh per query** and ranks it off-thread (so a file
the agent just created appears immediately — never a startup-cached index;
codex's `StartFileSearch`/`FileSearchResult` round-trip — `App::file_search_query`
changes drive a `dispatch_file_search`, results come back via
`App::set_file_matches` with a staleness guard), the rows **columned**
codex-style — `→ name  parent/  File|Dir`: the selected row's `→` marker, the
name column sized to the widest visible name, the parent dir (`./` at the
root), and the kind label pinned at the right edge, at most 5 rows over the
palette's dim `(n/total)` counter — **every** match the walk found, the worker
sending them all back rather than the best eight (the walk's `FILE_INDEX_CAP`
the one bound, a walk stopped at it closing the counter's total with `+`),
the highlight kept centered as the list scrolls (`centered_window`, the
palette's window), and a bare `@` listing the workspace like a directory
listing, the cwd's own entries first, directories before files, then each
level down (`file_search::rank_files`) — ↑/↓ move
and **Tab/Enter insert
the path** (replacing the `@token`, a trailing space added, whitespace paths
quoted), Esc dismisses sticky-per-token; the matched characters are bolded in
each row (remapped across the name/parent split); suppressed in `!` shell mode
and mutually exclusive with the palette;
see `docs/input/file-search.md`; **and the same slot shows a `$` skill picker** —
codex's skill mentions — whenever the cursor is in a usable `$mention`: the
discovered skills fuzzy-filtered on their names (`skills::mention_token` +
`rank_skills` over the boundary-injected `App::set_skills` snapshot — the
registry's *enabled* skills, synchronous, no walk), rows columned
`→ name  description` (widest visible name + gap, matched characters bolded,
the description `…`-cut at the width), at most 5 rows over the palette's dim
`(n/total)` counter, the highlight kept centered as the list scrolls (the
palette's `centered_window`); the grammar is codex's
— the `$` must open its whitespace-delimited word (`US$5` never triggers),
`[A-Za-z0-9_-]` continue the name so `$dataviz,` still queries `dataviz`, a
bare `$` lists everything, and shell-flavored queries (`$1`, `$-`/`$_`, the
well-known uppercase `$PATH`-style names) stay closed, as does `!` shell mode
wholesale; ↑/↓ move, **Tab/Enter insert `$name `** — the sigil kept, an
existing following space reused rather than doubled — Esc dismisses
sticky-per-mention, and a submitted message carrying `$name` makes the model
**load that skill** via the ordinary `skill` tool (its description names the
mention syntax, so the green `● Skill(name)` cell, the
context replay and the rollout all come for free; deliberately *not* codex's
eager `<skill>` injection, which exists because codex has no skill tool);
see `docs/input/skill-mentions.md`); plus, *above* the box while a turn streams, **messages
submitted with Enter go into the turn already running** instead of waiting
(shown like sent user messages, inset two columns — `  ❯ {msg}` rows in the
strip under the status line — until the model's **next round boundary** takes
them, right after that round's tool results, which is codex's steering: the
loop pushes onto a shared `steer::SteerQueue`, `llm::agent::run_agent` drains
it at the top of every round through its typed `PendingInput` seam (background
notices lead, the user's own messages close — a completion is a *result* and
belongs with the results it follows, while the newest thing said must be the
last thing read), and `StreamEvent::Steered` announces each take so the pending
row becomes a **real user bubble** — `App::deliver_steered` finalising the
assistant run ahead of it (invariant 4), recording the message and counting its
`↑` tokens — while **Tab** instead opens a new `QueuedTurn` batch (codex's
Tab-to-queue — its message runs as a *separate follow-up turn* after the
running one, a blank row dividing them) in the classic `App::queued`
`VecDeque` of **typed entries** (text `Messages` batches and standalone `Shell`
commands, one dispatched per turn end — a text batch to the model, a queued
`!command` run locally). A turn that ends **before** reading what was handed to
it hands it back (`App::reclaim_steered` at every turn-end site, so the front
of the follow-up queue carries it as the next turn) — which is why nothing
typed is ever dropped, why Enter's old batching survives as the fallback, and
why **Esc interrupts and sends what the turn never read right away**; Alt+Up
pulls the **last follow-up batch** (its messages newline-joined) back into the
composer to edit, and with none left reaches the running turn's own messages
through the boundary (only the shared queue knows whether one can still be
taken back). **A subagent session view has the same queue over that agent's own
loop** — same seam, same event, same rows, the registry (not the roster's
one-event-behind status) deciding whether a message is queued or starts a chat
continuation (`AgentChatDelivery`), the run's **own thread** reconciling the
settle window at `finish` (a slot stays `busy` between its loop's last drain
and `finish`, so a message typed there is accepted and read by nobody —
`has_pending_inputs` is the guard and the thread starts the continuation
itself, which a `Steered` echo then folds onto the **settled** entry,
reopening it, since otherwise that continuation runs invisibly), and a
delivered message opting the turn out of the Esc-interrupt undo
(`steered_this_turn` — the undo reads the history tail, which a delivery
makes a user message again) — **and the same Tab**, which queues a **follow-up
turn for that agent** (`AgentRun::followups`, rendered below its steered rows
and blank-divided from them) that `Session::dispatch_agent_followups` starts as
its own chat continuation once that loop settles, one entry per settle, asking
the registry (`ReplySource::agent_ready_for_turn`) rather than the roster
before it hands one over so a follow-up can't be folded into the settle-window
continuation as a steer; a stopped agent drops its follow-ups with its steered
rows; and **Alt+Up** there walks that agent's own sets — its last follow-up,
then the message its loop has not read (`Action::ReclaimAgentChat` →
`AgentRegistry::take_last_input`, `SteerQueue::take_last`'s twin) — reaching
the main backlog never. Tab used to read the *lead's* `is_streaming()` and push
onto the *lead's* `queued`, so a message typed into a subagent's session ran as
a follow-up turn of the **main** conversation. **And the pending rows are
memoized** (`ui::footer`'s `with_queued_lines`, keyed on a content fingerprint
of the width, whose session is on screen, and both pending sets — content
rather than a mutation counter because the queues are plain fields the whole
crate writes directly): they are reached six or seven times per draw and each
build word-wraps and styles the whole backlog, so with the 32 ms frame chain
re-arming, a growing queue burned 15% of a core on a screen holding still —
fifty ~530-character messages measured **75 CPU ticks per five idle seconds
against a 6-tick empty-queue baseline, now 13**; see
`docs/input/queue.md`; plus **`!command` runs a local shell command** (codex's `!`
shell mode: a leading `!` is **absorbed** into `App::shell_mode` and rendered
back as the composer's red `! ` prompt — `! pwd`, never `❯ !pwd` — with a red
`Shell mode` hint in the footer slot (Backspace/Esc on the empty shell composer
exit the mode; the palette/`?` band are suppressed in it); Enter from an idle
composer runs the draft under `sh -c` on a background thread as a turn
(`App::begin_shell`; every shell child — this, the model's `bash`, a
background launch — spawns **detached from the controlling terminal** via the
shared `subprocess` module's setsid detach chain, so a `/dev/tty` password
prompt like `sudo`'s fails fast instead of printing over the TUI and fighting
the loop for the keyboard, `docs/tools/tools.md`) committing a codex-style **exec cell** — the `! command`
header on the dark user-style line (a `Role::Shell` message) with the `⎿`
output **flush** below, `⎿ Running… (Ns)` while it runs (the elapsed rides the
preview — a shell turn **hides the spinner status line** entirely,
`ui::strip_has_status`), **no** `Ran for Ns` summary, Esc killing the child
(resolving `⎿ Interrupted by user` with **no** `Conversation interrupted`
notice — the cell is the record);
mid-turn it queues as a standalone `Shell` entry run locally when its turn comes
— codex parity, never merged into a text batch, Alt+Up over it re-enters shell
mode; see `docs/input/shell-command.md` and `docs/input/queue.md`); plus a **transient toast**
— a one-row, self-clearing status line pinned at the *bottom of the strip, just
above the box's top rule* (`App::toast`/`ui::toast_rows`/`toast_line`, threaded
beside `queued_rows`; dim for info, red for errors). It's raised for
confirmations and soft rejections the user should see but never keep — `/copy`
(`Copied last message to clipboard`), a model switch, a mid-turn `/resume`/`/compact`
rejection — instead of committing a scrollback bullet; it never enters `history`,
and its expiry is timed at the boundary (`Session::toast_deadline` +
`Session::toast`, the timestamp pattern, cleared in the draw tick). See
`docs/screen/toast.md`; plus a one-row
**session footer** on the region's last row —
codex's footer status line with its theme colours on, `{model} · {cwd}`
two-space inset — the model in the accent, the Ctrl+T mode and a speed tier
in the thinking purple, the cwd green, the gauge dim until it turns amber
then red as the window fills, the permission mode warming with its autonomy
(`manual` dim, `edit` blue, `auto` amber, `master` red), the separators dim
(`docs/screen/footer.md` *Colour*)
(`dummy_model_name · ~/repo      auto` — the Shift+Tab **permission mode**
pinned flush at the row's right edge, `docs/tools/permissions.md`, hidden when
permissions are off; a reasoning-capable model carries its Ctrl+T
thinking mode beside the name — `{model} {mode} · {cwd}`, `docs/llm/reasoning.md`)
— whenever no band is open (the palette/shortcuts
band displaces it, and the Ctrl+R search line / `!` shell-mode hint take its
slot; `App::set_session_info` injects the strings at the boundary
like the clock, the model name coming from `ReplySource::model_name`; see
`docs/screen/footer.md`) stays pinned at the bottom. The alternate screen hosts the
full-screen overlays: the **Ctrl+O tool-output view**, a full-screen overlay listing every tool
call's complete output while the conversation keeps streaming underneath (see
invariant 4), the **`/resume` picker**, and the **Ctrl+D context-debug view**
(the raw LLM context window — the derived conversation the real backend sends
each turn, tool calls in the provider-native `tool_calls`/`tool` wire format
(an assistant `→ name(args)` request closed by its call id + a `TOOL` result
entry naming that call) and `[Image #N]` placeholders unrendered, every entry
on a lit role chip — `#n`, a `≈` token estimate by the footer gauge's own
rule, `app::message_tokens` — over its text word-wrapped on the `⎿` gutter,
←/→ stepping between entries (resolved at the draw, `App::resolve_debug_moves`),
the one the window opens inside pinned on its top row, the bottom rule
counting the messages, and an agent session view's title naming the agent;
`ui::render_context_view`/`ui::context_body` over the pure
`context::context_messages`, see `docs/context/context.md`) — whose **Tab** opens its
second page, auto mode's reviewer's own window: the bounded task context the
classifier reads before each command, pulled live from the backend per draw
(`ReplySource::classifier_context` → `App::set_classifier_context`, so it
tail-follows actions as they land) over a note saying whether the mode
actually consults it (`ui::classifier_lines` under the same
`ui::render_context_view` chrome, `docs/tools/permissions.md`). ratatui's `Viewport::Inline` can't change height after startup, so
`term::InlineViewport` is a *custom* inline viewport over a `CrosstermBackend`
whose height is **dynamic** — the input box grows with the wrapped input, the
streaming strip, the palette band, and the session footer (`ui::live_height`). Four non-obvious
invariants hold the whole thing together — breaking any one reintroduces a class
of bug:

1. **One stdin reader, created after the init cursor query.** The async loop reads
   keys from a single crossterm `EventStream`; the reply backend (a
   `stream::ReplySource`, e.g. `DummyAi`) streams on a background thread that *only
   sends* `StreamEvent`s on a tokio channel. `InlineViewport::init` queries the
   cursor position (DSR) over stdin *once, synchronously, before the `EventStream`
   exists*; a second stdin reader would steal that reply and cause "cursor position
   could not be read". So: create the `EventStream` only after init, and never add
   another thread or task that reads stdin (`insert_before` tracks the viewport row
   itself and never queries the cursor). **Any other question for the terminal
   rides in that same read** (`term::query` — today the kitty graphics query and
   XTVERSION, `docs/rendering/images.md` *Asking the terminal*): written ahead of the DSR,
   answered in order, the read stopping on the cursor report's last byte so
   everything typed after it reaches the `EventStream` whole, and the keys typed
   *before* it — which the read took in — replayed through the ordinary key
   handler ahead of the loop's first `select!` (`InlineViewport::take_typeahead`). **Relatedly, the detached-exec hook
   (`subprocess::run_detached_exec_if_requested`) must stay the *first statement*
   of `main()`** — before the tokio runtime and any terminal I/O: in a helper
   re-exec (`{exe} __alter-zero-detached-exec {cmd}`) the process must `setsid`
   away and `exec` `sh` before it ever touches stdin/stdout or spawns a thread, or
   it would boot a TUI into the caller's pipes and the tty detach would silently
   break (`docs/tools/tty-detach.md`). Never move it, and never let anything run above it.

2. **Greedy word-wrap is prefix-stable** (`ui::wrap_text`): appending text only
   ever changes the *last* wrapped line. This is what makes streaming-to-scrollback
   safe — the **incremental** `ui::StreamRender` flushes every completed line to
   scrollback via `term::InlineViewport::insert_before` as the reply grows,
   *caching* the rendered rows of already-complete source lines and only rendering
   the newly-arrived tail (so streaming a reply is **O(reply)**, not O(reply²) — it
   replaced a per-chunk *whole-reply* re-render that starved the status animation on
   long code; see `docs/rendering/markdown.md`). `StreamRender::commit` withholds the
   still-growing last line (and, inside a fenced code block, the **whole**
   in-progress line — a code line's colour isn't final until its closing `(`/`//`
   streams in, and it may span several wrapped rows), plus any **trailing blank
   rows** (a model's `…\n\n` before a tool call — trimmed so they don't stack on
   the boundary's single spacer into three blank rows; the batch `assistant_lines`
   trims them too, both gated on `!in_code` so a blank inside an open fence
   survives), `StreamRender::preview` renders
   just that last line for the strip (cheap enough to redraw every animation frame),
   and `StreamRender::finish` flushes the remainder on `StreamDone`. The tests
   `ui::tests::incremental_commits_reconstruct_the_whole_reply`,
   `stream_render_is_prefix_stable_over_every_prefix`, and
   `streamed_code_never_recolours_a_committed_row` lock this property (committed rows
   + final flush == the fully-rendered message, and no committed row ever changes
   text *or* colour). Don't change the wrap algorithm — or the markdown/highlight
   line renderers (`AssistantRenderer`, driven by `markdown::BlockScanner` +
   `highlight::Highlighter`) — without re-checking those invariants.

3. **The viewport is content-anchored (top fixed), and resize reflows both
   directions** (`tui::view::Session::repaint_conversation`). Like Claude Code / codex, the
   box grows *downward* in place — `term::draw` keeps its top put and only scrolls
   the screen *up* (oldest chat into scrollback) once the box would overflow the
   bottom; a shrink blanks the rows it vacates (the decision is the pure
   `ui::repin`). Never force it to `screen.height - height` — that reintroduces
   the "box jumps to the bottom" bug. **One view closes differently: an inline
   *modal*** — the tool-permission prompt, `ui::region_is_modal`, the one region
   that can be as tall as the terminal. It *grows* by the same `ui::repin` as
   everything else — the chat it displaces scrolls into the terminal's real
   scrollback, staying reachable while it asks (`docs/tools/permissions.md`) — but
   those scrolls are one-way, so a plain shrink at the close would strand the
   box above the rows it vacates. `InlineViewport` notes every one-way move
   under an open prompt (`modal_scrolled`, set by `paint_live`'s scrolls and by
   any `reflow` run while the prompt is open), and the first draw after the
   prompt closes consumes the note with a purge rebuild — box flush at the
   bottom, scrollback rebuilt from history, nothing lost or doubled
   (`smoke.sh` Phases 58/60/62). A shrink **while the prompt is still open**
   gets the same answer *before* the paint (back-to-back prompts of different
   heights): `ui::modal_needs_rebuild` rebuilds when the frame's plan —
   `view_top` + pending rows + the new height — would seat the region short
   of the screen bottom the last frame was *painted* flush against
   (`InlineViewport::painted_bottom`; the tracked height re-syncs between
   paints, so it can't serve), since painted in place it would strand the
   open prompt above that same blank band for as long as it asks (Phase 63).
   The streaming strip (preview + gap + status
   + gap) sits *above* the box, so it grows the region upward; when a reply ends the
   strip's rows become the committed final line + spacer + the `Done for Ns` summary
   and the box must **stay put**, so `StreamDone`/`Error` call `term::set_view_height`
   to reseat the viewport to its idle height *before* the final `insert_before`s —
   the queued lines flush with the *latest* tracked height, so skipping the reseat
   makes the flush over-scroll, the box rise off the bottom, and blank rows appear
   beneath it (guarded by `smoke.sh` Phase 5; and because a strip collapse can now
   coincide with a flush *mid-stream* too — a forming table's whole block commits
   at its close while the multi-row preview drops to one row — `term::paint_live`
   syncs the tracked height to the frame's height before `flush_pending` whenever
   lines are pending, `docs/rendering/table-streaming.md`, guarded by Phase 41). (`insert_before` itself only
   **queues**: the next `term::draw` writes the lines and repaints the live region
   inside one synchronized update, so a commit can never flash a boxless frame —
   `docs/architecture/flicker.md`, guarded by `smoke.sh` Phase 15.) On **any** size change the
   conversation repaints from source — a width change stales every wrapped line, and
   a height-only change moves the screen contents out from under the tracked
   viewport row (the emulator scrolls/clips to fit; repainting at the stale row
   leaves phantom input boxes — `term::resized` re-clamps the viewport like codex,
   and the repaint reseats it; guarded by `smoke.sh` Phase 17). `App` retains a
   `history: Vec<HistoryItem>` of finished messages *and
   tool calls* (kept for two reasons: this repaint, and listing tools in the Ctrl+O
   view) and `term::reflow` **purges scrollback + clears the whole screen** first
   (codex's `clear_scrollback_and_visible_screen_ansi` — `ESC[2J` then the `ESC[3J`
   scrollback purge, emitted as one ANSI write), seats the viewport at the top,
   writes the re-wrapped **full** history (`RESIZE_REFLOW_MAX_ROWS`-capped,
   `ui::repaint_lines`) into the blank screen — `write_above` scrolling the
   overflow back into the now-empty scrollback — and paints the live region below
   it, all in the same synchronized frame (stale queued lines are dropped: the
   tail regenerates them). Every full rebuild goes through it: `/clear` (truly
   wiping scrollback — scrolling up shows nothing, not the old chat), every
   resize (the purge is what stops the emulator's own reflowed copy of the old
   rows surviving — the TUI-text duplication an in-place overwrite showed on a
   width change; guarded by `smoke.sh` Phases 16 and 17), and every history
   rewind (a backtrack, a `/resume` load, an interrupt-undo, a blocked prompt).
   An **ordinary overlay return is deliberately *not* one of them**: everything
   that committed while the overlay was up sits in the viewport's pending queue
   (invariant 4), so the return is one ordinary `draw` — the flush writes the
   backlog above the live region (overwriting the stale strip in place, no tmux
   spill) and the terminal's own scrollback survives untouched
   (`Session::overlay_return_repaint`; a resize that landed *while* the overlay
   was up is the exception that forces the purge rebuild — `overlay_resized`,
   the emulator reflowed the main screen underneath and the queued lines carry
   the stale width). A mid-stream purge rebuild must not lose the in-flight
   partial reply (it lives in the streaming buffer, not `history`): the purge
   dropped its committed rows with everything else, so the render resets and
   the whole partial is re-committed right after via the normal `insert_before`
   pipeline, reaching scrollback exactly once (guarded by `smoke.sh` Phases 35
   and 82).

4. **Tool calls interleave with text, and Ctrl+O opens a separate overlay.** A
   tool call splits the assistant text around it: `App::flush_streaming_segment`
   finalises the run of text before a `ToolStart` as its own history message so the
   tool slots *after* it in order (the scrollback and the resize/return repaint
   must agree). Inline a tool is collapsed (`ui::tool_lines` — coloured bullet +
   one-line peek). When the model requests a **parallel batch** of calls in one
   round, they are announced up front (`StreamEvent::ToolBatch` →
   `App::start_tool_batch`, filling the `App::tool_queue` `VecDeque`) so the live
   region shows *every* call at once — the running one live (blinking grey), the not-yet-run
   siblings as dim `⎿ Waiting…` cells (`ToolStatus::Waiting`), each committing to
   scrollback as its `ToolEnd` arrives. Execution stays **sequential** (only the
   front of the queue is ever `Running`, so the invariant is "at most one running
   tool", not "at most one live tool"); an interrupt/error resolves the **whole
   queue** — the running call and every un-started `Waiting` sibling, each red
   `⎿ Interrupted by user` (`… by a backend error`), recorded in batch order and
   committed above the notice through `ui::resolved_tools_commit_lines`, so the
   screen keeps a cell per call and the next request replays the whole round
   with each call's own arguments (`RoundCall::arguments`) — `docs/input/interrupt.md`,
   `docs/tools/parallel-tools.md`. The
   Ctrl+O overlay (`ui::render_tool_view` on the alternate
   screen) is codex's **Ctrl+T transcript pager** — a slash-tiled dim
   `/ T R A N S C R I P T` title row, the scrolling transcript body with
   vi-style `~` filler past its end, a `─` separator carrying the scroll
   percentage right-aligned, and two dim key-hint rows (↑/↓, ←/→ to the
   previous or next entry — Ctrl+D's step, resolved at the draw against the
   build it paints, `App::resolve_tool_moves` — pgup/pgdn,
   home/end jump; q/esc/ctrl+o close — though Esc when idle with a previous
   user message instead *begins the backtrack preview* in place, the closing
   hint row saying so honestly (`q/ctrl+o to quit   esc to edit prev`, the
   key arm and the row sharing `App::overlay_esc_backtracks`), and while one
   highlights a message the second hint row swaps to the backtrack keys,
   ← and → stepping the highlight and the first row dropping the entry
   step; `docs/input/backtrack.md`) — with the header of the cell the window opens
   inside **pinned over the body's top rows** while it is scrolled off (a
   command's `● Bash(…)` over the middle of its output, a `!` command's
   `! cmd`, an agent's `● Agent(…)`; at most two rows, the last ending on
   `…` when the header goes on — the pure `transcript::pinned_rows` over the
   `ui::TranscriptEntry`s every build records beside its rows, applied at
   paint time only; an agent session view's title naming the agent;
   `docs/rendering/transcript-navigation.md`) — showing the **full conversation
   transcript**: `ui::transcript_lines`
   walks `history` (messages + each tool's *expanded* output) plus the live tail
   (in-progress reply / the running tool **and any `⎿ Waiting…` batch siblings**,
   the whole `tool_queue` in order) plus the still-queued backlog
   (`ui::queued_lines`' inset rows, so Ctrl+O never hides a queued message —
   `docs/input/queue.md`). That walk is **O(history)** and re-runs the markdown +
   syntax highlighter over the whole transcript, so the loop drives it through a
   **`ui::TranscriptCache`** (a `Session`-owned cache, like `StreamRender`) that
   builds **incrementally** (`docs/rendering/tool-view-performance.md`): committed items
   are immutable and history otherwise only grows — every non-append mutation
   (a `/clear`, a `/resume` load, a backtrack truncation, an interrupt-undo
   pop) bumps `App::history_generation` — so the cache keeps a **frozen
   prefix** of per-item rendered rows pinned on `(generation, width, cwd)` and
   each refresh re-renders only the newly committed items + the volatile live
   tail (the Esc-Esc highlight is an in-place style diff on the frozen rows,
   never a re-render). A cheap signature (generation, history length, live-tail
   length, the tool queue's shape — its length + front-call status **+ front
   output length**, so a Waiting→Running flip, a batch call committing, *or a
   running `bash` call streaming its output* invalidates it — the last is what
   makes the overlay show the **live streaming output** (unlike Claude Code,
   which only shows a tool's output once it finishes; the overlay tail-follows
   the frontier, `docs/tools/tool-streaming.md`) — backtrack selection, width)
   short-circuits a refresh entirely, so a scroll keypress is a cache hit
   (O(viewport)) and a streamed chunk costs O(live tail), not O(history).
   `draw_tool_view` refreshes it **once** per draw (shared by the scroll clamp
   and the render); it is **retained across overlay closes** and pre-warmed at
   the loop bottom (`TranscriptCache::warm` — a no-op when nothing committed,
   the whole loaded history on the iteration a `/resume` swaps it in), so
   Ctrl+O never opens cold: the switch itself is atomic (`term::enter_overlay`
   only *queues* hide+switch+clear; the first `draw_overlay` flush delivers
   them **with** the painted frame as one write — no blank alt screen for a
   kitty cursor-trail to streak across, `docs/rendering/tool-view-performance.md`).
   **The overlay paints diffed, like the inline region** — `draw_overlay`
   emits only `overlay_paint`'s cells and an unchanged frame emits *nothing*,
   which is what keeps a mouse selection alive there while a turn streams
   (`docs/architecture/overlay-repaint.md`); the draw tick correspondingly stops re-arming
   the status animation's clock chain under an overlay, where nothing it
   animates is on screen.
   Only the **user** message shows its
   wall-clock `timestamp` (`hh:mm AM/PM`, no seconds): dim, **right-aligned on
   its own line below the message** — the *only* stamp displayed anywhere
   (AI/tool/summary stamps are recorded but never shown; never inline; the
   clock is injected via `App::set_clock`, see `docs/rendering/timestamps.md`). **While
   the overlay is up the loop keeps draining reply events into `App` and keeps
   committing — the commits merely *queue*** (`insert_before` never does I/O,
   and only the inline `draw`/`reflow`/`restore` flush the queue — never
   `draw_overlay` — so nothing can write the alt screen); the return's ordinary
   draw then flushes the whole backlog above the live region, so a turn that
   streamed — or *finished* — under the overlay keeps every row in the
   terminal (`smoke.sh` Phases 81 and 82; the retired regenerate-from-history
   return could re-emit at most one screenful, which silently dropped the rest
   — the scrollback-hole bug). The one view that truly *defers* commits is an
   open **agent session view** covering the inline screen (the one gate,
   `tui::commit::Session::commits_allowed` — its screen shows a different
   conversation, and its returns purge-rebuild from history; an open
   permission prompt is deliberately *not* on the list — a commit beneath it
   scrolls in above the region, visible at once, and the scroll it causes is
   one of the one-way moves the close's purge rebuild answers —
   `docs/tools/permissions.md`). **Quitting from the overlay is also a return**:
   the `Action::Quit` arm must `exit_overlay` *then* `overlay_return_repaint`
   before breaking — otherwise `restore` lands on the stale streaming strip a turn
   that finished in the overlay left behind, instead of the committed `Done for Ns`
   summary (`smoke.sh` Phase 7).

**One block of committed rows is repainted after it is written** — the
startup banner, while the conversation under it is empty, so its mascot can
blink (`docs/screen/mascot-animation.md`). It bends none of the four: a row above
the live region is an ordinary screen row until a scroll carries it off the
top, and `InlineViewport`'s **anchored block** (`term::anchor`) is repainted
only while every one of its rows is still on screen — inside the frame the
live region paints in, or, when nothing but its mascot asked for the frame,
in **a frame of its own** that writes its cells and nothing else
(`InlineViewport::draw_anchor`; which frames those are is
`frame::FrameLedger`'s to say, and it says so only when no other request
for a frame has been made since the last one began, so a frame anything
else wanted is still a whole `draw`). Three rules are the whole contract, and breaking one
puts a blink in scrollback for good: the block is **put back to the rows it
was committed as before anything scrolls** (`flush_pending`, a `repin`
scroll, `restore`); a block with a row off the top, and every resize or
`reflow`, **drops** it (the rebuild that wrote only the banner declares it
again); and the loop **releases** it the moment `App::banner_is_live` is
false, so the first cell lands under a banner at rest. Anything new that
commits rows or moves the screen goes through `insert_before`/`draw`/
`reflow` and inherits all three — a path that wrote above the region any
other way would not.

### Data flow

The loop is an async (`tokio`, current-thread) `select!` over its sources —
input, draw ticks, reply events, `@` file-search results, finished Ctrl+V
clipboard reads (each paste's read — a byte copy on Linux, a decode + encode
on the fallback path — runs on its own worker thread so the loop — and the
status animations — never block on it), and a dozen more workers' channels.
**Input is polled first and a due draw tick second** (`biased`); every other
source is chosen at random among the rest by `tui::event_loop`'s `next_wake`,
so none of those can starve another. The order matters: with every branch
drawn at random a due frame won one poll in fourteen against a reply channel
that always had an event ready, and a fast stream held each keystroke's paint
behind a dozen of its own events (`docs/performance/input-latency.md`). Every state
change calls `frame.schedule_frame()`; the `frame` scheduler coalesces those into a
single draw tick, rate-limited to 120 fps (`MIN_FRAME_INTERVAL`) — a frame
already due emitted at once, never through the runtime's millisecond timer —
while a **key press** or a paste asks for an input frame
(`schedule_input_frame`), which is drawn at once: it waits neither the rest
of the floor a stream's frames keep nor one of its own, since any wait goes
through that millisecond timer. A paste/fast-type
run is caught by `paste::PasteBurst` so its characters request relaxed frames
(`schedule_frame_in` — the rate-limit floor does the coalescing; the scheduler
keeps the soonest pending deadline). **Nothing that takes long runs between
two keystrokes**: each draw is one `ui::frame` scope, in which the strip's
live cells are built once however many of the geometry helpers ask for them;
a committed item's rows for the Ctrl+O transcript are rendered by a worker
thread (`TranscriptCache::warm_jobs` hands them out at the loop bottom,
`accept` splices them in), never by the loop; and a frame reaches the
terminal as one `write` (`term::output::FrameWriter`). `examples/latency_probe.rs`
measures all of it against the real binary. *While a turn is active* the draw branch **re-arms** the next
animation frame (`schedule_frame_in(32ms)`, codex's status-widget cadence) so the
status line's shimmer sweeps and its timer advances with no events; before each
draw the loop writes the computed `elapsed`/`thinking` `Duration`s onto the status
(`App::set_status_times`), keeping time out of the pure core (the timestamp-clock
pattern). `insert_before` only **queues** its lines: the draw tick writes them and
repaints the live region in **one synchronized frame** (codex's pending-history
pattern — no flushed state ever lacks the box, the flicker fix; `reflow` paints the
same way, and `restore` flushes any quit-before-tick leftovers; `docs/architecture/flicker.md`).
One kind of tick is not a whole frame: the banner mascot asks for its
frames on its own account (`schedule_banner_frame_in`, the one request
`FrameRequester::asked` does not count — a key's input frame counts like
any other), and a tick before which nothing else asked
(`frame::FrameLedger`) repaints the banner's cells alone —
`docs/screen/mascot-animation.md` *A frame of its own*.
(See `docs/architecture/async-rewrite.md`, `docs/screen/status-indicator.md`, `docs/performance/input-latency.md`.)

```
keyboard / resize ──► EventStream ─┐  first
frame scheduler ───► draw-tick ────┤  second                                coalesce + 120fps ─► draw / draw_overlay
reply backend ─────► tokio mpsc ───┼─► select! ─► App::on_key / push_chunk / start_tool / set_file_matches / attach_image / set_status_times / … ─► schedule_frame
file-search worker ► tokio mpsc ───┤
image-paste worker ► tokio mpsc ───┤  …and the other workers, fairly among themselves
transcript worker ─► tokio mpsc ───┘
                                        └─ turn active? re-arm a frame in 32ms (status shimmer + timer)
```

`Submit(text)` runs `tui::turn::Session::start_turn` — a batch of one: it records each
user message (the Enter arm also records the text into `App::input_history` for
the ↑/↓ shell-style recall — adjacent duplicates collapse, `/clear` doesn't
touch it), `insert_before`s it, then spawns one reply via the selected
`ReplySource` (`backend.spawn(texts.join("\n"), images, tx, cancel)` — the
Ctrl+V image paths drained from `App::take_submission_images`, see
`docs/input/image-paste.md`), keeping the
thread handle + `CancelToken` so a quit mid-stream cancels and reaps it.
**Enter *while a turn is in flight* hands the message to that turn**
(`steer_draft` → `Action::Steer`, codex's `submit_user_message`) instead of
producing `Submit`: it waits in `App::steered` — shown like sent user messages
(`❯` rows) in the strip above the box — while the boundary pushes it onto the
shared `steer::SteerQueue` the backend thread drains at the top of every round,
and `StreamEvent::Steered` lands it in the conversation the moment the model has
it (`deliver_steered`). **Tab** instead opens a follow-up entry in `App::queued`
(`queue_draft(true)`), and a **mid-turn `!command` queues as a standalone
`Shell` entry** (`queue_shell`, run locally, never merged);
`tui::turn::Session::dispatch_after_turn` reclaims whatever the ended turn never
read (`reclaim_steered`, onto the **front** of the queue) and
`flush_next_queued` dispatches **one entry** (`drain_next_batch`) per turn end —
a `Messages` batch via `start_turn`, a `Shell` via `run_shell` — so unread
Enters batch into one turn while Tab follow-ups and `!` commands iterate in
order (Alt+Up pulls the **last entry** (`drain_last_batch`, `pop_back`) back
into the composer to edit — a `Messages` batch newline-joined, a `Shell` entry
as `!command` re-entering shell mode — and with none left asks the boundary for
the newest still-unread steered message (`Action::ReclaimSteered`); see
`docs/input/queue.md`). The
backend interleaves `StreamEvent::ToolStart{name,args}`/`ToolEnd{output,ok,truncated}` pairs
(with `ToolOutput(chunk)` **live-output** deltas streamed in between — the
running `bash` cell tails them via `App::push_tool_output`, `docs/tools/tool-streaming.md`)
and a `ThinkingStart`/`ThinkingEnd` pair (with `ThinkingChunk` reasoning
deltas streamed in between) between `Chunk`s; the loop shows the tool
running (blinking grey) then commits it collapsed (green/red), and flips its `thinking_start`
`Instant` so the status line shows/drops `Thinking for Ns` — while the
reasoning deltas themselves accumulate in `App::reasoning` for the live
`● Thinking…` block, collapsing at `ThinkingEnd` into the committed
`Thought for …` cell (`docs/rendering/thinking-stream.md`; with
`ALTER_ZERO_SHOW_THINKING` falsy no buffer is ever opened and they stay opaque,
counted-only, as they were). Before a tool runs, the backend also streams the model **generating** the call as
`ToolCallDelta(fragment)` events — `stream::ToolCallFragment { index, name,
arguments }`, the `name`/`arguments` pieces of a `tool_calls` delta under the
wire's own slot for the call (`openai::Delta::tool_calls`, surfaced ahead of
the round's batch) — which the loop counts via `App::push_tool_call_fragment`
so the tally ticks while the call is produced, exactly like reasoning, and
folds into the round's **drafts** (`app::ToolDrafts`, `docs/tools/write-streaming.md`):
a `write`'s arguments are decoded as they stream (`app::ArgsScanner`) and the
strip shows the file being written — `● Write({path})` over a `Writing N
lines…` corner and the **newest** ten numbered, highlighted rows while the
content arrives (`highlight::LineCache` colouring it incrementally — and
keeping the colours of **only** the first and newest ten lines,
`LineCache::windowed`, since a line's segments run ~50 times its text and
glibc keeps what the process once used; only Ctrl+O and `/export`, which show
every line, fill a whole-file cache, `docs/performance/memory.md`), the
**first** ten over the `… +N lines` hint once it has, the committed cell's own
peek, which a queued `Write` keeps under its `Waiting…`; the piece that opens
the preview flushes the streaming text first (invariant 4), a subagent's write
streams in its session view the same way, and nothing of a half-made call is
ever recorded. The just-sent
**user message is counted up front** (`App::count_user_input` after
`begin_stream`, arrow `↑` — uploaded input), so the status shows `↑ N tokens`
through the backend's **pre-stream pause** (`DummyAi` waits `STARTUP_DELAY`/3s
before its first chunk so the indicator is visibly working first — overridable
via `ALTER_ZERO_STARTUP_DELAY_MS`; the strip reserves **no preview row** while
there's nothing to preview — `ui::preview_rows` 0 — so the pause is status +
gap only, no stray empty line, like codex). Then `Chunk`s,
`ThinkingChunk`s (counted via `App::push_thinking`, and kept for the thinking
stream's live block when a phase is open — `docs/rendering/thinking-stream.md`), the
tool-call generation deltas, and a tool's
output grow the cumulative token tally on `App::status` (`↓` while replying,
thinking, or generating a tool call, `↑` for the input and right after a tool — never reset); on `StreamDone` `App::end_turn`
records the `Done for Ns` summary. A backend may send `StreamEvent::Error(msg)` instead of
`StreamDone` — even mid-tool; the loop turns that into a red `Role::Error` notice via
`App::fail_stream` (which also resolves every tool call still in flight as failed —
`Interrupted by a backend error`, a batch's `⎿ Waiting…` siblings included —
and clears the status). **Esc while the turn is in
flight returns `Action::Interrupt`** (palette-dismiss still wins; when idle Esc
arms the Esc-Esc backtrack instead, is a no-op over a typed draft, and quits
only with an empty composer and no user message to edit —
`docs/input/backtrack.md`): the loop cancels + detaches the backend, **swaps the channel** (a stale
`ToolStart` would wedge a phantom running tool), and `App::interrupt_turn` returns
either `Kept` — keep the partial, resolve every call in flight as failed
(`Interrupted by user` — the running one and each `⎿ Waiting…` sibling, all
recorded, committed and replayed in the next request's context,
`docs/input/interrupt.md`), record the red `INTERRUPT_NOTICE` (**`None` for a shell
turn** — its cell is the record), clear the status and hand back the turn's
receipt (built by the one `App::turn_summary` a finished turn's summary
comes from), which the boundary records under the notice through the shared
`Session::commit_turn_summary` once the held background completions settle
(none for a shell or `/compact` turn) — **or**
`Undone` when nothing had streamed and nothing is queued: the submission rolls
back, its message returned to the composer and dropped from history (the loop
purge-repaints, no notice; `docs/input/interrupt.md`). On any turn-end — `StreamDone`, `Error`, *or* the Esc
interrupt (its `Kept` branch) — the loop pops the front queued batch (`App::drain_next_batch`) and
`start_turn`s it as the next turn (the remaining batches iterate at the
following turn-ends), so **Esc sends the front batch right away**; the drain
runs **under the Ctrl+O overlay too** (codex's queue dispatches at turn end
regardless of its Ctrl+T view, the transcript following the new turn live) —
dispatching records history and *queues* the user bubbles, which the return's
draw flushes, so invariant 4 holds.
`App` (`src/app/`) is pure state +
`on_key` (dispatched per `View`); `Action`, `Role`, `Message`, `StreamError`,
`InterruptedTurn`, `ToolStatus`, `ToolCall`, `TokenArrow`, `TurnStatus`,
`TurnSummary`, `HistoryItem`, `QueuedTurn`, `Toast`, `ToastKind`, `FileSearch`, `ResumePicker`, `View` live there too
(the `@`-picker primitives `AtToken`/`FileMatch`/`at_token`/`fuzzy_match`/`rank_files`
live in the pure `file_search` module, and the `/resume` primitives
`SessionMeta`/`SessionSummary`/`meta_line`/`item_line`/`parse_session`/`preview_of`/
`relative_age`/`rollout_rel_path` in the pure `session` module — `docs/sessions/resume.md`).

Typing a bare `/token` opens a **slash-command palette** below the input box (a
third live-region band): `App::command_menu` holds the highlight, the registry
`app::COMMANDS` (`SlashCommand { name, description, effect }` — currently
`/clear`, `/copy`, `/export`, `/init`, `/compact`, `/context`, `/usage`, `/resume`, `/model`, `/effort`, `/diff`, `/login`, `/settings`, `/theme`, `/mascot`, `/spinner`, `/hooks`, `/skills`, `/mcp`, `/plugins`, `/donate`, `/sponsor`, `/discord`, `/secrets`, and `/quit` — plus, right after `/model`, one row per speed tier the active model lists, `/fast`, `/ultrafast`, built from the listing by `App::commands` rather than registered, `docs/llm/fast-mode.md`) is filtered by `matching_commands`, and ↑/↓ scroll / Tab+Enter run
the highlighted command. It lists five commands at a time (`MENU_MAX_COMMANDS`,
the window centered on the highlight) over a dim `(n/total)` counter in the
names' column — the pickers' counter, saying which match the highlight is on of
how many the query matched. Descriptions line up in a column, and the selection
wears the `@`/`$` pickers' **`→ ` marker** (`MENU_MARKER`; every other row opens
on `MENU_INDENT`, its width in spaces, so the names share one column) and lights
up cyan whole (name *and* description the same colour) while the others are
dimmed grey; a miss's `No matching commands` sits in the names' column too. A command
dispatches an `Action`
(`/clear`→`Clear`, `/quit`→`Quit` (there is no `/help`: the palette itself is
the list of commands), **`/copy`→`Copy(String)`** — codex's `/copy`:
the pure core picks the last assistant message (`App::last_assistant_text`) and
the loop writes it to the system clipboard. That is arboard, then the user's
terminal: through `tmux load-buffer -w` inside tmux, whose default
`set-clipboard external` drops an application's own OSC 52, and through an OSC
52 escape elsewhere. The terminal half always runs inside a multiplexer and
over SSH, and is the fallback on a desktop. Then it shows a transient `Copied last message to clipboard` toast
(or a red `Copy failed` toast; with no response yet the pure core returns
`Toast(COPY_EMPTY_NOTICE)` instead — the `/export`/`/compact` empty rule — so
`No agent response to copy` is an info toast) — **a self-clearing
line above the box, not a scrollback bullet** (`docs/screen/toast.md`); the clipboard write is
the I/O boundary, the copy's routing and the `base64`/OSC 52 framing a tested pure core in `clipboard`;
see `docs/slash-commands/copy.md`, **and `/resume`→`OpenResumePicker`** — codex's `/resume`:
every conversation records to a rollout JSONL file (the recorder + dir scan at
the boundary, the format/parse in the pure `session` module) and the command
opens a full-screen alt-screen picker (`View::ResumePicker`,
`ui::render_resume_picker` — dense `❯ {age:12}{preview}` rows with the
selection lit on a full-width background tint, type-to-search, and codex's
Filter/Sort toolbar on the search row (`Filter: [Cwd] All   Sort: [Updated]
Created` — Tab moves the focus, ←/→ toggle, `Cwd`/`Updated` default),
Enter → `ResumeSession(path)` loading the file's history via
`App::load_session` and appending later turns to the same file; Esc clears the
query first then closes, Ctrl+C closes, mid-turn `/resume` is rejected with a
transient `Toast` (was a red `ErrorNotice`; `docs/screen/toast.md`) like codex; see
`docs/sessions/resume.md`, `smoke.sh` Phase 31. **`/model` and `/login` (the inline
pickers, `docs/llm/llm.md`) now open *mid-turn* too** — they only replace the
composer, never the running turn, so their old busy rejections are gone; their
confirmations are toasts (`smoke.sh` Phase 33). **And "only the composer" is
literal**: the three composer-replacing pickers (`/model`, `/login`,
`/settings`) keep the **streaming strip above themselves** — the running
tool's live cell, the `● Thinking…` block, the spinner status line, the
queued messages, the toast — exactly as the ↓ manager band does, sharing its
geometry (`ui::layout`'s `strip_above_rows` reserves the rows, `view_split`
splits the region with the view a bottom-pinned `Length` so a short terminal
squeezes the strip and not the view, `ui::live`'s `render_strip_above`
paints it, and the cursor seat comes from that same split); taking the whole
region hid exactly the turn the picker was opened beside — the reported bug,
which the band had first (`docs/llm/llm.md`, `docs/tools/background.md`,
`docs/screen/status-indicator.md`; the running cell's Ctrl+B hint is suppressed
while a picker is open, the permission-prompt rule, since the picker owns
every key). **`/model` opens on the lists it kept** (`docs/llm/model-cache.md`):
each provider's listing is written to `{config_home}/model-cache/{id}.json`
(temp file + rename, one file per provider so the parallel fetches never
share one) and an open shows it at once — nothing fetched under an hour old
(`llm::model_cache::MODEL_CACHE_TTL_SECS`), shown **and** fetched again
behind its rows once older, kept by another app version, or a self-hosted
server's (`auth = "optional_key"`: the kind of provider, not its address —
a loopback rule caught the smoke stub), and another server's listing
(`listing_source`, a SHA-256 of the wire, auth, bases and headers, never
the key) not shown at all. A fetch belongs to the **session**, not the
picker: `ModelSession`'s `model_cache::FetchLedger` keeps one live ticket
per provider, each with its own cancel token, and only the live ticket's
answer is kept or shown — written by the **loop** as it settles, the thread
a `/login` save runs on, so the verdict and the write are one step; closing
the picker cancels nothing (the answer is kept when it lands), a reopen
waits on a fetch still out from the same source rather than asking again
(`model_cache::plan` → `Await`) and retires one it will not wait on —
another source's, or one out past `FETCH_GIVE_UP_SECS`
(`FetchLedger::await_or_retire`) — so no answer lands over a list kept
since, a
`/login` save retires the fetch out for every provider the saved variable
configures (`tui::config::providers_reading`) and drops their kept lists,
quitting cancels them all, and a worker that panics still answers its
ticket (`tui::workers`' `AnswerOnPanic`). Every open and every **Ctrl+R**
(never a plain `r`, which types into the search; ignored while a fetch is
out) lays a round over the picker (`App::begin_model_round`), which takes
an answer only for a provider it waits on (`App::finish_model_fetch`) and
keeps a provider's rows through a refresh only when they were read from
the same source; a listing **replaces** its provider's rows, a failure
keeps them as an amber `not refreshed`, the counter says `updated 2h ago`
/ `refreshing…` and offers `ctrl+r to refresh` only when pressing it would
change something, and an open picker redraws every ten seconds with no key
pressed (`tui::view`'s `MODEL_PICKER_TICK_INTERVAL`) so a list that passes
a minute while it is read says so; `smoke.sh` Phase 155.
**`/init`→`Submit(INIT_PROMPT.trim_end())`** — codex's `/init`
(`docs/slash-commands/init.md`): the canned `prompts/init.md` prompt (generate
an `AGENTS.md` contributor guide, never overwriting an existing one) submitted as
a regular user turn — echoed as the `❯` message, recorded, checkpointed — that
the model's agentic tool loop answers by exploring the repo and writing the file;
mid-turn it is rejected with a `Toast` like `/compact` (codex's
`available_during_task = false`), it never records into the ↑-recall history,
and an Esc-undo of the turn restores the literal `/init` (palette reopened),
not the prompt. **The generated guide feeds back into the model's context**
(`docs/context/project-doc.md` — codex's project doc): every turn start re-reads the
project's `AGENTS.md` files (the pure `project_doc` module — nearest-`.git`
root→cwd discovery, the first of `AGENTS.override.md`/`AGENTS.md` per dir
read bytes-lossily, codex's 32 KiB cap via `ALTER_ZERO_PROJECT_DOC_MAX_BYTES`
with `0` disabling, each file rendered under its own `Contents of {path}
(project instructions, checked into the codebase):` heading — the override
captioned `not checked in` — behind the reference's override paragraph as the
`<system-reminder>`'s **instructions section** (`project_doc::instructions_section`;
codex's `# AGENTS.md instructions … <INSTRUCTIONS>` fragment is retired);
the read is
`tui::turn`'s `Session::start_turn` + a startup seed) into
`App::user_instructions`, and
`context::context_messages_full` wraps it with the listing sections
(`App::listings`) into the one block the derived context leads with
(`reminder::reminder_message`: the tags and the `Use the following contexts
and instructions:` preamble over the non-blank sections, empty when none says
anything) — in front of the post-`/compact` shape too, never entering
`history` — so the Ctrl+D view shows it and `App::estimate_context_tokens`
counts it.
**`/compact`→`Compact`** —
codex's manual compaction (`docs/context/compact.md`): the loop runs the summarization
turn on a one-off tools-free `LlmBackend::configure(cfg,
Some(COMPACT_SYSTEM_PROMPT), false)` over `context::conversation_messages` —
the summarizer's own system prompt and the conversation alone, never the
agent's persona or a `<system-reminder>` (`docs/context/background-compaction.md`,
`smoke.sh` Phase 170; the dummy scripts a text-only summary), the reply diverts into
`App::compact_buffer` (never rendered), and `StreamDone` appends the
`HistoryItem::Compaction` marker + commits the cyan `● Context compacted`
cell; mid-turn it is rejected with a `Toast` like `/resume`, an empty derived
context with `Nothing to compact` (`smoke.sh` Phase 50)).
**`/clear` mid-turn is a kill**, not codex's
"disabled while a task is in progress" rejection: `App::clear_conversation`
wipes history, the streaming buffer, the running tool, the status, and the
queued backlog (recording no partial/notice/summary; ↑-recall survives), and
the loop's `Clear` arm cancels + reaps the backend and drains its channel —
the Esc-interrupt dance minus the commits — before the blank repaint, so
nothing can stream into the cleared screen (`smoke.sh` Phase 16). Adding a command later is a one-line `COMMANDS` entry plus an effect arm
in `App::run_selected_command`; the palette/filter/scroll don't change. **Ctrl+C
first clears a non-empty input** (codex's composer-clear: one press empties the
draft — recording it in `App::input_history` so ↑ brings it back, closing the
palette, never touching a streaming turn — and only an empty-input Ctrl+C quits;
an open Ctrl+R search wins over both: that Ctrl+C only cancels the search,
restoring the pre-search draft; the Ctrl+O overlay has no input box, so Ctrl+C
there always quits).

## Working style

Two practices shaped this codebase — TDD and design-first. Follow them as
standing instructions.

### Test-driven development (rigid — this is how the tested crates are built)

The Iron Law: **no production code without a failing test first.** Work in
Red → Green → Refactor cycles:

1. **Red** — write one minimal test naming the behavior you want, then run it and
   **watch it fail for the right reason** (feature missing, not a typo). A test
   you didn't see fail proves nothing.
2. **Green** — write the *minimal* code to pass. No speculative features (YAGNI).
3. **Refactor** — clean up with tests staying green.

If you wrote production code before its test, delete it and re-derive it from the
test. `src/main.rs` + `src/tui/` are the **only** exception (terminal I/O
boundary) — verify changes there by running the app and `scripts/smoke.sh` in
tmux, not unit tests. Every
gate (`fmt`, `clippy -D warnings`, `test`) must be clean before you call work done.

### Design before implementing (for features / non-trivial changes)

"Add X" / "build X" states *what*, not "skip the design." Before non-trivial work:
explore the existing code, ask clarifying questions one at a time, propose 2–3
approaches with a recommendation, and get agreement on a design first. Capture the
agreed design in `docs/` — in the folder whose code it covers, listed in that
folder's `README.md` and `docs/README.md` — and keep `docs/architecture/design.md`
updated when behavior changes
(it already documents the architecture and known limitations). Trivial,
self-evident edits and bug fixes with an obvious cause don't need this ceremony —
but bug fixes still get a failing test first (TDD applies to fixes too).

## Conventions

- **All styling is centralized** in `ui/theme.rs` — the glyphs and geometry
  as `const`s, and every **colour** as an accessor function of the same name
  (`tool_ok_color()`, `menu_selected_color()`, …) that reads the **active
  theme's** palette (`ui/palette.rs`, one `Palette` table of twenty
  roles per `/theme` entry; `docs/rendering/theme.md`). A new colour is a new role on
  `Palette` filled in every table plus its accessor; a new theme is one
  table; and a colour is never written as a literal `Color::Rgb` outside
  `palette.rs`, since a literal is a colour that ignores the theme. The
  accessors name — bullets,
  prompt, colours (including the red error bullet and the cyan system bullet),
  border, the tool-call styling (`TOOL_*` — dim-waiting/grey-running/green/red status
  colours (`tool_waiting_color()` for a batch's not-yet-run `⎿ Waiting…` calls,
  `docs/tools/parallel-tools.md`), the
  `⎿` peek prefix, the `(ctrl+o to expand)` hint), tool-view chrome
  (`TOOL_VIEW_*`), the thinking stream (`REASONING_*` — it *borrows* the tool
  cell's `TOOL_BULLET`/`TOOL_RESULT_PREFIX` while it runs rather than owning a
  glyph, so its own consts are the dim italic `reasoning_text_color()`/
  `REASONING_TEXT_MODIFIER` the chain-of-thought renders in, the
  `REASONING_RUNNING`/`REASONING_DONE` labels, the near-white
  `reasoning_shimmer_base()` the live label's sweep rests at (codex's grey
  would read as dim), the `reasoning_label_color()` the settled
  line takes from `status_done_color()` on **both** surfaces, and the
  `REASONING_PEEK_LINES` (3) live tail window — see `docs/rendering/thinking-stream.md`), the transcript timestamp (`timestamp_color()` — the dim
  `hh:mm AM/PM` stamp right-aligned on its own line under the *user* message,
  the only stamp shown, only in the Ctrl+O view), the status
  indicator (`STATUS_*` — the comet style's white head + mid-grey
  `spinner_tail_color()` fading tail + dim walls and the
  `SPINNER_FRAMES`/`SPINNER_INTERVAL` animation, dim metrics, the `↓`/`↑` arrows
  and `…` ellipsis, the `STATUS_INTERRUPT_HINT` (`esc to interrupt`, the detail's
  closing clause), the dim committed-summary colour, and `STATUS_ROWS`/`STATUS_GAP_ROWS`;
  the verb's white shimmer wave is the `SHIMMER_*` consts — base/highlight
  colours, sweep period, padding, band half-width, max blend — a port of codex's
  `shimmer_spans`; the verbs themselves are `STATUS_VERBS` in `app/turn.rs` —
  each a `StatusVerb` pairing the live form with its past tense, rotated every
  `VERB_ROTATION` (30 s) by `App::set_status_times` and walked on across turns,
  the summary reading the past tense of the verb the line last wore — sixty
  of them, each held by a test to the catalog's rules (never a generic
  process word like `Generating`, never a word the strip already uses, a
  regular verb, short enough to read whole, and the four the table retired
  still restoring from old rollouts via `session::RETIRED_STATUS_VERBS`), the
  walk starting on a **random** verb per session — the boundary's entropy
  through the pure `StatusVerb::opening_index` into `App::seed_status_verbs`
  at bootstrap (the `seed_tips` pattern; an unseeded `App`, every unit test,
  opens on the table's first entry, `Hatching`), every agent's first turn
  (`AgentRun::with_first_verb`) and the `/spinner` preview opening on that
  same `App::first_status_verb`, and `ALTER_ZERO_FIRST_VERB` pinning it by
  name for a run (`docs/screen/status-indicator.md` *The verb catalog*); a table
  edit means pasting the new `SUMMARY_RE`, `SUMMARY_TURN1…3` and `VERB_TURN1`
  lines the turn test names into the smoke scripts, whose `lib.sh` pins the
  suite's first verb to `VERB_TURN1`; `docs/screen/status-indicator.md`), the
  slash-command palette (`MENU_*` — the `MENU_MARKER` `→ ` and its
  `MENU_INDENT` two-space inset, which every band below the box that lists
  something to pick opens its rows on (its placeholder rows on the inset), the
  `MENU_DESC_COL` description column, the cyan/dimmed colours that light up the
  whole selected row — name and description alike — the `MENU_MAX_COMMANDS`
  (5) window over its dim `(n/total)` counter, and the `MENU_MAX_ROWS` (8)
  ceiling the band keeps where descriptions wrap), the `@` file
  picker (`FILE_MENU_*` — it reuses the palette's `menu_selected_color()`/
  `menu_dim_color()`, additionally bolding the query-matched characters; the
  columned row geometry is the palette's `MENU_MARKER`/`MENU_INDENT` (the
  selected `→ ` and the matching inset), `FILE_MENU_GAP` (name column = widest visible
  name + gap), `FILE_MENU_TYPE_WIDTH` with the `FILE_MENU_FILE_LABEL`/
  `FILE_MENU_DIR_LABEL` kind labels pinned at the right edge, and
  `FILE_MENU_ROOT_DIR` (`./`) for root-level parents, with a
  `FILE_MENU_MAX_ROWS` (5) cap over the palette's dim `(n/total)` counter —
  `FILE_MENU_PARTIAL_MARK` (`+`) closing its total when the walk stopped at
  its cap — and the `FILE_MENU_SEARCHING`/`FILE_MENU_NO_MATCH`
  placeholder rows; `file_menu_rows`/`file_menu_lines`/`file_menu_row` mirror the
  palette helpers, the row count the built line count like `menu_rows`, the
  window the palette's `centered_window` — see `docs/input/file-search.md`), the `$`
  skill picker
  (`SKILL_MENU_*` — only its own `SKILL_MENU_MAX_ROWS` (5) cap and
  `SKILL_MENU_NO_MATCH` placeholder: it reuses the file picker's
  marker/indent/`FILE_MENU_GAP` geometry and the palette colours, bolding the
  matched name characters the same way, the description column `…`-cut at the
  width, and the palette's dim `(n/total)` counter under the rows;
  `skill_menu_rows`/`skill_menu_lines`/`skill_menu_row` mirror the file
  helpers, the row count the built line count like `menu_rows` — see
  `docs/input/skill-mentions.md`), the `?` shortcuts
  band (`SHORTCUTS*` — the entry list in its column-major reading order, the
  `SHORTCUTS_MIN_ROWS` floor, the `SHORTCUTS_MIN_GUTTER`/`SHORTCUTS_MAX_GUTTER`
  range the spare width widens the gaps over, the `… +N more` marker of a band
  cut by a short terminal, and the cyan key / dim label colours; the layout is
  `ui/menu.rs`'s private `ShortcutsGrid`, the fewest rows whose columns fit the
  width whole — in the labels' terse wording (`terse_label`, their leading
  ` for`/` to` dropped) only where the full one cannot make two columns — and
  the band's height is `shortcuts_lines`' built line count,
  so every width's grid reserves its own rows — `docs/input/shortcuts.md`), the
  inline `/settings` menu (`SETTINGS_*` — it
  reuses the `/model` picker's frame, header (`SETTINGS_TITLE` over the dim
  `SETTINGS_SUBTITLE`, `model_view::picker_header`), indent, `❯` prompt, `→`
  marker and cyan selection, adding only the value column's geometry (`SETTINGS_VALUE_GAP`,
  sized off the widest visible label) and its two-tone colouring
  (`settings_value_color()` for a live value, `settings_value_off_color()` for the
  `SETTINGS_OFF_VALUES` — `false`/`default`/`0`/`disabled` — and anything
  unavailable), the `SETTINGS_HINT` key line, `SETTINGS_NO_MATCH`,
  and `SETTINGS_MENU_MAX_ROWS` (five rows) — the cursor seated on the search line
  `cursor_position` finds in the page `settings_view_lines` builds
  (`view_prompt_row`, since a short terminal's rungs move it up), the page
  height the built line count — `docs/architecture/view-flow.md` — see
  `docs/config/settings.md`), the queued entries (the `QUEUED_INDENT` two-space
  inset, `queued_rows`/`queued_lines` — uncapped; a text `Messages` batch
  rendered by `message_lines(Role::User…)` and a standalone `Shell` command by
  `message_lines(Role::Shell…)` (the red `! ` header), so they reuse the
  user-/shell-message style, with a blank row dividing each entry from the next),
  the
  session footer (`FOOTER_*` — the two-space `FOOTER_INDENT`, the ` · `
  `FOOTER_SEPARATOR`, the dim `footer_color()`, plus the cyan
  `footer_focus_bg()`/`footer_focus_fg()` that light the ↓-focused shell-count
  segment (`docs/tools/background.md`); `footer_rows`/`footer_line`,
  ellipsis-truncated at narrow widths, with `display_cwd` formatting the
  `~`-relative path), the transient toast row above the box (`TOAST_*` — the
  two-space `TOAST_INDENT`, the dim `toast_color()` (info) / `toast_error_color()`
  (failure — the theme's red mixed `TOAST_ERROR_DIM_MIX` of the way toward the
  dim, a softened red that still reads as red); `toast_rows`/`toast_line`,
  ellipsis-truncated like the footer — see
  `docs/screen/toast.md`), the Ctrl+R search line that takes the footer's slot while
  a search is open (`SEARCH_*` — the dim `SEARCH_PROMPT`, the cyan
  `search_query_color()` shared by the bold accept/cancel hint keys, the red
  `SEARCH_NO_MATCH` notice, and `SEARCH_HIGHLIGHT` — the reversed+bold styling
  of the query occurrences in the previewed match; `search_line`, the
  query-end cursor in `cursor_position`, `highlight_row_spans`), the Esc-Esc
  backtrack (`BACKTRACK_*`/`SHORTCUTS_BACKTRACK`/`TOOL_VIEW_HINT_BACKTRACK` —
  the primed `esc again to edit previous message` hint that takes the same
  footer slot (`backtrack_hint_line`), the preview's reversed user-message
  highlight + scroll target from the single `transcript_build` walk
  (`transcript_selection`/`backtrack_scroll`), and the overlay's swapped
  key-hint row; see `docs/input/backtrack.md`), the `!`
  shell mode (`SHELL_MODE_*`/`SHELL_BULLET` — the red `Shell mode` footer
  hint (`shell_mode_line`) and the red `! ` that doubles as the composer
  prompt while `App::shell_mode` is on and as the `Role::Shell` exec-cell
  header bullet in `message_lines`; shell `tool_lines`/`tool_full_lines` are
  headerless `⎿` blocks — inline the **whole** output, **never folded**
  (`result_full_block`: the user ran the command to read its output, so
  nothing waits behind a `… +N lines (ctrl+o to expand)` hint — that fold
  is the backend `bash` cell's alone), every row aligned under the corner
  (`result_row` does the corner/continuation indent; a line wider than the
  terminal **word-wraps with spaces preserved** like the Ctrl+O view
  (`wrap_output`) rather than clipping; `docs/rendering/long-lines.md`), `⎿ Running…`
  live, the same rows uncapped in the Ctrl+O view;
  output over `tui::shell`'s `SHELL_OUTPUT_MAX_BYTES` is **capped in memory** as it's
  read (`tui::shell::append_capped`, codex's pattern — bounds peak RSS so `! tree ~/`
  can't spike memory; the dropped tail is gone, not saved) and both the
  inline cell and the expanded one
  append a dim `TOOL_TRUNCATED_MARKER` (`…`) when `tool.truncated` —
  kept flush by `conversation_lines`), and
  the live-region row geometry (`GAP_ROWS`/`STATUS_ROWS`/`STATUS_GAP_ROWS`/`INPUT_CHROME_ROWS`/`LIVE_MIN_HEIGHT`;
  the status + gap strip shows *while a turn is active*, and the preview + gap
  is added *only when there's content to preview* (`strip_rows(streaming,
  preview_rows)`/`preview_rows` — the **count** of preview content rows: 0 idle,
  1 for a streaming reply or `!` shell run, N for a running backend tool's whole
  cell (or the whole parallel `tool_queue`: every batched call's cell, running +
  `⎿ Waiting…`, blank-separated — `docs/tools/parallel-tools.md`); the pre-stream pause
  reserves **no** empty preview row, like codex, and `preview_budget`/
  `fitted_preview_rows` clamp the count to the rows the region actually has —
  `docs/rendering/table-streaming.md`) —
  (`render_live` draws the status line under the preview's gap, or at the strip
  top during the pause) — with the
  **queued messages stacked below the status, *above* the box** (`queued_rows`,
  user-message style), the
  command palette *or* the shortcuts band forms the band *below* the box —
  `menu_rows` + `shortcuts_rows` — and the session footer takes the region's
  **last** row whenever no band is open (`footer_rows` — the band displaces
  it) — so the box's
  dynamic `live_height` is streaming-, queue-, band- and footer-aware, and idle with no band
  there is exactly one blank above the box: the committed spacer after the last
  message. `render_live` and `cursor_position` share the `input_box` helper, which
  reserves the band and footer so the cursor stays put when they open; `tool_lines`
  and `tool_view_lines` share `tool_header`). Retheme or re-size there, not inline.
- **The agent's own name is one constant** — `alter_zero::APP_NAME`. Every
  string in which the app speaks its name reads it: the startup banner's title
  (`ui::theme::HEADER_NAME`) and the `AskUserQuestion` cell's headline
  (`ask::ANSWERED_HEADLINE`, pinned to it by a test). Wording ported from a
  reference tool arrives carrying **that** tool's product name — `User answered
  Claude's questions:` was exactly that — so when you port a user-facing
  sentence, re-read it for whose name it says.
- **A tool schema's prose is short, concrete, and direct** — every word of a
  `description` rides in *every* request that offers the tool, so the model
  pays for it on each turn and a hedge buried in a clause is a hedge it may
  skim. Say the one thing the parameter is and stop: `The absolute path to
  the file to read.`, `The absolute path to the file to write (must be
  absolute, not relative).`, `The absolute path to the file to modify.` — the
  reference's own wording, one sentence, no restated fallback behaviour (a
  relative path still resolves; saying so invites one). The `read`/`write`/
  `edit` path params are pinned to that shape by a test
  (`file_tool_path_params_instruct_absolute_paths`, which checks both the
  lead-in and the length), and the same rule governs the tool descriptions
  around them: state the capability and its sharp edges, drop the padding.
- **The README is the front door, not the manual.** It answers three
  questions — *what is this*, *why would I use it*, *how do I start* — and
  stops. Everything else already has a home: the mechanism and the design
  rationale in `docs/`, the complete statement of what leaves a machine in
  `TELEMETRY.md`, what changed between versions in `CHANGELOG.md`. **A
  feature landing does not earn a README section.** The daily update check
  got a four-sentence paragraph in the install flow and it came straight
  back out: it explained a background request, an env var and an off switch
  to a reader who was two lines into running one command — the same rule
  `docs/distribution/telemetry.md` had already written down for the ping ("a privacy
  statement is a document someone goes looking for, not a section they
  scroll past"). What stays in the main flow is what the reader needs *at
  that moment* in order to act — the one-liner, and the sentence saying the
  script checksums what it downloads and names the directory it installs
  into, because trust asked for on a screen is trust earned on that same
  screen. Everything needed only *sometimes* — environment variables, a
  manual install, the slash-command table, the keyboard map, the `--help`
  block, the config paths — folds into a
  `<details><summary><strong>…</strong></summary>` block, the README's own
  established shape for it, so the page stays short while the fact stays
  reachable. Write for someone deciding whether to run this at all, not for
  someone who already has: a sentence that begins "it also…" is usually a
  `docs/` sentence.
- **Never build a `Value` tree of a body you read a few fields out of.**
  Resident memory is a feature here — the app idles in the user's terminal
  all day, and glibc does **not** return a freed tree's pages to the OS
  (thousands of small interleaved allocations coalesce into nothing), so a
  parse that spikes is a parse that *stays*. Deserializing OpenRouter's
  669 KB `/v1/models` list into `Vec<serde_json::Value>` cost **+6.5 MB
  resident, permanently**, to read seven keys per record — one `/model` open
  took the process from 16 MB to 25 MB and left it there. The shape that
  fixes it is `Vec<&RawValue>` (borrowed slices of the body, `serde_json`'s
  `raw_value` feature) decoded **one record at a time** (`entry_of`), which
  keeps peak at a single record and leaves the field-reading code untouched:
  ~0.4 MB for the same list. Measure with `cargo run --release --example
  mem_probe` (`--dom` isolates the old shape) and gate with
  `tests/model_parse_memory.rs` (its own test binary — `VmRSS` is
  process-wide, so the reading needs a test with nothing running beside it).
  Bound network reads too (`MODELS_BODY_MAX_BYTES`, the
  `SHELL_OUTPUT_MAX_BYTES` posture), and see `docs/performance/memory.md` for the
  end-to-end numbers plus what measured as noise and stays unchanged
  (`ModelPicker::matches`' per-keystroke churn; the marginal cost of a second
  cached HTTP client — the models fetch shares the chat client for the
  thread, the pool and the warm connection, not for megabytes). The rule's
  picture-shaped twin: **never decode a picture whole to make a small one,
  and never decode what you were handed encoded** — `images::fitted` streams
  a PNG's rows into its fitted size and `clipboard::linux` streams the
  clipboard's PNG to disk, because a screenshot is the largest allocation
  this process ever makes and glibc's dynamic `mmap` threshold turns the
  second such allocation into a permanent one (three pasted screenshots
  measured a 103 MB process the other way; `docs/performance/memory.md`). And its
  request-shaped third coat: **never allocate anything picture-sized per
  turn** — an attachment is encoded once per session and shared
  (`images::attachment`, `AttachmentUrl`), and the request body is
  serialized from the messages by reference **as it uploads**, through a
  pipe of small chunks (`llm::body::streamed_request`, every wire's request
  a typed, borrowing `BodySource`) — never built whole; a change that
  rebuilds the conversation as a `Value` per round, clones a `data:` URL
  into a `String`, or buffers the body is the wrong change,
  because each such block lands on a thread arena's heap and stays (an
  exactly-sized body freed per round measured a body's worth per arena) —
  which read as "RAM grows every message" (`tests/image_turn_memory.rs`
  gates it, `examples/image_turn_probe.rs` and `scripts/turn_mem.sh`
  measure it).
- **All width math goes through `cols()`** (display columns via `unicode-width`),
  never `chars().count()` — so CJK/emoji wrap and pad correctly. Measuring right
  is only half of it: a **wide glyph occupies one `Buffer` cell plus a blank
  shadow** for each column it covers, and ratatui only skips those shadows inside
  `Buffer::diff`. **Every** paint that hands cells to `Backend::draw` directly
  must go through `term::visible_cells` — there are three (`draw_lines` for
  scrollback + `reflow`, `blit` for the live region, `draw_overlay` for the alt
  screen), and missing any one leaves the bug alive in that view alone. Printing
  a shadow spends a third column on a two-column glyph, shifting the rest of the
  row: the emoji that tore a table's right border off the grid
  (`docs/rendering/table-streaming.md` *Wide glyphs*, `smoke.sh` Phase 41). The same
  emitter owes the **graphics protocols** two more rules (`docs/rendering/images.md`): a
  `CellDiffOption::Skip` cell is never written (the escape already painted
  those columns, and a space over them punches a hole in the picture), and the
  shadow count comes from `Cell::cell_width()`, never
  `cell.symbol().cell_width()` — an image cell's symbol is hundreds of bytes of
  escape and exactly one column on screen, and only the `Cell` impl honours the
  `ForcedWidth` that says so. `Buffer::diff` honours both itself, so the diff
  paths came for free; `visible_cells` is the one that had to learn them.
- **The input line is a `textarea::TextArea`, not a `String`.** Route all editing
  through it (`insert_char`/`delete_backward`/`move_*`/`take`/…), never raw string
  `push`/`pop`; read it with `.text()`. Its cursor is a byte offset on a grapheme
  boundary and the wrap cache is filled by the render path (`wrapped_rows`), which
  is why `App::on_key` (and so `move_up`/`move_down`) stays width-agnostic. The
  textarea wraps faithfully (preserving spaces) into byte ranges — distinct from
  `ui::wrap_text`, which is for the **assistant's markdown** and collapses
  whitespace (a user's own bubble, a `!` shell header and a `Bash(…)` header
  keep what was typed — `ui::wrap_output`). Every field that renders it sizes
  its text width through `ui::layout::text_field_width`, which keeps **one
  column for the caret**: a word that would land in the field's last column
  wraps to the next row (Claude Code's rule), so the caret always has a cell
  on its own row and the box never grows an empty row for it. See
  `docs/input/textarea.md`.
- **Adding a lifecycle-hook event** (`docs/extensions/hooks.md`) is *one defaulted method
  on `llm::hooks::HookSink` plus one call site*. That property is the design;
  a change that makes it untrue — a closure per event on `run_agent`, a new
  `StreamEvent` variant for a verdict that `Approval::Reject` already
  expresses — is the wrong change. Anything a hook must **block** on runs on
  the backend's own thread and **must poll the turn's `CancelToken`** on the
  20 ms cadence, or Esc silently stops working for as long as the hook takes.
- **A picture is reserved in `ui` and drawn at the boundary** (`docs/rendering/images.md`).
  Pure line builders never open an image file: they call `images::place` and
  emit marked blank rows, and `ImageStore::stamp` turns them into a picture in
  the four paint paths. A change that opens a file from `ui`, or that draws in
  three of those four places, is the wrong change — and `fit_cells` must keep
  agreeing with `ratatui_image`'s own `Resize::Fit` to the cell, which its
  differential test is there to keep true.
- **A framed inline view hugs its rules** (`docs/architecture/view-flow.md` *The frame hugs
  its content*). A composer-replacing page is its top rule, its content and
  its bottom rule: the first row of content sits straight under the opening
  rule and the last straight over the closing one, with blank rows only
  *between* sections. A new view's tests walk its states through
  `assert_frame_hugs_content` — a height-aware page at every height, since
  each rung of a short terminal's ladder is a framed page too — and a cursor
  seat counted from either rule counts no padding row. A reserved overflow
  slot is no exception: one that would sit straight under a rule (the
  `/secrets` window without its header, `/donate`'s lone address) goes,
  with its pair, rather than hug the rule blank.
- **Swapping in a real AI** means implementing `stream::ReplySource` (use `DummyAi`
  as a template) and changing the single `let backend = …;` line in
  `tui::event_loop::run`. `spawn(prompt, images, tx, cancel)` hands you the text prompt
  **plus** the paths of any Ctrl+V-pasted images (`images: Vec<PathBuf>` — codex's
  `UserInput::LocalImage` typed channel; a real vision backend reads each file and
  attaches it, the dummy only acknowledges the count — see `docs/input/image-paste.md`).
  Stream `StreamEvent::Chunk(..)` per token on the `tokio`
  `UnboundedSender` (its `send` is sync — callable straight from your background
  thread, no runtime needed), poll the `CancelToken` so a quit can stop you, then
  send `StreamEvent::StreamDone` — or `StreamEvent::Error(msg)` on failure. For tool calls, optionally
  stream `StreamEvent::ToolCallDelta(fragment)`s as the model *generates* the call
  (its `name`/`arguments` pieces as `ToolCallFragment`s, each under the call's
  slot in the round — counted like reasoning so the tally ticks while the call
  is produced, and previewed for a `write`, `docs/tools/write-streaming.md`), then send a
  `StreamEvent::ToolStart{name,args}`, optionally stream `ToolOutput(chunk)`
  live-output deltas while the tool runs (the running cell tails them —
  `docs/tools/tool-streaming.md`; the real `bash` executor streams completed lines),
  then a `ToolEnd{output,ok,truncated}`
  (`truncated: false` from a backend tool — only the `!` shell runner caps); wrap a reasoning
  phase in a `ThinkingStart`/`ThinkingEnd` pair to drive the `Thinking for Ns`
  status, streaming each reasoning delta as a `ThinkingChunk(text)` in between so
  the token tally keeps ticking while the model thinks (the text is never shown —
  only counted; see `stream::turn_events` for the dummy's interleaved script). Return
  your real model id from `model_name()` — the session footer under the box
  displays it. A real backend's own first-token latency replaces `DummyAi`'s
  artificial `STARTUP_DELAY` (the deliberate pre-stream pause that shows off the
  status indicator); the loop already counts the user's input into the tally
  (`↑`) at turn start, so the status reads `↑ N tokens` until your first chunk.
  The loop and
  rendering treat chunks and tool output as opaque text, and count the status
  tokens app-side with a vocabulary-free, provider-agnostic estimate via the
  `app::count_tokens` → `tokens::estimate` seam (`docs/context/token-estimate.md`:
  one pass pricing what every byte-pair tokenizer does with words, digits,
  indentation and punctuation, fitted between `o200k_base` and
  `cl100k_base`, nothing loaded or resident) —
  **as the live estimate between usage frames**: a real
  backend forwards each round's final `usage` frame as `StreamEvent::Usage`
  and `App::apply_usage` snaps the tally to the provider's own accounting
  (the `Done for Ns` summary appending `· {n} tokens ({c} cached)`), and every
  request is shaped for **prompt caching** — `llm::cache`'s `cache_control`
  breakpoints on the models that need them (OpenRouter's `~vendor/…-latest`
  aliases included), a per-session `prompt_cache_key` (+ OpenRouter
  `session_id`) for affinity — the ChatGPT backend keying on Codex's
  `session_id`/`conversation_id` **headers** instead, the body key alone
  earning it no cache reads at all (`chatgpt::session_headers`) —
  `stream_options.include_usage` in the payload, and the receipt naming both
  cache halves, `(8k cached · 1.2k written)`; every wire's cached numbers are
  the provider's own, never estimated, and `tests/live_caching.rs` proves each
  provider on the wire — see `docs/llm/prompt-caching.md`. The derived context
  replays every tool round **as the wire carried it**: the provider's own
  call ids, announced first by `StreamEvent::RoundCalls` and stamped onto
  the records with a per-round `batch` number and each call's `position`
  in the round, a batch's calls — task calls and subagent launches included
  — in one `tool_calls` message in the model's order (a subagent group's
  record lands ahead of the round's ordinary cells; the position sorts it
  back), so the
  cached prefix survives a `/resume`, a backend rebuild and a restart, with
  the backend's retained last request (`llm::wire_history`) covering what
  no record can.
  **The real `LlmBackend` also drives an agentic tool loop** (`docs/tools/tools.md`):
  it offers the model `bash`/`read`/`write`/`edit` as Chat Completions function
  tools, and `llm::agent::run_agent` streams a round, runs the tools the model
  requested (emitting the same `ToolStart`/`ToolEnd` events the dummy scripts,
  via the `llm::exec::ToolExecutor` seam), feeds the results back, and loops
  until the model answers with plain text — a reply that answers *nothing*
  (empty, or cut off at the output cap: `RoundOutcome::CutOff`, read off each
  wire's stop reason by `StreamOutcome::stop_reason`) is answered with a
  continuation prompt recorded as a `HookNote`, two in a row at most, then a
  red error (`docs/llm/unfinished-replies.md`); a call the cap cut off part-way
  never runs — answered as cut off where the wire kept it half an object,
  named by the continuation where the wire dropped it
  (`StreamOutcome::unfinished_call`), its streaming preview dropped with its
  round (`ToolDrafts::drop_unannounced`). The pure pieces — the tool defs +
  edit engine (`llm::tools`), the streamed `tool_calls` accumulator
  (`llm::openai::ToolCallAccumulator`), and the loop itself — are unit-tested;
  the executor's file/process I/O is boundary code. Tools are on by default,
  off via `ALTER_ZERO_TOOLS`. A `read`/`edit`/`write` cell renders its output as
  a **numbered file change** (codex's `diff_render` look in the `⎿` gutter —
  `ui/file_cell.rs`'s `file_cell_lines`): the executor emits `Wrote {N} lines to {path}`
  over the numbered contents, `Updated {path} (+A -D)` over numbered diff
  (both heads showing the cwd-relative `tools::display_path` — `../` climbs
  outside the cwd — while the header records the argument verbatim and
  **shows** it by the **path display rule** — `llm::tools::header_path`,
  `display_path`'s sibling over one lexical core, carried by the session
  policy `app::PathDisplay`, `docs/tools/tools.md` *Path display*: relative under
  the cwd (`hello.py`),
  `~`-relative outside it but under home (`~/hello.py`), absolute elsewhere
  (`/tmp/x.py`) — applied by `ui::tool_header_lines` at render time, inline,
  in the live strip, in Ctrl+O, on the permission prompt's target row and on
  the agent rows that name a file alike, from a cwd + `$HOME` policy the
  boundary injects once (`App::set_path_display`), so Ctrl+D, the rollout,
  the classifier's action log and the permission rules keep the absolute
  path the model sent; the legacy `Created {path} ({N} lines)` head still
  parses for old rollouts)
  **hunks** (3 context lines, `⋮` between distant hunks — the pure
  `tools::render_numbered_content`/`render_numbered_diff`) — but **only on the
  cell**: a `write`/`edit` resolves through the ask tool's two-text split
  (`ToolOutcome::context` → `ToolAnswered` → `ToolCall::context_output`) and
  what the *model* reads is one line — `File created successfully at: {path}
  (file state is current in your context — no need to read it back)` /
  `File overwritten successfully at: {path} (…)` (an overwrite says so
  rather than borrowing `edit`'s verb — that the file already existed is a
  fact only the executor knows) / `The file {path} has been updated
  successfully. (…)`
  (`tools::write_ack`/`edit_ack`; a multi-occurrence `replace_all` adds
  `Replaced {n} occurrences.`, a no-op write and a failure both stay
  single-text). That clause
  is honest because every call now records the model's **verbatim arguments**
  beside the lossy header summary (`ToolCall::arguments`, carried on
  `StreamEvent::ToolStart` and taken as a **parameter** of `App::start_tool`
  rather than a `set_tool_note`-style follow-up call — a note is optional and
  conditional, while every backend call has arguments, so a second call a
  future path could forget would drop them into the silent summary fallback;
  round-tripped through the rollout) and
  `context::reconstruct_arguments` replays them whenever they parse as an
  object — so a `write`'s `content`, an `edit`'s two strings and a `bash`
  call's `wait` all ride the *call* now instead of being rebuilt from
  `{"file_path": …}`, with the old per-tool reconstruction left as the fallback
  for pre-field rollouts and the `!` shell. Both file schemas close with the
  matching sentence (*do not read the file back to check it*), since a model
  that cannot see why the result shrank reaches for a verifying `read` that
  uploads the file twice; `docs/tools/tools.md`, `docs/context/context.md`. Or — for `read` —
  the file numbered by `tools::format_read` in the **same** `{n:>W} {text}`
  gutter (dynamic-width numbers + a space, not the old `cat -n` tab; the UI
  synthesizes the `Read {N} lines` corner; a `read` of an **image**
  (png/jpg/jpeg/gif/webp) instead returns the concise
  `Read image ({format}, {W}x{H}, {size})` fact line while the pixels ride
  `ToolOutcome::image` as a base64 `data:` URL —
  `run_agent` attaches them after the round's tool results as a user-role parts
  message (tool-role content rejects image parts on most providers) and
  `context_messages` replays the same note on later turns from the output
  marker, the path served from the session's one shared encoding like a Ctrl+V
paste (`images::remember_attachment`, `docs/performance/memory.md`); and a model
  whose `/v1/models` record says it **can't** see images (`ModelEntry::vision`
  — detected beside the reasoning support, riding the selection into
  `ModelConfig::vision` and `config.json`) degrades gracefully instead of
  letting the provider 404 the turn: the `read` tool declines the image with a
  recoverable error, attachments become `[image omitted: …]` notes in
  `build_messages_for`, and a Ctrl+V paste raises a red toast;
  `docs/tools/tools.md` "Image reads"/"Vision detection"). The cell re-styles those rows — dim
  line numbers, green/red signs (`read`/`created` have none), the content
  syntax-highlighted by the path's extension, added/removed rows on
  dark-green/red background tints (`TOOL_DIFF_*_BG`), a 10-row inline peek
  (`FILE_PEEK_LINES`, a ceiling: every line it starts shown whole while the
  rows left hold it, the one that needs more cut on the tenth with a `…`)
  with the `… +N lines` hint, everything in Ctrl+O;
  unparseable output (old rollouts, error bodies, a `read` placeholder) keeps
  the legacy rendering. And where a `-`/`+` pair is an **edit** of a line
  rather than a replacement of one, the **characters that actually differ**
  are lifted off the row tint onto a brighter one and bolded
  (`ui::inline_diff`, `TOOL_DIFF_*_MARK_BG`, `docs/rendering/inline-diff.md`): the muted
  row tint answers *did this line change*, the bright mark answers *where*, so
  `Bruce Rivera` → `Bruce Rivero` marks the `a` and the `o` instead of painting
  two flat blocks the eye has to compare character by character. The one
  constraint the whole design serves is that **only what changed is
  coloured** — the units are grapheme clusters, not words, because painting all
  of `Rivera` says the surname changed when only its last letter did; adjacent
  changed units coalesce into one run but unchanged text between two changes is
  **never** bridged (the `0`s of `8080` → `9090` stay plain), and a `1` that
  became `10` marks the added `0` alone, leaving the untouched `1` plain. The
  removed row's marked run escapes that row's `DIM` (dimming the one thing the
  eye is meant to find defeats marking it), its ink is held to 3:1 against the
  mark (`INLINE_DIFF_MARK_MIN_CONTRAST`, `wrap::legible_on` — the mark sits at
  a middle brightness a comment's grey can match, 1.0:1 in Dracula, so a
  syntax colour that won't read there is lifted toward the theme's text just
  far enough while one that reads keeps its colour), and a pair too dissimilar to be an
  edit is deliberately left flat, since a *replaced* line has no "what changed"
  to point at and would come back speckled with whatever letters the two texts
  coincidentally share (`refine_pair`'s guard, measured in non-whitespace
  columns so a shared indent never reads as similarity). Cost is held by a
  common prefix/suffix trim plus a cheap upper-bound check before any LCS table
  is filled. It is derived from the parsed body rather than recorded, so the
  model-facing output, the rollout and the derived context are byte-identical
  and **old rollouts light up too**; both body builders share the pass, so the
  Ctrl+O expansion and the **permission prompt's preview** — where "what
  exactly am I approving?" is load-bearing — get it as well. The backend's **system prompt** is assembled from two
  `include_str!`d markdown files — the persona (`prompts/alter_zero.md`, or
  the run's own when `--system-prompt` or `ALTER_ZERO_SYSTEM_PROMPT` names one,
  any `--append-system-prompt` text following it, `docs/context/system-prompt.md`) and the
  runtime **environment context** of date/os/user/cwd (`prompts/environment.md`,
  folded in at the boundary via `backend::augment_with_environment` so the agent
  has context awareness — the `User` line decided by the effective uid, so it
  knows whether it is root) — persona → environment, nothing else: the tool
  schemas carry their own capability detail (`docs/context/environment.md`).
