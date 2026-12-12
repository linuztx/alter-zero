#!/bin/sh
# install.sh — the one-line installer for Alter Zero (docs/distribution/release.md).
#
#   curl -fsSL https://raw.githubusercontent.com/linuztx/alter-zero/main/install.sh | sh
#
# Picks the release archive built for this machine (Linux x86_64 or arm64,
# macOS Intel or Apple silicon), verifies its SHA-256 against the checksum
# published beside it, and installs the binary to ~/.local/bin as alter-zero,
# with az beside it: a link, added only where no other program answers to az
# (the Azure CLI's command; docs/distribution/command-name.md). Nothing is
# installed unless the checksum matches and the binary runs. Each step it
# takes is told as a cell, as the app tells a turn, and on a terminal the
# app's status line runs under the cells while a step is under way, with the
# download's bar hung under it (docs/distribution/installer-transcript.md).
#
#   ALTER_ZERO_VERSION=v0.1.0 … | sh              # pin a release (default: the latest)
#   ALTER_ZERO_INSTALL_DIR=/usr/local/bin … | sh   # install somewhere else
#   ALTER_ZERO_INSTALL_AZ=0 … | sh                 # no az (takes back one it added)
#   … | sh -s -- --version v0.1.0 --dir ~/bin --no-az   # the same three, as flags
#   … | sh -s -- --help
#
# POSIX sh only — no arrays, no `local`, no `[[` — so `sh` on macOS (bash 3.2
# in POSIX mode), dash and busybox all run it. Everything is a function and
# the last line calls `main`, so a download cut short executes nothing.
# ALTER_ZERO_INSTALL_BASE_URL points it at a stand-in for github.com; the
# release tooling's selftest uses that to install from a local server.
set -eu

REPO="linuztx/alter-zero"
BIN="alter-zero"
# The short command: a link to $BIN beside it
# (docs/distribution/command-name.md).
SHORT_BIN="az"
BASE_URL="${ALTER_ZERO_INSTALL_BASE_URL:-https://github.com/$REPO}"
GLIBC_FLOOR_MINOR=35

# The crest at rest, the app's default mascot (src/app/mascot.rs): a token a
# cell (`_` blank), nine cells wide.
CREST0='_ ▙ ▄ ▙ ▄ ▟ ▄ ▟'
CREST1='▝ ▜ ▄ █ █ █ ▄ ▛ ▘'
CREST2='_ _ ▘ ▘ _ ▝ ▝'

# ---------------------------------------------------------------------------
# Looks (docs/distribution/installer-transcript.md): colour on a terminal —
# the sixteen for what a colour means, truecolor for the banner gradient where
# the terminal says it has it — the app's glyphs in a UTF-8 locale and ASCII
# outside one, and nothing at all under NO_COLOR or in a pipe. The status line
# is live, repainted in place, only on a terminal it can measure and tick on.
# ---------------------------------------------------------------------------
setup_looks() {
	esc=$(printf '\033')
	cr=$(printf '\r')
	nl='
'
	bold='' dim='' reset='' red='' green='' yellow='' cyan='' light=''
	truecolor=0
	if [ -t 1 ] && [ -z "${NO_COLOR:-}" ] && [ "${TERM:-}" != dumb ]; then
		bold="${esc}[1m" dim="${esc}[2m" reset="${esc}[0m"
		red="${esc}[31m" green="${esc}[32m" yellow="${esc}[33m" cyan="${esc}[36m"
		# The shimmer's light in sixteen colours is the terminal's own
		# foreground: light on a dark ground, dark on a light one.
		light="${esc}[39m"
		case "${COLORTERM:-}" in
		truecolor | 24bit)
			# A terminal that says its ground is light keeps the sixteen.
			case "${COLORFGBG:-}" in
			*';7' | *';15') ;;
			*) truecolor=1 ;;
			esac
			;;
		esac
	fi
	case "${LC_ALL:-${LC_CTYPE:-${LANG:-}}}" in
	*UTF-8* | *utf-8* | *UTF8* | *utf8*) utf8=1 ;;
	*) utf8=0 ;;
	esac
	# Each glyph and its ASCII spelling: `corner` hangs a detail under a cell,
	# `to` is the arrow between a link and what it names, `dot` the separator
	# between facts, `down` leads the count downloaded; `_w` their columns.
	if [ "$utf8" -eq 1 ]; then
		bullet='●' corner='⎿  ' to='→' dot=' · ' ell='…' down='↓ ' ell_w=1 down_w=2
	else
		bullet='*' corner='|_ ' to='->' dot=' - ' ell='...' down='' ell_w=3 down_w=0
	fi
	# What is still to come on the bar: the filled line's own glyph, dim,
	# where there is colour to tell the two apart; a light line where there
	# is none.
	if [ -n "$dim" ]; then track='━'; else track='─'; fi
	# The title dress: bold, washed across the gradient.
	title='Alter Zero'
	if [ -n "$bold" ]; then
		title="$bold" s='Alter Zero' i=0
		while [ -n "$s" ]; do
			grad "$i" 10
			title="$title$g${s%"${s#?}"}"
			s=${s#?}
			i=$((i + 1))
		done
		title="$title$reset"
	fi
	uptime=0
	if [ -r /proc/uptime ] && read -r up _ </proc/uptime; then
		case "$up" in *.[0-9][0-9]) uptime=1 ;; esac
	fi
	# Slow steps run in the background, looked in on every 80 ms, where
	# `sleep` takes a fraction; a strictly POSIX one takes whole seconds.
	tick_s=''
	if sleep 0.01 2>/dev/null; then tick_s=0.08; fi
	live=0 cols=0 lines=0
	if [ -t 1 ] && [ "${TERM:-}" != dumb ] && [ -n "$tick_s" ]; then
		term_size
		if [ "$cols" -ge 50 ] && [ "$lines" -ge 3 ]; then live=1; fi
	fi
	# The columns a live row may take: one short of the edge, so a row never
	# leaves the cursor waiting to wrap.
	room=$((cols - 1))
}

# term_size — the terminal's `lines` and `cols`, 0 where it can't be measured.
# stty reads the terminal on its standard input, which under `curl | sh` is
# the script: it is given standard output, the terminal being drawn on. There
# is no second opinion: tput, seeing no terminal, answers its terminfo's 80
# columns whatever the width, and a row that wraps can't be repainted.
term_size() {
	{ tsize=$(stty size 2>/dev/null) || tsize=''; } <&1
	lines=0 cols=0
	case "$tsize" in
	[1-9]*' '[1-9]*) lines=${tsize% *} cols=${tsize#* } ;;
	esac
	case "$lines" in *[!0-9]*) lines=0 ;; esac
	case "$cols" in *[!0-9]*) cols=0 ;; esac
}

# grad I N — in `g`, the colour of cell I of N across the banner gradient,
# the accent (#89DCEB) to the link blue (#89B4FA) as the app's title wears it,
# and its parts in gr gg gb; the terminal's cyan without truecolor, nothing
# without colour.
grad() {
	if [ "$truecolor" -eq 1 ]; then
		k=0
		if [ "$2" -gt 1 ]; then k=$(($1 * 1000 / ($2 - 1))); fi
		gr=137 gg=$((220 - (40 * k + 500) / 1000)) gb=$((235 + (15 * k + 500) / 1000))
		g="${esc}[38;2;${gr};${gg};${gb}m"
	else
		g=$cyan
	fi
}

# ---------------------------------------------------------------------------
# The banner, and the cells the install settles into under it.
# ---------------------------------------------------------------------------

# art TOKENS [PAD] — in `a`, one row of the crest: a cell a token, `_` blank,
# each block in its column's colour across the gradient; padded to the art's
# nine columns unless PAD is 0.
art() {
	a='' i=0 last=''
	# shellcheck disable=SC2086 # a row is its tokens
	for c in $1; do
		if [ "$c" = _ ]; then
			a="$a "
		else
			grad "$i" 9
			if [ "$g" != "$last" ]; then
				a="$a$g"
				last=$g
			fi
			a="$a$c"
		fi
		i=$((i + 1))
	done
	if [ "${2:-9}" -ne 0 ]; then
		while [ "$i" -lt 9 ]; do
			a="$a "
			i=$((i + 1))
		done
	fi
	if [ -n "$last" ]; then a="$a$reset"; fi
}

# open_banner — the crest at rest, with the title and its line seated beside
# its lower two rows as the app seats a two-row header (docs/screen/header.md),
# or one row outside UTF-8; then, where the status line is live, echo off and
# the cursor hidden until the last cell is written.
open_banner() {
	opened=1
	printf '\n'
	if [ "$utf8" -eq 1 ]; then
		art "$CREST0" 0
		printf '  %s\n' "$a"
		art "$CREST1"
		printf '  %s  %s\n' "$a" "$title"
		art "$CREST2"
		printf '  %s  %sthe one-line installer%s\n' "$a" "$dim" "$reset"
	else
		printf '  %s  %sthe one-line installer%s\n' "$title" "$dim" "$reset"
	fi
	printf '\n'
	if [ "$live" -eq 0 ]; then return 0; fi
	clock
	t0=$now painting=1 cursor_off=1
	# Echo is off while the status line is live: a key typed meanwhile would
	# echo where the cursor waits under it, and an Enter would move the
	# cursor, so every frame after would land a row low. stty is given the
	# terminal on standard output, as term_size gives it.
	{
		if tty_state=$(stty -g 2>/dev/null) && stty -echo 2>/dev/null; then
			tty_quiet=$(stty -g 2>/dev/null) || tty_quiet=''
		else
			tty_state=''
		fi
	} <&1 || tty_state=''
	printf '%s[?25l' "$esc"
	# And the shell's own standard error goes to a file: a key that ends the
	# install ends the program the shell was running too, and dash, bash and
	# busybox each report some such ends there (`Quit`), on a row under the
	# live rows that they don't count. The tools that can fail a step have
	# their errors captured and hung under its cell instead.
	exec 3>&2 2>"$tmp/stderr"
	captured=1
}

# cell SGR VERB [REST] — a step settled into the transcript: two columns in,
# the bullet in SGR (green once done, red where it failed, dim while it is
# under way), VERB bold, then what it did.
cell() {
	if [ -n "${3:-}" ]; then
		commit "  $1$bullet$reset $bold$2$reset $3"
	else
		commit "  $1$bullet$reset $bold$2$reset"
	fi
}

# hang TEXT — TEXT's lines hung under the cell above, dim: the first on the
# corner, the rest under it, as the app hangs a tool's result.
hang() {
	pre="    $dim$corner$reset" rest=$1
	while :; do
		case "$rest" in
		*"$nl"*)
			ln=${rest%%"$nl"*}
			rest=${rest#*"$nl"}
			;;
		*)
			ln=$rest
			rest=''
			;;
		esac
		# A blank line says nothing (gzip opens its complaint on one).
		if [ -n "$ln" ]; then
			printf '%s%s%s%s\n' "$pre" "$dim" "$ln" "$reset"
			pre='       '
		fi
		if [ -z "$rest" ]; then break; fi
	done
}

# ---------------------------------------------------------------------------
# The status line, the app's own (docs/screen/status-indicator.md), and the
# bar hung under it: the live rows, repainted in place while a step runs.
# ---------------------------------------------------------------------------

# put SGR TEXT [COLUMNS] — TEXT onto `r`, the row being built, in SGR; `w`
# counts its columns: ${#TEXT} unless given, which a glyph's must be (dash
# counts bytes).
put() {
	if [ -n "$1" ]; then r="$r$1$2$reset"; else r="$r$2"; fi
	w=$((w + ${3:-${#2}}))
}

# spinner — onto `r`, the app's default spinner, `gravity`
# (docs/screen/spinner.md): a 2 × 2 dot ball hopping along a braille track
# eight cells long, four hops to a 2.4 s round trip, in the banner gradient by
# where it is, over a dim floor; `|/-\` turning outside UTF-8.
spinner() {
	ms=$((now - t0))
	if [ "$utf8" -eq 0 ]; then
		case $((ms / 100 % 4)) in
		0) c='|' ;;
		1) c='/' ;;
		2) c='-' ;;
		*) c=\\ ;;
		esac
		put "$bold$cyan" "$c"
		return 0
	fi
	# ui::wrap::ping_pong and ui::wrap::hop, in whole milliseconds as the
	# app has them: the ball's left dot column, 0 to 14, and its lift off
	# the floor, 0 to 2 dot rows.
	m=$((ms % 2400))
	if [ $((m * 2)) -gt 2400 ]; then m=$((2400 - m)); fi
	col=$((m * 28 / 2400))
	m=$((ms % 600))
	lift=$(((8 * m * (600 - m) + 180000) / 360000))
	if [ "$lift" -gt 2 ]; then lift=2; fi
	# The cell the ball fills at an even column, or the two it straddles at
	# an odd one, its left half in the cell before and its right in the cell
	# after: each glyph with the floor's dots under the ball's.
	case "$lift" in
	0) whole='⣤' before='⣠' after='⣄' ;;
	1) whole='⣶' before='⣰' after='⣆' ;;
	*) whole='⣛' before='⣘' after='⣃' ;;
	esac
	grad "$col" 15
	ball=$g i=0 last=''
	while [ "$i" -lt 8 ]; do
		g=$ball
		if [ $((col % 2)) -eq 0 ] && [ "$i" -eq $((col / 2)) ]; then
			c=$whole
		elif [ $((col % 2)) -eq 1 ] && [ "$i" -eq $((col / 2)) ]; then
			c=$before
		elif [ $((col % 2)) -eq 1 ] && [ "$i" -eq $((col / 2 + 1)) ]; then
			c=$after
		else
			c='⣀' g=$dim
		fi
		if [ "$g" != "$last" ]; then
			r="$r$reset$g"
			last=$g
		fi
		r="$r$c"
		i=$((i + 1))
	done
	if [ -n "$last" ]; then r="$r$reset"; fi
	w=$((w + 8))
}

# verb WORD — onto `r`, WORD and the ellipsis, bold, with the app's shimmer:
# a band of light crossing it every two seconds over the banner gradient, in
# truecolor a raised cosine five columns either side of its crest; amber and
# still while the download is stalled.
verb() {
	n=$((${#1} + ell_w))
	if [ -z "$bold" ]; then
		r="$r$1$ell" w=$((w + n))
		return 0
	fi
	pos=$(((now - t0) % 2000 * (n + 20) / 2000))
	r="$r$bold" s=$1 i=0 last=''
	while :; do
		if [ -n "$s" ]; then
			c=${s%"${s#?}"}
			s=${s#?}
		elif [ "$i" -lt "$n" ]; then
			if [ "$utf8" -eq 1 ]; then c=$ell; else c=.; fi
		else
			break
		fi
		d=$((i + 10 - pos))
		if [ "$d" -lt 0 ]; then d=$((-d)); fi
		if [ "$stalled" -eq 1 ]; then
			g=$yellow
		elif [ "$truecolor" -eq 1 ]; then
			grad "$i" "$n"
			# The blend toward the text colour (#CDD6F4), in thousandths:
			# 0.9 × (1 + cos(π·d/5)) / 2, d columns from the crest.
			case "$d" in
			0) k=900 ;;
			1) k=814 ;;
			2) k=589 ;;
			3) k=311 ;;
			4) k=86 ;;
			*) k=0 ;;
			esac
			if [ "$k" -gt 0 ]; then
				g="${esc}[38;2;$((gr + (205 - gr) * k / 1000));$((gg + (214 - gg) * k / 1000));$((gb + (244 - gb) * k / 1000))m"
			fi
		elif [ "$d" -le 2 ]; then
			g=$light
		else
			g=$cyan
		fi
		if [ "$g" != "$last" ]; then
			r="$r$g"
			last=$g
		fi
		r="$r$c"
		i=$((i + 1))
	done
	r="$r$reset" w=$((w + n))
}

# count — in `h`, how much of the archive is here: `4.8 of 9.4 MB`, the units
# following the total; what has come (`2.1 MB`) without one; nothing before a
# byte or a total.
count() {
	if [ "$total" -ge 1048576 ]; then
		tenths $(((got * 10 + 524288) / 1048576))
		h0=$h
		tenths $(((total * 10 + 524288) / 1048576))
		h="$h0 of $h MB"
	elif [ "$total" -ge 1024 ]; then
		h="$((got / 1024)) of $((total / 1024)) KB"
	elif [ "$total" -gt 0 ]; then
		h="$got of $total B"
	elif [ "$got" -gt 0 ]; then
		human "$got"
	else
		h=''
	fi
}

# status VERB — in `r`, the status line: the spinner, VERB shimmering and,
# while the archive downloads, its facts in parentheses — how long, how much,
# how fast and how long is left, or the stall in amber — giving up whole
# facts where the row is short, the least needed first: the time left, the
# speed, the clock, and while stalled the count.
status() {
	r='  ' w=2
	spinner
	r="$r " w=$((w + 1))
	verb "$1"
	if [ "$phase" != download ]; then return 0; fi
	fc='' fs='' fl='' fx=''
	if [ $((now - dl_t)) -ge 1000 ]; then
		secs $(((now - dl_t) / 1000))
		fc=$h
	fi
	count
	fm=$h
	if [ "$stalled" -eq 1 ]; then
		secs $(((now - grew) / 1000))
		fx="stalled for $h"
	elif [ "$speed" -gt 0 ]; then
		human "$speed"
		fs="$h/s"
		if [ "$total" -gt "$got" ]; then
			secs $(((total - got + speed - 1) / speed))
			fl="$h left"
		fi
	fi
	for drop in none left speed clock count; do
		case "$drop" in
		left) fl='' ;;
		speed) fs='' ;;
		clock) fc='' ;;
		count) if [ -n "$fx" ]; then fm=''; fi ;;
		esac
		fw=0 nf=0
		for f in "$fc" "$fm" "$fs" "$fl" "$fx"; do
			if [ -n "$f" ]; then fw=$((fw + ${#f})) nf=$((nf + 1)); fi
		done
		if [ -n "$fm" ]; then fw=$((fw + down_w)); fi
		# Each fact's separator, and the parentheses.
		fw=$((fw + 3 * nf))
		if [ $((w + fw)) -le "$room" ]; then break; fi
	done
	if [ "$nf" -eq 0 ] || [ $((w + fw)) -gt "$room" ]; then return 0; fi
	r="$r$dim (" sep=''
	if [ -n "$fc" ]; then r="$r$fc" sep=$dot; fi
	if [ -n "$fm" ]; then r="$r$sep$down$fm" sep=$dot; fi
	if [ -n "$fs" ]; then r="$r$sep$fs" sep=$dot; fi
	if [ -n "$fl" ]; then r="$r$sep$fl" sep=$dot; fi
	if [ -n "$fx" ]; then r="$r$sep$reset$yellow$fx$reset$dim"; fi
	r="$r)$reset" w=$((w + fw))
}

# bar CELLS — onto `r`, how much of the total is here, CELLS wide and moving
# in half cells: a heavy line across the gradient up to a half cell, over the
# track, dim, for what is still to come; [===>   ] outside UTF-8.
bar() {
	if [ "$utf8" -eq 1 ]; then
		n=$(((got * $1 * 4 + total) / (2 * total)))
		if [ "$n" -gt $(($1 * 2)) ]; then n=$(($1 * 2)); fi
		i=0 last=''
		while [ "$i" -lt "$1" ]; do
			if [ $((i * 2 + 1)) -lt "$n" ]; then
				grad "$i" "$1"
				c='━'
			elif [ $((i * 2 + 1)) -eq "$n" ]; then
				grad "$i" "$1"
				c='╸'
			else
				g=$dim c=$track
			fi
			if [ "$g" != "$last" ]; then
				r="$r$reset$g"
				last=$g
			fi
			r="$r$c"
			i=$((i + 1))
		done
		if [ -n "$last" ]; then r="$r$reset"; fi
	else
		inner=$(($1 - 2))
		n=$(((got * inner * 2 + total) / (2 * total)))
		if [ "$n" -gt "$inner" ]; then n=$inner; fi
		r="$r${dim}[$reset$cyan" i=0
		while [ "$i" -lt "$n" ]; do
			r="$r="
			i=$((i + 1))
		done
		if [ "$i" -lt "$inner" ]; then
			r="$r>"
			i=$((i + 1))
		fi
		while [ "$i" -lt "$inner" ]; do
			r="$r "
			i=$((i + 1))
		done
		r="$r$reset$dim]$reset"
	fi
	w=$((w + $1))
}

# hangbar — in `r`, the row hung under the status line while the archive
# downloads: the corner, the bar (50 cells, fewer to fit) and the share
# downloaded, a whole percent rounded down.
hangbar() {
	r="    $dim$corner$reset" w=7
	bw=$((room - 13))
	if [ "$bw" -gt 50 ]; then bw=50; fi
	bar "$bw"
	pc=$((got * 100 / total))
	if [ "$pc" -gt 100 ]; then pc=100; fi
	case "$pc" in
	?) pc="  $pc" ;;
	??) pc=" $pc" ;;
	esac
	r="$r  $pc%" w=$((w + 6))
}

# region — in `q` the live rows, each written over the last frame's and
# cleared to its end, and in `rows_n` how many: the status line while a step
# is under way, and the bar under it while the archive downloads and its size
# is known.
region() {
	q='' rows_n=0
	case "$phase" in
	resolve) status 'Resolving the latest release' ;;
	download) status Downloading ;;
	verify) status Verifying ;;
	install) status Installing ;;
	*) return 0 ;;
	esac
	q="$cr$r${esc}[K$nl" rows_n=1
	if [ "$phase" = download ] && [ "$total" -gt 0 ]; then
		hangbar
		q="$q$cr$r${esc}[K$nl" rows_n=2
	fi
}

# paint — the live rows redrawn in place: up to the status line, each row
# rewritten, then everything under them cleared, in one synchronized update
# that a terminal not knowing it ignores.
paint() {
	if [ "$painting" -eq 0 ]; then return 0; fi
	clock
	region
	up=''
	if [ "$drawn" -gt 0 ]; then up="${esc}[${drawn}A"; fi
	printf '%s[?2026h%s%s%s[J%s[?2026l' "$esc" "$up" "$q" "$esc" "$esc"
	drawn=$rows_n
}

# commit CELL — CELL into the transcript, where it stays. Where the status
# line is live, in the same update as the live rows: up to them, the screen
# cleared from there, the cell, and the live rows again under it, so a step's
# cell takes the place of its status line with no frame between.
commit() {
	if [ "$painting" -eq 0 ]; then
		printf '%s\n' "$1"
		return 0
	fi
	clock
	region
	up=''
	if [ "$drawn" -gt 0 ]; then up="${esc}[${drawn}A"; fi
	printf '%s[?2026h%s%s%s[J%s\n%s%s[J%s[?2026l' "$esc" "$up" "$cr" "$esc" "$1" "$q" "$esc" "$esc"
	drawn=$rows_n
}

# finish_live — the status line is gone for good; standard error, the cursor
# and echo come back.
finish_live() {
	if [ "$captured" -eq 1 ]; then
		captured=0
		exec 2>&3 3>&-
	fi
	painting=0
	if [ "$cursor_off" -eq 1 ]; then
		printf '%s[?25h' "$esc"
		cursor_off=0
	fi
	restore_tty
}

# restore_tty — the terminal's settings as the installer found them, if they
# are still as it left them: under `alter-zero update`, Ctrl+C ends the
# parent at once, and its shell may have taken the terminal back, with its
# own settings, before this runs.
restore_tty() {
	if [ -n "${tty_state:-}" ]; then
		{
			tty_now=$(stty -g 2>/dev/null) || tty_now=''
			if [ -z "$tty_quiet" ] || [ "$tty_now" = "$tty_quiet" ]; then
				stty "$tty_state" 2>/dev/null || :
			fi
		} <&1 || :
		tty_state=''
	fi
}

# checksum_mismatch — the checksum failure: a red cell naming the archive,
# with the published and the computed sum hung under it — cut as the Verified
# cell cuts one where the status line is live, so the eye can set them side by
# side, and whole on standard error otherwise, for a log read later.
checksum_mismatch() {
	if [ "$painting" -eq 1 ]; then
		short_hash "$expected" 12 8
		pub=$h
		short_hash "$actual" 12 8
		comp=$h
	else
		pub=$expected comp=$actual
	fi
	sums="    $dim${corner}published$reset $pub$nl       ${dim}computed$reset  $comp$nl       ${dim}The download is corrupt or was tampered with. Nothing was installed.$reset"
	if [ "$painting" -eq 1 ]; then
		phase=failed
		cell "$red" 'Checksum mismatch' "for $asset.tar.gz"
		printf '%s\n' "$sums"
		finish_live
		printf '\n'
	else
		{
			printf '  %s%s%s %sChecksum mismatch%s for %s.tar.gz\n' "$red" "$bullet" "$reset" "$bold" "$reset" "$asset"
			printf '%s\n\n' "$sums"
		} >&2
	fi
	exit 1
}

# ---------------------------------------------------------------------------
# Time, and work in the background: `sh` has no threads, so a slow step runs
# as a job and the status line ticks until it is gone.
# ---------------------------------------------------------------------------

# clock — `now`, in milliseconds: /proc/uptime where there is one (10 ms
# steps, read by a builtin), else the ticks counted.
clock() {
	if [ "$uptime" -eq 1 ]; then
		read -r up _ </proc/uptime || up=0.00
		now=$((${up%.*} * 1000 + 1${up#*.}0 - 1000))
	else
		now=$((ticks * 80))
	fi
}

# tick — one frame: the clock, the download's numbers, a repaint where the
# status line is live, then 80 ms of sleep.
tick() {
	clock
	if [ "$phase" = download ]; then sample; fi
	paint
	sleep "$tick_s"
	ticks=$((ticks + 1))
}

# bg OUT ERR COMMAND… — COMMAND with its output in OUT and its errors in ERR,
# in the background while the status line ticks (in the foreground where
# `sleep` can't tick); its exit status in `st`. A job is gone from `kill -0`
# once the shell has reaped it, which every `sh` does while the loop sleeps,
# and `wait` still hands back its status.
bg() {
	out=$1 err=$2
	shift 2
	st=0
	if [ -z "$tick_s" ]; then
		"$@" >"$out" 2>"$err" || st=$?
		return 0
	fi
	"$@" >"$out" 2>"$err" &
	job=$!
	while kill -0 "$job" 2>/dev/null; do tick; done
	wait "$job" || st=$?
	job=''
}

# sample — the archive's progress: bytes so far, the total (once its headers
# are in), the speed over the last whole second or more, and whether no byte
# has come for two seconds.
sample() {
	got=$(wc -c 2>/dev/null <"$archive") || got=0
	got=${got##* }
	case "$got" in '' | *[!0-9]*) got=0 ;; esac
	if [ "$total" -eq 0 ] && [ "$headed" -eq 0 ]; then
		length=$(total_of "$hdrs") || length=''
		case "$length" in
		'') ;;
		-) if [ "$got" -gt 0 ]; then headed=1; fi ;;
		*) total=$length headed=1 ;;
		esac
	fi
	if [ "$got" -gt "$seen" ]; then seen=$got grew=$now; fi
	if [ $((now - win_t)) -ge 1000 ]; then
		speed=$(((got - win_b) * 1000 / (now - win_t)))
		win_t=$now win_b=$got
	fi
	stalled=0
	if [ $((now - grew)) -ge 2000 ]; then stalled=1; fi
}

# total_of HEADERS — the Content-Length of the last 2xx response in a header
# dump, `-` where it has none, nothing before there is one: the redirect from
# github.com comes first, with a length of 0.
total_of() {
	awk '$1 ~ /^HTTP\// { code = $2; len = "" } tolower($1) == "content-length:" { len = $2 + 0 } END { if (code ~ /^2/) print (len == "" ? "-" : len) }' "$1" 2>/dev/null
}

# ---------------------------------------------------------------------------
# Words and numbers, as the app says them.
# ---------------------------------------------------------------------------

# human BYTES — in `h`: 9.4 MB, to one decimal from a mebibyte; whole KB from
# a kibibyte; else bytes.
human() {
	if [ "$1" -ge 1048576 ]; then
		tenths $((($1 * 10 + 524288) / 1048576))
		h="$h MB"
	elif [ "$1" -ge 1024 ]; then
		h="$(($1 / 1024)) KB"
	else
		h="$1 B"
	fi
}

# tenths N — in `h`, N tenths as a decimal: 94 is 9.4.
tenths() {
	if [ "$1" -lt 10 ]; then h="0.$1"; else h="$(($1 / 10)).$(($1 % 10))"; fi
}

# secs N — in `h`, N seconds as the app says a duration: 45s, 1m 5s.
secs() {
	if [ "$1" -lt 60 ]; then h="${1}s"; else h="$(($1 / 60))m $(($1 % 60))s"; fi
}

# took MS — in `h`, how long MS milliseconds took, in whole seconds, 1s at least.
took() {
	n=$((($1 + 500) / 1000))
	if [ "$n" -lt 1 ]; then n=1; fi
	secs "$n"
}

# short_hash HASH HEAD TAIL — in `h`, HASH's first HEAD and last TAIL digits
# with the ellipsis between.
short_hash() {
	hs_rest=$1 hs_front='' hs_n=0
	while [ "$hs_n" -lt "$2" ]; do
		hs_front="$hs_front${hs_rest%"${hs_rest#?}"}"
		hs_rest=${hs_rest#?}
		hs_n=$((hs_n + 1))
	done
	hs_back=$1 hs_n=${#1}
	while [ "$hs_n" -gt "$3" ]; do
		hs_back=${hs_back#?}
		hs_n=$((hs_n - 1))
	done
	h="$hs_front$ell$hs_back"
}

# sentence TEXT — in `h`, TEXT with its first letter capitalized.
sentence() {
	h=$1
	case "$1" in
	[abcdefghijklmnopqrstuvwxyz]*) h="$(printf '%s' "${1%"${1#?}"}" | tr '[:lower:]' '[:upper:]')${1#?}" ;;
	esac
}

# note TEXT — something worth knowing that isn't a failure, on a yellow `!`
# where a cell has its bullet. Every note comes once the last cell is
# written: nothing else may print while the status line is live.
note() {
	printf '  %s!%s %s\n' "$yellow" "$reset" "$1"
}

# fail WHAT [WHY] — the one exit that is not success; nothing has been
# installed when it fires, and it says so: a cell with a red bullet, WHAT in
# sentence case, with WHY and `Nothing was installed.` hung under it — in the
# status line's place where it is live, else on standard error.
fail() {
	sentence "$1"
	why='Nothing was installed.'
	if [ -n "${2:-}" ]; then why="$2$nl$why"; fi
	if [ "${painting:-0}" -eq 1 ]; then
		phase=failed
		cell "$red" "$h"
		hang "$why"
		finish_live
		printf '\n'
		exit 1
	fi
	{
		if [ "${opened:-0}" -eq 0 ]; then printf '\n'; fi
		printf '  %s%s%s %s%s%s\n' "$red" "$bullet" "$reset" "$bold" "$h" "$reset"
		hang "$why"
		printf '\n'
	} >&2
	exit 1
}

# cleanup — every way out: stop a fetch still running, show the cursor, put
# echo back, remove the temp directory. A way out no step planned while the
# status line is live, as `set -e` takes, shows what the shell said meanwhile
# under the live rows.
cleanup() {
	if [ -n "${job:-}" ]; then kill "$job" 2>/dev/null || :; fi
	if [ "${captured:-0}" -eq 1 ]; then
		captured=0
		exec 2>&3 3>&-
		printf '\n'
		cat "$tmp/stderr" >&2 || :
	fi
	if [ "${cursor_off:-0}" -eq 1 ]; then printf '%s[?25h' "$esc"; fi
	restore_tty
	if [ -n "${tmp:-}" ]; then rm -rf "$tmp"; fi
}

# interrupted STATUS — Ctrl+C, Ctrl+\, TERM or HUP: a red Cancelled cell in
# the status line's place, over what was done, then out with STATUS. The EXIT
# trap stops the fetch, which ignores Ctrl+C and Ctrl+\ as every background
# job of a script does.
interrupted() {
	trap '' INT QUIT TERM HUP
	if [ "$placed" -eq 0 ]; then why='Nothing was installed.'; else why="$shown is in place"; fi
	if [ "$painting" -eq 1 ]; then
		phase=cancelled
		cell "$red" Cancelled
		hang "$why"
		finish_live
		printf '\n'
	elif [ "$opened" -eq 1 ]; then
		{
			printf '\n  %s%s%s %sCancelled%s\n' "$red" "$bullet" "$reset" "$bold" "$reset"
			hang "$why"
			printf '\n'
		} >&2
	fi
	exit "$1"
}

usage() {
	if [ -f "$0" ]; then
		sed -n '2,/^set -eu/p' "$0" | sed '$d' | sed 's/^# \{0,1\}//'
	else
		printf 'usage: curl -fsSL https://raw.githubusercontent.com/%s/main/install.sh | sh -s -- [--version vX.Y.Z] [--dir DIR] [--no-az]\n' "$REPO"
	fi
}

# ---------------------------------------------------------------------------
# The machine: OS and CPU to a Rust target triple, plus the two things that
# make a Linux download useless — musl, and a glibc older than the build's.
# ---------------------------------------------------------------------------
detect_target() {
	os=$(uname -s 2>/dev/null || echo unknown)
	cpu=$(uname -m 2>/dev/null || echo unknown)
	case "$cpu" in
	x86_64 | amd64) cpu=x86_64 ;;
	aarch64 | arm64) cpu=aarch64 ;;
	*) fail "unsupported CPU: $cpu" "Alter Zero ships for x86_64 and arm64." ;;
	esac
	case "$os" in
	Linux)
		target="$cpu-unknown-linux-gnu"
		platform="Linux $cpu"
		if command -v ldd >/dev/null 2>&1; then
			ldd_out=$(ldd --version 2>&1 || true)
			case "$ldd_out" in
			*musl*) fail "this Linux uses musl, and the release build needs glibc" "Build from source instead: https://github.com/$REPO#build-from-source" ;;
			esac
			glibc=$(printf '%s\n' "$ldd_out" | sed -n '1s/.*[^0-9.]\([0-9][0-9]*\.[0-9][0-9]*\).*/\1/p')
			if [ -n "$glibc" ]; then
				major=${glibc%%.*}
				minor=${glibc#*.}
				minor=${minor%%.*}
				if [ "$major" -eq 2 ] && [ "$minor" -lt "$GLIBC_FLOOR_MINOR" ]; then
					fail "glibc $glibc is older than the 2.$GLIBC_FLOOR_MINOR the release build needs" "Build from source instead: https://github.com/$REPO#build-from-source"
				fi
				platform="$platform${dot}glibc $glibc"
			fi
		fi
		;;
	Darwin)
		target="$cpu-apple-darwin"
		if [ "$cpu" = aarch64 ]; then platform="macOS Apple silicon"; else platform="macOS Intel"; fi
		;;
	MINGW* | MSYS* | CYGWIN* | Windows_NT)
		fail "This installer does not run on native Windows" "Use the PowerShell installer: https://github.com/$REPO/blob/main/docs/guides/installation.md#install-on-windows. Or run this installer inside WSL."
		;;
	*) fail "unsupported operating system: $os" "Alter Zero ships for Linux and macOS." ;;
	esac
}

# ---------------------------------------------------------------------------
# The network: curl, or wget where curl is missing.
# ---------------------------------------------------------------------------
need_tools() {
	if command -v curl >/dev/null 2>&1; then
		fetcher=curl
	elif command -v wget >/dev/null 2>&1; then
		fetcher=wget
	else
		fail "neither curl nor wget is installed" "Install one and run this again."
	fi
	command -v tar >/dev/null 2>&1 || fail "tar is not installed"
	if command -v sha256sum >/dev/null 2>&1; then
		hasher=sha256sum
	elif command -v shasum >/dev/null 2>&1; then
		hasher=shasum
	elif command -v openssl >/dev/null 2>&1; then
		hasher=openssl
	else
		fail "no SHA-256 tool found" "Install sha256sum, shasum or openssl."
	fi
}

# resolve_latest — `tag`, the release the repository's "latest release"
# redirect points at, read off the redirect itself with either fetcher, never
# GitHub's API: the API is rate-limited per address (a shared NAT or a CI
# runner spends its hour's allowance fast) and knows nothing of
# ALTER_ZERO_INSTALL_BASE_URL, so a fork asking it would be handed this
# repository's newest tag.
resolve_latest() {
	final=''
	if [ "$fetcher" = curl ]; then
		bg "$tmp/latest" "$tmp/err" curl -fsSLI -o /dev/null -w '%{url_effective}' "$BASE_URL/releases/latest"
		if [ "$st" -eq 0 ]; then read -r final <"$tmp/latest" || :; fi
	else
		# -S prints each hop's headers on stderr; the last Location is where
		# the chain ended. GitHub sends it absolute and a stand-in may send it
		# relative, so only the last path component is read, as with curl.
		bg /dev/null "$tmp/latest" wget -q -S --spider --max-redirect=10 "$BASE_URL/releases/latest"
		final=$(awk 'tolower($1) == "location:" { url = $2 } END { print url }' "$tmp/latest") || final=''
	fi
	[ -n "$final" ] || fail "could not reach $BASE_URL/releases/latest" "Check your connection, or pin a release with ALTER_ZERO_VERSION=vX.Y.Z."
	tag=${final##*/}
	case "$tag" in v[0-9]*) ;; *) fail "could not work out the latest release" "The redirect ended at '$tag'. Pin one with ALTER_ZERO_VERSION=vX.Y.Z." ;; esac
}

# download — the archive into $archive, and the headers its total is read
# from; how long it took in `dl_ms` and its size in `got`.
download() {
	got=0 total=0 seen=0 speed=0 stalled=0 headed=0
	hdrs="$tmp/headers"
	: >"$archive"
	: >"$hdrs"
	clock
	dl_t=$now grew=$now win_t=$now win_b=0
	if [ "$fetcher" = curl ]; then
		# -N: each piece reaches the file as it arrives, for the progress.
		bg /dev/null "$tmp/err" curl -fsSL -N -D "$hdrs" -o "$archive" "$url"
	else
		bg /dev/null "$hdrs" wget -q -S -O "$archive" "$url"
	fi
	[ "$st" -eq 0 ] || fail "no release asset for $target at $tag" "Looked for $url"
	clock
	dl_ms=$((now - dl_t))
	got=$(wc -c <"$archive")
	got=${got##* }
}

sha256_of() {
	case "$hasher" in
	sha256sum) sha256sum "$1" | awk '{ print $1 }' ;;
	shasum) shasum -a 256 "$1" | awk '{ print $1 }' ;;
	openssl) openssl dgst -sha256 "$1" | awk '{ print $NF }' ;;
	esac
}

# ~-shorten a path for display.
pretty() {
	case "$1" in
	"$HOME"/*) printf '~%s\n' "${1#"$HOME"}" ;;
	*) printf '%s\n' "$1" ;;
	esac
}

# falsy VALUE — whether VALUE turns a switch off: 0, false, no or off, in any
# case, with spaces around. The grammar every ALTER_ZERO_* on/off variable
# uses, so ALTER_ZERO_INSTALL_AZ=false means what it does to the app's own.
falsy() {
	case "$(printf '%s' "$1" | sed 's/^[[:space:]]*//; s/[[:space:]]*$//' | tr '[:upper:]' '[:lower:]')" in
	0 | false | no | off) return 0 ;;
	*) return 1 ;;
	esac
}

# is_alter_zero_link PATH — whether PATH is a link to an alter-zero: the
# installer's own (`alter-zero`, or the absolute path beside it) or another
# install's, not another program.
is_alter_zero_link() {
	case "$(readlink "$1" 2>/dev/null || true)" in
	"$BIN" | */"$BIN") return 0 ;;
	*) return 1 ;;
	esac
}

# link_short DIR — put az in DIR as a link to the alter-zero beside it, and
# say in `short` how that went: linked, kept (that link was there already,
# even where an az has come onto PATH since: main says which of the two
# runs), taken (another program answers to az, at `short_other`), failed, or off
# (ALTER_ZERO_INSTALL_AZ off / --no-az, which takes back that link and leaves
# anything else alone). Never over a file or another link — one to a build
# of your own included — and never while another az is on PATH: there the
# link would shadow it, or be shadowed by it. An az on PATH that is a link to
# an alter-zero is another install's, not another program.
link_short() {
	short_path="$1/$SHORT_BIN"
	short_other=""
	own=0
	if [ -L "$short_path" ]; then
		case "$(readlink "$short_path" 2>/dev/null)" in
		"$BIN" | "$1/$BIN") own=1 ;;
		esac
	fi
	if [ "$own" -eq 1 ]; then
		if [ "$want_short" = 0 ]; then
			rm -f "$short_path" 2>/dev/null || true
			short=off
		else
			short=kept
		fi
		return 0
	fi
	if [ "$want_short" = 0 ]; then
		short=off
		return 0
	fi
	if [ -e "$short_path" ] || [ -L "$short_path" ]; then
		short=taken short_other="$short_path"
		return 0
	fi
	found=$(command -v "$SHORT_BIN" 2>/dev/null || true)
	if [ -n "$found" ] && ! is_alter_zero_link "$found"; then
		short=taken short_other="$found"
		return 0
	fi
	if ln -s "$BIN" "$short_path" 2>/dev/null; then
		short=linked
	else
		short=failed
	fi
}

# hidden_short — the first az on PATH that is not a link to an alter-zero:
# the one an az link that comes before it hides. Absolute entries only;
# prints nothing when there is none.
hidden_short() {
	printf '%s\n' "$PATH" | tr ':' '\n' | while IFS= read -r entry; do
		case "$entry" in
		/*) ;;
		*) continue ;;
		esac
		candidate="$entry/$SHORT_BIN"
		if [ -f "$candidate" ] && [ -x "$candidate" ] && ! is_alter_zero_link "$candidate"; then
			printf '%s\n' "$candidate"
			break
		fi
	done
}

# ---------------------------------------------------------------------------
main() {
	# Before the options: a bad one ends in `fail`, which needs the looks.
	setup_looks
	want="${ALTER_ZERO_VERSION:-}"
	dir="${ALTER_ZERO_INSTALL_DIR:-$HOME/.local/bin}"
	want_short=1
	if falsy "${ALTER_ZERO_INSTALL_AZ:-}"; then want_short=0; fi
	while [ $# -gt 0 ]; do
		case "$1" in
		--version | -v)
			[ $# -ge 2 ] || fail "--version needs a value, like v0.1.0"
			want="$2"
			shift 2
			;;
		--version=*) want="${1#--version=}"; shift ;;
		--dir | -d)
			[ $# -ge 2 ] || fail "--dir needs a directory"
			dir="$2"
			shift 2
			;;
		--dir=*) dir="${1#--dir=}"; shift ;;
		--no-az) want_short=0; shift ;;
		-h | --help)
			usage
			exit 0
			;;
		*) fail "unknown option: $1" "Try --help." ;;
		esac
	done

	# The transcript's state: the step under way, what the status line says
	# of it, and what has happened that a way out must undo or report.
	phase=start tag='' expected='' actual='' previous='' size='' short=''
	ticks=0 drawn=0 now=0 t0=0 dl_t=0 grew=0
	got=0 total=0 speed=0 stalled=0
	job='' tmp='' placed=0 opened=0 painting=0 cursor_off=0 captured=0 tty_state='' tty_quiet=''
	shown=$(pretty "$dir/$BIN")
	trap cleanup EXIT
	trap 'interrupted 130' INT
	trap 'interrupted 131' QUIT
	trap 'interrupted 143' TERM
	trap 'interrupted 129' HUP
	tmp=$(mktemp -d 2>/dev/null || mktemp -d -t alter-zero)

	open_banner
	need_tools
	detect_target
	cell "$green" Detected "$platform $dim($target)$reset"

	if [ -n "$want" ]; then
		case "$want" in v*) tag="$want" ;; *) tag="v$want" ;; esac
		how="pinned"
	else
		phase=resolve
		paint
		resolve_latest
		how="latest"
	fi
	version="${tag#v}"
	asset="$BIN-$tag-$target"
	archive="$tmp/$asset.tar.gz"
	url="$BASE_URL/releases/download/$tag/$asset.tar.gz"
	# The status line under the Resolved cell already says Downloading, its
	# clock started from here.
	clock
	phase=download dl_t=$now
	cell "$green" Resolved "$tag$dim$dot$how$reset"
	if [ "$live" -eq 0 ]; then cell "$dim" Downloading "$asset.tar.gz$ell"; fi
	download
	human "$got"
	size=$h
	if [ "$uptime" -eq 1 ] || [ -n "$tick_s" ]; then
		took "$dl_ms"
		size="$size in $h"
	fi
	phase=verify
	cell "$green" Downloaded "$BIN $tag $dim($size)$reset"

	# SHA256SUMS covers every archive in the release — one published file
	# rather than one beside each asset, which is what the release page
	# lists and `sha256sum -c` reads.
	sums="$tmp/SHA256SUMS"
	sums_url="$BASE_URL/releases/download/$tag/SHA256SUMS"
	if [ "$fetcher" = curl ]; then
		bg /dev/null "$tmp/err" curl -fsSL -o "$sums" "$sums_url"
	else
		bg /dev/null "$tmp/err" wget -q -O "$sums" "$sums_url"
	fi
	[ "$st" -eq 0 ] || fail "the checksum file for this release is missing" "Refusing to install an unverified download. Looked for $sums_url"

	expected=$(awk -v name="$asset.tar.gz" '$2 == name { print $1; exit }' "$sums")
	[ -n "$expected" ] || fail "SHA256SUMS does not list $asset.tar.gz" "Refusing to install an unverified download. It lists: $(awk '{ print $2 }' "$sums" | paste -sd ' ' - | cut -c1-160)"
	case "$expected" in
	[0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f]*) ;;
	*) fail "the published checksum file is malformed" "SHA256SUMS reads: $(head -c 80 "$sums")" ;;
	esac
	[ "${#expected}" -eq 64 ] || fail "the published checksum file is malformed" "Expected 64 hex digits, got ${#expected}."
	actual=$(sha256_of "$archive")
	if [ "$actual" != "$expected" ]; then checksum_mismatch; fi
	short_hash "$expected" 12 8
	phase=install
	cell "$green" Verified "${dim}sha256$reset $h$dim matches the published value$reset"

	tar -xzf "$archive" -C "$tmp" 2>"$tmp/err" || fail "could not extract $asset.tar.gz" "$(cat "$tmp/err")"
	src="$tmp/$asset/$BIN"
	[ -f "$src" ] || fail "the archive does not contain $asset/$BIN"

	if command -v "$BIN" >/dev/null 2>&1; then
		previous=$("$BIN" --version 2>/dev/null | awk '{ print $2 }') || previous=""
	fi

	mkdir -p "$dir" 2>/dev/null || fail "cannot create $(pretty "$dir")" "Pick another place: ALTER_ZERO_INSTALL_DIR=\$HOME/bin"
	[ -w "$dir" ] || fail "$(pretty "$dir") is not writable" "Pick a directory you own: ALTER_ZERO_INSTALL_DIR=\$HOME/bin"
	# Land beside the old binary, then move over it: a running alter-zero
	# keeps its mapped file and the new one appears whole, never half-written.
	staged="$dir/.$BIN.$$"
	if ! { cp "$src" "$staged" && chmod 755 "$staged" && mv -f "$staged" "$dir/$BIN"; } 2>"$tmp/err"; then
		rm -f "$staged"
		fail "could not write $shown" "$(cat "$tmp/err")"
	fi
	placed=1

	reported=$("$dir/$BIN" --version 2>&1) || fail "the installed binary did not run" "$reported"
	link_short "$dir"
	phase=finished
	if [ -n "$previous" ] && [ "$previous" != "$version" ]; then
		cell "$green" Installed "$shown$dim${dot}upgraded from $previous$reset"
	else
		cell "$green" Installed "$shown"
	fi
	case "$short" in
	linked | kept) cell "$green" Linked "$(pretty "$short_path") $to $BIN" ;;
	esac
	finish_live
	# Notes wait for the last cell: nothing else may print while the status
	# line is live.
	case "$reported" in
	"$BIN $version") ;;
	*) note "the binary reports '$reported', expected '$BIN $version'" ;;
	esac
	start="$BIN"
	gone="$shown"
	case "$short" in
	linked | kept)
		gone="$gone $(pretty "$short_path")"
		# Suggest az only where it starts an alter-zero. An az that came after
		# the link (the Azure CLI, installed later) either runs first, or is
		# the one the link hides: say which, and how to give the name back.
		first=$(command -v "$SHORT_BIN" 2>/dev/null || true)
		if [ -z "$first" ]; then
			start="$SHORT_BIN"
		elif is_alter_zero_link "$first"; then
			start="$SHORT_BIN"
			hidden=$(hidden_short)
			if [ -n "$hidden" ]; then
				note "this link hides $(pretty "$hidden"), later on your PATH: rm $(pretty "$short_path") to run that $SHORT_BIN instead"
			fi
		else
			note "$SHORT_BIN runs $(pretty "$first") here: it comes first on your PATH"
		fi
		;;
	taken) note "$SHORT_BIN is already another program, $(pretty "$short_other"), so it was left alone" ;;
	failed) note "could not link $(pretty "$short_path") to $BIN" ;;
	esac

	printf '\n'
	printf '  %sAlter Zero %s is ready.%s Start it with\n\n' "$bold" "$tag" "$reset"
	printf '      %s%s%s\n\n' "$bold$cyan" "$start" "$reset"
	printf '  then %s/login%s to connect a provider and %s/model%s to choose a model.\n' "$cyan" "$reset" "$cyan" "$reset"
	case ":$PATH:" in
	*":$dir:"*) ;;
	*)
		printf '\n'
		note "$(pretty "$dir") is not on your PATH. Add it to your shell's startup file:"
		case "$(basename "${SHELL:-sh}")" in
		zsh) rc=".zshrc" ;;
		bash) if [ "$os" = Darwin ]; then rc=".bash_profile"; else rc=".bashrc"; fi ;;
		fish) rc="" ;;
		*) rc=".profile" ;;
		esac
		if [ -n "$rc" ]; then
			printf "    %secho 'export PATH=\"%s:\$PATH\"' >> ~/%s%s\n" "$cyan" "$(pretty "$dir" | sed "s|^~|\\\$HOME|")" "$rc" "$reset"
		else
			printf '    %sfish_add_path %s%s\n' "$cyan" "$dir" "$reset"
		fi
		;;
	esac
	printf '\n  %sUninstall any time with: rm %s%s\n\n' "$dim" "$gone" "$reset"
}

main "$@"
