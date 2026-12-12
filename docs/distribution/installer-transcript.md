# The installer's transcript

**On a terminal, `install.sh` tells the install the way the app tells a
turn.** Each step settles into a cell, a `●` and a past-tense verb, and while
a step is under way the app's own status line sits under the cells: the
`gravity` spinner, a shimmering verb and its numbers in parentheses. While the
archive downloads, a bar hangs under the status line on `⎿`:

```
   ▙▄▙▄▟▄▟
  ▝▜▄███▄▛▘  Alter Zero
    ▘▘ ▝▝    the one-line installer

  ● Detected Linux x86_64 · glibc 2.39 (x86_64-unknown-linux-gnu)
  ● Resolved v0.22.0 · latest
  ⣀⣀⣀⣀⣤⣀⣀⣀ Downloading… (1s · ↓ 4.6 of 9.4 MB · 4.4 MB/s · 2s left)
    ⎿  ━━━━━━━━━━━━━━━━━━━━━━━━╸━━━━━━━━━━━━━━━━━━━━━━━━━   49%
```

The status line and the bar are repainted in place. A finished step is
written above them as a cell and never changes again, so what stays in the
scrollback is the transcript:

```
  ● Detected Linux x86_64 · glibc 2.39 (x86_64-unknown-linux-gnu)
  ● Resolved v0.22.0 · latest
  ● Downloaded alter-zero v0.22.0 (9.4 MB in 2s)
  ● Verified sha256 4138a7d0bec3…416df5fc matches the published value
  ● Installed ~/.local/bin/alter-zero
  ● Linked ~/.local/bin/az → alter-zero
```

It replaced curl's own `--progress-bar` (an unstyled `####… 100.0%` row the
width of the terminal, left in the scrollback; wget showed nothing) and the
`→ Platform`/`→ Release` step rows, whose `→` means a selection everywhere
else in the app (`docs/architecture/tui-design.md` *Glyphs*). It was chosen
from four directions mocked up side by side; the others were the crest
hatching from an egg beside the title, a checklist card with one bar for the
whole install, and a single line that rewrites itself. The transcript won
for speaking the app's own language: someone who has watched a turn already
knows how to read it.

The release side of the installer (what it downloads and checks, and why it
is POSIX `sh`) is `docs/distribution/release.md` *The installers*.

## Live or plain

`setup_looks` decides once, before the banner, whether the status line is
**live** (repainted in place) or the install is told as a **plain
transcript**, the same cells with no status line:

| Live needs | Why |
| --- | --- |
| standard output is a terminal, and `TERM` is not `dumb` | a pipe, a log or a dumb terminal can't move the cursor |
| `sleep 0.01` works | the status line ticks every 80 ms; a strictly POSIX `sleep` takes whole seconds |
| the terminal is at least 50 columns by 3 rows (`stty size`) | the status line and the bar must never wrap, or moving up to repaint them lands in the wrong row |

`stty` is given standard output to read, since under `curl | sh` standard
input is the script. A terminal it can't measure (no `stty`, or a size of
`0 0`) gets the plain transcript. `tput` is not asked: with no terminal to
read it answers its terminfo's 80 columns whatever the width, and a status
line drawn 80 columns wide on a narrower terminal wraps.

Colour is a separate decision, the one the installer always made: on a
terminal, not under `NO_COLOR`, not on a `dumb` one. `NO_COLOR` takes the
colour away and keeps the motion; it is about colour. Outside a UTF-8 locale
every glyph has an ASCII spelling (`●` `*`, `⎿` `|_`, `·` `-`, `…` `...`,
`→` `->`, the spinner `|/-\`, the bar `[===>  ]`). A `docker run -it` shell
has no `LANG`, so this is not rare.

## The cells

A cell is two columns in, its bullet, then its verb in bold and what it
did. The bullet is green once the step is done and red when it failed, as
the app colours a tool's `●`; the rest is the terminal's text, with what is
secondary dim.

| Step | Cell |
| --- | --- |
| the machine | `● Detected Linux x86_64 · glibc 2.39 (x86_64-unknown-linux-gnu)`, the target dim |
| the release | `● Resolved v0.22.0 · latest`, or `· pinned` for `--version`, dim |
| the archive | `● Downloaded alter-zero v0.22.0 (9.4 MB in 2s)`, the size and time dim |
| the checksum | `● Verified sha256 4138a7d0bec3…416df5fc matches the published value`, all but the sum dim |
| the binary | `● Installed ~/.local/bin/alter-zero`, and `· upgraded from 0.21.0`, dim, over an older one |
| the link | `● Linked ~/.local/bin/az → alter-zero`, where `az` was laid down or kept |

A note (`az` left alone, a version the binary reports differently, the
`PATH` line) follows the cells on a yellow `!`, aligned with their verbs,
and the closing block (the command to start it with, then `/login` and
`/model` in the accent, then how to uninstall) follows the notes. A cell is
written whole and may wrap on a narrow terminal; only the live rows have to
fit.

## The status line

While a step is under way, one row under the cells says so, as the app's
status line does (`docs/screen/status-indicator.md`): the spinner, a space,
the verb and, while the archive downloads, its facts in parentheses.

- **The spinner** is `gravity`, the app's default
  (`docs/screen/spinner.md`): eight braille cells, a floor of dots along
  the bottom, dim, and a 2 × 2 dot ball hopping along it, four hops to a
  2.4 s round trip. The ball wears the banner gradient by where it is, cyan
  at the left wall to blue at the right, and the cell it is in takes its
  colour. Its curves are `ui::wrap::ping_pong` and `ui::wrap::hop` in whole
  milliseconds, so the installer's frames are the app's. Outside UTF-8 it
  is `|/-\` turning every 100 ms.
- **The verb** is `Resolving the latest release…`, `Downloading…`,
  `Verifying…` or `Installing…`, bold, and shimmers as the app's does: a
  band of light crosses it every two seconds. In truecolor the band is the
  app's raised cosine, five columns either side of its crest, blending the
  gradient toward the text colour by up to 0.9; in sixteen colours the verb
  is cyan and the band, five columns wide, is the terminal's own
  foreground. While the download is stalled the verb is amber and still.
- **The facts** are the download's: how long it has run (from 1 s on), then
  `↓` and the count, `4.8 of 9.4 MB`, then the speed and the time left at
  it, `5.6 MB/s · 1s left`, joined by ` · ` and dim. Two seconds without a
  byte replace the speed and time with `stalled for 4s` in amber. The units
  follow the total: `MB` to one decimal from a mebibyte, whole `KB` from a
  kibibyte, else bytes; without a `Content-Length` there is no total, so the
  count is what has come (`↓ 2.1 MB`) and there is no time left.

A status line too wide for the terminal gives up whole facts, the least
needed first: the time left, the speed, the clock, and while stalled the
count, which keeps `stalled for` in view to the end.

## The bar

While the archive downloads and its size is known, a second row hangs under
the status line: four columns in, the `⎿` corner dim, the bar, and the share
downloaded. The bar is 50 cells, fewer to fit: a heavy line, `━` across the
gradient (cyan without truecolor) up to a `╸` that fills half a cell, over a
dim `━` for what is still to come, so it moves in half cells; the share is a
whole percent rounded down, as the app's are. Without colour the two halves
of a line would look the same, so under `NO_COLOR` what is still to come is
the light `─`. Outside UTF-8 the bar is `[====>     ]`, its fill cyan. The
row goes with the download: once the archive is whole, the cell
`Downloaded` takes its place.

## Colours on a background it can't see

The installer can't ask the terminal its background (under `curl | sh` its
standard input is the script), so the semantic colours stay the terminal's
own sixteen, which every theme makes readable on its own ground: a done
`●` green, a failed one red, a stall yellow, dim as SGR 2. Truecolor is kept
for the brand gradient (the crest, the title, the ball, the verb, the bar's
filled cells) and the shimmer, which is made for a dark ground. A terminal
that sets `COLORFGBG` to a light background (`…;7` or `…;15`) gets the
sixteen colours throughout.

## Driving it from `sh`

`sh` has no threads, so the slow steps run in the background and the script
ticks while it waits for them (`bg`): resolving the latest tag, the
archive, and `SHA256SUMS`. Every 80 ms it reads what it needs, repaints, and
sleeps; a job that is done is gone from `kill -0` (dash, busybox `sh` and
bash all reap it while the loop sleeps) and `wait` still hands back its exit
status. Everything else (the checksum, the copy, the binary's `--version`)
is quick and runs in the foreground between frames.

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
- **A frame** (`paint`) moves up to the status line, rewrites each live row
  with a clear to its end, clears what is below, and goes out in one
  `printf` inside a synchronized update (`ESC [?2026h` … `l`), which
  terminals that don't know it ignore. **A cell** (`commit`) is written in
  the same update: up to the status line, a clear to the end of the screen,
  the cell, and the live rows again under it, so a step's cell takes the
  place of its status line without a frame in between. The cursor is hidden
  while the status line is live.
- **Echo is off while it is live** (`stty -echo`, the settings saved with
  `stty -g` and put back once the last cell is written). A key typed
  meanwhile would echo where the cursor waits under the live rows, and an
  Enter would move the cursor down a row: every frame after would land a row
  low and leave a copy of the status line above it. What is typed stays
  queued for the shell, as it would during any command. Echo comes back
  only to a terminal still as the installer left it: under `alter-zero
  update`, Ctrl+C ends the parent at once, and its shell can take the
  terminal back, with its own settings, while the installer is still
  writing its last cell. Putting the settings from before over the prompt's
  would break the line being typed there.
- **Every way out puts the terminal back.** An `EXIT` trap shows the
  cursor, puts echo back, stops a fetch still running and removes the temp
  directory. Ctrl+C, Ctrl+\\, `TERM` and `HUP` write a red `● Cancelled`
  cell in the status line's place first, over `⎿  Nothing was installed.`
  or, once the binary was moved into place, `⎿  {path} is in place`, and
  exit 130, 131, 143 or 129. Ctrl+\\ is trapped because its default ends
  `sh` without the `EXIT` trap, leaving the cursor hidden and the fetch
  running. A background job ignores both keys (`sh` starts it that way), so
  the trap stops it, or it would go on downloading into a deleted
  directory.
- **Nothing else may print while it is live.** A row the live rows don't
  count moves the cursor under them, and the next repaint leaves a copy of
  the status line behind. curl's own error goes to a file, a note waits
  until the last cell is written, and the shell's own standard error goes to
  a file in the temp directory until then: a key that ends the install also
  ends the program the shell was running, and dash, bash and busybox `sh`
  each report some such ends there (`Quit`, for a `sleep` or a `$(…)`).
  `tar` and the copy have their errors captured where they can fail and hung
  under the failure's cell. A way out no step planned, as `set -e` takes,
  shows what the shell said under the live rows.

## Failures

A failure is a cell like any other, with a red bullet, and what explains it
hangs under it on `⎿`, as the app hangs a tool's result. A checksum that
doesn't match names both sums:

```
  ● Checksum mismatch for alter-zero-v0.22.0-x86_64-unknown-linux-gnu.tar.gz
    ⎿  published 4138a7d0bec3…416df5fc
       computed  9f2c11e0a7b4…03be77d1
       The download is corrupt or was tampered with. Nothing was installed.
```

On a terminal the sums are cut as the `Verified` cell cuts one, so the eye
can set them side by side; in the plain transcript they are whole, since a
log is read later and searched. Any other failure (no asset for the machine,
a `glibc` too old, a directory that isn't writable, an unknown option) puts
its reason in the cell, its first letter capitalized, and hangs its
explanation and `Nothing was installed.` under it, with no blank rows. Where
a tool said why (`tar` on an archive it can't read, `cp` on a full disk), its
own words are the explanation.

```
  ● No release asset for x86_64-unknown-linux-gnu at v9.9.9
    ⎿  Looked for https://github.com/linuztx/alter-zero/releases/download/…
       Nothing was installed.
```

On a terminal the failure takes the status line's place; in the plain
transcript it goes to standard error, as it always did.

## The plain transcript

In a pipe (CI, `| tee`, `alter-zero update`'s smoke phase) and wherever the
status line can't be live, the cells are the same and nothing is repainted.
One more line says what is being downloaded before the wait, since there is
no status line to say it:

```
   ▙▄▙▄▟▄▟
  ▝▜▄███▄▛▘  Alter Zero
    ▘▘ ▝▝    the one-line installer

  ● Detected Linux x86_64 · glibc 2.39 (x86_64-unknown-linux-gnu)
  ● Resolved v0.22.0 · latest
  ● Downloading alter-zero-v0.22.0-x86_64-unknown-linux-gnu.tar.gz…
  ● Downloaded alter-zero v0.22.0 (9.4 MB in 2s)
  ● Verified sha256 4138a7d0bec3…416df5fc matches the published value
  ● Installed ~/.local/bin/alter-zero
  ● Linked ~/.local/bin/az → alter-zero
```

The banner is the crest at rest with the title and its line seated beside
its lower two rows, as the app seats a two-row header
(`docs/screen/header.md`), on a terminal and in a pipe alike. On a terminal
that isn't live the bullets are coloured, `Downloading` dim while it is
under way; in a pipe there are no escape codes at all.

## Testing it

The release selftest (`scripts/release/selftest.sh`, section `install.sh`)
runs every path through the installer against the stand-in github.com
(`release_server.py`), piped, and reads the plain transcript. The live
status line is tested on a terminal of its own: `scripts/release/pty_run.py`
runs the installer on a pseudo-terminal of a given size and keeps every byte
it wrote, and the selftest reads those bytes for the cells, the spinner's
track, the hidden cursor shown again, the checksum failure and an archive
`tar` can't read as cells, no
escape codes under `TERM=dumb`, no colour under `NO_COLOR`, nothing but
ASCII in the C locale, a live status line under `cat install.sh | sh`, and
the plain transcript where `stty` can't measure. For the frames between,
the stand-in server can be slowed: `RELEASE_SERVER_RATE` (bytes a second)
and `RELEASE_SERVER_STALL` (seconds to pause halfway through) apply to the
archives it serves, so one run shows the bar, the facts and the stall, and
the bytes counted before it. `pty_run.py --type WHEN KEYS` types on the
terminal once the installer has written `WHEN`, as a person would: the slow
run gets two Enters and a word, which must not reach the screen, and two
more runs are stopped with Ctrl+C and Ctrl+\\ while they download, where
neither the key nor the shell's report of what it ended (`Quit`) may reach
the screen. Each reports `stty -a` after it, so a run that leaves echo off
fails. One more
run has a stand-in turn canonical input off while the status line is live,
as a shell taking the terminal back would, and the installer must leave it
off.

## Limits

- A terminal made narrower than the live rows while they are live wraps
  them, and the repaint then lands in the wrong rows. The install itself is
  unaffected, and the cells already written stay as they are; the terminal
  is only measured at start.
- A truecolor terminal with a light background that doesn't set
  `COLORFGBG` gets the gradient and shimmer made for a dark one: legible,
  but pale.
- Without `/proc/uptime` the times are counted in ticks, so the
  `Downloaded` cell's time and the speed read a little low.
- An installer killed outright (`kill -9`) can't put the terminal back: the
  cursor stays hidden and echo off until `reset` or `stty sane`.
- Ctrl+C under `alter-zero update` ends the parent at once (Rust's
  `Command::status` doesn't ignore it while it waits, as `system(3)` does),
  so the shell's prompt can come back before the installer has written its
  `Cancelled` cell. The terminal is still put back, but the cursor ends a
  row below the prompt.
