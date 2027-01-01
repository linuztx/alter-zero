# Scrollback refill — a rebuild paints the screen first

Date: 2026-12-31

## The symptom

Rewinding a long conversation over ssh to a small VPS froze the app. Esc Esc
Enter drops an exchange off the end of the conversation, and for seconds
nothing on the screen moved and no key was read.

A rewind is a **purge rebuild** (AGENTS.md invariant 3). What is in a
terminal's scrollback can't be taken out again, so the screen and the
scrollback are purged and the conversation is written afresh, its newest
10,000 rows (`RESIZE_REFLOW_MAX_ROWS`). All of them were rendered, encoded
and written on the loop, in one synchronized frame that ended on the screen
the user was waiting for:

| | written | on this machine | over ssh to a small VPS |
| --- | ---: | ---: | ---: |
| 10 turns | 282 KB | 72 ms | 0.43 s |
| 50 turns | 1.5 MB | 0.37 s | 2.0 s |
| 200 turns | 2.6 MB | 0.63 s | 3.3 s |

(From Enter to the message back in the composer, at 120×40, by
`examples/latency_probe.rs --scenario rewind`. The VPS is emulated: 40% of a
core behind an OpenSSH server in a network namespace of its own, and between
that and the client a line of a megabyte a second. Its round trip of 50 ms is in
every time here.)

A third of it went on rendering, the grammar over every file and diff in the
conversation; the rest on the escapes and the line. A key pressed right behind it
had its echo wait for all of those bytes. And every other rebuild cost the same: a
resize, `/resume`, `/theme`, the close of a permission prompt that had pushed the
chat up.

## What happens now

The user sees a few dozen of those rows, so those go first:

1. **The screen.** `ui::repaint_screen` renders the newest rows of the
   conversation, two screens' worth, and `InlineViewport::reflow_screen` purges
   the terminal and paints what the screen has room for, the live region under
   it, in one synchronized frame. It is the same few kilobytes whatever the
   conversation's length. One no longer than those two screens is written
   whole there and then, and everything below is skipped.
2. **The rows above it are rendered** by the worker thread that renders the
   Ctrl+O transcript's (`tui::workers::spawn_render_worker`), a few items at a
   time (`ui::ScrollbackRefill`).
3. **They are written** into the scrollback a slice at a time, between the
   frames that follow (`tui::refill`, `InlineViewport::refill_scrollback`).

| | the screen is back | | the scrollback is whole | |
| --- | ---: | ---: | ---: | ---: |
| | here | VPS | here | VPS |
| 10 turns | 2 ms | 63 ms | 41 ms | 0.8 s |
| 50 turns | 3 ms | 74 ms | 0.20 s | 1.8 s |
| 200 turns | 4 ms | 80 ms | 0.34 s | 2.6 s |

A key pressed while it fills shows within 6 ms here, and within 0.14 s there. On
a line a quarter as fast (250 KB a second) 200 turns took 12 s: the screen is
back in 0.11 s now, and the slowest key took 0.43.

### Newest first, then oldest first

The jobs go from the screen up. A rebuild keeps 10,000 rows and no more, the
newest, so which row is the first one kept is known only once every row under
it has been rendered. A job is eight steps of the conversation, a step being
what the inline view draws as one: an item, a collapsed group, a parallel MCP
run. A group counts over the whole history and is a line of text, so its rows
are made on the loop as the job is handed out; an item goes as a copy, with the
width, the paths, the theme and the look of a link it has to be rendered under.
Two jobs are out at a time, so the worker has its next one at hand and little
of the conversation is copied at once.

**A reply goes along rendered**, where the Ctrl+O transcript has it. It is the
grammar's work and most of a conversation's, and it looks the same in both views,
so its rows are copied from the transcript's cache (`TranscriptCache::reply_rows`),
on the screen too. The cache keeps what a rewind left standing, so its rebuild
takes half as long and the worker's next is the tool cells between the replies. At
another width or in another theme the cache has nothing to give, and a reply is
rendered as any other item is.

The rows come back compact (`CachedLines`, `docs/performance/memory.md`) and
are written in the other order. **A scrollback takes rows at its end only**, so
the oldest has to go in before any other, and nothing is written until the last
job is back.

### Writing rows behind the screen

A row enters the scrollback one way: it scrolls off the top of the screen. So a
slice passes its rows through the screen's first two, the fewest that scroll
margins can hold, inside one synchronized update: the two are cleared and the
margins set to `1;2`, the slice's rows are written two at a time and pushed off
into the scrollback by as many linefeeds, and what stood there is put back. The
rest of the screen is not touched and the cursor goes back to its seat. The first
of the two is as a rule a row of the conversation, which the viewport keeps for
that (`term::backlog`).

The margins are set once a slice, not once every two rows. tmux passes on to its
own terminal what stands inside them at each change, and nothing of a row of
text that has come and gone since the last one. A rewind of 200 turns sends
200 KB down the ssh line to a tmux now, and used to send 1.2 MB.

A terminal that ignores synchronized updates shows those two rows flicker until
the last slice is in. It used to show the whole conversation run past.

### Nothing leaves the screen meanwhile

The conversation goes on while rows are owed: the recalled message is sent
again, a strip grows, a reply commits. All of that scrolls rows off the top of
the screen, and they would land in the scrollback ahead of the older ones still
to come. So while anything is owed, a frame that needs room **deletes** the rows
it moves off instead of scrolling them, and the viewport owes them too
(`Backlog::keep`), under the rest.

Where a deleted row goes depends on the terminal and on the row:

| The rows leave by | and are kept by |
| --- | --- |
| a linefeed at the bottom of margins that start at the screen's first row | every terminal but Zellij |
| a linefeed at the bottom of margins that start lower | tmux |
| delete-line (`ESC[nM`) on the first row | GNOME Terminal (VTE), xterm, Alacritty, WezTerm |
| delete-line on any other row | none of them |

The last is the only one that will do. `InlineViewport::shift_rows` deletes from
under the screen's first row, which stands still, and the frame writes that row
again as what stands there now (`InlineViewport::keep_page`). For the same
reason the moves of `term::moves` are not made while rows are owed where they
would begin at the first row: that frame rewrites its region, as one does after
an overlay.

### The pace

The slices are timed, so that a key is never far behind one
(`tui::refill::Pace`). They run ahead of the loop's other sources but after a key
and a due frame, and none goes out under an overlay, which has the terminal's
other screen.

- **A terminal on this machine** takes 64 KB every 4 ms. It holds the writer up
  for as long as it is behind, so a slice that takes longer than 8 ms to write
  halves the next one.
- **Over ssh** the writer is not held up: about a megabyte fits between here and
  the terminal, and a key's echo waits behind all of it. How much there is the
  server's kernel knows, so each slice waits until there is little
  (`term::ssh::SshLine`, below). It is 16 KB every 8 ms at most.
- **Over ssh, and the kernel doesn't say**, a slice is 16 KB every 32 ms, half a
  megabyte a second, which a line of four megabits carries as fast as it comes.

Over ssh none goes out within half a second of a key, so while somebody types
there are none, and a slow line gets to drain what it was sent.

#### What the kernel says of an ssh line

On Linux every TCP connection has a row in `/proc/net/tcp` (`tcp6`), which
anybody may read. `SSH_CONNECTION` names both ends of the one the session runs
over. Its row has the bytes that were written and not acknowledged yet, how many
segments TCP lets on their way at once, and how long it waits for an
acknowledgement before it sends again, which is what one takes as a rule and a
fixed bit more. The line is full, and a slice waits, when

- more is waiting than TCP lets on its way: the line is slower than what it was
  given; or
- an acknowledgement takes a tenth of a second longer than it did at its
  quickest, and more than 16 KB are waiting. That is a line with a long queue on
  the way, as DSL and mobile networks have. Nothing gets lost there, so TCP lets
  ever more on, and all of it waits in the queue: with two seconds' worth of room
  in it, keys took up to 2.1 s before this was looked at, and take 0.27.

It is looked at again 8 ms later, then 16, and so on up to 128. A line that is
full for a whole second is carrying something else as well, a copy over the same
connection, say, and gets a slice all the same.

The longest conversation, over such lines:

| the line carries | the scrollback is whole | the slowest key took |
| --- | ---: | ---: |
| 0.5 MB a second | 5.1 s | 0.20 s |
| …with two seconds' worth of queue | 5.2 s | 0.27 s |
| 1 MB a second | 2.5 s | 0.12 s |
| …with a round trip of 0.2 s | 3.8 s | 0.46 s |
| 4 MB a second | 1.9 s | 0.07 s |

Two megabytes a second is the most there is, though many lines carry more. A
connection can end at a host in between (`ssh -J`), which takes a megabyte in as
a server does, and of the line behind it the kernel here knows nothing.

A tmux on the server passes next to nothing of a slice on, so its line is never
full, and the longest conversation is through in 1.8 s.

The row can't be had everywhere: on macOS there is no such table; a tmux attached
over another connection since still has the variables of the first; the near end
of a tunnel, and Tailscale's own ssh, are not the line itself; and on a server
with more than some four hundred connections the row may be past what is read of
the table. `SSH_CLIENT` or `SSH_TTY` say that it is ssh all the same
(`term::ssh::over_ssh`). A shell that `sudo -i` or `su -` opened has none of the
three. There an ssh server among the processes this one comes from says it, on
Linux (`term::ssh::under_sshd`). All of this is asked with the first rows there
are to write, so a session that never owes any runs none of it.

What says nothing at all is a container entered over ssh (`docker exec`) and a
terminal in a browser. They get the pace of this machine's, take their megabyte
in as well, and a key pressed in the second or two after a long rewind waits for
it.

Scrolled up to while it is being filled, a scrollback has its oldest rows and
not yet the ones just above the screen. That lasts as long as the refill does, a
few seconds over ssh for the longest conversation and a third of one on this
machine.

Some 30% fewer bytes leave for each row than used to
(`docs/performance/input-latency.md` *12. Three quarters of a rebuild was
colours*), so a refill over ssh is over that much sooner.

### What ends it early

- **Another rebuild** (another rewind, a resize, a theme) drops what is left of
  this one: its rows are among the new one's, or gone. Each rebuild is a round,
  and the worker skips a job of an earlier one and the loop drops its answer.
- **The history rewritten under the items still to be rendered** can't be
  caught up with, so the screen is rebuilt again (`Session::refill_overtaken`,
  over `App::history_standing_since`).
- **A picture drawn over the cells** (sixel, iTerm2) that arrives meanwhile
  would be cut by the rows passing under it, so that is a whole rebuild too. A
  session's first one can come with the screen's own rows, which are rendered
  after the ones above were left for later: in a conversation being resumed, say.
  Those are owed all the same, and the next frame rebuilds the screen with all of
  them. They were not at first, and the scrollback began two screens from its end.
- **Quitting** renders what the worker has not and writes everything left
  before the terminal is given back (`Session::settle_refill`,
  `InlineViewport::restore`). Where one of the two above stands in the way, the
  rebuild it asks for is made then. The shell gets the whole conversation, as
  ever. A `/cd` or `/worktree` switch drops it, since it lands on a rebuild.

### Where a rebuild is still written whole

`InlineViewport::can_refill_scrollback` says so: in Zellij, which keeps nothing
that scrolls off inside margins (and wherever `ALTER_ZERO_SCROLL_MARGINS=0` says
the same), once a picture drawn over the cells has been on the screen, and on a
screen of two rows. Its rows are all rendered on the loop and go out in one
frame, as before.

## Two more waits in the same gesture

- **The Ctrl+O transcript was rendered again from nothing.** Each rewind threw
  its cache away, so stepping back a second time opened the preview on a
  transcript that had to be highlighted from its first item. The cache now keeps
  the rows of the items that still stand
  (`docs/rendering/tool-view-performance.md`).
- **The code was reset before the screen was.** With checkpoints on, the snapshot
  and the restore are half a dozen git runs, up to a fifth of a second in a large
  tree on a small VPS. They run on a thread now, behind the screen, and what reads
  the files next waits for them (`docs/sessions/checkpoint.md` *The reset runs
  behind the screen*).

## What was considered and left

- **Erasing only what was dropped.** The dropped rows still on the screen can be
  erased, the ones in the scrollback can't, and there is no asking a terminal
  which are where. A rebuild is the one way that ends right in every case.
- **A lower cap on the rows over ssh**, as codex has per terminal. It trades the
  conversation for speed, and a tenth of it would still have been a second.
- **Finishing the refill when the user scrolls up.** The terminal scrolls its
  own scrollback and says nothing about it.
- **Asking the terminal how far it has read**, with a cursor query behind each
  slice, to pace by its answers. They come in through the one reader of stdin
  (AGENTS.md invariant 1), and crossterm's stream keeps them to itself: it hands
  on keys, pastes, resizes and focus changes, and an answer is none of those. It
  is what would tell of the lines that say nothing, above.
- **One pace for every ssh line.** At half a megabyte a second the longest
  conversation took 4.5 s however quick the line was, and at two a slow one had a
  key waiting for seconds.
- **Asking the kernel over netlink**, as `ss` does. It gives the round trip
  itself and finds the connection without a table to read through, but it is one
  more kind of socket to bring in, and the first question loads a kernel module.
- **Keeping the inline rows of the whole conversation**, so a rebuild renders
  nothing. It is the transcript cache's memory a second time
  (`docs/performance/memory.md`), to save work the worker does unnoticed. The
  replies, which are most of it, that cache has already.

## What guards it

- `term::backlog::tests` run the viewport into a terminal emulator that keeps
  what tmux keeps and counts deletes on the first row.
  `a_rebuild_screen_first_ends_as_a_whole_one_does` drives 200 random turns
  through two of them, one rebuilt whole and one screen first with the rows
  above handed over at any moment, slices of any size in between and rebuilds
  overtaking each other: the screen, the cursor and the tracked region are equal
  after every frame, and the scrollback only ever grows towards the same rows.
  Its siblings hold the first frame to a screenful, the slices to their size and
  to one pair of margins, and the ways out (a resize, a whole rebuild, leaving
  the app, a terminal that can't or can't any more) to theirs.
- `ui::tests::scrollback` — the screen's rows and the jobs' are the whole
  rebuild's, whatever the screen or the cap cuts through; the loop renders no
  more than it was asked for; the jobs stop at the cap, carry the theme and the
  link display, and keep to the history the rebuild saw; a reply the transcript
  has is not rendered again, and one made for another look is not taken.
- `ui::tests::transcript` — a rewind keeps the rows of the items that stand, and
  hands them to its own rebuild.
- `term::ssh::tests` — what makes a line full, on rows captured from an ssh
  session and on a connection of its own that nobody reads from; the address as
  the kernel writes it; a row that isn't there or is cut short; the processes a
  shell behind `sudo` comes from. `tui::refill::tests` — the pace.
- `scripts/smoke.sh` Phase 223 — in a real tmux: the rewind's frame holds the
  screen alone, and the scrollback comes out whole and in order, also with a
  message sent, another rewind made or the app quit before the rows are in, and
  where a picture that is drawn over the cells turns up among them. Phase 224: git
  holds up neither the screen nor a key.
- `examples/latency_probe.rs --scenario rewind` — the numbers above. It is not a
  gate: a latency in milliseconds measures the machine it runs on.
