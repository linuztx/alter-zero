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
# installed unless the checksum matches and the binary runs. On a terminal
# the banner is the progress: the crest's egg rocks while the archive
# downloads, cracks while the checksum is checked and hatches once the binary
# is in place (docs/distribution/installer-hatching.md); in a pipe the install
# is told one plain line a step.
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

# The crest's egg and the crest it hatches into, a token a cell (`_` blank),
# nine cells wide: the app's own entrance (src/app/mascot_motion.rs, Crest's
# ENTRANCE), whose frames the banner plays around the download.
EGG0='_ _ _ ▟ █ ▙'
EGG1='_ _ ▐ █ █ █ ▌'
EGG2='_ _ ▝ █ █ █ ▘'
TIPPED_LEFT0='_ _ ▗ █ █ ▖'
TIPPED_RIGHT0='_ _ _ ▗ █ █ ▖'
CRACKED1='_ _ ▝ ▞ ▞ ▞ ▖'
FLARE0='_ ▙ ▙ ▙ ▄ ▟ ▟ ▟'
FLARE1='▝ ▜ ▄ █ █ █ ▄ ▛ ▘'
FLARE2='_ _ ▘ ▘ _ ▝ ▝'
RUFFLE0='_ ▟ ▄ ▟ ▄ ▙ ▄ ▙'
REST0='_ ▙ ▄ ▙ ▄ ▟ ▄ ▟'
BURST0='✶ ▙ ▙ ▙ ▄ ▟ ▟ ▟ ✶'
BURST2='✢ _ ▘ ▘ _ ▝ ▝ _ ✢'
FADING0='· ▙ ▙ ▙ ▄ ▟ ▟ ▟ ·'
FADING2='· _ ▘ ▘ _ ▝ ▝ _ ·'

# ---------------------------------------------------------------------------
# Looks (docs/distribution/installer-hatching.md): colour on a terminal — the
# sixteen for what a colour means, truecolor for the banner gradient where the
# terminal says it has it — the app's glyphs in a UTF-8 locale and ASCII
# outside one, and nothing at all under NO_COLOR or in a pipe. The banner is
# live, repainted in place, only on a terminal it can measure and tick on.
# ---------------------------------------------------------------------------
setup_looks() {
	esc=$(printf '\033')
	bold='' dim='' reset='' red='' green='' yellow='' cyan='' light='' shine=''
	truecolor=0
	if [ -t 1 ] && [ -z "${NO_COLOR:-}" ] && [ "${TERM:-}" != dumb ]; then
		bold="${esc}[1m" dim="${esc}[2m" reset="${esc}[0m"
		red="${esc}[31m" green="${esc}[32m" yellow="${esc}[33m" cyan="${esc}[36m"
		# The shimmer's light and a spark's are the terminal's own foreground:
		# light on a dark ground, dark on a light one.
		light="${esc}[39m" shine="${esc}[1;39m"
		case "${COLORTERM:-}" in
		truecolor | 24bit)
			# A terminal that says its ground is light keeps the sixteen.
			case "${COLORFGBG:-}" in
			*';7' | *';15') ;;
			*) truecolor=1 shine="${esc}[38;2;255;255;255m" ;;
			esac
			;;
		esac
	fi
	case "${LC_ALL:-${LC_CTYPE:-${LANG:-}}}" in
	*UTF-8* | *utf-8* | *UTF8* | *utf8*) utf8=1 ;;
	*) utf8=0 ;;
	esac
	# Each glyph and its ASCII spelling: `to` is the arrow between a link and
	# what it names, `dot` the separator between facts; `_w` their columns.
	if [ "$utf8" -eq 1 ]; then
		bullet='●' tick='✔' cross='✘' to='→' dot=' · ' mdash=' — ' ell='…' to_w=1 ell_w=1
	else
		bullet='*' tick='+' cross='x' to='->' dot=' - ' mdash=' - ' ell='...' to_w=2 ell_w=3
	fi
	bang='!'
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
	still=0
	if falsy "${ALTER_ZERO_MASCOT_ANIMATION:-}"; then still=1; fi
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
		if [ "$cols" -ge 60 ] && [ "$lines" -ge 6 ]; then live=1; fi
	fi
	# Where the rows beside the egg start, and the columns they may take: one
	# short of the edge, so a row never leaves the cursor waiting to wrap.
	if [ "$utf8" -eq 1 ]; then left=13; else left=2; fi
	room=$((cols - 1 - left))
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
# the accent (#89DCEB) to the link blue (#89B4FA) as the app's title wears it;
# the terminal's cyan without truecolor, nothing without colour.
grad() {
	if [ "$truecolor" -eq 1 ]; then
		k=0
		if [ "$2" -gt 1 ]; then k=$(($1 * 1000 / ($2 - 1))); fi
		g="${esc}[38;2;137;$((220 - (40 * k + 500) / 1000));$((235 + (15 * k + 500) / 1000))m"
	else
		g=$cyan
	fi
}

# ---------------------------------------------------------------------------
# The live banner: the egg in three rows, and beside it, from column 13, the
# title, what is happening and the numbers. `paint` redraws all three.
# ---------------------------------------------------------------------------

# art TOKENS [PAD] — in `a`, one row of the egg: a cell a token, `_` blank,
# each block in its column's colour (dim under look=dim, lifted toward white
# by $glow per cent × 0.9 as ui::header::art_spans does), a spark in the
# shine; padded to the art's nine columns unless PAD is 0.
art() {
	a='' i=0 last=''
	# shellcheck disable=SC2086 # a row is its tokens
	for c in $1; do
		case "$c" in
		_) a="$a " ;;
		✶ | ✢ | ·)
			a="$a$shine$c$reset"
			last=''
			;;
		*)
			if [ "$look" = dim ]; then
				g=$dim
			elif [ "$glow" -gt 0 ] && [ "$truecolor" -eq 1 ]; then
				k=$((i * 125))
				gr=$((137 + (118 * glow * 9 + 500) / 1000))
				gg=$((220 - (40 * k + 500) / 1000))
				gg=$((gg + ((255 - gg) * glow * 9 + 500) / 1000))
				gb=$((235 + (15 * k + 500) / 1000))
				gb=$((gb + ((255 - gb) * glow * 9 + 500) / 1000))
				g="${esc}[38;2;${gr};${gg};${gb}m"
			else
				grad "$i" 9
			fi
			if [ "$g" != "$last" ]; then
				a="$a$g"
				last=$g
			fi
			a="$a$c"
			;;
		esac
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

# pose NAME — the egg's three rows for NAME, in e0 e1 e2.
pose() {
	e0=$EGG0 e1=$EGG1 e2=$EGG2
	case "$1" in
	left) e0=$TIPPED_LEFT0 ;;
	right) e0=$TIPPED_RIGHT0 ;;
	cracked) e1=$CRACKED1 ;;
	roll6) e0='' e1='▌' e2='▘' ;;
	roll5) e0='█ ▖' e1='█ ▌' e2='█ ▘' ;;
	roll4) e0='█ ▙' e1='█ █ ▌' e2='█ █ ▘' ;;
	roll3) e0='█ █ ▖' e1='█ █ █ ▌' e2='█ █ █ ▘' ;;
	roll2) e0='_ ▟ █ ▙' e1='▐ █ █ █ ▌' e2='▝ █ █ █ ▘' ;;
	roll1) e0='_ _ ▗ █ █ ▖' e1='_ ▐ █ █ █ ▌' e2='_ ▝ █ █ █ ▘' ;;
	flare) e0=$FLARE0 e1=$FLARE1 e2=$FLARE2 ;;
	ruffle) e0=$RUFFLE0 e1=$FLARE1 e2=$FLARE2 ;;
	rest) e0=$REST0 e1=$FLARE1 e2=$FLARE2 ;;
	burst) e0=$BURST0 e1=$FLARE1 e2=$BURST2 ;;
	fading) e0=$FADING0 e1=$FLARE1 e2=$FADING2 ;;
	esac
}

# egg_pose — in `p`, what the egg is doing: a pose the banner settled on, or
# rolling in a cell a tick, cracked while the checksum is checked and the
# binary placed, rocking once after the roll and then, once a period that
# shortens as the archive fills, while it downloads. Still, it only stands.
egg_pose() {
	if [ -n "$fixed" ]; then
		p=$fixed
	elif [ "$still" -eq 1 ]; then
		p=egg
	elif [ "$ent" -lt 6 ]; then
		p=roll$((6 - ent))
	elif [ "$phase" = verify ] || [ "$phase" = install ]; then
		p=cracked
	else
		case "$ent:$wob" in
		7:* | 10:1) p=left ;;
		9:* | 10:3) p=right ;;
		*) p=egg ;;
		esac
	fi
}

# put SGR TEXT [COLUMNS] — TEXT onto `r`, the row being built, in SGR; `w`
# counts its columns: ${#TEXT} unless given, which a glyph's must be (dash
# counts bytes).
put() {
	if [ -n "$1" ]; then r="$r$1$2$reset"; else r="$r$2"; fi
	w=$((w + ${3:-${#2}}))
}

# verb WORD — WORD and the ellipsis, bold in the banner gradient with the
# shimmer's band of light crossing it every two seconds, as the app's status
# verb; amber and still while the download is stalled.
verb() {
	n=$((${#1} + ell_w))
	if [ -z "$bold" ]; then
		r="$r$1$ell" w=$((w + n))
		return 0
	fi
	pos=-99
	if [ "$still" -eq 0 ] && [ "$stalled" -eq 0 ]; then
		pos=$(((now - t0) % 2000 * (n + 20) / 2000))
	fi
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
		if [ "$stalled" -eq 1 ]; then
			g=$yellow
		elif [ $((i + 10 - pos)) -le 2 ] && [ $((pos - i - 10)) -le 2 ]; then
			g=$light
		else
			grad "$i" "$n"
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

# gauge CELLS — how much of the total is here, CELLS wide: ▰ across the
# gradient over a dim ▱, or [===>   ] outside UTF-8.
gauge() {
	if [ "$utf8" -eq 1 ]; then
		n=$(((got * $1 * 2 + total) / (2 * total)))
		if [ "$n" -gt "$1" ]; then n=$1; fi
		i=0 last=''
		while [ "$i" -lt "$1" ]; do
			if [ "$i" -lt "$n" ]; then
				grad "$i" "$1"
				if [ "$g" != "$last" ]; then
					r="$r$g"
					last=$g
				fi
				r="${r}▰"
			else
				if [ "$last" != "$dim" ]; then
					r="$r$reset$dim"
					last=$dim
				fi
				r="${r}▱"
			fi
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

# share — after the verb, where there is a total: the gauge (40 cells, fewer
# to fit, none under 8) and the share downloaded.
share() {
	if [ "$total" -le 0 ]; then return 0; fi
	pc=$((got * 100 / total))
	if [ "$pc" -gt 100 ]; then pc=100; fi
	case "$pc" in
	?) pc="  $pc" ;;
	??) pc=" $pc" ;;
	esac
	gw=$((room - w - 7))
	if [ "$gw" -gt 40 ]; then gw=40; fi
	if [ "$gw" -ge 8 ]; then
		put '' ' '
		gauge "$gw"
	fi
	put '' "  $pc%"
}

# meter — the download in numbers, `2.1 of 9.4 MB · 3.6 MB/s · 3s left`, the
# time left given up first where the row is short, then the speed; a stall
# in amber.
meter() {
	if [ "$total" -ge 1048576 ]; then
		tenths $(((got * 10 + 524288) / 1048576))
		m=$h
		tenths $(((total * 10 + 524288) / 1048576))
		m="$m of $h MB"
	elif [ "$total" -ge 1024 ]; then
		m="$((got / 1024)) of $((total / 1024)) KB"
	elif [ "$total" -gt 0 ]; then
		m="$got of $total B"
	elif [ "$got" -gt 0 ]; then
		human "$got"
		m=$h
	else
		m=''
	fi
	if [ -n "$m" ]; then put "$dim" "$m"; fi
	if [ "$stalled" -eq 1 ]; then
		secs $(((now - grew) / 1000))
		if [ -n "$m" ]; then put "$dim" "$dot" 3; fi
		put "$yellow" "stalled for $h"
		return 0
	fi
	if [ "$speed" -le 0 ]; then return 0; fi
	human "$speed"
	m="$h/s"
	if [ $((w + 3 + ${#m})) -gt "$room" ]; then return 0; fi
	put "$dim" "$dot$m" $((3 + ${#m}))
	if [ "$total" -gt "$got" ]; then
		secs $(((total - got + speed - 1) / speed))
		if [ $((w + 8 + ${#h})) -le "$room" ]; then put "$dim" "$dot$h left" $((8 + ${#h})); fi
	fi
}

# rows — in r0 r1 r2, what the rows beside the egg say: the title, the tag
# and the machine (given up first), then the step under way and its detail,
# or what the banner settled on (s1 s2).
rows() {
	r=$title w=10
	if [ -n "$tag" ]; then
		if [ $((w + 1 + ${#tag})) -le "$room" ]; then
			put "$dim" " $tag"
		else
			t=$tag
			while [ -n "$t" ] && [ $((w + 1 + ${#t} + ell_w)) -gt "$room" ]; do t=${t%?}; done
			put "$dim" " $t$ell" $((1 + ${#t} + ell_w))
		fi
	fi
	if [ -n "$machine" ] && [ $((w + 3 + ${#machine})) -le "$room" ]; then
		put "$dim" "$dot$machine" $((3 + ${#machine}))
	fi
	r0=$r r1='' r2=''
	case "$phase" in
	start) ;;
	resolve)
		r='' w=0
		verb 'Resolving the latest release'
		r1=$r r='' w=0
		fit_path "$from" "$room"
		put "$dim" "$h"
		r2=$r
		;;
	download)
		r='' w=0
		verb Hatching
		share
		r1=$r r='' w=0
		meter
		r2=$r
		;;
	verify)
		r='' w=0
		verb Verifying
		r1=$r r='' w=0
		if [ -n "$expected" ]; then
			short_hash "$expected" 12 8
			put "$dim" "sha256 $h" $((27 + ell_w))
		else
			put "$dim" SHA256SUMS
		fi
		r2=$r
		;;
	install)
		r='' w=0
		verb Installing
		r1=$r r='' w=0
		fit_path "$shown" "$room"
		put "$dim" "$h"
		r2=$r
		;;
	*) r1=$s1 r2=$s2 ;;
	esac
}

# paint — the banner's three rows, redrawn in place: up to the first, each
# rewritten and cleared to its end, in one synchronized update that a
# terminal not knowing it ignores.
paint() {
	if [ "$live" -eq 0 ]; then return 0; fi
	clock
	rows
	if [ "$utf8" -eq 1 ]; then
		egg_pose
		pose "$p"
		art "$e0"
		q0="  $a  $r0"
		art "$e1"
		q1="  $a  $r1"
		art "$e2"
		q2="  $a  $r2"
	else
		q0="  $r0" q1="  $r1" q2="  $r2"
	fi
	up=''
	if [ "$drawn" -eq 1 ]; then up="${esc}[3A"; fi
	printf '\033[?2026h%s\r%s\033[K\n\r%s\033[K\n\r%s\033[K\n\033[?2026l' "$up" "$q0" "$q1" "$q2"
	drawn=1
}

# open_banner — the banner: live, the egg rolling in beside the title, the
# cursor hidden; or, for the plain transcript, the crest at rest.
open_banner() {
	opened=1
	if [ "$live" -eq 0 ]; then
		printf '\n'
		if [ "$utf8" -eq 1 ]; then
			art "$REST0"
			printf '  %s  %s\n' "$a" "$title"
			art "$FLARE1"
			printf '  %s  %sthe one-line installer%s\n' "$a" "$dim" "$reset"
			art "$FLARE2" 0
			printf '  %s\n' "$a"
		else
			printf '  %s  %sthe one-line installer%s\n' "$title" "$dim" "$reset"
		fi
		printf '\n'
		return 0
	fi
	clock
	t0=$now painting=1 cursor_off=1
	# Echo is off while the banner is live: a key typed meanwhile would echo
	# where the cursor waits under it, and an Enter would move the cursor, so
	# every frame after would land a row low. stty is given the terminal on
	# standard output, as term_size gives it.
	{
		if tty_state=$(stty -g 2>/dev/null) && stty -echo 2>/dev/null; then
			tty_quiet=$(stty -g 2>/dev/null) || tty_quiet=''
		else
			tty_state=''
		fi
	} <&1 || tty_state=''
	printf '\n%s[?25l' "$esc"
	# And the shell's own standard error goes to a file: a key that ends the
	# install ends the program the shell was running too, and dash, bash and
	# busybox each report some such ends there (`Quit`), on a row under the
	# banner that its repaint doesn't count. The tools that can fail a step
	# have their errors captured and given as the failure's reason instead.
	exec 3>&2 2>"$tmp/stderr"
	captured=1
	paint
}

# finish_live — the banner stops repainting; standard error, the cursor and
# echo come back.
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

# restore_tty — the terminal's settings as the banner found them, if they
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

# hatch — the crest bursts out of the egg, the app's entrance from the crack
# on (three quarters of a second), and the banner settles on the result.
hatch() {
	clock
	took $((now - t0))
	r='' w=0
	put "$green" "$tick" 1
	put "$bold" " Hatched in $h"
	if [ -n "$previous" ] && [ "$previous" != "$version" ]; then fact="upgraded from $previous"; else fact=$size; fi
	if [ $((w + 21 + ${#fact})) -le "$room" ]; then
		put "$dim" "$dot$fact${dot}sha256 verified" $((21 + ${#fact}))
	elif [ $((w + 3 + ${#fact})) -le "$room" ]; then
		put "$dim" "$dot$fact" $((3 + ${#fact}))
	fi
	s1=$r r='' w=0
	case "$short" in
	linked | kept)
		fit_path "$shown" $((room - 18 - to_w))
		put "$dim" "$h$dot" $((${#h} + 3))
		put "$cyan" "$SHORT_BIN"
		put "$dim" " $to $BIN" $((2 + to_w + ${#BIN}))
		;;
	*)
		fit_path "$shown" "$room"
		put "$dim" "$h"
		;;
	esac
	s2=$r phase='done'
	if [ "$utf8" -eq 1 ] && [ "$still" -eq 0 ]; then
		for frame in 'burst 100 0.12' 'fading 60 0.12' 'flare 25 0.12' 'ruffle 0 0.09' 'flare 0 0.26'; do
			# shellcheck disable=SC2086 # a frame is three words
			set -- $frame
			fixed=$1 glow=$2
			paint
			sleep "$3"
		done
	fi
	fixed=rest glow=0
	paint
	finish_live
	gap=1
}

# settle_failure WHAT WHY — a failure told in the banner: the egg dim, `✘` and
# WHAT in its row (`Couldn't install Alter Zero` there where WHAT is too long,
# and WHAT in full below), `Nothing was installed.` under it, WHY below.
settle_failure() {
	sentence "$1"
	r='' w=0
	put "$red" "$cross" 1
	put "$bold" " $h"
	whole=1
	if [ "$w" -gt "$room" ]; then
		whole=0 r='' w=0
		put "$red" "$cross" 1
		put "$bold" " Couldn't install Alter Zero"
	fi
	s1=$r r='' w=0
	put "$dim" 'Nothing was installed.'
	s2=$r phase=failed fixed=egg look=dim
	paint
	finish_live
	if [ "$whole" -eq 0 ] || [ -n "$2" ]; then printf '\n' >&2; fi
	if [ "$whole" -eq 0 ]; then printf '  %s\n' "$1" >&2; fi
	if [ -n "$2" ]; then printf '  %s%s%s\n' "$dim" "$2" "$reset" >&2; fi
	printf '\n' >&2
}

# settle_checksum — a checksum that doesn't match, the egg's own failure: it
# stays cracked, and the two sums are set side by side, cut to fit.
settle_checksum() {
	r='' w=0
	put "$red" "$cross" 1
	put "$bold" ' Checksum mismatch'
	put "$dim" "${mdash}nothing was installed" 24
	s1=$r
	for cut in '12 8' '8 6' '6 4'; do
		# shellcheck disable=SC2086 # a cut is two numbers
		set -- $cut
		if [ $((22 + 2 * ($1 + ell_w + $2))) -le "$room" ]; then break; fi
	done
	r='' w=0
	put "$dim" 'published '
	short_hash "$expected" "$1" "$2"
	put '' "$h" $(($1 + ell_w + $2))
	put "$dim" "${dot}computed " 12
	short_hash "$actual" "$1" "$2"
	put '' "$h" $(($1 + ell_w + $2))
	s2=$r phase=failed fixed=cracked look=dim
	paint
	finish_live
	printf '\n  %sThe download is corrupt or was tampered with.%s\n\n' "$dim" "$reset" >&2
}

# ---------------------------------------------------------------------------
# Time, and work in the background: `sh` has no threads, so a slow step runs
# as a job and the banner ticks until it is gone.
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

# tick — one frame: the clock, the download's numbers, the egg's next step,
# a repaint where the banner is live, then 80 ms of sleep.
tick() {
	clock
	if [ "$phase" = download ]; then sample; fi
	if [ "$live" -eq 1 ]; then
		if [ "$phase" = download ] && [ "$stalled" -eq 0 ] && [ "$wob" -eq 0 ] && [ "$ent" -ge 10 ]; then
			period=1500
			if [ "$total" -gt 0 ]; then period=$((1500 - 950 * got / total)); fi
			if [ $((now - wob_t)) -ge "$period" ]; then wob=1 wob_t=$now; fi
		fi
		paint
		if [ "$ent" -lt 10 ]; then ent=$((ent + 1)); fi
		if [ "$wob" -gt 0 ]; then wob=$((wob + 1)); fi
		if [ "$wob" -gt 3 ]; then wob=0; fi
	fi
	sleep "$tick_s"
	ticks=$((ticks + 1))
}

# bg OUT ERR COMMAND… — COMMAND with its output in OUT and its errors in ERR,
# in the background while the banner ticks (in the foreground where `sleep`
# can't tick); its exit status in `st`. A job is gone from `kill -0` once the
# shell has reaped it, which every `sh` does while the loop sleeps, and
# `wait` still hands back its status.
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

# wait_entrance — the egg finishes rolling in before anything happens to it.
wait_entrance() {
	while [ "$live" -eq 1 ] && [ "$still" -eq 0 ] && [ "$utf8" -eq 1 ] && [ "$ent" -lt 6 ]; do tick; done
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

# fit_path PATH COLUMNS — in `h`, PATH where it fits in COLUMNS, else cut from
# its start at a `/`, or within its last name where that alone is too long,
# the cut marked with the ellipsis.
fit_path() {
	h=$1
	if [ "${#h}" -le "$2" ]; then return 0; fi
	fp=$1
	while :; do
		case "$fp" in
		*/*) fp=${fp#*/} ;;
		*) break ;;
		esac
		if [ $((ell_w + 1 + ${#fp})) -le "$2" ]; then
			h="$ell/$fp"
			return 0
		fi
	done
	# One name longer than the row (a host, a folder): its end. An ellipsis
	# it opens with (an address hidden up to an `@`) goes first, whole: dash
	# cuts by the byte, and a cut inside one would paint a byte of it alone.
	fp=${fp#"$ell"}
	while [ -n "$fp" ] && [ $((ell_w + ${#fp})) -gt "$2" ]; do fp=${fp#?}; done
	h="$ell$fp"
}

# public_url URL — in `h`, URL without the user:password@ a mirror's address
# can carry, and in `bare` the same without its scheme: the credentials are
# for the request, never the screen. The address is read as curl reads it: a
# scheme only where a `/` follows its colon, any number of slashes after it
# (curl takes `http:///host` and `http:/host`; `http:host` and a bare
# `host` have no scheme here, the colon going with the credentials), and
# the authority up to the next `/`, `?` or `#`, its credentials up to its
# last `@`. An `@` left after that is one this reading doesn't place: in a
# path, or in an address curl reads otherwise or refuses (a leading space, a
# raw `/`, `?` or `#` in a password). What comes before it could be a
# credential, so it goes, behind the ellipsis.
public_url() {
	pu_head='' pu_rest=$1
	pu_scheme=${1%%:*}
	case "$pu_scheme" in
	'' | *[!A-Za-z0-9+.-]*) ;;
	*)
		case "${1#"$pu_scheme":}" in
		/*) pu_head="$pu_scheme:" pu_rest=${1#"$pu_scheme":} ;;
		esac
		;;
	esac
	while :; do
		case "$pu_rest" in
		/*) pu_head="$pu_head/" pu_rest=${pu_rest#/} ;;
		*) break ;;
		esac
	done
	pu_auth=${pu_rest%%[/?#]*}
	case "$pu_auth" in
	*@*) pu_rest="${pu_auth##*@}${pu_rest#"$pu_auth"}" ;;
	esac
	h="$pu_head$pu_rest" bare=$pu_rest
	case "$h" in
	*@*)
		bare="$ell@${h##*@}"
		h=$bare
		;;
	esac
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

# reason_in FILE — the first line of a tool's errors that says something
# (gzip opens its complaint on a blank one): a failure's reason, on one row.
reason_in() {
	sed -n '/[^[:space:]]/{p;q;}' "$1" 2>/dev/null || :
}

# line SGR TEXT — a step of the plain transcript: the bullet in SGR (dim while
# under way, green once done), then TEXT.
line() {
	printf '  %s%s%s %s\n' "$1" "$bullet" "$reset" "$2"
}

# note TEXT — something worth knowing that isn't a failure. Every note comes
# once the banner has settled, a blank row under it.
note() {
	if [ "$gap" -eq 1 ]; then
		printf '\n'
		gap=0
	fi
	printf '  %s%s%s  %s\n' "$yellow" "$bang" "$reset" "$1"
}

# fail WHAT [WHY] — the one exit that is not success; nothing has been
# installed when it fires, and it says so: in the banner while it is live,
# else as a block of its own.
fail() {
	if [ "${painting:-0}" -eq 1 ]; then
		settle_failure "$1" "${2:-}"
		exit 1
	fi
	printf '\n  %s%s  %s%s\n' "$red" "$cross" "$1" "$reset" >&2
	if [ -n "${2:-}" ]; then printf '     %s%s%s\n' "$dim" "$2" "$reset" >&2; fi
	printf '     %sNothing was installed.%s\n\n' "$dim" "$reset" >&2
	exit 1
}

# cleanup — every way out: stop a fetch still running, show the cursor, put
# echo back, remove the temp directory. A way out no step planned while the
# banner is live, as `set -e` takes, shows what the shell said meanwhile under
# the banner.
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

# interrupted STATUS — Ctrl+C, Ctrl+\, TERM or HUP: settle the banner on what
# was done, then leave with STATUS. The EXIT trap stops the fetch, which
# ignores Ctrl+C and Ctrl+\ as every background job of a script does.
interrupted() {
	trap '' INT QUIT TERM HUP
	if [ "$painting" -eq 1 ]; then
		r='' w=0
		put "$red" "$cross" 1
		put "$bold" ' Cancelled'
		s2=''
		if [ "$placed" -eq 0 ]; then
			put "$dim" "${mdash}nothing was installed" 24
			s1=$r
		else
			s1=$r r='' w=0
			fit_path "$shown" $((room - 12))
			put "$dim" "$h is in place"
			s2=$r
		fi
		phase=cancelled fixed=egg look=dim
		paint
		finish_live
		printf '\n'
	elif [ "$opened" -eq 1 ] && [ "$placed" -eq 0 ]; then
		printf '\n  %s%s  Cancelled%s\n     %sNothing was installed.%s\n\n' "$red" "$cross" "$reset" "$dim" "$reset" >&2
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
		machine=$platform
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
		machine=$platform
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
	if [ -z "$final" ]; then
		why=''
		if [ "$fetcher" = curl ]; then why=$(reason_in "$tmp/err"); fi
		fail "could not reach $base_shown/releases/latest" "${why:-Check your connection, or pin a release with ALTER_ZERO_VERSION=vX.Y.Z.}"
	fi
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
	dl_t=$now grew=$now win_t=$now win_b=0 wob_t=$now phase=download
	if [ "$fetcher" = curl ]; then
		# -N: each piece reaches the file as it arrives, for the progress.
		bg /dev/null "$tmp/err" curl -fsSL -N -D "$hdrs" -o "$archive" "$url"
	else
		bg /dev/null "$hdrs" wget -q -S -O "$archive" "$url"
	fi
	[ "$st" -eq 0 ] || fetch_failed "$hdrs" "$asset.tar.gz" "$base_shown/releases/download/$tag/$asset.tar.gz" "no release asset for $target at $tag"
	clock
	dl_ms=$((now - dl_t))
	got=$(wc -c <"$archive")
	got=${got##* }
}

# fetch_failed HEADERS NAME URL MISSING [WHY] — a download that failed, told
# as what it was: where the server answered 404, MISSING, then WHY and where
# it looked (URL, as it may be shown); else that NAME couldn't be downloaded,
# and why in curl's words. wget, run quiet, says nothing, so where it looked.
fetch_failed() {
	if [ "$(awk '$1 ~ /^HTTP\// { s = $2 } END { print s }' "$1" 2>/dev/null)" = 404 ]; then
		fail "$4" "${5:+$5 }Looked for $3"
	fi
	why=''
	if [ "$fetcher" = curl ]; then why=$(reason_in "$tmp/err"); fi
	fail "could not download $2" "${why:-Looked for $3}"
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

	# The banner's state: what the rows say, what the egg does, and what has
	# happened that a way out must undo or report.
	phase=start tag='' machine='' expected='' actual='' previous='' size='' short=''
	fixed='' look='' glow=0 ent=0 wob=0 wob_t=0 ticks=0 drawn=0 now=0 t0=0
	got=0 total=0 speed=0 stalled=0 s1='' s2=''
	job='' tmp='' placed=0 opened=0 painting=0 cursor_off=0 captured=0 tty_state='' tty_quiet='' gap=0
	shown=$(pretty "$dir/$BIN")
	public_url "$BASE_URL"
	base_shown=$h from=$bare
	trap cleanup EXIT
	trap 'interrupted 130' INT
	trap 'interrupted 131' QUIT
	trap 'interrupted 143' TERM
	trap 'interrupted 129' HUP
	tmp=$(mktemp -d 2>/dev/null || mktemp -d -t alter-zero)

	open_banner
	need_tools
	detect_target
	if [ "$live" -eq 0 ]; then line "$green" "Detected $platform $dim($target)$reset"; fi

	if [ -n "$want" ]; then
		case "$want" in v*) tag="$want" ;; *) tag="v$want" ;; esac
		how="pinned"
	else
		phase=resolve
		resolve_latest
		how="latest"
	fi
	version="${tag#v}"
	if [ "$live" -eq 0 ]; then line "$green" "Resolved $tag$dim$dot$how$reset"; fi

	asset="$BIN-$tag-$target"
	archive="$tmp/$asset.tar.gz"
	url="$BASE_URL/releases/download/$tag/$asset.tar.gz"
	if [ "$live" -eq 0 ]; then line "$dim" "Downloading $asset.tar.gz$ell"; fi
	download
	human "$got"
	size=$h
	if [ "$live" -eq 0 ]; then
		if [ "$uptime" -eq 1 ] || [ -n "$tick_s" ]; then
			took "$dl_ms"
			line "$green" "Downloaded $size$dim in $h$reset"
		else
			line "$green" "Downloaded $size"
		fi
	fi

	phase=verify
	wait_entrance
	paint
	# SHA256SUMS covers every archive in the release — one published file
	# rather than one beside each asset, which is what the release page
	# lists and `sha256sum -c` reads.
	sums="$tmp/SHA256SUMS"
	sums_url="$BASE_URL/releases/download/$tag/SHA256SUMS"
	if [ "$fetcher" = curl ]; then
		bg /dev/null "$tmp/err" curl -fsSL -D "$tmp/sums-headers" -o "$sums" "$sums_url"
	else
		bg /dev/null "$tmp/sums-headers" wget -q -S -O "$sums" "$sums_url"
	fi
	[ "$st" -eq 0 ] || fetch_failed "$tmp/sums-headers" SHA256SUMS "$base_shown/releases/download/$tag/SHA256SUMS" "the checksum file for this release is missing" "Refusing to install an unverified download."

	expected=$(awk -v name="$asset.tar.gz" '$2 == name { print $1; exit }' "$sums")
	[ -n "$expected" ] || fail "SHA256SUMS does not list $asset.tar.gz" "Refusing to install an unverified download. It lists: $(awk '{ print $2 }' "$sums" | paste -sd ' ' - | cut -c1-160)"
	case "$expected" in
	[0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f]*) ;;
	*) fail "the published checksum file is malformed" "SHA256SUMS reads: $(head -c 80 "$sums")" ;;
	esac
	[ "${#expected}" -eq 64 ] || fail "the published checksum file is malformed" "Expected 64 hex digits, got ${#expected}."
	paint
	actual=$(sha256_of "$archive")
	if [ "$actual" != "$expected" ]; then
		if [ "$painting" -eq 1 ]; then
			settle_checksum
			exit 1
		fi
		fail "checksum mismatch for $asset.tar.gz" "published $expected
     computed  $actual
     The download is corrupt or was tampered with."
	fi
	if [ "$live" -eq 0 ]; then
		short_hash "$expected" 12 8
		line "$green" "Verified sha256 $dim$h$reset matches the published value"
	fi

	phase=install
	paint
	tar -xzf "$archive" -C "$tmp" 2>"$tmp/err" || fail "could not extract $asset.tar.gz" "$(reason_in "$tmp/err")"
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
		fail "could not write $shown" "$(reason_in "$tmp/err")"
	fi
	placed=1

	reported=$("$dir/$BIN" --version 2>&1) || fail "the installed binary did not run" "$reported"
	link_short "$dir"
	if [ "$live" -eq 1 ]; then
		hatch
	else
		if [ -n "$previous" ] && [ "$previous" != "$version" ]; then
			line "$green" "Installed $shown$dim${dot}upgraded from $previous$reset"
		else
			line "$green" "Installed $shown$dim$dot$reported$reset"
		fi
		case "$short" in
		linked | kept) line "$green" "Linked $(pretty "$short_path") $to $BIN" ;;
		esac
	fi
	# Notes wait until the banner has settled: nothing else may print while
	# it repaints.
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

	gap=0
	printf '\n'
	printf '  %sAlter Zero %s is ready.%s Start it with\n\n' "$bold" "$tag" "$reset"
	printf '      %s%s%s\n\n' "$cyan" "$start" "$reset"
	printf '  then %s/login%s to connect a provider and %s/model%s to choose a model.\n' "$bold" "$reset" "$bold" "$reset"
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
			printf "     %secho 'export PATH=\"%s:\$PATH\"' >> ~/%s%s\n" "$cyan" "$(pretty "$dir" | sed "s|^~|\\\$HOME|")" "$rc" "$reset"
		else
			printf '     %sfish_add_path %s%s\n' "$cyan" "$dir" "$reset"
		fi
		;;
	esac
	printf '\n  %sUninstall any time with: rm %s%s\n\n' "$dim" "$gone" "$reset"
}

main "$@"
