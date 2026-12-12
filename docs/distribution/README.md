# Distribution

How a release is cut and reaches users, and what an install reports back: the
release pipeline and the install scripts, the `az` command they add, the npm,
AUR and Docker packages, the daily update check, and telemetry. These are the
user's calls to run — see [AGENTS.md](../../AGENTS.md) *Don't*.

| Page | What it covers | Code |
| --- | --- | --- |
| [release.md](release.md) | Cutting a release: the tag, the workflow, the archives and their checksums, the notes, and the installers | `scripts/release.sh`, `scripts/release/`, `install.sh`, `install.ps1`, `.github/workflows/release.yml` |
| [installer-transcript.md](installer-transcript.md) | The one-line installer on a terminal: each step settling into a cell under the app's status line, the download's bar, the plain transcript in a pipe, and how both are tested | `install.sh` (`setup_looks`, `status`, `paint`, `commit`), `scripts/release/pty_run.py` |
| [command-name.md](command-name.md) | `az`, the short command the install scripts add beside `alter-zero`: why the binary keeps its name, where each install method stands, and the app naming itself as it was run | `install.sh` (`link_short`), `install.ps1`, `src/cli.rs` (`bin_name`), `src/tui/update_cli.rs` (`running_binary`) |
| [npm.md](npm.md) | The npm launcher package and its four platform packages | `npm/`, `scripts/release/npm.sh` |
| [aur.md](aur.md) | The Arch User Repository recipes, source and binary | `aur/` |
| [docker.md](docker.md) | The headless Kali container image and its launcher scripts | `docker/` |
| [update.md](update.md) | The once-a-day release check and `alter-zero update` | `src/update.rs`, `src/tui/update.rs`, `src/tui/update_cli.rs` |
| [telemetry.md](telemetry.md) | The anonymous daily usage ping and its collector | `src/telemetry.rs`, `src/tui/telemetry.rs`, `telemetry/` |

The user-facing statement of what telemetry sends is
[`TELEMETRY.md`](../../TELEMETRY.md); this folder is the design.
