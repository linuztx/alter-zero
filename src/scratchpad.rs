//! The session's own temp layout — the agent's **scratchpad** and the
//! background shells' **tasks** dir (see `docs/tools/scratchpad.md`).
//!
//! Everything a session writes outside the user's project lives under one
//! per-user, per-session root:
//!
//! ```text
//! {tmp}/alter-zero-{uid}/{session}/
//! ├── scratchpad/            the agent's temp files
//! └── tasks/                 {id}.output — background shells' interim output
//! ```
//!
//! The per-user root is Claude Code's `claude-{uid}` pattern; the session
//! segment keeps concurrent instances off each other's files. The two leaves
//! are what the *model* sees: it is told the scratchpad path in its system
//! prompt (`prompts/scratchpad.md`) and reads a task's `{id}.output` path back
//! out of every background launch text, so the layout stays as short as
//! uniqueness allows — the session id already separates projects, making a
//! dashed-cwd segment pure length.
//!
//! Pure: the boundary injects the temp dir, uid and session id (the
//! `set_session_info` pattern), creates the directories, and gates the feature
//! (`tui::config`'s `session_tmp_root`/`prepare_scratchpad`).

use std::path::{Component, Path, PathBuf};

/// The name of the scratchpad leaf under the session root.
const SCRATCHPAD_LEAF: &str = "scratchpad";

/// The name of the background-tasks leaf under the session root.
const TASKS_LEAF: &str = "tasks";

/// This session's temp root: `{temp}/alter-zero-{uid}/{session}` — a stable
/// per-user directory holding one directory per live session.
#[must_use]
pub fn session_root(temp: &Path, uid: u32, session: &str) -> PathBuf {
    temp.join(format!("alter-zero-{uid}")).join(session)
}

/// The agent's scratchpad — `{root}/scratchpad`, the directory the system
/// prompt points every temporary file at instead of `/tmp`.
#[must_use]
pub fn scratchpad_dir(root: &Path) -> PathBuf {
    root.join(SCRATCHPAD_LEAF)
}

/// The background shells' interim-output directory — `{root}/tasks`, holding
/// one `{id}.output` file per launched task (`docs/tools/background.md`).
#[must_use]
pub fn tasks_dir(root: &Path) -> PathBuf {
    root.join(TASKS_LEAF)
}

/// The name of the image-payload cache leaf under the session root.
const IMAGES_LEAF: &str = "images";

/// The backend's image-payload cache — `{root}/images`, holding the
/// downscaled copy of every picture sent to the model, so a turn that
/// re-sends an earlier attachment reads a small file instead of decoding the
/// original again (`docs/rendering/images.md` "Memory").
#[must_use]
pub fn images_dir(root: &Path) -> PathBuf {
    root.join(IMAGES_LEAF)
}

/// Is `path` a file **strictly inside** `root`?
///
/// The predicate behind the permission gate's scratchpad exemption
/// (`docs/tools/scratchpad.md`): a `write`/`edit` under the session's own scratchpad
/// needs no approval, so this must never say yes to anything else. It is
/// deliberately strict and lexical — no filesystem is consulted:
///
/// - both paths must be **absolute** (a relative target resolves against the
///   cwd, which is the user's project, never this root),
/// - a `..` anywhere refuses outright rather than being resolved (the escape
///   `{root}/../../etc/passwd` is not a scratchpad path),
/// - the match is **component-wise**, so `{root}-elsewhere` is not inside
///   `{root}`, and the root itself is not "inside" itself.
///
/// A symlink *within* the scratchpad could still point outside it; creating
/// one takes a `bash` call, which asks (see `docs/tools/scratchpad.md`).
#[must_use]
pub fn contains(root: &Path, path: &Path) -> bool {
    let normalize = |p: &Path| -> Option<PathBuf> {
        if !p.is_absolute() {
            return None;
        }
        let mut out = PathBuf::new();
        for component in p.components() {
            match component {
                Component::ParentDir => return None,
                Component::CurDir => {}
                other => out.push(other),
            }
        }
        Some(out)
    };
    let (Some(root), Some(path)) = (normalize(root), normalize(path)) else {
        return false;
    };
    path.starts_with(&root) && path != root
}

/// Is `path` a file inside **some** session's scratchpad — the
/// `{tmp}/alter-zero-{uid}/{session}/scratchpad/…` layout [`session_root`] and
/// [`scratchpad_dir`] build — whichever session wrote it?
///
/// Display only (`docs/tools/tool-groups.md` *Scratchpad edits*): a conversation
/// resumed in a new process has a scratchpad of its own, and the files its
/// earlier session wrote are still scratchpad files. The permission gate's
/// exemption asks [`contains`] about this session's own scratchpad alone.
/// Lexical like `contains`: absolute, and a `..` anywhere refuses.
#[must_use]
pub fn is_session_scratchpad(path: &Path) -> bool {
    if !path.is_absolute()
        || path
            .components()
            .any(|component| component == Component::ParentDir)
    {
        return false;
    }
    let names: Vec<&std::ffi::OsStr> = path
        .components()
        .filter_map(|component| match component {
            Component::Normal(name) => Some(name),
            _ => None,
        })
        .collect();
    // The per-user root, the session, the leaf — and something inside it.
    names.windows(4).any(|window| {
        let user_root = window[0]
            .to_str()
            .and_then(|name| name.strip_prefix("alter-zero-"))
            .is_some_and(|uid| !uid.is_empty() && uid.bytes().all(|b| b.is_ascii_digit()));
        user_root && window[2] == SCRATCHPAD_LEAF
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const DRIVE: &str = if cfg!(windows) { "C:" } else { "" };

    fn absolute(path: &str) -> PathBuf {
        PathBuf::from(format!("{DRIVE}{path}"))
    }

    #[test]
    fn the_session_root_is_per_user_and_per_session() {
        let root = session_root(&absolute("/tmp"), 1000, "18cea7cc0aee22c0-5d77f");
        assert_eq!(
            root,
            absolute("/tmp/alter-zero-1000/18cea7cc0aee22c0-5d77f")
        );
    }

    #[test]
    fn the_root_holds_a_scratchpad_beside_a_tasks_dir() {
        let root = session_root(&absolute("/tmp"), 1000, "18cea7cc0aee22c0-5d77f");
        assert_eq!(
            scratchpad_dir(&root),
            absolute("/tmp/alter-zero-1000/18cea7cc0aee22c0-5d77f/scratchpad")
        );
        assert_eq!(
            tasks_dir(&root),
            absolute("/tmp/alter-zero-1000/18cea7cc0aee22c0-5d77f/tasks")
        );
        // The downscaled image payloads the backend re-sends each turn
        // (docs/rendering/images.md "Memory") live beside them.
        assert_eq!(
            images_dir(&root),
            absolute("/tmp/alter-zero-1000/18cea7cc0aee22c0-5d77f/images")
        );
    }

    #[test]
    fn contains_covers_only_absolute_paths_strictly_inside() {
        let root = &absolute("/tmp/alter-zero-1000/s1/scratchpad");
        assert!(contains(
            root,
            &absolute("/tmp/alter-zero-1000/s1/scratchpad/notes.md")
        ));
        assert!(contains(
            root,
            &absolute("/tmp/alter-zero-1000/s1/scratchpad/a/b.txt")
        ));
        assert!(!contains(
            root,
            &absolute("/tmp/alter-zero-1000/s1/scratchpad")
        ));
        assert!(!contains(
            root,
            &absolute("/tmp/alter-zero-1000/s1/tasks/x.output")
        ));
        assert!(!contains(root, Path::new("notes.md")));
        assert!(!contains(
            root,
            &absolute("/tmp/alter-zero-1000/s1/scratchpad/../../../etc/passwd")
        ));
        assert!(!contains(
            root,
            &absolute("/tmp/alter-zero-1000/s1/scratchpad-elsewhere/x")
        ));
    }

    #[test]
    fn any_sessions_scratchpad_is_recognised_by_its_layout() {
        // A conversation resumed in a new process has a new scratchpad, so
        // the files its earlier session wrote are found by the layout.
        for path in [
            "/tmp/alter-zero-1000/18cea7cc0aee22c0-5d77f/scratchpad/notes.md",
            "/var/folders/x1/T/alter-zero-501/a-1/scratchpad/sub/b.py",
        ] {
            assert!(is_session_scratchpad(&absolute(path)), "{path}");
        }
        for path in [
            // The directory itself, a sibling leaf, no session segment.
            "/tmp/alter-zero-1000/s1/scratchpad",
            "/tmp/alter-zero-1000/s1/tasks/x.output",
            "/tmp/alter-zero-1000/scratchpad/notes.md",
            // Not this app's per-user root.
            "/tmp/alter-zero-me/s1/scratchpad/notes.md",
            "/tmp/claude-1000/s1/scratchpad/notes.md",
            // Climbing out is not scratch work either.
            "/tmp/alter-zero-1000/s1/scratchpad/../../../../etc/passwd",
        ] {
            assert!(!is_session_scratchpad(&absolute(path)), "{path}");
        }
        assert!(!is_session_scratchpad(Path::new(
            "alter-zero-1000/s1/scratchpad/notes.md"
        )));
    }
}
