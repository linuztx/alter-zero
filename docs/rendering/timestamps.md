# Local timestamps in the conversation

A turn summary shows the local time the turn ended, immediately after the
elapsed time. The same dim line appears in scrollback and Ctrl+O, including
in a subagent's session view. A kept interruption shows when the user
stopped the turn (`docs/input/interrupt.md`).

```
Glimmered for 3s · 11:14 PM
Hatched for 8s · 11:15 PM · ≈24.3k tokens (8k cached)
```

Only Ctrl+O adds a time to a user message, including a user goal. It sits
below the message on its own dim, right-aligned line after a blank row.
Assistant messages and tools have no separate timestamp.

## Recording and replay

- `tui::bootstrap` injects `tui::host::local_timestamp` via `App::set_clock`.
  It reads local time once per stamp in 12-hour format (`%I:%M %p`, e.g.
  `03:20 AM`). Without a clock the stamp is empty.
- `App::turn_summary` records the time on completion or interruption.
  A subagent uses the time of its own `StreamDone` event, even if its
  session view is closed. The elapsed duration comes from a separate
  monotonic clock (`docs/screen/status-indicator.md`).
- `ui::summary_lines` places `TurnSummary::timestamp` before any usage and
  shell details, then wraps the whole summary to the available width.
  An empty timestamp omits the time and its separator. `ui::user_stamp_lines`
  handles the separate Ctrl+O user stamp.
- The main session already saves the formatted string in the summary
  payload (`docs/sessions/resume.md`). Rebuilds and resumed sessions use it
  verbatim. Rendering never reads the current time or the rollout's UTC
  write time.

## Testing

Fixed clocks pin when the app captures each stamp. UI tests cover both
views, empty stamps, narrow terminals and the order of usage details.
The offline smoke phases check the clock format on a real terminal.
