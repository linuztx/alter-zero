//! The dummy's **goal turn** (`docs/slash-commands/goal.md` *The offline
//! demo*): what a goal turn's continuation note plays offline, so
//! `/goal <anything>` runs one goal turn with no provider and ends on
//! `Goal achieved`.
//!
//! A goal turn ends when the model calls `update_goal`, and the loop then
//! adopts the goal from the shared registry that call changed — so this demo
//! can't be a pure script. Its `update_goal` call runs through the real
//! executor ([`crate::llm::goal::run_goal_tool`]) on the session's registry
//! at the moment the call resolves; the stretches around it are scripted and
//! played back exactly as a [`Play::Script`](super::scenario::Play::Script)
//! turn is. The agent demos' sibling (`super::agent`), which works the
//! subagent registry the same way.

use super::super::{StreamEvent, ToolCallSummary};
use super::scenario::GoalStage;
use super::script::{chunks, handoff};
use super::turns::{DUMMY_ABOUT_PATH, DUMMY_ABOUT_V2, ScriptedCall};
use crate::llm::tools::{ToolCallRequest, ToolOutcome};

/// The narration before the check: a goal is done only when the evidence
/// says so, so the turn looks first.
const GOAL_CHECK: &str = "Back on the goal. It is done only when the evidence says so, \
     so I check the current state first — the files themselves, not my memory of them.";

/// The narration between the check and the call: the completion audit
/// passes, offline by script.
const GOAL_AUDIT: &str = "That is the state the goal asks for — I'm the offline demo, so a \
     scripted check stands in for the real audit — and nothing is left to do. Marking the \
     goal complete.";

/// The close once the goal is complete: what the footer now says, and how a
/// real model's goal turns would have gone on.
const GOAL_ACHIEVED: &str = concat!(
    "**Goal achieved**: the footer says so, and no goal turn follows this one. With a real \
     model these turns keep coming — read, change, check — until the evidence says done or \
     it reports that it is stuck; **esc** or `/goal pause` stops it sooner, and `/goal \
     resume` picks it back up.\n\n",
    handoff!()
);

/// The close when the call was refused: the user cleared the goal while
/// the turn ran, so there was none left to complete.
const GOAL_GONE: &str = concat!(
    "The goal was cleared while I worked, so there was nothing left to mark complete; \
     `/goal <objective>` sets a new one.\n\n",
    handoff!()
);

/// Play one goal turn: say what it is checking, read the file, say the
/// audit passed, then call `update_goal` with `complete` — announced and
/// started like any call, run through the real executor on the session's
/// goal registry, and resolved the way the live loop resolves it — and
/// close on what happened. A turn cancelled before the call never runs it:
/// Esc pauses a goal rather than finishing it.
pub(in crate::stream) fn goal_turn(stage: &GoalStage<'_>) {
    let read = ScriptedCall::read(DUMMY_ABOUT_PATH, DUMMY_ABOUT_V2);
    let call = ToolCallRequest {
        id: "goal_demo".to_string(),
        name: crate::goal::UPDATE_GOAL_TOOL.to_string(),
        arguments: serde_json::json!({ "status": "complete" }).to_string(),
    };
    let name = crate::llm::tools::display_name(&call.name);
    let args = crate::llm::tools::summarize_call(&call.name, &call.arguments);
    let mut events = say(GOAL_CHECK);
    events.push(StreamEvent::ToolBatch(vec![read.summary()]));
    events.push(read.start());
    events.push(read.end());
    events.extend(say(GOAL_AUDIT));
    events.push(StreamEvent::ToolBatch(vec![ToolCallSummary {
        name: name.clone(),
        args: args.clone(),
    }]));
    events.push(StreamEvent::ToolStart {
        name,
        args,
        detail: None,
        arguments: Some(call.arguments.clone()),
    });
    (stage.play)(events);
    if stage.cancel.is_cancelled() {
        return;
    }
    let outcome = crate::llm::goal::run_goal_tool(stage.goals, &call);
    let closing = if outcome.ok { GOAL_ACHIEVED } else { GOAL_GONE };
    let mut events = vec![resolution(outcome)];
    events.extend(say(closing));
    events.push(StreamEvent::StreamDone);
    (stage.play)(events);
}

/// The reply text as the stream's word-sized chunks.
fn say(text: &str) -> Vec<StreamEvent> {
    chunks(text).into_iter().map(StreamEvent::Chunk).collect()
}

/// The event an outcome resolves its cell with — the live loop's mapping
/// (`llm::agent`): two texts ride `ToolAnswered` (green) or `ToolRejected`
/// (red), one rides `ToolEnd`.
fn resolution(outcome: ToolOutcome) -> StreamEvent {
    let run = crate::stream::ToolRun::default();
    match outcome.context {
        Some(result) if outcome.ok => StreamEvent::ToolAnswered {
            display: outcome.output,
            result,
            truncated: outcome.truncated,
            run,
        },
        Some(result) => StreamEvent::ToolRejected {
            display: outcome.output,
            result,
            truncated: outcome.truncated,
            run,
        },
        None => StreamEvent::ToolEnd {
            output: outcome.output,
            ok: outcome.ok,
            truncated: outcome.truncated,
            run,
        },
    }
}
