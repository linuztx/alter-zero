# Slow streams — a few tokens a second through the inline pipeline

Date: 2026-09-20

## The question

The dummy backend streams its canned replies **a word every 45 ms**, and the
smoke suite drives every inline-rendering guarantee at that pace. A real model
on a struggling machine — a 7B model on a laptop CPU, a saturated API — streams
**tokens**, not words, and at two to seven of them a second. Two things change
at that speed, and neither is a matter of degree:

- **Every intermediate state is on screen long enough to read.** At 45 ms a
  half-open `**`, the first backtick of a fence, a `##` with no heading text
  yet, a table header before its delimiter row, all pass in one animation
  frame. At 300 ms a token each of them is a *frame the user looks at*, and a
  row committed to scrollback has a third of a second in which the strip
  above the box can contradict it — show it a second time, or show it
  differently.
- **The chunk boundaries land where a word split never puts them.** A real
  tokenizer's pieces cut `**bold` into `*`, `*bo`; a fence opener into one
  backtick at a time; a paragraph break rides one piece with the next line's
  first characters. `stream::chunks` — the word split every scripted demo
  streams by — can produce none of those, so nothing had ever driven the
  boundary through them at all.

So the question was not "does the renderer hold at every prefix" (it did —
`stream_render_is_prefix_stable_over_every_prefix` and the hostile-soup fuzz
already drove every *character* prefix of a corpus through it) but "does the
**terminal** hold when those states last": the frames the loop emits, the
rows it blanks, what a terminal that honours no synchronized update would
present.

## The rig

Three pieces, all reusable, so the answer stays checkable:

- **`ALTER_ZERO_CHUNK_DELAY_MS`** — the pause the dummy takes after every
  streamed piece of reply text (and every live tool-output line):
  `stream::CHUNK_DELAY`'s 45 ms unless set. The twin of
  `ALTER_ZERO_STARTUP_DELAY_MS`, threaded the same way
  (`DummyAi::with_chunk_delay`, `tui::config::chunk_delay`, the one
  `replay`/`pace` pair in `stream::dummy`). `ALTER_ZERO_CHUNK_DELAY_MS=400
  alter-zero` then `stream some markdown` is the interactive form of this
  document. `0` is for a run nobody watches (`tests/headless.rs`): it takes
  the demo's other pauses out too, its thinking and the tool that "runs"
  included, and only the startup delay stays.
- **`stream::tokens`** — the stress twin of `chunks`: token-sized pieces that
  walk a cycle of lengths averaging three characters (`TOKEN_LENGTHS`, one-
  and two-character pieces included), cut short wherever a run of marker
  characters (`*_~` `` ` `` `#-|=>:` and the digits) would ride one piece
  whole, so every run the renderer classifies a line by streams **one
  character at a time**: `**` as `*` + `*`, a fence as three pieces, `|---|`
  as five, `10.` as `1` + `0` + `.`. Every partial-marker predicate the
  committer carries — `has_unsettled_block_prefix` (the partial fence,
  heading, thematic-run and list-marker checks, at every container level),
  `has_open_inline`, `has_forming_url` — is exercised on every occurrence.
  Deterministic (the
  smoke phase times a turn by its piece count), faithful (the pieces
  concatenate to the input), never longer than `TOKEN_MAX_CHARS`, never
  cutting a character in half.
- **The `markdown` scenario** — a prompt mentioning "markdown" plays
  `stream::MARKDOWN_TOUR`, a document that carries every block kind the
  renderer knows: an `#` heading over a wrapped paragraph, `**bold**`,
  `*italic*`, `~~strike~~`, `` `code` ``, a `[link](…)` and a bare URL, a
  bullet list that wraps and nests three deep, an ordered list with a
  two-digit ordinal, task items, a two-line blockquote, a Python fence with a
  **blank line inside it** (content, never a paragraph break), a Rust fence
  whose signature is **longer than eighty columns** (a withheld multi-row
  line), a three-column table with two-column emoji, a `---` rule, an `###`
  heading, and the hand-off. It is **one text-only message** — no thinking
  phase, no tool calls, nothing to split the reply — so the incremental
  renderer carries the whole document from its first character to its last,
  and it is written so that **no two content lines render alike**, which is
  what lets the smoke phase count each row exactly once. It sits below the
  `table` demo in the registry (a "markdown table" prompt means that one) and
  carries the `/init` guard the file and agent demos carry, since `/init`'s
  canned prompt asks for Markdown headings.

`scripts/smoke.sh` **Phase 121** streams the tour at 90 ms a piece on an
80×24 terminal (about 65 s, ~720 pieces) and, beside it, at 45 ms on a 40×12
one, where the signature wraps to three rows, the table falls back to
key/value records and the preview slot is a couple of rows. It watches the
wide turn three ways, about a dozen times a second (800-odd samples over
the turn):

1. **Scrollback is append-only.** Each sample of the terminal's history
   (one `capture-pane -S -` split at the screen height — every row that has
   scrolled off the visible screen) must be a prefix of the next. A
   committed row that changed, moved or was written twice shows up here.
   And **the box never hops up**: the region is content-anchored, so a
   commit pushes the footer down until it reaches the bottom and nothing
   pulls it back — a sample whose footer's last row is above the previous
   sample's is a bounce.
2. **No content row is on screen twice.** Thirty-three phrases, one per line
   of the tour, are counted across history plus the visible screen; any
   count above one is a duplicate. `committed ++ preview` is the reply at
   every instant (the one-frontier contract, `docs/rendering/markdown.md`), so a row
   committed while the strip still previews it — the slow-stream
   duplicate-line shape, which at this pace stays on screen for a third of a
   second — shows up as a count of two. A duplicate must survive **two
   consecutive samples** to count: `tmux capture-pane` reads the grid as
   bytes parse, so a single sample can catch a synchronized update
   half-applied, and that transient is exactly what mode 2026 exists to
   hide.
3. **The byte stream**, recorded with `tmux pipe-pane`: every live-region
   clear inside a synchronized update (Phase 15's rule, over a turn a hundred
   times longer) — and, after the change below, **no live-region clear at
   all**.

Then the settled transcript must carry all thirty-three phrases exactly once,
in document order, with the footer ending on the last row and one composer on
screen, and every grid row the same width.

## What the run showed

The **pure** layer was already right, and stayed right under the new split:
`the_markdown_tour_streams_prefix_stable_at_every_width` drives every
character prefix of the tour through the differential invariant at widths
20, 40 and 80, and
`the_markdown_tour_never_previews_a_committed_row_token_by_token` drives the
exact token pieces the dummy streams, with the strip capped to what an 80×24
region can reserve, asserting no non-blank preview row is ever already in
scrollback and that the capped preview always tail-follows.

The **boundary** rendered both sessions correctly: every phrase once, in
order, the box flush at the bottom, the grid aligned, 0 clears outside a
synchronized frame. What the recording also said, from one 65-second turn:

| frames | bytes | shape |
| --- | --- | --- |
| 2 184 | 361 KB | the whole turn, ~33 fps (the status chain's 32 ms) |
| 2 065 | — | under 300 bytes: the spinner and the timer, a diff each |
| 49 | 107 KB | a commit: `ESC[J` blanks the live region, then a full repaint |

That last row is the finding. `write_above` — ratatui's portable
`insert_before`, ported — scrolls, writes the committed rows, then clears
from the region's new top to the end of the screen, and `paint_frame` repaints
the region into the blank. Inside one synchronized update the blank is never
presented, which is what Phase 15 proves and `docs/architecture/flicker.md` explains. But
a terminal that does not honour mode 2026 — Terminal.app, xterm, an older
VTE — renders whatever it has parsed when its refresh comes due, and a commit
frame is 1.6 KB on average and 3.9 KB at the widest, against a 4 KB pty read.
A frame split across two reads with the `ESC[J` in the first one is a
presented frame with **no box** — the streaming blink the flicker fix
removed everywhere a synchronized update reaches, still alive everywhere it
doesn't. At 45 ms a word a commit lands every couple of seconds; at a slow
model's pace it lands once per completed line, so the box would blink about
once a second for the length of the reply.

The sampling found a second thing, and read it first as scrollback
changing: twice in a run, the history's *length* dropped by two rows, and
the frames at those samples showed the box sitting two rows above the
screen bottom with blank rows beneath it — right after the Python fence
closed, and again after the Rust one. That is the strip. A closing ```
leaves nothing uncommitted (every code row is in scrollback, and the fence
itself renders no row), so `StreamRender::preview` answered with **no
rows**, `preview_rows` reserved none, and the strip dropped its preview
slot *and its gap*: the region shrank by two, in place, the box with it.
The next line's first character brought the slot back, and the box dropped
two rows again. At 45 ms a word the whole excursion is one frame; at a
slow model's pace — with the tour streaming the fence one backtick at a
time, then a newline, then the next opener — the box sits up there for
half a second on every code block.

A watch for exactly that — the footer's last row must never move *up* between
two samples — then caught the smaller sibling once the first was fixed: a
one-row hop at every fence **opener**. After a paragraph break the strip
holds the break's blank row plus the trailing line; streamed one backtick
at a time that line is `` ` `` and then `` `` `` — prose, one row — and at
the third backtick a fence marker, which renders **no** row. The preview
went from two rows to one for the length of a token, then back to two when
the opener's newline put an empty code row under it. And the same
invariant, written into the pure differential harness, found a third
shape the terminal runs never reached: at a narrow width a table header
wrapped as prose while its delimiter streams collapses into a shorter grid
the moment the delimiter confirms, and the grid into key/value records when
the first data row arrives — a re-layout of the same lines that happens
to be shorter.

## The change: repaint in place

The clear was never load-bearing. `paint_frame`'s blit writes **every cell**
of the region (`visible_cells` emits the blanks too; only a wide glyph's
shadow is skipped, and the glyph covers it), so the rows the region occupies
after a commit are overwritten whatever they held — the previous region's
lower rows, shifted up by the scroll. What the clear also covered was the
strip of rows *below* the new region that the previous, taller region had
occupied: a frame in which a forming table's whole block commits while the
strip collapses from its multi-row preview to one row pushes the region down
by fewer rows than it shrank, and the old region's tail is left beneath it.

So `write_above` no longer clears, and `paint_frame` paints **first** and
then blanks exactly those rows: from the new region's bottom to the larger of
`repin.clear_below`'s vacated rows (a plain shrink) and `painted_bottom` (the
bottom of the region as it was last painted, which `scroll_up` now carries
through every scroll since a painted row is a screen row). Below the region
is always free — the box is the bottom-most content — so over-clearing costs
at most a blank row, and a per-row `ESC[2K` there can never blink anything.
A terminal that presents a half-parsed commit frame now shows, at worst, a
box whose lower rows are one frame behind its upper ones.

Two paths needed a word. `clear_scrollback_and_screen` (every purge rebuild)
resets `painted_bottom` to zero, since a blank screen holds no region to clear
beneath; and `restore`, the one flush that no paint follows, blanks the region
itself after a pending flush at quit — what `write_above`'s clear had been
doing on that path — so an exit never leaves a torn box behind. The tmux
ordering bug the old clear stepped around ("a full clear immediately followed
by a scroll spills garbage to scrollback") is moot with no full clear at all.

That left every committed line repainting the whole region, 1.6 KB of it, a
row from where it had just been. It no longer does: the terminal moves the
rows itself and the box is not written at all
(`docs/architecture/flicker.md` *The box is never rewritten*). What this
section describes is the path a frame takes where the terminal can't, and the
rows below the region are blanked by the same rule on both.

Phase 15's liveness self-check moved with it: it used to fail on a recording
with no clears, as proof the meter had seen the commit path; it now fails on
one with no synchronized frames, and Phase 121 pins `clears=0` as the design.

## The change: a preview that shrinks leaves its rows

The strip is the region's only elastic content, and between two tokens
nothing about a reply that is still streaming has changed except the
frontier, so the rows it reserves must not go because the next token reads
the same lines differently. All three shapes do that, and no per-shape rule
covers the third (a table's re-layout is shorter or taller by an amount only
the layout knows). So the strip keeps the height it stood at, less every row
that moved to scrollback, and what the preview no longer fills stays blank
for the next content to land on. The closer's case keeps the slot's gap; the
opener's case keeps the row the `` `` `` prose held a token earlier (that
prose is no longer drawn, `docs/rendering/markdown.md` *A marker still open*);
the table's case keeps the wrapped header's rows until its data rows fill
them. Those rows are geometry, not content: the next content takes them
rather than stacking under them, and a terminal short of room gives them up
first.

`StreamRender` kept that floor at first, padding its own preview up to it. It
is the strip's now (`ui::StripFloor`, the next section): one floor for a
reply, a thought and a call alike. `StreamRender::preview` answers with what
the reply has to show and nothing else. It ends on a row that says something,
and is empty when no such row is left outside scrollback: after a closing
fence, an opening one, a finished line of code, the blank lines inside a
block. The renderer could not tell a pause between two tokens from a model
gone quiet, so its padding stood under every code block for as long as the
model took to go on: two blank rows, and one more for each blank line the text
had stopped on.

A partial state drawn taller than what it becomes still leaves rows behind
it, and under a forming table nothing takes them before the block closes,
since a table commits nothing until then. A link's target streaming in a
table cell was the worst such state: the raw `[See FAQs](https://…` widened
its column until the `)` landed and the grid shrank back to its labels,
leaving eleven blank rows under a six-row grid at 135 columns. So the strip
previews a link still forming as its label (one with no label, as its address
so far), whose finished form is never narrower (`docs/rendering/links.md` *A
link still forming*).

The one-frontier contract (`committed ++ preview == assistant_lines(prefix)`)
has a single tolerance: a fence still open keeps its blank lines as content,
and the strip draws none of them before a line follows, so the screen may
lack the **blank rows the batch render ends on**
(`matches_up_to_trailing_blanks`). Every other row still has to match, and the
screen never holds one the batch render doesn't. `assert_stream_matches_batch`
fails any step whose preview ends on a blank row, over the whole hostile-soup
fuzz corpus at every width, and
`no_reply_lifts_the_composer_between_two_tokens` drives the three shapes
through the strip a character at a time.

The smoke phase's own hop watch confirms a lower footer against a second
capture a beat later, since `tmux capture-pane` can read a frame
half-parsed — the screen scrolled, the region not yet repainted, the old
footer a row up — and a real hop lasts a token where a torn frame lasts
microseconds.

## The strip holds the rows a settled cell gives back

The rule above holds inside one streamed reply. A turn is more than one: a
thought, a sentence, a round of calls, another sentence. What is live in the
strip settles **shorter than it ran**, and each time it does the region loses
rows that never moved to scrollback. A thinking block of four rows commits
one line and its spacer, so the composer rose three rows; the next words or
the next call took them back, and it dropped again. Recorded from a turn that
thinks, says a line and runs a tool, over and over, the way a model narrates
its steps, with the thinking shown:

| step | the composer | how long it stayed there |
| --- | --- | --- |
| the thought settles | 3 rows up | 25 ms |
| the reply's first words | 3 rows down | until the next thought |

Once a step, and on a quick model that is a flicker of the whole box, its
rules and the footer. A lost connection's row, a queued call resolving into
fewer rows than it waited in and a group's cell losing its hint did it too.

So the rows are held for whatever comes next, and between quick steps **the
composer never rises**. `ui::StripFloor` keeps how tall the strip stood on the
last painted frame. Each frame, once the reply's preview has said its height
and before anything is sized, the boundary calls `settle` with the rows
waiting to commit: the strip must stay as tall as it was less what moves to
scrollback, and the difference becomes `App::strip_floor`, the fewest rows the
preview slot may take, its gap included.

- **They are held above the status line**, in the preview slot, so the status
  line stands still with the box, and what comes next lands on them rather
  than stacking under them.
- **The slot can be one row, its gap, with nothing in it.** A reply whose
  every row is in scrollback has no spacer under it yet, so the gap stays; and
  where a settled cell gave back a single row, that row is all there is to
  hold. It rides over the status line then (`ui::layout::held_gap_rows`,
  counted by `ui::hang_rows`). The slot used to cost two rows wherever it
  opened, so the box stepped down by one under every command that streamed.
- **The rows above the box that come and go on their own aren't counted.** A
  toast and a queued message sit straight above the composer, under the
  status line, and leave when their time or their turn comes. Holding rows
  for them would keep a hole where the user has just watched something go.
- **It lets go** when the turn ends (the region is reseated under the turn's
  last rows, `term::set_view_height`), under a modal, which paints no strip,
  and on every purge rebuild (`StripFloor::restart`), whose box has no last
  place to keep. Between turns it is always 0.
- **A short terminal comes first.** The held rows are clamped to what the
  region has left for the slot, so they are the first to go when there is no
  room, and they never flow into scrollback: they are not content
  (`docs/architecture/strip-flow.md`).

It is one number about the frame, not about any cell, which is why it is not
in the cells: each builder knows how tall it is, and none knows what stood in
the strip before it or what has committed since.

### One blank row is all that stays

The rows are worth holding while something is about to land on them. They used
to be held until it did, and a slow step left them standing as a hole over the
status line, where one blank row belongs. It was reported from five web
searches run at once, with **Verbose output** on:

```
● Bash(python3 search.py 'linuztx site:x.com')
  ⎿  Waiting…

● Bash(python3 search.py 'linuztx site:youtube.com')
  ⎿  Waiting…



⣀⣀⣀⣀⣀⣛⣀⣀ Harmonizing… (8s · ↑ 8k tokens · esc to interrupt)
```

A scripted model playing 160 turns against the real binary, sampled some
eighty times a second, found the same hole behind most ways a turn can slow
down:

| while the turn waited on | blank rows | for |
| --- | --- | --- |
| the next call of a batch, behind one that streamed | 4 | as long as it ran |
| the model's next step, after a command that streamed, cleared its screen or failed | 3 to 5 | the whole wait |
| the arguments of the next call, after that or a shown thought | 4 | until it opened |
| a request being retried, an agent in the background, a session step | 3 to 4 | the whole wait |
| the reply, after a code block closed (every view) | 2 to 4 | until the next line |
| a short command, after a long one in the collapsed group (the default view) | 2 | as long as it ran |

So the rows are let go once they have stood as they are for `STRIP_HOLD`,
250 ms on the frame clock (`App::set_pulse`), **whatever is or isn't live**.
The box steps up once, to its one blank row, and stands there.

Not at once: a batch of pings would then lift the box at the end of every call
and drop it again as the next one prints, the flicker this section is about.
Steps quicker than the hold never move the box at all. Four things keep a slow
one from moving it twice:

- **The hold counts from the last change.** It starts again whenever a held
  row is taken or a settling cell adds one. A thought that comes and goes over
  rows already waiting leaves all of them to the cell after it, and an output
  redrawn shorter and longer never bobs the box.
- **What the model is writing holds them longer**, `WRITING_STRIP_HOLD`,
  1 s: a line of the reply, an open thought, or the calls it is about to
  make (`ui::live::written_so_far`). A reply at forty tokens a second takes
  700 ms to fill a row of 120 columns and the whole second for 140, and a model that has just thought a
  step through takes about as long to write its calls, which show nothing
  until their round is announced. With one hold for everything the box rose
  in the middle of either and dropped again. It counts as writing until
  `STRIP_HOLD` after the last piece, since a round is announced a step ahead
  of its cells: hooks run and agents are launched in between. An edit of a
  hundred lines takes far longer, and lifts the box once.
- **A tail about to open is waited for.** A running command's output is shown
  once it has been coming for `TOOL_TAIL_DELAY`
  (`docs/tools/tool-streaming.md` *The tail waits out a burst*). A hold that
  ran out inside that moment would lift the box just before the tail opened on
  the rows (`ui::live::tail_is_opening`).
- **The collapsed group holds them while it has a call left to step to**, for
  `GROUP_STRIP_HOLD`, 750 ms. Its row names each call of a batch for 700 ms
  (`docs/tools/tool-groups.md` *The hint row*), as tall as the command it
  names, and a shorter hold would bob the box as it stepped through long
  commands and short ones. On the last one there is nothing to wait for, and
  the plain hold applies (`ui::live::group_will_step`).

The holds were twice as long at first, 500 ms and 1.5 s, and the wait showed:
an extra blank line that stood for a moment and then closed. Some hundred
turns were played in three views at each of a dozen settings, counting how
often a rise of the box was taken back within 600 ms. At 250 ms and 1 s the
typical gap is half as long (0.28 s, from 0.53 s) and the box is taken back no
more often. With 150 ms and 500 ms it was four times as often.

And a command that prints as it exits has nothing to give back. Each search
printed its hundred lines on the way out, so the tail of its output opened for
a single frame (13 ms, recorded) and the settled cell was two rows shorter.
The tail waits out such a burst, and the cell goes from `⎿ Running…` straight
to its settled shape.

## What stays as it was, and why

- **Every frame hides and re-shows the cursor.** 2 184 hides in the run. The
  Hide is what keeps a cursor-trail terminal (kitty) from streaking on a
  scroll (`docs/architecture/flicker.md`); the frames it brackets are tiny (under 300
  bytes, never split across a pty read), so a terminal without synchronized
  output cannot present the hidden state in practice.
- **Some partial states** — a `##` styled as its level settles, a header row
  shown as prose until the delimiter confirms it, a `[label]` in its brackets
  until its `(` arrives — are the strip's, never scrollback's: what the text
  is so far, with nothing yet to say it will be anything else. A marker is
  not one of them any more. A `**` or a backtick used to be drawn too, on the
  reasoning that hiding it would mean showing nothing for the line; it only
  means showing the line without it, which is what the finished line does
  (`docs/rendering/markdown.md` *A marker still open*).

## Testing

- `stream::tests::script`: `tokens` round-trips, stays under
  `TOKEN_MAX_CHARS`, is finer than words, splits `**` and ``` ``` ``` runs and
  carries a newline mid-piece, is deterministic.
- `stream::tests::dummy` checks that replay requests the configured
  `with_chunk_delay` after each chunk and before sending the next event.
  The test reads the channel at each pause because a delayed receiver can
  read several buffered chunks in quick succession. A separate test checks
  that `Pace::WATCHED` sleeps for at least the requested duration.
- `stream::tests::turns` / `scenario`: the `markdown` cue plays a text-only,
  token-paced turn whose chunks reconstruct `MARKDOWN_TOUR`, carrying every
  element, the image acknowledgement and the hand-off; every content line of
  the tour is distinct; the registry example selects it and `/init`'s prompt
  never does.
- `ui::tests::stream_render`:
  `a_line_that_says_nothing_yet_previews_nothing` (a fence line, a finished
  line of code, the blank lines of a block, the bullet home untouched);
  `a_forming_table_of_labelled_links_never_shrinks_the_strip` and
  `a_labelled_link_still_forming_never_shrinks_the_strip` (a link's target
  streaming, in a table or in prose).
- `ui::tests::stream_stress`: the two tour tests above, and the preview never
  ending on a blank row, inside `assert_stream_matches_batch` over the fuzz
  corpus.
- `ui::tests::strip_floor`: a turn driven a frame at a time in the boundary's
  order (an event, the commit, the preview, `settle`, the geometry). With no
  clock running: each way a cell settles shorter, what lets go,
  `no_reply_lifts_the_composer_between_two_tokens` and
  `no_turn_ever_lifts_the_composer`, four hundred random turns of thoughts,
  replies, calls and batches.
  `held_rows_never_squeeze_or_flow_a_short_terminal` walks the heights.
  On a clock, a frame every 32 ms:
  `a_batch_printing_as_it_exits_keeps_one_blank_row_over_the_status_line` is
  the report; a quiet call, a slow model, a stalled reply and a short command
  in the group each let go, and each of the four things above has the test
  that holds the box still.
  `a_streaming_reply_keeps_one_blank_row_over_the_status_line` pauses after
  every character of the tour, and `held_rows_never_outstay_their_hold` plays
  random turns at random paces: always one blank row, more of them only for
  their hold, and nothing but letting go lifts the composer.
- `scripts/smoke.sh` Phase 121: the three watches, the settled transcript,
  the narrow session; Phase 15: the synchronized-update rule, its liveness
  check on the frames; Phase 208: the box never rises while a turn runs
  (`docs/architecture/flicker.md` *Testing*); Phase 216: a batch of real
  commands keeps one blank row over the status line, whether a call prints as
  it exits or hands its rows to one that says nothing; Phase 217: so does a
  model that stops after a command, inside a code block and after one, and a
  short command behind a long one in the collapsed group.
