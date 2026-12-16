//! The inline `/plugins` page (`docs/extensions/plugins.md` *The `/plugins` page*):
//! codex's `/plugins` in this app's picker frame — a tab for every plugin,
//! one for the installed ones, one per added marketplace and one that adds a
//! marketplace, over a search line; a page per plugin; the field that adds
//! a marketplace from any source; a question before anything that cannot be
//! undone.
//!
//! The pure half holds the boundary-injected catalog
//! ([`crate::plugins::PluginCatalog`], the `/mcp` snapshot seam) and the
//! page state. Every operation is a typed [`PluginOp`] the boundary runs on
//! a worker — one at a time, since they all write one registry — and whose
//! answer comes back with a fresh catalog. The job is marked here, the
//! moment it is asked for, so the frame that took the key already says
//! what is happening; its answer is taken only while it is still the job
//! the page is waiting on (`/usage`'s rounds).
//!
//! **The page never moves under the user** (`docs/extensions/plugins.md` *No
//! flicker*): a job is said in the hint's own row, and only once it has run
//! [`PLUGINS_JOB_DELAY`] — a quick one says nothing — and what went right
//! is never said at all: the rows and pages show it. A failure is said
//! until the next key. A reopened page shows the catalog it kept while the
//! read runs behind it.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::plugins::{
    CatalogMarketplace, CatalogPlugin, InstalledRecord, MarketplaceRecord, MarketplaceSuggestion,
    PluginCatalog, PluginId, SUGGESTED_MARKETPLACES,
};
use crate::textarea::TextArea;

use super::keys::Keyboard;
use super::views::TOOL_VIEW_PAGE;
use super::{Action, App, Backtrack, wrap_step};

/// How long a job runs before the page says so — a toggle answers in a few
/// milliseconds, and a line shown for one frame is a flicker.
pub const PLUGINS_JOB_DELAY: Duration = Duration::from_millis(400);

/// One of the page's tabs, in strip order: every plugin, the installed
/// ones, each added marketplace (the catalog's order), the add tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginsTab {
    All,
    Installed,
    /// The added marketplace of this name.
    Marketplace(String),
    /// The field that adds a marketplace, over the official catalogs.
    Add,
}

/// One action a plugin's page offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginAction {
    Install,
    Enable,
    Disable,
    Update,
    Uninstall,
    Back,
}

impl PluginAction {
    /// The action row's label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Install => "Install",
            Self::Enable => "Enable in this directory",
            Self::Disable => "Disable in this directory",
            Self::Update => "Update",
            Self::Uninstall => "Uninstall",
            Self::Back => "Back to plugins",
        }
    }
}

/// The actions `plugin`'s state affords, in display order. One loaded in
/// place is always current: it has no update.
#[must_use]
pub fn plugin_actions(plugin: &CatalogPlugin) -> Vec<PluginAction> {
    use PluginAction as A;
    match &plugin.installed {
        None if plugin.unavailable.is_none() => vec![A::Install, A::Back],
        None => vec![A::Back],
        Some(state) => {
            let mut out = vec![if state.enabled { A::Disable } else { A::Enable }];
            if plugin.unavailable.is_none() && !state.in_place {
                out.push(A::Update);
            }
            out.push(A::Uninstall);
            out.push(A::Back);
            out
        }
    }
}

/// What a confirmation page asks about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginsConfirm {
    /// Uninstall a plugin — its data goes with it.
    Uninstall(PluginId),
    /// Remove a marketplace, uninstalling the plugins installed from it.
    RemoveMarketplace { name: String, plugins: Vec<String> },
}

/// Which page the menu shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginsPage {
    /// The tabbed list — the add tab included.
    List,
    /// One plugin's page.
    Plugin(PluginId),
    /// The field that adds a marketplace from any source.
    Add,
    /// A question before something that cannot be undone.
    Confirm(PluginsConfirm),
}

/// One operation the page asks the boundary to run
/// ([`Action::PluginOp`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginOp {
    /// Install a plugin — or update it, when it is installed.
    Install {
        id: PluginId,
        expected: Option<Arc<InstalledRecord>>,
        market: Arc<MarketplaceRecord>,
        found: bool,
    },
    Uninstall {
        id: PluginId,
        expected: Arc<InstalledRecord>,
    },
    /// Turn a plugin on or off in this directory.
    SetEnabled {
        id: PluginId,
        enabled: bool,
        expected: Arc<InstalledRecord>,
    },
    /// Add the marketplace this text names.
    AddMarketplace(String),
    UpdateMarketplace {
        name: String,
        expected: Arc<MarketplaceRecord>,
    },
    RemoveMarketplace {
        name: String,
        expected: Arc<MarketplaceRecord>,
        members: BTreeMap<String, Arc<InstalledRecord>>,
    },
}

impl PluginOp {
    /// The row and the detail page change the same displayed installation.
    fn toggle(plugin: &CatalogPlugin) -> Option<Self> {
        let state = plugin.installed.as_ref()?;
        Some(Self::SetEnabled {
            id: plugin.id.clone(),
            enabled: !state.enabled,
            expected: Arc::clone(&state.record),
        })
    }

    /// What the page says while it runs.
    #[must_use]
    pub fn label(&self, installed: bool) -> String {
        match self {
            Self::Install { id, .. } if installed => format!("Updating {}…", id.name),
            Self::Install { id, .. } => format!("Installing {}…", id.name),
            Self::Uninstall { id, .. } => format!("Uninstalling {}…", id.name),
            Self::SetEnabled {
                id, enabled: true, ..
            } => format!("Enabling {}…", id.name),
            Self::SetEnabled {
                id, enabled: false, ..
            } => format!("Disabling {}…", id.name),
            Self::AddMarketplace(source) => format!("Adding {source}…"),
            Self::UpdateMarketplace { name, .. } => format!("Updating {name}…"),
            Self::RemoveMarketplace { name, .. } => format!("Removing {name}…"),
        }
    }
}

/// The operation running now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginJob {
    pub op: PluginOp,
    /// Its round — what its answer must carry to be taken.
    pub round: u64,
    pub label: String,
}

/// What a finished operation reports.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PluginDone {
    /// What it did, for the toast an answer gets when the page it was asked
    /// from has closed — an open page shows it instead; empty for a quiet
    /// read.
    pub message: String,
    /// The marketplace an add added — what the page shows next.
    pub marketplace: Option<String>,
    /// A committed change left retired files to remove by hand.
    pub cleanup_warning: Option<String>,
}

/// One row of the add tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AddRow {
    /// The source typed into the field.
    Typed(String),
    /// An official catalog.
    Suggestion(&'static MarketplaceSuggestion),
    /// The row that opens the add page's field, for any other source — last
    /// while nothing is typed, where a typed source stands once something is.
    Other,
}

/// Follow an add only until the user moves on. The job can finish before
/// the first committed catalog is available, but its notice never waits.
#[derive(Debug, Clone)]
enum FollowAdd {
    WaitingForJob,
    WaitingForCatalog(String),
}

/// The open `/plugins` page.
#[derive(Debug, Clone)]
pub struct PluginsMenu {
    /// The catalog, read as the page opened and again after each job.
    pub catalog: PluginCatalog,
    pub tab: PluginsTab,
    pub page: PluginsPage,
    /// The highlighted row of the current page: a list row, or an action.
    pub selected: usize,
    /// The list row a plugin's page was opened from, to come back to.
    pub list_selected: usize,
    /// The search on a plugin tab; the source typed on the add tab.
    pub query: String,
    /// The add page's field.
    pub input: TextArea,
    /// The last failure or cleanup warning, said until the next key.
    pub error: Option<String>,
    /// The operation committed: `error` names files left to remove by hand.
    pub(crate) cleanup_incomplete: bool,
    /// The operation running now.
    pub job: Option<PluginJob>,
    follow_add: Option<FollowAdd>,
    /// How long it has run — injected per draw.
    pub job_elapsed: Duration,
    /// The wall clock in Unix seconds, injected per draw — what a
    /// marketplace's `updated 3h ago` is counted from; `0` until the first
    /// draw, which shows no age.
    pub now: i64,
    /// Whether the session loads plugins (`ALTER_ZERO_PLUGINS`).
    pub session_enabled: bool,
}

impl PluginsMenu {
    fn clear_error(&mut self) {
        self.error = None;
        self.cleanup_incomplete = false;
    }

    /// The tabs in strip order.
    #[must_use]
    pub fn tabs(&self) -> Vec<PluginsTab> {
        let mut tabs = vec![PluginsTab::All, PluginsTab::Installed];
        tabs.extend(
            self.catalog
                .marketplaces
                .iter()
                .map(|market| PluginsTab::Marketplace(market.name.clone())),
        );
        tabs.push(PluginsTab::Add);
        tabs
    }

    /// The tab `delta` steps from the current one, wrapping.
    fn stepped_tab(&self, delta: isize) -> PluginsTab {
        let tabs = self.tabs();
        let at = tabs.iter().position(|tab| *tab == self.tab).unwrap_or(0);
        tabs[wrap_step(at, tabs.len(), delta)].clone()
    }

    /// The plugins the current tab lists, matching the search — none on the
    /// add tab.
    #[must_use]
    pub fn plugin_rows(&self) -> Vec<&CatalogPlugin> {
        let query = self.query.to_lowercase();
        self.catalog
            .plugins
            .iter()
            .filter(|plugin| match &self.tab {
                PluginsTab::All => true,
                PluginsTab::Installed => plugin.installed.is_some(),
                PluginsTab::Marketplace(name) => plugin.id.marketplace == *name,
                PluginsTab::Add => false,
            })
            .filter(|plugin| query.is_empty() || matches_query(plugin, &query))
            .collect()
    }

    /// The add tab's rows: the typed source first, then the official
    /// catalogs — all of them on an empty field, else those it names — and,
    /// while nothing is typed, the row that opens a field for any other
    /// source, so the page itself says one can be added.
    #[must_use]
    pub fn add_rows(&self) -> Vec<AddRow> {
        let typed = self.query.trim();
        let query = typed.to_lowercase();
        let mut rows = Vec::new();
        if !typed.is_empty() && !SUGGESTED_MARKETPLACES.iter().any(|s| s.source == typed) {
            rows.push(AddRow::Typed(typed.to_string()));
        }
        rows.extend(
            SUGGESTED_MARKETPLACES
                .iter()
                .filter(|suggestion| {
                    query.is_empty()
                        || suggestion.source.contains(&query)
                        || suggestion.name.contains(&query)
                })
                .map(AddRow::Suggestion),
        );
        if typed.is_empty() {
            rows.push(AddRow::Other);
        }
        rows
    }

    /// How many rows the current tab shows.
    #[must_use]
    pub fn row_count(&self) -> usize {
        match self.tab {
            PluginsTab::Add => self.add_rows().len(),
            _ => self.plugin_rows().len(),
        }
    }

    /// The plugin of `id` in the catalog.
    #[must_use]
    pub fn plugin(&self, id: &PluginId) -> Option<&CatalogPlugin> {
        self.catalog.plugins.iter().find(|plugin| plugin.id == *id)
    }

    /// The marketplace `name` in the catalog.
    #[must_use]
    pub fn marketplace(&self, name: &str) -> Option<&CatalogMarketplace> {
        self.catalog
            .marketplaces
            .iter()
            .find(|market| market.name == name)
    }

    /// The marketplace whose tab is showing.
    #[must_use]
    pub fn current_marketplace(&self) -> Option<&CatalogMarketplace> {
        match &self.tab {
            PluginsTab::Marketplace(name) => self.marketplace(name),
            _ => None,
        }
    }

    /// Is the official catalog `suggestion` added?
    #[must_use]
    pub fn is_added(&self, suggestion: &MarketplaceSuggestion) -> bool {
        self.marketplace(suggestion.name).is_some()
    }

    /// The highlighted plugin of the list, when a plugin tab is showing one.
    #[must_use]
    pub fn highlighted_plugin(&self) -> Option<&CatalogPlugin> {
        if self.page != PluginsPage::List {
            return None;
        }
        self.plugin_rows().get(self.selected).copied()
    }

    /// Is a job running that has run long enough to be said?
    #[must_use]
    pub fn job_shown(&self) -> bool {
        self.job.is_some() && self.job_elapsed >= PLUGINS_JOB_DELAY
    }

    /// How many actions the current page offers.
    fn action_count(&self) -> usize {
        match &self.page {
            PluginsPage::Plugin(id) => self.plugin(id).map_or(1, |p| plugin_actions(p).len()),
            PluginsPage::Confirm(_) => 2,
            PluginsPage::List | PluginsPage::Add => 0,
        }
    }

    /// A sibling refresh and our own delayed job answer can both arrive
    /// while the user is navigating a different page or action.
    fn replace_catalog(&mut self, catalog: PluginCatalog) {
        let selected = self.highlighted_plugin().map(|row| row.id.clone());
        // As on `/mcp`, follow the action, not its index: Update can appear
        // or disappear just before Uninstall. Back is always the last row.
        if let PluginsPage::Plugin(id) = &self.page
            && let Some(next) = catalog.plugins.iter().find(|row| row.id == *id)
        {
            let chosen = self
                .plugin(id)
                .and_then(|row| plugin_actions(row).get(self.selected).copied());
            let actions = plugin_actions(next);
            self.selected = actions
                .iter()
                .position(|action| Some(*action) == chosen)
                .unwrap_or(actions.len() - 1);
        }
        self.catalog = catalog;
        // A sibling refresh before the answer must not consume the jump.
        // After it, use just the first fresh catalog: if another writer
        // removed the marketplace, reconcile_page falls back to All.
        if let Some(FollowAdd::WaitingForCatalog(name)) = &mut self.follow_add {
            let tab = PluginsTab::Marketplace(std::mem::take(name));
            self.follow_add = None;
            self.page = PluginsPage::List;
            self.input.clear();
            self.show_tab(tab);
            return;
        }
        // Never leave Enter on a removal whose contents may have changed.
        if matches!(self.page, PluginsPage::Confirm(_)) {
            self.page = PluginsPage::List;
            self.selected = self.list_selected;
        }
        if let Some(id) = selected
            && let Some(index) = self.plugin_rows().iter().position(|row| row.id == id)
        {
            self.selected = index;
        }
    }

    fn reconcile_page(&mut self) {
        // A tab or a page whose subject is gone comes back to the list.
        if !self.tabs().contains(&self.tab) {
            self.tab = PluginsTab::All;
            self.page = PluginsPage::List;
            self.selected = 0;
        }
        if let PluginsPage::Plugin(id) = &self.page
            && self.plugin(id).is_none()
        {
            self.page = PluginsPage::List;
            self.selected = self.list_selected;
        }
        self.clamp_selection();
    }

    /// Seat the highlight inside the current page's rows.
    fn clamp_selection(&mut self) {
        let len = match self.page {
            PluginsPage::List => self.row_count(),
            _ => self.action_count(),
        };
        self.selected = self.selected.min(len.saturating_sub(1));
    }

    /// Show `tab`, its search cleared and its first row highlighted.
    fn show_tab(&mut self, tab: PluginsTab) {
        self.tab = tab;
        self.query.clear();
        self.selected = 0;
    }
}

/// Does `plugin` match the lowercased `query` — by name, id, marketplace,
/// display name, description, category or keyword?
fn matches_query(plugin: &CatalogPlugin, query: &str) -> bool {
    let has = |text: &str| text.to_lowercase().contains(query);
    has(&plugin.id.key())
        || plugin.display_name.as_deref().is_some_and(has)
        || plugin.description.as_deref().is_some_and(has)
        || plugin.category.as_deref().is_some_and(has)
        || plugin.keywords.iter().any(|keyword| has(keyword))
}

impl App {
    /// Open the `/plugins` page on `catalog`, which the boundary has just
    /// read on the loop — so the first frame has its rows, at its own
    /// height, with nothing to push them in later. `session_enabled` is
    /// whether the session loads plugins.
    pub fn open_plugins_menu(&mut self, session_enabled: bool, catalog: PluginCatalog) {
        self.shortcuts_open = false;
        self.command_menu = None;
        self.file_search = None;
        self.skill_picker = None;
        self.backtrack = Backtrack::default();
        let tab = first_tab(&catalog);
        self.plugins_menu = Some(PluginsMenu {
            catalog,
            tab,
            page: PluginsPage::List,
            selected: 0,
            list_selected: 0,
            query: String::new(),
            input: TextArea::new(),
            error: None,
            cleanup_incomplete: false,
            job: None,
            follow_add: None,
            job_elapsed: Duration::ZERO,
            now: 0,
            session_enabled,
        });
    }

    /// Close the page, its catalog with it (the boundary cancels a job
    /// still running).
    pub fn close_plugins_menu(&mut self) {
        self.plugins_menu = None;
    }

    /// The plugin whose contents the page shows and the catalog left to be
    /// read ([`read_contents`](crate::plugins::read_contents)): the
    /// highlighted row of a plugin tab, or the plugin whose page is open.
    /// The boundary reads it before the frame that shows it.
    #[must_use]
    pub fn plugin_to_read(&self) -> Option<&CatalogPlugin> {
        let menu = self.plugins_menu.as_ref()?;
        let plugin = match &menu.page {
            PluginsPage::List if menu.tab != PluginsTab::Add => {
                menu.plugin_rows().get(menu.selected).copied()
            }
            PluginsPage::Plugin(id) => menu.plugin(id),
            _ => None,
        }?;
        plugin.unread().then_some(plugin)
    }

    /// `plugin` with what it adds read — the answer to
    /// [`plugin_to_read`](App::plugin_to_read) — in place of its row, while
    /// the catalog still lists it.
    pub fn supply_plugin_contents(&mut self, plugin: CatalogPlugin) {
        let Some(menu) = self.plugins_menu.as_mut() else {
            return;
        };
        if let Some(row) = menu
            .catalog
            .plugins
            .iter_mut()
            .find(|row| row.id == plugin.id)
        {
            *row = plugin;
        }
    }

    /// The page's two clocks, injected per draw: how long the running job
    /// has run, and the wall clock in Unix seconds.
    pub fn set_plugins_clock(&mut self, job_elapsed: Duration, now: i64) {
        if let Some(menu) = &mut self.plugins_menu {
            menu.job_elapsed = job_elapsed;
            menu.now = now;
        }
    }

    /// The round of the job running on the page, if one is.
    #[must_use]
    pub fn plugins_job_round(&self) -> Option<u64> {
        self.plugins_menu
            .as_ref()?
            .job
            .as_ref()
            .map(|job| job.round)
    }

    /// Ask for `op`: marked running here and handed to the boundary — or,
    /// while another job runs, refused with a toast saying which.
    fn start_plugin_op(&mut self, keyboard: Keyboard, op: PluginOp) -> Action {
        // Only project enablement is scoped to this chat's directory.
        // Authorize the operation, not a particular shortcut or page,
        // before reserving a round or changing the displayed state.
        if keyboard == Keyboard::Joined && !matches!(op, PluginOp::SetEnabled { .. }) {
            let notice = match op {
                PluginOp::Uninstall { .. } | PluginOp::RemoveMarketplace { .. } => {
                    "Confirm removal in the original terminal"
                }
                _ => "Make account-wide changes in the original terminal",
            };
            return Action::Toast(notice.into());
        }
        let installed = matches!(
            &op,
            PluginOp::Install {
                expected: Some(_),
                ..
            }
        );
        let Some(menu) = self.plugins_menu.as_mut() else {
            return Action::None;
        };
        if let Some(job) = &menu.job {
            return Action::Toast(format!("{} — wait for it, or Esc to cancel", job.label));
        }
        self.plugin_rounds += 1;
        let round = self.plugin_rounds;
        menu.clear_error();
        // Turning a plugin off answers on its row at once; the registry
        // write follows.
        if let PluginOp::SetEnabled { id, enabled, .. } = &op
            && let Some(plugin) = menu
                .catalog
                .plugins
                .iter_mut()
                .find(|plugin| plugin.id == *id)
            && let Some(state) = plugin.installed.as_mut()
        {
            state.enabled = *enabled;
        }
        menu.follow_add =
            matches!(op, PluginOp::AddMarketplace(_)).then_some(FollowAdd::WaitingForJob);
        menu.job = Some(PluginJob {
            label: op.label(installed),
            op: op.clone(),
            round,
        });
        menu.job_elapsed = Duration::ZERO;
        Action::PluginOp { op, round }
    }

    /// A sibling change or a deferred read, never another job answer.
    pub fn refresh_plugin_catalog(&mut self, catalog: PluginCatalog) {
        let Some(menu) = &mut self.plugins_menu else {
            return;
        };
        // A retry can read the same catalog many times while a package is
        // unavailable. Only a changed catalog invalidates a confirmation.
        if matches!(menu.page, PluginsPage::Confirm(_)) && menu.catalog == catalog {
            return;
        }
        menu.replace_catalog(catalog);
        menu.reconcile_page();
    }

    /// The answer to the job of `round`: the catalog the boundary read
    /// again as it landed (when it could) and what happened. Taken only
    /// while that job is still the page's; `false` for an answer that came
    /// too late.
    pub fn finish_plugin_job(
        &mut self,
        round: u64,
        catalog: Option<PluginCatalog>,
        outcome: &Result<PluginDone, String>,
    ) -> bool {
        let Some(menu) = self.plugins_menu.as_mut() else {
            return false;
        };
        if menu.job.take_if(|job| job.round == round).is_none() {
            return false;
        }
        let follow_add = menu.follow_add.take();
        match outcome {
            Err(error) => menu.error = Some(error.clone()),
            // What went right shows on the page itself — the row, the page's
            // state line, the new marketplace's tab — never in a line of its
            // own in the hint's seat.
            Ok(done) => {
                menu.error.clone_from(&done.cleanup_warning);
                menu.cleanup_incomplete = done.cleanup_warning.is_some();
                if let Some(FollowAdd::WaitingForJob) = follow_add {
                    menu.follow_add = done.marketplace.clone().map(FollowAdd::WaitingForCatalog);
                }
            }
        }
        if let Some(catalog) = catalog {
            menu.replace_catalog(catalog);
        }
        menu.reconcile_page();
        true
    }

    /// Keys while `/plugins` is open — routed first from
    /// [`on_key`](App::on_key). Ctrl+C closes, wherever the page is.
    pub(super) fn on_key_plugins(&mut self, key: KeyEvent, keyboard: Keyboard) -> Action {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if ctrl && key.code == KeyCode::Char('c') {
            self.close_plugins_menu();
            return Action::ClosePluginsMenu;
        }
        let Some(menu) = self.plugins_menu.as_mut() else {
            return Action::None;
        };
        // Esc stops a running job before it does anything else.
        if key.code == KeyCode::Esc && menu.job.is_some() {
            return Action::CancelPluginJob;
        }
        // A failure is said until the next key.
        menu.clear_error();
        // Only an actual move or edit supersedes an add, not a refused key.
        // Compare one key at a time so moving away and back counts too.
        let position = |menu: &PluginsMenu| {
            (
                menu.selected,
                menu.query.len(),
                menu.input.content_revision(),
                menu.input.cursor(),
            )
        };
        let page = menu.page.clone();
        let before = position(menu);
        let action = match &page {
            PluginsPage::List => self.on_key_plugins_list(key, keyboard),
            PluginsPage::Plugin(id) => self.on_key_plugin_page(key, id, keyboard),
            PluginsPage::Add => self.on_key_plugins_add(key, keyboard),
            PluginsPage::Confirm(confirm) => self.on_key_plugins_confirm(key, confirm, keyboard),
        };
        if let Some(menu) = &mut self.plugins_menu
            && menu.follow_add.is_some()
            && (menu.tab != PluginsTab::Add || menu.page != page || position(menu) != before)
        {
            menu.follow_add = None;
        }
        action
    }

    fn on_key_plugins_list(&mut self, key: KeyEvent, keyboard: Keyboard) -> Action {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let plain = !key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        let Some(menu) = self.plugins_menu.as_mut() else {
            return Action::None;
        };
        let len = menu.row_count();
        let last = len.saturating_sub(1);
        let adding = menu.tab == PluginsTab::Add;
        match key.code {
            KeyCode::Esc => {
                if menu.query.is_empty() {
                    self.close_plugins_menu();
                    return Action::ClosePluginsMenu;
                }
                menu.query.clear();
                menu.selected = 0;
            }
            KeyCode::Left | KeyCode::BackTab => {
                let tab = menu.stepped_tab(-1);
                menu.show_tab(tab);
            }
            KeyCode::Right | KeyCode::Tab => {
                let tab = menu.stepped_tab(1);
                menu.show_tab(tab);
            }
            KeyCode::Up => menu.selected = wrap_step(menu.selected, len, -1),
            KeyCode::Down => menu.selected = wrap_step(menu.selected, len, 1),
            KeyCode::PageUp => menu.selected = menu.selected.saturating_sub(TOOL_VIEW_PAGE),
            KeyCode::PageDown => menu.selected = (menu.selected + TOOL_VIEW_PAGE).min(last),
            KeyCode::Home => menu.selected = 0,
            KeyCode::End => menu.selected = last,
            KeyCode::Char('u') if ctrl && adding => {
                menu.query.clear();
                menu.selected = 0;
            }
            KeyCode::Char('u') if ctrl => return self.update_current_marketplace(keyboard),
            KeyCode::Char('r') if ctrl => return self.ask_to_remove_current_marketplace(),
            KeyCode::Enter if adding => return self.add_highlighted_marketplace(keyboard),
            KeyCode::Enter => {
                menu.list_selected = menu.selected;
                if let Some(id) = menu.highlighted_plugin().map(|plugin| plugin.id.clone()) {
                    menu.page = PluginsPage::Plugin(id);
                    menu.selected = 0;
                }
            }
            KeyCode::Char(' ') if !adding => {
                if let Some(op) = menu.highlighted_plugin().and_then(PluginOp::toggle) {
                    return self.start_plugin_op(keyboard, op);
                }
            }
            KeyCode::Backspace => {
                menu.query.pop();
                menu.selected = 0;
            }
            KeyCode::Char(c) if plain => {
                menu.query.push(c);
                menu.selected = 0;
            }
            _ => {}
        }
        Action::None
    }

    /// Ctrl+U on a marketplace's tab: fetch it again — a directory is read
    /// in place and is always current.
    fn update_current_marketplace(&mut self, keyboard: Keyboard) -> Action {
        let Some(market) = self
            .plugins_menu
            .as_ref()
            .and_then(PluginsMenu::current_marketplace)
        else {
            return Action::None;
        };
        if !market.git {
            return Action::Toast(format!(
                "{} is a directory — it is always current",
                market.name
            ));
        }
        let op = PluginOp::UpdateMarketplace {
            name: market.name.clone(),
            expected: Arc::clone(&market.record),
        };
        self.start_plugin_op(keyboard, op)
    }

    /// Ctrl+R on a marketplace's tab: ask before removing it, naming what
    /// it uninstalls — or, for one found and never added
    /// (`docs/config/agents-dir.md`), say there is nothing to remove.
    fn ask_to_remove_current_marketplace(&mut self) -> Action {
        let Some(menu) = self.plugins_menu.as_mut() else {
            return Action::None;
        };
        let Some(market) = menu.current_marketplace() else {
            return Action::None;
        };
        if let Some(found_in) = market.found {
            return Action::Toast(format!(
                "Found {}, not added — there is nothing to remove",
                found_in.phrase()
            ));
        }
        let name = market.name.clone();
        let plugins = menu
            .catalog
            .plugins
            .iter()
            .filter(|plugin| plugin.installed.is_some() && plugin.id.marketplace == name)
            .map(|plugin| plugin.id.name.clone())
            .collect();
        menu.list_selected = menu.selected;
        menu.page = PluginsPage::Confirm(PluginsConfirm::RemoveMarketplace { name, plugins });
        // The question highlights the answer the user just chose: Enter
        // confirms it.
        menu.selected = 0;
        Action::None
    }

    /// Enter on the add tab: add the highlighted source — or, for an
    /// official catalog already added, show its tab; on the row for any
    /// other source, the field that takes one.
    fn add_highlighted_marketplace(&mut self, keyboard: Keyboard) -> Action {
        let Some(menu) = self.plugins_menu.as_mut() else {
            return Action::None;
        };
        match menu.add_rows().get(menu.selected).cloned() {
            Some(AddRow::Typed(source)) => {
                self.start_plugin_op(keyboard, PluginOp::AddMarketplace(source))
            }
            Some(AddRow::Suggestion(suggestion)) if menu.is_added(suggestion) => {
                menu.show_tab(PluginsTab::Marketplace(suggestion.name.to_string()));
                Action::None
            }
            Some(AddRow::Suggestion(suggestion)) => self.start_plugin_op(
                keyboard,
                PluginOp::AddMarketplace(suggestion.source.to_string()),
            ),
            Some(AddRow::Other) => {
                menu.list_selected = menu.selected;
                menu.input.clear();
                menu.page = PluginsPage::Add;
                Action::None
            }
            None => Action::None,
        }
    }

    /// Back from a page to the list — on the row of the plugin it was
    /// about, wherever an answer since moved it (an install sorts a plugin
    /// in with the installed ones), or the add tab's row the field was
    /// opened from; else on the row the page was opened from.
    fn plugins_back_to_list(&mut self) {
        if let Some(menu) = self.plugins_menu.as_mut() {
            let subject = match &menu.page {
                PluginsPage::Plugin(id) => menu
                    .plugin_rows()
                    .iter()
                    .position(|plugin| plugin.id == *id),
                PluginsPage::Add => menu.add_rows().iter().position(|row| *row == AddRow::Other),
                _ => None,
            };
            menu.page = PluginsPage::List;
            let len = menu.row_count();
            menu.selected = subject
                .unwrap_or(menu.list_selected)
                .min(len.saturating_sub(1));
        }
    }

    /// The highlighted action of a detail page: Enter's, or a digit's.
    fn chosen_action(&mut self, key: KeyEvent, count: usize) -> Option<usize> {
        let menu = self.plugins_menu.as_mut()?;
        match key.code {
            KeyCode::Up => menu.selected = wrap_step(menu.selected, count, -1),
            KeyCode::Down => menu.selected = wrap_step(menu.selected, count, 1),
            KeyCode::Home => menu.selected = 0,
            KeyCode::End => menu.selected = count.saturating_sub(1),
            KeyCode::Enter => return Some(menu.selected),
            KeyCode::Char(c @ '1'..='9') => {
                let index = (c as usize) - ('1' as usize);
                if index < count {
                    return Some(index);
                }
            }
            _ => {}
        }
        None
    }

    fn on_key_plugin_page(&mut self, key: KeyEvent, id: &PluginId, keyboard: Keyboard) -> Action {
        if matches!(key.code, KeyCode::Esc | KeyCode::Backspace) {
            self.plugins_back_to_list();
            return Action::None;
        }
        let Some(plugin) = self
            .plugins_menu
            .as_ref()
            .and_then(|menu| menu.plugin(id))
            .cloned()
        else {
            self.plugins_back_to_list();
            return Action::None;
        };
        let actions = plugin_actions(&plugin);
        let Some(index) = self.chosen_action(key, actions.len()) else {
            return Action::None;
        };
        let op = match actions[index] {
            PluginAction::Install | PluginAction::Update => {
                let Some(market) = self
                    .plugins_menu
                    .as_ref()
                    .and_then(|menu| menu.marketplace(&id.marketplace))
                else {
                    return Action::None;
                };
                PluginOp::Install {
                    id: id.clone(),
                    expected: plugin
                        .installed
                        .as_ref()
                        .map(|state| Arc::clone(&state.record)),
                    market: Arc::clone(&market.record),
                    found: market.found.is_some(),
                }
            }
            PluginAction::Enable | PluginAction::Disable => {
                let Some(toggle) = PluginOp::toggle(&plugin) else {
                    return Action::None;
                };
                toggle
            }
            // The question highlights the answer the user just chose: Enter
            // confirms it.
            PluginAction::Uninstall => {
                if let Some(menu) = self.plugins_menu.as_mut() {
                    menu.page = PluginsPage::Confirm(PluginsConfirm::Uninstall(id.clone()));
                    menu.selected = 0;
                }
                return Action::None;
            }
            PluginAction::Back => {
                self.plugins_back_to_list();
                return Action::None;
            }
        };
        let action = self.start_plugin_op(keyboard, op);
        // An accepted digit picks its row. A refused digit must not move
        // the selection waiting under the original keyboard's Enter.
        if matches!(action, Action::PluginOp { .. })
            && let Some(menu) = self.plugins_menu.as_mut()
        {
            menu.selected = index;
        }
        action
    }

    fn on_key_plugins_confirm(
        &mut self,
        key: KeyEvent,
        confirm: &PluginsConfirm,
        keyboard: Keyboard,
    ) -> Action {
        let back = |app: &mut Self| {
            if let Some(menu) = app.plugins_menu.as_mut() {
                match confirm {
                    PluginsConfirm::Uninstall(id) => {
                        menu.page = PluginsPage::Plugin(id.clone());
                        menu.selected = 0;
                    }
                    PluginsConfirm::RemoveMarketplace { .. } => {
                        menu.page = PluginsPage::List;
                        menu.selected = menu.list_selected;
                        menu.clamp_selection();
                    }
                }
            }
        };
        if matches!(key.code, KeyCode::Esc | KeyCode::Backspace) {
            back(self);
            return Action::None;
        }
        match self.chosen_action(key, 2) {
            Some(0) => {
                // Every catalog replacement closes the confirmation. Snapshot
                // only what this one covers before handing it to a worker.
                let Some(menu) = self.plugins_menu.as_ref() else {
                    return Action::None;
                };
                let op = match confirm {
                    PluginsConfirm::Uninstall(id) => {
                        let Some(state) = menu.plugin(id).and_then(|p| p.installed.as_ref()) else {
                            return Action::None;
                        };
                        PluginOp::Uninstall {
                            id: id.clone(),
                            expected: Arc::clone(&state.record),
                        }
                    }
                    PluginsConfirm::RemoveMarketplace { name, .. } => {
                        let Some(market) = menu.marketplace(name) else {
                            return Action::None;
                        };
                        let members = menu
                            .catalog
                            .plugins
                            .iter()
                            .filter(|plugin| plugin.id.marketplace == *name)
                            .filter_map(|plugin| {
                                Some((
                                    plugin.id.key(),
                                    Arc::clone(&plugin.installed.as_ref()?.record),
                                ))
                            })
                            .collect();
                        PluginOp::RemoveMarketplace {
                            name: name.clone(),
                            expected: Arc::clone(&market.record),
                            members,
                        }
                    }
                };
                let action = self.start_plugin_op(keyboard, op);
                if matches!(action, Action::PluginOp { .. }) {
                    back(self);
                }
                action
            }
            Some(_) => {
                back(self);
                Action::None
            }
            None => Action::None,
        }
    }

    /// Keys on the add page: its field edits like the composer's line, Enter
    /// adds what it holds, Esc goes back to the row it was opened from.
    fn on_key_plugins_add(&mut self, key: KeyEvent, keyboard: Keyboard) -> Action {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let plain = !key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        let Some(menu) = self.plugins_menu.as_mut() else {
            return Action::None;
        };
        match key.code {
            KeyCode::Esc => self.plugins_back_to_list(),
            KeyCode::Enter => {
                let source = menu.input.text().trim().to_string();
                if !source.is_empty() {
                    return self.start_plugin_op(keyboard, PluginOp::AddMarketplace(source));
                }
            }
            KeyCode::Char('u') if ctrl => menu.input.clear(),
            KeyCode::Char(c) if plain => menu.input.insert_char(c),
            KeyCode::Backspace => menu.input.delete_backward(),
            KeyCode::Delete => menu.input.delete_forward(),
            KeyCode::Left => menu.input.move_left(),
            KeyCode::Right => menu.input.move_right(),
            KeyCode::Home => menu.input.move_home(),
            KeyCode::End => menu.input.move_end(),
            _ => {}
        }
        Action::None
    }

    /// A bracketed paste while `/plugins` is open: into the add tab's field
    /// or the add page's — a marketplace URL is what gets pasted — or a
    /// plugin tab's search; never the composer underneath.
    pub fn paste_into_plugins(&mut self, pasted: &str) {
        let Some(menu) = self.plugins_menu.as_mut() else {
            return;
        };
        let text: String = pasted.replace(['\n', '\r'], " ");
        let text = text.trim();
        menu.clear_error();
        menu.follow_add = None;
        match menu.page {
            PluginsPage::Add => menu.input.insert_str(text),
            PluginsPage::List => {
                menu.query.push_str(text);
                menu.selected = 0;
            }
            _ => {}
        }
    }
}

/// The tab a page opens on: what is installed; else everything there is;
/// else where a marketplace is added.
fn first_tab(catalog: &PluginCatalog) -> PluginsTab {
    if catalog.installed_count() > 0 {
        PluginsTab::Installed
    } else if catalog.plugins.is_empty() {
        PluginsTab::Add
    } else {
        PluginsTab::All
    }
}
