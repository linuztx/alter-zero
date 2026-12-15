//! The writer's per-terminal viewport, sibling of `tui::view`.
//! Only the renderer and pager navigation are per screen. The composer,
//! gates and transcript belong to the one App (`docs/agents/agent-center.md`).

use std::borrow::Cow;
use std::collections::HashMap;
use std::mem::swap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use alter_zero::app::{
    Action, App, Backtrack, DebugPage, HistoryItem, Mascot, PagerMove, Role, Theme, View,
};
use alter_zero::images::{self, ImagePolicy, Placement};
use alter_zero::secrets::{SecretRegistry, SecretStore};
use alter_zero::ui;
use ratatui::buffer::{Buffer, CellWidth};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use serde::{Deserialize, Serialize};

use super::super::view::{
    RESIZE_REFLOW_MAX_ROWS, live_region_height, paint_context, paint_transcript, recheck_pictures,
};
use super::{Size, conversation_key, original_terminal_page};

/// A picture owns whole, flush-left rows (`docs/rendering/images.md`). A
/// slice can start in the middle of a picture, e.g. when scrolling Ctrl+O.
/// A received text style can never name a local link or picture.
#[derive(Serialize, Deserialize)]
pub(super) enum Row {
    Text(Vec<(Style, String)>),
    Picture { index: u16, offset: u16 },
}

#[derive(Serialize, Deserialize)]
struct Picture {
    path: String,
    cols: u16,
    rows: u16,
}

impl Picture {
    fn valid_path(path: &str) -> bool {
        path.len() <= 4096 && Path::new(path).is_absolute() && !path.chars().any(char::is_control)
    }

    fn local(&self, size: Size) -> Option<Placement> {
        let font = size.font?;
        if !Self::valid_path(&self.path) || !Path::new(&self.path).is_file() {
            return None;
        }
        Placement::shared(&self.path, self.cols, self.rows, size.screen().width, font)
    }
}

/// The table belongs to one paint, not the connection. Even if the top of
/// a picture is off screen, its first visible row supplies the file once.
struct Encoder<'a> {
    cwd: &'a Path,
    store: &'a SecretStore,
    indices: HashMap<u32, u16>,
    pictures: Vec<Picture>,
}

fn portable(mut style: Style) -> Style {
    style.underline_color = None;
    style
}

impl<'a> Encoder<'a> {
    fn new(cwd: &'a Path, store: &'a SecretStore) -> Self {
        Self {
            cwd,
            store,
            indices: HashMap::new(),
            pictures: Vec::new(),
        }
    }

    fn picture(&mut self, marker: ratatui::style::Color, cols: usize) -> Option<Row> {
        let (id, offset) = images::carrier_parts(marker)?;
        let valid = |width, height| cols == usize::from(width) && offset < height;
        let index = if let Some(&index) = self.indices.get(&id) {
            let picture = &self.pictures[usize::from(index)];
            if !valid(picture.cols, picture.rows) {
                return None;
            }
            index
        } else {
            let place = images::placement(id)?;
            if !valid(place.cols, place.rows) {
                return None;
            }
            let path = self
                .cwd
                .join(place.path)
                .into_os_string()
                .into_string()
                .ok()?;
            if !Picture::valid_path(&path) || matches!(self.store.redact(&path), Cow::Owned(_)) {
                return None;
            }
            let index = u16::try_from(self.pictures.len()).ok()?;
            self.pictures.push(Picture {
                path,
                cols: place.cols,
                rows: place.rows,
            });
            self.indices.insert(id, index);
            index
        };
        Some(Row::Picture { index, offset })
    }

    fn text(&self, mut runs: Vec<(Style, String)>) -> Row {
        if !self.store.is_empty() {
            // Match across colour changes without redacting a piece of a
            // placeholder the composer or one of the pagers already drew.
            let text: String = runs.iter().map(|(_, s)| s.as_str()).collect();
            if let Cow::Owned(masked) = self.store.redact_display(&text) {
                runs = vec![(Style::default(), masked)];
            }
        }
        Row::Text(runs)
    }

    fn history(&mut self, line: Line<'static>) -> Row {
        if let [span] = line.spans.as_slice()
            && let Some(marker) = span.style.underline_color
            && span.content.bytes().all(|b| b == b' ')
            && let Some(row) = self.picture(marker, span.content.len())
        {
            return row;
        }
        self.text(
            line.spans
                .into_iter()
                .map(|span| {
                    (
                        portable(line.style.patch(span.style)),
                        span.content.into_owned(),
                    )
                })
                .collect(),
        )
    }

    fn region(&mut self, buffer: &Buffer) -> Vec<Row> {
        let mut rows = Vec::new();
        for cells in buffer.content.chunks(usize::from(buffer.area.width)) {
            // Read the reservation before folding the trailing padding into
            // the run of spaces and stripping all process-local carriers.
            let marker = cells[0].underline_color;
            if images::carrier_parts(marker).is_some() && cells.iter().all(|c| c.symbol() == " ") {
                let cols = cells
                    .iter()
                    .take_while(|c| c.underline_color == marker)
                    .count();
                if let Some(row) = self.picture(marker, cols) {
                    rows.push(row);
                    continue;
                }
            }
            let mut runs: Vec<(Style, String)> = Vec::new();
            let mut x = 0;
            while let Some(cell) = cells.get(x) {
                let style = portable(cell.style());
                if let Some((last, text)) = runs.last_mut()
                    && *last == style
                {
                    text.push_str(cell.symbol());
                } else {
                    runs.push((style, cell.symbol().into()));
                }
                x += usize::from(cell.cell_width()).max(1);
            }
            rows.push(self.text(runs));
        }
        rows
    }
}

impl Row {
    pub(super) fn line(self, pictures: &[Option<Placement>]) -> Line<'static> {
        match self {
            Self::Picture { index, offset } => {
                let Some(Some(place)) = pictures.get(usize::from(index)) else {
                    return Line::default();
                };
                if offset >= place.rows {
                    return Line::default();
                }
                Line::from(Span::styled(
                    " ".repeat(usize::from(place.cols)),
                    Style::default().underline_color(images::carrier(place.id, offset)),
                ))
            }
            Self::Text(runs) => Line::from(
                runs.into_iter()
                    .map(|(style, mut text)| {
                        text.retain(|c| !c.is_control());
                        Span::styled(text, portable(style))
                    })
                    .collect::<Vec<_>>(),
            ),
        }
    }
}

#[derive(Serialize, Deserialize)]
pub(super) struct Paint {
    pub size: Size,
    pub reset: bool,
    pub rows: Vec<Row>,
    pub region: Vec<Row>,
    pictures: Vec<Picture>,
    pub cursor: (u16, u16, bool),
    pub modal: bool,
    pub overlay: bool,
}

impl Paint {
    /// Called only after the size (including graphics capability) matches
    /// the receiving terminal. Never treat a foreign ID as a local handle.
    pub(super) fn local_pictures(&self) -> Vec<Option<Placement>> {
        if self.pictures.len() > RESIZE_REFLOW_MAX_ROWS + usize::from(self.size.screen().height) {
            return Vec::new();
        }
        self.pictures.iter().map(|p| p.local(self.size)).collect()
    }
}

#[derive(Default)]
struct Navigation {
    history: u64,
    view: View,
    backtrack: Backtrack,
    scroll: usize,
    follow: bool,
    moves: Vec<PagerMove>,
    debug_page: DebugPage,
    debug_scroll: usize,
    debug_follow: bool,
    classifier_scroll: usize,
    classifier_follow: bool,
    debug_moves: Vec<PagerMove>,
}

impl Navigation {
    fn swap(&mut self, app: &mut App) {
        // Both sides of the swap can have a pending rewind. A clear by
        // either keyboard invalidates the old indexes, not the open pager.
        if self.history != app.history_epoch() {
            self.history = app.history_epoch();
            self.backtrack = Backtrack::default();
        }
        swap(&mut app.view, &mut self.view);
        swap(&mut app.backtrack, &mut self.backtrack);
        swap(&mut app.tool_scroll, &mut self.scroll);
        swap(&mut app.tool_follow, &mut self.follow);
        swap(&mut app.tool_moves, &mut self.moves);
        swap(&mut app.debug_page, &mut self.debug_page);
        swap(&mut app.debug_scroll, &mut self.debug_scroll);
        swap(&mut app.debug_follow, &mut self.debug_follow);
        swap(&mut app.classifier_scroll, &mut self.classifier_scroll);
        swap(&mut app.classifier_follow, &mut self.classifier_follow);
        swap(&mut app.debug_moves, &mut self.debug_moves);
    }
}

#[derive(PartialEq, Eq)]
struct Layout {
    generation: u64,
    agent: Option<String>,
    theme: Theme,
    mascot: Mascot,
    verbose: bool,
    flow: Option<u64>,
}

/// A commit frontier at this width. A successful send advances it; skipped
/// frames don't. A rewind, withdrawn attempt or resize rebuilds from source.
#[derive(Default)]
struct Inline {
    layout: Option<Layout>,
    committed: usize,
    partial: String,
    render: ui::StreamRender,
    modal_height: Option<u16>,
}

impl Inline {
    fn advance(&mut self, app: &mut App, size: Size, mut encoder: Encoder<'_>) -> Paint {
        let area = size.screen();
        let (w, h) = (area.width, area.height);
        let verbose = app.viewed_agent().is_some() || app.settings().verbose;
        let (history, streaming) = match app.viewed_agent() {
            Some(run) => (
                ui::committed_history(&run.history, &run.tool_queue, None, true),
                run.streaming.as_deref(),
            ),
            None => (
                ui::committed_history(
                    &app.history,
                    app.tool_queue(),
                    app.tool_group_range().map(|r| r.start),
                    verbose,
                ),
                app.streaming_text(),
            ),
        };
        let flow = ui::view_flow(app, w, h, RESIZE_REFLOW_MAX_ROWS);
        // A flowed page fills this terminal. Leave both the reply and new
        // history in the App: nothing may land between the page's top and
        // bottom. Changing or leaving the flow rebuilds from source.
        let text = match streaming {
            Some(text) if flow.is_none() => encoder.store.redact_display(text),
            _ => Cow::Borrowed(""),
        };
        let layout = Layout {
            generation: app.history_generation(),
            agent: app.agent_view.clone(),
            theme: app.theme(),
            mascot: app.mascot(),
            verbose,
            flow: flow.as_ref().map(|f| f.signature),
        };
        let modal = ui::region_is_modal(app);
        let mut reset = self.layout.as_ref() != Some(&layout)
            || self.committed > history.len()
            || (self.modal_height.is_some() && !modal);
        let mut rows = Vec::new();
        if !reset && !self.partial.is_empty() {
            let landed = match history.get(self.committed) {
                Some(HistoryItem::Message(m)) if m.role == Role::Assistant => {
                    Some(encoder.store.redact_display(&m.text))
                }
                _ => None,
            };
            if let Some(reply) = landed.filter(|s| s.starts_with(&self.partial)) {
                // The frozen prefix is already in real scrollback. Only the
                // final frontier and spacer still belong to this message.
                rows.extend(self.render.finish(&reply, w));
                rows.push(Line::default());
                self.render.reset();
                self.partial.clear();
                self.committed += 1;
            } else if !text.starts_with(&self.partial) || history.len() != self.committed {
                reset = true;
            }
        }
        if reset {
            self.render.reset();
            self.partial.clear();
            rows = ui::banner_tail(
                ui::header_lines(app, w),
                ui::repaint_lines(
                    history,
                    w,
                    RESIZE_REFLOW_MAX_ROWS,
                    app.path_display(),
                    verbose,
                ),
            );
        } else if flow.is_none() && history.len() > self.committed {
            rows.extend(ui::repaint_lines(
                &history[self.committed..],
                w,
                RESIZE_REFLOW_MAX_ROWS,
                app.path_display(),
                verbose,
            ));
        }
        self.layout = Some(layout);
        if reset || flow.is_none() {
            self.committed = history.len();
        }
        let preview = if flow.is_some() {
            Some(Vec::new())
        } else if text.is_empty() {
            None
        } else {
            self.partial.push_str(&text[self.partial.len()..]);
            rows.extend(self.render.commit(&text, w));
            Some(
                self.render
                    .preview(&text, w, ui::stream_preview_max_rows(app, w, h)),
            )
        };
        if reset && let Some(flow) = flow {
            rows.extend(flow.lines);
        }
        let prior = app.stream_preview_rows();
        app.set_stream_preview_rows(preview.as_ref().map_or(1, |p| p.len() as u16));
        let height = live_region_height(app, area).clamp(1, h);
        let region = Rect::new(0, 0, w, height);
        let mut buf = Buffer::empty(region);
        ui::render_live_with_preview(region, &mut buf, app, preview.as_deref());
        let (x, y) = ui::cursor_position(region, app);
        let cursor = (x, y, ui::cursor_visible(app));
        app.set_stream_preview_rows(prior);
        // A modal can have pushed earlier rows into scrollback. A shorter
        // replacement or close must restore those rows in the same paint.
        if !reset && self.modal_height.is_some_and(|old| height < old) {
            self.layout = None;
            return self.advance(app, size, encoder);
        }
        self.modal_height = modal.then_some(height);
        Paint {
            size,
            reset,
            rows: rows.into_iter().map(|line| encoder.history(line)).collect(),
            region: encoder.region(&buf),
            pictures: encoder.pictures,
            cursor,
            modal,
            overlay: false,
        }
    }
}

pub(super) struct Screen {
    size: Size,
    cwd: PathBuf,
    nav: Navigation,
    inline: Inline,
    transcript: ui::TranscriptCache,
    recheck: bool,
    secrets_revision: u64,
    context: ui::ContextCache,
}

impl Screen {
    pub(super) fn new(size: Size, cwd: &Path) -> Self {
        Self {
            size,
            cwd: cwd.to_owned(),
            nav: Navigation::default(),
            inline: Inline::default(),
            transcript: ui::TranscriptCache::new(),
            recheck: true,
            secrets_revision: 0,
            context: ui::ContextCache::new(),
        }
    }

    pub(super) fn resize(&mut self, size: Size) {
        self.recheck = true;
        self.size = size;
        self.inline = Inline::default();
    }

    pub(super) fn pager_open(&self) -> bool {
        self.nav.view.is_overlay()
    }

    pub(super) fn classifier_open(&self) -> bool {
        self.nav.view == View::ContextDebug && self.nav.debug_page == DebugPage::Classifier
    }

    pub(super) fn key(&mut self, app: &mut App, key: KeyEvent) -> Action {
        // Even if a host-only form owns its keys, a second terminal can
        // still read either pager without sending a key to that form.
        if !self.pager_open()
            && original_terminal_page(app)
            && !app.modal_open()
            && key.modifiers.contains(KeyModifiers::CONTROL)
            && matches!(key.code, KeyCode::Char('o' | 'd'))
        {
            let debug = key.code == KeyCode::Char('d');
            self.nav = Navigation {
                view: if debug {
                    View::ContextDebug
                } else {
                    View::ToolOutput
                },
                follow: !debug,
                debug_page: self.nav.debug_page,
                debug_follow: debug,
                classifier_follow: debug,
                ..Navigation::default()
            };
            return if debug {
                Action::ToggleContextDebug
            } else {
                Action::ToggleToolView
            };
        }
        self.nav.swap(app);
        let action = if app.view.is_overlay() {
            // Reading history is local. A remote pager never restores a
            // checkout, even if a stale preview still highlights a message.
            if key.code == KeyCode::Enter {
                Action::None
            } else {
                app.on_key(key)
            }
        } else {
            let action = conversation_key(app, key);
            // on_shared_key restores the writer's view, even on an open.
            match action {
                Action::ToggleToolView => app.view = View::ToolOutput,
                Action::ToggleContextDebug => app.view = View::ContextDebug,
                _ => {}
            }
            action
        };
        if action == Action::ToggleContextDebug && app.view == View::Conversation {
            self.context.release();
        }
        self.nav.swap(app);
        action
    }

    pub(super) fn paint(
        &mut self,
        app: &mut App,
        secrets: &SecretRegistry,
    ) -> (Paint, Option<Duration>) {
        let settings = app.settings();
        let policy = ImagePolicy {
            show: settings.show_images,
            max_cols: settings.image_width,
            auto_resize: settings.auto_resize_images,
            available: self.size.font.is_some(),
            font: self.size.font.unwrap_or(images::DEFAULT_FONT_SIZE),
        };
        // A join and a resize rebuild from files, just like a local reflow.
        // Probe only then, never on a normal frame or each pager scroll.
        policy.with_layout(|| {
            if std::mem::take(&mut self.recheck) {
                self.transcript.clear();
                if images::showing() {
                    let history = app.viewed_agent().map_or(&app.history, |run| &run.history);
                    recheck_pictures(history);
                }
            }
            secrets.with_shared_display(|revision, store| {
                if revision != self.secrets_revision {
                    // Old rows and the reply prefix reflect the old values,
                    // even if the saved names and the history haven't changed.
                    self.inline = Inline::default();
                    self.transcript.clear();
                    self.secrets_revision = revision;
                }
                self.render(app, store)
            })
        })
    }

    fn render(&mut self, app: &mut App, store: &SecretStore) -> (Paint, Option<Duration>) {
        let area = self.size.screen();
        self.nav.swap(app);
        let paint = if app.view.is_overlay() {
            let mut buf = Buffer::empty(area);
            if app.view == View::ContextDebug {
                paint_context(app, &mut self.context, area, &mut buf);
            } else {
                paint_transcript(app, &mut self.transcript, area, &mut buf);
            }
            let mut encoder = Encoder::new(&self.cwd, store);
            let region = encoder.region(&buf);
            Paint {
                size: self.size,
                reset: false,
                rows: Vec::new(),
                region,
                pictures: encoder.pictures,
                cursor: (0, 0, false),
                modal: false,
                overlay: true,
            }
        } else {
            // Credential fields are terminal-local, not part of the draft.
            let login = app.key_onboarding.take();
            let private = app.secrets_page.take();
            let mcp = app.mcp_menu.take();
            // Enabling MCP from /settings can open a review containing
            // literal environment values. Hide it before building flow too.
            let review = app.config_review.take();
            // Don't leave a seemingly interactive /settings page where the
            // writer is reviewing a project. Keep the writer's toast intact.
            let covered = (review.is_some() && !app.modal_open()).then(|| {
                let saved = (app.settings_picker.take(), app.toast().cloned());
                app.show_toast(
                    "Finish the review in the original terminal",
                    alter_zero::app::ToastKind::Info,
                );
                saved
            });
            let mut paint = ui::frame(|| {
                // Mask before the editor wraps. A value split across two
                // terminal rows would not be caught by per-row masking.
                let original = match store.redact_display(app.input.text()) {
                    Cow::Borrowed(_) => None,
                    Cow::Owned(text) => {
                        let original = std::mem::take(&mut app.input);
                        let prefix = &original.text()[..original.cursor()];
                        app.input
                            .set_text_with_cursor(&text, store.redact_display(prefix).len());
                        Some(original)
                    }
                };
                let paint = self
                    .inline
                    .advance(app, self.size, Encoder::new(&self.cwd, store));
                if let Some(original) = original {
                    app.input = original;
                }
                paint
            });
            if let Some((settings, toast)) = covered {
                app.settings_picker = settings;
                match toast {
                    Some(toast) => app.show_toast(toast.text, toast.kind),
                    None => app.clear_toast(),
                }
                paint.cursor.2 = false;
            }
            app.config_review = review;
            app.mcp_menu = mcp;
            app.secrets_page = private;
            app.key_onboarding = login;
            paint
        };
        let next = ui::animation_frame_in(app).or_else(|| {
            app.ask()
                .and_then(|p| p.remaining)
                .map(|_| Duration::from_secs(1))
        });
        self.nav.swap(app);
        (paint, next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alter_zero::secrets::{SecretDraft, SecretValue, placeholder};

    fn screen() -> Screen {
        Screen::new(
            Size {
                width: 68,
                height: 24,
                font: Some(images::DEFAULT_FONT_SIZE),
            },
            Path::new("/"),
        )
    }

    fn text(rows: Vec<Row>) -> String {
        rows.into_iter()
            .map(|r| r.line(&[]).to_string())
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn attached_markdown_commits_once_and_withdrawals_rebuild() {
        let mut app = App::new();
        app.record_user_message("show me how");
        app.begin_stream();
        let mut screen = screen();
        let registry = SecretRegistry::default();
        assert!(screen.paint(&mut app, &registry).0.reset);
        app.push_chunk("**discard me**\n\nnext");
        assert!(text(screen.paint(&mut app, &registry).0.rows).contains("discard me"));
        let _ = app.withdraw_attempt();
        app.push_chunk("**unique start**\n\nunfinished");
        let first = screen.paint(&mut app, &registry).0;
        assert!(first.reset);
        let history = text(first.rows);
        assert!(!history.contains("discard me"));
        assert!(history.contains("unique start"));
        assert!(screen.paint(&mut app, &registry).0.rows.is_empty());
        app.push_chunk(" tail");
        app.finish_stream();
        let last = screen.paint(&mut app, &registry).0;
        assert!(!last.reset);
        let committed = text(last.rows);
        assert!(!committed.contains("unique start"));
        assert!(committed.contains("unfinished tail"));
    }

    fn example_store(value: &str) -> SecretStore {
        let mut store = SecretStore::new();
        store
            .apply(&SecretDraft {
                original: None,
                name: "EXAMPLE".into(),
                value: Some(SecretValue::new(value)),
                context: String::new(),
            })
            .unwrap();
        store
    }

    #[test]
    fn a_flowing_hooks_page_defers_both_streaming_and_finished_commits() {
        let mut visitor = screen();
        visitor.resize(Size {
            height: 5,
            ..visitor.size
        });
        let mut app = App::new();
        let secrets = SecretRegistry::default();
        app.begin_stream();
        app.open_hooks_menu(Default::default(), None, true);
        let first = visitor.paint(&mut app, &secrets).0;
        assert!(first.reset && visitor.inline.layout.as_ref().unwrap().flow.is_some());
        app.push_chunk("**held paragraph**\n\nunsettled");
        let streaming = visitor.paint(&mut app, &secrets).0;
        assert!(!streaming.reset);
        assert!(streaming.rows.is_empty(), "paragraph split the Hooks page");
        app.finish_stream();
        app.end_turn(1);
        let finished = visitor.paint(&mut app, &secrets).0;
        assert!(!finished.reset);
        assert!(
            finished.rows.is_empty(),
            "completed cells split the Hooks page"
        );
        app.close_hooks_menu();
        let after = visitor.paint(&mut app, &secrets).0;
        assert!(after.reset);
        let rows = text(after.rows);
        assert_eq!(rows.matches("held paragraph").count(), 1);
        assert_eq!(rows.matches("unsettled").count(), 1);
        assert!(visitor.paint(&mut app, &secrets).0.rows.is_empty());
    }

    #[test]
    fn a_row_keeps_known_placeholders_but_still_masks_across_spans() {
        let store = example_store("secret");
        let mut encoder = Encoder::new(Path::new("/"), &store);
        let masked = placeholder("EXAMPLE");
        let row = encoder.history(Line::from(vec![
            Span::raw(format!("{masked} sec")),
            Span::styled("ret", Style::default().bold()),
        ]));
        assert_eq!(text(vec![row]), format!("{masked} {masked}"));
        let mut app = App::new();
        app.input.set_text("secret");
        let draft = text(
            screen()
                .paint(&mut app, &SecretRegistry::new(store))
                .0
                .region,
        );
        assert!(draft.contains(&format!("❯ {masked}")), "{draft}");
    }

    #[test]
    fn shared_history_masks_messages_and_tool_cells_before_wrapping() {
        let value = "synthetic-credential-".repeat(5);
        let mut app = App::new();
        app.record_user_message(&value);
        app.begin_stream();
        app.push_chunk(&value);
        app.finish_stream();
        app.end_turn(1);
        app.begin_shell(&format!("echo {value}"));
        app.end_tool(&value, true);
        app.finish_stream();
        app.end_turn(1);
        let history = app.history.clone();
        let secrets = SecretRegistry::new(example_store(&value));
        let mut visitor = screen();
        let rows = text(visitor.paint(&mut app, &secrets).0.rows);
        visitor.key(
            &mut app,
            KeyEvent::new(KeyCode::Char('o'), KeyModifiers::CONTROL),
        );
        let pager = text(visitor.paint(&mut app, &secrets).0.region);
        for display in [rows, pager] {
            assert!(!display.contains("synthetic-credential-"), "{display}");
            assert_eq!(
                display.matches(&placeholder("EXAMPLE")).count(),
                4,
                "{display}"
            );
        }
        assert_eq!(app.history, history);
    }

    #[test]
    fn a_shared_live_thought_masks_before_the_preview_wraps() {
        let value = "synthetic-credential-".repeat(5);
        let mut app = App::new();
        app.begin_stream();
        app.begin_reasoning();
        app.push_thinking(&value);
        let secrets = SecretRegistry::new(example_store(&value));
        let page = text(screen().paint(&mut app, &secrets).0.region);
        assert!(page.contains("Thinking…"), "{page}");
        assert!(!page.contains("synthetic-credential-"), "{page}");
        assert!(page.contains(&placeholder("EXAMPLE")), "{page}");
        assert_eq!(app.reasoning(), Some(value.as_str()));
    }

    #[test]
    fn shared_questions_mask_before_wrapping_clipping_and_flowing() {
        use alter_zero::ask::{AskOption, AskQuestion, AskRequest};

        let value = "synthetic-credential-".repeat(5);
        let secrets = SecretRegistry::new(example_store(&value));
        let plain = AskQuestion {
            header: value.clone(),
            question: format!("Inspect {value}?"),
            options: vec![
                AskOption {
                    label: value.clone(),
                    description: value.clone(),
                    preview: None,
                },
                AskOption {
                    label: "Skip".into(),
                    description: "Not now".into(),
                    preview: None,
                },
            ],
            multi_select: false,
        };
        let mut preview = plain.clone();
        preview.header = "Preview".into();
        preview.options[0].preview = Some(value.clone());
        let request = AskRequest {
            id: "q".into(),
            questions: vec![plain, preview],
        };
        let mut app = App::new();
        app.open_ask(request.clone());
        let mut visitor = screen();
        for (visible, copies) in [("Inspect", 4), ("Notes:", 4), ("Submit answers", 5)] {
            let page = text(visitor.paint(&mut app, &secrets).0.region);
            assert!(page.contains(visible), "{page}");
            assert!(!page.contains("synthetic-credential-"), "{page}");
            assert_eq!(
                page.matches(&placeholder("EXAMPLE")).count(),
                copies,
                "{page}"
            );
            assert_eq!(app.ask().unwrap().request, request);
            let mut short = screen();
            short.resize(Size {
                height: 4,
                ..short.size
            });
            let paint = short.paint(&mut app, &secrets).0;
            let flowed = text(paint.rows);
            assert!(flowed.contains(&placeholder("EXAMPLE")), "{flowed}");
            assert!(!flowed.contains("synthetic-credential-"), "{flowed}");
            app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        }
    }

    #[test]
    fn replacing_secrets_rebuilds_a_warm_pager_and_the_inline_frontier() {
        let secrets = SecretRegistry::default();
        let mut visitor = screen();
        let mut app = App::new();
        let value = "synthetic-credential-".repeat(5);
        app.record_user_message(&value);
        let ctrl_o = KeyEvent::new(KeyCode::Char('o'), KeyModifiers::CONTROL);
        assert!(text(visitor.paint(&mut app, &secrets).0.rows).contains("synthetic-credential-"));
        visitor.key(&mut app, ctrl_o);
        assert!(text(visitor.paint(&mut app, &secrets).0.region).contains("synthetic-credential-"));
        secrets.replace(example_store(&value));
        let pager = text(visitor.paint(&mut app, &secrets).0.region);
        assert!(!pager.contains("synthetic-credential-"), "{pager}");
        assert!(pager.contains(&placeholder("EXAMPLE")));
        visitor.key(&mut app, ctrl_o);
        let refresh = visitor.paint(&mut app, &secrets).0;
        assert!(refresh.reset);
        let rows = text(refresh.rows);
        assert!(!rows.contains("synthetic-credential-"), "{rows}");
        assert!(rows.contains(&placeholder("EXAMPLE")));
        assert!(!visitor.paint(&mut app, &secrets).0.reset);
    }

    #[test]
    fn ctrl_o_masks_a_live_reply_and_the_tail_that_lands_between_draws() {
        let value = "synthetic-credential-".repeat(5);
        let secrets = SecretRegistry::new(example_store(&value));
        let mut visitor = screen();
        let mut app = App::new();
        app.begin_stream();
        app.push_chunk(&format!("{value}\n\nnext "));
        visitor.key(
            &mut app,
            KeyEvent::new(KeyCode::Char('o'), KeyModifiers::CONTROL),
        );
        for copies in 1..=2 {
            if copies == 2 {
                app.push_chunk(&value);
                app.finish_stream();
            }
            let page = text(visitor.paint(&mut app, &secrets).0.region);
            assert!(!page.contains("synthetic-credential-"), "{page}");
            assert_eq!(
                page.matches(&placeholder("EXAMPLE")).count(),
                copies,
                "{page}"
            );
        }
    }

    #[test]
    fn ctrl_o_masks_expanded_history_even_in_an_agent_view() {
        let value = "synthetic-credential-".repeat(5);
        let secrets = SecretRegistry::new(example_store(&value));
        let mut visitor = screen();
        let mut app = App::new();
        app.record_hook_note("Stop", &value, None);
        app.begin_stream();
        app.begin_reasoning();
        app.push_thinking(&value);
        app.finish_reasoning(1);
        app.start_agent_group(
            false,
            &[alter_zero::stream::AgentSpec {
                id: "a1".into(),
                description: "Summarize".into(),
                agent_type: "explore".into(),
                prompt: value.clone(),
                background: false,
                call_id: None,
                arguments: None,
            }],
        );
        visitor.key(
            &mut app,
            KeyEvent::new(KeyCode::Char('o'), KeyModifiers::CONTROL),
        );
        let page = text(visitor.paint(&mut app, &secrets).0.region);
        assert!(!page.contains("synthetic-credential-"), "{page}");
        assert_eq!(page.matches(&placeholder("EXAMPLE")).count(), 3, "{page}");
        app.open_agent_view("a1");
        let page = text(visitor.paint(&mut app, &secrets).0.region);
        assert!(!page.contains("synthetic-credential-"), "{page}");
        assert!(page.contains(&placeholder("EXAMPLE")), "{page}");
        assert!(
            ui::agent_transcript_lines(&app, 68)
                .unwrap()
                .iter()
                .any(|row| row.to_string().contains("synthetic-credential-")),
            "local rendering must not inherit the visitor's mask"
        );
    }

    #[test]
    fn the_last_chunk_of_a_landed_reply_is_masked_before_wrapping() {
        let value = "synthetic-credential-".repeat(5);
        let secrets = SecretRegistry::new(example_store(&value));
        let mut app = App::new();
        let mut visitor = screen();
        app.begin_stream();
        app.push_chunk("**first**\n\nnext ");
        assert!(text(visitor.paint(&mut app, &secrets).0.rows).contains("first"));
        app.push_chunk(&value);
        app.finish_stream();
        let last = visitor.paint(&mut app, &secrets).0;
        assert!(!last.reset);
        let rows = text(last.rows);
        assert!(!rows.contains("synthetic-credential-"), "{rows}");
        assert!(rows.contains(&placeholder("EXAMPLE")), "{rows}");
    }

    #[test]
    fn a_wrapped_draft_is_masked_before_render_without_changing_the_editor() {
        let value = "synthetic-credential-".repeat(5);
        let store = example_store(&value);
        let mut app = App::new();
        app.input.set_text(&value);
        let paint = screen().paint(&mut app, &SecretRegistry::new(store)).0;
        let rendered = text(paint.region);
        assert!(
            !rendered.contains("synthetic-credential-"),
            "value leaked across soft wraps"
        );
        assert!(rendered.contains(&placeholder("EXAMPLE")));
        assert_eq!(app.input.text(), value);
        assert_eq!(app.input.cursor(), value.len());
    }

    #[test]
    fn portable_rows_keep_wide_glyphs_and_styles_but_not_control_codes() {
        let area = Rect::new(0, 0, 12, 1);
        let mut buf = Buffer::empty(area);
        buf.set_string(0, 0, "a界x", Style::default().bold());
        let row = Encoder::new(Path::new("/"), &SecretStore::new())
            .region(&buf)
            .pop()
            .unwrap();
        let mut out = Buffer::empty(area);
        out.set_line(0, 0, &row.line(&[]), area.width);
        assert_eq!(buf, out);
        let untrusted = Row::Text(vec![(Style::default(), "\x1b]52;\x07\n".into())]);
        assert_eq!(untrusted.line(&[]).to_string(), "]52;");
    }

    #[test]
    fn an_attached_picture_survives_clipping_with_one_path_and_local_markers() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("portrait.png");
        image::RgbImage::new(100, 600).save(&file).unwrap();
        let path = file.to_str().unwrap();
        images::remember_size(path, (100, 600));
        let mut app = App::new();
        app.record_user_message_with_images("[Image #1]", vec![file.clone()]);
        let secrets = SecretRegistry::default();
        let mut visitor = screen();
        visitor.key(
            &mut app,
            KeyEvent::new(KeyCode::Char('o'), KeyModifiers::CONTROL),
        );
        let paint = visitor.paint(&mut app, &secrets).0;
        let wire = serde_json::to_string(&paint).unwrap();
        assert_eq!(
            wire.matches(path).count(),
            1,
            "the clipped picture needs one file reference"
        );
        let received: Paint = serde_json::from_str(&wire).unwrap();
        let pictures = received.local_pictures();
        let markers: Vec<_> = received
            .region
            .into_iter()
            .filter_map(|row| {
                images::carrier_parts(row.line(&pictures).spans.first()?.style.underline_color?)
            })
            .collect();
        assert!(markers.len() > 1);
        let (id, start) = markers[0];
        assert!(start > 0, "the first visible row is mid-picture");
        assert_eq!(images::placement(id).unwrap().path, path);
        assert_eq!(markers.last(), Some(&(id, 29)));

        // The character grid hasn't changed, only the terminal's font.
        for (font, rows) in [(Some((20, 40)), Some(15)), (None, None)] {
            visitor.resize(Size {
                font,
                ..visitor.size
            });
            let paint = visitor.paint(&mut app, &secrets).0;
            assert_eq!(paint.pictures.first().map(|p| p.rows), rows);
        }
    }

    #[test]
    fn picture_metadata_only_travels_for_valid_reservations_without_secrets() {
        let size = screen().size;
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("synthetic-private.png");
        image::RgbImage::new(30, 40).save(&file).unwrap();
        let path = file.to_str().unwrap();
        let picture = Picture {
            path: path.into(),
            cols: 3,
            rows: 2,
        };
        let place = picture.local(size).unwrap();
        let mut store = SecretStore::new();
        store
            .apply(&SecretDraft {
                original: None,
                name: "TOKEN".into(),
                value: Some(SecretValue::new("synthetic-private")),
                context: String::new(),
            })
            .unwrap();
        let style = Style::default().underline_color(images::carrier(place.id, 0));
        let mut encoder = Encoder::new(temp.path(), &store);
        encoder.history(Line::from(Span::styled("   ", style)));
        assert!(encoder.pictures.is_empty(), "secret in a filename");
        let empty = SecretStore::new();
        let mut encoder = Encoder::new(temp.path(), &empty);
        encoder.history(Line::from(Span::styled("   text", style)));
        encoder.history(Line::from(Span::styled(" ", style)));
        assert!(
            encoder.pictures.is_empty(),
            "non-picture rows advertised a file"
        );
        let places = [Some(place)];
        for row in [
            Row::Picture {
                index: 1,
                offset: 0,
            },
            Row::Picture {
                index: 0,
                offset: 2,
            },
            Row::Text(vec![(style, "   ".into())]),
        ] {
            assert!(
                row.line(&places)
                    .spans
                    .iter()
                    .all(|s| s.style.underline_color.is_none())
            );
        }
        assert!(picture.local(Size { font: None, ..size }).is_none());
        for (cols, rows) in [(0, 2), (3, 0), (size.width, 2), (3, 256)] {
            assert!(
                Picture {
                    path: path.into(),
                    cols,
                    rows
                }
                .local(size)
                .is_none()
            );
        }
        for path in [
            "relative.png",
            "/a\nfile",
            temp.path().to_str().unwrap(),
            "/dev/null",
        ] {
            assert!(
                Picture {
                    path: path.into(),
                    ..picture
                }
                .local(size)
                .is_none()
            );
        }
    }

    #[test]
    fn a_reflow_rechecks_pictures_instead_of_reserving_rows_for_a_vanished_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("image.png");
        image::RgbImage::new(40, 40).save(&file).unwrap();
        images::remember_size(file.to_str().unwrap(), (40, 40));
        let mut app = App::new();
        app.record_user_message_with_images("[Image #1]", vec![file.clone()]);
        let secrets = SecretRegistry::default();
        let mut visitor = screen();
        let first = visitor.paint(&mut app, &secrets).0;
        assert_eq!(first.pictures.len(), 1);
        std::fs::remove_file(&file).unwrap();
        visitor.resize(Size {
            width: 69,
            ..visitor.size
        });
        let second = visitor.paint(&mut app, &secrets).0;
        assert!(second.pictures.is_empty(), "reflow kept a stale image");
        assert_eq!(
            second.rows.len() + 3,
            first.rows.len(),
            "drop the spacer too"
        );
        image::RgbImage::new(40, 40).save(&file).unwrap();
        visitor.resize(Size {
            width: 70,
            ..visitor.size
        });
        assert_eq!(visitor.paint(&mut app, &secrets).0.pictures.len(), 1);
        visitor.key(
            &mut app,
            KeyEvent::new(KeyCode::Char('o'), KeyModifiers::CONTROL),
        );
        assert_eq!(visitor.paint(&mut app, &secrets).0.pictures.len(), 1);
        std::fs::remove_file(&file).unwrap();
        visitor.resize(Size {
            height: 26,
            ..visitor.size
        });
        assert!(
            visitor.paint(&mut app, &secrets).0.pictures.is_empty(),
            "Ctrl+O kept a stale reservation across resize"
        );
    }

    #[test]
    fn selecting_a_different_mascot_rebuilds_the_shared_banner() {
        let mut app = App::new();
        let secrets = SecretRegistry::default();
        let mut visitor = screen();
        assert!(visitor.paint(&mut app, &secrets).0.reset);
        assert!(!visitor.paint(&mut app, &secrets).0.reset);
        app.open_mascot_picker();
        app.on_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
        let old = app.mascot();
        app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert_ne!(app.mascot(), old);
        assert!(visitor.paint(&mut app, &secrets).0.reset);
    }

    #[test]
    fn ctrl_o_reads_all_history_without_changing_another_pager() {
        let mut app = App::new();
        for i in 0..50 {
            app.record_user_message(&format!("prompt number {i}"));
        }
        let mut other = screen();
        let ctrl_o = KeyEvent::new(KeyCode::Char('o'), KeyModifiers::CONTROL);
        app.on_key(ctrl_o);
        app.tool_scroll = 14;
        app.tool_follow = false;
        other.key(&mut app, ctrl_o);
        other.key(&mut app, KeyEvent::new(KeyCode::Home, KeyModifiers::NONE));
        let first = other.paint(&mut app, &SecretRegistry::default()).0;
        assert!(text(first.region).contains("prompt number 0"));
        other.key(&mut app, ctrl_o);
        assert!(!other.pager_open());
        assert_eq!(app.view, View::ToolOutput);
        assert_eq!(app.tool_scroll, 14);
        assert!(!app.tool_follow);
    }

    #[test]
    fn ctrl_d_and_tab_read_the_writer_with_independent_pages_and_moves() {
        let ctrl = |ch| KeyEvent::new(KeyCode::Char(ch), KeyModifiers::CONTROL);
        let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
        let mut app = App::new();
        app.set_system_prompt(Some("the writer's instructions".into()));
        for i in 0..50 {
            app.record_user_message(&format!("prompt number {i}\n"));
        }
        app.on_key(ctrl('d'));
        app.on_key(key(KeyCode::Tab));
        app.classifier_follow = false;
        app.classifier_scroll = 7;
        app.on_key(key(KeyCode::Right));
        let queued = app.debug_moves.clone();
        let mut visitor = screen();
        let secrets = SecretRegistry::default();
        assert_eq!(visitor.key(&mut app, ctrl('d')), Action::ToggleContextDebug);
        visitor.key(&mut app, key(KeyCode::Home));
        let first = text(visitor.paint(&mut app, &secrets).0.region);
        assert!(first.contains("C O N T E X T"), "{first}");
        assert!(first.contains("the writer's instructions"));
        assert!(first.contains("prompt number 0"));
        assert!(!first.contains("prompt number 49"));
        visitor.key(&mut app, ctrl('o'));
        visitor.key(&mut app, key(KeyCode::Tab));
        assert!(visitor.classifier_open());
        app.set_classifier_context(Some("Reviewed action: read file".into()));
        let other = text(visitor.paint(&mut app, &secrets).0.region);
        assert!(other.contains("C L A S S I F I E R"), "{other}");
        assert!(other.contains("Reviewed action: read file"));
        app.set_classifier_context(Some("Reviewed action: run tests".into()));
        assert!(
            text(visitor.paint(&mut app, &secrets).0.region).contains("Reviewed action: run tests")
        );
        visitor.key(&mut app, key(KeyCode::Tab));
        assert_eq!(text(visitor.paint(&mut app, &secrets).0.region), first);
        visitor.key(&mut app, key(KeyCode::End));
        app.record_user_message("newest");
        assert!(text(visitor.paint(&mut app, &secrets).0.region).contains("newest"));
        assert_eq!(
            visitor.key(&mut app, key(KeyCode::Char('q'))),
            Action::ToggleContextDebug
        );
        assert!(text(visitor.paint(&mut app, &secrets).0.region).contains('❯'));
        assert_eq!(app.view, View::ContextDebug);
        assert_eq!(app.debug_page, DebugPage::Classifier);
        assert_eq!(app.classifier_scroll, 7);
        assert!(!app.classifier_follow);
        assert_eq!(app.debug_moves, queued);
    }

    #[test]
    fn a_settings_review_never_paints_project_server_credentials_for_visitors() {
        use alter_zero::app::{ReviewItem, ReviewKey, ReviewKind, ReviewPage, ReviewSection};
        let mut app = App::new();
        app.open_settings();
        app.open_requested_review(vec![ReviewPage::new(
            ReviewKind::McpServers,
            vec![ReviewSection {
                scope: None,
                path: "project".into(),
                items: vec![ReviewItem {
                    key: ReviewKey::Server {
                        source: "project".into(),
                        name: "example".into(),
                        fingerprint: "fixture".into(),
                    },
                    title: "example".into(),
                    detail: vec!["KEY=review-only".into()],
                    change: None,
                    checked: false,
                }],
            }],
        )]);
        for height in [24, 5] {
            let mut visitor = Screen::new(
                Size {
                    width: 68,
                    height,
                    font: None,
                },
                Path::new("/"),
            );
            let paint = visitor.paint(&mut app, &SecretRegistry::default()).0;
            let visible = text(paint.region);
            assert!(!visible.contains("review-only"));
            assert!(!text(paint.rows).contains("review-only"));
            assert!(
                visible.contains("Finish the review in the original terminal"),
                "{visible}"
            );
            assert!(app.config_review.is_some());
            assert!(app.settings_picker.is_some());
            assert!(app.toast().is_none());
        }
    }

    #[test]
    fn a_writer_clear_retires_a_visitors_old_preview_even_if_it_is_still_scrolling() {
        let mut app = App::new();
        let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
        app.record_user_message("old");
        let mut visitor = screen();
        visitor.key(&mut app, key(KeyCode::Esc));
        visitor.key(&mut app, key(KeyCode::Esc));
        assert_eq!(visitor.nav.backtrack.selected, Some(0));
        for c in "/clear".chars() {
            app.on_key(key(KeyCode::Char(c)));
        }
        assert_eq!(app.on_key(key(KeyCode::Enter)), Action::Clear);
        visitor.paint(&mut app, &SecretRegistry::default());
        assert!(visitor.pager_open());
        assert_eq!(visitor.nav.backtrack, Backtrack::default());
    }

    #[test]
    fn a_visitor_clear_disarms_the_writers_rewind_without_closing_its_transcript() {
        for fresh in [false, true] {
            let mut app = App::new();
            let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
            app.record_user_message("old");
            app.on_key(key(KeyCode::Esc));
            app.on_key(key(KeyCode::Esc));
            assert_eq!(app.backtrack.selected, Some(0));
            let mut visitor = screen();
            for c in "/clear".chars() {
                visitor.key(&mut app, key(KeyCode::Char(c)));
            }
            assert_eq!(visitor.key(&mut app, key(KeyCode::Enter)), Action::Clear);
            if fresh {
                app.record_user_message("new");
            }
            assert_eq!(app.on_key(key(KeyCode::Enter)), Action::None);
            assert_eq!(app.view, View::ToolOutput);
            assert_eq!(app.history.len(), usize::from(fresh));
            assert_eq!(app.backtrack, Backtrack::default());
        }
    }

    #[test]
    fn a_shared_picker_owns_pager_keys_like_it_does_on_the_writer() {
        let mut app = App::new();
        app.open_theme_picker();
        let mut visitor = screen();
        for ch in ['o', 'd'] {
            let toggle = KeyEvent::new(KeyCode::Char(ch), KeyModifiers::CONTROL);
            assert_eq!(visitor.key(&mut app, toggle), app.on_key(toggle));
            assert!(!visitor.pager_open());
        }
    }

    #[test]
    fn a_host_setup_form_does_not_block_reading_either_pager() {
        let mut app = App::new();
        app.record_user_message("hello");
        app.open_secrets_page();
        for ch in ['o', 'd'] {
            let mut visitor = screen();
            let toggle = KeyEvent::new(KeyCode::Char(ch), KeyModifiers::CONTROL);
            visitor.key(&mut app, toggle);
            assert!(visitor.pager_open());
            assert!(app.secrets_page.is_some());
            assert_eq!(app.view, View::Conversation);
        }
    }
}
