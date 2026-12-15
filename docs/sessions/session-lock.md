# One conversation, one writer — the session lock and the open-elsewhere notice

A conversation is recorded to one rollout file (`docs/sessions/resume.md`), and
only one process may write it. Before this, nothing said so: a second
alter-zero could `--continue` the conversation a first one was still running,
and the two appended to the same file unguarded. One process's rewrite (a
backtrack, a blocked prompt's rollback) dropped the lines the other had
appended, and the other then kept appending by path to a file that no longer
matched its watermark. Both resumes also restored the conversation's final
checkpoint into the same working tree (`docs/sessions/checkpoint.md`), under
whatever the first one's agent was editing. `--continue` made it the likely
case rather than a rare one: it reopens the newest conversation recorded in the
directory, and a conversation running in another terminal is the one with the
freshest file.

**The lock limits writers, not keyboards.** On Linux and macOS, `/agents`
can join the interactive process holding the lock over a private same-user
Unix socket. The ordinary chat opens in place. Both terminals edit the same
composer and unfinished answers; the original process alone runs the agent,
resolves prompts and records the chat. A join neither loads a second copy
nor takes the lock. ← on an empty composer, `/agents` or Ctrl+G returns to
the joining terminal's selection. Ctrl+G needs no answer from the writer.
Losing the connection, including when the writer exits, returns there too,
without trying to become the writer.
`/clear` on either keyboard withdraws the socket name before releasing the
old lock. Established screens stay connected; new joins use the next file
once it exists and the writer holds its lock. A fork or in-place resume
(including a read-only one) withdraws the old offer before dropping its
lock too, but ends those connections rather than carrying them across.

A locked path is not proof that binding its socket succeeded. If a prior
listener still has the name, retry publication with increasing delays while
the writer still holds the file, keeping any established screens. A failed
accept also backs off without dropping the listener. Neither a healthy
listener nor a withdrawn offer polls. A failed bind schedules a frame and
rechecks ownership at recorder sync; an accept failure waits in the socket
job. Both start at 100 ms and double to a ceiling of 2 s. Pending handshakes,
status subscriptions and interactive screens each have their own limit of
32 per writer: a full set of passive task lists cannot consume the
interactive slots.

Only if the writer can't be joined in the first place does `/agents` follow
the saved file read-only over the list (`docs/agents/agent-center.md`). It
keeps the local session intact. A reader never retries the lock or the join
automatically, even on writer exit.

**An explicit resume never joins.** On contention, `/resume`, `--resume`
and `--continue` show the saved chat read-only with this notice in place of
the composer (a headless run refuses it instead):

```
────────────────────────────────────────────────────────────────────────────────
  🔒  This conversation is open in another app                      r to retry
      Close it there and press R to continue here.

  r retry · f fork · n new chat · esc other chats · q quit
────────────────────────────────────────────────────────────────────────────────
```

A port of codex's `ReadOnlyThread::ExternalWriter` view (`codex-rs/tui/src/
chatwidget/read_only.rs`, `rendering.rs`), backed by its
`codex_rollout::WriterLockCoordinator` (`codex-rs/rollout/src/writer_lock.rs`).

## The lock (src/tui/session_lock.rs)

An exclusive OS lock (`std::fs::File::try_lock`: `flock` on Unix, `LockFileEx`
on Windows) on an empty, hidden file beside the rollout:

```text
~/.alter-zero/sessions/2026/12/06/rollout-2026-12-06T10-00-00-18a9f2c3-1a2b.jsonl
~/.alter-zero/sessions/2026/12/06/.rollout-2026-12-06T10-00-00-18a9f2c3-1a2b.jsonl.lock
```

`session_lock::acquire(rollout)` answers one of three ways: `Ok(Some(lock))`,
this process holds the conversation until the `SessionLock` is dropped;
`Err(OpenElsewhere)`, another process holds it; `Ok(None)`, no lock can be
taken here (a directory that cannot hold the lock file, a filesystem without
locks), and the conversation goes on unguarded, as before the lock existed. A
missing lock doesn't block an ordinary open. The exception is **r** in the
`/agents` saved-file follower: this file was known to be held. Continuing it
here requires a lock **before** re-reading it. An inaccessible lock is not
proof the writer let go. Only the actual lock holder can offer a live join.

Why this shape — the alternatives, and what each would have cost:

- **A lock file beside the rollout (chosen).** The OS releases the lock when
  the file closes, so a crash, a `kill -9` or a closed terminal never strands it
  (the TUI has no SIGHUP handler, so a closed terminal ends the process without
  any cleanup running). No PID to check, no lease to renew, no new dependency,
  and the same code on every platform. It is the pattern the keystore
  (`src/llm/keystore.rs`) and the MCP token store (`src/llm/mcp/files.rs`)
  already use.
- **A lock on the rollout itself.** Broken by the rewrite: a backtrack writes
  the new file beside the rollout and renames it over (`docs/sessions/resume.md`),
  and the lock stays on the old, unlinked file. Windows locks are also
  mandatory, so a locked rollout would fail every other process's picker scan.
- **A PID file.** Needs a liveness check that PID reuse fools, a different
  check on Windows, and an `O_EXCL` create to be atomic; stale on every crash.
- **Codex's per-thread lock directory** (`$CODEX_HOME/thread-writer-locks/{id}.lock`).
  Codex keys its locks by thread id because its rollout path changes (archive,
  compression, revert), and it deletes them on release, which needs a second,
  shared coordination lock: deleting a lock file races a process that has just
  opened it, and both end up holding locks on different files. A rollout path
  here changes only when the `/resume` picker archives or restores the
  session, and that move holds the lock at the old path and is refused while
  anyone else holds it, so no holder ever sees its file move — or when
  `/archive` puts away the conversation this process holds, which moves its
  own file under the lock it already holds and never writes it again. So the
  lock sits beside the path, keyed by it, and is **never deleted**. The empty
  file stays beside the rollout it guards, and where a moved rollout was.
  Keying by path also works when two processes resolve their sessions
  directories differently, since `--resume` takes any path.

Details that matter:

- `rollout_file` follows a symlink at the end of the path to the file it
  leads to: a relative target from the link's directory, a link to a link to
  the end. `lock_path` puts the lock beside that file, so every path to a
  rollout finds the same lock, and `SessionRecorder::adopt` records that file
  rather than the link. A rewrite renames a new file over the path it writes:
  over a link it would put a file no lock guards in the link's place, a file a
  second process could take while this one still writes, and leave the
  conversation's own file behind. Directories on the way are not resolved, as
  they need not be: the lock and the rename reach the same file through any
  spelling. The path keeps the spelling the `/resume` listing compares the
  active file by, which full resolution would break wherever the sessions root
  sits under a symlinked directory (macOS's `/var` and `/tmp`). A path that is
  no link, a new conversation's included, is kept as given.
- The name starts with a dot and is never `rollout-*`, so neither the `/resume`
  listing nor `--resume {id}` takes it for a session.
- `Drop` calls `unlock()` before the file closes: a concurrent fork can
  duplicate the descriptor until exec, and closing this copy alone would leave
  the lock held until the child closed its (the keystore's `StoreLock` rule).
- The lock is never waited on. A second process finds out at once and says so.

## Who holds it, and when it is let go

The recorder (`src/tui/recorder.rs`) holds the lock with the file it writes,
and the `/resume` picker holds it while it moves a file:

| Moment | What happens |
| --- | --- |
| A new conversation's first record | `create_session` takes the lock **before** writing the file, so no picker can take the file between its creation and its first message. A fresh id can't be held elsewhere; if it somehow is, the file is not written, rather than truncating another process's file |
| `--continue`, `--resume {id}` | `startup::resolve_session` takes it before reading the file (cooked mode, like every other check there), and the lock rides `LoadedSession` into `apply_startup`'s `recorder.adopt` |
| A `/resume` pick, the startup picker's pick | `Session::resume_session` takes it before reading the file, so what is read is what this process will extend |
| `/clear` | `start_new` lets the old conversation go |
| `/fork` | `fork` lets the original go once its last record and its own pictures are written, and takes the fork's lock as it creates the fork's file (`docs/sessions/fork.md`) |
| `/archive` | `SessionRecorder::archive` renames the file into the `archived/` folder under the lock the recorder already holds (`tui::resume::archive_held_session` — taking it again would be refused, as a second take from one process is), then lets the lock go and writes the file no more; `start_new` follows, as at a `/clear` (`docs/sessions/archive.md`) |
| A `/worktree` switch | The session's end lets the conversation go, as a quit does. A conversation the switch resumes is locked as it is read, before the switch (`startup::take_session`, the read a `--resume` launch makes), and the lock rides `LoadedSession` into the next session; a carried or new conversation is locked by its first record (`docs/sessions/worktree.md`) |
| A `/resume` of another conversation | The new lock is taken before the old one is dropped: `adopt` swaps them |
| A saved `/agents` row | Try the lock before loading. On contention join the writer directly. If the join fails before the first frame, follow saved updates read-only instead. The writer keeps the lock and recorder; the center never restores files |
| A `/resume` pick of a conversation held elsewhere | `open_read_only` lets the conversation this process had go, as a `/clear` does, and holds nothing while it shows the other |
| Ctrl+A in the `/resume` picker, or Enter on an archived session | `tui::resume::move_session` takes the lock at the file's path, renames the file into the `archived/` folder or back to its dated one, and lets the lock go: a conversation held elsewhere is refused and stays where it is (`docs/sessions/resume.md`) |
| Quitting | `shutdown` writes the last records, then `let_go` lets the conversation go, before the `SessionEnd` hooks (a 2 s budget), the MCP teardown and the herdr release, so an R pressed elsewhere meanwhile takes it. The file is not written again (the recorder treats it as shown), and the exit hint still names it |
| A crash, a `kill -9`, a closed terminal | The process ends and the OS releases the lock |

The lock is taken **before** the file is read, never after. Read first, and the
holder could append and exit in between: this process would adopt a stale read,
and its next rewrite would drop what the other wrote. It is held exactly while
this process may write the file.

The `/resume` listing leaves out the recorder's own file (`list_sessions`'s
`exclude`). Both pickers omit the paths and ids of the other chats **this
process runs** from their saved lists. Switching focus in `/agents` keeps a
busy chat's recorder and lock, and an idle one stays resident while another
terminal has it open. Returning to its live row never locks or re-reads it.
A status subscription alone doesn't keep it resident. A live chat in another
process still opens by path: only the lock tells us whether the file is free
(`docs/agents/agent-center.md`).

Subagents write into the lead's file and run as threads of the lead's process
(`docs/agents/agent-tool.md`), so the lock covers them. A nested `alter-zero -p -c`
that the model runs from a tool is another process, and is refused the
conversation its parent is running.

## The `/agents` fallback

If the lock holder can't speak the live protocol, follow complete records
in a separate read-only transcript. This is a preview, not a resume: no
new recorder or session hooks, no checkpoint restore and no live prompts.
↑/↓, Page Up/Down and Home scroll; End follows new records again. ←, Esc
or `q` returns to the same list. Neither arrow steps between entries.

- `r` tries to take the lock. If it's still held, keep the reader's place
  without a *Still open in another app* toast. If the lock can't be checked,
  stay read-only. Only a successful retry loads the file afresh for writing.
- `f` forks from a fresh read into a new chat with its own pictures and
  recording. `n` starts a new chat.

## The read-only view

An **explicit resume** of a held conversation replaces the composer with
an inline notice. The file is read the same way any resume reads it, the
transcript is painted the same way, and then:

- **Nothing is written.** The recorder is put in read-only mode
  (`SessionRecorder::open_read_only`): it drops its own conversation (and lock),
  remembers the path it shows, and `sync` writes nothing while it is set.
- **Nothing is restored.** The resume's checkpoint restore (it would rewrite the
  files under the other process's agent) and the model restore wait until this
  process owns the conversation.
- **Nothing is sent.** The notice owns the composer's seat and every key
  (`App::open_elsewhere`, routed right after the startup review). A `[PROMPT]`
  given with `--continue`/`--resume` is not sent: it waits in the composer,
  there when the composer comes back (`App::hold_in_composer`, codex's
  `restore_user_message_to_composer`). Background compaction does not start
  either (`App::can_compact_idle`): the conversation is the other process's to
  compact, and a summary would spend tokens on it.
- **Nothing starts.** A background shell or agent left over from the previous
  conversation can finish while the notice is up. It starts no follow-up turn
  (`Session::dispatch_after_turn` returns at once), and what it brought stays
  held until a turn ends in a conversation this process owns.
- **An outstanding plugin operation still answers.** If the notice replaces
  a chat whose plugin worker hasn't finished, switching back to another live
  chat retires the notice, not the result. The surviving chat handles that
  result without adopting the old page's job number. Nothing writes to the
  locked conversation.
- **The hooks wait.** Opening a conversation read-only ends the one it
  replaces for the hooks (`SessionEnd(resume)`, as a `/resume` does). The
  read-only one has not begun in this process, so nothing that leaves it
  fires a `SessionEnd` for it (`Session::end_shown_conversation`): not a pick,
  a retry that takes it, a fork, `n`, or a quit. Its `SessionStart(resume)`
  fires when a retry takes the lock, a fork's when the fork begins, `n`'s
  new conversation's `SessionStart(clear)` when it begins, and nothing
  begins while the notice stays (`docs/extensions/hooks.md`). `n` runs
  `/clear`'s Clear arm, which asks the recorder rather than
  `end_shown_conversation`: the App has closed the notice by then, but the
  recorder is read-only until its `start_new`, and during the loop it is
  read-only only while a conversation is shown (`let_go` runs at the quit).
- **herdr** shows the pane blocked on `This conversation is open in another app`
  (`docs/cli/herdr.md`).

The keys (`App::on_key_open_elsewhere`): codex's set, with `/resume` standing
in for its command center and `n` added, since the `/resume` picker has no way
to a new conversation as codex's command center does:

| Key | Does |
| --- | --- |
| `r` | `Action::RetrySession`: take the lock again. Taken, the conversation is resumed as a `/resume` pick resumes it, **re-read from disk** (the other process may have added turns since it was shown), with its checkpoint restore (unless another chat is busy), its model and its `SessionStart`; the composer returns with any draft in it. Still taken elsewhere, the transcript is re-read and repainted (it may have grown) under a `Still open in another app` toast |
| `f` | `Action::ForkSession`: continue in a copy. The file is re-read, the conversation reloaded on its own model, and the recorder starts a new conversation (`start_fork`) whose first `sync` writes the whole history to a new file under a new id, its meta naming the original (`forked_from`, `docs/sessions/fork.md`). The original keeps its owner. Each pasted picture its messages carry gets a file of the fork's own in this process's paste folder (`own_pictures`, `clipboard::own_image`): a hard link where the filesystem allows one, else a copy. Each conversation deletes the pictures its rewinds and edits let go of (`docs/input/image-paste.md`), so a path the two shared would let either delete the other's. The working tree is left as it is (it is the other process's), and a checkpoint at the fork point lets a backtrack in the fork come back to it. A `Forked into a new conversation` toast confirms it |
| `n` | `Action::Clear`: leave the conversation to its holder and start a new one here, as `/clear` does (`App::clear_conversation` closes the notice with the slate). The transcript goes with a purge rebuild, the composer comes back with any held draft or `[PROMPT]` in it, and the next turn records a file of its own. No `SessionEnd` for the conversation shown; `SessionStart(clear)` for the new one |
| ← | When another chat is live in this terminal, open `/agents` to return to it. Closing the center leaves this conversation read-only |
| Esc | `Action::OpenResumePicker`: the `/resume` picker, to pick another conversation. Dismissed, it returns to the notice |
| `q`, Ctrl+C | `Action::Quit`. No resume hint is printed: this process recorded nothing |
| Ctrl+O, Ctrl+D | The transcript and context views, as from the modals (`App::on_key_overlay_toggle`). They are a look: the transcript's Esc closes it rather than beginning the edit-previous rewind (`App::overlay_esc_backtracks`), which would cut the holder's conversation on screen, recall one of its messages over the held draft and delete the pictures of the messages after it, files the holder still sends |

A paste is swallowed (`Session::on_paste`), and so is every other key. Retry is
only ever a key press: no timer polls the lock, so a read-only session costs no
wakeups (`docs/performance/idle-cpu.md`), as codex's doesn't.

### Rendering (src/ui/open_elsewhere_view.rs)

A framed page in the composer's seat, like `/discord` (`docs/architecture/view-flow.md`).
It is built line by line, so the height the region reserves
(`open_elsewhere_height`) and the rows the paint draws (`render_open_elsewhere`)
never disagree. From the top:

- the rule;
- the `🔒` and the title in the page-title dress (`header::page_title_spans`,
  the bold gradient every page's title wears);
- `r to retry`, flush right on the title's row with the frame's two-column
  inset on the right as on the left, when the title takes one row and leaves
  two columns before it, and otherwise on a row of its own, hung under the
  title's text (codex's rule);
- the dim `Close it there and press R to continue here.`, hung under the
  title's text;
- a blank row;
- the hint row: keys in the accent, labels dim, joined by a dim ` · `, and
  broken between entries rather than inside one when it wraps;
- the closing rule.

The colours are the model page's (`model_selected_color` for the keys,
`model_meta_color` for the rest), so every theme already has them. The title
text and the toasts live in `src/app/open_elsewhere.rs`; the glyph, message,
retry and hints in `src/ui/theme.rs`.

The notice opens on the first frame of a `--continue`/`--resume` boot, so it
must never flow into scrollback (a flowed page purge-rebuilds the screen when
it closes, which at startup would wipe the terminal's own scrollback — the
startup review's rule, `docs/config/config-review.md`). It sheds rows instead,
one rung at a time: the blank row, then the hint row, then the message, then
the rules. On fewer rows than the title takes, the title is `…`-cut to one, so
every terminal at least a row tall gets a page that fits. The cursor is hidden
and seated after the last text row. A retry's toast shows above the notice, in
the streaming strip's rows.

## Headless runs

`alter-zero -p -c` and `-p --resume {id}` fail fast when the conversation is open
elsewhere: `This conversation is open in another app (session {id}). Close it
there and try again.` on stderr (or the `--output-format` error object), exit
1, before anything starts (`docs/cli/headless.md`). A script has no one to
press R, but one driving several conversations needs to know which one to wait
for. The refusal comes before a line of the file is read, so the id is the one
its name carries (`session::rollout_file_id`, the id `--resume` takes and the
holder's exit hint prints), found through a symlink as the lock is
(`startup::open_elsewhere_refusal`). A file whose name is not a rollout's is
refused without one.

## Known divergences and limits

- **Keyed by the file, not the conversation id.** A copy of a rollout made by
  hand is a file of its own and gets a lock of its own. A hard link to a rollout
  gets one too (`rollout_file` follows symlinks only).
- **A fork's pictures count twice toward the paste store's cap.** They are
  hard links, and the startup sweep sums each session folder's files by
  their size, so a picture in both folders is counted in each and the oldest
  folders may go a little sooner (`docs/input/image-paste.md`).
- **Network filesystems** lock as well as their `flock` does: Linux NFS emulates
  it with byte-range locks, which work across machines; a mount with
  `local_lock` keeps them on one machine.
- **No holder named.** The lock file is empty (Windows would refuse a second
  process even a read of it), so the notice can only say "another app".
- **Esc belongs to the view.** In a live chat it can interrupt the turn;
  use ← on an empty composer or `/agents` to return to your own list. In
  the saved-file fallback Esc goes back to that list. On the inline notice
  Esc opens `/resume`; picking the same conversation there retries.
- **Type-ahead goes to the notice.** Keys typed before the notice is painted
  (a prompt typed straight after `alter-zero -c`) reach the notice, not a
  composer. Letters are swallowed, and an `f`, `r`, `n` or `q` among them
  forks, retries, starts a new conversation or quits, as codex's card does
  with its keys. What is typed after a fork, a retry that takes it, or `n`
  reaches the composer that comes back. None of those can lose a
  conversation: this one is another process's, and quitting it leaves
  nothing behind.
- **A quit lets go when its records are written, not when its window
  closes.** An R pressed in the short gap before that says the conversation
  is still open. The process can still be cleaning up when the lock goes
  (hooks, MCP servers), but nothing it does then writes the file.

## Testing

- `tui::session_lock` (`cargo test --bin alter-zero session_lock::`): a second
  hold is refused until the first lets go (flock and `LockFileEx` keep two opens
  of one file apart even in one process, so one test plays both sessions); the
  lock file is hidden beside the rollout and never named `rollout-*`; a rewrite
  renamed over the rollout keeps it held; a new conversation is held before its
  file exists and the lock creates no rollout; two conversations are held apart;
  a symlink reaches the same lock; a link is followed from its own directory
  to the file at the end of a chain, and a path that is no link is kept as
  given; a directory with no room for the lock file goes on unguarded; a copy
  of the descriptor (a forked child's, until its exec) does not keep the lock
  past the drop.
- `tui::recorder`: a new conversation holds its file from its first record; a
  `/clear` lets it go; adopting a conversation holds it and lets the last one
  go; a conversation resumed through a symlink is rewritten in the file its
  lock guards, the link left a link and still held; a read-only conversation
  is never written; a fork writes the shown
  history to a new file and leaves the original alone; a quit lets its
  conversation go once its last record is written, writes nothing after, and
  keeps its id for the exit hint.
- `app` (`app::tests::open_elsewhere`): the notice owns every key; `r`, `f`,
  `n`, Esc, `q` and Ctrl+C map to their actions, and `n` clears to a new
  conversation that keeps the held draft; Ctrl+O and Ctrl+D get through,
  and the transcript's Esc, ← and Enter rewind nothing; typing never
  reaches the hidden draft; a held prompt waits in the composer; no
  background compaction starts while it is open.
- `ui` (`ui::tests::open_elsewhere_view`): the title, the retry flush right
  two columns in at every width where it fits beside the title, and on its own
  hung row where it does not; the hung message; the hint row and its breaks
  between keys; the title's dress and the accent keys; every page fits its
  terminal, hugs its rules and never flows (widths 20–100, heights 1–12); the
  shed order; a wrapped title cut to one row; the paint over a draft, with the
  cursor hidden after the hint; a retry's toast above the notice.
- `herdr`: the notice is what the pane waits on, below a permission prompt, a
  question and a review page.
- `tests/headless.rs`: `-p -c` and `-p --resume {id} --output-format json` on a
  conversation another process holds exit 1 with the refusal, which names its
  id, also through a symlink with a name of its own, and leave the file byte
  for byte as it was; once it is let go, `-p -c` continues it.
- `scripts/smoke.sh` Phase 180 (the boundary): two instances on one
  conversation. The second's `--continue` shows the notice over the repainted
  transcript; typing and a bracketed paste never reach the draft under it; `r`
  while the first runs keeps it; a headless `-p -c` is refused with exit 1,
  naming the conversation's id, and leaves the file alone. The first quits,
  and `r` takes the conversation, whose next turn appends to the same file. A
  third instance forks with `f` and records a file of its own. A fourth goes
  from the notice to the picker and back with Esc, and quits with `q`,
  printing no resume hint. A fifth leaves with `n`: the notice and the
  transcript go, the composer comes back, and its turn records a file that
  neither other file sees. A seventh forks a hand-written conversation with a
  pasted picture that a sixth holds: the fork's file names a picture in the
  seventh's own paste folder, which outlives the holder's file.
- `scripts/smoke.sh` Phase 133 (the hooks, through a stub provider): a holder
  resumes a conversation; a second instance opens it read-only and quits from
  the notice, firing nothing; a third leaves it with `n`, firing
  `SessionStart(clear)` under a new id and no `SessionEnd` for the
  conversation it showed.

Phases that run more than one instance give each a conversation of its own
(107e's six runs each resume their own copy), and a phase that relaunches on
the same conversation waits for the last instance to be gone (118's
`sm_quit`), never a fixed sleep: a relaunch that wins the race shows the notice
(`docs/testing/smoke.md`).
