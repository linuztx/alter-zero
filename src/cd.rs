//! What a typed `/cd` names (`docs/sessions/cd.md`): the home directory, the
//! one the session was in before, or a path from its own, read as a shell
//! would read it when it is quoted or escaped.
//!
//! Pure: finding out which of them exists, and moving there, are the
//! boundary's (`tui::cd`).

use std::path::{Path, PathBuf};

/// What `~` can't mean without a home directory.
pub const NO_HOME: &str = "no home directory is set";

/// What `-` can't mean before the first move.
pub const NO_PREVIOUS: &str = "no previous directory yet";

/// The directories a typed path is read against.
#[derive(Debug, Clone, Copy)]
pub struct Origins<'a> {
    /// The session's own.
    pub cwd: &'a Path,
    /// The user's home, when it is known.
    pub home: Option<&'a Path>,
    /// The one the session was in before its last move.
    pub previous: Option<&'a Path>,
}

/// What follows `/cd` in a draft that is the command: nothing, or whitespace
/// and what was typed after it. Its letter case doesn't matter, as in the
/// palette. `None` for any other draft.
#[must_use]
pub fn argument(draft: &str) -> Option<&str> {
    let (command, rest) = draft.split_at_checked("/cd".len())?;
    let ends = rest.is_empty() || rest.starts_with(char::is_whitespace);
    (command.eq_ignore_ascii_case("/cd") && ends).then_some(rest)
}

/// The paths `typed` may name, in the order to try them: as it was typed,
/// then, when it is quoted or escaped, as a shell would read it.
///
/// # Errors
///
/// [`NO_HOME`] or [`NO_PREVIOUS`], when that is what it names.
pub fn targets(typed: &str, from: Origins<'_>) -> Result<Vec<PathBuf>, &'static str> {
    let mut paths = vec![target(typed, from)?];
    if let Some(read) = shell_word(typed) {
        paths.extend(target(&read, from));
    }
    Ok(paths)
}

/// The one path `typed` names, taken literally.
fn target(typed: &str, from: Origins<'_>) -> Result<PathBuf, &'static str> {
    if typed == "-" {
        return from.previous.map(Path::to_path_buf).ok_or(NO_PREVIOUS);
    }
    match below_home(typed) {
        Some(below) => from.home.map(|home| home.join(below)).ok_or(NO_HOME),
        None => Ok(from.cwd.join(typed)),
    }
}

/// The path from the home directory that `typed` spells, empty for the
/// directory itself: `~`, `~/dev`, or nothing at all. `~name` is a name.
fn below_home(typed: &str) -> Option<&str> {
    if typed.is_empty() {
        return Some(typed);
    }
    let below = typed.strip_prefix('~')?;
    (below.is_empty() || below.starts_with(std::path::is_separator))
        .then(|| below.trim_start_matches(std::path::is_separator))
}

/// `typed` as a shell reads one word, its quotes and its escapes taken off:
/// how a folder dropped on the terminal arrives. `None` when that changes
/// nothing or leaves nothing, or when a quote never closes. A backslash
/// separates folders on Windows and escapes nothing there.
fn shell_word(typed: &str) -> Option<String> {
    let mut word = String::with_capacity(typed.len());
    let mut open = None;
    let mut chars = typed.chars();
    while let Some(ch) = chars.next() {
        match (open, ch) {
            (Some(quote), _) if ch == quote => open = None,
            (None, '\'' | '"') => open = Some(ch),
            (None | Some('"'), '\\') if !cfg!(windows) => word.push(chars.next()?),
            _ => word.push(ch),
        }
    }
    (open.is_none() && !word.is_empty() && word != typed).then_some(word)
}

/// A path as far as it is typed, split where its last name begins: the
/// folder it has reached, the closing separator included, and the name begun
/// in it. Either may be empty.
#[must_use]
pub fn split_name(typed: &str) -> (&str, &str) {
    let name = typed.rfind(std::path::is_separator).map_or(0, |at| at + 1);
    typed.split_at(name)
}

/// Whether the directory `name` is one that `begun` can go on to be: by its
/// first letters, whatever their case, and a hidden one only once its dot is
/// typed.
#[must_use]
pub fn goes_on(begun: &str, name: &str) -> bool {
    fn folded(text: &str) -> impl Iterator<Item = char> {
        text.chars().flat_map(char::to_lowercase)
    }
    let mut letters = folded(name);
    let hidden = name.starts_with('.') && !begun.starts_with('.');
    !hidden && folded(begun).all(|letter| letters.next() == Some(letter))
}

/// Whether `name`, written into a path with a `/` after it, names that
/// directory. `~` would be the home directory, a space ahead of a name is
/// not part of the path, and a control character can't be shown.
#[must_use]
pub fn can_be_written(name: &str) -> bool {
    name != "~" && !name.starts_with(char::is_whitespace) && !name.contains(char::is_control)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FROM: fn() -> Origins<'static> = || Origins {
        cwd: Path::new("/home/me/dev/app"),
        home: Some(Path::new("/home/me")),
        previous: Some(Path::new("/srv/site")),
    };

    /// Where `/cd` and `typed` go, in the order they are tried.
    fn paths(typed: &str) -> Vec<PathBuf> {
        targets(typed, FROM()).expect("names somewhere")
    }

    #[test]
    fn only_the_command_itself_takes_a_path() {
        assert_eq!(argument("/cd"), Some(""));
        assert_eq!(argument("/cd  ~/My Project "), Some("  ~/My Project "));
        assert_eq!(argument("/CD\tsrc"), Some("\tsrc"));
        for draft in ["", "/", "/c", "/cdx", "/cd-", "cd src", " /cd src", "/ça"] {
            assert_eq!(argument(draft), None, "{draft:?}");
        }
    }

    #[test]
    fn a_path_is_read_from_the_sessions_directory() {
        assert_eq!(paths("src"), [Path::new("/home/me/dev/app/src")]);
        assert_eq!(paths("/srv/api"), [Path::new("/srv/api")]);
        // The filesystem resolves `..`: the directory it leaves may be a link.
        assert_eq!(paths("../api"), [Path::new("/home/me/dev/app/../api")]);
        assert_eq!(
            paths("My Project"),
            [Path::new("/home/me/dev/app/My Project")],
            "one path, and no quotes needed"
        );
    }

    #[test]
    fn nothing_and_a_tilde_are_the_home_directory() {
        assert_eq!(paths(""), [Path::new("/home/me")]);
        assert_eq!(paths("~"), [Path::new("/home/me")]);
        assert_eq!(paths("~/dev/api"), [Path::new("/home/me/dev/api")]);
        assert_eq!(paths("~//dev"), [Path::new("/home/me/dev")]);
        assert_eq!(paths("~me"), [Path::new("/home/me/dev/app/~me")], "a name");
        assert_eq!(paths("./~"), [Path::new("/home/me/dev/app/./~")]);
    }

    #[test]
    fn a_dash_is_the_directory_before() {
        assert_eq!(paths("-"), [Path::new("/srv/site")]);
        assert_eq!(paths("./-"), [Path::new("/home/me/dev/app/./-")]);
        assert_eq!(paths("-x"), [Path::new("/home/me/dev/app/-x")]);
    }

    #[test]
    fn what_is_not_known_is_said() {
        let nowhere = Origins {
            home: None,
            previous: None,
            ..FROM()
        };
        for typed in ["", "~", "~/dev"] {
            assert_eq!(targets(typed, nowhere), Err(NO_HOME), "{typed:?}");
        }
        assert_eq!(targets("-", nowhere), Err(NO_PREVIOUS));
    }

    #[test]
    fn a_quoted_path_is_tried_as_typed_and_then_as_a_shell_reads_it() {
        let read = |typed: &str| {
            let found = paths(typed);
            assert_eq!(found[0], Path::new("/home/me/dev/app").join(typed));
            found.into_iter().skip(1).collect::<Vec<_>>()
        };
        assert_eq!(read("'/srv/My Site'"), [Path::new("/srv/My Site")]);
        assert_eq!(
            read("\"~/My Project\""),
            [Path::new("/home/me/My Project")],
            "home is still home inside them"
        );
        // Quotes that open and close nothing, or never close, are the name's.
        for typed in ["it's", "''", "\"src", "src"] {
            assert_eq!(read(typed), [] as [&Path; 0], "{typed:?}");
        }
    }

    #[cfg(not(windows))]
    #[test]
    fn an_escaped_path_is_too() {
        let read = |typed: &str| paths(typed).into_iter().skip(1).collect::<Vec<_>>();
        // How a folder dropped on the terminal arrives.
        assert_eq!(read(r"/srv/My\ Site"), [Path::new("/srv/My Site")]);
        assert_eq!(read(r"'/srv/Sam'\''s'"), [Path::new("/srv/Sam's")]);
        assert_eq!(read(r"/srv/a\\b"), [Path::new(r"/srv/a\b")]);
        assert_eq!(read(r"src\"), [] as [&Path; 0], "an escape of nothing");
    }

    #[test]
    fn a_path_being_typed_splits_where_its_last_name_begins() {
        for (typed, split) in [
            ("", ("", "")),
            ("sr", ("", "sr")),
            ("src/", ("src/", "")),
            ("~/dev/ap", ("~/dev/", "ap")),
            ("../My Si", ("../", "My Si")),
            ("/", ("/", "")),
        ] {
            assert_eq!(split_name(typed), split, "{typed:?}");
        }
    }

    #[test]
    fn a_name_goes_on_from_its_first_letters_whatever_their_case() {
        let names = |begun: &str| {
            let all = ["Docs", "docs-old", "src", ".git", ".github", "Éric"];
            all.into_iter()
                .filter(|name| goes_on(begun, name))
                .collect::<Vec<_>>()
        };
        assert_eq!(names(""), ["Docs", "docs-old", "src", "Éric"]);
        assert_eq!(names("dOC"), ["Docs", "docs-old"]);
        assert_eq!(names("docs-"), ["docs-old"]);
        assert_eq!(names("."), [".git", ".github"], "once its dot is typed");
        assert_eq!(names("éR"), ["Éric"]);
        assert_eq!(names("ocs"), [] as [&str; 0]);
        assert_eq!(names("srcs"), [] as [&str; 0]);
    }

    #[test]
    fn only_a_name_that_means_itself_can_be_written_in() {
        for name in ["src", "My Site", "it's", "-", "~me", "a "] {
            assert!(can_be_written(name), "{name:?}");
        }
        for name in ["~", " src", "a\nb", "\u{1b}[31mred"] {
            assert!(!can_be_written(name), "{name:?}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_backslash_separates_folders() {
        assert_eq!(paths(r"C:\Users\me"), [Path::new(r"C:\Users\me")]);
        assert_eq!(paths(r"~\dev"), [Path::new(r"/home/me\dev")]);
    }
}
