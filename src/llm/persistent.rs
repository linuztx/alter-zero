//! Persistent mode — the pure core behind `/persistent`
//! (`docs/llm/persistent-mode.md`).
//!
//! Codex lists persistent as one more **reasoning effort** in a model's
//! `/models` record, `persistent`, beside the instructions and the time budget
//! that make it a mode. Here it is a state of its own, built on the sibling
//! that is also a ChatGPT record's fact with a command over it,
//! [`super::service_tier`]: what the record said ([`PersistentSupport`]) and
//! whether the session has it on ([`PersistentState`]). The thinking mode
//! under it is left alone, so turning it off is a return to it.
//!
//! This module also writes what the model is told of the mode — the
//! instructions, their withdrawal and the turn's deadline — and decides when
//! each is owed ([`notes_owed`]), read off the conversation itself. Its tools
//! are `persistent_tools`. Pure and unit-tested; no clock here.

use chrono::DateTime;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The level that offers the mode in a record's `supported_reasoning_levels`.
pub const CATALOG_EFFORT: &str = "persistent";

/// What the request calls it. The Responses API refuses the catalog's own
/// word with a 400, as it refuses any it does not list; codex maps it to this
/// one, which the refusal does not list either.
pub const WIRE_EFFORT: &str = "disabled";

/// The palette command's name, and the word the footer shows in the thinking
/// mode's place.
pub const PERSISTENT_LABEL: &str = "persistent";

/// The label of the [`crate::app::HookNote`] that turns the mode on or off
/// for the model.
pub const MODE_NOTE_LABEL: &str = "Persistent mode";

/// The label of the note that gives a turn its deadline, or renews it.
pub const DEADLINE_NOTE_LABEL: &str = "Persistent deadline";

/// The instructions of a model that offers the mode and gives none of its own.
const DEFAULT_INSTRUCTIONS: &str = include_str!("../../prompts/persistent_mode.md");

const MODE_OPEN: &str = "<persistent_mode>";
const MODE_CLOSE: &str = "</persistent_mode>";
const DEADLINE_OPEN: &str = "<persistent_deadline>";
const DEADLINE_CLOSE: &str = "</persistent_deadline>";

/// Codex's words for a mode turned off.
const WITHDRAWN: &str = "The previously provided persistent-mode instructions no longer apply.";
/// Codex's words for instructions that differ from the ones in the context.
const REPLACES: &str = "These persistent-mode instructions replace all previously provided \
                        persistent-mode instructions.";
/// Codex's words for a deadline after the turn's first.
const RENEWED: &str = "This replaces the previous task deadline.";

/// A tool codex's desktop app has and nothing here does: a paragraph that
/// tells the model to call it is left out of the instructions.
const MISSING_TOOL: &str = "update_up_next";

/// The names the catalog's text uses for the tools of
/// `persistent_tools`, and theirs. A wire function's name holds no
/// dot, so codex's `clock` namespace is spelled flat, and its older name for
/// the message tool is still in some records.
const TOOL_NAMES: [(&str, &str); 3] = [
    ("clock.curr_time", super::tools::CURRENT_TIME_TOOL),
    ("clock.sleep", super::tools::SLEEP_TOOL),
    ("send_user_message_async", super::tools::SEND_MESSAGE_TOOL),
];

/// How long a persistent turn is given, and how the model is told — codex's
/// `PersistentTurnBudget`. Nothing ends a turn at its deadline: it tells the
/// model how much time there is to use.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnBudget {
    /// What the model is told to do with the time.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub instructions: String,
    /// The sentence naming the deadline, `{{ deadline }}` its place.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub deadline_template: String,
    /// The turn's length in seconds.
    pub budget_seconds: u32,
    /// How long until a running turn's deadline moves on; `None` or zero
    /// leaves it where it was set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_interval_seconds: Option<u32>,
}

impl TurnBudget {
    fn deadline(&self, start: i64) -> i64 {
        start.saturating_add(i64::from(self.budget_seconds))
    }

    /// The sentence naming the deadline of a turn whose time starts at
    /// `start`. A template without the placeholder names no time, so it is
    /// not used.
    fn deadline_line(&self, start: i64) -> String {
        const PLACE: &str = "{{ deadline }}";
        let at = utc(self.deadline(start));
        if self.deadline_template.contains(PLACE) {
            self.deadline_template.replace(PLACE, &at)
        } else {
            format!("The task deadline is {at}.")
        }
    }

    /// What a turn starting at `now` is told of its time. The whole of it
    /// once, then the new deadline alone while `told` holds: the
    /// instructions are still in the context, and never change.
    #[must_use]
    pub fn turn_note(&self, now: i64, told: bool) -> String {
        let clock = format!("It is {}.", utc(now));
        let deadline = self.deadline_line(now);
        let body = if told {
            format!("{clock} {deadline} {RENEWED}")
        } else {
            let instructions = with_our_tools(&self.instructions);
            format!("{instructions}\n\n{clock} {deadline}")
                .trim_start()
                .to_string()
        };
        format!("{DEADLINE_OPEN}\n{body}\n{DEADLINE_CLOSE}")
    }
}

/// `at` (Unix seconds) as the model reads a time: codex's format, in UTC.
#[must_use]
pub fn utc(at: i64) -> String {
    DateTime::from_timestamp(at, 0).map_or_else(
        || format!("{at} seconds after the Unix epoch"),
        |time| time.format("%Y-%m-%d %H:%M:%S UTC").to_string(),
    )
}

/// What a model's record says about the mode. Only a record that lists the
/// level has one, so holding this is what offers `/persistent`. Kept as the
/// record spells it — `config.json`, the model cache and the rollout all hold
/// it — and fitted to this app's tools where the model reads it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersistentSupport {
    /// The level's own line (`Keep working on long-running tasks`), empty
    /// when the record gave none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// The record's instructions for the mode. `None` where it has none, and
    /// the app's own then stand in; empty where it asks for none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
    /// The turn's time budget, when the record sets one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget: Option<TurnBudget>,
}

impl PersistentSupport {
    /// Read one `/models` record: `Some` only when its
    /// `supported_reasoning_levels` lists [`CATALOG_EFFORT`]. A record can
    /// carry instructions for a level it does not list, and those offer
    /// nothing. A budget that does not parse, or gives no time, is left out
    /// and costs the mode nothing.
    #[must_use]
    pub fn of_record(record: &Value) -> Option<Self> {
        let level = record
            .get("supported_reasoning_levels")?
            .as_array()?
            .iter()
            .find(|level| level.get("effort").unwrap_or(level).as_str() == Some(CATALOG_EFFORT))?;
        let messages = record.get("model_messages");
        let budget = messages
            .and_then(|messages| messages.get("persistent_turn_budget"))
            .and_then(|budget| TurnBudget::deserialize(budget).ok())
            .filter(|budget| budget.budget_seconds > 0);
        Some(Self {
            description: level
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .trim()
                .to_string(),
            instructions: messages
                .and_then(|messages| messages.get("persistent_instructions"))
                .and_then(Value::as_str)
                .map(|text| text.trim().to_string()),
            budget,
        })
    }

    /// The instructions as the model reads them, or `None` when the record
    /// asks for none.
    fn body(&self) -> Option<String> {
        let text = with_our_tools(self.instructions.as_deref().unwrap_or(DEFAULT_INSTRUCTIONS));
        (!text.is_empty()).then_some(text)
    }
}

/// A record's text with the names of the tools this app has, and without the
/// paragraphs about one it does not.
fn with_our_tools(text: &str) -> String {
    let mut text = text
        .trim()
        .split("\n\n")
        .filter(|paragraph| !paragraph.contains(MISSING_TOOL))
        .collect::<Vec<_>>()
        .join("\n\n");
    for (theirs, ours) in TOOL_NAMES {
        text = text.replace(theirs, ours);
    }
    text
}

fn mode_note(body: &str) -> String {
    format!("{MODE_OPEN}\n{body}\n{MODE_CLOSE}")
}

/// The active model's persistent mode: what its record said, and whether the
/// session has it on. Lives on `App::persistent`, `None` for a model that
/// does not list it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersistentState {
    pub support: PersistentSupport,
    pub on: bool,
}

impl PersistentState {
    #[must_use]
    pub const fn new(support: PersistentSupport, on: bool) -> Self {
        Self { support, on }
    }

    /// What a request made now runs under, `None` while the mode is off.
    #[must_use]
    pub fn run(&self) -> Option<PersistentRun> {
        self.on.then(|| PersistentRun {
            budget: self.support.budget.clone(),
        })
    }
}

/// The mode as a request carries it ([`super::ModelConfig::persistent`]):
/// its being there sets the wire effort and offers the tools, and its budget
/// is what a running turn's deadline is renewed from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PersistentRun {
    pub budget: Option<TurnBudget>,
}

/// A note the conversation is owed, for `App::record_hook_note`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwedNote {
    pub label: &'static str,
    pub text: String,
}

/// What a turn starting at `now` must be told, given the `(label, text)` of
/// the notes its context already holds, oldest first. Nothing is tracked: a
/// resume, a fork, a rewind and a compaction each leave a context, and what
/// it holds is what the model knows.
///
/// The mode's instructions go in when they are not the newest word on it, and
/// are withdrawn when they are and the mode is off. Then, while it is on, the
/// turn's deadline.
#[must_use]
pub fn notes_owed<'a>(
    state: Option<&PersistentState>,
    held: impl IntoIterator<Item = (&'a str, &'a str)>,
    now: Option<i64>,
) -> Vec<OwedNote> {
    let (mut mode, mut budgeted) = (None, false);
    for (label, text) in held {
        match label {
            MODE_NOTE_LABEL => mode = Some(text),
            DEADLINE_NOTE_LABEL => budgeted = true,
            _ => {}
        }
    }
    let withdrawn = mode_note(WITHDRAWN);
    let in_force = mode.filter(|text| *text != withdrawn);
    let Some(state) = state.filter(|state| state.on) else {
        return in_force
            .map(|_| OwedNote {
                label: MODE_NOTE_LABEL,
                text: withdrawn,
            })
            .into_iter()
            .collect();
    };
    let mut owed = Vec::new();
    if let Some(body) = state.support.body() {
        let (first, replacing) = (
            mode_note(&body),
            mode_note(&format!("{REPLACES}\n\n{body}")),
        );
        let text = match in_force {
            Some(text) if text == first || text == replacing => None,
            Some(_) => Some(replacing),
            None => Some(first),
        };
        owed.extend(text.map(|text| OwedNote {
            label: MODE_NOTE_LABEL,
            text,
        }));
    }
    if let Some((budget, now)) = state.support.budget.as_ref().zip(now) {
        owed.push(OwedNote {
            label: DEADLINE_NOTE_LABEL,
            text: budget.turn_note(now, budgeted),
        });
    }
    owed
}

/// What a compaction must put back, given the notes from before it: the
/// mode's newest word when it is an instruction, and with `mid_turn` the
/// running turn's deadline. Between turns there is no deadline to keep, and
/// the next turn sets its own.
#[must_use]
pub fn notes_to_restate<'a>(
    held: impl IntoIterator<Item = (&'a str, &'a str)>,
    mid_turn: bool,
) -> Vec<OwedNote> {
    let (mut mode, mut deadline) = (None, None);
    for (label, text) in held {
        match label {
            MODE_NOTE_LABEL => mode = Some(text),
            DEADLINE_NOTE_LABEL => deadline = Some(text),
            _ => {}
        }
    }
    let withdrawn = mode_note(WITHDRAWN);
    let Some(mode) = mode.filter(|text| *text != withdrawn) else {
        return Vec::new();
    };
    let restated = |label, text: &str| OwedNote {
        label,
        text: text.to_string(),
    };
    std::iter::once(restated(MODE_NOTE_LABEL, mode))
        .chain(
            deadline
                .filter(|_| mid_turn)
                .map(|text| restated(DEADLINE_NOTE_LABEL, text)),
        )
        .collect()
}

/// A running turn's deadline, moved on as the turn outlives each interval —
/// codex's rule: looked at before each request rather than on a timer, so a
/// long sleep renews it once, from the moment it is looked at.
#[derive(Debug)]
pub struct DeadlineClock {
    budget: TurnBudget,
    started: i64,
}

impl DeadlineClock {
    /// The clock of a turn starting at `now`; `None` for one whose deadline
    /// stays where it was set.
    #[must_use]
    pub fn start(run: &PersistentRun, now: i64) -> Option<Self> {
        let budget = run.budget.clone()?;
        budget.refresh_interval_seconds.filter(|&secs| secs > 0)?;
        Some(Self {
            budget,
            started: now,
        })
    }

    /// The renewed deadline's note, when one is due.
    pub fn renew(&mut self, now: i64) -> Option<String> {
        let interval = i64::from(self.budget.refresh_interval_seconds?);
        if now.saturating_sub(self.started) < interval {
            return None;
        }
        self.started = now;
        Some(self.budget.turn_note(now, true))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// 2026-12-31 00:00:00 UTC.
    const NOW: i64 = 1_798_675_200;

    fn budget() -> TurnBudget {
        TurnBudget {
            instructions: "Use your budget. Check clock.curr_time.".to_string(),
            deadline_template: "The task deadline is {{ deadline }}.".to_string(),
            budget_seconds: 86_400,
            refresh_interval_seconds: Some(43_200),
        }
    }

    fn support() -> PersistentSupport {
        PersistentSupport {
            description: "Keep working on long-running tasks".to_string(),
            instructions: Some("Keep going.".to_string()),
            budget: Some(budget()),
        }
    }

    fn record() -> Value {
        json!({
            "slug": "gpt-6.3-astra",
            "supported_reasoning_levels": [
                {"effort": "low", "description": "Fast"},
                {"effort": "persistent", "description": "Keep working on long-running tasks"},
            ],
            "model_messages": {
                "persistent_instructions": "Keep going.",
                "persistent_turn_budget": {
                    "instructions": "Use your budget. Check clock.curr_time.",
                    "deadline_template": "The task deadline is {{ deadline }}.",
                    "budget_seconds": 86400,
                    "refresh_interval_seconds": 43200,
                },
            },
        })
    }

    fn held(notes: &[OwedNote]) -> Vec<(&str, &str)> {
        notes.iter().map(|n| (n.label, n.text.as_str())).collect()
    }

    #[test]
    fn a_record_listing_the_level_offers_the_mode() {
        assert_eq!(PersistentSupport::of_record(&record()), Some(support()));
        // The older bare-string levels say as much, and nothing else.
        let bare = json!({"supported_reasoning_levels": ["high", "persistent"]});
        assert_eq!(
            PersistentSupport::of_record(&bare),
            Some(PersistentSupport::default())
        );
    }

    #[test]
    fn instructions_alone_offer_nothing() {
        // Five models' records carry instructions for a level they do not list.
        let mut unlisted = record();
        unlisted["supported_reasoning_levels"] = json!([{"effort": "ultra"}]);
        assert_eq!(PersistentSupport::of_record(&unlisted), None);
        assert_eq!(PersistentSupport::of_record(&json!({"id": "x"})), None);
    }

    #[test]
    fn a_budget_that_gives_no_time_or_does_not_parse_costs_only_itself() {
        for budget in [
            json!(null),
            json!({"budget_seconds": 0}),
            json!({"budget_seconds": "a day"}),
        ] {
            let mut odd = record();
            odd["model_messages"]["persistent_turn_budget"] = budget;
            let support = PersistentSupport::of_record(&odd).expect("still offered");
            assert_eq!(support.budget, None);
            assert_eq!(support.instructions.as_deref(), Some("Keep going."));
        }
    }

    #[test]
    fn the_instructions_name_only_tools_the_app_has() {
        let text = with_our_tools(
            "Wait with `clock.sleep`.\n\nCall `update_up_next` before sleep.\n\n\
             Use `functions.send_user_message_async` or `functions.send_message_to_user_async`.",
        );
        assert_eq!(
            text,
            "Wait with `sleep`.\n\n\
             Use `functions.send_message_to_user_async` or `functions.send_message_to_user_async`."
        );
        let own = PersistentSupport::default().body().expect("the app's own");
        assert!(!own.contains("clock."), "{own}");
    }

    #[test]
    fn a_turn_is_told_the_mode_once_and_its_deadline_every_time() {
        let state = PersistentState::new(support(), true);
        let first = notes_owed(Some(&state), [], Some(NOW));
        assert_eq!(
            held(&first),
            [
                (
                    MODE_NOTE_LABEL,
                    "<persistent_mode>\nKeep going.\n</persistent_mode>"
                ),
                (
                    DEADLINE_NOTE_LABEL,
                    "<persistent_deadline>\nUse your budget. Check current_time.\n\n\
                     It is 2026-12-31 00:00:00 UTC. The task deadline is \
                     2027-01-01 00:00:00 UTC.\n</persistent_deadline>"
                ),
            ]
        );
        let second = notes_owed(Some(&state), held(&first), Some(NOW + 60));
        assert_eq!(
            held(&second),
            [(
                DEADLINE_NOTE_LABEL,
                "<persistent_deadline>\nIt is 2026-12-31 00:01:00 UTC. The task deadline is \
                 2027-01-01 00:01:00 UTC. This replaces the previous task deadline.\n\
                 </persistent_deadline>"
            )]
        );
    }

    #[test]
    fn turning_it_off_withdraws_the_instructions_once() {
        let on = notes_owed(Some(&PersistentState::new(support(), true)), [], None);
        let off = PersistentState::new(support(), false);
        for state in [Some(&off), None] {
            let withdrawn = notes_owed(state, held(&on), Some(NOW));
            assert_eq!(
                held(&withdrawn),
                [(
                    MODE_NOTE_LABEL,
                    "<persistent_mode>\nThe previously provided persistent-mode instructions \
                     no longer apply.\n</persistent_mode>"
                )]
            );
            let all = [on.clone(), withdrawn].concat();
            assert_eq!(notes_owed(state, held(&all), Some(NOW)), []);
        }
        assert_eq!(notes_owed(Some(&off), [], Some(NOW)), [], "never on");
    }

    #[test]
    fn turning_it_on_again_states_it_again() {
        let state = PersistentState::new(support(), true);
        let on = notes_owed(Some(&state), [], None);
        let off = notes_owed(None, held(&on), None);
        let all = [on.clone(), off].concat();
        assert_eq!(notes_owed(Some(&state), held(&all), None), on);
    }

    #[test]
    fn other_instructions_replace_the_ones_in_force_once() {
        let on = notes_owed(Some(&PersistentState::new(support(), true)), [], None);
        let other = PersistentState::new(
            PersistentSupport {
                instructions: Some("Go further.".to_string()),
                ..support()
            },
            true,
        );
        let replaced = notes_owed(Some(&other), held(&on), None);
        assert_eq!(replaced.len(), 1);
        assert!(replaced[0].text.contains("replace all previously provided"));
        assert!(replaced[0].text.contains("Go further."));
        let all = [on, replaced].concat();
        assert_eq!(notes_owed(Some(&other), held(&all), None), []);
    }

    #[test]
    fn a_record_that_asks_for_no_instructions_gets_none() {
        let silent = PersistentSupport {
            instructions: Some(String::new()),
            budget: None,
            ..support()
        };
        assert_eq!(
            notes_owed(Some(&PersistentState::new(silent, true)), [], Some(NOW)),
            []
        );
    }

    #[test]
    fn a_compaction_puts_back_what_was_in_force() {
        let state = PersistentState::new(support(), true);
        let first = notes_owed(Some(&state), [], Some(NOW));
        assert_eq!(notes_to_restate(held(&first), true), first);
        assert_eq!(notes_to_restate(held(&first), false), first[..1]);
        let off = notes_owed(None, held(&first), Some(NOW));
        let all = [first, off].concat();
        assert_eq!(notes_to_restate(held(&all), true), []);
        assert_eq!(notes_to_restate([], true), []);
    }

    #[test]
    fn a_deadline_moves_on_only_once_its_interval_has_passed() {
        let run = PersistentState::new(support(), true).run().expect("on");
        let mut clock = DeadlineClock::start(&run, NOW).expect("a renewed budget");
        assert_eq!(clock.renew(NOW + 43_199), None);
        let note = clock.renew(NOW + 100_000).expect("due");
        assert!(
            note.contains("This replaces the previous task deadline."),
            "{note}"
        );
        assert!(note.contains(&utc(NOW + 100_000 + 86_400)), "{note}");
        assert_eq!(
            clock.renew(NOW + 100_001),
            None,
            "missed intervals are not replayed"
        );

        for fixed in [None, Some(0)] {
            let mut run = run.clone();
            run.budget.as_mut().unwrap().refresh_interval_seconds = fixed;
            assert!(DeadlineClock::start(&run, NOW).is_none());
        }
        assert!(DeadlineClock::start(&PersistentRun::default(), NOW).is_none());
    }

    #[test]
    fn a_mode_that_is_off_runs_under_nothing() {
        assert_eq!(PersistentState::new(support(), false).run(), None);
        assert_eq!(
            PersistentState::new(support(), true).run(),
            Some(PersistentRun {
                budget: Some(budget())
            })
        );
    }

    #[test]
    fn a_template_without_a_place_for_the_time_still_gives_one() {
        let budget = TurnBudget {
            deadline_template: "Hurry.".to_string(),
            instructions: String::new(),
            ..budget()
        };
        assert_eq!(
            budget.turn_note(NOW, false),
            "<persistent_deadline>\nIt is 2026-12-31 00:00:00 UTC. The task deadline is \
             2027-01-01 00:00:00 UTC.\n</persistent_deadline>"
        );
    }
}
