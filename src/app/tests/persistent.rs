//! `/persistent` in the session's state (`docs/llm/persistent-mode.md`).

use super::*;
use crate::llm::persistent::{DEADLINE_NOTE_LABEL, MODE_NOTE_LABEL, TurnBudget};

const LOW: ThinkingMode = ThinkingMode::Effort(ReasoningEffort::Low);

fn support() -> PersistentSupport {
    PersistentSupport {
        description: "Keep working on long-running tasks".into(),
        instructions: Some("Keep going.".into()),
        budget: Some(TurnBudget {
            instructions: "Use the time.".into(),
            deadline_template: "The task deadline is {{ deadline }}.".into(),
            budget_seconds: 60,
            refresh_interval_seconds: None,
        }),
    }
}

/// An app on a model that offers the mode, thinking at low, with a clock.
fn persistent_app(on: bool) -> App {
    let mut app = App::new();
    app.set_session_info("gpt-6.3-astra", "~/repo");
    app.set_thinking(Some((trio_support(), LOW)));
    app.set_persistent(Some(PersistentState::new(support(), on)));
    app.set_unix_clock(|| 1_798_675_200);
    app
}

/// The labels of the notes in the history, in order.
fn labels(app: &App) -> Vec<&str> {
    app.history
        .iter()
        .filter_map(|item| match item {
            HistoryItem::HookNote(note) => Some(note.label.as_str()),
            _ => None,
        })
        .collect()
}

/// What the next request says, every message joined.
fn read_by_the_model(app: &App) -> String {
    crate::context::context_messages(&app.history)
        .iter()
        .map(|message| message.text.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

fn row(app: &App) -> Option<SlashCommand> {
    app.commands()
        .into_iter()
        .find(|command| command.name == "persistent")
}

#[test]
fn the_command_is_offered_only_by_a_model_that_lists_the_mode() {
    let mut app = App::new();
    assert_eq!(row(&app), None, "nothing says the model has it");
    let fast = ServiceTier::new("priority", "Fast", "1.5x speed, increased usage");
    app.set_speed(SpeedState::new(vec![fast], None));
    app.set_persistent(Some(PersistentState::new(support(), false)));
    let commands = app.commands();
    let names: Vec<&str> = commands.iter().map(|c| c.name.as_ref()).collect();
    let model = names.iter().position(|n| *n == "model").expect("/model");
    assert_eq!(
        &names[model + 1..model + 4],
        ["fast", "persistent", "effort"],
        "behind the tiers, with the model's other qualifiers"
    );
    let offered = row(&app).expect("offered");
    assert_eq!(offered.description, "Keep working on long-running tasks");
    app.set_persistent(None);
    assert_eq!(row(&app), None, "a switch away takes the row with it");
}

#[test]
fn the_row_says_what_enter_does_now() {
    let app = persistent_app(true);
    assert_eq!(
        row(&app).expect("offered").description,
        "Turn persistent mode off"
    );
    let mut app = App::new();
    app.set_persistent(Some(PersistentState::new(
        PersistentSupport::default(),
        false,
    )));
    assert_eq!(
        row(&app).expect("offered").description,
        "Toggle persistent mode",
        "a record that described nothing"
    );
}

#[test]
fn slash_persistent_toggles_the_mode_mid_turn_too() {
    let mut app = persistent_app(false);
    app.record_user_message("go");
    app.begin_stream();
    type_chars(&mut app, "/persistent");
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::SetPersistent(true));
    assert!(app.persistent_on());
    assert!(app.input.is_empty(), "the token was consumed");
    assert_eq!(
        app.persistent_notice(),
        "Persistent mode: on — Keep working on long-running tasks"
    );
    type_chars(&mut app, "/persistent");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::SetPersistent(false)
    );
    assert_eq!(app.persistent_notice(), "Persistent mode: off");
    assert_eq!(
        app.thinking.as_ref().map(|state| state.mode),
        Some(LOW),
        "the level under it was never touched"
    );
}

#[test]
fn ctrl_t_leaves_the_mode_for_the_level_under_it() {
    let mut app = persistent_app(true);
    assert_eq!(app.on_key(ctrl('t')), Action::SetThinking(LOW));
    assert!(!app.persistent_on());
    assert!(
        matches!(app.on_key(ctrl('t')), Action::SetThinking(mode) if mode != LOW),
        "the next press cycles as ever"
    );
}

#[test]
fn choosing_a_level_leaves_the_mode_even_for_the_one_it_ran_under() {
    let mut app = persistent_app(true);
    assert!(app.open_effort_picker());
    assert_eq!(
        app.on_key(key(KeyCode::Esc)),
        Action::CloseEffortPicker,
        "looking changes nothing"
    );
    assert!(app.persistent_on());
    assert!(app.open_effort_picker());
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::SetThinking(LOW));
    assert!(!app.persistent_on());
}

#[test]
fn a_cleared_conversation_leaves_the_mode_and_keeps_the_offer() {
    let mut app = persistent_app(true);
    app.record_user_message("go");
    type_chars(&mut app, "/clear");
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::Clear);
    assert!(!app.persistent_on());
    assert!(row(&app).is_some());
}

#[test]
fn a_turn_is_told_of_the_mode_once_and_of_its_deadline_each_time() {
    let mut app = persistent_app(true);
    app.note_persistent_turn();
    app.record_user_message("go");
    assert_eq!(labels(&app), [MODE_NOTE_LABEL, DEADLINE_NOTE_LABEL]);
    let read = read_by_the_model(&app);
    assert!(
        read.find("Keep going.") < read.find("go\n").or(Some(usize::MAX)) && read.ends_with("go"),
        "the message is the last thing it reads: {read}"
    );
    app.note_persistent_turn();
    app.record_user_message("and again");
    assert_eq!(
        labels(&app),
        [MODE_NOTE_LABEL, DEADLINE_NOTE_LABEL, DEADLINE_NOTE_LABEL]
    );
}

#[test]
fn turning_it_off_is_told_at_the_next_turn_and_only_there() {
    let mut app = persistent_app(true);
    app.note_persistent_turn();
    app.record_user_message("go");
    app.set_persistent(Some(PersistentState::new(support(), false)));
    app.note_persistent_turn();
    app.record_user_message("back to normal");
    assert!(read_by_the_model(&app).contains("no longer apply"));
    let told = labels(&app).len();
    app.note_persistent_turn();
    assert_eq!(labels(&app).len(), told, "said once");
    // …and a model that has no such mode has been told nothing to withdraw.
    let mut other = App::new();
    other.note_persistent_turn();
    assert!(other.history.is_empty());
}

#[test]
fn an_undone_turn_takes_back_the_message_alone() {
    let mut app = persistent_app(true);
    app.note_persistent_turn();
    app.record_user_message("go");
    app.begin_stream();
    app.interrupt_turn(0);
    assert_eq!(app.input.text(), "go", "back in the composer");
    assert_eq!(labels(&app), [MODE_NOTE_LABEL, DEADLINE_NOTE_LABEL]);
    app.note_persistent_turn();
    assert_eq!(
        labels(&app)
            .iter()
            .filter(|label| **label == MODE_NOTE_LABEL)
            .count(),
        1,
        "sent again, it is not told the mode again"
    );
}

#[test]
fn a_summary_never_reads_the_modes_notes_and_the_mode_outlives_it() {
    let mut app = persistent_app(true);
    app.note_persistent_turn();
    app.record_user_message("go");
    let summarized: String = crate::context::conversation_messages(&app.history)
        .iter()
        .map(|message| message.text.clone())
        .collect();
    assert_eq!(summarized, "go");
    app.begin_compact(false);
    app.push_chunk("It went well.");
    app.finish_compact(1).expect("a summary");
    assert_eq!(
        labels(&app).last(),
        Some(&MODE_NOTE_LABEL),
        "put back, with no deadline between turns"
    );
    assert!(read_by_the_model(&app).contains("Keep going."));
    let told = labels(&app).len();
    app.note_persistent_turn();
    assert_eq!(
        &labels(&app)[told..],
        [DEADLINE_NOTE_LABEL],
        "the next turn owes its deadline alone"
    );
}

#[test]
fn a_background_summary_puts_back_only_what_it_dropped() {
    // Landing mid-turn, it keeps what ran while it was written: a mode turned
    // on since is in that tail already (docs/context/background-compaction.md).
    let mut app = persistent_app(true);
    app.record_user_message("before");
    app.begin_background_compaction(1);
    app.note_persistent_turn();
    app.record_user_message("go");
    app.begin_stream();
    assert!(app.background_compaction_written(1, "Early work.".into(), 1));
    app.land_background_compaction(1).expect("landed");
    assert_eq!(labels(&app), [MODE_NOTE_LABEL, DEADLINE_NOTE_LABEL]);
    app.begin_background_compaction(2);
    assert!(app.background_compaction_written(2, "More work.".into(), 1));
    app.land_background_compaction(2).expect("landed");
    assert_eq!(
        &labels(&app)[2..],
        [MODE_NOTE_LABEL, DEADLINE_NOTE_LABEL],
        "the running turn still has its deadline"
    );
}

#[test]
fn picking_a_model_carries_what_its_record_says_of_the_mode() {
    let mut astra = model("gpt-6.3-astra", "chatgpt_codex", "GPT-6.3 Astra");
    astra.persistent = Some(support());
    let mut app = model_app(&[astra]);
    assert!(matches!(
        app.on_key(key(KeyCode::Enter)),
        Action::SelectModel { persistent: Some(said), .. } if said == support()
    ));
}
