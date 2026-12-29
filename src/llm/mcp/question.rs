//! A server's question on its way to the user, and the answer on its way
//! back (`docs/extensions/mcp-elicitation.md`).
//!
//! What it asks is the pure [`Elicitation`]; this carries it to the event
//! loop with the one way back to whoever waits — a thread of ours holding a
//! request open, or a legacy server that asked over the connection. The way
//! is used once, and a question nobody keeps answers itself: put away.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};

use crate::mcp::{ElicitAnswer, Elicitation, RpcError};
use crate::stream::CancelToken;

use super::transport::ServerReply;
use super::waiting::{Reply, Slot, slot};

/// A server's question, as the event loop gets it.
#[derive(Clone)]
pub struct McpQuestion {
    /// Its own number, for the word that nobody waits for it any more
    /// ([`super::McpEvent::Withdrawn`]).
    pub id: u64,
    /// The server that asks, by the name it is configured under.
    pub server: String,
    /// What it was doing when it asked — a tool's or a prompt's name —
    /// where that is known.
    pub during: Option<String>,
    /// The subagent it was doing that for, by its type.
    pub agent: Option<String>,
    pub asked: Elicitation,
    way: Arc<Mutex<Option<Way>>>,
}

/// The way an answer goes back.
enum Way {
    /// To a thread of ours, which waits.
    Thread(Reply<ElicitAnswer>),
    /// To the legacy server that asked.
    Server(ServerReply),
}

impl McpQuestion {
    fn new(server: &str, asked: Elicitation, way: Way) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            server: server.to_string(),
            during: None,
            agent: None,
            asked,
            way: Arc::new(Mutex::new(Some(way))),
        }
    }

    /// A question a thread of ours waits on, and where it finds the answer.
    pub(super) fn waited_on(server: &str, asked: Elicitation) -> (Self, Slot<ElicitAnswer>) {
        let (reply, slot) = slot();
        (Self::new(server, asked, Way::Thread(reply)), slot)
    }

    /// A legacy server's own, which `reply` answers.
    pub(super) fn from_server(server: &str, asked: Elicitation, reply: ServerReply) -> Self {
        Self::new(server, asked, Way::Server(reply))
    }

    /// One nobody waits on, for the tests of what shows it.
    #[cfg(test)]
    pub(crate) fn asked_by(server: &str, asked: Elicitation) -> Self {
        Self::waited_on(server, asked).0
    }

    /// Answer it. Only the first answer counts.
    pub fn answer(&self, answer: ElicitAnswer) {
        match self.take() {
            Some(Way::Thread(reply)) => reply.give(answer),
            Some(Way::Server(reply)) => reply.give(Ok(answer.result())),
            None => {}
        }
    }

    /// The hold a listener keeps on a question that is not its own: enough
    /// to take it back, not enough to keep it open.
    pub(super) fn watch(&self) -> WatchedQuestion {
        WatchedQuestion {
            id: self.id,
            way: Arc::downgrade(&self.way),
        }
    }

    fn take(&self) -> Option<Way> {
        self.way
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }
}

impl std::fmt::Debug for McpQuestion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("McpQuestion")
            .field("id", &self.id)
            .field("server", &self.server)
            .field("during", &self.during)
            .field("agent", &self.agent)
            .field("asked", &self.asked)
            .finish_non_exhaustive()
    }
}

/// The same question, not one that reads the same.
impl PartialEq for McpQuestion {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for McpQuestion {}

/// A question somebody else holds ([`McpQuestion::watch`]).
pub(super) struct WatchedQuestion {
    pub id: u64,
    way: Weak<Mutex<Option<Way>>>,
}

impl WatchedQuestion {
    /// The server took it back, or is gone: it is owed no answer. Says
    /// whether it was still open.
    pub fn withdraw(&self) -> bool {
        match self.take() {
            Some(Way::Server(reply)) => {
                reply.withdraw();
                true
            }
            Some(Way::Thread(_)) => true,
            None => false,
        }
    }

    /// What it was asked for is over, though the server may still wait: it is
    /// told that the question was put away. Says whether it was still open.
    pub fn put_away(&self) -> bool {
        self.take().is_some()
    }

    fn take(&self) -> Option<Way> {
        let way = self.way.upgrade()?;
        way.lock().unwrap_or_else(PoisonError::into_inner).take()
    }

    /// Does anybody hold it still? It may be over by then.
    pub fn is_held(&self) -> bool {
        self.way.strong_count() > 0
    }
}

/// Wait for the answer to a question a thread put to the user — however
/// long they take. `None` when the turn was given up first; a question the
/// app let go of was put away.
pub(super) fn wait_for_answer(
    slot: &Slot<ElicitAnswer>,
    cancel: &CancelToken,
) -> Option<ElicitAnswer> {
    let answer = slot.wait(cancel).ok()?;
    Some(answer.unwrap_or(ElicitAnswer::Cancel))
}

/// The error a legacy server gets for a question this app can't ask. `why`
/// may repeat what the server said, so no more of it goes back than it takes.
pub(super) fn unaskable(why: &str) -> RpcError {
    RpcError {
        code: -32602,
        message: crate::mcp::body_line(why, 300),
        data: None,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::mcp::ElicitAsk;

    fn sure() -> Elicitation {
        Elicitation {
            message: "Sure?".to_string(),
            ask: ElicitAsk::Form(Vec::new()),
        }
    }

    #[test]
    fn only_the_first_answer_counts() {
        let (question, slot) = McpQuestion::waited_on("docs", sure());
        let copy = question.clone();
        question.answer(ElicitAnswer::Decline);
        copy.answer(ElicitAnswer::Accept(None));
        assert_eq!(
            wait_for_answer(&slot, &CancelToken::new()),
            Some(ElicitAnswer::Decline)
        );
    }

    /// The app closed with the question open, or never opened it.
    #[test]
    fn a_question_nobody_keeps_is_put_away() {
        let (question, slot) = McpQuestion::waited_on("docs", sure());
        let watched = question.watch();
        assert!(watched.is_held());
        drop(question);
        assert!(!watched.is_held());
        assert_eq!(
            wait_for_answer(&slot, &CancelToken::new()),
            Some(ElicitAnswer::Cancel)
        );
    }

    #[test]
    fn a_wait_ends_with_the_turn() {
        let (_question, slot) = McpQuestion::waited_on("docs", sure());
        let cancel = CancelToken::new();
        let canceller = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            canceller.cancel();
        });
        assert_eq!(wait_for_answer(&slot, &cancel), None);
    }

    #[test]
    fn a_question_taken_back_was_open_once() {
        let (question, _slot) = McpQuestion::waited_on("docs", sure());
        let watched = question.watch();
        assert!(watched.withdraw());
        assert!(!watched.withdraw(), "it is taken back already");
        assert!(watched.is_held(), "whoever shows it has it still");
        let (other, _slot) = McpQuestion::waited_on("docs", sure());
        assert_ne!(question, other, "two questions that read the same");
    }
}
