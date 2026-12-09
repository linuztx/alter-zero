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
# installed unless the checksum matches and the binary runs.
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

# ---------------------------------------------------------------------------
# Looks: colour on a terminal (truecolor for the banner gradient when the
# terminal says it has it), the app's own glyphs in a UTF-8 locale, plain
# ASCII otherwise, and nothing at all under NO_COLOR or in a pipe.
# ---------------------------------------------------------------------------
setup_looks() {
	esc=$(printf '\033')
	bold='' dim='' reset='' red='' green='' yellow='' cyan='' g1='' g2='' g3=''
	if [ -t 1 ] && [ -z "${NO_COLOR:-}" ] && [ "${TERM:-}" != dumb ]; then
		bold="${esc}[1m" dim="${esc}[2m" reset="${esc}[0m"
		red="${esc}[31m" green="${esc}[32m" yellow="${esc}[33m" cyan="${esc}[36m"
		case "${COLORTERM:-}" in
		truecolor | 24bit)
			g1="${esc}[38;2;137;220;235m" # #89DCEB, the banner gradient's near end
			g2="${esc}[38;2;137;200;242m"
			g3="${esc}[38;2;137;180;250m" # #89B4FA, its far end
			;;
		*) g1="$cyan" g2="$cyan" g3="${esc}[34m" ;;
		esac
	fi
	case "${LC_ALL:-${LC_CTYPE:-${LANG:-}}}" in
	*UTF-8* | *utf-8* | *UTF8* | *utf8*) utf8=1 ;;
	*) utf8=0 ;;
	esac
	# `to` is the arrow between a link and what it names.
	if [ "$utf8" -eq 1 ]; then
		arrow='→' tick='✔' cross='✘' bang='!' to='→'
	else
		arrow='>' tick='+' cross='x' bang='!' to='->'
	fi
}

banner() {
	printf '\n'
	if [ "$utf8" -eq 1 ]; then
		printf '   %s▙▄▙▄▟▄▟%s     %sAlter Zero%s\n' "$g1" "$reset" "$bold" "$reset"
		printf '  %s▝▜▄███▄▛▘%s    %sthe one-line installer%s\n' "$g2" "$reset" "$dim" "$reset"
		printf '    %s▘▘ ▝▝%s\n' "$g3" "$reset"
	else
		printf '  %sAlter Zero%s  %sthe one-line installer%s\n' "$bold" "$reset" "$dim" "$reset"
	fi
	printf '\n'
}

# step LABEL DETAIL — a row in progress; done_ LABEL DETAIL — a row finished.
step() { printf '  %s%s%s  %-9s %s\n' "$cyan" "$arrow" "$reset" "$1" "$2"; }
done_() { printf '  %s%s%s  %-9s %s\n' "$green" "$tick" "$reset" "$1" "$2"; }
note() { printf '  %s%s%s  %s\n' "$yellow" "$bang" "$reset" "$1"; }
# fail WHAT [WHY] — the one exit that is not success; nothing has been
# installed when it fires, and it says so.
fail() {
	printf '\n  %s%s  %s%s\n' "$red" "$cross" "$1" "$reset" >&2
	[ -n "${2:-}" ] && printf '     %s%s%s\n' "$dim" "$2" "$reset" >&2
	printf '     %sNothing was installed.%s\n\n' "$dim" "$reset" >&2
	exit 1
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
				platform="$platform · glibc $glibc"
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

# fetch URL DEST [progress] — a file; `progress` shows curl's bar on a terminal.
fetch() {
	if [ "$fetcher" = curl ]; then
		if [ "${3:-}" = progress ] && [ -t 2 ]; then
			curl -fL --progress-bar -o "$2" "$1"
		else
			curl -fsSL -o "$2" "$1"
		fi
	else
		wget -q -O "$2" "$1"
	fi
}

# The tag the repository's "latest release" redirect points at — read off the
# redirect itself with either fetcher, never GitHub's API: the API is
# rate-limited per address (a shared NAT or a CI runner spends its hour's
# allowance fast) and knows nothing of ALTER_ZERO_INSTALL_BASE_URL, so a fork
# asking it would be handed this repository's newest tag.
latest_tag() {
	if [ "$fetcher" = curl ]; then
		final=$(curl -fsSLI -o /dev/null -w '%{url_effective}' "$BASE_URL/releases/latest") || return 1
	else
		# -S prints each hop's headers on stderr; the last Location is where
		# the chain ended. GitHub sends it absolute and a stand-in may send it
		# relative, so only the last path component is read, as with curl.
		final=$(wget -q -S --spider --max-redirect=10 "$BASE_URL/releases/latest" 2>&1 |
			awk 'tolower($1) == "location:" { url = $2 } END { if (url == "") exit 1; print url }') || return 1
	fi
	printf '%s\n' "${final##*/}"
}

sha256_of() {
	case "$hasher" in
	sha256sum) sha256sum "$1" | awk '{ print $1 }' ;;
	shasum) shasum -a 256 "$1" | awk '{ print $1 }' ;;
	openssl) openssl dgst -sha256 "$1" | awk '{ print $NF }' ;;
	esac
}

human_size() {
	awk -v b="$1" 'BEGIN { if (b >= 1048576) printf "%.1f MB", b / 1048576; else if (b >= 1024) printf "%d KB", b / 1024; else printf "%d B", b }'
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

	banner
	need_tools
	detect_target
	step "Platform" "$platform $dim($target)$reset"

	if [ -n "$want" ]; then
		case "$want" in v*) tag="$want" ;; *) tag="v$want" ;; esac
		how="pinned"
	else
		tag=$(latest_tag) || fail "could not reach $BASE_URL/releases/latest" "Check your connection, or pin a release with ALTER_ZERO_VERSION=vX.Y.Z."
		case "$tag" in v[0-9]*) ;; *) fail "could not work out the latest release" "The redirect ended at '$tag'. Pin one with ALTER_ZERO_VERSION=vX.Y.Z." ;; esac
		how="latest"
	fi
	version="${tag#v}"
	step "Release" "$tag ${dim}· $how$reset"

	asset="$BIN-$tag-$target"
	tmp=$(mktemp -d 2>/dev/null || mktemp -d -t alter-zero)
	trap 'rm -rf "$tmp"' EXIT INT TERM HUP
	archive="$tmp/$asset.tar.gz"
	url="$BASE_URL/releases/download/$tag/$asset.tar.gz"

	step "Download" "$asset.tar.gz"
	fetch "$url" "$archive" progress || fail "no release asset for $target at $tag" "Looked for $url"
	# SHA256SUMS covers every archive in the release — one published file
	# rather than one beside each asset, which is what the release page
	# lists and `sha256sum -c` reads.
	sums="$tmp/SHA256SUMS"
	sums_url="$BASE_URL/releases/download/$tag/SHA256SUMS"
	fetch "$sums_url" "$sums" || fail "the checksum file for this release is missing" "Refusing to install an unverified download. Looked for $sums_url"
	size=$(human_size "$(wc -c <"$archive" | tr -d ' ')")

	expected=$(awk -v name="$asset.tar.gz" '$2 == name { print $1; exit }' "$sums")
	[ -n "$expected" ] || fail "SHA256SUMS does not list $asset.tar.gz" "Refusing to install an unverified download. It lists: $(awk '{ print $2 }' "$sums" | paste -sd ' ' - | cut -c1-160)"
	case "$expected" in
	[0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f]*) ;;
	*) fail "the published checksum file is malformed" "SHA256SUMS reads: $(head -c 80 "$sums")" ;;
	esac
	[ "${#expected}" -eq 64 ] || fail "the published checksum file is malformed" "Expected 64 hex digits, got ${#expected}."
	actual=$(sha256_of "$archive")
	if [ "$actual" != "$expected" ]; then
		fail "checksum mismatch for $asset.tar.gz" "published $expected
     computed  $actual
     The download is corrupt or was tampered with."
	fi
	done_ "Checksum" "sha256 $dim$(printf '%s' "$expected" | cut -c1-12)…$(printf '%s' "$expected" | cut -c57-64)$reset matches the published value $dim($size)$reset"

	tar -xzf "$archive" -C "$tmp" || fail "could not extract $asset.tar.gz"
	src="$tmp/$asset/$BIN"
	[ -f "$src" ] || fail "the archive does not contain $asset/$BIN"

	previous=""
	if command -v "$BIN" >/dev/null 2>&1; then
		previous=$("$BIN" --version 2>/dev/null | awk '{ print $2 }') || previous=""
	fi

	mkdir -p "$dir" 2>/dev/null || fail "cannot create $(pretty "$dir")" "Pick another place: ALTER_ZERO_INSTALL_DIR=\$HOME/bin"
	[ -w "$dir" ] || fail "$(pretty "$dir") is not writable" "Pick a directory you own: ALTER_ZERO_INSTALL_DIR=\$HOME/bin"
	# Land beside the old binary, then move over it: a running alter-zero
	# keeps its mapped file and the new one appears whole, never half-written.
	staged="$dir/.$BIN.$$"
	if ! { cp "$src" "$staged" && chmod 755 "$staged" && mv -f "$staged" "$dir/$BIN"; }; then
		rm -f "$staged"
		fail "could not write $(pretty "$dir/$BIN")"
	fi

	reported=$("$dir/$BIN" --version 2>&1) || fail "the installed binary did not run" "$reported"
	case "$reported" in
	"$BIN $version") ;;
	*) note "the binary reports '$reported', expected '$BIN $version'" ;;
	esac
	if [ -n "$previous" ] && [ "$previous" != "$version" ]; then
		done_ "Installed" "$(pretty "$dir/$BIN") ${dim}· upgraded from $previous$reset"
	else
		done_ "Installed" "$(pretty "$dir/$BIN") ${dim}· $reported$reset"
	fi
	link_short "$dir"
	start="$BIN"
	gone="$(pretty "$dir/$BIN")"
	case "$short" in
	linked | kept)
		done_ "Linked" "$(pretty "$short_path") ${to} $BIN"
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
