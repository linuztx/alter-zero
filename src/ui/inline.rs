//! Inline-span rendering: one markdown line's `**bold**`, `` `code` ``, links
//! and emphasis turned into styled [`Span`]s, and the word-wrap that keeps those
//! spans intact across a row boundary. See `docs/rendering/markdown.md`.

use std::borrow::Cow;

use crate::links;

use super::theme::*;
use super::wrap::cols;
use super::*;

/// Flatten a parsed inline tree ([`markdown::parse_inline`]) into styled text
/// segments under `base`. Strong and strike add a modifier, emphasis flips
/// the slant ([`emphasis`]), `code` adds a colour, an image its alt text; a
/// `[text](url)` link is [`link_spans`]' — its label alone where the
/// terminal opens hyperlinks, `text (url)` anywhere else. Nesting
/// composes styles. URLs — a link's target and every bare `http(s)://…` in
/// plain text — additionally carry the link **carrier** ([`links::linked`]),
/// so each wrapped fragment still opens the whole target at the paint
/// boundary (`docs/rendering/links.md`). Code URLs carry targets too, without changing
/// their literal text or code styling.
pub(super) fn inline_spans(nodes: &[markdown::Inline], base: Style) -> Vec<(String, Style)> {
    let mut out = Vec::new();
    for node in nodes {
        match node {
            markdown::Inline::Text(t) => autolink_text(t, base, &mut out),
            markdown::Inline::Bold(inner) => {
                out.extend(inline_spans(inner, base.add_modifier(Modifier::BOLD)));
            }
            markdown::Inline::Italic(inner) => {
                out.extend(inline_spans(inner, emphasis(base)));
            }
            markdown::Inline::Strike(inner) => {
                out.extend(inline_spans(
                    inner,
                    base.add_modifier(Modifier::CROSSED_OUT),
                ));
            }
            markdown::Inline::Code(c) => {
                out.extend(linkify_code_segments(vec![(
                    c.clone(),
                    base.fg(inline_code_color()),
                )]));
            }
            markdown::Inline::Link { text, url } => link_spans(text, url, base, &mut out),
            markdown::Inline::Image { alt } => out.push((alt.clone(), base)),
            markdown::Inline::Url { text, target } => {
                // An autolink shows its bare URL (the `<>` dropped) in the
                // link dress, carrying its target like a bare URL in prose.
                out.push((text.clone(), links::linked(link_dress(base), target)));
            }
        }
    }
    out
}

/// Emphasis over `base`: italic, or upright where `base` is already italic (a
/// reply's quote, an h3–h6 heading), as LaTeX's `\emph` sets it, since italic
/// added to italic would hide the stress among the words around it. Only the
/// slant flips; every other modifier stays.
fn emphasis(base: Style) -> Style {
    if base.add_modifier.contains(Modifier::ITALIC) {
        base.remove_modifier(Modifier::ITALIC)
    } else {
        base.add_modifier(Modifier::ITALIC)
    }
}

/// The link dress over `style`: the link colour, underlined — what a bare
/// URL, a shown target and a label standing in for its target all wear.
fn link_dress(style: Style) -> Style {
    style
        .fg(link_url_color())
        .add_modifier(Modifier::UNDERLINED)
}

/// Append a `[text](url)` link's segments under `base` (`docs/rendering/links.md`
/// *Labelled links*), in one of two presentations:
///
/// - **The label alone** ([`hides_target`]): every run of it in the link
///   dress over whatever emphasis it carries, the target behind it as the
///   hyperlink — `Source: FIDE`, not `Source: FIDE (https://www.fide.com/…)`.
/// - **`text (url)`** everywhere else: the label in its own dress, then the
///   target in the link dress between parentheses. The parens are decoration
///   this renderer adds, not link text — they take neither the dress nor the
///   carrier, so what the eye reads as the link is exactly what a click opens
///   (`docs/rendering/links.md` *The decoration parens*).
///
/// Three links read the same in both, since the target after the label would
/// add nothing: one with **no label to see** — empty, or only spaces and
/// characters that never reach the screen ([`is_seen`]) — is its target, in
/// the link dress; one whose label
/// **is** its target ([`is_own_target`]) is written once, as the link; and
/// one with **no target** is its label, as the prose it then is.
///
/// Either way every run carries the target, stamped from one
/// [`links::Carrier`] rather than interned again per run.
fn link_spans(text: &[markdown::Inline], url: &str, base: Style, out: &mut Vec<(String, Style)>) {
    let label = inline_spans(text, base);
    if url.trim().is_empty() {
        // Nothing to open and nothing to show after the label.
        out.extend(label);
        return;
    }
    let carrier = links::carrier(url);
    let mark = |style: Style| carrier.map_or(style, |carrier| carrier.stamp(style));
    if !shows_text(&label) {
        out.push((url.to_string(), mark(link_dress(base))));
        return;
    }
    if hides_target(&label, url, carrier) {
        out.extend(label.into_iter().map(|(t, s)| (t, mark(link_dress(s)))));
        return;
    }
    if is_own_target(&label, url) {
        // The target is the label: it is the link, however it was written.
        out.extend(label.into_iter().map(|(t, s)| (t, mark(link_dress(s)))));
        return;
    }
    out.extend(label.into_iter().map(|(t, s)| (t, mark(s))));
    out.push((" (".to_string(), base));
    out.push((url.to_string(), mark(link_dress(base))));
    out.push((")".to_string(), base));
}

/// Whether a rendered link `label` puts anything on screen to read: a
/// character that is no space and reaches the screen ([`is_seen`]). A link
/// whose label shows nothing is its target instead ([`link_spans`]).
fn shows_text(label: &[(String, Style)]) -> bool {
    label
        .iter()
        .any(|(text, _)| text.chars().any(|c| !c.is_whitespace() && is_seen(c)))
}

/// `text` — the inline source of a line still streaming — as the strip
/// previews it while a link's destination is still arriving
/// ([`markdown::forming_link`]; `docs/rendering/links.md` *A link still
/// forming*), where its raw source would show the target streaming in:
///
/// - a link is closed on an empty destination, so it reads as its label
///   alone, the link with no target it is so far: `see [the docs](https://exa`
///   previews as `see the docs`;
/// - a link whose label **shows nothing** ([`shows_text`]) finishes as its
///   target, so it previews as its address so far instead, written as the
///   plain text it is: a web address wears the link dress as soon as it
///   reads as one, like a bare URL still forming, and nothing is behind it
///   until its `)` lands;
/// - an image is its alt text alone, all it ever shows.
///
/// Each is what the finished link shows, never wider, so what the strip
/// shows only grows when the `)` lands. Anything else comes back untouched.
pub(super) fn preview_forming_link(text: &str) -> Cow<'_, str> {
    let Some(link) = markdown::forming_link(text) else {
        return Cow::Borrowed(text);
    };
    let mut preview = format!("{})", link.head);
    if !link.image
        && !shows_text(&inline_spans(
            &markdown::parse_inline(link.label),
            Style::default(),
        ))
    {
        preview.push_str(&literal(&link.destination()));
    }
    Cow::Owned(preview)
}

/// `text` — the inline source of a line still streaming — as the strip
/// previews it: a link whose destination is still arriving as the link it is
/// so far ([`preview_forming_link`]), then every marker still open closed
/// where the text stands ([`markdown::close_open_markers`]). Both show only
/// what the finished line will, so each character lands where it stays.
pub(super) fn preview_growing(text: &str) -> Cow<'_, str> {
    match preview_forming_link(text) {
        Cow::Borrowed(text) => markdown::close_open_markers(text),
        Cow::Owned(linked) => Cow::Owned(markdown::close_open_markers(&linked).into_owned()),
    }
}

/// [`preview_growing`] for a table row still streaming: only its last cell,
/// the one no `|` has closed yet, can hold a destination still arriving or a
/// marker still open ([`markdown::split_last_cell`]).
pub(super) fn preview_growing_in_row(row: &str) -> Cow<'_, str> {
    let (before, cell) = markdown::split_last_cell(row);
    match preview_growing(cell) {
        Cow::Borrowed(kept) if kept.len() == cell.len() => Cow::Borrowed(row),
        previewed => Cow::Owned(format!("{before}{previewed}")),
    }
}

/// `text` with every ASCII punctuation character backslash-escaped, so
/// [`markdown::parse_inline`] — and a table's cell split before it — reads
/// it back as the one run of plain text it is, with no emphasis, code,
/// link, entity or cell boundary opening inside it.
fn literal(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    for c in text.chars() {
        if c.is_ascii_punctuation() {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Whether a link's target goes behind its `label` — one with something in
/// it to click — rather than after it. Only where the session's terminal
/// opens hyperlinks ([`links::TargetDisplay::Hidden`]), and then only when
/// all of these hold — each the case where hiding it would cost the reader
/// something:
///
/// - the link is **marked** (`carrier`): with no hyperlink behind the label
///   a hidden address is one nobody can reach;
/// - the target is a **web address** (`http://`/`https://`, whole): a path,
///   an anchor or another scheme is the information itself, and nothing here
///   can promise that clicking one opens anything;
/// - the target is one a hyperlink **can carry**
///   ([`links::HYPERLINK_URI_MAX_BYTES`]): a terminal that drops an
///   over-long hyperlink would leave the label with nothing behind it;
/// - the label does not **show another address** ([`shows_another_address`]):
///   a hidden target is taken on trust, and a label reading
///   `https://bank.example` over a link to somewhere else is the one place
///   that trust is abused.
pub(super) fn hides_target(
    label: &[(String, Style)],
    url: &str,
    carrier: Option<links::Carrier>,
) -> bool {
    links::target_display() == links::TargetDisplay::Hidden
        && carrier.is_some()
        && links::is_whole_url(url)
        && links::osc8_uri_len(url) <= links::HYPERLINK_URI_MAX_BYTES
        && !shows_another_address(label, url)
}

/// Whether `label` spells an address that is not `url`. Read two ways, since
/// either alone can be written around:
///
/// - off the label's text **as the reader sees it** — its runs joined into
///   one string, with every character that never reaches the screen left
///   out ([`is_seen`]). A label can spell `https://bank.example` with the
///   scheme split by emphasis or a code span, in an image's alt text, or
///   around a zero-width space or a control character: no single run holds
///   an address then, and on screen the label reads as one all the same;
/// - off the **carriers** its runs already wear — an autolinked address
///   (`<me@bank.example>`, a `mailto:`) is no `http(s)://` text to find, but
///   it was marked with its own target as the label rendered.
fn shows_another_address(label: &[(String, Style)], url: &str) -> bool {
    // An address needs the `:` of its scheme, and most labels have none:
    // those are told apart before any text is put together.
    let spelled = label.iter().any(|(text, _)| text.contains(':')) && {
        let seen: String = label
            .iter()
            .flat_map(|(text, _)| text.chars())
            .filter(|c| is_seen(*c))
            .collect();
        links::find_urls(&seen)
            .into_iter()
            .any(|address| !same_page(&seen[address], url))
    };
    spelled
        || label
            .iter()
            .any(|(_, style)| links::style_link(style).is_some_and(|shown| !same_page(&shown, url)))
}

/// Whether `c` reaches the screen as something to read: it takes a column,
/// and it is no control character — a terminal acts on one or drops it, and
/// draws neither. What a label is judged by is what its reader is shown.
fn is_seen(c: char) -> bool {
    matches!(c, ' '..='~') || (!c.is_control() && cols(c.encode_utf8(&mut [0; 4])) > 0)
}

/// Whether `label` is, whole, the target it links to, so that the target
/// written after it would be the same text a second time —
/// `` [`src/links.rs`](src/links.rs) `` printing `src/links.rs (src/links.rs)`.
/// Three ways to be it, each losing nothing by being written once:
///
/// - **character for character**, whatever the target is — a path, an
///   anchor, any scheme;
/// - a **web address** that is the same page as its target
///   ([`same_page`]: a closing `/` and the case of the scheme and host
///   aside);
/// - a **mail address** linked under its own `mailto:`.
///
/// Letter case counts everywhere else — `agents.md` is another file than
/// `AGENTS.md` where case does — and a label that only *holds* its target
/// (`see https://x.com now`) is a label.
fn is_own_target(label: &[(String, Style)], url: &str) -> bool {
    // Most labels are told apart by their length alone, before any text is
    // put together: the two differ by a closing `/` or by the `mailto:`.
    let len: usize = label.iter().map(|(text, _)| text.len()).sum();
    let mail = mail_address(url);
    if len.abs_diff(url.len()) > 1 && mail.is_none_or(|address| address.len() != len) {
        return false;
    }
    let text: String = label.iter().map(|(text, _)| text.as_str()).collect();
    text == url || (links::is_whole_url(url) && same_page(&text, url)) || mail == Some(&text)
}

/// The address a `mailto:` target names — the scheme in any case, as a URL's
/// is — or `None` for any other target.
fn mail_address(url: &str) -> Option<&str> {
    const SCHEME: &str = "mailto:";
    let (scheme, address) = url.split_at_checked(SCHEME.len())?;
    scheme.eq_ignore_ascii_case(SCHEME).then_some(address)
}

/// Whether two addresses are one page as written, compared the way
/// addresses are: a closing `/` given or taken (`https://x.com` over a link
/// to `https://x.com/`), the scheme and host without their case
/// (`https://GitHub.com/x` is `https://github.com/x`), and everything after
/// the host exactly — a path's case is the server's to read, so
/// `https://bit.ly/AbCd` and `https://bit.ly/aBcD` are two pages.
fn same_page(a: &str, b: &str) -> bool {
    let (a, b) = (a.trim_end_matches('/'), b.trim_end_matches('/'));
    let host = host_end(a);
    host == host_end(b) && a[..host].eq_ignore_ascii_case(&b[..host]) && a[host..] == b[host..]
}

/// Where the scheme and host of a web address end: at the first `/`, `?` or
/// `#` past its `://`, else at its end. `0` for a text with no `://` — a
/// path, a `mailto:` — which has no part to read without case.
fn host_end(address: &str) -> usize {
    let Some(scheme) = address.find("://") else {
        return 0;
    };
    let start = scheme + "://".len();
    address[start..]
        .find(['/', '?', '#'])
        .map_or(address.len(), |end| start + end)
}

/// Append a plain-text node's segments under `base`, autolinking bare URLs
/// (`docs/rendering/links.md`): each detected URL takes the markdown-target dress —
/// [`link_url_color`] + underline, a URL is a URL — plus the carrier that
/// keeps every wrapped fragment opening the whole target (on a line still
/// streaming, a URL still forming only once it was interned — *A URL still
/// forming*); the prose around it is untouched.
fn autolink_text(text: &str, base: Style, out: &mut Vec<(String, Style)>) {
    let mut at = 0;
    for range in links::find_urls(text) {
        if range.start > at {
            out.push((text[at..range.start].to_string(), base));
        }
        let style = links::linked_detected(link_dress(base), text, range.clone());
        out.push((text[range.clone()].to_string(), style));
        at = range.end;
    }
    if at < text.len() {
        out.push((text[at..].to_string(), base));
    }
}

/// Mark literal code URLs, respecting quote boundaries and preserving trailing
/// punctuation when the literal itself establishes the URL's extent.
pub(super) fn linkify_code_segments(segments: Vec<(String, Style)>) -> Vec<(String, Style)> {
    linkify_with(segments, links::find_code_urls)
}

/// Intersect source URL ranges with **unwrapped**, already-styled runs without
/// changing their bytes or dress, independent of the detector's prose/code
/// boundary rules. Detection sees the whole line, not individual
/// syntax-highlighted segments: a highlighter can split a URL at `://`,
/// punctuation, or query parameters. Every intersecting piece carries the full
/// target before a wrapper breaks it into display rows. Segments must belong to
/// one source line; separate lines are never joined.
fn linkify_with(
    segments: Vec<(String, Style)>,
    detect: fn(&str) -> Vec<std::ops::Range<usize>>,
) -> Vec<(String, Style)> {
    let text: String = segments.iter().map(|(text, _)| text.as_str()).collect();
    let ranges = detect(&text);
    if ranges.is_empty() {
        return segments;
    }
    let mut ranges = ranges.into_iter().peekable();
    let mut out = Vec::with_capacity(segments.len());
    let mut offset = 0;
    for (content, style) in segments {
        if content.is_empty() {
            out.push((content, style));
            continue;
        }
        let end = offset + content.len();
        let mut at = offset;
        while let Some(range) = ranges.peek() {
            if range.start >= end {
                break;
            }
            let start = range.start.max(at);
            if at < start {
                out.push((text[at..start].to_string(), style));
            }
            let stop = range.end.min(end);
            out.push((
                text[start..stop].to_string(),
                links::linked_detected(style, &text, range.clone()),
            ));
            at = stop;
            if range.end <= end {
                ranges.next();
            } else {
                break;
            }
        }
        if at < end {
            out.push((text[at..end].to_string(), style));
        }
        offset = end;
    }
    out
}

/// Word-wrap styled inline `segments` to `width` columns, preserving each run's
/// style across wraps — the span-aware counterpart of [`wrap_text`]. Words (runs
/// of non-whitespace, which may span several styled pieces, e.g. `un**bold**`)
/// stay intact where they fit; a word wider than `width` hard-breaks on grapheme
/// boundaries; whitespace collapses to single spaces between words — plain
/// ones, except between two words of one link, where the space is the link's
/// ([`Word::joiner`]). An empty line yields one empty row (matching
/// [`wrap_text`]).
pub(super) fn wrap_inline(segments: &[(String, Style)], width: u16) -> Vec<Vec<Span<'static>>> {
    wrap_inline_hanging(segments, width, width)
}

/// [`wrap_inline`] with a **hanging indent**: the first row is wrapped to
/// `first` columns — the room left beside a lead the caller prints on that row
/// (a tool header's `● {name}`) — and every continuation row to `rest`, the
/// room left beside the indent they are printed at. Equal widths are exactly
/// [`wrap_inline`]. See [`tool_header_lines`](super::tool::tool_header_lines).
pub(super) fn wrap_inline_hanging(
    segments: &[(String, Style)],
    first: u16,
    rest: u16,
) -> Vec<Vec<Span<'static>>> {
    let words = tokenize_words(segments);
    let to_spans = |rows: Vec<Vec<(String, Style)>>| -> Vec<Vec<Span<'static>>> {
        rows.into_iter()
            .map(|r| r.into_iter().map(|(t, s)| Span::styled(t, s)).collect())
            .collect()
    };
    if first == 0 || rest == 0 {
        // No wrapping: one row, words rejoined by single spaces.
        let mut row: Vec<(String, Style)> = Vec::new();
        for (i, word) in words.iter().enumerate() {
            if i > 0 {
                push_piece(&mut row, " ", word.joiner);
            }
            for (t, s) in &word.pieces {
                push_piece(&mut row, t, *s);
            }
        }
        return to_spans(vec![row]);
    }
    let (first, rest) = (first as usize, rest as usize);
    let mut rows: Vec<Vec<(String, Style)>> = Vec::new();
    let mut row: Vec<(String, Style)> = Vec::new();
    let mut row_w = 0usize;
    for word in &words {
        // The row being filled is the first one until one has been pushed.
        let width = if rows.is_empty() { first } else { rest };
        let ww: usize = word.pieces.iter().map(|(t, _)| cols(t)).sum();
        if ww > width {
            // A word too wide for any line: hard-break it grapheme by grapheme.
            if row_w > 0 {
                rows.push(std::mem::take(&mut row));
                row_w = 0;
            }
            for (t, s) in &word.pieces {
                for g in t.graphemes(true) {
                    let gw = cols(g);
                    // Re-read the budget per grapheme: the break may have just
                    // left the (possibly narrower) first row.
                    let width = if rows.is_empty() { first } else { rest };
                    if row_w > 0 && row_w + gw > width {
                        rows.push(std::mem::take(&mut row));
                        row_w = 0;
                    }
                    push_piece(&mut row, g, *s);
                    row_w += gw;
                }
            }
            continue;
        }
        let needed = if row_w == 0 { ww } else { row_w + 1 + ww };
        if needed > width {
            rows.push(std::mem::take(&mut row));
            row_w = 0;
        } else if row_w > 0 {
            push_piece(&mut row, " ", word.joiner);
            row_w += 1;
        }
        for (t, s) in &word.pieces {
            push_piece(&mut row, t, *s);
        }
        row_w += ww;
    }
    if !row.is_empty() || rows.is_empty() {
        rows.push(row);
    }
    to_spans(rows)
}

/// One word of a line being wrapped ([`tokenize_words`]).
pub(super) struct Word {
    /// The word's styled pieces — a run of non-whitespace that may cross
    /// piece and style boundaries (`un**bold**`).
    pub(super) pieces: Vec<(String, Style)>,
    /// The style of the single space [`wrap_inline`] puts between this word
    /// and the one before it when the two share a row: the default, except
    /// between two words of **one link** ([`Gap`]), where it is the style
    /// the link wrote its own space in — so a label of several words is
    /// underlined across its spaces and painted as one hyperlink, rather
    /// than a link per word with holes between them (`docs/rendering/links.md`).
    pub(super) joiner: Style,
}

/// The whitespace between two words, as far as a link is concerned.
#[derive(Clone, Copy)]
enum Gap {
    /// No whitespace seen since the last word.
    Closed,
    /// All of it so far was written inside one link, in this style.
    Linked(Style),
    /// Some of it was written outside a link, or it runs from one link into
    /// another: a plain space.
    Plain,
}

impl Gap {
    /// The gap after more whitespace written in `style`.
    fn widened(self, style: Style) -> Self {
        let link = style
            .underline_color
            .filter(|&carrier| links::carrier_id(carrier).is_some());
        match (self, link) {
            (Self::Closed, Some(_)) => Self::Linked(style),
            (Self::Linked(first), Some(_)) if first.underline_color == link => Self::Linked(style),
            _ => Self::Plain,
        }
    }

    /// The style of the space this gap becomes between a word ending in a
    /// piece styled `before` and one opening in `after`: the link's own,
    /// when the gap and both of its neighbours belong to the same link.
    fn joiner(self, before: Option<Style>, after: Style) -> Style {
        match self {
            Self::Linked(style)
                if before.is_some_and(|before| before.underline_color == style.underline_color)
                    && after.underline_color == style.underline_color =>
            {
                style
            }
            _ => Style::default(),
        }
    }
}

/// Split styled `segments` into [`Word`]s — each a run of non-whitespace
/// pieces that may cross piece/style boundaries — dropping the whitespace
/// between them, which [`wrap_inline`] puts back as one space in the word's
/// [`joiner`](Word::joiner) style.
///
/// Every wrapped row of every reply, table cell and tool header starts here,
/// so it takes each run of a segment as one slice — a word's text is copied
/// once, not pushed a character at a time — and follows a link's spaces only
/// on a line that has a link in it at all.
pub(super) fn tokenize_words(segments: &[(String, Style)]) -> Vec<Word> {
    let linked = segments
        .iter()
        .any(|(_, style)| style.underline_color.is_some());
    let mut words: Vec<Word> = Vec::new();
    let mut word: Vec<(String, Style)> = Vec::new();
    let mut joiner = Style::default();
    let mut gap = Gap::Closed;
    for (text, style) in segments {
        let mut rest = text.as_str();
        loop {
            let run = rest.trim_start();
            if run.len() != rest.len() {
                // Whitespace ends the word in progress, wherever it began.
                if !word.is_empty() {
                    words.push(Word {
                        pieces: std::mem::take(&mut word),
                        joiner,
                    });
                }
                if linked {
                    gap = gap.widened(*style);
                }
            }
            if run.is_empty() {
                break;
            }
            let end = run.find(char::is_whitespace).unwrap_or(run.len());
            if word.is_empty() && linked {
                // A word opens: settle the space in front of it.
                let before = words
                    .last()
                    .and_then(|word| word.pieces.last())
                    .map(|(_, style)| *style);
                joiner = gap.joiner(before, *style);
                gap = Gap::Closed;
            }
            match word.last_mut() {
                Some((piece, piece_style)) if piece_style == style => piece.push_str(&run[..end]),
                _ => word.push((run[..end].to_string(), *style)),
            }
            rest = &run[end..];
        }
    }
    if !word.is_empty() {
        words.push(Word {
            pieces: word,
            joiner,
        });
    }
    words
}

/// Append `text` to a row of styled pieces, coalescing with the last piece when
/// the style matches so a run of same-styled graphemes stays one span.
fn push_piece(row: &mut Vec<(String, Style)>, text: &str, style: Style) {
    if let Some((last_text, last_style)) = row.last_mut()
        && *last_style == style
    {
        last_text.push_str(text);
        return;
    }
    row.push((text.to_string(), style));
}
