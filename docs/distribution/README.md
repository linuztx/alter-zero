# Distribution

How a release is cut and reaches users, and what an install reports back: the
release pipeline and the install scripts, the `az` command they add, the npm,
AUR and Docker packages, the daily update check, telemetry, and the announcements the author sends
every install. These are the
user's calls to run — see [AGENTS.md](../../AGENTS.md) *Don't*.

| Page | What it covers | Code |
| --- | --- | --- |
| [release.md](release.md) | Cutting a release: the tag, the workflow, the archives and their checksums, the notes, and the installers | `scripts/release.sh`, `scripts/release/`, `install.sh`, `install.ps1`, `.github/workflows/release.yml` |
| [installer-hatching.md](installer-hatching.md) | The one-line installer on a terminal: the egg that hatches as the download runs, the plain transcript in a pipe, and how both are tested | `install.sh` (`setup_looks`, `bg`, `tick`, `paint`), `scripts/release/pty_run.py` |
| [command-name.md](command-name.md) | `az`, the short command the install scripts add beside `alter-zero`: why the binary keeps its name, where each install method stands, and the app naming itself as it was run | `install.sh` (`link_short`), `install.ps1`, `src/cli.rs` (`bin_name`), `src/tui/update_cli.rs` (`running_binary`) |
| [npm.md](npm.md) | The npm launcher package and its four platform packages | `npm/`, `scripts/release/npm.sh` |
| [aur.md](aur.md) | The Arch User Repository recipes, source and binary | `aur/` |
| [docker.md](docker.md) | The headless Kali container image and its launcher scripts | `docker/` |
| [update.md](update.md) | The once-a-day release check and `alter-zero update` | `src/update.rs`, `src/tui/update.rs`, `src/tui/update_cli.rs` |
| [telemetry.md](telemetry.md) | The anonymous daily usage ping and its collector | `src/telemetry.rs`, `src/machine.rs`, `src/tui/telemetry.rs`, `telemetry/` |
| [announcements.md](announcements.md) | The author's news, questions and polls over the input box, and the answers on the telemetry website | `src/announcements.rs`, `src/app/announcements.rs`, `src/ui/announcements_view.rs`, `src/tui/announcements.rs`, `telemetry/src/announcements.js` |

The user-facing statement of what telemetry sends is
[`TELEMETRY.md`](../../TELEMETRY.md); this folder is the design.
