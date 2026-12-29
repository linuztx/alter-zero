//! The prompt suggestion at the boundary (`docs/input/prompt-suggestion.md`):
//! sending its request on a thread beside the composer once one is due,
//! stopping it once its answer may not land, and handing the answer over
//! (`Wake::Suggestion`). When one is due, whose answer lands and when the box
//! shows it are `App`'s; this only moves them, as `recap` does a recap.

use alter_zero::prompt_suggestion::SuggestionAnswer;

use super::Session;
use super::side_job::SideJob;

impl Session<'_> {
    /// The loop bottom's half: stop a request whose conversation moved on, and
    /// ask for the suggestion that is due. A headless run has no input box to
    /// show one in.
    pub(crate) fn sync_prompt_suggestion(&mut self) {
        if self.headless {
            return;
        }
        if self.suggestion_job.is_some() && !self.app.prompt_suggestion_stands() {
            self.stop_suggestion_job();
        }
        let Some(request) = self.app.prompt_suggestion_request() else {
            return;
        };
        self.stop_suggestion_job();
        let round = request.round();
        let backend = self.models.backend();
        self.suggestion_job =
            SideJob::start(|tx, cancel| backend.spawn_prompt_suggestion(request, tx, cancel));
        if self.suggestion_job.is_none() {
            // A backend that cannot say: the round is over.
            self.app.apply_prompt_suggestion(SuggestionAnswer {
                round,
                suggestion: None,
                usage: None,
            });
        }
    }

    /// Let go of the suggestion being written, if any.
    pub(crate) fn stop_suggestion_job(&mut self) {
        if let Some(job) = self.suggestion_job.take() {
            self.reaping.push(job.stop());
        }
    }

    /// A suggestion's request answered. A failure says nothing: nobody asked.
    pub(crate) fn on_prompt_suggestion(&mut self, answer: SuggestionAnswer) {
        self.stop_suggestion_job();
        // Billed whatever becomes of it: the launch's ledger has it.
        if let Some(usage) = &answer.usage {
            self.app.record_side_usage(usage);
        }
        if self.app.apply_prompt_suggestion(answer) {
            self.frame.schedule_frame();
        }
    }
}
