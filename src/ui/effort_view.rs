//! The `/effort` slider page. See `docs/slash-commands/effort.md`.
//!
//! The picker family's frame — its rules, its two-column inset, its title
//! over a dim line, its dim key hint — around a **slider** rather than a
//! list: one stop per thinking mode the active model takes, filled up to the
//! knob, each level named under its stop, the model's default tagged, and
//! under it what the knob's level is for, in the provider's own words where
//! its record gave them. [`effort_view_lines`] builds the page line by line,
//! so its height is its line count, and on a terminal too short for the
//! whole page it builds a shorter one (`docs/architecture/view-flow.md` *A page that
//! sheds rows before it flows*) — the track on every one of them, since it
//! is what the keys move.

use super::header::styled_spans;
use super::model_view::{
    first_page_that_fits, model_placeholder_row, model_rule, model_wrapped_rows, picker_header,
};
use super::theme::*;
use super::wrap::{clamp_spans, cols, ellipsize, wrap_text};
use super::*;

use crate::app::EffortStop;
use crate::llm::{ReasoningEffort, ReasoningSupport, ThinkingMode};

/// A level's name in the caption. The wire labels the track wears (`xhigh`)
/// are what the footer and the toast say; the caption has the room to spell
/// one out.
const fn level_title(mode: ThinkingMode) -> &'static str {
    match mode {
        ThinkingMode::Off => "Off",
        ThinkingMode::On => "On",
        ThinkingMode::Effort(ReasoningEffort::Minimal) => "Minimal",
        ThinkingMode::Effort(ReasoningEffort::Low) => "Low",
        ThinkingMode::Effort(ReasoningEffort::Medium) => "Medium",
        ThinkingMode::Effort(ReasoningEffort::High) => "High",
        ThinkingMode::Effort(ReasoningEffort::XHigh) => "Extra high",
        ThinkingMode::Effort(ReasoningEffort::Max) => "Max",
        ThinkingMode::Effort(ReasoningEffort::Ultra) => "Ultra",
    }
}

/// The slider's geometry at one width: how many stops, and the columns from
/// one to the next. Every row of the slider — the axis, the track, the
/// labels, the tag — reads its columns off this, so they line up by
/// construction.
#[derive(Clone, Copy)]
struct Track {
    stops: usize,
    pitch: usize,
}

impl Track {
    /// The track for `stops` stops in a `width`-column terminal: a pitch
    /// that aims the whole track at [`EFFORT_TRACK_COLS`] whatever the
    /// ladder's length, never past [`EFFORT_PITCH_MAX`] a step, and never
    /// past what the terminal has between the page's two insets.
    fn fit(stops: usize, width: u16) -> Self {
        let steps = stops.saturating_sub(1);
        let pitch = if steps == 0 {
            0
        } else {
            let room = usize::from(width).saturating_sub(2 * cols(MODEL_INDENT));
            let wanted = (EFFORT_TRACK_COLS / steps).clamp(1, EFFORT_PITCH_MAX);
            wanted.min(room.saturating_sub(1) / steps).max(1)
        };
        Self { stops, pitch }
    }

    /// The track's own width in columns.
    const fn cols(self) -> usize {
        self.stops.saturating_sub(1) * self.pitch + 1
    }

    /// The column stop `index` stands on, from the track's left end.
    const fn stop(self, index: usize) -> usize {
        index * self.pitch
    }

    /// The column a `width`-column word under stop `index` starts at: flush
    /// with the track's left end under the first stop, flush with its right
    /// end under the last, centred under any other.
    fn word_start(self, index: usize, width: usize) -> usize {
        let at = self.stop(index);
        if index == 0 {
            0
        } else if index + 1 == self.stops {
            (at + 1).saturating_sub(width)
        } else {
            at.saturating_sub(width.saturating_sub(1) / 2)
        }
    }
}

/// The slider's row behind the page's inset, `…`-cut to `width`.
fn inset_row(spans: Vec<Span<'static>>, width: u16) -> Line<'static> {
    let mut row = vec![Span::raw(MODEL_INDENT)];
    row.extend(spans);
    clamp_spans(row, usize::from(width))
}

/// The track: one stop per mode, everything up to the knob filled in the
/// track's gradient ([`effort_track_color`], keyed on the track's own
/// columns so a cell keeps its colour as the knob passes), the knob bold in
/// the brightest ink, what lies ahead of it dim.
fn track_line(track: Track, knob: usize, width: u16) -> Line<'static> {
    let knob_at = track.stop(knob);
    let total = track.cols();
    let glyphs: String = (0..total)
        .map(|col| {
            let on_stop = track.pitch == 0 || col % track.pitch == 0;
            match (on_stop, col.cmp(&knob_at)) {
                (true, std::cmp::Ordering::Equal) => EFFORT_KNOB,
                (true, std::cmp::Ordering::Less) => EFFORT_STOP_PASSED,
                (true, std::cmp::Ordering::Greater) => EFFORT_STOP_AHEAD,
                (false, std::cmp::Ordering::Less) => EFFORT_TRACK_FILLED,
                (false, _) => EFFORT_TRACK_AHEAD,
            }
        })
        .collect();
    let spans = styled_spans(&glyphs, |_, col| match col.cmp(&knob_at) {
        std::cmp::Ordering::Less => Style::new().fg(effort_track_color(col, total)),
        std::cmp::Ordering::Equal => Style::new()
            .fg(effort_knob_color())
            .add_modifier(Modifier::BOLD),
        std::cmp::Ordering::Greater => Style::new().fg(effort_ahead_color()),
    });
    inset_row(spans, width)
}

/// The dim words over the track's two ends — `faster` at its left,
/// `deeper` flush with its right. `None` for a track too short to seat both
/// with a gap between them (a model with one level has no axis to name).
fn axis_line(track: Track, width: u16) -> Option<Line<'static>> {
    let used = cols(EFFORT_AXIS_LOW) + cols(EFFORT_AXIS_HIGH);
    let gap = track.cols().checked_sub(used).filter(|gap| *gap >= 2)?;
    let dim = Style::new().fg(model_meta_color());
    Some(inset_row(
        vec![
            Span::styled(EFFORT_AXIS_LOW, dim),
            Span::raw(" ".repeat(gap)),
            Span::styled(EFFORT_AXIS_HIGH, dim),
        ],
        width,
    ))
}

/// One level's name placed under its stop.
struct Label {
    stop: usize,
    start: usize,
    name: &'static str,
    /// Whether the current level's `✓` follows the name.
    checked: bool,
}

impl Label {
    /// The column just past the label — its check included.
    fn end(&self) -> usize {
        self.start
            + cols(self.name)
            + if self.checked {
                cols(MODEL_ACTIVE_MARK)
            } else {
                0
            }
    }
}

/// The labels the row has room for, left to right. A name is placed where
/// its stop puts it ([`Track::word_start`]) unless it would touch one
/// already placed, and who is placed first is fixed: the knob's, the two
/// ends, the default, the current, then the rest in order — so on a
/// terminal too narrow for every name the knob's is never the one to go.
/// The current level's `✓` comes last of all, and only where the columns
/// after its name are free: a check never costs a level its name.
fn placed_labels(stops: &[EffortStop], track: Track, width: u16) -> Vec<Label> {
    let knob = stops.iter().position(|stop| stop.selected);
    let default = stops.iter().position(|stop| stop.default);
    let active = stops.iter().position(|stop| stop.active);
    let last = stops.len().saturating_sub(1);
    let mut order: Vec<usize> = Vec::with_capacity(stops.len());
    for index in knob
        .into_iter()
        .chain([0, last])
        .chain(default)
        .chain(active)
        .chain(0..stops.len())
    {
        if index < stops.len() && !order.contains(&index) {
            order.push(index);
        }
    }
    let mut placed: Vec<Label> = Vec::with_capacity(stops.len());
    for index in order {
        let name = stops[index].mode.label();
        let label = Label {
            stop: index,
            start: track.word_start(index, cols(name)),
            name,
            checked: false,
        };
        // One blank column at least between two names.
        let clear = placed
            .iter()
            .all(|other| label.end() < other.start || other.end() < label.start);
        if clear {
            placed.push(label);
        }
    }
    placed.sort_by_key(|label| label.start);
    let room = usize::from(width).saturating_sub(cols(MODEL_INDENT));
    if let Some(at) = placed.iter().position(|label| Some(label.stop) == active) {
        let end = placed[at].end() + cols(MODEL_ACTIVE_MARK);
        let free = placed.get(at + 1).is_none_or(|next| end < next.start);
        placed[at].checked = free && end <= room;
    }
    placed
}

/// The labels row: each placed level's name under its stop — the knob's
/// bold in the track's colour at that stop, the rest dim — and the family's
/// green `✓` after the session's current one.
fn labels_line(stops: &[EffortStop], track: Track, width: u16) -> Line<'static> {
    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut at = 0;
    for label in placed_labels(stops, track, width) {
        spans.push(Span::raw(" ".repeat(label.start.saturating_sub(at))));
        let style = if stops[label.stop].selected {
            Style::new()
                .fg(effort_track_color(track.stop(label.stop), track.cols()))
                .add_modifier(Modifier::BOLD)
        } else {
            Style::new().fg(model_meta_color())
        };
        spans.push(Span::styled(label.name, style));
        if label.checked {
            spans.push(Span::styled(
                MODEL_ACTIVE_MARK,
                Style::new().fg(model_active_color()),
            ));
        }
        at = label.end();
    }
    inset_row(spans, width)
}

/// The dim `default` under the default stop. `None` on a one-level ladder,
/// where there is nothing for a default to be told apart from.
fn default_tag_line(stops: &[EffortStop], track: Track, width: u16) -> Option<Line<'static>> {
    if stops.len() < 2 {
        return None;
    }
    let index = stops.iter().position(|stop| stop.default)?;
    let start = track.word_start(index, cols(EFFORT_DEFAULT_TAG));
    Some(inset_row(
        vec![
            Span::raw(" ".repeat(start)),
            Span::styled(EFFORT_DEFAULT_TAG, Style::new().fg(model_meta_color())),
        ],
        width,
    ))
}

/// The caption: the knob's level, bold, with a dim `· current` and
/// `· default` where they apply.
fn caption_line(stop: &EffortStop, width: u16) -> Line<'static> {
    let dim = Style::new().fg(model_meta_color());
    let mut spans = vec![Span::styled(
        level_title(stop.mode),
        Style::new().add_modifier(Modifier::BOLD),
    )];
    for (applies, tag) in [
        (stop.active, EFFORT_CURRENT_TAG),
        (stop.default, EFFORT_DEFAULT_TAG),
    ] {
        if applies {
            spans.push(Span::styled(FOOTER_SEPARATOR, dim));
            spans.push(Span::styled(tag, dim));
        }
    }
    inset_row(spans, width)
}

/// The compact pages' caption: the level and what it is for on one row,
/// `High · Greater reasoning depth…`, the description `…`-cut to the width.
fn caption_row(stop: &EffortStop, support: &ReasoningSupport, width: u16) -> Line<'static> {
    let title = level_title(stop.mode);
    let used = cols(MODEL_INDENT) + cols(title) + cols(FOOTER_SEPARATOR);
    let room = usize::from(width).saturating_sub(used);
    let dim = Style::new().fg(model_meta_color());
    inset_row(
        vec![
            Span::styled(title, Style::new().add_modifier(Modifier::BOLD)),
            Span::styled(FOOTER_SEPARATOR, dim),
            Span::styled(ellipsize(&support.describe(stop.mode), room), dim),
        ],
        width,
    )
}

/// The rows a description takes at `width`, uncut.
fn description_rows(text: &str, width: u16) -> usize {
    let room = width.saturating_sub(cols(MODEL_INDENT) as u16).max(1);
    wrap_text(text, room).len()
}

/// What the knob's level is for, word-wrapped and dim, in exactly `rows`
/// rows: a text that needs more is cut on the last with a `…`, and one that
/// needs fewer is padded with blank rows under it — so the page is one
/// height wherever the knob is.
fn description_block(text: &str, rows: usize, width: u16) -> Vec<Line<'static>> {
    let room = width.saturating_sub(cols(MODEL_INDENT) as u16).max(1);
    let mut wrapped = wrap_text(text, room);
    if wrapped.len() > rows {
        wrapped.truncate(rows);
        if let Some(last) = wrapped.last_mut() {
            *last = ellipsize(&format!("{last} …"), usize::from(room));
        }
    }
    let mut block: Vec<Line<'static>> = wrapped
        .iter()
        .flat_map(|row| model_wrapped_rows(row, model_meta_color(), width))
        .collect();
    block.resize(rows, Line::default());
    block
}

/// A framed page: the top rule, `blocks` one blank row apart, the bottom
/// rule — no blank row against either rule (`docs/architecture/view-flow.md` *The frame
/// hugs its content*).
fn framed(blocks: Vec<Vec<Line<'static>>>, width: u16) -> Vec<Line<'static>> {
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

/// The page's dim line under its title: `How much {model} thinks before it
/// answers`, or in persistent mode that a level turns it off
/// (`docs/llm/persistent-mode.md`) — and, while a turn runs, that a change
/// rides the next message.
fn subtitle(app: &App) -> String {
    let model = app
        .session
        .as_ref()
        .map_or(EFFORT_MODEL_FALLBACK, |session| session.model.as_str());
    let when = if app.turn_active() {
        EFFORT_SUBTITLE_MID_TURN
    } else {
        ""
    };
    if app.is_persistent() {
        return format!("{EFFORT_SUBTITLE_PERSISTENT}{when}");
    }
    format!("{EFFORT_SUBTITLE_LEAD}{model}{EFFORT_SUBTITLE_TAIL}{when}")
}

/// The framed page as lines — the first of its pages that fits `height`
/// rows (`first_page_that_fits`):
///
/// 1. the whole page: the title over its subtitle; the axis, the track, the
///    labels and the `default` tag; the caption over its description; the
///    hint;
/// 2. without the axis, the tag row and the subtitle, the description cut
///    to one row;
/// 3. the track and its labels over one caption row and the hint, between
///    the rules;
/// 4. the same without the rules; then without the labels; then without
///    the hint; then the track alone.
///
/// The track is on every one. What [`render_effort_picker`] paints and
/// `effort_menu_rows` counts, so the reserved height and the painted rows
/// can never disagree; `height` is the terminal's, or the region already
/// reserved for the page, which builds the same page. Empty when the page
/// is closed.
#[must_use]
pub fn effort_view_lines(app: &App, width: u16, height: u16) -> Vec<Line<'static>> {
    let stops = app.effort_stops();
    let (Some(state), Some(knob)) = (
        app.thinking.as_ref(),
        stops.iter().position(|stop| stop.selected),
    ) else {
        return Vec::new();
    };
    let support = &state.support;
    let selected = &stops[knob];
    let track = Track::fit(stops.len(), width);
    let track_row = || track_line(track, knob, width);
    let labels_row = || labels_line(&stops, track, width);
    let caption_one_row = || caption_row(selected, support, width);
    let hint = || {
        // The `d for default` clause goes first on a narrow terminal, so
        // adjust, confirm and cancel are never what a `…` cuts off.
        let room = usize::from(width).saturating_sub(cols(MODEL_INDENT));
        let text = if stops.len() < 2 {
            EFFORT_HINT_SINGLE
        } else if cols(EFFORT_HINT) <= room {
            EFFORT_HINT
        } else {
            EFFORT_HINT_SHORT
        };
        model_placeholder_row(text, model_meta_color(), width)
    };
    let described = |rows: usize| {
        let mut block = vec![caption_line(selected, width)];
        block.extend(description_block(
            &support.describe(selected.mode),
            rows,
            width,
        ));
        block
    };

    let whole = || {
        let mut slider: Vec<Line<'static>> = axis_line(track, width).into_iter().collect();
        slider.push(track_row());
        slider.push(labels_row());
        slider.extend(default_tag_line(&stops, track, width));
        // As tall as the tallest level's description at this width, so the
        // page holds still as the knob moves.
        let rows = stops
            .iter()
            .map(|stop| description_rows(&support.describe(stop.mode), width))
            .max()
            .unwrap_or(1)
            .clamp(1, EFFORT_DESCRIPTION_MAX_ROWS);
        framed(
            vec![
                picker_header(EFFORT_TITLE, &subtitle(app), width),
                slider,
                described(rows),
                vec![hint()],
            ],
            width,
        )
    };
    let trimmed = || {
        framed(
            vec![
                vec![super::header::page_title_line(EFFORT_TITLE, width)],
                vec![track_row(), labels_row()],
                described(1),
                vec![hint()],
            ],
            width,
        )
    };
    let compact = || {
        framed(
            vec![vec![track_row(), labels_row(), caption_one_row(), hint()]],
            width,
        )
    };
    let bare = || vec![track_row(), labels_row(), caption_one_row(), hint()];
    let unlabelled = || vec![track_row(), caption_one_row(), hint()];
    let unhinted = || vec![track_row(), caption_one_row()];
    let alone = || vec![track_row()];
    first_page_that_fits(
        height,
        &[
            &whole,
            &trimmed,
            &compact,
            &bare,
            &unlabelled,
            &unhinted,
            &alone,
        ],
    )
}

/// The rows the page's own frame occupies — the built page's line count
/// ([`effort_view_lines`]). What [`effort_picker_height`] reserves under the
/// strip, and what `render_live` hands [`render_effort_picker`].
pub(super) fn effort_menu_rows(app: &App, width: u16, height: u16) -> u16 {
    u16::try_from(effort_view_lines(app, width, height).len()).unwrap_or(u16::MAX)
}

/// The inline live-region height when the `/effort` page is open, or `None`
/// when it isn't (the caller then falls back to [`live_height`]). Like every
/// sibling it **replaces** the composer — and only the composer: the
/// streaming strip keeps its rows above it, so opening `/effort` mid-turn
/// never hides the running turn. Clamped to the terminal height.
#[must_use]
pub fn effort_picker_height(app: &App, width: u16, term_height: u16) -> Option<u16> {
    app.effort_picker.as_ref()?;
    Some(super::layout::view_height(
        app,
        width,
        effort_menu_rows(app, width, term_height),
        term_height,
    ))
}

/// Render the **inline** `/effort` page into the live region, in place of
/// the composer. The page is built for the area's height, so it always fits
/// and nothing flows (`docs/architecture/view-flow.md`). Pure — `render_live` paints
/// this. See `docs/slash-commands/effort.md`.
pub fn render_effort_picker(area: Rect, buf: &mut Buffer, app: &App) {
    super::view_flow::render_framed_tail(
        area,
        buf,
        effort_view_lines(app, area.width, area.height),
    );
}
