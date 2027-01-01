# Resident memory: what the app holds, and what `/model` used to cost

Alter Zero is a long-lived foreground process in the user's terminal, so its
resident set is a feature: it sits idle between turns and whatever it holds it
holds for the whole session. In the original measurement, before the idle
layout (`docs/performance/text-layout.md`), startup was **~16 MB**. Opening
`/model` once took that to **25 MB** and left it there — climbing past 26 MB on repeat
opens — because the picker's model list was parsed in a way that cost ten
times the body it read, and none of it came back.

## The measurement

Two probes, both `/proc/self/status` (the same method that measured the old
`o200k_base` token counter's 45.5 MB, `docs/context/token-estimate.md` — `VmRSS` for
what is resident now, `VmHWM` for the peak a transient spike leaves behind):

- **`cargo run --release --example mem_probe [body.json]`** — what one
  `/v1/models` parse costs the process (a synthetic OpenRouter-shaped body is
  generated when no capture is given, so it runs from a fresh checkout).
  `--dom` re-measures the whole-body `serde_json::Value` tree this replaced,
  alone in a fresh process, for a like-for-like reading on the same body.
  With `OPENROUTER_API_KEY` set, Part B drives the real fetch.
- **`tests/model_parse_memory.rs`** — the regression gate, run by plain
  `cargo test`. It lives in its own test binary because the reading is
  process-wide: a lone `#[test]` has nothing running beside it to pollute the
  measurement, which a `#[cfg(test)]` module sharing the library's 2800-test
  binary could not promise. It skips (rather than asserting on noise) where
  `/proc` isn't available.

End-to-end numbers below come from driving the real binary under tmux with an
OpenRouter key and sampling the process's `VmRSS`.

For a whole working session with no key at all, `scripts/stress_mem.py`
drives the release binary under tmux against a loopback stand-in for the
model, which plays an agent that works hard every turn: two large command
outputs and a big read in one parallel batch, an edit and a write, a long
markdown reply. It samples `VmRSS`, `RssAnon` and the peak after every turn,
after Ctrl+O and Ctrl+D, a resize both ways, `/clear` and the turns after
it; `--massif DIR` runs it under valgrind and writes a detailed heap
snapshot per stage, which names the allocation sites behind each reading.
The sections from *The Ctrl+D window* on were found and measured with it.
`scripts/mixed_mem.py` replays a lighter session — a 2 MB command output,
a 4,000-line read and a 24 KB reply a turn — and ends on `/resume` of the
session it recorded, which the other does not reach; `--wrap` runs the
binary under a prefix command and `--massif-snapshots DIR` takes a massif
snapshot per stage through `vgdb`.

## Idle RAM across configured coding harnesses

We measured RAM in the same twelve launches as the
[idle CPU benchmark](idle-cpu.md#idle-cpu-across-configured-coding-harnesses)
on 2026-12-21, before sending a message. Alter Zero's mascot animation
was off for these runs.

| Harness | Command | Version | PSS (MiB) | RSS (MiB) |
| --- | --- | --- | ---: | ---: |
| Alter Zero | `az` | 0.24.0 | 9.80 | 12.30 |
| Claude Code | `claude` | 2.1.345 | 192.61 | 195.90 |
| Codex CLI | `codex` | 0.177.1 | 279.83 | 296.24 |
| OpenCode | `opencode` | 2.5.1 | 385.66 | 445.78 |

Use a trusted checkout on Linux with Python 3, tmux, procps and all four
commands on `PATH`. First finish login, trust and onboarding for each CLI in
that directory. Startup uses your normal profiles and may contact services
or run configured hooks. The probe sends no input. It checks for an English
prompt before and during sampling. If a dialog blocks the prompt, inspect
startup manually.

Run `ALTER_ZERO_MASCOT_ANIMATION=0 python3 scripts/idle_mem.py --cpu` to
reproduce the combined benchmark with cgroup v2 and a systemd user manager.
Omit `--cpu` for RAM alone.

Each of three rounds launches the tools one at a time in fresh 120×36 tmux
panes. After the prompt appears, wait eight seconds, then take five samples
one second apart. Report the median of the three per-launch medians for
each metric. Sum `/proc/<pid>/smaps_rollup` over the pane process and its
live descendants, including launchers and helpers but not tmux or external
servers. PSS divides shared pages among their users; RSS counts them in
full for each process. Other running instances can therefore lower PSS.
This compares configured sessions, not clean installs or peak memory.

## What was wrong

`llm::models::parse_models` deserialized the response into
`ModelsResponse { data: Vec<serde_json::Value> }` — a full tree of **every
field of every record** — and then read seven keys out of each: `id`, `name`,
`context_length`, `reasoning`, `supported_parameters`, `architecture` and
`model_spec`.

OpenRouter's live list measured 417 records, 669 KB of JSON. Weighed by field
(value bytes plus key/syntax overhead):

| field | bytes | read? |
|---|---|---|
| `benchmarks` | 153.7 KB | no |
| `description` | 93.0 KB | no |
| `supported_parameters` | 84.2 KB | yes |
| `architecture` | 67.9 KB | yes |
| `pricing` | 53.5 KB | no |
| `top_provider` | 39.5 KB | no |
| `default_parameters` | 35.4 KB | no |
| `links` | 31.4 KB | no |
| `reasoning` | 23.7 KB | yes |
| `canonical_slug` | 19.5 KB | no |
| `name` + `id` + `context_length` | ~36 KB | yes |

Roughly two-thirds of the bytes are never read — but the read fraction was
never really the point: a `Value` tree pays ~10x on read and unread fields
alike, because every string is its own heap `String`, every object an
`IndexMap` (the `preserve_order` feature), every number a boxed enum. The
whole-list tree measured **+6.5 MB** resident against that 669 KB body, where
the rows the picker keeps (`ModelEntry` — id, provider, name, an effort
ladder, two small options) total **~47 KB**.

The second half of the problem is that **dropping the tree gave nothing
back**. The probe reads the same RSS before and after the `drop`. The tree is
thousands of small allocations interleaved across the arena, so glibc's
`free` can coalesce almost none of it into a returnable span — the pages stay
mapped and the process stays big. That is why one `/model` open was a
permanent +8.7 MB rather than a spike, and why closing the picker (which does
drop the rows — `App::close_model_picker` sets `model_picker = None`) changed
nothing. Repeat opens crept further still, because each fetch runs on a fresh
worker thread that can land on a different glibc arena, each growing its own
pool.

## The fix: decode one record at a time

The envelope now holds each record as an **unparsed
`serde_json::value::RawValue`** — a borrowed slice of the response body, not
a heap copy:

```rust
struct ModelsResponse<'a> {
    #[serde(default, borrow)]
    data: Vec<&'a serde_json::value::RawValue>,
}
```

and `parse_models` decodes them one at a time through the per-record
`entry_of`, dropping each record's tree before the next. Peak is now **one
record's tree** (~2 KB) plus 417 fat pointers (~7 KB), and each record's
allocations are freed straight back into the same blocks the next record
reuses — so the arena never grows to hold the whole list at once.

The sniff functions (`reasoning_support_of`, `vision_support_of`,
`context_window_of`) still take a `&Value`: this is a change to how that
`Value` is produced, not to what is read out of it. Every element of an array
that parsed as JSON is itself valid JSON, so the per-record `from_str` cannot
fail on a body that got here, and the per-record skip (a malformed aggregator
row is dropped, never fatal) is byte-for-byte the old behaviour — locked by
`entry_of_reads_one_record_and_skips_an_unusable_one` and the lenient-field
tests beside it.

## What it bought

Parsing OpenRouter's real 669 KB list:

| | RSS growth | returned on drop |
|---|---|---|
| whole-body `Value` tree (`--dom`) | **+6.5 MB** | none |
| per-record decode (`parse_models`) | **+0.4 MB** | n/a — it never grew |

The ~0.4 MB is mostly the 417 `ModelEntry` rows the picker legitimately keeps
plus one round of parse churn.

End-to-end, the real binary against OpenRouter:

| | before | after |
|---|---|---|
| startup | 16.3 MB | 16.3 MB |
| after the first `/model` | 25.0 MB | **19.1 MB** |
| steady state (three opens) | 26.0 MB, still climbing | **19.6 MB, flat** |

**~6 MB saved**, and the saving scales with the fan-out: `/model` fetches
**every** configured provider in parallel (`ModelSession::begin_model_fetch`),
so a user with three keys was paying three concurrent trees where they now pay
three ~0.4 MB parses. The startup capability probe (`ModelSession::resolve`'s
`probe`) runs the same parse before the first frame paints for an env-selected
model, so it gets the same saving.

## What the remaining `/model` cost is, and why it stays

The ~+2.9 MB that the first `/model` still costs is not JSON:

| | cost | one-time? |
|---|---|---|
| first `reqwest::blocking::Client` (runtime thread, pool, TLS config) | ~1.4 MB | yes |
| first real HTTPS exchange (crypto provider init, handshake buffers) | ~1 MB | yes |
| the response body `String` | ~0.7 MB | transient; a single large allocation, so it *does* return |
| the kept `ModelEntry` rows | ~0.05 MB | held while the picker is open |

The client and TLS costs are paid by the first network call of *any* kind — a
real chat turn pays them too (measured: a chat-first session lands at the same
~20 MB steady state, and `/model` then adds only ~0.5 MB). They are not
`/model`'s to save.

Two smaller guards keep the fetch bounded beyond the parse:

- **One client, not two.** `llm::http_client` caches clients keyed by their
  per-operation timeout, and the models fetch used to pass its own 30 s
  deadline — building a second full client (its own blocking-runtime thread,
  pool and TLS config) beside the chat client, held for the life of the
  process. It now shares `openai::NET_OP_TIMEOUT`, so the whole session rides
  one client. Honestly sized: the *marginal* client measured well under
  ~200 KB (the trust anchors are static and the crypto-provider init is
  process-global — only the first client pays the megabyte), so this is one
  fewer permanent thread and one shared connection pool — `/model`'s fetch
  warms the very connection the next chat turn reuses — more than it is a
  memory win.
- **The body read is capped** (`MODELS_BODY_MAX_BYTES`, 8 MiB — the
  `SHELL_OUTPUT_MAX_BYTES` posture): a broken or hostile endpoint can't
  balloon the worker with an unbounded `read_to_string`; a body cut at the
  cap fails the parse as an ordinary decode error.

Since the picker kept its lists (`docs/llm/model-cache.md`), an open within the
hour makes no request at all, so it pays none of the above: it reads each
provider's kept rows off disk, typed, through a buffer and never through a
`Value` tree. A 611 KB OpenRouter-shaped listing keeps as a 37 KB file, so
what an open allocates is the same ~0.05 MB of rows the table already
counts. The cache is not held between opens: the disk is the cache, and the
rows live only while the picker is open, as they always did.

## Measured and deliberately not changed

**`ModelPicker::matches` allocates** a `Vec<&ModelEntry>` per call and
lowercases every id/provider/name per keystroke, from several call sites per
render. Typing into a 417-model picker moved RSS by ~0.05 MB once and then
not at all across further keystrokes: the allocations are uniform,
short-lived and immediately reused. It is CPU churn, not a memory problem,
and this document is about memory.

## Inline images pay the same rent

A kitty placement holds the whole picture as base64 RGBA — a 120-column
screenshot at a 10x20 cell is 1200x600 pixels, ~2.9 MB of pixels and ~3.8 MB
of base64 — so the encoded-picture store is bounded in **bytes**, not entries
(`docs/rendering/images.md`). The budget is charged from the placement's own geometry
rather than from the encoder's internals, and the least-recently-drawn picture
is evicted past 24 MB; meeting it again costs one re-encode, never a wrong
picture.

The model-facing downscale is bounded the other way round: decoding is
`4 x width x height` bytes resident, so it declines outright past 50
megapixels (or 64 MB of source), and the caller refuses the read instead of
materialising a 12000x12000 scan to discover it shouldn't have.

## Pasting a screenshot: the round trip that stuck

The report was "every Ctrl+V of an image grows the process, past 100 MB".
Reproduced under a virtual X server — `Xvfb :99`, the `clipboard_owner`
example serving a 1920x1080 screenshot-shaped PNG (a gradient with per-pixel
noise, so it compresses like a real one), the binary in tmux, `VmRSS` and
`VmHWM` sampled after each step:

| paste only, five times | RSS | peak |
|---|---|---|
| startup | 18.0 MB | 18.0 MB |
| paste 1 | 24.3 MB | 42.5 MB |
| paste 2 … 5 | 19.0 MB | 42.8 MB |

| paste + send, three times | after the paste | after the send |
|---|---|---|
| picture 1 | 24.1 MB | 41.2 MB |
| picture 2 | 59.9 MB | 78.9 MB |
| picture 3 | 103.1 MB | 103.3 MB |

(half-blocks; under kitty the same run reached **122.5 MB**.) A paste alone
was a 24 MB spike that mostly came back. *Sending* the picture is what stuck,
~20 MB a time, and it never came back.

### Three costs, and why they compounded

**The paste decoded and re-encoded bytes it had been handed.** On Linux a
screenshot tool puts its picture on the clipboard as a PNG, and `image/png`
is the one target arboard asks an owner for — after which it decodes it to
RGBA and hands the pixels over, and `read_clipboard_image` PNG-encoded them
back onto disk. For 1920x1080 that is an 8.3 MB RGBA buffer, an encoder's
working set and an output `Vec` doubling its way past 8 MiB, all to
reproduce the owner's bytes.

**The display decoded the picture whole to draw a small one.** Committing the
user bubble draws the picture under it (`docs/rendering/images.md`), and
`ImageStore::encode` decoded the whole PNG — `4 x width x height` again —
before shrinking it to the ~118-column block, which is ~3 MB.

**glibc kept the second one.** `malloc` serves a block above its `mmap`
threshold with a private mapping that `free` really does return — but the
threshold is *dynamic*: freeing such a block raises it to that block's size
(up to 32 MiB), so the *next* block of that size is carved from the heap,
where a free that isn't at the very top returns nothing to the OS. The
paste's 8 MiB output vector lifted the threshold past the RGBA size, and from
then on every whole-picture decode — the render's, and a re-send's — landed
in the heap and stayed. That is the +20 MB per send, and why it read as a
leak.

### What changed

- **The paste streams the PNG.** `clipboard::linux` asks the owner for
  `image/png` itself and copies the bytes into the paste folder as they arrive: a
  Wayland offer is a pipe, an X11 selection is fetched a 1 MiB property slice
  at a time, `INCR` segments included. No decode, no encode, never more than
  about a megabyte in hand — and a 4K screenshot, which arboard could not read
  at all on X11 (its own owner-side transfer exceeds the server's request
  limit), pastes in the same memory as a small one. Whatever the direct read
  can't settle falls through to arboard's path, and that path now encodes
  straight into the file rather than through a growing vector.
- **A PNG is decoded at the size it will be shown or sent.** `images::fitted`
  streams the file's rows through an area-average shrink and materialises
  only the target: the reserved block for the display (~3 MB at 120 columns),
  the 2000-pixel cap for the model. The peak no longer scales with the
  screenshot — a 4K one costs what a 1080p one does.
- **The `data:` URL is one allocation**, the base64 appended onto its prefix
  instead of encoded into a string and copied in behind one.
- **The payload is shrunk once per session, not once per turn.** An
  attachment is re-sent with the context on every later turn, and each turn
  used to decode and shrink it again — on a 4K screenshot, a 20 MB spike per
  turn for as long as the picture stayed in context. `images::payload` keeps
  the downscaled bytes on disk (`{session}/images/{key}`, keyed on the file's
  path, size, mtime and the cap; `docs/tools/scratchpad.md`) and `cached_downscale`
  serves a later turn from that small file before the original is even
  opened. The `read` tool's pictures go through the same cache. The directory
  is bounded at `PAYLOAD_CACHE_MAX_BYTES` (64 MiB): before a new copy lands,
  `cache_eviction` names the oldest sidecars to drop so it fits. A copy
  larger than the whole cap empties the cache and is still written — the cap
  bounds what is *kept*, and refusing to cache a big picture would restore
  the per-turn decode this exists to remove.
- **Nothing else is decoded whole without asking first.** A non-PNG picture
  (a pasted JPEG photo, a `read` of one) decodes whole only under
  `WHOLE_DECODE_MAX_PIXELS` (50 megapixels) and shrinks with
  `thumbnail_exact` — a box filter with no `f32` working copy, where
  `resize` allocated 16 bytes a pixel over the source width. The streaming
  PNG decode is bounded in *time* by `FIT_MAX_SOURCE_PIXELS` (200 megapixels),
  since it never holds the rows it walks.

### What it bought

Same procedure, same pictures:

| paste only, five times | RSS | peak |
|---|---|---|
| startup | 18.0 MB | 18.0 MB |
| paste 1 … 5 | **19.1 MB** | **19.1 MB** |

| paste + send, three times | after the paste | after the send |
|---|---|---|
| picture 1 | 19.1 MB | 24.1 MB |
| picture 2 | 24.1 MB | 28.8 MB |
| picture 3 | 29.4 MB | **29.5 MB** |

A 3840x2160 screenshot: 18.8 MB after the paste, 28.8 MB after three sends —
the same numbers, because nothing left in the path is sized by the file.
kitty settles at 36.9 MB for the three, its per-screen placements being the
honest cost `docs/rendering/images.md` accounts for. What remains per send is the
fitted picture and the protocol built from it, a few megabytes the threshold
dance can still hold once per size class — bounded, and small.

Live, against a real vision model on Venice: a 1080p paste read 22.9 MB after
the paste and 25.3 MB after the answer, with a 54 MB peak in between that is
the request body itself (the file, its base64, the JSON) and comes back. A 4K
paste sent on **two** turns is where the payload cache shows: the first turn
peaked at 63 MB building the 2000-pixel payload; the second turn, which used
to decode and shrink the picture again and pushed the peak to 85 MB, now
reads the cached copy and moves the peak not at all.

The guards: `tests/clipboard_linux.rs` drives the read against a real X
server on both transfer shapes (a whole property, and `INCR` segments) and
requires the saved file to hold the owner's bytes *verbatim* — served at a
non-default compression level and carrying a text chunk, which no
decode-and-re-encode can reproduce — plus an owner with only a JPEG;
`images::tests` pins the fitted decoder to a naive area-average oracle and
its cell arithmetic to the encoder's own, and the payload cache to
write-once-read-back semantics; and `tests/image_paste_memory.rs` gates the
resident growth of the streamed copy, the fitted decode and the payload
shrink of a 2560x1440 screenshot the way `tests/model_parse_memory.rs` gates
the `/model` parse — the streamed copy under 2 MB, the other two under their
own output plus a few megabytes of slack, all an order of magnitude under the
source's 15 MB of RGBA. The procedure for the end-to-end numbers is
`scripts/paste_mem.sh` (`docs/input/image-paste.md`, *Measuring*).

## Every turn re-sent the picture

The report after the paste was fixed was the picture's *afterlife*: "every
time I send a new message the RAM increases", with a screenshot pasted once
and drawn in the conversation. Reproduced with `scripts/turn_mem.sh` — the
same harness as above, one paste, one send, then plain-text follow-ups that
each re-send the picture with the context — against a real vision model on
Venice, a 1920x1200 screenshot-shaped PNG of 6.3 MB:

| before, halfblocks | RSS | peak |
|---|---|---|
| startup | 22.0 MB | 22.0 MB |
| after the send | 25.7 MB | 58.1 MB |
| follow-up 1 | **39.3 MB** | 63.1 MB |
| follow-ups 2–6 | 39.3 MB | 63.2 MB |
| follow-up 7 | **53.2 MB** | 77.0 MB |
| follow-up 8 | 53.2 MB | 77.0 MB |

| before, kitty | RSS | peak |
|---|---|---|
| after the send | 29.1 MB | 60.5 MB |
| follow-up 1 | **42.7 MB** | 66.4 MB |
| follow-up 2 | **56.5 MB** | 80.2 MB |
| follow-ups 3–6 | 56.6 MB | 80.2 MB |

Not every message, but a step of **~14 MB** every few, and never back —
open-ended over a session. The step is the picture: 6 MB of file plus 8 MB
of base64.

### What a turn did with a picture

The conversation is re-sent whole on every request (`docs/context/context.md`), so
the attachment rides every later turn, and each of those turns — and each
agentic round within it — rebuilt it from scratch on a fresh backend thread:

1. `image_data_url` read the **file whole** (6 MB) and base64-encoded it
   into a new string (8 MB); the payload cache only helps a picture the
   auto-resize *shrank*, and this one already fit the 2000-pixel cap;
2. the messages were **cloned** for the round (`messages.to_vec()` into
   `stream_chat`) — a deep copy of that 8 MB string;
3. `build_payload` built a `serde_json::Value` **tree** of the whole request
   — the string copied once more into a `Value::String`;
4. `reqwest`'s `.json()` serialized the tree into a `Vec` grown **by
   doubling**, ending at 16 MB of capacity for an 8.4 MB body, every step of
   the growth a copy freed behind it;
5. the body went to the transport thread and was freed there.

Five picture-sized blocks a round, ~46 MB of transient traffic, and — the
part that made it *stay* — none of it mmapped. glibc's dynamic `mmap`
threshold had already been raised past 8 MB by an earlier free (the same
mechanism *Pasting a screenshot* describes), so every one of those blocks was
carved from a **thread arena's heap** instead: `strace` shows the turn's
thread growing its arena by exactly 6,172,672 and then 8,404,992 bytes
(`mprotect`), and nothing ever giving them back — a heap only shrinks from
its top, the trim threshold is twice the mmap threshold, and the small
long-lived allocations that follow pin what is below them. Each backend
thread takes an arena from glibc's free list; when the list happens to be
empty (a transport thread, a tool, a paste worker alive at the same moment),
the turn lands on a **new** arena and leaves the picture's worth in it. That
is the step, and why it came every few messages rather than every one.

`examples/image_turn_probe.rs` replays the request path with no network
(one turn per thread, the body handed to a second thread like the transport)
and reproduces the shape: +8 MB resident after the second turn, a 46 MB
peak, flat after. Run under `MALLOC_MMAP_THRESHOLD_=65536` — a fixed
threshold, no dynamic raise — the residue vanishes and the peak drops by
14 MB, which is the allocator confirming the diagnosis. The fix cannot be
that knob (it is an `mallopt` behind `unsafe`, and it would tax every small
allocation in the process); it is to stop asking for picture-sized blocks
every turn.

### What changed

- **An attachment is encoded once per session and shared.**
  `images::attachment` keeps each picture's `data:` URL under its path,
  validated against an [`AttachmentStamp`] — the file's size and mtime plus
  the **Auto-resize images** setting, everything that decides what goes up —
  and hands every request the same string by reference: `AttachmentUrl` is
  an `Arc`, so the round's copy of the messages and the marked copy an
  explicit-caching model takes are shallow. The one encoding is **streamed**
  into its string from the file or the payload sidecar (`base64_encode_reader`,
  a 48 KB buffer), so building it costs exactly what it keeps; the original
  is read whole only to shrink it, once. The `read` tool hands the payload it
  already has to the same cache (`remember_attachment`). Bounded at
  `ATTACHMENT_CACHE_MAX_BYTES` (32 MB, least recently sent first out) and
  swept at every turn start to the pictures the context still carries
  (`retain_attachments`; a `/clear` empties it) so a backtracked or compacted
  picture lets its megabytes go.
- **No tree of the messages, ever — on any wire.** The Chat request is
  `ChatRequest`, the messages **by reference** beside a small map of every
  other field, and the prompt-caching breakpoints mark a shallow typed copy
  (`cache::apply_cache_breakpoints` over `ChatMessage`s,
  `docs/llm/prompt-caching.md`) instead of rewriting a JSON tree. The three
  translated wires — Anthropic's Messages API, OpenAI's Responses API,
  Ollama's `/api/chat` — build typed requests too, every block, item and
  message **borrowing** from the conversation, so an image block's base64 is
  a slice of the shared encoding rather than a `Value::String` copy of it
  (each module's `the_request_borrows_a_pictures_bytes_rather_than_copying_them`
  pins the pointer). `build_payload` — the tree — is now the tests' view of
  a request on every wire and nothing the wire builds.
- **The body is never held whole.** `llm::body::streamed_request` takes
  each wire's request as a `BodySource` — owned data that writes its typed,
  borrowed form — and serializes it on its own thread into a bounded pipe of
  64 KB chunks
  (`BODY_CHUNK_BYTES`, four deep) that the transport pumps as it uploads,
  the `Content-Length` known from a counting pass that allocates nothing.
  An intermediate version serialized into a buffer sized **exactly once**
  and still measured a body-sized step (+7.5 MB) every few turns: an 8.4 MB
  body a few bytes larger than the last one lands under the page-rounded
  threshold the last one's free set, and is carved from the arena like
  everything else. The only way not to keep a body's worth per arena is not
  to build the body.

### What it bought

Same harness, same picture, same model:

| after, halfblocks | RSS | peak |
|---|---|---|
| startup | 22.1 MB | 22.1 MB |
| after the send | 32.6 MB | 36.7 MB |
| follow-ups 1–8 | **32.7 → 33.2 MB** | 36.7 MB |

| after, kitty | RSS | peak |
|---|---|---|
| after the send | 36.9 MB | 45.2 MB |
| follow-ups 1–6 | **37.0 → 37.5 MB** | 45.2 MB |

The send now costs the one encoding the session keeps (8.4 MB of base64
for this picture — the honest price of re-sending it every turn without
rebuilding it) and the follow-ups cost the words in them; the peak is a
third of what it was and never moves again. The probe reads the same way:
the resident set flat to the kilobyte across seven turns and three rounds a
turn, and no turn raising the peak at all. `tests/image_turn_memory.rs` is
the gate — six follow-up turns after the one that carries a 1920x1200 paste
may grow neither the resident set nor the peak by more than 2 MB — and
`scripts/turn_mem.sh` is how the tables above are taken again.

[`AttachmentStamp`]: ../../src/images/attachment.rs

## The streaming `write` cell kept every line's colours

The live `Write` cell (`docs/tools/write-streaming.md`) colours the file as the model
writes it, and its cache kept the segments of **every** line it had
highlighted: a `String` and a style per token, about fifty times the line's
text. Counted with a global allocator over the real `App` and the live-region
renderer, the preview held this much while one write streamed:

| file | before | after |
| --- | --- | --- |
| 300 lines, 14.5 KB | 281 KB | 35 KB |
| 800 lines, 39 KB | 761 KB | 83 KB |
| 2,000 lines, 99 KB | 1,859 KB | 147 KB |
| 5,000 lines, 251 KB | 4,656 KB | 275 KB |

All of it was freed at the turn's end, so nothing leaked. But glibc keeps what
a process has once used, so the largest file a session previewed set its size
for good. This was measured end to end: release builds of the commit before the
preview (`317316a`), the preview as merged (`f77d92d`) and the fix, driving a
stand-in provider under tmux. The reading after each turn is the process's
**private** memory, its heap plus anonymous mappings from `/proc/PID/smaps`,
averaged over two runs. The rest of `VmRSS` is the binary's own file-backed
pages, which differ by up to a megabyte between a freshly built binary and an
older one, whatever the code does:

| after | no preview | every line kept | first and newest only |
| --- | --- | --- | --- |
| one 300-line write, 4th turn | 10.2 MB | 10.4 MB | 10.2 MB |
| one 2,000-line write, 1st turn | 9.0 MB | 11.3 MB | 9.3 MB |
| one 2,000-line write, 4th turn | 12.7 MB | 15.3 MB | 12.7 MB |
| three 800-line writes in a round, 3rd turn | 15.9 MB | 18.0 MB | 16.2 MB |

The growth per turn is the same on all three, because that growth is the
conversation's own history (each committed write's cell, arguments and
transcript rows), which predates the preview.

**The fix** keeps what the cell can show rather than what it has seen. Every
line is still highlighted once, in order, since the grammar's state has to pass
through the middle to colour the newest line. But the strip's cache,
`LineCache::windowed`, keeps the segments of only the first and newest ten
lines, which is all the cell's head and tail can show. The whole file is
coloured into a second cache only when a view that shows every line asks for
it: Ctrl+O or `/export`. That leaves the decoded file and about twenty lines.
`tests/write_preview_memory.rs` gates the resident growth of a streaming
5,000-line write at four copies of the file. It measures one, where the old
cache's resident cost was about twenty-seven.

## Code-generation transcripts and rewrite diffs

The retained Ctrl+O transcript was the largest avoidable growing display
allocation found in a task-manager generation replay. Every committed tool
result was pre-rendered into expanded ratatui rows: each syntax run held a
separate string and a full style, even while the overlay was closed. Keeping
the warm cache is necessary for fast opens (`docs/rendering/tool-view-performance.md`).

The cache now keeps one UTF-8 text slab, an interned style table and encoded
span lengths/indexes. With the high bit set, a byte holds a 1–4 byte token's
length minus one and a style index of 0–31. Otherwise it holds a length of
0–126 or, for a longer span, 127 followed by the full base-128 length; the
style index follows as a base-128 integer. This saves one byte per short
common token and costs one extra byte for a span of 127 bytes or more.
Worker results are encoded with the destination's style IDs when appended.
The pager borrows text for only its visible rows. It still highlights each
committed item once, retains every recorded row,
preserves line alignment and image/link carriers, and restyles backtrack
selection without highlighting again. Full owned rows remain available for
explicit callers; ordinary pager draws never build them, and export reads
the text slab a row at a time.

Refreshing the live tail now decrements the style references held by removed
rows and spans, then releases unused trailing styles. This prevents unique
link/image carriers from accumulating on every refresh. Selection changes
balance those references too. Retained span IDs and buffer capacity policy
stay unchanged; unused middle slots remain until later styles are released.
A failing-first churn test left 3,998 stale styles after 1,999 refreshes before
the fix, and none afterward. Unicode, empty spans and multibyte style IDs
round-trip through truncation and append.

In `tests/transcript_memory.rs`, warming twelve 800-line TypeScript writes
grew resident memory **11.2 MB before, 2.1 MB after**. This includes the app's
existing numbered-output cap, which the change leaves intact. The regression
test first failed on the old representation, then passed on the compact one.
Round-trip tests preserve every span/line property, and buffer comparisons
exercise themes, Unicode, short/narrow terminals, scrolling and backtracking.

Packing short spans reduced the median resident growth in that same test
from 1,996 to 1,904 KiB (five alternating runs per build on x86_64 Linux).
The unit test counts the metadata directly: 32 three-byte tokens in 32
styles take 32 bytes rather than 64, including after a worker splice with
the style IDs in reverse order. This is a saving in the span stream, not a
halving of the transcript's text or of the session's memory.

The rewrite path had another substantial temporary allocation:
`llm::tools::diff_lines` filled up to a million `usize` LCS scores in a vector
per old line, about **8 MB** on 64-bit systems. The matching budget implies
that a score is at most 1,000, so a flat `u16` table holds the same scores in
at most **2 MB**, with the zero boundary implicit. Empty middles allocate no
table. Prefix/suffix trimming, remove-on-tie choices, counts and the existing
large-diff fallback are unchanged. An exhaustive small-input oracle and a
full-budget match test compare exact `DiffLine` output to the original
algorithm. The isolated peak regression measured **8.5 MB before, 2.1 MB
after** and requires a budget-sized diff to stay below 4 MiB.

### Rendering it on another thread

The transcript's rows are now rendered on a worker thread, so that the loop
reads keys while a long reply or a 2000-line `read` goes through the grammar
(`docs/performance/input-latency.md`). A second thread is a second allocator arena, and
the first version of it showed why that matters. Rendering an item built
every row as owned lines — a `String` and a `Style` per highlighted token —
and compacted them afterwards. On the loop thread that transient was a hole
the next allocation reused. On the worker it was a heap of its own, with the
grammar's lazily compiled regexes allocated in the middle of it, and it
stayed: **+2.2 MB** resident after twenty 60 KB code replies, **+11 MB** after
one 400 KB table.

So no thread builds an item whole as lines any more. `transcript_item_into`
writes rows straight into the compact store, and an assistant reply's are
handed over one at a time as its lines render (`assistant_rows`). The
worker's transient is a line. After the same two runs resident memory is the
loop-thread baseline's or under it (35.3 MB against 34.4, and 50.3 against
49.5), and the loop thread's own renders — an open pager's — lost the same
transient.

### Share generated arguments across request snapshots

A `write` tool call contains the complete generated file in its JSON arguments.
Cloning the conversation for a request round, retained wire prefix or prompt
cache markers used to copy that source each time. `llm::ToolArguments` now
holds an immutable `Arc<String>`: moving an owned string preserves its buffer,
and cloning a message shares it. Serialization preserves the original JSON
text, including whitespace and escape spelling. The retained wire-prefix
budget charges the string's capacity and shared-allocation metadata, so a
short argument with an oversized buffer cannot bypass the existing 8 MiB cap.

`tests/tool_arguments_memory.rs` keeps four snapshots of a 6 MiB write alive
in an isolated process. The test first failed with **24.0 MiB** of additional
RSS, then passed with **0 bytes** of measured growth. Unit tests check shared
allocation identity, exact serialized bytes and wire-prefix reuse. This is
the removed duplication in that controlled case; whole-process RSS also
depends on rendering and allocator reuse.

For library callers, `FunctionCall.arguments` is now `ToolArguments` instead
of `String`. `ToolCallSpec::function` accepts the same inputs as before. Manual
field initializers can use `arguments: source.into()`; read through `as_str()`
or produce an independent string with `to_string()`.

These two additions selectively port the useful changes from
`perf/reduce-post-generation-ram` (`342bac9`): shared arguments and style
reference cleanup. The compact varint rows, borrowed viewport rendering,
implicit-border diff table and existing buffer growth remain in place.

### Repeating the real CLI workload without a model key

Build a release binary, then run:

```sh
python3 scripts/codegen_mem.py target/release/alter-zero --lines 5000 --turns 4
```

The Linux/tmux harness starts an isolated loopback Chat Completions provider
that streams TSX, CSS and JSON writes in fragments, then drives the real
binary through repeated generation turns. It verifies every generated file
byte-for-byte, opens Ctrl+O and Ctrl+D, resizes both directions, and clears
the conversation. `--output work/codegen.json` saves RSS, anonymous/file
resident memory and sampled high-water readings. No generated application is
started. Automatic compaction is disabled in the fixture to retain the whole
stress history. The fixture also turns automatic titles off: the stand-in
counts a request ending on a user message as a new revision, and a title
request would advance that count twice. Normal application defaults are
unchanged.

Matched release builds of pristine `main` (`e98680d`, v0.15.0) and the initial
compact-cache/diff change (`774ff7c`), on Linux x86_64 with glibc, after four
generation turns:

| TSX lines per turn, plus CSS/JSON | before RSS | after RSS | reduction |
| --- | --- | --- | --- |
| 800 | 38.85 MiB | 35.17 MiB | 9.5% |
| 2,000 | 44.76 MiB | 40.46 MiB | 9.6% |
| 5,000, two-run mean | 57.40 MiB | 52.00 MiB | 9.4% |

For the 5,000-line case, the mean after opening Ctrl+D was **64.04 → 53.78
MiB** (16.0% less); after `/clear`, **58.15 → 47.34 MiB** (18.6% less).
All eight runs verified generated files, request counts, both overlays,
resizing and clear. Final Ctrl+O opens were observed within 7–33 ms, including
tmux command/capture overhead. The allocator varies between runs: the two
baseline large-workload readings after generation were 60.53 and 54.26 MiB,
versus 50.98 and 53.02 MiB after the change. The means are a comparison of
these trials, not a guarantee for every session. Saved JSON includes the
binary's SHA-256 so future comparisons can identify the exact executable.

The selective shared-arguments/style-cleanup follow-up was measured separately
against `774ff7c`, with those first improvements already present. Both builds
use the same v0.15.0 base. Two trials per build and workload gave:

| Retained RSS, two-run mean | before follow-up | combined | reduction |
| --- | --- | --- | --- |
| 5,000-line TSX plus CSS/JSON, four turns | 58.23 MiB | 49.34 MiB | 15.3% |
| 13-file dense generation, four turns | 59.89 MiB | 52.44 MiB | 12.4% |
| Dense generation after export | 61.94 MiB | 55.35 MiB | 10.6% |
| Dense generation after clear | 59.87 MiB | 53.28 MiB | 11.0% |

The dense fixture is `scripts/task_mem.py` from `342bac9`, with 600 lines,
eight components and 563,299 generated bytes per turn. Its peak RSS mean fell
from 103.57 to 96.47 MiB. All eight runs verified generated file bytes,
overlays, resize and clear; the dense runs also checked verbatim tool context
and transcript export. A scratch extension of `codegen_mem.py` checked all
prior generated paths and contents in every request too. Export's retained
increment stayed between 0.55 and 3.65 MiB across both builds.

The large TSX readings ranged from 52.64–63.82 MiB before to 47.71–50.96 MiB
combined. These trials show additional savings in the tested workloads, with
the same allocator variation described above; they do not predict an exact
RSS for a live model's task-manager implementation.

This is a deterministic replay of the allocation paths, not the output of a
particular live model. Fixed costs such as the grammar database and
HTTP/TLS state remain, and raw conversation history still grows as work
is recorded. A single item's temporary expanded rows and the allocator's
retained pages can also affect RSS, so the reduction varies with the session.

### A hundred small revisions

To check the short-span encoding and type-specific layout against `d4c228ab`,
run the same fixture on each `dist` executable:

```sh
python3 scripts/codegen_mem.py target/dist/alter-zero --lines 40 --turns 100 --pace-ms 0
```

Medians in KiB, three runs per build on Linux x86_64, with both binaries on
tmpfs. The six runs verified the files at every turn and recorded the same
sequence of 200 requests. This fixture is not the idle benchmark: it uses
its own settings and has already exercised the tools and highlighter.

| After | RSS before → after | Anonymous before → after |
|---|---:|---:|
| 10 turns | 25,536 → 25,320 | 9,968 → 9,892 |
| 50 turns | 29,284 → 28,996 | 13,764 → 13,568 |
| 100 turns | 34,052 → 33,624 | 18,420 → 18,040 |
| Opening Ctrl+O | 34,244 → 33,752 | 18,420 → 18,040 |
| Opening Ctrl+D | 35,440 → 35,108 | 19,700 → 19,332 |

The difference at turn 100 was modest: 428 KiB, with overlapping ranges
(33,704–34,452 before, 33,104–33,904 after). The span stream is smaller,
but these trials do not establish a fixed saving for an active session.

## The Ctrl+D window

`scripts/stress_mem.py` drives the real binary through a working session
against a loopback stand-in for the model: every turn a parallel batch of two
`bash` commands with large outputs (`seq 1 60000`, `yes … | head -n 20000`)
and a `read` of a 3,000-line file, then an `edit` and a 1,500-line `write`,
then a long markdown reply. After twelve such turns the request was 4.2 MB
and the process's private memory (`RssAnon`) 42.6 MB. Opening Ctrl+D took it
to **82.5 MB**, and closing it gave back only part of that.

The view builds its whole window when it opens so that scrolling it is
O(viewport) (`docs/context/context.md`), and it built it as owned ratatui rows: per
wrapped row a `Line`, a `Vec<Span>`, the gutter's `String` and the text's
`String`. massif put that at about 230 bytes for a row of `seq` output, whose
text is six bytes, and a model reads hundreds of thousands of such rows in a
long session. Nothing of it was kept past the close (`ContextCache::release`),
but four small blocks a row are exactly what glibc never returns.

The window now goes into the Ctrl+O transcript's compact store
(`ui::cached_lines`), a row at a time as it is wrapped: text in one slab,
styles interned, a few bytes a span. A draw expands only the rows it paints,
borrowing their text, and the stale window is dropped before a rebuild so an
open view never holds two. `tests/context_view_memory.rs` builds the window
over twelve 64 KiB outputs of short lines and allows 48 bytes a row; it
failed at **230**, where the whole window was 26.2 MB.

A short row's cost was then mostly its row header: two `usize` offsets, a
`usize` style id and an alignment, 32 bytes for a few bytes of text. The
header is sixteen bytes now (`CachedLine`): each offset keeps 48 bits —
256 TiB, more than a process on any target this builds for can address —
and the style id 30, beside the alignment's two, an impossible overflow
failing loudly rather than wrapping. That halves the per-row cost of the
always-warm Ctrl+O transcript too, which holds the same rows all session.
The window went to 49 bytes a row with the compact store and to **33** with
the smaller header: 5.6 MB, then 3.8 MB.

## A rebuild rendered the whole tail at once

The same session's resize took the peak from 101 MB to **124.8 MB**. Every
purge rebuild — a resize, `/clear`, a rewind, `--resume`, the close of a
prompt that scrolled — writes the conversation's tail above the live region
in one batch of up to `RESIZE_REFLOW_MAX_ROWS` rows, and `write_above`
rendered the whole batch into one `Buffer` before drawing it a screenful at
a time. A cell is 48 bytes: 26 MB for a long session's 4,500 rows at 120
columns, 96 MB at the row cap at 200, on every rebuild — and two resizes in a
row asked for two such blocks of slightly different sizes, which is how the
dynamic `mmap` threshold puts the second one in the heap for good.

A batch is now rendered as it is drawn, a slice at a time, into one reused
buffer of at most `COMMIT_SLICE_CELLS` (2,048) cells — about 80 KiB at any
width, under glibc's default `mmap` threshold, which a screenful at 200 by
50 was not (`InlineViewport::draw_rendered`). A `Paragraph` puts line *i* on
row *i* and nothing else, so a slice's cells are the whole batch's cells for
those rows; `a_commit_rendered_in_slices_reaches_the_terminal_cell_for_cell`
feeds the bytes a sliced commit writes through the `vt100` emulator and
compares every row, scrollback included, with one whole-batch render.
Pictures are stamped per slice — a batch holding one used to be rendered
whole, the full 26–96 MB again — and a slice that would end inside a picture
block takes the rest of the block (`term::next_slice`): sixel draws in whole
six-pixel bands, so a block cut at a slice's edge would lose a strip at the
cut for good. `tests/commit_memory.rs` writes a 10,000-row commit and a
10,000-row rebuild at 200 columns through `InlineViewport::offscreen` (every
paint run, the bytes dropped) and holds the paint's own peak under 4 MiB; it
was 91.6 MiB.

Two copies of the conversation went with it. The rebuild rendered and
highlighted **every** item only to keep the newest `RESIZE_REFLOW_MAX_ROWS`
rows (`ui::repaint_lines`); it now finds its steps without rendering them —
an item, a collapsed group, a parallel MCP run — and renders them newest
first until it has the rows it keeps, the same rows as the whole render's
tail at every cap. And the agent session view copied the agent's whole
history to rebuild it, and its strip the agent's reply every frame, only to
hold a borrow apart from `&mut self`; both now borrow the run, and the
rebuild shares the main view's capped tail.

(A rebuild renders two screens of rows since, and the worker the rest
(`docs/architecture/scrollback-refill.md`). Those wait for their turn in the
transcript's compact form, 33 bytes a row and the text, and each chunk is freed
as the terminal has had it.)

The twelve-turn stress session, before both fixes and after them (release
builds, 120 by 40, `RssAnon` and the peak `VmHWM`):

| stage | private before | private after | peak before | peak after |
| --- | --- | --- | --- | --- |
| after twelve turns | 42.6 MB | 40.5 MB | 63.7 MB | 63.1 MB |
| Ctrl+D open | 82.5 MB | 51.2 MB | 101.1 MB | 70.6 MB |
| resized both ways | 64.4 MB | 37.3 MB | 124.8 MB | 70.6 MB |
| after `/clear` | 64.4 MB | 31.6 MB | 124.8 MB | 70.6 MB |
| three turns later | 65.9 MB | 32.7 MB | 124.8 MB | 70.6 MB |

## A turn copied the conversation every round

Every request re-sends the whole conversation, and a turn thread held it
over and over as owned strings. The context the loop derived was moved into
the thread and kept for the whole turn beside the request built from it,
every text cloned across. Each round, the retained wire prefix
(`llm::wire_history`, the cache's stable prefix) copied every message again,
the new copy built before the old one was freed. And each attempt handed the
thread that serializes the body its own `to_vec()` of the list. At a round's
peak the conversation's text was there four times over, on a thread arena
that keeps what it is given: the larger the session, the larger each turn's
high-water mark.

Message text is now a [`MessageText`], an immutable `Arc<String>` beside the
[`ToolArguments`] that already shared a call's arguments. Every copy of the
messages is shallow, the wire bytes unchanged since it serializes as the bare
string. The request is built by moving the context's own strings
(`backend::build_messages_owned`), so the thread holds the conversation once.
The retained prefix charges a handle's whole buffer to its 8 MiB budget, as
it does an argument's, since sharing does not make a retained allocation
free. `tests/turn_copies_memory.rs` runs a real eight-round turn over 3 MB of
tool output against a stand-in on the loopback, after a warm-up turn has
paid for the HTTP client. The turn raised the peak by **10.3 MB (3.3x the
text)** before and by **0.6 MB** after; the gate allows less than one copy.

For library callers, `MessageContent::Text` and `ContentPart::Text` now hold
a `MessageText`. Construct one from a `String` (its buffer is taken, not
copied) or a `&str` with `.into()`, read it as a `&str` through `Deref` or
`as_str()`, and change one in place with `make_mut()`, which copies the text
first only when another snapshot still shares it.

[`MessageText`]: ../../src/llm/message_text.rs
[`ToolArguments`]: ../../src/llm/tool_arguments.rs

## A recap is a request and no more

A recap (`docs/slash-commands/recap.md`) is written beside a conversation of
any size, and usually in the state this page is about: an app left alone.
Three things keep it out of the resident figure.

- **The conversation is read, never copied.** `RecapRequest::new` walks the
  history from its end on borrowed text, stops at the newest exchanges it may
  carry, and works out how much of each fits before it copies any. What it
  copies is what it sends: 32 KiB at most with the system prompt, for an hour's
  work and for a week's.
- **Nothing is kept in between.** The client, the thread and the channel are
  made for one request and go with its answer. The HTTP client under them is
  the process's one (`llm::http_client`), which the first turn has already
  paid for.
- **The answer is bounded.** A stream past 128 KiB is hung up on, or 4 KiB of a
  refusal, so a model caught in a loop is not buffered to its end.

`tests/recap_memory.rs` asks for twenty recaps of an 8 MB conversation from a
stand-in on the loopback, after a warm-up turn has paid for the HTTP client.
They raise private memory by about 0.25 MB in all. That is the allocator
settling under requests, not anything a recap holds: six thousand more take it
to between 0.4 and 0.65 MB, and as many ordinary turns to between 0.4 and
0.5 MB. Copying the conversation into the request instead raises the peak by
8 MB, and fails the gate, which allows 1 MB of peak and 0.5 MB of private
memory kept. What is kept is read from `RssAnon`, because the resident size
also counts however much of the program's code the kernel has mapped, and that
alone differs by a few hundred kilobytes from run to run.

At rest a session with the feature holds the memory it held without it
(`docs/performance/text-layout.md`): the wait before a recap nobody asked for
is one deadline in the loop's `select!`.

A **prompt suggestion** (`docs/input/prompt-suggestion.md`) follows every turn,
and is the same request in a smaller frame: 12 KiB at most, an answer hung up on
past 32 KiB, and nothing kept but the one line the input box shows. The gate asks
for twenty of those too, over the same conversation and inside the same bounds.

## A read held the whole file

The `read` tool took the window the model asked for — `offset`, `limit`, a
2,000-line default — out of the whole file, which it read into memory first
(`fs::read`) and copied once more when the bytes were not valid UTF-8
(`from_utf8_lossy`). A model asked to look at the end of a log paid for the
log: fifty lines of a 200 MB file cost 200 MB, or 400 MB, and the dynamic
`mmap` threshold had kept many such blocks by then, so the pages stayed.

A text file is now read as a stream (`tools::read_window`): the lines before
the window are counted and passed over, the window's bytes are kept only as
far as the 64 KiB output cap can show, and the lines after it only as far as
the gutter's width needs to know — the end of the window, or the file's line
count when the window reaches its end. The output is the old output byte for
byte: decoding lossily a line at a time is the whole decoding, since a `\n`
byte never sits inside a UTF-8 sequence, and numbering and decoding never
shrink text, so the raw bytes up to the cap and one character past it are
all the cut can show. `read_window_is_format_read_over_the_whole_file` holds
it to the old pipeline over CRLF, a lone `\r`, invalid and cut-short UTF-8,
long lines, empty lines and every offset, limit and cap, through buffers
small enough to split every line. `tests/read_memory.rs` reads the last
fifty lines of a 90 MB log, a window past its end and its first three
lines: **+90.6 MB** of peak before, **+1.2 MB** after, and three times faster.
The stream also gives way to Esc, which a file with no end now needs.

## A flood of output queued without bound

A command's output reaches the code that folds it — the pipe runner's poll
loop (`llm::exec`), a terminal session's monitor thread (`background`) —
through a channel its reader threads feed, 64 KB a read. The channel had no
bound, and the fold, which replays the stream the way a terminal draws it,
runs slower than a pipe can be filled: `yes … | head -c 300000000` queued the
difference, and the run raised the peak by **244 MB**. Worse, the loop that
emptied the channel did so before it looked at Esc or the call's `wait`, and
against a printer that never stops it never finished emptying it: an endless
`yes` with a three-second `wait` was not stopped at all, and the test
process grew until the kernel killed it.

The channel is now a few chunks deep (`OUTPUT_QUEUE_CHUNKS`, sixteen, at most
a megabyte), so a printer that out-runs the fold waits for room, the way a
terminal holds back a program it cannot draw fast enough; the output is the
same, only paced. Each pass folds at most that many chunks before it looks
at the kill, the exit and the wait, and what is left in it at the exit is
taken to its end, since a reader can be waiting for room in it. `tests/output_flood_memory.rs` runs 300 MB through a pipe
(**+3.4 MB** of peak), an endless printer with a three-second `wait`
(stopped at 3.0 s) and 60 MB through a terminal session (**+1.1 MB**).

## Notifications nobody read

An MCP server on stdio writes one JSON-RPC message a line, and the
transport's reader thread forwarded every line to a channel that only a
waiting request drained — and that request passes over notifications. With
no request waiting, nothing drained it at all. A server that logs while the
session is idle (`notifications/message`, a progress stream, a heartbeat)
grew the process by every line it wrote, for as long as it ran: 200,000 log
lines measured **+40.2 MB**. The legacy HTTP+SSE stream forwarded its
notifications the same way.

A notification is now handed to the change sink, which is the only reader
it ever had, and dropped where it is read. Nothing a request reads changes,
since a request classifies a message with a `method` and no `id` as one to
pass over. Telling a notification apart no longer builds a JSON tree of
every line either, a tool's multi-megabyte result included:
`notification_method` reads the message through a probe that keeps whether
it names an `id` and its last `method`, and checks everything else the way a
`Value` parse would (numbers in range, strings well formed, nesting bounded)
while keeping none of it. `notification_method_reads_what_the_whole_message_says`
holds it to the tree's answer over duplicate keys, a `null` id, non-string
methods, out-of-range numbers, deep nesting and malformed input.
`tests/mcp_notification_memory.rs` drives a real stdio transport through
200,000 idle notifications: **+86 KB** after.

## A streaming reply kept every row it had drawn

The incremental renderer that commits a reply to scrollback as it streams
(`ui::StreamRender`, `docs/rendering/markdown.md`) caches the rendered rows of every
complete source line, so that a chunk renders only what is new — and it
kept them as owned rows, a `String` and a `Style` per highlighted token, for
as long as the reply ran. A 130 KB code reply held **1.61 MB** of rows by
the reply's own arithmetic, before the allocator's overhead, and a long
answer set the loop thread's high-water mark for the rest of the session.

The rows are now kept in the compact store the Ctrl+O transcript uses
(`ui::cached_lines`), indexed exactly as before, so the commit frontier, the
preview and the pager's view of a reply still streaming read the same rows:
**353 KB** for the same reply (`a_long_streaming_reply_keeps_its_rows_compact`),
with the stream differential and stress suites holding the committed rows and
the preview to the batch render at every prefix, and `smoke.sh` Phase 121's
token-paced stream holding the screen to no flicker, no duplicate and no
rewritten row.

## The input history, held three times to load once

Every launch seeds ↑/↓ recall and Ctrl+R from `history.jsonl`
(`docs/input/history-persistence.md`): up to ten thousand entries, each kept whole
up to 100 KiB, so a history with pasted logs in it runs to tens of
megabytes. The load read the file whole, parsed every entry into a list
beside it, and the seed copied each entry again into the recall buffer — on
the main thread, before the first frame, so every session afterwards kept
that high-water mark at rest. A 20.7 MB history raised the load's peak by
**42.8 MB**.

The file is now read a line at a time (`history::read_history_tail`), each
line decoded on its own — the same as decoding the file whole, since no
UTF-8 sequence spans a newline byte — keeping only the newest entries in a
bounded queue while counting them all for the compaction decision, and the
seed keeps the strings it is handed. A compaction, still only past the hard
cap, writes a line at a time to a file beside the history and renames it
over the history once whole (`history::write_history_line`). Unit tests
hold the reader to the whole-file load, kept as the oracle, over torn
lines, bad bytes of every class, CRLF and a thousand generated files, fed
through a one-byte buffer too. `tests/history_memory.rs` loads a 1.6 MB file
of 12,500 entries, keeping 10,000 (733 KB of text): the peak rises by
1.25 MB (1.71× the kept text), where the whole-file load raised it by
3.28 MB.

The read has since moved to a thread of its own, so the first frame does
not wait on it (`docs/performance/startup.md`). Its entries come from that
thread's arena, and the pages the read touched beside them stay there: a
session idling with ten thousand entries holds 20 to 30 KB more, of about
4.3 MB.

## A resume read the rollout four times

`/resume`, `--resume` and `--continue` read the rollout file whole into a
string and parsed the history out of it, then walked the text three times
more: for its checkpoints, for its newest model line and for its usage
lines. The last of those built a whole second history to count positions
with, and the text was kept until all four had run (on the `--resume` path,
across the terminal's boot). A long session's rollout is tens of megabytes:
a 20.3 MB one raised the load's peak by **59.8 MB**, on the main thread,
before the first frame.

`session::parse_rollout` reads the file once, a line at a time through one
reused buffer: the meta, the items, the checkpoints, the newest model, the
placed usage lines and whether the file ends torn — and the four whole-text
readers are views of that pass rather than copies of its parsing. The old
readers, kept verbatim as the tests' oracle, are what it is held to on every
fixture shape and on 800 generated files fed whole and a byte at a time; a
line that is not UTF-8 fails the load as `read_to_string` did, and a read
that fails part way fails it. `tests/resume_memory.rs` loads a 16.8 MB
rollout of 3,690 items: the peak rises by 17.2 MB, 1.09× the history, where
the four walks took 50.7 MB.

Two more readers of a rollout went the same way. The `/resume` **listing**
parsed up to 210 lines of each of 200 files to find one preview;
`session::scan_head` parses only the meta and message records — a cheap
peek at each line's `type` steps over the rest unbuilt — and returns once it
has both, usually by line 3. While the rows go by thread titles it also
reads each file's last 32 KiB for the newest one, through the file the head
scan opened and into one buffer the whole listing reuses
(`session::newest_title`), so a listing holds one tail at a time and never a
file (`docs/screen/thread-title.md`). And a **rewrite** (a backtrack, a refused
prompt) built the whole file in memory twice, a string of the items copied
into the string of the file; it now streams a line at a time through a
64 KiB buffer (`session::write_history_lines`) into a file beside the
rollout, renamed over it once whole, so a kill part way leaves the
conversation as it was.

## A second audit: transients sized by their input

A second pass over every subsystem looked for the same shape — a block
sized by what came in rather than by what is kept — and found these. Each
has its gate in a test binary of its own (`ls tests/*_memory.rs`), and each
change is held to the old code's output by a test.

| what | stress input | peak before | peak after | gate |
| --- | --- | --- | --- | --- |
| `/export` | 3.0 MB transcript | 84.6 MB, 78.7 MB kept | 8.7 MB, 0.3 MB kept | `export_memory` |
| an MCP tool result | 5 MiB result | 26.2 MB | 15.9 MB | `mcp_result_memory` |
| hook payloads nobody reads | an 8.9 MB `write`, one `Stop` hook | 29.7 MB | 0 | `hook_payload_memory` |
| a tail of short lines | 48 KiB of `y\n` | 1.8 MB | 80 KiB | `head_tail_memory` |
| an image too large to send | 128 MiB `.png` or `.jpg` | 128 MB | 0 | `image_read_memory` |

- **`/export` expanded every transcript row into owned spans** to join their
  text. A row's spans sit back to back in the compact store's slab, so
  `CachedLines::row_text` hands each row over as one borrowed slice.
- **An MCP tool result was parsed into a tree and deep-copied out of it**,
  after the read had copied its line once more to decode it. The result is
  now handed on as text and read once, by whoever asked, a line that is
  UTF-8 becomes its `String` without a copy, and a lone text item is
  returned as it is. The reader tells a notification or a server request
  apart by the message's top level alone (`mcp::notification_method`,
  `mcp::server_request`), passing over every other value unbuilt; a message
  that could be one is then read whole, so what counts as one is exactly
  what did.
- **An SSE event's data was gathered without a bound** until the blank line
  that ends it. It is held to the 16 MiB message cap (`EventTooLarge`), and
  gathered as one string, so what it holds is what the cap counts — a line
  apiece kept a 24-byte `String` for every empty `data:` line, about 400 MB
  under a 16 MiB bound.
- **An authorization server's answer was read whole** however long it was.
  It is read up to 64 KiB, the cap the providers' own token reads use, and
  within the request's timeout as a whole: the HTTP client's `Read` restarts
  its timeout at every read, so without a deadline of its own a server
  dripping a byte at a time could hold a sign-in for the cap's worth of
  timeouts.
- **Hook payloads were built before any handler was chosen**, so one `Stop`
  hook made every tool call parse and serialize its arguments for nobody. A
  payload is built only when a handler will read it, once, and shared with
  the writers.
- **The link interner kept every streamed prefix of a URL**
  (`https://ex`, `https://exam`, …) for the life of the process, since the
  strip re-renders the growing line on each chunk.
  `links::rendering_growing_line` looks up a URL that runs to the line's end
  without adding it: one entry per URL, where a 44-character URL left 34.
  Such a URL gets its OSC 8 target once a character ends it
  (`docs/rendering/links.md`).
- **`HeadTail` kept the tail of a long output as a `String` a line**; it is
  one byte buffer, with only unfinished and cut lines tracked beside it.
- **An image too large to shrink was read whole** to say so. Past the
  downscale's 64 MiB source cap it is answered from its header, and a JPEG
  — whose decoder reads its whole input before it parses a header — is
  sized off its frame header (`images::jpeg::frame_size`), seeking past the
  metadata segments ahead of it.

## An idle animation, on the emptiest screen

The banner mascot moves while the conversation is empty
(`docs/screen/mascot-animation.md`) — on the one screen where the process is at
its smallest, about 1.1 MB of memory of its own. As first written it added
0.06 MB to that with the animation switched off and 0.18 MB with the
mascot moving, and none of it was the animation's state, which is a clock
and four numbers. Three things were, and each had a general shape:

- **A table of references is memory of the process's own.** The frames
  were written as stills, clips of stills and decks of clips — `&'static`
  all the way down, 2,300 of them. Each is an address the loader fills in
  at startup, so every page of `.data.rel.ro` holding one is private and
  dirty from the first instruction: 52 kB, paid by every session whether
  it ever animated or not. `readelf -S` shows it and nothing in the source
  does. The tables are still written that way and are folded at compile
  time into integers — row bytes and indices, no address in them — which
  is ordinary read-only data, shared and paged in on demand.
- **A diff does not need both pictures whole.** A repaint rendered the
  banner's four rows twice at the terminal's width and diffed the two
  buffers: 0.4 kB a column, 38 kB at 100 columns and 115 kB at 300, for a
  blink that changes two cells. It renders the rows that changed, as far
  along each as the spans ahead of the tail its two versions share — a
  dozen columns — and is held to the same cells by a test.
- **A frame that changes one thing should build one thing.** Every frame
  of the animation went through the whole draw: a buffer the live region's
  size beside the one on screen, rendered to learn that nothing in it had
  changed. Worse than its size was its rhythm — freed each frame, split by
  the small blocks allocated before the next, so the next took a new one
  from the top of the heap. Frames nothing but the mascot asked for now
  write the banner's cells and nothing else.

Measured the same way as everything above (release builds, 100 by 30,
`RssAnon`): with the animation off, and from the first reply on, the
process is the size it is without the feature; while the mascot moves it
is 0.04 MB larger, which is what the churn of building one banner's rows a
frame leaves in glibc's heap. valgrind's dhat puts the heap's peak at
191,187 bytes with the mascot moving against 191,082 with it still.

## Most of an idle session was code it never ran

Everything above is about data. Measured as a whole, though, an idle
session is mostly **the binary's own code**: 8 to 10 MB of it resident, of
which a session at rest runs about one and a half. Code is resident by the
page and the kernel maps the block around each page touched, so what
decides the figure is how scattered the megabyte that runs is — and the
linker's default order scatters it across all twelve, in a way that shifts
by a megabyte with any unrelated change. The plugin system
(`docs/extensions/plugins.md`) is what brought it to light: its code, none of which
runs without a plugin, moved a configured session's idle figure by
0.95 MB.

The fix is a layout, not a diet: `build.rs` has the linker put the
functions an idle session runs side by side (`.text.idle`), and a
configured session of the shipped binary went from 13.96 to
8.02 MB at rest (15.86 to 8.90 MB once read back from disk). In a later
comparison against a binary that already had this layout, selecting generic
functions by type took the configured Linux `dist` median from 9.86 to
**8.30 MiB**. The layout has since taken in what a session runs once it is
used or resumed: after two turns one holds 16.8 MiB where v0.25.0 held 23.2,
and a resumed conversation 13.5 MiB where it held 18.4. The saving was in
file-backed code each time, not the heap. See
`docs/performance/text-layout.md` for the measurements. When comparing
allocations between builds, **keep the layout and page-cache state the
same**; `scripts/text_layout.sh measure` reports both cache states.

## An MCP server's tools

v0.24.0 idled at 12.3 MiB in the benchmark above, and the builds after it
were seen to take more. To find out why, v0.24.0, v0.25.0 and the tree after
it were built in the shipped `dist` profile and left at rest in the same
sessions: an empty one, one with a provider and a model, with 60 and with 300
skills, and with MCP servers of 5 to 300 tools, over stdio and over HTTPS.
Skills were the first suspect, and cost the same in all three. Two things had
grown. One was code, in the tree after v0.25.0 alone: the idle layout's list
had gone stale, which cost every session about 1.5 MB, and 3 to 5 MB in a
`release` build (`docs/performance/text-layout.md` *What a stale list costs*).
The other, in both, was the heap of a session with a large MCP server.

One server of 300 tools over HTTPS, at rest (KiB, medians of 25):

| | RSS | Anonymous | The heap | The threads' arenas |
| --- | ---: | ---: | ---: | ---: |
| v0.24.0 | 19,924 | 7,372 | 2,836 | 3,616 |
| v0.25.0 | 21,572 | 9,480 | 4,872 | 3,680 |
| the tree after it | 23,132 | 9,316 | 4,912 | 3,496 |
| with what follows | 11,736 | 3,032 | 1,076 | 1,048 |

The last row's RSS has a second saving in it, of code: such a session's was laid
out at the same time (`docs/performance/text-layout.md` *With MCP servers*).

The tools' schemas are 220 KB of text, and as `serde_json::Value` trees they
are 2 MB: every object is a hash table, and every key and string a block of
its own. A session had them that way five times:

- on the thread that reads the server, which built each message whole, in an
  arena of its own that kept the room;
- in the manager, for as long as the server was connected;
- in the catalog `toolsearch` loads from, for as long again
  (`docs/tools/tool-search.md`);
- in each rebuild of the backend, all of them at once on their way to that
  catalog;
- in the snapshot for the `/mcp` page, taken at every event with the page
  open or closed.

v0.24.0 did all of that. What grew was the number of events: v0.25.0 also
asks a server that has connected for its prompts, and the tree after it for
its resources and skills, each list an event of its own when it comes. The
first event's copy had fitted into the room the parse left. The next could
find that room taken, and then the heap grew by as much again, 2 MB, and kept
it. That happened in none of 50 sessions of v0.24.0, in 26 of 50 of v0.25.0,
where it hung on when the prompts came, and in all 30 of the tree after it. With
its tools alone the same server took 2.8 MB of heap in all three.

Now none of it is kept as a tree:

- **What is kept is text.** The schema the manager has and the definition the
  catalog has are `json_text::JsonText`, the JSON as it is written, which a
  copy shares. Each is a `Value` only while it is read, as the tool joins a
  request or its page opens.
- **The thread that reads a server builds nothing.** A result is handed on as
  the text it came as (`mcp::parse_incoming`), and whoever asked reads it. A
  list is read an entry at a time (`page_entries` in `src/mcp/protocol.rs`),
  as a provider's models are, each built and dropped before the next.
- **A snapshot shares the lists it shows**, so one is taken at every event
  for the price of a few names.

`tests/mcp_tools_memory.rs` connects the real manager to a server of 400
tools and does on each of its events what the event loop does. A listing of
384 KB left 9.8 to 13.0 MB behind, and leaves 1.5 MB. An entry that can't be
read (half an emoji, from a server that cuts its text by UTF-16 units) costs
only itself now, where it took the whole listing with it.

**Servers that connect together share a client.** The cache of HTTP clients was
asked before one was built and told after, so each thread that came meanwhile
built its own, a blocking one with a runtime thread, and all but one were thrown
away. The first builds it now, and the rest wait for that (`Shared` in
`src/llm/mod.rs`).

## The rule

The pattern generalises past this one function: **do not build a tree of a
body you are going to read seven fields out of.** Where a response is large
and mostly ignored, hold the records as `RawValue` and decode them one at a
time. The cost of getting this wrong is not a spike — glibc will not give the
pages back, so it is a permanent addition to a process the user leaves
running all day. `src/llm/models.rs` was taken for the only place in the tree
that read a large external list, and the MCP manager's tool specs for small,
fixed schemas. They are as many and as large as a server's author makes them.
So the rule has a second half: **what is kept for the session is kept as its
text** (`json_text::JsonText`), and is a tree only while it is read. The
`Vec<Value>`s that are left are `llm::tools`' own specs, which are small and
fixed, and the MCP tools few enough to ride every request.

The same rule wears a second coat for pictures: **never decode a picture
whole to make a small one, and never decode what you were handed encoded.** A
screenshot is the largest single allocation this process ever sees, and the
allocator's dynamic threshold turns the second such allocation into a
permanent one. `images::fitted` streams rows; `clipboard::linux` streams
bytes.

And a third for the request: **never allocate anything picture-sized per
turn.** An attachment is encoded once and shared (`images::attachment`), the
request is serialized from the messages by reference on every wire, and the
body leaves the process through a pipe of small chunks rather than as a buffer
(`llm::body::streamed_request`). A block that size, asked for every turn on a
fresh thread, is a block glibc will keep in some arena sooner or later.

And a fourth for anything rendered as it streams: **keep what the view can
show, not everything it has seen.** A cache sized to the input rather than to
its window is a cache sized by the largest input the session ever met, for the
rest of the session.

And a fifth for anything that moves on an idle screen: **an idle screen
pays for what changes, not for what is on it.** Constant tables hold no
addresses, a diff is built no wider than the change, and a frame that
changes one thing does not render the rest to prove it.

And a sixth for work moved off the loop: **a new thread is a new arena.** A
transient that was harmless on the loop thread, where the next allocation
filled the hole it left, is a high-water mark of its own on a worker. Build
the final form directly, in pieces the size of a line.

And a seventh for the code itself: **what has run once can stay resident
with whatever the linker left beside it.** Keep the functions a session runs,
as it starts and as it is used, listed in both `layout/idle-functions.txt` and
`layout/idle-functions-legacy.txt` (`docs/performance/text-layout.md`), and
refresh both profiles when they change: `scripts/text_layout.sh check` names
what the lists lack, and CI runs it on `main`.

And an eighth for anything a session reads: **read what you need, a line at a
time, never the whole file to take a part of it.** A log the model reads
fifty lines of, a rollout a resume adopts, the input history a launch seeds:
each was read whole and walked, some of them several times, and each is now
read once, as a stream (`tools::read_window`, `session::parse_rollout`,
`history::read_history_tail`), into what is kept and nothing beside it —
and a file that is too large to be worth reading is answered from its head
(`session::scan_head`, `images::jpeg::frame_size`).

And a ninth for anything that queues: **every queue needs a bound and a
reader.** A command's output out-ran its fold and queued hundreds of
megabytes; an MCP server's notifications queued for a reader that ignored
them. A bounded channel holds a producer back the way a terminal holds back
a program it cannot draw fast enough, and a message nobody will read is
dropped where it is read.

And a tenth for what is handed out at every event: **share it, don't copy
it.** The `/mcp` page's snapshot was a copy of all that every server offers.
It was harmless at one event a server, and grew the heap for good at two.
