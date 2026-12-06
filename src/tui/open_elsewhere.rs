//! A conversation open in another app — the read-only view's boundary half
//! (`docs/sessions/session-lock.md`).
//!
//! Another process holds the conversation's lock, so this session shows a
//! snapshot of it that the recorder may not write: no checkpoint restore, no
//! model restore, no adopt — the notice replaces the composer instead (the
//! pure half is `app::open_elsewhere`). From there a retry claims the lock
//! again and, when it is free, takes the file over the way `/resume` does; a
//! fork records the snapshot as a conversation of this session's own.

use std::path::PathBuf;

use alter_zero::app::{FORKED_OPEN_ELSEWHERE_NOTICE, STILL_OPEN_ELSEWHERE_NOTICE, ToastKind};
use alter_zero::checkpoint;
use alter_zero::session::Rollout;
use alter_zero::session_lock::Claim;

use super::Session;
use super::resume::read_rollout;

impl Session<'_> {
    /// Show `rollout`, read from `path`, as a snapshot this session may not
    /// write: the transcript and its tasks load, the working tree and the
    /// model stay as they are, the recorder is locked out with what a fork
    /// and a retry need, and the notice replaces the composer — the draft
    /// waiting hidden under it. The recorder must be on a conversation with
    /// no file: the launch's, or one `start_new` just began. The caller
    /// repaints.
    pub(crate) fn show_read_only(&mut self, path: PathBuf, rollout: Rollout) {
        let Rollout { items, model, .. } = rollout;
        self.app.load_session(items);
        // A fork continues with the snapshot's checklist, so the shared
        // registry follows the load as `/resume`'s does (docs/tools/task-tools.md).
        self.sync_task_registry();
        self.recorder.lock_out(path, model);
        self.app.show_open_elsewhere();
    }

    /// `r` in the notice: claim the conversation's lock again. Free now, the
    /// file is taken over as a `/resume` pick takes it — the final
    /// checkpoint restored, the model restored, the file adopted with the
    /// lock — and the composer returns with its draft. Still held, the
    /// snapshot is read again and repainted under a toast saying so. A file
    /// that can no longer be read keeps the view, under an error toast.
    pub(crate) fn retry_open_elsewhere(&mut self) -> std::io::Result<()> {
        let Some(path) = self.recorder.locked_out().map(|held| held.path.clone()) else {
            return Ok(());
        };
        let Some(rollout) = read_rollout(&path) else {
            self.toast(
                format!("Failed to load session: {}", path.display()),
                ToastKind::Error,
            );
            return Ok(());
        };
        match self.recorder.claim(&rollout.meta.id) {
            Claim::Busy => {
                self.show_read_only(path, rollout);
                self.repaint_conversation()?;
                self.toast(STILL_OPEN_ELSEWHERE_NOTICE, ToastKind::Info);
            }
            claim => {
                let lock = match claim {
                    Claim::Owned(lock) => Some(lock),
                    Claim::Busy | Claim::Unavailable => None,
                };
                let resumed = self.take_over_rollout(path, rollout, lock);
                self.repaint_conversation()?;
                self.toast_resumed(resumed);
            }
        }
        Ok(())
    }

    /// `f` in the notice (already closed): the snapshot continues here as
    /// the conversation the read-only view stood on — the next loop bottom's
    /// sync creates its file under that conversation's own id and lock and
    /// writes the whole copy into it. The tree as the fork finds it is
    /// checkpointed at the copy's end, and the conversation comes back on
    /// the model its snapshot records, as a resume's does. The other
    /// process's conversation is not touched.
    pub(crate) fn fork_open_elsewhere(&mut self) {
        let after = self.app.history.len();
        let fork_point = self
            .checkpoints
            .snapshot("fork")
            .map(|commit| checkpoint::Checkpoint { after, commit });
        let recorded = self.recorder.fork(fork_point);
        let model = self.restore_session_model(recorded.as_ref());
        self.record_session_model(false);
        self.toast(FORKED_OPEN_ELSEWHERE_NOTICE, ToastKind::Info);
        // Last, so the actionable failure outranks the confirmation.
        if let Some(failure) = model.failure {
            self.toast(failure, ToastKind::Error);
        }
    }
}
