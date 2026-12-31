//! The live region's clock-driven frames (`docs/performance/idle-cpu.md`):
//! the frame [`animation_frame_in`] books for each state the region can be
//! left in, and that nothing on screen changes before that frame.

use std::time::Duration;

use super::*;
use crate::app::{BackgroundView, CD_HEAD_START, View, WORKTREE_HEAD_START};
use crate::ask::{AskOption, AskQuestion, AskRequest};
use crate::permission::{PermissionKind, PermissionRequest};
use crate::stream::{AgentCallDone, StreamEvent, ToolCallSummary};
use crate::ui::theme::STATUS_FRAME_INTERVAL;

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// Every clock the boundary injects before a draw that these states can
/// show — the pulse phase (which the open group's hint row steps on too),
/// the running command's own elapsed, how long a recap has been written for,
/// how long a `/cd`'s directory has been looked at, each running agent's
/// runtime, each background shell's, and the wall clock an open `/model`
/// picker dates its lists by — read together, `later` after the base
/// readings, the way one draw tick reads them
/// (`Session::update_status_times`).
#[derive(Clone, Default)]
struct Clocks {
    pulse: Duration,
    command: Option<Duration>,
    recap: Option<Duration>,
    cd: Option<Duration>,
    worktree: Option<Duration>,
    agents: Vec<(&'static str, Duration)>,
    shells: Vec<(&'static str, Duration)>,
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
        app.set_command_elapsed(self.command.map(|elapsed| elapsed + later));
        if let Some(elapsed) = self.recap {
            app.set_recap_elapsed(elapsed + later);
        }
        if let Some(elapsed) = self.cd {
            app.set_cd_elapsed(elapsed + later);
        }
        if let Some(elapsed) = self.worktree {
            app.set_worktree_elapsed(elapsed + later);
        }
        for (id, runtime) in &self.agents {
            app.set_agent_runtime(id, *runtime + later);
        }
        for (id, runtime) in &self.shells {
            app.set_background_runtime(id, *runtime + later);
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
        why_asked: None,
        skill: None,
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
fn a_spinner_search_without_matches_only_animates_a_running_turn() {
    let mut app = App::new();
    app.open_spinner_picker();
    app.spinner_picker.as_mut().unwrap().query = "zzz".into();
    assert_eq!(booked(&mut app, &Clocks::pulse(ms(1234))), None);

    app.spinner_picker.as_mut().unwrap().query.clear();
    assert_eq!(animation_frame_in(&app), Some(STATUS_FRAME_INTERVAL));
    app.begin_stream();
    app.open_spinner_picker();
    app.spinner_picker.as_mut().unwrap().query = "zzz".into();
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
fn a_servers_question_books_no_frame() {
    let mut app = super::elicit_view::asking(&super::elicit_view::ticket());
    app.begin_stream();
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
fn the_shell_managers_list_books_the_first_runtime_to_turn() {
    // Every row shows how long its shell has run, so the page moves when the
    // first of them does: a young shell's second, an old one's minute.
    let mut app = App::new();
    app.bg_started("b1", "npm run dev", None, false, None);
    app.bg_started("b2", "cargo watch", None, false, None);
    app.open_background_view();
    let clocks = Clocks {
        shells: vec![("b1", ms(2250)), ("b2", ms(4400))],
        ..Clocks::pulse(ms(1234))
    };
    assert_eq!(booked(&mut app, &clocks), Some(ms(600)));
    let clocks = Clocks {
        shells: vec![("b1", ms(3_600_250)), ("b2", ms(7_259_000))],
        ..Clocks::pulse(ms(1234))
    };
    assert_eq!(booked(&mut app, &clocks), Some(ms(1000)));
}

#[test]
fn a_shell_the_lists_window_hides_books_no_frame() {
    // Seven old shells and a young one five rows down: its seconds are not
    // on screen until the highlight reaches it.
    let ids = ["b1", "b2", "b3", "b4", "b5", "b6", "b7", "b8"];
    let mut app = App::new();
    for id in ids {
        app.bg_started(id, "sleep 9000", None, false, None);
    }
    app.open_background_view();
    let clocks = Clocks {
        shells: ids
            .iter()
            .map(|&id| (id, ms(if id == "b8" { 2250 } else { 3_600_000 })))
            .collect(),
        ..Clocks::pulse(ms(1234))
    };
    assert_eq!(booked(&mut app, &clocks), Some(ms(60_000)));
    app.background_view = Some(BackgroundView::List { selected: 7 });
    assert_eq!(booked(&mut app, &clocks), Some(ms(750)));
    // The row under them all, once a shell has finished, keeps it in view.
    app.bg_started("b9", "true", None, false, None);
    app.bg_exited("b9", Some(0), false);
    app.background_view = Some(BackgroundView::List { selected: 8 });
    assert_eq!(booked(&mut app, &clocks), Some(ms(750)));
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
fn a_finished_shell_books_no_frame() {
    // How long it ran is a fact now, so its page and the finished ones' are
    // still, whatever runs meanwhile; the list ticks for those that do.
    let mut app = App::new();
    app.bg_started("b1", "npm run dev", None, false, None);
    app.bg_started("b2", "cargo test", None, false, None);
    app.open_background_view();
    app.set_background_runtime("b2", ms(4400));
    app.bg_exited("b2", Some(0), false);
    let clocks = Clocks {
        shells: vec![("b1", ms(2250))],
        ..Clocks::pulse(ms(1234))
    };
    assert_eq!(booked(&mut app, &clocks), Some(ms(750)));
    app.background_view = Some(BackgroundView::Details {
        id: "b2".to_string(),
    });
    assert_eq!(booked(&mut app, &clocks), None);
    app.background_view = Some(BackgroundView::Earlier { selected: 0 });
    assert_eq!(booked(&mut app, &clocks), None);
    app.bg_exited("b1", Some(0), false);
    app.background_view = Some(BackgroundView::List { selected: 0 });
    assert_eq!(booked(&mut app, &Clocks::pulse(ms(1234))), None);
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
    // (`updated 2h ago`, and the `Ctrl+R to refresh` that comes with it): a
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

#[test]
fn a_recap_being_written_books_its_bullets_next_blink() {
    // No status line runs beside it, so the row costs two frames a second,
    // and one more for each turn of its clock.
    let mut app = super::recap_cell::recapping();
    let period = crate::ui::theme::TOOL_PULSE_PERIOD;
    let written_for = |recap| Clocks {
        recap: Some(recap),
        ..Clocks::pulse(ms(100))
    };
    assert_eq!(
        booked(&mut app, &written_for(ms(100))),
        Some(period / 2 - ms(100))
    );
    assert_eq!(booked(&mut app, &written_for(ms(3_750))), Some(ms(250)));
    // Over in an instant, and the screen is still again.
    app.drop_recap();
    assert_eq!(booked(&mut app, &written_for(ms(3_750))), None);
}

#[test]
fn a_recap_books_nothing_in_an_agents_session() {
    // That view's strip is the agent's, which has nothing at work here.
    let mut app = super::recap_cell::recapping();
    app.start_agent_group(true, &[spec("a1", "Audit", true)]);
    app.apply_agent_event("a1", &StreamEvent::StreamDone);
    app.open_agent_view("a1");
    let clocks = Clocks {
        recap: Some(ms(3_750)),
        ..Clocks::pulse(ms(100))
    };
    assert_eq!(booked(&mut app, &clocks), None);
}

#[test]
fn a_cd_books_the_frame_its_row_opens_on_and_then_its_blinks() {
    let mut app = super::live::changing_directory(Duration::ZERO);
    let looked_for = |cd| Clocks {
        cd: Some(cd),
        ..Clocks::pulse(ms(100))
    };
    assert_eq!(
        booked(&mut app, &looked_for(ms(50))),
        Some(CD_HEAD_START - ms(50))
    );
    let period = crate::ui::theme::TOOL_PULSE_PERIOD;
    assert_eq!(
        booked(&mut app, &looked_for(CD_HEAD_START)),
        Some(period / 2 - ms(100))
    );
    // Over in an instant, and the screen is still again.
    app.drop_cd();
    assert_eq!(booked(&mut app, &looked_for(CD_HEAD_START)), None);
}

#[test]
fn a_worktree_read_books_the_frame_its_page_opens_on() {
    let mut app = super::worktree_view::reading_for(Duration::ZERO);
    let read_for = |worktree| Clocks {
        worktree: Some(worktree),
        ..Clocks::default()
    };
    assert_eq!(
        booked(&mut app, &read_for(ms(50))),
        Some(WORKTREE_HEAD_START - ms(50))
    );
    // Open, it is still.
    assert_eq!(booked(&mut app, &read_for(WORKTREE_HEAD_START)), None);
}
