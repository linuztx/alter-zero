//! A live screen for attached terminals (`docs/sessions/agent-center.md`).
//!
//! Keep only the latest screenful of committed rows while someone is
//! watching. They are still lines, so a clipped picture retains its row
//! offsets and each terminal can use its own image protocol. A new frame
//! consumes the same live region or pager as the owner's ordinary draw.

use std::collections::VecDeque;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::widgets::Widget;

pub(super) struct Mirror {
    history: VecDeque<Line<'static>>,
    pub(super) buffer: Buffer,
    pub(super) cursor: Option<(u16, u16)>,
    pub(super) ready: bool,
}

impl Mirror {
    pub(super) fn new(screen: Rect) -> Self {
        Self {
            history: VecDeque::new(),
            buffer: Buffer::empty(screen),
            cursor: None,
            ready: false,
        }
    }

    pub(super) fn replace(&mut self, lines: &[Line<'static>]) {
        self.history.clear();
        self.insert(lines);
    }

    pub(super) fn insert(&mut self, lines: &[Line<'static>]) {
        let limit = usize::from(self.buffer.area.height);
        let lines = &lines[lines.len().saturating_sub(limit)..];
        let keep = limit - lines.len();
        self.history
            .drain(..self.history.len().saturating_sub(keep));
        self.history.extend(lines.iter().cloned());
    }

    pub(super) fn live(
        &mut self,
        buf: &Buffer,
        cursor: Option<(u16, u16)>,
        anchor: Option<&super::anchor::Anchor>,
    ) {
        let screen = self.buffer.area;
        if screen.is_empty() || screen.width != buf.area.width || buf.area.height > screen.height {
            return;
        }
        let top = (self.history.len() as u16).min(screen.height - buf.area.height);
        // Only the startup banner can change after a row was committed.
        // Leave history at rest so that a blink never follows it offscreen.
        let pose = anchor.and_then(|anchor| {
            Some((
                anchor.top(top)?,
                anchor.due().unwrap_or_else(|| anchor.shown()),
            ))
        });
        self.buffer.reset();
        for (i, line) in self.history.iter().rev().take(usize::from(top)).enumerate() {
            let y = top - 1 - i as u16;
            let line = pose
                .and_then(|(first, rows)| rows.get(usize::from(y.checked_sub(first)?)))
                .unwrap_or(line);
            line.render(Rect::new(0, y, screen.width, 1), &mut self.buffer);
        }
        let start = usize::from(top) * usize::from(screen.width);
        self.buffer.content[start..start + buf.content.len()].clone_from_slice(&buf.content);
        self.cursor = cursor.map(|(x, y)| (x, top + y.saturating_sub(buf.area.y)));
        self.ready = true;
    }

    pub(super) fn overlay(&mut self, buf: &Buffer) {
        self.buffer.clone_from(buf);
        self.cursor = None;
        self.ready = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::buffer::Cell;

    fn region(top: u16, height: u16, text: &str) -> Buffer {
        let mut live = Buffer::empty(Rect::new(0, top, 12, height));
        live.set_string(0, top, text, ratatui::style::Style::new());
        live
    }

    fn rows(mirror: &Mirror) -> Vec<String> {
        mirror
            .buffer
            .content
            .chunks(12)
            .map(|row| {
                row.iter()
                    .map(Cell::symbol)
                    .collect::<String>()
                    .trim_end()
                    .to_owned()
            })
            .collect()
    }

    #[test]
    fn sharing_rebases_real_terminal_coordinates_and_keeps_the_visible_tail() {
        let mut mirror = Mirror::new(Rect::new(0, 0, 12, 4));
        mirror.insert(&["first".into()]);
        mirror.live(&region(21, 1, "type"), Some((3, 21)), None);
        assert_eq!(rows(&mirror), ["first", "type", "", ""]);
        assert_eq!(mirror.cursor, Some((3, 1)));

        mirror.insert(
            &(0..100)
                .map(|i| Line::from(i.to_string()))
                .collect::<Vec<_>>(),
        );
        mirror.live(&region(1, 2, "prompt"), None, None);
        assert_eq!(rows(&mirror), ["98", "99", "prompt", ""]);
        assert_eq!(mirror.cursor, None);
        mirror.live(&region(0, 1, "edit"), Some((2, 0)), None);
        assert_eq!(rows(&mirror), ["97", "98", "99", "edit"]);
        assert_eq!(mirror.cursor, Some((2, 3)));
    }

    #[test]
    fn the_pager_shares_its_screen_and_keeps_the_chat_beneath_it() {
        let mut mirror = Mirror::new(Rect::new(0, 0, 12, 4));
        mirror.insert(&["chat".into()]);
        mirror.live(&region(0, 1, "draft"), Some((4, 0)), None);
        mirror.overlay(&region(0, 4, "pager"));
        assert_eq!(rows(&mirror), ["pager", "", "", ""]);
        assert_eq!(mirror.cursor, None);
        mirror.insert(&["reply".into()]);
        mirror.live(&region(0, 1, "draft"), Some((4, 0)), None);
        assert_eq!(rows(&mirror), ["chat", "reply", "draft", ""]);
        assert_eq!(mirror.cursor, Some((4, 2)));
    }
}
