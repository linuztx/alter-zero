# Install Alter Zero

Alter Zero is a single binary. Use the one-line installer on Linux, macOS,
or [Windows](#install-on-windows), or download a release archive. On
Linux and macOS you can also use npm. To run without installing the binary
on your machine, use the [Kali image](#run-it-in-a-kali-linux-container).

## What you need

| | Supported |
| --- | --- |
| **Linux** | x86_64 or arm64, with glibc 2.35 or newer (Ubuntu 22.04 and later, for example). `ldd --version` shows yours |
| **macOS** | Intel or Apple silicon |
| **Windows** | Windows 10 (1809 or later) or Windows 11 on x64; Windows 11 on ARM64. Use the PowerShell installer, the native ZIP, or a source build with MSVC. WSL can use the Linux release |
| **Alpine and other musl systems** | Build from source; the release builds need glibc |
| **Terminal** | Any modern terminal. Pictures show as real images in kitty, Ghostty, iTerm2 and WezTerm, and as coloured blocks elsewhere |

Optional extras: `git` for checkpoints and the `/diff` view, and `python3` for
the built-in `web-search` skill.

## Install with the script

On Linux or macOS:

```bash
curl -fsSL https://raw.githubusercontent.com/linuztx/alter-zero/main/install.sh | sh
```

The script picks the build for your machine, downloads the latest release,
checks its SHA-256 against the checksum file published with the release, and
installs `alter-zero` into `~/.local/bin`, with `az` beside it as a shorter
way to type it. In a terminal, the banner shows the progress. While the
archive downloads, an egg rocks beside a progress bar, with the size, speed
and time left. It cracks while the checksum is checked and hatches once Alter
Zero is installed:

```text
   ▙▄▙▄▟▄▟   Alter Zero v0.21.0 · Linux x86_64
  ▝▜▄███▄▛▘  ✔ Hatched in 4s · 9.2 MB · sha256 verified
    ▘▘ ▝▝    ~/.local/bin/alter-zero · az → alter-zero

  Alter Zero v0.21.0 is ready. Start it with

      az

  then /login to connect a provider and /model to choose a model.
```

When the output goes to a pipe or a log, as in CI, the script writes one line
per step instead, with no colours:

```text
  ● Detected Linux x86_64 · glibc 2.39 (x86_64-unknown-linux-gnu)
  ● Resolved v0.21.0 · latest
  ● Downloading alter-zero-v0.21.0-x86_64-unknown-linux-gnu.tar.gz…
  ● Downloaded 9.2 MB in 2s
  ● Verified sha256 4138a7d0bec3…416df5fc matches the published value
  ● Installed ~/.local/bin/alter-zero · alter-zero 0.21.0
  ● Linked ~/.local/bin/az → alter-zero
```

`NO_COLOR=1` turns off the colours but keeps the animation, and
`ALTER_ZERO_MASCOT_ANIMATION=0` keeps the egg still, as it does for the app's
mascot. The script also writes one line per step in a terminal narrower than
60 columns.

It needs `curl` or `wget`, `tar`, and one of `sha256sum`, `shasum` or
`openssl`, which most systems already have. It never uses `sudo`, never edits
your shell's startup files, and writes nothing but the binary and the `az`
link. If the checksum doesn't match, nothing is installed.

If `~/.local/bin` isn't on your `PATH`, the script says so and prints the line
to add for your shell, for example:

```text
  !  ~/.local/bin is not on your PATH. Add it to your shell's startup file:
     echo 'export PATH="$HOME/.local/bin:$PATH"' >> ~/.bashrc
```

Run that line, then open a new terminal.

### The `az` command

`az` is a link to `alter-zero`, so the two names start the same program: use
whichever you like, and anything that already runs `alter-zero` keeps
working. `az` is also the Azure CLI's command, so the script adds it only
where nothing else answers to that name. If you have the Azure CLI, or any
other `az`, the script leaves it alone, says so, and tells you to start Alter
Zero with `alter-zero`:

```text
  !  az is already another program, /usr/bin/az, so it was left alone
```

If you install the Azure CLI later, the link stays, and the next install or
update says which `az` runs. Where the link comes first on your `PATH`, it
hides the Azure CLI's `az`;
[remove the link](troubleshooting.md#az-starts-alter-zero-not-the-azure-cli)
to hand the name over.

To install without `az`, or to take back the one the script added, pass
`--no-az`, or set `ALTER_ZERO_INSTALL_AZ=0`:

```bash
curl -fsSL https://raw.githubusercontent.com/linuztx/alter-zero/main/install.sh | sh -s -- --no-az
```

`alter-zero update` adds `az` as well, where the name is free. To keep it
away for good, add `export ALTER_ZERO_INSTALL_AZ=0` to your shell's startup
file.

The [Windows installer](#install-on-windows) adds `az.exe` the same way. npm,
the AUR, `cargo install` and an archive you download by hand give you
`alter-zero` alone. To type `az` there, add the link yourself, into a
directory on your `PATH`, if no other `az` is on it:

```bash
ln -s "$(command -v alter-zero)" ~/.local/bin/az
```

For a Windows ZIP you unpacked yourself, a PowerShell alias does it, if you
don't use the Azure CLI: add `Set-Alias az alter-zero` to your profile
(`notepad $PROFILE`).

### Choose the directory or the version

```bash
# Install somewhere else
ALTER_ZERO_INSTALL_DIR="$HOME/bin" sh -c "$(curl -fsSL https://raw.githubusercontent.com/linuztx/alter-zero/main/install.sh)"

# Install a particular release
ALTER_ZERO_VERSION=v0.20.0 sh -c "$(curl -fsSL https://raw.githubusercontent.com/linuztx/alter-zero/main/install.sh)"
```

The same choices can be passed as flags,
`… | sh -s -- --version v0.20.0 --dir ~/bin`, with `--no-az` beside them. The
directory has to be one you can write to. For a system-wide install, run the
script as root:

```bash
curl -fsSL https://raw.githubusercontent.com/linuztx/alter-zero/main/install.sh | sudo ALTER_ZERO_INSTALL_DIR=/usr/local/bin sh
```

Running the script again reinstalls, or upgrades to the newest release.

## Install on Windows

On Windows x64 or ARM64, paste this into your current PowerShell session.
No administrator access or execution policy change is needed.

```powershell
irm 'https://raw.githubusercontent.com/linuztx/alter-zero/main/install.ps1' -UseBasicParsing -TimeoutSec 30 -ErrorAction Stop | iex
```

It downloads the native ZIP for your machine from the latest release,
verifies it against `SHA256SUMS`, and installs
`%LOCALAPPDATA%\AlterZero\bin\alter-zero.exe`, with `az.exe` beside it,
[the `az` command](#the-az-command). The script adds the folder to your user
`Path` and to the current shell, so `alter-zero --version` works right away
from any folder. If another copy comes first on PATH, the installer shows you
how to run the new one by its full path instead. Already-open terminals may
need to be restarted from the Start menu to pick up the new PATH.

`az.exe` is a second name for the same file, which the installer makes again
each time it runs. It leaves `az` to another program that has it, such as the
Azure CLI, and says so; then start Alter Zero with `alter-zero`. To install
without `az.exe`, or to take back the one it made, set
`$env:ALTER_ZERO_INSTALL_AZ = '0'` before running the line.

Windows PowerShell 5.1 and PowerShell 7 both work; no separate ZIP tool is
needed. The installer picks ARM64 on an ARM64 PC even from an emulated shell.
It stops if the chosen release doesn't include a ZIP for your architecture.

Run [`az update`](updating.md#update-on-windows) to upgrade. For an older build
without this command, close Alter Zero and repeat the install line. To install a
specific Windows release, set `$env:ALTER_ZERO_VERSION = 'vX.Y.Z'` before
running the line, then clear it with `Remove-Item Env:ALTER_ZERO_VERSION`.
You can also review [the script](../../install.ps1) first or
[download the ZIP by hand](#windows-zips). If you are inside WSL, use the
Linux command above instead.

## Install with npm

```bash
npm install -g @linuztx/alter-zero
```

This installs the same release build, for Node.js 18 or newer. npm downloads
only the package for your platform, and nothing runs at install time, so it
also works with `--ignore-scripts`, mirrors and offline caches. pnpm, Yarn and
Bun work too: `pnpm add -g @linuztx/alter-zero`,
`yarn global add @linuztx/alter-zero` or `bun add -g @linuztx/alter-zero`.

If optional dependencies are turned off (`--omit=optional`), the platform
package is skipped and `alter-zero` explains how to reinstall it.

## Install on Arch Linux

The `alter-zero-bin` package on the AUR packages the release build. Install it
with your AUR helper:

```bash
yay -S alter-zero-bin
```

It installs `/usr/bin/alter-zero`, and your AUR helper keeps it up to date.

## Run it in a Kali Linux container

Open a terminal in the project folder you want to share. Docker downloads
the Kali Rolling image from [Docker Hub](https://hub.docker.com/r/linuztx/alter-zero-kali) on first use.
On Linux AMD64 or ARM64, or Docker Desktop running Linux containers, run
this in a POSIX shell. With Podman, substitute `podman` for `docker`.

With `--network host`, a server the agent starts on `127.0.0.1:3000` is
available at [http://localhost:3000](http://localhost:3000) on your machine.
The container can also reach your local services. Bind servers to
`127.0.0.1` to keep them local. On Docker Desktop 4.34 or newer, turn on
**Settings → Resources → Network → Enable host networking**. For more
isolation or if host networking is unavailable, omit `--network host` and
[publish only the ports you need](../../docker/README.md#publish-selected-ports-in-bridge-mode).

```bash
docker run --rm -it --network host \
  --cap-drop NET_RAW --security-opt no-new-privileges \
  -e TERM -e COLORTERM -e TERM_PROGRAM -e KITTY_WINDOW_ID -e TMUX \
  -v alter-zero-home:/root --mount type=bind,src="$PWD",dst=/workspace \
  docker.io/linuztx/alter-zero-kali:latest alter-zero
```

Keep the final `alter-zero` argument. It starts the app immediately.
Use `/login` to connect a provider. For ChatGPT, choose **Device code
login (headless)**.

The container runs as root. Edits in `/workspace` affect the current folder
directly, and rootful Docker on Linux can leave files owned by root.
Quitting removes the container. The `alter-zero-home` volume keeps your
sign-ins, settings and sessions for the next run.

Use `:latest` for the stable release or replace it with a published
`:vX.Y.Z` tag. Each image contains the executable from the matching
Linux release archive. To try changes from a checkout, see
[Optional local builds](../../docker/README.md#optional-local-builds).
To check the installed version, append `--version` after
`alter-zero`. The [container guide](../../docker/README.md) covers
[updates](../../docker/README.md#updating), long-running containers,
ports, pictures inside tmux and pasting images.

## Build from source

You need [rustup](https://rustup.rs), a C compiler and `git`. The repository
pins its Rust version, and rustup installs it for you on the first build.

```bash
git clone https://github.com/linuztx/alter-zero.git
cd alter-zero
cargo install --path .
alter-zero
```

`cargo install` puts the binary in `~/.cargo/bin`. A first build takes a few
minutes. `cargo install --path . --profile dist` builds exactly what the
releases ship on Linux and macOS. It is smaller but takes longer to build.

### Build on native Windows

Install [Rust with rustup](https://rustup.rs), Git for Windows, and Visual
Studio Build Tools with **Desktop development with C++** (MSVC and a Windows
SDK). On ARM64, use the `aarch64-pc-windows-msvc` Rust host toolchain and
install the **MSVC ARM64 build tools** and **LLVM/Clang** components. Make
sure `clang.exe` is on `PATH`.

Use a Windows console that supports VT escape sequences, such as Windows
Terminal. Windows PowerShell is included with Windows; Bash and PowerShell 7
are not required.

```powershell
git clone https://github.com/linuztx/alter-zero.git
Set-Location alter-zero
cargo install --locked --path .
alter-zero.exe --version
```

Cargo installs the executable to `$HOME\.cargo\bin` by default. To update a
source build, pull the source and run `cargo install --locked --path .` again.

## Download a release by hand

[GitHub releases](https://github.com/linuztx/alter-zero/releases) list the
available archives and a `SHA256SUMS` file with their checksums. Older
releases may not include a ZIP for your Windows architecture.

### Linux and macOS

| Platform | Archive |
| --- | --- |
| Linux x86_64 | `alter-zero-vX.Y.Z-x86_64-unknown-linux-gnu.tar.gz` |
| Linux arm64 | `alter-zero-vX.Y.Z-aarch64-unknown-linux-gnu.tar.gz` |
| macOS Intel | `alter-zero-vX.Y.Z-x86_64-apple-darwin.tar.gz` |
| macOS Apple silicon | `alter-zero-vX.Y.Z-aarch64-apple-darwin.tar.gz` |

```bash
VERSION=v0.21.0
TARGET=x86_64-unknown-linux-gnu
BASE=https://github.com/linuztx/alter-zero/releases/download/$VERSION

curl -fLO "$BASE/alter-zero-$VERSION-$TARGET.tar.gz"
curl -fLO "$BASE/SHA256SUMS"
grep " alter-zero-$VERSION-$TARGET.tar.gz\$" SHA256SUMS > CHECKSUM
sha256sum -c CHECKSUM            # on macOS: shasum -a 256 -c CHECKSUM
tar -xzf "alter-zero-$VERSION-$TARGET.tar.gz"
install -m 755 "alter-zero-$VERSION-$TARGET/alter-zero" ~/.local/bin/
```

The check prints `OK` for a good download. Each archive holds the binary
with the `LICENSE`, `README.md` and `CHANGELOG.md` of that release.

### Windows ZIPs

From the same [GitHub release](https://github.com/linuztx/alter-zero/releases),
download the ZIP that matches **System type** in **Settings → System → About**
and put `SHA256SUMS` in the same folder:

| Platform | Archive |
| --- | --- |
| Windows x64 | `alter-zero-vX.Y.Z-x86_64-pc-windows-msvc.zip` |
| Windows ARM64 | `alter-zero-vX.Y.Z-aarch64-pc-windows-msvc.zip` |

From that folder, verify the ZIP and run the extracted binary in PowerShell.
Use the tag and target from the ZIP you downloaded:

```powershell
$version = 'vX.Y.Z'
$target = 'aarch64-pc-windows-msvc'  # x86_64-pc-windows-msvc for Windows x64
$stem = "alter-zero-$version-$target"
$zip = "$stem.zip"
$hash = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLowerInvariant()
if ((Get-Content -LiteralPath SHA256SUMS) -cnotcontains "$hash  $zip") {
    throw "SHA256SUMS does not match $zip"
}
Expand-Archive -LiteralPath $zip -DestinationPath .
& ".\$stem\alter-zero.exe" --version
```

Move `alter-zero.exe` to a folder on your `PATH` to run it from any project,
or invoke it by its full path from your project folder. No installer,
Visual C++ Redistributable or npm package is required.

## Check that it works

```bash
alter-zero --version
```

```text
alter-zero 0.21.0
```

Then start it in a project folder with `az`, or with `alter-zero` where your
install has no `az`. With no model connected yet, it opens an offline demo;
the [Quickstart](quickstart.md) takes it from there.

If your shell says `command not found`, the install directory isn't on your
`PATH` yet: see [Troubleshooting](troubleshooting.md#command-not-found-after-installing).
If only `az` is missing, or it starts another program, see
[`az` isn't found](troubleshooting.md#az-isnt-found-or-starts-another-program).

## Uninstall

Remove the binary the way you installed it:

| Installed with | Remove with |
| --- | --- |
| Linux/macOS script or archive | `rm ~/.local/bin/alter-zero ~/.local/bin/az` (or the directory you chose; `az` only if the script added it), and the `PATH` line if you added one |
| Windows PowerShell installer | Close Alter Zero, delete `alter-zero.exe` and `az.exe` from `%LOCALAPPDATA%\AlterZero\bin`, and remove that folder's entry from your user `Path` in **Edit environment variables for your account** |
| Windows ZIP | Close Alter Zero and delete the extracted files, including `alter-zero.exe` wherever you moved it |
| npm | `npm uninstall -g @linuztx/alter-zero` |
| The AUR | `sudo pacman -R alter-zero-bin` |
| The container | Quit the app, then run `docker image rm docker.io/linuztx/alter-zero-kali:latest` (or the tag you used). To delete sign-ins and sessions too, run `docker volume rm alter-zero-home`. Your project folder stays on the host |
| `cargo install` | `cargo uninstall alter-zero` |

Your settings and history are kept separately, in `~/.alter-zero/`: sign-ins
and API keys, saved conversations, input history, settings, skills, agents,
plugins, and MCP and hook configuration. Delete that folder to remove them
too. Session scratch folders under `$TMPDIR/alter-zero-<uid>/` (or
`/tmp/alter-zero-<uid>/`) are left for your system's temporary-file cleanup.

Alter Zero never writes to `~/.agents/` or `~/.claude/`, which it only reads.
The `.alter-zero/` folders and `AGENTS.md` files in your projects are yours to
keep or delete.

## Next steps

- [Quickstart](quickstart.md): your first session.
- [Update Alter Zero](updating.md): moving to new releases.
- [Connect a model](connecting-models.md): every sign-in in detail.
