#!/usr/bin/env bash
# scripts/release/verify.sh — prove the assets in dist/ are what a release may
# carry, before anything is uploaded (docs/distribution/release.md).
#
#   scripts/release.sh verify                      # dist/, for Cargo.toml's version
#   scripts/release.sh verify out/ --version 0.1.0
#   scripts/release.sh verify dist --all-targets    # require the full release matrix
#
# For every archive: its name is {name}-v{version}-{target} with a .tar.gz
# or .zip extension for its target; its .sha256 names it and matches; it
# holds just the binary, LICENSE, README.md and CHANGELOG.md under a directory
# of the same stem. The Unix binary is executable and `file` reports the
# target's format and CPU. A Windows binary is a PE32+ executable with the
# exact native machine field. On the matching host, `--version` prints
# `{name} {version}`. `SHA256SUMS`, when present, must agree with the
# per-asset files and cover every archive. Nothing else may sit in dist/ —
# a stray file there is a packaging mistake, even though `publish` uploads
# only the archives and SHA256SUMS. Reports every problem, then fails.
set -euo pipefail
# shellcheck source-path=SCRIPTDIR
# shellcheck source=lib.sh
. "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/lib.sh"

dist=""
version=""
all_targets=0
while [ $# -gt 0 ]; do
	case "$1" in
	--version)
		version="$2"
		shift 2
		;;
	--all-targets)
		all_targets=1
		shift
		;;
	-h | --help)
		sed -n '2,/^set -euo/p' "${BASH_SOURCE[0]}" | sed '$d' | sed 's/^# \{0,1\}//'
		exit 0
		;;
	-*) die "verify: unknown option $1" ;;
	*)
		[ -z "$dist" ] || die "verify: one dist directory (got '$dist' and '$1')"
		dist="$1"
		shift
		;;
	esac
done
[ -n "$dist" ] || dist="$RELEASE_ROOT/dist"
[ -d "$dist" ] || die "verify: no directory at $dist — run scripts/release.sh build first"
[ -n "$version" ] || version="$(manifest_version)"
is_semver "$version" || die "verify: '$version' is not a semver version"
name="$(manifest_name)"
host="$(host_target)"

shopt -s nullglob
scratch="$(mktemp -d)"
trap 'rm -rf "$scratch"' EXIT

archives=("$dist"/*.tar.gz "$dist"/*.zip)
if [ "$all_targets" -eq 1 ]; then
	for target in $RELEASE_TARGETS; do
		base="$(asset_archive "$version" "$target")"
		[ -f "$dist/$base" ] || fail "missing $base"
	done
fi
if [ -z "${archives[0]+present}" ]; then
	die "no $name-v$version archives in $dist"
fi
archive_count="${#archives[@]}"
count=0
for archive in "${archives[@]}"; do
	base="$(basename "$archive")"
	if ! target="$(asset_target "$base" "$version")"; then
		fail "$base: not an asset of $name $version (expected a target-specific .tar.gz or .zip)"
		continue
	fi
	if [ "$all_targets" -eq 1 ]; then
		case " $RELEASE_TARGETS " in
		*" $target "*) ;;
		*) fail "$base: unexpected release target $target"; continue ;;
		esac
	fi
	stem="$(asset_stem "$version" "$target")"
	program="$(asset_program "$target")"

	if ! check_sha256 "$archive"; then
		fail "$base: .sha256 is missing, names another file, or does not match"
	fi

	rm -rf "$scratch/x"
	mkdir -p "$scratch/x"
	if [[ "$base" == *.zip ]]; then
		command -v unzip >/dev/null 2>&1 || die "verify: unzip is needed to check the Windows ZIP"
		# The ZIP may omit the explicit directory entry. Read only the known
		# binary member to a controlled path; don't unpack untrusted names.
		if ! entries="$(unzip -Z -1 "$archive" | awk -v dir="$stem/" '$0 != dir || seen++' | LC_ALL=C sort)"; then
			fail "$base: unreadable ZIP"
			continue
		fi
		expected="$(asset_files "$target" | while IFS= read -r f; do printf '%s/%s\n' "$stem" "$f"; done | LC_ALL=C sort)"
	else
		entries="$(tar -tzf "$archive" | sed 's#/$##' | sort -u)"
		expected="$(printf '%s\n' "$stem"
			for f in $(asset_files "$target"); do printf '%s/%s\n' "$stem" "$f"; done)"
		expected="$(printf '%s\n' "$expected" | sort -u)"
	fi
	if [ "$entries" != "$expected" ]; then
		fail "$base: unexpected layout —
    have: $(printf '%s' "$entries" | tr '\n' ' ')
    want: $(printf '%s' "$expected" | tr '\n' ' ')"
		continue
	fi

	if [[ "$base" == *.zip ]]; then
		bin="$scratch/x/$program"
		if ! unzip -p "$archive" "$stem/$program" >"$bin"; then
			fail "$base: could not read $stem/$program"
			continue
		fi
	else
		tar -xzf "$archive" -C "$scratch/x"
		bin="$scratch/x/$stem/$program"
		if [ ! -x "$bin" ]; then
			fail "$base: $stem/$program is not executable"
			continue
		fi
	fi

	if machine="$(windows_asset_machine "$target")"; then
		actual="$(pe_executable_machine "$bin")" || actual='not a PE32+ executable'
		if [ "$actual" != "$machine" ]; then
			fail "$base: expected PE32+ executable with machine 0x$machine for $target (found $actual)"
			continue
		fi
	elif words="$(binary_format_words "$target")"; then
		desc="$(file -b "$bin")"
		for w in $(printf '%s' "$words" | tr '|' ' '); do
			case "$desc" in
			*"$w"* | *"$(printf '%s' "$w" | tr '[:upper:]' '[:lower:]')"*) ;;
			*) fail "$base: binary is not a $target build — file says: $desc" ;;
			esac
		done
	else
		warn "$base: no format rule for $target — skipping the CPU check"
	fi

	if [ "$target" = "$host" ]; then
		if out="$("$bin" --version 2>&1)" && [ "$out" = "$name $version" ]; then
			ok "$base: $(platform_label "$target") — \`$name --version\` → $out"
		else
			fail "$base: \`$name --version\` printed '${out:-<nothing>}', expected '$name $version'"
		fi
	else
		ok "$base: $(platform_label "$target") — checksum, layout and CPU (not run: host is $host)"
	fi
	count=$((count + 1))
done

# Every checksum file belongs to an archive; SHA256SUMS agrees with them all.
for sums in "$dist"/*.sha256; do
	[ -f "${sums%.sha256}" ] || fail "$(basename "$sums"): no archive beside it"
done
if [ -f "$dist/SHA256SUMS" ]; then
	listed=0
	while read -r hash file; do
		[ -n "$hash" ] || continue
		if ! asset_target "$file" "$version" >/dev/null; then
			fail "SHA256SUMS names $file, which is not a release archive"
		elif [ ! -f "$dist/$file" ]; then
			fail "SHA256SUMS names $file, which is not in $dist"
		elif [ "$hash" != "$(sha256_of "$dist/$file")" ]; then
			fail "SHA256SUMS: $file's hash does not match the file"
		fi
		listed=$((listed + 1))
	done <"$dist/SHA256SUMS"
	for archive in "${archives[@]}"; do
		grep -qxF "$(basename "$archive")" < <(awk '{ print $2 }' "$dist/SHA256SUMS") || fail "SHA256SUMS does not list $(basename "$archive")"
	done
	if [ "$listed" -eq "$archive_count" ]; then
		ok "SHA256SUMS covers all $archive_count archive(s)"
	else
		fail "SHA256SUMS lists $listed entries for $archive_count archive(s)"
	fi
fi

# Nothing a release should not carry.
for f in "$dist"/*; do
	case "$(basename "$f")" in
	*.tar.gz | *.tar.gz.sha256 | *.zip | *.zip.sha256 | SHA256SUMS) ;;
	*) fail "$(basename "$f"): stray file in $dist — publish uploads everything here" ;;
	esac
done

finish "verified $count asset(s) for $name $version in $dist"
