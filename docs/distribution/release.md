# Releases — the tag, the workflow, the assets, the notes

Date: 2026-09-12

## Goal

Cutting a release is one short command sequence, and a tag push does the
rest: the project's gate, a release build for every supported platform,
checksums, release notes, and the GitHub release that carries them. Nothing
about a version is typed twice, every step the workflow runs is a command a
developer can run on a laptop, and the whole pipeline can be rehearsed —
builds, verification, notes — without publishing anything. There was no CI
and no packaged release before this; `v0.1.0` is the first, and the tooling
is what lets it be cut with confidence rather than by hand.

## The shape

```
scripts/release.sh prepare X.Y.Z     # bump + roll the changelog (a commit's worth of edits)
git commit … && git tag -a vX.Y.Z -m "alter-zero vX.Y.Z" && git push origin HEAD vX.Y.Z
        │
        ▼  .github/workflows/release.yml
   check ─► gate ─► build ×6 ─┬─► verify-release ─┬─► publish
                              │                   └─► docker-build ×2
                              └─► npm

   publish + docker-build ×2 ─► docker-publish
   publish + npm             ─► npm-publish
```

1. **`check`** — the tag names Cargo.toml's version, and Cargo.lock, the
   README's version badge and `CHANGELOG.md` all agree with it; then the
   tooling's own `selftest` and `shellcheck`. Every mismatch is reported
   before the job fails, so one run names all of them.
2. **`gate`** — the pre-commit gate from `AGENTS.md`, unchanged: `cargo fmt
   --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`,
   `cargo doc --no-deps --lib`.
3. **`build`** — one job per target. On Unix, `scripts/release.sh build TARGET`
   and `scripts/release.sh verify dist` build and check the tarball. On Windows,
   `scripts/release/build-windows.ps1` builds and checks the ZIP, then
   `scripts/release/test-install-windows.ps1` tests installing it under both
   Windows PowerShell 5.1 and PowerShell 7. Each job uploads `dist/` as a
   workflow artifact.
4. **`verify-release`** — downloads every `dist/`, requires exactly the
   six release targets with `verify --all-targets`, and renders the notes
   (`scripts/release.sh notes`) into the job summary. On a rehearsal this
   read-only job prints the exact `gh` commands it would have run. On a tag
   approved for publishing, the separate **`publish`** job rechecks the
   artifacts and uploads the release.
5. **`npm`** — verifies every archive, stages only the four Unix targets as npm
   platform packages, and dry-runs them with the launcher (`scripts/release.sh npm`,
   [`docs/distribution/npm.md`](npm.md)), on every run, pull requests included.
6. **`npm-publish`** — after the GitHub release and that rehearsal,
   publishes them: only on a published tag, only once the repository opts
   in with the `NPM_PUBLISH` variable, and only in the `npm` environment,
   whose rules admit release tags alone.
7. **`docker-build`** waits for `verify-release`. Native AMD64 and ARM64
   runners each download their matching Linux archive and checksum from
   the same run. Each runner verifies the archive again, packages its
   executable in Kali and tests the image. Publishing runs save the tested
   images as separate workflow artifacts.
8. **`docker-publish`** waits for the GitHub release and both images.
   Only this tag-only job enters the `dockerhub` environment. A Docker Hub
   outage leaves the GitHub release and npm jobs independent.

Jobs default to `contents: read`. Only the tag-only `publish` job is granted
`contents: write`, and only `npm-publish` is granted `id-token: write` for
npm's trusted publishing and provenance. None of the publishing jobs run
during a rehearsal.

### What a release carries

CI and the release workflow use native Windows runners for both
`x86_64-pc-windows-msvc` and `aarch64-pc-windows-msvc`. Cross-compiling from x64
can produce an ARM64 binary, but it cannot run the Windows shell and headless
integration tests or exercise the installer on ARM64. The `windows-11-arm`
image already includes the MSVC ARM64 tools, Windows SDK and Clang (used by
`ring`), so neither workflow needs a private VM or cross-toolchain setup.

The same PowerShell packager builds both targets, extracts each ZIP in a
scratch directory and runs the packaged `alter-zero.exe --version` before
uploading it. The Ubuntu `verify-release` job checks layout, SHA-256 and the
exact PE machine field; a runnable x64 binary under emulation or an ARM64EC
binary is not a native ARM64 build. Every archive goes through the existing
draft-release upload and the single `SHA256SUMS`. A pull request rehearsal
exercises this without creating a release.

A `.tar.gz` would reuse more of the Unix path, but a ZIP opens directly in
Explorer. The workflow requires both Windows ZIPs before publishing, so a
build failure cannot leave a partial release. The PowerShell installer uses
those same ZIPs for installation and self-update. There is no separate
installer asset or Windows npm package.

| Asset | Platform | Built on |
| --- | --- | --- |
| `alter-zero-vX.Y.Z-x86_64-unknown-linux-gnu.tar.gz` | Linux x86_64 (glibc ≥ 2.35) | `ubuntu-22.04`, native |
| `alter-zero-vX.Y.Z-aarch64-unknown-linux-gnu.tar.gz` | Linux arm64 (glibc ≥ 2.35) | `ubuntu-22.04`, cross-compiled with `gcc-aarch64-linux-gnu` |
| `alter-zero-vX.Y.Z-x86_64-apple-darwin.tar.gz` | macOS Intel | `macos-latest` (arm64), cross-compiled by Apple's clang |
| `alter-zero-vX.Y.Z-aarch64-apple-darwin.tar.gz` | macOS Apple silicon | `macos-latest`, native |
| `alter-zero-vX.Y.Z-x86_64-pc-windows-msvc.zip` | Windows x64 | `windows-latest`, native |
| `alter-zero-vX.Y.Z-aarch64-pc-windows-msvc.zip` | Windows ARM64 | `windows-11-arm`, native |

Each archive unpacks to a directory of the same stem holding the binary
(`alter-zero` in mode 755 on Unix, `alter-zero.exe` on Windows), `LICENSE`,
`README.md` and the release's `CHANGELOG.md`. `verify` checks that layout;
Windows uses the static C runtime so users don't need the Visual C++
Redistributable.
Beside every archive sits `{archive}.sha256`, one line in `sha256sum -c`
form (`<hex>  <filename>`), and `SHA256SUMS` collects every such line so a
user can check any download with one command. Assets are named by the full
Rust target triple rather than a friendlier `linux-arm64`: the triple is
unambiguous about the ABI, it is what `rustup target add` and `cargo build
--target` take, and `verify` parses the target straight back out of the
name to decide which binary format and CPU to expect.

The binary is the one Cargo.toml documents for a packaged release —
`cargo build --profile dist --locked --target T`. `--locked` refuses a build
whose Cargo.lock is stale (a bumped Cargo.toml without its lock entry), and
`dist` is the release profile with fat LTO over a single codegen unit and no
incremental cache: on x86_64 Linux an 18.6 MB binary instead of 25.6 MB, and
a faster render path, for a build about two minutes longer
(`docs/performance/binary-size.md`). The `release` profile itself stays a developer's
quick incremental rebuild (`docs/performance/build-time.md`). The binary is **not
stripped**: the profile already drops debuginfo, and the symbol table that
remains is what turns a user's `RUST_BACKTRACE=1` report into function names.
After LTO it costs ~1.8 MB of the binary and ~0.4 MB of its ~8.6 MB archive;
`--config profile.dist.strip=true` on the build line is the knob if that ever
matters more.

### The notes

A release's notes are `CHANGELOG.md`'s `## [X.Y.Z]` section and the
compare link to the previous release (`…/commits/vX.Y.Z` for the first) —
nothing else. The changelog is the
one place a release is described — `notes` reads it and never
paraphrases — so the entry written there is the entry users read, and
`check` refuses a tag whose section is missing or empty. GitHub's
auto-generated "what's changed" commit list was considered and not used:
a commit subject is written for a reviewer, a changelog entry for a user,
and the two rarely read the same.

**A section may carry a title.** Its first line may be a single **bold**
line — `**Alter Zero Initial Release**` — naming the release rather than
listing one of its changes. It needs no machinery: the section is rendered
as written, so the line arrives in the notes as the bold text it already
is, sitting over the `### Added` sections without out-shouting them. A
heading was tried and came back out — `##` renders larger than the
sections it introduces, so the name shouted over the changes it was
supposed to introduce.

The release itself is named by its **tag alone** (`v0.1.0`), deliberately.
A title appended there — `v0.1.0 — Alter Zero Initial Release` — reads as
noise in a releases list, where every row is already a version and the eye
is scanning for numbers; the sentence belongs where someone has opened the
release to read it. It is optional either way: a section that starts
straight on `### Added` gets notes that do too, which is what every
`prepare`d section begins as.

**Contributors are GitHub's to render, not ours.** The release page
already shows them between the body and the assets, as avatars read off
the release's own commits. A `**Contributors** name, name` line under the
body was written, published on `v0.1.0`, and removed: it was that block
again in plain text, directly above the real one, and text loses to
avatars at telling you who at a glance. Its `git log` is what the publish
job's `fetch-depth: 0` was for, so the checkout went back to the default
shallow clone with it.

The notes used to carry more — an **Assets** table of every archive with
its platform and SHA-256, then the one-line installer over a manual
verify-and-install snippet — and both came out, because a release page
answers those questions already and better: GitHub lists the uploaded
assets with their sizes right under the notes, `SHA256SUMS` is one of
them, and the installer is the README's first command. On the page they
read as the same facts twice, pushing what actually changed below a table
of hashes. What is new is the only thing the notes are for.

**And only the archives and `SHA256SUMS` are uploaded.** The per-asset
`.sha256` files are still written into `dist/` — `verify` reads each one —
but publishing them put four rows of checksum files in the asset list
ahead of the builds themselves. One `sha256sum -c` file covers every
archive, so `install.sh` reads its line for the asset it just downloaded
and still refuses to install anything it cannot verify.

## The installers

### Linux and macOS

```bash
curl -fsSL https://raw.githubusercontent.com/linuztx/alter-zero/main/install.sh | sh
```

`install.sh` at the repository root is the one line the README leads with.
It maps `uname` to a target triple. It refuses native Windows and points to
[the PowerShell installer](../guides/installation.md#install-on-windows); for
musl or glibc older than 2.35, it points to a source build. On supported systems
it reads the latest tag off github.com's `/releases/latest` redirect
— curl's final URL, or the last `Location:` header wget prints where there
is no curl; never the API, which is rate-limited per address and knows
nothing of `ALTER_ZERO_INSTALL_BASE_URL` (`ALTER_ZERO_VERSION=vX.Y.Z` or
`--version` pins one instead) — downloads the archive **and** the release's
`SHA256SUMS`, refuses to go on without the checksum file or with one that
does not list a matching value, extracts,
copies the binary into `~/.local/bin` (`ALTER_ZERO_INSTALL_DIR` or `--dir`
for elsewhere) beside any old one and moves it into place so a running
`alter-zero` keeps its mapped file and the new one appears whole, runs the
installed binary's `--version` as the last check, links `az` beside it
where that name is free (`docs/distribution/command-name.md`), and ends with
what to do next — the command to start it with, the PATH line for the user's
own shell when the directory is not on it, and how to uninstall. It never
prompts: under `curl | sh` its stdin *is* the script.

It is POSIX `sh`, not bash — no arrays, no `local`, no `[[`, and no bare
`$name` touching a multibyte character — because the pipe target is
whatever `sh` is (bash 3.2 in POSIX mode on macOS, dash on Debian, busybox
on a container), and the whole file is functions with a single `main "$@"`
on the last line, so a connection that drops mid-download hands `sh` an
incomplete file that defines nothing and runs nothing. The
output wears the app's own look. On a terminal the banner is the progress:
the `crest` mascot's egg rocks as the archive downloads, cracks while the
checksum is checked and hatches once the binary is in place, with the
release, a gauge and the speed in three rows beside it
(`docs/distribution/installer-hatching.md`). In a pipe it is a plain
transcript, one `●` line per step and no escape codes; outside a UTF-8
locale every glyph is ASCII.

The script is served from `main` rather than attached to each release
because the URL then never changes: an asset's name carries the version,
and the installer resolves the version itself. That also means a fix to the
installer reaches users without a release. Its offline test double is
`scripts/release/release_server.py`, a stand-in for github.com's release
pages — the redirect, the tag page, the download URLs over a directory —
that the selftest points `ALTER_ZERO_INSTALL_BASE_URL` at, so every path
through the installer runs against real archives with no network: the
latest and a pinned release, a re-install over itself, a release with no
asset for the machine, a tampered checksum (nothing installed, and the
output says so), the `az` link — added, kept on a re-install (beside an `az`
that came later too, naming whichever runs), withheld beside another
program's `az` on `PATH` but added beside another install's,
never laid over a file or any other link in the directory, and taken back by
`--no-az` or `ALTER_ZERO_INSTALL_AZ` set to any spelling of off — on a `PATH`
of the installer's tools alone, `--help`, an unknown
flag or one missing its value (`main` sets the looks up before it reads an
option, since `fail` prints in them: called first, it died under `set -u`
on `red: parameter not set`, exit 2, instead of naming the option), the
live banner on a pseudo-terminal (`pty_run.py`: the hatch, the checksum
failure in the banner, a slowed download's gauge and stall, keys typed and
Ctrl+C or Ctrl+\\ pressed while it downloads, the cursor and echo put back,
a mirror that never answers, its credentials kept off the screen, rows that
stay inside a 60-column terminal, and no colour, no escapes or no UTF-8
where the terminal says so), a download that can't connect failing in
curl's words rather than as a missing asset, a mirror's password kept out
of the transcript in each spelling curl takes for its address and in ones
it refuses,
and a byte-level scan for the
one shape bash 3.2 misreads — a bare `$name` touching a non-ASCII byte:
`$dim` against `·` asked macOS's `/bin/sh` for a variable named `dim` plus
the first byte of `·`, and `set -u` aborted the install there.

On Unix the app drives the same script from inside: `alter-zero update`
(`docs/distribution/update.md`) reads the latest tag off the same redirect and, when it is
newer than the running binary, fetches `install.sh` to a temp file and runs
it with `ALTER_ZERO_INSTALL_DIR` set to the binary's own directory,
`ALTER_ZERO_VERSION` to the tag it just read and `ALTER_ZERO_INSTALL_BASE_URL`
to the same repository — so the in-app update *is* the one-line install with
its three variables filled in, and there is no second install path to keep
correct. `release_server.py` therefore also serves the installer at
`/install.sh` (its optional third argument), which is what lets `smoke.sh`
Phase 116 run that command end to end against a packaged fake release.

### Native Windows

The [PowerShell one-liner](../guides/installation.md#install-on-windows) uses
`irm … | iex` to run `install.ps1` from `main` in the current shell. Starting a
second PowerShell process would leave the original shell's PATH stale. The
script runs in a child scope in the same process so it can update `$env:Path`
without leaving its helpers or preference changes in the caller. It works
with inbox Windows PowerShell 5.1 and PowerShell 7 on x64 and ARM64. The
installer reads the native machine from `IsWow64Process2`, not the shell's
processor environment: an emulated PowerShell still selects the native ZIP.
If the release lacks that ZIP, it stops rather than falling back to an
emulated build. An MSI would add another artifact, and a raw `.exe` download
would leave PATH setup to the user. WSL continues to use `install.sh` and the
Linux archive. Beside `alter-zero.exe` it makes `az.exe`, a hard link made
again on every install, where no other `az` answers
(`docs/distribution/command-name.md`).

Like `install.sh`, the script reads the `/releases/latest` redirect rather
than calling the GitHub API. `ALTER_ZERO_VERSION` pins a tag (with or without
`v`) and `ALTER_ZERO_INSTALL_BASE_URL` lets the tests substitute a loopback
release server. The script requires the Windows ZIP's exact SHA-256 entry in
`SHA256SUMS`. It extracts and checks `alter-zero.exe --version` in a temporary
directory before touching the install. The staged file lands beside the old
one so it can be moved or replaced whole; if Windows has the old executable
locked, close Alter Zero and rerun the installer. The script needs no
administrator access, profile edits, or changes to execution policy.

The installer puts `alter-zero.exe` and its optional hard link `az.exe` in
`%LOCALAPPDATA%\AlterZero\bin`.
After installing it, append its directory to the current user's `Path` and
to this PowerShell process's PATH if not already present. Preserve other
entries, any unexpanded variables and the registry value type. Notify Windows
of the user environment change for future shells; other running shells keep
their own PATH. Rerunning the one-liner upgrades the binary without adding a
second PATH entry. If a different command takes precedence on PATH, the
installer reports it and prints the full path to the new executable.
`alter-zero update` uses the copy of this script embedded at build time
and leaves PATH unchanged (`docs/distribution/update.md`).

Each Windows release job runs `scripts/release/test-install-windows.ps1
-Archive <ZIP>` in both PowerShell versions against its packaged binary.
With Python and Rust on PATH, the test serves the ZIP and the script on loopback,
runs the guide's one-liner with that URL, and uses a disposable user registry
key and install folder. It overrides the process architecture variables to
prove they cannot change the selected ZIP. It also checks a missing ZIP,
command lookup from another directory, reinstallation, missing and mismatched
checksums, a locked executable, and PATH precedence. A second local release
contains a tiny executable that reports a higher version. The test drives
both update commands against it, including a bad checksum, a hard-linked
pair and a manual copy beside an unrelated `az.exe`.

## The scripts

`scripts/release.sh` is the Unix entry point over the steps under
`scripts/release/`: each shell step sources `scripts/release/lib.sh`, and
`RELEASE_ROOT` points its readers at the fixture tree in the selftest. The
Windows builder is a separate PowerShell entry point using the same Cargo
profile and artifact naming. The workflow calls these same scripts.

| Command | What it does |
| --- | --- |
| `version` | Prints Cargo.toml's `[package]` version. |
| `check [TAG]` | The rules below; reads `GITHUB_REF_TYPE`/`GITHUB_REF_NAME` when no TAG is given. |
| `build [TARGET] [--dist DIR]` | `rustup target add` if needed, the cross-toolchain variables for a Linux GNU target, the documented `cargo build`, then `package_dist` into `dist/`. |
| `scripts/release/build-windows.ps1 [-Dist DIR] [-Target TARGET]` | MSVC build for the Rust host or the explicit x64/ARM64 target. Writes the ZIP and `.sha256` after `--version` succeeds from the extracted ZIP. |
| `verify [DIST] [--version X] [--all-targets]` | Check each archive's checksum, layout and CPU, the Unix executable bit and `--version` on the matching host, and `SHA256SUMS` if present. `--all-targets` also requires exactly the release matrix. |
| `notes VERSION [DIST]` | The markdown above, on stdout. |
| `publish VERSION [DIST] [--notes FILE] [--dry-run]` | `verify`, assemble `SHA256SUMS`, then `gh release create` **as a draft** with notes and every asset, then `gh release edit --draft=false` (`--latest` unless a pre-release). |
| `download VERSION [DIST] [--from URL]` | A published release back into an empty `dist/`: its `SHA256SUMS`, then every asset it lists, with curl or wget (no `gh`), each beside its `.sha256` as `build` leaves it, then `verify`. `--from` names another repository root. |
| `npm VERSION [DIST] [--out DIR] [--dry-run]` | `verify`, stage the four platform packages and the launcher under `target/npm`, then `npm publish` each not yet on the registry, the launcher last ([`docs/distribution/npm.md`](npm.md)). |
| `docker-context DIST OUT` | On a native Linux runner, verify the release archive for the host CPU and stage its executable, `LICENSE` and `TELEMETRY.md` in a new directory for the Kali image. |
| `docker VERSION [--dry-run]` | Verify the two loaded Kali images, push each architecture and create the Docker Hub tags. The dry run checks the images and prints the commands offline. |
| `prepare VERSION` | The version bump and changelog roll, then `check`, then the commit/tag/push to run. |
| `selftest` | Offline checks for the release commands, including Docker Hub publication with stub clients. |

`check`'s rules:

1. Cargo.toml's `[package]` version is semver (`X.Y.Z`, optionally `-pre`
   and `+build`); a hyphenated version is a **pre-release**, which `publish`
   flags and never marks latest.
2. Cargo.lock records the same version for the crate.
3. The README's version badge agrees — both the URL label (shields.io
   escapes `-` as `--`, so `0.2.0-rc.1` rides it as `0.2.0--rc.1`) and the
   alt text.
4. `CHANGELOG.md` has `## [X.Y.Z] - YYYY-MM-DD` with a non-empty body and a
   `[X.Y.Z]: url` link reference.
5. `CHANGELOG.md` keeps `## [Unreleased]` and its link.
6. With a tag: it is `vX.Y.Z`, and `[Unreleased]` is **empty** — an entry
   left there was written for this release and never rolled into it.
7. `npm/package.json` names the same version and pins its four Unix platform
   packages at it ([`docs/distribution/npm.md`](npm.md)).

CI runs `check` with no tag on every push, so the tree is held to rules 1–5
at all times: the version in Cargo.toml is always the latest released one or
the one about to be released, never a "next version" bumped at the start of
a cycle, and a pull request that bumps it without a changelog section fails
CI rather than the eventual tag.

`verify`'s CPU check catches a perfectly good archive with the wrong
machine code inside (a stale `target/` artifact, a mis-set linker, or a build
that runs under emulation). For Unix, `file -b` must name the right format and
CPU (`ELF 64-bit` + `aarch64`, `Mach-O 64-bit` + `x86_64`, …). For Windows,
`verify` reads the PE32+ executable header: machine `0x8664` for x64 or
`0xaa64` for ARM64, never a hybrid or the other architecture. The selftest
packages binaries with the wrong headers to prove they are rejected.

`publish`'s order is what makes a failed upload harmless. The release is
created as a **draft** with its notes and every asset in one `gh` call, so
nothing is visible until everything is there, and only then flipped to
published. A published release for the tag is **never** touched — releases
are immutable here; a fix is a new version — while a leftover draft (a run
that died mid-upload) is deleted and recreated. `--verify-tag` refuses to
mint a tag: the tag push is the trigger, and a release without a tag in the
repository would be a release of nothing.

`prepare` rewrites five files atomically (through a temp file and `mv`, no
`sed -i`, whose argument GNU and BSD disagree on): Cargo.toml's `[package]`
version and nothing else's, Cargo.lock's entry for the crate (exactly what
`cargo update --workspace` would write), the README badge's label and alt
text, `npm/package.json`'s version and its platform packages' pins, and
`CHANGELOG.md`, where `## [Unreleased]` stays, empty, over a new
`## [X.Y.Z] - <today>` heading that takes its body, and the link block
gains the version's compare link (or the tag link for a first release) with
`[Unreleased]` re-pointed past it. It refuses a version that is not semver,
is the current one, already has a section or a local tag, or would release
an empty `[Unreleased]` — the notes would be empty too.

## Rehearsing

**On GitHub, before the first tag**: run the Release workflow by hand
(Actions → Release → *Run workflow*, `publish` off). It runs `check`, the
gate, all six archive builds, combined asset verification and the native
Kali builds and smoke tests. It renders the notes into the job summary,
keeps every `dist/` and the notes as artifacts for seven days, and prints
the `gh` commands it would have run. A pull request touching the release tooling runs the same
rehearsal automatically. Download `dist-aarch64-pc-windows-msvc` from a
successful run to try the ARM64 ZIP before a tag is published.

**Locally** (the same commands, the host's platform):

```bash
scripts/release.sh check                       # the tree agrees with itself
scripts/release.sh selftest                    # the tooling agrees with its fixtures
scripts/release.sh build                       # dist/alter-zero-vX.Y.Z-<host>.tar.gz (+ .sha256)
scripts/release.sh verify dist                 # …checksum, layout, CPU, `alter-zero --version`
scripts/release.sh notes X.Y.Z dist            # the notes the workflow would publish
scripts/release.sh publish X.Y.Z dist --dry-run
```

A Linux box with the cross toolchain also builds the arm64 asset
(`apt-get install gcc-aarch64-linux-gnu libc6-dev-arm64-cross`, then
`scripts/release.sh build aarch64-unknown-linux-gnu`; `verify` checks its
CPU and skips running it). The macOS assets build on a Mac, both CPUs from
either. On Windows with the [MSVC build prerequisites](../guides/installation.md#build-on-native-windows), run:

```powershell
.\scripts\release\build-windows.ps1
```

The script defaults to the pinned Rust toolchain's host triple. To select a
target explicitly, pass `-Target x86_64-pc-windows-msvc` or
`-Target aarch64-pc-windows-msvc`; the target must already be installed and
the machine must be able to run the packaged executable. The script does not
publish or need credentials. Copy the resulting ZIP and `.sha256` to a Unix
`dist/` to exercise the aggregate verifier and `publish --dry-run` there.

**Publishing by hand**, if the automatic run failed after the builds: run
the workflow on the tag with `publish` on, or locally `scripts/release.sh
publish X.Y.Z dist` with `gh` signed in (the dry run shows the exact calls).

## Cutting a release

```bash
scripts/release.sh prepare 0.2.0               # edits Cargo.toml, Cargo.lock, README.md, npm/package.json, CHANGELOG.md; runs check
git add Cargo.toml Cargo.lock README.md CHANGELOG.md npm/package.json
git commit -m "Release v0.2.0"
git tag -a v0.2.0 -m "alter-zero v0.2.0"
git push origin HEAD v0.2.0
```

`v0.1.0` needs no `prepare`: Cargo.toml already says `0.1.0` and
`CHANGELOG.md` carries its section, so the first release is the tag alone —
`git tag -a v0.1.0 -m "alter-zero v0.1.0" && git push origin v0.1.0` from
`main` — ideally after one rehearsal run. The section's date is the day it
was written; edit it to the tag's day if that differs.

**Before `prepare`, refresh both idle function lists.** On Linux, with no
environment override of Cargo's flags, run `scripts/text_layout.sh profile`
for `layout/idle-functions.txt`, then `RUSTFLAGS='' scripts/text_layout.sh
profile` for `layout/idle-functions-legacy.txt`. Each run builds `release`
and `dist` and profiles them under valgrind. Commit both generated files.
Do this after a toolchain bump or startup change too: a missing function
still runs but can bring a window of unrelated code into memory
([`docs/performance/text-layout.md`](../performance/text-layout.md)).
`scripts/text_layout.sh check target/release/alter-zero` says in a minute or two
whether the lists are behind, and by which functions. CI runs it on `main`.

**npm follows the GitHub release in the same run.** Once the repository
sets `NPM_PUBLISH`, the tag push publishes the npm packages right after the
GitHub release, from the same archives; [`docs/distribution/npm.md`](npm.md) covers the
one-time setup and publishing a version by hand.

### Docker Hub setup

Before the first tag, create the public `linuztx/alter-zero-kali` repository
on Docker Hub. In GitHub **Settings → Environments**, create `dockerhub`,
allow only release tags matching `v*`, and add two environment secrets.
`DOCKERHUB_USERNAME` is the Docker ID with write access and
`DOCKERHUB_TOKEN` is its read/write access token. The job runs automatically
for every published tag. A missing credential fails that job visibly.

The [Kali Dockerfile](docker.md) copies the verified executable from the
Linux release archive. Each runner compares the installed binary with the
staged file, checks `alter-zero --version` and drives the real container.
The publisher loads both saved images and checks the architecture and
version of each before pushing either. It combines the `amd64-vX.Y.Z` and
`arm64-vX.Y.Z` images into one index tagged `vX.Y.Z` and `X.Y.Z`. Docker
tags spell the `+` in build metadata as `_`. Only a stable release that
GitHub still identifies as latest also moves `latest`.

If publishing fails, fix the credentials or registry issue and re-run the
failed job while its image artifacts are available. Re-running a successful
GitHub publish would encounter the immutable release check.

### Arch Linux

**The AUR packages follow the release, never lead it.** `aur/alter-zero`
builds the tag's own source tarball and `aur/alter-zero-bin` repackages the
release's Linux archives, and neither checksum can exist before the release
does, so `prepare` leaves them alone and `check` never compares them. Once
the release is published, bump both as [`docs/distribution/aur.md`](aur.md) describes
and push the same files to the AUR.

### Release notes

While a version is in progress, changes land under `## [Unreleased]` in
Keep a Changelog's groups (`Added`, `Changed`, `Deprecated`, `Removed`,
`Fixed`, `Security`), written for the user who reads the release notes, not
the reviewer who reads the commit.

## CI

`.github/workflows/ci.yml` runs on every push to `main` and every pull
request: **clippy · doc** (`fmt` on Linux, native Clippy and rustdoc on every
platform), **test** (Linux, macOS, Windows x64 and ARM64), **smoke** (the tmux
suite over the real Unix binary, split across three machines), **clipboard
(X11)**, **release tooling** (`shellcheck` over the scripts and
`install.sh`, `selftest`, `check`, and the npm launcher's `node --test`),
**telemetry** (the collector's `node --test`), and **built-in skill scripts**
(the offline `unittest`s of the script the `web-search` skill seeds). The
smoke job runs one worker per core rather than the suite's default of twice
that: a `-j 8`
run on a four-core box here failed phases 58 and 61 — the permission
prompt "never showed" inside its wait — and both passed alone. So the job
re-runs whatever failed in the parallel pass serially, once, before it is
called red, and keeps both passes' logs as an artifact whenever the first
pass failed, so a flake leaves evidence instead of a green square. The release workflow repeats the gate and the
tooling jobs rather than trusting a CI run that may not have happened on
the tagged commit. The smoke suite is in CI because it is the only
automated coverage of the terminal I/O boundary (`docs/testing/smoke.md`); it is
not in the release workflow, whose tag is a commit CI has already proven.

`.github/workflows/idle-layout.yml` is one job, **idle layout is current**:
`scripts/text_layout.sh check` over a `release` build. It runs on every push to
`main`, and on a pull request only when that changes the lists or what takes
them ([`docs/performance/text-layout.md`](../performance/text-layout.md)).

What a run waits for is compiling and linking far more than testing: with
everything in one job, Windows x64 took 29 minutes, 16 of them building tests
it ran in ten. So:

- **Clippy and rustdoc run beside the tests**, not ahead of them. Clippy
  checks the dependencies and the tests build them, so in one job neither
  could use the other's work.
- **There is one cache per kind of build** (`lint`, `test`). A cache key is
  written once, by the first job to finish: with one key for every job that
  was the clipboard job, and the gate compiled some 200 crates for Clippy on
  every run. Jobs that only borrow a cache set `save-if: false`.
- **A platform builds only the tests with something to say there.**
  `scripts/ci_test.sh` leaves out the examples, the `tests/live_*` files
  (every test in them is `#[ignore]`d) and, outside Linux, the
  `tests/*_memory` gates (they read `/proc` and skip without it): each is a
  program linked against the whole crate, and together they were some 50 of
  70. Clippy's `--all-targets` still compiles them all.
  `scripts/ci_test_selftest.sh` fails when a file breaks what its name
  promises, so a memory gate that learns to measure a Mac has to be renamed,
  or the rule changed, before it can go unrun.
- **Windows x64 is two machines.** The crate compiles twice, for its own unit
  tests and for everything that links it, and that machine takes longer over
  it than any other. `scripts/ci_test.sh --unit` and `--rest` are the two
  halves; the selftest holds them to being the whole. ARM64 does both in the
  time x64 needs for one.
- **One `cargo test` builds all a machine tests.** Compiling the library ahead
  of its unit tests, to spare macOS's 7 GB, showed no gain. That job is now
  often the last to finish, and its machines differ twofold in speed, so
  compare two runs of it with care.
- **The smoke suite is split by `--shard K/3`** rather than given more
  workers, for the reason above.
- **The macOS pasteboard test runs in the macOS test job**, which has already
  built it; its own job spent 11 minutes building the crate again.

## Decisions

**Hand-written GitHub Actions plus the `gh` CLI, not cargo-dist or a
release action.** `cargo-dist` generates a several-hundred-line workflow
with its own installers and its own notion of the changelog, and changed
maintainers in 2025; the release actions (`softprops/action-gh-release`
and kin) are a second trust root for the one step that has write access.
`gh` is preinstalled on every runner and signed in with the job's own
token, so publishing is two commands anyone can read and run, and the
logic that decides *what* to publish lives in shell that runs locally. The
price is the installers cargo-dist would have generated — listed under
follow-ups.

**The scripts are the source of truth; the workflow is a caller.** The
release steps can run locally, and the fixture selftest covers their logic
without needing a workflow run.

**Linux uses glibc, not musl.** A static musl Linux build would run on any distribution,
but musl's allocator is markedly slower on the allocation-heavy render
path, and every resident-memory figure in `docs/performance/memory.md` was measured
against glibc's allocator; shipping musl means measuring again first. The
Linux assets build on `ubuntu-22.04` rather than `-latest` to pin their
glibc floor at 2.35: a release built on a newer image would silently stop
running on every older distribution. arm64 is cross-compiled with the
distribution's `gcc-aarch64-linux-gnu` instead of built on an arm64
runner, because it needs no special runner label and the `cc` crate
(oniguruma, `ring`) finds the cross compiler by the triple's prefix on
every plan.

**Reproducible archives.** `package_dist` stamps every staged file with the
binary's own mtime (its build time), archives without the builder's uid/gid,
in name order, and gzips without a timestamp, so two packagings of the same
binary are byte-identical whenever they run. The mtime line is the one that
had to be learned: `cp` stamps each copy with *now*, so the check passed only
while both packagings landed inside the same second, and the selftest now
sleeps a second between them to keep that from coming back. The Windows ZIP
writes entries in a fixed order with a fixed timestamp and uses `/` as the
entry separator, even in Windows PowerShell 5.1. The binaries themselves
are not claimed reproducible across machines.

**Versions are read in five places because they are written in five.** A
single source would be better; short of generating the README and the npm
manifest, the next best thing is a check that fails when any copy drifts,
and a `prepare` that edits all five so nobody has to remember.

**Actions pinned to major tags, moved by Dependabot.** `actions/checkout`,
`actions/upload-artifact`, `actions/download-artifact` and
`Swatinem/rust-cache` are referenced by major version, the ecosystem's
norm: a major tag floats minor and patch fixes to us, so only a *major*
bump is ever a decision, and `.github/dependabot.yml` proposes those
monthly — every action's bump in **one pull request** (the file's
`actions` group), and none until the release is a week old (its
`cooldown`).

Both settings come out of the first run. It opened three pull requests
the moment the file reached the default branch — checkout 5 → 7,
upload-artifact 4 → 7, download-artifact 4 → 8 — one per action, which
is the default: not a misconfiguration, but a default with a sharp edge
here. Two of the four are a **pair**: the release's build jobs
`upload-artifact` each platform's dist and the publish job
`download-artifact`s them all back, and artifact majors have broken
compatibility across that seam before (v3 uploads were unreadable by v4
downloads, by design). Proposed as two pull requests, a pair whose majors
moved together has no green way through — each half is red against the
other's old major — and the way out is the bump by hand that closed
those three. Grouped, the pair moves in one pull request, and that pull
request is exercised where it lands: `release.yml` runs as a
**rehearsal on any pull request that touches it**, the release scripts,
or either installer. Its check job computes `publish=false` off a tag, so the
whole pipeline — gate, six platform builds, the artifact handoff,
`verify`, the notes, `publish --dry-run` — runs and publishes nothing.
Without that trigger those two lines ran only on a tag, while every
check a pull request runs came from `ci.yml`, so a half-moved pair
merged green; now it is a red check, not a broken release, as is an
input renamed in a new major. The cost is two macOS runners on a pull
request that touches those paths, and those are rare by construction.
The cooldown is the supply-chain half: a retagged or yanked action, or a
major broken on arrival, shows in its first days, and against a monthly
check the week costs at most one cycle.

The first run taught one habit too. **Closing one of Dependabot's pull
requests by hand ignores that release** — in its own words on the three,
"OK, I won't notify you again about this release, but will get in touch
when a new version is available" — until main carries the version or the
pull request is reopened. To take a bump, merge the pull request; to
bump by hand, leave the pull request open and Dependabot closes it as no
longer needed at its next check (monthly, or *Check for updates* on the
repository's Dependabot page under Insights → Dependency graph).

Reading the target major's `action.yml` is still the review: the inputs
this repository depends on are `pattern` and `merge-multiple` on the
download, `if-no-files-found` and `retention-days` on the uploads, and
`archive` defaulting to true so an uploaded artifact is still the zip the
download unpacks. `grep -rn 'uses:' .github/workflows/*.yml` lists every
pin. Pinning each to a commit SHA (with the version in a trailing
comment) is the further hardening step for a repository that wants
immunity from a retagged action; it costs a bump per release of each
action.

**The toolchain comes from `rust-toolchain.toml` alone.** The workflows
run `rustup show active-toolchain || rustup toolchain install`, which
installs the pinned channel and its `rustfmt`/`clippy` components from the
file (the first form on older rustups, the second on current ones), so a
toolchain bump is the one edit it already is.

## Verification

- `scripts/release.sh selftest` drives every rule against fixture trees
  under a temp dir — a manifest whose dependencies carry their own
  `version =` lines and a crate literally named `version`, a changelog
  with two releases, `check` on a consistent tree and then each way of
  breaking it, `package_dist` + `verify` over a real (tiny, C) binary so
  the `file` and `--version` checks run for real, the CPU check firing on
  a mislabelled binary, missing Windows ZIPs, wrong PE machine and format,
  bad ZIP layout and checksums, `notes` with and without assets, `prepare`
  rolling a fixture forward and a first release, mixed-archive
  `publish --dry-run`, `install.sh` end to end
  against the stand-in release server, `download` back from that server with
  curl or wget, and the npm packages staged, published to a stand-in registry
  and installed back with `npm install -g` ([`docs/distribution/npm.md`](npm.md)).
  It needs bash, awk, sed, tar, gzip, `file`, `unzip`, a C compiler and Python 3,
  plus Node.js and npm for the npm cases. CI and the release workflow both run it.
- `shellcheck -x` over the scripts and `install.sh` (which it checks as
  POSIX `sh`, flagging any bashism), in CI and in the release `check` job.
- The scripts avoid bash 4 (`${var,,}`, associative arrays, `mapfile`),
  `sed -i`, `readlink -f` and gawk-only awk, since a macOS runner may hand
  them bash 3.2, BSD sed and BWK awk.
- The first local rehearsal of this tooling built the x86_64 Linux asset
  in 2 m 15 s (a 22 MB binary, a 9.0 MB archive), `verify` ran the
  packaged binary's `--version`, the arm64 asset cross-compiled under the
  same script and ran under qemu, and `install.sh` installed the x86_64
  archive from the stand-in server, checksum verified, in one line.

## Follow-ups

Not done, and worth doing in this order when wanted: a Homebrew tap
formula pointing at the macOS assets; signing the checksums
(Sigstore `cosign` keyless from the workflow, or `minisign`) so a
downloader can verify provenance and not just integrity; publishing the
crate to crates.io (`cargo publish` from the `publish` job needs a token
secret); a musl Linux asset once its allocator is measured; SHA-pinned
actions.
