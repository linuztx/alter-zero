//! The writer's per-terminal viewport, sibling of `tui::view`.
//! Only the renderer and Ctrl+O navigation are per screen. The composer,
//! gates and transcript belong to the one App (`docs/agents/agent-center.md`).

use std::borrow::Cow;
use std::mem::swap;
use std::time::Duration;

use alter_zero::app::{Action, App, Backtrack, HistoryItem, Mascot, PagerMove, Role, Theme, View};
use alter_zero::secrets::{SecretRegistry, SecretStore};
use alter_zero::ui;
use ratatui::buffer::{Buffer, CellWidth};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use serde::{Deserialize, Serialize};

use super::super::view::{RESIZE_REFLOW_MAX_ROWS, live_region_height, paint_transcript};
use super::{Size, conversation_key, original_terminal_page};

/// Only printable text and styling cross the socket. In particular, never
/// resolve another process's link or image handle in this process's tables.
#[derive(Serialize, Deserialize)]
pub(super) struct Row(Vec<(Style, String)>);

fn portable(mut style: Style) -> Style {
    style.underline_color = None;
    style
}

impl Row {
    fn masked(mut self, secrets: &SecretStore) -> Self {
        if !secrets.is_empty() {
            // Match across colour changes, not just within each span.
            let text: String = self.0.iter().map(|(_, s)| s.as_str()).collect();
            if let Cow::Owned(masked) = secrets.redact(&text) {
                self.0 = vec![(Style::default(), masked)];
            }
        }
        self
    }

    fn history(line: Line<'static>, secrets: &SecretStore) -> Self {
        Self(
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
        .masked(secrets)
    }

    fn region(buffer: &Buffer, secrets: &SecretStore) -> Vec<Self> {
        let mut rows = Vec::new();
        for cells in buffer.content.chunks(usize::from(buffer.area.width)) {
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
            rows.push(Self(runs).masked(secrets));
        }
        rows
    }

    pub(super) fn line(self) -> Line<'static> {
        Line::from(
            self.0
                .into_iter()
                .map(|(style, mut text)| {
                    text.retain(|c| !c.is_control());
                    Span::styled(text, portable(style))
                })
                .collect::<Vec<_>>(),
        )
    }
}

#[derive(Serialize, Deserialize)]
pub(super) struct Paint {
    pub size: Size,
    pub reset: bool,
    pub rows: Vec<Row>,
    pub region: Vec<Row>,
    pub cursor: (u16, u16, bool),
    pub modal: bool,
    pub transcript: bool,
}

#[derive(Default)]
struct Navigation {
    history: u64,
    view: View,
    backtrack: Backtrack,
    scroll: usize,
    follow: bool,
    moves: Vec<PagerMove>,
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
    fn advance(&mut self, app: &mut App, area: Rect, store: &SecretStore) -> Paint {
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
        let text = store.redact(streaming.unwrap_or_default());
        let flow = ui::view_flow(app, w, h, RESIZE_REFLOW_MAX_ROWS);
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
            if let Some(HistoryItem::Message(m)) = history.get(self.committed)
                && m.role == Role::Assistant
                && m.text.starts_with(&self.partial)
            {
                // The frozen prefix is already in real scrollback. Only the
                // final frontier and spacer still belong to this message.
                rows.extend(self.render.finish(&m.text, w));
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
        } else if history.len() > self.committed {
            rows.extend(ui::repaint_lines(
                &history[self.committed..],
                w,
                RESIZE_REFLOW_MAX_ROWS,
                app.path_display(),
                verbose,
            ));
        }
        self.layout = Some(layout);
        self.committed = history.len();
        let preview = if text.is_empty() {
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
            return self.advance(app, area, store);
        }
        self.modal_height = modal.then_some(height);
        Paint {
            size: Size::from(area),
            reset,
            rows: rows
                .into_iter()
                .map(|line| Row::history(line, store))
                .collect(),
            region: Row::region(&buf, store),
            cursor,
            modal,
            transcript: false,
        }
    }
}

pub(super) struct Screen {
    area: Rect,
    nav: Navigation,
    inline: Inline,
    transcript: ui::TranscriptCache,
}

impl Screen {
    pub(super) fn new(size: Size) -> Self {
        Self {
            area: size.screen(),
            nav: Navigation::default(),
            inline: Inline::default(),
            transcript: ui::TranscriptCache::new(),
        }
    }

    pub(super) fn resize(&mut self, size: Size) {
        self.area = size.screen();
        self.inline = Inline::default();
    }

    pub(super) fn transcript_open(&self) -> bool {
        self.nav.view == View::ToolOutput
    }

    pub(super) fn key(&mut self, app: &mut App, key: KeyEvent) -> Action {
        // Even if a host-only form owns its keys, a second terminal can
        // still open the transcript without sending Ctrl+O to that form.
        if !self.transcript_open()
            && original_terminal_page(app)
            && !app.modal_open()
            && key.modifiers.contains(KeyModifiers::CONTROL)
            && key.code == KeyCode::Char('o')
        {
            self.nav = Navigation {
                view: View::ToolOutput,
                follow: true,
                ..Navigation::default()
            };
            return Action::ToggleToolView;
        }
        self.nav.swap(app);
        let action = if app.view == View::ToolOutput {
            // Reading history is local. A remote pager never restores a
            // checkout, even if a stale preview still highlights a message.
            if key.code == KeyCode::Enter {
                Action::None
            } else {
                app.on_key(key)
            }
        } else {
            let action = conversation_key(app, key);
            if action == Action::ToggleToolView {
                app.view = View::ToolOutput;
            }
            action
        };
        self.nav.swap(app);
        action
    }

    pub(super) fn paint(
        &mut self,
        app: &mut App,
        secrets: &SecretRegistry,
    ) -> (Paint, Option<Duration>) {
        self.nav.swap(app);
        let paint = if app.view == View::ToolOutput {
            let mut buf = Buffer::empty(self.area);
            paint_transcript(app, &mut self.transcript, self.area, &mut buf);
            Paint {
                size: Size::from(self.area),
                reset: false,
                rows: Vec::new(),
                region: secrets.with(|store| Row::region(&buf, store)),
                cursor: (0, 0, false),
                modal: false,
                transcript: true,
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
                secrets.with(|store| {
                    // Mask before the editor wraps. A value split across two
                    // terminal rows would not be caught by per-row masking.
                    let original = match store.redact_message(app.input.text()).text {
                        Cow::Borrowed(_) => None,
                        Cow::Owned(text) => {
                            let original = std::mem::take(&mut app.input);
                            let prefix = &original.text()[..original.cursor()];
                            app.input.set_text_with_cursor(
                                &text,
                                store.redact_message(prefix).text.len(),
                            );
                            Some(original)
                        }
                    };
                    let paint = self.inline.advance(app, self.area, store);
                    if let Some(original) = original {
                        app.input = original;
                    }
                    paint
                })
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
        Screen::new(Size {
            width: 68,
            height: 24,
        })
    }

    fn text(rows: Vec<Row>) -> String {
        rows.into_iter()
            .map(|r| r.line().to_string())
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

    #[test]
    fn a_wrapped_draft_is_masked_before_render_without_changing_the_editor() {
        let mut store = SecretStore::new();
        let value = "synthetic-credential-".repeat(5);
        store
            .apply(&SecretDraft {
                original: None,
                name: "EXAMPLE".into(),
                value: Some(SecretValue::new(&value)),
                context: String::new(),
            })
            .unwrap();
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
        let row = Row::region(&buf, &SecretStore::new()).pop().unwrap();
        let mut out = Buffer::empty(area);
        out.set_line(0, 0, &row.line(), area.width);
        assert_eq!(buf, out);
        let untrusted = Row(vec![(Style::default(), "\x1b]52;\x07\n".into())]);
        assert_eq!(untrusted.line().to_string(), "]52;");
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
        assert!(!other.transcript_open());
        assert_eq!(app.view, View::ToolOutput);
        assert_eq!(app.tool_scroll, 14);
        assert!(!app.tool_follow);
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
                    },
                    title: "example".into(),
                    detail: vec!["KEY=review-only".into()],
                    change: None,
                    checked: false,
                }],
            }],
        )]);
        for height in [24, 5] {
            let mut visitor = Screen::new(Size { width: 68, height });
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
        assert!(visitor.transcript_open());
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
    fn a_shared_picker_owns_ctrl_o_like_it_does_on_the_writer() {
        let mut app = App::new();
        app.open_theme_picker();
        let mut visitor = screen();
        let ctrl_o = KeyEvent::new(KeyCode::Char('o'), KeyModifiers::CONTROL);
        assert_eq!(visitor.key(&mut app, ctrl_o), app.on_key(ctrl_o));
        assert!(!visitor.transcript_open());
    }

    #[test]
    fn a_host_setup_form_does_not_block_reading_the_shared_transcript() {
        let mut app = App::new();
        app.record_user_message("hello");
        app.open_secrets_page();
        let mut visitor = screen();
        visitor.key(
            &mut app,
            KeyEvent::new(KeyCode::Char('o'), KeyModifiers::CONTROL),
        );
        assert!(visitor.transcript_open());
        assert!(app.secrets_page.is_some());
        assert_eq!(app.view, View::Conversation);
    }
}
