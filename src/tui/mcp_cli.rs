//! The `mcp` subcommand boundary (`docs/cli/mcp-cli.md`): the file I/O and
//! printing behind `alter-zero mcp add/add-json/remove/get/list`, run by
//! [`super::startup::resolve_cli`] in cooked mode — before the tokio runtime
//! and the terminal, like every other CLI resolution (`docs/cli/cli.md`).
//!
//! The grammar and its mapping onto [`McpServerConfig`] are the pure
//! `cli`/`mcp` modules'; this file only resolves the user config path, does
//! the read-modify-write around the pure writers, and maps each outcome to
//! its message and exit code. Unlike the TUI's best-effort writers
//! (`docs/extensions/mcp.md`), every failure here is loud: a CLI that could not
//! persist must say so and exit non-zero.

#[cfg(unix)]
use std::io::IsTerminal;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

use alter_zero::cli::{self, HelpPage, McpCli};
use alter_zero::mcp::{self, McpServerConfig, McpWriteError};

use super::config;
use super::startup::stdout_style;

/// Run one `mcp` subcommand and return the process exit code: `0` success,
/// `1` resolution failures (unknown name, unparseable file, nowhere to
/// persist, a failed write). Grammar errors never reach here — `parse`
/// reports them and `resolve_cli` exits 2.
pub(crate) fn run(cmd: &McpCli) -> i32 {
    match cmd {
        McpCli::Help => {
            // The subcommand's page, through the same renderer and colour
            // rule as the main `--help` (docs/cli/cli.md).
            println!("{}", cli::help(HelpPage::Mcp, stdout_style()));
            0
        }
        McpCli::Add {
            name,
            config,
            client_secret,
        } => {
            // The secret first, so a missing one never leaves the server
            // half-added.
            let secret = if *client_secret {
                match read_client_secret() {
                    Ok(secret) => Some(secret),
                    Err(message) => {
                        eprintln!("{message}");
                        return 1;
                    }
                }
            } else {
                None
            };
            with_user_file(
                |path, contents| match mcp::record_server(&contents, name, config) {
                    Ok(updated) => {
                        write_user_file(path, &updated)?;
                        println!(
                            "Added {} MCP server \"{name}\" ({})",
                            config.transport_label(),
                            config.target()
                        );
                        println!("File: {}", path.display());
                        // An entry naming its own client is the statement
                        // about its address: a client entered in `/mcp` for
                        // it would sign in in its place, unseen, and so would
                        // the login made as that one (`docs/extensions/mcp.md`). Its
                        // secret replaces whatever was kept; without one,
                        // only an entered client goes — a secret kept for the
                        // entry's own client stays.
                        let store = config::mcp_auth_path();
                        let url = resolved_url(config);
                        if let Some(secret) = &secret {
                            let change = alter_zero::llm::mcp::save_client_secret(
                                store.as_deref(),
                                &url,
                                Some(secret),
                            )
                            .map_err(|e| {
                                format!(
                                    "Added the server, but couldn't keep its client secret: {e}"
                                )
                            })?;
                            if let Some(store) = &store {
                                println!("Client secret: kept in {}", store.display());
                            }
                            say_forgotten(change);
                        } else if config
                            .oauth()
                            .is_some_and(|oauth| oauth.client_id.is_some())
                        {
                            let change = alter_zero::llm::mcp::forget_entered_client(
                                store.as_deref(),
                                &url,
                            )
                            .map_err(|e| {
                                format!(
                                    "Added the server, but couldn't forget the OAuth client \
                                     entered in /mcp for it: {e}"
                                )
                            })?;
                            say_forgotten(change);
                        }
                        Ok(())
                    }
                    Err(err) => Err(write_error(&err, name, path)),
                },
            )
        }
        McpCli::Remove { name } => {
            with_user_file(|path, contents| match mcp::remove_server(&contents, name) {
                Ok(updated) => {
                    write_user_file(path, &updated)?;
                    println!("Removed MCP server \"{name}\"");
                    println!("File: {}", path.display());
                    Ok(())
                }
                Err(err) => Err(write_error(&err, name, path)),
            })
        }
        McpCli::List => with_user_file(|path, contents| {
            let file = parse_document(path, &contents)?;
            for error in &file.errors {
                eprintln!("warning: invalid entry — {error}");
            }
            if file.servers.is_empty() {
                println!("No MCP servers in {}", path.display());
                println!("Add one with: {} mcp add <name> --url <url>", bin_name());
                return Ok(());
            }
            println!("MCP servers in {}:", path.display());
            for (name, config) in &file.servers {
                println!(
                    "  {name}: {} ({})",
                    config.target(),
                    config.transport_label()
                );
            }
            Ok(())
        }),
        McpCli::Get { name } => with_user_file(|path, contents| {
            let file = parse_document(path, &contents)?;
            let Some((_, config)) = file.servers.iter().find(|(n, _)| n == name) else {
                // A name that IS in the file but didn't parse gets its own
                // reason, not a lying "no such server".
                let prefix = format!("{name}: ");
                if let Some(error) = file.errors.iter().find(|e| e.starts_with(&prefix)) {
                    return Err(format!(
                        "MCP server \"{name}\" has an invalid entry — {error}"
                    ));
                }
                return Err(format!(
                    "No MCP server named \"{name}\" in {}",
                    path.display()
                ));
            };
            print_server(name, config, path);
            Ok(())
        }),
    }
}

/// What an `add` took out of the token store, said: a client entered in
/// `/mcp` for the server's address, and the login made as it.
fn say_forgotten(change: alter_zero::llm::mcp::ClientChange) {
    if !change.forgot_entered {
        return;
    }
    if change.signed_out {
        println!("Forgot the OAuth client entered in /mcp for this server, and its login");
    } else {
        println!("Forgot the OAuth client entered in /mcp for this server");
    }
}

/// Resolve the user file, read it (missing = empty), and run the
/// subcommand's body; an `Err(message)` prints to stderr and exits 1.
fn with_user_file(body: impl FnOnce(&Path, String) -> Result<(), String>) -> i32 {
    let Some(path) = config::mcp_user_file_path() else {
        eprintln!(
            "No MCP config path (set {} or ALTER_ZERO_CONFIG_DIR)",
            super::host::HOME_ENV
        );
        return 1;
    };
    let contents = match read_user_file(&path) {
        Ok(contents) => contents,
        Err(message) => {
            eprintln!("{message}");
            return 1;
        }
    };
    match body(&path, contents) {
        Ok(()) => 0,
        Err(message) => {
            eprintln!("{message}");
            1
        }
    }
}

/// Read the user file — a missing one is an empty config, any other failure
/// is a loud error.
fn read_user_file(path: &PathBuf) -> Result<String, String> {
    match std::fs::read_to_string(path) {
        Ok(contents) => Ok(contents),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(err) => Err(format!("Failed to read {}: {err}", path.display())),
    }
}

/// Write the updated document — atomically, keeping the file's permissions
/// (owner-only for a new one) and any symlink to it, creating the config
/// dir on first use (`docs/cli/mcp-cli.md`).
fn write_user_file(path: &Path, contents: &str) -> Result<(), String> {
    alter_zero::llm::mcp::write_config_file(path, contents)
        .map_err(|err| format!("Failed to write {}: {err}", path.display()))
}

/// Parse the whole file for `list`/`get`, refusing a document that isn't
/// JSON at all (per-entry problems come back as `errors` and are only
/// warnings there).
fn parse_document(path: &Path, contents: &str) -> Result<mcp::McpFile, String> {
    if contents.trim().is_empty() {
        return Ok(mcp::McpFile::default());
    }
    if let Err(err) = serde_json::from_str::<serde_json::Value>(contents.trim()) {
        return Err(format!("{} is not valid JSON ({err})", path.display()));
    }
    Ok(mcp::parse_mcp_file(contents))
}

/// Map a pure writer's refusal to its message (`docs/cli/mcp-cli.md`).
fn write_error(err: &McpWriteError, name: &str, path: &Path) -> String {
    match err {
        McpWriteError::InvalidJson(reason) => {
            format!("{}: {reason}; refusing to rewrite it", path.display())
        }
        McpWriteError::Exists => format!(
            "MCP server \"{name}\" already exists in {}\nRemove it first with: {} mcp remove {name}",
            path.display(),
            bin_name()
        ),
        McpWriteError::Missing => {
            format!("No MCP server named \"{name}\" in {}", path.display())
        }
    }
}

/// `mcp get`'s fact sheet — the `/mcp` detail page's plain-text cousin, with
/// env/header **values masked** (they routinely carry tokens; the file has
/// the real thing).
fn print_server(name: &str, config: &McpServerConfig, path: &Path) {
    println!("{name}:");
    println!("  Type: {}", config.transport_label());
    match config {
        McpServerConfig::Stdio {
            command,
            args,
            env,
            cwd,
        } => {
            println!("  Command: {command}");
            if !args.is_empty() {
                println!("  Args: {}", args.join(" "));
            }
            if !env.is_empty() {
                println!("  Env: {}", masked(env, "="));
            }
            if let Some(cwd) = cwd {
                println!("  Cwd: {cwd}");
            }
        }
        McpServerConfig::Http { url, headers, .. } | McpServerConfig::Sse { url, headers, .. } => {
            println!("  URL: {url}");
            if !headers.is_empty() {
                println!("  Headers: {}", masked(headers, ": "));
            }
        }
    }
    // The OAuth client the server signs in with and where it is from: one
    // entered on the `/mcp` auth page and kept with the tokens, which
    // outranks the entry's own, else the entry's — and where its secret is,
    // never the secret.
    if config.is_remote() {
        let kept = alter_zero::llm::mcp::load_client(
            config::mcp_auth_path().as_deref(),
            &resolved_url(config),
        );
        for line in alter_zero::llm::mcp::client_summary(config.oauth(), kept.as_ref()) {
            println!("  {line}");
        }
    }
    println!("  File: {}", path.display());
    println!();
    println!("Remove with: {} mcp remove {name}", bin_name());
}

/// A remote entry's URL as a session reaches it — its `${VAR}`s expanded
/// from this environment, the address its tokens and client secret are
/// kept under (`docs/extensions/mcp.md`) — else as written.
fn resolved_url(config: &McpServerConfig) -> String {
    let expanded = mcp::expand_config(config, &|name| std::env::var(name).ok());
    expanded
        .ok()
        .as_ref()
        .and_then(|config| config.url().map(str::to_string))
        .or_else(|| config.url().map(str::to_string))
        .unwrap_or_default()
}

/// The client secret `--client-secret` asks for: `MCP_CLIENT_SECRET` when
/// set, else a prompt with echo off when stdin is a terminal, else one line
/// of stdin — never a command-line value, which would land in the shell
/// history and the process list (`docs/cli/mcp-cli.md`).
fn read_client_secret() -> Result<String, String> {
    if let Ok(secret) = std::env::var("MCP_CLIENT_SECRET")
        && !secret.trim().is_empty()
    {
        return Ok(secret.trim().to_string());
    }
    let stdin = io::stdin();
    let mut line = String::new();
    read_secret_line(&stdin, &mut line)
        .map_err(|e| format!("couldn't read the client secret: {e}"))?;
    let secret = line.trim().to_string();
    if secret.is_empty() {
        return Err(
            "no client secret was given (set MCP_CLIENT_SECRET, or type it when asked)".to_string(),
        );
    }
    Ok(secret)
}

/// Disable echo before offering a prompt. If we cannot do that, don't read
/// a secret into a terminal that would display it. Restore the exact mode
/// after the read, including when the read itself failed.
fn read_secret_line(stdin: &io::Stdin, line: &mut String) -> io::Result<usize> {
    let Some(restore_echo) = hide_echo(stdin)? else {
        return stdin.lock().read_line(line);
    };
    eprint!("Client secret: ");
    let _ = io::stderr().flush();
    let read = stdin.lock().read_line(line);
    let restored = restore_echo();
    eprintln!();
    read.and_then(|count| restored.map(|()| count))
}

#[cfg(unix)]
fn hide_echo(stdin: &io::Stdin) -> io::Result<Option<impl FnOnce() -> io::Result<()> + '_>> {
    use rustix::termios::{LocalModes, OptionalActions, tcgetattr, tcsetattr};
    if !stdin.is_terminal() {
        return Ok(None);
    }
    let original = tcgetattr(stdin)?;
    let mut quiet = original.clone();
    quiet.local_modes.remove(LocalModes::ECHO);
    tcsetattr(stdin, OptionalActions::Now, &quiet)?;
    Ok(Some(move || {
        tcsetattr(stdin, OptionalActions::Now, &original).map_err(Into::into)
    }))
}

#[cfg(windows)]
fn hide_echo(stdin: &io::Stdin) -> io::Result<Option<impl FnOnce() -> io::Result<()> + '_>> {
    use std::io::IsTerminal;
    use winapi_util::console::{mode, set_mode};
    // IsTerminal also recognizes some MSYS pipes. They have no console mode
    // to change; refuse rather than read a secret with the pipe's echo on.
    if !stdin.is_terminal() {
        return Ok(None);
    }
    const ENABLE_ECHO_INPUT: u32 = 0x0004;
    let original = mode(stdin)?;
    set_mode(stdin, original & !ENABLE_ECHO_INPUT)?;
    Ok(Some(move || set_mode(stdin, original)))
}

/// `KEY=*****, Other=*****` — names visible, values masked.
fn masked(map: &std::collections::BTreeMap<String, String>, sep: &str) -> String {
    map.keys()
        .map(|key| format!("{key}{sep}*****"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The program name hint lines echo — how the user actually invoked us.
fn bin_name() -> String {
    cli::bin_name(std::env::args().next().as_deref())
}
