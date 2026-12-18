# The terminal's title — the conversation and the project, for the tab, the window and herdr

**alter-zero names the terminal it runs in after the conversation and the
project: `Fix the wrap bug | alter-zero`, or `alter-zero` alone before the
conversation has a title.** A terminal tab, a window switcher, tmux's pane
title and the [Herdr](https://herdr.dev) desktop app's agents list, pane
header and tab bar all read it, the way they read Codex's
(`⠋ <thread> | <project>`) and Claude Code's (`✳ <conversation title>`). The
quit gives the terminal its own title back. The pure half is
`src/terminal_title.rs`; the boundary is `src/tui/terminal_title.rs`.

## What the title says

`terminal_title::source(&App)` reads what the title is built from at every
loop bottom, without copying it, and the title is built from it only when
that changed:

| part | from | cap |
|---|---|---|
| the conversation | `App::thread_title` — the chip on the input box's rule (`docs/screen/thread-title.md`) | 48 characters (`THREAD_MAX_CHARS`) |
| the project | the last part of the working directory as the footer shows it: `~/src/alter-zero` → `alter-zero`, `~` for home | 24 characters (`PROJECT_MAX_CHARS`) |

joined by ` | ` (`SEPARATOR`), Codex's separator, so a reader that splits
Codex's title splits this one the same way. Before the first title lands, or
with the **Thread title** row off, the project names the terminal alone.
After a `/worktree` switch the project is the checkout's directory, and
`/clear`, `/resume` and a backtrack change the title with the conversation.
A project whose name holds `@` gives way to the conversation's title, which
then names the terminal alone: Herdr skips any title with `@` in it as a
shell's `user@host` prompt, which would hide the conversation's.

Each part is cleaned before it rides in the escape (`terminal_title::sanitize`)
the way every thread title is (`thread_title::clean_title`): a control
character becomes a space and the bidi controls are dropped — a title comes
from the model, and nothing in it may end the escape early, start another or
reorder what the terminal shows — every run of whitespace becomes one space,
an emoji sequence keeps its joiner, and a part past its cap is cut on `…`,
against its word. There is no activity spinner: herdr and
herdr-core already have the session's state from its own reports
(`docs/cli/herdr.md`), and a title that changed ten times a second would
cost a write per frame for a picture nobody else needs.

## The escapes

```
ESC [ 22 ; 0 t                         save the terminal's own title (first time only)
ESC ] 0 ; Fix the wrap bug | alter-zero BEL
…
ESC ] 0 ; BEL   ESC [ 23 ; 0 t         on quit: an empty title, then the saved one back
```

- **OSC 0, ended by BEL**: the title and the icon name together, the form
  every terminal, tmux and herdr-core's libghostty read, and Codex's.
- **Saved and restored** with XTWINOPS 22 and 23, the title stack xterm,
  iTerm2, kitty, WezTerm, Ghostty and others keep. A terminal without one
  ignores both and is left with the empty title, which most then replace
  with their own default — or the shell's prompt does.
- **Built and written only when it changes** (`terminal_title::Titles`): a
  compare of what it is built from on the common path, no allocation and no
  I/O, the herdr-core escape's rule.
- **Never under GNU Screen** (`STY` set; `Titles::off`): Screen cuts a title
  by bytes, which can split a character into bytes a terminal reads as
  controls. `TERM` cannot tell Screen from tmux, which keeps `TERM=screen`
  too.
- **Between frames**, by the loop itself (`Session::sync_terminal_title`,
  right after the herdr sync), through `InlineViewport::write_escape`, so it
  never lands inside a synchronized frame. A headless run (`-p`) writes
  nothing.
- **Carried across a `/worktree` switch** (`worktree::Carried::titles`), so
  the session's own title is never saved as the terminal's.

## Turning it off

The **Terminal title** row in `/settings` (`true` by default, per directory
like every row, `docs/config/settings.md`): off, the terminal's own title is
put back at once and nothing more is written. `ALTER_ZERO_TERMINAL_TITLE=0`
seeds it off for one run, never saved; the smoke suite pins it off so no
phase's capture sees the bytes, and Phase 199 turns it back on.

## Herdr

The Herdr desktop app keeps each terminal's title (herdr-core's `title`
event, from OSC 0 and 2) and shows it beside the agent's program in its
agents list and pane header. The agent's name and icon, its **program**, come
from Herdr's program table matched on the OSC 7501 `app=alter-zero` the
session already reports; a session in Herdr adds alter-zero's entry, with
its Crest icon, to Herdr's `programs.json` itself (`docs/cli/herdr.md` *The
agent's name and icon in the Herdr app*).

## Testing

`src/terminal_title/tests.rs` pins the text (both parts, either alone,
neither), the project's name from a `~`, a trailing slash, a root or a
Windows path, the cleaning (an escape, a BEL, a C1 control, a line break, a
bidi override, an emoji's joiner kept, the same as `clean_title`), the
project giving way when it holds `@`, the cuts on `…` against a word, the row and the missing
working directory through a real `App`, the escape byte for byte, the save
before the first title only, nothing built or written twice, nothing under
Screen, the row turned off and
on again, and the restore only of a title the session wrote. `settings`'
tests pin the row: its default, its place after **Thread title**, its
description and what a directory records. `smoke.sh` Phase 199 drives the
real binary in a pane whose raw bytes `tmux pipe-pane` records: the
project's title at launch after the save, the conversation's once the demo
titles it — and tmux's own `#{pane_title}` following both — written once,
the empty title and the restore as the quit's last bytes, and nothing at all
with the row off.
