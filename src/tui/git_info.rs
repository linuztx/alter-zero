//! The git checkout a working directory belongs to, read from the
//! checkout's own files — never by running `git` — for the session record
//! and the `/resume` picker (`docs/sessions/resume.md`): the branch a
//! conversation began on, and the repository it belongs to, which every
//! worktree of one repository shares; and for the footer's workspace row,
//! the branch checked out now (`docs/screen/footer.md`).
//!
//! A few small reads, so a recorder can take them when it creates a
//! session's file, the picker when it opens and the footer as each tool
//! settles: one `stat` per ancestor to find the `.git` entry, then `HEAD`
//! (and, in a linked worktree, its `.git` file and `commondir`).

use super::Session;
use std::path::{Path, PathBuf};

/// A working directory's git checkout, as its files describe it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Checkout {
    /// The directory holding the `.git` entry: the top of the checkout.
    pub(crate) root: PathBuf,
    /// The repository's shared git directory — the main checkout's `.git`,
    /// which a linked worktree's `commondir` leads back to — canonical where
    /// it can be made so. One value for every worktree of a repository.
    pub(crate) repo: PathBuf,
    /// The branch `HEAD` names; `None` on a detached or unreadable `HEAD`.
    pub(crate) branch: Option<String>,
}

/// The checkout `cwd` lies in: the nearest ancestor-or-self holding a `.git`
/// entry — a directory, or a linked worktree's file naming its own git
/// directory (`gitdir: …`, relative to the checkout when not absolute).
/// `None` outside any checkout, or where a `.git` file names nothing.
pub(crate) fn checkout(cwd: &Path) -> Option<Checkout> {
    let (root, git_dir) = locate(cwd)?;
    // A linked worktree's git directory says where the shared one is; the
    // main checkout's is the shared one.
    let common = std::fs::read_to_string(git_dir.join("commondir"))
        .ok()
        .map(|common| git_dir.join(common.trim()))
        .unwrap_or_else(|| git_dir.clone());
    Some(Checkout {
        root: root.to_path_buf(),
        repo: common.canonicalize().unwrap_or(common),
        branch: head_branch(&git_dir),
    })
}

/// Do `a` and `b` lie in one repository, whichever of its checkouts each is
/// in? A submodule is a repository of its own.
pub(crate) fn same_repository(a: &Path, b: &Path) -> bool {
    let repo = |dir| checkout(dir).map(|checkout| checkout.repo);
    repo(a).is_some_and(|a| Some(a) == repo(b))
}

/// The branch checked out in `cwd` — [`checkout`]'s `branch` without its
/// repository, which the footer has no use for: the footer re-reads this as
/// each tool settles, since a command may have switched it
/// (`docs/screen/footer.md`). `None` outside a checkout and on a detached
/// `HEAD`.
pub(crate) fn branch(cwd: &Path) -> Option<String> {
    let (_, git_dir) = locate(cwd)?;
    head_branch(&git_dir)
}

impl Session<'_> {
    /// Name the branch checked out in the session's directory on the
    /// footer's workspace row (`docs/screen/footer.md`): read at startup, as
    /// each turn starts and ends, and as each tool settles — a command, or
    /// the model, may have switched it — but never while the app idles,
    /// which wakes no thread. A frame only when it changed.
    pub(crate) fn sync_git_branch(&mut self) {
        let branch = branch(&self.cwd);
        if self.app.git_branch() != branch.as_deref() {
            self.app.set_git_branch(branch);
            self.frame.schedule_frame();
        }
    }
}

/// The checkout `cwd` lies in, as its top directory and its own git
/// directory: the nearest ancestor-or-self holding a `.git` entry — a
/// directory, or a linked worktree's file naming its git directory
/// (`gitdir: …`, relative to the checkout when not absolute). `None` outside
/// any checkout, or where a `.git` file names nothing.
fn locate(cwd: &Path) -> Option<(&Path, PathBuf)> {
    let (root, dot_git) = cwd
        .ancestors()
        .map(|dir| (dir, dir.join(".git")))
        .find(|(_, dot_git)| dot_git.exists())?;
    if dot_git.is_dir() {
        return Some((root, dot_git));
    }
    let text = std::fs::read_to_string(&dot_git).ok()?;
    let named = text.lines().next()?.strip_prefix("gitdir:")?.trim();
    if named.is_empty() {
        return None;
    }
    Some((root, root.join(named)))
}

/// The branch the `HEAD` in `git_dir` names; `None` on a detached or
/// unreadable `HEAD`.
fn head_branch(git_dir: &Path) -> Option<String> {
    std::fs::read_to_string(git_dir.join("HEAD"))
        .ok()
        .and_then(|head| branch_of(&head))
}

/// The branch a `HEAD` file's text names: `ref: refs/heads/{branch}`. A
/// detached `HEAD` holds a commit id and names none, and neither does a
/// name git never allows a branch (`git check-ref-format`): a reftable
/// repository's stub, `refs/heads/.invalid`, whose component begins with a
/// dot — or a `HEAD` written by hand, whose control characters would
/// otherwise reach the footer and the `/resume` picker. A C1 control is
/// refused too, though git allows any character past ASCII: a terminal may
/// read one as the start of an escape.
fn branch_of(head: &str) -> Option<String> {
    /// What no ref name holds anywhere, besides a control character.
    const REFUSED: [char; 8] = [' ', '~', '^', ':', '?', '*', '[', '\\'];
    let branch = head
        .trim()
        .strip_prefix("ref:")?
        .trim_start()
        .strip_prefix("refs/heads/")?;
    let allowed = branch != "@"
        && !branch.ends_with('.')
        && !branch.contains("..")
        && !branch.contains("@{")
        && !branch
            .chars()
            .any(|ch| ch.is_control() || REFUSED.contains(&ch))
        && branch
            .split('/')
            .all(|part| !part.is_empty() && !part.starts_with('.') && !part.ends_with(".lock"));
    allowed.then(|| branch.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A git directory at `dir` whose `HEAD` holds `head`.
    fn git_dir(dir: &Path, head: &str) {
        std::fs::create_dir_all(dir).expect("git dir");
        std::fs::write(dir.join("HEAD"), head).expect("HEAD");
    }

    fn canonical(path: &Path) -> PathBuf {
        path.canonicalize().expect("canonical")
    }

    #[test]
    fn a_plain_checkout_names_its_branch_and_git_directory_from_any_depth() {
        let dir = tempfile::tempdir().expect("tempdir");
        let repo = dir.path().join("repo");
        git_dir(&repo.join(".git"), "ref: refs/heads/feature/picker\n");
        let deep = repo.join("src").join("deep");
        std::fs::create_dir_all(&deep).expect("subdir");
        for cwd in [&repo, &deep] {
            assert_eq!(
                checkout(cwd),
                Some(Checkout {
                    root: repo.clone(),
                    repo: canonical(&repo.join(".git")),
                    branch: Some("feature/picker".into()),
                }),
                "{}",
                cwd.display()
            );
        }
    }

    #[test]
    fn a_detached_head_names_no_branch() {
        let dir = tempfile::tempdir().expect("tempdir");
        git_dir(
            &dir.path().join(".git"),
            "8d2f0c4e9a1b7c3d5e6f708192a3b4c5d6e7f809\n",
        );
        let found = checkout(dir.path()).expect("a checkout");
        assert_eq!(found.branch, None);
        assert_eq!(found.repo, canonical(&dir.path().join(".git")));
    }

    #[test]
    fn a_linked_worktree_shares_the_repository_of_its_main_checkout() {
        // `git worktree add ../linked feature`: the worktree's `.git` is a
        // file naming its own git directory inside the main one, whose
        // `commondir` leads back to the shared directory.
        let dir = tempfile::tempdir().expect("tempdir");
        let main = dir.path().join("main");
        git_dir(&main.join(".git"), "ref: refs/heads/main\n");
        let admin = main.join(".git").join("worktrees").join("linked");
        git_dir(&admin, "ref: refs/heads/feature\n");
        std::fs::write(admin.join("commondir"), "../..\n").expect("commondir");
        let linked = dir.path().join("linked");
        std::fs::create_dir_all(&linked).expect("worktree");
        for gitdir in [
            admin.display().to_string(),
            "../main/.git/worktrees/linked".to_string(),
        ] {
            std::fs::write(linked.join(".git"), format!("gitdir: {gitdir}\n")).expect(".git");
            assert_eq!(
                checkout(&linked),
                Some(Checkout {
                    root: linked.clone(),
                    repo: canonical(&main.join(".git")),
                    branch: Some("feature".into()),
                }),
                "gitdir: {gitdir}"
            );
        }
        assert_eq!(
            checkout(&main).map(|main| main.repo),
            Some(canonical(&main.join(".git"))),
            "one repository for both checkouts"
        );
    }

    #[test]
    fn the_footers_branch_is_the_checkouts_from_any_depth_and_any_worktree() {
        // The footer re-reads the branch after every tool call, so it reads
        // HEAD alone — but whatever layout the checkout has, it names the
        // branch `checkout` would (docs/screen/footer.md).
        let dir = tempfile::tempdir().expect("tempdir");
        let main = dir.path().join("main");
        git_dir(&main.join(".git"), "ref: refs/heads/feat/two-row-footer\n");
        let deep = main.join("src").join("ui");
        std::fs::create_dir_all(&deep).expect("subdir");
        let admin = main.join(".git").join("worktrees").join("linked");
        git_dir(&admin, "ref: refs/heads/fix/wrap\n");
        std::fs::write(admin.join("commondir"), "../..\n").expect("commondir");
        let linked = dir.path().join("linked");
        std::fs::create_dir_all(&linked).expect("worktree");
        std::fs::write(
            linked.join(".git"),
            "gitdir: ../main/.git/worktrees/linked\n",
        )
        .expect(".git");
        for (cwd, named) in [
            (&main, Some("feat/two-row-footer")),
            (&deep, Some("feat/two-row-footer")),
            (&linked, Some("fix/wrap")),
        ] {
            assert_eq!(branch(cwd).as_deref(), named, "{}", cwd.display());
            assert_eq!(
                branch(cwd),
                checkout(cwd).and_then(|found| found.branch),
                "{}",
                cwd.display()
            );
        }
        // Detached, and outside any checkout: no branch.
        git_dir(
            &main.join(".git"),
            "8d2f0c4e9a1b7c3d5e6f708192a3b4c5d6e7f809\n",
        );
        assert_eq!(branch(&deep), None);
        let outside = tempfile::tempdir().expect("tempdir");
        assert_eq!(branch(outside.path()), None);
    }

    #[test]
    fn outside_a_checkout_there_is_none() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert_eq!(checkout(dir.path()), None);
        // A `.git` file that names no git directory is no checkout either.
        std::fs::write(dir.path().join(".git"), "not a gitfile\n").expect(".git");
        assert_eq!(checkout(dir.path()), None);
    }

    #[test]
    fn head_names_a_branch_only_through_a_heads_ref() {
        assert_eq!(branch_of("ref: refs/heads/main\n"), Some("main".into()));
        assert_eq!(branch_of("ref: refs/heads/a/b/c"), Some("a/b/c".into()));
        assert_eq!(branch_of("ref:refs/heads/tight\n"), Some("tight".into()));
        assert_eq!(branch_of("8d2f0c4e9a1b7c3d5e6f708192a3b4c5d6e7f809"), None);
        assert_eq!(branch_of("ref: refs/heads/\n"), None);
        assert_eq!(branch_of(""), None);
    }

    #[test]
    fn a_head_naming_a_branch_git_never_allows_names_none() {
        // `HEAD` is a file anyone can write — an unpacked archive, a hand
        // edit — and the branch it names is painted on the footer and in the
        // `/resume` picker. A name `git check-ref-format` refuses is no
        // branch, and neither is one holding a C1 control, which git allows
        // past ASCII but a terminal may read as an escape: no control
        // character reaches the screen that way, and every name shown is one
        // git could check out.
        for head in [
            "ref: refs/heads/evil\x1b[2J",
            "ref: refs/heads/two\nlines",
            "ref: refs/heads/tab\there",
            "ref: refs/heads/del\x7f",
            "ref: refs/heads/c1\u{9b}31m",
            "ref: refs/heads/with space",
            "ref: refs/heads/a..b",
            "ref: refs/heads/topic.lock",
            "ref: refs/heads/topic/x.lock",
            "ref: refs/heads/ends.",
            "ref: refs/heads/a@{1}",
            "ref: refs/heads/@",
            "ref: refs/heads/til~de",
            "ref: refs/heads/ca^ret",
            "ref: refs/heads/co:lon",
            "ref: refs/heads/q?",
            "ref: refs/heads/st*r",
            "ref: refs/heads/br[acket",
            "ref: refs/heads/back\\slash",
            "ref: refs/heads/a//b",
            "ref: refs/heads/trailing/",
        ] {
            assert_eq!(branch_of(head), None, "{head:?}");
        }
        // What git allows stays a branch, non-ASCII included.
        for (head, named) in [
            (
                "ref: refs/heads/feat/two-row-footer\n",
                "feat/two-row-footer",
            ),
            ("ref: refs/heads/fix/über-wrap", "fix/über-wrap"),
            ("ref: refs/heads/v1.2.3", "v1.2.3"),
            ("ref: refs/heads/a@b", "a@b"),
            ("ref: refs/heads/topic.locked", "topic.locked"),
        ] {
            assert_eq!(branch_of(head).as_deref(), Some(named), "{head:?}");
        }
    }

    #[test]
    fn a_reftable_heads_stub_names_no_branch() {
        // A reftable repository (`git init --ref-format=reftable`) keeps
        // HEAD in its tables; the `HEAD` file is a stub naming a branch git
        // never allows — a component that begins with a dot.
        assert_eq!(branch_of("ref: refs/heads/.invalid\n"), None);
        assert_eq!(branch_of("ref: refs/heads/feature/.hidden"), None);
        assert_eq!(branch_of("ref: refs/heads/v1.2"), Some("v1.2".into()));
    }
}
