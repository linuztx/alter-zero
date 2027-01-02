#!/usr/bin/env python3
"""What the built image promises, checked from inside it (docs/distribution/docker.md).

Run by docker/tests/smoke.sh, which pipes this file into a throwaway container:

    docker run --rm -i --network=none alter-zero:kali python3 - < docker/tests/smoke_image.py

`--network=none` is the point, not a convenience. The last check launches the
real CLI to prove telemetry is still ON in this image, and with no route out
of the container the only collector it can reach is the stub below — so a
test run can never land in the production numbers.

Standard library only: this runs on the image's own python3.
"""

import errno
import fcntl
import http.server
import json
import os
import pty
import re
import select
import shlex
import shutil
import signal
import struct
import subprocess
import sys
import tempfile
import termios
import time
from pathlib import Path

# Every tool docker/README.md says is in the image — the binary names, not the
# package names: `rg` is ripgrep, `nc` netcat-openbsd, `dig` bind9-dnsutils.
TOOLS = (
    "alter-zero", "bash", "git", "ssh", "curl", "wget", "jq", "rg", "file", "less",
    "nano", "tree", "xxd", "unzip", "python3", "node", "npm", "ps", "tini", "getcap",
    "ifconfig", "netstat", "ip", "ss", "ping", "traceroute",
    "nmap", "whois", "nc", "socat", "dig", "nslookup", "openssl",
)
# Forwarding `-e TERM` from these terminals must not break less/nano/git.
TERMINALS = ("xterm-256color", "tmux-256color", "xterm-kitty", "alacritty", "foot", "wezterm")
# Every Python tool runs out of this virtualenv (docs/distribution/docker.md *Python*).
VENV = "/opt/az-venv"
# pip's cache, deliberately outside the /root volume (docs/distribution/docker.md *Python*).
PIP_CACHE = "/var/cache/pip"
# Setting any of these in the image would change what the app reports home.
TELEMETRY_KEYS = ("ALTER_ZERO_TELEMETRY", "DO_NOT_TRACK", "ALTER_ZERO_TELEMETRY_URL")
# kali.sources names this list: Kali's redirector, then Kali's CDN for any file
# the redirector's pick cannot deliver (docs/distribution/docker.md *Mirrors*).
MIRROR_LIST = "/etc/apt/kali-mirrors.txt"
MIRRORS = ("http://http.kali.org/kali/", "http://kali.download/kali/")


def run(*args, **kwargs):
    return subprocess.run(args, capture_output=True, text=True, timeout=60, **kwargs)


def check_identity():
    assert (os.getuid(), os.getgid()) == (0, 0), "the image must run as root"
    assert os.environ.get("HOME") == "/root", f"HOME is {os.environ.get('HOME')!r}"
    assert Path.cwd() == Path("/workspace"), f"the working directory is {Path.cwd()}"
    probe = Path("/workspace/.smoke-write")
    probe.write_text("ok")
    probe.unlink()
    passwd = Path("/etc/passwd").read_text()
    humans = [line.split(":")[0] for line in passwd.splitlines()
              if line and 1000 <= int(line.split(":")[2]) < 65000]
    assert not humans, f"the image adds no user, but has: {humans}"
    os_release = Path("/etc/os-release").read_text()
    assert re.search(r"^ID=kali$", os_release, re.M), "telemetry reads ID= from here"


def check_telemetry_is_left_alone():
    for key in TELEMETRY_KEYS:
        assert key not in os.environ, f"the image sets {key}; telemetry must keep its defaults"
    assert Path("/usr/share/doc/alter-zero/TELEMETRY.md").is_file(), "the data statement ships too"


def check_tools():
    missing = [tool for tool in TOOLS if not shutil.which(tool)]
    assert not missing, f"missing from the image: {missing}"
    for terminal in TERMINALS:
        assert run("infocmp", terminal).returncode == 0, f"no terminfo entry for {terminal}"
    version = run("alter-zero", "--version").stdout.strip()
    assert re.fullmatch(r"alter-zero \d+\.\d+\.\d+(?:-[\w.-]+)?(?:\+[\w.-]+)?", version), version
    # `az`, the short command beside it (docs/distribution/command-name.md).
    short = shutil.which("az")
    assert short == "/usr/local/bin/az", f"az is {short!r}, not the link beside alter-zero"
    assert run("az", "--version").stdout.strip() == version, "az runs another binary"
    return version.removeprefix("alter-zero ")


def check_venv():
    """The virtualenv is active for *every* process, not just interactive bash.

    The agent runs its own `bash` tool through `sh -c`, and this image's /bin/sh
    is dash — so a .bashrc activation would reach a human's shell and miss the
    agent entirely. The image sets VIRTUAL_ENV and PATH instead, which every
    process inherits however it was started."""
    assert os.environ.get("VIRTUAL_ENV") == VENV, os.environ.get("VIRTUAL_ENV")
    # This interpreter was found on PATH, so it is the venv's own.
    assert sys.prefix == VENV, sys.prefix
    for tool in ("python", "python3", "pip", "pip3"):
        assert shutil.which(tool) == f"{VENV}/bin/{tool}", f"{tool} -> {shutil.which(tool)}"
    assert run("pip", "--version").stdout.startswith(f"pip "), "the venv has no working pip"
    assert f"{VENV}/lib" in run("pip", "--version").stdout, run("pip", "--version").stdout

    # Kali marks its system Python externally managed (PEP 668), which is what
    # makes a `pip install` there fail; the venv is the supported way in.
    assert list(Path("/usr/lib").glob("python3*/EXTERNALLY-MANAGED")), "no PEP 668 marker"
    assert Path("/usr/bin/python3").is_file(), "the system interpreter is still there"

    # Every shape a shell here comes in. dash is what the agent's own tool
    # calls use; interactive bash is `exec -it … bash`; and the *login* forms
    # are the ones that bite — /etc/profile rewrites PATH for root, dropping
    # the venv the image put there, so `bash -l` used to answer with the
    # system interpreter and no pip at all while VIRTUAL_ENV still claimed a
    # venv was active.
    for shell in (["sh", "-c"], ["bash", "-c"], ["bash", "-ic"],
                  ["sh", "-lc"], ["bash", "-lc"], ["bash", "-lic"]):
        seen = run(*shell, "command -v python3; echo $VIRTUAL_ENV").stdout.split()
        assert seen == [f"{VENV}/bin/python3", VENV], f"{shell}: {seen}"
        # pip is the one that goes missing entirely, so name it separately.
        found = run(*shell, "command -v pip").stdout.strip()
        assert found == f"{VENV}/bin/pip", f"{shell}: pip -> {found!r}"
        # …and PATH never stacks, however many of these nest.
        entries = run(*shell, 'printf %s "$PATH"').stdout.split(":")
        assert entries.count(f"{VENV}/bin") == 1, f"{shell}: {entries}"
    # …and PATH carries it exactly once, so sourcing activate did not stack.
    assert run("bash", "-ic", "type -t deactivate").stdout.strip() == "function", "no deactivate"
    # …and it comes from the image, not from /root. /root is a named volume:
    # anything written to /root/.bashrc reaches a fresh volume once and an
    # upgrading user never, so the interactive block lives in /etc/bash.bashrc.
    marker = "Alter Zero (docker/Dockerfile)"
    assert marker in Path("/etc/bash.bashrc").read_text(), "the block is not in the image"
    assert marker not in Path("/root/.bashrc").read_text(), \
        "the block is in the /root volume, where an upgrade can never reach it"
    # The prompt names it. Assert the *rendered* prompt (bash's ${PS1@P})
    # rather than a literal prefix: Kali's own .bashrc draws $VIRTUAL_ENV into
    # its ┌──(az-venv)(root㉿host) line and sets VIRTUAL_ENV_DISABLE_PROMPT=1
    # so activate does not also prepend one. Either mechanism, same thing seen.
    prompt = run("bash", "-ic", 'printf "%s" "${PS1@P}"').stdout
    assert "az-venv" in prompt, f"the prompt does not name the venv: {prompt!r}"
    assert run("bash", "-ic", "type -t deactivate").stdout.strip() == "function", "no deactivate"


def check_login_venv():
    """Login must restore exported defaults even when su clears the environment."""
    probe = "python3 -c " + shlex.quote(
        "import json, os, shutil, sys; "
        "print(json.dumps([sys.prefix, os.environ.get('VIRTUAL_ENV'), "
        "os.environ.get('PIP_CACHE_DIR'), shutil.which('python3'), shutil.which('pip'), "
        f"os.environ['PATH'].split(':').count('{VENV}/bin')]))"
    )
    expected = [VENV, VENV, PIP_CACHE, f"{VENV}/bin/python3", f"{VENV}/bin/pip", 1]
    interactive_probe = probe + '; printf "\\n%s\\n" "${PS1@P}"; type -t deactivate'
    cases = (
        ("su login", ["su", "-", "root", "-c", probe], False),
        # /etc/profile reads bash.bashrc before profile.d. A direct interactive
        # login must get prompt/deactivate before a later hook restores PATH.
        ("interactive login with reset environment",
         ["env", "-u", "VIRTUAL_ENV", "-u", "PIP_CACHE_DIR", "bash", "-lic", interactive_probe], True),
        # Exercise actual nesting: another login shell must not stack PATH.
        ("nested login", ["su", "-", "root", "-c", "bash -lic " + shlex.quote(interactive_probe)], True),
    )
    for label, command, interactive in cases:
        result = run(*command)
        assert result.returncode == 0, f"{label}: {result.stdout}\n{result.stderr}"
        first_line, _, shell_output = result.stdout.partition("\n")
        seen = json.loads(first_line)
        assert seen == expected, f"{label}: {seen}"
        if interactive:
            assert "az-venv" in shell_output, f"{label}: no venv in prompt: {shell_output!r}"
            assert shell_output.splitlines()[-1] == "function", f"{label}: no deactivate: {shell_output!r}"


def check_custom_venv():
    """A valid venv path can contain spaces and shell pattern metacharacters."""
    with tempfile.TemporaryDirectory(prefix="alter-zero-venv-") as scratch:
        custom = str(Path(scratch) / "custom [1]* venv")
        created = run("/usr/bin/python3", "-m", "venv", "--without-pip", custom)
        assert created.returncode == 0, created.stderr
        probe = "python3 -c " + shlex.quote(
            "import json, os, shutil, sys; "
            "print(json.dumps([sys.prefix, os.environ.get('VIRTUAL_ENV'), "
            "shutil.which('python3'), os.environ['PATH'].split(':')]))"
        )
        command = probe + "; deactivate; " + probe
        env = dict(os.environ, VIRTUAL_ENV=custom)
        for shell in (["bash", "-ic", command], ["bash", "-lic", command],
                      ["bash", "-ic", "bash -ic " + shlex.quote(command)]):
            result = run(*shell, env=env)
            assert result.returncode == 0, f"{shell}: {result.stdout}\n{result.stderr}"
            before, after = map(json.loads, result.stdout.splitlines())
            assert before[:3] == [custom, custom, f"{custom}/bin/python3"], before
            assert before[3].count(f"{custom}/bin") == 1, before
            # Deactivation must remove the custom venv, even if the inherited
            # image PATH still contains its default /opt/az-venv interpreter.
            assert after[0] != custom and after[1] is None, after
            assert f"{custom}/bin" not in after[3], after


def check_pip_cache():
    """pip's cache must not live under /root.

    /root is a named volume, and under rootless Podman a volume whose host
    directory falls outside the user's subuid range shows up inside the
    container as nobody: container root cannot write it, CAP_DAC_OVERRIDE
    stopping at the namespace boundary. pip then greets every install with
    "The directory '/root/.cache/pip' or its parent directory is not owned or
    is not writable … The cache has been disabled." A cache is the one thing
    here with no business in the volume that holds sign-ins anyway, so it
    lives in the image, where it is always the container root's own."""
    cache = os.environ.get("PIP_CACHE_DIR")
    assert cache == PIP_CACHE, f"PIP_CACHE_DIR is {cache!r}"
    assert not cache.startswith("/root"), f"{cache} is inside the home volume"
    assert Path(cache).is_dir(), f"{cache} does not exist"
    assert os.access(cache, os.W_OK), f"{cache} is not writable"
    # pip agrees, rather than us merely having exported a variable at it.
    assert run("pip", "cache", "dir").stdout.strip() == cache, run("pip", "cache", "dir").stdout
    # And nothing warns on a real install attempt (offline, so it fails at the
    # network — the warning, if any, is printed before that).
    attempt = run("pip", "install", "a-package-that-does-not-exist")
    assert "cache has been disabled" not in attempt.stdout + attempt.stderr, attempt.stdout


def check_scanner_runs():
    """Kali's forced file capabilities make the binary un-exec-able here."""
    binary = "/usr/lib/nmap/nmap"
    assert run("getcap", binary).stdout.strip() == "", "the file capabilities are back"
    result = run("nmap", "--version")
    assert result.returncode == 0, f"nmap does not run: {result.stderr.strip()}"
    # A package run would re-apply them (the postinst does); the dpkg hook
    # must take them off again. Re-applying by hand is that, minus the network.
    assert run("setcap", "cap_net_raw,cap_net_admin,cap_net_bind_service+eip", binary).returncode == 0
    hook = Path("/etc/apt/apt.conf.d/90alter-zero-nmap-caps").read_text()
    command = re.search(r'Post-Invoke \{ "(.+)"; \};', hook)
    assert command, f"the dpkg hook is not where apt reads it: {hook!r}"
    assert run("sh", "-c", command.group(1)).returncode == 0
    assert run("getcap", binary).stdout.strip() == "", "the dpkg hook did not strip them"
    assert run("nmap", "--version").returncode == 0


def check_apt_falls_back_to_kalis_cdn():
    """A file the redirector's mirror cannot deliver comes from Kali's CDN.

    http.kali.org hands each file to a mirror of its choosing, and a pick
    that had stopped answering used to fail the build outright: "Unable to
    fetch some archives". kali.sources names a mirror list instead, which
    apt works down file by file. With no network every mirror fails here,
    and that is what shows the order: the request goes to the redirector,
    then to kali.download."""
    sources = Path("/etc/apt/sources.list.d/kali.sources").read_text()
    assert re.search(rf"^URIs: mirror\+file:{re.escape(MIRROR_LIST)}$", sources, re.M), \
        f"kali.sources does not name the mirror list:\n{sources}"
    entries = [line.split("\t") for line in Path(MIRROR_LIST).read_text().splitlines()
               if line and not line.startswith("#")]
    assert entries == [[MIRRORS[0], "priority:1"], [MIRRORS[1], "priority:2"]], entries
    with tempfile.TemporaryDirectory(prefix="alter-zero-apt-") as scratch:
        (Path(scratch) / "partial").mkdir()
        # The image's own lists are left alone, and a mirror that failed is
        # not retried: apt moves to the next one at once.
        update = run("apt-get", "-o", f"Dir::State::Lists={scratch}", "-o", "Acquire::Retries=0", "update")
    tried = re.findall(r"^(?:Ign|Err):\d+ (\S+) kali-rolling InRelease$", update.stdout, re.M)
    expected = [mirror.rstrip("/") for mirror in MIRRORS]
    assert list(dict.fromkeys(tried)) == expected, \
        f"apt tried {tried}, not {expected}:\n{update.stdout}{update.stderr}"


def check_nothing_listens():
    listeners = run("ss", "-H", "-lntu").stdout.strip()
    assert not listeners, f"the idle image has listeners: {listeners}"


class Collector(http.server.BaseHTTPRequestHandler):
    def do_POST(self):
        length = int(self.headers.get("Content-Length", "0"))
        body = json.loads(self.rfile.read(length)) if 0 < length <= 8192 else None
        self.server.pings.append({"path": self.path, "agent": self.headers.get("User-Agent"), "body": body})
        self.send_response(204)
        self.end_headers()

    def log_message(self, *_args):
        pass


class Terminal:
    """The CLI on a real PTY. It asks for the cursor position at startup
    (AGENTS.md invariant 1), so every query gets an answer."""

    def __init__(self, env, cwd):
        self.pid, self.fd = pty.fork()
        if self.pid == 0:
            try:
                os.chdir(cwd)
                os.execvpe("alter-zero", ["alter-zero"], env)
            finally:
                os._exit(127)
        fcntl.ioctl(self.fd, termios.TIOCSWINSZ, struct.pack("HHHH", 40, 120, 0, 0))
        self.output = bytearray()
        self.answered = 0
        self.status = None

    def pump(self, collector, wait=0.1):
        ready, _, _ = select.select([self.fd, collector], [], [], wait)
        if collector in ready:
            collector.handle_request()
        if self.fd in ready:
            try:
                chunk = os.read(self.fd, 65536)
            except OSError as error:
                if error.errno != errno.EIO:
                    raise
                chunk = b""
            self.output.extend(chunk)
            asked = self.output.count(b"\x1b[6n")
            for _ in range(self.answered, asked):
                os.write(self.fd, b"\x1b[1;1R")
            self.answered = asked
        if self.status is None:
            pid, status = os.waitpid(self.pid, os.WNOHANG)
            if pid:
                self.status = os.waitstatus_to_exitcode(status)

    def text(self):
        return re.sub(r"\x1b\[[0-?]*[ -/]*[@-~]", "", self.output.decode("utf-8", "replace"))

    def close(self, collector):
        if self.status is None:
            os.write(self.fd, b"/quit\r")
            deadline = time.monotonic() + 5
            while self.status is None and time.monotonic() < deadline:
                self.pump(collector)
        if self.status is None:
            os.kill(self.pid, signal.SIGKILL)
            os.waitpid(self.pid, 0)
        os.close(self.fd)


def check_telemetry_is_on(version):
    """The app, launched as a user would launch it, pings — once."""
    with tempfile.TemporaryDirectory(prefix="alter-zero-smoke-") as scratch:
        root = Path(scratch)
        for name in ("config", "sessions", "skills", "agents", "work"):
            (root / name).mkdir()
        with http.server.HTTPServer(("127.0.0.1", 0), Collector) as collector:
            collector.pings = []
            env = dict(os.environ)
            for key in TELEMETRY_KEYS:
                assert key not in env
            env.update({
                # Where it pings, and nothing about WHETHER it does.
                "ALTER_ZERO_TELEMETRY_URL": f"http://127.0.0.1:{collector.server_port}/v1/ping",
                "NO_PROXY": "127.0.0.1", "no_proxy": "127.0.0.1",
                # A scratch config home, so the run is a first install.
                "ALTER_ZERO_CONFIG_DIR": str(root / "config"),
                "ALTER_ZERO_SESSIONS_DIR": str(root / "sessions"),
                "ALTER_ZERO_SKILLS_DIR": str(root / "skills"),
                "ALTER_ZERO_AGENTS_DIR": str(root / "agents"),
                "ALTER_ZERO_HISTORY_FILE": "/dev/null",
                "ALTER_ZERO_UPDATE_CHECK": "0",
                "ALTER_ZERO_STARTUP_DELAY_MS": "0",
                "ALTER_ZERO_DISABLE_KEYBOARD_ENHANCEMENT": "1",
            })
            state_file = root / "config" / "telemetry.json"

            def state():
                try:
                    return json.loads(state_file.read_text())
                except (FileNotFoundError, json.JSONDecodeError):
                    return {}

            first = Terminal(env, root / "work")
            try:
                deadline = time.monotonic() + 20
                while time.monotonic() < deadline:
                    first.pump(collector)
                    assert first.status is None, f"the CLI exited early:\n{first.text()[-1500:]}"
                    screen = first.text()
                    # Telemetry can finish before the first frame reaches the PTY.
                    if (collector.pings and state().get("last_ping_version") == version
                            and "Alter Zero" in screen and "ALTER_ZERO_TELEMETRY=0" in screen):
                        break
                else:
                    raise AssertionError(f"CLI startup or telemetry did not complete:\n{first.text()[-1500:]}")
                screen = first.text()
            finally:
                first.close(collector)

            assert "Alter Zero" in screen, "the banner never rendered"
            assert "ALTER_ZERO_TELEMETRY=0" in screen, "the first-run notice must name the off switch"
            assert len(collector.pings) == 1, collector.pings
            ping = collector.pings[0]
            assert ping["path"] == "/v1/ping" and ping["agent"] == f"alter-zero/{version}", ping
            body = ping["body"]
            assert body["version"] == version and body["os"] == "linux", body
            assert body["distro"] == "kali", f"the container must report itself as kali: {body}"
            assert body["install"] == "docker" and "container" in body["runs_in"], \
                f"the image must report itself as Docker's: {body}"
            kept = state()
            assert kept.get("enabled") is True and kept.get("notice_version") == 2, kept
            assert body["id"] == kept.get("install_id"), "the ping carries the persisted install id"

            # A relaunch on the same config home is the same install, the same
            # day: no second ping, no second notice. This is what a persistent
            # /root volume buys — and what a throwaway home would overcount.
            second = Terminal(env, root / "work")
            try:
                deadline = time.monotonic() + 4
                while time.monotonic() < deadline:
                    second.pump(collector)
                again = second.text()
            finally:
                second.close(collector)
            assert "Alter Zero" in again, "the relaunch never rendered"
            assert "ALTER_ZERO_TELEMETRY=0" not in again, "the notice repeated"
            assert len(collector.pings) == 1, "the relaunch pinged again"
            assert state().get("install_id") == kept["install_id"], "the install id changed"
            return body


def main():
    interfaces = {line.split(":")[0].strip() for line in Path("/proc/net/dev").read_text().splitlines() if ":" in line}
    assert interfaces == {"lo"}, f"run this with --network=none, not with {sorted(interfaces)}"
    check_identity()
    check_telemetry_is_left_alone()
    version = check_tools()
    check_venv()
    check_login_venv()
    check_custom_venv()
    check_pip_cache()
    check_scanner_runs()
    check_apt_falls_back_to_kalis_cdn()
    check_nothing_listens()
    ping = check_telemetry_is_on(version)
    print(json.dumps({"result": "passed", "alter_zero": version, "ping": ping}, indent=2))


if __name__ == "__main__":
    main()
