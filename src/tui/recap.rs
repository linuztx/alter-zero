//! The conversation recap at the boundary (`docs/sessions/recap.md`): asking
//! the backend for a recap on a thread of its own, cancelling it when the
//! conversation moves on, committing the answer as a local notice when it
//! lands on its own channel (`Wake::Recap`), the terminal's focus reports,
//! and the timer behind the automatic recap — a frame booked for when it is
//! next due, looked at on every draw tick. What is asked, what applies and
//! when one is due are `App`'s; this only moves them.

use std::time::Instant;

use alter_zero::app::{
    RECAP_FAILED, RECAP_UNAVAILABLE_NOTICE, RecapOutcome, RecapTrigger, ToastKind,
};
use alter_zero::recap::RecapAnswer;
use alter_zero::stream::CancelToken;

use super::Session;

impl Session<'_> {
    /// Ask for a recap: `/recap`'s, or the automatic one. A manual request
    /// the app refuses says why in a toast; an automatic one is silent.
    /// Nothing is asked in a headless run.
    pub(crate) fn start_recap(&mut self, trigger: RecapTrigger) {
        // A conversation shown read-only is another process's to recap
        // (docs/sessions/session-lock.md).
        if self.headless || self.app.open_elsewhere.is_some() {
            return;
        }
        let request = match self.app.recap_request(trigger) {
            Ok(request) => request,
            Err(notice) => {
                if trigger == RecapTrigger::Manual {
                    self.toast(notice, ToastKind::Info);
                }
                return;
            }
        };
        self.stop_recap_thread();
        let cancel = CancelToken::new();
        match self
            .models
            .backend()
            .spawn_recap(request, self.recap_tx.clone(), cancel.clone())
        {
            Some(handle) => self.recap_job = Some((cancel, handle)),
            None => {
                // Refused, not forgotten: an automatic deadline is spent, or
                // the next draw tick would ask again at once.
                self.app.refuse_recap();
                if trigger == RecapTrigger::Manual {
                    self.toast(RECAP_UNAVAILABLE_NOTICE, ToastKind::Error);
                }
            }
        }
        self.frame.schedule_frame();
    }

    /// Cancel the recap in flight, if any — the conversation it was asked
    /// about moved on — and forget it, so a late answer does not apply.
    pub(crate) fn stop_recap_job(&mut self) {
        self.app.forget_recap();
        self.stop_recap_thread();
    }

    /// Cancel the recap's thread, parking it in `reaping` like an abandoned
    /// turn's — never joined on the loop.
    pub(crate) fn stop_recap_thread(&mut self) {
        if let Some((cancel, handle)) = self.recap_job.take() {
            cancel.cancel();
            self.reaping.push(handle);
        }
    }

    /// A recap answered: committed as its local notice when it is still
    /// the request in flight and the conversation has not moved; a failed
    /// `/recap` says why in a toast, a failed automatic one waits for its
    /// retry.
    pub(crate) fn on_recap(&mut self, answer: RecapAnswer) {
        let outcome = self.app.apply_recap(answer, Instant::now());
        if !self.app.recap_in_flight() {
            self.recap_job = None;
        }
        match outcome {
            RecapOutcome::Show(text) => {
                // The strip's `Recapping…` row is gone with the request:
                // reseat before the commit so the notice takes its rows in
                // place (AGENTS.md invariant 3), as every post-strip commit.
                if self.commits_allowed() {
                    let height = self.live_region_height();
                    self.term.set_view_height(height);
                }
                self.commit_local_notice(&text);
            }
            RecapOutcome::Failed {
                trigger: RecapTrigger::Manual,
                reason,
            } => self.toast(format!("{RECAP_FAILED}: {reason}"), ToastKind::Error),
            RecapOutcome::Failed { .. } | RecapOutcome::Dropped => {}
        }
        self.book_recap_check();
        self.frame.schedule_frame();
    }

    /// The terminal reported losing focus: the automatic recap's wait
    /// begins (`docs/sessions/recap.md` *When it is asked for*).
    pub(crate) fn on_focus_lost(&mut self) {
        self.app.recap_focus_lost(Instant::now());
        self.book_recap_check();
    }

    /// The user is here — the terminal said so, or a key or a paste proved
    /// it. An automatic recap still being written is no longer needed.
    pub(crate) fn on_focus_gained(&mut self) {
        if self.app.recap_focus_gained() {
            self.stop_recap_thread();
            self.frame.schedule_frame();
        }
    }

    /// The conversation moved — a turn ended, or one was loaded: the
    /// automatic recap's wait restarts from now.
    pub(crate) fn note_recap_activity(&mut self) {
        self.app.recap_activity(Instant::now());
        self.book_recap_check();
    }

    /// On every draw tick: ask the automatic recap when it is due, else
    /// book a frame for when it next will be. The scheduler keeps only the
    /// soonest deadline, so this re-books each time; with none due, nothing
    /// is booked and an idle app wakes no thread for it.
    pub(crate) fn tick_recap_clock(&mut self) {
        if self.headless {
            return;
        }
        self.reap_dead_recap();
        if self.app.auto_recap_due(Instant::now()) {
            self.start_recap(RecapTrigger::Automatic);
        }
        self.book_recap_check();
    }

    /// A recap thread that ended without answering — it panicked — leaves
    /// its request in flight for good: the row would blink forever and
    /// `/recap` stay refused. An answer it did send is taken first (the
    /// thread sends before it ends, and the draw tick runs before the
    /// channel's arm), so only a thread that never answered is failed.
    fn reap_dead_recap(&mut self) {
        let ended = self
            .recap_job
            .as_ref()
            .is_some_and(|(_, handle)| handle.is_finished());
        if !ended {
            return;
        }
        while let Ok(answer) = self.recap_rx.try_recv() {
            self.on_recap(answer);
        }
        if let Some((_, handle)) = self.recap_job.take() {
            self.reaping.push(handle);
            if self.app.recap_pending() {
                self.toast(
                    format!("{RECAP_FAILED}: the request ended without an answer"),
                    ToastKind::Error,
                );
            }
            self.app.refuse_recap();
        }
    }

    /// Book a frame for when the next automatic recap is due, if one can be.
    fn book_recap_check(&mut self) {
        if let Some(at) = self.app.next_recap_check() {
            self.frame
                .schedule_frame_in(at.saturating_duration_since(Instant::now()));
        }
    }
}
