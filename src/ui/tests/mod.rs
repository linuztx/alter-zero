//! Unit tests for [`crate::ui`], split to mirror the module layout
//! (`docs/architecture/module-layout.md`).
//!
//! Every file here is a descendant of `crate::ui`, so the tests keep the
//! same reach into the renderers' private helpers that the single flat
//! `mod tests` had before the split.

// Re-exported (not just imported) so the area modules below reach the whole
// of `crate::ui` — private items included — through their own `use super::*`.
use super::*;

use crate::app::{
    FileSearch, LocalChoice, Message, ProviderChoice, ProviderList, RetryInfo, SigninKind,
    SubscriptionChoice,
};

mod agent;
mod animation;
mod archive_view;
mod ask_view;
mod assistant;
mod background_view;
mod blink;
mod classifier_view;
mod compaction_row;
mod config_review_view;
mod context_usage_view;
mod context_view;
mod discord_view;
mod donate_view;
mod effort_view;
mod elicit_view;
mod export_view;
mod file_cell;
mod footer;
mod goal_view;
mod header;
mod hook_cell;
mod hooks_view;
mod image;
mod inline;
mod inline_diff;
mod layout;
mod live;
mod login_view;
mod mascot_view;
mod mcp_prompts;
mod mcp_view;
mod menu;
mod message;
mod meter;
mod model_view;
mod offline;
mod open_elsewhere_view;
mod palette;
mod permission_view;
mod plugins_view;
mod prompt_suggestion;
mod reasoning;
mod recap_cell;
mod resume_view;
mod scrollback;
mod secrets_view;
mod settings_view;
mod skills_view;
mod spinner;
mod spinner_view;
mod sponsor_view;
mod status;
mod stream_render;
mod stream_stress;
mod strip_floor;
mod table;
mod tasks;
mod theme_view;
mod tips;
mod tool;
mod tool_group;
mod transcript;
mod transcript_navigation;
mod tui_design;
mod usage_view;
mod view_flow;
mod worktree_view;
mod wrap;

/// Turn a synthetic rooted path into an absolute path on the test host.
fn native_path(path: &str) -> String {
    let drive = if cfg!(windows) { "C:" } else { "" };
    format!("{drive}{path}")
}

/// A purge rebuild's rows all at once, as a terminal whose scrollback can't
/// be written after its screen is given them.
fn repaint_tail(
    history: &[HistoryItem],
    streaming: Option<&str>,
    render: &mut StreamRender,
    width: u16,
    max_rows: usize,
    paths: &PathDisplay,
    verbose: bool,
) -> Vec<Line<'static>> {
    let rebuild = Rebuild {
        history,
        streaming,
        width,
        max_rows,
        paths,
        verbose,
        replies: None,
    };
    let (rows, above) = repaint_screen(&rebuild, render, max_rows);
    assert!(above.is_none(), "rows left over a rebuild asked for whole");
    rows
}

/// The `(r, g, b)` of an RGB colour — the blends' test arithmetic.
pub(super) fn rgb_of(color: Color) -> (u8, u8, u8) {
    match color {
        Color::Rgb(r, g, b) => (r, g, b),
        other => panic!("expected an RGB colour, got {other:?}"),
    }
}

/// Whether `line` is a page title in the pages' one title dress
/// (`docs/rendering/theme.md`): its words washed in the active theme's banner
/// gradient — opening on the gradient's start, at least two inks across
/// them — and bold throughout.
pub(super) fn wears_the_title_dress(line: &Line) -> bool {
    let words: Vec<&Span> = line
        .spans
        .iter()
        .filter(|span| !span.content.trim().is_empty())
        .collect();
    let inks: std::collections::HashSet<(u8, u8, u8)> = words
        .iter()
        .filter_map(|span| span.style.fg)
        .map(rgb_of)
        .collect();
    words.first().and_then(|span| span.style.fg) == Some(crate::ui::theme::header_gradient_start())
        && inks.len() >= 2
        && words
            .iter()
            .all(|span| span.style.add_modifier.contains(Modifier::BOLD))
}

/// [`wears_the_title_dress`] for a title painted into a buffer: row `y`
/// from the inset column to its last glyph, read back cell by cell.
pub(super) fn painted_title_wears_the_dress(buf: &Buffer, y: u16) -> bool {
    let cells: Vec<&ratatui::buffer::Cell> = (2..buf.area.width).map(|x| &buf[(x, y)]).collect();
    let end = cells
        .iter()
        .rposition(|cell| !cell.symbol().trim().is_empty())
        .map_or(0, |last| last + 1);
    let title = &cells[..end];
    let inks: std::collections::HashSet<(u8, u8, u8)> = title
        .iter()
        .filter(|cell| !cell.symbol().trim().is_empty())
        .map(|cell| rgb_of(cell.fg))
        .collect();
    !title.is_empty()
        && title[0].fg == crate::ui::theme::header_gradient_start()
        && inks.len() >= 2
        && title
            .iter()
            .filter(|cell| !cell.symbol().trim().is_empty())
            .all(|cell| cell.modifier.contains(Modifier::BOLD))
}

/// Concatenate a line's span contents into its plain text.
pub(super) fn plain(line: &Line) -> String {
    line.spans.iter().map(|s| s.content.as_ref()).collect()
}

/// Read row `y` of a buffer back as a string.
pub(super) fn row(buf: &Buffer, y: u16, width: u16) -> String {
    (0..width).map(|x| buf[(x, y)].symbol()).collect()
}

/// Assert that a framed inline view's whole page — `page`, top rule to
/// bottom rule — spends no row on padding inside its frame: content starts
/// on the row under the opening rule and ends on the row over the closing
/// one. Every composer-replacing view shares the terminal with the
/// conversation above it, so a blank row hugging a rule is a row of the
/// conversation lost for nothing (`docs/architecture/view-flow.md` *The frame hugs its
/// content*). `what` names the page in a failure.
#[track_caller]
pub(super) fn assert_frame_hugs_content(what: &str, page: &[Line<'_>]) {
    let texts: Vec<String> = page
        .iter()
        .map(|line| plain(line).trim_end().to_string())
        .collect();
    assert!(
        texts.len() >= 3,
        "{what}: a rule, content, a rule: {texts:?}"
    );
    let last = texts.len() - 1;
    assert!(
        texts[0].starts_with('─'),
        "{what} opens on its rule: {texts:?}"
    );
    assert!(
        texts[last].starts_with('─'),
        "{what} closes on its rule: {texts:?}"
    );
    assert!(
        !texts[1].is_empty(),
        "{what} pads its opening rule with a blank row: {texts:?}"
    );
    assert!(
        !texts[last - 1].is_empty(),
        "{what} pads its closing rule with a blank row: {texts:?}"
    );
}

/// A queued text batch with no attachments — the queue tests' usual shape.
pub(super) fn batch(texts: &[&str]) -> QueuedTurn {
    QueuedTurn::Messages {
        messages: texts.iter().map(|&text| text.into()).collect(),
        images: Vec::new(),
    }
}

// --- tool-output view: the full conversation transcript (Ctrl+O overlay) ---

/// The batch render of a reply streamed as far as `prefix` — what scrollback
/// and the strip together must show — with its last line rendered the way
/// the strip renders a line still growing: a URL running to its end may yet
/// grow, so it carries a target only if one was interned already
/// (`docs/rendering/links.md` *A URL still forming*), a link whose target is
/// still arriving reads as its label (*A link still forming*), and a marker
/// still open is closed where the text stands (`docs/rendering/markdown.md`
/// *A marker still open*).
pub(super) fn reply_so_far(prefix: &str, width: u16) -> Vec<Line<'static>> {
    let growing = prefix.rsplit('\n').next().unwrap_or_default();
    crate::links::rendering_growing_line(growing, || {
        super::assistant::growing_assistant_lines(
            prefix,
            width,
            super::theme::AI_BULLET,
            super::theme::ai_color(),
        )
    })
}

/// Drive an app through `user → "let me check" → Read(ok) → "all done"`.
pub(super) fn transcript_fixture() -> App {
    let mut app = App::new();
    app.record_user_message("hello");
    app.begin_stream();
    app.push_chunk("let me check");
    app.flush_streaming_segment();
    app.start_tool("Read", "f", None);
    app.end_tool("L1\nL2\nL3", true);
    app.push_chunk("all done");
    app.finish_stream();
    app
}

// --- timestamps: only the user message's, bottom-right, transcript-only ---

pub(super) const STAMP: &str = "03:20 AM";

/// A user message, a tool call, and an assistant reply, all carrying a stamp
/// (only the user's may show).
pub(super) fn stamped_history() -> Vec<HistoryItem> {
    vec![
        HistoryItem::Message(Message {
            role: Role::User,
            text: "hi".to_string(),
            timestamp: STAMP.to_string(),
            images: Vec::new(),
            queued: false,
            answering: Vec::new(),
        }),
        HistoryItem::Tool(ToolCall {
            name: "Read".to_string(),
            args: "f".to_string(),
            status: ToolStatus::Ok,
            output: "out".to_string(),
            timestamp: STAMP.to_string(),
            shell: false,
            truncated: false,
            context_output: None,
            arguments: None,
            approval_note: None,
            batch: None,
            call_id: None,
            position: None,
            run: crate::stream::ToolRun::default(),
            via_toolcall: false,
        }),
        HistoryItem::Message(Message {
            role: Role::Assistant,
            text: "hello".to_string(),
            timestamp: STAMP.to_string(),
            images: Vec::new(),
            queued: false,
            answering: Vec::new(),
        }),
    ]
}

// --- live status line + committed "Done" summary (docs/screen/status-indicator.md) ---

/// A live status with the given metrics (verb fixed to "Working").
pub(super) fn status(
    tokens: usize,
    arrow: TokenArrow,
    elapsed: u64,
    thinking: Option<u64>,
) -> TurnStatus {
    TurnStatus {
        verb: "Working",
        done_verb: "Worked",
        rotates_from: None,
        tokens,
        arrow,
        elapsed: Duration::from_secs(elapsed),
        thinking: thinking.map(Duration::from_secs),
        shell: false,
        retry: None,
        offline: None,
        tip: None,
        loading: None,
    }
}

// --- render_live (against a plain Buffer) ---

/// Type `line 00`, `line 01`, … into whatever field has the keys: `lines` of
/// them, the caret left after the last.
pub(super) fn type_numbered_lines(app: &mut App, lines: usize) {
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    for n in 0..lines {
        if n > 0 {
            app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::SHIFT));
        }
        for c in format!("line {n:02}").chars() {
            app.on_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
        }
    }
}

/// Walk the caret from the last of [`type_numbered_lines`]' `lines` up to the
/// first and back down, painting the open modal on a `width` × `height`
/// terminal at every step: the caret stands after the line it is in, on a row
/// that shows it. `held` sees each screen too.
pub(super) fn assert_the_caret_walks_its_lines(
    app: &mut App,
    width: u16,
    height: u16,
    lines: usize,
    held: impl Fn(&[String]),
) {
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let up = (0..lines).rev();
    let down = 1..lines;
    let mut at = lines - 1;
    for n in up.chain(down) {
        let key = match n.cmp(&at) {
            std::cmp::Ordering::Less => Some(KeyCode::Up),
            std::cmp::Ordering::Greater => Some(KeyCode::Down),
            std::cmp::Ordering::Equal => None,
        };
        if let Some(key) = key {
            app.on_key(KeyEvent::new(key, KeyModifiers::NONE));
        }
        at = n;
        let region = permission_height(app, width, height)
            .or_else(|| ask_height(app, width, height))
            .or_else(|| elicit_height(app, width, height))
            .expect("a modal is open");
        let area = Rect::new(0, 0, width, region);
        let mut buf = buffer(area.width, area.height);
        render_live(area, &mut buf, app);
        let rows: Vec<String> = (0..area.height).map(|y| row(&buf, y, width)).collect();
        let (x, y) = cursor_position(area, app);
        let before: String = rows[usize::from(y)].chars().take(usize::from(x)).collect();
        assert!(
            before.ends_with(&format!("line {n:02}")),
            "{width}×{height}: the caret of line {n} stands at {x}, {y}: {rows:#?}"
        );
        held(&rows);
    }
}

pub(super) fn buffer(width: u16, height: u16) -> Buffer {
    Buffer::empty(Rect::new(0, 0, width, height))
}

// --- conversation repaint (after a resize) ---

/// An app whose calls keep a cell each — **Verbose output** on — so a
/// running `bash` command shows its own live cell (its output tail, its clock
/// row, its batch's `⎿ Waiting…` siblings) rather than the collapsed group's,
/// which takes every foreground command otherwise (`docs/tools/tool-groups.md`
/// *Shell commands*).
pub(super) fn verbose_app() -> App {
    let mut app = App::new();
    app.settings_mut().verbose = true;
    app
}

pub(super) fn msg(role: Role, text: &str) -> HistoryItem {
    HistoryItem::Message(Message {
        role,
        text: text.to_string(),
        timestamp: String::new(),
        images: Vec::new(),
        queued: false,
        answering: Vec::new(),
    })
}

pub(super) fn tool(name: &str, args: &str, status: ToolStatus, output: &str) -> ToolCall {
    ToolCall {
        name: name.to_string(),
        args: args.to_string(),
        status,
        output: output.to_string(),
        timestamp: String::new(),
        shell: false,
        truncated: false,
        context_output: None,
        arguments: None,
        approval_note: None,
        batch: None,
        call_id: None,
        position: None,
        run: crate::stream::ToolRun::default(),
        via_toolcall: false,
    }
}

// --- slash-command palette rendering + geometry ---

/// An app whose input is `input` with the palette open at `selected`.
pub(super) fn palette(input: &str, selected: usize) -> App {
    let mut app = App::new();
    app.input = TextArea::from_text(input);
    app.command_menu = Some(crate::app::CommandMenu { selected });
    app
}

// --- /compact: the marker cell (docs/context/compact.md) ---

/// A test marker with no token info (the pre-gauge shape).
pub(super) fn bare_compaction(summary: &str) -> crate::app::Compaction {
    crate::app::Compaction {
        summary: summary.into(),
        timestamp: String::new(),
        before: 0,
        after: 0,
        auto: false,
        secs: 0,
        kept: 0,
        background: false,
    }
}

// --- the session-context footer under the box (docs/screen/footer.md) ---

/// An app with session info injected, as `main.rs` does at startup.
pub(super) fn with_session() -> App {
    let mut app = App::new();
    app.set_session_info("dummy_model_name", "~/alter-zero");
    app
}

// --- the Ctrl+R search line in the footer slot (docs/input/history-search.md) ---

/// An app with `history` recorded and a Ctrl+R search open with `query`
/// typed, driven through the real key path.
pub(super) fn searching(history: &[&str], query: &str) -> App {
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let mut app = App::new();
    for text in history {
        app.input_history.record(text);
    }
    app.on_key(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL));
    for c in query.chars() {
        app.on_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    }
    app
}

/// An app with an open file picker over `matches` (input is the `@query`).
pub(super) fn file_picker(query: &str, matches: Vec<FileMatch>, selected: usize) -> App {
    let mut app = App::new();
    app.input = TextArea::from_text(&format!("@{query}"));
    app.file_search = Some(FileSearch {
        selected,
        query: query.to_string(),
        matches,
        waiting: false,
        truncated: false,
        ..FileSearch::default()
    });
    app
}

// --- Esc-Esc backtrack rendering (docs/input/backtrack.md) ---

/// An app holding two finished exchanges, ready to preview.
pub(super) fn backtrack_app() -> App {
    let mut app = App::new();
    for (user, reply) in [("first", "a"), ("second", "b")] {
        app.record_user_message(user);
        app.begin_stream();
        app.push_chunk(reply);
        app.finish_stream();
        app.end_turn(1);
    }
    app
}

// ===== inline /model picker (docs/llm/llm.md) =====

pub(super) fn model_entry(id: &str, provider: &str, name: &str) -> ModelEntry {
    ModelEntry {
        id: id.into(),
        provider: provider.into(),
        display_name: name.into(),
        reasoning: None,
        vision: None,
        context: None,
        service_tiers: Vec::new(),
    }
}

/// A ready picker over the given models, with `selected`/`active` set.
pub(super) fn model_picker(models: Vec<ModelEntry>, selected: usize, active: &str) -> ModelPicker {
    ModelPicker {
        models,
        status: ModelLoad::Ready,
        selected,
        query: String::new(),
        active_id: active.into(),
        ..ModelPicker::default()
    }
}

pub(super) fn three_models() -> Vec<ModelEntry> {
    vec![
        model_entry(
            "anthropic/claude-3-haiku",
            "openrouter",
            "Anthropic: Claude 3 Haiku",
        ),
        model_entry(
            "anthropic/claude-fable-5",
            "openrouter",
            "Anthropic: Claude Fable 5",
        ),
        model_entry(
            "moonshotai/kimi-k2.6",
            "openrouter",
            "MoonshotAI: Kimi K2.6",
        ),
    ]
}

// --- The inline `/login` onboarding flow (docs/llm/llm.md). ---

fn login_subscriptions() -> Vec<SubscriptionChoice> {
    vec![SubscriptionChoice {
        id: "github_copilot".into(),
        name: "GitHub Copilot".into(),
        description: "Sign in with your GitHub account".into(),
        configured: true,
        kinds: vec![SigninKind::DeviceCode],
    }]
}

fn login_choices() -> Vec<ProviderChoice> {
    vec![
        ProviderChoice {
            id: "openrouter".into(),
            name: "OpenRouter".into(),
            env_var: "OPENROUTER_API_KEY".into(),
            configured: true,
            description: String::new(),
            key_url: String::new(),
        },
        ProviderChoice {
            id: "together".into(),
            name: "Together AI".into(),
            env_var: "TOGETHER_API_KEY".into(),
            configured: false,
            description: String::new(),
            key_url: String::new(),
        },
    ]
}

/// The local server rows (`docs/providers/local-models.md`): LM Studio and Ollama,
/// each saving its address under a variable of its own.
pub(super) fn login_locals() -> Vec<LocalChoice> {
    vec![
        LocalChoice {
            id: "lmstudio".into(),
            name: "LM Studio".into(),
            description: "Open models running in LM Studio on your own machine.".into(),
            install_url: "https://lmstudio.ai/download".into(),
            configured: false,
            host_env: Some("LMSTUDIO_HOST".into()),
            host: "http://127.0.0.1:1234".into(),
            token_env: "LM_API_TOKEN".into(),
        },
        LocalChoice {
            id: "ollama".into(),
            name: "Ollama".into(),
            description: "Open models running locally on your own machine.".into(),
            install_url: "https://ollama.com/download".into(),
            configured: true,
            host_env: Some("OLLAMA_HOST".into()),
            host: "http://127.0.0.1:11434".into(),
            token_env: "OLLAMA_HOST_API_KEY".into(),
        },
    ]
}

/// The row a search-line picker's `❯` search line sits on in its whole and
/// compact pages — top rule (0), search (1): no blank row hugs the rule
/// (`docs/architecture/view-flow.md` *The frame hugs its content*). A shorter terminal's
/// rungs move it up (`compact_page`), which is why the boundary finds it in
/// the built page rather than pinning it.
pub(super) const SEARCH_ROW: u16 = 1;

/// A search-line picker on short terminals (`docs/architecture/view-flow.md` *A page that
/// sheds rows before it flows*): from thirty rows down to one its page —
/// `page(height)`, plain rows, the whole page on the taller ones — fits,
/// keeps its `❯` search line carrying `query`, the `highlighted` row from
/// two rows up and the `hint` from three, never stacks two blank rows, and
/// never lets a blank row hug a rule it keeps (`docs/architecture/view-flow.md` *The
/// frame hugs its content*). Bottom-anchored, the compact page flowed its
/// search line into scrollback on eight rows, and its highlighted row on
/// six.
pub(super) fn assert_sheds_to_its_search_line(
    page: impl Fn(u16) -> Vec<String>,
    query: &str,
    highlighted: &str,
    hint: &str,
) {
    assert_sheds_to_its_line(page, format!("  ❯ {query}").trim_end(), highlighted, hint);
}

/// [`assert_sheds_to_its_search_line`] for a page whose list has no search
/// line above it: `line`, the row that stays to the last, is its title.
pub(super) fn assert_sheds_to_its_line(
    page: impl Fn(u16) -> Vec<String>,
    line: &str,
    highlighted: &str,
    hint: &str,
) {
    for height in 1..=30_u16 {
        let texts: Vec<String> = page(height)
            .iter()
            .map(|t| t.trim_end().to_string())
            .collect();
        assert!(
            texts.len() <= usize::from(height),
            "{height} rows: the page fits: {texts:#?}"
        );
        assert!(
            texts.iter().any(|t| t == line),
            "{height} rows: the line {line:?} stays: {texts:#?}"
        );
        if height >= 2 {
            assert!(
                texts.iter().any(|t| t.contains(highlighted)),
                "{height} rows: {highlighted:?} stays: {texts:#?}"
            );
        }
        if height >= 3 {
            assert!(
                texts.iter().any(|t| t.contains(hint)),
                "{height} rows: {hint:?} stays: {texts:#?}"
            );
        }
        assert!(
            texts
                .windows(2)
                .all(|pair| !(pair[0].is_empty() && pair[1].is_empty())),
            "{height} rows: two blank rows stack: {texts:#?}"
        );
        let hugs = |rule: Option<&String>, next: Option<&String>| {
            !(rule.is_some_and(|t| t.starts_with('─')) && next.is_some_and(String::is_empty))
        };
        assert!(
            hugs(texts.first(), texts.get(1)),
            "{height} rows: a blank row hugs the top rule: {texts:#?}"
        );
        assert!(
            hugs(texts.last(), texts.iter().rev().nth(1)),
            "{height} rows: a blank row hugs the bottom rule: {texts:#?}"
        );
    }
}

/// A page's one-line field with a long text typed into it, whose last
/// characters read `end` on screen: at every width the caret stands right
/// after them in a cell of its own, and the terminal's last column stays
/// empty past it — the composer's edge (`docs/input/textarea.md` *The edge of
/// the field*).
pub(super) fn assert_field_ends_at_its_caret(what: &str, app: &App, end: &str) {
    for width in [24_u16, 40, 87] {
        let area = Rect::new(0, 0, width, 40);
        let mut buf = buffer(width, area.height);
        render_live(area, &mut buf, app);
        let (x, y) = cursor_position(area, app);
        let field = row(&buf, y, width);
        let before: String = field.chars().take(usize::from(x)).collect();
        assert!(
            before.ends_with(end),
            "{what} at {width}: the caret at {x} is not after {end:?}: {field:?}"
        );
        assert!(
            x + 1 < width,
            "{what} at {width}: the caret is in the last column: {field:?}"
        );
        assert_eq!(
            field.trim_end(),
            before,
            "{what} at {width}: text past the caret"
        );
    }
}

/// A hundred columns of text, more than any width a field is tested at.
pub(super) const LONG_TEXT: &str = "abcdefghijklmnopqrstuvwxyz0123456789-abcdefghijklmnopqrstuvwxyz0123456789-abcdefghijklmnopqrst-6789";

/// Type `text` a key at a time into whatever has the keys.
pub(super) fn type_into(app: &mut App, text: &str) {
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    for c in text.chars() {
        app.on_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    }
}

/// The foreground of the first span of `line` containing `needle`.
pub(super) fn span_fg(line: &Line, needle: &str) -> Option<ratatui::style::Color> {
    line.spans
        .iter()
        .find(|s| s.content.contains(needle))
        .and_then(|s| s.style.fg)
}

/// The empty search line of a picker that matches names and descriptions.
pub(super) const EMPTY_NAME_SEARCH: &str = "  ❯ Search by name or description";

/// `line` is [`EMPTY_NAME_SEARCH`], its words dim, so they read as a
/// suggestion and not as something typed.
pub(super) fn assert_suggests_a_name_search(line: &Line) {
    assert_eq!(plain(line), EMPTY_NAME_SEARCH);
    assert_eq!(
        span_fg(line, "Search by name"),
        Some(crate::ui::theme::model_meta_color()),
        "{line:?}"
    );
}

/// The hint of a picker whose Enter chooses the highlighted row and closes
/// (`/theme`, `/mascot`, `/spinner`): it names what the keys do *now*, says
/// nothing of typing — the search field's own text does — and gives way
/// clause by clause on a narrow terminal, never dropping or cutting the key
/// that closes. `hint(query, width)` is the page's hint with `query` typed;
/// `one_match` a query that leaves one row.
pub(super) fn assert_choosing_hint(hint: impl Fn(&str, u16) -> String, one_match: &str) {
    assert_eq!(
        hint("", 80),
        "  ↑/↓ to navigate · Enter to choose · Esc to cancel"
    );
    assert_eq!(
        hint(one_match, 80),
        "  Enter to choose · Esc to clear",
        "nowhere to move, and Esc empties the field first"
    );
    assert_eq!(hint("zzz", 80), "  Esc to clear", "nothing to choose");
    assert_eq!(hint("", 40), "  Enter to choose · Esc to cancel");
    assert_eq!(hint("", 20), "  Esc to cancel");
}

/// The caret of a search-line picker `app` whose page on this terminal is
/// `page` (plain rows) — painted in a region of the page's own height — sits
/// on the search line, after `query`, never clamped onto a row of the list.
/// With nothing typed it waits ahead of the field's suggestion.
pub(super) fn assert_caret_on_search_line(app: &App, page: &[String], width: u16, query: &str) {
    let search = format!("  ❯ {query}");
    let row = page
        .iter()
        .position(|t| {
            t.trim_end() == search.trim_end() || query.is_empty() && t.starts_with(&search)
        })
        .unwrap_or_else(|| panic!("the search line: {page:#?}"));
    let area = Rect::new(0, 0, width, u16::try_from(page.len()).expect("rows"));
    let col = u16::try_from(4 + crate::ui::wrap::cols(query)).expect("cols");
    assert_eq!(
        cursor_position(area, app),
        (col, u16::try_from(row).expect("row")),
        "{} rows: {page:#?}",
        page.len()
    );
}

/// The `/login` flow parked on its root (the method step).
pub(super) fn login_app() -> App {
    let mut app = App::new();
    app.open_key_onboarding(
        login_choices(),
        login_subscriptions(),
        login_locals(),
        "~/.alter-zero/.env",
    );
    app
}

/// …one step down, on the API-key provider list.
pub(super) fn login_app_provider() -> App {
    let mut app = login_app();
    app.key_onboarding.as_mut().unwrap().step = KeyStep::Provider;
    app
}

/// …or on the subscription list.
pub(super) fn login_app_subscription() -> App {
    let mut app = login_app();
    app.key_onboarding.as_mut().unwrap().step = KeyStep::Subscription;
    app
}

/// …or on ChatGPT Codex's sign-in method choice — the one subscription that
/// offers two ways in, a browser and a device code (`docs/providers/chatgpt.md`).
pub(super) fn login_app_signin_method() -> App {
    let mut app = App::new();
    let mut subscriptions = login_subscriptions();
    subscriptions.push(SubscriptionChoice {
        id: "chatgpt_codex".into(),
        name: "ChatGPT Codex".into(),
        description: "Sign in with your ChatGPT Plus/Pro account".into(),
        configured: false,
        kinds: vec![SigninKind::BrowserLink, SigninKind::DeviceCode],
    });
    app.open_key_onboarding(
        login_choices(),
        subscriptions,
        login_locals(),
        "~/.alter-zero/.env",
    );
    let onboarding = app.key_onboarding.as_mut().unwrap();
    onboarding.step = KeyStep::SigninMethod;
    onboarding.chosen_subscription = onboarding
        .subscriptions
        .iter()
        .position(|s| s.id == "chatgpt_codex");
    app
}

/// …or on GitHub Copilot's device page, with a code delivered.
pub(super) fn login_app_device() -> App {
    let mut app = login_app_subscription();
    {
        let onboarding = app.key_onboarding.as_mut().unwrap();
        onboarding.step = KeyStep::Device;
        onboarding.device = Some(crate::app::DeviceLogin {
            provider_id: "github_copilot".into(),
            provider_name: "GitHub Copilot".into(),
            ..Default::default()
        });
    }
    app.set_device_code("https://github.com/login/device", "C363-262E");
    app
}

// --- background shells (docs/tools/background.md) ---

pub(super) fn bg_notice(code: Option<i32>, killed: bool) -> crate::app::BackgroundNotice {
    crate::app::BackgroundNotice {
        kind: crate::app::BgKind::Shell,
        description: "Ping x.com 200 times".to_string(),
        id: "bash_1".to_string(),
        code,
        stopper: killed.then_some(crate::background::Stopper::User),
        output_tail: "tail".to_string(),
        answers: None,
        note: None,
        origin: None,
        waiting: false,
        timestamp: String::new(),
    }
}

pub(super) fn spec(id: &str, desc: &str, background: bool) -> crate::stream::AgentSpec {
    crate::stream::AgentSpec {
        id: id.into(),
        description: desc.into(),
        agent_type: "general-purpose".into(),
        prompt: "task?".into(),
        background,
        call_id: None,
        arguments: None,
    }
}

/// Whether `screen` — scrollback plus the strip — is the batch render
/// `batch`, but for the **blank rows** that ends on: a fence still open keeps
/// its blank lines as content, and the strip draws none before a line follows
/// them (`StreamRender::preview`, `docs/architecture/slow-stream.md`). The one tolerance
/// the shared-frontier contract allows, and only in that shape — every other
/// row must match exactly, and the screen never holds one the batch doesn't.
pub(super) fn matches_up_to_trailing_blanks<T: PartialEq>(
    screen: &[T],
    batch: &[T],
    blank: impl Fn(&T) -> bool,
) -> bool {
    screen.len() <= batch.len()
        && screen[..] == batch[..screen.len()]
        && batch[screen.len()..].iter().all(blank)
}

/// [`matches_up_to_trailing_blanks`] for a single row's text.
pub(super) fn blank_text(row: &str) -> bool {
    row.trim().is_empty()
}
