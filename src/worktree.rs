//! Git worktrees for `/worktree` (`docs/sessions/worktree.md`): the
//! repository's checkouts as `git worktree list --porcelain` reports them,
//! where the worktrees `/worktree` makes live (`<root>/<bucket>/<name>`),
//! which checkout a recorded conversation belongs to, and how many paths
//! `git status` says have changes.
//!
//! Pure — the git runs are the boundary's (`tui::worktree`).

use std::path::{Component, Path, PathBuf};

use crate::session::SessionSummary;

/// One checkout of the repository, as `git worktree list --porcelain`
/// reports it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Worktree {
    /// Its directory, as git printed it.
    pub path: PathBuf,
    /// The commit checked out — `None` for a bare repository.
    pub head: Option<String>,
    /// The branch checked out, short (`refs/heads/` dropped) — `None` when
    /// detached or bare.
    pub branch: Option<String>,
    /// The main worktree: the first entry, whose directory holds the
    /// repository itself. It can't be removed.
    pub main: bool,
    /// A bare repository's entry: no files checked out, nothing to switch to.
    pub bare: bool,
    /// HEAD is detached — no branch checked out.
    pub detached: bool,
    /// `git worktree lock`ed, with its reason (empty when none was given).
    pub locked: Option<String>,
    /// Its directory is gone, and git would prune it, with git's reason.
    pub prunable: Option<String>,
}

/// Parse `git worktree list --porcelain` output — newline-separated, or
/// NUL-separated under `-z` — into its entries, in git's order (the main
/// worktree first).
#[must_use]
pub fn parse_worktree_list(output: &[u8]) -> Vec<Worktree> {
    let separator = if output.contains(&0) { b'\0' } else { b'\n' };
    let mut list: Vec<Worktree> = Vec::new();
    let mut open = false;
    for line in output.split(|&byte| byte == separator) {
        if line.is_empty() {
            open = false;
            continue;
        }
        if let Some(path) = line.strip_prefix(b"worktree ") {
            list.push(Worktree {
                path: path_from_bytes(path),
                main: list.is_empty(),
                ..Worktree::default()
            });
            open = true;
            continue;
        }
        // An attribute outside a record — a stray line between them — has
        // no entry to describe.
        let Some(worktree) = list.last_mut().filter(|_| open) else {
            continue;
        };
        let text = String::from_utf8_lossy(line);
        let (key, value) = text.split_once(' ').unwrap_or((&text, ""));
        match key {
            "HEAD" => worktree.head = Some(value.to_string()),
            "branch" => {
                worktree.branch = Some(
                    value
                        .strip_prefix("refs/heads/")
                        .unwrap_or(value)
                        .to_string(),
                );
            }
            "bare" => worktree.bare = true,
            "detached" => worktree.detached = true,
            "locked" => worktree.locked = Some(value.to_string()),
            "prunable" => worktree.prunable = Some(value.to_string()),
            // A later git's attribute this build doesn't know.
            _ => {}
        }
    }
    list
}

impl Worktree {
    /// What the checkout has checked out, as the page says it: the branch,
    /// `detached at` the short commit, or `bare`.
    #[must_use]
    pub fn checked_out(&self) -> String {
        match (&self.branch, &self.head) {
            (Some(branch), _) => branch.clone(),
            _ if self.bare => "bare".to_string(),
            (None, Some(head)) => format!("detached at {}", short_commit(head)),
            (None, None) => String::new(),
        }
    }
}

/// A commit as the page shows it: its first seven hex digits.
#[must_use]
pub fn short_commit(commit: &str) -> &str {
    commit.get(..7).unwrap_or(commit)
}

/// The directory a new managed worktree gets: `<root>/<bucket>/<name>`, the
/// bucket four lowercase hex digits (`docs/sessions/worktree.md`).
#[must_use]
pub fn managed_checkout(root: &Path, bucket: u16, name: &str) -> PathBuf {
    root.join(format!("{bucket:04x}")).join(name)
}

/// The managed checkout `path` is in — `<root>/<bucket>/<name>` when `path`
/// is that directory or one inside it — or `None`: `root` itself, a bucket,
/// anything whose bucket is not four lowercase hex digits, and any path
/// with a `..` in it.
#[must_use]
pub fn managed_checkout_of(root: &Path, path: &Path) -> Option<PathBuf> {
    if path
        .components()
        .any(|component| component == Component::ParentDir)
    {
        return None;
    }
    let mut below = path.strip_prefix(root).ok()?.components();
    let bucket = below.next()?.as_os_str().to_str()?;
    let name = below.next()?;
    let is_bucket = bucket.len() == 4
        && bucket
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
    is_bucket.then(|| root.join(bucket).join(name))
}

/// What a new worktree is named: the main checkout's directory name, so
/// tools that name a project after its directory see the same name in
/// every checkout — `repo` for a directory with no name (a filesystem root).
/// A `bare` repository's main entry is its git directory, which names the
/// project differently: `app.git` gives `app`, and a hidden one such as
/// `app/.bare` gives the directory it sits in.
#[must_use]
pub fn checkout_name(main: &Path, bare: bool) -> String {
    let name = |path: &Path| {
        path.file_name()
            .map(|name| name.to_string_lossy().into_owned())
    };
    let Some(own) = name(main) else {
        return "repo".to_string();
    };
    if !bare {
        return own;
    }
    match own.strip_suffix(".git") {
        Some(stem) if !stem.is_empty() && !stem.starts_with('.') => stem.to_string(),
        _ if own.starts_with('.') => main
            .parent()
            .and_then(name)
            .unwrap_or_else(|| "repo".to_string()),
        _ => own,
    }
}

/// Which of `checkouts` holds `dir`: the deepest one that is `dir` or a
/// parent of it, compared a path component at a time.
#[must_use]
pub fn owning_checkout(checkouts: &[PathBuf], dir: &Path) -> Option<usize> {
    checkouts
        .iter()
        .enumerate()
        .filter(|(_, checkout)| dir.starts_with(checkout))
        .max_by_key(|(_, checkout)| checkout.components().count())
        .map(|(index, _)| index)
}

/// The newest conversation recorded in each of `checkouts`, in their order —
/// a conversation counts for the checkout [`owning_checkout`] gives its
/// recorded directory.
#[must_use]
pub fn newest_conversations<'a>(
    checkouts: &[PathBuf],
    sessions: &'a [SessionSummary],
) -> Vec<Option<&'a SessionSummary>> {
    let mut newest: Vec<Option<&SessionSummary>> = vec![None; checkouts.len()];
    for session in sessions {
        let Some(index) = owning_checkout(checkouts, Path::new(&session.cwd)) else {
            continue;
        };
        // `updated_secs` counts back from now: the smallest is the newest.
        if newest[index].is_none_or(|kept| session.updated_secs < kept.updated_secs) {
            newest[index] = Some(session);
        }
    }
    newest
}

/// How many paths `git status --porcelain -z` lists: one entry each, a
/// rename's or copy's source riding as a second field.
#[must_use]
pub fn changed_count(status: &[u8]) -> usize {
    let mut count = 0;
    let mut fields = status.split(|&byte| byte == 0);
    while let Some(entry) = fields.next() {
        if entry.is_empty() {
            continue;
        }
        count += 1;
        // `XY path`: a rename or a copy names its source in the next field.
        if entry
            .iter()
            .take(2)
            .any(|&code| matches!(code, b'R' | b'C'))
        {
            fields.next();
        }
    }
    count
}

/// The path git printed, byte for byte where the platform allows it.
fn path_from_bytes(bytes: &[u8]) -> PathBuf {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        PathBuf::from(std::ffi::OsStr::from_bytes(bytes))
    }
    #[cfg(not(unix))]
    {
        PathBuf::from(String::from_utf8_lossy(bytes).into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// git's own documented example, newline-separated.
    const LIST: &str = "worktree /path/to/bare-source\nbare\n\n\
worktree /path/to/linked-worktree\nHEAD abcd1234abcd1234abcd1234abcd1234abcd1234\nbranch refs/heads/master\n\n\
worktree /path/to/other-linked-worktree\nHEAD 1234abc1234abc1234abc1234abc1234abc1234a\ndetached\n\n\
worktree /path/to/linked-worktree-locked-no-reason\nHEAD 5678abc5678abc5678abc5678abc5678abc5678c\nbranch refs/heads/locked-no-reason\nlocked\n\n\
worktree /path/to/linked-worktree-locked-with-reason\nHEAD 3456def3456def3456def3456def3456def3456b\nbranch refs/heads/locked-with-reason\nlocked reason why is locked\n\n\
worktree /path/to/linked-worktree-prunable\nHEAD 1233def1234def1234def1234def1234def1234b\ndetached\nprunable gitdir file points to non-existent location\n\n";

    #[test]
    fn the_porcelain_list_parses_every_entry_in_order() {
        let list = parse_worktree_list(LIST.as_bytes());
        let paths: Vec<&str> = list
            .iter()
            .map(|worktree| worktree.path.to_str().unwrap_or_default())
            .collect();
        assert_eq!(
            paths,
            [
                "/path/to/bare-source",
                "/path/to/linked-worktree",
                "/path/to/other-linked-worktree",
                "/path/to/linked-worktree-locked-no-reason",
                "/path/to/linked-worktree-locked-with-reason",
                "/path/to/linked-worktree-prunable",
            ]
        );
        assert!(list[0].main && list[0].bare && list[0].head.is_none());
        assert!(list[1..].iter().all(|worktree| !worktree.main));
        assert_eq!(list[1].branch.as_deref(), Some("master"));
        assert_eq!(
            list[1].head.as_deref(),
            Some("abcd1234abcd1234abcd1234abcd1234abcd1234")
        );
        assert!(list[2].detached && list[2].branch.is_none());
        assert_eq!(list[3].locked.as_deref(), Some(""));
        assert_eq!(list[4].locked.as_deref(), Some("reason why is locked"));
        assert_eq!(
            list[5].prunable.as_deref(),
            Some("gitdir file points to non-existent location")
        );
        assert!(list[..5].iter().all(|worktree| worktree.prunable.is_none()));
    }

    #[test]
    fn the_nul_separated_list_parses_the_same() {
        let nul = LIST.replace('\n', "\0");
        assert_eq!(
            parse_worktree_list(nul.as_bytes()),
            parse_worktree_list(LIST.as_bytes())
        );
    }

    #[test]
    fn a_path_with_spaces_and_a_trailing_record_without_its_blank_line_parse() {
        let list = parse_worktree_list(
            b"worktree /home/me/my repo\nHEAD 1111\nbranch refs/heads/feature/x\n\nworktree /tmp/wt\nHEAD 2222\ndetached",
        );
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].path, PathBuf::from("/home/me/my repo"));
        assert_eq!(list[0].branch.as_deref(), Some("feature/x"));
        assert!(list[1].detached);
    }

    #[test]
    fn unknown_attributes_and_stray_lines_are_ignored() {
        let list = parse_worktree_list(
            b"\nworktree /a\nHEAD 1\nbranch refs/heads/a\nsomething-new value\n\n\nbranch refs/heads/orphan\n",
        );
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].branch.as_deref(), Some("a"));
    }
    #[test]
    fn a_checkout_says_what_it_has_checked_out() {
        let list = parse_worktree_list(LIST.as_bytes());
        assert_eq!(list[0].checked_out(), "bare");
        assert_eq!(list[1].checked_out(), "master");
        assert_eq!(list[2].checked_out(), "detached at 1234abc");
        assert_eq!(short_commit("abcd1234abcd"), "abcd123");
        assert_eq!(short_commit("abc"), "abc");
    }

    #[test]
    fn a_managed_checkout_sits_in_its_bucket_under_the_root() {
        let root = Path::new("/c/worktrees");
        assert_eq!(
            managed_checkout(root, 0x1a2b, "app"),
            PathBuf::from("/c/worktrees/1a2b/app")
        );
        assert_eq!(
            managed_checkout(root, 7, "my app"),
            PathBuf::from("/c/worktrees/0007/my app")
        );
    }

    #[test]
    fn a_path_is_in_the_managed_checkout_its_bucket_and_name_spell() {
        let root = Path::new("/c/worktrees");
        let checkout = Some(PathBuf::from("/c/worktrees/1a2b/app"));
        for inside in [
            "/c/worktrees/1a2b/app",
            "/c/worktrees/1a2b/app/",
            "/c/worktrees/1a2b/app/src/ui",
            "/c/worktrees/./1a2b/app",
        ] {
            assert_eq!(
                managed_checkout_of(root, Path::new(inside)),
                checkout,
                "{inside}"
            );
        }
        for outside in [
            "/c/worktrees",
            "/c/worktrees/1a2b",
            "/c/worktrees/zz2b/app",
            "/c/worktrees/1a2/app",
            "/c/worktrees/1A2B/app",
            "/c/worktrees/1a2b5/app",
            "/c/worktreesx/1a2b/app",
            "/c/worktrees/1a2b/app/../../elsewhere",
            "/elsewhere/1a2b/app",
        ] {
            assert_eq!(
                managed_checkout_of(root, Path::new(outside)),
                None,
                "{outside}"
            );
        }
    }

    #[test]
    fn a_worktree_is_named_after_the_main_checkouts_directory() {
        assert_eq!(checkout_name(Path::new("/home/me/app"), false), "app");
        assert_eq!(
            checkout_name(Path::new("/home/me/my app/"), false),
            "my app"
        );
        assert_eq!(checkout_name(Path::new("/"), false), "repo");
    }

    #[test]
    fn a_checked_out_repository_keeps_its_directorys_name() {
        // `~/.emacs.d` is a checkout, not a git directory: its worktrees
        // are `.emacs.d` too, never the home directory's name.
        assert_eq!(
            checkout_name(Path::new("/home/me/.emacs.d"), false),
            ".emacs.d"
        );
        assert_eq!(
            checkout_name(Path::new("/home/me/site.git"), false),
            "site.git"
        );
    }

    #[test]
    fn a_bare_repositorys_worktree_is_named_after_its_project() {
        // A bare repository's first entry is its git directory, not a
        // checkout: `app.git`, or `app/.bare` beside its worktrees.
        assert_eq!(checkout_name(Path::new("/home/me/app.git"), true), "app");
        assert_eq!(checkout_name(Path::new("/home/me/app/.bare"), true), "app");
        assert_eq!(checkout_name(Path::new("/home/me/app/.git"), true), "app");
        assert_eq!(checkout_name(Path::new("/.bare"), true), "repo");
        assert_eq!(checkout_name(Path::new("/home/me/.git"), true), "me");
        // A hidden name, `.git.git` included, gives its parent's.
        assert_eq!(checkout_name(Path::new("/home/me/.git.git"), true), "me");
        assert_eq!(checkout_name(Path::new("/home/me/x.git"), true), "x");
    }

    #[test]
    fn a_directory_belongs_to_the_deepest_checkout_holding_it() {
        let checkouts = [
            PathBuf::from("/r"),
            PathBuf::from("/r/nested"),
            PathBuf::from("/w/1a2b/r"),
        ];
        assert_eq!(owning_checkout(&checkouts, Path::new("/r")), Some(0));
        assert_eq!(owning_checkout(&checkouts, Path::new("/r/src")), Some(0));
        assert_eq!(owning_checkout(&checkouts, Path::new("/r/nested")), Some(1));
        assert_eq!(
            owning_checkout(&checkouts, Path::new("/r/nested/x")),
            Some(1)
        );
        assert_eq!(
            owning_checkout(&checkouts, Path::new("/w/1a2b/r/a")),
            Some(2)
        );
        assert_eq!(owning_checkout(&checkouts, Path::new("/rr")), None);
        assert_eq!(owning_checkout(&checkouts, Path::new("/elsewhere")), None);
    }

    #[test]
    fn each_checkout_gets_the_newest_conversation_recorded_in_it() {
        let summary = |path: &str, cwd: &str, updated_secs| SessionSummary {
            path: PathBuf::from(path),
            updated_secs,
            created_secs: updated_secs,
            cwd: cwd.to_string(),
            ..SessionSummary::default()
        };
        let sessions = [
            summary("old-top", "/r", 50),
            summary("new-src", "/r/src", 10),
            summary("nested", "/r/nested", 5),
            summary("other", "/other", 1),
        ];
        let checkouts = [
            PathBuf::from("/r"),
            PathBuf::from("/r/nested"),
            PathBuf::from("/w/1a2b/r"),
        ];
        let newest: Vec<Option<&str>> = newest_conversations(&checkouts, &sessions)
            .into_iter()
            .map(|session| session.and_then(|session| session.path.to_str()))
            .collect();
        assert_eq!(newest, [Some("new-src"), Some("nested"), None]);
    }

    #[test]
    fn the_status_count_is_one_per_changed_path() {
        assert_eq!(
            changed_count(b" M src/a.rs\0?? new file.txt\0R  b.rs\0old b.rs\0D  gone\0"),
            4
        );
        assert_eq!(changed_count(b"C  copy.rs\0source.rs\0"), 1);
        assert_eq!(changed_count(b""), 0);
    }
}
