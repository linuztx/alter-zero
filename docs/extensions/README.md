# Extensions

What users and projects plug in: lifecycle hooks, MCP servers, skills, and
plugins that bundle all three, plus the built-in skills and agent types kept
current on disk. Nothing here runs before the user trusts it — see
[config/config-review.md](../config/config-review.md).

| Page | What it covers | Code |
| --- | --- | --- |
| [hooks.md](hooks.md) | Lifecycle hooks: the `hooks.json` format, all fourteen events, verdicts, the hook-run cell | `src/hooks/`, `src/llm/hooks.rs`, `src/ui/hook_cell.rs` |
| [hooks-menu.md](hooks-menu.md) | `/hooks`: the browser over every configured hook | `src/hooks/overview.rs`, `src/app/hooks_menu.rs`, `src/ui/hooks_view.rs` |
| [mcp.md](mcp.md) | MCP servers: config, transports, OAuth, the `/mcp` manager, the `mcp__server__tool` tools | `src/mcp/`, `src/llm/mcp/`, `src/app/mcp_menu.rs`, `src/ui/mcp_view.rs` |
| [mcp-prompts.md](mcp-prompts.md) | The prompts MCP servers offer, each a `/server:prompt` slash command: its arguments, the text it loads, what fails | `src/mcp/prompts.rs`, `src/llm/mcp/manager/prompts.rs`, `src/app/mcp_prompts.rs`, `src/ui/prompt_cell.rs`, `src/tui/turn.rs` |
| [mcp-resources.md](mcp-resources.md) | What MCP servers have to read: the model's two tools, `@server:uri` in a message | `src/mcp/resources.rs`, `src/llm/mcp/manager/resources.rs` |
| [mcp-skills.md](mcp-skills.md) | The skills MCP servers offer: names, who is asked before one loads, how its files are checked | `src/mcp/skills.rs`, `src/mcp/yaml.rs`, `src/llm/mcp/manager/skills.rs`, `src/llm/skill/run.rs` |
| [mcp-tasks.md](mcp-tasks.md) | The calls an MCP server goes on with in the background: who waits for one, the ↓ manager, the model's two tools, resuming | `src/mcp/tasks.rs`, `src/llm/mcp/manager/tasks.rs`, `src/llm/mcp/manager/task_tools.rs`, `src/tui/background.rs` |
| [mcp-elicitation.md](mcp-elicitation.md) | What an MCP server asks the user in the middle of a call: the form, a page to visit, what the model is told | `src/mcp/elicitation.rs`, `src/llm/mcp/question.rs`, `src/llm/mcp/manager/requests.rs`, `src/app/elicit.rs`, `src/ui/elicit_view.rs` |
| [skills.md](skills.md) | The `Skill` tool: discovery roots, the listing, loading, the built-in skills, `/skills` | `src/skills.rs`, `src/llm/skill.rs`, `src/app/skills_menu.rs`, `src/ui/skills_view.rs`, `prompts/skills/` |
| [plugins.md](plugins.md) | `/plugins`, marketplaces, and the three plugin formats | `src/plugins/`, `src/app/plugins_menu.rs`, `src/ui/plugins_view.rs`, `src/tui/plugins.rs` |
| [builtin-updates.md](builtin-updates.md) | How seeded built-in skills and agent types stay current until the user edits them | `src/builtins.rs`, `prompts/shipped.sha256`, `scripts/shipped_history.sh` |

Related: the `alter-zero mcp …` subcommand is [cli/mcp-cli.md](../cli/mcp-cli.md);
running a skill with `/name` is [input/slash-skills.md](../input/slash-skills.md)
and the `$` mention picker [input/skill-mentions.md](../input/skill-mentions.md);
subagent types are [agents/subagents.md](../agents/subagents.md).
