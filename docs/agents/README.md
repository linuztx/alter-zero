# Agents

Subagents: the `Agent` tool that launches them, the tools the lead works them
with, how their progress and their own session view look, the ← overview that
switches between sessions, and the `agents/*.md` definitions that name their
types. Subagents report on their own channel (`agents::AgentEvent`), separate
from the turn's stream.

| Page | What it covers | Code |
| --- | --- | --- |
| [agent-tool.md](agent-tool.md) | The `Agent` tool: launching subagents, the live tree, the roster, the session view | `src/agents.rs`, `src/llm/subagent.rs`, `src/app/agent.rs`, `src/ui/agent.rs`, `src/tui/agent.rs` |
| [agent-tools.md](agent-tools.md) | `agentsend`, `agentoutput`, `agentkill`, `agentlist`: working an agent by its id | `src/llm/agent_tools.rs`, `src/agents.rs` |
| [agent-progress.md](agent-progress.md) | A subagent's progress updates, on its row and in `agentoutput` | `src/agents.rs`, `src/llm/agent_tools.rs` |
| [agent-view-streaming.md](agent-view-streaming.md) | An agent's session view streams exactly as the main view does | `src/tui/agent.rs`, `src/stream/dummy/agent.rs` |
| [agents-overview.md](agents-overview.md) | The ← agents overview and Alt+←/→: switching the screen between the lead's session and each agent's | `src/app/agents_overview.rs`, `src/ui/agents_overview_view.rs`, `src/app/keys.rs` |
| [agent-context-gauge.md](agent-context-gauge.md) | Inside an agent's session view, the footer gauge measures that agent's context | `src/agents.rs` (`context_used`), `src/app/agent.rs` (`context_gauge`) |
| [subagents.md](subagents.md) | Subagent types as `agents/*.md` definitions: frontmatter, tool allowlists, discovery | `src/subagents.rs`, `src/frontmatter.rs`, `prompts/agents/` |
