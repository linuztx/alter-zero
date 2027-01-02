//! The turn lifecycle: streaming, the status tally, interrupts, and the
//! committed summary (`docs/screen/status-indicator.md`, `docs/input/interrupt.md`).

use super::*;
use crate::app::turn::format_finish_time;
use crate::stream::{StreamEvent, TokenUsage, ToolCallFragment, ToolCallSummary};

#[test]
fn ctrl_c_clears_the_draft_even_mid_stream() {
    let mut app = App::new();
    app.begin_stream();
    app.input = TextArea::from_text("draft");
    let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
    assert_eq!(app.on_key(ctrl_c), Action::None);
    assert!(app.input.is_empty());
    assert!(
        app.turn_active(),
        "clearing the draft never touches the turn"
    );
}

#[test]
fn a_resent_message_is_not_re_persisted_adjacently() {
    // The persist stream still collapses adjacent duplicates (like the file
    // dedup): sending the same text twice in a row writes it once.
    let mut app = App::new();
    submit(&mut app, "again");
    submit(&mut app, "again");
    assert_eq!(
        app.take_unpersisted_inputs(),
        ["again"],
        "an immediately re-sent message is persisted once, not twice"
    );
}

#[test]
fn esc_dismissing_the_band_wins_over_interrupt_mid_turn() {
    let mut app = App::new();
    app.begin_stream();
    app.on_key(key(KeyCode::Char('?'))); // the toggle works mid-turn too
    assert!(app.shortcuts_open);
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::None);
    assert!(!app.shortcuts_open);
    assert!(
        app.turn_active(),
        "dismissing the band never touches the turn"
    );
    assert_eq!(
        app.on_key(key(KeyCode::Esc)),
        Action::Interrupt,
        "the next Esc interrupts as usual"
    );
}

#[test]
fn begin_stream_starts_empty_streaming_buffer() {
    let mut app = App::new();
    assert!(!app.is_streaming());
    app.begin_stream();
    assert!(app.is_streaming());
    assert_eq!(app.streaming_text(), Some(""));
}

#[test]
fn push_chunk_accumulates_into_streaming_buffer() {
    let mut app = App::new();
    app.begin_stream();
    app.push_chunk("Hello, ");
    app.push_chunk("world");
    assert_eq!(app.streaming_text(), Some("Hello, world"));
}

#[test]
fn finish_stream_returns_text_and_clears_state() {
    let mut app = App::new();
    app.begin_stream();
    app.push_chunk("done");
    let finished = app.finish_stream();
    assert_eq!(finished, Some("done".to_string()));
    assert!(!app.is_streaming());
    assert_eq!(app.streaming_text(), None);
}

#[test]
fn finish_stream_when_idle_returns_none() {
    let mut app = App::new();
    assert_eq!(app.finish_stream(), None);
}

#[test]
fn finish_stream_records_the_assistant_message_in_history() {
    let mut app = App::new();
    app.begin_stream();
    app.push_chunk("hi there");
    app.finish_stream();
    assert_eq!(
        app.history.last(),
        Some(&HistoryItem::Message(Message {
            role: Role::Assistant,
            text: "hi there".to_string(),
            timestamp: String::new(),
            images: Vec::new(),
            queued: false,
            answering: Vec::new(),
        }))
    );
}

#[test]
fn finish_stream_when_idle_records_nothing() {
    let mut app = App::new();
    app.finish_stream();
    assert!(app.history.is_empty());
}

#[test]
fn a_full_turn_records_user_then_assistant_in_order() {
    let mut app = App::new();
    app.record_user_message("q");
    app.begin_stream();
    app.push_chunk("a");
    app.finish_stream();
    assert_eq!(roles(&app), vec![Role::User, Role::Assistant]);
}

#[test]
fn fail_stream_records_partial_then_error_and_clears_state() {
    let mut app = App::new();
    app.begin_stream();
    app.push_chunk("half a rep");
    let failure = app.fail_stream("network down").expect("was streaming");
    assert_eq!(failure.partial.as_deref(), Some("half a rep"));
    assert_eq!(failure.error, "network down");
    assert!(!app.is_streaming());
    assert_eq!(roles(&app), vec![Role::Assistant, Role::Error]);
    assert_eq!(message_at(&app, 1).text, "network down");
}

#[test]
fn fail_stream_with_no_partial_records_only_the_error() {
    let mut app = App::new();
    app.begin_stream(); // errored before any chunk arrived
    let failure = app.fail_stream("died early").expect("was streaming");
    assert!(failure.partial.is_none());
    assert_eq!(roles(&app), vec![Role::Error]);
}

#[test]
fn fail_stream_keeps_no_blank_partial() {
    // The rule a turn that ends well already has: whitespace is no reply.
    let mut app = App::new();
    app.begin_stream();
    app.push_chunk("\n\n");
    let failure = app.fail_stream("died early").expect("was streaming");
    assert_eq!(failure.partial, None);
    assert_eq!(roles(&app), vec![Role::Error]);
}

#[test]
fn a_blank_reply_still_lets_esc_give_the_prompt_back() {
    // Nothing was on screen yet, so the interrupt is an undo.
    let mut app = App::new();
    app.record_user_message("Hi");
    app.begin_stream();
    app.push_chunk("  \n");
    assert_eq!(app.interrupt_turn(0), Some(InterruptedTurn::Undone));
    assert_eq!(app.input.text(), "Hi");
    assert!(app.history.is_empty());
}

#[test]
fn fail_stream_when_idle_returns_none_and_records_nothing() {
    let mut app = App::new();
    assert!(app.fail_stream("ignored").is_none());
    assert!(app.history.is_empty());
}

#[test]
fn fail_stream_resolves_a_running_tool_as_failed() {
    // The stream contract allows Error in place of StreamDone with a tool
    // still running (a real backend's mid-tool network failure). Like an
    // Esc interrupt, the turn's death must resolve the tool — leaving it
    // Running would wedge a phantom in the preview strip, the transcript,
    // and a later turn's interrupt record.
    let mut app = App::new();
    app.begin_stream();
    app.start_tool("Read", "src/app.rs", None);
    let failure = app.fail_stream("network down").expect("was streaming");
    assert!(app.current_tool().is_none(), "no phantom running tool");
    let [tool] = failure.tools.as_slice() else {
        panic!("the failed tool rides the failure: {:?}", failure.tools);
    };
    assert_eq!(tool.status, ToolStatus::Failed);
    assert_eq!(tool.output, ERROR_TOOL_OUTPUT);
    // History order: the failed tool slots before the error notice, the
    // same shape a resize repaint (and the scrollback commit) renders.
    assert!(matches!(
        (&app.history[0], &app.history[1]),
        (HistoryItem::Tool(t), HistoryItem::Message(m))
            if t.status == ToolStatus::Failed && m.role == Role::Error
    ));
}

#[test]
fn fail_stream_orders_partial_then_tool_then_notice() {
    // Buffered text streamed before the tool started (in practice a
    // ToolStart flushes it, but the order holds regardless) — mirror
    // interrupt_turn's stream-order: partial, tool, error notice.
    let mut app = App::new();
    app.begin_stream();
    app.push_chunk("half a rep");
    app.start_tool("Bash", "ls", None);
    let failure = app.fail_stream("boom").expect("was streaming");
    assert_eq!(failure.partial.as_deref(), Some("half a rep"));
    assert_eq!(failure.tools.len(), 1);
    assert!(matches!(
        (&app.history[0], &app.history[1], &app.history[2]),
        (HistoryItem::Message(p), HistoryItem::Tool(_), HistoryItem::Message(e))
            if p.role == Role::Assistant && e.role == Role::Error
    ));
}

#[test]
fn fail_stream_without_a_tool_carries_none() {
    let mut app = App::new();
    app.begin_stream();
    let failure = app.fail_stream("died early").expect("was streaming");
    assert!(failure.tools.is_empty());
}

// --- Esc interrupts the in-flight turn, codex-style (docs/input/interrupt.md) ---

#[test]
fn esc_interrupts_while_a_turn_is_active() {
    let mut app = App::new();
    app.begin_stream();
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::Interrupt);
}

#[test]
fn esc_with_the_palette_open_only_dismisses_it_even_mid_turn() {
    // Codex's "popup wins" rule: dismissing the palette takes precedence
    // over interrupting; the turn keeps running.
    let mut app = App::new();
    app.begin_stream();
    app.on_key(key(KeyCode::Char('/')));
    assert!(app.command_menu.is_some(), "the palette opened");
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::None);
    assert!(app.command_menu.is_none(), "Esc closed the palette");
    assert!(app.turn_active(), "the turn was not interrupted");
}

#[test]
fn a_backend_error_says_each_call_died_with_the_turn() {
    // docs/sessions/rollout-records.md: the running call records how long it had run
    // (the command clock the running cell shows); a sibling that never
    // started records only why it failed.
    let mut app = App::new();
    app.begin_stream();
    app.start_tool_batch(&ping_batch());
    app.start_tool("Bash", "ping google.com", None);
    app.set_command_elapsed(Some(Duration::from_millis(2_500)));
    let failure = app.fail_stream("network down").expect("was streaming");
    let kind = Some(crate::stream::ToolErrorKind::BackendError);
    assert_eq!(failure.tools[0].run.error_kind, kind);
    assert_eq!(failure.tools[0].run.duration_ms, Some(2_500));
    assert_eq!(failure.tools[0].run.exit_code, None);
    for sibling in &failure.tools[1..] {
        assert_eq!(
            sibling.run,
            crate::stream::ToolRun::refused(crate::stream::ToolErrorKind::BackendError),
            "{sibling:?} never ran"
        );
    }
}

#[test]
fn an_interrupt_says_each_call_was_interrupted() {
    let mut app = App::new();
    app.begin_stream();
    app.start_tool_batch(&ping_batch());
    app.start_tool("Bash", "ping google.com", None);
    app.set_command_elapsed(Some(Duration::from_millis(900)));
    let InterruptedTurn::Kept { tools, .. } = app.interrupt_turn(1).expect("a turn was active")
    else {
        panic!("a running call is kept, not undone");
    };
    let kind = Some(crate::stream::ToolErrorKind::Interrupted);
    assert_eq!(tools[0].run.error_kind, kind);
    assert_eq!(tools[0].run.duration_ms, Some(900));
    assert!(
        tools[1..].iter().all(|call| call.run
            == crate::stream::ToolRun::refused(crate::stream::ToolErrorKind::Interrupted)),
        "{tools:?}"
    );
    // The records the rollout writes carry the same.
    let recorded: Vec<_> = app
        .history
        .iter()
        .filter_map(|item| match item {
            HistoryItem::Tool(call) => Some(call.run.error_kind),
            _ => None,
        })
        .collect();
    assert_eq!(recorded, vec![kind; 3]);
}

#[test]
fn interrupt_turn_keeps_the_partial_and_records_the_notice() {
    let mut app = App::new();
    app.begin_stream();
    app.push_chunk("half a rep");
    let InterruptedTurn::Kept {
        partial,
        tools,
        notice,
        ..
    } = app.interrupt_turn(0).expect("a turn was active")
    else {
        panic!("a streamed partial is kept, not undone");
    };
    assert_eq!(partial.as_deref(), Some("half a rep"));
    assert!(tools.is_empty(), "no tool was running");
    assert_eq!(notice, Some(INTERRUPT_NOTICE), "a normal turn's notice");
    assert!(!app.is_streaming());
    assert!(!app.turn_active(), "the live status cleared");
    assert_eq!(roles(&app), vec![Role::Assistant, Role::Error]);
    assert_eq!(message_at(&app, 0).text, "half a rep");
    assert_eq!(message_at(&app, 1).text, INTERRUPT_NOTICE);
}

#[test]
fn interrupt_turn_with_no_output_undoes_the_submission() {
    // The user submitted "Hi", the backend produced nothing, then Esc:
    // instead of a `Conversation interrupted` notice the whole turn is
    // undone — "Hi" goes back into the composer and out of history, and
    // nothing is recorded (docs/input/interrupt.md, the "no output yet" case).
    let mut app = App::new();
    app.record_user_message("Hi");
    app.begin_stream();
    app.count_user_input("Hi");
    let outcome = app.interrupt_turn(0).expect("a turn was active");
    assert_eq!(outcome, InterruptedTurn::Undone);
    assert_eq!(
        app.input.text(),
        "Hi",
        "the message is back in the composer"
    );
    assert!(
        app.history.is_empty(),
        "the user message is dropped from history"
    );
    assert!(!app.turn_active(), "the live status cleared");
    assert!(!app.is_streaming());
}

#[test]
fn interrupt_between_tool_rounds_keeps_the_output_and_records_the_notice() {
    // The real backend's multi-round tool loop can leave the streaming
    // buffer empty (Some("")) with no running tool *after* an earlier round
    // already committed an assistant segment + a tool to history. An Esc in
    // the gap before the next round must NOT undo the turn (that would drop
    // the notice, orphan the committed output, and wipe a typed draft) — it
    // must take the Kept path and record the interrupt notice.
    let mut app = App::new();
    app.record_user_message("fix the bug");
    app.begin_stream();
    // Round 1: an assistant segment, then a finished tool.
    app.push_chunk("let me look");
    app.flush_streaming_segment(); // records the segment, leaves streaming = Some("")
    app.start_tool("Read", "src/app.rs", None);
    app.end_tool("fn main() {}", true); // pushes HistoryItem::Tool, current_tool = None
    // Round 2 is about to start; nothing has streamed yet this round.
    assert!(
        app.is_streaming(),
        "the stream is still open between rounds"
    );
    assert!(app.current_tool().is_none());

    let outcome = app.interrupt_turn(0).expect("a turn was active");
    match outcome {
        InterruptedTurn::Kept { notice, .. } => {
            assert_eq!(
                notice,
                Some(INTERRUPT_NOTICE),
                "a turn that already produced output records the interrupt notice"
            );
        }
        InterruptedTurn::Undone => panic!("must not undo a turn that already committed output"),
    }
    // The committed round-1 output survives, plus the interrupt notice.
    assert!(
        app.history
            .iter()
            .any(|h| matches!(h, HistoryItem::Message(m) if m.role == Role::Error)),
        "the interrupt notice is in history"
    );
    assert!(
        app.input.text().is_empty(),
        "the composer draft is left untouched (not clobbered by a bogus recall)"
    );
}

#[test]
fn interrupt_turn_undo_discards_a_mid_turn_drafts_attachments() {
    // recall_input clobbers whatever draft was typed mid-turn; its
    // attachments must not linger as invisible pairs — they are discarded
    // (and their temp files handed to the boundary for deletion).
    let mut app = App::new();
    app.record_user_message("Hi");
    app.begin_stream();
    app.attach_image(PathBuf::from("/tmp/draft.png")); // typed mid-turn
    assert_eq!(app.interrupt_turn(0), Some(InterruptedTurn::Undone));
    assert_eq!(app.input.text(), "Hi");
    assert!(app.images.is_empty(), "no unanchored pairs survive");
    assert_eq!(
        app.take_discarded_images(),
        vec![PathBuf::from("/tmp/draft.png")],
        "the clobbered draft's temp file is queued for deletion"
    );
}

#[test]
fn interrupt_turn_undo_rejoins_a_batch_with_newlines() {
    // A queued batch flushes several user messages as one turn; undoing it
    // rejoins them with newlines (codex's Alt+Up shape).
    let mut app = App::new();
    app.record_user_message("first");
    app.record_user_message("second");
    app.begin_stream();
    assert_eq!(app.interrupt_turn(0), Some(InterruptedTurn::Undone));
    assert_eq!(app.input.text(), "first\nsecond");
    assert!(app.history.is_empty());
}

#[test]
fn interrupt_turn_undo_only_reclaims_the_current_turns_message() {
    // A finished prior turn stays put; only the just-submitted message is
    // rolled back (trailing user messages belong to the current turn).
    let mut app = App::new();
    app.record_user_message("old");
    app.record_message(Role::Assistant, "a reply");
    app.record_user_message("new");
    app.begin_stream();
    assert_eq!(app.interrupt_turn(0), Some(InterruptedTurn::Undone));
    assert_eq!(app.input.text(), "new");
    assert_eq!(
        roles(&app),
        vec![Role::User, Role::Assistant],
        "only the new user message was removed"
    );
    assert_eq!(message_at(&app, 0).text, "old");
}

#[test]
fn interrupt_turn_resolves_a_running_tool_as_failed() {
    let mut app = App::new();
    app.begin_stream();
    app.push_chunk("before the tool ");
    app.start_tool("Bash", "sleep 100", None); // flush happens loop-side; buffer keeps streaming
    let InterruptedTurn::Kept { tools, .. } = app.interrupt_turn(0).expect("a turn was active")
    else {
        panic!("streamed output is kept, not undone");
    };
    let [tool] = tools.as_slice() else {
        panic!("the running tool was resolved: {tools:?}");
    };
    assert_eq!(tool.status, ToolStatus::Failed);
    assert_eq!(tool.output, INTERRUPT_TOOL_OUTPUT);
    assert!(app.current_tool().is_none(), "no tool left running");
    assert!(
        app.history
            .iter()
            .any(|item| matches!(item, HistoryItem::Tool(t) if t.status == ToolStatus::Failed)),
        "the cancelled tool is recorded in history"
    );
}

/// The tool records in `app`'s history, in order.
fn recorded_tools(app: &App) -> Vec<&ToolCall> {
    app.history
        .iter()
        .filter_map(|item| match item {
            HistoryItem::Tool(tool) => Some(tool),
            _ => None,
        })
        .collect()
}

#[test]
fn interrupt_mid_batch_resolves_the_running_call_and_every_waiting_sibling() {
    // Esc during a parallel batch: the running (front) call AND every
    // `⎿ Waiting…` sibling queued behind it resolve as `Interrupted by user`,
    // in the batch's order, and each one is recorded — so the transcript keeps
    // a cell for every call the model asked for, and the next turn's context
    // replays the whole round (docs/input/interrupt.md, docs/tools/parallel-tools.md).
    // Dropping the siblings erased calls the model had made from everything
    // after the Esc.
    let mut app = App::new();
    app.begin_stream();
    app.start_tool_batch(&ping_batch());
    app.start_tool("Bash", "ping google.com", None); // the front is now Running
    let InterruptedTurn::Kept { tools, notice, .. } =
        app.interrupt_turn(0).expect("a turn was active")
    else {
        panic!("a running tool means output streamed — kept, not undone");
    };
    let resolved: Vec<(&str, ToolStatus, &str)> = tools
        .iter()
        .map(|tool| (tool.args.as_str(), tool.status, tool.output.as_str()))
        .collect();
    assert_eq!(
        resolved,
        vec![
            ("ping google.com", ToolStatus::Failed, INTERRUPT_TOOL_OUTPUT),
            (
                "ping facebook.com",
                ToolStatus::Failed,
                INTERRUPT_TOOL_OUTPUT
            ),
            ("ping x.com", ToolStatus::Failed, INTERRUPT_TOOL_OUTPUT),
        ]
    );
    assert!(app.tool_queue().is_empty(), "nothing is left live");
    assert_eq!(
        recorded_tools(&app),
        tools.iter().collect::<Vec<_>>(),
        "every call is recorded, in the batch's order"
    );
    assert_eq!(notice, Some(INTERRUPT_NOTICE));
    assert!(
        matches!(app.history.last(), Some(HistoryItem::Message(m)) if m.role == Role::Error),
        "the notice closes the turn, after every cell: {:?}",
        app.history
    );
}

#[test]
fn interrupt_while_the_whole_batch_still_waits_resolves_every_call() {
    // The approve seam runs before a call's ToolStart, so while the front call
    // waits on a permission prompt — or auto mode's classifier — every cell of
    // the batch still reads `⎿ Waiting…` (the reported case). Esc there is an
    // interrupt like any other: the batch is on screen, so the turn is kept
    // rather than undone, and every call resolves, the front included.
    let mut app = App::new();
    app.record_user_message("ping them all");
    app.begin_stream();
    app.start_tool_batch(&ping_batch());
    let Some(InterruptedTurn::Kept { tools, notice, .. }) = app.interrupt_turn(0) else {
        panic!("an announced batch is output — kept, not undone");
    };
    assert_eq!(tools.len(), 3, "{tools:?}");
    assert!(
        tools
            .iter()
            .all(|tool| tool.status == ToolStatus::Failed && tool.output == INTERRUPT_TOOL_OUTPUT),
        "{tools:?}"
    );
    assert_eq!(recorded_tools(&app).len(), 3);
    assert_eq!(notice, Some(INTERRUPT_NOTICE));
    assert_eq!(
        app.input.text(),
        "",
        "nothing was pulled back into the composer"
    );
}

#[test]
fn fail_stream_mid_batch_resolves_every_call_in_the_batch() {
    // The interrupt's error-path twin: a backend that dies mid-batch leaves
    // the running call and each `⎿ Waiting…` sibling owed a ToolEnd that will
    // never come. Every one resolves as `Interrupted by a backend error`,
    // ahead of the red notice, rather than the siblings vanishing.
    let mut app = App::new();
    app.begin_stream();
    app.start_tool_batch(&ping_batch());
    app.start_tool("Bash", "ping google.com", None);
    let failure = app.fail_stream("network down").expect("was streaming");
    let args: Vec<&str> = failure
        .tools
        .iter()
        .map(|tool| tool.args.as_str())
        .collect();
    assert_eq!(args, ["ping google.com", "ping facebook.com", "ping x.com"]);
    assert!(
        failure
            .tools
            .iter()
            .all(|tool| tool.status == ToolStatus::Failed && tool.output == ERROR_TOOL_OUTPUT),
        "{:?}",
        failure.tools
    );
    assert!(app.tool_queue().is_empty(), "no phantom waiting cell");
    let shape: Vec<bool> = app
        .history
        .iter()
        .map(|item| matches!(item, HistoryItem::Tool(_)))
        .collect();
    assert_eq!(
        shape,
        [true, true, true, false],
        "three cells, then the notice"
    );
}

/// Interrupt a turn that streamed something, handing back the receipt the
/// keep path built (`docs/input/interrupt.md`, "The receipt an interrupted turn
/// keeps").
fn interrupted_receipt(app: &mut App, elapsed_secs: u64) -> Option<TurnSummary> {
    let InterruptedTurn::Kept { summary, .. } =
        app.interrupt_turn(elapsed_secs).expect("a turn was active")
    else {
        panic!("a turn that produced output is kept, not undone");
    };
    summary
}

#[test]
fn an_interrupted_turn_hands_back_its_receipt() {
    // Esc on a turn that streamed: the summary a finished turn ends on — the
    // past tense of the verb the line wore, the boundary's elapsed, and the
    // tally the line was showing — for the boundary to commit under the
    // notice, so stopping a turn no longer erases what it had cost.
    let mut app = App::new();
    app.set_clock(|| STAMP.to_string());
    app.record_user_message("Hi");
    app.begin_stream();
    app.count_user_input("Hi");
    let done_verb = app.status().unwrap().done_verb;
    app.push_chunk("half a rep");
    let tally = app.status().unwrap().tokens;
    let summary = interrupted_receipt(&mut app, 8).expect("a kept turn keeps its receipt");
    assert_eq!(summary.verb, done_verb, "the verb the line wore");
    assert_eq!(summary.secs, 8, "the boundary-supplied duration");
    assert_eq!(summary.timestamp, STAMP, "stamped like every recorded item");
    assert_eq!(summary.tokens, 0, "no usage frame reported anything");
    assert_eq!(
        summary.estimated, tally,
        "the line's whole tally, every token of it the app's estimate"
    );
    assert!(!app.turn_active(), "the live status still clears");
}

#[test]
fn the_interrupted_receipt_is_built_not_recorded() {
    // The take_turn_summary split: the boundary records the receipt only once
    // the background completions held during the turn have settled, so they
    // land above it the way they do above a finished turn's summary.
    let mut app = App::new();
    app.begin_stream();
    app.push_chunk("text");
    let summary = interrupted_receipt(&mut app, 3).expect("a receipt");
    assert!(
        !app.history
            .iter()
            .any(|item| matches!(item, HistoryItem::Summary(_))),
        "interrupt_turn records the notice, not the receipt"
    );
    app.record_turn_summary(summary.clone());
    assert!(
        matches!(
            app.history.as_slice(),
            [
                HistoryItem::Message(partial),
                HistoryItem::Message(notice),
                HistoryItem::Summary(closing),
            ] if partial.role == Role::Assistant
                && notice.text == INTERRUPT_NOTICE
                && *closing == summary
        ),
        "the partial, the notice, then the receipt closing the turn: {:?}",
        app.history
    );
}

#[test]
fn the_interrupted_receipt_keeps_reported_usage_apart_from_the_estimate() {
    // A round finished — its frame snapped the tally to the provider's own
    // number — and the next one streamed until the Esc. That round never
    // reports, so its share can only be the estimate: the receipt keeps the
    // provider's tokens as they were and carries the rest as `estimated`,
    // its cache halves the frame's alone (docs/llm/prompt-caching.md).
    let mut app = App::new();
    app.begin_stream();
    app.apply_usage(&crate::stream::TokenUsage {
        input: 20_000,
        output: 300,
        cached: 8_000,
        cache_write: 1_200,
        ..crate::stream::TokenUsage::default()
    });
    app.push_chunk("the next round's half a reply");
    let tally = app.status().unwrap().tokens;
    let summary = interrupted_receipt(&mut app, 41).expect("a receipt");
    assert_eq!(summary.tokens, 20_300, "what the frame reported");
    assert!(summary.estimated > 0, "the cut round streamed");
    assert_eq!(
        summary.tokens + summary.estimated,
        tally,
        "the two halves add up to the line's tally"
    );
    assert_eq!((summary.cached, summary.cache_write), (8_000, 1_200));
}

#[test]
fn an_interrupt_with_nothing_streamed_since_the_frame_estimates_nothing() {
    // Esc while a lone call runs, after its round's frame snapped the tally:
    // every token on the receipt is the provider's own. Taking the receipt
    // after the call resolved would have counted the `Interrupted by user`
    // answer it charges — the next request's upload, not this turn's.
    let mut app = App::new();
    app.begin_stream();
    app.push_chunk("let me run it");
    app.flush_streaming_segment();
    app.apply_usage(&usage_of(12_000, 150));
    app.start_tool("Bash", "sleep 100", None);
    let summary = interrupted_receipt(&mut app, 30).expect("a receipt");
    assert_eq!((summary.tokens, summary.estimated), (12_150, 0));
}

#[test]
fn the_interrupted_receipt_names_the_verb_the_last_frame_drew() {
    // The finished turn's rule: the boundary's clock may be past a rotation
    // no frame drew, and the receipt still names the verb on screen.
    let mut app = App::new();
    app.begin_stream();
    app.push_chunk("text");
    verbs_at(&mut app, Duration::from_millis(29_990));
    let summary = interrupted_receipt(&mut app, 30).expect("a receipt");
    assert_eq!(
        summary.verb, STATUS_VERBS[0].done,
        "the line never showed the second verb"
    );
    assert_eq!(summary.secs, 30, "the time is still the turn's own");
}

#[test]
fn the_interrupted_receipt_counts_the_shells_still_running() {
    let mut app = app_with_shells(&["a", "b"]);
    app.begin_stream();
    app.push_chunk("text");
    let summary = interrupted_receipt(&mut app, 5).expect("a receipt");
    assert_eq!(
        summary.shells, 2,
        "Hatched for 5s · … · 2 shells still running"
    );
}

#[test]
fn a_finished_turn_estimates_nothing() {
    // The receipt that is never a guess (docs/llm/prompt-caching.md): a finished
    // turn's tokens are the frames' alone — bare when none came — so it has
    // no estimated share whatever its live tally said.
    let mut app = App::new();
    app.begin_stream();
    app.push_chunk("a reply");
    app.finish_stream();
    assert_eq!(app.end_turn(4).expect("a summary").estimated, 0);
}

#[test]
fn interrupt_turn_when_idle_returns_none_and_records_nothing() {
    let mut app = App::new();
    assert!(app.interrupt_turn(0).is_none());
    assert!(app.history.is_empty());
}

#[test]
fn interrupt_turn_stamps_the_records_with_the_clock() {
    let mut app = App::new();
    app.set_clock(|| "03:20 AM".to_string());
    app.begin_stream();
    app.push_chunk("partial");
    app.interrupt_turn(0).expect("a turn was active");
    assert_eq!(message_at(&app, 0).timestamp, "03:20 AM");
    assert_eq!(message_at(&app, 1).timestamp, "03:20 AM");
}

#[test]
fn flush_streaming_segment_records_text_and_reopens_an_empty_buffer() {
    let mut app = App::new();
    app.begin_stream();
    app.push_chunk("before the tool");
    let flushed = app.flush_streaming_segment().expect("buffered text");
    assert_eq!(flushed, "before the tool");
    // The stream stays open with a fresh empty buffer for the next segment.
    assert!(app.is_streaming());
    assert_eq!(app.streaming_text(), Some(""));
    assert_eq!(
        app.history.last(),
        Some(&HistoryItem::Message(Message {
            role: Role::Assistant,
            text: "before the tool".to_string(),
            timestamp: String::new(),
            images: Vec::new(),
            queued: false,
            answering: Vec::new(),
        }))
    );
}

#[test]
fn flush_streaming_segment_with_an_empty_buffer_records_nothing() {
    let mut app = App::new();
    app.begin_stream(); // empty buffer
    assert!(app.flush_streaming_segment().is_none());
    assert!(app.history.is_empty(), "nothing buffered, nothing recorded");
    assert!(app.is_streaming(), "the stream stays open");
}

#[test]
fn flush_streaming_segment_when_idle_returns_none() {
    let mut app = App::new();
    assert!(app.flush_streaming_segment().is_none());
}

#[test]
fn finish_stream_with_an_empty_final_segment_records_nothing() {
    // A turn that ends right after a tool call (no trailing text) must not
    // leave a phantom empty assistant message behind.
    let mut app = App::new();
    app.begin_stream();
    assert!(app.finish_stream().is_none());
    assert!(app.history.is_empty());
    assert!(!app.is_streaming());
}

#[test]
fn a_turn_interleaves_text_and_a_tool_call_in_order() {
    // text → tool → text, the way the dummy backend streams it. History must
    // hold the two assistant segments with the tool between them, in order.
    let mut app = App::new();
    app.begin_stream();
    app.push_chunk("let me check");
    app.flush_streaming_segment(); // text before the tool becomes its own message
    app.start_tool("Bash", "ls", None);
    app.end_tool("a\nb", true);
    app.push_chunk("all done");
    app.finish_stream();

    match app.history.as_slice() {
        [
            HistoryItem::Message(first),
            HistoryItem::Tool(tool),
            HistoryItem::Message(last),
        ] => {
            assert_eq!(first.text, "let me check");
            assert_eq!(first.role, Role::Assistant);
            assert_eq!(tool.name, "Bash");
            assert_eq!(tool.status, ToolStatus::Ok);
            assert_eq!(last.text, "all done");
        }
        other => panic!("unexpected interleaving: {other:?}"),
    }
}

#[test]
fn tab_follow_ups_drain_one_turn_at_a_time() {
    // Each batch is its own turn: drain yields the reclaimed messages first
    // (they belonged to the turn that just ended), then the Tab follow-up —
    // sequential turns, not one merged blob.
    let mut app = App::new();
    app.begin_stream();
    app.input = TextArea::from_text("later");
    app.on_key(key(KeyCode::Tab));
    app.input = TextArea::from_text("first");
    app.on_key(key(KeyCode::Enter));
    app.reclaim_steered();
    assert_eq!(
        app.drain_next_batch(),
        Some(batch(&["first"])),
        "the first queue goes first"
    );
    assert_eq!(
        app.drain_next_batch(),
        Some(batch(&["later"])),
        "the Tab follow-up next"
    );
    assert!(app.drain_next_batch().is_none());
}

#[test]
fn tab_on_an_empty_composer_mid_turn_is_a_no_op() {
    let mut app = App::new();
    app.begin_stream();
    assert_eq!(app.on_key(key(KeyCode::Tab)), Action::None);
    assert!(
        app.queued.is_empty(),
        "nothing to queue from an empty composer"
    );
}

#[test]
fn esc_is_sticky_typing_within_the_same_token_does_not_reopen() {
    let mut app = App::new();
    type_str(&mut app, "/he");
    app.on_key(key(KeyCode::Esc)); // dismiss
    assert!(app.command_menu.is_none());
    app.on_key(key(KeyCode::Char('l'))); // still within "/hel"
    assert!(
        app.command_menu.is_none(),
        "stays dismissed while editing the same token"
    );
}

#[test]
fn clear_mid_turn_wipes_the_streaming_state_and_records_nothing() {
    // `/clear` during a turn is a kill: the loop cancels + reaps the
    // backend (main.rs); the app side must leave no trace of the
    // half-done turn — no partial, no running tool, no live status, no
    // interrupt notice — or the fresh slate isn't fresh.
    let mut app = App::new();
    app.record_user_message("old message");
    app.begin_stream();
    app.push_chunk("half a rep");
    app.start_tool("read_file", "src/app.rs", None);
    type_str(&mut app, "/clear");
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::Clear);
    assert!(app.history.is_empty(), "no partial/notice/summary recorded");
    assert!(!app.is_streaming(), "the streaming buffer was dropped");
    assert!(!app.turn_active(), "the live status cleared");
    assert!(app.current_tool().is_none(), "the running tool was dropped");
}

#[test]
fn esc_undo_of_an_init_turn_restores_the_command_not_the_prompt() {
    // Esc in the pre-stream window undoes the submission into the
    // composer (docs/input/interrupt.md). For an /init turn the user typed
    // "/init", not the canned prompt — flooding the composer with
    // text the user never held (which a follow-up Ctrl+C would then
    // record into ↑ recall) breaks the no-recall guarantee, so the undo
    // restores the command itself, palette reopened: the exact
    // pre-submit state.
    let mut app = App::new();
    type_str(&mut app, "/init");
    let Action::Submit(text) = app.on_key(key(KeyCode::Enter)) else {
        panic!("idle /init submits");
    };
    app.record_user_message(&text); // mirror start_turn's recording
    app.begin_stream();
    assert_eq!(app.interrupt_turn(0), Some(InterruptedTurn::Undone));
    assert_eq!(app.input.text(), "/init", "the command, not the prompt");
    assert!(
        app.command_menu.is_some(),
        "the palette reopens on the recalled command"
    );
    assert!(app.history.is_empty(), "the submission rolled back");
}

#[test]
fn init_mid_turn_tab_is_rejected_like_enter() {
    // Tab is the palette's other accept key, and mid-turn it is also the
    // queue-as-new-batch key — the menu_open arm must keep winning, or
    // Tab on "/init" would silently queue the literal text as a message
    // for the model. Both accept keys reject with the busy toast.
    let mut app = App::new();
    app.record_user_message("hello");
    app.begin_stream();
    type_str(&mut app, "/init");
    assert_eq!(
        app.on_key(key(KeyCode::Tab)),
        Action::Toast(INIT_BUSY_NOTICE.to_string()),
    );
    assert!(
        app.queued.is_empty(),
        "the literal \"/init\" was not queued as a message"
    );
}

#[test]
fn init_mid_turn_is_rejected_with_a_toast() {
    // Codex's available_during_task is false for /init — submitting would
    // race the running stream with a second turn. Ours rejects with the
    // /compact toast pattern; the running turn is untouched.
    let mut app = App::new();
    app.record_user_message("hello");
    app.begin_stream();
    type_str(&mut app, "/init");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::Toast(INIT_BUSY_NOTICE.to_string()),
    );
    assert!(app.turn_active(), "the running turn is untouched");
}

#[test]
fn apply_usage_tracks_the_context_size_from_the_usage_frame() {
    // The round's `input` is the whole re-sent context, counted by the
    // provider — the gauge's reading until something joins it
    // (docs/context/token-estimate.md).
    let mut app = App::new();
    app.record_user_message("hello");
    app.begin_stream();
    app.apply_usage(&usage_of(5_000, 200));
    assert_eq!(app.context_used(), 5_000);
}

#[test]
fn a_turn_with_no_usage_frame_estimates_the_context_at_turn_end() {
    // The dummy sends no usage — the estimate stands in so the gauge (and
    // the auto trigger) still work offline.
    let mut app = App::new();
    app.record_user_message("hello there");
    app.begin_stream();
    app.push_chunk("a reply");
    app.finish_stream();
    app.end_turn(1);
    assert!(app.context_used() > 0);
}

#[test]
fn the_context_estimate_counts_the_user_instructions() {
    // The instructions ride every request, so the footer gauge's offline
    // estimate must count them like the system prompt.
    let run_turn = |instructions: Option<&str>| {
        let mut app = App::new();
        app.set_user_instructions(instructions.map(str::to_string));
        app.record_user_message("hello there");
        app.begin_stream();
        app.push_chunk("a reply");
        app.finish_stream();
        app.end_turn(1);
        app.context_used()
    };
    let without = run_turn(None);
    let with = run_turn(Some("a long AGENTS.md contributor guide to count"));
    assert!(with > without, "{with} vs {without}");
}

#[test]
fn last_assistant_text_returns_the_last_assistant_message() {
    let mut app = App::new();
    app.record_user_message("q1");
    app.begin_stream();
    app.push_chunk("first answer");
    app.finish_stream();
    app.record_user_message("q2");
    app.begin_stream();
    app.push_chunk("second answer");
    app.finish_stream();
    assert_eq!(app.last_assistant_text().as_deref(), Some("second answer"));
}

#[test]
fn last_assistant_text_skips_trailing_non_assistant_items() {
    // A later user message, tool call, or system notice must not shadow the
    // last *assistant* message — `/copy` copies the model's last response.
    let mut app = App::new();
    app.begin_stream();
    app.push_chunk("the answer");
    app.finish_stream();
    app.start_tool("Read", "f", None);
    app.end_tool("out", true);
    app.record_user_message("a follow-up");
    app.record_system_message("a notice");
    assert_eq!(app.last_assistant_text().as_deref(), Some("the answer"));
}

#[test]
fn a_message_sent_from_the_middle_of_a_turn_is_the_last_one_to_copy() {
    // It is on screen as a reply (docs/llm/persistent-mode.md *Telling the
    // user*), whatever was done since.
    use crate::llm::send_message::SEND_MESSAGE_TOOL_DISPLAY;
    let mut app = App::new();
    app.begin_stream();
    app.push_chunk("Watching it.");
    app.flush_streaming_segment();
    app.start_tool(SEND_MESSAGE_TOOL_DISPLAY, "**Publish?**", None);
    assert_eq!(app.last_assistant_text().as_deref(), Some("Watching it."));
    assert_eq!(app.tool_queue()[0].sent_message(), None, "it is being sent");
    // It is on screen from here, whatever a hook has to say about it first.
    app.push_tool_screen("**Publish?**\n\nAll green.", "");
    let running = &app.tool_queue()[0];
    assert_eq!(running.status, ToolStatus::Running);
    assert_eq!(
        running.sent_message(),
        Some("**Publish?**\n\nAll green."),
        "{running:?}"
    );
    app.answer_tool("**Publish?**\n\nAll green.", r#"{"accepted":true}"#);
    app.start_tool("Sleep", "10m", None);
    app.end_tool("Slept 10m", true);
    let sent = Some("**Publish?**\n\nAll green.");
    assert_eq!(app.last_assistant_text().as_deref(), sent);
    // One that was refused said nothing to anyone.
    app.start_tool(SEND_MESSAGE_TOOL_DISPLAY, "", None);
    app.end_tool("message must not be empty", false);
    assert_eq!(app.last_assistant_text().as_deref(), sent);
}

#[test]
fn esc_leaves_a_message_that_was_sent_as_it_was_read() {
    // A `PostToolUse` hook is told of it before its call settles
    // (docs/llm/persistent-mode.md *Telling the user*), and the user can stop
    // the turn meanwhile, or send it on its way with an answer.
    use crate::llm::send_message::SEND_MESSAGE_TOOL_DISPLAY;
    let interrupted = |sent: bool| {
        let mut app = App::new();
        app.begin_stream();
        app.start_tool(SEND_MESSAGE_TOOL_DISPLAY, "Publish?", None);
        if sent {
            app.push_tool_screen("Publish?", "");
        }
        match app.interrupt_turn(3) {
            Some(InterruptedTurn::Kept { mut tools, .. }) => tools.remove(0),
            other => panic!("{other:?}"),
        }
    };
    let tool = interrupted(true);
    assert_eq!(tool.sent_message(), Some("Publish?"), "{tool:?}");
    assert_eq!(tool.context_text(), r#"{"accepted":true}"#);
    assert_eq!(tool.run.error_kind, None, "{tool:?}");
    // One that had yet to go out never did.
    let tool = interrupted(false);
    assert_eq!(tool.sent_message(), None);
    assert_eq!(tool.output, INTERRUPT_TOOL_OUTPUT);
}

#[test]
fn a_message_held_for_the_next_turn_crosses_with_the_last_ones_as_well() {
    // One with a picture, or held back with Tab, never goes to the turn: the
    // next opens on it, right behind a question its author had yet to see.
    use crate::llm::send_message::SEND_MESSAGE_TOOL_DISPLAY;
    let mut app = App::new();
    app.begin_stream();
    for text in ["yes, like that", "and the docs"] {
        if text == "and the docs" {
            app.start_tool(SEND_MESSAGE_TOOL_DISPLAY, "Publish?", None);
            app.push_tool_screen("Publish?", "");
            app.answer_tool("Publish?", r#"{"accepted":true}"#);
        }
        type_str(&mut app, text);
        app.on_key(key(KeyCode::Tab));
    }
    let crossed: Vec<bool> = std::iter::from_fn(|| app.drain_next_batch())
        .map(|turn| match turn {
            QueuedTurn::Messages { messages, .. } => messages[0].crossed,
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(crossed, [true, false]);
}

#[test]
fn a_turn_says_which_of_what_it_opens_on_crossed_with_the_last_ones_message() {
    // Stopped with a question just asked, the turn leaves what waited to the
    // next, and the model would take what was sent before the question for the
    // answer (docs/llm/persistent-mode.md *Telling the user*).
    use crate::llm::send_message::{SEND_MESSAGE_TOOL_DISPLAY, SENT};
    let opens_on = |before: &[&str], under: &[&str]| {
        let mut app = App::new();
        app.begin_stream();
        let mut left = Vec::new();
        for (texts, crossed) in [(before, true), (under, false)] {
            for text in texts {
                type_str(&mut app, text);
                let Action::Steer(mut sent) = app.on_key(key(KeyCode::Enter)) else {
                    panic!("{text:?} goes to the turn")
                };
                sent.crossed = crossed;
                left.push(sent);
            }
            if crossed {
                app.start_tool(SEND_MESSAGE_TOOL_DISPLAY, "Publish?", None);
                app.push_tool_screen("Publish?", "");
            }
        }
        match app.interrupt_turn(3) {
            Some(InterruptedTurn::Kept { tools, .. }) => assert_eq!(tools[0].context_text(), SENT),
            other => panic!("{other:?}"),
        }
        app.mark_crossed(&left);
        app.reclaim_steered();
        let Some(QueuedTurn::Messages { messages, .. }) = app.drain_next_batch() else {
            panic!("they go out next")
        };
        let before = app.history.len();
        app.note_crossed(&messages);
        let notes: Vec<String> = app.history[before..]
            .iter()
            .map(|item| match item {
                HistoryItem::HookNote(note) => note.text.clone(),
                other => panic!("{other:?}"),
            })
            .collect();
        // Undone, it takes the note back with it.
        app.record_queued_message("yes", Vec::new(), Vec::new());
        app.begin_stream();
        assert_eq!(app.interrupt_turn(0), Some(InterruptedTurn::Undone));
        assert_eq!(app.history.len(), before);
        notes
    };
    assert!(opens_on(&[], &["yes", "go on then"]).is_empty());
    let one = opens_on(&["and the docs"], &["yes", "go on then"]);
    assert_eq!(one.len(), 1, "{one:?}");
    let said = "The user wrote their next message before they saw the last one you sent them.";
    assert!(one[0].contains(said), "{one:?}");
    let two = opens_on(&["and the docs", "and hurry"], &[]);
    let said = "The user wrote their next 2 messages before they saw the last one you sent them.";
    assert!(two[0].contains(said), "{two:?}");
}

#[test]
fn enter_runs_copy_returning_the_last_assistant_text() {
    let mut app = App::new();
    app.begin_stream();
    app.push_chunk("copy this answer");
    app.finish_stream();
    type_str(&mut app, "/copy");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::Copy("copy this answer".to_string())
    );
    assert!(app.input.is_empty(), "the command was consumed");
    assert!(app.command_menu.is_none());
}

#[test]
fn copy_with_no_assistant_message_is_a_toast() {
    // Nothing to copy is the `/export` and `/compact` empty case — a soft
    // rejection the user needn't keep, so the same plain info toast rather
    // than a red failure (docs/screen/toast.md).
    let mut app = App::new();
    app.record_user_message("just me");
    type_str(&mut app, "/copy");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::Toast(COPY_EMPTY_NOTICE.to_string())
    );
    assert!(app.input.is_empty(), "the /copy token was consumed");
}

#[test]
fn copy_dispatches_mid_turn_instead_of_queuing() {
    // `/copy` is available during a task (codex): the palette's Enter wins
    // over the mid-turn queue, copying the last *completed* answer (not the
    // streaming buffer).
    let mut app = App::new();
    app.begin_stream();
    app.push_chunk("earlier answer");
    app.finish_stream();
    app.begin_stream();
    app.push_chunk("streaming, not yet recorded");
    type_str(&mut app, "/copy");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::Copy("earlier answer".to_string()),
        "the palette runs /copy mid-turn rather than queuing it"
    );
    assert!(app.queued.is_empty(), "nothing was queued");
}

// --- live status indicator (see docs/screen/status-indicator.md) ---

#[test]
fn idle_has_no_status_and_begin_stream_starts_one() {
    let mut app = App::new();
    assert!(!app.turn_active(), "no turn in flight when idle");
    assert!(app.status().is_none());
    app.begin_stream();
    assert!(app.turn_active(), "a turn is in flight while streaming");
    let status = app.status().expect("a status once streaming");
    assert!(
        STATUS_VERBS.iter().any(|verb| verb.working == status.verb),
        "a working verb is chosen: {:?}",
        status.verb
    );
    assert_eq!(status.tokens, 0, "no tokens counted yet (the '0s' state)");
    assert_eq!(status.arrow, TokenArrow::Down);
    assert_eq!(status.thinking, None, "not thinking yet");
}

#[test]
fn every_status_verb_pairs_with_its_own_past_tense() {
    // The summary reads the entry the line wore, so an entry's two forms
    // must be one verb — a table edit can never leave `Brewing…` settling
    // as `Cooked for 12s` — and no verb repeats in either form, or a
    // rotation could show the same word twice running
    // (docs/screen/status-indicator.md). The table opens on `Hatching` — the
    // default mascot is a crested hatchling — where an unseeded walk (every
    // unit test) and the smoke suite's pinned one start; a real session
    // starts wherever the boundary's random pick puts it.
    assert_eq!(
        STATUS_VERBS[0],
        StatusVerb {
            working: "Hatching",
            done: "Hatched",
        }
    );
    for (i, verb) in STATUS_VERBS.iter().enumerate() {
        let stem = verb.working.strip_suffix("ing").expect("a live -ing form");
        assert!(
            verb.done.starts_with(stem) && verb.done.ends_with("ed"),
            "{verb:?} pairs one verb with its own past tense"
        );
        assert!(
            STATUS_VERBS[i + 1..]
                .iter()
                .all(|other| other.working != verb.working && other.done != verb.done),
            "{verb:?} appears once"
        );
    }
}

#[test]
fn a_seeded_session_opens_its_first_turn_on_the_seeded_verb() {
    // The boundary picks the session's first verb at random
    // (docs/screen/status-indicator.md *The verb catalog*), so no two launches need
    // open on the same word; the walk goes on from it exactly as before,
    // the next turn one verb further.
    let mut app = App::new();
    app.seed_status_verbs(17);
    app.begin_stream();
    assert_eq!(app.status().unwrap().verb, STATUS_VERBS[17].working);
    app.finish_stream();
    app.end_turn(1);
    app.begin_stream();
    assert_eq!(app.status().unwrap().verb, STATUS_VERBS[18].working);
}

#[test]
fn a_seed_past_the_table_wraps_into_it() {
    let mut app = App::new();
    app.seed_status_verbs(STATUS_VERBS.len() + 3);
    assert_eq!(app.first_status_verb(), 3);
    app.begin_stream();
    assert_eq!(app.status().unwrap().verb, STATUS_VERBS[3].working);
}

#[test]
fn the_opening_verb_is_the_pinned_one_else_the_entropys_pick() {
    // `ALTER_ZERO_FIRST_VERB` names the live form (any case, spaces
    // trimmed) for a run that must know each turn's word — the smoke suite;
    // a name the table does not hold is no pin at all.
    let brewing = STATUS_VERBS
        .iter()
        .position(|verb| verb.working == "Brewing")
        .expect("Brewing is in the table");
    assert_eq!(StatusVerb::opening_index(Some("Brewing"), 5), brewing);
    assert_eq!(StatusVerb::opening_index(Some(" brewing "), 5), brewing);
    assert_eq!(StatusVerb::opening_index(Some("Generating"), 5), 5);
    assert_eq!(StatusVerb::opening_index(Some(""), 5), 5);
    assert_eq!(StatusVerb::opening_index(None, 5), 5);
    // The pick spans the whole table and never overflows.
    let len = STATUS_VERBS.len();
    let picks: std::collections::HashSet<usize> = (0..2 * len as u64)
        .map(|entropy| StatusVerb::opening_index(None, entropy))
        .collect();
    assert_eq!(picks.len(), len, "every verb can open a session");
    assert!(StatusVerb::opening_index(None, u64::MAX) < len);
}

#[test]
fn no_status_verb_is_a_generic_process_word() {
    // The line's word is there to give the wait some character, so it is
    // never a word any program's progress line could print — the table once
    // opened `Working…`, `Generating…`, and read `Computing…` and
    // `Synthesizing…` further down (docs/screen/status-indicator.md *The verb
    // catalog*). What the turn is actually doing is said elsewhere on the
    // strip: a tool cell, the `● Thinking…` block, a task's activeForm.
    const GENERIC: &[&str] = &[
        "Working",
        "Generating",
        "Processing",
        "Computing",
        "Calculating",
        "Synthesizing",
        "Thinking",
        "Reasoning",
        "Loading",
        "Running",
        "Executing",
        "Creating",
        "Doing",
        "Analyzing",
        "Preparing",
        "Responding",
        "Compiling",
    ];
    for verb in STATUS_VERBS {
        assert!(
            !GENERIC.contains(&verb.working),
            "{verb:?} is a generic process word"
        );
    }
}

#[test]
fn the_line_never_repeats_a_verb_inside_half_an_hour() {
    // One verb per VERB_ROTATION, so the table's length is how long a single
    // turn runs before the line comes back round to a word it already wore —
    // half an hour, long enough for a sizeable agentic task, where the old
    // ten-entry table lapped every five minutes.
    let lap = VERB_ROTATION * u32::try_from(STATUS_VERBS.len()).expect("a short table");
    assert!(
        lap >= Duration::from_secs(30 * 60),
        "the walk laps after {lap:?}"
    );
}

#[test]
fn the_smoke_scripts_summary_patterns_follow_the_verb_table() {
    // The smoke scripts wait for "a turn settled" on one pattern naming every
    // past tense — a turn that runs past 30 s ends on a later verb than it
    // opened on — and the phases that tell turns apart on one screen name
    // each turn's own verb. A verb added, dropped or reordered here but not
    // there would time a phase out, or settle it on the wrong turn, so every
    // copy is pinned to the table. Each opens on the summary's own mark, so a
    // phase that anchors on the start of the row still can.
    let past: Vec<&str> = STATUS_VERBS.iter().map(|verb| verb.done).collect();
    let pattern = format!("SUMMARY_RE='✻ ({}) for [0-9]'", past.join("|"));
    let mut required: Vec<(&str, String)> = [
        "scripts/smoke/lib.sh",
        "scripts/live_smoke.sh",
        "scripts/cursor_hide_check.sh",
        "scripts/paste_mem.sh",
    ]
    .into_iter()
    .map(|script| (script, pattern.clone()))
    .collect();
    for (turn, done) in past.iter().take(3).enumerate() {
        required.push((
            "scripts/smoke/lib.sh",
            format!("SUMMARY_TURN{}=\"✻ {done} for\"", turn + 1),
        ));
    }
    // The live verb a launch's first turn — and an agent's, and the
    // /spinner preview — opens on, for the phases that find the status line
    // by its word rather than by its `esc to interrupt`.
    required.push((
        "scripts/smoke/lib.sh",
        format!("VERB_TURN1=\"{}\"", STATUS_VERBS[0].working),
    ));
    // A real session opens on a random verb, so all of the above holds only
    // because the suite pins the first one to VERB_TURN1.
    required.push((
        "scripts/smoke/lib.sh",
        "export ALTER_ZERO_FIRST_VERB=\"$VERB_TURN1\"".to_string(),
    ));
    for (script, line) in required {
        let path = format!("{}/{script}", env!("CARGO_MANIFEST_DIR"));
        let text = std::fs::read_to_string(&path).expect("the script exists");
        assert!(
            text.lines().any(|candidate| candidate.trim_start() == line),
            "{script} must define {line}"
        );
    }
}

#[test]
fn the_summary_is_the_past_tense_of_the_verb_the_line_wore() {
    // Consistency, not a second roll of the dice: a line that said
    // `Working…` settles as `Worked for …`, and so on down the table, one
    // short turn per verb (docs/screen/status-indicator.md).
    let mut app = App::new();
    for verb in STATUS_VERBS {
        app.begin_stream();
        assert_eq!(app.status().unwrap().verb, verb.working);
        app.push_chunk("a reply");
        app.finish_stream();
        let summary = app.end_turn(12).expect("a turn was active");
        assert_eq!(summary.verb, verb.done, "the past tense of {verb:?}");
    }
}

#[test]
fn the_per_turn_verb_changes_from_one_turn_to_the_next() {
    // Deterministic but varied: consecutive turns pick the next verb in the
    // registry, so the demo isn't monotonous.
    let mut app = App::new();
    app.begin_stream();
    let first = app.status().unwrap().verb;
    app.finish_stream();
    app.end_turn(1);
    app.begin_stream();
    let second = app.status().unwrap().verb;
    assert_ne!(first, second, "the next turn picks a different verb");
    assert_eq!(first, STATUS_VERBS[0].working);
    assert_eq!(second, STATUS_VERBS[1].working);
}

/// Inject `elapsed` the way the boundary does before every draw, and read the
/// verb pair the line then wears.
fn verbs_at(app: &mut App, elapsed: Duration) -> (&'static str, &'static str) {
    app.set_status_times(elapsed, None);
    let status = app.status().expect("a turn in flight");
    (status.verb, status.done_verb)
}

#[test]
fn the_status_verb_moves_on_every_thirty_seconds() {
    // The turn's own clock rotates the line: a quick turn keeps one verb, a
    // long one gets a fresh word each half minute (docs/screen/status-indicator.md).
    let mut app = App::new();
    app.begin_stream();
    let pair = |i: usize| (STATUS_VERBS[i].working, STATUS_VERBS[i].done);
    assert_eq!(
        verbs_at(&mut app, Duration::from_millis(29_999)),
        pair(0),
        "the opening verb holds for the whole first half minute"
    );
    assert_eq!(verbs_at(&mut app, Duration::from_secs(30)), pair(1));
    assert_eq!(verbs_at(&mut app, Duration::from_secs(65)), pair(2));
}

#[test]
fn the_rotation_wraps_around_the_table() {
    let mut app = App::new();
    app.begin_stream();
    let lap = VERB_ROTATION * u32::try_from(STATUS_VERBS.len()).expect("a short table");
    assert_eq!(verbs_at(&mut app, lap).0, STATUS_VERBS[0].working);
    assert_eq!(
        verbs_at(&mut app, lap + VERB_ROTATION).0,
        STATUS_VERBS[1].working
    );
}

#[test]
fn the_summary_follows_the_verb_the_line_rotated_to() {
    let mut app = App::new();
    app.begin_stream();
    verbs_at(&mut app, Duration::from_secs(45));
    app.finish_stream();
    let summary = app.end_turn(45).expect("a turn was active");
    assert_eq!(
        summary.verb, STATUS_VERBS[1].done,
        "the line last wore the second verb"
    );
}

#[test]
fn the_summary_names_the_verb_the_last_frame_drew() {
    // The boundary's end-of-turn clock can pass a rotation that no frame
    // drew; the summary still names what was on screen.
    let mut app = App::new();
    app.begin_stream();
    verbs_at(&mut app, Duration::from_millis(29_990));
    app.finish_stream();
    let summary = app.end_turn(30).expect("a turn was active");
    assert_eq!(
        summary.verb, STATUS_VERBS[0].done,
        "the line never showed the second verb"
    );
    assert_eq!(summary.secs, 30, "the time is still the turn's own");
}

#[test]
fn the_next_turn_opens_on_the_verb_after_the_last_one_shown() {
    // A turn that rotated to the second verb hands the next one the third —
    // never the verb the summary above it just named.
    let mut app = App::new();
    app.begin_stream();
    verbs_at(&mut app, Duration::from_secs(45));
    app.finish_stream();
    app.end_turn(45);
    app.begin_stream();
    assert_eq!(app.status().unwrap().verb, STATUS_VERBS[2].working);
}

#[test]
fn an_interrupted_turn_hands_on_its_last_verb_too() {
    // The walk moves when the line does, not at whichever turn end runs —
    // and the interrupted turn's receipt names the verb it moved to, as a
    // finished turn's summary does.
    let mut app = App::new();
    app.begin_stream();
    app.push_chunk("partial");
    verbs_at(&mut app, Duration::from_secs(31));
    let summary = interrupted_receipt(&mut app, 31).expect("a receipt");
    assert_eq!(
        summary.verb, STATUS_VERBS[1].done,
        "the line last wore the second verb"
    );
    app.begin_stream();
    assert_eq!(app.status().unwrap().verb, STATUS_VERBS[2].working);
}

#[test]
fn fixed_verb_turns_never_rotate_nor_move_the_walk() {
    // `Running…` and `Compacting…` name an operation, not a mood: the clock
    // never moves them on, and they leave the walk where the last AI turn
    // left it.
    let mut app = App::new();
    app.begin_shell("sleep 95");
    assert_eq!(verbs_at(&mut app, Duration::from_secs(95)).0, SHELL_VERB);
    app.end_tool("", true);
    app.finish_stream();
    app.end_turn(95);
    app.begin_compact(false);
    assert_eq!(verbs_at(&mut app, Duration::from_secs(95)).0, COMPACT_VERB);
    app.finish_compact(95);
    app.begin_stream();
    assert_eq!(app.status().unwrap().verb, STATUS_VERBS[0].working);
}

#[test]
fn push_chunk_grows_the_token_tally_pointing_down() {
    let mut app = App::new();
    app.begin_stream();
    app.push_chunk("some words here");
    let before = app.status().unwrap().tokens;
    assert!(before > 0, "streamed text counts tokens");
    assert_eq!(app.status().unwrap().arrow, TokenArrow::Down);
    app.push_chunk(" and more");
    assert!(
        app.status().unwrap().tokens > before,
        "the tally only grows"
    );
}

#[test]
fn count_user_input_adds_tokens_pointing_the_arrow_up() {
    // The user's just-sent message is counted into the tally as uploaded
    // input (arrow ↑), so the status shows `↑ N tokens` while the model
    // spins up before its first chunk.
    let mut app = App::new();
    app.begin_stream();
    app.count_user_input("a user message worth several tokens");
    let status = app.status().unwrap();
    assert!(status.tokens > 0, "the user message is counted");
    assert_eq!(status.arrow, TokenArrow::Up, "uploaded input → ↑");
}

#[test]
fn count_user_input_is_a_noop_when_no_turn_is_active() {
    let mut app = App::new();
    app.count_user_input("nothing is streaming yet");
    assert!(app.status.is_none(), "no status to count into");
}

#[test]
fn the_first_chunk_flips_the_arrow_back_down_after_the_user_input() {
    let mut app = App::new();
    app.begin_stream();
    app.count_user_input("hello");
    let input_tokens = app.status().unwrap().tokens;
    assert_eq!(app.status().unwrap().arrow, TokenArrow::Up);
    app.push_chunk("hi there");
    let status = app.status().unwrap();
    assert_eq!(status.arrow, TokenArrow::Down, "streaming output → ↓");
    assert!(
        status.tokens > input_tokens,
        "the reply's tokens add on top of the counted input"
    );
}

#[test]
fn a_tool_adds_to_the_tally_and_flips_the_arrow_up_without_resetting() {
    // "dont reset the existing token count from response count just add and
    // use up arrow" — the tool's output is *added* to the running total.
    let mut app = App::new();
    app.begin_stream();
    app.push_chunk("the streamed reply so far");
    let after_text = app.status().unwrap().tokens;
    app.start_tool("Read", "f", None);
    app.end_tool("a multi line\ntool output blob", true);
    let status = app.status().unwrap();
    assert!(
        status.tokens > after_text,
        "the tool's output is added on top: {} !> {after_text}",
        status.tokens
    );
    assert_eq!(status.arrow, TokenArrow::Up, "arrow flips up after a tool");
}

#[test]
fn streaming_again_after_a_tool_points_the_arrow_back_down() {
    let mut app = App::new();
    app.begin_stream();
    app.start_tool("Read", "f", None);
    app.end_tool("out", true);
    assert_eq!(app.status().unwrap().arrow, TokenArrow::Up);
    app.push_chunk("more reply text");
    assert_eq!(
        app.status().unwrap().arrow,
        TokenArrow::Down,
        "resuming the reply points the arrow back down"
    );
}

#[test]
fn thinking_chunks_grow_the_tally_pointing_down_without_touching_the_reply() {
    // Reasoning deltas count into the live tally like reply text (they are
    // streamed output, so ↓ — even right after a tool's ↑), but the text
    // itself is opaque: it never reaches the reply buffer.
    let mut app = App::new();
    app.begin_stream();
    app.push_chunk("reply so far ");
    app.start_tool("Read", "f", None);
    app.end_tool("out", true);
    let before = app.status().unwrap().tokens;
    assert_eq!(app.status().unwrap().arrow, TokenArrow::Up);
    app.push_thinking("weighing the options carefully");
    let status = app.status().unwrap();
    assert!(status.tokens > before, "reasoning text counts tokens");
    assert_eq!(status.arrow, TokenArrow::Down, "thinking streams down");
    assert_eq!(
        app.streaming_text(),
        Some("reply so far "),
        "the reply buffer is untouched by reasoning text"
    );
}

#[test]
fn push_thinking_is_a_no_op_when_idle() {
    let mut app = App::new();
    app.push_thinking("stray reasoning after the turn ended");
    assert!(app.status().is_none(), "no status conjured up");
    assert_eq!(app.streaming_text(), None);
}

#[test]
fn push_tool_call_progress_grows_the_tally_pointing_down_without_touching_the_reply() {
    // While the model *generates* a tool call, the streamed name/argument
    // fragments count into the tally (arrow ↓ — model output) so the status
    // keeps ticking, but the opaque JSON never reaches the reply buffer.
    let mut app = App::new();
    app.begin_stream();
    app.push_chunk("let me check ");
    let before = app.status().unwrap().tokens;
    app.push_tool_call_progress(r#"bash{"command":"ls -la"}"#);
    let status = app.status().unwrap();
    assert!(
        status.tokens > before,
        "the tool-call fragment counts tokens"
    );
    assert_eq!(status.arrow, TokenArrow::Down, "generation streams down");
    assert_eq!(
        app.streaming_text(),
        Some("let me check "),
        "the reply buffer is untouched by tool-call JSON"
    );
}

#[test]
fn push_tool_call_progress_is_a_no_op_when_idle() {
    let mut app = App::new();
    app.push_tool_call_progress(r#"{"command":"ls"}"#);
    assert!(app.status().is_none(), "no status conjured up");
    assert_eq!(app.streaming_text(), None);
}

#[test]
fn apply_usage_snaps_the_tally_to_the_real_total() {
    // The provider's usage frame counts what the estimate never saw (the
    // system prompt, the re-sent context), so it REPLACES the ticked
    // estimate rather than adding to it — and later estimates tick on
    // top of the snapped base (docs/llm/prompt-caching.md).
    use crate::stream::TokenUsage;
    let mut app = App::new();
    app.begin_stream();
    app.push_chunk("a streamed reply estimate ");
    app.apply_usage(&TokenUsage {
        input: 8080,
        output: 20,
        cached: 8063,
        cache_write: 0,
        ..TokenUsage::default()
    });
    assert_eq!(
        app.status().unwrap().tokens,
        8100,
        "the tally snapped to the real input+output"
    );
    let before = app.status().unwrap().tokens;
    app.push_chunk("next round streaming ");
    assert!(
        app.status().unwrap().tokens > before,
        "the next round's estimate ticks on top of the snapped base"
    );
}

#[test]
fn apply_usage_accumulates_across_agent_rounds() {
    // An agentic turn reports one usage frame per round; the tally is the
    // billed sum, not the last round alone.
    use crate::stream::TokenUsage;
    let mut app = App::new();
    app.begin_stream();
    let round = |input, output, cached| TokenUsage {
        input,
        output,
        cached,
        cache_write: 0,
        ..TokenUsage::default()
    };
    app.apply_usage(&round(1000, 50, 0));
    app.apply_usage(&round(1200, 30, 900));
    assert_eq!(app.status().unwrap().tokens, 2280, "both rounds billed");
}

#[test]
fn apply_usage_is_a_no_op_when_idle() {
    use crate::stream::TokenUsage;
    let mut app = App::new();
    app.apply_usage(&TokenUsage {
        input: 10,
        output: 10,
        cached: 0,
        cache_write: 0,
        ..TokenUsage::default()
    });
    assert!(app.status().is_none(), "no status conjured up");
    app.begin_stream();
    assert_eq!(
        app.status().unwrap().tokens,
        0,
        "an idle report never leaks into the next turn"
    );
}

#[test]
fn the_turn_summary_carries_the_real_usage() {
    // The committed `Done for Ns` summary appends the billed tokens and
    // their cached share when the provider reported usage — and the next
    // turn starts from zero (the accumulators are per-turn).
    use crate::stream::TokenUsage;
    let mut app = App::new();
    app.begin_stream();
    app.apply_usage(&TokenUsage {
        input: 8080,
        output: 123,
        cached: 8063,
        cache_write: 17,
        ..TokenUsage::default()
    });
    let summary = app.end_turn(12).expect("a turn was active");
    assert_eq!(summary.tokens, 8203);
    assert_eq!(summary.cached, 8063);
    assert_eq!(
        summary.cache_write, 17,
        "the written share rides the receipt too"
    );

    app.begin_stream();
    let summary = app.end_turn(1).expect("second turn");
    assert_eq!(summary.tokens, 0, "a usage-less turn reports none");
    assert_eq!(summary.cached, 0);
    assert_eq!(summary.cache_write, 0);
}

#[test]
fn set_status_times_writes_the_boundary_times_onto_the_status() {
    let mut app = App::new();
    app.begin_stream();
    app.set_status_times(Duration::from_secs(7), Some(Duration::from_secs(2)));
    let status = app.status().unwrap();
    assert_eq!(status.elapsed, Duration::from_secs(7));
    assert_eq!(status.thinking, Some(Duration::from_secs(2)));
    // Thinking ends → the suffix is dropped.
    app.set_status_times(Duration::from_secs(8), None);
    assert_eq!(app.status().unwrap().thinking, None);
}

#[test]
fn set_status_times_is_a_no_op_when_idle() {
    let mut app = App::new();
    // No turn → nothing to write.
    app.set_status_times(Duration::from_secs(5), Some(Duration::from_secs(1)));
    assert!(app.status().is_none());
}

#[test]
fn a_fresh_turn_has_no_retry() {
    let mut app = App::new();
    app.begin_stream();
    assert_eq!(app.status().unwrap().retry, None);
}

#[test]
fn set_retry_records_the_attempt_on_the_status() {
    let mut app = App::new();
    app.begin_stream();
    app.set_retry(2, 3);
    assert_eq!(
        app.status().unwrap().retry,
        Some(RetryInfo { attempt: 2, max: 3 })
    );
}

#[test]
fn set_retry_is_a_no_op_when_idle() {
    let mut app = App::new();
    app.set_retry(1, 3);
    assert!(app.status().is_none());
}

#[test]
fn streamed_content_clears_the_retry_indicator() {
    // A retry means a request failed before any byte; once content flows the
    // attempt has succeeded, so the live "retrying" indicator must clear.
    let mut app = App::new();
    app.begin_stream();
    app.set_retry(1, 3);
    app.push_chunk("hello");
    assert_eq!(app.status().unwrap().retry, None, "a chunk clears it");

    app.set_retry(2, 3);
    app.push_thinking("hmm");
    assert_eq!(
        app.status().unwrap().retry,
        None,
        "a reasoning delta clears it too"
    );
}

// ===== a lost connection (docs/llm/offline.md) =====

#[test]
fn a_fresh_turn_is_not_offline() {
    let mut app = App::new();
    app.begin_stream();
    assert_eq!(app.status().unwrap().offline, None);
    assert_eq!(app.offline(), None);
}

#[test]
fn set_offline_records_the_host_the_count_and_when_the_wait_began() {
    let mut app = App::new();
    app.begin_stream();
    app.set_status_times(Duration::from_secs(12), None);
    app.set_offline("api.venice.ai", 1);
    assert_eq!(
        app.offline(),
        Some(&OfflineInfo {
            host: "api.venice.ai".into(),
            attempts: 1,
            began: Duration::from_secs(12),
        })
    );
    // Every later failed attempt moves the count on and keeps the spell's
    // start, so the line's `offline for Ns` measures the whole outage.
    app.set_status_times(Duration::from_secs(20), None);
    app.set_offline("api.venice.ai", 2);
    let info = app.offline().expect("still offline");
    assert_eq!(info.attempts, 2);
    assert_eq!(info.began, Duration::from_secs(12));
    assert_eq!(
        info.duration(Duration::from_secs(45)),
        Duration::from_secs(33),
        "how long the host has been gone, read off the turn's clock"
    );
}

#[test]
fn set_offline_is_a_no_op_when_idle() {
    let mut app = App::new();
    app.set_offline("api.venice.ai", 1);
    assert!(app.status().is_none());
    assert_eq!(app.offline(), None);
}

#[test]
fn the_request_getting_through_ends_the_wait() {
    // Whatever the first thing back is — reply text, a reasoning delta, a
    // tool call being generated, or a whole batch announced (the wires that
    // deliver a call whole stream no delta first) — the host answered.
    type Clear = fn(&mut App);
    let clears: [(&str, Clear); 5] = [
        ("a chunk", |app| app.push_chunk("hello")),
        ("a reasoning delta", |app| app.push_thinking("hmm")),
        ("a tool-call delta", |app| {
            app.push_tool_call_progress("{\"co")
        }),
        ("a batch announcement", |app| {
            app.start_tool_batch(&[ToolCallSummary {
                name: "Bash".into(),
                args: "ls".into(),
            }]);
        }),
        ("a lone call", |app| app.start_tool("Bash", "ls", None)),
    ];
    for (what, clear) in clears {
        let mut app = App::new();
        app.begin_stream();
        app.set_offline("api.venice.ai", 3);
        assert!(app.offline().is_some());
        clear(&mut app);
        assert_eq!(app.offline(), None, "{what} ends the wait");
    }
}

#[test]
fn a_lost_connection_and_a_bounded_retry_never_show_together() {
    // The two are the driver's two policies, and a request is under exactly
    // one of them at a time: the newest announcement is the state.
    let mut app = App::new();
    app.begin_stream();
    app.set_retry(1, 3);
    app.set_offline("api.venice.ai", 1);
    assert_eq!(
        app.status().unwrap().retry,
        None,
        "the outage replaces the retry clause"
    );
    assert!(app.offline().is_some());
    app.set_retry(1, 3);
    assert_eq!(
        app.offline(),
        None,
        "the host answered: a retry replaces the wait"
    );
    assert_eq!(
        app.status().unwrap().retry,
        Some(RetryInfo { attempt: 1, max: 3 })
    );
}

// ===== a connection lost mid-reply (docs/llm/offline.md) =====

/// Fold one reply event the way the boundary does (`tui::stream`) for the
/// events these tests stream: noted by [`App::track_attempt`] first, then
/// applied — with the thinking display on, so a phase opens and settles.
fn stream_event(app: &mut App, event: StreamEvent) {
    app.track_attempt(&event);
    match event {
        StreamEvent::Chunk(text) => app.push_chunk(&text),
        StreamEvent::ThinkingStart => {
            app.flush_streaming_segment();
            app.begin_reasoning();
        }
        StreamEvent::ThinkingChunk(text) => app.push_thinking(&text),
        StreamEvent::ThinkingEnd => {
            app.flush_streaming_segment();
            app.finish_reasoning(2);
        }
        StreamEvent::ToolCallDelta(piece) => {
            if app.push_tool_call_fragment(&piece) {
                app.flush_streaming_segment();
            }
        }
        StreamEvent::Usage(usage) => app.apply_usage(&usage),
        StreamEvent::ToolBatch(items) => {
            app.flush_streaming_segment();
            app.start_tool_batch(&items);
        }
        StreamEvent::ToolStart {
            name,
            args,
            arguments,
            ..
        } => {
            app.flush_streaming_segment();
            app.start_tool(&name, &args, arguments.as_deref());
        }
        StreamEvent::ToolEnd { output, ok, .. } => {
            app.end_tool(&output, ok);
        }
        // A compact turn's notes never reach its record (`tui::stream`): the
        // continuation of a cut-off summary only closes its round.
        StreamEvent::HookNote { .. } if app.is_compacting() => {}
        other => panic!("these tests do not stream {other:?}"),
    }
}

/// A turn on the user's message, its first request streaming.
fn streaming_turn() -> App {
    let mut app = App::new();
    app.record_user_message("explain the parser");
    app.begin_stream();
    app
}

/// The history, one line per item — what a withdrawal may and may not take.
fn history_lines(app: &App) -> Vec<String> {
    app.history
        .iter()
        .map(|item| match item {
            HistoryItem::Message(message) => format!("{:?}: {}", message.role, message.text),
            HistoryItem::Reasoning(thought) => format!("thought: {}", thought.text),
            HistoryItem::Tool(call) => format!("tool: {}", call.name),
            _ => "other".to_string(),
        })
        .collect()
}

#[test]
fn a_retry_withdraws_the_reply_the_failed_attempt_streamed() {
    let mut app = streaming_turn();
    stream_event(&mut app, StreamEvent::Chunk("Half a rep".into()));
    assert_eq!(
        app.withdraw_attempt(),
        Withdrawn {
            records: 0,
            live: true
        }
    );
    assert_eq!(
        app.streaming_text(),
        Some(""),
        "the stream stays open for the attempt that follows"
    );
    assert_eq!(history_lines(&app), ["User: explain the parser"]);
    // The next attempt streams onto a clean buffer: nothing to duplicate.
    stream_event(&mut app, StreamEvent::Chunk("The whole reply.".into()));
    assert_eq!(app.streaming_text(), Some("The whole reply."));
}

#[test]
fn a_retry_leaves_what_was_recorded_before_the_attempt_standing() {
    // Only the failed attempt's own records go, and they are the newest:
    // whatever was rendered of the conversation above them is still good
    // (docs/rendering/tool-view-performance.md).
    let mut app = streaming_turn();
    let (generation, items) = (app.history_generation(), app.history.len());
    stream_event(&mut app, StreamEvent::ThinkingStart);
    stream_event(&mut app, StreamEvent::ThinkingChunk("weighing it".into()));
    stream_event(&mut app, StreamEvent::ThinkingEnd);
    assert!(app.history.len() > items, "the thought settled");
    assert_eq!(app.withdraw_attempt().records, 1);
    assert_ne!(app.history_generation(), generation);
    assert_eq!(app.history_standing_since(generation), items);
}

#[test]
fn a_retry_over_a_blank_reply_takes_nothing_off_the_screen() {
    // The strip shows a reply from its first letter, so a connection that
    // drops after a blank line alone lost nothing the user saw, and no toast
    // says it did.
    let mut app = streaming_turn();
    stream_event(&mut app, StreamEvent::Chunk("\n\n".into()));
    assert_eq!(app.withdraw_attempt(), Withdrawn::default());
    assert_eq!(app.streaming_text(), Some(""));
}

#[test]
fn a_retry_takes_back_what_the_failed_attempt_recorded() {
    // Text a thinking phase finalised and the thought it settled are history
    // the attempt wrote: withdrawn with it, so the reply that replaces them is
    // the only one a later turn's context replays.
    let mut app = streaming_turn();
    let generation = app.history_generation();
    stream_event(&mut app, StreamEvent::Chunk("First, ".into()));
    stream_event(&mut app, StreamEvent::ThinkingStart);
    stream_event(&mut app, StreamEvent::ThinkingChunk("weighing it".into()));
    stream_event(&mut app, StreamEvent::ThinkingEnd);
    stream_event(&mut app, StreamEvent::Chunk("so the".into()));
    assert_eq!(
        history_lines(&app),
        [
            "User: explain the parser",
            "Assistant: First, ",
            "thought: weighing it"
        ]
    );
    assert_eq!(
        app.withdraw_attempt(),
        Withdrawn {
            records: 2,
            live: true
        }
    );
    assert_eq!(history_lines(&app), ["User: explain the parser"]);
    assert_eq!(app.streaming_text(), Some(""));
    assert!(
        app.history_generation() > generation,
        "a non-append mutation: the Ctrl+O cache and the rollout rewrite must see it"
    );
}

#[test]
fn a_retry_keeps_local_notices_and_withdraws_the_attempt_around_them() {
    let mut app = streaming_turn();
    let generation = app.history_generation();
    stream_event(&mut app, StreamEvent::Chunk("First try".into()));
    app.flush_streaming_segment();
    app.record_local_message("Goal paused");
    stream_event(&mut app, StreamEvent::ThinkingStart);
    stream_event(&mut app, StreamEvent::ThinkingChunk("weighing it".into()));
    stream_event(&mut app, StreamEvent::ThinkingEnd);
    app.record_local_message("Goal status");
    app.record_local_message("Goal cleared");
    assert_eq!(
        app.withdraw_attempt(),
        Withdrawn {
            records: 2,
            live: false
        }
    );
    assert_eq!(
        history_lines(&app),
        [
            "User: explain the parser",
            "Local: Goal paused",
            "Local: Goal status",
            "Local: Goal cleared"
        ]
    );
    assert!(app.history_generation() > generation);
    assert_eq!(app.settled_history_len(), app.history.len());
}

#[test]
fn a_retry_drops_an_open_thought_and_a_call_being_generated() {
    let mut app = streaming_turn();
    stream_event(&mut app, StreamEvent::ThinkingStart);
    stream_event(&mut app, StreamEvent::ThinkingChunk("weighing".into()));
    assert!(app.withdraw_attempt().live);
    assert_eq!(app.reasoning(), None, "dropped, never settled into a cell");
    assert_eq!(history_lines(&app), ["User: explain the parser"]);

    let arguments = r##"{"file_path": "notes.md", "content": "# Notes\n"}"##;
    let (head, tail) = arguments.split_at(arguments.len() / 2);
    for (name, piece) in [("write", head), ("", tail)] {
        stream_event(
            &mut app,
            StreamEvent::ToolCallDelta(ToolCallFragment {
                index: 0,
                name: name.into(),
                arguments: piece.into(),
            }),
        );
    }
    assert!(
        app.tool_drafts().previews().next().is_some(),
        "the write previews"
    );
    assert!(app.withdraw_attempt().live);
    assert!(
        app.tool_drafts().is_empty(),
        "the half-made call goes with the attempt"
    );
}

#[test]
fn a_retry_never_reaches_back_into_an_earlier_round() {
    // Round one said something, called a tool and got its result; the
    // second round's request then lost its connection. Only the second
    // round's reply is withdrawn.
    let mut app = streaming_turn();
    stream_event(&mut app, StreamEvent::Chunk("Let me look.".into()));
    stream_event(
        &mut app,
        StreamEvent::ToolBatch(vec![ToolCallSummary {
            name: "Bash".into(),
            args: "ls".into(),
        }]),
    );
    stream_event(
        &mut app,
        StreamEvent::ToolStart {
            name: "Bash".into(),
            args: "ls".into(),
            detail: None,
            arguments: None,
        },
    );
    stream_event(
        &mut app,
        StreamEvent::ToolEnd {
            output: "src\n".into(),
            ok: true,
            truncated: false,
            run: crate::stream::ToolRun::default(),
        },
    );
    stream_event(&mut app, StreamEvent::Chunk("The tree has".into()));
    assert_eq!(
        app.withdraw_attempt(),
        Withdrawn {
            records: 0,
            live: true
        }
    );
    assert_eq!(
        history_lines(&app),
        [
            "User: explain the parser",
            "Assistant: Let me look.",
            "tool: Bash"
        ]
    );
}

#[test]
fn a_round_boundary_closes_the_mark_even_when_it_records_nothing() {
    // A round that thought and said something, then ended on its usage
    // frame: the frame is the end of that request. An attempt streaming after
    // it is a new one, and its withdrawal leaves the finished round's text
    // and thought where they are.
    let mut app = streaming_turn();
    stream_event(&mut app, StreamEvent::Chunk("Part one.".into()));
    stream_event(&mut app, StreamEvent::ThinkingStart);
    stream_event(&mut app, StreamEvent::ThinkingChunk("weighing".into()));
    stream_event(&mut app, StreamEvent::ThinkingEnd);
    stream_event(&mut app, StreamEvent::Usage(TokenUsage::default()));
    stream_event(&mut app, StreamEvent::Chunk("Half".into()));
    assert_eq!(
        app.withdraw_attempt(),
        Withdrawn {
            records: 0,
            live: true
        }
    );
    assert_eq!(
        history_lines(&app),
        [
            "User: explain the parser",
            "Assistant: Part one.",
            "thought: weighing"
        ]
    );
}

#[test]
fn the_settled_history_stops_where_a_retry_could_take_back() {
    // What a headless run may print (docs/cli/headless.md): records an attempt
    // made are tentative until the attempt ends, since a retry withdraws
    // them; everything before is settled.
    let mut app = streaming_turn();
    assert_eq!(app.settled_history_len(), 1, "the prompt is settled");
    stream_event(&mut app, StreamEvent::Chunk("First, ".into()));
    stream_event(&mut app, StreamEvent::ThinkingStart);
    stream_event(&mut app, StreamEvent::ThinkingChunk("weighing it".into()));
    stream_event(&mut app, StreamEvent::ThinkingEnd);
    assert_eq!(
        app.history.len(),
        3,
        "the attempt recorded text and a thought"
    );
    assert_eq!(
        app.settled_history_len(),
        1,
        "…which a retry could still withdraw"
    );
    // The attempt ends — its round's calls are announced — and what it
    // recorded can no longer be taken back.
    app.track_attempt(&StreamEvent::RoundCalls(Vec::new()));
    assert_eq!(app.settled_history_len(), 3);
}

#[test]
fn a_retry_before_any_content_withdraws_nothing() {
    // The bounded retry of a request that got nothing through: the same
    // event, nothing to take back.
    let mut app = streaming_turn();
    let generation = app.history_generation();
    let withdrawn = app.withdraw_attempt();
    assert_eq!(withdrawn, Withdrawn::default());
    assert!(!withdrawn.anything());
    assert_eq!(history_lines(&app), ["User: explain the parser"]);
    assert_eq!(app.history_generation(), generation);
}

#[test]
fn a_withdrawn_thought_is_no_snap_target_for_the_round_that_replaces_it() {
    // The provider's reasoning tokens belong to the attempt that got
    // through: a withdrawn thought must not keep a claim on them.
    let mut app = streaming_turn();
    stream_event(&mut app, StreamEvent::ThinkingStart);
    stream_event(&mut app, StreamEvent::ThinkingChunk("first try".into()));
    stream_event(&mut app, StreamEvent::ThinkingEnd);
    stream_event(&mut app, StreamEvent::Chunk("Half".into()));
    let _ = app.withdraw_attempt();
    stream_event(&mut app, StreamEvent::ThinkingStart);
    stream_event(&mut app, StreamEvent::ThinkingChunk("second try".into()));
    stream_event(&mut app, StreamEvent::ThinkingEnd);
    stream_event(
        &mut app,
        StreamEvent::Usage(TokenUsage {
            input: 100,
            output: 60,
            reasoning: 40,
            ..TokenUsage::default()
        }),
    );
    let thoughts: Vec<usize> = app
        .history
        .iter()
        .filter_map(|item| match item {
            HistoryItem::Reasoning(thought) => Some(thought.tokens),
            _ => None,
        })
        .collect();
    assert_eq!(
        thoughts,
        [40],
        "the one thought left takes the round's count"
    );
}

#[test]
fn a_retry_restarts_a_compaction_summary() {
    // The summary streams invisibly into its own buffer; a dropped one
    // starts over rather than land half a summary glued to a whole one.
    let mut app = App::new();
    app.record_user_message("hello");
    app.begin_compact(false);
    stream_event(&mut app, StreamEvent::Chunk("Half a summ".into()));
    assert!(
        !app.withdraw_attempt().anything(),
        "nothing the user could see went"
    );
    stream_event(&mut app, StreamEvent::Chunk("The whole summary.".into()));
    let compaction = app.finish_compact(3).expect("the summary lands");
    assert_eq!(compaction.summary, "The whole summary.");
}

/// The note the agent loop sends when a round stopped at the output cap and
/// the turn goes on in another (docs/llm/unfinished-replies.md).
fn cut_off_note() -> StreamEvent {
    StreamEvent::HookNote {
        label: crate::llm::agent::CUT_OFF_LABEL.to_string(),
        text: crate::llm::agent::CUT_OFF_NOTE.to_string(),
        report: None,
    }
}

#[test]
fn a_retry_in_a_later_round_keeps_what_the_summary_already_said() {
    // A summary the output cap cut off goes on in another round
    // (docs/llm/unfinished-replies.md), the continuation's note closing the
    // first. A connection lost in that round takes back only what its own
    // attempt streamed — never the summary's beginning.
    let mut app = App::new();
    app.record_user_message("hello");
    app.begin_compact(false);
    stream_event(
        &mut app,
        StreamEvent::Chunk("The user ran a command. ".into()),
    );
    stream_event(&mut app, cut_off_note());
    stream_event(&mut app, StreamEvent::Chunk("It exited wi".into()));
    assert!(
        !app.withdraw_attempt().anything(),
        "nothing the user could see went"
    );
    stream_event(
        &mut app,
        StreamEvent::Chunk("It exited with code 3.".into()),
    );
    let compaction = app.finish_compact(3).expect("the summary lands");
    assert_eq!(
        compaction.summary,
        "The user ran a command. It exited with code 3."
    );
}

#[test]
fn a_retry_before_a_later_rounds_first_byte_leaves_the_summary_alone() {
    // The next round's request was refused before it streamed anything (a
    // `503`): that attempt has nothing to take back, and the summary the
    // round before it wrote stands.
    let mut app = App::new();
    app.record_user_message("hello");
    app.begin_compact(false);
    stream_event(
        &mut app,
        StreamEvent::Chunk("The user ran a command. ".into()),
    );
    stream_event(&mut app, cut_off_note());
    assert_eq!(app.withdraw_attempt(), Withdrawn::default());
    stream_event(
        &mut app,
        StreamEvent::Chunk("It exited with code 3.".into()),
    );
    let compaction = app.finish_compact(3).expect("the summary lands");
    assert_eq!(
        compaction.summary,
        "The user ran a command. It exited with code 3."
    );
}

#[test]
fn a_mark_an_interrupted_turn_left_open_never_reaches_into_the_next() {
    // An Esc swaps the channel, so the round boundary that would close the
    // attempt's mark never arrives: the next turn starts a mark of its own.
    // A summary floor kept from the compaction the Esc cut short would
    // take back too little of the next one's attempt.
    let mut app = App::new();
    app.record_user_message("hello");
    app.begin_compact(false);
    stream_event(&mut app, StreamEvent::Chunk("Part one. ".into()));
    stream_event(&mut app, cut_off_note());
    stream_event(&mut app, StreamEvent::Chunk("Part two dr".into()));
    let _ = app.interrupt_turn(0).expect("an interrupt outcome");
    app.begin_compact(false);
    stream_event(&mut app, StreamEvent::Chunk("Fresh.".into()));
    let _ = app.withdraw_attempt();
    stream_event(&mut app, StreamEvent::Chunk("A fresh summary.".into()));
    let compaction = app.finish_compact(2).expect("the summary lands");
    assert_eq!(compaction.summary, "A fresh summary.");
}

#[test]
fn a_turn_marks_its_own_floor_after_a_turn_cleared_mid_stream() {
    // `/clear` mid-turn swaps the reply channel, so the attempt it cut short
    // never sees a closing event, and the history its mark measured is gone.
    // The next turn marks its own floor: a retry there takes back the
    // thought its attempt settled, which a floor left above the new history
    // would keep beside the retry's.
    let mut app = App::new();
    for text in ["one", "two", "three"] {
        app.record_user_message(text);
    }
    app.begin_stream();
    stream_event(&mut app, StreamEvent::Chunk("Half a rep".into()));
    app.clear_conversation();
    app.record_user_message("explain the parser");
    app.begin_stream();
    stream_event(&mut app, StreamEvent::ThinkingStart);
    stream_event(&mut app, StreamEvent::ThinkingChunk("first try".into()));
    stream_event(&mut app, StreamEvent::ThinkingEnd);
    stream_event(&mut app, StreamEvent::Chunk("Draf".into()));
    assert_eq!(
        app.withdraw_attempt().records,
        1,
        "the settled thought goes"
    );
    assert_eq!(history_lines(&app), ["User: explain the parser"]);
}

#[test]
fn a_withdrawal_never_pops_an_item_no_attempt_records() {
    // An attempt records only reply text and thoughts. Were the mark ever
    // stale — a round boundary folded without being tracked — the
    // withdrawal stops at the first item of any other kind: it can take back
    // too little, never a tool cell, a notice or the user's own message.
    let mut app = streaming_turn();
    stream_event(&mut app, StreamEvent::Chunk("Let me look.".into()));
    app.flush_streaming_segment();
    app.start_tool("Bash", "ls", None);
    app.end_tool("src\n", true);
    app.push_chunk("The tree has");
    let _ = app.withdraw_attempt();
    assert_eq!(
        history_lines(&app),
        [
            "User: explain the parser",
            "Assistant: Let me look.",
            "tool: Bash"
        ]
    );
}

#[test]
fn end_turn_records_a_summary_and_clears_the_status() {
    let mut app = App::new();
    app.begin_stream();
    let done_verb = app.status().unwrap().done_verb;
    app.push_chunk("a reply");
    app.finish_stream();
    let summary = app.end_turn(20).expect("a turn was active");
    assert_eq!(summary.verb, done_verb, "the summary uses the done verb");
    assert_eq!(summary.secs, 20, "the boundary-supplied duration");
    assert_eq!(
        app.history.last(),
        Some(&HistoryItem::Summary(summary.clone())),
        "the summary is recorded in history so it survives a resize"
    );
    assert!(!app.turn_active(), "the status clears when the turn ends");
}

#[test]
fn end_turn_when_idle_returns_none_and_records_nothing() {
    let mut app = App::new();
    assert!(app.end_turn(3).is_none());
    assert!(app.history.is_empty());
}

#[test]
fn take_turn_summary_builds_without_recording_then_record_pushes() {
    // The split behind end_turn (docs/tools/background.md): take_turn_summary
    // clears the status and builds the summary but does NOT record it, so
    // the boundary can settle a background completion pending at turn end
    // *between* the two — landing the notice above the Done summary in
    // history. record_turn_summary then pushes it.
    let mut app = App::new();
    app.begin_stream();
    let summary = app.take_turn_summary(5).expect("a turn was active");
    assert!(!app.turn_active(), "the status is cleared");
    assert!(
        !app.history
            .iter()
            .any(|i| matches!(i, HistoryItem::Summary(_))),
        "take_turn_summary does not record the summary"
    );
    app.record_turn_summary(summary.clone());
    assert_eq!(
        app.history.last(),
        Some(&HistoryItem::Summary(summary)),
        "record_turn_summary pushes it into history"
    );
}

#[test]
fn take_turn_summary_is_none_for_an_idle_or_shell_turn() {
    let mut idle = App::new();
    assert!(idle.take_turn_summary(1).is_none(), "no turn active");
    let mut shell = App::new();
    shell.begin_shell("sleep 1");
    assert!(
        shell.take_turn_summary(1).is_none(),
        "a `!` shell turn has no Done summary — its cell is the record"
    );
    assert!(!shell.turn_active(), "but the status still clears");
}

#[test]
fn a_completion_pending_at_turn_end_records_above_the_summary() {
    // The turn-end settle ordering (docs/tools/background.md): a background
    // shell that finished during the final assistant text — with no tool
    // call after it to settle at — must still land its notice ABOVE the
    // Done summary, in both history and (via the same order) scrollback,
    // matching the mid-turn tool-boundary placement. This replays the
    // exact app-call sequence the StreamDone arm runs.
    let mut app = App::new();
    app.set_clock(|| STAMP.to_string());
    app.record_user_message("start the server then stop it");
    app.begin_stream();
    app.bg_started(
        "bash_1",
        "python3 server.py",
        Some("API server".into()),
        true,
        None,
    );
    let completion = app.bg_exited("bash_1", None, false).expect("it finished");
    app.defer_bg_completion(completion, Some(1));
    app.push_chunk("Done — the server was stopped.");
    let _ = app.finish_stream();
    // The StreamDone sequence: build the summary (status cleared, not yet
    // recorded), settle the held completion, then record the summary.
    let summary = app.take_turn_summary(7).expect("a turn was active");
    for held in app.take_pending_bg_completions() {
        app.record_background_notice(&held.notice);
    }
    app.record_turn_summary(summary);
    let kinds: Vec<&str> = app
        .history
        .iter()
        .map(|item| match item {
            HistoryItem::Message(_) => "message",
            HistoryItem::Tool(_) => "tool",
            HistoryItem::Background(_) => "background",
            HistoryItem::Summary(_) => "summary",
            HistoryItem::AgentGroup(_) => "agent_group",
            HistoryItem::AgentNotice(_) => "agent_notice",
            HistoryItem::Compaction(_) => "compaction",
            HistoryItem::Reasoning(_) => "reasoning",
            HistoryItem::TaskCall(_) => "task_call",
            HistoryItem::HookNote(_) => "hook_note",
            HistoryItem::Recap(_) => "recap",
        })
        .collect();
    assert_eq!(
        kinds,
        vec!["message", "message", "background", "summary"],
        "user, assistant reply, THEN the notice, THEN the Done summary"
    );
}

#[test]
fn end_turn_uses_the_clock_for_the_summary_timestamp() {
    let mut app = App::new();
    app.set_clock(|| STAMP.to_string());
    app.begin_stream();
    app.finish_stream();
    let summary = app.end_turn(5).unwrap();
    assert_eq!(summary.timestamp, STAMP, "stamped like every recorded item");
}

#[test]
fn fail_stream_clears_the_status_without_a_summary() {
    let mut app = App::new();
    app.begin_stream();
    app.push_chunk("half a reply");
    app.fail_stream("network down").expect("was streaming");
    assert!(!app.turn_active(), "an error clears the live status");
    assert!(
        !app.history
            .iter()
            .any(|i| matches!(i, HistoryItem::Summary(_))),
        "no Done summary is recorded for a failed turn"
    );
}

#[test]
fn a_full_turn_records_user_assistant_then_a_summary_in_order() {
    let mut app = App::new();
    app.record_user_message("q");
    app.begin_stream();
    app.push_chunk("a");
    app.finish_stream();
    app.end_turn(3);
    match app.history.as_slice() {
        [
            HistoryItem::Message(u),
            HistoryItem::Message(a),
            HistoryItem::Summary(s),
        ] => {
            assert_eq!(u.role, Role::User);
            assert_eq!(a.role, Role::Assistant);
            assert_eq!(s.verb, STATUS_VERBS[0].done);
        }
        other => panic!("unexpected history: {other:?}"),
    }
}

#[test]
fn search_lists_matching_entries_newest_first() {
    let history = history_of(&["git status", "cargo build", "git push"]);
    assert_eq!(history.search("git"), vec![2, 0]);
    assert_eq!(history.entry(2), Some("git push"));
    assert_eq!(history.entry(0), Some("git status"));
}

#[test]
fn ctrl_u_clears_the_query_back_to_idle_and_restores_the_draft() {
    let mut app = searchable_app(&["git status"]);
    app.input = TextArea::from_text("a draft");
    app.on_key(ctrl('r'));
    type_query(&mut app, "git");
    assert_eq!(app.input.text(), "git status");
    app.on_key(ctrl('u'));
    let search = app.history_search.as_ref().expect("search open");
    assert_eq!(search.query, "");
    assert_eq!(search.state, SearchState::Idle);
    assert_eq!(app.input.text(), "a draft");
}

#[test]
fn esc_mid_turn_cancels_the_search_not_the_turn() {
    let mut app = searchable_app(&["git status"]);
    app.begin_stream();
    app.on_key(ctrl('r'));
    assert_eq!(
        app.on_key(key(KeyCode::Esc)),
        Action::None,
        "search-cancel wins over interrupt, like palette-dismiss"
    );
    assert!(app.history_search.is_none());
    assert!(app.is_streaming(), "the turn keeps streaming");
}

#[test]
fn highlight_ranges_cover_the_query_in_the_preview_case_insensitively() {
    let mut app = searchable_app(&["Git status on git repo"]);
    app.on_key(ctrl('r'));
    type_query(&mut app, "git");
    let text = app.input.text();
    let ranges = app.search_highlight_ranges();
    let covered: Vec<&str> = ranges.iter().map(|r| &text[r.clone()]).collect();
    assert_eq!(covered, vec!["Git", "git"]);
}

#[test]
fn begin_shell_records_the_command_and_runs_it_as_the_turn_tool() {
    let mut app = App::new();
    app.begin_shell("ls -la");
    assert!(app.turn_active(), "the status strip shows");
    assert!(
        app.is_streaming(),
        "an empty stream buffer so the strip shows and mid-run Enter queues"
    );
    // The command itself is the cell's header — a Role::Shell message
    // recorded up front so a mid-run resize repaints it.
    match app.history.as_slice() {
        [HistoryItem::Message(m)] => {
            assert_eq!(m.role, Role::Shell);
            assert_eq!(m.text, "ls -la");
        }
        other => panic!("unexpected history: {other:?}"),
    }
    let tool = app.current_tool().expect("the command runs as a tool");
    assert_eq!(tool.name, "ls -la");
    assert!(tool.shell, "marked shell so it renders headerless (⎿ only)");
    assert_eq!(tool.status, ToolStatus::Running);
    let status = app.status().expect("a live status");
    assert_eq!(status.verb, SHELL_VERB);
    assert!(status.shell);
}

#[test]
fn a_shell_turn_ends_without_a_summary_or_phantom_message() {
    let mut app = App::new();
    app.begin_shell("echo hi");
    app.end_tool("hi", true);
    assert!(app.finish_stream().is_none(), "no assistant text to record");
    assert!(
        app.end_turn(2).is_none(),
        "no `Ran for Ns` line — the cell itself is the record"
    );
    assert!(!app.turn_active(), "the status is still cleared");
    // history = [Message(Shell), Tool] — the mock's two-line cell.
    match app.history.as_slice() {
        [HistoryItem::Message(m), HistoryItem::Tool(t)] => {
            assert_eq!(m.role, Role::Shell);
            assert_eq!(t.name, "echo hi");
        }
        other => panic!("unexpected history: {other:?}"),
    }
}

#[test]
fn interrupting_a_shell_turn_resolves_the_command_as_failed() {
    let mut app = App::new();
    app.begin_shell("sleep 5");
    let InterruptedTurn::Kept { tools, notice, .. } =
        app.interrupt_turn(0).expect("a turn was in flight")
    else {
        panic!("a shell turn has a running tool, so it is kept, not undone");
    };
    let [tool] = tools.as_slice() else {
        panic!("the running command is resolved: {tools:?}");
    };
    assert_eq!(tool.name, "sleep 5");
    assert_eq!(tool.status, ToolStatus::Failed);
    assert_eq!(tool.output, INTERRUPT_TOOL_OUTPUT);
    assert!(app.current_tool().is_none());
    assert!(!app.turn_active());
    // Req 2: the `⎿ Interrupted by user` cell is the record — a shell turn
    // commits no redundant `Conversation interrupted` notice.
    assert_eq!(notice, None, "shell interrupt commits no notice");
    assert!(
        !roles(&app).contains(&Role::Error),
        "no `Conversation interrupted` error message for a shell interrupt"
    );
}

#[test]
fn an_interrupted_shell_turn_keeps_no_receipt() {
    // The cell is the record here too: a finished `!` command has no summary
    // either (docs/input/shell-command.md).
    let mut app = App::new();
    app.begin_shell("sleep 5");
    assert_eq!(interrupted_receipt(&mut app, 4), None);
}

#[test]
fn esc_with_only_non_user_history_still_quits() {
    // Nothing to backtrack to — a summary/error/system-only history has no
    // user prompt to edit, so Esc keeps its old idle meaning: quit.
    let mut app = App::new();
    app.begin_stream();
    app.finish_stream();
    app.end_turn(1); // history holds just the turn summary
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::Quit);
    assert!(!app.backtrack.primed);
}

#[test]
fn esc_mid_turn_still_interrupts_not_primes() {
    let mut app = App::new();
    exchange(&mut app, "hello", "hi");
    app.begin_stream();
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::Interrupt);
    assert!(!app.backtrack.primed, "interrupt wins while a turn runs");
}

#[test]
fn esc_in_the_overlay_still_closes_it_mid_turn() {
    // While a turn streams the transcript can't be rewound mid-flight;
    // Esc keeps meaning "back to the chat" (interrupting stays a
    // conversation-view gesture).
    let mut app = App::new();
    exchange(&mut app, "hello", "hi");
    app.begin_stream();
    app.on_key(ctrl('o'));
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::ToggleToolView);
    assert_eq!(app.view, View::Conversation);
    assert_eq!(app.backtrack.selected, None);
}

#[test]
fn set_thinking_seeds_the_state() {
    let mut app = App::new();
    assert!(app.thinking.is_none(), "unknown/unsupported by default");
    app.set_thinking(Some((
        trio_support(),
        ThinkingMode::Effort(ReasoningEffort::Medium),
    )));
    let state = app.thinking.as_ref().expect("seeded");
    assert_eq!(state.mode, ThinkingMode::Effort(ReasoningEffort::Medium));
    assert_eq!(state.support, trio_support());
    app.set_thinking(None);
    assert!(
        app.thinking.is_none(),
        "a switch to a non-reasoner clears it"
    );
}

#[test]
fn ctrl_t_cycles_the_thinking_mode() {
    // Ctrl+T — the cycle moved off Shift+Tab, which cycles the permission
    // mode now (docs/llm/reasoning.md).
    let mut app = App::new();
    app.set_thinking(Some((
        trio_support(),
        ThinkingMode::Effort(ReasoningEffort::Medium),
    )));
    assert_eq!(
        app.on_key(ctrl('t')),
        Action::SetThinking(ThinkingMode::Effort(ReasoningEffort::High)),
        "medium steps to high"
    );
    assert_eq!(
        app.thinking.as_ref().unwrap().mode,
        ThinkingMode::Effort(ReasoningEffort::High),
        "the state advanced too"
    );
    assert_eq!(
        app.on_key(ctrl('t')),
        Action::SetThinking(ThinkingMode::Off),
        "high wraps to off"
    );
    assert_eq!(
        app.on_key(ctrl('t')),
        Action::SetThinking(ThinkingMode::Effort(ReasoningEffort::Low)),
        "off steps to low"
    );
}

#[test]
fn backtab_keeps_the_draft_intact() {
    // The mode cycle only reads the session state — a typed draft survives
    // it untouched (both Shift+Tab spellings and Ctrl+T alike).
    let mut app = App::new();
    app.set_permission_mode(Some(PermissionMode::Manual));
    app.set_thinking(Some((trio_support(), ThinkingMode::Off)));
    type_chars(&mut app, "keep me");
    app.on_key(backtab());
    assert_eq!(app.input.text(), "keep me");
    app.on_key(ctrl('t'));
    assert_eq!(app.input.text(), "keep me");
}

#[test]
fn ctrl_t_mid_turn_cycles_for_the_next_turn() {
    // Like /model, the cycle never touches the running turn — the new mode
    // simply rides the next request.
    let mut app = App::new();
    app.set_thinking(Some((
        trio_support(),
        ThinkingMode::Effort(ReasoningEffort::Medium),
    )));
    app.begin_stream();
    assert_eq!(
        app.on_key(ctrl('t')),
        Action::SetThinking(ThinkingMode::Effort(ReasoningEffort::High))
    );
    assert!(app.turn_active(), "the turn keeps running underneath");
}

#[test]
fn slash_model_opens_the_picker_mid_turn() {
    // /model only swaps the composer, never the running turn, so it opens
    // regardless of turn state (docs/screen/toast.md). The *loop* does the fetch.
    let mut app = App::new();
    app.begin_stream();
    type_chars(&mut app, "/model");
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::OpenModelPicker);
    assert!(app.turn_active(), "the turn keeps running underneath");
}

#[test]
fn end_turn_snapshots_the_running_shell_count() {
    let mut app = app_with_shells(&["a", "b", "c"]);
    app.begin_stream();
    let summary = app.end_turn(22).expect("a summary");
    assert_eq!(summary.shells, 3, "Done for 22s · 3 shells still running");
    // With none running the suffix stays off.
    let mut idle = App::new();
    idle.begin_stream();
    assert_eq!(idle.end_turn(2).unwrap().shells, 0);
}

#[test]
fn record_hook_note_slots_after_the_flushed_segment() {
    // The Stop-continuation dance (docs/extensions/hooks.md): the loop flushes the
    // streamed text, records the note, and the next round streams a fresh
    // segment — three history items, in order, and the buffer stays open.
    let mut app = App::new();
    app.record_user_message("fix it");
    app.begin_stream();
    app.push_chunk("first answer");
    app.flush_streaming_segment();
    app.record_hook_note("Stop hook", "Stop hook feedback:\ntests are red", None);
    app.push_chunk("second answer");
    app.finish_stream();
    let kinds: Vec<String> = app
        .history
        .iter()
        .map(|item| match item {
            HistoryItem::Message(m) => format!("{:?}:{}", m.role, m.text),
            HistoryItem::HookNote(n) => format!("hook:{}", n.label),
            other => format!("{other:?}"),
        })
        .collect();
    assert_eq!(
        kinds,
        vec![
            "User:fix it",
            "Assistant:first answer",
            "hook:Stop hook",
            "Assistant:second answer",
        ]
    );
}

#[test]
fn block_prompt_rolls_the_submission_back_and_keeps_hook_notes() {
    // A UserPromptSubmit block (docs/extensions/hooks.md): the prompt leaves history
    // (nothing the hook censored reaches a later context), the text returns
    // to the composer, a SessionStart hook's note recorded after it
    // survives, and the red notice carries the reason alone.
    let mut app = App::new();
    app.record_user_message("here is my secret");
    app.begin_stream();
    app.record_hook_note("SessionStart hook", "the build id is ZX-4417", None);
    let generation = app.history_generation();
    assert!(app.block_prompt("no secrets in prompts"));
    assert_eq!(
        app.input.text(),
        "here is my secret",
        "back in the composer"
    );
    let kinds: Vec<String> = app
        .history
        .iter()
        .map(|item| match item {
            HistoryItem::Message(m) => format!("{:?}:{}", m.role, m.text),
            HistoryItem::HookNote(n) => format!("hook:{}", n.label),
            other => format!("{other:?}"),
        })
        .collect();
    assert_eq!(
        kinds,
        vec![
            "hook:SessionStart hook".to_string(),
            "Error:Prompt blocked by UserPromptSubmit hook: no secrets in prompts".to_string(),
        ],
        "the prompt is gone, the note and the reason-only notice remain"
    );
    assert!(
        app.history_generation() > generation,
        "a non-append mutation bumps the transcript cache's generation"
    );
    assert!(!app.is_streaming(), "the turn is over");
    assert!(app.status.is_none(), "no summary will be recorded");
    // A stale event (no turn open) rolls nothing.
    assert!(!app.block_prompt("again"));
}

// A prompt hook can answer while the user is already editing a goal.

fn enter_goal_draft(app: &mut App, text: &str) -> Action {
    type_str(app, text);
    app.on_key(key(KeyCode::Enter))
}

#[test]
fn a_refused_prompt_cannot_become_the_objective_in_an_open_goal_page() {
    for edit in [true, false] {
        let mut app = App::new();
        app.restore_goal(Some(crate::goal::Goal::new("existing".into())), false);
        app.record_user_message_with_images("refused [Image #1]", vec!["prompt.png".into()]);
        app.begin_stream();
        if edit {
            enter_goal_draft(&mut app, "/goal edit");
            app.on_key(ctrl('u'));
            type_str(&mut app, "pending");
        } else {
            enter_goal_draft(&mut app, "/goal pending");
        }
        assert!(app.goal_page.is_some());
        assert!(app.block_prompt("declined"));
        assert!(
            app.goal_page.is_none(),
            "the refused prompt belongs in chat"
        );
        assert_eq!(app.goal().unwrap().objective, "existing");
        assert_eq!(app.input.text(), "refused [Image #1]");
        assert_eq!(app.images, [("[Image #1]".into(), "prompt.png".into())]);
        assert_eq!(app.input_history.up().as_deref(), Some("/goal pending"));
        assert!(app.take_unpersisted_inputs().is_empty());
    }
}

#[test]
fn a_refused_new_goal_recovers_an_intervening_edit_only_in_local_history() {
    use crate::secrets::{SecretDraft, SecretRegistry, SecretStore, SecretValue};
    let mut store = SecretStore::new();
    store
        .apply(&SecretDraft {
            original: None,
            name: "TOKEN".into(),
            value: Some(SecretValue::new("typed-private-value")),
            context: String::new(),
        })
        .unwrap();
    let mut app = App::new();
    app.set_secret_redactor(SecretRegistry::new(store).redactor());
    enter_goal_draft(&mut app, "/goal first");
    app.record_user_message("first");
    app.begin_stream();
    enter_goal_draft(&mut app, "/goal edit");
    app.on_key(ctrl('u'));
    let body = "a".repeat(crate::paste::LARGE_PASTE_CHAR_THRESHOLD);
    app.on_paste(&format!("changed {body} typed-private-value"));
    assert_eq!(app.pasted.len(), 1);

    assert!(app.block_prompt("declined"));
    assert!(app.goal_page.is_none() && app.goal().is_none());
    assert_eq!(app.input.text(), "/goal first");
    assert!(app.pasted.is_empty());
    assert_eq!(
        app.input_history.up(),
        Some(format!("/goal changed {body} <secret:TOKEN>"))
    );
    assert_eq!(app.take_unpersisted_inputs(), ["/goal first"]);
    assert!(app.take_masked_secrets().is_empty());
}

#[test]
fn withdrawing_an_unapproved_goal_keeps_the_next_chat_draft_for_recall() {
    for draft in ["next question", "!pwd"] {
        let mut app = App::new();
        enter_goal_draft(&mut app, "/goal first");
        app.record_user_message("first");
        app.begin_stream();
        type_str(&mut app, draft);
        assert!(app.withdraw_goal_submission());
        assert_eq!(app.input.text(), "/goal first");
        assert!(!app.shell_mode);
        assert_eq!(app.input_history.up().as_deref(), Some(draft));
        assert_eq!(app.take_unpersisted_inputs(), ["/goal first"]);
    }
}

#[test]
fn clearing_an_unapproved_replacement_also_clears_its_rollback_target() {
    let mut app = App::new();
    app.restore_goal(Some(crate::goal::Goal::new("old objective".into())), false);
    enter_goal_draft(&mut app, "/goal replacement");
    assert_eq!(
        app.on_key(key(KeyCode::Char('2'))),
        Action::Submit("replacement".into())
    );
    app.record_user_message("replacement");
    app.begin_stream();
    app.include_goal_guidance();
    enter_goal_draft(&mut app, "/goal clear");
    assert!(app.goal().is_none() && app.submitting_goal());
    assert!(app.block_prompt("declined"));
    assert!(app.goal().is_none(), "the cleared goal must stay cleared");
    assert_eq!(app.input.text(), "/goal replacement");
    assert!(app.history.iter().any(|item| matches!(item,
        HistoryItem::HookNote(note) if note.text.contains("cleared the conversation goal")
    )));
}

// --- the finish time (docs/screen/status-indicator.md *The finish time*) ---

/// 2026-12-18 23:14:05 UTC: the instant the turn-end clock reads.
const FINISHED_AT: i64 = 1_797_635_645;
const DAY: i64 = 86_400;

#[test]
fn the_finish_time_reads_the_clock_alone_on_the_same_day() {
    assert_eq!(
        format_finish_time(FINISHED_AT, FINISHED_AT, 0, 0),
        "11:14 PM"
    );
    // An hour later, still the same local day.
    assert_eq!(
        format_finish_time(FINISHED_AT, FINISHED_AT + 600, 0, 0),
        "11:14 PM"
    );
    // No leading zero, and noon and midnight read 12 (codex's `%-I`).
    let noon = FINISHED_AT - 11 * 3_600 - 9 * 60;
    assert_eq!(format_finish_time(noon, noon, 0, 0), "12:05 PM");
    let past_midnight = noon + 12 * 3_600 - 4 * 60 + 3_600 + 60;
    assert_eq!(
        format_finish_time(past_midnight, past_midnight, 0, 0),
        "1:02 AM"
    );
}

#[test]
fn the_finish_time_names_the_day_once_it_is_not_today() {
    let next_day = FINISHED_AT + DAY;
    assert_eq!(
        format_finish_time(FINISHED_AT, next_day, 0, 0),
        "Dec 18 at 11:14 PM"
    );
    // Past midnight is already another day, however few minutes on.
    assert_eq!(
        format_finish_time(FINISHED_AT, FINISHED_AT + 3_600, 0, 0),
        "Dec 18 at 11:14 PM"
    );
    // Another year names it too.
    assert_eq!(
        format_finish_time(FINISHED_AT - 365 * DAY, FINISHED_AT, 0, 0),
        "Dec 18, 2025 at 11:14 PM"
    );
}

#[test]
fn the_finish_time_reads_the_local_clock() {
    // Two hours east of UTC the 23:14 finish is 1:14 the next morning,
    // and that morning is today there.
    assert_eq!(
        format_finish_time(FINISHED_AT, FINISHED_AT, 7_200, 7_200),
        "1:14 AM"
    );
    // Each instant reads its own offset: a finish before a daylight-saving
    // change keeps the hour it had.
    assert_eq!(
        format_finish_time(FINISHED_AT - 7_200, FINISHED_AT, -3_600, 0),
        "8:14 PM"
    );
}

#[test]
fn a_finished_turn_records_when_it_finished() {
    let mut app = App::new();
    app.set_clock(|| STAMP.to_string());
    app.set_unix_clock(|| FINISHED_AT);
    app.set_local_offset(|_| 0);
    app.begin_stream();
    app.push_chunk("a reply");
    app.finish_stream();
    let summary = app.end_turn(3).expect("a turn was active");
    assert_eq!(summary.finished_at, Some(FINISHED_AT));
    assert_eq!(
        summary.timestamp, "11:14 PM",
        "the receipt's stamp is the finish on the local clock"
    );
}

#[test]
fn an_interrupted_turns_receipt_records_when_it_stopped() {
    let mut app = App::new();
    app.set_unix_clock(|| FINISHED_AT);
    app.set_local_offset(|_| -5 * 3_600);
    app.record_user_message("Hi");
    app.begin_stream();
    app.push_chunk("half a rep");
    let summary = interrupted_receipt(&mut app, 8).expect("a kept turn keeps its receipt");
    assert_eq!(summary.finished_at, Some(FINISHED_AT));
    assert_eq!(summary.timestamp, "6:14 PM");
}

#[test]
fn without_a_unix_clock_the_receipt_keeps_no_finish_time() {
    let mut app = App::new();
    app.set_clock(|| STAMP.to_string());
    app.begin_stream();
    app.finish_stream();
    let summary = app.end_turn(5).expect("a turn was active");
    assert_eq!(summary.finished_at, None);
    assert_eq!(summary.timestamp, STAMP, "stamped like every recorded item");
}
