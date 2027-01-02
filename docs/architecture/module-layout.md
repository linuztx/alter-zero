# Module layout: `app/`, `ui/`, `tui/`, and `stream/`

`app.rs` and `ui.rs` were the two files everything grew into. By the time they
were split they held 13,872 and 17,665 lines — one 4,038-line `impl App`, two
test modules of 7,548 and 9,688 lines, and every renderer in the program side by
side. Both are now directories of per-area modules.

The split is **pure code motion**. Every item kept its body, its doc comment and
its position relative to its neighbours; the only edits were the module headers,
the imports, and widening the visibility of items that are now reached across a
module boundary. The public API is unchanged: each `mod.rs` re-exports its areas
by name, so every `crate::app::X` and `ui::y(…)` path still resolves exactly as
before, and `term.rs` did not change at all.

`main.rs` was the third such file — 5,304 lines, one 2,058-line `run()` — and it
is now `src/main.rs` (77 lines) plus `src/tui/`, 20 area modules built on the
same pattern. That split needed one thing the other two did not: the loop's state
had to become a struct before the code could move. See
[`src/tui/` — the terminal shell](#srctui--the-terminal-shell).

`stream.rs` was the fourth — 2,459 lines, of which the backend *seam* every real
model implements was about 250 and the offline demo backend was 1,100. See
[`src/stream/` — the backend seam](#srcstream--the-backend-seam).

## Where things live

| Module | Holds |
| --- | --- |
| `src/env_paths.rs` | The path-valued environment variables, read through `var`: a relative one against the directory the run started in, which `anchor` pins after `-C`, so a `/worktree` or `/cd` switch moves none of them (`docs/sessions/worktree.md`). |
| `src/subprocess/output.rs` | Reading a command's output on threads that end with the command, whoever else has it open, and taking what is left at its exit (`docs/tools/bash-tools.md`). |
| `src/subprocess/windows.rs` | Captured PowerShell and Job Object ownership on Windows (`docs/architecture/windows.md`). |
| `src/json_text.rs` | `JsonText`: JSON kept as its text, which every copy shares, and built as a `Value` only while it is read (`docs/performance/memory.md` *An MCP server's tools*). |
| `src/columns.rs` | `cols`, the terminal columns a string is painted into, and `expand_tabs`, a tab as it is drawn (`docs/rendering/table-streaming.md` *What is measured is what is painted*). |
| `src/goal.rs` | The conversation goal, its status, usage and continuation prompt (`docs/slash-commands/goal.md`). |
| `src/persistent.rs` | What a conversation is told about persistent mode: the instructions, the model's own or this app's, the deadline each turn is given and what renews it, and the note that takes them back (`docs/llm/persistent-mode.md`). |
| `src/ultra.rs` | What a conversation is told at a ChatGPT model's `ultra`: to hand work to subagents unasked, and the line that takes it back (`docs/llm/ultra.md`). |
| `src/mode_notes.rs` | The two modes a conversation is told of by a note, persistent mode and `ultra`: the labels, which note an item is, what it was last told of each, and the deadline it works to (`docs/llm/persistent-mode.md` *What the model is told*). |
| `src/llm/device.rs` | Shared OAuth device-code grant, secure links, polling and cancellation for xAI and Meta Muse (`docs/providers/xai.md`, `docs/providers/meta.md`). |
| `src/llm/goal.rs` | The main agent's goal tool definitions and requests to the session (`docs/slash-commands/goal.md`). |
| `src/llm/sleep.rs` | The `sleep` tool a turn in persistent mode waits with: its spec, the wait on one bell and what ends it, the answer with the time in it (`docs/llm/persistent-mode.md` *Waiting*). |
| `src/llm/current_time.rs` | The `current_time` tool such a turn reads the clock with: its spec and its answer (`docs/llm/persistent-mode.md` *The time*). |
| `src/llm/send_message.rs` | The `send_message_to_user_async` tool such a turn tells the user something with and works on: its spec, the message its cell is, and what the model is told of a message the user had written before they saw it (`docs/llm/persistent-mode.md` *Telling the user*). |
| `src/llm/left_behind.rs` | What a `bash` command's words start and leave behind: a job with `&` that nothing in it sees to, output sent through a `>(…)` (`docs/tools/bash-tools.md`). |
| `src/term/` | The inline viewport's parts: `anchor` (the banner while its mascot moves, `docs/screen/mascot-animation.md`), `backlog` (what a rebuilt screen still owes the scrollback, `docs/architecture/scrollback-refill.md`), `cells` (painted cells as escapes, `docs/performance/input-latency.md`), `moves` (the rows a frame has the terminal shift, and what they show after it, `docs/architecture/flicker.md`), `output` (a frame in one write, `docs/performance/input-latency.md`), `query` (the startup read, `docs/rendering/images.md`), `ssh` (the connection a terminal over ssh is behind, and whether it is full, `docs/architecture/scrollback-refill.md`), and the tests' terminal emulator, `rig`. |
| `src/terminal_title.rs` | Terminal title modes, safe project and thread labels, and the save, update and restore escapes (`docs/screen/terminal-title.md`). |
| `src/terminal_title/tests.rs` | Title text, control filtering, mode changes and exact escape bytes (`docs/screen/terminal-title.md`). |
| `src/thread_title.rs` | The thread title's pure core: the request's window and escaping, the prompt, the lenient parse of `{"title": …}`, the cleaning an answer and a restored title go through, and `same_title` (`docs/screen/thread-title.md`). |
| `src/recap.rs` | The conversation recap's pure core: the newest exchanges cut to one request's budget, the prompt, the lenient parse of `{"summary": …, "next_action": …}`, when a conversation is worth recapping unasked, and `AwayTimer`, how long its user has been away (`docs/slash-commands/recap.md`). |
| `src/prompt_suggestion.rs` | The prompt suggestion's pure core: one request over the end of the conversation (the recap's `Conversation`, in a smaller frame), the prompt, and the parse of `{"suggestion": …}` with what is turned down (`docs/input/prompt-suggestion.md`). |
| `src/llm/llamacpp.rs` | What llama.cpp's `llama-server` says of its models: a record's name, window and whether it can chat, which props to ask for, and the thinking levels a chat template takes (`docs/providers/llama-cpp.md`). |
| `src/llm/meta.rs` | Meta's Muse subscription sign-in and key exchange, chat models, context windows, thinking levels and output limits (`docs/providers/meta.md`). |
| `src/llm/classifier.rs` | Auto mode's classifier (`docs/tools/permissions.md`): the request that quotes the action under review, the strict read of its verdict, the retries and the repair turn, and `SafetyClassifier`, bound to the session's provider. |
| `src/llm/classifier/context.rs` | What the classifier is told happened before the action it judges (`docs/tools/permissions.md` *The session so far*): `ClassifierContext`, derived from the history, with whose words each line is and how each action went; and `ClassifierLog`, the one the boundary shares with every backend it builds, which also counts the blocks in a row. |
| `src/llm/classifier/excerpt.rs` | Quoting a text in the classifier's request, and cutting it to its share of the room and saying so (`docs/tools/permissions.md` *The action is quoted*). |
| `src/llm/classifier/scripts.rs` | The scripts a command runs, read from disk and cut to what the classifier is shown (`docs/tools/permissions.md` *What a command runs*). |
| `src/llm/thread_title.rs` | The thread title's model call — `ThreadTitler`, its config and retries beside the classifier's — and `PromptClearance`, the wait on a turn's opening hooks before its prompt may be titled (`docs/screen/thread-title.md`). |
| `src/llm/recap.rs` | The recap's model call — `RecapWriter`, built for one request on the session's own model at its default thinking level, the retries it shares with the classifier, and the cap an answer that runs on is stopped at (`docs/slash-commands/recap.md`) — with the config (`conversation_config`) and the hang-up (`stream_within`) the prompt suggestion's call shares. |
| `src/llm/prompt_suggestion.rs` | The prompt suggestion's model call — `SuggestionWriter`, built for one request on the session's model or the one `ALTER_ZERO_PROMPT_SUGGESTION_MODEL` names (`docs/input/prompt-suggestion.md`). |
| `src/llm/tool_search.rs` | Tool search's pure core: the deferred tools' catalog, the `toolsearch` query (`select:`, keywords ranked by BM25, `+word`), the reminder's listing, its budget and its reading back for `/context` (`listed_groups`), the threshold past which MCP tools defer, the `toolsearch` and `toolcall` specs and the `toolcall` unwrap, the tools an agent's context already holds, which a search doesn't load again (`LoadedTools`), and native loading's pure half: which wires load a deferred tool themselves (`native_wire`), the built-in companion families that defer there (`FAMILIES`, `defer_companions`), the level a refusal steps down to, and what each result loads, derived from the conversation at render time (`NativeRender`) (`docs/tools/tool-search.md`). |
| `src/llm/fast_mode.rs` | Fast mode on the Messages API: the models that have it, the field and the beta its request carries, what a refused one means, and the `Lane` a refusal pauses or closes for every client of the session (`docs/llm/fast-mode.md`). |
| `src/wake.rs` | What a waiting thread sleeps on instead of polling: its own `Bell`, and the `Wakes` a source (the agent registry, the Ctrl+B latch, a cancel token) wakes when it changes (`docs/performance/idle-cpu.md`). |
| `src/worktree.rs` | `/worktree`'s pure core: the repository's checkouts as `git worktree list --porcelain` reports them (`docs/sessions/worktree.md`). |
| `src/cd.rs` | `/cd`'s pure core: the argument in a draft, the directories a typed path can mean — `~`, `-`, a relative path, one in quotes or with escapes — and those it can go on to (`docs/sessions/cd.md`). |
| `src/herdr.rs` | herdr's pure half and its socket worker: where the session reports (`host`: a herdr pane or a herdr-core terminal), what it is doing (`activity`), what herdr is told (`Tracker`), herdr-core's OSC 7501 status (`Escapes`), and the `Reporter` thread that writes the socket's requests (`docs/cli/herdr.md`). |
| `src/herdr/profile.rs` | Automatic Herdr Desktop program registration and the bundled Crest SVG (`docs/cli/herdr.md`). |

### `src/app/` — conversation state and the pure update logic

`mod.rs` keeps the `App` struct itself. That is deliberate: a struct's private
fields are visible to the module that defines it *and all its descendants*, so
leaving `App` in `mod.rs` lets every submodule — and the whole test tree — keep
the direct field access it had when this was one file. No field had to be
widened for the split.

| Module | Holds |
|--------|-------|
| `mod.rs` | The `App` struct, its core message/toast/clock methods, and the facade (`mod` + `pub use`). |
| `types.rs` | `Role`, `Message`, `HistoryItem`, `View`, `Toast`, `SessionInfo` — the shared vocabulary. Types that belong to one feature live with it instead: `ToolCall` in `tools.rs`, `Compaction` in `compact.rs`, `StreamError`/`InterruptedTurn` in `turn.rs`. |
| `status.rs` | `TurnStatus`, `TurnSummary`, `TokenArrow`, `RetryInfo` and the token tally the spinner line renders. |
| `action.rs` | `Action`: what a key press asks the loop to do. |
| `keys.rs` | `on_key` (dispatch by `View`) and the conversation view's key map. |
| `composer.rs` | Where a paste goes and its placeholders (`docs/input/paste.md`), Ctrl+V image attachments, the `!` shell mode, the draft an open modal keeps. |
| `commands.rs` | The `COMMANDS` registry, the rows of the skills a user may start (`docs/input/slash-skills.md`) and of MCP servers' prompts, the `/token` filter, running the highlighted command and `/goal` argument completion. |
| `file_picker.rs` | The `@` picker's query round-trip and path insertion. |
| `goal.rs` | `/goal` commands, the editor, confirmations, accounting and turn decisions (`docs/slash-commands/goal.md`). |
| `skill_picker.rs` | The `$` skill picker's query and the Tab/Enter accept that completes a mention in place (`docs/input/skill-mentions.md`). |
| `input_history.rs` | `InputHistory` (↑/↓ recall) and `HistorySearch` (Ctrl+R). |
| `queue.rs` | `QueuedTurn`, the mid-turn queue, and the messages handed to the running turn (`docs/input/queue.md`). |
| `tools.rs` | The tool-call batch queue, how a call resolves, and `PathDisplay` — the cwd-relative / `~`-relative / absolute rule a file tool's path is *shown* by (`docs/tools/tools.md` *Path display*), injected at the boundary. |
| `drafts.rs` | The calls a round is still **generating**: `ArgsScanner` (streamed JSON arguments decoded as they arrive), `ToolDraft` and `ToolDrafts` — the lifecycle a `write` previews by while its file streams into its cell (`docs/tools/write-streaming.md`). |
| `turn.rs` | Turn lifecycle: begin/stream/interrupt/finish, the status tally, the summary. |
| `compact.rs` | `/compact`, auto-compaction, and the context gauge. |
| `backtrack.rs` | The Esc-Esc backtrack. |
| `views.rs` | The Ctrl+O and Ctrl+D overlays' state, and the pager moves the `/resume` preview shares. |
| `diff.rs` | The `/diff` Git review's state and keyboard navigation (`docs/slash-commands/diff.md`). |
| `resume.rs` | The `/resume` picker. |
| `model_picker.rs` | The inline `/model` picker. |
| `login.rs` | The inline `/login` onboarding and `/logout` picker and confirmation. |
| `settings.rs` | The inline `/settings` menu: its search and selection, the rows derived from the live session, and the changes ←/→ and Enter/Space make (`docs/config/settings.md`). |
| `hooks_menu.rs` | The `/hooks` browser's level stack and key map (`docs/extensions/hooks-menu.md`). |
| `skills_menu.rs` | The `/skills` menu — `/settings`' twin over the discovered skills, each turned on or off (`docs/extensions/skills.md`). |
| `mcp_menu.rs` | The `/mcp` manager's page walk (servers → server → tools → tool, and the same two pages for its resources, prompts and skills: `McpOffer`), its auth page and client form (`docs/extensions/mcp.md`). |
| `mcp_prompts.rs` | MCP servers' prompts as `/server:prompt` commands: running one with its arguments, the band that names them, every refusal, the loading state and the note its text is recorded as (`docs/extensions/mcp-prompts.md`). |
| `config_review.rs` | The startup review that asks about hooks and project MCP servers before they run (`docs/config/config-review.md`). |
| `open_elsewhere.rs` | The open-elsewhere notice's state and key map. A conversation another alter-zero holds is shown read-only: `r` retries, `f` forks, `n` starts a new one, Esc picks another, `q` quits, and a held `[PROMPT]` waits in the composer (`docs/sessions/session-lock.md`). |
| `look.rs` | The per-directory persistence the two looks share: the `Look` trait and `LookFile<T>` — the `mascot.json`/`spinner.json` format, `config.json`'s last-and-pinned rule (`docs/config/per-directory-state.md`). |
| `mascot.rs` | The banner-mascot catalog (with its `Look` impl, the `mascot` key), the `/mascot` picker's state (`docs/screen/mascot.md`). |
| `mascot_motion.rs` | The mascots' idle animation: each one's frames and clips, the timeline as a pure function of a seed and a clock (`Mascot::pose`, `pose_holds`), and the session's side — whether the banner is still an empty conversation's, its pose now, when the next frame is due (`docs/screen/mascot-animation.md`). Its one child, `mascot_motion/packed.rs`, is the frame tables as the binary keeps them: each mascot's moves, written as tables of references, folded at compile time into integers with no address in them (`build`, `Packed`), read through a `Table` and played as a `Reel`. |
| `spinner.rs` | The status spinner-style catalog (with its `Look` impl, the `spinner` key), the `/spinner` picker's state (`docs/screen/spinner.md`). |
| `theme.rs` | The colour-theme catalog, the `/theme` picker's state, the `theme.json` format (`docs/rendering/theme.md`). |
| `donate.rs` | The donation-address catalog and the read-only `/donate` page's state (`docs/slash-commands/donate.md`). |
| `sponsor.rs` | The sponsor catalog and the read-only `/sponsor` page's state (`docs/slash-commands/sponsor.md`). |
| `discord.rs` | The Discord invite, the read-only `/discord` page's state, and its keys (`docs/slash-commands/discord.md`). |
| `export.rs` | The `/export` page's state, its two targets, and the `conversation-YYYY-MM-DD-HHMMSS.txt` file name (`docs/slash-commands/export.md`). |
| `archive.rs` | The `/archive` confirmation's state, its two answers and key grammar, the notices, and the wipe once the loop has moved the file (`docs/sessions/archive.md`). |
| `worktree.rs` | The `/worktree` page's state: its screens, the menu's choices and a checkout's actions with what stops each, the key map, the git runs it asks the loop for and their answers, each matched to its round, and the switch it ends in (`docs/sessions/worktree.md`). |
| `cd.rs` | `/cd` in the composer: what choosing its row does, the band listing directories under its path, what it waits for, how long a command sent stands, and the draft it keeps until the loop has moved (`docs/sessions/cd.md`). |
| `effort.rs` | The `/effort` slider's state — the mode its knob is on, the stops derived from the model's thinking ladder — its key grammar, and the toast a thinking mode change confirms with (`docs/slash-commands/effort.md`). |
| `persistent.rs` | `/persistent`: the switch, its palette row and toast (`docs/llm/persistent-mode.md`). |
| `mode_notes.rs` | The notes a turn opens with about the modes its conversation is in, persistent mode and a ChatGPT model's `ultra`: said once, put back behind a summary, gone with an undone message (`docs/llm/persistent-mode.md`, `docs/llm/ultra.md`). |
| `context_usage.rs` | The `/context` page's state — the counted breakdown, its signature, the highlight that follows the largest category until moved — the injected tool sets, the provider's last frame and the since-launch ledger (`docs/context/context-usage.md`). The counting itself is the top-level `crate::context_usage`. |
| `secrets.rs` | The `/secrets` page's state — the list, the three-field form with its masked value — and its key grammar, plus the redaction of what the user types (`set_secret_redactor`, `redact_typed`) (`docs/slash-commands/secrets.md`). |
| `plugins_menu.rs` | The `/plugins` page's state — the boundary-injected catalog, the tabs (every plugin, the installed ones, one per marketplace, and the add tab), the list's search, a page per plugin, the add page's field, the confirmation — every operation a typed `PluginOp` the boundary runs under a round, and its keys (`docs/extensions/plugins.md`). The store and the catalog themselves are the top-level `crate::plugins`. |
| `usage.rs` | The `/usage` page's state — a section per signed-in subscription, the rounds of reads every result is matched to, the reports kept across opens, the minute refresh's due check, the injected clock and local offset, its keys (`docs/slash-commands/usage.md`). The reports themselves are `crate::llm::usage`. |
| `permission.rs` | The inline tool-permission prompt: the stashed draft, the option/amend key map (`docs/tools/permissions.md`). |
| `ask.rs` | The inline `AskUserQuestion` modal: the tab/row state, answers under construction, the Other/notes entries, the queue against the permission prompt (`docs/tools/ask.md`). |
| `tasks.rs` | The task tools' hidden `HistoryItem::TaskCall` record, the live checklist snapshot, and the restores that keep both in step with every rewind (`docs/tools/task-tools.md`). |
| `elicit.rs` | A question an MCP server asks: the form's or the page's draft, what its keys do, what each field takes, and its place in the queue of the modals (`docs/extensions/mcp-elicitation.md`). |
| `background.rs` | Background shells and MCP servers' tasks (`BgKind`), and the ↓ manager band (`docs/tools/background.md`, `docs/extensions/mcp-tasks.md`). |
| `agent.rs` | The `Agent` tool's roster, groups, and notices. |
| `reasoning.rs` | The thinking stream: the live reasoning buffer, the `Reasoning` cell it settles into, and the provider's reasoning-token snap (`docs/rendering/thinking-stream.md`). |
| `tool_group.rs` | Collapsed tool groups: which calls join one — reads, shell commands, session steps, scratchpad edits, MCP calls (`group_kind`, `is_group_member`) — how far one runs through the history (`group_run`), what it counts (`group_counts`, a failed command once, the MCP servers each once), the headline a described command lends it (`group_description`, `App::group_headline`), and the open group the commit path holds (`place_resolved_tool`, `close_tool_group`) (`docs/tools/tool-groups.md`). |
| `tips.rs` | The spinner tip's walk: the cursor the boundary seeds from `tips.json`, the draw `set_status_times` runs, and what hides the row (`docs/screen/tips.md`). The catalog and the file format are the top-level `crate::tips`. |
| `thread_title.rs` | The conversation's title: the request after a message, the round and epoch an answer must match to apply, the recapitalized answer that keeps it, the withdrawal when a message is taken back, and the title a rollout records and a resume restores (`docs/screen/thread-title.md`). |
| `recap.rs` | The conversation recap on `App`: the one request being written with its round and epoch, whether one nobody asked for is wanted, `/recap`'s refusals, and what lands (`docs/slash-commands/recap.md`). |
| `prompt_suggestion.rs` | The prompt suggestion on `App`: when one is due after a turn, whose answer lands, when the empty box shows it, Tab, and the undo that brings it back (`docs/input/prompt-suggestion.md`). |

### `src/ui/` — pure rendering

| Module | Holds |
|--------|-------|
| `mod.rs` | The crate imports and the facade (`mod` + `pub use`). |
| `theme.rs` | **Every** styling and live-region-geometry constant. |
| `wrap.rs` | `cols` and the wrapping/truncating primitives. |
| `layout.rs` | `live_height`, `repin` (plus `region_is_modal` — the predicate `term.rs` reads to note a permission prompt's one-way scrolls for its close's purge rebuild, `docs/tools/permissions.md`), `cursor_position`/`cursor_visible` (where the hardware cursor rests, and whether the frame shows one at all), `input_box` — the geometry policy `term.rs` acts on. |
| `assistant.rs` | The markdown/code renderer (`AssistantRenderer`, `assistant_lines`). |
| `inline.rs` | Inline-span rendering: `**bold**`, `` `code` ``, links, and the wrap that keeps spans intact across a row. |
| `table.rs` | GFM table sizing, borders, and the narrow-terminal record fallback. |
| `message.rs` | Rendering one committed message, plus the `/compact` marker cell. |
| `conversation.rs` | The whole-history walk, and the steps it takes, which a purge rebuild (resize, `/clear`, a rewind) renders newest first. |
| `scrollback.rs` | `repaint_screen`: a purge rebuild's newest rows, and the jobs that render the ones above them for the scrollback (`docs/architecture/scrollback-refill.md`). |
| `tool.rs` | Tool cells: the `● name(args)` header, the `⎿` output block, a running command's live tail. |
| `hook_cell.rs` | The hook-run cell: `● Ran 1 Stop hook` collapsed inline, each hook that ran expanded in Ctrl+O (`docs/extensions/hooks.md`). |
| `prompt_cell.rs` | An MCP prompt's rows: `● Loading prompt from …` in the strip, `Loaded prompt · N lines` inline, the whole text in Ctrl+O (`docs/extensions/mcp-prompts.md`). Its strip row is built by `under_way_line`, which a recap's and a slow `/cd`'s are too, each with one fact in parentheses behind its name. |
| `recap_cell.rs` | A recap's cell: `● Recap · 4s` over the summary, dim and italic, and the next step behind an accent `Next:` (`docs/slash-commands/recap.md`). |
| `file_cell.rs` | The `read`/`write`/`edit` numbered-diff cell. |
| `tool_group.rs` | The collapsed group's two looks — the live `● Reading 2 files…` cell (or a described command's own description) with its `⎿` hint (a path, a command, a session step, an MCP call as its prompt names it) and its tail, and the settled dim `Ran 1 shell command, called Deepwiki, read 2 files` line a closed group commits (`docs/tools/tool-groups.md`). |
| `inline_diff.rs` | Character-level refinement of a diff cell's `-`/`+` pairs — which bytes of a line actually changed (`docs/rendering/inline-diff.md`). |
| `image.rs` | The rows a picture reserves under a cell — the pure half of the inline images (`docs/rendering/images.md`). |
| `status.rs` | The status line (the spinner in front, the shimmering verb, the tally) and the `Done for Ns` summary behind its mark — the amber spinner, `Waiting for internet…` verb and `offline for` clause included (`docs/llm/offline.md`). |
| `spinner.rs` | The status line's spinner styles as they are drawn: the braille track and the block bars they share, the one rule of light, a function a style (`docs/screen/spinner.md`). |
| `offline.rs` | The lost-connection row under the status line — the ripple, the host, the attempt count (`docs/llm/offline.md`); `layout.rs`'s `hang_rows` sums it with the checklist's and the tip's. |
| `tips.rs` | The spinner tip's `⎿  Tip: …` row under the status line (`docs/screen/tips.md`); `layout.rs`'s `hang_rows` sums it with the checklist's. |
| `tasks.rs` | The task tools' live checklist — hanging off the status line in a turn, above the composer at rest (`docs/tools/task-tools.md`). |
| `compaction_row.rs` | The row that hangs off the status line while a summary is written in the background (`docs/context/background-compaction.md`). |
| `agent.rs` | Subagent trees, cells, and the footer roster. |
| `menu.rs` | The palette / prompt-argument / `@` picker / `?` shortcuts bands. |
| `footer.rs` | The footer's two rows — the model row with its context gauge over the workspace row with the branch and the mode (`docs/screen/footer.md`) — what takes the model row's place, the toast, and the queued rows. |
| `meter.rs` | A share as the screen shows it — a whole percent and a bar's filled cells — one rule for `/usage`'s limits, `/context`'s cache line and the footer's gauge. |
| `header.rs` | The startup banner — the gradient mascot beside the metadata column (`docs/screen/mascot.md`) — at rest for everything committed, and in the mascot's current pose, sweep of light included, for the live block the boundary repaints (`docs/screen/mascot-animation.md`). |
| `mascot_view.rs` | The inline `/mascot` picker with its live, moving banner preview (`docs/screen/mascot.md`). |
| `spinner_view.rs` | The inline `/spinner` picker — live spinner rows over a sample status-line preview (`docs/screen/spinner.md`). |
| `palette.rs` | The per-theme colour tables and the ambient active theme every renderer reads (`docs/rendering/theme.md`). |
| `theme_view.rs` | The inline `/theme` picker — swatch rows in the picker family's shape with a real-cell preview in the highlighted theme beside them (under them on a narrow terminal) (`docs/rendering/theme.md`). |
| `donate_view.rs` | The read-only `/donate` page — a gradient title over each address's labelled rounded box (`docs/slash-commands/donate.md`). |
| `sponsor_view.rs` | The read-only `/sponsor` page — `/donate`'s frame over the sponsor link and the contact address (`docs/slash-commands/sponsor.md`). |
| `discord_view.rs` | The read-only `/discord` page — `/sponsor`'s frame over the one invite (`docs/slash-commands/discord.md`). |
| `export_view.rs` | The read-only `/export` page — two target rows over the highlighted one's description — and `export_text`, the transcript as plain text (`docs/slash-commands/export.md`). |
| `archive_view.rs` | The `/archive` confirmation — the question, the warning derived from the turn state, the two answers over the highlighted one's description (`docs/sessions/archive.md`). |
| `goal_view.rs` | The goal replacement and resume confirmations (`docs/slash-commands/goal.md`). |
| `worktree_view.rs` | The `/worktree` page — the menu, the checkout list over the highlighted one's details, a checkout's actions, the removal's question, the waits between — and its shedding ladder (`docs/sessions/worktree.md`). |
| `effort_view.rs` | The `/effort` slider — the gradient track filled up to the knob, each level named under its stop, the default tagged, the knob's level described — and its shedding ladder (`docs/slash-commands/effort.md`). |
| `context_usage_view.rs` | The read-only `/context` page — the window bar, the legend with the highlighted category's parts beside or under it, the provider's usage rows and cache meter, and its shedding ladder (`docs/context/context-usage.md`). |
| `secrets_view.rs` | The `/secrets` page — the names, with the highlighted secret's placeholder, fixed mask and context beside them; the form, its value masked in the builder — and the form's caret seat (`docs/slash-commands/secrets.md`). |
| `plugins_view.rs` | The `/plugins` page — the list a search-line picker in `/settings`' groups under the ask modal's chip strip of tabs, the highlighted row described beside it, with its shedding ladder; a plugin's page the `/mcp` server page's twin (its field rows, borrowed); the add page's field with its caret; the confirmation; the job line (`docs/extensions/plugins.md`). |
| `usage_view.rs` | The read-only `/usage` page — a section per subscription, one bar length for the page's meters, `limit reached`, the reset countdowns and local times and what a narrow row gives up, the highlighted subscription's link, the freshness, and its shedding ladder (`docs/slash-commands/usage.md`). |
| `settings_view.rs` | The inline `/settings` menu (`docs/config/settings.md`). |
| `skills_view.rs` | The inline `/skills` menu (`docs/extensions/skills.md`). |
| `hooks_view.rs` | The `/hooks` browser's framed page, built line by line (`docs/extensions/hooks-menu.md`). |
| `mcp_view.rs` | The `/mcp` manager's framed pages (`docs/extensions/mcp.md`). |
| `config_review_view.rs` | The startup review's checkbox pages (`docs/config/config-review.md`). |
| `open_elsewhere_view.rs` | The open-elsewhere notice's framed page (the `🔒` title with `r to retry` flush right, the message, the key hint) and its shed ladder, so it never flows (`docs/sessions/session-lock.md`). |
| `view_flow.rs` | The bottom anchor and the scrollback flow for a framed page taller than its region (`docs/architecture/view-flow.md`). |
| `live.rs` | `render_live` — the streaming strip, the box, the band; the box's top-rule label, an agent view's name or the conversation's title (`composer_rule_label`, `docs/screen/thread-title.md`). |
| `strip_floor.rs` | `StripFloor` — how tall the strip stood on the last frame, and so the rows it keeps open while a turn runs for the next cell to land on, until nothing has for 250 ms, or 1 s while the model is writing it (`docs/architecture/slow-stream.md`). |
| `blink.rs` | `BulletBlink` — which live cells were blinking on the last frame, and so when the blink starts over, lit, for one that has just opened (`docs/rendering/tool-pulse.md`). |
| `animation.rs` | `animation_frame_in` — when the live region next changes with the clock alone, the frame the draw tick re-arms: the status cadence, a bullet's blink edge, a counter's next turn, a list's age reading older, or none for a still screen (`docs/performance/idle-cpu.md`). |
| `transcript.rs` | The Ctrl+O overlay and `TranscriptCache`: the transcript's entries, the header pinned over a window inside a cell, and the chrome both overlays share (`overlay_header`, `view_title`; `docs/rendering/transcript-navigation.md`); `SessionTranscript`, a saved session's transcript for the `/resume` preview (`docs/sessions/resume.md`). |
| `cached_lines.rs` | Compact storage for the transcript's already-rendered rows — one text slab, interned styles (`docs/rendering/tool-view-performance.md`). |
| `classifier_view.rs` | The Ctrl+D view's classifier page body (`docs/tools/permissions.md`). |
| `context_view.rs` | The Ctrl+D context-debug overlay. |
| `diff_view.rs` | The `/diff` workbench: a file navigator beside a numbered unified patch (`docs/slash-commands/diff.md`). |
| `model_view.rs` | The inline `/model` picker, and the kit every page is built from: the header, search line, window, detail, hint and shedding ladder, and `StatusListPage`, the one list `/skills`, `/settings`, `/login` and `/logout` show (`docs/architecture/view-flow.md`). |
| `login_view.rs` | The `/login` flow's pages — its two questions, its three lists, the sign-in, key and server pages — and `/logout`'s list and confirmation (`docs/llm/llm.md`, `docs/providers/copilot.md`, `docs/providers/logout.md`). |
| `resume_view.rs`, `background_view.rs` | The session picker and the manager band. |
| `permission_view.rs` | The tool-permission modal (`docs/tools/permissions.md`). |
| `ask_view.rs` | The `AskUserQuestion` modal: the chip strip, option pages, preview panel, review page (`docs/tools/ask.md`). |
| `elicit_view.rs` | An MCP server's question, built from the ask modal's parts (`docs/extensions/mcp-elicitation.md`). |
| `reasoning.rs` | The thinking stream's cells: the live `● Thinking…` block, the collapsed `Thought for …` line, and its Ctrl+O expansion (`docs/rendering/thinking-stream.md`). |
| `stream_render.rs` | `StreamRender`, the incremental commit-to-scrollback renderer. |
| `frame_memo.rs` | `frame`: the scope a draw opens so that every reading of the strip's live cells inside it shares one build (`docs/performance/input-latency.md`). |

### `src/tui/` — the terminal shell

`main.rs` is the I/O boundary, so it is the one file unit tests can't reach (bar
the odd pure helper) — which is exactly why it grew worst. At 5,304 lines it held
a dozen unrelated boundary concerns (the CLI, provider config, session recording,
input-history persistence, the `/resume` scan, the `!` shell runner, three worker
threads, the stream fold, the agent fold, rendering) and one `run()` of 2,058
lines whose `select!` input branch carried ~40 inline `Action` arms.

`main.rs` now does four things — the detached-exec hook, the CLI resolution,
opening the viewport, running the loop — and everything else lives here:

| Module | Holds |
|--------|-------|
| `mod.rs` | The `Session` struct and `StatusClocks` — the loop's state. |
| `event_loop.rs` | `run`: a session after another, one more for each `/worktree` or `/cd` switch (`docs/sessions/worktree.md`); `drive`: the `select!` over every source that wakes the loop — input first, then a due frame, then one event off any data channel (`next_wake`) — one handler call per branch (`docs/performance/input-latency.md`). |
| `actions.rs` | The `Action` dispatch — one arm per key-press outcome — plus `Flow`, `/clear`, `/archive` (`docs/sessions/archive.md`), `/copy`, the resize routing and what a paste asks of the boundary. |
| `turn.rs` | Turn lifecycle including `start_turn`, `run_mcp_prompt`, `run_shell`, background and goal follow-ups, `/compact`, `dispatch_after_turn` and `abandon_inflight`. |
| `terminal_title.rs` | Writing a changed title between frames and restoring the terminal title at shutdown (`docs/screen/terminal-title.md`). |
| `thread_title.rs` | The thread title at the boundary: asking the backend beside each user message, cancelling the request a newer one replaces, applying the answer off its own channel, and handing the title to the rollout with every sync (`sync_rollout`, `docs/screen/thread-title.md`). |
| `recap.rs` | The recap at the boundary: its request on a thread and a channel of its own, stopped once it may not land, the cell committed, a failure told to whoever asked, and the wait kept in step at the loop bottom (`docs/slash-commands/recap.md`). |
| `prompt_suggestion.rs` | The prompt suggestion at the boundary: its request sent at the loop bottom once one is due, stopped once it may not land, and the answer handed over (`docs/input/prompt-suggestion.md`). |
| `side_job.rs` | `SideJob`: what stops a request beside the conversation, its thread, when it was asked, and the channel its one answer comes back on — a recap's and a prompt suggestion's. |
| `compaction.rs` | Background compaction at the boundary: the summary's own worker, the hold until the turn's ceiling, the swap at a round top, and the same between turns (`docs/context/background-compaction.md`). |
| `stream.rs` | `on_stream_event`: folding one reply event into `App` + scrollback. |
| `agent.rs` | Subagent events, the roster's clocks, the linger sweep, the session view's arms (`docs/agents/agent-tool.md`). |
| `background.rs` | Background-shell events and MCP servers' word on their tasks (`docs/extensions/mcp-tasks.md`), and `settle_bg_completions` (`docs/tools/background.md`). |
| `permission.rs` | `PermissionStore` — the gate, its file, this project's key — and the prompt's answers (`docs/tools/permissions.md`). |
| `ask.rs` | The `AskUserQuestion` idle clock's boundary half: `Instant::now()` into the pure `ask::AskTimer` on every key, paste and draw, and the expiry that resolves the waiting questions unanswered (`docs/tools/ask.md`). |
| `view.rs` | Drawing: the draw tick, the overlays, the repaints, `live_region_height`, the injected clocks. |
| `diff.rs` | The `/diff` review's off-thread Git reads and its alternate-screen lifecycle (`docs/slash-commands/diff.md`). |
| `git_diff_loader.rs` | The read-only Git and file I/O behind that worker (`docs/slash-commands/diff.md`), and the `git` command `/diff`'s and `/worktree`'s runs start from. |
| `git_info.rs` | The checkout a directory lies in — its branch and shared repository — read from its `.git` files without running `git`, for a session's meta line and the `/resume` picker (`docs/sessions/resume.md`); whether two directories lie in one repository, by the repository's own record (`docs/sessions/cd.md`); and the branch the footer names, re-read as turns and tools settle (`Session::sync_git_branch`, `docs/screen/footer.md`). |
| `worktree.rs` | `/worktree`'s boundary: the git runs on workers (the read, a creation, a removal, a late checkout's discard) under time limits, each in a process group stopped on cancel; and the check of the switch it ends in (`docs/sessions/worktree.md`). |
| `cd.rs` | `/cd`'s boundary: a folder's directories read, and the typed path resolved and checked, each on a thread of its own; then the move (`docs/sessions/cd.md`). |
| `switch.rs` | Ending the session and starting it again in another directory, for `/worktree` and `/cd`: what crosses, the hand-over to the next session and its landing (`docs/sessions/worktree.md`), the directory its choices are kept under and the permission mode it arrives in (`docs/sessions/cd.md`). |
| `commit.rs` | Scrollback commits — the one place invariant 4 is enforced — and the toast. |
| `models.rs` | `ModelSession`: the backend and every knob that selects it, plus the `/model`, Ctrl+T and probe arms (`docs/llm/llm.md`) — and the `/model` fetches still out (its `FetchLedger`), each answer kept as it settles, a `/login` save retiring the fetch its key replaced (`docs/llm/model-cache.md`). |
| `login.rs` | The `/logout` flow and the boundary half of `/login`: opening it, running a subscription's sign-in — a device code or a browser PKCE flow, per provider — and persisting what it mints (`docs/providers/copilot.md`, `docs/providers/chatgpt.md`). |
| `config.rs` | Reading the environment: providers, keys, the per-directory `/model` selections and `/settings` knobs (`docs/config/per-directory-state.md`), permission rules, the per-user `telemetry.json` (`docs/distribution/telemetry.md`), `update.json` (`docs/distribution/update.md`) and `tips.json` (`docs/screen/tips.md`), the `/model` picker's kept listings and which providers a saved variable configures (`docs/llm/model-cache.md`), paths. |
| `settings.rs` | Opening `/settings` and applying each knob the pure core moved: the backend rebuild, the checkpoint store's flip, the project-doc reload, the file write, the toast (`docs/config/settings.md`). |
| `tree.rs` | The working directory at the checkpoints: the snapshots a session takes, a `/resume`'s reset, and a rewind's on a thread of its own, which whatever touches the files next waits for (`docs/sessions/checkpoint.md`). |
| `trust.rs` | The startup review's boundary: reading the hooks, project servers and `trust.json` it decides on, building its pages, applying each answer live (`docs/config/config-review.md`). |
| `bootstrap.rs` | `Session::bootstrap` / `shutdown` / `wind_down` / `after_iteration` — assembly, teardown (shared by a quit and a switch of directory), loop-bottom work. |
| `startup.rs` | The `--continue`/`--resume`/`[PROMPT]` argument resolution (the conversation's lock taken before its file is read, a held one refused under `-p`), `-C`'s `chdir`, the styled `--help` / usage-error printing, and the `mcp` / `plugin` / `update` subcommand dispatch (`docs/cli/cli.md`). |
| `mcp.rs` | The MCP servers at the boundary: reading the files, `refresh_mcp`, the `/mcp` page's actions, and every `McpEvent` — a list, a sign-in, a question, a task (`docs/extensions/mcp.md`). |
| `mcp_cli.rs` | The `alter-zero mcp` subcommands' file I/O and printing (`docs/cli/mcp-cli.md`). |
| `headless.rs` | `alter-zero -p`: the prompt read from the argument and stdin before the runtime, the loop that runs the same `Session` with no screen, the signals, the streams, the exit status (`docs/cli/headless.md`). |
| `recorder.rs` | `SessionRecorder`: mirroring history to a rollout file (`docs/sessions/resume.md`) with its sidecars — the model, the goal, the usage, the checkpoints, the finished background shells and the thread title, kept within reach of the file's end (`docs/screen/thread-title.md`) — holding the conversation's lock exactly while it may write it, never writing one shown read-only (`docs/sessions/session-lock.md`), moving a `/fork` on to a file of its own (`docs/sessions/fork.md`), and putting the conversation away at an `/archive` (`docs/sessions/archive.md`). |
| `refill.rs` | What a rebuilt screen left for later: its rows handed to the render worker, then written into the scrollback a slice at a time, at a pace the terminal can take (`docs/architecture/scrollback-refill.md`). |
| `resume.rs` | Finding recorded sessions on disk, archiving and restoring them, the reads behind the `/resume` picker's row names (each file's thread title, from its tail: `docs/screen/thread-title.md`), expanded row and transcript preview, the `/resume` + backtrack arms, the read-only view's open, retry and fork (`docs/sessions/session-lock.md`), `/fork` (`docs/sessions/fork.md`), and `/archive`'s move under the lock the recorder holds (`docs/sessions/archive.md`). |
| `session_lock.rs` | The conversation's lock: an exclusive OS lock on a hidden `.{rollout}.lock` beside the rollout, held by the one process that writes it (`docs/sessions/session-lock.md`). |
| `history_store.rs` | `InputHistoryStore`, and `HistoryLoad`, its startup read on a thread of its own (`docs/input/history-persistence.md`, `docs/performance/startup.md`). |
| `mascot.rs` | Applying a `/mascot` selection: the per-directory `mascot.json` write + banner repaint (`docs/screen/mascot.md`). |
| `spinner.rs` | Applying a `/spinner` selection: the per-directory `spinner.json` write + toast (`docs/screen/spinner.md`). |
| `theme.rs` | Applying a `/theme` selection: the `theme.json` write, the palette switch, the recolouring rebuild (`docs/rendering/theme.md`). |
| `donate.rs` | Applying a `/donate` copy: the clipboard write + the toast (`docs/slash-commands/donate.md`). |
| `sponsor.rs` | Applying a `/sponsor` copy: the clipboard write + the toast (`docs/slash-commands/sponsor.md`). |
| `discord.rs` | Applying a `/discord` copy: the clipboard write + the toast (`docs/slash-commands/discord.md`). |
| `export.rs` | Applying an `/export` pick: the clipboard write, or the `conversation-….txt` file write off the local clock, + the toast (`docs/slash-commands/export.md`). |
| `context_usage.rs` | Keeping an open `/context` page live: the backend's tool set (or the viewed agent type's) handed over on the open and at every loop bottom, then the re-count (`docs/context/context-usage.md`). |
| `secrets.rs` | The `/secrets` page's saves, deletes and copies: the `secrets.json` read-modify-write, the shared store, the reminder sync (`docs/slash-commands/secrets.md`). |
| `plugins.rs` | The plugins on in this directory, read at bootstrap; the `/plugins` page's one worker, its cancel and its clock; the reload after a change — hooks and servers through the trust layer, skills and agents re-listed, the review asked (`docs/extensions/plugins.md`). |
| `plugin_cli.rs` | The `alter-zero plugin` subcommands: resolving a plugin's name against what is listed or installed, the store operation, the printout and the exit code (`docs/extensions/plugins.md` *From a shell*). |
| `usage.rs` | The `/usage` page's reads: one worker per signed-in subscription, the round they answer, the wall clock its countdowns run on, the minute refresh, the empty toast, `c`'s clipboard write (`docs/slash-commands/usage.md`). |
| `telemetry.rs` | The once-a-day anonymous usage ping (once more on the day of an update): the install id's mint, the one-time notice under the banner, the detached send, the record of the delivered day and version (`docs/distribution/telemetry.md`). |
| `update.rs` | The once-a-day update check: the detached `HEAD` of the repository's latest release, the `Update available` card under the banner (held back while a turn streams), the attempt's and the notice's day in `update.json` (`docs/distribution/update.md`). |
| `update_cli.rs` | The `alter-zero update` subcommand: the same check, then the Unix installer fetched to a temp file or the embedded Windows installer run over this binary's own directory (`docs/distribution/update.md`). |
| `herdr.rs` | Reporting the session's state to the herdr pane or herdr-core terminal it runs in, including automatic Herdr Desktop profile registration. The loop feeds the library's `herdr::Tracker`, then the `herdr::Reporter` worker or the `herdr::Escapes` written between frames. Also the failed-turn hold, the interrupt that makes a turn's end idle, the resume command's `PATH`-checked first word and the release or clear on quit (`docs/cli/herdr.md`). |
| `shell.rs` | The `!` command runner and its drain/cap unit tests (`docs/input/shell-command.md`). |
| `workers.rs` | The off-thread file-search / clipboard / model-list / device-sign-in / usage / MCP-prompt / telemetry-ping / update-check jobs, and the render worker: the Ctrl+O transcript's rows and the ones above a rebuilt screen. |
| `host.rs` | Clocks, dates, the OS string, the uid, ids — the raw impurities. |

### `src/stream/` — the backend seam

`stream.rs` held two things that have nothing to do with each other: the
protocol *every* backend speaks — `StreamEvent`, `ReplySource`, `CancelToken`,
about 250 lines — and `DummyAi`, the 1,100-line offline demo whose canned turns
grow every time a UI feature lands (it is the only backend `scripts/smoke.sh`
can drive). Reading the seam meant scrolling past canned `ping` output.

| Module | Holds |
|--------|-------|
| `mod.rs` | The facade (`mod` + `pub use`). |
| `event.rs` | `StreamEvent` and its payloads (`ToolCallSummary`, `AgentSpec`, `AgentCallDone`, `TokenUsage`) — the whole wire format. |
| `source.rs` | `ReplySource`: the one trait the event loop depends on, plus `AgentChatDelivery` — how a message sent into a subagent's session landed (`docs/input/queue.md`). |
| `cancel.rs` | `CancelToken` — and the wakers a cancel wakes, each armed for as long as its wait lasts, so a thread blocked on the user sleeps until it is answered or cancelled (`docs/performance/idle-cpu.md`). |
| `stall.rs` | `StallAi`, the wedged-backend double (`docs/input/interrupt.md`). |
| `dummy/mod.rs` | `DummyAi` — the `ReplySource` impl, `turn_events`, the playback pacing. |
| `dummy/scenario.rs` | The scenario registry: which demo a prompt selects. |
| `dummy/title.rs` | The demo's thread title: a few words of the latest message, kept while the conversation stays on them (`docs/screen/thread-title.md`). |
| `dummy/recap.rs` | The demo's recap: what the demo is, the last message, and the way to a real model (`docs/slash-commands/recap.md`). |
| `dummy/suggestion.rs` | The demo's prompt suggestion: the first of a few demos the conversation has not asked for (`docs/input/prompt-suggestion.md`). |
| `dummy/script.rs` | Canned replies and the streaming primitives. |
| `dummy/turns.rs` | The **pure** scripted turns, one `Cue -> Vec<StreamEvent>` each. |
| `dummy/gated.rs` | The turns that block on a gate: the permission demos and the `AskUserQuestion` round trip (`docs/tools/ask.md`). |
| `dummy/agent.rs` | The turn that streams a launched **subagent's own round** on the agent channel — the offline driver for the agent session view (`docs/agents/agent-view-streaming.md`). |

The dummy is a subtree rather than four sibling files because it is genuinely
separable: it is the one backend that could be deleted without touching the
seam, and now that is a directory rather than a excision.

Unlike the other three splits this one is not *only* code motion. Which demo
plays used to be decided by two hand-written `if`/`else` chains in two different
files, with nine cues and no table — so a cue shadowed by an earlier one
retired a demo silently, and the smoke suite would keep passing while testing a
different turn than it thought. That is one ordered `SCENARIOS` table now, and
the suite proves every entry is still reachable. See
[`dummy-backend.md`](../testing/dummy-backend.md).

#### Why this split needed a struct first

`app.rs` and `ui.rs` were collections of items, so moving them was enough. `run()`
was one function holding ~50 locals, and its helpers took them nine arguments at a
time (five `#[allow(clippy::too_many_arguments)]` marked where that hurt most).
Cutting *that* into modules without a state type would just have widened the
signatures.

So the state became **`Session`** (40 fields), and every handler is a method on
it. That is the same trick `app/mod.rs` plays with `App`: a struct's private
fields are visible to the module that defines it *and all its descendants*, so
each area module holds an `impl Session` block and reaches the state directly. No
field is public, and no accessor exists purely to cross a module boundary.

Three cohesive groups became types of their own, because their pieces only ever
move together:

- **`ModelSession`** — the backend plus the provider table, key store, active
  model, its reasoning mode, image support and context window. It owns *clones* of
  the background/subagent registries and the permission gate, so
  `ModelSession::rebuild` can re-attach the whole set; a rebuild that attached
  only part of it used to drop the `agent` tool silently.
- **`PermissionStore`** — the gate, the file its rules persist to, and this
  project's key inside that file. Every method that changes a rule persists it in
  the same breath, so there is no way to grant one and forget to save it.
- **`StatusClocks`** — already existed; it gained `start_turn`/`end_turn` so the
  four turn-start paths can't drift on which clocks they reset.

#### The channels live on it too

Both ends of all nine — the senders *and* the receivers the `select!` polls.

The first cut of this split put the receivers in a separate `Sources` struct, on
the belief that `select!` needs them as separate places to borrow. **That is
false**, and it cost real plumbing: the reply receiver had to be threaded
`on_terminal_event` → `on_action` → `interrupt_turn`/`clear_conversation` just so
the bottom of that chain could swap the channel — exactly the hand-threaded state
this refactor exists to remove.

`select!` scopes its futures. The nine it builds borrow nine *distinct fields* of
one `&mut` place, which is allowed, and they are all dropped before the winning
branch's body runs — so that body can take `&mut session` freely. A handler that
drains a second channel does it the same way, since `recv`/`try_recv` return
owned values and hold no borrow past the call:

```rust
pub(crate) fn drain_agent_events(&mut self) {
    while let Ok(AgentEvent::Stream { id, event }) = self.agent_rx.try_recv() {
        self.on_agent_event(&id, event);   // &mut self, mid-drain
    }
}
```

So the receivers are fields, `Session::abandon_inflight` swaps both ends of the
reply channel in place, and three signatures lost a parameter.

#### What the loop reads like now

```rust
Some(event) = sources.reply_rx.recv() => session.on_reply_event(event, &mut sources.agent_rx),
Some(()) = sources.draw_rx.recv() => session.on_draw_tick()?,
Some(result) = sources.file_rx.recv() => session.on_file_matches(result),
```

Adding a feature is now: a method in the area module that owns it, and one line in
`actions.rs`'s dispatch or one branch in the `select!`.

#### Behaviour is unchanged

This is a refactor: the same 1,807 unit tests, the same 7 shell drain/cap tests
(moved with the runner into `tui/shell.rs`), the same integration tests, and a
full `scripts/smoke.sh` run — all 64 phases — pass. Every arm's body, ordering and
comment moved verbatim; the loop-bottom sequence, the commit ordering, and the
turn-end dispatch order are the same statements in the same order.

Four things were tidied along the way, all of them latent bugs in comments rather
than code: `main.rs` had four doc comments orphaned onto the *next* function by
later insertions (`build_backend`'s onto `permissions_enabled`,
`dispatch_after_turn`'s onto `checkpoint_turn_end`, `overlay_return_clear`'s onto
`repaint_active_view`, `spawn_file_search_worker`'s onto `spawn_image_paste`).
Each doc now sits with the item it describes.

#### Reading the feature docs

The per-feature docs under `docs/` name the boundary as `main.rs` in prose —
"the boundary (`main.rs`)", "`main.rs` reads the env", and so on. Every
*symbol-qualified* reference was updated to its new path (`tui::turn`'s
`Session::start_turn`, `tui::config::save_selection`, …), so a search for the
name lands in the right module; where a doc says `main.rs` on its own, read it
as "the boundary", and the table above says which module holds it.

### `src/pty/` — interactive terminal sessions

Not a split: born as a directory, since an interactive session
(`docs/tools/interactive-shell.md`) is several pure cores around one boundary. The
cores carry no process and are unit-tested alone; `spawn` is the I/O.

| Module | Holds |
|--------|-------|
| `mod.rs` | The module list. |
| `keys.rs` | The `input` notation — `<Enter>`, `<C-c>`, `<Up>` — parsed, encoded to terminal bytes, shown on one line; the double-escape undo; a line longer than a terminal holds, cut into pieces. |
| `parser.rs` | `vte`'s parser handed whole characters only, for output read in pieces (`docs/tools/interactive-shell.md`). |
| `transcript.rs` | The output as lines of text (`vte::Perform`): what an ordinary program reports. |
| `fold.rs` | Piped output folded the way a terminal would show it — `\r` and backspace overwrite, escapes vanish — and the head-and-tail cut of a long output (`docs/tools/interactive-shell.md`). |
| `charset.rs` | DEC Special Graphics, the character set a box is drawn in when a program is not told its terminal is UTF-8 (`docs/tools/interactive-shell.md`). |
| `screen.rs` | The output as a screen (`vt100`): what a full-screen program reports, and the terminal-query replies. |
| `settle.rs` | When a waiting call returns — exit, prompt, line quiet, timeout. |
| `probe.rs` | Linux's `/proc` answer to *is the program waiting for input*: the system call each of the session's threads is blocked in (`docs/tools/interactive-shell.md`). |
| `go.rs` | Linux: was a program built by Go, whose reader may be any of its threads? Read off its ELF section names. |
| `question.rs` | What a line says where neither the cursor nor the kernel can: does it ask for an answer (a question mark, `[y/N]`, `Enter …:`, `Press any key`), or is work under way behind it (`Working... `, `45% (450/1000)`)? (`docs/tools/interactive-shell.md` *A question on a line of its own*). |
| `pace.rs` | When the running cell is sent its next update — every interval, in a pause between two frames of the output. |
| `report.rs` | What the model reads: the `Running`/`Stopped` frames over the output or the screen, and the model-only notes. |
| `session.rs` | `SessionIo` — the two views, the wait, the look, the exit handshake the monitor and the calls share, and the knock that wakes a backed-off monitor when a call begins to wait. |
| `spawn.rs` | The boundary: the pseudo-terminal, the controlling-terminal tiers, the session environment, the line mode, what has been typed and not yet read, handing over a piece of a long line. |

### `src/plugins/` — the plugin system's pure half and its store

Born as a directory (`docs/extensions/plugins.md`): three manifest formats, two
catalog locations and two MCP file formats over one store. Everything but
`git` and `store` is pure, and those two are tested against local git
repositories in temp directories.

| Module | Holds |
|--------|-------|
| `mod.rs` | The module list and the by-name re-exports. |
| `id.rs` | Plugin names, `plugin@marketplace` ids, and the `{plugin}:{name}` a component is known by. |
| `manifest.rs` | The three formats: the Agent Plugins `plugin.json` read strictly, the Claude Code and Codex manifests leniently, and which one a directory is read by. |
| `marketplace.rs` | A catalog's entries and where each plugin comes from (`PluginSource`), a plugin read as a marketplace of one, the git URL forms. |
| `source.rs` | What the user types for a marketplace — `owner/repo`, a git URL, a path — onto a `MarketplaceSource`. |
| `registry.rs` | `plugins.json`: the marketplaces added, the plugins installed, each directory's turned-off set — never written over when it will not parse. |
| `found.rs` | Marketplaces found where Codex looks for one — the home directory's and the project's — listed without being added (`docs/config/agents-dir.md`). |
| `layout.rs` | Every path the store keeps things at. |
| `components.rs` | What a plugin directory adds — skills, commands as skills, agents, hooks, MCP servers — named as the session knows them, and what it carries that this app does not use. |
| `mcp.rs` | The two MCP file formats onto `mcp::McpServerConfig`: the Agent Plugins `mcp.json` (closed, `${PLUGIN_ROOT}` expanded once) and Claude Code's `.mcp.json`. |
| `agents.rs` | A plugin agent's `tools:` translated into this app's tool names. |
| `git.rs` | Running git detached, with no prompt and a cancel: a shallow fetch of one commit, a sparse subdirectory. |
| `store.rs` | The operations: add, update and remove a marketplace; install, update, uninstall and toggle a plugin; the bounded copy and its fingerprint. |
| `catalog.rs` | The snapshot `/plugins` shows (`build_catalog`) and what a session takes from the plugins it has on (`load_enabled`). |

### `src/mcp/` and `src/llm/mcp/` — MCP servers

A pure half and its boundary (`docs/extensions/mcp.md`). Each thing a server can
do has a file on either side; the boundary is tested against scripted servers, on a
socket or behind a pipe.

| Module | Holds |
|--------|-------|
| `src/mcp/mod.rs` | The module list and the by-name re-exports. |
| `src/mcp/config.rs` | The `mcpServers` file format, its scopes and `${VAR}` expansion. |
| `src/mcp/names.rs` | `mcp__{server}__{tool}` and back, the names a cell and a prompt show. |
| `src/mcp/protocol.rs` | The JSON-RPC shapes of both eras: what a request carries, what a result may be, what the app says it can do. |
| `src/mcp/headers.rs` | The HTTP headers that repeat a request's name and marked arguments. |
| `src/mcp/sse.rs` | The event-stream parser. |
| `src/mcp/status.rs` | `McpServerSnapshot`, what `/mcp` and the cells read, and the state vocabulary. |
| `src/mcp/instructions.rs` | The servers' own words in the `<system-reminder>`. |
| `src/mcp/prompts.rs` | Prompts, the command each becomes, the arguments after it (`docs/extensions/mcp-prompts.md`). |
| `src/mcp/resources.rs` | Resources: the lists, what a read comes to, the `@server:uri` mention (`docs/extensions/mcp-resources.md`). |
| `src/mcp/skills.rs` | Skills: an entry and its rules, its names, its version, the check of a file (`docs/extensions/mcp-skills.md`). |
| `src/mcp/yaml.rs` | A skill's frontmatter read whole and strictly, to be held against its entry. |
| `src/mcp/tasks.rs` | A call kept as a task: its handle and each word on it (`docs/extensions/mcp-tasks.md`). |
| `src/mcp/elicitation.rs` | A question to the user: its fields, their rules, the answer (`docs/extensions/mcp-elicitation.md`). |
| `src/llm/mcp/client.rs` | One server's connect: the era detection, the handshake, the lists. |
| `src/llm/mcp/transport.rs` | What the three transports have in common: `request`, `notify`, `listen`. |
| `src/llm/mcp/transport/stdio.rs`, `http.rs`, `sse.rs` | One each. |
| `src/llm/mcp/transport/net.rs` | The one thread every remote server's traffic runs on. |
| `src/llm/mcp/waiting.rs` | What a request waits on: its answer, its budget, a clock that can stand still. |
| `src/llm/mcp/oauth.rs`, `files.rs` | The sign-in, the token store, and how both files are written. |
| `src/llm/mcp/question.rs` | A server's question on its way to the user, and the answer on its way back. |
| `src/llm/mcp/manager.rs` | `McpManager`: every server's live state, connects and restarts, the tools the model is offered. |
| `src/llm/mcp/manager/requests.rs` | One request to a server through all it may meet: a renewal, a restart, a sign-in, a question. |
| `src/llm/mcp/manager/catalogs.rs` | The four lists a server may change while it is connected, and the ear that hears it. |
| `src/llm/mcp/manager/prompts.rs`, `resources.rs`, `skills.rs` | What is asked for of each. |
| `src/llm/mcp/manager/tasks.rs`, `task_tools.rs` | The follower of each task, and the model's two tools for them. |

### `src/read_only/` — recognising the commands that only read

Born as a directory too: three questions over one tokenizer
(`docs/tools/tool-groups.md`, `docs/tools/permissions.md`), every part pure.

| Module | Holds |
|--------|-------|
| `mod.rs` | `read_kind` (what a command reads — the collapsed group's clauses) and `is_read_only` (whether it provably only reads — auto mode's classifier skip), the program sets, the per-program write checks. |
| `lex.rs` | The shell-word tokenizer: quotes, escapes, operators, redirects with their harmless forms, and the `Hazards` a command's words cannot vouch for. |
| `flags.rs` | The per-program flag allowlists and their validator (`grep`, `rg`, `fd`, `sort`, `ps`, `xargs`, `sed`, …). |
| `git.rs` | The read-only `git` verbs and the flags each takes. |
| `scripts.rs` | `scripts_run`: the files a command runs by name or hands to a shell or an interpreter, which auto mode's classifier is shown. |

## The conventions the split had to preserve

**Styling stays centralised.** Every `const` from `ui.rs` moved into `ui/theme.rs`
— none were scattered to the module that uses them. Retheme or re-size there, as
before; the other modules `use super::theme::*`.

**All width math still goes through `cols`.** It lives in `src/columns.rs`, which
the composer's textarea measures by too, and the `ui` modules import it from
`ui/wrap.rs` explicitly.

## The facade

Each `mod.rs` re-exports its areas **by name**, not with `pub use self::m::*;`.
A glob keeps the paths working but leaves the public surface implicit: nothing
states what the module exports, and a `pub` added to a submodule later escapes
the crate without anyone deciding it should. `tests/api_surface.rs` locks the
result — it names all 144 items the pre-split `app.rs`/`ui.rs` exported, plus
the 18 `stream.rs` did, so a forgotten re-export fails to compile.

Naming every re-export also surfaced work the glob had been doing silently: it
re-exported `pub(super)` items into `crate::app` / `crate::ui` at their own
visibility, which is how sibling modules were reaching them through
`use super::*`. Those are explicit imports now.

`src/tui/` has no facade and needs none: it belongs to the **binary** crate, so
nothing outside the binary can name it and there is no public surface to lock.
`main.rs` reaches exactly three paths — `tui::startup::resolve_cli`, then
`tui::event_loop::run`, or `tui::headless::run` for a `-p` run
(`docs/cli/headless.md`).

## Doc links

`cargo doc --no-deps --lib` is part of the gate. The crate denies warnings, which
promotes a broken intra-doc link to an error — and a module split breaks links by
construction, since a bare `[`name`]` resolves against a different scope in its
new home and a public item may not link to a private one. Both classes are fixed
here (77 errors before the split, 0 now): qualify the path when the target is
still public, demote `[`X`]` to `` `X` `` when it is not.

## Visibility

Splitting one file into many turns intra-file access into cross-module access,
so items that other areas reach for widened from private to `pub(super)` —
`pub(in crate::app)` / `pub(in crate::ui)`. Nothing that was crate-private became
public, and nothing that was public changed. Where an item is only used inside
its own module, it stayed private.

In `src/tui/` the equivalent is `pub(crate)`, which reaches no further than the
binary. **Every** `Session` field stayed private — the descendant-visibility trick
above is what makes that work, and it is why no accessor exists purely to cross a
module boundary.

## Tests

The tests moved with the code into `src/app/tests/` and `src/ui/tests/`, one file
per area. Because those files are descendants of `crate::app` / `crate::ui` they
keep exactly the reach into private state the single flat `mod tests` had.

A helper lives in `tests/mod.rs` only when two or more area files use it —
resolved transitively, since a helper can be reached through another helper.
Everything else was pushed down to its one caller.

The test set is unchanged by the split: the same 1591 unit tests with the same
names, all green, plus a clean `cargo fmt --check`, `cargo clippy --all-targets
-- -D warnings`, `cargo doc --no-deps --lib`, and a full `scripts/smoke.sh` run.

`src/tui/` is the I/O boundary, so it is verified by `scripts/smoke.sh` rather
than unit tests — with one exception, the same one it always had: the `!` runner's
reader-generic drain/cap pair, whose 7 tests moved with it into `tui/shell.rs`.
The suite after the `tui/` split is 1,807 unit tests (the library has grown since
the first two splits), those 7 per binary target, and the integration tests, all
green, with all 64 smoke phases passing.
