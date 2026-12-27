//! Manual check of what an MCP server actually speaks (`docs/extensions/mcp.md`) — the
//! real connect sequence (era probe → handshake → `tools/list`), then its
//! prompts, its resources and its skills (`docs/extensions/mcp-prompts.md`,
//! `mcp-resources.md`, `mcp-skills.md`), printing the revision the server
//! itself settled on. NOT run by `cargo test` (it needs a server on the network
//! or on disk).
//!
//! Usage — a URL, or a command line, exactly like `alter-zero mcp add`:
//! ```bash
//! cargo run --example mcp_probe -- https://docs.mcp.cloudflare.com/mcp
//! cargo run --example mcp_probe -- npx -y @modelcontextprotocol/server-everything
//! ```
//! This is the answer to "the `/mcp` page says a revision I don't expect":
//! whatever it prints is what the server replied to this client, now.
//!
//! A server that wants a sign-in gets the sign-in's own discovery run too —
//! the metadata documents only, read-only: nothing is registered and no
//! browser opens — so "why can't I authenticate?" is answered the same way:
//! the authorization server found, where it signs in and trades the code,
//! whether it registers clients itself, and the scopes that would be asked
//! for.

use std::time::{Duration, Instant};

use alter_zero::llm::mcp::{
    ConnectError, Connection, connect, discover, list_prompts, list_resources, list_skills,
};
use alter_zero::mcp::{McpServerConfig, McpSkillFiles};
use alter_zero::stream::CancelToken;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(first) = args.first() else {
        eprintln!("usage: mcp_probe <url|command [args…]>");
        std::process::exit(2);
    };
    let config = if first.starts_with("http://") || first.starts_with("https://") {
        McpServerConfig::Http {
            url: first.clone(),
            headers: Default::default(),
            // The spec's compat recipe: a refused streamable POST retries the
            // same URL as a legacy SSE server.
            sse_fallback: true,
            oauth: None,
        }
    } else {
        McpServerConfig::Stdio {
            command: first.clone(),
            args: args[1..].to_vec(),
            env: Default::default(),
            cwd: None,
        }
    };
    let started = std::time::Instant::now();
    match connect(
        &config,
        None,
        None,
        Duration::from_secs(30),
        &CancelToken::new(),
    ) {
        Ok(connection) => {
            let identity = &connection.identity;
            println!("server       : {} {}", identity.name, identity.version);
            println!("protocol     : {}", identity.protocol_version);
            println!("capabilities : {}", identity.capabilities.join(", "));
            println!("tasks        : {}", identity.tasks);
            println!("tools        : {}", connection.tools.len());
            for tool in &connection.tools {
                println!("  · {}", tool.name);
            }
            if identity.offers("prompts") {
                print_prompts(&connection);
            }
            if identity.offers("resources") {
                print_resources(&connection);
            }
            if identity.skills {
                print_skills(&connection);
            }
        }
        Err(ConnectError::NeedsAuth(challenge)) => {
            println!(
                "needs authentication: {}",
                challenge.as_deref().unwrap_or("(no challenge sent)")
            );
            sign_in_discovery(first, challenge.as_deref());
        }
        Err(ConnectError::Failed(detail)) => println!("failed: {detail}"),
    }
    println!("connected in : {:?}", started.elapsed());
}

/// The prompts the server offers, each with the arguments it takes.
fn print_prompts(connection: &Connection) {
    let until = Instant::now() + Duration::from_secs(30);
    match list_prompts(&connection.transport, until, &CancelToken::new()) {
        Ok(prompts) => {
            println!("prompts      : {}", prompts.len());
            for prompt in prompts {
                let arguments: Vec<String> = prompt
                    .arguments
                    .into_iter()
                    .map(|argument| argument.name)
                    .collect();
                println!("  · {}({})", prompt.name, arguments.join(", "));
            }
        }
        Err(error) => println!("prompts      : couldn't list them: {error:?}"),
    }
}

/// What the server has to read, and the templates of more.
fn print_resources(connection: &Connection) {
    let until = Instant::now() + Duration::from_secs(30);
    match list_resources(&connection.transport, until, &CancelToken::new()) {
        Ok((resources, templates)) => {
            println!("resources    : {}", resources.len());
            for resource in resources {
                println!("  · {} ({})", resource.uri, resource.label());
            }
            println!("templates    : {}", templates.len());
            for template in templates {
                println!("  · {} ({})", template.uri_template, template.label());
            }
        }
        Err(error) => println!("resources    : couldn't list them: {error:?}"),
    }
}

/// The skills the server offers, and why one of them can't be loaded.
fn print_skills(connection: &Connection) {
    let until = Instant::now() + Duration::from_secs(30);
    match list_skills(&connection.transport, until, &CancelToken::new()) {
        Ok(skills) => {
            println!("skills       : {}", skills.len());
            for skill in skills {
                let files = match &skill.files {
                    McpSkillFiles::Listed(files) => format!("{} files", files.len()),
                    McpSkillFiles::Dynamic => "files not listed".to_string(),
                };
                let problem = skill.problem.map(|why| format!(" — {why}"));
                println!(
                    "  · {} ({files}) {}{}",
                    skill.name,
                    skill.uri,
                    problem.unwrap_or_default()
                );
            }
        }
        Err(error) => println!("skills       : couldn't list them: {error:?}"),
    }
}

/// What a sign-in to `url` would find — the discovery `/mcp`'s Authenticate
/// runs, and nothing after it.
fn sign_in_discovery(url: &str, challenge: Option<&str>) {
    match discover(url, challenge) {
        Ok(meta) => {
            println!(
                "  issuer       : {}",
                meta.issuer.as_deref().unwrap_or("(none named)")
            );
            println!("  authorize    : {}", meta.authorization_endpoint);
            println!("  token        : {}", meta.token_endpoint);
            println!(
                "  registration : {}",
                meta.registration_endpoint.as_deref().unwrap_or(
                    "none — signing in needs an OAuth client of your own: /mcp asks for \
                         it, or the entry names it (oauth.clientId)"
                )
            );
            println!(
                "  scopes       : {}",
                meta.scopes.as_deref().unwrap_or("(none asked for)")
            );
            println!("  resource     : {}", meta.resource);
        }
        Err(detail) => println!("  sign-in discovery failed: {detail}"),
    }
}
