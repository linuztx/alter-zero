//! The view-flow policy: which rows of a screen-tall framed view flow into
//! scrollback, and the signature the boundary tracks (`docs/architecture/view-flow.md`).

use super::*;
use crate::app::{McpOffer, McpPage};
use crate::mcp::{McpServerConfig, McpServerSnapshot, McpServerStatus, McpToolInfo};
use crate::permission::{PermissionKind, PermissionRequest};
use crate::ui::{mcp_view_lines, view_flow, view_flow_signature};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

const NO_CAP: usize = usize::MAX;

/// An `/mcp` manager open on a tool page whose description wraps far past any
/// terminal used here.
fn tall_mcp_app() -> App {
    let mut app = App::new();
    app.open_mcp_menu(vec![McpServerSnapshot {
        name: "deepwiki".to_string(),
        scope: crate::mcp::McpScope::User,
        config_path: "~/.alter-zero/mcp.json".to_string(),
        config: McpServerConfig::Http {
            url: "https://deepwiki.test/mcp".to_string(),
            headers: Default::default(),
            sse_fallback: false,
            oauth: None,
        },
        status: McpServerStatus::Connected,
        auth: None,
        identity: None,
        excluded: Vec::new(),
        kept_client: None,
        prompts: [].into(),
        prompts_error: None,
        resources: [].into(),
        templates: [].into(),
        resources_error: None,
        skills: [].into(),
        skills_error: None,
        tools: [McpToolInfo {
            name: "ask_question".to_string(),
            description: "describe ".repeat(300),
            input_schema: serde_json::json!({"type": "object"}).into(),
        }]
        .into(),
    }]);
    app.mcp_menu.as_mut().unwrap().page = McpPage::Detail(McpOffer::Tools, 0);
    app
}

/// An `/mcp` server page whose `Command:` wraps far past a short terminal,
/// so the command's first rows sit well inside the flowed top while the
/// action rows — what ↑/↓ restyle — sit in the painted tail.
fn tall_mcp_server_app(first_arg: &str) -> App {
    let mut app = App::new();
    let mut args: Vec<String> = (0..60).map(|i| format!("--flag-{i}")).collect();
    args[0] = first_arg.to_string();
    app.open_mcp_menu(vec![McpServerSnapshot {
        name: "fixture".to_string(),
        scope: crate::mcp::McpScope::User,
        config_path: "~/.alter-zero/mcp.json".to_string(),
        config: McpServerConfig::Stdio {
            command: "npx".to_string(),
            args,
            env: Default::default(),
            cwd: None,
        },
        status: McpServerStatus::Connected,
        auth: None,
        identity: None,
        excluded: Vec::new(),
        kept_client: None,
        prompts: [].into(),
        prompts_error: None,
        resources: [].into(),
        templates: [].into(),
        resources_error: None,
        skills: [].into(),
        skills_error: None,
        tools: [].into(),
    }]);
    app.mcp_menu.as_mut().unwrap().page = McpPage::Server;
    app
}

#[test]
fn no_flow_without_a_framed_view_or_when_the_page_fits() {
    let app = App::new();
    assert!(view_flow(&app, 80, 24, NO_CAP).is_none(), "no view open");
    assert!(view_flow_signature(&app, 80, 24, NO_CAP).is_none());

    // A short page fits the terminal whole — nothing flows.
    let mut app = App::new();
    app.open_mcp_menu(Vec::new());
    let lines = mcp_view_lines(&app, 80).len();
    assert!(lines < 40, "the empty list page is short: {lines}");
    assert!(view_flow(&app, 80, 40, NO_CAP).is_none());
}

#[test]
fn a_page_taller_than_the_terminal_flows_its_top() {
    // The rows the bottom anchor skips are exactly the rows that flow: the
    // page's top, in order, ending where the painted tail begins — so
    // scrollback + screen read as one contiguous page.
    let app = tall_mcp_app();
    let (width, height) = (60u16, 20u16);
    let lines = mcp_view_lines(&app, width);
    assert!(lines.len() > usize::from(height));
    let flow = view_flow(&app, width, height, NO_CAP).expect("the page overflows");
    let flowed: Vec<String> = flow.lines.iter().map(plain).collect();
    let expected: Vec<String> = lines[..lines.len() - usize::from(height)]
        .iter()
        .map(plain)
        .collect();
    assert_eq!(flowed, expected);
    assert_eq!(
        Some(flow.signature),
        view_flow_signature(&app, width, height, NO_CAP),
        "the signature helper matches the flow it stands for"
    );
}

#[test]
fn a_covering_modal_suppresses_the_flow() {
    // Eligibility mirrors the render precedence: an open permission prompt
    // paints INSTEAD of the menu, so nothing of the *menu* may flow while it
    // covers it. The prompt is flow-eligible itself now (docs/architecture/view-flow.md),
    // but this short bash prompt fits the terminal whole — so the flow the
    // menu had established must simply clean up, with nothing in its place.
    let mut app = tall_mcp_app();
    assert!(view_flow(&app, 60, 20, NO_CAP).is_some());
    app.open_permission(PermissionRequest {
        id: "perm_0".to_string(),
        kind: PermissionKind::Bash,
        target: "echo hi".to_string(),
        body: String::new(),
        detail: None,
        agent: None,
        agent_id: None,
        why_asked: None,
        skill: None,
    });
    assert!(
        view_flow(&app, 60, 20, NO_CAP).is_none(),
        "the fitting prompt covers the menu and flows nothing"
    );
}

#[test]
fn the_signature_tracks_the_flowed_rows_only() {
    // Stepping the selection restyles rows near the page's END — inside the
    // painted tail, not the flowed top — so the signature holds and the
    // boundary never purge-rebuilds for a ↑/↓ (the in-place diff repaint
    // handles it). Changing the content that actually flowed re-signs.
    let mut app = tall_mcp_server_app("--flag-0");
    let (width, height) = (60u16, 20u16);
    assert!(mcp_view_lines(&app, width).len() > usize::from(height));
    let before = view_flow_signature(&app, width, height, NO_CAP).expect("overflows");
    app.on_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
    let after = view_flow_signature(&app, width, height, NO_CAP).expect("still overflows");
    assert_eq!(before, after, "a selection step keeps the flowed top");

    // A different page top — the command's first argument, a row that
    // flowed — is a different flow.
    let other = tall_mcp_server_app("--other-0");
    let changed = view_flow_signature(&other, width, height, NO_CAP).expect("overflows");
    assert_ne!(before, changed, "changed flowed content re-signs");

    // A narrower terminal wraps differently — a different flow too.
    let narrower = view_flow_signature(&app, width - 10, height, NO_CAP).expect("overflows");
    assert_ne!(after, narrower);
}

#[test]
fn the_flow_keeps_its_newest_rows_under_the_cap() {
    // A pathological page can't turn one navigation into an unbounded write:
    // the flow keeps the rows nearest the painted tail (the newest — the
    // rebuild-cap rule), dropping the extreme top.
    let app = tall_mcp_app();
    let (width, height) = (60u16, 20u16);
    let lines = mcp_view_lines(&app, width);
    let full = lines.len() - usize::from(height);
    let cap = 5usize;
    assert!(full > cap);
    let flow = view_flow(&app, width, height, cap).expect("overflows");
    assert_eq!(flow.lines.len(), cap);
    let kept: Vec<String> = flow.lines.iter().map(plain).collect();
    let expected: Vec<String> = lines[full - cap..full].iter().map(plain).collect();
    assert_eq!(kept, expected, "the rows nearest the region are kept");
}

#[test]
fn a_picker_sheds_rows_where_a_menu_flows() {
    // The search-line pickers are framed bodies too (docs/architecture/view-flow.md), but
    // a terminal shorter than their compact page gets a smaller rung, down
    // to the search line alone, so their pages never flow. Their spot in the
    // precedence chain still sits ahead of the browsing menus: a /settings
    // menu open over an /mcp one is the painted view, so the /mcp page that
    // flows on its own flows nothing then.
    let width = 78u16;
    let mut app = App::new();
    app.open_settings();
    for height in 1..=12 {
        assert!(
            view_flow(&app, width, height, NO_CAP).is_none(),
            "{height} rows: a rung fits"
        );
    }
    let height = 3;
    let mut mcp = App::new();
    mcp.open_mcp_menu(Vec::new());
    assert!(
        view_flow(&mcp, width, height, NO_CAP).is_some(),
        "the /mcp page flows on its own"
    );
    let mut both = App::new();
    both.open_mcp_menu(Vec::new());
    both.open_settings();
    assert!(
        view_flow(&both, width, height, NO_CAP).is_none(),
        "the settings page is the painted one, and it fits"
    );
}

#[test]
fn a_screen_tall_permission_prompt_flows_its_top() {
    // The permission prompt is a framed view like the rest now
    // (docs/architecture/view-flow.md): a page taller than the terminal flows its static
    // top — the opening rule, the title, the body's first rows — while the
    // tail block stays painted. Stepping the selection restyles option rows
    // near the page's end, so the flowed top holds its signature and ↑/↓
    // never purge-rebuilds.
    let body: String = (1..=200).map(|n| format!("{n:>3} line {n}\n")).collect();
    let mut app = App::new();
    app.open_permission(PermissionRequest {
        id: "perm_flow".to_string(),
        kind: PermissionKind::Write,
        target: "big.py".to_string(),
        body: body.trim_end().to_string(),
        detail: None,
        agent: None,
        agent_id: None,
        why_asked: None,
        skill: None,
    });
    let (width, height) = (70u16, 24u16);
    let flow = view_flow(&app, width, height, NO_CAP).expect("the prompt overflows");
    let top: Vec<String> = flow.lines.iter().map(plain).collect();
    assert!(
        top[0].starts_with('─'),
        "the flow opens at the rule: {top:?}"
    );
    assert!(
        top.iter().any(|r| r.contains("Create file")),
        "the title flowed: {top:?}"
    );
    let before = view_flow_signature(&app, width, height, NO_CAP).expect("overflows");
    app.on_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
    let after = view_flow_signature(&app, width, height, NO_CAP).expect("still overflows");
    assert_eq!(before, after, "a selection step keeps the flowed top");

    // A prompt that fits keeps the ordinary modal geometry — no flow.
    let mut small = App::new();
    small.open_permission(PermissionRequest {
        id: "perm_small".to_string(),
        kind: PermissionKind::Bash,
        target: "echo hi".to_string(),
        body: String::new(),
        detail: None,
        agent: None,
        agent_id: None,
        why_asked: None,
        skill: None,
    });
    assert!(view_flow(&small, width, height, NO_CAP).is_none());
}

/// An ask modal whose one question carries enough described options to
/// overflow every terminal height used here.
fn tall_ask_app() -> App {
    let mut app = App::new();
    app.open_ask(crate::ask::AskRequest {
        id: "ask_flow".to_string(),
        questions: vec![crate::ask::AskQuestion {
            question: "Which of these would you like to pick from this long list?".to_string(),
            header: "Long list".to_string(),
            options: (0..8)
                .map(|i| crate::ask::AskOption {
                    label: format!("Option number {i}"),
                    description: "A description that explains this option".to_string(),
                    preview: None,
                })
                .collect(),
            multi_select: false,
        }],
    });
    app
}

#[test]
fn a_screen_tall_ask_modal_flows_its_top() {
    // The ask modal is the permission prompt's sibling here too
    // (docs/architecture/view-flow.md): a page taller than the terminal used to drop its
    // top rows — the chip strip, the question, the first options — into no
    // buffer at all (the reported "small terminal hides the texts"). The page
    // sheds what the choice doesn't need first (docs/tools/ask.md); shorter than
    // even its smallest page, the skipped top flows into real scrollback,
    // where the terminal's own scrolling reads it, and the painted tail keeps
    // the interactive rows.
    let app = tall_ask_app();
    let (width, height) = (60u16, 7u16);
    let lines = crate::ui::ask_lines(&app, width, height);
    assert!(lines.len() > usize::from(height), "the page overflows");
    let flow = view_flow(&app, width, height, NO_CAP).expect("the page overflows");
    let flowed: Vec<String> = flow.lines.iter().map(plain).collect();
    let expected: Vec<String> = lines[..lines.len() - usize::from(height)]
        .iter()
        .map(plain)
        .collect();
    assert_eq!(flowed, expected, "the skipped top is what flows");
    assert!(
        flowed[0].starts_with('─'),
        "the flow opens at the page's top rule: {flowed:?}"
    );
    assert!(
        flowed.iter().any(|r| r.contains("Which of these")),
        "the question rides the flow: {flowed:?}"
    );
    assert_eq!(
        Some(flow.signature),
        view_flow_signature(&app, width, height, NO_CAP),
        "the signature helper matches the flow it stands for"
    );

    // Stepping between two rows inside the painted tail holds the flowed
    // top's signature — no purge rebuild for a tail-only ↑/↓ (the
    // permission prompt's rule). ↑ wraps to Chat, ↑ again to the Other row;
    // both sit in the window's tail, under the same flowed top.
    let mut app = tall_ask_app();
    app.on_key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE));
    let a = view_flow_signature(&app, width, height, NO_CAP).expect("overflows");
    app.on_key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE));
    let b = view_flow_signature(&app, width, height, NO_CAP).expect("still overflows");
    assert_eq!(a, b, "a tail-only step keeps the flowed top");

    // A modal that fits flows nothing — the region alone shows it whole.
    let mut small = App::new();
    small.open_ask(crate::ask::AskRequest {
        id: "ask_small".to_string(),
        questions: vec![crate::ask::AskQuestion {
            question: "Coffee?".to_string(),
            header: "Coffee".to_string(),
            options: vec![crate::ask::AskOption {
                label: "Yes".to_string(),
                description: String::new(),
                preview: None,
            }],
            multi_select: false,
        }],
    });
    assert!(view_flow(&small, width, 40, NO_CAP).is_none());
}

/// The ↓ background manager open on one shell's **details** page — the
/// live-tailing page whose top used to be dropped into no buffer at all on a
/// short terminal (`docs/tools/background.md`).
fn tall_background_app() -> App {
    let mut app = App::new();
    app.bg_started(
        "bash_1",
        "for i in $(seq 1 100); do echo $i; sleep 1; done",
        None,
        true,
        None,
    );
    for i in 1..=20 {
        app.bg_output("bash_1", &format!("{i}\n"));
    }
    app.set_background_runtime("bash_1", std::time::Duration::from_secs(64));
    app.open_background_view();
    app.background_view = Some(BackgroundView::Details {
        id: "bash_1".to_string(),
    });
    app
}

#[test]
fn the_background_managers_details_page_flows_its_top() {
    // The reported bug: a details page taller than the terminal bottom-
    // anchored, and the rows it skipped — the top rule, the `Shell details`
    // title, the status/runtime fields — went into NO buffer at all, so
    // scrolling the terminal up showed the conversation running straight
    // into a headless box. They flow into real scrollback now, like every
    // other framed view (`docs/architecture/view-flow.md`).
    let app = tall_background_app();
    let (width, height) = (60u16, 12u16);
    let lines = crate::ui::background_view_lines(&app, width, height);
    assert!(lines.len() > usize::from(height), "the page overflows");
    let flow = view_flow(&app, width, height, NO_CAP).expect("the details page overflows");
    let flowed: Vec<String> = flow.lines.iter().map(plain).collect();
    let expected: Vec<String> = lines[..lines.len() - usize::from(height)]
        .iter()
        .map(plain)
        .collect();
    assert_eq!(flowed, expected, "the skipped top is what flows");
    assert!(
        flowed[0].starts_with('─'),
        "the flow opens at the page's top rule: {flowed:?}"
    );
    assert!(
        flowed.iter().any(|r| r.contains("Shell details")),
        "the title rides the flow: {flowed:?}"
    );
    assert_eq!(
        Some(flow.signature),
        view_flow_signature(&app, width, height, NO_CAP),
        "the signature helper matches the flow it stands for"
    );
}

#[test]
fn the_details_pages_flowed_top_freezes_while_the_shell_ticks() {
    // The details page live-tails: its runtime advances every second and its
    // output box follows each piece of output, each on a frame of its own
    // (`ui::animation_frame_in`). Signing those rows would purge-rebuild the
    // whole screen on every one of those frames, so this one page
    // signs the **shell it describes** instead: the rows committed above the
    // region freeze there, which is what scrollback holds anyway.
    let mut app = tall_background_app();
    let (width, height) = (60u16, 10u16);
    let flowed: Vec<String> = view_flow(&app, width, height, NO_CAP)
        .expect("overflows")
        .lines
        .iter()
        .map(plain)
        .collect();
    assert!(
        flowed.iter().any(|r| r.contains("Running for 1m 4s")),
        "the ticking runtime row is inside the flow at this height: {flowed:?}"
    );
    let before = view_flow_signature(&app, width, height, NO_CAP).expect("overflows");
    app.set_background_runtime("bash_1", std::time::Duration::from_secs(65));
    app.bg_output("bash_1", "21\n");
    let after = view_flow_signature(&app, width, height, NO_CAP).expect("still overflows");
    assert_eq!(before, after, "a tick must not churn a purge rebuild");
}

#[test]
fn a_flowing_details_page_holds_its_height_as_its_first_lines_arrive() {
    // The box is as tall as its output, and the flow's signature counts the
    // rows it flows: were the box still filling while its page flows, a
    // shell's first lines would each cost a purge rebuild.
    let mut app = App::new();
    app.bg_started("bash_1", "npm run dev", None, true, None);
    app.open_background_view();
    app.background_view = Some(BackgroundView::Details {
        id: "bash_1".to_string(),
    });
    let (width, height) = (60u16, 10u16);
    let silent = view_flow_signature(&app, width, height, NO_CAP).expect("overflows");
    for line in 1..=12 {
        app.bg_output("bash_1", &format!("{line}\n"));
        assert_eq!(
            view_flow_signature(&app, width, height, NO_CAP),
            Some(silent),
            "after line {line}"
        );
    }
}

#[test]
fn a_details_page_re_signs_its_flow_once_as_its_shell_ends() {
    // What froze above the region said `Running for 1m 4s`. The end rewrites
    // it, once: after that nothing on the page moves, so it signs its rows
    // like any other.
    let mut app = tall_background_app();
    let (width, height) = (60u16, 10u16);
    let running = view_flow_signature(&app, width, height, NO_CAP).expect("overflows");
    app.set_unix_clock(|| 1_797_609_480);
    app.bg_exited("bash_1", Some(0), false);
    let flow = view_flow(&app, width, height, NO_CAP).expect("still overflows");
    assert_ne!(flow.signature, running, "the rows above the region are old");
    let flowed: Vec<String> = flow.lines.iter().map(plain).collect();
    assert!(
        flowed.iter().any(|r| r.contains("✔ Exit 0 after 1m 4s")),
        "{flowed:?}"
    );
    app.bg_output("bash_1", "late\n");
    app.set_background_runtime("bash_1", std::time::Duration::from_secs(99));
    assert_eq!(
        view_flow_signature(&app, width, height, NO_CAP),
        Some(flow.signature)
    );
}

#[test]
fn a_real_move_off_the_details_page_re_signs_the_flow() {
    // Freezing is only for the tick: everything that actually moves the page
    // re-signs, and the boundary's purge rebuild re-flows it — a different
    // shell, a walk back to the list, a resize.
    let (width, height) = (60u16, 12u16);
    let mut app = tall_background_app();
    let details = view_flow_signature(&app, width, height, NO_CAP).expect("overflows");

    let mut other = tall_background_app();
    other.bg_started("bash_2", "ping x.com", None, true, None);
    other.bg_output("bash_2", "1\n2\n3\n");
    other.background_view = Some(BackgroundView::Details {
        id: "bash_2".to_string(),
    });
    let ping = view_flow_signature(&other, width, height, NO_CAP).expect("overflows too");
    assert_ne!(
        details, ping,
        "a different shell's page is a different flow"
    );

    assert_ne!(
        Some(details),
        view_flow_signature(&app, width, height - 2, NO_CAP),
        "a resize re-signs: two more rows flow"
    );

    app.background_view = Some(BackgroundView::List { selected: 0 });
    assert_ne!(
        Some(details),
        view_flow_signature(&app, width, height, NO_CAP),
        "walking back to the list re-signs"
    );
}

#[test]
fn the_managers_list_pages_never_flow() {
    // The runtimes tick, so rows of them in scrollback would go stale or cost
    // a purge rebuild a second. The list sheds down to its title instead, the
    // `/worktree` page's rule, and the finished shells' page with it — and so
    // does a Details view whose shell has gone, which renders the list
    // (`background_view_lines`' fallback).
    let mut app = App::new();
    for i in 0..8 {
        app.bg_started(
            &format!("bash_{i}"),
            &format!("sleep {i}"),
            Some("Wait a while".to_string()),
            true,
            None,
        );
    }
    app.bg_exited("bash_6", Some(1), false);
    app.bg_exited("bash_7", None, true);
    app.open_background_view();
    for view in [
        BackgroundView::List { selected: 0 },
        BackgroundView::List { selected: 5 },
        BackgroundView::List { selected: 6 }, // the finished ones' row
        BackgroundView::Earlier { selected: 0 },
        BackgroundView::Earlier { selected: 1 },
        BackgroundView::Details {
            id: "ghost".to_string(),
        },
    ] {
        app.background_view = Some(view.clone());
        for height in 1..=20u16 {
            assert!(
                view_flow(&app, 60, height, NO_CAP).is_none(),
                "{view:?} at {height} rows"
            );
        }
    }
}

/// A turn with a `bash` call streaming its output — the strip content the
/// user reported losing on a short terminal (`docs/architecture/strip-flow.md`).
fn streaming_bash_app() -> App {
    let mut app = verbose_app();
    app.begin_stream();
    app.start_tool("Bash", "ping google.com -c 100 -4", None);
    for i in 1..=20 {
        app.push_tool_output(&format!("64 bytes from 1e100.net: icmp_seq={i}\n"));
    }
    app.set_status_times(std::time::Duration::from_secs(64), None);
    app.set_command_elapsed(Some(std::time::Duration::from_secs(64)));
    app
}

#[test]
fn a_squeezed_strip_flows_the_rows_it_cannot_paint() {
    // The reported bug: as the terminal shrinks, `preview_lines` trimmed the
    // running cell from the END — the `+N lines` footer and the ctrl+b hint
    // first, then the output rows, then the header — into no buffer at all.
    // They flow into real scrollback now, so the cell **scrolls**: its top
    // freezes above the region and the newest rows keep the screen.
    let app = streaming_bash_app();
    let (width, height) = (60u16, 11u16);
    let want = crate::ui::preview_rows(&app, width);
    let painted = crate::ui::fitted_preview_rows(&app, width, height);
    assert!(
        painted < want,
        "the fixture must squeeze the preview ({painted} of {want} rows)"
    );
    let flow = view_flow(&app, width, height, NO_CAP).expect("the strip overflows");
    let flowed: Vec<String> = flow.lines.iter().map(plain).collect();
    assert_eq!(
        flowed.len(),
        usize::from(want - painted),
        "exactly the rows the paint cannot show: {flowed:?}"
    );
    assert!(
        flowed[0].contains("Bash(ping google.com -c 100 -4)"),
        "the cell's header is what freezes above the region: {flowed:?}"
    );
}

#[test]
fn the_strips_flow_freezes_while_the_command_streams() {
    // The strip ticks at the turn's 32ms animation cadence — the output
    // tail, the elapsed, the breathing bullet. Signing its rows would
    // purge-rebuild the screen thirty times a second, so it is signed on
    // what the strip is *of* and the flowed rows freeze (the ↓ manager's
    // rule, `docs/architecture/view-flow.md`).
    let mut app = streaming_bash_app();
    let (width, height) = (60u16, 11u16);
    let before = view_flow_signature(&app, width, height, NO_CAP).expect("overflows");
    app.push_tool_output("64 bytes from 1e100.net: icmp_seq=21\n");
    app.set_status_times(std::time::Duration::from_secs(65), None);
    let after = view_flow_signature(&app, width, height, NO_CAP).expect("still overflows");
    assert_eq!(before, after, "a streamed line must not churn a rebuild");
}

#[test]
fn a_new_call_and_a_resize_re_sign_the_strips_flow() {
    let (width, height) = (60u16, 11u16);
    let app = streaming_bash_app();
    let first = view_flow_signature(&app, width, height, NO_CAP).expect("overflows");

    let mut next = streaming_bash_app();
    next.end_tool("done", true);
    next.start_tool("Bash", "ping example.com -c 100 -4", None);
    for i in 1..=20 {
        next.push_tool_output(&format!("64 bytes from example: icmp_seq={i}\n"));
    }
    assert_ne!(
        Some(first),
        view_flow_signature(&next, width, height, NO_CAP),
        "a different call is a different flow"
    );
    assert_ne!(
        Some(first),
        view_flow_signature(&app, width, height - 2, NO_CAP),
        "a resize re-signs: two more rows flow"
    );
}

#[test]
fn a_strip_that_fits_flows_nothing() {
    // The common case is untouched: a terminal with room for the whole cell
    // paints it whole and commits nothing above the region.
    let app = streaming_bash_app();
    assert!(
        view_flow(&app, 60, 40, NO_CAP).is_none(),
        "nothing flows while the strip fits"
    );
    // …and neither does an idle session with no strip at all.
    assert!(view_flow(&App::new(), 60, 6, NO_CAP).is_none());
}

#[test]
fn a_starved_strip_flows_its_status_line_too() {
    // Past the preview, `live_layout` starves the strip itself — on a
    // terminal this short the status line is dropped as well. It freezes
    // above the region rather than vanishing ("freeze the status indicator
    // if it's not visible in the active window").
    let app = streaming_bash_app();
    let (width, height) = (60u16, 4u16);
    let flow = view_flow(&app, width, height, NO_CAP).expect("the strip overflows");
    let flowed: Vec<String> = flow.lines.iter().map(plain).collect();
    assert!(
        flowed.iter().any(|r| r.contains("esc to interrupt")),
        "the status line rides the flow: {flowed:?}"
    );
    assert!(
        flowed[0].contains("Bash(ping google.com -c 100 -4)"),
        "the flow still opens at the strip's own top: {flowed:?}"
    );
}

#[test]
fn a_streaming_replys_frontier_never_flows() {
    // A reply's preview is its **uncommitted** frontier: `StreamRender`
    // commits every completed line to scrollback already, so its dropped
    // rows are not lost — and flowing a frontier that grows per chunk would
    // re-sign the flow on every chunk. Only live cells, which reach no
    // buffer until they resolve, flow.
    let mut app = App::new();
    app.begin_stream();
    for i in 0..40 {
        app.push_chunk(&format!("word{i} "));
    }
    app.set_stream_preview_rows(8);
    assert!(
        view_flow(&app, 60, 10, NO_CAP).is_none(),
        "the frontier is already committed row by row — nothing to freeze"
    );
}

/// A turn generating a 30-line `write`, its content still open.
fn streaming_write_app(lines: usize, closed: bool) -> App {
    let content: String = (1..=lines).map(|i| format!("row {i}\n")).collect();
    let encoded = serde_json::to_string(&content).expect("a string encodes");
    let content = if closed {
        format!("{encoded}}}")
    } else {
        encoded[..encoded.len() - 1].to_string()
    };
    let mut app = App::new();
    app.begin_stream();
    app.push_tool_call_fragment(&crate::stream::ToolCallFragment {
        index: 0,
        name: "write".to_string(),
        arguments: format!(r#"{{"file_path":"a.py","content":{content}"#),
    });
    app
}

#[test]
fn a_streaming_write_is_a_live_cell_the_strip_flows_rather_than_trims() {
    let app = streaming_write_app(30, false);
    let (width, height) = (60u16, 8u16);
    assert_eq!(
        crate::ui::live::strip_content_preview_rows(&app, width, height),
        crate::ui::preview_rows(&app, width),
        "the content is built at its full ask"
    );
    let flow = view_flow(&app, width, height, NO_CAP).expect("the strip overflows");
    assert!(
        plain(&flow.lines[0]).contains("Write(a.py)"),
        "the header freezes above the region: {:?}",
        flow.lines.iter().map(plain).collect::<Vec<_>>()
    );
}

#[test]
fn a_streaming_writes_flow_holds_while_lines_arrive_and_re_signs_when_it_finishes() {
    let (width, height) = (60u16, 8u16);
    let before = view_flow_signature(&streaming_write_app(30, false), width, height, NO_CAP)
        .expect("overflows");
    let after = view_flow_signature(&streaming_write_app(31, false), width, height, NO_CAP)
        .expect("still overflows");
    assert_eq!(before, after, "a streamed line must not churn a rebuild");
    let finished = view_flow_signature(&streaming_write_app(31, true), width, height, NO_CAP)
        .expect("still overflows");
    assert_ne!(
        after, finished,
        "the flip from tail to head replaces every row, so it re-signs"
    );
}

#[test]
fn a_long_message_from_a_server_flows_its_top() {
    // What a server asks is never cut (`docs/extensions/mcp-elicitation.md`): the page
    // is as long as its message, and what is above the terminal is in the
    // scrollback, from the rule and who asks on.
    let message: Vec<String> = (0..40).map(|n| format!("Line {n} of the terms.")).collect();
    let app = super::elicit_view::asking(&serde_json::json!({"message": message.join("\n")}));
    let (width, height) = (60u16, 20u16);
    let lines: Vec<String> = crate::ui::elicit_lines(&app, width, height)
        .iter()
        .map(plain)
        .collect();
    let flow = view_flow(&app, width, height, NO_CAP).expect("the page overflows");
    let flowed: Vec<String> = flow.lines.iter().map(plain).collect();
    assert_eq!(flowed, lines[..lines.len() - usize::from(height)]);
    assert!(flowed[1].contains("asks for your approval"), "{flowed:#?}");
    let whole = lines.join("\n");
    for line in &message {
        assert!(whole.contains(line.as_str()), "{line}");
    }
}
