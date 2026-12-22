//! The main conversation's title on [`App`]: the request each user message
//! asks, the answer it applies, the round that keeps only the newest answer
//! and the history epoch that keeps a title with the conversation it named.
//! The request itself — what it carries, how an answer is read — is the pure
//! [`crate::thread_title`]; the thread that asks is the boundary's. See
//! `docs/screen/thread-title.md`.

use super::*;
use crate::thread_title::{TitleAnswer, TitleRequest, same_title};

/// What [`App`] keeps of the conversation's title — the answer, and which
/// request may still replace it.
#[derive(Debug, Default)]
pub(super) struct ThreadTitleState {
    /// The title, and the history epoch of the conversation it named: a
    /// `/clear`, a resume or a rewind moves the epoch on, and the title is
    /// read only in its own.
    named: Option<(u64, String)>,
    /// The newest request — the one whose answer may still apply.
    asked: Option<Asked>,
    /// Rounds handed out so far; the next request's is one more.
    rounds: u64,
}

/// The newest title request, as [`App`] remembers it.
#[derive(Debug)]
struct Asked {
    round: u64,
    /// The history epoch it was asked in.
    epoch: u64,
    /// How many user messages the conversation held when it was asked: it
    /// was asked after the last of them.
    said: usize,
    /// The title the conversation had then, which taking that message back
    /// puts back.
    before: Option<String>,
}

impl App {
    /// The conversation's title — what the composer's rule shows — when it
    /// has one and the **Thread title** row is on.
    #[must_use]
    pub fn thread_title(&self) -> Option<&str> {
        if !self.settings.thread_title {
            return None;
        }
        self.current_thread_title()
    }

    /// The conversation's title whatever the **Thread title** row says —
    /// what its rollout records, so a session that turned the row off still
    /// resumes under the name it had (`docs/screen/thread-title.md`).
    #[must_use]
    pub fn recorded_thread_title(&self) -> Option<&str> {
        self.current_thread_title()
    }

    /// Name the conversation just loaded — a resume's, a fork's, one shown
    /// read-only — as its rollout records it, cleaned as an answer is
    /// ([`clean_title`](crate::thread_title::clean_title)); `None` for a
    /// file that records none. Run after the load, whose new epoch it names.
    /// A request still out was asked about the conversation it replaced, and
    /// is forgotten.
    pub fn restore_thread_title(&mut self, title: Option<String>) {
        self.thread_title.asked = None;
        let epoch = self.history_epoch;
        self.thread_title.named = title
            .as_deref()
            .and_then(crate::thread_title::clean_title)
            .map(|title| (epoch, title));
    }

    /// The title of the conversation now showing, whatever the setting says.
    fn current_thread_title(&self) -> Option<&str> {
        match &self.thread_title.named {
            Some((epoch, title)) if *epoch == self.history_epoch => Some(title),
            _ => None,
        }
    }

    /// The request for the conversation's title after a user message: its
    /// newest messages and the title it has, under a new round — the only
    /// one whose answer will apply. `None` with the **Thread title** row off,
    /// or with nothing the user said to name.
    pub fn thread_title_request(&mut self) -> Option<TitleRequest> {
        if !self.settings.thread_title {
            return None;
        }
        let said: Vec<&str> = self
            .history
            .iter()
            .filter_map(|item| match item {
                HistoryItem::Message(m) if m.role.is_user() => Some(m.text.as_str()),
                _ => None,
            })
            .collect();
        let count = said.len();
        let before = self.current_thread_title().map(str::to_string);
        let round = self.thread_title.rounds + 1;
        let request = TitleRequest::new(round, before.as_deref(), said)?;
        self.thread_title.rounds = round;
        self.thread_title.asked = Some(Asked {
            round,
            epoch: self.history_epoch,
            said: count,
            before,
        });
        Some(request)
    }

    /// Apply a title request's answer, reporting whether the title shown
    /// changed. Only the newest request's answer applies, and only in the
    /// conversation it was asked about; an answer with no title keeps the
    /// title there is, and so does one that is the same title re-cased or
    /// re-spaced, so the chip never flickers.
    pub fn apply_thread_title(&mut self, answer: TitleAnswer) -> bool {
        let newest =
            self.thread_title.asked.as_ref().is_some_and(|asked| {
                asked.round == answer.round && asked.epoch == self.history_epoch
            });
        if !newest {
            return false;
        }
        let Some(title) = answer.title else {
            return false;
        };
        if self
            .current_thread_title()
            .is_some_and(|current| same_title(current, &title))
        {
            return false;
        }
        self.thread_title.named = Some((self.history_epoch, title));
        self.settings.thread_title
    }

    /// Is the message the last title request was asked after still in the
    /// conversation? One taken back (`App::withdraw_thread_title`) took its
    /// request with it.
    #[must_use]
    pub const fn thread_title_request_stands(&self) -> bool {
        self.thread_title.asked.is_some()
    }

    /// The conversation's trailing user messages were taken back — an
    /// interrupt's undo, a `UserPromptSubmit` refusal — leaving it as it was
    /// before them: a request asked after one of them is withdrawn, so its
    /// answer will not apply, and a title it already set gives way to the
    /// one the conversation had before. A request asked after a message that
    /// is still there is left alone.
    pub(super) fn withdraw_thread_title(&mut self) {
        let said = self
            .history
            .iter()
            .filter(|item| matches!(item, HistoryItem::Message(m) if m.role.is_user()))
            .count();
        let epoch = self.history_epoch;
        if let Some(asked) = self
            .thread_title
            .asked
            .take_if(|asked| asked.epoch == epoch && asked.said > said)
        {
            self.thread_title.named = asked.before.map(|title| (epoch, title));
        }
    }
}
