//! The prompt suggestion on [`App`]: when one is asked for, the round and the
//! history epoch that keep its answer with the conversation it follows, and
//! when the empty input box shows it. The request itself — what it carries,
//! how an answer is read — is the pure [`crate::prompt_suggestion`]; the
//! thread that asks is the boundary's. See `docs/input/prompt-suggestion.md`.

use super::*;
use crate::prompt_suggestion::{SuggestionAnswer, SuggestionRequest};

/// What [`App`] keeps of the prompt suggestion: the one that follows the
/// newest finished turn, wherever that stands.
#[derive(Debug, Default)]
pub(super) struct PromptSuggestionState {
    newest: Option<Suggestion>,
    /// The one a turn's first message moved past, for an undo that takes that
    /// message back.
    before: Option<Suggestion>,
    /// Rounds handed out so far; the next request's is one more.
    rounds: u64,
}

/// One turn's suggestion.
#[derive(Debug, Clone)]
struct Suggestion {
    /// The history epoch its turn ended in: a `/clear`, a `/resume` or a
    /// rewind moves it on, and there is nothing left for it to follow.
    epoch: u64,
    stage: Stage,
}

#[derive(Debug, Clone)]
enum Stage {
    /// Its turn is over, and it is to be asked for once nothing runs.
    Due,
    /// Asked for in this round, and being written.
    Asked(u64),
    /// Here, for whenever the box is empty: laid out as the draft it would be
    /// ([`App::composer`]), the caret where typing starts.
    Ready(TextArea),
}

impl App {
    /// A turn of the model's has finished: what comes next is the user's to
    /// say, and one suggestion of it is due.
    pub(super) fn expect_prompt_suggestion(&mut self) {
        self.prompt_suggestion.before = None;
        self.prompt_suggestion.newest = Some(Suggestion {
            epoch: self.history_epoch,
            stage: Stage::Due,
        });
    }

    /// A turn is starting: the conversation moves past the suggestion, which
    /// is kept aside only for an undo of that turn's message.
    pub(super) fn overtake_prompt_suggestion(&mut self) {
        self.prompt_suggestion.before = self.prompt_suggestion.newest.take();
    }

    /// The user ran a command of their own, which may well be what was
    /// suggested: there is none any more.
    pub(super) fn drop_prompt_suggestion(&mut self) {
        self.prompt_suggestion.before = None;
        self.prompt_suggestion.newest = None;
    }

    /// The message that moved past the suggestion was taken back, leaving the
    /// conversation as it was: so is its suggestion. One that was still being
    /// written has been let go of since, and is due again.
    pub(super) fn restore_prompt_suggestion(&mut self) {
        let mut before = self.prompt_suggestion.before.take();
        if let Some(Suggestion { stage, .. }) = &mut before
            && matches!(stage, Stage::Asked(_))
        {
            *stage = Stage::Due;
        }
        self.prompt_suggestion.newest = before;
    }

    /// The suggestion for the conversation as it stands, while the **Prompt
    /// suggestions** row is on.
    fn current_suggestion(&self) -> Option<&Stage> {
        self.prompt_suggestion
            .newest
            .as_ref()
            .filter(|newest| self.settings.prompt_suggestions && newest.epoch == self.history_epoch)
            .map(|newest| &newest.stage)
    }

    /// The request for the suggestion that is due, under a new round — the
    /// only one whose answer will land. `None` with none due, and while
    /// something runs that would have the conversation move on by itself. A
    /// box in use puts it off: whoever typed while the agent worked knows what
    /// comes next, and sending that is the end of the matter.
    pub fn prompt_suggestion_request(&mut self) -> Option<SuggestionRequest> {
        if !matches!(self.current_suggestion(), Some(Stage::Due))
            || !self.at_rest()
            || !self.composer_is_free()
        {
            return None;
        }
        let round = self.prompt_suggestion.rounds + 1;
        let request = SuggestionRequest::new(round, &self.history, self.goal())?
            .titled(self.recorded_thread_title());
        self.prompt_suggestion.rounds = round;
        if let Some(newest) = &mut self.prompt_suggestion.newest {
            newest.stage = Stage::Asked(round);
        }
        Some(request)
    }

    /// Whether the suggestion being written may still land. The boundary
    /// stops the request once it may not.
    #[must_use]
    pub fn prompt_suggestion_stands(&self) -> bool {
        matches!(self.current_suggestion(), Some(Stage::Asked(_)))
    }

    /// Take a request's answer, reporting whether the box shows something new.
    /// Only the newest round's lands. One with nothing to suggest leaves the
    /// box as it is, and its turn is not asked about again; one that lands on
    /// a draft waits for the box to be empty.
    pub fn apply_prompt_suggestion(&mut self, answer: SuggestionAnswer) -> bool {
        if !matches!(self.current_suggestion(), Some(Stage::Asked(round)) if *round == answer.round)
        {
            return false;
        }
        self.prompt_suggestion.newest = answer.suggestion.map(|text| {
            let mut shown = TextArea::new();
            shown.set_text_with_cursor(&text, 0);
            Suggestion {
                epoch: self.history_epoch,
                stage: Stage::Ready(shown),
            }
        });
        self.prompt_suggestion().is_some()
    }

    /// The suggestion the input box shows now, dim: while it is empty and the
    /// main conversation's own to type in — not an agent's session, a `!`
    /// command, a history search or the goal editor. Read off the box at
    /// every look, so typing hides it and deleting the draft shows it again.
    #[must_use]
    pub fn prompt_suggestion(&self) -> Option<&str> {
        self.shown_suggestion().map(TextArea::text)
    }

    /// The text the input box shows, for whatever sizes it, wraps it or seats
    /// its caret: the draft, or the suggestion in its place, which takes the
    /// rows it would as a draft with the caret on its first character. What
    /// the user typed is [`input`](Self::input) alone.
    #[must_use]
    pub fn composer(&self) -> &TextArea {
        self.shown_suggestion().unwrap_or(&self.input)
    }

    fn shown_suggestion(&self) -> Option<&TextArea> {
        match self.current_suggestion() {
            Some(Stage::Ready(text)) if self.composer_is_free() && !self.turn_active() => {
                Some(text)
            }
            _ => None,
        }
    }

    /// Whether the input box stands empty for the user's next message to the
    /// main conversation.
    fn composer_is_free(&self) -> bool {
        self.input.is_empty()
            && !self.shell_mode
            && self.agent_view.is_none()
            && self.history_search.is_none()
            && self.goal_page.is_none()
    }

    /// Tab on the suggestion shown: it is the draft now, the cursor at its
    /// end, set as a recalled one is — so a path in it opens no picker.
    pub(super) fn accept_prompt_suggestion(&mut self) -> Action {
        if let Some(text) = self.prompt_suggestion().map(str::to_string) {
            self.recall_input(&text);
        }
        Action::None
    }
}
