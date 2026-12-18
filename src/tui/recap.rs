//! Conversation recaps (docs/slash-commands/recap.md). Like a thread title,
//! a recap arrives independently of the turn stream. Each request has its
//! own receiver, so a cancelled worker cannot deliver to a newer request.

use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use alter_zero::app::ToastKind;
use alter_zero::recap::Recap;
use alter_zero::stream::CancelToken;
use tokio::sync::oneshot;
use tokio::time::{sleep_until, timeout_at};

use super::Session;

const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

pub(super) struct RecapJob {
    answer: oneshot::Receiver<Recap>,
    expires: Instant,
    cancel: CancelToken,
    handle: JoinHandle<()>,
}

pub(super) enum RecapEvent {
    Due,
    Answer(Option<Recap>),
}

/// Wait for one absolute deadline or the worker. A key or frame can drop
/// this future without consuming the answer or extending either timeout.
pub(super) async fn next_event(job: Option<&mut RecapJob>, due: Option<Instant>) -> RecapEvent {
    if let Some(job) = job {
        let result = timeout_at(job.expires.into(), &mut job.answer).await;
        return RecapEvent::Answer(result.ok().and_then(Result::ok));
    }
    if let Some(due) = due {
        sleep_until(due.into()).await;
        return RecapEvent::Due;
    }
    std::future::pending().await
}

impl Session<'_> {
    pub(super) fn request_recap(&mut self, history: String) {
        let (tx, answer) = oneshot::channel();
        let cancel = CancelToken::new();
        let expires = Instant::now() + REQUEST_TIMEOUT;
        let handle = self
            .models
            .backend()
            .spawn_recap(history, tx, cancel.clone());
        if let Some(handle) = handle {
            self.recap_job = Some(RecapJob {
                answer,
                expires,
                cancel,
                handle,
            });
        } else {
            self.on_recap(RecapEvent::Answer(None));
        }
    }

    pub(super) fn stop_recap_job(&mut self) {
        if let Some(job) = self.recap_job.take() {
            job.cancel.cancel();
            self.reaping.push(job.handle);
        }
    }

    /// A new turn, a switch, refocus or an opt-out can revoke a request.
    /// Drop its receiver before polling the event loop again.
    pub(super) fn sync_recaps(&mut self) {
        self.app.sync_recaps(Instant::now);
        if self.recap_job.is_some() && !self.app.recap_in_flight() {
            self.stop_recap_job();
            self.frame.schedule_frame();
        }
    }

    pub(super) fn on_recap(&mut self, event: RecapEvent) {
        match event {
            RecapEvent::Due => {
                if let Some(history) = self.app.begin_auto_recap(Instant::now()) {
                    self.request_recap(history);
                }
            }
            RecapEvent::Answer(answer) => {
                self.stop_recap_job();
                match self.app.finish_recap(answer, Instant::now()) {
                    Some(Ok(text)) => {
                        // Remove the progress row before seating the final cell.
                        if self.commits_allowed() {
                            self.term.set_view_height(self.live_region_height());
                        }
                        self.commit_local_notice(&text);
                    }
                    Some(Err(message)) => self.toast(message, ToastKind::Error),
                    None => return,
                }
                self.frame.schedule_frame();
            }
        }
    }
}
