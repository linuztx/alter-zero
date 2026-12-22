//! The recap on [`App`]: what `/recap` answers when it can't write one, the
//! one being written, and whether one may be written while the user is away.
//! What a request carries and how its answer is read is the pure
//! [`crate::recap`]; the thread that asks is the boundary's, as the thread
//! title's is ([`thread_title`](super::thread_title)). See
//! `docs/slash-commands/recap.md`.

use super::*;
use crate::recap::{RecapCause, RecapRequest, worth_recapping};

/// The toast for `/recap` while a turn is active: the turn is what there is
/// to look at, and it is about to change the recap.
pub const RECAP_BUSY_NOTICE: &str = "/recap is disabled while a task is in progress";

/// The toast for `/recap` in a conversation nothing was asked in yet.
pub const RECAP_EMPTY_NOTICE: &str = "Nothing to recap";

/// The toast for `/recap` while one the user asked for is being written.
pub const RECAP_RUNNING_NOTICE: &str = "A recap is already being written";

/// The toast for `/recap` typed into an agent's session: the recap is the
/// main conversation's, and so is the row that says it is being written.
pub const RECAP_AGENT_VIEW_NOTICE: &str = "/recap works in the main conversation";

/// The recap being written, as [`App`] keeps it: whether the screen shows it
/// and what ends it. Its request, its thread and its answer are the
/// boundary's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct WritingRecap {
    cause: RecapCause,
    /// The history epoch it was asked in: a conversation replaced or rewound
    /// since is not the one it is about.
    epoch: u64,
}

/// The toast for a recap the user asked for that failed: the reason — the
/// provider's own words, when it gave some — on the one row a toast has.
#[must_use]
pub fn recap_failed_notice(reason: &str) -> String {
    format!("Recap failed: {}", crate::thread_title::one_line(reason))
}

impl App {
    /// `/recap`: ask for one, or say why there can be none. One being
    /// written unasked is no reason: the user is back, and the loop puts
    /// theirs in its place.
    pub(super) fn ask_recap(&self) -> Action {
        let refused = if self.agent_view.is_some() {
            RECAP_AGENT_VIEW_NOTICE
        } else if self.turn_active() {
            RECAP_BUSY_NOTICE
        } else if self.recap_on_screen() {
            RECAP_RUNNING_NOTICE
        } else if self.recap_request(RecapCause::Asked).is_none() {
            RECAP_EMPTY_NOTICE
        } else {
            return Action::Recap;
        };
        Action::Toast(refused.to_string())
    }

    /// The request for a recap of the conversation as it stands: its newest
    /// exchanges, under the title its rollout keeps and the goal it has.
    /// `None` when the user has asked nothing in it.
    #[must_use]
    pub fn recap_request(&self, cause: RecapCause) -> Option<RecapRequest> {
        RecapRequest::new(
            cause,
            &self.history,
            self.recorded_thread_title(),
            self.goal(),
        )
    }

    /// The request for a recap nobody asked for, when the conversation wants
    /// one: at rest and this process's own
    /// ([`can_compact_idle`](App::can_compact_idle)), with no subagent still
    /// working for it or about to report, none being written already, and
    /// enough in it to come back to ([`worth_recapping`]).
    #[must_use]
    pub fn away_recap_request(&self) -> Option<RecapRequest> {
        let wanted = self.recap.is_none()
            && self.can_compact_idle()
            && !self.has_pending_agent_notices()
            && !self.agents().iter().any(crate::herdr::agent_busy)
            && worth_recapping(&self.history);
        wanted
            .then(|| self.recap_request(RecapCause::Away))
            .flatten()
    }

    /// A recap is being written for `cause`, of the conversation as it is
    /// now.
    pub const fn begin_recap(&mut self, cause: RecapCause) {
        self.recap = Some(WritingRecap {
            cause,
            epoch: self.history_epoch,
        });
    }

    /// No recap is being written any more: it arrived, failed, or was
    /// stopped.
    pub const fn end_recap(&mut self) {
        self.recap = None;
    }

    /// Whether the recap being written is still about where the conversation
    /// stands. A turn, whoever started it, or a `/clear`, a `/resume` or a
    /// rewind leaves it describing something else, and the loop stops it.
    #[must_use]
    pub fn recap_stands(&self) -> bool {
        self.recap
            .is_some_and(|recap| recap.epoch == self.history_epoch)
            && !self.turn_active()
    }

    /// Whether the strip says a recap is being written, and Esc cancels it:
    /// one the user asked for, in the conversation it is of. One written
    /// while they are away shows nothing until it is there to read.
    #[must_use]
    pub fn recap_on_screen(&self) -> bool {
        self.agent_view.is_none()
            && self.recap_stands()
            && self
                .recap
                .is_some_and(|recap| recap.cause == RecapCause::Asked)
    }
}
