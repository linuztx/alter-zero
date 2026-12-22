//! The offline demo's recap (`docs/slash-commands/recap.md` *The offline
//! demo*), written from the request it is given and read back through the
//! real answer's parse, so the demo shows what a model's answer would.

use std::time::Duration;

use crate::recap::{RecapAnswer, RecapRequest};

/// How long the demo takes to write one: long enough to watch the strip say
/// so, and to press Esc on.
pub const RECAP_DELAY: Duration = Duration::from_millis(1500);

/// The demo's recap for `request`: the newest message, why it says no more,
/// and the way to a model that would, as the demo's replies end. It vouches
/// for nothing that came of the message: a conversation whose provider was
/// signed out of is the demo's to answer too, and real work was done in it.
#[must_use]
pub fn demo_recap(request: &RecapRequest) -> RecapAnswer {
    let reply = serde_json::json!({
        "summary": format!(
            "You last asked for “{}”. The offline demo has no model to say what came of it.",
            request.latest()
        ),
        "next_step": "Sign in with /login, then pick a model with /model",
    });
    RecapAnswer::read(&reply.to_string(), None)
}
