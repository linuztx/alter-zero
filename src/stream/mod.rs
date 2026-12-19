//! The backend seam: the reply protocol, the [`ReplySource`] trait, and the
//! built-in offline backends.
//!
//! The event loop depends on **this module's seam only** — never on a concrete
//! backend — so swapping in a real model is one `let backend = …;` line (see
//! `tui::event_loop::run` and `docs/architecture/design.md`). Everything a backend must speak
//! is here; everything a backend *is* lives behind the trait.
//!
//! One module per area, like `app/` and `ui/` (see `docs/architecture/module-layout.md`):
//!
//! - `event`  — [`StreamEvent`] and its payloads: the whole wire format.
//! - `source` — [`ReplySource`], the trait a backend implements.
//! - `recap`  — the isolated [`RecapRequest`] and [`RecapResult`].
//! - `cancel` — [`CancelToken`], the shared stop flag a backend polls.
//! - `dummy`  — [`DummyAi`], the canned offline demo backend
//!   (`docs/testing/dummy-backend.md`).
//! - `stall`  — [`StallAi`], the wedged-backend test double
//!   (`docs/input/interrupt.md`).
//!
//! The real OpenAI-compatible backend is the separate [`crate::llm`] module; it
//! implements the same trait and speaks the same events.

mod cancel;
mod dummy;
mod event;
mod recap;
mod source;
mod stall;

#[cfg(test)]
mod tests;

pub use self::cancel::CancelToken;
pub use self::dummy::{
    AGENT_DELAY, CHUNK_DELAY, DummyAi, MARKDOWN_TOUR, STARTUP_DELAY, THINK_CHUNK_DELAY,
    TOKEN_MAX_CHARS, TOOL_DELAY, chunks, dummy_response, image_ack, tokens, turn_events,
};
pub use self::event::{
    AgentCallDone, AgentSpec, RoundCall, StreamEvent, TokenUsage, ToolCallFragment,
    ToolCallSummary, ToolErrorKind, ToolRun,
};
pub use self::recap::{RECAP_TIMEOUT, RecapError, RecapRequest, RecapResult};
pub use self::source::{AgentChatDelivery, ReplySource};
pub use self::stall::StallAi;
