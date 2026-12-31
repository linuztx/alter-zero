//! The working directory at the checkpoints (`docs/sessions/checkpoint.md`):
//! the snapshots a session takes of it, and the resets a rewind and a
//! `/resume` bring it back with.
//!
//! A rewind's reset runs on a thread of its own: it is half a dozen git
//! commands, longer the larger the tree and the slower its disk, and the
//! screen has nothing to learn from them. Whatever reads or writes the files
//! next waits for it ([`Session::settle_tree`]), so git never runs twice in
//! the store, no turn starts on files about to change, and a quit leaves no
//! reset half done.

use std::thread::JoinHandle;

use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

use alter_zero::app::{CHECKPOINT_REWOUND_NOTICE, ToastKind};
use alter_zero::{checkpoint, images, ui};

use super::Session;

/// The files being reset to a rewind's checkpoint: the thread at it, and
/// where it answers whether they were.
pub(crate) struct TreeReset {
    worker: JoinHandle<()>,
    pub(super) answer: UnboundedReceiver<bool>,
}

impl Session<'_> {
    /// Snapshot the working directory under `label`, to be recorded against a
    /// conversation of `after` items. A store that is off, or a git step that
    /// fails, records nothing.
    pub(super) fn checkpoint(&mut self, label: &str, after: usize) {
        self.settle_tree();
        if let Some(commit) = self.checkpoints.snapshot(label) {
            self.recorder
                .record_checkpoint(checkpoint::Checkpoint { after, commit });
        }
    }

    /// Begin resetting the working directory to the latest checkpoint at or
    /// before the conversation as it is now: the Esc-Esc rewind's half of the
    /// files, against the chain this session recorded. The tree as it is gets
    /// a snapshot first, so the store's reflog can bring it back.
    pub(super) fn begin_tree_rewind(&mut self) {
        self.settle_tree();
        if !self.checkpoints.is_enabled() {
            return;
        }
        let len = self.app.history.len();
        let Some(target) = checkpoint::restore_target(self.recorder.checkpoints(), len) else {
            return;
        };
        let (store, target) = (self.checkpoints.clone(), target.to_string());
        let (tx, answer) = unbounded_channel();
        let worker = std::thread::spawn(move || {
            let _ = tx.send(store.reset_to(&target, "before backtrack restore"));
        });
        self.tree_reset = Some(TreeReset { worker, answer });
    }

    /// Whether the conversation shows a picture that a reset could put back:
    /// it is drawn from its file again, so the rebuild has to wait for that
    /// one (`docs/rendering/images.md`).
    pub(super) fn draws_from_the_tree(&self) -> bool {
        let mut pictures = self.app.history.iter().flat_map(ui::item_image_paths);
        images::showing() && pictures.any(|path| self.checkpoints.covers(path.as_ref()))
    }

    /// The reset is over: say so, if the files changed hands.
    pub(super) fn on_tree_reset(&mut self, reset: bool) {
        self.tree_reset = None;
        if reset {
            self.toast(CHECKPOINT_REWOUND_NOTICE, ToastKind::Info);
        }
    }

    /// Wait for a reset still under way, as everything that is about to read
    /// or change the files does.
    pub(super) fn settle_tree(&mut self) {
        if let Some(TreeReset { worker, mut answer }) = self.tree_reset.take() {
            // One that panicked sent no answer, and reset nothing.
            let _ = worker.join();
            self.on_tree_reset(answer.try_recv().unwrap_or(false));
        }
    }

    /// Reset the working directory to a loaded session's **final**
    /// checkpoint, from the chain parsed out of its file: a `/resume`'s half
    /// of the files. `false` when there is nothing to reset to.
    pub(super) fn restore_final_checkpoint(
        &mut self,
        checkpoints: &[checkpoint::Checkpoint],
    ) -> bool {
        self.settle_tree();
        checkpoint::restore_target(checkpoints, usize::MAX)
            .is_some_and(|commit| self.checkpoints.reset_to(commit, "before resume restore"))
    }
}
