#!/usr/bin/env bash
# scripts/release/docker-context.sh — stage the Linux release for a native
# Kali image build (docs/distribution/release.md, docs/distribution/docker.md).
#
#   scripts/release.sh docker-context dist kali-context
set -euo pipefail
# shellcheck source-path=SCRIPTDIR
# shellcheck source=lib.sh
. "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/lib.sh"

[ "$#" -eq 2 ] || die "usage: scripts/release.sh docker-context DIST OUT"
dist="$1"
out="$2"
target="$(host_target)"
case "$target" in
x86_64-unknown-linux-gnu | aarch64-unknown-linux-gnu) ;;
*) die "docker-context: expected a Linux AMD64 or ARM64 runner, got $target" ;;
esac

# Select the exact archive for this checkout and runner. The verifier also
# runs --version here, including on the native ARM64 runner after cross-build.
version="$(manifest_version)"
archive="$dist/$(asset_archive "$version" "$target")"
[ -f "$archive" ] || die "docker-context: missing $archive"
bash "$RELEASE_LIB_DIR/verify.sh" "$dist" --version "$version"

# Require a fresh context so no previous build's files can enter the image.
mkdir -- "$out"
program="$(asset_program "$target")"
tar -xOzf "$archive" "$(asset_stem "$version" "$target")/$program" >"$out/$program"
chmod 755 "$out/$program"
cp "$RELEASE_ROOT/LICENSE" "$RELEASE_ROOT/TELEMETRY.md" "$out/"
