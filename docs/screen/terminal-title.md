# Terminal title

The terminal title identifies a session in a window switcher, tmux pane or
[Herdr Desktop](../cli/herdr.md#herdr-desktop). In `/settings`, **Terminal
title** cycles through three modes. The directory remembers the choice.
`ALTER_ZERO_TERMINAL_TITLE` seeds the current run.

| Mode | Override | Before a name or after `/clear` | Named conversation |
|---|---|---|---|
| thread + project (default) | `1` | `alter-zero` | `Fix wrap bug \| alter-zero` |
| thread only | `thread` | Leave the shell's title alone | `Fix wrap bug` |
| off | `0` | Leave the shell's title alone | Leave the shell's title alone |

The thread comes from `App::thread_title()`, before the composer clips it.
It always names the main conversation. Turning off **Thread title** hides
that part and stops the [naming request](thread-title.md). No raw message
stands in for a missing name. The project comes from the last component of
the displayed working directory. A component containing `@` could make
Herdr discard the entire title, so it is omitted. The terminal shows up to
48 characters of the thread and 24 of the project, including any trailing
`…`. The saved conversation title keeps its 80-character limit. Both parts
lose control and directional formatting characters before entering a
terminal escape.

## One writer

`src/tui/terminal_title.rs` feeds `src/terminal_title.rs` the current
settings, thread and directory after bootstrap and between frames. An
unchanged input costs a comparison. A different input that produces the
same label still writes nothing. Herdr's OSC 7501 status changes
independently, so a late name leaves a completed turn marked done.

Before the first OSC 0 title the session saves the terminal's title with
XTWINOPS 22. Losing the last part, switching the setting off or quitting
clears the label and restores the saved title with XTWINOPS 23. Terminals
without a title stack see the clear. A `/worktree` or `/cd` switch keeps the same
writer so it saves the original title just once.

Classic Herdr panes can display the same OSC 0 title in the sidebar.
Their status still travels over the socket. Headless sessions and Herdr
sessions with reporting disabled skip this writer. So does GNU Screen
(`STY` set), which can truncate Unicode to terminal control bytes. In those
terminals the setting reads `unavailable`. Smoke phases 132b and 199
check raw escapes and tmux's pane title.
