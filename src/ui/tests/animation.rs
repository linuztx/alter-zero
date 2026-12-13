//! The live region's clock-driven frames (`docs/performance/idle-cpu.md`):
//! the frame [`animation_frame_in`] books for each state the region can be
//! left in, and that nothing on screen changes before that frame.

use std::time::Duration;

use super::*;
use crate::app::{BackgroundView, View};
use crate::ask::{AskOption, AskQuestion, AskRequest};
use crate::permission::{PermissionKind, PermissionRequest};
use crate::stream::{AgentCallDone, StreamEvent, ToolCallSummary};
use crate::ui::theme::STATUS_FRAME_INTERVAL;

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// Every clock the boundary injects before a draw that these states can
/// show — the pulse phase (which the open group's hint row steps on too),
/// the main turn's elapsed, the running command's own, each running agent's
/// runtime, each background shell's, and the wall clock an open `/model`
/// picker dates its lists by — read together, `later` after the base
/// readings, the way one draw tick reads them (`Session::update_status_times`).
#[derive(Clone, Default)]
struct Clocks {
    pulse: Duration,
    /// The main turn's elapsed, as its status line counts it
    /// (`App::set_status_times`).
    status: Option<Duration>,
    command: Option<Duration>,
    agents: Vec<(&'static str, Duration)>,
    shells: Vec<(&'static str, Duration)>,
    /// Other live conversations working this long, as the boundary hands
    /// their summaries over before each draw (`App::set_other_conversations`).
    conversations: Vec<(u64, Duration)>,
    /// Whole Unix seconds, as the boundary reads them
    /// (`App::set_model_picker_now`).
    wall: Option<i64>,
}

impl Clocks {
    fn pulse(pulse: Duration) -> Self {
        Self {
            pulse,
            ..Self::default()
        }
    }

    fn wall(wall: i64) -> Self {
        Self {
            wall: Some(wall),
            ..Self::default()
        }
    }

    fn inject(&self, app: &mut App, later: Duration) {
        app.set_pulse(self.pulse + later);
        app.advance_group_hint(self.pulse + later);
        if let Some(elapsed) = self.status {
            app.set_status_times(elapsed + later, None);
        }
        app.set_command_elapsed(self.command.map(|elapsed| elapsed + later));
        for (id, runtime) in &self.agents {
            app.set_agent_runtime(id, *runtime + later);
        }
        for (id, runtime) in &self.shells {
            app.set_background_runtime(id, *runtime + later);
        }
        if !self.conversations.is_empty() {
            app.set_other_conversations(
                self.conversations
                    .iter()
                    .map(|(id, elapsed)| crate::app::LiveConversation {
                        id: *id,
                        title: format!("conversation {id}"),
                        state: crate::app::LiveState::Working,
                        elapsed: Some(*elapsed + later),
                        detail: String::new(),
                    })
                    .collect(),
            );
        }
        if let Some(wall) = self.wall {
            let later = i64::try_from(later.as_secs()).expect("a wait a test can name");
            app.set_model_picker_now(wall + later);
        }
    }
}

/// The live region as a draw paints it, on an 80×40 terminal.
fn painted(app: &App) -> Buffer {
    let area = Rect::new(0, 0, 80, 40);
    let mut buf = Buffer::empty(area);
    render_live(area, &mut buf, app);
    buf
}

/// The frame booked for `app` with its clocks at `clocks` — checked against
/// the paint: the region a millisecond short of that frame is the region
/// now, and the region at it is not, so the frame is neither late nor
/// wasted. A region that books none must never move with the clock alone:
/// an hour on, it is the same.
fn booked(app: &mut App, clocks: &Clocks) -> Option<Duration> {
    clocks.inject(app, Duration::ZERO);
    let due = animation_frame_in(app);
    let now = painted(app);
    match due {
        Some(wait) => {
            clocks.inject(app, wait.saturating_sub(ms(1)));
            assert!(
                painted(app) == now,
                "the region moved before the frame booked {wait:?} out"
            );
            clocks.inject(app, wait);
            assert!(
                painted(app) != now,
                "the frame booked {wait:?} out paints nothing new"
            );
        }
        None => {
            clocks.inject(app, Duration::from_secs(3600));
            assert!(
                painted(app) == now,
                "a region that books no frame moved with the clock"
            );
        }
    }
    due
}

/// A `Bash` request — raised by the `general-purpose` agent when `agent` is
/// set, as a subagent's request is.
fn bash_request(agent: Option<&str>) -> PermissionRequest {
    PermissionRequest {
        id: "perm_0".to_string(),
        kind: PermissionKind::Bash,
        target: "ls -la /tmp".to_string(),
        body: String::new(),
        detail: None,
        agent: agent.map(|_| "general-purpose".to_string()),
        agent_id: agent.map(str::to_string),
        check_failure: None,
    }
}

fn calls(calls: &[(&str, &str)]) -> Vec<ToolCallSummary> {
    calls
        .iter()
        .map(|(name, args)| ToolCallSummary {
            name: (*name).to_string(),
            args: (*args).to_string(),
        })
        .collect()
}

/// A turn whose round launched `ids` as **background** agents and then
/// ended: the roster runs on with no turn in flight
/// (`docs/agents/agent-tool.md`).
fn background_agents(ids: &[&'static str]) -> App {
    let mut app = App::new();
    app.begin_stream();
    let specs: Vec<_> = ids
        .iter()
        .map(|id| spec(id, &format!("Survey {id}"), true))
        .collect();
    app.start_agent_group(true, &specs);
    let launched: Vec<AgentCallDone> = ids
        .iter()
        .map(|id| AgentCallDone {
            id: (*id).to_string(),
            output: format!("launched {id}"),
            ok: true,
        })
        .collect();
    app.finish_agent_group(true, &launched);
    app.end_turn(1);
    app
}

/// Agent `id` finishes its work.
fn finish(app: &mut App, id: &str) {
    app.apply_agent_event(id, &StreamEvent::Chunk("done".into()));
    app.apply_agent_event(id, &StreamEvent::StreamDone);
}

#[test]
fn an_idle_composer_books_no_frame() {
    assert_eq!(booked(&mut App::new(), &Clocks::pulse(ms(1234))), None);
}

#[test]
fn a_turns_status_line_animates_at_the_status_cadence() {
    // The spinner, the verb's shimmer and the timer move continuously — the
    // one state the ~30 fps chain is for.
    let mut app = App::new();
    app.begin_stream();
    assert_eq!(animation_frame_in(&app), Some(STATUS_FRAME_INTERVAL));
    // …and it keeps animating above a composer-replacing page, which keeps
    // the strip on screen above itself.
    app.bg_started("b1", "sleep 600", None, false, None);
    app.open_background_view();
    assert_eq!(animation_frame_in(&app), Some(STATUS_FRAME_INTERVAL));
}

#[test]
fn the_spinner_pickers_preview_animates_at_the_status_cadence() {
    let mut app = App::new();
    app.open_spinner_picker();
    assert_eq!(animation_frame_in(&app), Some(STATUS_FRAME_INTERVAL));
}

#[test]
fn an_overlay_books_no_frame_over_a_running_turn() {
    // Nothing of the inline region is on screen under it, and a repaint for
    // nothing costs the user their selection (`docs/architecture/overlay-repaint.md`).
    let mut app = App::new();
    app.begin_stream();
    app.view = View::ToolOutput;
    assert_eq!(animation_frame_in(&app), None);
}

#[test]
fn a_permission_prompt_over_still_cells_books_no_frame() {
    // The reported idle burn: a prompt left waiting on an absent user was
    // painted ~30 times a second, its highlighted body and all, though
    // nothing on it moves — the call it asks about is waiting, drawn at rest.
    let mut app = App::new();
    app.begin_stream();
    app.start_tool_batch(&calls(&[("Bash", "ls -la /tmp")]));
    app.open_permission(bash_request(None));
    assert_eq!(booked(&mut app, &Clocks::pulse(ms(1234))), None);

    // A subagent's request over the main turn's own running call: that cell
    // is drawn at rest too, its clock off it.
    let mut app = App::new();
    app.begin_stream();
    app.start_tool_batch(&calls(&[("Bash", "sleep 5")]));
    app.start_tool("Bash", "sleep 5", None);
    app.open_permission(bash_request(Some("a1")));
    let clocks = Clocks {
        command: Some(ms(2400)),
        ..Clocks::pulse(ms(1234))
    };
    assert_eq!(booked(&mut app, &clocks), None);
}

#[test]
fn a_permission_prompt_under_a_live_agent_group_books_each_blink() {
    // The agents still at work go on blinking above the prompt: one frame
    // per edge of the blink, and their roster counters — not on screen
    // under the prompt — book nothing.
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(
        false,
        &[
            spec("a1", "Survey a1", false),
            spec("a2", "Survey a2", false),
        ],
    );
    app.open_permission(bash_request(Some("a1")));
    for (pulse, edge) in [
        (ms(1200), ms(300)),
        (ms(1700), ms(300)),
        (ms(2000), ms(500)),
    ] {
        let clocks = Clocks {
            agents: vec![("a1", ms(4300)), ("a2", ms(2950))],
            ..Clocks::pulse(pulse)
        };
        assert_eq!(booked(&mut app, &clocks), Some(edge), "at {pulse:?}");
    }
}

#[test]
fn a_permission_prompt_books_its_groups_next_step() {
    // Three reads resolved within a frame and the round's write asked: the
    // open group's row is still stepping through the reads, one per hold
    // (`docs/tools/tool-groups.md` *The hint row*), and it finishes its walk
    // above the prompt — then holds still.
    let mut app = App::new();
    app.begin_stream();
    app.start_tool_batch(&calls(&[
        ("Read", "README.md"),
        ("Read", "Cargo.toml"),
        ("Read", "src/lib.rs"),
        ("Write", "notes.md"),
    ]));
    for _ in 0..3 {
        let front = app.tool_queue().front().expect("a queued read");
        let (name, args) = (front.name.clone(), front.args.clone());
        app.start_tool(&name, &args, None);
        app.end_tool("out", true).expect("a running call");
        app.place_resolved_tool();
    }
    app.open_permission(PermissionRequest {
        kind: PermissionKind::Write,
        target: "notes.md".to_string(),
        body: "1 hello".to_string(),
        ..bash_request(None)
    });
    let t0 = Duration::from_secs(10);
    app.advance_group_hint(t0);
    let hold = crate::app::GROUP_HINT_HOLD;
    assert_eq!(
        booked(&mut app, &Clocks::pulse(t0 + ms(100))),
        Some(hold - ms(100))
    );
    assert_eq!(booked(&mut app, &Clocks::pulse(t0 + hold)), Some(hold));
    // The row reached the last read: a still frame from here on.
    assert_eq!(booked(&mut app, &Clocks::pulse(t0 + hold * 2)), None);
}

#[test]
fn a_question_modal_books_no_frame() {
    // Its only moving part is the idle countdown, whose own once-a-second
    // frames the boundary books (`docs/tools/ask.md`).
    let mut app = App::new();
    app.begin_stream();
    app.open_ask(AskRequest {
        id: "ask_0".to_string(),
        questions: vec![AskQuestion {
            question: "Which database?".to_string(),
            header: "Database".to_string(),
            options: vec![
                AskOption {
                    label: "Postgres".to_string(),
                    description: "Relational".to_string(),
                    preview: None,
                },
                AskOption {
                    label: "SQLite".to_string(),
                    description: "Embedded".to_string(),
                    preview: None,
                },
            ],
            multi_select: false,
        }],
    });
    assert_eq!(booked(&mut app, &Clocks::pulse(ms(1234))), None);
}

#[test]
fn a_running_agents_counter_books_its_next_second() {
    // The roster's `{elapsed}` is whole seconds: one frame as each one turns.
    let mut app = background_agents(&["a1", "a2"]);
    assert!(!app.turn_active());
    let clocks = Clocks {
        agents: vec![("a1", ms(4300)), ("a2", ms(2950))],
        ..Clocks::pulse(ms(1234))
    };
    assert_eq!(booked(&mut app, &clocks), Some(ms(50)), "a2 turns first");
    let clocks = Clocks {
        agents: vec![("a1", ms(4300)), ("a2", ms(3000))],
        ..Clocks::pulse(ms(1234))
    };
    assert_eq!(booked(&mut app, &clocks), Some(ms(700)), "then a1");
}

#[test]
fn finished_agents_lingering_on_the_roster_book_no_frame() {
    // A settled row's counter is stopped; when it leaves the roster is the
    // boundary's deadline (`docs/agents/agent-tool.md`), not a frame chain.
    let mut app = background_agents(&["a1", "a2"]);
    finish(&mut app, "a1");
    finish(&mut app, "a2");
    assert!(app.agents().iter().all(|run| run.status.is_final()));
    assert_eq!(booked(&mut app, &Clocks::pulse(ms(1234))), None);
}

#[test]
fn a_finished_agents_session_view_books_only_its_siblings_counters() {
    let mut app = background_agents(&["a1", "a2"]);
    finish(&mut app, "a1");
    app.open_agent_view("a1");
    // Its transcript is history: only the roster's running row moves.
    let clocks = Clocks {
        agents: vec![("a2", ms(2950))],
        ..Clocks::pulse(ms(1234))
    };
    assert_eq!(booked(&mut app, &clocks), Some(ms(50)));
    finish(&mut app, "a2");
    assert_eq!(booked(&mut app, &Clocks::pulse(ms(1234))), None);
}

#[test]
fn the_agent_center_books_mains_clock_where_no_status_line_counts_it() {
    // The command center's main row counts the main turn's elapsed. On the
    // main screen the status line above the page already animates; inside a
    // settled agent's session view nothing else counts it, so the page
    // books main's next second itself (`docs/agents/command-center.md`).
    let mut app = background_agents(&["a1"]);
    finish(&mut app, "a1");
    app.open_agent_view("a1");
    app.begin_stream();
    app.open_agent_center();
    let clocks = Clocks {
        status: Some(ms(2300)),
        ..Clocks::pulse(ms(1234))
    };
    assert_eq!(booked(&mut app, &clocks), Some(ms(700)));
}

#[test]
fn the_agent_center_books_another_working_conversations_clock() {
    // Another conversation's row counts its turn's elapsed, which the
    // boundary refreshes before each draw; the open page books its next
    // second, and a closed one books nothing for it
    // (`docs/sessions/live-conversations.md`).
    let mut app = App::new();
    let clocks = Clocks {
        conversations: vec![(1, ms(65_400)), (2, ms(9_800))],
        ..Clocks::pulse(ms(1234))
    };
    assert_eq!(booked(&mut app, &clocks), None, "closed");
    app.open_agent_center();
    assert!(app.agent_center.is_some(), "another conversation opens it");
    assert_eq!(booked(&mut app, &clocks), Some(ms(200)));
}

#[test]
fn the_shell_managers_list_books_no_frame() {
    let mut app = App::new();
    app.bg_started("b1", "npm run dev", None, false, None);
    app.open_background_view();
    let clocks = Clocks {
        shells: vec![("b1", ms(2250))],
        ..Clocks::pulse(ms(1234))
    };
    assert_eq!(booked(&mut app, &clocks), None);
}

#[test]
fn the_shell_managers_details_book_the_runtimes_next_second() {
    let mut app = App::new();
    app.bg_started("b1", "npm run dev", None, false, None);
    app.open_background_view();
    app.background_view = Some(BackgroundView::Details {
        id: "b1".to_string(),
    });
    let clocks = Clocks {
        shells: vec![("b1", ms(2250))],
        ..Clocks::pulse(ms(1234))
    };
    assert_eq!(booked(&mut app, &clocks), Some(ms(750)));
}

#[test]
fn a_shell_turn_books_its_counters_next_second() {
    // A `!` command hides the status line: its `⎿ Running… (Ns)` row is all
    // that moves, and the Ctrl+B hint that joins it at three seconds.
    let mut app = App::new();
    app.begin_shell("sleep 600");
    for (elapsed, edge) in [
        (ms(1400), ms(600)),
        (ms(2500), ms(500)),
        (ms(3100), ms(900)),
    ] {
        let clocks = Clocks {
            command: Some(elapsed),
            ..Clocks::pulse(ms(1234))
        };
        assert_eq!(booked(&mut app, &clocks), Some(edge), "at {elapsed:?}");
    }
}

/// The wall clock the `/model` picker tests read the page at (Unix seconds).
const WALL: i64 = 1_763_100_000;

/// The `/model` picker open over one provider's kept list, listed
/// `listed_at` (`docs/llm/model-cache.md`).
fn model_picker_app(listed_at: Option<i64>) -> App {
    let mut app = App::new();
    let mut picker = model_picker(three_models(), 0, "x");
    picker.lists.push(ProviderList {
        id: "openrouter".to_string(),
        name: "OpenRouter".to_string(),
        source: String::new(),
        listed_at,
        fetching: false,
        error: None,
    });
    app.model_picker = Some(picker);
    app
}

#[test]
fn an_open_model_picker_books_the_second_its_lists_read_older() {
    // The page's one clock is the wall clock its age note reads
    // (`updated 2h ago`, and the `ctrl+r to refresh` that comes with it): a
    // list too young to date books the second it turns a minute old, then
    // each turn of the age — by the minute under an hour, by the hour under
    // a day, by the day after. It booked a frame every ten seconds.
    for (age, next) in [
        (30, 30),
        (59, 1),
        (60, 60),
        (61, 59),
        (2 * 3_600 + 5, 3_595),
        (2 * 86_400 + 7, 86_393),
    ] {
        let mut app = model_picker_app(Some(WALL - age));
        assert_eq!(
            booked(&mut app, &Clocks::wall(WALL)),
            Some(Duration::from_secs(next)),
            "a list listed {age}s ago"
        );
    }
}

#[test]
fn a_model_picker_with_no_list_dated_books_no_frame() {
    // Nothing listed yet, or a date no clock can be counted from (a
    // hand-edited cache): the page shows no age, and nothing on it moves.
    for listed_at in [None, Some(i64::MIN)] {
        let mut app = model_picker_app(listed_at);
        assert_eq!(booked(&mut app, &Clocks::wall(WALL)), None, "{listed_at:?}");
    }
}

#[test]
fn a_list_dated_in_the_future_books_at_most_a_day_out() {
    // A cache written under a clock that ran fast dates its list ahead of
    // the page: the age shows once the wall clock catches up, and the frame
    // waiting for that stays one the scheduler can add to the clock.
    let mut app = model_picker_app(Some(i64::MAX));
    app.set_model_picker_now(WALL);
    assert_eq!(animation_frame_in(&app), Some(Duration::from_secs(86_400)));
}
