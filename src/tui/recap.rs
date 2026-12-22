//! The recap at the boundary (`docs/slash-commands/recap.md`): asking the
//! backend for one on a thread of its own, when the user does or when they
//! have been away for the **Auto recap** row's wait; stopping it when the
//! conversation moves on; and committing the cell its answer makes. The
//! sibling is the thread title's request (`thread_title`).
//!
//! What may be recapped, what the strip shows and what Esc does are
//! [`App`]'s, and whether the user is away is [`AwayClock`]'s, both
//! unit-tested; only `Instant::now()`, the thread and the terminal are here.
//! Nothing runs between recaps but that clock, a few words on the
//! [`Session`]: the loop's timer is armed only while a wait is running
//! ([`Session::recap_wait`]), and the answer's channel is made with the
//! request.
//!
//! [`App`]: alter_zero::app::App

use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use tokio::sync::oneshot;

use alter_zero::app::{ToastKind, recap_failed_notice};
use alter_zero::recap::{AwayClock, Recap, RecapAnswer, RecapCause, RecapRequest};
use alter_zero::stream::CancelToken;

use super::Session;

/// Why a recap failed when nothing said so: its thread died, or its backend
/// writes none.
const UNANSWERED: &str = "the request ended without an answer";

/// A recap being written: the thread asking for it and where its answer
/// arrives. Letting go of the channel is what makes a stopped one's late
/// answer land nowhere.
pub(crate) struct RecapJob {
    cause: RecapCause,
    cancel: CancelToken,
    handle: Option<JoinHandle<()>>,
    answer: oneshot::Receiver<RecapAnswer>,
}

impl RecapJob {
    /// What the model said, once it has.
    pub(crate) async fn answered(&mut self) -> RecapAnswer {
        (&mut self.answer)
            .await
            .unwrap_or_else(|_| RecapAnswer::failed(UNANSWERED))
    }
}

impl Session<'_> {
    /// `/recap`: ask for one now. One being written because the user was away
    /// gives way to it.
    pub(crate) fn request_recap(&mut self) {
        if let Some(request) = self.app.recap_request(RecapCause::Asked) {
            self.start_recap(request);
        }
    }

    /// The user has been away for the whole wait: ask for a recap to come
    /// back to, if the conversation wants one. Either way the wait is
    /// answered, so an absence gets one try.
    pub(crate) fn on_recap_due(&mut self) {
        self.away.spend();
        if let Some(request) = self.app.away_recap_request() {
            self.start_recap(request);
        }
    }

    fn start_recap(&mut self, request: RecapRequest) {
        self.stop_recap();
        let cause = request.cause();
        let cancel = CancelToken::new();
        let (tx, answer) = oneshot::channel();
        let handle = self
            .models
            .backend()
            .spawn_recap(request, tx, cancel.clone());
        self.recap_job = Some(RecapJob {
            cause,
            cancel,
            handle,
            answer,
        });
        self.app.begin_recap(cause);
        self.frame.schedule_frame();
    }

    /// The recap being written answered: what it was billed joins the
    /// session's account, and its cell the conversation. A failure is a toast
    /// for the user who asked, and nothing for one who is not there.
    pub(crate) fn on_recap(&mut self, answer: RecapAnswer) {
        let Some(job) = self.recap_job.take() else {
            return;
        };
        self.reaping.extend(job.handle);
        self.app.end_recap();
        if let Some(usage) = &answer.usage {
            self.app.record_side_usage(usage);
        }
        match answer.recap {
            Ok(recap) => self.commit_recap(&recap, job.cause),
            Err(reason) if job.cause == RecapCause::Asked => {
                self.toast(recap_failed_notice(&reason), ToastKind::Error);
            }
            Err(_) => {}
        }
        self.frame.schedule_frame();
    }

    /// Commit a recap's cell. The strip has given up the row that said it
    /// was being written, so the viewport is reseated first (invariant 3).
    /// Under an agent's session or a flowing page the cell waits in history,
    /// and the rebuild that closes either one paints it (invariant 4). One
    /// nobody asked for is saved here rather than at the loop bottom, so
    /// that the conversation is no newer for it.
    fn commit_recap(&mut self, recap: &Recap, cause: RecapCause) {
        if self.commits_allowed() {
            let height = self.live_region_height();
            self.term.set_view_height(height);
        }
        self.commit_local_notice(&recap.notice());
        if cause == RecapCause::Away {
            self.recorder
                .sync_unasked(&self.app.history, self.app.history_generation());
        }
    }

    /// Stop the recap being written, if one is, parking its thread in
    /// `reaping` like an abandoned turn's. Nothing is said: whoever stopped
    /// it knows.
    pub(crate) fn stop_recap(&mut self) {
        if let Some(job) = self.recap_job.take() {
            job.cancel.cancel();
            self.reaping.extend(job.handle);
            self.app.end_recap();
            self.frame.schedule_frame();
        }
    }

    /// The loop bottom's half: a recap the conversation has moved on from is
    /// stopped — by a turn, whoever started it, a `/clear`, a `/resume`, a
    /// rewind — and the clock learns whether a turn is running, since the end
    /// of one is where a wait begins.
    pub(crate) fn sync_recap(&mut self) {
        if self.recap_job.is_some() && !self.app.recap_stands() {
            self.stop_recap();
        }
        self.away.turn(self.app.turn_active(), Instant::now());
    }

    /// How long until the user has been away long enough for a recap — what
    /// the loop's one timer sleeps. `None`, and no timer, with the **Auto
    /// recap** row at `never`, while a recap is being written, and whenever
    /// no wait is running ([`AwayClock::left`]).
    pub(crate) fn recap_wait(&self) -> Option<Duration> {
        let wait = self.app.settings().auto_recap()?;
        if self.recap_job.is_some() {
            return None;
        }
        self.away.left(wait, Instant::now())
    }

    /// A key press or a paste: the user is here. The wait starts over, and a
    /// recap being written for their return is stopped, since they are back.
    pub(crate) fn end_absence(&mut self) {
        self.away.touch(Instant::now());
        if self
            .recap_job
            .as_ref()
            .is_some_and(|job| job.cause == RecapCause::Away)
        {
            self.stop_recap();
        }
    }

    /// The terminal gained or lost the keyboard focus.
    pub(crate) fn on_focus(&mut self, gained: bool) {
        self.away.focus(gained, Instant::now());
    }
}

/// The clock a session starts with: its wait begins at launch.
pub(crate) fn away_clock() -> AwayClock {
    AwayClock::new(Instant::now())
}
