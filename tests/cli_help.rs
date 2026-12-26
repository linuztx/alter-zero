//! Integration proof of the `--help` page, the `[PROMPT]` grammar's errors
//! and the version line (`docs/cli/cli.md`) against the **real built binary**
//! (the `detached_exec.rs` pattern — cargo hands the path as
//! `CARGO_BIN_EXE_alter-zero`). Offline and deterministic: every invocation
//! here prints and exits before the terminal boots, and the pipes cargo
//! attaches are exactly the non-terminal streams the colour rule must
//! answer with plain text.

#[cfg(unix)]
#[path = "support/stuck.rs"]
mod stuck;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use alter_zero::cli::{self, HelpPage, HelpStyle};

/// The TUI binary this test run just built.
fn bin() -> PathBuf {
    #[cfg(unix)]
    stuck::watch();
    PathBuf::from(env!("CARGO_BIN_EXE_alter-zero"))
}

/// Run `alter-zero …` with its stdio piped (so nothing is a terminal).
fn run(args: &[&str]) -> Output {
    run_program(&bin(), args)
}

/// Run the binary as `program` — itself, or a link to it — with its stdio
/// piped.
fn run_program(program: &Path, args: &[&str]) -> Output {
    Command::new(program)
        .args(args)
        // The sessions dir is never reached by these paths, but keep the
        // process off the developer's real config home regardless.
        .env(
            "ALTER_ZERO_CONFIG_DIR",
            std::env::temp_dir().join("alter-zero-cli-help-tests"),
        )
        .env_remove("NO_COLOR")
        .output()
        .expect("binary runs")
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).to_string()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).to_string()
}

#[test]
fn piped_help_is_the_plain_main_page_byte_for_byte() {
    for flag in ["--help", "-h"] {
        let out = run(&[flag]);
        assert!(out.status.success(), "{}", stderr(&out));
        // `println!` supplies the one trailing newline; no escapes off a tty.
        assert_eq!(
            stdout(&out),
            format!(
                "{}\n",
                cli::help(HelpPage::Main, HelpStyle::Plain, "alter-zero")
            )
        );
        assert!(!stdout(&out).contains('\x1b'), "no escapes on a pipe");
        assert!(stderr(&out).is_empty(), "{}", stderr(&out));
    }
}

#[test]
fn the_help_page_opens_on_the_product_name_and_names_the_prompt() {
    let text = stdout(&run(&["--help"]));
    assert_eq!(text.lines().next(), Some(alter_zero::APP_NAME));
    assert!(
        text.contains("Usage: alter-zero [OPTIONS] [PROMPT]"),
        "{text}"
    );
    assert!(text.contains("\nArguments:\n  [PROMPT]"), "{text}");
    assert!(text.contains("\nCommands:\n  mcp"), "{text}");
    assert!(text.contains("\nOptions:\n  -c, --continue"), "{text}");
}

#[test]
fn piped_mcp_help_is_the_plain_mcp_page() {
    let out = run(&["mcp", "--help"]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        stdout(&out),
        format!(
            "{}\n",
            cli::help(HelpPage::Mcp, HelpStyle::Plain, "alter-zero")
        )
    );
    assert_eq!(stdout(&out).lines().next(), Some("alter-zero mcp"));
}

#[test]
fn version_prints_the_bin_name_and_version() {
    let out = run(&["--version"]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        stdout(&out),
        format!("alter-zero {}\n", env!("CARGO_PKG_VERSION"))
    );
}

/// Run as `az`, a link to the binary — the short command the installer adds
/// beside `alter-zero` (`docs/distribution/release.md`) — every page and
/// usage error names `az`, the command that was typed; the version line
/// names the package, whatever ran it.
#[cfg(unix)]
#[test]
fn run_as_az_the_pages_and_the_usage_errors_name_az() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let az = dir.path().join("az");
    std::os::unix::fs::symlink(bin(), &az).expect("a link to the binary");

    let out = run_program(&az, &["--help"]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        stdout(&out),
        format!("{}\n", cli::help(HelpPage::Main, HelpStyle::Plain, "az"))
    );
    assert!(
        stdout(&out).contains("\nUsage: az [OPTIONS] [PROMPT]\n"),
        "{}",
        stdout(&out)
    );
    let mcp = stdout(&run_program(&az, &["mcp", "--help"]));
    assert_eq!(mcp.lines().next(), Some("az mcp"), "{mcp}");
    let plugin = stdout(&run_program(&az, &["plugin", "--help"]));
    assert_eq!(plugin.lines().next(), Some("az plugin"), "{plugin}");

    let out = run_program(&az, &["--frobnicate"]);
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(
        stderr(&out),
        format!(
            "{}\n",
            cli::usage_error(
                HelpPage::Main,
                "unrecognized argument: --frobnicate",
                HelpStyle::Plain,
                "az"
            )
        )
    );
    let out = run_program(&az, &["mcp", "add"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(
        stderr(&out).contains("\nUsage: az mcp add "),
        "{}",
        stderr(&out)
    );
    // A usage error found after parsing (a system prompt flag's value)
    // names it too.
    let out = run_program(&az, &["--system-prompt", " "]);
    assert_eq!(out.status.code(), Some(2));
    assert!(
        stderr(&out).contains("\nUsage: az [OPTIONS] [PROMPT]\n"),
        "{}",
        stderr(&out)
    );

    let out = run_program(&az, &["--version"]);
    assert_eq!(
        stdout(&out),
        format!("alter-zero {}\n", env!("CARGO_PKG_VERSION"))
    );
}

#[cfg(windows)]
#[test]
fn windows_update_protects_builds_and_managed_installs_before_checking() {
    let root = tempfile::tempdir().unwrap();
    for (folder, name, advice) in [
        (
            "target/x86_64-pc-windows-msvc/dist",
            "alter-zero",
            "git pull",
        ),
        ("node_modules/alter-zero/bin", "az", "npm install -g"),
    ] {
        let dir = root.path().join(folder);
        std::fs::create_dir_all(&dir).unwrap();
        let program = dir.join(format!("{name}.exe"));
        std::fs::copy(bin(), &program).unwrap();
        let out = Command::new(program)
            .arg("update")
            .env("ALTER_ZERO_UPDATE_URL", "invalid://no-network")
            .output()
            .unwrap();
        let text = stderr(&out);
        assert_eq!(out.status.code(), Some(1), "{text}");
        assert!(stdout(&out).is_empty());
        assert!(text.starts_with(&format!("{name} update:")), "{text}");
        assert!(text.contains(advice), "{text}");
    }
}

#[test]
fn a_grammar_error_is_the_clap_shaped_trailer_on_stderr_with_exit_2() {
    let out = run(&["--frobnicate"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(
        stdout(&out).is_empty(),
        "nothing on stdout: {}",
        stdout(&out)
    );
    assert_eq!(
        stderr(&out),
        format!(
            "{}\n",
            cli::usage_error(
                HelpPage::Main,
                "unrecognized argument: --frobnicate",
                HelpStyle::Plain,
                "alter-zero"
            )
        )
    );
    let text = stderr(&out);
    assert!(text.starts_with("error: "), "{text}");
    assert!(
        text.contains("\nUsage: alter-zero [OPTIONS] [PROMPT]\n"),
        "{text}"
    );
    assert!(
        text.ends_with("For more information, try '--help'.\n"),
        "{text}"
    );
    assert!(!text.contains('\x1b'), "no escapes on a pipe");
}

#[test]
fn two_positionals_name_the_second_with_the_quote_hint() {
    let out = run(&["fix", "the bug"]);
    assert_eq!(out.status.code(), Some(2));
    let text = stderr(&out);
    assert!(
        text.contains("error: unexpected argument: the bug"),
        "{text}"
    );
    assert!(text.contains("quote the prompt"), "{text}");
}

#[test]
fn a_prompt_with_the_bare_picker_is_refused() {
    let out = run(&["fix it", "--resume"]);
    assert_eq!(out.status.code(), Some(2));
    let text = stderr(&out);
    assert!(
        text.contains("error: --resume needs a session id"),
        "{text}"
    );
    assert!(text.contains("--continue"), "{text}");
}

#[test]
fn a_blank_prompt_is_refused() {
    let out = run(&["   "]);
    assert_eq!(out.status.code(), Some(2));
    assert!(
        stderr(&out).contains("error: the prompt is empty"),
        "{}",
        stderr(&out)
    );
}

#[test]
fn an_mcp_grammar_error_carries_the_mcp_usage_block() {
    let out = run(&["mcp", "add"]);
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(
        stderr(&out),
        format!(
            "{}\n",
            cli::usage_error(
                HelpPage::Mcp,
                "mcp add needs a server name",
                HelpStyle::Plain,
                "alter-zero"
            )
        )
    );
}

// ===== the system prompt flags (docs/context/system-prompt.md) =====

/// A grammar error of the system prompt flags: exit 2, the usage trailer
/// with `message`, nothing on stdout.
fn assert_usage_error(args: &[&str], message: &str) {
    let out = run(args);
    assert_eq!(out.status.code(), Some(2), "{args:?}: {}", stderr(&out));
    assert!(stdout(&out).is_empty(), "{args:?}: {}", stdout(&out));
    assert_eq!(
        stderr(&out),
        format!(
            "{}\n",
            cli::usage_error(HelpPage::Main, message, HelpStyle::Plain, "alter-zero")
        ),
        "{args:?}"
    );
}

#[test]
fn a_system_prompt_flag_with_no_value_is_a_usage_error() {
    assert_usage_error(&["--system-prompt"], "--system-prompt needs a value");
    assert_usage_error(
        &["--append-system-prompt", "-p"],
        "--append-system-prompt needs a value (attach text that starts with a dash: \
         --append-system-prompt=\"-…\")",
    );
}

#[test]
fn both_flags_of_a_system_prompt_pair_are_a_usage_error() {
    assert_usage_error(
        &["--system-prompt", "a", "--system-prompt-file", "b"],
        "pass at most one of --system-prompt / --system-prompt-file",
    );
    assert_usage_error(
        &["--append-system-prompt=a", "--append-system-prompt-file=b"],
        "pass at most one of --append-system-prompt / --append-system-prompt-file",
    );
}

#[test]
fn a_blank_system_prompt_is_a_usage_error() {
    assert_usage_error(&["--system-prompt", "   "], "--system-prompt needs a value");
    assert_usage_error(
        &["--append-system-prompt="],
        "--append-system-prompt needs a value",
    );
}

#[test]
fn an_unreadable_system_prompt_file_fails_before_any_interface_starts() {
    // No `-p`: were the interface to start first, a piped stdout would end
    // in its terminal error instead of this line.
    let dir = tempfile::tempdir().expect("a temp dir");
    let missing = dir.path().join("missing prompt.md");
    let path = missing.to_str().expect("a Unicode path");
    let out = run(&["--system-prompt-file", path]);
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert!(stdout(&out).is_empty(), "{}", stdout(&out));
    assert!(
        stderr(&out).contains(&format!("Cannot read --system-prompt-file {path}: ")),
        "{}",
        stderr(&out)
    );
}
