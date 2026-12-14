//! The command center's read-only sibling of `/resume`'s transcript preview
//! (`docs/agents/agent-center.md`). No recorder, checkpoint, backend or
//! input reader belongs to a follower.

use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use alter_zero::session;
use alter_zero::stream::CancelToken;
use alter_zero::ui::{self, SessionTranscript, SessionTranscriptJob};
use alter_zero::wake::Bell;
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher, WatcherKind};
use same_file::Handle;
use tokio::sync::mpsc::UnboundedSender;

use super::Session;
use super::resume::SessionRead;

/// A token identifies one subscription, including its width. Back and
/// re-enter on the same path can never accept the previous worker's rows.
pub(super) struct Follower {
    cancel: CancelToken,
    width: u16,
    page: Option<SessionTranscript>,
}

impl Drop for Follower {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

pub(super) struct Update {
    token: CancelToken,
    watching: bool,
    page: Option<Batch>,
}

enum Batch {
    Replace(SessionTranscript),
    Append(SessionTranscript),
}

impl Session<'_> {
    /// Initial contention, deliberate retry, or a new width. Leave the
    /// previous page visible while a replacement renders off the loop.
    pub(super) fn start_follow(&mut self) {
        let Some(preview) = self.app.center_preview() else {
            return;
        };
        let Some(row) = self.app.center_session() else {
            return;
        };
        let path = preview.path.clone();
        let id = row.id.clone();
        let width = ui::resume_preview_width(self.term.screen().width);
        let job = SessionTranscriptJob::new(width, self.app.path_display());
        let cancel = CancelToken::new();
        let page = self
            .follower
            .take()
            .and_then(|mut previous| previous.page.take());
        self.follower = Some(Follower {
            cancel: cancel.clone(),
            width,
            page,
        });
        let tx = self.session_read_tx.clone();
        std::thread::spawn(move || follow(path, id, job, cancel, tx));
    }

    pub(super) fn on_follow_update(&mut self, update: Update) {
        let Some(held) = self.follower.as_mut().filter(|f| f.cancel == update.token) else {
            return;
        };
        match update.page {
            Some(Batch::Replace(page)) => held.page = Some(page),
            Some(Batch::Append(rows)) => {
                if let Some(page) = &mut held.page {
                    page.append(rows);
                }
            }
            None => {} // An unreadable file never blanks a good page.
        }
        self.app
            .set_center_preview(held.page.is_some(), update.watching);
    }

    pub(super) fn draw_follow(&mut self) -> io::Result<()> {
        let screen = self.term.screen();
        let width = ui::resume_preview_width(screen.width);
        if self.follower.as_ref().is_none_or(|f| f.width != width) {
            self.start_follow();
        }
        let page = self.follower.as_ref().and_then(|f| f.page.as_ref());
        #[cfg(unix)]
        if let Some(mirror) = self.attachments.mirror(width, screen.height) {
            self.app
                .settle_center_scroll(ui::mirror_max_scroll(page, mirror.lines, screen.height));
            return self
                .term
                .draw_overlay(|area, buf| ui::render_mirror(area, buf, &self.app, page, &mirror));
        }
        if let Some(page) = page {
            self.app
                .settle_center_scroll(ui::resume_preview_max_scroll(page.len(), screen.height));
        }
        self.term
            .draw_overlay(|area, buf| ui::render_center_preview(area, buf, &self.app, page))
    }
}

/// Watch the parent: a rewind renames a new file over the old one. Only
/// writes to this rollout matter, never sibling lock files or our own reads.
fn changed(event: &Event, path: &Path) -> bool {
    use notify::EventKind;
    use notify::event::{MetadataKind, ModifyKind};

    let read = matches!(
        event.kind,
        EventKind::Access(_) | EventKind::Modify(ModifyKind::Metadata(MetadataKind::AccessTime))
    );
    event.need_rescan() || (!read && event.paths.iter().any(|p| p == path))
}

fn subscribe(path: &Path, bell: Bell, failed: Arc<AtomicBool>) -> Option<RecommendedWatcher> {
    if matches!(RecommendedWatcher::kind(), WatcherKind::PollWatcher) {
        return None;
    }
    let target = path.to_owned();
    let mut watcher =
        notify::recommended_watcher(move |result: notify::Result<Event>| match result {
            Ok(event) if changed(&event, &target) => bell.ring(),
            Err(_) => {
                failed.store(true, Ordering::Release);
                bell.ring();
            }
            _ => {}
        })
        .ok()?;
    watcher
        .watch(path.parent()?, RecursiveMode::NonRecursive)
        .ok()?;
    Some(watcher)
}

/// The bell is a single pending read, including changes during a render.
/// Arm it before the first read so the gap after the lock attempt is covered.
fn follow(
    path: PathBuf,
    id: String,
    job: SessionTranscriptJob,
    cancel: CancelToken,
    tx: UnboundedSender<SessionRead>,
) {
    let path = path.canonicalize().unwrap_or(path);
    let bell = Bell::new();
    let _stop = cancel.wake_on_cancel(&bell.waker());
    let failed = Arc::new(AtomicBool::new(false));
    let watcher = subscribe(&path, bell.clone(), Arc::clone(&failed));
    let mut cursor = Cursor::default();
    while !cancel.is_cancelled() {
        let page = cursor.read(&path, &id, &job, &cancel).ok();
        let watching = watcher.is_some() && !failed.load(Ordering::Acquire);
        let update = Update {
            token: cancel.clone(),
            watching: watching && page.is_some(),
            page,
        };
        if cancel.is_cancelled()
            || tx.send(SessionRead::Follow(Box::new(update))).is_err()
            || !watching
        {
            return;
        }
        bell.wait(None);
    }
}

/// The OS handle pins the last identity even after a rename. The offset
/// never advances over an unfinished line, even if it already parses as JSON.
#[derive(Default)]
struct Cursor {
    file: Option<Handle>,
    offset: u64,
}

impl Cursor {
    fn read(
        &mut self,
        path: &Path,
        id: &str,
        job: &SessionTranscriptJob,
        cancel: &CancelToken,
    ) -> io::Result<Batch> {
        let mut file = Handle::from_file(std::fs::File::open(path)?)?;
        let len = file.as_file().metadata()?.len();
        let reset = self.file.as_ref() != Some(&file) || len < self.offset;
        let start = if reset { 0 } else { self.offset };
        let input = file.as_file_mut();
        input.seek(SeekFrom::Start(start))?;
        let reader = BufReader::new(input.take(len - start));
        let (items, consumed) = session::read_saved_items(reader, id, reset, cancel)?;
        super::view::recheck_pictures(&items);
        let page = job
            .render_until(&items, cancel)
            .ok_or(io::ErrorKind::Interrupted)?;
        self.file = Some(file);
        self.offset = start + consumed;
        Ok(if reset {
            Batch::Replace(page)
        } else {
            Batch::Append(page)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use notify::EventKind;
    use notify::event::{AccessKind, Flag, MetadataKind, ModifyKind, RenameMode};
    use std::fs;

    #[test]
    fn only_writes_replacements_and_rescans_wake_the_reader() {
        let path = Path::new("day/chat.jsonl");
        let at = |kind| Event::new(kind).add_path(path.to_owned());
        let rename = Event::new(EventKind::Modify(ModifyKind::Name(RenameMode::Both)))
            .add_path("day/rewrite.tmp".into());
        assert!(!changed(&rename, path));
        assert!(changed(&rename.add_path(path.to_owned()), path));
        assert!(changed(
            &Event::new(EventKind::Any).set_flag(Flag::Rescan),
            path
        ));
        assert!(changed(&at(EventKind::Modify(ModifyKind::Any)), path));
        assert!(!changed(&at(EventKind::Access(AccessKind::Read)), path));
        let access_time = ModifyKind::Metadata(MetadataKind::AccessTime);
        assert!(!changed(&at(EventKind::Modify(access_time)), path));
    }

    #[test]
    fn cursor_follows_an_append_and_rechecks_identity_even_on_a_larger_replacement() {
        use std::io::Write;

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("chat.jsonl");
        let temp = dir.path().join("next");
        let meta = r#"{"timestamp":"t","type":"session_meta","payload":{"id":"here","timestamp":"t","cwd":"/","model":"demo","originator":"test","version":"0"}}"#;
        let row = r#"{"timestamp":"t","type":"message","payload":{"role":"user","text":"hello","timestamp":"t"}}"#;
        let job = SessionTranscriptJob::new(80, &alter_zero::app::PathDisplay::default());
        let mut cursor = Cursor::default();
        let mut read = || cursor.read(&path, "here", &job, &CancelToken::new());
        fs::write(&path, format!("{meta}\n{row}\n{row}")).unwrap();
        let Batch::Replace(first) = read().unwrap() else {
            panic!("initial read")
        };
        assert!(!first.is_empty());
        fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap()
            .write_all(b"\n")
            .unwrap();
        assert!(matches!(read(), Ok(Batch::Append(rows)) if rows.len() == first.len()));
        let more = format!("{meta}\n{row}\n{row}\n{row}\n");
        fs::write(&temp, more.replace("here", "away")).unwrap();
        fs::rename(&temp, &path).unwrap();
        assert!(matches!(read(), Err(e) if e.kind() == io::ErrorKind::InvalidData));
        fs::write(&temp, more).unwrap();
        fs::rename(&temp, &path).unwrap();
        assert!(matches!(read(), Ok(Batch::Replace(rows)) if rows.len() == 3 * first.len()));
    }
}
