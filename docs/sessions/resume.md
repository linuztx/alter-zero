# /resume — pick up a saved session (rollout files + session picker)

A port of openai/codex's `/resume`: every conversation is recorded to a
JSONL "rollout" file as it happens, and the `/resume` slash command opens a
full-screen picker of those saved sessions — a row each, its age then its
name: the conversation's thread title, or its first user message when it
has none (two lines under Ctrl+O, the name over its age, directory and
branch), type-to-search — whose Enter loads the chosen
conversation back into the
app (repainted inline, exactly as a resize repaints it) and appends the turns
that follow to the *same* file. Codex sources: the `codex-rs/rollout` crate
(`recorder.rs`, `list.rs`, `policy.rs` — the file format, the lazy-create
recorder, the date-dir walk + head-scan listing), `tui/src/resume_picker.rs`
(the alt-screen picker), `tui/src/session_resume.rs` and
`tui/src/app/session_lifecycle.rs` (the swap-the-live-session flow), and the
`SlashCommand::Resume` entry in `tui/src/slash_command.rs`.

## What codex does (findings)

Recording (the `rollout` crate):

- Sessions live under `~/.codex/sessions/YYYY/MM/DD/` (local date of session
  start), one file per session:
  `rollout-YYYY-MM-DDThh-mm-ss-{uuid}.jsonl` (`recorder.rs::
  precompute_log_file_info`; `-` for `:` in the time so the name is
  filesystem-safe).
- Every line is `{"timestamp": <UTC write time>, "type": <kind>, "payload":
  {…}}`. The **first** line of a file is always `type: "session_meta"`
  (`payload`: the thread `id`, session-start `timestamp`, `cwd`, `originator`,
  `cli_version`, model/provider fields…); the rest are the conversation's
  items in file order — identity lives in the meta line + filename, not in
  per-line ids.
- **Only completed items persist, never streaming deltas** (`policy.rs`:
  user/agent messages, tool calls + outputs persist; `*Delta`, begin-events,
  and UI-only noise are dropped).
- File creation is **deferred**: the path is precomputed but nothing touches
  disk until the first recordable item, so empty sessions leave no file
  (`recorder_tests.rs::recorder_materializes_on_flush_with_pending_items`).
  Resuming opens the existing file in append mode — one file accumulates the
  whole thread across resumes.
- Reading back skips unparseable lines (forward compatibility) and errors on
  a file with no records.

Listing (`list.rs`):

- Walk `sessions/` newest-first (year/month/day dirs sorted descending
  numerically, filenames by embedded timestamp descending), with a hard scan
  cap. Default sort in the picker is **Updated** — file mtime, newest first.
- Per file a **head scan** (up to 10 lines, extended to ~210 while hunting for
  a user message) extracts the meta line and the **first user message**, which
  doubles as the picker preview. A session is eligible **only if both are
  found** — sessions the user never typed into don't list.

The picker (`resume_picker.rs`) — an alternate-screen overlay:

- Layout: a title (`Resume a previous session`), a search line (`Type to
  search` placeholder), the session rows, and a footer — a `─` separator with
  a right-aligned `{selected+1} / {total}` progress label over dim key-hint
  rows. Dense rows are one line each:
  `❯ {relative-age padded to 12}{preview}` — the marker on the selected row,
  the age dim, the preview truncated with a `...`.
- Ages are single-unit relative times — `now`, `{N}s ago`, `{N}m ago`,
  `{N}h ago`, `{N}d ago` (`format_relative_time`) — computed against a
  reference **frozen when the picker opens**, so the list doesn't tick.
- Keys: ↑/↓ move (wrapping at the ends), PageUp/PageDown jump by a viewport
  (clamped), Home/End jump
  to the ends, Enter resumes the selection, and **any plain printable char is
  search input** (a case-insensitive filter, `matches_query` below;
  selection resets to the top match), Backspace pops the query. **Esc
  clears the query first**; only an Esc on an empty query cancels. From a
  running session, cancel (and Ctrl+C) simply closes the picker — the live
  conversation is untouched.
- Empty states in the list area: `No sessions yet` / `No results for your
  search`.

The flow (`slash_dispatch.rs`, `session_lifecycle.rs`):

- `/resume` is `SlashCommand::Resume`, description "resume a saved chat".
  It is **rejected while a real agent turn is running** (an error cell;
  `slash_command_blocked_by_active_task`) — the picker never has to race a
  streaming turn.
- On selection the backend loads the rollout and **only on success** does the
  UI swap to the resumed conversation; a failure surfaces as an error cell and
  the current session continues unharmed. The resumed thread keeps appending
  to its existing file; the abandoned session's file stays resumable later.

## What we build

The same feature, sized to this codebase: a pure `session` module (the file
format + listing/parse logic + the picker's pure state), a small recorder at
the I/O boundary in `main.rs`, and a third `View` rendered with the Ctrl+O
overlay machinery.

### The session file (src/session.rs, pure)

- Files: `{root}/YYYY/MM/DD/rollout-YYYY-MM-DDThh-mm-ss-{id}.jsonl`, where
  `{root}` is the config home's `sessions/` — `~/.alter-zero/sessions` by
  default, and inside a moved `ALTER_ZERO_CONFIG_DIR`, so the state dir moves
  whole (it used to fall back to `$HOME` regardless, which is how the smoke
  suite's throwaway sessions reached the developer's own picker) — with
  `ALTER_ZERO_SESSIONS_DIR` overriding it outright (the
  `ALTER_ZERO_STARTUP_DELAY_MS` pattern — the smoke suite points it at a temp
  dir). `{id}` is nanos-since-epoch + pid in hex — unique enough without
  a uuid dependency, and never parsed back (we resume by *path*). The path
  derivation is the pure `session::rollout_rel_path(date, time, id)`; the
  clock/pid stay at the boundary. The id is chosen **before** the file
  exists — the first conversation's is the session's startup id (the temp
  tree's, `docs/tools/scratchpad.md`), and a `/clear` mints the next one — because
  a hook payload names the conversation from its first event, ahead of the
  deferred create (`docs/extensions/hooks.md`).
- Lines are codex's shape: `{"timestamp": <UTC millis Z>, "type": …,
  "payload": …}`. Line 1 is `session_meta`
  (`{id, timestamp, cwd, model, originator: "alter-zero", version}`, plus
  `forked_from`, the id of the conversation a fork copied, on a fork's file
  only: `docs/sessions/fork.md`, and `git`, the checkout the session began
  in, below); then one
  line per finished [`HistoryItem`] as it lands in `App::history`:
  - `"message"` → `{role: "user"|"assistant"|"system"|"local"|"error"|"shell",
    text, timestamp}` (the display stamp the item already carries). A user
    message submitted as an objective includes `"goal":true` to restore
    the `Goal set` cell. Older messages keep their original appearance. One
    sent while a turn was running includes `"queued":true`: it follows that
    turn's reply without answering it (`docs/input/queue.md`). Where it answers a
    message the agent sent from the middle of the turn, `"answering"` holds that
    and what the agent had said since, a line each
    (`docs/llm/persistent-mode.md` *Telling the user*).
    A `"local"` notice, such as a `/goal` summary or confirmation, appears in the
    transcript and stays out of the model context and the picker's message
    preview and excerpt.
  - `"tool"` → `{name, args, ok: bool, output, timestamp, shell, truncated}`
    (a running tool is never in `history`, so only finished statuses exist),
    plus how the call ran — `exit_code`, `duration_ms` and, on a failure,
    `error_kind` — each omitted when it has no value
    (`docs/sessions/rollout-records.md`),
  - `"summary"` → `{verb, secs, timestamp}` (`verb` maps back to its static
    on load — a `STATUS_VERBS` past tense, or a verb older builds recorded
    (`Finished`, `Wrapped up`, `Generated`, …) — falling back to `"Done"`:
    `TurnSummary.verb` is `&'static str`),
  - `"recap"` → `{summary, next_action, timestamp, secs}` — where the work
    stood when the user asked, or had been away a while, and how long it took
    to write (`docs/slash-commands/recap.md`). `next_action` is left out when
    there was none, and `secs` when it is not known. It names no conversation in
    the picker, and the model never reads it,
  - `"reasoning"` → `{text, timestamp, secs, tokens}` — one settled thinking
    phase, so a resumed session keeps its `Thought for …` cells *and* the
    chain-of-thought their Ctrl+O expansion shows (`docs/rendering/thinking-stream.md`);
    the counts are `serde(default)`ed, so a record without them loads with 0s.
  Streaming deltas and the live status line stay out of the file. A
  *settled* thinking phase is an ordinary history item and gets its line.
  The **sidecar** records share the file without adding history items.
  They include `"checkpoint"` (`docs/sessions/checkpoint.md`), `"model"` — the session's own
  model selection (`docs/sessions/session-model.md`: `llm::settings::ModelSelection`,
  the `config.json` entry's shape, written right after the meta line and
  again on every `/model` pick, Ctrl+T cycle and probe answer; the newest
  wins, `session::parse_model`), which is what a resume runs the rest of
  the conversation on — the `session_meta` line's `model` names only the
  model the file was created on and is never read back — and `"usage"`,
  one per model request with the provider's own counts, written where the
  request finished (`docs/sessions/rollout-records.md`: `session::usage_line`,
  placed among the items by `session::history_lines`, read back where it
  sat so a rewrite keeps it there) — and `"thread_title"`, the
  conversation's title on the composer's rule
  (`docs/screen/thread-title.md`: `session::thread_title_line`, written when
  the title changes, as the last line of whatever write carries it, and
  again before more than `session::TITLE_REACH` (32 KiB) would lie past it,
  so the listing finds it in the file's tail; the newest wins,
  `Rollout::title`, and `Rollout::title_reach` says how far from the end it
  starts). A `"goal"` holds the conversation's objective, status, counters,
  optional timestamps and optional budget (`docs/slash-commands/goal.md`). The last valid
  snapshot wins. A `"goal_cleared"` removes it. Old files start with no
  goal, and a malformed record leaves the previous state intact. A
  `"background_shell"` is a background shell that ended, for the ↓ manager's
  list (`docs/sessions/rollout-records.md`); a load keeps the newest 64. An
  `"mcp_task"` is a call an MCP server went on with, which a resume asks after
  again unless the file has its end (`docs/extensions/mcp-tasks.md`).
- The meta's `git` record is `{branch, repo}`, read from the checkout's own
  files when the recorder creates the file (`src/tui/git_info.rs`, never by
  running `git`): the nearest ancestor-or-self holding a `.git` entry, the
  branch its `HEAD` names (`ref: refs/heads/…`; omitted on a detached `HEAD`,
  and on a name git never allows a branch, `git check-ref-format`'s rules — a
  reftable repository's stub `refs/heads/.invalid`, whose component begins
  with a dot, or a hand-written `HEAD` holding a control character), and the
  repository — the path of the shared git directory, which a linked
  worktree's `.git` file and `commondir` lead back to, so every worktree of
  one repository records the same `repo`. Omitted outside a checkout, and on
  files from before it (`SessionGit`, both fields optional). It is read once,
  so a branch switched mid-conversation leaves the one the conversation began
  on; the `/resume` picker shows that branch and its `Repo` filter compares
  `repo`.
- Serialization is `serde`/`serde_json` on **module-local record types**
  (`SessionMeta`, a tagged line enum) mapped to/from the app types, so the
  on-disk format is decoupled from `app/` and the app types stay
  serde-free. Parsing skips malformed/unknown lines (forward compatibility).
  A load reads the file **once, a line at a time** (`session::parse_rollout`,
  over any `BufRead`): the meta, the items, the sidecars and whether
  the last line lost its newline, from one pass that holds the history it
  builds and one line of the file — never the whole file, and never a second
  copy of the history (`docs/performance/memory.md`); `None` for a file with no valid
  meta line, and an error where reading the file into a string failed (a
  line that isn't UTF-8 among them). `parse_session`, `parse_checkpoints`,
  `parse_model` and `parse_usage` are views of the same pass over a whole
  text.
- Listing helpers: `scan_head` (the listing's head scan, below),
  `preview_of` (the first non-blank `user` — or `shell`, see divergences —
  message's text, whitespace flattened, `! ` prefix for shell) and
  `relative_age(secs)` (codex's `now`/`Ns ago`/`Nm ago`/`Nh ago`/`Nd ago`
  buckets). `SessionSummary { path, updated_secs, created_secs, cwd,
  preview, title, id, branch, repo, archived }` is what the picker holds:
  both sort keys as scan-frozen seconds-ago values (the displayed age is
  `relative_age` of the active key's value), the meta line's recorded cwd
  for the `Cwd` filter, the conversation's thread title, its id and branch,
  the repository its `git` record names for the `Repo` filter, and whether
  it was put away in the `archived/` folder (the `Status` control's lists).
  `SessionSummary::name` is what the picker calls a session — its row, its
  transcript preview's session line, the notice of a move: the title, or
  the preview when it has none.
- The title's read: `newest_title(tail, mid_file)` gives the newest
  `thread_title` record in a rollout's tail, cleaned as a resumed title is
  (`thread_title::clean_title`) — `None` for a tail without one, or whose
  newest one cleans to nothing. It reads the lines newest first and parses
  only one naming `"thread_title"`, until one parses as the record, so the
  tool output around it is searched, never tokenized; it steps over a line
  that isn't UTF-8, and with `mid_file` over the fragment it starts in, as
  `recent_lines` does (`docs/screen/thread-title.md`).
- `rollout_day_dir(name)` is the `YYYY/MM/DD` folder a rollout of that name
  is filed in — the date in its stamp, the inverse of `rollout_rel_path`'s
  folders, checked by `rollout_file_id`'s shape — where restoring an
  archived session puts it back.
- The expanded row's read: `recent_lines(reader, mid_file, limit)` gives the
  newest `limit` non-blank lines of the user's and the assistant's messages,
  oldest first, each an `ExcerptLine { role, text, first }` — its whitespace
  runs flattened, and `first` where its message begins, so the row bullets it
  as the transcript does. A message the assistant sent from the middle of a turn
  (`docs/llm/persistent-mode.md` *Telling the user*) is one of its own, out of a
  `tool` record. It reads a line at a time keeping only the newest
  `limit` (a long message contributes only its own newest lines), steps over
  any other record without building it (`scan_head`'s peek) and over a line
  that isn't UTF-8; with `mid_file` the reader starts inside the file, so
  everything up to its first newline is a fragment, never a record.
  `relative_age_long(secs)` spells the age buckets out for the room the
  expanded row has: `just now`, `1 second ago`, `5 minutes ago`, `2 days ago`.

### Recording (main.rs, the I/O boundary)

A `SessionRecorder` owns the root dir, the active file path + meta, and a
`recorded` watermark (the scrollback `committed` pattern, applied to disk):

- `sync(&app.history)` runs once per event-loop iteration (and once after the
  loop exits): `history.len() > recorded` appends the new items —
  lazily creating the date dirs + file and writing the meta line first on the
  very first append, so empty sessions never touch disk (codex's deferred
  create) — and `history.len() < recorded` **rewrites** the file (meta +
  every item): the only truncation paths are the Esc-Esc backtrack rewind
  and `/clear`, and `/clear` resets the recorder to a fresh (deferred) session
  file first, codex's `/new`. History is append-or-truncate only, so the
  watermark compare is sound. Chunks never touch `history`, so streaming
  costs no I/O. Neither path builds its text as a string first: an append
  serializes its lines straight into the one buffer its single `write_all`
  sends, and a rewrite streams the file a line at a time through a 64 KiB
  buffer (`session::write_history_lines`) — it used to build the whole file in
  memory twice over, a string of the items copied into the string of the file
  (`docs/performance/memory.md`). The rewrite goes to a hidden file beside the rollout and
  is renamed over it once whole, so a kill or a crash part way through leaves
  the conversation as it was rather than cut off, and a `/resume` in another
  window never reads it half written.
- `sync_unasked` is the same write with the file's mtime put back after it,
  for the one record no use of the conversation brings about: a recap written
  while its user is away (`docs/slash-commands/recap.md`). The listing and
  `--continue` go by the mtime, and a conversation left open must not pass for
  the one worked in since.
- Recording failures are ignored (`let _ =`) — the TUI must not die because
  a disk filled; codex logs and carries on similarly.
- On resume, the recorder **adopts** the loaded file (path, its parsed meta,
  `recorded = items.len()`, its newest `model` record) and appends from there
  — same-file accumulation, codex's `Resume{path}` mode. The session's
  selection rides the recorder beside the meta (`set_model`, a
  `selection_written` watermark — the checkpoint pattern): a changed
  selection flushes at the next `sync` as a new `model` line, the file's
  first write carries it right after the meta, and a rewrite re-emits the
  current one (`docs/sessions/session-model.md`). The title rides it the
  same way, and the adopted file's newest one comes with how far from the
  end it starts (`Rollout::title_reach`), so the recorder writes it again
  before it leaves the listing's reach (`docs/screen/thread-title.md`).
  The recorder also adopts the file's goal. A change appends a snapshot
  or a clear even when the history length holds still. A rewrite keeps
  just the current goal. Loading never starts goal work on its own.
  A writable resume pauses an active goal and records the stop in the
  model context before a new prompt can run. An interactive resume can
  offer to continue the goal once this process owns the session. A
  startup prompt, a worktree switch and a headless run skip that offer.
- The scan for the picker also lives here: walk `{root}` year/month/day dirs
  descending collecting candidates (bounded by `RESUME_WALK_CAP`), sort by
  mtime descending (codex's Updated sort) **before** capping the expensive
  part — only the newest `RESUME_SCAN_CAP` files get their heads read
  (`RESUME_HEAD_LINES` lines under a generous `RESUME_HEAD_BYTES` ceiling, so
  a large pasted first message still yields its preview), keep files with a
  meta line + a preview, exclude the recorder's active file, and hand
  `Vec<SessionSummary>` (ages computed here, frozen at open) to the pure core.
  `session::scan_head` reads one line at a time under both bounds. A line
  cut at the ceiling is skipped and the first invalid UTF-8 line ends the
  scan. A peek at each line's `type` lets it build only the `session_meta`,
  `message_preview` and `message` records that can still answer. The scan
  stops once it has the meta and a preview, usually at line 3.
  It used to read the whole window — up to 210 lines or 2 MiB — and parse every
  record in it into history, tool outputs included, for each of up to 200
  files, to find one message.
- JSON escaping can increase a message's byte count sixfold. The writer
  places a short `message_preview` record ahead of each nonblank user input
  of 256 KiB or more, including a pasted `/goal` objective, so a large first
  prompt still lists under the same 2 MiB ceiling. Earlier notices may
  already have created the file. The first preview wins, with the title
  generator's 500-character limit and an ellipsis when cut. The picker
  can search that prefix. Loading reads the full message once, ignoring
  the preview just as older builds do. Rewrites regenerate previews from
  the remaining messages, so a refused prompt leaves none.
- Each listed session is named in the same pass, while the **Thread title**
  row is on (`Titles::Read`): its file's last `session::TITLE_REACH` bytes
  are read for its newest title, through the file the head scan opened and
  into one buffer the whole listing reuses (`tui::resume::title_in_tail`,
  through `session::newest_title`), where the recorder keeps it — starting a
  byte earlier, as the expanded row's read does, so a title line that
  starts right at the reach is kept. A file is still never read whole to
  list it. With the row off (`Titles::Skip`) no title is read, and the rows
  show first messages; `--continue`'s lookup and the worktree browser's
  listing read none either, the browser naming only each checkout's newest
  conversation (`read_title`, `docs/sessions/worktree.md`;
  `docs/screen/thread-title.md`).

### State + keys (app/resume.rs)

- `View::ResumePicker` — a third view. `ResumePicker { sessions, selected,
  query, cwd, repo, filter, status, sort, focus, density, expanded,
  excerpts, reading, now, error, preview }` state on `App` (`Some` while open); the
  rows derive on demand (`ResumePicker::matches()` — the sessions of the
  active status, then the `Cwd`/`Repo`/`All` filter,
  then the query, case-insensitive (`matches_query`): a substring of its
  title, of its preview — what was asked, which a titled row no longer
  shows — or of the branch it began on, the start of its id (what
  `--resume {id}` takes) once the query has four characters, or a
  substring of its cwd past the leading components every row left by the
  filter shares — then the active sort key's order), like the palette's
  `matching_commands`. The shared start is skipped because it would match
  every row: under `Cwd` all of a cwd is shared, so `alter` finds nothing
  in `/work/alter-zero`, and under `All` the home directory usually is. An
  id is matched by its start because ids are hex time stamps that share
  long runs of digits, so a short substring would find unrelated sessions.
  Each `SessionSummary` carries the id, branch and repository from its meta
  line beside the cwd, preview and title. The
  **Filter/Sort toolbar**: `ResumeFilter { Cwd (default), Repo, All }` —
  `Cwd` compares each session's recorded cwd to the picker's own (verbatim —
  both sides are the recorder's `Path::display` formatting); `Repo` lists
  every session of the repository the picker opened in, from any directory
  of any of its worktrees: one whose `git` record names that repository (the
  shared git directory, one path for all the worktrees), or — from before
  sessions recorded one — one whose cwd lies under the checkout's top
  (`Path::starts_with`, by components). `repo: Option<ResumeRepo { repo,
  root }>` is that checkout, which the boundary reads when the picker opens;
  outside one it is `None` and the Filter control offers only `Cwd` and
  `All`. `ResumeStatus { Active (default), Archived }` lists the sessions in
  the dated folders or the ones put away in the `archived/` folder
  (`SessionSummary::archived`), each under the same filter, search and sort.
  `ResumeSort { Updated (default), Created }` picks the key, and
  `ResumeControl { Filter (initial), Status, Sort }` is the focus ←/→ act
  on, Tab stepping it round in toolbar order and BackTab the other way; any
  toggle reseats the selection, the list restarting from its top.
  `ResumeDensity { Comfortable, Dense (default) }` is how much of each
  session the list shows — two lines or one, one until a directory chooses
  otherwise, as the list always was — and an
  `app::Look` like the mascot and the spinner style: the boundary seeds it
  from `resume.json` (`config::adopt_look`, the choice of the directory the
  run started in or the last made anywhere) when the picker opens, not at
  launch, and `Action::SaveResumeDensity` writes it back
  (`config::save_look`). Both key on `Session::started_in`, not the cwd
  the picker filters by, so a `/worktree` switch leaves the choice with the
  project, as a `/cd` within its repository does. A `/cd` anywhere else takes
  up the new directory's (`docs/config/per-directory-state.md`,
  `docs/sessions/worktree.md`, `docs/sessions/cd.md`).
- **The expanded row** (Ctrl+E toggles `expanded`): the highlighted session
  shows its details under its title, and its latest messages, which need the
  file. `resume_excerpt_request()` names the highlighted session's file when
  the row is expanded, nothing of it is in `excerpts` yet and no read is out,
  and marks it `reading`; the keys return it as
  `Action::LoadResumeExcerpt(path)` — Ctrl+E itself, and any key that moves
  the highlight — and the boundary asks after a paste. One read is out at a
  time, so holding ↓ over an expanded list starts no pile of reads: the
  session highlighted by the time the read out answers is asked for next.
  `set_resume_excerpt(path, excerpt)` keeps the answer for the read out —
  `ResumeExcerpt::Read(lines)` or `Unreadable` — in `excerpts` while the
  picker is open (a session read once shows at once when the highlight comes
  back), drops any other (a stray path, a picker closed since), and hands
  back the next read to start. `now`, the wall clock the boundary injects at
  open, dates the frozen ages.
- **Archiving** (Ctrl+A): under `Active` it returns
  `Action::ArchiveSession(path)` for the highlighted row, and under
  `Archived` `Action::UnarchiveSession { path, resume: false }`; Enter
  under `Archived` returns `UnarchiveSession { path, resume: true }` — put
  back, then resumed — where under `Active` it returns `ResumeSession`. An
  empty list returns nothing. The boundary moves the file and answers with
  `session_moved(from, to, archived)`: the session takes its new path and
  status, so it changes lists, its read excerpt is re-keyed to the new path,
  a read still out for the old path is let go (its answer then matches no
  `reading` and is dropped), the highlight keeps its row, clamped to the
  list — the next session moves up under it — and the read the expanded row
  needs next is handed back, and the search line says where it went —
  `Archived “{title}”` or `Restored “{title}”` — since the row has left the
  list it was in. Or it answers with `set_resume_picker_error(message)`, a
  failed notice. Either is `notice` (`ResumeNotice { text, failed }`),
  shown in the search line's place until the next key, which clears it
  before doing its own work.
- **The transcript preview** (Ctrl+T): the highlighted session's whole
  conversation, in the picker's own frame. Ctrl+T sets `preview:
  Some(ResumePreview { path, state: Loading, scroll, follow, moves })` and
  returns `Action::LoadResumeTranscript(path)`; an empty list returns
  nothing. The rendered rows stay at the boundary, which draws them: the app
  keeps only which session it is and the window over it, `follow` opening
  it on the end, where the conversation left off, for the draw's settle to
  pin. `set_resume_preview(path, state)` takes the boundary's answer —
  `ResumePreviewState::Ready`, or `Unreadable` — for the session previewed
  and says whether it did; an answer for anything else (a preview or a
  picker closed since) is dropped, and the boundary lets its rows go. While
  the preview is up its keys are its own (`on_key_resume_preview`): once
  its transcript is there, the transcript pager's scroll set and ←/→ entry
  steps (`pager_move`/`move_window`, shared with `app/views.rs`; a step
  waits for the draw, which knows where the entries start —
  `resolve_resume_preview_moves`, then `settle_resume_preview_scroll`);
  Enter resumes the session shown (`UnarchiveSession { resume: true }` for
  an archived one, as from its row); Esc, `q` or Ctrl+T go back to the
  list as it was, its search, highlight and expansion untouched. Typing,
  pastes and the row keys (Ctrl+O, Ctrl+E, Ctrl+A) rest; Ctrl+C still
  closes the picker.
- `COMMANDS` gains `resume` ("Resume a saved chat") →
  `CommandEffect::Resume`. Running it while a turn is active returns
  `Action::Toast(RESUME_BUSY_NOTICE)` — a transient toast above the box (codex
  rejects mid-task; it swaps the whole conversation, racing the stream), *not* a
  committed message (updated 2026-07-08; was `Action::ErrorNotice`, see
  `docs/screen/toast.md`). Idle it returns `Action::OpenResumePicker` — the *loop* scans
  the disk and calls `App::open_resume_picker(sessions)` (sets the view, resets
  the backtrack prime, like `toggle_tool_view`).
- `on_key_resume_picker`: ↑/↓ (and the composer's Ctrl+P/Ctrl+N) wrapping
  moves (`wrap_step`); PageUp/PageDown by a page, `ResumePicker::page`:
  the sessions the list shows at once, which the boundary measures at each
  draw (`ui::resume_page`, over the layout the picker draws with, its
  overflow rows taken), so a page skips none unseen — a 24-row screen holds
  twelve one-line sessions or four two-line ones once the list has
  scrolled, and the tool view's fixed ten (`RESUME_PAGE`, until the first
  draw) would pass six two-line sessions never shown; Home/End;
  **Tab/BackTab move the
  toolbar focus and ←/→ step the focused control's value** (Filter
  Cwd → Repo → All, wrapping, `Repo` skipped outside a checkout; Status
  Active↔Archived; Sort Updated↔Created — reseating the selection); plain chars
  append to `query` + reset `selected`; Backspace pops; Esc clears a
  non-empty query first — the session it had highlighted stays highlighted
  in the whole list, so clearing a search never loses the place — else
  closes (`Action::CloseResumePicker`); Enter
  returns `Action::ResumeSession(path)` for the selected filtered row
  (`None` on an empty list); Ctrl+C closes too (codex's from-a-session
  picker), overriding the global quit; Ctrl+O switches the density and
  returns `Action::SaveResumeDensity` (the global Ctrl+O lets it through
  here, since the transcript pager can never open over the picker — both
  views share the alt screen); Ctrl+E expands or folds the highlighted
  session, Ctrl+A archives or restores it, and Ctrl+T opens its transcript
  (above). Tab steps the
  toolbar focus Filter → Status → Sort and round, BackTab back, and ←/→ on
  `Status` switch `Active`↔`Archived`. A bracketed paste joins the query via
  `paste_into_resume_search` (codex's `normalize_pasted_search_query` —
  whitespace runs collapse to single spaces, a separating space before a
  non-empty append, whitespace-only pastes ignored). Under the transcript
  preview a paste goes nowhere.
- `App::load_session(items)` — the `/clear` reset shape (drain the queue into
  discarded images, drop streaming/tool/status state — defensive; a turn
  can't be active) but installing `items` as the new `history` and returning
  to `View::Conversation`. `input_history`, the composer draft, and
  attachments survive, like `/clear`.

### The loop (main.rs)

- `Action::OpenResumePicker` → scan the dated folders (`list_sessions`, the
  file being recorded left out), `app.open_resume_picker(sessions)`,
  seed the density, the checkout (`tui::resume::picker_repo` — `git_info`'s
  few small reads of the cwd's `.git`, the repository and the top formatted
  as the recorder writes them, so they compare as recorded) and the clock,
  `term.enter_overlay()`, paint at once (the Ctrl+O no-black-flash pattern).
- `Action::CloseResumePicker` → `term.exit_overlay()` + the ordinary
  overlay return (`overlay_return_repaint` — flush what queued, repaint the
  live region).
- `Action::LoadResumeExcerpt(path)` → a worker thread reads the rollout's
  last `RESUME_TAIL_BYTES` (1 MiB) through `session::recent_lines` for
  `RESUME_EXCERPT_LINES` (6) and answers on the loop's channel with
  `(round, path, excerpt)`. The read starts a byte before the window, so a
  window that begins right at a line keeps it, and is bounded to the
  length the file had when opened. `resume_round` is bumped at every picker
  open, so an answer meant for a closed picker is dropped; the current one
  goes to `App::set_resume_excerpt`, whose next read, if any, starts at
  once, and a frame is booked — the overlay repaints on it. A tail that
  holds no message text, one vast tool output, shows `No messages to show`
  rather than reading further back.
- `Action::LoadResumeTranscript(path)` → `Session::load_resume_transcript`
  holds a `PreviewPage { path, asked, page }` for the preview, whose wish
  (`PreviewPage::wanted`) is its session at the width last asked until it
  holds a transcript of that width (none for a file found unreadable). The
  previews share **one worker** (`settle_resume_transcript`, the read out
  in `Session::preview_read`): it reads the rollout (`read_rollout`), looks
  again for its pictures' files (`recheck_pictures`) and renders its
  transcript `ui::resume_preview_width` wide with a
  `ui::SessionTranscriptJob` — the theme and the link display taken on the
  loop's thread, as the Ctrl+O pager's jobs take them — answering
  `(round, path, width, render)` on a channel of its own. One worker, so a
  burst of Ctrl+T presses or a dragged resize holds one conversation's
  render at a time, where a worker each would hold one apiece; a wish made
  while it is out waits for its answer, and a read nobody wants any more —
  an older picker's, a session or width passed, a preview or picker closed
  — is stopped through its `CancelToken`, checked before the read and
  between the items it renders (`SessionTranscriptJob::render_until`), so
  its answer, `Stopped`, comes soon and the newest wish starts. A read that
  panics answers too, as unreadable (`catch_unwind`), and never strands
  the worker. `on_resume_preview` frees the worker, keeps a finished answer
  for the session and the width last asked (anything else is dropped, an
  older picker's by its round), tells `App::set_resume_preview` — `Ready`,
  or `Unreadable` for a file it could not read — books a frame, and settles
  again. The draw (`draw_resume_picker`) tells the app how many sessions a
  page is at the screen's height (`App::set_resume_page`), then follows the
  preview (`follow_resume_preview`): the rendered transcript is let go once
  the preview no longer shows its session — Esc went back to the list —
  and asked for again when the screen's width has changed under it, the
  old one showing until the new one comes (an unreadable file is not read
  again); then pending ←/→ steps land against the transcript's entry
  starts and the window settles against `ui::resume_preview_max_scroll`.
  Closing the picker or resuming drops the transcript too: it lives only
  as long as the preview, so a long conversation's rows are not kept once
  you go back.
- `Action::ListArchivedSessions` — the Status control's first turn to
  `Archived`, once a picker (`ResumePicker::archive_asked`), so an open
  that never shows the archive never reads it → scan the `archived/`
  folder (`list_archived`: the same mtime order, caps and head reads, each
  summary marked archived, the file being recorded left out) and hand it
  to `App::set_archived_sessions` with the listing's clock. Their ages move
  back to the open's scan (`ResumePicker::now`), which the other rows' ages
  and the expanded row's dates count from; one the picker already has —
  put away from it before the archive was listed — is not listed twice; and
  the expanded row's read, if the first archived session needs one,
  starts.
- `Action::ArchiveSession(path)` → `tui::resume::archive_session` moves the
  file into the sessions root's `archived/` folder (`RESUME_ARCHIVED_DIR`) —
  unless its name carries no session date (`session::rollout_day_dir`):
  restoring goes by that date, so such a file could not come back, and it
  stays where it is (`Can't archive: … isn't named like a session`) —
  and `Action::UnarchiveSession { path, resume }` →
  `tui::resume::restore_session` back into the dated folder its name gives
  (`session::rollout_day_dir`), then, with `resume`, on to the resume below
  from there. Both take the session's lock for the move
  (`docs/sessions/session-lock.md`): a conversation another alter-zero has
  open is refused — moved from under it, its recorder would go on writing
  where the file no longer is — as is a move onto a file already there, and
  of a relative link (`Can't archive: … is a relative link`): its target is
  read from the folder it sits in, so moved, it would lead elsewhere and the
  session would drop out of both lists. An absolute link moves like a file.
  The move is a rename, so the file keeps its mtime and sorts where it did;
  the lock's hidden sidecar stays where it was, as sidecars are never
  deleted.
  `archived` isn't numeric, so neither the listing's date walk nor the CLI
  id finder looks inside: `--continue` and `--resume {id}` don't find an
  archived session (`--resume` with its file's path still opens it). The
  answer goes to `App::session_moved` — whose next read, if any, starts —
  or, as `Can't archive: …` / `Can't restore: …`, to
  `App::set_resume_picker_error` — shown in the search line's place, or,
  under the preview, in its session line's; the key's own frame repaints
  the picker.
- `/archive` puts away the conversation being recorded, which the picker
  never lists (`docs/sessions/archive.md`): the recorder moves its own file,
  or the link in these folders it was opened through, into the same
  `archived/` folder under the lock it already holds
  (`tui::resume::archive_held_session`, the same name check and the same
  refusals of a file already there and of a relative link), and the next
  picker lists it under
  `Archived`, where Enter puts it back and resumes it.
- `Action::ResumeSession(path)` → open the file and read it in one pass
  (`session::parse_rollout`) at the boundary — `--resume` and `--continue`
  run the same read in `tui::startup`, before the terminal boots, and hand
  the bootstrap the parsed rollout rather than the file's text.
  Ok: `app.load_session(items)`, recorder adopts the file, **the
  session's model is restored** from the file's newest `model` record
  (`Session::restore_session_model` → `ModelSession::restore`, a `/model`
  switch minus the `config.json` write — the footer, the Ctrl+T seed and
  the gauge follow; an environment pin keeps the pinned model, a provider
  this machine has no key for keeps the current one under a red `Can't
  resume on …` toast; `docs/sessions/session-model.md`),
  `exit_overlay` + a **purge** `repaint_conversation` (like `/clear`) — the
  loaded session *replaces* the whole conversation, so the rebuild fills
  scrollback with its full history; a plain return would leave the previous
  chat above it and commit none of the resumed session's earlier turns. Err:
  close the picker with the normal return, then
  `commit_error_notice("Failed to load session: …")` — the current
  conversation continues unharmed (codex).
- `Action::Toast(text)` → `present_toast` (a transient info toast; the
  `Action::ErrorNotice` red-committed twin of `Action::Notice` it replaced was
  removed on 2026-07-08 — see `docs/screen/toast.md`). A failed session *load* still
  commits a red `commit_error_notice` (it's a real error worth keeping, not an
  ephemeral rejection).
- The Quit arm's overlay unwind generalizes from `view == ToolOutput` to
  `view != Conversation`; the draw branch gains a
  `View::ResumePicker => term.draw_overlay(ui::render_resume_picker)` arm.
  Scrollback commits were already gated on `view == Conversation`, so nothing
  can write the alt screen while the picker is up (invariant 4 holds — and no
  turn is running anyway).

### Rendering (ui/resume_view.rs)

`render_resume_picker` on the alternate screen, styling in `RESUME_*` consts:

```
  Resume a previous session                  ← the page title (bold gradient)
                                             ← gaps, while rows are spare
  Filter:  Cwd  Repo  All   Status:  Active  Archived   Sort:  Updated  Created
                                             ← the toolbar: each value a chip
  Type to search                             ← or `Search: {query}`, or a
                                               refusal in red

  › 5m ago      Fix wrap bug in ui           ← a line a session, its age
    2h ago      ! cargo test                   first, then its title — or
                                               its first message, without
                                               one; the selected one
                                               tinted across the list
  …                                          ← or an empty state
─────────────────────────────── 1 / 3 · 100% ─
  enter resume · esc start new · ctrl+a archive · tab focus · ←/→ change
  ↑/↓ browse · ctrl+o comfortable · ctrl+e expand · ctrl+t transcript
```

Ctrl+O's two-line rows, in place of those:

```
  › Fix wrap bug in ui                       ← the selected session: both
    5m ago      ⎇ main                         lines tinted across the list

    ! cargo test
    2h ago      ~/src/website          ⎇ feat/x
```

- **Geometry.** Top to bottom: the title (`page_title_line`, the pages'
  gradient title), the toolbar, the search line, the list, the `─` rule, two
  hint rows and a closing blank row, with a blank row under each of the
  first three. Five of those rows are fixed (`RESUME_CHROME_ROWS`): the
  title, toolbar and search line, the rule and a hint row. The other five
  are spare (`RESUME_SPARE_ROWS`), and the page spends a row on one only
  while the list keeps `RESUME_MIN_LIST_ROWS` (7: two two-line sessions,
  the blank between them and an overflow row at each end). A growing
  screen gets them in this order: the second hint row, the gap over the
  list, the closing blank, the gap over the search line, the gap under the
  title. So every row a screen gains goes to the list or to one spare row,
  and the list never shrinks on a taller screen; 17 rows has them all, a
  24-row screen a 14-row list, and a 12-row screen none — one hint row
  then, holding the most needed keys of both (the narrow-screen ranks
  decide). The list sits two columns in from each edge, so the selection
  tint reads as a card under the page's text rather than a band across the
  screen.
- **Toolbar.** Its own row: dim `Filter:`, `Status:` and `Sort:` labels,
  each value a ` {label} ` chip — `Repo` only inside a checkout — the
  focused control's chosen value the accent chip
  (`resume_focus_bg`/`_fg`, the ↓-focused footer segment's pair), the other
  controls' chosen values a quieter, bold chip on the user bubble's ground
  (`resume_choice_bg`/`_fg`), the values not chosen dim text. The controls
  are `RESUME_TOOLBAR_GAP` (two columns) apart, so all three, `Repo`
  included, fit 80 columns. Too wide, it keeps each control's chosen value
  (`Filter: Cwd   Status: Active   Sort: Updated`), then only the focused
  control's.
- **Search line.** The dim `Type to search`, or `Search: ` and the query in
  the accent — or, until the next key, what Ctrl+A did (`Archived
  “{title}”`, `Restored “{title}”`) in the success green, or why it could
  not, in the error colour, `…`-cut to the width.
- **Rows** (`ResumeDensity::Dense`, the default). One line a session — the
  marker (`› `, spaces when unselected), the **active sort key's** age
  padded to `RESUME_AGE_WIDTH` (12), the session's name
  (`SessionSummary::name`: its thread title, else its first message)
  `…`-cut — with no blank
  rows between them, so the ages read down one column, a timeline of a
  list sorted by them, and a screen holds about three times as many as in
  two-line rows. Where the listed sessions ran in more than one directory,
  and a row is at least `RESUME_DENSE_CWD_MIN_ROW` (60) columns wide, a dim
  directory column (home folded to `~` by `ui::display_cwd` against the
  home `PathDisplay::home` carries, cut at the front — `ellipsize_start`: a
  path's tail says the most) sits between the age and the title: as wide
  as the longest directory listed, at most a third of what the marker and
  the age leave, one width for the whole list so the titles line up
  (`dense_cwd_column`). A list from one directory — the usual Cwd view —
  keeps every column for the title. Titles are the reply ink, the age dim.
- **Two-line rows** (Ctrl+O, `ResumeDensity::Comfortable`): a blank row
  between sessions. The first line is the marker and the name, `…`-cut,
  with every column to itself. The second is the age, the directory — when
  the filter is `All` or the session ran elsewhere, as the repository's
  sessions from other directories do under `Repo`; under `Cwd` every row
  shares it — folded and front-cut the same way to a column of half what
  the age leaves (`RESUME_CWD_MIN_WIDTH`..`RESUME_CWD_MAX_WIDTH`) so the
  branches line up, and `⎇ {branch}` when the session recorded one (its
  meta line's `git` record, *The session file* above), dim. The window, the
  selection and the overflow rows work the same, three rows a session.
- **Selection.** Its line — both, in two-line rows — padded across the list
  on `resume_selected_bg()`, the marker and title in the accent, the title
  bold, the age lifted from dim to `model_id_color`.
- **Expanded** (Ctrl+E). The highlighted session adds its details under its
  one line — in two-line rows, trades its second line for them — down a dim
  gutter that closes on the last line; the marker turns to `⌄ ` and only
  its first line stays tinted:

  ```
  ⌄ 5m ago      fix the wrap bug in ui.rs
    │ Session:    18ef01a3975ed58c-2599
    │ Created:    2 hours ago · 2026-12-07 8:00 AM
    │ Updated:    5 minutes ago · 2026-12-07 9:55 AM
    │ Directory:  ~/alter-zero
    │ Branch:     main
    │
    │ ❯ the wrap breaks on wide glyphs
    │ ● It measures display columns now.
    └   Every stream test passes.
  ```

  Dim labels in a `RESUME_DETAIL_LABEL_WIDTH` column, plain values `…`-cut
  (the directory front-cut, like the row's). The times are the long age
  (`relative_age_long`) and the local date — `now` less the frozen age, read
  through the injected local offset (`App::local_offset`, the `/usage`
  page's) — and a branchless session says `not recorded`. Under a blank
  gutter line, where the conversation left off: the newest message lines
  that fit, the user's plain behind `❯ ` and the assistant's dim behind
  `● ` where each message begins, as the transcript bullets them; while they
  are read, `Reading the latest messages…`, then `No messages to show` for
  a tail with none, or `Couldn't read this session's file` in the error
  colour. An expanded session taller than the list gives up its oldest
  message lines first, down to the newest; on a list too short for its
  details, the blank and that line, it shows the first details that fit,
  the last closing the gutter, rather than running into the overflow row
  under it. The window centers it like any row, with its height.
- **Window.** The selection stays **centered** (`centered_window_rows` over
  one-row entries — or, in two-line rows, three-row ones: two lines and the
  blank under them, with a row of budget to spare since the last blank may
  fall off — derived from
  `selected` and the list's height, no stored scroll offset): on a long list
  the highlight rides the middle, so the sessions above *and* below it stay
  in view and every ↑/↓ scrolls the next one in, sliding to an edge only
  when the list runs out on that side. When not every session fits, a dim
  overflow row at each end counts what lies that way, its arrow in the
  marker's column, where the other pickers set theirs: the last row,
  `↓ N more below`, is kept, blank once nothing lies below, and
  `↑ N more above` takes the first row only while something lies above.
  So one blank row, the gap over the list, always parts the search line
  from what comes first: the first session at the top, the `↑` row once
  the list has scrolled.
- **Rule.** ` {n} / {total} · {pct}% `: the selection's place, and how far
  down the window is (100% whenever every row is in it, the transcript
  pager's measure); ` {n}/{total} · {pct}% ` then ` {pct}% ` on a narrow
  screen, so a dash stays at each end; bare over an empty list.
- **Hints.** Two rows, each key in the accent beside its dim label, joined
  by ` · `: what the keys do (`enter resume`, `esc …`, `ctrl+a archive` —
  or `ctrl+a restore` under `Archived`, and neither over an empty list —
  `tab focus`, `←/→ change`) over how to move and look (`↑/↓ browse`,
  `ctrl+o comfortable` or `ctrl+o dense` — the density it switches to; at
  80 columns the default's longer label leaves no room for the page key,
  the first to give way — `ctrl+e expand` or
  `ctrl+e collapse`, `ctrl+t transcript` while there is a row,
  `pgup/pgdn page`). The Esc
  hint says what Esc will do — `clear search` while a query is typed,
  `start new` over a conversation that has not begun (a bare `--resume`
  boot, or `/resume` before anything was typed: `session::preview_of` finds
  nothing), `back` otherwise. A row too wide for the screen drops hints by
  rank, never Enter's or Esc's.
- **Transcript preview** (Ctrl+T). The list's frame, the list traded for
  the session's whole conversation:

  ```
    Resume a previous session

    › fix the wrap bug in ui.rs              ← the session, as its row showed it

    ❯ the wrap breaks on wide glyphs         ← its transcript, inset like the
                                               list, as the Ctrl+O pager has it
    ● It measures display columns now.
    …
  ─────────────────────────────────── 100% ─ ← where the window is
    enter resume · esc back
    ↑/↓ scroll · ←/→ entry · pgup/pgdn page · home/end jump
  ```

  The title, then the session's line — the marker and its title in the
  accent, bold — where the toolbar was (a refused restore's reason in its
  place, in the error colour, until the next key: Enter on an archived
  session's preview restores it first, and the search line that reason
  would take is not on screen), then the transcript, the rule and
  two hint rows over the closing blank (`RESUME_PREVIEW_CHROME_ROWS`, 6).
  Up to `RESUME_PREVIEW_MAX_GAPS` (2) blank rows go under the title and the
  session's line — the one over the transcript first — while the transcript
  keeps `RESUME_PREVIEW_MIN_BODY_ROWS` (6). The transcript is the
  Ctrl+O pager's walk of the session's items (tools expanded, the user's
  stamps; no banner and no live tail — it is a file, not this session),
  rendered at the list's inset (`ui::resume_preview_width`), the header of a
  cell the window opens inside pinned over its top as the pager pins it,
  and blank rows past its end. The rule carries ` {pct}% `
  (`tool_view_separator`), bare while there is nothing to place: while the
  conversation is read, `Reading the conversation…` stands in its place,
  then `No messages to show` for one with none, or `Couldn't read this
  session's file` in the error colour. The hints, `enter resume · esc back`
  over `↑/↓ scroll · ←/→ entry · pgup/pgdn page · home/end jump`, give way
  by rank like the list's.
- **Empty.** `No sessions yet` (nothing saved), `No sessions in this
  directory` (sessions saved elsewhere, none here, nothing typed — the `Cwd`
  filter hid them), `No sessions in this repository` (the same under
  `Repo`), `No results for your search`; under `Archived`, `No archived
  sessions`, `No archived sessions in this directory` and `No archived
  sessions in this repository`.

## Known divergences from codex

- **`!` shell sessions list too**: codex's eligibility wants a *user
  message*; our `Role::Shell` header is user input in every sense, so it
  counts (previewed as `! {command}`). A session that's only ever run shell
  commands is still worth resuming.
- **The active session is excluded from the list** instead of codex's
  select-time "Already viewing" guard — codex's picker is thread-based with
  ids/names; ours is file-based, and the file you're writing is noise in a
  list of things to *return* to.
- **No pagination**: the scan is
  capped and loaded whole at open — the archive at its first showing — (a
  local dir, not an app-server).
  Type-to-search and the Filter/Status/Sort toolbar re-derive from what was
  loaded.
- **The `Cwd` filter compares recorded cwd strings verbatim** (both sides are
  the recorder's `Path::display` formatting) — codex normalizes paths before
  comparing; a session recorded through a symlinked path won't match its
  canonical twin here.
- **`/resume <id>` inline args are out of scope** — but the CLI twins now
  exist (`docs/cli/cli.md`, 2026-07-31; the binary took no args before then):
  `--continue` reopens the newest session recorded in this cwd,
  `--resume {id}` one by id (the filename's `{id}` segment, now addressable
  via `session::rollout_file_id`), bare `--resume` boots into this picker,
  and quitting a session that recorded anything prints the
  `--resume {id}` hint.
- **No cwd prompt**: codex offers to chdir to the session's recorded cwd.
  Ours records `cwd` in the meta (forward-compatible) but resumes in place —
  the dummy backend has no cwd-dependent behaviour to protect.
- **Timestamps inside items are display strings** (`hh:mm AM/PM`, possibly
  empty) — they round-trip verbatim; only the line/meta stamps are
  machine-readable UTC. Codex records RFC3339 everywhere.
- **A truncation rewrite normalizes the file.** A backtrack rewind after a
  resume rewrites the file from the *parsed* history, so lines a future build
  wrote and this build skipped (the forward-compat reader) are dropped by
  that rewrite. Codex's files are append-only (rollbacks are recorded as
  events); our rewrite-on-truncate keeps the file a mirror of `App::history`
  instead. (A resumed file whose last line lost its newline — a torn write —
  is repaired on the first append rather than glued onto.)
- **Concurrent instances**: two alter-zero processes never share a new file
  (the id embeds the pid). Resuming the *same* saved session from two
  instances no longer interleaves appends: the process that holds a
  conversation holds a lock on it, and a second one shows it read-only under
  the open-elsewhere notice (`docs/sessions/session-lock.md`). That is
  codex's writer lock, without its state db.

## Testing

- `session`: meta/item lines round-trip through `parse_session` (multiline +
  quote + unicode text, every role, ok/failed/truncated tools, summary verb
  restored to its `STATUS_VERBS` past tense, a retired verb's past tense or
  legacy static — unknown verb falls back to `Done`);
  malformed and unknown lines are skipped; a file without a meta line (or
  empty) parses to `None`; `preview_of` finds the first non-blank user/shell
  message (flattening whitespace, `! ` for shell, whitespace-only messages
  skipped) and `None` without one;
  `relative_age` buckets (`now`, `59s ago`, `1m`, `59m`, `1h`, `23h`, `1d`)
  and `relative_age_long`'s spelled-out ones;
  `recent_lines` keeps the newest message lines oldest first (blank lines,
  tools, errors, notices and the meta left out, whitespace flattened; a message
  sent by a tool kept, and no other call that names it), marks
  where each message begins, steps over the fragment a mid-file read starts
  in and over a line that isn't UTF-8;
  `rollout_rel_path` zero-pads and swaps `:` for `-`, and `rollout_day_dir`
  gives back its folder from the name (none for a name without the
  stamp). `parse_rollout` reads
  what the four whole-text readers it replaced (kept verbatim as the oracle)
  read, on every fixture shape and on mixed files, whole or a byte at a time,
  and fails where `read_to_string` failed; `scan_head` finds the meta and
  preview the old whole-head read and parse found (also kept as the oracle)
  under every ceiling worth cutting at and every line limit, a meta after the
  message, blank and non-user messages, bad bytes, records it must parse
  whole to know, and mixed files — and a reader that fails the test if read
  past the third line shows it stops there. The one pass measures the newest
  title's reach as a pass of its own does, and `newest_title`, handed a
  whole fixture or mixed file, names it as a resume does; over a tail it
  finds the newest title past the records after it, steps over the
  fragment a mid-file read starts in, takes only a title record (not a
  message quoting one, a malformed record, bad bytes or a torn tail) and
  cleans it; a session is named by its title, else its first message.
- `app`: the `/resume` palette entry runs to `OpenResumePicker` idle and a
  `Toast(RESUME_BUSY_NOTICE)` mid-turn (2026-07-08; was `ErrorNotice`);
  `open_resume_picker` enters the view (and resets a
  primed backtrack) with the defaults (filter `Cwd`, sort `Updated`,
  focus `Filter`); picker keys — ↑/↓ and Ctrl+P/Ctrl+N wrap,
  PageUp/PageDown/Home/End, type-to-filter narrows and reseats the
  selection, the search finding a session by its title, its preview, its branch, the
  start of its id (four characters or more) or the part of its cwd the
  listed rows don't all share, Backspace pops, a paste joins the query
  flattened, Esc clears-then-closes (keeping the session it had highlighted), Ctrl+C
  closes, Enter yields `ResumeSession` with the
  selected (filtered) path and `None` on an empty list, Ctrl+O switches the
  density (never opening the transcript) and asks for it to be saved, and
  the density reads back by name from `resume.json`'s shape; Ctrl+E expands
  and asks for the highlighted session's latest messages, one read at a
  time — moving while one is out asks for nothing, its answer is kept and
  the session highlighted by then is asked for next, a session read once is
  never asked for again, a search or paste that moves the highlight asks for
  the new one — and an answer for a session not being read, or for a picker
  closed since, is dropped; the `Cwd` filter
  hides other directories until → toggles `All`; inside a checkout →
  steps Cwd → Repo → All and wraps, ← the other way, `Repo` listing the
  sessions that recorded the repository from any directory or worktree and
  older ones from under the checkout, but no other repository's; outside a
  checkout the control skips `Repo`; Tab moves the toolbar
  focus round its three controls and BackTab back, and ←/→ toggle the
  focused control (`Created` re-orders by the start stamp, `Archived` lists
  only the archived sessions, asking for them the first time, once a
  picker; they join aged by the open's clock, one already moved there from
  the picker listed once, and an expanded row asks for the first one's
  read); Ctrl+A asks to archive the highlighted
  session, or under `Archived` to restore it, Enter there to restore and
  resume it, and an empty list asks for nothing; a moved session changes
  lists under its new path, the highlight keeping its row, takes its read
  excerpt along, lets a read still out for it go and hands back the next
  read, and says where it went, by its title when it has one, until the
  next key; a refusal shows until the
  next key; Ctrl+T opens the highlighted
  session's transcript preview and asks for it (an empty list asks for
  nothing), the preview takes only the answer for its own session, scrolls
  like the transcript pager once its transcript is there — a step waiting
  for the draw, each press landing in turn — Esc, `q` and Ctrl+T go back to
  the list as it was, Ctrl+C closes the picker, Enter resumes the session
  shown (an archived one restored first), and typing, pastes and the row
  keys rest under it;
  `load_session` installs history, returns to the conversation view, and
  clears queued/streaming leftovers into discarded images.
- `ui`: `render_resume_picker` — the title, toolbar, search and list rows
  with their gaps; on a short screen the gaps, the closing blank and the
  second hint row given up for the list (one hint row holding both rows'
  most needed keys), the list never shorter on a taller screen; the search
  placeholder vs `Search:` echo, the toolbar's chips (the focused control's
  accent chip, the other's quieter one, following the toggles and the
  focus) and its compact and focused-only forms, the one-line rows of the
  default (age then title, the active sort key's age), the two-line rows
  (title over the active sort key's age and the branch; the directory under
  `All`, folded to `~` and front-cut in its column with the branch
  surviving), a titled session listed under its title in either density
  and an untitled one under its first message, the selection's tint under
  both lines within the list's
  margins, its accent bold title and lifted age, a cut title's `…`, the
  three empty states, the
  rule's ` n / total · pct% ` and its narrow forms, the centered window with
  its `↑ … more above` / `↓ … more below` rows (in the marker's column, the
  one above only once the list has scrolled, under the one blank row that
  parts the list from the search line), and the hint rows — keys in
  the accent, the Esc hint following the query and the conversation, the
  least-needed hints dropped on a narrow screen, the density hint naming
  the other view; the one-line rows — a session a line, age then title, the
  selection still tinted across the list — their directory column where the
  list spans several directories (a third of the row at most, none on a
  narrow row or a one-directory list), and their window, a session a row;
  the expanded row — its details dated by the scan's clock, its latest
  messages bulleted where each begins, only its title tinted, the reading,
  empty and unreadable states, `not recorded` for a missing branch, its
  oldest message lines given up to fit a short list, its gutter closed on
  what fits in either view, a one-line row expanding under its line — and
  the `ctrl+e` hint following it; the `Repo` chip
  inside a checkout, chosen and compact, and the empty repository's
  placeholder; the `Status` chips, chosen and compact and focused alone, a
  refusal in red and what Ctrl+A did in green in the search line's place,
  the archived list and its
  three empty states, and the `ctrl+a` hint following the status and
  leaving an empty list; the transcript preview — the session's title over
  its whole conversation (its thread title, when it has one), inset in the list's frame, a long output's
  command pinned over a window deep in it, the window stopping at the end,
  the rule's percentage, the reading, unreadable and empty states, its gaps
  given up on a short screen, its hints narrowing, where a session
  transcript's entries start, a render stopped by its token giving up
  its transcript, and a refused restore's reason in its session line, red,
  until the next key — and the `ctrl+t` hint, only over a list with rows. `wrap`: `ellipsize_start` keeps a tail by columns.
- `tui::resume`: a listed session carries its meta line's id, branch and
  repository, and is named by the newest title in its file's tail once
  named; the title is read only within `TITLE_REACH` of a file's end — a
  line starting right at the reach kept, one a byte further back not — and
  a file it can't open names nothing; the picker reads the checkout it
  opened in — its repository
  as sessions record it and its top — and none outside one; the
  expanded row's read takes only a rollout's tail — a fragment it starts in
  dropped, a line it starts right at kept — and calls a file it can't open
  unreadable; the dated folders and the `archived/` folder list apart, the
  file being recorded left out; archiving moves a session into
  `archived/` and restoring moves it back to the folder its name dates it
  to, its text unchanged; neither moves a session whose lock another
  holder has, nor onto a file already there, nor a relative link, while an
  absolute one goes and comes back like a file; a file named unlike a
  session has no folder to go back to, so it is not put away either; and
  the preview's read renders a
  session's whole conversation at the width asked, or none for a file it
  can't read, and stops for a token cancelled; a preview wants its session
  at the width last asked until it holds that width's transcript, and not
  once its file proved unreadable; the worker's read stays wanted only for
  the open picker's round and that wish.
- `scripts/smoke.sh` Phase 31 (the I/O boundary): with
  `ALTER_ZERO_SESSIONS_DIR` pointed at a temp dir — a turn writes a rollout
  file (meta + user + assistant lines); a second launch's `/resume` picker
  lists it (preview visible), Enter repaints the old conversation inline, a
  follow-up turn **appends to the same file** (no second file), and the
  relaunch after *that* shows both turns; `/clear` then starts a fresh file.
  The phase runs in a checkout of its own (a `.git` whose `HEAD` names
  `main`), so the rollout records the branch and repository, and the picker
  offers `Repo`: two rollouts written by hand — one from the checkout's
  `sub` directory with the repository and a branch, one older without a
  `git` record from its `old` directory — are hidden under `Cwd` and listed
  under `Repo`, each one-line row naming its directory. There Ctrl+O
  switches to two-line rows — the first naming its directory and branch
  under its title — and writes `"density": "comfortable"` to
  `resume.json`, and a second Ctrl+O switches back; back under `Cwd`,
  Ctrl+E expands the session — its id, its dated last change, the user's
  message and the reply's closing line read from the file's tail — and a
  second Ctrl+E folds it.
  Phase 187 archives in the picker: of two rollouts written by hand, Ctrl+A
  moves the highlighted one's file to `archived/`, the list keeps the other
  and the search line names the one that went; Tab and → list it under
  `Archived` — the folder read then, the moved one listed once beside a
  third put away before the picker opened — where Ctrl+A moves it back to
  its dated folder, the search
  line saying so; archived again, Enter there moves it back and resumes
  it, repainted inline; and a second instance's picker, while the first has
  that conversation open, refuses to archive it — the red line, the file in
  place — until the next key clears the line.
  Phase 188 previews in the picker: a rollout written by hand — two
  exchanges, the first answer one long line, the second forty list items —
  opens under Ctrl+T at its end (the last item, `100%`, the first question
  scrolled off) and Home brings its top (`0%`); the long answer wraps at 80
  columns and, widened to 120, is rendered again on one row; Esc, then
  Ctrl+T with a narrowing back to 80 at once — whether it lands while the
  first read is out or after — shows the 80-column render; Esc is the list
  again, and Ctrl+T, Enter resume the session, repainted inline.
  Phase 184 lists a conversation the running app titled under its title:
  `/resume` shows the name it had on the rule, not its first message, and
  the search still finds it by that message; relaunched with **Thread
  title** off, the picker lists it by its first message.
  Phase 185 pages the picker: of thirty rollouts written by hand, an
  80×24 screen's list shows twelve once it has scrolled, so PgDn
  highlights the 13th, then the 25th (a fixed page of ten would reach the
  11th and the 21st), PgUp the 13th again, and under Ctrl+O, whose
  two-line rows show four, PgDn the 17th.
  Phase 118 drives the model side of a resume — a conversation comes back
  on the model its file records, not the directory's current entry
  (`docs/sessions/session-model.md`).
