//! Persistent mode's switch and the note a turn opens with
//! (`docs/llm/persistent-mode.md`).

use std::cell::Cell;
use std::sync::Arc;

use super::*;
use crate::context::{context_messages, conversation_messages};
use crate::llm::reasoning::{PersistentInstructions, TimeBudget};
use crate::mode_notes::{self, Mode};

const PERSISTENT_ON_LABEL: &str = Mode::Persistent.label(true);
const PERSISTENT_OFF_LABEL: &str = Mode::Persistent.label(false);

const MEDIUM: ThinkingMode = ThinkingMode::Effort(ReasoningEffort::Medium);
const HIGH: ThinkingMode = ThinkingMode::Effort(ReasoningEffort::High);

/// The common ladder on a model whose listing says `lists` about the mode.
fn support(lists: Option<bool>) -> ReasoningSupport {
    ReasoningSupport {
        can_persist: lists,
        ..trio_support()
    }
}

/// A session on a model that lists the mode, at `medium`.
fn able_app() -> App {
    let mut app = App::new();
    app.set_session_info("gpt-6.3-astra", "~/repo");
    app.set_thinking(Some((support(Some(true)), MEDIUM)));
    app
}

/// [`able_app`] with the mode on.
fn persistent_app() -> App {
    let mut app = able_app();
    app.set_persistent(true);
    assert!(app.is_persistent());
    app
}

/// Type `/persistent` and press Enter.
fn run(app: &mut App) -> Action {
    type_chars(app, "/persistent");
    app.on_key(key(KeyCode::Enter))
}

/// The palette's row for the mode, if it lists one.
fn row(app: &App) -> Option<SlashCommand> {
    app.commands()
        .into_iter()
        .find(|command| command.name == "persistent")
}

fn mode(app: &App) -> Option<ThinkingMode> {
    app.thinking.as_ref().map(|state| state.mode)
}

/// One finished exchange, opened as the boundary opens a turn: the note, then
/// the user's message.
pub(super) fn turn(app: &mut App, text: &str) {
    app.sync_mode_notes();
    exchange(app, text, "done");
}

/// The labels of the modes' notes in the history, oldest first.
pub(super) fn notes(app: &App) -> Vec<&str> {
    app.history
        .iter()
        .filter_map(|item| match item {
            HistoryItem::HookNote(note) => Some(note.label.as_str()),
            _ => None,
        })
        .collect()
}

// ===== the command =====

#[test]
fn the_palette_lists_persistent_only_while_the_model_does() {
    // Like a speed tier's row (docs/llm/fast-mode.md): what the model's
    // listing says it has, so the palette never offers a mode the next
    // request would be refused for.
    assert!(COMMANDS.iter().all(|c| c.name != "persistent"));
    for lists in [None, Some(false)] {
        let mut app = able_app();
        app.set_thinking(Some((support(lists), MEDIUM)));
        assert_eq!(row(&app), None, "{lists:?}");
        assert_eq!(app.commands().len(), COMMANDS.len());
    }
    assert_eq!(row(&App::new()), None, "a model that does not think");
    let app = able_app();
    let row = row(&app).expect("listed");
    assert_eq!(row.effect, CommandEffect::Persistent);
    assert_eq!(row.description, "Keep working on long-running tasks");
    assert_eq!(app.commands().len(), COMMANDS.len() + 1);
}

#[test]
fn the_row_says_what_it_does_now() {
    let row = row(&persistent_app()).expect("listed");
    assert_eq!(row.description, "Turn persistent mode off");
}

#[test]
fn slash_p_still_reaches_plugins_first() {
    // The mode lists right behind `/plugins`, the only other `/p`, so the
    // `/p` + Enter someone already types keeps opening that page.
    let mut app = able_app();
    let commands = app.commands();
    let names: Vec<&str> = commands.iter().map(|c| c.name.as_ref()).collect();
    let plugins = names.iter().position(|n| *n == "plugins").unwrap();
    assert_eq!(names.get(plugins + 1), Some(&"persistent"), "{names:?}");
    type_chars(&mut app, "/p");
    assert_eq!(
        app.highlighted_command().map(|c| c.effect),
        Some(CommandEffect::Plugins)
    );
}

#[test]
fn an_agents_view_does_not_offer_the_mode() {
    // It is the main conversation's, as `/goal` is.
    let mut app = able_app();
    app.agent_view = Some("a1".to_string());
    assert_eq!(row(&app), None);
}

#[test]
fn a_skill_never_takes_the_modes_name() {
    // …while the row is there, as with a speed tier's.
    let mut app = able_app();
    app.set_skills(vec![skill("persistent", "Mine")]);
    let effects = |app: &App| {
        app.commands()
            .into_iter()
            .filter(|c| c.name == "persistent")
            .map(|c| c.effect)
            .collect::<Vec<_>>()
    };
    assert_eq!(effects(&app), [CommandEffect::Persistent]);
    app.set_thinking(None);
    assert_eq!(effects(&app), [CommandEffect::Skill]);
}

#[test]
fn slash_persistent_turns_the_mode_on_and_off_again() {
    let mut app = able_app();
    assert_eq!(run(&mut app), Action::SetPersistent);
    assert!(app.is_persistent());
    assert_eq!(mode(&app), Some(MEDIUM), "the level behind it stays");
    assert_eq!(app.input.text(), "", "the command is consumed");
    assert!(app.command_menu.is_none(), "and the palette closed");
    assert_eq!(run(&mut app), Action::SetPersistent);
    assert!(!app.is_persistent());
    assert_eq!(mode(&app), Some(MEDIUM), "which is what it goes back to");
}

#[test]
fn slash_persistent_on_a_model_without_the_mode_matches_nothing() {
    let mut app = able_app();
    app.set_thinking(Some((support(Some(false)), MEDIUM)));
    type_chars(&mut app, "/persistent");
    assert!(app.command_menu.is_some(), "the palette is open");
    assert!(app.highlighted_command().is_none());
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::None);
    assert_eq!(app.input.text(), "/persistent", "the draft stays");
}

#[test]
fn the_toast_says_what_the_mode_is_for_and_when_a_switch_waits() {
    let on = "Persistent mode: on — Keep working on long-running tasks";
    let mut app = able_app();
    run(&mut app);
    assert_eq!(app.persistent_notice(false), on);
    run(&mut app);
    assert_eq!(app.persistent_notice(false), "Persistent mode: off");
    // The running turn ends as it would have, so the toast says when.
    app.begin_stream();
    assert_eq!(run(&mut app), Action::SetPersistent);
    assert!(app.turn_active(), "the turn keeps running underneath");
    assert_eq!(
        app.persistent_notice(true),
        "Persistent mode: on, from the next turn"
    );
    run(&mut app);
    assert_eq!(
        app.persistent_notice(true),
        "Persistent mode: off, from the next turn"
    );
    // One whose request has yet to go out, for the listing it waits on, goes
    // out with the switch.
    assert_eq!(app.persistent_notice(false), "Persistent mode: off");
    run(&mut app);
    assert_eq!(app.persistent_notice(false), on);
}

// ===== what leaves it =====

#[test]
fn ctrl_t_leaves_the_mode_at_the_level_behind_it() {
    let mut app = persistent_app();
    assert_eq!(app.on_key(ctrl('t')), Action::SetPersistent);
    assert!(!app.is_persistent());
    assert_eq!(mode(&app), Some(MEDIUM));
    // From there it cycles as ever.
    assert_eq!(app.on_key(ctrl('t')), Action::SetThinking(HIGH));
}

#[test]
fn a_level_chosen_on_the_effort_page_leaves_the_mode() {
    let mut app = persistent_app();
    assert!(app.open_effort_picker());
    app.on_key(key(KeyCode::Right));
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::SetThinking(HIGH),
        "another level"
    );
    assert!(!app.is_persistent());

    let mut app = persistent_app();
    assert!(app.open_effort_picker());
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::SetPersistent,
        "the one behind the mode: only the mode goes"
    );
    assert!(!app.is_persistent());
    assert_eq!(mode(&app), Some(MEDIUM));
    assert!(app.effort_picker.is_none(), "the page closed");
}

#[test]
fn the_effort_page_marks_no_level_current_while_the_mode_is_on() {
    // The next request carries none, and Enter on the one behind the mode is
    // a change.
    let mut app = persistent_app();
    assert!(app.open_effort_picker());
    assert!(app.effort_stops().iter().all(|stop| !stop.active));
    assert_eq!(app.highlighted_effort(), Some(MEDIUM), "the knob's seat");
    app.on_key(key(KeyCode::Esc));
    assert!(app.is_persistent(), "looking changes nothing");
}

// ===== what carries it =====

#[test]
fn a_model_switch_keeps_the_mode_only_where_the_new_model_lists_it() {
    let mut app = persistent_app();
    app.set_thinking(Some((support(Some(true)), HIGH)));
    assert!(
        app.is_persistent(),
        "the capability probe's answer, or a twin"
    );
    for lists in [Some(false), None] {
        let mut app = persistent_app();
        app.set_thinking(Some((support(lists), HIGH)));
        assert!(!app.is_persistent(), "{lists:?}");
        app.set_thinking(Some((support(Some(true)), HIGH)));
        assert!(!app.is_persistent(), "and it does not come back by itself");
    }
    app.set_thinking(None);
    assert!(!app.is_persistent());
}

#[test]
fn the_mode_is_never_set_on_a_model_without_it() {
    let mut app = able_app();
    app.set_thinking(Some((support(None), MEDIUM)));
    app.set_persistent(true);
    assert!(!app.is_persistent());
    let mut app = App::new();
    app.set_persistent(true);
    assert!(!app.is_persistent());
}

// ===== the tools it works with =====

#[test]
fn slash_persistent_needs_the_tools_it_works_with() {
    // With none there is nothing to keep at, and no `sleep` to wait with: what
    // `/goal` says of itself.
    let mut app = able_app();
    app.settings_mut().tools = false;
    assert_eq!(
        run(&mut app),
        Action::Toast("Persistent mode needs tools. Turn on Tools in /settings".into())
    );
    assert!(!app.wants_persistent());
    app.settings_mut().tools = true;
    assert_eq!(run(&mut app), Action::SetPersistent);
    assert!(app.is_persistent());
}

#[test]
fn turning_the_tools_off_puts_the_mode_aside_until_they_are_back() {
    let mut app = persistent_app();
    turn(&mut app, "watch the deploy");
    app.settings_mut().tools = false;
    assert!(!app.is_persistent());
    assert!(app.wants_persistent(), "still the conversation's own");
    assert!(!app.owes_persistent_instructions(), "nothing to be told");
    turn(&mut app, "how is it going?");
    assert_eq!(notes(&app), [PERSISTENT_ON_LABEL, PERSISTENT_OFF_LABEL]);
    app.set_thinking(Some((support(Some(true)), HIGH)));
    assert!(!app.is_persistent(), "another model brings no tools");
    app.settings_mut().tools = true;
    assert!(app.is_persistent());
    turn(&mut app, "go on");
    assert_eq!(
        notes(&app),
        [
            PERSISTENT_ON_LABEL,
            PERSISTENT_OFF_LABEL,
            PERSISTENT_ON_LABEL
        ]
    );
    // Nor does a turn wait to hear of a mode it could not run in.
    let mut app = held_app(None);
    app.settings_mut().tools = false;
    assert!(app.wants_persistent() && !app.awaits_persistent());
}

#[test]
fn a_level_chosen_while_the_mode_is_put_aside_ends_it() {
    let put_aside = || {
        let mut app = persistent_app();
        app.settings_mut().tools = false;
        app
    };
    // The level is what the request asks for by now, so Ctrl+T goes on from it.
    let mut app = put_aside();
    assert_eq!(app.on_key(ctrl('t')), Action::SetThinking(HIGH));
    app.settings_mut().tools = true;
    assert!(!app.is_persistent(), "Ctrl+T");
    // The page marks it current, and Enter there keeps it over the mode.
    let mut app = put_aside();
    app.open_effort_picker();
    let active: Vec<_> = app
        .effort_stops()
        .into_iter()
        .filter(|stop| stop.active)
        .map(|stop| stop.mode)
        .collect();
    assert_eq!(active, [MEDIUM]);
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::SetPersistent);
    app.settings_mut().tools = true;
    assert!(!app.is_persistent(), "/effort");
}

// ===== held until the listing says whether the model has the mode =====

/// What a session can know of a model before its listing answers: nothing, for
/// one out of the environment, or all but the mode, for one picked from a list
/// that an older build kept.
fn unsaid() -> [Option<(ReasoningSupport, ThinkingMode)>; 2] {
    [None, Some((support(None), MEDIUM))]
}

/// A conversation left in the mode and taken up on such a model, whose listing
/// is on its way.
fn held_app(known: Option<(ReasoningSupport, ThinkingMode)>) -> App {
    let mut app = App::new();
    app.set_session_info("gpt-6.3-astra", "~/repo");
    app.set_thinking(known);
    app.set_persistent(true);
    app.hold_persistent(true);
    app
}

#[test]
fn a_mode_left_on_waits_for_the_listing_of_an_unknown_model() {
    for known in unsaid() {
        let mut app = held_app(known.clone());
        assert!(!app.is_persistent(), "nobody has said so yet: {known:?}");
        assert!(app.wants_persistent(), "{known:?}");
        assert!(app.awaits_persistent(), "so its turn waits: {known:?}");
        app.set_thinking(Some((support(Some(true)), HIGH)));
        assert!(app.is_persistent(), "the model has it: {known:?}");
        assert_eq!(mode(&app), Some(HIGH));
    }
}

#[test]
fn a_held_mode_ends_with_a_model_that_does_not_have_it() {
    for known in unsaid() {
        for said in [None, Some((support(Some(false)), MEDIUM))] {
            let mut app = held_app(known.clone());
            app.set_thinking(said.clone());
            assert!(!app.wants_persistent(), "{known:?}, then {said:?}");
            app.set_thinking(Some((support(Some(true)), HIGH)));
            assert!(!app.is_persistent(), "and it does not come back by itself");
        }
        // An answer that never came says as little of the next model.
        let mut app = held_app(known.clone());
        app.hold_persistent(false);
        assert!(!app.awaits_persistent(), "{known:?}");
        app.set_thinking(Some((support(Some(true)), HIGH)));
        assert!(!app.is_persistent(), "{known:?}");
    }
}

#[test]
fn a_model_that_is_known_leaves_nothing_to_wait_for() {
    for lists in [Some(true), Some(false)] {
        let mut app = App::new();
        app.set_thinking(Some((support(lists), MEDIUM)));
        app.hold_persistent(true);
        assert!(!app.wants_persistent(), "{lists:?}");
        assert!(!app.awaits_persistent(), "{lists:?}");
    }
}

#[test]
fn a_held_mode_follows_a_pick_and_not_a_choice_or_a_new_conversation() {
    // Another model picked meanwhile takes the question along, answered or not.
    let mut app = held_app(None);
    app.set_thinking(Some((support(Some(true)), MEDIUM)));
    assert!(app.is_persistent(), "a pick that knows");
    // A level is a choice of it over the mode, as it is once the mode is on.
    let mut app = held_app(Some((support(None), MEDIUM)));
    assert_eq!(app.on_key(ctrl('t')), Action::SetThinking(HIGH));
    assert!(!app.wants_persistent(), "Ctrl+T");
    let mut app = held_app(Some((support(None), MEDIUM)));
    app.open_effort_picker();
    app.on_key(key(KeyCode::Right));
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::SetThinking(HIGH),
        "/effort"
    );
    assert!(!app.wants_persistent(), "/effort");
    let mut app = held_app(Some((support(None), MEDIUM)));
    app.open_effort_picker();
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::CloseEffortPicker);
    assert!(!app.wants_persistent(), "the level it already has, chosen");
    // The mode is its conversation's.
    let mut app = held_app(None);
    app.clear_conversation();
    app.set_thinking(Some((support(Some(true)), MEDIUM)));
    assert!(!app.is_persistent(), "/clear");
    // So is one put back after it.
    let mut app = held_app(None);
    app.set_persistent(false);
    assert!(!app.wants_persistent(), "another conversation taken up");
}

#[test]
fn a_turn_that_outran_the_listing_is_told_what_it_runs_in() {
    // Past the cap it goes out at the model's level and with no `sleep`, so a
    // conversation told to use that is told otherwise, until the answer comes.
    let mut app = persistent_app();
    turn(&mut app, "watch the deploy");
    app.set_thinking(None);
    app.hold_persistent(true);
    turn(&mut app, "still there?");
    assert_eq!(notes(&app), [PERSISTENT_ON_LABEL, PERSISTENT_OFF_LABEL]);
    app.set_thinking(Some((support(Some(true)), MEDIUM)));
    turn(&mut app, "go on");
    assert_eq!(
        notes(&app),
        [
            PERSISTENT_ON_LABEL,
            PERSISTENT_OFF_LABEL,
            PERSISTENT_ON_LABEL
        ]
    );
}

// ===== the note a turn opens with =====

#[test]
fn a_turn_opens_on_the_instructions_once() {
    let mut app = persistent_app();
    turn(&mut app, "watch the deploy");
    turn(&mut app, "and the tests");
    assert_eq!(notes(&app), [PERSISTENT_ON_LABEL]);
    let Some(HistoryItem::HookNote(note)) = app.history.first() else {
        panic!("the note comes before the message: {:?}", app.history);
    };
    assert!(!note.has_cell(), "nothing inline");
    let context = context_messages(&app.history);
    let opening = &context[0].text;
    assert!(opening.contains(&note.text), "{opening}");
    assert!(opening.ends_with("watch the deploy"), "{opening}");
}

/// `app`, once the listing has said what its model is told in the mode.
fn read_instructions(app: &mut App, told: &str) {
    let mut read = support(Some(true));
    read.persistent_instructions = Some(Arc::new(PersistentInstructions {
        text: told.into(),
        budget: None,
    }));
    app.set_thinking(Some((read, MEDIUM)));
}

/// What the conversation was told at each of its notes, oldest first.
fn told(app: &App) -> Vec<&str> {
    app.history
        .iter()
        .filter_map(|item| match item {
            HistoryItem::HookNote(note) => Some(note.text.as_str()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_turn_opens_on_the_models_own_instructions_once_they_are_read() {
    let mut app = persistent_app();
    read_instructions(&mut app, "Keep at it.");
    assert!(app.is_persistent(), "the answer leaves the mode as it is");
    turn(&mut app, "watch the deploy");
    turn(&mut app, "and the tests");
    assert_eq!(notes(&app), [PERSISTENT_ON_LABEL]);
    assert!(told(&app)[0].contains("Keep at it."), "{:?}", told(&app));
}

/// Whether `note` says that it takes the place of what was said before it.
fn replaces(note: &str) -> bool {
    note.contains("replace all earlier persistent mode instructions")
}

#[test]
fn another_models_instructions_take_the_place_of_the_ones_it_was_told() {
    // As codex has it: each model has its own, so after a switch the newest
    // word is the new model's, and it says that the old one's are over.
    let mut app = able_app();
    read_instructions(&mut app, "Keep at it.");
    app.set_persistent(true);
    turn(&mut app, "watch the deploy");
    read_instructions(&mut app, "Hold on to it.");
    turn(&mut app, "and the tests");
    turn(&mut app, "and the docs");
    assert_eq!(notes(&app), [PERSISTENT_ON_LABEL, PERSISTENT_ON_LABEL]);
    let told = told(&app);
    assert!(!replaces(told[0]), "{told:?}");
    assert!(replaces(told[1]), "{told:?}");
    assert!(told[1].contains("Hold on to it."), "{told:?}");
    assert!(!told[1].contains("Keep at it."), "{told:?}");
    // …and a switch back is one more.
    read_instructions(&mut app, "Keep at it.");
    turn(&mut app, "and the release");
    assert_eq!(notes(&app).len(), 3);
    run(&mut app);
    turn(&mut app, "stop there");
    assert_eq!(notes(&app)[3..], [PERSISTENT_OFF_LABEL]);
}

#[test]
fn instructions_read_later_take_the_place_of_the_apps_own() {
    // Sent before the listing answered, a turn works by this app's own. The
    // model's are what it should, from the next one on.
    let mut app = persistent_app();
    turn(&mut app, "watch the deploy");
    read_instructions(&mut app, "Keep at it.");
    turn(&mut app, "and the tests");
    assert_eq!(notes(&app), [PERSISTENT_ON_LABEL, PERSISTENT_ON_LABEL]);
    let told = told(&app);
    assert!(!told[0].contains("Keep at it."), "{told:?}");
    assert!(
        replaces(told[1]) && told[1].contains("Keep at it."),
        "{told:?}"
    );
}

#[test]
fn a_record_that_gives_none_asks_for_the_apps_own() {
    // Read, and empty: what the model is told is this app's text, which a
    // conversation that opened on it has, and one that came from another
    // model has not.
    let mut app = persistent_app();
    turn(&mut app, "watch the deploy");
    read_instructions(&mut app, "");
    turn(&mut app, "and the tests");
    assert_eq!(notes(&app), [PERSISTENT_ON_LABEL], "told that already");
    let mut app = able_app();
    read_instructions(&mut app, "Keep at it.");
    app.set_persistent(true);
    turn(&mut app, "watch the deploy");
    read_instructions(&mut app, "");
    turn(&mut app, "and the tests");
    let told = told(&app);
    assert_eq!(told.len(), 2);
    assert!(
        replaces(told[1]) && told[1].contains("Persistent mode is on"),
        "{told:?}"
    );
}

#[test]
fn a_record_nobody_has_read_replaces_nothing() {
    // A resume knows from its file that the model has the mode and not what
    // it is told in it: until the listing answers, or where it fails, the
    // conversation works by what it was told.
    let mut app = able_app();
    read_instructions(&mut app, "Keep at it.");
    app.set_persistent(true);
    turn(&mut app, "watch the deploy");
    app.set_thinking(Some((support(Some(true)), MEDIUM)));
    assert!(app.owes_persistent_instructions(), "not read here");
    assert!(app.is_persistent());
    turn(&mut app, "and the tests");
    assert_eq!(notes(&app), [PERSISTENT_ON_LABEL]);
}

#[test]
fn an_undone_message_takes_the_replacement_it_came_with() {
    // What is left is the first model's word, so the next turn says the
    // second one's again.
    let mut app = able_app();
    read_instructions(&mut app, "Keep at it.");
    app.set_persistent(true);
    turn(&mut app, "watch the deploy");
    read_instructions(&mut app, "Hold on to it.");
    app.sync_mode_notes();
    app.record_user_message("and the tests");
    app.begin_stream();
    assert_eq!(notes(&app).len(), 2);
    assert_eq!(app.interrupt_turn(1), Some(InterruptedTurn::Undone));
    assert_eq!(notes(&app), [PERSISTENT_ON_LABEL]);
    turn(&mut app, "and the docs");
    assert!(told(&app)[1].contains("Hold on to it."), "{:?}", told(&app));
}

#[test]
fn what_the_model_is_told_is_asked_for_only_in_the_mode() {
    let mut app = able_app();
    assert!(!app.owes_persistent_instructions(), "the mode is off");
    run(&mut app);
    assert!(app.owes_persistent_instructions());
    read_instructions(&mut app, "");
    assert!(!app.owes_persistent_instructions(), "read, if empty");
    assert!(!App::new().owes_persistent_instructions());
}

#[test]
fn only_a_turn_that_opens_on_the_instructions_waits_for_them() {
    // Sent right behind `/persistent`, a message can outrun the listing. One
    // in a conversation that was told, now or before a resume, opens on
    // nothing more and has no reason to wait.
    let mut app = able_app();
    assert!(!app.awaits_persistent(), "the mode is off");
    run(&mut app);
    assert!(app.awaits_persistent());
    turn(&mut app, "watch the deploy");
    assert!(app.owes_persistent_instructions(), "still never read");
    assert!(!app.awaits_persistent(), "but told");
    app.clear_conversation();
    run(&mut app);
    read_instructions(&mut app, "Keep at it.");
    assert!(!app.awaits_persistent(), "read in time");
}

#[test]
fn a_mode_never_turned_on_is_never_mentioned() {
    let mut app = able_app();
    turn(&mut app, "hi");
    run(&mut app);
    run(&mut app);
    turn(&mut app, "on and off again between two turns");
    assert!(notes(&app).is_empty());
}

#[test]
fn a_mode_turned_off_is_taken_back_once() {
    let mut app = persistent_app();
    turn(&mut app, "watch the deploy");
    run(&mut app);
    turn(&mut app, "stop there");
    turn(&mut app, "thanks");
    assert_eq!(notes(&app), [PERSISTENT_ON_LABEL, PERSISTENT_OFF_LABEL]);
    run(&mut app);
    turn(&mut app, "watch it again");
    assert_eq!(
        notes(&app),
        [
            PERSISTENT_ON_LABEL,
            PERSISTENT_OFF_LABEL,
            PERSISTENT_ON_LABEL
        ]
    );
}

#[test]
fn a_new_conversation_starts_out_of_the_mode() {
    // It was turned on for the conversation that just went, as codex has it:
    // what comes next starts at the level behind it and is told nothing.
    let mut app = persistent_app();
    let level = mode(&app);
    turn(&mut app, "watch the deploy");
    app.clear_conversation();
    assert!(!app.is_persistent());
    assert_eq!(mode(&app), level, "the level is the session's");
    assert!(row(&app).is_some(), "and the command is still there");
    turn(&mut app, "a new conversation");
    assert!(notes(&app).is_empty());
}

#[test]
fn an_undone_message_takes_the_note_it_came_with() {
    // Nothing was read, so the conversation is as it was: empty, here, with
    // its banner back and nothing to compact or export.
    let mut app = persistent_app();
    app.sync_mode_notes();
    app.record_user_message("watch the deploy");
    app.begin_stream();
    assert_eq!(app.interrupt_turn(1), Some(InterruptedTurn::Undone));
    assert!(app.history.is_empty(), "{:?}", app.history);
    turn(&mut app, "watch the deploy");
    assert_eq!(notes(&app), [PERSISTENT_ON_LABEL], "and it is told again");
}

#[test]
fn an_undone_message_takes_a_switch_made_while_its_turn_waited() {
    // For an MCP server to connect, say: the request then tells the model what
    // the mode is by now, behind the message that is already there.
    for (mut app, said) in [
        (able_app(), vec![PERSISTENT_ON_LABEL]),
        (
            persistent_app(),
            vec![PERSISTENT_ON_LABEL, PERSISTENT_OFF_LABEL],
        ),
    ] {
        app.sync_mode_notes();
        app.record_user_message("watch the deploy");
        app.begin_stream();
        run(&mut app);
        app.sync_mode_notes();
        assert_eq!(notes(&app), said);
        assert_eq!(app.interrupt_turn(1), Some(InterruptedTurn::Undone));
        assert!(app.history.is_empty(), "{:?}", app.history);
        assert_eq!(app.input.text(), "watch the deploy");
    }
}

#[test]
fn a_prompt_a_hook_refused_takes_its_note_too() {
    let mut app = persistent_app();
    app.sync_mode_notes();
    app.record_user_message("watch the deploy");
    app.begin_stream();
    assert!(app.block_prompt("not on a Friday"));
    assert!(notes(&app).is_empty(), "{:?}", app.history);
    // …and the one that said it was switched off while the turn waited.
    let mut app = persistent_app();
    app.sync_mode_notes();
    app.record_user_message("watch the deploy");
    app.begin_stream();
    run(&mut app);
    app.sync_mode_notes();
    assert_eq!(notes(&app), [PERSISTENT_ON_LABEL, PERSISTENT_OFF_LABEL]);
    assert!(app.block_prompt("not on a Friday"));
    assert!(notes(&app).is_empty(), "{:?}", app.history);
}

/// Rewind to the newest message, as Esc Esc Enter does.
fn rewind(app: &mut App) {
    app.on_key(key(KeyCode::Esc));
    app.on_key(key(KeyCode::Esc));
    app.on_key(key(KeyCode::Enter));
}

#[test]
fn a_rewind_takes_the_note_its_message_came_with() {
    let mut app = persistent_app();
    exchange(&mut app, "hello", "hi");
    turn(&mut app, "watch the deploy");
    rewind(&mut app);
    assert_eq!(app.input.text(), "watch the deploy");
    assert!(notes(&app).is_empty(), "{:?}", app.history);
    // The mode is still on, so the next turn says so.
    turn(&mut app, "watch the tests instead");
    assert_eq!(notes(&app), [PERSISTENT_ON_LABEL]);
}

#[test]
fn a_note_that_went_is_not_among_what_still_stands() {
    // The transcript keeps the rows of as many items as a rewrite says it
    // left (docs/rendering/tool-view-performance.md), and the note goes with
    // the message it was put ahead of.
    type Way = (&'static str, fn(&mut App));
    let ways: [Way; 3] = [
        ("undone", |app| assert!(app.interrupt_turn(1).is_some())),
        ("refused", |app| {
            assert!(app.block_prompt("not on a Friday"))
        }),
        ("rewound", |app| {
            app.push_chunk("done");
            app.finish_stream();
            app.end_turn(1);
            rewind(app);
        }),
    ];
    for (way, take_back) in ways {
        let mut app = able_app();
        exchange(&mut app, "hello", "hi");
        let items = app.history.len();
        app.set_persistent(true);
        app.sync_mode_notes();
        app.record_user_message("watch the deploy");
        app.begin_stream();
        assert_eq!(app.history.len(), items + 2, "the note and the message");
        let rendered = app.history_generation();
        take_back(&mut app);
        assert!(notes(&app).is_empty(), "{way}");
        assert_eq!(app.history_standing_since(rendered), items, "{way}");
    }
}

// ===== compaction =====

/// Land a background summary of everything said so far.
pub(super) fn compact_in_background(app: &mut App) {
    app.begin_background_compaction(1);
    land(app);
}

/// Write and land the background summary that was begun.
fn land(app: &mut App) {
    assert!(app.background_compaction_written(1, "where it stands".into(), 4));
    assert!(app.land_background_compaction(1).is_some());
}

#[test]
fn instructions_a_background_summary_dropped_are_restated_behind_it() {
    // The turn runs on past the swap, still in the mode, so the note cannot
    // wait for the next one to open.
    let mut app = persistent_app();
    app.sync_mode_notes();
    app.record_user_message("watch the deploy");
    app.begin_stream();
    compact_in_background(&mut app);
    assert!(
        matches!(app.history.last(), Some(HistoryItem::HookNote(note)) if note.label == PERSISTENT_ON_LABEL),
        "{:?}",
        app.history.last()
    );
    assert_eq!(notes(&app).len(), 2);
    app.push_chunk("done");
    app.finish_stream();
    app.end_turn(1);
    turn(&mut app, "how is it going?");
    assert_eq!(notes(&app).len(), 2, "and the next turn adds none");
}

#[test]
fn a_summary_that_lands_between_turns_leaves_the_instructions_to_the_next() {
    // No turn is working by them any more. The next one is told as it opens,
    // and a headless run that ends here ends on its answer (docs/cli/headless.md).
    let mut app = persistent_app();
    turn(&mut app, "is the deploy live?");
    compact_in_background(&mut app);
    assert!(
        matches!(app.history.last(), Some(HistoryItem::Compaction(_))),
        "{:?}",
        app.history.last()
    );
    assert_eq!(
        crate::headless::final_answer(&app.history).as_deref(),
        Some("done")
    );
    turn(&mut app, "and now?");
    let context = context_messages(&app.history);
    let told = context
        .iter()
        .filter(|message| message.text.contains("Persistent mode is on"))
        .count();
    assert_eq!(told, 1, "{context:#?}");
}

#[test]
fn instructions_a_landing_took_are_not_taken_back_when_the_mode_goes_off() {
    // Nothing in the conversation says it is on, so there is nothing to undo.
    let mut app = persistent_app();
    turn(&mut app, "is the deploy live?");
    compact_in_background(&mut app);
    run(&mut app);
    turn(&mut app, "thanks");
    assert_eq!(notes(&app), [PERSISTENT_ON_LABEL], "the first turn's own");
}

#[test]
fn instructions_the_summary_kept_verbatim_are_not_said_twice() {
    // The summary was begun before the turn that was told, whose items stay
    // whole behind it (docs/context/background-compaction.md *The marker*).
    let mut app = persistent_app();
    exchange(&mut app, "hello", "hi");
    app.begin_background_compaction(1);
    turn(&mut app, "watch the deploy");
    land(&mut app);
    assert_eq!(notes(&app), [PERSISTENT_ON_LABEL]);
    turn(&mut app, "how is it going?");
    assert_eq!(notes(&app), [PERSISTENT_ON_LABEL]);
    let context = context_messages(&app.history);
    let told = context
        .iter()
        .filter(|message| message.text.contains("Persistent mode is on"))
        .count();
    assert_eq!(told, 1, "{context:#?}");
}

#[test]
fn a_turn_still_in_the_mode_keeps_its_instructions_past_a_summary() {
    // Turned off while the turn runs: that turn goes on in the mode, and the
    // next one is what takes the instructions back.
    let mut app = persistent_app();
    app.sync_mode_notes();
    app.record_user_message("watch the deploy");
    app.begin_stream();
    run(&mut app);
    compact_in_background(&mut app);
    assert_eq!(notes(&app), [PERSISTENT_ON_LABEL, PERSISTENT_ON_LABEL]);
    app.push_chunk("done");
    app.finish_stream();
    app.end_turn(1);
    turn(&mut app, "thanks");
    assert_eq!(notes(&app).last(), Some(&PERSISTENT_OFF_LABEL));
}

#[test]
fn a_conversation_compacted_outside_the_mode_is_told_nothing() {
    let mut app = able_app();
    turn(&mut app, "hi");
    compact_in_background(&mut app);
    assert!(notes(&app).is_empty());
}

#[test]
fn a_compact_by_hand_is_followed_by_the_note_the_next_turn_opens_with() {
    let mut app = persistent_app();
    turn(&mut app, "watch the deploy");
    app.begin_compact(false);
    app.push_chunk("where the work stands");
    assert!(app.finish_compact(1).is_some());
    turn(&mut app, "how is it going?");
    let context = context_messages(&app.history);
    let told = context
        .iter()
        .filter(|message| message.text.contains("Persistent mode is on"))
        .count();
    assert_eq!(told, 1, "{context:#?}");
}

#[test]
fn the_summarizer_never_reads_either_note() {
    // They are orders to the agent at work, and every request after the
    // summary has the one that holds.
    let mut app = persistent_app();
    turn(&mut app, "watch the deploy");
    run(&mut app);
    turn(&mut app, "stop there");
    assert_eq!(notes(&app).len(), 2);
    let read = conversation_messages(&app.history);
    assert!(
        read.iter()
            .all(|message| !message.text.contains("ersistent")),
        "{read:#?}"
    );
}

// ===== the deadline a turn is given =====

const DEADLINE: &str = mode_notes::DEADLINE_LABEL;
const NO_DEADLINE: &str = mode_notes::NO_DEADLINE_LABEL;

thread_local! {
    /// The time the session's clock tells.
    static NOW: Cell<i64> = const { Cell::new(NINE) };
}

/// Friday 2027-01-01 09:00:00 UTC.
const NINE: i64 = 1_798_794_000;

fn hours_pass(hours: i64) {
    NOW.set(NOW.get() + hours * 3_600);
}

/// What a model is told in the mode that gives a turn `time` in it.
fn record(time: Option<u32>) -> PersistentInstructions {
    PersistentInstructions {
        text: "Keep at it.".into(),
        budget: time.map(|seconds| TimeBudget {
            instructions: "Use the time you have.".into(),
            deadline: "The task deadline is {{ deadline }}.".into(),
            seconds,
            renewed_after: Some(seconds / 2),
        }),
    }
}

/// The record of a model that gives each turn a day.
fn a_day() -> Option<PersistentInstructions> {
    Some(record(Some(86_400)))
}

/// `app` on a model whose record this session has `read`, or not.
fn on_model(app: &mut App, read: Option<PersistentInstructions>) {
    let mut support = support(Some(true));
    support.persistent_instructions = read.map(Arc::new);
    app.set_thinking(Some((support, MEDIUM)));
}

/// A session in the mode, with a clock, on a model that gives each turn a day.
fn timed_app() -> App {
    let mut app = able_app();
    NOW.set(NINE);
    app.set_unix_clock(|| NOW.get());
    on_model(&mut app, a_day());
    app.set_persistent(true);
    app
}

/// Open a turn on `text` as the boundary does, its request derived at the end.
fn open(app: &mut App, text: &str) {
    app.sync_mode_notes();
    app.record_user_message(text);
    app.begin_stream();
    app.sync_mode_notes();
}

/// End it.
fn answer(app: &mut App) {
    app.push_chunk("done");
    app.finish_stream();
    app.end_turn(1);
}

#[test]
fn every_turn_in_the_mode_is_given_a_deadline_ahead_of_its_message() {
    // codex's rule (docs/llm/persistent-mode.md *The time budget*). What to
    // do with the time is said once, with the rest of the instructions.
    let mut app = timed_app();
    open(&mut app, "watch the deploy");
    assert_eq!(notes(&app), [PERSISTENT_ON_LABEL, DEADLINE]);
    assert!(matches!(app.history.last(), Some(HistoryItem::Message(_))));
    answer(&mut app);
    hours_pass(3);
    open(&mut app, "and the tests");
    assert_eq!(notes(&app), [PERSISTENT_ON_LABEL, DEADLINE, DEADLINE]);
    let told = told(&app);
    assert!(told[0].contains("Use the time you have."), "{told:?}");
    assert!(
        told[1].contains(
            "It is now Friday 2027-01-01 09:00:00 +00:00.\n\
             The task deadline is Saturday 2027-01-02 09:00:00 +00:00.\n"
        ),
        "{told:?}"
    );
    assert!(
        told[2].contains(
            "is Saturday 2027-01-02 12:00:00 +00:00. This replaces the previous task deadline."
        ),
        "{told:?}"
    );
    let context = context_messages(&app.history);
    let asked = &context.last().expect("a request").text;
    assert!(asked.contains("2027-01-02 12:00:00"), "{asked}");
    assert!(asked.ends_with("and the tests"), "{asked}");
}

#[test]
fn a_turn_that_opens_on_no_message_is_given_a_deadline_too() {
    // One for what finished in the background, or a goal's next round, whose
    // words are in the conversation by the time the request is derived.
    let mut app = timed_app();
    open(&mut app, "watch the deploy");
    answer(&mut app);
    app.begin_stream();
    app.sync_mode_notes();
    app.sync_mode_notes();
    assert_eq!(notes(&app), [PERSISTENT_ON_LABEL, DEADLINE, DEADLINE]);
    answer(&mut app);
    app.sync_mode_notes();
    app.record_hook_note(crate::goal::GOAL_CONTINUATION_LABEL, "Go on.", None);
    app.begin_stream();
    app.sync_mode_notes();
    assert_eq!(
        notes(&app)[3..],
        [DEADLINE, crate::goal::GOAL_CONTINUATION_LABEL]
    );
}

#[test]
fn a_turn_without_a_time_budget_or_a_clock_is_given_no_deadline() {
    let mut app = timed_app();
    on_model(&mut app, Some(record(None)));
    open(&mut app, "watch the deploy");
    assert_eq!(notes(&app), [PERSISTENT_ON_LABEL]);
    let mut app = able_app();
    on_model(&mut app, a_day());
    open(&mut app, "the mode is off");
    assert!(notes(&app).is_empty());
    answer(&mut app);
    app.set_persistent(true);
    open(&mut app, "watch the deploy");
    assert_eq!(notes(&app), [PERSISTENT_ON_LABEL], "nobody set a clock");
}

#[test]
fn a_message_taken_back_takes_its_deadline_along() {
    type Way = (&'static str, fn(&mut App));
    let ways: [Way; 3] = [
        ("undone", |app| assert!(app.interrupt_turn(1).is_some())),
        ("refused", |app| {
            assert!(app.block_prompt("not on a Friday"))
        }),
        ("rewound", |app| {
            answer(app);
            rewind(app);
        }),
    ];
    for (way, take_back) in ways {
        let mut app = timed_app();
        open(&mut app, "watch the deploy");
        answer(&mut app);
        let before = app.history.len();
        open(&mut app, "and the tests");
        assert_eq!(
            app.history.len(),
            before + 2,
            "the deadline and the message"
        );
        take_back(&mut app);
        assert_eq!(notes(&app), [PERSISTENT_ON_LABEL, DEADLINE], "{way}");
        open(&mut app, "and the docs");
        assert_eq!(
            notes(&app),
            [PERSISTENT_ON_LABEL, DEADLINE, DEADLINE],
            "{way}"
        );
    }
}

#[test]
fn the_deadline_goes_with_the_mode_or_the_model_that_gave_it() {
    // What takes the instructions back takes the time with them
    // (`persistent::note`), and the next turn has none.
    let mut app = timed_app();
    open(&mut app, "watch the deploy");
    answer(&mut app);
    run(&mut app);
    for text in ["stop there", "thanks"] {
        open(&mut app, text);
        answer(&mut app);
    }
    assert_eq!(
        notes(&app),
        [PERSISTENT_ON_LABEL, DEADLINE, PERSISTENT_OFF_LABEL]
    );
    let mut app = timed_app();
    open(&mut app, "watch the deploy");
    answer(&mut app);
    on_model(&mut app, Some(record(None)));
    for text in ["and the tests", "and the docs"] {
        open(&mut app, text);
        answer(&mut app);
    }
    assert_eq!(
        notes(&app),
        [PERSISTENT_ON_LABEL, DEADLINE, PERSISTENT_ON_LABEL]
    );
    // A model that gives other time says so, and then when it ends.
    on_model(&mut app, Some(record(Some(3_600))));
    open(&mut app, "and the release");
    assert_eq!(notes(&app)[3..], [PERSISTENT_ON_LABEL, DEADLINE]);
    let last = told(&app)[4];
    assert!(last.contains("2027-01-01 10:00:00"), "{last}");
    assert!(!last.contains("This replaces"), "the new word did: {last}");
}

#[test]
fn a_deadline_from_before_a_resume_never_stands_for_a_later_turn() {
    // It may be days ago by now. The record that says how long a turn has is
    // no file's to keep, so the turn waits for it, and where it never comes
    // the old deadline is taken back.
    let mut app = timed_app();
    open(&mut app, "watch the deploy");
    answer(&mut app);
    on_model(&mut app, None);
    hours_pass(50);
    assert!(app.owes_persistent_instructions(), "not read here");
    assert!(app.awaits_persistent());
    open(&mut app, "still there?");
    assert_eq!(notes(&app), [PERSISTENT_ON_LABEL, DEADLINE, NO_DEADLINE]);
    assert!(
        told(&app)[2].contains("no longer applies"),
        "{:?}",
        told(&app)
    );
    answer(&mut app);
    assert!(!app.awaits_persistent(), "there is none to replace");
    open(&mut app, "and now?");
    assert_eq!(notes(&app).len(), 3, "said once");
    answer(&mut app);
    on_model(&mut app, a_day());
    open(&mut app, "go on");
    assert_eq!(notes(&app)[3..], [DEADLINE]);
}

#[test]
fn a_turn_of_its_own_is_given_time_of_its_own_whatever_it_opens_behind() {
    // Its deadline and its message can be all there is of the turn before it
    // (docs/llm/persistent-mode.md *The time budget*), and a turn that opens
    // on several messages is given one for all of them.
    type Way = (&'static str, fn() -> App);
    let ways: [Way; 2] = [
        ("resumed", || {
            // The terminal was closed over its first thought.
            let mut app = timed_app();
            open(&mut app, "watch the deploy");
            let saved = app.history.clone();
            let mut app = timed_app();
            app.load_session(saved);
            on_model(&mut app, a_day());
            app.set_persistent(true);
            app
        }),
        ("rewound", || {
            // To the second of the messages that opened it.
            let mut app = timed_app();
            app.sync_mode_notes();
            app.record_user_message("watch the deploy");
            app.record_queued_message("and the docs", Vec::new(), Vec::new());
            app.begin_stream();
            app.sync_mode_notes();
            answer(&mut app);
            rewind(&mut app);
            assert_eq!(app.input.text(), "and the docs");
            app
        }),
    ];
    for (way, left) in ways {
        let mut app = left();
        assert_eq!(notes(&app), [PERSISTENT_ON_LABEL, DEADLINE], "{way}");
        assert!(
            matches!(app.history.last(), Some(HistoryItem::Message(message)) if message.role == Role::User),
            "{way}"
        );
        hours_pass(72);
        open(&mut app, "and the tests");
        assert_eq!(
            notes(&app),
            [PERSISTENT_ON_LABEL, DEADLINE, DEADLINE],
            "{way}"
        );
        let last = told(&app)[2];
        assert!(
            last.contains("is Tuesday 2027-01-05 09:00:00 +00:00. This replaces"),
            "{way}: {last}"
        );
    }
}

#[test]
fn a_summary_restates_what_the_turn_was_told_whatever_model_was_picked_since() {
    // `/model` is for the next turn. This one runs on with the model it has,
    // in the words it opened on and to the deadline they speak of.
    let mut app = timed_app();
    open(&mut app, "watch the deploy");
    let opened_on = told(&app)[0].to_string();
    let other = PersistentInstructions {
        text: "Other words.".into(),
        budget: None,
    };
    on_model(&mut app, Some(other));
    compact_in_background(&mut app);
    assert_eq!(
        notes(&app),
        [PERSISTENT_ON_LABEL, DEADLINE, PERSISTENT_ON_LABEL, DEADLINE]
    );
    assert_eq!(told(&app)[2], opened_on);
}

#[test]
fn a_deadline_a_background_summary_dropped_is_restated_with_the_instructions() {
    // The turn goes on working to it, whatever the time is by then.
    let mut app = timed_app();
    open(&mut app, "watch the deploy");
    hours_pass(2);
    compact_in_background(&mut app);
    assert_eq!(
        notes(&app),
        [PERSISTENT_ON_LABEL, DEADLINE, PERSISTENT_ON_LABEL, DEADLINE]
    );
    let last = told(&app)[3];
    assert!(
        last.contains("It is now Friday 2027-01-01 11:00:00"),
        "{last}"
    );
    assert!(last.contains("is Saturday 2027-01-02 09:00:00"), "{last}");
    // Behind the tail it kept, whose own stands ahead of the instructions.
    let mut app = timed_app();
    open(&mut app, "watch the deploy");
    answer(&mut app);
    app.begin_background_compaction(1);
    open(&mut app, "and the tests");
    land(&mut app);
    assert_eq!(notes(&app)[2..], [DEADLINE, PERSISTENT_ON_LABEL, DEADLINE]);
    // Between turns the next one is given its own.
    let mut app = timed_app();
    open(&mut app, "watch the deploy");
    answer(&mut app);
    compact_in_background(&mut app);
    assert_eq!(notes(&app), [PERSISTENT_ON_LABEL, DEADLINE]);
    open(&mut app, "and now?");
    assert_eq!(notes(&app)[2..], [PERSISTENT_ON_LABEL, DEADLINE]);
}

#[test]
fn the_turn_is_handed_what_renews_its_deadline() {
    // The turn's own thread gives it more time while it runs on
    // (docs/llm/persistent-mode.md *The time budget*).
    let turn = crate::steer::SteerQueue::new();
    let mut app = timed_app();
    app.hand_deadline(&turn);
    let mut deadline = turn.take_deadline().expect("a day");
    assert_eq!(deadline.renewed(), None);
    hours_pass(12);
    assert!(deadline.renewed().is_some());
    assert!(turn.take_deadline().is_none(), "handed once");
    // The next turn has its own, or none.
    app.hand_deadline(&turn);
    app.set_persistent(false);
    app.hand_deadline(&turn);
    assert!(turn.take_deadline().is_none());
}

#[test]
fn the_summarizer_reads_nothing_of_the_deadline() {
    let mut app = timed_app();
    open(&mut app, "watch the deploy");
    answer(&mut app);
    on_model(&mut app, None);
    open(&mut app, "and the tests");
    answer(&mut app);
    assert_eq!(notes(&app), [PERSISTENT_ON_LABEL, DEADLINE, NO_DEADLINE]);
    let read = conversation_messages(&app.history);
    assert!(
        read.iter()
            .all(|message| !message.text.contains("deadline")),
        "{read:#?}"
    );
}
