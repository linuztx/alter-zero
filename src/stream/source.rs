//! The backend seam: the one trait the event loop depends on
//! (`docs/architecture/module-layout.md`, `docs/llm/llm.md`).

use std::path::PathBuf;
use std::sync::Arc;
use std::thread::JoinHandle;

use tokio::sync::mpsc::UnboundedSender;

use crate::context::ContextMessage;
use crate::context_usage::ToolDefinition;
use crate::prompt_suggestion::{SuggestionAnswer, SuggestionRequest};
use crate::recap::{RecapAnswer, RecapRequest};
use crate::thread_title::{TitleAnswer, TitleRequest};

use super::{CancelToken, StreamEvent};

/// A source of streamed replies. Implement this to plug a real model into the
/// app: the event loop depends only on this trait, never on a concrete backend.
///
/// `spawn` must return promptly and do the work on a background thread (or task)
/// that *only sends* on `tx` — it must never read stdin (terminal init and
/// `insert_before` own stdin; see `main.rs`). It should poll `cancel` and stop
/// early when cancellation is requested, and may send [`StreamEvent::Error`] to
/// report a failure in place of [`StreamEvent::StreamDone`].
///
/// `images` are the temp-PNG paths of any Ctrl+V-pasted images attached to the
/// turn (codex's `UserInput::LocalImage` typed channel, distinct from the text
/// `prompt`): a real vision backend reads each file and attaches it to its
/// request. The built-in [`DummyAi`](super::DummyAi) has no vision, so it only
/// acknowledges their count. See `docs/input/image-paste.md`.
///
/// `context` is the whole conversation so far — derived from the history by
/// [`crate::context::context_messages`] right after the turn's user message
/// was recorded, so its last entry *is* the current message (text and
/// attachments included). A real backend sends it verbatim so the model never
/// loses context; the dummy ignores it (its replies are canned). See
/// `docs/context/context.md`.
pub trait ReplySource {
    fn spawn(
        &self,
        prompt: String,
        images: Vec<PathBuf>,
        context: Vec<ContextMessage>,
        tx: UnboundedSender<StreamEvent>,
        cancel: CancelToken,
    ) -> JoinHandle<()>;

    /// Replace the current turn's pending goal instructions, or withdraw
    /// them with `None`. Backends without a goal-aware tool loop ignore it
    /// (`docs/slash-commands/goal.md`).
    fn steer_goal(&self, _note: Option<String>) {}

    /// Snapshot the latest turn's prompt approval when opening hooks can
    /// refuse it. Capture just after [`Self::spawn`] so a later turn or
    /// model switch cannot change which prompt this handle describes.
    fn prompt_clearance(&self) -> Option<crate::llm::PromptClearance> {
        None
    }

    /// The model id this backend answers as, shown in the session-context
    /// footer under the input box (see `docs/screen/footer.md`). A real backend
    /// returns its real model name.
    fn model_name(&self) -> String;

    /// The system prompt this backend prepends to every request, if any —
    /// surfaced so the Ctrl+D context-debug view can show the *whole* context
    /// window (see `docs/context/context.md`). The dummy sends none.
    fn system_prompt(&self) -> Option<String> {
        None
    }

    /// The system prompt a **subagent** of `agent_type` is sent — surfaced
    /// like [`system_prompt`](ReplySource::system_prompt) so the *agent
    /// session view's* Ctrl+D shows the real thing (`docs/agents/agent-tool.md`).
    /// Defaults to the backend's own prompt: without a distinct subagent
    /// prompt a launched agent would get the same one. `LlmBackend` overrides
    /// this with the type's definition — its own body when it has one, else
    /// the main prompt — plus the subagent note (`prompts/subagent.md`,
    /// `docs/agents/subagents.md`), which is why it takes the type: two types can be
    /// sent different prompts.
    fn agent_system_prompt(&self, agent_type: &str) -> Option<String> {
        let _ = agent_type;
        self.system_prompt()
    }

    /// The `<system-reminder>` a **subagent** of `agent_type` opens on, ahead
    /// of its task prompt: the session's skills roster, which a fresh context
    /// would not otherwise carry (`docs/agents/subagents.md`). Surfaced beside
    /// [`agent_system_prompt`](ReplySource::agent_system_prompt) and for the
    /// same reason — the agent session view's Ctrl+D has to show what that
    /// agent actually read, and its briefing is the half no history item
    /// holds. `None` when the session has no skills, or the type's `tools:`
    /// withholds `Skill` (the listing and the tool travel together).
    fn agent_system_reminder(&self, agent_type: &str) -> Option<String> {
        let _ = agent_type;
        None
    }

    /// The tools the next request offers the model — each one's wire name
    /// and its schema serialized exactly as the client sends it — surfaced
    /// so the `/context` page can show what they cost of the window
    /// (`docs/context/context-usage.md`). Read at the loop bottom while the page is
    /// open, so a backend hands out a shared handle rather than building the
    /// set per call. Empty for a backend that offers none — the dummy sends
    /// the model nothing at all.
    fn tool_definitions(&self) -> Arc<[ToolDefinition]> {
        Arc::default()
    }

    /// The reminder's section naming the tools the next request leaves out
    /// for `toolsearch` to load, kept within `budget` tokens
    /// (`docs/tools/tool-search.md` *The listing*) — surfaced so the
    /// boundary composes it into the reminder beside the other listings.
    /// Empty when nothing defers, which is always for a backend that offers
    /// no tools.
    fn deferred_tool_listing(&self, budget: usize) -> String {
        let _ = budget;
        String::new()
    }

    /// Whether this backend's model loads a deferred tool itself
    /// (`docs/tools/tool-search.md` *Per wire*): there its built-in
    /// companions defer, so the **Tool search** row has something to decide
    /// with no MCP server — with the tools off too, where the row waits.
    /// `false` for a backend that never offers a tool.
    fn loads_tools_natively(&self) -> bool {
        false
    }

    /// Whether the tool set this backend built no longer says what its
    /// requests send: a refusal stepped its provider down past deferring
    /// the companions, which now ride every request whole
    /// (`docs/tools/tool-search.md` *When a wire refuses*). The boundary
    /// asks at the start of every turn and rebuilds the backend, so the
    /// listing and `/context` follow. `false` for a backend that defers
    /// nothing.
    fn tool_split_is_stale(&self) -> bool {
        false
    }

    /// The tools a **subagent** of `agent_type` is offered — the same
    /// allowlisted set its launch builds — for the `/context` page inside its
    /// session view, beside [`agent_system_prompt`](ReplySource::agent_system_prompt).
    fn agent_tool_definitions(&self, agent_type: &str) -> Arc<[ToolDefinition]> {
        let _ = agent_type;
        Arc::default()
    }

    /// The model a **subagent** of `agent_type` runs on when its definition
    /// pins one (`model:` — `docs/agents/subagents.md`), or `None` when it inherits
    /// the session's. Surfaced beside the two above and for the same reason:
    /// the agent session view's footer names the model the viewed agent
    /// actually runs on, and gauges its context against *that* model's window
    /// rather than the lead's (`docs/agents/agent-context-gauge.md`). The default —
    /// the dummy, a backend without definitions — inherits.
    fn agent_model(&self, agent_type: &str) -> Option<String> {
        let _ = agent_type;
        None
    }

    /// The **auto mode classifier's task context**, rendered — the bounded
    /// task context (the turn's user request + the actions taken so far) the
    /// classifier reads before every command and MCP call, surfaced so the
    /// Ctrl+D view's classifier page (Tab) can show what the next verdict
    /// sees (`docs/tools/permissions.md`). Read live: it grows as the turn runs
    /// and rolls its windows as the conversation goes on, so the boundary
    /// pulls it per draw rather than caching it. `None` when the backend keeps no log — the
    /// dummy, whose offline auto-mode demo answers from a pure heuristic
    /// (`permission::auto_verdict`) instead of a classifier.
    fn classifier_context(&self) -> Option<String> {
        None
    }

    /// The **auto mode classifier's system prompt** — the fixed rubric every
    /// verdict is judged by, exactly as the classifier is sent it — surfaced
    /// beside [`classifier_context`](ReplySource::classifier_context) so the
    /// Ctrl+D classifier page can show what the reviewer is *told* above
    /// what it is *shown*, abridged to its structure (`docs/tools/permissions.md`).
    /// A constant per backend, so the boundary reads it when it reads
    /// [`system_prompt`](ReplySource::system_prompt) rather than per draw.
    /// `None` when the backend has no classifier — the dummy, whose offline
    /// auto-mode demo answers from a pure heuristic.
    fn classifier_system_prompt(&self) -> Option<String> {
        None
    }

    /// Ask for the main conversation's title (`docs/screen/thread-title.md`)
    /// on a thread of its own, beside whatever turn is running, and send the
    /// one answer on `tx` — a channel of its own, never the turn's: an
    /// event from another thread would clear the turn's retry floor, and a
    /// late one would land after the turn it belonged to. A failed request
    /// answers no title for its round; a cancelled one answers nothing.
    /// Returns the thread's handle, or `None` from a backend that cannot
    /// name a conversation — the default, which shows no title.
    fn spawn_thread_title(
        &self,
        request: TitleRequest,
        tx: UnboundedSender<TitleAnswer>,
        cancel: CancelToken,
    ) -> Option<JoinHandle<()>> {
        let _ = (request, tx, cancel);
        None
    }

    /// Ask where the conversation stands (`docs/slash-commands/recap.md`) on
    /// a thread of its own, between turns, and send the one answer on `tx` —
    /// a channel of its own, as the title's is. It is one answer whatever
    /// came of it: a request the loop let go of is told apart by its round,
    /// and `cancel`, which is this request's alone, only ends it sooner.
    /// Returns the thread's handle, or `None` from a backend that cannot
    /// write one — the default.
    fn spawn_recap(
        &self,
        request: RecapRequest,
        tx: UnboundedSender<RecapAnswer>,
        cancel: CancelToken,
    ) -> Option<JoinHandle<()>> {
        let _ = (request, tx, cancel);
        None
    }

    /// Ask what the user is likely to send next
    /// (`docs/input/prompt-suggestion.md`) on a thread of its own, between
    /// turns, and send the one answer on `tx`, as a recap's is: one answer
    /// whatever came of it, told apart by its round, and `cancel` this
    /// request's alone. Returns the thread's handle, or `None` from a backend
    /// that cannot say — the default, whose input box stays empty.
    fn spawn_prompt_suggestion(
        &self,
        request: SuggestionRequest,
        tx: UnboundedSender<SuggestionAnswer>,
        cancel: CancelToken,
    ) -> Option<JoinHandle<()>> {
        let _ = (request, tx, cancel);
        None
    }

    /// Send a chat message into a running/settled subagent's session
    /// (`docs/agents/agent-tool.md`, `docs/input/queue.md`). The backend's registry — the
    /// only thing that knows whether the loop is still running — decides
    /// which it is, and says so in the [`AgentChatDelivery`] it returns; the
    /// loop renders the message accordingly. The default (the dummy, backends
    /// without a subagent registry) declines, and the loop raises a toast.
    ///
    /// `queued` says the user sent it while the agent was still running, so
    /// before they could read how it ended: it follows the agent's last words
    /// and does not answer them ([`Message::queued`](crate::app::Message::queued),
    /// one level down).
    fn spawn_agent_chat(&self, _id: &str, _text: &str, _queued: bool) -> AgentChatDelivery {
        AgentChatDelivery::Declined
    }

    /// Can this subagent take a **new turn** right now — settled, not
    /// stopped, and resumable? The Tab follow-up queue asks before handing
    /// one over, so the message opens its own continuation instead of being
    /// queued as a steer into a run that is still going (`docs/input/queue.md`).
    /// The registry answers, never the roster, for the reason
    /// [`AgentChatDelivery`] spells out. The default (a backend with no
    /// subagents) is `false`: nothing to continue.
    fn agent_ready_for_turn(&self, _id: &str) -> bool {
        false
    }

    /// Take back the **last** message queued into this subagent's running
    /// loop — Alt+Up inside its session view, the main session's
    /// [`SteerQueue::take_last`](crate::steer::SteerQueue::take_last). `None`
    /// once its round boundary has read it, which is the only honest answer.
    fn reclaim_agent_input(&self, _id: &str) -> Option<String> {
        None
    }
}

/// What became of a message sent into a subagent's session — the registry's
/// answer, which the loop must not second-guess: a roster status that lagged
/// the registry by one event would either strand the queued row forever or
/// record the message twice. See `docs/input/queue.md`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentChatDelivery {
    /// The agent is mid-run: the message waits on its queue and reaches its
    /// loop at the next round boundary, where
    /// [`StreamEvent::Steered`](super::StreamEvent::Steered) announces it.
    /// Shown above the box meanwhile ([`App::queue_agent_chat`]).
    ///
    /// [`App::queue_agent_chat`]: crate::app::App::queue_agent_chat
    Queued,
    /// The agent was idle: a **continuation run** started with the message as
    /// its newest user turn. Nothing will announce it — it is already in the
    /// request — so the loop records it now, like an idle submit
    /// ([`App::agent_chat`](crate::app::App::agent_chat)).
    Started,
    /// No subagents here (the dummy), or the id is unknown.
    Declined,
}
