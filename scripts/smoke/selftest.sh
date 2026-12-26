#!/usr/bin/env bash
# scripts/smoke/selftest.sh — the smoke suite's own tests over its pure readers
# (docs/testing/smoke.md).
#
#   bash scripts/smoke/selftest.sh
#
# The phase readers in `lib.sh` — `smoke_phase_id`, `smoke_phase_slug`,
# `smoke_phase_title`, `smoke_phase_tags` — and the `smoke_matches` /
# `smoke_selected` selector built on them are pure text: a file's name and the
# first lines of its header. They decide WHICH phases a query runs, so a reader
# that quietly returns nothing does not fail loudly, it runs the wrong suite.
#
# That is exactly what BSD `sed` did. The readers used the `{s/…/p}` form, with
# no `;` before the `}`, which BSD sed rejects whatever the file says ("bad
# flag in substitute command: '}'"), so `smoke_phase_title` printed that error
# and returned nothing. Every query then matched on the file-name slug alone,
# which cost two things: a word that lives only in a phase's prose title no
# longer selected it, and `121-slowstream` lost the `serial` tag that keeps a
# timing-sensitive phase out of the parallel pool. GNU sed accepts both forms,
# so the run that can catch that regression is CI's macOS job
# (`smoke-readers-bsd`); under GNU sed these cases guard everything else.
#
# So these cases are fixtures, not the checkout's phases: a known file name and
# a known header block, asserted reader by reader — an em dash title and a
# hyphen one, a tags line, a header below the first line, and a file with no
# header at all. Needs only bash, sed and grep, which the suite already
# requires.
set -uo pipefail
# shellcheck source-path=SCRIPTDIR
# shellcheck disable=SC1091
. "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/lib.sh"
set +e

# Without the guard a failed mktemp leaves T empty, and the fixtures below
# would be written to /phases.
T="$(mktemp -d)" || exit 1
trap 'rm -rf "$T"' EXIT

_c_red='' _c_green='' _c_dim='' _c_off=''
if [ -t 1 ] && [ -z "${NO_COLOR:-}" ]; then
	_c_red=$'\033[31m' _c_green=$'\033[32m' _c_dim=$'\033[2m' _c_off=$'\033[0m'
fi
PASS=0
FAILED=0
pass() { PASS=$((PASS + 1)); printf '  %sok%s  %s\n' "$_c_green" "$_c_off" "$*"; }
flunk() { FAILED=$((FAILED + 1)); printf '  %sFAIL%s %s\n' "$_c_red" "$_c_off" "$*"; }
section() { printf '%s%s%s\n' "$_c_dim" "$*" "$_c_off"; }
# expect_eq DESCRIPTION WANT GOT
expect_eq() {
	if [ "$2" = "$3" ]; then pass "$1"; else flunk "$1 — want '$2', got '$3'"; fi
}

# ---------------------------------------------------------------------------
# A fixture phase, written the way a real one is: the id in the file name, the
# title and the tags in the first lines. The em dash is the shape the reader's
# own comment calls out — under a byte-wise C locale a bracket matches one BYTE
# of it, which is why the pattern is an alternation.
# ---------------------------------------------------------------------------
mkdir -p "$T/phases"
PHASE="$T/phases/055-permission.sh"
{
	printf '#!/usr/bin/env bash\n'
	printf '# Phase 55 — the permission prompt, and what it says\n'
	printf '# smoke: tags=serial,slow\n'
	printf '\n. lib.sh\n'
} >"$PHASE"
# A letter-suffixed id, and a title after a plain hyphen: the reader's other
# alternative.
HYPHEN="$T/phases/107b-imagetransmit.sh"
{
	printf '#!/usr/bin/env bash\n'
	printf '# Phase 107b - image transmit\n'
} >"$HYPHEN"
# A title-less phase: the reader must say nothing, and the slug must stand in
# for the title at the call site (`smoke_begin`), not inside the reader.
BARE="$T/phases/064-automode.sh"
{
	printf '#!/usr/bin/env bash\n'
	printf '# drives the auto mode classifier\n'
} >"$BARE"

section "phase id, slug and title come off the file"
expect_eq "id strips the zero padding" "55" "$(smoke_phase_id "$PHASE")"
expect_eq "id keeps a letter suffix" "107b" "$(smoke_phase_id "$HYPHEN")"
expect_eq "slug is the name after the id" "permission" "$(smoke_phase_slug "$PHASE")"
expect_eq "title keeps the text after the em dash" \
	"the permission prompt, and what it says" "$(smoke_phase_title "$PHASE")"
expect_eq "a title with a hyphen reads as the title" \
	"image transmit" "$(smoke_phase_title "$HYPHEN")"
expect_eq "a file with no phase header has no title" "" "$(smoke_phase_title "$BARE")"

section "tags survive, and are comma-split"
# The shape `serial` needs: a timing-sensitive phase must not be scheduled into
# the parallel pool. A reader that returns nothing puts it there.
expect_eq "tags are space-separated" "serial slow" "$(smoke_phase_tags "$PHASE")"
expect_eq "a phase with no tags line has none" "" "$(smoke_phase_tags "$HYPHEN")"

# A title the reader must not mistake for a phase header (no `# Phase N`).
OTHER="$T/phases/009-quit.sh"
{
	printf '#!/usr/bin/env bash\n'
	printf '# quit the app\n'
	printf '# Phase 9 — quit\n'
} >"$OTHER"
section "the header is found wherever it is, and only when it matches"
expect_eq "a later header line is still the title" "quit" "$(smoke_phase_title "$OTHER")"

# ---------------------------------------------------------------------------
# The selector built on those readers: this is where an empty title does real
# damage. A multi-word query is split on whitespace and ANY word may match, so
# with the title empty only the slug is left to answer.
# ---------------------------------------------------------------------------
THEME="$T/phases/111b-theme.sh"
{
	printf '#!/usr/bin/env bash\n'
	printf '# Phase 111b — the /theme picker\n'
} >"$THEME"

section "a multi-word query ORs its words, and the title is what makes them findable"
# Through the runner's own implementation, so a regression in either half fails
# here. `smoke_matches` reads slug AND title, so a word that lives only in the
# prose is answerable — and that is what an unreadable title takes away: with
# it empty, no phase can be selected by a word that is not already in its file
# name.
eval "$(sed -n '/^smoke_matches()/,/^}/p' "$SMOKE_LIB_DIR/../smoke.sh")" 2>/dev/null
eval "$(sed -n '/^smoke_selected()/,/^}/p' "$SMOKE_LIB_DIR/../smoke.sh")" 2>/dev/null
if ! declare -F smoke_matches >/dev/null || ! declare -F smoke_selected >/dev/null; then
	flunk "smoke_matches/smoke_selected could not be loaded from scripts/smoke.sh"
else
	# `prompt` is in the title only; the slug is `permission`.
	expect_eq "a title word selects its phase" "0" \
		"$(smoke_matches "$PHASE" prompt; echo $?)"
	expect_eq "an id selects its phase" "0" "$(smoke_matches "$PHASE" 55; echo $?)"
	expect_eq "a slug word selects its phase" "0" "$(smoke_matches "$THEME" theme; echo $?)"
	# A word only the title carries: `picker` is in neither slug.
	expect_eq "a word only the title carries selects its phase" "0" \
		"$(smoke_matches "$THEME" picker; echo $?)"
	# The selector splits a query into words and keeps a phase any word
	# answers — an OR, not a phrase match: `picker` answers only through the
	# theme phase's title, `quit` only through the quit phase's slug, and the
	# permission phase carries neither. Pinned so nobody turns it into an AND
	# and silently narrows every developer's selection. `smoke_selected` reads
	# these globals; the directive keeps shellcheck from calling them dead.
	# shellcheck disable=SC2034
	ONLY=("picker quit") SKIP=() PICKED=""
	expect_eq "a multi-word query keeps a phase its first word answers" "0" \
		"$(smoke_selected "$THEME"; echo $?)"
	expect_eq "a multi-word query keeps a phase its second word answers" "0" \
		"$(smoke_selected "$OTHER"; echo $?)"
	expect_eq "a multi-word query drops a phase no word answers" "1" \
		"$(smoke_selected "$PHASE"; echo $?)"
	# `--failed` and `--changed` name phases by their exact ids. Matched like a
	# query, thirty of them took the runner 35 s to choose from 229 phases.
	# shellcheck disable=SC2034
	ONLY=() SKIP=() PICKED=$'107b\n55'
	expect_eq "an id --failed or --changed picked is kept" "0" "$(smoke_selected "$PHASE"; echo $?)"
	expect_eq "a phase they did not pick is dropped" "1" "$(smoke_selected "$THEME"; echo $?)"
	PICKED=$'5\n155'
	expect_eq "an id is matched whole" "1" "$(smoke_selected "$PHASE"; echo $?)"
	# shellcheck disable=SC2034
	ONLY=(theme) PICKED=55
	expect_eq "a selector adds to what they picked" "0 0 1" \
		"$(smoke_selected "$PHASE"; echo -n "$? "; smoke_selected "$THEME"; echo -n "$? "; smoke_selected "$OTHER"; echo $?)"
	# shellcheck disable=SC2034
	ONLY=() SKIP=(permission) PICKED=55
	expect_eq "--skip still drops one of them" "1" "$(smoke_selected "$PHASE"; echo $?)"
	# shellcheck disable=SC2034
	SKIP=() PICKED=""
fi

# ---------------------------------------------------------------------------
# `--shard K/N` splits the suite across CI machines. A phase that falls
# through every shard is one nothing runs, and the job stays green: so the
# shards are checked to cover each phase exactly once.
# ---------------------------------------------------------------------------
section "shards cover every phase exactly once"
eval "$(sed -n '/^smoke_shard_valid()/,/^}/p' "$SMOKE_LIB_DIR/../smoke.sh")" 2>/dev/null
eval "$(sed -n '/^smoke_in_shard()/,/^}/p' "$SMOKE_LIB_DIR/../smoke.sh")" 2>/dev/null
if ! declare -F smoke_shard_valid >/dev/null || ! declare -F smoke_in_shard >/dev/null; then
	flunk "smoke_shard_valid/smoke_in_shard could not be loaded from scripts/smoke.sh"
else
	for total in 1 2 3 4; do
		covered=""
		for ((index = 0; index < 10; index++)); do
			count=0
			for ((shard = 1; shard <= total; shard++)); do
				smoke_in_shard "$index" "$shard/$total" && count=$((count + 1))
			done
			covered="$covered$count"
		done
		expect_eq "$total shard(s) hold each of ten phases once" "1111111111" "$covered"
	done
	for spec in 1/1 1/3 3/3 10/12; do
		expect_eq "$spec is a shard" "0" "$(smoke_shard_valid "$spec"; echo $?)"
	done
	# Each would select nothing, or not what was meant.
	for spec in "" 0/3 4/3 1/0 1 /3 1/ a/b 1/2/3 -1/3 08/9; do
		expect_eq "'$spec' is no shard" "1" "$(smoke_shard_valid "$spec"; echo $?)"
	done
fi

# ---------------------------------------------------------------------------
# `--changed` runs the phases a change can break. A phase it leaves out is one
# the developer believes was run, so each way of picking one is pinned over a
# small repository of its own.
# ---------------------------------------------------------------------------
section "--changed picks the phases a change can break"
eval "$(sed -n '/^smoke_changed()/,/^}/p' "$SMOKE_LIB_DIR/../smoke.sh")" 2>/dev/null
eval "$(sed -n '/^smoke_gone_words()/,/^}/p' "$SMOKE_LIB_DIR/../smoke.sh")" 2>/dev/null
if ! declare -F smoke_changed >/dev/null || ! declare -F smoke_gone_words >/dev/null; then
	flunk "smoke_changed/smoke_gone_words could not be loaded from scripts/smoke.sh"
else
	R="$T/repo"
	mkdir -p "$R/src/ui/tests" "$R/docs/tools" "$R/docs/input" "$R/scripts/smoke/phases"
	fixture_git() {
		GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_SYSTEM=/dev/null git -C "$R" \
			-c user.name=t -c user.email=t@example.invalid -c commit.gpgsign=false "$@"
	}
	# picked REF → the ids chosen, on one line
	picked() { smoke_changed "$R" "$1" | tr '\n' ' ' | sed 's/ $//'; }
	printf '//! The ask modal (`docs/tools/ask.md`).\n// a note\nconst HINT: &str = "Tab to amend · Esc to cancel";\nconst KEPT: &str = "Nothing to ask";\n' >"$R/src/ui/ask.rs"
	printf '//! Queued messages (`docs/input/queue.md`).\nfn queue() {}\n' >"$R/src/queue.rs"
	printf '//! No page explains this one.\nfn lonely() {}\n' >"$R/src/lonely.rs"
	printf '//! The modal, tested (`docs/tools/ask.md`).\n' >"$R/src/ui/tests/ask.rs"
	printf 'ask\n' >"$R/docs/tools/ask.md"
	printf 'queue\n' >"$R/docs/input/queue.md"
	printf 'paste\n' >"$R/docs/input/paste.md"
	printf '# Phase 10 — ask (docs/tools/ask.md)\n' >"$R/scripts/smoke/phases/010-ask.sh"
	printf '# Phase 20 — queue (docs/input/queue.md)\n' >"$R/scripts/smoke/phases/020-queue.sh"
	printf '# Phase 30 — paste (docs/input/paste.md)\n' >"$R/scripts/smoke/phases/030-paste.sh"
	printf '# Phase 40 — hints\nwait_for "Tab to amend"\n' >"$R/scripts/smoke/phases/040-hints.sh"
	printf '# Phase 107b — quit\nwait_for "Nothing to ask"\n' >"$R/scripts/smoke/phases/107b-quit.sh"
	fixture_git init -q -b main
	fixture_git add -A
	fixture_git commit -q -m base
	undo() { fixture_git reset -q --hard main && fixture_git clean -qfd; }

	expect_eq "nothing changed, nothing picked" "" "$(picked main)"

	printf 'fn more() {}\n' >>"$R/src/ui/ask.rs"
	expect_eq "a source file picks the phases that cite its header's page" "10" "$(picked main)"
	fixture_git checkout -q -b work
	fixture_git commit -q -a -m work
	expect_eq "a committed change counts as an uncommitted one does" "10" "$(picked main)"
	printf 'fn more() {}\n' >>"$R/src/queue.rs"
	expect_eq "and the two add up" "10 20" "$(picked main)"
	fixture_git checkout -q -f main
	undo

	printf 'more\n' >>"$R/docs/input/paste.md"
	expect_eq "an edited page picks the phases that cite it" "30" "$(picked main)"
	undo

	printf 'press Enter\n' >>"$R/scripts/smoke/phases/107b-quit.sh"
	printf '# Phase 200 — new\n' >"$R/scripts/smoke/phases/200-new.sh"
	expect_eq "a changed phase picks itself, and so does one not yet added" "107b 200" "$(picked main)"
	undo

	# The page rule alone misses a phase about something else that happens to
	# look for the words: the hint is on the ask modal's page, 40 is not.
	sed 's/Tab to amend/Tab to edit/' "$R/src/ui/ask.rs" >"$T/ask.rs" && cp "$T/ask.rs" "$R/src/ui/ask.rs"
	expect_eq "words taken off the screen pick the phases that look for them" "10 40" "$(picked main)"
	expect_eq "each clause of a hint on its own, and only the one that went" \
		"Tab to amend" "$(smoke_gone_words "$R" main)"
	undo

	printf '//! The ask modal (`docs/tools/ask.md`).\n// a note\nconst KEPT: &str = "Nothing to ask";\nconst HINT: &str = "Tab to amend · Esc to cancel";\n' >"$R/src/ui/ask.rs"
	expect_eq "words that only moved are still there" "10" "$(picked main)"
	undo

	printf '// more\n' >>"$R/src/ui/tests/ask.rs"
	printf '// more\n' >>"$R/src/lonely.rs"
	expect_eq "a test file picks nothing, nor does a file no page explains" "" "$(picked main)"
	undo

	rm "$R/src/ui/ask.rs" "$R/scripts/smoke/phases/020-queue.sh"
	expect_eq "a deleted file picks what it did, a deleted phase cannot run" "10 40 107b" "$(picked main)"
	undo

	# What every phase runs through, no choice of phases covers: the runner
	# has to say so. A build setting or a dependency's feature changes the
	# binary under all of them and leaves Cargo.lock as it was.
	for shared in Cargo.toml Cargo.lock src/term.rs; do
		printf 'more\n' >>"$R/$shared"
		expect_eq "a change to $shared asks for every phase once" \
			"smoke: every phase runs through $shared: run them all once before you finish" \
			"$(smoke_changed "$R" main 2>&1 >/dev/null)"
		undo
	done
	printf '// more\n' >>"$R/src/lonely.rs"
	expect_eq "a change to one feature's file does not" "" "$(smoke_changed "$R" main 2>&1 >/dev/null)"
	undo

	# "Nothing to run" and "no idea what changed" must never look alike.
	smoke_changed "$R" no-such-branch >/dev/null 2>&1
	expect_eq "an unknown base is a failure, not an empty pick" "1" "$?"
fi

printf '\n%d passed, %d failed\n' "$PASS" "$FAILED"
[ "$FAILED" -eq 0 ]
