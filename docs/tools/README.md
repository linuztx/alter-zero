# Tools

The agent's tools and the loop that runs them (`llm::agent::run_agent`): how a
call is executed, streamed and drawn, the bash tools and their terminal engine,
background shells, the task list, mid-turn questions, image generation, the
scratchpad, and the permission gate in front of all of it. Subagents are in
[agents/](../agents/); hooks, MCP and skills are in [extensions/](../extensions/).

| Page | What it covers | Code |
| --- | --- | --- |
| [tools.md](tools.md) | Built-in defaults, the agent loop, file tools, numbered file cells, path display, image reads, vision detection | `tools.toml`, `src/llm/tool_defaults.rs`, `src/llm/agent.rs`, `src/llm/tools.rs`, `src/llm/exec.rs`, `src/ui/tool.rs`, `src/ui/file_cell.rs`, `src/app/tools.rs` |
| [bash-tools.md](bash-tools.md) | The five bash tools — `bash`, `bashsend`, `bashwait`, `bashkill`, `bashlist` — one action each | `src/llm/tools.rs`, `src/pty/`, `src/background.rs` |
| [interactive-shell.md](interactive-shell.md) | The terminal engine behind them: a pty per command, when a call settles, the `/proc` probe, folding, typing keys | `src/pty/`, `src/subprocess.rs` |
| [tty-detach.md](tty-detach.md) | Every pipe-run child is detached from the controlling terminal (setsid, the helper re-exec) | `src/subprocess.rs`, `src/main.rs` |
| [tool-streaming.md](tool-streaming.md) | A running `bash` cell tails its output live and collapses to a peek when it ends | `src/ui/tool.rs`, `src/ui/live.rs`, `src/app/tools.rs` |
| [write-streaming.md](write-streaming.md) | A `write` previews its file while the model is still generating it | `src/app/drafts.rs`, `src/ui/file_cell.rs` |
| [parallel-tools.md](parallel-tools.md) | A round's tool calls shown up front, run in order, `⎿ Waiting…` until their turn | `src/app/tools.rs`, `src/ui/live.rs`, `src/llm/agent.rs` |
| [tool-groups.md](tool-groups.md) | The non-verbose view: reads, searches, shell commands and MCP calls folded into one collapsed line | `src/app/tool_group.rs`, `src/ui/tool_group.rs`, `src/read_only/` |
| [background.md](background.md) | Background shells: `wait: 0`, Ctrl+B, the ↓ manager band, completion notices | `src/background.rs`, `src/app/background.rs`, `src/ui/background_view.rs`, `src/tui/background.rs` |
| [task-tools.md](task-tools.md) | The task tools as a live checklist instead of tool cells | `src/tasks.rs`, `src/llm/task.rs`, `src/app/tasks.rs`, `src/ui/tasks.rs` |
| [ask.md](ask.md) | `AskUserQuestion`: the model asks multiple-choice questions mid-turn | `src/ask.rs`, `src/llm/ask.rs`, `src/app/ask.rs`, `src/ui/ask_view.rs`, `src/tui/ask.rs` |
| [imagegen.md](imagegen.md) | The `imagegen` tool on a ChatGPT Codex sign-in | `src/llm/imagegen/`, `prompts/skills/imagegen/` |
| [web.md](web.md) | Native search, page retrieval, provider selection and approvals | `src/llm/web/`, `tools.toml` |
| [scratchpad.md](scratchpad.md) | The per-session scratchpad directory and its approval-free writes | `src/scratchpad.rs` |
| [permissions.md](permissions.md) | Permission prompts, the modes (manual, edit, auto, master), the auto-mode classifier, read-only commands | `src/permission.rs`, `src/llm/approval.rs`, `src/llm/classifier.rs`, `src/read_only/`, `src/app/permission.rs`, `src/ui/permission_view.rs` |
| [tool-search.md](tool-search.md) | Deferred tools: MCP schemas past a budget, and where the provider loads tools itself the built-in companions, stay out of the request until `toolsearch` or the parent's result loads them | `src/llm/tool_search.rs`, `src/llm/backend.rs`, `src/llm/anthropic.rs`, `src/llm/responses.rs` |

Related: how long output is folded is [rendering/long-lines.md](../rendering/long-lines.md);
the running bullet is [rendering/tool-pulse.md](../rendering/tool-pulse.md).
