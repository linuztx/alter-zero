//! Render one owner's chat for another terminal (docs/sessions/command-center.md).
//! The inline sibling is `Session::repaint_conversation` in src/tui/view.rs.
//! The live region and pagers are the same builders. There is no local terminal
//! scrollback in this view, so keep only a screen of completed rows above it.

use ratatui::crossterm::event::KeyCode;
use ratatui::widgets::Clear;

use crate::app::{DebugPage, PagerMove, Theme, View, pager_move, replay_moves, settle_window};

use super::*;

/// Render caches for one attached terminal. No copy of the App, chat log,
/// credentials or pending actions. The owner's caches remain at its own width.
#[derive(Default)]
pub struct MirrorView {
    history: Option<HistoryKey>,
    tail: VecDeque<Line<'static>>,
    stream: StreamRender,
    stream_text: String,
    overflow: Option<Overflow>,
    transcript: TranscriptCache,
    context: ContextCache,
    tool: Pager,
    backtrack: Option<usize>,
    debug: Pager,
    classifier: Pager,
    preview: Pager,
}

/// The top of an inline prompt normally lives in terminal scrollback
/// (docs/architecture/view-flow.md). Only a window over it is needed here.
struct Overflow {
    signature: u64,
    hidden: usize,
    height: u16,
    offset: usize,
}

impl Overflow {
    fn observe(&mut self, code: KeyCode) {
        // Keep a row of overlap to anchor the reader between pages.
        let step = usize::from(self.height.saturating_sub(1).max(1));
        self.offset = match code {
            KeyCode::PageUp => (self.offset + step).min(self.hidden),
            KeyCode::PageDown => self.offset.saturating_sub(step),
            _ => 0,
        };
    }

    /// Move the live rows down and fill the vacated space from the end
    /// of the hidden prefix. There is never a second screen-sized buffer.
    fn paint(&self, buf: &mut Buffer, lines: &[Line<'static>]) {
        let area = buf.area;
        let count = self.offset.min(usize::from(area.height));
        buf.content.rotate_right(count * usize::from(area.width));
        let top = Rect::new(area.x, area.y, area.width, count as u16);
        Clear.render(top, buf);
        for (y, line) in (top.y..top.bottom()).zip(&lines[self.hidden - self.offset..]) {
            line.render(Rect::new(area.x, y, area.width, 1), buf);
        }
    }
}

/// A key moves every window, but the ceiling and entry starts depend on
/// that terminal's geometry. The owner may even fit the entire transcript.
/// Use exactly the same moves and tail-follow rules as App's own pagers.
#[derive(Default)]
struct Pager {
    position: Option<(usize, bool)>,
    moves: Vec<PagerMove>,
}

impl Pager {
    fn observe(&mut self, code: KeyCode, scroll: usize, follow: bool) {
        // On a Ctrl+D tab change the owner drops a pending entry step
        // and everything behind it. Earlier scrolls already took effect.
        if matches!(code, KeyCode::Tab | KeyCode::BackTab)
            && let Some(step) = self
                .moves
                .iter()
                .position(|mv| matches!(mv, PagerMove::Step(_)))
        {
            self.moves.truncate(step);
        }
        if let Some(mv) = pager_move(code) {
            self.position.get_or_insert((scroll, follow));
            self.moves.push(mv);
        }
    }

    fn stepping(&self) -> bool {
        self.moves.iter().any(|m| matches!(m, PagerMove::Step(_)))
    }

    fn settle(&mut self, seed: (usize, bool), max: usize, starts: &[usize]) -> usize {
        let (scroll, follow) = self.position.get_or_insert(seed);
        settle_window(scroll, follow, max);
        replay_moves(std::mem::take(&mut self.moves), scroll, follow, starts, max);
        *scroll
    }
}

#[derive(PartialEq, Eq)]
struct HistoryKey {
    size: Rect,
    generation: u64,
    agent: Option<String>,
    committed: usize,
    recorded: usize,
    verbose: bool,
    theme: Theme,
    images: crate::images::ImagePolicy,
}

impl MirrorView {
    /// Rows above the live end, when this display has a scrollable inline
    /// page. A fitting page leaves Page Up/Down with the normal key handler.
    #[must_use]
    pub fn inline_offset(&self) -> Option<usize> {
        self.overflow.as_ref().map(|flow| flow.offset)
    }

    /// Observe a key immediately before the owner handles it. Only pager
    /// motion is geometry-dependent. Selection, editing and all actions
    /// still belong to the single App.
    pub fn observe_key(&mut self, app: &App, code: KeyCode) {
        match app.view {
            View::ToolOutput => {
                if code == KeyCode::Esc
                    || app.backtrack.selected.is_some()
                        && matches!(code, KeyCode::Left | KeyCode::Right)
                {
                    // The new backtrack highlight determines the window.
                    // Replaying an earlier jump after it would hide it.
                    self.tool.moves.clear();
                } else {
                    self.tool.observe(code, app.tool_scroll, app.tool_follow);
                }
            }
            View::ContextDebug => match app.debug_page {
                DebugPage::Context => self.debug.observe(code, app.debug_scroll, app.debug_follow),
                DebugPage::Classifier => {
                    self.classifier
                        .observe(code, app.classifier_scroll, app.classifier_follow)
                }
            },
            View::ResumePicker => {
                if let Some(preview) = app.resume_picker.as_ref().and_then(|p| p.preview.as_ref()) {
                    if preview.state == ResumePreviewState::Ready {
                        self.preview.observe(code, preview.scroll, preview.follow);
                    }
                } else {
                    self.preview = Pager::default();
                }
            }
            View::Conversation | View::DiffReview => {
                if let Some(flow) = &mut self.overflow {
                    flow.observe(code);
                }
                self.tool = Pager::default();
                self.debug = Pager::default();
                self.classifier = Pager::default();
                self.preview = Pager::default();
                self.backtrack = None;
            }
        }
    }

    /// Build the screen before terminal-specific image stamping. The only
    /// injected values (stream preview height and pager offsets) are restored
    /// before returning. A viewer never changes the host's layout or scroll.
    pub fn render(
        &mut self,
        app: &mut App,
        area: Rect,
        preview: Option<&SessionTranscript>,
    ) -> (Buffer, Option<(u16, u16)>) {
        let mut buf = Buffer::empty(area);
        if app.view != View::Conversation || area.is_empty() {
            self.overflow = None;
        }
        if area.is_empty() {
            return (buf, None);
        }
        match app.view {
            View::Conversation => {
                let mut owner_layout = None;
                app.input.swap_wrap_cache(&mut owner_layout);
                let cursor = frame(|| self.conversation(app, area, &mut buf));
                app.input.swap_wrap_cache(&mut owner_layout);
                return (buf, cursor);
            }
            View::ToolOutput => {
                let saved = app.tool_scroll;
                let seed = (saved, app.tool_follow);
                if let Some(page) = agent_transcript(app, area.width) {
                    let max = tool_view_max_scroll_for(page.lines.len(), area.height);
                    let mut starts = Vec::new();
                    if self.tool.stepping() {
                        starts.extend(page.entries.iter().map(|entry| entry.start));
                    }
                    app.tool_scroll = self.tool.settle(seed, max, &starts);
                    render_tool_view(area, &mut buf, app, &page);
                } else {
                    let rows = self.transcript.line_count(app, area.width);
                    let max = tool_view_max_scroll_for(rows, area.height);
                    if self.backtrack != app.backtrack.selected {
                        self.backtrack = app.backtrack.selected;
                        let selection = self.transcript.selection(app, area.width);
                        let current = self.tool.position.unwrap_or(seed).0;
                        if let Some(scroll) = backtrack_scroll_for(selection, current, area.height)
                        {
                            self.tool.position = Some((scroll, false));
                        }
                    }
                    let mut starts = Vec::new();
                    if self.tool.stepping() {
                        starts.extend(
                            self.transcript
                                .entries(app, area.width)
                                .iter()
                                .map(|e| e.start),
                        );
                    }
                    app.tool_scroll = self.tool.settle(seed, max, &starts);
                    self.transcript.render(area, &mut buf, app);
                }
                app.tool_scroll = saved;
            }
            View::ContextDebug => {
                if app.debug_page == DebugPage::Classifier {
                    let body = classifier_body(app, area.width);
                    let saved = app.classifier_scroll;
                    let max = tool_view_max_scroll_for(body.len(), area.height);
                    app.classifier_scroll =
                        self.classifier
                            .settle((saved, app.classifier_follow), max, &body.headers);
                    render_context_view(area, &mut buf, app, &body);
                    app.classifier_scroll = saved;
                } else {
                    let body = self.context.body(app, area.width);
                    let saved = app.debug_scroll;
                    let max = tool_view_max_scroll_for(body.len(), area.height);
                    app.debug_scroll =
                        self.debug
                            .settle((saved, app.debug_follow), max, &body.headers);
                    render_context_view(area, &mut buf, app, body);
                    app.debug_scroll = saved;
                }
            }
            View::ResumePicker => {
                let saved = app
                    .resume_picker
                    .as_mut()
                    .and_then(|p| p.preview.as_mut())
                    .zip(preview)
                    .map(|(state, page)| {
                        let max = resume_preview_max_scroll(page.len(), area.height);
                        let starts = if self.preview.stepping() {
                            page.entry_starts()
                        } else {
                            Vec::new()
                        };
                        let saved = state.scroll;
                        state.scroll = self.preview.settle((saved, state.follow), max, &starts);
                        saved
                    });
                render_resume_picker(area, &mut buf, app, preview);
                if let Some((state, scroll)) = app
                    .resume_picker
                    .as_mut()
                    .and_then(|p| p.preview.as_mut())
                    .zip(saved)
                {
                    state.scroll = scroll;
                }
            }
            View::DiffReview => render_diff_view(app, area, &mut buf),
        }
        (buf, None)
    }

    /// Like the inline renderer, commit only the stable prefix of a stream.
    /// Typing or a spinner tick does not rebuild the history above the box.
    fn update_tail(&mut self, app: &App, area: Rect) -> Option<Vec<Line<'static>>> {
        let (history, queue, group, verbose, text) = match app.viewed_agent() {
            Some(run) => (
                &run.history,
                &run.tool_queue,
                None,
                true,
                run.streaming.as_deref(),
            ),
            None => (
                &app.history,
                app.tool_queue(),
                app.tool_group_range().map(|r| r.start),
                app.settings().verbose,
                app.streaming_text(),
            ),
        };
        let committed = committed_history(history, queue, group, verbose);
        let key = HistoryKey {
            size: area,
            generation: app.history_generation(),
            agent: app.agent_view.clone(),
            committed: committed.len(),
            recorded: history.len(),
            verbose,
            theme: active_theme(),
            images: crate::images::policy(),
        };
        let max = usize::from(area.height);
        let text = text.unwrap_or_default();
        // A retry can replace the whole reply between paints, including
        // while Ctrl+O is open. As in transcript::LiveReply a byte count
        // alone might now point inside a different UTF-8 character.
        if self.history.as_ref() != Some(&key) || !text.starts_with(self.stream_text.as_str()) {
            self.stream.reset();
            self.stream_text = String::new();
            self.tail =
                repaint_lines(committed, area.width, max, app.path_display(), verbose).into();
            self.history = Some(key);
        }
        if text.len() != self.stream_text.len() {
            self.tail.extend(self.stream.commit(text, area.width));
            self.tail.drain(..self.tail.len().saturating_sub(max));
            self.stream_text.push_str(&text[self.stream_text.len()..]);
        }
        (!text.is_empty() && queue.is_empty()).then(|| {
            let rows = stream_preview_max_rows(app, area.width, area.height);
            self.stream.preview(text, area.width, rows)
        })
    }

    fn conversation(&mut self, app: &mut App, area: Rect, buf: &mut Buffer) -> Option<(u16, u16)> {
        let preview = self.update_tail(app, area);
        let saved = app.stream_preview_rows();
        app.set_stream_preview_rows(preview.as_ref().map_or(1, |p| p.len() as u16));
        let height = live_region_height(app, area).clamp(1, area.height);
        let space = usize::from(area.height - height);
        let flow = view_flow(app, area.width, area.height, RESIZE_REFLOW_MAX_ROWS);
        let flowed = flow.as_ref().map_or(&[][..], |f| f.lines.as_slice());
        self.overflow = flow.as_ref().filter(|_| flowed.len() > space).map(|page| {
            let hidden = flowed.len() - space;
            let offset = self
                .overflow
                .as_ref()
                .filter(|prev| prev.signature == page.signature && prev.height == area.height)
                .map_or(0, |prev| prev.offset.min(hidden));
            Overflow {
                signature: page.signature,
                hidden,
                height: area.height,
                offset,
            }
        });
        let banner = if self.tail.len() + flowed.len() >= space {
            Vec::new()
        } else if app.banner_is_live() {
            banner_frame_lines(app, area.width)
        } else {
            banner_tail(header_lines(app, area.width), Vec::new())
        };
        let len = banner.len() + self.tail.len() + flowed.len();
        let lines = banner
            .iter()
            .chain(&self.tail)
            .chain(flowed)
            .skip(len.saturating_sub(space));
        let mut y = area.y;
        for line in lines {
            line.render(Rect::new(area.x, y, area.width, 1), buf);
            y += 1;
        }
        let live = Rect::new(area.x, y, area.width, height);
        render_live_with_preview(live, buf, app, preview.as_deref());
        let cursor = if let Some(flow) = self.overflow.as_ref().filter(|flow| flow.offset > 0) {
            flow.paint(buf, flowed);
            None
        } else if cursor_visible(app) {
            let (x, y) = cursor_position(live, app);
            Some((x.min(area.right() - 1), y.min(area.bottom() - 1)))
        } else {
            None
        };
        app.set_stream_preview_rows(saved);
        cursor
    }
}
