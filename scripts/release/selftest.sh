#!/usr/bin/env bash
# scripts/release/selftest.sh — the release tooling's own tests
# (docs/distribution/release.md).
#
#   scripts/release.sh selftest
#
# Every rule in lib.sh and every step is driven against a FIXTURE tree under
# a temp dir (RELEASE_ROOT points the steps at it), never the checkout: the
# readers over a manifest whose dependencies carry their own `version =`
# lines, the changelog grammar over a file with two releases, `check` against
# a consistent tree and then each way of breaking it, `package_dist` +
# `verify` over a real (tiny, C) binary so the CPU and `--version` checks run
# for real, `notes` over the changelog, `prepare` rolling a fixture forward,
# `publish --dry-run`, `download` from a stand-in github.com (release_server.py),
# and the npm packages staged, published to a stand-in
# registry (npm_registry.py) and installed back with `npm install -g`. Needs
# bash, awk, sed, tar, gzip, file, unzip for the Windows ZIPs, a C compiler
# for the native fixture, python3 for ZIP fixtures and the stand-in servers,
# and node + npm for the npm cases. CI and the release workflow run it.
set -uo pipefail
# shellcheck source-path=SCRIPTDIR
# shellcheck source=lib.sh
. "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/lib.sh"
set +e

STEPS="$RELEASE_LIB_DIR"
CHECKOUT="$(cd "$RELEASE_LIB_DIR/../.." && pwd)"

# The fixtures are tagless unless a case says otherwise, so the runner's own
# ref must not leak into them: `check` falls back to GITHUB_REF_TYPE /
# GITHUB_REF_NAME when given no tag, and the release workflow runs this ON a
# tag — so every fixture check inherited v{the release} and compared it
# against the fixture's own version (0.4.2, 0.5.0), failing four cases in
# exactly the run that matters most. The cases that DO want a tag set these
# per command, which overrides the unset.
unset GITHUB_REF_TYPE GITHUB_REF_NAME
T="$(mktemp -d)"
trap 'stop_release; stop_registry; rm -rf "$T"' EXIT

# serve_release DIST TAG — the stand-in github.com (release_server.py) over
# DIST, on an ephemeral port printed on stdout; stop_release takes it down.
# Callers read the port as $(serve_release …), a subshell, so the server's
# PID goes to a file: a variable set in here would die with the subshell and
# leave the server running past the selftest.
serve_release() {
	python3 "$STEPS/release_server.py" "$1" "$2" >"$T/port" 2>"$T/server.err" &
	printf '%s\n' "$!" >"$T/server.pid"
	local i=0
	while [ ! -s "$T/port" ] && [ "$i" -lt 100 ]; do
		sleep 0.05
		i=$((i + 1))
	done
	cat "$T/port"
}
stop_release() {
	if [ -s "$T/server.pid" ]; then
		kill "$(cat "$T/server.pid")" 2>/dev/null
		rm -f "$T/server.pid"
	fi
	rm -f "$T/port"
}
# serve_registry DIR — the stand-in registry.npmjs.org (npm_registry.py) over
# DIR, its port on stdout; stop_registry takes it down. The PID file is
# serve_release's, for the same reason.
serve_registry() {
	python3 "$STEPS/npm_registry.py" "$1" >"$T/registry-port" 2>"$T/registry.err" &
	printf '%s\n' "$!" >"$T/registry.pid"
	local i=0
	while [ ! -s "$T/registry-port" ] && [ "$i" -lt 100 ]; do
		sleep 0.05
		i=$((i + 1))
	done
	cat "$T/registry-port"
}
stop_registry() {
	if [ -s "$T/registry.pid" ]; then
		kill "$(cat "$T/registry.pid")" 2>/dev/null
		rm -f "$T/registry.pid"
	fi
	rm -f "$T/registry-port"
}
PASS=0
FAILED=0

pass() {
	PASS=$((PASS + 1))
	printf '  %sok%s  %s\n' "$_c_green" "$_c_off" "$*"
}
flunk() {
	FAILED=$((FAILED + 1))
	printf '  %sFAIL%s %s\n' "$_c_red" "$_c_off" "$*"
}
# expect_eq DESCRIPTION WANT GOT
expect_eq() {
	if [ "$2" = "$3" ]; then pass "$1"; else flunk "$1 — want '$2', got '$3'"; fi
}
# expect_ok DESCRIPTION CMD… — the command exits 0 (its output is kept in $OUT)
expect_ok() {
	local d="$1"
	shift
	if OUT="$("$@" 2>&1)"; then pass "$d"; else flunk "$d — exit $? — $OUT"; fi
}
# expect_fail DESCRIPTION CMD… — the command exits non-zero
expect_fail() {
	local d="$1"
	shift
	if OUT="$("$@" 2>&1)"; then flunk "$d — unexpectedly succeeded: $OUT"; else pass "$d"; fi
}
expect_contains() {
	case "$2" in
	*"$3"*) pass "$1" ;;
	*) flunk "$1 — '$3' not found in: $2" ;;
	esac
}
expect_lacks() {
	case "$2" in
	*"$3"*) flunk "$1 — '$3' unexpectedly found in: $2" ;;
	*) pass "$1" ;;
	esac
}
section() { printf '%s%s%s\n' "$_c_dim" "$*" "$_c_off"; }
# on_tty NAME CMD… — CMD on a 100x30 terminal of its own (pty_run.py), every
# byte it wrote kept in $T/NAME.tty; prints CMD's exit status.
on_tty() {
	local name="$1"
	shift
	python3 "$STEPS/pty_run.py" 100 30 "$T/$name.tty" "$@" >/dev/null 2>&1
	printf '%s\n' "$?"
}
# on_tty_typing NAME WHEN KEYS CMD… — on_tty, with KEYS typed on the
# terminal once CMD has written WHEN (escape codes aside).
on_tty_typing() {
	local name="$1" when="$2" keys="$3"
	shift 3
	python3 "$STEPS/pty_run.py" --type "$when" "$keys" 100 30 "$T/$name.tty" "$@" >/dev/null 2>&1
	printf '%s\n' "$?"
}
# tty_text NAME — the words and art in $T/NAME.tty, its escape codes and
# carriage returns taken out: the banner gradient puts a colour before every
# cell, so `▟█▙` is three cells apart in the bytes. Escape codes themselves
# are read in the bytes.
tty_text() {
	local esc
	esc="$(printf '\033')"
	tr -d '\r' <"$T/$1.tty" | sed "s/${esc}\[[0-9;?]*[A-Za-z]//g"
}
# wide_rows NAME LIMIT — every row of the live banner in $T/NAME.tty wider
# than LIMIT columns, with its width; nothing when all fit. A row is painted
# from a carriage return to the clear-to-end that closes it.
wide_rows() {
	python3 - "$T/$1.tty" "$2" <<'PY'
import re
import sys

data = open(sys.argv[1], "rb").read().decode("utf-8", "replace")
for row in re.findall(r"\r([^\r\n]*?)\x1b\[K", data):
    text = re.sub(r"\x1b\[[0-9;?]*[A-Za-z]", "", row)
    if len(text) > int(sys.argv[2]):
        print(f"{len(text)}: {text}")
PY
}

# craft_header TARGET FILE — an executable whose first bytes file(1) reads as
# TARGET's (an ELF, Mach-O, or PE header and zeros): a binary `verify` accepts
# for a target this machine cannot build, since it runs only the host's.
craft_header() {
	case "$1" in
	x86_64-unknown-linux-gnu) printf '\177ELF\002\001\001\000\000\000\000\000\000\000\000\000\002\000\076\000\001\000\000\000' ;;
	aarch64-unknown-linux-gnu) printf '\177ELF\002\001\001\000\000\000\000\000\000\000\000\000\002\000\267\000\001\000\000\000' ;;
	x86_64-apple-darwin) printf '\317\372\355\376\007\000\000\001\003\000\000\000\002\000\000\000' ;;
	aarch64-apple-darwin) printf '\317\372\355\376\014\000\000\001\000\000\000\000\002\000\000\000' ;;
	x86_64-pc-windows-msvc | aarch64-pc-windows-msvc)
		# DOS header (PE offset 0x40), COFF machine, PE32+ console header.
		printf 'MZ'
		head -c 58 /dev/zero
		printf '\100\000\000\000PE\000\000'
		case "$1" in
		x86_64-*) printf '\144\206' ;; # 0x8664
		aarch64-*) printf '\144\252' ;; # 0xaa64
		esac
		printf '\001\000'
		head -c 12 /dev/zero
		printf '\360\000\002\000\013\002'
		head -c 66 /dev/zero
		printf '\003\000'
		head -c 208 /dev/zero
		;;
	esac >"$2"
	head -c 64 /dev/zero >>"$2"
	chmod 755 "$2"
}

# A ZIP written independently of the packager, with an optional extra entry.
windows_zip_fixture() {
	local archive="$1" bin="$2" extra="${3:-}"
	mkdir -p "${archive%/*}"
	python3 - "$archive" "$bin" "$RELEASE_ROOT" "$extra" <<'PY'
import sys
from pathlib import Path
from zipfile import ZipFile

archive, binary, root, extra = sys.argv[1:]
stem = Path(archive).stem
with ZipFile(archive, 'w') as zip_file:
    zip_file.writestr(f'{stem}/', b'')
    zip_file.write(binary, f'{stem}/alter-zero.exe')
    for name in ('LICENSE', 'README.md', 'CHANGELOG.md'):
        zip_file.write(Path(root) / name, f'{stem}/{name}')
    if extra:
        zip_file.writestr(f'{stem}/{extra}', b'not part of the release')
PY
	write_sha256 "$archive"
}

# json FILE EXPR — EXPR evaluated by node over FILE's JSON, bound to `m`.
json() {
	node -p "const m = JSON.parse(require('fs').readFileSync(process.argv[1], 'utf8')); $2" "$1"
}
# packed DIR — the paths `npm pack` would put in DIR's tarball, sorted.
packed() {
	(cd "$1" && npm pack --dry-run --json 2>/dev/null) |
		node -e 'let s = ""; process.stdin.on("data", (d) => (s += d)).on("end", () => console.log(JSON.parse(s)[0].files.map((f) => f.path).sort().join(" ")))'
}

# A release-ready fixture: version 0.4.2 everywhere, two releases in the
# changelog, an empty [Unreleased].
fixture() {
	local root="$1"
	mkdir -p "$root"
	cat >"$root/Cargo.toml" <<'EOF'
[package]
name = "alter-zero"
version = "0.4.2"
edition = "2024"
repository = "https://github.com/example/alter-zero.git"

[dependencies]
serde = { version = "1", features = ["derive"] }
other = "9.9.9"

[dev-dependencies]
version = "8.8.8"
EOF
	cat >"$root/Cargo.lock" <<'EOF'
# This file is automatically @generated by Cargo.
version = 4

[[package]]
name = "aho-corasick"
version = "1.1.3"

[[package]]
name = "alter-zero"
version = "0.4.2"
dependencies = [
 "aho-corasick",
 "version",
]

[[package]]
name = "version"
version = "8.8.8"
EOF
	cat >"$root/README.md" <<'EOF'
# Fixture

<a href="Cargo.toml"><img src="https://img.shields.io/badge/Version-0.4.2-89DCEB?style=for-the-badge&amp;logo=github" alt="Version: 0.4.2" height="32"></a>
<a href="LICENSE"><img src="https://img.shields.io/badge/License-Apache--2.0-A6E3A1?style=for-the-badge" alt="License: Apache 2.0" height="32"></a>
EOF
	cat >"$root/CHANGELOG.md" <<'EOF'
# Changelog

## [Unreleased]

## [0.4.2] - 2026-09-12

**A fixed thing**

### Fixed

- A thing that was broken.

## [0.4.1] - 2026-09-01

### Added

- The thing.

[Unreleased]: https://github.com/example/alter-zero/compare/v0.4.2...HEAD
[0.4.2]: https://github.com/example/alter-zero/compare/v0.4.1...v0.4.2
[0.4.1]: https://github.com/example/alter-zero/releases/tag/v0.4.1
EOF
	printf 'Apache License\n' >"$root/LICENSE"
	printf 'Telemetry notice\n' >"$root/TELEMETRY.md"
	# The npm launcher package: the checkout's own, renamed and at the
	# fixture's version — derived rather than written out, so the readers
	# are proven against the real file's layout and a reformat fails here.
	mkdir -p "$root/npm"
	sed -e 's#"@linuztx/alter-zero#"@example/alter-zero#' \
		-e 's/"[0-9][0-9]*\.[0-9][0-9]*\.[0-9][0-9]*[^"]*"/"0.4.2"/' \
		"$CHECKOUT/npm/package.json" >"$root/npm/package.json"
	cp -R "$CHECKOUT/npm/bin" "$CHECKOUT/npm/scripts" "$CHECKOUT/npm/README.md" "$root/npm/"
}

# ---------------------------------------------------------------------------
section "version grammar"
for v in 0.1.0 1.2.3 10.20.30 0.2.0-rc.1 1.0.0-beta+exp.sha.5114f85; do
	if is_semver "$v"; then pass "semver accepts $v"; else flunk "semver rejects $v"; fi
done
for v in v0.1.0 0.1 01.0.0 1.2.3.4 "" 1.2.3-; do
	if is_semver "$v"; then flunk "semver accepts '$v'"; else pass "semver rejects '$v'"; fi
done
expect_eq "tag_of" "v0.4.2" "$(tag_of 0.4.2)"
expect_eq "version_of_tag" "0.4.2" "$(version_of_tag v0.4.2)"
expect_fail "version_of_tag refuses a bare version" version_of_tag 0.4.2
expect_fail "version_of_tag refuses a non-semver tag" version_of_tag v0.4
if is_prerelease 0.2.0-rc.1; then pass "0.2.0-rc.1 is a pre-release"; else flunk "0.2.0-rc.1 not seen as a pre-release"; fi
if is_prerelease 0.2.0; then flunk "0.2.0 seen as a pre-release"; else pass "0.2.0 is not a pre-release"; fi

# ---------------------------------------------------------------------------
section "Kali images and Docker Hub tags"
# Isolate the publisher completely. Neither a real engine nor gh is on PATH.
mkdir -p "$T/docker-bin"
for tool in dirname sed bash; do ln -s "$(command -v "$tool")" "$T/docker-bin/$tool"; done
cat >"$T/docker-bin/docker" <<'EOF'
#!/bin/sh
case "$1 $2" in
"image inspect")
	for image do :; done
	arch=${image##*:}
	if [ "$arch" = arm64 ]; then arch=${SECOND_ARCH:-arm64}; fi
	printf 'linux/%s v%s\n' "$arch" "$IMAGE_VERSION" ;;
*)
	echo "docker $*"
	[ "$1" != push ] || [ -z "${FAIL_PUSH:-}" ] ;;
esac
EOF
cat >"$T/docker-bin/gh" <<'EOF'
#!/bin/sh
echo "called gh" >&2
echo "$LATEST"
EOF
chmod +x "$T/docker-bin/docker" "$T/docker-bin/gh"
docker_fixture() {
	PATH="$T/docker-bin" IMAGE_VERSION="${IMAGE_VERSION:-$1}" LATEST="${LATEST:-v$1}" \
		"$BASH" "$CHECKOUT/scripts/release.sh" docker "$@"
}
hub=docker.io/linuztx/alter-zero-kali
expect_ok "a stable tag publishes a multi-platform index" docker_fixture 0.4.2
expect_contains "…after pushing both images" "$OUT" "docker push $hub:arm64-v0.4.2"
expect_contains "…with both version spellings and latest" "$OUT" \
	"docker buildx imagetools create --tag $hub:v0.4.2 --tag $hub:0.4.2 --tag $hub:latest $hub:amd64-v0.4.2 $hub:arm64-v0.4.2"
expect_ok "a pre-release publishes a Docker-safe version" docker_fixture 0.5.0-rc.1+build.2
expect_contains "…with build metadata" "$OUT" "--tag $hub:v0.5.0-rc.1_build.2"
expect_lacks "…without latest" "$OUT" ":latest"
LATEST=v0.5.0 expect_ok "a late retry can publish its own version" docker_fixture 0.4.2
expect_lacks "…without rolling back latest" "$OUT" ":latest"
SECOND_ARCH=amd64 expect_fail "a duplicate architecture is refused" docker_fixture 0.4.2
expect_lacks "…before either push" "$OUT" "docker push"
IMAGE_VERSION=0.4.1 expect_fail "a stale image is refused" docker_fixture 0.4.2
expect_lacks "…before either push" "$OUT" "docker push"
FAIL_PUSH=1 expect_fail "a failed upload fails publication" docker_fixture 0.4.2
expect_lacks "…without creating the public tags" "$OUT" "imagetools create"
FAIL_PUSH=1 expect_ok "a Docker rehearsal never pushes" docker_fixture 0.4.2 --dry-run
expect_lacks "…or contacts GitHub" "$OUT" "called gh"
expect_contains "…and prints the planned tags" "$OUT" "imagetools create"
expect_fail "a malformed version is refused" docker_fixture "0.4.2/../"
expect_lacks "…before either push" "$OUT" "docker push"
release_workflow="$CHECKOUT/.github/workflows/release.yml"
builder="$(sed -n '/^  docker-build:/,/^  docker-publish:/p' "$release_workflow")"
expect_contains "Kali waits for the verified release artifacts" "$builder" 'needs: [check, verify-release]'
expect_eq "each native Kali runner selects its Linux archive" \
	"amd64 x86_64-unknown-linux-gnu
arm64 aarch64-unknown-linux-gnu" \
	"$(awk '/- arch:/ { arch=$3 } / target:/ { print arch, $2 }' <<<"$builder")"
expect_contains "Kali downloads just that target from this run" "$builder" "name: dist-\${{ matrix.target }}"
expect_contains "Kali stages only verified inputs" "$builder" 'scripts/release.sh docker-context dist kali-context'
expect_contains "Kali selects the prebuilt binary stage" "$builder" '--build-arg BINARY_FROM=artifact'
expect_contains "Kali builds from the isolated context" "$builder" '--file docker/Dockerfile kali-context'
expect_contains "the installed executable must equal the release binary" "$builder" 'cmp - kali-context/alter-zero'
publisher="$(sed -n '/^  docker-publish:/,/^  [a-z].*:$/p' "$release_workflow")"
expect_contains "Docker Hub needs both images and a published release" "$publisher" "needs: [check, publish, docker-build]"
expect_contains "Docker Hub login runs only for a publishing tag" "$publisher" \
	"github.ref_type == 'tag' && needs.check.outputs.publish == 'true'"
expect_contains "only the Docker Hub environment can publish images" "$publisher" "environment: dockerhub"
expect_contains "the Docker Hub job calls the tested publisher" "$publisher" "scripts/release.sh docker \"\$VERSION\""
expect_eq "the Kali build matrix runs ARM64 natively" "ubuntu-24.04-arm" \
	"$(awk '/- arch: arm64$/ { getline; print $2 }' "$release_workflow")"

# ---------------------------------------------------------------------------
section "readers"
fixture "$T/fx"
export RELEASE_ROOT="$T/fx"
expect_eq "manifest version is [package]'s, not a dependency's" "0.4.2" "$(manifest_version)"
expect_eq "manifest name" "alter-zero" "$(manifest_name)"
expect_eq "manifest repository drops .git" "https://github.com/example/alter-zero" "$(manifest_repository)"
expect_eq "repo slug" "example/alter-zero" "$(repo_slug)"
expect_eq "lock version of the crate (not the crate named 'version')" "0.4.2" "$(lock_version alter-zero)"
expect_eq "lock version of another package" "8.8.8" "$(lock_version version)"
expect_eq "README badge label" "0.4.2" "$(readme_badge_version)"
expect_eq "README alt text" "0.4.2" "$(readme_alt_version)"
mkdir -p "$T/pre"
sed -e 's/Version-0\.4\.2-/Version-0.5.0--rc.1-/' -e 's/Version: 0\.4\.2/Version: 0.5.0-rc.1/' "$T/fx/README.md" >"$T/pre/README.md"
RELEASE_ROOT="$T/pre" expect_eq "README badge unescapes -- to -" "0.5.0-rc.1" "$(RELEASE_ROOT="$T/pre" readme_badge_version)"
expect_eq "badge_escape" "0.5.0--rc.1" "$(badge_escape 0.5.0-rc.1)"

# ---------------------------------------------------------------------------
section "npm readers"
expect_eq "npm package name" "@example/alter-zero" "$(npm_name)"
expect_eq "npm package version (not a dependency's, nor engines')" "0.4.2" "$(npm_version)"
expect_eq "npm pins, one per platform package" "@example/alter-zero-darwin-arm64 0.4.2
@example/alter-zero-darwin-x64 0.4.2
@example/alter-zero-linux-arm64 0.4.2
@example/alter-zero-linux-x64 0.4.2" "$(npm_pins)"
expect_eq "npm platform of a Linux target" "linux-arm64" "$(npm_platform aarch64-unknown-linux-gnu)"
expect_eq "npm platform of a macOS target" "darwin-x64" "$(npm_platform x86_64-apple-darwin)"
expect_fail "npm_platform refuses a target the release does not build" npm_platform x86_64-unknown-linux-musl
expect_eq "npm package of a target" "@example/alter-zero-linux-x64" "$(npm_package_of x86_64-unknown-linux-gnu)"
expect_eq "a release is published as latest" "latest" "$(npm_dist_tag 0.4.2)"
expect_eq "a pre-release as next" "next" "$(npm_dist_tag 0.5.0-rc.1)"
expect_fail "Windows x64 has no npm platform package" npm_platform x86_64-pc-windows-msvc
expect_fail "Windows ARM64 has no npm platform package" npm_platform aarch64-pc-windows-msvc
for workflow in ci release; do
	expect_eq "$workflow runs Windows ARM64 natively" "windows-11-arm" \
		"$(awk '/- target: aarch64-pc-windows-msvc$/ { getline; print $2 }' "$CHECKOUT/.github/workflows/$workflow.yml")"
done
expect_eq "the release matrix agrees with the full verifier" \
	"$(printf '%s\n' "$RELEASE_TARGETS" | tr ' ' '\n' | sort)" \
	"$(sed -n 's/^ *- target: //p' "$CHECKOUT/.github/workflows/release.yml" | sort)"
if command -v node >/dev/null 2>&1; then
	expect_eq "the launcher looks each platform package up by lib.sh's name for it" \
		"$(for t in $NPM_TARGETS; do printf '%s %s\n' "$(npm_platform "$t")" "$t"; done | sort)" \
		"$(node -e 'const p = require(process.argv[1]).PLATFORMS; for (const k of Object.keys(p).sort()) console.log(k, p[k])' "$CHECKOUT/npm/bin/alter-zero.js")"
else
	warn "no node — skipping the launcher's platform table case"
fi

# ---------------------------------------------------------------------------
section "changelog"
expect_eq "released versions, newest first" "0.4.2 0.4.1" "$(changelog_versions | tr '\n' ' ' | sed 's/ $//')"
expect_eq "heading date" "2026-09-12" "$(changelog_date 0.4.2)"
expect_eq "no date for an unknown version" "" "$(changelog_date 0.9.9)"
expect_eq "previous of 0.4.2" "0.4.1" "$(changelog_previous 0.4.2)"
expect_eq "previous of the first release" "" "$(changelog_previous 0.4.1)"
expect_eq "section body, trimmed" "**A fixed thing**

### Fixed

- A thing that was broken." "$(changelog_section 0.4.2)"
expect_eq "last section stops before the link block" "### Added

- The thing." "$(changelog_section 0.4.1)"
expect_eq "empty [Unreleased]" "" "$(changelog_section Unreleased)"
expect_eq "link reference" "https://github.com/example/alter-zero/releases/tag/v0.4.1" "$(changelog_link 0.4.1)"

# ---------------------------------------------------------------------------
section "assets"
expect_eq "asset archive name" "alter-zero-v0.4.2-x86_64-unknown-linux-gnu.tar.gz" "$(asset_archive 0.4.2 x86_64-unknown-linux-gnu)"
expect_eq "asset_target parses the triple back" "aarch64-apple-darwin" "$(asset_target alter-zero-v0.4.2-aarch64-apple-darwin.tar.gz 0.4.2)"
expect_fail "asset_target refuses another version" asset_target alter-zero-v0.4.1-aarch64-apple-darwin.tar.gz 0.4.2
expect_fail "asset_target refuses a foreign name" asset_target notes.tar.gz 0.4.2
windows_target=x86_64-pc-windows-msvc
windows_stem="alter-zero-v0.4.2-$windows_target"
windows_name="$windows_stem.zip"
expect_eq "the Windows asset uses a ZIP" "$windows_name" "$(asset_archive 0.4.2 "$windows_target")"
expect_eq "asset_target reads the Windows target" "$windows_target" "$(asset_target "$windows_name" 0.4.2)"
expect_fail "a Windows tarball cannot masquerade as the Windows ZIP" asset_target "$windows_stem.tar.gz" 0.4.2
arm64_target=aarch64-pc-windows-msvc
arm64_stem="alter-zero-v0.4.2-$arm64_target"
arm64_name="$arm64_stem.zip"
expect_eq "the Windows ARM64 asset uses a ZIP" "$arm64_name" "$(asset_archive 0.4.2 "$arm64_target")"
expect_eq "asset_target reads the Windows ARM64 target" "$arm64_target" "$(asset_target "$arm64_name" 0.4.2)"
expect_fail "a Windows ARM64 tarball cannot masquerade as the ZIP" asset_target "$arm64_stem.tar.gz" 0.4.2
expect_fail "a Linux ZIP is not a release asset" asset_target alter-zero-v0.4.2-x86_64-unknown-linux-gnu.zip 0.4.2
expect_eq "platform label" "macOS Apple silicon" "$(platform_label aarch64-apple-darwin)"
expect_eq "unknown platform falls back to the triple" "riscv64gc-unknown-linux-gnu" "$(platform_label riscv64gc-unknown-linux-gnu)"
expect_eq "format words" "ELF 64-bit|aarch64" "$(binary_format_words aarch64-unknown-linux-gnu)"
case "$(host_target)" in
*-unknown-linux-gnu | *-apple-darwin) pass "host target is $(host_target)" ;;
*) flunk "host target is $(host_target)" ;;
esac

# ---------------------------------------------------------------------------
section "check"
expect_ok "a consistent tree passes" bash "$STEPS/check.sh"
expect_ok "…and with its tag" bash "$STEPS/check.sh" v0.4.2
expect_fail "a tag for another version fails" bash "$STEPS/check.sh" v0.4.3
expect_contains "…naming the expected tag" "$OUT" "expected v0.4.2"
expect_fail "a malformed tag fails" bash "$STEPS/check.sh" 0.4.2
GITHUB_REF_TYPE=tag GITHUB_REF_NAME=v0.4.9 expect_fail "the workflow's tag variables are read" bash "$STEPS/check.sh"
GITHUB_REF_TYPE=branch GITHUB_REF_NAME=main expect_ok "a branch ref is not a tag" bash "$STEPS/check.sh"

fixture "$T/bad-lock" && sed 's/^version = "0.4.2"$/version = "0.4.1"/' "$T/fx/Cargo.lock" >"$T/bad-lock/Cargo.lock"
RELEASE_ROOT="$T/bad-lock" expect_fail "a stale Cargo.lock fails" bash "$STEPS/check.sh"
expect_contains "…and says so" "$OUT" "Cargo.lock records alter-zero 0.4.1"

fixture "$T/bad-readme" && sed 's/0\.4\.2/0.4.1/g' "$T/fx/README.md" >"$T/bad-readme/README.md"
RELEASE_ROOT="$T/bad-readme" expect_fail "a stale README badge fails" bash "$STEPS/check.sh"

fixture "$T/no-section" && sed '/^## \[0.4.2\]/,/^## \[0.4.1\]/{/^## \[0.4.1\]/!d;}' "$T/fx/CHANGELOG.md" >"$T/no-section/CHANGELOG.md"
RELEASE_ROOT="$T/no-section" expect_fail "a missing changelog section fails" bash "$STEPS/check.sh"
expect_contains "…pointing at prepare" "$OUT" "prepare"

fixture "$T/no-link" && grep -v '^\[0.4.2\]: ' "$T/fx/CHANGELOG.md" >"$T/no-link/CHANGELOG.md"
RELEASE_ROOT="$T/no-link" expect_fail "a missing link reference fails" bash "$STEPS/check.sh"

fixture "$T/no-changelog" && rm "$T/no-changelog/CHANGELOG.md"
RELEASE_ROOT="$T/no-changelog" expect_fail "a missing CHANGELOG.md fails" bash "$STEPS/check.sh"

fixture "$T/pending" && awk '/^## \[Unreleased\]$/ { print; print ""; print "### Added"; print ""; print "- Not yet rolled."; next } { print }' "$T/fx/CHANGELOG.md" >"$T/pending/CHANGELOG.md"
RELEASE_ROOT="$T/pending" expect_ok "pending [Unreleased] entries pass without a tag" bash "$STEPS/check.sh"
RELEASE_ROOT="$T/pending" expect_fail "…but fail on the release's tag" bash "$STEPS/check.sh" v0.4.2
expect_contains "…saying they were not rolled" "$OUT" "roll them into"

fixture "$T/npm-stale" && sed 's/^  "version": "0.4.2",$/  "version": "0.4.1",/' "$T/fx/npm/package.json" >"$T/npm-stale/npm/package.json"
RELEASE_ROOT="$T/npm-stale" expect_fail "a stale npm/package.json version fails" bash "$STEPS/check.sh"
expect_contains "…naming the file" "$OUT" "npm/package.json says 0.4.1"

fixture "$T/npm-pin" && sed 's#"@example/alter-zero-linux-arm64": "0.4.2"#"@example/alter-zero-linux-arm64": "0.4.1"#' "$T/fx/npm/package.json" >"$T/npm-pin/npm/package.json"
RELEASE_ROOT="$T/npm-pin" expect_fail "a platform package pinned at another version fails" bash "$STEPS/check.sh"
expect_contains "…naming the package" "$OUT" "pins @example/alter-zero-linux-arm64 at 0.4.1"

fixture "$T/npm-unpinned" && grep -v 'alter-zero-darwin-x64' "$T/fx/npm/package.json" >"$T/npm-unpinned/npm/package.json"
RELEASE_ROOT="$T/npm-unpinned" expect_fail "a platform package missing from optionalDependencies fails" bash "$STEPS/check.sh"
expect_contains "…naming it" "$OUT" "@example/alter-zero-darwin-x64"

fixture "$T/npm-extra" && awk '{ print } /alter-zero-darwin-x64"/ { print "    \"@example/alter-zero-linux-riscv64\": \"0.4.2\"," }' "$T/fx/npm/package.json" >"$T/npm-extra/npm/package.json"
RELEASE_ROOT="$T/npm-extra" expect_fail "a pin for a platform no release target builds fails" bash "$STEPS/check.sh"
expect_contains "…naming it" "$OUT" "@example/alter-zero-linux-riscv64"

fixture "$T/npm-missing" && rm "$T/npm-missing/npm/package.json"
RELEASE_ROOT="$T/npm-missing" expect_fail "a missing npm/package.json fails" bash "$STEPS/check.sh"
expect_contains "…saying so" "$OUT" "npm/package.json is missing"

# ---------------------------------------------------------------------------
section "Windows ZIP"
windows_dist="$T/dist-windows"
windows_archive="$windows_dist/$windows_name"
if command -v python3 >/dev/null 2>&1; then
	craft_header "$windows_target" "$T/fixture.exe"
	windows_zip_fixture "$windows_archive" "$T/fixture.exe"
	expect_ok "verify accepts a Windows ZIP with a native x64 executable" bash "$STEPS/verify.sh" "$windows_dist"
	expect_contains "…using the Windows platform label" "$OUT" "Windows x64 (MSVC)"

	windows_zip_fixture "$T/windows-extra/$windows_name" "$T/fixture.exe" notes.txt
	expect_fail "verify refuses extra files in a Windows ZIP" bash "$STEPS/verify.sh" "$T/windows-extra"
	expect_contains "…as a ZIP layout error" "$OUT" "unexpected layout"

	arm64_archive="$windows_dist/$arm64_name"
	craft_header "$arm64_target" "$T/arm64.exe"
	windows_zip_fixture "$arm64_archive" "$T/arm64.exe"
	expect_ok "verify accepts both Windows ZIPs with their matching native executables" bash "$STEPS/verify.sh" "$windows_dist"
	expect_contains "…using the Windows ARM64 platform label" "$OUT" "Windows ARM64 (MSVC)"

	windows_zip_fixture "$T/windows-wrong-x64/$windows_name" "$T/arm64.exe"
	expect_fail "verify refuses an ARM64 executable in the x64 ZIP" bash "$STEPS/verify.sh" "$T/windows-wrong-x64"
	expect_contains "…diagnosing the wrong Windows x64 machine" "$OUT" "expected PE32+ executable with machine 0x8664"
	windows_zip_fixture "$T/windows-wrong-arm64/$arm64_name" "$T/fixture.exe"
	expect_fail "verify refuses an x64 executable in the ARM64 ZIP" bash "$STEPS/verify.sh" "$T/windows-wrong-arm64"
	expect_contains "…diagnosing the wrong Windows ARM64 machine" "$OUT" "expected PE32+ executable with machine 0xaa64"

	# ARM64EC (0xa641) can be described as both ARM64 and x86-64 by file(1).
	cp "$T/arm64.exe" "$T/arm64ec.exe"
	printf '\101\246' | dd of="$T/arm64ec.exe" bs=1 seek=68 conv=notrunc 2>/dev/null
	for name in "$arm64_name" "$windows_name"; do
		windows_zip_fixture "$T/windows-hybrid/$name" "$T/arm64ec.exe"
	done
	expect_fail "verify refuses ARM64EC in both native ZIPs" bash "$STEPS/verify.sh" "$T/windows-hybrid"
	expect_contains "…diagnosing ARM64EC in the ARM64 ZIP" "$OUT" "$arm64_name: expected PE32+ executable with machine 0xaa64"
	expect_contains "…diagnosing ARM64EC in the x64 ZIP" "$OUT" "$windows_name: expected PE32+ executable with machine 0x8664"

	cp "$T/arm64.exe" "$T/pe32.exe"
	printf '\013\001' | dd of="$T/pe32.exe" bs=1 seek=88 conv=notrunc 2>/dev/null
	windows_zip_fixture "$T/windows-wrong-format/$arm64_name" "$T/pe32.exe"
	expect_fail "verify requires PE32+ even with the correct ARM64 machine" bash "$STEPS/verify.sh" "$T/windows-wrong-format"
	expect_contains "…diagnosing the wrong binary format" "$OUT" "expected PE32+ executable with machine 0xaa64"

	cp -R "$windows_dist" "$T/windows-bad-sum"
	printf '%064d  %s\n' 0 "$windows_name" >"$T/windows-bad-sum/$windows_name.sha256"
	expect_fail "verify refuses a Windows ZIP with the wrong checksum" bash "$STEPS/verify.sh" "$T/windows-bad-sum"
	expect_contains "…naming the checksum mismatch" "$OUT" ".sha256 is missing, names another file, or does not match"

	expect_ok "publish rehearses both Windows ZIPs without uploading" bash "$STEPS/publish.sh" 0.4.2 "$windows_dist" --dry-run
	for archive in "$windows_archive" "$arm64_archive"; do
		name="$(basename "$archive")"
		expect_contains "…sending $name to the draft release" "$OUT" "$name "
		expect_lacks "…leaving $name.sha256 out of the release" "$OUT" "$name.sha256"
		expect_contains "…listing $name in SHA256SUMS" "$(cat "$windows_dist/SHA256SUMS" 2>/dev/null)" "$(cat "$archive.sha256")"
	done
else
	warn "no python3 — skipping Windows ZIP fixtures"
fi

# ---------------------------------------------------------------------------
section "package + verify"
host="$(host_target)"
if command -v cc >/dev/null 2>&1; then
	cat >"$T/fake.c" <<'EOF'
#include <stdio.h>
#include <string.h>
int main(int argc, char **argv) {
	if (argc > 1 && strcmp(argv[1], "--version") == 0) { puts("alter-zero 0.4.2"); return 0; }
	return 1;
}
EOF
	if cc -o "$T/fake-bin" "$T/fake.c" 2>"$T/cc.log"; then
		archive="$(package_dist "$T/fake-bin" 0.4.2 "$host" "$T/dist")"
		expect_eq "package_dist names the archive" "$T/dist/alter-zero-v0.4.2-$host.tar.gz" "$archive"
		if [ -f "$archive.sha256" ]; then pass "…beside its .sha256"; else flunk "no .sha256 beside $archive"; fi
		expected_entries="$(printf '%s\n' \
			"alter-zero-v0.4.2-$host" \
			"alter-zero-v0.4.2-$host/CHANGELOG.md" \
			"alter-zero-v0.4.2-$host/LICENSE" \
			"alter-zero-v0.4.2-$host/README.md" \
			"alter-zero-v0.4.2-$host/alter-zero" | sort)"
		expect_eq "the archive holds exactly the stem dir and four files" "$expected_entries" "$(tar -tzf "$archive" | sed 's#/$##' | sort)"
		sleep 1 # straddle a second boundary: the copies' own mtimes must not leak into the archive
		second="$(package_dist "$T/fake-bin" 0.4.2 "$host" "$T/dist2")"
		expect_eq "packaging is reproducible across time" "$(sha256_of "$archive")" "$(sha256_of "$second")"
		expect_ok "verify passes a good dist" bash "$STEPS/verify.sh" "$T/dist"
		expect_contains "…running --version on the host's asset" "$OUT" "alter-zero --version"
		expect_ok "verify takes an explicit version" bash "$STEPS/verify.sh" "$T/dist" --version 0.4.2
		expect_fail "verify refuses another version" bash "$STEPS/verify.sh" "$T/dist" --version 0.4.3
		expect_fail "verify refuses an empty dist" bash "$STEPS/verify.sh" "$T/empty-dist" 2>/dev/null || true
		mkdir -p "$T/empty-dist"
		expect_fail "verify refuses a dist with no archives" bash "$STEPS/verify.sh" "$T/empty-dist"

		cp -R "$T/dist" "$T/dist-badsum"
		printf '%s  %s\n' "0000000000000000000000000000000000000000000000000000000000000000" "$(basename "$archive")" >"$T/dist-badsum/$(basename "$archive").sha256"
		# …and in SHA256SUMS too, which is what a downloader actually reads.
		write_sha256sums "$T/dist-badsum" >/dev/null
		expect_fail "a wrong .sha256 fails" bash "$STEPS/verify.sh" "$T/dist-badsum"
		expect_contains "…naming the checksum" "$OUT" ".sha256"

		cp -R "$T/dist" "$T/dist-stray" && printf 'oops\n' >"$T/dist-stray/notes.txt"
		expect_fail "a stray file in dist fails" bash "$STEPS/verify.sh" "$T/dist-stray"
		expect_contains "…naming it" "$OUT" "notes.txt"

		cp -R "$T/dist" "$T/dist-sums" && cat "$T/dist-sums"/*.sha256 >"$T/dist-sums/SHA256SUMS"
		expect_ok "a SHA256SUMS agreeing with the per-asset files passes" bash "$STEPS/verify.sh" "$T/dist-sums"
		printf '%s  missing.tar.gz\n' "0000000000000000000000000000000000000000000000000000000000000000" >>"$T/dist-sums/SHA256SUMS"
		expect_fail "a SHA256SUMS naming a missing file fails" bash "$STEPS/verify.sh" "$T/dist-sums"

		# A release as published — its archives and SHA256SUMS, never the
		# per-asset files — is `download`'s to put back in a built dist's shape
		# (below); verify holds every archive to the .sha256 beside it.
		mkdir -p "$T/dist-as-published"
		cp "$T/dist"/*.tar.gz "$T/dist"/*.tar.gz.sha256 "$T/dist-as-published/"
		write_sha256sums "$T/dist-as-published" >/dev/null
		rm -f "$T/dist-as-published"/*.tar.gz.sha256
		expect_fail "verify refuses an archive with no .sha256 beside it, SHA256SUMS or not" bash "$STEPS/verify.sh" "$T/dist-as-published"
		expect_contains "…saying so" "$OUT" ".sha256 is missing"
		# shellcheck disable=SC2016 # $1 and $2 are bash -c's own arguments
		expect_fail "write_sha256sums refuses a dist with no per-asset files to gather" bash -c '. "$1/lib.sh"; write_sha256sums "$2"' _ "$STEPS" "$T/dist-as-published"
		expect_contains "…naming what is missing" "$OUT" "no per-asset .sha256 files"
		expect_eq "…leaving the SHA256SUMS there as it was" "1" "$(grep -c "$(basename "$archive")" "$T/dist-as-published/SHA256SUMS")"

		mkdir -p "$T/dist-layout/x/alter-zero-v0.4.2-$host"
		cp "$T/fake-bin" "$T/dist-layout/x/alter-zero-v0.4.2-$host/alter-zero"
		cp "$T/fx/LICENSE" "$T/dist-layout/x/alter-zero-v0.4.2-$host/"
		tar_reproducible "$T/dist-layout/x" "alter-zero-v0.4.2-$host" "$T/dist-layout/alter-zero-v0.4.2-$host.tar.gz"
		write_sha256 "$T/dist-layout/alter-zero-v0.4.2-$host.tar.gz"
		rm -rf "$T/dist-layout/x"
		expect_fail "an archive missing README/CHANGELOG fails" bash "$STEPS/verify.sh" "$T/dist-layout"
		expect_contains "…as a layout problem" "$OUT" "unexpected layout"

		case "$host" in
		x86_64-*) other="${host/x86_64/aarch64}" ;;
		*) other="${host/aarch64/x86_64}" ;;
		esac
		package_dist "$T/fake-bin" 0.4.2 "$other" "$T/dist-cpu" >/dev/null
		expect_fail "a host binary labelled as $other fails the CPU check" bash "$STEPS/verify.sh" "$T/dist-cpu"
		expect_contains "…quoting file(1)" "$OUT" "file says"

		case "$host" in
		x86_64-unknown-linux-gnu | aarch64-unknown-linux-gnu)
			section "Kali release context"
			context="$T/kali context"
			expect_ok "stage the native Linux release for Docker" "$CHECKOUT/scripts/release.sh" docker-context "$T/dist" "$context"
			if [ -d "$context" ]; then
				expect_eq "only the binary and notices enter the build" "$(printf 'LICENSE\nTELEMETRY.md\nalter-zero')" "$(LC_ALL=C ls -A1 "$context")"
				expect_ok "the executable is byte-identical to the packaged one" cmp "$T/fake-bin" "$context/alter-zero"
				expect_ok "the staged binary runs" "$context/alter-zero" --version
				expect_ok "the notice comes from this checkout" cmp "$T/fx/TELEMETRY.md" "$context/TELEMETRY.md"
				expect_fail "a context cannot silently reuse stale files" "$CHECKOUT/scripts/release.sh" docker-context "$T/dist" "$context"
			fi
			for invalid in dist-badsum dist-layout dist-cpu dist-as-published; do
				expect_fail "reject $invalid before staging" "$CHECKOUT/scripts/release.sh" docker-context "$T/$invalid" "$T/kali-$invalid"
				expect_ok "…without leaving a build context" test ! -e "$T/kali-$invalid"
			done
			;;
		esac

		section "publish --dry-run"
		expect_ok "a dry run needs no gh" env PATH="/nonexistent:$PATH" bash "$STEPS/publish.sh" 0.4.2 "$T/dist" --dry-run
		expect_contains "…printing the draft create" "$OUT" "gh release create v0.4.2 -R example/alter-zero --draft --verify-tag"
		expect_contains "…with the notes" "$OUT" "--notes-file"
		expect_contains "…titled by the tag alone" "$OUT" "--title v0.4.2 --notes-file"
		expect_lacks "…never the tag plus the changelog's title" "$OUT" "A\\ fixed\\ thing"
		expect_contains "…uploading the archive" "$OUT" "alter-zero-v0.4.2-$host.tar.gz"
		expect_contains "…and SHA256SUMS" "$OUT" "SHA256SUMS"
		expect_lacks "…but no per-asset checksum files" "$OUT" ".tar.gz.sha256"
		expect_contains "…and the publish flip" "$OUT" "gh release edit v0.4.2 -R example/alter-zero --draft=false --latest"
		if [ -f "$T/dist/SHA256SUMS" ]; then pass "…after writing SHA256SUMS"; else flunk "no SHA256SUMS written"; fi
		expect_ok "the dist still verifies with SHA256SUMS" bash "$STEPS/verify.sh" "$T/dist"
		expect_fail "publish refuses a dist that fails verify" bash "$STEPS/publish.sh" 0.4.2 "$T/dist-badsum" --dry-run

		section "install.sh"
		# install.sh must run under whatever `sh` is, and bash 3.2 — the one
		# macOS has — reads the byte after a bare `$name` as part of the name
		# in a UTF-8 locale: `$dim` followed by `·` asked for a variable named
		# `dim` plus the first byte of `·`, and `set -u` aborted the install
		# before the download. Braced, the name ends at the brace on every
		# shell and in every locale, so no bare expansion may touch a
		# non-ASCII byte. Byte semantics on purpose: in a UTF-8 locale the
		# multibyte character is `print` and this pattern would find nothing.
		expect_eq "no bare \$name runs into a non-ASCII byte (bash 3.2 reads it as part of the name)" "" \
			"$(LC_ALL=C grep -nE '[$]([A-Za-z_][A-Za-z0-9_]*|[0-9]+|[-?@*#!$])[^[:print:][:space:]]' "$CHECKOUT/install.sh" || true)"
		mkdir -p "$T/windows-path"
		cat >"$T/windows-path/uname" <<'EOF'
#!/bin/sh
case "$1" in
-s) echo MINGW64_NT ;;
-m) echo x86_64 ;;
esac
EOF
		chmod +x "$T/windows-path/uname"
		expect_fail "the Unix installer still refuses native Windows" env PATH="$T/windows-path:$PATH" ALTER_ZERO_INSTALL_DIR="$T/home/bin-win" sh "$CHECKOUT/install.sh"
		expect_contains "…pointing to the PowerShell installer" "$OUT" "docs/guides/installation.md#install-on-windows"
		if command -v python3 >/dev/null 2>&1; then
			base="http://127.0.0.1:$(serve_release "$T/dist" v0.4.2)"
			expect_ok "install.sh installs the latest release from the stand-in server" env LC_ALL=C.UTF-8 ALTER_ZERO_INSTALL_BASE_URL="$base" ALTER_ZERO_INSTALL_DIR="$T/home/bin" sh "$CHECKOUT/install.sh"
			# Piped, it tells the install as a plain transcript, one past-tense
			# line a step (docs/distribution/installer-hatching.md).
			expect_contains "…saying what machine it is on" "$OUT" "● Detected "
			expect_contains "…reading the tag off the /releases/latest redirect" "$OUT" "● Resolved v0.4.2 · latest"
			expect_contains "…naming the archive it downloads" "$OUT" "● Downloading alter-zero-v0.4.2-$host.tar.gz…"
			expect_contains "…and when it has" "$OUT" "● Downloaded "
			expect_contains "…verifying the checksum" "$OUT" "● Verified sha256 "
			expect_contains "…against the published value" "$OUT" "matches the published value"
			expect_contains "…and reporting the install" "$OUT" "● Installed $T/home/bin/alter-zero · alter-zero 0.4.2"
			expect_lacks "…in lines, not the old step rows" "$OUT" "Platform"
			expect_contains "…with the PATH hint for a directory not on it" "$OUT" "is not on your PATH"
			expect_lacks "…and no colour codes when piped" "$OUT" "$(printf '\033')"
			if [ -x "$T/home/bin/alter-zero" ]; then pass "…the binary is executable"; else flunk "no executable at $T/home/bin/alter-zero"; fi
			expect_eq "…and runs" "alter-zero 0.4.2" "$("$T/home/bin/alter-zero" --version 2>&1)"
			# A minimal Debian server ships wget and no curl. The tag must still
			# come off the redirect: GitHub's API is rate-limited per address and
			# knows nothing of ALTER_ZERO_INSTALL_BASE_URL, so a fork — or this
			# stand-in — would be answered with the real repository's newest tag.
			# A PATH of links to everything the installer runs, minus curl.
			mkdir -p "$T/nocurl"
			for tool in sh uname ldd wget tar gzip sha256sum shasum openssl awk sed mktemp rm wc tr cut paste head cp chmod mv mkdir basename ln readlink date sleep stty; do
				tool_path=$(command -v "$tool" 2>/dev/null) && ln -s "$tool_path" "$T/nocurl/$tool"
			done
			if [ -x "$T/nocurl/wget" ]; then
				expect_ok "install.sh resolves and downloads with wget where there is no curl" env PATH="$T/nocurl" LC_ALL=C.UTF-8 ALTER_ZERO_INSTALL_BASE_URL="$base" ALTER_ZERO_INSTALL_DIR="$T/home/bin-wget" sh "$CHECKOUT/install.sh"
				expect_contains "…reading the tag off the same redirect" "$OUT" "● Resolved v0.4.2 · latest"
				expect_contains "…verifying the checksum" "$OUT" "matches the published value"
				expect_eq "…and installing a binary that runs" "alter-zero 0.4.2" "$("$T/home/bin-wget/alter-zero" --version 2>&1)"
			else
				warn "no wget — skipping the curl-less install.sh case"
			fi
			stop_release
			mkdir -p "$T/dist-published"
			cp "$T/dist"/*.tar.gz "$T/dist"/*.tar.gz.sha256 "$windows_dist"/*.zip "$windows_dist"/*.zip.sha256 "$T/dist-published/"
			write_sha256sums "$T/dist-published" >/dev/null
			rm -f "$T/dist-published"/*.sha256
			base="http://127.0.0.1:$(serve_release "$T/dist-published" v0.4.2)"
			expect_ok "install.sh verifies against SHA256SUMS, with no per-asset file published" env ALTER_ZERO_INSTALL_BASE_URL="$base" ALTER_ZERO_INSTALL_DIR="$T/home/bin-pub" sh "$CHECKOUT/install.sh"
			expect_contains "…reporting the match" "$OUT" "matches the published value"
			if [ -x "$T/home/bin-pub/alter-zero" ]; then pass "…and installing the binary"; else flunk "no executable at $T/home/bin-pub/alter-zero"; fi
			stop_release
			base="http://127.0.0.1:$(serve_release "$T/dist" v0.4.2)"
			expect_ok "install.sh takes --version and --dir" env LC_ALL=C.UTF-8 ALTER_ZERO_INSTALL_BASE_URL="$base" sh "$CHECKOUT/install.sh" --version 0.4.2 --dir "$T/home/bin2"
			expect_contains "…as a pinned release" "$OUT" "● Resolved v0.4.2 · pinned"
			expect_ok "…installing over itself again" env ALTER_ZERO_INSTALL_BASE_URL="$base" ALTER_ZERO_INSTALL_DIR="$T/home/bin2" sh "$CHECKOUT/install.sh"
			expect_fail "install.sh refuses a release with no asset for the machine" env ALTER_ZERO_INSTALL_BASE_URL="$base" ALTER_ZERO_VERSION=v9.9.9 ALTER_ZERO_INSTALL_DIR="$T/home/bin3" sh "$CHECKOUT/install.sh"
			expect_contains "…saying so" "$OUT" "no release asset"
			if [ ! -e "$T/home/bin3/alter-zero" ]; then pass "…and installing nothing"; else flunk "…but left a binary behind"; fi
			# A mirror's credentials are for the request, never the screen.
			expect_fail "install.sh with credentials in the mirror's address" env ALTER_ZERO_INSTALL_BASE_URL="http://mirror:s3cret@${base#http://}" ALTER_ZERO_VERSION=v9.9.9 ALTER_ZERO_INSTALL_DIR="$T/home/bin3" sh "$CHECKOUT/install.sh"
			expect_contains "…names where it looked" "$OUT" "Looked for $base/releases/download/v9.9.9/"
			expect_lacks "…without them" "$OUT" "s3cret"
			# However the address spells them: curl takes one to three slashes
			# after the scheme, none, or no scheme at all.
			for spelling in 'three slashes' 'one slash' 'no slashes' 'no scheme'; do
				case "$spelling" in
				'three slashes') mirror="http:///mirror:s3cret@${base#http://}" ;;
				'one slash') mirror="http:/mirror:s3cret@${base#http://}" ;;
				'no slashes') mirror="http:mirror:s3cret@${base#http://}" ;;
				'no scheme') mirror="mirror:s3cret@${base#http://}" ;;
				esac
				expect_fail "…spelled with $spelling" env ALTER_ZERO_INSTALL_BASE_URL="$mirror" ALTER_ZERO_VERSION=v9.9.9 ALTER_ZERO_INSTALL_DIR="$T/home/bin3" sh "$CHECKOUT/install.sh"
				expect_contains "…which curl still reaches" "$OUT" "no release asset"
				expect_lacks "…keeping them off the screen" "$OUT" "s3cret"
			done
			# An address curl refuses can carry them where no reading of it
			# places them: a leading space, a raw / in the password. Whatever
			# comes before an @ it doesn't place stays off the screen too.
			for spelling in 'a leading space' 'a raw slash in the password'; do
				case "$spelling" in
				'a leading space') mirror=" http://mirror:s3cret@${base#http://}" ;;
				'a raw slash in the password') mirror="http://mirror:s3cr/et@${base#http://}" ;;
				esac
				expect_fail "…or with $spelling" env ALTER_ZERO_INSTALL_BASE_URL="$mirror" ALTER_ZERO_INSTALL_DIR="$T/home/bin3" sh "$CHECKOUT/install.sh"
				expect_contains "…which curl refuses" "$OUT" "curl: (3)"
				expect_contains "…still naming the host it asked" "$OUT" "@${base#http://}/releases/latest"
				expect_lacks "…and nothing before it" "$OUT" "s3cr"
			done
			# A transfer that fails for want of a connection says so in curl's
			# words, and doesn't blame the release.
			expect_fail "install.sh where the download can't connect" env ALTER_ZERO_INSTALL_BASE_URL=http://127.0.0.1:1 ALTER_ZERO_VERSION=v0.4.2 ALTER_ZERO_INSTALL_DIR="$T/home/bin3" sh "$CHECKOUT/install.sh"
			expect_contains "…naming what it could not download" "$OUT" "could not download alter-zero-v0.4.2-$host.tar.gz"
			expect_contains "…in curl's words" "$OUT" "curl: (7)"
			expect_lacks "…not that the release has no asset" "$OUT" "no release asset"
			expect_fail "install.sh where the latest release can't be looked up" env ALTER_ZERO_INSTALL_BASE_URL=http://127.0.0.1:1 ALTER_ZERO_INSTALL_DIR="$T/home/bin3" sh "$CHECKOUT/install.sh"
			expect_contains "…saying so" "$OUT" "could not reach http://127.0.0.1:1/releases/latest"
			expect_contains "…in curl's words" "$OUT" "curl: (7)"
			# `az` beside `alter-zero` (docs/distribution/command-name.md).
			# The cases run on a PATH of links to the installer's tools alone:
			# a CI runner has the Azure CLI's own `az` on its PATH, which the
			# installer must leave alone (the second case).
			mkdir -p "$T/tools"
			for tool in sh uname ldd curl wget tar gzip sha256sum shasum openssl awk sed mktemp rm wc tr cut paste head cp chmod mv mkdir basename ln readlink date sleep stty; do
				tool_path=$(command -v "$tool" 2>/dev/null) && ln -s "$tool_path" "$T/tools/$tool"
			done
			starts_az="$(printf 'Start it with\n\n      az\n')"
			starts_full="$(printf 'Start it with\n\n      alter-zero\n')"
			expect_ok "install.sh adds az beside alter-zero where nothing else answers to az" env PATH="$T/tools" LC_ALL=C.UTF-8 ALTER_ZERO_INSTALL_BASE_URL="$base" ALTER_ZERO_INSTALL_DIR="$T/home/bin-az" sh "$CHECKOUT/install.sh"
			expect_eq "…as a link to the alter-zero beside it" "alter-zero" "$(readlink "$T/home/bin-az/az")"
			expect_eq "…that runs the binary" "alter-zero 0.4.2" "$("$T/home/bin-az/az" --version 2>&1)"
			expect_contains "…reporting the link" "$OUT" "● Linked $T/home/bin-az/az → alter-zero"
			expect_contains "…starting it as az" "$OUT" "$starts_az"
			expect_contains "…and removing both to uninstall" "$OUT" "rm $T/home/bin-az/alter-zero $T/home/bin-az/az"
			expect_ok "…keeping the link on a reinstall" env PATH="$T/tools" LC_ALL=C ALTER_ZERO_INSTALL_BASE_URL="$base" ALTER_ZERO_INSTALL_DIR="$T/home/bin-az" sh "$CHECKOUT/install.sh"
			expect_eq "…still a link to alter-zero" "alter-zero" "$(readlink "$T/home/bin-az/az")"
			expect_contains "…still starting it as az" "$OUT" "$starts_az"
			expect_contains "…reported in ASCII outside a UTF-8 locale" "$OUT" "* Linked $T/home/bin-az/az -> alter-zero"
			expect_contains "…as every line is" "$OUT" "* Resolved v0.4.2 - latest"
			expect_eq "…with not one byte outside ASCII" 0 "$(printf '%s' "$OUT" | LC_ALL=C tr -d '\000-\177' | wc -c | tr -d ' ')"
			mkdir -p "$T/azure"
			printf '#!/bin/sh\necho azure\n' >"$T/azure/az"
			chmod +x "$T/azure/az"
			expect_ok "install.sh adds no az where another program answers to az" env PATH="$T/tools:$T/azure" ALTER_ZERO_INSTALL_BASE_URL="$base" ALTER_ZERO_INSTALL_DIR="$T/home/bin-azure" sh "$CHECKOUT/install.sh"
			if [ ! -e "$T/home/bin-azure/az" ] && [ ! -L "$T/home/bin-azure/az" ]; then pass "…so none can shadow it"; else flunk "…but added $T/home/bin-azure/az"; fi
			expect_contains "…naming the other az" "$OUT" "$T/azure/az"
			expect_contains "…starting Alter Zero as alter-zero" "$OUT" "$starts_full"
			expect_lacks "…and removing alter-zero alone to uninstall" "$OUT" "$T/home/bin-azure/az"
			mkdir -p "$T/home/bin-taken"
			printf '#!/bin/sh\necho mine\n' >"$T/home/bin-taken/az"
			chmod +x "$T/home/bin-taken/az"
			expect_ok "install.sh never replaces an az in the install directory" env PATH="$T/tools" ALTER_ZERO_INSTALL_BASE_URL="$base" ALTER_ZERO_INSTALL_DIR="$T/home/bin-taken" sh "$CHECKOUT/install.sh"
			expect_eq "…leaving it as it was" "mine" "$("$T/home/bin-taken/az")"
			expect_contains "…naming it" "$OUT" "$T/home/bin-taken/az"
			expect_contains "…and starting Alter Zero as alter-zero" "$OUT" "$starts_full"
			mkdir -p "$T/home/bin-elsewhere"
			ln -s "$T/nowhere/az" "$T/home/bin-elsewhere/az"
			expect_ok "…nor a link of its own, even one that leads nowhere" env PATH="$T/tools" ALTER_ZERO_INSTALL_BASE_URL="$base" ALTER_ZERO_INSTALL_DIR="$T/home/bin-elsewhere" sh "$CHECKOUT/install.sh"
			expect_eq "…which still leads where it did" "$T/nowhere/az" "$(readlink "$T/home/bin-elsewhere/az")"
			mkdir -p "$T/home/bin-dev"
			ln -s "$T/src/target/release/alter-zero" "$T/home/bin-dev/az"
			expect_ok "…nor one to another alter-zero, such as a build of your own" env PATH="$T/tools" ALTER_ZERO_INSTALL_BASE_URL="$base" ALTER_ZERO_INSTALL_DIR="$T/home/bin-dev" sh "$CHECKOUT/install.sh"
			expect_eq "…which still leads to that one" "$T/src/target/release/alter-zero" "$(readlink "$T/home/bin-dev/az")"
			expect_contains "…as az does, so it starts as alter-zero" "$OUT" "$starts_full"
			# A link that leads to an alter-zero that runs: a dangling one is
			# no command at all, and `command -v` would not see it.
			mkdir -p "$T/older" "$T/older-install"
			printf '#!/bin/sh\necho "alter-zero 0.4.1"\n' >"$T/older-install/alter-zero"
			chmod +x "$T/older-install/alter-zero"
			ln -s "$T/older-install/alter-zero" "$T/older/az"
			expect_ok "install.sh adds az where the az on PATH is another install's link to alter-zero" env PATH="$T/tools:$T/older" ALTER_ZERO_INSTALL_BASE_URL="$base" ALTER_ZERO_INSTALL_DIR="$T/home/bin-newer" sh "$CHECKOUT/install.sh"
			expect_eq "…linking it here" "alter-zero" "$(readlink "$T/home/bin-newer/az")"
			expect_lacks "…with nothing to say about the other" "$OUT" "$T/older/az"
			# An az that came after the link, as an Azure CLI installed later
			# would: the link stays, and the installer says which az runs.
			expect_ok "install.sh, on a PATH that finds its link, says nothing of another az" env PATH="$T/home/bin-az:$T/tools" ALTER_ZERO_INSTALL_BASE_URL="$base" ALTER_ZERO_INSTALL_DIR="$T/home/bin-az" sh "$CHECKOUT/install.sh"
			expect_lacks "…none left alone" "$OUT" "left alone"
			expect_lacks "…and none hidden" "$OUT" "hides"
			expect_contains "…starting it as az" "$OUT" "$starts_az"
			expect_ok "install.sh keeps its az that another az now comes before on PATH" env PATH="$T/azure:$T/home/bin-az:$T/tools" ALTER_ZERO_INSTALL_BASE_URL="$base" ALTER_ZERO_INSTALL_DIR="$T/home/bin-az" sh "$CHECKOUT/install.sh"
			expect_eq "…the link still there" "alter-zero" "$(readlink "$T/home/bin-az/az")"
			expect_contains "…naming the az that runs first" "$OUT" "az runs $T/azure/az here: it comes first on your PATH"
			expect_contains "…and starting Alter Zero as alter-zero" "$OUT" "$starts_full"
			expect_ok "install.sh keeps its az that comes before another az on PATH" env PATH="$T/home/bin-az:$T/azure:$T/tools" ALTER_ZERO_INSTALL_BASE_URL="$base" ALTER_ZERO_INSTALL_DIR="$T/home/bin-az" sh "$CHECKOUT/install.sh"
			expect_eq "…the link still there" "alter-zero" "$(readlink "$T/home/bin-az/az")"
			expect_contains "…naming the az it hides, and how to give the name back" "$OUT" "this link hides $T/azure/az, later on your PATH: rm $T/home/bin-az/az to run that az instead"
			expect_contains "…and starting it as az, which runs it here" "$OUT" "$starts_az"
			expect_ok "install.sh --no-az installs alter-zero alone" env PATH="$T/tools" ALTER_ZERO_INSTALL_BASE_URL="$base" ALTER_ZERO_INSTALL_DIR="$T/home/bin-noaz" sh "$CHECKOUT/install.sh" --no-az
			if [ ! -e "$T/home/bin-noaz/az" ] && [ ! -L "$T/home/bin-noaz/az" ]; then pass "…adding no az"; else flunk "…but added $T/home/bin-noaz/az"; fi
			expect_contains "…and starting it as alter-zero" "$OUT" "$starts_full"
			expect_ok "ALTER_ZERO_INSTALL_AZ=0 takes back the az an install added" env PATH="$T/tools" ALTER_ZERO_INSTALL_AZ=0 ALTER_ZERO_INSTALL_BASE_URL="$base" ALTER_ZERO_INSTALL_DIR="$T/home/bin-az" sh "$CHECKOUT/install.sh"
			if [ ! -e "$T/home/bin-az/az" ] && [ ! -L "$T/home/bin-az/az" ]; then pass "…removing the link"; else flunk "…but left $T/home/bin-az/az"; fi
			expect_contains "…and starting it as alter-zero" "$OUT" "$starts_full"
			expect_ok "…but leaves another program's az alone" env PATH="$T/tools" ALTER_ZERO_INSTALL_AZ=0 ALTER_ZERO_INSTALL_BASE_URL="$base" ALTER_ZERO_INSTALL_DIR="$T/home/bin-taken" sh "$CHECKOUT/install.sh"
			expect_eq "…as it was" "mine" "$("$T/home/bin-taken/az")"
			# The variable reads as every ALTER_ZERO_* switch does: off is 0,
			# false, no or off, in any case, with spaces around.
			expect_ok "ALTER_ZERO_INSTALL_AZ=false installs without az, as 0 does" env PATH="$T/tools" ALTER_ZERO_INSTALL_AZ=false ALTER_ZERO_INSTALL_BASE_URL="$base" ALTER_ZERO_INSTALL_DIR="$T/home/bin-off" sh "$CHECKOUT/install.sh"
			if [ ! -e "$T/home/bin-off/az" ] && [ ! -L "$T/home/bin-off/az" ]; then pass "…adding no az"; else flunk "…but added $T/home/bin-off/az"; fi
			expect_ok "…ALTER_ZERO_INSTALL_AZ=1 links it, as by default" env PATH="$T/tools" ALTER_ZERO_INSTALL_AZ=1 ALTER_ZERO_INSTALL_BASE_URL="$base" ALTER_ZERO_INSTALL_DIR="$T/home/bin-off" sh "$CHECKOUT/install.sh"
			expect_eq "…a link to alter-zero" "alter-zero" "$(readlink "$T/home/bin-off/az")"
			expect_ok "…and ALTER_ZERO_INSTALL_AZ=' Off ' takes it back" env PATH="$T/tools" ALTER_ZERO_INSTALL_AZ=" Off " ALTER_ZERO_INSTALL_BASE_URL="$base" ALTER_ZERO_INSTALL_DIR="$T/home/bin-off" sh "$CHECKOUT/install.sh"
			if [ ! -e "$T/home/bin-off/az" ] && [ ! -L "$T/home/bin-off/az" ]; then pass "…removing the link"; else flunk "…but left $T/home/bin-off/az"; fi
			stop_release
			mkdir -p "$T/dist-nosums"
			cp "$T/dist"/*.tar.gz "$T/dist-nosums/"
			base="http://127.0.0.1:$(serve_release "$T/dist-nosums" v0.4.2)"
			expect_fail "install.sh refuses a release that publishes no SHA256SUMS" env ALTER_ZERO_INSTALL_BASE_URL="$base" ALTER_ZERO_INSTALL_DIR="$T/home/bin4" sh "$CHECKOUT/install.sh"
			expect_contains "…saying the checksum file is missing" "$OUT" "the checksum file for this release is missing"
			stop_release
			base="http://127.0.0.1:$(serve_release "$T/dist-badsum" v0.4.2)"
			expect_fail "install.sh refuses a download whose checksum does not match" env ALTER_ZERO_INSTALL_BASE_URL="$base" ALTER_ZERO_INSTALL_DIR="$T/home/bin4" sh "$CHECKOUT/install.sh"
			expect_contains "…naming the mismatch" "$OUT" "checksum mismatch"
			expect_contains "…and that nothing was installed" "$OUT" "Nothing was installed"
			if [ ! -e "$T/home/bin4/alter-zero" ]; then pass "…truly"; else flunk "…but left a binary behind"; fi

			# On a terminal the banner is the progress: the egg rocks as the
			# archive downloads, cracks while the checksum is checked and
			# hatches once the binary is in place, repainted in place
			# (docs/distribution/installer-hatching.md). pty_run.py gives the
			# installer a 100x30 terminal of its own and keeps every byte.
			section "install.sh on a terminal"
			esc="$(printf '\033')"
			expect_eq "…the checksum failure: the egg's own failure, in its rows" 1 "$(on_tty badsum env -u NO_COLOR -u COLORFGBG -u ALTER_ZERO_MASCOT_ANIMATION TERM=xterm-256color COLORTERM=truecolor LC_ALL=C.UTF-8 ALTER_ZERO_INSTALL_BASE_URL="$base" ALTER_ZERO_INSTALL_DIR="$T/home/bin-tty-bad" sh "$CHECKOUT/install.sh")"
			TTY="$(cat "$T/badsum.tty")" TXT="$(tty_text badsum)"
			expect_contains "…the egg cracked" "$TXT" "▝▞▞▞▖"
			expect_contains "…saying what happened and what didn't" "$TXT" "Checksum mismatch — nothing was installed"
			expect_contains "…setting the two sums side by side" "$TXT" "· computed "
			expect_contains "…and why it matters" "$TXT" "The download is corrupt or was tampered with."
			expect_contains "…the cursor shown again" "${TTY##*"${esc}[?25l"}" "${esc}[?25h"
			if [ ! -e "$T/home/bin-tty-bad/alter-zero" ]; then pass "…and nothing installed"; else flunk "…but left a binary behind"; fi
			stop_release
			# An archive that matches its sum and still isn't one fails where
			# tar does, with tar's own words under the settled banner rather
			# than loose under the live one.
			mkdir -p "$T/dist-garbled"
			printf 'not an archive\n' >"$T/dist-garbled/alter-zero-v0.4.2-$host.tar.gz"
			printf '%s  %s\n' "$(sha256_of "$T/dist-garbled/alter-zero-v0.4.2-$host.tar.gz")" "alter-zero-v0.4.2-$host.tar.gz" >"$T/dist-garbled/SHA256SUMS"
			base="http://127.0.0.1:$(serve_release "$T/dist-garbled" v0.4.2)"
			expect_eq "…an archive tar cannot read, in the banner" 1 "$(on_tty garbled env -u NO_COLOR -u COLORFGBG -u ALTER_ZERO_MASCOT_ANIMATION TERM=xterm-256color COLORTERM=truecolor LC_ALL=C.UTF-8 ALTER_ZERO_INSTALL_BASE_URL="$base" ALTER_ZERO_INSTALL_DIR="$T/home/bin-tty-bad" sh "$CHECKOUT/install.sh")"
			TXT="$(tty_text garbled)"
			expect_contains "…naming it" "$TXT" "Could not extract alter-zero-v0.4.2-$host.tar.gz"
			garbled="${TXT#*"Could not extract alter-zero-v0.4.2-$host.tar.gz"}"
			garbled="${garbled#*"Nothing was installed."}"
			if [[ $garbled =~ (gzip|tar):\  ]]; then pass "…with tar's reason under it"; else flunk "…but not tar's reason under it"; fi
			stop_release
			# A mirror that takes the connection and never answers holds the
			# banner on the lookup, beside where it asked, until curl gives up.
			held="$(RELEASE_SERVER_HOLD=1 serve_release "$T/dist" v0.4.2)"
			expect_eq "install.sh on a terminal, from a mirror that never answers" 1 "$(on_tty held env -u NO_COLOR -u COLORFGBG -u ALTER_ZERO_MASCOT_ANIMATION TERM=xterm-256color COLORTERM=truecolor LC_ALL=C.UTF-8 ALTER_ZERO_INSTALL_BASE_URL="http://mirror:s3cret@127.0.0.1:$held" ALTER_ZERO_INSTALL_DIR="$T/home/bin-held" sh "$CHECKOUT/install.sh")"
			TTY="$(cat "$T/held.tty")" TXT="$(tty_text held)"
			expect_contains "…waiting on the lookup in the banner" "$TXT" "Resolving the latest release"
			expect_contains "…beside where it asked" "$TXT" "127.0.0.1:$held"
			expect_lacks "…without the credentials in its address" "$TTY" "s3cret"
			expect_contains "…and failing in curl's words" "$TXT" "curl: (52)"
			expect_eq "…and from one given three slashes after its scheme, as curl takes it" 1 "$(on_tty held3 env -u NO_COLOR -u COLORFGBG -u ALTER_ZERO_MASCOT_ANIMATION TERM=xterm-256color COLORTERM=truecolor LC_ALL=C.UTF-8 ALTER_ZERO_INSTALL_BASE_URL="http:///mirror:s3cret@127.0.0.1:$held" ALTER_ZERO_INSTALL_DIR="$T/home/bin-held" sh "$CHECKOUT/install.sh")"
			expect_contains "…waiting on the lookup" "$(tty_text held3)" "Resolving the latest release"
			expect_lacks "…without the credentials" "$(cat "$T/held3.tty")" "s3cret"
			expect_eq "…and from one curl refuses, given a leading space" 1 "$(on_tty spaced env -u NO_COLOR -u COLORFGBG -u ALTER_ZERO_MASCOT_ANIMATION TERM=xterm-256color COLORTERM=truecolor LC_ALL=C.UTF-8 ALTER_ZERO_INSTALL_BASE_URL=" http://mirror:s3cret@127.0.0.1:$held" ALTER_ZERO_INSTALL_DIR="$T/home/bin-held" sh "$CHECKOUT/install.sh")"
			expect_contains "…failing in curl's words" "$(tty_text spaced)" "curl: (3)"
			expect_lacks "…without the credentials in any frame" "$(cat "$T/spaced.tty")" "s3cret"
			# The rows stop a column short of the edge whatever they are given,
			# here a path too long for its row: a row that wrapped would move
			# every repaint after it.
			python3 "$STEPS/pty_run.py" 60 30 "$T/held-narrow.tty" env -u NO_COLOR -u COLORFGBG -u ALTER_ZERO_MASCOT_ANIMATION TERM=xterm-256color COLORTERM=truecolor LC_ALL=C.UTF-8 ALTER_ZERO_INSTALL_BASE_URL="http://127.0.0.1:$held/a-mirror-folder-whose-name-is-longer-than-the-row" ALTER_ZERO_INSTALL_DIR="$T/home/bin-held" sh "$CHECKOUT/install.sh" >/dev/null 2>&1
			expect_contains "…on a 60-column terminal" "$(tty_text held-narrow)" "Resolving the latest release"
			expect_eq "…keeps a path too long for its row inside it" "" "$(wide_rows held-narrow 59)"
			# An address hidden up to an @ is cut on that row by the ellipsis
			# hiding it, whole: dash cuts by the byte, and a cut inside the …
			# paints a byte of it alone. 43 more is one byte past the row.
			unplaced="$(printf 'x%.0s' {1..43})"
			python3 "$STEPS/pty_run.py" 60 30 "$T/held-cut.tty" env -u NO_COLOR -u COLORFGBG -u ALTER_ZERO_MASCOT_ANIMATION TERM=xterm-256color COLORTERM=truecolor LC_ALL=C.UTF-8 ALTER_ZERO_INSTALL_BASE_URL="http://127.0.0.1:$held/x@$unplaced" ALTER_ZERO_INSTALL_DIR="$T/home/bin-held" sh "$CHECKOUT/install.sh" >/dev/null 2>&1
			expect_contains "…and shows one hidden up to an @ from its ellipsis" "$(cat "$T/held-cut.tty")" "…@$unplaced${esc}["
			if python3 -c 'import sys; open(sys.argv[1], "rb").read().decode("utf-8")' "$T/held-cut.tty" 2>/dev/null; then pass "…cut between characters, never inside one"; else flunk "…but painted a byte of a character alone"; fi
			stop_release
			base="http://127.0.0.1:$(serve_release "$T/dist" v0.4.2)"
			expect_eq "install.sh on a terminal installs" 0 "$(on_tty live env -u NO_COLOR -u COLORFGBG -u ALTER_ZERO_MASCOT_ANIMATION TERM=xterm-256color COLORTERM=truecolor LC_ALL=C.UTF-8 ALTER_ZERO_INSTALL_BASE_URL="$base" ALTER_ZERO_INSTALL_DIR="$T/home/bin-tty" sh "$CHECKOUT/install.sh" --no-az)"
			TTY="$(cat "$T/live.tty")" TXT="$(tty_text live)"
			expect_contains "…hiding the cursor while the banner is live" "$TTY" "${esc}[?25l"
			expect_contains "…and showing it again after" "${TTY##*"${esc}[?25l"}" "${esc}[?25h"
			expect_contains "…repainting in place" "$TTY" "${esc}[3A"
			expect_contains "…drawing the egg" "$TXT" "▟█▙"
			expect_contains "…that bursts" "$TXT" "✶▙▙▙▄▟▟▟✶"
			expect_contains "…into the crest at rest" "$TXT" "▙▄▙▄▟▄▟"
			expect_contains "…saying so" "$TXT" "Hatched in "
			expect_contains "…verified" "$TXT" "sha256 verified"
			expect_contains "…in the banner gradient, in truecolor" "$TTY" "${esc}[38;2;"
			expect_lacks "…with no curl bar" "$TXT" "100.0%"
			expect_lacks "…and no plain transcript" "$TXT" "● Detected"
			expect_contains "…then what to do next" "$TXT" "is ready. Start it with"
			expect_eq "…and the binary runs" "alter-zero 0.4.2" "$("$T/home/bin-tty/alter-zero" --version 2>&1)"
			python3 "$STEPS/pty_run.py" 60 30 "$T/longtag.tty" env -u NO_COLOR -u COLORFGBG -u ALTER_ZERO_MASCOT_ANIMATION TERM=xterm-256color COLORTERM=truecolor LC_ALL=C.UTF-8 ALTER_ZERO_VERSION=v0.4.2-nightly.20261212.0123456789abcdef ALTER_ZERO_INSTALL_BASE_URL="$base" ALTER_ZERO_INSTALL_DIR="$T/home/bin-longtag" sh "$CHECKOUT/install.sh" >/dev/null 2>&1
			expect_contains "install.sh on a 60-column terminal with a long pinned tag" "$(tty_text longtag)" "no release asset"
			expect_eq "…keeps the tag inside the title's row" "" "$(wide_rows longtag 59)"
			expect_eq "install.sh under NO_COLOR keeps the motion" 0 "$(on_tty nocolor env -u COLORFGBG -u ALTER_ZERO_MASCOT_ANIMATION NO_COLOR=1 TERM=xterm-256color COLORTERM=truecolor LC_ALL=C.UTF-8 ALTER_ZERO_INSTALL_BASE_URL="$base" ALTER_ZERO_INSTALL_DIR="$T/home/bin-tty" sh "$CHECKOUT/install.sh" --no-az)"
			TTY="$(cat "$T/nocolor.tty")" TXT="$(tty_text nocolor)"
			expect_contains "…live" "$TTY" "${esc}[?25l"
			if [[ $TTY =~ ${esc}\[[0-9\;]*m ]]; then flunk "…but drew in colour: ${BASH_REMATCH[0]}"; else pass "…and draws no colour"; fi
			expect_contains "…hatching all the same" "$TXT" "Hatched in "
			expect_eq "install.sh in the C locale on a terminal" 0 "$(on_tty ascii env -u NO_COLOR -u COLORFGBG -u ALTER_ZERO_MASCOT_ANIMATION TERM=xterm-256color LC_ALL=C ALTER_ZERO_INSTALL_BASE_URL="$base" ALTER_ZERO_INSTALL_DIR="$T/home/bin-tty" sh "$CHECKOUT/install.sh" --no-az)"
			TTY="$(cat "$T/ascii.tty")" TXT="$(tty_text ascii)"
			expect_contains "…is live" "$TTY" "${esc}[?25l"
			expect_eq "…with not one byte outside ASCII" 0 "$(printf '%s' "$TTY" | LC_ALL=C tr -d '\000-\177' | wc -c | tr -d ' ')"
			expect_contains "…and says it hatched" "$TXT" "+ Hatched in "
			expect_eq "install.sh with ALTER_ZERO_MASCOT_ANIMATION=0" 0 "$(on_tty still env -u NO_COLOR -u COLORFGBG TERM=xterm-256color COLORTERM=truecolor LC_ALL=C.UTF-8 ALTER_ZERO_MASCOT_ANIMATION=0 ALTER_ZERO_INSTALL_BASE_URL="$base" ALTER_ZERO_INSTALL_DIR="$T/home/bin-tty" sh "$CHECKOUT/install.sh" --no-az)"
			TXT="$(tty_text still)"
			expect_lacks "…plays no burst" "$TXT" "✶"
			expect_lacks "…nor rolls the egg in" "$TXT" "█▖"
			expect_contains "…and ends on the crest at rest" "$TXT" "▙▄▙▄▟▄▟"
			expect_eq "install.sh under TERM=dumb" 0 "$(on_tty dumb env -u NO_COLOR -u COLORFGBG -u ALTER_ZERO_MASCOT_ANIMATION TERM=dumb LC_ALL=C.UTF-8 ALTER_ZERO_INSTALL_BASE_URL="$base" ALTER_ZERO_INSTALL_DIR="$T/home/bin-tty" sh "$CHECKOUT/install.sh" --no-az)"
			TTY="$(cat "$T/dumb.tty")"
			expect_lacks "…sends no escape codes" "$TTY" "$esc"
			expect_contains "…telling it as the plain transcript" "$TTY" "● Detected "
			expect_eq "install.sh on a 50-column terminal" 0 "$(python3 "$STEPS/pty_run.py" 50 30 "$T/narrow.tty" env -u NO_COLOR -u COLORFGBG -u ALTER_ZERO_MASCOT_ANIMATION TERM=xterm-256color LC_ALL=C.UTF-8 ALTER_ZERO_INSTALL_BASE_URL="$base" ALTER_ZERO_INSTALL_DIR="$T/home/bin-tty" sh "$CHECKOUT/install.sh" --no-az >/dev/null 2>&1; echo "$?")"
			TTY="$(cat "$T/narrow.tty")" TXT="$(tty_text narrow)"
			expect_lacks "…too narrow for the banner's rows, does not repaint" "$TTY" "${esc}[?25l"
			expect_contains "…but tells the plain transcript" "$TXT" "● Detected "
			expect_contains "…in colour" "$TTY" "${esc}[32m"
			# Under `curl | sh` the script's standard input is the pipe it came
			# down, so the terminal is measured on its standard output.
			# shellcheck disable=SC2016 # $0 is the inner sh's: the script
			expect_eq "install.sh piped to sh on a terminal, as curl | sh runs it" 0 "$(on_tty piped env -u NO_COLOR -u COLORFGBG -u ALTER_ZERO_MASCOT_ANIMATION TERM=xterm-256color COLORTERM=truecolor LC_ALL=C.UTF-8 ALTER_ZERO_INSTALL_BASE_URL="$base" ALTER_ZERO_INSTALL_DIR="$T/home/bin-tty" sh -c 'cat "$0" | sh -s -- --no-az' "$CHECKOUT/install.sh")"
			TTY="$(cat "$T/piped.tty")" TXT="$(tty_text piped)"
			expect_contains "…measures the terminal and is live" "$TTY" "${esc}[?25l"
			expect_contains "…hatching" "$TXT" "Hatched in "
			# A terminal stty can't measure gets the plain transcript: tput,
			# which reads no terminal from the pipe, answers its terminfo's 80
			# columns whatever the width, and rows that wrap can't be repainted.
			mkdir -p "$T/stty-fails"
			printf '#!/bin/sh\nexit 1\n' >"$T/stty-fails/stty"
			chmod +x "$T/stty-fails/stty"
			# shellcheck disable=SC2016 # $0 is the inner sh's: the script
			expect_eq "install.sh on a terminal stty can't measure" 0 "$(on_tty unmeasured env -u NO_COLOR -u COLORFGBG -u ALTER_ZERO_MASCOT_ANIMATION PATH="$T/stty-fails:$PATH" TERM=xterm-256color COLORTERM=truecolor LC_ALL=C.UTF-8 ALTER_ZERO_INSTALL_BASE_URL="$base" ALTER_ZERO_INSTALL_DIR="$T/home/bin-tty" sh -c 'cat "$0" | sh -s -- --no-az' "$CHECKOUT/install.sh")"
			TTY="$(cat "$T/unmeasured.tty")" TXT="$(tty_text unmeasured)"
			expect_lacks "…does not repaint" "$TTY" "${esc}[?25l"
			expect_contains "…but tells the plain transcript" "$TXT" "● Detected "
			stop_release
			# A slow archive, paused halfway: the frames between. Someone presses
			# Enter twice and types a word once the gauge is up: the terminal
			# would echo them where the cursor waits under the banner, and an
			# Enter moved it a row down, so every frame after landed a row low
			# and left a copy of the title row above. Each run below then reports
			# the terminal it leaves behind: `stty -a` after the marker, from a
			# wrapper that outlives the signals sent to the installer.
			# shellcheck disable=SC2016 # $0 is the inner sh's: the script
			after='trap : INT QUIT; sh "$0" --no-az; st=$?; echo "[terminal after]"; stty -a; exit "$st"'
			base="http://127.0.0.1:$(RELEASE_SERVER_RATE=1000 RELEASE_SERVER_STALL=3 serve_release "$T/dist" v0.4.2)"
			expect_eq "install.sh on a terminal over a slow link" 0 "$(on_tty_typing slow ▱ "$(printf '\r\rhello')" env -u NO_COLOR -u COLORFGBG -u ALTER_ZERO_MASCOT_ANIMATION TERM=xterm-256color COLORTERM=truecolor LC_ALL=C.UTF-8 ALTER_ZERO_INSTALL_BASE_URL="$base" ALTER_ZERO_INSTALL_DIR="$T/home/bin-tty" sh -c "$after" "$CHECKOUT/install.sh")"
			TXT="$(tty_text slow)"
			expect_lacks "…keeping keys typed meanwhile off the banner" "${TXT%%"[terminal after]"*}" "hello"
			if [[ ${TXT#*"[terminal after]"} =~ (^|[[:space:]])echo([[:space:]]|$) ]]; then pass "…and echoing them again once it settles"; else flunk "…but left echo off"; fi
			expect_contains "…hatching as it downloads" "$TXT" "Hatching…"
			expect_contains "…a gauge filling" "$TXT" "▰"
			expect_contains "…from empty" "$TXT" "▱"
			# At the stall, halfway, half the archive is on disk: curl holds
			# what it writes in a buffer unless run with -N, and the count read
			# 0 throughout, the stall included.
			if [[ $TXT =~ [1-9][0-9]*\ of\ [0-9]+\ KB\ ·\ stalled\ for ]]; then pass "…counting what came before the stall against the total"; else flunk "…but counted nothing before the stall"; fi
			expect_contains "…naming the stall" "$TXT" "stalled for "
			expect_contains "…and hatching at the end" "$TXT" "Hatched in "
			# Ctrl+C and Ctrl+\ while it downloads settle the banner on what was
			# done and put the terminal back as they found it.
			for name in cancel quit; do
				case "$name" in
				cancel) label='Ctrl+C' key="$(printf '\003')" status=130 ;;
				quit) label="Ctrl+\\" key="$(printf '\034')" status=131 ;;
				esac
				expect_eq "$label on a terminal while it downloads" "$status" "$(on_tty_typing "$name" ▱ "$key" env -u NO_COLOR -u COLORFGBG -u ALTER_ZERO_MASCOT_ANIMATION TERM=xterm-256color COLORTERM=truecolor LC_ALL=C.UTF-8 ALTER_ZERO_INSTALL_BASE_URL="$base" ALTER_ZERO_INSTALL_DIR="$T/home/bin-$name" sh -c "$after" "$CHECKOUT/install.sh")"
				TTY="$(cat "$T/$name.tty")" TXT="$(tty_text "$name")"
				expect_contains "…settling the banner" "$TXT" "Cancelled — nothing was installed"
				expect_lacks "…with no echo of the key in it" "${TXT%%"[terminal after]"*}" "^"
				# The key also ends whatever the shell was running, and dash,
				# bash and busybox each report some such ends on standard
				# error (`Quit`): a row the banner doesn't count, which would
				# leave a copy of the banner a row above where it settles.
				expect_lacks "…nor the shell's report of the step it cut short" "${TXT%%"[terminal after]"*}" "Quit"
				expect_contains "…the cursor shown again" "${TTY##*"${esc}[?25l"}" "${esc}[?25h"
				if [[ ${TXT#*"[terminal after]"} =~ (^|[[:space:]])echo([[:space:]]|$) ]]; then pass "…echo on again"; else flunk "…but left echo off"; fi
				if [ ! -e "$T/home/bin-$name/alter-zero" ]; then pass "…and nothing installed"; else flunk "…but installed $T/home/bin-$name/alter-zero"; fi
			done
			# Echo comes back only to a terminal still as the banner left it.
			# Ctrl+C during `alter-zero update` ends the parent at once, and its
			# shell takes the terminal back, its own settings and all, while the
			# installer is still settling; putting the settings from before the
			# banner over them would break the line being typed at the prompt.
			# Here a stand-in turns canonical input off once echo is off.
			cat >"$T/retake.sh" <<'EOF'
i=0
until stty -a | grep -qE '(^|[[:space:]])-echo([[:space:]]|$)'; do
	i=$((i + 1))
	if [ "$i" -gt 400 ]; then exit 1; fi
	sleep 0.05
done
stty -icanon
EOF
			# shellcheck disable=SC2016 # $0 and $1 are the inner sh's
			expect_eq "install.sh on a terminal another program changes meanwhile" 0 "$(on_tty retaken env -u NO_COLOR -u COLORFGBG -u ALTER_ZERO_MASCOT_ANIMATION TERM=xterm-256color COLORTERM=truecolor LC_ALL=C.UTF-8 ALTER_ZERO_INSTALL_BASE_URL="$base" ALTER_ZERO_INSTALL_DIR="$T/home/bin-tty" sh -c 'sh "$1" </dev/tty & sh "$0" --no-az; st=$?; wait; echo "[terminal after]"; stty -a; exit "$st"' "$CHECKOUT/install.sh" "$T/retake.sh")"
			TXT="$(tty_text retaken)"
			expect_contains "…hatching" "$TXT" "Hatched in "
			if [[ ${TXT#*"[terminal after]"} =~ (^|[[:space:]])-icanon([[:space:]]|$) ]]; then pass "…and leaving the terminal as that program set it"; else flunk "…but put the settings from before the banner over it"; fi
			stop_release

			section "download"
			base="http://127.0.0.1:$(serve_release "$T/dist-published" v0.4.2)"
			expect_ok "download fetches a mixed release and verifies it" bash "$STEPS/download.sh" 0.4.2 "$T/dl" --from "$base"
			expect_contains "…verifying what it fetched" "$OUT" "verified 3 asset(s) for alter-zero 0.4.2"
			for asset in "$archive" "$windows_archive" "$arm64_archive"; do
				downloaded="$T/dl/$(basename "$asset")"
				expect_eq "$(basename "$asset"): downloaded byte for byte" "$(sha256_of "$asset")" "$(sha256_of "$downloaded")"
				expect_eq "…and its .sha256 is the one build wrote" "$(cat "$asset.sha256")" "$(cat "$downloaded.sha256")"
			done
			expect_ok "…a dist publish and npm take as built" bash "$STEPS/verify.sh" "$T/dl"
			expect_fail "download refuses a directory that is not empty" bash "$STEPS/download.sh" 0.4.2 "$T/dl" --from "$base"
			expect_contains "…saying so" "$OUT" "not empty"
			expect_fail "download refuses a version that is not published" bash "$STEPS/download.sh" 0.4.3 "$T/dl-unpublished" --from "$base"
			expect_contains "…naming the tag" "$OUT" "is v0.4.3 published?"
			if [ ! -e "$T/dl-unpublished" ]; then pass "…creating no directory"; else flunk "…but created $T/dl-unpublished"; fi
			expect_fail "download refuses a version that is not semver" bash "$STEPS/download.sh" 0.4 "$T/dl-bad-version" --from "$base"
			# A PATH with every tool there is but curl, as on a minimal server.
			mkdir -p "$T/no-curl-bin"
			(
				IFS=:
				for dir in $PATH; do
					[ -d "$dir" ] && ln -s "$dir"/* "$T/no-curl-bin/" 2>/dev/null
				done
			)
			rm -f "$T/no-curl-bin/curl"
			if [ -e "$T/no-curl-bin/wget" ]; then
				expect_ok "download fetches with wget where there is no curl" env PATH="$T/no-curl-bin" "$BASH" "$STEPS/download.sh" 0.4.2 "$T/dl-wget" --from "$base"
				expect_eq "…the same files" "$(cd "$T/dl" && sha256_of SHA256SUMS)" "$(cd "$T/dl-wget" && sha256_of SHA256SUMS)"
			else
				warn "no wget — skipping download's curl-less case"
			fi
			stop_release
			base="http://127.0.0.1:$(serve_release "$T/dist-badsum" v0.4.2)"
			expect_fail "download refuses a release whose archive does not match its SHA256SUMS" bash "$STEPS/download.sh" 0.4.2 "$T/dl-badsum" --from "$base"
			expect_contains "…as verify does" "$OUT" "does not match"
			stop_release
			mkdir -p "$T/dist-evil"
			printf '%s  ../evil.tar.gz\n' "$(sha256_of "$archive")" >"$T/dist-evil/SHA256SUMS"
			base="http://127.0.0.1:$(serve_release "$T/dist-evil" v0.4.2)"
			expect_fail "download refuses a SHA256SUMS naming a path rather than an asset" bash "$STEPS/download.sh" 0.4.2 "$T/dl-evil/inner" --from "$base"
			expect_contains "…naming it" "$OUT" "../evil.tar.gz"
			if [ ! -e "$T/dl-evil" ]; then pass "…writing nothing at all"; else flunk "…but wrote into $T/dl-evil"; fi
			stop_release
			mkdir -p "$T/dist-empty-sums" && : >"$T/dist-empty-sums/SHA256SUMS"
			base="http://127.0.0.1:$(serve_release "$T/dist-empty-sums" v0.4.2)"
			expect_fail "download refuses a SHA256SUMS that lists nothing" bash "$STEPS/download.sh" 0.4.2 "$T/dl-empty" --from "$base"
			expect_contains "…saying so" "$OUT" "lists no assets"
			stop_release

			expect_ok "install.sh --help prints the usage" sh "$CHECKOUT/install.sh" --help
			expect_contains "…naming the one-liner" "$OUT" "curl -fsSL"
			expect_contains "…and the way to install without az" "$OUT" "--no-az"
			# Piped, as the one-liner runs it, $0 is not a file to read the
			# usage from, and the installer prints its one-line form.
			expect_ok "install.sh --help through a pipe prints the one-line usage" sh -s -- --help <"$CHECKOUT/install.sh"
			expect_contains "…naming the one-liner" "$OUT" "usage: curl -fsSL"
			expect_contains "…and the way to install without az" "$OUT" "--no-az"
			expect_fail "install.sh refuses an unknown option" sh "$CHECKOUT/install.sh" --bogus
			expect_contains "…naming it" "$OUT" "unknown option: --bogus"
			expect_contains "…saying where to look" "$OUT" "Try --help."
			expect_contains "…and that nothing changed" "$OUT" "Nothing was installed."
			sh "$CHECKOUT/install.sh" --bogus >/dev/null 2>&1
			expect_eq "…with the installer's own exit status" 1 "$?"
			expect_fail "install.sh refuses --dir with nothing after it" sh "$CHECKOUT/install.sh" --dir
			expect_contains "…saying what it needs" "$OUT" "--dir needs a directory"
			expect_ok "release_server.py parses" python3 -c 'import ast, sys; ast.parse(open(sys.argv[1]).read(), sys.argv[1])' "$STEPS/release_server.py"
			expect_ok "pty_run.py parses" python3 -c 'import ast, sys; ast.parse(open(sys.argv[1]).read(), sys.argv[1])' "$STEPS/pty_run.py"
			# A command can close its side of the terminal and go on running:
			# the deadline still stops it.
			expect_eq "pty_run.py stops a command that closed its terminal, at the deadline" 124 "$(python3 "$STEPS/pty_run.py" --limit 1 100 30 "$T/closed.tty" sh -c 'exec </dev/null >/dev/null 2>&1; sleep 5' >/dev/null 2>&1; echo "$?")"
		else
			warn "no python3 — skipping the install.sh cases"
		fi

		section "npm"
		if ! command -v node >/dev/null 2>&1 || ! command -v npm >/dev/null 2>&1; then
			warn "no node/npm — skipping the npm cases"
		elif ! command -v python3 >/dev/null 2>&1; then
			warn "no python3 — skipping the npm cases"
		else
			# A mixed release: the host's real (fake) binary and a header for every
			# other target. npm verifies both Windows ZIPs but doesn't stage them.
			mkdir -p "$T/npm-dist"
			cp "$windows_dist"/*.zip "$windows_dist"/*.zip.sha256 "$T/npm-dist/"
			for target in $NPM_TARGETS; do
				bin="$T/fake-bin"
				if [ "$target" != "$host" ]; then
					bin="$T/header-$target"
					craft_header "$target" "$bin"
				fi
				package_dist "$bin" 0.4.2 "$target" "$T/npm-dist" >/dev/null
			done
			expect_ok "a mixed six-target fixture release verifies" bash "$STEPS/verify.sh" "$T/npm-dist" --all-targets
			for name in "$windows_name" "$arm64_name"; do
				missing="$T/missing-$name"
				cp -R "$T/npm-dist" "$missing"
				rm -f "$missing/$name" "$missing/$name.sha256"
				expect_fail "full release verification refuses a release without $name" bash "$STEPS/verify.sh" "$missing" --all-targets
				expect_contains "…naming the missing artifact" "$OUT" "missing $name"
			done
			expect_ok "publish rehearses the combined release" bash "$STEPS/publish.sh" 0.4.2 "$T/npm-dist" --dry-run
			expect_contains "…uploading all six archives and one checksum file" "$OUT" "v0.4.2 with 7 files (nothing published)"
			expect_eq "…SHA256SUMS covers all six archives" "6" "$(wc -l <"$T/npm-dist/SHA256SUMS" | tr -d '[:space:]')"
			cp -R "$T/npm-dist" "$T/missing-windows-sum"
			sed '/\.zip$/d' "$T/npm-dist/SHA256SUMS" >"$T/missing-windows-sum/SHA256SUMS"
			expect_fail "SHA256SUMS must name both Windows ZIPs" bash "$STEPS/verify.sh" "$T/missing-windows-sum"
			expect_contains "…naming the missing x64 ZIP" "$OUT" "SHA256SUMS does not list $windows_name"
			expect_contains "…naming the missing ARM64 ZIP" "$OUT" "SHA256SUMS does not list $arm64_name"

			expect_ok "npm --dry-run stages the same packages from a release with Windows" bash "$STEPS/npm.sh" 0.4.2 "$T/npm-dist" --out "$T/npm-out" --dry-run
			expect_contains "…publishing nothing" "$OUT" "nothing published"
			expect_contains "…staging five npm packages, including the launcher" "$OUT" "staged 5 package(s)"
			expect_contains "…naming each command it would run" "$OUT" "npm publish $T/npm-out/alter-zero-linux-x64 --tag latest"
			for target in $NPM_TARGETS; do
				key="$(npm_platform "$target")"
				dir="$T/npm-out/alter-zero-$key"
				libc=""
				[ "${key%-*}" = linux ] && libc=glibc
				expect_eq "…$key: name, version, os, cpu, libc and files" \
					"@example/alter-zero-$key 0.4.2 ${key%-*} ${key#*-} $libc bin/alter-zero" \
					"$(json "$dir/package.json" '[m.name, m.version, m.os.join(), m.cpu.join(), (m.libc || []).join(), m.files.join()].join(" ")')"
				expect_eq "…$key: packing the binary, its README and the LICENSE" "LICENSE README.md bin/alter-zero package.json" "$(packed "$dir")"
				if [ -x "$dir/bin/alter-zero" ]; then pass "…$key: the binary is executable"; else flunk "$dir/bin/alter-zero is not executable"; fi
			done
			expect_eq "…the host's package holds the host's binary" "alter-zero 0.4.2" "$("$T/npm-out/alter-zero-$(npm_platform "$host")/bin/alter-zero" --version 2>&1)"
			expect_contains "…its README pointing at the launcher" "$(cat "$T/npm-out/alter-zero-linux-x64/README.md")" "npm install -g @example/alter-zero"
			expect_eq "…the launcher: npm/package.json without its scripts" \
				"$(json "$T/fx/npm/package.json" 'delete m.scripts; JSON.stringify(m)')" \
				"$(json "$T/npm-out/alter-zero/package.json" 'JSON.stringify(m)')"
			expect_eq "…packing the launcher, its README and the LICENSE" "LICENSE README.md bin/alter-zero.js package.json" "$(packed "$T/npm-out/alter-zero")"

			cp -R "$T/npm-dist" "$T/npm-dist-3"
			rm -f "$T/npm-dist-3"/*aarch64-apple-darwin* "$T/npm-dist-3/SHA256SUMS"
			expect_fail "npm refuses to publish a release missing a platform" bash "$STEPS/npm.sh" 0.4.2 "$T/npm-dist-3" --out "$T/npm-out-3"
			expect_contains "…naming the package every such install would lack" "$OUT" "@example/alter-zero-darwin-arm64"
			expect_ok "…while a dry run stages the rest" bash "$STEPS/npm.sh" 0.4.2 "$T/npm-dist-3" --out "$T/npm-out-3" --dry-run
			expect_contains "…saying what it skipped" "$OUT" "skipping @example/alter-zero-darwin-arm64"
			RELEASE_ROOT="$T/npm-stale" expect_fail "npm refuses an npm/package.json at another version" bash "$STEPS/npm.sh" 0.4.2 "$T/npm-dist" --out "$T/npm-out-stale" --dry-run
			expect_contains "…naming it" "$OUT" "npm/package.json is at 0.4.1"
			expect_fail "npm refuses a dist that fails verify" bash "$STEPS/npm.sh" 0.4.2 "$T/dist-badsum" --out "$T/npm-out-bad" --dry-run

			mkdir -p "$T/registry"
			port="$(serve_registry "$T/registry")"
			printf '//127.0.0.1:%s/:_authToken=selftest\n' "$port" >"$T/npmrc"
			npm_env=(env "NPM_CONFIG_REGISTRY=http://127.0.0.1:$port/" "NPM_CONFIG_USERCONFIG=$T/npmrc" "NPM_CONFIG_CACHE=$T/npm-cache"
				NPM_CONFIG_UPDATE_NOTIFIER=false NPM_CONFIG_AUDIT=false NPM_CONFIG_FUND=false)
			expect_ok "npm publishes the release to the registry" "${npm_env[@]}" bash "$STEPS/npm.sh" 0.4.2 "$T/npm-dist" --out "$T/npm-out"
			expect_eq "…the platform packages first, the launcher last" "@example/alter-zero-linux-x64@0.4.2
@example/alter-zero-linux-arm64@0.4.2
@example/alter-zero-darwin-x64@0.4.2
@example/alter-zero-darwin-arm64@0.4.2
@example/alter-zero@0.4.2" "$(cat "$T/registry/published.log")"
			expect_ok "a second run publishes nothing" "${npm_env[@]}" bash "$STEPS/npm.sh" 0.4.2 "$T/npm-dist" --out "$T/npm-out"
			expect_contains "…finding each version already there" "$OUT" "@example/alter-zero@0.4.2 is already on the registry"
			expect_eq "…and the registry as it was" "5" "$(wc -l <"$T/registry/published.log" | tr -d ' ')"
			expect_ok "npm rehearses even when this version already exists" "${npm_env[@]}" bash "$STEPS/npm.sh" 0.4.2 "$T/npm-dist" --out "$T/npm-out" --dry-run
			expect_contains "…without publishing anything" "$OUT" "nothing published"
			expect_eq "…leaving every published package in place" "5" "$(wc -l <"$T/registry/published.log" | tr -d ' ')"
			expect_ok "npm install -g installs the launcher from the registry" "${npm_env[@]}" npm install -g --prefix "$T/npm-prefix" @example/alter-zero
			expect_eq "…whose alter-zero runs the host's binary" "alter-zero 0.4.2" "$("$T/npm-prefix/bin/alter-zero" --version 2>&1)"
			expect_eq "…the one platform package installed beside it" "alter-zero-$(npm_platform "$host")" "$(ls "$T/npm-prefix/lib/node_modules/@example/alter-zero/node_modules/@example")"
			expect_fail "…and the binary's exit status comes through" "$T/npm-prefix/bin/alter-zero" --unknown-flag
			expect_fail "npm/ itself refuses to be published" "${npm_env[@]}" npm publish "$T/fx/npm"
			expect_contains "…pointing at scripts/release.sh npm" "$OUT" "scripts/release.sh npm"
			expect_ok "npm_registry.py parses" python3 -c 'import ast, sys; ast.parse(open(sys.argv[1]).read(), sys.argv[1])' "$STEPS/npm_registry.py"
			stop_registry
		fi
	else
		flunk "cc could not build the fixture binary: $(cat "$T/cc.log")"
	fi
else
	warn "no C compiler — skipping the package/verify/notes/publish cases"
fi

section "notes"
expect_ok "notes render for a version with a previous release" bash "$STEPS/notes.sh" 0.4.2
notes="$OUT"
expect_eq "…opening on the section's own bold title line" "**A fixed thing**" "$(printf '%s' "$notes" | head -1)"
expect_contains "…over the changelog body" "$notes" "- A thing that was broken."
expect_eq "…promoting it to no heading of its own" "0" "$(printf '%s\n' "$notes" | grep -c '^## ')"
expect_ok "notes render for a version with no title" bash "$STEPS/notes.sh" 0.4.1
expect_eq "…opening straight on the entries" "### Added" "$(printf '%s' "$OUT" | head -1)"
expect_eq "…and inventing no title" "0" "$(printf '%s\n' "$OUT" | grep -c '^\*\*A ')"
expect_contains "…and closing on the compare link" "$notes" "**Full changelog**: https://github.com/example/alter-zero/compare/v0.4.1...v0.4.2"
expect_lacks "…with no assets table" "$notes" "## Assets"
expect_lacks "…and no install section" "$notes" "### Install"
expect_lacks "…nor the one-liner" "$notes" "install.sh | sh"
expect_lacks "…and no contributors line" "$notes" "**Contributors**"
expect_ok "notes render for a first release" bash "$STEPS/notes.sh" 0.4.1
expect_contains "…linking its commits, with nothing to compare against" "$OUT" "**Full changelog**: https://github.com/example/alter-zero/commits/v0.4.1"
expect_fail "notes refuse an unknown version" bash "$STEPS/notes.sh" 0.9.9
expect_fail "notes refuse a second argument" bash "$STEPS/notes.sh" 0.4.2 "$T"
expect_contains "…pointing at the usage" "$OUT" "usage: scripts/release.sh notes VERSION"

# GitHub renders its own Contributors block — avatars, read off the release's
# commits — between the body and the assets, so a line of our own would be the
# same fact twice, in plain text, directly above the real one. The case that
# used to print it is a tree with real history, which is what this fixture is.
section "contributors"
if command -v git >/dev/null 2>&1; then
	fixture "$T/repo"
	(
		cd "$T/repo" || exit 1
		git init -q . && git config user.email a@example.com && git config user.name "Ada Lovelace"
		git add -A && git commit -qm "the thing" --no-gpg-sign
		git tag -a v0.4.1 -m v0.4.1
		printf 'x\n' >x.txt && git add -A
		git -c user.name="Grace Hopper" -c user.email=g@example.com commit -qm "a fix" --no-gpg-sign
		git tag -a v0.4.2 -m v0.4.2
	) >/dev/null 2>&1
	expect_ok "notes render inside a git repo" env RELEASE_ROOT="$T/repo" bash "$STEPS/notes.sh" 0.4.2
	expect_lacks "…crediting nobody in the body" "$OUT" "**Contributors**"
	expect_lacks "…naming no author of its own" "$OUT" "Grace Hopper"
	expect_eq "…and ending on the compare link, with nothing after it" "**Full changelog**: https://github.com/example/alter-zero/compare/v0.4.1...v0.4.2" "$(printf '%s\n' "$OUT" | tail -1)"
else
	warn "no git — skipping the contributors cases"
fi

# ---------------------------------------------------------------------------
section "prepare"
fixture "$T/prep" && cp "$T/pending/CHANGELOG.md" "$T/prep/CHANGELOG.md"
RELEASE_ROOT="$T/prep" RELEASE_DATE=2026-10-01 expect_ok "prepare rolls a fixture forward" bash "$STEPS/prepare.sh" 0.5.0
expect_eq "…Cargo.toml bumped (dependencies untouched)" "0.5.0 9.9.9" "$(RELEASE_ROOT="$T/prep" manifest_version) $(grep -c '"9.9.9"' "$T/prep/Cargo.toml" >/dev/null && echo 9.9.9)"
expect_eq "…Cargo.lock's crate entry bumped" "0.5.0" "$(RELEASE_ROOT="$T/prep" lock_version alter-zero)"
expect_eq "…the other lock entries untouched" "8.8.8" "$(RELEASE_ROOT="$T/prep" lock_version version)"
expect_eq "…README badge bumped" "0.5.0 0.5.0" "$(RELEASE_ROOT="$T/prep" readme_badge_version) $(RELEASE_ROOT="$T/prep" readme_alt_version)"
expect_eq "…the license badge untouched" "1" "$(grep -c 'License-Apache--2.0' "$T/prep/README.md")"
expect_eq "…changelog heading dated" "2026-10-01" "$(RELEASE_ROOT="$T/prep" changelog_date 0.5.0)"
expect_eq "…taking the pending body" "### Added

- Not yet rolled." "$(RELEASE_ROOT="$T/prep" changelog_section 0.5.0)"
expect_eq "…leaving [Unreleased] empty" "" "$(RELEASE_ROOT="$T/prep" changelog_section Unreleased)"
expect_eq "…older sections intact" "**A fixed thing**

### Fixed

- A thing that was broken." "$(RELEASE_ROOT="$T/prep" changelog_section 0.4.2)"
expect_eq "…compare link added" "https://github.com/example/alter-zero/compare/v0.4.2...v0.5.0" "$(RELEASE_ROOT="$T/prep" changelog_link 0.5.0)"
expect_eq "…[Unreleased] re-pointed" "https://github.com/example/alter-zero/compare/v0.5.0...HEAD" "$(RELEASE_ROOT="$T/prep" changelog_link Unreleased)"
expect_eq "…npm/package.json bumped" "0.5.0" "$(RELEASE_ROOT="$T/prep" npm_version)"
expect_eq "…every platform package re-pinned" "0.5.0 0.5.0 0.5.0 0.5.0" "$(RELEASE_ROOT="$T/prep" npm_pins | awk '{ print $2 }' | tr '\n' ' ' | sed 's/ $//')"
expect_eq "…its engines range untouched" "1" "$(grep -c '"node": ">=18"' "$T/prep/npm/package.json")"
expect_contains "…and the commit it prints adds it" "$OUT" "git add Cargo.toml Cargo.lock README.md CHANGELOG.md npm/package.json"
if command -v node >/dev/null 2>&1; then
	expect_ok "…leaving valid JSON" node -e 'JSON.parse(require("fs").readFileSync(process.argv[1], "utf8"))' "$T/prep/npm/package.json"
fi
RELEASE_ROOT="$T/prep" expect_ok "…and the tree checks out for its tag" bash "$STEPS/check.sh" v0.5.0
expect_eq "…heading order: Unreleased, 0.5.0, 0.4.2, 0.4.1" "0.5.0 0.4.2 0.4.1" "$(RELEASE_ROOT="$T/prep" changelog_versions | tr '\n' ' ' | sed 's/ $//')"

RELEASE_ROOT="$T/prep" expect_fail "prepare refuses the current version" bash "$STEPS/prepare.sh" 0.5.0
RELEASE_ROOT="$T/prep" expect_fail "prepare refuses an empty [Unreleased]" bash "$STEPS/prepare.sh" 0.6.0
expect_contains "…and says why" "$OUT" "[Unreleased] section is empty"
RELEASE_ROOT="$T/prep" expect_fail "prepare refuses a non-semver version" bash "$STEPS/prepare.sh" 0.6
RELEASE_ROOT="$T/prep" expect_fail "prepare refuses a version already in the changelog" bash "$STEPS/prepare.sh" 0.4.1

fixture "$T/first"
awk '/^## \[Unreleased\]$/ { print; print ""; print "- First."; next } { print }' <<'EOF' >"$T/first/CHANGELOG.md"
# Changelog

## [Unreleased]

[Unreleased]: https://github.com/example/alter-zero/commits/HEAD
EOF
RELEASE_ROOT="$T/first" RELEASE_DATE=2026-10-01 expect_ok "prepare handles a first release" bash "$STEPS/prepare.sh" 0.5.0
expect_eq "…linking the tag, with nothing to compare against" "https://github.com/example/alter-zero/releases/tag/v0.5.0" "$(RELEASE_ROOT="$T/first" changelog_link 0.5.0)"

# ---------------------------------------------------------------------------
# Every case stops the stand-in it started; one left running would outlive
# the selftest itself (they were, once: started inside $(…), their PIDs went
# with the subshell).
section "stand-in servers"
if command -v pgrep >/dev/null 2>&1; then
	for _ in $(seq 1 40); do
		pgrep -f "(release_server|npm_registry)\.py $T/" >/dev/null || break
		sleep 0.05
	done
	if pgrep -f "(release_server|npm_registry)\.py $T/" >/dev/null; then
		flunk "stand-in servers still running: $(pgrep -f "(release_server|npm_registry)\.py $T/" | tr '\n' ' ')"
	else
		pass "every stand-in server was stopped"
	fi
fi

# ---------------------------------------------------------------------------
printf '\n%d passed, %d failed\n' "$PASS" "$FAILED"
[ "$FAILED" -eq 0 ]
