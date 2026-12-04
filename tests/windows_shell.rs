//! Native captured PowerShell contract (`docs/architecture/windows.md`).
#![cfg(windows)]

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use alter_zero::background::{BackgroundRegistry, BgEvent};
use alter_zero::llm::exec::{RealToolExecutor, ToolExecutor, ToolProgress};
use alter_zero::llm::tools::{ToolCallRequest, ToolOutcome, tool_specs};
use alter_zero::stream::{CancelToken, ToolErrorKind};
use serde_json::{Value, json};

fn call(
    executor: &RealToolExecutor,
    name: &str,
    arguments: Value,
    cancel: &CancelToken,
    on_output: &mut dyn FnMut(ToolProgress<'_>),
) -> ToolOutcome {
    executor.execute(
        &ToolCallRequest {
            id: "native-windows".to_string(),
            name: name.to_string(),
            arguments: arguments.to_string(),
        },
        cancel,
        on_output,
    )
}

fn invoke(executor: &RealToolExecutor, name: &str, arguments: Value) -> ToolOutcome {
    call(executor, name, arguments, &CancelToken::new(), &mut |_| {})
}

#[test]
fn the_windows_catalog_and_executor_use_powershell_not_bash() {
    let specs = tool_specs();
    let shells: Vec<_> = specs
        .iter()
        .filter_map(|spec| spec["function"]["name"].as_str())
        .filter(|name| name.starts_with("bash") || name.starts_with("powershell"))
        .collect();
    assert_eq!(
        shells,
        [
            "powershell",
            "powershellwait",
            "powershellkill",
            "powershelllist"
        ]
    );

    let executor = RealToolExecutor::new();
    let output = invoke(
        &executor,
        "powershell",
        json!({"command": "Write-Output ('café ' + \"東京\"); Write-Output $PWD.Path; exit 7"}),
    );
    assert_eq!(output.exit_code, Some(7), "{output:?}");
    assert!(
        output.output.starts_with("Exit code: 7\ncafé 東京\n"),
        "{output:?}"
    );
    assert!(
        output.output.contains(
            &std::env::current_dir()
                .unwrap()
                .to_string_lossy()
                .into_owned()
        )
    );
    let bash = invoke(
        &executor,
        "bash",
        json!({"command": "Write-Output 'not run'"}),
    );
    assert!(bash.output.contains("unknown tool"), "{bash:?}");
}

fn spawn_descendant() -> &'static str {
    r"$child = Start-Process -FilePath ($PSHOME + '\powershell.exe') -ArgumentList '-NoProfile -NonInteractive -Command Start-Sleep -Seconds 45' -NoNewWindow -PassThru; Write-Output ('DESCENDANT=' + $child.Id)"
}

fn descendant_id(text: &str) -> Option<u32> {
    text.lines()
        .find_map(|line| line.strip_prefix("DESCENDANT=")?.trim().parse().ok())
}

fn assert_gone(pid: u32) {
    let until = Instant::now() + Duration::from_secs(6);
    loop {
        let result = Command::new(alter_zero::subprocess::tool_shell())
            .args(["-NoProfile", "-NonInteractive", "-Command"])
            .arg(format!(
                "if (Get-Process -Id {pid} -ErrorAction SilentlyContinue) {{ exit 1 }}; exit 0"
            ))
            .stdin(Stdio::null())
            .status()
            .unwrap();
        if result.success() {
            return;
        }
        assert!(Instant::now() < until, "descendant {pid} outlived its job");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn within<T: Send + 'static>(run: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(run());
    });
    rx.recv_timeout(Duration::from_secs(20))
        .expect("shell and output pipes settle")
}

#[test]
fn a_clean_exit_reaps_a_descendant_that_inherited_the_console_pipes() {
    let output = within(|| {
        invoke(
            &RealToolExecutor::new(),
            "powershell",
            json!({"command": spawn_descendant()}),
        )
    });
    assert!(output.ok, "{output:?}");
    assert_gone(descendant_id(&output.output).expect("the fixture printed its child's id"));
}

#[test]
fn cancellation_reaps_the_foreground_job_after_it_spawns_a_descendant() {
    let (output, pid) = within(|| {
        let cancel = CancelToken::new();
        let mut pid = None;
        let output = call(
            &RealToolExecutor::new(),
            "powershell",
            json!({"command": format!("{}; $child.WaitForExit()", spawn_descendant())}),
            &cancel,
            &mut |progress| {
                if let ToolProgress::Screen { settled, .. } = progress
                    && let Some(id) = descendant_id(settled)
                {
                    pid = Some(id);
                    cancel.cancel();
                }
            },
        );
        (output, pid)
    });
    assert_eq!(
        output.error_kind,
        Some(ToolErrorKind::Interrupted),
        "{output:?}"
    );
    assert_gone(pid.expect("the live stream carried the descendant id"));
}

#[test]
fn background_sessions_can_be_listed_and_stopped_with_their_descendants() {
    let dir = tempfile::tempdir().unwrap();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let registry = BackgroundRegistry::new(tx, dir.path().to_path_buf());
    let executor = RealToolExecutor::new().with_background(registry.clone());
    let launched = invoke(
        &executor,
        "powershell",
        json!({"command": format!("{}; $child.WaitForExit()", spawn_descendant()), "wait": 0}),
    );
    assert!(
        launched.context_text().contains("powershellwait"),
        "{launched:?}"
    );
    let id = launched.background.as_deref().expect("background id");
    let until = Instant::now() + Duration::from_secs(15);
    let pid = loop {
        match rx.try_recv() {
            Ok(BgEvent::Output { chunk, .. }) if descendant_id(&chunk).is_some() => {
                break descendant_id(&chunk).unwrap();
            }
            Ok(BgEvent::Exited { code, .. }) => panic!("fixture exited before stop: {code:?}"),
            Ok(_) | Err(_) => {
                assert!(Instant::now() < until, "background task must stream output");
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    };
    let list = invoke(&executor, "powershelllist", json!({}));
    assert!(list.output.contains(id), "{list:?}");
    let stopped = invoke(&executor, "powershellkill", json!({"session_id": id}));
    assert!(stopped.output.contains("Stopped (session"), "{stopped:?}");
    assert_gone(pid);
}

#[test]
fn an_expiring_wait_hands_off_the_job_and_wait_reads_its_exit() {
    let dir = tempfile::tempdir().unwrap();
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let registry = BackgroundRegistry::new(tx, dir.path().to_path_buf());
    let executor = RealToolExecutor::new().with_background(registry.clone());
    let marker = dir.path().join("finished.txt");
    let literal = marker.to_string_lossy().replace('\'', "''");
    let output = invoke(
        &executor,
        "powershell",
        json!({
            "command": format!("while (-not (Test-Path -LiteralPath '{literal}')) {{ Start-Sleep -Milliseconds 20 }}; Write-Output 'finished'"),
            "wait": 1,
        }),
    );
    let id = match alter_zero::pty::report::parse_frame(
        output.output.lines().next().unwrap_or_default(),
    ) {
        Some(alter_zero::pty::report::Frame::Running { session, .. }) => session,
        _ => panic!("expected the original job to keep running: {output:?}"),
    };
    assert!(!output.context_text().contains("bashsend"), "{output:?}");
    std::fs::write(Path::new(&marker), b"").unwrap();
    let completed = invoke(
        &executor,
        "powershellwait",
        json!({"session_id": id, "wait": 15}),
    );
    assert!(
        completed.ok && completed.output.contains("finished"),
        "{completed:?}"
    );
    assert_eq!(completed.exit_code, Some(0));
}
