//! The goal at the boundary (`docs/slash-commands/goal.md`): starting a
//! goal's continuation turns, keeping the model's copy of the goal
//! ([`alter_zero::goal::GoalRegistry`]) in step with `App`'s, and handing
//! the goal to the rollout when it settles. The goal, its commands, its
//! guards and its accounting are `App`'s (`src/app/goal.rs`); this only
//! moves them.

use alter_zero::context;

use super::Session;

impl Session<'_> {
    /// Keep the model's copy of the goal in step with `App`'s. `whole`
    /// replaces it: between turns, and for a change the user made, which
    /// outranks a call the loop has not heard of yet. Otherwise, while a
    /// turn may be calling the goal tools on its own thread, only what the
    /// loop alone keeps — the usage, the budget's limit — is handed over
    /// ([`GoalRegistry::sync_usage`]), so a sync never undoes a call whose
    /// event is still on its way. Nothing when the goal hasn't moved.
    ///
    /// [`GoalRegistry::sync_usage`]: alter_zero::goal::GoalRegistry::sync_usage
    pub(crate) fn sync_goal(&mut self, whole: bool) {
        let revision = self.app.goal_revision();
        if !whole && revision == self.goal_synced {
            return;
        }
        self.goal_synced = revision;
        if whole || !self.app.turn_active() {
            self.goal_registry.replace(self.app.goal().cloned());
        } else {
            self.goal_registry.sync_usage(self.app.goal());
        }
    }

    /// Hand the goal as it stands to the rollout, whose next sync writes it
    /// when it differs from the file's newest `goal` line — at a change the
    /// user or the model made and at every turn's end, never per round, so
    /// a turn's usage costs the file one line.
    pub(crate) fn record_goal(&mut self) {
        self.recorder.set_goal(self.app.goal());
    }

    /// Every turn's end, from `dispatch_after_turn`, before anything starts
    /// next: commit the notice an interrupt that paused the goal left (the
    /// `Goal paused` cell, codex's TUI), then record the settled goal and
    /// replace the model's copy with it — the turn's thread is done, so no
    /// call can race it.
    pub(crate) fn settle_goal(&mut self) {
        if let Some(notice) = self.app.take_goal_notice() {
            self.commit_system_notice(&notice);
        }
        self.record_goal();
        self.sync_goal(true);
    }

    /// Start the goal's next turn when it wants one — an active goal, with
    /// nothing running, in a conversation this process owns. Returns
    /// whether one started.
    pub(crate) fn continue_goal(&mut self) -> bool {
        if self.inflight.is_some() || !self.app.goal_wants_continuation() {
            return false;
        }
        self.start_goal_turn();
        true
    }

    /// A goal's continuation turn: like [`Session::start_background_turn`],
    /// no user message. Its cause is the continuation prompt, recorded as a
    /// cell-less note the derived context replays to the model as it is —
    /// so a resumed conversation reads it again — and which marks the turn
    /// as the app's own for the empty-turn guard.
    fn start_goal_turn(&mut self) {
        self.app.record_goal_continuation();
        // A loop-initiated turn: the UserPromptSubmit hook must not fire for
        // it (docs/extensions/hooks.md).
        self.models.mark_synthetic_turn();
        self.app.begin_stream();
        // The note just recorded, for the gauge and for a backend that reads
        // the bare prompt (the offline demo, the empty-context fallback).
        let prompt = self
            .app
            .goal()
            .map(alter_zero::goal::continuation_prompt)
            .unwrap_or_default();
        self.app.count_user_input(&prompt);
        self.render.reset();
        self.clocks.start_turn();
        // A real model turn re-walks like any other (docs/extensions/skills.md).
        self.rescan_skills();
        self.rescan_agents();
        let context = context::context_messages_full(
            self.app.user_instructions.as_deref(),
            self.app.listings.as_deref(),
            &self.app.history,
        );
        self.spawn_reply(prompt, Vec::new(), context);
    }
}
