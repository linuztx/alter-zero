//! [`Action`] — what a key press asks the loop to do.
//!
//! [`App::on_key`](super::App::on_key) is pure: it mutates state and returns one
//! of these for `main.rs` to carry out (spawn a turn, quit, copy, …). The
//! boundary each variant crosses is documented with the feature that owns it —
//! `docs/input/interrupt.md`, `docs/input/queue.md`, `docs/slash-commands/copy.md`, `docs/sessions/resume.md`; the
//! seam itself is `docs/architecture/design.md`.

use super::*;

/// The result of handling a key press, interpreted by the event loop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Load the repository's changes and open the full-screen review.
    OpenDiffReview,
    /// Reload the open review without changing Git's index or working tree.
    RefreshDiffReview,
    /// Return from the Git review to the conversation.
    CloseDiffReview,
    /// Nothing to do.
    None,
    /// The user submitted a (non-empty) message; start a reply for it. Any
    /// Ctrl+V-attached images travel separately — the loop drains
    /// [`App::take_submission_images`] for their paths. See `docs/input/image-paste.md`.
    Submit(String),
    /// An MCP prompt's command: start a turn for it as [`Submit`](Action::Submit)
    /// does — attached images included — and fetch the prompt's text from
    /// its server before the request. See `docs/extensions/mcp-prompts.md`.
    RunMcpPrompt(McpPromptRun),
    /// The user pressed Ctrl+V (or Ctrl+Alt+V) to paste an image. The decision is
    /// pure; the loop does the clipboard I/O ([`crate::clipboard`]) and calls
    /// [`App::attach_image`] on success (or commits a red notice on failure). See
    /// `docs/input/image-paste.md`.
    PasteImage,
    /// The user toggled the tool-output view (Ctrl+O, or Esc to leave it). The
    /// loop syncs the full-screen overlay to the now-updated [`App::view`].
    ToggleToolView,
    /// Enter confirmed an Esc-Esc backtrack: [`App::history`] is already
    /// truncated to the chosen message and the composer prefilled. The loop
    /// resets the code to that point's checkpoint (`docs/sessions/checkpoint.md`), then
    /// leaves the overlay and repaints — the same return path as
    /// [`Action::ToggleToolView`]'s exit branch. Distinguished from a plain
    /// overlay toggle so the loop knows a rewind (not just a view change)
    /// happened. See `docs/input/backtrack.md`.
    ConfirmBacktrack,
    /// The user toggled the Ctrl+D context-debug view (or closed it with
    /// q/Esc). The loop syncs the overlay to the now-updated [`App::view`],
    /// exactly like [`Action::ToggleToolView`]. See `docs/context/context.md`.
    ToggleContextDebug,
    /// A one-off system notice (e.g. the hint an empty `!` shell posts). The
    /// loop records it as a [`Role::System`] message and commits it to
    /// scrollback, like a normal message.
    Notice(String),
    /// Commit a local, display-only notice (`docs/slash-commands/goal.md`).
    LocalNotice(String),
    /// A user changed the goal. Commit the local cell, sync the rollout
    /// and notify the running agent or dispatch the pending goal turn.
    GoalChanged(String),
    /// A slash command cleared the conversation (`/clear`). [`App::history`] is
    /// already empty; the loop repaints the now-blank inline view.
    Clear,
    /// `/copy` — write the last assistant response ([`App::last_assistant_text`])
    /// to the system clipboard. The decision is pure — with no response to copy
    /// the command returns [`Action::Toast`] instead — and the loop does the
    /// clipboard I/O ([`crate::clipboard::copy_to_clipboard`]) and raises the
    /// success/failure toast — codex's `/copy`. See `docs/slash-commands/copy.md`.
    Copy(String),
    /// The user pressed Enter on a `!`-prefixed line from an idle composer: run
    /// the carried command (the text after the `!`, trimmed) locally. The loop
    /// echoes `❯ !command`, calls [`App::begin_shell`], and spawns it. See
    /// `docs/input/shell-command.md`.
    RunShell(String),
    /// Enter while a **model turn is running**: hand this text to that turn
    /// (`docs/input/queue.md`). `App::steer_draft` has already consumed the
    /// composer and parked the text in [`App::steered`]; the boundary pushes
    /// it onto the shared [`SteerQueue`](crate::steer::SteerQueue) the
    /// backend drains at its next round boundary, so the model reads it
    /// **within** the turn instead of after it.
    Steer(String),
    /// Alt+Up with no follow-up turn left to edit, over a message handed to
    /// the turn already running: ask the boundary for it back. Only the shared
    /// queue knows whether the turn has read it yet — if it has not, the
    /// boundary hands the text to [`App::recall_steered`]; if it has, there is
    /// nothing to edit and the press does nothing. See `docs/input/queue.md`.
    ReclaimSteered,
    /// [`ReclaimSteered`](Action::ReclaimSteered) inside an **agent session
    /// view**, with no follow-up turn of that agent's left to edit: ask the
    /// boundary for the message its loop has not read yet. Only the agent
    /// registry knows whether the round boundary has taken it — if it has
    /// not, the boundary hands the text to [`App::recall_agent_chat`]; if it
    /// has, there is nothing to edit and the press does nothing. See
    /// `docs/input/queue.md`.
    ReclaimAgentChat {
        /// The agent whose session is on screen.
        id: String,
    },
    /// The user pressed Esc while a turn was in flight: stop the generation
    /// (cancel + reap the backend, then [`App::interrupt_turn`]) — codex-style.
    Interrupt,
    /// `/compact` from an idle composer with a non-empty context: run the
    /// summarization turn. The loop calls [`App::begin_compact`], derives the
    /// context, pushes codex's summarization prompt as its final user entry,
    /// and spawns the request on a one-off **tools-free** backend — the
    /// summary streams into the compact buffer (never rendered) and
    /// [`App::finish_compact`] appends the marker at `StreamDone`. See
    /// `docs/context/compact.md`.
    Compact,
    /// `/recap` from an idle composer: ask the model where the work stands
    /// (`docs/slash-commands/recap.md`). The request is already the one
    /// [`App::recapping`] waits on; the loop sends it on a thread of its own,
    /// hands the answer to [`App::apply_recap`] and commits what lands.
    Recap(crate::recap::RecapRequest),
    /// `/resume` from an idle composer: open the session picker. The *loop*
    /// scans the sessions dir (the fs I/O stays at the boundary) and hands the
    /// result to [`App::open_resume_picker`]. See `docs/sessions/resume.md`.
    OpenResumePicker,
    /// The `/resume` picker was dismissed (Esc on an empty query, or Ctrl+C —
    /// codex's from-a-session picker closes rather than quits): [`App::view`]
    /// is already back on the conversation; the loop leaves the alternate
    /// screen and repaints, the Ctrl+O return.
    CloseResumePicker,
    /// Enter in the `/resume` picker: swap the conversation to the rollout
    /// file at this path. The loop reads + parses it (the I/O), calls
    /// [`App::load_session`], and adopts the file for further recording —
    /// or commits a red notice if the read fails, the current conversation
    /// unharmed (codex). See `docs/sessions/resume.md`.
    ResumeSession(PathBuf),
    /// Ctrl+O in the `/resume` picker switched its rows to this density: the
    /// loop remembers it for this directory (`resume.json`,
    /// `docs/config/per-directory-state.md`) so the next picker opens the same
    /// way. See `docs/sessions/resume.md`.
    SaveResumeDensity(ResumeDensity),
    /// The `/resume` picker's expanded row needs the latest messages of the
    /// session at this path (Ctrl+E, or the highlight moving while expanded):
    /// the loop reads the rollout's tail on a worker and answers with
    /// [`App::set_resume_excerpt`]. One read is out at a time. See
    /// `docs/sessions/resume.md`.
    LoadResumeExcerpt(PathBuf),
    /// Ctrl+T in the `/resume` picker: show the whole conversation of the
    /// session at this path before resuming it. The loop reads the rollout
    /// and renders its transcript on a worker, answering with
    /// [`App::set_resume_preview`]. See `docs/sessions/resume.md`.
    LoadResumeTranscript(PathBuf),
    /// The `/resume` picker's Status control turned to `Archived` for the
    /// first time: the loop lists the sessions root's `archived/` folder, as
    /// an open lists the dated ones, and hands them to
    /// [`App::set_archived_sessions`]. Asked once a picker, so an open that
    /// never looks at the archive never reads it. See
    /// `docs/sessions/resume.md`.
    ListArchivedSessions,
    /// Ctrl+A in the `/resume` picker: put the session at this path away in
    /// the sessions root's `archived/` folder. The loop moves the file,
    /// unless another alter-zero has it open, and answers with
    /// [`App::session_moved`] or [`App::set_resume_picker_error`]. See
    /// `docs/sessions/resume.md`.
    ArchiveSession(PathBuf),
    /// Ctrl+A or Enter on an archived session in the `/resume` picker: move
    /// it back to the dated folder it was recorded in, then, for Enter
    /// (`resume`), resume it as [`Action::ResumeSession`] does. Answered like
    /// [`Action::ArchiveSession`]. See `docs/sessions/resume.md`.
    UnarchiveSession {
        /// The archived session's file.
        path: PathBuf,
        /// Whether to resume it once it is back.
        resume: bool,
    },
    /// `r` on the open-elsewhere notice ([`App::open_elsewhere`]): try again
    /// to take the conversation shown read-only. The loop owns the lock — it
    /// resumes the conversation, re-read, when the lock is free, and re-reads
    /// it read-only under a toast when it is still held. See
    /// `docs/sessions/session-lock.md`.
    RetrySession,
    /// `f` on the open-elsewhere notice: continue in a copy of the
    /// conversation shown read-only — the loop re-reads it and records it to
    /// a new file under a new id, the original left to its owner. See
    /// `docs/sessions/session-lock.md`.
    ForkSession,
    /// `/fork` from an idle composer: continue in a copy of the conversation
    /// on screen. Nothing shown changes — the copy *is* the conversation
    /// carried on; the loop records it on to a new file under a new id,
    /// leaving the original as it was at the fork, to `/resume`. See
    /// `docs/sessions/fork.md`.
    ForkConversation,
    /// Raise a transient info [`Toast`](crate::app::Toast) above the box — a
    /// confirmation or soft rejection that self-clears (e.g. `/resume` or
    /// `/compact` run while a turn is active). The loop calls
    /// [`App::show_toast`] and arms the boundary's expiry timer; nothing is
    /// committed to scrollback. Error toasts (a `/copy` failure, a bad model
    /// switch) are raised by the boundary directly, so this carries only the
    /// info text. See `docs/screen/toast.md`.
    Toast(String),
    /// `/model` from an idle composer: open the inline model picker. The *loop*
    /// spawns a worker to fetch the provider's model list (the HTTP stays at the
    /// boundary) and feeds it back via [`App::set_models`]. Unlike `/resume`,
    /// the picker is **inline** (it grows the bottom region in place), not an
    /// alternate-screen overlay. See `docs/llm/llm.md`.
    OpenModelPicker,
    /// Ctrl+R in the model picker: fetch every configured provider's list
    /// again, whatever the cache says, keeping the rows on screen while the
    /// round runs. See `docs/llm/model-cache.md`.
    RefreshModels,
    /// The inline model picker was dismissed (Esc on an empty query, or Ctrl+C):
    /// [`App::model_picker`] is already cleared; the loop just repaints the
    /// collapsed region.
    CloseModelPicker,
    /// Enter in the model picker: switch the active backend to this
    /// provider/model. The loop rebuilds the backend, updates the footer
    /// ([`App::set_session_info`]), and collapses the picker. See `docs/llm/llm.md`.
    /// `reasoning` is the picked entry's parsed thinking capability (from the
    /// same `/v1/models` fetch that listed it), so a successful switch seeds
    /// the Ctrl+T cycle without refetching — `None` for a model with no
    /// reasoning. See `docs/llm/reasoning.md`. `vision` is the entry's parsed
    /// image-input support, gating attachments on the rebuilt backend —
    /// `None` when the record didn't say. See `docs/tools/tools.md`.
    SelectModel {
        provider: String,
        id: String,
        reasoning: Option<ReasoningSupport>,
        vision: Option<bool>,
        /// The picked entry's context window (`/v1/models` `context_length`),
        /// seeding the footer gauge + auto-compact without a refetch — `None`
        /// when the record didn't report one. See `docs/context/compact.md`.
        context: Option<u64>,
        /// The picked entry's **speed tiers**, seeding `/fast` without a
        /// refetch — empty for a model that has none. See
        /// `docs/llm/fast-mode.md`.
        service_tiers: Vec<ServiceTier>,
    },
    /// Ctrl+T cycled the thinking mode ([`App::thinking`] already advanced
    /// to the carried mode). The loop rebinds the *next* turn's backend to it,
    /// persists the choice, and presents the `Thinking: {mode}` toast (arming
    /// its expiry — why this isn't a direct `show_toast`). See
    /// `docs/llm/reasoning.md`.
    SetThinking(ThinkingMode),
    /// `/effort`: open the thinking effort slider. Like `/model` it works
    /// mid-turn — it only replaces the composer, and a confirmed level
    /// rides the *next* request. The pure open already happened (the stops
    /// are derived from [`App::thinking`], nothing to fetch); the loop just
    /// repaints. See `docs/slash-commands/effort.md`.
    OpenEffortPicker,
    /// The `/effort` page was dismissed with nothing changed (Esc, Ctrl+C,
    /// or Enter on the level the session already runs):
    /// [`App::effort_picker`] is already cleared; the loop repaints the
    /// collapsed region. A confirmed change answers [`Action::SetThinking`]
    /// instead.
    CloseEffortPicker,
    /// A tier's palette command (`/fast`, `/ultrafast`, …) toggled the speed
    /// tier ([`App::speed`] already moved to the carried selection — `None`
    /// is standard). The loop rebinds the *next* turn's backend to it,
    /// persists the choice beside the model selection, and presents the
    /// `Speed: {tier}` toast (arming its expiry — why this isn't a direct
    /// `show_toast`). See `docs/llm/fast-mode.md`.
    SetSpeed(Option<ServiceTier>),
    /// `/settings`: open the inline settings menu. Like `/model` it works
    /// mid-turn — it only replaces the composer. The loop has nothing to fetch;
    /// it just repaints (the rows derive from state it already has). See
    /// `docs/config/settings.md`.
    OpenSettings,
    /// The settings menu was dismissed (Esc on an empty query, or Ctrl+C):
    /// [`App::settings_picker`] is already cleared; the loop repaints the
    /// collapsed region.
    CloseSettings,
    /// Enter/Space cycled a setting — [`App::settings`] already holds the new
    /// value. The loop **applies** it (`tui::settings`): rebuild the backend
    /// for `Tools`/`ErrorRetry`/`Temperature`, flip the checkpoint store,
    /// reload the project doc, then persist `settings.json` and toast the new
    /// value. The two knobs that need nothing — `HideThinking` and
    /// `AutoCompact` — are read straight off `App` where they are used. See
    /// `docs/config/settings.md`.
    SettingChanged(crate::settings::SettingKey),
    /// `/hooks`: open the read-only hooks browser. Like `/model` it works
    /// mid-turn — it only replaces the composer. The *loop* digests the
    /// runner's own parsed `hooks.json` into the overview and hands it to
    /// [`App::open_hooks_menu`] (the `/resume` picker's injection seam), so
    /// the browser and the dispatcher can never disagree. See
    /// `docs/extensions/hooks-menu.md`.
    OpenHooksMenu,
    /// The `/hooks` menu was dismissed (Esc from the events level, or
    /// Ctrl+C): [`App::hooks_menu`] is already cleared; the loop just
    /// repaints the collapsed region.
    CloseHooksMenu,
    /// Enter on a `/hooks` detail page: trust the hook (`trusted`), or stop
    /// trusting it (`docs/config/config-review.md`). The menu already shows the new
    /// state; the loop records it in `trust.json` and rebinds the hooks the
    /// session runs.
    SetHookTrust {
        /// The `hooks.json` the hook is configured in (absolute path).
        source: String,
        identity: crate::trust::HookIdentity,
        trusted: bool,
    },
    /// A page of the startup review was answered (`docs/config/config-review.md`):
    /// the page is already off screen (and the review closed after its last
    /// page); the loop records what the answer means in `trust.json` and
    /// applies it live — trusted hooks rebound into the backend, servers
    /// connected or held — then, once the review is closed, fires the held
    /// `SessionStart` and submits a held `[PROMPT]`.
    ReviewAnswered(super::ReviewAnswer),
    /// `/skills`: open the inline skills browser. Like `/hooks` it works
    /// mid-turn — it only replaces the composer. The *loop* takes the
    /// registry's snapshot and hands it to [`App::open_skills_menu`] (the
    /// same injection seam), so the menu and the set the model is offered can
    /// never disagree. See `docs/extensions/skills.md`.
    OpenSkillsMenu,
    /// The `/skills` menu was dismissed (Esc on an empty query, or Ctrl+C):
    /// [`App::skills_menu`] is already cleared; the loop just repaints the
    /// collapsed region.
    CloseSkillsMenu,
    /// One skill was turned on or off in the `/skills` menu. The menu's own
    /// copy already moved (so the row updates in the same frame); the loop
    /// makes it true of the session — the shared registry, the re-rendered
    /// listing, the backend rebuild, this project's `skills.json` entry — and
    /// confirms with a toast. See `docs/extensions/skills.md`.
    SkillToggled { name: String, enabled: bool },
    /// `/mascot`: open the inline mascot picker. Like `/settings` it works
    /// mid-turn — it only replaces the composer; a switch repaints the banner
    /// at the next purge rebuild. The loop has nothing to fetch (the catalog
    /// is a const); it just repaints. See `docs/screen/mascot.md`.
    OpenMascotPicker,
    /// The mascot picker was dismissed (Esc on an empty query, or Ctrl+C):
    /// [`App::mascot_picker`] is already cleared; the loop repaints the
    /// collapsed region.
    CloseMascotPicker,
    /// Enter/Space in the mascot picker: [`App::mascot`] already moved. The
    /// loop persists `mascot.json`, purge-rebuilds so the banner at the top
    /// of scrollback redraws with the new mascot at once, and confirms with
    /// a toast. See `docs/screen/mascot.md`.
    SelectMascot(Mascot),
    /// `/spinner`: open the inline spinner-style picker. Like `/mascot` it
    /// works mid-turn — it only replaces the composer, and the running turn's
    /// status line is exactly what a switch changes, on the next frame. The
    /// loop has nothing to fetch (the catalog is a const); it just repaints.
    /// See `docs/screen/spinner.md`.
    OpenSpinnerPicker,
    /// The spinner picker was dismissed (Esc on an empty query, or Ctrl+C):
    /// [`App::spinner_picker`] is already cleared; the loop repaints the
    /// collapsed region.
    CloseSpinnerPicker,
    /// Enter/Space in the spinner picker: [`App::spinner`] already moved. The
    /// loop persists `spinner.json` and confirms with a toast — no rebuild,
    /// the status line being live-region-only. See `docs/screen/spinner.md`.
    SelectSpinner(Spinner),
    /// `/theme`: open the inline colour-theme picker. Like `/spinner` it
    /// works mid-turn — it only replaces the composer. The loop has nothing
    /// to fetch (the catalog is a const); it just repaints. See
    /// `docs/rendering/theme.md`.
    OpenThemePicker,
    /// The theme picker was dismissed (Esc on an empty query, or Ctrl+C):
    /// [`App::theme_picker`] is already cleared; the loop repaints the
    /// collapsed region.
    CloseThemePicker,
    /// Enter/Space in the theme picker: [`App::theme`] already moved. The
    /// loop activates the palette, persists `theme.json`, purge-rebuilds so
    /// every committed row wears the new colours at once, and confirms with
    /// a toast. See `docs/rendering/theme.md`.
    SelectTheme(Theme),
    /// `/donate`: open the read-only donation-address page. Like `/hooks` it
    /// works mid-turn — it only replaces the composer. The loop has nothing
    /// to fetch (the catalog is a const); it just repaints. See
    /// `docs/slash-commands/donate.md`.
    OpenDonatePicker,
    /// The donation page was dismissed (Esc, or Ctrl+C):
    /// [`App::donate_picker`] is already cleared; the loop repaints the
    /// collapsed region.
    CloseDonatePicker,
    /// Enter, `c`, or a digit on the donation page: copy this address to the
    /// system clipboard. The loop does the I/O and raises the toast, like
    /// [`Action::CopyDeviceCode`]; the page stays open. See `docs/slash-commands/donate.md`.
    CopyDonationAddress(DonationAddress),
    /// `/sponsor`: open the read-only sponsor page. Like `/donate` it works
    /// mid-turn and the loop has nothing to fetch. See `docs/slash-commands/sponsor.md`.
    OpenSponsorPage,
    /// The sponsor page was dismissed (Esc, or Ctrl+C):
    /// [`App::sponsor_page`] is already cleared; the loop repaints the
    /// collapsed region.
    CloseSponsorPage,
    /// Enter, `c`, or a digit on the sponsor page: copy this row's value to
    /// the system clipboard. The loop does the I/O and raises the toast;
    /// the page stays open. See `docs/slash-commands/sponsor.md`.
    CopySponsorLink(SponsorLink),
    /// `/discord`: open the read-only Discord page. Like `/sponsor` it
    /// works mid-turn and the loop has nothing to fetch. See
    /// `docs/slash-commands/discord.md`.
    OpenDiscordPage,
    /// The Discord page was dismissed (Esc, or Ctrl+C):
    /// [`App::discord_page`] is already cleared; the loop repaints the
    /// collapsed region.
    CloseDiscordPage,
    /// Enter, `c`, or `1` on the Discord page: copy [`DISCORD_INVITE`] to
    /// the system clipboard. The loop does the I/O and raises the toast;
    /// the page stays open. See `docs/slash-commands/discord.md`.
    CopyDiscordInvite,
    /// `/announcements`: the page is already open
    /// ([`App::announcements_page`]). The loop reads the file again, so what
    /// another session answered is known, and asks the collector for news.
    /// See `docs/distribution/announcements.md`.
    OpenAnnouncements,
    /// The page was dismissed with nothing decided: the loop repaints the
    /// collapsed region.
    CloseAnnouncements,
    /// The user skipped a question or read a note: the loop writes it to
    /// `announcements.json`. [`App`]'s own copy has it already.
    RecordAnnouncement(crate::announcements::Change),
    /// The user answered: the loop sends it on a worker and brings the
    /// collector's word back to [`App::announcement_answered`].
    AnswerAnnouncement {
        /// Names this try among the session's.
        round: u64,
        /// The announcement.
        id: String,
        /// The rows picked, from 0.
        choices: Vec<usize>,
        /// The words, with no stored secret left in them.
        text: String,
    },
    /// `/secrets`: the page is already open ([`App::secrets_page`]). Like
    /// `/skills` it works mid-turn — it only replaces the composer. The loop
    /// reloads `secrets.json`, so a secret another session added is listed,
    /// and injects what the page may know. See `docs/slash-commands/secrets.md`.
    OpenSecretsPage,
    /// The page was dismissed (Esc from the list, or Ctrl+C):
    /// [`App::secrets_page`] is already cleared; the loop repaints the
    /// collapsed region.
    CloseSecretsPage,
    /// Enter on the form's last field with a valid draft: the loop applies
    /// it to `secrets.json` as one read-modify-write, then answers with
    /// [`App::secret_saved`] (the list, the reminder and the toast follow)
    /// or [`App::secret_save_failed`]. The draft's value `Debug`-prints as
    /// `<redacted>`. See `docs/slash-commands/secrets.md`.
    SaveSecret(crate::secrets::SecretDraft),
    /// A confirmed `d` on the list: remove this secret from `secrets.json`.
    DeleteSecret(String),
    /// `c` on the list: copy this secret's placeholder — never its value —
    /// to the clipboard, through `/copy`'s path.
    CopySecretPlaceholder(String),
    /// `/context`: open the read-only context page — the window broken into
    /// what fills it, and what the provider said about the cache. Like
    /// `/donate` it works mid-turn — it only replaces the composer. The pure
    /// open already counted the window; the loop pulls the backend's tool
    /// set at the loop bottom (`docs/context/context-usage.md`).
    OpenContextUsage,
    /// The context page was dismissed (Esc, or Ctrl+C):
    /// [`App::context_usage`] is already cleared; the loop repaints the
    /// collapsed region.
    CloseContextUsage,
    /// `/usage`: open the read-only usage page. Only the loop knows which
    /// subscriptions are signed in, so it opens the page over them
    /// ([`App::open_usage_page`]) and reads each one off its provider — or,
    /// with none signed in, toasts
    /// [`USAGE_EMPTY_NOTICE`](crate::app::USAGE_EMPTY_NOTICE) and opens nothing
    /// (`docs/slash-commands/usage.md`).
    OpenUsagePage,
    /// `r` on the usage page: read every subscription again.
    RefreshUsagePage,
    /// The usage page was dismissed (Esc, or Ctrl+C): [`App::usage_page`]
    /// is already cleared; the loop cancels the reads still in flight.
    CloseUsagePage,
    /// `c` on the usage page: copy the highlighted subscription's usage page
    /// (this URL) to the clipboard, the page staying open.
    CopyUsageLink(String),
    /// `/export`: open the read-only export page — the conversation as
    /// plain text, to the clipboard or a file. Like `/donate` it works
    /// mid-turn — it only replaces the composer. The loop has nothing to
    /// fetch (the rows are a const); it just repaints. See `docs/slash-commands/export.md`.
    OpenExportPicker,
    /// The export page was dismissed (Esc, or Ctrl+C):
    /// [`App::export_picker`] is already cleared; the loop repaints the
    /// collapsed region.
    CloseExportPicker,
    /// Enter or a digit on the export page picked a target: the page is
    /// already closed, and the loop renders the transcript on screen as
    /// plain text at the terminal's width and writes it where the target
    /// says — the clipboard through `/copy`'s path, or a
    /// `conversation-YYYY-MM-DD-HHMMSS.txt` in the cwd — then raises the
    /// toast. See `docs/slash-commands/export.md`.
    Export(ExportTarget),
    /// `/archive`: the confirmation page is open (the pure open already
    /// happened — the rows are a const, nothing to fetch); the loop just
    /// repaints. Like `/clear` it works mid-turn. See
    /// `docs/sessions/archive.md`.
    OpenArchiveConfirm,
    /// The confirmation was answered No, or dismissed (Esc, Ctrl+C):
    /// [`App::archive_confirm`] is already cleared and the conversation goes
    /// on; the loop repaints the collapsed region.
    CloseArchiveConfirm,
    /// The confirmation was answered Yes: the page is already closed, and
    /// nothing else in the App has changed. The loop moves the
    /// conversation's file into the archive and, once it has, wipes the
    /// conversation ([`App::conversation_archived`]) and starts a new one as
    /// `/clear` does — or, if the file stays, keeps the conversation under
    /// an error toast. See `docs/sessions/archive.md`.
    ArchiveConversation,
    /// `/worktree` opened its page on `Reading the repository…`: the loop
    /// reads the repository's checkouts on a worker and answers through
    /// [`App::worktree_read`] under `round`. See `docs/sessions/worktree.md`.
    ReadWorktrees { round: u64 },
    /// A menu choice wants a new worktree: the loop runs `git worktree add`
    /// on a worker and answers through [`App::worktree_created`] under
    /// `round`.
    CreateWorktree { round: u64, source: WorktreeSource },
    /// Esc while a worktree is being made: the page is back on its menu, and
    /// the loop stops git and removes what it made.
    CancelWorktreeJob,
    /// The removal of a checkout was confirmed: the loop runs
    /// `git worktree remove` (never with `--force`) on a worker and answers
    /// through [`App::worktree_removed`] under `round`.
    RemoveWorktree { round: u64, path: PathBuf },
    /// A worktree made for a page that had moved on by the time it was
    /// ready: the loop removes it.
    DiscardWorktree(PathBuf),
    /// Copy a checkout's path to the clipboard; the page stays open.
    CopyWorktreePath(PathBuf),
    /// Move the session into another checkout: the page is closed, and the
    /// loop ends this session and starts the next one in the switch's
    /// directory.
    SwitchWorktree(WorktreeSwitch),
    /// `/cd`: move the session to the directory this path names, or home when
    /// it is empty. The loop resolves it: a path that leads nowhere is a toast
    /// over the draft, which still holds the command; one that does takes the
    /// command ([`App::settle_cd`]), ends this session and starts the next one
    /// there. See `docs/sessions/cd.md`.
    ChangeDirectory(String),
    /// The `/worktree` page closed (Esc on its menu, or Ctrl+C):
    /// [`App::worktree_page`] is already cleared; the loop stops a creation
    /// still running.
    CloseWorktreePage,
    /// `/mcp`: open the inline MCP manager. Like `/hooks` it works mid-turn —
    /// it only replaces the composer. The *loop* snapshots the live
    /// [`crate::llm::mcp::McpManager`] and hands it to
    /// [`App::open_mcp_menu`] (the same injection seam), so the rows can
    /// never disagree with the connections. See `docs/extensions/mcp.md`.
    OpenMcpMenu,
    /// The `/mcp` manager was dismissed (Esc from the list, or Ctrl+C):
    /// [`App::mcp_menu`] is already cleared; the loop just repaints the
    /// collapsed region.
    CloseMcpMenu,
    /// `/plugins`: open the plugins page. The *loop* opens it
    /// ([`App::open_plugins_menu`] — it knows whether the session loads
    /// plugins) and reads the catalog on a worker. See `docs/extensions/plugins.md`.
    OpenPluginsMenu,
    /// The `/plugins` page was closed (Esc from the list, or Ctrl+C):
    /// [`App::plugins_menu`] is already cleared; the loop stops a job still
    /// running.
    ClosePluginsMenu,
    /// Esc while a `/plugins` job runs: stop it. Its answer comes back as a
    /// failure, `cancelled`.
    CancelPluginJob,
    /// One `/plugins` operation, already marked running on the page under
    /// `round`: the loop runs it on a worker and answers with
    /// [`App::finish_plugin_job`]. See `docs/extensions/plugins.md`.
    PluginOp {
        op: crate::app::PluginOp,
        round: u64,
    },
    /// One `/mcp` operation to apply against the live manager
    /// (`tui::mcp::Session::apply_mcp_op`) — connection work runs on worker
    /// threads, completions re-inject the snapshot via the MCP event
    /// channel. See `docs/extensions/mcp.md`.
    McpOp(McpOp),
    /// `/login` from an idle composer: open the inline API-key onboarding flow.
    /// The *loop* builds the provider choices (which need boundary key
    /// resolution to mark the already-configured ones) and hands them to
    /// [`App::open_key_onboarding`]. See `docs/llm/llm.md`.
    OpenKeyOnboarding,
    /// Read the saved sign-ins for the `/logout` picker (docs/providers/logout.md).
    OpenLogout,
    /// Remove this confirmed credential from the local store.
    Logout(LogoutChoice),
    /// The onboarding flow was dismissed (Esc/Ctrl+C): [`App::key_onboarding`]
    /// is already cleared; the loop just repaints the collapsed region.
    CloseKeyOnboarding,
    /// Enter on a subscription row (or on its sign-in method choice): start
    /// that provider's sign-in — `provider` the id (e.g. `github_copilot`),
    /// `kind` which of its flows to run, since ChatGPT Codex's device code
    /// and its browser flow open the same page and only the row says which
    /// (`docs/providers/chatgpt.md`). The pure core already opened the page; the loop
    /// runs the flow on a worker thread and feeds what to show back through
    /// [`App::set_device_code`]. See `docs/providers/copilot.md`.
    StartDeviceLogin {
        /// The provider id whose sign-in runs.
        provider: String,
        /// Which of its flows: the device code or the browser link.
        kind: SigninKind,
    },
    /// Esc (or Ctrl+C) on the device page: abandon the sign-in. The pure core
    /// already tore the page down; the loop cancels the worker.
    CancelDeviceLogin,
    /// `c` on the device page: copy the one-time code to the system clipboard.
    /// The loop does the I/O and raises the toast, like [`Action::Copy`].
    CopyDeviceCode(String),
    /// Enter on the key-entry step: persist `key` to `env_var` in the `.env`
    /// file. The loop writes the file, updates its in-memory secrets, and
    /// commits a system notice. See `docs/llm/llm.md`.
    SaveApiKey {
        /// The provider id the key belongs to (for the confirmation notice).
        provider: String,
        /// The environment variable to store it under (e.g. `OPENROUTER_API_KEY`).
        env_var: String,
        /// The API key the user entered.
        key: String,
    },
    /// Enter on a local server's page: test the connection — list the
    /// server's models at `test`'s address, with its token — before anything
    /// is saved. The pure core already shows the page waiting; the loop runs
    /// the test on a worker thread and hands the verdict back through
    /// [`App::finish_server_test`]. See `docs/providers/local-models.md`.
    TestLocalServer {
        /// The provider id whose server is tested (e.g. `lmstudio`).
        provider: String,
        /// The address and token tried.
        test: ServerTest,
    },
    /// Esc (or Ctrl+C) while a connection test runs: stop it. The pure core
    /// already stopped waiting; the loop cancels the worker.
    CancelServerTest,
    /// `x` on a shell in the ↓ background manager: stop the background task
    /// with this registry id. The decision is pure; the loop kills the
    /// process group via the `background::BackgroundRegistry`, and the
    /// resulting `Exited` event removes the row / commits the stopped notice.
    /// See `docs/tools/background.md`.
    KillBackground(String),
    /// `x` on an agent in the footer roster: stop the subagent with this id —
    /// or, on a row that has already settled, clear it.
    /// [`App::stop_agent`] has decided which (a stop leaves the red row on
    /// the roster for its longer linger; the clear takes it off); the loop
    /// cancels the subagent thread via the `agents::AgentRegistry`, arms the
    /// sweep, and commits/settles whatever the resolution produced. See
    /// `docs/agents/agent-tool.md`.
    StopAgent(String),
    /// Enter on an agent in the footer roster: open that agent's own inline
    /// session view ([`App::agent_view`] is already set). The loop
    /// purge-rebuilds the screen with the agent's transcript (banner + its
    /// history + live tail). See `docs/agents/agent-tool.md`.
    ViewAgent(String),
    /// Leave the agent session view back to the main conversation
    /// ([`App::agent_view`] is already cleared): the loop purge-rebuilds the
    /// main transcript, mid-stream partial included. See `docs/agents/agent-tool.md`.
    LeaveAgentView,
    /// Enter inside an agent session view: send `text` to that agent —
    /// queued into its running loop at the next round boundary, or spawning
    /// a chat continuation over its stored conversation when idle (the
    /// registry decides). The transcript already shows the message
    /// ([`App::agent_chat`] recorded it). See `docs/agents/agent-tool.md`.
    AgentChat { id: String, text: String },
    /// Ctrl+B while a command is running (a model `bash` call or a `!` shell
    /// turn): move it to the background. The loop raises the registry's
    /// background request; the runner's poll loop consumes it, hands the
    /// child off, and resolves the cell as
    /// [`ToolStatus::Backgrounded`]. See `docs/tools/background.md`.
    MoveToBackground,
    /// Shift+Tab toggled the permission mode (manual → edit → auto → master) — from the
    /// composer, or from an open `bash` prompt (whose own question the
    /// toggle doesn't answer). [`App::permission_mode`] already advanced; the
    /// loop mirrors the mode onto the gate's rules, persists this project's
    /// entry in `permissions.json`, sweeps any queued requests the new mode
    /// now covers, and presents the confirming toast. (Option 2 on a
    /// `write`/`edit` prompt switches the mode through
    /// [`ResolvePermission`](Self::ResolvePermission) instead.) See
    /// `docs/tools/permissions.md`.
    SetPermissionMode(PermissionMode),
    /// The user answered the inline tool-permission prompt. The prompt is
    /// already closed (and the composer draft restored); the loop applies
    /// `decision` on the [`crate::permission::PermissionGate`] — remembering
    /// the scope first for an
    /// [`ApproveAlways`](PermissionDecision::ApproveAlways), so the standing
    /// rule can then sweep the requests already queued behind this one — and
    /// posts it under the request's id, waking the tool thread blocked on it.
    /// The whole `request` rides along because the rules live at the boundary
    /// and need it, not just the id. Esc is *not* one of these — it abandons
    /// the request and returns [`Action::Interrupt`] instead. See
    /// `docs/tools/permissions.md`.
    ResolvePermission {
        request: PermissionRequest,
        decision: PermissionDecision,
    },
    /// The user resolved the `AskUserQuestion` modal — submitted answers,
    /// declined, or asked to chat. The modal is already closed (and the
    /// composer draft restored); the loop posts `decision` on the
    /// [`crate::ask::AskGate`] under `id`, waking the tool thread blocked on
    /// it. Unlike a permission Esc this never interrupts the turn: a decline
    /// resolves the call and the model reads the stop-and-wait result. See
    /// `docs/tools/ask.md`.
    ResolveAsk {
        id: String,
        decision: crate::ask::AskDecision,
    },
    /// The user answered what an MCP server asked, or put it away. The modal
    /// is closed already; the loop sends `answer` the way the question came.
    /// The turn goes on, whatever was said. See
    /// `docs/extensions/mcp-elicitation.md`.
    AnswerMcpQuestion {
        question: McpQuestion,
        answer: crate::mcp::ElicitAnswer,
    },
    /// `c` on the page an MCP server sends the user to: copy its address.
    CopyLink(String),
    /// The user asked to quit.
    Quit,
}

/// One `/mcp` operation ([`Action::McpOp`]) — the typed vocabulary the menu
/// dispatches and `tui::mcp::Session::apply_mcp_op` carries out against the
/// live manager. See `docs/extensions/mcp.md`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum McpOp {
    /// Re-connect one server (the detail page's `Reconnect`, and `Enable`'s
    /// follow-up).
    Reconnect { server: String },
    /// Enable/disable one server for this project — persisted in the user
    /// file's per-project set.
    SetDisabled { server: String, disabled: bool },
    /// Start the OAuth flow (the auth page is already up; the authorize URL
    /// and the outcome arrive on the MCP event channel).
    Authenticate { server: String },
    /// Delete the server's stored OAuth tokens.
    ClearAuth { server: String },
    /// Abandon the running OAuth flow (Esc on the auth page).
    CancelAuth,
    /// `c` on the auth page: copy the authorize URL to the clipboard.
    CopyAuthUrl { url: String },
    /// Enter on the auth page's `URL >` field: hand the pasted redirect URL
    /// to the waiting flow.
    SubmitAuthUrl { text: String },
    /// The auth page's client form, submitted: keep the OAuth client the user
    /// entered for this server — created with `issuer` — and start the
    /// sign-in again (`docs/extensions/mcp.md` *Pre-registered clients*). With no
    /// secret typed, `keep_secret` says the field was left on a kept one.
    SaveAuthClient {
        server: String,
        issuer: String,
        client_id: String,
        client_secret: Option<crate::secrets::SecretValue>,
        keep_secret: bool,
        callback_port: Option<u16>,
    },
    /// `Change OAuth client` on a server's page: look
    /// up the server's authorization server on a worker, then open the
    /// client form over the client in effect, under the issuer and the
    /// documentation link the lookup found (`docs/extensions/mcp.md` *The client
    /// form*). The auth page waits on it meanwhile.
    LookUpAuthClient { server: String },
    /// `Forget OAuth client` on a server's page: drop the client entered for
    /// it, and the login that client was granted.
    ForgetAuthClient { server: String },
}
