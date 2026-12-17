//! `alter-zero -p` against the **real built binary** with no terminal
//! anywhere (`docs/cli/headless.md`): every stream a pipe, the way a cron job, a
//! CI step or an n8n node runs it — the reported failure was the binary
//! dying on exactly that (`Device not configured`) before it read a prompt.
//!
//! Two backends. The offline demo (`ALTER_ZERO_DUMMY=1`) drives the output
//! formats, the prompt's sources and `--continue`. A stand-in provider on the
//! loopback — a few lines of `std::net` answering Chat Completions — drives
//! what only a real backend has: a shell call the permission mode decides,
//! and the `--max-turns` budget. Hermetic: every run gets its own config
//! home, sessions dir, `HOME` and working directory, and nothing reaches the
//! network beyond the loopback.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use alter_zero::llm::tools::{SHELL_TOOL, display_name};

/// The binary this test run built.
fn bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_alter-zero"))
}

/// A run's private world: config home, sessions, `HOME`, working directory.
struct World {
    root: tempdir::Dir,
}

/// A scratch directory removed with the test — `std` only.
mod tempdir {
    use std::path::{Path, PathBuf};

    pub struct Dir(PathBuf);

    impl Dir {
        pub fn new(tag: &str) -> Self {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos());
            let path = std::env::temp_dir().join(format!(
                "alter-zero-headless-{tag}-{}-{nanos}",
                std::process::id()
            ));
            std::fs::create_dir_all(&path).expect("a scratch dir");
            Self(path)
        }

        pub fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

impl World {
    fn new(tag: &str) -> Self {
        let root = tempdir::Dir::new(tag);
        for dir in ["cfg", "sessions", "home", "skills", "agents", "work"] {
            std::fs::create_dir_all(root.path().join(dir)).expect("a world dir");
        }
        Self { root }
    }

    fn dir(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    fn work(&self) -> PathBuf {
        self.dir("work")
    }

    /// `alter-zero …` in this world, its environment scrubbed of anything
    /// that would reach the developer's own config, a real provider, or a
    /// proxy that cannot see the loopback.
    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(bin());
        command
            .args(args)
            .current_dir(self.work())
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("HOME", self.dir("home"))
            .env("USERPROFILE", self.dir("home"))
            .env("ALTER_ZERO_CONFIG_DIR", self.dir("cfg"))
            .env("ALTER_ZERO_SESSIONS_DIR", self.dir("sessions"))
            .env("ALTER_ZERO_SKILLS_DIR", self.dir("skills"))
            .env("ALTER_ZERO_AGENTS_DIR", self.dir("agents"))
            .env("ALTER_ZERO_HISTORY_FILE", self.dir("history.jsonl"))
            .env("ALTER_ZERO_PROJECT_CONFIG", "0")
            .env("ALTER_ZERO_CHECKPOINTS", "0")
            .env("ALTER_ZERO_TELEMETRY", "0")
            .env("ALTER_ZERO_UPDATE_CHECK", "0")
            .env("ALTER_ZERO_STARTUP_DELAY_MS", "0")
            .env("ALTER_ZERO_CHUNK_DELAY_MS", "0")
            .env("NO_PROXY", "127.0.0.1,localhost");
        #[cfg(unix)]
        command.env("no_proxy", "127.0.0.1,localhost");
        #[cfg(windows)]
        if let Some(root) = std::env::var_os("SystemRoot") {
            command.env("SystemRoot", root);
        }
        command
    }

    /// A run of the offline demo, stdin closed.
    fn demo(&self, args: &[&str]) -> Output {
        self.command(args)
            .env("ALTER_ZERO_DUMMY", "1")
            .stdin(Stdio::null())
            .output()
            .expect("the binary runs")
    }
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).to_string()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).to_string()
}

fn events(out: &Output) -> Vec<serde_json::Value> {
    stdout(out)
        .lines()
        .map(|line| serde_json::from_str(line).unwrap_or_else(|err| panic!("{err}: {line}")))
        .collect()
}

/// The closing sentence every demo reply ends on (`docs/testing/dummy-backend.md`).
const DEMO_HANDOFF: &str = "`/login` signs you in";

// ===== the offline demo: formats, prompts, sessions =====

#[test]
fn text_prints_the_answer_alone_and_nothing_on_stderr() {
    let world = World::new("text");
    let out = world.demo(&["-p", "hello there"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let answer = stdout(&out);
    assert!(answer.contains(DEMO_HANDOFF), "{answer}");
    assert!(
        !answer.contains('\x1b'),
        "no escape ever reaches stdout: {answer:?}"
    );
    // Quiet unless asked: nothing went wrong, so stderr says nothing.
    assert_eq!(stderr(&out), "");
}

#[test]
fn verbose_logs_the_run_to_stderr_and_leaves_stdout_alone() {
    let world = World::new("verbose");
    let quiet = world.demo(&["-p", "hello there"]);
    let out = world.demo(&["-p", "--verbose", "hello there"]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out), stdout(&quiet));
    let log = stderr(&out);
    assert!(log.starts_with("alter-zero "), "{log}");
    assert!(log.contains("● Read(about.py)"), "{log}");
    let shell = if cfg!(windows) {
        "● PowerShell(python about.py)"
    } else {
        "● Bash(python3 about.py)"
    };
    assert!(log.contains(shell), "{log}");
    assert!(log.contains("\nDone in "), "{log}");
    assert!(!log.contains('\x1b'), "nor stderr: {log:?}");
}

#[test]
fn stream_json_is_one_event_per_line_from_session_to_result() {
    let world = World::new("stream");
    let out = world.demo(&["-p", "--output-format", "stream-json", "hello there"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let events = events(&out);
    assert_eq!(events[0]["type"], "session.started");
    let session = events[0]["session_id"].as_str().expect("a session id");
    assert_eq!(events[1]["type"], "item.completed");
    assert_eq!(events[1]["item"]["type"], "user_message");
    assert_eq!(events[1]["item"]["text"], "hello there");
    // Every tool call opens and completes under one id.
    let started: Vec<&str> = events
        .iter()
        .filter(|e| e["type"] == "item.started")
        .map(|e| e["item"]["id"].as_str().unwrap())
        .collect();
    assert!(!started.is_empty(), "{events:?}");
    for id in &started {
        assert!(
            events
                .iter()
                .any(|e| e["type"] == "item.completed" && e["item"]["id"] == *id),
            "{id} never completed"
        );
    }
    let result = events.last().expect("a result");
    assert_eq!(result["type"], "result");
    assert_eq!(result["subtype"], "success");
    assert_eq!(result["session_id"], session);
    assert!(result["result"].as_str().unwrap().contains(DEMO_HANDOFF));
}

#[test]
fn json_prints_one_result_object() {
    let world = World::new("json");
    let out = world.demo(&["-p", "--output-format", "json", "hello there"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let events = events(&out);
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(events[0]["type"], "result");
    assert_eq!(events[0]["is_error"], false);
    assert_eq!(events[0]["permission_denials"], serde_json::json!([]));
}

#[test]
fn a_piped_prompt_needs_no_argument() {
    let world = World::new("stdin");
    let mut child = world
        .command(&["-p", "--output-format", "stream-json"])
        .env("ALTER_ZERO_DUMMY", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the binary runs");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(b"hello there\n")
        .expect("the prompt goes in");
    let out = child.wait_with_output().expect("the run ends");
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(events(&out)[1]["item"]["text"], "hello there");
}

#[test]
fn a_file_on_stdin_rides_beside_the_argument_in_a_tagged_block() {
    let world = World::new("stdinfile");
    let input = world.dir("diff.txt");
    std::fs::write(&input, "+added line\n").expect("the input file");
    let out = world
        .command(&["-p", "--output-format", "stream-json", "Review this"])
        .env("ALTER_ZERO_DUMMY", "1")
        .stdin(std::fs::File::open(&input).expect("the input opens"))
        .output()
        .expect("the binary runs");
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        events(&out)[1]["item"]["text"],
        "Review this\n\n<stdin>\n+added line\n</stdin>"
    );
}

#[test]
#[cfg(unix)]
fn an_open_socket_that_says_nothing_is_left_alone() {
    // n8n's command node: Node starts a command with a socket on its stdin,
    // and a parent that never writes to it or closes it.
    let world = World::new("opensocket");
    let (held_open, theirs) = std::os::unix::net::UnixStream::pair().expect("a socket pair");
    let began = Instant::now();
    let out = world
        .command(&["-p", "--output-format", "json", "hello there"])
        .env("ALTER_ZERO_DUMMY", "1")
        .stdin(Stdio::from(std::os::fd::OwnedFd::from(theirs)))
        .output()
        .expect("the binary runs");
    drop(held_open);
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("stdin said nothing"),
        "{}",
        stderr(&out)
    );
    assert!(began.elapsed() < Duration::from_secs(60));
}

#[test]
fn a_slow_pipe_is_waited_for_and_what_it_sends_is_used() {
    // `slow-command | alter-zero -p "summarize"`: a shell pipe ends when
    // its writer does, so the run waits for it rather than lose its data.
    let world = World::new("slowpipe");
    let mut child = world
        .command(&["-p", "--output-format", "stream-json", "summarize"])
        .env("ALTER_ZERO_DUMMY", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the binary runs");
    let mut pipe = child.stdin.take().expect("the pipe");
    // Silent past the cut a socket would get, then the data, then the end.
    std::thread::sleep(Duration::from_secs(4));
    pipe.write_all(b"LATE_DATA\n").expect("written");
    drop(pipe);
    let out = child.wait_with_output().expect("the run ends");
    assert!(out.status.success(), "{}", stderr(&out));
    let prompt = events(&out)
        .into_iter()
        .find(|event| event["item"]["type"] == "user_message")
        .expect("the prompt's item");
    assert_eq!(
        prompt["item"]["text"],
        "summarize\n\n<stdin>\nLATE_DATA\n</stdin>"
    );
    assert_eq!(stderr(&out), "", "nothing went wrong");
}

#[test]
fn nothing_to_answer_is_a_usage_error() {
    let world = World::new("empty");
    let out = world.demo(&["-p"]);
    assert_eq!(out.status.code(), Some(2), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("the prompt is empty"),
        "{}",
        stderr(&out)
    );
    assert!(stdout(&out).is_empty());
}

#[test]
fn a_headless_flag_without_print_is_a_usage_error() {
    let world = World::new("usage");
    let out = world.demo(&["--output-format", "json", "x"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("needs --print"), "{}", stderr(&out));
}

#[test]
fn continue_sends_the_prompt_into_the_last_run() {
    let world = World::new("continue");
    let first = world.demo(&["-p", "--output-format", "json", "hello there"]);
    assert!(first.status.success(), "{}", stderr(&first));
    let first_id = events(&first)[0]["session_id"].clone();
    let second = world.demo(&["-p", "-c", "--output-format", "json", "hello again"]);
    assert!(second.status.success(), "{}", stderr(&second));
    assert_eq!(events(&second)[0]["session_id"], first_id);
}

#[test]
fn a_conversation_open_in_another_app_is_refused_and_left_alone() {
    // Another alter-zero holds the conversation (docs/sessions/session-lock.md),
    // and a script has no one to press R: the run says so and stops, exit 1,
    // before it reads or writes a line of the file (docs/cli/headless.md).
    let world = World::new("openelsewhere");
    let first = world.demo(&["-p", "--output-format", "json", "hello there"]);
    assert!(first.status.success(), "{}", stderr(&first));
    let id = events(&first)[0]["session_id"]
        .as_str()
        .expect("an id")
        .to_string();
    let mut found = Vec::new();
    let mut dirs = vec![world.dir("sessions")];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).expect("a sessions dir").flatten() {
            if entry.path().is_dir() {
                dirs.push(entry.path());
            } else if entry.file_name().to_string_lossy().starts_with("rollout-") {
                found.push(entry.path());
            }
        }
    }
    let [rollout] = found.as_slice() else {
        panic!("one rollout: {found:?}");
    };
    let before = std::fs::read(rollout).expect("the rollout");
    // The other app: the lock beside the rollout, held as alter-zero holds
    // it. Its name is what two alter-zeros running different builds agree on.
    let name = rollout.file_name().expect("a name").to_string_lossy();
    let other = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(rollout.with_file_name(format!(".{name}.lock")))
        .expect("the lock file");
    other.try_lock().expect("nobody else holds it");
    // Named by the id `--resume` takes, so a script driving several
    // conversations knows which one to wait for.
    let refusal = format!(
        "This conversation is open in another app (session {id}). Close it there and try again."
    );
    for args in [
        &["-p", "-c", "hello again"][..],
        &[
            "-p",
            "--resume",
            &id,
            "--output-format",
            "json",
            "hello again",
        ],
    ] {
        let out = world.demo(args);
        assert_eq!(out.status.code(), Some(1), "{args:?}: {}", stderr(&out));
        assert!(
            stderr(&out).contains(&refusal),
            "{args:?}: {}",
            stderr(&out)
        );
    }
    // `--resume` takes any path to the file, a link with a name of its own
    // included: the id is still the conversation's.
    #[cfg(unix)]
    {
        let link = world.dir("sessions").join("pinned.jsonl");
        std::os::unix::fs::symlink(rollout, &link).expect("a link to the rollout");
        let out = world.demo(&["-p", "--resume", link.to_str().unwrap(), "hello again"]);
        assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
        assert!(stderr(&out).contains(&refusal), "{}", stderr(&out));
        std::fs::remove_file(&link).expect("the link goes");
    }
    assert_eq!(
        std::fs::read(rollout).expect("the rollout"),
        before,
        "left alone"
    );
    // The other app quits, and the conversation is anyone's again.
    drop(other);
    let again = world.demo(&["-p", "-c", "--output-format", "json", "hello again"]);
    assert!(again.status.success(), "{}", stderr(&again));
    assert_eq!(events(&again)[0]["session_id"], id.as_str());
}

#[test]
fn cwd_runs_the_session_in_that_directory() {
    let world = World::new("cwd");
    let elsewhere = world.dir("elsewhere");
    std::fs::create_dir_all(&elsewhere).expect("the other dir");
    let out = world.demo(&[
        "-p",
        "--output-format",
        "stream-json",
        "-C",
        elsewhere.to_str().unwrap(),
        "hello there",
    ]);
    assert!(out.status.success(), "{}", stderr(&out));
    let actual = events(&out)[0]["cwd"].as_str().unwrap().to_string();
    let real = std::fs::canonicalize(&elsewhere).expect("the dir resolves");
    assert_eq!(std::fs::canonicalize(actual).expect("cwd resolves"), real);
}

#[test]
fn no_model_configured_is_refused_rather_than_answered_by_the_demo() {
    let world = World::new("nomodel");
    let out = world
        .command(&["-p", "hello there"])
        .stdin(Stdio::null())
        .output()
        .expect("the binary runs");
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("no model is configured"),
        "{}",
        stderr(&out)
    );
    assert!(stdout(&out).is_empty(), "{}", stdout(&out));
}

#[test]
fn a_run_that_cannot_start_still_hands_a_json_reader_its_result() {
    let world = World::new("notstarted");
    let cases: [(&[&str], &str); 3] = [
        (
            &["-p", "--output-format", "json", "hello"],
            "no model is configured",
        ),
        (
            &["-p", "-c", "--output-format", "stream-json", "hello"],
            "No conversation found to continue",
        ),
        (
            &[
                "-p",
                "--resume",
                "no-such-session",
                "--output-format",
                "json",
                "hello",
            ],
            "No session found for id: no-such-session",
        ),
    ];
    for (args, error) in cases {
        let out = world
            .command(args)
            .stdin(Stdio::null())
            .output()
            .expect("the binary runs");
        assert_eq!(out.status.code(), Some(1), "{args:?}: {}", stderr(&out));
        let lines = events(&out);
        assert_eq!(lines.len(), 1, "{args:?}: {lines:?}");
        let result = &lines[0];
        assert_eq!(result["type"], "result", "{args:?}");
        assert_eq!(result["subtype"], "error_during_execution", "{args:?}");
        assert_eq!(result["is_error"], true, "{args:?}");
        assert!(
            result["error"]
                .as_str()
                .is_some_and(|text| text.contains(error)),
            "{args:?}: {result}"
        );
        // …and why, on stderr, as every failure is.
        assert!(stderr(&out).contains(error), "{args:?}: {}", stderr(&out));
    }
}

// ===== a real backend: permissions and the reply budget =====

/// The command the stand-in's model asks to run: it leaves a marker file,
/// the proof it ran.
const MARKER: &str = "headless-marker";

#[cfg(unix)]
const MAKE_MARKER: &str = "touch headless-marker && echo made";
#[cfg(windows)]
const MAKE_MARKER: &str = "Set-Content headless-marker made; echo made";

#[cfg(unix)]
const SLEEP: &str = "sleep 300";
#[cfg(windows)]
const SLEEP: &str = "Start-Sleep -Seconds 300";

#[cfg(unix)]
const FAIL_AFTER_WORK: &str = "sleep 0.2; echo recorded; exit 3";
#[cfg(windows)]
const FAIL_AFTER_WORK: &str = "Start-Sleep -Milliseconds 200; echo recorded; exit 3";

/// A stand-in Chat Completions provider: its "model" answers a user message
/// with one shell call making the marker, and anything after a tool result
/// with `Done.` It keeps every chat request's body.
struct StandIn {
    base: String,
    chats: Arc<Mutex<Vec<String>>>,
}

impl StandIn {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback port");
        let base = format!("http://{}/v1", listener.local_addr().expect("an address"));
        let chats = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&chats);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { return };
                // A connection of its own: a held reply (`STALL`) must not
                // hold up the lead's next request.
                let log = Arc::clone(&log);
                std::thread::spawn(move || serve(stream, &log));
            }
        });
        Self { base, chats }
    }

    fn chat_requests(&self) -> Vec<String> {
        self.chats.lock().expect("the log").clone()
    }

    /// Point a world's runs at this provider.
    fn configure(&self, world: &World, command: &mut Command) {
        let file = world.dir("providers.toml");
        std::fs::write(
            &file,
            format!(
                "[providers.stub]\nname = \"Stub\"\n\n[providers.stub.kwargs]\napi_base = \"{}\"\n",
                self.base
            ),
        )
        .expect("the providers file");
        command
            .env("ALTER_ZERO_PROVIDERS_FILE", file)
            .env("ALTER_ZERO_PROVIDER", "stub")
            .env("ALTER_ZERO_MODEL", "stub-model")
            .env("STUB_API_KEY", "stand-in");
    }
}

fn serve(mut stream: TcpStream, log: &Mutex<Vec<String>>) {
    let Some((head, body)) = read_request(&mut stream) else {
        return;
    };
    let (kind, reply) = if head.starts_with("GET") {
        (
            "application/json",
            r#"{"object":"list","data":[{"id":"stub-model"}]}"#.to_string(),
        )
    } else {
        let (dropped, grown) = {
            let mut log = log.lock().expect("the log");
            log.push(body.clone());
            (dropped_deltas(&body, &log), grow_reply(&body, &log))
        };
        if let Some(deltas) = dropped {
            drop_mid_reply(&mut stream, deltas);
            return;
        }
        (
            "text/event-stream",
            grown.unwrap_or_else(|| chat_reply(&body)),
        )
    };
    let response = format!(
        "HTTP/1.1 200 OK\r\ncontent-type: {kind}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{reply}",
        reply.len()
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

/// What the stand-in streams of a request's reply before it drops it
/// ([`drop_mid_reply`]), or `None` to answer it whole. It drops the first
/// sending of two requests and answers each when it is sent again: a
/// [`DROP`] prompt's ([`dropped_attempt`]) and the continuation of a
/// [`CUT_SUMMARY`] summary ([`SUMMARY_DRAFT`]). `log` holds every chat
/// request so far, this one included.
fn dropped_deltas(body: &str, log: &[String]) -> Option<Vec<serde_json::Value>> {
    let first = |is: fn(&str) -> bool| is(body) && log.iter().filter(|chat| is(chat)).count() == 1;
    if first(|chat| chat.contains(DROP)) {
        Some(dropped_attempt())
    } else if first(continues_a_cut_summary) {
        Some(vec![serde_json::json!({"content": SUMMARY_DRAFT})])
    } else {
        None
    }
}

/// A reply the stand-in drops: a chunked stream carrying `deltas` — then
/// the connection closes with no terminating chunk, so the body read fails
/// the way a reset or timed-out connection's does.
fn drop_mid_reply(stream: &mut TcpStream, deltas: Vec<serde_json::Value>) {
    let mut response = String::from(
        "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ntransfer-encoding: chunked\r\nconnection: close\r\n\r\n",
    );
    for delta in deltas {
        let data = format!(
            "data: {}\n\n",
            serde_json::json!({"choices": [{"index": 0, "delta": delta}]})
        );
        response.push_str(&format!("{:x}\r\n{data}\r\n", data.len()));
    }
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

/// Whether a chat request is the continuation of a [`CUT_SUMMARY`]
/// summary: a summarization (it offers no tools) whose last message is the
/// note asking for the rest of a reply the output cap cut off.
fn continues_a_cut_summary(body: &str) -> bool {
    if !body.contains(CUT_SUMMARY) {
        return false;
    }
    let request: serde_json::Value = serde_json::from_str(body).expect("a JSON request");
    let offers_tools = request["tools"]
        .as_array()
        .is_some_and(|tools| !tools.is_empty());
    let last = request["messages"]
        .as_array()
        .and_then(|messages| messages.last())
        .map(|message| match &message["content"] {
            serde_json::Value::String(text) => text.clone(),
            serde_json::Value::Array(parts) => parts
                .iter()
                .filter_map(|part| part["text"].as_str())
                .collect(),
            _ => String::new(),
        })
        .unwrap_or_default();
    !offers_tools && last == alter_zero::llm::agent::CUT_OFF_NOTE
}

/// What a prompt says to make the stand-in's model keep reading: each round
/// of the turn calls the shell for [`GROW_WORDS`] words of output, until its
/// request carries the summary ([`STAND_IN_SUMMARY`]) — or [`GROW_ROUNDS`]
/// rounds have run, the bound on a conversation never compacted — and then
/// answers `Done.` (docs/context/background-compaction.md).
const GROW: &str = "HEADLESS_GROW";
const GROW_ROUNDS: usize = 30;
const GROW_WORDS: usize = 5_000;
/// What the stand-in answers every summary request with.
const STAND_IN_SUMMARY: &str = "The user ran a command.";

/// Whether a user message of a logged chat request says `needle` — what a
/// conversation was asked, as opposed to an `agent` call's arguments that
/// quote it.
fn user_says(body: &str, needle: &str) -> bool {
    let request: serde_json::Value = serde_json::from_str(body).expect("a JSON request");
    request["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|message| message["role"] == "user")
        .any(|message| match &message["content"] {
            serde_json::Value::String(text) => text.contains(needle),
            serde_json::Value::Array(parts) => parts
                .iter()
                .filter_map(|part| part["text"].as_str())
                .any(|text| text.contains(needle)),
            _ => false,
        })
}

/// The stand-in model's round in a [`GROW`] conversation, or `None` for any
/// other request. The rounds are counted over every request the stand-in
/// saw, since a compaction takes the earlier ones out of the request. A
/// conversation is a `GROW` one when its user said so — the lead whose
/// [`DELEGATE_GROW`] launched such an agent only quotes it in the call.
fn grow_reply(body: &str, log: &[String]) -> Option<String> {
    if !user_says(body, GROW) || !offers_tools(body) {
        return None;
    }
    let round = log
        .iter()
        .filter(|chat| user_says(chat, GROW) && offers_tools(chat))
        .count();
    let frames = if round <= GROW_ROUNDS && !body.contains(STAND_IN_SUMMARY) {
        #[cfg(unix)]
        let command = format!("echo round {round}; printf 'grow %.0s' $(seq 1 {GROW_WORDS})");
        #[cfg(windows)]
        let command = format!("echo 'round {round}'; [Console]::Write('grow ' * {GROW_WORDS})");
        vec![
            serde_json::json!({"choices": [{"delta": {"tool_calls": [{
                "index": 0, "id": format!("call_{round}"), "type": "function",
                "function": {
                    "name": SHELL_TOOL,
                    "arguments": serde_json::json!({"command": command}).to_string(),
                },
            }]}}]}),
            serde_json::json!({"choices": [{"delta": {}, "finish_reason": "tool_calls"}]}),
        ]
    } else {
        vec![
            serde_json::json!({"choices": [{"delta": {"content": "Done."}}]}),
            serde_json::json!({"choices": [{"delta": {}, "finish_reason": "stop"}]}),
        ]
    };
    let mut sse: String = frames
        .iter()
        .map(|frame| format!("data: {frame}\n\n"))
        .collect();
    sse.push_str("data: [DONE]\n\n");
    Some(sse)
}

/// What a prompt says to make the stand-in delegate, or start a command
/// that outlives the run — words no notice the app writes can contain.
/// Beside `DELEGATE`, `STALL` gives the subagent a task the stand-in never
/// answers in time: an agent that never finishes.
const DELEGATE: &str = "HEADLESS_DELEGATE";
/// Read a two-line file without specifying a limit.
const READ_FILE: &str = "HEADLESS_READ_FILE";
/// What a prompt says to make the stand-in delegate a [`GROW`] task: a
/// subagent that reads its way past its own start line.
const DELEGATE_GROW: &str = "HEADLESS_DELEGATE_GROW";
const OUTLIVE: &str = "HEADLESS_OUTLIVE";
const STALL: &str = "HEADLESS_STALL";
/// What a prompt says to make the stand-in run a command that fails, and
/// report usage on every reply of that conversation — what the rollout's
/// `tool` and `usage` lines record (docs/sessions/rollout-records.md).
const RECORD: &str = "HEADLESS_RECORD";
/// What a prompt says to make the stand-in's first reply die under it:
/// [`dropped_attempt`] is streamed, then the connection closes mid-body
/// ([`drop_mid_reply`]). The request sent again is answered whole with
/// [`RETRIED_REPLY`] (docs/llm/offline.md *A connection lost mid-reply*).
const DROP: &str = "HEADLESS_DROP";

/// What the stand-in's first reply to a [`DROP`] prompt streams before its
/// connection dies, one delta each: a thought, a finished line, a second
/// thought and the start of another line. With the thinking display on, the
/// second thought finalises the line before it into the history, so by the
/// time it fails the attempt has recorded a reply and two thoughts, and the
/// retry withdraws all of them. Every piece says `draft one`, which nothing
/// else the stand-in or the app writes does ([`has_dropped_text`]).
fn dropped_attempt() -> Vec<serde_json::Value> {
    vec![
        serde_json::json!({"role": "assistant", "reasoning_content": "Pondering draft one."}),
        serde_json::json!({"content": "Draft one: the parser reads tokens.\n"}),
        serde_json::json!({"reasoning_content": "Reconsidering draft one."}),
        serde_json::json!({"content": "Draft one: and then"}),
    ]
}

/// Whether `text` carries anything of [`dropped_attempt`].
fn has_dropped_text(text: &str) -> bool {
    text.to_lowercase().contains("draft one")
}

/// The whole reply the retried request streams.
const RETRIED_REPLY: &str = "Second attempt: the whole reply streams once.";
/// What a conversation says to make its summary stop at the output cap:
/// the summarization answers [`SUMMARY_HEAD`] with a `length` finish, and
/// the continuation request that follows (docs/llm/unfinished-replies.md) is
/// dropped once, after [`SUMMARY_DRAFT`], then answered with
/// [`SUMMARY_TAIL`].
const CUT_SUMMARY: &str = "HEADLESS_CUT_SUMMARY";
/// The summary's first round, cut off at the output cap.
const SUMMARY_HEAD: &str = "The user ran a command that failed. ";
/// What the continuation's dropped attempt streamed.
const SUMMARY_DRAFT: &str = "It exited wi";
/// The continuation that got through.
const SUMMARY_TAIL: &str = "It exited with code 3.";

/// The stand-in model's turn. After a tool result it answers `Done.`; to a
/// user message it makes one call, chosen by what the message says:
/// [`DELEGATE`] launches a background subagent with the task, [`OUTLIVE`]
/// starts a command that outlives the run, anything else makes the marker.
fn chat_reply(body: &str) -> String {
    let request: serde_json::Value = serde_json::from_str(body).expect("a JSON request");
    let last = request["messages"]
        .as_array()
        .and_then(|messages| messages.last())
        .cloned()
        .unwrap_or_default();
    let said = last["content"].to_string();
    // The stalled subagent's task: answered long after any run waits for it.
    if last["role"] == "user" && said.contains(STALL) && !said.contains(DELEGATE) {
        std::thread::sleep(Duration::from_secs(30));
    }
    let call_as = |id: &str, name: &str, arguments: serde_json::Value| {
        vec![
            serde_json::json!({"choices": [{"delta": {"tool_calls": [{
                "index": 0, "id": id, "type": "function",
                "function": {"name": name, "arguments": arguments.to_string()},
            }]}}]}),
            serde_json::json!({"choices": [{"delta": {}, "finish_reason": "tool_calls"}]}),
        ]
    };
    let call = |name: &str, arguments: serde_json::Value| call_as("call_1", name, arguments);
    // A request offering no tools is a `/compact` summarization: it is
    // answered in text, never with a call it could not make.
    let offers_tools = request["tools"]
        .as_array()
        .is_some_and(|tools| !tools.is_empty());
    let frames = if continues_a_cut_summary(body) {
        vec![
            serde_json::json!({"choices": [{"delta": {"content": SUMMARY_TAIL}}]}),
            serde_json::json!({"choices": [{"delta": {}, "finish_reason": "stop"}]}),
        ]
    } else if !offers_tools && body.contains(CUT_SUMMARY) {
        // The summary's first round stops at the output cap.
        vec![
            serde_json::json!({"choices": [{"delta": {"content": SUMMARY_HEAD}}]}),
            serde_json::json!({"choices": [{"delta": {}, "finish_reason": "length"}]}),
        ]
    } else if !offers_tools {
        vec![
            serde_json::json!({"choices": [{"delta": {"content": STAND_IN_SUMMARY}}]}),
            serde_json::json!({"choices": [{"delta": {}, "finish_reason": "stop"}]}),
        ]
    } else if user_says(body, SEARCH) {
        // A deferred tool loaded by name, then called through the bridge
        // (docs/tools/tool-search.md); each round answers the one before.
        let answered = request["messages"].as_array().map_or(0, |messages| {
            messages.iter().filter(|m| m["role"] == "tool").count()
        });
        match answered {
            0 => call_as(
                "call_search",
                "toolsearch",
                serde_json::json!({"query": format!("select:{LOOKUP}")}),
            ),
            1 => call_as(
                "call_bridge",
                "toolcall",
                serde_json::json!({"name": LOOKUP, "arguments": {"key": "k7"}}),
            ),
            _ => vec![
                serde_json::json!({"choices": [{"delta": {"content": "Done."}}]}),
                serde_json::json!({"choices": [{"delta": {}, "finish_reason": "stop"}]}),
            ],
        }
    } else if said.contains(GENERATED_NOTE)
        && body.contains(EDIT_NEWEST)
        && body.matches(GENERATED_NOTE).count() == 1
    {
        // The picture just made, edited by count: the newest image the
        // conversation holds (docs/tools/imagegen.md).
        vec![
            serde_json::json!({"choices": [{"delta": {"tool_calls": [{
                "index": 0, "id": "call_2", "type": "function",
                "function": {"name": "imagegen", "arguments": serde_json::json!(
                    {"prompt": "add a hat", "num_last_images_to_include": 1}
                ).to_string()},
            }]}}]}),
            serde_json::json!({"choices": [{"delta": {}, "finish_reason": "tool_calls"}]}),
        ]
    } else if last["role"] == "tool" || said.contains(GENERATED_NOTE) {
        // A round that ends on a generated picture's attachment ends on a
        // user message, the picture itself (docs/tools/imagegen.md).
        vec![
            serde_json::json!({"choices": [{"delta": {"content": "Done."}}]}),
            serde_json::json!({"choices": [{"delta": {}, "finish_reason": "stop"}]}),
        ]
    } else if said.contains(DROP) {
        // The request sent again after the dropped reply: answered whole.
        vec![
            serde_json::json!({"choices": [{"delta": {"content": RETRIED_REPLY}}]}),
            serde_json::json!({"choices": [{"delta": {}, "finish_reason": "stop"}]}),
        ]
    } else if said.contains(DRAW) {
        call("imagegen", serde_json::json!({"prompt": "a fox mascot"}))
    } else if said.contains(DELEGATE) && (said.contains(WEB_FETCH) || said.contains(READ_FILE)) {
        let task = if said.contains(READ_FILE) {
            READ_FILE
        } else {
            WEB_FETCH
        };
        call(
            "agent",
            serde_json::json!({
                "description": "Check the page",
                "prompt": task,
                "subagent_type": "general-purpose",
                "run_in_background": if task == READ_FILE { None } else { Some(false) },
            }),
        )
    } else if said.contains(READ_FILE) {
        call("read", serde_json::json!({"file_path": "page.txt"}))
    } else if said.contains(WEB_SEARCH) {
        call("websearch", serde_json::json!({"query": "Rust docs"}))
    } else if said.contains(WEB_FETCH) {
        call(
            "webfetch",
            serde_json::json!({"urls": ["https://example.org/"]}),
        )
    } else if said.contains(DELEGATE) && said.contains(AGENT_SEARCHES) {
        // The search handed to a fresh subagent, waited for: it loads and
        // calls the tool from its own catalog (docs/tools/tool-search.md).
        call(
            "agent",
            serde_json::json!({
                "description": "Look a record up",
                "prompt": format!("{SEARCH} load the lookup and call it"),
                "subagent_type": "general-purpose",
                "run_in_background": false,
            }),
        )
    } else if said.contains(DELEGATE) && said.contains(AGENT_DRAWS) {
        // The drawing handed to a subagent, waited for: it draws, then edits
        // its own picture by count.
        call(
            "agent",
            serde_json::json!({
                "description": "Draw a fox",
                "prompt": format!("{DRAW} {EDIT_NEWEST} draw a fox, then give it a hat"),
                "subagent_type": "general-purpose",
                "run_in_background": false,
            }),
        )
    } else if said.contains(DELEGATE) {
        let task = if said.contains(STALL) {
            format!("{STALL} make the marker")
        } else if said.contains(DELEGATE_GROW) {
            format!("{GROW} read the logs")
        } else if said.contains(RECORD) {
            // A recorded conversation's subagent is recorded too.
            format!("{RECORD} make the marker")
        } else {
            "make the marker".to_string()
        };
        call(
            "agent",
            serde_json::json!({
                "description": "Make the marker",
                "prompt": task,
                "subagent_type": "general-purpose",
                "run_in_background": true,
            }),
        )
    } else if said.contains(OUTLIVE) {
        call(SHELL_TOOL, serde_json::json!({"command": SLEEP, "wait": 0}))
    } else if said.contains(RECORD) {
        call(SHELL_TOOL, serde_json::json!({"command": FAIL_AFTER_WORK}))
    } else {
        call(
            SHELL_TOOL,
            serde_json::json!({
                "command": MAKE_MARKER,
                "description": "Make the marker",
            }),
        )
    };
    let mut sse: String = frames
        .iter()
        .map(|frame| format!("data: {frame}\n\n"))
        .collect();
    // A recorded conversation's every reply ends on its usage frame — the
    // one that read the tool result told apart by its counts.
    if body.contains(RECORD) {
        let usage = if last["role"] == "tool" {
            serde_json::json!({"prompt_tokens": 2400, "completion_tokens": 12,
                "prompt_tokens_details": {"cached_tokens": 2000}})
        } else {
            serde_json::json!({"prompt_tokens": 1800, "completion_tokens": 40,
                "completion_tokens_details": {"reasoning_tokens": 16}})
        };
        let frame = serde_json::json!({"choices": [], "usage": usage});
        sse.push_str(&format!("data: {frame}\n\n"));
    }
    sse.push_str("data: [DONE]\n\n");
    sse
}

/// One request: its head and its sized body. `None` for a connection that
/// closed without one.
fn read_request(stream: &mut TcpStream) -> Option<(String, String)> {
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 8192];
    let header_end = loop {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        bytes.extend_from_slice(&chunk[..n]);
        if let Some(end) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
            break end + 4;
        }
    };
    let head = String::from_utf8_lossy(&bytes[..header_end]).to_string();
    let length: usize = head
        .to_ascii_lowercase()
        .lines()
        .find_map(|line| line.strip_prefix("content-length:"))
        .and_then(|value| value.trim().parse().ok())
        .unwrap_or(0);
    while bytes.len() < header_end + length {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        bytes.extend_from_slice(&chunk[..n]);
    }
    let body = String::from_utf8_lossy(&bytes[header_end..]).to_string();
    Some((head, body))
}

/// A headless run against the stand-in, stdin closed.
fn real_run(world: &World, stand_in: &StandIn, args: &[&str]) -> Output {
    let mut command = world.command(args);
    stand_in.configure(world, &mut command);
    command
        .stdin(Stdio::null())
        .output()
        .expect("the binary runs")
}

fn marker_made(world: &World) -> bool {
    Path::new(&world.work()).join(MARKER).exists()
}

#[test]
fn no_home_does_not_read_credentials_from_the_working_directory() {
    let world = World::new("nohome");
    let stand_in = StandIn::start();
    let mut command = world.command(&["-p", "hello there"]);
    stand_in.configure(&world, &mut command);
    std::fs::write(world.work().join(".env"), "STUB_API_KEY=project-value\n").unwrap();
    let out = command
        .env_remove("STUB_API_KEY")
        .env_remove("ALTER_ZERO_CONFIG_DIR")
        .env_remove("HOME")
        .env_remove("USERPROFILE")
        .env("ALTER_ZERO_TOOLS", "0")
        .stdin(Stdio::null())
        .output()
        .expect("the binary runs");
    assert_eq!(out.status.code(), Some(1), "{}", stdout(&out));
    assert!(
        stderr(&out).contains("no model is configured"),
        "{}",
        stderr(&out)
    );
    assert!(stand_in.chat_requests().is_empty());
}

#[cfg(windows)]
#[test]
fn windows_uses_userprofile_not_home_for_credentials() {
    let world = World::new("userprofile");
    let stand_in = StandIn::start();
    let mut command = world.command(&["-p", "hello there"]);
    stand_in.configure(&world, &mut command);
    let profile = world.dir("profile");
    let config = profile.join(".alter-zero");
    std::fs::create_dir_all(&config).unwrap();
    std::fs::write(config.join(".env"), "STUB_API_KEY=profile-value\n").unwrap();
    let out = command
        .env_remove("STUB_API_KEY")
        .env_remove("ALTER_ZERO_CONFIG_DIR")
        .env("USERPROFILE", &profile)
        .env("ALTER_ZERO_TOOLS", "0")
        .stdin(Stdio::null())
        .output()
        .expect("the binary runs");
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stand_in.chat_requests().len(), 1);
}

#[test]
fn a_call_that_needs_approval_is_refused_and_the_model_is_told() {
    let world = World::new("manual");
    let stand_in = StandIn::start();
    let out = real_run(
        &world,
        &stand_in,
        &[
            "-p",
            "--permission-mode",
            "manual",
            "--output-format",
            "json",
            "make it",
        ],
    );
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(!marker_made(&world), "the refused command never ran");
    let result = &events(&out)[0];
    assert_eq!(result["result"], "Done.");
    assert_eq!(result["num_turns"], 2);
    // Claude Code's entry: the tool as the model called it, and its input.
    let denial = &result["permission_denials"][0];
    assert_eq!(denial["tool_name"], SHELL_TOOL);
    assert_eq!(denial["tool_use_id"], "call_1");
    assert_eq!(denial["tool_input"]["command"], MAKE_MARKER);
    // The model read why, in the tool result of its second request.
    let chats = stand_in.chat_requests();
    assert_eq!(chats.len(), 2, "{chats:?}");
    assert!(chats[1].contains("non-interactive"), "{}", chats[1]);
    // …and it is said on stderr, beside the flag that decides it.
    assert!(stderr(&out).contains("needed approval"), "{}", stderr(&out));
    // AskUserQuestion is never offered to a run nobody can answer.
    assert!(!chats[0].contains("askuserquestion"), "{}", chats[0]);
}

#[test]
fn lead_and_subagent_share_the_read_default_and_replay_the_original_call() {
    for (prompt, reply) in [
        (READ_FILE.to_string(), 1),
        (format!("{DELEGATE} {READ_FILE}"), 2),
    ] {
        let world = World::new("read-default");
        std::fs::write(
            world.dir("cfg/tools.toml"),
            "[read]\nmax_lines = 1\n[agent]\nrun_in_background = false\n",
        )
        .unwrap();
        std::fs::write(world.work().join("page.txt"), "first\nsecond\n").unwrap();
        let chat = StandIn::start();
        let out = real_run(
            &world,
            &chat,
            &["-p", "--permission-mode", "manual", &prompt],
        );
        assert!(out.status.success(), "{}", stderr(&out));
        let chats = chat.chat_requests();
        let messages = wire_messages(&chats[reply]);
        let [.., replay, result] = messages.as_slice() else {
            panic!("missing read call or result for {prompt}");
        };
        assert_eq!(result["role"], "tool");
        assert_eq!(result["content"], "1 first", "{prompt}");
        let call = &replay["tool_calls"][0]["function"];
        assert_eq!(call["name"], "read");
        assert_eq!(call["arguments"], r#"{"file_path":"page.txt"}"#);
        if reply == 1 {
            let lines = rollout(&world);
            let read = lines
                .iter()
                .find(|line| line["type"] == "tool")
                .expect("recorded read");
            assert_eq!(
                read["payload"]["arguments"], call["arguments"],
                "replay on later turns"
            );
        }
    }
}

#[test]
fn master_mode_runs_the_call_and_reports_success() {
    let world = World::new("master");
    let stand_in = StandIn::start();
    let out = real_run(
        &world,
        &stand_in,
        &["-p", "--verbose", "--permission-mode", "master", "make it"],
    );
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(marker_made(&world), "the command ran");
    assert_eq!(stdout(&out), "Done.\n");
    assert!(
        stderr(&out).contains(&format!("● {}({MAKE_MARKER})", display_name(SHELL_TOOL))),
        "{}",
        stderr(&out)
    );
}

#[test]
fn max_turns_stops_before_the_reply_it_cannot_pay_for() {
    let world = World::new("maxturns");
    let stand_in = StandIn::start();
    let out = real_run(
        &world,
        &stand_in,
        &[
            "-p",
            "--permission-mode",
            "master",
            "--max-turns",
            "1",
            "--output-format",
            "json",
            "make it",
        ],
    );
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    let result = &events(&out)[0];
    assert_eq!(result["subtype"], "error_max_turns");
    assert_eq!(result["is_error"], true);
    assert_eq!(result["num_turns"], 1);
    assert_eq!(result["result"], "");
    assert!(
        result["error"].as_str().unwrap().contains("--max-turns"),
        "{result}"
    );
    assert_eq!(
        stand_in.chat_requests().len(),
        1,
        "the second reply was never asked for"
    );
}

#[test]
fn the_system_prompt_tells_the_model_it_runs_headless() {
    let world = World::new("prompt");
    let stand_in = StandIn::start();
    let out = real_run(
        &world,
        &stand_in,
        &["-p", "--permission-mode", "master", "make it"],
    );
    assert!(out.status.success(), "{}", stderr(&out));
    let chats = stand_in.chat_requests();
    assert!(chats[0].contains("## Headless"), "{}", chats[0]);
}

// ===== a connection lost mid-reply (docs/llm/offline.md) =====

/// A reply whose connection dies under it is sent again, and the run
/// reports the reply the retry streamed — never the dropped attempt's draft
/// glued to it — in every format, quiet or logged, and in the rollout a
/// `--continue` reads back (docs/cli/headless.md *Output*: nothing is printed
/// that the session later takes back). The attempt has recorded a reply and
/// two thoughts by the time it fails ([`dropped_attempt`]), so the
/// `stream-json` runs also prove that its items wait for the settled history.
#[test]
fn a_reply_whose_connection_drops_reports_only_what_the_retry_streamed() {
    for format in ["text", "json", "stream-json"] {
        for verbose in [false, true] {
            let run = format!("{format}{}", if verbose { " --verbose" } else { "" });
            let world = World::new("dropped");
            let stand_in = StandIn::start();
            let prompt = format!("{DROP} explain the parser");
            let mut args = vec!["-p", "--output-format", format, prompt.as_str()];
            if verbose {
                args.insert(1, "--verbose");
            }
            let mut command = world.command(&args);
            stand_in.configure(&world, &mut command);
            // The thinking display on: a thought that leaked would be an
            // item of its own.
            let out = command
                .env("ALTER_ZERO_SHOW_THINKING", "1")
                .stdin(Stdio::null())
                .output()
                .expect("the binary runs");
            assert!(out.status.success(), "{run}: {}", stderr(&out));
            assert_eq!(stand_in.chat_requests().len(), 2, "{run}: sent again once");
            let (printed, log) = (stdout(&out), stderr(&out));
            assert!(!has_dropped_text(&printed), "{run}: {printed}");
            assert!(!has_dropped_text(&log), "{run}: {log}");
            // A retry that worked needs nothing from anyone: the step log's
            // news, and quiet otherwise.
            if verbose {
                assert!(log.contains("retrying (1/3)"), "{run}: {log}");
            } else {
                assert_eq!(log, "", "{run}");
            }
            if format == "text" {
                assert_eq!(printed, format!("{RETRIED_REPLY}\n"), "{run}");
            } else {
                let events = events(&out);
                let result = events.last().expect("a result");
                assert_eq!(result["subtype"], "success", "{run}: {result}");
                assert_eq!(result["is_error"], false, "{run}: {result}");
                assert_eq!(result["result"], RETRIED_REPLY, "{run}: {result}");
                if format == "stream-json" {
                    let items: Vec<&serde_json::Value> = events
                        .iter()
                        .filter(|event| event["type"] == "item.completed")
                        .map(|event| &event["item"])
                        .collect();
                    let kinds: Vec<&str> = items
                        .iter()
                        .filter_map(|item| item["type"].as_str())
                        .collect();
                    assert_eq!(kinds, ["user_message", "agent_message"], "{run}: {items:?}");
                    assert_eq!(items[1]["text"], RETRIED_REPLY, "{run}");
                }
            }
            let recorded: String = rollout(&world)
                .iter()
                .map(serde_json::Value::to_string)
                .collect();
            assert!(!has_dropped_text(&recorded), "{run}: {recorded}");
            assert_eq!(
                recorded.matches(RETRIED_REPLY).count(),
                1,
                "{run}: {recorded}"
            );
        }
    }
}

/// A summary the output cap cut off goes on in another round
/// (docs/llm/unfinished-replies.md). A connection lost in that round takes back
/// what its own attempt streamed and nothing the round before it wrote, so
/// every compaction keeps the whole summary — the one a turn makes as it runs
/// and the one a `-c` run starts before its prompt
/// (docs/context/background-compaction.md).
#[test]
fn a_retry_in_a_summarys_second_round_keeps_its_first() {
    let world = World::new("cut-summary");
    let stand_in = StandIn::start();
    let run = |args: &[&str]| {
        let mut command = world.command(args);
        stand_in.configure(&world, &mut command);
        command
            .env("ALTER_ZERO_CONTEXT_WINDOW", "2000")
            .stdin(Stdio::null())
            .output()
            .expect("the binary runs")
    };
    let first = run(&[
        "-p",
        "--permission-mode",
        "master",
        &format!("{RECORD} {CUT_SUMMARY} run it"),
    ]);
    assert!(first.status.success(), "{}", stderr(&first));
    let second = run(&[
        "-p",
        "-c",
        "--permission-mode",
        "master",
        &format!("{RECORD} again"),
    ]);
    assert!(second.status.success(), "{}", stderr(&second));
    let lines = rollout(&world);
    let summaries: Vec<&str> = lines
        .iter()
        .filter(|line| line["type"] == "compaction")
        .map(|line| line["payload"]["summary"].as_str().expect("a summary"))
        .collect();
    assert!(
        !summaries.is_empty(),
        "the conversation compacted: {lines:#?}"
    );
    // One continuation per summary, and the first of them dropped and sent
    // again.
    let continuations = stand_in
        .chat_requests()
        .iter()
        .filter(|chat| continues_a_cut_summary(chat))
        .count();
    assert_eq!(
        continuations,
        summaries.len() + 1,
        "the continuation was dropped, then sent again"
    );
    for summary in summaries {
        assert_eq!(summary, format!("{SUMMARY_HEAD}{SUMMARY_TAIL}"));
    }
}

/// Whether a logged chat request offers the model any tools — a summary
/// request never does.
fn offers_tools(body: &str) -> bool {
    let request: serde_json::Value = serde_json::from_str(body).expect("a JSON request");
    request["tools"]
        .as_array()
        .is_some_and(|tools| !tools.is_empty())
}

/// A chat request's messages as the wire carried them, minus the cache
/// breakpoints a request marks on whichever messages are newest.
fn wire_messages(body: &str) -> Vec<serde_json::Value> {
    fn strip(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::Object(map) => {
                map.remove("cache_control");
                map.values_mut().for_each(strip);
            }
            serde_json::Value::Array(items) => items.iter_mut().for_each(strip),
            _ => {}
        }
    }
    let mut request: serde_json::Value = serde_json::from_str(body).expect("a JSON request");
    strip(&mut request);
    request["messages"].as_array().cloned().unwrap_or_default()
}

/// A turn that reads its way past the start line gets a summary written
/// beside it and swapped in at a round top, the rounds since the summary
/// started kept as they were and no round waiting on it — and the next turn
/// opens on the very request the swap built, the marker's derivation
/// rebuilding it message for message (docs/context/background-compaction.md).
#[test]
fn a_long_turn_is_compacted_in_the_background_as_it_runs() {
    let world = World::new("background-compaction");
    let stand_in = StandIn::start();
    let run = |args: &[&str]| {
        let mut command = world.command(args);
        stand_in.configure(&world, &mut command);
        command
            .env("ALTER_ZERO_CONTEXT_WINDOW", "60000")
            .stdin(Stdio::null())
            .output()
            .expect("the binary runs")
    };
    let first = run(&[
        "-p",
        "--permission-mode",
        "master",
        &format!("{GROW} read the logs"),
    ]);
    assert!(first.status.success(), "{}", stderr(&first));
    assert!(stdout(&first).contains("Done."), "{}", stdout(&first));
    let chats = stand_in.chat_requests();
    let shape: Vec<&str> = chats
        .iter()
        .map(
            |chat| match (offers_tools(chat), chat.contains(STAND_IN_SUMMARY)) {
                (false, _) => "summary",
                (true, false) => "round",
                (true, true) => "swapped",
            },
        )
        .collect();
    // One summary, written while the rounds went on: rounds ran after it was
    // asked for and before it was swapped in, and the first request that
    // carries it is the one that ended the turn.
    let summary = shape
        .iter()
        .position(|kind| *kind == "summary")
        .unwrap_or_else(|| panic!("no summary was written: {shape:?}"));
    assert_eq!(
        shape.iter().filter(|kind| **kind == "summary").count(),
        1,
        "{shape:?}"
    );
    assert_eq!(shape.last(), Some(&"swapped"), "{shape:?}");
    assert!(
        shape[summary..].contains(&"round"),
        "the agent went on while it was written: {shape:?}"
    );
    let turns: Vec<&String> = chats.iter().filter(|chat| offers_tools(chat)).collect();
    let last = wire_messages(turns.last().expect("a swapped request"));
    assert_eq!(last[0]["role"], "system");
    assert!(
        last.iter()
            .any(|message| message["content"].to_string().contains(STAND_IN_SUMMARY)),
        "{last:#?}"
    );
    let bridge = last
        .iter()
        .position(|message| message["content"].to_string().contains(STAND_IN_SUMMARY))
        .expect("the summary bridge");
    assert!(
        last[bridge..]
            .iter()
            .any(|message| message["role"] == "tool"),
        "the rounds since the summary started stay: {last:#?}"
    );
    let records = rollout(&world);
    let marker = records
        .iter()
        .find(|record| record["type"] == "compaction")
        .unwrap_or_else(|| panic!("no compaction recorded: {records:#?}"));
    assert_eq!(marker["payload"]["background"], true, "{marker}");
    assert!(
        marker["payload"]["kept"]
            .as_u64()
            .is_some_and(|kept| kept > 0),
        "{marker}"
    );
    // The next turn re-sends what the swap built, then the reply and the new
    // message.
    let second = run(&["-p", "-c", "--permission-mode", "master", "and now?"]);
    assert!(second.status.success(), "{}", stderr(&second));
    let chats = stand_in.chat_requests();
    let next = chats[shape.len()..]
        .iter()
        .find(|chat| offers_tools(chat))
        .expect("the next turn's request");
    let next = wire_messages(next);
    assert!(next.len() > last.len(), "{next:#?}");
    // The system prompt names this process's scratchpad, so it is the one
    // message that differs between two runs whatever compaction does.
    let excerpt =
        |value: &serde_json::Value| value.to_string().chars().take(600).collect::<String>();
    for (index, (was, now)) in last.iter().zip(&next).enumerate().skip(1) {
        assert!(
            was == now,
            "message {index} differs:\n{}\n---\n{}",
            excerpt(was),
            excerpt(now)
        );
    }
    assert_eq!(next[last.len()]["role"], "assistant");
}

/// A subagent that reads its way past its start line gets a summary of its
/// own list written beside it and spliced in at its ceiling, the rounds
/// since the summary started kept as they were — and finishes, its answer
/// reaching the lead (docs/context/background-compaction.md *Subagents*).
#[test]
fn a_subagent_that_outgrows_its_window_compacts_and_finishes() {
    let world = World::new("agent-compaction");
    let stand_in = StandIn::start();
    let mut command = world.command(&[
        "-p",
        "--permission-mode",
        "master",
        "--output-format",
        "stream-json",
        &format!("{DELEGATE_GROW} port it"),
    ]);
    stand_in.configure(&world, &mut command);
    let out = command
        .env("ALTER_ZERO_CONTEXT_WINDOW", "60000")
        .stdin(Stdio::null())
        .output()
        .expect("the binary runs");
    assert!(out.status.success(), "{}", stderr(&out));
    let chats = stand_in.chat_requests();
    let agent: Vec<&String> = chats.iter().filter(|chat| user_says(chat, GROW)).collect();
    let shape: Vec<&str> = agent
        .iter()
        .map(
            |chat| match (offers_tools(chat), chat.contains(STAND_IN_SUMMARY)) {
                (false, _) => "summary",
                (true, false) => "round",
                (true, true) => "swapped",
            },
        )
        .collect();
    let summary = shape
        .iter()
        .position(|kind| *kind == "summary")
        .unwrap_or_else(|| panic!("the agent wrote no summary: {shape:?}"));
    assert_eq!(
        shape.iter().filter(|kind| **kind == "summary").count(),
        1,
        "{shape:?}"
    );
    assert!(
        shape[summary..].contains(&"round"),
        "the agent went on while it was written: {shape:?}"
    );
    assert_eq!(shape.last(), Some(&"swapped"), "{shape:?}");
    // The summarizer read the agent's conversation alone.
    let written = agent[summary];
    assert_eq!(
        system_text(written).trim(),
        alter_zero::context::COMPACT_SYSTEM_PROMPT.trim()
    );
    assert!(!written.contains("system-reminder"), "{written}");
    // The swapped request: the agent's own system prompt, its task, the
    // bridge, then the rounds since the summary started, verbatim.
    let last = wire_messages(agent.last().expect("the swapped request"));
    assert_eq!(last[0]["role"], "system");
    assert_ne!(
        system_text(agent.last().expect("swapped")).trim(),
        alter_zero::context::COMPACT_SYSTEM_PROMPT.trim(),
        "the agent's own system prompt, not the summarizer's"
    );
    let bridge = last
        .iter()
        .position(|message| message["content"].to_string().contains(STAND_IN_SUMMARY))
        .expect("the summary bridge");
    assert!(
        last[..bridge]
            .iter()
            .any(|message| message["role"] == "user"
                && message["content"].to_string().contains(GROW)),
        "the task is kept ahead of the bridge: {last:#?}"
    );
    assert!(
        last[bridge..]
            .iter()
            .any(|message| message["role"] == "tool"),
        "the rounds since the summary started stay: {last:#?}"
    );
    // The lead heard the agent's answer and answered on it.
    let events = events(&out);
    let result = events.last().expect("a result");
    assert_eq!(result["subtype"], "success", "{events:?}");
}

// ===== the system prompt flags (docs/context/system-prompt.md) =====

/// The system message's text of a logged chat request — its `content` a
/// string, or an array of text parts.
fn system_text(body: &str) -> String {
    let request: serde_json::Value = serde_json::from_str(body).expect("a JSON request");
    let system = request["messages"]
        .as_array()
        .and_then(|messages| messages.iter().find(|m| m["role"] == "system"))
        .unwrap_or_else(|| panic!("no system message: {body}"));
    match &system["content"] {
        serde_json::Value::String(text) => text.clone(),
        serde_json::Value::Array(parts) => parts
            .iter()
            .filter_map(|part| part["text"].as_str())
            .collect(),
        other => panic!("a system content of {other}"),
    }
}

/// Where `needle` sits in `text`, which must contain it.
fn at(text: &str, needle: &str) -> usize {
    text.find(needle)
        .unwrap_or_else(|| panic!("{needle:?} is missing from:\n{text}"))
}

/// The first chat request's system text, after a run that succeeded.
fn first_system_text(out: &Output, stand_in: &StandIn) -> String {
    assert!(out.status.success(), "{}", stderr(out));
    let chats = stand_in.chat_requests();
    system_text(chats.first().expect("a chat request"))
}

#[test]
fn appended_text_sits_between_the_persona_and_the_environment() {
    let world = World::new("sysappend");
    let stand_in = StandIn::start();
    let out = real_run(
        &world,
        &stand_in,
        &[
            "-p",
            "--permission-mode",
            "master",
            "--append-system-prompt",
            "APPENDED_MARKER rules",
            "make it",
        ],
    );
    let text = first_system_text(&out, &stand_in);
    let persona = at(&text, "You are Alter Zero");
    let appended = at(&text, "APPENDED_MARKER rules");
    let environment = at(&text, "## Environment");
    let headless = at(&text, "## Headless");
    assert!(
        persona < appended && appended < environment && environment < headless,
        "{text}"
    );
}

#[test]
fn a_replaced_persona_keeps_the_blocks_after_it() {
    let world = World::new("sysreplace");
    let stand_in = StandIn::start();
    let out = real_run(
        &world,
        &stand_in,
        &[
            "-p",
            "--permission-mode",
            "master",
            "--system-prompt",
            "REPLACED_MARKER persona",
            "make it",
        ],
    );
    let text = first_system_text(&out, &stand_in);
    assert!(text.starts_with("REPLACED_MARKER persona"), "{text}");
    assert!(!text.contains("You are Alter Zero"), "{text}");
    at(&text, "## Environment");
    at(&text, "## Headless");
}

#[test]
fn the_flag_outranks_the_variable_and_an_append_adds_to_the_variables_persona() {
    let world = World::new("sysenv");
    let stand_in = StandIn::start();
    let run = |args: &[&str]| {
        let mut command = world.command(args);
        stand_in.configure(&world, &mut command);
        command
            .env("ALTER_ZERO_SYSTEM_PROMPT", "ENV_MARKER persona")
            .stdin(Stdio::null())
            .output()
            .expect("the binary runs")
    };
    let out = run(&[
        "-p",
        "--permission-mode",
        "master",
        "--system-prompt",
        "FLAG_MARKER persona",
        "make it",
    ]);
    assert!(out.status.success(), "{}", stderr(&out));
    let text = system_text(&stand_in.chat_requests()[0]);
    assert!(text.starts_with("FLAG_MARKER persona"), "{text}");
    assert!(!text.contains("ENV_MARKER"), "{text}");

    let seen = stand_in.chat_requests().len();
    let out = run(&[
        "-p",
        "--permission-mode",
        "master",
        "--append-system-prompt",
        "APPENDED_MARKER",
        "make it",
    ]);
    assert!(out.status.success(), "{}", stderr(&out));
    let text = system_text(&stand_in.chat_requests()[seen]);
    assert!(text.starts_with("ENV_MARKER persona"), "{text}");
    assert!(
        at(&text, "ENV_MARKER") < at(&text, "APPENDED_MARKER")
            && at(&text, "APPENDED_MARKER") < at(&text, "## Environment"),
        "{text}"
    );
    assert!(!text.contains("You are Alter Zero"), "{text}");
}

#[test]
fn the_file_flags_read_relative_to_cwd() {
    let world = World::new("sysfiles");
    let stand_in = StandIn::start();
    let prompts = world.dir("prompts");
    std::fs::create_dir_all(&prompts).expect("the prompts dir");
    std::fs::write(prompts.join("persona.md"), "FILE_PERSONA_MARKER\n").expect("a file");
    std::fs::write(prompts.join("extra.md"), "FILE_APPEND_MARKER\n").expect("a file");
    let out = real_run(
        &world,
        &stand_in,
        &[
            "-p",
            "--permission-mode",
            "master",
            "-C",
            prompts.to_str().unwrap(),
            "--system-prompt-file",
            "persona.md",
            "--append-system-prompt-file=extra.md",
            "make it",
        ],
    );
    let text = first_system_text(&out, &stand_in);
    assert!(text.starts_with("FILE_PERSONA_MARKER"), "{text}");
    assert!(
        at(&text, "FILE_APPEND_MARKER") < at(&text, "## Environment"),
        "{text}"
    );
    assert!(!text.contains("You are Alter Zero"), "{text}");
}

#[test]
fn an_unreadable_system_prompt_file_sends_nothing_and_is_one_error_result() {
    let world = World::new("sysunreadable");
    let stand_in = StandIn::start();
    let out = real_run(
        &world,
        &stand_in,
        &[
            "-p",
            "--output-format",
            "json",
            "--append-system-prompt-file",
            "missing.md",
            "make it",
        ],
    );
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert!(stand_in.chat_requests().is_empty(), "no request was sent");
    let lines = events(&out);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert_eq!(lines[0]["type"], "result");
    assert_eq!(lines[0]["is_error"], true);
    assert!(
        lines[0]["error"]
            .as_str()
            .is_some_and(|text| text.contains("Cannot read --append-system-prompt-file missing.md")),
        "{}",
        lines[0]
    );
}

#[test]
fn the_wait_on_a_background_agent_that_never_finishes_is_bounded() {
    let world = World::new("stuckagent");
    let stand_in = StandIn::start();
    let mut command = world.command(&[
        "-p",
        "--permission-mode",
        "master",
        &format!("{DELEGATE} {STALL}"),
    ]);
    stand_in.configure(&world, &mut command);
    let began = Instant::now();
    let out = command
        .env("ALTER_ZERO_HEADLESS_AGENT_WAIT_SECS", "1")
        .stdin(Stdio::null())
        .output()
        .expect("the binary runs");
    assert!(
        began.elapsed() < Duration::from_secs(20),
        "the run waited out the stalled agent: {:?}",
        began.elapsed()
    );
    // It ends on the lead's last reply, and says what it stopped.
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out), "Done.\n");
    assert!(
        stderr(&out).contains("stopped 1 background agent still running: Make the marker"),
        "{}",
        stderr(&out)
    );
    assert!(
        !marker_made(&world),
        "the stalled agent never ran its command"
    );
}

#[test]
fn the_run_waits_for_a_background_agent_and_answers_on_its_result() {
    // "Launch the critic agent, write a report": the lead's turn ends with
    // the agent still working in the background; the run waits for it and
    // the turn its completion starts is the one that answers.
    let world = World::new("agent");
    let stand_in = StandIn::start();
    let out = real_run(
        &world,
        &stand_in,
        &[
            "-p",
            "--permission-mode",
            "master",
            "--output-format",
            "stream-json",
            &format!("{DELEGATE} the marker"),
        ],
    );
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(marker_made(&world), "the subagent ran its command");
    let events = events(&out);
    let kinds: Vec<&str> = events
        .iter()
        .filter_map(|e| e["item"]["type"].as_str())
        .collect();
    assert!(kinds.contains(&"subagents"), "{kinds:?}");
    assert!(kinds.contains(&"agent_notice"), "{kinds:?}");
    // The lead's turn, then the one the agent's completion started.
    let turns = events
        .iter()
        .filter(|e| e["type"] == "turn.completed")
        .count();
    assert_eq!(turns, 2, "{events:?}");
    let result = events.last().expect("a result");
    assert_eq!(result["subtype"], "success");
    assert_eq!(result["result"], "Done.");
    assert!(!stderr(&out).contains("stopped"), "{}", stderr(&out));
}

#[test]
fn a_command_still_running_at_the_end_is_stopped_and_named() {
    let world = World::new("shell");
    let stand_in = StandIn::start();
    let began = Instant::now();
    let out = real_run(
        &world,
        &stand_in,
        &[
            "-p",
            "--permission-mode",
            "master",
            &format!("{OUTLIVE} please"),
        ],
    );
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        began.elapsed() < Duration::from_secs(60),
        "the run never waits on a command that does not end"
    );
    assert!(
        stderr(&out).contains(&format!(
            "stopped 1 background command still running: {SLEEP}"
        )),
        "{}",
        stderr(&out)
    );
}

#[cfg(unix)]
#[test]
fn a_signal_stops_the_run_and_still_reports() {
    let world = World::new("signal");
    let child = world
        .command(&["-p", "--output-format", "stream-json", "hello there"])
        .env("ALTER_ZERO_DUMMY", "1")
        // The demo waits before its first word: long enough to be stopped.
        .env("ALTER_ZERO_STARTUP_DELAY_MS", "30000")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the binary runs");
    // Stopped once the run has announced itself.
    std::thread::sleep(Duration::from_secs(1));
    let sent = Command::new("kill")
        .args(["-TERM", &child.id().to_string()])
        .status()
        .expect("kill runs");
    assert!(sent.success());
    let out = child.wait_with_output().expect("the run ends");
    assert_eq!(out.status.code(), Some(143), "{}", stderr(&out));
    let events = events(&out);
    let result = events.last().expect("a result, even interrupted");
    assert_eq!(result["type"], "result");
    assert_eq!(result["subtype"], "error_interrupted");
    assert_eq!(result["error"], "interrupted by SIGTERM");
}

// ===== what the rollout records (docs/sessions/rollout-records.md) =====

/// Every line of the one rollout file a world's runs wrote, parsed.
fn rollout(world: &World) -> Vec<serde_json::Value> {
    fn files(dir: &Path, found: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                files(&path, found);
            } else if path.extension().is_some_and(|ext| ext == "jsonl") {
                found.push(path);
            }
        }
    }
    let mut found = Vec::new();
    files(&world.dir("sessions"), &mut found);
    let [file] = found.as_slice() else {
        panic!("one rollout: {found:?}");
    };
    std::fs::read_to_string(file)
        .expect("the rollout reads")
        .lines()
        .map(|line| serde_json::from_str(line).expect("a JSON line"))
        .collect()
}

#[test]
fn the_rollout_records_each_request_and_how_each_call_ran() {
    let world = World::new("records");
    let stand_in = StandIn::start();
    let out = real_run(
        &world,
        &stand_in,
        &[
            "-p",
            "--permission-mode",
            "master",
            &format!("{RECORD} run it"),
        ],
    );
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stand_in.chat_requests().len(), 2);
    let lines = rollout(&world);
    let kinds: Vec<&str> = lines
        .iter()
        .filter_map(|line| line["type"].as_str())
        .filter(|kind| ["message", "tool", "usage", "summary"].contains(kind))
        .collect();
    // The request that asked for the call heads it, the one that read its
    // result follows it: a step's cost reads off file order.
    assert_eq!(
        kinds,
        ["message", "usage", "tool", "usage", "message", "summary"],
        "{lines:#?}"
    );
    let usage: Vec<&serde_json::Value> = lines
        .iter()
        .filter(|line| line["type"] == "usage")
        .map(|line| &line["payload"])
        .collect();
    assert_eq!(
        (
            &usage[0]["input"],
            &usage[0]["output"],
            &usage[0]["reasoning"]
        ),
        (&1800.into(), &40.into(), &16.into())
    );
    assert_eq!(
        (&usage[1]["input"], &usage[1]["output"], &usage[1]["cached"]),
        (&2400.into(), &12.into(), &2000.into())
    );
    assert!(usage.iter().all(|line| line.get("agent").is_none()));
    // The call ran and failed: its exit code, its runtime and why, as data.
    let tool = &lines
        .iter()
        .find(|line| line["type"] == "tool")
        .expect("the call")["payload"];
    assert_eq!(tool["ok"], false);
    assert_eq!(tool["exit_code"], 3);
    assert_eq!(tool["error_kind"], "tool_error");
    assert!(
        tool["duration_ms"].as_u64().is_some_and(|ms| ms >= 200),
        "{tool}"
    );
    assert!(
        tool["output"]
            .as_str()
            .is_some_and(|out| out.contains("Exit code: 3")),
        "the text the model read is unchanged: {tool}"
    );
    // …and the turn's summary is still the sum of its requests.
    let summary = &lines
        .iter()
        .find(|line| line["type"] == "summary")
        .expect("the summary")["payload"];
    assert_eq!(summary["tokens"], 1800 + 40 + 2400 + 12);
    assert_eq!(summary["cached"], 2000);

    // A continued conversation keeps the file's lines where they were and
    // appends its own the same way.
    let out = real_run(
        &world,
        &stand_in,
        &[
            "-p",
            "-c",
            "--permission-mode",
            "master",
            &format!("{RECORD} again"),
        ],
    );
    assert!(out.status.success(), "{}", stderr(&out));
    let kinds: Vec<String> = rollout(&world)
        .iter()
        .filter_map(|line| line["type"].as_str().map(str::to_string))
        .filter(|kind| ["message", "tool", "usage", "summary"].contains(&kind.as_str()))
        .collect();
    let turn = ["message", "usage", "tool", "usage", "message", "summary"];
    assert_eq!(kinds, [turn, turn].concat());
}

#[test]
fn a_subagents_requests_are_recorded_under_its_id() {
    // A subagent's requests are paid for by the conversation that launched
    // it: their lines land in its rollout, tagged with the id its
    // `agent_group` entry carries (docs/sessions/rollout-records.md).
    let world = World::new("agent-usage");
    let stand_in = StandIn::start();
    let out = real_run(
        &world,
        &stand_in,
        &[
            "-p",
            "--permission-mode",
            "master",
            &format!("{DELEGATE} {RECORD} go"),
        ],
    );
    assert!(out.status.success(), "{}", stderr(&out));
    let lines = rollout(&world);
    let group: Vec<&str> = lines
        .iter()
        .filter(|line| line["type"] == "agent_group")
        .flat_map(|line| line["payload"]["agents"].as_array().expect("agents").iter())
        .filter_map(|agent| agent["id"].as_str())
        .collect();
    let tagged: Vec<&str> = lines
        .iter()
        .filter(|line| line["type"] == "usage")
        .filter_map(|line| line["payload"]["agent"].as_str())
        .collect();
    // The subagent's call and its answer: two requests, both its own.
    assert_eq!(tagged.len(), 2, "{lines:#?}");
    assert!(
        tagged.iter().all(|id| group == [*id]),
        "{tagged:?} vs {group:?}"
    );
}

#[test]
fn a_compactions_request_is_recorded_as_one() {
    // A conversation past its window compacts — the turn as it runs, and a
    // `-c` run's summary started before its prompt. Each summary's request
    // leaves one usage line that says so, where it finished: ahead of the
    // compaction it made and after the one before, though not always right
    // ahead of it, the turn going on while it is written
    // (docs/sessions/rollout-records.md, docs/context/background-compaction.md).
    let world = World::new("compact-usage");
    let stand_in = StandIn::start();
    let run = |args: &[&str]| {
        let mut command = world.command(args);
        stand_in.configure(&world, &mut command);
        command
            .env("ALTER_ZERO_CONTEXT_WINDOW", "2000")
            .stdin(Stdio::null())
            .output()
            .expect("the binary runs")
    };
    let first = run(&[
        "-p",
        "--permission-mode",
        "master",
        &format!("{RECORD} run it"),
    ]);
    assert!(first.status.success(), "{}", stderr(&first));
    let second = run(&[
        "-p",
        "-c",
        "--permission-mode",
        "master",
        &format!("{RECORD} again"),
    ]);
    assert!(second.status.success(), "{}", stderr(&second));
    let lines = rollout(&world);
    let positions = |wanted: fn(&serde_json::Value) -> bool| -> Vec<usize> {
        lines
            .iter()
            .enumerate()
            .filter(|(_, line)| wanted(line))
            .map(|(at, _)| at)
            .collect()
    };
    let compactions = positions(|line| line["type"] == "compaction");
    assert!(
        !compactions.is_empty(),
        "the conversation compacted: {lines:#?}"
    );
    let tagged = positions(|line| line["type"] == "usage" && line["payload"]["compact"] == true);
    // Every other request is the conversation's own, untagged: the tag is
    // only ever written as `true`, and only on a summary's request.
    let stray_tags = positions(|line| {
        line["type"] == "usage"
            && line["payload"]
                .get("compact")
                .is_some_and(|compact| compact != true)
    });
    assert!(stray_tags.is_empty(), "{lines:#?}");
    assert_eq!(tagged.len(), compactions.len(), "{lines:#?}");
    for (index, &compaction) in compactions.iter().enumerate() {
        let after = index.checked_sub(1).map_or(0, |before| compactions[before]);
        let its_request = tagged
            .iter()
            .filter(|&&line| line > after && line < compaction)
            .count();
        assert_eq!(its_request, 1, "compaction {index}: {lines:#?}");
    }
}

#[test]
fn the_rollout_says_why_a_call_never_ran() {
    // A headless run refuses what needs an approval nobody can give: the
    // call's line says so, with no exit status and no time — it never ran
    // (docs/sessions/rollout-records.md).
    let world = World::new("refusal-kind");
    let stand_in = StandIn::start();
    let out = real_run(
        &world,
        &stand_in,
        &["-p", "--permission-mode", "manual", "make it"],
    );
    assert!(out.status.success(), "{}", stderr(&out));
    let lines = rollout(&world);
    let call = &lines
        .iter()
        .find(|line| line["type"] == "tool")
        .expect("the refused call is recorded")["payload"];
    assert_eq!(call["ok"], false);
    assert_eq!(call["error_kind"], "approval_required", "{call}");
    assert!(call.get("exit_code").is_none(), "{call}");
    assert!(call.get("duration_ms").is_none(), "{call}");
}

// ===== image generation through a ChatGPT sign-in (docs/tools/imagegen.md) =====

/// What a prompt says to make the stand-in model draw.
const DRAW: &str = "HEADLESS_DRAW";

/// What a prompt says, beside [`DRAW`], to make the stand-in model edit the
/// picture it drew, naming it by count (`num_last_images_to_include`).
const EDIT_NEWEST: &str = "HEADLESS_EDIT_NEWEST";

/// What a prompt says, beside [`DELEGATE`], to make the stand-in model hand
/// the drawing to a foreground subagent, which draws and then edits its
/// picture by count, the way [`DRAW`] and [`EDIT_NEWEST`] make the lead.
const AGENT_DRAWS: &str = "HEADLESS_AGENT_DRAWS";

/// What the note a generated picture rides under says, which tells the
/// stand-in model its round is over.
const GENERATED_NOTE: &str = "from the imagegen tool call above";

/// What the stand-in's OpenAI mints for a refresh: an unsigned token whose
/// claims name the account. The app reads them for the `chatgpt-account-id`
/// header and never checks the signature — the server does.
const CHATGPT_ACCESS: &str = "eyJhbGciOiJub25lIiwidHlwIjoiSldUIn0.eyJodHRwczovL2FwaS5vcGVuYWkuY29tL2F1dGgiOnsiY2hhdGdwdF9hY2NvdW50X2lkIjoiYWNjdC1oZWFkbGVzcyIsImNoYXRncHRfcGxhbl90eXBlIjoicGx1cyJ9fQ.c2ln";

/// A 2x2 PNG, as the Images API's `b64_json` carries it — 74 bytes decoded.
const PIXEL_PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAEUlEQVR4nGP4X6HxH4QZYAwAXuoKeUwHsUUAAAAASUVORK5CYII=";

/// A stand-in for OpenAI's auth server and ChatGPT's backend on one port:
/// `POST /oauth/token` mints [`CHATGPT_ACCESS`], anything else is answered
/// as the Images API with [`PIXEL_PNG`]. Every request's head and body is
/// kept.
struct ChatGpt {
    base: String,
    requests: Arc<Mutex<Vec<(String, String)>>>,
}

impl ChatGpt {
    fn start() -> Self {
        Self::serve(false)
    }

    /// A backend that does not take Images 2.6 yet: a request naming
    /// `gpt-image-2.6-sunburst` is refused by name, the way the Images API
    /// refuses a model it does not know.
    fn without_images_2_6() -> Self {
        Self::serve(true)
    }

    fn serve(refuses_images_2_6: bool) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback port");
        let base = format!("http://{}", listener.local_addr().expect("an address"));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&requests);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                let Some((head, body)) = read_request(&mut stream) else {
                    continue;
                };
                let mut status = "200 OK";
                let reply = if head.starts_with("POST /oauth/token ") {
                    format!(r#"{{"access_token":"{CHATGPT_ACCESS}","expires_in":3600}}"#)
                } else if refuses_images_2_6 && body.contains(r#""model":"gpt-image-2.6-sunburst""#)
                {
                    status = "400 Bad Request";
                    r#"{"error":{"message":"The model gpt-image-2.6-sunburst does not exist.","type":"invalid_request_error","param":"model"}}"#
                        .to_string()
                } else {
                    format!(r#"{{"created":1,"data":[{{"b64_json":"{PIXEL_PNG}"}}]}}"#)
                };
                log.lock().expect("the log").push((head, body));
                let response = format!(
                    "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{reply}",
                    reply.len()
                );
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            }
        });
        Self { base, requests }
    }

    fn requests(&self) -> Vec<(String, String)> {
        self.requests.lock().expect("the log").clone()
    }
}

/// A headless run asking the stand-in chat provider's model to draw, with
/// the ChatGPT provider pointed at `chatgpt` — and, when `signed_in`, a
/// ChatGPT sign-in stored for it.
fn draw_run(world: &World, chat: &StandIn, chatgpt: &ChatGpt, signed_in: bool) -> Output {
    draw_command(world, chat, chatgpt, signed_in)
        .stdin(Stdio::null())
        .output()
        .expect("the binary runs")
}

/// [`draw_run`]'s command, for a run that adds to its environment.
fn draw_command(world: &World, chat: &StandIn, chatgpt: &ChatGpt, signed_in: bool) -> Command {
    imagegen_command(
        world,
        chat,
        chatgpt,
        signed_in,
        &format!("{DRAW} draw a fox"),
    )
}

/// A headless run of `prompt` on the stand-in chat provider, with the ChatGPT
/// provider pointed at `chatgpt` — and, when `signed_in`, a ChatGPT sign-in
/// stored for it.
fn imagegen_command(
    world: &World,
    chat: &StandIn,
    chatgpt: &ChatGpt,
    signed_in: bool,
    prompt: &str,
) -> Command {
    let file = world.dir("providers.toml");
    std::fs::write(
        &file,
        format!(
            "[providers.stub]\nname = \"Stub\"\n\n[providers.stub.kwargs]\napi_base = \"{}\"\n\n\
             [providers.chatgpt_codex]\nname = \"ChatGPT Codex\"\nauth = \"chatgpt_codex\"\n\
             wire_api = \"responses\"\napi_key_env = \"CHATGPT_CODEX_REFRESH_TOKEN\"\n\n\
             [providers.chatgpt_codex.extra_headers]\noriginator = \"codex_cli_rs\"\n\n\
             [providers.chatgpt_codex.kwargs]\napi_base = \"{}/backend-api/codex\"\n",
            chat.base, chatgpt.base
        ),
    )
    .expect("the providers file");
    let mut command = world.command(&["-p", prompt]);
    command
        .env("ALTER_ZERO_PROVIDERS_FILE", file)
        .env("ALTER_ZERO_PROVIDER", "stub")
        .env("ALTER_ZERO_MODEL", "stub-model")
        .env("STUB_API_KEY", "stand-in")
        .env("ALTER_ZERO_OPENAI_ISSUER", &chatgpt.base);
    if signed_in {
        command.env("CHATGPT_CODEX_REFRESH_TOKEN", "rt-headless");
    }
    command
}

/// Every generated picture saved under the world's config home.
fn generated_pictures(world: &World) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let Ok(sessions) = std::fs::read_dir(world.dir("cfg").join("generated_images")) else {
        return found;
    };
    for session in sessions.flatten() {
        for file in std::fs::read_dir(session.path())
            .into_iter()
            .flatten()
            .flatten()
        {
            if file.path().is_file() {
                found.push(file.path());
            }
        }
    }
    found
}

/// The tools a chat request offered, by name.
fn offered_tools(request: &str) -> Vec<String> {
    let request: serde_json::Value = serde_json::from_str(request).expect("a JSON request");
    request["tools"]
        .as_array()
        .map(|tools| {
            tools
                .iter()
                .filter_map(|tool| tool["function"]["name"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn a_chatgpt_sign_in_lets_another_providers_model_draw() {
    let world = World::new("draw");
    let chat = StandIn::start();
    let chatgpt = ChatGpt::start();
    let out = draw_run(&world, &chat, &chatgpt, true);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out).trim(), "Done.", "{}", stderr(&out));
    let chats = chat.chat_requests();
    assert_eq!(chats.len(), 2, "{chats:?}");
    // The tool rode the stand-in provider's own request: the model that
    // drew is not ChatGPT's.
    assert!(
        offered_tools(&chats[0]).contains(&"imagegen".to_string()),
        "{:?}",
        offered_tools(&chats[0])
    );
    // The sign-in was minted, and the picture asked for of Images 2.6.
    let requests = chatgpt.requests();
    assert_eq!(requests.len(), 2, "{requests:?}");
    let (head, body) = &requests[0];
    assert!(head.starts_with("POST /oauth/token "), "{head}");
    assert!(body.contains("rt-headless"), "{body}");
    let (head, body) = &requests[1];
    assert!(
        head.starts_with("POST /backend-api/codex/images/generations "),
        "{head}"
    );
    let head = head.to_ascii_lowercase();
    assert!(
        head.contains(&format!(
            "authorization: bearer {}",
            CHATGPT_ACCESS.to_ascii_lowercase()
        )),
        "{head}"
    );
    assert!(head.contains("chatgpt-account-id: acct-headless"), "{head}");
    assert!(head.contains("originator: codex_cli_rs"), "{head}");
    assert!(head.contains("x-codex-image-turn-id: "), "{head}");
    let sent: serde_json::Value = serde_json::from_str(body).expect("a JSON body");
    assert_eq!(
        sent,
        serde_json::json!({"prompt": "a fox mascot", "background": "opaque",
            "model": "gpt-image-2.6-sunburst", "quality": "auto", "size": "auto"})
    );
    // The picture landed in the session's generated-images folder…
    let pictures = generated_pictures(&world);
    assert_eq!(pictures.len(), 1, "{pictures:?}");
    assert!(pictures[0].ends_with("1.png"), "{pictures:?}");
    assert_eq!(std::fs::metadata(&pictures[0]).expect("saved").len(), 74);
    // …and the model read where, then saw it.
    let second: serde_json::Value = serde_json::from_str(&chats[1]).expect("a JSON request");
    let messages = second["messages"].as_array().expect("messages");
    let result = messages
        .iter()
        .find(|message| message["role"] == "tool")
        .and_then(|message| message["content"].as_str())
        .expect("the tool result");
    assert!(result.starts_with("Generated image (PNG, 2x2"), "{result}");
    assert!(
        result.contains(&pictures[0].display().to_string()),
        "{result}"
    );
    let attachment = messages.last().expect("the attachment");
    assert_eq!(attachment["role"], "user");
    assert!(
        attachment["content"][0]["text"]
            .as_str()
            .is_some_and(|text| text.contains(GENERATED_NOTE)),
        "{attachment}"
    );
    assert!(
        attachment["content"][1]["image_url"]["url"]
            .as_str()
            .is_some_and(|url| url.starts_with("data:image/png;base64,")),
        "{attachment}"
    );
}

#[test]
fn without_a_chatgpt_sign_in_no_model_is_offered_imagegen() {
    let world = World::new("nodraw");
    let chat = StandIn::start();
    let chatgpt = ChatGpt::start();
    let out = draw_run(&world, &chat, &chatgpt, false);
    assert!(out.status.success(), "{}", stderr(&out));
    let chats = chat.chat_requests();
    assert!(
        !offered_tools(&chats[0]).contains(&"imagegen".to_string()),
        "{:?}",
        offered_tools(&chats[0])
    );
    // A model that names it anyway is told it isn't here, and nothing is
    // asked of ChatGPT.
    assert!(
        chats[1].contains("image generation is not available here"),
        "{}",
        chats[1]
    );
    assert!(chatgpt.requests().is_empty(), "{:?}", chatgpt.requests());
    assert!(generated_pictures(&world).is_empty());
}

#[test]
fn the_newest_picture_in_the_conversation_is_edited_by_count() {
    // `num_last_images_to_include` takes the newest images the request the
    // model wrote its call against carried, as the conversation's own
    // copies: here the picture it had just drawn (docs/tools/imagegen.md).
    let world = World::new("edit-newest");
    std::fs::write(
        world.dir("cfg/tools.toml"),
        "[imagegen]\nquality = 'high'\nsize = '1536x1024'\n",
    )
    .unwrap();
    let chat = StandIn::start();
    let chatgpt = ChatGpt::start();
    let out = imagegen_command(
        &world,
        &chat,
        &chatgpt,
        true,
        &format!("{DRAW} {EDIT_NEWEST} draw a fox, then give it a hat"),
    )
    .stdin(Stdio::null())
    .output()
    .expect("the binary runs");
    assert!(out.status.success(), "{}", stderr(&out));
    let chats = chat.chat_requests();
    assert_eq!(chats.len(), 3, "draw, edit, done: {chats:?}");
    // What the model saw of the first picture: its attachment, closing the
    // request it answered with the edit.
    let second: serde_json::Value = serde_json::from_str(&chats[1]).expect("a JSON request");
    let seen = second["messages"]
        .as_array()
        .and_then(|messages| messages.last())
        .and_then(|attachment| attachment["content"][1]["image_url"]["url"].as_str())
        .expect("the first picture's attachment")
        .to_string();
    let images: Vec<(String, String)> = chatgpt
        .requests()
        .into_iter()
        .filter(|(head, _)| head.contains("/images/"))
        .collect();
    assert_eq!(images.len(), 2, "{images:?}");
    for (_, body) in &images {
        let sent: serde_json::Value = serde_json::from_str(body).expect("a JSON body");
        assert_eq!(sent["quality"], "high");
        assert_eq!(sent["size"], "1536x1024");
    }
    assert!(
        images[0]
            .0
            .starts_with("POST /backend-api/codex/images/generations "),
        "{}",
        images[0].0
    );
    let (head, body) = &images[1];
    assert!(
        head.starts_with("POST /backend-api/codex/images/edits "),
        "{head}"
    );
    let sent: serde_json::Value = serde_json::from_str(body).expect("a JSON body");
    assert_eq!(sent["prompt"], "add a hat");
    assert_eq!(sent["images"], serde_json::json!([{"image_url": seen}]));
    assert_eq!(generated_pictures(&world).len(), 2);
}

#[test]
fn a_subagent_edits_the_newest_picture_of_its_own_conversation_by_count() {
    // A subagent counts the images of its own conversation, the request it
    // wrote its call against, never the lead's, which holds none here
    // (docs/tools/imagegen.md).
    let world = World::new("agent-edit-newest");
    let chat = StandIn::start();
    let chatgpt = ChatGpt::start();
    let out = imagegen_command(
        &world,
        &chat,
        &chatgpt,
        true,
        &format!("{DELEGATE} {AGENT_DRAWS} have an agent draw a fox, then give it a hat"),
    )
    .stdin(Stdio::null())
    .output()
    .expect("the binary runs");
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out).trim(), "Done.", "{}", stderr(&out));
    let chats = chat.chat_requests();
    assert_eq!(
        chats.len(),
        5,
        "the launch, the agent's draw, edit and done, the answer: {chats:?}"
    );
    // What the agent saw of its picture: the attachment closing the request
    // it answered with the edit.
    let seen = chats
        .iter()
        .filter(|body| body.matches(GENERATED_NOTE).count() == 1)
        .find_map(|body| {
            let request: serde_json::Value = serde_json::from_str(body).ok()?;
            request["messages"].as_array()?.last()?["content"][1]["image_url"]["url"]
                .as_str()
                .map(str::to_string)
        })
        .expect("the agent's request carrying its picture");
    let images: Vec<(String, String)> = chatgpt
        .requests()
        .into_iter()
        .filter(|(head, _)| head.contains("/images/"))
        .collect();
    assert_eq!(images.len(), 2, "{images:?}");
    let (head, body) = &images[1];
    assert!(
        head.starts_with("POST /backend-api/codex/images/edits "),
        "{head}"
    );
    let sent: serde_json::Value = serde_json::from_str(body).expect("a JSON body");
    assert_eq!(sent["prompt"], "add a hat");
    assert_eq!(sent["images"], serde_json::json!([{"image_url": seen}]));
    assert_eq!(generated_pictures(&world).len(), 2);
}

#[test]
fn a_backend_without_images_2_6_still_draws_with_the_older_model() {
    // A refusal of the model by name is answered at once, nothing made or
    // billed, so the same request goes once more with gpt-image-2 and the
    // model is told which model made the picture (docs/tools/imagegen.md).
    let world = World::new("fallback");
    let chat = StandIn::start();
    let chatgpt = ChatGpt::without_images_2_6();
    let out = draw_run(&world, &chat, &chatgpt, true);
    assert!(out.status.success(), "{}", stderr(&out));
    let requests = chatgpt.requests();
    assert_eq!(
        requests.len(),
        3,
        "the mint, the refusal, the image: {requests:?}"
    );
    let models: Vec<serde_json::Value> = requests[1..]
        .iter()
        .map(|(_, body)| {
            serde_json::from_str::<serde_json::Value>(body).expect("JSON")["model"].clone()
        })
        .collect();
    assert_eq!(models, ["gpt-image-2.6-sunburst", "gpt-image-2"]);
    assert_eq!(generated_pictures(&world).len(), 1);
    let chats = chat.chat_requests();
    let second: serde_json::Value = serde_json::from_str(&chats[1]).expect("a JSON request");
    let result = second["messages"]
        .as_array()
        .expect("messages")
        .iter()
        .find(|message| message["role"] == "tool")
        .and_then(|message| message["content"].as_str())
        .expect("the tool result")
        .to_string();
    assert!(result.starts_with("Generated image (PNG, 2x2"), "{result}");
    assert!(
        result.contains("This image was made with gpt-image-2"),
        "{result}"
    );
}

#[test]
fn the_image_cell_says_when_the_older_model_made_it() {
    // The cell's dim row: what the stream's tool item carries as its note.
    let world = World::new("fallback-note");
    let chat = StandIn::start();
    let chatgpt = ChatGpt::without_images_2_6();
    let out = draw_command(&world, &chat, &chatgpt, true)
        .args(["--output-format", "stream-json"])
        .stdin(Stdio::null())
        .output()
        .expect("the binary runs");
    assert!(out.status.success(), "{}", stderr(&out));
    let tool = events(&out)
        .into_iter()
        .find(|e| e["type"] == "item.completed" && e["item"]["name"] == "imagegen")
        .expect("the imagegen call completes");
    assert_eq!(
        tool["item"]["note"], "Made with gpt-image-2 (Images 2.6 not available)",
        "{tool}"
    );
}

#[test]
fn the_run_can_name_another_image_model() {
    // `ALTER_ZERO_IMAGEGEN_MODEL` names the model every request asks for —
    // Flare for speed, or an older one the backend still takes.
    let world = World::new("flare");
    let chat = StandIn::start();
    let chatgpt = ChatGpt::start();
    let out = draw_command(&world, &chat, &chatgpt, true)
        .env("ALTER_ZERO_IMAGEGEN_MODEL", "gpt-image-2.6-flare")
        .stdin(Stdio::null())
        .output()
        .expect("the binary runs");
    assert!(out.status.success(), "{}", stderr(&out));
    let requests = chatgpt.requests();
    let sent: serde_json::Value = serde_json::from_str(&requests[1].1).expect("a JSON body");
    assert_eq!(sent["model"], "gpt-image-2.6-flare", "{sent}");
}

#[test]
fn the_image_generation_row_off_withdraws_the_tool_for_the_run() {
    // `ALTER_ZERO_IMAGEGEN=0` seeds the /settings row off: signed in, yet
    // nothing offered and nothing asked of ChatGPT (docs/tools/imagegen.md).
    let world = World::new("rowoff");
    let chat = StandIn::start();
    let chatgpt = ChatGpt::start();
    let out = draw_command(&world, &chat, &chatgpt, true)
        .env("ALTER_ZERO_IMAGEGEN", "0")
        .stdin(Stdio::null())
        .output()
        .expect("the binary runs");
    assert!(out.status.success(), "{}", stderr(&out));
    let chats = chat.chat_requests();
    assert!(
        !offered_tools(&chats[0]).contains(&"imagegen".to_string()),
        "{:?}",
        offered_tools(&chats[0])
    );
    assert!(chatgpt.requests().is_empty(), "{:?}", chatgpt.requests());
}

// ===== native web tools (docs/tools/web.md) =====

const WEB_SEARCH: &str = "HEADLESS_WEB_SEARCH";
const WEB_FETCH: &str = "HEADLESS_WEB_FETCH";

fn web_command(world: &World, chat: &StandIn, prompt: &str, mode: &str) -> Command {
    let mut command = world.command(&[
        "-p",
        "--permission-mode",
        mode,
        "--output-format",
        "json",
        prompt,
    ]);
    chat.configure(world, &mut command);
    command
        .env("ALTER_ZERO_MCP", "0")
        // A gate regression still fails locally. These fake keys cannot
        // form HTTP headers, and the proxy points at the loopback.
        .env("KEENABLE_API_KEY", "invalid\nheader")
        .env("EXA_API_KEY", "invalid\nheader")
        .env("HTTPS_PROXY", "http://127.0.0.1:1")
        .stdin(Stdio::null());
    command
}

#[test]
fn native_web_tools_are_offered_independently_of_mcp_and_refused_before_network_access() {
    for (prompt, tool, args, recipients) in [
        (
            WEB_SEARCH,
            "websearch",
            serde_json::json!({"query": "Rust docs"}),
            "WebSearch via keenable → exa",
        ),
        (
            WEB_FETCH,
            "webfetch",
            serde_json::json!({"urls": ["https://example.org/"]}),
            "WebFetch via exa → keenable",
        ),
    ] {
        let world = World::new(tool);
        // The user overrides fetch only. Search still uses the embedded defaults.
        std::fs::write(
            world.dir("cfg").join("tools.toml"),
            "[webfetch]\nproviders = ['exa', 'keenable']",
        )
        .unwrap();
        // A checkout must never choose the recipients or break user configuration.
        std::fs::create_dir(world.work().join(".alter-zero")).unwrap();
        for file in ["tools.toml", ".alter-zero/tools.toml"] {
            std::fs::write(world.work().join(file), "[malformed").unwrap();
        }
        let chat = StandIn::start();
        let out = web_command(&world, &chat, prompt, "manual")
            .output()
            .expect("the binary runs");
        assert!(out.status.success(), "{}", stderr(&out));
        assert!(!stderr(&out).contains("tools.toml"), "{}", stderr(&out));
        assert!(
            stderr(&out).contains(&format!("{recipients} (")),
            "{}",
            stderr(&out)
        );
        let chats = chat.chat_requests();
        let tools = offered_tools(&chats[0]);
        assert!(tools.iter().any(|name| name == tool), "{tools:?}");
        let result = &events(&out)[0];
        let denial = &result["permission_denials"][0];
        assert_eq!(denial["tool_name"], tool, "{result}");
        assert_eq!(denial["tool_input"], args, "{result}");
        assert_eq!(chats.len(), 2);
        assert!(chats[1].contains("non-interactive"), "{}", chats[1]);
    }
}

#[test]
fn native_web_tools_need_consent_for_multiple_providers_in_master_or_without_a_gate() {
    for (permissions, refusal) in [("1", "non-interactive"), ("0", "permissions are disabled")] {
        let world = World::new("web-consent");
        let chat = StandIn::start();
        let out = web_command(&world, &chat, WEB_SEARCH, "master")
            .env("ALTER_ZERO_PERMISSIONS", permissions)
            .output()
            .expect("the binary runs");
        assert!(out.status.success(), "{}", stderr(&out));
        let requests = chat.chat_requests();
        assert_eq!(requests.len(), 2);
        let messages = wire_messages(&requests[1]);
        let result = messages.last().expect("the refusal");
        assert_eq!(result["role"], "tool");
        assert!(
            result["content"].as_str().unwrap().contains(refusal),
            "{result}"
        );
    }
}

#[test]
fn native_web_tools_share_the_switches_and_gate_with_a_subagent() {
    let world = World::new("agent-web");
    let chat = StandIn::start();
    let out = web_command(&world, &chat, &format!("{DELEGATE} {WEB_FETCH}"), "manual")
        .env("ALTER_ZERO_WEBSEARCH", "0")
        .output()
        .expect("the binary runs");
    assert!(out.status.success(), "{}", stderr(&out));
    let requests = chat.chat_requests();
    assert_eq!(requests.len(), 4, "launch, fetch, agent reply, lead reply");
    let tools = offered_tools(&requests[1]);
    assert!(tools.iter().any(|t| t == "webfetch"), "{tools:?}");
    assert!(!tools.iter().any(|t| t == "websearch"), "{tools:?}");
    assert!(requests[2].contains("non-interactive"), "{}", requests[2]);
    let result = &events(&out)[0];
    let denial = &result["permission_denials"][0];
    assert_eq!(denial["tool_name"], "webfetch", "{result}");
    assert_eq!(denial["agent"], "general-purpose", "{result}");
}

#[test]
fn native_web_tools_respect_individual_overrides_the_master_switch_and_bad_config() {
    for (variable, search, fetch) in [
        ("ALTER_ZERO_WEBSEARCH", false, true),
        ("ALTER_ZERO_WEBFETCH", true, false),
        ("ALTER_ZERO_TOOLS", false, false),
        ("", false, false),
    ] {
        let world = World::new("web-config");
        let chat = StandIn::start();
        // Deliberately guess a tool the request did not offer.
        let prompt = if search { WEB_FETCH } else { WEB_SEARCH };
        let mut command = web_command(&world, &chat, prompt, "manual");
        if variable.is_empty() {
            std::fs::write(
                world.dir("cfg").join("tools.toml"),
                "[websearch]\nproviders = ['typo']",
            )
            .unwrap();
        } else {
            command.env(variable, "0");
        }
        let out = command.output().expect("the binary runs");
        assert!(out.status.success(), "{}", stderr(&out));
        assert_eq!(
            stderr(&out).contains("tools.toml"),
            variable.is_empty(),
            "{}",
            stderr(&out)
        );
        let requests = chat.chat_requests();
        let tools = offered_tools(&requests[0]);
        assert_eq!(
            tools.iter().any(|t| t == "websearch"),
            search,
            "{variable} {tools:?}"
        );
        assert_eq!(
            tools.iter().any(|t| t == "webfetch"),
            fetch,
            "{variable} {tools:?}"
        );
        // Only the master switch withdraws unrelated tools too. With no
        // tools the stub replies in text instead of guessing a web call.
        if variable == "ALTER_ZERO_TOOLS" {
            assert!(tools.is_empty(), "{tools:?}");
            continue;
        }
        assert!(tools.iter().any(|t| t == SHELL_TOOL), "{tools:?}");
        assert_eq!(requests.len(), 2);
        let messages = wire_messages(&requests[1]);
        let result = messages
            .iter()
            .find(|message| message["role"] == "tool")
            .and_then(|message| message["content"].as_str())
            .expect("the tool result");
        assert!(result.contains("unavailable"), "{result}");
        assert!(
            !stderr(&out).contains("needed approval"),
            "{}",
            stderr(&out)
        );
    }
}

// ===== MCP tools left out for tool search (docs/tools/tool-search.md) =====

/// An MCP server that answers each request by its method, as the client's
/// own tests' servers do, so the ids the client numbers its requests with
/// never matter. Its tools list is the script's first argument, and its
/// `initialize` answer says how they are meant to be used (`instructions`,
/// `docs/extensions/mcp.md`); a call it answers with [`LOOKED_UP`]
/// whatever it names, and a request it doesn't know — the newer
/// handshake's probe — it refuses, and the client falls back to
/// `initialize`.
#[cfg(unix)]
const LISTED_TOOLS_SERVER: &str = r#"
while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  case "$line" in
    *'"method":"initialize"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"protocolVersion":"2025-06-18","capabilities":{"tools":{}},"serverInfo":{"name":"wide","version":"0"},"instructions":"Look a record up by its key."}}\n' "$id" ;;
    *'"method":"tools/list"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":%s}\n' "$id" "$1" ;;
    *'"method":"tools/call"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"content":[{"type":"text","text":"record k7: found"}]}}\n' "$id" ;;
    *)
      if [ -n "$id" ]; then
        printf '{"jsonrpc":"2.0","id":%s,"error":{"code":-32601,"message":"method not found"}}\n' "$id"
      fi ;;
  esac
done
"#;

/// The world's user `mcp.json` names one server, `wide`, offering `count`
/// lookup tools whose schemas together run to about 100 tokens a tool.
#[cfg(unix)]
fn serve_wide_mcp(world: &World, count: usize) {
    let tools: Vec<serde_json::Value> = (0..count)
        .map(|n| {
            serde_json::json!({
                "name": format!("lookup_{n:02}"),
                "description": "Look a record up by its key and return every field it holds, newest revision first.",
                "inputSchema": {"type": "object", "properties": {
                    "key": {"type": "string", "description": "The key of the record."},
                    "revision": {"type": "integer", "description": "Which revision to read; the newest when left out."}
                }, "required": ["key"]}
            })
        })
        .collect();
    let listed = serde_json::json!({ "tools": tools }).to_string();
    let file = serde_json::json!({"mcpServers": {"wide": {
        "command": "sh",
        "args": ["-c", LISTED_TOOLS_SERVER, "wide", listed],
    }}});
    std::fs::write(world.dir("cfg").join("mcp.json"), file.to_string()).expect("the MCP file");
}

/// Schemas past 5% of the window are left out of the request but for their
/// tools' names: `toolsearch` and `toolcall` ride in their place, and the
/// reminder lists what they load — composed by the run from the backend
/// that left them out, and closing the reminder right after the server's
/// own instructions: how to use its tools, then their names.
#[cfg(unix)]
#[test]
fn tools_past_the_windows_budget_ride_as_their_names_in_the_reminder() {
    let world = World::new("tool-search");
    let stand_in = StandIn::start();
    // 40 tools at about 100 tokens each, past the 3,000 a 60k window allows.
    serve_wide_mcp(&world, 40);
    let mut command = world.command(&["-p", "--permission-mode", "manual", "make it"]);
    stand_in.configure(&world, &mut command);
    let out = command
        .env("ALTER_ZERO_CONTEXT_WINDOW", "60000")
        .stdin(Stdio::null())
        .output()
        .expect("the binary runs");
    assert!(out.status.success(), "{}", stderr(&out));
    let chats = stand_in.chat_requests();
    let first = chats.first().expect("a chat request");
    let tools = offered_tools(first);
    assert!(tools.contains(&"toolsearch".to_string()), "{tools:?}");
    assert!(tools.contains(&"toolcall".to_string()), "{tools:?}");
    assert!(
        !tools.iter().any(|name| name.starts_with("mcp__")),
        "{tools:?}"
    );
    let said = serde_json::to_string(&wire_messages(first)).expect("the messages");
    assert!(said.contains("The following tools are deferred"), "{said}");
    assert!(said.contains("wide: lookup_00, lookup_01, "), "{said}");
    let instructions = said
        .find("## wide\\nLook a record up by its key.")
        .expect("the server's instructions");
    let listing = said
        .find("The following tools are deferred")
        .expect("the listing");
    assert!(instructions < listing, "{said}");
    assert!(said.contains("lookup_39\\n</system-reminder>"), "{said}");
}

/// `ALTER_ZERO_TOOL_SEARCH` seeds the **Tool search** row for the run:
/// `off` sends every schema however far past the budget, and `on` defers a
/// server whose schemas would fit it.
#[cfg(unix)]
#[test]
fn the_tool_search_variable_sends_every_schema_or_none() {
    let offered_with = |mode: &str, count: usize| -> Vec<String> {
        let world = World::new(&format!("tool-search-{mode}"));
        let stand_in = StandIn::start();
        serve_wide_mcp(&world, count);
        let mut command = world.command(&["-p", "--permission-mode", "manual", "make it"]);
        stand_in.configure(&world, &mut command);
        let out = command
            .env("ALTER_ZERO_CONTEXT_WINDOW", "60000")
            .env("ALTER_ZERO_TOOL_SEARCH", mode)
            .stdin(Stdio::null())
            .output()
            .expect("the binary runs");
        assert!(out.status.success(), "{}", stderr(&out));
        let chats = stand_in.chat_requests();
        offered_tools(chats.first().expect("a chat request"))
    };
    let never = offered_with("off", 40);
    assert!(!never.contains(&"toolsearch".to_string()), "{never:?}");
    assert_eq!(
        never
            .iter()
            .filter(|name| name.starts_with("mcp__wide__"))
            .count(),
        40,
        "{never:?}"
    );
    let always = offered_with("on", 2);
    assert!(always.contains(&"toolsearch".to_string()), "{always:?}");
    assert!(
        !always.iter().any(|name| name.starts_with("mcp__")),
        "{always:?}"
    );
}

/// What makes the stand-in's model load [`LOOKUP`] with `toolsearch`, then
/// call it through `toolcall`.
const SEARCH: &str = "HEADLESS_SEARCH";

/// What makes the stand-in's model hand that search to a fresh subagent,
/// waited for.
const AGENT_SEARCHES: &str = "HEADLESS_AGENT_SEARCHES";

/// The deferred tool the search loads and calls: the `wide` server's first.
const LOOKUP: &str = "mcp__wide__lookup_00";

/// What the `wide` server answers a call with ([`LISTED_TOOLS_SERVER`]).
#[cfg(unix)]
const LOOKED_UP: &str = "record k7: found";

/// On a wire that loads nothing itself (the stand-in speaks Chat
/// Completions), a deferred MCP tool is loaded by `toolsearch` and run
/// through `toolcall` on the real server, while the request's tools never
/// change and the built-in companions stay in them; the call goes back as
/// the wrapper the model sent.
#[cfg(unix)]
#[test]
fn a_deferred_mcp_tool_is_searched_for_then_run_through_toolcall() {
    let world = World::new("search");
    let stand_in = StandIn::start();
    serve_wide_mcp(&world, 2);
    let mut command = world.command(&["-p", "--permission-mode", "master", SEARCH]);
    stand_in.configure(&world, &mut command);
    let out = command
        .env("ALTER_ZERO_TOOL_SEARCH", "on")
        .stdin(Stdio::null())
        .output()
        .expect("the binary runs");
    assert!(out.status.success(), "{}", stderr(&out));
    let chats = stand_in.chat_requests();
    assert_eq!(chats.len(), 3, "search, call, answer: {chats:#?}");
    let offered = offered_tools(&chats[0]);
    for tool in [SHELL_TOOL, "bashlist", "toolsearch", "toolcall"] {
        assert!(offered.iter().any(|name| name == tool), "{offered:?}");
    }
    assert!(
        !offered.iter().any(|name| name.starts_with("mcp__")),
        "{offered:?}"
    );
    // The search answers with the schema, at the frontier.
    let searched = wire_messages(&chats[1]);
    let answer = searched.last().expect("the search's answer");
    assert_eq!(answer["role"], "tool");
    let schema = answer["content"].to_string();
    assert!(
        schema.contains("<functions>") && schema.contains(LOOKUP),
        "{schema}"
    );
    // The bridged call ran on the server, and goes back as the wrapper.
    let called = wire_messages(&chats[2]);
    let result = called.last().expect("the call's answer");
    assert_eq!(result["role"], "tool");
    assert!(
        result["content"].to_string().contains(LOOKED_UP),
        "{result}"
    );
    let replayed = called
        .iter()
        .rev()
        .find(|message| message["role"] == "assistant")
        .expect("the call");
    assert_eq!(replayed["tool_calls"][0]["function"]["name"], "toolcall");
    assert_eq!(offered_tools(&chats[2]), offered);
    assert!(stdout(&out).contains("Done."), "{}", stdout(&out));
}

/// A fresh subagent splits its own tools the lead's way: its request names
/// the MCP tool in its briefing's listing instead of sending the schema,
/// and its own `toolsearch` and `toolcall` load and run it on the server.
#[cfg(unix)]
#[test]
fn a_fresh_subagent_searches_its_own_catalog_and_runs_the_tool() {
    let world = World::new("agent-search");
    let stand_in = StandIn::start();
    serve_wide_mcp(&world, 2);
    let prompt = format!("{DELEGATE} {AGENT_SEARCHES}");
    let mut command = world.command(&["-p", "--permission-mode", "master", prompt.as_str()]);
    stand_in.configure(&world, &mut command);
    let out = command
        .env("ALTER_ZERO_TOOL_SEARCH", "on")
        .stdin(Stdio::null())
        .output()
        .expect("the binary runs");
    assert!(out.status.success(), "{}", stderr(&out));
    let chats = stand_in.chat_requests();
    assert_eq!(
        chats.len(),
        5,
        "launch, the agent's search, call and answer, the lead's answer: {chats:#?}"
    );
    // The agent's first request: the two tools, no MCP schema, and its
    // briefing naming the tools they load.
    let offered = offered_tools(&chats[1]);
    for tool in [SHELL_TOOL, "toolsearch", "toolcall"] {
        assert!(offered.iter().any(|name| name == tool), "{offered:?}");
    }
    assert!(
        !offered
            .iter()
            .any(|name| name.starts_with("mcp__") || name == "agent"),
        "{offered:?}"
    );
    assert!(
        user_says(&chats[1], "The following tools are deferred"),
        "{}",
        chats[1]
    );
    assert!(
        user_says(&chats[1], "wide: lookup_00, lookup_01"),
        "{}",
        chats[1]
    );
    // Its search answers with the schema, and its bridged call runs.
    let searched = wire_messages(&chats[2]);
    let answer = searched.last().expect("the search's answer");
    assert_eq!(answer["role"], "tool");
    assert!(answer["content"].to_string().contains(LOOKUP), "{answer}");
    let called = wire_messages(&chats[3]);
    let result = called.last().expect("the call's answer");
    assert!(
        result["content"].to_string().contains(LOOKED_UP),
        "{result}"
    );
    assert!(stdout(&out).contains("Done."), "{}", stdout(&out));
}
