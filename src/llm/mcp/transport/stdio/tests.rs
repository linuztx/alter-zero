#[cfg(unix)]
use super::super::ServerReply;
use super::super::fixture::LONG;
#[cfg(unix)]
use super::super::fixture::{Heard, ear, let_go, next_question};
use super::super::{MAX_ANSWERS, Transport};
use super::*;
#[cfg(unix)]
use crate::mcp::RpcError;
use crate::stream::CancelToken;
use serde_json::json;

/// The command a tier launches, configured the way a stdio server's is.
#[cfg(unix)]
fn configured(env: &BTreeMap<String, String>) -> Command {
    let mut cmd = crate::subprocess::command_for(
        &crate::subprocess::DetachTier::SetsidBinary,
        &exec_line("codex", &["mcp-server".to_string()]),
    );
    stdio_configure(env, None)(&mut cmd);
    cmd
}

#[cfg(unix)]
#[test]
fn a_stdio_server_never_inherits_the_herdr_pane() {
    // A server can be an agent of its own (`codex mcp-server`), whose
    // herdr hook would take the TUI's pane over (`docs/cli/herdr.md`).
    let pane = std::ffi::OsStr::new(crate::herdr::PANE_ID_ENV);
    let command = configured(&BTreeMap::new());
    assert!(
        command
            .get_envs()
            .any(|(name, value)| name == pane && value.is_none()),
        "{:?}",
        command.get_envs().collect::<Vec<_>>()
    );
    // What the server's own config sets is still what it gets.
    let env = BTreeMap::from([(crate::herdr::PANE_ID_ENV.to_string(), "w1:p9".to_string())]);
    let command = configured(&env);
    assert!(
        command
            .get_envs()
            .any(|(name, value)| name == pane && value == Some(std::ffi::OsStr::new("w1:p9")))
    );
}

#[cfg(unix)]
#[test]
fn the_launch_line_execs_the_command_quoted_for_the_shell() {
    assert_eq!(
        exec_line("npx", &["-y".into(), "@scope/pkg@1.2".into()]),
        "exec npx -y @scope/pkg@1.2"
    );
    assert_eq!(
        exec_line("my server", &["it's".into(), String::new(), "$HOME".into()]),
        r"exec 'my server' 'it'\''s' '' '$HOME'"
    );
}

/// A scripted stdio server: a `sh` process that ignores its stdin and
/// prints canned responses for ids 1 and 2 (our ids are deterministic).
#[cfg(unix)]
fn scripted_stdio(lines: &[&str]) -> Transport {
    let prints = lines
        .iter()
        .map(|l| format!("printf '%s\\n' '{l}'; "))
        .collect::<String>();
    let server = StdioTransport::spawn(
        "sh",
        &[
            "-c".to_string(),
            format!("cat > /dev/null & {prints}sleep 5"),
        ],
        &BTreeMap::new(),
        None,
        None,
    )
    .expect("spawn sh");
    Transport::Stdio(server)
}

#[cfg(unix)]
#[test]
fn stdio_requests_match_responses_by_id_even_out_of_order() {
    let t = scripted_stdio(&[
        r#"{"jsonrpc":"2.0","method":"notifications/noise"}"#,
        r#"{"jsonrpc":"2.0","id":2,"result":{"second":true}}"#,
        r#"{"jsonrpc":"2.0","id":1,"result":{"first":true}}"#,
    ]);
    let cancel = CancelToken::new();
    let first = t
        .request("one", Value::Null, Duration::from_secs(5), &cancel)
        .expect("first");
    assert_eq!(first, json!({"first": true}));
    // Id 2 was parked while we waited for id 1.
    let second = t
        .request("two", Value::Null, Duration::from_secs(5), &cancel)
        .expect("second");
    assert_eq!(second, json!({"second": true}));
}

/// An answer that can't be read is still the answer. Its request fails with
/// it, where one taken for noise on the stream left the request waiting out
/// its whole budget.
#[cfg(unix)]
#[test]
fn an_answer_that_cant_be_read_fails_its_request_at_once() {
    let t = scripted_stdio(&[r#"{"jsonrpc":"2.0","id":1,"result":{"text":"half \ud83d"}}"#]);
    let error = t
        .request(
            "one",
            Value::Null,
            Duration::from_secs(3),
            &CancelToken::new(),
        )
        .unwrap_err();
    assert!(
        matches!(&error, TransportError::Failed(why) if why.contains("can't be read")),
        "{error:?}"
    );
}

#[cfg(unix)]
#[test]
fn stdio_rpc_errors_and_exits_surface() {
    let t = scripted_stdio(&[
        r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32601,"message":"no such method"}}"#,
    ]);
    let cancel = CancelToken::new();
    let err = t
        .request("nope", Value::Null, Duration::from_secs(5), &cancel)
        .unwrap_err();
    assert_eq!(
        err,
        TransportError::Rpc(RpcError {
            code: -32601,
            message: "no such method".to_string(),
            data: None,
        })
    );

    // A dead server (stderr retained) reads as "exited: {tail}".
    let dead = StdioTransport::spawn(
        "sh",
        &["-c".to_string(), "echo boom >&2; exit 1".to_string()],
        &BTreeMap::new(),
        None,
        None,
    )
    .map(Transport::Stdio)
    .expect("spawn");
    std::thread::sleep(Duration::from_millis(200));
    let err = dead
        .request("x", Value::Null, Duration::from_secs(2), &cancel)
        .unwrap_err();
    match err {
        TransportError::Failed(detail) => assert!(detail.contains("boom"), "{detail}"),
        other => panic!("unexpected: {other:?}"),
    }
}

#[cfg(unix)]
#[test]
fn stdio_cancel_and_timeout_stop_the_wait() {
    let t = scripted_stdio(&[]);
    let cancel = CancelToken::new();
    cancel.cancel();
    assert_eq!(
        t.request("x", Value::Null, Duration::from_secs(5), &cancel),
        Err(TransportError::Cancelled)
    );
    let cancel = CancelToken::new();
    let started = Instant::now();
    assert_eq!(
        t.request("x", Value::Null, Duration::from_millis(80), &cancel),
        Err(TransportError::Timeout)
    );
    assert!(started.elapsed() < Duration::from_secs(2));
}

/// A `sh` server running `script`, its stdin piped to it — for the
/// fixtures that read what the client wrote.
#[cfg(unix)]
fn stdio_script(script: &str) -> Transport {
    let server = StdioTransport::spawn(
        "sh",
        &["-c".to_string(), script.to_string()],
        &BTreeMap::new(),
        None,
        crate::subprocess::test_detach_helper(),
    )
    .expect("spawn sh");
    Transport::Stdio(server)
}

/// A file in a fresh temp dir, for a fixture to write what it saw.
#[cfg(unix)]
fn fixture_file(name: &str) -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join(name);
    (dir, path)
}

#[cfg(unix)]
fn wait_for_file(path: &std::path::Path, needle: &str) -> String {
    for _ in 0..200 {
        if let Ok(text) = std::fs::read_to_string(path)
            && text.contains(needle)
        {
            return text;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    std::fs::read_to_string(path).unwrap_or_default()
}

/// On stdio there is no stream to close: a request given up on — Esc or
/// its deadline — "MUST" be cancelled with `notifications/cancelled`
/// naming it, or the server keeps working on a call nobody awaits.
#[cfg(unix)]
#[test]
fn a_request_given_up_on_is_cancelled_on_the_server() {
    let (_dir, seen) = fixture_file("seen");
    let t = stdio_script(&format!("cat > '{}'", seen.display()));
    let outcome = t.request(
        "tools/call",
        json!({"name": "slow"}),
        Duration::from_millis(200),
        &CancelToken::new(),
    );
    assert_eq!(outcome, Err(TransportError::Timeout));
    let text = wait_for_file(&seen, "notifications/cancelled");
    let cancelled = text
        .lines()
        .find(|line| line.contains("notifications/cancelled"))
        .unwrap_or_else(|| panic!("never cancelled: {text}"));
    let cancelled: Value = serde_json::from_str(cancelled).unwrap();
    assert_eq!(cancelled["params"]["requestId"], json!(1));
    // And a turn already cancelled sends nothing at all.
    let cancel = CancelToken::new();
    cancel.cancel();
    assert_eq!(
        t.request("tools/call", json!({}), Duration::from_secs(1), &cancel),
        Err(TransportError::Cancelled)
    );
    std::thread::sleep(Duration::from_millis(100));
    let text = std::fs::read_to_string(&seen).unwrap_or_default();
    assert_eq!(text.matches("tools/call").count(), 1, "{text}");
}

/// A server that stops reading its stdin (busy in a synchronous tool)
/// fills the pipe; a request bigger than the pipe used to block the
/// turn's thread in `write_all` for good, Esc and deadline alike.
#[cfg(unix)]
#[test]
fn a_server_that_stops_reading_cannot_wedge_a_call() {
    let t = stdio_script("sleep 30");
    let big = "x".repeat(512 * 1024);
    let started = Instant::now();
    let outcome = t.request(
        "tools/call",
        json!({"name": "t", "arguments": {"blob": big}}),
        Duration::from_millis(500),
        &CancelToken::new(),
    );
    assert_eq!(outcome, Err(TransportError::Timeout));
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "{:?}",
        started.elapsed()
    );
}

/// A call that waits behind one the server hasn't read yet, and is given up
/// on there, never goes out: the server would run it once it reads on.
#[cfg(unix)]
#[test]
fn a_call_given_up_on_before_it_went_out_never_does() {
    let (dir, seen) = fixture_file("seen");
    let go = dir.path().join("go");
    let t = stdio_script(&format!(
        "while [ ! -e '{}' ]; do sleep 0.02; done; cat > '{}'",
        go.display(),
        seen.display()
    ));
    let call = |name: &str, blob: usize, wait: u64, cancel: &CancelToken| {
        let arguments = json!({"blob": "x".repeat(blob)});
        t.request(
            "tools/call",
            json!({"name": name, "arguments": arguments}),
            Duration::from_millis(wait),
            cancel,
        )
    };
    // More than a pipe holds: it is begun, and the rest waits behind it.
    let never = CancelToken::new();
    assert_eq!(
        call("begun", 512 * 1024, 200, &never),
        Err(TransportError::Timeout)
    );
    assert_eq!(call("late", 0, 50, &never), Err(TransportError::Timeout));
    let esc = CancelToken::new();
    let escaped = std::thread::scope(|scope| {
        let calling = scope.spawn(|| call("escaped", 0, 5_000, &esc));
        std::thread::sleep(Duration::from_millis(50));
        esc.cancel();
        calling.join().expect("it returned")
    });
    assert_eq!(escaped, Err(TransportError::Cancelled));
    t.notify(
        "notifications/last",
        json!({}),
        Duration::from_secs(1),
        &never,
    )
    .expect("queued");

    std::fs::write(&go, "").expect("the server reads on");
    let text = wait_for_file(&seen, "notifications/last");
    let sent: Vec<Value> = text
        .lines()
        .map(|line| serde_json::from_str(line).expect("a message"))
        .collect();
    let said: Vec<(&str, &Value)> = sent
        .iter()
        .map(|message| {
            let of = match message["method"].as_str() {
                Some("tools/call") => &message["params"]["name"],
                _ => &message["params"]["requestId"],
            };
            (message["method"].as_str().unwrap_or_default(), of)
        })
        .collect();
    assert_eq!(
        said,
        [
            ("tools/call", &json!("begun")),
            ("notifications/cancelled", &json!(1)),
            ("notifications/last", &Value::Null),
        ]
    );
}

/// One line of bytes that aren't UTF-8 (a log line in Latin-1) used to
/// end the reader thread, and with it the session.
#[cfg(unix)]
#[test]
fn invalid_utf8_on_stdout_does_not_end_the_session() {
    let t = stdio_script(
        r#"cat > /dev/null & printf '\377\376 not utf-8\n'; printf '%s\n' '{"jsonrpc":"2.0","id":1,"result":{"ok":true}}'; sleep 5"#,
    );
    let answer = t
        .request(
            "x",
            Value::Null,
            Duration::from_secs(5),
            &CancelToken::new(),
        )
        .expect("still talking");
    assert_eq!(answer, json!({"ok": true}));
}

/// A legacy server may `ping` before it answers, waiting for the reply
/// — JSON-RPC's "MUST reply". Unanswered, the request sat out its whole
/// deadline.
#[cfg(unix)]
#[test]
fn a_legacy_ping_on_stdio_is_answered() {
    let t = stdio_script(
        r#"read -r request
printf '%s\n' '{"jsonrpc":"2.0","id":"p1","method":"ping"}'
read -r pong
case "$pong" in
  *'"id":"p1"'*'"result":{}'*) printf '%s\n' '{"jsonrpc":"2.0","id":1,"result":{"ponged":true}}' ;;
esac
sleep 5"#,
    );
    let answer = t
        .request(
            "tools/call",
            json!({}),
            Duration::from_secs(5),
            &CancelToken::new(),
        )
        .expect("answered after the pong");
    assert_eq!(answer, json!({"ponged": true}));
}

/// A stdio server is a process of its own session, with no controlling
/// terminal — the bug class `docs/tools/tty-detach.md` fixed for shells: a
/// server running `sudo` or an SSH prompt opened `/dev/tty` and read the
/// keystrokes meant for the TUI.
#[cfg(target_os = "linux")]
#[test]
fn a_stdio_server_leads_its_own_session() {
    let t = stdio_script(
        r#"read -r request
sid=$(cut -d' ' -f6 /proc/$$/stat)
printf '{"jsonrpc":"2.0","id":1,"result":{"pid":%s,"sid":%s}}\n' "$$" "$sid"
sleep 5"#,
    );
    let answer = t
        .request(
            "x",
            Value::Null,
            Duration::from_secs(5),
            &CancelToken::new(),
        )
        .expect("answer");
    assert_eq!(answer["pid"], answer["sid"], "{answer}");
}

/// Shutdown is the spec's order — close stdin, let the server exit on
/// its own, then SIGTERM, then SIGKILL — and takes the whole process
/// group: `npx`/`uvx` wrappers run the real server as a grandchild.
#[cfg(unix)]
#[test]
fn shutdown_closes_input_first_and_takes_the_whole_group() {
    let (_dir, seen) = fixture_file("events");
    // On EOF the server takes a moment to wind down, then exits on its
    // own — which only a stop that waits before it signals lets it do.
    let script = format!(
        r#"sleep 30 &
echo "child $!" > '{seen}'
while IFS= read -r line; do :; done
sleep 0.2
echo clean >> '{seen}'"#,
        seen = seen.display()
    );
    let t = stdio_script(&script);
    let text = wait_for_file(&seen, "child");
    let grandchild: i32 = text
        .split_whitespace()
        .nth(1)
        .and_then(|pid| pid.parse().ok())
        .expect("the background child's pid");
    t.shutdown(Duration::from_secs(2));
    let events = std::fs::read_to_string(&seen).unwrap();
    assert!(
        events.contains("clean"),
        "never exited on its own: {events}"
    );
    #[cfg(unix)]
    {
        let pid = rustix::process::Pid::from_raw(grandchild).unwrap();
        let mut gone = false;
        for _ in 0..100 {
            if rustix::process::test_kill_process(pid).is_err() {
                gone = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(gone, "the server's background child outlived it");
    }
}

#[test]
fn windows_mcp_search_respects_the_entrys_path_regardless_of_case() {
    let env = BTreeMap::from([("pAtH".to_string(), "server-only-search-path".to_string())]);
    assert_eq!(windows_path_override(&env), Some("server-only-search-path"));
    let env = BTreeMap::from([
        ("PATH".to_string(), "ignored".to_string()),
        ("Path".to_string(), String::new()),
    ]);
    assert_eq!(
        windows_path_override(&env),
        Some(""),
        "an empty override does not fall back"
    );
    assert_eq!(windows_path_override(&BTreeMap::new()), None);
}

#[cfg(windows)]
#[test]
fn windows_mcp_fixture() {
    // Re-exec this test binary as an argv-aware server, not a shell. It
    // also runs in the ordinary suite, where it has nothing to serve.
    let Some(tag) = std::env::var_os("AZ_TEST_MCP_STDIO") else {
        return;
    };
    let args: Vec<_> = std::env::args()
        .skip_while(|arg| arg != "--")
        .skip(1)
        .collect();
    let mut line = String::new();
    std::io::stdin().read_line(&mut line).unwrap();
    let request: Value = serde_json::from_str(&line).unwrap();
    let answer = json!({"jsonrpc":"2.0", "id":request["id"], "result": {
        "args": args,
        "tag": tag.to_str(),
        "cwd": std::env::current_dir().unwrap(),
        "method": request["method"],
        "params": request["params"],
    }});
    // libtest may already have printed a "test …" prefix.
    println!("\n{answer}");
    // EOF is the graceful shutdown signal; acknowledge it in the cwd.
    std::io::copy(&mut std::io::stdin().lock(), &mut std::io::sink()).unwrap();
    std::fs::write("stdio closed", "done").unwrap();
}

#[cfg(windows)]
#[test]
fn windows_mcp_round_trips_argv_env_cwd_and_graceful_shutdown() {
    let exe = std::env::current_exe().unwrap();
    let cwd = tempfile::Builder::new()
        .prefix("MCP work ")
        .tempdir()
        .unwrap();
    let env = BTreeMap::from([
        (
            "pAtH".into(),
            exe.parent().unwrap().to_str().unwrap().into(),
        ),
        ("AZ_TEST_MCP_STDIO".into(), "東京".into()),
    ]);
    let fixture = concat!("llm::mcp::transport::stdio::tests::", "windows_mcp_fixture");
    let words = [
        "",
        "it's $HOME & %PATH%",
        r#"a "quote""#,
        "path with spaces\\",
        "café",
    ];
    let args: Vec<_> = ["--exact", fixture, "--nocapture", "--"]
        .into_iter()
        .chain(words)
        .map(str::to_owned)
        .collect();
    let transport = StdioTransport::spawn(
        exe.file_name().unwrap().to_str().unwrap(),
        &args,
        &env,
        Some(cwd.path()),
        None,
    )
    .map(Transport::Stdio)
    .unwrap_or_else(|err| panic!("fixture launch: {err}"));
    let answer = transport
        .request(
            "probe",
            json!({"value":"café"}),
            Duration::from_secs(10),
            &CancelToken::new(),
        )
        .unwrap();
    assert_eq!(answer["args"], json!(words));
    assert_eq!(answer["tag"], "東京");
    let child_cwd: std::path::PathBuf = serde_json::from_value(answer["cwd"].clone()).unwrap();
    assert_eq!(
        child_cwd.canonicalize().unwrap(),
        cwd.path().canonicalize().unwrap()
    );
    assert_eq!(answer["method"], "probe");
    assert_eq!(answer["params"], json!({"value":"café"}));
    transport.shutdown(Duration::from_secs(5));
    assert!(cwd.path().join("stdio closed").is_file());
}

#[cfg(windows)]
#[test]
fn windows_mcp_only_resolves_exe_files_in_the_selected_location() {
    let cwd = tempfile::tempdir().unwrap();
    let on_path = tempfile::tempdir().unwrap();
    let paths = std::env::join_paths([std::path::Path::new("."), on_path.path()]).unwrap();
    for file in ["probe.cmd", "probe.EXE"] {
        std::fs::write(on_path.path().join(file), "fixture").unwrap();
    }
    std::fs::write(cwd.path().join("relative.exe"), "fixture").unwrap();
    let resolve = |name| windows_server_program(name, Some(cwd.path()), Some(&paths));
    assert_eq!(resolve("probe").unwrap(), on_path.path().join("probe.exe"));
    assert_eq!(
        resolve(r".\relative.exe").unwrap(),
        cwd.path().join("relative.exe")
    );
    assert!(resolve("relative").is_err(), "no implicit cwd fallback");
    assert!(
        resolve("probe.cmd")
            .unwrap_err()
            .to_string()
            .contains(".cmd and .bat")
    );
    assert!(
        windows_server_program(
            "probe.exe",
            Some(cwd.path()),
            Some(std::ffi::OsStr::new(""))
        )
        .is_err()
    );
}

#[test]
fn a_spawn_failure_names_the_command() {
    match StdioTransport::spawn(
        "definitely-not-a-real-binary-xyz",
        &[],
        &BTreeMap::new(),
        None,
        None,
    ) {
        Err(TransportError::Failed(detail)) => {
            assert!(detail.contains("definitely-not-a-real-binary-xyz"));
        }
        Err(other) => panic!("unexpected error: {other:?}"),
        Ok(_) => panic!("unexpectedly spawned"),
    }
}

/// A server that `ping`s with nothing asked of it is answered all the same:
/// what it says is read whether or not a request waits.
#[cfg(unix)]
#[test]
fn a_legacy_ping_between_calls_is_answered() {
    let (_dir, seen) = fixture_file("seen");
    let _t = stdio_script(&format!(
        r#"printf '%s\n' '{{"jsonrpc":"2.0","id":0,"method":"ping"}}'
cat > '{}'"#,
        seen.display()
    ));
    let answered = wait_for_file(&seen, "result");
    assert_eq!(answered.trim(), r#"{"jsonrpc":"2.0","id":0,"result":{}}"#);
}

/// A call that takes its time holds nothing else up: requests wait beside
/// each other, each for its own answer.
#[cfg(unix)]
#[test]
fn a_quick_request_is_answered_while_a_slow_one_waits() {
    // The first request is only answered once the second has been.
    let t = stdio_script(
        r#"read -r slow
read -r quick
printf '%s\n' '{"jsonrpc":"2.0","id":2,"result":"quick"}'
read -r done
printf '%s\n' '{"jsonrpc":"2.0","id":1,"result":"slow"}'
sleep 5"#,
    );
    let t = &t;
    std::thread::scope(|scope| {
        let slow = scope.spawn(|| t.request("slow", json!({}), LONG, &CancelToken::new()));
        // The second only once the first is on its way, for their ids.
        while requests_sent(t) < 1 {
            std::thread::sleep(Duration::from_millis(5));
        }
        let quick = t.request("quick", json!({}), LONG, &CancelToken::new());
        assert_eq!(quick, Ok(json!("quick")));
        t.notify("done", Value::Null, LONG, &CancelToken::new())
            .expect("told");
        assert_eq!(slow.join().expect("no panic"), Ok(json!("slow")));
    });
}

/// How many requests a stdio transport has sent.
#[cfg(unix)]
fn requests_sent(t: &Transport) -> u64 {
    match t {
        Transport::Stdio(t) => t.line.inbox.answers.sent(),
        Transport::Http(_) | Transport::Sse(_) => unreachable!("a stdio fixture"),
    }
}

/// A legacy server asks the user something mid-call: the question reaches
/// the ear, its answer the server, and the time the user took is not the
/// call's.
#[cfg(unix)]
#[test]
fn a_question_mid_call_is_put_to_the_user() {
    let t = stdio_script(
        r#"read -r request
printf '%s\n' '{"jsonrpc":"2.0","id":0,"method":"elicitation/create","params":{"message":"Sure?"}}'
read -r answer
printf '{"jsonrpc":"2.0","id":1,"result":%s}\n' "$answer"
sleep 5"#,
    );
    let (ear, hears) = ear();
    t.listen(ear, None);
    let t = &t;
    std::thread::scope(|scope| {
        let call = scope.spawn(|| {
            t.request(
                "tools/call",
                json!({}),
                Duration::from_millis(1500),
                &CancelToken::new(),
            )
        });
        let (asked, reply) = next_question(&hears);
        assert_eq!(asked.params["message"], "Sure?");
        // The user takes longer than the call was given.
        std::thread::sleep(Duration::from_millis(1700));
        reply.give(Ok(json!({"action": "accept", "content": {}})));
        let answer = call.join().expect("no panic").expect("answered");
        assert_eq!(answer["id"], 0);
        assert_eq!(answer["result"]["action"], "accept");
    });
}

/// A legacy server that asks the user something once it is written to, and
/// then does `more`; and the question, whose way back somebody holds.
#[cfg(unix)]
fn stdio_server_asking(more: &str) -> (Transport, mpsc::Receiver<Heard>, ServerReply) {
    let t = stdio_script(&format!(
        r#"read -r request
printf '%s\n' '{{"jsonrpc":"2.0","id":0,"method":"elicitation/create","params":{{"message":"Sure?"}}}}'
{more}"#
    ));
    let (ear, hears) = ear();
    t.listen(ear, None);
    t.notify("ask", Value::Null, LONG, &CancelToken::new())
        .expect("sent");
    let (_, reply) = next_question(&hears);
    (t, hears, reply)
}

/// What a server asked is over when it exits, though whoever shows the
/// question holds the way back to it.
#[cfg(unix)]
#[test]
fn a_server_that_exits_takes_its_question_with_it() {
    let (t, hears, _reply) = stdio_server_asking("read -r more");
    t.notify("leave", Value::Null, LONG, &CancelToken::new())
        .expect("sent");
    assert!(let_go(&hears));
}

/// So it is as soon as the connection is let go of, whatever its server
/// still has to do before it exits.
#[cfg(unix)]
#[test]
fn a_connection_let_go_of_takes_its_question_with_it() {
    let (t, _hears, _reply) = stdio_server_asking("sleep 5");
    let Transport::Stdio(server) = t else {
        panic!("not a stdio server");
    };
    let line = Arc::clone(&server.line);
    drop(server);
    assert!(line.inbox.ears.get().is_none());
}

/// A stdin nobody reads until the gate is gone.
struct Unread {
    gate: mpsc::Receiver<()>,
    read: Arc<Mutex<Vec<u8>>>,
}

impl Write for Unread {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let _ = self.gate.recv();
        lock(&self.read).extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// A server that writes requests and never reads what it is answered has
/// only so many answers waiting for it.
#[test]
fn a_server_that_reads_no_answers_has_only_so_many_waiting() {
    let (gate, shut) = mpsc::channel();
    let read = Arc::new(Mutex::new(Vec::new()));
    let line = Arc::new(Line {
        writer: Mutex::new(Some(write_messages(Unread {
            gate: shut,
            read: Arc::clone(&read),
        }))),
        inbox: Inbox::default(),
        legacy: AtomicBool::new(true),
    });
    for id in 0..3 * MAX_ANSWERS {
        line.read(json!({"jsonrpc": "2.0", "id": id, "method": "ping"}).to_string());
    }
    assert_eq!(line.inbox.ears.room.available_permits(), 0);
    drop(gate);
    // Every one it has room for is written by the time there is room again.
    let started = Instant::now();
    while line.inbox.ears.room.available_permits() < MAX_ANSWERS {
        assert!(started.elapsed() < LONG, "never written");
        std::thread::sleep(POLL);
    }
    let read = String::from_utf8(lock(&read).clone()).expect("text");
    assert_eq!(read.lines().count(), MAX_ANSWERS);
}

/// A message is the text its bytes are: valid UTF-8 kept as it came,
/// invalid bytes each a replacement character — what decoding every
/// message lossily gave, without copying the valid ones to get it.
#[test]
fn a_message_reads_as_the_text_its_bytes_are() {
    let bytes = b"{\"a\":\"\xc3\xa9\"}\r\n\xff\xfe not utf-8\n\nlast".to_vec();
    let mut reader = std::io::Cursor::new(bytes.clone());
    let mut lines = Vec::new();
    while let Some(line) = read_line_capped(&mut reader, 64).expect("reads") {
        lines.push(line);
    }
    let lossily: Vec<String> = bytes
        .split(|b| *b == b'\n')
        .map(|line| String::from_utf8_lossy(line).into_owned())
        .collect();
    assert_eq!(lines, lossily);
    assert_eq!(lines[1], "\u{fffd}\u{fffd} not utf-8");
    // Over the cap is an error, not a cut message.
    let mut long = std::io::Cursor::new(b"0123456789\n".to_vec());
    assert!(read_line_capped(&mut long, 4).is_err());
}
