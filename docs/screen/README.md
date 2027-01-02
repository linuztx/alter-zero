# Screen

The furniture around the conversation: the startup banner and its mascot, the
status line and its spinner, the tip under it, the toast above the box, what
isn't working, the conversation's title on the box and the terminal, and the footer. None of it
enters the conversation's history.

| Page | What it covers | Code |
| --- | --- | --- |
| [header.md](header.md) | The startup banner: mascot, `Alter Zero (v…)` title, the cwd, the key hint | `src/ui/header.rs`, `src/ui/conversation.rs` |
| [mascot.md](mascot.md) | The banner mascot catalog and the `/mascot` picker | `src/app/mascot.rs`, `src/ui/mascot_view.rs`, `src/tui/mascot.rs`, `src/app/look.rs` |
| [mascot-animation.md](mascot-animation.md) | The mascot's idle animation: each mascot's entrance, the dealt repertoire, watching the user type, naps and starts, and the anchored block that repaints committed rows | `src/app/mascot_motion.rs`, `src/app/mascot_motion/packed.rs`, `src/term/anchor.rs`, `src/frame.rs` |
| [status-indicator.md](status-indicator.md) | The status line while a turn runs (spinner, shimmering verb, elapsed, tokens) and the `Done for Ns` summary | `src/app/status.rs`, `src/app/turn.rs`, `src/ui/status.rs` |
| [spinner.md](spinner.md) | The spinner style catalog and the `/spinner` picker | `src/app/spinner.rs`, `src/ui/spinner.rs`, `src/ui/spinner_view.rs`, `src/tui/spinner.rs` |
| [tips.md](tips.md) | The `⎿ Tip:` row under the status line on longer turns, and the per-user tips cursor | `src/tips.rs`, `src/app/tips.rs`, `src/ui/tips.rs` |
| [toast.md](toast.md) | One-row, self-clearing confirmations and soft errors above the box | `src/ui/footer.rs`, `src/tui/commit.rs` |
| [warnings.md](warnings.md) | What isn't working and how to fix it: the cell that says it once, the footer's count, the `/warnings` page, and what each part of the session reports | `src/warnings/`, `src/app/warnings.rs`, `src/ui/warning_cell.rs`, `src/ui/warnings_view.rs`, `src/tui/warnings.rs` |
| [thread-title.md](thread-title.md) | The conversation's title on the box's top rule: asked of the model beside every message, kept while the subject holds, the demo's own | `src/thread_title.rs`, `src/llm/thread_title.rs`, `src/app/thread_title.rs`, `src/tui/thread_title.rs`, `src/stream/dummy/title.rs`, `src/ui/live.rs`, `prompts/thread_title.md` |
| [terminal-title.md](terminal-title.md) | The terminal title in tabs, windows, tmux and Herdr Desktop | `src/terminal_title.rs`, `src/tui/terminal_title.rs` |
| [footer.md](footer.md) | The two rows under the box: the model and its context gauge's bar over the cwd, its git branch and the permission mode | `src/ui/footer.rs`, `src/tui/git_info.rs` |

Related: colours come from [rendering/theme.md](../rendering/theme.md); the
running-bullet blink is [rendering/tool-pulse.md](../rendering/tool-pulse.md).
