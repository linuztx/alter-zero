//! The other conversations live in this process, as the App on screen knows
//! them — what the boundary tells it about each parked conversation, this
//! directory's saved ones, the quit guard while another still works, and the
//! process state a switch moves from one App to the next. See
//! `docs/sessions/live-conversations.md`.

use super::*;

/// What follows the count in the quit guard's toast: the next step.
const QUIT_GUARD_NEXT_STEP: &str = "— ctrl+c again to quit";

/// What a working conversation's details say while no tool of its runs.
pub const LIVE_WORKING_DETAIL: &str = "Working…";

/// What names a conversation with nothing said in it yet.
pub const LIVE_UNTITLED: &str = "New conversation";

/// What another live conversation is doing, as its row and its toasts say.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LiveState {
    /// A permission prompt or a question of its own waits for the user.
    NeedsInput,
    /// Its turn runs, or one of its agents or shells does.
    Working,
    /// Nothing of it runs: it waits for its next message.
    Ready,
}

/// Another conversation live in this process, parked out of sight: the
/// summary the boundary hands the App on screen after each of its events
/// and each switch ([`App::set_other_conversations`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveConversation {
    /// The boundary's handle on it, unique among this process's live
    /// conversations — what a switch to it names.
    pub id: u64,
    /// Its thread's title, else its first message.
    pub title: String,
    /// What it is doing.
    pub state: LiveState,
    /// How long its turn has run, while one does.
    pub elapsed: Option<Duration>,
    /// What its row's details say: what waits for the user, what it is
    /// doing — words to read as they are — or, once it is ready, the first
    /// line of its last reply, as markdown for the page to render.
    pub detail: String,
}

/// A saved conversation of this directory, which the command center opens
/// beside the one on screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedConversation {
    /// Its rollout file.
    pub path: PathBuf,
    /// Its thread's title, else its first message.
    pub title: String,
    /// How long ago it was last written, in seconds.
    pub age_secs: u64,
}

impl App {
    /// This conversation summed up for the screen's App while it is parked
    /// (`docs/sessions/live-conversations.md`): what names it, what it is
    /// doing, and what its row's details say. `elapsed` is how long its turn
    /// has run, by the boundary's clock.
    #[must_use]
    pub fn live_summary(&self, id: u64, elapsed: Option<Duration>) -> LiveConversation {
        let title = self
            .thread_title()
            .map(str::to_string)
            .or_else(|| crate::session::preview_of(&self.history))
            .unwrap_or_else(|| LIVE_UNTITLED.to_string());
        let (state, detail) = if let Some(waiting) = self.waiting_line() {
            (LiveState::NeedsInput, waiting)
        } else if self.turn_active() {
            let detail = self.current_tool().map_or_else(
                || LIVE_WORKING_DETAIL.to_string(),
                |call| crate::agents::activity_line(&call.name, &self.shown_args(call), None),
            );
            (LiveState::Working, detail)
        } else if let Some(running) = self.running_counts() {
            (LiveState::Working, running)
        } else {
            (LiveState::Ready, self.last_reply_line())
        };
        LiveConversation {
            id,
            title,
            state,
            elapsed,
            detail,
        }
    }

    /// What the conversation waits on the user for, in one line — herdr's
    /// words for it (`crate::herdr`): the permission prompt open, else the
    /// question.
    fn waiting_line(&self) -> Option<String> {
        if let Some(prompt) = self.permission() {
            return Some(crate::herdr::permission_message(
                &prompt.request,
                self.path_display(),
            ));
        }
        self.ask()
            .map(|prompt| crate::herdr::question_message(&prompt.request.questions))
    }

    /// A call's arguments as its cell shows them: a file tool's path in the
    /// screen's form, anything else as given.
    fn shown_args(&self, call: &ToolCall) -> String {
        if crate::llm::tools::is_file_tool(&call.name) {
            self.path_display().display(&call.args)
        } else {
            call.args.clone()
        }
    }

    /// What still runs with no turn under way — `2 agents working · 1 shell
    /// running` — or `None` when nothing does.
    fn running_counts(&self) -> Option<String> {
        let agents = self
            .agents
            .iter()
            .filter(|run| crate::herdr::agent_busy(run))
            .count();
        let shells = self.background.len();
        let mut parts = Vec::new();
        if agents > 0 {
            let noun = if agents == 1 { "agent" } else { "agents" };
            parts.push(format!("{agents} {noun} working"));
        }
        if shells > 0 {
            let noun = if shells == 1 { "shell" } else { "shells" };
            parts.push(format!("{shells} {noun} running"));
        }
        (!parts.is_empty()).then(|| parts.join(" · "))
    }

    /// The first line of the newest reply with something on it, as markdown
    /// for the page to render — empty before the conversation has a reply.
    fn last_reply_line(&self) -> String {
        self.history
            .iter()
            .rev()
            .find_map(|item| match item {
                HistoryItem::Message(message) if message.role == Role::Assistant => message
                    .text
                    .lines()
                    .map(str::trim)
                    .find(|line| !line.is_empty())
                    .map(str::to_string),
                _ => None,
            })
            .unwrap_or_default()
    }

    /// Take the boundary's summaries of the other live conversations, and
    /// say what changed that the user should hear about: one starting to
    /// wait for them, else one finishing — `None` when nothing did.
    pub fn set_other_conversations(&mut self, list: Vec<LiveConversation>) -> Option<String> {
        let was = |id: u64| {
            self.other_conversations
                .iter()
                .find(|live| live.id == id)
                .map(|live| (live.state, live.elapsed))
        };
        let waiting = list.iter().find(|live| {
            live.state == LiveState::NeedsInput
                && was(live.id).is_some_and(|(state, _)| state != LiveState::NeedsInput)
        });
        let finished = list.iter().find_map(|live| {
            let (state, elapsed) = was(live.id)?;
            (live.state == LiveState::Ready && state != LiveState::Ready).then_some((live, elapsed))
        });
        let notice = match (waiting, finished) {
            (Some(live), _) => Some(format!("Conversation \"{}\" needs you", live.title)),
            (None, Some((live, Some(elapsed)))) => Some(format!(
                "Conversation \"{}\" finished · {}",
                live.title,
                format_elapsed(elapsed.as_secs())
            )),
            (None, Some((live, None))) => Some(format!("Conversation \"{}\" finished", live.title)),
            (None, None) => None,
        };
        self.other_conversations = list;
        notice
    }

    /// The other live conversations, as the boundary last summarized them.
    #[must_use]
    pub fn other_conversations(&self) -> &[LiveConversation] {
        &self.other_conversations
    }

    /// How many other conversations still wait for the user or work.
    #[must_use]
    pub fn working_conversations(&self) -> usize {
        self.other_conversations
            .iter()
            .filter(|live| live.state != LiveState::Ready)
            .count()
    }

    /// Start a new listing of this directory's saved conversations: the
    /// round its answer must carry.
    pub fn next_saved_round(&mut self) -> u64 {
        self.saved_round = self.saved_round.wrapping_add(1);
        self.saved_round
    }

    /// The round the newest listing was asked under — what the boundary
    /// tags the listing it starts with.
    #[must_use]
    pub const fn saved_round(&self) -> u64 {
        self.saved_round
    }

    /// The listing for `round`; an older round's is dropped.
    pub fn set_saved_conversations(&mut self, round: u64, list: Vec<SavedConversation>) {
        if round == self.saved_round {
            self.saved_conversations = list;
        }
    }

    /// This directory's saved conversations, newest first.
    #[must_use]
    pub fn saved_conversations(&self) -> &[SavedConversation] {
        &self.saved_conversations
    }

    /// The quit guard: a quit asked for while another conversation still
    /// works is answered with a toast that says so, and primes the next
    /// quit key to go through (`primed`, taken by [`on_key`](App::on_key)
    /// before the key was routed, so any other key lets it down).
    pub(super) fn guard_quit(&mut self, action: Action, primed: bool) -> Action {
        let working = self.working_conversations();
        if action != Action::Quit || primed || working == 0 {
            return action;
        }
        self.quit_primed = true;
        let noun = if working == 1 {
            "conversation"
        } else {
            "conversations"
        };
        Action::Toast(format!(
            "{working} other {noun} still working {QUIT_GUARD_NEXT_STEP}"
        ))
    }

    /// Move the screen's share of the process — the settings and the looks,
    /// the permission mode, the input history, the pages' rounds, what was
    /// seeded at startup — from `from`, the App leaving the screen, into
    /// this one, which takes it. `from` keeps its conversation, draft
    /// included. Usage since launch is summed rather than moved: what this
    /// App counted while parked joins the total, and `from` counts afresh.
    pub fn adopt_process_state_from(&mut self, from: &mut Self) {
        use std::mem::swap;
        // The bands and pages a key opens over the composer — closed when a
        // switch comes, but their rounds and kept answers run on.
        swap(&mut self.history_search, &mut from.history_search);
        swap(&mut self.shortcuts_open, &mut from.shortcuts_open);
        swap(&mut self.resume_picker, &mut from.resume_picker);
        swap(&mut self.model_picker, &mut from.model_picker);
        swap(&mut self.key_onboarding, &mut from.key_onboarding);
        swap(&mut self.settings_picker, &mut from.settings_picker);
        swap(&mut self.hooks_menu, &mut from.hooks_menu);
        swap(&mut self.skills_menu, &mut from.skills_menu);
        swap(&mut self.mcp_menu, &mut from.mcp_menu);
        swap(&mut self.plugins_menu, &mut from.plugins_menu);
        swap(&mut self.plugin_rounds, &mut from.plugin_rounds);
        swap(&mut self.config_review, &mut from.config_review);
        swap(&mut self.mascot_picker, &mut from.mascot_picker);
        swap(&mut self.spinner_picker, &mut from.spinner_picker);
        swap(&mut self.theme_picker, &mut from.theme_picker);
        swap(&mut self.donate_picker, &mut from.donate_picker);
        swap(&mut self.sponsor_page, &mut from.sponsor_page);
        swap(&mut self.discord_page, &mut from.discord_page);
        swap(&mut self.worktree_page, &mut from.worktree_page);
        swap(&mut self.worktree_round, &mut from.worktree_round);
        swap(&mut self.usage_page, &mut from.usage_page);
        swap(&mut self.usage_kept, &mut from.usage_kept);
        swap(&mut self.usage_rounds, &mut from.usage_rounds);
        swap(&mut self.secrets_page, &mut from.secrets_page);
        // The other conversations as the screen last heard of them, and
        // this directory's listing with the round the page asked in.
        swap(&mut self.other_conversations, &mut from.other_conversations);
        swap(&mut self.saved_conversations, &mut from.saved_conversations);
        swap(&mut self.saved_round, &mut from.saved_round);
        // The user's choices and the looks.
        swap(&mut self.settings, &mut from.settings);
        swap(&mut self.theme, &mut from.theme);
        swap(&mut self.spinner, &mut from.spinner);
        swap(&mut self.mascot, &mut from.mascot);
        swap(&mut self.permission_mode, &mut from.permission_mode);
        swap(&mut self.secret_metas, &mut from.secret_metas);
        swap(&mut self.secret_redactor, &mut from.secret_redactor);
        // What every conversation shares: ↑'s recall, the skills, the
        // project's instructions, the checkout's branch.
        swap(&mut self.input_history, &mut from.input_history);
        swap(&mut self.skills, &mut from.skills);
        swap(&mut self.user_instructions, &mut from.user_instructions);
        swap(&mut self.git_branch, &mut from.git_branch);
        // The banner's mascot and the frame clocks — the screen's.
        swap(&mut self.mascot_motion, &mut from.mascot_motion);
        swap(&mut self.mascot_clock, &mut from.mascot_clock);
        swap(&mut self.mascot_entrance, &mut from.mascot_entrance);
        swap(&mut self.mascot_preview, &mut from.mascot_preview);
        swap(&mut self.mascot_company, &mut from.mascot_company);
        swap(&mut self.mascot_seen, &mut from.mascot_seen);
        swap(&mut self.keys_taken, &mut from.keys_taken);
        swap(&mut self.pulse, &mut from.pulse);
        // The walks that must not start over: the tips, the status verbs.
        swap(&mut self.tip_cursor, &mut from.tip_cursor);
        swap(&mut self.verb_cursor, &mut from.verb_cursor);
        swap(&mut self.first_verb, &mut from.first_verb);
        // What startup seeded once.
        swap(&mut self.program_name, &mut from.program_name);
        swap(&mut self.clock, &mut from.clock);
        swap(&mut self.local_offset, &mut from.local_offset);
        swap(&mut self.rules_dir, &mut from.rules_dir);
        swap(&mut self.path_display, &mut from.path_display);
        // Summed, not moved: what this App counted while parked joins the
        // total, and the App leaving the screen counts afresh.
        let parked = std::mem::take(&mut self.usage_since_launch);
        self.usage_since_launch = std::mem::take(&mut from.usage_since_launch);
        self.usage_since_launch.add(&parked);
    }
}
