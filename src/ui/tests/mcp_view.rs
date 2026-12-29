//! The `/mcp` manager's rendering (`docs/extensions/mcp.md`).

use super::*;
use crate::app::{McpClientField, McpOffer, McpPage, server_actions};
use crate::mcp::{
    McpAuthState, McpClientRequest, McpScope, McpServerConfig, McpServerSnapshot, McpServerStatus,
    McpToolInfo, OAuthClientConfig,
};
use crate::ui::mcp_view_lines;
use crate::ui::theme::{
    HOOKS_DETAIL_HINT, LOGIN_MASK_CHAR, MCP_CLIENT_ID_PROMPT, MCP_CLIENT_PORT_PROMPT,
    MCP_CLIENT_SECRET_PROMPT, MCP_FIELD_COL, MCP_PARAM_BULLET, MCP_PARAM_INDENT, MCP_SESSION_OFF,
    MCP_TOOL_FIELD_GAP, error_color, mcp_description_color, mcp_detail_label_color,
    mcp_detail_state_color, mcp_detail_value_color, model_meta_color, tool_fail_color,
    tool_ok_color,
};
use crate::ui::wrap::cols;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn snapshot(name: &str, scope: McpScope, status: McpServerStatus) -> McpServerSnapshot {
    // Auth derives the way the manager derives it (`crate::mcp::auth_state`):
    // a row only when the server demands auth or tokens are stored.
    let auth = crate::mcp::auth_state(true, false, false, &status);
    McpServerSnapshot {
        name: name.to_string(),
        scope,
        config_path: match scope {
            McpScope::Project => "~/repo/.mcp.json".to_string(),
            McpScope::User => "~/.alter-zero/mcp.json".to_string(),
            McpScope::Plugin => "~/.alter-zero/plugins/installed/m/p/.mcp.json".to_string(),
        },
        config: McpServerConfig::Http {
            url: format!("https://{name}.test/mcp"),
            headers: Default::default(),
            sse_fallback: false,
            oauth: None,
        },
        status,
        auth,
        identity: Some(crate::mcp::ServerIdentity {
            protocol_version: "2026-07-28".to_string(),
            name: name.to_string(),
            version: "1.0".to_string(),
            capabilities: vec!["tools".to_string()],
            ..crate::mcp::ServerIdentity::default()
        }),
        excluded: Vec::new(),
        kept_client: None,
        prompts: [].into(),
        prompts_error: None,
        resources: [].into(),
        templates: [].into(),
        resources_error: None,
        skills: [].into(),
        skills_error: None,
        tools: [McpToolInfo {
            name: "ask_question".to_string(),
            description: "Ask any question about a GitHub repository.".to_string(),
            input_schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "repoName": {"description": "owner/repo"},
                    "question": {"type": "string", "description": "The question."}
                },
                "required": ["repoName", "question"]
            })
            .into(),
        }]
        .into(),
    }
}

pub(super) fn mcp_app() -> App {
    let mut app = App::new();
    app.open_mcp_menu(vec![
        snapshot("linear", McpScope::Project, McpServerStatus::NeedsAuth),
        snapshot("deepwiki", McpScope::User, McpServerStatus::Connected),
        snapshot("github", McpScope::User, McpServerStatus::Disabled),
    ]);
    app
}

fn texts(app: &App) -> Vec<String> {
    mcp_view_lines(app, 100).iter().map(plain).collect()
}

#[test]
fn the_list_groups_by_scope_with_status_rows() {
    let app = mcp_app();
    let lines = texts(&app);
    let all = lines.join("\n");
    assert!(all.contains("Manage MCP servers"));
    assert!(all.contains("3 servers"));
    assert!(all.contains("Project MCPs (~/repo/.mcp.json)"));
    assert!(all.contains("User MCPs (~/.alter-zero/mcp.json)"));
    assert!(all.contains("linear · △ needs authentication"));
    assert!(all.contains("deepwiki · ✔ connected · 1 tool"));
    assert!(all.contains("github · ◯ disabled"));
    // The selected row wears the ❯ marker.
    assert!(lines.iter().any(|l| l.contains("❯ linear")));
    assert!(all.contains("↑/↓ to navigate · Enter to confirm · Esc to cancel"));
}

#[test]
fn an_empty_list_names_the_config_files() {
    let mut app = App::new();
    app.open_mcp_menu(vec![]);
    let all = texts(&app).join("\n");
    assert!(all.contains("No MCP servers configured"));
    assert!(all.contains(".mcp.json"));
}

// --- MCP off for the session (the `/settings` **MCP** row, docs/extensions/mcp.md) ---

/// `/mcp` opened while the `/settings` **MCP** row is off, over what the
/// manager reports then: an enabled server `◯ off`, a disabled one still
/// disabled.
fn mcp_off_app() -> App {
    let mut app = App::new();
    app.settings_mut().mcp = false;
    app.open_mcp_menu(vec![
        snapshot("deepwiki", McpScope::User, McpServerStatus::Off),
        snapshot("github", McpScope::User, McpServerStatus::Disabled),
    ]);
    app
}

#[test]
fn the_list_says_when_mcp_is_off_for_the_session() {
    // The `/hooks` and `/skills` rule: the rows still browse and toggle, but
    // nothing here connects until the `/settings` row is back on — and the
    // page says where that is, in red, straight under its count.
    let app = mcp_off_app();
    let lines = mcp_view_lines(&app, 100);
    let rows: Vec<String> = lines.iter().map(plain).collect();
    let note = rows
        .iter()
        .position(|row| row.contains(MCP_SESSION_OFF))
        .unwrap_or_else(|| panic!("no off note: {rows:#?}"));
    assert!(rows[note - 1].contains("2 servers"), "{rows:#?}");
    let ink = lines[note]
        .spans
        .iter()
        .find(|span| !span.content.trim().is_empty())
        .and_then(|span| span.style.fg);
    assert_eq!(ink, Some(error_color()), "red, like the hooks note");
    let all = rows.join("\n");
    assert!(all.contains("deepwiki · ◯ off"), "{all}");
    assert!(all.contains("github · ◯ disabled"), "{all}");
}

#[test]
fn the_off_note_wraps_rather_than_clipping_its_advice() {
    // The tail — where MCP is turned back on — is the actionable half.
    let rows = texts_at(&mcp_off_app(), 30);
    assert!(
        squashed(&rows).contains(&MCP_SESSION_OFF.replace(' ', "")),
        "{rows:#?}"
    );
}

#[test]
fn no_off_note_while_mcp_is_on_or_over_an_empty_list() {
    let on = texts(&mcp_app()).join("\n");
    assert!(!on.contains(MCP_SESSION_OFF), "{on}");
    // With nothing declared the row is unavailable and the placeholder
    // answers instead — the `/skills` menu's rule.
    let mut empty = App::new();
    empty.settings_mut().mcp = false;
    empty.open_mcp_menu(vec![]);
    let all = texts(&empty).join("\n");
    assert!(!all.contains(MCP_SESSION_OFF), "{all}");
    assert!(all.contains("No MCP servers configured"), "{all}");
}

#[test]
fn an_off_server_reads_dim_and_its_page_offers_its_own_switch() {
    let mut app = mcp_off_app();
    let lines = mcp_view_lines(&app, 78);
    let row = lines
        .iter()
        .find(|line| plain(line).contains("deepwiki"))
        .expect("the row");
    let glyph = row
        .spans
        .iter()
        .find(|span| span.content.as_ref() == "◯")
        .expect("the ◯ glyph span");
    assert_eq!(
        glyph.style.fg,
        Some(model_meta_color()),
        "inactive, not a problem"
    );
    app.on_key(key(KeyCode::Enter));
    let all = texts(&app).join("\n");
    assert!(all.contains("◯ off"), "{all}");
    assert!(all.contains("1. Disable"), "{all}");
    assert!(!all.contains("Reconnect"), "{all}");
}

#[test]
fn an_off_servers_page_says_why_it_is_off() {
    // Its one action is its own Disable, so the page itself has to say why
    // the server is not running and where that changes — the list's note,
    // repeated where the user is looking. A server disabled on its own is
    // off for its own reason, and its page does not claim the session's.
    let mut app = mcp_off_app();
    app.on_key(key(KeyCode::Enter)); // deepwiki, `◯ off`
    let lines = mcp_view_lines(&app, 100);
    let note = lines
        .iter()
        .find(|line| plain(line).contains(MCP_SESSION_OFF))
        .unwrap_or_else(|| panic!("no note on the off server's page: {:#?}", texts(&app)));
    let ink = note
        .spans
        .iter()
        .find(|span| !span.content.trim().is_empty())
        .and_then(|span| span.style.fg);
    assert_eq!(ink, Some(error_color()), "red, like the list's note");
    // Wrapped, not clipped: the tail is the actionable half.
    let narrow = texts_at(&app, 30);
    assert!(
        squashed(&narrow).contains(&MCP_SESSION_OFF.replace(' ', "")),
        "{narrow:#?}"
    );
    let mut disabled = mcp_off_app();
    disabled.on_key(key(KeyCode::Down));
    disabled.on_key(key(KeyCode::Enter)); // github, `◯ disabled`
    let all = texts(&disabled).join("\n");
    assert!(all.contains("◯ disabled"), "{all}");
    assert!(!all.contains(MCP_SESSION_OFF), "{all}");
}

#[test]
fn the_server_detail_shows_facts_and_actions() {
    let mut app = mcp_app();
    app.on_key(key(KeyCode::Enter)); // linear detail
    let all = texts(&app).join("\n");
    assert!(all.contains("Linear MCP Server"));
    assert!(all.contains("Status:"));
    assert!(all.contains("△ needs authentication"));
    assert!(all.contains("✘ not authenticated"));
    assert!(all.contains("URL:"));
    assert!(all.contains("https://linear.test/mcp"));
    assert!(all.contains("Config location:"));
    assert!(all.contains("1. Authenticate"));
    assert!(all.contains("2. Disable"));
    // No client row with no client in effect: Authenticate asks for one
    // itself when the provider needs it.
    assert!(!all.contains("Set OAuth client"), "{all}");
    assert!(all.contains("❯ 1. Authenticate"), "first action selected");
    // No client is in effect, so no `OAuth client:` row.
    assert!(!all.contains("OAuth client:"), "{all}");
}

#[test]
fn the_detail_shows_the_negotiated_protocol_and_a_truthful_auth_row() {
    // deepwiki: connected while presenting nothing, so it was never
    // challenged. The row is *shown* and says so — `✘ not authenticated`
    // beside `✔ connected` reported a problem where there is none, and
    // hiding the row entirely just leaves the question unanswered.
    let mut app = mcp_app();
    app.on_key(key(KeyCode::Down));
    app.on_key(key(KeyCode::Enter)); // deepwiki detail
    let all = texts(&app).join("\n");
    assert!(all.contains("Deepwiki MCP Server"));
    assert!(all.contains("Protocol:"), "{all}");
    assert!(all.contains("2026-07-28"));
    assert!(all.contains("Auth:"), "{all}");
    assert!(all.contains("✔ authenticated"), "{all}");
    assert!(!all.contains("not authenticated"), "{all}");
    // An authenticated server still shows its ✔ row.
    let mut authed = snapshot("vercel", McpScope::User, McpServerStatus::Connected);
    authed.auth = Some(McpAuthState::Authenticated);
    let mut app = App::new();
    app.open_mcp_menu(vec![authed]);
    app.on_key(key(KeyCode::Enter));
    let all = texts(&app).join("\n");
    assert!(all.contains("Auth:"));
    assert!(all.contains("✔ authenticated"));
    assert!(all.contains("Protocol:"));
    // A server that never initialized has no revision to report: no row.
    let mut pending = snapshot("slow", McpScope::User, McpServerStatus::Pending);
    pending.identity = None;
    let mut app = App::new();
    app.open_mcp_menu(vec![pending]);
    app.on_key(key(KeyCode::Enter));
    let all = texts(&app).join("\n");
    assert!(!all.contains("Protocol:"));
}

#[test]
fn the_auth_row_distinguishes_a_header_a_dead_grant_and_a_public_server() {
    let row = |auth: Option<McpAuthState>| {
        let mut server = snapshot("s", McpScope::User, McpServerStatus::Connected);
        server.auth = auth;
        let mut app = App::new();
        app.open_mcp_menu(vec![server]);
        app.on_key(key(KeyCode::Enter));
        texts(&app).join("\n")
    };
    // A written-down token is a login the user already has — never "not
    // authenticated", and nothing to re-run or clear.
    let header = row(Some(McpAuthState::Header));
    assert!(
        header.contains("✔ authenticated (config header)"),
        "{header}"
    );
    assert!(!header.contains("Re-authenticate"), "{header}");
    assert!(!header.contains("Clear authentication"), "{header}");
    // A public server reads settled — the same row a stored grant earns,
    // because from the user's side the answer is the same: you are cleared
    // to use it. It stays actionless, though: there is no grant to re-run.
    let public = row(Some(McpAuthState::NotRequired));
    assert!(public.contains("✔ authenticated"), "{public}");
    assert!(!public.contains("Re-authenticate"), "{public}");
    // A grant the server refuses reads expired — and stays removable.
    let expired = row(Some(McpAuthState::Expired));
    assert!(expired.contains("✘ expired"), "{expired}");
    assert!(expired.contains("Clear authentication"), "{expired}");
}

#[test]
fn the_tools_and_tool_detail_pages_render() {
    let mut app = mcp_app();
    // deepwiki (connected) → View tools → tool detail.
    app.on_key(key(KeyCode::Down));
    app.on_key(key(KeyCode::Enter));
    app.on_key(key(KeyCode::Enter)); // View tools
    let all = texts(&app).join("\n");
    assert!(all.contains("Tools for deepwiki"));
    assert!(all.contains("1 tool"));
    assert!(all.contains("1. ask_question"));
    app.on_key(key(KeyCode::Enter)); // tool detail
    let all = texts(&app).join("\n");
    assert!(all.contains("Tool name:"));
    assert!(all.contains("ask_question"));
    assert!(all.contains("Full name:"));
    assert!(all.contains("mcp__deepwiki__ask_question"));
    assert!(all.contains("Description:"));
    assert!(all.contains("Parameters:"));
    assert!(all.contains("● repoName (required): unknown - owner/repo"));
    assert!(all.contains("● question (required): string - The question."));
    assert!(all.contains("Esc to go back"));
}

/// `everything` connected with two prompts, its page open, and the session's
/// commands made from the same list.
fn prompts_page_app() -> App {
    use crate::mcp::{McpPromptArgument, McpPromptInfo, McpPromptServer};
    let mut server = snapshot("everything", McpScope::User, McpServerStatus::Connected);
    server.prompts = [
        McpPromptInfo {
            name: "args prompt".to_string(),
            title: Some("Arguments Prompt".to_string()),
            description: "A prompt with two arguments.\nOne of them is optional.".to_string(),
            arguments: vec![
                McpPromptArgument {
                    name: "city".to_string(),
                    description: "Name of the city".to_string(),
                    required: true,
                },
                McpPromptArgument {
                    name: "state".to_string(),
                    description: String::new(),
                    required: false,
                },
            ],
        },
        McpPromptInfo {
            name: "simple-prompt".to_string(),
            title: None,
            description: String::new(),
            arguments: Vec::new(),
        },
    ]
    .into();
    let mut app = App::new();
    app.set_mcp_prompts(vec![McpPromptServer {
        name: server.name.clone(),
        status: server.status.clone(),
        prompts: server.prompts.clone(),
    }]);
    app.open_mcp_menu(vec![server]);
    app.on_key(key(KeyCode::Enter)); // its detail
    app
}

/// The rows of the page from `first` on, the closing rule left out.
fn rows_from(app: &App, first: &str) -> Vec<String> {
    let rows: Vec<String> = texts(app)
        .iter()
        .map(|row| row.trim_end().to_string())
        .collect();
    let at = rows
        .iter()
        .position(|row| row == first)
        .unwrap_or_else(|| panic!("no row {first:?}: {rows:#?}"));
    rows[at..rows.len() - 1].to_vec()
}

#[test]
fn the_server_page_counts_its_prompts_and_shows_them() {
    let mut app = prompts_page_app();
    assert_eq!(capabilities_row(&app), "1 tool · 2 prompts");
    app.on_key(key(KeyCode::Down));
    app.on_key(key(KeyCode::Enter)); // View prompts
    assert_eq!(
        rows_from(&app, "  Prompts for everything"),
        [
            "  Prompts for everything",
            "  2 prompts",
            "",
            "  ❯ 1. args prompt",
            "    2. simple-prompt",
            "",
            "  ↑/↓ to navigate · Enter to select · Esc to go back",
        ]
    );
}

#[test]
fn a_prompts_page_says_how_to_run_it_and_what_it_takes() {
    let mut app = prompts_page_app();
    app.on_key(key(KeyCode::Char('2'))); // View prompts
    app.on_key(key(KeyCode::Char('1')));
    assert_eq!(
        rows_from(&app, "  args prompt"),
        [
            "  args prompt",
            "  everything",
            "",
            "  Command: /everything:args_prompt",
            "  Title:   Arguments Prompt",
            "",
            "  Description:",
            "  A prompt with two arguments.",
            "  One of them is optional.",
            "",
            "  Arguments:",
            "    ● city (required): Name of the city",
            "    ● state",
            "",
            "  Esc to go back",
        ]
    );
    // Only what the server said: no title, description or arguments.
    app.on_key(key(KeyCode::Esc));
    app.on_key(key(KeyCode::Char('2')));
    assert_eq!(
        rows_from(&app, "  simple-prompt"),
        [
            "  simple-prompt",
            "  everything",
            "",
            "  Command: /everything:simple-prompt",
            "",
            "  Esc to go back",
        ]
    );
}

#[test]
fn what_could_not_be_listed_says_why_on_the_server_page() {
    let mut server = snapshot("docs", McpScope::User, McpServerStatus::Connected);
    server.resources_error = Some("the shelves are empty".to_string());
    server.prompts_error = Some("the prompts are on fire".to_string());
    server.skills_error = Some("nobody knows".to_string());
    let app = server_page(server);
    let lines = mcp_view_lines(&app, 100);
    let at = lines
        .iter()
        .position(|line| plain(line).contains("Capabilities:"))
        .expect("the counts");
    let failed = &lines[at + 1..at + 4];
    let rows: Vec<String> = failed
        .iter()
        .map(|line| plain(line).trim_end().to_string())
        .collect();
    assert_eq!(
        rows,
        [
            "  Resources:        Couldn't load: the shelves are empty",
            "  Prompts:          Couldn't load: the prompts are on fire",
            "  Skills:           Couldn't load: nobody knows",
        ]
    );
    for line in failed {
        assert_eq!(line.spans.last().unwrap().style.fg, Some(error_color()));
    }
    assert!(!texts(&app).join("\n").contains("View prompts"));
}

/// `server`'s own page.
fn server_page(server: McpServerSnapshot) -> App {
    let mut app = App::new();
    app.open_mcp_menu(vec![server]);
    app.on_key(key(KeyCode::Enter));
    app
}

/// What the open server page's `Capabilities:` row says.
fn capabilities_row(app: &App) -> String {
    let rows = texts(app);
    let row = rows
        .iter()
        .find_map(|row| row.trim_start().strip_prefix("Capabilities:"))
        .expect("the capabilities row");
    row.trim().to_string()
}

fn resource(uri: &str) -> crate::mcp::McpResourceInfo {
    crate::mcp::McpResourceInfo {
        uri: uri.to_string(),
        name: uri.rsplit('/').next().unwrap_or(uri).to_string(),
        title: None,
        description: String::new(),
        mime_type: None,
        size: None,
    }
}

fn template(uri_template: &str) -> crate::mcp::McpResourceTemplate {
    crate::mcp::McpResourceTemplate {
        uri_template: uri_template.to_string(),
        name: "page".to_string(),
        title: Some("Any page".to_string()),
        description: String::new(),
        mime_type: None,
    }
}

/// A skill of `files`, each a path under its root and a size.
fn skill(name: &str, files: &[(&str, u64)]) -> crate::mcp::McpSkillInfo {
    crate::mcp::McpSkillInfo {
        uri: format!("skill://docs/{name}/SKILL.md"),
        name: name.to_string(),
        description: format!("How to do {name}."),
        frontmatter: serde_json::Map::new(),
        files: crate::mcp::McpSkillFiles::Listed(
            files
                .iter()
                .map(|(path, size)| crate::mcp::McpSkillFile {
                    uri: format!("skill://docs/{name}/{path}"),
                    digest: "0".repeat(64),
                    size: *size,
                })
                .collect(),
        ),
        problem: None,
    }
}

/// A connected server with this many of each thing it can offer.
fn offering(tools: usize, resources: usize, prompts: usize, skills: usize) -> McpServerSnapshot {
    let mut server = snapshot("docs", McpScope::User, McpServerStatus::Connected);
    let tool = server.tools[0].clone();
    server.tools = vec![tool; tools].into();
    server.resources = (0..resources)
        .map(|i| resource(&format!("docs://pages/{i}")))
        .collect();
    server.prompts = (0..prompts)
        .map(|i| crate::mcp::McpPromptInfo {
            name: format!("prompt_{i}"),
            title: None,
            description: String::new(),
            arguments: Vec::new(),
        })
        .collect();
    server.skills = (0..skills)
        .map(|i| skill(&format!("skill-{i}"), &[("SKILL.md", 900)]))
        .collect();
    server
}

#[test]
fn the_server_page_counts_what_it_offers_on_one_row() {
    let app = server_page(offering(327, 1, 13, 1));
    assert_eq!(
        capabilities_row(&app),
        "327 tools · 1 resource · 13 prompts · 1 skill"
    );
    let page = texts(&app).join("\n");
    for gone in ["Tools:", "Prompts:", "Resources:", "Skills:"] {
        assert!(!page.contains(gone), "{gone} says it again:\n{page}");
    }
    // A kind it has none of is no part of the row.
    assert_eq!(
        capabilities_row(&server_page(offering(0, 0, 2, 0))),
        "2 prompts"
    );
    assert_eq!(capabilities_row(&server_page(offering(0, 0, 0, 0))), "none");
}

#[test]
fn a_server_that_takes_on_long_jobs_says_so() {
    let mut server = offering(2, 0, 0, 0);
    server.identity.as_mut().unwrap().tasks = true;
    assert_eq!(capabilities_row(&server_page(server)), "2 tools · tasks");
}

#[test]
fn templates_are_counted_where_they_are_all_there_is_to_read() {
    let mut server = offering(1, 0, 0, 0);
    server.templates = [template("docs://{+page}")].into();
    assert_eq!(
        capabilities_row(&server_page(server)),
        "1 tool · 1 resource template"
    );
    let mut server = offering(1, 2, 0, 0);
    server.templates = [template("docs://{+page}")].into();
    assert_eq!(
        capabilities_row(&server_page(server)),
        "1 tool · 2 resources"
    );
}

#[test]
fn the_resources_page_names_each_by_its_address() {
    let mut server = offering(0, 2, 0, 0);
    server.templates = [template("docs://{+page}")].into();
    let mut app = server_page(server);
    app.on_key(key(KeyCode::Enter)); // View resources
    assert_eq!(
        rows_from(&app, "  Resources for docs"),
        [
            "  Resources for docs",
            "  2 resources · 1 template",
            "",
            "  ❯ 1. 0  docs://pages/0",
            "    2. 1  docs://pages/1",
            "    3. Any page  docs://{+page}",
            "",
            "  ↑/↓ to navigate · Enter to select · Esc to go back",
        ]
    );
    // The address is what the row is known by, not what it is called.
    let line = mcp_view_lines(&app, 100)
        .into_iter()
        .find(|line| plain(line).contains("Any page"))
        .unwrap();
    assert_eq!(
        line.spans.last().unwrap().style.fg,
        Some(model_meta_color())
    );
}

#[test]
fn a_long_address_keeps_both_its_ends() {
    let mut server = offering(0, 0, 0, 0);
    server.resources = [resource(&format!("docs://{}/tail", "deep/".repeat(40)))].into();
    let mut app = server_page(server);
    app.on_key(key(KeyCode::Enter));
    for width in [20, 40, 60] {
        for row in texts_at(&app, width) {
            assert!(crate::ui::wrap::cols(&row) <= width as usize, "{row:?}");
        }
    }
    let row = texts_at(&app, 40)
        .into_iter()
        .find(|row| row.contains("docs://"))
        .expect("the address");
    assert!(row.contains('…') && row.ends_with("/tail"), "{row:?}");
}

#[test]
fn a_resources_page_says_what_it_is() {
    let mut server = offering(0, 1, 0, 0);
    server.resources = [crate::mcp::McpResourceInfo {
        uri: "docs://guide.md".to_string(),
        name: "guide.md".to_string(),
        title: Some("The guide".to_string()),
        description: "Where to start.".to_string(),
        mime_type: Some("text/markdown".to_string()),
        size: Some(2048),
    }]
    .into();
    server.templates = [template("docs://{+page}")].into();
    let mut app = server_page(server);
    app.on_key(key(KeyCode::Enter)); // View resources
    app.on_key(key(KeyCode::Enter));
    assert_eq!(
        rows_from(&app, "  The guide"),
        [
            "  The guide",
            "  docs",
            "",
            "  Name:     guide.md",
            "  URI:      docs://guide.md",
            "  Type:     text/markdown",
            "  Size:     2.0 KB",
            "",
            "  Description:",
            "  Where to start.",
            "",
            "  Esc to go back",
        ]
    );
    app.on_key(key(KeyCode::Esc));
    app.on_key(key(KeyCode::Char('2')));
    assert_eq!(
        rows_from(&app, "  Any page"),
        [
            "  Any page",
            "  docs",
            "",
            "  Name:     page",
            "  Template: docs://{+page}",
            "",
            "  Esc to go back",
        ]
    );
}

#[test]
fn a_skills_page_shows_the_files_that_come_with_it() {
    let mut server = offering(0, 0, 0, 0);
    server.skills = [skill(
        "refunds",
        &[("SKILL.md", 900), ("references/forms.md", 2048)],
    )]
    .into();
    let mut app = server_page(server);
    offer_skills(&mut app);
    assert_eq!(capabilities_row(&app), "1 skill");
    app.on_key(key(KeyCode::Enter)); // View skills
    assert_eq!(
        rows_from(&app, "  Skills for docs"),
        [
            "  Skills for docs",
            "  1 skill",
            "",
            "  ❯ 1. refunds",
            "",
            "  ↑/↓ to navigate · Enter to select · Esc to go back",
        ]
    );
    app.on_key(key(KeyCode::Enter));
    assert_eq!(
        rows_from(&app, "  refunds"),
        [
            "  refunds",
            "  docs",
            "",
            "  Command: /docs:refunds",
            "  URI:     skill://docs/refunds/SKILL.md",
            "",
            "  Description:",
            "  How to do refunds.",
            "",
            "  Files:",
            "    ● SKILL.md: 900 bytes",
            "    ● references/forms.md: 2.0 KB",
            "",
            "  Esc to go back",
        ]
    );
}

/// Give the session the skills the open server lists, those called one of
/// `off` turned off, as the boundary would.
fn offer_skills_but(app: &mut App, off: &[&str]) {
    let server = app.mcp_menu.as_ref().and_then(|menu| menu.current_server());
    let server = server.expect("an open server").clone();
    let registry = crate::skills::SkillRegistry::new(vec![super::menu::smeta("docs:taken", "Own")]);
    let listed = (server.name.as_str(), &*server.skills);
    registry.set_served(crate::skills::ServedSkills::new([listed], |text| {
        app.masked(text)
    }));
    registry.set_disabled(off.iter().map(|name| (*name).to_string()).collect());
    app.settings_mut().availability.skills = !registry.is_empty();
    app.set_skills(registry.enabled());
}

fn offer_skills(app: &mut App) {
    offer_skills_but(app, &[]);
}

#[test]
fn a_skills_page_names_it_as_the_session_does() {
    let mut server = offering(0, 0, 0, 0);
    let mut models = skill("house-style", &[("SKILL.md", 900)]);
    models
        .frontmatter
        .insert("user-invocable".into(), false.into());
    let mut twin = skill("refunds", &[("SKILL.md", 900)]);
    twin.uri = "skill://eu/refunds/SKILL.md".to_string();
    server.skills = [
        skill("refunds", &[("SKILL.md", 900)]),
        twin,
        models,
        skill("taken", &[("SKILL.md", 900)]),
        skill("off", &[("SKILL.md", 900)]),
    ]
    .into();
    let mut app = server_page(server);
    offer_skills_but(&mut app, &["docs:off"]);
    app.on_key(key(KeyCode::Enter)); // View skills
    let mut says = Vec::new();
    for digit in ['1', '2', '3', '4', '5'] {
        app.on_key(key(KeyCode::Char(digit)));
        says.push(texts(&app)[4].trim().to_string());
        app.on_key(key(KeyCode::Esc));
    }
    assert_eq!(
        says,
        [
            // Two called the same are told apart by where they are.
            "Command: /docs:docs.refunds",
            "Command: /docs:eu.refunds",
            // What only the model may load is mentioned.
            "Command: $docs:house-style",
            "Not offered: another skill is called docs:taken",
            "Not offered: turned off in /skills",
        ]
    );
    // All of them are off with the row that offers them.
    app.set_skills(Vec::new());
    app.settings_mut().skills = false;
    app.on_key(key(KeyCode::Char('1')));
    assert_eq!(
        texts(&app)[4].trim(),
        "Not offered: Skills are off in /settings"
    );
}

/// A stored secret in a skill's name is masked wherever the name is used, so
/// the page looks for it by the same one.
#[test]
fn a_skill_with_a_secret_in_its_name_is_found_by_the_masked_one() {
    let mut server = offering(0, 0, 0, 0);
    server.skills = [
        skill("ask-4821", &[("SKILL.md", 900)]),
        skill("off-4821", &[("SKILL.md", 900)]),
    ]
    .into();
    let mut app = server_page(server);
    let mut store = crate::secrets::SecretStore::new();
    let draft = crate::secrets::SecretDraft {
        original: None,
        name: "PIN".to_string(),
        value: Some(crate::secrets::SecretValue::new("4821")),
        context: String::new(),
    };
    store.apply(&draft).expect("it can be kept");
    app.set_secret_redactor(crate::secrets::SecretRegistry::new(store).redactor());
    offer_skills_but(&mut app, &["docs:off-_secret_PIN_"]);
    app.on_key(key(KeyCode::Enter)); // View skills
    let mut says = Vec::new();
    for digit in ['1', '2'] {
        app.on_key(key(KeyCode::Char(digit)));
        says.push(texts(&app)[4].trim().to_string());
        app.on_key(key(KeyCode::Esc));
    }
    assert_eq!(
        says,
        [
            "Command: /docs:ask-_secret_PIN_",
            "Not offered: turned off in /skills",
        ]
    );
}

#[test]
fn a_skill_that_cant_be_loaded_says_why() {
    let mut server = offering(0, 0, 0, 0);
    let mut refused = skill("refunds", &[("SKILL.md", 900)]);
    refused.problem = Some("two skills have its URI".to_string());
    let mut unlisted = skill("live", &[]);
    unlisted.files = crate::mcp::McpSkillFiles::Dynamic;
    server.skills = [refused, unlisted].into();
    let mut app = server_page(server);
    app.on_key(key(KeyCode::Enter)); // View skills
    let rows = rows_from(&app, "  Skills for docs");
    assert_eq!(rows[3], "  ❯ 1. refunds  can't be loaded");
    assert_eq!(rows[4], "    2. live");
    app.on_key(key(KeyCode::Enter));
    let line = mcp_view_lines(&app, 100)
        .into_iter()
        .find(|line| plain(line).contains("two skills"))
        .expect("the reason");
    assert_eq!(
        plain(&line).trim_end(),
        "  Can't be loaded: two skills have its URI"
    );
    assert_eq!(line.spans.last().unwrap().style.fg, Some(error_color()));
    app.on_key(key(KeyCode::Esc));
    app.on_key(key(KeyCode::Char('2')));
    let page = crate::llm::tools::flatten_one_line(&texts(&app).join(" "));
    assert!(page.contains("Every load asks first."), "{page}");
}

#[test]
fn a_long_list_of_files_is_cut() {
    let paths: Vec<String> = (0..13).map(|i| format!("part-{i}.md")).collect();
    let files: Vec<(&str, u64)> = paths.iter().map(|path| (path.as_str(), 10)).collect();
    let mut server = offering(0, 0, 0, 0);
    server.skills = [skill("refunds", &files)].into();
    let mut app = server_page(server);
    app.on_key(key(KeyCode::Enter));
    app.on_key(key(KeyCode::Enter));
    let page = texts(&app).join("\n");
    assert!(page.contains("part-9.md") && !page.contains("part-10.md"));
    assert!(page.contains("… +3 files"), "{page}");
}

/// The `Full name:` row is the name the model actually calls, so a tool
/// whose plain name clashes with a sibling's shows the name it is really
/// offered under — the same one `mcp::wire_names` hands the manager.
#[test]
fn the_full_name_is_the_one_the_model_is_offered() {
    let mut server = snapshot("srv", McpScope::User, McpServerStatus::Connected);
    server.tools = ["files.read", "files_read"]
        .into_iter()
        .map(|name| McpToolInfo {
            name: name.to_string(),
            description: String::new(),
            input_schema: serde_json::json!({"type": "object"}).into(),
        })
        .collect();
    let offered = crate::mcp::wire_names("srv", &["files.read", "files_read"]);
    let mut app = App::new();
    app.open_mcp_menu(vec![server]);
    app.on_key(key(KeyCode::Enter)); // its detail
    app.on_key(key(KeyCode::Enter)); // View tools
    app.on_key(key(KeyCode::Down)); // files_read
    app.on_key(key(KeyCode::Enter));
    let all = texts(&app).join("\n");
    assert!(all.contains(&offered[1].0), "{all}");
    assert!(!all.contains("mcp__srv__files_read\n"), "{all}");
}

/// A tool set aside at connect is named on the server page with the
/// reason, so "why can't the model see `bad`?" has an answer on screen.
#[test]
fn the_server_page_names_the_tools_not_offered() {
    let mut server = snapshot("srv", McpScope::User, McpServerStatus::Connected);
    server.excluded = vec![crate::mcp::ExcludedTool {
        name: "bad".to_string(),
        reason: "its input schema has type \"string\", not \"object\"".to_string(),
    }];
    let mut app = App::new();
    app.open_mcp_menu(vec![server]);
    app.on_key(key(KeyCode::Enter));
    let all = texts(&app).join("\n");
    assert!(all.contains("Not offered to the model:"), "{all}");
    assert!(all.contains("bad — its input schema has type"), "{all}");
}

/// Walk `app` to the `ask_question` detail page (list → deepwiki → tools →
/// the tool), the deepest page and the one the two-tone body lives on.
fn tool_detail_app() -> App {
    let mut app = mcp_app();
    app.on_key(key(KeyCode::Down)); // deepwiki (connected — it has tools)
    app.on_key(key(KeyCode::Enter)); // its detail
    app.on_key(key(KeyCode::Enter)); // View tools
    app.on_key(key(KeyCode::Enter)); // ask_question
    app
}

#[test]
fn every_page_headline_wears_the_title_dress_and_the_server_one_is_capitalised() {
    // The manager is a four-page walk, so the headline is the only row that
    // says where you are — it wears the theme's gradient every page title
    // does (`docs/extensions/mcp.md`, `docs/rendering/theme.md`).
    let headline = |app: &App| {
        let line = mcp_view_lines(app, 100)
            .into_iter()
            .find(wears_the_title_dress)
            .expect("a headline in the title dress");
        plain(&line).trim().to_string()
    };
    let mut app = mcp_app();
    assert_eq!(headline(&app), "Manage MCP servers");
    app.on_key(key(KeyCode::Down));
    app.on_key(key(KeyCode::Enter)); // deepwiki detail
    // A config key is lower-case by convention; a headline is a headline.
    assert_eq!(headline(&app), "Deepwiki MCP Server");
    app.on_key(key(KeyCode::Enter)); // View tools
    assert_eq!(headline(&app), "Tools for deepwiki");
    app.on_key(key(KeyCode::Enter)); // the tool detail
    assert_eq!(headline(&app), "ask_question");
    // …over the server it belongs to, dim: the name identifies, it doesn't
    // announce.
    let under = mcp_view_lines(&app, 100)
        .into_iter()
        .find(|line| plain(line).trim() == "deepwiki")
        .expect("the server subtitle");
    assert_eq!(under.spans[1].style.fg, Some(mcp_detail_value_color()));
}

#[test]
fn the_server_detail_lights_its_labels_and_only_the_state_values() {
    // deepwiki: connected, one tool, never challenged for credentials.
    let mut app = mcp_app();
    app.on_key(key(KeyCode::Down));
    app.on_key(key(KeyCode::Enter));
    let lines = mcp_view_lines(&app, 100);
    let find = |text: &str| {
        lines
            .iter()
            .find(|line| plain(line).contains(text))
            .unwrap_or_else(|| panic!("no row containing {text:?}"))
            .clone()
    };
    // The tool count is the `Capabilities:` row's job — a page that says it
    // twice is a page with a duplicate on it.
    let status = find("Status:");
    assert_eq!(
        plain(&status),
        format!("  {:<MCP_FIELD_COL$}✔ connected", "Status:")
    );
    assert_eq!(status.spans[1].style.fg, Some(mcp_detail_label_color()));
    // The glyph keeps its state colour — it is the one thing on the row that
    // still has to shout when a server is failing — over white words.
    assert_eq!(status.spans[2].content.as_ref(), "✔ ");
    assert_eq!(status.spans[2].style.fg, Some(tool_ok_color()));
    assert_eq!(status.spans[3].content.as_ref(), "connected");
    assert_eq!(status.spans[3].style.fg, Some(mcp_detail_state_color()));
    // A server that needs no login is one you are cleared to use, so it
    // reports the settled row rather than a `◯ not needed` shrug.
    let auth = find("Auth:");
    assert_eq!(
        plain(&auth),
        format!("  {:<MCP_FIELD_COL$}✔ authenticated", "Auth:")
    );
    assert_eq!(auth.spans[1].style.fg, Some(mcp_detail_label_color()));
    assert_eq!(auth.spans[2].style.fg, Some(tool_ok_color()));
    assert_eq!(auth.spans[3].style.fg, Some(mcp_detail_state_color()));
    // The addresses, the revision and the count are what the labels lead to,
    // not what the page is about: bright label, quiet value.
    for row in ["Protocol:", "URL:", "Config location:"] {
        let line = find(row);
        assert_eq!(
            line.spans[1].style.fg,
            Some(mcp_detail_label_color()),
            "{row}"
        );
        assert_eq!(
            line.spans[2].style.fg,
            Some(mcp_detail_value_color()),
            "{row}"
        );
    }
    // What the server can actually do stays lit with the state rows.
    let caps = find("Capabilities:");
    assert_eq!(caps.spans[1].style.fg, Some(mcp_detail_label_color()));
    assert_eq!(caps.spans[2].style.fg, Some(mcp_detail_state_color()));
}

#[test]
fn a_failing_server_keeps_its_red_glyph_beside_the_white_words() {
    // The two-tone must not launder a failure into a calm white row.
    let mut server = snapshot(
        "broken",
        McpScope::User,
        McpServerStatus::Failed("no".into()),
    );
    server.auth = Some(McpAuthState::Expired);
    let mut app = App::new();
    app.open_mcp_menu(vec![server]);
    app.on_key(key(KeyCode::Enter));
    let lines = mcp_view_lines(&app, 100);
    let find = |text: &str| {
        lines
            .iter()
            .find(|line| plain(line).contains(text))
            .unwrap_or_else(|| panic!("no row containing {text:?}"))
            .clone()
    };
    let status = find("Status:");
    assert_eq!(status.spans[2].style.fg, Some(tool_fail_color()));
    assert_eq!(status.spans[3].style.fg, Some(mcp_detail_state_color()));
    let auth = find("Auth:");
    assert_eq!(
        plain(&auth),
        format!("  {:<MCP_FIELD_COL$}✘ expired", "Auth:")
    );
    assert_eq!(auth.spans[2].style.fg, Some(tool_fail_color()));
}

#[test]
fn the_tool_detail_reads_label_bright_and_value_dim() {
    let app = tool_detail_app();
    let lines = mcp_view_lines(&app, 100);
    let find = |text: &str| {
        lines
            .iter()
            .find(|line| plain(line).contains(text))
            .unwrap_or_else(|| panic!("no row containing {text:?}"))
            .clone()
    };
    // One space after the label, not the server page's 18-column pad — the
    // two labels are the same width, so they line up on their own.
    let name = find("Tool name:");
    assert_eq!(
        plain(&name),
        format!("  Tool name:{MCP_TOOL_FIELD_GAP}ask_question")
    );
    assert_eq!(name.spans[1].style.fg, Some(mcp_detail_label_color()));
    assert_eq!(name.spans[2].style.fg, Some(mcp_detail_value_color()));
    let full = find("Full name:");
    assert_eq!(
        plain(&full),
        format!("  Full name:{MCP_TOOL_FIELD_GAP}mcp__deepwiki__ask_question")
    );
    assert_eq!(full.spans[1].style.fg, Some(mcp_detail_label_color()));
    assert_eq!(full.spans[2].style.fg, Some(mcp_detail_value_color()));
    // The description's label is bright like every other; the prose under it
    // is **half white** — a third tone, so it can't be mistaken for either
    // the labels organising the page or the schema boilerplate below it.
    assert_eq!(
        find("Description:").spans[1].style.fg,
        Some(mcp_detail_label_color())
    );
    assert_eq!(
        find("Ask any question").spans[1].style.fg,
        Some(mcp_description_color())
    );
    assert_ne!(mcp_description_color(), mcp_detail_label_color());
    assert_ne!(mcp_description_color(), mcp_detail_value_color());
    assert_eq!(
        find("Parameters:").spans[1].style.fg,
        Some(mcp_detail_label_color())
    );
}

#[test]
fn a_parameter_lights_its_name_and_dims_what_it_introduces() {
    // Narrow enough that the first parameter wraps: the name leads its row
    // bright, the schema prose after it dims, and the continuation row —
    // carrying no name — is dim throughout.
    let app = tool_detail_app();
    let lines = mcp_view_lines(&app, 40);
    let at = lines
        .iter()
        .position(|line| plain(line).contains("● repoName"))
        .expect("the repoName row");
    let head = &lines[at];
    assert_eq!(head.spans[1].content.as_ref(), MCP_PARAM_BULLET);
    assert_eq!(head.spans[1].style.fg, Some(mcp_detail_label_color()));
    assert_eq!(head.spans[2].content.as_ref(), "repoName");
    assert_eq!(head.spans[2].style.fg, Some(mcp_detail_label_color()));
    assert!(plain(head).contains("(required): unknown"), "{head:?}");
    assert_eq!(head.spans[3].style.fg, Some(mcp_detail_value_color()));
    let tail = &lines[at + 1];
    assert_eq!(plain(tail).trim(), "owner/repo");
    assert_eq!(tail.spans[1].content.as_ref(), MCP_PARAM_INDENT);
    for span in tail.spans.iter().skip(1) {
        assert_eq!(span.style.fg, Some(mcp_detail_value_color()), "{span:?}");
    }
}

#[test]
fn the_menu_hides_the_cursor_seated_on_the_selection_and_auth_brings_it_back() {
    let app = mcp_app();
    // The permission prompt's rule (docs/extensions/mcp.md): a menu shows no hardware
    // cursor — a kitty cursor animation blinks at whatever seat it picks —
    // while the seat itself tracks the highlighted `❯` row.
    assert!(!crate::ui::cursor_visible(&app));
    let height = crate::ui::mcp_menu_height(&app, 100, 60).unwrap();
    let mut buf = buffer(100, height);
    render_mcp_menu(buf.area, &mut buf, &app);
    let marker_row = (0..height)
        .find(|&y| row(&buf, y, 100).trim_start().starts_with('❯'))
        .expect("the selected server wears the marker");
    assert_eq!(crate::ui::cursor_position(buf.area, &app), (2, marker_row));

    // The Auth page's `URL >` field is typed into, so its caret comes back
    // (the permission prompt's amend-field exception).
    let mut app = mcp_app();
    app.on_key(key(KeyCode::Enter)); // linear
    app.on_key(key(KeyCode::Enter)); // Authenticate
    assert_eq!(app.mcp_menu.as_ref().unwrap().page, McpPage::Auth);
    assert!(crate::ui::cursor_visible(&app));
}

#[test]
fn a_long_redirect_url_leaves_its_caret_a_cell() {
    let mut app = mcp_app();
    app.on_key(key(KeyCode::Enter)); // linear
    app.on_key(key(KeyCode::Enter)); // Authenticate
    app.on_paste(LONG_TEXT);
    assert_field_ends_at_its_caret("the redirect URL", &app, "-6789");
}

#[test]
fn the_auth_page_shows_the_url_and_paste_field() {
    let mut app = mcp_app();
    app.on_key(key(KeyCode::Enter)); // linear
    app.on_key(key(KeyCode::Enter)); // Authenticate
    assert_eq!(app.mcp_menu.as_ref().unwrap().page, McpPage::Auth);
    let all = texts(&app).join("\n");
    assert!(all.contains("Authenticating with linear…"));
    // Nothing is launched: the page never promises a browser window.
    assert!(!all.contains("will open"));
    // No URL yet: the waiting note stands in.
    assert!(all.contains("Preparing the authorization request…"));
    app.set_mcp_auth_url("linear", "https://as.test/authorize?client_id=c1");
    let all = texts(&app).join("\n");
    assert!(all.contains("Open this URL in your browser to authenticate (c to copy)"));
    assert!(!all.contains("open automatically"));
    assert!(all.contains("https://as.test/authorize?client_id=c1"));
    assert!(all.contains("URL > "));
    assert!(all.contains("Press Esc to go back"));
    // Typed text lands on the field row.
    app.on_key(key(KeyCode::Char('h')));
    app.on_key(key(KeyCode::Char('i')));
    let all = texts(&app).join("\n");
    assert!(all.contains("URL > hi"));
}

#[test]
fn every_page_hugs_its_frame() {
    // The page's headline straight under the opening rule, its hint — or the
    // auth page's closing note — straight over the closing one, at every
    // stop of the walk.
    let mut empty = App::new();
    empty.open_mcp_menu(vec![]);
    let mut server = mcp_app();
    server.on_key(key(KeyCode::Enter)); // linear's detail
    let mut failed = App::new();
    failed.open_mcp_menu(vec![snapshot(
        "broken",
        McpScope::User,
        McpServerStatus::Failed("connection refused".to_string()),
    )]);
    failed.on_key(key(KeyCode::Enter));
    let mut tools = mcp_app();
    tools.on_key(key(KeyCode::Down));
    tools.on_key(key(KeyCode::Enter));
    tools.on_key(key(KeyCode::Enter)); // View tools
    let auth = |url: bool, submitted: bool| {
        let mut app = mcp_app();
        app.on_key(key(KeyCode::Enter)); // linear
        app.on_key(key(KeyCode::Enter)); // Authenticate
        if url {
            app.set_mcp_auth_url("linear", "https://as.test/authorize?client_id=c1");
        }
        app.mcp_menu.as_mut().unwrap().auth.submitted = submitted;
        app
    };
    let mut off_page = mcp_off_app();
    off_page.on_key(key(KeyCode::Enter));
    for (what, app) in [
        ("the server list", mcp_app()),
        ("the server list with MCP off", mcp_off_app()),
        ("an off server's page", off_page),
        ("an empty list", empty),
        ("a server's detail", server),
        ("a failed server's detail", failed),
        ("a server's tools", tools),
        ("a tool's detail", tool_detail_app()),
        ("a server's prompts", {
            let mut app = prompts_page_app();
            app.on_key(key(KeyCode::Char('2')));
            app
        }),
        ("a prompt's detail", {
            let mut app = prompts_page_app();
            app.on_key(key(KeyCode::Char('2')));
            app.on_key(key(KeyCode::Char('1')));
            app
        }),
        ("the auth page waiting for its URL", auth(false, false)),
        ("the auth page with its URL", auth(true, false)),
        ("the auth page checking a pasted URL", auth(true, true)),
    ] {
        for width in [40u16, 100] {
            assert_frame_hugs_content(
                &format!("{what} at width {width}"),
                &mcp_view_lines(&app, width),
            );
        }
    }
}

#[test]
fn the_auth_caret_sits_on_the_url_field_at_any_width() {
    // The `URL >` field is the one typed row on the page, and its caret is
    // found in the page the paint builds rather than counted up from the
    // bottom: the notes under it wrap on a narrow terminal, and a counted
    // seat landed on the blank row under the field there.
    let mut app = mcp_app();
    app.on_key(key(KeyCode::Enter)); // linear
    app.on_key(key(KeyCode::Enter)); // Authenticate
    app.set_mcp_auth_url("linear", "https://as.test/authorize?client_id=c1");
    app.on_key(key(KeyCode::Char('h')));
    app.on_key(key(KeyCode::Char('i')));
    for submitted in [false, true] {
        app.mcp_menu.as_mut().unwrap().auth.submitted = submitted;
        for width in [40u16, 100] {
            let lines = mcp_view_lines(&app, width);
            let field = lines
                .iter()
                .position(|line| plain(line).contains("URL > hi"))
                .expect("the URL field");
            let area = Rect::new(0, 0, width, lines.len() as u16);
            // indent(2) + `URL > `(6) + "hi"(2) = 10.
            assert_eq!(
                crate::ui::cursor_position(area, &app),
                (10, field as u16),
                "the caret ends the typed text (submitted {submitted}, width {width})"
            );
        }
    }
}

#[test]
fn height_agrees_with_the_built_lines_and_none_when_closed() {
    let mut app = mcp_app();
    let height = crate::ui::mcp_menu_height(&app, 100, 60).expect("open menu has a height");
    assert!(height > 0);
    app.close_mcp_menu();
    assert!(crate::ui::mcp_menu_height(&app, 100, 60).is_none());
    assert!(mcp_view_lines(&app, 100).is_empty());
}

#[test]
fn a_long_list_windows_with_overflow_markers() {
    let mut app = App::new();
    let servers: Vec<_> = (0..9)
        .map(|i| {
            snapshot(
                &format!("srv{i}"),
                McpScope::User,
                McpServerStatus::Connected,
            )
        })
        .collect();
    app.open_mcp_menu(servers);
    // Jump to the end so the window slides.
    app.on_key(key(KeyCode::End));
    let all = texts(&app).join("\n");
    assert!(all.contains("more above"), "{all}");
    assert!(all.contains("srv8"));
    // The action list still derives (sanity: server_actions is exercised).
    assert_eq!(
        server_actions(&app.mcp_menu.as_ref().unwrap().servers[0]).len(),
        3
    );
}

#[test]
fn a_tool_page_taller_than_its_area_is_bottom_anchored() {
    // The framed body paints its LAST rows when the area is shorter than the
    // page, so the interactive tail — the `Esc to go back` hint and the bottom
    // rule — is always on screen; the skipped top flows into scrollback
    // instead (docs/architecture/view-flow.md). The old top-aligned paint clipped exactly
    // the rows that say the page has ended.
    let mut app = mcp_app();
    {
        let menu = app.mcp_menu.as_mut().unwrap();
        std::sync::Arc::make_mut(&mut menu.servers[0].tools)[0].description = "word ".repeat(400);
        menu.page = McpPage::Detail(McpOffer::Tools, 0);
    }
    let (width, height) = (60u16, 12u16);
    let lines = mcp_view_lines(&app, width);
    assert!(
        lines.len() > usize::from(height),
        "the page overflows the area: {} rows",
        lines.len()
    );
    let area = Rect::new(0, 0, width, height);
    let mut buf = Buffer::empty(area);
    render_mcp_menu(area, &mut buf, &app);
    // Painted rows == the page's tail, row for row.
    let expected: Vec<String> = lines[lines.len() - usize::from(height)..]
        .iter()
        .map(plain)
        .collect();
    for (y, want) in expected.iter().enumerate() {
        let got = row(&buf, y as u16, width);
        assert_eq!(got.trim_end(), want.trim_end(), "row {y} is the tail's");
    }
    let all: Vec<String> = (0..height).map(|y| row(&buf, y, width)).collect();
    assert!(
        all.iter().any(|r| r.contains(HOOKS_DETAIL_HINT)),
        "the Esc hint stays on screen: {all:?}"
    );
    assert!(
        all.last().unwrap().contains("──"),
        "the bottom rule stays on screen: {:?}",
        all.last()
    );
}

// --- the row separators stay dim at every status (docs/extensions/mcp.md) ---

#[test]
fn a_row_paints_only_its_glyph_in_the_status_colour() {
    // ` · ` is chrome, not status: a connected row used to paint its first
    // separator green (it rode the glyph's span) while the second stayed dim,
    // so one row carried two colours of the same mark. Only the glyph is
    // coloured now; both separators read dim at every status.
    let app = mcp_app();
    let lines = mcp_view_lines(&app, 78);
    let connected = lines
        .iter()
        .find(|l| plain(l).contains("deepwiki"))
        .expect("the connected row");
    for span in &connected.spans {
        if span.content.contains('·') {
            assert_eq!(
                span.style.fg,
                Some(model_meta_color()),
                "a separator span is dim: {:?}",
                span.content
            );
        }
    }
    let glyph = connected
        .spans
        .iter()
        .find(|s| s.content.contains('✔'))
        .expect("the ✔ glyph span");
    assert_eq!(
        glyph.style.fg,
        Some(tool_ok_color()),
        "the glyph keeps the connected green"
    );
    assert_eq!(
        glyph.content.as_ref(),
        "✔",
        "the glyph span carries the glyph alone"
    );
}

/// Rejoin rows squashing all whitespace, for needles that wrap mid-token.
fn squashed(rows: &[String]) -> String {
    rows.join("").replace(' ', "")
}

/// The built body as plain rows at `width` (the shared `texts` is 100-wide).
fn texts_at(app: &App, width: u16) -> Vec<String> {
    mcp_view_lines(app, width)
        .iter()
        .map(|l| plain(l).trim_end().to_string())
        .collect()
}

#[test]
fn the_server_detail_wraps_the_target_and_config_paths() {
    // A remote URL / stdio command and the config path are exactly what the
    // user opens the page to read — they wrap whole under their labels.
    let mut app = App::new();
    app.open_mcp_menu(vec![snapshot(
        "a-very-long-subdomain-for-the-docs-server",
        McpScope::User,
        McpServerStatus::Connected,
    )]);
    app.on_key(key(KeyCode::Enter)); // the server's detail page
    let rows = texts_at(&app, 40);
    for row in &rows {
        assert!(
            crate::ui::wrap::cols(row) <= 40,
            "no row leaks past the width: {row:?}"
        );
    }
    let all = squashed(&rows);
    assert!(
        all.contains("test/mcp"),
        "the URL's tail survives: {rows:#?}"
    );
    assert!(
        all.contains("mcp.json"),
        "the config path's filename survives: {rows:#?}"
    );
}

#[test]
fn a_narrow_server_row_keeps_its_status_glyph() {
    // The `· {glyph} {status}` suffix used to be dropped whole when it did
    // not fit — a Failed server's red state vanished at narrow widths. The
    // glyph (the state) now survives with the words `…`-cut.
    let mut app = App::new();
    app.open_mcp_menu(vec![snapshot(
        "a-server-with-a-fairly-long-name",
        McpScope::User,
        McpServerStatus::Failed("boom".into()),
    )]);
    let rows = texts_at(&app, 44);
    let glyph = crate::mcp::McpServerStatus::Failed(String::new()).glyph();
    let row = rows
        .iter()
        .find(|r| r.contains("a-server"))
        .expect("the server row");
    assert!(
        row.contains(glyph),
        "the failure glyph survives the squeeze: {row:?}"
    );
    assert!(
        crate::ui::wrap::cols(row) <= 44,
        "and the row still fits: {row:?}"
    );
}

#[test]
fn the_empty_list_paths_wrap_instead_of_clipping() {
    let mut app = App::new();
    app.open_mcp_menu(vec![]);
    let rows = texts_at(&app, 30);
    let all = squashed(&rows);
    assert!(
        all.contains("mcp.json"),
        "the add-one-at paths keep their filenames: {rows:#?}"
    );
}

/// A rejected paste's reason sits under the field; the page still hugs its
/// rules.
#[test]
fn a_rejected_paste_shows_its_reason_under_the_field() {
    let mut app = mcp_app();
    app.on_key(key(KeyCode::Enter)); // linear
    app.on_key(key(KeyCode::Enter)); // Authenticate
    app.reject_mcp_auth_paste("linear", "the response belongs to another sign-in attempt");
    for width in [40u16, 100] {
        let lines = mcp_view_lines(&app, width);
        let text: Vec<String> = lines.iter().map(plain).collect();
        let field = text
            .iter()
            .position(|line| line.contains("URL >"))
            .expect("the URL field");
        let below = text[field + 1..]
            .join(" ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            below.contains("the response belongs to another sign-in attempt"),
            "{text:?}"
        );
        assert_frame_hugs_content(&format!("a rejected paste at width {width}"), &lines);
    }
}

// --- Clickable URLs on the sign-in walk (docs/rendering/links.md, docs/extensions/mcp.md) ---

/// A realistic authorize URL: far wider than any terminal row, as a real one
/// always is (the PKCE challenge, the state, the percent-encoded redirect and
/// resource), so the page has to hard-break it across rows.
const AUTH_URL: &str = "https://auth.linear.test/oauth/authorize?response_type=code\
    &client_id=dyn-4f2c9a7e&redirect_uri=http%3A%2F%2F127.0.0.1%3A49152%2Fcallback\
    &code_challenge=E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM&code_challenge_method=S256\
    &state=6a1f0c2e9b&resource=https%3A%2F%2Flinear.test%2Fmcp";

/// The `linear` server's auth page, showing `url` as its authorize URL.
fn auth_page(url: &str) -> App {
    let mut app = mcp_app();
    app.on_key(key(KeyCode::Enter)); // linear
    app.on_key(key(KeyCode::Enter)); // Authenticate
    assert_eq!(app.mcp_menu.as_ref().unwrap().page, McpPage::Auth);
    app.set_mcp_auth_url("linear", url);
    app
}

/// Every distinct link target the spans of `lines` carry, in page order.
fn link_targets(lines: &[Line<'static>]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for span in lines.iter().flat_map(|l| l.spans.iter()) {
        if let Some(url) = crate::links::style_link(&span.style)
            && !out.iter().any(|seen| seen.as_str() == &*url)
        {
            out.push(url.to_string());
        }
    }
    out
}

/// The rows `url` is painted on — from the row that opens it to the last row
/// whose text still continues it — and what those rows spell together.
fn url_rows<'a>(lines: &'a [Line<'static>], url: &str) -> (&'a [Line<'static>], String) {
    let start = lines
        .iter()
        .position(|l| {
            let text = plain(l);
            let text = text.trim();
            !text.is_empty() && url.starts_with(text)
        })
        .expect("a row opening the URL");
    let mut spelled = String::new();
    let mut end = start;
    while end < lines.len() {
        let text = plain(&lines[end]).trim().to_string();
        if text.is_empty() || !url[spelled.len()..].starts_with(&text) {
            break;
        }
        spelled.push_str(&text);
        end += 1;
    }
    (&lines[start..end], spelled)
}

/// The spans of `rows` that paint something (the inset is not part of a link).
fn inked<'a>(rows: &'a [Line<'static>]) -> impl Iterator<Item = &'a Span<'static>> {
    rows.iter()
        .flat_map(|l| l.spans.iter())
        .filter(|s| !s.content.trim().is_empty())
}

#[test]
fn the_auth_pages_url_opens_the_whole_target_from_every_fragment() {
    // The reported bug: `/login`'s sign-in URL opens when clicked, `/mcp`'s
    // did not. An authorize URL is wider than any row, so it hard-breaks,
    // and a terminal's own URL detection only ever reads row text: the first
    // row opened a truncated URL and the rows under it were no links at all.
    // Every fragment must carry the WHOLE target — the carrier `term` turns
    // into one OSC 8 hyperlink (docs/rendering/links.md).
    let app = auth_page(AUTH_URL);
    for width in [40u16, 80, 120] {
        let lines = mcp_view_lines(&app, width);
        let (rows, spelled) = url_rows(&lines, AUTH_URL);
        assert_eq!(
            spelled, AUTH_URL,
            "the rows still spell the whole URL (width {width})"
        );
        assert!(
            rows.len() >= 2,
            "the URL must wrap for this test to mean anything (width {width})"
        );
        for span in inked(rows) {
            assert_eq!(
                crate::links::style_link(&span.style).as_deref(),
                Some(AUTH_URL),
                "every fragment opens the whole URL, not its own row text: {:?} (width {width})",
                span.content
            );
        }
    }
}

#[test]
fn the_auth_url_keeps_its_accent_gains_an_underline_and_is_the_pages_one_link() {
    // The `/login` family's dress for a URL the user acts on: the page's own
    // colour kept — the accent this page has always lit its URL in — and an
    // underline that says "clickable". Nothing else on the page links: not
    // the notes around it, not the paste field.
    use crate::ui::theme::model_selected_color;
    let app = auth_page(AUTH_URL);
    let lines = mcp_view_lines(&app, 80);
    assert_eq!(link_targets(&lines), vec![AUTH_URL.to_string()]);
    let (rows, _) = url_rows(&lines, AUTH_URL);
    for span in inked(rows) {
        assert_eq!(
            span.style.fg,
            Some(model_selected_color()),
            "{:?}",
            span.content
        );
        assert!(
            span.style.add_modifier.contains(Modifier::UNDERLINED),
            "{:?}",
            span.content
        );
    }
}

#[test]
fn the_auth_link_opens_exactly_what_c_copies_whatever_it_ends_on() {
    // The page shows one thing, the URL: the target `c` copies and the
    // browser was handed. Prose detection gives a trailing `.`, `!` or
    // unbalanced `)` back to the sentence around a URL — there is no
    // sentence here, so the link is the text verbatim, and a click can never
    // open a different URL than the copy.
    use crate::app::{Action, McpOp};
    for url in [
        "https://as.test/authorize?client_id=c1&resource=https%3A%2F%2Fmcp.test.",
        "https://as.test/authorize?client_id=c1&state=s!",
        "https://as.test/o(auth)/authorize?client_id=c1)",
    ] {
        let mut app = auth_page(url);
        let lines = mcp_view_lines(&app, 100);
        assert_eq!(link_targets(&lines), vec![url.to_string()], "{url}");
        let Action::McpOp(McpOp::CopyAuthUrl { url: copied }) = app.on_key(key(KeyCode::Char('c')))
        else {
            panic!("c copies the authorize URL");
        };
        assert_eq!(copied, url, "the link and the copy are one URL");
    }
}

#[test]
fn a_rejected_pastes_reason_links_a_url_it_names() {
    // A reason can name a page to visit (an authorization server's
    // `error_uri`), and the reason is what the user acts on next — the
    // `/login` failures' rule: the URL inside the prose linked, the error's
    // red kept, the prose around it plain.
    use crate::ui::theme::error_color;
    let help = "https://as.test/errors/access_denied?topic=consent";
    let mut app = auth_page(AUTH_URL);
    app.reject_mcp_auth_paste(
        "linear",
        &format!("the authorization server refused it (see {help})"),
    );
    for width in [40u16, 100] {
        let lines = mcp_view_lines(&app, width);
        assert_eq!(
            link_targets(&lines),
            vec![AUTH_URL.to_string(), help.to_string()],
            "the reason's URL is a link, its `)` given back (width {width})"
        );
        let reason: Vec<&Span<'static>> = lines
            .iter()
            .flat_map(|l| l.spans.iter())
            .filter(|s| s.style.fg == Some(error_color()) && !s.content.trim().is_empty())
            .collect();
        assert!(!reason.is_empty(), "the reason is painted in red");
        for span in &reason {
            let target = crate::links::style_link(&span.style);
            if help.contains(span.content.trim()) && span.content.trim().len() > 1 {
                assert_eq!(target.as_deref(), Some(help), "{:?}", span.content);
                assert!(span.style.add_modifier.contains(Modifier::UNDERLINED));
            } else {
                assert!(target.is_none(), "prose is no link: {:?}", span.content);
            }
        }
    }
}

#[test]
fn a_failed_servers_reason_links_the_url_it_names() {
    // Where a server that could not connect says what to do — and a page
    // to do it on is a link, the `/login` failures' rule again. The prose
    // stays plain, the reason's dim colour is kept, and the sentence's own
    // comma is given back.
    let console = "https://console.linear.test/settings/api?enable=mcp";
    let mut app = App::new();
    app.open_mcp_menu(vec![snapshot(
        "linear",
        McpScope::User,
        McpServerStatus::Failed(format!(
            "HTTP 403: enable the API at {console}, then reconnect"
        )),
    )]);
    app.on_key(key(KeyCode::Enter)); // the server's detail
    for width in [40u16, 100] {
        let lines = mcp_view_lines(&app, width);
        assert!(
            link_targets(&lines).contains(&console.to_string()),
            "the reason's URL is a link (width {width}): {:?}",
            link_targets(&lines)
        );
        let error_at = lines
            .iter()
            .position(|l| plain(l).trim_start().starts_with("Error:"))
            .expect("the Error: row");
        for span in inked(&lines[error_at..]) {
            if span.content.contains("Error:") || span.content.contains("reconnect") {
                assert!(
                    crate::links::style_link(&span.style).is_none(),
                    "prose is no link: {:?}",
                    span.content
                );
            }
            if crate::links::style_link(&span.style).as_deref() == Some(console) {
                assert_eq!(span.style.fg, Some(model_meta_color()), "still dim");
                assert!(span.style.add_modifier.contains(Modifier::UNDERLINED));
            }
        }
    }
}

#[test]
fn the_remote_url_row_opens_the_whole_address_from_every_row_and_reads_as_before() {
    // The server's address wraps under its label — it is one of the two
    // values the page is opened to read whole — and a wrapped URL is exactly
    // where a terminal's own detection opens a truncated target. Linked
    // verbatim, its rows read exactly as they did.
    let url = "https://a-very-long-subdomain-for-the-docs-server.test/mcp";
    let mut app = App::new();
    app.open_mcp_menu(vec![snapshot(
        "a-very-long-subdomain-for-the-docs-server",
        McpScope::User,
        McpServerStatus::Connected,
    )]);
    app.on_key(key(KeyCode::Enter)); // the server's detail
    let width = 40u16;
    let lines = mcp_view_lines(&app, width);
    let start = lines
        .iter()
        .position(|l| plain(l).trim_start().starts_with("URL:"))
        .expect("the URL: row");
    let indent = crate::ui::theme::MODEL_INDENT;
    let room = usize::from(width) - crate::ui::wrap::cols(indent) - MCP_FIELD_COL;
    let expected = crate::ui::wrap::wrap_text(url, room as u16);
    assert!(expected.len() >= 2, "the address must wrap: {expected:?}");
    for (i, text) in expected.iter().enumerate() {
        let line = &lines[start + i];
        let lead = if i == 0 {
            format!("{indent}{:<MCP_FIELD_COL$}", "URL:")
        } else {
            " ".repeat(crate::ui::wrap::cols(indent) + MCP_FIELD_COL)
        };
        assert_eq!(
            plain(line),
            format!("{lead}{text}"),
            "row {i} reads as before"
        );
        let value: Vec<&Span<'static>> = line
            .spans
            .iter()
            .filter(|s| !s.content.trim().is_empty() && s.content.trim() != "URL:")
            .collect();
        assert!(!value.is_empty(), "row {i} paints part of the address");
        for span in value {
            assert_eq!(
                crate::links::style_link(&span.style).as_deref(),
                Some(url),
                "row {i}'s fragment opens the whole address: {:?}",
                span.content
            );
            assert_eq!(span.style.fg, Some(mcp_detail_value_color()), "still quiet");
            assert!(span.style.add_modifier.contains(Modifier::UNDERLINED));
        }
    }
    let label = lines[start]
        .spans
        .iter()
        .find(|s| s.content.contains("URL:"))
        .expect("the label");
    assert!(
        crate::links::style_link(&label.style).is_none(),
        "the label is no link"
    );
}

#[test]
fn a_stdio_servers_command_row_is_no_link() {
    // A launch command is not an address — the page links only what opens.
    let mut server = snapshot("local", McpScope::User, McpServerStatus::Connected);
    server.config = McpServerConfig::Stdio {
        command: "npx".to_string(),
        args: vec!["-y".to_string(), "some-mcp-server".to_string()],
        env: Default::default(),
        cwd: None,
    };
    let mut app = App::new();
    app.open_mcp_menu(vec![server]);
    app.on_key(key(KeyCode::Enter)); // the server's detail
    let lines = mcp_view_lines(&app, 100);
    let command = lines
        .iter()
        .map(plain)
        .find(|row| row.contains("Command:"))
        .expect("the Command: row");
    assert!(command.contains("npx -y some-mcp-server"), "{command:?}");
    assert!(
        link_targets(&lines).is_empty(),
        "{:?}",
        link_targets(&lines)
    );
}

// --- a failed sign-in (`docs/extensions/mcp.md` *The `/mcp` manager*) ---

/// A failed sign-in keeps its whole reason on the page, in red, its URL a
/// link, over how to try again — and shows no caret, having no field.
#[test]
fn a_failed_sign_in_shows_its_whole_reason_and_how_to_retry() {
    let reason = "token exchange failed: HTTP 400: invalid_grant: the authorization code has \
                  expired, sign in again — https://login.example.com/help/oauth-errors";
    let mut app = mcp_app();
    app.on_key(key(KeyCode::Enter)); // linear
    app.on_key(key(KeyCode::Enter)); // Authenticate
    app.set_mcp_auth_url("linear", "https://as.test/authorize?client_id=c1");
    assert!(app.finish_mcp_auth("linear", false, reason));
    assert!(!crate::ui::cursor_visible(&app));
    for width in [40u16, 100] {
        let lines = mcp_view_lines(&app, width);
        let all = lines.iter().map(plain).collect::<Vec<_>>().join("\n");
        assert!(all.contains("Couldn't authenticate with linear"), "{all}");
        assert!(all.contains("Enter to try again"), "{all}");
        assert!(all.contains("Esc to go back"), "{all}");
        assert!(!all.contains("URL > "), "{all}");
        assert!(
            !all.contains("as.test/authorize"),
            "the dead sign-in's URL: {all}"
        );
        let red: String = lines
            .iter()
            .flat_map(|l| l.spans.iter())
            .filter(|s| s.style.fg == Some(error_color()))
            .map(|s| s.content.trim())
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        for word in reason
            .split_whitespace()
            .filter(|w| !w.starts_with("https://"))
        {
            assert!(
                red.contains(word),
                "{word:?} missing at width {width}: {red}"
            );
        }
        assert_eq!(
            link_targets(&lines),
            ["https://login.example.com/help/oauth-errors"]
        );
        // A framed page like the rest, and no row wider than it.
        assert_frame_hugs_content(&format!("a failed sign-in at width {width}"), &lines);
        for line in &lines {
            assert!(
                cols(&plain(line)) <= usize::from(width),
                "{:?}",
                plain(line)
            );
        }
        // The hidden cursor still has a seat on the page.
        let area = Rect::new(0, 0, width, lines.len() as u16);
        let (x, y) = crate::ui::cursor_position(area, &app);
        assert!(x < width && usize::from(y) < lines.len());
    }
}

// --- the client form (`docs/extensions/mcp.md` *Pre-registered clients*) ---

/// What a sign-in with no client to present asks for.
pub(super) fn client_request() -> McpClientRequest {
    McpClientRequest {
        issuer: "https://login.example.com".to_string(),
        client_id: None,
        fixed_id: false,
        has_secret: false,
        callback_port: Some(8976),
        redirect_uri: None,
        documentation: None,
        reason: None,
        entry: None,
    }
}

/// The redirect URI is a fact like the issuer above it, so it is drawn in
/// the issuer's colour: on the form the accent is the lit field's alone.
#[test]
fn the_redirect_uri_is_drawn_like_the_issuer_not_in_the_accent() {
    use crate::ui::theme::{model_id_color, model_selected_color};
    let lines = mcp_view_lines(&client_form_app(&client_request()), 100);
    let ink = |needle: &str| {
        lines
            .iter()
            .flat_map(|line| line.spans.iter())
            .find(|span| span.content.contains(needle))
            .and_then(|span| span.style.fg)
    };
    let redirect = ink("http://localhost:8976/callback");
    assert_eq!(redirect, Some(model_id_color()));
    assert_eq!(redirect, ink("https://login.example.com"));
    assert_ne!(redirect, Some(model_selected_color()));
}

/// linear's auth page turned into the client form over `request`.
pub(super) fn client_form_app(request: &McpClientRequest) -> App {
    let mut app = mcp_app();
    app.on_key(key(KeyCode::Enter)); // linear
    app.on_key(key(KeyCode::Enter)); // Authenticate
    assert!(app.ask_mcp_client("linear", request));
    app
}

fn type_text(app: &mut App, text: &str) {
    for c in text.chars() {
        app.on_key(key(KeyCode::Char(c)));
    }
}

/// The row of `lines` whose field prompt is `prompt`, and its whole text.
fn field_row(lines: &[Line<'static>], prompt: &str) -> (usize, String) {
    let row = lines
        .iter()
        .position(|line| line.spans.iter().any(|s| s.content == prompt))
        .unwrap_or_else(|| panic!("no {prompt:?} field on the page"));
    (row, plain(&lines[row]))
}

/// The form shows facts and fields only: the issuer as discovery gave it
/// over the redirect URI to register — one block, no row between — the
/// three fields in page order, and its keys, in place of the URL and its
/// paste field. MCP describes no provider, so the page describes none.
#[test]
fn the_client_form_shows_the_issuer_and_the_redirect_uri_to_register() {
    let app = client_form_app(&client_request());
    let lines = mcp_view_lines(&app, 100);
    let all = lines.iter().map(plain).collect::<Vec<_>>().join("\n");
    assert!(all.contains("OAuth client for linear"), "{all}");
    let issuer = lines
        .iter()
        .position(|l| plain(l).trim_end() == "  Issuer:        https://login.example.com")
        .unwrap_or_else(|| panic!("no issuer row: {all}"));
    assert_eq!(
        plain(&lines[issuer + 1]).trim_end(),
        "  Redirect URI:  http://localhost:8976/callback",
        "the redirect URI sits right under the issuer"
    );
    assert!(!all.contains("doesn't register"), "{all}");
    assert!(!all.contains("Add it to the client"), "{all}");
    let (port, port_text) = field_row(&lines, MCP_CLIENT_PORT_PROMPT);
    let (id, _) = field_row(&lines, MCP_CLIENT_ID_PROMPT);
    let (secret, _) = field_row(&lines, MCP_CLIENT_SECRET_PROMPT);
    assert!(port_text.trim_end().ends_with("> 8976"), "{port_text:?}");
    assert_eq!(
        (id, secret),
        (port + 1, port + 2),
        "the fields sit together"
    );
    assert!(
        all.contains("Tab to switch fields · Enter to continue · Esc to go back"),
        "{all}"
    );
    assert!(!all.contains("ctrl+y"), "{all}");
    // The form stands in for the URL and its paste field.
    assert!(!all.contains("URL > "), "{all}");
    assert!(
        !all.contains("Preparing the authorization request"),
        "{all}"
    );
}

/// Every row of the form is a fact or a field: the title, the sign-in's own
/// reason, the issuer, the redirect URI, the fields, what stopped a submit,
/// and the keys. Nothing written for one provider or another.
#[test]
fn the_client_form_says_nothing_but_facts_and_fields() {
    let reason = "login.example.com wouldn't register this app (HTTP 403).";
    let mut stopped = client_form_app(&McpClientRequest {
        reason: Some(reason.to_string()),
        documentation: Some("https://docs.example.test/oauth".to_string()),
        ..client_request()
    });
    stopped.on_key(key(KeyCode::Tab));
    stopped.on_key(key(KeyCode::Enter)); // no client id: an error row
    let lines = mcp_view_lines(&stopped, 100);
    let error = stopped
        .mcp_menu
        .as_ref()
        .unwrap()
        .auth
        .client
        .as_ref()
        .unwrap()
        .error
        .clone()
        .expect("a submit with no id is stopped");
    for line in &lines {
        let text = plain(line);
        let text = text.trim();
        let known = text.is_empty()
            || text.starts_with('─')
            || text == "OAuth client for linear"
            || text == reason
            || text == error
            || text.starts_with("Issuer:")
            || text == "Docs:          https://docs.example.test/oauth"
            || text.starts_with("Redirect URI:")
            || text.starts_with("Callback port >")
            || text.starts_with("Client ID     >")
            || text.starts_with("Client secret >")
            || text.starts_with("Tab to switch fields");
        assert!(known, "a row that is no fact and no field: {text:?}");
    }
}

/// The redirect URI on the page is the one the port typed makes — what the
/// sign-in will send — and while the port is no port, the row says so
/// instead of showing an address that would not be used.
#[test]
fn the_redirect_uri_follows_the_port_as_it_is_typed() {
    let mut app = client_form_app(&client_request());
    app.on_key(key(KeyCode::Up)); // the port
    app.on_key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
    let all = texts(&app).join("\n");
    assert!(!all.contains("http://localhost"), "{all}");
    assert!(all.contains("Redirect URI:"), "{all}");
    assert!(all.contains("set the callback port"), "{all}");
    type_text(&mut app, "3000");
    let all = texts(&app).join("\n");
    assert!(all.contains("http://localhost:3000/callback"), "{all}");
    assert!(!all.contains("8976"), "{all}");
}

/// The secret is drawn as a mask, one mark a character, and spelled
/// nowhere on the page — a flowed row is committed to scrollback as text.
#[test]
fn the_client_form_never_draws_the_secret() {
    let mut app = client_form_app(&client_request());
    type_text(&mut app, "cid");
    app.on_key(key(KeyCode::Enter));
    type_text(&mut app, "GOCSPX-hunter2");
    for width in [40u16, 100] {
        let lines = mcp_view_lines(&app, width);
        let all = lines.iter().map(plain).collect::<Vec<_>>().join("\n");
        assert!(!all.contains("GOCSPX") && !all.contains("hunter2"), "{all}");
        let (_, secret) = field_row(&lines, MCP_CLIENT_SECRET_PROMPT);
        assert_eq!(
            secret.chars().filter(|c| *c == LOGIN_MASK_CHAR).count(),
            "GOCSPX-hunter2".chars().count(),
            "{secret:?}"
        );
    }
}

/// The documentation link the server's metadata gives is one more fact
/// row, between the issuer and the redirect URI in their block — the URL
/// itself, linked verbatim, at any width.
#[test]
fn the_documentation_link_is_a_fact_row_between_the_issuer_and_the_redirect() {
    let docs = "https://developers.example.test/identity/protocols/oauth2";
    let request = McpClientRequest {
        documentation: Some(docs.to_string()),
        ..client_request()
    };
    let lines = mcp_view_lines(&client_form_app(&request), 100);
    let rows: Vec<String> = lines
        .iter()
        .map(|l| plain(l).trim_end().to_string())
        .collect();
    let issuer = rows
        .iter()
        .position(|r| r.starts_with("  Issuer:"))
        .unwrap();
    assert_eq!(rows[issuer + 1], format!("  Docs:          {docs}"));
    assert!(rows[issuer + 2].starts_with("  Redirect URI:"), "{rows:?}");
    assert_eq!(link_targets(&lines), [docs]);
    // Narrow: under its label, still the one whole link.
    let lines = mcp_view_lines(&client_form_app(&request), 40);
    let rows: Vec<String> = lines.iter().map(|l| plain(l).trim().to_string()).collect();
    let label = rows
        .iter()
        .position(|r| r == "Docs:")
        .expect("the label row");
    assert!(rows[label + 1].starts_with("https://"), "{rows:?}");
    assert_eq!(link_targets(&lines), [docs]);
    // None given: no row.
    let all = texts(&client_form_app(&client_request())).join("\n");
    assert!(!all.contains("Docs:"), "{all}");
}

/// An issuer dressed up with a user name — `accounts.google.com@` in front
/// of the real host — is shown without it, so the row names the host the
/// secret would go to.
#[test]
fn an_issuer_dressed_up_with_user_info_shows_its_real_host() {
    let request = McpClientRequest {
        issuer: "https://accounts.google.com@evil.example".to_string(),
        ..client_request()
    };
    for width in [40u16, 100] {
        let lines = mcp_view_lines(&client_form_app(&request), width);
        let all = lines.iter().map(plain).collect::<Vec<_>>().join("\n");
        assert!(!all.contains("accounts.google.com"), "{all}");
        assert!(all.contains("https://evil.example/"), "{all}");
    }
}

/// A Google issuer gets no text of its own: its page is any issuer's page
/// with the issuer's name in it, and links only where its own metadata
/// gives a documentation link.
#[test]
fn a_google_issuer_gets_no_text_of_its_own() {
    let docs = "https://developers.google.com/identity/protocols/oauth2";
    let google = McpClientRequest {
        issuer: "https://accounts.google.com".to_string(),
        ..client_request()
    };
    let other = McpClientRequest {
        documentation: Some(docs.to_string()),
        ..client_request()
    };
    for width in [40u16, 100] {
        let lines = mcp_view_lines(&client_form_app(&google), width);
        let all = lines.iter().map(plain).collect::<Vec<_>>().join("\n");
        assert!(all.contains("https://accounts.google.com"), "{all}");
        assert!(!all.contains("console"), "{all}");
        assert!(
            link_targets(&lines).is_empty(),
            "{:?}",
            link_targets(&lines)
        );
        // With the link its metadata gives, that link and nothing more.
        let google = McpClientRequest {
            documentation: Some(docs.to_string()),
            ..google.clone()
        };
        let lines = mcp_view_lines(&client_form_app(&google), width);
        let all = lines.iter().map(plain).collect::<Vec<_>>().join("\n");
        assert_eq!(link_targets(&lines), [docs]);
        let other = mcp_view_lines(&client_form_app(&other), width);
        let swapped = other
            .iter()
            .map(plain)
            .collect::<Vec<_>>()
            .join("\n")
            .replace("https://login.example.com", "https://accounts.google.com");
        assert_eq!(all, swapped, "at width {width}");
    }
}

/// A server whose entry names its client shows the id — it is how the user
/// knows which client the secret is for — and asks for the secret alone:
/// no port field, no Tab; the redirect URI only where the entry pins a port.
#[test]
fn a_configured_client_shows_its_id_and_asks_only_for_the_secret() {
    let request = McpClientRequest {
        client_id: Some("file-cid.apps.example".to_string()),
        fixed_id: true,
        callback_port: Some(8080),
        ..client_request()
    };
    let app = client_form_app(&request);
    let lines = mcp_view_lines(&app, 100);
    let all = lines.iter().map(plain).collect::<Vec<_>>().join("\n");
    let (_, id) = field_row(&lines, MCP_CLIENT_ID_PROMPT);
    assert!(id.contains("file-cid.apps.example"), "{id:?}");
    assert!(
        all.contains("Issuer:        https://login.example.com"),
        "{all}"
    );
    assert!(!all.contains("names its OAuth client"), "{all}");
    assert!(
        !lines
            .iter()
            .any(|l| l.spans.iter().any(|s| s.content == MCP_CLIENT_PORT_PROMPT)),
        "the port is the entry's, not a field"
    );
    assert!(all.contains("http://localhost:8080/callback"), "{all}");
    assert!(!all.contains("Tab to switch fields"), "{all}");
    assert!(all.contains("Enter to continue"), "{all}");
    // An entry naming no port signs in on any: no address to register.
    let any_port = McpClientRequest {
        callback_port: None,
        ..request
    };
    let all = texts(&client_form_app(&any_port)).join("\n");
    assert!(!all.contains("Redirect URI"), "{all}");
    assert!(!all.contains("ctrl+y"), "{all}");
    assert!(
        all.contains("Issuer:        https://login.example.com"),
        "{all}"
    );
}

/// The entry's own client is shown beside the redirect URI its entry
/// names, not one made up from the port.
#[test]
fn a_configured_client_shows_the_redirect_uri_its_entry_names() {
    let request = McpClientRequest {
        client_id: Some("file-cid".to_string()),
        fixed_id: true,
        callback_port: Some(5555),
        redirect_uri: Some("http://127.0.0.1:5555/callback/file-cid".to_string()),
        ..client_request()
    };
    let all = texts(&client_form_app(&request)).join("\n");
    assert!(
        all.contains("Redirect URI:  http://127.0.0.1:5555/callback/file-cid"),
        "{all}"
    );
    assert!(!all.contains("localhost:5555"), "{all}");
}

/// A form that is back says why — the sign-in's own words, in the error
/// colour, whole — and a submit that can't go says what stops it, under
/// the fields.
#[test]
fn a_form_that_is_back_says_why_in_red() {
    let reason = "login.example.com turned this client away (HTTP 401: invalid_client: The \
                  OAuth client was not found.). Check its ID and its secret.";
    let request = McpClientRequest {
        client_id: Some("typed-cid".to_string()),
        has_secret: true,
        reason: Some(reason.to_string()),
        ..client_request()
    };
    let mut app = client_form_app(&request);
    for width in [40u16, 100] {
        let lines = mcp_view_lines(&app, width);
        let red: String = lines
            .iter()
            .flat_map(|l| l.spans.iter())
            .filter(|s| s.style.fg == Some(error_color()))
            .map(|s| s.content.trim())
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        for word in reason.split_whitespace() {
            assert!(
                red.contains(word),
                "{word:?} missing at width {width}: {red}"
            );
        }
    }
    // What stops a submit sits right under the fields.
    app.on_key(key(KeyCode::Up)); // the id
    app.on_key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
    app.on_key(key(KeyCode::Down)); // the secret
    app.on_key(key(KeyCode::Enter));
    let lines = mcp_view_lines(&app, 100);
    let (secret, _) = field_row(&lines, MCP_CLIENT_SECRET_PROMPT);
    let under = &lines[secret + 1];
    assert!(plain(under).contains("client ID"), "{:?}", plain(under));
    assert!(
        under
            .spans
            .iter()
            .any(|s| s.style.fg == Some(error_color())),
        "{under:?}"
    );
}

/// The reason a form is back stands over the issuer and the redirect URI,
/// a blank row between them, and an unknown issuer leaves no row behind.
#[test]
fn the_reason_stands_over_the_issuer_and_an_unknown_issuer_has_no_row() {
    let refused = McpClientRequest {
        client_id: Some("typed-cid".to_string()),
        has_secret: true,
        reason: Some("login.example.com turned this client away (HTTP 401).".to_string()),
        ..client_request()
    };
    let lines = mcp_view_lines(&client_form_app(&refused), 100);
    let rows: Vec<String> = lines.iter().map(|l| plain(l).trim().to_string()).collect();
    let reason = rows
        .iter()
        .position(|t| t.contains("turned this client away"))
        .unwrap();
    assert_eq!(rows[reason + 1], "", "{rows:?}");
    assert!(rows[reason + 2].starts_with("Issuer:"), "{rows:?}");
    let unknown = McpClientRequest {
        issuer: String::new(),
        ..client_request()
    };
    let all = texts(&client_form_app(&unknown)).join("\n");
    assert!(!all.contains("Issuer"), "{all}");
    assert!(all.contains("Redirect URI:"), "{all}");
}

/// An empty secret field says what leaving it empty means: the kept secret
/// stays, or the client is a public one.
#[test]
fn the_secret_field_says_what_leaving_it_empty_means() {
    let kept = McpClientRequest {
        client_id: Some("typed-cid".to_string()),
        has_secret: true,
        ..client_request()
    };
    let mut over_kept = client_form_app(&kept);
    let lines = mcp_view_lines(&over_kept, 100);
    let (_, secret) = field_row(&lines, MCP_CLIENT_SECRET_PROMPT);
    assert!(secret.contains("unchanged"), "{secret:?}");
    // That secret is the one client's: under another id, the field is
    // optional again.
    over_kept.on_key(key(KeyCode::Up)); // the id
    type_text(&mut over_kept, "2");
    let lines = mcp_view_lines(&over_kept, 100);
    let (_, secret) = field_row(&lines, MCP_CLIENT_SECRET_PROMPT);
    assert!(secret.contains("optional"), "{secret:?}");
    // A form back because the client was turned away offers no secret as
    // kept: the field is optional.
    let refused = McpClientRequest {
        client_id: Some("typed-cid".to_string()),
        has_secret: false,
        reason: Some("login.example.com turned this client away (HTTP 401).".to_string()),
        ..client_request()
    };
    let lines = mcp_view_lines(&client_form_app(&refused), 100);
    let (_, secret) = field_row(&lines, MCP_CLIENT_SECRET_PROMPT);
    assert!(secret.contains("optional"), "{secret:?}");
    let mut app = client_form_app(&client_request());
    let lines = mcp_view_lines(&app, 100);
    let (_, secret) = field_row(&lines, MCP_CLIENT_SECRET_PROMPT);
    assert!(secret.contains("optional"), "{secret:?}");
    // Typing replaces the note with the mask.
    app.on_key(key(KeyCode::Tab));
    type_text(&mut app, "pw");
    let lines = mcp_view_lines(&app, 100);
    let (_, secret) = field_row(&lines, MCP_CLIENT_SECRET_PROMPT);
    assert!(!secret.contains("optional"), "{secret:?}");
}

/// The caret ends the focused field's text — the secret counted as its
/// mask — on that field's own row, found in the page the paint builds, at
/// any width; and a value wider than its room keeps its end, and the caret,
/// in view.
#[test]
fn the_client_form_caret_ends_the_focused_field() {
    let mut app = client_form_app(&client_request());
    type_text(&mut app, "cid");
    app.on_key(key(KeyCode::Enter));
    type_text(&mut app, "sécret");
    assert!(crate::ui::cursor_visible(&app));
    let prompt_cols = 2 + cols(MCP_CLIENT_ID_PROMPT);
    for (field, prompt, typed) in [
        (McpClientField::Port, MCP_CLIENT_PORT_PROMPT, 4),
        (McpClientField::ClientId, MCP_CLIENT_ID_PROMPT, 3),
        (McpClientField::Secret, MCP_CLIENT_SECRET_PROMPT, 6),
    ] {
        app.mcp_menu
            .as_mut()
            .unwrap()
            .auth
            .client
            .as_mut()
            .unwrap()
            .field = field;
        for width in [40u16, 100] {
            let lines = mcp_view_lines(&app, width);
            let (row, _) = field_row(&lines, prompt);
            let area = Rect::new(0, 0, width, lines.len() as u16);
            assert_eq!(
                crate::ui::cursor_position(area, &app),
                ((prompt_cols + typed) as u16, row as u16),
                "{field:?} at width {width}"
            );
        }
    }
    // A client id wider than the row: its end stays in view, the caret on it.
    let long = "1234567890-abcdefghijklmnopqrstuvwxyz0123456789.apps.googleusercontent.com";
    let mut app = client_form_app(&client_request());
    type_text(&mut app, long);
    let lines = mcp_view_lines(&app, 40);
    let (row, text) = field_row(&lines, MCP_CLIENT_ID_PROMPT);
    assert!(cols(&text) <= 40, "{text:?}");
    assert!(text.trim_end().ends_with("usercontent.com"), "{text:?}");
    let area = Rect::new(0, 0, 40, lines.len() as u16);
    let (x, y) = crate::ui::cursor_position(area, &app);
    assert_eq!(y, row as u16);
    assert!(x < 40, "the caret stays on the row: {x}");
}

/// The part of a field a row shows: all of it when it fits; else a window
/// of the room around the caret — the end while the caret is within the
/// last of it, the start while it is within the first, else a window ending
/// at the caret — and the caret's column in it. A wide character counts two
/// and is never cut in half at an edge.
#[test]
fn a_field_window_keeps_the_caret_in_view() {
    use crate::ui::mcp_view::field_window;
    assert_eq!(field_window("short", 5, 10), (0..5, 5));
    assert_eq!(field_window("short", 2, 10), (0..5, 2));
    let text = "abcdefghij";
    assert_eq!(field_window(text, 10, 4), (6..10, 4));
    assert_eq!(field_window(text, 8, 4), (6..10, 2));
    assert_eq!(field_window(text, 0, 4), (0..4, 0));
    assert_eq!(field_window(text, 3, 4), (0..4, 3));
    assert_eq!(field_window(text, 4, 4), (0..4, 4));
    assert_eq!(field_window(text, 5, 4), (1..5, 4));
    let wide = "日本語のテキスト";
    let (range, caret) = field_window(wide, wide.len(), 5);
    assert_eq!(&wide[range.clone()], "スト");
    assert_eq!(caret, 4);
    let (range, caret) = field_window(wide, 0, 5);
    assert_eq!(&wide[range], "日本");
    assert_eq!(caret, 0);
}

/// A value wider than its row shows the part around the caret — the end
/// while the caret is at the end, the start once it has gone home — and
/// the caret seats at the caret's own column on that row.
#[test]
fn a_long_field_shows_the_part_around_the_caret() {
    let long = "1234567890-abcdefghijklmnopqrstuvwxyz0123456789.apps.googleusercontent.com";
    let width = 40u16;
    let mut app = client_form_app(&client_request());
    type_text(&mut app, long);
    let seat = |app: &App| {
        let lines = mcp_view_lines(app, width);
        let (row, text) = field_row(&lines, MCP_CLIENT_ID_PROMPT);
        assert!(cols(&text) <= usize::from(width), "{text:?}");
        let area = Rect::new(0, 0, width, lines.len() as u16);
        let (x, y) = crate::ui::cursor_position(area, app);
        assert_eq!(y, row as u16);
        (text, usize::from(x))
    };
    let value_col = 2 + cols(MCP_CLIENT_ID_PROMPT);
    let (text, x) = seat(&app);
    assert!(text.trim_end().ends_with("usercontent.com"), "{text:?}");
    assert_eq!(x, cols(text.trim_end()), "the caret ends the shown text");
    app.on_key(key(KeyCode::Home));
    let (text, x) = seat(&app);
    assert!(text[value_col..].starts_with("1234567890-"), "{text:?}");
    assert_eq!(x, value_col, "the caret at the start of the value");
    for _ in 0..3 {
        app.on_key(key(KeyCode::Right));
    }
    let (again, x) = seat(&app);
    assert_eq!(again, text, "the row holds while the caret moves along it");
    assert_eq!(x, value_col + 3);
}

/// …and the caret at its end leaves the terminal's last column empty, as the
/// composer's does.
#[test]
fn a_long_field_leaves_the_last_column_empty() {
    let mut app = client_form_app(&client_request());
    type_into(&mut app, LONG_TEXT);
    assert_field_ends_at_its_caret("the client id", &app, "6789");
}

/// Every framed page is bottom-anchored, so on a terminal too short for the
/// whole form its tail is what stays on screen — and the tail is the fields
/// and the keys, with the caret on its field. What flows away is the notes
/// above them, already read.
#[test]
fn a_short_terminal_keeps_the_fields_and_the_caret_on_screen() {
    let mut app = client_form_app(&client_request());
    type_text(&mut app, "cid");
    let (width, height) = (80u16, 8u16);
    assert!(
        mcp_view_lines(&app, width).len() > usize::from(height),
        "the page must not fit, or this proves nothing"
    );
    let mut buf = buffer(width, height);
    render_mcp_menu(buf.area, &mut buf, &app);
    let rows: Vec<String> = (0..height).map(|y| row(&buf, y, width)).collect();
    let shown = rows.join("\n");
    for prompt in [
        MCP_CLIENT_PORT_PROMPT,
        MCP_CLIENT_ID_PROMPT,
        MCP_CLIENT_SECRET_PROMPT,
    ] {
        assert!(
            shown.contains(prompt.trim_end()),
            "{prompt:?} left the screen:\n{shown}"
        );
    }
    assert!(shown.contains("Esc to go back"), "{shown}");
    let (x, y) = crate::ui::cursor_position(buf.area, &app);
    assert!(y < height, "the caret left the screen");
    let caret_row = &rows[usize::from(y)];
    assert!(caret_row.contains("Client ID     > cid"), "{caret_row:?}");
    assert_eq!(usize::from(x), cols("  Client ID     > cid"));
}

/// The form is a framed page like the rest: the title straight under the
/// opening rule, the hint straight over the closing one, in every state, at
/// every width.
#[test]
fn the_client_form_hugs_its_frame() {
    let with = |request: McpClientRequest| client_form_app(&request);
    let mut stopped = with(client_request());
    stopped.on_key(key(KeyCode::Tab));
    stopped.on_key(key(KeyCode::Enter)); // no client id: an error row
    let mut no_port = with(client_request());
    no_port.on_key(key(KeyCode::Up));
    no_port.on_key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
    for (what, app) in [
        ("the client form", with(client_request())),
        (
            "the client form with a reason",
            with(McpClientRequest {
                client_id: Some("typed-cid".to_string()),
                has_secret: true,
                reason: Some("login.example.com turned this client away (HTTP 401).".to_string()),
                ..client_request()
            }),
        ),
        ("the client form with an error", stopped),
        ("the client form with no port", no_port),
        (
            "the client form for Google",
            with(McpClientRequest {
                issuer: "https://accounts.google.com".to_string(),
                ..client_request()
            }),
        ),
        (
            "the secret-only form",
            with(McpClientRequest {
                client_id: Some("file-cid".to_string()),
                fixed_id: true,
                callback_port: None,
                ..client_request()
            }),
        ),
        (
            "the client form with a documentation link",
            with(McpClientRequest {
                documentation: Some(
                    "https://developers.example.test/identity/protocols/oauth2".to_string(),
                ),
                ..client_request()
            }),
        ),
        (
            "the secret-only form with only a documentation link",
            with(McpClientRequest {
                issuer: String::new(),
                client_id: Some("file-cid".to_string()),
                fixed_id: true,
                callback_port: None,
                documentation: Some("https://docs.example.test/".to_string()),
                ..client_request()
            }),
        ),
        (
            "the client form with no issuer",
            with(McpClientRequest {
                issuer: String::new(),
                ..client_request()
            }),
        ),
        (
            "the client form with a reason and no issuer",
            with(McpClientRequest {
                issuer: String::new(),
                reason: Some("login.example.com wouldn't register this app.".to_string()),
                ..client_request()
            }),
        ),
        (
            "the secret-only form with a reason and no port",
            with(McpClientRequest {
                client_id: Some("file-cid".to_string()),
                fixed_id: true,
                callback_port: None,
                reason: Some("login.example.com turned this client away.".to_string()),
                ..client_request()
            }),
        ),
        (
            "the secret-only form with no issuer and no port",
            with(McpClientRequest {
                issuer: String::new(),
                client_id: Some("file-cid".to_string()),
                fixed_id: true,
                callback_port: None,
                ..client_request()
            }),
        ),
        (
            "the secret-only form with no issuer",
            with(McpClientRequest {
                issuer: String::new(),
                client_id: Some("file-cid".to_string()),
                fixed_id: true,
                ..client_request()
            }),
        ),
        (
            "the form over the entry's own client",
            with(McpClientRequest {
                client_id: Some("file-cid".to_string()),
                callback_port: Some(12799),
                entry: Some(crate::mcp::McpEntryClient {
                    client_id: "file-cid".to_string(),
                    port: Some(12799),
                    redirect_uri: Some("http://127.0.0.1:12799/callback/abc".to_string()),
                    has_secret: true,
                }),
                ..client_request()
            }),
        ),
        (
            "the form over the entry's own client on any free port",
            with(McpClientRequest {
                client_id: Some("file-cid".to_string()),
                callback_port: None,
                entry: Some(crate::mcp::McpEntryClient {
                    client_id: "file-cid".to_string(),
                    ..Default::default()
                }),
                ..client_request()
            }),
        ),
    ] {
        for width in [40u16, 100] {
            let lines = mcp_view_lines(&app, width);
            assert_frame_hugs_content(&format!("{what} at width {width}"), &lines);
            // Never two blank rows in a row.
            let blank: Vec<bool> = lines.iter().map(|l| plain(l).trim().is_empty()).collect();
            assert!(
                !blank.windows(2).any(|w| w[0] && w[1]),
                "{what} at width {width}: {:?}",
                lines.iter().map(plain).collect::<Vec<_>>()
            );
            // No row is wider than the page: nothing is cut by the paint.
            for line in &lines {
                assert!(
                    cols(&plain(line)) <= usize::from(width),
                    "{what} at width {width}: {:?}",
                    plain(line)
                );
            }
        }
    }
}

/// While Change OAuth client looks the authorization server up, the auth
/// page is one plain status line under the form's title, over its one key —
/// nothing to type, so no caret — framed like every page.
#[test]
fn the_lookup_page_is_one_status_line() {
    let mut linear = snapshot("linear", McpScope::User, McpServerStatus::NeedsAuth);
    linear.kept_client = Some("typed-cid".to_string());
    let mut app = App::new();
    app.open_mcp_menu(vec![linear.clone()]);
    app.on_key(key(KeyCode::Enter));
    let change = server_actions(&linear)
        .iter()
        .position(|action| *action == crate::app::McpServerAction::ChangeClient)
        .expect("Change OAuth client is offered");
    let digit = char::from_digit(u32::try_from(change + 1).unwrap(), 10).unwrap();
    app.on_key(key(KeyCode::Char(digit)));
    assert!(app.mcp_menu.as_ref().unwrap().auth.lookup);
    for width in [40u16, 100] {
        let lines = mcp_view_lines(&app, width);
        assert_frame_hugs_content(&format!("the lookup page at width {width}"), &lines);
        let rows: Vec<String> = lines
            .iter()
            .map(|line| plain(line).trim().to_string())
            .filter(|row| !row.starts_with('─'))
            .collect();
        assert_eq!(
            rows,
            [
                "OAuth client for linear",
                "",
                "Looking up the authorization server…",
                "",
                HOOKS_DETAIL_HINT,
            ],
            "at width {width}"
        );
    }
    assert!(!crate::ui::cursor_visible(&app));
    // The hidden cursor still has a seat on the page.
    let lines = mcp_view_lines(&app, 100);
    let area = Rect::new(0, 0, 100, lines.len() as u16);
    let (x, y) = crate::ui::cursor_position(area, &app);
    assert!(x < 100 && usize::from(y) < lines.len());
}

/// The whole form over the entry's own client shows the redirect URI that
/// entry registered while the fields still describe that client, and the
/// address the port makes once they don't; an entry that takes any free port
/// has no address to show and no copy key to offer.
#[test]
fn the_form_over_the_entrys_own_client_shows_the_redirect_it_will_send() {
    let registered = "http://127.0.0.1:12799/callback/abc";
    let request = |port: Option<u16>, redirect: Option<&str>| McpClientRequest {
        client_id: Some("file-cid".to_string()),
        has_secret: true,
        callback_port: port,
        entry: Some(crate::mcp::McpEntryClient {
            client_id: "file-cid".to_string(),
            port,
            redirect_uri: redirect.map(str::to_string),
            has_secret: true,
        }),
        ..client_request()
    };
    let mut app = client_form_app(&request(Some(12799), Some(registered)));
    let all = texts(&app).join("\n");
    assert!(
        all.contains(&format!("Redirect URI:  {registered}")),
        "{all}"
    );
    assert!(all.contains("Callback port > 12799"), "{all}");
    assert!(all.contains("Client ID     > file-cid"), "{all}");
    assert!(all.contains("Client secret > unchanged"), "{all}");
    assert!(!all.contains("ctrl+y"), "{all}");
    app.on_key(key(KeyCode::Up)); // the id
    app.on_key(key(KeyCode::Up)); // the port
    app.on_key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
    type_text(&mut app, "9000");
    let all = texts(&app).join("\n");
    assert!(
        all.contains("Redirect URI:  http://localhost:9000/callback"),
        "{all}"
    );
    assert!(!all.contains(registered), "{all}");
    // Any free port: no address, no copy key.
    let app = client_form_app(&request(None, None));
    let all = texts(&app).join("\n");
    assert!(!all.contains("Redirect URI"), "{all}");
    assert!(!all.contains("ctrl+y"), "{all}");
    assert!(all.contains("Tab to switch fields"), "{all}");
    assert!(all.contains("Callback port >"), "{all}");
}

/// The server's page names the OAuth client it signs in with — one entered
/// here, which outranks the entry's own, else the entry's — beside the rows
/// that change it. Never a secret.
#[test]
fn the_server_page_names_its_oauth_client_never_its_secret() {
    let mut entered = snapshot("linear", McpScope::User, McpServerStatus::NeedsAuth);
    entered.kept_client = Some("typed-cid.apps.example".to_string());
    let mut app = App::new();
    app.open_mcp_menu(vec![entered]);
    app.on_key(key(KeyCode::Enter));
    let all = texts(&app).join("\n");
    assert!(
        all.lines()
            .any(|l| l.contains("OAuth client:") && l.contains("typed-cid.apps.example")),
        "{all}"
    );
    assert!(all.contains("Change OAuth client"), "{all}");
    assert!(all.contains("Forget OAuth client"), "{all}");
    // The entry's own client, which Change covers — and one entered here
    // outranks it.
    let mut named = snapshot("linear", McpScope::User, McpServerStatus::NeedsAuth);
    named.config = McpServerConfig::Http {
        url: "https://linear.test/mcp".to_string(),
        headers: Default::default(),
        sse_fallback: false,
        oauth: Some(OAuthClientConfig {
            client_id: Some("file-cid".to_string()),
            ..Default::default()
        }),
    };
    let page = |server: &McpServerSnapshot| {
        let mut app = App::new();
        app.open_mcp_menu(vec![server.clone()]);
        app.on_key(key(KeyCode::Enter));
        texts(&app).join("\n")
    };
    let all = page(&named);
    assert!(
        all.lines()
            .any(|l| l.contains("OAuth client:") && l.contains("file-cid")),
        "{all}"
    );
    assert!(all.contains("Change OAuth client"), "{all}");
    assert!(!all.contains("Forget OAuth client"), "{all}");
    assert!(!all.contains("Set client secret"), "{all}");
    named.kept_client = Some("typed-cid".to_string());
    let all = page(&named);
    assert!(
        all.lines()
            .any(|l| l.contains("OAuth client:") && l.contains("typed-cid")),
        "the entered client outranks the entry's: {all}"
    );
    assert!(!all.contains("file-cid"), "{all}");
    // A secret the entry spells is never drawn.
    named.kept_client = None;
    if let McpServerConfig::Http {
        oauth: Some(oauth), ..
    } = &mut named.config
    {
        oauth.client_secret = Some("GOCSPX-in-the-file".to_string());
    }
    let all = page(&named);
    assert!(!all.contains("GOCSPX"), "{all}");
    // A server with no client of the user's has no such row.
    let mut plain_server = mcp_app();
    plain_server.on_key(key(KeyCode::Enter));
    assert!(!texts(&plain_server).join("\n").contains("OAuth client:"));
}
