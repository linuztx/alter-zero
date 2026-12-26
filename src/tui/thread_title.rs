//! The thread title at the boundary (`docs/screen/thread-title.md`): asking
//! the backend for the main conversation's title after a user message, on a
//! thread beside the turn; cancelling the request a newer one replaces;
//! applying the answer when it lands on its own channel (`Wake::Title`); and
//! handing the title to the rollout with every sync. The rounds, the epochs
//! and what applies are `App`'s; this only moves them.

use alter_zero::stream::CancelToken;
use alter_zero::thread_title::TitleAnswer;

use super::Session;

impl Session<'_> {
    /// Ask for the conversation's title after a user message has been
    /// recorded — a turn's own, or one a running turn took. The request it
    /// replaces is cancelled and its thread parked in `reaping`, never joined
    /// on the loop. Nothing is asked in a headless run (no screen to show it
    /// on), with the **Thread title** row off, or with nothing to name.
    pub(crate) fn request_thread_title(&mut self) {
        if self.headless {
            return;
        }
        let Some(request) = self.app.thread_title_request() else {
            return;
        };
        self.stop_title_job();
        let cancel = CancelToken::new();
        if let Some(handle) =
            self.models
                .backend()
                .spawn_thread_title(request, self.title_tx.clone(), cancel.clone())
        {
            self.title_job = Some((cancel, handle));
        }
    }

    /// A submission was taken back. The title asked after it goes too; one
    /// asked after an earlier message is still wanted, since what was taken
    /// back may have asked for none.
    pub(crate) fn withdraw_title_job(&mut self) {
        if !self.app.thread_title_request_stands() {
            self.stop_title_job();
        }
    }

    /// Cancel the title request in flight, if any — the conversation it was
    /// asked for is gone, or its message was taken back — parking its thread
    /// in `reaping` like an abandoned turn's.
    pub(crate) fn stop_title_job(&mut self) {
        if let Some((cancel, handle)) = self.title_job.take() {
            cancel.cancel();
            self.reaping.push(handle);
        }
    }

    /// A title request answered: `App` applies it if it is still the newest
    /// for this conversation, and the rule is redrawn when the title changed.
    /// The rollout takes it at the loop bottom's [`sync_rollout`](Self::sync_rollout).
    pub(crate) fn on_thread_title(&mut self, answer: TitleAnswer) {
        if self.app.apply_thread_title(answer) {
            self.frame.schedule_frame();
        }
    }

    /// Mirror the conversation to its rollout (`docs/sessions/resume.md`).
    /// Read the title, the goal (`docs/slash-commands/goal.md`) and the
    /// finished background shells (`docs/tools/background.md`) off `App` at
    /// every sync so a rewrite takes the latest state, including a title
    /// taken back with its message. Just a comparison when unchanged.
    pub(crate) fn sync_rollout(&mut self) {
        // Do not publish an objective while an opening hook can still
        // reject it. The recorder already created the file for the hook.
        if self
            .goal_clearance
            .as_ref()
            .is_some_and(|gate| !gate.is_cleared())
        {
            return;
        }
        self.recorder.set_title(self.app.recorded_thread_title());
        self.recorder.set_goal(self.app.goal());
        self.recorder.set_shells(self.app.finished_shells());
        self.recorder
            .sync(&self.app.history, self.app.history_generation());
    }
}
