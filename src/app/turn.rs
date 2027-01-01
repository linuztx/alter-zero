//! The turn lifecycle: begin/stream/interrupt/finish, the status-line tally,
//! and the committed `Done for Ns` summary.
//! See `docs/screen/status-indicator.md` and `docs/input/interrupt.md`.

use super::*;

use chrono::{DateTime, Datelike, FixedOffset};

/// A status verb in both of its forms: the live one the spinner line
/// shimmers while a turn runs (`Hatching…`) and its past tense, which the
/// committed summary opens with (`Hatched for 12s`). One entry is one verb, so
/// a summary can never name a different verb than the line wore. See
/// `docs/screen/status-indicator.md`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatusVerb {
    /// The live form, drawn with a trailing `…` (`Hatching`).
    pub working: &'static str,
    /// Its past tense, the summary's first word (`Hatched`).
    pub done: &'static str,
}

impl StatusVerb {
    /// One [`STATUS_VERBS`] row — a constructor so the table reads one verb
    /// per line.
    const fn new(working: &'static str, done: &'static str) -> Self {
        Self { working, done }
    }

    /// The verb at `index` in the walk through [`STATUS_VERBS`], wrapping.
    #[must_use]
    pub fn at(index: usize) -> Self {
        STATUS_VERBS[index % STATUS_VERBS.len()]
    }

    /// The walk index a session opens on: the verb `pin` names — its live
    /// form, in any case, spaces trimmed (`ALTER_ZERO_FIRST_VERB`, for a run
    /// that must know each turn's word) — else the one `entropy` picks, so a
    /// session's first verb is random rather than always the table's first.
    /// A name the table does not hold is no pin. The entropy is the
    /// boundary's; this stays pure (`docs/screen/status-indicator.md` *The verb
    /// catalog*).
    #[must_use]
    pub fn opening_index(pin: Option<&str>, entropy: u64) -> usize {
        let pinned = pin.map(str::trim).and_then(|name| {
            STATUS_VERBS
                .iter()
                .position(|verb| verb.working.eq_ignore_ascii_case(name))
        });
        // `entropy % len < len`, so the narrowing is exact.
        pinned.unwrap_or((entropy % STATUS_VERBS.len() as u64) as usize)
    }

    /// The walk index a rotating line has reached `elapsed` into a turn that
    /// opened on `start`: one entry further per whole [`VERB_ROTATION`],
    /// wrapped into the table.
    #[must_use]
    pub fn rotated(start: usize, elapsed: Duration) -> usize {
        let len = STATUS_VERBS.len();
        let steps = elapsed.as_millis() / VERB_ROTATION.as_millis() % len as u128;
        // `steps < len`, so the narrowing is exact.
        (start % len + steps as usize) % len
    }
}

/// How long a turn's status line wears one verb before moving on to the
/// next [`STATUS_VERBS`] entry. Thirty seconds: a quick answer keeps a single
/// verb, so its summary names the one the user watched, while a long agentic
/// turn gets a fresh word every half minute — enough to show it is still
/// going without pulling the eye off the reply streaming above it. It is a
/// whole number of the verb's shimmer sweeps (two seconds each), so a swap
/// always lands at the start of a sweep, while the band is still off the
/// text. See `docs/screen/status-indicator.md`.
pub const VERB_ROTATION: Duration = Duration::from_secs(30);

/// The whimsical status verbs, walked in order: a turn's line opens on the
/// entry after the last one a line wore ([`App`]'s verb cursor) and moves to
/// the next every [`VERB_ROTATION`], and its summary reads the past tense of
/// whichever it wore last. Deterministic so the demo varies yet stays testable
/// — no RNG (mirrors how [`dummy_response`](crate::stream::dummy_response)
/// picks a reply).
///
/// The catalog's rules (`docs/screen/status-indicator.md` *The verb catalog*): a
/// word with some character, never one any program's progress line could
/// print (`Generating`, `Processing`), nor one the strip already means
/// something by (`Running`, `Waiting`, `Thinking`); a regular verb, so the
/// summary is its own past tense; short enough to read whole in an
/// 80-column terminal's `/spinner` preview; and enough of them that a single
/// turn runs half an hour before the line comes back to a word. Its first
/// entry is `Hatching` — the default mascot is a crested hatchling — where an
/// unseeded walk starts; a session starts wherever the boundary's random pick
/// puts it ([`App::seed_status_verbs`]), its agents and the `/spinner`
/// preview with it. The order walks a few themes in turn so neighbours
/// differ: the mascots, the kitchen, the workshop, the expedition, the
/// study, the alchemist's bench, the terminal, the ranch, the bandstand.
pub const STATUS_VERBS: &[StatusVerb] = &[
    StatusVerb::new("Hatching", "Hatched"),
    StatusVerb::new("Percolating", "Percolated"),
    StatusVerb::new("Tinkering", "Tinkered"),
    StatusVerb::new("Spelunking", "Spelunked"),
    StatusVerb::new("Pondering", "Pondered"),
    StatusVerb::new("Conjuring", "Conjured"),
    StatusVerb::new("Grepping", "Grepped"),
    StatusVerb::new("Juggling", "Juggled"),
    StatusVerb::new("Simmering", "Simmered"),
    StatusVerb::new("Untangling", "Untangled"),
    StatusVerb::new("Sprouting", "Sprouted"),
    StatusVerb::new("Whittling", "Whittled"),
    StatusVerb::new("Foraging", "Foraged"),
    StatusVerb::new("Mulling", "Mulled"),
    StatusVerb::new("Transmuting", "Transmuted"),
    StatusVerb::new("Riffing", "Riffed"),
    StatusVerb::new("Brewing", "Brewed"),
    StatusVerb::new("Deciphering", "Deciphered"),
    StatusVerb::new("Wrangling", "Wrangled"),
    StatusVerb::new("Soldering", "Soldered"),
    StatusVerb::new("Skittering", "Skittered"),
    StatusVerb::new("Sleuthing", "Sleuthed"),
    StatusVerb::new("Cogitating", "Cogitated"),
    StatusVerb::new("Defragging", "Defragged"),
    StatusVerb::new("Marinating", "Marinated"),
    StatusVerb::new("Enchanting", "Enchanted"),
    StatusVerb::new("Blooming", "Bloomed"),
    StatusVerb::new("Polishing", "Polished"),
    StatusVerb::new("Excavating", "Excavated"),
    StatusVerb::new("Noodling", "Noodled"),
    StatusVerb::new("Herding", "Herded"),
    StatusVerb::new("Kneading", "Kneaded"),
    StatusVerb::new("Concocting", "Concocted"),
    StatusVerb::new("Glimmering", "Glimmered"),
    StatusVerb::new("Unscrambling", "Unscrambled"),
    StatusVerb::new("Tempering", "Tempered"),
    StatusVerb::new("Charting", "Charted"),
    StatusVerb::new("Ruminating", "Ruminated"),
    StatusVerb::new("Overclocking", "Overclocked"),
    StatusVerb::new("Fermenting", "Fermented"),
    StatusVerb::new("Burrowing", "Burrowed"),
    StatusVerb::new("Alchemizing", "Alchemized"),
    StatusVerb::new("Harmonizing", "Harmonized"),
    StatusVerb::new("Knitting", "Knitted"),
    StatusVerb::new("Crunching", "Crunched"),
    StatusVerb::new("Unearthing", "Unearthed"),
    StatusVerb::new("Musing", "Mused"),
    StatusVerb::new("Galloping", "Galloped"),
    StatusVerb::new("Steeping", "Steeped"),
    StatusVerb::new("Divining", "Divined"),
    StatusVerb::new("Ripening", "Ripened"),
    StatusVerb::new("Sculpting", "Sculpted"),
    StatusVerb::new("Prospecting", "Prospected"),
    StatusVerb::new("Fathoming", "Fathomed"),
    StatusVerb::new("Churning", "Churned"),
    StatusVerb::new("Shimmering", "Shimmered"),
    StatusVerb::new("Distilling", "Distilled"),
    StatusVerb::new("Incubating", "Incubated"),
    StatusVerb::new("Kindling", "Kindled"),
    StatusVerb::new("Cooking", "Cooked"),
];

/// The live-status verb for a `!` shell command (fixed, not cycled like the AI
/// [`STATUS_VERBS`]): the status line reads `Running…`. It doubles as the
/// status's (never rendered) done verb — a shell turn ends **without** a
/// summary, [`App::end_turn`] returning `None` for it. See
/// `docs/input/shell-command.md`.
pub const SHELL_VERB: &str = "Running";

/// The notice committed when the user interrupts a turn (Esc mid-generation) —
/// codex's wording, minus its `/feedback` plug. Recorded as a [`Role::Error`]
/// message: like a backend failure, the notice is the turn's terminal state,
/// with the turn's receipt (`Hatched for 8s · ≈24.3k tokens`) committed under
/// it. See `docs/input/interrupt.md`.
pub const INTERRUPT_NOTICE: &str =
    "Conversation interrupted - tell the model what to do differently.";

/// The toast raised when a retry withdraws a reply the user had begun to see —
/// its connection was lost under it, and the request is being sent again
/// ([`App::withdraw_attempt`], `docs/llm/offline.md` *A connection lost
/// mid-reply*). It says why the text went; the status line's amber
/// `retrying {n}/{max}` says what is happening. A toast, never a committed
/// line: once the reply streams again it is nothing worth keeping.
pub const CONNECTION_LOST_NOTICE: &str = "Connection lost mid-reply — starting it over";

/// Humanize an elapsed count of whole seconds — combined two-unit, so the
/// display scales past a bare seconds counter: `{s}s` under a minute (the
/// live seconds keep ticking so a running timer never looks frozen),
/// `{m}m {s}s` under an hour, `{h}h {m}m` past an hour (`h` grows
/// unbounded). Distinct from `crate::session::relative_age`, which is a
/// **single-unit** static age label (`2m`, `1h`). Shared by the live status
/// line, its `Thinking for …` clause, the committed `… for …` summary, and
/// every other runtime display — tool footers, the shell manager's Runtime
/// field, an agent's counters and completion notice — so they all read the
/// same (`docs/screen/status-indicator.md`). Lives in the pure core (beside the
/// state whose display strings use it); `ui` re-exports it.
#[must_use]
pub fn format_elapsed(secs: u64) -> String {
    if secs < 60 {
        return format!("{secs}s");
    }
    let minutes = secs / 60;
    if minutes < 60 {
        return format!("{minutes}m {}s", secs % 60);
    }
    format!("{}h {}m", minutes / 60, minutes % 60)
}

/// How every local clock time reads, as a `chrono` format: 12-hour, no
/// leading zero, no seconds (`3:58 PM`) — the turn's finish time, the item
/// stamps the boundary's clock writes ([`App::set_clock`]), `/usage`'s resets
/// and `/resume`'s dates. codex's `%-I:%M %p`.
pub const CLOCK_TIME_FORMAT: &str = "%-I:%M %p";

/// The instant `at` (Unix seconds) on a clock `offset` seconds east of UTC —
/// UTC itself for an offset no zone can have. `None` only for an instant
/// past what a date can hold. The one conversion every local time shares;
/// the offset comes from [`App::local_offset`] at that instant, so a time
/// across a daylight-saving change reads the hour it had.
#[must_use]
pub(crate) fn local_datetime(at: i64, offset: i32) -> Option<DateTime<FixedOffset>> {
    let zone = FixedOffset::east_opt(offset).or_else(|| FixedOffset::east_opt(0))?;
    DateTime::from_timestamp(at, 0).map(|utc| utc.with_timezone(&zone))
}

/// When a turn finished, as its receipt says it (`Hatched for 3s · 11:14 PM`):
/// `at` on the local clock (`at_offset` seconds east of UTC there), read
/// against `now` (`now_offset`) — the time alone on the same local day,
/// `Dec 18 at 11:14 PM` on another, `Dec 18, 2025 at 11:14 PM` in another
/// year (codex's completion stamp). Empty for an instant no date can hold.
/// See `docs/screen/status-indicator.md` *The finish time*.
#[must_use]
pub(crate) fn format_finish_time(at: i64, now: i64, at_offset: i32, now_offset: i32) -> String {
    let (Some(at), Some(now)) = (
        local_datetime(at, at_offset),
        local_datetime(now, now_offset),
    ) else {
        return String::new();
    };
    let time = at.format(CLOCK_TIME_FORMAT);
    if at.date_naive() == now.date_naive() {
        time.to_string()
    } else if at.year() == now.year() {
        format!("{} at {time}", at.format("%b %-d"))
    } else {
        format!("{} at {time}", at.format("%b %-d, %Y"))
    }
}

/// The host's clock at one moment, for reading turn receipts' finish times
/// off the conversation they were recorded in ([`App::finish_clock`]): plain
/// data, so the `/resume` preview's worker can take it along. See
/// `docs/screen/status-indicator.md` *The finish time*.
#[derive(Debug, Clone, Copy)]
pub struct FinishClock {
    /// Unix seconds.
    now: i64,
    /// How the local clock reads an instant ([`App::set_local_offset`]);
    /// UTC without one.
    local_offset: Option<fn(i64) -> i32>,
}

impl FinishClock {
    /// A turn that finishes at this moment: its instant and how its receipt
    /// reads it (always today, so the time alone) — the main turn's
    /// (`App::turn_summary`) and a subagent's
    /// ([`AgentRun::apply_at`](crate::agents::AgentRun::apply_at)).
    #[must_use]
    pub fn finished_now(self) -> (i64, String) {
        (self.now, self.label(self.now))
    }

    /// The instant `at` as a receipt says it, read against this moment
    /// ([`format_finish_time`]) — and as the ↓ manager says when a shell
    /// ended (`docs/tools/background.md`).
    pub(crate) fn label(self, at: i64) -> String {
        let offset = |at: i64| self.local_offset.map_or(0, |offset| offset(at));
        format_finish_time(at, self.now, offset(at), offset(self.now))
    }

    /// Read every receipt's finish time in `items` against this moment, so
    /// a conversation resumed on a later day says which day each turn
    /// finished on (`Dec 18 at 11:14 PM`) while today's read the time alone —
    /// codex's rule. A receipt is read once, when it is installed: every later
    /// paint of it, a purge rebuild's too, says what it said then. One with
    /// no finish time (recorded before the field existed) keeps its stamp,
    /// which it never shows.
    pub fn read(self, items: &mut [HistoryItem]) {
        for item in items {
            if let HistoryItem::Summary(summary) = item
                && let Some(at) = summary.finished_at
            {
                summary.timestamp = self.label(at);
            }
        }
    }
}

/// Humanize a token count for the status line and the turn summary: bare under
/// a thousand (`842`), one-decimal thousands up to a million (`8.1k`, a
/// trailing `.0` dropped — `15k`), one-decimal millions past that (`1.2M`).
/// Real provider usage counts the whole re-sent context per round, so an
/// agentic turn's tally runs to six digits — unreadable raw in a one-line
/// status (`docs/llm/prompt-caching.md`).
#[must_use]
pub fn format_token_count(tokens: usize) -> String {
    /// One-decimal `value/scale` with a trailing `.0` dropped (`8.1`, `15`).
    fn scaled(tokens: usize, scale: f64, suffix: &str) -> String {
        #[allow(clippy::cast_precision_loss)] // display only — 1dp anyway
        let value = (tokens as f64 / scale * 10.0).round() / 10.0;
        if value.fract() == 0.0 {
            format!("{value:.0}{suffix}")
        } else {
            format!("{value:.1}{suffix}")
        }
    }
    if tokens < 1_000 {
        tokens.to_string()
    } else if tokens < 1_000_000 {
        scaled(tokens, 1_000.0, "k")
    } else {
        scaled(tokens, 1_000_000.0, "M")
    }
}

/// How long after `elapsed` its [`format_elapsed`] reading next changes: the
/// next whole second while it shows seconds, the next whole minute once it
/// reads `{h}h {m}m`. The frame a region that is otherwise still books for a
/// counter on screen (`ui::animation_frame_in`,
/// `docs/performance/idle-cpu.md`).
#[must_use]
pub(crate) fn elapsed_change_in(elapsed: Duration) -> Duration {
    let unit = if elapsed.as_secs() < 3_600 { 1 } else { 60 };
    let next = (elapsed.as_secs() / unit)
        .saturating_add(1)
        .saturating_mul(unit);
    Duration::from_secs(next).saturating_sub(elapsed)
}

/// Humanize a **timeout** — a limit, not a measurement — for the running
/// `bash` cell's `(22s · wait 1m 50s)` clock row (`docs/tools/tool-streaming.md`):
/// [`format_elapsed`]'s units with every zero part dropped, since a limit
/// reads whole (`2m` for the tool's 120 000 ms default, never `2m 0s`, where
/// the elapsed beside it keeps its seconds because it moves): `10m`,
/// `1m 50s`, `30s`, `1h 1m 1s`; and a sub-second remainder kept as a
/// fraction with its trailing zeros trimmed (`1.5s`, `0.25s`), because a
/// model may send any millisecond count and a limit shown rounded is a limit
/// misreported. `0s` for zero.
#[must_use]
pub fn format_timeout(ms: u64) -> String {
    let hours = ms / 3_600_000;
    let minutes = (ms / 60_000) % 60;
    let secs = (ms / 1_000) % 60;
    let millis = ms % 1_000;
    let mut parts = Vec::with_capacity(3);
    if hours > 0 {
        parts.push(format!("{hours}h"));
    }
    if minutes > 0 {
        parts.push(format!("{minutes}m"));
    }
    if millis > 0 {
        let fraction = format!("{millis:03}");
        parts.push(format!("{secs}.{}s", fraction.trim_end_matches('0')));
    } else if secs > 0 || parts.is_empty() {
        parts.push(format!("{secs}s"));
    }
    parts.join(" ")
}

impl App {
    /// Finalise the current run of assistant text as a history message so a
    /// following tool call slots after it in order, then start a fresh empty
    /// buffer for the text that follows. Returns the finalised segment text (for
    /// the loop to flush to scrollback) or `None` if there was nothing buffered.
    /// The stream stays open.
    pub fn flush_streaming_segment(&mut self) -> Option<String> {
        let buf = self.streaming.as_mut()?;
        // A whitespace-only run (a model emitting `\n\n` before a tool call)
        // records no message: it renders to zero rows once trailing blanks are
        // trimmed (`ui::assistant_lines`), so recording it would leave a stray
        // `● ` bullet on a repaint that the live view never showed.
        if buf.trim().is_empty() {
            buf.clear(); // leaves Some("") — the stream stays open
            return None;
        }
        let text = std::mem::take(buf); // leaves Some("") — the stream stays open
        self.record_message(Role::Assistant, text.clone());
        Some(text)
    }

    /// Record a hook-injected conversation entry (`docs/extensions/hooks.md`): the
    /// [`HistoryItem::HookNote`] whose `report` is the hooks' cell and whose
    /// `text` the derived context replays verbatim. The caller flushes the
    /// streaming segment first (the loop's ToolBatch dance), so the note
    /// slots between the finalised text and whatever streams next. Appended,
    /// never a rewrite — no `history_generation` bump.
    pub fn record_hook_note(
        &mut self,
        label: &str,
        text: &str,
        report: Option<crate::hooks::HookReport>,
    ) {
        if label == crate::goal::GOAL_UPDATE_LABEL {
            self.acknowledge_goal_update(text);
        }
        // A note only ever comes between rounds — at the turn's start, after
        // a round that called nothing, or at its end — so a preview still up
        // is a call its round never announced: one the output cap cut off
        // and the wire dropped (docs/tools/write-streaming.md).
        self.tool_drafts.drop_unannounced();
        let timestamp = self.now_stamp();
        self.history
            .push(HistoryItem::HookNote(crate::app::HookNote {
                label: label.to_string(),
                text: text.to_string(),
                report,
                timestamp,
            }));
    }

    /// Seed the session's verb walk on `start` (wrapped into the table): the
    /// verb its first turn opens on, and every agent's first turn and the
    /// `/spinner` preview with it. The boundary calls this once at startup
    /// with [`StatusVerb::opening_index`]'s pick, the [`seed_tips`] pattern —
    /// randomness stays out of the core, and an unseeded walk opens on the
    /// table's first entry (`docs/screen/status-indicator.md` *The verb catalog*).
    ///
    /// [`seed_tips`]: App::seed_tips
    pub fn seed_status_verbs(&mut self, start: usize) {
        self.first_verb = start % STATUS_VERBS.len();
        self.verb_cursor = self.first_verb;
    }

    /// The [`STATUS_VERBS`] index this session's walk opened on
    /// ([`seed_status_verbs`](App::seed_status_verbs)) — the verb an agent's
    /// first turn and the `/spinner` preview open on.
    #[must_use]
    pub const fn first_status_verb(&self) -> usize {
        self.first_verb
    }

    /// Begin a reply: open an empty streaming buffer so the live region can
    /// show the assistant is responding even before the first chunk arrives, and
    /// start the live turn status (open on the next status verb, reset the
    /// tally).
    pub fn begin_stream(&mut self) {
        self.streaming = Some(String::new());
        self.begin_goal_turn();
        // What a recap would tell is moving on (docs/slash-commands/recap.md),
        // and past the message suggested for it (docs/input/prompt-suggestion.md).
        self.overtake_recap();
        self.overtake_prompt_suggestion();
        // A fresh turn has been handed nothing yet (docs/input/queue.md).
        self.steered_this_turn = false;
        // A round announced in the previous turn stamps nothing in this one.
        self.round = None;
        // Nor does its reply attempt mark a floor here: an Esc swaps the
        // channel before the round boundary that closes it arrives
        // (docs/llm/offline.md *A connection lost mid-reply*).
        self.attempt_floor = None;
        // A fresh turn starts with the single-row preview; the boundary
        // re-injects the real count each frame (a forming table grows it).
        self.stream_preview_rows = 1;
        // The usage accumulators are per-turn (docs/llm/prompt-caching.md).
        self.turn_usage_tokens = 0;
        self.turn_usage_cached = 0;
        self.turn_usage_cache_write = 0;
        // No phase of a previous turn survives into this one — an abandoned
        // buffer would otherwise preview under the new turn's status
        // (docs/rendering/thinking-stream.md) — and no call it was still generating
        // (docs/tools/write-streaming.md).
        self.drop_reasoning();
        self.tool_drafts.clear();
        // The walk picks up one past the last verb a line wore, and
        // `set_status_times` moves it on from here (docs/screen/status-indicator.md).
        let start = self.verb_cursor;
        let verb = StatusVerb::at(start);
        self.verb_cursor = start.wrapping_add(1);
        self.status = Some(TurnStatus {
            verb: verb.working,
            done_verb: verb.done,
            rotates_from: Some(start),
            tokens: 0,
            arrow: TokenArrow::Down,
            elapsed: Duration::ZERO,
            thinking: None,
            shell: false,
            retry: None,
            offline: None,
            tip: None,
            loading: None,
        });
    }

    /// Begin a `!` shell command as a turn, reusing the AI turn machinery so the
    /// command gets the live status strip, the spinner/timer, `esc to
    /// interrupt`, and the resize repaint for free (see `docs/input/shell-command.md`):
    ///
    /// - the command itself is recorded **up front** as a [`Role::Shell`]
    ///   header message (`! pwd` on the dark user-style line) — the top of the
    ///   codex-style exec cell, in history so a mid-run resize repaints it;
    /// - an **empty** streaming buffer (a shell turn has no assistant text) — so
    ///   [`is_streaming`] is true (the strip shows, a mid-run Enter queues) but
    ///   [`finish_stream`] records no phantom message;
    /// - a fixed-verb, `shell`-flagged status ([`SHELL_VERB`] → `Running…`; the
    ///   flag makes [`end_turn`] skip the summary — the cell is its own record);
    /// - the command as the running **shell** tool: headerless, so its
    ///   `⎿ Running…` peek previews flush under the header, resolving into the
    ///   `⎿ output` lines on completion.
    ///
    /// The boundary's runner then streams a `ToolEnd`/`StreamDone` pair back,
    /// committing the cell through the existing paths.
    ///
    /// [`is_streaming`]: App::is_streaming
    /// [`finish_stream`]: App::finish_stream
    /// [`end_turn`]: App::end_turn
    pub fn begin_shell(&mut self, command: &str) {
        self.record_message(Role::Shell, command);
        self.streaming = Some(String::new());
        self.overtake_recap();
        self.drop_prompt_suggestion();
        // A shell turn never receives usage (nor thinks), but the per-turn
        // accumulators reset with every turn machinery start all the same.
        self.turn_usage_tokens = 0;
        self.turn_usage_cached = 0;
        self.turn_usage_cache_write = 0;
        self.drop_reasoning();
        self.tool_drafts.clear();
        self.status = Some(TurnStatus {
            verb: SHELL_VERB,
            // Never rendered: a shell turn ends without a summary (end_turn
            // returns None for it), so no dedicated done verb exists.
            done_verb: SHELL_VERB,
            // It names the operation, so the clock never moves it on.
            rotates_from: None,
            tokens: 0,
            arrow: TokenArrow::Down,
            elapsed: Duration::ZERO,
            thinking: None,
            shell: true,
            retry: None,
            offline: None,
            tip: None,
            loading: None,
        });
        self.start_tool(command, "", None);
        if let Some(tool) = self.tool_queue.front_mut() {
            tool.shell = true;
        }
    }

    /// Append a streamed chunk to the in-progress reply (and grow the live token
    /// tally, arrow pointing down — output streaming). No-op if not streaming.
    /// A `/compact` turn diverts the chunk into the summary buffer instead —
    /// the visible reply stays empty (the summary is never rendered) while the
    /// tally still ticks. See `docs/context/compact.md`.
    pub fn push_chunk(&mut self, chunk: &str) {
        if let Some(buf) = self.compact_buffer.as_mut() {
            buf.push_str(chunk);
        } else if let Some(buf) = self.streaming.as_mut() {
            buf.push_str(chunk);
        }
        if let Some(status) = self.status.as_mut() {
            status.tokens += count_tokens(chunk);
            status.arrow = TokenArrow::Down;
            // Content arrived, so the retrying (or waiting) request just
            // succeeded — drop the live indicator.
            status.recovered();
        }
    }

    /// The reply text accumulated so far, or `None` when idle.
    #[must_use]
    pub fn streaming_text(&self) -> Option<&str> {
        self.streaming.as_deref()
    }

    /// The reply streaming in the conversation on screen — the viewed agent's
    /// inside its session view — once it has something to show. A run of
    /// whitespace is nothing yet: it records no message when a tool or a
    /// thought ends it, so a bullet painted for it would come and go. The text
    /// is the whole buffer, blank start included, which is what the stream
    /// renderer's byte offsets count into (`docs/rendering/markdown.md`).
    #[must_use]
    pub fn preview_text(&self) -> Option<&str> {
        match self.viewed_agent() {
            Some(run) => run.streaming.as_deref(),
            None => self.streaming_text(),
        }
        .filter(|text| !text.trim_start().is_empty())
    }

    /// Finish streaming, returning the completed final-segment text (if any),
    /// recording it in the history, and clearing the streaming state. Returns
    /// `None` — recording nothing — when the final segment is empty (a turn that
    /// ended right after a tool call) or nothing was streaming.
    pub fn finish_stream(&mut self) -> Option<String> {
        // A call the round never finished making is never recorded
        // (docs/tools/write-streaming.md).
        self.tool_drafts.clear();
        let text = self.streaming.take()?;
        // A turn can end right after a tool call with no trailing text; don't
        // record (or later commit) a phantom empty assistant message for it. A
        // whitespace-only tail counts as empty too — it renders to zero rows once
        // trailing blanks are trimmed (`ui::assistant_lines`), so recording it
        // would leave a stray `● ` bullet on a repaint.
        if text.trim().is_empty() {
            return None;
        }
        self.record_message(Role::Assistant, text.clone());
        Some(text)
    }

    /// End the turn: record its `"{done verb} for {elapsed_secs}s"` summary in the
    /// history (so it persists across a resize and lists in the transcript) and
    /// clear the live status. Returns the recorded [`TurnSummary`] for the loop to
    /// commit to scrollback, or `None` if no turn was active. The boundary calls
    /// this on `StreamDone`, just after [`finish_stream`] flushes any final text.
    ///
    /// [`finish_stream`]: App::finish_stream
    pub fn end_turn(&mut self, elapsed_secs: u64) -> Option<TurnSummary> {
        let summary = self.take_turn_summary(elapsed_secs)?;
        self.record_turn_summary(summary.clone());
        Some(summary)
    }

    /// Clear the live status and **build** (but do not record) the turn's
    /// `"{done verb} for {n}s"` summary. Split out of [`end_turn`](App::end_turn) so
    /// the
    /// boundary can settle a background completion that was still pending at
    /// turn end **between** clearing the status and recording the summary —
    /// landing that notice above the `Done for Ns` summary in both history
    /// and scrollback (invariant 3), the same placement a mid-turn tool
    /// boundary gives it (`docs/tools/background.md`). Returns `None` (still
    /// clearing the status) for an idle composer or a `!` shell turn, whose
    /// committed cell is its own record (`docs/input/shell-command.md`).
    pub fn take_turn_summary(&mut self, elapsed_secs: u64) -> Option<TurnSummary> {
        let status = self.status.take()?;
        // The gauge folds in what joined after the turn's last usage frame —
        // the reply above all — or, when none arrived (the dummy, a provider
        // that omits them), stands on the estimate, so it and the
        // auto-compact trigger work either way (docs/context/token-estimate.md).
        self.refresh_context_used();
        if status.shell {
            self.flush_goal_update();
            return None;
        }
        self.finish_goal_turn(status.elapsed.max(Duration::from_secs(elapsed_secs)));
        // The user's move: suggest one (docs/input/prompt-suggestion.md).
        self.expect_prompt_suggestion();
        // A finished turn's tokens are its frames' alone: the receipt is
        // never a guess (docs/llm/prompt-caching.md).
        Some(self.turn_summary(&status, elapsed_secs, 0))
    }

    /// The summary closing a turn whose line was `status`, `elapsed_secs`
    /// long — the one builder both turn ends share,
    /// [`take_turn_summary`](App::take_turn_summary) for a finished turn and
    /// [`interrupt_turn`](App::interrupt_turn) for a kept interrupt, so the
    /// two differ only in the `estimated` share each hands it: nothing for a
    /// finished turn, the estimate of the round the Esc cut short
    /// for an interrupted one (`docs/input/interrupt.md`).
    fn turn_summary(
        &self,
        status: &TurnStatus,
        elapsed_secs: u64,
        estimated: usize,
    ) -> TurnSummary {
        // When the turn finished, on the host's Unix clock; its receipt shows
        // that instant on the local clock, and the item stamp every record
        // carries is that same reading. Without the clock (a unit test), the
        // stamp is the injected clock's as before, and no time is shown
        // (docs/screen/status-indicator.md *The finish time*).
        let finish = self.finish_clock().map(FinishClock::finished_now);
        TurnSummary {
            verb: status.done_verb,
            secs: elapsed_secs,
            finished_at: finish.as_ref().map(|(at, _)| *at),
            timestamp: finish.map_or_else(|| self.now_stamp(), |(_, label)| label),
            // Snapshot the running background shells for the `· {n} shells
            // still running` suffix (docs/tools/background.md). A shell that just
            // finished has already left `self.background` (at `bg_exited`),
            // so settling its notice next doesn't change this count.
            shells: self.running_count(BgKind::Shell),
            mcp_tasks: self.running_count(BgKind::McpTask),
            // The turn's real billed usage (`apply_usage`) — 0 (hidden) when
            // the backend reported none. See docs/llm/prompt-caching.md.
            tokens: self.turn_usage_tokens,
            estimated,
            cached: self.turn_usage_cached,
            cache_write: self.turn_usage_cache_write,
        }
    }

    /// The host's clock as it reads now, to read receipts' finish times
    /// against ([`FinishClock::read`]) — `None` without a Unix clock.
    #[must_use]
    pub fn finish_clock(&self) -> Option<FinishClock> {
        Some(FinishClock {
            now: self.unix_clock?(),
            local_offset: self.local_offset,
        })
    }

    /// [`FinishClock::read`] over `items` with the clock as it reads now: a
    /// no-op without a Unix clock.
    pub(super) fn read_finish_times(&self, items: &mut [HistoryItem]) {
        if let Some(clock) = self.finish_clock() {
            clock.read(items);
        }
    }

    /// Record a summary built by [`take_turn_summary`](App::take_turn_summary)
    /// or handed back by [`interrupt_turn`](App::interrupt_turn) into history
    /// (so it survives a resize and lists in the transcript).
    pub fn record_turn_summary(&mut self, summary: TurnSummary) {
        self.history.push(HistoryItem::Summary(summary));
    }

    /// End the in-progress stream because the backend reported an error.
    ///
    /// Records any partial reply that isn't blank as an assistant message,
    /// resolves every live tool call — the running one and each batch sibling
    /// still waiting behind it — as [`ToolStatus::Failed`] with
    /// [`ERROR_TOOL_OUTPUT`] (the contract allows `Error` in place of
    /// `StreamDone` with a `ToolEnd` still owed — leaving one live would wedge
    /// a phantom in the preview strip, the transcript, and a later turn's
    /// interrupt record, and dropping a sibling would lose a call the model
    /// made), then records the error as a [`Role::Error`] message and clears
    /// the streaming state. Returns the [`StreamError`] for the event loop to
    /// flush to scrollback, or `None` if no reply was in progress. The
    /// stream-order mirror of [`App::interrupt_turn`].
    pub fn fail_stream(&mut self, error: &str) -> Option<StreamError> {
        self.tool_drafts.clear();
        let streamed = self.streaming.take()?;
        self.fail_goal_turn(error);
        // A /compact turn's half summary dies with the request — the marker
        // lands only at StreamDone, so the old context stands (docs/context/compact.md).
        self.compact_buffer = None;
        let partial = if streamed.trim().is_empty() {
            None
        } else {
            self.record_message(Role::Assistant, streamed.clone());
            Some(streamed)
        };
        // The running call and every `⎿ Waiting…` sibling behind it: none of
        // them will ever get its ToolEnd now (docs/input/interrupt.md).
        let tools = self.fail_live_queue(
            ERROR_TOOL_OUTPUT,
            crate::stream::ToolErrorKind::BackendError,
        );
        // A live agent group dies with the turn — resolve it locally (the
        // channel swap drops the backend's own AgentGroupDone); the loop
        // kills its subagents and commits the tree cell. See
        // `docs/agents/agent-tool.md`.
        let agents = self.resolve_live_agent_group();
        self.record_message(Role::Error, error);
        self.flush_goal_update();
        // An error is the turn's terminal state — clear the live status without a
        // "Done" summary; the red error notice is the summary.
        self.status = None;
        Some(StreamError {
            partial,
            tools,
            agents,
            error: error.to_string(),
        })
    }

    /// Note where the reply attempt now streaming began — the boundary calls
    /// this with **every** reply event, before folding it. The first piece of
    /// [attempt output] since an event of any other kind marks the history's
    /// length there, and the `/compact` summary's; any other event closes the
    /// mark, because each one is a boundary an attempt cannot span — a usage
    /// frame, the round's calls, a tool resolving, a steered message, the
    /// continuation asked of a cut-off reply, the turn's end. A
    /// [`Retrying`](crate::stream::StreamEvent::Retrying) leaves it for
    /// [`withdraw_attempt`](App::withdraw_attempt) to take
    /// (`docs/llm/offline.md` *A connection lost mid-reply*).
    ///
    /// [attempt output]: crate::stream::StreamEvent::is_attempt_output
    pub fn track_attempt(&mut self, event: &crate::stream::StreamEvent) {
        if event.is_attempt_output() {
            self.attempt_floor.get_or_insert_with(|| AttemptFloor {
                history: self.history.len(),
                summary: self.compact_buffer.as_ref().map_or(0, String::len),
            });
        } else if !matches!(event, crate::stream::StreamEvent::Retrying { .. }) {
            self.attempt_floor = None;
        }
    }

    /// How much of the history no retry can take back: everything but what
    /// the reply attempt now streaming recorded
    /// ([`withdraw_attempt`](App::withdraw_attempt)'s floor) — what a
    /// headless run may print as settled (`docs/cli/headless.md`).
    #[must_use]
    pub fn settled_history_len(&self) -> usize {
        self.attempt_floor
            .map_or(self.history.len(), |floor| floor.history)
            .min(self.history.len())
    }

    /// The failed reply attempt is void — its request is being sent again
    /// ([`crate::stream::StreamEvent::Retrying`]) — so take back everything it
    /// streamed before the next attempt's first byte arrives: re-sent after
    /// content, a request would otherwise **duplicate** it
    /// (`docs/llm/offline.md` *A connection lost mid-reply*).
    ///
    /// Withdrawn: the reply text it streamed (the stream itself stays open for
    /// the next attempt), a thinking phase it opened — dropped, never settled
    /// into a cell — the calls it was still generating, what it added to the
    /// `/compact` summary (a summary the output cap cut off goes on in another
    /// round, and what the rounds before wrote stays), and the history items
    /// it recorded since [`track_attempt`](App::track_attempt)'s mark: a run
    /// of its text finalised when a phase or a `write` preview opened, and a
    /// thought it settled. An attempt records nothing else, and the withdrawal
    /// never pops an item of any other kind — a stale mark can only take back
    /// too little. A retry before any content finds nothing and returns the
    /// default.
    pub fn withdraw_attempt(&mut self) -> Withdrawn {
        let live = self
            .streaming
            .as_deref()
            .is_some_and(|text| !text.trim_start().is_empty())
            || self.reasoning.is_some()
            || self.tool_drafts.previews().next().is_some();
        if let Some(text) = self.streaming.as_mut() {
            text.clear();
        }
        self.reasoning = None;
        self.tool_drafts.clear();
        let mut records = 0;
        let mut start = self.history.len();
        if let Some(floor) = self.attempt_floor.take() {
            if let Some(summary) = self.compact_buffer.as_mut() {
                summary.truncate(floor.summary);
            }
            // A /goal notice can land between parts of a failed attempt.
            // Walk past those notices, stopping at any other boundary even
            // if the mark is stale, then keep the notices in their order.
            while start > floor.history {
                match &self.history[start - 1] {
                    HistoryItem::Reasoning(_) => {}
                    HistoryItem::Message(m) if matches!(m.role, Role::Assistant | Role::Local) => {}
                    _ => break,
                }
                start -= 1;
            }
            records = self
                .history
                .extract_if(
                    start..,
                    |item| !matches!(item, HistoryItem::Message(m) if m.role == Role::Local),
                )
                .count();
        }
        if records > 0 {
            // A non-append mutation: the Ctrl+O cache's frozen prefix and the
            // rollout's watermark both read the generation
            // (docs/rendering/tool-view-performance.md).
            self.history_rewritten(start);
            // A withdrawn thought is no snap target for the round's usage
            // frame — that count belongs to the attempt that gets through.
            // A kept local notice may now occupy the old thought's index.
            self.round_reasoning.retain(|&index| index < start);
        }
        Withdrawn { records, live }
    }

    /// End the in-progress turn because the user interrupted it (Esc), which
    /// had run `elapsed_secs` by the boundary's clock. Returns the
    /// [`InterruptedTurn`] telling the loop how to settle the screen, or
    /// `None` if no turn was in flight. Two outcomes (see `docs/input/interrupt.md`):
    ///
    /// - **No output yet** — nothing streamed (a blank partial reply at most, no
    ///   tool call, running or waiting) and nothing is queued behind this turn:
    ///   the submission is **undone** rather than interrupted. The turn's
    ///   just-submitted user message(s) are pulled back into the composer
    ///   (`take_trailing_user_messages` + `recall_input`) and dropped from
    ///   history, the status clears, and **no** `Conversation interrupted`
    ///   notice is recorded — there is nothing to keep, so we roll back to the
    ///   pre-submit state (the user's "move it back to the textarea" case). A
    ///   non-empty queue opts out: the user wants their follow-ups sent, so the
    ///   keep path runs instead. An MCP prompt that is still loading is undone
    ///   whatever is queued, which then goes out on its own.
    /// - **Something streamed** — keep any partial reply that isn't blank as an
    ///   assistant message (codex never retracts streamed text), resolve every
    ///   live tool call as [`ToolStatus::Failed`] with
    ///   [`INTERRUPT_TOOL_OUTPUT`] — the running one **and** each parallel
    ///   batch sibling still `Waiting` behind it, since a call that never
    ///   started is still one the model made (`docs/input/interrupt.md`) — and
    ///   record the [`INTERRUPT_NOTICE`] as a [`Role::Error`] message —
    ///   **except for a `!` shell turn**, whose `⎿ Interrupted by user` cell
    ///   already says it, so no redundant notice is committed. History gains
    ///   them in that order: the partial, the calls in the model's order, the
    ///   interrupted agent group, the notice. The live status clears after
    ///   handing over the turn's **receipt** — `Hatched for 8s · ≈24.3k
    ///   tokens`, the summary a finished turn ends on, over the tally the line
    ///   was showing — which the boundary records under the notice
    ///   ([`InterruptedTurn::Kept`]).
    pub fn interrupt_turn(&mut self, elapsed_secs: u64) -> Option<InterruptedTurn> {
        if !self.is_streaming() && !self.turn_active() {
            return None;
        }
        let goal_submission = self.interrupt_goal(elapsed_secs);
        // While an MCP prompt loads the model has been asked nothing, so its
        // command goes back whatever came after it: kept, it would reach the
        // model as chat, without the text it stands for
        // (docs/extensions/mcp-prompts.md).
        if self.loading_prompt().is_some() {
            self.rollback_prompt(None);
            return Some(InterruptedTurn::Undone);
        }
        // A /compact turn: drop the half-streamed summary — the swap happens
        // only at StreamDone (codex replaces history at the very end), so an
        // interrupt leaves the old context standing. Taking the buffer also
        // keeps the undo branch below from firing: the history tail may be an
        // unrelated user message (the marker was never appended), and pulling
        // it into the composer would undo a submission this turn never made.
        // See docs/context/compact.md.
        let compacting = self.compact_buffer.take().is_some();
        // Take the partial first (empties the streaming buffer either way).
        let partial = self.streaming.take().filter(|text| !text.trim().is_empty());
        // A file that was streaming into its cell is output the user saw —
        // the undo below is for a turn that showed nothing — but the call
        // itself was never finished, so nothing of it is recorded
        // (docs/tools/write-streaming.md).
        let previewed = self.tool_drafts.previews().next().is_some();
        self.tool_drafts.clear();

        // No output produced (no partial, no running or waiting tool) and
        // nothing queued behind it → undo the submission wholesale: roll the
        // user's message(s) back into the composer and drop them from history,
        // recording no notice. The tool queue is peeked (not resolved) so the
        // undo path never touches history or the token tally. A shell turn
        // always has a running tool, so it can never land here — it takes the
        // keep path below (and skips the notice there); likewise any tool of a
        // parallel batch (running *or* still `Waiting`) keeps the queue
        // non-empty, so the undo can't fire mid-batch.
        //
        // The trailing-user-message guard is what makes this safe under the
        // real backend's **multi-round tool loop**: after an earlier round
        // committed an assistant segment + a tool, the streaming buffer is
        // `Some("")` and the tool queue is empty again, so the three empties
        // alone would wrongly fire the undo mid-turn — dropping the notice,
        // orphaning the committed output, and (via `recall_input("")`) wiping a
        // typed draft. When the just-submitted user message(s) are still the
        // history tail, nothing has been committed since, so the undo is the
        // right call; otherwise this turn already produced output and the Kept
        // path below records the notice. See `docs/tools/tools.md` / `docs/input/interrupt.md`.
        //
        // An MCP prompt's text is part of what was submitted, not output: it
        // goes with the command it was loaded for (docs/extensions/mcp-prompts.md).
        // So does the note of a mode switched while the turn waited to start
        // (docs/llm/persistent-mode.md).
        let floor = self.undo_floor.min(self.history.len());
        let came_with = self.history[floor..]
            .iter()
            .rev()
            .take_while(|item| {
                crate::mode_notes::is_note(item)
                    || matches!(item, HistoryItem::HookNote(note) if note.is_prompt())
            })
            .count();
        let submitted = self.history.iter().rev().nth(came_with);
        let submission_is_intact =
            matches!(submitted, Some(HistoryItem::Message(m)) if m.role.is_user());
        if !compacting
            && !goal_submission
            && submission_is_intact
            && partial.is_none()
            && !previewed
            && self.tool_queue.is_empty()
            && self.agent_group.is_none()
            && self.queued.is_empty()
            // …and nothing handed to this turn that it never read: the
            // interrupt is what sends those (docs/input/queue.md), so pulling the
            // submission back into the composer while they dispatch as the
            // next turn would read as the undo having done nothing.
            && self.steered.is_empty()
            // …nor one it already read, which leaves a user message as the
            // tail even though the turn has committed a reply and tool cells.
            && !self.steered_this_turn
        {
            self.status = None;
            self.history.truncate(self.history.len() - came_with);
            let (text, pairs) = self.take_trailing_user_messages();
            // An /init turn's recorded message is the canned prompt, but the
            // user typed "/init" — restoring a page of text the composer never
            // held would flood it (and a follow-up Ctrl+C would record the
            // prompt into ↑ recall, breaking docs/slash-commands/init.md's no-recall
            // guarantee). Recall the command instead; refresh_command_menu
            // reopens the palette on it — the exact pre-submit state. (A
            // hand-typed submission of the identical text lands here too;
            // "/init" resubmits the same prompt, so nothing is lost.)
            let text = if text == INIT_PROMPT.trim_end() {
                "/init".to_string()
            } else {
                text
            };
            self.recall_input(&text);
            // recall_input replaced the draft, unanchoring any pairs that
            // backed it — discard those (the boundary deletes the orphaned
            // temp files) and restore the undone submission's own pairs so
            // the placeholders back in the composer are backed again.
            let stale = std::mem::take(&mut self.images);
            self.discarded_images
                .extend(stale.into_iter().map(|(_, path)| path));
            self.images = pairs;
            self.flush_goal_update();
            return Some(InterruptedTurn::Undone);
        }

        // The receipt reads the live status before anything below charges the
        // tally: the `Interrupted by user` answers the calls resolve with are
        // the next request's upload, not this turn's (docs/input/interrupt.md).
        let summary = self.interrupted_turn_summary(elapsed_secs, compacting);
        // Keep what streamed, in stream order: the partial (Assistant) before
        // the calls the interrupt resolves (a ToolStart flushes the buffer, so
        // the two are never both non-empty — but the order holds regardless).
        if let Some(text) = &partial {
            self.record_message(Role::Assistant, text.clone());
        }
        // Every call of the batch in flight — the running (or asked-about)
        // one and each `⎿ Waiting…` sibling — resolves `Interrupted by user`
        // and is recorded: the cells stay on screen, and the next request
        // replays the whole round, so the model keeps every call it made
        // (docs/input/interrupt.md).
        let tools = self.fail_live_queue(
            INTERRUPT_TOOL_OUTPUT,
            crate::stream::ToolErrorKind::Interrupted,
        );
        // A live agent group is stopped with the turn: settle its members as
        // interrupted and record the tree cell — the loop kills the
        // subagent threads via the registry (docs/agents/agent-tool.md).
        let agents = self.resolve_live_agent_group();
        // A `!` shell turn's `⎿ Interrupted by user` cell is its own record —
        // committing a second `Conversation interrupted` line would be
        // redundant, so skip the notice for it.
        let notice = if self.status.as_ref().is_some_and(|s| s.shell) {
            None
        } else {
            self.record_message(Role::Error, INTERRUPT_NOTICE);
            Some(INTERRUPT_NOTICE)
        };
        self.status = None;
        self.flush_goal_update();
        Some(InterruptedTurn::Kept {
            partial,
            tools,
            notice,
            agents,
            summary,
        })
    }

    /// The receipt an interrupted turn keeps under its notice — the summary a
    /// finished turn ends on, from the same builder
    /// ([`turn_summary`](App::turn_summary)), over the tally the status line
    /// shows as the Esc lands. The usage frames' share stays
    /// [`TurnSummary::tokens`]; the rest, the round the Esc cut short, never
    /// reports, so it is the app's estimate, [`TurnSummary::estimated`].
    /// `None` for a `!` shell or a `/compact` turn, whose cells are their own
    /// records. Built, never recorded: the boundary records it once the
    /// completions held during the turn have settled above it
    /// (`docs/input/interrupt.md`).
    fn interrupted_turn_summary(&self, elapsed_secs: u64, compacting: bool) -> Option<TurnSummary> {
        let status = self.status.as_ref()?;
        if status.shell || compacting {
            return None;
        }
        let estimated = status.tokens.saturating_sub(self.turn_usage_tokens);
        Some(self.turn_summary(status, elapsed_secs, estimated))
    }

    /// Remove and return the turn's just-submitted user message(s) — the
    /// maximal run of trailing user prompts in [`history`] — joined
    /// with newlines (a batch flushed as one turn records several; codex's
    /// Alt+Up joins them the same way), plus their image attachments rebuilt
    /// as `(placeholder, path)` pairs: each message's paths are recorded in
    /// its text's placeholder-occurrence order (`paste::distribute_images`),
    /// so zipping the occurrences back over them per message is exact — a
    /// duplicate `[Image #1]` across a merged batch re-keys to each message's
    /// own path. The undo path of [`interrupt_turn`] hands the text to
    /// [`recall_input`] and the pairs to the composer. Empty when there is no
    /// trailing user message (a bare `begin_stream` with no submission). A
    /// previous turn always ends with a summary, notice, or tool — never a
    /// user message — so this only ever reclaims the current turn's own input.
    ///
    /// [`history`]: App::history
    /// [`interrupt_turn`]: App::interrupt_turn
    /// [`recall_input`]: App::recall_input
    fn take_trailing_user_messages(&mut self) -> (String, Vec<(String, PathBuf)>) {
        let mut messages = Vec::new();
        while self.history.len() > self.undo_floor
            && matches!(self.history.last(), Some(HistoryItem::Message(m)) if m.role.is_user())
        {
            if let Some(HistoryItem::Message(m)) = self.history.pop() {
                messages.push(m);
            }
        }
        if !messages.is_empty() {
            // The notes put ahead of them about the modes they were sent in
            // go with them (docs/llm/persistent-mode.md), and so are not
            // among what is left.
            self.withdraw_mode_notes(self.undo_floor);
            self.history_rewritten(self.history.len());
            // What the conversation was named after them goes with them
            // (docs/screen/thread-title.md *When it goes*).
            self.withdraw_thread_title();
            // …and the suggestion they moved past is back
            // (docs/input/prompt-suggestion.md).
            self.restore_prompt_suggestion();
        }
        messages.reverse();
        let mut pairs = Vec::new();
        let mut texts = Vec::with_capacity(messages.len());
        for message in messages {
            pairs.extend(
                crate::paste::image_placeholder_occurrences(&message.text)
                    .into_iter()
                    .zip(message.images),
            );
            texts.push(message.text);
        }
        (texts.join("\n"), pairs)
    }
}

impl App {
    /// A `UserPromptSubmit` hook refused the prompt before the first request
    /// (`docs/extensions/hooks.md`): end the turn and roll the submission back —
    /// Claude Code's "erased from context". The just-recorded user
    /// message(s) leave history (the recorder's shrink-rewrite erases them
    /// from the rollout too), the text returns to the composer exactly like
    /// the interrupt-undo (so nothing typed is lost, and nothing the hook
    /// censored ever reaches a later turn's context), and a red notice
    /// carrying only the *reason* is the visible record. Trailing
    /// `HookNote`s survive the pop — a SessionStart hook's context persists
    /// even when the prompt is refused, both references' rule — but the text
    /// an MCP prompt loaded for the refused command goes with it. Returns
    /// whether a submission was rolled back (a stale event rolls nothing).
    pub fn block_prompt(&mut self, reason: &str) -> bool {
        self.rollback_prompt(Some(format!(
            "Prompt blocked by UserPromptSubmit hook: {reason}"
        )))
    }

    /// The user stopped a new goal before its opening hooks approved it.
    /// Restore the command as a draft so a resume cannot bypass those hooks.
    pub fn withdraw_goal_submission(&mut self) -> bool {
        self.submitting_goal() && self.rollback_prompt(None)
    }

    /// End the turn and return its submission to the composer, with `notice`
    /// as the red line saying why.
    pub(super) fn rollback_prompt(&mut self, notice: Option<String>) -> bool {
        self.tool_drafts.clear();
        if self.streaming.take().is_none() {
            return false;
        }
        let goal_submission = self.reject_goal_submission();
        self.status = None;
        // The model has read nothing yet, so all that can lie on top of the
        // submission are notes and the app's own lines, such as a paste that
        // failed while a hook was deciding or an MCP prompt was loading.
        let submitted = self.history.iter().rposition(|item| match item {
            HistoryItem::HookNote(_) => false,
            HistoryItem::Message(m) => !matches!(m.role, Role::Local | Role::System | Role::Error),
            _ => true,
        });
        let mut after = self.history.split_off(submitted.map_or(0, |last| last + 1));
        // A summary shown while the hook was deciding can contain the
        // refused objective. Remove that echo and its guidance with the
        // submission. Session-start notes and unrelated local notices stay.
        after.retain(|item| match item {
            HistoryItem::HookNote(note) => {
                !(note.is_prompt()
                    || crate::mode_notes::is_note(item)
                    || goal_submission && note.label == "Goal")
            }
            HistoryItem::Message(m) => !(goal_submission && m.role == Role::Local),
            _ => true,
        });
        let rolled =
            matches!(self.history.last(), Some(HistoryItem::Message(m)) if m.role.is_user());
        let restored = rolled.then(|| self.take_trailing_user_messages());
        let kept = self.history.len();
        self.history.append(&mut after);
        if let Some((text, pairs)) = restored {
            // The answer can come at any time, so the box may be a search's
            // or a modal's by now.
            self.cancel_history_search();
            self.edit_own_draft(|app| app.return_submission(text, pairs, goal_submission));
        }
        if let Some(notice) = notice {
            self.record_message(Role::Error, notice);
        }
        self.flush_goal_update();
        // The pop was a non-append mutation even when the take bumped
        // already — cheap insurance for the transcript cache's frozen
        // prefix (docs/rendering/tool-view-performance.md).
        self.history_rewritten(kept);
        rolled
    }

    /// Put a submission taken back out of history into the composer.
    fn return_submission(
        &mut self,
        text: String,
        images: Vec<(String, PathBuf)>,
        goal_submission: bool,
    ) {
        // A slow hook may answer over a newer draft or a goal page.
        // Retire the page before restoring a chat prompt into its field.
        // Like Ctrl+C, preserve the displaced draft only for local recall,
        // expanding pastes, masking secrets and dropping its attachments.
        let (draft, _) = self.take_draft();
        let draft = match self.goal_page.take() {
            Some(GoalPage::Edit) if !draft.is_empty() => format!("/goal {draft}"),
            Some(GoalPage::Replace { objective, .. }) => format!("/goal {objective}"),
            _ if self.shell_mode => format!("!{draft}"),
            _ => draft,
        };
        if !draft.is_empty() {
            self.input_history.record_ephemeral(&draft);
        }
        // The /init special case, the interrupt-undo's rule: the user
        // typed "/init", not the canned prompt (docs/slash-commands/init.md).
        let text = if goal_submission {
            format!("/goal {text}")
        } else if text == INIT_PROMPT.trim_end() {
            "/init".to_string()
        } else {
            text
        };
        self.recall_input(&text);
        self.images = images;
    }
}

/// What a backend error leaves behind, handed to the event loop to flush to
/// scrollback. The partial reply (if any), the tool calls the error cut short
/// (if any were live), and the error are also recorded in [`App::history`] so
/// a later resize repaints them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamError {
    /// The reply text streamed before the error, if any of it wasn't blank.
    pub partial: Option<String>,
    /// Every tool call that was live when the backend died — the one mid-run
    /// and each parallel batch sibling still waiting behind it, in the
    /// model's order — now resolved as [`ToolStatus::Failed`] with
    /// [`ERROR_TOOL_OUTPUT`]; empty when none was. The stream contract allows
    /// `Error` in place of `StreamDone` at any point, `ToolEnd` still owed
    /// (the interrupt's [`InterruptedTurn::Kept`] twin).
    pub tools: Vec<ToolCall>,
    /// The live agent group the error resolved (its foreground agents marked
    /// interrupted, the [`AgentGroup`] recorded in history) — the loop
    /// commits its tree cell like the interrupt path. `None` when no group
    /// was live. See `docs/agents/agent-tool.md`.
    pub agents: Option<AgentGroup>,
    /// The error message to show the user.
    pub error: String,
}

/// Where the reply attempt now streaming began ([`App::track_attempt`]) —
/// what [`App::withdraw_attempt`] takes the turn back to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct AttemptFloor {
    /// The history's length at the attempt's first piece of output.
    history: usize,
    /// The `/compact` summary's length then. Unlike the reply buffer, which
    /// every round boundary flushes, the summary runs on across rounds — one
    /// the output cap cut off goes on in another — so what the rounds before
    /// the attempt wrote is still in it.
    summary: usize,
}

/// What [`App::withdraw_attempt`] took back of a failed reply attempt, for the
/// boundary to settle the screen by (`docs/llm/offline.md` *A connection lost
/// mid-reply*). The default — nothing at all — is a retry before any content.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[must_use]
pub struct Withdrawn {
    /// History items the attempt had recorded and the withdrawal popped — a
    /// finalised run of its text, a thought it settled. Whatever of them
    /// reached scrollback is now on screen with nothing behind it, so the
    /// boundary rebuilds from history.
    pub records: usize,
    /// Whether the strip was showing any of the attempt's output — reply text,
    /// an open thought, a `write` previewing — which goes with the next frame.
    pub live: bool,
}

impl Withdrawn {
    /// Did the withdrawal take back anything the user could see?
    #[must_use]
    pub const fn anything(self) -> bool {
        self.records > 0 || self.live
    }
}

/// What interrupting a turn leaves behind ([`App::interrupt_turn`]), handed to
/// the event loop to decide how to settle the screen.
///
/// Two outcomes, mirroring codex's "keep what streamed" versus this codebase's
/// "nothing streamed yet, so undo it" divergence (see `docs/input/interrupt.md`):
#[derive(Debug, Clone, PartialEq, Eq)]
// `Kept` is far larger than the empty `Undone`, by design: it carries the
// whole settled turn. One of these is built per Esc press and consumed
// immediately — never stored, never collected — so the size difference the
// lint guards against costs nothing here.
#[allow(clippy::large_enum_variant)]
pub enum InterruptedTurn {
    /// The turn had produced **no output** (no partial reply, no tool call —
    /// running or waiting) and nothing was queued behind it, or it was still
    /// loading an MCP prompt, so the whole submission is rolled back rather
    /// than interrupted: [`App::interrupt_turn`] has already pulled the
    /// turn's user message(s) back into the composer and dropped them from
    /// [`App::history`], recording **no** `Conversation interrupted` notice
    /// (there was nothing to keep). The loop repaints scrollback without the
    /// undone message. The user's "there's no output yet, move it back to the
    /// textarea" case.
    Undone,
    /// Some output had streamed — a partial reply and/or tool calls — so it
    /// is **kept** in the transcript (codex never retracts what streamed).
    /// All of it but the receipt is also recorded in [`App::history`] so a
    /// later resize repaints it; the boundary records the receipt itself.
    Kept {
        /// The reply text streamed since the last flush, if any of it wasn't
        /// blank.
        partial: Option<String>,
        /// Every tool call that was live — the one mid-run and each parallel
        /// batch sibling still waiting behind it, in the model's order — now
        /// resolved as failed with [`INTERRUPT_TOOL_OUTPUT`]; empty when none
        /// was (`docs/input/interrupt.md`).
        tools: Vec<ToolCall>,
        /// The red terminal notice to commit to scrollback — [`INTERRUPT_NOTICE`]
        /// for a normal turn, or **`None`** for a `!` shell turn, whose
        /// `⎿ Interrupted by user` cell already says it (so a second
        /// `Conversation interrupted` line would be redundant). Whatever this
        /// holds, [`App::interrupt_turn`] has already recorded it in
        /// [`App::history`] to match.
        notice: Option<&'static str>,
        /// The live agent group the interrupt resolved (its foreground agents
        /// marked interrupted, the [`AgentGroup`] recorded in history) — the
        /// loop commits its tree cell before the notice, and kills the
        /// group's subagents via the registry. `None` when no group was live.
        /// See `docs/agents/agent-tool.md`.
        agents: Option<AgentGroup>,
        /// The turn's receipt, to commit under the notice: the summary a
        /// finished turn ends on, its tokens the tally the line was showing
        /// (`≈`-marked for the share no usage frame reported). **Built, not
        /// recorded** — [`App::take_turn_summary`]'s split: the boundary
        /// settles the background completions held during the turn first, so
        /// they land above the receipt as they do above a finished turn's,
        /// then records it with [`App::record_turn_summary`]. `None` for a
        /// `!` shell or a `/compact` turn, whose cells are their own records
        /// (`docs/input/interrupt.md`).
        summary: Option<TurnSummary>,
    },
}
