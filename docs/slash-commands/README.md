# Slash commands

Slash commands that are a page of their own. A command that belongs to a
larger subsystem is documented with it instead — `/model` in [llm/](../llm/),
`/login` and `/logout` in [providers/](../providers/), `/resume`, `/fork`, `/archive`,
`/worktree` and `/cd` in [sessions/](../sessions/), `/compact` and `/context` in
[context/](../context/), `/settings` in [config/](../config/), `/hooks`,
`/mcp`, an MCP server's own `/server:prompt`s, `/skills` and `/plugins` in
[extensions/](../extensions/), `/theme` in
[rendering/](../rendering/), and `/mascot` and `/spinner` in
[screen/](../screen/). The registry every built-in command is listed in is
`app::COMMANDS` (`src/app/commands.rs`). The palette lists the skills a user
may start below them, then MCP servers' prompts. A skill's `/name` runs it, and
is no command ([input/slash-skills.md](../input/slash-skills.md)).

| Page | What it covers | Code |
| --- | --- | --- |
| [copy.md](copy.md) | `/copy`: the last response to the clipboard — arboard, a tmux buffer, or OSC 52 | `src/clipboard/copy.rs`, `src/app/commands.rs` |
| [export.md](export.md) | `/export`: the whole conversation as plain text, to the clipboard or a file | `src/app/export.rs`, `src/ui/export_view.rs`, `src/tui/export.rs` |
| [diff.md](diff.md) | `/diff`: a full-screen, read-only review of the Git worktree's changes | `src/git_diff.rs`, `src/app/diff.rs`, `src/ui/diff_view.rs`, `src/tui/diff.rs`, `src/tui/git_diff_loader.rs` |
| [init.md](init.md) | `/init`: generate an `AGENTS.md` contributor guide as an ordinary turn | `prompts/init.md`, `src/app/commands.rs` |
| [goal.md](goal.md) | `/goal` and its argument suggestions, controls and automatic continuation | `src/app/goal.rs`, `src/goal.rs`, `src/tui/turn.rs` |
| [recap.md](recap.md) | `/recap`: where the work stands and what is next, in a few sentences, on its own after half an hour away too | `src/recap.rs`, `src/llm/recap.rs`, `src/app/recap.rs`, `src/ui/recap_cell.rs`, `src/tui/recap.rs` |
| [usage.md](usage.md) | `/usage`: what is left of each signed-in subscription | `src/llm/usage.rs`, `src/app/usage.rs`, `src/ui/usage_view.rs`, `src/tui/usage.rs` |
| [effort.md](effort.md) | `/effort`: the thinking-effort slider over the active model's levels | `src/app/effort.rs`, `src/ui/effort_view.rs` |
| [secrets.md](secrets.md) | `/secrets`: credentials the agent uses by placeholder but never sees | `src/secrets.rs`, `src/app/secrets.rs`, `src/ui/secrets_view.rs`, `src/llm/secret_exec.rs`, `src/tui/secrets.rs` |
| [donate.md](donate.md) | `/donate`: the crypto donation page | `src/app/donate.rs`, `src/ui/donate_view.rs` |
| [sponsor.md](sponsor.md) | `/sponsor`: GitHub Sponsors and a contact address | `src/app/sponsor.rs`, `src/ui/sponsor_view.rs` |
| [discord.md](discord.md) | `/discord`: the community invite page | `src/app/discord.rs`, `src/ui/discord_view.rs` |

Every page here shares the framed-page rules in
[architecture/view-flow.md](../architecture/view-flow.md).
