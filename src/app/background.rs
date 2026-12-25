//! Background shells: the roster behind `run_in_background` and Ctrl+B, the
//! ↓ manager band, and the completion notices they post.
//! See `docs/tools/background.md`.

use super::*;
use crate::pty::report::tail_start;

/// One background shell's completion, committed to history as a one-line
/// notice cell (`● Background command "{description}" completed (exit code
/// 0)` — green bullet on success, red on failure or a user stop). The
/// `output_tail` rides the item for the model's context
/// ([`crate::context::context_messages`]) but is never rendered — the model
/// summarises it in the automatic follow-up turn. See `docs/tools/background.md`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackgroundNotice {
    /// The human description shown in the headline: the model-supplied
    /// `description` argument, falling back to the command line.
    pub description: String,
    /// The registry task id (`bvyo7tkbe`, …) — the record's internal key
    /// (never model-facing: the launch text and the context note both
    /// identify the shell by its description alone).
    pub id: String,
    /// The exit code, or `None` when the process died to a signal.
    pub code: Option<i32>,
    /// Whether the user stopped it (the manager's `x` / a `/clear` sweep).
    pub killed: bool,
    /// The last lines of output at exit — context-only, never rendered.
    pub output_tail: String,
    /// The launching subagent's **type label** (`general-purpose`), when a
    /// subagent launched the shell — the headline's ` · from the {type}
    /// agent` suffix and the context note's attribution
    /// (`docs/agents/agent-tool.md`). `None` = the main conversation.
    pub origin: Option<String>,
    /// The session did not end: it **stopped to ask for input** nobody was
    /// there to see (`docs/tools/bash-tools.md`). Still running, so the note names
    /// its session for `bashsend`/`bashkill`, and `output_tail` is its
    /// screen; `code` and `killed` say nothing.
    pub waiting: bool,
    /// Wall-clock stamp of when the completion was recorded. Recorded but not
    /// displayed, like tool stamps. See `docs/rendering/timestamps.md`.
    pub timestamp: String,
}

impl BackgroundNotice {
    /// Did the command succeed (exit code 0, not stopped by the user)? Picks
    /// the notice bullet colour: green for success, red otherwise — amber for
    /// a session [`waiting`](Self::waiting) for input, which has not ended.
    #[must_use]
    pub fn ok(&self) -> bool {
        !self.waiting && !self.killed && self.code == Some(0)
    }

    /// The rendered one-liner: `Background command "{description}" {outcome}`
    /// — plus a ` · from the {type} agent` suffix when a subagent launched
    /// the shell.
    #[must_use]
    pub fn headline(&self) -> String {
        let outcome = self.outcome_phrase();
        let mut headline = format!("Background command \"{}\" {outcome}", self.description);
        if let Some(origin) = &self.origin {
            headline.push_str(&format!(" · from the {origin} agent"));
        }
        headline
    }

    /// The outcome clause of the headline / context note — an ended shell's
    /// in the words a companion call naming it uses too
    /// ([`crate::background::exit_outcome`]).
    #[must_use]
    pub fn outcome_phrase(&self) -> String {
        if self.waiting {
            return "is waiting for input".to_string();
        }
        crate::background::exit_outcome(self.code, self.killed)
    }

    /// The model-facing context note: the headline plus the output tail (the
    /// bracketed user-role form `context::context_messages` sends). Also the
    /// automatic follow-up turn's prompt text. A subagent-launched shell is
    /// attributed (`launched by the {type} agent`) so the reader knows whose
    /// task it belonged to.
    ///
    /// A session [`waiting`](Self::waiting) for input is still running, so its
    /// note names the session — the id `bashsend` and `bashkill` take — and
    /// shows its screen rather than a final output.
    #[must_use]
    pub fn context_text(&self) -> String {
        let tail = if self.output_tail.trim().is_empty() {
            "(no output)"
        } else {
            self.output_tail.trim_end_matches('\n')
        };
        let origin = self
            .origin
            .as_ref()
            .map(|agent| format!(" (launched by the {agent} agent)"))
            .unwrap_or_default();
        if self.waiting {
            return format!(
                "[background] Background command \"{}\"{origin} {} (session {}).\n\
                 Screen (tail):\n{tail}\n\
                 Answer it with bashsend, or stop it with bashkill.",
                self.description,
                self.outcome_phrase(),
                self.id,
            );
        }
        format!(
            "[background] Background command \"{}\"{origin} {}.\nFinal output (tail):\n{tail}",
            self.description,
            self.outcome_phrase(),
        )
    }
}

/// One **running** background shell, as the pure state sees it (the process
/// itself lives in the boundary's `background::BackgroundRegistry`; its
/// events — start, output lines, exit — are applied here). An exited shell
/// leaves the list ([`App::bg_exited`]): the completion notice is the record.
/// See `docs/tools/background.md`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackgroundShell {
    /// The registry task id (`bvyo7tkbe`, …).
    pub id: String,
    /// The command line, shown in the ↓ manager's list and details view.
    pub command: String,
    /// The model-supplied description (notices fall back to the command).
    pub description: Option<String>,
    /// Whether the model launched it — its completion then auto-starts a
    /// follow-up turn; a user-launched (`!` + Ctrl+B) shell only commits the
    /// notice.
    pub from_model: bool,
    /// The launching **subagent** (id + type), when one launched it — named on
    /// both of the ↓ manager's pages and used to route the completion
    /// note back into that agent's loop (`docs/agents/agent-tool.md`). `None` = the
    /// main conversation.
    pub origin: Option<crate::background::BgOrigin>,
    /// The live output **tail** (capped at `BG_TAIL_MAX_BYTES`, trimmed to
    /// line boundaries) — what the details view's output box tails and the
    /// completion notice snapshots. The full output is teed to the task's
    /// interim-output file at the boundary.
    pub output: String,
    /// Whether `output` has let older lines go to stay under that cap.
    pub output_trimmed: bool,
    /// Whether `output` is a terminal session's screen, a picture whose
    /// columns line up, rather than a pipe's log.
    pub is_screen: bool,
    /// The most [`output_lines`](Self::output_lines) there have been at once,
    /// counted as far as `BG_OUTPUT_LINES`. The details page's box keeps a
    /// row for each: neither a program that clears its screen to draw it
    /// again nor a long line that pushes several out of the tail moves the
    /// page.
    pub most_lines: usize,
    /// How long the shell has been running — boundary-injected before each
    /// draw ([`App::set_background_runtime`], the `set_status_times` pattern).
    pub runtime: Duration,
}

impl BackgroundShell {
    /// The lines of [`output`](Self::output) worth showing: the blank ones at
    /// either end say nothing.
    pub fn output_lines(&self) -> impl DoubleEndedIterator<Item = &str> {
        self.output.trim_matches('\n').lines()
    }

    /// Bring [`most_lines`](Self::most_lines) up to date with a changed
    /// `output`. Read from the end, so a flood of output costs a few lines an
    /// event rather than the whole tail.
    fn count_lines(&mut self) {
        let lines = self.output_lines().rev().take(BG_OUTPUT_LINES).count();
        self.most_lines = self.most_lines.max(lines);
    }
}

/// The most lines of a shell's output the ↓ manager's details page shows.
pub(crate) const BG_OUTPUT_LINES: usize = 10;

/// The retained size of a background shell's in-memory output tail. Trimmed
/// from the **front** on line boundaries, so the details view / completion
/// notice always see the newest lines.
const BG_TAIL_MAX_BYTES: usize = 16 * 1024;

/// How much of a finished shell's tail rides its completion notice into the
/// model's context — enough to summarise from without bloating every later
/// turn (the full output is still in the task's interim-output file).
const BG_NOTICE_TAIL_MAX_BYTES: usize = 4 * 1024;

/// …and at most this many lines of it.
const BG_NOTICE_TAIL_MAX_LINES: usize = 30;

/// What a background shell left behind when it exited ([`App::bg_exited`]) —
/// held in `App::pending_bg` and settled at the next **safe boundary**
/// (a tool resolution / segment flush mid-turn, else the turn end; at once
/// while idle): the loop records a [`BackgroundNotice`] for it, its
/// [`context_text`](BgCompletion::context_text) having already been posted
/// onto the registry's notice board for the in-flight agent. See
/// `docs/tools/background.md`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BgCompletion {
    pub id: String,
    pub command: String,
    pub description: Option<String>,
    pub from_model: bool,
    /// The launching subagent, when one did — the boundary routes the note
    /// into that agent's running loop first, falling back to the shared
    /// board when it already settled (`docs/agents/agent-tool.md`).
    pub origin: Option<crate::background::BgOrigin>,
    /// Exit code, or `None` when the process died to a signal.
    pub code: Option<i32>,
    /// Whether the user stopped it (`x` in the manager, or a kill sweep).
    pub killed: bool,
    /// The output tail at exit (already capped for the notice) — or, for a
    /// session [`waiting`](Self::waiting), its screen as it asks.
    pub output_tail: String,
    /// Not an exit: the session stopped to ask for input nobody saw
    /// ([`App::bg_waiting`], `docs/tools/bash-tools.md`), and runs on.
    pub waiting: bool,
}

impl BgCompletion {
    /// The notice's display description: the model's `description` argument,
    /// falling back to the command line.
    #[must_use]
    pub fn display_description(&self) -> &str {
        self.description.as_deref().unwrap_or(&self.command)
    }

    /// The model-facing context note — byte-identical to the
    /// [`BackgroundNotice::context_text`] the settle later records for this
    /// completion, so the note the in-flight agent injects mid-turn and the
    /// one every later turn's derived context replays never diverge (the
    /// timestamp, stamped only at settle, plays no part in the text).
    #[must_use]
    pub fn context_text(&self) -> String {
        BackgroundNotice {
            description: self.display_description().to_string(),
            id: self.id.clone(),
            code: self.code,
            killed: self.killed,
            output_tail: self.output_tail.clone(),
            origin: self.origin_label(),
            waiting: self.waiting,
            timestamp: String::new(),
        }
        .context_text()
    }

    /// The launching subagent's type label, when one launched the shell —
    /// what the notice displays and persists.
    #[must_use]
    pub fn origin_label(&self) -> Option<String> {
        self.origin.as_ref().map(|origin| origin.agent_type.clone())
    }
}

/// A notice held for the conversation until the model reads it — a shell's
/// [`BgCompletion`] or an agent's [`AgentNotice`] — beside the number of the
/// board note carrying it to the model
/// ([`PendingNotice::seq`](crate::background::PendingNotice::seq); `None` when
/// none does: a subagent's shell reports to that agent's own queue).
///
/// The number is what places the notice in the conversation: the in-flight
/// agent announces each note it reads
/// ([`StreamEvent::NoticeDelivered`](crate::stream::StreamEvent::NoticeDelivered))
/// and the loop records the held notice right there, which is the one place
/// the transcript can put it without claiming the model read it earlier than
/// it did. What no agent reads settles at the turn's end, to ride the next
/// turn's context. See `docs/tools/background.md`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Held<T> {
    pub seq: Option<u64>,
    pub notice: T,
}

/// Which page of the ↓ background manager band is showing. The band is
/// **inline** (it replaces the composer, exactly like the `/model` picker —
/// never an alternate-screen [`View`]) and owns every key while open. See
/// `docs/tools/background.md`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackgroundView {
    /// The shell list: how many run, and a selectable row for each with its
    /// runtime. Always over at least one running shell in the app: the band
    /// opens from the footer indicator (which needs one) and closes with the
    /// last one ([`bg_exited`](App::bg_exited)) — the renderer's
    /// `No shells running` page is the defensive fallback for a band
    /// opened with an empty list.
    List {
        /// The highlighted row, which follows its shell as others exit.
        selected: usize,
    },
    /// One shell's details: its runtime and command over a live output
    /// box. Keyed by id so a *different* shell exiting never retargets the
    /// view; when this shell exits the view falls back to the list — or, when
    /// it was the last one, the band closes.
    Details { id: String },
}

/// The completion-notice tail of a shell's output: the last
/// [`BG_NOTICE_TAIL_MAX_LINES`] lines, additionally capped at
/// [`BG_NOTICE_TAIL_MAX_BYTES`] (front-trimmed on line, then char,
/// boundaries) — what rides the notice into the model's context.
fn notice_tail(output: &str) -> String {
    let trimmed = output.trim_end_matches('\n');
    if trimmed.is_empty() {
        return String::new();
    }
    let lines: Vec<&str> = trimmed.split('\n').collect();
    let keep = lines.len().min(BG_NOTICE_TAIL_MAX_LINES);
    let mut tail = lines[lines.len() - keep..].join("\n");
    let start = tail_start(&tail, BG_NOTICE_TAIL_MAX_BYTES);
    tail.drain(..start);
    tail
}

impl App {
    /// The running background shells, oldest first (see `docs/tools/background.md`).
    #[must_use]
    pub fn background(&self) -> &[BackgroundShell] {
        &self.background
    }

    /// The running background shell with this registry id, if it still runs.
    #[must_use]
    pub fn background_shell(&self, id: &str) -> Option<&BackgroundShell> {
        self.background.iter().find(|shell| shell.id == id)
    }

    /// The shell the ↓ manager's details page is watching, if that page is
    /// open: the one place a shell's output is drawn
    /// ([`ui::background_view_lines`](crate::ui::background_view_lines)).
    #[must_use]
    pub fn watched_background_shell(&self) -> Option<&BackgroundShell> {
        let Some(BackgroundView::Details { id }) = &self.background_view else {
            return None;
        };
        self.background_shell(id)
    }

    /// Whether shell `id`'s output is on screen: its details page is open
    /// and neither an overlay nor a modal covers it. A chunk
    /// ([`bg_output`](App::bg_output)) or a screen
    /// ([`bg_screen`](App::bg_screen)) for a shell that isn't changes nothing
    /// a frame would show, so the loop books no frame for it: a background
    /// shell that keeps printing must not keep an idle app drawing
    /// (`docs/performance/idle-cpu.md`). The chunk is still kept, for the
    /// page and the completion notice, and an overlay's return repaints the
    /// region whole.
    #[must_use]
    pub fn bg_output_shown(&self, id: &str) -> bool {
        !self.view.is_overlay()
            && !self.modal_open()
            && self
                .watched_background_shell()
                .is_some_and(|shell| shell.id == id)
    }

    /// Is the footer's shell indicator lit (↓ pressed, Enter pending)?
    /// [`ui::footer_model_line`] paints that segment on cyan while it is.
    ///
    /// [`ui::footer_model_line`]: crate::ui::footer_model_line
    #[must_use]
    pub const fn background_focused(&self) -> bool {
        self.background_focus
    }

    /// A background shell started (the registry's `BgEvent::Started`): list it
    /// so the footer count, the summary suffix, and the ↓ manager see it —
    /// the one shared list, whatever session view is up, so a subagent's
    /// launch stacks into the same count (`origin` says whose it is).
    pub fn bg_started(
        &mut self,
        id: &str,
        command: &str,
        description: Option<String>,
        from_model: bool,
        origin: Option<crate::background::BgOrigin>,
    ) {
        self.background.push(BackgroundShell {
            id: id.to_string(),
            command: command.to_string(),
            description,
            from_model,
            origin,
            output: String::new(),
            output_trimmed: false,
            is_screen: false,
            most_lines: 0,
            runtime: Duration::ZERO,
        });
    }

    /// Append a chunk of a background shell's live output (the registry's
    /// `BgEvent::Output`), keeping only the newest `BG_TAIL_MAX_BYTES` —
    /// trimmed from the front on line boundaries so the details view always
    /// tails whole lines. Unknown ids (a chunk racing its shell's removal)
    /// are dropped.
    pub fn bg_output(&mut self, id: &str, chunk: &str) {
        let Some(shell) = self.background.iter_mut().find(|shell| shell.id == id) else {
            return;
        };
        shell.output.push_str(chunk);
        let start = tail_start(&shell.output, BG_TAIL_MAX_BYTES);
        if start > 0 {
            shell.output.drain(..start);
            shell.output_trimmed = true;
        }
        shell.count_lines();
    }

    /// Replace a TTY session's output with its screen as it now stands (the
    /// registry's `BgEvent::Screen` — `docs/tools/interactive-shell.md`): a
    /// terminal is a picture, not a log, so each screen supersedes the last
    /// and the details box shows what a terminal would. Unknown ids (a screen
    /// racing its shell's removal) are dropped.
    pub fn bg_screen(&mut self, id: &str, text: &str) {
        if let Some(shell) = self.background.iter_mut().find(|shell| shell.id == id) {
            shell.output.clear();
            shell.output.push_str(text);
            shell.is_screen = true;
            shell.count_lines();
        }
    }

    /// Inject a background shell's runtime before a draw (the
    /// [`set_status_times`](App::set_status_times) pattern — the started
    /// clocks live at the boundary). Unknown ids are ignored.
    pub fn set_background_runtime(&mut self, id: &str, runtime: Duration) {
        if let Some(shell) = self.background.iter_mut().find(|shell| shell.id == id) {
            shell.runtime = runtime;
        }
    }

    /// A background shell exited (the registry's `BgEvent::Exited`): remove it
    /// from the list and return its completion for the loop to settle —
    /// deferred to the next safe boundary while a turn is in flight
    /// ([`defer_bg_completion`](App::defer_bg_completion)), else settled at
    /// once. A details view watching this shell falls back to the list, whose
    /// highlight otherwise stays on its shell, and the **last** shell exiting
    /// closes the band outright — the manager only ever shows while something
    /// is running, so with nothing left to manage the composer comes back
    /// instead of an empty page (docs/tools/background.md); `None` for an unknown
    /// id (already swept — e.g. by `/clear` — so no notice is owed).
    pub fn bg_exited(&mut self, id: &str, code: Option<i32>, killed: bool) -> Option<BgCompletion> {
        let index = self.background.iter().position(|shell| shell.id == id)?;
        let shell = self.background.remove(index);
        if self.background.is_empty() {
            // The footer's indicator goes with the last shell — nothing left
            // to keep lit — and so does the band it is the entry point for:
            // the manager is a view onto *running* shells, so the page that
            // outlives them all is just a dead end asking to be dismissed
            // (docs/tools/background.md).
            self.background_focus = false;
            self.background_view = None;
        } else {
            match &mut self.background_view {
                Some(BackgroundView::Details { id: watched }) if *watched == id => {
                    self.background_view = Some(BackgroundView::List {
                        selected: index.min(self.background.len() - 1),
                    });
                }
                Some(BackgroundView::List { selected }) => {
                    // The highlight stays on its shell, so Enter and `x` still
                    // mean the one the user chose: a shell that leaves from
                    // above it moves it up a row with its neighbours.
                    if index < *selected {
                        *selected -= 1;
                    }
                    *selected = (*selected).min(self.background.len() - 1);
                }
                _ => {}
            }
        }
        Some(BgCompletion {
            id: shell.id,
            command: shell.command,
            description: shell.description,
            from_model: shell.from_model,
            origin: shell.origin,
            code,
            killed,
            output_tail: notice_tail(&shell.output),
            waiting: false,
        })
    }

    /// A background session stopped to ask for input nobody saw (the
    /// registry's `BgEvent::Waiting`, `docs/tools/bash-tools.md`): its notice, for
    /// the loop to settle like a completion's — posted for the model, and
    /// recorded at the next safe boundary — while the shell **stays** in the
    /// list, still running. `None` for an unknown id.
    #[must_use]
    pub fn bg_waiting(&self, id: &str) -> Option<BgCompletion> {
        let shell = self.background_shell(id)?;
        Some(BgCompletion {
            id: shell.id.clone(),
            command: shell.command.clone(),
            description: shell.description.clone(),
            from_model: shell.from_model,
            origin: shell.origin.clone(),
            code: None,
            killed: false,
            output_tail: notice_tail(&shell.output),
            waiting: true,
        })
    }

    /// Hold a completion that landed mid-turn until the model reads it —
    /// `seq` the board note that carries it there ([`Held`]).
    pub fn defer_bg_completion(&mut self, completion: BgCompletion, seq: Option<u64>) {
        self.pending_bg.push_back(Held {
            seq,
            notice: completion,
        });
    }

    /// The held completion board note `seq` carried — the in-flight agent
    /// just read it (`StreamEvent::NoticeDelivered`), so it settles now, in
    /// that place. `None` when no held completion is that note's.
    pub fn take_delivered_bg_completion(&mut self, seq: u64) -> Option<BgCompletion> {
        let index = self
            .pending_bg
            .iter()
            .position(|held| held.seq == Some(seq))?;
        self.pending_bg.remove(index).map(|held| held.notice)
    }

    /// Drain the held completions (empty when none is held) — what no agent
    /// read: the loop settles them at every turn end (`StreamDone`, `Error`,
    /// and the Esc interrupt alike) and at an idle arrival, to ride the next
    /// turn's context. See `docs/tools/background.md`.
    pub fn take_pending_bg_completions(&mut self) -> Vec<Held<BgCompletion>> {
        self.pending_bg.drain(..).collect()
    }

    /// Record a completion's [`BackgroundNotice`] in history (stamped like
    /// every recorded item) and return it for the loop to commit to
    /// scrollback. The notice is what repaints on resize, lists in the Ctrl+O
    /// transcript, and rides the derived context to the model.
    pub fn record_background_notice(&mut self, completion: &BgCompletion) -> BackgroundNotice {
        let notice = BackgroundNotice {
            description: completion.display_description().to_string(),
            id: completion.id.clone(),
            code: completion.code,
            killed: completion.killed,
            output_tail: completion.output_tail.clone(),
            origin: completion.origin_label(),
            waiting: completion.waiting,
            timestamp: self.now_stamp(),
        };
        self.history.push(HistoryItem::Background(notice.clone()));
        notice
    }

    /// Can Ctrl+B move the current command to the background? True while the
    /// front tool is a **running command** — a model shell launch, a
    /// companion waiting on its session (the wait ends, the session runs on
    /// — `docs/tools/interactive-shell.md`) or a `!`
    /// shell turn — the only runners that poll the registry's background
    /// request — **or while a foreground agent group runs** (its wait reads
    /// the same latch, which wakes it, and hands the rest of the group over,
    /// `docs/agents/agent-tool.md`) **or while an `agentoutput` waits** on an agent
    /// (the wait ends, the agent runs on — `docs/agents/agent-tools.md`). See
    /// `docs/tools/background.md`.
    #[must_use]
    pub fn can_move_to_background(&self) -> bool {
        if self
            .agent_group
            .as_ref()
            .is_some_and(|group| !group.background)
        {
            return true;
        }
        self.tool_queue.front().is_some_and(|tool| {
            tool.status == ToolStatus::Running
                && (tool.shell
                    || matches!(
                        tool.name.as_str(),
                        "Bash"
                            | crate::llm::tools::POWERSHELL_DISPLAY
                            | crate::llm::tools::POWERSHELL_WAIT_DISPLAY
                            | crate::llm::tools::BASH_SEND_DISPLAY
                            | crate::llm::tools::BASH_WAIT_DISPLAY
                            | crate::llm::tools::BASH_SESSION_TOOL_DISPLAY
                            | crate::llm::tools::AGENT_OUTPUT_DISPLAY
                    ))
        })
    }

    /// Should ↓ light up the footer's shell indicator? Only from an
    /// idle-looking composer — empty, not in shell mode, no palette/file band
    /// open — and only while a shell is actually **running**: the highlight
    /// lands *on* the footer's `{n} shell(s)` segment, so with no segment
    /// there is nothing to light and ↓ keeps its history-recall/cursor
    /// meaning. The manager has no hidden keybinding — no count, no way in.
    pub(super) fn background_focusable(&self) -> bool {
        !self.background.is_empty()
            && self.input.is_empty()
            && !self.shell_mode
            && self.command_menu.is_none()
            && self.file_search.is_none()
    }

    /// Open the ↓ manager band on the shell list, dismissing whatever shared
    /// the composer (the shortcuts band; the pickers own their keys, so they
    /// can't be open here) — including the footer highlight the band replaces.
    pub fn open_background_view(&mut self) {
        self.shortcuts_open = false;
        self.backtrack = Backtrack::default();
        self.background_focus = false;
        self.background_view = Some(BackgroundView::List { selected: 0 });
    }

    /// Keys while the footer's shell indicator is lit — the step ↓ takes
    /// *before* the band opens (Claude-Code-style, `docs/tools/background.md`).
    /// `Enter` opens the manager the indicator points at; `Esc`, `↑` and
    /// `Ctrl+C` dismiss the highlight; a second `↓` keeps it (there is only
    /// the one indicator). Returns `None` for every other key — the highlight
    /// clears and the key goes on to do its normal job (codex's
    /// reset-after-activity, the `?` band's rule).
    pub(super) fn on_key_background_focus(&mut self, key: KeyEvent) -> Option<Action> {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.background_focus = false;
            return Some(Action::None);
        }
        match key.code {
            // A *plain* Enter opens the band. Alt/Shift+Enter stay the newline
            // keys (docs/input/shift-enter.md) — they fall through below, dismissing
            // the highlight and inserting the newline, like Ctrl+J does.
            KeyCode::Enter
                if !key
                    .modifiers
                    .intersects(KeyModifiers::ALT | KeyModifiers::SHIFT) =>
            {
                self.open_background_view();
                Some(Action::None)
            }
            // A second ↓ steps past the shell indicator into the agent
            // roster's selection when one is listed (`docs/agents/agent-tool.md`) —
            // onto the last picked agent's row when there is one, else
            // `● main`; with no roster it keeps the highlight (the one
            // indicator).
            KeyCode::Down => {
                if self.agent_selectable() {
                    self.background_focus = false;
                    self.agent_selection = Some(self.agent_selection_start());
                }
                Some(Action::None)
            }
            KeyCode::Esc | KeyCode::Up => {
                self.background_focus = false;
                Some(Action::None)
            }
            _ => {
                self.background_focus = false;
                None
            }
        }
    }

    /// Close the ↓ manager band; the composer returns on the next draw.
    pub fn close_background_view(&mut self) {
        self.background_view = None;
    }

    /// Keys while the ↓ background manager band is open — it owns **every**
    /// key (routed at the top of [`on_key`](App::on_key)), like the `/model`
    /// picker. List: ↑/↓ move wrapping at the ends, Enter views the
    /// highlighted shell, `x` stops it, Esc/Ctrl+C close. Details: ← back to
    /// the list, Esc/Enter/Space close, `x` stops. See `docs/tools/background.md`.
    pub(super) fn on_key_background(&mut self, key: KeyEvent) -> Action {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.close_background_view();
            return Action::None;
        }
        let Some(view) = self.background_view.as_mut() else {
            return Action::None;
        };
        match view {
            BackgroundView::List { selected } => {
                let len = self.background.len();
                match key.code {
                    KeyCode::Up => *selected = wrap_step(*selected, len, -1),
                    KeyCode::Down => *selected = wrap_step(*selected, len, 1),
                    KeyCode::Enter => {
                        if let Some(shell) = self.background.get(*selected) {
                            let id = shell.id.clone();
                            self.background_view = Some(BackgroundView::Details { id });
                        }
                    }
                    KeyCode::Char('x') => {
                        if let Some(shell) = self.background.get(*selected) {
                            return Action::KillBackground(shell.id.clone());
                        }
                    }
                    KeyCode::Esc => self.close_background_view(),
                    _ => {}
                }
            }
            BackgroundView::Details { id } => match key.code {
                KeyCode::Left => {
                    let selected = self
                        .background
                        .iter()
                        .position(|shell| shell.id == *id)
                        .unwrap_or(0);
                    self.background_view = Some(BackgroundView::List { selected });
                }
                KeyCode::Esc | KeyCode::Enter | KeyCode::Char(' ') => self.close_background_view(),
                KeyCode::Char('x') => return Action::KillBackground(id.clone()),
                _ => {}
            },
        }
        Action::None
    }
}
