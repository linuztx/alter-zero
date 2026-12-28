//! MCP tasks — the pure half (`docs/extensions/mcp-tasks.md`): a tool call
//! its server took on as a job, and what the server says about it each time
//! it is asked.
//!
//! A server that keeps a call answers it with a handle instead of a result
//! ([`created_task`]). From then on the client asks (`tasks/get`,
//! [`parse_task`]) until the job is over, hands over what it wants to know
//! on the way (`tasks/update`), and says when it is no longer wanted
//! (`tasks/cancel`).

use std::time::Duration;

use serde_json::{Map, Value, json};

use super::prompts::one_line;
use super::protocol::{CallOutcome, InputRequest, input_requests, parse_call_result, rpc_error};

/// How long to leave a server between two questions, when it names no pace
/// of its own.
pub const TASK_POLL: Duration = Duration::from_secs(2);

/// The least and the most a server's own pace is followed to.
const TASK_POLL_RANGE: (Duration, Duration) = (Duration::from_millis(250), Duration::from_secs(30));

/// The longest id a task may have. It rides an HTTP header.
const MAX_TASK_ID: usize = 1024;

/// How far apart, in seconds, a server's words on when it created one task may
/// be: it can name the time before it writes it down, or keep it less exactly.
const CREATED_WITHIN: u64 = 10;

/// A task as its server last described it.
#[derive(Debug, Clone, PartialEq)]
pub struct McpTask {
    pub id: String,
    /// When its server created it, in seconds since the epoch, if it says.
    pub created_at: Option<u64>,
    /// Where it stands. The handle of a task doesn't tell: it is `Working`
    /// until it is asked after.
    pub state: McpTaskState,
    /// Is it over, one way or another? Even its handle says that much.
    pub over: bool,
    /// What the server says it is doing, or did.
    pub message: Option<String>,
    /// How long to wait before the next question.
    pub poll: Duration,
}

impl McpTask {
    /// Is it the task its server created `at` that time? An id alone doesn't
    /// tell where a server gives each account its own, or counts from one each
    /// time it is started. `None` where nobody says the time of either: it may
    /// be any.
    #[must_use]
    pub fn was_created(&self, at: Option<u64>) -> Option<bool> {
        let (this, that) = self.created_at.zip(at)?;
        Some(this.abs_diff(that) <= CREATED_WITHIN)
    }
}

/// Where a task stands.
#[derive(Debug, Clone, PartialEq)]
pub enum McpTaskState {
    Working,
    /// Waiting for answers, each under its request's key.
    InputRequired(Vec<InputRequest>),
    /// Done, with what the call would have returned.
    Completed(CallOutcome),
    /// Broken off, and why.
    Failed(String),
    /// Stopped, and why.
    Cancelled(String),
}

/// Read a `tools/call` result as the handle of a task: `None` when it is any
/// other result. A handle carries no result even when the job is already
/// done, so all that is read of its state is whether it is over.
///
/// # Errors
/// A handle with no id to ask after.
#[must_use]
pub fn created_task(result: &Value) -> Option<Result<McpTask, String>> {
    if result.get("resultType").and_then(Value::as_str) != Some("task") {
        return None;
    }
    Some(task_id(result).map(|id| described(id, result, McpTaskState::Working)))
}

/// Read a `tasks/get` result.
///
/// # Errors
/// What the server sent instead of a task.
pub fn parse_task(result: &Value) -> Result<McpTask, String> {
    let id = task_id(result)?;
    let state = match result.get("status").and_then(Value::as_str) {
        None => return Err("the server answered with no status for the task".to_string()),
        Some("working") => McpTaskState::Working,
        Some("input_required") => McpTaskState::InputRequired(input_requests(result)),
        Some("completed") => match result.get("result").filter(|result| result.is_object()) {
            Some(result) => McpTaskState::Completed(parse_call_result(result)),
            None => McpTaskState::Failed(
                "the server says the task is done, and sent no result".to_string(),
            ),
        },
        Some("failed") => McpTaskState::Failed(
            result
                .get("error")
                .filter(|error| error.is_object())
                .map(|error| rpc_error(error).to_string())
                .or_else(|| status_message(result))
                .unwrap_or_else(no_reason),
        ),
        Some("cancelled") => {
            McpTaskState::Cancelled(status_message(result).unwrap_or_else(no_reason))
        }
        Some(status) => {
            return Err(format!(
                "the server answered with a task status this client does not know ({})",
                one_line(status)
            ));
        }
    };
    Ok(described(id, result, state))
}

fn described(id: String, result: &Value, state: McpTaskState) -> McpTask {
    let status = result.get("status").and_then(Value::as_str);
    McpTask {
        id,
        created_at: created_at(result),
        state,
        over: matches!(status, Some("completed" | "failed" | "cancelled")),
        message: status_message(result),
        poll: result
            .get("pollIntervalMs")
            .and_then(Value::as_f64)
            .filter(|asked| *asked >= 0.0)
            .map_or(TASK_POLL, |asked| {
                let (least, most) = TASK_POLL_RANGE;
                Duration::from_millis(asked as u64).clamp(least, most)
            }),
    }
}

/// The id a task goes by: printable ASCII, as the header it rides in takes.
fn task_id(result: &Value) -> Result<String, String> {
    result
        .get("taskId")
        .and_then(Value::as_str)
        .filter(|id| {
            (1..=MAX_TASK_ID).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_graphic())
        })
        .map(str::to_string)
        .ok_or_else(|| "the server started a task with no usable id".to_string())
}

/// When a task was created. A time that names no zone is UTC.
fn created_at(result: &Value) -> Option<u64> {
    let said = result.get("createdAt")?.as_str()?;
    let at = match chrono::DateTime::parse_from_rfc3339(said) {
        Ok(at) => at.timestamp(),
        Err(_) => said
            .parse::<chrono::NaiveDateTime>()
            .ok()?
            .and_utc()
            .timestamp(),
    };
    u64::try_from(at).ok()
}

fn status_message(result: &Value) -> Option<String> {
    result
        .get("statusMessage")
        .and_then(Value::as_str)
        .map(one_line)
        .filter(|message| !message.is_empty())
}

fn no_reason() -> String {
    "the server gave no reason".to_string()
}

/// The params of `tasks/get` and `tasks/cancel`.
#[must_use]
pub fn task_params(id: &str) -> Value {
    json!({"taskId": id})
}

/// The params of `tasks/update`: answers under their requests' keys.
#[must_use]
pub fn task_answers(id: &str, answers: &Map<String, Value>) -> Value {
    json!({"taskId": id, "inputResponses": answers})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(status: &str, more: Value) -> Value {
        let mut task = json!({
            "resultType": "complete",
            "taskId": "t-1",
            "status": status,
            "createdAt": "2026-12-26T10:00:00Z",
            "lastUpdatedAt": "2026-12-26T10:00:01Z",
            "ttlMs": 60000
        });
        for (key, value) in more.as_object().expect("an object") {
            task[key] = value.clone();
        }
        task
    }

    // ===== the handle =====

    #[test]
    fn a_call_the_server_keeps_is_a_task() {
        let mut result = task(
            "working",
            json!({"statusMessage": "Queued", "pollIntervalMs": 5000}),
        );
        result["resultType"] = json!("task");
        let task = created_task(&result).expect("a task").expect("a handle");
        assert_eq!(task.id, "t-1");
        assert_eq!(task.state, McpTaskState::Working);
        assert_eq!(task.message.as_deref(), Some("Queued"));
        assert_eq!(task.poll, Duration::from_secs(5));
        assert!(!task.over);
    }

    /// A server may have finished the task by the time it hands it out. The
    /// handle has nothing of the result even then.
    #[test]
    fn a_handle_says_whether_its_task_is_over() {
        for (status, over) in [
            ("working", false),
            ("input_required", false),
            ("completed", true),
            ("failed", true),
            ("cancelled", true),
            ("on hold", false),
        ] {
            let mut result = task(status, json!({}));
            result["resultType"] = json!("task");
            let task = created_task(&result).expect("a task").expect("a handle");
            assert_eq!(
                (task.over, task.state),
                (over, McpTaskState::Working),
                "{status}"
            );
        }
    }

    /// Servers write a time in more than one way, and give it with the
    /// handle too.
    #[test]
    fn a_task_says_when_it_was_created() {
        const TEN: Option<u64> = Some(1_798_279_200);
        for (said, expected) in [
            (json!("2026-12-26T10:00:00Z"), TEN),
            (json!("2026-12-26T10:00:00.123456Z"), TEN),
            (json!("2026-12-26T12:00:00+02:00"), TEN),
            // No zone: Python's `utcnow().isoformat()`.
            (json!("2026-12-26T10:00:00"), TEN),
            (json!("2026-12-26T10:00:00.5"), TEN),
            (json!("1969-12-31T23:59:59Z"), None),
            (json!("yesterday"), None),
            (json!(1_798_279_200), None),
            (Value::Null, None),
        ] {
            let state = task("working", json!({"createdAt": said}));
            assert_eq!(parse_task(&state).unwrap().created_at, expected, "{said}");
            let handle = task("working", json!({"resultType": "task", "createdAt": said}));
            let handle = created_task(&handle).expect("a task").unwrap();
            assert_eq!(handle.created_at, expected, "{said}");
        }
    }

    /// One id may be two tasks', which are told apart by when each was
    /// created. A server needn't write one task's time down to the second.
    #[test]
    fn a_task_is_told_from_another_with_its_id() {
        for (this, that, same) in [
            (Some(100), Some(100), Some(true)),
            (Some(100), Some(101), Some(true)),
            (Some(101), Some(100), Some(true)),
            (Some(100), Some(160), Some(false)),
            (Some(160), Some(100), Some(false)),
            (Some(100), None, None),
            (None, Some(100), None),
            (None, None, None),
        ] {
            let mut known = parse_task(&task("working", json!({}))).unwrap();
            known.created_at = this;
            assert_eq!(known.was_created(that), same, "{this:?} and {that:?}");
        }
    }

    #[test]
    fn an_ordinary_result_is_no_task() {
        for result in [
            json!({"content": []}),
            json!({"resultType": "complete", "content": [], "taskId": "t-1"}),
            json!({"resultType": "input_required", "requestState": "x"}),
        ] {
            assert_eq!(created_task(&result), None);
        }
    }

    /// The id goes back in a header with every question.
    #[test]
    fn a_handle_needs_an_id_a_header_can_carry() {
        let long = "x".repeat(MAX_TASK_ID + 1);
        for id in [
            json!(null),
            json!(""),
            json!(7),
            json!("a\nb"),
            json!("ü"),
            json!(long),
        ] {
            let result = json!({"resultType": "task", "taskId": id, "status": "working"});
            let error = created_task(&result).expect("a task").expect_err("no id");
            assert!(error.contains("no usable id"), "{error}");
        }
    }

    // ===== the pace =====

    #[test]
    fn a_servers_pace_is_followed_within_reason() {
        for (asked, poll) in [
            (Value::Null, TASK_POLL),
            (json!("fast"), TASK_POLL),
            (json!(-5), TASK_POLL),
            (json!(0), Duration::from_millis(250)),
            (json!(10), Duration::from_millis(250)),
            (json!(750), Duration::from_millis(750)),
            (json!(1500.5), Duration::from_millis(1500)),
            (json!(3_600_000), Duration::from_secs(30)),
        ] {
            let read = parse_task(&task("working", json!({"pollIntervalMs": asked})));
            assert_eq!(read.expect("a task").poll, poll, "{asked}");
        }
    }

    // ===== where it stands =====

    #[test]
    fn a_working_task_says_what_it_is_doing() {
        let read = parse_task(&task("working", json!({"statusMessage": " 3 of\n10 "})));
        let read = read.expect("a task");
        assert_eq!(read.message.as_deref(), Some("3 of 10"));
        assert!(!read.over);
        // An older server's leaves out what it never had.
        let bare = parse_task(&json!({"taskId": "t-1", "status": "working"})).expect("a task");
        assert_eq!((bare.state, bare.message), (McpTaskState::Working, None));
    }

    #[test]
    fn a_task_waits_for_answers_by_key() {
        let read = parse_task(&task(
            "input_required",
            json!({"inputRequests": {
                "name": {"method": "elicitation/create", "params": {"message": "Who?"}},
                "b": {"method": "roots/list"}
            }}),
        ))
        .expect("a task");
        let McpTaskState::InputRequired(requests) = &read.state else {
            panic!("waiting: {:?}", read.state);
        };
        let keys: Vec<&str> = requests
            .iter()
            .map(|request| request.key.as_str())
            .collect();
        assert_eq!(keys, ["name", "b"]);
        assert!(!read.over);
    }

    #[test]
    fn a_finished_task_has_the_calls_result() {
        let done = parse_task(&task(
            "completed",
            json!({"result": {"content": [{"type": "text", "text": "42"}]}}),
        ))
        .expect("a task");
        assert!(done.over);
        let McpTaskState::Completed(outcome) = done.state else {
            panic!("done: {:?}", done.state);
        };
        assert_eq!((outcome.text.as_str(), outcome.ok), ("42", true));
        // The tool's own failure is a result like any other.
        let failed = parse_task(&task(
            "completed",
            json!({"result": {"isError": true, "content": [{"type": "text", "text": "no"}]}}),
        ));
        let McpTaskState::Completed(outcome) = failed.expect("a task").state else {
            panic!("done");
        };
        assert!(!outcome.ok);
        // No result at all is nothing to report as a success.
        let nothing = parse_task(&task("completed", json!({})));
        assert!(matches!(
            nothing.expect("a task").state,
            McpTaskState::Failed(why) if why.contains("no result")
        ));
    }

    #[test]
    fn a_task_that_ended_badly_says_why() {
        for (status, more, why) in [
            (
                "failed",
                json!({"error": {"code": -32603, "message": "out of disk"}, "statusMessage": "x"}),
                "out of disk (code -32603)",
            ),
            ("failed", json!({"statusMessage": "gave up"}), "gave up"),
            ("failed", json!({}), "the server gave no reason"),
            ("cancelled", json!({"statusMessage": "quota"}), "quota"),
            ("cancelled", json!({}), "the server gave no reason"),
        ] {
            let read = parse_task(&task(status, more)).expect("a task");
            assert!(read.over);
            match read.state {
                McpTaskState::Failed(said) => assert_eq!((status, said.as_str()), ("failed", why)),
                McpTaskState::Cancelled(said) => {
                    assert_eq!((status, said.as_str()), ("cancelled", why));
                }
                state => panic!("ended: {state:?}"),
            }
        }
    }

    #[test]
    fn an_answer_that_is_no_task_says_so() {
        for (result, why) in [
            (json!({}), "no usable id"),
            (json!({"taskId": "t-1"}), "no status"),
            (json!({"taskId": "t-1", "status": "paused"}), "paused"),
        ] {
            let error = parse_task(&result).expect_err("no task");
            assert!(error.contains(why), "{error}");
        }
    }

    // ===== the requests =====

    #[test]
    fn answers_go_back_under_their_keys() {
        assert_eq!(task_params("t-1"), json!({"taskId": "t-1"}));
        let answers = json!({"name": {"action": "decline"}});
        assert_eq!(
            task_answers("t-1", answers.as_object().expect("an object")),
            json!({"taskId": "t-1", "inputResponses": {"name": {"action": "decline"}}})
        );
    }
}
