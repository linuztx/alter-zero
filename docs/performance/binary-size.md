# Binary size — the binary a release ships

Every way of installing Alter Zero downloads the same file: `install.sh`, the
npm platform packages, `alter-zero-bin` and the Docker image all unpack the
release archive `scripts/release.sh build` makes (`docs/distribution/release.md`). Its size
is a download for every install and a disk cost for every machine, so it was
measured before anything changed, the way `docs/performance/build-time.md` measures
compile time and `docs/performance/memory.md` measures RSS: what the bytes are, which
knobs move them, and what each knob costs at runtime. This page is that
measurement, taken twice — the second time on the code as it had grown since
the first — what each round changed, and what each refused.

| x86_64 Linux | the binary | the release archive |
| --- | --- | --- |
| before the first round (`release`) | 25,560,432 | 10,081,762 |
| after it (`dist`: whole-program LTO) | 18,599,080 | 8,601,400 |
| before the second round, the code grown since | 21,013,352 | 9,670,918 |
| **after it (`dist`: optimised for size but for the hot crates, stripped)** | **12,694,376** | **6,484,041** |

## The measurement

Everything here ran on one x86_64 Linux machine (4 cores, 15 GB, rustc
1.94.1, the pinned toolchain, linking with its bundled `rust-lld`). The first
round's baseline is what `scripts/release.sh build` built then:
`cargo build --release --locked --config profile.release.incremental=false`.
The second round's is the `dist` profile the first one made, at commit
`e1f4da9`.

- **The file and its download.** The binary's bytes, `gzip -n -9` of it (what
  `package_dist` compresses an asset with) and, for the before and after, the
  release archive itself, packaged by `package_dist` with its `LICENSE`,
  `README.md` and `CHANGELOG.md`.
- **Where the bytes are.** `readelf -S`, grouped: code (`.text`,
  `.text.idle`), read-only data (`.rodata`), unwind tables (`.eh_frame`,
  `.eh_frame_hdr`, `.gcc_except_table`), relocated data (`.data.rel.ro` and
  the `.rela.dyn` relocations a position-independent executable needs to fix
  it up at load) and the symbol table (`.symtab`, `.strtab`).
- **Whose code it is.** The first round used `cargo bloat --release
  --crates`, which attributes by symbol name, so code inlined into another
  crate counts toward that crate. The second summed the size `nm -S` gives
  each function by the crate its name starts with, on builds that keep their
  symbol table: coarser still after fat LTO, but the same reading on both
  sides of a change.
- **What a knob costs at runtime.** `perf_probe`'s whole-render column
  (`ui::message_lines` over a 50- to 1600-line code reply, five runs averaged
  per size), the proxy `docs/performance/build-time.md` judged `lto = "off"` by. Each
  build's probe ran in rotation with the others on an otherwise idle machine
  — seven rounds in the first measurement, five in the second — and the
  tables give the median per size. The second round also timed keystrokes
  under a streaming reply with `latency_probe` (`docs/performance/input-latency.md`),
  the app's own picture paths with `picture_paths_probe`, and an idle
  session's resident memory with `scripts/text_layout.sh measure`
  (`docs/performance/text-layout.md`).

Every knob was tried as a profile defined on the command line, so Cargo.toml
did not change until the numbers were in (the second round's inherit `dist`):

```bash
cargo build --locked --profile x --bin alter-zero \
  --config 'profile.x.inherits="release"' --config 'profile.x.incremental=false' \
  --config 'profile.x.lto="fat"' --config 'profile.x.codegen-units=1'
```

## The first round: whole-program LTO

### Where the bytes were

The baseline binary, 25,560,432 bytes:

| | bytes | share |
| --- | --- | --- |
| code | 14,081,248 | 55.1% |
| read-only data | 2,828,956 | 11.1% |
| unwind tables | 2,433,028 | 9.5% |
| relocated data | 1,324,944 | 5.2% |
| symbol table | 4,811,923 | 18.8% |
| everything else | 80,333 | 0.3% |
| `gzip -9` | 10,012,965 | |
| the release archive | 10,081,762 | |

The code by crate (`cargo bloat`, of 13.4 MiB of `.text`):

| crate | size | share |
| --- | --- | --- |
| `alter_zero` | 6.4 MiB | 47.4% |
| `std` | 1.7 MiB | 12.5% |
| `reqwest` | 465 KiB | 3.4% |
| `rustls` | 440 KiB | 3.2% |
| `image_webp` | 386 KiB | 2.8% |
| `image` | 347 KiB | 2.5% |
| `regex_automata` | 317 KiB | 2.3% |
| `ring` | 286 KiB | 2.1% |
| `arboard` | 241 KiB | 1.8% |
| `regex_syntax` | 217 KiB | 1.6% |
| `aho_corasick` | 189 KiB | 1.4% |
| `wl_clipboard_rs` | 144 KiB | 1.0% |
| `zune_jpeg` | 135 KiB | 1.0% |
| `tokio` | 132 KiB | 1.0% |
| `toml_edit` | 131 KiB | 1.0% |

Three things fell out of it.

**Half the code is the app's own.** No single dependency is the problem: the
largest, `reqwest` and `rustls`, are about 3% of the code each. So the lever
that reaches the most bytes is how the whole program is optimised, not which
features a dependency is built with — and the trims `docs/performance/build-time.md`
already made (`syntect`'s file loaders, `ratatui`'s calendar, `toml`'s
serializer) had taken the obvious unused features out.

**A fifth of the file is symbol names, and much of that is how the program
was cut into codegen units.** 26,147 function symbols with a median name of
91 bytes; 3,566 of them carry a `.llvm.<hash>` suffix, which thin LTO adds
when it promotes a function so another unit can call it; 7,342 anonymous
constants got a symbol of their own the same way
(`anon.<hash>.<n>.llvm.<hash>`); and 15,839 `GCC_except_table` labels mark
the unwind data of the functions they follow.

**The hook matchers carried a whole regex engine's fast paths.**
`regex-automata`, `regex-syntax` and `aho-corasick` come to 723 KiB of code,
for a matcher that is tried against a tool name (`src/hooks/matcher.rs`, the
crate's only regex), and much of it is machinery for searching long texts
quickly.

What did not need looking at: the files embedded with `include_str!` (the
prompts, the built-in skills, `providers.toml`) are 146 KB together, and of
`two-face`'s two 0.98 MB syntax dumps only the newline-mode one the
highlighter loads is linked — nothing calls `extra_no_newlines`, so the
linker already drops its dump.

### `[profile.dist]`: the release build gets fat LTO over one codegen unit

```toml
[profile.dist]
inherits = "release"
incremental = false
lto = "fat"
codegen-units = 1
```

`release` optimises each crate on its own, split into sixteen codegen units
joined by thin LTO. Fat LTO over a single unit hands LLVM the whole program —
every crate, `std` included — as one module, so code no caller reaches goes
whatever crate it is in, a generic used by many units is no longer copied
into each, and inlining crosses every crate boundary. The profiles tried:

| profile | file | `gzip -9` | code | unwind | relocated | symbols | cold build | peak memory |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `release` (the baseline) | 25,560,432 | 10,012,965 | 14,081,248 | 2,433,028 | 1,324,944 | 4,811,923 | 2 min 17 s | 1.7 GB |
| thin LTO across crates | 25,195,792 | 10,026,631 | 14,264,384 | 2,233,224 | 1,273,864 | 4,523,717 | 2 min 9 s | 1.7 GB |
| fat LTO, 16 units | 19,978,968 | 8,932,170 | 12,720,960 | 1,519,312 | 878,792 | 2,096,937 | 3 min 41 s | 2.0 GB |
| **fat LTO, 1 unit** | **19,167,696** | **8,750,011** | **12,338,112** | **1,367,172** | **859,632** | **1,851,041** | 4 min 26 s | 1.9 GB |

(A cold build is every dependency and the crate from an empty target
directory; peak memory is the largest single process, from `getrusage`. The
baseline's two were taken again on the final manifest, since its first build
shared the machine with another for part of the run; `dist` itself built in
the same 4 min 26 s either way.)

Every section shrinks, not only the code. Fewer, larger functions mean fewer
unwind entries (−44%), and the symbol table falls by 62%: the thin-LTO
suffixes and the promoted constants are gone, and inlining left half as many
functions to name — 26,147 down to 12,857, every one that remains still
named. Thin LTO
across crates, the other common setting, moved almost nothing, and a single
codegen unit is worth its 45 seconds over sixteen: 0.81 MB.

And it is faster, not slower, which is the same finding `docs/performance/build-time.md`
made from the other side: switching `release`'s thin-local LTO off cost the
render path 7–19%, because the cross-unit inlining went with it, and
whole-program LTO is more of that inlining:

| code lines | `release` | `dist` |
| --- | --- | --- |
| 50 | 19.1 ms | 18.2 ms (−4.5%) |
| 100 | 35.3 ms | 34.0 ms (−3.8%) |
| 200 | 74.8 ms | 65.1 ms (−12.9%) |
| 400 | 146.0 ms | 135.9 ms (−6.9%) |
| 800 | 305.6 ms | 270.6 ms (−11.5%) |
| 1200 | 447.1 ms | 408.6 ms (−8.6%) |
| 1600 | 580.9 ms | 543.3 ms (−6.5%) |

(Measured before the `regex` trim below, which reaches nothing on the render
path.)

**Why it is a profile of its own.** Fat LTO re-optimises the whole program on
every link, so it cannot be incremental: a one-function change to
`src/update.rs` took 3 min 41 s to rebuild in `dist`. `release` exists to
rebuild after an edit in ~10 s (`docs/performance/build-time.md`), and every
`cargo run --release --example …` probe builds in it; with fat LTO there,
each would pay those minutes. A release is built once per target, so the
extra two minutes fall on the release workflow, not on a developer. So
`release` stays the developer's profile, `dist` is the shipped one, and
`scripts/release.sh build` is `cargo build --profile dist --locked --target T`. The binary lands in
`target/{T}/dist/` (`target/dist/` without `--target`), which
`update::is_cargo_build_dir` also knows for a build directory, so
`alter-zero update` refuses to overwrite one (`docs/distribution/update.md`).

The cross-compiles need nothing new: rustc runs the LTO itself, before the
link, so `aarch64-linux-gnu-gcc` and Apple's linker are handed ordinary
object files, and the C code (`ring`'s, oniguruma's) arrives as the same
static archives as before. The macOS sizes were not measured here; the
profile is the same on every target.

### `regex` without `perf`

The matchers' `regex` was built without its `perf` features — the lazy and
one-pass DFAs, the bounded backtracker, the literal prefilters — each of
which only makes a search faster; the PikeVM every build keeps finds the same
matches. On the `dist` build that took 19,167,696 → **18,599,080 bytes**
(−0.57 MB, 403 KB of it code). The second round went further and dropped the
crate.

### Where that left the release

| | before | after | |
| --- | --- | --- | --- |
| the binary | 25,560,432 | 18,599,080 | −27.2% |
| code | 14,081,248 | 11,934,720 | −15.2% |
| read-only data | 2,828,956 | 2,698,588 | −4.6% |
| unwind tables | 2,433,028 | 1,322,748 | −45.6% |
| relocated data | 1,324,944 | 831,832 | −37.2% |
| symbol table | 4,811,923 | 1,769,014 | −63.2% |
| the release archive | 10,081,762 | 8,601,400 | −14.7% |
| cold build, 4 cores | 2 min 17 s | 4 min 26 s | +2 min 9 s |

The archive shrinks less than the binary because what went first is what
compressed best: symbol names and unwind tables are repetitive text, the code
that remains is not.

## The second round: optimised for size but for the hot crates

### Where the bytes were

The `dist` binary at `e1f4da9`, 21,013,352 bytes — 2.4 MB more than the
first round left, what the app had gained since:

| | bytes | share |
| --- | --- | --- |
| code | 13,680,533 | 65.1% |
| read-only data | 2,895,196 | 13.8% |
| unwind tables | 1,520,148 | 7.2% |
| relocated data | 866,912 | 4.1% |
| symbol table | 2,007,824 | 9.6% |
| everything else | 37,223 | 0.2% |
| `gzip -9` | 9,577,036 | |
| the release archive | 9,670,918 | |

The code by crate (`nm -S`, of 13.6 MB of named functions; `core` and
`alloc` are mostly their generics, instantiated for this program's types):

| crate | size | share |
| --- | --- | --- |
| `alter_zero` | 6.00 MB | 44.2% |
| `core` | 1.95 MB | 14.4% |
| `std` | 0.76 MB | 5.6% |
| C (oniguruma, `ring`) and unattributed | 0.63 MB | 4.7% |
| `alloc` | 0.46 MB | 3.4% |
| `rustls` | 0.37 MB | 2.7% |
| `image_webp` | 0.32 MB | 2.4% |
| `image` | 0.31 MB | 2.3% |
| `zune_jpeg` | 0.25 MB | 1.8% |
| `regex_syntax`, `regex_automata`, `regex` | 0.25 MB | 1.8% |

Three things fell out of it.

**Two thirds of the file is code, all of it optimised for speed.**
`opt-level = 3` inlines, unrolls and vectorises every function alike. What a
person waits on — a frame drawn, a keystroke echoed, a picture decoded —
spends most of its time in a small part of it: the highlighter, the drawing
crates, the codecs. The rest — turn plumbing, providers, pickers, the config
and session files — runs once per thing a person does. The app's own crate,
6.0 MB of it, is both: mostly that plumbing, but the markdown and the
viewport every frame goes through are in it too.

**A second regex engine.** The hook matchers' `regex`, trimmed in the first
round, was still 0.96 MB of the file with its Unicode tables, while the
highlighter already links oniguruma.

**The symbol table was a tenth of the file**, 2.0 MB, kept so a backtrace
would name functions.

### Hook matchers on oniguruma: −0.96 MB

`src/hooks/matcher.rs` compiles a matcher with `onig`, the crate syntect
already builds for highlighting, with the same features, in oniguruma's Perl
syntax — so `regex` and `regex-automata` leave the build and nothing new is
compiled. The syntax, the backtracking cap that replaces `regex`'s
linear-time guarantee, and the one spelling lost (`(?P<name>…)`) are in
`docs/extensions/hooks.md`; `hooks::matcher`'s tests pin that matchers
select what they selected, and that the lookaround a Claude Code matcher may
use now compiles. On `dist`, 21,013,352 → 20,051,424 bytes: 0.33 MB of code,
0.26 MB of read-only data and 0.27 MB of relocated data — 6,130 relocations
fewer for the loader to apply at every start.

### `opt-level = "z"`, the hot crates at `3`: −4.5 MB

The first round refused `opt-level = "s"` for slowing the render path, and
named a per-crate `"s"` for the dependencies far from it as the lever left if
size ever mattered more. Measured on this code that lever is small — 0.50 MB
for nearly sixty crates (the clipboard, HTTP and TLS stacks, `url` and its ICU
tables, `toml`, `chrono`) — because the dependencies are a minority of the
code. Inverted, it is not: `"z"` for everything, and `3` kept for the crates
a frame, a highlight or a decode spends its time in.

| `dist` with | binary | `gzip -9` | code | the render path, against `3` |
| --- | --- | --- | --- | --- |
| `opt-level = 3` | 20,051,424 | 9,275,057 | 13,347,941 | |
| `"s"` for the cold dependencies ¹ | 20,515,344 | 9,361,481 | 13,117,788 | not measured |
| `"s"` everywhere ¹ | 16,806,680 | 7,756,781 | 9,443,952 | +13.5% to +23.3% |
| `"z"` everywhere | 15,397,608 | 7,032,378 | 7,632,479 | +28.6% to +44.4% |
| **`"z"`, the hot crates at `3`** | **15,533,480** | **7,131,608** | **7,931,752** | **−0.8% to +3.3%** |

¹ Built before the matchers moved, so `regex`'s 0.96 MB is in it: set it
against 21,013,352.

The render path, the median of five rounds:

| code lines | `3` | `"z"`, hot at `3` | `"s"` | `"z"` |
| --- | --- | --- | --- | --- |
| 50 | 17.1 ms | 17.3 ms (+1.1%) | 20.1 ms (+17.3%) | 24.7 ms (+44.4%) |
| 100 | 32.9 ms | 32.6 ms (−0.8%) | 38.1 ms (+15.9%) | 42.3 ms (+28.6%) |
| 200 | 65.2 ms | 64.9 ms (−0.4%) | 74.0 ms (+13.5%) | 85.1 ms (+30.5%) |
| 400 | 128.9 ms | 133.0 ms (+3.2%) | 153.4 ms (+19.1%) | 169.7 ms (+31.7%) |
| 800 | 258.0 ms | 262.4 ms (+1.7%) | 313.0 ms (+21.3%) | 349.7 ms (+35.5%) |
| 1200 | 395.5 ms | 393.3 ms (−0.6%) | 473.3 ms (+19.7%) | 514.5 ms (+30.1%) |
| 1600 | 507.9 ms | 524.8 ms (+3.3%) | 626.0 ms (+23.3%) | 699.8 ms (+37.8%) |

`"z"` everywhere is the smallest, and draws a long code reply a third slower:
it is the level that trades the most speed for size — it inlines least of
all — and the render path is exactly the code that pays for that. Keeping
the hot crates at `3` gives back 0.14 MB of the saving and all of that
speed. The crates are `[profile.dist.package]` in Cargo.toml:

- **Highlighting** — `onig_sys` (oniguruma's C) and `onig`, `syntect`, and
  `two-face`, whose loader reads the grammar dump on first use.
- **Drawing** — `ratatui` and its three parts, `crossterm`, `unicode-width`,
  `unicode-segmentation`, `unicode-truncate` and `memchr`.
- **Pictures** — the decoders a Ctrl+V paste, a `read` of a picture and an
  inline image go through (`image`, `png`, `fdeflate`, `miniz_oxide`,
  `crc32fast`, `simd-adler32`, `adler2`, `zune-jpeg`, `zune-core`,
  `image-webp`, `gif`, `weezl`) and the sixel encoder with its quantiser
  (`icy_sixel`, `quantette`, `palette`, `wide`). `perf_probe` cannot see
  these; a decode is a wait whatever it says, and what `"z"` cost one anyway
  is below (*What `"z"` cost a picture*).
- **The event loop and the interactive shell's screen** — `tokio`, and
  `vt100` and `vte`, which parse a full-screen program's output onto the
  screen the model reads.

Two rules shape the list. A crate's build script is handed its level too, so
the `onig_sys` entry is what compiles oniguruma's C at `-O3` rather than
`-Os`. And generic code is compiled at the level of the crate that
instantiates it: `ratatui`'s generics used from this crate, and this crate's
own render code, are `"z"`. So the list is the crates whose own concrete code
does the work, and the measurement, not the list, is what says the render
path kept its speed.

`perf_probe` times a render, and its code reply spends that time in the
highlighter. `latency_probe` (`docs/performance/input-latency.md`) times the
whole app while a reply streams in and keys are typed into it. Three rounds
in rotation, the `dist` binary before both of this round's changes and after
them, at the probe's model's pace (120×40, 400 events a second, a 60 KB
reply, a key every 60 ms), medians:

| streaming | key to paint, p50 / p99 | the loop thread's CPU | resident at the end |
| --- | --- | --- | --- |
| nothing (idle) | 0.47 / 0.94 → 0.50 / 1.02 ms | 28 → 33 ms | 15.1 → 10.4 MB |
| prose | 0.28 / 0.54 → 0.29 / 0.63 ms | 1.20 → 1.39 s (+16%) | 18.2 → 12.7 MB |
| code | 0.34 / 0.70 → 0.35 / 0.69 ms | 1.49 → 1.74 s (+17%) | 21.8 → 16.4 MB |
| a table | 0.78 / 1.75 → 0.95 / 2.38 ms | 3.42 → 4.14 s (+21%) | 19.0 → 13.6 MB |

A key still paints in under a millisecond at the median, and in 2.4 ms at
the 99th percentile while a table forms, where a frame at 120 fps is 8.3 ms.
What it costs is CPU: the loop thread spends 16–21% more of it while a reply
streams, and the whole process 13–19% more. What a streamed frame does
besides highlighting — taking the stream's events, laying out the markdown
and the forming table's preview, painting the viewport — is this crate's own
code, at `"z"`, and a table, whose preview is laid out whole on every frame
(`docs/rendering/table-streaming.md`), pays the most. Memory goes the other
way: fewer of the binary's pages are resident, and every run ends 4.7–5.5 MB
lower. If the CPU ever matters more than the bytes, the lever is this
crate's own entry in `[profile.dist.package]`: its code is 3.2 MB at `"z"`
and 6.0 MB at `3`. Neither that build's CPU nor an `"s"` between the two was
measured.

What `"z"` did elsewhere: inlining less leaves more functions behind, so the
unwind tables grew from 1.48 to 1.79 MB and the symbol table from 1.96 to
2.65 MB — which made the next change worth more. Not measured: the TLS stack
is at `"z"` (`rustls`, and `ring`'s C; its AES-GCM and ChaCha20 are assembly,
which no opt-level touches), and so is `serde_json`, which a resumed
session's rollout is parsed with.

### Stripping the symbol table: −2.65 MB

```toml
strip = "symbols"
```

The first round kept the table so that a `RUST_BACKTRACE=1` report would name
functions. After `"z"` it was 2.65 MB, 17% of the file and 0.66 MB of the
download, and a report loses less without it than the name suggests: a panic
still prints its message and where it happened (`panicked at
src/….rs:L:C:`), which are the binary's data, not its symbol table — only the
stack backtrace under them goes blank. The Windows build had no names to
lose: its symbols go to a `.pdb` the archive never carried. A build that
keeps them is one flag away, `--config profile.dist.strip=false`, and
`scripts/text_layout.sh profile` builds that way, since callgrind names what
ran by them. The symbol table is never mapped into memory, so stripping
changes the download and the disk, not RSS.

### The agent loop, compiled once: −24 KB

`llm::agent::run_agent` drives a turn's tool loop, and it takes its five
seams — a round's request, a tool call, the inputs that arrived meanwhile, a
batch of subagents, the permission gate — as `impl FnMut` closures, so its
tests can hand it fakes. A function generic over its closures is compiled
once for every set of closure types it is called with, and three places run
the loop with closures of their own: the lead's turn, a subagent's run and a
subagent's background summary. Three copies of the loop.

`run_agent` now only turns its closures into trait objects and hands them to
the loop under it, which is generic over nothing (`Seams` in
`src/llm/agent.rs`). The callers and the tests are unchanged, and a dynamic
call per seam per round is nothing beside the request each round makes.
12,877,032 → **12,852,584 bytes** (−24,448: 26.6 KB less code, 1.5 KB more
relocated data for the trait objects' vtables), the archive 6,549,969.

### One reader type for every picture: −157 KB

`image::ImageReader<R>` and every decoder under it — PNG, JPEG, GIF, WebP —
are generic over the reader `R` they read from, and the app read pictures
through several: a file behind a `BufReader` (`ImageReader::open`,
`image::image_dimensions`), bytes behind a `Cursor<&[u8]>` (the `read` tool's
header, `load_from_memory_with_format`) or a `Cursor<&Vec<u8>>` (the payload
cache), and the fitted PNG decoder (`images::fitted`) over each of those. Each
type was a copy of every decoder it reached.

Every decode now starts at `images::reader`: its `Source` is anything
`Read + Seek`, boxed as a trait object behind a `BufReader`, so a decoder sees
one type whatever is under it and is compiled once. The buffer has to be in
front of the trait object, not behind it. WebP's lossless decoder asks its
reader for bytes every few bytes, and behind a bare trait object each ask
would be a dynamic call. In front, an ask is a read of the buffer, inlined,
and the source is reached once a buffer, which a test pins
(`a_decoder_reaches_its_source_once_a_buffer_not_once_a_few_bytes`).
12,852,584 → **12,695,432 bytes** (−157,152, 134 KB of it code), the archive
6,484,349. Timed on the app's own picture paths in that build, five runs in
rotation, one type moved every path less than 3% but two: a WebP decode 12%
faster, the fitted PNG 7% slower. The copies left are `arboard`'s:
`get_image`, the paste's raw-pixels fallback (`clipboard_raw_image`), decodes
through `image` over two `Cursor` types of its own, inside the dependency.

### What `"z"` cost a picture, and the two loops that paid for it

The picture crates are on the list above and `perf_probe` cannot see a
picture, so the change above was made without timing one. The list's second
rule is what that missed: the decoders are generic over the reader they read
from and the encoders over the writer they write to, so the copies this crate
instantiates are compiled at its `"z"`, and so is its own fitted PNG decode
(`images::fitted`), which shrinks a picture to the cells it is drawn in as it
decodes — on the UI loop, the first time a paste is drawn.
`picture_paths_probe` times the app's picture paths on pictures it writes: a
1920×1080 screenshot as a PNG, a JPEG and a WebP, and a 640×400 GIF of it,
each fitted into a 120×35-cell box (`images::load_fitted`), and a 3000×2000
photo as a PNG and a JPEG, each downscaled to 2000 pixels for the model
(`images::downscale_file_to`). The median of five runs in rotation:

| | `3` (`e1f4da9`) | `"z"`, hot at `3` | the two loops rewritten |
| --- | --- | --- | --- |
| a screenshot fitted, PNG | 17.6 ms | 49.2 ms (+181%) | 20.3 ms (+16%) |
| …JPEG | 16.6 ms | 17.3 ms (+4%) | 17.0 ms (+2%) |
| …WebP | 15.3 ms | 24.7 ms (+61%) | 22.2 ms (+45%) |
| …GIF | 0.71 ms | 0.73 ms (+3%) | 0.72 ms (+1%) |
| a photo downscaled, PNG | 95.6 ms | 239.4 ms (+150%) | 160.5 ms (+68%) |
| …JPEG | 114.0 ms | 165.1 ms (+45%) | 159.3 ms (+40%) |

The last column has the reader type above in it too, which on its own made
the WebP decode 12% faster and the fitted PNG 7% slower.

The fitted PNG was the worst of it, and a wait a person sees: the first draw
of a pasted screenshot fitted it in 49 ms where it had taken 18. Timed apart,
the decode itself was 2.6 ms of that (1.0 at `3`), the shrink 31 ms (15 at
`3`) and the widening of each decoded row to RGBA about 11 ms. Both loops are
this crate's. The shrink added each pixel's channels into its destination in
a loop over a slice, and the widening copied each pixel into a slice of the
row; at `"z"` neither loop is unrolled and neither copy inlined, so each cost
a loop or a call per pixel. Each now handles a pixel as one four-channel
array (`as_chunks`): the shrink adds into it through a helper forced inline
(`add_weighted`), the widening assigns it whole. The arithmetic and its order
are the same, so is every output byte, and `images::tests`' oracle holds them
to it. Timed on its own into a slightly larger box, the shrink went from 35
to 17 ms at `"z"`; the old one took 16 ms at `3`, and the new one is no
slower there. The same helper left to the inliner took 21 ms, and the
channels as a loop over the arrays 48 ms, slower than before: at `"z"` a loop
over four channels stays a loop.

What is left is in the codecs' generics — WebP's decoder, and the decoders,
thumbnail and encoders a downscale runs — each paid once a picture, never per
frame. The protocol encodes that draw a fitted picture (Kitty, iTerm2, sixel,
half blocks) moved less than 13%. The lever for the rest is the one named
above for a streamed reply's CPU, this crate's own entry in
`[profile.dist.package]`.

### Where that leaves the release

| | before | after | |
| --- | --- | --- | --- |
| the binary | 21,013,352 | 12,694,376 | −39.6% |
| code | 13,680,533 | 7,761,891 | −43.3% |
| read-only data | 2,895,196 | 2,542,940 | −12.2% |
| unwind tables | 1,520,148 | 1,768,788 | +16.4% |
| relocated data | 866,912 | 579,016 | −33.2% |
| symbol table | 2,007,824 | 0 | |
| `gzip -9` | 9,577,036 | 6,388,826 | −33.3% |
| the release archive | 9,670,918 | 6,484,041 | −33.0% |
| a configured session at rest ² | 8.54 MB | 7.26 MB | −15.0% |
| …read from disk ² | 9.29 MB | 7.95 MB | −14.4% |
| cold build, 4 cores ³ | 4 min 54 s | 3 min 7 s | −1 min 47 s |

² Resident, each binary laid out with its own list of idle functions
(`docs/performance/text-layout.md`), taken before the agent loop, the reader
type and the picture loops above; the build after them, measured back to
back with it, was within 0.1 MB of it at rest and read from disk alike.

³ Back to back; the before is this round's code at `opt-level = 3`, and
`release` took 2 min 34 s beside them (`docs/performance/build-time.md`).

## Measured and refused

### `panic = "abort"`: −1.65 MB, and a crash where there was an error

It is the largest saving left: −2.82 MB on the `dist` binary at `3`, and on
the size-optimised, stripped one 12,888,008 → 11,241,288 bytes (−1.65 MB),
mostly landing pads and the `.gcc_except_table` that describes them. But the
app catches panics on purpose. The hook-notification lane runs each dispatch
under `catch_unwind` so one panicking handler cannot strand every
notification after it (`src/llm/hooks.rs`); the backend's forwarder thread,
the held `SessionStart` run and an MCP server's sign-in probe are joined with
`unwrap_or_default` and `unwrap_or(false)`, a panic in them costing that one
result; and the Git diff loader turns a reader thread that died into a
message on the `/diff` page. Each turns a bug in a worker into a degraded
feature. Under `abort` every one of them ends the process and the session
with it (the terminal would still be restored — the panic hook runs before
the abort — but the turn in flight is gone). A smaller file is not worth a
crash where there was an error row.

### `opt-level = "s"` or `"z"` everywhere

The tables above: `"z"` everywhere is 0.14 MB smaller than the hybrid and
`"s"` everywhere larger, for a render path 13–44% slower. For a TUI whose
promise is to be light and fast that is the wrong side of the trade, as it
was for the compile time `lto = "off"` would have saved.

### Linker settings

- **`-z pack-relative-relocs`** (`DT_RELR`) would pack `.rela.dyn` — 0.33 MB
  of relocations now — into a few kilobytes, but glibc understands
  `DT_RELR` only from 2.36, and the Linux release promises glibc ≥ 2.35: it
  is built on Ubuntu 22.04 for exactly that floor (`docs/distribution/release.md`).
- **A non-PIE executable** (`-C relocation-model=static`) needs no load-time
  relocations at all, and gets no address-space randomisation for its own
  code — a hardening a security tool should not trade for a third of a
  megabyte.
- **`--icf=all`** folds identical functions, which after fat LTO LLVM's own
  function merging has already done with the whole program in view; only
  `lld` has it, and the aarch64 cross-build links through GNU `ld`.
- **`--remap-path-prefix`** would shorten the build machine's paths in panic
  locations, about 26 KB, and change nothing else; it is a `RUSTFLAGS`
  setting that any `RUSTFLAGS` in the environment silently replaces.

### Code that could shrink and was left

Each of these was found in the second round's symbol table and is a change
of its own, not a build setting:

- **Sorting** — `sort_by` and its kin are instantiated per element type and
  closure: 540 KB in 411 functions at `3`, from 75 call sites. Routing them
  through a few shared comparators would take most of it, against a lint to
  keep new call sites from undoing it.
- **`reqwest` for a smaller HTTP client** — perhaps 200 KB, for a rewrite of
  every provider's transport and its streaming.
- **`url`'s internationalised domain names** — `idna` and its ICU
  normaliser, 25 KB of code and their tables; a stub would take them out and
  refuse a host spelled in Unicode.

### What a stable toolchain cannot do

`-Zbuild-std` with `panic_immediate_abort`, `-Zlocation-detail=none` and
`-Zfmt-debug=none` shrink `std` itself, and every one is nightly-only. The
toolchain is pinned to a stable release (`rust-toolchain.toml`), and a
`RUSTC_BOOTSTRAP` build is not one a release should be.

### The dependencies that stay

- **`image-webp`** — the Ctrl+V paste and the `read` tool accept WebP
  (`docs/input/image-paste.md`).
- **`rustls` + `ring` + `webpki-roots`** — the pure-Rust TLS stance
  (`Cargo.toml`); a system OpenSSL is a smaller binary and a runtime
  dependency the release does not have.
- **`arboard`, `x11rb`, the Wayland stack** — the clipboard, both ways.
- **`toml_edit`** — `providers.toml`'s parser. `toml` 0.9 parses without it,
  but with a new parser whose error messages the startup toasts quote word
  for word (`docs/providers/user-providers.md`); that upgrade is a change of
  its own.
- **`two-face`'s syntax dump (0.98 MB of read-only data)** — ~250 grammars,
  already compressed; fewer would mean fewer highlighted languages.

## What it does not reach

`cargo build --release` and `cargo install --path .` build `release`, as
before: optimised for speed throughout, keeping its symbol table, and what
the `--release` probes build in. `cargo install --path .
--profile dist` installs the shipped build. The AUR source package builds
`release` with its own flags (`docs/distribution/aur.md`), and makepkg strips its
binary anyway; it can move to `--profile dist` from the first release that
has the profile, since it builds a tagged release's source and never leads
one.

## Re-measuring

```bash
scripts/release.sh build                                    # the shipped binary, into dist/
B=target/$(rustc -vV | sed -n 's/^host: //p')/dist/alter-zero
ls -l "$B" dist/*.tar.gz && gzip -n -9 -c "$B" | wc -c      # the file and its download
readelf -S -W "$B"                                          # where the bytes are
cargo build --profile dist --config profile.dist.strip=false   # the same build, named
nm -S --size-sort -C target/dist/alter-zero | tail -40         # its largest functions
cargo run --profile dist --example perf_probe               # the render path, against --release
cargo run --profile dist --example picture_paths_probe      # the picture paths, against --release
```

A stripped binary has no names to attribute by, so whose code it is comes
from the `strip=false` build, whose code is the same. `cargo bloat`
(`cargo install cargo-bloat`) reads that build too, though under fat LTO its
attribution is coarser still.
