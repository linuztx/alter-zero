//! The read-only `/donate` page. See `docs/slash-commands/donate.md`.
//!
//! The `/hooks` menu's frame — the family's rules and two-column inset, the
//! `❯` marker on the highlighted row, the dim hint — over the const
//! donation-address catalog. [`donate_view_lines`] builds the whole framed
//! body line by line, so the height is content-driven and falls out as
//! `lines.len()`: the blurb, each address's networks caption and the
//! caution all wrap to the width, and on a terminal too narrow to seat an
//! address whole it wraps **inside** its box rather than overflowing the
//! frame. What sits in the frame is built from
//! parts the chrome already has — the banner's gradient on the title
//! ([`gradient_spans`]), the `/login` device page's rounded box around each
//! address — so the page reads as this app's rather than a form pasted into
//! it.

use super::header::page_title_spans;
use super::model_view::{
    first_page_that_fits, model_placeholder_row, model_rule, model_wrapped_rows,
};
use super::theme::*;
use super::wrap::{clamp_spans, cols, ellipsize, wrap_output};
use super::*;

use crate::app::{DONATION_ADDRESSES, DonationAddress};

/// The title row: `♥ Support Alter Zero` — the heart in its own red, the
/// words and the name bold and washed left-to-right in the banner's accent →
/// link gradient (the mascot's own wash, `docs/screen/header.md`). Clamped with a
/// trailing `…` at a width that can't seat it, like every banner row.
///
/// `before` and `after` are the words on either side of the name, so the
/// name itself still comes from [`HEADER_NAME`] alone: `Support ` and
/// nothing here, `Sponsor ` on the `/sponsor` page (`docs/slash-commands/sponsor.md`), and
/// `Join the ` … ` Discord` on the `/discord` page (`docs/slash-commands/discord.md`) —
/// both of which open on this row.
pub(super) fn title_line(before: &str, after: &str, width: u16) -> Line<'static> {
    let title = format!("{before}{HEADER_NAME}{after}");
    let mut spans = vec![
        Span::raw(MODEL_INDENT),
        Span::styled(DONATE_HEART, Style::new().fg(donate_heart_color())),
    ];
    spans.extend(page_title_spans(&title));
    clamp_spans(spans, width as usize)
}

/// One address's label row: `{marker}{n}. {TICKER}  {coin}` — the `❯`
/// marker, number and ticker in the accent on the highlighted row (the
/// palette's whole-row rule), the muted ink and a blank marker on the
/// others; the ticker bold either way, the coin name dim and `…`-cut to the
/// room left (it is the one part of the row that can give). Nothing follows
/// the coin — the row says what the address is *for*, and where it may be
/// sent is the caption under its box ([`network_rows`]), which keeps this
/// row one glance wide however many chains an address answers on.
///
/// The `/sponsor` page's rows are the same row over its own catalog
/// (`docs/slash-commands/sponsor.md`), and the `/discord` page's one row too
/// (`docs/slash-commands/discord.md`), so the two words arrive as `lead` and `tail`.
pub(super) fn label_line(
    index: usize,
    lead: &str,
    tail: &str,
    selected: bool,
    width: u16,
) -> Line<'static> {
    let accent = Style::new().fg(model_selected_color());
    let dim = Style::new().fg(model_meta_color());
    let (marker, marker_style, number_style, ticker_style) = if selected {
        (
            HOOKS_MARKER,
            accent,
            accent,
            accent.add_modifier(Modifier::BOLD),
        )
    } else {
        (
            "  ",
            Style::default(),
            dim,
            Style::new()
                .fg(model_id_color())
                .add_modifier(Modifier::BOLD),
        )
    };
    let number = format!("{}. ", index + 1);
    let used =
        cols(MODEL_INDENT) + cols(marker) + cols(&number) + cols(lead) + cols(DONATE_LABEL_GAP);
    let room = (width as usize).saturating_sub(used);
    clamp_spans(
        vec![
            Span::raw(MODEL_INDENT),
            Span::styled(marker.to_string(), marker_style),
            Span::styled(number, number_style),
            Span::styled(lead.to_string(), ticker_style),
            Span::raw(DONATE_LABEL_GAP),
            Span::styled(ellipsize(tail, room), dim),
        ],
        width as usize,
    )
}

/// The address inside its rounded box, indented past the label like the
/// device page's code box. The box is sized to the address; on a width too
/// narrow to seat it the address **wraps** across the box's rows
/// (`wrap_output` hard-breaks the one long word on grapheme boundaries —
/// nothing is ever cut) and the walls follow. The border lights in the
/// accent under the highlighted row and stays the dim frame colour under the
/// others; the address itself is bright and bold on every row.
///
/// `link`, when given, is the target the value opens — stamped on every row
/// of a wrapped value, so any fragment opens the whole target, and
/// underlined to say so (`docs/rendering/links.md`). The donation addresses name none;
/// the `/sponsor` page's rows and the `/discord` page's invite do.
pub(super) fn value_box(
    value: &str,
    link: Option<&str>,
    selected: bool,
    width: u16,
) -> Vec<Line<'static>> {
    let indent = format!("{MODEL_INDENT}{DEVICE_BOX_INDENT}");
    let pad = cols(DEVICE_BOX_PAD);
    // Walls + padding on both sides + at least one content column.
    let min_box = 2 + 2 * pad + 1;
    let avail = (width as usize).saturating_sub(cols(&indent));
    let natural = cols(value) + 2 * pad + 2;
    let box_width = natural.min(avail).max(min_box);
    let inner = box_width - 2 - 2 * pad;
    let border = Style::new().fg(if selected {
        model_selected_color()
    } else {
        border_color()
    });
    let address_style = Style::new()
        .fg(donate_address_color())
        .add_modifier(Modifier::BOLD);
    let address_style = match link {
        Some(url) => crate::links::linked(address_style.add_modifier(Modifier::UNDERLINED), url),
        None => address_style,
    };
    let bar = DEVICE_BOX_HORIZONTAL.repeat(box_width - 2);
    let mut lines = vec![clamp_spans(
        vec![
            Span::raw(indent.clone()),
            Span::styled(
                format!("{DEVICE_BOX_TOP_LEFT}{bar}{DEVICE_BOX_TOP_RIGHT}"),
                border,
            ),
        ],
        width as usize,
    )];
    for row in wrap_output(value, inner as u16) {
        let fill = inner.saturating_sub(cols(&row));
        lines.push(clamp_spans(
            vec![
                Span::raw(indent.clone()),
                Span::styled(DEVICE_BOX_VERTICAL, border),
                Span::raw(DEVICE_BOX_PAD),
                Span::styled(row, address_style),
                Span::raw(" ".repeat(fill)),
                Span::raw(DEVICE_BOX_PAD),
                Span::styled(DEVICE_BOX_VERTICAL, border),
            ],
            width as usize,
        ));
    }
    lines.push(clamp_spans(
        vec![
            Span::raw(indent),
            Span::styled(
                format!("{DEVICE_BOX_BOTTOM_LEFT}{bar}{DEVICE_BOX_BOTTOM_RIGHT}"),
                border,
            ),
        ],
        width as usize,
    ));
    lines
}

/// The networks caption under an address's box: `Networks: Ethereum, Linea,
/// …` — the answer to the question the caution asks. It sits with the
/// address rather than on the label row above the box for two reasons: the
/// label stays scannable (`2. ETH  Ethereum` is one glance), and a caption
/// *under* the box reads as a note about the thing above it, which is what
/// it is. Indented to the box's own left wall for that reason, and wrapped
/// there — seven chain names do not fit a narrow pane, and a network the
/// reader cannot see is a network they cannot know is safe.
///
/// Dim on every row, selected or not, like the coin name it continues: the
/// accent belongs to the selection alone, and lighting the caption too
/// would leave the box's border competing with it for the eye.
///
/// An entry with no networks would render a dangling `Network:` here; it
/// cannot happen, and the guard is the catalog test rather than a branch —
/// `DONATION_ADDRESSES` is the one caller and every entry in it is pinned
/// non-empty, so an empty one fails the build instead of the page.
fn network_rows(entry: &DonationAddress, width: u16) -> Vec<Line<'static>> {
    let indent = format!("{MODEL_INDENT}{DEVICE_BOX_INDENT}");
    let label = if entry.networks.len() == 1 {
        DONATE_NETWORK_LABEL
    } else {
        DONATE_NETWORKS_LABEL
    };
    let text = format!("{label}{}", entry.networks.join(DONATE_NETWORK_SEPARATOR));
    let room = (width as usize).saturating_sub(cols(&indent)).max(1) as u16;
    super::wrap::wrap_text(&text, room)
        .into_iter()
        .map(|row| {
            clamp_spans(
                vec![
                    Span::raw(indent.clone()),
                    Span::styled(row, Style::new().fg(model_meta_color())),
                ],
                width as usize,
            )
        })
        .collect()
}

/// One address's block: its label row, then — when it is `open` — its
/// rounded box and the networks caption under it.
fn address_block(index: usize, selected: usize, open: bool, width: u16) -> Vec<Line<'static>> {
    let entry = &DONATION_ADDRESSES[index];
    let mut block = vec![label_line(
        index,
        entry.ticker,
        entry.coin,
        index == selected,
        width,
    )];
    if open {
        block.extend(value_box(entry.address, None, index == selected, width));
        block.extend(network_rows(entry, width));
    }
    block
}

/// Join `blocks` into the framed page: a top rule, the blocks with exactly
/// one blank row between them (the `/login` page rule, so no two blank rows
/// ever stack and none hugs either rule — `docs/architecture/view-flow.md` *The frame
/// hugs its content*), and a bottom rule.
fn donate_page(blocks: Vec<Vec<Line<'static>>>, width: u16) -> Vec<Line<'static>> {
    let mut lines = vec![model_rule(width)];
    for (i, block) in blocks.into_iter().filter(|b| !b.is_empty()).enumerate() {
        if i > 0 {
            lines.push(Line::default());
        }
        lines.extend(block);
    }
    lines.push(model_rule(width));
    lines
}

/// The framed page as lines — the first of four that fits `height` rows
/// (`first_page_that_fits`):
///
/// 1. the **whole** page: a top rule, the gradient title, the dim blurb, one
///    labelled box per address, the amber caution, the key hint, and a
///    bottom rule;
/// 2. the page with the addresses the highlight is **not** on collapsed to
///    their label rows — an accordion, the highlighted address keeping its
///    box and its networks under its own label, so the address Enter copies
///    and where it may be sent stay on screen while the header still fits;
/// 3. that page without the header (the title and the blurb);
/// 4. the highlighted address **alone** — its label, box and networks —
///    its numbered label saying where it stands among the others. The
///    compact pages' `↑`/`↓` slots would sit straight under the top rule
///    here and hug it blank at the first address (`docs/architecture/view-flow.md` *The
///    frame hugs its content*), so this page has none.
///
/// The caution and the hint stay on every page: the one says which networks
/// a coin may go over and the other how to copy it. Only a terminal shorter
/// than the last page bottom-anchors it (`docs/architecture/view-flow.md` *A page that
/// sheds rows before it flows*). What [`render_donate_picker`] paints and
/// `donate_menu_rows` counts, so the reserved height and the painted rows can
/// never disagree. `height` is the terminal's, or the region already reserved
/// for the page, which builds the same page. Empty when the page is closed.
#[must_use]
pub fn donate_view_lines(app: &App, width: u16, height: u16) -> Vec<Line<'static>> {
    let Some(picker) = app.donate_picker.as_ref() else {
        return Vec::new();
    };
    boxed_list_page(
        height,
        width,
        picker.selected,
        DONATION_ADDRESSES.len(),
        &|| {
            vec![
                vec![title_line(DONATE_TITLE_PREFIX, "", width)],
                model_wrapped_rows(DONATE_BLURB, model_meta_color(), width),
            ]
        },
        &|| {
            vec![
                model_wrapped_rows(DONATE_CAUTION, donate_caution_color(), width),
                vec![model_placeholder_row(
                    DONATE_HINT,
                    model_meta_color(),
                    width,
                )],
            ]
        },
        &|index, selected, open| address_block(index, selected, open, width),
    )
}

/// A run of blocks between a page's rules — a header's rows, a tail's.
pub(super) type Blocks = Vec<Vec<Line<'static>>>;

/// The ladder [`donate_view_lines`] documents, over any list of labelled
/// boxes: `header` and `tail` build the blocks above and below the list, and
/// `block(index, selected, open)` builds entry `index` — its label row, plus
/// its box and whatever sits under it when `open`. The `/sponsor` page is the
/// same ladder over its own catalog (`docs/slash-commands/sponsor.md`), and the `/discord`
/// page over its one invite (`docs/slash-commands/discord.md`).
pub(super) fn boxed_list_page(
    height: u16,
    width: u16,
    selected: usize,
    count: usize,
    header: &dyn Fn() -> Blocks,
    tail: &dyn Fn() -> Blocks,
    block: &dyn Fn(usize, usize, bool) -> Vec<Line<'static>>,
) -> Vec<Line<'static>> {
    let selected = selected.min(count.saturating_sub(1));
    // Every entry its own block, each one boxed.
    let boxed = || {
        (0..count)
            .map(|i| block(i, selected, true))
            .collect::<Blocks>()
    };
    // One block: the label rows, the highlighted entry opened in place.
    let accordion = || {
        vec![
            (0..count)
                .flat_map(|i| block(i, selected, i == selected))
                .collect::<Vec<_>>(),
        ]
    };
    let page = |parts: Vec<Blocks>| donate_page(parts.concat(), width);
    // The highlighted entry alone, its numbered label saying where it
    // stands: the overflow slots that counted the others would sit straight
    // under the top rule, hugging it blank at the first entry.
    let single = || page(vec![vec![block(selected, selected, true)], tail()]);
    first_page_that_fits(
        height,
        &[
            &|| page(vec![header(), boxed(), tail()]),
            &|| page(vec![header(), accordion(), tail()]),
            &|| page(vec![accordion(), tail()]),
            &single,
        ],
    )
}

/// The rows the page's own frame occupies — the built page's line count
/// ([`donate_view_lines`]). What [`donate_picker_height`] reserves under the
/// strip, and what [`render_live`] hands [`render_donate_picker`].
pub(super) fn donate_menu_rows(app: &App, width: u16, height: u16) -> u16 {
    u16::try_from(donate_view_lines(app, width, height).len()).unwrap_or(u16::MAX)
}

/// The inline live-region height when the `/donate` page is open, or `None`
/// when it isn't (the caller then falls back to [`live_height`]). Like every
/// sibling picker it **replaces** the composer — and only the composer: the
/// streaming strip keeps its rows above it, so opening `/donate` mid-turn
/// never hides the running turn. Clamped to the terminal height.
#[must_use]
pub fn donate_picker_height(app: &App, width: u16, term_height: u16) -> Option<u16> {
    app.donate_picker.as_ref()?;
    Some(super::layout::view_height(
        app,
        width,
        donate_menu_rows(app, width, term_height),
        term_height,
    ))
}

/// Render the **inline** `/donate` page into the live region, in place of
/// the composer: the gradient title, the blurb, each address's labelled
/// rounded box, the caution, the hint, between the family's rules —
/// bottom-anchored, so a squeezed area keeps the boxes, the hint and the
/// closing rule on screen while the skipped top flows into scrollback
/// (`docs/architecture/view-flow.md`). Pure — `render_live` paints this. See
/// `docs/slash-commands/donate.md`.
pub fn render_donate_picker(area: Rect, buf: &mut Buffer, app: &App) {
    super::view_flow::render_framed_tail(
        area,
        buf,
        donate_view_lines(app, area.width, area.height),
    );
}
