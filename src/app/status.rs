//! The turn's live accounting: the [`TurnStatus`] the spinner line renders, the
//! token tally it counts into, and the [`TurnSummary`] committed when the turn
//! ends. See `docs/screen/status-indicator.md`.

use super::*;

/// Which way the live token tally is moving, selecting the arrow glyph in the
/// status line: [`Down`] (`↓`) while the reply streams (output tokens), flipping
/// to [`Up`] (`↑`) right after a tool result (its output "uploaded" back). The
/// tally itself is cumulative and never resets when the arrow flips.
///
/// [`Down`]: TokenArrow::Down
/// [`Up`]: TokenArrow::Up
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenArrow {
    /// `↓` — output tokens, while the reply text streams.
    Down,
    /// `↑` — after a tool result is folded back in.
    Up,
}

/// The live status of the turn in flight, shown as a codex-style status line in
/// the strip above the input box (`● {verb}… ({elapsed}s · {arrow} {n} tokens ·
/// Thinking for {m}s)`). `Some` on [`App`] from [`App::begin_stream`] until the
/// turn ends; see `docs/screen/status-indicator.md`.
///
/// `verb`/`done_verb`, `tokens`, and `arrow` are pure turn state. `elapsed` and
/// `thinking` are **written by the I/O boundary each frame**
/// ([`App::set_status_times`]) — time is impure, so it never reaches the pure
/// core except as these already-computed values (mirrors the timestamp clock).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnStatus {
    /// The whimsical working verb the line wears right now (e.g. `Hatching`) —
    /// moved on every [`VERB_ROTATION`] by [`App::set_status_times`] when the
    /// turn [rotates](Self::rotates_from).
    pub verb: &'static str,
    /// The past tense of [`verb`](Self::verb) (e.g. `Hatched`), which the
    /// committed summary opens with. Always rotated together with it, so the
    /// summary names the verb the line last wore.
    pub done_verb: &'static str,
    /// The [`STATUS_VERBS`] index this turn's line opened on, when
    /// [`App::set_status_times`] rotates its verb with the turn's clock.
    /// `None` leaves the verb exactly as given: a fixed-verb turn — a `!`
    /// shell's `Running`, a `/compact`'s `Compacting` — whose verb names the
    /// operation rather than a mood, or a copy whose owner does the rotating
    /// (the agent session view's per-draw status, `ui::agent_view_status`).
    pub rotates_from: Option<usize>,
    /// Cumulative token estimate for the whole turn (text **and** tool output);
    /// never reset mid-turn. Shown only when > 0.
    pub tokens: usize,
    /// Which arrow the tally shows (`↓` streaming / `↑` after a tool).
    pub arrow: TokenArrow,
    /// Time since the turn was submitted — set by the boundary each frame. The
    /// renderer derives both the displayed whole seconds and the verb's shimmer
    /// phase from it (sub-second resolution drives the wave).
    pub elapsed: Duration,
    /// How long the *current* thinking phase has run, or `None` when not thinking
    /// — set by the boundary each frame. `Some` renders the `Thinking for Ns`
    /// suffix; cleared the moment thinking ends.
    pub thinking: Option<Duration>,
    /// Whether this is a `!` shell-command turn ([`App::begin_shell`]). A shell
    /// turn ends **without** a `"{verb} for Ns"` summary — the committed cell
    /// is its own record ([`App::end_turn`] returns `None`). See
    /// `docs/input/shell-command.md`.
    pub shell: bool,
    /// Set while a failed request is being retried — the connection/send failed
    /// (or a transient status came back) before any content streamed, so the
    /// backend is reconnecting. Rendered as a `retrying {attempt}/{max}` clause
    /// in the status line and cleared the moment content arrives ([`App::push_chunk`]
    /// / [`App::push_thinking`]). Set by [`App::set_retry`] from the backend's
    /// [`crate::stream::StreamEvent::Retrying`]. See `docs/llm/llm.md`.
    pub retry: Option<RetryInfo>,
    /// Set while the backend **waits for a lost connection**: no connection
    /// could be made to the provider, and the request is re-sent every few
    /// seconds for as long as that lasts (`docs/llm/offline.md`). Rendered as the
    /// amber `Waiting for internet…` verb and an `offline for Ns` clause,
    /// with the `No connection to {host}` row hanging under the line. Set by
    /// [`App::set_offline`] from the backend's
    /// [`crate::stream::StreamEvent::Offline`], cleared the moment the host
    /// answers — content, a tool round, or a bounded retry announcement.
    /// Never `Some` beside [`retry`](Self::retry).
    pub offline: Option<OfflineInfo>,
    /// The tip this turn's line is showing — or last drew, while something
    /// hides it — once the turn has run [`crate::tips::TIP_DELAY`]; drawn by
    /// [`App::set_status_times`] (`docs/screen/tips.md`). `None` until then, and
    /// for every status built with no turn behind it (a preview, a copy).
    pub tip: Option<ShownTip>,
    /// The MCP server the turn is waiting on for its prompt's text, before
    /// the model has been asked anything ([`App::loading_prompt`],
    /// `docs/extensions/mcp-prompts.md`).
    pub loading: Option<String>,
}

/// A live retry indicator for the status line: the 1-based retry number and the
/// ceiling (`retrying {attempt}/{max}`). See [`TurnStatus::retry`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryInfo {
    /// Which retry this is (1-based — the first retry is `1`).
    pub attempt: u32,
    /// The maximum number of retries ([`crate::llm::retry::MAX_RETRIES`]).
    pub max: u32,
}

/// A live **lost-connection** indicator (`docs/llm/offline.md`): which host
/// cannot be reached, how many connection attempts have failed since it
/// last answered, and when the wait began — the turn's own clock reading
/// (`TurnStatus::elapsed`, or an agent's runtime) at the first announcement,
/// so `offline for Ns` is one subtraction off the clock the boundary already
/// injects rather than a second clock of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfflineInfo {
    /// The host (and port, when the URL names one) the request was for.
    pub host: String,
    /// Connection attempts that have failed in a row (1-based: the first
    /// announcement says one attempt failed).
    pub attempts: u32,
    /// The turn clock's reading when the outage began.
    pub began: Duration,
}

impl OfflineInfo {
    /// How long the host has been gone, given the turn clock's reading
    /// `now` (never negative — a clock that read earlier than the start
    /// answers zero).
    #[must_use]
    pub fn duration(&self, now: Duration) -> Duration {
        now.saturating_sub(self.began)
    }
}

impl TurnStatus {
    /// The host answered: whatever the request was waiting on — a bounded
    /// retry's backoff or a lost connection — is over, so both live
    /// indicators come down together. Content, a tool round and the
    /// announcements themselves all call this first.
    pub(super) fn recovered(&mut self) {
        self.retry = None;
        self.offline = None;
    }
}

/// A turn's summary — a finished turn's, or an interrupted one's receipt under
/// its notice ([`App::interrupt_turn`]) — committed to scrollback as a dim
/// `"{verb} for {secs}s"` line and kept in [`App::history`] so it survives a
/// resize and lists in the Ctrl+O transcript (with a timestamp, like every
/// other item).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnSummary {
    /// The past tense of the verb the turn's status line wore last (e.g.
    /// `Hatched` after `Hatching…`) — [`TurnStatus::done_verb`] at turn end.
    /// A resumed older rollout may carry a verb from before the pairing
    /// (`Done`, `Finished`, …) or one the table has since retired
    /// (`Generated`, `Worked`, …).
    pub verb: &'static str,
    /// The turn's total wall-clock duration in whole seconds.
    pub secs: u64,
    /// Wall-clock stamp of when the turn finished. Recorded but not currently
    /// displayed — only user-message stamps show. See `docs/rendering/timestamps.md`.
    pub timestamp: String,
    /// How many background shells were still running when the turn ended —
    /// rendered as a `· {n} shells still running` suffix when non-zero
    /// (`Done for 22s · 3 shells still running`). Snapshotted at
    /// [`App::end_turn`] (or the interrupt); not persisted to the session
    /// file (a resumed session's shells are gone). See `docs/tools/background.md`.
    pub shells: usize,
    /// …and how many calls MCP servers were keeping as tasks, which the same
    /// suffix counts (`docs/extensions/mcp-tasks.md`).
    pub mcp_tasks: usize,
    /// The turn's **real** billed tokens (input + output summed over the
    /// turn's request rounds), from the provider's usage frames
    /// ([`App::apply_usage`]) — rendered as a `· {n} tokens` suffix. `0` when
    /// the backend reported none (the dummy, a `!` shell), which hides the
    /// clause. Persisted with the summary. See `docs/llm/prompt-caching.md`.
    pub tokens: usize,
    /// Tokens the turn's live tally counted on top of [`tokens`](Self::tokens)
    /// that no usage frame ever reported — the app's estimate. Only an
    /// **interrupted** turn has any: a provider reports a round's usage when
    /// the round ends, so the round the Esc cut short never does
    /// (`docs/input/interrupt.md`). Folded into the receipt's total, which is then
    /// marked `≈`; always `0` for a finished turn, whose receipt is never a
    /// guess. Persisted with the summary.
    pub estimated: usize,
    /// How many of those input tokens were served from the provider's prompt
    /// cache — the `({n} cached)` suffix beside `tokens` when non-zero, the
    /// visible proof caching is working. See `docs/llm/prompt-caching.md`.
    pub cached: usize,
    /// How many input tokens this turn **wrote** to the provider's prompt
    /// cache (explicit caching bills a write at a premium; an implicit one
    /// reports it or not) — the `({n} written)` half of the receipt's
    /// parenthetical when non-zero, so the turn that *primed* the cache
    /// shows it did. See `docs/llm/prompt-caching.md`.
    pub cache_write: usize,
    /// When the turn finished, in Unix seconds, from the injected clock
    /// ([`App::set_unix_clock`]). While it is known, [`timestamp`](Self::timestamp)
    /// is that instant on the local clock and the receipt shows it
    /// (`Hatched for 3s · 11:14 PM`). `None` without a clock, for a
    /// subagent's view, and for a turn recorded before the field existed,
    /// whose receipt shows no time. Persisted. See
    /// `docs/screen/status-indicator.md` *The finish time*.
    pub finished_at: Option<i64>,
}

/// The active model's reasoning state: what the `/v1/models` record said it
/// supports and the mode the user has cycled to (Ctrl+T). Lives on
/// [`App::thinking`]; the footer shows `mode.label()` beside the model name
/// and the boundary threads the mode into each request. See
/// `docs/llm/reasoning.md`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThinkingState {
    /// The capability parsed from the provider's model record.
    pub support: ReasoningSupport,
    /// The currently selected mode (defaults to medium where offered).
    pub mode: ThinkingMode,
    /// The level the next conversation starts at, and the one `config.json`
    /// keeps: `mode`, but for a ChatGPT model's `ultra`, which is its
    /// conversation's own (`docs/llm/ultra.md`).
    pub lasting: ThinkingMode,
    /// Whether **persistent mode** was turned on, to stand in the level's
    /// place on the wire (`docs/llm/persistent-mode.md`): [`App::is_persistent`]
    /// says whether it does, which takes tools as well. `mode` stays the level
    /// it was, which is what turning it off goes back to.
    pub persistent: bool,
}

impl ThinkingState {
    /// What the next request asks for: the level, or for a ChatGPT model's
    /// `ultra` the one its record names ([`ReasoningSupport::requested`]).
    #[must_use]
    pub fn requested(&self) -> ThinkingMode {
        self.support.requested(self.mode)
    }

    /// Leave what was the conversation's own, as another one takes its place:
    /// persistent mode, and a ChatGPT model's `ultra` for the level under it.
    pub(super) fn start_over(&mut self) {
        self.mode = self.lasting;
        self.persistent = false;
    }

    /// Take up `mode`, a level the user chose or a conversation came back at.
    pub(super) fn choose(&mut self, mode: ThinkingMode) {
        self.lasting = self.support.lasting(mode, Some(self.lasting));
        self.mode = mode;
    }
}

impl App {
    /// Count a just-submitted user message into the live tally as **uploaded
    /// input** — the tokens grow and the arrow points `↑` (like a tool result
    /// folded back in, the reverse of streaming output). Called right after
    /// [`begin_stream`] with the turn's prompt, so the status shows
    /// `↑ N tokens` while the model spins up before its first chunk (the first
    /// [`push_chunk`] flips the arrow back to `↓`). The tally is **added to**,
    /// never reset (see `docs/screen/status-indicator.md`). No-op when no turn is in
    /// flight.
    ///
    /// [`begin_stream`]: App::begin_stream
    /// [`push_chunk`]: App::push_chunk
    pub fn count_user_input(&mut self, text: &str) {
        if let Some(status) = self.status.as_mut() {
            status.tokens += count_tokens(text);
            status.arrow = TokenArrow::Up;
        }
    }
    /// Count a streamed reasoning delta into the live token tally (arrow down —
    /// it is model output, streaming) **without** touching the reply buffer.
    /// This is what keeps the count ticking while the status line shows
    /// `Thinking for Ns`. No-op when no turn is in flight.
    ///
    /// When a thinking phase is **open** ([`begin_reasoning`]) the delta also
    /// lands in its buffer, so the strip's live block shows the model thinking
    /// and the phase can settle into a `Thought for …` cell. With the
    /// display off no phase is ever opened, so this only counts — the
    /// pre-feature behaviour, unchanged. See `docs/rendering/thinking-stream.md`.
    ///
    /// [`begin_reasoning`]: App::begin_reasoning
    pub fn push_thinking(&mut self, chunk: &str) {
        if let Some(thought) = self.reasoning.as_mut() {
            thought.push(chunk);
        }
        if let Some(status) = self.status.as_mut() {
            status.tokens += count_tokens(chunk);
            status.arrow = TokenArrow::Down;
            // Reasoning is content too — the retrying request recovered.
            status.recovered();
        }
    }
    /// Count a streamed tool-call generation delta (the model emitting a tool
    /// call's `name`/`arguments` fragments) into the live token tally (arrow
    /// down — it is model output, streaming) **without** touching the reply
    /// buffer: the fragment is opaque JSON, never rendered. This keeps the
    /// status count ticking while the model *generates* a tool call, exactly
    /// like reasoning ticks it while the model thinks (see
    /// `docs/screen/status-indicator.md`). No-op when no turn is in flight.
    pub fn push_tool_call_progress(&mut self, chunk: &str) {
        if let Some(status) = self.status.as_mut() {
            status.tokens += count_tokens(chunk);
            status.arrow = TokenArrow::Down;
            // Generating the call is content too — a retrying request recovered.
            status.recovered();
        }
    }
    /// Fold one streamed piece of a call the model is **generating**
    /// ([`crate::stream::StreamEvent::ToolCallDelta`]): count it into the
    /// tally exactly as [`push_tool_call_progress`](App::push_tool_call_progress)
    /// does, and fold it into the round's drafts so a `write` previews as its
    /// content arrives (`docs/tools/write-streaming.md`). Returns whether the piece
    /// **opened a previewed call** — the boundary's cue to flush the
    /// streaming text before the cell goes up (*flush before you
    /// interleave*). No draft outside a reply, nor in a `/compact` turn,
    /// whose backend carries no tools.
    pub fn push_tool_call_fragment(&mut self, fragment: &crate::stream::ToolCallFragment) -> bool {
        self.push_tool_call_progress(&fragment.tally_text());
        if self.streaming.is_none() || self.is_compacting() {
            return false;
        }
        self.tool_drafts.push(fragment)
    }

    /// The calls the model is still generating this round, and the previewed
    /// ones the announced batch took over (`docs/tools/write-streaming.md`).
    #[must_use]
    pub fn tool_drafts(&self) -> &ToolDrafts {
        &self.tool_drafts
    }

    /// Fold one provider usage report (the round's final `usage` frame,
    /// [`crate::stream::StreamEvent::Usage`]) into the turn: accumulate the
    /// billed total and its cached share, and **snap the live tally to the
    /// accumulated real number** — replacing the estimate ticked so far,
    /// which never saw the system prompt or the re-sent context. Later
    /// estimates (the next round's stream) tick on top of the snapped base,
    /// and that round's own usage frame snaps again — so the tally is always
    /// "everything billed so far, plus the current round's live estimate".
    /// No-op when no turn is in flight. See `docs/llm/prompt-caching.md`.
    pub fn apply_usage(&mut self, usage: &crate::stream::TokenUsage) {
        if self.status.is_none() {
            return;
        }
        // One frame ends one round: this is where the round's `Thought for
        // …` cells trade their token estimate for the provider's own
        // `reasoning_tokens` (docs/rendering/thinking-stream.md).
        self.snap_round_reasoning(usage.reasoning);
        self.account_goal_usage(usage);
        // The `/context` page's Last request and Since launch rows
        // (docs/context/context-usage.md).
        self.last_usage = Some(*usage);
        self.usage_since_launch.record(usage);
        self.turn_usage_tokens += usize::try_from(usage.total()).unwrap_or(usize::MAX);
        self.turn_usage_cached += usize::try_from(usage.cached).unwrap_or(usize::MAX);
        self.turn_usage_cache_write += usize::try_from(usage.cache_write).unwrap_or(usize::MAX);
        if let Some(status) = self.status.as_mut() {
            status.tokens = self.turn_usage_tokens;
        }
        // The round's `input` is the provider's own count of the request's
        // whole context: the base the gauge reads from, the estimate of what
        // joins after it added on top, and — against the last report — a
        // lesson in how this provider counts (docs/context/token-estimate.md). A
        // compaction's request is the summarizer's, shaped unlike the
        // conversation's (no tools, the compact prompt): it measures neither.
        if !self.is_compacting() {
            let (estimate, images) = self.estimate_context();
            self.context_meter.measured(usage.input, estimate, images);
            let now = self.history_signature();
            self.context_base_at = Some(now);
            self.context_synced = Some(now);
            self.context_used = self.context_meter.reading(estimate);
        }
    }
    /// Record that a failed request is being retried, so the status line shows
    /// `retrying {attempt}/{max}` while the backend reconnects. The 1-based
    /// `attempt` and the ceiling `max` come straight from the backend's
    /// [`crate::stream::StreamEvent::Retrying`]. Cleared by the next
    /// [`push_chunk`](App::push_chunk)/[`push_thinking`](App::push_thinking) once
    /// content arrives. No-op when no turn is in flight. See `docs/llm/llm.md`.
    pub fn set_retry(&mut self, attempt: u32, max: u32) {
        if let Some(status) = self.status.as_mut() {
            // A retry means the host answered (badly): any outage is over.
            status.recovered();
            status.retry = Some(RetryInfo { attempt, max });
        }
    }
    /// Record that no connection could be made to `host` and the backend is
    /// waiting for it to come back — `attempts` connection attempts have
    /// failed so far — so the status line wears `Waiting for internet…` and
    /// the `No connection to {host}` row hangs under it (`docs/llm/offline.md`).
    /// The first announcement of an outage stamps the wait's start with the
    /// turn clock's current reading; the later ones move the count on and
    /// keep it. Comes straight from the backend's
    /// [`crate::stream::StreamEvent::Offline`]; cleared the moment the host
    /// answers (`TurnStatus::recovered`). No-op when no turn is in flight.
    pub fn set_offline(&mut self, host: &str, attempts: u32) {
        if let Some(status) = self.status.as_mut() {
            let began = status
                .offline
                .as_ref()
                .map_or(status.elapsed, |outage| outage.began);
            status.recovered();
            status.offline = Some(OfflineInfo {
                host: host.to_string(),
                attempts,
                began,
            });
        }
    }
    /// The lost-connection wait on screen, if any: inside an agent session
    /// view the **viewed agent's** (its strip is that agent's,
    /// `docs/agents/agent-view-streaming.md`), else the main turn's. What the status
    /// line's clause and the row under it are built from.
    #[must_use]
    pub fn offline(&self) -> Option<&OfflineInfo> {
        if let Some(run) = self.viewed_agent() {
            return run.offline.as_ref();
        }
        self.status.as_ref()?.offline.as_ref()
    }
    /// The live turn status, if a turn is in flight.
    #[must_use]
    pub const fn status(&self) -> Option<&TurnStatus> {
        self.status.as_ref()
    }
    /// Is a turn in flight (its status line should show)? True from
    /// [`begin_stream`] until the turn ends — drives the loop's per-second tick.
    ///
    /// [`begin_stream`]: App::begin_stream
    #[must_use]
    pub const fn turn_active(&self) -> bool {
        self.status.is_some()
    }
    /// Write the boundary-computed times onto the live status before a draw: how
    /// long the turn has run (`elapsed` — it also drives the verb's shimmer
    /// phase), and the current thinking-phase duration (`Some` while thinking,
    /// `None` otherwise). No-op when no turn is in flight. Time is impure, so it
    /// only ever reaches the status this way.
    ///
    /// A rotating verb moves on with the clock here too: every
    /// [`VERB_ROTATION`] of `elapsed` the line wears the next [`STATUS_VERBS`]
    /// entry, its past tense riding along as the summary's verb, and the walk's
    /// cursor follows so the next turn opens one verb further on. The boundary
    /// calls this once per draw and nowhere else, so the verb it sets *is* the
    /// verb on screen — a turn that ends a few milliseconds past a rotation no
    /// frame drew still settles on the verb the user saw
    /// (`docs/screen/status-indicator.md`). The spinner tip draws here too, for the
    /// same reason (`docs/screen/tips.md`).
    pub fn set_status_times(&mut self, elapsed: Duration, thinking: Option<Duration>) {
        if let Some(status) = self.status.as_mut() {
            status.elapsed = elapsed;
            status.thinking = thinking;
            if let Some(start) = status.rotates_from {
                let index = StatusVerb::rotated(start, elapsed);
                let verb = StatusVerb::at(index);
                status.verb = verb.working;
                status.done_verb = verb.done;
                self.verb_cursor = index + 1;
            }
        }
        // The tip under the line moves on the same clock — drawn the first
        // frame its slot is on screen, so the cursor moves only when a tip
        // is actually seen (docs/screen/tips.md).
        self.draw_tip(elapsed);
    }
    /// Inject the current running command's elapsed each frame (the
    /// [`set_status_times`](App::set_status_times) pattern — the clock lives at
    /// the boundary, started at the call's `ToolStart` / the `!` shell's
    /// launch). `None` when no command is running. Two readers: the running
    /// cell **displays** it — the `bash` cell's `+N lines (Ns · wait …)`
    /// clock row, the `!` shell's `⎿ Running… (Ns)` row
    /// ([`command_elapsed`](App::command_elapsed),
    /// `docs/tools/tool-streaming.md`) — and the preview delays the `(ctrl+b to run
    /// in background)` hint on it until a command has run a few seconds, so a
    /// fast command never flashes it
    /// ([`background_hint_elapsed`](App::background_hint_elapsed),
    /// `docs/tools/background.md`).
    pub fn set_command_elapsed(&mut self, elapsed: Option<Duration>) {
        self.command_elapsed = elapsed;
    }

    /// Inject the **animation frame clock** before a draw (the
    /// [`set_status_times`](App::set_status_times) pattern): time since the loop
    /// started, monotonically increasing. It is a *phase*, not a measurement —
    /// nothing displays it — so its epoch is arbitrary; what matters is that it
    /// advances, read at each frame — and the draw tick books one for a
    /// bullet's next edge ([`crate::ui::animation_frame_in`]).
    ///
    /// One clock for every blinking bullet, so a round's tool cells and its agent
    /// tree blink in unison rather than each on its own timer. Unlike the
    /// turn's `elapsed` it keeps running between turns, so a background agent's
    /// live cell animates too. See `docs/rendering/tool-pulse.md`.
    pub fn set_pulse(&mut self, pulse: Duration) {
        self.pulse = pulse;
    }

    /// The current animation phase — see [`set_pulse`](App::set_pulse). Zero
    /// until the boundary injects one (the unit-test default), which simply
    /// renders every blinking bullet shown — the top of its cycle.
    #[must_use]
    pub const fn pulse(&self) -> Duration {
        self.pulse
    }

    /// Start the live bullets' blink over at the frame clock's current
    /// reading: they are lit now, and for half a period
    /// (`ui::BulletBlink`, `docs/rendering/tool-pulse.md` *A cell opens lit*).
    pub fn restart_blink(&mut self) {
        self.blink_since = self.pulse;
    }

    /// The phase the live bullets blink on: how long the blink has run since
    /// it last started over ([`restart_blink`](App::restart_blink)), and the
    /// frame clock itself until it has.
    #[must_use]
    pub fn blink(&self) -> Duration {
        self.pulse.saturating_sub(self.blink_since)
    }
    /// The running command's elapsed **as the Ctrl+B hint's gate** — the
    /// injected [`command_elapsed`](App::command_elapsed), or `None` wherever
    /// the `(ctrl+b to run in background)` hint it delays must not show.
    /// Named for that one job: the plain getter answers what the setter set,
    /// and only this one is masked.
    ///
    /// `None` while a tool-permission prompt is open: the prompt owns
    /// every key, so Ctrl+B does nothing there — and the hint this gates would
    /// be advertising it (`docs/tools/permissions.md`). Nothing is really *running*
    /// while a call waits on the user, either. The ↓ manager band and **every**
    /// composer-replacing picker (`/model`, `/login`, `/settings`, `/hooks`,
    /// `/skills`, `/mascot`, `/spinner`, `/theme`, `/donate`, `/sponsor`,
    /// `/discord`, `/secrets`, `/export`, `/goal`, `/worktree`, `/effort`, `/context`, `/usage`) own every key
    /// the same way, so the running cell they keep visible above themselves
    /// stays hintless while one is open (`docs/tools/background.md`, `docs/llm/llm.md`,
    /// `docs/extensions/skills.md`, `docs/screen/mascot.md`, `docs/screen/spinner.md`, `docs/rendering/theme.md`,
    /// `docs/slash-commands/donate.md`, `docs/slash-commands/discord.md`, `docs/slash-commands/secrets.md`,
    /// `docs/slash-commands/export.md`, `docs/slash-commands/goal.md`,
    /// `docs/slash-commands/effort.md`, `docs/slash-commands/usage.md`).
    #[must_use]
    pub fn background_hint_elapsed(&self) -> Option<Duration> {
        if self.permission.is_some()
            || self.background_view.is_some()
            || self.model_picker.is_some()
            || self.key_onboarding.is_some()
            || self.settings_picker.is_some()
            || self.hooks_menu.is_some()
            || self.skills_menu.is_some()
            || self.mascot_picker.is_some()
            || self.spinner_picker.is_some()
            || self.theme_picker.is_some()
            || self.donate_picker.is_some()
            || self.sponsor_page.is_some()
            || self.discord_page.is_some()
            || self.secrets_page.is_some()
            || self.export_picker.is_some()
            || self.archive_confirm.is_some()
            || self.goal_page.is_some()
            || self.worktree_page.is_some()
            || self.effort_picker.is_some()
            || self.context_usage.is_some()
            || self.usage_page.is_some()
            || self.mcp_menu.is_some()
            || self.plugins_menu.is_some()
            || self.config_review.is_some()
            || self.open_elsewhere.is_some()
        {
            return None;
        }
        self.command_elapsed
    }
    /// How long the current running command has executed — exactly what
    /// [`set_command_elapsed`](App::set_command_elapsed) injected, `None` when
    /// no command is running (the boundary injects `None` at every
    /// resolution). This is what the running cell *displays*: the `bash`
    /// cell's `+N lines (Ns · wait …)` clock row — on its `⎿ Running…`
    /// row before any output — and the `!` shell's `⎿ Running… (Ns)`
    /// row (`ui::running_command_lines`, `docs/tools/tool-streaming.md`). It is the
    /// command's own clock, never the turn's — a `bash` call that starts a
    /// minute into a turn opens on `(0s)`, not on the status indicator's
    /// `60s` — and it is never masked: a picker or the ↓ band swallows
    /// Ctrl+B and so blanks the hint's gate
    /// ([`background_hint_elapsed`](App::background_hint_elapsed)), but keeps
    /// the running cell on screen above itself, still counting.
    #[must_use]
    pub const fn command_elapsed(&self) -> Option<Duration> {
        self.command_elapsed
    }
    /// Inject the streaming strip preview's row count before a draw (the
    /// [`set_status_times`] pattern): only the boundary's `ui::StreamRender`
    /// knows how many rows the preview renders — one for a normal reply, the
    /// whole forming block while a table streams — and `ui::preview_rows` /
    /// `ui::live_height` / `ui::cursor_position` must all reserve exactly what
    /// the strip draws. See `docs/rendering/table-streaming.md`.
    ///
    /// [`set_status_times`]: App::set_status_times
    pub fn set_stream_preview_rows(&mut self, rows: u16) {
        self.stream_preview_rows = rows;
    }
    /// The boundary-injected streaming-preview row count (see
    /// [`set_stream_preview_rows`]). A turn starts it at 1, the single-row
    /// preview; a draw injects 0 when the slot has no room, or when every row
    /// of the reply is in scrollback.
    ///
    /// [`set_stream_preview_rows`]: App::set_stream_preview_rows
    #[must_use]
    pub const fn stream_preview_rows(&self) -> u16 {
        self.stream_preview_rows
    }

    /// Record how many rows the strip's preview slot must keep open for the
    /// frame about to be drawn, its gap included (`ui::StripFloor::settle`):
    /// the rows a cell that just settled gave back, held blank so the
    /// composer does not rise (`docs/architecture/slow-stream.md`).
    pub fn set_strip_floor(&mut self, rows: u16) {
        self.strip_floor = rows;
    }

    /// The rows the preview slot keeps open, as last injected by
    /// [`set_strip_floor`](Self::set_strip_floor); 0 until a frame holds any.
    #[must_use]
    pub const fn strip_floor(&self) -> u16 {
        self.strip_floor
    }
}
