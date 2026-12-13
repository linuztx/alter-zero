//! Assembling a [`Session`] before the first frame, and taking it apart at the
//! end.
//!
//! [`Session::bootstrap`] is one long sequence on purpose: the order is part of
//! the behaviour. The permission gate is seeded before the backend is built (so
//! the backend attaches a gate that already knows this project's rules), the
//! banner is committed before the startup directive's transcript, and the
//! `/resume` picker opens last so it covers a screen that already has its first
//! frame scheduled. Everything here runs before that first frame, so it is
//! also what a launch waits on: what each step costs, and what was moved out
//! of the way, is `docs/performance/startup.md`.
//!
//! Two things it deliberately does **not** do: create the `EventStream` before
//! the viewport's cursor query (invariant 1 — `main.rs` has already run `init`,
//! and this is still the only reader), and fail. Every store here degrades
//! instead: no config home means no persistence, a checkpoint store that won't
//! initialize yields no checkpoints, a session that can't be recorded is simply
//! not recorded. The TUI always starts.
//!
//! [`Session::shutdown`] is the mirror image, and its rule is *bounded*: stop
//! the backend without joining it (the interrupt-lag freeze), give a `!` shell
//! runner a short window to reap its child so a reparented process can't outlive
//! the TUI, kill every background shell and subagent, hand the herdr pane back
//! (`docs/cli/herdr.md`), and hand back the session id for the exit hint.
//!
//! A `/worktree` switch (`docs/sessions/worktree.md`) takes a session apart
//! the same way, through [`Session::wind_down`], which `shutdown` runs too,
//! but keeps what the next session in the new directory is handed: the stdin
//! reader and the herdr pane. That session is built here as a launch's is,
//! and paints a purge rebuild of the screen in place of a first frame.

use std::collections::HashMap;
use std::io;
use std::path::Path;

use ratatui::crossterm::event::EventStream;
use ratatui::text::Line;

use alter_zero::agents::AgentRegistry;
use alter_zero::app::{App, CHECKPOINT_RESTORED_NOTICE, Mascot, Spinner, ToastKind};
use alter_zero::background::{BackgroundRegistry, BgEvent};
use alter_zero::checkpoint::{self, CheckpointRefusal, CheckpointStore};
use alter_zero::frame;
use alter_zero::paste::PasteBurst;
use alter_zero::project_doc;
use alter_zero::scratchpad;
use alter_zero::session;
use alter_zero::stream::StreamEvent;
use alter_zero::term::InlineViewport;
use alter_zero::ui;

use super::conversations::Sibling;
use super::history_store::InputHistoryStore;
use super::models::{HookSetup, ModelSession};
use super::permission::PermissionStore;
use super::recorder::SessionRecorder;
use super::shell::{SHELL_POLL_INTERVAL, SHELL_QUIT_KILL_WINDOW};
use super::startup::{LoadedSession, Startup, StartupSession};
use super::view::RESIZE_REFLOW_MAX_ROWS;
use super::workers::{ModelFetch, ProbeFetch, spawn_file_search_worker, spawn_transcript_worker};
use super::worktree::Carried;
use super::{Screen, Session, StatusClocks, config, host};

impl<'t> Session<'t> {
    /// Build the session — both ends of every channel included — then paint the
    /// first frame.
    ///
    /// `startup` is the CLI's `--continue`/`--resume` directive (`docs/cli/cli.md`),
    /// applied before that frame — a `Load` restores the code state, installs
    /// the transcript and adopts the file for further recording; a `Picker`
    /// boots straight into the `/resume` overlay — plus the `[PROMPT]`, which
    /// is submitted as the first turn once the frame is scheduled.
    ///
    /// `carried` is what a `/worktree` switch hands the session it starts in
    /// the new directory (`docs/sessions/worktree.md`): the stdin reader and
    /// the herdr pane, never made twice, and what it opens with. Such a
    /// session rebuilds the screen the last one left instead of adding a
    /// launch's rows under it, and skips what a launch does once per
    /// process (the telemetry ping, the update check).
    ///
    /// `launch_dir` is where the launching shell stands, read before `-C`
    /// moved the process: herdr's resume command names the session's
    /// directory when it is not that one (`docs/cli/herdr.md`).
    pub(crate) fn bootstrap(
        term: &'t mut InlineViewport,
        startup: Startup,
        carried: Option<Carried>,
        launch_dir: Option<&Path>,
    ) -> io::Result<Self> {
        Self::build(Screen::Terminal(term), startup, carried, launch_dir, None)
    }

    /// Build a conversation beside the ones the process holds
    /// (`docs/sessions/background-conversations.md`): a new one, or the
    /// saved one `startup` loads, already locked and read. It is built in
    /// the background, painting nowhere until the loop shows it, and shares
    /// what [`Sibling`] holds rather than starting it again. What a launch
    /// does once a process — the built-ins' sync, the startup review, the
    /// first frame, the telemetry ping, the update check, the herdr pane —
    /// it does not do, and it never restores the code: the working tree may
    /// hold another conversation's work.
    pub(crate) fn bootstrap_sibling(startup: Startup, sibling: Sibling) -> io::Result<Self> {
        Self::build(Screen::parked(), startup, None, None, Some(sibling))
    }

    /// [`bootstrap`](Self::bootstrap) and
    /// [`bootstrap_sibling`](Self::bootstrap_sibling)'s one sequence.
    fn build(
        term: Screen<'t>,
        startup: Startup,
        carried: Option<Carried>,
        launch_dir: Option<&Path>,
        sibling: Option<Sibling>,
    ) -> io::Result<Self> {
        let Startup {
            session: startup,
            prompt,
            permission_mode,
            print,
            system_prompt,
        } = startup;
        let (carried_events, carried_herdr, landing, carried_start) = match carried {
            Some(carried) => (
                Some(carried.events),
                carried.herdr,
                Some(carried.landing),
                Some(carried.started_in),
            ),
            None => (None, None, None, None),
        };
        let switched = landing.is_some();
        // A conversation opened beside the others: it shares their services
        // and skips what a process does once.
        let beside = sibling.is_some();
        // A headless run (docs/cli/headless.md): the same session, with nothing
        // shown and nobody to ask. Its prompt is the headless loop's to
        // submit; what it changes here is what a screen alone needs.
        let headless = print.is_some();
        let headless_verbose = print.is_some_and(|options| options.verbose);
        let round_budget =
            print.map(|options| alter_zero::llm::agent::RoundBudget::new(options.max_turns));
        // Backend → loop (the streamed reply). A tokio channel so the loop can
        // `select!` on it; the backend thread sends without touching the runtime.
        let (tx, reply_rx) = tokio::sync::mpsc::unbounded_channel::<StreamEvent>();
        // The frame requester + its scheduler task, and the scheduler's draw-tick
        // channel (scheduler → loop).
        let (frame, frame_rx) = frame::channel();
        let (draw_tx, draw_rx) = tokio::sync::mpsc::unbounded_channel::<()>();
        tokio::spawn(frame::run_scheduler(frame_rx, draw_tx));

        let mut app = App::new();
        // Inject the wall-clock here at the I/O boundary so the pure library never
        // sees a clock. Recorded items are stamped with the local time; the stamp
        // is shown only in the Ctrl+O transcript (see docs/rendering/timestamps.md).
        app.set_clock(host::local_timestamp);
        // How the local clock reads an instant — the /usage page's reset
        // times (docs/slash-commands/usage.md), the set_clock pattern.
        app.set_local_offset(host::local_offset);
        // The persistent input history (docs/input/history-persistence.md): the
        // JSONL file is read on a thread, and seeds `App::input_history` when
        // something first may need it (`Session::settle_input_history`), so
        // ↑/↓ recall and Ctrl+R search span past sessions and the first frame
        // does not wait on a long one (docs/performance/startup.md). New
        // submissions are appended per loop iteration (`take_unpersisted_inputs`).
        let hist_store = InputHistoryStore::new();
        // A headless prompt is no recall entry (docs/cli/headless.md), so its
        // session has none to seed either.
        // Nor does a conversation opened beside the others: the history
        // follows the screen, and is handed to it when it is shown.
        let history_load = (!headless && !beside).then(|| hist_store.load_in_background());
        // The directory the run started in keys every per-directory file below
        // (docs/config/per-directory-state.md) — the two looks here, the `/model`
        // selection and `/settings` knobs further down, the permission rules.
        // It is the working directory, except after a `/worktree` switch, which
        // carries it over (docs/sessions/worktree.md).
        let cwd = std::env::current_dir().unwrap_or_default();
        let started_in = carried_start
            .or_else(|| sibling.as_ref().map(|sibling| sibling.started_in.clone()))
            .unwrap_or_else(|| cwd.clone());
        let project = started_in.display().to_string();
        // The banner mascot (docs/screen/mascot.md): this directory's saved `/mascot`
        // choice — or, launched in for the first time, the last choice made
        // anywhere, pinned as this directory's own right here — seeded before
        // the first frame commits the header so the banner draws it from
        // launch. An absent or corrupt file keeps the default.
        // A headless run draws no banner and no spinner, so it pins neither
        // look for the directory.
        if !headless
            && let Some(mascot) =
                config::adopt_look::<Mascot>(config::mascot_json_path().as_deref(), &project)
        {
            app.set_mascot(mascot);
        }
        // The status spinner style (docs/screen/spinner.md): the directory's saved
        // `/spinner` choice, seeded the same way so the first turn's status
        // line wears it.
        if !headless
            && let Some(spinner) =
                config::adopt_look::<Spinner>(config::spinner_json_path().as_deref(), &project)
        {
            app.set_spinner(spinner);
        }
        // The colour theme (docs/rendering/theme.md): the saved `/theme` choice, seeded
        // — and made the palette every renderer reads — before the banner is
        // built, so the first frame already wears it. An absent or corrupt
        // file keeps the default.
        if let Some(theme) = config::load_theme(config::theme_json_path().as_deref()) {
            app.set_theme(theme);
        }
        // The palette is the process's: a conversation opened beside the
        // others takes on the looks of the one on screen when it is shown.
        if !beside {
            alter_zero::ui::activate_theme(app.theme());
        }
        // How a reply's `[label](url)` links read (docs/rendering/links.md *Labelled
        // links*): the label alone where this terminal is known to open
        // hyperlinks, `label (url)` anywhere else — decided once, from the
        // environment and the name the terminal gave the startup read,
        // before anything is rendered, so a resumed transcript and the first
        // reply agree. A headless run draws nothing that carries a hyperlink
        // and keeps the renderer's default, the address spelled out.
        if !headless && !beside {
            alter_zero::links::set_target_display(alter_zero::links::detect_target_display(
                |name| std::env::var(name).ok(),
                term.terminal_name(),
            ));
        }

        let home = host::home_dir();

        // The session id, minted ONCE (it is nanos-derived — a second call is a
        // different id) and shared by everything that needs one: the temp tree
        // below and the lifecycle hooks' payloads, so a hook can find this
        // session's scratchpad and task output by the id it was handed.
        let session_id = host::session_id();
        // This session's own temp tree (docs/tools/scratchpad.md):
        // `{tmp}/alter-zero-{uid}/{session}/` holding `scratchpad/` — where the
        // system prompt sends every temporary file — beside the `tasks/` dir
        // the background shells tee into. The scratchpad is created here,
        // before the prompt is assembled: `None` back means the agent is told
        // about no scratchpad and its writes there get no exemption.
        let session_tmp = config::session_tmp_root(&session_id);
        let scratchpad_dir = config::prepare_scratchpad(&session_tmp);
        // How a `Read`/`Write`/`Edit` cell names its file (`docs/tools/tools.md`
        // *Path display*): relative under this cwd, `~`-relative under home,
        // absolute elsewhere — injected once, like the clock, so the pure
        // renderers never read the environment. An unreadable cwd (the
        // `unwrap_or_default` above) leaves the verbatim policy. It knows the
        // scratchpad too, so a `write`/`edit` there folds into the collapsed
        // group as a scratchpad edit (docs/tools/tool-groups.md).
        app.set_path_display(
            alter_zero::app::PathDisplay::new(cwd.clone(), home.clone())
                .with_scratchpad(scratchpad_dir.clone()),
        );
        // After a `/worktree` switch a rule the user saves is kept for the
        // directory the run started in, so the prompt that offers one names
        // that directory rather than the footer's (docs/sessions/worktree.md).
        // Only a switched session has one to set: a launch runs nothing here
        // that the idle layout does not list (docs/performance/text-layout.md).
        if switched && started_in != cwd {
            app.set_rules_dir(Some(ui::display_cwd(&started_in, home.as_deref())));
        }
        // Where Ctrl+V pastes land (docs/input/image-paste.md): the config home,
        // not /tmp, so a resumed session still finds its pictures.
        let paste_dir = config::paste_store_dir(&session_id);
        // The store is durable, so it needs a bound: the oldest sessions'
        // folders go once it outgrows its cap (docs/input/image-paste.md).
        // Not beside the others: a sweep could take a live one's folder.
        if !beside {
            config::sweep_image_cache(&paste_dir);
        }
        // Beside it, `images/` (docs/rendering/images.md "Memory"): the backend re-sends
        // every attached picture on every later turn, so the shrunk copy it
        // builds is kept here and read back instead of being decoded from the
        // original each time.
        // The first conversation's: the cache is the process's, keyed by
        // what each picture is.
        if !beside {
            alter_zero::images::set_payload_cache_dir(config::prepare_image_cache(&session_tmp));
        }

        // The background-shell registry (docs/tools/background.md): processes launched
        // by the model's `run_in_background` bash calls (or moved back with
        // Ctrl+B) report on their own channel — a dedicated `select!` source,
        // because they outlive turns and the reply channel is swapped on every
        // interrupt/`/clear`. Interim output tees to per-task files under the temp
        // dir so the model can `read` progress mid-run.
        let (bg_tx, bg_rx) = tokio::sync::mpsc::unbounded_channel::<BgEvent>();
        // The interim files sit in the session's own temp tree —
        // `{tmp}/alter-zero-{uid}/{session}/tasks/{id}.output`, beside the
        // agent's `scratchpad/` (the pure `scratchpad::tasks_dir` over the
        // root resolved above; the uid/session injected at the boundary).
        // Short deliberately: the model reads these paths back out of every
        // background launch text.
        //
        // Every shell child (model `bash`, `run_in_background`, the `!` shell)
        // spawns detached from the controlling terminal (`subprocess::tiers` — the
        // `setsid` binary, else our own binary re-execed in the mode `main`
        // installed), so a `sudo` password prompt errors at once instead of
        // writing over the TUI. The helper path is resolved ONCE here — it stays
        // valid even if a `cargo build` replaces the file mid-session (and the
        // setsid tier doesn't need it at all); a failed `current_exe` (None) just
        // shortens the chain. The registry carries it to all three spawn sites.
        // The user's secrets (docs/slash-commands/secrets.md), loaded before anything that
        // runs a tool: the shell registry carries the handle to the executor,
        // the `!` runner and every backend build, so a command's output is
        // redacted from the first call. A file that won't parse is a red
        // toast below and an empty store — never a silent one.
        // A conversation beside the others shares their store, which the
        // `/secrets` page edits in place.
        let (secrets, secrets_error) = match &sibling {
            Some(sibling) => (sibling.secrets.clone(), None),
            None => {
                let (store, error) = match config::secrets_json_path()
                    .map(|path| alter_zero::llm::keystore::load_secrets_file(&path))
                {
                    Some(Ok(store)) => (store, None),
                    Some(Err(error)) => (alter_zero::secrets::SecretStore::new(), Some(error)),
                    None => (alter_zero::secrets::SecretStore::new(), None),
                };
                (alter_zero::secrets::SecretRegistry::new(store), error)
            }
        };

        // The subagent registry (docs/agents/agent-tool.md): the model's `agent` tool
        // launches run their own loops on their own threads, reporting on a
        // dedicated channel — because agents outlive turns exactly like
        // background shells.
        let (agent_tx, agent_rx) = tokio::sync::mpsc::unbounded_channel();
        let agent_registry = AgentRegistry::new(agent_tx);
        // …built first, because the background registry reaches it: a
        // subagent's shell reports to that agent's own queue, which is where
        // the agent's call into the ended session claims its exit
        // (docs/tools/bash-tools.md *One notice per exit*).
        let registry = BackgroundRegistry::new(bg_tx, scratchpad::tasks_dir(&session_tmp))
            .with_detach_helper(std::env::current_exe().ok())
            .with_secrets(secrets.clone())
            .with_agents(agent_registry.clone());

        // The tool-permission gate (docs/tools/permissions.md), seeded with this
        // project's saved rules BEFORE the backend is built below — every
        // `write`/`edit`/`bash` call, the main turn's and its subagents', raises
        // the inline prompt and blocks its own thread on the answer.
        let permissions = PermissionStore::open(&started_in, permission_mode);
        // …and pointed at the scratchpad, so a `write`/`edit` inside the
        // session's own temp directory resolves without a prompt
        // (`docs/tools/scratchpad.md`). Nothing to point at = no exemption.
        if let Some(gate) = permissions.gate() {
            gate.set_scratchpad(scratchpad_dir.clone());
            // Nobody can answer a prompt in a headless run: what would ask
            // is refused instead, and the model is told (docs/cli/headless.md).
            if headless {
                gate.set_unattended();
            }
        }

        // The ask gate (docs/tools/ask.md): the `AskUserQuestion` modal's answers
        // post here, waking the blocked tool thread. Always built — asking is
        // not a permission, so it doesn't follow ALTER_ZERO_PERMISSIONS.
        let ask = alter_zero::ask::AskGate::new();

        // The shared task list (docs/tools/task-tools.md): the executor mutates it
        // on the tool thread, the loop reads and — on a rewind — replaces it.
        let task_registry = alter_zero::tasks::TaskRegistry::new();

        // The skills on disk (docs/extensions/skills.md): a `<root>/<name>/SKILL.md` walk
        // over the project's and the user's roots, done once here so the
        // listing and the tool set are settled before the backend is built.
        // A `SKILL.md` that will not parse is collected, not thrown — one bad
        // skill must not cost a session the rest — and becomes the startup
        // toast below.
        // The built-in skills are synced into the personal root first, so this
        // very walk finds them — a skill that appeared only on the *second*
        // launch would be missing from exactly the session that just
        // installed the app — and an unedited copy an older release wrote is
        // brought up to date before it is read (docs/extensions/builtin-updates.md).
        // Never clobbers an edited copy, and skipped entirely when
        // ALTER_ZERO_SKILLS_DIR replaced the roots. A headless run makes no
        // offer beside an edit: the offer is made once, and it has no screen
        // to make it on, so the next interactive launch makes it.
        // Once a process: a conversation beside the others finds the
        // built-ins the launch synced.
        let skill_sync =
            alter_zero::llm::skill::resolved_builtin_skills_dir(config::config_home().as_deref())
                .filter(|_| !beside)
                .map(|root| alter_zero::llm::skill::sync_builtin_skills(&root, !headless));
        let mut skill_errors = skill_sync
            .as_ref()
            .map(|report| report.errors.clone())
            .unwrap_or_default();
        // The `imagegen` tool's setup (docs/tools/imagegen.md): the ChatGPT Codex
        // sign-in it makes images with — filled in by `ModelSession::resolve`
        // — where those images are saved, the seeded skill that drives it,
        // and the image model, which `ALTER_ZERO_IMAGEGEN_MODEL` can name for
        // the run. Whether the tool is offered is the **Image generation**
        // row's to say, so the setup is there either way.
        let imagegen_setup = Some(alter_zero::llm::imagegen::ImagegenSetup {
            signin: alter_zero::llm::imagegen::ChatGptSignin::default(),
            dir: config::generated_images_dir(&session_id),
            skill: alter_zero::llm::skill::resolved_builtin_skills_dir(
                config::config_home().as_deref(),
            )
            .map(|root| root.join(alter_zero::llm::skill::IMAGEGEN_SKILL)),
            model: alter_zero::llm::imagegen::image_model(
                std::env::var(alter_zero::llm::imagegen::IMAGEGEN_MODEL_ENV)
                    .ok()
                    .as_deref(),
            ),
        });
        // `providers.toml` and the key store, read once for the launch
        // (docs/performance/startup.md): the walk below judges the `imagegen`
        // skill by the sign-in they hold, the MCP sources keep every
        // provider's key variable out of a project server's config, and
        // `ModelSession::resolve` takes both over to pick the model.
        let startup_providers = config::startup_providers(home.as_deref());
        let env_file = config::load_env_file(config::env_file_path().as_deref());
        // The walk runs before the settings and the backend are known, so it
        // judges the seeded `imagegen` skill by the sign-in alone — read the
        // way `ModelSession::resolve` reads it — and is walked again below
        // where the session's own verdict differs (the Image generation or
        // Tools row off, the offline dummy).
        let imagegen_provisional = imagegen_setup.is_some()
            && config::chatgpt_signin_id(&startup_providers.0, &env_file).is_some();
        let (mut found_skills, walk_errors) = alter_zero::llm::skill::load_skills(
            &cwd,
            config::config_home().as_deref(),
            imagegen_provisional,
        );
        skill_errors.extend(walk_errors);
        // The plugins this directory has on (docs/extensions/plugins.md): read once
        // here, before every registry they add to — their skills (each
        // `{plugin}:{name}`, so never one a root already has) join the walk's,
        // and their agents, hooks and MCP servers follow below.
        let plugin_store = config::plugin_store();
        let plugins = super::plugins::load_plugins(plugin_store.as_ref(), &started_in);
        found_skills.extend(plugins.skills());
        let skill_registry = alter_zero::skills::SkillRegistry::new(found_skills);
        // …and this project's saved on/off choices from `skills.json`, applied
        // BEFORE the backend is built so a session that starts with its last
        // skill turned off is never offered the tool (`docs/extensions/skills.md`).
        skill_registry.set_disabled(
            config::load_skills_file(config::skills_json_path().as_deref()).disabled_for(&project),
        );

        // The subagent definitions on disk (docs/agents/subagents.md): the built-in
        // `general-purpose`/`explore` synced into the user root — written the
        // first time, so the defaults are editable files rather than a
        // `match` in the binary, and kept current while unedited
        // (docs/extensions/builtin-updates.md) — then the walk over the project's and
        // the user's roots. Done here, before the backend, so a launch and
        // the `<system-reminder>` listing agree from the first turn. A file
        // that will not parse is collected, not thrown, and becomes the
        // startup toast.
        let agent_sync =
            alter_zero::llm::subagent::user_agents_dir(config::config_home().as_deref())
                .filter(|_| !beside)
                .map(|dir| {
                    alter_zero::llm::subagent::sync_builtin_agents(
                        &dir,
                        alter_zero::llm::subagent::agents_reach(!headless),
                    )
                });
        let mut agent_errors = agent_sync
            .as_ref()
            .map(|report| report.errors.clone())
            .unwrap_or_default();
        // What the two syncs changed, for the toast and the card below.
        let builtin_syncs: Vec<alter_zero::builtins::SyncReport> =
            skill_sync.into_iter().chain(agent_sync).collect();
        let (mut found_agents, walk_errors) =
            alter_zero::llm::subagent::load_agents(&cwd, config::config_home().as_deref());
        agent_errors.extend(walk_errors);
        found_agents.extend(plugins.agents());
        let subagents = alter_zero::subagents::SubagentRegistry::new(found_agents);

        // What the startup review decides over (docs/config/config-review.md): the
        // user's lifecycle hooks (`~/.alter-zero/hooks.json`, or
        // `ALTER_ZERO_HOOKS_FILE`), the project's `.alter-zero` layer
        // (docs/config/project-config.md) and trust.json — each read once, here,
        // BEFORE the MCP manager and the hooks setup, both of which run only
        // what the user trusts. A malformed hooks.json is deliberately loud —
        // the startup toast below rather than a silent "no hooks", which is
        // how a user comes to trust a guard that isn't there.
        let hooks_path = config::user_hooks_path();
        let (user_hooks_file, hooks_error) = config::load_hooks(hooks_path.as_deref());
        let (mut trust, trust_error) = super::trust::TrustState::load(
            hooks_path.map(|path| (path, user_hooks_file)),
            super::trust::load_project_layer(&cwd),
        );
        // The plugins' hooks and servers are reviewed like the project's: a
        // third layer, each file under its own path (docs/extensions/plugins.md *Trust*).
        trust.set_plugins(&plugins);

        // The telemetry ping's report channel (docs/distribution/telemetry.md) — its own
        // `select!` source, because the worker outlives nothing but must
        // never write the file itself.
        let (telemetry_tx, telemetry_rx) =
            tokio::sync::mpsc::unbounded_channel::<alter_zero::telemetry::Delivery>();
        // The update check's report channel (docs/distribution/update.md), the same shape.
        let (update_tx, update_rx) = tokio::sync::mpsc::unbounded_channel::<String>();

        // The `/settings` knobs (docs/config/settings.md), per working directory
        // (docs/config/per-directory-state.md): this directory's saved entry — else
        // the file's seed — with each `ALTER_ZERO_*` override applied on top.
        // Resolved BEFORE the backend, which is built around three of them
        // (tools, retries, temperature).
        let settings_path = config::settings_json_path();
        let mut settings =
            config::load_settings_file(settings_path.as_deref()).settings_for(&project);
        // The Telemetry row's standing value is `telemetry.json`'s, not this
        // directory's entry — a user preference, not a project's
        // (`docs/distribution/telemetry.md`); the environment then overrides it for the
        // run like every other knob.
        settings.telemetry =
            config::load_telemetry_file(config::telemetry_json_path().as_deref()).enabled;
        // Likewise the Update check row's: update.json's (docs/distribution/update.md).
        settings.update_check =
            config::load_update_file(config::update_json_path().as_deref()).enabled;
        // …and the Show tips row's, with the walk's position beside it
        // (docs/screen/tips.md): tips.json's, per user. The cursor seeds `App` here,
        // so the session's first tip is the one after the last shown anywhere.
        let tips_file = config::load_tips_file(config::tips_json_path().as_deref());
        settings.tips = tips_file.enabled;
        app.seed_tips(tips_file.next);
        // A tip that shows a command line names the program as it was run,
        // like every other hint (docs/cli/cli.md *The program's name*).
        app.set_program_name(super::startup::bin_name());
        // The status line's first verb is random per session
        // (docs/screen/status-indicator.md *The verb catalog*) — every agent's first
        // turn and the /spinner preview open on it too — unless
        // `ALTER_ZERO_FIRST_VERB` names one, which the smoke suite does so
        // its phases know each turn's word.
        let first_verb_pin = std::env::var("ALTER_ZERO_FIRST_VERB").ok();
        let entropy = u64::from_le_bytes(super::host::random_bytes::<8>());
        app.seed_status_verbs(alter_zero::app::StatusVerb::opening_index(
            first_verb_pin.as_deref(),
            entropy,
        ));
        // The banner mascot's idle animation keeps its own rhythm per session
        // (docs/screen/mascot-animation.md): seeded here whether or not the row is
        // on, so `/settings` can turn it on mid-session.
        app.seed_mascot_motion(u64::from_le_bytes(super::host::random_bytes::<8>()));
        let settings = config::apply_setting_overrides(settings);

        // The MCP servers (docs/extensions/mcp.md): the config files parsed and merged
        // (a project's servers held until the review enables them) and the
        // manager built over them — always, so the `/settings` **MCP** row
        // can turn it on mid-session. Then every enabled server's connect is
        // kicked off on worker threads, never blocking the first frame — or,
        // with the row off in this directory (or `ALTER_ZERO_MCP` falsy for
        // the run), nothing connects at all. The event channel is a select!
        // source like the background shells'.
        // A conversation beside the others shares their servers, whose
        // events reach the conversation on screen: its own channel is closed
        // until a switch hands it that one.
        let (mcp_tx, mcp_rx) = tokio::sync::mpsc::unbounded_channel();
        let mcp_manager = match &sibling {
            Some(sibling) => sibling.mcp.clone(),
            None => {
                let manager = alter_zero::llm::mcp::McpManager::new(
                    mcp_tx,
                    super::mcp::load_mcp_sources(
                        &cwd,
                        &project,
                        &trust,
                        &plugins,
                        &startup_providers.0,
                    ),
                );
                if settings.mcp {
                    manager.start_connections();
                } else {
                    manager.set_active(false);
                }
                manager
            }
        };

        // The rollout path is created lazily on the first recorded item, so
        // the payloads' `transcript_path` rides a shared cell the recorder
        // publishes into (below) and the sink reads at dispatch time. The
        // rest of the live handles ride beside it: the gate (a Shift+Tab cycle
        // reaches the very next payload), the SessionStart source queue —
        // seeded with `startup`, drained codex-style at the first turn's top
        // so nothing blocks the first paint — and the synthetic-turn mark.
        let hook_handles = alter_zero::llm::hooks::HookHandles {
            gate: permissions.gate().cloned(),
            ..alter_zero::llm::hooks::HookHandles::default()
        };
        if let Ok(mut sources) = hook_handles.sources.lock() {
            sources.push("startup".to_string());
        }
        let hook_conversation = hook_handles.conversation.clone();
        // Constructed even over an empty file (docs/config/config-review.md): a
        // review answer mid-session swaps its file in place, and the live
        // handles must be THESE — a second set would split the transcript
        // path and the SessionStart queue. What it runs is the trusted share
        // of the user's and the project's hooks; an empty file's sink is
        // `None`.
        let hook_setup = Some(HookSetup {
            file: std::sync::Arc::new(trust.runner_hooks()),
            session_id: session_id.clone(),
            cwd: cwd.clone(),
            // `$ALTER_ZERO_PROJECT_DIR`: the root the project layer reads
            // `.alter-zero/` from, so a project hook reaching its own
            // scripts finds them from any subdirectory (docs/extensions/hooks.md).
            project_dir: alter_zero::trust::hooks_project_dir(
                &cwd,
                alter_zero::project_doc::find_project_root(&cwd).as_deref(),
                home.as_deref(),
            ),
            // The same tty-detach helper every other shell child gets.
            detach_helper: std::env::current_exe().ok(),
            // The **Hooks** row — on until a directory turns it off, with
            // `ALTER_ZERO_HOOKS` already merged over it for this run.
            enabled: settings.hooks,
            handles: hook_handles,
            // Claude Code's `scratchpad_dir` (docs/extensions/hooks.md): how a hook
            // finds this temp tree once `session_id` follows the
            // conversation rather than the process.
            scratchpad_dir: scratchpad_dir.clone(),
            // What a refused call's cell names the hook's `hooks.json` from
            // — the home the app's own path display reads (docs/extensions/hooks.md).
            home: home.clone(),
        });

        // The mid-turn message queue (docs/input/queue.md): what the user types
        // while a turn is running. The loop pushes onto it and every backend
        // build re-attaches the same handle, so a `/model` switch keeps the
        // queue the running turn's successor will drain.
        let steer = alter_zero::steer::SteerQueue::new();
        // Background compaction's slot (docs/context/background-compaction.md): the
        // running turn asks it at every round top and the loop answers there,
        // so — like the queue — every backend build attaches this one handle.
        let compaction = alter_zero::compaction::CompactionSlot::new();

        // The reply backend and everything that selects it (docs/llm/llm.md).
        let mut models = ModelSession::resolve(
            &cwd,
            &project,
            home.as_deref(),
            startup_providers,
            env_file,
            scratchpad_dir.as_deref(),
            &registry,
            &agent_registry,
            &steer,
            &compaction,
            permissions.gate(),
            // AskUserQuestion only where somebody can answer it
            // (docs/cli/headless.md).
            (!headless).then_some(&ask),
            &task_registry,
            &skill_registry,
            &subagents,
            Some(&mcp_manager),
            &settings,
            hook_setup,
            round_budget.as_ref(),
            &system_prompt,
            imagegen_setup,
        );
        // The walk above judged the `imagegen` built-in by the sign-in alone;
        // where the session does not offer the tool after all, the skill goes
        // too (docs/tools/imagegen.md).
        if models.imagegen_offered() != imagegen_provisional {
            let (mut again, _) = alter_zero::llm::skill::load_skills(
                &cwd,
                config::config_home().as_deref(),
                models.imagegen_offered(),
            );
            again.extend(plugins.skills());
            skill_registry.replace(again);
            models.refresh_skills();
        }

        // The `@` file-search pipeline (docs/input/file-search.md): a background worker
        // walks the cwd and ranks it per query off the UI thread. The loop sends
        // queries on a std channel and receives results on a tokio channel it can
        // `select!` on. The worker only *sends* — it is not a stdin reader
        // (invariant 1).
        let (file_req_tx, file_req_rx) = std::sync::mpsc::channel::<String>();
        let (file_res_tx, file_rx) = tokio::sync::mpsc::unbounded_channel();
        let file_worker = spawn_file_search_worker(cwd.clone(), file_req_rx, file_res_tx);
        // The Ctrl+O transcript's render worker (docs/performance/input-latency.md): each
        // committed item's rows are rendered there and spliced in here. It
        // holds the channel's only sender, so the channel closing says the
        // worker is gone. A headless run has no pager to render for.
        let (transcript_tx, transcript_rx) = tokio::sync::mpsc::unbounded_channel();
        let transcript_worker = (!headless).then(|| spawn_transcript_worker(transcript_tx));
        // The Ctrl+V image-paste pipeline (docs/input/image-paste.md) and the `/model`
        // picker's list fetch (docs/llm/llm.md): each runs on its own short-lived
        // worker thread and reports here.
        let (img_tx, img_rx) = tokio::sync::mpsc::unbounded_channel();
        let (diff_tx, diff_rx) = tokio::sync::mpsc::unbounded_channel();
        let (excerpt_tx, excerpt_rx) = tokio::sync::mpsc::unbounded_channel();
        let (preview_tx, preview_rx) = tokio::sync::mpsc::unbounded_channel();
        let (device_tx, device_rx) = tokio::sync::mpsc::unbounded_channel();
        let (model_tx, model_rx) = tokio::sync::mpsc::unbounded_channel::<ModelFetch>();
        // The `/usage` page's reads, one worker per subscription
        // (docs/slash-commands/usage.md).
        let (usage_tx, usage_rx) = tokio::sync::mpsc::unbounded_channel();
        let (plugin_tx, plugin_rx) = tokio::sync::mpsc::unbounded_channel();
        // The `/worktree` page's git runs (docs/sessions/worktree.md).
        let (worktree_tx, worktree_rx) = tokio::sync::mpsc::unbounded_channel();
        // The background summary's worker reports its summary here
        // (docs/context/background-compaction.md).
        let (compaction_tx, compaction_rx) = tokio::sync::mpsc::unbounded_channel();
        // The thread title's answers arrive here, beside the turn's
        // (docs/screen/thread-title.md).
        let (title_tx, title_rx) = tokio::sync::mpsc::unbounded_channel();
        // The capability probe's own channel, so a concurrently-open `/model`
        // picker can't confuse the results (docs/llm/reasoning.md).
        // Spawned once the startup directive is applied (`spawn_pending_probe`
        // below): a `--resume` may replace the queued probe with its own
        // model's (docs/sessions/session-model.md).
        let (probe_tx, probe_rx) = tokio::sync::mpsc::unbounded_channel::<ProbeFetch>();
        // The agent command center's saved conversations, read on a worker
        // (docs/sessions/background-conversations.md).
        let (saved_tx, saved_rx) = tokio::sync::mpsc::unbounded_channel();

        // The /resume session recorder (docs/sessions/resume.md): mirrors App::history to a
        // rollout file, lazily created on the first recorded item so empty
        // sessions never touch disk. The first conversation's file takes the
        // session's startup id — the one the temp tree is named by — and the
        // recorder publishes the conversation's id and rollout path into the
        // hooks' cell whenever they change, so a payload's `session_id` is the
        // handle `--resume` takes (docs/extensions/hooks.md).
        // …and it carries the session's own model selection, which the file's
        // `model` line records for a resume (docs/sessions/session-model.md).
        let recorder = SessionRecorder::new(
            &models.model_name(),
            models.session_selection().cloned(),
            &cwd,
            session_id.clone(),
        )
        .with_conversation(hook_conversation);
        // The filesystem checkpoint store (docs/sessions/checkpoint.md): an isolated git
        // object store — never the user's real .git — that snapshots the whole cwd
        // per turn so a /resume or Esc-Esc backtrack can reset the code, not just
        // the transcript. Whether this host *can* snapshot at all is a `git` on
        // `PATH` (looked up, never run) and the cwd being a project in the first place
        // (`cwd_scope` — never a filesystem root, the home dir or an ancestor of
        // it, alter-zero's own state dir, a pseudo-filesystem, or a shared
        // scratch parent like `/tmp`): the session-start snapshot below runs before the
        // first frame paints, and `git add -A` is O(bytes), so an oversized cwd
        // blocks the raw-mode terminal for seconds while duplicating itself into
        // the store. `seed_checkpoints` then puts a cost *ceiling* on whatever
        // survives the scope check. Whether it *does* snapshot is the
        // `/settings` **Checkpoints** knob, which `ALTER_ZERO_CHECKPOINTS` seeds
        // (docs/config/settings.md) — applied right after, and flippable mid-session.
        let store_root = config::checkpoints_root();
        let state_dir = config::config_home();
        let tmp_dir = config::tmp_dir();
        // A `/worktree` checkout under the state dir is a project
        // (docs/sessions/worktree.md).
        let worktrees_dir = config::worktrees_root();
        let refusal = checkpoint::cwd_scope(
            &cwd,
            &checkpoint::CheckpointEnv {
                home: home.as_deref(),
                state_dir: state_dir.as_deref(),
                tmp_dir: tmp_dir.as_deref(),
                worktrees_dir: worktrees_dir.as_deref(),
            },
        )
        .err();
        let checkpoints_capable =
            store_root.is_some() && refusal.is_none() && checkpoint::git_available();
        let mut checkpoints =
            CheckpointStore::new(store_root.as_deref(), &cwd, checkpoints_capable);
        checkpoints.set_enabled(settings.checkpoints_active());
        // Whether the *user* asked for checkpoints, kept before `settings` moves
        // into `seed_app` — a refusal is only worth a toast when it took
        // something away.
        let checkpoints_wanted = settings.checkpoints;

        let cwd_display = ui::display_cwd(&cwd, home.as_deref());
        let mut session = Self {
            term,
            app,
            models,
            render: ui::StreamRender::new(),
            agent_render: ui::StreamRender::new(),
            transcript: ui::TranscriptCache::new(),
            transcript_worker,
            transcript_rx,
            context: ui::ContextCache::new(),
            burst: PasteBurst::new(),
            clocks: StatusClocks::started_now(),
            toast_deadline: None,
            ask_timer: alter_zero::ask::AskTimer::new(),
            bg_clocks: HashMap::new(),
            agent_clocks: HashMap::new(),
            agent_thinking_clocks: HashMap::new(),
            agent_command_clocks: HashMap::new(),
            agent_expiry: HashMap::new(),
            swept_agent_view: None,
            // Invariant 1: the `EventStream` is created HERE — after
            // `InlineViewport::init` (in `main`) queried the cursor position over
            // stdin, synchronously — so it is the sole stdin reader from now on.
            // A headless run creates none: building one opens the controlling
            // terminal, which a cron job or a CI step does not have. A
            // `/worktree` switch hands on the last session's, never a second.
            // A conversation beside the others has none until it is shown,
            // when the one on screen hands it on.
            events: carried_events.unwrap_or_else(|| (!headless && !beside).then(EventStream::new)),
            headless,
            headless_verbose,
            round_budget,
            frame,
            draw_rx,
            frames: alter_zero::frame::FrameLedger::default(),
            tx,
            reply_rx,
            file_req_tx,
            file_rx,
            last_file_query: None,
            img_tx,
            img_rx,
            diff_tx,
            diff_rx,
            diff_generation: 0,
            excerpt_tx,
            excerpt_rx,
            preview_tx,
            preview_rx,
            resume_preview: None,
            preview_read: None,
            resume_round: 0,
            paste_dir,
            device_tx,
            device_rx,
            device_cancel: None,
            device_expires: None,
            model_tx,
            model_rx,
            usage_tx,
            usage_rx,
            usage_cancel: None,
            plugin_tx,
            plugin_rx,
            plugin_cancel: None,
            plugin_job_started: None,
            worktree_tx,
            worktree_rx,
            worktree_cancel: None,
            worktree_workers: Vec::new(),
            next_session: None,
            plugin_store,
            plugins,
            probe_tx,
            probe_rx,
            saved_tx,
            saved_rx,
            conversation_request: None,
            turn_failure: None,
            bg_rx,
            agent_rx,
            mcp_rx,
            telemetry_tx,
            telemetry_rx,
            telemetry_attempted: None,
            update_tx,
            update_rx,
            update_attempted: None,
            update_notice_pending: None,
            builtin_offers: builtin_syncs
                .iter()
                .flat_map(|sync| sync.offered.iter().cloned())
                .collect(),
            herdr: None,
            _file_worker: file_worker,
            registry,
            agent_registry,
            steer,
            compaction,
            compaction_tx,
            compaction_rx,
            compaction_worker: None,
            compaction_hooks: Vec::new(),
            compaction_epoch: 0,
            title_tx,
            title_rx,
            permissions,
            ask,
            task_registry,
            skill_registry,
            subagents,
            secrets,
            mcp: mcp_manager,
            trust,
            held_prompt: None,
            // Seeded with the startup walk's failures, so the first turn's
            // rescan doesn't re-toast what the banner already said.
            reported_skill_errors: skill_errors
                .iter()
                .map(|error| error.path.clone())
                .collect(),
            reported_agent_errors: agent_errors
                .iter()
                .map(|error| error.path.clone())
                .collect(),
            recorder,
            hist_store,
            history_load,
            checkpoints,
            settings_path,
            tips_saved: Some(tips_file.next),
            inflight: None,
            reaping: Vec::new(),
            title_job: None,
            clipboard_lease: None,
            overlay_resized: false,
            flowed_view: None,
            cwd,
            cwd_display,
            started_in,
        };
        session.seed_app(settings);
        // First of the startup's toasts: an update is news, not a problem, so
        // any of the reports below covers it.
        session.report_builtin_updates(&builtin_syncs);
        session.seed_checkpoints(refusal, checkpoints_wanted)?;
        // After the checkpoint toast, so a session with both problems ends up
        // showing the hooks one — the actionable typo beats the size refusal.
        session.report_hooks_error(hooks_error);
        session.report_skill_errors(&skill_errors);
        session.report_agent_errors(&agent_errors);
        session.report_plugin_errors();
        session.report_mcp_errors();
        session.report_trust_state(trust_error);
        session.report_secrets_error(secrets_error);
        // Last of the config reports, so it is the one left showing: a
        // provider the user wrote that did not load is the likeliest to
        // leave the session on a model it was not meant to run
        // (docs/providers/user-providers.md). A later toast can still cover it, which
        // is why `/login` and `/model` say it again whenever they open.
        let provider_issues = session.models.take_provider_issues();
        session.report_provider_issues(&provider_issues);
        let loading = matches!(startup, Some(StartupSession::Load(_)));
        let picker = session.apply_startup(startup);
        // A `/worktree` switch's conversation carried on, recorded anew in
        // this directory — before the probe, which may follow its model.
        let landing_toast = landing.and_then(|landing| session.land(landing));
        // The capability probe for whatever model the session ended up on —
        // the directory's entry, or a resumed conversation's own.
        session.spawn_pending_probe();
        // A headless run stops here (docs/cli/headless.md): no startup review
        // (nobody to ask — what waits for trust stays off, and the headless
        // loop says so), no first frame, no telemetry ping, no update check,
        // no herdr pane. SessionStart fires as the session opens, as in the
        // TUI, and the headless loop submits the prompt.
        if headless {
            session.models.fire_session_start();
            return Ok(session);
        }
        // A conversation beside the others stops here too: the loop shows
        // it, which paints it. A new one begins as a `/clear` does
        // (docs/extensions/hooks.md); a saved one, as a resume.
        if beside {
            if !loading {
                session.models.set_session_source("clear");
            }
            session.models.fire_session_start();
            return Ok(session);
        }
        // The startup review (docs/config/config-review.md), open on the very first
        // frame when a hook or a project server is new or changed: nothing
        // it asks about runs until it is answered, and the SessionStart
        // fire below stays queued until then.
        let reviewing = session.open_startup_review();
        if switched {
            session.paint_landing(landing_toast)?;
        } else {
            session.paint_first_frame(picker)?;
        }
        // An edited built-in whose release changed it (docs/extensions/builtin-updates.md):
        // the card goes under the banner — or, behind a bare --resume's
        // picker, at the loop bottom that finds the conversation back on
        // screen. Made once: the sync has already moved its record on.
        session.flush_builtin_offers();
        // SessionStart (docs/extensions/hooks.md), in the background as the session
        // opens — Claude Code's timing: the user can type at once, and the
        // first turn (a [PROMPT]'s below included) waits for the hooks so
        // their context lands. `startup`, or `resume` for a
        // --continue/--resume boot; a bare --resume waits for its picker,
        // whose pick is the conversation that begins (dismissed, the fresh
        // one does — `Session::close_resume_picker`).
        if !picker {
            session.models.fire_session_start();
        }
        // The day's anonymous usage ping (docs/distribution/telemetry.md), AFTER the first
        // frame is queued so it can never delay it: the install id is minted
        // if this is the first launch, the one-time notice is committed under
        // the banner (before a [PROMPT]'s bubble below), and the send goes to
        // a detached thread. Nothing here can fail the boot. Once a process:
        // a `/worktree` switch's session has nothing to add.
        if !switched {
            session.start_telemetry();
            // The day's update check (docs/distribution/update.md), the same
            // posture: after the first frame, a known newer release announced
            // under the banner at once, the request itself on a detached thread.
            session.start_update_check();
        }
        // The [PROMPT] shortcut (docs/cli/cli.md): the message given on the
        // command line becomes the first turn — after the loaded transcript
        // (if any) and the banner are queued, so its bubble lands under
        // them, exactly where a fast Enter would have put it. The grammar
        // already refused the one pairing with no sound meaning (a prompt
        // behind the interactive picker).
        // While the review asks what may run, the prompt waits for its
        // answers, so the first turn starts with them.
        if let Some(prompt) = prompt {
            if reviewing {
                session.held_prompt = Some(prompt);
            } else {
                session.submit_startup_prompt(prompt);
            }
        }
        // The herdr pane this runs in, if any (docs/cli/herdr.md): its worker
        // starts after the first frame too, and the first report claims the
        // pane for this agent at once — idle, or working when a [PROMPT]
        // just started the first turn, with a resumed session's resume
        // command already on it. A `/worktree` switch keeps the pane it had,
        // and that command now starts in the new directory.
        session.herdr = if switched {
            carried_herdr
        } else {
            super::herdr::HerdrReporter::start()
        };
        if let Some(herdr) = session.herdr.as_mut() {
            herdr.set_dir(super::startup::dir_if_moved(launch_dir).as_deref());
        }
        session.sync_herdr();

        Ok(session)
    }

    /// The injections the pure `App` needs from the boundary before the first
    /// frame: the footer's session context and permission mode, the context-window
    /// gauge, the system prompts the Ctrl+D view shows, and the project's
    /// AGENTS.md instructions.
    fn seed_app(&mut self, settings: alter_zero::settings::SessionSettings) {
        // The `/settings` knobs (docs/config/settings.md), plus what this host can
        // actually run — so an unavailable row says so from the first frame.
        *self.app.settings_mut() = settings;
        self.sync_setting_availability();
        // What the `/secrets` page may know of the secrets loaded above —
        // names and context — before the reminder below names them
        // (docs/slash-commands/secrets.md).
        self.app.set_secret_metas(self.secrets.metas());
        // …and their redacting half, before anything the user types can be
        // sent — a [PROMPT] included: a stored value the user types reaches
        // the conversation as its placeholder. It shares the store, so a
        // save or delete on the page needs nothing more (docs/slash-commands/secrets.md
        // *What the user types*).
        self.app.set_secret_redactor(self.secrets.redactor());
        // Publish the image policy before the first line is built: the row
        // reservation is pure and reads it, so a picture drawn on the very
        // first frame (a `/resume`d conversation's image read) is already the
        // right size (`docs/rendering/images.md`).
        self.sync_image_policy();
        // The footer's model name + cwd, formatted here at the boundary (the
        // set_clock pattern: the pure core never reads the environment) —
        // docs/screen/footer.md — together with the system prompts and the gauge.
        self.sync_backend_info();
        // The thinking state `config.json` recorded for this exact selection, so
        // the Ctrl+T cycle starts where it left off (docs/llm/reasoning.md).
        let thinking = self.models.take_thinking_seed();
        self.app.set_thinking(thinking);
        // The speed tiers + /fast choice it recorded for that same selection,
        // so the tier rides the first request too (docs/llm/fast-mode.md).
        let speed = self.models.speed_state();
        self.app.set_speed(speed);
        // The footer's right-edge permission segment (docs/tools/permissions.md):
        // seeded from the gate (which just took the session's starting mode —
        // the run's seed, else this project's saved mode, else auto), or
        // hidden entirely when permissions are disabled — nothing asks, so a mode
        // would be a lie.
        let mode = self.permissions.mode();
        self.app.set_permission_mode(mode);
        // The branch the footer's workspace row names after the cwd
        // (docs/screen/footer.md); a `/worktree` switch seeds its own.
        self.sync_git_branch();
        // The project's AGENTS.md instructions (codex's project doc,
        // docs/context/project-doc.md): discovered root→cwd and injected like the system
        // prompt — the context derivation prepends them, the Ctrl+D view and the
        // token estimate carry them from the first frame. Refreshed at every turn
        // start, so this seed mostly serves the pre-first-turn Ctrl+D.
        // The **Project docs** knob can withhold them entirely
        // (docs/config/settings.md).
        let instructions = self
            .app
            .settings()
            .project_docs
            .then(|| project_doc::load_user_instructions(&self.cwd))
            .flatten();
        self.app.set_user_instructions(instructions);
    }

    /// Snapshot the pristine tree (history length 0) so a backtrack to the very
    /// first message restores it. A store that won't initialize (odd perms, disk
    /// full) simply yields no checkpoints for the session rather than killing the
    /// TUI — like recording.
    ///
    /// This snapshot runs **before the first frame paints**, so it is also the
    /// last chance to decide it shouldn't run at all. `scoped_out` carries the
    /// categorical verdict (`checkpoint::cwd_scope`, already applied to the
    /// store); on top of it a **pre-flight probe** measures what the snapshot
    /// would actually cost — enumerating with `git ls-files` instead of hashing,
    /// ~800× cheaper — and retires the store when a tree is past the budget.
    /// Either way the reason is toasted once, so the feature never goes quiet
    /// without saying why. And a snapshot that *does* run announces itself
    /// first — the `Snapshotting …` row committed above the banner — because
    /// hashing is O(bytes) and a cold store's first snapshot can hold the
    /// first frame for seconds. See `docs/sessions/checkpoint.md`.
    fn seed_checkpoints(
        &mut self,
        scoped_out: Option<CheckpointRefusal>,
        wanted: bool,
    ) -> io::Result<()> {
        // The launch only looked for git on `PATH`; a store that is on runs
        // it once before its first use, and one that is off starts nothing
        // (docs/performance/startup.md). A git that does not run takes the
        // row away as quietly as a missing one does.
        if self.checkpoints.is_enabled() && !self.checkpoints.confirm_git(checkpoint::git_runs) {
            self.sync_setting_availability();
            return Ok(());
        }
        if self.checkpoints.init().is_err() {
            return Ok(());
        }
        // Bind the probe's cost instead of feeding it straight into
        // `.refusal()`: the measurement that decides whether to snapshot also
        // says what the snapshot will hash. A scoped-out cwd still never
        // spawns git.
        let cost = if scoped_out.is_some() {
            checkpoint::SnapshotCost::default()
        } else {
            self.checkpoints.probe(&config::checkpoint_budget())
        };
        let refusal = scoped_out.or_else(|| cost.refusal().inspect(|_| self.checkpoints.disable()));
        if let Some(reason) = refusal {
            // The `/settings` **Checkpoints** row was seeded from the store's
            // capability a moment ago; a probe refusal changes that answer.
            self.sync_setting_availability();
            // Silent when the user had already turned checkpoints off — a
            // refusal is only news when it took something away.
            if wanted {
                self.toast(reason.to_string(), ToastKind::Info);
            }
            return Ok(());
        }
        // Say what the coming seconds are for *before* paying them. The
        // notice needs its own forced frame: `insert_before` only queues, and
        // the loop's first draw tick sits on the far side of the snapshot.
        // Committed ahead of `paint_first_frame`'s banner it lands above it
        // in scrollback — chrome like the banner, never in `history`, and (a
        // one-time startup fact) not re-emitted by a purge rebuild. A warm
        // store with nothing new probes as zero and stays quiet, so ordinary
        // relaunches cost no extra frame.
        if let Some(notice) = checkpoint::snapshot_notice(&cost) {
            let width = self.term.screen().width;
            self.term
                .insert_before(ui::startup_notice_lines(&notice, width));
            self.draw_conversation()?;
        }
        if let Some(commit) = self.checkpoints.snapshot("session start") {
            self.recorder
                .record_checkpoint(checkpoint::Checkpoint { after: 0, commit });
        }
        Ok(())
    }

    /// Say once, at startup, that the `hooks.json` could not be read — the
    /// checkpoint refusal's rule: a feature that switches itself off must
    /// never do it quietly, because "my hook stopped firing" and "I typo'd the
    /// config" otherwise read as two unrelated problems (`docs/extensions/hooks.md`).
    fn report_hooks_error(&mut self, error: Option<String>) {
        if let Some(error) = error {
            self.toast(error, ToastKind::Error);
        }
    }

    /// Say that some `SKILL.md` could not be loaded — the hooks toast's rule
    /// (`docs/extensions/skills.md`): a skill that silently never appears in the listing
    /// makes "the model ignores my skill" and "I typo'd the frontmatter" read
    /// as two unrelated problems. One row names the count and the first
    /// offender; the rest are the same shape.
    ///
    /// Shared with the per-turn rescan (`Session::rescan_skills`), which hands
    /// it only the files it has not already reported.
    pub(crate) fn report_skill_errors(&mut self, errors: &[alter_zero::skills::SkillError]) {
        let Some(first) = errors.first() else {
            return;
        };
        let more = errors.len() - 1;
        let tail = if more > 0 {
            format!(" (+{more} more)")
        } else {
            String::new()
        };
        self.toast(
            format!("Skill {}: {}{tail}", first.path.display(), first.message),
            ToastKind::Error,
        );
    }

    /// Say which built-in skills and agent types this launch brought up to
    /// date or removed (`docs/extensions/builtin-updates.md`) — one dim toast, raised
    /// before the startup's other reports so any of them covers it. Silent on
    /// a first launch, a restored file, and a release that changed nothing.
    fn report_builtin_updates(&mut self, syncs: &[alter_zero::builtins::SyncReport]) {
        let syncs: Vec<&alter_zero::builtins::SyncReport> = syncs.iter().collect();
        if let Some(notice) = alter_zero::builtins::updated_notice(&syncs) {
            self.toast(notice, ToastKind::Info);
        }
    }

    /// Commit the `Edited built-ins` card under the banner when the sync
    /// wrote a release's version beside a file the user edited
    /// (`docs/extensions/builtin-updates.md`): framed and wrapped like the telemetry and
    /// update cards, each `.new` named `~`-relative, over a blank spacer.
    /// Chrome, never `history`.
    ///
    /// The offer is made once, so the card must not be lost: it waits while
    /// an overlay is up — a bare `--resume` boots into its picker, and a
    /// session picked there purge-rebuilds whatever was queued beneath it —
    /// and while anything streams, and the loop bottom commits it the first
    /// time the conversation is back on screen. Free when nothing was
    /// offered; a headless run never offers.
    pub(crate) fn flush_builtin_offers(&mut self) {
        if self.builtin_offers.is_empty()
            || self.headless
            || self.inflight.is_some()
            || self.app.is_streaming()
            || self.app.view.is_overlay()
            || !self.commits_allowed()
        {
            return;
        }
        let home = host::home_dir();
        let offered: Vec<String> = std::mem::take(&mut self.builtin_offers)
            .iter()
            .map(|path| ui::display_cwd(path, home.as_deref()))
            .collect();
        let Some(body) = alter_zero::builtins::offered_notice(&offered) else {
            return;
        };
        let width = self.term.screen().width;
        self.term.insert_before(ui::notice_card_lines(
            alter_zero::builtins::OFFERED_NOTICE_TITLE,
            &body,
            width,
        ));
        self.term.insert_before(vec![Line::default()]);
        self.frame.schedule_frame();
    }

    /// Raise the first agent-definition failure as a red toast — the
    /// `report_skill_errors` rule one feature over (`docs/agents/subagents.md`): an
    /// `agents/*.md` that silently never becomes a type makes "the model says
    /// my agent type is unknown" and "I typo'd the frontmatter" read as two
    /// unrelated problems.
    ///
    /// Shared with the per-turn rescan ([`Session::rescan_agents`]), which
    /// hands it only the failures it hasn't already raised.
    pub(crate) fn report_agent_errors(&mut self, errors: &[alter_zero::subagents::AgentFileError]) {
        let Some(first) = errors.first() else {
            return;
        };
        let more = errors.len() - 1;
        let tail = if more > 0 {
            format!(" (+{more} more)")
        } else {
            String::new()
        };
        self.toast(
            format!("Agent {}: {}{tail}", first.path.display(), first.message),
            ToastKind::Error,
        );
    }

    /// Apply the CLI's `--continue`/`--resume` directive (`docs/cli/cli.md`).
    ///
    /// A `Load` is the picker's `ResumeSession` arm run at startup — `main`
    /// already read + parsed the file (fail-fast), so this path cannot fail:
    /// restore the code state to the session's final checkpoint (backup snapshot
    /// first; an unknown commit or no recorded checkpoints leave the tree
    /// untouched — docs/sessions/checkpoint.md), install the transcript, and adopt the file
    /// so further turns append to it (the torn-tail repair and the file's own
    /// checkpoint chain included).
    ///
    /// Returns whether to boot into the `/resume` picker.
    fn apply_startup(&mut self, startup: Option<StartupSession>) -> bool {
        match startup {
            Some(StartupSession::Load(loaded)) => {
                let LoadedSession {
                    path,
                    rollout,
                    lock,
                } = *loaded;
                // Another alter-zero holds the conversation: it is shown
                // read-only under the open-elsewhere notice, with nothing
                // restored and nothing begun for the hooks
                // (docs/sessions/session-lock.md). A headless run never gets
                // here: it refused the conversation before reading it.
                let Ok(lock) = lock else {
                    self.show_read_only(path, rollout.items, rollout.title);
                    super::view::recheck_pictures(&self.app.history);
                    return false;
                };
                // Everything the file holds came out of the one pass that
                // read it (docs/performance/memory.md).
                let session::Rollout {
                    meta,
                    items,
                    checkpoints: session_checkpoints,
                    usage,
                    model: recorded_model,
                    title,
                    title_reach,
                    torn,
                } = rollout;
                // A headless resume leaves the working tree as it is: in a
                // pipeline the tree is whatever the pipeline made it, and
                // reverting it to the conversation's last checkpoint would
                // undo that silently (docs/cli/headless.md *Resume*).
                // Nor does a conversation opened beside the others: the
                // tree may hold another conversation's work
                // (docs/sessions/background-conversations.md).
                let restored = !self.headless
                    && !self.term.is_parked()
                    && self.restore_final_checkpoint(&session_checkpoints);
                let count = items.len();
                self.app.load_session(items);
                // …under the name its file records, on the first frame
                // already (docs/screen/thread-title.md).
                self.app.restore_thread_title(title.clone());
                // `paint_first_frame` commits the loaded transcript with no
                // rebuild to look for its pictures, so look now: a paste gets
                // its size back, and a picture whose file is gone — a `/tmp`
                // screenshot after a reboot — reserves no rows
                // (`docs/rendering/images.md`).
                super::view::recheck_pictures(&self.app.history);
                // The checklist came back with the conversation — the shared
                // registry follows, exactly like the `/resume` picker's load
                // (docs/tools/task-tools.md).
                self.sync_task_registry();
                // The model side of the resume (docs/sessions/session-model.md): the
                // conversation comes back on the model its file records —
                // before the recorder adopts the file, which is told whether
                // that record is what the session now runs.
                let model = self.restore_session_model(recorded_model.as_ref());
                self.recorder.adopt(
                    path,
                    meta,
                    count,
                    torn,
                    session_checkpoints,
                    // Each request's usage line stays where it sat
                    // (docs/sessions/rollout-records.md).
                    usage,
                    self.app.history_generation(),
                    recorded_model,
                    model.honoured,
                    title,
                    title_reach,
                    lock,
                );
                self.record_session_model(false);
                // A --continue/--resume boot is a *resume* boundary, not a
                // startup one: swap the seeded source so the SessionStart
                // hooks hear what actually happened (docs/extensions/hooks.md).
                self.models.set_session_source("resume");
                if restored {
                    self.toast(CHECKPOINT_RESTORED_NOTICE, ToastKind::Info);
                }
                // Last, so the actionable failure outranks the confirmation.
                if let Some(failure) = model.failure {
                    self.toast(failure, ToastKind::Error);
                }
                false
            }
            Some(StartupSession::Picker) => true,
            None => false,
        }
    }

    /// Seed the input history read on its thread at startup, waiting for
    /// what is left of the read: called by whatever may first read or add to
    /// it — a terminal event, the [PROMPT], the shutdown — so none of them
    /// meets it unseeded, and the first frame never waits on it
    /// (`docs/performance/startup.md`). Nothing once it is seeded.
    pub(crate) fn settle_input_history(&mut self) {
        if let Some(load) = self.history_load.take() {
            self.app.seed_input_history(load.wait());
        }
    }

    /// Commit the startup banner (and a `--continue`/`--resume` load's
    /// transcript) and schedule the first paint — then, for a bare `--resume`,
    /// open the session picker over it.
    fn paint_first_frame(&mut self, picker: bool) -> io::Result<()> {
        // The startup header banner (docs/screen/header.md): the gradient mascot +
        // version + cwd, committed to scrollback once here and re-emitted atop
        // every full repaint (resize, `/clear`) by the repaint. Pure chrome — it
        // never enters `history`, so it reaches neither the model nor the
        // `/resume` rollout. It flows in through the normal flicker-free pipeline
        // (the next draw writes it above the box in one synchronized frame).
        let width = self.term.screen().width;
        let banner = ui::banner_block_lines(&self.app, width);
        self.term.insert_before(banner.clone());
        // Over an empty conversation the banner stays repaintable where it
        // lands, so its mascot can move until the first cell is committed
        // under it (docs/screen/mascot-animation.md) — and its animation's clock
        // starts with the frame that shows it, its mascot arriving.
        if self.app.banner_is_live() {
            self.term.anchor_above(banner);
        }
        self.enter_from_banner();
        // A --continue/--resume load commits the loaded conversation under the
        // banner through the same pipeline (docs/cli/cli.md) — insert_before, never a
        // Purge: a fresh launch must not wipe the user's terminal scrollback (the
        // picker's mid-session purge exists to drop the *previous* conversation's
        // rows; at startup there are none). Capped like every full rebuild.
        if !self.app.history.is_empty() {
            let lines: Vec<Line<'static>> = ui::repaint_lines(
                &self.app.history,
                width,
                RESIZE_REFLOW_MAX_ROWS,
                self.app.path_display(),
                self.app.settings().verbose,
            );
            self.term.insert_before(lines);
        }
        self.frame.schedule_frame(); // first paint
        // Bare --resume boots into the /resume picker (docs/cli/cli.md): the
        // `OpenResumePicker` arm run before the first event. The header lines
        // queued above stay pending under the overlay: a dismissal's return
        // flushes them (the banner appears once), while resuming a session
        // purge-rebuilds — the reflow drops the queue and re-emits the banner
        // itself (`ui::banner_tail`).
        if picker {
            self.open_resume_picker()?;
        }
        Ok(())
    }

    /// Tear the session down on the way out, returning the active session's id
    /// when the run recorded a conversation — the exit hint `main` prints after
    /// the terminal is restored (`docs/cli/cli.md`).
    pub(crate) fn shutdown(mut self) -> Option<String> {
        // Claude Code's reason for an interactive quit is
        // `prompt_input_exit`; a headless run's end is `other`.
        self.wind_down(if self.headless {
            "other"
        } else {
            "prompt_input_exit"
        });
        // Hand the herdr pane back (docs/cli/herdr.md) — last, once nothing of
        // the session is left running: the release replaces any report not
        // yet written, and the wait for it is bounded, so a wedged socket
        // costs the quit a fraction of a second at most.
        if let Some(herdr) = self.herdr.as_mut() {
            herdr.release();
        }
        // The exit hint's handle (docs/cli/cli.md): the active rollout's id, only when
        // this session holds a conversation — an empty session has no file and no
        // id (deferred create), and a `/clear`ed-then-idle one no history, so
        // neither prints a hint. Read after the final sync above, which is what
        // materializes the file for a quit that raced the loop-bottom sync.
        (!self.app.history.is_empty())
            .then(|| self.recorder.session_id().map(str::to_string))
            .flatten()
    }

    /// What every end of a session owes, a quit's and a `/worktree`
    /// switch's alike (`docs/sessions/worktree.md`): the conversation wound
    /// down ([`wind_down_conversation`](Self::wind_down_conversation)), then
    /// the MCP servers every conversation of the process shares. The
    /// terminal, the stdin reader and the herdr pane are left to the caller.
    pub(crate) fn wind_down(&mut self, reason: &str) {
        self.wind_down_conversation(reason);
        // Tear down the MCP connections (docs/extensions/mcp.md): drops every transport
        // — killing the stdio children synchronously — and cancels a running
        // auth flow, so quitting can't orphan a server process.
        self.mcp.shutdown();
        // Last, so the wait overlaps everything above: the `/worktree`
        // creation stopped above, or a checkout being discarded, gets a
        // bounded window to stop its git and remove what it made. git runs
        // detached and would outlive the quit, finishing a checkout no one
        // then removes (docs/sessions/worktree.md).
        self.settle_worktree_jobs();
    }

    /// End a conversation the process holds beside others — one closed in
    /// the background, or every background one when the process quits
    /// (`docs/sessions/background-conversations.md`): wound down as a quit
    /// winds one down, `SessionEnd` with `reason`, but the MCP servers the
    /// others share keep running.
    pub(crate) fn close(mut self, reason: &str) {
        self.cancel_device_login();
        self.wind_down_conversation(reason);
        self.settle_worktree_jobs();
    }

    /// What ending one conversation owes: the last records written and the
    /// conversation let go, everything still running stopped, and
    /// `SessionEnd` with `reason`.
    fn wind_down_conversation(&mut self, reason: &str) {
        // A history still being read finishes, so a compaction the read
        // started is never cut off part way.
        self.settle_input_history();
        // The quit arms break before the loop-bottom sync — catch the last
        // change.
        self.sync_rollout();
        // …and let the conversation go, its last record written: another
        // alter-zero's R takes it now, not after the hooks and teardown below
        // (docs/sessions/session-lock.md).
        self.recorder.let_go();
        let inputs = self.app.take_unpersisted_inputs();
        self.hist_store.append(&inputs);
        // …and the tip walk's position, for a quit that drew a tip on its way
        // out (docs/screen/tips.md).
        self.sync_tip_cursor();
        // Stop any in-flight reply on the way out, but don't `join()` it: joining
        // would couple the terminal restore to the backend's worst case (the
        // interrupt-lag freeze, on the quit path). The process exits right after
        // `term.restore()`, reaping any detached thread — the backend's and its
        // transport thread alike.
        if let Some((cancel, handle)) = self.inflight.take() {
            cancel.cancel();
            // A `!` shell turn's child is a separate PROCESS: the runner thread
            // dies with this process before its 20ms cancel poll can run, so the
            // reparented `sh -c` child would outlive the TUI (Esc and /clear kill
            // it only because the app stays alive long enough for the poll). Give
            // the runner a bounded window to observe the cancel and kill/reap the
            // child. A backend network thread is still never joined — the wait
            // applies only to the local shell runner, and it is bounded so a
            // wedged kill can't stall the quit.
            if self.app.status().is_some_and(|status| status.shell) {
                let deadline = std::time::Instant::now() + SHELL_QUIT_KILL_WINDOW;
                while !handle.is_finished() && std::time::Instant::now() < deadline {
                    std::thread::sleep(SHELL_POLL_INTERVAL / 2);
                }
            }
        }
        // Cancel every /model fetch still out (each detached worker exits on
        // its cancel, and nothing it read is kept), and the /usage page's
        // reads likewise.
        self.models.cancel_model_fetches();
        self.cancel_usage_fetch();
        // …and the background summary, which nothing will read
        // (docs/context/background-compaction.md).
        self.let_go_of_compaction();
        // …and the thread title's request, likewise (docs/screen/thread-title.md).
        self.stop_title_job();
        // …and a `/plugins` clone or fetch, whose git child is killed
        // (docs/extensions/plugins.md), and a `/worktree` checkout under way,
        // whose half-made worktree goes before the end (below).
        self.cancel_plugin_job();
        self.cancel_worktree_job();
        // Kill every background shell on the way out — the sweep is synchronous
        // (direct process-group kills), so quitting can't orphan a `ping`
        // (docs/tools/background.md) — and cancel every subagent (their threads observe
        // the token and die with the process either way; the cancel stops their
        // in-flight requests promptly — docs/agents/agent-tool.md).
        self.registry.kill_all();
        self.agent_registry.kill_all();
        // SessionEnd (docs/extensions/hooks.md): after the turn and the agents were
        // cancelled above, so none of their hooks can land after the
        // session's end — and under the sink's own 2 s budget, so a quit
        // never hangs on a hook. A conversation shown read-only never began
        // here, so it does not end (docs/sessions/session-lock.md).
        self.end_shown_conversation(reason);
    }

    /// The loop-bottom bookkeeping, run after every event: the context gauge's
    /// re-read, the auto-compact check, the abandoned-permission release, the
    /// three on-disk mirrors (the rollout, the input history, the tip walk's
    /// position), the herdr pane's state, the transcript worker's next jobs,
    /// and the detached-thread sweep.
    pub(crate) fn after_iteration(&mut self) {
        // The context gauge (docs/context/token-estimate.md): whatever this iteration
        // added to the history — a message sent, a tool's output — shows on
        // the footer now, at its calibrated estimate on top of the last usage
        // report, rather than when the next request is counted. Two integer
        // compares when the history did not move (every streamed chunk), and
        // an estimate of only what joined when it did. Before background
        // compaction's tick, which reads it. The tool set first: every request
        // carries its schemas, and a set that changed (an MCP server
        // connecting, the Tools knob) re-reads the gauge — a pointer compare
        // when it did not.
        self.app
            .set_tool_definitions(self.models.backend().tool_definitions());
        self.app.sync_context_used();
        // Background compaction (docs/context/background-compaction.md): the slot
        // follows the gauge's window, a summary whose history moved is let
        // go, and between turns a held summary lands here — the next turn
        // starts compacted — or one starts once the conversation is past the
        // start line. A running turn compacts at its own round tops.
        self.tick_background_compaction(/*idle_start=*/ true);
        // What only a screen needs waits until the conversation is shown
        // (docs/sessions/background-conversations.md).
        let shown = !self.term.is_parked();
        if shown {
            // A newer release the check found mid-turn is announced here, at
            // the first idle loop bottom, never inside a streaming reply
            // (docs/distribution/update.md).
            self.flush_pending_update_notice();
            // …and the built-in card a bare `--resume` held behind its
            // picker (docs/extensions/builtin-updates.md).
            self.flush_builtin_offers();
        }
        // Release any permission request dropped without an answer (Esc,
        // `/clear`): the tool thread parked on it would otherwise wait for a
        // decision that is never coming — a cancelled turn's reaps itself, but a
        // background agent's has nothing to cancel it (docs/tools/permissions.md).
        self.permissions.release_abandoned(&mut self.app);
        // …and mark the prompt now open as on screen, which is when its
        // `Notification` hook fires — never for one settled while it queued
        // behind another (docs/extensions/hooks.md).
        self.permissions.mark_shown(&self.app);
        // …and any ask request dropped the same way, resolved as a decline so
        // the blocked thread wakes with the stop-and-wait result rather than
        // parking forever (docs/tools/ask.md).
        for id in self.app.take_abandoned_asks() {
            self.ask
                .resolve(&id, alter_zero::ask::AskDecision::Declined);
        }
        // Mirror the finished history to the session file (docs/sessions/resume.md):
        // append what this iteration added, rewrite on a backtrack truncation,
        // nothing when unchanged — so streaming chunks (which never touch history)
        // cost no I/O. The conversation's title rides along
        // (docs/screen/thread-title.md).
        self.sync_rollout();
        // Tell the herdr pane what the session is doing now (docs/cli/herdr.md) —
        // after the recorder sync, so a conversation's first message reports
        // the session id its file was just created under. A compare when
        // nothing changed; the socket write is the worker's.
        self.sync_herdr();
        // Flush any inputs recorded this iteration to the persistent history file
        // (docs/input/history-persistence.md) — the drain is empty on iterations that
        // recorded nothing, so streaming ticks cost no I/O.
        let inputs = self.app.take_unpersisted_inputs();
        self.hist_store.append(&inputs);
        // The spinner tip walk's position (docs/screen/tips.md) — likewise nothing
        // on the iterations that drew no tip.
        self.sync_tip_cursor();
        // An open `/context` page re-counts whatever this iteration changed
        // under it — a tool round landing, a server connecting
        // (docs/context/context-usage.md). Nothing at all while the page is closed.
        self.sync_context_usage();
        // Have whatever this iteration committed rendered for the Ctrl+O
        // transcript (docs/rendering/tool-view-performance.md): a few integer compares
        // when nothing did, a job for the worker per new item when something
        // did, the whole loaded history a window at a time after a `/resume`
        // swapped it in. The overlay still never opens cold — and the
        // grammar-highlight that pays for that no longer runs here, between
        // two keystrokes (docs/performance/input-latency.md). Not in the
        // background, at a viewport's width no one sees.
        if shown {
            self.warm_transcript();
        }
        // Reap detached backend threads (interrupt / `/clear` abandonments) that
        // have finished. `is_finished()` never blocks, so this can't stall the
        // loop; a thread still parked in its final network read is left until it
        // exits on its own. See `Session::abandon_inflight` / docs/input/interrupt.md.
        self.reaping.retain(|handle| !handle.is_finished());
    }

    /// Hand the transcript worker the history items the Ctrl+O cache does
    /// not hold yet ([`ui::TranscriptCache::warm_jobs`]) — a window of them:
    /// each result's arrival runs this again, which hands out the next.
    ///
    /// Not while the pager is open: its own draws render what it is missing,
    /// there and then, so a job for the same item would only be refused.
    fn warm_transcript(&mut self) {
        let Some(worker) = &self.transcript_worker else {
            return;
        };
        if self.app.view == alter_zero::app::View::ToolOutput {
            return;
        }
        let width = self.term.screen().width;
        let jobs = self.transcript.warm_jobs(&self.app, width);
        worker.send(self.transcript.epoch(), jobs);
    }

    /// A history item's rows, back from the transcript worker: spliced onto
    /// the Ctrl+O cache when they are still the next ones it wants
    /// ([`ui::TranscriptCache::accept`]) — the loop bottom then hands the
    /// worker the item after the window.
    pub(crate) fn on_transcript_item(&mut self, done: ui::RenderedTranscriptItem) {
        self.transcript.accept(done);
    }

    /// Write the spinner tip walk's position back to the per-user
    /// `tips.json` when a turn's tip has moved it (`docs/screen/tips.md`), so the
    /// next session — in any directory — opens on the tip after the last one
    /// shown. An integer compare and no I/O whenever it hasn't; the write is
    /// a read-modify-write, so a switch another session flipped survives.
    fn sync_tip_cursor(&mut self) {
        let cursor = self.app.tip_cursor();
        if cursor == self.tips_saved {
            return;
        }
        if let Some(next) = cursor {
            config::update_tips_file(config::tips_json_path().as_deref(), |file| {
                file.next = next;
            });
        }
        self.tips_saved = cursor;
    }
}
