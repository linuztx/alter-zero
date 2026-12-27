#!/usr/bin/env bash
# scripts/ci_test_selftest.sh — the tests of scripts/ci_test.sh, which picks
# the test programs CI builds on each platform (docs/distribution/release.md *CI*).
#
#   bash scripts/ci_test_selftest.sh
#
# Leaving a program out is only safe while it has nothing to say there, and a
# program left out by mistake fails nothing. So beside the picking itself,
# over a fixture directory, this holds the checkout's own tests to the two
# promises the names make. Needs only bash, sed and grep.
set -uo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
T="$(mktemp -d)" || exit 1
trap 'rm -rf "$T"' EXIT

PASS=0
FAILED=0
pass() { PASS=$((PASS + 1)); printf '  ok  %s\n' "$*"; }
flunk() { FAILED=$((FAILED + 1)); printf '  FAIL %s\n' "$*"; }
# expect_eq DESCRIPTION WANT GOT
expect_eq() {
	if [ "$2" = "$3" ]; then pass "$1"; else flunk "$1 — want '$2', got '$3'"; fi
}
# picked UNAME DIR → the options --args prints
picked() {
	CI_TEST_OS="$1" CI_TEST_DIR="$2" bash "$HERE/ci_test.sh" --args 2>/dev/null
}

# part OPTION DIR → the options one part of a Mac's tests comes to
part() {
	CI_TEST_OS=Darwin CI_TEST_DIR="$2" bash "$HERE/ci_test.sh" "$1" --args 2>/dev/null
}

mkdir -p "$T/tests/support" "$T/empty"
touch "$T/tests/headless.rs" "$T/tests/live_mcp.rs" "$T/tests/read_memory.rs" \
	"$T/tests/memory_words.rs" "$T/tests/support/x11_owner.rs"

echo "what each platform builds"
expect_eq "Linux builds all but the live tests" \
	"--lib --bins --test headless --test memory_words --test read_memory" "$(picked Linux "$T/tests")"
expect_eq "macOS leaves out the memory gates too" \
	"--lib --bins --test headless --test memory_words" "$(picked Darwin "$T/tests")"
expect_eq "so does Windows, whatever Git Bash calls it" \
	"--lib --bins --test headless --test memory_words" "$(picked MINGW64_NT-10.0-26100 "$T/tests")"

# Windows x64 runs the two parts on a machine each. A program in neither would
# go unrun with both jobs green.
echo "the two parts are the whole between them"
expect_eq "the unit tests alone" "--lib" "$(part --unit "$T/tests")"
expect_eq "everything else" \
	"--bins --test headless --test memory_words" "$(part --rest "$T/tests")"
for os in Linux Darwin MINGW64_NT-10.0-26100; do
	expect_eq "over this checkout's own tests, on $os" \
		"$(picked "$os" "$HERE/../tests")" \
		"$(CI_TEST_OS="$os" bash "$HERE/ci_test.sh" --unit --args) $(CI_TEST_OS="$os" bash "$HERE/ci_test.sh" --rest --args)"
done

echo "finding no tests is a failure, never an empty pass"
CI_TEST_OS=Linux CI_TEST_DIR="$T/empty" bash "$HERE/ci_test.sh" --args >/dev/null 2>&1
expect_eq "an empty directory" "2" "$?"

echo "cargo is asked for exactly those programs"
mkdir -p "$T/bin"
# shellcheck disable=SC2016 # the fake cargo's own expansions
printf '#!/usr/bin/env bash\necho "$*"\nexit "${FAKE_CARGO_STATUS:-0}"\n' >"$T/bin/cargo"
chmod +x "$T/bin/cargo"
expect_eq "the command, options passed on" \
	"test --lib --bins --test headless --test memory_words --locked --target x" \
	"$(PATH="$T/bin:$PATH" CI_TEST_OS=Darwin CI_TEST_DIR="$T/tests" bash "$HERE/ci_test.sh" --locked --target x 2>/dev/null)"
expect_eq "one part of them, options passed on" "test --lib --locked" \
	"$(PATH="$T/bin:$PATH" CI_TEST_OS=Darwin CI_TEST_DIR="$T/tests" bash "$HERE/ci_test.sh" --unit --locked 2>/dev/null)"
PATH="$T/bin:$PATH" FAKE_CARGO_STATUS=101 CI_TEST_OS=Darwin CI_TEST_DIR="$T/tests" \
	bash "$HERE/ci_test.sh" >/dev/null 2>&1
expect_eq "a red run stays red" "101" "$?"

echo "the names keep their promises"
for file in "$HERE"/../tests/live_*.rs; do
	tests="$(grep -cE '^[[:space:]]*#\[(tokio::)?test' "$file")"
	ignored="$(grep -cE '^[[:space:]]*#\[ignore' "$file")"
	expect_eq "$(basename "$file"): every test is ignored" "$tests" "$ignored"
done
for file in "$HERE"/../tests/*_memory.rs; do
	# One test, which returns at once where there is no /proc to read.
	tests="$(grep -cE '^[[:space:]]*#\[(tokio::)?test' "$file")"
	expect_eq "$(basename "$file"): holds one test" "1" "$tests"
	if grep -q '/proc/self' "$file" && grep -q 'skipping' "$file"; then
		pass "$(basename "$file"): skips itself without /proc"
	else
		flunk "$(basename "$file"): tests something other than /proc, so it must run on every platform: rename it"
	fi
done

printf '\n%d passed, %d failed\n' "$PASS" "$FAILED"
[ "$FAILED" -eq 0 ]
