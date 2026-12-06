# Binary size — the binary a release ships

Every way of installing Alter Zero downloads the same file: `install.sh`, the
npm platform packages, `alter-zero-bin` and the Docker image all unpack the
release archive `scripts/release.sh build` makes (`docs/distribution/release.md`). Its size
is a download for every install and a disk cost for every machine, so it was
measured before anything changed, the way `docs/performance/build-time.md` measures
compile time and `docs/performance/memory.md` measures RSS: what the bytes are, which
knobs move them, and what each knob costs at runtime. This page is that
measurement, what it changed, and what it refused — twice: a first pass that
gave the release its own profile, and a second, when the goal became the
smallest binary the code allows (*The second pass*, below).

## The measurement

Everything here ran on one x86_64 Linux machine (4 cores, 15 GB, rustc
1.94.1, the pinned toolchain, linking with its bundled `rust-lld`). The
baseline is what `scripts/release.sh build` used to build:
`cargo build --release --locked --config profile.release.incremental=false`.

- **The file and its download.** The binary's bytes, `gzip -n -9` of it (what
  `package_dist` compresses an asset with) and, for the before and after, the
  release archive itself, packaged by `package_dist` with its `LICENSE`,
  `README.md` and `CHANGELOG.md`.
- **Where the bytes are.** `readelf -S`, grouped: code (`.text`), read-only
  data (`.rodata`), unwind tables (`.eh_frame`, `.eh_frame_hdr`,
  `.gcc_except_table`), relocated data (`.data.rel.ro` and the `.rela.dyn`
  relocations a position-independent executable needs to fix it up at load)
  and the symbol table (`.symtab`, `.strtab`).
- **Whose code it is.** `cargo bloat --release --crates`, which attributes by
  symbol name, so code inlined into another crate counts toward that crate.
- **What a knob costs at runtime.** `perf_probe`'s whole-render column
  (`ui::message_lines` over a 50- to 1600-line code reply, five runs averaged
  per size), the proxy `docs/performance/build-time.md` judged `lto = "off"` by. Each
  build's probe ran in rotation with the others on an otherwise idle machine,
  seven rounds, and the tables give the median per size.

Every knob was tried as a profile defined on the command line, so Cargo.toml
did not change until the numbers were in:

```bash
cargo build --locked --profile x --bin alter-zero \
  --config 'profile.x.inherits="release"' --config 'profile.x.incremental=false' \
  --config 'profile.x.lto="fat"' --config 'profile.x.codegen-units=1'
```

## Where the bytes were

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

Three things fall out of it.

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

## What changed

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

```toml
regex = { version = "1", default-features = false, features = ["std", "unicode"] }
```

`perf` is six features — the lazy DFA, the one-pass DFA, the bounded
backtracker, the literal prefilters (`aho-corasick` and `memchr`), the cache
and the inlining — and every one of them only makes a search faster. The
PikeVM, which every build keeps, finds the same matches: that is the `regex`
crate's own guarantee for its features, and a matcher is tried against a tool
name a few bytes long, where the PikeVM answers in microseconds. `unicode`
stayed, so `\w`, `\d` and `(?i)` meant exactly what they meant (the second
pass kept those and dropped the rest of it, below). Nothing else in
the dependency graph turned `perf` on, so the trim is real: on the `dist`
build, 19,167,696 → **18,599,080 bytes** (−0.57 MB, 403 KB of it code), the
`gzip -9` 8,750,011 → 8,532,140. `hooks::matcher`'s tests are the check that
the matchers still select what they selected.

### Where that leaves the release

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

## The second pass: as small as it goes

Measured again once the code had grown — on the same kind of machine (4
cores, 15 GB, rustc 1.94.1) — the `dist` binary was **21,013,352 bytes**,
2.4 MB more than the first pass left it, and its release archive 9,670,842. Where those bytes were (`readelf -S`, as above; the code includes
the 3.4 MB `.text.idle` of `docs/performance/text-layout.md`):

| | bytes | share |
| --- | --- | --- |
| code | 13,680,533 | 65.1% |
| read-only data | 2,895,196 | 13.8% |
| unwind tables | 1,520,148 | 7.2% |
| relocated data | 866,552 | 4.1% |
| symbol table | 2,007,824 | 9.6% |
| everything else | 37,783 | 0.2% |

Under fat LTO `cargo bloat` attributes poorly, so the code was read off the
symbol table instead (`nm -S`), function by function: 44% of it is the
app's own, and the rest no one crate dominates. What the first pass could not
see from crate totals was **the same function compiled more than once** —
a generic built once per type it is used with — and data no caller needs.
Each change below is one of those, or a knob the first pass refused and the
new goal reweighed. The sizes are cumulative, each on top of the one before.

### `regex` without its Unicode property tables: −254 KB

```toml
regex = { version = "1", default-features = false, features = ["std", "unicode-perl", "unicode-case"] }
```

`unicode` is seven features of tables, and a matcher needs two: `unicode-perl`
behind `\w`, `\d`, `\s` and `\b`, and `unicode-case` behind `(?i)`, so those
cover all of Unicode as before (`hooks::matcher`'s tests hold both). The rest
— general categories, scripts, ages, the boolean properties, the break
properties — exist for `\p{Greek}` and its kin, which a tool name has no use
for; a matcher using one now fails to compile, and is warned about and
skipped like any other that does (`docs/extensions/hooks.md`).

Dropping the feature alone moved nothing. The vendored `syntect` depends on
`regex-syntax` with its default features — for one function, `escape`, that
needs none of them — and Cargo unifies features across the graph, so the
tables came back through it. `vendor/syntect/Cargo.toml` now asks for none
(`vendor/README.md`). Together: **20,759,248 bytes** (−254,104, nearly all of
it `.rodata`), the archive 9,616,146.

### The agent loop, compiled once: −54 KB

`llm::agent::run_agent` drives a turn's tool loop, and it takes its five
seams — a round's request, a tool call, the inputs that arrived meanwhile, a
batch of subagents, the permission gate — as `impl FnMut` closures, so its
tests can hand it fakes. A function generic over its closures is compiled
once for every set of closure types it is called with, and three places run
the loop with closures of their own: the lead's turn, a subagent's run and a
subagent's background summary. Three copies of a 62 KB function.

`run_agent` now only turns its closures into trait objects and hands them to
the loop under it, which is generic over nothing (`Seams` in
`src/llm/agent.rs`). The callers and the tests are unchanged, and a dynamic
call per seam per round is nothing beside the request each round makes.
**20,705,528 bytes** (−53,720: the two copies, less what the dynamic calls
cost), the archive 9,593,591.

### One reader type for every picture: −144 KB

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
reader for bytes every few bytes — 17,350 times to decode a 10 KB file — and
behind a bare trait object each ask was a dynamic call. In front, an ask is a
read of the buffer, inlined, and the source is reached once a buffer, which a
test pins (`a_decoder_reaches_its_source_once_a_buffer_not_once_a_few_bytes`).
The app's own picture paths, timed before and after (a 1920×1080 screenshot
fitted into a cell box, a 3000×2000 picture downscaled for the model, seven
rounds in rotation, the median):

| | generic | one reader |
| --- | --- | --- |
| fitted PNG | 30.03 ms | 30.19 ms (+0.5%) |
| fitted JPEG | 34.34 ms | 35.18 ms (+2.4%) |
| fitted WebP | 37.63 ms | 37.74 ms (+0.3%) |
| fitted GIF (640×400) | 1.38 ms | 1.41 ms (+2.2%) |
| downscaled PNG | 98.56 ms | 98.23 ms (−0.3%) |
| downscaled JPEG | 113.44 ms | 111.84 ms (−1.4%) |

Every difference is within the run-to-run noise. The code shrank by 127 KB —
WebP's decoder by 59 KB, `image`'s codec glue by 24 KB, PNG's by 21 KB — and
the unwind tables and symbol names that went with it make up the rest:
**20,561,072 bytes** (−144,456), the archive 9,529,041. The copies left are
`arboard`'s: `get_image`, the paste's raw-pixels fallback
(`clipboard_raw_image`), decodes through `image` over two `Cursor` types of its
own, inside the dependency.

### Optimised for size, but where the time goes: −3.9 MB

```toml
[profile.dist]
opt-level = "s"

[profile.dist.package]
syntect = { opt-level = 3 }
# … and 46 more: the crates a render, a streamed turn and a picture spend their time in
```

The first pass refused `opt-level = "s"` for what it cost the render path
(*Measured and refused*, below), and named the lever it left: a per-crate
opt-level, for the dependencies nowhere near the render path. It judged that
lever a guess about which paths are cold, over a minority of the code. The
second pass pulled it the other way round: the whole program at `"s"`, and
the crates the hot paths run in at 3. A profile can name those; nothing
names the cold ones. A `callgrind` profile of one long code reply's render
put two thirds of its instructions in `syntect` and its regex engine, `onig`,
a tenth in the C library's allocator, which no opt-level reaches, and 11% in
this crate's own highlighting loop. The rest of the list is the other paths
a session spends time in, each crate picked by the path it serves:
highlighting (`syntect`, `onig`, the syntax dump's loaders), drawing
(`ratatui`, its layout solver, Unicode width and segmentation), the terminal
(`crossterm`, `tokio`, `mio`, `vt100` for a command's screen), a streamed
reply's JSON (`serde_json`), and pictures (the codecs, colour management, the
sixel encoder, base64). `Cargo.toml` lists them, grouped.

A per-crate opt-level survives fat LTO only in part. Each crate is optimised
at its own level before the link, and each function carries that level into
it as an attribute — a size-optimised one is marked `optsize` — so a crate
kept at 3 keeps the inlining it did on its own. But the whole-program pass
runs at the level of the crate being linked, this one, and in a fat-LTO
build that pass is where loops are vectorised. At `"s"` rustc turns the
vectorisers off, so no loop in the binary is vectorised any more, whatever
crate it is in: `png`'s row filters, kept at 3, carry 271 vector
instructions at opt-level 3 and none here, and the disassembly's lines that
touch a vector register fall from 181,000 to 106,000. SIMD written by hand —
`memchr`, `base64-simd`, `crc32fast`, `zune-jpeg`'s transforms, chosen at run
time — is untouched. And a generic function is compiled in the crate that
instantiates it, at that crate's level: what this crate instantiates — the
picture decoders over its one reader type, the PNG encoder over its writers,
serde's derives — is optimised for size whatever the list says.

**20,561,072 → 16,612,872 bytes** (−3,948,200, −19.2%), the archive
9,529,041 → 7,822,982 (−17.9%). The code is 29% smaller — by the symbol
table, half of that in this crate's own functions and half in its
dependencies', the hot ones included, since the whole-program pass inlines
less into everything — and the symbol table 188 KB larger, since fewer
functions are inlined into their callers. What it costs, against the same
tree at opt-level 3 throughout, each probe built both ways and run in
rotation, the median:

**The render path** (`perf_probe`, seven rounds) — nothing:

| code lines | opt-level 3 | split |
| --- | --- | --- |
| 50 | 19.7 ms | 16.6 ms (−15.8%) |
| 100 | 31.1 ms | 30.9 ms (−0.7%) |
| 200 | 63.7 ms | 63.1 ms (−0.9%) |
| 400 | 128.8 ms | 131.2 ms (+1.9%) |
| 800 | 256.0 ms | 263.9 ms (+3.1%) |
| 1200 | 399.1 ms | 395.7 ms (−0.9%) |
| 1600 | 525.9 ms | 511.9 ms (−2.7%) |

**A streamed turn** (`latency_probe`, seven rounds): a 300 KB reply streamed
with no pause between events, more than any model sends, and a key typed
under it, timed from its write to the frame that shows it:

| reply | loop CPU | process CPU | key, median | key, p99 |
| --- | --- | --- | --- | --- |
| prose | 654 → 762 ms (+16.4%) | 679 → 783 ms (+15.3%) | 1.22 → 1.42 ms | 1.68 → 1.92 ms |
| code | 744 → 783 ms (+5.1%) | 1,015 → 1,078 ms (+6.2%) | 1.77 → 1.61 ms | 2.51 → 2.61 ms |
| table | 307 → 319 ms (+3.9%) | 357 → 377 ms (+5.7%) | 3.23 → 3.53 ms | 4.11 → 3.89 ms |
| mixed | 606 → 615 ms (+1.6%) | 785 → 819 ms (+4.4%) | 1.47 → 1.51 ms | 3.52 → 3.77 ms |

Prose is where the split shows. It is laid out by this crate's own code —
the markdown, the wrap — now optimised for size, where a code reply's time is
`syntect`'s. At the probe's own pace (a 16 KB reply, four rounds) a key's
median and 99th percentile moved by less than 0.1 ms either way: 0.25 →
0.24 ms and 0.49 → 0.55 ms under prose, 0.29 → 0.28 ms and 0.55 → 0.58 ms
under code. Resident memory under a stream stayed within 2%. At rest a
configured session held 4.7 MB more read from disk, 8.77 → 13.46 MB
(`scripts/text_layout.sh measure`), and that was the idle layout's list,
which names the functions of the build it was taken from: 350 of those this
one runs at rest were not on it. Taken again, 8.22 MB — half a megabyte
under opt-level 3, since the code a session runs is smaller too
(`docs/performance/text-layout.md`).

**The picture paths** — where the split costs most, since what this crate
instantiates is optimised for size and no loop is vectorised. The reader
change's probe (above), and `examples/image_encode_cost.rs` — the 1920×1080
screenshot fitted into 120×35 cells and encoded for each graphics protocol —
run alternately, seven times each:

| | opt-level 3 | split |
| --- | --- | --- |
| fitted PNG | 29.19 ms | 32.64 ms (+11.8%) |
| fitted JPEG | 32.72 ms | 32.85 ms (+0.4%) |
| fitted WebP | 37.36 ms | 46.02 ms (+23.2%) |
| fitted GIF (640×400) | 1.43 ms | 1.27 ms (−11.2%) |
| downscaled PNG | 94.37 ms | 167.39 ms (+77.4%) |
| downscaled JPEG | 111.42 ms | 117.99 ms (+5.9%) |
| encoded for kitty | 48.22 ms | 53.79 ms (+11.6%) |
| encoded for sixel | 71.08 ms | 70.48 ms (−0.9%) |
| encoded for iTerm2 | 36.14 ms | 54.18 ms (+49.9%) |
| encoded as half blocks | 47.73 ms | 50.81 ms (+6.4%) |

The two outliers write a PNG — the downscale re-encodes the shrunk picture,
and iTerm2's protocol carries one — and a profile of the downscale names
why: PNG's row filters, the loops that lost their vectors, ran 4.5 billion
instructions more over the probe's runs (`callgrind`). Each cost is paid
once per picture, not per frame: a downscale is kept by the payload cache
for the session, and runs on the turn's thread before a request that takes
seconds; an encoding is kept per screen, and made again on a resize
(`docs/rendering/images.md`).

That is the trade: 3.9 MB of the binary, a fifth of it, for a render path
that measures the same, keys that answer the same at a model's pace, and
somewhat more CPU where pictures are shrunk or encoded and where prose
streams faster than any model sends it.

### Stripped: −2.2 MB

```toml
[profile.dist]
strip = true
```

The first pass refused this. The symbol table does one thing for a user —
it names the functions of a `RUST_BACKTRACE=1` report — and fat LTO had
already cut it to 1.77 MB of the binary and 442 KB of the download, a price
names in a backtrace were worth then. Since then the code has grown and
optimising for size inlines less, so it was 2.19 MB, an eighth of the file,
and a goal of the smallest binary the code allows weighs it the other way.

What a crash tells a user does not change. The panic hook puts the terminal
back, and the message names the file and line — `thread 'main' panicked at
src/…:L:C` — from a location compiled into the read-only data, never looked
up in the symbol table. What goes is the backtrace's names:
`RUST_BACKTRACE=1` prints no frames at all, since its short form starts
printing at a frame it finds by name, and `RUST_BACKTRACE=full` prints each
frame's address beside `<unknown>`. A reported crash is debugged as before,
on a build that has names: `cargo build --release`, or this profile with its
symbol table, `--config 'profile.dist.strip="debuginfo"'`. The table was
never mapped into memory, so stripping it saves disk and download, never
RSS.

`scripts/text_layout.sh profile` reads what an idle session ran off the
symbol table, so it builds its `dist` that way, and refuses a stripped one
before spending a quarter of an hour profiling it. That is a build of its
own: Cargo compiles every crate again when `strip` changes.

**16,612,872 → 14,414,248 bytes** (−2,198,624, −13.2%), the archive
7,822,982 → 7,275,311 (−547,671, −7.0%): names compress well, so the
download loses a quarter of what the file does.

### Where the second pass leaves the release

| | before | after | |
| --- | --- | --- | --- |
| the binary | 21,013,352 | 14,414,248 | −31.4% |
| code | 13,680,533 | 9,534,779 | −30.3% |
| read-only data | 2,895,196 | 2,592,092 | −10.5% |
| unwind tables | 1,520,148 | 1,459,800 | −4.0% |
| relocated data | 866,552 | 786,768 | −9.2% |
| symbol table | 2,007,824 | — | −100% |
| the release archive | 9,670,842 | 7,275,311 | −24.8% |
| cold build, 4 cores | 4 min 55 s | 3 min 44 s | −1 min 11 s |

The build got quicker too: optimising for size is less work than optimising
for speed, and a cold `dist` build is now a minute longer than `release`'s
2 min 33 s where it was over two. Two thirds of what is left is code. What
else could still go was measured and is below, each with the reason it
stays.

## Measured and refused

### `panic = "abort"`: −2.4 MB, and a crash where there was an error

Measured on top of the first pass's fat LTO it saved more than stripping
did: 16,792,288 bytes (−2.38 MB, its `gzip -9` −0.98 MB), mostly landing
pads and the `.gcc_except_table` that describes them. But the app catches
panics on purpose. The hook-notification lane runs each dispatch under
`catch_unwind` so one panicking handler cannot strand every notification
after it (`src/llm/hooks.rs`); the backend's forwarder thread, the held
`SessionStart` run and an MCP server's sign-in probe are joined with
`unwrap_or_default` and `unwrap_or(false)`, a panic in them costing that one
result; and the Git diff loader turns a reader thread that died into a
message on the `/diff` page.
Each turns a bug in a worker into a degraded feature. Under `abort` every one
of them ends the process and the session with it (the terminal would still be
restored — the panic hook runs before the abort — but the turn in flight is
gone). A smaller file is not worth a crash where there was an error row.

### The whole program at `"s"`, or `"z"`: a slower render path

The first pass measured the whole program optimised for size, with fat LTO
and one unit: 15,455,168 bytes (the `gzip -9` 7,154,710), the code 12.3 →
8.6 MB. It was also the `lto = "off"` trade again, against `release` and
worse against `dist`:

| code lines | `release` | `opt-level = "s"` |
| --- | --- | --- |
| 50 | 19.1 ms | 21.3 ms (+11.4%) |
| 100 | 35.3 ms | 38.3 ms (+8.4%) |
| 200 | 74.8 ms | 79.4 ms (+6.3%) |
| 400 | 146.0 ms | 158.4 ms (+8.5%) |
| 800 | 305.6 ms | 320.3 ms (+4.8%) |
| 1200 | 447.1 ms | 490.2 ms (+9.7%) |
| 1600 | 580.9 ms | 661.0 ms (+13.8%) |

For a TUI whose promise is to be light and fast the render path is the wrong
side of that trade, as it was for the compile time `lto = "off"` would have
saved. The second pass measured it again beside the split it took instead
(*Optimised for size, but where the time goes*), on an earlier tree of the
pass whose differences the render does not reach: everything at `"s"` came
to 257 KB less than the split, and in the split's rotation its render path
was 18% slower than at opt-level 3 (2–25% per size). `"z"` was 100 KB
smaller again, and 34% slower in a rotation of its own. The split keeps 94%
of what `"s"` saves; the other 6% is the price of keeping the hot crates at
3, and it buys the render path back.

The lever as the first pass pictured it — this crate at 3 and only the cold
dependencies at `"s"` — was measured too, on the split's tree: it keeps the
whole-program pass at 3, vectorising and all, and saved 652,960 bytes, a
sixth of the split's 3.9 MB. Most of what `"s"` saves is that pass's —
its inlining thresholds, its unrolling and vectorising, applied to everything
— not any one crate's own optimisation. It would give the picture paths and
a streamed prose reply back their speed for 3.3 MB of the binary.

### Linker settings

- **`-z pack-relative-relocs`** (`DT_RELR`) would pack `.rela.dyn` — 0.48 MB
  of relocations after LTO — into a few kilobytes, but glibc understands
  `DT_RELR` only from 2.36, and the Linux release promises glibc ≥ 2.35: it
  is built on Ubuntu 22.04 for exactly that floor (`docs/distribution/release.md`).
- **A non-PIE executable** (`-C relocation-model=static`) needs no load-time
  relocations at all, and gets no address-space randomisation for its own
  code — a hardening a security tool should not trade for 0.48 MB.
- **`--icf=all`** folds identical functions, which after fat LTO LLVM's own
  function merging has already done with the whole program in view; only
  `lld` has it, and the aarch64 cross-build links through GNU `ld`.

### What a stable toolchain cannot do

`-Zbuild-std` with `panic_immediate_abort`, `-Zlocation-detail=none` and
`-Zfmt-debug=none` shrink `std` itself, and every one is nightly-only. The
toolchain is pinned to a stable release (`rust-toolchain.toml`), and a
`RUSTC_BOOTSTRAP` build is not one a release should be.

### The dependencies that stay

- **`image-webp` (386 KiB)** — the Ctrl+V paste and the `read` tool accept
  WebP (`docs/input/image-paste.md`).
- **`rustls` + `ring` + `webpki-roots`** — the pure-Rust TLS stance
  (`Cargo.toml`); a system OpenSSL is a smaller binary and a runtime
  dependency the release does not have.
- **`arboard`, `x11rb`, the Wayland stack** — the clipboard, both ways.
- **`toml_edit` (131 KiB)** — `providers.toml`'s parser. `toml` 0.9 parses
  without it, but with a new parser whose error messages the startup toasts
  quote word for word (`docs/providers/user-providers.md`); that upgrade is a change of
  its own.
- **`two-face`'s syntax dump (0.98 MB of read-only data)** — ~250 grammars,
  already compressed; fewer would mean fewer highlighted languages.

## What it does not reach

`cargo build --release` and `cargo install --path .` build `release`, as
before; `cargo install --path . --profile dist` installs the shipped build.
The AUR source package builds `release` with its own flags (`docs/distribution/aur.md`),
and makepkg strips its binary anyway; it can move to `--profile dist` from
the first release that has the profile, since it builds a tagged release's
source and never leads one — setting `CARGO_PROFILE_DIST_STRIP=false` in
place of its `release` one, so that makepkg still finds the debug info it
moves into `alter-zero-debug`.

## Re-measuring

```bash
scripts/release.sh build                                    # the shipped binary, into dist/
B=target/$(rustc -vV | sed -n 's/^host: //p')/dist/alter-zero
ls -l "$B" dist/*.tar.gz && gzip -n -9 -c "$B" | wc -c      # the file and its download
readelf -S -W "$B"                                          # where the bytes are
cargo build --profile dist --config 'profile.dist.strip="debuginfo"'   # the same with its symbol table,
nm -S --size-sort -C target/dist/alter-zero | tail -40                  # to name the largest functions
CARGO_PROFILE_RELEASE_INCREMENTAL=false cargo bloat --release --crates -n 30   # whose code
cargo run --profile dist --example perf_probe               # the render path, against --release
cargo run --release --example latency_probe -- --bin "$B" \
  --scenario prose,code,table,mixed --rate 0 --bytes 300000   # a streamed turn's CPU and memory
cargo build --profile dist --config 'profile.dist.opt-level=3'   # the same build without the size split
```

`cargo bloat` is `cargo install cargo-bloat`; it builds the profile it is
given, and `--profile dist` works there too given its symbol table (the
`--config` above), though under fat LTO its attribution is coarser still.
