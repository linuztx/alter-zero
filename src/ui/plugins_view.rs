//! The inline `/plugins` page (`docs/extensions/plugins.md` *The `/plugins` page*) —
//! codex's `/plugins` in this app's frame.
//!
//! The **list** is the `/skills` page's — names and states, the highlighted one
//! described beside them, or under them on a narrow terminal
//! ([`PreviewLayout`]) — in `/settings`' groups, what is installed over what is
//! not, and under the ask modal's chip strip of tabs: every plugin, the
//! installed ones, a tab per marketplace, and the add tab, whose field is the
//! search line and whose rows are the official catalogs over the row that opens
//! a field for any other source. On a short terminal it sheds rows down the
//! picker ladder, so the search line and the highlighted row stay on screen
//! (`docs/architecture/view-flow.md` *A page that sheds rows before it flows*).
//! A **plugin's** page is the `/mcp` server page's twin — fact rows over
//! numbered actions, bottom-anchored when taller than the terminal — the
//! **add** page is one field, and the **confirmation** is two actions under its
//! question.
//!
//! **Acting on the page never moves it** (`docs/extensions/plugins.md` *No
//! flicker*): the tabs keep their row whichever is showing ([`tab_clauses`]),
//! the highlighted row is described in the same number of rows whatever it is
//! ([`Card::lines`]), and a job is said in the hint's own row, once it has run
//! `PLUGINS_JOB_DELAY`. What went right is never said: the rows and pages show
//! it.
//!
//! One builder, [`plugins_build`], makes every page *with its caret*, so the
//! reserved height, the paint, the cursor seat and the flow all read the
//! same page.

use std::borrow::Cow;
use std::collections::BTreeSet;

use super::archive_view::answer_line;
use super::inline::wrap_inline;
use super::layout::text_field_width;
use super::mcp_view::{
    field_line_at, field_lines_at, linked_field_lines_at, state_field_line_at, url_field_lines_at,
};
use super::model_view::{
    PreviewLayout, RowStatus, StatusColumns, age_text, capitalized, chip, compact_page,
    compact_page_with_header, cut_rows, first_page_that_fits, fitted_hint, grouped_window,
    kept_clauses, list_counter_line, model_linked_rows, model_placeholder_row, model_rule,
    model_wrapped_rows, picker_page, placeholder_window, row_head_cols, search_field,
    view_prompt_row, visible_query,
};
use super::theme::*;
use super::wrap::{clamp_spans, cols, ellipsize, spans_cols};
use super::*;

use crate::app::{
    AddRow, PluginsConfirm, PluginsMenu, PluginsPage, PluginsTab, format_elapsed, plugin_actions,
};
use crate::plugins::{CatalogMarketplace, CatalogPlugin, SOURCE_FORMS, SUGGESTED_MARKETPLACES};
use crate::worktree::short_commit;

/// A built page, and its caret on a page that is typed into — the list's
/// search line, which is the add tab's field too, and the add page's field —
/// as `(column, page row)`. `None` on a page of actions, whose hidden cursor
/// seats on its `❯` instead.
pub(super) struct PluginsBuild {
    pub(super) lines: Vec<Line<'static>>,
    pub(super) cursor: Option<(u16, usize)>,
}

/// One block of a framed page and, when the caret sits in it, its
/// `(column, row within the block)`.
type Block = (Vec<Line<'static>>, Option<(usize, usize)>);

/// `{n} {noun}`, the noun plural for anything but one.
fn counted(n: usize, noun: &str) -> String {
    if n == 1 {
        format!("{n} {noun}")
    } else {
        format!("{n} {noun}s")
    }
}

/// A version as the page shows it: `v1.2.0`, never `vv1.2.0`.
fn version_label(version: &str) -> String {
    if version.starts_with('v') {
        version.to_string()
    } else {
        format!("v{version}")
    }
}

/// The version to show for `plugin`: the installed one, else the one its
/// marketplace offers.
fn shown_version(plugin: &CatalogPlugin) -> Option<&str> {
    plugin
        .installed
        .as_ref()
        .and_then(|state| state.version.as_deref())
        .or(plugin.version.as_deref())
}

/// What `plugin`'s marketplace has that is newer than its installed copy.
fn offered_update(plugin: &CatalogPlugin) -> String {
    plugin.version.as_deref().map_or_else(
        || PLUGINS_UPDATE_UNNAMED.to_string(),
        |version| plugins_offered(&version_label(version)),
    )
}

/// `text` with its runs of whitespace folded to single spaces — a
/// description that wraps in its manifest, or a command of several lines,
/// still fits one row.
pub(super) fn flat(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The line a running job shows — `Installing deploy… (4s · esc to
/// cancel)` — the label in the accent, the clause dim: the status line's
/// grammar. Cut at the width, never wrapped.
fn job_line(label: &str, secs: u64, width: u16) -> Line<'static> {
    clamp_spans(
        vec![
            Span::raw(MODEL_INDENT),
            Span::styled(label.to_string(), Style::new().fg(model_selected_color())),
            Span::styled(
                format!(" ({} · {PLUGINS_JOB_CANCEL})", format_elapsed(secs)),
                Style::new().fg(model_meta_color()),
            ),
        ],
        usize::from(width),
    )
}

/// The page's one status row, in the hint's own seat so it never moves the
/// page: the job running, once it has run long enough to be said; else
/// `hint`. What a job did is never said here — the rows and pages show it.
fn status_row(menu: &PluginsMenu, hint: Line<'static>, width: u16) -> Line<'static> {
    match menu.job.as_ref().filter(|_| menu.job_shown()) {
        Some(job) => job_line(&job.label, menu.job_elapsed.as_secs(), width),
        None => hint,
    }
}

/// The last failure, in red, wrapped — it is the instruction.
fn error_lines(menu: &PluginsMenu, width: u16) -> Vec<Line<'static>> {
    menu.error
        .as_deref()
        .map(|error| model_wrapped_rows(error, error_color(), width))
        .unwrap_or_default()
}

/// The status row for a page with no room for the failure's own block (the
/// compact rungs): the failure in its seat, cut to one row, above all but
/// a job that is being said.
fn compact_status_row(menu: &PluginsMenu, hint: Line<'static>, width: u16) -> Line<'static> {
    match &menu.error {
        Some(error) if !menu.job_shown() => model_placeholder_row(error, error_color(), width),
        _ => status_row(menu, hint, width),
    }
}

// ===== the list =====

/// A tab's name and, when `counted`, how many rows it lists.
fn tab_label(menu: &PluginsMenu, tab: &PluginsTab, counted: bool) -> String {
    let catalog = &menu.catalog;
    let (name, count) = match tab {
        PluginsTab::All => (PLUGINS_TAB_ALL, catalog.plugins.len()),
        PluginsTab::Installed => (PLUGINS_TAB_INSTALLED, catalog.installed_count()),
        PluginsTab::Marketplace(name) => (name.as_str(), plugins_of(menu, name).count()),
        PluginsTab::Add => return PLUGINS_TAB_ADD.to_string(),
    };
    if counted {
        format!("{name} ({count})")
    } else {
        name.to_string()
    }
}

/// The plugins the marketplace `name` lists, and the installed ones it once did.
fn plugins_of<'a>(menu: &'a PluginsMenu, name: &str) -> impl Iterator<Item = &'a CatalogPlugin> {
    menu.catalog
        .plugins
        .iter()
        .filter(move |plugin| plugin.id.marketplace == name)
}

/// The tab strip: a [`chip`] per tab, the current one lit in the accent — the
/// ask modal's strip. Tabs too wide for the terminal go without their counts,
/// which the line under the title says for the current one; those still too
/// wide show a window around the current tab, a dim `‹`/`›` saying tabs are
/// hidden on that side (codex's), so the current tab is always on screen.
fn tab_strip(menu: &PluginsMenu, width: u16) -> Line<'static> {
    let tabs = menu.tabs();
    let current = tabs.iter().position(|tab| *tab == menu.tab).unwrap_or(0);
    let room = usize::from(width).saturating_sub(cols(MODEL_INDENT));
    let gap = cols(ASK_CHIP_GAP);
    let chips = |counted: bool| -> Vec<Span<'static>> {
        tabs.iter()
            .enumerate()
            .map(|(i, tab)| chip(&tab_label(menu, tab, counted), i == current))
            .collect()
    };
    let mut strip = chips(true);
    if spans_cols(&strip) + gap * (strip.len() - 1) > room {
        strip = chips(false);
    }
    let span = |lo: usize, hi: usize| {
        let mut total = spans_cols(&strip[lo..=hi]) + gap * (hi - lo);
        if lo > 0 {
            total += cols(PLUGINS_STRIP_MORE_LEFT) + 1;
        }
        if hi + 1 < strip.len() {
            total += 1 + cols(PLUGINS_STRIP_MORE_RIGHT);
        }
        total
    };
    let (mut lo, mut hi) = (current, current);
    loop {
        let mut grew = false;
        if hi + 1 < strip.len() && span(lo, hi + 1) <= room {
            hi += 1;
            grew = true;
        }
        if lo > 0 && span(lo - 1, hi) <= room {
            lo -= 1;
            grew = true;
        }
        if !grew {
            break;
        }
    }
    let dim = Style::new().fg(model_meta_color());
    let mut spans = vec![Span::raw(MODEL_INDENT)];
    if lo > 0 {
        spans.push(Span::styled(format!("{PLUGINS_STRIP_MORE_LEFT} "), dim));
    }
    for (i, chip) in strip.iter().enumerate().take(hi + 1).skip(lo) {
        if i > lo {
            spans.push(Span::raw(ASK_CHIP_GAP));
        }
        spans.push(chip.clone());
    }
    if hi + 1 < strip.len() {
        spans.push(Span::styled(format!(" {PLUGINS_STRIP_MORE_RIGHT}"), dim));
    }
    clamp_spans(spans, usize::from(width))
}

/// A dim line of facts, each clause with the order it gives way in where the
/// row is too narrow for them all ([`kept_clauses`]).
type Clauses = Vec<(String, u8)>;

/// `clauses` on one row of `room` columns.
fn clause_row(clauses: &Clauses, room: usize) -> String {
    let clauses: Vec<(&str, u8)> = clauses
        .iter()
        .map(|(clause, rank)| (clause.as_str(), *rank))
        .collect();
    ellipsize(&kept_clauses(&clauses, FOOTER_SEPARATOR, room), room)
}

/// Where a marketplace comes from, in as few words as add it: a GitHub
/// repository as `owner/repo@ref`, any other address without its scheme, a
/// directory as its path. An address that is not `https` keeps its scheme.
fn market_address(app: &App, market: &CatalogMarketplace) -> String {
    if !market.git {
        return app.path_display().display(&market.source);
    }
    let (url, pin) = match market.source.split_once('#') {
        Some((url, pin)) => (url, Some(pin)),
        None => (market.source.as_str(), None),
    };
    let url = url.strip_prefix("https://").unwrap_or(url);
    let url = url.strip_suffix(".git").unwrap_or(url);
    match (url.strip_prefix("github.com/"), pin) {
        (Some(repo), Some(pin)) => format!("{repo}@{pin}"),
        (Some(repo), None) => repo.to_string(),
        (None, Some(pin)) => format!("{url}#{pin}"),
        (None, None) => url.to_string(),
    }
}

/// What a marketplace holds, how long ago it was read, where it comes from and
/// the commit it is at — or, for one found and never added, that it was
/// (`docs/config/agents-dir.md`). One that would not read has no count.
fn market_clauses(app: &App, menu: &PluginsMenu, market: &CatalogMarketplace) -> Clauses {
    let total = plugins_of(menu, &market.name).count();
    let mut clauses = Vec::new();
    if let Some(found_in) = market.found {
        clauses.push((plugins_found(found_in.phrase()), 0));
        if market.error.is_none() {
            clauses.push((counted(total, "plugin"), 2));
        }
    } else if market.error.is_none() {
        let installed = plugins_of(menu, &market.name)
            .filter(|plugin| plugin.installed.is_some())
            .count();
        clauses.push((plugins_installed_count(installed, total), 0));
    }
    if let Some(at) = market.updated_at.filter(|_| menu.now > 0) {
        clauses.push((plugins_updated(&age_text(menu.now - at)), 2));
    }
    clauses.push((market_address(app, market), 1));
    if let Some(commit) = &market.revision {
        clauses.push((short_commit(commit).to_string(), 3));
    }
    clauses
}

/// The dim line under the title: what the current tab holds, or while there is
/// nothing to count what goes there. One row on every tab, whatever it says, so
/// ←/→ never move the strip under it.
fn tab_clauses(app: &App, menu: &PluginsMenu) -> Clauses {
    let catalog = &menu.catalog;
    let installed = catalog.installed_count();
    let about = |words: &str| vec![(words.to_string(), 0)];
    match &menu.tab {
        PluginsTab::All if catalog.marketplaces.is_empty() && catalog.plugins.is_empty() => {
            about(PLUGINS_ABOUT)
        }
        PluginsTab::All => vec![
            (plugins_installed_count(installed, catalog.plugins.len()), 0),
            (counted(catalog.marketplaces.len(), "marketplace"), 1),
        ],
        PluginsTab::Installed if installed == 0 => about(PLUGINS_ABOUT),
        PluginsTab::Installed => {
            let on = catalog.plugins.iter().filter(|p| p.is_enabled()).count();
            let updates = catalog.plugins.iter().filter(|p| has_update(p)).count();
            let mut clauses = vec![(plugins_on_count(on, installed), 0)];
            if updates > 0 {
                clauses.push((plugins_available(&counted(updates, "update")), 1));
            }
            clauses
        }
        PluginsTab::Marketplace(_) => menu.current_marketplace().map_or_else(
            || about(PLUGINS_ABOUT),
            |market| market_clauses(app, menu, market),
        ),
        PluginsTab::Add => about(PLUGINS_ADD_ABOUT),
    }
}

/// What is wrong with the marketplace showing: why its catalog would not read,
/// red, or how many of its entries it skipped, amber, with the first one's
/// reason — wrapped, being the fix, but bounded.
fn market_notes(menu: &PluginsMenu, width: u16) -> Vec<Line<'static>> {
    let Some(market) = menu.current_marketplace() else {
        return Vec::new();
    };
    let (note, color) = match (&market.error, market.notes.first()) {
        (Some(error), _) => (format!("{PLUGINS_MARKET_BROKEN}{error}"), error_color()),
        (None, Some(first)) => {
            // Without the parser's own `entry 4 skipped:` lead-in.
            let reason = first
                .split_once(" skipped: ")
                .filter(|(lead, _)| lead.starts_with("entry "))
                .map_or(first.as_str(), |(_, reason)| reason);
            let skipped = match market.notes.len() {
                1 => "1 entry".to_string(),
                n => format!("{n} entries"),
            };
            (plugins_skipped(&skipped, reason), ask_warning_color())
        }
        (None, None) => return Vec::new(),
    };
    cut_rows(
        model_wrapped_rows(&note, color, width),
        PLUGINS_NOTE_MAX_ROWS,
        width,
    )
}

/// The list's header: the title over the tab's line, the notes about the whole
/// page (plugins off for the session, a `plugins.json` that will not parse) —
/// wrapped, since their tails are the fix — and under a gap the tab strip,
/// with what is wrong with the marketplace showing under another.
fn header_lines(app: &App, menu: &PluginsMenu, width: u16) -> Vec<Line<'static>> {
    let room = usize::from(width).saturating_sub(cols(MODEL_INDENT));
    let facts = clause_row(&tab_clauses(app, menu), room);
    let mut lines = vec![
        super::header::page_title_line(PLUGINS_TITLE, width),
        model_placeholder_row(&facts, model_meta_color(), width),
    ];
    if !menu.session_enabled {
        lines.extend(model_wrapped_rows(
            PLUGINS_SESSION_OFF,
            error_color(),
            width,
        ));
    }
    if let Some(error) = menu.catalog.error.as_deref() {
        lines.extend(model_wrapped_rows(error, error_color(), width));
    }
    lines.push(Line::default());
    lines.push(tab_strip(menu, width));
    let notes = market_notes(menu, width);
    if !notes.is_empty() {
        lines.push(Line::default());
        lines.extend(notes);
    }
    lines
}

/// Is `plugin` installed, with a newer copy in its marketplace?
fn has_update(plugin: &CatalogPlugin) -> bool {
    plugin.installed.as_ref().is_some_and(|state| state.update)
}

/// A plugin's status in the list, the word in `/settings`' two tones: light
/// for one that is in use, dim for one that is off. An update is the status of
/// a plugin that is on: one that is off is off first. One that can be installed
/// has none, being under the heading that says so.
fn plugin_status(plugin: &CatalogPlugin) -> Option<RowStatus> {
    let lit = settings_value_color();
    let off = settings_value_off_color();
    let dim = model_meta_color();
    let (mark, mark_color, words, words_color) = match &plugin.installed {
        Some(state) if state.error.is_some() => {
            (PLUGINS_BROKEN_MARK, tool_fail_color(), PLUGINS_BROKEN, lit)
        }
        Some(state) if !state.enabled => (PLUGINS_DISABLED_MARK, dim, PLUGINS_DISABLED, off),
        Some(state) if state.update => (
            PLUGINS_UPDATE_MARK,
            ask_warning_color(),
            PLUGINS_UPDATE,
            lit,
        ),
        Some(_) => (
            PLUGINS_ENABLED_MARK,
            model_active_color(),
            PLUGINS_ENABLED,
            lit,
        ),
        None if plugin.unavailable.is_some() => {
            (PLUGINS_UNAVAILABLE_MARK, dim, PLUGINS_UNAVAILABLE, off)
        }
        None => return None,
    };
    Some(RowStatus {
        mark,
        mark_color,
        words: words.to_string(),
        words_color,
    })
}

/// The names more than one of `plugins` has — the same plugin in two
/// marketplaces, which its row's name must tell apart ([`row_name`]).
fn shared_names<'a>(plugins: impl Iterator<Item = &'a CatalogPlugin>) -> BTreeSet<&'a str> {
    let mut seen = BTreeSet::new();
    plugins
        .map(|plugin| plugin.id.name.as_str())
        .filter(|name| !seen.insert(*name))
        .collect()
}

/// The name a plugin's row shows: its own, or the whole `name@marketplace`
/// where another one listed has it too.
fn row_name<'a>(plugin: &'a CatalogPlugin, shared: &BTreeSet<&str>) -> Cow<'a, str> {
    if shared.contains(plugin.id.name.as_str()) {
        Cow::Owned(plugin.id.key())
    } else {
        Cow::Borrowed(&plugin.id.name)
    }
}

/// The plugin list's columns at `width`: the widest name of the whole catalog,
/// within [`PLUGINS_NAME_COLS`], and the longest status there is — so no tab,
/// search, toggle or scroll moves what is beside them.
fn plugin_columns(plugins: &[CatalogPlugin], width: u16) -> StatusColumns {
    let (least, most) = PLUGINS_NAME_COLS;
    let shared = shared_names(plugins.iter());
    let widest = plugins
        .iter()
        .map(|plugin| cols(&row_name(plugin, &shared)))
        .max()
        .unwrap_or(0);
    StatusColumns {
        name: widest.min(usize::from(width / 4).clamp(least, most)),
        status: PLUGINS_STATUS_COLS,
    }
}

/// The add tab's columns: the widest source it offers and `✔ added`.
fn add_columns() -> StatusColumns {
    let sources = SUGGESTED_MARKETPLACES.iter().map(|s| cols(s.source));
    StatusColumns {
        name: sources.max().unwrap_or(0).max(cols(PLUGINS_ADD_ROW)),
        status: PLUGINS_ADD_STATUS_COLS,
    }
}

/// An add-tab row's name and status: the typed source, an official catalog's,
/// or the words that open a field for any other.
fn add_row<'a>(menu: &PluginsMenu, row: &'a AddRow) -> (Cow<'a, str>, Option<RowStatus>) {
    match row {
        AddRow::Typed(text) => (Cow::Borrowed(text), None),
        AddRow::Other => (Cow::Borrowed(PLUGINS_ADD_ROW), None),
        AddRow::Suggestion(suggestion) => {
            let added = menu.is_added(suggestion).then(|| RowStatus {
                mark: PLUGINS_ENABLED_MARK,
                mark_color: model_active_color(),
                words: PLUGINS_ADDED.to_string(),
                words_color: settings_value_color(),
            });
            (Cow::Borrowed(suggestion.source), added)
        }
    }
}

/// `text` on one row of `room` columns, cut after its last clause that fits
/// whole: `Adds 1 skill · 3 commands…`, never a count cut to its first digit.
fn cut_after_a_clause(text: &str, room: usize) -> String {
    if cols(text) <= room {
        return text.to_string();
    }
    let mut kept = text;
    while let Some((head, _)) = kept.rsplit_once(FOOTER_SEPARATOR) {
        let cut = format!("{head}{STATUS_ELLIPSIS}");
        if cols(&cut) <= room {
            return cut;
        }
        kept = head;
    }
    ellipsize(text, room)
}

/// A status that is its `words`, with no mark.
fn plain_status(words: String, color: Color) -> RowStatus {
    RowStatus {
        mark: "",
        mark_color: color,
        words,
        words_color: color,
    }
}

/// `status` wrapped to `width`, its words hanging beside its mark.
fn status_rows(status: &RowStatus, width: u16) -> Vec<Line<'static>> {
    let lead = match cols(status.mark) {
        0 => 0,
        mark => mark + 1,
    };
    let room = usize::from(width).saturating_sub(lead).max(1);
    let ink = Style::new().fg(status.words_color);
    wrap_text(&status.words, u16::try_from(room).unwrap_or(u16::MAX))
        .into_iter()
        .enumerate()
        .map(|(i, words)| {
            let mut spans = Vec::with_capacity(3);
            if i == 0 && lead > 0 {
                spans.push(Span::styled(
                    status.mark,
                    Style::new().fg(status.mark_color),
                ));
                spans.push(Span::raw(" "));
            } else if lead > 0 {
                spans.push(Span::raw(" ".repeat(lead)));
            }
            spans.push(Span::styled(words, ink));
            Line::from(spans)
        })
        .collect()
}

/// One row of the list: a plugin's or, on the add tab, a source's.
enum ListRow<'a> {
    Plugin(&'a CatalogPlugin),
    Source(AddRow),
}

/// The highlighted row, described: beside the list, or under it on a narrow
/// terminal ([`Card::lines`]).
struct Card {
    title: String,
    /// Under the title, dim.
    facts: Clauses,
    /// What stands in the way of using it, or that there is a newer copy.
    state: Option<RowStatus>,
    /// What it does, and the ink for it.
    about: (String, Color),
    /// What it adds, or what choosing it does.
    closing: Option<String>,
}

impl Card {
    /// A plugin's: its version, marketplace and author under its name; why it
    /// is not loaded or cannot be had, or that it has an update; what it does;
    /// and what it adds. One that is not loaded adds nothing now, and one that
    /// cannot be installed never will.
    fn of_plugin(plugin: &CatalogPlugin) -> Self {
        let mut facts = Vec::with_capacity(3);
        if let Some(version) = shown_version(plugin) {
            facts.push((version_label(version), 1));
        }
        facts.push((plugin.id.marketplace.clone(), 0));
        if let Some(author) = &plugin.author {
            facts.push((plugins_author(&flat(author)), 2));
        }
        let error = plugin.installed.as_ref().and_then(|s| s.error.as_deref());
        let state = if let Some(error) = error {
            Some(plain_status(capitalized(error), error_color()))
        } else if has_update(plugin) {
            let offered = offered_update(plugin);
            Some(RowStatus {
                mark: PLUGINS_UPDATE_MARK,
                mark_color: ask_warning_color(),
                // A version keeps its lower-case `v`.
                words: if plugin.version.is_some() {
                    offered
                } else {
                    capitalized(&offered)
                },
                words_color: mcp_detail_state_color(),
            })
        } else {
            let reason = plugin.unavailable.as_deref();
            reason.map(|reason| plain_status(capitalized(reason), model_meta_color()))
        };
        let about = match plugin.description.as_deref().map(flat) {
            Some(text) if !text.is_empty() => (text, model_id_color()),
            _ => (PLUGINS_NO_DESCRIPTION.to_string(), model_meta_color()),
        };
        let closing = match &plugin.components {
            _ if error.is_some() => None,
            Some(summary) => Some(plugins_adds(&summary.line())),
            None if plugin.unavailable.is_some() => None,
            None => Some(PLUGINS_CONTENTS_LATER.to_string()),
        };
        Self {
            title: plugin.title().to_string(),
            facts,
            state,
            about,
            closing,
        }
    }

    /// An add-tab row's: an official catalog by what adding it does or, once
    /// it is added, by what it holds; any other source by the forms one takes.
    fn of_source(app: &App, menu: &PluginsMenu, row: &AddRow) -> Self {
        let any = |title: &str, facts: &str| Self {
            title: title.to_string(),
            facts: vec![(facts.to_string(), 0)],
            state: None,
            about: (PLUGINS_ADD_BLURB.to_string(), model_id_color()),
            closing: Some(PLUGINS_ADD_PIN.to_string()),
        };
        let suggestion = match row {
            AddRow::Typed(text) => return any(text, PLUGINS_ADD_TYPED),
            AddRow::Other => return any(PLUGINS_ADD_TITLE, SOURCE_FORMS),
            AddRow::Suggestion(suggestion) => suggestion,
        };
        let title = suggestion.description.to_string();
        let Some(market) = menu.marketplace(suggestion.name) else {
            return Self {
                title,
                facts: vec![(format!("github.com/{}", suggestion.source), 0)],
                state: None,
                about: (plugins_adds_tab(suggestion.name), model_id_color()),
                closing: Some(PLUGINS_ADD_NOTHING_YET.to_string()),
            };
        };
        Self {
            title,
            facts: market_clauses(app, menu, market),
            state: market
                .error
                .as_ref()
                .map(|why| plain_status(format!("{PLUGINS_MARKET_BROKEN}{why}"), error_color())),
            about: match market.description.as_deref().map(flat) {
                Some(text) if !text.is_empty() => (text, model_id_color()),
                _ => (PLUGINS_NO_DESCRIPTION.to_string(), model_meta_color()),
            },
            closing: Some(plugins_listed_on(suggestion.name)),
        }
    }

    /// The card in `rows` rows: the title over its facts, what stands in the
    /// way, what it does, cut to the rows left, and the closing line, with a
    /// gap over the middle, one under it and one inside it, given in that
    /// order. The gap over the middle is there whatever it says, so ↑/↓ change
    /// the words and not where they start; on a short terminal it goes before
    /// the text does, and the closing line last. The card fills
    /// [`PLUGINS_CARD_ROWS`] rows or fewer whatever it says, so the page is one
    /// height at every selection and its blank rows never stack over the hint;
    /// of more, which it is given beside a longer list, it takes what it needs.
    fn lines(&self, rows: usize, width: u16) -> Vec<Line<'static>> {
        let columns = usize::from(width);
        let dim = Style::new().fg(model_meta_color());
        let row = |text: &str, style| Line::from(Span::styled(ellipsize(text, columns), style));
        let bold = Style::new().add_modifier(Modifier::BOLD);
        let mut lines = vec![
            row(&self.title, bold),
            row(&clause_row(&self.facts, columns), dim),
        ];
        let closing = self
            .closing
            .as_deref()
            .filter(|_| rows > usize::from(PLUGINS_CARD_MIN_ROWS));
        let room = rows.saturating_sub(lines.len() + usize::from(closing.is_some()));
        let over = usize::from(room > 2);
        let state = self
            .state
            .as_ref()
            .map_or_else(Vec::new, |state| status_rows(state, width));
        let state = cut_rows(state, room - over, width);
        let (words, ink) = &self.about;
        let about = status_rows(&plain_status(words.clone(), *ink), width);
        let about = cut_rows(about, room - over - state.len(), width);
        let mut spare = room - state.len() - about.len();
        let mut gap = |wanted: bool| {
            let given = usize::from(wanted && spare > 0);
            spare -= given;
            std::iter::repeat_n(Line::default(), given)
        };
        let over = gap(true);
        let under = gap(closing.is_some());
        let between = gap(!state.is_empty() && !about.is_empty());
        lines.extend(over);
        lines.extend(state);
        lines.extend(between);
        lines.extend(about);
        lines.extend(under);
        lines.extend(closing.map(|text| row(&cut_after_a_clause(text, columns), dim)));
        lines
    }
}

/// What the list shows where it has no row: a search that matched nothing, or
/// an empty tab, naming where to go next.
fn placeholder_lines(menu: &PluginsMenu, width: u16) -> Vec<Line<'static>> {
    let words = if !menu.query.is_empty() {
        PLUGINS_NO_MATCH
    } else if menu.catalog.plugins.is_empty() && menu.current_marketplace().is_none() {
        PLUGINS_NONE_LISTED
    } else if menu.tab == PluginsTab::Installed {
        PLUGINS_NONE_INSTALLED
    } else {
        PLUGINS_NONE_HERE
    };
    model_wrapped_rows(words, model_meta_color(), width)
}

/// The list's hint, saying what the keys do now: a move while there is
/// somewhere to go, Space only on a plugin it turns on or off, on a
/// marketplace's tab its own two keys — Ctrl+U for a git one, the only kind
/// there is to fetch again, and Ctrl+R for one that was added — and what Esc
/// does, which empties the search before it closes the page.
fn list_hint(
    menu: &PluginsMenu,
    rows: &[ListRow<'_>],
    selected: usize,
    width: u16,
) -> Line<'static> {
    let market = menu.current_marketplace();
    let mut clauses = Vec::with_capacity(7);
    if rows.len() > 1 {
        clauses.push(PLUGINS_HINT_MOVE);
    }
    clauses.push(if market.is_some() {
        PLUGINS_HINT_TABS_MARKET
    } else {
        PLUGINS_HINT_TABS
    });
    match rows.get(selected) {
        None => {}
        Some(ListRow::Plugin(plugin)) => {
            clauses.push(PLUGINS_HINT_OPEN);
            clauses.extend(plugin.installed.as_ref().map(|state| {
                if state.enabled {
                    PLUGINS_HINT_DISABLE
                } else {
                    PLUGINS_HINT_ENABLE
                }
            }));
        }
        Some(ListRow::Source(row)) => clauses.push(match row {
            AddRow::Suggestion(suggestion) if !menu.is_added(suggestion) => PLUGINS_HINT_ADD,
            AddRow::Typed(_) => PLUGINS_HINT_ADD,
            // An added catalog's tab, or the page with a field for any other.
            AddRow::Suggestion(_) | AddRow::Other => PLUGINS_HINT_OPEN,
        }),
    }
    if let Some(market) = market {
        if market.git {
            clauses.push(PLUGINS_HINT_REFRESH);
        }
        // One found and never added has nothing to remove
        // (`docs/config/agents-dir.md`).
        if market.found.is_none() {
            clauses.push(PLUGINS_HINT_REMOVE);
        }
    }
    clauses.push(if menu.query.is_empty() {
        MODEL_CLOSE_HINT
    } else {
        MODEL_CLEAR_HINT
    });
    fitted_hint(&clauses, width)
}

/// How many rows of the list, its headings among them, and how many of the
/// highlighted row's card a page shows: the whole page's, then what a shorter
/// terminal takes it down to, a row at a time, before the page turns compact.
/// Beside the list the two shrink together; under it the card gives way first.
fn shares(beside: bool) -> Vec<(u16, u16)> {
    if beside {
        return (COMPACT_LIST_ROWS..=PLUGINS_BESIDE_MAX_ROWS)
            .rev()
            .map(|listed| (listed, PLUGINS_CARD_ROWS.min(listed + 1)))
            .collect();
    }
    let described = (PLUGINS_CARD_MIN_ROWS..=PLUGINS_CARD_ROWS).rev();
    let listed = (COMPACT_LIST_ROWS..PLUGINS_MENU_MAX_ROWS).rev();
    described
        .map(|card| (PLUGINS_MENU_MAX_ROWS, card))
        .chain(listed.map(|listed| (listed, PLUGINS_CARD_MIN_ROWS)))
        .collect()
}

/// The list page, the first of its pages that fits `height` rows
/// ([`first_page_that_fits`]) — the picker ladder:
///
/// 1. the **whole** page: the header ([`header_lines`]), the `❯` search line,
///    the list over its `(n/total)` counter, the highlighted row's [`Card`]
///    beside it or under it, the last failure, the status row;
/// 2. the same with fewer rows of the list and the card ([`shares`]);
/// 3. the **compact** page with the header kept: three rows between the
///    reserved `↑`/`↓` slots ([`compact_page_with_header`]);
/// 4. the compact page under the **tab strip** alone — the tabs outlast
///    the title, since ←/→ still move between them;
/// 5. the header-less compact page and its rungs ([`compact_page`]), down
///    to the search line alone.
///
/// The status row is always one row in the hint's seat (`status_row`):
/// what runs and what happened never move the page.
fn list_page(app: &App, menu: &PluginsMenu, width: u16, height: u16) -> Vec<Line<'static>> {
    let adding = menu.tab == PluginsTab::Add;
    let rows: Vec<ListRow<'_>> = if adding {
        menu.add_rows().into_iter().map(ListRow::Source).collect()
    } else {
        menu.plugin_rows()
            .into_iter()
            .map(ListRow::Plugin)
            .collect()
    };
    let selected = menu.selected.min(rows.len().saturating_sub(1));
    let header = header_lines(app, menu, width);
    let tabs = [tab_strip(menu, width)];
    let placeholder = if adding {
        PLUGINS_SOURCE_PLACEHOLDER
    } else {
        PLUGINS_SEARCH_PLACEHOLDER
    };
    let search = search_field(&menu.query, placeholder, width);
    let hint = list_hint(menu, &rows, selected, width);
    let mut tail = error_lines(menu, width);
    if !tail.is_empty() {
        tail.push(Line::default());
    }
    tail.push(status_row(menu, hint.clone(), width));
    let compact_tail = [compact_status_row(menu, hint, width)];
    let page = |mut body: Vec<Line<'static>>| {
        body.extend(tail.iter().cloned());
        picker_page(&header, &search, body, width)
    };
    let Some(highlighted) = rows.get(selected) else {
        let block = placeholder_lines(menu, width);
        let window = |max| placeholder_window(&block, max);
        return first_page_that_fits(
            height,
            &[
                &|| {
                    let mut body = vec![Line::default()];
                    body.extend(block.iter().cloned());
                    body.push(Line::default());
                    page(body)
                },
                &|| compact_page_with_header(&tabs, &search, &window, &compact_tail, width),
                &|| compact_page(height, &search, &window, &compact_tail, width),
            ],
        );
    };

    let (columns, min_cols) = if adding {
        (add_columns(), PLUGINS_ADD_PREVIEW_MIN_COLS)
    } else {
        (
            plugin_columns(&menu.catalog.plugins, width),
            PLUGINS_PREVIEW_MIN_COLS,
        )
    };
    let layout = PreviewLayout {
        list_cols: row_head_cols() + columns.name + SETTINGS_VALUE_GAP + columns.status,
        gap: THEME_PREVIEW_GAP,
        min_cols,
    };
    let beside = layout.fits_beside(width);
    let shared = shared_names(rows.iter().filter_map(|row| match row {
        ListRow::Plugin(plugin) => Some(*plugin),
        ListRow::Source(_) => None,
    }));
    // On the tab of the installed ones a heading would only repeat its name.
    let group = |i: usize| match &rows[i] {
        ListRow::Plugin(_) if menu.tab == PluginsTab::Installed => None,
        ListRow::Plugin(plugin) if plugin.installed.is_some() => Some(PLUGINS_GROUP_INSTALLED),
        ListRow::Plugin(_) => Some(PLUGINS_GROUP_AVAILABLE),
        ListRow::Source(_) => None,
    };
    let window = |max: usize, width: u16| {
        let row = |i: usize| {
            let (name, status) = match &rows[i] {
                ListRow::Plugin(plugin) => (row_name(plugin, &shared), plugin_status(plugin)),
                ListRow::Source(row) => add_row(menu, row),
            };
            columns.row(&name, status.as_ref(), i == selected, width)
        };
        grouped_window(rows.len(), &group, &row, selected, max, width)
    };
    let card = match highlighted {
        ListRow::Plugin(plugin) => Card::of_plugin(plugin),
        ListRow::Source(row) => Card::of_source(app, menu, row),
    };
    let whole = |(listed, described): (u16, u16)| {
        let list = |width: u16| {
            let (_, mut list, _) = window(usize::from(listed), width);
            list.push(list_counter_line(selected, rows.len()));
            list
        };
        let mut described = usize::from(described);
        if beside {
            described = described.max(list(width).len());
        }
        page(layout.body(width, &list, &|width| card.lines(described, width)))
    };
    let shortened = || {
        let mut page = Vec::new();
        for share in shares(beside) {
            page = whole(share);
            if page.len() <= usize::from(height) {
                break;
            }
        }
        page
    };
    let compact = |max| window(max, width);
    first_page_that_fits(
        height,
        &[
            &shortened,
            &|| compact_page_with_header(&header, &search, &compact, &compact_tail, width),
            &|| compact_page_with_header(&tabs, &search, &compact, &compact_tail, width),
            &|| compact_page(height, &search, &compact, &compact_tail, width),
        ],
    )
}

// ===== the detail pages =====

/// `blocks` framed: the top rule, the non-empty blocks one blank row apart,
/// the bottom rule — no blank row hugging either rule (`docs/architecture/view-flow.md`
/// *The frame hugs its content*) — with the caret of the block that has it.
fn framed(blocks: Vec<Block>, width: u16) -> PluginsBuild {
    let mut lines = vec![model_rule(width)];
    let mut cursor = None;
    for (i, (block, seat)) in blocks
        .into_iter()
        .filter(|(block, _)| !block.is_empty())
        .enumerate()
    {
        if i > 0 {
            lines.push(Line::default());
        }
        if let Some((col, row)) = seat {
            cursor = Some((u16::try_from(col).unwrap_or(u16::MAX), lines.len() + row));
        }
        lines.extend(block);
    }
    lines.push(model_rule(width));
    PluginsBuild { lines, cursor }
}

/// A page's closing blocks: why the last job failed, then the status row —
/// the job or the key hint, in one seat, so acting on the page never moves
/// it. The hint is its `clauses`, fitted to the width.
fn closing_blocks(menu: &PluginsMenu, clauses: &[(&str, u8)], width: u16) -> [Block; 2] {
    let hint = fitted_hint(clauses, width);
    [
        (error_lines(menu, width), None),
        (vec![status_row(menu, hint, width)], None),
    ]
}

/// What leads the line under a plugin's name on its page: the mark in its
/// state's colour before what the state means here.
fn plugin_state(plugin: &CatalogPlugin) -> (&'static str, Color, &'static str) {
    match &plugin.installed {
        Some(state) if state.error.is_some() => (
            PLUGINS_BROKEN_MARK,
            tool_fail_color(),
            "installed, but not loaded",
        ),
        Some(state) if state.enabled => (
            PLUGINS_ENABLED_MARK,
            model_active_color(),
            "enabled in this directory",
        ),
        Some(_) => (
            PLUGINS_DISABLED_MARK,
            model_meta_color(),
            "disabled in this directory",
        ),
        None if plugin.unavailable.is_some() => (
            PLUGINS_UNAVAILABLE_MARK,
            model_meta_color(),
            "cannot be installed",
        ),
        None => (PLUGINS_AVAILABLE_MARK, model_meta_color(), "not installed"),
    }
}

/// A page's numbered actions ([`answer_line`]).
fn answers(labels: &[&str], selected: usize, width: u16) -> Vec<Line<'static>> {
    labels
        .iter()
        .enumerate()
        .map(|(i, label)| answer_line(i, label, i == selected, width))
        .collect()
}

/// The gap between a fact's label and its value on a plugin's page.
const FACT_LABEL_GAP: usize = 2;

/// One fact row of a plugin's page, before the page knows its label
/// column — which is the widest label it shows, not `/mcp`'s.
enum Fact {
    /// A bounded value on one row.
    Line(&'static str, String, Style),
    /// A value read whole: wrapped under its label.
    Wrapped(&'static str, String, Style),
    /// A value with addresses in it, each a link to itself.
    Linked(&'static str, String, Style),
    /// An address, a link to itself.
    Url(&'static str, String, Style),
    /// A mark in its colour over words.
    State(&'static str, &'static str, Color, String),
}

impl Fact {
    fn label(&self) -> &'static str {
        match self {
            Self::Line(label, ..)
            | Self::Wrapped(label, ..)
            | Self::Linked(label, ..)
            | Self::Url(label, ..)
            | Self::State(label, ..) => label,
        }
    }

    /// The fact's rows, its value at column `col` past the inset.
    fn lines(self, col: usize, width: u16) -> Vec<Line<'static>> {
        match self {
            Self::Line(label, value, style) => {
                vec![field_line_at(col, label, &value, style, width)]
            }
            Self::Wrapped(label, value, style) => field_lines_at(col, label, &value, style, width),
            Self::Linked(label, value, style) => {
                linked_field_lines_at(col, label, &value, style, width)
            }
            Self::Url(label, value, style) => url_field_lines_at(col, label, &value, style, width),
            Self::State(label, mark, color, words) => {
                vec![state_field_line_at(col, label, mark, color, &words, width)]
            }
        }
    }
}

/// `clauses` laid out ` · `-separated in rows of `width`, each row inset:
/// a clause that does not fit after the one before it starts the next row
/// whole — never `… · by` over `42Crunch` — and only a clause wider than a
/// row is broken across rows.
fn clause_lines(clauses: Vec<Vec<Span<'static>>>, width: u16) -> Vec<Line<'static>> {
    let room = usize::from(width).saturating_sub(cols(MODEL_INDENT)).max(1);
    let dim = Style::new().fg(model_meta_color());
    let mut rows: Vec<Vec<Span<'static>>> = Vec::new();
    let mut row: Vec<Span<'static>> = Vec::new();
    let mut used = 0;
    for clause in clauses {
        let size: usize = clause.iter().map(|span| cols(&span.content)).sum();
        if used > 0 && used + cols(FOOTER_SEPARATOR) + size <= room {
            row.push(Span::styled(FOOTER_SEPARATOR, dim));
            row.extend(clause);
            used += cols(FOOTER_SEPARATOR) + size;
            continue;
        }
        if !row.is_empty() {
            rows.push(std::mem::take(&mut row));
        }
        if size <= room {
            used = size;
            row = clause;
        } else {
            let segments: Vec<(String, Style)> = clause
                .iter()
                .map(|span| (span.content.to_string(), span.style))
                .collect();
            let mut pieces = wrap_inline(&segments, u16::try_from(room).unwrap_or(u16::MAX));
            row = pieces.pop().unwrap_or_default();
            used = row.iter().map(|span| cols(&span.content)).sum();
            rows.extend(pieces);
        }
    }
    if !row.is_empty() {
        rows.push(row);
    }
    rows.into_iter()
        .map(|row| {
            let mut spans = vec![Span::raw(MODEL_INDENT)];
            spans.extend(row);
            Line::from(spans)
        })
        .collect()
}

/// A plugin's page: its name, then its state leading the line under it —
/// beside its id, version and author, broken between those clauses — and
/// its description, its addresses links; the facts on a label column of
/// their own: an update, format, source, where it loads from, homepage,
/// category and each kind of component by name; why it cannot be installed
/// or was not loaded, the trust warning for one not installed that runs or
/// may run something, what reading it said; then the numbered actions its
/// state affords.
fn plugin_page(app: &App, menu: &PluginsMenu, plugin: &CatalogPlugin, width: u16) -> PluginsBuild {
    let value = Style::new().fg(mcp_detail_value_color());
    let names = Style::new().fg(mcp_detail_state_color());
    let dim = Style::new().fg(model_meta_color());

    let mut head = vec![super::header::page_title_line(plugin.title(), width)];
    let (mark, mark_color, state) = plugin_state(plugin);
    let mut clauses = vec![
        vec![
            Span::styled(mark, Style::new().fg(mark_color)),
            Span::raw(" "),
            Span::styled(state, names),
        ],
        vec![Span::styled(plugin.id.key(), dim)],
    ];
    if let Some(version) = shown_version(plugin) {
        clauses.push(vec![Span::styled(version_label(version), dim)]);
    }
    if let Some(author) = &plugin.author {
        clauses.push(vec![Span::styled(plugins_author(author), dim)]);
    }
    head.extend(clause_lines(clauses, width));
    if let Some(description) = plugin
        .description
        .as_deref()
        .filter(|d| !d.trim().is_empty())
    {
        head.push(Line::default());
        head.extend(model_linked_rows(
            description,
            mcp_description_color(),
            width,
        ));
    }

    let mut facts = Vec::new();
    if has_update(plugin) {
        facts.push(Fact::State(
            "Update:",
            PLUGINS_UPDATE_MARK,
            ask_warning_color(),
            offered_update(plugin),
        ));
    }
    if let Some(format) = plugin.format {
        facts.push(Fact::Line("Format:", format.label().to_string(), value));
    }
    facts.push(Fact::Linked("Source:", plugin.source.clone(), value));
    // Loaded in place: its folder in its marketplace is the plugin.
    if plugin
        .installed
        .as_ref()
        .is_some_and(|state| state.in_place)
    {
        let folder = menu.marketplace(&plugin.id.marketplace).map_or_else(
            || std::path::PathBuf::from(&plugin.source),
            |market| market.root.join(plugin.source.trim_start_matches("./")),
        );
        let shown = app.path_display().display(&folder.display().to_string());
        facts.push(Fact::Wrapped("Loads from:", shown, value));
    }
    if let Some(homepage) = &plugin.homepage {
        facts.push(Fact::Url("Homepage:", homepage.clone(), value));
    }
    if let Some(category) = &plugin.category {
        facts.push(Fact::Line("Category:", category.clone(), value));
    }
    match &plugin.components {
        Some(summary) => {
            let kinds = [
                ("Skills:", &summary.skills),
                ("Commands:", &summary.commands),
                ("Agents:", &summary.agents),
                ("Hooks:", &summary.hooks),
                ("MCP servers:", &summary.servers),
            ];
            let mut any = false;
            for (label, list) in kinds {
                if !list.is_empty() {
                    any = true;
                    facts.push(Fact::Wrapped(label, list.join(", "), names));
                }
            }
            if !any {
                facts.push(Fact::Line("Contents:", summary.line(), value));
            }
            if !summary.unused.is_empty() {
                facts.push(Fact::Wrapped(
                    "Not used here:",
                    summary.unused.join(", "),
                    value,
                ));
            }
        }
        // What is wrong with one that would not read, or that nothing can
        // install, is said under the facts.
        None if plugin.installed.is_some() || plugin.unavailable.is_some() => {}
        None => facts.push(Fact::Line(
            "Contents:",
            "read once it is installed".to_string(),
            value,
        )),
    }
    let col = facts
        .iter()
        .map(|fact| cols(fact.label()))
        .max()
        .unwrap_or(0)
        + FACT_LABEL_GAP;
    let facts: Vec<Line<'static>> = facts
        .into_iter()
        .flat_map(|fact| fact.lines(col, width))
        .collect();

    let mut notes = Vec::new();
    if let Some(error) = plugin.installed.as_ref().and_then(|s| s.error.as_deref()) {
        notes.extend(model_wrapped_rows(
            &capitalized(error),
            error_color(),
            width,
        ));
    }
    if let Some(reason) = &plugin.unavailable {
        notes.extend(model_wrapped_rows(
            &capitalized(reason),
            model_meta_color(),
            width,
        ));
    }
    // Not installed, so not yet reviewed: one that runs something — or whose
    // contents are read only once it is installed — warns before Install.
    if plugin.installed.is_none()
        && plugin.unavailable.is_none()
        && plugin
            .components
            .as_ref()
            .is_none_or(crate::plugins::ComponentSummary::runs_code)
    {
        notes.extend(model_wrapped_rows(
            PLUGINS_TRUST_NOTE,
            model_meta_color(),
            width,
        ));
    }
    for note in &plugin.notes {
        notes.extend(model_wrapped_rows(note, model_meta_color(), width));
    }

    let labels: Vec<&'static str> = plugin_actions(plugin)
        .into_iter()
        .map(crate::app::PluginAction::label)
        .collect();
    let [status, hint] = closing_blocks(menu, &PLUGINS_PAGE_HINT, width);
    framed(
        vec![
            (head, None),
            (facts, None),
            (notes, None),
            (answers(&labels, menu.selected, width), None),
            status,
            hint,
        ],
        width,
    )
}

/// The add page: what a marketplace is, the one field — its dim
/// placeholder until something is typed, then the text wrapped with the
/// caret in it — the forms a source takes and how to pin one, the failure
/// and the status row.
fn add_page(menu: &PluginsMenu, width: u16) -> PluginsBuild {
    let dim = model_meta_color();
    let mut head = vec![super::header::page_title_line(PLUGINS_ADD_TITLE, width)];
    head.extend(model_wrapped_rows(PLUGINS_ADD_BLURB, dim, width));
    let lead = cols(MODEL_INDENT) + cols(MODEL_PROMPT);
    let room = usize::from(width).saturating_sub(lead).max(1);
    let prompt = Span::styled(MODEL_PROMPT, Style::new().fg(model_selected_color()));
    let (field, caret) = if menu.input.is_empty() {
        (
            vec![Line::from(vec![
                Span::raw(MODEL_INDENT),
                prompt,
                Span::styled(
                    ellipsize(PLUGINS_ADD_PLACEHOLDER, room),
                    Style::new().fg(dim),
                ),
            ])],
            (lead, 0),
        )
    } else {
        let wrap = text_field_width(u16::try_from(room).unwrap_or(u16::MAX));
        let (row, col) = menu.input.cursor_row_col(wrap);
        let rows = menu
            .input
            .display_rows(wrap)
            .into_iter()
            .enumerate()
            .map(|(i, text)| {
                let lead_span = if i == 0 {
                    prompt.clone()
                } else {
                    Span::raw(" ".repeat(cols(MODEL_PROMPT)))
                };
                Line::from(vec![
                    Span::raw(MODEL_INDENT),
                    lead_span,
                    Span::styled(text, Style::new().fg(model_id_color())),
                ])
            })
            .collect();
        (rows, (lead + col, row))
    };
    let mut forms = model_wrapped_rows(&format!("Use {SOURCE_FORMS}."), dim, width);
    forms.extend(model_wrapped_rows(PLUGINS_ADD_PIN, dim, width));
    let [status, hint] = closing_blocks(menu, &PLUGINS_ADD_HINT, width);
    framed(
        vec![
            (head, None),
            (field, Some(caret)),
            (forms, None),
            status,
            hint,
        ],
        width,
    )
}

/// The question before something that cannot be undone — the answer the
/// user just chose highlighted, so Enter confirms it and Esc goes back.
fn confirm_page(menu: &PluginsMenu, confirm: &PluginsConfirm, width: u16) -> PluginsBuild {
    let (title, text, yes) = match confirm {
        PluginsConfirm::Uninstall(id) => (
            plugins_uninstall_question(&id.name),
            PLUGINS_UNINSTALL_WARNING.to_string(),
            PLUGINS_UNINSTALL,
        ),
        PluginsConfirm::RemoveMarketplace { name, plugins } => (
            plugins_remove_question(name),
            if plugins.is_empty() {
                PLUGINS_REMOVE_NONE.to_string()
            } else {
                plugins_remove_warning(&plugins.join(", "))
            },
            PLUGINS_REMOVE,
        ),
    };
    let mut head = vec![super::header::page_title_line(&title, width)];
    head.extend(model_wrapped_rows(&text, model_meta_color(), width));
    let [status, hint] = closing_blocks(menu, &PLUGINS_CONFIRM_HINT, width);
    framed(
        vec![
            (head, None),
            (answers(&[yes, PLUGINS_CANCEL], menu.selected, width), None),
            status,
            hint,
        ],
        width,
    )
}

// ===== the whole =====

/// The page as lines and its caret (see [`PluginsBuild`]): the list's first
/// page that fits `height` rows, or a detail page — those bottom-anchor when
/// taller than the terminal, their actions and status row staying on
/// screen. `height` is the terminal's, or the region already reserved for
/// the page, which builds the same page. Empty when the page is closed. A
/// plugin's page whose plugin has just gone shows the list, as the page will
/// once the answer that removed it is taken. The add page's caret is in its
/// field.
pub(super) fn plugins_build(app: &App, width: u16, height: u16) -> PluginsBuild {
    let Some(menu) = app.plugins_menu.as_ref() else {
        return PluginsBuild {
            lines: Vec::new(),
            cursor: None,
        };
    };
    let list = || {
        let lines = list_page(app, menu, width, height);
        let cursor = view_prompt_row(&lines).map(|row| {
            let query = visible_query(&menu.query, width);
            let col = cols(MODEL_INDENT) + cols(MODEL_PROMPT) + cols(query);
            (u16::try_from(col).unwrap_or(u16::MAX), usize::from(row))
        });
        PluginsBuild { lines, cursor }
    };
    match &menu.page {
        PluginsPage::List => list(),
        PluginsPage::Add => add_page(menu, width),
        PluginsPage::Confirm(confirm) => confirm_page(menu, confirm, width),
        PluginsPage::Plugin(id) => match menu.plugin(id) {
            Some(plugin) => plugin_page(app, menu, plugin, width),
            None => list(),
        },
    }
}

/// The page as lines (`plugins_build`'s) — what [`render_plugins_menu`]
/// paints, what `plugins_menu_rows` counts and what flows
/// (`docs/architecture/view-flow.md`). Empty when the page is closed.
#[must_use]
pub fn plugins_view_lines(app: &App, width: u16, height: u16) -> Vec<Line<'static>> {
    plugins_build(app, width, height).lines
}

/// The rows the page's own frame occupies on a terminal `height` rows tall.
pub(super) fn plugins_menu_rows(app: &App, width: u16, height: u16) -> u16 {
    u16::try_from(plugins_view_lines(app, width, height).len()).unwrap_or(u16::MAX)
}

/// The inline live-region height while `/plugins` is open, or `None` when it
/// is not. Like every sibling page it replaces the composer — and only the
/// composer: the streaming strip keeps its rows above it. Clamped to the
/// terminal height.
#[must_use]
pub fn plugins_menu_height(app: &App, width: u16, term_height: u16) -> Option<u16> {
    app.plugins_menu.as_ref()?;
    Some(super::layout::view_height(
        app,
        width,
        plugins_menu_rows(app, width, term_height),
        term_height,
    ))
}

/// Render the inline `/plugins` page into the live region, in place of the
/// composer — bottom-anchored, so a detail page taller than the area keeps
/// its actions and hint on screen while its top flows. Pure: `render_live`
/// paints this. See `docs/extensions/plugins.md`.
pub fn render_plugins_menu(area: Rect, buf: &mut Buffer, app: &App) {
    super::view_flow::render_framed_tail(
        area,
        buf,
        plugins_view_lines(app, area.width, area.height),
    );
}
