# Alter Zero docs

The design notes behind every part of the app: what each feature does, why it
is built the way it is, and the bugs that shaped it. What looks arbitrary in
the code is usually explained here. Pages are grouped by the part of the
codebase they cover, and source files point back: a file's header comment names
the page that explains it, as a repo-root path such as
`docs/tools/permissions.md`.

Which command to run after a change, the rules every change follows and how
the code fits together at a glance are not here — they are
[`AGENTS.md`](../AGENTS.md), which `CLAUDE.md` imports together with
[architecture/tui-design.md](architecture/tui-design.md), the rules everything
on screen follows.

**Using Alter Zero rather than changing it?** The [user guides](guides/README.md)
cover installing and updating, a first session, connecting a model, everyday
use and extending the agent. Every other folder here is design notes.

## Start here

1. [architecture/design.md](architecture/design.md) — the runtime model, its
   four invariants, and the data flow. Breaking an invariant reintroduces a
   whole class of bug.
2. [architecture/tui-design.md](architecture/tui-design.md) — the TUI's
   design language: the glyphs, colour roles, page anatomy, keys and words
   every page, cell and band shares, and the sibling each page was built
   from. Read it before changing anything a user sees.
3. [architecture/module-layout.md](architecture/module-layout.md) — where each
   module lives in `src/app/`, `src/ui/`, `src/tui/` and `src/stream/`.
4. [testing/smoke.md](testing/smoke.md) and
   [testing/dummy-backend.md](testing/dummy-backend.md) — how the terminal
   boundary is tested, and the offline backend every demo runs on.
5. The folder for the code you are changing, below.

## Folders

| Folder | What it covers |
| --- | --- |
| [guides/](guides/) | Task-oriented guides for people using the app: install, update, quickstart, providers, everyday use, permissions, sessions, configuration, skills, subagents, hooks, MCP servers, plugins, headless runs, every command and key, troubleshooting |
| [architecture/](architecture/) | The design and its invariants, the module map, the event loop, and the inline viewport's frame pipeline (commits, flicker, flows into scrollback, overlay repaints) |
| [rendering/](rendering/) | How content is drawn: markdown, streaming tables, links, inline images, diff marking, long output, themes, the thinking stream, the Ctrl+O transcript |
| [input/](input/) | The composer and the keys around it: textarea, pastes, history and Ctrl+R, the `@`/`$`/`?` bands, skills run by `/name`, `!` shell mode, the mid-turn queue, Esc and Esc-Esc |
| [screen/](screen/) | The startup banner and mascot, the status line and spinner, tips, toasts, the thread title, the footer |
| [slash-commands/](slash-commands/) | Individual commands including `/copy`, `/export`, `/diff`, `/goal`, `/init`, `/recap`, `/usage`, `/effort`, `/secrets`, `/donate`, `/sponsor` and `/discord` |
| [llm/](llm/) | The model backend: `/model`, the model-list cache, thinking modes, fast mode, persistent mode, `ultra`, prompt caching, the lost-connection wait, replies that answer nothing |
| [providers/](providers/) | Each provider and its sign-in: `/logout`, the `/login` fork and Copilot, ChatGPT, Anthropic, Cline, Antigravity, xAI, Meta, Venice, Ollama, local servers, your own `providers.toml` |
| [context/](context/) | What the model sees: the derived context and Ctrl+D, compaction, `/context`, `AGENTS.md`, the system prompt's blocks, token estimates |
| [tools/](tools/) | The agent's tools and their loop: file tools, the bash tools and terminal engine, streaming, groups, background shells, tasks, questions, imagegen, the scratchpad, permissions, tool search |
| [agents/](agents/) | Subagents: the `Agent` tool, its companion tools, progress, the session view, `agents/*.md` definitions, the `fork` type |
| [extensions/](extensions/) | Hooks, MCP servers, skills, plugins, and built-ins kept current |
| [config/](config/) | `/settings`, per-directory state, the project `.alter-zero/` layer, the trust review, `.agents/` |
| [sessions/](sessions/) | Rollout files and `/resume`, `/fork`, `/archive`, rollout records, filesystem checkpoints, the per-session model, `/worktree`, `/cd` |
| [cli/](cli/) | Flags, `--help`, `--continue`/`--resume`, `[PROMPT]`, headless `-p`, the `mcp` subcommand, running inside herdr or herdr-core |
| [distribution/](distribution/) | Releases and install scripts, the `az` command, npm, AUR, Docker, the update check, telemetry |
| [performance/](performance/) | Measured budgets: memory, idle CPU, the idle text layout, input latency, startup, binary size, build time |
| [testing/](testing/) | The smoke suite, the dummy backend and what testing costs |

[credits.md](credits.md) lists the protocols, libraries and resources the app
uses beyond those the README acknowledges.

## Find the page for the code you're changing

The first place to look is the file itself: its header comment names its page.
For a whole area:

| Code | Pages |
| --- | --- |
| `src/main.rs`, `src/tui/event_loop.rs`, `src/frame.rs` | [architecture/async-rewrite](architecture/async-rewrite.md), [performance/input-latency](performance/input-latency.md), [performance/idle-cpu](performance/idle-cpu.md), [performance/startup](performance/startup.md) |
| `src/ui/animation.rs`, the frames a still screen books | [performance/idle-cpu](performance/idle-cpu.md) |
| `src/wake.rs`, a thread that waits on something that changes | [performance/idle-cpu](performance/idle-cpu.md) |
| `src/term.rs`, `src/term/` | [architecture/design](architecture/design.md) (invariants 1 and 3), [architecture/flicker](architecture/flicker.md) (`moves`, `output`), [architecture/scrollback-refill](architecture/scrollback-refill.md) (`backlog`), [architecture/overlay-repaint](architecture/overlay-repaint.md), [performance/input-latency](performance/input-latency.md) (`cells`), [screen/mascot-animation](screen/mascot-animation.md) (`anchor`), [rendering/images](rendering/images.md) (`query`) |
| `src/app/`, `src/ui/`, `src/tui/`, `src/stream/` as a whole | [architecture/module-layout](architecture/module-layout.md) — one row per file |
| Anything a user sees: `src/ui/`, a page's keys in `src/app/`, what `src/tui/` paints | [architecture/tui-design](architecture/tui-design.md) first, then the feature's own page |
| `src/ui/conversation.rs`, `src/ui/scrollback.rs`, `src/tui/refill.rs` | [architecture/scrollback-refill](architecture/scrollback-refill.md) |
| `src/ui/layout.rs`, `src/ui/live.rs` | [architecture/design](architecture/design.md), [architecture/strip-flow](architecture/strip-flow.md) |
| `src/ui/view_flow.rs`, any composer-replacing page | [architecture/view-flow](architecture/view-flow.md) |
| `src/markdown.rs`, `src/highlight.rs`, `src/ui/stream_render.rs` | [rendering/markdown](rendering/markdown.md), [architecture/slow-stream](architecture/slow-stream.md) |
| `src/ui/palette.rs`, `src/ui/theme.rs` | [rendering/theme](rendering/theme.md) |
| `src/links.rs` | [rendering/links](rendering/links.md) |
| `src/images/` | [rendering/images](rendering/images.md), [performance/memory](performance/memory.md) |
| `src/textarea.rs`, `src/paste.rs`, `src/history.rs`, `src/file_search.rs`, `src/steer.rs` | [input/](input/) |
| `src/clipboard.rs`, `src/clipboard/` | [input/image-paste](input/image-paste.md), [slash-commands/copy](slash-commands/copy.md) |
| `src/stream/` | [testing/dummy-backend](testing/dummy-backend.md), [architecture/module-layout](architecture/module-layout.md) |
| `src/llm/` backend, wires, models | [llm/](llm/), [providers/](providers/) |
| `src/llm/agent.rs`, `src/llm/tools.rs`, `src/llm/exec.rs` | [tools/tools](tools/tools.md) |
| `src/permission.rs`, `src/llm/approval.rs`, `src/llm/classifier.rs`, `src/llm/classifier/`, `src/read_only/` | [tools/permissions](tools/permissions.md) |
| `src/pty/`, `src/subprocess.rs`, `src/subprocess/` | [tools/interactive-shell](tools/interactive-shell.md), [tools/bash-tools](tools/bash-tools.md), [tools/tty-detach](tools/tty-detach.md), [architecture/windows](architecture/windows.md) |
| `src/background.rs` | [tools/background](tools/background.md), [performance/idle-cpu](performance/idle-cpu.md) (the monitor's backoff) |
| `src/ask.rs`, `src/tasks.rs`, `src/scratchpad.rs` | [tools/ask](tools/ask.md), [tools/task-tools](tools/task-tools.md), [tools/scratchpad](tools/scratchpad.md) |
| `src/agents.rs`, `src/subagents.rs`, `src/llm/subagent.rs`, `src/llm/agent_tools.rs` | [agents/](agents/) |
| `src/hooks/`, `src/llm/hooks.rs` | [extensions/hooks](extensions/hooks.md), [extensions/hooks-menu](extensions/hooks-menu.md) |
| `src/mcp/`, `src/llm/mcp/` | [extensions/mcp](extensions/mcp.md), [extensions/mcp-prompts](extensions/mcp-prompts.md), [extensions/mcp-resources](extensions/mcp-resources.md), [extensions/mcp-skills](extensions/mcp-skills.md), [extensions/mcp-tasks](extensions/mcp-tasks.md), [extensions/mcp-elicitation](extensions/mcp-elicitation.md), [cli/mcp-cli](cli/mcp-cli.md) |
| `src/json_text.rs`, what an MCP server lists as it is kept | [performance/memory](performance/memory.md) |
| `src/skills.rs`, `src/llm/skill.rs`, `src/llm/skill/`, `src/frontmatter.rs` | [extensions/skills](extensions/skills.md), [extensions/mcp-skills](extensions/mcp-skills.md) (`run`), [input/slash-skills](input/slash-skills.md) |
| `src/plugins/` | [extensions/plugins](extensions/plugins.md), [config/agents-dir](config/agents-dir.md) |
| `src/builtins.rs`, `prompts/skills/`, `prompts/agents/`, `prompts/shipped.sha256` | [extensions/builtin-updates](extensions/builtin-updates.md), [extensions/skills](extensions/skills.md), [agents/subagents](agents/subagents.md) |
| `src/context.rs`, `src/reminder.rs`, `src/project_doc.rs`, `src/compaction.rs`, `src/context_usage.rs`, `src/tokens.rs` | [context/](context/) |
| `src/session.rs`, `src/checkpoint.rs`, `src/tui/tree.rs` | [sessions/](sessions/) |
| `src/cd.rs`, `src/app/cd.rs`, `src/tui/cd.rs`, `src/tui/switch.rs` | [sessions/cd](sessions/cd.md), [sessions/worktree](sessions/worktree.md) |
| `src/env_paths.rs`, a path an `ALTER_ZERO_*` variable names | [sessions/worktree](sessions/worktree.md), [guides/configuration](guides/configuration.md) |
| `src/tui/session_lock.rs`, `src/app/open_elsewhere.rs`, `src/ui/open_elsewhere_view.rs` | [sessions/session-lock](sessions/session-lock.md) |
| `src/settings.rs`, `src/trust.rs` | [config/](config/) |
| `src/cli.rs`, `src/headless.rs` | [cli/](cli/) |
| `src/secrets.rs`, `src/git_diff.rs`, `src/goal.rs` | [slash-commands/secrets](slash-commands/secrets.md), [slash-commands/diff](slash-commands/diff.md), [slash-commands/goal](slash-commands/goal.md) |
| `src/persistent.rs`, `src/app/persistent.rs`, `src/llm/current_time.rs`, `src/llm/sleep.rs`, `src/llm/send_message.rs` | [llm/persistent-mode](llm/persistent-mode.md) |
| `src/mode_notes.rs`, `src/app/mode_notes.rs`, `src/ultra.rs` | [llm/persistent-mode](llm/persistent-mode.md), [llm/ultra](llm/ultra.md) |
| `src/recap.rs`, `src/llm/recap.rs`, `src/app/recap.rs`, `src/ui/recap_cell.rs`, `src/tui/recap.rs`, `src/stream/dummy/recap.rs` | [slash-commands/recap](slash-commands/recap.md) |
| `src/prompt_suggestion.rs`, `src/llm/prompt_suggestion.rs`, `src/app/prompt_suggestion.rs`, `src/tui/prompt_suggestion.rs`, `src/stream/dummy/suggestion.rs` | [input/prompt-suggestion](input/prompt-suggestion.md) |
| `src/tips.rs` | [screen/tips](screen/tips.md) |
| `src/thread_title.rs`, `src/llm/thread_title.rs`, `src/app/thread_title.rs`, `src/tui/thread_title.rs`, `src/stream/dummy/title.rs` | [screen/thread-title](screen/thread-title.md) |
| `src/terminal_title.rs`, `src/tui/terminal_title.rs` | [screen/terminal-title](screen/terminal-title.md) |
| `src/herdr.rs`, `src/herdr/profile.rs`, `src/tui/herdr.rs` | [cli/herdr](cli/herdr.md) |
| `src/update.rs`, `src/telemetry.rs` | [distribution/update](distribution/update.md), [distribution/telemetry](distribution/telemetry.md) |
| `.cargo/config.toml`, `build.rs`, `layout/`, `scripts/text_layout.sh`, `scripts/text_layout/` | [performance/text-layout](performance/text-layout.md), [extensions/builtin-updates](extensions/builtin-updates.md), [testing/test-time](testing/test-time.md) (the test threads) |
| `providers.toml` | [llm/llm](llm/llm.md), [providers/user-providers](providers/user-providers.md) |
| `prompts/` (persona, environment, classifier, compaction, the thread title, the recap, the prompt suggestion, persistent mode, the subagent and fork notes) | [context/environment](context/environment.md), [context/system-prompt](context/system-prompt.md), [tools/permissions](tools/permissions.md), [context/compact](context/compact.md), [screen/thread-title](screen/thread-title.md), [slash-commands/recap](slash-commands/recap.md), [input/prompt-suggestion](input/prompt-suggestion.md), [llm/persistent-mode](llm/persistent-mode.md), [agents/agent-tool](agents/agent-tool.md), [agents/fork-agent](agents/fork-agent.md) |
| `scripts/smoke.sh`, `scripts/smoke/` | [testing/smoke](testing/smoke.md) |
| `scripts/idle_mem.py`, `scripts/test_idle_mem.py` | [performance/idle-cpu](performance/idle-cpu.md), [performance/memory](performance/memory.md) |
| `scripts/active_cpu.py`, `scripts/test_active_cpu.py` | [performance/startup](performance/startup.md), [performance/input-latency](performance/input-latency.md) |
| `scripts/release.sh`, `scripts/release/`, `install.sh`, `install.ps1`, `.github/workflows/` | [distribution/release](distribution/release.md), [distribution/installer-hatching](distribution/installer-hatching.md) for what `install.sh` draws, [distribution/command-name](distribution/command-name.md), [architecture/windows](architecture/windows.md) for native Windows |
| `npm/`, `aur/`, `docker/`, `telemetry/` | [distribution/npm](distribution/npm.md), [distribution/aur](distribution/aur.md), [distribution/docker](distribution/docker.md), [distribution/telemetry](distribution/telemetry.md) |
| `tests/*_memory.rs`, `examples/*_probe.rs` | [performance/memory](performance/memory.md), [performance/input-latency](performance/input-latency.md), [performance/startup](performance/startup.md), [architecture/scrollback-refill](architecture/scrollback-refill.md) (`latency_probe --scenario rewind`) |
| `vendor/` | [`vendor/README.md`](../vendor/README.md), [performance/input-latency](performance/input-latency.md) |

## Find the page for a slash command

| Command | Page |
| --- | --- |
| `/clear` | [architecture/design](architecture/design.md), [input/interrupt](input/interrupt.md) |
| `/copy` | [slash-commands/copy](slash-commands/copy.md) |
| `/export` | [slash-commands/export](slash-commands/export.md) |
| `/init` | [slash-commands/init](slash-commands/init.md) |
| `/compact` | [context/compact](context/compact.md), [context/background-compaction](context/background-compaction.md) |
| `/context` | [context/context-usage](context/context-usage.md) |
| `/usage` | [slash-commands/usage](slash-commands/usage.md) |
| `/archive` | [sessions/archive](sessions/archive.md) |
| `/resume` | [sessions/resume](sessions/resume.md), [screen/thread-title](screen/thread-title.md) |
| `/recap` | [slash-commands/recap](slash-commands/recap.md) |
| `/model` | [llm/llm](llm/llm.md), [llm/model-cache](llm/model-cache.md) |
| `/effort` | [slash-commands/effort](slash-commands/effort.md), [llm/reasoning](llm/reasoning.md) |
| `/fast` and other speed tiers | [llm/fast-mode](llm/fast-mode.md) |
| `/persistent` | [llm/persistent-mode](llm/persistent-mode.md) |
| `/fork` | [sessions/fork](sessions/fork.md) |
| `/worktree` | [sessions/worktree](sessions/worktree.md) |
| `/cd` | [sessions/cd](sessions/cd.md) |
| `/diff` | [slash-commands/diff](slash-commands/diff.md) |
| `/goal` | [slash-commands/goal](slash-commands/goal.md) |
| `/login` | [providers/copilot](providers/copilot.md) (the fork), then the provider's own page |
| `/logout` | [providers/logout](providers/logout.md) |
| `/settings` | [config/settings](config/settings.md) |
| `/theme` | [rendering/theme](rendering/theme.md) |
| `/mascot` | [screen/mascot](screen/mascot.md) |
| `/spinner` | [screen/spinner](screen/spinner.md) |
| `/hooks` | [extensions/hooks-menu](extensions/hooks-menu.md) |
| `/skills` | [extensions/skills](extensions/skills.md) |
| `/mcp` | [extensions/mcp](extensions/mcp.md) |
| `/server:prompt`, a prompt an MCP server offers | [extensions/mcp-prompts](extensions/mcp-prompts.md) |
| `/server:skill`, a skill an MCP server offers | [extensions/mcp-skills](extensions/mcp-skills.md), [input/slash-skills](input/slash-skills.md) |
| `/plugins` | [extensions/plugins](extensions/plugins.md) |
| `/donate`, `/sponsor`, `/discord` | [slash-commands/donate](slash-commands/donate.md), [slash-commands/sponsor](slash-commands/sponsor.md), [slash-commands/discord](slash-commands/discord.md) |
| `/secrets` | [slash-commands/secrets](slash-commands/secrets.md) |

## Find the page for a key

| Key | Page |
| --- | --- |
| Esc while a turn runs | [input/interrupt](input/interrupt.md) |
| Esc while a `/recap` is being written | [slash-commands/recap](slash-commands/recap.md) |
| Esc Esc | [input/backtrack](input/backtrack.md) |
| Enter or Tab while a turn runs | [input/queue](input/queue.md) |
| Tab on the dim message in an empty composer | [input/prompt-suggestion](input/prompt-suggestion.md) |
| ↑/↓ from an empty composer | [input/input-history](input/input-history.md) |
| Ctrl+R | [input/history-search](input/history-search.md) |
| Shift+Enter, Ctrl+J | [input/shift-enter](input/shift-enter.md) |
| Ctrl+V | [input/image-paste](input/image-paste.md) |
| `/` and a skill's name | [input/slash-skills](input/slash-skills.md) |
| `@server:uri`, something an MCP server has to read | [extensions/mcp-resources](extensions/mcp-resources.md) |
| `@`, `$`, `?`, `!` | [input/file-search](input/file-search.md), [input/skill-mentions](input/skill-mentions.md), [input/shortcuts](input/shortcuts.md), [input/shell-command](input/shell-command.md) |
| Ctrl+O | [rendering/transcript-navigation](rendering/transcript-navigation.md), [rendering/tool-view-performance](rendering/tool-view-performance.md) |
| Ctrl+D | [context/context](context/context.md) |
| Ctrl+T | [llm/reasoning](llm/reasoning.md) |
| Ctrl+B, ↓ to the shells and the MCP tasks | [tools/background](tools/background.md), [extensions/mcp-tasks](extensions/mcp-tasks.md) |
| Shift+Tab | [tools/permissions](tools/permissions.md) |
| `r`, `f`, `n`, Esc, `q` on *This conversation is open in another app* | [sessions/session-lock](sessions/session-lock.md) |
| Ctrl+O, Ctrl+E, Ctrl+A, Ctrl+T, Ctrl+P, Ctrl+N in the `/resume` picker | [sessions/resume](sessions/resume.md) |
| ↑↓, Enter, **1**/**2**, Esc on *Archive this conversation?* | [sessions/archive](sessions/archive.md) |

## All pages, A–Z

Every page kept its file name when `docs/` was split into folders, so an older
flat path, `docs/<page>.md` — in a released changelog entry or a commit
message — is the page of that name below.

| Page | Folder |
| --- | --- |
| [agent-context-gauge](agents/agent-context-gauge.md) | agents |
| [agent-progress](agents/agent-progress.md) | agents |
| [agent-tool](agents/agent-tool.md) | agents |
| [agent-tools](agents/agent-tools.md) | agents |
| [agent-view-streaming](agents/agent-view-streaming.md) | agents |
| [agents-dir](config/agents-dir.md) | config |
| [antigravity](providers/antigravity.md) | providers |
| [archive](sessions/archive.md) | sessions |
| [ask](tools/ask.md) | tools |
| [async-rewrite](architecture/async-rewrite.md) | architecture |
| [aur](distribution/aur.md) | distribution |
| [background](tools/background.md) | tools |
| [background-compaction](context/background-compaction.md) | context |
| [backtrack](input/backtrack.md) | input |
| [bash-tools](tools/bash-tools.md) | tools |
| [binary-size](performance/binary-size.md) | performance |
| [build-time](performance/build-time.md) | performance |
| [builtin-updates](extensions/builtin-updates.md) | extensions |
| [callback-page](providers/callback-page.md) | providers |
| [cd](sessions/cd.md) | sessions |
| [chatgpt](providers/chatgpt.md) | providers |
| [checkpoint](sessions/checkpoint.md) | sessions |
| [claude](providers/claude.md) | providers |
| [cli](cli/cli.md) | cli |
| [cline](providers/cline.md) | providers |
| [command-name](distribution/command-name.md) | distribution |
| [commands-and-keys](guides/commands-and-keys.md) | guides |
| [compact](context/compact.md) | context |
| [config-review](config/config-review.md) | config |
| [configuration](guides/configuration.md) | guides |
| [connecting-models](guides/connecting-models.md) | guides |
| [context](context/context.md) | context |
| [context-usage](context/context-usage.md) | context |
| [copilot](providers/copilot.md) | providers |
| [copy](slash-commands/copy.md) | slash-commands |
| [credits](credits.md) | (root) |
| [design](architecture/design.md) | architecture |
| [diff](slash-commands/diff.md) | slash-commands |
| [discord](slash-commands/discord.md) | slash-commands |
| [docker](distribution/docker.md) | distribution |
| [donate](slash-commands/donate.md) | slash-commands |
| [dummy-backend](testing/dummy-backend.md) | testing |
| [effort](slash-commands/effort.md) | slash-commands |
| [environment](context/environment.md) | context |
| [everyday-use](guides/everyday-use.md) | guides |
| [export](slash-commands/export.md) | slash-commands |
| [fast-mode](llm/fast-mode.md) | llm |
| [file-search](input/file-search.md) | input |
| [flicker](architecture/flicker.md) | architecture |
| [footer](screen/footer.md) | screen |
| [fork](sessions/fork.md) | sessions |
| [fork-agent](agents/fork-agent.md) | agents |
| [goal](slash-commands/goal.md) | slash-commands |
| [header](screen/header.md) | screen |
| [headless](cli/headless.md) | cli |
| [herdr](cli/herdr.md) | cli |
| [history-persistence](input/history-persistence.md) | input |
| [history-search](input/history-search.md) | input |
| [hooks](extensions/hooks.md) | extensions |
| [hooks-menu](extensions/hooks-menu.md) | extensions |
| [idle-cpu](performance/idle-cpu.md) | performance |
| [image-paste](input/image-paste.md) | input |
| [imagegen](tools/imagegen.md) | tools |
| [images](rendering/images.md) | rendering |
| [init](slash-commands/init.md) | slash-commands |
| [inline-diff](rendering/inline-diff.md) | rendering |
| [input-history](input/input-history.md) | input |
| [input-latency](performance/input-latency.md) | performance |
| [installation](guides/installation.md) | guides |
| [installer-hatching](distribution/installer-hatching.md) | distribution |
| [interactive-shell](tools/interactive-shell.md) | tools |
| [interrupt](input/interrupt.md) | input |
| [links](rendering/links.md) | rendering |
| [llama-cpp](providers/llama-cpp.md) | providers |
| [llm](llm/llm.md) | llm |
| [local-models](providers/local-models.md) | providers |
| [logout](providers/logout.md) | providers |
| [long-lines](rendering/long-lines.md) | rendering |
| [markdown](rendering/markdown.md) | rendering |
| [mascot](screen/mascot.md) | screen |
| [mascot-animation](screen/mascot-animation.md) | screen |
| [mcp](extensions/mcp.md) | extensions |
| [mcp-cli](cli/mcp-cli.md) | cli |
| [mcp-elicitation](extensions/mcp-elicitation.md) | extensions |
| [mcp-prompts](extensions/mcp-prompts.md) | extensions |
| [mcp-resources](extensions/mcp-resources.md) | extensions |
| [mcp-skills](extensions/mcp-skills.md) | extensions |
| [mcp-tasks](extensions/mcp-tasks.md) | extensions |
| [memory](performance/memory.md) | performance |
| [meta](providers/meta.md) | providers |
| [model-cache](llm/model-cache.md) | llm |
| [module-layout](architecture/module-layout.md) | architecture |
| [npm](distribution/npm.md) | distribution |
| [offline](llm/offline.md) | llm |
| [ollama](providers/ollama.md) | providers |
| [overlay-repaint](architecture/overlay-repaint.md) | architecture |
| [parallel-tools](tools/parallel-tools.md) | tools |
| [paste](input/paste.md) | input |
| [per-directory-state](config/per-directory-state.md) | config |
| [permissions](tools/permissions.md) | tools |
| [permissions-and-safety](guides/permissions-and-safety.md) | guides |
| [persistent-mode](llm/persistent-mode.md) | llm |
| [plugins](extensions/plugins.md) | extensions |
| [project-config](config/project-config.md) | config |
| [project-doc](context/project-doc.md) | context |
| [prompt-caching](llm/prompt-caching.md) | llm |
| [prompt-suggestion](input/prompt-suggestion.md) | input |
| [queue](input/queue.md) | input |
| [quickstart](guides/quickstart.md) | guides |
| [reasoning](llm/reasoning.md) | llm |
| [recap](slash-commands/recap.md) | slash-commands |
| [release](distribution/release.md) | distribution |
| [resume](sessions/resume.md) | sessions |
| [rollout-records](sessions/rollout-records.md) | sessions |
| [saving-and-resuming](guides/saving-and-resuming.md) | guides |
| [scratchpad](tools/scratchpad.md) | tools |
| [scripting-and-ci](guides/scripting-and-ci.md) | guides |
| [scrollback-refill](architecture/scrollback-refill.md) | architecture |
| [secrets](slash-commands/secrets.md) | slash-commands |
| [session-lock](sessions/session-lock.md) | sessions |
| [session-model](sessions/session-model.md) | sessions |
| [settings](config/settings.md) | config |
| [shell-command](input/shell-command.md) | input |
| [shift-enter](input/shift-enter.md) | input |
| [shortcuts](input/shortcuts.md) | input |
| [skill-mentions](input/skill-mentions.md) | input |
| [skills](extensions/skills.md) | extensions |
| [slash-skills](input/slash-skills.md) | input |
| [slow-stream](architecture/slow-stream.md) | architecture |
| [smoke](testing/smoke.md) | testing |
| [spinner](screen/spinner.md) | screen |
| [sponsor](slash-commands/sponsor.md) | slash-commands |
| [startup](performance/startup.md) | performance |
| [status-indicator](screen/status-indicator.md) | screen |
| [strip-flow](architecture/strip-flow.md) | architecture |
| [subagents](agents/subagents.md) | agents |
| [system-prompt](context/system-prompt.md) | context |
| [table-streaming](rendering/table-streaming.md) | rendering |
| [task-tools](tools/task-tools.md) | tools |
| [telemetry](distribution/telemetry.md) | distribution |
| [terminal-title](screen/terminal-title.md) | screen |
| [test-time](testing/test-time.md) | testing |
| [text-layout](performance/text-layout.md) | performance |
| [textarea](input/textarea.md) | input |
| [theme](rendering/theme.md) | rendering |
| [thinking-stream](rendering/thinking-stream.md) | rendering |
| [thread-title](screen/thread-title.md) | screen |
| [timestamps](rendering/timestamps.md) | rendering |
| [tips](screen/tips.md) | screen |
| [toast](screen/toast.md) | screen |
| [token-estimate](context/token-estimate.md) | context |
| [tool-groups](tools/tool-groups.md) | tools |
| [tool-pulse](rendering/tool-pulse.md) | rendering |
| [tool-search](tools/tool-search.md) | tools |
| [tool-streaming](tools/tool-streaming.md) | tools |
| [tool-view-performance](rendering/tool-view-performance.md) | rendering |
| [tools](tools/tools.md) | tools |
| [transcript-navigation](rendering/transcript-navigation.md) | rendering |
| [troubleshooting](guides/troubleshooting.md) | guides |
| [tty-detach](tools/tty-detach.md) | tools |
| [tui-design](architecture/tui-design.md) | architecture |
| [ultra](llm/ultra.md) | llm |
| [unfinished-replies](llm/unfinished-replies.md) | llm |
| [update](distribution/update.md) | distribution |
| [updating](guides/updating.md) | guides |
| [usage](slash-commands/usage.md) | slash-commands |
| [user-providers](providers/user-providers.md) | providers |
| [using-hooks](guides/using-hooks.md) | guides |
| [using-mcp-servers](guides/using-mcp-servers.md) | guides |
| [using-plugins](guides/using-plugins.md) | guides |
| [using-skills](guides/using-skills.md) | guides |
| [using-subagents](guides/using-subagents.md) | guides |
| [venice](providers/venice.md) | providers |
| [view-flow](architecture/view-flow.md) | architecture |
| [windows](architecture/windows.md) | architecture |
| [worktree](sessions/worktree.md) | sessions |
| [write-streaming](tools/write-streaming.md) | tools |
| [xai](providers/xai.md) | providers |

## Adding or moving a page

- Put it in the folder whose code it covers, and add a row to that folder's
  `README.md` and to the A–Z table above.
- Cite pages by their repo-root path (`docs/<folder>/<page>.md`) in code
  comments, scripts and other docs, and name the page in the header comment of
  each file it explains.
- A page that no longer matches the code is a bug. When behaviour changes,
  update its page — and [architecture/design.md](architecture/design.md) when
  the change is architectural, and
  [architecture/tui-design.md](architecture/tui-design.md) when it adds or
  changes something pages, cells or bands share.
- A change a user will notice — a command, key, flag, setting, file location,
  sign-in or install step — also updates the guide in [guides/](guides/) that
  tells users about it. Guides are written for people using the app: what to
  type and what they will see, never how the code works, and no page name
  shared with a design note, so a flat `docs/<page>.md` stays unambiguous.
