//! The list — order, replacement, what has been said — then what each problem
//! is worded as, and what raises none.

use std::path::{Path, PathBuf};

use super::*;
use crate::checkpoint::CheckpointRefusal;
use crate::frontmatter::FileError;
use crate::mcp::{
    McpAuthState, McpScope, McpServerConfig, McpServerSnapshot, McpServerStatus, McpToolInfo,
};
use crate::project_doc::DocOverrun;

fn warning(severity: Severity, title: &str) -> Warning {
    Warning {
        severity,
        title: title.to_string(),
        tail: String::new(),
        detail: format!("{title}."),
        fix: Fix::Read,
    }
}

fn titles(warnings: &[Warning]) -> Vec<&str> {
    warnings.iter().map(|w| w.title.as_str()).collect()
}

fn open_titles(warnings: &Warnings) -> Vec<&str> {
    warnings.open().iter().map(|w| w.title.as_str()).collect()
}

#[test]
fn the_broken_are_listed_first_then_by_area() {
    let mut warnings = Warnings::default();
    warnings.set(Area::Skills, vec![warning(Severity::Attention, "skill")]);
    warnings.set(
        Area::Mcp,
        vec![
            warning(Severity::Attention, "sign-in"),
            warning(Severity::Broken, "server"),
        ],
    );
    warnings.set(Area::Hooks, vec![warning(Severity::Broken, "hooks")]);
    assert_eq!(
        open_titles(&warnings),
        ["hooks", "server", "sign-in", "skill"]
    );
    assert_eq!(warnings.count(), 4);
}

#[test]
fn a_report_replaces_its_own_areas_last_one_and_no_others() {
    let mut warnings = Warnings::default();
    warnings.set(Area::Skills, vec![warning(Severity::Attention, "skill")]);
    assert!(warnings.set(Area::Hooks, vec![warning(Severity::Broken, "hooks")]));
    assert!(
        !warnings.set(Area::Hooks, vec![warning(Severity::Broken, "hooks")]),
        "the same report changes nothing"
    );
    assert!(
        warnings.set(Area::Hooks, Vec::new()),
        "fixed, so it is gone"
    );
    assert_eq!(open_titles(&warnings), ["skill"]);
    assert!(!warnings.set(Area::Hooks, Vec::new()));
    assert!(warnings.set(Area::Skills, Vec::new()));
    assert!(warnings.is_empty());
    assert_eq!(warnings.count(), 0);
}

#[test]
fn a_warning_is_said_once_however_often_it_is_reported() {
    let mut warnings = Warnings::default();
    assert!(!warnings.has_news());
    warnings.set(Area::Skills, vec![warning(Severity::Attention, "a")]);
    assert!(warnings.has_news());
    assert_eq!(titles(&warnings.say()), ["a"]);
    assert!(!warnings.has_news());
    assert!(warnings.say().is_empty());
    // The next turn's scan finds a second one beside it.
    warnings.set(
        Area::Skills,
        vec![
            warning(Severity::Attention, "a"),
            warning(Severity::Attention, "b"),
        ],
    );
    assert_eq!(titles(&warnings.say()), ["b"], "only the new one");
    assert_eq!(titles(&warnings.said()), ["a", "b"]);
}

#[test]
fn a_problem_that_went_and_came_back_is_said_again() {
    let mut warnings = Warnings::default();
    warnings.set(Area::Mcp, vec![warning(Severity::Broken, "server")]);
    warnings.say();
    warnings.set(Area::Mcp, Vec::new());
    warnings.set(Area::Mcp, vec![warning(Severity::Broken, "server")]);
    assert_eq!(titles(&warnings.say()), ["server"]);
}

#[test]
fn a_detail_that_moved_on_is_kept_but_is_not_news() {
    let mut warnings = Warnings::default();
    warnings.set(Area::Instructions, vec![warning(Severity::Attention, "x")]);
    warnings.say();
    let grown = Warning {
        detail: "It is 40 KiB now.".into(),
        ..warning(Severity::Attention, "x")
    };
    assert!(
        warnings.set(Area::Instructions, vec![grown]),
        "the page shows it"
    );
    assert!(!warnings.has_news());
    assert_eq!(warnings.open()[0].detail, "It is 40 KiB now.");
    // The same title over another reason is another problem.
    let other = Warning {
        tail: ": another reason".into(),
        ..warning(Severity::Attention, "x")
    };
    warnings.set(Area::Instructions, vec![other]);
    assert!(warnings.has_news());
}

#[test]
fn what_was_said_leaves_what_is_shown_again_once_it_is_fixed() {
    let mut warnings = Warnings::default();
    warnings.set(Area::Hooks, vec![warning(Severity::Broken, "hooks")]);
    warnings.set(Area::Skills, vec![warning(Severity::Attention, "skill")]);
    assert!(warnings.said().is_empty(), "nothing has been said yet");
    warnings.say();
    warnings.set(Area::Hooks, Vec::new());
    assert_eq!(titles(&warnings.said()), ["skill"]);
}

#[test]
fn a_fix_names_the_command_that_opens_it() {
    assert_eq!(Fix::Mcp("linear".into()).command(), Some("/mcp"));
    assert_eq!(Fix::Plugins.command(), Some("/plugins"));
    assert_eq!(Fix::Login.command(), Some("/login"));
    assert_eq!(Fix::Model.command(), Some("/model"));
    assert_eq!(Fix::Copy("/a".into()).command(), None);
    assert_eq!(Fix::Read.command(), None);
}

// --- The causes ---

/// A whole path everywhere: one without its drive is not, on Windows, and
/// nothing is shown under a home that isn't.
const HOME: &str = if cfg!(windows) {
    r"C:\home\u"
} else {
    "/home/u"
};

fn home() -> Option<&'static Path> {
    Some(Path::new(HOME))
}

/// `text`, whose only slashes are its paths', as the platform writes them:
/// `/home/u/x` under [`HOME`], `~/x` with its separator.
fn native(text: &str) -> String {
    text.replace("/home/u", HOME)
        .replace('/', std::path::MAIN_SEPARATOR_STR)
}

/// The path [`native`] writes.
fn at(path: &str) -> PathBuf {
    native(path).into()
}

fn malformed(text: &str) -> FileFault {
    FileFault::Malformed(text.to_string())
}

/// One MCP server as the manager reports it: remote unless `stdio`.
fn server(name: &str, stdio: bool, status: McpServerStatus) -> McpServerSnapshot {
    let config = if stdio {
        McpServerConfig::Stdio {
            command: format!("mcp-server-{name}"),
            args: Vec::new(),
            env: Default::default(),
            cwd: None,
        }
    } else {
        McpServerConfig::Http {
            url: format!("https://{name}.test/mcp"),
            headers: Default::default(),
            sse_fallback: false,
            oauth: None,
        }
    };
    let auth = crate::mcp::auth_state(!stdio, false, false, &status);
    McpServerSnapshot {
        name: name.to_string(),
        scope: McpScope::User,
        config_path: native("~/.alter-zero/mcp.json"),
        config,
        status,
        auth,
        identity: None,
        excluded: Vec::new(),
        kept_client: None,
        prompts: [].into(),
        prompts_error: None,
        resources: [].into(),
        templates: [].into(),
        resources_error: None,
        skills: [].into(),
        skills_error: None,
        tools: [].into(),
    }
}

fn lines(warnings: &[Warning]) -> Vec<String> {
    warnings.iter().map(Warning::line).collect()
}

#[test]
fn a_hooks_file_that_wont_parse_says_the_hooks_are_off_and_where_it_is() {
    let path = &at("/home/u/.alter-zero/hooks.json");
    let warning = hooks_warning(path, home(), &malformed("expected `,` at line 3"));
    assert_eq!(warning.severity, Severity::Broken);
    assert_eq!(
        warning.line(),
        "hooks.json doesn't parse, so your hooks are off"
    );
    assert_eq!(warning.title, "hooks.json doesn't parse");
    assert!(
        warning
            .detail
            .starts_with(&native("~/.alter-zero/hooks.json: expected `,` at line 3.")),
        "{}",
        warning.detail
    );
    assert!(
        warning.detail.ends_with("then restart Alter Zero."),
        "{}",
        warning.detail
    );
    assert_eq!(
        warning.fix,
        Fix::Copy(native("/home/u/.alter-zero/hooks.json")),
        "the whole path, which an editor can open"
    );
}

#[test]
fn a_file_that_couldnt_be_read_is_not_called_unparsable() {
    let path = &at("/home/u/.alter-zero/trust.json");
    let fault = FileFault::Unreadable("Permission denied (os error 13)".into());
    assert_eq!(
        trust_warning(path, home(), &fault).line(),
        "trust.json can't be read, so nothing in it is trusted"
    );
    // The errno is for a log, not for a sentence.
    assert!(
        trust_warning(path, home(), &fault)
            .detail
            .starts_with(&native("~/.alter-zero/trust.json: Permission denied. "))
    );
}

#[test]
fn every_startup_file_says_what_it_costs() {
    let at = |name: &str| at(&format!("/home/u/.alter-zero/{name}"));
    let fault = malformed("EOF while parsing");
    let config = |file, name: &str| config_warning(file, &at(name), home(), &fault);
    assert_eq!(
        [
            config(ConfigFile::Selection, "config.json").line(),
            config(ConfigFile::Settings, "settings.json").line(),
            config(ConfigFile::Permissions, "permissions.json").line(),
            secrets_warning(&at("secrets.json"), home(), &fault, false).line(),
            project_hooks_warning(
                Path::new("/work/app/.alter-zero/hooks.json"),
                home(),
                &fault
            )
            .line(),
        ],
        [
            "config.json doesn't parse, so your saved model is forgotten",
            "settings.json doesn't parse, so your settings are at their defaults",
            "permissions.json doesn't parse, so what you allowed is asked again",
            "secrets.json doesn't parse, so there are no secrets to fill in",
            "The project's hooks.json doesn't parse, so its hooks are off",
        ]
    );
    // A file the next change writes over says so, while there is time.
    for (file, name) in [
        (ConfigFile::Selection, "config.json"),
        (ConfigFile::Settings, "settings.json"),
        (ConfigFile::Permissions, "permissions.json"),
    ] {
        let detail = config(file, name).detail;
        assert!(detail.contains("writes over the file"), "{detail}");
    }
}

#[test]
fn a_settled_or_quiet_server_raises_nothing() {
    let servers = [
        server("a", false, McpServerStatus::Connected),
        server("b", false, McpServerStatus::Disabled),
        server("c", false, McpServerStatus::Off),
        server("d", false, McpServerStatus::AwaitingReview),
        server("e", false, McpServerStatus::Pending),
    ];
    assert!(mcp_warnings(&servers, &[]).is_empty());
}

#[test]
fn a_server_that_wants_a_sign_in_waits_for_the_user() {
    let warnings = mcp_warnings(&[server("linear", false, McpServerStatus::NeedsAuth)], &[]);
    assert_eq!(lines(&warnings), ["linear needs a sign-in"]);
    assert_eq!(warnings[0].severity, Severity::Attention);
    assert_eq!(warnings[0].fix, Fix::Mcp("linear".into()));
    assert_eq!(warnings[0].detail, "Its tools are off until you sign in.");
}

#[test]
fn a_sign_in_that_expired_says_so_and_what_went_with_it() {
    let mut linear = server("linear", false, McpServerStatus::NeedsAuth);
    linear.auth = Some(McpAuthState::Expired);
    let warnings = mcp_warnings(std::slice::from_ref(&linear), &[]);
    assert_eq!(lines(&warnings), ["linear's sign-in expired"]);
    assert_eq!(
        warnings[0].detail,
        "Its tools are off until you sign in again."
    );
    linear.tools = (0..12)
        .map(|i| McpToolInfo {
            name: format!("tool_{i}"),
            description: String::new(),
            input_schema: serde_json::json!({}).into(),
        })
        .collect();
    assert_eq!(
        mcp_warnings(&[linear], &[])[0].detail,
        "Its 12 tools are off until you sign in again."
    );
}

#[test]
fn a_refused_header_is_not_a_sign_in_to_offer() {
    let mut api = server("api", false, McpServerStatus::NeedsAuth);
    api.auth = Some(McpAuthState::Header);
    let warning = &mcp_warnings(&[api], &[])[0];
    assert_eq!(warning.title, "api refused its Authorization header");
    assert!(
        warning.detail.contains(&native("~/.alter-zero/mcp.json")),
        "{}",
        warning.detail
    );
}

#[test]
fn a_server_that_failed_says_why_on_one_row() {
    let missing = "could not start `mcp-server-postgres`: not found (is it installed and on PATH?)";
    let warnings = mcp_warnings(
        &[
            server("postgres", true, McpServerStatus::Failed(missing.into())),
            server(
                "sentry",
                false,
                McpServerStatus::Failed("HTTP 502\nbad gateway".into()),
            ),
        ],
        &[],
    );
    assert_eq!(
        lines(&warnings),
        [
            "postgres failed to start: `mcp-server-postgres` not found (is it installed and on PATH?)",
            "sentry failed to connect: HTTP 502 bad gateway",
        ]
    );
    assert!(warnings.iter().all(|w| w.severity == Severity::Broken));
    assert_eq!(warnings[0].fix, Fix::Mcp("postgres".into()));
}

#[test]
fn a_server_being_tried_again_keeps_its_warning_until_it_answers() {
    let failed = mcp_warnings(
        &[server(
            "a",
            false,
            McpServerStatus::Failed("HTTP 502".into()),
        )],
        &[],
    );
    let open: Vec<&Warning> = failed.iter().collect();
    let retried = [
        server("a", false, McpServerStatus::Pending),
        server("b", false, McpServerStatus::Pending),
    ];
    assert_eq!(mcp_warnings(&retried, &open), failed, "a's own, and no b");
    assert!(mcp_warnings(&[server("a", false, McpServerStatus::Connected)], &open).is_empty());
}

#[test]
fn a_list_a_connected_server_couldnt_give_is_one_warning_a_server() {
    let mut docs = server("docs", false, McpServerStatus::Connected);
    docs.prompts_error = Some("timed out".into());
    docs.resources_error = Some("timed out".into());
    let warnings = mcp_warnings(&[docs], &[]);
    assert_eq!(
        lines(&warnings),
        ["docs couldn't list its prompts and resources: timed out"]
    );
    assert_eq!(warnings[0].severity, Severity::Attention);
}

#[test]
fn problems_in_one_file_are_one_warning() {
    let issues = [
        native("~/.alter-zero/mcp.json: `a`: no command"),
        native("~/.alter-zero/mcp.json: `b`: no url"),
        native("/work/.mcp.json: expected value at line 1"),
    ];
    let warnings = mcp_config_warnings(&issues, home());
    assert_eq!(
        lines(&warnings),
        [
            "mcp.json has 2 problems",
            ".mcp.json has a problem: expected value at line 1",
        ]
    );
    assert_eq!(
        warnings[0].fix,
        Fix::Copy(native("/home/u/.alter-zero/mcp.json"))
    );
    assert!(
        warnings[0].detail.starts_with(&native(
            "~/.alter-zero/mcp.json: `a`: no command. `b`: no url. A server it gets wrong is not started."
        )),
        "{}",
        warnings[0].detail
    );
}

#[test]
fn a_providers_file_is_read_again_without_a_restart() {
    let warnings = provider_warnings(
        &["~/.alter-zero/providers.toml: providers.zeta has no api_base".to_string()],
        home(),
    );
    assert_eq!(
        lines(&warnings),
        ["providers.toml has a problem: providers.zeta has no api_base"]
    );
    let detail = &warnings[0].detail;
    assert!(
        detail.ends_with("Fix the file, then open /login or /model to read it again."),
        "{detail}"
    );
    assert!(!detail.contains("restart"), "{detail}");
}

#[test]
fn what_a_read_fell_back_to_is_no_part_of_the_problem() {
    let read = |fate: &str| {
        provider_warnings(
            &[format!(
                "~/.alter-zero/providers.toml: line 2, column 8: invalid string — {fate}"
            )],
            home(),
        )
    };
    let launched = read("using the built-in providers");
    assert_eq!(
        lines(&launched),
        ["providers.toml has a problem: line 2, column 8: invalid string"]
    );
    assert!(
        launched[0]
            .detail
            .contains("invalid string — using the built-in providers."),
        "the detail has it: {}",
        launched[0].detail
    );

    let mut open = Warnings::default();
    open.set(Area::Providers, launched);
    open.say();
    for fate in [
        "keeping the providers already loaded",
        "kept the built-in",
        "skipped",
        "kept the one in use",
    ] {
        open.set(Area::Providers, read(fate));
        assert!(!open.has_news(), "the same problem, read again: {fate}");
    }
    open.set(
        Area::Providers,
        provider_warnings(
            &[
                "~/.alter-zero/providers.toml: providers.zeta.base_url is not a known key — set \
               api_base under [providers.zeta.kwargs]"
                    .to_string(),
            ],
            home(),
        ),
    );
    assert!(open.has_news(), "another one is said, with its fix");
    assert!(
        open.say()[0]
            .line()
            .ends_with("— set api_base under [providers.zeta.kwargs]")
    );
}

#[test]
fn a_skill_or_agent_that_didnt_load_is_named_by_what_it_would_have_been() {
    let error = |path: &str| FileError {
        path: at(path),
        message: "missing field `description`".into(),
    };
    let skills = load_warnings(
        Loaded::Skill,
        &[error("/home/u/.alter-zero/skills/release/SKILL.md")],
        home(),
    );
    assert_eq!(
        lines(&skills),
        ["Skill release isn't loaded: missing field `description`"]
    );
    assert_eq!(skills[0].severity, Severity::Attention);
    assert!(
        skills[0].detail.contains("with your next message"),
        "a turn looks again, so no restart: {}",
        skills[0].detail
    );
    let agents = load_warnings(
        Loaded::Agent,
        &[error("/home/u/.alter-zero/agents/reviewer.md")],
        home(),
    );
    assert_eq!(
        lines(&agents),
        ["Agent reviewer isn't loaded: missing field `description`"]
    );
    assert_eq!(
        agents[0].fix,
        Fix::Copy(native("/home/u/.alter-zero/agents/reviewer.md"))
    );
}

#[test]
fn built_in_files_that_couldnt_be_written_are_one_warning_naming_the_first() {
    let error = |path: &str| FileError {
        path: at(path),
        message: "Permission denied (os error 13)".into(),
    };
    assert_eq!(builtins_warning(&[], home()), None);

    let one = builtins_warning(&[error("/home/u/.alter-zero/skills")], home())
        .expect("a folder that can't be written is said");
    assert_eq!(
        one.line(),
        "The built-in skills and agents couldn't be updated: Permission denied"
    );
    assert_eq!(one.severity, Severity::Attention);
    assert_eq!(one.fix, Fix::Copy(native("/home/u/.alter-zero/skills")));
    assert!(
        one.detail.starts_with(&native(
            "~/.alter-zero/skills: Permission denied. One may be missing"
        )) && one.detail.contains("restart"),
        "written at a launch and never again: {}",
        one.detail
    );

    let more = builtins_warning(
        &[
            error("/home/u/.alter-zero/skills/imagegen/SKILL.md"),
            error("/home/u/.alter-zero/agents/explore.md"),
            error("/home/u/.alter-zero/agents/plan.md"),
        ],
        home(),
    )
    .expect("several are one warning still");
    assert!(
        more.detail.starts_with(&native(
            "~/.alter-zero/skills/imagegen/SKILL.md: Permission denied, \
             and 2 more files."
        )),
        "{}",
        more.detail
    );
}

#[test]
fn a_plugin_that_didnt_load_sends_to_its_page() {
    let warnings = plugin_warnings(&[
        "fmt@tools: no plugin.json".to_string(),
        "/home/u/.alter-zero/plugins/installed.json: expected value".to_string(),
    ]);
    assert_eq!(
        lines(&warnings),
        [
            "Plugin fmt@tools isn't loaded: no plugin.json",
            "No plugin is loaded: /home/u/.alter-zero/plugins/installed.json: expected value",
        ]
    );
    assert!(warnings.iter().all(|w| w.fix == Fix::Plugins));
}

#[test]
fn a_model_that_cant_answer_says_the_demo_does() {
    let keyless = model_warning(
        "open_router",
        "z-ai/glm-5.2",
        &NoModel::Key("OPENROUTER_API_KEY".into()),
    );
    assert_eq!(
        keyless.line(),
        "z-ai/glm-5.2 has no API key, so the offline demo answers"
    );
    assert_eq!(keyless.severity, Severity::Broken);
    assert_eq!(keyless.fix, Fix::Login);
    assert!(
        keyless.detail.contains("OPENROUTER_API_KEY") && keyless.detail.contains("open-router"),
        "{}",
        keyless.detail
    );
    let out = model_warning("chatgpt_codex", "gpt-5.5", &NoModel::SignIn);
    assert_eq!(
        out.line(),
        "gpt-5.5 needs a sign-in, so the offline demo answers"
    );
    let gone = model_warning("gpu_box", "qwen", &NoModel::Provider);
    assert_eq!(
        gone.line(),
        "gpu-box is not a known provider, so the offline demo answers"
    );
    assert_eq!(gone.fix, Fix::Model);
}

#[test]
fn a_conversation_that_cant_be_written_names_the_folder() {
    let warning = recording_warning(
        &at("/home/u/.alter-zero/sessions"),
        home(),
        "No space left on device (os error 28)",
    );
    assert_eq!(
        warning.line(),
        "This conversation isn't being saved: No space left on device"
    );
    assert_eq!(warning.severity, Severity::Broken);
    assert_eq!(
        warning.fix,
        Fix::Copy(native("/home/u/.alter-zero/sessions"))
    );
    assert!(
        warning
            .detail
            .starts_with(&native("~/.alter-zero/sessions: "))
    );
}

#[test]
fn a_guide_over_its_budget_says_how_much_is_read() {
    let over = |files, total| DocOverrun {
        path: "/work/app/AGENTS.md".into(),
        files,
        total,
        limit: 32 * 1024,
    };
    let one = doc_budget_warning(&over(1, 48 * 1024), home());
    assert_eq!(
        one.line(),
        "AGENTS.md is over 32 KiB, so its end isn't read"
    );
    assert_eq!(one.severity, Severity::Attention);
    assert!(one.detail.contains("48 KiB"), "{}", one.detail);
    let several = doc_budget_warning(&over(2, 40 * 1024), home());
    assert_eq!(
        several.line(),
        "The AGENTS.md files are over 32 KiB, so their end isn't read"
    );
}

#[test]
fn only_a_checkpoint_refusal_the_user_can_lift_is_a_warning() {
    let big = CheckpointRefusal::TooLarge {
        files: 90_000,
        bytes: 3 << 30,
    };
    let warning = checkpoints_warning(&big).expect("a warning");
    assert_eq!(
        warning.line(),
        "Checkpoints are off: 90000 files / 3.0 GB is too big to snapshot per turn"
    );
    assert_eq!(warning.severity, Severity::Attention);
    assert!(checkpoints_warning(&CheckpointRefusal::TooSlow).is_some());
    for refusal in [
        CheckpointRefusal::FilesystemRoot,
        CheckpointRefusal::HomeDirectory,
        CheckpointRefusal::StateDirectory,
        CheckpointRefusal::SharedDirectory,
        CheckpointRefusal::SystemDirectory,
    ] {
        assert_eq!(checkpoints_warning(&refusal), None, "{refusal}");
    }
}

/// Every warning reads the same way: no period on a title or its row, a
/// detail of whole sentences.
#[test]
fn every_warning_is_punctuated_alike() {
    let fault = malformed("EOF");
    let path = &at("/home/u/.alter-zero/x.json");
    let mut all = vec![
        hooks_warning(path, home(), &fault),
        project_hooks_warning(path, home(), &fault),
        trust_warning(path, home(), &fault),
        secrets_warning(path, home(), &fault, false),
        secrets_warning(path, home(), &fault, true),
        restart_warning(path, home()),
        config_warning(ConfigFile::Selection, path, home(), &fault),
        config_warning(ConfigFile::Settings, path, home(), &fault),
        config_warning(ConfigFile::Permissions, path, home(), &fault),
        recording_warning(path, home(), "No space left"),
        model_warning("a", "b", &NoModel::Key("A_KEY".into())),
        model_warning("a", "b", &NoModel::SignIn),
        model_warning("a", "b", &NoModel::Provider),
        checkpoints_warning(&CheckpointRefusal::TooSlow).expect("a warning"),
    ];
    all.extend(plugin_warnings(&["a@b: broken.".into()]));
    all.extend(mcp_config_warnings(&["/a/mcp.json: broken".into()], home()));
    let mut docs = server("docs", false, McpServerStatus::Connected);
    docs.skills_error = Some("HTTP 500".into());
    all.extend(mcp_warnings(
        &[
            docs,
            server("a", false, McpServerStatus::NeedsAuth),
            server("b", true, McpServerStatus::Failed("exited".into())),
        ],
        &[],
    ));
    for warning in all {
        assert!(!warning.line().ends_with('.'), "{}", warning.line());
        assert!(warning.detail.ends_with('.'), "{}", warning.detail);
        assert!(!warning.detail.contains(".."), "{}", warning.detail);
        assert!(!warning.line().contains('\n'), "{}", warning.line());
    }
}

#[test]
fn a_model_whose_provider_works_by_now_is_one_to_choose() {
    let warning = model_warning("venice", "glm-5", &NoModel::Unchosen);
    assert_eq!(warning.title, "glm-5 isn't in use yet");
    assert_eq!(
        warning.detail,
        "Its provider, venice, is ready. Choose the model in /model. Until then replies are \
         scripted, not a model's."
    );
    assert_eq!(warning.fix, Fix::Model);
}

#[test]
fn the_apps_own_files_are_judged_as_their_readers_judge_them() {
    let all = [
        ConfigFile::Selection,
        ConfigFile::Settings,
        ConfigFile::Permissions,
    ];
    for file in all {
        for fine in ["", " \n", "{}", r#"{"projects": {}}"#, r#"{"new": [1]}"#] {
            assert_eq!(file.problem(fine), None, "{file:?} {fine:?}");
        }
        for broken in ["{", r#"{"projects": {},}"#, "null", "{} x", "a: 1"] {
            assert!(file.problem(broken).is_some(), "{file:?} {broken:?}");
        }
        // One wrong value costs all of it, and a write then keeps none.
        assert!(
            file.problem(r#"{"projects": {"/a": 5}}"#).is_some(),
            "{file:?}"
        );
    }
    assert!(
        ConfigFile::Settings
            .problem(r#"{"error_retry": "five"}"#)
            .is_some_and(|why| why.contains("five")),
        "and it is named"
    );
    assert_eq!(
        ConfigFile::Settings
            .problem("{\n  \"projects\": {}\n  \"b\": 2\n}")
            .as_deref(),
        Some("expected `,` or `}` at line 3 column 3")
    );
}

#[test]
fn a_file_put_right_says_it_takes_a_restart() {
    let warning = restart_warning(&at("/home/u/.alter-zero/settings.json"), home());
    assert_eq!(warning.line(), "settings.json is fixed, but not in use yet");
    assert_eq!(
        warning.detail,
        native(
            "~/.alter-zero/settings.json is read only when Alter Zero starts. Restart it to use \
             the file."
        )
    );
    assert_eq!(warning.severity, Severity::Attention);
    assert_eq!(warning.fix, Fix::Read);
}

#[test]
fn secrets_read_before_the_file_broke_are_still_in_use() {
    let path = &at("/home/u/.alter-zero/secrets.json");
    let kept = secrets_warning(path, home(), &malformed("EOF"), true);
    assert_eq!(
        kept.line(),
        "secrets.json doesn't parse, so the secrets read before it broke are in use"
    );
    assert!(!kept.detail.contains("placeholder"), "{}", kept.detail);
    assert!(kept.detail.contains("open /secrets"), "{}", kept.detail);
}

#[test]
fn two_files_of_one_name_are_told_apart() {
    let configs = mcp_config_warnings(
        &[
            native("~/.alter-zero/mcp.json: `a`: no command"),
            native("/work/app/.alter-zero/mcp.json: `b`: no url"),
        ],
        home(),
    );
    assert_eq!(
        lines(&configs),
        [
            native("mcp.json has a problem (~/.alter-zero): `a`: no command"),
            native("mcp.json has a problem (/work/app/.alter-zero): `b`: no url"),
        ]
    );
    let error = |path: &str| FileError {
        path: at(path),
        message: "no name".into(),
    };
    let skills = load_warnings(
        Loaded::Skill,
        &[
            error("/home/u/.alter-zero/skills/release/SKILL.md"),
            error("/work/app/.alter-zero/skills/release/SKILL.md"),
            error("/work/app/.alter-zero/skills/review/SKILL.md"),
        ],
        home(),
    );
    assert_eq!(
        titles(&skills),
        [
            native("Skill release isn't loaded (~/.alter-zero/skills/release)"),
            native("Skill release isn't loaded (/work/app/.alter-zero/skills/release)"),
            "Skill review isn't loaded".to_string(),
        ]
    );
}

#[test]
fn the_same_words_about_two_files_are_two_warnings() {
    let about = |path: &str| Warning {
        fix: Fix::Copy(path.into()),
        ..warning(Severity::Attention, "Skill release isn't loaded")
    };
    let mut open = Warnings::default();
    open.set(Area::Skills, vec![about("/a")]);
    open.say();
    open.set(Area::Skills, vec![about("/a"), about("/b")]);
    assert_eq!(open.say(), [about("/b")]);
}

#[test]
fn a_command_a_warning_ends_on_is_not_named_twice() {
    let failed = mcp_warnings(
        &[server("b", true, McpServerStatus::Failed("exited".into()))],
        &[],
    );
    assert_eq!(
        failed[0].detail,
        "Exited. Its tools are off. Fix that, then reconnect it."
    );
}

#[test]
fn news_waits_for_the_servers_still_connecting_and_not_for_long() {
    let secs = Duration::from_secs;
    assert_eq!(gather_for(secs(0), true), Some(GATHER));
    assert_eq!(gather_for(secs(2), true), Some(GATHER - secs(2)));
    assert_eq!(gather_for(GATHER, true), None, "a server that hangs");
    assert_eq!(gather_for(secs(0), false), None);
}

#[test]
fn a_warning_in_full_is_its_title_and_its_detail() {
    let warning = Warning {
        severity: Severity::Broken,
        title: "hooks.json doesn't parse".into(),
        tail: ", so your hooks are off".into(),
        detail: "~/hooks.json: eof.".into(),
        fix: Fix::Read,
    };
    assert_eq!(
        warning.in_full(),
        "hooks.json doesn't parse. ~/hooks.json: eof."
    );
    // A folder in a checkout can be named anything, and a terminal obeys it.
    let named = Warning {
        title: "Skill \u{1b}[2Jx\u{7} isn't loaded".into(),
        ..warning
    };
    assert!(
        named.in_full().starts_with("Skill [2Jx isn't loaded. "),
        "{:?}",
        named.in_full()
    );
}
