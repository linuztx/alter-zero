//! The inline `AskUserQuestion` modal (`docs/tools/ask.md`): opening stashes the
//! composer, the tab/row navigation, single- and multi-select answers, the
//! free-text Other entry, the notes field, the Submit page, and the queueing
//! against the permission prompt.

use super::*;
use crate::ask::{AskDecision, AskOption, AskQuestion, AskRequest};
use crate::permission::{PermissionKind, PermissionRequest};

fn option(label: &str) -> AskOption {
    AskOption {
        label: label.to_string(),
        description: format!("{label} described"),
        preview: None,
    }
}

fn question(text: &str, header: &str, labels: &[&str], multi: bool) -> AskQuestion {
    AskQuestion {
        question: text.to_string(),
        header: header.to_string(),
        options: labels.iter().map(|l| option(l)).collect(),
        multi_select: multi,
    }
}

fn coffee_question() -> AskQuestion {
    question(
        "What's your favorite way to drink coffee?",
        "Coffee style",
        &["Black", "Latte", "Cold brew"],
        false,
    )
}

fn topics_question() -> AskQuestion {
    question(
        "Which of these tool features would you like to see demoed next? (pick any number)",
        "Demo topics",
        &["Preview panel", "Custom 'Other' input", "4-option question"],
        true,
    )
}

fn preview_question() -> AskQuestion {
    AskQuestion {
        question: "Which code style do you prefer for a simple greeting function?".to_string(),
        header: "Code style".to_string(),
        options: vec![
            AskOption {
                label: "Arrow function".to_string(),
                description: "Modern and terse".to_string(),
                preview: Some("const greet = (name) => {}".to_string()),
            },
            AskOption {
                label: "Function declaration".to_string(),
                description: "Classic".to_string(),
                preview: Some("function greet(name) {}".to_string()),
            },
        ],
        multi_select: false,
    }
}

fn request(id: &str, questions: Vec<AskQuestion>) -> AskRequest {
    AskRequest {
        id: id.to_string(),
        questions,
    }
}

/// Type `text` into the app one key at a time (the real composer path).
fn type_text(app: &mut App, text: &str) {
    for c in text.chars() {
        app.on_key(key(KeyCode::Char(c)));
    }
}

#[test]
fn a_request_replaces_the_composer_and_gives_the_draft_back_afterwards() {
    let mut app = App::new();
    type_text(&mut app, "half a thought");
    app.open_ask(request("ask_0", vec![coffee_question()]));
    assert!(app.ask().is_some());
    assert_eq!(
        app.input.text(),
        "",
        "the composer is cleared for the modal"
    );
    // Esc declines the whole call — the draft comes back with the resolution.
    let action = app.on_key(key(KeyCode::Esc));
    assert_eq!(
        action,
        Action::ResolveAsk {
            id: "ask_0".to_string(),
            decision: AskDecision::Declined,
        }
    );
    assert!(app.ask().is_none());
    assert_eq!(app.input.text(), "half a thought", "the draft came back");
}

#[test]
fn a_single_question_resolves_on_the_picked_option() {
    // A lone question has no Submit page: Enter on an option submits at once.
    let mut app = App::new();
    app.open_ask(request("ask_0", vec![coffee_question()]));
    app.on_key(key(KeyCode::Down)); // ❯ on “Latte”
    let action = app.on_key(key(KeyCode::Enter));
    let Action::ResolveAsk { id, decision } = action else {
        panic!("expected a resolution, got {action:?}");
    };
    assert_eq!(id, "ask_0");
    let AskDecision::Submitted(answers) = decision else {
        panic!("expected answers, got {decision:?}");
    };
    assert_eq!(answers.len(), 1);
    assert_eq!(
        answers[0].question,
        "What's your favorite way to drink coffee?"
    );
    assert_eq!(answers[0].labels, vec!["Latte".to_string()]);
}

#[test]
fn digits_jump_activate_the_numbered_rows() {
    // `1`..`3` are the options, `4` the Other row, `5` Chat about this.
    let mut app = App::new();
    app.open_ask(request("ask_0", vec![coffee_question()]));
    let action = app.on_key(key(KeyCode::Char('1')));
    let Action::ResolveAsk { decision, .. } = action else {
        panic!("digit 1 picks the first option, got {action:?}");
    };
    let AskDecision::Submitted(answers) = decision else {
        panic!("expected answers");
    };
    assert_eq!(answers[0].labels, vec!["Black".to_string()]);
    // `5` — Chat about this.
    let mut app = App::new();
    app.open_ask(request("ask_0", vec![coffee_question()]));
    let action = app.on_key(key(KeyCode::Char('5')));
    assert_eq!(
        action,
        Action::ResolveAsk {
            id: "ask_0".to_string(),
            decision: AskDecision::Chat,
        }
    );
}

#[test]
fn answering_a_question_advances_to_the_next_tab_then_the_submit_page() {
    let mut app = App::new();
    app.open_ask(request("ask_0", vec![coffee_question(), topics_question()]));
    let prompt = app.ask().unwrap();
    assert_eq!(prompt.tab, 0);
    assert!(prompt.has_submit_tab());
    assert_eq!(prompt.tab_count(), 3);
    // Pick “Black” — the modal moves to the multi-select question.
    assert_eq!(app.on_key(key(KeyCode::Char('1'))), Action::None);
    assert_eq!(app.ask().unwrap().tab, 1);
    // Toggle two options; the page stays put.
    app.on_key(key(KeyCode::Char('1')));
    app.on_key(key(KeyCode::Char('2')));
    assert_eq!(app.ask().unwrap().tab, 1);
    let state = &app.ask().unwrap().answers[1];
    assert!(state.selected.contains(&0) && state.selected.contains(&1));
    // Toggling again clears one.
    app.on_key(key(KeyCode::Char('2')));
    assert!(!app.ask().unwrap().answers[1].selected.contains(&1));
    app.on_key(key(KeyCode::Char('2'))); // …and back on
    // The multi-select confirms via its own Submit row (unnumbered): ↑/↓ to
    // it and Enter. (The digit jumps above seated the `❯` on the toggled row,
    // so the walk starts from there.)
    let question = topics_question();
    let rows = ask_rows(&question);
    let confirm_at = rows.iter().position(|r| *r == AskRow::Confirm).unwrap();
    let at = app.ask().unwrap().row;
    for _ in 0..confirm_at.saturating_sub(at) {
        app.on_key(key(KeyCode::Down));
    }
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::None);
    let prompt = app.ask().unwrap();
    assert!(prompt.on_submit_tab(), "the confirm advanced to Submit");
    // Submit page: Enter on “Submit answers” resolves with both questions.
    let action = app.on_key(key(KeyCode::Enter));
    let Action::ResolveAsk { decision, .. } = action else {
        panic!("expected the submission, got {action:?}");
    };
    let AskDecision::Submitted(answers) = decision else {
        panic!("expected answers");
    };
    assert_eq!(answers.len(), 2);
    assert_eq!(answers[0].labels, vec!["Black".to_string()]);
    assert_eq!(
        answers[1].labels,
        vec![
            "Preview panel".to_string(),
            "Custom 'Other' input".to_string()
        ]
    );
}

#[test]
fn arrows_and_tab_navigate_the_chip_strip() {
    let mut app = App::new();
    app.open_ask(request("ask_0", vec![coffee_question(), topics_question()]));
    app.on_key(key(KeyCode::Right));
    assert_eq!(app.ask().unwrap().tab, 1);
    app.on_key(key(KeyCode::Right));
    assert!(app.ask().unwrap().on_submit_tab());
    app.on_key(key(KeyCode::Right)); // clamped at the end
    assert!(app.ask().unwrap().on_submit_tab());
    app.on_key(key(KeyCode::Left));
    assert_eq!(app.ask().unwrap().tab, 1);
    // Tab wraps forward; Shift+Tab (BackTab) steps back.
    app.on_key(key(KeyCode::Tab));
    assert!(app.ask().unwrap().on_submit_tab());
    app.on_key(key(KeyCode::Tab));
    assert_eq!(app.ask().unwrap().tab, 0, "Tab wraps past the last page");
    app.on_key(key(KeyCode::BackTab));
    assert_eq!(
        app.ask().unwrap().tab,
        0,
        "BackTab clamps at the first page"
    );
}

#[test]
fn submitting_with_nothing_answered_walks_to_the_first_unanswered_question() {
    // “Handle if user submit but didn’t answer any question”: the Submit page
    // refuses an empty submission and moves to the question instead.
    let mut app = App::new();
    app.open_ask(request("ask_0", vec![coffee_question(), topics_question()]));
    app.on_key(key(KeyCode::Right));
    app.on_key(key(KeyCode::Right));
    assert!(app.ask().unwrap().on_submit_tab());
    let action = app.on_key(key(KeyCode::Enter)); // “Submit answers”
    assert_eq!(action, Action::None, "nothing to submit yet");
    assert_eq!(app.ask().unwrap().tab, 0, "walked to the first unanswered");
    // A partial submission is fine: answer only the first question, then
    // submit from the review page — the answers carry just that one.
    app.on_key(key(KeyCode::Char('1')));
    app.on_key(key(KeyCode::Right)); // topics → Submit
    assert!(app.ask().unwrap().on_submit_tab());
    let action = app.on_key(key(KeyCode::Enter));
    let Action::ResolveAsk { decision, .. } = action else {
        panic!("expected the partial submission, got {action:?}");
    };
    let AskDecision::Submitted(answers) = decision else {
        panic!("expected answers");
    };
    assert_eq!(answers.len(), 1, "only the answered question submits");
}

#[test]
fn the_submit_pages_cancel_row_declines() {
    let mut app = App::new();
    app.open_ask(request("ask_0", vec![coffee_question(), topics_question()]));
    app.on_key(key(KeyCode::Char('1'))); // answer, advance
    app.on_key(key(KeyCode::Right)); // → Submit page
    let action = app.on_key(key(KeyCode::Char('2'))); // Cancel
    assert_eq!(
        action,
        Action::ResolveAsk {
            id: "ask_0".to_string(),
            decision: AskDecision::Declined,
        }
    );
}

#[test]
fn the_other_row_takes_free_text_as_the_answer() {
    let mut app = App::new();
    app.open_ask(request("ask_0", vec![coffee_question()]));
    // Row 4 = “Type something.” — opens the entry field.
    assert_eq!(app.on_key(key(KeyCode::Char('4'))), Action::None);
    assert!(app.ask().unwrap().editing());
    type_text(&mut app, "My answer");
    let action = app.on_key(key(KeyCode::Enter));
    let Action::ResolveAsk { decision, .. } = action else {
        panic!("a single question resolves on the accepted Other, got {action:?}");
    };
    let AskDecision::Submitted(answers) = decision else {
        panic!("expected answers");
    };
    assert_eq!(answers[0].labels, vec!["My answer".to_string()]);
}

#[test]
fn escaping_the_other_entry_keeps_the_typed_text_without_choosing_it() {
    let mut app = App::new();
    app.open_ask(request("ask_0", vec![coffee_question(), topics_question()]));
    app.on_key(key(KeyCode::Char('4')));
    type_text(&mut app, "half typed");
    app.on_key(key(KeyCode::Esc));
    let prompt = app.ask().unwrap();
    assert!(!prompt.editing(), "Esc backs out to the option list");
    assert_eq!(prompt.answers[0].other, "half typed", "the text is kept");
    assert!(!prompt.answers[0].other_chosen, "…but not chosen");
    assert!(app.ask().is_some(), "the modal is still up");
    // Re-opening the field shows the kept draft.
    app.on_key(key(KeyCode::Char('4')));
    assert_eq!(app.input.text(), "half typed");
}

#[test]
fn a_multi_select_other_becomes_a_checked_entry() {
    let mut app = App::new();
    app.open_ask(request("ask_0", vec![topics_question()]));
    app.on_key(key(KeyCode::Char('1'))); // toggle “Preview panel”
    app.on_key(key(KeyCode::Char('4'))); // the Other row
    type_text(&mut app, "My topic");
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::None, "stays open");
    let prompt = app.ask().unwrap();
    assert!(prompt.answers[0].other_chosen);
    // Confirm via the Submit row → the lone question resolves.
    let rows = ask_rows(&topics_question());
    let confirm_at = rows.iter().position(|r| *r == AskRow::Confirm).unwrap();
    let prompt = app.ask().unwrap();
    assert!(confirm_at >= prompt.row);
    for _ in 0..(confirm_at - prompt.row) {
        app.on_key(key(KeyCode::Down));
    }
    let action = app.on_key(key(KeyCode::Enter));
    let Action::ResolveAsk { decision, .. } = action else {
        panic!("expected the submission, got {action:?}");
    };
    let AskDecision::Submitted(answers) = decision else {
        panic!("expected answers");
    };
    assert_eq!(
        answers[0].labels,
        vec!["Preview panel".to_string(), "My topic".to_string()]
    );
}

#[test]
fn notes_open_with_n_on_a_preview_question_and_ride_the_answer() {
    let mut app = App::new();
    app.open_ask(request("ask_0", vec![preview_question()]));
    assert_eq!(app.on_key(key(KeyCode::Char('n'))), Action::None);
    assert!(app.ask().unwrap().editing(), "n opens the notes field");
    type_text(&mut app, "prefer terse");
    app.on_key(key(KeyCode::Esc)); // back to selecting, text kept
    assert_eq!(app.ask().unwrap().answers[0].notes, "prefer terse");
    let action = app.on_key(key(KeyCode::Char('1')));
    let Action::ResolveAsk { decision, .. } = action else {
        panic!("expected the submission, got {action:?}");
    };
    let AskDecision::Submitted(answers) = decision else {
        panic!("expected answers");
    };
    assert_eq!(answers[0].notes.as_deref(), Some("prefer terse"));
    assert_eq!(
        answers[0].preview.as_deref(),
        Some("const greet = (name) => {}"),
        "the picked option's preview rides the annotation"
    );
}

#[test]
fn n_is_inert_on_a_question_without_previews() {
    let mut app = App::new();
    app.open_ask(request("ask_0", vec![coffee_question()]));
    app.on_key(key(KeyCode::Char('n')));
    assert!(
        !app.ask().unwrap().editing(),
        "no previews — no notes field"
    );
}

#[test]
fn an_ask_arriving_while_a_permission_prompt_is_open_queues_behind_it() {
    let mut app = App::new();
    app.open_permission(PermissionRequest {
        id: "perm_0".to_string(),
        kind: PermissionKind::Write,
        target: "a.py".to_string(),
        body: String::new(),
        detail: None,
        agent: None,
        agent_id: None,
        check_failure: None,
    });
    app.open_ask(request("ask_0", vec![coffee_question()]));
    assert!(app.permission().is_some(), "the prompt keeps the screen");
    assert!(app.ask().is_none(), "the ask waits its turn");
    // Answering the permission opens the queued ask.
    app.on_key(key(KeyCode::Char('1')));
    assert!(app.permission().is_none());
    assert!(app.ask().is_some(), "the queued ask opened");
}

#[test]
fn a_permission_arriving_while_the_ask_is_open_queues_behind_it() {
    let mut app = App::new();
    app.open_ask(request("ask_0", vec![coffee_question()]));
    app.open_permission(PermissionRequest {
        id: "perm_0".to_string(),
        kind: PermissionKind::Write,
        target: "a.py".to_string(),
        body: String::new(),
        detail: None,
        agent: None,
        agent_id: None,
        check_failure: None,
    });
    assert!(app.ask().is_some(), "the modal keeps the screen");
    assert!(app.permission().is_none());
    // Resolving the ask opens the queued permission.
    app.on_key(key(KeyCode::Char('1')));
    assert!(app.ask().is_none());
    assert!(app.permission().is_some(), "the queued permission opened");
}

#[test]
fn clearing_abandons_the_open_and_queued_asks() {
    let mut app = App::new();
    app.open_ask(request("ask_0", vec![coffee_question()]));
    app.open_ask(request("ask_1", vec![coffee_question()])); // queues
    app.clear_conversation();
    assert!(app.ask().is_none());
    let abandoned = app.take_abandoned_asks();
    assert!(
        abandoned.contains(&"ask_0".to_string()),
        "got {abandoned:?}"
    );
    assert!(
        abandoned.contains(&"ask_1".to_string()),
        "got {abandoned:?}"
    );
    assert!(app.take_abandoned_asks().is_empty(), "the drain empties");
}

#[test]
fn shift_enter_and_ctrl_j_break_lines_in_the_entry_and_the_answer_keeps_them() {
    let mut app = App::new();
    app.open_ask(request("ask_0", vec![coffee_question()]));
    app.on_key(key(KeyCode::Char('4')));
    type_text(&mut app, "first");
    app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::SHIFT));
    type_text(&mut app, "second");
    app.on_key(KeyEvent::new(KeyCode::Char('j'), KeyModifiers::CONTROL));
    type_text(&mut app, "third");
    let action = app.on_key(key(KeyCode::Enter));
    let Action::ResolveAsk { decision, .. } = action else {
        panic!("expected the submission, got {action:?}");
    };
    let AskDecision::Submitted(answers) = decision else {
        panic!("expected answers");
    };
    assert_eq!(
        answers[0].labels,
        vec!["first\nsecond\nthird".to_string()],
        "the newlines survive into the answer"
    );
}

#[test]
fn a_large_paste_collapses_to_a_placeholder_and_expands_on_accept() {
    let big = "y".repeat(1500);
    let mut app = App::new();
    app.open_ask(request("ask_0", vec![coffee_question()]));
    app.on_key(key(KeyCode::Char('4')));
    app.paste_into_ask(&big);
    assert_eq!(
        app.input.text(),
        "[Pasted Content 1500 chars]",
        "the entry shows the compact placeholder"
    );
    let action = app.on_key(key(KeyCode::Enter));
    let Action::ResolveAsk { decision, .. } = action else {
        panic!("expected the submission, got {action:?}");
    };
    let AskDecision::Submitted(answers) = decision else {
        panic!("expected answers");
    };
    assert_eq!(
        answers[0].labels,
        vec![big],
        "the real text was spliced back"
    );
    assert!(app.pasted.is_empty(), "the entry's pair was consumed");
}

#[test]
fn an_entry_paste_never_eats_the_stashed_drafts_pairs() {
    // The composer draft holds its own large paste when the modal lands; the
    // entry's paste and accept must consume only the ENTRY's pair, so the
    // draft still expands to its real text when it is eventually sent.
    let draft_big = "d".repeat(1200);
    let entry_big = "e".repeat(1500);
    let mut app = App::new();
    app.on_paste(&draft_big);
    assert_eq!(app.input.text(), "[Pasted Content 1200 chars]");
    app.open_ask(request("ask_0", vec![coffee_question()]));
    app.on_key(key(KeyCode::Char('4')));
    app.paste_into_ask(&entry_big);
    let action = app.on_key(key(KeyCode::Enter)); // accept → resolves (lone question)
    assert!(matches!(action, Action::ResolveAsk { .. }));
    assert_eq!(
        app.input.text(),
        "[Pasted Content 1200 chars]",
        "the draft came back, placeholder intact"
    );
    assert_eq!(app.take_input(), draft_big, "…still backed by its own pair");
}

#[test]
fn a_paste_on_the_option_menu_is_swallowed() {
    let mut app = App::new();
    app.open_ask(request("ask_0", vec![coffee_question()]));
    app.paste_into_ask("stray paste");
    assert_eq!(app.input.text(), "", "the hidden composer stays clean");
    assert!(app.ask().is_some(), "and the modal is untouched");
}

#[test]
fn backspace_deletes_a_pasted_placeholder_atomically_in_the_entry() {
    let mut app = App::new();
    app.open_ask(request("ask_0", vec![coffee_question()]));
    app.on_key(key(KeyCode::Char('4')));
    app.paste_into_ask(&"z".repeat(1100));
    assert!(app.input.text().starts_with("[Pasted Content"));
    app.on_key(key(KeyCode::Backspace));
    assert_eq!(
        app.input.text(),
        "",
        "one keystroke removed the whole placeholder"
    );
    assert!(app.pasted.is_empty(), "…and dropped its pair");
}

#[test]
fn ctrl_c_on_the_modal_declines_like_esc() {
    let mut app = App::new();
    type_text(&mut app, "draft");
    app.open_ask(request("ask_0", vec![coffee_question()]));
    let action = app.on_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL));
    assert_eq!(
        action,
        Action::ResolveAsk {
            id: "ask_0".to_string(),
            decision: AskDecision::Declined,
        }
    );
    assert_eq!(app.input.text(), "draft", "the draft survives");
}

#[test]
fn arrows_wrap_the_rows_at_both_ends() {
    let mut app = App::new();
    app.open_ask(request("ask_0", vec![coffee_question()]));
    // Rows: the 3 options, the Other row, Chat about this.
    let rows = ask_rows(&coffee_question()).len();
    app.on_key(key(KeyCode::Up));
    assert_eq!(
        app.ask().unwrap().row,
        rows - 1,
        "Up from the first row wraps to the last"
    );
    app.on_key(key(KeyCode::Down));
    assert_eq!(
        app.ask().unwrap().row,
        0,
        "Down from the last row wraps back to the first"
    );
}

// ===== The read-only overlays stay reachable (docs/tools/ask.md) =====

#[test]
fn the_read_only_overlays_open_over_an_open_question() {
    // The permission prompt's rule, in its sibling modal: a question about
    // the conversation must not lock the two views that show it.
    let mut app = App::new();
    type_text(&mut app, "half a thought");
    app.open_ask(request("ask_0", vec![coffee_question()]));
    assert_eq!(app.on_key(ctrl('o')), Action::ToggleToolView);
    assert_eq!(app.view, View::ToolOutput);
    assert!(app.ask().is_some(), "the question is still waiting");
    assert_eq!(app.on_key(ctrl('o')), Action::ToggleToolView);
    assert_eq!(app.view, View::Conversation);
    assert_eq!(app.on_key(ctrl('d')), Action::ToggleContextDebug);
    assert_eq!(app.view, View::ContextDebug);
    assert!(app.ask().is_some());
    assert_eq!(app.on_key(ctrl('d')), Action::ToggleContextDebug);
    assert_eq!(app.view, View::Conversation);
    assert_eq!(app.input.text(), "", "the stashed draft stayed stashed");
    assert!(!app.overlay_esc_backtracks(), "…and it blocks a backtrack");
}

#[test]
fn the_overlays_reach_through_the_free_text_entry_too() {
    // The `Type something.` row is a live composer field, like the permission
    // prompt's amend field — and neither key edits text, so both open over it
    // and what was typed is still there on the way back.
    let mut app = App::new();
    app.open_ask(request("ask_0", vec![coffee_question()]));
    app.on_key(key(KeyCode::Char('4'))); // the auto-added `Type something.` row
    assert!(
        app.ask().is_some_and(AskPrompt::editing),
        "precondition: the entry is open"
    );
    type_text(&mut app, "iced");
    for (global, view) in [
        (ctrl('o'), View::ToolOutput),
        (ctrl('d'), View::ContextDebug),
    ] {
        app.on_key(global);
        assert_eq!(app.view, view, "{global:?} opened its view");
        app.on_key(global);
        assert_eq!(app.view, View::Conversation);
        assert!(
            app.ask().is_some_and(AskPrompt::editing),
            "still in the entry after {global:?}"
        );
        assert_eq!(app.input.text(), "iced", "the typed answer survived");
    }
}

#[test]
fn the_question_still_swallows_every_other_ctrl_key() {
    // The reach-through is exactly two keys wide.
    let mut app = App::new();
    app.open_ask(request("ask_0", vec![coffee_question()]));
    for c in ['z', 'r', 't', 'v'] {
        assert_eq!(app.on_key(ctrl(c)), Action::None, "ctrl+{c}");
        assert_eq!(app.view, View::Conversation);
        assert!(app.ask().is_some());
    }
}

#[test]
fn a_question_takes_the_footer_selections_with_the_composer() {
    // `open_permission`'s rule in the sibling modal: the question paints over
    // the footer, so a lit ↓ indicator would come back armed at the close.
    let mut app = app_with_shells(&["sleep 30"]);
    app.on_key(key(KeyCode::Down));
    assert!(
        app.background_focused(),
        "precondition: the indicator is lit"
    );
    app.open_ask(request("ask_0", vec![coffee_question()]));
    assert!(!app.background_focused());
    app.on_key(key(KeyCode::Esc));
    assert!(app.ask().is_none());
    assert!(!app.background_focused(), "…and does not come back armed");
}

// ===== The idle timeout (docs/tools/ask.md) =====

fn permission(id: &str) -> PermissionRequest {
    PermissionRequest {
        id: id.to_string(),
        kind: PermissionKind::Write,
        target: "a.py".to_string(),
        body: String::new(),
        detail: None,
        agent: None,
        agent_id: None,
        check_failure: None,
    }
}

#[test]
fn an_idle_question_expires_unanswered_and_gives_the_draft_back() {
    let mut app = App::new();
    type_text(&mut app, "half a thought");
    app.open_ask(request("ask_0", vec![coffee_question()]));
    assert!(app.has_pending_asks());
    let after = std::time::Duration::from_secs(600);
    assert_eq!(
        app.expire_asks(after),
        vec![(
            "ask_0".to_string(),
            AskDecision::TimedOut {
                answers: Vec::new(),
                after,
            },
        )]
    );
    assert!(app.ask().is_none(), "the modal closed");
    assert!(!app.has_pending_asks());
    assert_eq!(app.input.text(), "half a thought", "the draft came back");
    assert!(app.expire_asks(after).is_empty(), "nothing left to expire");
}

#[test]
fn an_expiry_keeps_what_was_answered_before_the_user_left() {
    let mut app = App::new();
    app.open_ask(request("ask_0", vec![coffee_question(), topics_question()]));
    app.on_key(key(KeyCode::Char('2'))); // Latte, on to the topics page
    let after = std::time::Duration::from_secs(3);
    let resolutions = app.expire_asks(after);
    assert_eq!(resolutions.len(), 1, "got {resolutions:?}");
    let (id, decision) = &resolutions[0];
    let AskDecision::TimedOut {
        answers,
        after: waited,
    } = decision
    else {
        panic!("expected a timeout, got {decision:?}");
    };
    assert_eq!(id, "ask_0");
    assert_eq!(*waited, after);
    assert_eq!(answers.len(), 1, "only the answered question rides");
    assert_eq!(answers[0].question, coffee_question().question);
    assert_eq!(answers[0].labels, vec!["Latte".to_string()]);
}

#[test]
fn an_expiry_mid_entry_drops_the_unaccepted_text_and_its_paste() {
    // The Other field was open, a large paste in it, when the user left:
    // nothing there was accepted, so none of it is an answer — and the
    // entry's paste pair goes with it while the draft keeps its own.
    let draft_big = "d".repeat(1200);
    let mut app = App::new();
    app.on_paste(&draft_big);
    app.open_ask(request("ask_0", vec![coffee_question()]));
    app.on_key(key(KeyCode::Char('4'))); // the Other entry
    app.paste_into_ask(&"e".repeat(1500));
    let resolutions = app.expire_asks(std::time::Duration::from_secs(600));
    assert!(
        matches!(
            resolutions.as_slice(),
            [(_, AskDecision::TimedOut { answers, .. })] if answers.is_empty()
        ),
        "got {resolutions:?}"
    );
    assert_eq!(app.input.text(), "[Pasted Content 1200 chars]");
    assert_eq!(app.pasted.len(), 1, "only the draft's pair is left");
    assert_eq!(app.take_input(), draft_big);
}

#[test]
fn an_expiry_releases_a_question_queued_behind_a_permission_prompt() {
    // The user is away while a background agent's permission prompt holds
    // the screen: the main turn's queued question expires too, so that agent
    // keeps working, while the prompt stays up for the user to answer.
    let mut app = App::new();
    app.open_permission(permission("perm_0"));
    app.open_ask(request("ask_0", vec![coffee_question()]));
    assert!(app.has_pending_asks(), "a queued question is pending too");
    let resolutions = app.expire_asks(std::time::Duration::from_secs(600));
    assert_eq!(resolutions.len(), 1);
    assert_eq!(resolutions[0].0, "ask_0");
    assert!(app.permission().is_some(), "the prompt is untouched");
    assert!(!app.has_pending_asks());
    // Answering the prompt later opens nothing stale behind it.
    app.on_key(key(KeyCode::Char('1')));
    assert!(app.permission().is_none());
    assert!(app.ask().is_none());
}

#[test]
fn an_expiry_opens_the_permission_queued_behind_the_question() {
    let mut app = App::new();
    app.open_ask(request("ask_0", vec![coffee_question()]));
    app.open_permission(permission("perm_0"));
    let resolutions = app.expire_asks(std::time::Duration::from_secs(600));
    assert_eq!(resolutions.len(), 1);
    assert!(app.ask().is_none());
    assert!(app.permission().is_some(), "the queued permission opened");
}

#[test]
fn the_countdown_rides_the_open_question_only() {
    let mut app = App::new();
    // Nothing open: a no-op rather than a stale value for the next question.
    app.set_ask_remaining(Some(std::time::Duration::from_secs(5)));
    app.open_ask(request("ask_0", vec![coffee_question()]));
    assert_eq!(
        app.ask().unwrap().remaining,
        None,
        "the boundary injects it per draw"
    );
    app.set_ask_remaining(Some(std::time::Duration::from_secs(581)));
    assert_eq!(
        app.ask().unwrap().remaining,
        Some(std::time::Duration::from_secs(581))
    );
    app.set_ask_remaining(None);
    assert_eq!(app.ask().unwrap().remaining, None);
}

#[test]
fn the_attached_answer_field_uses_only_submitted_text_and_restores_the_host_draft() {
    let mut app = App::new();
    app.input.set_text("private host message");
    app.open_ask(request("ask_0", vec![coffee_question()]));
    app.set_controlled_elsewhere(true);
    app.attached_gate_key(KeyCode::Char('4'));
    assert!(app.ask().unwrap().editing());
    assert!(app.input.is_empty());
    let Some(Action::ResolveAsk {
        decision: AskDecision::Submitted(answers),
        ..
    }) = app.attached_answer("Oat latte".into())
    else {
        panic!("answer not submitted")
    };
    assert_eq!(answers[0].labels, ["Oat latte"]);
    assert_eq!(app.input.text(), "private host message");
    assert!(app.attached_answer("stale".into()).is_none());
}

#[test]
fn reopening_a_remote_other_answer_does_not_seed_the_host_editor() {
    let mut app = App::new();
    app.open_ask(request("ask_0", vec![coffee_question(), topics_question()]));
    app.set_controlled_elsewhere(true);
    app.attached_gate_key(KeyCode::Char('4'));
    app.attached_answer("first answer".into());
    app.attached_gate_key(KeyCode::BackTab);
    app.attached_gate_key(KeyCode::Char('4'));
    assert!(app.input.is_empty());
    assert_eq!(app.attached_answer("corrected".into()), Some(Action::None));
    assert_eq!(app.ask().unwrap().answers[0].other, "corrected");
}
