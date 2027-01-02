//! The tools the model looks after its tasks with
//! (`docs/extensions/mcp-tasks.md`): `mcptaskoutput` says how one stands, or
//! waits for it, and `mcptaskkill` stops it — `agentoutput` and `agentkill`
//! for a server's work, in their words (`src/llm/agent_tools.rs`). The
//! lead's alone, since a subagent's calls are waited for where they are
//! made, and offered while a connected server says it may keep a call as a
//! task.

use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::llm::tools::{
    AGENT_WAIT_MAX_SECS, ToolCallRequest, ToolOutcome, function_spec, lenient, parse_args,
};
use crate::mcp::McpServerStatus;

use super::super::waiting::{Budget, Clock};
use super::tasks::{Job, McpTaskOutcome};
use super::{McpCaller, McpManager};

/// The tool that says how a task stands.
pub const TASK_OUTPUT_TOOL: &str = "mcptaskoutput";
/// Its name on the screen.
pub const TASK_OUTPUT_DISPLAY: &str = "McpTaskOutput";
/// The tool that stops one.
pub const TASK_KILL_TOOL: &str = "mcptaskkill";
/// Its name on the screen.
pub const TASK_KILL_DISPLAY: &str = "McpTaskKill";

/// Behind the report of a task that goes on.
const STILL_RUNNING: &str = "[Still running — you are notified when it finishes; \
     mcptaskoutput with `wait` waits for it.]";

/// The same, when the user ended the wait with Ctrl+B.
const WAIT_ENDED: &str = "[The user ended this wait early; the task keeps running and you are \
     notified when it finishes.]";

/// Behind the report of a task its server waits with.
const ASKING: &str = "[It waits for the user, who is being asked something.]";

/// Is `name` one of the two?
#[must_use]
pub fn is_mcp_task_tool(name: &str) -> bool {
    matches!(name, TASK_OUTPUT_TOOL | TASK_KILL_TOOL)
}

/// The task a call to one of the two names, `None` for any other call.
#[must_use]
pub fn called_task(name: &str, arguments: &str) -> Option<String> {
    let id = match name {
        TASK_OUTPUT_TOOL => parse_args::<OutputArgs>(arguments).ok()?.task_id,
        TASK_KILL_TOOL => parse_args::<KillArgs>(arguments).ok()?.task_id,
        _ => return None,
    };
    Some(id.trim().to_string())
}

/// How long a call to [`TASK_OUTPUT_TOOL`] waits, in milliseconds, for the
/// running cell's clock: nothing for arguments that don't parse.
#[must_use]
pub fn task_wait_ms(arguments: Option<&str>) -> u64 {
    arguments
        .and_then(|arguments| parse_args::<OutputArgs>(arguments).ok())
        .map_or(0, |args| args.wait_secs() * 1000)
}

/// The two tools as the model is offered them.
pub(crate) fn task_specs() -> [Value; 2] {
    let id = json!({
        "type": "string",
        "description": "The task's id, from the call that began it."
    });
    [
        function_spec(
            TASK_OUTPUT_TOOL,
            "Show how a task of an MCP server stands: what it is doing, and its result once it \
             finishes. `wait` blocks until it finishes or the seconds pass — use it only when you \
             need the result to continue, since you are notified when a task finishes anyway.",
            json!({
                "type": "object",
                "properties": {
                    "task_id": id,
                    "wait": {
                        "type": "number",
                        "description": "Seconds to wait for the task to finish: default 0 (just check), max 600."
                    }
                },
                "required": ["task_id"],
                "additionalProperties": false
            }),
        ),
        function_spec(
            TASK_KILL_TOOL,
            "Stop a task of an MCP server.",
            json!({
                "type": "object",
                "properties": {"task_id": id},
                "required": ["task_id"],
                "additionalProperties": false
            }),
        ),
    ]
}

/// `agentoutput`'s arguments, for a task.
#[derive(Deserialize)]
struct OutputArgs {
    #[serde(alias = "id", alias = "taskId", alias = "task")]
    task_id: String,
    #[serde(default, deserialize_with = "lenient::count")]
    wait: Option<u64>,
}

impl OutputArgs {
    fn wait_secs(&self) -> u64 {
        self.wait.unwrap_or(0).min(AGENT_WAIT_MAX_SECS)
    }
}

#[derive(Deserialize)]
struct KillArgs {
    #[serde(alias = "id", alias = "taskId", alias = "task")]
    task_id: String,
}

/// `Running (task m1a2b3c4d · docs - render · 1m 5s)`.
fn frame(job: &Job) -> String {
    let state = match job.end.as_ref().map(|end| end.how) {
        None => "Running",
        Some(McpTaskOutcome::Done) => "Done",
        Some(McpTaskOutcome::Failed) => "Failed",
        Some(McpTaskOutcome::Stopped) => "Stopped",
        Some(McpTaskOutcome::Unknown) => "Unknown",
    };
    format!(
        "{state} (task {} · {} · {})",
        job.ticket.id,
        job.call,
        crate::app::format_elapsed(job.runtime().as_secs())
    )
}

/// `body` right under `head`, as a command's output is under its corner: the
/// blank lines a server's text may open on would part the two in the cell.
fn under(head: &str, body: &str) -> String {
    let blank = body
        .split_inclusive('\n')
        .take_while(|line| line.trim().is_empty());
    let body = &body[blank.map(str::len).sum::<usize>()..];
    if body.is_empty() {
        head.to_string()
    } else {
        format!("{head}\n{body}")
    }
}

/// How a task that goes on stands.
fn running_report(job: &Job, ended_by_user: bool) -> String {
    let mut report = frame(job);
    if let Some(message) = &job.message {
        report.push('\n');
        report.push_str(message);
    }
    for note in [
        job.is_asking().then_some(ASKING),
        Some(if ended_by_user {
            WAIT_ENDED
        } else {
            STILL_RUNNING
        }),
    ]
    .into_iter()
    .flatten()
    {
        report.push('\n');
        report.push_str(note);
    }
    report
}

impl McpManager {
    /// May a call come to go on in the background: does any connected server
    /// say it keeps tasks, or is there one to look after?
    #[must_use]
    pub fn has_tasks(&self) -> bool {
        let declared = self.lock().servers.iter().any(|server| {
            server.status == McpServerStatus::Connected
                && server
                    .identity
                    .as_ref()
                    .is_some_and(|identity| identity.tasks)
        });
        declared || !self.tasks.look_at_all(|_| ()).is_empty()
    }

    /// The two tools, where they may be of use.
    #[must_use]
    pub fn task_specs(&self) -> Vec<Value> {
        if self.has_tasks() {
            task_specs().into()
        } else {
            Vec::new()
        }
    }

    /// Run a call to one of this module's tools. Every failure is a
    /// recoverable red outcome.
    pub(super) fn run_task_tool(
        &self,
        call: &ToolCallRequest,
        caller: &McpCaller<'_>,
    ) -> ToolOutcome {
        if caller.agent.is_some() {
            return ToolOutcome::error("agents cannot wait on or stop the session's MCP tasks");
        }
        if call.name == TASK_OUTPUT_TOOL {
            match parse_args::<OutputArgs>(&call.arguments) {
                Ok(args) => {
                    let wait = Duration::from_secs(args.wait_secs());
                    self.task_output(args.task_id.trim(), wait, caller)
                }
                Err(problem) => ToolOutcome::error(problem),
            }
        } else {
            match parse_args::<KillArgs>(&call.arguments) {
                Ok(args) => self.task_kill(args.task_id.trim()),
                Err(problem) => ToolOutcome::error(problem),
            }
        }
    }

    fn task_output(&self, id: &str, wait: Duration, caller: &McpCaller<'_>) -> ToolOutcome {
        // A Ctrl+B pressed before this wait began belongs to nothing.
        if let Some(background) = caller.background {
            background.clear_background_request();
        }
        // Its own clock, which nothing the user is asked stops: the model
        // said how long, and has other work.
        let clock = Clock::default();
        let budget = Budget::new(wait, &clock, caller.cancel);
        let ended_by_user = self
            .tasks
            .wait(id, Some(&budget), caller, caller.background);
        // A cancelled call hands the model nothing, so the end stays owed.
        let reports = !caller.cancel.is_cancelled();
        let report = self.tasks.look(id, |job| {
            let head = frame(job);
            let Some(end) = &mut job.end else {
                return ToolOutcome::ok(running_report(job, ended_by_user));
            };
            let mut outcome = end.outcome.clone();
            if reports {
                // The picture joins the conversation with this report, and
                // rides every request from then on: once is enough.
                end.outcome.image = None;
                job.told = true;
            }
            outcome.context = outcome.context.map(|context| under(&head, &context));
            outcome.output = under(&head, &outcome.output);
            outcome
        });
        let Some(report) = report else {
            return self.unknown_task(id);
        };
        if self.tasks.look(id, |job| job.told) == Some(true) {
            self.withdraw_notice(id, caller);
        }
        report
    }

    fn task_kill(&self, id: &str) -> ToolOutcome {
        let stopped = self.end_task(id, "It was stopped with mcptaskkill.", true);
        let Some(head) = self.tasks.look(id, |job| frame(job)) else {
            return self.unknown_task(id);
        };
        if stopped {
            ToolOutcome::ok(under(
                &head,
                "Its server was told to stop. What it has done already stays done.",
            ))
        } else {
            ToolOutcome::ok(under(&head, "It was not running: nothing was stopped."))
        }
    }

    /// The model has been told how task `id` ended: take back the note that
    /// says the same, if it is still unread.
    fn withdraw_notice(&self, id: &str, caller: &McpCaller<'_>) {
        if let Some(background) = caller.background {
            background.retract_shell_notices(id, None);
        }
    }

    /// The error for an id no task has, with those that do.
    fn unknown_task(&self, id: &str) -> ToolOutcome {
        let known = self
            .tasks
            .look_at_all(|job| format!("{} ({})", job.ticket.id, job.call));
        let known = if known.is_empty() {
            "There are none in this session".to_string()
        } else {
            format!("Tasks: {}", known.join(", "))
        };
        ToolOutcome::error(format!("No MCP task {id} here. {known}."))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Instant;

    use super::super::fixture::{
        Answer, Requests, board, completed, form, handed_over, job_call, job_state, keeping,
        keeping_with, next_end, next_question, run_in_turn, seen, spawn_server, started,
        started_hearing, until, working,
    };
    use super::*;
    use crate::background::BackgroundRegistry;
    use crate::mcp::{ElicitAnswer, McpServerEntry};
    use crate::stream::CancelToken;

    /// A server whose task runs until the switch is thrown, and then stands
    /// as `last` says.
    fn running_until(last: Value) -> (McpServerEntry, Requests, Arc<AtomicBool>) {
        let over = Arc::new(AtomicBool::new(false));
        let (entry, requests) = {
            let over = Arc::clone(&over);
            keeping_with(move |method, _| {
                Answer::Result(if method != "tasks/get" {
                    json!({"resultType": "complete"})
                } else if over.load(Ordering::Relaxed) {
                    last.clone()
                } else {
                    working("Half way")
                })
            })
        };
        (entry, requests, over)
    }

    /// A call to `name` by the lead, whose turn is `cancel`'s.
    fn ask(
        manager: &McpManager,
        board: &BackgroundRegistry,
        cancel: &CancelToken,
        name: &str,
        arguments: &Value,
    ) -> ToolOutcome {
        manager.run(
            &ToolCallRequest {
                id: "c2".to_string(),
                name: name.to_string(),
                arguments: arguments.to_string(),
            },
            &McpCaller {
                background: Some(board),
                ..McpCaller::new(None, cancel)
            },
        )
    }

    fn output(
        manager: &McpManager,
        board: &BackgroundRegistry,
        id: &str,
        wait: Value,
    ) -> ToolOutcome {
        let arguments = json!({"task_id": id, "wait": wait});
        ask(
            manager,
            board,
            &CancelToken::new(),
            TASK_OUTPUT_TOOL,
            &arguments,
        )
    }

    fn kill(manager: &McpManager, board: &BackgroundRegistry, id: &str) -> ToolOutcome {
        let arguments = json!({"task_id": id});
        ask(
            manager,
            board,
            &CancelToken::new(),
            TASK_KILL_TOOL,
            &arguments,
        )
    }

    fn names(manager: &McpManager) -> Vec<String> {
        manager
            .task_specs()
            .iter()
            .map(|spec| spec["function"]["name"].as_str().unwrap_or("").to_string())
            .collect()
    }

    #[test]
    fn the_tools_are_there_while_a_server_may_keep_a_call() {
        let (entry, _) = keeping(vec![working("Half way")]);
        let manager = started(entry);
        assert_eq!(names(&manager), [TASK_OUTPUT_TOOL, TASK_KILL_TOOL]);
        assert!(manager.fingerprint().contains(&"tasks".to_string()));
        manager.set_active(false);
        assert!(names(&manager).is_empty(), "its server is gone");
        manager.shutdown();

        // One that never said it might is no reason to offer them, until it
        // has kept a call after all.
        let (entry, _) = spawn_server("jobs", json!({"tools": {}}), Vec::new(), |method, _| {
            let mut task = working("Half way");
            if method == "tools/call" {
                task["resultType"] = json!("task");
            }
            Answer::Result(task)
        });
        let manager = started(entry);
        assert!(names(&manager).is_empty());
        assert!(!manager.fingerprint().contains(&"tasks".to_string()));
        handed_over(&manager, &board());
        assert_eq!(names(&manager), [TASK_OUTPUT_TOOL, TASK_KILL_TOOL]);
        manager.shutdown();
    }

    /// A task is there to look after when its server is not, and the last
    /// that was connected may be the one that went.
    #[test]
    fn the_tools_are_there_while_a_task_is() {
        let (entry, _) = keeping(vec![working("Half way")]);
        let manager = started(entry);
        handed_over(&manager, &board());
        manager.set_disabled("jobs", true).expect("switched off");
        assert!(!manager.has_tools(), "its server is gone");
        assert_eq!(names(&manager), [TASK_OUTPUT_TOOL, TASK_KILL_TOOL]);
        assert!(manager.has_calls(), "and they can be called");
        manager.follow_tasks(Vec::new());
        assert!(!manager.has_calls(), "another conversation has none");
        manager.shutdown();
    }

    #[test]
    fn a_look_says_what_a_task_is_doing() {
        let (entry, _, _) = running_until(completed("All done."));
        let (manager, board) = (started(entry), board());
        let id = handed_over(&manager, &board);
        until(|| {
            output(&manager, &board, &id, Value::Null)
                .output
                .contains("Half way")
        });
        let look = output(&manager, &board, &id, json!(0));
        assert!(look.ok);
        let rows: Vec<&str> = look.output.lines().collect();
        let head = format!("Running (task {id} · jobs - echo · ");
        assert!(rows[0].starts_with(&head), "{}", rows[0]);
        assert_eq!(&rows[1..], ["Half way", STILL_RUNNING]);
        manager.shutdown();
    }

    #[test]
    fn a_look_says_that_a_task_waits_for_the_user() {
        let (entry, _) = keeping(vec![job_state(
            "input_required",
            json!({"inputRequests": {"who": form("Who are you?")}}),
        )]);
        let ((manager, mut events), board) = (started_hearing(entry), board());
        let id = handed_over(&manager, &board);
        let question = next_question(&mut events);
        assert_eq!(question.during.as_deref(), Some("echo"));
        until(|| {
            output(&manager, &board, &id, Value::Null)
                .output
                .contains(ASKING)
        });
        // Nor does a wait take longer for it: the model has other work.
        let waited = output(&manager, &board, &id, json!(1));
        let rows: Vec<&str> = waited.output.lines().collect();
        assert_eq!(&rows[1..], ["Queued", ASKING, STILL_RUNNING]);
        manager.shutdown();
    }

    /// Its result comes right under the row that says how the task ended, as
    /// a command's output does: blank lines ahead of it are not shown.
    #[test]
    fn waiting_for_a_task_brings_its_result() {
        let (entry, _, over) = running_until(completed("\n \n  All\n\ndone."));
        let (manager, board) = (started(entry), board());
        let id = handed_over(&manager, &board);
        let throwing = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            over.store(true, Ordering::Relaxed);
        });
        // A number arrives as text from some models.
        let result = output(&manager, &board, &id, json!("60"));
        throwing.join().unwrap();
        assert!(result.ok);
        let head = format!("Done (task {id} · jobs - echo · ");
        assert!(result.output.starts_with(&head), "{}", result.output);
        let rows: Vec<&str> = result.output.lines().collect();
        assert_eq!(&rows[1..], ["  All", "", "done."]);
        manager.shutdown();
    }

    #[test]
    fn a_wait_is_ten_minutes_at_most_and_none_unless_asked_for() {
        for (arguments, secs) in [
            (r#"{"task_id":"m1"}"#, 0),
            (r#"{"task_id":"m1","wait":300}"#, 300),
            (r#"{"task_id":"m1","wait":"45.0"}"#, 45),
            (r#"{"task_id":"m1","wait":99999}"#, 600),
            ("{", 0),
        ] {
            assert_eq!(task_wait_ms(Some(arguments)), secs * 1000, "{arguments}");
        }
        assert_eq!(task_wait_ms(None), 0);
    }

    #[test]
    fn a_wait_that_passes_leaves_the_task_running() {
        let (entry, requests, _) = running_until(completed("All done."));
        let (manager, board) = (started(entry), board());
        let id = handed_over(&manager, &board);
        let result = output(&manager, &board, &id, json!(1));
        assert!(
            result.ok && result.output.ends_with(STILL_RUNNING),
            "{}",
            result.output
        );
        assert!(seen(&requests, "tasks/cancel").is_empty());
        manager.shutdown();
    }

    #[test]
    fn ctrl_b_ends_a_wait_and_not_the_task() {
        let (entry, requests, _) = running_until(completed("All done."));
        let (manager, board) = (started(entry), board());
        let id = handed_over(&manager, &board);
        // Pressed before the wait began, it belongs to nothing.
        board.request_background();
        let (pressed, over) = (AtomicBool::new(false), AtomicBool::new(false));
        let result = std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(Duration::from_millis(400));
                pressed.store(true, Ordering::Relaxed);
                // More than once, should the wait begin that late.
                for _ in 0..200 {
                    if over.load(Ordering::Relaxed) {
                        break;
                    }
                    board.request_background();
                    std::thread::sleep(Duration::from_millis(20));
                }
            });
            let result = output(&manager, &board, &id, json!(60));
            over.store(true, Ordering::Relaxed);
            assert!(pressed.load(Ordering::Relaxed), "the stale one ended it");
            result
        });
        assert!(result.output.ends_with(WAIT_ENDED), "{}", result.output);
        assert!(seen(&requests, "tasks/cancel").is_empty());
        manager.shutdown();
    }

    /// Whatever the answer to an interrupted call was, the model never read
    /// it.
    #[test]
    fn an_interrupted_wait_has_told_nobody_anything() {
        let (entry, requests, over) = running_until(completed("All done."));
        let ((manager, mut events), board) = (started_hearing(entry), board());
        let id = handed_over(&manager, &board);
        let cancel = CancelToken::new();
        cancel.cancel();
        let arguments = json!({"task_id": id, "wait": 60});
        let began = Instant::now();
        ask(&manager, &board, &cancel, TASK_OUTPUT_TOOL, &arguments);
        assert!(began.elapsed() < Duration::from_secs(10), "it waited on");
        assert!(
            seen(&requests, "tasks/cancel").is_empty(),
            "the task goes on"
        );
        over.store(true, Ordering::Relaxed);
        next_end(&mut events);
        ask(&manager, &board, &cancel, TASK_OUTPUT_TOOL, &arguments);
        assert_eq!(
            manager.post_task_notice(&id, || Some(7)),
            Some(7),
            "still owed"
        );
        manager.shutdown();
    }

    /// The model hears of an end once: from the note, or from the report it
    /// asked for.
    #[test]
    fn an_end_that_was_shown_is_not_told_again() {
        for noted_first in [false, true] {
            let (entry, _) = keeping(vec![working("Half way"), completed("All done.")]);
            let ((manager, mut events), board) = (started_hearing(entry), board());
            let id = handed_over(&manager, &board);
            next_end(&mut events);
            let post = || {
                let note = "It is done.".into();
                manager.post_task_notice(&id, || board.post_exit_notice(&id, note, true))
            };
            let posted = noted_first.then(post).flatten();
            assert_eq!(posted.is_some(), noted_first);
            assert!(
                output(&manager, &board, &id, Value::Null)
                    .output
                    .contains("All done.")
            );
            if noted_first {
                assert!(board.take_pending_notices().is_empty(), "taken back");
            } else {
                assert_eq!(post(), None);
            }
            // It can be asked for again all the same.
            assert!(
                output(&manager, &board, &id, Value::Null)
                    .output
                    .contains("All done.")
            );
            manager.shutdown();
        }
    }

    /// What the model alone reads, that the user declined, comes under the
    /// same head as what is shown.
    #[test]
    fn what_the_user_said_to_a_task_is_in_its_result() {
        let asked = Arc::new(AtomicBool::new(false));
        let (entry, _) = keeping_with(move |method, _| {
            Answer::Result(if method == "tasks/update" {
                asked.store(true, Ordering::Relaxed);
                json!({"resultType": "complete"})
            } else if method != "tasks/get" {
                json!({"resultType": "complete"})
            } else if asked.load(Ordering::Relaxed) {
                completed("All done.")
            } else {
                let who = json!({"inputRequests": {"who": form("Who are you?")}});
                job_state("input_required", who)
            })
        });
        let ((manager, mut events), board) = (started_hearing(entry), board());
        let id = handed_over(&manager, &board);
        next_question(&mut events).answer(ElicitAnswer::Decline);
        next_end(&mut events);
        let result = output(&manager, &board, &id, Value::Null);
        let head = format!("Done (task {id} · jobs - echo · ");
        assert!(result.output.starts_with(&head), "{}", result.output);
        let context = result.context.expect("what the model reads");
        assert!(context.starts_with(&head), "{context}");
        assert!(context.contains("The user declined"), "{context}");
        manager.shutdown();
    }

    #[test]
    fn a_failed_task_is_a_failed_result() {
        let error = json!({"code": -32000, "message": "Out of disk"});
        let (entry, _) = keeping(vec![
            working("Half way"),
            job_state("failed", json!({"error": error})),
        ]);
        let ((manager, mut events), board) = (started_hearing(entry), board());
        let id = handed_over(&manager, &board);
        next_end(&mut events);
        let result = output(&manager, &board, &id, Value::Null);
        assert!(!result.ok);
        assert!(
            result.output.starts_with("Failed (task "),
            "{}",
            result.output
        );
        assert!(result.output.contains("Out of disk"), "{}", result.output);
        manager.shutdown();
    }

    /// The report takes back the note that says how the task ended, so that is
    /// all auto mode's reviewer hears of it (`docs/tools/permissions.md`).
    #[test]
    fn auto_modes_reviewer_reads_off_a_report_how_the_task_stands() {
        let error = json!({"code": -32000, "message": "Out of disk"});
        for (last, how) in [
            (None, " — still running"),
            (Some(completed("All done.")), " — finished"),
            (
                Some(job_state("failed", json!({"error": error}))),
                " — failed",
            ),
            (Some(job_state("cancelled", json!({}))), " — stopped"),
            // By when it was made, what has its id is another one.
            (
                Some(job_state(
                    "working",
                    json!({"createdAt": "2026-12-27T08:30:00Z"}),
                )),
                " — ended, nobody knows how",
            ),
        ] {
            let ends = last.is_some();
            let states = std::iter::once(working("Half way")).chain(last);
            let (entry, _) = keeping(states.collect());
            let ((manager, mut events), board) = (started_hearing(entry), board());
            let call = job_call();
            let told = run_in_turn(&manager, &board, &CancelToken::new());
            let id = told.background.clone().expect("it goes on");
            if ends {
                next_end(&mut events);
            }
            let look = ToolCallRequest {
                id: "c2".to_string(),
                name: TASK_OUTPUT_TOOL.to_string(),
                arguments: json!({"task_id": id}).to_string(),
            };
            let report = output(&manager, &board, &id, Value::Null);
            let mut log = crate::llm::classifier::ClassifierContext::new();
            log.record_ran(&call, &told);
            log.record_ran(&look, &report);
            let log = log.render();
            assert!(
                log.ends_with(&format!("\n- McpTaskOutput(jobs - echo){how}")),
                "{}: {log}",
                report.output
            );
            manager.shutdown();
        }
    }

    /// A picture joins the conversation once, and is not held after that.
    #[test]
    fn a_picture_comes_with_the_first_report() {
        let picture = json!({"type": "image", "mimeType": "image/png", "data": "iVBORw0KGgo="});
        let mut last = completed("Here it is.");
        last["result"]["content"]
            .as_array_mut()
            .expect("a list")
            .push(picture);
        let (entry, _) = keeping(vec![working("Half way"), last]);
        let ((manager, mut events), board) = (started_hearing(entry), board());
        let id = handed_over(&manager, &board);
        assert!(next_end(&mut events).1.image);
        let first = output(&manager, &board, &id, Value::Null);
        assert!(first.image.is_some());
        let second = output(&manager, &board, &id, Value::Null);
        assert!(second.image.is_none() && second.output.contains("Here it is."));
        manager.shutdown();
    }

    #[test]
    fn the_model_can_stop_a_task() {
        let (entry, requests, _) = running_until(completed("All done."));
        let ((manager, mut events), board) = (started_hearing(entry), board());
        let id = handed_over(&manager, &board);
        let result = kill(&manager, &board, &id);
        assert!(result.ok);
        let head = format!("Stopped (task {id} · jobs - echo · ");
        assert!(result.output.starts_with(&head), "{}", result.output);
        let rows: Vec<&str> = result.output.lines().collect();
        assert_eq!(
            &rows[1..],
            ["Its server was told to stop. What it has done already stays done."]
        );
        assert_eq!(next_end(&mut events).1.how, McpTaskOutcome::Stopped);
        until(|| !seen(&requests, "tasks/cancel").is_empty());
        assert_eq!(manager.post_task_notice(&id, || Some(7)), None, "it knows");
        let again = kill(&manager, &board, &id);
        assert!(again.ok);
        let rows: Vec<&str> = again.output.lines().collect();
        assert_eq!(&rows[1..], ["It was not running: nothing was stopped."]);
        manager.shutdown();
    }

    #[test]
    fn an_unknown_task_names_the_ones_there_are() {
        let (entry, _, _) = running_until(completed("All done."));
        let (manager, board) = (started(entry), board());
        for result in [
            output(&manager, &board, "m00000000", Value::Null),
            kill(&manager, &board, "m00000000"),
        ] {
            assert!(!result.ok);
            assert_eq!(
                result.output,
                "No MCP task m00000000 here. There are none in this session."
            );
        }
        let id = handed_over(&manager, &board);
        for result in [
            output(&manager, &board, "m00000000", json!(60)),
            kill(&manager, &board, "m00000000"),
        ] {
            assert!(!result.ok);
            assert_eq!(
                result.output,
                format!("No MCP task m00000000 here. Tasks: {id} (jobs - echo).")
            );
        }
        manager.shutdown();
    }

    #[test]
    fn a_subagent_has_no_say_over_the_leads_tasks() {
        let (entry, requests, _) = running_until(completed("All done."));
        let (manager, board) = (started(entry), board());
        let id = handed_over(&manager, &board);
        for name in [TASK_OUTPUT_TOOL, TASK_KILL_TOOL] {
            let result = manager.run(
                &ToolCallRequest {
                    id: "c2".to_string(),
                    name: name.to_string(),
                    arguments: json!({"task_id": id}).to_string(),
                },
                &McpCaller::new(Some("explore"), &CancelToken::new()),
            );
            assert!(
                !result.ok && result.output.contains("agents cannot"),
                "{}",
                result.output
            );
        }
        assert!(seen(&requests, "tasks/cancel").is_empty());
        manager.shutdown();
    }
}
