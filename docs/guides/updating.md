# Update Alter Zero

New releases come out often. This page covers the update notice, updating for
each way of installing, what an update keeps, and staying on a particular
version.

## See which version you have

```bash
az --version
```

[`CHANGELOG.md`](../../CHANGELOG.md) lists what changed in each release, and
the same notes are on each
[GitHub release](https://github.com/linuztx/alter-zero/releases).

## The update notice

Once a day, when Alter Zero starts, it asks GitHub for the tag of the latest
release. That's a single request with no identifier or data about you in it
([what it sends](../../TELEMETRY.md#the-update-check)). When a newer
release is out, a box titled **Update available** appears under the banner, at
most once a day. It reads:

```text
Alter Zero v0.22.0 is out — you are running v0.21.0.
What's new https://github.com/linuztx/alter-zero/releases/tag/v0.22.0
Update run `az update`, then restart.

Turn off `/settings → Update check` or `ALTER_ZERO_UPDATE_CHECK=0`
```

The **Update** line names the command the way you started Alter Zero, `az` or
`alter-zero`. For an npm install, it gives the npm command instead. On native
Windows it points to the ZIP on the linked release page. The check only
offers full releases, never pre-releases, and never runs in `alter-zero -p`.

To stop it, set **Update check** to `false` in `/settings`, which is kept for
every directory, or start a run with `ALTER_ZERO_UPDATE_CHECK=0`.

## Update on Windows

Close Alter Zero and rerun the [PowerShell installer](installation.md#install-on-windows)
if you used it. It replaces `alter-zero.exe` and makes `az.exe` again from
the new copy; replace `alter-zero.exe` by hand instead and `az` can go on
starting the old version until you delete `az.exe` or rerun the installer.
If you installed by hand, [verify the new ZIP for your architecture](installation.md#windows-zips)
and replace `alter-zero.exe` with the extracted copy. There is no native
`alter-zero update`. For a source install, run `git pull` and
`cargo install --locked --path .` in the checkout instead.

## Update with `az update`

If you installed a Linux or macOS release with the script or by hand, run:

```bash
az update
```

```text
Checking https://github.com/linuztx/alter-zero for a newer release…
alter-zero v0.22.0 is out — this is v0.21.0. Installing it over /home/you/.local/bin.
```

It runs the same checksum-verified installer over the directory the binary is
in, then prints the installer's own report. Like the script, it adds `az`
beside `alter-zero` where no other program answers to that name, so an
install from before `az` existed gains it on its next update
([The `az` command](installation.md#the-az-command)). When you're already up to date it
says `alter-zero 0.21.0 is the newest release.` and changes nothing. Sessions
that are already running keep the old version until you restart them.

`az update` takes no options: it always installs the newest release.
It knows not to touch some installs:

- **npm, pnpm, Yarn or Bun:** it stops and prints the package manager's update
  command instead.
- **A build directory** (`target/release/alter-zero` in a clone): it stops and
  says to `git pull` and build.

Two kinds of install it can't recognise, so update those the way you installed
them instead:

- **The AUR package** in `/usr/bin`: as a normal user the update fails with
  `/usr/bin is not writable`. With `sudo` it would overwrite the file pacman
  manages, so use your AUR helper.
- **`cargo install`** in `~/.cargo/bin`: the update would replace your own
  build with the release binary.

For a script install in a directory only root can write, such as
`/usr/local/bin`, run `sudo alter-zero update`.

## Update for each install method

| Installed with | Update with |
| --- | --- |
| Linux/macOS script or archive | `az update`, or run the install line again |
| Windows PowerShell installer | Close Alter Zero, then [run the install line again](installation.md#install-on-windows) |
| Windows ZIP | [Verify and extract the newer ZIP](installation.md#windows-zips), then replace `alter-zero.exe` |
| npm | `npm install -g @linuztx/alter-zero@latest` |
| pnpm, Yarn or Bun | `pnpm add -g @linuztx/alter-zero@latest`, `yarn global add @linuztx/alter-zero@latest` or `bun add -g @linuztx/alter-zero@latest` |
| The AUR | Your AUR helper, such as `yay -Syu` |
| The container | `docker/build.sh`, then `docker/run.sh --replace` ([details](../../docker/README.md#updating)) |
| Source | `git pull`, then `cargo install --path .` again |

## What an update keeps

Updating replaces only the binary. Everything in `~/.alter-zero/` stays as it
is: your sign-ins, saved conversations, input history, settings, plugins, MCP
servers and hooks.

The built-in skills and agents, such as `web-search` and `explore`, live in
that folder too, in `~/.alter-zero/skills/` and `~/.alter-zero/agents/`. At each
launch:

- A built-in you haven't changed is brought up to the new version, with a short
  note such as `Updated the built-in web-search skill`.
- A built-in you've edited is kept as you left it. If the release changed that
  file, the new version is saved beside yours as `<file>.new`, and an
  **Edited built-ins** box lists them, so you can merge what you want. Delete
  your copy instead, and the next launch writes the new version.
- A built-in you deleted comes back.

## Stay on a version, or go back

| Installed with | Install a particular version |
| --- | --- |
| Linux/macOS installer | `ALTER_ZERO_VERSION=v0.20.0 sh -c "$(curl -fsSL https://raw.githubusercontent.com/linuztx/alter-zero/main/install.sh)"` |
| Windows PowerShell installer | Set `$env:ALTER_ZERO_VERSION` to a tag with a ZIP for your architecture, then [rerun the installer](installation.md#install-on-windows) |
| Windows ZIP | [Download and verify the ZIP for your architecture](installation.md#windows-zips) from the desired tag, if that release has one |
| npm | `npm install -g @linuztx/alter-zero@0.20.0` |
| The container | `docker/build.sh --version v0.20.0`, then `docker/run.sh --replace` |
| Source | `git checkout v0.20.0`, then `cargo install --path .` |

`az update` always moves to the newest release, so while you stay on an older
one, turn off **Update check** in `/settings` to stop the daily notice.

Going back keeps your data: conversations saved by a newer version still open,
and built-in files from the newer release are left in place.

**Plugins:** close other instances before changing versions. Before going
back, check `plugins.json` in your config home (or `ALTER_ZERO_PLUGINS_DIR`).
For each `install_id` beginning with `copy-`, check that `root` names that
copy's current directory under `installed/`, not just a directory that
exists. Moving the store can leave an old path there. `az plugin list`
alone doesn't refresh it.

If the store moved, use the **newer** CLI in your project to repeat one
plugin's current setting (`az plugin enable name@marketplace` if enabled,
`az plugin disable name@marketplace` if disabled here). This rewrites the
paths without changing the selection. Check the file again. If a `root`
is still missing or wrong, including for non-UTF-8 paths, give the older
version a separate, empty `ALTER_ZERO_PLUGINS_DIR` instead.

The previous release treats recorded copies like local folders. Don't
move the store while using that release. Use the newer version to update
or remove managed copies.

## Related

- [Install Alter Zero](installation.md): every install method.
- [docs/distribution/update.md](../distribution/update.md): how the update
  check and `alter-zero update` are built.
