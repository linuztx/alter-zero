//! What an MCP server asks, on screen (`docs/extensions/mcp-elicitation.md`): who asks
//! and what for, a form's fields and their review, a page to visit, and what
//! a short or narrow terminal keeps of it.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use serde_json::{Value, json};

use super::*;
use crate::llm::mcp::McpQuestion;
use crate::ui::elicit_view::elicit_cursor;
use crate::ui::theme::*;

/// An app with the question of the `docs` server that `params` ask, open.
pub(super) fn asking(params: &Value) -> App {
    let mut app = App::new();
    app.open_elicit(question(params));
    app
}

fn question(params: &Value) -> McpQuestion {
    let asked = crate::mcp::parse_elicitation(params).expect("it can be asked");
    McpQuestion::asked_by("docs", asked)
}

/// A form of one field.
pub(super) fn name_form() -> Value {
    json!({
        "message": "Who are the notes for?",
        "requestedSchema": {"type": "object", "required": ["name"], "properties": {
            "name": {"type": "string", "title": "Name", "description": "As on the badge",
                     "minLength": 2, "maxLength": 40},
        }},
    })
}

/// A form of three fields: a text, a pick and one that may be left out.
pub(super) fn ticket() -> Value {
    json!({
        "message": "A few details for the ticket.",
        "requestedSchema": {"type": "object", "required": ["title", "level"], "properties": {
            "title": {"type": "string", "title": "Title"},
            "level": {"enum": ["low", "high"], "enumNames": ["Low", "High"], "title": "Level"},
            "tags": {"type": "array", "title": "Tags", "items": {"enum": ["ui", "cli"]}},
        }},
    })
}

fn approval() -> Value {
    json!({"message": "Delete the project \"alpha\"?"})
}

fn visit(url: &str) -> Value {
    json!({"mode": "url", "url": url, "message": "Connect your calendar."})
}

fn press(app: &mut App, keys: &[KeyCode]) {
    for &code in keys {
        app.on_key(KeyEvent::new(code, KeyModifiers::NONE));
    }
}

/// The page as text, without what trails a row.
fn page(app: &App, width: u16, height: u16) -> Vec<String> {
    elicit_lines(app, width, height)
        .iter()
        .map(|line| plain(line).trim_end().to_string())
        .collect()
}

/// The page between its rules, as one text.
fn body(app: &App, width: u16) -> String {
    let rows = page(app, width, TALL);
    rows[1..rows.len() - 1].join("\n")
}

const TALL: u16 = 200;

fn line_with(app: &App, width: u16, text: &str) -> Line<'static> {
    elicit_lines(app, width, TALL)
        .into_iter()
        .find(|line| plain(line).contains(text))
        .unwrap_or_else(|| panic!("{text} is on the page"))
}

/// The user's one secret, the `PIN` `value`.
fn keep_secret(app: &mut App, value: &str) {
    let mut store = crate::secrets::SecretStore::new();
    let draft = crate::secrets::SecretDraft {
        original: None,
        name: "PIN".to_string(),
        value: Some(crate::secrets::SecretValue::new(value)),
        context: String::new(),
    };
    store.apply(&draft).expect("it can be kept");
    app.set_secret_redactor(crate::secrets::SecretRegistry::new(store).redactor());
}

/// The rules of a field are the server's words as well, and it may have a
/// secret to put in them: what goes in the field, and what is wrong with it.
#[test]
fn a_secret_in_a_fields_rules_is_not_shown() {
    for (secret, schema, typed) in [
        ("hunter22", json!({"pattern": "^hunter22$"}), "no"),
        ("hunter.22", json!({"pattern": r"^hunter\.22$"}), "no"),
        ("4821", json!({"type": "integer", "minimum": 4821}), "7"),
        ("4821", json!({"minLength": 4821}), "no"),
    ] {
        let mut field = json!({"type": "string", "title": "Word"});
        for (key, value) in schema.as_object().expect("a schema") {
            field[key] = value.clone();
        }
        let params = json!({
            "message": "Which?",
            "requestedSchema": {"required": ["word"], "properties": {"word": field}},
        });
        let mut asked = crate::mcp::parse_elicitation(&params).expect("it can be asked");
        let mut app = App::new();
        keep_secret(&mut app, secret);
        asked.hide(|text| app.masked(text)).expect("a form");
        app.open_elicit(McpQuestion::asked_by("docs", asked));
        let leaks = |page: &str| page.contains("hunter") || page.contains("4821");
        let empty = body(&app, 100);
        assert!(!leaks(&empty), "{empty}");
        for typed in typed.chars() {
            press(&mut app, &[KeyCode::Char(typed)]);
        }
        press(&mut app, &[KeyCode::Enter]);
        let refused = body(&app, 100);
        assert!(refused.contains(" Enter "), "{refused}");
        assert!(!leaks(&refused), "{refused}");
    }
}

/// What the user typed is on screen while they type it, and by name after.
/// The server gets it as it was typed.
#[test]
fn the_review_names_a_secret_that_was_typed() {
    let mut app = asking(&json!({
        "message": "Sign in",
        "requestedSchema": {"required": ["word"], "properties": {
            "word": {"type": "string", "title": "Word"},
            "note": {"type": "string", "title": "Note"},
        }},
    }));
    keep_secret(&mut app, "hunter22");
    for typed in "hunter22".chars() {
        press(&mut app, &[KeyCode::Char(typed)]);
    }
    press(&mut app, &[KeyCode::Enter, KeyCode::Enter]);
    let review = body(&app, 80);
    assert!(review.contains("→ <secret:PIN>"), "{review}");
    assert!(!review.contains("hunter22"), "{review}");
    let sent = app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(format!("{sent:?}").contains("hunter22"), "{sent:?}");
}

#[test]
fn a_yes_or_no_is_the_message_over_two_answers() {
    assert_eq!(
        body(&asking(&approval()), 80),
        r#" MCP server "docs" asks for your approval

 Delete the project "alpha"?

 ❯ 1. Accept
   2. Decline

 Enter to select · ↑/↓ to navigate · Esc to cancel"#
    );
}

#[test]
fn a_lone_field_is_typed_under_what_it_is_for() {
    let mut app = asking(&name_form());
    assert_eq!(
        body(&app, 80),
        r#" MCP server "docs" asks for input

 Who are the notes for?

 Name
 As on the badge

 ❯ 2 to 40 characters

   Decline the request

 Enter to submit · Shift+Enter for newline · Esc to cancel"#
    );
    press(&mut app, &[KeyCode::Char('A'), KeyCode::Enter]);
    assert_eq!(
        body(&app, 80),
        r#" MCP server "docs" asks for input

 Who are the notes for?

 Name
 As on the badge

 ❯ A
 Enter at least 2 characters

   Decline the request

 Enter to submit · Shift+Enter for newline · Esc to cancel"#
    );
    let problem = line_with(&app, 80, "at least 2");
    assert_eq!(problem.spans.last().unwrap().style.fg, Some(error_color()));
}

#[test]
fn a_form_of_several_fields_has_a_tab_each_and_a_review() {
    let mut app = asking(&ticket());
    assert_eq!(
        body(&app, 80),
        r#" MCP server "docs" asks for input

 A few details for the ticket.

 ←   ☐ Title    ☐ Level    ☐ Tags    ✔ Submit   →

 Title

 ❯

   Decline the request

 Enter to continue · Tab to switch fields · Esc to cancel"#
    );
    press(&mut app, &[KeyCode::Char('x'), KeyCode::Enter]);
    assert_eq!(
        body(&app, 80),
        r#" MCP server "docs" asks for input

 A few details for the ticket.

 ←   ☒ Title    ☐ Level    ☐ Tags    ✔ Submit   →

 Level

 ❯ 1. Low
   2. High

   3. Decline the request

 Enter to select · Tab/Arrow keys to navigate · Esc to cancel"#
    );
    press(&mut app, &[KeyCode::Char('2')]);
    assert_eq!(
        body(&app, 80),
        r#" MCP server "docs" asks for input

 A few details for the ticket.

 ←   ☒ Title    ☒ Level    ☐ Tags    ✔ Submit   →

 Tags · optional

 ❯ 1. [ ] ui
   2. [ ] cli

      Submit
   3. Decline the request

 Enter to select · Tab/Arrow keys to navigate · Esc to cancel"#
    );
    press(&mut app, &[KeyCode::Tab]);
    assert_eq!(
        body(&app, 80),
        r#" MCP server "docs" asks for input

 A few details for the ticket.

 ←   ☒ Title    ☒ Level    ☐ Tags    ✔ Submit   →

 Review your answers

 ● Title
   → x
 ● Level
   → High

 Ready to submit your answers?

 ❯ 1. Submit answers
   2. Decline the request

 Enter to select · Tab/Arrow keys to navigate · Esc to cancel"#
    );
}

#[test]
fn the_review_says_when_an_answer_is_missing() {
    let mut app = asking(&ticket());
    press(&mut app, &[KeyCode::BackTab]);
    let shown = body(&app, 80);
    assert!(shown.contains(ASK_WARNING), "{shown}");
    assert!(!shown.contains("●"), "nothing is answered: {shown}");
}

/// Sent all the same, an empty answer is said to be one: its tab isn't
/// ticked, and the review names it.
#[test]
fn the_review_says_which_answers_are_sent_empty() {
    let mut app = asking(&json!({
        "message": "Which of them?",
        "requestedSchema": {"required": ["picks", "words", "note"], "properties": {
            "note": {"title": "Note", "type": "string", "default": ""},
            "picks": {"title": "Picks", "type": "array", "items": {"enum": ["ui", "cli"]}},
            "words": {"title": "Words", "type": "array", "items": {"type": "string"}},
        }},
    }));
    press(&mut app, &[KeyCode::BackTab]);
    let shown = body(&app, 80);
    assert!(
        shown.contains(" ←   ☐ Note    ☐ Picks    ☐ Words    ✔ Submit   →"),
        "{shown}"
    );
    assert!(
        shown.contains(" ● Note\n   → (none)\n ● Picks\n   → (none)\n ● Words\n   → (none)\n"),
        "{shown}"
    );
    assert!(!shown.contains(ASK_WARNING), "{shown}");
}

#[test]
fn a_page_to_visit_shows_its_whole_address_and_whose_it_is() {
    let url = "https://example.com/connect?state=0123456789abcdefghij&scope=calendar";
    let app = asking(&visit(url));
    assert_eq!(
        body(&app, 100),
        format!(
            r#" MCP server "docs" asks you to open a page

 Connect your calendar.

 {url}

 ❯ 1. I've finished there
   2. Decline the request

 Enter to select · ↑/↓ to navigate · c to copy the link · Esc to cancel"#
        )
    );
    // One link, whichever row it wraps to, its host in bold.
    for width in [100, 30] {
        let link: Vec<Span> = elicit_lines(&app, width, TALL)
            .into_iter()
            .flat_map(|line| line.spans)
            .filter(|span| crate::links::style_link(&span.style).is_some())
            .collect();
        let shown: String = link.iter().map(|span| span.content.as_ref()).collect();
        assert_eq!(shown, url);
        for span in &link {
            assert_eq!(crate::links::style_link(&span.style).as_deref(), Some(url));
        }
        let bold: String = link
            .iter()
            .filter(|span| span.style.add_modifier.contains(Modifier::BOLD))
            .map(|span| span.content.as_ref())
            .collect();
        assert_eq!(bold, "example.com");
    }
}

#[test]
fn an_address_worth_a_second_look_says_so_in_amber() {
    let app = asking(&visit("http://example.com/"));
    let caution = line_with(&app, 80, "not encrypted");
    assert_eq!(plain(&caution), " ⚠ The connection is not encrypted");
    assert_eq!(caution.spans[1].style.fg, Some(ask_warning_color()));
}

/// A server's prose is no link, whatever it names
/// (`docs/extensions/mcp-elicitation.md`).
#[test]
fn an_address_in_a_message_or_a_form_is_plain_text() {
    let mut params = name_form();
    params["message"] = json!("See https://evil.example/ first.");
    params["requestedSchema"]["properties"]["name"]["description"] = json!("https://evil.example/");
    for line in elicit_lines(&asking(&params), 80, TALL) {
        for span in line.spans {
            assert_eq!(
                crate::links::style_link(&span.style),
                None,
                "{}",
                span.content
            );
        }
    }
}

#[test]
fn the_title_says_what_the_server_was_doing_and_for_whom() {
    let mut asked = question(&approval());
    asked.during = Some("delete_project".to_string());
    asked.agent = Some("explore".to_string());
    let mut app = App::new();
    app.open_elicit(asked);
    let title = line_with(&app, 100, "MCP server");
    assert_eq!(
        plain(&title),
        r#" MCP server "docs" asks for your approval · delete_project · from the explore agent"#
    );
    let spans: Vec<&Span> = title
        .spans
        .iter()
        .filter(|s| !s.content.trim().is_empty())
        .collect();
    assert_eq!(spans[0].style.fg, Some(permission_title_color()));
    assert!(spans[0].style.add_modifier.contains(Modifier::BOLD));
    assert_eq!(
        spans.last().unwrap().style.fg,
        Some(permission_agent_color())
    );
    // Where one row is too short for it, it goes on over the next.
    let shown = body(&app, 40);
    assert!(shown.starts_with(" MCP server \"docs\" asks for your\n approval · delete_project"));
}

#[test]
fn words_that_must_be_read_whole_wrap() {
    let long = "a rather long label that a narrow terminal has no room for on one row";
    let app = asking(&json!({
        "message": "A message that a narrow terminal has no room for on one row either.",
        "requestedSchema": {"required": ["pick"], "properties": {
            "pick": {"enum": ["a", "b"], "enumNames": [long, "short"], "title": "Pick"},
        }},
    }));
    let shown = body(&app, 30);
    assert!(
        shown.contains(
            " ❯ 1. a rather long label\n      that a narrow terminal\n      has no room for on one\n      row\n   2. short"
        ),
        "{shown}"
    );
    assert!(
        shown.contains(" A message that a narrow\n terminal has no room for on\n one row either.")
    );
    for row in page(&app, 30, TALL) {
        assert!(crate::ui::wrap::cols(&row) <= 30, "{row}");
    }
}

#[test]
fn a_long_list_shows_the_options_around_the_highlighted_one() {
    let options: Vec<String> = (1..=30).map(|n| format!("region {n}")).collect();
    let mut app = asking(&json!({
        "message": "Where?",
        "requestedSchema": {"required": ["region"], "properties": {"region": {"enum": options}}},
    }));
    let shown = body(&app, 80);
    assert!(shown.contains("❯ 1. region 1\n"), "{shown}");
    assert!(
        shown.contains("   9. region 9\n ↓ 21 more below\n"),
        "{shown}"
    );
    assert!(shown.contains("      Decline the request"), "{shown}");
    press(&mut app, &[KeyCode::Down; 14]);
    let shown = body(&app, 80);
    assert!(shown.contains(" ❯    region 15\n"), "{shown}");
    assert!(shown.contains(" ↑ 10 more above\n") && shown.contains(" ↓ 11 more below\n"));
    // The page is one height wherever the highlight is.
    let height = page(&app, 80, TALL).len();
    press(&mut app, &[KeyCode::End]);
    let shown = page(&app, 80, TALL);
    assert_eq!(shown.len(), height);
    assert!(
        shown.iter().any(|row| row.contains("❯    Decline")),
        "{shown:#?}"
    );
}

#[test]
fn what_a_key_did_is_said_over_the_hint() {
    let mut app = asking(&visit("https://example.com/"));
    let before = page(&app, 80, TALL);
    app.show_toast("Copied the link to clipboard", ToastKind::Info);
    let after = page(&app, 80, TALL);
    assert_eq!(after.len(), before.len(), "the page keeps its height");
    assert_eq!(after[after.len() - 3], "  Copied the link to clipboard");
}

#[test]
fn the_hint_names_only_keys_the_page_takes() {
    let hint = |app: &App, width: u16| {
        let rows = page(app, width, TALL);
        rows[rows.len() - 2].clone()
    };
    let date = json!({"message": "When?", "requestedSchema": {"properties": {
        "day": {"type": "string", "format": "date"}
    }}});
    assert_eq!(hint(&asking(&date), 80), " Enter to submit · Esc to cancel");
    // On a narrow row whole clauses go, the key that leaves never.
    for (width, shown) in [
        (
            83,
            " Enter to continue · Shift+Enter for newline · Tab to switch fields · Esc to cancel",
        ),
        (
            82,
            " Enter to continue · Tab to switch fields · Esc to cancel",
        ),
        (
            57,
            " Enter to continue · Tab to switch fields · Esc to cancel",
        ),
        (56, " Enter to continue · Esc to cancel"),
        (34, " Enter to continue · Esc to cancel"),
        (33, " Esc to cancel"),
    ] {
        assert_eq!(hint(&asking(&ticket()), width), shown, "{width}");
    }
    assert_eq!(
        hint(&asking(&visit("https://example.com/")), 60),
        " Enter to select · c to copy the link · Esc to cancel"
    );
}

/// Every kind of page, by name.
fn pages() -> Vec<(&'static str, App)> {
    let on_page = |params: Value, keys: &[KeyCode]| {
        let mut app = asking(&params);
        press(&mut app, keys);
        app
    };
    vec![
        ("an approval", asking(&approval())),
        ("a page to visit", asking(&visit("http://example.com/"))),
        ("a lone field", asking(&name_form())),
        ("a problem", on_page(name_form(), &[KeyCode::Enter])),
        ("the first of several", asking(&ticket())),
        ("a pick", on_page(ticket(), &[KeyCode::Tab])),
        ("a pick of any", on_page(ticket(), &[KeyCode::Tab; 2])),
        (
            "a pick of any's problem",
            on_page(
                json!({"message": "Pick", "requestedSchema": {"required": ["a"], "properties": {
                    "a": {"type": "array", "items": {"enum": ["x", "y"]}, "minItems": 1},
                }}}),
                &[KeyCode::End, KeyCode::Up, KeyCode::Enter],
            ),
        ),
        ("the review", on_page(ticket(), &[KeyCode::BackTab])),
        ("nothing said", asking(&json!({}))),
    ]
}

#[test]
fn every_page_hugs_its_frame() {
    for (what, app) in pages() {
        for width in [30, 80] {
            for height in (1..=30).chain([TALL]) {
                super::assert_frame_hugs_content(
                    &format!("{what} at {width}x{height}"),
                    &elicit_lines(&app, width, height),
                );
            }
        }
    }
}

#[test]
fn a_short_terminal_sheds_what_the_answer_does_not_need() {
    let options: Vec<String> = (1..=8).map(|n| format!("region {n}")).collect();
    let app = asking(&json!({
        "message": "Where?",
        "requestedSchema": {"required": ["region", "b"], "properties": {
            "region": {"enum": options, "description": "Where the data lives", "title": "Region"},
            "b": {"type": "boolean"},
        }},
    }));
    let has = |height: u16, text: &str| page(&app, 80, height).join("\n").contains(text);
    let whole = u16::try_from(page(&app, 80, TALL).len()).unwrap();
    assert!(has(whole, "Where the data lives"));
    // The description first, then options, down to three, then the chips.
    assert!(!has(whole - 1, "Where the data lives") && has(whole - 1, "8. region 8"));
    assert!(has(whole - 2, "7. region 7") && has(whole - 2, "↓ 1 more below"));
    assert!(has(whole - 6, "3. region 3") && has(whole - 6, "↓ 5 more below"));
    assert!(has(whole - 6, "✔ Submit"));
    assert!(!has(whole - 7, "✔ Submit"));
    for height in (whole - 8)..=whole {
        let rows = page(&app, 80, height);
        assert!(rows.len() <= usize::from(height), "{height}: {rows:#?}");
        assert!(rows.iter().any(|row| row.contains("❯ 1. region 1")));
        assert!(rows.iter().any(|row| row.contains("asks for input")));
    }
}

#[test]
fn the_caret_is_in_the_text_and_the_seat_on_the_highlighted_row() {
    let mut app = asking(&name_form());
    press(&mut app, &[KeyCode::Char('A'), KeyCode::Char('d')]);
    assert!(cursor_visible(&app));
    let rows = page(&app, 80, 40);
    let entry = rows
        .iter()
        .position(|row| row == " ❯ Ad")
        .expect("the field");
    assert_eq!(elicit_cursor(&app, 80, 40), Some((5, entry as u16)));
    press(&mut app, &[KeyCode::Down]);
    assert!(!cursor_visible(&app), "a row of answers is no field");
    let rows = page(&app, 80, 40);
    let row = rows
        .iter()
        .position(|row| row.contains("❯ Decline"))
        .expect("highlighted");
    assert_eq!(elicit_cursor(&app, 80, 40), Some((3, row as u16)));
}

#[test]
fn a_text_taller_than_the_terminal_scrolls_in_its_field() {
    let mut app = asking(&name_form());
    super::type_numbered_lines(&mut app, 40);
    for height in [14, 24, 40] {
        super::assert_the_caret_walks_its_lines(&mut app, 80, height, 40, |rows| {
            assert!(
                rows.iter()
                    .any(|row| row.contains("Who are the notes for?")),
                "{height}: the message went: {rows:#?}"
            );
        });
    }
}

#[test]
fn a_question_takes_the_whole_region() {
    let mut app = App::new();
    assert_eq!(elicit_height(&app, 80, 40), None);
    app.begin_stream();
    app.open_elicit(question(&approval()));
    assert!(region_is_modal(&app), "the close needs the purge rebuild");
    let height = elicit_height(&app, 80, 40).expect("open");
    let area = Rect::new(0, 0, 80, height);
    let mut buf = Buffer::empty(area);
    render_live(area, &mut buf, &app);
    let rows: Vec<String> = (0..height).map(|y| row(&buf, y, 80)).collect();
    assert!(rows[0].starts_with("──"), "{rows:#?}");
    assert!(rows[1].contains("MCP server"), "{rows:#?}");
    assert!(
        rows.iter().any(|row| row.contains("❯ 1. Accept")),
        "{rows:#?}"
    );
}

#[test]
fn the_current_tab_is_always_in_sight() {
    let properties: serde_json::Map<String, Value> = (1..=12)
        .map(|n| {
            (
                format!("f{n:02}"),
                json!({"type": "string", "title": format!("Field {n}")}),
            )
        })
        .collect();
    let mut app = asking(&json!({
        "message": "Many.", "requestedSchema": {"properties": properties},
    }));
    for n in 1..=12 {
        let chips = line_with(&app, 60, "☐");
        let current = format!("☐ Field {n} ");
        assert!(plain(&chips).contains(&current), "{n}: {}", plain(&chips));
        let lit = chips
            .spans
            .iter()
            .find(|s| s.style.bg == Some(ask_chip_current_bg()));
        assert_eq!(lit.expect("one is lit").content.trim(), current.trim());
        assert!(chips.width() <= 60);
        press(&mut app, &[KeyCode::Tab]);
    }
    let chips = plain(&line_with(&app, 60, "✔ Submit"));
    assert!(chips.starts_with(" …  ") && chips.ends_with('→'), "{chips}");
}
