//! Which handlers an event's match query selects (`docs/extensions/hooks.md`).
//!
//! Both references share one implementation and so does this: absent / empty /
//! `*` matches everything; a matcher whose every character is in
//! `[A-Za-z0-9_|]` takes the **fast path** — split on `|`, trim, compare for
//! exact equality, no regex compiled; anything else is a regex.
//!
//! The fast path is not an optimization we invented, it is the contract:
//! exact equality means `bash` deliberately does **not** match a hypothetical
//! `bashoutput`, which a substring or prefix rule would.
//!
//! A regex is compiled by oniguruma, the engine the highlighter already links
//! (`docs/performance/binary-size.md`), in its Perl syntax: the classes, flags
//! and anchors of both references, plus the lookaround Claude Code's
//! JavaScript regexes have. It backtracks, so a search is capped
//! ([`BACKTRACK_LIMIT`]) and one that hits the cap selects nothing.

/// How many times one match attempt may backtrack before the search gives up
/// and the matcher selects nothing. A real matcher against a tool name needs
/// far fewer; a pattern that backtracks exponentially (`(a|a)+$`) is stopped
/// within a millisecond rather than stalling the tool call, where
/// oniguruma's own default (10 million) let it run for 70–100 ms.
const BACKTRACK_LIMIT: u32 = 100_000;

/// `pattern` compiled as a matcher regex, or `None` when it does not compile.
fn compile(pattern: &str) -> Option<onig::Regex> {
    onig::Regex::with_options(
        pattern,
        onig::RegexOptions::REGEX_OPTION_NONE,
        onig::Syntax::perl_ng(),
    )
    .ok()
}

/// Does `regex` match anywhere in `query`, within [`BACKTRACK_LIMIT`]?
fn search(regex: &onig::Regex, query: &str) -> bool {
    let mut param = onig::MatchParam::default();
    param.set_retry_limit_in_match(BACKTRACK_LIMIT);
    let options = onig::SearchOptions::SEARCH_OPTION_NONE;
    matches!(
        regex.search_with_param(query, 0, query.len(), options, None, param),
        Ok(Some(_))
    )
}

/// Does `matcher` select `query`?
///
/// `None` (the field absent), an empty string, and `*` all match everything.
/// A matcher that is meant as a regex but does not compile matches nothing —
/// [`invalid_regex`] is how a caller detects that case to warn about it.
#[must_use]
pub fn matches(matcher: Option<&str>, query: &str) -> bool {
    let Some(pattern) = wildcard_free(matcher) else {
        return true;
    };
    if is_fast_path(pattern) {
        // No trimming: the fast-path character class excludes whitespace, so
        // an alternative can never carry any. `"write | edit"` therefore is
        // *not* an alternation at all — it leaves the class and is compiled
        // as a regex, in both references and here.
        return pattern.split('|').any(|alternative| alternative == query);
    }
    compile(pattern).is_some_and(|regex| search(&regex, query))
}

/// Is `matcher` a regex that will not compile? Selection warns about these
/// rather than letting a typo silently disable a guard the user believes is
/// running.
#[must_use]
pub fn invalid_regex(matcher: Option<&str>) -> bool {
    wildcard_free(matcher)
        .is_some_and(|pattern| !is_fast_path(pattern) && compile(pattern).is_none())
}

/// Match a tool event by wire name, display alias, or the equivalent Bash
/// launcher spelling. The compatibility alias applies only to `powershell`,
/// not to its companions, and does not change the handler's shell dialect.
#[must_use]
pub(super) fn matches_tool(matcher: Option<&str>, tool: &str) -> bool {
    use crate::llm::tools::POWERSHELL_TOOL;
    matches(matcher, tool)
        || claude_code_alias(tool).is_some_and(|alias| matches(matcher, alias))
        || (tool == POWERSHELL_TOOL && (matches(matcher, "Bash") || matches(matcher, "bash")))
}

/// The Claude Code spelling of one of this app's tool names, so a config
/// written against the reference (`"matcher": "Bash"`, far and away the most
/// common hook config in the wild) selects the same tool here. Claude Code
/// itself normalizes legacy aliases on its matchers (`Task` → its agent
/// tool), which is the precedent: an alias is a *second exact name*, never a
/// prefix or case-folding rule. `Task` maps to our `agent` because both are
/// the subagent-launching tool.
#[must_use]
pub fn claude_code_alias(tool: &str) -> Option<&'static str> {
    match tool {
        "bash" => Some("Bash"),
        "read" => Some("Read"),
        "write" => Some("Write"),
        "edit" => Some("Edit"),
        "agent" => Some("Task"),
        "askuserquestion" => Some("AskUserQuestion"),
        "skill" => Some("Skill"),
        // No reference tool to borrow a spelling from: the name the cell
        // header shows is the one a user writes (docs/tools/bash-tools.md).
        crate::llm::tools::BASH_SEND_TOOL => Some(crate::llm::tools::BASH_SEND_DISPLAY),
        crate::llm::tools::BASH_WAIT_TOOL => Some(crate::llm::tools::BASH_WAIT_DISPLAY),
        crate::llm::tools::BASH_KILL_TOOL => Some(crate::llm::tools::BASH_KILL_DISPLAY),
        crate::llm::tools::BASH_LIST_TOOL => Some(crate::llm::tools::BASH_LIST_DISPLAY),
        crate::llm::tools::BASH_SESSION_TOOL_NAME => {
            Some(crate::llm::tools::BASH_SESSION_TOOL_DISPLAY)
        }
        crate::llm::tools::POWERSHELL_TOOL => Some(crate::llm::tools::POWERSHELL_DISPLAY),
        crate::llm::tools::POWERSHELL_WAIT_TOOL => Some(crate::llm::tools::POWERSHELL_WAIT_DISPLAY),
        crate::llm::tools::POWERSHELL_KILL_TOOL => Some(crate::llm::tools::POWERSHELL_KILL_DISPLAY),
        crate::llm::tools::POWERSHELL_LIST_TOOL => Some(crate::llm::tools::POWERSHELL_LIST_DISPLAY),
        // The agent companions the same way (docs/agents/agent-tools.md).
        crate::llm::tools::AGENT_SEND_TOOL => Some(crate::llm::tools::AGENT_SEND_DISPLAY),
        crate::llm::tools::AGENT_OUTPUT_TOOL => Some(crate::llm::tools::AGENT_OUTPUT_DISPLAY),
        crate::llm::tools::AGENT_KILL_TOOL => Some(crate::llm::tools::AGENT_KILL_DISPLAY),
        crate::llm::tools::AGENT_LIST_TOOL => Some(crate::llm::tools::AGENT_LIST_DISPLAY),
        // And the image tool (docs/tools/imagegen.md).
        crate::llm::imagegen::IMAGEGEN_TOOL_NAME => {
            Some(crate::llm::imagegen::IMAGEGEN_TOOL_DISPLAY)
        }
        _ => None,
    }
}

/// The pattern a matcher actually constrains with — `None` for the three
/// spellings of "match everything" (absent, empty, `*`), the pattern itself,
/// **untrimmed**, otherwise. The one definition [`matches`](fn@matches)
/// selects by, and what a hook's trust identity records
/// (`docs/config/config-review.md`): ` Bash` matches no tool where `Bash` fires on
/// every bash call, so the two must never read as one hook.
#[must_use]
pub fn constraint(matcher: Option<&str>) -> Option<&str> {
    matcher.filter(|pattern| !pattern.is_empty() && *pattern != "*")
}

/// [`constraint`] under the name the selection code reads it by.
fn wildcard_free(matcher: Option<&str>) -> Option<&str> {
    constraint(matcher)
}

/// The non-regex fast path's character class, verbatim from both references
/// (`/^[a-zA-Z0-9_|]+$/`): a plain name, or `|`-separated plain names.
fn is_fast_path(pattern: &str) -> bool {
    !pattern.is_empty()
        && pattern
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'|')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_absent_empty_or_star_matcher_matches_everything() {
        for matcher in [None, Some(""), Some("*")] {
            assert!(matches(matcher, "bash"), "{matcher:?} should match bash");
            assert!(matches(matcher, "anything"), "{matcher:?} matches all");
        }
    }

    #[test]
    fn a_constraint_is_the_pattern_untrimmed_or_none_for_every() {
        // What a hook's trust identity records: the three spellings of
        // "match everything" are no constraint, and any real pattern is
        // kept exactly — a space makes it a regex that selects other tools.
        for matcher in [None, Some(""), Some("*")] {
            assert_eq!(constraint(matcher), None, "{matcher:?}");
        }
        assert_eq!(constraint(Some("Bash")), Some("Bash"));
        assert_eq!(constraint(Some(" Bash")), Some(" Bash"));
        assert_eq!(constraint(Some(" ")), Some(" "));
        assert!(!matches(Some(" Bash"), "Bash"));
    }

    #[test]
    fn a_plain_name_matches_exactly_and_not_by_prefix() {
        assert!(matches(Some("bash"), "bash"));
        // The whole point of exact equality: a longer tool name is NOT caught.
        assert!(!matches(Some("bash"), "bashoutput"));
        assert!(!matches(Some("bash"), "ba"));
        assert!(!matches(Some("bash"), "write"));
    }

    #[test]
    fn pipe_alternation_matches_each_alternative_exactly() {
        let m = Some("write|edit");
        assert!(matches(m, "write"));
        assert!(matches(m, "edit"));
        assert!(!matches(m, "bash"));
        assert!(!matches(m, "writeedit"));
    }

    #[test]
    fn anything_outside_the_fast_path_class_compiles_as_a_regex() {
        // `^…$` is the common Claude Code spelling and must work.
        assert!(matches(Some("^bash$"), "bash"));
        assert!(!matches(Some("^bash$"), "xbash"));
        assert!(matches(Some("^(write|edit)$"), "write"));
        assert!(matches(Some("bash.*"), "bashoutput"));
    }

    #[test]
    fn a_matcher_with_a_space_is_a_regex_not_an_alternation() {
        // A space is outside the fast-path class, so this is a regex — and as
        // a regex it is an unanchored substring search.
        assert!(matches(Some("write edit"), "a write edit b"));
    }

    #[test]
    fn an_uncompilable_regex_matches_nothing_and_is_reported() {
        assert!(!matches(Some("["), "bash"));
        assert!(invalid_regex(Some("[")));
    }

    #[test]
    fn valid_patterns_are_never_reported_as_invalid() {
        for matcher in [None, Some(""), Some("*"), Some("bash"), Some("^bash$")] {
            assert!(!invalid_regex(matcher), "{matcher:?} is valid");
        }
    }

    #[test]
    fn a_lookaround_matcher_compiles_as_claude_codes_javascript_regexes_do() {
        // Claude Code tests a matcher with a JavaScript `RegExp`, which has
        // lookaround: "every tool but bash" is written this way there, and a
        // hooks file that works in the reference must not be skipped here.
        let all_but_bash = Some("^(?!bash$)");
        assert!(!invalid_regex(all_but_bash));
        assert!(matches(all_but_bash, "write"));
        assert!(!matches(all_but_bash, "bash"));
        assert!(matches(Some("(?<=mcp__)github"), "mcp__github__issue"));
    }

    #[test]
    fn the_perl_spellings_of_flags_and_classes_keep_their_meaning() {
        // `(?i)` folds case, `\w` `\d` `\s` are the usual classes, and `$`
        // anchors at the end of the name, as in both references.
        assert!(matches(Some("(?i)^BASH$"), "bash"));
        assert!(matches(Some(r"^mcp__\w+__\w+$"), "mcp__github__get_issue"));
        assert!(!matches(Some(r"^mcp__\w+__\w+$"), "mcp__github__get issue"));
        assert!(matches(Some(r"v\d"), "tool_v2"));
        assert!(!matches(Some(r"\s"), "bash"));
        assert!(matches(Some("^(write|edit)$"), "edit"));
        assert!(!matches(Some("^(write|edit)$"), "editor"));
    }

    #[test]
    fn a_runaway_backtracking_matcher_gives_up_rather_than_hangs() {
        // A nested quantifier that can never match backtracks exponentially
        // in the input's length; the search is capped, and a search that hits
        // the cap selects nothing rather than stalling the tool call.
        let runaway = Some("^(a|a)+$");
        assert!(!invalid_regex(runaway));
        assert!(!matches(runaway, &format!("{}!", "a".repeat(64))));
        assert!(matches(runaway, "aaaa"));
    }

    #[test]
    fn the_search_gives_up_at_a_hundred_thousand_backtracks_not_ten_million() {
        // The first alternative fails only after about four million
        // backtracks on twenty `a`s; under oniguruma's own cap the search
        // would go on to the second alternative and match. Ours gives up
        // first, and a search that gives up selects nothing.
        let slow_then_matching = Some("^(?:(a|a)+$|a+!)");
        assert!(!matches(
            slow_then_matching,
            &format!("{}!", "a".repeat(20))
        ));
        assert!(matches(slow_then_matching, "aaaa!"));
    }
}
