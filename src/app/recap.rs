//! Conversation recaps (docs/slash-commands/recap.md). Like the thread
//! title, a request belongs to one history epoch. The boundary owns the
//! clock and drops each revoked request's one-shot receiver.

use std::time::Instant;

use super::{App, Duration, HistoryItem, INTERRUPT_NOTICE, Role, commands};
use crate::recap::{RECAP_LABEL, recap_history};
use crate::stream::{RecapError, RecapResult};

const AWAY_DELAY: Duration = Duration::from_secs(30 * 60);
const RETRY_DELAY: Duration = Duration::from_secs(30);
const MIN_COMPLETED: usize = 3;
const MIN_SINCE_RECAP: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Request {
    Manual,
    Automatic,
    Retry,
}

/// One uninterrupted stretch of idle time away from the terminal. Once
/// checked, leave even an ineligible conversation asleep until it changes.
#[derive(Debug, Default)]
enum Schedule {
    #[default]
    Inactive,
    Waiting(Instant),
    Retry(Instant),
    Checked,
}

#[derive(Debug, Default)]
pub(super) struct RecapState {
    epoch: u64,
    away: bool,
    schedule: Schedule,
    pending: Option<Request>,
}

/// Count completed turns from the same receipts that survive a resume.
/// Failed turns have no receipt. A kept interrupt has a receipt below its
/// notice, sometimes with held completions or goal updates between them.
fn enough_progress(history: &[HistoryItem]) -> bool {
    let mut completed = 0;
    let mut items = history
        .iter()
        .rev()
        .filter(|item| {
            !matches!(
                item,
                HistoryItem::Background(_) | HistoryItem::AgentNotice(_) | HistoryItem::HookNote(_)
            )
        })
        .peekable();
    while let Some(item) = items.next() {
        match item {
            HistoryItem::Message(m)
                if m.role == Role::Local
                    && m.text.lines().next() == Some(RECAP_LABEL)
                    && completed < MIN_SINCE_RECAP =>
            {
                return false;
            }
            HistoryItem::Summary(summary) => {
                if summary.estimated > 0
                    || matches!(items.peek(),
                        Some(HistoryItem::Message(m)) if m.role == Role::Error && m.text == INTERRUPT_NOTICE
                    )
                {
                    continue;
                }
                completed += 1;
                if completed == MIN_COMPLETED {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

impl App {
    /// Only a manual request gets a progress row.
    #[must_use]
    pub fn recap_pending(&self) -> bool {
        self.recap.pending == Some(Request::Manual)
    }

    /// Automatic and manual requests share one worker slot.
    #[must_use]
    pub fn recap_in_flight(&self) -> bool {
        self.recap.pending.is_some()
    }

    /// Record focus without moving an existing deadline on repeated loss.
    pub fn set_recap_focus(&mut self, focused: bool, now: Instant) {
        self.recap.away = !focused;
        self.sync_recaps(|| now);
    }

    /// A key or paste can arrive without a focus-gained event. Return true
    /// when the boundary must drop an automatic worker before dispatch.
    #[must_use]
    pub fn recap_user_input(&mut self) -> bool {
        if !self.recap.away {
            return false;
        }
        self.recap.away = false;
        self.cancel_automatic_recap()
    }

    fn cancel_automatic_recap(&mut self) -> bool {
        self.recap.schedule = Schedule::Inactive;
        if self.recap_in_flight() && !self.recap_pending() {
            self.clear_recap_request();
            return true;
        }
        false
    }

    fn clear_recap_request(&mut self) {
        self.recap.pending = None;
        if self
            .toast()
            .is_some_and(|t| t.text == commands::RECAP_IN_PROGRESS_NOTICE)
        {
            self.clear_toast();
        }
    }

    /// Forget a request and its wait on a turn start or conversation switch,
    /// including a fork that carries the same history into a new session.
    pub fn reset_recaps(&mut self) {
        self.clear_recap_request();
        self.recap.epoch = self.history_epoch;
        self.recap.schedule = Schedule::Inactive;
    }

    fn recap_allowed(&self) -> bool {
        !self.turn_active() && self.queued.is_empty() && self.open_elsewhere.is_none()
    }

    /// Reconcile the worker at the end of each loop iteration, before the
    /// next answer can land. Read the clock and walk history only when a
    /// new stretch of idle time away begins.
    pub fn sync_recaps(&mut self, now: impl FnOnce() -> Instant) {
        if !self.recap.away
            && !self.recap_in_flight()
            && matches!(self.recap.schedule, Schedule::Inactive)
        {
            return;
        }
        if !self.recap_allowed() {
            self.reset_recaps();
            return;
        }
        if self.recap.epoch != self.history_epoch {
            self.reset_recaps();
        }
        if !self.recap.away || !self.settings.auto_recap {
            self.cancel_automatic_recap();
        } else if matches!(self.recap.schedule, Schedule::Inactive) {
            self.recap.schedule = if enough_progress(&self.history) {
                Schedule::Waiting(now() + AWAY_DELAY)
            } else {
                Schedule::Checked
            };
        }
    }

    /// Park the main conversation's deadline while a child is open. Keep
    /// the instant so it can fire on return, even if already overdue.
    /// A pending worker has its own timeout.
    #[must_use]
    pub fn recap_deadline(&self) -> Option<Instant> {
        if self.agent_view.is_some() || self.recap_in_flight() {
            return None;
        }
        match self.recap.schedule {
            Schedule::Waiting(due) | Schedule::Retry(due) => Some(due),
            _ => None,
        }
    }

    /// Claim the worker for a manual request and return its bounded input.
    pub fn begin_recap(&mut self) -> Option<String> {
        self.start_recap(Request::Manual)
    }

    /// Consume a due deadline once, even if there is no eligible text.
    pub fn begin_auto_recap(&mut self, now: Instant) -> Option<String> {
        self.sync_recaps(|| now);
        if now < self.recap_deadline()? {
            return None;
        }
        let request = if matches!(self.recap.schedule, Schedule::Retry(_)) {
            Request::Retry
        } else {
            Request::Automatic
        };
        self.recap.schedule = Schedule::Checked;
        self.start_recap(request)
    }

    fn start_recap(&mut self, request: Request) -> Option<String> {
        if !self.recap_allowed() || self.recap_in_flight() || self.agent_view.is_some() {
            return None;
        }
        let history = recap_history(&self.history)?;
        self.recap.epoch = self.history_epoch;
        self.recap.pending = Some(request);
        Some(history)
    }

    /// A local notice, a manual failure toast, or no visible change. Only
    /// a transient failure on the first automatic attempt gets a retry.
    pub fn finish_recap(
        &mut self,
        answer: RecapResult,
        now: Instant,
    ) -> Option<Result<String, RecapError>> {
        self.sync_recaps(|| now);
        let request = self.recap.pending?;
        self.clear_recap_request();
        match answer {
            Ok(answer) => {
                if self.recap.away {
                    self.recap.schedule = Schedule::Checked;
                }
                Some(Ok(answer.notice()))
            }
            Err(error) if request == Request::Manual => Some(Err(error)),
            Err(error) => {
                if request == Request::Automatic && error.retry_automatic() {
                    self.recap.schedule = Schedule::Retry(now + RETRY_DELAY);
                }
                None
            }
        }
    }
}
