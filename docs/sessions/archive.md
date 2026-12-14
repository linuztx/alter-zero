# /archive — put the conversation away and start a new one

`/archive` puts the conversation on screen away and starts a new one, as
`/clear` does. Its file moves to the sessions root's `archived/` folder, the
same place the `/resume` picker's Ctrl+A puts a conversation
(`docs/sessions/resume.md`), so it leaves the picker's list but is not lost:
`/resume` lists it under **Archived**, where Enter puts it back and resumes
it.

Before this, putting away the conversation you were in took three steps:
`/clear`, then `/resume`, then Ctrl+A on the conversation just left. The
picker never lists the conversation being recorded, so it could not be
archived from inside it.

## The command (src/app/commands.rs, pure)

`/archive` is `CommandEffect::Archive`, described as `Archive the
conversation and start a new one`. It lists **right before `/resume`**: the
command that puts a conversation away beside the one that brings it back.
`/agents` follows both, so `/a` and Enter still open the archive confirmation;
`/ag` opens the agent command center (`docs/agents/agent-center.md`). There,
press `a` then `y` to archive a **saved** chat with `/resume`'s locked move,
never a live chat. Even an **Inactive** row may have an older writer; the
lock check still applies.

The `/archive` arm in `App::run_selected_command` answers:

- `Action::Toast(ARCHIVE_EMPTY_NOTICE)` (`Nothing to archive`) when the user
  has said nothing yet. The rule is `session::preview_of`, the one `/resume`
  lists by and `/fork` refuses by: a conversation with no input of the
  user's never lists, so it could not be found in the archive either;
- otherwise `Action::OpenArchiveConfirm`, with the page below open
  (`App::open_archive_confirm`).

It works **mid-turn**, as `/clear` does: putting the conversation away stops
the turn. The page says so before anything happens.

## The page (src/app/archive.rs, src/ui/archive_view.rs)

```
────────────────────────────────────────────────────────────────────────
  Archive this conversation?

  Are you sure? This will archive the current conversation.

  ❯ 1. No, don't archive
    2. Yes, archive

  Return to the current conversation.

  ↑↓ navigate  enter select  esc close
────────────────────────────────────────────────────────────────────────
```

A confirmation, because the command takes the conversation off the screen.
It is the `/export` page's frame (`docs/slash-commands/export.md`): the title
in the pages' title dress, a dim blurb, the two answers as numbered rows with
the `❯` on the highlighted one, the highlighted row's description under the
list, and the hint, joined by exactly one blank row between rules.

- **The blurb is the warning**, derived on every frame from whether a turn
  runs, never stored: `Are you sure? This will archive the current
  conversation.` when idle, `This will stop the current turn and archive the
  conversation.` while one runs. A turn that ends while the page is open
  changes it on the next frame, since it says what Yes does now.
- **The rows are the answers** (`ArchiveChoice::ALL`): `No, don't archive`
  first, highlighted when the page opens, so Enter straight after `/archive`
  keeps the conversation; then `Yes, archive`.
- **The descriptions** say where each answer leads: `Return to the current
  conversation.` and `Archive it now and start a new one; /resume lists it
  under Archived.`

Keys: the page owns every key while open, the `/export` grammar. ↑/↓ move
the highlight and wrap, Home/End jump, `1`/`2` jump to a row and pick it,
Enter picks the highlighted row, Esc and Ctrl+C close the page as No does.
Anything else is swallowed, a paste included, so nothing reaches the draft
underneath. A pick closes the page: No returns `Action::CloseArchiveConfirm`,
Yes `Action::ArchiveConversation`. The App changes nothing else; the
conversation is wiped only once the boundary has moved its file.

No text is entered, so the hardware cursor is hidden while its seat tracks
the highlighted `❯` row (`ui::cursor_visible`, `menu_marker_seat`). The page
is still, so it signs its rows for the scrollback flow like `/export`, and
on a short terminal it flows its top into scrollback
(`docs/architecture/view-flow.md`). Like every picker it blanks the running
cell's `(ctrl+b to run in background)` hint while open, since it would
swallow the Ctrl+B.

## The loop (src/tui/actions.rs, src/tui/recorder.rs, src/tui/resume.rs)

`Session::archive_conversation` runs at the boundary on
`Action::ArchiveConversation`:

1. It **syncs** the recorder the way every sync goes (`Session::sync_rollout`),
   so the file holds every item recorded so far and the conversation's
   title, which a restore brings back (`docs/screen/thread-title.md`).
2. `SessionRecorder::archive` **moves the file** into `{root}/archived/`
   (`tui::resume::archive_held_session`). The recorder holds the
   conversation's lock, so the move is made under it rather than taking it
   again: another alter-zero cannot open the conversation mid-move, and a
   second lock from this process would be refused by the one it already
   holds. The move is a rename, so the file keeps its name and mtime, and
   the lock's hidden sidecar stays in the dated folder, as sidecars are never
   deleted (`docs/sessions/session-lock.md`). A conversation opened through
   a link in the sessions folders is listed as that link
   (`docs/sessions/resume.md`), so the link moves, as Ctrl+A moves it, and
   the file it leads to stays where it is; a link kept anywhere else is the
   user's own, and the file moves. Where the link sits is read from its
   folder resolved (`tui::resume::in_sessions_root`), so a `--resume` path
   that reaches it through another name for the folder still finds it. The
   recorder then names the file where it now is, so the `SessionEnd` below
   points at it.
3. On success, the App is wiped as `/clear` wipes it
   (`App::conversation_archived`), and `/clear`'s boundary routine runs:
   the running turn is cancelled and detached, background shells and
   subagents are killed, the permission and ask gates and the task list are
   cleared, `SessionEnd(clear)` fires for the archived conversation and
   `SessionStart(clear)` for the new one (the reasons `/clear` gives,
   `docs/extensions/hooks.md`), the recorder starts a new conversation with a
   fresh checkpoint, and the screen is purge-rebuilt with the banner. A
   `Conversation archived — restore it from /resume` toast confirms it.

Mid-turn, the turn is killed as `/clear` kills it: nothing more is recorded,
no partial reply and no interrupt notice. The archived file keeps what had
been recorded, as `/clear` leaves the old file.

### Refusals

The conversation goes on, nothing is wiped, and the reason is an error toast
when:

- the conversation is shown **read-only** (another alter-zero holds it):
  `Can't archive: this conversation is open in another app`. The
  open-elsewhere notice owns the composer while it is up, so this is a guard
  rather than a path a user can reach;
- **nothing was saved**, because recording is off (no sessions root) or the
  file could not be created: `Can't archive: this conversation was never
  saved`;
- the **move fails**: a file named unlike a session (`Can't archive: … isn't
  named like a session, so it couldn't be restored`, the picker's rule), a
  relative link (`Can't archive: … is a relative link`, which the move
  would break), a file of that name already in the archive, or a failed
  rename.

A conversation whose file is **already in the archive** (opened with
`--resume` and an archived file's path) has nothing to move: the archive
succeeds and the new conversation starts.

## Testing

- `src/app/tests/archive.rs`: the palette row, its place before `/resume`
  and `/a` selecting it ahead of `/agents`; the empty refusal; opening on No
  idle and mid-turn, closing the bands that share the composer; the keys
  (wrap, Home/End, digits, Enter, Esc, Ctrl+C, every other key swallowed,
  Ctrl+O included); No and Yes closing the page with their actions and
  leaving the conversation alone; the Ctrl+B hint blanked while the page is
  open; `conversation_archived` wiping as `/clear` does.
- `src/ui/tests/archive_view.rs`: the page's rows and title, the warning for
  each turn state, the description following the highlight, the selection's
  styling, no word cut at any width, one blank row between blocks with the
  frame hugging its content, the height, the flow on a short terminal, and
  the hidden cursor seated on the `❯`.
- `src/tui/resume.rs`: `archive_held_session` moves a file whose lock this
  process holds, refuses a file named unlike a session and one that would
  replace a file already archived, and treats a file already in the archive
  as archived.
- `src/tui/recorder.rs`: `SessionRecorder::archive` moves the conversation's
  file and names its new path (the hooks' `transcript_path` included),
  writes nothing more to it, refuses a read-only conversation or one never
  saved, and leaves a conversation whose move failed recording where it was;
  it moves the link a conversation was opened through in the sessions
  folders, however its path was spelled, never a relative one, and the file
  for a link kept elsewhere.
- Smoke phase `186-archive.sh`: `/archive` with nothing said is refused and
  records nothing; after a turn, No keeps the conversation and its file; Yes
  clears the screen and its scrollback, confirms with the toast, and leaves
  the file in `archived/`; the next turn records a new file; `/resume` lists
  the archived conversation under **Archived**. Mid-turn, the page warns that
  the turn will stop, and Yes kills it: no interrupt notice, nothing of it on
  the new screen, and the next turn runs alone.
