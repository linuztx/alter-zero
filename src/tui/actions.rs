//! What a terminal event asks the loop to do
//! (`docs/architecture/module-layout.md`).
//!
//! `App::on_key` is pure: it updates the composer, moves a selection, decides —
//! and returns an [`Action`] describing the I/O it cannot do itself. This module
//! is the other half: [`Session::on_terminal_event`] routes each key press,
//! resize and bracketed paste, and [`Session::on_action`] is the routing table
//! from an `Action` to the method that performs it.
//!
//! Most arms are one line, because the work lives in the area that owns it —
//! `turn`, `agent`, `background`, `permission`, `models`, `resume`, `view`. That
//! is the point: **adding a feature means adding a method there and one line
//! here**, not editing a 900-line match.
//!
//! The arms that do stay here are the ones with no other home: quitting, the
//! `/clear` reset (which reaches into every subsystem at once, deliberately),
//! `/copy`'s clipboard write, a system notice, and a toast.
//!
//! Every key press ends with [`Session::after_key`] — schedule the frame, re-derive
//! the `@` picker's query, delete any temp image the key discarded.

use ratatui::crossterm::event::{Event, KeyEventKind};

use alter_zero::app::{
    ARCHIVED_NOTICE, Action, CHECKPOINT_REWOUND_NOTICE, COPY_OK_NOTICE, GOAL_PAUSED_NOTICE,
    ToastKind, View,
};
use alter_zero::checkpoint;
use alter_zero::clipboard;

use super::turn::TurnInput;
use super::{Session, workers};

/// Whether the event loop keeps running after an action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Flow {
    Continue,
    Quit,
}

impl Session<'_> {
    /// Handle one terminal event: a key press (through `App::on_key` and the
    /// action it returns), a resize, or a bracketed paste. Anything else — key
    /// releases, focus, mouse — is ignored.
    pub(crate) fn on_terminal_event(&mut self, event: Event) -> std::io::Result<Flow> {
        // ↑, Ctrl+R and a send read or add to the input history: no event
        // meets it before it is seeded.
        self.settle_input_history();
        match event {
            Event::Key(key) if key.kind == KeyEventKind::Press => {
                // A key says the user is here: a waiting question's idle
                // clock starts over (docs/tools/ask.md).
                self.note_user_activity();
                let action = self.app.on_key(key);
                // A send that masked a typed secret's value says so — first,
                // so the action's own toast (a refusal) is the one left
                // showing (docs/slash-commands/secrets.md).
                self.toast_masked_secrets();
                let flow = self.on_action(action)?;
                if flow == Flow::Quit {
                    return Ok(Flow::Quit);
                }
                self.after_key(&key);
                Ok(Flow::Continue)
            }
            Event::Resize(width, height) => {
                self.on_resize(width, height)?;
                Ok(Flow::Continue)
            }
            // A real bracketed paste (term::init enables it). A large paste
            // collapses to a `[Pasted Content N chars]` placeholder in the
            // composer, expanded back on send — docs/input/paste.md.
            Event::Paste(pasted) => {
                self.note_user_activity();
                self.on_paste(&pasted);
                Ok(Flow::Continue)
            }
            _ => Ok(Flow::Continue),
        }
    }

    /// Perform the I/O an `Action` asks for. One arm per variant; the work lives
    /// in the module that owns the feature (see the module doc).
    pub(super) fn on_action(&mut self, action: Action) -> std::io::Result<Flow> {
        match action {
            Action::None => {}
            Action::Quit => {
                // Drop back to the main screen before the loop exits if an
                // overlay (the Ctrl+O transcript or the /resume picker) is up,
                // so restore() lands on the chat. A turn may have finished
                // while the overlay was showing — its scrollback commits are
                // queued (invariant 4) — so flush them and repaint the inline
                // view the same way a normal Ctrl+O return does; otherwise
                // restore() lands on the stale live status strip
                // ("Hatching… (… tokens)") instead of the committed
                // "Hatched for Ns" summary.
                if self.app.view != View::Conversation {
                    self.term.exit_overlay()?;
                    self.overlay_return_repaint()?;
                }
                // A `/login` device flow's worker parks on a poll for minutes;
                // cancel it so the process can actually exit (`docs/providers/copilot.md`).
                self.cancel_device_login();
                return Ok(Flow::Quit);
            }
            Action::Submit(text) => {
                // Drain any Ctrl+V-attached images staged by the submit
                // (docs/input/image-paste.md) to deliver them on the turn's typed
                // image channel.
                let images = self.app.take_submission_images();
                self.start_turn(TurnInput {
                    texts: vec![text],
                    images,
                });
            }
            Action::PasteImage => {
                // Ctrl+V: the clipboard I/O happens at the boundary (on_key
                // stayed pure) but on a worker thread, not here — the read +
                // decode + PNG encode of a large screenshot takes long enough to
                // freeze the status animations and swallow keystrokes if run
                // inline. The result arrives on the image channel, which attaches
                // it or commits the red notice.
                workers::spawn_image_paste(self.paste_dir.clone(), self.img_tx.clone());
            }
            Action::RunShell(command) => {
                // `!command` from an idle composer: echo it, then run it locally
                // as a turn (docs/input/shell-command.md). Reuses the streamed-reply
                // channel + inflight handle, so the status strip, Esc-interrupt,
                // and resize repaint all work exactly like an AI turn.
                self.run_shell(command);
            }
            // Enter mid-turn: hand the draft to the turn already running
            // (docs/input/queue.md). `App` has parked it in `steered` for the strip;
            // pushing it here is what puts it in front of the backend, which
            // takes it at its next round boundary and answers with
            // `StreamEvent::Steered`.
            Action::Steer(text) => self.steer.push(&text),
            // Alt+Up reaching past an empty follow-up queue to the messages
            // handed to the running turn: only the shared queue knows whether
            // the turn has read one yet, so it answers. Still waiting → back
            // to the composer. Already read → there is nothing to edit; the
            // fallback finds the queue empty (that is why this arm ran) and
            // does nothing, which is the honest outcome.
            Action::ReclaimSteered => match self.steer.take_last() {
                Some(text) => self.app.recall_steered(&text),
                None => self.app.recall_last_queued(),
            },
            // The same pull-back inside an agent session view, over that
            // agent's own loop (docs/input/queue.md). No `recall_last_queued`
            // fallback: the key arm already tried that agent's follow-ups and
            // must never reach the main session's backlog from here.
            Action::ReclaimAgentChat { id } => {
                if let Some(text) = self.models.backend().reclaim_agent_input(&id) {
                    self.app.recall_agent_chat(&id, &text);
                }
            }
            Action::Interrupt => self.interrupt_turn()?,
            Action::Compact => {
                // /compact (docs/context/compact.md): run codex's summarization turn —
                // the whole current context plus the fixed handoff prompt — with
                // the reply diverted into the compact buffer (never rendered);
                // `finish_compact` appends the marker at StreamDone and the
                // derivation compacts the model's context from there on. The turn
                // rides the normal `inflight` slot so Esc, /clear, and quit reap
                // it like any other turn.
                self.start_compact_turn();
            }
            Action::Clear => self.clear_conversation()?,
            Action::KillBackground(id) => self.kill_background(&id),
            Action::MoveToBackground => self.move_to_background(),
            Action::StopAgent(id) => self.stop_agent(&id)?,
            Action::ViewAgent(_) => self.enter_agent_view()?,
            Action::LeaveAgentView => self.leave_agent_view()?,
            Action::AgentChat { id, text } => self.agent_chat(&id, &text),
            Action::ToggleToolView => self.toggle_tool_view()?,
            Action::OpenDiffReview => self.open_diff_review(),
            Action::RefreshDiffReview => self.load_diff_review(),
            Action::CloseDiffReview => self.close_diff_review()?,
            Action::ToggleContextDebug => self.toggle_context_debug()?,
            Action::ConfirmBacktrack => self.confirm_backtrack()?,
            Action::OpenResumePicker => self.open_resume_picker()?,
            Action::CloseResumePicker => self.close_resume_picker()?,
            Action::ResumeSession(path) => self.resume_session(path)?,
            Action::SaveResumeDensity(density) => self.save_resume_density(density),
            Action::LoadResumeExcerpt(path) => self.load_resume_excerpt(path),
            Action::LoadResumeTranscript(path) => self.load_resume_transcript(path),
            Action::ListArchivedSessions => self.list_archived_sessions(),
            Action::ArchiveSession(path) => self.archive_picked_session(&path),
            Action::UnarchiveSession { path, resume } => {
                self.unarchive_picked_session(&path, resume)?;
            }
            // The open-elsewhere notice's keys (docs/sessions/session-lock.md).
            Action::RetrySession => self.retry_session()?,
            Action::ForkSession => self.fork_session()?,
            Action::ForkConversation => self.fork_conversation(),
            Action::ResolvePermission { request, decision } => {
                self.resolve_permission(&request, decision);
            }
            Action::ResolveAsk { id, decision } => {
                // Post the user's answers (or decline/chat) on the ask gate,
                // waking the tool thread parked on it — the modal is already
                // closed and the composer draft restored (docs/tools/ask.md).
                self.ask.resolve(&id, decision);
                self.frame.schedule_frame();
            }
            Action::SetPermissionMode(mode) => self.set_permission_mode(mode),
            Action::OpenModelPicker => self.open_model_picker(),
            Action::RefreshModels => self.refresh_model_picker(),
            // The picker is already closed. Its fetches run on: what they
            // read is kept when they land, and a reopen waits on them
            // (docs/llm/model-cache.md).
            Action::CloseModelPicker => {}
            Action::SelectModel {
                provider,
                id,
                reasoning,
                vision,
                context,
                service_tiers,
            } => self.select_model(&provider, &id, reasoning, vision, context, service_tiers),
            Action::SetThinking(mode) => self.set_thinking(mode),
            Action::SetSpeed(tier) => self.set_speed(tier),
            Action::OpenEffortPicker | Action::CloseEffortPicker => {
                // The pure open or close already happened — the slider's
                // stops are derived from the thinking state App holds,
                // nothing to fetch — and after_key schedules the frame. A
                // confirmed level arrives as SetThinking (docs/slash-commands/effort.md).
            }
            Action::OpenKeyOnboarding => self.open_key_onboarding(),
            Action::CloseKeyOnboarding => {
                // Esc/Ctrl+C dismissed the flow. A device sign-in it was
                // *past* answers Action::CancelDeviceLogin instead, so there
                // is nothing to reap here; the region collapses back to the
                // composer on the next draw.
            }
            Action::SaveApiKey {
                provider,
                env_var,
                key,
            } => self.save_api_key(&provider, &env_var, &key),
            Action::StartDeviceLogin { provider, kind } => {
                self.start_device_login(&provider, kind);
            }
            Action::CancelDeviceLogin => self.cancel_device_login(),
            Action::TestLocalServer { provider, test } => self.test_local_server(&provider, test),
            // Esc (or Ctrl+C) while a connection test runs: the page already
            // stopped waiting; the worker's answer must never arrive.
            Action::CancelServerTest => self.cancel_device_login(),
            Action::CopyDeviceCode(code) => self.copy_device_code(&code),
            Action::OpenSettings => self.open_settings(),
            Action::CloseSettings => {
                // Esc/Ctrl+C dismissed the menu: nothing to reap; the region
                // collapses back to the composer on the next draw.
            }
            Action::SettingChanged(key) => self.apply_setting(key)?,
            Action::OpenMascotPicker => {
                // The pure open already happened (the catalog is a const —
                // nothing to fetch or inject); after_key schedules the frame.
            }
            Action::CloseMascotPicker => {
                // Esc/Ctrl+C dismissed the picker: nothing to reap; the
                // region collapses back to the composer on the next draw.
            }
            Action::SelectMascot(mascot) => self.select_mascot(mascot)?,
            Action::OpenSpinnerPicker => {
                // The pure open already happened (the catalog is a const);
                // after_key schedules the frame, and the open picker's own
                // animation re-arm keeps its preview turning (docs/screen/spinner.md).
            }
            Action::CloseSpinnerPicker => {
                // Esc/Ctrl+C dismissed the picker: nothing to reap; the
                // region collapses back to the composer on the next draw.
            }
            Action::SelectSpinner(spinner) => self.select_spinner(spinner),
            Action::OpenThemePicker => {
                // The pure open already happened (the catalog is a const);
                // after_key schedules the frame (docs/rendering/theme.md).
            }
            Action::CloseThemePicker => {
                // Esc/Ctrl+C dismissed the picker: nothing to reap; the
                // region collapses back to the composer on the next draw.
            }
            Action::SelectTheme(theme) => self.select_theme(theme)?,
            Action::OpenDonatePicker => {
                // The pure open already happened (the catalog is a const —
                // nothing to fetch or inject); after_key schedules the frame
                // (docs/slash-commands/donate.md).
            }
            Action::CloseDonatePicker => {
                // Esc/Ctrl+C dismissed the page: nothing to reap; the region
                // collapses back to the composer on the next draw.
            }
            Action::CopyDonationAddress(address) => self.copy_donation_address(address),
            Action::OpenSponsorPage | Action::CloseSponsorPage => {
                // The `/donate` page's rule: the pure open or close already
                // happened and after_key schedules the frame
                // (docs/slash-commands/sponsor.md).
            }
            Action::CopySponsorLink(link) => self.copy_sponsor_link(link),
            Action::OpenDiscordPage | Action::CloseDiscordPage => {
                // The `/sponsor` page's rule: the pure open or close already
                // happened and after_key schedules the frame
                // (docs/slash-commands/discord.md).
            }
            Action::CopyDiscordInvite => self.copy_discord_invite(),
            // The pure open already happened; the boundary reloads the file
            // so a secret another session saved is listed (docs/slash-commands/secrets.md).
            Action::OpenSecretsPage => self.open_secrets_page(),
            Action::CloseSecretsPage => {
                // Esc/Ctrl+C dismissed the page — and its draft with it; the
                // region collapses back to the composer on the next draw.
            }
            Action::SaveSecret(draft) => self.save_secret(&draft),
            Action::DeleteSecret(name) => self.delete_secret(&name),
            Action::CopySecretPlaceholder(name) => self.copy_secret_placeholder(&name),
            // The pure open already counted the window; the boundary hands
            // it the backend's tool set before the first frame
            // (docs/context/context-usage.md).
            Action::OpenContextUsage => self.sync_context_usage(),
            // Only the boundary knows which subscriptions are signed in, so
            // it opens the usage page over them and reads each one — or
            // toasts that none is — and reads them again on `r`
            // (docs/slash-commands/usage.md).
            Action::OpenUsagePage => self.open_usage_page(),
            Action::RefreshUsagePage => self.refresh_usage_page(),
            Action::CloseUsagePage => self.cancel_usage_fetch(),
            Action::CopyUsageLink(url) => self.copy_usage_link(&url),
            Action::CloseContextUsage => {
                // Esc/Ctrl+C dismissed the page: nothing to reap; the region
                // collapses back to the composer on the next draw.
            }
            Action::OpenExportPicker => {
                // The pure open already happened (the rows are a const —
                // nothing to fetch or inject); after_key schedules the frame
                // (docs/slash-commands/export.md).
            }
            Action::CloseExportPicker => {
                // Esc/Ctrl+C dismissed the page: nothing to reap; the region
                // collapses back to the composer on the next draw.
            }
            Action::Export(target) => self.export_conversation(target),
            Action::OpenArchiveConfirm => {
                // The pure open already happened (the rows are a const —
                // nothing to fetch or inject); after_key schedules the frame
                // (docs/sessions/archive.md).
            }
            Action::CloseArchiveConfirm => {
                // Answered No, or dismissed: nothing to reap; the region
                // collapses back to the composer on the next draw.
            }
            Action::ArchiveConversation => self.archive_conversation()?,
            // `/goal` (docs/slash-commands/goal.md): the user changed the
            // goal — its notice, the tools' copy, and on an idle session the
            // goal turn it is due.
            Action::GoalChanged(notice) => self.goal_changed(&notice),
            Action::OpenGoalPage => {
                // The pure open already happened (the objective is App's —
                // nothing to fetch or inject); after_key schedules the frame.
            }
            Action::CloseGoalPage => {
                // Answered Cancel, or dismissed: nothing to reap; the region
                // collapses back to the composer on the next draw.
            }
            // The `/worktree` page (docs/sessions/worktree.md): its git runs
            // on workers, answering with the round they were asked under.
            Action::ReadWorktrees { round } => self.read_worktrees(round),
            Action::CreateWorktree { round, source } => self.create_worktree(round, source),
            // Esc while a worktree is made, or the page closing under it (Ctrl+C
            // anywhere, Esc on its menu): git is stopped and what it made goes.
            Action::CancelWorktreeJob | Action::CloseWorktreePage => self.cancel_worktree_job(),
            Action::RemoveWorktree { round, path } => self.remove_worktree(round, path),
            Action::DiscardWorktree(checkout) => self.discard_worktree(checkout),
            Action::CopyWorktreePath(path) => self.copy_worktree_path(&path),
            // Checked here, then the loop ends and `event_loop::run` starts the
            // next session in the new directory.
            Action::SwitchWorktree(switch) => return Ok(self.switch_worktree(switch)),
            Action::OpenHooksMenu => self.open_hooks_menu(),
            Action::OpenSkillsMenu => self.open_skills_menu(),
            Action::CloseSkillsMenu => {
                // Esc/Ctrl+C dismissed the menu: nothing to reap; the region
                // collapses back to the composer on the next draw.
            }
            Action::SkillToggled { name, enabled } => self.apply_skill_toggle(&name, enabled),
            Action::CloseHooksMenu => {
                // Esc/Ctrl+C dismissed the browser: nothing to reap; the
                // region collapses back to the composer on the next draw.
            }
            Action::OpenPluginsMenu => self.open_plugins_menu(),
            // The page closed (Esc on its list, Ctrl+C anywhere): its job, if
            // one runs, is stopped; the answer still lands and a change it
            // made is still taken in (docs/extensions/plugins.md).
            Action::ClosePluginsMenu | Action::CancelPluginJob => self.cancel_plugin_job(),
            Action::PluginOp { op, round } => self.run_plugin_op(op, round),
            Action::OpenMcpMenu => self.open_mcp_menu(),
            Action::CloseMcpMenu => {
                // Esc/Ctrl+C dismissed the manager: nothing to reap; the
                // region collapses back to the composer on the next draw.
            }
            Action::McpOp(op) => self.apply_mcp_op(op),
            Action::ReviewAnswered(answer) => self.apply_review_answer(answer),
            Action::SetHookTrust {
                source,
                identity,
                trusted,
            } => self.set_hook_trust(&source, identity, trusted),
            Action::Notice(text) => {
                // A one-off system notice (the empty `!` shell's hint). The
                // helper finalises any mid-flight reply segment first (same
                // ordering trick as a tool call) so the notice slots after it
                // in scrollback and history alike.
                self.commit_system_notice(&text);
            }
            Action::Toast(text) => {
                // A slash command's transient info toast — a soft rejection
                // (/resume, /compact run mid-turn) that self-clears above the box
                // instead of landing in scrollback. See docs/screen/toast.md.
                self.toast(text, ToastKind::Info);
            }
            Action::Copy(text) => self.copy_to_clipboard(&text),
        }
        Ok(Flow::Continue)
    }

    /// The bookkeeping every handled key press owes: schedule its redraw, kick
    /// off a file search if the active `@token` changed, and delete the temp PNGs
    /// of any attachments the key discarded (an atomic placeholder delete, a
    /// Ctrl+C clear, a `/clear`ed queue) — the pure core records the drops, the
    /// file I/O lives here (`docs/input/image-paste.md`).
    fn after_key(&mut self, key: &ratatui::crossterm::event::KeyEvent) {
        self.schedule_for_key(key);
        self.dispatch_file_search();
        for path in self.app.take_discarded_images() {
            let _ = std::fs::remove_file(path);
        }
    }

    /// `/copy`: do the clipboard I/O here at the boundary (`run_selected_command`
    /// stayed pure). The pure core already decided *what* to copy — and, with
    /// nothing to copy, answered with its own info toast instead of reaching
    /// here. The result surfaces as a transient toast, not a scrollback bullet.
    /// See `docs/slash-commands/copy.md` / `docs/screen/toast.md`.
    fn copy_to_clipboard(&mut self, text: &str) {
        match self.copy_text(text) {
            Ok(()) => self.toast(COPY_OK_NOTICE, ToastKind::Info),
            Err(reason) => self.toast(format!("Copy failed: {reason}"), ToastKind::Error),
        }
    }

    /// Put `text` on the user's clipboard by every route this session can
    /// reach it by (`clipboard::copy_to_clipboard`, `docs/slash-commands/copy.md`). Every
    /// page that copies something comes through here and says its own
    /// confirmation.
    ///
    /// A copy the native clipboard took hands back what keeps its selection
    /// alive (Linux), held for the app's lifetime. A copy only the terminal
    /// took hands back nothing, and the last native selection stays held.
    /// Dropping the last arboard handle offers its text to a clipboard
    /// manager, and that could land over the text the terminal was just
    /// given.
    pub(crate) fn copy_text(&mut self, text: &str) -> Result<(), String> {
        if let Some(lease) = clipboard::copy_to_clipboard(text)? {
            self.clipboard_lease = Some(lease);
        }
        Ok(())
    }

    /// Esc mid-generation (codex-style): stop the backend but NEVER join it on
    /// the loop. A real backend can be parked in a blocking network read (the
    /// pre-first-token pause) for up to one op-timeout before it observes the
    /// cancel; join()ing there froze the whole UI — spinner, timer, composer —
    /// for that long (the interrupt-lag bug). Instead
    /// [`Session::abandon_inflight`] cancels + detaches the thread and swaps in a
    /// fresh reply channel, so any stale event it still emits (a final chunk, or a
    /// ToolStart that would otherwise wedge a phantom running tool) lands on the
    /// dropped receiver and can't reach the next turn. See `docs/input/interrupt.md`.
    fn interrupt_turn(&mut self) -> std::io::Result<()> {
        // The turn's clock, read before `abandon_inflight` stops it: a kept
        // turn's receipt says how long the turn ran (docs/input/interrupt.md).
        let elapsed = self
            .clocks
            .turn_start
            .map_or(0, |start| start.elapsed().as_secs());
        // The running command's own clock, read now rather than at the last
        // draw: the call the interrupt resolves records how long it ran
        // (docs/sessions/rollout-records.md).
        self.app
            .set_command_elapsed(self.clocks.command_start.map(|start| start.elapsed()));
        // A thinking phase caught mid-thought settles first, so its
        // `Thought for …` cell sits ahead of everything the interrupt keeps.
        // Recording it is also what makes this a *Kept* interrupt: real work
        // streamed, and codex never retracts what streamed. With nothing
        // thought (or the display off) it is a no-op and the undo path is
        // untouched. It runs before `abandon_inflight` too, which stops the
        // thinking clock with the others: settled after it, the cell read
        // `Thought for 0s` however long the model had thought
        // (docs/rendering/thinking-stream.md).
        self.settle_reasoning();
        // The open collapsed group closes on what it held — the thought
        // just settled included — above the interrupt's remains
        // (docs/tools/tool-groups.md).
        let committing = self.commits_allowed();
        self.close_tool_group(committing, self.term.screen().width);
        self.abandon_inflight();
        // The interrupt takes a live foreground agent group down with it, and
        // a member may be the conversation on screen — the `Error` arm's rule
        // (`docs/agents/agent-view-streaming.md`). A no-op with no agent view open,
        // which is the ordinary case: Esc inside one leaves the view instead.
        let width = self.term.screen().width;
        let owed = self.begin_turn_agent_settle(width);
        // Interrupt only arises in the conversation view (overlay Esc returns
        // instead), so nothing here touches the alternate screen.
        let interrupted = self.app.interrupt_turn(elapsed);
        self.finish_turn_agent_settle(owed, width);
        match interrupted {
            Some(alter_zero::app::InterruptedTurn::Undone) => {
                // The title asked after the undone message goes with it
                // (docs/screen/thread-title.md).
                self.stop_title_job();
                // Nothing had streamed and nothing was queued: the submission is
                // undone — interrupt_turn put the message back in the composer
                // and dropped it from history. Repaint scrollback without it (a
                // purge rebuild from the truncated history, like /clear — it
                // resets `render` itself). No notice, and no queue flush — the
                // empty queue is the undo's precondition — but background
                // completions held during the turn still settle
                // (docs/tools/background.md).
                self.repaint_conversation()?;
                self.pause_goal_on_interrupt();
                self.dispatch_after_turn();
            }
            Some(alter_zero::app::InterruptedTurn::Kept {
                partial,
                tools,
                notice,
                agents,
                summary,
            }) => {
                // Something streamed — keep it, commit the notice (None for a `!`
                // shell turn, whose `⎿ Interrupted by user` cell already says it
                // — req 2). A live agent group resolved as interrupted: stop its
                // subagent threads (the abandoned backend's own kill sweep may
                // still be parked in a network read) and commit its red tree cell
                // (docs/agents/agent-tool.md). `commit_turn_failure`'s
                // `render.finish(partial)` needs the committed-lines cache intact
                // (it flushes only the not-yet-committed tail), so reset `render`
                // AFTER it, never before.
                if let Some(group) = &agents {
                    for entry in &group.agents {
                        let _ = self.agent_registry.kill(&entry.id);
                        self.agent_clocks.remove(&entry.id);
                    }
                }
                self.commit_turn_failure(partial, &tools, agents, notice);
                self.render.reset();
                // The receipt closes the turn, under the notice: a background
                // completion no round read settles above it first — the
                // `StreamDone` order — and `dispatch_after_turn`'s own settle
                // below then finds nothing left (docs/input/interrupt.md).
                self.settle_bg_completions();
                if let Some(summary) = summary {
                    self.commit_turn_summary(summary);
                }
                self.pause_goal_on_interrupt();
                // The user interrupted to send their queued follow-ups right away
                // (their spec; codex's submit-pending-steers-after-interrupt).
                // The front entry — the first queue — goes out now (a text batch
                // to the model, or a `!` command run locally); any later batches
                // iterate at the following turn-ends. Held background completions
                // settle first, like every turn end (docs/tools/background.md).
                self.dispatch_after_turn();
            }
            None => self.render.reset(),
        }
        Ok(())
    }

    /// `/clear`: the app state is already wiped (history, streaming buffer,
    /// running tool, status, queued backlog). Mid-turn it is also a **kill** — the
    /// user asked for a fresh slate, not a finished turn — so stop the backend and
    /// isolate it from the blank screen, then wipe every subsystem that outlives a
    /// turn and rebuild the screen from nothing.
    fn clear_conversation(&mut self) -> std::io::Result<()> {
        // SessionEnd(clear) only for a conversation that began here: not for
        // the one `n` on the open-elsewhere notice clears — shown read-only,
        // it never began here, so it does not end (docs/sessions/session-lock.md).
        // The App closed the notice with the slate, so the recorder is what
        // still knows — read-only until `start_new`, and only a quit lets go
        // of its own.
        let began_here = self.recorder.read_only_path().is_none();
        self.start_over(began_here)
    }

    /// `/archive`'s Yes (`docs/sessions/archive.md`): put the conversation
    /// away, then start a new one as `/clear` does. The file moves first —
    /// synced the way every sync is (`sync_rollout`), so it holds every item
    /// recorded and the conversation's title, which a restore brings back
    /// (docs/screen/thread-title.md) — and only a move that happened wipes
    /// anything: one refused or failed leaves the conversation on screen,
    /// still recorded where it was, under an error toast saying why. Mid-turn
    /// the turn is killed as `/clear` kills it, so the archived file keeps
    /// what had been recorded.
    fn archive_conversation(&mut self) -> std::io::Result<()> {
        self.sync_rollout();
        if let Err(why) = self.recorder.archive() {
            self.toast(why, ToastKind::Error);
            return Ok(());
        }
        self.app.conversation_archived();
        // The recorder names the archived file, written no more, so the
        // SessionEnd below points at it where it now is.
        self.start_over(true)?;
        self.toast(ARCHIVED_NOTICE, ToastKind::Info);
        Ok(())
    }

    /// What `/clear` and `/archive` do at the boundary once the App's slate
    /// is wiped: stop everything the old conversation ran, end it for the
    /// hooks when `ended` — before the recorder moves on, so the event names
    /// it — begin the next, and rebuild the screen from nothing.
    fn start_over(&mut self, ended: bool) -> std::io::Result<()> {
        // `abandon_inflight` cancels + detaches the backend and hands back a
        // fresh channel (never join() on the loop — the interrupt-lag freeze):
        // any stale chunk or ToolStart the dying thread still emits lands on the
        // dropped receiver, so it can't repopulate the cleared state. See
        // docs/input/interrupt.md.
        self.abandon_inflight();
        // …and the title asked for the wiped conversation (docs/screen/thread-title.md).
        self.stop_title_job();
        self.render.reset();
        // …and the pictures the wiped conversation kept encoded for the wire
        // (`docs/performance/memory.md`): nothing re-sends them now.
        alter_zero::images::clear_attachments();
        // A fresh slate kills the background shells too (clear_conversation
        // already forgot them, so their Exited events find nothing and owe no
        // notice — docs/tools/background.md). Notes already posted for the wiped
        // conversation are dropped with it, else the next turn end would start a
        // phantom follow-up turn about them.
        self.registry.kill_all();
        self.registry.clear_notices();
        // …and the mid-turn queue: `App::clear_conversation` dropped the rows,
        // so the handle the dying backend was about to drain must go too, or
        // the next turn would open by reading a message from the conversation
        // that was just wiped (docs/input/queue.md).
        let _ = self.steer.take();
        // …and the subagents (docs/agents/agent-tool.md): the wiped roster drops their
        // late events, and the registry forgets them — the conversation that
        // knew their ids is gone, so nothing may list or resume them
        // (docs/agents/agent-tools.md).
        self.agent_registry.clear();
        self.agent_clocks.clear();
        self.agent_expiry.clear();
        self.swept_agent_view = None;
        // …and the permission gate: `clear_conversation` dropped the prompt, the
        // cancelled threads reap themselves, so no unclaimed decision may linger
        // for the next turn (docs/tools/permissions.md). The ask gate's board goes
        // the same way (docs/tools/ask.md).
        self.permissions.clear();
        self.ask.clear();
        // …and the task list: `clear_conversation` wiped App's snapshot; the
        // shared registry follows so the model's next `tasklist` agrees
        // (docs/tools/task-tools.md).
        self.sync_task_registry();
        // …and the goal, which went with the conversation
        // (docs/slash-commands/goal.md).
        self.sync_goal_registry();
        // The session boundary for the hooks (docs/extensions/hooks.md), Claude Code's
        // pair for its /clear: SessionEnd(clear) now — before the recorder
        // moves on, so it names the conversation that ended, and bounded, so
        // /clear cannot hang — and SessionStart(clear) in the background once
        // the new conversation has its id. `/archive` gives the same pair:
        // the conversation ends and a new one begins, as with /clear.
        if ended {
            self.models.end_conversation("clear");
        }
        // A cleared conversation starts a fresh session file (codex's /new); the
        // old one keeps what it had (docs/sessions/resume.md). Re-seed the checkpoint chain
        // with a pristine snapshot of the current tree so a backtrack in the new
        // session can restore its starting point (docs/sessions/checkpoint.md).
        self.recorder.start_new();
        self.models.begin_conversation("clear");
        if let Some(commit) = self.checkpoints.snapshot("session start") {
            self.recorder
                .record_checkpoint(checkpoint::Checkpoint { after: 0, commit });
        }
        // Purge scrollback + clear the screen (codex's /clear), not just blank
        // the visible screen — the old conversation must be gone from scrollback
        // too, so scrolling up shows nothing. The screen it leaves is a fresh
        // one, so the mascot on its banner greets it (docs/screen/mascot-animation.md).
        self.greet_from_banner();
        self.repaint_conversation()
    }

    /// A terminal resize. Repaint from history on ANY dimension change (codex
    /// redraws from source on every resize): a width change stales the wrapping,
    /// and a height change moves the screen contents out from under the tracked
    /// viewport row — repainting at a stale row leaves phantom input boxes
    /// behind. Purge scrollback + clear the screen first (codex's resize replay),
    /// rebuilding the whole conversation from history — the in-place overwrite
    /// otherwise left the emulator's own reflowed copy of the old content on
    /// screen, duplicating the TUI text. Only the inline view reflows; the overlay
    /// just redraws at the new size (reflowing would write the alternate screen).
    fn on_resize(&mut self, width: u16, height: u16) -> std::io::Result<()> {
        let size_changed = self.term.resized(width, height);
        if size_changed && self.app.view == View::Conversation {
            // A resize under an open permission prompt reseats it with this
            // purge; the reflow notes it itself (`term.take_modal_scrolled`) so
            // the prompt's close purge-rebuilds too instead of stranding the box
            // (docs/tools/permissions.md).
            self.repaint_active_view()?;
        } else if size_changed {
            // Under an overlay the inline view can't reflow (it would write the
            // alternate screen) — remember to purge-rebuild on return instead of
            // the usual in-place overwrite. A prompt open beneath the overlay is
            // reseated by that return's reflow, which notes it then
            // (`term.take_modal_scrolled`).
            self.overlay_resized = true;
        }
        self.burst.reset();
        self.frame.schedule_frame();
        Ok(())
    }

    /// A bracketed paste, routed to whatever field the user is looking at. The
    /// `/login` flow takes pastes (an API key is always pasted) and so does the
    /// `/model` filter (a model id is copied from a provider's dashboard far more
    /// often than it is typed), so both route to their own handler and the paste
    /// never reaches the composer draft underneath. The `/resume` picker's
    /// type-to-search accepts pastes too (codex normalizes them into the query);
    /// only the overlays ignore them, like typing there.
    fn on_paste(&mut self, pasted: &str) {
        match self.app.view {
            // The ask modal owns every key, so it owns pastes too: the live
            // entry field takes them (placeholder-collapsed over the
            // threshold), the option pages swallow them (docs/tools/ask.md).
            View::Conversation if self.app.ask().is_some() => {
                self.app.paste_into_ask(pasted);
            }
            // The open-elsewhere notice owns every key, so it swallows pastes
            // too: nothing reaches the draft out of sight under it
            // (docs/sessions/session-lock.md).
            View::Conversation if self.app.open_elsewhere.is_some() => {}
            View::Conversation if self.app.key_onboarding.is_some() => {
                self.app.paste_into_key_onboarding(pasted);
            }
            View::Conversation if self.app.model_picker.is_some() => {
                self.app.paste_into_model_filter(pasted);
            }
            // The `/settings` menu has a search field too, but nothing anyone
            // pastes is a setting name — swallow it rather than letting it
            // reach the composer draft underneath (docs/config/settings.md).
            View::Conversation if self.app.settings_picker.is_some() => {}
            // …and neither is a mascot name (docs/screen/mascot.md)…
            View::Conversation if self.app.mascot_picker.is_some() => {}
            // …nor a spinner style (docs/screen/spinner.md).
            View::Conversation if self.app.spinner_picker.is_some() => {}
            // …nor a theme name (docs/rendering/theme.md)…
            View::Conversation if self.app.theme_picker.is_some() => {}
            // …and the read-only `/donate` page has no field at all
            // (docs/slash-commands/donate.md)…
            View::Conversation if self.app.donate_picker.is_some() => {}
            // …nor the `/sponsor` page, its twin (docs/slash-commands/sponsor.md)…
            View::Conversation if self.app.sponsor_page.is_some() => {}
            // …nor the `/discord` page, the `/sponsor` page's twin
            // (docs/slash-commands/discord.md)…
            View::Conversation if self.app.discord_page.is_some() => {}
            // …nor does the `/export` page, its sibling (docs/slash-commands/export.md)…
            View::Conversation if self.app.export_picker.is_some() => {}
            // …nor the `/archive` confirmation, its sibling (docs/sessions/archive.md)…
            View::Conversation if self.app.archive_confirm.is_some() => {}
            // …nor the `/effort` slider (docs/slash-commands/effort.md)…
            View::Conversation if self.app.effort_picker.is_some() => {}
            // …nor the `/context` page (docs/context/context-usage.md).
            View::Conversation if self.app.context_usage.is_some() => {}
            // …nor the `/usage` page (docs/slash-commands/usage.md)…
            View::Conversation if self.app.usage_page.is_some() => {}
            // …nor the `/worktree` page (docs/sessions/worktree.md).
            View::Conversation if self.app.worktree_page.is_some() => {}
            // *Edit goal* takes pastes into its field — an objective is
            // often a pasted issue — and *Replace goal?* swallows them, never
            // the composer draft underneath (docs/slash-commands/goal.md).
            View::Conversation if self.app.goal_page.is_some() => {
                self.app.on_paste(pasted);
            }
            // The `/secrets` form takes pastes — a credential is pasted far
            // more often than typed — into its focused field, never the
            // composer draft underneath (docs/slash-commands/secrets.md).
            View::Conversation if self.app.secrets_page.is_some() => {
                self.app.on_paste(pasted);
            }
            // The `/mcp` manager: the auth page's `URL >` field takes pastes
            // (the redirect URL is always pasted — that is the field's whole
            // point); every other page swallows them (docs/extensions/mcp.md).
            View::Conversation if self.app.mcp_menu.is_some() => {
                let _ = self.app.paste_into_mcp_auth(pasted);
            }
            // The `/plugins` page: a marketplace's address into its add
            // field, or into the list's search (docs/extensions/plugins.md).
            View::Conversation if self.app.plugins_menu.is_some() => {
                self.app.on_paste(pasted);
            }
            View::Conversation => {
                self.app.on_paste(pasted);
                // The paste may have changed the active `@token`.
                self.dispatch_file_search();
            }
            View::ResumePicker => {
                self.app.paste_into_resume_search(pasted);
                // The paste can move the highlight onto a session the
                // expanded row has not read yet.
                if let Some(path) = self.app.resume_excerpt_request() {
                    self.load_resume_excerpt(path);
                }
            }
            View::DiffReview => self.app.paste_into_diff_search(pasted),
            View::ToolOutput | View::ContextDebug => {}
        }
        self.burst.reset();
        // A paste is the user's own input, shown at once like a key
        // (`docs/performance/input-latency.md`).
        self.frame.schedule_input_frame();
    }

    /// Esc-Esc backtrack confirmed: history is already truncated to the chosen
    /// message and the composer prefilled. Reset the code to that point's
    /// checkpoint (`docs/sessions/checkpoint.md`) before returning to the inline view.
    ///
    /// The restore target is the latest checkpoint at or before the new history
    /// length; the current tree is backed up first (recoverable via the store's
    /// reflog). The loop-bottom `recorder.sync` sees history shrink and rewrites
    /// the file, dropping the rewound-away checkpoints in lockstep.
    fn confirm_backtrack(&mut self) -> std::io::Result<()> {
        let restored = self.restore_checkpoint_at(self.app.history.len());
        // `App::confirm_backtrack` already rewound the checklist to the
        // snapshot at the cut; the shared registry follows
        // (docs/tools/task-tools.md).
        self.sync_task_registry();
        // Consume the overlay-resized flag (a resize under the overlay must not
        // leak to the next return); we purge unconditionally below anyway.
        self.overlay_resized = false;
        self.term.exit_overlay()?;
        // (The transcript cache needs no explicit clear: the truncation bumped
        // the history generation, so the loop-bottom warm rebuilds the kept
        // prefix.)
        // Backtrack TRUNCATES history, so lines already on screen or queued
        // for scrollback may belong to the dropped exchange. Purge-rebuild
        // like /resume and resize (the reflow drops the queue): the truncated
        // conversation replaces the screen AND scrollback cleanly
        // (invariant 3).
        self.repaint_conversation()?;
        if restored {
            self.toast(CHECKPOINT_REWOUND_NOTICE, ToastKind::Info);
        }
        Ok(())
    }

    /// Sync the shared task registry to `App`'s checklist — after any history
    /// rewind (`/clear`, a `/resume` load, a backtrack truncation), so the
    /// model's next `tasklist` call agrees with what the strip shows
    /// (`docs/tools/task-tools.md`). The forward direction never needs this: a task
    /// call *starts* at the registry and reaches `App` on its `TaskCall`
    /// event.
    pub(crate) fn sync_task_registry(&self) {
        self.task_registry.replace(self.app.tasks().clone());
    }

    /// Hand the goal tools the goal as `App` has it now
    /// (`docs/slash-commands/goal.md`), so the model's next `get_goal`
    /// agrees with the footer: after every change the user makes — a
    /// `/goal` command, Esc's pause, `/clear`, a resume — and every one the
    /// app counts — a usage frame, a turn's end. Never on the loop's own
    /// account between a goal call and its resolution, which would undo the
    /// model's change before the loop took it back
    /// ([`Session::adopt_goal_call`]): a usage frame reaches the loop before
    /// its round's calls run, and the turn's end after them. A user's change
    /// may land in that window, and then it wins.
    pub(crate) fn sync_goal_registry(&self) {
        self.goal_registry.replace(self.app.goal_slot());
    }

    /// A goal tool's call resolved (`docs/slash-commands/goal.md`): take
    /// back what it changed — the status the model set, or the goal it
    /// created — and hand the tools the result, so the two copies agree.
    pub(crate) fn adopt_goal_call(&mut self, name: &str) {
        if alter_zero::goal::is_goal_cell(name) {
            self.app.adopt_goal(self.goal_registry.snapshot());
            self.sync_goal_registry();
        }
    }

    /// The user changed the goal (`docs/slash-commands/goal.md`): the
    /// notice, which the model reads at the frontier; the tools' copy; and,
    /// when nothing runs, the goal turn an active goal is due. Mid-turn the
    /// turn's end starts it ([`Session::dispatch_after_turn`]).
    fn goal_changed(&mut self, notice: &str) {
        self.commit_system_notice(notice);
        self.sync_goal_registry();
        if !self.app.turn_active()
            && let Some(note) = self.app.take_goal_continuation()
        {
            self.start_goal_turn(note);
        }
    }

    /// Esc stopped a turn: an active goal pauses with it, under its notice
    /// (`docs/slash-commands/goal.md`), so the next message the user sends
    /// is not followed by goal work they did not ask for — codex's
    /// `pause_active_goal_for_interrupt`. Before the queue's next turn
    /// dispatches, so that turn's time is not the goal's.
    fn pause_goal_on_interrupt(&mut self) {
        if self.app.pause_goal_for_interrupt() {
            self.commit_system_notice(GOAL_PAUSED_NOTICE);
            self.sync_goal_registry();
        }
    }
}
