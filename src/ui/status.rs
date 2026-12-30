//! The live status line — the session's spinner ([`super::spinner`]),
//! shimmering verb, token tally — and the dim `Done for Ns` summary it
//! commits behind a mark of its own.
//! See `docs/screen/status-indicator.md`.

use super::spinner::{Wash, spinner_spans};
use super::theme::*;
use super::wrap::{blend_color, clamp_spans, cols};
use super::*;

use crate::app::Spinner;

/// One bold span per char of `text`, shimmered codex-style: a raised-cosine
/// brightness band (half-width [`SHIMMER_BAND_HALF_WIDTH`], plus
/// [`SHIMMER_PADDING`] chars of off-text run-in/out) sweeps the text once per
/// [`SHIMMER_SWEEP`], each char blending from the wave's **resting** colour
/// `base` toward the bright [`shimmer_highlight`] by its distance from the
/// band's crest. A faithful port of openai/codex
/// `tui/src/shimmer.rs::shimmer_spans`, made pure: the phase comes from the
/// boundary-supplied `elapsed` (sub-second resolution), not a process-wide
/// clock — so it's deterministic in tests.
///
/// `base` is what the text reads as between crests, which is most of the
/// sweep (the band is [`SHIMMER_BAND_HALF_WIDTH`] wide inside a period of the
/// text plus `2 × `[`SHIMMER_PADDING`]). The status verb rests on the page
/// titles' gradient instead ([`status_verb_shimmer_spans`]) — or on the
/// warning [`status_offline_color`] while the connection is gone, *amber
/// with a white glint* (`docs/llm/offline.md`). The thinking stream's
/// `Thinking…` (`docs/rendering/thinking-stream.md`) passes the near-white
/// [`reasoning_shimmer_base`], so it reads as *bold white with a brighter
/// wave* — a header, not a metric. Same motion, different floor.
///
/// **Live regions only**: every span carries a colour sampled from one frame
/// of the wave, so committing these rows to scrollback would freeze the sweep
/// mid-stride forever.
pub(super) fn shimmer_spans_from(text: &str, elapsed: Duration, base: Color) -> Vec<Span<'static>> {
    shimmer_spans_over(text, elapsed, |_| base)
}

/// The status verb's shimmer: `text` resting in the page titles' dress —
/// [`status_verb_color`], the banner gradient across the verb's own width,
/// keyed by display column as a title's is — under the same sweep toward
/// [`shimmer_highlight`] (`docs/screen/status-indicator.md`).
fn status_verb_shimmer_spans(text: &str, elapsed: Duration) -> Vec<Span<'static>> {
    let total = cols(text);
    shimmer_spans_over(text, elapsed, |col| status_verb_color(col, total))
}

/// [`shimmer_spans_from`] over a resting colour that may change along the
/// text: `base(col)` for the char starting at display column `col`. The
/// wave's motion is per char, as codex's is; only the floor it lifts each
/// char off varies.
fn shimmer_spans_over(
    text: &str,
    elapsed: Duration,
    base: impl Fn(usize) -> Color,
) -> Vec<Span<'static>> {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return Vec::new();
    }
    let period = chars.len() + SHIMMER_PADDING * 2;
    let sweep = SHIMMER_SWEEP.as_secs_f32();
    let pos = ((elapsed.as_secs_f32() % sweep) / sweep * period as f32) as usize;

    let mut col = 0;
    chars
        .iter()
        .enumerate()
        .map(|(i, ch)| {
            let dist = (i as isize + SHIMMER_PADDING as isize - pos as isize).abs() as f32;
            let t = if dist <= SHIMMER_BAND_HALF_WIDTH {
                let x = std::f32::consts::PI * (dist / SHIMMER_BAND_HALF_WIDTH);
                0.5 * (1.0 + x.cos())
            } else {
                0.0
            };
            let glyph = ch.to_string();
            let color = blend_color(shimmer_highlight(), base(col), t * SHIMMER_MAX_BLEND);
            col += cols(&glyph);
            Span::styled(glyph, Style::new().fg(color).add_modifier(Modifier::BOLD))
        })
        .collect()
}

// Re-exported from the pure core so the historic `ui::format_elapsed` path
// (and every in-module unqualified use) keeps working: the app's own display
// strings (an agent notice's `finished · 6m 2s`) humanize with the same
// helper, so it lives beside the state that formats with it.
pub use crate::app::{format_elapsed, format_timeout, format_token_count};

/// A token count with its noun, humanized by [`format_token_count`]:
/// `842 tokens`, `8.1k tokens`, `1 token`.
pub(super) fn tokens_text(tokens: usize) -> String {
    let noun = if tokens == 1 { "token" } else { "tokens" };
    format!("{} {noun}", format_token_count(tokens))
}

/// The live status line shown in the strip above the box while a turn is in
/// flight:
/// `⣤⣀⣀⣀⣀⣀⣀⣀ {verb}… ({elapsed}[ · {arrow} {n} tokens][ · retrying {a}/{max} |
/// · offline for {d}][ · Thinking for {m}] · esc to interrupt)` — the verb
/// `Waiting for internet` while no connection can be made (`docs/llm/offline.md`).
///
/// It opens with the spinner (`spinner_spans`) and the verb
/// text **shimmers** — a bright band sweeping its chars, which rest in the
/// page titles' gradient (`status_verb_shimmer_spans`) — both in the warning
/// amber instead while no connection can be made, and both animations
/// phase-driven by the boundary-supplied `elapsed`; the parenthesised
/// metrics are dim, separators included, but for the words of the amber
/// retry/offline clause and of the purple thinking one. The token clause is
/// omitted while the tally is 0 (the "just submitted" state), and the
/// thinking clause shows only while `thinking` is `Some`. Clamped to `width`
/// with a dim `…` (`clamp_spans`): the line is one animated strip row by design
/// (`STATUS_ROWS` is fixed, and its per-frame shimmer colours must never
/// reach scrollback), so a narrow terminal degrades it honestly instead of
/// paint-clipping the retry warning, the thinking clause, and the esc hint
/// with no cue. Pure — it formats the (already boundary-stamped)
/// [`TurnStatus`], so it is unit-tested with explicit values.
///
/// This is [`styled_status_line`] in the catalog's default style
/// ([`Spinner::Gravity`], the ball on its braille track); the strip itself
/// passes the session's own chosen style (`docs/screen/spinner.md`).
#[must_use]
pub fn status_line(status: &TurnStatus, width: u16) -> Line<'static> {
    status_line_with_verb(status, None, width)
}

/// [`status_line`] with the verb **overridden** — the task checklist's
/// spinner rule (`docs/tools/task-tools.md`): while some task is in progress the
/// line wears its `activeForm` (`Setting up project structure…`) instead of
/// the turn's whimsical verb, Claude Code's
/// `currentTodo.activeForm ?? randomVerb`. `None` keeps the turn's own verb;
/// the caller derives the override per frame ([`crate::app::App::task_verb`])
/// so completing the task snaps it back mid-turn. In the default style, like
/// [`status_line`].
#[must_use]
pub fn status_line_with_verb(status: &TurnStatus, verb: Option<&str>, width: u16) -> Line<'static> {
    styled_status_line(status, verb, Spinner::default(), width)
}

/// [`status_line_with_verb`] opening with the `spinner` **style** the session
/// chose in `/spinner` (`docs/screen/spinner.md`) — the one renderer behind the
/// strip's status row (main turn and agent session view alike, passing
/// [`crate::app::App::spinner`]) and behind the picker's live preview, so the
/// two can never disagree. Every style ends its spans in the separator space,
/// so the verb's shimmer starts at the same distance whatever the style's
/// width. `None` keeps the turn's own verb.
#[must_use]
pub fn styled_status_line(
    status: &TurnStatus,
    verb: Option<&str>,
    spinner: Spinner,
    width: u16,
) -> Line<'static> {
    render_status_line(status, verb, spinner, width, true)
}

/// The main strip can defer the thinking clause together with its preview
/// without changing the phase clock or the status used by other views.
pub(super) fn render_status_line(
    status: &TurnStatus,
    verb: Option<&str>,
    spinner: Spinner,
    width: u16,
    show_thinking: bool,
) -> Line<'static> {
    let dim = Style::new().fg(status_detail_color());
    // The spinner opens the line in the colours its verb goes on in: the
    // banner's wash at work, the warning amber while no connection can be made.
    let wash = match status.offline {
        Some(_) => Wash::Flat(status_offline_color()),
        None => Wash::Banner,
    };
    let mut spans = spinner_spans(spinner, status.elapsed, wash);
    // While no connection can be made the line says so in the verb slot —
    // over the turn's own verb and over a task's activeForm alike, since
    // waiting is all the turn is doing — resting on the warning amber under
    // the same shimmer, so the state is told apart by colour as well as by
    // word (docs/llm/offline.md).
    // Otherwise the verb rests in the page titles' dress — the banner
    // gradient across its own width — under the same sweep.
    spans.extend(match status.offline {
        Some(_) => shimmer_spans_from(
            &format!("{OFFLINE_VERB}{STATUS_ELLIPSIS}"),
            status.elapsed,
            status_offline_color(),
        ),
        None => status_verb_shimmer_spans(
            &format!("{}{STATUS_ELLIPSIS}", verb.unwrap_or(status.verb)),
            status.elapsed,
        ),
    });
    // The parenthesised metrics are dim, except the clause that says what the
    // turn is going through (a retry, an outage, a thinking phase): it wears
    // its own colour, on its words alone. Every clause gets its separator
    // here, dim, so none can light the one in front of it.
    let clause = |words: String, colour: Color| {
        [
            Span::styled(FOOTER_SEPARATOR, dim),
            Span::styled(words, Style::new().fg(colour)),
        ]
    };
    spans.push(Span::styled(
        format!(" ({}", format_elapsed(status.elapsed.as_secs())),
        dim,
    ));
    if status.tokens > 0 {
        let arrow = match status.arrow {
            TokenArrow::Down => STATUS_ARROW_DOWN,
            TokenArrow::Up => STATUS_ARROW_UP,
        };
        spans.extend(clause(
            format!("{arrow} {}", tokens_text(status.tokens)),
            status_detail_color(),
        ));
    }
    if let Some(retry) = status.retry {
        spans.extend(clause(
            format!("retrying {}/{}", retry.attempt, retry.max),
            status_retry_color(),
        ));
    }
    // The retry clause's twin, in its slot (the two never show together):
    // how long the host has been gone, read off the turn's own clock.
    if let Some(outage) = &status.offline {
        spans.extend(clause(
            format!(
                "{OFFLINE_CLAUSE}{}",
                format_elapsed(outage.duration(status.elapsed).as_secs())
            ),
            status_offline_color(),
        ));
    }
    // The thinking clause wears the thinking colour — the footer's thinking
    // mode wears it too — so what is happening reads apart from the counts.
    if show_thinking && let Some(thinking) = status.thinking {
        spans.extend(clause(
            format!("Thinking for {}", format_elapsed(thinking.as_secs())),
            status_thinking_color(),
        ));
    }
    spans.extend(clause(
        format!("{STATUS_INTERRUPT_HINT})"),
        status_detail_color(),
    ));
    clamp_spans(spans, width as usize)
}

/// The committed turn summary, behind the mark that says the turn itself is
/// over (`SUMMARY_MARK`): dim `"{verb} for {elapsed}"` (the seconds
/// humanized by [`format_elapsed`] — `Done for 20s`, `Done for 1m 30s`) and
/// when the turn finished on the local clock (`· 11:14 PM`, dated once it is
/// not today; [`TurnSummary::finished_at`]) — with a
/// `· {n} tokens ({c} cached)` receipt and a `· {n} shells still running`
/// suffix when either applies (`docs/tools/background.md`,
/// `docs/llm/prompt-caching.md`); an interrupted turn's total carries the
/// estimate's share too, marked `≈` (`docs/input/interrupt.md`). Shown inline
/// (it flows into scrollback) and in the transcript like any other
/// [`HistoryItem`]. **Word-wrapped** to `width`, its rows hanging under its
/// words: the full chain runs past 60 columns and the rows are permanent
/// scrollback, so a narrow terminal keeps the whole receipt instead of
/// paint-clipping its tail (the old `_width` was ignored on a "the line
/// never wraps" premise the token clause outgrew).
#[must_use]
pub fn summary_lines(summary: &TurnSummary, width: u16) -> Vec<Line<'static>> {
    let mut text = format!("{} for {}", summary.verb, format_elapsed(summary.secs));
    // When the turn finished, on the local clock, beside how long it took —
    // codex's `Worked for 3s • 11:14 PM`. Only a receipt that knows its
    // finish has its stamp read as one; an older record's stamp stays
    // unshown (docs/screen/status-indicator.md *The finish time*).
    if summary.finished_at.is_some() && !summary.timestamp.is_empty() {
        text.push_str(FOOTER_SEPARATOR);
        text.push_str(&summary.timestamp);
    }
    let total = summary.tokens.saturating_add(summary.estimated);
    if total > 0 {
        // The turn's real billed tokens, with the cache-served share beside
        // them — the visible proof prompt caching worked — and the share
        // this turn *wrote* to the cache, so the turn that primed it shows
        // it did (an explicit-caching provider bills that write at a
        // premium). A zero half is omitted; absent usage (the dummy, a `!`
        // shell) keeps the bare shape. See docs/llm/prompt-caching.md. An
        // interrupted turn adds the share its cut round never reported, and
        // the mark says the total is partly a guess (docs/input/interrupt.md).
        let mark = if summary.estimated > 0 {
            SUMMARY_ESTIMATE_MARK
        } else {
            ""
        };
        text.push_str(&format!("{FOOTER_SEPARATOR}{mark}{}", tokens_text(total)));
        let mut cache: Vec<String> = Vec::new();
        if summary.cached > 0 {
            cache.push(format!("{} cached", format_token_count(summary.cached)));
        }
        if summary.cache_write > 0 {
            cache.push(format!(
                "{} written",
                format_token_count(summary.cache_write)
            ));
        }
        if !cache.is_empty() {
            text.push_str(&format!(" ({})", cache.join(FOOTER_SEPARATOR)));
        }
    }
    if summary.shells + summary.mcp_tasks > 0 {
        let running = super::background_view::counted(summary.shells, summary.mcp_tasks);
        text.push_str(&format!("{FOOTER_SEPARATOR}{running} still running"));
    }
    let hang = " ".repeat(cols(SUMMARY_MARK));
    let dim = Style::new().fg(status_done_color());
    wrap_text(&text, width.saturating_sub(hang.len() as u16).max(1))
        .into_iter()
        .enumerate()
        .map(|(i, row)| {
            let margin = if i == 0 { SUMMARY_MARK } else { &hang };
            Line::from(Span::styled(format!("{margin}{row}"), dim))
        })
        .collect()
}

/// A background shell's completion notice as committed lines: the coloured
/// `●` bullet — green for a clean exit, red for a failure or a user stop —
/// over the wrapped one-line headline (`Background command "{description}"
/// completed (exit code 0)`). The output tail the notice carries is
/// context-only and never rendered. What the server of a task asked the user
/// on the way hangs under it, as it does under a call's cell
/// (`docs/extensions/mcp-elicitation.md`). See `docs/tools/background.md`.
#[must_use]
pub fn background_notice_lines(
    notice: &crate::app::BackgroundNotice,
    width: u16,
) -> Vec<Line<'static>> {
    let color = if notice.waiting {
        bg_notice_waiting_color()
    } else if notice.ok() {
        bg_notice_ok_color()
    } else {
        bg_notice_fail_color()
    };
    let bullet_style = Style::new().fg(color).add_modifier(Modifier::BOLD);
    let content_width = width.saturating_sub(BULLET_WIDTH).max(1);
    let mut lines: Vec<Line<'static>> = wrap_text(&notice.headline(), content_width)
        .into_iter()
        .enumerate()
        .map(|(i, line)| {
            if i == 0 {
                Line::from(vec![
                    Span::styled(AI_BULLET.to_string(), bullet_style),
                    Span::raw(line),
                ])
            } else {
                Line::from(vec![Span::raw(INDENT.to_string()), Span::raw(line)])
            }
        })
        .collect();
    if let Some(answers) = &notice.answers {
        lines.extend(super::tool::corner_rows(answers, width));
    }
    lines
}
