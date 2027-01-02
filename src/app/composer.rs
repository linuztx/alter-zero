//! The composer's editing seams around the [`TextArea`](crate::textarea::TextArea):
//! bracketed-paste placeholders, Ctrl+V image attachments, and the `!` shell
//! mode. See `docs/input/paste.md`, `docs/input/image-paste.md`, `docs/input/shell-command.md`.

use super::types::IMAGE_INPUT_TOKENS;
use super::*;

/// The notice shown when Enter is pressed on a bare `!` (no command) — codex's
/// `Prefix a command with ! to run it locally`.
pub const SHELL_EMPTY_NOTICE: &str = "Type a command after ! to run it locally (e.g. !ls)";

/// The composer's draft while a modal has the box.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SavedDraft {
    text: String,
    cursor: usize,
    shell_mode: bool,
}

/// The shell command in `input`, if it is a **`!`-prefixed** line: a leading
/// `!` followed by the rest of the line (spaces and all — unlike
/// [`command_query`], a shell command obviously contains whitespace). `Some("")`
/// for a lone `!`. This is what flips the composer into "shell mode" (the red
/// footer hint) and, on Enter from an idle composer, runs the rest locally. A
/// port of codex's `is_bash_shell_command`; see `docs/input/shell-command.md`.
#[must_use]
pub fn shell_query(input: &str) -> Option<&str> {
    input.strip_prefix('!')
}

/// How many earlier occurrences of the placeholder at `span` precede it in
/// `text` — the ordinal pairing a placeholder occurrence to its list entry
/// (occurrences in text order correspond to `(placeholder, value)` pairs in
/// list order; see `paste::distribute_images`).
fn occurrence_ordinal(text: &str, span: &Range<usize>) -> usize {
    let placeholder = &text[span.clone()];
    text[..span.start].matches(placeholder).count()
}

/// The `(placeholder, ordinal)` of every placeholder occurrence lying fully
/// inside `span`, **highest ordinal first** — so removing the pairs in order
/// can never shift a later removal's ordinal (the occurrences before the span
/// are what an ordinal counts, and those never move).
fn swallowed_placeholders<T>(
    text: &str,
    span: &Range<usize>,
    pairs: &[(String, T)],
) -> Vec<(String, usize)> {
    let mut hits: Vec<(String, usize)> = crate::paste::placeholder_spans(text, pairs)
        .into_iter()
        .filter(|ph| ph.start >= span.start && ph.end <= span.end)
        .map(|ph| {
            let ordinal = occurrence_ordinal(text, &ph);
            (text[ph].to_string(), ordinal)
        })
        .collect();
    hits.reverse();
    hits
}

/// Remove and return the value of the pair backing the `ordinal`-th occurrence
/// of `placeholder`; `None` when no pair sits at that ordinal (the occurrence
/// was an unbacked marker recalled as plain text).
fn remove_nth_pair<V>(
    pairs: &mut Vec<(String, V)>,
    placeholder: &str,
    ordinal: usize,
) -> Option<V> {
    let pos = pairs
        .iter()
        .enumerate()
        .filter(|(_, (ph, _))| ph == placeholder)
        .map(|(i, _)| i)
        .nth(ordinal)?;
    Some(pairs.remove(pos).1)
}

/// Add a paste to the search of a picker that takes Space as a key: what was
/// copied, on one line, and the highlight back on the first match, as on
/// typing. Blanks alone are no search.
fn extend_search(query: &mut String, selected: &mut usize, pasted: &str) {
    let flat = pasted.split_whitespace().collect::<Vec<_>>().join(" ");
    if !flat.is_empty() {
        query.push_str(&flat);
        *selected = 0;
    }
}

impl App {
    /// Handle a bracketed paste. It goes where a key would
    /// (`docs/input/paste.md` *Where a paste goes*): the page or modal over
    /// the composer takes it into its field, or swallows it when it has none,
    /// so nothing lands in a draft the user can't see. Only with nothing over
    /// the box is it the draft's.
    pub fn on_paste(&mut self, pasted: &str) {
        // A paste is a sign of the user like a key (docs/screen/mascot-animation.md
        // *The nap*).
        self.keys_taken = self.keys_taken.wrapping_add(1);
        match self.view {
            View::Conversation => {}
            View::ResumePicker => return self.paste_into_resume_search(pasted),
            View::DiffReview => return self.paste_into_diff_search(pasted),
            // The read-only views have no field.
            View::ToolOutput | View::ContextDebug => return,
        }
        // In the order [`on_key`](App::on_key) asks who has the keys.
        if self.ask.is_some() {
            self.paste_into_ask(pasted);
        } else if self.elicit.is_some() {
            self.paste_into_elicit(pasted);
        } else if self.permission.is_some() {
            self.paste_into_amend(pasted);
        } else if self.config_review.is_some() || self.open_elsewhere.is_some() {
            // Questions about the session itself, with nothing to type into.
        } else if self.history_search.is_some() {
            // An open Ctrl+R search extends its query (readline's
            // paste-into-isearch) instead of editing the doomed preview
            // underneath: the next rerun/cancel set_texts over the composer.
            // Control characters would corrupt the single-row search line, so
            // they flatten to spaces. See `docs/input/history-search.md`.
            let sanitised = pasted.replace(|c: char| c.is_control(), " ");
            self.edit_search_query(|query| query.push_str(&sanitised));
        } else if self.model_picker.is_some() {
            self.paste_into_model_filter(pasted);
        } else if self.key_onboarding.is_some() {
            self.paste_into_key_onboarding(pasted);
        } else if let Some(page) = &self.goal_page {
            // Goal edits are literal multiline input, like an amend field.
            if matches!(page, GoalPage::Edit) {
                self.insert_paste_at_cursor(pasted);
            }
        } else if self.secrets_page.is_some() {
            self.paste_into_secrets_page(pasted);
        } else if self.mcp_menu.is_some() {
            self.paste_into_mcp_auth(pasted);
        } else if self.plugins_menu.is_some() {
            self.paste_into_plugins(pasted);
        } else if let Some(menu) = &mut self.skills_menu {
            extend_search(&mut menu.query, &mut menu.selected, pasted);
        } else if let Some(picker) = &mut self.settings_picker {
            extend_search(&mut picker.query, &mut picker.selected, pasted);
        } else if let Some(picker) = &mut self.mascot_picker {
            extend_search(&mut picker.query, &mut picker.selected, pasted);
        } else if let Some(picker) = &mut self.spinner_picker {
            extend_search(&mut picker.query, &mut picker.selected, pasted);
        } else if let Some(picker) = &mut self.theme_picker {
            extend_search(&mut picker.query, &mut picker.selected, pasted);
        } else if !self.fieldless_page_open() {
            self.paste_into_draft(pasted);
        }
    }

    /// Is a page open in the composer's place with nothing to type into?
    fn fieldless_page_open(&self) -> bool {
        self.donate_picker.is_some()
            || self.sponsor_page.is_some()
            || self.discord_page.is_some()
            || self.export_picker.is_some()
            || self.archive_confirm.is_some()
            || self.warnings_page.is_some()
            || self.worktree_page.is_some()
            || self.effort_picker.is_some()
            || self.context_usage.is_some()
            || self.usage_page.is_some()
            || self.hooks_menu.is_some()
            || self.background_view.is_some()
    }

    /// The composer's own paste. A paste over
    /// [`crate::paste::LARGE_PASTE_CHAR_THRESHOLD`] characters is shown in the
    /// draft as a compact `[Pasted Content N chars]` placeholder, with the
    /// real text remembered in [`pasted`](App::pasted) for `take_input` to
    /// splice back in on send; a smaller paste is inserted verbatim. Either
    /// way it does what typing the text would: the footer's ↓ selection, the
    /// `?` band and an armed Esc go, and the active /command, @token or
    /// $mention is looked at again.
    fn paste_into_draft(&mut self, pasted: &str) {
        self.background_focus = false;
        self.warnings_focus = false;
        self.agent_selection = None;
        self.shortcuts_open = false;
        self.backtrack.primed = false;
        let had_query = command_query(self.input.text()).is_some();
        let had_token = self.in_at_token();
        let had_mention = self.in_skill_mention();
        self.insert_paste_at_cursor(pasted);
        self.refresh_command_menu(had_query);
        self.sync_shell_mode();
        self.refresh_file_search(had_token);
        self.refresh_skill_picker(had_mention);
    }

    /// The paste insertion itself, shared by the composer and the modals'
    /// fields (`docs/tools/ask.md`, `docs/tools/permissions.md`): normalise the
    /// line endings, then either
    /// collapse an over-threshold paste to its `[Pasted Content N chars]`
    /// placeholder (the real text recorded in [`pasted`](App::pasted)) or
    /// insert the text verbatim, control characters but a tab sanitised.
    pub(super) fn insert_paste_at_cursor(&mut self, pasted: &str) {
        // Terminals such as iTerm2 send CR (or CRLF) for newlines in a paste;
        // normalise to LF so the char count and stored text match the display.
        let pasted = pasted.replace("\r\n", "\n").replace('\r', "\n");
        let char_count = pasted.chars().count();
        if char_count > crate::paste::LARGE_PASTE_CHAR_THRESHOLD {
            let placeholder = crate::paste::next_paste_placeholder(char_count, &self.pasted);
            self.input.insert_str(&placeholder);
            self.pasted.push((placeholder, pasted));
        } else {
            // A tab stays one, as in the large paste above: a Makefile or Go
            // code reads as it was copied, and the field draws the tab
            // (`textarea`). Any other control character would be in the
            // draft and nowhere on screen, so a space says it was there.
            self.input.insert_str(
                &pasted.replace(|c: char| c.is_control() && !matches!(c, '\n' | '\t'), " "),
            );
        }
    }

    /// Take the composer draft, splicing every large-paste placeholder back to
    /// its real text and clearing [`pasted`] (the composer is now empty). The one
    /// choke point every send/queue path uses in place of a bare
    /// `self.input.take()`, so the model — and the committed record of what was
    /// sent — receives the real content, never a `[Pasted Content N chars]`
    /// placeholder. See `docs/input/paste.md`.
    ///
    /// …and never a stored secret's value: the spliced text comes back with
    /// every value replaced by its placeholder ([`redact_typed`]), so what the
    /// user types is what the conversation keeps — the bubble, ↑ recall, the
    /// rollout and every request read the placeholder — and the secrets it
    /// masked are noted for the toast that says so (`docs/slash-commands/secrets.md` *What
    /// the user types*).
    ///
    /// [`pasted`]: App::pasted
    /// [`redact_typed`]: App::redact_typed
    pub(super) fn take_input(&mut self) -> String {
        let (text, masked) = self.take_draft();
        self.note_masked(&masked);
        text
    }

    /// [`take_input`](App::take_input) without the announcement: the draft
    /// spliced and masked all the same — no take of the composer ever holds
    /// a value — with the secrets it masked handed back rather than noted.
    /// For Ctrl+C's clear, a draft that is never sent.
    pub(super) fn take_draft(&mut self) -> (String, Vec<String>) {
        let text = self.input.take();
        // Taking the draft consumes its attachments too (the idle submit and
        // queue paths stage image paths out first); whatever is still attached
        // here is a *drop* — record it so the boundary can remove the temp
        // file. Image placeholders are *not* expanded — they stay in `text`,
        // only the paths travel a separate channel. See `docs/input/image-paste.md`.
        self.discard_attachments();
        // Spliced first, so a value inside a large paste is redacted too.
        let text = crate::paste::expand_pastes_consuming(&text, &mut self.pasted);
        // A modal's own field still has its pastes
        // ([`edit_own_draft`](App::edit_own_draft)).
        if !self.modal_open() {
            self.pasted.clear();
        }
        self.mask_typed(text)
    }

    /// Give a modal the composer's place, handing back the draft it held. The
    /// bands that hang off the box go (the `/model` picker's rule) — and so
    /// do the footer's ↓ selections, which the modal paints over: a highlight
    /// left lit is one the user can neither see nor clear (the modal routes
    /// above its key handler) and that comes back armed at the close, where
    /// the next Enter opens the manager band instead of doing what they
    /// meant.
    pub(super) fn make_room_for_modal(&mut self) -> SavedDraft {
        self.shortcuts_open = false;
        self.command_menu = None;
        self.file_search = None;
        self.skill_picker = None;
        self.history_search = None;
        self.backtrack = Backtrack::default();
        self.background_focus = false;
        self.warnings_focus = false;
        self.agent_selection = None;
        self.set_draft_aside()
    }

    /// Empty the box for a modal's own field, handing back the draft it held
    /// for [`put_draft_back`](App::put_draft_back).
    pub(super) fn set_draft_aside(&mut self) -> SavedDraft {
        let draft = SavedDraft {
            text: self.input.text().to_string(),
            cursor: self.input.cursor(),
            shell_mode: self.shell_mode,
        };
        self.input.clear();
        self.shell_mode = false;
        draft
    }

    pub(super) fn put_draft_back(&mut self, draft: &SavedDraft) {
        self.input.set_text_with_cursor(&draft.text, draft.cursor);
        self.shell_mode = draft.shell_mode;
    }

    /// Run `edit` on the user's own draft. An open modal has the box and
    /// keeps the draft, so the two change places while `edit` runs.
    pub(super) fn edit_own_draft(&mut self, edit: impl FnOnce(&mut Self)) {
        let Some(draft) = self.draft_aside().cloned() else {
            edit(self);
            return;
        };
        let field = self.set_draft_aside();
        self.put_draft_back(&draft);
        edit(self);
        // The palette hangs off the box, which is the modal's.
        self.command_menu = None;
        let draft = self.set_draft_aside();
        if let Some(aside) = self.draft_aside() {
            *aside = draft;
        }
        self.put_draft_back(&field);
    }

    /// The draft an open modal keeps, if one is open.
    fn draft_aside(&mut self) -> Option<&mut SavedDraft> {
        match (&mut self.permission, &mut self.ask, &mut self.elicit) {
            (Some(prompt), ..) => Some(&mut prompt.saved),
            (None, Some(prompt), _) => Some(&mut prompt.saved),
            (None, None, Some(prompt)) => Some(&mut prompt.saved),
            (None, None, None) => None,
        }
    }

    /// If the cursor is on an atomic placeholder — a large-paste
    /// `[Pasted Content N chars]` **or** a Ctrl+V `[Image #N]` — delete the
    /// **whole** placeholder atomically (one keystroke removes it, not one
    /// character) and drop its remembered text/path, returning `true`. Text
    /// pastes are tried first, then images; both are matched by string.
    /// `backward` is Backspace (vs Delete; see [`crate::paste::placeholder_to_delete`]
    /// for the cursor rules). Returns `false` when the cursor isn't on a
    /// placeholder, leaving the keypress to the normal per-grapheme edit. See
    /// `docs/input/paste.md` and `docs/input/image-paste.md`.
    pub(super) fn delete_placeholder(&mut self, backward: bool) -> bool {
        if let Some(span) = crate::paste::placeholder_to_delete(
            self.input.text(),
            self.input.cursor(),
            &self.pasted,
            backward,
        ) {
            let ordinal = occurrence_ordinal(self.input.text(), &span);
            let placeholder = self.delete_span(span);
            remove_nth_pair(&mut self.pasted, &placeholder, ordinal);
            return true;
        }
        if let Some(span) = crate::paste::placeholder_to_delete(
            self.input.text(),
            self.input.cursor(),
            &self.images,
            backward,
        ) {
            let ordinal = occurrence_ordinal(self.input.text(), &span);
            let placeholder = self.delete_span(span);
            // Only the deleted occurrence's own pair goes (occurrences in
            // text order pair with list entries in order — the string-keyed
            // scheme's convention): a merged batch's duplicate-named pairs
            // keep backing their other occurrences. The dropped attachment's
            // temp file is orphaned now — hand its path to the boundary for
            // removal (docs/input/image-paste.md).
            if let Some(path) = remove_nth_pair(&mut self.images, &placeholder, ordinal) {
                self.discarded_images.push(path);
            }
            return true;
        }
        false
    }

    /// Splice the byte `span` out of the composer, returning the text it held —
    /// the shared half of [`delete_placeholder`] across the text/image lists.
    fn delete_span(&mut self, span: Range<usize>) -> String {
        let removed = self.input.text()[span.clone()].to_string();
        self.input.replace_range(span, "");
        removed
    }

    /// A kill key's deletion (Ctrl+W/U/K, Alt+D, Alt+Backspace — and the same
    /// keys in the amend/ask entries): splice the byte `span` out of the
    /// composer, first **widening** it over any pasted/image placeholder it
    /// intersects — a kill must stay as atomic as Backspace on a placeholder
    /// (`docs/input/paste.md`), never leaving half a `[Pasted Content N chars]`
    /// behind backed by a live pair — and dropping the swallowed occurrences'
    /// pairs like [`delete_placeholder`] does (a killed image's temp file goes
    /// to `discarded_images` for the boundary to remove). The cursor lands at
    /// the span's start.
    pub(super) fn kill_span(&mut self, span: Range<usize>) {
        let span = self.widen_over_placeholders(span);
        if span.start >= span.end {
            return;
        }
        let text = self.input.text();
        let killed_pastes = swallowed_placeholders(text, &span, &self.pasted);
        let killed_images = swallowed_placeholders(text, &span, &self.images);
        self.input.replace_range(span, "");
        for (placeholder, ordinal) in killed_pastes {
            remove_nth_pair(&mut self.pasted, &placeholder, ordinal);
        }
        for (placeholder, ordinal) in killed_images {
            if let Some(path) = remove_nth_pair(&mut self.images, &placeholder, ordinal) {
                self.discarded_images.push(path);
            }
        }
    }

    /// Grow `span` to fully cover every placeholder occurrence it intersects.
    /// Placeholder spans are disjoint, so one ordered pass suffices: covering
    /// one can never reach back over an earlier, already-checked span.
    pub(super) fn widen_over_placeholders(&self, mut span: Range<usize>) -> Range<usize> {
        let text = self.input.text();
        let mut spans = crate::paste::placeholder_spans(text, &self.pasted);
        spans.extend(crate::paste::placeholder_spans(text, &self.images));
        spans.sort_by_key(|r| r.start);
        for ph in spans {
            if ph.start < span.end && ph.end > span.start {
                span.start = span.start.min(ph.start);
                span.end = span.end.max(ph.end);
            }
        }
        span
    }

    /// Attach a Ctrl+V-pasted image: insert an `[Image #N]` placeholder at the
    /// cursor and remember its temp-PNG `path` in [`images`] (codex's
    /// `attach_image`). The placeholder stays in the message text on send; the
    /// path is delivered separately (see [`take_submission_images`]). The loop
    /// calls this at the I/O boundary after [`crate::clipboard`] reads the
    /// image. See `docs/input/image-paste.md`.
    ///
    /// [`images`]: App::images
    /// [`take_submission_images`]: App::take_submission_images
    pub fn attach_image(&mut self, path: PathBuf) {
        // Like `on_paste`, an insert next to a `/command`, `@token` or
        // `$mention` re-derives the same menu/shell/picker state every
        // composer edit runs.
        let had_query = command_query(self.input.text()).is_some();
        let had_token = self.in_at_token();
        let had_mention = self.in_skill_mention();
        let placeholder = crate::paste::next_image_placeholder(&self.images);
        self.input.insert_str(&placeholder);
        self.images.push((placeholder, path));
        self.refresh_command_menu(had_query);
        self.sync_shell_mode();
        self.refresh_file_search(had_token);
        self.refresh_skill_picker(had_mention);
    }

    /// Take the image attachments staged by the last idle submit (codex's
    /// `take_recent_submission_images`), as `(placeholder, path)` pairs: the
    /// loop threads them into `start_turn`, which records each path onto the
    /// message carrying its placeholder and hands the bare paths to
    /// [`crate::stream::ReplySource::spawn`]. See `docs/input/image-paste.md`.
    pub fn take_submission_images(&mut self) -> Vec<(String, PathBuf)> {
        std::mem::take(&mut self.submission_images)
    }

    /// Move every still-attached image into the discarded list — the shared
    /// tail of the drop paths (a `take_input` with nothing staged out first).
    pub(super) fn discard_attachments(&mut self) {
        self.discarded_images
            .extend(self.images.drain(..).map(|(_, path)| path));
    }

    /// Drain the temp-PNG paths of attachments dropped since the last drain —
    /// the boundary deletes these files after handling each key event (the
    /// pure core records the drops, the file I/O stays in `main.rs`). See
    /// `docs/input/image-paste.md`.
    pub fn take_discarded_images(&mut self) -> Vec<PathBuf> {
        std::mem::take(&mut self.discarded_images)
    }

    /// Count `count` attached images into the live token tally as uploaded input
    /// (arrow ↑), like [`count_user_input`] does for the text, so the status
    /// reflects the images during the backend's pre-stream pause. No-op when no
    /// turn is in flight. See `docs/input/image-paste.md`.
    ///
    /// [`count_user_input`]: App::count_user_input
    pub fn count_input_images(&mut self, count: usize) {
        if let Some(status) = self.status.as_mut() {
            status.tokens += count * IMAGE_INPUT_TOKENS;
            status.arrow = TokenArrow::Up;
        }
    }

    /// Absorb a leading `!` out of the textarea into [`shell_mode`] — codex's
    /// `sync_bash_mode_from_text`, run after every edit that could produce one:
    /// the bang lives in the flag (rendered as the `! ` prompt), never in the
    /// text. Only ever *enters* the mode; leaving it is an explicit gesture
    /// (Backspace/Esc on empty, or submitting). No-op when already in the mode
    /// or when the text doesn't start with `!`.
    ///
    /// [`shell_mode`]: App::shell_mode
    pub(super) fn sync_shell_mode(&mut self) {
        if self.shell_mode {
            return;
        }
        // An agent session view has no `!` shell — the draft chats with the
        // agent, so a leading bang is literal text (docs/agents/agent-tool.md).
        if self.agent_view.is_some() {
            return;
        }
        if let Some(rest) = shell_query(self.input.text()) {
            let rest = rest.to_string();
            self.shell_mode = true;
            // Only the 1-byte bang leaves the text — keep the cursor where the
            // user had it (shifted back past the removed prefix) instead of
            // letting a plain set_text teleport it to the end.
            let cursor = self.input.cursor().saturating_sub(1);
            self.input.set_text_with_cursor(&rest, cursor);
            self.command_menu = None; // the draft is a literal command now
        }
    }

    /// Drop image pairs no longer anchored to a placeholder occurrence in the
    /// composer (keeping at most one pair per occurrence, in order) — the
    /// reconcile a search-snapshot restore needs when an async Ctrl+V
    /// completion landed while the Ctrl+R search owned the composer: its
    /// placeholder went with the preview text, so the pair must not linger
    /// invisibly and ride the next submission. Orphaned temp files go to the
    /// boundary's discard list (docs/input/image-paste.md).
    pub(super) fn reconcile_images_with_input(&mut self) {
        let text = self.input.text().to_string();
        let mut kept: Vec<(String, PathBuf)> = Vec::new();
        for (placeholder, path) in std::mem::take(&mut self.images) {
            let occurrences = text.matches(placeholder.as_str()).count();
            let backed = kept.iter().filter(|(ph, _)| *ph == placeholder).count();
            if backed < occurrences {
                kept.push((placeholder, path));
            } else {
                self.discarded_images.push(path);
            }
        }
        self.images = kept;
    }
}
