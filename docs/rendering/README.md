# Rendering

How content is drawn into lines: assistant markdown, streaming tables, links,
inline pictures, diff marking, long tool output, colour themes, the thinking
stream, the running bullet, and the Ctrl+O transcript. Most of it is pure code
in `src/ui/`, tested against a plain `Buffer`.

| Page | What it covers | Code |
| --- | --- | --- |
| [markdown.md](markdown.md) | Assistant markdown: the block scanner, inline spans, syntax highlighting, and the incremental `StreamRender` that commits completed lines | `src/markdown.rs`, `src/highlight.rs`, `src/ui/assistant.rs`, `src/ui/inline.rs`, `src/ui/stream_render.rs` |
| [table-streaming.md](table-streaming.md) | GFM tables buffered whole and previewed live while they form; wide glyphs; the budgeted preview slot | `src/ui/table.rs`, `src/term.rs` (`visible_cells`) |
| [links.md](links.md) | OSC 8 hyperlinks for every URL and file path a reply shows; labelled links shown as their label where the terminal opens them | `src/links.rs`, `src/ui/inline.rs`, `src/term.rs` |
| [images.md](images.md) | Pictures drawn inline (kitty, iTerm2, sixel or half-blocks): rows reserved in `ui`, drawn at the boundary, sized by `fit_cells` | `src/images/`, `src/ui/image.rs`, `src/term/query.rs` |
| [inline-diff.md](inline-diff.md) | Character-level marking of what changed inside an edited line, in `edit`/`write` cells and the permission preview | `src/ui/inline_diff.rs`, `src/ui/file_cell.rs` |
| [long-lines.md](long-lines.md) | Why a collapsed tool cell is budgeted in display rows: the three-row fold, honest `+N lines` counts, JSON reshaping, first-block peeks | `src/ui/tool.rs`, `src/ui/wrap.rs` |
| [theme.md](theme.md) | The `/theme` picker and the palette system: every colour is a role read from the active theme | `src/ui/palette.rs`, `src/ui/theme.rs`, `src/app/theme.rs`, `src/ui/theme_view.rs`, `src/tui/theme.rs` |
| [timestamps.md](timestamps.md) | The user message's `h:mm AM/PM` stamp in the Ctrl+O transcript, from an injected clock; the turn summary's finish time is `docs/screen/status-indicator.md`'s | `src/app/mod.rs` (`set_clock`), `src/ui/message.rs` |
| [thinking-stream.md](thinking-stream.md) | A reasoning model's chain-of-thought streamed live, then collapsed into a `Thought for …` line that Ctrl+O expands | `src/app/reasoning.rs`, `src/ui/reasoning.rs`, `src/llm/thinking.rs` |
| [tool-pulse.md](tool-pulse.md) | The running bullet that blinks in tool cells, agent trees and the thinking block, on one shared clock | `src/ui/tool.rs` (`bullet_span`) |
| [transcript-navigation.md](transcript-navigation.md) | Ctrl+O's pinned headers and ←/→ steps between entries | `src/ui/transcript.rs`, `src/app/views.rs` |
| [tool-view-performance.md](tool-view-performance.md) | The incremental transcript cache and the atomic overlay switch that make Ctrl+O open instantly on a big session | `src/ui/transcript.rs`, `src/app/views.rs` |

Related: the status line, banner and footer are in [screen/](../screen/);
how tool cells stream is in [tools/](../tools/).
