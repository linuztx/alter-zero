# CLI

How the app is started and where it runs: flags, `--help`, the `[PROMPT]`
shortcut, `--continue` and `--resume`, headless `-p` runs, the `mcp`
subcommand, and the state it reports from inside a herdr pane or a herdr-core
terminal. The flags and subcommands are resolved before the terminal boots
(`tui::startup`), so they are testable over pipes.

| Page | What it covers | Code |
| --- | --- | --- |
| [cli.md](cli.md) | `--help`, `[PROMPT]`, `--continue`, `--resume [id]`, and the exit hint | `src/cli.rs`, `src/tui/startup.rs`, `tests/cli_help.rs` |
| [headless.md](headless.md) | `alter-zero -p`: one prompt, no screen, the answer on stdout | `src/headless.rs`, `src/tui/headless.rs`, `tests/headless.rs` |
| [mcp-cli.md](mcp-cli.md) | `alter-zero mcp add/remove/list/get/add-json` | `src/cli.rs`, `src/tui/mcp_cli.rs`, `tests/mcp_cli.rs` |
| [herdr.md](herdr.md) | Inside a herdr pane the session reports its own state (working, blocked, idle) and how to resume it; in a herdr-core terminal, the same state and the thread title for Herdr Desktop. `herdr install` adds the desktop profile | `src/herdr.rs`, `src/herdr/profile.rs`, `src/tui/herdr.rs`, `tests/herdr_cli.rs` |

Related: `--system-prompt` and `--append-system-prompt` are
[context/system-prompt.md](../context/system-prompt.md); `alter-zero update` is
[distribution/update.md](../distribution/update.md); `alter-zero plugin …` is
[extensions/plugins.md](../extensions/plugins.md).
