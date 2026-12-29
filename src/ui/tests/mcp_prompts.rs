//! The prompts MCP servers offer, on screen: their palette rows, the band
//! that names a command's arguments, and what a loading and a loaded prompt
//! show (`docs/extensions/mcp-prompts.md`).

use super::*;
use crate::mcp::{McpPromptArgument, McpPromptInfo, McpPromptServer, McpServerStatus};
use crate::ui::live::preview_lines;
use crate::ui::theme::{
    MENU_DESC_COL, MENU_MAX_COMMANDS, MENU_NO_MATCH, TOOL_PULSE_PERIOD, menu_dim_color,
    menu_selected_color, reasoning_label_color, tool_dim_color, tool_name_color,
};
use crate::ui::wrap::cols;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

fn argument(name: &str, description: &str, required: bool) -> McpPromptArgument {
    McpPromptArgument {
        name: name.to_string(),
        description: description.to_string(),
        required,
    }
}

fn prompt(name: &str, description: &str, arguments: Vec<McpPromptArgument>) -> McpPromptInfo {
    McpPromptInfo {
        name: name.to_string(),
        title: None,
        description: description.to_string(),
        arguments,
    }
}

fn server(name: &str, prompts: Vec<McpPromptInfo>) -> McpPromptServer {
    McpPromptServer {
        name: name.to_string(),
        status: McpServerStatus::Connected,
        prompts: prompts.into(),
    }
}

/// A session with the protocol's reference server and one like the user's.
fn prompts_app() -> App {
    let mut app = App::new();
    app.set_mcp_prompts(vec![
        server(
            "everything",
            vec![
                prompt(
                    "args-prompt",
                    "A prompt with two arguments, one required and one optional",
                    vec![
                        argument("city", "Name of the city", true),
                        argument("state", "", false),
                    ],
                ),
                prompt("simple-prompt", "A prompt without arguments", vec![]),
            ],
        ),
        server(
            "vercel",
            vec![prompt(
                "vercel_help",
                "How to work with Vercel from here",
                vec![],
            )],
        ),
    ]);
    app
}

fn typed(text: &str) -> App {
    let mut app = prompts_app();
    app.on_paste(text);
    app
}

/// The band below the box as plain text.
fn band(app: &App, width: u16) -> Vec<String> {
    command_menu_lines(app, width)
        .iter()
        .map(|line| plain(line).trim_end().to_string())
        .collect()
}

// --- the palette ---

#[test]
fn a_prompts_row_is_its_command_its_tag_and_what_it_does() {
    assert_eq!(
        band(&typed("/ver"), 80),
        [
            "→ /vercel:vercel_help      [MCP] How to work with Vercel from here",
            "  (1/1)",
        ]
    );
    // Without a description there is nothing after the tag, not even a space.
    let mut app = App::new();
    app.set_mcp_prompts(vec![server("s", vec![prompt("p", "", vec![])])]);
    app.on_paste("/s:");
    let row = |width| plain(&command_menu_lines(&app, width)[0]);
    assert_eq!(row(80), "→ /s:p                     [MCP]");
    assert_eq!(row(32), row(80), "nothing is cut, so nothing says so");
    assert_eq!(row(31), "→ /s:p");
}

/// A row's text and styles with its `tag` written `[…]`, so that a prompt's
/// row and a skill's can be compared.
fn untagged(line: &Line<'static>, tag: &str) -> Vec<(String, Style)> {
    line.spans
        .iter()
        .map(|span| (span.content.replacen(tag, "[…]", 1), span.style))
        .collect()
}

#[test]
fn a_prompts_row_is_a_skills_but_for_its_tag() {
    // One name and one description, listed as a skill and as a prompt. The
    // second name is wider than the column the descriptions start at.
    let words = "Commit the staged changes, push them and open a pull request";
    for (from, own) in [("git", "commit"), ("commit-commands", "commit-push-pr")] {
        let name = format!("{from}:{own}");
        let mut skill = App::new();
        skill.set_skills(vec![super::menu::smeta(&name, words)]);
        let mut mcp = App::new();
        mcp.set_mcp_prompts(vec![server(from, vec![prompt(own, words, vec![])])]);
        for app in [&mut skill, &mut mcp] {
            app.on_paste(&format!("/{from}"));
        }
        let wider = (cols("[Skill]") - cols("[MCP]")) as u16;
        let named = (cols("→ /") + cols(&name)) as u16;
        for width in 1..=120 {
            // `[Skill]` is the longer tag, so its row gets that much more. One
            // narrower than the name has no tag to make room for.
            let same = if width < named { width } else { width + wider };
            assert_eq!(
                untagged(&command_menu_lines(&mcp, width)[0], "[MCP]"),
                untagged(&command_menu_lines(&skill, same)[0], "[Skill]"),
                "{name} at {width}"
            );
        }
    }
}

#[test]
fn a_prompts_tag_stands_where_a_skills_does() {
    let mut app = prompts_app();
    app.set_skills(vec![super::menu::smeta("verify", "Try the change out")]);
    app.on_paste("/ver");
    assert_eq!(
        band(&app, 80),
        [
            "→ /verify                  [Skill] Try the change out",
            "  /vercel:vercel_help      [MCP] How to work with Vercel from here",
            "  (1/2)",
        ]
    );
}

#[test]
fn prompt_rows_share_one_description_column() {
    // A name too long for the skills' column moves every prompt's tag, so
    // that they stay in line.
    assert_eq!(
        band(&typed("/everything"), 100),
        [
            "→ /everything:args-prompt    [MCP] A prompt with two arguments, one required and one optional",
            "  /everything:simple-prompt  [MCP] A prompt without arguments",
            "  (1/2)",
        ]
    );
}

#[test]
fn a_name_over_half_the_row_moves_its_own_tag_alone() {
    let mut app = App::new();
    app.set_mcp_prompts(vec![server(
        "s",
        vec![
            prompt("plan", "Plan the day", vec![]),
            prompt("a-name-nobody-would-want-to-type-whole", "Does it", vec![]),
        ],
    )]);
    app.on_paste("/s:");
    assert_eq!(
        band(&app, 80),
        [
            "→ /s:plan                  [MCP] Plan the day",
            "  /s:a-name-nobody-would-want-to-type-whole  [MCP] Does it",
            "  (1/2)",
        ]
    );
    // Where it is under half, both make way for it.
    assert_eq!(
        band(&app, 100)[..2],
        [
            "→ /s:plan                                    [MCP] Plan the day",
            "  /s:a-name-nobody-would-want-to-type-whole  [MCP] Does it",
        ]
    );
}

#[test]
fn a_prompts_description_is_cut_on_an_ellipsis_never_wrapped() {
    // A server's prose has no length anyone here chose, so a row is a row
    // (the `$` band's rule), and one long name can't push the rest off.
    assert_eq!(
        band(&typed("/everything"), 60),
        [
            "→ /everything:args-prompt    [MCP] A prompt with two argume…",
            "  /everything:simple-prompt  [MCP] A prompt without argumen…",
            "  (1/2)",
        ]
    );
    for width in 1..=120 {
        let app = typed("/everything");
        let rows = band(&app, width);
        assert_eq!(usize::from(band_rows(&app, width)), rows.len(), "{width}");
        assert_eq!(
            rows.iter().filter(|row| !row.contains("(1/2)")).count(),
            2,
            "{width}: {rows:?}"
        );
        assert!(
            command_menu_lines(&app, width)
                .iter()
                .all(|line| cols(&plain(line)) <= usize::from(width)),
            "{width}: {rows:?}"
        );
    }
}

#[test]
fn a_narrow_terminal_sheds_the_description_then_the_tag_then_the_names_end() {
    let row = |width| band(&typed("/ver"), width).remove(0);
    assert_eq!(row(46), "→ /vercel:vercel_help      [MCP] How to work…");
    assert_eq!(row(33), "→ /vercel:vercel_help      [MCP]…");
    // The tag is whole or gone.
    assert_eq!(row(32), "→ /vercel:vercel_help");
    assert_eq!(row(21), "→ /vercel:vercel_help");
    assert_eq!(row(20), "→ /vercel:vercel_he…");
    assert_eq!(row(7), "→ /ver…");
}

#[test]
fn a_prompts_row_is_one_colour_with_the_name_alone_bold() {
    let lines = command_menu_lines(&typed("/everything"), 100);
    for (line, color, bold) in [
        (&lines[0], menu_selected_color(), true),
        (&lines[1], menu_dim_color(), false),
    ] {
        for span in line.spans.iter().filter(|s| !s.content.trim().is_empty()) {
            assert_eq!(span.style.fg, Some(color), "{line:?}");
            let name = span.content.starts_with('/');
            assert_eq!(
                span.style.add_modifier.contains(Modifier::BOLD),
                bold && name,
                "{span:?}"
            );
        }
    }
}

#[test]
fn the_built_in_rows_read_the_same_beside_prompts() {
    let bare = |app: &mut App| {
        app.on_paste("/co");
        band(app, 80)
    };
    let without = bare(&mut App::new());
    let mut app = App::new();
    app.set_mcp_prompts(vec![server(
        "context7",
        vec![prompt(
            "a-prompt-with-quite-a-long-name",
            "Look something up",
            vec![],
        )],
    )]);
    let with = bare(&mut app);
    let commands = without.len() - 1;
    assert_eq!(with[..commands], without[..commands]);
    assert!(
        with[0]
            .find("Copy the last")
            .is_some_and(|at| { cols(&with[0][..at]) == MENU_DESC_COL })
    );
    assert_eq!(
        with[commands],
        "  /context7:a-prompt-with-quite-a-long-name  [MCP] Look something up"
    );
}

#[test]
fn commands_skills_and_prompts_share_the_band() {
    // The prompts' long names move their own tags, together, and no other row.
    let mut app = prompts_app();
    app.set_skills(vec![super::menu::smeta("everyday", "Plan the day")]);
    app.on_paste("/e");
    assert_eq!(
        band(&app, 80),
        [
            "→ /export                  Copy or save the conversation as plain text",
            "  /effort                  Choose the thinking effort",
            "  /everyday                [Skill] Plan the day",
            "  /everything:args-prompt    [MCP] A prompt with two arguments, one required an…",
            "  /everything:simple-prompt  [MCP] A prompt without arguments",
            "  (1/5)",
        ]
    );
}

#[test]
fn a_servers_skill_is_told_from_the_users_and_from_a_prompt() {
    // Enter fills in its name, as it does a skill's, and what it says is its
    // server's, as a prompt's is. It shares the prompts' column.
    let mut app = prompts_app();
    app.set_skills(vec![
        super::menu::smeta("everyday", "Plan the day"),
        super::menu::served_smeta("everything", "tour", "Show what is here"),
    ]);
    app.on_paste("/every");
    assert_eq!(
        band(&app, 100)[..4],
        [
            "→ /everyday                [Skill] Plan the day",
            "  /everything:tour           [MCP skill] Show what is here",
            "  /everything:args-prompt    [MCP] A prompt with two arguments, one required and one optional",
            "  /everything:simple-prompt  [MCP] A prompt without arguments",
        ]
    );
    // It is one row however long it is, and moves the column by itself too.
    let mut app = App::new();
    app.set_skills(vec![super::menu::served_smeta(
        "everything",
        "a-longer-name",
        &"Show what is here. ".repeat(20),
    )]);
    app.on_paste("/every");
    let rows = band(&app, 80);
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert!(
        rows[0].starts_with("→ /everything:a-longer-name  [MCP skill] Show"),
        "{rows:?}"
    );
    assert!(rows[0].ends_with('…'), "{rows:?}");
}

#[test]
fn a_long_list_of_prompts_scrolls_like_any_other() {
    let mut app = App::new();
    let prompts = (1..=40)
        .map(|n| prompt(&format!("p{n:02}"), "Does it", vec![]))
        .collect();
    app.set_mcp_prompts(vec![server("s", prompts)]);
    app.on_paste("/s:");
    for _ in 0..20 {
        app.on_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
    }
    let rows = band(&app, 80);
    assert_eq!(rows.len(), MENU_MAX_COMMANDS + 1);
    assert!(rows[0].starts_with("  /s:p19 "), "{rows:?}");
    assert!(rows[2].starts_with("→ /s:p21 "), "{rows:?}");
    assert_eq!(rows[5], "  (21/40)");
}

#[test]
fn a_command_with_no_row_says_what_stops_it() {
    assert_eq!(
        band(&typed("/vercel:nope"), 80),
        ["  vercel has no prompt named nope"]
    );
    assert_eq!(band(&typed("/vercel:nope"), 20), ["  vercel has no pro…"]);
    assert_eq!(band(&typed("/nothing"), 80), [format!("  {MENU_NO_MATCH}")]);
}

// --- the band that names the arguments ---

#[test]
fn the_band_says_what_each_argument_is() {
    let app = typed("/everything:args-prompt ");
    assert_eq!(
        band(&app, 80),
        [
            "→ city   required · Name of the city",
            "  state  optional",
            "  (1/2)",
        ]
    );
    let app = typed("/everything:args-prompt Paris ");
    assert_eq!(
        band(&app, 80),
        [
            "  city   required · Name of the city",
            "→ state  optional",
            "  (2/2)",
        ]
    );
    let lines = command_menu_lines(&app, 80);
    let spans = |line: &Line<'static>| {
        line.spans
            .iter()
            .filter(|span| !span.content.trim().is_empty())
            .map(|span| {
                (
                    span.style.fg,
                    span.style.add_modifier.contains(Modifier::BOLD),
                )
            })
            .collect::<Vec<_>>()
    };
    let (lit, dim) = (Some(menu_selected_color()), Some(menu_dim_color()));
    assert_eq!(spans(&lines[0]), [(dim, false), (dim, false)]);
    // The marker, the name, what it is.
    assert_eq!(spans(&lines[1]), [(lit, false), (lit, true), (lit, false)]);
}

#[test]
fn the_band_fits_any_width_a_row_an_argument() {
    assert_eq!(
        band(&typed("/everything:args-prompt "), 24),
        ["→ city   required · Nam…", "  state  optional", "  (1/2)"]
    );
    for width in 1..=100 {
        let app = typed("/everything:args-prompt ");
        let lines = command_menu_lines(&app, width);
        assert_eq!(usize::from(band_rows(&app, width)), lines.len(), "{width}");
        assert!((2..=3).contains(&lines.len()), "{width}");
        assert!(
            lines
                .iter()
                .all(|line| cols(&plain(line)) <= usize::from(width)),
            "{width}: {:?}",
            band(&app, width)
        );
    }
}

#[test]
fn a_description_of_several_lines_is_one_row_of_the_band() {
    let mut app = App::new();
    app.set_mcp_prompts(vec![server(
        "s",
        vec![prompt(
            "p",
            "",
            vec![argument(
                "focus",
                "What to look at first:\n  spelling, tone\n\tor length",
                false,
            )],
        )],
    )]);
    app.on_paste("/s:p ");
    assert_eq!(
        band(&app, 80),
        [
            "→ focus  optional · What to look at first: spelling, tone or length",
            "  (1/1)",
        ]
    );
}

#[test]
fn a_prompt_with_many_arguments_shows_the_ones_around_the_caret() {
    let mut app = App::new();
    let arguments = (1..=9)
        .map(|n| argument(&format!("a{n}"), "", true))
        .collect();
    app.set_mcp_prompts(vec![server("s", vec![prompt("p", "", arguments)])]);
    app.on_paste("/s:p 1 2 3 4 5");
    assert_eq!(
        band(&app, 80),
        [
            "  a3  required",
            "  a4  required",
            "→ a5  required",
            "  a6  required",
            "  a7  required",
            "  (5/9)",
        ]
    );
}

#[test]
fn a_long_argument_name_leaves_room_for_what_it_is() {
    let mut app = App::new();
    app.set_mcp_prompts(vec![server(
        "s",
        vec![prompt(
            "p",
            "",
            vec![
                argument("the_name_of_an_argument_nobody_would_type", "", true),
                argument("b", "Short", false),
            ],
        )],
    )]);
    app.on_paste("/s:p ");
    assert_eq!(
        band(&app, 40),
        [
            "→ the_name_of_an_argu…  required",
            "  b                     optional · Short",
            "  (1/2)",
        ]
    );
}

// --- a prompt on its way ---

/// `/everything:args-prompt Paris` submitted, its text still being fetched.
fn loading() -> App {
    let mut app = prompts_app();
    app.record_user_message("/everything:args-prompt Paris");
    app.begin_stream();
    app.begin_prompt_load("everything");
    app
}

#[test]
fn a_prompt_on_its_way_has_a_row_in_the_strip() {
    let mut app = loading();
    let strip = |app: &App| preview_lines(app, 60, None, preview_rows(app, 60));
    let lines = strip(&app);
    assert_eq!(
        lines.iter().map(plain).collect::<Vec<_>>(),
        ["● Loading prompt from Everything…"]
    );
    let label = &lines[0].spans[1];
    assert_eq!(label.style.fg, Some(tool_name_color()));
    assert!(label.style.add_modifier.contains(Modifier::BOLD));
    // It is at work, so its bullet blinks like a running call's.
    let bullet = |app: &App| strip(app)[0].spans[0].clone();
    let lit = bullet(&app);
    app.set_pulse(TOOL_PULSE_PERIOD / 2);
    assert_ne!(bullet(&app), lit);
    // Nothing of it is left once the text is here.
    let command = std::sync::Arc::clone(&app.mcp_prompts().commands()[0]);
    app.record_prompt(&command, "What's weather in Paris?");
    assert!(
        strip(&app)
            .iter()
            .all(|line| !plain(line).contains("Loading"))
    );
}

#[test]
fn a_loading_row_fits_the_terminal() {
    for width in 1..=60 {
        let app = loading();
        let lines = preview_lines(&app, width, None, preview_rows(&app, width));
        assert_eq!(lines.len(), 1);
        assert!(
            cols(&plain(&lines[0])) <= usize::from(width.max(3)),
            "{width}"
        );
    }
}

#[test]
fn a_loading_row_never_flows_into_a_short_terminals_scrollback() {
    // It is gone in a moment, and a row that flowed takes a purge rebuild to
    // take back.
    let app = loading();
    for height in 1..=24 {
        let flow = crate::ui::view_flow(&app, 60, height, usize::MAX);
        let flowed = flow.map(|flow| flow.lines).unwrap_or_default();
        assert!(
            flowed.iter().all(|line| !plain(line).contains("Loading")),
            "{height}"
        );
    }
}

// --- a prompt that has loaded ---

/// The conversation's rows with `text` loaded for a command.
fn loaded(text: &str) -> App {
    let mut app = loading();
    let command = std::sync::Arc::clone(&app.mcp_prompts().commands()[0]);
    app.record_prompt(&command, text);
    app
}

fn inline(app: &App, width: u16) -> Vec<Line<'static>> {
    conversation_lines(&app.history, width, &PathDisplay::VERBATIM, false)
}

#[test]
fn a_loaded_prompt_is_one_dim_row_under_its_command() {
    let app = loaded("What's weather in Paris?");
    let lines = inline(&app, 80);
    assert_eq!(
        lines
            .iter()
            .map(|line| plain(line).trim_end().to_string())
            .collect::<Vec<_>>(),
        [
            "❯ /everything:args-prompt Paris",
            "",
            "Loaded prompt · 1 line (ctrl+o to expand)",
            "",
        ]
    );
    // The settled thinking line's dress: one tone, no bullet.
    let [span] = lines[2].spans.as_slice() else {
        panic!("one tone: {:?}", lines[2]);
    };
    assert_eq!(span.style.fg, Some(reasoning_label_color()));
    // What is committed as it lands is what a rebuild draws.
    let HistoryItem::HookNote(note) = app.history.last().unwrap() else {
        panic!("no note");
    };
    assert_eq!(loaded_prompt_line(note), lines[2]);
    let app = loaded("One\n\nThree");
    assert!(
        inline(&app, 80)
            .iter()
            .any(|line| plain(line) == "Loaded prompt · 3 lines (ctrl+o to expand)")
    );
}

#[test]
fn the_transcript_shows_a_prompt_as_its_server_wrote_it() {
    let app = loaded("Use this:\n\n    let x = 1;\n\tlet  y = 2;");
    let lines = transcript_lines(&app, 80);
    let rows: Vec<String> = lines
        .iter()
        .map(|line| plain(line).trim_end().to_string())
        .collect();
    let at = rows
        .iter()
        .position(|row| row == "● /everything:args-prompt (MCP)")
        .unwrap_or_else(|| panic!("no heading: {rows:?}"));
    assert_eq!(
        rows[at..at + 7],
        [
            "● /everything:args-prompt (MCP)",
            "  <mcp_prompt server=\"everything\" name=\"args-prompt\">",
            "  Use this:",
            "",
            "      let x = 1;",
            "      let  y = 2;",
            "  </mcp_prompt>",
        ]
    );
    assert_eq!(lines[at].spans[0].style.fg, Some(tool_dim_color()));
}
