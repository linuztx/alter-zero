//! `/goal` at the boundary (`docs/slash-commands/goal.md`): commit the goal
//! notes the app records, keep the `updategoal` tool's shared goal in step
//! with the app's, and settle the goal at every turn's end. The decisions —
//! what a command does, when a goal turn is due, what each turn adds up —
//! are the app's (`App::goal_command`, `App::goal_turn_due`,
//! `App::settle_goal`); the goal turn itself starts in `turn.rs`, beside the
//! other turn starts (`Session::start_goal_turn_if_due`).

use ratatui::text::Line;

use alter_zero::app::{GoalNote, ToastKind};
use alter_zero::ui;

use super::Session;

impl Session<'_> {
    /// Replace the tool's shared goal with the app's — after every change the
    /// app makes on its own: a command, a turn's end, a rewind, a resume. The
    /// agent's call needs none: the tool thread applied it to the registry,
    /// and the app mirrors it (`App::mirror_goal_call`). Not while a goal set
    /// mid-turn waits for the turn's end (`App::goal_set_mid_turn`): the
    /// running turn was started for the goal before it, so the tool answers
    /// it from that one, and the turn's end syncs the new goal.
    pub(crate) fn sync_goal_registry(&self) {
        if self.app.goal_set_mid_turn() {
            return;
        }
        self.goal_registry.replace(self.app.goal().cloned());
    }

    /// Commit goal notes the app just recorded: each note's `◎` line and its
    /// spacer, exactly as the conversation repaints them — a goal's first
    /// turn shows none. Reseated first, like every commit (invariant 3), and
    /// left to the history while a view defers commits: its closing rebuild
    /// paints them.
    pub(crate) fn commit_goal_notes(&mut self, notes: &[GoalNote]) {
        if !self.commits_allowed() {
            return;
        }
        let width = self.term.screen().width;
        let mut lines: Vec<Line<'static>> = Vec::new();
        for note in notes {
            let rows = ui::goal_note_lines(note, width);
            if !rows.is_empty() {
                lines.extend(rows);
                lines.push(Line::default());
            }
        }
        if lines.is_empty() {
            return;
        }
        let height = self.live_region_height();
        self.term.set_view_height(height);
        self.term.insert_before(lines);
    }

    /// The goal's part of a turn's end (`Session::dispatch_after_turn`): the
    /// app settles it — the goal turn that ran adds up, and may stop the goal
    /// — and records the notes owed to the turn's end, which commit below the
    /// turn's rows.
    pub(crate) fn settle_goal(&mut self) {
        let notes = self.app.settle_goal();
        self.commit_goal_notes(&notes);
        self.sync_goal_registry();
    }

    /// `/goal …` ran (`Action::Goal`): commit what it recorded, raise its
    /// toast, sync the tool's goal, and start a goal turn if one is due now —
    /// a goal set or resumed between turns starts at once.
    pub(crate) fn on_goal_command(&mut self, notes: &[GoalNote], toast: Option<String>) {
        self.commit_goal_notes(notes);
        if let Some(toast) = toast {
            self.toast(toast, ToastKind::Info);
        }
        self.sync_goal_registry();
        self.start_goal_turn_if_due();
    }

    /// A conversation was loaded (`/resume`, `--continue`): sync the goal it
    /// brought back and say how to continue one that came back paused. A
    /// headless run says nothing — it has no `/goal` to type.
    pub(crate) fn restore_goal(&mut self) {
        self.sync_goal_registry();
        if self.headless {
            return;
        }
        if let Some(notice) = self.app.goal_restored_notice() {
            self.toast(notice, ToastKind::Info);
        }
    }
}
