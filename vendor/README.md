# vendored crates

## `syntect/` — syntect 5.3.0 with a parser loop guard

**syntect 5.3.0** as published on crates.io, with the two hunks of
[trishume/syntect#709](https://github.com/trishume/syntect/pull/709) applied.
`Cargo.toml` points at it through `[patch.crates-io]`.

- `src/parsing/parser.rs` — the fix. `parse_line` counts the matches in a row
  that leave the cursor where it was, and after 32 of them steps one character
  on (or ends the line), the same recovery syntect already uses for the one
  loop it does detect.
- `src/parsing/syntax_definition.rs` — `MatchIter::push_include` skips a
  context already on the include stack. No grammar two-face bundles has an
  include cycle, so this never fires today; it stays because #709 carries it
  and a grammar update could add one.

### Why

syntect 5.3.0 catches one kind of loop: a non-consuming pop at the stack depth
of the non-consuming push before it. A grammar can also keep matching
lookaheads that consume nothing in other ways (a `set`, or a push and a pop at
different depths), and then `parse_line` never returns. Highlighting runs on
the UI loop, so the TUI pinned a core and stopped reading keys. On `--resume`
that happened before the first keystroke, because the transcript cache
highlights every file cell when it warms. Ordinary Svelte is enough:

```svelte
<p>{count /* first
   second */}</p>
```

So is the line `:s@/` in Scala, from Sublime's Scala syntax tests. Both are
pinned by `highlight::tests::matches_that_never_advance_do_not_spin_the_parser`.

The guard only steps in after 32 matches in a row that consume nothing. Over
bat's syntax-test samples and this repository's own sources (855 files, 151
grammars) it changed nothing: the scopes are byte-identical with and without
the patch.

### Why vendored

#709 is unmerged and targets syntect master, whose `parse_line` returns
`ParseLineOutput` rather than 5.3.0's `Vec`, so the branch can't be used with
the released API. Delete `vendor/syntect`, the `[patch.crates-io]` block and
the `[profile.release.package.syntect]` override in `Cargo.toml` once a syntect
release carries the fix.

The vendored crate is a path dependency, so `Cargo.lock` no longer checksums
it. Review a change here like first-party code.

### Checking this copy

Everything but the two files above is byte-identical to the published crate:

```sh
curl -sSfL -o syntect-5.3.0.crate https://static.crates.io/crates/syntect/syntect-5.3.0.crate
sha256sum syntect-5.3.0.crate  # 656b45c05d95a5704399aeef6bd0ddec7b2b3531b7c9e900abbf7c4d2190c925
tar -xzf syntect-5.3.0.crate
diff -rq syntect-5.3.0/src vendor/syntect/src  # only parser.rs and syntax_definition.rs
for f in Cargo.toml LICENSE.txt Readme.md; do cmp syntect-5.3.0/$f vendor/syntect/$f; done
```

The published crate also carries tests, examples, benches and assets that are
not vendored. Its `Cargo.toml` still lists them as targets, which is harmless:
the vendored crate is not a workspace member, so nothing builds them.

## `crossterm/` — crossterm 0.29.0 terminal input fixes

**crossterm 0.29.0** as published on crates.io, with fixes to its Unix
event source and event stream. `Cargo.toml` points at it through `[patch.crates-io]`.

- `src/event/source/unix/mio.rs` — the fix. A read of the terminal that fills
  the 1024-byte buffer is noted (`tty_unread`), and `try_read` reads what
  such a read left behind (`read_unread`) before it waits on the terminal
  again. A hangup ends the read loop. The poll takes one readiness
  notification at a time so a resize cannot swallow a key or vice versa. An
  Esc read together with the sequence after it leaves that sequence whole.
- `src/event/stream.rs` — the blocking poll wakes the stream on a hangup.
  Both the worker and the immediate poll can be the first to see EOF.
- `src/terminal/sys/file_descriptor.rs` — `FileDesc::has_input`, the
  `FIONREAD` check that fix reads behind, for both of the crate's descriptor
  flavours (`rustix`, which this build uses, and `libc`).
- `src/terminal/sys/unix.rs` — a pair of redundant parentheses removed from
  `window_size`. Nothing about behaviour: a path dependency's warnings are
  printed on every clean build, a registry crate's are not.

Each change is marked `alter-zero patch` where it is made.

### Why

The event source waits for input with mio's `Poll`, which is edge-triggered:
it reports the terminal readable when input *arrives*, not while input
*remains*. On that report it reads 1024 bytes and returns the first event
parsed, without reading on. The events of that one read are handed out by the
calls that follow; when they run out it polls again, and the bytes a full
read left in the terminal are not news, so nothing is reported until another
key arrives.

So more than a kilobyte typed in one piece — a paste into a terminal with no
bracketed paste, a dictation tool's text, typeahead a stalled connection
delivers at once — reached the composer 1024 bytes per key press. A bracketed
paste never showed it: the parser returns no event until the paste's end, so
that read loop does run on.

The patched source reads on only while the terminal says it holds input. The
descriptor is not a non-blocking one (crossterm reads stdin as it finds it),
so a read with nothing to return would wait there for the next key — on the
loop thread, where the stream polls with a zero timeout.

`scripts/smoke.sh` Phase 161 types 3,200 bytes in one write and reads the
composer's last words; `examples/latency_probe.rs`'s `burst` scenario times
the same thing (`docs/performance/input-latency.md`).

### A resize and a key together

`try_read` returns as soon as it has an event. If mio delivered both a
resize and a key in that poll, the second notification went unhandled.
An edge-triggered poll could then sleep with input still queued. Asking
for one notification per poll leaves the other ready for the next call.
Phase 198 blocks a large overlay paint and queues both events before
draining the terminal (`docs/performance/input-latency.md`).

### Terminal hangup

The TUI restores blocking raw reads before starting the event stream.
With `VMIN=1` and `VTIME=0`, a zero-byte read means the terminal is gone.
If the process does not receive SIGHUP, retrying that read spins forever.
The blocking poll must tell the executor about EOF because an edge-triggered
poll need never report the closed descriptor again. The end of the stream
lets the session run its usual shutdown. Phase 197 closes the master of a
pseudo-terminal after a shell turn and waits for the app to exit.

### An Esc and the sequence behind it

Esc is one byte, `ESC`, and so is the start of an arrow key or of a focus
report. When both were read in one piece, `ESC ESC [ A`, the parser gave one
Esc for the first two bytes and dropped them together, and what was left of
the arrow, `[A`, was typed into the composer. That takes an Esc and the next
key arriving within one read: over a slow connection, or while the loop is
painting. Focus reports made it likelier, since the terminal sends one the
moment the user leaves, right behind the Esc they left with.

The patched parser keeps the second escape when a `[` or an `O` follows it in
the same read. Only those two open a sequence. Any other byte behind two Escs
is a key of its own, and reading it with the second Esc would make it an Alt
chord nobody pressed. `scripts/smoke.sh` Phase 161 sends an Esc, a ← and a
letter in one write; Phase 206 does the same with a focus report.

### Why vendored

0.29.0 is the latest release, and crossterm's master reads the terminal the
same way. Delete `vendor/crossterm`, its line in `[patch.crates-io]` and the
`[profile.release.package.crossterm]` override in `Cargo.toml` once a
crossterm release reads a burst whole, preserves simultaneous readiness
notifications, ends its stream on hangup and keeps the sequence behind an Esc.
Check that ratatui's own crossterm requirement moves with it, since the
patch replaces the one crate both depend on.

The vendored crate is a path dependency, so `Cargo.lock` no longer checksums
it. Review a change here like first-party code.

### Checking this copy

Everything but the four files above is byte-identical to the published
crate:

```sh
curl -sSfL -o crossterm-0.29.0.crate https://static.crates.io/crates/crossterm/crossterm-0.29.0.crate
sha256sum crossterm-0.29.0.crate  # d8b9f2e4c67f833b660cdb0a3523065869fb35570177239812ed4c905aeff87b
tar -xzf crossterm-0.29.0.crate
diff -rq crossterm-0.29.0/src vendor/crossterm/src  # only the four files above
for f in Cargo.toml LICENSE README.md; do cmp crossterm-0.29.0/$f vendor/crossterm/$f; done
```

The published crate also carries examples and docs that are not vendored. Its
`Cargo.toml` still lists the examples as targets, which is harmless: the
vendored crate is not a workspace member, so nothing builds them.
