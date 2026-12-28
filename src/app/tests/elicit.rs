//! The modal for what an MCP server asks the user
//! (`docs/extensions/mcp-elicitation.md`): a yes or a no, a lone field, a form
//! of several with its review, a page to visit, and the questions that wait,
//! are taken back or end by themselves.

use std::collections::BTreeSet;

use serde_json::{Value, json};

use super::*;
use crate::ask::{AskDecision, AskOption, AskQuestion, AskRequest};
use crate::llm::mcp::McpQuestion;
use crate::mcp::{ElicitAnswer, parse_elicitation};
use crate::permission::{PermissionKind, PermissionRequest};

/// A question from the `docs` server, as its request's `params` ask it.
fn question(params: &Value) -> McpQuestion {
    McpQuestion::asked_by("docs", parse_elicitation(params).expect("it can be asked"))
}

fn form(properties: Value, required: &[&str]) -> McpQuestion {
    question(&json!({
        "message": "Which one?",
        "requestedSchema": {
            "type": "object", "properties": properties, "required": required,
        },
    }))
}

fn approval() -> McpQuestion {
    form(json!({}), &[])
}

fn page(id: &str) -> McpQuestion {
    question(&json!({
        "mode": "url", "message": "Connect your calendar.",
        "url": "https://example.com/connect", "elicitationId": id,
    }))
}

/// A form with a typed field and a pick, both of them wanted.
fn ticket() -> McpQuestion {
    form(
        json!({
            "name": {"type": "string", "title": "Name"},
            "level": {"enum": ["low", "high"], "title": "Level"},
        }),
        &["name", "level"],
    )
}

fn asking(question: McpQuestion) -> App {
    let mut app = App::new();
    app.open_elicit(question);
    app
}

fn press(app: &mut App, code: KeyCode) -> Action {
    app.on_key(key(code))
}

fn ctrl(app: &mut App, c: char) -> Action {
    app.on_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL))
}

fn type_text(app: &mut App, text: &str) {
    for c in text.chars() {
        assert_eq!(press(app, KeyCode::Char(c)), Action::None);
    }
}

/// What `action` answers a server's question with.
#[track_caller]
fn answer(action: Action) -> ElicitAnswer {
    match action {
        Action::AnswerMcpQuestion { answer, .. } => answer,
        other => panic!("expected an answer, got {other:?}"),
    }
}

#[track_caller]
fn sent(action: Action) -> Value {
    match answer(action) {
        ElicitAnswer::Accept(Some(values)) => Value::Object(values),
        other => panic!("expected values, got {other:?}"),
    }
}

fn row(app: &App) -> ElicitRow {
    let prompt = app.elicit().expect("a question is open");
    prompt.rows()[prompt.row]
}

fn problem(app: &App) -> Option<&str> {
    app.elicit().expect("still open").problem.as_deref()
}

#[test]
fn a_question_takes_the_box_and_gives_the_draft_back() {
    let mut app = App::new();
    type_text(&mut app, "half a thought");
    let asked = approval();
    app.open_elicit(asked.clone());
    assert!(app.modal_open());
    assert_eq!(app.input.text(), "");
    assert_eq!(
        press(&mut app, KeyCode::Esc),
        Action::AnswerMcpQuestion {
            question: asked,
            answer: ElicitAnswer::Cancel,
        }
    );
    assert!(app.elicit().is_none());
    assert_eq!(app.input.text(), "half a thought");
}

#[test]
fn a_question_that_only_wants_a_yes_takes_one_or_a_no() {
    let mut app = asking(approval());
    assert_eq!(row(&app), ElicitRow::Accept);
    assert_eq!(sent(press(&mut app, KeyCode::Enter)), json!({}));

    let mut app = asking(approval());
    press(&mut app, KeyCode::Down);
    assert_eq!(
        answer(press(&mut app, KeyCode::Enter)),
        ElicitAnswer::Decline
    );

    let mut app = asking(approval());
    assert_eq!(sent(press(&mut app, KeyCode::Char('1'))), json!({}));
    let mut app = asking(approval());
    assert_eq!(
        answer(press(&mut app, KeyCode::Char('2'))),
        ElicitAnswer::Decline
    );
}

#[test]
fn a_lone_pick_is_answered_by_picking() {
    let sure = || {
        form(
            json!({"sure": {"type": "boolean", "title": "Sure?"}}),
            &["sure"],
        )
    };
    let mut app = asking(sure());
    assert_eq!(
        app.elicit().expect("open").rows(),
        [
            ElicitRow::Option(0),
            ElicitRow::Option(1),
            ElicitRow::Decline
        ]
    );
    assert_eq!(sent(press(&mut app, KeyCode::Enter)), json!({"sure": true}));
    let mut app = asking(sure());
    assert_eq!(
        sent(press(&mut app, KeyCode::Char('2'))),
        json!({"sure": false})
    );
    // ↑ from the first row wraps to the last, the way out.
    let mut app = asking(sure());
    press(&mut app, KeyCode::Up);
    assert_eq!(row(&app), ElicitRow::Decline);
    assert_eq!(
        answer(press(&mut app, KeyCode::Enter)),
        ElicitAnswer::Decline
    );
}

#[test]
fn a_pick_that_may_stay_empty_offers_that() {
    let mut app = asking(form(
        json!({"level": {"enum": ["low", "high"], "default": "high"}}),
        &[],
    ));
    assert_eq!(
        row(&app),
        ElicitRow::Option(1),
        "the default is highlighted"
    );
    press(&mut app, KeyCode::Down);
    assert_eq!(row(&app), ElicitRow::Empty);
    assert_eq!(sent(press(&mut app, KeyCode::Enter)), json!({}));
}

#[test]
fn a_lone_text_is_typed_and_sent() {
    let mut app = asking(form(json!({"name": {"type": "string"}}), &["name"]));
    assert!(app.elicit().expect("open").typing());
    type_text(&mut app, "Ada");
    assert_eq!(app.input.text(), "Ada");
    assert_eq!(
        sent(press(&mut app, KeyCode::Enter)),
        json!({"name": "Ada"})
    );
    assert_eq!(app.input.text(), "");
}

#[test]
fn a_value_that_cant_be_sent_says_what_to_change() {
    let mut app = asking(form(
        json!({"mail": {"type": "string", "format": "email"}}),
        &["mail"],
    ));
    assert_eq!(press(&mut app, KeyCode::Enter), Action::None);
    assert_eq!(problem(&app), Some("This one is required"));
    type_text(&mut app, "ada");
    assert_eq!(problem(&app), None, "typing is an answer to it");
    assert_eq!(press(&mut app, KeyCode::Enter), Action::None);
    assert!(problem(&app).is_some());
    assert_eq!(app.input.text(), "ada", "what was typed stays");
    type_text(&mut app, "@example.com");
    assert_eq!(
        sent(press(&mut app, KeyCode::Enter)),
        json!({"mail": "ada@example.com"})
    );
}

#[test]
fn a_default_is_there_to_be_changed() {
    let mut app = asking(form(
        json!({"count": {"type": "integer", "default": 20}}),
        &["count"],
    ));
    assert_eq!(app.input.text(), "20");
    press(&mut app, KeyCode::Backspace);
    type_text(&mut app, "5");
    assert_eq!(sent(press(&mut app, KeyCode::Enter)), json!({"count": 25}));
}

#[test]
fn a_list_is_sent_as_it_was_suggested() {
    let names = json!(["Smith, Jane"]);
    let mut app = asking(form(
        json!({"names": {
            "type": "array", "items": {"type": "string"}, "maxItems": 1, "default": names,
        }}),
        &["names"],
    ));
    assert_eq!(app.input.text(), "\"Smith, Jane\"");
    assert_eq!(
        sent(press(&mut app, KeyCode::Enter)),
        json!({"names": names})
    );
}

#[test]
fn an_empty_text_is_sent_once_it_is_confirmed() {
    let mut app = asking(form(json!({"note": {"type": "string"}}), &["note"]));
    assert_eq!(press(&mut app, KeyCode::Enter), Action::None);
    let again = "This one is required — press Enter again to leave it empty";
    assert_eq!(problem(&app), Some(again));
    // Typing takes it back.
    type_text(&mut app, "a");
    press(&mut app, KeyCode::Backspace);
    assert_eq!(press(&mut app, KeyCode::Enter), Action::None);
    assert_eq!(problem(&app), Some(again));
    assert_eq!(sent(press(&mut app, KeyCode::Enter)), json!({"note": ""}));
}

/// The Enter that confirms is the one right after it was asked for.
#[test]
fn an_empty_text_is_asked_for_again_after_going_elsewhere() {
    let fields = json!({"note": {"type": "string"}, "tag": {"type": "string"}});
    let mut app = asking(form(fields, &["note"]));
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::BackTab);
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.elicit().expect("open").tab, 0);
    assert!(problem(&app).is_some());
}

#[test]
fn an_empty_text_that_is_suggested_is_sent_as_it_is() {
    let note = json!({"note": {"type": "string", "default": "", "maxLength": 0}});
    let mut app = asking(form(note, &["note"]));
    assert_eq!(sent(press(&mut app, KeyCode::Enter)), json!({"note": ""}));
}

#[test]
fn an_empty_text_stays_one_until_it_is_typed_into() {
    for typed in ["", "hi"] {
        let fields = json!({"note": {"type": "string"}, "tag": {"type": "string"}});
        let mut app = asking(form(fields, &["note"]));
        press(&mut app, KeyCode::Enter);
        press(&mut app, KeyCode::Enter);
        assert_eq!(app.elicit().expect("open").tab, 1);
        // Back on its page, and on to the review: it needs no other Enter.
        press(&mut app, KeyCode::BackTab);
        type_text(&mut app, typed);
        press(&mut app, KeyCode::BackTab);
        assert!(app.elicit().expect("open").on_review());
        assert_eq!(
            sent(press(&mut app, KeyCode::Enter)),
            json!({"note": typed})
        );
    }
}

/// The review leads to the field, where one more Enter is the answer.
#[test]
fn submitting_asks_for_an_empty_text_where_it_is() {
    let fields = json!({"note": {"type": "string"}, "tag": {"type": "string"}});
    let mut app = asking(form(fields, &["note"]));
    press(&mut app, KeyCode::BackTab);
    assert_eq!(press(&mut app, KeyCode::Enter), Action::None);
    assert_eq!(app.elicit().expect("open").tab, 0);
    assert!(problem(&app).is_some());
    press(&mut app, KeyCode::Enter);
    assert_eq!(problem(&app), None);
    press(&mut app, KeyCode::BackTab);
    press(&mut app, KeyCode::BackTab);
    assert_eq!(sent(press(&mut app, KeyCode::Enter)), json!({"note": ""}));
}

#[test]
fn none_of_them_is_an_answer_where_the_server_takes_it() {
    for items in [json!({"enum": ["ui", "cli"]}), json!({"type": "string"})] {
        let extras = json!({"extras": {"type": "array", "items": items}});
        let mut app = asking(form(extras, &["extras"]));
        // Past the options, to the row that sends them.
        if !app.elicit().expect("open").typing() {
            press(&mut app, KeyCode::Down);
            press(&mut app, KeyCode::Down);
        }
        assert_eq!(
            sent(press(&mut app, KeyCode::Enter)),
            json!({"extras": []}),
            "{items}"
        );
    }
}

#[test]
fn several_fields_are_a_page_each_and_a_review_at_the_end() {
    let mut app = asking(ticket());
    assert_eq!(app.elicit().expect("open").pages(), 3);
    type_text(&mut app, "Ada");
    assert_eq!(press(&mut app, KeyCode::Enter), Action::None);
    assert_eq!(app.elicit().expect("open").tab, 1);
    assert_eq!(app.input.text(), "", "the pick has nothing typed");
    assert_eq!(press(&mut app, KeyCode::Char('2')), Action::None);
    let prompt = app.elicit().expect("open");
    assert!(prompt.on_review(), "nothing is sent before the review");
    assert_eq!(prompt.rows(), [ElicitRow::Accept, ElicitRow::Decline]);
    assert_eq!(
        sent(press(&mut app, KeyCode::Enter)),
        json!({"name": "Ada", "level": "high"})
    );
}

#[test]
fn what_was_typed_is_kept_between_the_pages() {
    let mut app = asking(ticket());
    type_text(&mut app, "Ad");
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Tab);
    assert!(app.elicit().expect("open").on_review());
    press(&mut app, KeyCode::Tab);
    assert_eq!(app.elicit().expect("open").tab, 0, "Tab goes round");
    assert_eq!(app.input.text(), "Ad");
    type_text(&mut app, "a");
    press(&mut app, KeyCode::BackTab);
    assert!(app.elicit().expect("open").on_review(), "and back round");
    press(&mut app, KeyCode::Left);
    press(&mut app, KeyCode::Left);
    assert_eq!(app.input.text(), "Ada");
    // In a text the arrows are the caret's.
    press(&mut app, KeyCode::Left);
    assert_eq!(app.elicit().expect("open").tab, 0);
    assert_eq!(app.input.cursor(), 2);
}

#[test]
fn submitting_goes_to_the_field_that_still_needs_an_answer() {
    let mut app = asking(ticket());
    type_text(&mut app, "Ada");
    press(&mut app, KeyCode::BackTab);
    assert_eq!(press(&mut app, KeyCode::Enter), Action::None);
    assert_eq!(app.elicit().expect("open").tab, 1);
    assert_eq!(problem(&app), Some("This one is required"));
    press(&mut app, KeyCode::Char('1'));
    assert_eq!(problem(&app), None);
    assert_eq!(
        sent(press(&mut app, KeyCode::Char('1'))),
        json!({"name": "Ada", "level": "low"})
    );
}

#[test]
fn any_number_of_options_are_ticked_and_confirmed() {
    let mut app = asking(form(
        json!({"tags": {
            "type": "array", "items": {"enum": ["a", "b", "c"]},
            "default": ["b"], "minItems": 2,
        }}),
        &["tags"],
    ));
    let ticked = |app: &App| match &app.elicit().expect("open").answers[0] {
        ElicitDraft::Picked(picked) => picked.clone(),
        other => panic!("typed: {other:?}"),
    };
    assert_eq!(row(&app), ElicitRow::Option(0));
    assert_eq!(ticked(&app), BTreeSet::from([1]));
    let confirm = |app: &mut App| {
        while row(app) != ElicitRow::Confirm {
            press(app, KeyCode::Down);
        }
        press(app, KeyCode::Enter)
    };
    assert_eq!(confirm(&mut app), Action::None);
    assert!(problem(&app).is_some(), "one is not enough");
    press(&mut app, KeyCode::Char('3'));
    assert_eq!(
        row(&app),
        ElicitRow::Option(2),
        "the digit is where you are"
    );
    assert_eq!(problem(&app), None);
    press(&mut app, KeyCode::Char(' '));
    assert_eq!(ticked(&app), BTreeSet::from([1]), "Space unticks it");
    press(&mut app, KeyCode::Enter);
    assert_eq!(ticked(&app), BTreeSet::from([1, 2]));
    assert_eq!(sent(confirm(&mut app)), json!({"tags": ["b", "c"]}));
}

#[test]
fn a_page_to_visit_is_copied_and_then_said_to_be_done() {
    let mut app = asking(page("e1"));
    assert_eq!(
        press(&mut app, KeyCode::Char('c')),
        Action::CopyLink("https://example.com/connect".to_string())
    );
    assert!(app.elicit().is_some(), "copying it answers nothing");
    assert_eq!(
        answer(press(&mut app, KeyCode::Enter)),
        ElicitAnswer::Accept(None)
    );
    let mut app = asking(page("e1"));
    assert_eq!(
        answer(press(&mut app, KeyCode::Char('2'))),
        ElicitAnswer::Decline
    );
}

#[test]
fn a_page_its_server_calls_done_is_answered() {
    let mut app = asking(page("e1"));
    app.open_elicit(page("e2"));
    assert_eq!(app.finish_elicit_page("docs", "e9"), []);
    assert_eq!(app.finish_elicit_page("other", "e1"), []);
    let done = app.finish_elicit_page("docs", "e2");
    assert_eq!(done.len(), 1, "one that waits is done too");
    assert!(app.elicit().is_some());
    let done = app.finish_elicit_page("docs", "e1");
    assert_eq!(done.len(), 1);
    assert!(app.elicit().is_none());
}

#[test]
fn a_question_waits_behind_the_modal_that_is_open() {
    let mut app = App::new();
    app.open_permission(PermissionRequest {
        id: "perm".to_string(),
        kind: PermissionKind::Write,
        target: "a.py".to_string(),
        body: String::new(),
        detail: None,
        agent: None,
        agent_id: None,
        why_asked: None,
        skill: None,
    });
    app.open_elicit(approval());
    assert!(app.elicit().is_none());
    press(&mut app, KeyCode::Char('1'));
    assert!(app.permission().is_none());
    assert!(app.elicit().is_some());
    // What asks next waits behind it in turn.
    app.open_ask(AskRequest {
        id: "ask".to_string(),
        questions: vec![AskQuestion {
            question: "Tea?".to_string(),
            header: "Tea".to_string(),
            options: vec![AskOption {
                label: "Yes".to_string(),
                description: String::new(),
                preview: None,
            }],
            multi_select: false,
        }],
    });
    app.open_elicit(page("e1"));
    assert!(app.ask().is_none());
    press(&mut app, KeyCode::Enter);
    assert!(app.ask().is_some());
    assert!(matches!(
        press(&mut app, KeyCode::Esc),
        Action::ResolveAsk {
            decision: AskDecision::Declined,
            ..
        }
    ));
    assert!(app.elicit().is_some());
}

#[test]
fn a_question_its_server_took_back_leaves() {
    let mut app = App::new();
    type_text(&mut app, "draft");
    let (first, second) = (approval(), approval());
    app.open_elicit(first.clone());
    app.open_elicit(second.clone());
    app.withdraw_elicit(second.id);
    assert!(app.toast().is_none(), "nobody had seen it");
    app.withdraw_elicit(first.id);
    assert!(app.elicit().is_none());
    assert_eq!(app.input.text(), "draft");
    let toast = &app.toast().expect("it was on screen").text;
    assert_eq!(toast, "docs no longer needs an answer to “Which one?”");
    app.withdraw_elicit(first.id);
}

#[test]
fn a_question_taken_back_is_named_beside_the_next() {
    for (message, said) in [
        (
            "Which city?\n\nAny will do.",
            "docs no longer needs an answer to “Which city? Any will do.”",
        ),
        ("", "docs no longer needs an answer"),
    ] {
        let first = question(&json!({
            "message": message,
            "requestedSchema": {"type": "object", "properties": {}},
        }));
        let mut app = asking(first.clone());
        app.open_elicit(approval());
        app.withdraw_elicit(first.id);
        assert!(app.elicit().is_some(), "the next one is in its place");
        assert_eq!(app.toast().expect("a word about it").text, said);
    }
}

#[test]
fn clear_puts_every_question_away() {
    let mut app = asking(approval());
    app.open_elicit(approval());
    app.clear_conversation();
    assert!(app.elicit().is_none());
    assert!(!app.modal_open());
    // Those that waited behind it too.
    app.open_elicit(page("e1"));
    press(&mut app, KeyCode::Enter);
    assert!(app.elicit().is_none(), "an old one came up");
}

#[test]
fn ctrl_c_puts_a_question_away_and_quits_nothing() {
    for asked in [approval(), ticket(), page("e1")] {
        let mut app = asking(asked);
        assert_eq!(answer(ctrl(&mut app, 'c')), ElicitAnswer::Cancel);
    }
}

#[test]
fn the_transcript_and_the_context_open_over_a_question() {
    let mut app = asking(ticket());
    assert_eq!(ctrl(&mut app, 'o'), Action::ToggleToolView);
    assert_eq!(ctrl(&mut app, 'o'), Action::ToggleToolView);
    assert_eq!(ctrl(&mut app, 'd'), Action::ToggleContextDebug);
    assert_eq!(ctrl(&mut app, 'd'), Action::ToggleContextDebug);
    assert!(app.elicit().is_some());
}

#[test]
fn a_paste_goes_into_a_text_and_nowhere_else() {
    let mut app = asking(ticket());
    let long = "x".repeat(crate::paste::LARGE_PASTE_CHAR_THRESHOLD + 1);
    app.on_paste(&long);
    press(&mut app, KeyCode::Tab);
    app.on_paste("lost");
    assert_eq!(app.input.text(), "");
    press(&mut app, KeyCode::BackTab);
    assert_eq!(app.input.text(), long, "whole, not its placeholder");
    // What was pasted goes when the question does.
    app.on_paste(&long);
    press(&mut app, KeyCode::Esc);
    assert!(app.pasted.is_empty());
    // On a page of answers, neither.
    let mut app = asking(approval());
    app.on_paste("lost");
    assert_eq!(app.input.text(), "");
}

#[test]
fn the_arrows_leave_a_text_at_its_ends() {
    let mut app = asking(form(json!({"text": {"type": "string"}}), &[]));
    type_text(&mut app, "one");
    ctrl(&mut app, 'j');
    type_text(&mut app, "two");
    assert_eq!(app.input.text(), "one\ntwo");
    press(&mut app, KeyCode::Up);
    assert_eq!(row(&app), ElicitRow::Entry, "it moves in the text first");
    press(&mut app, KeyCode::Down);
    assert_eq!(row(&app), ElicitRow::Entry);
    press(&mut app, KeyCode::Down);
    assert_eq!(row(&app), ElicitRow::Decline);
    // Typing goes on with the text.
    type_text(&mut app, "!");
    assert_eq!(row(&app), ElicitRow::Entry);
    assert_eq!(app.input.text(), "one\ntwo!");
    assert_eq!(
        sent(press(&mut app, KeyCode::Enter)),
        json!({"text": "one\ntwo!"})
    );
}

/// A number, a date and an address are one line.
#[test]
fn only_a_plain_text_takes_a_second_line() {
    let mut app = asking(form(
        json!({"day": {"type": "string", "format": "date"}}),
        &[],
    ));
    type_text(&mut app, "2026-12-26");
    ctrl(&mut app, 'j');
    assert_eq!(app.input.text(), "2026-12-26");
    app.on_paste("\n");
    assert_eq!(app.input.text(), "2026-12-26 ");
}

/// Space ticks, and a digit picks: neither says yes or no by the way, and a
/// chord is no digit and no text.
#[test]
fn only_the_keys_that_are_offered_answer() {
    let mut lone = asking(form(
        json!({"level": {"enum": ["low", "high"]}}),
        &["level"],
    ));
    assert_eq!(press(&mut lone, KeyCode::Char(' ')), Action::None);
    assert_eq!(ctrl(&mut lone, '2'), Action::None);
    assert!(lone.elicit().is_some(), "picked by a key that doesn't");

    let tags = json!({"tags": {"type": "array", "items": {"enum": ["a", "b"]}}});
    let mut any = asking(form(tags, &["tags"]));
    for at in [ElicitRow::Confirm, ElicitRow::Decline] {
        while row(&any) != at {
            press(&mut any, KeyCode::Down);
        }
        assert_eq!(press(&mut any, KeyCode::Char(' ')), Action::None);
        assert!(any.elicit().is_some(), "{at:?} answered");
    }

    let mut text = asking(form(json!({"name": {"type": "string"}}), &["name"]));
    press(&mut text, KeyCode::Down);
    assert_eq!(row(&text), ElicitRow::Decline);
    ctrl(&mut text, 'j');
    assert_eq!((row(&text), text.input.text()), (ElicitRow::Decline, ""));
}

#[test]
fn a_long_list_is_jumped_through() {
    let options: Vec<String> = (0..30).map(|n| format!("region {n}")).collect();
    let mut app = asking(form(json!({"region": {"enum": options}}), &["region"]));
    press(&mut app, KeyCode::End);
    assert_eq!(row(&app), ElicitRow::Decline);
    press(&mut app, KeyCode::Home);
    assert_eq!(row(&app), ElicitRow::Option(0));
}
