# Command name: `az`, with `alter-zero` beside it

**People type `az`; the file is `alter-zero`.** The binary is built, shipped
and versioned as `alter-zero`: the Cargo `[[bin]]`, the release archives, the
npm and AUR packages, `--version`'s first word. The install scripts add
**`az`** beside it, a second name for the same file (a link from `install.sh`,
`az.exe` from `install.ps1`), and the container image carries the same link,
so the short name is the one an install suggests while every script, CI job
and older release that calls `alter-zero` keeps working. The user guides
write commands with `az` (`docs/guides/README.md`).

| How it was installed | `az` | What provides it |
| --- | --- | --- |
| `install.sh` (Linux, macOS) | yes, where the name is free | a relative symlink, `az -> alter-zero`, beside the binary (`link_short`) |
| `alter-zero update` on Unix | yes, as `install.sh` | it runs `install.sh` over its own directory, so an install from before `az` gains it on its next update |
| `alter-zero update` on Windows | keeps the installer’s link | refreshes the hard link alongside the executable |
| `install.ps1` (Windows) | yes, where the name is free | `az.exe`, a hard link to `alter-zero.exe`, made again on every install |
| npm | no | `npm/package.json`'s `bin` names `alter-zero` alone |
| the AUR (`alter-zero`, `alter-zero-bin`) | no | `/usr/bin/alter-zero` alone |
| an archive or the Windows ZIP, unpacked by hand | no | the one binary the archive holds |
| the container image | yes | `/usr/local/bin/az -> alter-zero` (`docker/Dockerfile`), where nothing else is called `az` |
| `cargo install` | no | the crate's one `[[bin]]` |

Where no installer adds it, one link does it by hand; the user guide shows how
(`docs/guides/installation.md` *The `az` command*).

## Why a second name, not a renamed binary

**`az` is already the Azure CLI's command.** Homebrew's `azure-cli`,
Microsoft's apt, rpm and MSI packages, Arch's `azure-cli` and
`pip install azure-cli` all put an `az` on `PATH`, and GitHub's hosted runners
carry it. A binary *named* `az` would collide wherever it is packaged, while a
link that the installer adds only where nothing else answers to `az` never
takes the name from a tool the user already has. Keeping the file's name also
means:

- **Nothing that calls `alter-zero` breaks**: scripts, CI jobs, cron lines,
  `docker exec … alter-zero`, a shell alias, herdr's resume command, and an
  old binary's `alter-zero update`, which runs today's `install.sh`.
- **One build, one file.** A second `[[bin]]` would compile and link the
  crate twice, the `dist` profile's fat LTO included
  (`docs/performance/binary-size.md`), to ship two copies of one program. A
  link costs nothing and cannot fall behind the binary beside it: an update
  that moves a new `alter-zero` into place updates `az` with it.
- **The packages' metadata stays true**: npm's `bin`, the AUR `pkgname` and
  the archive layout (`docs/distribution/release.md` *What a release
  carries*) still describe one binary called `alter-zero`.

## The install script's rules

`install.sh` links `az` after it has installed and checked the binary
(`link_short`), and only where the name is free:

- **Never over a file.** An `az` in the install directory that is not the
  installer's own link stays as it is (the Azure CLI installed with
  `pip install --user` lives in `~/.local/bin` on Linux), and so does any
  other link: one to a build of the user's own, one that leads nowhere.
- **Never beside another `az` on `PATH`.** When `command -v az` finds one that
  is not a link to an `alter-zero` (`/usr/bin/az` from the Azure CLI's
  packages, Homebrew's), no link is made: ahead of it on `PATH` the link would
  take the user's Azure CLI over, behind it the link would never run. The
  installer names the other one and ends with `Start it with alter-zero`.
- **Its own link is kept**, on a re-install or an update, even where an `az`
  has come onto `PATH` since, as an Azure CLI installed later does. `PATH`
  then runs whichever comes first, so the installer says which: another `az`
  ahead of the link is named, and the advice is `Start it with alter-zero`;
  a link ahead of another `az` hides it, and the installer names the one
  hidden (`hidden_short`) and the `rm` that gives the name back. The closing
  advice says `az` only where `az` starts an alter-zero, or where nothing
  answers to `az` yet and the directory is about to go on `PATH`.
- **`ALTER_ZERO_INSTALL_AZ=0`** or **`--no-az`** installs without it, and takes
  back an `az` that is a link to `alter-zero`; anything else stays. The
  variable reads as every `ALTER_ZERO_*` switch does (`falsy`): `0`, `false`,
  `no` or `off`, in any case, turn it off.
  `alter-zero update` runs the installer in the caller's environment, so the
  variable exported in a shell profile keeps `az` away for good. Without it,
  an update links `az` beside an install that predates it, where the name is
  free.
- **It never fails the install.** A link that cannot be made (a filesystem
  without links) is reported, and `alter-zero` is in place either way.

In the install directory only the installer's own link counts (one that reads
`alter-zero`, or the absolute path of the `alter-zero` beside it), so a
re-install keeps it and reports it, and the uninstall line names both files.
Elsewhere on `PATH`, an `az` that leads to a path ending in `/alter-zero` is
another install's, not another program, and does not hold the name: two
installs then carry both names, and `PATH` picks between them the same way for
each.

## The Windows installer's rules

`install.ps1` adds `az.exe` after it has installed and checked
`alter-zero.exe`, by the same rules where Windows allows them:

- **A hard link, made again on every install.** A symbolic link needs
  Developer Mode or an administrator, so `az.exe` is a second name for the
  file. `[IO.File]::Replace` gives `alter-zero.exe` a new file, while a hard
  link keeps the one it was made with, so the installer deletes `az.exe` and
  links it again each time; left alone, it would go on running the version
  before. The directory, `%LOCALAPPDATA%\AlterZero\bin`, is the installer's
  own, so an `az.exe` in it is the installer's too.
- **Never beside another `az`.** `Get-Command az -All` finds the Azure CLI's
  `az.cmd` (on the system `Path`, which Windows searches before the user's, so
  it would run first anyway), another `az.exe`, and an alias or function the
  user's profile defines; any of them keeps the name, and the installer names
  it. An `az.exe` an earlier install made is made again, as `install.sh` keeps
  its link, and the installer names whatever runs ahead of it.
- **`ALTER_ZERO_INSTALL_AZ`** off (`0`, `false`, `no` or `off`, in any case,
  as `install.sh` reads it) installs without it and deletes an `az.exe` an earlier install
  made, which would otherwise keep running the binary this install replaced.
  There is no `--no-az`: the install line pipes the script to `iex`, which
  passes no arguments.
- **It never fails the install.** A link that cannot be made (a drive without
  hard links, an `az.exe` still running) is a warning that asks to close
  Alter Zero and run the installer again, and `alter-zero.exe` is in place
  either way.
- **Both update commands refresh the link.** The bundled installer keeps
  the previous executable under a temporary name until the updater exits.
  That lets it refresh even the hard link the command was launched through.
  An unpacked ZIP can share a folder with unrelated programs, so the updater
  leaves an unrelated `az.exe` alone (`docs/guides/updating.md`).

## The other installs

They keep `alter-zero` alone, each for a reason of its own:

- **npm** links every name in a package's `bin` map into one global directory
  shared with everything else, and a name already held there by a file npm
  did not create (the Azure CLI's `az`, in Homebrew's prefix) fails the
  whole `npm install -g` with `EEXIST`; its only way past is `--force`,
  which overwrites the file (`docs/distribution/npm.md`). The launcher still
  hands the binary the name it was run as, so a link named `az` to npm's
  `alter-zero` reads `az` in the binary's pages and hints.
- **The AUR packages** install to `/usr/bin`, where Arch's `azure-cli`
  package owns `/usr/bin/az`, and pacman refuses two packages owning one file
  (`docs/distribution/aur.md`).
- **An archive unpacked by hand** (a Linux or macOS archive, the Windows
  ZIP) holds the one binary, and no installer runs to add a name; the user
  guide shows the link or the PowerShell alias that does
  (`docs/guides/installation.md` *The `az` command*).
- **`cargo install`** installs the crate's one `[[bin]]`; a second would build
  and install the binary twice.

## The app names itself as it was run

Started through the link, `argv[0]` is `az`, and the app spells every command
it suggests with that name: the `--help` pages and usage errors, the exit
hint, the `mcp` and `plugin` hints, the update card's `az update` and the
spinner tips (`docs/cli/cli.md` *The program's name*). Two things keep the
long name on purpose:

- **`--version` prints `alter-zero X.Y.Z`** whichever name started it. It is
  the package's name, not a command to type, and the installers compare it
  against `alter-zero <version>` before they install.
- **The main `--help` page is titled `Alter Zero`**, the product
  (`crate::APP_NAME`).

`alter-zero update` resolves links before it picks the binary to replace
(`tui::update_cli::running_binary`): Linux's `/proc/self/exe` names the real
file already, but macOS can report the path the process was started by, and
through an `az` link in another directory the release would land beside the
link instead of over the binary (`docs/distribution/update.md`).

## Known differences between the names

- **Process listings.** On Linux a process started as `az` has `az` as its
  command name, so `pgrep alter-zero` misses it; `pgrep -lx 'alter-zero|az'`
  finds both (`docs/guides/troubleshooting.md`).
- **Scripts call `alter-zero`**, the one name every install has, whatever owns
  `az` on the machine; the scripting guide uses it for that reason
  (`docs/guides/scripting-and-ci.md`).

## Testing

- `scripts/release/selftest.sh` runs `install.sh` against a packaged fake
  release on a `PATH` of the installer's tools alone (a CI runner's own `az`
  is the Azure CLI): the link is added, runs the binary, is reported (in
  ASCII outside a UTF-8 locale), kept on a re-install and named in the
  uninstall line; another program's `az` on `PATH` keeps the name, and the
  installer names it; the link is kept beside an `az` that came onto `PATH`
  later, which the installer names whether it runs first or is hidden; a
  file, a link that leads nowhere and a link to a build of one's own in the
  directory are left as they were; another install's link on `PATH` does not
  hold the name; `--no-az` installs without it, `ALTER_ZERO_INSTALL_AZ=0`
  takes back the installer's own link and nothing else, and `false` and
  ` Off ` do what `0` does.
- `cli::tests::the_pages_name_the_program_as_it_was_run`,
  `a_usage_error_names_the_program_and_leaves_the_message_as_given` and
  `bin_name_drops_the_executable_suffix_the_command_was_typed_without` pin the
  pages and the name; `tests/cli_help.rs` and `tests/plugin_cli.rs` run the
  real binary through a link named `az`
  (`run_as_az_the_pages_and_the_usage_errors_name_az`,
  `run_as_az_the_page_and_the_hints_name_az`); `update::tests` pins
  `az update`, and the tips' tests the spinner tips.
- `scripts/release/test-install-windows.ps1`, which the release workflow
  runs on Windows PowerShell 5.1 and PowerShell 7 (a pull request that touches
  `install.ps1` rehearses it), installs from a local server: `az.exe`
  resolves to the install and runs it, a re-install makes it again from the
  new binary, another `az.exe` on `Path` keeps the name and is named, the
  next install links it once the name is free, and `ALTER_ZERO_INSTALL_AZ`
  set to ` Off ` takes it back.
- `npm/test/launcher.test.js` runs the launcher through a link named `az`.
- `docker/tests/test_dockerfile.py` runs the image's link step against a
  scratch directory (a relative link, made after the binary);
  `docker/tests/smoke_image.py` checks that `az` inside the built image is
  that link and runs the same binary.
- Smoke Phase 116 runs `alter-zero update` end to end and checks that it laid
  `az` down beside the binary (or, where another program's `az` is on `PATH`,
  left it alone and named it; another install's link there, a developer's
  own, does not count), then runs `az update` through the link: it installs
  over the binary's own directory and keeps the link. On Linux the kernel
  resolves the link for `current_exe` already; run on a Mac, the phase is the
  check on `running_binary`.
