//! The conversation recap at the boundary (`docs/slash-commands/recap.md`):
//! sending its request on a thread beside the composer, taking the answer
//! when it lands (`Wake::Recap`), committing the cell, and keeping the wait
//! for one nobody asked for. Who may have one and whose answer lands are
//! `App`'s, and when one is due is the pure [`AwayTimer`]'s; this only moves
//! them.
//!
//! [`AwayTimer`]: alter_zero::recap::AwayTimer

use std::thread::JoinHandle;
use std::time::Instant;

use ratatui::text::Line;
use tokio::sync::mpsc::UnboundedReceiver;

use alter_zero::app::{RECAP_OVERTAKEN_NOTICE, RecapOutcome, ToastKind};
use alter_zero::recap::{NoRecap, Recap, RecapAnswer, RecapRequest, RecapTrigger};
use alter_zero::stream::CancelToken;
use alter_zero::ui;

use super::Session;

/// Why there is no recap from a backend that cannot write one.
const NO_WRITER: &str = "this model can't write one";

/// A recap being written: what stops it, its thread, and the channel its one
/// answer comes back on. The channel is the job's own: a recap let go of has
/// nowhere left to answer, and a session with none being written — nearly
/// every session, nearly always — holds nothing for one.
pub(crate) struct RecapJob {
    cancel: CancelToken,
    handle: JoinHandle<()>,
    pub(super) answer: UnboundedReceiver<RecapAnswer>,
}

impl Session<'_> {
    /// Ask the backend for a recap, in the place of any still being written:
    /// a user back before the one nobody asked for has landed can ask for
    /// their own at once.
    pub(crate) fn start_recap(&mut self, request: RecapRequest) {
        self.stop_recap_job();
        let round = request.round();
        let cancel = CancelToken::new();
        let (tx, answer) = tokio::sync::mpsc::unbounded_channel();
        let spawned = self
            .models
            .backend()
            .spawn_recap(request, tx, cancel.clone());
        if let Some(handle) = spawned {
            self.recap_job = Some(RecapJob {
                cancel,
                handle,
                answer,
            });
        } else {
            self.on_recap(RecapAnswer {
                round,
                recap: Err(NoRecap {
                    reason: NO_WRITER.to_string(),
                    try_again: false,
                }),
                usage: None,
            });
        }
    }

    /// Let go of the recap being written, if any, parking its thread in
    /// `reaping` like an abandoned turn's — never joined on the loop.
    pub(crate) fn stop_recap_job(&mut self) {
        if let Some(job) = self.recap_job.take() {
            job.cancel.cancel();
            self.reaping.push(job.handle);
        }
    }

    /// A recap's request answered: commit what `App` takes, and tell a
    /// failure to whoever asked. One nobody asked for fails in silence, and
    /// is tried once more after a while.
    pub(crate) fn on_recap(&mut self, answer: RecapAnswer) {
        self.stop_recap_job();
        // Billed whatever becomes of it: the launch's ledger has it.
        if let Some(usage) = &answer.usage {
            self.app.record_side_usage(usage);
        }
        match self.app.apply_recap(answer) {
            RecapOutcome::Stale => {}
            RecapOutcome::Landed(trigger, recap) => {
                self.commit_recap(&recap);
                if trigger == RecapTrigger::Away {
                    // Before the loop bottom records it as a use of the
                    // conversation, which this is not.
                    self.recorder
                        .sync_unasked(&self.app.history, self.app.history_generation());
                }
                self.frame.schedule_frame();
            }
            RecapOutcome::Failed(RecapTrigger::Command, none) => {
                self.toast(format!("Recap failed: {}", none.reason), ToastKind::Error);
                self.frame.schedule_frame();
            }
            RecapOutcome::Failed(RecapTrigger::Away, none) => {
                self.recap_timer.failed(Instant::now(), none.try_again);
            }
        }
    }

    /// Commit a recap's cell. The strip's row for it is already gone, so the
    /// region is reseated without it first (AGENTS.md invariant 3) and the
    /// cell lands where the row was.
    fn commit_recap(&mut self, recap: &Recap) {
        if !self.commits_allowed() {
            return;
        }
        let height = self.live_region_height();
        self.term.set_view_height(height);
        let width = self.term.screen().width;
        self.term.insert_before(ui::recap_lines(recap, width));
        self.term.insert_before(vec![Line::default()]);
    }

    /// The loop bottom's half: stop a recap that may no longer land, say so
    /// where its user would wonder, and tell the timer whether one nobody
    /// asked for is wanted now — which it does not ask at a terminal that has
    /// the focus.
    pub(crate) fn sync_recap(&mut self) {
        if self.recap_job.is_some() && !self.app.recap_stands() {
            self.stop_recap_job();
        }
        if self.app.take_overtaken_recap() {
            self.toast(RECAP_OVERTAKEN_NOTICE, ToastKind::Info);
            self.frame.schedule_frame();
        }
        self.recap_timer
            .sync(|| self.app.recap_wait(), Instant::now());
    }

    /// The wait is over: ask for the recap, unless it is no longer wanted or
    /// the user has asked for one themselves.
    pub(crate) fn on_recap_due(&mut self) {
        self.recap_timer.fire();
        if let Some(request) = self.app.away_recap_request() {
            self.start_recap(request);
        }
    }
}
