//! A request beside the conversation as the boundary holds it while it is
//! being answered: a recap's (`docs/slash-commands/recap.md`), a prompt
//! suggestion's (`docs/input/prompt-suggestion.md`).

use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use alter_zero::stream::CancelToken;

/// What stops the request, its thread, when it was asked, and the channel its
/// one answer comes back on. The channel is the job's own: a request let go of
/// has nowhere left to answer, and a session with none out holds nothing for
/// one.
pub(crate) struct SideJob<Answer> {
    cancel: CancelToken,
    handle: JoinHandle<()>,
    started: Instant,
    pub(super) answer: UnboundedReceiver<Answer>,
}

impl<Answer> SideJob<Answer> {
    /// Start one with `spawn`, handed where to answer and what stops it.
    /// `None` when that starts nothing: a backend that cannot answer.
    pub(super) fn start(
        spawn: impl FnOnce(UnboundedSender<Answer>, CancelToken) -> Option<JoinHandle<()>>,
    ) -> Option<Self> {
        let cancel = CancelToken::new();
        let (tx, answer) = unbounded_channel();
        let started = Instant::now();
        let handle = spawn(tx, cancel.clone())?;
        Some(Self {
            cancel,
            handle,
            started,
            answer,
        })
    }

    /// How long it has been out.
    pub(super) fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    /// Let go of it, handing back its thread to be reaped like an abandoned
    /// turn's — never joined on the loop.
    pub(super) fn stop(self) -> JoinHandle<()> {
        self.cancel.cancel();
        self.handle
    }
}
