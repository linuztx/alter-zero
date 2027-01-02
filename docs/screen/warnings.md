# Warnings: what isn't working

A server that wants a sign-in, a `hooks.json` with a typo, a model with no
key, a conversation that isn't being saved: each costs the user something they
set up, and none of them stops the session. A **warning** is how the app says
so. It is said once in the transcript, counted in the footer until it is
fixed, and listed on the `/warnings` page with what to do.

```
● 4 things need attention · /warnings
  ⎿  ✘ hooks.json doesn't parse, so your hooks are off
     ✘ postgres failed to start: `mcp-server-postgres` not found · /mcp
     ⚠ linear needs a sign-in · /mcp
     ⚠ Skill release isn't loaded: missing field `description`

──────────────────────────────────────────────────────────────────
❯
──────────────────────────────────────────────────────────────────
  ◆ gpt-5.5 high (chatgpt-codex) · ⚠ 4 warnings  ▰▱▱▱▱▱▱▱ 1k/300k (<1%)
  ▸ ~/Codes/shop ⎇ main                                        ⏵⏵ auto
```

## What was wrong before

About ten of the startup's checks each raised a toast, and a toast is one slot
for four seconds (`docs/screen/toast.md`): with several things broken the last
one won, cut to a row. Others said nothing anywhere. An MCP server that failed
or wanted a sign-in showed it only inside `/mcp`; a saved model whose key was
gone fell back to the offline demo; `config.json`, `settings.json` and
`permissions.json` were read as empty when they didn't parse, then written
over; a full disk dropped the conversation's file without a word; an
`AGENTS.md` past its budget lost its end.

A toast is right for what just happened. What is *still* wrong needs something
that stays.

## The list (`src/warnings/mod.rs`, pure)

`Warnings` holds what each **`Area`** of the session last said is wrong with
it. Nothing raises a warning by hand, and nothing dismisses one:

- **An area reports its whole state**, as often as it likes
  (`Warnings::set`), and that replaces what it said before. A warning goes
  when its cause does, by the report that no longer has it.
- **Each is said once.** The list remembers what the transcript has said
  (`say`, `said`). The same problem reported again, with the same title, tail
  and fix, is no news; one that went and came back is. So the tail leaves out
  what the reader did about it (`— using the built-in providers` at a launch,
  `— keeping the providers already loaded` from `/login`), which the detail
  has.
- **Order** is the broken (`✘`) first, then by area, as `Area` declares them:
  the conversation's file and the model ahead of a skill.

A `Warning` has a title, a tail the cell adds on the same row, a detail in
whole sentences, and a `Fix`: the command that fixes it, a path to copy, or
nothing the app can open.

## What it catches (`src/warnings/causes.rs`, pure)

| area | when | the row | fix |
| --- | --- | --- | --- |
| Recording | a write of the conversation's file failed | `✘ This conversation isn't being saved: no space left on device` | the folder's path |
| Model | the saved or pinned model can't answer: no key, signed out, no such provider, or ready and not chosen yet | `✘ glm-5 has no API key, so the offline demo answers` | `/login`, `/model` |
| Selection, Settings, Permissions | `config.json`, `settings.json`, `permissions.json` can't be read, or holds something its own reader refuses (`ConfigFile::problem`): one wrong value costs the whole file | `✘ settings.json doesn't parse, so your settings are at their defaults` | the file's path |
| Trust, Hooks, ProjectHooks, Secrets | the file doesn't parse or can't be read | `✘ hooks.json doesn't parse, so your hooks are off` | the file's path |
| Providers | a problem in `providers.toml` | `✘ providers.toml has a problem: …` | the file's path |
| McpFiles | a problem in an `mcp.json`, while MCP is on | `✘ mcp.json has a problem: …` | the file's path |
| Mcp | a server failed, wants a sign-in, lost it, or connected and couldn't list its tools | `✘ postgres failed to start: …`, `⚠ linear needs a sign-in` | `/mcp`, on that server |
| Plugins | an installed plugin can't be read | `⚠ Plugin lint@team isn't loaded: …` | `/plugins` |
| Skills, Agents | a `SKILL.md` or `agents/*.md` can't be used | `⚠ Skill release isn't loaded: …` | the file's path |
| Builtins | the app's own skills and agents couldn't be written at launch (`docs/extensions/builtin-updates.md`) | `⚠ The built-in skills and agents couldn't be updated: …` | the path |
| Instructions | the project's `AGENTS.md` files are past their budget | `⚠ AGENTS.md is over 32 KiB, so its end isn't read` | the file's path |
| Checkpoints | the project is too big to snapshot | `⚠ Checkpoints are off: …` | says what to do |

What raises none, on purpose: a server that is off, disabled or waiting for
the startup review (the user's own choice, or asked about already); one still
connecting, which keeps the warning it had, so a reconnect doesn't blink it
away; checkpoints in a directory they never run in, such as `/tmp` or the home
directory, which stay a toast (`docs/sessions/checkpoint.md`); a launch with
no model ever chosen; a `/logout` of the model in use, whose own toast says so.

A detail never promises more than happens. A file read once at startup says to
restart; one read again says when. Of the `mcp.json` files only the personal one
is read again, so theirs says to restart, which is right for both.

**A file put right that takes a restart is not done yet.** `config.json`,
`settings.json`, `permissions.json`, `hooks.json` and `trust.json` are read at a
launch alone, so once one can be read again its warning becomes `⚠ hooks.json is
fixed, but not in use yet` (`restart_warning`) rather than going while the hooks
are still off. It goes when the file does, or when the app itself writes over
the broken one (`config::writes_over`), which leaves nothing in it the session
doesn't run on.

**Two files of one name say which is which**: `mcp.json has a problem
(~/.alter-zero)` beside the project's (`told_apart`).

**No value of `secrets.json` is ever quoted.** The JSON reader's error about a
value of the wrong kind quotes the value, and this one goes to the scrollback and
to a headless run's stderr, so `parse_secrets_file` says only where it is.

## The cell (`src/ui/warning_cell.rs`)

The goal cell's shape (`docs/slash-commands/goal.md`) with an amber bullet.
One warning is its own heading over what it costs:

```
● linear's sign-in expired
  ⎿  Its 12 tools are off until you sign in again · /mcp
```

Several are counted by the heading and listed a row each, each row led by its
mark, `✘` in red for what is broken and `⚠` in amber for what waits, and
ending on the command that fixes it. Only the marks, the bullet and the
commands are coloured: the words are there to be read. A row wraps under its
own words, in three rows at most (`WARNING_LISTED_ROWS`), then is cut on a
`…` that leaves room for its command. Six are listed (`WARNING_CELL_MAX`) and
the rest counted, `… +6 more`; a seventh alone takes the row that would count
it.

**It is chrome, never `history`**, as the banner is. The model isn't told, the
rollout doesn't keep it, and Ctrl+O doesn't list it. A purge rebuild (a
resize, `/clear`, a resume) drops it with everything else, and writes what has
been said and is *still* wrong under the banner (`Warnings::said`,
`Session::reflow_transcript`), asking first about the conversation's file and the
model (`Session::sync_live_warnings`), so a screen laid out afresh never shows a
problem that has been fixed, nor a `/clear` the last conversation's. The banner then stands still, since only the rows
right above the region can be repainted
(`docs/screen/mascot-animation.md`).

**When it lands** (`Session::flush_warnings`, at the loop bottom):

- when the conversation can take it (`App::warnings_can_be_said`): on screen,
  not in the middle of the reply's text, nor between a `!` command and its
  output, with no startup review asking and no page open that lists the same
  trouble (`/warnings`, `/mcp`, `/plugins`). Between two cells of a running turn
  is fine;
- after the servers still connecting, for at most five seconds
  (`warnings::GATHER`), so what a launch finds wrong is one cell and not one
  a server. The footer counts what is known from the first frame;
- and never for what was put right while it waited.

## The count (`src/ui/footer.rs`)

`⚠ N warnings`, amber, last in the model row's chain, after `1 shell`. Too
narrow, the provider goes first, then the count's word (`⚠ 4`), then the
gauge's own ladder. The number is never cut: a model name too long for the row
is cut ahead of it, since a reminder a long name can push off the row reminds
nobody (`docs/screen/footer.md`).

↓ from an empty box lights it, after the shells and before the agents' roster,
and Enter opens the page. ↑ steps back, Esc and Ctrl+C put it out, and any
other key does its own job (`App::on_key_warnings_focus`).

## The page (`src/app/warnings.rs`, `src/ui/warnings_view.rs`)

```
────────────────────────────────────────────────────────────
  Warnings
  Each one goes away by itself once it's fixed

    ✘ hooks.json doesn't parse
  ❯ ⚠ linear needs a sign-in
    ⚠ Checkpoints are off

  Its tools are off until you sign in.

  ↑/↓ to navigate · Enter to open /mcp · Esc to close
────────────────────────────────────────────────────────────
```

`/warnings`, or Enter on the count. The `/hooks` menu's list (five rows, the
window's `↑` and `↓` in the marker column) in the pages' frame, with the
highlighted warning's detail under it. With nothing wrong the command answers
with a toast, `No warnings`.

- **Enter goes to the fix**: `/mcp` on that server's page
  (`App::show_mcp_server`), `/login`, `/model` or `/plugins` takes the page's
  place; a file's path is copied with the page left open. The hint says which,
  and leaves the clause out where Enter does nothing.
- **Opening it looks again** (`Session::open_warnings_page`): the files that
  were broken, the skills, the agents and the personal `mcp.json`. The list is
  live while it is open, and the highlight stays on its warning, known by its
  title and its fix, as others come and go. Once the last
  is fixed it reads `Nothing needs attention`.
- On a short terminal the detail goes to one row, then goes, then the
  subtitle, then the list shortens, and last of all only the title stands over
  the highlighted row (`model_view::first_page_that_fits`).

## The boundary (`src/tui/warnings.rs`)

| when | what is read |
| --- | --- |
| startup, before the first frame | every file (`StartupFaults`), the app's own three before anything writes one of them |
| as a turn starts | the skills, the agents, the personal `mcp.json`, the guides' sizes, and whichever file only a launch reads was broken |
| as `/warnings` opens | the same, with `secrets.json` and `providers.toml` if they were broken |
| as `/secrets`, `/login` or `/model` opens | that page's file |
| an MCP event | every server's state |
| the loop bottom | the recorder's last write, and the model the launch wanted |

A **headless run** has no screen, so each warning is one
`alter-zero: {title}. {detail}` line on stderr as it is found
(`docs/cli/headless.md`). It leaves out the MCP servers, which it names itself
once they have settled, and the model, without which it doesn't start.

The startup review comes before any cell, and with a broken `trust.json` it asks
again about what was trusted, so a toast over it says why
(`Session::open_startup_review`).

### A conversation that isn't saved

The recorder used to drop a failed write and go on from there, so a disk that
was full for a minute left a hole in the file for good. Now an append lands
whole or not at all (`SessionRecorder::append`, `append_or_undo`): what it had
written of itself is cut off again, and every item, checkpoint, title and count
it was to record is still to be recorded, by the next append. Making up for it
takes room for what is missing, never for a second copy of the conversation.

- **When it is tried again**: with the next item; with nothing new, every ten
  seconds (`RETRY_AFTER`), which the loop books a frame for, since a
  conversation nobody is typing at is saved no less; and at once where it is
  about to be let go (`Session::save_before_leaving`): a quit, `/archive`, a
  `/fork`, and Enter, which is what `/clear`, `/resume` and `/cd` wait for.
  `/archive` refuses one that still isn't whole.
- **The same place each time.** A file that can't be created is tried again
  under the same name (`reserved`), and nothing of it is left behind: a full
  disk makes the file and then has no room for a word of it.
- **Only a rewrite writes it whole**: a rewind's that failed, or a file or
  folder deleted under the app, which is made again and held again. That takes
  as long as the conversation is, so it waits its ten seconds whatever comes.

The warning stands until one lands.

## Tests

- `src/warnings/tests.rs`: the list, each problem's words, and what raises
  none.
- `src/app/tests/warnings.rs`: the ↓ walk, the page's keys, when a cell may
  land.
- `src/ui/tests/warning_cell.rs`, `src/ui/tests/warnings_view.rs`, and the
  count in `src/ui/tests/footer.rs`.
- `src/tui/recorder.rs`: a failed append taken back and made up for, a create
  tried again at the same place, a full disk (`/dev/full`), a folder that went,
  and the last chances to save.
- `scripts/smoke/phases/225-warnings.sh`: a launch with three things broken,
  the cell, the count, the page, and a fix taking one away; then a conversation
  that can't be saved, and is once it can with no key touched.
