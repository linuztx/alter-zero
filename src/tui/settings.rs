//! The `/settings` menu at the boundary: opening it, and **applying** each
//! knob the pure core moved (`docs/config/settings.md`).
//!
//! The pure side ([`alter_zero::app::App::settings`]) only ever holds the
//! value; everything that has to *happen* when one changes lives here — the
//! backend rebuild, the checkpoint store's flip, the project-doc reload, the
//! file write, the confirming toast. `App` stays free of I/O, and every knob
//! has exactly one place its effect is spelled out.
//!
//! Two settings deliberately need nothing here: **Hide thinking** and **Auto
//! compact** are read straight off `App` where they are used
//! (`tui::stream`'s `ThinkingStart` arm, and `App::compaction_window`, which
//! the loop bottom configures the turn's compaction slot from), so there is
//! no second copy to keep in step.

use std::io;

use alter_zero::app::ToastKind;
use alter_zero::checkpoint;
use alter_zero::images::{self, DEFAULT_FONT_SIZE, ImagePolicy};
use alter_zero::project_doc;
use alter_zero::settings::{SessionSettings, SettingAvailability, SettingKey};

use super::{Session, config, host};

impl Session<'_> {
    /// `/settings`: open the inline menu. Nothing to fetch — the rows derive
    /// from state the loop already has — so this is only the open plus the
    /// availability the pure core can't know (whether this host can snapshot
    /// at all).
    pub(crate) fn open_settings(&mut self) {
        self.sync_setting_availability();
        self.app.open_settings();
    }

    /// `/hooks`: open the hooks browser (`docs/extensions/hooks-menu.md`). The pure
    /// command returned the intent; this derives the data — every configured
    /// hook, the user's file and the project's, each with its trust
    /// (`docs/config/config-review.md`), the `Source:` path display, and whether
    /// the session runs hooks at all — and hands all three to `App`, the
    /// `/resume` picker's injection seam.
    pub(crate) fn open_hooks_menu(&mut self) {
        let overview = alter_zero::hooks::HooksOverview::from_file(&self.trust.configured_hooks())
            .with_trust(&|source, identity| self.trust.is_hook_trusted(source, identity));
        let enabled = self.models.hooks_enabled();
        let home = host::home_dir();
        let mut source = alter_zero::llm::hooks::hooks_file_path(config::config_home().as_deref())
            .map(|path| alter_zero::ui::display_cwd(&path, home.as_deref()));
        // A project's file is part of what the browser shows, so the
        // `Source:` row names it too (`docs/config/project-config.md`).
        if let Some(file) = self
            .trust
            .project
            .as_ref()
            .and_then(|project| project.hooks.as_ref())
            .filter(|file| file.parsed.is_ok())
        {
            let project = alter_zero::ui::display_cwd(&file.path, home.as_deref());
            source = Some(match source {
                Some(user) => format!("{user} + {project}"),
                None => project,
            });
        }
        self.app.open_hooks_menu(overview, source, enabled);
    }

    /// `/skills`: open the inline skills browser (`docs/extensions/skills.md`). The same
    /// injection seam as `/hooks`: the loop takes the registry's snapshot —
    /// **every** discovered skill plus the currently-off set, since a skill
    /// you turned off is the one you need to see to turn back on — along with
    /// whether the session-wide switch is on and where skills are looked for
    /// (the answer an empty list needs), and hands all four to `App`.
    pub(crate) fn open_skills_menu(&mut self) {
        // Re-walk first (`docs/extensions/skills.md`). This is the surface where "why is
        // my skill not here?" gets asked, so it must not be able to answer
        // with what the session booted with — a menu that lied for one turn
        // is worse than no menu.
        self.rescan_skills();
        let home = host::home_dir();
        // The same resolver the startup walk used, so the menu can only ever
        // name directories that were actually read.
        let roots = alter_zero::llm::skill::resolved_skill_roots(
            &self.cwd,
            config::config_home().as_deref(),
        )
        .iter()
        .map(|root| alter_zero::ui::display_cwd(root, home.as_deref()))
        .collect();
        self.app.open_skills_menu(
            self.skill_registry.snapshot(),
            self.skill_registry.disabled(),
            self.app.settings().skills_active(),
            roots,
        );
    }

    /// Re-walk the skill roots and adopt what is there now — run at every turn
    /// start (`docs/extensions/skills.md`).
    ///
    /// The startup walk alone left a session frozen at the skills it booted
    /// with: adding one meant restarting, and a skill the *agent* had just
    /// written for you was invisible to the very next turn. The walk is three
    /// `read_dir`s per directory from the cwd up to the project root plus three
    /// personal ones (six at a repo root, nearly all `NotFound`) and one small
    /// read per skill, against a turn that is about to make a network request.
    ///
    /// Four things follow from the new set, and they are spelled out here for
    /// the reason `apply_skill_toggle` spells out its four: the shared
    /// registry (the executor's and the listing's source — the disabled names
    /// survive, `SkillRegistry::replace`), the `/settings` **Skills** row's
    /// availability (which is "did anything load", and can now flip
    /// mid-session), the re-rendered listing (this turn's context), and the
    /// backend (only when the *tool set* changes — the first skill appearing,
    /// or the last one going away).
    ///
    /// **Availability before the listing**, and that order is load-bearing:
    /// `skills_offered` reads it, so re-rendering first meant the very turn a
    /// skill appeared still carried no `<system-reminder>` — the listing
    /// arrived a turn late, which reads exactly like the rescan not working.
    pub(crate) fn rescan_skills(&mut self) {
        // The `imagegen` tool first (docs/tools/imagegen.md): a ChatGPT sign-in
        // since the last turn turns it on, and with it the seeded skill that
        // drives it, which the walk withholds while the tool is not offered.
        self.models.refresh_imagegen();
        // …and the tool split a refusal left stale, so the listing synced
        // below says what the next request sends.
        self.models.refresh_tool_split();
        let (mut skills, errors) = alter_zero::llm::skill::load_skills(
            &self.cwd,
            config::config_home().as_deref(),
            self.models.imagegen_offered(),
        );
        // …and the enabled plugins' skills and commands after them, each
        // `{plugin}:{name}` (docs/extensions/plugins.md).
        skills.extend(self.plugins.skills());
        self.skill_registry.replace(skills);
        self.sync_setting_availability();
        self.sync_listings();
        self.models.refresh_skills();
        // A `SKILL.md` that stopped parsing says so — once. Silence here is
        // what makes "the model ignores my skill" and "I typo'd the
        // frontmatter" read as two unrelated problems.
        let fresh = alter_zero::skills::unreported_errors(&self.reported_skill_errors, &errors);
        self.reported_skill_errors = errors.iter().map(|error| error.path.clone()).collect();
        self.report_skill_errors(&fresh);
    }

    /// Re-walk the agent-definition roots (`docs/agents/subagents.md`), beside the
    /// `SKILL.md` rescan and for the same reason: a startup-only discovery
    /// froze the session at what it booted with, so a type you added — or one
    /// the agent had just written *for* you — was unlaunchable until a
    /// restart. The cost is one `read_dir` per directory from the cwd up to
    /// the project root plus the user root (two at a repo root) against a turn
    /// about to hit the network.
    ///
    /// The registry is the shared handle every backend holds, so replacing
    /// its contents is all a launch needs; only the listing has to be
    /// re-rendered. No backend rebuild: the `agent` spec's shape doesn't
    /// depend on which types exist (the tool set does not name them — the
    /// reminder does).
    pub(crate) fn rescan_agents(&mut self) {
        let (mut agents, errors) =
            alter_zero::llm::subagent::load_agents(&self.cwd, config::config_home().as_deref());
        agents.extend(self.plugins.agents());
        self.subagents.replace(agents);
        self.sync_listings();
        let fresh = alter_zero::subagents::unreported_errors(&self.reported_agent_errors, &errors);
        self.reported_agent_errors = errors.iter().map(|error| error.path.clone()).collect();
        self.report_agent_errors(&fresh);
    }

    /// Apply the `/skills` menu's toggle: make it true of the running session
    /// and persist it for this project (`docs/extensions/skills.md`).
    ///
    /// Four things have to move together, which is why they are spelled out in
    /// one place: the shared registry (what the executor and the listing read),
    /// the re-rendered listing (what the next request carries), the backend
    /// (whether the `skill` tool is offered at all — turning the *last* skill
    /// off must withdraw it, not leave a tool that can only fail), and the
    /// file. The confirming toast is the `/settings` row's.
    pub(crate) fn apply_skill_toggle(&mut self, name: &str, enabled: bool) {
        // Set rather than flip: the menu already decided, and re-deriving the
        // state here is how the two copies would come to disagree.
        let mut disabled = self.skill_registry.disabled();
        if enabled {
            disabled.remove(name);
        } else {
            disabled.insert(name.to_string());
        }
        self.skill_registry.set_disabled(disabled.clone());
        self.sync_listings();
        // The tool set is decided at attach time, so the rebuild is what
        // withdraws (or restores) the spec when the last skill goes off/on.
        self.models.refresh_skills();
        config::save_skills_file(
            config::skills_json_path().as_deref(),
            &self.started_in.display().to_string(),
            &disabled,
        );
        let state = if enabled { "enabled" } else { "disabled" };
        self.toast(format!("Skill {name}: {state}"), ToastKind::Info);
    }

    /// Push what this host can actually run into `App` (the `set_clock`
    /// pattern), so an unavailable row says so instead of offering a toggle
    /// that does nothing.
    pub(crate) fn sync_setting_availability(&mut self) {
        self.app.set_setting_availability(SettingAvailability {
            checkpoints: self.checkpoints.is_capable(),
            // Anything configured, trusted or not: the row is what lets the
            // trusted ones run and the untrusted ones be asked about
            // (`docs/config/config-review.md`).
            hooks: !self.trust.configured_hooks().is_empty(),
            // Nothing to toggle when no `SKILL.md` loaded (`docs/extensions/skills.md`).
            skills: !self.skill_registry.is_empty(),
            // …nor when no MCP server is declared anywhere (`docs/extensions/mcp.md`).
            mcp: self.mcp.has_servers(),
            // Whether the model loads a deferred tool itself, which gives
            // **Tool search** something to decide with no server
            // (`docs/tools/tool-search.md`).
            native_tools: self.models.backend().loads_tools_natively(),
            // …nor image generation without a ChatGPT Codex sign-in to make
            // images with (`docs/tools/imagegen.md`).
            imagegen: self.models.chatgpt_signed_in(),
            // Whether this terminal can draw a picture (`docs/rendering/images.md`).
            images: self.term.image_capability().0,
            // Nowhere to keep an install id without a config home — and
            // nothing to turn on when the environment forbade it, which is
            // what stops `DO_NOT_TRACK=1` being cycled around from inside
            // the app (`docs/distribution/telemetry.md`).
            telemetry: config::telemetry_json_path().is_some()
                && !config::telemetry_forbidden_by_env(),
            // The same two conditions for the update check (`docs/distribution/update.md`).
            update_check: config::update_json_path().is_some()
                && !config::update_check_forbidden_by_env(),
        });
    }

    /// Publish the session's image policy — the three `/settings` rows over
    /// the two facts only the terminal knows (whether it can draw at all, and
    /// how big a cell is).
    ///
    /// The policy is process-global rather than an argument on every line
    /// builder ([`crate::images::registry`] explains why), so this is the one
    /// place it is written: bootstrap calls it once, and every cycle of an
    /// image row calls it again. Pure `ui` reads it to reserve a picture's
    /// rows; the `read` executor reads its `auto_resize` to decide whether to
    /// downscale before uploading.
    pub(crate) fn sync_image_policy(&mut self) {
        let (available, font, _) = self.term.image_capability();
        let settings = self.app.settings();
        images::set_policy(ImagePolicy {
            show: settings.show_images,
            max_cols: settings.image_width,
            auto_resize: settings.auto_resize_images,
            font: font.unwrap_or(DEFAULT_FONT_SIZE),
            available,
        });
    }

    /// Apply a setting the menu just cycled: do whatever it takes to make the
    /// new value true of the running session, persist the file, and confirm
    /// with a transient toast.
    ///
    /// A rebuild here rebinds the **next** turn's backend — the running one
    /// streams on its own thread, untouched (the `/model` switch's rule).
    pub(crate) fn apply_setting(&mut self, key: SettingKey) -> io::Result<()> {
        let settings = *self.app.settings();
        let Effect { rebuild, refused } = self.setting_effect(key, Cycled::Here);
        // Persist this directory's entry as a read-modify-write over the file
        // itself, moving across only the key the user cycled — so an
        // `ALTER_ZERO_*` override merged in at startup never sticks, and two
        // sessions in two directories never clobber each other
        // (`docs/config/settings.md`, `docs/config/per-directory-state.md`). The Telemetry
        // and Show tips rows were written above, to their own files: a
        // user's choice, not a directory's.
        // A row that went unavailable under the cycle is not written, like
        // any unavailable row (`docs/config/settings.md`).
        if !refused && !matches!(key, SettingKey::Telemetry | SettingKey::Tips) {
            config::save_setting(
                self.settings_path.as_deref(),
                &self.started_in.display().to_string(),
                key,
                &settings,
            );
        }
        // Read back after the arm: what the row shows now, which a refusal
        // above has changed.
        let value = self
            .app
            .settings()
            .value_text(key, self.app.permission_mode());
        self.toast(format!("{}: {value}", key.label()), ToastKind::Info);
        // Turned on, a config problem MCP kept quiet about while it was off
        // is said now — after the row's own toast, which it outranks.
        if key == SettingKey::Mcp && settings.mcp_active() {
            self.report_mcp_errors();
        }
        // After the toast, so the rebuilt frame already carries it (the
        // `/mascot` switch's ordering).
        if rebuild {
            self.repaint_active_view()?;
        }
        Ok(())
    }

    /// A switch shows this conversation
    /// (`docs/sessions/background-conversations.md`): every `/settings` knob
    /// another conversation changed meanwhile is carried from `live`, the
    /// settings of the one left, and made true here as the page makes it —
    /// quietly, since the page that cycled it saved it, said so and asked
    /// what it had to, and the switch's purge rebuild repaints. The
    /// permission mode is each conversation's own.
    pub(crate) fn adopt_settings(&mut self, live: &SessionSettings) {
        let mut settings = *self.app.settings();
        let changed = settings.carry_from(live);
        *self.app.settings_mut() = settings;
        for key in changed {
            self.setting_effect(key, Cycled::Elsewhere);
        }
    }

    /// Make the value `key` holds now true of the running session — the
    /// backend rebuilt, a store flipped, a listing re-rendered. `cycled`
    /// says whether the knob changed on this conversation's page, which
    /// alone asks what turning it on needs asked and runs the per-user
    /// rows' first ping and check.
    fn setting_effect(&mut self, key: SettingKey, cycled: Cycled) -> Effect {
        let here = cycled == Cycled::Here;
        let settings = *self.app.settings();
        // The two display rows change how many rows every committed picture
        // occupies, so the conversation has to be rebuilt from history for
        // the change to be visible at all — the `/mascot` switch's rule, and
        // the same purge a resize runs. The encoded pictures go with it: the
        // new width is a different placement (`docs/rendering/images.md`).
        let mut rebuild = false;
        // Set when turning checkpoints on found a git that does not run.
        let mut refused = false;
        match key {
            // Offering (or withholding) the tools changes the request's shape,
            // so the backend is rebuilt around the new tool set — and the
            // skill listing rides that same gate, so it is re-rendered here
            // too: withdrawing the `skill` tool without withdrawing the
            // `<system-reminder>` that names it leaves the model hunting for
            // a tool it was told it had (`docs/extensions/skills.md`).
            SettingKey::Tools => {
                self.models.set_tools(settings.tools);
                // The rescan re-renders the listing — and re-decides whether
                // the built-in `imagegen` skill is read, since its tool rides
                // the tool set (docs/tools/imagegen.md).
                self.rescan_skills();
            }
            // The retry budget rides every round of every turn — the main
            // one's and a subagent's.
            SettingKey::ErrorRetry => self.models.set_max_retries(settings.error_retry),
            SettingKey::Temperature => self.models.set_temperature(settings.temperature),
            // The tool-round ceiling a turn runs under (0 = none).
            SettingKey::MaxToolCalls => self.models.set_max_tool_calls(settings.max_tool_calls),
            // The store keeps its own enabled flag (it can only ever turn a
            // *capable* store on or off — docs/sessions/checkpoint.md).
            SettingKey::Checkpoints => {
                self.checkpoints.set_enabled(settings.checkpoints_active());
                // A session launched with checkpoints off never ran git (the
                // launch only looked on `PATH`), so turning them on asks now;
                // one that does not run makes the row unavailable
                // (docs/performance/startup.md).
                if self.checkpoints.is_enabled()
                    && !self.checkpoints.confirm_git(checkpoint::git_runs)
                {
                    self.sync_setting_availability();
                    refused = true;
                }
            }
            // Reload (or drop) the project's AGENTS.md right away, so Ctrl+D
            // shows the change before the next turn re-reads it.
            SettingKey::ProjectDocs => {
                let instructions = settings
                    .project_docs
                    .then(|| project_doc::load_user_instructions(&self.cwd))
                    .flatten();
                self.app.set_user_instructions(instructions);
            }
            // The hook sink is attached per backend build, so flipping the
            // row rebuilds — the next turn genuinely stops (or starts)
            // consulting them (docs/extensions/hooks.md).
            SettingKey::Hooks => {
                self.models.set_hooks(settings.hooks_active());
                // Turned on over hooks that wait for trust: ask now, rather
                // than leaving them silent until the next launch
                // (`docs/config/config-review.md`).
                if here && settings.hooks_active() {
                    self.open_hooks_review();
                }
            }
            // The tool rides the backend build and the listing rides the
            // context, so flipping the row does both — the next turn genuinely
            // stops (or starts) knowing about skills (`docs/extensions/skills.md`).
            SettingKey::Skills => {
                self.models.set_skills(settings.skills_active());
                self.sync_listings();
            }
            // Off stops every server and withdraws their tools; on connects
            // the ones the user has enabled in `/mcp` (docs/extensions/mcp.md).
            SettingKey::Mcp => self.apply_mcp_setting(settings.mcp_active(), here),
            // The tool rides the backend build, and the skill that teaches it
            // is read only while it is offered — so the row does both
            // (docs/tools/imagegen.md).
            SettingKey::ImageGen => {
                self.models.set_imagegen(settings.imagegen);
                self.rescan_skills();
            }
            // The split rides the backend build and the listing of what it
            // left out rides the context, so the row rebuilds, then
            // re-renders the listing from the new tool set
            // (docs/tools/tool-search.md).
            SettingKey::ToolSearch => {
                self.models.set_tool_search(settings.tool_search);
                self.sync_listings();
            }
            // The picture geometry: republish the policy, drop the encoded
            // pictures, and rebuild so the committed ones change with it.
            SettingKey::ShowImages | SettingKey::ImageWidth => {
                self.sync_image_policy();
                self.term.invalidate_images();
                // The Ctrl+O transcript's frozen prefix is pinned on the
                // history generation, and this changes what those rows *are*
                // without changing history — so a warm cache would keep
                // serving rows that still reserve a picture the inline view
                // just dropped (`docs/rendering/images.md`).
                self.app.invalidate_rendered_history();
                rebuild = true;
            }
            // Read by the `read` executor per call — nothing to redraw, since
            // this row is about the request and not the screen.
            SettingKey::AutoResizeImages => self.sync_image_policy(),
            // Every committed read and search changes shape — one collapsed
            // line, or a cell per call — so the conversation is rebuilt from
            // history at once, the Show images rule (docs/tools/tool-groups.md).
            SettingKey::Verbose => rebuild = true,
            // Read where they are used — nothing to rebuild. The ask timeout
            // is read by the draw tick on every reading of the idle clock, so
            // `never` stops a running wait at once (docs/tools/ask.md); the mascot
            // row is read by the frame that poses the banner, so off puts it
            // back to rest on the very next draw (docs/screen/mascot-animation.md);
            // the title row is read by the frame that draws the composer's
            // rule and by the next message's request (docs/screen/thread-title.md).
            SettingKey::HideThinking
            | SettingKey::AutoCompact
            | SettingKey::AskTimeout
            | SettingKey::AnimateMascot
            | SettingKey::ThreadTitle => {}
            // Shift+Tab's path owns this one; the menu never routes it here.
            SettingKey::PermissionMode => {}
            // The one per-user row: its file is telemetry.json, and turning
            // it on sends today's ping if none has gone (docs/distribution/telemetry.md).
            // Carried from another conversation, it was applied there.
            SettingKey::Telemetry if here => self.apply_telemetry_setting(),
            // Its twin: update.json, and turning it on runs today's check if
            // none has (docs/distribution/update.md).
            SettingKey::UpdateCheck if here => self.apply_update_setting(),
            SettingKey::Telemetry | SettingKey::UpdateCheck => {}
            // Per user too: tips.json, beside the walk's position. Nothing to
            // redraw by hand — the next frame reads the row (docs/screen/tips.md).
            SettingKey::Tips => {
                config::update_tips_file(config::tips_json_path().as_deref(), |file| {
                    file.enabled = settings.tips;
                });
            }
        }
        Effect { rebuild, refused }
    }
}

/// Where a `/settings` knob changed ([`Session::setting_effect`]).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Cycled {
    /// On this conversation's page.
    Here,
    /// In another conversation, which a switch carries it from.
    Elsewhere,
}

/// What applying a knob left for its caller.
struct Effect {
    /// The conversation must be rebuilt from history to show it.
    rebuild: bool,
    /// Turning checkpoints on found a git that does not run.
    refused: bool,
}
