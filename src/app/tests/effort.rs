//! The `/effort` page's state and keys (`docs/slash-commands/effort.md`).

use super::*;
use crate::llm::reasoning::LevelDescriptions;

const LOW: ThinkingMode = ThinkingMode::Effort(ReasoningEffort::Low);
const MEDIUM: ThinkingMode = ThinkingMode::Effort(ReasoningEffort::Medium);
const HIGH: ThinkingMode = ThinkingMode::Effort(ReasoningEffort::High);

/// An app on a model with the common ladder — off, low, medium, high —
/// running at `mode`, the page not yet open.
fn thinking_app(mode: ThinkingMode) -> App {
    let mut app = App::new();
    app.set_session_info("gpt-5.5", "~/repo");
    app.set_thinking(Some((trio_support(), mode)));
    app
}

/// [`thinking_app`] with the page open.
fn effort_app(mode: ThinkingMode) -> App {
    let mut app = thinking_app(mode);
    assert!(app.open_effort_picker(), "a thinking model opens the page");
    app
}

/// The modes the page's stops stand for, left to right.
fn modes(app: &App) -> Vec<ThinkingMode> {
    app.effort_stops().iter().map(|stop| stop.mode).collect()
}

/// The mode the knob is on.
fn knob(app: &App) -> ThinkingMode {
    app.highlighted_effort().expect("the page is open")
}

// ===== the /effort command =====

#[test]
fn the_palette_lists_effort_right_after_model() {
    // The model's own qualifiers sit behind `/model`: its speed tiers are
    // spliced in straight after it (docs/llm/fast-mode.md), then its effort.
    let names: Vec<&str> = COMMANDS.iter().map(|c| c.name.as_ref()).collect();
    let model = names.iter().position(|n| *n == "model").expect("/model");
    assert_eq!(names.get(model + 1), Some(&"effort"), "{names:?}");
    let cmd = &COMMANDS[model + 1];
    assert_eq!(cmd.effect, CommandEffect::Effort);
    assert_eq!(cmd.description, "Choose the thinking effort");
}

#[test]
fn slash_effort_opens_the_page_on_the_sessions_mode() {
    let mut app = thinking_app(HIGH);
    type_chars(&mut app, "/effort");
    assert!(app.command_menu.is_some());
    let action = app.on_key(key(KeyCode::Enter));
    assert_eq!(action, Action::OpenEffortPicker);
    assert!(app.effort_picker.is_some(), "the pure open happened");
    assert!(app.input.is_empty(), "the /effort token was consumed");
    assert!(app.command_menu.is_none(), "the palette closed");
    assert_eq!(knob(&app), HIGH, "the knob starts where the session is");
}

#[test]
fn slash_effort_on_a_model_with_no_thinking_explains_instead() {
    // Ctrl+T's rule (docs/llm/reasoning.md): never silently dead. There is no
    // ladder to show, so the command answers with the same toast and opens
    // nothing.
    let mut app = App::new();
    app.set_session_info("dummy_model_name", "~/repo");
    type_chars(&mut app, "/effort");
    let action = app.on_key(key(KeyCode::Enter));
    assert_eq!(
        action,
        Action::Toast("dummy_model_name does not support thinking".into())
    );
    assert!(app.effort_picker.is_none());
    assert!(!app.open_effort_picker(), "nor does a direct open");
    assert!(app.effort_stops().is_empty());
    assert_eq!(app.highlighted_effort(), None);
}

#[test]
fn the_page_opens_mid_turn() {
    // It replaces only the composer; a confirmed level rides the next
    // request, Ctrl+T's rule.
    let mut app = thinking_app(MEDIUM);
    submit(&mut app, "hi");
    app.begin_stream();
    type_chars(&mut app, "/effort");
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::OpenEffortPicker);
    assert!(app.effort_picker.is_some());
    assert!(app.is_streaming(), "the turn runs on");
}

#[test]
fn opening_abandons_the_bands_that_share_the_composer() {
    let mut app = thinking_app(MEDIUM);
    app.on_key(key(KeyCode::Char('?')));
    assert!(app.shortcuts_open);
    assert!(app.open_effort_picker());
    assert!(!app.shortcuts_open, "every picker's open rule");
}

// ===== the stops =====

#[test]
fn the_stops_are_the_models_modes_with_the_knob_the_current_and_the_default_marked() {
    let app = effort_app(HIGH);
    assert_eq!(modes(&app), [ThinkingMode::Off, LOW, MEDIUM, HIGH]);
    let stops = app.effort_stops();
    let flags = |mode| {
        let stop = stops.iter().find(|s| s.mode == mode).expect("a stop");
        (stop.selected, stop.active, stop.default)
    };
    assert_eq!(flags(HIGH), (true, true, false), "the knob, on the current");
    assert_eq!(flags(MEDIUM), (false, false, true), "the ladder's default");
    assert_eq!(flags(LOW), (false, false, false));
    assert_eq!(flags(ThinkingMode::Off), (false, false, false));
    assert_eq!(
        stops.iter().filter(|s| s.selected).count(),
        1,
        "exactly one knob"
    );
}

#[test]
fn the_default_stop_is_the_providers_own_default() {
    // The record's default, where it names one (docs/slash-commands/effort.md *The
    // default*) — not `medium` because it is in the middle.
    let mut app = App::new();
    app.set_thinking(Some((
        ReasoningSupport {
            default_effort: Some(ThinkingMode::Effort(ReasoningEffort::High)),
            ..trio_support()
        },
        LOW,
    )));
    assert!(app.open_effort_picker());
    let default: Vec<ThinkingMode> = app
        .effort_stops()
        .iter()
        .filter(|s| s.default)
        .map(|s| s.mode)
        .collect();
    assert_eq!(default, [HIGH]);
}

#[test]
fn an_on_off_reasoner_is_a_two_stop_slider() {
    // A model that thinks but takes no level (Venice's shape): off, on.
    let mut app = App::new();
    app.set_thinking(Some((
        ReasoningSupport {
            efforts: Vec::new(),
            can_disable: true,
            default_effort: None,
            descriptions: None,
            can_persist: None,
            persistent_instructions: None,
            ultra_effort: None,
        },
        ThinkingMode::On,
    )));
    assert!(app.open_effort_picker());
    assert_eq!(modes(&app), [ThinkingMode::Off, ThinkingMode::On]);
    app.on_key(key(KeyCode::Left));
    assert_eq!(knob(&app), ThinkingMode::Off);
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::SetThinking(ThinkingMode::Off)
    );
}

// ===== the keys =====

#[test]
fn left_and_right_move_the_knob_and_stop_at_the_ends() {
    // A slider does not wrap: past either end is still that end.
    let mut app = effort_app(MEDIUM);
    assert_eq!(app.on_key(key(KeyCode::Right)), Action::None);
    assert_eq!(knob(&app), HIGH);
    app.on_key(key(KeyCode::Right));
    assert_eq!(knob(&app), HIGH, "clamped at the top");
    for _ in 0..3 {
        app.on_key(key(KeyCode::Left));
    }
    assert_eq!(knob(&app), ThinkingMode::Off);
    app.on_key(key(KeyCode::Left));
    assert_eq!(knob(&app), ThinkingMode::Off, "clamped at the bottom");
    // Nothing is applied while the knob moves: the page is a preview.
    assert_eq!(app.thinking.as_ref().map(|t| t.mode), Some(MEDIUM));
}

#[test]
fn up_and_down_adjust_like_right_and_left() {
    // The slider convention: up and right raise it, down and left lower it.
    let mut app = effort_app(MEDIUM);
    app.on_key(key(KeyCode::Up));
    assert_eq!(knob(&app), HIGH);
    app.on_key(key(KeyCode::Down));
    app.on_key(key(KeyCode::Down));
    assert_eq!(knob(&app), LOW);
}

#[test]
fn home_end_and_a_digit_jump_to_a_stop() {
    let mut app = effort_app(MEDIUM);
    app.on_key(key(KeyCode::End));
    assert_eq!(knob(&app), HIGH);
    app.on_key(key(KeyCode::Home));
    assert_eq!(knob(&app), ThinkingMode::Off);
    // Stops are numbered from the left: 1 is the lowest.
    app.on_key(key(KeyCode::Char('3')));
    assert_eq!(knob(&app), MEDIUM);
    app.on_key(key(KeyCode::Char('1')));
    assert_eq!(knob(&app), ThinkingMode::Off);
    // A digit past the last stop names nothing.
    app.on_key(key(KeyCode::Char('9')));
    assert_eq!(knob(&app), ThinkingMode::Off);
    app.on_key(key(KeyCode::Char('0')));
    assert_eq!(knob(&app), ThinkingMode::Off);
}

#[test]
fn d_takes_the_knob_back_to_the_models_default() {
    // The stop tagged `default` — the provider's own where its record names
    // one (docs/slash-commands/effort.md *The default*) — one key away from wherever the
    // knob was moved to. It moves the knob; nothing changes until Enter.
    let mut app = App::new();
    app.set_thinking(Some((
        ReasoningSupport {
            default_effort: Some(HIGH),
            ..trio_support()
        },
        LOW,
    )));
    assert!(app.open_effort_picker());
    app.on_key(key(KeyCode::Home));
    assert_eq!(app.on_key(key(KeyCode::Char('d'))), Action::None);
    assert_eq!(knob(&app), HIGH);
    assert_eq!(app.thinking.as_ref().map(|t| t.mode), Some(LOW));
    // With no word from the provider, the ladder's own default: medium.
    let mut app = effort_app(HIGH);
    app.on_key(key(KeyCode::Char('d')));
    assert_eq!(knob(&app), MEDIUM);
    // …and with a modifier it is not the key.
    app.on_key(key(KeyCode::End));
    app.on_key(alt(KeyCode::Char('d')));
    assert_eq!(knob(&app), HIGH);
}

#[test]
fn enter_confirms_the_level_and_closes() {
    let mut app = effort_app(MEDIUM);
    app.on_key(key(KeyCode::Right));
    let action = app.on_key(key(KeyCode::Enter));
    // The loop rebinds the next request, persists and toasts — Ctrl+T's
    // own arm, so the two can never disagree about what a mode change does.
    assert_eq!(action, Action::SetThinking(HIGH));
    assert!(app.effort_picker.is_none(), "the page closed");
    assert_eq!(app.thinking.as_ref().map(|t| t.mode), Some(HIGH));
}

#[test]
fn space_confirms_too() {
    // The picker family's grammar: Enter and Space both choose.
    let mut app = effort_app(MEDIUM);
    app.on_key(key(KeyCode::Left));
    assert_eq!(
        app.on_key(key(KeyCode::Char(' '))),
        Action::SetThinking(LOW)
    );
    assert!(app.effort_picker.is_none());
}

#[test]
fn confirming_the_current_level_just_closes() {
    // Nothing changed, so nothing is rebound, persisted or toasted.
    let mut app = effort_app(MEDIUM);
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::CloseEffortPicker);
    assert!(app.effort_picker.is_none());
    assert_eq!(app.thinking.as_ref().map(|t| t.mode), Some(MEDIUM));
}

#[test]
fn esc_and_ctrl_c_close_without_changing_the_mode() {
    for cancel in [key(KeyCode::Esc), ctrl('c')] {
        let mut app = effort_app(MEDIUM);
        app.on_key(key(KeyCode::Right));
        assert_eq!(app.on_key(cancel), Action::CloseEffortPicker);
        assert!(app.effort_picker.is_none());
        assert_eq!(
            app.thinking.as_ref().map(|t| t.mode),
            Some(MEDIUM),
            "a moved knob is not a choice"
        );
    }
}

#[test]
fn the_page_owns_every_key() {
    let mut app = effort_app(MEDIUM);
    // Nothing typed reaches the composer underneath…
    for c in ['x', 'q', '/', '?', '!'] {
        assert_eq!(app.on_key(key(KeyCode::Char(c))), Action::None, "{c:?}");
    }
    assert!(app.input.is_empty());
    assert!(!app.shortcuts_open);
    assert!(app.command_menu.is_none());
    // …Ctrl+T is inert, as under every picker (docs/llm/reasoning.md)…
    assert_eq!(app.on_key(ctrl('t')), Action::None);
    assert_eq!(app.thinking.as_ref().map(|t| t.mode), Some(MEDIUM));
    // …and so are the overlays' keys and the mode cycle.
    assert_eq!(app.on_key(ctrl('o')), Action::None);
    assert_eq!(app.on_key(backtab()), Action::None);
    assert_eq!(app.view, View::Conversation);
    assert!(app.effort_picker.is_some(), "still open");
    assert_eq!(knob(&app), MEDIUM, "and the knob has not moved");
}

#[test]
fn the_ctrl_b_hint_stays_down_while_the_page_owns_the_keys() {
    let mut app = effort_app(MEDIUM);
    app.set_command_elapsed(Some(Duration::from_secs(30)));
    assert_eq!(app.background_hint_elapsed(), None);
    app.on_key(key(KeyCode::Esc));
    assert_eq!(app.background_hint_elapsed(), Some(Duration::from_secs(30)));
}

// ===== a ladder that changes under the open page =====

#[test]
fn a_new_ladder_keeps_the_knob_on_its_level_where_it_still_exists() {
    // The startup probe's answer can land while the page is open
    // (docs/slash-commands/effort.md): the knob holds a mode, not a position, so a ladder
    // that grows around it leaves it on the same level.
    let mut app = effort_app(MEDIUM);
    app.on_key(key(KeyCode::Right));
    assert_eq!(knob(&app), HIGH);
    let wider = ReasoningSupport {
        efforts: vec![
            ReasoningEffort::Minimal,
            ReasoningEffort::Low,
            ReasoningEffort::Medium,
            ReasoningEffort::High,
            ReasoningEffort::XHigh,
        ],
        can_disable: false,
        default_effort: None,
        descriptions: Some(LevelDescriptions::NONE),
        can_persist: None,
        persistent_instructions: None,
        ultra_effort: None,
    };
    app.set_thinking(Some((wider, MEDIUM)));
    assert_eq!(knob(&app), HIGH, "the same level, at a new position");
    assert_eq!(modes(&app).len(), 5);
}

#[test]
fn a_new_ladder_without_the_knobs_level_seats_it_on_the_sessions_mode() {
    let mut app = effort_app(MEDIUM);
    app.on_key(key(KeyCode::Home));
    assert_eq!(knob(&app), ThinkingMode::Off);
    // The fresh record says this model cannot stop thinking.
    let mandatory = ReasoningSupport {
        can_disable: false,
        ..trio_support()
    };
    app.set_thinking(Some((mandatory, MEDIUM)));
    assert_eq!(modes(&app), [LOW, MEDIUM, HIGH]);
    assert_eq!(knob(&app), MEDIUM);
    // And the keys act on what is shown.
    app.on_key(key(KeyCode::Left));
    assert_eq!(knob(&app), LOW);
}

#[test]
fn a_model_that_turns_out_not_to_think_closes_the_page() {
    // Nothing is left to choose between.
    let mut app = effort_app(MEDIUM);
    app.set_thinking(None);
    assert!(app.effort_picker.is_none());
}

// ===== the confirmation =====

#[test]
fn the_confirmation_repeats_the_providers_own_line_for_the_level() {
    // The toast Ctrl+T and the page both end in: the level, and — where the
    // model's record describes it — the provider's own words for it, the way
    // a speed tier's toast repeats the backend's cost statement
    // (docs/llm/fast-mode.md). The built-in lines stay on the page: a key
    // pressed five times in a row should not read out five sentences of ours.
    let mut app = App::new();
    assert_eq!(
        app.thinking_notice(HIGH),
        "Thinking: high",
        "no state at all"
    );
    app.set_thinking(Some((trio_support(), MEDIUM)));
    assert_eq!(app.thinking_notice(HIGH), "Thinking: high", "nothing said");
    let described = ReasoningSupport {
        descriptions: Some(LevelDescriptions::new([(
            HIGH,
            "Greater reasoning depth for complex problems".to_string(),
        )])),
        ..trio_support()
    };
    app.set_thinking(Some((described, MEDIUM)));
    assert_eq!(
        app.thinking_notice(HIGH),
        "Thinking: high — Greater reasoning depth for complex problems"
    );
    assert_eq!(
        app.thinking_notice(LOW),
        "Thinking: low",
        "a level the record left undescribed"
    );
    assert_eq!(app.thinking_notice(ThinkingMode::Off), "Thinking: off");
}
