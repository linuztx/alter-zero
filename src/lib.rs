//! Inline conversation TUI — library crate.
//!
//! The binary (`main.rs`) is a thin shell around these modules so that all the
//! real logic lives in pure, unit-testable functions. See `docs/architecture/design.md`.
//!
//! - [`agents`]      — the model's `Agent` tool: the subagent roster state and
//!   the registry behind launching, stopping, and chatting with subagents
//!   (pure state + boundary registry; see `docs/agents/agent-tool.md`).
//! - [`announcements`] — the author's announcements and polls: the feed and
//!   what this install reads of it, the `announcements.json` record of what
//!   was seen and answered, an answer's payload, and the two sends the worker
//!   threads call (see `docs/distribution/announcements.md`).
//! - [`app`]         — conversation state and the pure key/stream update logic,
//!   split one module per area (see `docs/architecture/module-layout.md`).
//! - [`ask`]         — the `AskUserQuestion` tool: the question shapes, the
//!   user's decision and its result texts, and the gate the tool thread
//!   blocks on while the modal asks (see `docs/tools/ask.md`).
//! - [`background`]  — background shell processes: the registry behind
//!   `run_in_background`, Ctrl+B, and the ↓ manager (boundary; see
//!   `docs/tools/background.md`).
//! - [`builtins`]    — the built-in skills and agent types on disk, kept
//!   current: the shipped history, the `.alter-zero-builtins.json` record,
//!   and the per-launch plan that replaces an unedited copy, keeps an edited
//!   one and offers it this release's version beside it (pure plan +
//!   boundary executor; see `docs/extensions/builtin-updates.md`).
//! - [`cd`]          — what a typed `/cd` names: home, the directory before, or a
//!   path from the session's own (pure; see `docs/sessions/cd.md`).
//! - [`checkpoint`]  — per-turn working-directory snapshots in an isolated git
//!   store so `/resume` and the Esc-Esc backtrack can reset the code, not just
//!   the transcript (pure mapping + boundary store; see `docs/sessions/checkpoint.md`).
//! - [`cli`]         — the `--continue`/`--resume` argument parse, usage text,
//!   and the exit-hint shape (pure; resolution/printing stay in `main.rs` —
//!   see `docs/cli/cli.md`).
//! - [`clipboard`]   — Ctrl+V image reads and the `/copy` write (arboard, then
//!   the terminal through tmux's buffer or an OSC 52 escape); the copy's
//!   routing and the base64/escape framing are the tested pure core, the rest
//!   is I/O.
//! - [`context`]     — the per-session LLM conversation context: derive the
//!   raw message list a real backend sends (and the Ctrl+D context-debug
//!   view shows) from history. See `docs/context/context.md`.
//! - [`context_usage`] — the `/context` page's pure core: the window broken
//!   into the categories a request carries (system prompt, tools, the
//!   reminder's sections, messages) with each one's parts, and the
//!   provider's usage frames summed (see `docs/context/context-usage.md`).
//! - [`env_paths`]   — the path-valued environment variables, a relative one
//!   read against the directory the run started in, so `/worktree` and `/cd`
//!   move none of them (see `docs/sessions/worktree.md`).
//! - [`file_search`] — the `@` picker's pure primitives (token detection,
//!   fuzzy match, ranking).
//! - [`frame`]       — frame scheduling: coalesce redraw requests, 120 fps cap.
//! - [`frontmatter`] — the `---` YAML frontmatter parse a `SKILL.md` and an
//!   agent definition share: the block split, its scalars, the listing trim
//!   (pure; see `docs/extensions/skills.md`, `docs/agents/subagents.md`).
//! - [`images`]      — inline terminal images: the cell footprint a picture
//!   takes, the per-cell carrier that reserves its rows, and the boundary
//!   store that encodes it for whatever the terminal can draw
//!   (see `docs/rendering/images.md`).
//! - [`highlight`]   — grammar-accurate syntax highlighting for code blocks:
//!   syntect + two_face (~250 TextMate grammars, Catppuccin Mocha theme — codex
//!   parity), driven incrementally per line so it stays prefix-stable.
//! - [`links`]       — clickable links: bare-URL detection, the URL interner,
//!   the per-cell link carrier, and the OSC 8 escape framing that lets a
//!   wrapped URL open whole (see `docs/rendering/links.md`).
//! - [`llm`]         — the real OpenAI-compatible backend: provider config, the
//!   streaming client, the `/v1/models` listing, and the `ReplySource` bridge
//!   (the I/O boundary for a real model; pure cores unit-tested).
//! - [`headless`]    — `alter-zero -p`'s pure core: the output formats, the
//!   prompt a pipe and an argument make together, the run's answer, the
//!   JSON events and result object, and the exit status (the process is
//!   `tui::headless`'s; see `docs/cli/headless.md`).
//! - [`herdr`]       — herdr support: the state this session reports to the
//!   herdr multiplexer pane it runs in — derived from the app, never tracked
//!   — the failed-turn hold, the socket requests, their sequence and the
//!   resume command (pure), plus the worker that writes them over herdr's
//!   socket (see `docs/cli/herdr.md`).
//! - [`hooks`]       — lifecycle hooks: the `hooks.json` format, which
//!   handlers an event selects, the JSON payload each writes to a handler's
//!   stdin and the verdict its stdout is parsed back into (pure; the spawn is
//!   [`llm::hooks`] — see `docs/extensions/hooks.md`).
//! - [`json_text`]   — JSON kept as its text and shared, for what a session
//!   holds all day and seldom reads (see `docs/performance/memory.md`).
//! - [`markdown`]    — the pure block parser for assistant replies: split prose
//!   from fenced code blocks and detect ATX headings (see `docs/rendering/markdown.md`).
//! - [`machine`]     — what the daily ping says of the machine: how this copy
//!   was installed, the terminal's name, WSL, a container or SSH, and the
//!   core and memory bands (pure over the environment and the file texts the
//!   boundary reads; see `docs/distribution/telemetry.md`).
//! - [`mcp`]         — MCP servers' pure model: the `mcp.json` config format,
//!   the `mcp__server__tool` naming contract, the JSON-RPC/SSE protocol
//!   shapes, and the `/mcp` manager's snapshot vocabulary (the I/O client is
//!   [`llm::mcp`]; see `docs/extensions/mcp.md`).
//! - [`paste`]       — paste-burst detection and the large-paste/image
//!   placeholder helpers.
//! - [`permission`]  — tool permission requests: the pure prompt vocabulary
//!   (titles, options, command scopes, session rules) and the gate the backend
//!   thread blocks on while the user decides (see `docs/tools/permissions.md`).
//! - [`project_doc`] — AGENTS.md discovery: codex's project doc collected
//!   root→cwd under a 32 KiB cap and rendered, one `Contents of {path}`
//!   block per file, as the `<system-reminder>`'s instructions section (see
//!   `docs/context/project-doc.md`).
//! - [`prompt_suggestion`] — the message the user is likely to send next:
//!   what one request carries and asks, and how an answer is read (pure; see
//!   `docs/input/prompt-suggestion.md`).
//! - [`pty`]         — the model's interactive shells: the `input` key
//!   notation, the transcript and screen views of a pseudo-terminal's output,
//!   and when a waiting call returns (pure; the processes live in
//!   [`background`] — see `docs/tools/interactive-shell.md`).
//! - [`read_only`]   — the `bash` commands that only read: what one reads (a
//!   search, a file read, a listing — the collapsed tool cell's clauses) and
//!   whether it provably only reads, so auto mode runs it without its
//!   classifier (pure; see `docs/tools/tool-groups.md`).
//! - [`recap`]       — the conversation recap: what one request carries and
//!   asks, how an answer is read, and when one nobody asked for is due (pure;
//!   see `docs/slash-commands/recap.md`).
//! - [`reminder`]    — the `<system-reminder>` the derived context leads
//!   with: the wrapper and its preamble over the sections the project doc,
//!   the skills and the subagent types each render (pure; see
//!   `docs/context/context.md`).
//! - [`scratchpad`]  — the session's own temp layout: the agent's scratchpad
//!   (the directory its system prompt sends every temporary file to) and the
//!   background shells' `tasks` dir beside it (pure; see
//!   `docs/tools/scratchpad.md`).
//! - [`session`]     — the `/resume` rollout-file format: serialize/parse the
//!   JSONL session record, the picker preview + humanized age.
//! - [`settings`]    — the `/settings` menu's pure model: the knob inventory,
//!   each one's value cycle, and the `settings.json` format they persist in
//!   (see `docs/config/settings.md`).
//! - [`skills`]      — the `Skill` tool's pure model: the `SKILL.md`
//!   frontmatter parse, the budgeted listing the model chooses from, the
//!   rendered body a call returns, and the registry the boundary fills
//!   (see `docs/extensions/skills.md`).
//! - [`stream`]      — the backend seam: the `StreamEvent` reply protocol, the
//!   `ReplySource` trait the event loop depends on, and the built-in offline
//!   `DummyAi` whose scripted turns drive the smoke suite (see
//!   `docs/testing/dummy-backend.md`).
//! - [`tasks`]       — the task tools' pure model: the `taskcreate` /
//!   `taskget` / `tasklist` / `taskupdate` store, every result string, and
//!   the shared registry the executor and the loop hold together (see
//!   `docs/tools/task-tools.md`).
//! - [`telemetry`]   — the anonymous daily usage ping's pure half: the
//!   `telemetry.json` format and its install id, the fourteen-field payload,
//!   the once-a-day decision and the environment predicate — plus the one
//!   boundary send the worker thread calls (see `docs/distribution/telemetry.md`).
//! - [`subagents`]   — the `agents/*.md` subagent definitions behind the
//!   `agent` tool's `subagent_type`: the frontmatter parse, the tool
//!   allowlist, the model/system-prompt overrides, the budgeted listing and
//!   the registry the boundary fills (pure; see `docs/agents/subagents.md`).
//! - [`subprocess`]  — the shared detached `sh -c` spawn (setsid binary →
//!   helper re-exec → attached): every shell runner's child is severed from
//!   the controlling terminal so a `/dev/tty` password prompt (`sudo`) fails
//!   fast instead of hijacking the TUI.
//! - [`term`]        — the custom inline viewport (dynamic-height live region;
//!   I/O).
//! - [`textarea`]    — the grapheme-aware editable composer.
//! - [`thread_title`] — the main conversation's title: what one request
//!   carries and asks, how an answer is read, and when a new answer is the
//!   same title (pure; see `docs/screen/thread-title.md`).
//! - [`tips`]        — the spinner tips: the catalog, when a turn's tip
//!   appears and moves on, and the per-user `tips.json` holding the **Show
//!   tips** switch and where the walk left off (pure; see `docs/screen/tips.md`).
//! - [`tokens`]      — token estimates without a tokenizer, and the correction
//!   the provider's usage reports teach them: the vocabulary-free `estimate`
//!   behind `app::count_tokens`, and the `ContextMeter` the context gauge
//!   reads (pure; see `docs/context/token-estimate.md`).
//! - [`trust`]       — what the user trusted to run: the hooks of their own
//!   and their projects' `hooks.json` and each project's MCP servers — the
//!   `trust.json` format, a hook's identity, new-or-changed classification,
//!   and the record cores the startup review writes through (pure; see
//!   `docs/config/config-review.md`).
//! - [`ui`]          — pure rendering helpers (word-wrap, message lines, live
//!   region), split one module per area with every styling constant in
//!   `ui::theme` (see `docs/architecture/module-layout.md`).
//! - [`update`]      — the once-a-day update check: the `update.json` format,
//!   the version ordering, the tag read off GitHub's redirect, the card's
//!   text (pure; see `docs/distribution/update.md`).
//! - [`wake`]        — what a waiting thread sleeps on instead of polling: its
//!   own `Bell`, woken through the `Wakes` of whatever it waits for — an
//!   agent settling, the Ctrl+B latch, a cancel (see
//!   `docs/performance/idle-cpu.md`).
//! - [`worktree`]    — `/worktree`'s pure core: the repository's checkouts
//!   as `git worktree list --porcelain` reports them (the git runs are the
//!   boundary's; see `docs/sessions/worktree.md`).

/// The product's own name — what the agent is called wherever the app speaks
/// about itself to the user: the startup banner's title
/// (`ui::theme::HEADER_NAME`) and the `AskUserQuestion` cell's headline
/// (`ask::ANSWERED_HEADLINE`, `docs/tools/ask.md`). One place, because a name that
/// lives in several literals is a name that ends up disagreeing with itself —
/// the ported reference's `User answered Claude's questions:` being exactly
/// that bug.
pub const APP_NAME: &str = "Alter Zero";

pub mod agents;
pub mod announcements;
pub mod app;
pub mod ask;
pub mod background;
pub mod builtins;
pub mod cd;
pub mod checkpoint;
pub mod cli;
pub mod clipboard;
mod columns;
pub mod compaction;
pub mod context;
pub mod context_usage;
pub mod env_paths;
pub mod file_search;
pub mod frame;
pub mod frontmatter;
pub mod git_diff;
pub mod goal;
pub mod headless;
pub mod herdr;
pub mod highlight;
pub mod history;
pub mod hooks;
pub mod images;
pub mod json_text;
pub mod links;
pub mod llm;
pub mod machine;
pub mod markdown;
pub mod mcp;
pub mod paste;
pub mod permission;
pub mod plugins;
pub mod project_doc;
pub mod prompt_suggestion;
pub mod pty;
pub mod read_only;
pub mod recap;
pub mod reminder;
pub mod scratchpad;
pub mod secrets;
pub mod session;
pub mod settings;
pub mod skills;
pub mod steer;
pub mod stream;
pub mod subagents;
pub mod subprocess;
pub mod tasks;
pub mod telemetry;
pub mod term;
pub mod terminal_title;
pub mod textarea;
pub mod thread_title;
pub mod tips;
pub mod tokens;
pub mod trust;
pub mod ui;
pub mod update;
pub mod wake;
pub mod worktree;
