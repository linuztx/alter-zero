# The installer's hatching download

**On a terminal, the banner is the progress.** `install.sh` draws the crest's
egg where the banner's mascot stands, and the egg tells the install's story:
it rolls in, rocks while the archive downloads (faster as it fills), holds
still when the network stalls, cracks while the checksum is checked, and the
crest bursts out of it once the binary is in place. The three rows beside it
say what is happening, in numbers:

```
     ▟█▙     Alter Zero v0.22.0 · Linux x86_64
    ▐███▌    Hatching… ▰▰▰▰▰▰▰▰▰▱▱▱▱▱▱▱▱▱▱▱▱▱▱▱▱▱▱▱▱▱▱▱▱▱▱▱▱▱▱▱   22%
    ▝███▘    2.1 of 9.4 MB · 3.6 MB/s · 3s left
```

and settle into the result, which stays in the scrollback:

```
   ▙▄▙▄▟▄▟   Alter Zero v0.22.0 · Linux x86_64
  ▝▜▄███▄▛▘  ✔ Hatched in 4s · 9.4 MB · sha256 verified
    ▘▘ ▝▝    ~/.local/bin/alter-zero · az → alter-zero
```

It replaced curl's own `--progress-bar` (an unstyled `####… 100.0%` row the
width of the terminal, left in the scrollback; wget showed nothing) and the
`→ Platform`/`→ Release` step rows, whose `→` means a selection everywhere
else in the app (`docs/architecture/tui-design.md` *Glyphs*). It was chosen
from four directions mocked up side by side; the others were the app's own
transcript cells under a status line, a checklist card, and a single line
that rewrites itself. Hatching won for being the one people remember, and it
costs the most code, which is why the rest of this page is mostly about
keeping a three-row repaint honest in POSIX `sh`.

The release side of the installer — what it downloads and checks, and why it
is POSIX `sh` — is `docs/distribution/release.md` *The installers*.

## Live or plain

`setup_looks` decides once, before the banner, whether the banner is
**live** (repainted in place) or the install is told as a **plain
transcript**, one line per step:

| Live needs | Why |
| --- | --- |
| standard output is a terminal, and `TERM` is not `dumb` | a pipe, a log or a dumb terminal can't move the cursor |
| `sleep 0.01` works | animation ticks are 80 ms; a strictly POSIX `sleep` takes whole seconds |
| the terminal is at least 60 columns by 6 rows (`stty size`) | the rows must never wrap, or moving up three rows lands in the wrong place |

`stty` is given standard output to read, since under `curl | sh` standard
input is the script. A terminal it can't measure (no `stty`, or a size of
`0 0`) gets the plain transcript. `tput` is not asked: with no terminal to
read it answers its terminfo's 80 columns, whatever the width, and the
first version of the banner drew 78-column rows on a 64-column terminal
that way.

Colour is a separate decision, the one the installer always made: on a
terminal, not under `NO_COLOR`, not on a `dumb` one. `NO_COLOR` takes the
colour away and keeps the motion; it is about colour. Outside a UTF-8
locale every glyph has an ASCII spelling (`●` `*`, `✔` `+`, `✘` `x`, `·`
`-`, `…` `...`, `→` `->`, the gauge `[===>  ]`) and the live banner has no
egg: the same three rows, two columns in, with the gauge in brackets. A
`docker run -it` shell has no `LANG`, so this is not rare.

## The rows

The right-hand column starts two columns after the art's nine (column 13);
each row is cut to the terminal's width at start, never wrapped.

| Phase | Row 1 | Row 2 | The egg |
| --- | --- | --- | --- |
| start | | | rolls in, rocks once, stands |
| resolving the latest tag | `Resolving the latest release…` | where from, dim, without the `user:password@` a mirror's address can carry | stands |
| downloading | `Hatching…`, the gauge, the percentage | `2.1 of 9.4 MB · 3.6 MB/s · 3s left`, dim, from the first byte or the total | rocks, faster as it fills |
| stalled (2 s without a byte) | `Hatching…` in amber, no shimmer | `… · stalled for 4s`, the stall in amber; `stalled for 4s` alone before the first byte | holds still |
| verifying | `Verifying…` | `SHA256SUMS` while it is fetched, then the published `sha256`, cut as `4138a7d0bec3…416df5fc` | cracked |
| installing | `Installing…` | the binary's path | cracked |
| done | `✔ Hatched in 4s · 9.4 MB · sha256 verified` | the path, and `az → alter-zero` where linked | hatches, then the crest at rest |

Row 0 is the title in the title dress (`Alter Zero`, bold, washed from the
accent to the link blue) and, dim, the release tag once known and the
machine: `Linux x86_64`, `macOS Apple silicon`. On an upgrade the done row
reads `upgraded from 0.21.0` where it would give the size. The verb shimmers
as the app's status verb does, a band of light crossing it every two
seconds.

A row too wide for the terminal gives up whole facts, the least needed
first: row 0 its machine; the meter `left`, then the speed; the done row
`sha256 verified`, then the size; the path is cut from its start with `…`.
The gauge is 40 cells, fewer to fit, and gone below 8. What the rows are
given can't widen them either: a tag too long for row 0 is cut at its end,
and where from, like the path, at a `/`, or within its last name where that
alone is too long (a mirror's host with no path).

Under way, the meter's units follow the total: `MB` to one decimal from a
mebibyte, whole `KB` from a kibibyte, else bytes. Without a `Content-Length`
there is no total, so no gauge and no percentage: `2.1 MB · 3.6 MB/s`.

## The egg

The frames are the crest's own entrance (`src/app/mascot_motion.rs`,
`Crest`'s `ENTRANCE`), cut at the crack so the download fits between, one
80 ms tick a frame where the app holds some longer: rolling in from the
left a cell a tick, then upright, tipped left, upright and tipped right,
then standing. The crack waits for the egg to have rolled in, so an install
from a fast mirror still sees it arrive (`wait_entrance`, under half a
second). While the archive downloads it rocks — tipped left, upright,
tipped right for a tick each — once a period that runs from 1.5 s at the
start down to 0.55 s at the end. When the checksum is checked it shows
`EGG_CRACKED`, and when the binary is in place it plays the entrance from
the crack on: `BURST` 120 ms at full glow, `BURST_FADING` 120 ms, `FLARE`
120 ms, `RUFFLE` 90 ms, `FLARE` 260 ms, then the crest at rest, about
three quarters of a second.

The art wears the banner gradient, the accent to the link blue across its
nine columns, in truecolor; elsewhere the terminal's cyan. Glow lifts every
cell toward white by `glow × 0.9`, as `ui::header::art_spans` does, and a
spark is drawn in the shine colour outright. A failed install leaves the
egg dim, cracked when the checksum was the reason.

`ALTER_ZERO_MASCOT_ANIMATION`, set to any spelling of off, holds the egg
still as it does the app's mascot (`docs/screen/mascot.md`): it stands
throughout, with no roll, no rocking, no crack, no burst and no shimmer,
only the rows changing, and the crest at rest at the end.

### Colours on a background it can't see

The installer can't ask the terminal its background — under `curl | sh` its
standard input is the script — so the semantic colours stay the terminal's
own sixteen, which every theme makes readable on its own ground: `✔` green,
`✘` red, a stall yellow, dim as SGR 2, `az` cyan. Truecolor is kept for the
brand gradient (the art, the title, the verb, the gauge's filled cells), and
the shimmer's light is the terminal's default foreground rather than a
colour, so it is light on a dark ground and dark on a light one. A terminal
that sets `COLORFGBG` to a light background (`…;7` or `…;15`) gets the
sixteen colours throughout.

## Driving it from `sh`

`sh` has no threads, so the slow steps run in the background and the
script animates while it waits for them (`bg` runs the step, `tick` draws
each frame): resolving the latest tag, the archive, and `SHA256SUMS`. Every
80 ms it reads what it needs, repaints, and sleeps; a job that is done is
gone from `kill -0` (dash, busybox `sh` and bash all reap it while the loop
sleeps) and `wait` still hands back its exit status. Everything else — the
checksum, the copy, the binary's `--version` — is quick and runs in the
foreground between frames.

- **Progress** is the archive's size on disk (`wc -c`), and the total is the
  `Content-Length` of the last `2xx` response in the headers the fetch
  writes as they arrive: `curl -D`, or `wget -S` on standard error. The
  redirect from github.com comes first with `Content-Length: 0`, so a total
  is taken only from a successful response. curl runs with `-N`: without
  it, it holds back what it writes until a buffer fills, so a small archive
  read 0 bytes until it was whole, and a slow link was called stalled while
  bytes arrived.
- **Speed** is the bytes of the last whole second or more, so it changes
  once a second rather than flickering; time left is what is left at that
  speed. **Stalled** is two seconds with no new byte.
- **Time** comes from `/proc/uptime` read by the `read` builtin, a clock with
  10 ms steps that costs no process; where there is none (macOS), from the
  ticks counted, which runs a little slow since each tick also spends the
  time it takes to repaint.
- **A frame** moves up three rows, rewrites each with a clear to the end of
  the line, and is sent in one `printf` inside a synchronized update
  (`ESC [?2026h` … `l`), which terminals that don't know it ignore. The
  cursor is hidden while the banner is live.
- **Echo is off while it is live** (`stty -echo`, the settings saved with
  `stty -g` and put back when the banner settles). A key typed meanwhile
  echoed under the banner, where the cursor waits, and an Enter moved the
  cursor down a row: every frame after landed a row low and left a copy of
  the title row above. What is typed stays queued for the shell, as it
  would during any command. Echo comes back only to a terminal still as
  the banner left it: under `alter-zero update`, Ctrl+C ends the parent at
  once, and its shell can take the terminal back, with its own settings,
  while the installer is still settling. Putting the settings from before
  the banner over the prompt's would break the line being typed there.
- **Every way out puts the terminal back.** An `EXIT` trap shows the
  cursor, puts echo back, stops a fetch still running and removes the temp
  directory. Ctrl+C, Ctrl+\\, `TERM` and `HUP` settle the banner first and
  exit 130, 131, 143 or 129: `✘ Cancelled — nothing was installed`, or,
  once the binary was moved into place, `✘ Cancelled` over `{path} is in
  place`. Ctrl+\\ is trapped because its default ends `sh` without the
  `EXIT` trap, leaving the cursor hidden and the fetch running. A
  background job ignores both keys — `sh` starts it that way — so the trap
  stops it, or it would go on downloading into a deleted directory.
- **Nothing else may print while it is live.** A row the banner doesn't
  count moves the cursor under it, and the next repaint lands a row low,
  leaving a copy of the banner above. curl's own error goes to a file, a
  note (`az` left alone, a version the binary reports differently) waits
  until the banner has settled, and the closing block — the command to
  start it with, the `PATH` line, how to uninstall — follows unchanged. The
  shell's own standard error goes to a file in the temp directory until the
  banner settles: a key that ends the install also ends the program the
  shell was running, and dash, bash and busybox `sh` each report some such
  ends there (`Quit`, for a `sleep` or a `$(…)`). `tar` and the copy have
  their errors captured where they can fail, and the first line that says
  something becomes the failure's reason. A way out no step planned, as
  `set -e` takes, shows what the shell said under the banner.

## Failures

A checksum that doesn't match is the egg's own failure, told in its rows:

```
     ▟█▙     Alter Zero v0.22.0 · Linux x86_64
    ▝▞▞▞▖    ✘ Checksum mismatch — nothing was installed
    ▝███▘    published 4138a7d0bec3…416df5fc · computed 9f2c11e0a7b4…03be77d1

  The download is corrupt or was tampered with.
```

Where the row is narrower, the two sums are cut to `8…6`, then `6…4`
characters.

Any other failure after the banner (no asset for the machine, a `glibc`
too old, a directory that isn't writable) puts its first line in row 1,
`✘` and the reason with its first letter capitalized, with `Nothing was
installed.` under it, and its explanation below the banner; where a tool
said why (`tar` on an archive it can't read, `cp` on a full disk), its
first line is the explanation. A reason too long for the row becomes
`✘ Couldn't install Alter Zero` there and is printed in full below. A
mistake in the options fails before the banner and reads as it always did.

A download that fails says which way. Where the server answered 404 the
release has no such file: `No release asset for x86_64-unknown-linux-gnu at
v9.9.9`, or the checksum file is missing, with the address it looked at.
Anything else — no connection, a proxy, TLS — couldn't be downloaded
(`Could not download alter-zero-v0.22.0-….tar.gz`, `Could not reach
…/releases/latest`), and curl's first line says why: `curl: (6) Could not
resolve host: github.com`. wget, run with `-q`, says nothing, so the
address takes its place. An address is always shown without the
`user:password@` a mirror's address can carry, found where curl finds it:
curl takes `http:///user:pw@host`, `http:/user:pw@host`,
`http:user:pw@host` and a bare `user:pw@host` alike (a scheme counts only
where a `/` follows its colon), and none of them shows the password. An `@`
that reading leaves is one it can't place: in a path, or in an address curl
refuses, such as one with a leading space or a raw `/` in its password.
Whatever comes before it could be a credential, so everything up to the
last `@` is hidden behind the ellipsis: ` http://user:pw@host` shows as
`…@host`.

## The plain transcript

In a pipe — CI, `| tee`, `alter-zero update`'s smoke phase — and wherever
the banner can't be live, the banner is the crest at rest and each step is
one past-tense line, so a log reads top to bottom:

```
   ▙▄▙▄▟▄▟   Alter Zero
  ▝▜▄███▄▛▘  the one-line installer
    ▘▘ ▝▝

  ● Detected Linux x86_64 · glibc 2.39 (x86_64-unknown-linux-gnu)
  ● Resolved v0.22.0 · latest
  ● Downloading alter-zero-v0.22.0-x86_64-unknown-linux-gnu.tar.gz…
  ● Downloaded 9.4 MB in 2s
  ● Verified sha256 4138a7d0bec3…416df5fc matches the published value
  ● Installed ~/.local/bin/alter-zero · alter-zero 0.22.0
  ● Linked ~/.local/bin/az → alter-zero
```

On a terminal the bullets are coloured as the app's cells are — dim while a
step is under way, green once it is done — and in a pipe there are no
escape codes at all. A failure is the block it always was: `✘`, the reason,
what explains it, and `Nothing was installed.`

## Testing it

The release selftest (`scripts/release/selftest.sh`, section `install.sh`)
runs every path through the installer against the stand-in github.com
(`release_server.py`), piped, and reads the plain transcript. The live
banner is tested on a terminal of its own: `scripts/release/pty_run.py`
runs the installer on a pseudo-terminal of a given size and keeps every byte
it wrote, and the selftest reads those bytes for the egg, the crack and the
crest, `Hatched in`, the hidden cursor shown again, the checksum failure and
an archive `tar` can't read in the banner (the latter with `tar`'s reason
under it), no escape codes under `TERM=dumb`, no colour under `NO_COLOR`,
nothing but ASCII in the C locale, a live banner under `cat install.sh |
sh`, and the plain transcript where `stty` can't measure. For the frames
between, the stand-in server can be slowed: `RELEASE_SERVER_RATE` (bytes a
second) and `RELEASE_SERVER_STALL` (seconds to pause halfway through) apply
to the archives it serves, so one run shows the gauge, the meter and the
stall, and the bytes counted before it. `RELEASE_SERVER_HOLD` (seconds)
makes it take every connection and answer nothing: a run against it holds
the banner on the lookup, beside an address given with credentials that
must not reach the screen (again with three slashes after its scheme, and
with a leading space curl refuses, every frame painted read for it), and
fails in curl's words; on a 60-column terminal a mirror path and a pinned
tag too long for their rows must still fit them, every painted row's width
read from the bytes, and an address hidden up to its `@` one byte past its
row must be cut between characters, as dash cuts by the byte. `pty_run.py
--type WHEN KEYS` types on the terminal once the installer has written
`WHEN`, as a person would:
the slow run gets two Enters and a word, which must not reach the banner,
and two more runs are stopped with Ctrl+C and Ctrl+\\ while they download,
where neither the key nor the shell's report of what it ended (`Quit`) may
reach the screen. Each reports `stty -a` after it, so a run that leaves echo
off fails. One
more run has a stand-in turn canonical input off while the banner is live,
as a shell taking the terminal back would, and the installer must leave it
off. `pty_run.py` kills a command still running at its deadline (60 s,
`--limit SECONDS`) even after it has closed the terminal.

## Limits

- A terminal made narrower than the rows while the banner is live wraps
  them, and the repaint then lands in the wrong rows. The install itself is
  unaffected; the banner is only re-measured at start.
- A truecolor terminal with a light background that doesn't set
  `COLORFGBG` gets the gradient made for a dark one: legible, but pale.
- Without `/proc/uptime` the times are counted in ticks, so `Hatched in` and
  the speed read a little low.
- An installer killed outright (`kill -9`) can't put the terminal back: the
  cursor stays hidden and echo off until `reset` puts both back. `stty
  sane` brings back echo alone; `printf '\033[?25h'` shows the cursor.
- Ctrl+C under `alter-zero update` ends the parent at once (Rust's
  `Command::status` doesn't ignore it while it waits, as `system(3)` does),
  so the shell's prompt can come back before the installer has settled. The
  banner still settles and the terminal is put back, but the cursor ends a
  row below the prompt.
