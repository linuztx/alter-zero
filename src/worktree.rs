//! Git worktrees for `/worktree` (`docs/sessions/worktree.md`): the
//! repository's checkouts as `git worktree list --porcelain` reports them.
//!
//! Pure — the git runs are the boundary's (`tui::worktree`).

use std::path::PathBuf;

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
}
