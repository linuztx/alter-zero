//! The attached sibling of the `/agents` follower (`docs/agents/agent-center.md`).

use super::*;
use crate::app::{ChatStatus, Theme};
use crate::ask::AskRequest;
use crate::permission::PermissionKind;
use crate::stream::{StreamEvent, ToolCallFragment};
use crate::ui::theme::{
    error_color, menu_dim_color, menu_selected_color, status_retry_color, tool_ok_color,
};
use crate::ui::wrap::cols;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

fn press(app: &mut App, code: KeyCode) {
    app.on_key(KeyEvent::new(code, KeyModifiers::NONE));
}

fn text(buf: &Buffer) -> String {
    (0..buf.area.height)
        .map(|y| row(buf, y, buf.area.width))
        .collect::<Vec<_>>()
        .join("\n")
}

fn permission() -> App {
    let mut app = App::new();
    app.open_permission(permission_view::request(
        PermissionKind::Write,
        "hello.py",
        "1 print('hi')",
    ));
    app
}

fn question() -> App {
    let mut app = App::new();
    app.open_ask(AskRequest {
        id: "q".into(),
        questions: vec![ask_view::coffee_question(), ask_view::coffee_question()],
    });
    app
}

fn host(app: &App, width: u16, height: u16) -> String {
    let mut buf = buffer(width, height);
    render_live(buf.area, &mut buf, app);
    text(&buf)
}

const OBSERVING: &str = "Controlled elsewhere · ctrl+t take control";

fn following() -> App {
    let mut app = agent_center_view::center();
    press(&mut app, KeyCode::End);
    press(&mut app, KeyCode::Enter);
    app.follow_center_chat();
    app.set_center_preview(true, true);
    app
}

fn observer<'a>(lines: &'a [String], draft: &'a TextArea) -> MirrorView<'a> {
    MirrorView {
        lines,
        controlling: false,
        draft,
        gated: false,
        editing: false,
        status: ChatStatus::Working,
        notice: None,
    }
}

fn paint(
    app: &App,
    w: u16,
    h: u16,
    page: Option<&SessionTranscript>,
    view: &MirrorView<'_>,
) -> Buffer {
    let mut buf = buffer(w, h);
    render_mirror(buf.area, &mut buf, app, page, view);
    buf
}

#[test]
fn one_window_spans_the_saved_live_seam_and_follows_only_at_the_end() {
    let mut app = following();
    let page =
        SessionTranscriptJob::new(resume_preview_width(64), &PathDisplay::VERBATIM).render(&[
            msg(Role::User, "saved question"),
            msg(Role::Assistant, "saved reply"),
        ]);
    let lines: Vec<_> = (1..=12).map(|n| format!("live {n}")).collect();
    let draft = TextArea::new();
    let mut view = observer(&lines[..4], &draft);
    let draw = |app: &mut App, view: &MirrorView<'_>| {
        let max = mirror_max_scroll(Some(&page), view.lines, 12);
        assert_eq!(max, page.len() + view.lines.len() - 6);
        app.settle_center_scroll(max);
        let buf = paint(app, 64, 12, Some(&page), view);
        (2..=8)
            .map(|y| row(&buf, y, 64).trim_end().to_owned())
            .collect::<Vec<_>>()
    };
    let seam = draw(&mut app, &view);
    assert_eq!(
        seam[..6],
        [
            "  ● saved reply",
            "",
            "  live 1",
            "  live 2",
            "  live 3",
            "  live 4"
        ]
    );
    assert!(seam[6].contains("100%"));
    press(&mut app, KeyCode::Home);
    view.lines = &lines;
    let top = draw(&mut app, &view);
    assert_eq!(top[0], "  ❯ saved question");
    assert_eq!(top[5], "  live 2");
    press(&mut app, KeyCode::End);
    let tail = draw(&mut app, &view);
    assert_eq!(tail[0], "  live 7");
    assert_eq!(tail[5], "  live 12");
    assert_eq!(mirror_max_scroll(None, &lines, 12), 6);
    assert_eq!(mirror_max_scroll(Some(&page), &[], 20), 0);
}

#[test]
fn live_rows_do_not_wait_for_disk_or_obscure_a_pinned_saved_command() {
    let mut app = following();
    let lines = ["● current work".into()];
    let draft = TextArea::new();
    let view = observer(&lines, &draft);
    app.set_center_preview(false, false);
    assert!(text(&paint(&app, 80, 16, None, &view)).contains("● current work"));
    app.set_center_preview(true, true);
    let page =
        SessionTranscriptJob::new(resume_preview_width(80), &PathDisplay::VERBATIM).render(&[
            HistoryItem::Tool(tool(
                "Bash",
                "print report",
                ToolStatus::Ok,
                &"progress\n".repeat(40),
            )),
        ]);
    app.settle_center_scroll(mirror_max_scroll(Some(&page), &lines, 16));
    let buf = paint(&app, 80, 16, Some(&page), &view);
    assert!(row(&buf, 4, 80).contains("print report"));
    assert!(row(&buf, 11, 80).contains("● current work"));
}

#[test]
fn observers_see_the_remote_title_and_status_in_the_centers_ink_but_never_a_draft() {
    let app = following();
    let draft = TextArea::from_text("private");
    let mut view = observer(&[], &draft);
    for theme in Theme::ALL {
        with_theme(theme, || {
            for (status, label, ink) in [
                (
                    ChatStatus::NeedsInput,
                    "● Needs input",
                    status_retry_color(),
                ),
                (ChatStatus::Working, "● Working", menu_selected_color()),
                (ChatStatus::Error, "! Error", error_color()),
                (ChatStatus::Ready, "○ Ready", tool_ok_color()),
                (ChatStatus::Inactive, "○ Inactive", menu_dim_color()),
            ] {
                view.status = status;
                let buf = paint(&app, 80, 20, None, &view);
                let screen = text(&buf);
                for expected in [
                    "Mirroring",
                    label,
                    "› Restore sidebar",
                    "←/esc agents",
                    "ctrl+t take control",
                    "f fork",
                    "end follow",
                ] {
                    assert!(screen.contains(expected), "{expected}: {screen}");
                }
                let header = row(&buf, 0, 80);
                let x = cols(header.split_once(label).unwrap().0) as u16;
                assert_eq!(buf[(x, 0)].fg, ink);
                assert!(buf[(2, 0)].modifier.contains(Modifier::BOLD));
                assert!(
                    !screen.contains("private")
                        && !screen.contains("ctrl+c")
                        && !screen.contains("▏")
                );
            }
        });
    }
}

#[test]
fn controller_has_a_local_caret_or_choice_keys_and_never_the_fork_action() {
    let app = following();
    let mut draft = TextArea::new();
    draft.set_text_with_cursor("send this", 4);
    let mut view = observer(&[], &draft);
    view.controlling = true;
    view.notice = Some("Control granted");
    let screen = text(&paint(&app, 80, 16, None, &view));
    for expected in [
        "Controlling",
        "Control granted",
        "❯ send▏ this",
        "ctrl+t release",
        "←/esc agents",
        "enter send",
        "ctrl+c interrupt",
    ] {
        assert!(screen.contains(expected), "{expected}: {screen}");
    }
    assert!(!screen.contains("f fork") && !screen.contains("take control"));
    view.gated = true;
    view.status = ChatStatus::NeedsInput;
    let choice = text(&paint(&app, 80, 16, None, &view));
    assert!(
        choice.contains("1–9")
            && choice.contains("enter select")
            && choice.contains("ctrl+t release"),
        "{choice}"
    );
    assert!(!choice.contains("▏") && !choice.contains("ctrl+c"));
    view.editing = true;
    let entry = text(&paint(&app, 80, 16, None, &view));
    assert!(
        entry.contains("❯ send▏ this") && entry.contains("enter answer"),
        "{entry}"
    );
    assert!(!entry.contains("ctrl+c") && !entry.contains("1–9"));
    view.controlling = false;
    assert!(!text(&paint(&app, 80, 16, None, &view)).contains("▏"));
}

#[test]
fn a_small_screen_keeps_both_escape_routes_and_the_end_of_a_wide_prompt() {
    let app = following();
    let draft = TextArea::from_text(&format!("{}\nend", "界".repeat(40)));
    let mut view = observer(&[], &draft);
    for controlling in [false, true] {
        view.controlling = controlling;
        for (w, h) in [(0, 0), (1, 1), (4, 6), (24, 9), (36, 12), (60, 16)] {
            let screen = text(&paint(&app, w, h, None, &view));
            if w >= 24 {
                assert!(
                    screen.contains("←/esc agents") && screen.contains("ctrl+t"),
                    "{screen}"
                );
                if controlling {
                    assert!(screen.contains("end▏"), "{screen}");
                }
            }
        }
    }
}

#[test]
fn only_the_live_segment_and_its_status_leave_the_host() {
    let mut app = App::new();
    app.record_user_message("saved prompt");
    app.input.set_text("private draft");
    app.set_agent_system_prompt(Some("internal context".into()));
    app.open_secrets_page();
    assert!(mirror_lines(&app, 80, 24).is_empty());
    app.begin_stream();
    app.push_chunk("streaming **now**\nnext line\u{1b}[m");
    app.set_status_times(Duration::from_secs(61), None);
    let lines = mirror_lines(&app, 80, 24);
    let live = lines.join("\n");
    for expected in ["● streaming now", "next line", "1m 1s", "tokens"] {
        assert!(live.contains(expected), "{expected}: {live}");
    }
    for private in [
        "saved prompt",
        "private draft",
        "internal context",
        "Secrets",
        "esc to interrupt",
    ] {
        assert!(!live.contains(private), "{private}: {live}");
    }
    assert!(lines.iter().all(|line| !line.contains(char::is_control)));
    app.finish_stream();
    app.end_turn(62);
    assert!(mirror_lines(&app, 80, 24).is_empty());
}

#[test]
fn stored_values_are_masked_before_wrapping_stream_text_and_in_live_display_rows() {
    use crate::secrets::{SecretDraft, SecretRegistry, SecretStore, SecretValue};

    let mut store = SecretStore::new();
    let value = "dummy-credential-long-enough-to-wrap";
    store
        .apply(&SecretDraft {
            original: None,
            name: "EXAMPLE".into(),
            value: Some(SecretValue::new(value)),
            context: String::new(),
        })
        .unwrap();
    let mut app = App::new();
    app.set_secret_redactor(SecretRegistry::new(store).redactor());
    app.begin_stream();
    app.push_chunk(value);
    let text = mirror_lines(&app, 24, 20).join("\n");
    // Markdown displays the placeholder as a link label without its brackets.
    assert!(text.contains("secret:EXAMPLE"), "{text}");
    assert!(!text.contains("dummy-credential"), "{text}");
    app.start_tool("Bash", "example", None);
    app.push_tool_output(value);
    assert!(!mirror_lines(&app, 80, 20).join("\n").contains(value));
    assert!(app.take_masked_secrets().is_empty());
}

#[test]
fn stream_work_is_bounded_before_layout_even_with_one_long_unicode_line() {
    for old in ["古".repeat(20_000), "old\n".repeat(500)] {
        let mut app = App::new();
        app.begin_stream();
        app.push_chunk(&format!("obsolete{old}\nfrontier"));
        let before = crate::ui::assistant::fed_lines();
        let lines = mirror_lines(&app, 25, 12);
        let fed = crate::ui::assistant::fed_lines() - before;
        assert!(fed <= 100, "fed {fed} lines");
        assert!(lines.len() <= 102, "got {} rows", lines.len());
        assert!(
            lines
                .iter()
                .all(|s| cols(s) <= 25 && !s.contains("obsolete"))
        );
        assert!(lines.iter().any(|s| s.contains("frontier")));
    }
}

#[test]
fn running_commands_keep_their_own_output_tail_and_clock_in_the_default_view() {
    for shell in [false, true] {
        let mut app = App::new();
        if shell {
            app.begin_shell("run tests");
        } else {
            app.begin_stream();
            app.start_tool("Bash", "run tests", None);
        }
        app.set_command_elapsed(Some(Duration::from_secs(7)));
        app.push_tool_output("old row\n2\n3\n4\n5\n6\nnew row\n");
        let lines = mirror_lines(&app, 80, 24).join("\n");
        assert!(lines.contains("new row") && lines.contains("7s"), "{lines}");
        assert!(
            !lines.contains("old row") && !lines.contains("ctrl+b"),
            "{lines}"
        );
        if !shell {
            assert!(lines.contains("● Bash(run tests)"), "{lines}");
        }
    }
}

#[test]
fn a_streaming_write_a_live_thought_and_an_independent_agent_have_their_real_cells() {
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(
        true,
        &[
            spec("a1", "Verify migration", true),
            spec("a2", "Stopped agent", true),
        ],
    );
    app.finish_agent_group(true, &[]);
    app.stop_agent("a2");
    app.apply_agent_event("a1", &StreamEvent::Chunk("Checking dependencies".into()));
    app.begin_reasoning();
    app.push_thinking("weigh the choices");
    let busy = mirror_lines(&app, 72, 18).join("\n");
    for shown in [
        "Verify migration",
        "Checking dependencies",
        "● Thinking…",
        "weigh the choices",
    ] {
        assert!(busy.contains(shown), "{shown}: {busy}");
    }
    assert!(!busy.contains("Stopped agent") && !busy.contains("task?"));
    app.finish_reasoning(1);
    app.push_tool_call_fragment(&ToolCallFragment {
        index: 0,
        name: "write".into(),
        arguments: r#"{"file_path":"live.py","content":"one\ntwo"#.into(),
    });
    let writing = mirror_lines(&app, 72, 18).join("\n");
    assert!(
        writing.contains("● Write(live.py)") && writing.contains("2 two"),
        "{writing}"
    );
    assert!(!writing.contains("weigh the choices"));
}

#[test]
fn a_live_gate_shows_the_question_not_the_hosts_keys_draft_or_saved_answers() {
    for (mut app, title, key) in [
        (
            permission(),
            "Do you want to create hello.py?",
            KeyCode::Tab,
        ),
        (
            question(),
            "favorite way to drink coffee?",
            KeyCode::Char('4'),
        ),
    ] {
        let normal = mirror_lines(&app, 80, 28).join("\n");
        assert!(
            normal.contains(title) && normal.contains("❯ 1."),
            "{normal}"
        );
        assert!(!normal.contains("Esc to cancel"));
        press(&mut app, key);
        app.input.set_text("private entry");
        app.set_controlled_elsewhere(true);
        let editing = mirror_lines(&app, 80, 28).join("\n");
        assert!(editing.contains(title), "{editing}");
        assert!(
            !editing.contains("private entry") && !editing.contains("Controlled elsewhere"),
            "{editing}"
        );
        assert_eq!(app.input.text(), "private entry");
    }
    let mut app = question();
    press(&mut app, KeyCode::Char('4'));
    app.input.set_text("private accepted");
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Right);
    assert!(app.ask().unwrap().on_submit_tab());
    let review = mirror_lines(&app, 80, 28).join("\n");
    assert!(
        review.contains("Submit answers") && !review.contains("private accepted"),
        "{review}"
    );
    press(&mut app, KeyCode::Tab);
    assert!(
        !mirror_lines(&app, 80, 28)
            .join("\n")
            .contains("private accepted")
    );
}

#[test]
fn notes_are_private_while_typing_and_after_leaving_the_field() {
    let mut app = App::new();
    app.open_ask(AskRequest {
        id: "notes".into(),
        questions: vec![ask_view::preview_question()],
    });
    press(&mut app, KeyCode::Char('n'));
    app.input.set_text("never send me");
    for editing in [true, false] {
        assert_eq!(app.ask().unwrap().editing(), editing);
        let lines = mirror_lines(&app, 88, 30).join("\n");
        assert!(
            lines.contains("Arrow function") && !lines.contains("never send me"),
            "{lines}"
        );
        press(&mut app, KeyCode::Enter);
    }
}

#[test]
fn the_host_trades_its_prompt_for_a_persistent_way_back_without_mutating_the_draft() {
    let mut app = App::new();
    app.input.set_text("an unsent line");
    app.set_controlled_elsewhere(true);
    let idle = host(&app, 64, 3);
    assert!(idle.contains(OBSERVING), "{idle}");
    assert!(!idle.contains("❯") && !cursor_visible(&app));
    app.begin_stream();
    app.push_chunk("still running");
    let busy = host(&app, 80, 10);
    assert!(
        busy.contains(OBSERVING) && busy.contains("still running"),
        "{busy}"
    );
    assert!(!busy.contains("esc to interrupt"));
    assert!(host(&app, 24, 5).contains("ctrl+t"));
    app.set_controlled_elsewhere(false);
    let local = host(&app, 80, 10);
    assert!(cursor_visible(&app) && local.contains("❯ an unsent line"));
    assert!(!local.contains(OBSERVING));
}

#[test]
fn both_host_modals_keep_the_choice_and_replace_local_keys_even_when_flowing() {
    for (mut app, choice) in [(permission(), "1. Yes"), (question(), "1. Black")] {
        app.set_controlled_elsewhere(true);
        let open = host(&app, 80, 32);
        assert!(open.contains(OBSERVING) && open.contains(choice), "{open}");
        assert!(!open.contains("Esc to cancel"));
        assert!(host(&app, 80, 4).contains(OBSERVING));
        app.set_controlled_elsewhere(false);
        assert!(!host(&app, 80, 32).contains(OBSERVING));
    }
}

#[test]
fn even_a_host_that_was_editing_an_answer_loses_the_caret() {
    for (mut app, key) in [
        (permission(), KeyCode::Tab),
        (question(), KeyCode::Char('4')),
    ] {
        press(&mut app, key);
        assert!(cursor_visible(&app));
        app.set_controlled_elsewhere(true);
        assert!(!cursor_visible(&app));
    }
}
