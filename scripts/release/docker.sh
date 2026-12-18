#!/usr/bin/env bash
# scripts/release/docker.sh — publish the tested Kali images to Docker Hub
# (docs/distribution/release.md). The workflow loads the two native images
# from this run before calling us. Never rebuild in the job with credentials.
#
#   scripts/release.sh docker VERSION [--dry-run]
set -euo pipefail
# shellcheck source-path=SCRIPTDIR
# shellcheck source=lib.sh
. "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/lib.sh"

version="${1:-}"
is_semver "$version" || die "docker: expected a release version, got '$version'"
dry_run=0
case "${2:-}" in
--dry-run) dry_run=1 ;;
"") ;;
*) die "docker: unknown option $2" ;;
esac
[ "$#" -le 2 ] || die "usage: scripts/release.sh docker VERSION [--dry-run]"

image=docker.io/linuztx/alter-zero-kali
# Docker tags cannot contain '+'. '_' cannot occur in a semver version.
suffix="${version/+/_}"
[ "${#suffix}" -le 121 ] || die "docker: version too long for an architecture tag"

# Verify the whole set before the first upload. A missing tarball, a stale
# version or two builds for the same CPU must never produce a public index.
arches=(amd64 arm64)
for arch in "${arches[@]}"; do
	actual="$(docker image inspect --format '{{.Os}}/{{.Architecture}} {{index .Config.Labels "org.opencontainers.image.version"}}' "alter-zero-kali:$arch")"
	[ "$actual" = "linux/$arch v$version" ] || die "docker: expected linux/$arch v$version, got '$actual'"
done

run() {
	if [ "$dry_run" -eq 1 ]; then
		printf '  %s\n' "$*"
	else
		"$@"
	fi
}

sources=()
for arch in "${arches[@]}"; do
	ref="$image:$arch-v$suffix"
	run docker tag "alter-zero-kali:$arch" "$ref"
	run docker push "$ref"
	sources+=("$ref")
done

# A retry of yesterday's release must not demote today's latest. Check
# immediately before creating the index, after the slower layer uploads.
tags=(--tag "$image:v$suffix" --tag "$image:$suffix")
if ! is_prerelease "$version"; then
	latest="v$version"
	if [ "$dry_run" -eq 0 ]; then
		latest="$(gh api 'repos/{owner}/{repo}/releases/latest' --jq .tag_name)"
	fi
	if [ "$latest" = "v$version" ]; then tags+=(--tag "$image:latest"); fi
fi
run docker buildx imagetools create "${tags[@]}" "${sources[@]}"
