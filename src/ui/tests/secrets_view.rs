//! The `/secrets` page (`docs/slash-commands/secrets.md`): the list, the
//! highlighted secret beside it, and the form, values masked in the builder.

use super::*;
use crate::secrets::SecretMeta;
use crate::ui::secrets_view::{secrets_menu_rows, secrets_view_lines};
use crate::ui::theme::{
    SECRETS_ADD_ROW, SECRETS_FIELD_COL, SECRETS_LIST_MASK, SECRETS_VALUE_KEEP, ai_color,
    error_color, model_id_color, model_meta_color, model_selected_color,
};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

const VALUE: &str = "hunter22";

/// A terminal tall enough for the whole page.
const TALL: u16 = 200;

/// Wide enough for the preview beside the list, and too narrow for it.
const WIDE: u16 = 80;
const NARROW: u16 = 50;

fn press(app: &mut App, code: KeyCode) {
    app.on_key(KeyEvent::new(code, KeyModifiers::NONE));
}

fn type_in(app: &mut App, text: &str) {
    for c in text.chars() {
        press(app, KeyCode::Char(c));
    }
}

fn meta(name: &str, context: &str) -> SecretMeta {
    SecretMeta {
        name: name.to_string(),
        context: context.to_string(),
    }
}

/// The page open over `secrets`.
fn open_with(secrets: &[(&str, &str)]) -> App {
    let mut app = with_session();
    app.set_secret_metas(secrets.iter().map(|(n, c)| meta(n, c)).collect());
    app.open_secrets_page();
    app
}

/// A new-secret form with `name` typed and `value` in the value field.
pub(super) fn form_with(name: &str, value: &str) -> App {
    let mut app = open_with(&[]);
    press(&mut app, KeyCode::Enter);
    type_in(&mut app, name);
    press(&mut app, KeyCode::Tab);
    type_in(&mut app, value);
    app
}

/// The form over an existing secret.
fn edit_form(name: &str, context: &str) -> App {
    let mut app = open_with(&[(name, context)]);
    press(&mut app, KeyCode::Enter);
    app
}

/// The page on a terminal `height` rows tall, as trimmed plain rows.
fn page_at(app: &App, width: u16, height: u16) -> Vec<String> {
    secrets_view_lines(app, width, height)
        .iter()
        .map(|l| plain(l).trim_end().to_string())
        .collect()
}

/// The whole page's rows.
fn texts(app: &App, width: u16) -> Vec<String> {
    page_at(app, width, TALL)
}

/// The whole page's rows between its rules.
fn body(app: &App, width: u16) -> Vec<String> {
    let texts = texts(app, width);
    assert!(is_rule(texts.first().expect("rows")), "{texts:#?}");
    assert!(is_rule(texts.last().expect("rows")), "{texts:#?}");
    texts[1..texts.len() - 1].to_vec()
}

fn is_rule(t: &str) -> bool {
    let t = t.trim();
    !t.is_empty() && t.chars().all(|c| c == '─')
}

fn row_with<'a>(texts: &'a [String], needle: &str) -> &'a str {
    texts
        .iter()
        .find(|t| t.contains(needle))
        .unwrap_or_else(|| panic!("{needle:?} is on the page: {texts:#?}"))
}

/// What the page says of the highlighted row, `<secret:` first: the rows of
/// its column, beside the list or under it.
fn described(app: &App, width: u16) -> Vec<String> {
    let texts = body(app, width);
    let (row, column) = texts
        .iter()
        .enumerate()
        .find_map(|(row, t)| Some((row, crate::ui::wrap::cols(&t[..t.find("<secret:")?]))))
        .unwrap_or_else(|| panic!("the highlighted secret is described: {texts:#?}"));
    texts[row..]
        .iter()
        .take_while(|t| !t.is_empty())
        .map(|t| t.chars().skip(column).collect::<String>())
        .filter(|t| !t.is_empty())
        .collect()
}

/// The whole page's line holding `needle`.
fn line_with(app: &App, needle: &str) -> Line<'static> {
    secrets_view_lines(app, WIDE, TALL)
        .into_iter()
        .find(|line| plain(line).contains(needle))
        .unwrap_or_else(|| panic!("{needle:?} is on the page"))
}

#[test]
fn every_page_hugs_its_frame() {
    // The title straight under the opening rule, the hint — or the delete
    // question standing in for it — straight over the closing one, on the
    // list and on the form alike.
    let mut confirming = open_with(&[("TOKEN", "")]);
    press(&mut confirming, KeyCode::Char('d'));
    let mut editing = open_with(&[("TOKEN", "The staging key")]);
    press(&mut editing, KeyCode::Enter);
    let mut refused = form_with("TOKEN", "abc");
    press(&mut refused, KeyCode::Tab);
    press(&mut refused, KeyCode::Enter);
    for (what, app) in [
        ("an empty list", open_with(&[])),
        ("a list", open_with(&[("TOKEN", "The staging key")])),
        ("the delete question", confirming),
        ("a new secret's form", form_with("TOKEN", VALUE)),
        ("an edit's form", editing),
        ("a refused form", refused),
    ] {
        assert_frame_hugs_content(what, &secrets_view_lines(&app, 80, TALL));
    }
}

#[test]
fn a_closed_page_builds_nothing() {
    assert!(secrets_view_lines(&with_session(), 80, TALL).is_empty());
    assert_eq!(secrets_picker_height(&with_session(), 80, 200), None);
}

// --- the list, and the highlighted secret beside it ---

#[test]
fn the_list_names_the_secrets_beside_the_highlighted_one() {
    let mut app = open_with(&[
        ("ROOT_PASSWORD", "Root password for staging"),
        ("TOKEN", ""),
    ]);
    assert_eq!(
        body(&app, WIDE),
        [
            "  Secrets",
            "  Credentials the agent uses but never sees",
            "",
            "  ❯ ROOT_PASSWORD     <secret:ROOT_PASSWORD>  ••••••••",
            "    TOKEN             Root password for staging",
            "    + Add a secret",
            "",
            "  ↑↓ navigate  enter edit  n new  c copy placeholder  d delete  esc close",
        ]
    );
    // The preview follows the highlight on the column it stands on, and a
    // secret with no context says what the agent is left with.
    press(&mut app, KeyCode::Down);
    assert_eq!(
        body(&app, WIDE)[3..6],
        [
            "    ROOT_PASSWORD     <secret:TOKEN>  ••••••••",
            "  ❯ TOKEN             No context, so the agent is told only the name",
            "    + Add a secret",
        ]
    );
    // The last row adds one, and says so.
    press(&mut app, KeyCode::Down);
    assert_eq!(
        body(&app, WIDE)[3..],
        [
            "    ROOT_PASSWORD     New secret",
            "    TOKEN             Give the agent a password, token or key to use.",
            "  ❯ + Add a secret",
            "",
            "  ↑↓ navigate  enter add a secret  esc close",
        ]
    );
}

#[test]
fn an_empty_store_says_what_a_secret_is_for_beside_its_add_row() {
    let app = open_with(&[]);
    assert_eq!(
        body(&app, WIDE),
        [
            "  Secrets",
            "  Credentials the agent uses but never sees",
            "",
            "  ❯ + Add a secret    No secrets yet",
            "                      Add one, and the agent can use it as <secret:NAME> in any",
            "                      command, file or input.",
            "",
            // One row: nowhere to move to.
            "  enter add a secret  esc close",
        ]
    );
}

#[test]
fn the_preview_goes_under_the_list_on_a_narrow_terminal() {
    let app = open_with(&[
        (
            "ROOT_PASSWORD",
            "Root password for the staging box, rotated monthly",
        ),
        ("TOKEN", ""),
    ]);
    assert_eq!(
        body(&app, NARROW),
        [
            "  Secrets",
            "  Credentials the agent uses but never sees",
            "",
            "  ❯ ROOT_PASSWORD",
            "    TOKEN",
            "    + Add a secret",
            "",
            "  <secret:ROOT_PASSWORD>  ••••••••",
            "  Root password for the staging box, rotated",
            "  monthly",
            "",
            "  n new  c copy placeholder  d delete  esc close",
        ]
    );
}

#[test]
fn a_context_reads_whole_and_moves_no_name() {
    // The context was cut to what its row had left, on eighty columns less
    // than half of a sentence.
    let context = "Fine-grained token for the deploy bot: read and write on alter-zero only, \
                   expires in March";
    let mut app = open_with(&[("GITHUB_TOKEN", context), ("ROOT_PASSWORD", "short")]);
    for width in [NARROW, WIDE, 120] {
        let described = described(&app, width);
        assert_eq!(described[1..].join(" "), context, "width {width}");
    }
    // The preview keeps its column as the highlight moves, whatever it says.
    let column = |app: &App, title: &str| {
        let texts = texts(app, WIDE);
        let row = row_with(&texts, title);
        crate::ui::wrap::cols(&row[..row.find(title).expect("found")])
    };
    assert_eq!(column(&app, "<secret:"), 22);
    press(&mut app, KeyCode::Down);
    assert_eq!(column(&app, "<secret:"), 22);
    press(&mut app, KeyCode::Down);
    assert_eq!(column(&app, "New secret"), 22);
}

#[test]
fn a_long_name_is_cut_in_the_list_and_whole_beside_it() {
    let name = "A_FAIRLY_LONG_SECRET_NAME_THE_LIST_HAS_NO_ROOM_FOR";
    let app = open_with(&[(name, "What it opens")]);
    let texts = body(&app, WIDE);
    assert!(
        texts[3].starts_with("  ❯ A_FAIRLY_LONG_SECRET_NAME_THE…    <secret:"),
        "{texts:#?}"
    );
    // Too long for one row, the placeholder takes the rows it needs and the
    // mask goes: a placeholder cut short names nothing.
    assert_eq!(
        described(&app, WIDE).concat(),
        format!("<secret:{name}>What it opens")
    );
}

#[test]
fn the_mask_never_says_how_long_a_value_is() {
    // Eight dots whatever the value: the page has no value to count
    // (`SecretMeta` is the name and the context alone), and the row must
    // not look as if it had counted one.
    for name in ["A", "ROOT_PASSWORD"] {
        let app = open_with(&[(name, "")]);
        let texts = texts(&app, WIDE);
        assert_eq!(
            texts.iter().map(|t| t.matches('•').count()).sum::<usize>(),
            SECRETS_LIST_MASK.chars().count(),
            "{texts:#?}"
        );
        assert_eq!(SECRETS_LIST_MASK.chars().count(), 8);
    }
}

#[test]
fn the_list_wears_the_menus_inks() {
    let mut app = open_with(&[("TOKEN", "The staging key"), ("OTHER", "")]);
    let bold = |line: &Line, needle: &str| {
        let line = line.clone();
        line.spans
            .iter()
            .find(|s| s.content.contains(needle))
            .is_some_and(|s| {
                line.style
                    .patch(s.style)
                    .add_modifier
                    .contains(Modifier::BOLD)
            })
    };
    let highlighted = line_with(&app, "❯ TOKEN");
    assert_eq!(span_fg(&highlighted, "❯"), Some(model_selected_color()));
    assert_eq!(span_fg(&highlighted, "TOKEN"), Some(model_selected_color()));
    assert!(bold(&highlighted, "TOKEN"), "{highlighted:?}");
    // The placeholder is the preview's title; the mask after it is dim.
    assert!(bold(&highlighted, "<secret:TOKEN>"), "{highlighted:?}");
    assert_eq!(
        span_fg(&highlighted, SECRETS_LIST_MASK),
        Some(model_meta_color())
    );
    assert!(!bold(&highlighted, SECRETS_LIST_MASK), "{highlighted:?}");
    let other = line_with(&app, "OTHER");
    assert_eq!(span_fg(&other, "OTHER"), Some(model_id_color()));
    assert_eq!(span_fg(&other, "The staging key"), Some(model_id_color()));
    // The add row is an action, not a secret: dim until it is the one.
    let add = line_with(&app, SECRETS_ADD_ROW);
    assert_eq!(span_fg(&add, SECRETS_ADD_ROW), Some(model_meta_color()));
    press(&mut app, KeyCode::Down);
    let none = line_with(&app, "No context");
    assert_eq!(span_fg(&none, "No context"), Some(model_meta_color()));
    press(&mut app, KeyCode::Down);
    let add = line_with(&app, SECRETS_ADD_ROW);
    assert_eq!(span_fg(&add, SECRETS_ADD_ROW), Some(model_selected_color()));
    assert!(bold(&add, SECRETS_ADD_ROW), "{add:?}");
}

#[test]
fn the_list_hint_drops_whole_clauses_and_keeps_the_way_out() {
    let app = open_with(&[("TOKEN", ""), ("OTHER", "")]);
    for width in 12..=90_u16 {
        let texts = body(&app, width);
        let hint = texts.last().expect("the hint");
        assert!(hint.ends_with("esc close"), "{width}: {hint:?}");
        assert!(!hint.contains('…'), "{width}: {hint:?}");
        assert!(
            crate::ui::wrap::cols(hint) <= usize::from(width),
            "{width}: {hint:?}"
        );
    }
}

// --- the delete question ---

#[test]
fn the_delete_question_takes_the_hints_row_with_the_keys_that_answer_it() {
    let mut app = open_with(&[("ROOT_PASSWORD", "Root password for staging"), ("B", "")]);
    let before = texts(&app, WIDE);
    press(&mut app, KeyCode::Char('d'));
    let after = texts(&app, WIDE);
    assert_eq!(
        after[after.len() - 2],
        "  Delete ROOT_PASSWORD? Its value can't be recovered  d delete  esc keep"
    );
    // Asked in the hint's own row, it moves nothing else on the page.
    assert_eq!(before.len(), after.len());
    assert_eq!(before[..before.len() - 2], after[..after.len() - 2]);
    let question = line_with(&app, "Delete ROOT_PASSWORD?");
    assert_eq!(span_fg(&question, "Delete ROOT"), Some(error_color()));
    assert_eq!(span_fg(&question, "esc keep"), Some(model_meta_color()));
    press(&mut app, KeyCode::Esc);
    assert_eq!(texts(&app, WIDE), before, "Esc takes the question back");
}

#[test]
fn a_narrow_delete_question_sheds_its_warning_before_its_keys() {
    let mut app = open_with(&[("ROOT_PASSWORD", "")]);
    press(&mut app, KeyCode::Char('d'));
    let tail = |width: u16| {
        let texts = body(&app, width);
        let gap = texts.iter().rposition(String::is_empty).expect("a gap");
        texts[gap + 1..].to_vec()
    };
    assert_eq!(tail(50), ["  Delete ROOT_PASSWORD?  d delete  esc keep"]);
    // Narrower still, the keys take a row of their own.
    assert_eq!(
        tail(30),
        ["  Delete ROOT_PASSWORD?", "  d delete  esc keep"]
    );
    for width in 12..=90_u16 {
        let tail = tail(width);
        assert!(tail[0].starts_with("  Delete"), "{width}: {tail:?}");
        assert!(
            tail.last().expect("rows").ends_with("esc keep"),
            "{width}: {tail:?}"
        );
    }
}

// --- the form ---

#[test]
fn the_form_asks_for_three_fields_and_explains_the_focused_one() {
    let mut app = open_with(&[]);
    press(&mut app, KeyCode::Enter);
    assert_eq!(
        body(&app, WIDE),
        [
            "  New secret",
            "  The agent is told the name and the context, never the value",
            "",
            "  ❯ Name     e.g. ROOT_PASSWORD",
            "    Value    Type or paste the value",
            "    Context  Optional: what it is for",
            "",
            "  The agent uses it as <secret:NAME>",
            "",
            "  tab/↑↓ move  enter next  esc back",
        ]
    );
    // The note under the fields shows the placeholder the name makes.
    type_in(&mut app, "root password");
    let texts = body(&app, WIDE);
    assert_eq!(texts[3], "  ❯ Name     ROOT_PASSWORD");
    assert_eq!(texts[7], "  The agent uses it as <secret:ROOT_PASSWORD>");
    press(&mut app, KeyCode::Tab);
    type_in(&mut app, VALUE);
    let texts = body(&app, WIDE);
    assert_eq!(texts[4], "  ❯ Value    ••••••••");
    assert_eq!(texts[7], "  Saved on this machine and never shown again");
    assert_eq!(texts[9], "  tab/↑↓ move  enter next  esc back");
    press(&mut app, KeyCode::Tab);
    type_in(&mut app, "The staging box");
    let texts = body(&app, WIDE);
    assert_eq!(texts[5], "  ❯ Context  The staging box");
    assert_eq!(
        texts[7],
        "  Tells the agent what it is for and when to use it"
    );
    // The last field's Enter saves.
    assert_eq!(texts[9], "  tab/↑↓ move  enter save  esc back");
    assert_eq!(texts.len(), 10, "one height on every field: {texts:#?}");
}

#[test]
fn an_edit_names_its_secret_and_keeps_the_value_by_default() {
    let app = edit_form("ROOT_PASSWORD", "Localmachine passwd");
    assert_eq!(
        body(&app, WIDE),
        [
            "  Edit ROOT_PASSWORD",
            "  The agent is told the name and the context, never the value",
            "",
            "  ❯ Name     ROOT_PASSWORD",
            "    Value    Leave empty to keep the current value",
            "    Context  Localmachine passwd",
            "",
            "  The agent uses it as <secret:ROOT_PASSWORD>",
            "",
            "  tab/↑↓ move  enter next  esc back",
        ]
    );
}

#[test]
fn the_forms_focused_field_is_lit() {
    let mut app = edit_form("TOKEN", "The staging key");
    let name = line_with(&app, "Name");
    assert_eq!(span_fg(&name, "Name"), Some(model_selected_color()));
    assert_eq!(span_fg(&name, "TOKEN"), Some(ai_color()));
    let context = line_with(&app, "Context");
    assert_eq!(span_fg(&context, "Context"), Some(model_meta_color()));
    assert_eq!(span_fg(&context, "staging"), Some(model_id_color()));
    let value = line_with(&app, "Value");
    assert_eq!(
        span_fg(&value, SECRETS_VALUE_KEEP),
        Some(model_meta_color()),
        "an empty field's words are dim"
    );
    // The placeholder is what the agent acts with; an example of one is not.
    let note = line_with(&app, "The agent uses it as");
    assert_eq!(span_fg(&note, "agent"), Some(model_meta_color()));
    assert_eq!(
        span_fg(&note, "<secret:TOKEN>"),
        Some(model_selected_color())
    );
    for _ in 0.."TOKEN".len() {
        press(&mut app, KeyCode::Backspace);
    }
    let note = line_with(&app, "The agent uses it as");
    assert_eq!(span_fg(&note, "<secret:NAME>"), Some(model_meta_color()));
}

#[test]
fn the_form_masks_the_value_one_dot_per_character() {
    let app = form_with("TOKEN", VALUE);
    let texts = texts(&app, 80);
    let value_row = row_with(&texts, "Value");
    assert_eq!(value_row.matches('•').count(), VALUE.len(), "{value_row}");
    assert!(
        texts.iter().all(|t| !t.contains(VALUE)),
        "the value never reaches a line: {texts:?}"
    );
}

#[test]
fn a_long_value_never_widens_the_page() {
    let long = "x".repeat(300);
    for width in [30_u16, 50, 80] {
        let app = form_with("TOKEN", &long);
        for line in secrets_view_lines(&app, width, TALL) {
            let text = plain(&line);
            assert!(
                crate::ui::wrap::cols(&text) <= usize::from(width),
                "{width}: {text:?}"
            );
            assert!(!text.contains("xxxx"), "{text}");
        }
    }
}

#[test]
fn a_refusal_takes_the_notes_place_in_red() {
    let mut app = form_with("TOKEN", "abc");
    press(&mut app, KeyCode::Tab);
    let before = body(&app, WIDE);
    press(&mut app, KeyCode::Enter);
    let after = body(&app, WIDE);
    assert_eq!(after[7], "  Values need at least 4 characters.");
    assert_eq!(before.len(), after.len(), "nothing moves: {after:#?}");
    let error = line_with(&app, "Values need at least 4 characters.");
    assert_eq!(span_fg(&error, "Values need"), Some(error_color()));
    // Typing answers it, and the note is back.
    type_in(&mut app, "d");
    assert_eq!(
        body(&app, WIDE)[7],
        "  Saved on this machine and never shown again"
    );
}

#[test]
fn a_long_name_wraps_its_placeholder_under_the_fields() {
    let name = "A".repeat(64);
    let app = edit_form(&name, "");
    let note: String = texts(&app, WIDE)
        .iter()
        .skip_while(|t| !t.contains("The agent uses it as"))
        .take_while(|t| !t.is_empty())
        .map(|t| t.trim())
        .collect();
    assert_eq!(note, format!("The agent uses it as<secret:{name}>"));
}

#[test]
fn height_is_the_line_count_clamped_to_the_terminal() {
    let app = form_with("TOKEN", VALUE);
    let lines = secrets_view_lines(&app, 80, TALL).len() as u16;
    assert_eq!(secrets_menu_rows(&app, 80, TALL), lines);
    assert_eq!(secrets_picker_height(&app, 80, 200), Some(lines));
    assert_eq!(secrets_picker_height(&app, 80, 4), Some(4));
}

#[test]
fn a_running_turn_keeps_its_strip_above_the_page() {
    let mut app = open_with(&[("TOKEN", "")]);
    app.begin_stream();
    app.push_chunk("streaming…");
    let lines = secrets_view_lines(&app, 80, TALL).len() as u16;
    assert!(
        secrets_picker_height(&app, 80, 200).unwrap() > lines,
        "the strip's rows ride above the page"
    );
}

#[test]
fn only_a_form_with_nothing_left_to_shed_flows() {
    // The list sheds down to its title, so nothing of it ever flows; the
    // form keeps its fields and its hint, and a terminal shorter than those
    // flows its top like any page (`docs/architecture/view-flow.md`).
    let list = open_with(&[("A", ""), ("B", ""), ("C", "")]);
    let form = form_with("TOKEN", VALUE);
    for height in 1..=20_u16 {
        assert!(
            crate::ui::view_flow(&list, 80, height, 1000).is_none(),
            "the list on {height} rows"
        );
    }
    let smallest = secrets_view_lines(&form, 80, 1).len();
    assert_eq!(smallest, 7, "the fields and the hint between the rules");
    assert!(crate::ui::view_flow(&form, 80, 7, 1000).is_none());
    let flow = crate::ui::view_flow(&form, 80, 5, 1000).expect("flows on five rows");
    assert_eq!(flow.lines.len(), smallest - 5, "the skipped top flows");
}

#[test]
fn the_list_hides_the_cursor_on_its_marker() {
    let app = open_with(&[("A", ""), ("B", "")]);
    let height = secrets_picker_height(&app, 80, 200).unwrap();
    let mut buf = buffer(80, height);
    render_secrets_picker(buf.area, &mut buf, &app);
    assert!(!cursor_visible(&app), "a list has nothing to type into");
    let marker_row = (0..height)
        .find(|&y| row(&buf, y, 80).trim_start().starts_with('❯'))
        .expect("the highlighted row wears the marker");
    assert_eq!(
        cursor_position(Rect::new(0, 0, 80, height), &app),
        (2, marker_row)
    );
}

#[test]
fn the_form_shows_the_cursor_at_the_end_of_the_focused_field() {
    let mut app = open_with(&[]);
    press(&mut app, KeyCode::Enter);
    type_in(&mut app, "AB");
    assert!(cursor_visible(&app), "the form is typed into");
    let height = secrets_picker_height(&app, 80, 200).unwrap();
    let area = Rect::new(0, 0, 80, height);
    let mut buf = buffer(80, height);
    render_secrets_picker(buf.area, &mut buf, &app);
    let name_row = (0..height)
        .find(|&y| row(&buf, y, 80).contains("Name"))
        .unwrap();
    assert_eq!(
        cursor_position(area, &app),
        (SECRETS_FIELD_COL + 2, name_row)
    );
    press(&mut app, KeyCode::Tab);
    type_in(&mut app, "abc");
    let mut buf = buffer(80, height);
    render_secrets_picker(buf.area, &mut buf, &app);
    let value_row = (0..height)
        .find(|&y| row(&buf, y, 80).contains("Value"))
        .unwrap();
    assert_eq!(
        cursor_position(area, &app),
        (SECRETS_FIELD_COL + 3, value_row),
        "one mask glyph per character typed"
    );
}

#[test]
fn a_long_value_keeps_its_caret_off_the_edge() {
    let app = form_with("KEY", LONG_TEXT);
    assert_field_ends_at_its_caret("the value", &app, "•••••");
}

#[test]
fn no_row_is_wider_than_the_terminal() {
    let context = "a context line that goes on and on well past any narrow terminal width";
    let mut app = open_with(&[("A_FAIRLY_LONG_SECRET_NAME_FOR_THE_TEST", context)]);
    for width in [16_u16, 24, 40, 80] {
        for text in texts(&app, width) {
            assert!(
                crate::ui::wrap::cols(&text) <= usize::from(width),
                "{width}: {text:?}"
            );
        }
    }
    press(&mut app, KeyCode::Enter);
    for width in [16_u16, 24, 40, 80] {
        for text in texts(&app, width) {
            assert!(
                crate::ui::wrap::cols(&text) <= usize::from(width),
                "{width}: {text:?}"
            );
        }
    }
}

#[test]
fn a_long_context_wraps_inside_the_field() {
    let context = "one two three four five six seven eight nine ten eleven twelve";
    let mut app = open_with(&[("TOKEN", context)]);
    press(&mut app, KeyCode::Enter);
    let texts = texts(&app, 40);
    let words: String = texts
        .iter()
        .filter(|t| !is_rule(t))
        .flat_map(|t| t.split_whitespace())
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        words.contains(context),
        "the whole context is shown: {texts:?}"
    );
}

#[test]
fn the_value_never_reaches_a_painted_cell() {
    let app = form_with("TOKEN", VALUE);
    let height = secrets_picker_height(&app, 80, 200).unwrap();
    let mut buf = buffer(80, height);
    render_secrets_picker(buf.area, &mut buf, &app);
    for y in 0..height {
        assert!(!row(&buf, y, 80).contains(VALUE));
    }
}

#[test]
fn both_titles_wear_the_title_dress() {
    // The list's `Secrets` and the form's `New secret` — the dress every
    // page title shares (`docs/rendering/theme.md`).
    let mut app = open_with(&[]);
    let title = secrets_view_lines(&app, 80, TALL)
        .into_iter()
        .find(|line| plain(line).trim() == "Secrets")
        .expect("the list title");
    assert!(wears_the_title_dress(&title), "{title:?}");
    press(&mut app, KeyCode::Enter);
    let title = secrets_view_lines(&app, 80, TALL)
        .into_iter()
        .find(|line| plain(line).trim() == "New secret")
        .expect("the form title");
    assert!(wears_the_title_dress(&title), "{title:?}");
}

// --- a terminal too short for the page ---

/// The list open over `n` secrets, `SECRET_0`, `SECRET_1`, ….
fn open_many(n: usize) -> App {
    let names: Vec<String> = (0..n).map(|i| format!("SECRET_{i}")).collect();
    let secrets: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), "a context")).collect();
    open_with(&secrets)
}

/// The height one row short of `texts`.
fn short_of(texts: &[String]) -> u16 {
    u16::try_from(texts.len()).expect("rows") - 1
}

/// The row wearing the `❯`.
fn highlighted(texts: &[String]) -> &str {
    texts
        .iter()
        .find(|t| t.trim_start().starts_with('❯'))
        .unwrap_or_else(|| panic!("a row is highlighted: {texts:#?}"))
}

/// How many secrets the page lists.
fn listed(texts: &[String]) -> usize {
    texts
        .iter()
        .filter(|t| t.trim_start_matches([' ', '❯']).starts_with("SECRET_"))
        .count()
}

#[test]
fn a_short_terminal_lists_as_many_secrets_as_it_has_room_for() {
    // The whole page lists every secret. Anchored on a terminal shorter than
    // that, it kept the last rows and the hint and flowed the title and the
    // first secrets, the highlighted one among them, off the top.
    let app = open_many(8);
    let whole = page_at(&app, 90, TALL);
    assert_eq!(listed(&whole), 8, "{whole:#?}");
    assert_eq!(whole.len(), 16, "{whole:#?}");
    assert_eq!(
        page_at(&app, 90, 12)[1..11],
        [
            "  Secrets",
            "  Credentials the agent uses but never sees",
            "",
            "  ❯ SECRET_0          <secret:SECRET_0>  ••••••••",
            "    SECRET_1          a context",
            "    SECRET_2",
            "    SECRET_3",
            "    SECRET_4",
            "  ↓ 4 more below",
            "  ↑↓ navigate  enter edit  n new  c copy placeholder  d delete  esc close",
        ]
    );
}

#[test]
fn the_window_follows_the_selection_and_names_what_it_hides() {
    let mut app = open_many(8);
    for _ in 0..5 {
        press(&mut app, KeyCode::Down);
    }
    let texts = page_at(&app, 90, 12);
    assert!(highlighted(&texts).contains("❯ SECRET_5"), "{texts:#?}");
    assert!(texts.iter().any(|t| t == "  ↑ 3 more above"), "{texts:#?}");
    assert!(texts.iter().any(|t| t == "  ↓ 1 more below"), "{texts:#?}");
    // The add row is the list's last row, and the window reaches it.
    for _ in 0..3 {
        press(&mut app, KeyCode::Down);
    }
    let texts = page_at(&app, 90, 12);
    assert!(highlighted(&texts).contains(SECRETS_ADD_ROW), "{texts:#?}");
    assert!(texts.iter().any(|t| t == "  ↑ 4 more above"), "{texts:#?}");
}

#[test]
fn a_long_context_is_cut_before_the_list_is() {
    let context = "word ".repeat(39);
    let secrets = [("A", context.as_str()), ("B", ""), ("C", "")];
    // Beside the list it is cut to the list's rows.
    let app = open_with(&secrets);
    let whole = page_at(&app, WIDE, TALL);
    let cut = page_at(&app, WIDE, short_of(&whole));
    assert_eq!(cut.len(), 11, "the list and its frame: {cut:#?}");
    for name in ["❯ A", "B", "C", SECRETS_ADD_ROW] {
        row_with(&cut, name);
    }
    assert!(cut[7].ends_with("word…"), "{cut:#?}");
    // Under it, to one row; then it goes, and the list is still whole.
    let whole = page_at(&app, NARROW, TALL);
    let cut = page_at(&app, NARROW, short_of(&whole));
    assert_eq!(cut.len(), 14, "{cut:#?}");
    assert!(cut[10].ends_with("word…"), "{cut:#?}");
    let bare = page_at(&app, NARROW, short_of(&cut));
    assert_eq!(bare.len(), 11, "{bare:#?}");
    assert!(!bare.iter().any(|t| t.contains("<secret:")), "{bare:#?}");
    row_with(&bare, SECRETS_ADD_ROW);
}

#[test]
fn the_list_sheds_to_its_title_and_the_highlighted_secret() {
    for width in [NARROW, 90] {
        for n in [1_usize, 2, 8] {
            let mut app = open_many(n);
            for i in 0..=n {
                let highlighted = if i == n {
                    format!("❯ {SECRETS_ADD_ROW}")
                } else {
                    format!("❯ SECRET_{i}")
                };
                assert_sheds_to_its_line(
                    |height| page_at(&app, width, height),
                    "  Secrets",
                    &highlighted,
                    "esc close",
                );
                press(&mut app, KeyCode::Down);
            }
        }
        assert_sheds_to_its_line(
            |height| page_at(&open_with(&[]), width, height),
            "  Secrets",
            SECRETS_ADD_ROW,
            "esc close",
        );
        let mut asked = open_many(3);
        press(&mut asked, KeyCode::Char('d'));
        assert_sheds_to_its_line(
            |height| page_at(&asked, width, height),
            "  Secrets",
            "❯ SECRET_0",
            "esc keep",
        );
    }
}

#[test]
fn a_short_list_is_one_height_at_every_selection() {
    for width in [NARROW, 60, 90] {
        for n in [1_usize, 2, 3, 5, 12] {
            let mut app = open_many(n);
            for height in 1..=16_u16 {
                let mut heights = Vec::new();
                for _ in 0..n {
                    heights.push(page_at(&app, width, height).len());
                    press(&mut app, KeyCode::Down);
                }
                assert!(
                    heights.windows(2).all(|pair| pair[0] == pair[1]),
                    "width {width} n {n} height {height}: {heights:?}"
                );
                press(&mut app, KeyCode::Home);
            }
        }
    }
}

#[test]
fn a_short_list_seats_the_hidden_cursor_on_its_marker() {
    let mut app = open_many(8);
    for _ in 0..4 {
        press(&mut app, KeyCode::Down);
    }
    // The region a 12-row terminal reserves: the page, whole.
    let height = secrets_picker_height(&app, 90, 12).unwrap();
    assert!(height <= 12, "{height}");
    let area = Rect::new(0, 0, 90, height);
    let mut buf = buffer(90, height);
    render_secrets_picker(area, &mut buf, &app);
    let marker_row = (0..height)
        .find(|&y| row(&buf, y, 90).trim_start().starts_with('❯'))
        .expect("the highlighted row is painted");
    assert!(row(&buf, marker_row, 90).contains("❯ SECRET_4"));
    assert_eq!(cursor_position(area, &app), (2, marker_row));
}

#[test]
fn a_short_form_sheds_its_words_and_keeps_its_fields() {
    let app = form_with("TOKEN", VALUE);
    let whole = page_at(&app, WIDE, TALL);
    assert_eq!(whole.len(), 12, "{whole:#?}");
    let has = |texts: &[String], needle: &str| texts.iter().any(|t| t.contains(needle));
    let note = "Saved on this machine";
    let subtitle = "The agent is told the name";
    // What the field is for goes first, then the line under the title, then
    // the title.
    let ten = page_at(&app, WIDE, 11);
    assert_eq!(ten.len(), 10, "{ten:#?}");
    assert!(!has(&ten, note) && has(&ten, subtitle), "{ten:#?}");
    let nine = page_at(&app, WIDE, 9);
    assert_eq!(nine.len(), 9, "{nine:#?}");
    assert!(
        !has(&nine, subtitle) && has(&nine, "New secret"),
        "{nine:#?}"
    );
    let seven = page_at(&app, WIDE, 8);
    assert_eq!(seven.len(), 7, "{seven:#?}");
    assert!(!has(&seven, "New secret"), "{seven:#?}");
    for texts in [&ten, &nine, &seven] {
        for needle in ["Name     TOKEN", "❯ Value", "Context", "esc back"] {
            assert!(has(texts, needle), "{needle:?}: {texts:#?}");
        }
    }
    // A refusal is why nothing was saved, so it stays while the title does.
    let mut refused = form_with("TOKEN", "abc");
    press(&mut refused, KeyCode::Tab);
    press(&mut refused, KeyCode::Enter);
    let error = "Values need at least 4 characters.";
    for height in 1..=12 {
        let texts = page_at(&refused, WIDE, height);
        assert!(has(&texts, error), "{height}: {texts:#?}");
    }
}

#[test]
fn the_forms_caret_follows_its_field_on_every_height_that_fits() {
    let app = form_with("TOKEN", "abc");
    for height in 7..=14_u16 {
        let height = secrets_picker_height(&app, WIDE, height).unwrap();
        let area = Rect::new(0, 0, WIDE, height);
        let mut buf = buffer(WIDE, height);
        render_secrets_picker(area, &mut buf, &app);
        let value_row = (0..height)
            .find(|&y| row(&buf, y, WIDE).contains("❯ Value"))
            .expect("the field is painted");
        assert_eq!(
            cursor_position(area, &app),
            (SECRETS_FIELD_COL + 3, value_row),
            "{height} rows"
        );
    }
}
