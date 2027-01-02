//! Conversation state and the pure update logic that drives it.
//!
//! Everything here is free of I/O so it can be unit-tested directly: the event
//! loop in `main.rs` feeds key presses in and reacts to the returned
//! [`Action`]s, and pushes streamed chunks in via [`App::push_chunk`].
//!
//! One module per area — see `docs/architecture/module-layout.md` for the map and
//! `docs/architecture/design.md` for how this sits in the loop. The [`App`] struct stays here
//! so every submodule and the test tree keeps its private-field access.

use std::collections::{HashSet, VecDeque};
use std::ops::Range;
use std::path::PathBuf;
use std::time::Duration;

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::agents::{AgentRun, AgentStatus};
use crate::ask::AskRequest;
use crate::file_search::{FileMatch, at_token};
use crate::llm::fast_mode::{News, Refusal};
use crate::llm::mcp::McpQuestion;
use crate::llm::reasoning::stays_persistent;
use crate::llm::{ModelEntry, ReasoningSupport, ServiceTier, SpeedState, ThinkingMode};
use crate::permission::{PermissionDecision, PermissionKind, PermissionMode, PermissionRequest};
use crate::session::SessionSummary;
use crate::stream::{AgentCallDone, AgentSpec, StreamEvent, ToolCallSummary};
use crate::textarea::TextArea;

mod action;
mod agent;
mod archive;
mod ask;
mod background;
mod backtrack;
mod cd;
mod commands;
mod compact;
mod composer;
mod config_review;
mod context_usage;
mod diff;
mod discord;
mod donate;
mod drafts;
mod effort;
mod elicit;
mod export;
mod file_picker;
mod goal;
mod hooks_menu;
mod input_history;
mod keys;
mod login;
mod look;
mod mascot;
mod mascot_motion;
mod mcp_menu;
mod mcp_prompts;
mod mode_notes;
mod model_picker;
mod open_elsewhere;
mod permission;
mod persistent;
mod plugins_menu;
mod prompt_suggestion;
mod queue;
mod reasoning;
mod recap;
mod resume;
mod secrets;
mod settings;
mod skill_picker;
mod skills_menu;
mod spinner;
mod sponsor;
mod status;
mod tasks;
mod theme;
mod thread_title;
mod tips;
mod tool_group;
mod tools;
mod turn;
mod types;
mod usage;
mod views;
mod worktree;

pub use self::action::{Action, McpOp};
pub use self::agent::{
    AGENT_STOPPED_OUTPUT, AgentGroup, AgentGroupEntry, AgentGroupLive, AgentNotice, AgentStop,
};
pub(crate) use self::agent::{file_tool_header, tool_header_text};
pub use self::archive::{ARCHIVE_EMPTY_NOTICE, ARCHIVED_NOTICE, ArchiveChoice, ArchiveConfirm};
pub use self::ask::{AskAnswerState, AskInput, AskPrompt, AskRow, ask_row_number, ask_rows};
pub(crate) use self::background::{BG_FINISHED_MAX, BG_OUTPUT_LINES};
pub use self::background::{
    BackgroundNotice, BackgroundShell, BackgroundView, BgCompletion, BgKind, Held, ShellEnd,
};
pub use self::backtrack::{Backtrack, CHECKPOINT_RESTORED_NOTICE, CHECKPOINT_REWOUND_NOTICE};
pub(crate) use self::cd::CdRows;
pub use self::cd::{CD_BACKGROUND_NOTICE, CD_BUSY_NOTICE, CD_HEAD_START, CD_TASKS_NOTICE};
pub(crate) use self::commands::starts_by_name;
pub use self::commands::{
    COMMANDS, COMPACT_BUSY_NOTICE, COMPACT_EMPTY_NOTICE, COPY_EMPTY_NOTICE, COPY_OK_NOTICE,
    CommandEffect, CommandMenu, FORK_BUSY_NOTICE, FORK_EMPTY_NOTICE, INIT_BUSY_NOTICE, INIT_PROMPT,
    RESUME_BUSY_NOTICE, SlashCommand, command_query, matching_commands,
};
pub use self::compact::{BackgroundCompaction, COMPACT_VERB, Compaction, CompactionRow};
pub(crate) use self::compact::{estimate_messages_tokens, message_tokens};
use self::composer::SavedDraft;
pub use self::composer::{SHELL_EMPTY_NOTICE, shell_query};
pub use self::context_usage::{ContextUsagePage, ContextUsageRow};
pub use self::diff::{DiffFilter, DiffFocus, DiffReview};
pub use self::discord::{DISCORD_COPIED_NOTICE, DISCORD_INVITE, DiscordPage};
pub use self::donate::{DONATION_ADDRESSES, DonatePicker, DonationAddress};
pub use self::drafts::{ArgField, ArgsScanner, ToolDraft, ToolDrafts, previewed_display};
pub use self::effort::{EffortPicker, EffortStop};
pub use self::elicit::{ElicitDraft, ElicitPrompt, ElicitRow};
pub use self::export::{EXPORT_EMPTY_NOTICE, ExportPicker, ExportTarget, export_file_name};
pub use self::file_picker::FileSearch;
pub use self::goal::GoalPage;
pub use self::hooks_menu::{HooksLevel, HooksMenu};
pub use self::input_history::{HistorySearch, InputHistory, SearchState};
pub use self::login::{
    DeviceLogin, DeviceStatus, KeyOnboarding, KeyStep, LocalChoice, LoginMethod, LogoutChoice,
    ProviderChoice, ServerPage, ServerSave, ServerTest, SigninKind, SubscriptionChoice, TokenAsk,
};
pub use self::look::{Look, LookFile, MascotFile, SpinnerFile};
pub use self::mascot::{Mascot, MascotPicker, MascotRow};
pub use self::mascot_motion::{
    Gaze, MASCOT_GLITTER_STEPS, MASCOT_GREETING_MS, MASCOT_LIDS, MASCOT_SHINE_FRAME,
    MASCOT_WATCH_LINGER, MascotPose, MascotShine, ShineBand,
};
pub use self::mcp_menu::{
    McpAuthView, McpClientField, McpClientForm, McpMenu, McpOffer, McpPage, McpServerAction,
    server_actions,
};
pub(crate) use self::mcp_prompts::PromptArguments;
pub use self::mcp_prompts::{McpPromptRun, PROMPT_AGENT_VIEW_NOTICE};
pub use self::model_picker::{ModelLoad, ModelPicker, ProviderList, ProviderLoad};
pub use self::open_elsewhere::{
    FORKED_NOTICE, OPEN_ELSEWHERE_TITLE, OpenElsewhere, STILL_OPEN_ELSEWHERE_NOTICE,
};
pub use self::permission::PermissionPrompt;
pub use self::queue::{QueuedMessage, QueuedTurn};
pub use self::reasoning::{LiveThought, Reasoning};
pub use self::recap::{
    RECAP_AGENT_VIEW_NOTICE, RECAP_BUSY_NOTICE, RECAP_EMPTY_NOTICE, RECAP_OVERTAKEN_NOTICE,
    RECAP_RUNNING_NOTICE, RecapOutcome,
};
// Crate-internal: `agents::AgentRun` runs the same reasoning-token snap over
// its own transcript (`docs/agents/agent-view-streaming.md`).
pub use self::config_review::{
    ConfigReview, ItemChange, ReviewAnswer, ReviewChoice, ReviewItem, ReviewKey, ReviewKind,
    ReviewPage, ReviewSection,
};
pub use self::plugins_menu::{
    AddRow, PLUGINS_JOB_DELAY, PluginAction, PluginDone, PluginJob, PluginOp, PluginsConfirm,
    PluginsMenu, PluginsPage, PluginsTab, plugin_actions,
};
pub(crate) use self::reasoning::snap_reasoning_tokens;
pub use self::resume::{
    ResumeControl, ResumeDensity, ResumeExcerpt, ResumeFilter, ResumeNotice, ResumePicker,
    ResumePreview, ResumePreviewState, ResumeRepo, ResumeSort, ResumeStatus,
};
pub use self::secrets::{SecretField, SecretForm, SecretsPage};
pub use self::settings::{SettingRow, SettingsPicker};
pub use self::skill_picker::SkillPicker;
pub(crate) use self::skills_menu::typed_skill;
pub use self::skills_menu::{SkillMenuRow, SkillsMenu};
pub use self::spinner::{Spinner, SpinnerPicker, SpinnerRow};
pub use self::sponsor::{SPONSOR_LINKS, SponsorLink, SponsorPage};
pub use self::status::{
    OfflineInfo, RetryInfo, ThinkingState, TokenArrow, TurnStatus, TurnSummary,
};
pub use self::tasks::TaskCallRecord;
pub use self::theme::{Theme, ThemePicker, ThemeRow, parse_theme_file, theme_file_json};
pub use self::tips::ShownTip;
pub use self::tool_group::{
    EditLines, GROUP_HINT_HOLD, GroupCounts, GroupHintItem, GroupKind, ToolPlacement, edit_lines,
    group_counts, group_description, group_kind, group_run, is_group_member, leading_group_calls,
    pending_edit_lines, read_session, step_session,
};
pub(crate) use self::tools::has_cell;
pub use self::tools::{
    ERROR_TOOL_OUTPUT, INTERRUPT_TOOL_OUTPUT, LIVE_ACTIVE_SPAN, LiveTail, PathDisplay,
    SettledLines, ToolCall, ToolStatus, apply_tool_screen,
};
pub use self::turn::{
    CLOCK_TIME_FORMAT, CONNECTION_LOST_NOTICE, FinishClock, INTERRUPT_NOTICE, InterruptedTurn,
    SHELL_VERB, STATUS_VERBS, StatusVerb, StreamError, VERB_ROTATION, Withdrawn, format_elapsed,
    format_timeout, format_token_count,
};
pub(crate) use self::turn::{elapsed_change_in, local_datetime};
pub use self::types::{
    DebugPage, EntryJump, HistoryItem, HookNote, Message, PagerMove, Role, SessionInfo, Toast,
    ToastKind, View,
};
pub(crate) use self::types::{IMAGE_INPUT_TOKENS, count_tokens};
pub use self::usage::{
    USAGE_EMPTY_NOTICE, USAGE_REFRESH_SECS, UsagePage, UsageSection, UsageTarget,
};
pub(crate) use self::worktree::is_moved_notice;
pub use self::worktree::{
    SwitchConversation, WORKTREE_BACKGROUND_NOTICE, WORKTREE_BUSY_NOTICE, WORKTREE_HEAD_START,
    WORKTREE_TASKS_NOTICE, WorktreeAction, WorktreeCheckout, WorktreeChoice, WorktreeConversation,
    WorktreeCreated, WorktreePage, WorktreeRepo, WorktreeRow, WorktreeScreen, WorktreeSource,
    WorktreeSwitch, moved_notice,
};

/// All mutable conversation state: the editable input line, the reply currently
/// being streamed, the tool (if any) currently executing, and the finished
/// history of messages and tool calls.
///
/// Finished items are shown via the terminal's scrollback, but [`history`] keeps
/// them so they can be repainted when a resize clears the screen, or when
/// returning from the tool-output view.
///
/// [`history`]: App::history
#[derive(Debug, Default)]
pub struct App {
    /// The editable input line — a codex-style cursor you can move anywhere, with
    /// insert/delete at the cursor and movement across wrapped rows. See
    /// [`crate::textarea`].
    pub input: TextArea,
    /// Shell-style ↑/↓ recall of submitted inputs (and Ctrl+C-cleared drafts).
    /// Survives `/clear` — like codex, whose history even spans sessions. See
    /// `docs/input/input-history.md`.
    pub input_history: InputHistory,
    /// The open Ctrl+R reverse search over [`input_history`], if one is —
    /// `None` when closed. While `Some`, every key routes to it
    /// (`on_key_search`) and the footer slot shows the query line. See
    /// `docs/input/history-search.md`.
    ///
    /// [`input_history`]: App::input_history
    pub history_search: Option<HistorySearch>,
    /// Whether the composer is in `!` shell mode — codex's absorbed-prefix
    /// `is_bash_mode`: the leading `!` is held here, *not* in the textarea, so
    /// the box renders `! pwd` (the bang as the prompt) instead of `❯ !pwd`.
    /// Entered by typing `!` first (`sync_shell_mode` absorbs it), exited by
    /// Backspace/Esc on an empty composer or by submitting; the footer slot
    /// shows a red `Shell mode` hint while it's on. See `docs/input/shell-command.md`.
    ///
    pub shell_mode: bool,
    /// Messages submitted while a turn was in flight, awaiting their own turns
    /// (codex's `queued_user_messages`). The queue is a sequence of **turn
    /// batches**: an Enter mid-turn appends to the last batch (consecutive
    /// Enters share one next turn), while **Tab opens a new batch** so its
    /// message runs as a *separate follow-up turn* after the ones already
    /// queued. The loop pops the front batch ([`drain_next_batch`]) into one
    /// turn whenever the current one ends, so the batches iterate in order — and
    /// Esc-interrupt sends the front batch right away. Only ever non-empty while
    /// a turn is active. See `docs/input/queue.md`.
    ///
    /// [`drain_next_batch`]: App::drain_next_batch
    pub queued: VecDeque<QueuedTurn>,
    /// The messages handed to the turn **already running** — codex's steering,
    /// what Enter does mid-turn (`docs/input/queue.md`). They wait here, shown above
    /// the box exactly like [`queued`](App::queued), only until the model's
    /// next round boundary takes them: [`StreamEvent::Steered`] then turns
    /// each into a real user message in the conversation
    /// ([`deliver_steered`]). A turn that ends without taking them —
    /// the model simply answered — hands them back as the next turn
    /// ([`reclaim_steered`]), so nothing the user typed is ever dropped.
    ///
    /// The app's mirror of the boundary's [`SteerQueue`](crate::steer::SteerQueue),
    /// which is the half that crosses the thread boundary. Only ever non-empty
    /// while a turn is active.
    ///
    /// [`deliver_steered`]: App::deliver_steered
    /// [`reclaim_steered`]: App::reclaim_steered
    /// [`StreamEvent::Steered`]: crate::stream::StreamEvent::Steered
    pub steered: VecDeque<QueuedMessage>,
    /// Has a steered message been **delivered** into this turn
    /// (`docs/input/queue.md`)? Reset by [`begin_stream`](App::begin_stream).
    ///
    /// The Esc-interrupt **undo** decides from the history *tail*: a trailing
    /// user message means the turn is still the untouched submission. A
    /// delivered message breaks that reading — it leaves a user message there
    /// even after the turn has committed a reply and tool cells — so this is
    /// one more thing that opts the turn out. Without it, Esc in the gap
    /// between a delivery and the next round's first token pulls a message
    /// the model has already read back into the composer, drops it from
    /// history, and commits no notice over the output already on screen.
    steered_this_turn: bool,
    /// Whether the `?` shortcuts band (the keyboard-shortcuts overview below
    /// the input box — codex's footer shortcut overlay) is showing. Toggled by
    /// `?` from an empty composer; any other key closes it. See
    /// `docs/input/shortcuts.md`.
    pub shortcuts_open: bool,
    /// `Some(buffer)` while the AI reply is streaming, accumulating chunks.
    /// Private: read through [`streaming_text`]/[`is_streaming`] — the turn
    /// invariants (an open buffer implies a live status, a running tool is
    /// resolved on every turn death) hold only if mutation stays in here.
    ///
    /// [`streaming_text`]: App::streaming_text
    /// [`is_streaming`]: App::is_streaming
    streaming: Option<String>,
    /// `Some` while a `/compact` turn is in flight — the flag *and* the
    /// accumulator: [`push_chunk`](App::push_chunk) diverts the streamed
    /// summary here so the visible reply buffer stays empty (the summary is
    /// never rendered, codex parity) while the token tally still ticks.
    /// [`finish_compact`](App::finish_compact) takes it into the appended
    /// [`HistoryItem::Compaction`] marker; an interrupt, a backend error, or
    /// a `/clear` drops it — the old context stands. See `docs/context/compact.md`.
    compact_buffer: Option<String>,
    /// `Some(buffer)` while a **thinking phase** is open, accumulating the
    /// model's streamed chain-of-thought: the strip previews its tail live and
    /// [`finish_reasoning`](App::finish_reasoning) collapses it into the
    /// committed `Thought for …` cell. `None` between phases — and always,
    /// while `/settings` **Hide thinking** is on (the default), because the
    /// boundary then never opens one. See `docs/rendering/thinking-stream.md`.
    reasoning: Option<LiveThought>,
    /// Where this round's settled [`HistoryItem::Reasoning`] items landed in
    /// [`history`](Self::history) — the snap targets for the round's usage
    /// frame, which reports the *real* `reasoning_tokens` the cells were built
    /// without. Cleared by every [`apply_usage`](App::apply_usage) (one frame
    /// ends one round) and by every turn start.
    round_reasoning: Vec<usize>,
    /// Where the reply attempt now streaming began: the [`history`](Self::history)
    /// length and the `/compact` summary's at its first piece of output — the
    /// mark a [`StreamEvent::Retrying`] withdraws back to
    /// ([`withdraw_attempt`](App::withdraw_attempt), `docs/llm/offline.md` *A
    /// connection lost mid-reply*). Set by [`track_attempt`](App::track_attempt)
    /// at the first piece of [attempt output] since an event of any other kind,
    /// and closed by the next such event — every round boundary is one, so a
    /// mark never reaches back into an earlier round.
    ///
    /// [`StreamEvent::Retrying`]: crate::stream::StreamEvent::Retrying
    /// [attempt output]: crate::stream::StreamEvent::is_attempt_output
    attempt_floor: Option<turn::AttemptFloor>,
    /// Whether the in-flight `/compact` turn was **auto-triggered** (the gauge
    /// crossed the threshold) vs the manual command — recorded onto the marker
    /// so its cell can say `· auto`. Meaningful only while
    /// [`compact_buffer`](Self::compact_buffer) is `Some`.
    compact_auto: bool,
    /// The context gauge when the in-flight compaction began — the marker's
    /// `before` count.
    compact_before: u64,
    /// The active model's context window in tokens, when known (the provider's
    /// `/v1/models` `context_length`, the saved settings, or the
    /// `ALTER_ZERO_CONTEXT_WINDOW` override — injected at the boundary via
    /// [`set_context_window`](Self::set_context_window)). Drives the footer's
    /// `{used}/{window} ({pct}%)` gauge and the auto-compact trigger; `None`
    /// hides both. See `docs/context/compact.md`.
    context_window: Option<u64>,
    /// The current context size in tokens, kept in the provider's own count
    /// (`docs/context/token-estimate.md`): the last usage frame's `input` — the
    /// provider's count of the request's whole context — plus the calibrated
    /// estimate of everything that joined the conversation since; after a
    /// history mutation that frame no longer describes (a compaction, a
    /// backtrack, a `/resume`), that count moved by the calibrated estimate
    /// of the change; the estimate alone when no frame ever arrived (the
    /// dummy). [`context_meter`](Self::context_meter) keeps it.
    context_used: u64,
    /// What the provider's usage reports say about this conversation's
    /// context: the base [`context_used`](Self::context_used) reads from, and
    /// the calibration the reports taught (`docs/context/token-estimate.md`).
    context_meter: crate::tokens::ContextMeter,
    /// Where in the history the meter's base was taken — its
    /// `(generation, length)` — so a reading estimates only what joined
    /// after it; `None` before any.
    context_base_at: Option<(u64, usize)>,
    /// The `(generation, length)` of the history
    /// [`context_used`](Self::context_used) last read, so the loop-bottom
    /// sync re-reads only when it moved.
    context_synced: Option<(u64, usize)>,
    /// Each text's estimate, remembered from the last whole-context estimate
    /// so the next one — a usage report's — counts only what is new.
    context_memo: crate::context_usage::CountMemo,
    /// The estimate of the main session's tool schemas
    /// ([`tool_definitions`](Self::tool_definitions)), which every request
    /// carries beside the conversation: part of every whole-context
    /// estimate, so the gauge counts them before any provider has.
    tools_estimate: u64,
    /// The summary being written in the background, or written and held
    /// until a turn swaps it in (`docs/context/background-compaction.md`). A history
    /// that moves under it leaves it stale
    /// ([`background_compaction_stale`](Self::background_compaction_stale)),
    /// which the boundary drops at its next loop bottom.
    background_compaction: Option<BackgroundCompaction>,
    /// How long that summary has been written for — the boundary's clock,
    /// injected per draw ([`set_compaction_elapsed`](Self::set_compaction_elapsed)).
    compaction_elapsed: Option<Duration>,
    /// The streaming strip preview's row count, injected by the boundary before
    /// each draw ([`set_stream_preview_rows`], the [`set_status_times`]
    /// pattern): 1 for a normal reply's single-row preview, the forming block's
    /// height while a table streams — so `ui::preview_rows` reserves exactly
    /// the rows `ui::StreamRender::preview` renders. See
    /// `docs/rendering/table-streaming.md`.
    ///
    /// [`set_stream_preview_rows`]: App::set_stream_preview_rows
    /// [`set_status_times`]: App::set_status_times
    stream_preview_rows: u16,
    /// The rows the strip's preview slot keeps open whatever it shows, its gap
    /// included, so the composer under it doesn't bob mid-turn — injected each
    /// frame by `ui::StripFloor` (`docs/architecture/slow-stream.md`).
    strip_floor: u16,
    /// The live tool calls of the current turn, front-first: the front is the
    /// running (status [`ToolStatus::Running`]) or about-to-run call, and any
    /// calls behind it are [`ToolStatus::Waiting`] siblings of a **parallel
    /// batch** (`start_tool_batch`), shown as `⎿ Waiting…` until each starts.
    /// Empty when no tool is in flight. A lone tool (the `!` shell, the dummy's
    /// single calls) is a one-element queue. Execution is sequential, so at most
    /// one call is ever `Running`, and it is always the front. Private: read the
    /// active call through [`current_tool`](App::current_tool) and the whole
    /// batch through [`tool_queue`](App::tool_queue). See `docs/tools/parallel-tools.md`.
    tool_queue: VecDeque<ToolCall>,
    /// The calls the model is still **generating** this round, previewed
    /// live — a `write` streams into its cell as its content arrives — and
    /// the previewed ones the announced batch took over
    /// (`docs/tools/write-streaming.md`). Live-only: nothing here is ever recorded.
    tool_drafts: ToolDrafts,
    /// The running call's **live** rows — the tail of its `output` the next
    /// [`push_tool_screen`](App::push_tool_screen) replaces
    /// (`docs/tools/interactive-shell.md`), and when each last changed, so the
    /// running cell's window can follow the rows still moving
    /// (`docs/tools/tool-streaming.md`). Empty whenever a call starts or resolves.
    tool_live: LiveTail,
    /// Bumped by every change to the running call's output or header, so the
    /// transcript cache sees a same-length redraw (`45%` → `46%`).
    tool_revision: u64,
    /// Where the **open collapsed group** starts in [`history`](App::history)
    /// — the reads and searches recorded since, held out of scrollback while
    /// the strip shows them as one live cell, until something that is not
    /// part of the group arrives and the boundary commits them as one line
    /// (`docs/tools/tool-groups.md`). `None` with no group open, and always with
    /// **Verbose output** on.
    tool_group: Option<usize>,
    /// Which of the open group's calls its `⎿` row is showing, and since when
    /// — stepped on the boundary's frame clock so every call's value gets the
    /// row in turn ([`App::advance_group_hint`], `docs/tools/tool-groups.md` *The
    /// hint row*).
    group_hint: tool_group::GroupHint,
    /// The id [`start_tool_batch`](App::start_tool_batch) stamps the next
    /// announced batch with ([`ToolCall::batch`]) — a plain counter, so two
    /// rounds' calls can never be mistaken for one parallel batch by the
    /// renderer that collapses a run of MCP cells. See `docs/extensions/mcp.md`.
    next_batch: u64,
    /// The tool round the backend announced last
    /// ([`StreamEvent::RoundCalls`] → [`open_round`](App::open_round)): its
    /// batch id and its calls in the model's order, which is what stamps
    /// the round's records with the provider's own ids
    /// (`docs/llm/prompt-caching.md`). Cleared by [`begin_stream`](App::begin_stream).
    round: Option<tools::OpenRound>,
    /// Every finished message and tool call, oldest first — used to repaint after
    /// a resize or on returning from the tool-output view.
    pub history: Vec<HistoryItem>,
    /// The live task list — the model's `taskcreate`/`taskupdate` state,
    /// rendered as the checklist under the status line while a turn runs and
    /// re-derived from history on every rewind
    /// ([`reset_tasks_from_history`](Self::reset_tasks_from_history)). See
    /// `docs/tools/task-tools.md`.
    tasks: crate::tasks::TaskStore,
    /// Bumped by every **non-append** [`history`](Self::history) mutation — a
    /// `/clear`, a `/resume` load, a backtrack truncation, an interrupt-undo
    /// pop. Committed items are immutable and otherwise only ever appended, so
    /// `(generation, len)` identifies a history prefix exactly — what lets the
    /// Ctrl+O transcript cache ([`crate::ui::TranscriptCache`]) keep rendered
    /// items frozen across refreshes (and overlay closes) instead of
    /// re-highlighting all of history every open. Read via
    /// [`history_generation`](Self::history_generation).
    history_generation: u64,
    /// What each of those mutations left standing, as `(the generation it
    /// began, how many leading items it kept)` — read through
    /// [`history_standing_since`](Self::history_standing_since). A later
    /// rewrite that kept no more answers for the ones before it, so both
    /// numbers only grow down the list: a session of rewinds holds a handful.
    history_rewrites: Vec<(u64, usize)>,
    /// Bumped when the conversation is **replaced or rewound** — a `/clear`,
    /// a `/resume` load, a backtrack — and by nothing else. Unlike
    /// [`history_generation`](Self::history_generation), which also moves for
    /// changes that leave what was said alone (a re-render, an agent's entry
    /// updated in place, a failed attempt withdrawn), so a background summary
    /// started in one epoch is never applied in another, and one already paid
    /// for survives everything else (`docs/context/background-compaction.md`
    /// *Failures and edges*).
    history_epoch: u64,
    /// The main conversation's title, the epoch it named and the newest
    /// request's round (`docs/screen/thread-title.md`); read through
    /// [`thread_title`](Self::thread_title).
    thread_title: thread_title::ThreadTitleState,
    /// The conversation recap being written, if any
    /// (`docs/slash-commands/recap.md`); read through
    /// [`recapping`](Self::recapping) and [`recap_wait`](Self::recap_wait).
    recap: recap::RecapState,
    /// The next message as the model would have it, for the empty input box
    /// (`docs/input/prompt-suggestion.md`); read through
    /// [`prompt_suggestion`](Self::prompt_suggestion).
    prompt_suggestion: prompt_suggestion::PromptSuggestionState,
    /// Which screen is showing (Ctrl+O toggles to the tool-output view).
    pub view: View,
    /// The Git review snapshot and navigation state, released on close.
    diff_review: Option<DiffReview>,
    /// The tool-output view's vertical scroll offset, in lines from the top.
    pub tool_scroll: usize,
    /// Whether the tool-output view is pinned to the bottom (tail-follow): it
    /// opens this way and re-streams keep the latest content in view, until you
    /// scroll up to read back (and re-engages when you scroll to the bottom).
    pub tool_follow: bool,
    /// The Ctrl+O pager's moves waiting for the draw, oldest first: every
    /// ←/→ step between the transcript's entries, and any scroll pressed
    /// behind one — the draw replays them in order against the transcript
    /// as built ([`resolve_tool_moves`](Self::resolve_tool_moves),
    /// `docs/rendering/transcript-navigation.md`). Ctrl+D's
    /// [`debug_moves`](Self::debug_moves), in the pager. A backtrack preview
    /// keeps ←/→ for its own steps, and both a close and the start of a
    /// preview drop the moves still waiting — resolved after the preview's
    /// scroll to its highlight, a step would push the highlight off the page.
    pub tool_moves: Vec<PagerMove>,
    /// The Ctrl+D context-debug view's vertical scroll offset, in lines from
    /// the top — its own state so flipping between overlays never clobbers the
    /// transcript pager's place. See `docs/context/context.md`.
    pub debug_scroll: usize,
    /// Whether the context-debug view is pinned to the bottom (tail-follow),
    /// exactly like [`tool_follow`](Self::tool_follow).
    pub debug_follow: bool,
    /// Which page the Ctrl+D view is showing — Tab flips it
    /// (`docs/tools/permissions.md`). It persists across opens, so Ctrl+D comes
    /// back to whichever page you were last reading.
    pub debug_page: DebugPage,
    /// The classifier page's scroll offset — its own state beside
    /// [`debug_scroll`](Self::debug_scroll), so flipping pages to compare
    /// them and back lands where you left off.
    pub classifier_scroll: usize,
    /// Whether the classifier page is pinned to the bottom (tail-follow),
    /// exactly like [`tool_follow`](Self::tool_follow) — so a page left open
    /// while the agent works keeps the newest actions in sight as they land.
    pub classifier_follow: bool,
    /// The showing Ctrl+D page's moves waiting for the draw, oldest first:
    /// every ←/→ step between its entries, and any scroll pressed behind one
    /// — the draw replays them in order against the page as built
    /// ([`resolve_debug_moves`](Self::resolve_debug_moves),
    /// `docs/context/context.md`). Tab and a close drop them, so a move never lands
    /// on a page it was not pressed on.
    pub debug_moves: Vec<PagerMove>,
    /// The auto mode classifier's **rendered task context** — the block the
    /// next verdict will read, injected per draw at the boundary from the
    /// live backend log (`ReplySource::classifier_context`), the
    /// system-prompt pattern. `None` when the backend keeps no log (the
    /// dummy) or nothing has been recorded yet. See `docs/tools/permissions.md`.
    pub(crate) classifier_context: Option<String>,
    /// The auto mode classifier's **system prompt** — the fixed rubric every
    /// verdict is judged by (`prompts/classifier.md`), injected at the
    /// boundary beside [`system_prompt`](Self::system_prompt) (from
    /// `ReplySource::classifier_system_prompt`) so the Ctrl+D classifier
    /// page can show it, abridged to its structure, above the task context.
    /// `None` for a backend with no classifier (the dummy). See
    /// `docs/tools/permissions.md`.
    pub(crate) classifier_system_prompt: Option<String>,
    /// The active backend's system prompt, injected at the boundary
    /// ([`App::set_system_prompt`], from `ReplySource::system_prompt`) so the
    /// Ctrl+D view can show the *whole* context window. `None` for the dummy.
    pub system_prompt: Option<String>,
    /// The system prompt a launched **subagent** is sent — the main prompt
    /// with the subagent note appended — injected beside
    /// [`system_prompt`](Self::system_prompt)
    /// ([`App::set_agent_system_prompt`], from
    /// `ReplySource::agent_system_prompt`) so the *agent session view's*
    /// Ctrl+D shows what that agent actually gets. See `docs/agents/agent-tool.md`.
    pub agent_system_prompt: Option<String>,
    /// The `<system-reminder>` a launched **subagent** opens on, ahead of its
    /// task — the session's skills roster ([`App::set_agent_system_reminder`],
    /// from `ReplySource::agent_system_reminder`), wrapped whole as the
    /// launch sent it. The agent session view's Ctrl+D leads its derived
    /// context with it verbatim (`context::context_messages_behind`), exactly
    /// as the main view leads with the block composed from
    /// [`user_instructions`](Self::user_instructions) and
    /// [`listings`](Self::listings), because that is the order the agent read
    /// them in. `None` when the session has no skills or the type's `tools:`
    /// withholds `Skill`. See `docs/agents/subagents.md`.
    pub agent_system_reminder: Option<String>,
    /// The context window of the model the **viewed** subagent runs on, when
    /// known — the denominator of its session view's footer gauge
    /// (`docs/agents/agent-context-gauge.md`). Injected at the boundary beside
    /// [`agent_system_prompt`](Self::agent_system_prompt)
    /// ([`App::set_agent_context_window`]): the session's own window for a
    /// type that inherits the model, `None` for one pinned to a model whose
    /// window this session cannot know — which hides the gauge there exactly
    /// as an unknown window hides the main one.
    agent_context_window: Option<u64>,
    /// The model the **viewed** subagent's type is pinned to (`model:` in its
    /// definition, `docs/agents/subagents.md`), `None` when it inherits the
    /// session's — what its session view's footer names in place of the
    /// session's model. Injected beside the window ([`App::set_agent_model`]).
    agent_model: Option<String>,
    /// The project's AGENTS.md instructions, rendered as the
    /// `<system-reminder>`'s **instructions section** — one `Contents of
    /// {path}` block per discovered file under the reference's override
    /// paragraph (`project_doc::instructions_section`) — and injected at the
    /// boundary ([`App::set_user_instructions`], from
    /// `project_doc::load_user_instructions` — loaded at startup and
    /// refreshed at every turn start, so a `/init`-generated guide rides the
    /// very next turn). The context derivation opens the one reminder with
    /// it (`context::context_messages_full`), the Ctrl+D view shows it there,
    /// and the offline token estimate counts it. See `docs/context/project-doc.md`.
    pub user_instructions: Option<String>,
    /// The `<system-reminder>`'s **listing sections** — what this session can
    /// reach that the tool schemas don't name: the discovered skills
    /// (`docs/extensions/skills.md`) and the subagent types the `agent` tool can launch
    /// (`docs/agents/subagents.md`). Rendered at the boundary
    /// ([`App::set_listings`], from `subagents::listing_sections`) and
    /// wrapped by the derivation into the same block as
    /// [`user_instructions`](Self::user_instructions), right behind it
    /// (`context::context_messages_full`) — so the Ctrl+D view shows it and
    /// the offline token estimate counts it. `None` when neither section has
    /// anything to say.
    pub listings: Option<String>,
    /// The Esc-Esc backtrack gesture (edit a previous message): primed by Esc
    /// from an idle empty composer when a previous user message exists,
    /// previewing in the transcript overlay, confirmed with Enter. Reset by
    /// any view toggle and by any non-Esc key. See `docs/input/backtrack.md`.
    pub backtrack: Backtrack,
    /// The open slash-command palette (when the input is a bare command token);
    /// `None` when closed. Esc dismisses it (and it stays dismissed within the
    /// same token); see `App::refresh_command_menu`.
    pub command_menu: Option<CommandMenu>,
    /// Highlight for `/goal ` argument completion. Esc and Tab dismiss it
    /// until the next edit. The choices depend on the live caret position.
    /// See `docs/slash-commands/goal.md`.
    goal_selection: Option<usize>,
    /// The directories listed under a `/cd` being typed; `None` for any other
    /// draft. See `docs/sessions/cd.md`.
    cd_band: Option<cd::CdBand>,
    /// The `/cd` sent whose directory the loop is looking at.
    cd_sent: Option<cd::CdSent>,
    /// The prompts the session's MCP servers offer, each a slash command
    /// ([`set_mcp_prompts`](Self::set_mcp_prompts),
    /// `docs/extensions/mcp-prompts.md`).
    mcp_prompts: crate::mcp::McpPrompts,
    /// The resources they have, which the `@` picker lists under the files
    /// ([`set_resource_mentions`](Self::set_resource_mentions),
    /// `docs/extensions/mcp-resources.md`).
    resource_mentions: Vec<crate::mcp::ResourceMention>,
    /// Esc put away the band naming a prompt's arguments; the next edit
    /// brings it back.
    prompt_band_hidden: bool,
    /// What the last toast that refused a prompt said, so that running one
    /// takes it down and no other.
    prompt_refused: Option<String>,
    /// The open `@` file picker (when the cursor is in an `@token`); `None` when
    /// closed. Esc dismisses it (sticky within the token); the boundary fetches
    /// its matches asynchronously. See `App::refresh_file_search` and
    /// `docs/input/file-search.md`.
    pub file_search: Option<FileSearch>,
    /// The open `$` skill picker (when the cursor is in a usable `$mention`);
    /// `None` when closed. Esc dismisses it (sticky within the mention); its
    /// matches derive synchronously from the `skills` field, so unlike
    /// the file picker nothing is fetched. See `App::refresh_skill_picker`
    /// and `docs/input/skill-mentions.md`.
    pub skill_picker: Option<SkillPicker>,
    /// The skills the composer may name — the registry's **enabled**
    /// snapshot, injected at the boundary ([`set_skills`](Self::set_skills),
    /// beside every skill-listing render) so the `/` palette's rows, the `$`
    /// picker, the listing, and the `skill` tool always agree. Empty when
    /// none are offered.
    skills: Vec<crate::skills::SkillMetadata>,
    /// The open `/resume` session picker; `Some` exactly while
    /// [`View::ResumePicker`] is showing ([`App::open_resume_picker`] /
    /// [`App::close_resume_picker`] keep the two in step). See
    /// `docs/sessions/resume.md`.
    pub resume_picker: Option<ResumePicker>,
    /// The open inline `/model` picker; `None` when closed. Unlike the resume
    /// picker it is **not** a [`View`] — it renders inline, replacing the
    /// composer in the bottom region, and owns every key while open (like the
    /// Ctrl+R search). See `docs/llm/llm.md`.
    pub model_picker: Option<ModelPicker>,
    /// The open inline `/login` API-key onboarding flow; `None` when closed.
    /// Like [`model_picker`](Self::model_picker) it renders inline and owns
    /// every key while open. Mutually exclusive with the picker. See
    /// `docs/llm/llm.md`.
    pub key_onboarding: Option<KeyOnboarding>,
    /// The open inline `/settings` menu; `None` when closed. The third
    /// composer-replacing picker, alongside
    /// [`model_picker`](Self::model_picker) and
    /// [`key_onboarding`](Self::key_onboarding). See `docs/config/settings.md`.
    pub settings_picker: Option<SettingsPicker>,
    /// The open read-only `/hooks` menu; `None` when closed. The fourth
    /// composer-replacing picker — unlike the other three it has no text
    /// entry, only navigation. See `docs/extensions/hooks-menu.md`.
    pub hooks_menu: Option<HooksMenu>,
    /// The open inline `/skills` menu; `None` when closed. The fifth
    /// composer-replacing picker, and the [`settings_picker`](Self::settings_picker)'s
    /// twin — same frame, same grammar, rows being the discovered skills
    /// instead of the session's knobs. See `docs/extensions/skills.md`.
    pub skills_menu: Option<SkillsMenu>,
    /// The open `/mcp` manager; `None` when closed. The sixth
    /// composer-replacing picker, the [`hooks_menu`](Self::hooks_menu)'s twin
    /// (page walk, no search) over the boundary-injected server snapshot.
    /// See `docs/extensions/mcp.md`.
    pub mcp_menu: Option<McpMenu>,
    /// The open `/plugins` page; `None` when closed. Composer-replacing like
    /// `/mcp`, over the catalog the boundary read as it opened, its
    /// operations run on a worker. Nothing about plugins is kept once it
    /// closes. See `docs/extensions/plugins.md`.
    pub plugins_menu: Option<PluginsMenu>,
    /// The round the newest `/plugins` job was asked under — what an answer
    /// must carry to be taken (`App::finish_plugin_job`).
    plugin_rounds: u64,
    /// The open startup review; `None` when closed. The composer-replacing
    /// page that asks about hooks and project MCP servers before they run,
    /// the [`hooks_menu`](Self::hooks_menu)'s sibling (no text entry) over
    /// pages the boundary builds. See `docs/config/config-review.md`.
    pub config_review: Option<ConfigReview>,
    /// The open inline `/mascot` picker; `None` when closed. The eighth
    /// composer-replacing picker, the [`settings_picker`](Self::settings_picker)'s
    /// twin — same frame, same grammar — over the mascot catalog, previewing
    /// the highlighted mascot's banner live. See `docs/screen/mascot.md`.
    pub mascot_picker: Option<MascotPicker>,
    /// The banner mascot the startup header draws ([`Mascot::Crest`] by
    /// default) — chosen in the `/mascot` picker, seeded at the boundary from
    /// `mascot.json` before the first frame. See `docs/screen/mascot.md`.
    mascot: Mascot,
    /// The seed of the mascot's idle animation — the boundary's entropy,
    /// handed over once at bootstrap ([`seed_mascot_motion`]). `None` until
    /// then, which is every unit test's `App` and a headless run's: a mascot
    /// nobody seeded never moves. See `docs/screen/mascot-animation.md`.
    ///
    /// [`seed_mascot_motion`]: App::seed_mascot_motion
    mascot_motion: Option<u64>,
    /// How far into its timeline the mascot's animation is — time since a
    /// fresh banner reached the screen, injected before every draw
    /// ([`set_mascot_clock`](App::set_mascot_clock), the
    /// [`set_pulse`](App::set_pulse) pattern).
    mascot_clock: Duration,
    /// Whether the banner [`mascot_clock`](Self::mascot_clock) counts from
    /// **makes an entrance** before it greets — said by the boundary as it
    /// starts the clock ([`set_mascot_entrance`](App::set_mascot_entrance)).
    /// See `docs/screen/mascot-animation.md` *The entrance*.
    mascot_entrance: bool,
    /// The mascot the open `/mascot` picker is previewing and the
    /// [`mascot_clock`](Self::mascot_clock) reading of the first frame that
    /// showed it — the epoch of the preview's own timeline, so a mascot
    /// greets as the highlight lands on it. Kept by
    /// [`set_mascot_clock`](App::set_mascot_clock) from whichever mascot is
    /// highlighted; `None` with no picker open. See
    /// `docs/screen/mascot-animation.md`.
    mascot_preview: Option<(Mascot, Duration)>,
    /// What the banner mascot has seen of the user — the run of typing it
    /// is watching, when someone was last at the keyboard, and when they
    /// last woke it — kept by
    /// [`set_mascot_clock`](App::set_mascot_clock) from what each frame
    /// finds. See `docs/screen/mascot-animation.md`.
    mascot_company: mascot_motion::Company,
    /// The composer's draft, its caret and [`keys_taken`](Self::keys_taken)
    /// as the last frame saw them, hashed: what tells
    /// [`set_mascot_clock`](App::set_mascot_clock) the user did something.
    /// `None` until the first frame has looked.
    mascot_seen: Option<u64>,
    /// How many key presses and pastes this app has taken
    /// ([`on_key`](App::on_key), [`on_paste`](App::on_paste)), wrapping —
    /// a count, never what they were. It is how the banner mascot knows
    /// someone is at the keyboard when a key changes nothing it could see
    /// (`docs/screen/mascot-animation.md` *The nap*).
    keys_taken: u64,
    /// The open inline `/spinner` picker; `None` when closed. The ninth
    /// composer-replacing picker, the [`mascot_picker`](Self::mascot_picker)'s
    /// twin over the spinner-style catalog — a **live** page whose every row
    /// and preview animate off the frame clock. See `docs/screen/spinner.md`.
    pub spinner_picker: Option<SpinnerPicker>,
    /// The status line's spinner style ([`Spinner::Gravity`] by default) —
    /// chosen in the `/spinner` picker, seeded at the boundary from
    /// `spinner.json` before the first frame. See `docs/screen/spinner.md`.
    spinner: Spinner,
    /// The open inline `/theme` picker; `None` when closed. The tenth
    /// composer-replacing picker, the [`spinner_picker`](Self::spinner_picker)'s
    /// twin over the colour-theme catalog, previewing the highlighted theme
    /// on real cells. See `docs/rendering/theme.md`.
    pub theme_picker: Option<ThemePicker>,
    /// The colour theme ([`Theme::Mocha`] by default) — chosen in the
    /// `/theme` picker, seeded at the boundary from `theme.json` before the
    /// first frame, and mirrored into the ambient palette the renderers read
    /// (`ui::activate_theme`). See `docs/rendering/theme.md`.
    theme: Theme,
    /// The open `/donate` page; `None` when closed. The eleventh
    /// composer-replacing picker, the [`hooks_menu`](Self::hooks_menu)'s
    /// sibling (no text entry) over the const donation-address catalog.
    /// See `docs/slash-commands/donate.md`.
    pub donate_picker: Option<DonatePicker>,
    /// The open `/sponsor` page; `None` when closed. The `/donate` page's
    /// twin (no text entry) over the const sponsor catalog — the
    /// developer's sponsor page and contact address. See `docs/slash-commands/sponsor.md`.
    pub sponsor_page: Option<SponsorPage>,
    /// The open `/discord` page; `None` when closed. The `/sponsor` page's
    /// twin (no text entry) over one const row — the invite to the Alter
    /// Zero Discord server. See `docs/slash-commands/discord.md`.
    pub discord_page: Option<DiscordPage>,
    /// The open-elsewhere notice; `None` when closed. The conversation on
    /// screen is held by another alter-zero, so it is shown read-only and
    /// this notice takes the composer's seat — no text entry, every key its
    /// own after the startup review's. Shown and taken down by the boundary,
    /// which owns the lock (a load takes it down). See
    /// `docs/sessions/session-lock.md`.
    pub open_elsewhere: Option<OpenElsewhere>,
    /// The open `/export` page; `None` when closed. The `/donate` page's
    /// sibling (no text entry) over the two export targets — the clipboard
    /// or a `conversation-….txt` file in the cwd. See `docs/slash-commands/export.md`.
    pub export_picker: Option<ExportPicker>,
    /// The open `/archive` confirmation; `None` when closed. The `/export`
    /// page's sibling (no text entry) over the two answers — keep the
    /// conversation, or put it away and start a new one. See
    /// `docs/sessions/archive.md`.
    pub archive_confirm: Option<ArchiveConfirm>,
    /// The goal's multiline composer or one of its two confirmations.
    /// See `docs/slash-commands/goal.md`.
    pub goal_page: Option<GoalPage>,
    goals: goal::GoalState,
    /// The host's Unix clock, in seconds ([`App::set_unix_clock`]): a goal's
    /// creation and update times, and when a turn finished
    /// ([`TurnSummary::finished_at`]). `None` in unit tests.
    unix_clock: Option<fn() -> i64>,
    /// The open `/worktree` page; `None` when closed. A composer-replacing
    /// page with no text entry that moves the session into another checkout
    /// of the repository — a new git worktree or one that exists — and
    /// browses, copies or removes them. See `docs/sessions/worktree.md`.
    pub worktree_page: Option<WorktreePage>,
    /// The round of the latest `/worktree` request: an answer the loop
    /// brings back under any other round is dropped.
    worktree_round: u64,
    /// The open `/effort` page; `None` when closed. A composer-replacing
    /// page with no text entry: the active model's thinking levels as a
    /// slider, its knob a preview until confirmed. See `docs/slash-commands/effort.md`.
    pub effort_picker: Option<EffortPicker>,
    /// The open `/context` page; `None` when closed. The `/donate` page's
    /// sibling (no text entry) over the context window's breakdown, counted
    /// when it opens and re-counted at the loop bottom whenever its inputs
    /// change. See `docs/context/context-usage.md`.
    pub context_usage: Option<ContextUsagePage>,
    /// The open `/usage` page; `None` when closed. The `/context` page's
    /// sibling (no text entry) over every signed-in subscription's usage,
    /// read off the providers by the boundary. See `docs/slash-commands/usage.md`.
    pub usage_page: Option<UsagePage>,
    /// What the last `/usage` page read, kept from its close for the next
    /// open — which shows those numbers at once while it reads them again
    /// ([`App::open_usage_page`]).
    usage_kept: Option<UsagePage>,
    /// The last `/usage` round handed out — kept here rather than on the
    /// page, so a result from a page closed and reopened since can never
    /// name the new page's round.
    usage_rounds: u64,
    /// How the local clock reads an instant (its UTC offset there), injected
    /// once at the I/O boundary ([`App::set_local_offset`]) — the `/usage`
    /// page's reset times. `None` in unit tests: UTC.
    local_offset: Option<fn(i64) -> i32>,
    /// The tools the main session's next request offers, as the client
    /// sends them — pulled from the backend at every loop bottom
    /// ([`App::set_tool_definitions`]), empty for the dummy.
    tool_definitions: std::sync::Arc<[crate::context_usage::ToolDefinition]>,
    /// The tools the **viewed** subagent's type is offered — its session
    /// view's `/context` ([`App::set_agent_tool_definitions`]).
    agent_tool_definitions: std::sync::Arc<[crate::context_usage::ToolDefinition]>,
    /// Bumped whenever either tool set changes, so the `/context` page's
    /// signature sees a new set without hashing every schema per refresh.
    tool_definitions_revision: u64,
    /// The main session's newest usage frame — the `/context` page's **Last
    /// request** row. A fact about the provider, so `/clear` leaves it.
    last_usage: Option<crate::stream::TokenUsage>,
    /// Every usage frame since launch — the main session's and every
    /// subagent's — the `/context` page's **Since launch** row.
    usage_since_launch: crate::context_usage::UsageLedger,
    /// The open `/secrets` page; `None` when closed — the list of the user's
    /// secrets and the form that adds or edits one, values masked
    /// throughout. See `docs/slash-commands/secrets.md`.
    pub secrets_page: Option<SecretsPage>,
    /// The user's secrets as the page may know them — names and context,
    /// never a value — injected by the boundary at startup and after every
    /// change ([`App::set_secret_metas`]). See `docs/slash-commands/secrets.md`.
    secret_metas: Vec<crate::secrets::SecretMeta>,
    /// The redacting half of the session's secrets, handed over by the
    /// boundary at startup ([`App::set_secret_redactor`]): a stored value the
    /// user types is replaced by its placeholder before anything keeps the
    /// text ([`App::redact_typed`]). It can take a value out and do nothing
    /// else, so the pure core still holds none. The default redacts nothing.
    /// See `docs/slash-commands/secrets.md` *What the user types*.
    secret_redactor: crate::secrets::SecretRedactor,
    /// The secrets whose values the user's sends masked since the boundary
    /// last looked — what its toast names ([`App::take_masked_secrets`]).
    masked_secrets: Vec<String>,
    /// The session's togglable knobs — what `/settings` shows and what the
    /// boundary reads before it streams thinking, offers tools, snapshots the
    /// tree, or auto-compacts. Seeded at bootstrap from `settings.json` + the
    /// `ALTER_ZERO_*` overrides; read through [`settings`](App::settings). See
    /// `docs/config/settings.md`.
    settings: crate::settings::SessionSettings,
    /// The live status of the turn in flight (verb, token tally, arrow, and the
    /// boundary-supplied seconds), shown in the strip above the box. `Some` from
    /// [`begin_stream`] until the turn ends; `None` when idle. See
    /// `docs/screen/status-indicator.md`.
    ///
    /// [`begin_stream`]: App::begin_stream
    /// Private: read through [`status`](App::status).
    status: Option<TurnStatus>,
    /// The [`STATUS_VERBS`] index the next turn's status line opens on — the
    /// session's random first verb until a turn opens ([`first_verb`]), then
    /// one past the last verb a line wore, so the walk never repeats the verb
    /// the previous summary just named. Advanced by [`begin_stream`] and by
    /// every verb rotation ([`set_status_times`]); a fixed-verb turn (`!`
    /// shell, `/compact`) leaves it alone.
    ///
    /// [`first_verb`]: App::first_status_verb
    ///
    /// [`begin_stream`]: App::begin_stream
    /// [`set_status_times`]: App::set_status_times
    verb_cursor: usize,
    /// The [`STATUS_VERBS`] index this session's walk opens on — the
    /// boundary's random pick ([`seed_status_verbs`]), `0` until it is made
    /// (every unit test). A session's first turn, every agent's first turn
    /// and the `/spinner` preview all open on it, so none of them always
    /// reads the table's first word (`docs/screen/status-indicator.md` *The verb
    /// catalog*).
    ///
    /// [`seed_status_verbs`]: App::seed_status_verbs
    first_verb: usize,
    /// The spinner tip walk's position — the [`crate::tips::TIPS`] index the
    /// next tip shown opens on — or `None` while the boundary has not seeded
    /// one ([`seed_tips`](App::seed_tips), from `tips.json`), which is the
    /// unit-test default and shows no tip at all. Moved on by each tip a turn
    /// draws in [`set_status_times`](App::set_status_times) and read back by
    /// the boundary to persist. See `docs/screen/tips.md`.
    tip_cursor: Option<usize>,
    /// The name the program was run as (`az`, `alter-zero`), which the
    /// spinner tips that show a command line name it by — `None` until the
    /// boundary says ([`set_program_name`](App::set_program_name)), read as
    /// the full name. See `docs/screen/tips.md`.
    program_name: Option<String>,
    /// The turn's accumulated **real** usage — billed tokens summed over the
    /// provider's per-round usage frames ([`App::apply_usage`]), which the
    /// live tally snaps to (replacing the estimate ticked so far) and the
    /// turn summary records. Reset by [`begin_stream`]/[`begin_shell`]. See
    /// `docs/llm/prompt-caching.md`.
    ///
    /// [`begin_stream`]: App::begin_stream
    /// [`begin_shell`]: App::begin_shell
    turn_usage_tokens: usize,
    /// The cached-read share of [`turn_usage_tokens`](Self::turn_usage_tokens).
    turn_usage_cached: usize,
    /// The cache-write share of [`turn_usage_tokens`](Self::turn_usage_tokens).
    turn_usage_cache_write: usize,
    /// Wall-clock used to stamp recorded items, injected at the I/O boundary
    /// ([`App::set_clock`]). `None` in unit tests (→ empty stamp, keeping the
    /// pure logic deterministic); `main.rs` sets a real local-time clock. The
    /// stamp is only ever shown in the Ctrl+O transcript (see
    /// `docs/rendering/timestamps.md`).
    clock: Option<fn() -> String>,
    /// The session context shown in the footer under the input box (codex's
    /// footer status line), injected at the I/O boundary
    /// ([`App::set_session_info`]). `None` — the unit-test default — means no
    /// footer rows. See `docs/screen/footer.md`.
    pub session: Option<SessionInfo>,
    /// The directory the per-directory rules are kept for, `~`-relative, when
    /// it is not the one the footer names ([`App::set_rules_dir`]).
    rules_dir: Option<String>,
    /// The branch checked out in the working directory, named on the
    /// footer's workspace row after the cwd — injected at the I/O boundary
    /// ([`App::set_git_branch`]), which reads it from the checkout at
    /// startup, as each turn starts and ends and as each tool settles.
    /// `None` outside a checkout and on a detached HEAD, and in unit tests.
    /// See `docs/screen/footer.md`.
    git_branch: Option<String>,
    /// How a file tool's path reads on screen — the cwd-relative /
    /// `~`-relative / absolute rule of [`PathDisplay`], injected once at the
    /// I/O boundary ([`App::set_path_display`]) beside the session info. The
    /// verbatim default is what every unit test, and a session whose cwd is
    /// unreadable, renders with (`docs/tools/tools.md` *Path display*).
    path_display: PathDisplay,
    /// The active model's reasoning capability and chosen thinking mode —
    /// `None` when the model doesn't support reasoning (or support is
    /// unknown, e.g. the dummy backend). Injected at the boundary
    /// ([`App::set_thinking`], the [`set_session_info`] pattern), cycled by
    /// Ctrl+T, and shown beside the model name in the footer. See
    /// `docs/llm/reasoning.md`.
    ///
    /// [`set_session_info`]: App::set_session_info
    pub thinking: Option<ThinkingState>,
    /// Whether the conversation was left in persistent mode on a model whose
    /// listing has yet to say whether it has it
    /// ([`App::hold_persistent`], `docs/llm/persistent-mode.md`).
    persistent_held: bool,
    /// The active model's **speed tiers** and the one selected — `None`
    /// when the model offers no tier (any but the ChatGPT backend's and
    /// Anthropic's fast ones today, and the dummy). Injected at the boundary
    /// ([`App::set_speed`], the [`set_thinking`] pattern), each tier toggled
    /// by its own palette command (`/fast`, `/ultrafast`, … —
    /// [`App::commands`]), and the selection shown beside the model name in
    /// the footer. See `docs/llm/fast-mode.md`.
    ///
    /// [`set_thinking`]: App::set_thinking
    pub speed: Option<SpeedState>,
    /// Real text behind each large-paste placeholder currently in the composer,
    /// as `(placeholder, real_text)` pairs in insertion order (codex's
    /// `pending_pastes`). A paste over [`crate::paste::LARGE_PASTE_CHAR_THRESHOLD`]
    /// shows a compact `[Pasted Content N chars]` placeholder
    /// ([`on_paste`]) while its text waits here; `take_input` splices it back in
    /// when the draft is sent. Cleared whenever the composer empties (every
    /// `take`), but **not** by `/clear` (the draft survives `/clear`, so its
    /// pastes do too). See `docs/input/paste.md`.
    ///
    /// [`on_paste`]: App::on_paste
    pub pasted: Vec<(String, String)>,
    /// Ctrl+V-pasted images currently in the composer, as `(placeholder, path)`
    /// pairs in insertion order — the image analogue of [`pasted`] (codex's
    /// `AttachedImage`). [`attach_image`] inserts an `[Image #N]` placeholder and
    /// records the temp-PNG path here; unlike a text paste the placeholder is
    /// **not** expanded on send (it stays in the message text), and the path is
    /// surfaced separately via [`take_submission_images`]. Cleared by
    /// `take_input` (any draft-take drops attachments), so the idle submit path
    /// stages them into `submission_images` first. See `docs/input/image-paste.md`.
    ///
    /// [`pasted`]: App::pasted
    /// [`attach_image`]: App::attach_image
    /// [`take_submission_images`]: App::take_submission_images
    pub images: Vec<(String, PathBuf)>,
    /// The just-submitted turn's image attachments — the whole
    /// `(placeholder, path)` pairs, staged by the idle submit path (moved out
    /// of [`images`] before [`take_input`] clears the composer) for the loop
    /// to drain via [`take_submission_images`] — codex's
    /// `recent_submission_images`. The names ride along so recording can
    /// match each path to the message text that carries its placeholder
    /// (`paste::distribute_images`). See `docs/input/image-paste.md`.
    ///
    /// [`images`]: App::images
    /// [`take_input`]: App::take_input
    /// [`take_submission_images`]: App::take_submission_images
    submission_images: Vec<(String, PathBuf)>,
    /// Temp-PNG paths of attachments that were **dropped without being
    /// submitted** — an atomic placeholder delete, a Ctrl+C-cleared draft, a
    /// `/clear`'d queue. The pure core only records the drops; the boundary
    /// drains [`take_discarded_images`] and removes the files (the file I/O
    /// stays out of the library). Submitted images are *not* recorded here —
    /// their files outlive the send. See `docs/input/image-paste.md`.
    ///
    /// [`take_discarded_images`]: App::take_discarded_images
    discarded_images: Vec<PathBuf>,
    /// The transient status line shown just above the box, if one is live —
    /// a confirmation or soft rejection that self-clears after a few seconds
    /// ([`show_toast`]/[`clear_toast`]). Never recorded in [`history`]: a toast
    /// is UI, not conversation. Its expiry is timed at the I/O boundary
    /// (`main.rs`'s `toast_deadline`), the timestamp pattern. See
    /// `docs/screen/toast.md`.
    ///
    /// [`show_toast`]: App::show_toast
    /// [`clear_toast`]: App::clear_toast
    /// [`history`]: App::history
    toast: Option<Toast>,
    /// A toast was raised since the loop last came round
    /// ([`take_overtaken_recap`](App::take_overtaken_recap)).
    toast_raised: bool,
    /// The [`history`] index below which the interrupt-undo may never pop.
    /// Usually 0 — a previous turn's tail (summary/notice/tool) already stops
    /// [`take_trailing_user_messages`] — but a `/resume` can install a history
    /// *ending* with a user message (a rollout cut short mid-turn), and a
    /// backtrack rewind can leave an older batch-sibling user message as the
    /// tail; the floor keeps the undo from swallowing those into the composer.
    ///
    /// [`history`]: App::history
    /// [`take_trailing_user_messages`]: App::take_trailing_user_messages
    undo_floor: usize,
    /// The **running** background shells, oldest first — fed by the
    /// boundary's `BgEvent`s ([`bg_started`]/[`bg_output`]/[`bg_exited`]).
    /// Drives the footer's `· {n} shells` count, the `Done for Ns · {n}
    /// shells still running` summary suffix, and the ↓ manager's list. See
    /// `docs/tools/background.md`.
    ///
    /// [`bg_started`]: App::bg_started
    /// [`bg_output`]: App::bg_output
    /// [`bg_exited`]: App::bg_exited
    background: Vec<BackgroundShell>,
    /// The background shells that have ended in this conversation, newest
    /// first and only so many ([`bg_exited`](App::bg_exited)): what the ↓
    /// manager lists as earlier in the session. Nothing else reads them —
    /// they are no part of the footer's count, the transcript or the model's
    /// context, whose record of a shell's end is its [`BackgroundNotice`].
    /// See `docs/tools/background.md`.
    finished_shells: VecDeque<BackgroundShell>,
    /// Is the footer's `{n} shell(s)` indicator **focused** — lit on cyan,
    /// waiting for the Enter that opens the manager band? ↓ from an idle
    /// composer sets it (Claude-Code-style: step onto the indicator first,
    /// don't jump straight into the band), any other key clears it, and the
    /// last shell exiting clears it with the indicator. See
    /// `docs/tools/background.md`.
    background_focus: bool,
    /// The open ↓ background manager band; `None` when closed. Inline like
    /// [`model_picker`](Self::model_picker) — it replaces the composer and
    /// owns every key while open. See `docs/tools/background.md`.
    pub background_view: Option<BackgroundView>,
    /// Completions that landed while a turn was in flight, held until the
    /// model reads them: each settles where the in-flight agent announces it
    /// took its board note, and whatever no agent read settles at the turn's
    /// end — notices committed in that order, and (for model-launched shells
    /// with nothing queued) the automatic follow-up turn dispatched. See
    /// `docs/tools/background.md`.
    pending_bg: VecDeque<Held<BgCompletion>>,
    /// How long the **current running command** (a model `bash` call or a `!`
    /// shell run) has been executing — boundary-injected each frame
    /// ([`set_command_elapsed`](App::set_command_elapsed), the
    /// [`set_status_times`](App::set_status_times) pattern; the clock lives in
    /// `tui::StatusClocks`, started at the call's `ToolStart`). `None` when no
    /// command is running. The `(Ns)` the running cell displays
    /// ([`command_elapsed`](App::command_elapsed), `docs/tools/tool-streaming.md`)
    /// — the command's own clock, never the turn's — and, masked wherever
    /// Ctrl+B is swallowed, the gate of the delayed `(ctrl+b to run in
    /// background)` preview hint, so a fast command never flashes it
    /// ([`background_hint_elapsed`](App::background_hint_elapsed),
    /// `docs/tools/background.md`).
    command_elapsed: Option<Duration>,
    /// The **animation frame clock** — time since the loop started, injected
    /// before every draw ([`set_pulse`](App::set_pulse)). Purely a phase: the
    /// live region's running bullets blink against it, in unison, and nothing
    /// ever displays it. See `docs/rendering/tool-pulse.md`.
    pulse: Duration,
    /// The [`pulse`](Self::pulse) reading the bullets' blink last started
    /// over at ([`restart_blink`](App::restart_blink)).
    blink_since: Duration,
    /// The subagent roster (`docs/agents/agent-tool.md`): one [`AgentRun`] per
    /// launched agent, created at its [`StreamEvent::AgentBatch`]
    /// announcement and updated from the dedicated agent channel
    /// ([`apply_agent_event`](App::apply_agent_event)). Drives the footer
    /// list, the live group cell's tree rows, and the agent session view. A
    /// settled agent lingers coloured for 30s (the boundary sweeps it via
    /// [`remove_agent`](App::remove_agent)) — green when it finished on its
    /// own, red when the user's `x` stopped it — and not at all once a
    /// second `x` clears the row.
    agents: Vec<AgentRun>,
    /// Roster entries the sweep collected, newest last — kept, transcripts
    /// and all, for the [`AGENT_RETAINED_MAX`](crate::agents::AGENT_RETAINED_MAX)
    /// most recent, so an agent the lead resumes with `agentsend` comes back
    /// to the roster with its whole conversation
    /// ([`resume_agent`](App::resume_agent), `docs/agents/agent-tools.md`).
    retired_agents: VecDeque<AgentRun>,
    /// Hook notes from an agent the roster does not list yet, oldest first:
    /// a launch's `SubagentStart` note, which its thread sends before the
    /// lead's [`StreamEvent::AgentBatch`] announcing it may have reached the
    /// roster — the two arrive on different channels. Each waits for that
    /// announcement ([`start_agent_group`](App::start_agent_group)), at most
    /// `EARLY_AGENT_NOTES_MAX` of them (`docs/extensions/hooks.md` *The hook-run
    /// cell*).
    early_agent_notes: VecDeque<(String, StreamEvent)>,
    /// Bumped on every roster mutation — what the Ctrl+O transcript cache's
    /// signature fingerprints so a streaming agent invalidates it.
    agents_generation: u64,
    /// The round's live agent group between its announcement and its
    /// resolution — the strip's blue `● Running {n} agents…` tree cell.
    agent_group: Option<AgentGroupLive>,
    /// The ↓ roster navigation: `Some(0)` highlights the `● main` row,
    /// `Some(i+1)` the i-th **visible** roster entry. The footer line swaps
    /// to the selection hints while it is `Some`. See `docs/agents/agent-tool.md`.
    agent_selection: Option<usize>,
    /// The **last picked** roster row's agent id — where the next ↓ reopens
    /// the selection (an id, not an index, so a roster that grew or shrank
    /// underneath still resumes on the same agent; `None` = the `● main`
    /// row). Set by the ↑/↓ walk and by entering an agent's session view.
    /// See `docs/agents/agent-tool.md`.
    agent_selection_memory: Option<String>,
    /// The agent session view: `Some(id)` while the inline screen shows that
    /// agent's own conversation (the composer chats with it; Esc returns).
    /// See `docs/agents/agent-tool.md`.
    pub agent_view: Option<String>,
    /// Background-agent completions held until the lead reads them —
    /// settled beside [`pending_bg`](Self::pending_bg) (same sites, same
    /// rules).
    pending_agents: VecDeque<Held<AgentNotice>>,
    /// The open tool-permission prompt (`docs/tools/permissions.md`): a `write`,
    /// `edit`, or `bash` call whose thread is blocked on the user's answer.
    /// Inline like [`model_picker`](Self::model_picker) — it replaces the
    /// whole live region and owns every key while open. Read through
    /// [`permission`](Self::permission).
    permission: Option<PermissionPrompt>,
    /// The open `AskUserQuestion` modal (`docs/tools/ask.md`): the call whose
    /// thread is blocked on the user's answers. The permission prompt's
    /// sibling — modal, composer-stashing, checked **first** in the key
    /// routing and the renderer. Read through [`ask`](Self::ask).
    ask: Option<AskPrompt>,
    /// Ask requests that arrived while another modal was open, oldest first —
    /// each opens as the one before it resolves (`docs/tools/ask.md`).
    pending_asks: VecDeque<AskRequest>,
    /// Ids of ask requests dropped without an answer (`/clear`, a permission
    /// Esc), drained by the boundary and resolved on the gate as declines so
    /// no tool thread parks forever — see
    /// [`take_abandoned_asks`](Self::take_abandoned_asks).
    abandoned_asks: Vec<String>,
    /// What an MCP server asks the user (`docs/extensions/mcp-elicitation.md`), the
    /// third of the modals. Read through [`elicit`](Self::elicit).
    elicit: Option<ElicitPrompt>,
    /// Server questions that came while a modal was open, oldest first.
    pending_elicits: VecDeque<McpQuestion>,
    /// Requests that arrived while one was already open (two agents asking at
    /// once), oldest first — each opens as the one before it resolves.
    pending_permissions: VecDeque<PermissionRequest>,
    /// Ids of requests dropped without an answer (Esc, `/clear`), drained by
    /// the boundary and released on the gate so no tool thread parks forever —
    /// see [`take_abandoned_permissions`](Self::take_abandoned_permissions).
    abandoned_permissions: Vec<String>,
    /// The session's permission posture (`manual`/`edit`) — pinned at the
    /// footer's right edge, toggled with Ctrl+A. `None` while permissions are
    /// disabled (`ALTER_ZERO_PERMISSIONS=0`), which hides the segment and
    /// makes the toggle explain itself instead. Injected at startup and kept
    /// in sync by the boundary (the gate owns the live rules); see
    /// `docs/tools/permissions.md`.
    permission_mode: Option<PermissionMode>,
}

impl App {
    /// A fresh app: empty input, not streaming.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Is an AI reply currently being streamed?
    #[must_use]
    pub const fn is_streaming(&self) -> bool {
        self.streaming.is_some()
    }

    /// Is an **inline modal** open — a tool-permission prompt
    /// ([`permission`](Self::permission)), an `AskUserQuestion` call
    /// ([`ask`](Self::ask)) or an MCP server's question
    /// ([`elicit`](Self::elicit))? They queue behind each other, so at most
    /// one ever is.
    ///
    /// One definition of "a thread is parked on the user", because three
    /// places have to agree on it: [`on_key`](Self::on_key) routes the modal
    /// ahead of everything but the two read-only overlays,
    /// [`crate::ui::region_is_modal`] paints and re-pins its region (and
    /// notes the one-way scrolls its close must purge), and
    /// [`overlay_esc_backtracks`](Self::overlay_esc_backtracks) refuses to
    /// rewind a conversation that parked thread is still holding. A second
    /// hand-rolled copy of the predicate is exactly the drift the shared one
    /// exists to prevent.
    #[must_use]
    pub const fn modal_open(&self) -> bool {
        self.permission.is_some() || self.ask.is_some() || self.elicit.is_some()
    }

    /// The [`history`](Self::history) mutation generation: unchanged by
    /// appends, bumped by every clear/replace/truncate/pop — see the field
    /// docs. `(generation, history.len())` pins a rendered prefix exactly.
    #[must_use]
    pub const fn history_generation(&self) -> u64 {
        self.history_generation
    }

    /// Bump [`history_generation`](Self::history_generation) without touching
    /// history: what a change to the way history is *rendered* needs.
    ///
    /// The Ctrl+O transcript's cache freezes a prefix of rendered rows pinned
    /// on `(generation, width, cwd)`, which is exactly right for a history
    /// that only grows — but a `/settings` row can change what those rows
    /// **are** without changing what is in them. Turning **Show images** off
    /// is the case that needs it: the inline view purge-rebuilds and drops
    /// the pictures, while a warm transcript cache would keep serving the
    /// rows that still reserve them (`docs/rendering/images.md`).
    pub fn invalidate_rendered_history(&mut self) {
        self.history_rewritten(0);
    }

    /// Note that [`history`](Self::history) was changed some other way than
    /// by growing, its first `kept` items left exactly as they were: the one
    /// place [`history_generation`](Self::history_generation) moves, so no
    /// rewrite can forget to say what it kept.
    fn history_rewritten(&mut self, kept: usize) {
        self.history_generation += 1;
        self.history_rewrites
            .retain(|&(_, standing)| standing < kept);
        self.history_rewrites.push((self.history_generation, kept));
    }

    /// How many of the leading [`history`](Self::history) items are the ones
    /// that stood there at `generation` — all of them while it is still the
    /// current one.
    ///
    /// A rewind only takes items off the end, so whatever was rendered from
    /// the ones above the cut is as good as it was: the Ctrl+O transcript's
    /// cache keeps those rows instead of rendering the conversation again
    /// (`docs/rendering/tool-view-performance.md`).
    #[must_use]
    pub fn history_standing_since(&self, generation: u64) -> usize {
        self.history_rewrites
            .iter()
            .find(|&&(began, _)| began > generation)
            .map_or(self.history.len(), |&(_, kept)| kept)
    }

    /// Inject the wall-clock used to stamp recorded items (called once at the I/O
    /// boundary in `main.rs`). Each recorded message/tool then stores `clock()`'s
    /// value, which is shown **only** in the Ctrl+O transcript.
    pub fn set_clock(&mut self, clock: fn() -> String) {
        self.clock = Some(clock);
    }

    /// Inject the host's Unix clock, in seconds (called once at the I/O
    /// boundary, the [`set_clock`](App::set_clock) pattern): a goal's
    /// creation and update times, and the instant a turn's receipt says it
    /// finished at (`docs/screen/status-indicator.md` *The finish time*).
    pub fn set_unix_clock(&mut self, clock: fn() -> i64) {
        self.unix_clock = Some(clock);
    }

    /// Seed the input history from the persistent file at startup (called once
    /// at the I/O boundary, the [`set_clock`] pattern): both ↑/↓ recall and
    /// Ctrl+R search then span past sessions. See `docs/input/history-persistence.md`.
    ///
    /// [`set_clock`]: App::set_clock
    pub fn seed_input_history(&mut self, entries: Vec<String>) {
        self.input_history.seed(entries);
    }

    /// Drain the inputs recorded this session that are not yet on disk, for the
    /// boundary to append to the persistent history file (called once per loop
    /// iteration beside `recorder.sync`). See `docs/input/history-persistence.md`.
    pub fn take_unpersisted_inputs(&mut self) -> Vec<String> {
        self.input_history.take_unpersisted()
    }

    /// Inject the session context shown in the footer under the input box
    /// (called once at the I/O boundary in `main.rs`, like [`set_clock`]):
    /// the backend's model name and the display-ready working directory.
    ///
    /// [`set_clock`]: App::set_clock
    /// The project directory a permission rule's "don't ask again … in
    /// {dir}" clause points at, since the allowlist is per project
    /// (`docs/tools/permissions.md`, `docs/extensions/mcp.md`): the one the
    /// rules are kept for ([`App::set_rules_dir`]), else the one the footer
    /// names. `None` until the boundary injects the session info.
    #[must_use]
    pub fn project_dir(&self) -> Option<&str> {
        self.rules_dir
            .as_deref()
            .or_else(|| self.session.as_ref().map(|info| info.cwd.as_str()))
    }

    /// Name `dir` as the directory the permission rules are kept for, when
    /// it is not the working directory: a switch within the repository leaves
    /// them with the directory the project's work started in
    /// (`docs/sessions/worktree.md`, `docs/sessions/cd.md`).
    pub fn set_rules_dir(&mut self, dir: Option<String>) {
        self.rules_dir = dir;
    }

    /// Name the branch checked out in the working directory, or `None` when
    /// it is not a checkout or its HEAD is detached — the boundary reads it
    /// (`docs/screen/footer.md`).
    pub fn set_git_branch(&mut self, branch: Option<String>) {
        self.git_branch = branch;
    }

    /// The branch the footer's workspace row names after the cwd, if any.
    #[must_use]
    pub fn git_branch(&self) -> Option<&str> {
        self.git_branch.as_deref()
    }

    /// Name the backend's model and the working directory. Whose model it is
    /// follows in [`set_model_provider`](Self::set_model_provider): the last
    /// model's provider is dropped here.
    pub fn set_session_info(&mut self, model: impl Into<String>, cwd: impl Into<String>) {
        let model = model.into();
        // Another model counts in another tokenizer: what the reports taught
        // about the last one's no longer holds (docs/context/token-estimate.md).
        if self
            .session
            .as_ref()
            .is_some_and(|session| session.model != model)
        {
            self.context_meter.model_changed();
        }
        self.session = Some(SessionInfo {
            model,
            provider: None,
            cwd: cwd.into(),
        });
    }

    /// Say which provider serves the session's model, for the footer
    /// (`docs/screen/footer.md`). It is a key of the user's file, so white
    /// space folds to one space, control characters go, and what is left blank
    /// is `None`. A no-op with no session info.
    pub fn set_model_provider(&mut self, provider: Option<String>) {
        if let Some(session) = &mut self.session {
            session.provider = provider.and_then(|provider| {
                let words: Vec<&str> = provider
                    .split(|c: char| c.is_whitespace() || c.is_control())
                    .filter(|word| !word.is_empty())
                    .collect();
                (!words.is_empty()).then(|| words.join(" "))
            });
        }
    }

    /// Inject the active model's reasoning capability + mode (a `/model`
    /// switch, the startup seed, or the boundary's support probe) — `None`
    /// for a model with no reasoning, which also blanks the footer's mode,
    /// makes Ctrl+T explain instead of cycle, and closes an open `/effort`
    /// page, which has no ladder left to show. A new ladder under that page
    /// needs nothing here: its stops are derived per draw and its knob holds
    /// a mode, not a position (`docs/slash-commands/effort.md`). See `docs/llm/reasoning.md`.
    pub fn set_thinking(&mut self, thinking: Option<(ReasoningSupport, ThinkingMode)>) {
        let persistent = stays_persistent(self.wants_persistent(), thinking.as_ref());
        self.persistent_held = false;
        let before = self.thinking.as_ref().map(|state| state.lasting);
        self.thinking = thinking.map(|(support, mode)| ThinkingState {
            lasting: support.lasting(mode, before),
            support,
            mode,
            persistent,
        });
        if self.thinking.is_none() {
            self.effort_picker = None;
        }
    }

    /// Put the level where the boundary restored it: a conversation taken up
    /// again on the model the session already runs. A level the model does not
    /// have changes nothing.
    pub fn set_level(&mut self, mode: ThinkingMode) {
        if let Some(state) = self.thinking.as_mut()
            && state.support.modes().contains(&mode)
        {
            state.choose(mode);
        }
    }

    /// Inject the active model's speed tiers + selection (a `/model` switch,
    /// the startup seed, or the boundary's capability probe) — `None` for a
    /// model listing no tier, which also blanks the footer's tier word and
    /// takes the tier rows out of the palette. See `docs/llm/fast-mode.md`.
    pub fn set_speed(&mut self, speed: Option<SpeedState>) {
        self.speed = speed;
    }

    /// Whether the selected speed tier is being refused for now, so the
    /// footer can say so — injected before each draw, since the pause is the
    /// speed lane's and ends by the clock. See `docs/llm/fast-mode.md`.
    pub fn set_speed_paused(&mut self, paused: bool) {
        if let Some(state) = self.speed.as_mut() {
            state.paused = paused;
        }
    }

    /// A fast request was refused and its turn went on at standard speed
    /// (`docs/llm/fast-mode.md` *When a fast request is refused*): the toast
    /// that says so. A pause is over by itself and changes nothing here; a
    /// tier refused for good is deselected, as its own command would do it,
    /// for the loop to rebind and persist.
    pub fn speed_refused(&mut self, news: News) -> Toast {
        let (refusal, text, kind) = match news {
            News::Paused(refusal, lasts) => {
                let millis = u64::try_from(lasts.as_millis()).unwrap_or(u64::MAX);
                let text = format!("Fast mode paused for {}", format_timeout(millis));
                (refusal, text, ToastKind::Info)
            }
            News::Off(refusal) => {
                if let Some(state) = self.speed.as_mut() {
                    state.tier = None;
                    state.paused = false;
                }
                (refusal, "Fast mode off".to_string(), ToastKind::Error)
            }
        };
        let model = self
            .session
            .as_ref()
            .map_or("this model", |session| session.model.as_str());
        let why = match refusal {
            Refusal::Limited(_) => "rate limit reached".to_string(),
            Refusal::Overloaded(_) => "the API is overloaded".to_string(),
            Refusal::NoAccess => format!("no access to it for {model} on this account"),
            Refusal::Unserved => format!("{model} doesn't take it here"),
        };
        Toast {
            text: format!("{text}: {why}"),
            kind,
        }
    }

    /// Ctrl+T: advance the thinking mode through the model's cycle and
    /// hand the loop the new mode ([`Action::SetThinking`]) — or leave
    /// persistent mode for the level behind it ([`Action::SetPersistent`],
    /// `docs/llm/persistent-mode.md`), or, on a model with no reasoning, an
    /// explanatory transient toast.
    fn cycle_thinking(&mut self) -> Action {
        let persistent = self.is_persistent();
        let Some(state) = self.thinking.as_mut() else {
            return Action::Toast(self.no_thinking_notice());
        };
        // Either way the mode is over, one still waiting to come on too: the
        // user went for a level.
        state.persistent = false;
        self.persistent_held = false;
        if persistent {
            // The level behind it is the first stop: leaving the mode for
            // that changes nothing else.
            return Action::SetPersistent;
        }
        state.choose(state.support.next_mode(state.mode));
        Action::SetThinking(state.mode)
    }

    /// A tier's palette command (`/fast`, `/ultrafast`, …): toggle it
    /// through the model's speed state ([`SpeedState::toggle`]) and hand the
    /// loop the new selection ([`Action::SetSpeed`]). The row exists only
    /// while [`App::speed`] lists the tier — nothing clears the state
    /// between one keystroke's row build and its dispatch — so a state that
    /// is gone is a no-op rather than a toast about a row that was just
    /// shown. See `docs/llm/fast-mode.md`.
    fn toggle_speed_tier(&mut self, tier: &ServiceTier) -> Action {
        match self.speed.as_mut() {
            Some(state) => Action::SetSpeed(state.toggle(&tier.id)),
            None => Action::None,
        }
    }

    /// Raise a transient [`Toast`] above the box (replacing any current one). The
    /// message self-clears after a few seconds — the *when* is timed at the I/O
    /// boundary (`main.rs`'s `toast_deadline`), so this only records *what* to
    /// show. Deliberately **not** pushed to [`history`](Self::history): a toast is
    /// UI, never conversation. See `docs/screen/toast.md`.
    pub fn show_toast(&mut self, text: impl Into<String>, kind: ToastKind) {
        self.toast = Some(Toast {
            text: text.into(),
            kind,
        });
        self.toast_raised = true;
    }

    /// Drop the live toast (the boundary's expiry, and `/clear`).
    pub fn clear_toast(&mut self) {
        self.toast = None;
    }

    /// The transient toast currently shown above the box, if any — read by the
    /// renderer (`ui::toast_rows`/`toast_line`).
    #[must_use]
    pub const fn toast(&self) -> Option<&Toast> {
        self.toast.as_ref()
    }

    /// The current timestamp from the injected clock, or empty when none is set
    /// (the unit-test default — so equality tests on recorded items still hold).
    fn now_stamp(&self) -> String {
        self.clock.map_or_else(String::new, |clock| clock())
    }

    /// Record a message of `role` in the history, stamped with the injected
    /// clock — the one place a [`HistoryItem::Message`] is built, so every
    /// recording path (user echo, assistant text, notices, shell headers)
    /// stays in one shape.
    fn record_message(&mut self, role: Role, text: impl Into<String>) {
        self.record_message_with_images(role, text, Vec::new());
    }

    /// [`record_message`](Self::record_message) with image attachments — the
    /// submit path threads the turn's Ctrl+V temp-file paths onto the user
    /// message so later turns' context can re-send them (`docs/context/context.md`).
    fn record_message_with_images(
        &mut self,
        role: Role,
        text: impl Into<String>,
        images: Vec<PathBuf>,
    ) {
        let timestamp = self.now_stamp();
        self.history.push(HistoryItem::Message(Message {
            role,
            text: text.into(),
            timestamp,
            images,
            queued: false,
            answering: Vec::new(),
        }));
    }

    /// The text of the last assistant message on **the conversation the screen
    /// is showing**, if any non-empty one exists — what `/copy` writes to the
    /// clipboard. Our turn model splits assistant prose around tool calls, so
    /// this is the last recorded assistant *segment*, mirroring codex's
    /// `last_agent_markdown` (likewise the latest agent message). The
    /// in-progress streaming buffer is not considered — only finished history.
    /// `None` (the nothing-to-copy path) when there's no assistant message, or
    /// the latest one is empty. See `docs/slash-commands/copy.md`.
    ///
    /// Inside an **agent session view** that conversation is the viewed
    /// agent's own transcript, not [`history`](Self::history) — the
    /// [`viewed_agent`](Self::viewed_agent) branch `ui::context_lines` and
    /// `ui::agent_transcript_lines` already take. Copying the lead's last
    /// answer while the screen shows a subagent's was the reported bug
    /// (`docs/agents/agent-view-streaming.md`).
    #[must_use]
    pub fn last_assistant_text(&self) -> Option<String> {
        let history = self
            .viewed_agent()
            .map_or(self.history.as_slice(), |run| run.history.as_slice());
        let latest = history.iter().rev().find_map(|item| match item {
            HistoryItem::Message(m) if m.role == Role::Assistant => Some(m.text.as_str()),
            // Sent from the middle of a turn, and on screen as a reply.
            HistoryItem::Tool(call) => call.sent_message(),
            _ => None,
        })?;
        (!latest.is_empty()).then(|| latest.to_string())
    }

    /// Inject the active backend's system prompt (from
    /// `ReplySource::system_prompt`, at startup and on a `/model` switch) so
    /// the Ctrl+D view shows the whole context window. See `docs/context/context.md`.
    pub fn set_system_prompt(&mut self, prompt: Option<String>) {
        self.system_prompt = prompt;
    }

    /// Inject the auto mode classifier's rendered task context (from
    /// `ReplySource::classifier_context`, pulled per draw while the Ctrl+D
    /// view's classifier page is open) so the pure view can show what the
    /// next verdict reads.
    /// See `docs/tools/permissions.md`.
    pub fn set_classifier_context(&mut self, context: Option<String>) {
        self.classifier_context = context;
    }

    /// The injected classifier task context, if any
    /// ([`set_classifier_context`](Self::set_classifier_context)).
    #[must_use]
    pub fn classifier_context(&self) -> Option<&str> {
        self.classifier_context.as_deref()
    }

    /// Inject the auto mode classifier's system prompt (from
    /// `ReplySource::classifier_system_prompt`, beside every
    /// [`set_system_prompt`](Self::set_system_prompt)) so the Ctrl+D
    /// classifier page can show the rubric above the block.
    /// See `docs/tools/permissions.md`.
    pub fn set_classifier_system_prompt(&mut self, prompt: Option<String>) {
        self.classifier_system_prompt = prompt;
    }

    /// The injected classifier system prompt, if any
    /// ([`set_classifier_system_prompt`](Self::set_classifier_system_prompt)).
    #[must_use]
    pub fn classifier_system_prompt(&self) -> Option<&str> {
        self.classifier_system_prompt.as_deref()
    }

    /// Inject the prompt a launched subagent is sent (from
    /// `ReplySource::agent_system_prompt`, beside every
    /// [`set_system_prompt`](Self::set_system_prompt)) so the agent session
    /// view's Ctrl+D shows it — the main prompt plus the subagent note. See
    /// `docs/agents/agent-tool.md`.
    pub fn set_agent_system_prompt(&mut self, prompt: Option<String>) {
        self.agent_system_prompt = prompt;
    }

    /// Inject the briefing a launched subagent opens on (from
    /// `ReplySource::agent_system_reminder`, beside every
    /// [`set_agent_system_prompt`](Self::set_agent_system_prompt)) so the
    /// agent session view's Ctrl+D leads with it. See `docs/agents/subagents.md`.
    pub fn set_agent_system_reminder(&mut self, reminder: Option<String>) {
        self.agent_system_reminder = reminder;
    }

    /// Inject the project's rendered AGENTS.md instructions (from
    /// `project_doc::load_user_instructions`, at startup and refreshed at
    /// every turn start) so the context derivation, the Ctrl+D view, and the
    /// token estimate all carry them. See `docs/context/project-doc.md`.
    pub fn set_user_instructions(&mut self, instructions: Option<String>) {
        self.user_instructions = instructions;
    }

    /// Inject the `<system-reminder>`'s listing sections (from
    /// `subagents::listing_sections` — the skills listing and the agent-type
    /// listing, rendered at the boundary at startup, at every turn's rescan,
    /// and whenever a setting changes what is offered) so the context
    /// derivation, the Ctrl+D view, and the token estimate all carry them.
    /// See `docs/extensions/skills.md`, `docs/agents/subagents.md`.
    pub fn set_listings(&mut self, listings: Option<String>) {
        self.listings = listings;
    }

    /// Record a finished user message in the history.
    pub fn record_user_message(&mut self, text: &str) {
        self.record_user_message_with_images(text, Vec::new());
    }

    /// Record a finished user message together with its Ctrl+V image
    /// attachments — the submit path, so the message keeps its images for the
    /// conversation context and the session file (`docs/context/context.md`).
    pub fn record_user_message_with_images(&mut self, text: &str, images: Vec<PathBuf>) {
        // Only the opening submission gets a goal cell. The prompt hooks
        // may still be pending when an ordinary mid-turn steer arrives.
        let role = if self.submitting_goal() && !self.turn_active() {
            Role::UserGoal
        } else {
            Role::User
        };
        self.record_message_with_images(role, text, images);
    }

    /// [`record_user_message_with_images`](Self::record_user_message_with_images)
    /// for a message sent while a turn was still running, whether that turn
    /// took it or the next one opens on it ([`Message::queued`]), and what it
    /// answers ([`Message::answering`]).
    pub fn record_queued_message(
        &mut self,
        text: &str,
        answering: Vec<String>,
        images: Vec<PathBuf>,
    ) {
        self.record_user_message_with_images(text, images);
        if let Some(HistoryItem::Message(message)) = self.history.last_mut() {
            message.queued = true;
            message.answering = answering;
        }
    }

    /// Record a system notice (from a slash command) in the history, so it
    /// repaints on resize like any other message. The loop also commits it to
    /// scrollback. Mirrors [`record_user_message`](App::record_user_message) for
    /// [`Action::Notice`].
    pub fn record_system_message(&mut self, text: &str) {
        self.record_message(Role::System, text);
    }

    /// Record a red error notice in the history (so a resize repaints it), like
    /// [`record_system_message`](App::record_system_message) but [`Role::Error`]. Used
    /// for a Ctrl+V clipboard
    /// failure — codex's `new_error_event`. See `docs/input/image-paste.md`.
    pub fn record_error_message(&mut self, text: &str) {
        self.record_message(Role::Error, text);
    }

    /// Wipe the conversation to a fresh slate — the `/clear` effect. History,
    /// any in-flight turn state (the streaming buffer, a running tool, the
    /// live status), and the queued backlog all go, and *nothing* is recorded
    /// — no partial, no interrupt notice, no summary: the user asked for a
    /// blank screen, not a finished turn. Mid-turn the loop also kills the
    /// backend and drains its channel before repainting (`main.rs`), so a
    /// stale chunk can't repopulate the cleared state. (Codex instead
    /// *disables* `/new`/`/clear` while a task runs — `available_during_task`
    /// — killing is our deliberate divergence.) The ↑-recall input history
    /// survives: drafts aren't part of the conversation
    /// (`clear_command_keeps_the_recall_history`).
    fn clear_conversation(&mut self) {
        self.goals = goal::GoalState::default();
        self.goal_page = None;
        // Persistent mode was the conversation's own, and so was a ChatGPT
        // model's `ultra`; the boundary's `Clear` arm rebinds the backend to
        // match (docs/llm/persistent-mode.md, docs/llm/ultra.md).
        self.persistent_held = false;
        if let Some(state) = self.thinking.as_mut() {
            state.start_over();
        }
        self.history.clear();
        self.history_rewritten(0);
        self.history_epoch += 1;
        // The open-elsewhere notice was about the conversation that just
        // went: whatever replaces it is this process's, unless the boundary
        // shows the notice again over it (docs/sessions/session-lock.md).
        self.open_elsewhere = None;
        // The group's calls went with the history they were held in.
        self.drop_tool_group();
        // A cleared slate holds no tasks — the boundary resets the shared
        // registry beside this (docs/tools/task-tools.md).
        self.tasks = crate::tasks::TaskStore::default();
        self.streaming = None;
        self.compact_buffer = None;
        // An open thinking phase goes with the rest of the in-flight turn —
        // the user asked for a blank screen (docs/rendering/thinking-stream.md).
        self.drop_reasoning();
        // A fresh slate — but the system prompt and the standing AGENTS.md
        // instructions still ride the next request, so the gauge re-seats on
        // the estimate rather than hard-zeroing (a bare session still reads
        // 0).
        self.refresh_context_used();
        // The last request described the conversation that just went; what
        // the session spent stays in the ledger (`docs/context/context-usage.md`).
        self.last_usage = None;
        self.tool_queue.clear();
        self.tool_drafts.clear();
        self.status = None;
        // A message the running turn never got to read goes with it: the user
        // asked for a blank screen (docs/input/queue.md).
        self.steered.clear();
        // The wiped batches' image attachments will never dispatch — record
        // their temp files as discarded so the boundary removes them.
        for entry in self.queued.drain(..) {
            if let QueuedTurn::Messages { images, .. } = entry {
                self.discarded_images
                    .extend(images.into_iter().map(|(_, path)| path));
            }
        }
        self.file_search = None;
        self.skill_picker = None;
        self.undo_floor = 0;
        // A cleared slate shows nothing lingering above the box.
        self.toast = None;
        // The background shells go too, those that have ended with the
        // conversation they ran in — the loop's Clear arm kills the running
        // processes; wiping the state here means the late Exited events find
        // nothing and owe no notice (docs/tools/background.md).
        self.background.clear();
        self.finished_shells.clear();
        self.background_view = None;
        self.background_focus = false;
        self.pending_bg.clear();
        // And the subagents — the loop's Clear arm kills their threads via
        // the registry; the wiped roster drops the late events
        // (docs/agents/agent-tool.md).
        self.agents.clear();
        // …and the retired ones: the conversation that knew their ids is
        // gone, so nothing may bring them back (docs/agents/agent-tools.md).
        self.retired_agents.clear();
        self.early_agent_notes.clear();
        self.agents_generation += 1;
        self.agent_group = None;
        self.agent_selection = None;
        self.agent_selection_memory = None;
        self.agent_view = None;
        self.pending_agents.clear();
        // The blocked tool threads are reaped by the loop's Clear arm (their
        // cancel token trips); the prompt they were waiting on goes with them
        // (docs/tools/permissions.md). The composer keeps its draft, as `/clear`
        // always has — the discards restore it first. The ask modal and its
        // queue go the same way (docs/tools/ask.md).
        self.discard_permissions();
        self.discard_asks();
        self.discard_elicits();
    }
}

/// One ↑/↓ step of a selection over `len` rows, **wrapping at the ends**:
/// down from the last row lands on the first, up from the first on the last —
/// the shared grammar of every selection list (the palette, the `@`/`$`
/// pickers, the inline menus, the `/resume` picker, the permission/ask
/// modals, the ↓ shell manager). An empty list pins 0, and a stale index past
/// the end re-enters from the last real row. Only single steps wrap — the
/// jump keys (PageUp/PageDown/Home/End) still clamp, and the history-style
/// walks (↑ recall, Ctrl+R, the Esc-Esc backtrack, the footer's roster walk)
/// keep their own saturating grammar.
fn wrap_step(selected: usize, len: usize, delta: isize) -> usize {
    let Some(last) = len.checked_sub(1) else {
        return 0;
    };
    let current = selected.min(last) as isize;
    (current + delta).rem_euclid(len as isize) as usize
}

#[cfg(test)]
mod tests;
