# Context

What the model sees: the conversation context derived from history every turn,
the `<system-reminder>` it leads with, the system prompt's blocks, compaction,
and the token counts that size all of it. Ctrl+D shows the result.

| Page | What it covers | Code |
| --- | --- | --- |
| [context.md](context.md) | The derived conversation context sent each turn, image attachments, and the Ctrl+D context view | `src/context.rs`, `src/reminder.rs`, `src/ui/context_view.rs`, `src/images/attachment.rs`, `src/llm/body.rs` |
| [compact.md](compact.md) | `/compact`: summarize the conversation into a handoff and keep going | `src/app/compact.rs`, `src/context.rs` |
| [background-compaction.md](background-compaction.md) | Compaction while a turn runs, for the lead and for subagents | `src/compaction.rs`, `src/llm/compaction.rs`, `src/tui/compaction.rs`, `src/ui/compaction_row.rs` |
| [context-usage.md](context-usage.md) | `/context`: what fills the context window, counted from the request's own sources | `src/context_usage.rs`, `src/app/context_usage.rs`, `src/ui/context_usage_view.rs`, `src/tui/context_usage.rs` |
| [project-doc.md](project-doc.md) | `AGENTS.md` files read into the context's `<system-reminder>` | `src/project_doc.rs`, `src/reminder.rs` |
| [environment.md](environment.md) | The environment block (date, OS, user, cwd) in the system prompt | `prompts/environment.md`, `src/llm/backend.rs`, `src/tui/host.rs` |
| [system-prompt.md](system-prompt.md) | `--system-prompt`, `--append-system-prompt` and their file forms | `src/cli.rs`, `src/tui/startup.rs`, `src/llm/backend.rs` |
| [token-estimate.md](token-estimate.md) | The vocabulary-free token estimate and its calibration by the provider's usage frames | `src/tokens.rs` |
