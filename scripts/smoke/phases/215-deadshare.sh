#!/usr/bin/env bash
# Phase 215 — a /cd to a share that doesn't answer holds up neither the keys nor the screen
#
# Every look at a directory on a network share waits while its server is gone.
# `/cd` took that look on the loop, so the app froze on Enter, and it went
# there once the server was back, whatever had been typed since
# (docs/sessions/cd.md *The directory is looked at off the loop*). In order,
# with the server gone:
#   1. the strip says that the move is under way, and a letter typed meanwhile
#      lands in the box, which lets go of the move;
#   2. Esc lets go of it too, and leaves the command in the box;
#   3. the server is back: the session is still where it was;
#   4. gone once more, it comes back while the transcript is open, and the
#      session moves when that closes, not under it.
#
# A library loaded ahead of libc is the share: a look at anything on it waits
# until a file says that the server is back. That takes Linux's loader and a C
# compiler, so nothing is checked where they are missing.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

if [ "$(uname -s)" != Linux ] || ! command -v cc >/dev/null 2>&1; then
	note "no way to make a disk wait here; nothing was checked"
	exit 0
fi

S215="${S}_share"
# The home as the app reads its cwd, symlinks resolved.
SMOKE_HOME="$(cd "$SMOKE_HOME" && pwd -P)"
export HOME="$SMOKE_HOME"
SHARE_APP="$(work_dir app)"
SHARE="$HOME/share"
SHARE_BACK="$SMOKE_TMP/server-is-back"
SHARE_LIB="$SMOKE_TMP/share.so"
mkdir -p "$SHARE/photos"
cat >"$SMOKE_TMP/share.c" <<'SOURCE'
#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

static void look(const char *path) {
	const char *share = getenv("SHARE"), *back = getenv("SHARE_BACK");
	if (!path || !share || !back || strncmp(path, share, strlen(share)) != 0)
		return;
	while (access(back, F_OK) != 0)
		usleep(20000);
}

int statx(int dir, const char *restrict path, int flags, unsigned mask, struct statx *restrict found) {
	int (*real)(int, const char *, int, unsigned, struct statx *) = dlsym(RTLD_NEXT, "statx");
	look(path);
	return real(dir, path, flags, mask, found);
}

char *realpath(const char *restrict path, char *restrict resolved) {
	char *(*real)(const char *, char *) = dlsym(RTLD_NEXT, "realpath");
	look(path);
	return real(path, resolved);
}
SOURCE
if ! cc -shared -fPIC -o "$SHARE_LIB" "$SMOKE_TMP/share.c" -ldl; then
	fail "cc could not build the library that stands in for the share"
	exit 1
fi

SHARE_ROW="Changing directory… (esc to interrupt)"
share_waits() { wait_for 5 "$S215" -F "$SHARE_ROW" || fail "$1"; }
share_let_go() { ! pane_has "$S215" -F "$SHARE_ROW"; }

# 1. Sent, and a letter typed since.
launch -c "$SHARE_APP" "$S215" 100 24 "$CFG_ENV ALTER_ZERO_HISTORY_FILE=/dev/null ALTER_ZERO_STARTUP_DELAY_MS=$SMOKE_STARTUP_MS LD_PRELOAD=$SHARE_LIB SHARE=$SHARE SHARE_BACK=$SHARE_BACK $BIN_ABS"
submit "$S215" "/cd ~/share/photos"
share_waits "the strip never said that the move is under way"
type_text "$S215" "x"
share_typed="$(wait_pane 5 "$S215" -E "^❯ /cd ~/share/photosx *$")" || fail "no key was taken while the share did not answer"
poll 5 share_let_go || fail "an edit did not let go of the move"
note "a letter typed while the share does not answer"
printf '%s\n' "$share_typed"

# 2. Sent again, and Esc.
keys "$S215" BSpace
submit "$S215" ""
share_waits "the command corrected was not sent again"
keys "$S215" Escape
poll 5 share_let_go || fail "Esc did not let go of the move"
share_esc="$(pane "$S215")"
note "after Esc"
printf '%s\n' "$share_esc"

# 3. The server is back, with nobody waiting for it.
: >"$SHARE_BACK"
keys "$S215" C-u
submit "$S215" "/cd ."
share_stayed="$(wait_pane 5 "$S215" -F "Already in ~/app")" || fail "the answer to a /cd that was let go of moved the session"

# 4. Gone, and back under the transcript.
rm -f "$SHARE_BACK"
submit "$S215" "/cd ~/share/photos"
share_waits "the last move never waited"
keys "$S215" C-o
wait_for 5 "$S215" -F "T R A N S C R I P T" || fail "the transcript did not open over the move"
: >"$SHARE_BACK"
# Long enough for the answer to be in, which nothing on screen may show.
sleep 0.5
share_over="$(pane "$S215")"
keys "$S215" C-o
share_moved="$(wait_pane 10 "$S215" -E "^  ▸ ~/share/photos( |$)")" || fail "the session did not move once the transcript was closed"
note "moved, the server back and the transcript closed"
printf '%s\n' "$share_moved"

# Phase 215: a share that doesn't answer.
expect_has "$share_esc" -E "^❯ /cd ~/share/photos *$" "Esc took the command out of the box"
expect_has "$share_stayed" -E "^  ▸ ~/app( |$)" "the footer does not name the directory the session stayed in"
expect_has "$share_over" -F "T R A N S C R I P T" "the move did not wait for the transcript to close"
expect_lacks "$share_moved" -F "❯ /cd" "the move left the command in the box"
