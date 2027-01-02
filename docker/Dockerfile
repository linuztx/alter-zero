# docker/Dockerfile — Alter Zero on headless Kali Linux (docs/distribution/docker.md).
#
# Release CI selects the verified Linux artifact. Local builds compile the
# checkout by default, or docker/build.sh installs a published archive.
# Each path stages one executable at /opt/release/alter-zero.
ARG BINARY_FROM=compile
ARG KALI_IMAGE=docker.io/kalilinux/kali-rolling:latest

# ---------------------------------------------------------------------------
# tools — the base every later stage starts from. It is the slow layer, so it
# comes first: a new Alter Zero release rebuilds only the stages below it.
# ---------------------------------------------------------------------------
FROM ${KALI_IMAGE} AS tools

# No desktop, no Kali metapackage, no compiler, and no recommended packages:
# each tool here is either small or something the agent cannot work without
# (git is what /diff and the checkpoints shell out to). Measured sizes, and
# what was left out and why, are in docs/distribution/docker.md.
#
# The dpkg excludes come first, debian:slim's own technique: translations, man
# pages (there is no `man` here to read them) and package docs are never
# unpacked — 47 MB of this layer otherwise. Each package's copyright file is
# kept. They stay in force for what you `apt install` later; delete the file
# and reinstall a package to get its pages back.
#
# The mirror list next. Kali's sources name its redirector, http.kali.org,
# which hands each file to a mirror of its choosing; when it picks one that
# has stopped answering, apt fails those files and the whole layer with them
# ("Unable to fetch some archives"). Pointed at this list instead, apt still
# asks the redirector first, and fetches whatever its pick cannot deliver from
# kali.download, Kali's Cloudflare mirror (apt-transport-mirror(1)). It stays
# in force for what you `apt install` later. Only the URIs line Kali ships is
# rewritten, so a base image without it builds as before; smoke_image.py
# checks that this one was. apt reads a mirror's priority only after a tab.
#
# The setcap line: Kali ships the scanner with forced file capabilities
# (net_admin among them). A container's default set has no NET_ADMIN, and the
# kernel then refuses to exec the binary at all — "Operation not permitted",
# as root too. Without them root simply uses whatever the runtime grants
# (docker/run.sh adds NET_RAW, which is what a SYN scan needs). A later
# `apt upgrade` would put them back, so the dpkg hook written beside it strips
# them again after every package run.
#
# `setcap -r` exits 1 when there is nothing to remove, so it is tolerated
# rather than chained strictly: on a future Kali that ships the scanner
# without those capabilities this line becomes a no-op, and failing the whole
# build at the moment its own reason disappeared would be absurd. Nothing is
# silently lost — smoke_image.py asserts the capabilities are gone *and* that
# the binary runs, so a real regression still fails, in the test that owns it.
RUN printf '%s\n' \
        '# Alter Zero container (docker/Dockerfile): a headless image reads none of these.' \
        'path-exclude /usr/share/doc/*' \
        'path-include /usr/share/doc/*/copyright' \
        'path-exclude /usr/share/man/*' \
        'path-exclude /usr/share/info/*' \
        'path-exclude /usr/share/lintian/*' \
        'path-exclude /usr/share/locale/*' \
        'path-include /usr/share/locale/locale.alias' \
        > /etc/dpkg/dpkg.cfg.d/90alter-zero-slim \
    && printf '%s\n' \
        '# Alter Zero container (docker/Dockerfile): Kali mirrors, tried in priority order.' \
        > /etc/apt/kali-mirrors.txt \
    && printf '%s\tpriority:%s\n' \
        http://http.kali.org/kali/ 1 \
        http://kali.download/kali/ 2 \
        >> /etc/apt/kali-mirrors.txt \
    && if [ -f /etc/apt/sources.list.d/kali.sources ]; then \
        sed -i 's|^URIs: http://http\.kali\.org/kali/\{0,1\}$|URIs: mirror+file:/etc/apt/kali-mirrors.txt|' \
            /etc/apt/sources.list.d/kali.sources; \
    fi \
    && apt-get update \
    && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
        ca-certificates curl wget git openssh-client \
        jq ripgrep file less nano tree xxd unzip \
        python3 python3-venv nodejs npm procps tini libcap2-bin \
        net-tools iproute2 iputils-ping traceroute \
        nmap whois netcat-openbsd socat bind9-dnsutils openssl \
        kitty-terminfo ncurses-term \
    && { setcap -r /usr/lib/nmap/nmap 2>/dev/null || true; } \
    && printf '%s\n' \
        '// Alter Zero container (docker/Dockerfile): keep the scanner runnable.' \
        'DPkg::Post-Invoke { "if [ -x /usr/lib/nmap/nmap ]; then setcap -r /usr/lib/nmap/nmap 2>/dev/null || true; fi"; };' \
        > /etc/apt/apt.conf.d/90alter-zero-nmap-caps \
    && apt-get clean \
    && rm -rf /var/lib/apt/lists/*

# Kali marks its system Python "externally managed" (PEP 668), so a plain
# `pip install` there is refused — and this image ships no system pip at all.
# So Python lives in a virtualenv: the supported way in, and the agent can
# install what a task needs without touching the distribution's packages.
# The ENV below is what activates it; this only builds it, and the cache
# directory beside it.
#
# That cache is deliberately NOT pip's default ~/.cache/pip. /root is a named
# volume, and under rootless Podman a volume whose host directory falls
# outside the user's subuid range appears inside the container as nobody —
# container root cannot write it, since CAP_DAC_OVERRIDE stops at the user
# namespace boundary — and pip then prefaces every install with "The
# directory '/root/.cache/pip' … is not writable. The cache has been
# disabled." A cache has no business in the volume that holds sign-ins
# anyway, so it lives in the image, where it is always container root's own.
#
# Two files put it in every shell, and both are in the image rather than in
# /root — which is a named volume, so anything written there reaches a fresh
# volume once and an upgrading user never.
#
#   /etc/profile.d/az-venv.sh  restores the venv after /etc/profile rewrites
#       PATH. `su -` also clears VIRTUAL_ENV and PIP_CACHE_DIR, so initialize
#       and export missing defaults before restoring PATH. Keep nonempty
#       overrides and add the venv's bin directory only once.
#   /etc/bash.bashrc  the interactive dress — the (az-venv) prompt and a
#       working `deactivate`, which only the real activate script provides.
#       It sources the same defaults first: an interactive login shell runs
#       this file before /etc/profile gets to profile.d.
#       PATH already carries the venv, and activate prepends unconditionally,
#       so the copy is dropped first or every nested shell stacks another.
#
ARG VENV=/opt/az-venv
RUN python3 -m venv "$VENV" \
    && "$VENV/bin/pip" install --no-cache-dir --upgrade pip \
    && mkdir -p /var/cache/pip \
    && printf '%s\n' \
        '# Alter Zero (docker/Dockerfile): login shells can reset PATH and su -' \
        '# clears the image environment. Restore missing defaults, once.' \
        ': "${VIRTUAL_ENV:=/opt/az-venv}"' \
        ': "${PIP_CACHE_DIR:=/var/cache/pip}"' \
        'case ":$PATH:" in' \
        '    *:"$VIRTUAL_ENV"/bin:*) ;;' \
        '    *) PATH="$VIRTUAL_ENV/bin:$PATH" ;;' \
        'esac' \
        'export VIRTUAL_ENV PIP_CACHE_DIR PATH' \
        > /etc/profile.d/az-venv.sh \
    && printf '%s\n' \
        '' \
        '# Alter Zero (docker/Dockerfile): initialize before activation because' \
        '# interactive login shells read this file before profile.d.' \
        '. /etc/profile.d/az-venv.sh' \
        'if [ -n "${VIRTUAL_ENV:-}" ] && [ -r "$VIRTUAL_ENV/bin/activate" ]; then' \
        '    PATH=":$PATH:"' \
        '    PATH="${PATH//":$VIRTUAL_ENV/bin:"/:}"' \
        '    PATH="${PATH#:}"; PATH="${PATH%:}"' \
        '    . "$VIRTUAL_ENV/bin/activate"' \
        'fi' \
        >> /etc/bash.bashrc

# Anything else you want baked in: docker/build.sh --with "binutils tcpdump".
# Its own layer, after the tools, so adding a package never reinstalls them.
ARG EXTRA_PACKAGES=""
RUN if [ -n "$EXTRA_PACKAGES" ]; then \
        apt-get update \
        && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends $EXTRA_PACKAGES \
        && apt-get clean \
        && rm -rf /var/lib/apt/lists/*; \
    fi

# ---------------------------------------------------------------------------
# Local source build with the repository's pinned toolchain. Rustup reads
# the pin before the rest of the source changes invalidate the build layer.
# ---------------------------------------------------------------------------
FROM tools AS compile
WORKDIR /build
ENV PATH=/root/.cargo/bin:${PATH}
COPY rust-toolchain.toml ./
RUN apt-get update \
    && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends build-essential \
    && curl --proto '=https' --tlsv1.2 -fsSL https://sh.rustup.rs -o /tmp/rustup-init.sh \
    && sh /tmp/rustup-init.sh -y --no-modify-path --profile minimal --default-toolchain none \
    && rustup toolchain install
# /.dockerignore admits the Cargo inputs, including the vendored patches,
# layout profiles and files embedded with include_str! and include_bytes!.
COPY . .
RUN cargo build --profile dist --locked --bin alter-zero \
    && install -Dm755 target/dist/alter-zero /opt/release/alter-zero

# docker/build.sh resolves a tag before the build so the archive layer's
# cache key changes with the release. A fork can supply its own base URL.
FROM tools AS archive
ARG ALTER_ZERO_VERSION=""
ARG ALTER_ZERO_INSTALL_BASE_URL=""
COPY install.sh /tmp/install.sh
RUN ALTER_ZERO_INSTALL_DIR=/opt/release \
    ALTER_ZERO_VERSION="$ALTER_ZERO_VERSION" \
    ALTER_ZERO_INSTALL_BASE_URL="$ALTER_ZERO_INSTALL_BASE_URL" \
    sh /tmp/install.sh

# ---------------------------------------------------------------------------
# Release CI supplies a fresh context from scripts/release.sh docker-context.
# The archive has already been verified on the target architecture.
# ---------------------------------------------------------------------------
FROM scratch AS artifact
COPY alter-zero /opt/release/alter-zero

# ---------------------------------------------------------------------------
# Select a stage by name so BuildKit skips both unused paths.
# ---------------------------------------------------------------------------
FROM ${BINARY_FROM} AS release

# ---------------------------------------------------------------------------
# The image.
# ---------------------------------------------------------------------------
FROM tools

ARG ALTER_ZERO_VERSION=""
LABEL org.opencontainers.image.title="Alter Zero · headless Kali" \
      org.opencontainers.image.description="Alter Zero on Kali Rolling, with a small set of command-line tools" \
      org.opencontainers.image.source="https://github.com/linuztx/alter-zero" \
      org.opencontainers.image.documentation="https://github.com/linuztx/alter-zero/blob/main/docker/README.md" \
      org.opencontainers.image.licenses="Apache-2.0" \
      org.opencontainers.image.version="${ALTER_ZERO_VERSION}"

COPY --from=release /opt/release/alter-zero /usr/local/bin/alter-zero
# `az`, the short command install.sh lays down beside the binary
# (docs/distribution/command-name.md). Nothing else in the image is called
# az, and the venv's bin comes first on PATH, so an Azure CLI pip-installed
# there still wins.
RUN ln -s alter-zero /usr/local/bin/az
COPY LICENSE TELEMETRY.md /usr/share/doc/alter-zero/

# /workspace is where you work; /run/alter-zero is where docker/run.sh
# --clipboard mounts the desktop's sockets (a runtime dir wants mode 0700),
# and how the daily ping knows this image (src/telemetry/machine.rs).
RUN mkdir -p /workspace && mkdir -m 0700 /run/alter-zero

# Defaults only. `docker exec -e TERM -e COLORTERM …` hands over your real
# terminal's values per session, which is what picks the image protocol.
#
# Telemetry is deliberately left alone: nothing here sets ALTER_ZERO_TELEMETRY
# or DO_NOT_TRACK, so the app behaves exactly as an ordinary install does —
# its first-run notice, its daily ping, its own off switches (TELEMETRY.md).
#
# VIRTUAL_ENV + PATH rather than a .bashrc line, because .bashrc would reach a
# person's `exec -it … bash` and miss everything else: the agent runs its own
# `bash` tool through `sh -c`, and /bin/sh here is dash, which never reads it.
# An environment variable is inherited by every process whatever started it.
ENV LANG=C.UTF-8 \
    TERM=xterm-256color \
    COLORTERM=truecolor \
    VIRTUAL_ENV=/opt/az-venv \
    PIP_CACHE_DIR=/var/cache/pip \
    PATH=/opt/az-venv/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin

# Root, as Kali's own image is: no user is added.
WORKDIR /workspace

# Nothing listens by default. docker/run.sh publishes only 8080/8888 unless
# --port is supplied; EXPOSE does not publish the other ports to the host.
EXPOSE 8080 8888
EXPOSE 22 80 3000 5000 8000 9000 9001 9002 9003 9004 9005 9006 9007 9008 9009

# Idle under an init that reaps children, so the container is a place to
# `exec` into — once for alter-zero, again for a shell — rather than one
# program's lifetime.
ENTRYPOINT ["/usr/bin/tini", "--"]
CMD ["sleep", "infinity"]
