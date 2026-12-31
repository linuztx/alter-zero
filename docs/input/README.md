# Input

The composer and the keys around it: the editable textarea, newlines, pastes,
input history and its search, the message suggested in the empty box, the pickers and bands below the box, `!` shell
mode, messages typed while a turn runs, Esc interrupt and the Esc-Esc
backtrack. The key handling is pure (`src/app/keys.rs` dispatches by `View`).

| Page | What it covers | Code |
| --- | --- | --- |
| [textarea.md](textarea.md) | The editable input: grapheme cursor, motion across wrapped rows, the readline keys and kills | `src/textarea.rs`, `src/app/keys.rs` |
| [shift-enter.md](shift-enter.md) | Shift+Enter and Ctrl+J insert a newline; how the keyboard enhancement is detected | `src/app/keys.rs`, `src/term.rs` |
| [paste.md](paste.md) | Large pastes collapse to `[Pasted Content N chars]` placeholders, expanded on send | `src/paste.rs`, `src/app/composer.rs` |
| [image-paste.md](image-paste.md) | Ctrl+V image paste: the clipboard read (streamed on Linux), the paste folder, `[Image #N]` placeholders, the size-bounded image cache | `src/clipboard.rs`, `src/clipboard/`, `src/app/composer.rs`, `src/tui/workers.rs` |
| [input-history.md](input-history.md) | ↑/↓ recall of submitted messages from an empty composer | `src/app/input_history.rs` |
| [history-search.md](history-search.md) | Ctrl+R reverse incremental search over submitted inputs | `src/app/input_history.rs` |
| [history-persistence.md](history-persistence.md) | The input history kept across sessions in `history.jsonl` | `src/history.rs`, `src/tui/history_store.rs` |
| [file-search.md](file-search.md) | The `@` file picker below the box: a fresh walk per query, ranked off-thread | `src/file_search.rs`, `src/app/file_picker.rs`, `src/ui/menu.rs` |
| [skill-mentions.md](skill-mentions.md) | The `$` skill picker below the box, and how a `$name` mention loads a skill | `src/skills.rs`, `src/app/skill_picker.rs`, `src/ui/menu.rs` |
| [slash-skills.md](slash-skills.md) | A message that opens with `/name` runs that skill: the skills in the `/` palette, and the `skill` call the app makes | `src/app/commands.rs`, `src/skills.rs`, `src/llm/skill.rs`, `src/llm/agent.rs`, `src/steer.rs` |
| [prompt-suggestion.md](prompt-suggestion.md) | The next message, suggested dim in the empty box after a turn: Tab takes it, typing hides it | `src/prompt_suggestion.rs`, `src/llm/prompt_suggestion.rs`, `src/app/prompt_suggestion.rs`, `src/tui/prompt_suggestion.rs` |
| [shortcuts.md](shortcuts.md) | The `?` shortcuts band and its column layout | `src/ui/menu.rs`, `src/ui/theme.rs` |
| [shell-command.md](shell-command.md) | `!` shell mode: run a local command from the composer as an exec cell | `src/tui/shell.rs`, `src/app/composer.rs` |
| [queue.md](queue.md) | Messages typed while a turn runs: steered into the running turn at its next round (Enter) or queued as follow-up turns (Tab) | `src/steer.rs`, `src/app/queue.rs`, `src/tui/turn.rs` |
| [interrupt.md](interrupt.md) | Esc interrupts the running turn: keep the partial and resolve its calls as failed, or undo a submission nothing answered | `src/app/turn.rs`, `src/tui/turn.rs`, `src/stream/stall.rs` |
| [backtrack.md](backtrack.md) | Esc Esc: preview earlier messages in the transcript and rewind the conversation to one; what a rewind costs | `src/app/backtrack.rs` |

Related: the slash-command palette is in `src/app/commands.rs`; each command's
page is under [slash-commands/](../slash-commands/) or with the subsystem it belongs to
(see [the map](../README.md#find-the-page-for-a-slash-command)).
