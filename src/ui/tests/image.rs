//! The rows a picture reserves in the conversation (`docs/rendering/images.md`).
//!
//! The policy is process-global — the module's own doc says why — so every
//! test here holds [`policy_lock`] and puts the default back on the way out.

use std::sync::{Mutex, MutexGuard, OnceLock};

use super::*;
use crate::app::{HistoryItem, Message, Role, ToolCall, ToolStatus};
use crate::images::{self, ImagePolicy, registry::with_terminal};

fn policy_lock() -> MutexGuard<'static, ()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A session whose terminal can draw, at a 10x20 cell.
fn drawing(max_cols: u16) -> MutexGuard<'static, ()> {
    let guard = policy_lock();
    images::set_policy(ImagePolicy {
        show: true,
        available: true,
        max_cols,
        auto_resize: true,
        font: (10, 20),
    });
    guard
}

fn restore() {
    images::set_policy(ImagePolicy::default());
}

/// A resolved image `read` of `path`, exactly as the executor records one.
fn image_read(path: &str, px: (u32, u32)) -> HistoryItem {
    HistoryItem::Tool(ToolCall {
        name: "read".to_string(),
        args: path.to_string(),
        status: ToolStatus::Ok,
        output: crate::llm::tools::format_read_image("PNG", px.0, px.1, 4096),
        timestamp: String::new(),
        shell: false,
        truncated: false,
        context_output: None,
        approval_note: None,
        arguments: Some(format!("{{\"file_path\":\"{path}\"}}")),
        batch: None,
        call_id: None,
        position: None,
        run: crate::stream::ToolRun::default(),
        via_toolcall: false,
    })
}

/// A resolved `imagegen` call that saved `path`, exactly as the executor
/// records one: the prompt as its header, the fact line as its cell
/// (`docs/tools/imagegen.md`).
fn generated(path: &str, px: (u32, u32)) -> HistoryItem {
    let fact = crate::llm::imagegen::format_generated("PNG", px, 4096, path);
    HistoryItem::Tool(ToolCall {
        name: crate::llm::imagegen::IMAGEGEN_TOOL_DISPLAY.to_string(),
        args: "a red fox".to_string(),
        status: ToolStatus::Ok,
        output: fact.clone(),
        timestamp: String::new(),
        shell: false,
        truncated: false,
        context_output: Some(format!(
            "{fact}\nGenerated images are saved to /g by default."
        )),
        approval_note: None,
        arguments: Some(r#"{"prompt":"a red fox"}"#.to_string()),
        batch: None,
        call_id: None,
        position: None,
        run: crate::stream::ToolRun::default(),
        via_toolcall: false,
    })
}

#[test]
fn a_generated_image_draws_the_file_its_fact_line_names() {
    let _guard = drawing(120);
    let item = generated("/g/s/1.png", (1536, 1024));
    assert_eq!(
        item_images(&item),
        vec![("/g/s/1.png".to_string(), (1536, 1024))]
    );
    assert_eq!(item_image_paths(&item), vec!["/g/s/1.png".to_string()]);
    assert!(!marked_rows(&image_block_lines(&item, 100)).is_empty());
    restore();
}

#[test]
fn an_image_the_older_model_made_says_so_on_its_cell() {
    // The fallback's dim row (docs/tools/imagegen.md *The model*): the cell's last
    // row, inline and in Ctrl+O, the picture still drawn under it.
    let _guard = drawing(120);
    let mut tool = match generated("/g/s/1.png", (1536, 1024)) {
        HistoryItem::Tool(tool) => tool,
        _ => unreachable!(),
    };
    tool.add_note("Made with gpt-image-2 (Images 2.6 not available)");
    let row = |lines: Vec<Line<'static>>| {
        lines
            .last()
            .map(|line| {
                line.spans
                    .iter()
                    .map(|s| s.content.as_ref())
                    .collect::<String>()
            })
            .unwrap_or_default()
    };
    let paths = crate::app::PathDisplay::VERBATIM;
    for last in [
        row(tool_lines(&tool, 100, &paths)),
        row(crate::ui::tool::tool_full_lines(&tool, 100, &paths)),
    ] {
        assert!(last.contains("⎿"), "{last:?}");
        assert!(
            last.ends_with("Made with gpt-image-2 (Images 2.6 not available)"),
            "{last:?}"
        );
    }
    let item = HistoryItem::Tool(tool);
    assert!(!marked_rows(&image_block_lines(&item, 100)).is_empty());
    restore();
}

#[test]
fn a_failed_generation_draws_nothing() {
    let _guard = drawing(120);
    let mut tool = match generated("/g/s/1.png", (1536, 1024)) {
        HistoryItem::Tool(tool) => tool,
        _ => unreachable!(),
    };
    tool.status = ToolStatus::Failed;
    tool.output = "image generation failed: HTTP 500".to_string();
    let item = HistoryItem::Tool(tool);
    assert!(item_images(&item).is_empty());
    assert!(item_image_paths(&item).is_empty());
    restore();
}

fn marked_rows(lines: &[Line<'static>]) -> Vec<(u32, u16)> {
    lines
        .iter()
        .filter_map(|line| {
            let span = line.spans.first()?;
            images::carrier_parts(span.style.underline_color?)
        })
        .collect()
}

#[test]
fn an_image_read_reserves_a_blank_row_then_the_block() {
    let _guard = drawing(120);
    let item = image_read("/tmp/cat.png", (700, 689));
    let lines = image_block_lines(&item, 100);
    // Blank spacer first — the picture never butts against the `⎿` row.
    assert!(lines[0].spans.is_empty(), "a blank row leads");
    let marks = marked_rows(&lines);
    assert_eq!(lines.len(), marks.len() + 1, "every other row is reserved");
    // One id, rows numbered from 0 — which is how the paint boundary finds
    // the block's top-left corner.
    let id = marks[0].0;
    assert!(marks.iter().all(|&(other, _)| other == id));
    assert_eq!(
        marks.iter().map(|&(_, row)| row).collect::<Vec<_>>(),
        (0..u16::try_from(marks.len()).unwrap()).collect::<Vec<_>>()
    );
    // …and the block is exactly the footprint the geometry computed.
    let (cols, rows) = images::image_cells((700, 689), (10, 20), 120, 100).unwrap();
    assert_eq!(marks.len(), usize::from(rows));
    assert_eq!(lines[1].spans[0].content.chars().count(), usize::from(cols));
    restore();
}

#[test]
fn the_block_is_flush_left_not_indented_into_the_tool_gutter() {
    let _guard = drawing(120);
    let lines = image_block_lines(&image_read("/tmp/cat.png", (700, 689)), 100);
    // The very first span of the row is already the marked block: no leading
    // unmarked indent, so the picture starts at column 0 and gets the whole
    // width rather than hanging off the cell's `⎿` gutter.
    let first = &lines[1].spans[0];
    assert_eq!(lines[1].spans.len(), 1, "one span, the block itself");
    assert!(
        first
            .style
            .underline_color
            .and_then(images::carrier_parts)
            .is_some(),
        "column 0 is reserved, not indent"
    );
    restore();
}

#[test]
fn a_narrower_terminal_reserves_a_smaller_block() {
    let _guard = drawing(120);
    let item = image_read("/tmp/cat.png", (700, 689));
    let wide = image_block_lines(&item, 100);
    let narrow = image_block_lines(&item, 40);
    assert!(
        narrow.len() < wide.len(),
        "the same picture is fewer rows on a narrow terminal: {} vs {}",
        narrow.len(),
        wide.len()
    );
    restore();
}

#[test]
fn nothing_is_reserved_when_the_row_is_off_or_the_terminal_cannot_draw() {
    let _guard = policy_lock();
    let item = image_read("/tmp/cat.png", (700, 689));
    images::set_policy(ImagePolicy {
        show: false,
        available: true,
        ..ImagePolicy::default()
    });
    assert!(image_block_lines(&item, 100).is_empty(), "row off");
    images::set_policy(ImagePolicy {
        show: true,
        available: false,
        ..ImagePolicy::default()
    });
    assert!(image_block_lines(&item, 100).is_empty(), "no terminal");
    restore();
}

#[test]
fn a_read_that_was_not_an_image_reserves_nothing() {
    let _guard = drawing(120);
    let mut tool = match image_read("/tmp/notes.txt", (700, 689)) {
        HistoryItem::Tool(tool) => tool,
        _ => unreachable!(),
    };
    tool.output = "     1 alpha\n     2 beta".to_string();
    assert!(image_block_lines(&HistoryItem::Tool(tool), 100).is_empty());
    restore();
}

#[test]
fn the_path_comes_from_the_models_verbatim_arguments() {
    let _guard = drawing(120);
    // The header's one-line summary can be truncated; the recorded arguments
    // are the file the picture is actually read from.
    let mut tool = match image_read("/tmp/real.png", (64, 64)) {
        HistoryItem::Tool(tool) => tool,
        _ => unreachable!(),
    };
    tool.args = "…truncated…".to_string();
    let item = HistoryItem::Tool(tool.clone());
    assert_eq!(
        item_images(&item),
        vec![("/tmp/real.png".to_string(), (64, 64))]
    );
    // A call recorded under the parameter's old name, `path`, still finds
    // its file (docs/tools/tools.md).
    tool.arguments = Some(r#"{"path":"/tmp/old.png"}"#.to_string());
    assert_eq!(
        item_images(&HistoryItem::Tool(tool)),
        vec![("/tmp/old.png".to_string(), (64, 64))]
    );
    restore();
}

#[test]
fn a_pasted_attachment_draws_under_its_own_bubble() {
    let _guard = drawing(120);
    // The paste boundary records the size; without one there is nothing to
    // reserve, which is also the right answer for a resumed session whose
    // temp file is gone.
    let message = |path: &str| {
        HistoryItem::Message(Message {
            role: Role::User,
            text: "[Image #1] look".to_string(),
            timestamp: String::new(),
            images: vec![std::path::PathBuf::from(path)],
        })
    };
    assert!(
        image_block_lines(&message("/tmp/never-seen.png"), 100).is_empty(),
        "an unregistered path draws nothing"
    );
    images::remember_size("/tmp/pasted.png", (800, 600));
    let lines = image_block_lines(&message("/tmp/pasted.png"), 100);
    assert!(!lines.is_empty(), "a registered paste draws");
    assert_eq!(marked_rows(&lines).len(), lines.len() - 1);
    restore();
}

#[test]
fn every_file_a_picture_is_drawn_from_is_listed_for_the_recheck() {
    // What the boundary looks for again when a conversation is loaded or
    // rebuilt: an image read's file, whatever the registry knows of it, and
    // every Ctrl+V attachment a user message carries — a paste whose size was
    // never recorded included, since the recheck is what records it.
    let read = image_read("/alter-zero-tests/paths/read.png", (64, 64));
    assert_eq!(
        item_image_paths(&read),
        vec!["/alter-zero-tests/paths/read.png".to_string()]
    );
    let message = |role: Role| {
        HistoryItem::Message(Message {
            role,
            text: "[Image #1] [Image #2] compare".to_string(),
            timestamp: String::new(),
            images: vec![
                std::path::PathBuf::from("/alter-zero-tests/paths/1.png"),
                std::path::PathBuf::from("/alter-zero-tests/paths/2.png"),
            ],
        })
    };
    assert_eq!(
        item_image_paths(&message(Role::User)),
        vec![
            "/alter-zero-tests/paths/1.png".to_string(),
            "/alter-zero-tests/paths/2.png".to_string(),
        ]
    );
    assert!(
        item_image_paths(&message(Role::Assistant)).is_empty(),
        "only the user's own messages carry pastes"
    );
    let mut text = match image_read("/alter-zero-tests/paths/notes.txt", (1, 1)) {
        HistoryItem::Tool(tool) => tool,
        _ => unreachable!(),
    };
    text.output = "     1 alpha".to_string();
    assert!(
        item_image_paths(&HistoryItem::Tool(text)).is_empty(),
        "a text read draws no picture, so there is nothing to look for"
    );
}

#[test]
fn a_resumed_read_whose_file_is_gone_leaves_no_blank_rows() {
    // The reported bug, through the pure half: a conversation resumed after a
    // reboot carries a `read` of a screenshot that lived under `/tmp`. Its
    // fact line still says 1883x1007, so the block was reserved — a screenful
    // of blank rows between the cell and the reply, with no file left to
    // draw. The boundary's recheck finds no header there, and the
    // conversation reads exactly as it would with no picture at all.
    let _guard = drawing(120);
    let path = "/alter-zero-tests/gone/desktop-first.png";
    let history = vec![
        image_read(path, (1883, 1007)),
        HistoryItem::Message(Message {
            role: Role::Assistant,
            text: "That is the desktop.".to_string(),
            timestamp: String::new(),
            images: Vec::new(),
        }),
    ];
    images::recheck_pictures(history.iter().flat_map(item_image_paths), |_| None);
    assert!(
        image_block_lines(&history[0], 100).is_empty(),
        "no file, no rows"
    );
    let lines = conversation_lines(&history, 100, &PathDisplay::VERBATIM, true);
    images::set_policy(ImagePolicy::default());
    let pictureless = conversation_lines(&history, 100, &PathDisplay::VERBATIM, true);
    assert_eq!(lines, pictureless, "not one row is held for the picture");
    restore();
}

#[test]
fn the_conversation_puts_the_picture_between_the_cell_and_the_spacer() {
    let _guard = drawing(120);
    let history = vec![image_read("/tmp/cat.png", (700, 689))];
    let lines = conversation_lines(&history, 100, &PathDisplay::VERBATIM, true);
    let marks: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| {
            line.spans
                .first()
                .and_then(|s| s.style.underline_color)
                .and_then(images::carrier_parts)
                .is_some()
        })
        .map(|(at, _)| at)
        .collect();
    let first = *marks.first().expect("the picture is in the conversation");
    let last = *marks.last().unwrap();
    assert!(
        lines[first - 1].spans.is_empty(),
        "exactly one blank row between the cell and the picture"
    );
    assert!(!lines[first - 2].spans.is_empty(), "and the cell above it");
    assert_eq!(last, lines.len() - 2, "then the item's own trailing spacer");
    assert!(lines[last + 1].spans.is_empty());
    restore();
}

#[test]
fn an_attached_screen_tracks_the_owners_image_policy() {
    let _guard = drawing(120);
    let mut app = App::new();
    app.history
        .push(image_read("/tmp/live-view.png", (100, 60)));
    let mut mirror = MirrorView::default();
    let area = Rect::new(0, 0, 80, 30);
    let rows = |buf: &Buffer| {
        buf.content
            .chunks(80)
            .filter(|row| {
                row.iter()
                    .any(|c| images::carrier_parts(c.underline_color).is_some())
            })
            .count()
    };
    let (visible, _) = mirror.render(&mut app, area, None);
    images::set_policy(ImagePolicy {
        show: false,
        ..images::policy()
    });
    let (hidden, _) = mirror.render(&mut app, area, None);
    restore();
    assert_eq!(rows(&visible), 3);
    assert_eq!(rows(&hidden), 0);
}

#[test]
fn an_attached_screen_uses_the_viewers_cell_size_without_changing_other_threads() {
    let _guard = drawing(120);
    let mut app = App::new();
    app.history
        .push(image_read("/tmp/peer-cells.png", (100, 60)));
    let area = Rect::new(0, 0, 80, 30);
    let mut mirror = MirrorView::default();
    let mut render = || {
        let (buf, _) = mirror.render(&mut app, area, None);
        buf.content
            .chunks(80)
            .filter(|row| {
                row.iter()
                    .any(|c| images::carrier_parts(c.underline_color).is_some())
            })
            .count()
    };
    let owner = images::policy();
    let native = render();
    let (fine, other, restored) = with_terminal(Some((5, 10)), || {
        let other = std::thread::spawn(images::policy).join().unwrap();
        let rows = render();
        let blank = with_terminal(None, &mut render);
        ((rows, blank), other, render())
    });
    let after = images::policy();
    images::set_policy(ImagePolicy {
        show: false,
        ..owner
    });
    let disabled = with_terminal(Some((5, 10)), render);
    restore();
    assert_eq!((other, after), (owner, owner));
    assert_eq!(native, 3);
    assert_eq!(fine, (6, 0));
    assert_eq!(restored, 6);
    assert_eq!(disabled, 0);
}
