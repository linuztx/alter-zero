# Alter Zero on headless Kali Linux

Run Alter Zero on [Kali Rolling](https://www.kali.org/docs/containers/official-kalilinux-docker-images/)
with Docker or Podman. The images contain the same executable as the
Linux release archive for **AMD64** or **ARM64**.
[Docker Hub](https://hub.docker.com/r/linuztx/alter-zero-kali)
serves the right image for your CPU.

## Quick start

Run this from the project folder you want to work in. You only need your
container engine. For Podman, replace `docker` with `podman`.

**Host networking** lets you open development servers on `localhost`.
It also lets the container reach your local services. On Docker Desktop
4.34+, enable **Settings → Resources → Network → Enable host networking**.
For more isolation or on unsupported systems,
[use bridge mode](#publish-selected-ports-in-bridge-mode).

```sh
docker run --rm -it --network host \
  --cap-drop NET_RAW --security-opt no-new-privileges \
  -e TERM -e COLORTERM -e TERM_PROGRAM -e KITTY_WINDOW_ID -e TMUX \
  -v alter-zero-home:/root --mount type=bind,src="$PWD",dst=/workspace \
  docker.io/linuztx/alter-zero-kali:latest alter-zero
```

The engine pulls the image on first use. The final `alter-zero` starts the
app. Use `/login` to connect a provider and `/model` to choose a model. For
ChatGPT, pick **Device code login (headless)**.

- **Your project** is mounted at `/workspace`. Edits change the host files
  immediately. The container runs as root, so [file ownership](#who-owns-the-files)
  depends on your engine.
- **Your sign-ins and sessions** stay in the `alter-zero-home` volume after
  you quit. The container itself is removed. Run the same command to return.
- **Your terminal** supplies the five `-e` variables for [pictures](#pictures-in-your-terminal).
  These flags do not forward your desktop clipboard.
- **Version tags** include `:latest` for the latest stable release and
  `:vX.Y.Z` or `:X.Y.Z` for a specific [published version](https://hub.docker.com/r/linuztx/alter-zero-kali/tags).
  Pre-releases have version tags only. See [Updating](#updating).

## Keep a container running

For a shell alongside the app or several simultaneous sessions, omit the
final command. Run these commands from the project folder to start a
container that idles under `tini` until you stop it.

```sh
docker run -d --name alter-zero-kali --hostname az-kali --restart unless-stopped \
  --network host --cap-drop NET_RAW --security-opt no-new-privileges \
  -v alter-zero-home:/root --mount type=bind,src="$PWD",dst=/workspace \
  docker.io/linuztx/alter-zero-kali:latest
docker exec -it -e TERM -e COLORTERM -e TERM_PROGRAM -e KITTY_WINDOW_ID -e TMUX \
  alter-zero-kali alter-zero
```

The rest of this guide uses that persistent container. If you have a
checkout, the optional launcher handles ports, clipboard forwarding and
replacement. Run these alternatives from the repository root.

```sh
docker/run.sh --no-ports --no-net-raw ~/projects/site -- --network host
docker/run.sh ~/projects/site     # separate network with two published ports
docker/run.sh                     # same, with a named workspace volume
docker/run.sh --help
```

The launcher pulls the default image if missing. It picks Docker first,
then Podman. Use `--engine podman` or `CONTAINER_ENGINE=podman` to choose
explicitly. For another tag, pull it first and pass `--image` with the
same full image name.

## Everyday use

```sh
docker exec -it alter-zero-kali bash      # a root shell in /workspace
docker stop alter-zero-kali               # stop it
docker start alter-zero-kali              # start it again
docker rm -f alter-zero-kali              # remove it (your data is kept, see below)
```

The container idles; you `exec` into it as many times as you like, in as many
terminals as you like. Quitting Alter Zero does not stop the container.

A shell alias saves the typing:

```sh
alias az='docker exec -it -e TERM -e COLORTERM -e TERM_PROGRAM -e KITTY_WINDOW_ID -e TMUX alter-zero-kali alter-zero'
az                         # open it
az --continue              # reopen the last conversation in /workspace
az "fix the failing test"  # start on a prompt
```

## Your files: the workspace

`/workspace` is where you land and where the agent works.

**A folder on your machine** is mounted there when you name one. Edits show up
on both sides at once:

```sh
docker/run.sh ~/projects/site
docker/run.sh --replace ~/projects/other     # move the container to another folder
```

A folder that does not exist is created for you. The path is resolved, so a
relative one is fine.

**Several projects** each get a container of their own. They share the one
home volume, so you sign in once:

```sh
docker/run.sh --name az-site --port 8081:8080 ~/projects/site
docker/run.sh --name az-api  --port 8082:8080 ~/projects/api
docker exec -it -e TERM -e COLORTERM -e TERM_PROGRAM -e KITTY_WINDOW_ID -e TMUX az-api alter-zero
```

**With no folder passed to the launcher**, `/workspace` is the named volume `alter-zero-workspace`.
Copy files in and out with the engine:

```sh
docker cp ./report.pdf alter-zero-kali:/workspace/
docker cp alter-zero-kali:/workspace/notes.md ./
```

### Who owns the files

The container runs as root, and what that means on your side depends on the
engine:

| Engine | Root inside is… | Files it creates in your folder |
| --- | --- | --- |
| Podman, rootless (the default) | **you** | yours |
| Docker, rootless | **you** | yours |
| Docker, the usual rootful daemon | the machine's root | root's. Reclaim them with `sudo chown -R "$USER": ~/projects/site` |

On an SELinux machine `run.sh` labels the mounted folder for the container
(`:Z`). It refuses to do that to your home directory itself; mount a folder
inside it.

### What is kept

| Where | What | Survives `rm -f` / `--replace` |
| --- | --- | --- |
| `/workspace` | your folder, or the `alter-zero-workspace` volume | yes |
| `/root` | the `alter-zero-home` volume: sign-ins, settings, sessions, shell history, SSH keys | yes |
| everything else | packages you `apt install`ed, files under `/tmp`, `/opt` | **no** |

On the launcher's default network, `--replace` keeps the existing
workspace and home mounts, image name, port mappings, clipboard setting,
PID limit and `NET_RAW` choice. Options you supply
override those settings. The launcher checks its inputs before removing the
old container; an invalid workspace, port, IP address or desktop session
leaves it running. For host networking, [repeat the launch options](#updating).
Other files in the container's writable layer are still lost on replacement.
To delete the volumes as well: `docker volume rm alter-zero-home
alter-zero-workspace`.

To switch from a host folder back to a named workspace, use
`docker/run.sh --replace --workspace-volume alter-zero-workspace`.

## Ports

### Open a server on localhost

With `--network host`, ask the agent to start a server on any free
loopback port. To try it with the [persistent container](#keep-a-container-running),
run this in another terminal and open <http://localhost:8080> on the host.

```sh
docker exec -it alter-zero-kali python3 -m http.server 8080 --bind 127.0.0.1
```

Press Ctrl+C to stop the server. In host mode, binding to `0.0.0.0` can
expose the server to other machines. Keep it on `127.0.0.1` for local use.
The container shares the host's ports, so skip `-p` and choose a different
port if one is busy.

[Docker host networking](https://docs.docker.com/engine/network/drivers/host/)
works on Linux and on Docker Desktop 4.34+ with Linux containers and the
feature enabled. With a remote engine, `localhost` refers to the engine's
machine. If the engine runs in a separate VM or network namespace, try
the port mapping below.

### Publish selected ports in bridge mode

For a separate network, remove `--network host` from either `docker run`
example. To reach a server on port 8080, replace that flag with
`-p 127.0.0.1:8080:8080` and start the server on `0.0.0.0:8080` **inside
the container**. The host side stays on loopback.

By default the launcher and base Compose file publish **8080** and **8888**
on `127.0.0.1`. The image starts no servers. Its `EXPOSE` entries are metadata.

```sh
docker/run.sh --port 3000                      # 3000 instead of the default pair
docker/run.sh --port 8080 --port 5173          # several
docker/run.sh --port 9000:8080                 # your 9000 -> the container's 8080
docker/run.sh --port 5353/udp                  # UDP
docker/run.sh --bind 0.0.0.0                   # reachable from your network
docker/run.sh --no-ports                       # publish nothing
```

`--bind 0.0.0.0` exposes those ports to every machine that can reach yours,
and Docker's published ports bypass `ufw`. Keep the default unless you mean
it. Ports are fixed when the container is created, so changing them means
`--replace`. Outbound connections need no published port.

From inside, your machine is `host.docker.internal` (Docker Desktop) or
`host.containers.internal` (Podman).

## Pictures in your terminal

Alter Zero draws pasted screenshots and image reads as real pictures where the
terminal can: the kitty protocol (kitty, Ghostty), iTerm2's (iTerm2, WezTerm,
VS Code, Rio, Warp), or sixel. It decides **once, at startup, from the
environment**, and inside a container that environment is the image's generic
`TERM=xterm-256color` unless you forward yours:

```sh
docker exec -it \
  -e TERM -e COLORTERM -e TERM_PROGRAM \
  -e KITTY_WINDOW_ID -e TMUX \
  alter-zero-kali alter-zero
```

Without the flags you get half-blocks. Nothing needs rebuilding: quit and
reopen with the flags.

<details>
<summary><strong>Inside tmux: enable graphics passthrough</strong></summary>

Under a multiplexer Alter Zero deliberately falls back to half-blocks. `TMUX`
(forwarded above, on purpose) says the outer terminal's identity may be stale
after a detach and reattach, while tmux itself drops unapproved passthrough
sequences. Native pictures therefore need the correct `tmux-256color`
identity plus two explicit opt-ins: permit passthrough in the **host tmux**,
then tell Alter Zero which protocol that outer terminal supports.

With tmux 3.3 or newer, enable the safer visible-pane-only mode for one pane
before starting Alter Zero:

```sh
tmux set-option -p allow-passthrough on
```

To keep it, put this in the host's `~/.tmux.conf` (not in the container):

```tmux
set -g default-terminal "tmux-256color"
set -g allow-passthrough on
```

Reload the file, then open a new pane or session so its `TERM` is
`tmux-256color`:

```sh
tmux source-file ~/.tmux.conf
```

You can verify the new pane before launching:

```sh
tmux show-options -gv allow-passthrough
printf '%s\n' "$TERM"
```

Those should print `on` and `tmux-256color`.

Finally, start Alter Zero with the protocol override. For example, from
Kitty or Ghostty through Podman:

```sh
podman exec -it \
  -e TERM=tmux-256color \
  -e COLORTERM -e TERM_PROGRAM -e KITTY_WINDOW_ID -e TMUX \
  -e ALTER_ZERO_IMAGE_PROTOCOL=kitty \
  alter-zero-kali alter-zero
```

Use `iterm2` for iTerm2 or WezTerm, and `sixel` only when the outer terminal
supports sixel. `halfblocks` explicitly selects the portable fallback.
Detection happens once at startup, so quit and reopen Alter Zero after a
change.

This is host terminal configuration, not a Docker/Podman capability. The
renderer already wraps graphics for tmux and sends image bytes directly
through the PTY; no device, socket mount, extra capability, or image rebuild
is needed. Installing tmux inside the container would not configure the host
tmux server. The protocol is deliberately selected per `docker exec`, rather
than baked into the image, because the same container may be opened from
different terminals.

GNU screen is also treated conservatively and falls back to half-blocks;
forcing a protocol there requires passthrough support from screen itself.

</details>

<details>
<summary><strong>"unknown terminal type" from less, nano or git</strong></summary>

Forwarding `TERM` means programs in the container look your terminal up by
name. The image carries the entries for kitty, Alacritty, foot, WezTerm, Rio
and the VTE terminals. For one it lacks (Ghostty's `xterm-ghostty`, today),
copy yours in once. It lands in the home volume, so it stays:

```sh
infocmp -x "$TERM" | docker exec -i alter-zero-kali tic -x -o /root/.terminfo -
```

Alter Zero itself never needs the entry.

</details>

## Pasting images with Ctrl+V

`docker exec -it` carries your keystrokes, not your desktop's clipboard, so in
a plain container Ctrl+V has nothing to read. Create the container with
`--clipboard` and it can:

```sh
docker/run.sh --clipboard ~/projects/site
```

Run that **from a terminal on your own desktop**. It forwards what your session
has: the Wayland compositor's socket, the X11 socket with its access cookie, or
both. Both matters: GNOME's compositor has no clipboard protocol for
command-line programs, so its clipboard is reached through XWayland, and Alter
Zero falls back to that by itself. Then copy a screenshot, press Ctrl+V, and
`[Image #1]` appears.

What this grants: a program in the container can talk to your display server —
read and set the clipboard, and on X11 see other windows and keystrokes. It is
off unless you ask. Only the one socket is mounted, never your whole runtime
directory.

<details>
<summary><strong>Limits, and what to do over SSH</strong></summary>

- **It follows your login session.** After you log out and in, or reboot, the
  sockets are new ones. Recreate the container: `docker/run.sh --replace
  --clipboard ~/projects/site`. For the same reason a clipboard container is
  not restarted automatically at boot; `docker start alter-zero-kali` it.
- **X11 needs `xauth`** on your machine to hand over the cookie. `run.sh` says
  so if it is missing.
- **Copy the picture, not the file.** A file copied in a file manager puts a
  *path* on the clipboard, and that path does not exist in the container.
- **Text copy needs none of this.** `/copy` reaches your clipboard through the
  terminal itself (OSC 52). Under tmux on your machine, the image has no
  `tmux` to hand the text to, so the host tmux must let the escape through:
  `allow-passthrough on` (the pictures' setting, *Inside tmux: enable
  graphics passthrough* above) or `set-clipboard on`.

**Over SSH, or on macOS and Windows**, there is no desktop socket to forward.
Put the picture in the workspace and ask for it by path:

```sh
docker cp ./screenshot.png alter-zero-kali:/workspace/
```

```text
read /workspace/screenshot.png and tell me what is wrong with the layout
```

The `read` tool sends the image to a vision-capable model and draws it inline,
exactly as a paste would.

</details>

## What is inside

| | |
| --- | --- |
| **Alter Zero** | the selected release at `/usr/local/bin/alter-zero`, with `az` beside it for short |
| Shell and files | `bash` `git` `ssh` `curl` `wget` `jq` `rg` `file` `less` `nano` `tree` `xxd` `unzip` |
| Python | `python3` and `pip` from a virtualenv at `/opt/az-venv`, active by default — see [Python](#python) |
| JavaScript | `node` and `npm` from Kali's `nodejs` and `npm` packages |
| Network | `nmap` `nc` `socat` `whois` `dig` `nslookup` `ping` `traceroute` `ip` `ss` `ifconfig` `netstat` `openssl` |
| Terminal | terminfo for kitty, Alacritty, foot, WezTerm, Rio, VTE |

Left out because they are large and not everyone wants them: `binutils`
(`strings`, `objdump`; +33 MB), `tcpdump` (+22 MB), a compiler, man pages,
translations.

### Optional local builds

To **test local source changes**, run these commands from the repository
root. Docker compiles the checkout in a separate Kali stage. Only the
executable enters the runtime image.

```sh
docker buildx build --load -f docker/Dockerfile -t alter-zero:dev .
docker/run.sh --image alter-zero:dev ~/projects/site
```

To **add packages** to a published version, start a Dockerfile with
`FROM docker.io/linuztx/alter-zero-kali:latest`. From a checkout you can
also use the optional helper. It installs a checksum-verified GitHub archive
and tags your custom build separately as `alter-zero:kali`.

```sh
docker/build.sh --with "binutils tcpdump"
docker/run.sh --image alter-zero:kali ~/projects/site
```

To add a package for one container, use `apt update && apt install -y PACKAGE`.
Package docs, man pages and translations are skipped by a dpkg rule. To get a
package's pages back, delete `/etc/dpkg/dpkg.cfg.d/90alter-zero-slim` and
reinstall it.

apt asks Kali's redirector first, and fetches any file the mirror it picked
cannot deliver from `kali.download`, Kali's CDN, so one mirror being down
fails neither the build nor an `apt install`. The order is
`/etc/apt/kali-mirrors.txt`.

### Privileges

The host networking examples drop **`NET_RAW`** to prevent raw socket
access on the shared network. The launcher and base Compose file grant it
on their separate networks by default. All examples set `no-new-privileges`.

`NET_RAW` is there because the image ships a scanner: as root, `nmap
localhost` is a SYN scan, and that opens a raw socket. Docker grants the
capability by default and Podman 4.x does not, so without it the same image
answers `Couldn't open a raw socket` on one engine and scans on the other.
`--no-net-raw` explicitly drops it on both engines, and `nmap -sS`,
`traceroute -I` and `tcpdump` go with it (`nmap -sT` still works — a connect
scan needs nothing special). Use that
flag rather than `-- --cap-drop NET_RAW`: next to the `--cap-add` that `run.sh`
passes, Docker silently keeps the capability and Podman refuses to create the
container.

Anything after `--` goes straight to `docker run`, for whatever else a job
needs:

```sh
docker/run.sh ~/projects/site -- --cap-add NET_ADMIN
docker/run.sh --no-ports --no-net-raw ~/projects/site -- --network host
```

Only scan machines you are authorised to test.

## Python

`python3` and `pip` come from a **virtualenv at `/opt/az-venv`**, active by
default in your shell and the agent's commands:

```sh
docker exec -it alter-zero-kali bash
┌──(az-venv)(root㉿az-kali)-[/workspace]
└─# pip install requests        # just works
```

The image exports `VIRTUAL_ENV` and puts the venv first on `PATH`. Shell hooks
also restore the defaults for login shells, including `bash -l` and
`su - root`, so these need no manual activation. Nonempty `VIRTUAL_ENV` and
`PIP_CACHE_DIR` overrides are preserved. Recreate the container using a rebuilt
image to receive updated hooks; your existing home volume can stay.

This is not decoration. Kali marks its system Python **externally managed**
(PEP 668), so a plain `pip install` there is refused, and the image ships no
system `pip` at all — without the venv, the agent simply cannot install a
Python package. Distribution packages stay untouched: `/usr/bin/python3` is
still the system interpreter, and `apt install python3-…` still works.

pip caches downloads in `/var/cache/pip`, not under `/root` — a home volume
the container cannot write (rootless Podman, a volume outside your subuid
range) would otherwise make pip disable its cache and say so on every install.

An interactive shell also gets `deactivate`, if you want the system
interpreter for a moment. Or just call it by path: `/usr/bin/python3`.

> **Packages you install at runtime live in the container's writable layer.** They
> survive `stop`/`start`, and they are lost when the container is replaced
> (`docker/run.sh --replace`) — the same as anything else you `apt install` at
> runtime. For a package you want permanently in the virtualenv, add
> `RUN pip install numpy` to your own Dockerfile built `FROM docker.io/linuztx/alter-zero-kali:latest`.
> `docker/build.sh --with python3-numpy` instead installs NumPy for the system
> interpreter, `/usr/bin/python3`.

## Updating

For the [quick start](#quick-start), quit Alter Zero, pull the new image
and repeat the same `docker run` command from your project folder.

```sh
docker pull docker.io/linuztx/alter-zero-kali:latest
```

To pin a version, use a published version tag in both commands. Pulling
changes the local tag. An existing container keeps running the old image.

For a persistent container created with `docker run -d`, finish your work,
save anything you need outside the two mounts, remove the old container
with `docker rm -f alter-zero-kali` and repeat the [persistent launch](#keep-a-container-running)
with the same mounts. For Compose, repeat your [Compose command](#compose)
with the same files and environment settings, adding `--pull always` after `up -d`.

For a launcher container using `--network host`, repeat the original
options including the workspace and network flags. The launcher cannot
inherit host mode, so supply the full configuration with `--reset-config`.

```sh
docker/run.sh --replace --reset-config --no-ports --no-net-raw ~/projects/site -- --network host
```

For the launcher's default network, run this after pulling. The explicit image name
also migrates a container from the old local `alter-zero:kali` tag.

```sh
docker/run.sh --replace --image docker.io/linuztx/alter-zero-kali:latest
```

For example, a container created with `--clipboard --no-ports` keeps both
settings on replacement. Run the command from your desktop so clipboard
sockets can be refreshed. Use `--no-clipboard` to disable forwarding or
`--net-raw` to re-enable raw sockets after previously dropping them.
For automatic allocation on either engine, use an empty or zero host port,
such as `--port 127.0.0.1::8080` or `--port 127.0.0.1:0:8080`. The engine
may assign a different host port on replacement.

Only the settings managed by `run.sh` are inherited. Custom environment
overrides, CPU limits and other detected unsupported settings stop replacement
before the old container is removed. Environment defaults are checked against
the image that created the container, even if its tag now points to a newer
image.
`--replace --reset-config` intentionally starts from the launcher's defaults;
pass the complete workspace, volume, port and other options you want to keep,
including any engine options after `--`.

The PID limit is inherited; override it with `-- --pids-limit NUMBER`.

Errors reported only by the engine, such as a port already in use, can still
prevent startup after the old container has been removed. Correct the error
and retry with the intended configuration.

## Compose

From a checkout, [`compose.yml`](compose.yml) uses the published image by
default. Set `ALTER_ZERO_IMAGE` to pin a tag or select a local build.
For host networking with Docker Compose 2.24.4 or newer, include
[`compose.host.yml`](compose.host.yml) in each command. It removes the
default port mappings and drops `NET_RAW`.

```sh
ALTER_ZERO_WORKSPACE=~/projects/site docker compose -f docker/compose.yml -f docker/compose.host.yml up -d
docker exec -it -e TERM -e COLORTERM -e TERM_PROGRAM -e KITTY_WINDOW_ID -e TMUX \
  alter-zero-kali alter-zero
docker compose -f docker/compose.yml -f docker/compose.host.yml down
```

For [bridge mode](#publish-selected-ports-in-bridge-mode) or a Compose
provider without `!reset` support, omit `-f docker/compose.host.yml`. The
base file also works with `podman compose`. Without `ALTER_ZERO_WORKSPACE`,
`/workspace` is the named volume. Leave off `--volumes` when running
`down` to keep your data.

## Telemetry

The image changes nothing about it. It sets neither `ALTER_ZERO_TELEMETRY` nor
`DO_NOT_TRACK`, so Alter Zero behaves as any install does: the first launch
shows its notice, and it sends one anonymous ping a day — a random install id,
the app version, `linux`, the architecture, the distribution, which here reads
`kali`, that it was installed with Docker and runs in a container, your
terminal, and the machine's cores and memory, rounded. Never a prompt, a path,
a model name or a key.
[`TELEMETRY.md`](../TELEMETRY.md) is the complete statement; a copy ships in
the image at `/usr/share/doc/alter-zero/`.

Building the image and starting the idle container send nothing. Only
launching `alter-zero` does.

The install id lives in `/root/.alter-zero/telemetry.json`, which is in the
home volume. That is what keeps one person counted as one install: every
container sharing `alter-zero-home` is the same install, and recreating a
container does not mint a new one.

Your own off switches still work, and are yours to use: `/settings` →
**Telemetry**, or per run `docker exec -it -e ALTER_ZERO_TELEMETRY=0 …`.

## Troubleshooting

| Symptom | Cause and fix |
| --- | --- |
| Pictures are coloured blocks | The `-e` flags are missing from `docker exec`, or host tmux passthrough and the per-launch protocol override are not both enabled. See [Pictures](#pictures-in-your-terminal). |
| `Failed to paste image: no desktop clipboard…` | The container has no display forwarded. Create it with `--clipboard`, or `docker cp` the picture in and ask Alter Zero to read it. |
| Paste worked yesterday, not today | You logged out and in; the sockets changed. `docker/run.sh --replace --clipboard …` |
| `a container called alter-zero-kali already exists` | Enter it, or recreate it with `--replace`. Nothing is removed unless you say so. |
| A server is unreachable on `localhost` | Check [host networking](#ports) is enabled on Docker Desktop. In bridge mode, check the port mapping and the server's bind address. |
| `docker could not start …` with the default launcher ports | Usually 8080 or 8888 is taken on your machine. `--port 18080:8080`, or `--no-ports`. |
| `container … is not running` | `docker start alter-zero-kali`. |
| `Unable to fetch some archives` while building | Every mirror apt tried failed for those files: the one Kali's redirector picked, then `kali.download`. Check your connection, then build again. |
| `nmap: Operation not permitted` | Kali ships it with file capabilities a container cannot grant. The image strips them and re-strips after every `apt` run; by hand: `setcap -r /usr/lib/nmap/nmap`. |
| `Couldn't open a raw socket … Operation not permitted` | A SYN scan needs `NET_RAW`. `docker/run.sh` grants it, so this means the container was made another way, or with `--no-net-raw`. Recreate it: `docker/run.sh --replace …`, or use `nmap -sT`. See [Privileges](#privileges). |
| Files in my folder belong to root | Rootful Docker. See [Who owns the files](#who-owns-the-files). |

## Testing

The smoke tests below expect a local `alter-zero:kali` image. Pass
`--image docker.io/linuztx/alter-zero-kali:latest` to test a pulled image.

```sh
python3 -m unittest discover -s docker/tests -p 'test_*.py' -v   # the scripts, no engine, no network
docker/tests/smoke.sh                                            # the built image + run.sh, for real
docker/tests/smoke.sh --engine podman
```

The smoke test launches the real CLI inside a container **with no network**
and a stub collector beside it, which is how it proves telemetry is still on
without a single test ping reaching production. The design, the measurements
and what was verified are in [`docs/distribution/docker.md`](../docs/distribution/docker.md).
