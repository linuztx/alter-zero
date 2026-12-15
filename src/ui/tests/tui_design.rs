//! The TUI design guide held to the code it describes
//! (`docs/architecture/tui-design.md`).
//!
//! The guide is the design language every change to the screen follows, and
//! `CLAUDE.md` loads it into every coding session, so a guide that has fallen
//! behind the code teaches the drift it exists to prevent. These tests fail
//! the moment it does: a page added without its inventory row, a colour role
//! added without its line, a name the guide cites renamed or removed, or the
//! guide grown past what a session should read whole.

use std::collections::HashSet;
use std::path::Path;

/// The guide, by repo-root path.
const GUIDE: &str = "docs/architecture/tui-design.md";

/// The most the guide may weigh. It is read whole at the start of every
/// session beside `AGENTS.md`, so it holds rules and points to the feature
/// pages for their reasons. It was written at under 32 KiB, leaving room for
/// the next few dozen pages' rows and rules; past this, reasons are creeping
/// back in. The architecture guide it replaced grew to 380 KB one feature at a
/// time.
const GUIDE_MAX_BYTES: usize = 40 * 1024;

fn repo() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn read(path: &str) -> String {
    std::fs::read_to_string(repo().join(path))
        .unwrap_or_else(|err| panic!("{path} must exist and be readable: {err}"))
}

/// The guide's prose: everything outside its fenced blocks, where a backtick
/// opens a code span rather than being part of a picture of the screen.
fn prose(markdown: &str) -> String {
    let mut fenced = false;
    let mut kept = String::new();
    for line in markdown.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if !fenced {
            kept.push_str(line);
            kept.push('\n');
        }
    }
    kept
}

/// Every inline code span in `prose`.
fn code_spans(prose: &str) -> impl Iterator<Item = &str> {
    prose.split('`').skip(1).step_by(2)
}

/// Every identifier in the crate's source, and the ones it defines — a name
/// that follows `fn`, `struct`, `enum`, `trait`, `type`, `const`, `static` or
/// `mod`. One pass over `src/` answers every lookup the guide needs.
struct SourceIndex {
    words: HashSet<String>,
    defined: HashSet<String>,
}

impl SourceIndex {
    fn of_crate() -> Self {
        let mut index = Self {
            words: HashSet::new(),
            defined: HashSet::new(),
        };
        index.add_dir(&repo().join("src"));
        index
    }

    fn add_dir(&mut self, dir: &Path) {
        let entries = std::fs::read_dir(dir)
            .unwrap_or_else(|err| panic!("{} must be readable: {err}", dir.display()));
        for entry in entries {
            let path = entry.expect("a directory entry").path();
            if path.is_dir() {
                self.add_dir(&path);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                let text = std::fs::read_to_string(&path)
                    .unwrap_or_else(|err| panic!("{}: {err}", path.display()));
                self.add_source(&text);
            }
        }
    }

    fn add_source(&mut self, text: &str) {
        const DEFINERS: [&str; 8] = [
            "fn", "struct", "enum", "trait", "type", "const", "static", "mod",
        ];
        let mut previous = "";
        for word in text
            .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .filter(|word| !word.is_empty())
        {
            if DEFINERS.contains(&previous) {
                self.defined.insert(word.to_string());
            }
            self.words.insert(word.to_string());
            previous = word;
        }
    }
}

/// What a code span in the guide claims exists.
#[derive(Debug, PartialEq, Eq)]
enum Cited<'a> {
    /// A file or folder of the repository, by repo-root path.
    Path(&'a str),
    /// A const, static or `ALTER_ZERO_*` variable: some source names it.
    Constant(&'a str),
    /// A function or module — `model_view::picker_header`,
    /// `page_title_line()`: some source defines it.
    Item(&'a str),
    /// A type or variant reached by its path — `FlowSign::Frozen`: some
    /// source names it.
    Name(&'a str),
    /// Anything else: a glyph, a string the screen shows, a key, a field.
    Unchecked,
}

fn is_identifier(text: &str) -> bool {
    text.chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn is_upper_snake(text: &str) -> bool {
    is_identifier(text)
        && text.contains('_')
        && text
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

/// Sort one code span into what it claims.
fn cited(span: &str) -> Cited<'_> {
    const ROOTS: [&str; 8] = [
        "src/",
        "docs/",
        "scripts/",
        "tests/",
        "prompts/",
        "examples/",
        "AGENTS.md",
        "CLAUDE.md",
    ];
    let placeholder = |c: char| matches!(c, '*' | '<' | '>' | '{' | '}' | ' ' | '…');
    if ROOTS.iter().any(|root| span.starts_with(root)) {
        return if span.contains(placeholder) {
            Cited::Unchecked
        } else {
            Cited::Path(span)
        };
    }
    if let Some(callable) = span.strip_suffix("()") {
        let last = callable.rsplit("::").next().unwrap_or(callable);
        return if is_identifier(last) {
            Cited::Item(last)
        } else {
            Cited::Unchecked
        };
    }
    if span.contains("::") {
        let segments: Vec<&str> = span.split("::").collect();
        if !segments.iter().all(|segment| is_identifier(segment)) {
            return Cited::Unchecked;
        }
        let last = segments[segments.len() - 1];
        return if last.starts_with(|c: char| c.is_ascii_lowercase()) {
            Cited::Item(last)
        } else {
            Cited::Name(last)
        };
    }
    if is_upper_snake(span) {
        return Cited::Constant(span);
    }
    Cited::Unchecked
}

#[test]
fn a_code_span_is_sorted_by_what_it_claims() {
    assert_eq!(
        cited("docs/architecture/view-flow.md"),
        Cited::Path("docs/architecture/view-flow.md")
    );
    assert_eq!(cited("src/ui/*_view.rs"), Cited::Unchecked);
    assert_eq!(cited("src/ui/<name>_view.rs"), Cited::Unchecked);
    assert_eq!(cited("MODEL_MARKER"), Cited::Constant("MODEL_MARKER"));
    assert_eq!(cited("ALTER_ZERO_TIPS"), Cited::Constant("ALTER_ZERO_TIPS"));
    assert_eq!(
        cited("model_view::picker_header"),
        Cited::Item("picker_header")
    );
    assert_eq!(cited("page_title_line()"), Cited::Item("page_title_line"));
    assert_eq!(cited("App::on_key()"), Cited::Item("on_key"));
    assert_eq!(cited("FlowSign::Frozen"), Cited::Name("Frozen"));
    for unchecked in [
        "❯ ",
        "(n/total)",
        "esc to interrupt",
        "Esc",
        "text_muted",
        "a::b c",
    ] {
        assert_eq!(cited(unchecked), Cited::Unchecked, "{unchecked:?}");
    }
}

#[test]
fn the_guide_lists_every_view() {
    // A page is where drift shows first: a new one built without the
    // guide's anatomy reads as a different app. Each `*_view.rs` gets a row
    // in the inventory — its family, the sibling it reuses, its hint dialect
    // — so whoever adds the next one is sent to the guide before it ships.
    // The row is what counts, not a mention: the guide cites pages in its
    // prose too, and a page named only there has no family on record.
    let guide = read(GUIDE);
    let has_row = |module: &str| {
        let head = format!("| `{module}` |");
        guide.lines().any(|line| line.starts_with(&head))
    };
    let mut missing = Vec::new();
    for entry in std::fs::read_dir(repo().join("src/ui")).expect("src/ui is readable") {
        let name = entry.expect("a directory entry").file_name();
        let name = name.to_string_lossy();
        if let Some(module) = name.strip_suffix(".rs")
            && module.ends_with("_view")
            && !has_row(module)
        {
            missing.push(module.to_string());
        }
    }
    missing.sort();
    assert!(
        missing.is_empty(),
        "{GUIDE} has no inventory row for {missing:?}. Build a new page to the guide's \
         page anatomy, from the sibling closest to it, then add its row (family, sibling, \
         hint dialect, page) in the same commit."
    );
}

#[test]
fn the_guide_names_every_colour_role() {
    // A colour is a role on the palette, never a literal, and the guide's
    // colour table is where a new screen element looks for the role to wear.
    // A role added to the palette but not the table is one nobody reuses.
    let palette = read("src/ui/palette.rs");
    let fields = palette
        .split_once("pub(super) struct Palette {")
        .and_then(|(_, rest)| rest.split_once("\n}"))
        .map(|(fields, _)| fields)
        .expect("src/ui/palette.rs defines `struct Palette`");
    let roles: Vec<&str> = fields
        .lines()
        .filter_map(|line| line.trim().strip_prefix("pub "))
        .filter_map(|line| line.split_once(':').map(|(role, _)| role))
        .collect();
    assert!(roles.len() >= 20, "the palette's roles: {roles:?}");
    let guide = read(GUIDE);
    let missing: Vec<&str> = roles
        .into_iter()
        .filter(|role| !guide.contains(&format!("`{role}`")))
        .collect();
    assert!(
        missing.is_empty(),
        "{GUIDE} names no colour role {missing:?}. A new role is described in the guide's \
         colour table and in docs/rendering/theme.md's, in the same commit as the palette."
    );
}

#[test]
fn every_name_the_guide_cites_still_exists() {
    // The guide is only worth loading while it is true. A renamed const or
    // helper, a moved page: each would send the next change to something
    // that is not there, so the guide is updated with the rename.
    let guide = prose(&read(GUIDE));
    let index = SourceIndex::of_crate();
    let mut stale: Vec<&str> = code_spans(&guide)
        .filter(|span| match cited(span) {
            Cited::Path(path) => !repo().join(path).exists(),
            Cited::Constant(name) | Cited::Name(name) => !index.words.contains(name),
            Cited::Item(name) => !index.defined.contains(name),
            Cited::Unchecked => false,
        })
        .collect();
    stale.sort_unstable();
    stale.dedup();
    assert!(
        stale.is_empty(),
        "{GUIDE} cites names the code no longer has: {stale:?}. Update the guide with the \
         rename, in the same commit."
    );
}

#[test]
fn the_guide_stays_small_enough_to_read_whole() {
    // Budget for a Windows checkout even on a machine using LF.
    let guide = read(GUIDE);
    let size = guide.len() + guide.matches('\n').count() - guide.matches("\r\n").count();
    assert!(
        size <= GUIDE_MAX_BYTES,
        "{GUIDE} is {size} bytes, over {GUIDE_MAX_BYTES}. It is read whole at the start of \
         every session: keep the rule here and move the reasons to the feature's own page."
    );
}
