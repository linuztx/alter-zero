//! Subagent definitions' boundary half (`docs/agents/subagents.md`): find the
//! `agents/*.md` files on disk, and seed the built-in ones the first time,
//! `fork` among them (`docs/agents/fork-agent.md`).
//!
//! [`crate::llm::skill`]'s sibling — every rule lives in the pure
//! [`crate::subagents`] module and this is the adapter that touches the
//! filesystem.

use std::path::{Path, PathBuf};

use crate::subagents::{
    AGENT_FILE_EXT, AGENTS_DIR_NAME, AgentDefinition, AgentFileError, parse_agent,
};

/// The built-in types, embedded so they exist before anything is written to
/// disk: the seeded files' own bytes ([`sync_builtin_agents`] writes exactly
/// these, and keeps an unedited copy current), and the last-resort
/// definitions when the walk finds no file of that name at all.
///
/// Authored in `prompts/agents/`, beside every other `include_str!`'d markdown
/// this crate embeds (`prompts/alter_zero.md`, `prompts/subagent.md`, …) — the
/// file a user edits lives in *their* agents directory, and this is only the
/// copy the binary carries.
///
/// `general-purpose` first: it is the `agent` tool's schema default, so it is
/// also the first row of the listing the model reads. `fork` starts from the
/// conversation that launches it (`docs/agents/fork-agent.md`).
const BUILTIN_FILES: [(&str, &str); 3] = [
    (
        "general-purpose.md",
        include_str!("../../prompts/agents/general-purpose.md"),
    ),
    (
        "explore.md",
        include_str!("../../prompts/agents/explore.md"),
    ),
    ("fork.md", include_str!("../../prompts/agents/fork.md")),
];

/// The agent-definition roots, in precedence order — the **first** root to
/// claim a name wins, so a project can shadow a personal agent of the same
/// name.
///
/// `override_dir` (`ALTER_ZERO_AGENTS_DIR`) **replaces** the whole list, the
/// convention every other `*_DIR` override here follows — and the only shape
/// that gives a test run a hermetic set.
///
/// The project rows are **every directory from the cwd up to `project_root`**
/// (the nearest `.git`), nearest first — the skill roots' walk and the
/// `AGENTS.md` one ([`crate::project_doc::doc_chain`]): launching in
/// `repo/packages/web/src` still finds the package's agents and the repo's,
/// while the more specific directory keeps precedence. Without a project root
/// the cwd alone is read. A path is listed once, where it first appears.
///
/// Deliberately **no `.claude/agents`**, unlike [`super::skill::skill_roots`]:
/// a `SKILL.md` is inert markdown, while an agent file names a model and a
/// tool allowlist — silently inheriting another tool's agents would change
/// which model a task runs on and what it may touch (`docs/agents/subagents.md`).
/// No `.agents/agents` either: no agent reads definitions from there, Codex
/// included (`docs/config/agents-dir.md`).
#[must_use]
pub fn agent_roots(
    cwd: &Path,
    project_root: Option<&Path>,
    config_home: Option<&Path>,
    override_dir: Option<&Path>,
) -> Vec<PathBuf> {
    if let Some(dir) = override_dir {
        return vec![dir.to_path_buf()];
    }
    let mut roots: Vec<PathBuf> = crate::project_doc::doc_chain(project_root, cwd)
        .iter()
        .rev()
        .map(|dir| project_dir(dir))
        .collect();
    if let Some(config_home) = config_home {
        let user = config_home.join(AGENTS_DIR_NAME);
        if !roots.contains(&user) {
            roots.push(user);
        }
    }
    roots
}

/// A directory's own agent root: `{dir}/.alter-zero/agents`.
fn project_dir(dir: &Path) -> PathBuf {
    dir.join(".alter-zero").join(AGENTS_DIR_NAME)
}

/// The roots this environment resolves to — [`agent_roots`] with the
/// `ALTER_ZERO_AGENTS_DIR` read and the `.git` walk-up applied. The **one**
/// place those happen, so the seeding target and the walk can never disagree.
#[must_use]
pub fn resolved_agent_roots(cwd: &Path, config_home: Option<&Path>) -> Vec<PathBuf> {
    agent_roots(
        cwd,
        crate::project_doc::find_project_root(cwd).as_deref(),
        config_home,
        override_dir().as_deref(),
    )
}

/// The user-level root the built-in defaults are seeded into: the override
/// when one is set (so a hermetic run seeds its own directory), else
/// `{config_home}/agents`.
#[must_use]
pub fn user_agents_dir(config_home: Option<&Path>) -> Option<PathBuf> {
    override_dir().or_else(|| config_home.map(|home| home.join(AGENTS_DIR_NAME)))
}

/// `ALTER_ZERO_AGENTS_DIR`, empty read as unset.
fn override_dir() -> Option<PathBuf> {
    std::env::var_os("ALTER_ZERO_AGENTS_DIR")
        .map(PathBuf::from)
        .filter(|dir| !dir.as_os_str().is_empty())
}

/// How far the sync may go in [`user_agents_dir`] (`docs/extensions/builtin-updates.md`):
/// the config home's directory is the app's own, but an
/// `ALTER_ZERO_AGENTS_DIR` override is somebody else's — a directory a team
/// may keep in a repository, which whoever runs the newest build must not
/// rewrite — so it is only ever seeded. `offer` is off in a headless run.
#[must_use]
pub fn agents_reach(offer: bool) -> crate::builtins::Reach {
    reach_for(override_dir().as_deref(), offer)
}

/// [`agents_reach`] over the override as read.
fn reach_for(override_dir: Option<&Path>, offer: bool) -> crate::builtins::Reach {
    match override_dir {
        Some(_) => crate::builtins::Reach::SeedOnly,
        None => crate::builtins::Reach::Follow { offer },
    }
}

/// Bring the built-in definitions in `dir` to this release's, as far as
/// `reach` allows ([`agents_reach`]) — writing what is missing, replacing an
/// unedited copy an older release wrote, and keeping one the user edited,
/// with this release's version beside it as `<name>.md.new` when the release
/// changed it (`docs/extensions/builtin-updates.md`).
///
/// So a fresh install finds them on disk and can edit them, an **edited**
/// default is never clobbered, a release that adds or improves a default
/// reaches every install on its next launch (`docs/agents/subagents.md`), and a
/// `.new` is never read as a type (its extension is not `md`).
///
/// Best-effort: a directory that cannot be created or a file that cannot be
/// written is in the report for the startup toast, never a failed launch —
/// the embedded copies still back the types up ([`with_builtins`]).
#[must_use]
pub fn sync_builtin_agents(
    dir: &Path,
    reach: crate::builtins::Reach,
) -> crate::builtins::SyncReport {
    crate::builtins::sync(
        dir,
        crate::builtins::BuiltinKind::Agents,
        &BUILTIN_FILES,
        reach,
    )
}

/// The embedded definitions, parsed. They carry **no** path — nothing read
/// them off disk, and a synthetic one would name a file that may not be
/// there ([`AgentDefinition::is_builtin`]).
#[must_use]
pub fn builtin_agents() -> Vec<AgentDefinition> {
    BUILTIN_FILES
        .iter()
        .filter_map(|(file, contents)| parse_agent(contents, &file_stem(Path::new(file))).ok())
        .collect()
}

/// A definition file's stem — the `name` a file that omits the frontmatter
/// key takes.
fn file_stem(path: &Path) -> String {
    path.file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or_default()
        .to_string()
}

/// Walk `roots` for `<root>/<name>.md`, parsing each one.
///
/// Never fails a session: an unreadable root is skipped, and a file that will
/// not parse is collected as an [`AgentFileError`] for the toast — going
/// quiet is what makes "my agent type isn't there" unanswerable.
#[must_use]
pub fn discover_agents(roots: &[PathBuf]) -> (Vec<AgentDefinition>, Vec<AgentFileError>) {
    let mut agents: Vec<AgentDefinition> = Vec::new();
    let mut errors = Vec::new();
    for root in roots {
        let Ok(entries) = std::fs::read_dir(root) else {
            continue;
        };
        // `read_dir` order is filesystem-defined; sort so a session's listing
        // (and so its prompt-cache prefix) is stable across runs.
        let mut files: Vec<PathBuf> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                path.is_file()
                    && path
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case(AGENT_FILE_EXT))
            })
            .collect();
        files.sort();
        for path in files {
            let contents = match std::fs::read_to_string(&path) {
                Ok(contents) => contents,
                Err(err) => {
                    errors.push(AgentFileError {
                        path,
                        message: err.to_string(),
                    });
                    continue;
                }
            };
            match parse_agent(&contents, &file_stem(&path)) {
                // First root wins: a later root's same-named type is
                // shadowed, not a second row in the listing.
                Ok(parsed) if agents.iter().any(|agent| agent.name == parsed.name) => {}
                Ok(mut parsed) => {
                    // The file this came off, stamped by the only code that
                    // knows it — what an error names and a browser opens.
                    parsed.path = Some(path);
                    agents.push(parsed);
                }
                Err(err) => errors.push(AgentFileError {
                    path,
                    message: err.to_string(),
                }),
            }
        }
    }
    (agents, errors)
}

/// Append the [`builtin_agents`] the walk did not find, at the **end** — the
/// lowest precedence, so a file always wins over the copy in the binary.
///
/// The `agent` tool's schema names `general-purpose` as its default, so that
/// type existing is a property the tool depends on: a read-only home, an
/// `ALTER_ZERO_AGENTS_DIR` pointed somewhere unwritable, or a deleted file
/// mid-session must not leave the model with a default type that errors.
#[must_use]
pub fn with_builtins(
    found: (Vec<AgentDefinition>, Vec<AgentFileError>),
) -> (Vec<AgentDefinition>, Vec<AgentFileError>) {
    let (mut agents, errors) = found;
    for builtin in builtin_agents() {
        if !agents.iter().any(|agent| agent.name == builtin.name) {
            agents.push(builtin);
        }
    }
    (agents, errors)
}

/// The definitions this environment resolves to: the walk over
/// [`resolved_agent_roots`], backed by the embedded defaults. What the
/// bootstrap and the per-turn rescan both call.
#[must_use]
pub fn load_agents(
    cwd: &Path,
    config_home: Option<&Path>,
) -> (Vec<AgentDefinition>, Vec<AgentFileError>) {
    with_builtins(discover_agents(&resolved_agent_roots(cwd, config_home)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The config home's own agents directory, offers on.
    const FOLLOW: crate::builtins::Reach = crate::builtins::Reach::Follow { offer: true };

    #[test]
    fn an_overridden_agents_directory_is_only_seeded() {
        // `ALTER_ZERO_AGENTS_DIR` names somebody else's directory — a team's
        // committed agents, say — which the newest build must not rewrite.
        assert_eq!(
            reach_for(Some(Path::new("/team/agents")), true),
            crate::builtins::Reach::SeedOnly
        );
        assert_eq!(reach_for(None, true), FOLLOW);
        assert_eq!(
            reach_for(None, false),
            crate::builtins::Reach::Follow { offer: false }
        );
    }
    use crate::subagents::{AgentContext, AgentModel, AgentTools};

    #[test]
    fn the_roots_run_cwd_then_project_then_config_home() {
        let roots = agent_roots(
            std::path::Path::new("/repo/src"),
            Some(std::path::Path::new("/repo")),
            Some(std::path::Path::new("/home/u/.alter-zero")),
            None,
        );
        assert_eq!(
            roots,
            vec![
                std::path::PathBuf::from("/repo/src/.alter-zero/agents"),
                std::path::PathBuf::from("/repo/.alter-zero/agents"),
                std::path::PathBuf::from("/home/u/.alter-zero/agents"),
            ]
        );
    }

    #[test]
    fn every_directory_up_to_the_project_root_is_searched_nearest_first() {
        // The skill roots' walk (docs/config/agents-dir.md), and the one Codex gives
        // its own `.codex/agents`: a monorepo package's agents are found from
        // anywhere inside the package, the nearer directory first.
        let roots = agent_roots(
            std::path::Path::new("/repo/packages/web/src"),
            Some(std::path::Path::new("/repo")),
            Some(std::path::Path::new("/home/u/.alter-zero")),
            None,
        );
        assert_eq!(
            roots,
            vec![
                std::path::PathBuf::from("/repo/packages/web/src/.alter-zero/agents"),
                std::path::PathBuf::from("/repo/packages/web/.alter-zero/agents"),
                std::path::PathBuf::from("/repo/packages/.alter-zero/agents"),
                std::path::PathBuf::from("/repo/.alter-zero/agents"),
                std::path::PathBuf::from("/home/u/.alter-zero/agents"),
            ]
        );
    }

    #[test]
    fn launched_in_the_home_directory_the_user_root_is_named_once() {
        // In `~` the cwd's `.alter-zero/agents` *is* the config home's.
        let roots = agent_roots(
            std::path::Path::new("/home/u"),
            None,
            Some(std::path::Path::new("/home/u/.alter-zero")),
            None,
        );
        assert_eq!(
            roots,
            vec![std::path::PathBuf::from("/home/u/.alter-zero/agents")]
        );
    }

    #[test]
    fn the_project_root_is_skipped_when_it_is_the_cwd() {
        let roots = agent_roots(
            std::path::Path::new("/repo"),
            Some(std::path::Path::new("/repo")),
            None,
            None,
        );
        assert_eq!(
            roots,
            vec![std::path::PathBuf::from("/repo/.alter-zero/agents")]
        );
    }

    #[test]
    fn no_claude_agents_root_is_ever_searched() {
        let roots = agent_roots(
            std::path::Path::new("/repo"),
            None,
            Some(std::path::Path::new("/home/u/.alter-zero")),
            None,
        );
        assert!(
            roots
                .iter()
                .all(|root| !root.to_string_lossy().contains(".claude")),
            "{roots:?}"
        );
    }

    #[test]
    fn the_override_replaces_the_whole_list() {
        let roots = agent_roots(
            std::path::Path::new("/repo"),
            Some(std::path::Path::new("/repo")),
            Some(std::path::Path::new("/home/u/.alter-zero")),
            Some(std::path::Path::new("/tmp/agents")),
        );
        assert_eq!(roots, vec![std::path::PathBuf::from("/tmp/agents")]);
    }

    #[test]
    fn discovery_parses_each_file_and_the_first_root_wins_a_name() {
        let tmp = tempfile::tempdir().unwrap();
        let first = tmp.path().join("first");
        let second = tmp.path().join("second");
        std::fs::create_dir_all(&first).unwrap();
        std::fs::create_dir_all(&second).unwrap();
        std::fs::write(
            first.join("explore.md"),
            "---\ndescription: The project's own.\ntools: Read\n---\nbody\n",
        )
        .unwrap();
        std::fs::write(
            second.join("explore.md"),
            "---\ndescription: The user's.\n---\n",
        )
        .unwrap();
        std::fs::write(
            second.join("reviewer.md"),
            "---\ndescription: Reviews.\nmodel: kimi-k3\n---\n",
        )
        .unwrap();
        // Not an agent file: a README beside them must not be parsed.
        std::fs::write(second.join("README.txt"), "hello").unwrap();

        let (agents, errors) = discover_agents(&[first.clone(), second]);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(
            agents[0].path.as_deref(),
            Some(first.join("explore.md").as_path()),
            "the walk stamps the file it read"
        );
        assert!(!agents[0].is_builtin());
        assert_eq!(
            agents.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(),
            vec!["explore", "reviewer"]
        );
        assert_eq!(agents[0].description, "The project's own.");
        assert_eq!(agents[0].tools, AgentTools::parse("Read"));
        assert_eq!(agents[1].model, AgentModel::Named("kimi-k3".to_string()));
    }

    #[test]
    fn a_file_that_will_not_parse_is_collected_not_thrown() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("broken.md"), "no frontmatter here").unwrap();
        std::fs::write(tmp.path().join("good.md"), "---\ndescription: ok\n---\n").unwrap();
        let (agents, errors) = discover_agents(&[tmp.path().to_path_buf()]);
        assert_eq!(agents.len(), 1, "the good one still loads");
        assert_eq!(errors.len(), 1);
        assert!(errors[0].path.ends_with("broken.md"));
        assert!(!errors[0].message.is_empty());
    }

    #[test]
    fn a_missing_root_is_skipped_silently() {
        let (agents, errors) = discover_agents(&[std::path::PathBuf::from("/definitely/not/here")]);
        assert!(agents.is_empty());
        assert!(errors.is_empty(), "an absent root is not an error");
    }

    #[test]
    fn seeding_writes_the_builtins_once_and_never_overwrites_an_edit() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("agents");
        let errors = sync_builtin_agents(&dir, FOLLOW).errors;
        assert!(errors.is_empty(), "{errors:?}");
        assert!(dir.join("general-purpose.md").is_file());
        assert!(dir.join("explore.md").is_file());
        assert!(dir.join("fork.md").is_file());

        // An edited default is the user's now: a second launch must not
        // clobber it.
        std::fs::write(dir.join("explore.md"), "---\ndescription: Mine.\n---\n").unwrap();
        let second = sync_builtin_agents(&dir, FOLLOW).errors;
        assert!(second.is_empty(), "{second:?}");
        let (agents, _) = discover_agents(&[dir]);
        let explore = agents
            .iter()
            .find(|a| a.name == "explore")
            .expect("explore");
        assert_eq!(explore.description, "Mine.");
    }

    #[test]
    fn the_build_hashed_every_built_in_definition_as_embedded() {
        // The skills' rule: the sync takes this release's hashes from
        // `build.rs`, so they must be those of the bytes the binary carries.
        for (relative, contents) in BUILTIN_FILES {
            let key = crate::builtins::BuiltinKind::Agents.history_key(relative);
            assert_eq!(
                crate::builtins::built_hash(&key, contents),
                Some(crate::builtins::sha256_hex(contents.as_bytes()).as_str()),
                "{key}"
            );
        }
    }

    #[test]
    fn every_built_in_file_is_in_the_shipped_history() {
        // The skills' rule (docs/extensions/builtin-updates.md): a seeded definition
        // an older release wrote is recognised only by its version being
        // listed, so a change records its new version before it can ship.
        let history = crate::builtins::ShippedHistory::embedded();
        let unrecorded: Vec<String> = BUILTIN_FILES
            .iter()
            .map(|(relative, contents)| {
                let key = crate::builtins::BuiltinKind::Agents.history_key(relative);
                (key, crate::builtins::sha256_hex(contents.as_bytes()))
            })
            .filter(|(key, hash)| !history.knows(key, hash))
            .map(|(key, _)| key)
            .collect();
        assert!(
            unrecorded.is_empty(),
            "built-in files changed; record their new versions with\n\n    sha256sum {} >> prompts/shipped.sha256\n",
            unrecorded.join(" ")
        );
    }

    #[test]
    fn syncing_records_every_definition_and_the_walk_skips_the_record() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("agents");
        let report = sync_builtin_agents(&dir, FOLLOW);
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        let record = crate::builtins::Manifest::parse(
            &std::fs::read_to_string(dir.join(crate::builtins::MANIFEST_FILE_NAME)).unwrap(),
        );
        for (relative, contents) in BUILTIN_FILES {
            assert_eq!(
                record.base(relative),
                Some(crate::builtins::sha256_hex(contents.as_bytes()).as_str()),
                "{relative}"
            );
        }
        let (agents, errors) = discover_agents(&[dir]);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(agents.len(), BUILTIN_FILES.len(), "{agents:?}");
    }

    #[test]
    fn the_builtins_parse_and_carry_the_documented_shape() {
        let builtins = builtin_agents();
        assert_eq!(
            builtins.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(),
            vec![crate::agents::GENERAL_PURPOSE, "explore", "fork"]
        );
        let general = &builtins[0];
        assert!(
            general.is_builtin(),
            "no file backs a compiled-in definition"
        );
        assert_eq!(
            general.tools,
            AgentTools::All,
            "general-purpose gets every tool"
        );
        assert_eq!(general.model, AgentModel::Inherit);
        assert_eq!(
            general.system_prompt, None,
            "no body: general-purpose keeps the session's persona"
        );
        let explore = &builtins[1];
        assert!(explore.tools.allows("bash") && explore.tools.allows("read"));
        assert!(
            !explore.tools.allows("write") && !explore.tools.allows("edit"),
            "explore is read-only"
        );
        assert!(explore.tools.allows("skill") && explore.tools.allows("mcp__deepwiki__ask"));
        assert!(
            explore.system_prompt.is_some(),
            "explore's body is its own system prompt"
        );
        // The fork starts from the conversation that launches it, on its
        // model and its tools (docs/agents/fork-agent.md), with nothing to
        // add to the note every fork reads.
        let fork = &builtins[2];
        assert_eq!(fork.context, AgentContext::Fork { directive: None });
        assert_eq!(fork.tools, AgentTools::All);
        assert_eq!(fork.model, AgentModel::Inherit);
        assert_eq!(fork.system_prompt, None);
        assert!(
            fork.description.contains("whole conversation"),
            "the listing says what sets it apart: {}",
            fork.description
        );
    }

    #[test]
    fn the_builtins_fill_in_for_a_type_the_walk_did_not_find() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(
            tmp.path().join("explore.md"),
            "---\ndescription: Mine.\n---\n",
        )
        .unwrap();
        let (agents, _) = with_builtins(discover_agents(&[tmp.path().to_path_buf()]));
        assert_eq!(
            agents.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(),
            vec!["explore", crate::agents::GENERAL_PURPOSE, "fork"],
            "the found one keeps precedence; the missing ones are appended"
        );
        assert_eq!(agents[0].description, "Mine.");
    }

    #[test]
    fn a_fork_file_edited_to_start_fresh_is_an_ordinary_type() {
        // The fork is a seeded file like the others (docs/agents/fork-agent.md):
        // the user's copy wins over the binary's, and what it says is what
        // the type is.
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(
            tmp.path().join("fork.md"),
            "---\ndescription: Mine.\n---\n\nYou review diffs.\n",
        )
        .unwrap();
        let (agents, errors) = with_builtins(discover_agents(&[tmp.path().to_path_buf()]));
        assert!(errors.is_empty(), "{errors:?}");
        let fork = agents.iter().find(|a| a.name == "fork").expect("fork");
        assert!(!fork.forks());
        assert_eq!(fork.system_prompt.as_deref(), Some("You review diffs."));
        assert_eq!(
            agents.iter().filter(|a| a.name == "fork").count(),
            1,
            "the built-in does not join beside it"
        );
    }
}
