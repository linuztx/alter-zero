#!/usr/bin/env bash
# scripts/ci_test.sh — `cargo test` for CI, without the test programs that
# have nothing to say on this platform (docs/distribution/release.md *CI*).
#
#   scripts/ci_test.sh [cargo test options]   # e.g. --locked --target T
#   scripts/ci_test.sh --args                 # the targets alone, for a caller
#                                             # that runs cargo itself
#   scripts/ci_test.sh --unit …               # the library's unit tests alone, or
#   scripts/ci_test.sh --rest …               # all but them: for two machines
#
# Every file in tests/ is a program of its own, linked against the whole
# crate, and `cargo test` builds the examples as well: some 70 links, whatever
# they then run. Left out here, and still compiled by the lint job's
# `cargo clippy --all-targets`:
#
#   examples/*          measurements, holding no tests
#   tests/live_*        every test in them is #[ignore]d: they need a key
#   tests/*_memory      outside Linux: they read /proc and skip without it
#
# scripts/ci_test_selftest.sh holds the checkout to those promises. A new test
# file is built everywhere unless its name makes one of them.
#
# CI_TEST_OS (a `uname -s`) and CI_TEST_DIR stand in for this machine's own in
# the selftest. Works in macOS's bash 3.2 and in Git Bash.
set -euo pipefail

os="${CI_TEST_OS:-$(uname -s)}"
dir="${CI_TEST_DIR:-$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)/tests}"

unit=(--lib)
rest=(--bins)
found=0
for file in "$dir"/*.rs; do
	[ -f "$file" ] || continue
	name="$(basename "$file" .rs)"
	case "$name" in
	live_*) continue ;;
	*_memory) [ "$os" = Linux ] || continue ;;
	esac
	rest+=(--test "$name")
	found=1
done
if [ "$found" -eq 0 ]; then
	echo "ci_test: no test files under $dir" >&2
	exit 2
fi

case "${1:-}" in
--unit)
	args=("${unit[@]}")
	shift
	;;
--rest)
	args=("${rest[@]}")
	shift
	;;
*) args=("${unit[@]}" "${rest[@]}") ;;
esac

if [ "${1:-}" = --args ]; then
	echo "${args[*]}"
	exit 0
fi
exec cargo test "${args[@]}" "$@"
