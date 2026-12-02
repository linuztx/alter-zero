# Config

Where configuration lives and when it is trusted: the `/settings` menu, the
choices remembered per working directory, a project's own `.alter-zero/`
layer, the startup review that asks before a hook or project server runs, and
the agent-neutral `.agents/` directory. User config lives under
`~/.alter-zero/` (the config home).

| Page | What it covers | Code |
| --- | --- | --- |
| [settings.md](settings.md) | `/settings`: every knob, the environment variable that seeds it, and `settings.json` | `src/settings.rs`, `src/app/settings.rs`, `src/ui/settings_view.rs`, `src/tui/settings.rs` |
| [per-directory-state.md](per-directory-state.md) | Which choices are remembered per working directory, and the last-and-pinned rule | `src/settings.rs`, `src/llm/settings.rs`, `src/app/look.rs`, `src/tui/config.rs` |
| [project-config.md](project-config.md) | A project's own `.alter-zero/` layer: hooks, MCP servers, skills, agents | `src/trust.rs`, `src/mcp/config.rs` |
| [config-review.md](config-review.md) | The startup review that asks before any hook or project MCP server runs | `src/trust.rs`, `src/tui/trust.rs`, `src/app/config_review.rs`, `src/ui/config_review_view.rs` |
| [agents-dir.md](agents-dir.md) | The `.agents/` directory: skills and plugin marketplaces other coding agents read too | `src/plugins/found.rs`, `src/skills.rs` |
