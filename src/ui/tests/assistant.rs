//! The assistant markdown renderer: fenced code, headings, lists, quotes
//! (`docs/rendering/markdown.md`).

use super::*;
use crate::ui::assistant::{
    assistant_lines, code_content_head_rows, code_content_rows, code_content_tail_rows,
};
use crate::ui::theme::{
    AI_BULLET, BULLET_WIDTH, CODE_TAB_WIDTH, LIST_NEST_WIDTH, THEMATIC_BREAK, ai_color,
    inline_code_color, menu_dim_color, menu_selected_color,
};

#[test]
fn assistant_inline_emphasis_styles_spans() {
    let lines = message_lines(Role::Assistant, "a **b** _i_ ~~s~~ `c`", 80);
    let spans: Vec<(String, Modifier, Option<Color>)> = lines
        .iter()
        .flat_map(|l| l.spans.iter())
        .map(|s| (s.content.to_string(), s.style.add_modifier, s.style.fg))
        .collect();
    assert!(
        spans
            .iter()
            .any(|(t, m, _)| t == "b" && m.contains(Modifier::BOLD))
    );
    assert!(
        spans
            .iter()
            .any(|(t, m, _)| t == "i" && m.contains(Modifier::ITALIC))
    );
    assert!(
        spans
            .iter()
            .any(|(t, m, _)| t == "s" && m.contains(Modifier::CROSSED_OUT))
    );
    assert!(
        spans
            .iter()
            .any(|(t, _, fg)| t == "c" && *fg == Some(inline_code_color()))
    );
    // No raw markers leak through.
    let joined: String = spans.iter().map(|(t, _, _)| t.as_str()).collect();
    assert!(!joined.contains("**") && !joined.contains("~~") && !joined.contains('`'));
}

#[test]
fn assistant_inline_link_shows_text_then_url() {
    let joined: String = message_lines(Role::Assistant, "see [docs](https://x.com) ok", 80)
        .iter()
        .flat_map(|l| l.spans.iter())
        .map(|s| s.content.to_string())
        .collect();
    assert!(joined.contains("docs"), "link text kept: {joined:?}");
    assert!(joined.contains("(https://x.com)"), "url shown: {joined:?}");
    assert!(
        !joined.contains("[docs]"),
        "raw link syntax gone: {joined:?}"
    );
}

#[test]
fn a_hard_wrapped_url_carries_its_whole_target_on_every_row() {
    // The reported bug (docs/rendering/links.md): in a narrow terminal the reply's URL
    // hard-breaks — `https://github.com/linuz` on one row, `tx.` on the next
    // — and clicking the first fragment opened the truncated URL. Every
    // rendered fragment must carry the FULL target through the whole
    // message pipeline (renderer, bullet/indent stamping, wrap).
    let url = "https://github.com/linuztx";
    let lines = message_lines(
        Role::Assistant,
        "created by linuztx · https://github.com/linuztx. That is the loop",
        26,
    );
    let fragments: Vec<(String, String)> = lines
        .iter()
        .flat_map(|l| l.spans.iter())
        .filter_map(|s| {
            crate::links::style_link(&s.style).map(|u| (s.content.to_string(), u.to_string()))
        })
        .collect();
    assert!(
        fragments.len() >= 2,
        "the URL hard-breaks across rows at width 26: {lines:?}"
    );
    for (_, target) in &fragments {
        assert_eq!(target, url, "every fragment opens the whole URL");
    }
    let rejoined: String = fragments.iter().map(|(t, _)| t.as_str()).collect();
    assert_eq!(rejoined, url, "the marked fragments are exactly the URL");
}

#[test]
fn a_wrapped_token_url_links_every_fragment_in_every_assistant_format() {
    // A synthetic token, never a real credential. The code/heading paths used
    // to bypass OSC 8, leaving only the terminal's first-row URL detection.
    let url = format!(
        "https://telemetry.example.test/?token={}",
        "0123456789abcdef".repeat(4)
    );
    for text in [
        format!("Dashboard:\n{url}"),
        format!("Dashboard:\n`{url}`"),
        format!("Dashboard:\n```text\n{url}\n```"),
        format!("Dashboard:\n```rust\nlet dashboard = \"{url}\";\n```"),
        format!("Dashboard:\n\n    {url}"),
        format!("## Dashboard {url}"),
        format!("- `{url}`"),
        format!("> `{url}`"),
        format!("| Dashboard |\n| --- |\n| `{url}` |"),
    ] {
        for width in [26, 80, 100] {
            let lines = message_lines(Role::Assistant, &text, width);
            let mut linked_rows = 0;
            let mut rejoined = String::new();
            let mut carrier = None;
            for line in &lines {
                let mut linked = false;
                for span in &line.spans {
                    if let Some(target) = crate::links::style_link(&span.style) {
                        assert_eq!(target.as_ref(), url, "full target: {text:?}");
                        if let Some(id) = carrier {
                            assert_eq!(span.style.underline_color, Some(id), "one hover group");
                        }
                        carrier = span.style.underline_color;
                        rejoined.push_str(&span.content);
                        linked = true;
                    }
                }
                linked_rows += usize::from(linked);
            }
            assert_eq!(
                rejoined, url,
                "every URL character links (w={width}): {text:?}"
            );
            assert!(
                linked_rows >= 2,
                "exercise a wrapped URL (w={width}): {text:?}"
            );
        }
    }
}

#[test]
fn quoted_code_urls_exclude_surrounding_syntax_and_keep_literal_punctuation() {
    let first = "https://one.example.test/?token=0123456789abcdef!";
    let second = "https://two.example.test/path?";
    for code in [
        format!("requests.get('{first}').json()"),
        format!("['{first}','{second}']"),
        format!("requests.get(\"{first}\").json()"),
        format!("[\"{first}\",\"{second}\"]"),
    ] {
        for text in [format!("`{code}`"), format!("```python\n{code}\n```")] {
            let rows = message_lines(Role::Assistant, &text, 26);
            let mut actual = Vec::<(String, String)>::new();
            for span in rows.iter().flat_map(|row| &row.spans) {
                if let Some(target) = crate::links::style_link(&span.style) {
                    if let Some((visible, previous)) = actual.last_mut()
                        && previous == target.as_ref()
                    {
                        visible.push_str(&span.content);
                    } else {
                        actual.push((span.content.to_string(), target.to_string()));
                    }
                }
            }
            let expected: Vec<_> = [first, second]
                .into_iter()
                .filter(|url| code.contains(url))
                .map(|url| (url.to_string(), url.to_string()))
                .collect();
            assert_eq!(actual, expected, "exact code URL targets: {text:?}");
        }
    }
}

#[test]
fn a_fenced_code_block_links_every_wrapped_url_line_separately() {
    let urls = (1..=12)
        .map(|n| {
            format!(
                "https://example.test/dashboard/{n}?token={:0>32}",
                n.to_string()
            )
        })
        .collect::<Vec<_>>();
    let text = format!("```text\n{}\n```", urls.join("\n"));
    let rows = message_lines(Role::Assistant, &text, 26);
    for url in &urls {
        let fragments: Vec<_> = rows
            .iter()
            .flat_map(|row| &row.spans)
            .filter_map(|span| {
                crate::links::style_link(&span.style)
                    .filter(|target| target.as_ref() == url)
                    .map(|_| span.content.as_ref())
            })
            .collect();
        assert_eq!(fragments.concat(), *url, "every character of {url} links");
        assert!(fragments.len() > 1, "the link wraps: {url}");
    }
    let linked: String = rows
        .iter()
        .flat_map(|row| &row.spans)
        .filter(|span| crate::links::style_link(&span.style).is_some())
        .map(|span| span.content.as_ref())
        .collect();
    assert_eq!(linked, urls.concat(), "no syntax leaks into targets");
}

#[test]
fn heading_combining_marks_survive_the_painted_buffer() {
    use ratatui::widgets::{Paragraph, Widget};

    for text in [
        "## \u{0301}Hello",
        "## \u{0301}Hello https://example.test/x",
    ] {
        let lines = message_lines(Role::Assistant, text, 26);
        let mut buffer = Buffer::empty(Rect::new(0, 0, 26, lines.len() as u16));
        Paragraph::new(lines).render(buffer.area, &mut buffer);
        assert_eq!(buffer[(4, 0)].symbol(), " \u{0301}", "{text:?}");
        assert!(buffer[(4, 0)].modifier.contains(Modifier::BOLD));
    }
}

// --- codex block layout: lists, quotes, block spacing (docs/rendering/markdown.md) ---

/// An assistant reply's rendered rows as plain strings.
fn rows(text: &str, width: u16) -> Vec<String> {
    message_lines(Role::Assistant, text, width)
        .iter()
        .map(plain)
        .collect()
}

#[test]
fn assistant_renders_bullet_and_ordered_lists() {
    // Every bullet renders codex's `•` whatever the source marker, ordered
    // items `N.`; a list of another type starts a new list, one blank line
    // apart (the old renderer echoed `- ` and kept the source indent).
    assert_eq!(
        rows("- first\n- second\n  - nested\n\n1. one\n2. two", 40),
        vec![
            "● • first",
            "  • second",
            "      • nested",
            "  ",
            "  1. one",
            "  2. two",
        ]
    );
    assert_eq!(rows("* star\n* star", 40), vec!["● • star", "  • star"]);
    assert_eq!(rows("+ plus", 40), vec!["● • plus"]);
}

#[test]
fn assistant_keeps_every_nesting_level_of_a_deep_list() {
    // Codex's geometry: four columns per level whatever the source indent,
    // so a third level (4+ spaces) still renders deeper than its parent.
    let expected = vec!["● • a", "      • b", "          • c", "              • d"];
    assert_eq!(rows("- a\n  - b\n    - c\n      - d", 60), expected);
    assert_eq!(
        rows("- a\n    - b\n        - c\n            - d", 60),
        expected,
        "four-space nesting lands on the same columns"
    );
}

#[test]
fn a_nested_item_after_a_blank_stays_a_list_not_indented_code() {
    // A loose list (blank between parent and children) nests at 4 spaces —
    // the indented-code rule must not swallow it, and a nested list hugs its
    // parent (no blank), as in codex. The ordered marker keeps its accent.
    let lines = message_lines(Role::Assistant, "- a\n\n    1. b", 60);
    let rendered: Vec<String> = lines.iter().map(plain).collect();
    assert_eq!(rendered, vec!["● • a", "      1. b"], "{rendered:?}");
    assert!(
        lines
            .iter()
            .flat_map(|l| l.spans.iter())
            .any(|s| s.content.as_ref() == "    1. "
                && s.style.fg == Some(crate::ui::theme::list_marker_color())),
        "the nested ordered marker keeps its list styling"
    );
}

#[test]
fn a_sub_list_indented_short_of_its_parents_text_still_nests() {
    // Models nest sub-bullets two spaces under `1. ` (two or three under
    // `10. `): short of the item's text column, so CommonMark — and codex —
    // flatten them into a separate list and break the numbering. Two columns
    // past the parent's marker is what the model meant: nest it.
    assert_eq!(
        rows(
            "1. **Step one**\n  - detail a\n  - detail b\n2. **Step two**\n  - detail c",
            40
        ),
        vec![
            "● 1. Step one",
            "      • detail a",
            "      • detail b",
            "  ",
            "  2. Step two",
            "      • detail c",
        ]
    );
    assert_eq!(
        rows(
            "9. Nine\n10. Ten\n   - sub of ten\n   - another\n11. Eleven",
            40
        ),
        vec![
            "● 9. Nine",
            "  10. Ten",
            "      • sub of ten",
            "      • another",
            "  ",
            "  11. Eleven",
        ]
    );
    assert_eq!(
        rows("9. Nine\n10. Ten\n  - two under ten\n11. Eleven", 40),
        vec![
            "● 9. Nine",
            "  10. Ten",
            "      • two under ten",
            "  ",
            "  11. Eleven",
        ]
    );
    // One column in is a sibling written sloppily, as CommonMark reads it:
    // nesting it would renumber the rest of the list.
    assert_eq!(
        rows("1. First\n 2. Second\n3. Third", 40),
        vec!["● 1. First", "  2. Second", "  3. Third"]
    );
    assert_eq!(
        rows("- parent\n - one space child\n- next", 40),
        vec!["● • parent", "  • one space child", "  • next"]
    );
}

#[test]
fn a_block_indented_short_of_an_items_text_stays_in_the_item() {
    // The same leniency for a fence, quote or heading opening between the
    // item's marker and its text — so `2. Run` stays item 2 of one list —
    // while a paragraph after a blank line must reach the text column.
    assert_eq!(
        rows("1. Install:\n  ```bash\n  npm i\n  ```\n2. Run", 40),
        vec!["● 1. Install:", "  ", "     npm i", "  ", "  2. Run"]
    );
    assert_eq!(
        rows("1. Item\n  > note\n2. Next", 40),
        vec!["● 1. Item", "     ▎ note", "  ", "  2. Next"]
    );
    // The fence's code lines lose exactly the indent the fence line did, so
    // the code keeps its own indentation.
    assert_eq!(
        rows(
            "1. Install:\n  ```py\n  def f():\n      return 1\n  ```",
            40
        ),
        vec!["● 1. Install:", "  ", "     def f():", "         return 1"]
    );
    // An open table's later lines continue it at the table's indent, pipe
    // or none — a delimiter or row needn't open a block of its own.
    assert_eq!(
        rows("1. Compare:\n  | A | B |\n  ---|---\n  1 | 2\n2. Done", 40),
        vec![
            "● 1. Compare:",
            "     ┌───┬───┐",
            "     │ A │ B │",
            "     ├───┼───┤",
            "     │ 1 │ 2 │",
            "     └───┴───┘",
            "  ",
            "  2. Done",
        ]
    );
    assert_eq!(
        rows("1. Item\n\n  para", 40),
        vec!["● 1. Item", "  ", "  para"],
        "a paragraph after a blank needs the text column"
    );
}

#[test]
fn ordered_lists_renumber_from_their_start_like_codex() {
    assert_eq!(
        rows("1. a\n1. b\n1. c", 40),
        vec!["● 1. a", "  2. b", "  3. c"]
    );
    assert_eq!(rows("3. a\n4. b", 40), vec!["● 3. a", "  4. b"]);
    assert_eq!(rows("1) a\n2) b", 40), vec!["● 1. a", "  2. b"]);
    // A list nested under a bullet sits four columns in, its numbers
    // right-aligned there; the parent item spans three rows, so a blank
    // separates it from its next sibling (codex's AfterMultiline spacing).
    assert_eq!(
        rows("- a\n  1. x\n  2. y\n- b", 40),
        vec!["● • a", "      1. x", "      2. y", "  ", "  • b"]
    );
}

#[test]
fn task_list_items_render_codex_checkboxes() {
    assert_eq!(
        rows("- [ ] todo\n- [x] done\n- [X] caps\n- plain", 40),
        vec!["● ☐ todo", "  ☑ done", "  ☑ caps", "  • plain"]
    );
    assert_eq!(rows("1. [x] shipped", 40), vec!["● 1. ☑ shipped"]);
    assert_eq!(
        rows("- [x]", 40),
        vec!["● • [x]"],
        "a box with nothing after it is literal, as codex leaves it"
    );
    // What follows a box is the item's text, never another block marker.
    assert_eq!(rows("- [x] 10)", 40), vec!["● ☑ 10)"]);
    assert_eq!(
        rows("- [ ] # not a heading", 40),
        vec!["● ☐ # not a heading"]
    );
}

#[test]
fn a_wrapped_item_is_set_apart_from_its_next_sibling() {
    // Codex's AfterMultiline spacing: an item that renders on more than one
    // row is followed by a blank before its next sibling; one-row items stay
    // tight, and a source blank between items is dropped (loose lists are
    // compacted).
    assert_eq!(
        rows(
            "1. This item wraps onto another visible rendered line\n2. Next item",
            26
        ),
        vec![
            "● 1. This item wraps onto",
            "     another visible",
            "     rendered line",
            "  ",
            "  2. Next item",
        ]
    );
    assert_eq!(
        rows("- a\n\n- b\n\n- c", 40),
        vec!["● • a", "  • b", "  • c"]
    );
}

#[test]
fn blocks_are_separated_by_exactly_one_blank_line() {
    // Codex puts one blank line between blocks whatever the source had: a
    // heading's next block, a paragraph's list, a fence after prose — and
    // runs of blank lines collapse to one. A soft break stays a line break.
    assert_eq!(
        rows("## Title\nText", 40),
        vec!["● ## Title", "  ", "  Text"]
    );
    assert_eq!(rows("### H\n- a", 40), vec!["● ### H", "  ", "  • a"]);
    assert_eq!(
        rows("Intro:\n- a\n- b", 40),
        vec!["● Intro:", "  ", "  • a", "  • b"]
    );
    assert_eq!(rows("a\n\n\n\nb", 40), vec!["● a", "  ", "  b"]);
    assert_eq!(rows("a\nb", 40), vec!["● a", "  b"]);
    assert_eq!(
        rows("Run:\n```sh\nls\n```\nDone.", 40),
        vec!["● Run:", "  ", "  ls", "  ", "  Done."]
    );
    assert_eq!(
        rows("- a\n## Next", 40),
        vec!["● • a", "  ", "  ## Next"],
        "a heading ends the list"
    );
}

#[test]
fn a_dash_rule_right_after_a_paragraph_renders_as_a_rule() {
    // `text\n---` is a setext underline in CommonMark, but in a model's reply
    // it is a separator that lost its blank line: render the rule rather than
    // leave `---` showing.
    assert_eq!(
        rows("Text\n---\nMore", 40),
        vec!["● Text", "  ", "  ———", "  ", "  More"]
    );
}

#[test]
fn text_under_a_list_item_hangs_under_its_text() {
    // Continuation lines — indented, or lazy (unindented, no blank before) —
    // belong to the item and hang under its text, like codex's soft break.
    assert_eq!(
        rows("- item\n  more text", 40),
        vec!["● • item", "    more text"]
    );
    assert_eq!(rows("- item\nlazy", 40), vec!["● • item", "    lazy"]);
    // A second paragraph in the item keeps its blank; the item now spans
    // three rows, so its sibling is set apart too.
    assert_eq!(
        rows("- a\n\n  para\n- b", 40),
        vec!["● • a", "  ", "    para", "  ", "  • b"]
    );
}

#[test]
fn an_indented_paragraph_in_a_list_is_prose_not_code() {
    // Four spaces under `1. ` after a blank is the item's next paragraph —
    // the old top-level indented-code rule rendered it as code.
    let lines = message_lines(Role::Assistant, "1. **Step**\n\n    Explanation here.", 40);
    let rendered: Vec<String> = lines.iter().map(plain).collect();
    assert_eq!(rendered, vec!["● 1. Step", "  ", "     Explanation here."]);
    let span = lines[2]
        .spans
        .iter()
        .find(|s| s.content.contains("Explanation"))
        .expect("the paragraph text");
    assert_eq!(span.style.fg, None, "prose, not the code style");
}

#[test]
fn a_fence_inside_a_list_item_renders_under_its_text() {
    // A fence nested four or more spaces deep (under a nested item) is still
    // a fence — the old renderer showed its backticks — and its code hangs
    // under the item's text.
    assert_eq!(
        rows("- a\n  - b\n\n    ```sh\n    ls\n    ```", 40),
        vec!["● • a", "      • b", "  ", "        ls"]
    );
    assert_eq!(
        rows(
            "1. Install:\n   ```bash\n   cargo install foo\n   ```\n2. Run",
            40
        ),
        vec![
            "● 1. Install:",
            "  ",
            "     cargo install foo",
            "  ",
            "  2. Run",
        ]
    );
}

#[test]
fn a_fence_strips_its_own_indent_from_its_code_lines() {
    // CommonMark: a fence indented N spaces takes up to N spaces off each
    // code line, so the code sits where the fence does — at the margin for
    // an indented fence on its own, at the item's text for one under a list
    // item (the code used to sit those N columns right of it).
    assert_eq!(
        rows("  ```python\n  def f():\n      return 1\n  ```", 40),
        vec!["● def f():", "      return 1"]
    );
    assert_eq!(
        rows(
            "- Install:\n    ```bash\n    npm install\n    ```\n- Next",
            40
        ),
        vec!["● • Install:", "  ", "    npm install", "  ", "  • Next"]
    );
    assert_eq!(
        rows("1. Build:\n    ```sh\n    cargo build\n    ```\n2. Run", 40),
        vec!["● 1. Build:", "  ", "     cargo build", "  ", "  2. Run"]
    );
    // A code line indented less than its fence keeps what it has.
    assert_eq!(rows("   ```\nflush\n   ```", 40), vec!["● flush"]);
}

#[test]
fn a_blockquote_draws_a_bar_down_its_left_edge() {
    // Claude Code's quote: a `▎` bar down the quote's left edge and one
    // column of padding, where codex shows the source's `>` — the one raw
    // marker the renderer still showed. The bar runs down every row the
    // quote takes, so it reads as one border: a wrapped row, the blank row
    // between two paragraphs, and a nested quote's own bar beside its
    // parent's, a lazy line in the nested quote included.
    assert_eq!(rows("> quoted text", 40), vec!["● ▎ quoted text"]);
    assert_eq!(
        rows("> a quote long enough to wrap onto rows", 20),
        vec!["● ▎ a quote long", "  ▎ enough to wrap", "  ▎ onto rows"]
    );
    assert_eq!(rows("> a\n>\n> b", 40), vec!["● ▎ a", "  ▎ ", "  ▎ b"]);
    assert_eq!(
        rows("> outer\n> > inner", 40),
        vec!["● ▎ outer", "  ▎ ", "  ▎ ▎ inner"]
    );
    assert_eq!(
        rows("> > nested\n> back out", 40),
        vec!["● ▎ ▎ nested", "  ▎ ▎ back out"],
        "a lazy line continues the nested quote's paragraph, both bars down it"
    );
}

#[test]
fn a_line_opens_only_so_many_quotes_and_items_one_inside_the_other() {
    // Each of them costs every row it holds a bar or an indent. A model stuck
    // on `>` had thousands of bars drawn on each row until memory ran out,
    // and one stuck on `1. ` asked for an indent no row can have. Either
    // closed the app.
    let deepest = " ".repeat(LIST_NEST_WIDTH * 31);
    for (marker, opened, prefix) in [
        (">", 32, "▎ ".repeat(32)),
        ("> ", 32, "▎ ".repeat(32)),
        ("- ", 32, format!("{deepest}• ")),
        ("1. ", 32, format!("{deepest}1. ")),
        ("> - ", 16, "▎ • ".repeat(16)),
    ] {
        let doc = format!("{}word", marker.repeat(1_000));
        let row = plain(&message_lines(Role::Assistant, &doc, 8_000)[0]);
        // What is past the last one that opens is the text it holds.
        let text = marker.repeat(1_000 - opened);
        assert_eq!(row, format!("● {prefix}{text}word"), "{marker:?}");
    }
}

#[test]
fn a_blockquote_wears_a_dim_bar_over_italic_text() {
    // The bar is structure, not content: it wears the `dim` role, as a
    // reply's table borders do, and the quote's words keep the reply's own
    // ink, set in italic — Claude Code's quote. Codex dressed the whole
    // quote in green, which this app keeps for how something ended
    // (`docs/architecture/tui-design.md`). Strong composes on the quote's
    // italic, inline code and links keep their colours, and a fence inside
    // the quote stays upright: code reads verbatim.
    use crate::app::Theme;
    use crate::ui::palette::{palette_of, with_theme};
    let reply = "> quoted **bold** `code` <https://x.com> text\n>\n\
                 > ```rust\n> let answer = 42;\n> ```";
    for theme in Theme::ALL {
        with_theme(theme, || {
            let palette = palette_of(theme);
            let lines = message_lines(Role::Assistant, reply, 60);
            assert_eq!(lines.len(), 3, "{theme:?}: {lines:?}");
            for line in &lines {
                let bar = line
                    .spans
                    .iter()
                    .find(|span| span.content.contains('▎'))
                    .unwrap_or_else(|| panic!("{theme:?}: every row is barred: {line:?}"));
                assert_eq!(bar.content, "▎ ", "{theme:?}: the bar is its own span");
                assert_eq!(bar.style.fg, Some(palette.dim), "{theme:?}: the bar is dim");
                assert_eq!(bar.style.bg, None, "{theme:?}: the bar has no ground");
            }
            let span = |text: &str| {
                lines
                    .iter()
                    .flat_map(|line| &line.spans)
                    .find(|span| span.content.contains(text))
                    .unwrap_or_else(|| panic!("{theme:?}: {text:?} in {lines:?}"))
                    .clone()
            };
            let quoted = span("quoted");
            assert!(
                quoted.style.add_modifier.contains(Modifier::ITALIC),
                "{theme:?}: the quoted text is italic: {quoted:?}"
            );
            assert_eq!(
                quoted.style.fg, None,
                "{theme:?}: the quoted text keeps the reply's own ink"
            );
            let bold = span("bold");
            assert!(
                bold.style
                    .add_modifier
                    .contains(Modifier::BOLD | Modifier::ITALIC),
                "{theme:?}: strong composes on the quote's italic: {bold:?}"
            );
            assert_eq!(bold.style.fg, None, "{theme:?}: and keeps its ink");
            assert_eq!(
                span("code").style.fg,
                Some(inline_code_color()),
                "{theme:?}: inline code keeps its colour"
            );
            assert_eq!(
                span("https://x.com").style.fg,
                Some(palette.link),
                "{theme:?}: a link keeps its colour"
            );
            let code = span("answer");
            assert!(
                !code.style.add_modifier.contains(Modifier::ITALIC),
                "{theme:?}: a fence in a quote stays upright: {code:?}"
            );
        });
    }
}

#[test]
fn emphasis_stands_upright_in_a_quote_and_an_italic_heading() {
    // A quote's text is italic, and so is an h3–h6 heading's, so emphasis in
    // either stands upright: italic added to italic would hide it among the
    // words around it. In plain text it slants as before.
    let modifier_of = |reply: &str, needle: &str| {
        let lines = message_lines(Role::Assistant, reply, 40);
        lines
            .iter()
            .flat_map(|line| &line.spans)
            .find(|span| span.content.contains(needle))
            .unwrap_or_else(|| panic!("{needle:?} in {lines:?}"))
            .style
            .add_modifier
    };
    assert!(
        modifier_of("the *stressed* word", "stressed").contains(Modifier::ITALIC),
        "plain text: emphasis slants"
    );
    assert!(
        modifier_of("> the *stressed* word", "the").contains(Modifier::ITALIC),
        "a quote's own words are italic"
    );
    assert!(
        !modifier_of("> the *stressed* word", "stressed").contains(Modifier::ITALIC),
        "a quote: emphasis stands upright"
    );
    assert!(
        !modifier_of("#### Run *first*", "first").contains(Modifier::ITALIC),
        "an h4: emphasis stands upright"
    );
    let h3 = modifier_of("### Run *first*", "first");
    assert!(
        h3.contains(Modifier::BOLD) && !h3.contains(Modifier::ITALIC),
        "an h3: emphasis stands upright and keeps the bold: {h3:?}"
    );
}

#[test]
fn blockquotes_hold_lists_headings_and_paragraphs() {
    // A quote's content is markdown too: `> - a` is a bullet inside the quote
    // (the old renderer showed `> - a`), a heading keeps its style, and a
    // blank `>` line separates paragraphs inside it.
    assert_eq!(rows("> - a\n> - b", 40), vec!["● ▎ • a", "  ▎ • b"]);
    assert_eq!(
        rows("> ## Note\n> body", 40),
        vec!["● ▎ ## Note", "  ▎ ", "  ▎ body"]
    );
    assert_eq!(rows("> q\n\nafter", 40), vec!["● ▎ q", "  ", "  after"]);
    assert_eq!(
        rows("> a\nlazy", 40),
        vec!["● ▎ a", "  ▎ lazy"],
        "a lazy line continues the quoted paragraph"
    );
    assert_eq!(
        rows("- item\n  > quoted", 40),
        vec!["● • item", "    ▎ quoted"],
        "a quote inside an item hangs under its text"
    );
}

#[test]
fn tabs_in_a_block_prefix_count_to_four_column_stops() {
    // A tab-indented sub-list nests like its space-indented twin — codex
    // reads tabs to CommonMark's four-column stops — instead of showing its
    // `-` as text.
    assert_eq!(
        rows("- parent\n\t- tab child\n- next", 40),
        vec!["● • parent", "      • tab child", "  ", "  • next"]
    );
    // A tab-indented fence stays in its item, and its code keeps the tabs
    // past the fence's own indent.
    assert_eq!(
        rows("- item\n\t```sh\n\tls\n\t\tindented\n\t```", 40),
        vec!["● • item", "  ", "    ls", "        indented"]
    );
    for (tabbed, spaced) in [
        (
            "1. Step\n\t- detail\n2. Next",
            "1. Step\n    - detail\n2. Next",
        ),
        ("> - a\n>\t- b", "> - a\n>   - b"),
        ("-\ttab after the marker", "- tab after the marker"),
        (
            "- item\n\n\tsecond para\n- next",
            "- item\n\n    second para\n- next",
        ),
        (
            "Text\n\n\tcode\tline\n\nafter",
            "Text\n\n    code\tline\n\nafter",
        ),
    ] {
        assert_eq!(rows(tabbed, 40), rows(spaced, 40), "{tabbed:?}");
    }
}

#[test]
fn a_tight_item_keeps_a_quote_heading_or_table_against_its_text() {
    // Codex sets a block apart when a paragraph *ends*, and an item's own
    // text in a tight list never ends one — so a quote, heading or table
    // right under it hugs it (codex's `blockquote_list_then_nested_blockquote`)
    // while code and rules still sit a blank row off. A blank line between
    // makes the item loose and the gap comes back.
    assert_eq!(
        rows("- item one\n  > quoted under it\n- item two", 40),
        vec![
            "● • item one",
            "    ▎ quoted under it",
            "  ",
            "  • item two"
        ]
    );
    assert_eq!(
        rows("> - parent\n>   > child", 40),
        vec!["● ▎ • parent", "  ▎   ▎ child"]
    );
    assert_eq!(
        rows("- item one\n  ### A heading inside\n- item two", 40),
        vec![
            "● • item one",
            "    ### A heading inside",
            "  ",
            "  • item two"
        ]
    );
    assert_eq!(
        rows(
            "1. Compare:\n   | A | B |\n   |---|---|\n   | 1 | 2 |\n2. Done",
            40
        ),
        vec![
            "● 1. Compare:",
            "     ┌───┬───┐",
            "     │ A │ B │",
            "     ├───┼───┤",
            "     │ 1 │ 2 │",
            "     └───┴───┘",
            "  ",
            "  2. Done",
        ]
    );
    assert_eq!(
        rows("- item\n\n  > quoted after a blank", 40),
        vec!["● • item", "  ", "    ▎ quoted after a blank"],
        "a blank line makes the item loose"
    );
    assert_eq!(
        rows("- a\n  - b\n  > after the nested list", 40),
        vec!["● • a", "      • b", "  ", "    ▎ after the nested list"],
        "only the item's own text hugs: a nested list ends a block"
    );
    assert_eq!(
        rows("- a\n  ---", 40),
        vec!["● • a", "  ", "    ———"],
        "a rule keeps its gap"
    );
}

// --- assistant markdown: fenced code blocks + headings (docs/rendering/markdown.md) ---

#[test]
fn assistant_prose_is_byte_identical_to_the_plain_path() {
    // Fence/heading-free assistant text must render exactly as before — the
    // markdown path is transparent to ordinary prose (regression guard).
    let text = "the quick brown fox jumps over the lazy dog and then more";
    let width = 20u16;
    let expected = wrap_text(text, width - BULLET_WIDTH);
    let got: Vec<String> = message_lines(Role::Assistant, text, width)
        .iter()
        .map(plain)
        .collect();
    assert_eq!(got.len(), expected.len());
    assert_eq!(got[0], format!("● {}", expected[0]));
    for (g, e) in got.iter().zip(expected.iter()).skip(1) {
        assert_eq!(g, &format!("  {e}"));
    }
}

#[test]
fn assistant_code_block_preserves_indentation() {
    // THE BUG: fenced code keeps its leading whitespace — not collapsed the
    // way prose word-wrap would.
    let src = "```py\ndef f():\n    return 1\n```";
    let joined: Vec<String> = message_lines(Role::Assistant, src, 80)
        .iter()
        .map(plain)
        .collect();
    assert!(
        joined.iter().any(|l| l.contains("    return 1")),
        "4-space indent kept: {joined:?}"
    );
    assert!(joined.iter().any(|l| l.contains("def f():")), "{joined:?}");
}

#[test]
fn assistant_code_hides_the_fences_and_the_language_label() {
    let joined: Vec<String> = message_lines(Role::Assistant, "```python\nx = 1\n```", 80)
        .iter()
        .map(plain)
        .collect();
    assert!(
        !joined.iter().any(|l| l.contains("```")),
        "fences hidden: {joined:?}"
    );
    assert!(
        !joined.iter().any(|l| l.contains("python")),
        "language label NOT shown: {joined:?}"
    );
    // The code itself still renders.
    assert!(
        joined.iter().any(|l| l.contains("x = 1")),
        "code shown: {joined:?}"
    );
}

#[test]
fn assistant_code_rows_have_no_gutter_and_use_the_code_colour() {
    let lines = message_lines(Role::Assistant, "```\nx=1\n```", 80);
    let code = lines
        .iter()
        .find(|l| plain(l).contains("x=1"))
        .expect("a code row");
    assert!(
        !plain(code).contains('▏'),
        "no gutter bar: {:?}",
        plain(code)
    );
    assert!(
        code.spans
            .iter()
            .any(|s| s.style.fg == highlight::plain_style(highlight::CodeTheme::default()).fg),
        "unhighlighted code text uses the plain (theme-default) code colour"
    );
}

#[test]
fn assistant_code_expands_tabs_so_indentation_survives() {
    // THE BUG: Go (and many langs) indent with TAB. A tab is zero display
    // width (unicode-width), so rendered verbatim it collapses and the code
    // loses all its indentation. Tabs must be expanded to spaces for display
    // (matching codex — a fixed CODE_TAB_WIDTH substitution, not tab stops).
    let src = "```go\nfunc main() {\n\tfmt.Println(\"hi\")\n\t\tnested()\n}\n```";
    let lines = message_lines(Role::Assistant, src, 80);
    let row = |needle: &str| -> String {
        plain(lines.iter().find(|l| plain(l).contains(needle)).unwrap())
    };
    let println = row("fmt.Println");
    assert!(!println.contains('\t'), "no raw tab survives: {println:?}");
    // The 2-col continuation indent, then one tab → CODE_TAB_WIDTH spaces.
    let one = "  ".to_string() + &" ".repeat(CODE_TAB_WIDTH);
    assert!(
        println.starts_with(&format!("{one}fmt.Println")),
        "one tab expands to {CODE_TAB_WIDTH} spaces of indent: {println:?}"
    );
    // Two tabs → twice the indent, so nesting reads as deeper.
    let nested = row("nested()");
    let two = "  ".to_string() + &" ".repeat(CODE_TAB_WIDTH * 2);
    assert!(
        nested.starts_with(&format!("{two}nested()")),
        "two tabs expand to {} spaces: {nested:?}",
        CODE_TAB_WIDTH * 2
    );
}

#[test]
fn assistant_headings_keep_the_hashes_and_style_per_level_like_codex() {
    // Codex keeps the `#` markers visible and styles the whole heading line
    // per level with text *modifiers only* (no foreground colour): h1
    // bold+underlined, h2 bold, h3 bold+italic, h4-6 italic. See
    // docs/rendering/markdown.md and codex-rs/tui/src/markdown_render.rs::start_heading.
    let h2 = message_lines(Role::Assistant, "## The Code", 80);
    assert_eq!(plain(&h2[0]), "● ## The Code", "hashes kept, not stripped");

    // The heading-text span carries the level's modifiers and no fg override.
    let style_of = |level: u8| {
        let src = format!("{} Heading", "#".repeat(level as usize));
        let lines = message_lines(Role::Assistant, &src, 80);
        lines[0]
            .spans
            .iter()
            .find(|s| s.content.contains("Heading"))
            .expect("heading text span")
            .style
    };
    for level in 1..=6u8 {
        assert_eq!(
            style_of(level).fg,
            None,
            "codex headings carry no colour (h{level})"
        );
    }
    let m = |level: u8| style_of(level).add_modifier;
    assert!(
        m(1).contains(Modifier::BOLD) && m(1).contains(Modifier::UNDERLINED),
        "h1 bold+underlined"
    );
    assert!(
        m(2).contains(Modifier::BOLD)
            && !m(2).contains(Modifier::ITALIC)
            && !m(2).contains(Modifier::UNDERLINED),
        "h2 bold only"
    );
    assert!(
        m(3).contains(Modifier::BOLD) && m(3).contains(Modifier::ITALIC),
        "h3 bold+italic"
    );
    assert!(
        m(4).contains(Modifier::ITALIC) && !m(4).contains(Modifier::BOLD),
        "h4 italic only"
    );
    assert!(
        m(6).contains(Modifier::ITALIC) && !m(6).contains(Modifier::BOLD),
        "h6 italic"
    );
}

#[test]
fn heading_inline_markdown_drops_its_markers_like_codex() {
    // Models wrap whole headings in emphasis (`## **Title**`). Codex parses
    // a heading's text as inline markdown, so the `**` is consumed and only
    // the `#`s stay — a heading that showed `## **Top 10…**` was the
    // reported bug. The level's dress still applies, composed with the
    // inline styles.
    let h2 = message_lines(Role::Assistant, "## **Top 10 PHP Frameworks in 2026**", 80);
    assert_eq!(plain(&h2[0]), "● ## Top 10 PHP Frameworks in 2026");

    let h3 = message_lines(Role::Assistant, "### **1. Laravel**", 80);
    assert_eq!(plain(&h3[0]), "● ### 1. Laravel");
    let laravel = h3[0]
        .spans
        .iter()
        .find(|s| s.content.contains("Laravel"))
        .expect("heading text span");
    assert!(
        laravel
            .style
            .add_modifier
            .contains(Modifier::BOLD | Modifier::ITALIC),
        "h3 keeps bold+italic under the consumed `**`"
    );

    let h4 = message_lines(Role::Assistant, "#### Run `cargo test` *first*", 80);
    assert_eq!(plain(&h4[0]), "● #### Run cargo test first");
    let code = h4[0]
        .spans
        .iter()
        .find(|s| s.content.contains("cargo"))
        .expect("code span");
    assert_eq!(
        code.style.fg,
        Some(inline_code_color()),
        "code keeps its colour"
    );
    assert!(
        code.style.add_modifier.contains(Modifier::ITALIC),
        "and the h4 dress"
    );
}

#[test]
fn assistant_thematic_break_renders_an_em_dash_rule_like_codex() {
    // `---`/`***`/`___` after a blank line render as codex's `———` (Event::Rule),
    // with the raw markers gone.
    for src in [
        "intro\n\n---\nmore",
        "intro\n\n***\nmore",
        "intro\n\n___\nmore",
    ] {
        let joined: Vec<String> = message_lines(Role::Assistant, src, 80)
            .iter()
            .map(plain)
            .collect();
        assert!(
            joined.iter().any(|l| l.contains(THEMATIC_BREAK)),
            "em-dash rule rendered for {src:?}: {joined:?}"
        );
        assert!(
            !joined
                .iter()
                .any(|l| l.contains("---") || l.contains("***") || l.contains("___")),
            "raw markers gone for {src:?}: {joined:?}"
        );
    }
}

#[test]
fn assistant_indented_code_renders_verbatim_like_codex() {
    // A 4-space-indented run after a blank is an indented code block: its
    // indentation is preserved (unlike prose, which collapses leading space).
    let joined: Vec<String> = message_lines(
        Role::Assistant,
        "intro\n\n    x = 1\n        deep()\nback",
        80,
    )
    .iter()
    .map(plain)
    .collect();
    assert!(
        joined.iter().any(|l| l.contains("    x = 1")),
        "4-space indent kept: {joined:?}"
    );
    assert!(
        joined.iter().any(|l| l.contains("        deep()")),
        "8-space indent kept: {joined:?}"
    );
}

#[test]
fn assistant_code_is_syntax_highlighted() {
    // We assert real, multi-colour highlighting without pinning the theme's
    // exact RGB (codex's own test style): each token class is coloured, and
    // the classes differ from one another and from plain prose.
    let lines = message_lines(
        Role::Assistant,
        "```python\ndef f():\n    x = \"hi\"  # note\n```",
        80,
    );
    let fg_of = |needle: &str| -> Option<Color> {
        lines
            .iter()
            .flat_map(|l| l.spans.iter())
            .find(|s| s.content.contains(needle))
            .and_then(|s| s.style.fg)
    };
    let kw = fg_of("def");
    let func = fg_of("f");
    let string = fg_of("\"hi\"");
    let comment = fg_of("# note");
    for (name, c) in [
        ("def", kw),
        ("f", func),
        ("\"hi\"", string),
        ("# note", comment),
    ] {
        assert!(c.is_some(), "{name} should be coloured");
    }
    assert_ne!(kw, string, "keyword and string differ");
    assert_ne!(string, comment, "string and comment differ");
    assert_ne!(kw, comment, "keyword and comment differ");
}

#[test]
fn code_fences_stay_literal_for_non_assistant_roles() {
    // A user pasting triple-backticks must not be markdown-processed.
    let joined: Vec<String> = message_lines(Role::User, "```\ncode\n```", 80)
        .iter()
        .map(plain)
        .collect();
    assert!(
        joined.iter().any(|l| l.contains("```")),
        "user fences stay literal: {joined:?}"
    );
}

#[test]
fn a_fence_only_reply_renders_a_lone_bullet_in_batch_and_streaming() {
    // With fences hidden and no language label, a reply that is *only* a code
    // fence renders to zero body rows — but the role bullet still needs a
    // home, and the batch and streaming paths must agree on it (else the strip
    // preview would diverge from a scrollback repaint).
    let full = "```";
    let width = 40;
    let expected: Vec<String> = message_lines(Role::Assistant, full, width)
        .iter()
        .map(plain)
        .collect();
    assert_eq!(
        expected,
        vec!["● ".to_string()],
        "batch: a lone bullet home"
    );

    let mut render = StreamRender::new();
    assert_eq!(
        render
            .preview(full, width, usize::MAX)
            .iter()
            .map(plain)
            .collect::<Vec<_>>(),
        vec!["● ".to_string()],
        "preview matches the batch bullet home"
    );
    let committed: Vec<String> = render.finish(full, width).iter().map(plain).collect();
    assert_eq!(committed, expected, "streamed finish matches batch");
}

#[test]
fn assistant_lines_trims_a_trailing_paragraph_break() {
    // A reply ending with a blank line (a model often emits "…\n\n" before a
    // tool call) must render no trailing blank rows: the caller adds exactly
    // one spacer, so trailing blanks would stack (the 3-newline bug).
    let with: Vec<String> = assistant_lines("Building it.\n\n", 80, AI_BULLET, ai_color())
        .iter()
        .map(plain)
        .collect();
    let without: Vec<String> = assistant_lines("Building it.", 80, AI_BULLET, ai_color())
        .iter()
        .map(plain)
        .collect();
    assert_eq!(with, without, "trailing blank rows are trimmed");
}

#[test]
fn assistant_lines_keeps_interior_blank_lines() {
    // Only *trailing* blanks are trimmed — a paragraph break in the middle
    // stays (it separates two paragraphs).
    let rows = assistant_lines("One.\n\nTwo.", 80, AI_BULLET, ai_color());
    assert_eq!(rows.len(), 3, "the interior blank is preserved");
    assert!(plain(&rows[0]).contains("One."));
    assert!(plain(&rows[1]).trim().is_empty(), "middle row is blank");
    assert!(plain(&rows[2]).contains("Two."));
}

#[test]
fn selecting_highlights_the_whole_row_in_one_consistent_colour() {
    // Two commands, the second highlighted. The selected row's marker, name
    // AND description share the highlight colour (consistency); the other
    // row shares the dim colour. The marker is the pickers' `→`, never the
    // composer's `❯`.
    let lines = command_menu_lines(&palette("/", 1), 60);
    let marker_fg = |l: &Line| l.spans[0].style.fg; // spans = [marker, name, pad, desc]
    let name_fg = |l: &Line| l.spans[1].style.fg;
    let desc_fg = |l: &Line| l.spans[3].style.fg;
    assert_eq!(
        marker_fg(&lines[1]),
        name_fg(&lines[1]),
        "selected marker matches its name colour"
    );
    assert_eq!(
        name_fg(&lines[1]),
        Some(menu_selected_color()),
        "selected name"
    );
    assert_eq!(
        desc_fg(&lines[1]),
        name_fg(&lines[1]),
        "selected name matches its description colour"
    );
    assert_eq!(
        name_fg(&lines[0]),
        Some(menu_dim_color()),
        "other name dimmed"
    );
    assert_eq!(
        desc_fg(&lines[0]),
        name_fg(&lines[0]),
        "unselected name matches its description colour"
    );
    for line in &lines {
        assert!(!plain(line).contains('❯'), "no caret: {:?}", plain(line));
    }
}

#[test]
fn a_code_labelled_link_marks_only_the_two_names() {
    // `` "[`the guide`](AGENTS.md)" `` shows `"the guide (AGENTS.md)"` — the
    // label keeps its inline-code colour, the shown target the link dress,
    // and the quotes and parens around them stay plain prose. Both names
    // carry the verbatim target; nothing else does, at every width, the
    // hard-breaking one included. (The report this came from had the file's
    // own name as the label; that link is written once now — the test
    // after this one.)
    let source = "\"[`the guide`](AGENTS.md)\"";
    for width in [8, 26, 80] {
        let lines = message_lines(Role::Assistant, source, width);
        let spans: Vec<_> = lines.iter().flat_map(|line| &line.spans).collect();
        let mut linked = String::new();
        let mut parens = String::new();
        for span in &spans {
            if let Some(target) = crate::links::style_link(&span.style) {
                assert_eq!(target.as_ref(), "AGENTS.md", "at width {width}");
                linked.push_str(&span.content);
            }
            if span.content.contains(['(', ')']) {
                parens.extend(span.content.chars().filter(|c| matches!(c, '(' | ')')));
                assert_eq!(span.style, Style::default(), "prose at {width}: {span:?}");
            }
        }
        let linked: String = linked.split_whitespace().collect();
        assert_eq!(linked, "theguideAGENTS.md", "both names link at {width}");
        assert_eq!(parens, "()", "exactly one pair of parens at {width}");
        // The label keeps its own inline-code dress — a hard break splits it
        // into fragments, so read the colour off the run, not one span.
        let labelled: String = spans
            .iter()
            .filter(|s| s.style.fg == Some(inline_code_color()))
            .flat_map(|s| s.content.split_whitespace())
            .collect();
        assert_eq!(labelled, "theguide", "the code label at {width}: {spans:?}");
    }
    // Wide enough not to hard-break, the row reads as it is written.
    let joined: String = message_lines(Role::Assistant, source, 80)
        .iter()
        .flat_map(|line| &line.spans)
        .map(|s| s.content.as_ref())
        .collect();
    assert!(
        joined.ends_with("\"the guide (AGENTS.md)\""),
        "the label, then its target: {joined:?}"
    );
}

#[test]
fn a_file_named_by_its_own_path_is_written_once() {
    // How a reply points at a file: `` [`src/ui/inline.rs`](src/ui/inline.rs) ``.
    // The path is the label and the target both, so it is written once — as
    // the link, every fragment of it opening the whole path however narrow
    // the row — where it used to read `src/ui/inline.rs (src/ui/inline.rs)`.
    let source = "The rule lives in [`src/ui/inline.rs`](src/ui/inline.rs), tested beside it.";
    for width in [9, 24, 80] {
        for display in [
            crate::links::TargetDisplay::Shown,
            crate::links::TargetDisplay::Hidden,
        ] {
            let lines = crate::links::with_target_display(display, || {
                message_lines(Role::Assistant, source, width)
            });
            let spans: Vec<_> = lines.iter().flat_map(|line| &line.spans).collect();
            let linked: String = spans
                .iter()
                .filter(|span| {
                    crate::links::style_link(&span.style).as_deref() == Some("src/ui/inline.rs")
                })
                .map(|span| span.content.as_ref())
                .collect();
            assert_eq!(linked, "src/ui/inline.rs", "at {width}, {display:?}");
            // A narrow row breaks the path; read it with the breaks out.
            let text: String = spans
                .iter()
                .flat_map(|span| span.content.split_whitespace())
                .collect();
            assert_eq!(
                text.matches("inline.rs").count(),
                1,
                "the path is on screen once at {width}, {display:?}: {text:?}"
            );
            assert!(!text.contains('('), "no parenthesis at {width}: {text:?}");
        }
    }
}

// --- Labelled links through the whole renderer (docs/rendering/links.md) ---

/// `source` as an assistant message where the terminal opens hyperlinks.
fn label_only_lines(source: &str, width: u16) -> Vec<Line<'static>> {
    crate::links::with_target_display(crate::links::TargetDisplay::Hidden, || {
        message_lines(Role::Assistant, source, width)
    })
}

#[test]
fn a_sourced_reply_shows_the_label_wherever_prose_is_rendered() {
    // One funnel renders a paragraph, a list item, a quote, a heading and a
    // table cell, so the label-only link is the same in all of them: the
    // address off the screen, the label in the link dress, the whole address
    // behind it.
    let url = "https://www.fide.com/geneva-to-host-fide-world-championship-match-2026/";
    for source in [
        format!("Source: [FIDE]({url})"),
        format!("- Source: [FIDE]({url})"),
        format!("1. Source: [FIDE]({url})"),
        format!("> Source: [FIDE]({url})"),
        format!("## Source: [FIDE]({url})"),
        format!("| Source |\n| --- |\n| [FIDE]({url}) |"),
    ] {
        for width in [24, 80] {
            let lines = label_only_lines(&source, width);
            let text: Vec<String> = lines.iter().map(plain).collect();
            assert!(
                !text.iter().any(|row| row.contains("https://")),
                "{source:?} at {width}: {text:?}"
            );
            let mut label = String::new();
            for span in lines.iter().flat_map(|line| &line.spans) {
                if let Some(target) = crate::links::style_link(&span.style) {
                    assert_eq!(target.as_ref(), url, "{source:?} at {width}");
                    assert_eq!(
                        span.style.fg,
                        Some(crate::ui::theme::link_url_color()),
                        "{source:?} at {width}: {span:?}"
                    );
                    assert!(
                        span.style.add_modifier.contains(Modifier::UNDERLINED),
                        "{source:?} at {width}: {span:?}"
                    );
                    label.push_str(&span.content);
                }
            }
            assert_eq!(label, "FIDE", "{source:?} at {width}: {text:?}");
        }
    }
}

#[test]
fn a_table_column_is_sized_to_the_label_not_the_hidden_address() {
    // A table sizes its columns from the rendered cells, so a column of
    // sources is as wide as its labels — the address that used to set the
    // width (and push the table into its stacked form) is no longer in it.
    let source = "| Name | Source |\n| --- | --- |\n| chess | [FIDE](https://www.fide.com/geneva-to-host-fide-world-championship-match-2026/) |";
    let widest = |lines: &[Line<'static>]| {
        lines
            .iter()
            .map(|line| crate::ui::wrap::cols(&plain(line)))
            .max()
            .unwrap_or(0)
    };
    let shown = message_lines(Role::Assistant, source, 120);
    let hidden = label_only_lines(source, 120);
    assert!(
        widest(&hidden) < widest(&shown),
        "the table narrows to its labels: {} vs {}",
        widest(&hidden),
        widest(&shown)
    );
    // Still a grid: every row of it is one width, the label cell padded out.
    let grid: Vec<String> = hidden
        .iter()
        .map(plain)
        .filter(|row| row.contains('│') || row.contains('─'))
        .collect();
    assert!(grid.len() >= 4, "a bordered table: {grid:?}");
    assert!(
        grid.iter()
            .all(|row| crate::ui::wrap::cols(row) == crate::ui::wrap::cols(&grid[0])),
        "{grid:?}"
    );
    assert!(
        grid.iter().any(|row| row.contains("│ FIDE")),
        "the label sits in its cell: {grid:?}"
    );
}

#[test]
fn a_heading_link_is_one_unbroken_run_across_its_words() {
    let url = "https://example.com/guide";
    let lines = label_only_lines(&format!("## See [the full guide]({url}) first"), 80);
    let runs: Vec<String> = lines
        .iter()
        .flat_map(|line| &line.spans)
        .filter(|span| crate::links::style_link(&span.style).is_some())
        .map(|span| span.content.to_string())
        .collect();
    assert_eq!(runs, ["the full guide"], "{lines:?}");
}

/// The texts the head and tail differentials wrap, each as one segment and
/// split into alternating styles every seven characters, so a cut can land
/// inside a segment: wide glyphs can end a row a column short, a combining
/// mark joins its base, and a control byte is not one column.
fn wrap_fixtures() -> Vec<(String, Vec<(String, Style)>)> {
    let red = Style::new().fg(Color::Red);
    let blue = Style::new().fg(Color::Blue);
    let texts = [
        String::new(),
        "short".to_string(),
        "{\"k\":1,\"v\":[1,2,3]},".repeat(40),
        "word ".repeat(50),
        "漢字かな".repeat(30),
        "e\u{301}x".repeat(60),
        format!("{}\t{}", "a".repeat(90), "b".repeat(90)),
        format!("{}\u{200b}{}", "c".repeat(72), "d".repeat(80)),
    ];
    let mut fixtures = Vec::new();
    for text in texts {
        let mut split: Vec<(String, Style)> = Vec::new();
        let mut run = String::new();
        for (i, ch) in text.chars().enumerate() {
            run.push(ch);
            if i % 7 == 6 {
                let style = if split.len().is_multiple_of(2) {
                    red
                } else {
                    blue
                };
                split.push((std::mem::take(&mut run), style));
            }
        }
        if !run.is_empty() {
            split.push((run, red));
        }
        fixtures.push((text.clone(), vec![(text.clone(), red)]));
        fixtures.push((text, split));
    }
    fixtures
}

/// What [`code_content_head_rows`] must answer: the whole line wrapped by
/// [`code_content_rows`], cut to its first `keep` rows, and whether any row
/// was cut away.
fn wrapped_then_cut(
    segments: &[(String, Style)],
    width: u16,
    keep: usize,
) -> (Vec<Vec<Span<'static>>>, bool) {
    let mut rows = code_content_rows(segments, width);
    let cut = rows.len() > keep;
    rows.truncate(keep);
    (rows, cut)
}

#[test]
fn a_code_lines_head_rows_are_the_first_rows_of_the_whole_wrap() {
    // The file peek cuts the line that runs past its tenth row
    // (docs/rendering/long-lines.md §8) by wrapping only the rows it shows: the greedy
    // break only ever looks back, so the head of the whole wrap is the wrap
    // of the head. The rows must be the whole wrap's first ones, styles and
    // all — a zero-width character after a full row stays on that row — and
    // the flag must say whether the line went on past them.
    for (text, segments) in wrap_fixtures() {
        for width in [1u16, 7, 72] {
            for keep in [0usize, 1, 3, 10, 10_000] {
                assert_eq!(
                    code_content_head_rows(&segments, width, keep),
                    wrapped_then_cut(&segments, width, keep),
                    "{text:?} at width {width}, keeping {keep}"
                );
            }
        }
    }
}

/// What [`code_content_tail_rows`] must answer: the whole line wrapped by
/// [`code_content_rows`], its head dropped down to the last `keep` rows, and
/// how many rows were dropped.
fn wrapped_then_dropped(
    segments: &[(String, Style)],
    width: u16,
    keep: usize,
) -> (Vec<Vec<Span<'static>>>, usize) {
    let mut rows = code_content_rows(segments, width);
    let dropped = rows.len().saturating_sub(keep);
    rows.drain(..dropped);
    (rows, dropped)
}

#[test]
fn a_code_lines_tail_rows_are_the_last_rows_of_the_whole_wrap() {
    // A streaming file keeps a long line's newest rows without wrapping its
    // head (docs/rendering/long-lines.md §7): printable ASCII skips the head by
    // arithmetic, anything else is wrapped whole. Either way the rows must be
    // exactly the whole wrap's last ones, styles and all.
    for (text, segments) in wrap_fixtures() {
        for width in [1u16, 7, 72] {
            for keep in [0usize, 1, 3, 10, 10_000] {
                assert_eq!(
                    code_content_tail_rows(&segments, width, keep),
                    wrapped_then_dropped(&segments, width, keep),
                    "{text:?} at width {width}, keeping {keep}"
                );
            }
        }
    }
}
