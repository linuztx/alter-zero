//! The Ctrl+O transcript pager and Ctrl+D context-debug view state
//! (`docs/rendering/transcript-navigation.md`, `docs/context/context.md`).

use super::*;
use crate::app::views::TOOL_VIEW_PAGE;

#[test]
fn question_mark_is_ignored_in_the_tool_view() {
    let mut app = App::new();
    app.on_key(ctrl('o'));
    app.on_key(key(KeyCode::Char('?')));
    assert!(!app.shortcuts_open, "the tool view has no composer or band");
}

#[test]
fn ctrl_o_dismisses_the_band_like_any_other_key() {
    // The band's rule is "any key but Esc closes it, then acts normally"
    // (docs/input/shortcuts.md) — the global Ctrl+O arm is no exception, so the
    // band must not re-show under the box after the overlay round-trip.
    let mut app = App::new();
    app.on_key(key(KeyCode::Char('?')));
    assert!(app.shortcuts_open);
    app.on_key(ctrl('o')); // into the overlay
    assert!(!app.shortcuts_open, "opening the overlay closes the band");
    app.on_key(ctrl('o')); // and back
    assert!(
        !app.shortcuts_open,
        "the band stays closed after the round-trip"
    );
}

#[test]
fn ctrl_o_toggles_into_and_out_of_the_tool_view() {
    let mut app = App::new();
    assert_eq!(app.view, View::Conversation);
    assert_eq!(app.on_key(ctrl('o')), Action::ToggleToolView);
    assert_eq!(app.view, View::ToolOutput);
    assert_eq!(app.on_key(ctrl('o')), Action::ToggleToolView);
    assert_eq!(app.view, View::Conversation);
}

// ===== Ctrl+D context-debug view (docs/context/context.md) =====

#[test]
fn ctrl_d_toggles_into_and_out_of_the_context_debug_view() {
    let mut app = App::new();
    assert_eq!(app.view, View::Conversation);
    assert_eq!(app.on_key(ctrl('d')), Action::ToggleContextDebug);
    assert_eq!(app.view, View::ContextDebug);
    assert_eq!(app.on_key(ctrl('d')), Action::ToggleContextDebug);
    assert_eq!(app.view, View::Conversation);
}

#[test]
fn q_and_esc_close_the_context_debug_view() {
    for code in [KeyCode::Char('q'), KeyCode::Esc] {
        let mut app = App::new();
        app.on_key(ctrl('d'));
        assert_eq!(app.on_key(key(code)), Action::ToggleContextDebug);
        assert_eq!(app.view, View::Conversation, "{code:?} closes");
    }
}

#[test]
fn ctrl_d_is_inert_in_the_other_overlays_and_ctrl_o_in_it() {
    // All three full-screen views share the alternate screen, so they
    // never stack: Ctrl+D does nothing under the tool view or the resume
    // picker, and Ctrl+O does nothing under the context-debug view.
    let mut app = App::new();
    app.on_key(ctrl('o'));
    assert_eq!(app.on_key(ctrl('d')), Action::None);
    assert_eq!(app.view, View::ToolOutput);

    let mut app = App::new();
    app.open_resume_picker(Vec::new(), String::new());
    assert_eq!(app.on_key(ctrl('d')), Action::None);
    assert_eq!(app.view, View::ResumePicker);

    let mut app = App::new();
    app.on_key(ctrl('d'));
    assert_eq!(app.on_key(ctrl('o')), Action::None);
    assert_eq!(app.view, View::ContextDebug);
}

#[test]
fn ctrl_d_works_mid_turn_like_ctrl_o() {
    // The conversation keeps streaming underneath; the debug view only
    // reads state, so it opens even while a turn is active.
    let mut app = App::new();
    app.record_user_message("hi");
    app.begin_stream();
    assert_eq!(app.on_key(ctrl('d')), Action::ToggleContextDebug);
    assert_eq!(app.view, View::ContextDebug);
}

#[test]
fn scroll_keys_move_the_context_debug_offset() {
    let mut app = App::new();
    app.on_key(ctrl('d'));
    assert!(app.debug_follow, "opens pinned to the bottom");
    app.on_key(key(KeyCode::Up));
    assert!(!app.debug_follow, "scrolling up unpins");
    app.debug_scroll = 5;
    app.on_key(key(KeyCode::Up));
    assert_eq!(app.debug_scroll, 4);
    app.on_key(key(KeyCode::Down));
    assert_eq!(app.debug_scroll, 5);
    app.on_key(key(KeyCode::PageUp));
    assert_eq!(app.debug_scroll, 0);
    app.on_key(key(KeyCode::PageDown));
    assert_eq!(app.debug_scroll, TOOL_VIEW_PAGE);
    app.on_key(key(KeyCode::Home));
    assert_eq!(app.debug_scroll, 0);
    app.on_key(key(KeyCode::End));
    assert_eq!(app.debug_scroll, usize::MAX, "End settles at the draw");
}

#[test]
fn settle_debug_scroll_caps_a_stale_offset_and_repins_follow() {
    let mut app = App::new();
    app.on_key(ctrl('d'));
    app.debug_follow = false;
    app.debug_scroll = 100;
    app.settle_debug_scroll(7);
    assert_eq!(app.debug_scroll, 7);
    assert!(app.debug_follow, "hitting the end re-engages follow");
    app.debug_follow = false;
    app.debug_scroll = 3;
    app.settle_debug_scroll(7);
    assert_eq!(app.debug_scroll, 3, "an in-range offset is kept");
}

#[test]
fn left_and_right_queue_a_step_between_entries() {
    // The key only says which way: where the neighbouring entry starts is a
    // fact about the rendered page — its width, its wrapping — so the draw
    // resolves it (`docs/context/context.md`).
    let mut app = App::new();
    app.on_key(ctrl('d'));
    assert_eq!(app.on_key(key(KeyCode::Left)), Action::None);
    assert_eq!(app.debug_moves, [PagerMove::Step(EntryJump::Previous)]);
    assert_eq!(app.on_key(key(KeyCode::Right)), Action::None);
    assert_eq!(
        app.debug_moves,
        [
            PagerMove::Step(EntryJump::Previous),
            PagerMove::Step(EntryJump::Next)
        ],
        "every press waits its turn — the newest no longer wins"
    );
    // A scroll pressed behind them waits too, so it lands after them.
    app.on_key(key(KeyCode::PageDown));
    assert_eq!(app.debug_moves.last(), Some(&PagerMove::On(TOOL_VIEW_PAGE)));
    assert_eq!(app.debug_scroll, 0, "the scroll waits with the steps");
}

#[test]
fn a_step_lands_on_the_neighbouring_entrys_header() {
    // The page's entries start on these rows, and the window's top row is
    // the scroll offset: ← goes to the header above the top row — the start
    // of the entry being read, else the one before it — and → to the next
    // header below it.
    let rows = [0, 6, 14, 30];
    let mut app = App::new();
    app.on_key(ctrl('d'));
    app.settle_debug_scroll(40); // tail-following: the top row is 40
    app.on_key(key(KeyCode::Left));
    app.resolve_debug_moves(&rows, 40);
    assert_eq!(app.debug_scroll, 30, "the last entry's header");
    assert!(!app.debug_follow, "a step unpins the tail");
    assert!(app.debug_moves.is_empty(), "the step is spent");
    app.on_key(key(KeyCode::Left));
    app.resolve_debug_moves(&rows, 40);
    assert_eq!(app.debug_scroll, 14);
    // In the middle of an entry, ← goes back to its own header first.
    app.debug_scroll = 9;
    app.on_key(key(KeyCode::Left));
    app.resolve_debug_moves(&rows, 40);
    assert_eq!(app.debug_scroll, 6);
    app.on_key(key(KeyCode::Right));
    app.resolve_debug_moves(&rows, 40);
    assert_eq!(app.debug_scroll, 14);
}

#[test]
fn every_press_before_a_draw_takes_its_own_step() {
    // A laggy link, or a busy machine, can deliver several keys between two
    // draws. Each ← or → is a step of its own: three → from the top land
    // three entries on, where the newest press used to win and the three
    // took one step between them.
    let rows = [0, 6, 14, 30];
    let mut app = App::new();
    app.on_key(ctrl('d'));
    app.on_key(key(KeyCode::Home));
    for _ in 0..3 {
        app.on_key(key(KeyCode::Right));
    }
    app.resolve_debug_moves(&rows, 40);
    assert_eq!(app.debug_scroll, 30, "three presses, three entries on");
    // ← then → from an entry's first row: back to the one before it, then
    // on to this one again — not the newest press alone, which went past.
    app.debug_scroll = 14;
    app.on_key(key(KeyCode::Left));
    app.on_key(key(KeyCode::Right));
    app.resolve_debug_moves(&rows, 40);
    assert_eq!(app.debug_scroll, 14, "back, then on again");
}

#[test]
fn a_scroll_pressed_behind_a_pending_step_lands_after_it() {
    // → then PageDown before a draw: the step, then the page. The scroll
    // used to move the window at once and the step then resolved from
    // there, an entry further on than the keys asked for.
    let rows = [0, 6, 14, 30];
    let mut app = App::new();
    app.on_key(ctrl('d'));
    app.on_key(key(KeyCode::Home));
    app.on_key(key(KeyCode::Right));
    app.on_key(key(KeyCode::PageDown));
    app.resolve_debug_moves(&rows, 40);
    assert_eq!(app.debug_scroll, 6 + TOOL_VIEW_PAGE);
}

#[test]
fn queued_moves_settle_between_them_as_a_draw_would() {
    // → onto a start the last page shares lands on the end; ↑ pressed after
    // it in the same frame is one row up from there, the window settled
    // between the two as a draw between them would have settled it.
    let rows = [2, 10, 25];
    let mut app = App::new();
    app.on_key(ctrl('d'));
    app.debug_follow = false;
    app.debug_scroll = 10;
    app.on_key(key(KeyCode::Right));
    app.on_key(key(KeyCode::Up));
    app.resolve_debug_moves(&rows, 20);
    app.settle_debug_scroll(20);
    assert_eq!(app.debug_scroll, 19);
    assert!(!app.debug_follow, "↑ unpinned the tail again");
}

#[test]
fn a_tail_following_page_steps_from_its_current_end() {
    // A page that grew since its last draw is still read from its bottom
    // while it follows, so ← measures from the new end, not the stale one.
    let mut app = App::new();
    app.on_key(ctrl('d'));
    app.settle_debug_scroll(10);
    app.on_key(key(KeyCode::Left));
    app.resolve_debug_moves(&[0, 12, 18], 20);
    assert_eq!(app.debug_scroll, 18);
}

#[test]
fn a_step_past_either_end_stops_at_the_page_edge() {
    let rows = [2, 10, 25];
    let mut app = App::new();
    app.on_key(ctrl('d'));
    app.debug_follow = false;
    app.debug_scroll = 1;
    app.on_key(key(KeyCode::Left));
    app.resolve_debug_moves(&rows, 20);
    assert_eq!(app.debug_scroll, 0, "nothing above: the top");
    // The last entries share the last page, so a header the window cannot
    // put at its top lands on the end — and the end re-engages tail-follow.
    app.debug_scroll = 10;
    app.on_key(key(KeyCode::Right));
    app.resolve_debug_moves(&rows, 20);
    app.settle_debug_scroll(20);
    assert_eq!(app.debug_scroll, 20);
    assert!(app.debug_follow, "the end re-engages tail-follow");
    app.debug_follow = false;
    app.debug_scroll = 25;
    app.on_key(key(KeyCode::Right));
    app.resolve_debug_moves(&rows, 30);
    app.settle_debug_scroll(30);
    assert_eq!(app.debug_scroll, 30, "nothing below: the end");
}

#[test]
fn nothing_pending_resolves_to_nothing() {
    let mut app = App::new();
    app.on_key(ctrl('d'));
    app.debug_follow = false;
    app.debug_scroll = 7;
    app.resolve_debug_moves(&[0, 3], 20);
    assert_eq!(app.debug_scroll, 7);
    assert!(!app.debug_follow);
}

#[test]
fn steps_move_whichever_page_is_showing() {
    let mut app = App::new();
    app.on_key(ctrl('d'));
    app.on_key(key(KeyCode::Tab));
    app.classifier_follow = false;
    app.classifier_scroll = 5;
    app.on_key(key(KeyCode::Left));
    app.resolve_debug_moves(&[0, 3], 9);
    assert_eq!(app.classifier_scroll, 3);
    assert_eq!(app.debug_scroll, 0, "the LLM page was left alone");
}

#[test]
fn a_pending_step_never_carries_over_to_another_page_or_open() {
    let mut app = App::new();
    app.on_key(ctrl('d'));
    app.on_key(key(KeyCode::Right));
    app.on_key(key(KeyCode::Tab));
    assert!(app.debug_moves.is_empty(), "Tab drops it");
    app.on_key(key(KeyCode::Left));
    app.on_key(ctrl('d')); // close
    app.on_key(ctrl('d')); // reopen
    assert!(app.debug_moves.is_empty(), "a close drops it");
}

#[test]
fn ctrl_o_opens_the_tool_view_even_while_streaming() {
    let mut app = App::new();
    app.begin_stream();
    app.on_key(ctrl('o'));
    assert_eq!(app.view, View::ToolOutput, "the overlay opens mid-stream");
    assert!(
        app.is_streaming(),
        "and the stream keeps running underneath"
    );
}

#[test]
fn esc_in_the_tool_view_returns_to_the_conversation_not_quit() {
    let mut app = App::new();
    app.on_key(ctrl('o'));
    assert_eq!(app.view, View::ToolOutput);
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::ToggleToolView);
    assert_eq!(app.view, View::Conversation, "esc closes the overlay");
}

#[test]
fn scroll_keys_move_the_tool_view_offset() {
    let mut app = App::new();
    app.on_key(ctrl('o'));
    app.tool_scroll = 5;
    app.on_key(key(KeyCode::Up));
    assert_eq!(app.tool_scroll, 4, "up scrolls toward the top");
    app.on_key(key(KeyCode::Down));
    assert_eq!(app.tool_scroll, 5, "down scrolls toward the bottom");
    app.on_key(key(KeyCode::PageDown));
    assert_eq!(app.tool_scroll, 5 + TOOL_VIEW_PAGE);
    app.on_key(key(KeyCode::Up)); // saturating, never underflows below 0
    app.on_key(key(KeyCode::PageUp));
    assert_eq!(app.tool_scroll, 5 + TOOL_VIEW_PAGE - 1 - TOOL_VIEW_PAGE);
}

#[test]
fn home_and_end_jump_the_tool_view_to_the_edges() {
    // codex's pager jump keys: Home to the very top (leaving tail-follow),
    // End back to the bottom (re-engaging it).
    let mut app = App::new();
    app.on_key(ctrl('o'));
    app.settle_tool_scroll(20); // pinned to the bottom
    app.on_key(key(KeyCode::Home));
    assert!(!app.tool_follow, "home stops tailing");
    app.settle_tool_scroll(20);
    assert_eq!(app.tool_scroll, 0, "home jumps to the top");

    app.on_key(key(KeyCode::End));
    app.settle_tool_scroll(20);
    assert!(app.tool_follow, "end re-engages tailing");
    assert_eq!(app.tool_scroll, 20, "end jumps to the bottom");
}

#[test]
fn q_closes_the_tool_view_like_esc() {
    // codex's pager close key: q quits the overlay, back to the chat.
    let mut app = App::new();
    app.on_key(ctrl('o'));
    assert_eq!(app.on_key(key(KeyCode::Char('q'))), Action::ToggleToolView);
    assert_eq!(app.view, View::Conversation);
}

#[test]
fn typing_is_ignored_in_the_tool_view() {
    let mut app = App::new();
    app.on_key(ctrl('o'));
    app.on_key(key(KeyCode::Char('x')));
    assert_eq!(app.input.text(), "", "the read-only viewer swallows typing");
}

#[test]
fn opening_the_tool_view_follows_the_bottom() {
    let mut app = App::new();
    app.on_key(ctrl('o'));
    assert!(app.tool_follow, "the view opens pinned to the bottom");
    // Settling against any screen pins the offset to the last line.
    app.settle_tool_scroll(12);
    assert_eq!(app.tool_scroll, 12, "opens on the latest content");
}

#[test]
fn re_opening_the_tool_view_follows_the_bottom_again() {
    let mut app = App::new();
    app.on_key(ctrl('o'));
    app.tool_scroll = 7;
    app.tool_follow = false; // pretend the user scrolled up
    app.on_key(ctrl('o')); // leave
    app.on_key(ctrl('o')); // re-enter
    assert!(app.tool_follow, "re-opening tails the bottom again");
    assert_eq!(app.tool_scroll, 0);
}

#[test]
fn scrolling_up_leaves_the_bottom_then_reaching_it_re_engages() {
    let mut app = App::new();
    app.on_key(ctrl('o')); // follow
    app.settle_tool_scroll(20); // pinned to the bottom (20)
    assert_eq!(app.tool_scroll, 20);

    app.on_key(key(KeyCode::Up)); // read back
    assert!(!app.tool_follow, "scrolling up stops tailing");
    app.settle_tool_scroll(20);
    assert_eq!(app.tool_scroll, 19, "moved one off the bottom, stays put");

    app.on_key(key(KeyCode::Down)); // back down to the bottom
    app.settle_tool_scroll(20);
    assert!(app.tool_follow, "reaching the bottom re-engages tailing");
    assert_eq!(app.tool_scroll, 20);
}

#[test]
fn settle_tool_scroll_caps_a_stale_offset() {
    let mut app = App::new();
    // Not following, but the stored offset is past the end → snaps to the
    // bottom (and resumes tailing, since it was at/past the last line).
    app.tool_scroll = 100;
    app.settle_tool_scroll(12);
    assert_eq!(app.tool_scroll, 12);
}

#[test]
fn ctrl_o_during_a_search_cancels_it_and_opens_the_overlay() {
    let mut app = searchable_app(&["git status"]);
    app.input = TextArea::from_text("a draft");
    app.on_key(ctrl('r'));
    type_query(&mut app, "git");
    assert_eq!(app.on_key(ctrl('o')), Action::ToggleToolView);
    assert_eq!(app.view, View::ToolOutput);
    assert!(
        app.history_search.is_none(),
        "no search leaks into the overlay"
    );
    assert_eq!(app.input.text(), "a draft");
}

#[test]
fn ctrl_o_cancels_the_preview_too() {
    let mut app = App::new();
    exchange(&mut app, "first", "a");
    app.on_key(key(KeyCode::Esc));
    app.on_key(key(KeyCode::Esc));
    assert_eq!(app.on_key(ctrl('o')), Action::ToggleToolView);
    assert_eq!(app.view, View::Conversation);
    assert_eq!(app.history.len(), 3);
    assert_eq!(app.backtrack, Backtrack::default());
}

#[test]
fn scroll_keys_keep_scrolling_while_previewing() {
    let mut app = App::new();
    exchange(&mut app, "one", "a");
    exchange(&mut app, "two", "b");
    app.on_key(key(KeyCode::Esc));
    app.on_key(key(KeyCode::Esc));
    app.tool_scroll = 5;
    app.on_key(key(KeyCode::Up));
    assert_eq!(app.tool_scroll, 4, "↑ still scrolls the transcript");
    assert_eq!(app.backtrack.selected, Some(1), "the highlight stays put");
}

#[test]
fn the_preview_requests_a_scroll_to_the_highlight_once_per_step() {
    let mut app = App::new();
    exchange(&mut app, "one", "a");
    exchange(&mut app, "two", "b");
    app.on_key(key(KeyCode::Esc));
    app.on_key(key(KeyCode::Esc));
    assert!(app.take_backtrack_scroll(), "opening requests a scroll");
    assert!(!app.take_backtrack_scroll(), "…consumed by the draw");
    app.on_key(key(KeyCode::Esc)); // step older
    assert!(app.take_backtrack_scroll(), "stepping requests another");
}

#[test]
fn ctrl_o_is_inert_while_the_picker_is_up() {
    // Both overlays share the alternate screen — the transcript view must
    // not open on top of the picker.
    let mut app = picker_app(&[("a", "hello")]);
    assert_eq!(app.on_key(ctrl('o')), Action::None);
    assert_eq!(app.view, View::ResumePicker);
}

// ===== the Ctrl+D view's classifier page (docs/tools/permissions.md) =====

#[test]
fn tab_flips_the_context_view_between_its_two_pages() {
    // One key, two windows onto "what is this turn actually sending": the
    // model's own context, and the classifier's task context.
    let mut app = App::new();
    app.on_key(ctrl('d'));
    assert_eq!(
        app.debug_page,
        DebugPage::Context,
        "opens on the LLM window"
    );
    assert_eq!(app.on_key(key(KeyCode::Tab)), Action::None);
    assert_eq!(app.debug_page, DebugPage::Classifier);
    assert_eq!(app.on_key(key(KeyCode::Tab)), Action::None);
    assert_eq!(app.debug_page, DebugPage::Context, "and back");
    // Shift+Tab flips too — with two pages there is no other direction.
    assert_eq!(app.on_key(key(KeyCode::BackTab)), Action::None);
    assert_eq!(app.debug_page, DebugPage::Classifier);
}

#[test]
fn the_page_persists_across_opens_and_both_reopen_at_the_bottom() {
    // Ctrl+D comes back to whichever page you were last reading — the title
    // says which — and each page opens pinned to the bottom.
    let mut app = App::new();
    app.on_key(ctrl('d'));
    app.on_key(key(KeyCode::Tab));
    app.classifier_scroll = 7;
    app.classifier_follow = false;
    app.on_key(ctrl('d')); // close
    app.on_key(ctrl('d')); // reopen
    assert_eq!(app.debug_page, DebugPage::Classifier, "the page persisted");
    assert!(app.classifier_follow, "…and it reopened tail-following");
    assert_eq!(app.classifier_scroll, 0);
}

#[test]
fn each_page_keeps_its_own_scroll_offset() {
    // Flipping to compare the two and back lands where you left off.
    let mut app = App::new();
    app.on_key(ctrl('d'));
    app.on_key(key(KeyCode::Down));
    app.on_key(key(KeyCode::Down));
    assert_eq!(app.debug_scroll, 2);
    app.on_key(key(KeyCode::Tab));
    assert_eq!(app.classifier_scroll, 0, "the other page has its own place");
    app.on_key(key(KeyCode::Down));
    assert_eq!(app.classifier_scroll, 1);
    app.on_key(key(KeyCode::Tab));
    assert_eq!(app.debug_scroll, 2, "…and the first page kept its own");
}

#[test]
fn scroll_keys_move_whichever_page_is_showing() {
    let mut app = App::new();
    app.on_key(ctrl('d'));
    app.on_key(key(KeyCode::Tab));
    assert!(app.classifier_follow, "opens pinned to the bottom");
    app.on_key(key(KeyCode::Up));
    assert!(!app.classifier_follow, "scrolling up drops tail-follow");
    app.on_key(key(KeyCode::Down));
    assert_eq!(app.classifier_scroll, 1);
    app.on_key(key(KeyCode::PageDown));
    assert_eq!(app.classifier_scroll, 1 + TOOL_VIEW_PAGE);
    app.on_key(key(KeyCode::Home));
    assert_eq!(app.classifier_scroll, 0);
    app.on_key(key(KeyCode::End));
    app.settle_classifier_scroll(4);
    assert_eq!(app.classifier_scroll, 4, "End pins to the bottom");
    assert!(app.classifier_follow, "and re-engages tail-follow");
    assert_eq!(
        app.debug_scroll, 0,
        "the LLM page was left alone throughout"
    );
}

#[test]
fn q_and_esc_close_the_view_from_the_classifier_page_too() {
    for code in [KeyCode::Char('q'), KeyCode::Esc] {
        let mut app = App::new();
        app.on_key(ctrl('d'));
        app.on_key(key(KeyCode::Tab));
        assert_eq!(app.on_key(key(code)), Action::ToggleContextDebug);
        assert_eq!(app.view, View::Conversation, "{code:?} closes");
    }
}

#[test]
fn the_boundary_injects_the_rendered_classifier_context() {
    // The block is built on the backend thread, so the App only ever holds
    // what the boundary pushed in — the system-prompt/clock pattern.
    let mut app = App::new();
    assert_eq!(app.classifier_context(), None);
    app.set_classifier_context(Some("## Task context".to_string()));
    assert_eq!(app.classifier_context(), Some("## Task context"));
}

#[test]
fn the_boundary_injects_the_classifier_system_prompt() {
    // The rubric every verdict is judged by is the backend's (the dummy has
    // none), so it reaches the App the way the main system prompt does —
    // pushed in at the boundary, read by the page.
    let mut app = App::new();
    assert_eq!(app.classifier_system_prompt(), None);
    app.set_classifier_system_prompt(Some("You are the reviewer.".to_string()));
    assert_eq!(
        app.classifier_system_prompt(),
        Some("You are the reviewer.")
    );
    // Switching back to a backend without a classifier clears the old rubric.
    app.set_classifier_system_prompt(None);
    assert_eq!(app.classifier_system_prompt(), None);
}

// --- The animation-frame chain under an alternate-screen overlay
// (docs/architecture/overlay-repaint.md) ---

#[test]
fn the_three_full_screen_views_are_overlays_and_the_conversation_is_not() {
    // The predicate the draw tick's re-arm and the repaint doc both read: an
    // overlay is a view painted on the ALTERNATE screen, where none of the
    // inline live region's animations is visible.
    assert!(View::ToolOutput.is_overlay());
    assert!(View::ContextDebug.is_overlay());
    assert!(View::ResumePicker.is_overlay());
    assert!(!View::Conversation.is_overlay());
}

#[test]
fn an_active_turn_animates_the_conversation_view() {
    // The chain exists for the inline strip — the spinner's sweep, the elapsed
    // counter, the pulsing tool bullet — so a streaming turn keeps asking for
    // frames with no events to drive them.
    let mut app = App::new();
    app.begin_stream();
    assert!(app.turn_active());
    assert!(app.wants_animation_frames());
}

#[test]
fn an_open_overlay_stops_the_animation_frames_mid_turn() {
    // Nothing the chain animates is on screen under the alternate screen, and
    // the overlay's own content changes only when an event lands — and every
    // event source schedules its own frame. Re-arming here repainted a page
    // that had not changed ~31 times a second, which is what dropped the
    // terminal's text selection and made Ctrl+O / Ctrl+D uncopyable mid-turn.
    let mut app = App::new();
    app.begin_stream();
    for view in [View::ToolOutput, View::ContextDebug, View::ResumePicker] {
        app.view = view;
        assert!(
            !app.wants_animation_frames(),
            "{view:?} must not re-arm the clock chain"
        );
    }
    app.view = View::Conversation;
    assert!(
        app.wants_animation_frames(),
        "the return re-seeds the chain"
    );
}

#[test]
fn an_idle_conversation_asks_for_no_animation_frames() {
    // The chain stops by itself on the first draw after the turn ends.
    let app = App::new();
    assert!(!app.turn_active());
    assert!(!app.wants_animation_frames());
}

// --- What an idle screen costs (docs/performance/idle.md) ---

/// A permission request from the main turn — no agent anywhere.
fn write_permission() -> crate::permission::PermissionRequest {
    crate::permission::PermissionRequest {
        id: "p1".to_string(),
        kind: crate::permission::PermissionKind::Write,
        target: "hello.py".to_string(),
        body: String::new(),
        detail: None,
        agent: None,
        agent_id: None,
        check_failure: None,
    }
}

#[test]
fn an_open_permission_prompt_stops_the_animation_frames_mid_turn() {
    // The prompt replaces the whole live region — the status line's shimmer
    // and its clock included — and the turn is parked on the user's answer,
    // so a re-arm repainted an unchanged prompt ~31 times a second for as
    // long as the user was away: 6.5% of a core, measured on Linux.
    let mut app = App::new();
    app.begin_stream();
    app.open_permission(write_permission());
    assert!(app.turn_active(), "the turn is still the prompt's");
    assert!(
        !app.wants_animation_frames(),
        "nothing on a waiting prompt moves at 30 fps"
    );
}

#[test]
fn an_open_question_stops_the_animation_frames_mid_turn() {
    // The `AskUserQuestion` modal is the same page: the whole live region,
    // over a turn parked on the user. Its one clock — the idle countdown —
    // books its own frame a second (`Session::tick_ask_clock`).
    let mut app = App::new();
    app.begin_stream();
    app.open_ask(crate::ask::AskRequest {
        id: "q1".to_string(),
        questions: vec![crate::ask::AskQuestion {
            question: "Which one?".to_string(),
            header: "Pick".to_string(),
            options: vec![
                crate::ask::AskOption {
                    label: "This".to_string(),
                    description: String::new(),
                    preview: None,
                },
                crate::ask::AskOption {
                    label: "That".to_string(),
                    description: String::new(),
                    preview: None,
                },
            ],
            multi_select: false,
        }],
    });
    assert!(app.turn_active());
    assert!(!app.wants_animation_frames());
}

#[test]
fn a_settled_agent_lingering_on_the_roster_asks_for_no_animation_frames() {
    // A running agent's row ticks — its elapsed, its blinking bullet — so it
    // keeps the chain going with no turn active. A settled one is a still
    // row for the half minute it lingers: its clock stopped with it, and the
    // sweep that drops it books one frame for its own deadline. Re-arming
    // for it painted thirty frames a second that changed nothing.
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(true, &agent_specs(true));
    let launched = |id: &str| AgentCallDone {
        id: id.into(),
        output: format!("launched {id}"),
        ok: true,
    };
    app.finish_agent_group(true, &[launched("a1"), launched("a2")]);
    app.finish_stream();
    app.end_turn(1);
    assert!(!app.turn_active());
    assert!(
        app.wants_animation_frames(),
        "running background agents still tick"
    );
    for id in ["a1", "a2"] {
        app.apply_agent_event(id, &StreamEvent::Chunk("done".into()));
        app.apply_agent_event(id, &StreamEvent::StreamDone);
    }
    assert!(
        app.agents().iter().all(|run| run.status.is_final()),
        "both settled"
    );
    assert!(!app.agents().is_empty(), "and both still listed");
    assert!(!app.wants_animation_frames());
}

#[test]
fn the_background_band_asks_for_no_animation_chain() {
    // The ↓ manager's only clock is a shell's Runtime on its details page,
    // and that reads in whole seconds: it books a frame for its next change
    // ([`App::background_tick_in`]) instead of thirty a second.
    let mut app = App::new();
    app.bg_started("bash_1", "sleep 1000", None, true, None);
    app.open_background_view();
    assert!(app.background_view.is_some());
    assert!(!app.wants_animation_frames());
}

// --- ←/→ in the Ctrl+O transcript (docs/rendering/transcript-navigation.md) ---

#[test]
fn left_and_right_queue_a_step_between_transcript_entries() {
    // Ctrl+D's step, in the transcript pager: the key records only the
    // direction, since where the neighbouring entry starts is a fact about
    // the transcript as built — its width, its wrapping — so the draw
    // resolves it.
    let mut app = App::new();
    app.on_key(ctrl('o'));
    assert_eq!(app.on_key(key(KeyCode::Left)), Action::None);
    assert_eq!(app.tool_moves, [PagerMove::Step(EntryJump::Previous)]);
    assert_eq!(app.on_key(key(KeyCode::Right)), Action::None);
    assert_eq!(
        app.tool_moves,
        [
            PagerMove::Step(EntryJump::Previous),
            PagerMove::Step(EntryJump::Next)
        ],
        "every press waits its turn — the newest no longer wins"
    );
}

#[test]
fn a_backtrack_preview_keeps_left_and_right_for_its_own_steps() {
    // While a preview highlights a user message, ← and → step the highlight
    // (docs/input/backtrack.md); they queue no transcript step there.
    let mut app = App::new();
    exchange(&mut app, "first", "a");
    exchange(&mut app, "second", "b");
    app.on_key(ctrl('o'));
    app.on_key(key(KeyCode::Esc)); // idle with a target: begins the preview
    assert_eq!(app.backtrack.selected, Some(1));
    app.on_key(key(KeyCode::Left));
    assert_eq!(app.backtrack.selected, Some(0), "← steps the highlight");
    app.on_key(key(KeyCode::Right));
    assert_eq!(app.backtrack.selected, Some(1), "→ steps it back");
    assert!(app.tool_moves.is_empty(), "no transcript step was queued");
}

#[test]
fn a_transcript_step_lands_on_the_neighbouring_entrys_first_row() {
    // The resolve rule is Ctrl+D's: ← goes to the entry start above the
    // window's top row — the entry being read, else the one before it — and
    // → to the next start below it; a step unpins the tail.
    let rows = [0, 6, 14, 30];
    let mut app = App::new();
    app.on_key(ctrl('o'));
    app.settle_tool_scroll(40); // tail-following: the top row is 40
    app.on_key(key(KeyCode::Left));
    app.resolve_tool_moves(&rows, 40);
    assert_eq!(app.tool_scroll, 30, "the last entry's first row");
    assert!(!app.tool_follow, "a step unpins the tail");
    assert!(app.tool_moves.is_empty(), "the step is spent");
    app.on_key(key(KeyCode::Left));
    app.resolve_tool_moves(&rows, 40);
    assert_eq!(app.tool_scroll, 14);
    // In the middle of an entry, ← goes back to its own first row first.
    app.tool_scroll = 9;
    app.on_key(key(KeyCode::Left));
    app.resolve_tool_moves(&rows, 40);
    assert_eq!(app.tool_scroll, 6);
    app.on_key(key(KeyCode::Right));
    app.resolve_tool_moves(&rows, 40);
    assert_eq!(app.tool_scroll, 14);
}

#[test]
fn every_transcript_press_before_a_draw_takes_its_own_step() {
    // Phase 157 on a busy CI runner: three → sent one after another reached
    // the pager between two draws, and the newest press won — one step where
    // three were pressed, so the walk stopped an entry short.
    let rows = [0, 6, 14, 30];
    let mut app = App::new();
    app.on_key(ctrl('o'));
    app.on_key(key(KeyCode::Home));
    for _ in 0..3 {
        app.on_key(key(KeyCode::Right));
    }
    app.resolve_tool_moves(&rows, 40);
    assert_eq!(app.tool_scroll, 30, "three presses, three entries on");
    app.tool_scroll = 14;
    app.on_key(key(KeyCode::Left));
    app.on_key(key(KeyCode::Right));
    app.resolve_tool_moves(&rows, 40);
    assert_eq!(app.tool_scroll, 14, "back, then on again");
}

#[test]
fn a_transcript_scroll_pressed_behind_a_pending_step_lands_after_it() {
    // → then PageDown PageDown before a draw: two pages into the entry the
    // step opened — the very keys Phase 157 pages into a call's output with.
    let rows = [0, 6, 14, 30];
    let mut app = App::new();
    app.on_key(ctrl('o'));
    app.on_key(key(KeyCode::Home));
    app.on_key(key(KeyCode::Right));
    app.on_key(key(KeyCode::PageDown));
    app.on_key(key(KeyCode::PageDown));
    app.resolve_tool_moves(&rows, 40);
    assert_eq!(app.tool_scroll, 6 + 2 * TOOL_VIEW_PAGE);
    assert!(!app.tool_follow);
}

#[test]
fn a_transcript_step_past_either_end_stops_at_the_page_edge() {
    let rows = [2, 10, 25];
    let mut app = App::new();
    app.on_key(ctrl('o'));
    app.tool_follow = false;
    app.tool_scroll = 1;
    app.on_key(key(KeyCode::Left));
    app.resolve_tool_moves(&rows, 20);
    assert_eq!(app.tool_scroll, 0, "nothing above: the top");
    // A start the window cannot put at its top lands on the end, and the
    // end re-engages tail-follow as End does.
    app.tool_scroll = 10;
    app.on_key(key(KeyCode::Right));
    app.resolve_tool_moves(&rows, 20);
    app.settle_tool_scroll(20);
    assert_eq!(app.tool_scroll, 20);
    assert!(app.tool_follow, "the end re-engages tail-follow");
}

#[test]
fn nothing_pending_resolves_no_transcript_step() {
    let mut app = App::new();
    app.on_key(ctrl('o'));
    app.tool_follow = false;
    app.tool_scroll = 7;
    app.resolve_tool_moves(&[0, 3], 20);
    assert_eq!(app.tool_scroll, 7);
    assert!(!app.tool_follow);
}

#[test]
fn a_pending_transcript_step_never_outlives_the_view() {
    let mut app = App::new();
    app.on_key(ctrl('o'));
    app.on_key(key(KeyCode::Right));
    app.on_key(ctrl('o')); // close
    assert!(app.tool_moves.is_empty(), "a close drops it");
    app.on_key(ctrl('o')); // reopen
    assert!(app.tool_moves.is_empty(), "and the reopen starts clean");
}

#[test]
fn a_preview_begun_over_a_pending_transcript_step_drops_it() {
    // → and Esc can land in one frame (a laggy link batches keys). The draw
    // scrolls the preview's highlight into view and then resolved the step,
    // which moved the page past the highlight — so the preview starts by
    // dropping it, as a close does. (Ported from the parallel implementation
    // on feat/transcript-pinned-headers.)
    let mut app = App::new();
    exchange(&mut app, "one", "a");
    app.on_key(ctrl('o'));
    app.on_key(key(KeyCode::Right)); // queued, not yet drawn
    app.on_key(key(KeyCode::PageDown)); // queued behind it
    app.on_key(key(KeyCode::Esc)); // idle with a target: begins the preview
    assert_eq!(app.backtrack.selected, Some(0));
    assert!(
        app.tool_moves.is_empty(),
        "the preview drops it, and the scroll queued behind it"
    );
}
