# A conversation open in another app — the session lock

Only one process may write a conversation. The process recording a session
holds an advisory lock on it, and a second process that tries to open the same
conversation — `--continue` or `--resume` in another terminal, or a `/resume`
pick — gets a read-only view of it instead of a second writer. The composer is
replaced by a notice that says why:

```
────────────────────────────────────────────────────────────────────────────────
  🔒  This conversation is open in another app                      r to retry
      Close it there and press R to continue here.

  r retry · f fork · esc new chat · q quit · ctrl+o transcript
────────────────────────────────────────────────────────────────────────────────
```

A port of openai/codex's external-writer view: `codex-rs/rollout/src/writer_lock.rs`
(the lock), `codex-rs/tui/src/chatwidget/read_only.rs` and `rendering.rs` (the
notice and its keys).

## Why

Before the lock, resuming one conversation in two terminals was a documented
limitation (`docs/sessions/resume.md` *Known divergences from codex*), and it
broke more than the transcript:

- **Interleaved appends.** Each process appends its own turns to the one file,
  so a later resume loads two conversations woven together.
- **Colliding rewrites.** A backtrack or a blocked prompt rewrites the whole
  file through a temp file with a *fixed* name beside it
  (`.{name}.rewrite`, `src/tui/recorder.rs`), so two processes rewriting at
  once write into the same temp file, and each rename drops what the other
  appended.
- **Overwritten files.** A resume restores the working tree to the
  conversation's final checkpoint (`docs/sessions/checkpoint.md`) — over the
  files the first process is still editing.
- **Writes nobody asked for.** An adopted file gets a `model` line at the next
  loop bottom, and every request's `usage` line after that, so even an idle
  second process writes to it.

## What codex does (findings)

- `WriterLockCoordinator` keeps one lock file per thread,
  `<codex_home>/thread-writer-locks/<thread_id>.lock`, and takes an exclusive
  OS advisory lock on it (`File::try_lock`: `flock` on Unix, `LockFileEx` on
  Windows). `WouldBlock` means another process is the writer. Nothing is
  written into the file — no pid, no heartbeat: the kernel drops the lock when
  the holder closes the file, exits, crashes or is killed, so there is no
  staleness to judge.
- The lock is taken when a thread is opened (new, forked or resumed) and held
  for as long as the thread is loaded, not per write.
- A `.coordination.lock` beside the per-thread files makes deleting one safe:
  every acquire opens and locks its thread's file under the coordination lock
  (shared), and a dropped guard deletes its file only if it can take the
  coordination lock exclusively at once — otherwise it just closes it. Files
  left by a crash are swept once per process. The file is closed before it is
  deleted, so cleanup works on Windows too.
- A conflict opens the thread **read-only**: a one-time snapshot of the
  transcript, never followed live, with the notice in place of the composer.
  The draft stays in the hidden composer, a prompt given on the command line
  becomes a draft instead of being sent, and nothing queued is sent.
- Keys: `r` retries the resume (a failed retry silently re-reads the snapshot
  and shows the notice again), `f` forks the conversation into a new thread
  without touching the source's lock, `Esc`/`←` open the command center,
  `q`/Ctrl+C quit, Ctrl+T opens the transcript.

## What we build

### The lock (`src/session_lock.rs`)

- **One lock file per conversation**: `{sessions root}/locks/{id}.lock`, where
  `{id}` is the conversation id — the rollout's meta `id`, the `--resume`
  handle, the same for every path that reaches the file (a relative path, a
  symlink, a copy passed by path). Only a plain id (`A–Z a–z 0–9 _ -`, at most
  128 bytes) is locked; anything else — a hand-edited meta line — is
  `Claim::Unavailable`, never a path outside `locks/`.
- **A file of its own**, not a lock on the rollout: the rollout does not exist
  before its first item (the deferred create) and is replaced by a rename on
  every rewrite, so a lock on it would not outlive one — the reason the
  keystore locks a file beside its store (`src/llm/keystore.rs`).
- **`claim(root, id)`** answers `Claim::Owned` with the guard, `Busy` when
  another process holds it, or `Unavailable` when no lock can be taken: no
  sessions root, a directory that cannot be made, a filesystem without locks,
  an id that is not plain, or a coordination wait that ran out. Unavailable
  **fails open**: the session records as it did before there was a lock. A
  lock is a guard against a second writer, never a reason to refuse the first.
- **The coordination file**, `locks/.coordination.lock`, is codex's, taken
  exclusively by a claim as well as by a cleanup — claims are rare, so letting
  them queue costs nothing and leaves one rule: *every open, lock and delete of
  a session's lock file happens while holding the coordination lock*. A claim
  waits for it at most `COORDINATION_WAIT` (250 ms, polled every 5 ms; codex
  waits 30 s, but a claim runs on the loop thread) — only a release or a sweep
  holds it, for microseconds, unless that process was stopped in the middle.
- **Why coordinate at all**: a holder that deletes its file on release races a
  claimer that opened the same file a moment before — the claimer then locks a
  file no longer in the directory, while a third process creates a new one and
  locks that, and two processes both believe they are the writer. Under the
  coordination lock nobody can be between opening a lock file and locking it.
- **Release** (the guard's `Drop`): take the coordination lock *without
  waiting*; with it, unlock, close and delete the file; without it (a claim is
  in flight), unlock and close and leave the file — the claimer may be about
  to lock it, and a later sweep removes it if not. Unlock comes before close
  because a concurrent fork can hold a copy of the descriptor until its exec,
  and closing ours alone would leave the lock held until the child closes its
  (`StoreLock`'s reason, `src/llm/keystore.rs`). Close comes before delete,
  for Windows.
- **The sweep**: a claim, holding the coordination lock, removes every lock
  file it can lock at once — files a crash or a kill left behind — and skips
  the held ones. On every claim rather than codex's once per process: claims
  are rare and the directory holds one file per running session.

**Who holds it**: the `SessionRecorder` (`src/tui/recorder.rs`), beside
`active`, for exactly as long as it writes that file.

| Moment | What happens |
| --- | --- |
| A new conversation's first item (the deferred create) | claims its id right before the file is written — before that no file exists for anyone to find |
| `--continue` / `--resume {id}` | claims in cooked mode, before the terminal boots (`tui::startup`) |
| a `/resume` pick | claims before any side effect: the SessionEnd hook, the checkpoint restore, the load |
| `r` in the notice | claims again |
| `/clear`, a resume of another conversation | the guard drops: released |
| quit | the recorder drops with the session: released |
| a crash or a kill | the kernel releases it; the file is swept by a later claim |

### The notice (`src/app/open_elsewhere.rs`, `src/ui/open_elsewhere_view.rs`)

`App::open_elsewhere` is `Some` while the conversation on screen is open in
another process. It replaces the composer the way every page does
(`docs/architecture/view-flow.md`): one builder whose line count is its height,
the frame hugging its content, no text entry — the cursor hidden but seated on
the 🔒.

- The title row is the 🔒, the title in the dress every page's title wears
  (`ui::header::page_title_spans`), and `r to retry`, the key in the accent
  colour, right-aligned two columns in from the edge — the left inset's
  mirror. It shares the title's row when the title fits on one with room for
  the key and two columns either side of it; otherwise it takes a row of its
  own at the title's column.
- The dim body line wraps under the title, at the title's column: six columns
  in, past the inset, the 🔒 and its gap.
- The hint row lists the keys — `r retry · f fork · esc new chat · q quit ·
  ctrl+o transcript`, `key label` pairs joined by ` · ` (the permission
  prompt's hint row) — and sheds pairs from the right rather than wrapping or
  cutting one. When not even `r retry` fits, the row and the blank above it
  go.
- A terminal too short for the whole page drops the hint row first
  (`first_page_that_fits`); shorter still, the page's top flows into
  scrollback like any page's.
- 🔒 is the app's first two-column chrome glyph: its width is `cols()`'s, and
  every paint path already skips its shadow cell (`term::visible_cells`).

The words are consts in `app::open_elsewhere` — `OPEN_ELSEWHERE_TITLE` and
`OPEN_ELSEWHERE_BODY` (codex's), and the two toasts below — and the glyph, the
keys and the gaps are `OPEN_ELSEWHERE_*` in `ui::theme`.

The transcript above it is a **snapshot**, read when the view opened and never
followed live (codex): `r` reads it again.

### Keys

| Key | What it does |
| --- | --- |
| `r`, `R` | Retry: claim the lock again. Got it — the ordinary resume, below, and the composer returns with the draft. Still held — the snapshot is read again and repainted, under a `Still open in another app` toast |
| `f`, `F` | Fork: continue here as a new conversation that starts as a copy of the snapshot, recorded to a file of its own under its own id and lock, under a `Continuing here as a new conversation` toast — the transcript on screen does not change, so the toast says what did. The other process's conversation is not touched |
| `Esc` | New chat: leave the conversation and start an empty one — `/clear`'s path |
| Ctrl+O, Ctrl+D | The transcript and context overlays over the snapshot, the page waiting behind them |
| `q`, `Q`, Ctrl+C | Quit |

Every other key is swallowed, and so is a paste: there is no field to take
them.

### What the read-only view never does

- **Record.** The recorder is locked out (`SessionRecorder::lock_out`, which
  keeps the held file's path and recorded model for a retry and a fork): its
  loop-bottom sync writes nothing until a fork or a successful retry.
- **Restore the checkpoint.** The working tree belongs to the other process.
- **Switch the model.** The footer keeps the session's model; a fork or a
  retry restores the conversation's own, as a resume does.
- **Send.** The draft stays in the hidden composer, and a `[PROMPT]` given with
  `--continue`/`--resume` becomes the draft instead of the first turn — both
  appear when the composer returns.
- **Fire hooks for the other conversation.** The view is backed by a fresh,
  empty conversation of this process's own (its *reserve*): at startup that is
  the launch's conversation, so `SessionStart(startup)` fires as for a fresh
  launch; from `/resume` the conversation left ends with `SessionEnd(resume)`
  and the reserve begins with `SessionStart(clear)`. A fork keeps the reserve,
  now holding the copy; a successful retry ends it and begins the reopened one
  — `/resume`'s `SessionEnd(resume)` / `SessionStart(resume)` pair; a new chat
  is `/clear`'s pair.

### The flows (`src/tui/`)

- **Startup** (`tui::startup`, `tui::bootstrap`): `load_rollout` parses the
  rollout and claims its id before the terminal boots. Owned — the guard
  rides `LoadedSession` into `apply_startup`, which adopts the file with it.
  Busy — `apply_startup` hands the snapshot to `Session::show_read_only`
  (`src/tui/open_elsewhere.rs`): the notice over the transcript, and no
  checkpoint restore, no model restore, no adopt. A `[PROMPT]` is set as the
  hidden draft instead of being sent (`submit_startup_prompt`). A headless
  run (`-p`) has nobody to show a notice to, so `prepare` stops there with
  exit 1: `This conversation is open in another app (session {id}). Close it
  there and try again.` — in the JSON shape when the output format asks for
  it (`docs/cli/headless.md`).
- **`/resume`** (`Session::resume_session`, `src/tui/resume.rs`): the pick is
  read, then claimed. Busy — the conversation left ends for the hooks, the
  recorder starts a reserve conversation (releasing the old file's lock),
  `show_read_only` loads the snapshot, and the picker closes over a purge
  rebuild. Owned (or Unavailable) — `take_over_rollout`, the half a retry
  shares.
- **Retry** (`Action::RetryOpenElsewhere` → `Session::retry_open_elsewhere`):
  the held file is read again and claimed. Owned — `take_over_rollout`, as a
  `/resume` pick: final-checkpoint restore, model restore, adopt with the
  guard, the purge rebuild, the composer back with the draft. Unavailable
  fails open the same way. Busy — the snapshot is reloaded and repainted
  under the `Still open in another app` toast. A file that can no longer be
  read keeps the view under an error toast.
- **Fork** (`Action::ForkOpenElsewhere` → `Session::fork_open_elsewhere`):
  `SessionRecorder::fork` lifts the lock-out with nothing recorded, so the
  next loop bottom creates the reserve's file — claiming its id — and writes
  the whole snapshot into it; the conversation's model comes back from the
  snapshot's `model` record. A checkpoint of the current tree is recorded at
  the fork point, so a backtrack inside the forked turns can put the files
  back to where the fork began, and one before it restores nothing.
- **New chat** (`Action::Clear` from the notice): `/clear`'s arm, whose
  `start_new` also lifts the lock-out.

## Known divergences from codex

- **No command center**: `Esc` starts a new chat, and `/resume` from there
  lists the conversations — the conversation left among them.
- **Ctrl+O is the transcript** (codex's Ctrl+T), and Ctrl+D the context.
- **A failed retry says so**: a toast, where codex silently re-reads; and a
  fork says what happened to the conversation on screen.
- **The hint row sheds pairs** from the right, ` · ` between them as in the
  permission prompt, where codex's wraps; and `r to retry` stands two columns
  in from the edge, where codex sets it flush.
- **One exclusive coordination lock**, taken by claims too, and a sweep on
  every claim (codex: shared for acquire, a sweep once per process); a 250 ms
  bound instead of 30 s.
- **The lock lives under the sessions root**, keyed by the conversation id —
  codex's thread id under its home.

## Known limits

- A filesystem without advisory locks makes every claim Unavailable, so it
  records unguarded, as before.
- Two processes with *different* sessions roots (`ALTER_ZERO_SESSIONS_DIR`)
  that open one file by path do not see each other's locks.
- A process stopped with Ctrl+Z keeps its lock until it resumes or exits
  (codex the same); the other terminal can fork meanwhile.
- The `/resume` picker does not mark the conversations open elsewhere; the
  notice says so once one is picked.

## Testing

- `session_lock` (`src/session_lock.rs`): a claim on a fresh root owns and
  makes the file; a second claim of the same id is Busy, another id is not; a
  drop releases and deletes the file; a release while a claim holds the
  coordination lock leaves the file but frees the lock; a cloned descriptor (a
  fork's copy) does not keep the lock past the drop; a stale file does not
  block and the sweep removes it while sparing held ones; ids that are not
  plain are Unavailable and create nothing; an unmakeable root is Unavailable;
  a coordination lock held past the wait is Unavailable. One process stands in
  for two: `flock` keeps apart two opens of a file even within one process.
- `app::tests::open_elsewhere`: the words, the keys and what each returns
  (`r` keeps the notice, `f` closes it over the same history and draft, `Esc`
  clears to a new chat), every other key and a paste swallowed, the draft
  kept, a load closing the notice, and the startup review keeping its keys
  ahead of it.
- `ui::tests::open_elsewhere_view`: the page at a wide and a narrow width, the
  retry hint moving under the title, the hint row shedding pairs, the frame
  hugging its content at every width, height equal to the line count, the
  hidden cursor seated on the 🔒.
- Smoke phase 180 (`scripts/smoke/phases/180-sessionlock.sh`): two instances
  on one conversation — the second, launched with `--continue '[PROMPT]'`,
  shows the notice over the transcript with no composer, nothing sent and
  nothing written; `r` while the first runs keeps it under its toast; the
  first's quit deletes its lock file, and `r` then takes over with the prompt
  as the draft, its turn appended to the same file; a third instance forks
  into a second file under its own id and lock, with the copy, the held file
  untouched; and a headless `--resume` of the held conversation exits 1 with
  the notice's words and writes nothing.
