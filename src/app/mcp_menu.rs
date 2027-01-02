//! The `/mcp` manager (`docs/extensions/mcp.md`) — the sixth composer-replacing inline
//! picker, and deliberately the hooks-menu twin: no text entry (except the
//! auth page's `URL >` field and its client form), ↑/↓/digits/Enter/Esc, a
//! page walk servers → server detail → a list of what it offers → one of
//! them (its tools, resources, prompts and skills, [`McpOffer`]), plus the
//! OAuth page.
//!
//! The pure core holds the boundary-injected snapshot
//! ([`crate::mcp::McpServerSnapshot`] — the `open_skills_menu` seam) and the
//! page/selection state; every operation dispatches a typed
//! [`McpOp`](crate::app::Action) the boundary applies against the live
//! [`crate::llm::mcp::McpManager`], whose events re-inject a fresh snapshot,
//! so the menu is always looking at live state.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::mcp::{
    McpAuthState, McpClientRequest, McpClientSource, McpEntryClient, McpServerSnapshot,
    McpServerStatus,
};
use crate::secrets::SecretValue;
use crate::textarea::TextArea;

use super::{Action, App, McpOp, wrap_step};

/// Which page the menu shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum McpPage {
    /// The grouped server list.
    List,
    /// One server's facts + actions.
    Server,
    /// What a server offers of one kind.
    Listing(McpOffer),
    /// One entry's full story, by its place in that list.
    Detail(McpOffer, usize),
    /// The OAuth flow: the authorize URL + the `URL >` paste fallback.
    Auth,
}

/// The kinds of thing a server offers, in the order the server page counts
/// them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpOffer {
    Tools,
    /// What it has to read, the templates of more after them
    /// (`docs/extensions/mcp-resources.md`).
    Resources,
    /// Its commands (`docs/extensions/mcp-prompts.md`).
    Prompts,
    /// `docs/extensions/mcp-skills.md`.
    Skills,
}

impl McpOffer {
    pub const ALL: [Self; 4] = [Self::Tools, Self::Resources, Self::Prompts, Self::Skills];

    /// How many rows `server` has of them on their page.
    #[must_use]
    pub fn count(self, server: &McpServerSnapshot) -> usize {
        match self {
            Self::Tools => server.tools.len(),
            Self::Resources => server.resources.len() + server.templates.len(),
            Self::Prompts => server.prompts.len(),
            Self::Skills => server.skills.len(),
        }
    }
}

/// One action a server-detail page offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpServerAction {
    View(McpOffer),
    Authenticate,
    Reauthenticate,
    ClearAuth,
    /// Change the OAuth client in effect — one entered here, or the entry's
    /// own.
    ChangeClient,
    /// Forget the client entered here, and the login it was granted.
    ForgetClient,
    Reconnect,
    Disable,
    Enable,
}

impl McpServerAction {
    /// The option row's label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::View(McpOffer::Tools) => "View tools",
            Self::View(McpOffer::Resources) => "View resources",
            Self::View(McpOffer::Prompts) => "View prompts",
            Self::View(McpOffer::Skills) => "View skills",
            Self::Authenticate => "Authenticate",
            Self::Reauthenticate => "Re-authenticate",
            Self::ClearAuth => "Clear authentication",
            Self::ChangeClient => "Change OAuth client",
            Self::ForgetClient => "Forget OAuth client",
            Self::Reconnect => "Reconnect",
            Self::Disable => "Disable",
            Self::Enable => "Enable",
        }
    }
}

/// The actions a server's state affords, in display order — the reference's
/// menus (`docs/extensions/mcp.md`).
#[must_use]
pub fn server_actions(server: &McpServerSnapshot) -> Vec<McpServerAction> {
    use McpServerAction as A;
    // The OAuth client a sign-in presents (`docs/extensions/mcp.md` *Pre-registered
    // clients*), one row under the sign-in itself wherever a sign-in can be
    // made and a client is in effect: changed — entered here, or the entry's
    // own, whose shipped client a project's or a plugin's file would
    // otherwise hold for good — and forgotten only where it was entered
    // here; an entry's own is its file's to remove. With none in effect
    // there is no row: Authenticate asks for a client itself when the
    // provider needs one.
    let client_actions = |out: &mut Vec<A>| {
        if let Some((_, source)) = server.oauth_client() {
            out.push(A::ChangeClient);
            if source == McpClientSource::Entered {
                out.push(A::ForgetClient);
            }
        }
    };
    // What the auth row affords: a stored grant can be re-run and cleared, a
    // server that never issued one can only be logged into, and a written-in
    // header or a public server affords neither — there is nothing stored to
    // re-run (`docs/extensions/mcp.md`) — and no client to change.
    let auth_actions = |out: &mut Vec<A>| match server.auth {
        Some(McpAuthState::Authenticated | McpAuthState::Expired) => {
            out.push(A::Reauthenticate);
            out.push(A::ClearAuth);
            client_actions(out);
        }
        Some(McpAuthState::NotAuthenticated) => {
            out.push(A::Authenticate);
            client_actions(out);
        }
        Some(McpAuthState::Header | McpAuthState::NotRequired) | None => {}
    };
    match &server.status {
        McpServerStatus::Disabled => vec![A::Enable],
        McpServerStatus::NeedsAuth => {
            let mut out = Vec::new();
            out.push(A::Authenticate);
            // A grant the server is refusing must be removable from the page
            // that reports it — it used to be unclearable from here, so a
            // dead login could only be deleted by editing the store by hand.
            if server.auth.is_some_and(McpAuthState::has_grant) {
                out.push(A::ClearAuth);
            }
            client_actions(&mut out);
            out.push(A::Disable);
            out
        }
        McpServerStatus::Failed(_) => {
            let mut out = Vec::new();
            auth_actions(&mut out);
            out.push(A::Reconnect);
            out.push(A::Disable);
            out
        }
        McpServerStatus::Connected => {
            let mut out: Vec<A> = McpOffer::ALL
                .into_iter()
                .filter(|offer| offer.count(server) > 0)
                .map(A::View)
                .collect();
            auth_actions(&mut out);
            out.push(A::Reconnect);
            out.push(A::Disable);
            out
        }
        // Reconnect first: the page a Reconnect or an Enable lands on, so
        // a second Enter on it restarts the attempt rather than disabling.
        McpServerStatus::Pending => vec![A::Reconnect, A::Disable],
        // A project server waiting for the startup review has no actions
        // here: the review on screen is where it is answered
        // (`docs/config/config-review.md`).
        McpServerStatus::AwaitingReview => Vec::new(),
        // MCP is off for the session (`/settings`): nothing connects, so
        // the one decision left is the server's own switch — whether it
        // runs once MCP is back on (`docs/extensions/mcp.md`).
        McpServerStatus::Off => vec![A::Disable],
    }
}

/// One entry's page has nothing to act on: Esc goes back to its `row` in the
/// list it was opened from.
fn on_key_mcp_detail(menu: &mut McpMenu, key: KeyEvent, offer: McpOffer, row: usize) -> Action {
    if matches!(key.code, KeyCode::Esc | KeyCode::Backspace) {
        menu.page = McpPage::Listing(offer);
        menu.selected = row;
    }
    Action::None
}

/// The auth page's live state.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct McpAuthView {
    /// The authorize URL, once the flow's discovery produced it.
    pub url: Option<String>,
    /// The `URL >` paste-fallback field.
    pub input: String,
    /// Set once the pasted URL was submitted — the field greys out while the
    /// exchange runs.
    pub submitted: bool,
    /// Why the flow turned the last paste away — shown under the field until
    /// the URL is edited.
    pub error: Option<String>,
    /// The client form, while the sign-in waits on the user for an OAuth
    /// client (`docs/extensions/mcp.md` *Pre-registered clients*) — the page is the
    /// form instead of the URL and its field.
    pub client: Option<McpClientForm>,
    /// Why the sign-in failed, shown whole in place of everything else on
    /// the page — the `/login` device page's rule: an explanation is never
    /// closed away with the page it explains, and the toast row it used to
    /// be was cut at the width.
    pub failed: Option<String>,
    /// The page was opened to change the client (`Change OAuth client`), and
    /// the server's authorization server is being looked up for the form:
    /// nothing is signed in to, so there is nothing to type into yet. It
    /// stays set on a failed page, so Enter repeats the lookup.
    pub lookup: bool,
}

/// The client form's fields, in the order they sit on the page.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum McpClientField {
    /// The port the redirect URI names.
    Port,
    #[default]
    ClientId,
    Secret,
}

/// The auth page's client form: the authorization server registers no
/// client for this app — or turned the user's own away — so the user enters
/// one they created with the provider, the spec's "prompt the user to enter
/// the client information". The secret is held redacted
/// ([`SecretValue`]) and drawn only as a mask.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct McpClientForm {
    /// The authorization server the client is created with, as its issuer
    /// names itself; empty when no sign-in has seen the server yet.
    pub issuer: String,
    /// The server entry's own client id, when only its secret is asked for:
    /// shown, never a field.
    pub fixed_client_id: Option<String>,
    /// The documentation link the server's metadata gives — what it says
    /// about itself, shown as its own link.
    pub documentation: Option<String>,
    /// The redirect URI that entry names for its client (`callbackUrl`),
    /// shown in place of the one the port makes.
    pub fixed_redirect_uri: Option<String>,
    /// The client id as typed, edited at its caret.
    pub client_id: TextArea,
    pub secret: SecretValue,
    /// The callback port as typed, edited at its caret — the redirect URI on
    /// the page follows it. Empty for an entry's own client whose sign-in
    /// takes any free port.
    pub port: TextArea,
    /// The client a secret is already kept for — the one the form opened
    /// over: while the id typed is still that one, an empty secret field
    /// keeps it.
    pub kept_secret_for: Option<String>,
    /// The server entry's own client, on a form whose id can change: typed
    /// back as its id on its exact port, the form describes that client
    /// ([`describes_entry_client`](Self::describes_entry_client)).
    pub entry: Option<McpEntryClient>,
    /// The field taking keys.
    pub field: McpClientField,
    /// Why the form is back — the authorization server turned the client
    /// away, its port was taken — in the sign-in's own words.
    pub reason: Option<String>,
    /// What stopped the last submit, until the next edit.
    pub error: Option<String>,
}

impl McpClientForm {
    /// The form a request opens: the id and port it already knows filled
    /// in, the caret on the first field still to give.
    fn over(request: &McpClientRequest) -> Self {
        let known = request.client_id.clone().unwrap_or_default();
        // An id is only fixed when there is one: a form must never open
        // with no field its caret can reach.
        let fixed = request.fixed_id && !known.is_empty();
        Self {
            issuer: request.issuer.clone(),
            fixed_client_id: fixed.then(|| known.clone()),
            fixed_redirect_uri: request.redirect_uri.clone().filter(|_| fixed),
            documentation: request.documentation.clone(),
            field: if known.is_empty() {
                McpClientField::ClientId
            } else {
                McpClientField::Secret
            },
            kept_secret_for: (request.has_secret && !known.is_empty()).then(|| known.clone()),
            entry: request.entry.clone().filter(|_| !fixed),
            client_id: TextArea::from_text(if fixed { "" } else { &known }),
            secret: SecretValue::default(),
            port: TextArea::from_text(
                &request
                    .callback_port
                    .map(|port| port.to_string())
                    .unwrap_or_default(),
            ),
            reason: request.reason.clone(),
            error: None,
        }
    }

    /// The id the form names — the entry's own, on a form that asks only
    /// for its secret — as typed, trimmed.
    fn typed_id(&self) -> &str {
        self.fixed_client_id
            .as_deref()
            .unwrap_or_else(|| self.client_id.text().trim())
    }

    /// The port field read: empty is no port, digits a port from 1 to
    /// 65535, anything else neither (`Err`).
    fn port_value(&self) -> Result<Option<u16>, ()> {
        let text = self.port.text().trim();
        if text.is_empty() {
            return Ok(None);
        }
        text.parse::<u16>()
            .ok()
            .filter(|port| *port != 0)
            .map(Some)
            .ok_or(())
    }

    /// Does the form, as typed, describe the server entry's own client — its
    /// id on its exact port, both ports empty counting as one? Then the
    /// sign-in after it sends that entry's own redirect URI, and a submit
    /// keeps at most a secret for that client.
    #[must_use]
    pub fn describes_entry_client(&self) -> bool {
        self.entry.as_ref().is_some_and(|entry| {
            self.client_id.text().trim() == entry.client_id && self.port_value() == Ok(entry.port)
        })
    }

    /// Would an empty secret field keep a secret already kept — what the
    /// field calls `unchanged`? On the entry's own client, whether one is in
    /// effect for it; on another, only while the id typed is the one the
    /// form opened over with a kept secret — another id's is not its.
    #[must_use]
    pub fn keeps_secret(&self) -> bool {
        if self.describes_entry_client() {
            return self.entry.as_ref().is_some_and(|entry| entry.has_secret);
        }
        self.kept_secret_for.as_deref() == Some(self.typed_id())
    }

    /// The fields the caret visits, in page order — the secret alone when
    /// the entry names the client (and with it the port).
    fn fields(&self) -> &'static [McpClientField] {
        if self.fixed_client_id.is_some() {
            &[McpClientField::Secret]
        } else {
            &[
                McpClientField::Port,
                McpClientField::ClientId,
                McpClientField::Secret,
            ]
        }
    }

    /// Move the caret `step` fields on, wrapping.
    fn step(&mut self, step: isize) {
        let fields = self.fields();
        let at = fields.iter().position(|f| *f == self.field).unwrap_or(0);
        self.field = fields[wrap_step(at, fields.len(), step)];
    }

    /// Type `c` into the focused field at its caret: the port takes digits,
    /// five at most; the id and the secret any character but a control one,
    /// to their limits — the secret at its end, having no caret to move.
    fn type_char(&mut self, c: char) {
        match self.field {
            McpClientField::Port => {
                if c.is_ascii_digit() && self.port.text().len() < PORT_DIGITS {
                    self.port.insert_char(c);
                }
            }
            McpClientField::ClientId => {
                if !c.is_control() && self.client_id.text().chars().count() < CLIENT_ID_MAX_CHARS {
                    self.client_id.insert_char(c);
                }
            }
            McpClientField::Secret => {
                if !c.is_control() && self.secret.char_count() < CLIENT_SECRET_MAX_CHARS {
                    self.secret.push(c);
                }
            }
        }
        self.error = None;
    }

    /// Paste `text` into the focused field: its control characters dropped
    /// and its ends trimmed — a console's copy button brings a line break
    /// along — then at the id's caret, at the secret's end, each to its
    /// limit; and a port's digits replace the field's value, since a pasted
    /// port is the whole port (a form opened on one would otherwise run the
    /// two together).
    fn paste(&mut self, text: &str) {
        let line: String = text.chars().filter(|c| !c.is_control()).collect();
        let line = line.trim();
        match self.field {
            McpClientField::Port => {
                let digits: String = line
                    .chars()
                    .filter(char::is_ascii_digit)
                    .take(PORT_DIGITS)
                    .collect();
                if !digits.is_empty() {
                    self.port = TextArea::from_text(&digits);
                }
            }
            McpClientField::ClientId => {
                let room =
                    CLIENT_ID_MAX_CHARS.saturating_sub(self.client_id.text().chars().count());
                self.client_id
                    .insert_str(&line.chars().take(room).collect::<String>());
            }
            McpClientField::Secret => {
                let room = CLIENT_SECRET_MAX_CHARS.saturating_sub(self.secret.char_count());
                self.secret
                    .push_str(&line.chars().take(room).collect::<String>());
            }
        }
        self.error = None;
    }

    /// The focused field's editor — `None` on the secret, which has no caret
    /// to move: a mask has nothing to move through.
    fn focused_text(&mut self) -> Option<&mut TextArea> {
        match self.field {
            McpClientField::Port => Some(&mut self.port),
            McpClientField::ClientId => Some(&mut self.client_id),
            McpClientField::Secret => None,
        }
    }

    fn backspace(&mut self) {
        match self.focused_text() {
            Some(text) => text.delete_backward(),
            None => {
                self.secret.pop();
            }
        }
        self.error = None;
    }

    /// Delete: the character under the caret, in the id or the port.
    fn delete_forward(&mut self) {
        if let Some(text) = self.focused_text() {
            text.delete_forward();
            self.error = None;
        }
    }

    fn clear_focused(&mut self) {
        match self.focused_text() {
            Some(text) => text.clear(),
            None => self.secret.clear(),
        }
        self.error = None;
    }

    /// The port the form names, when what is typed is one.
    #[must_use]
    pub fn callback_port(&self) -> Option<u16> {
        self.port
            .text()
            .parse::<u16>()
            .ok()
            .filter(|port| *port != 0)
    }

    /// The redirect URI the sign-in will send — what a provider that matches
    /// redirect URIs exactly must have registered: the entry's own, while
    /// the form describes the entry's own client; else the one for the port
    /// typed. `None` while the port is no port, or the sign-in takes any.
    #[must_use]
    pub fn redirect_uri(&self) -> Option<String> {
        if self.fixed_client_id.is_some() {
            return self
                .fixed_redirect_uri
                .clone()
                .or_else(|| self.callback_port().map(crate::mcp::oauth_redirect_uri));
        }
        if self.describes_entry_client() {
            return self
                .entry
                .as_ref()
                .and_then(|entry| entry.redirect_uri.clone());
        }
        self.callback_port().map(crate::mcp::oauth_redirect_uri)
    }

    /// Does the page show a redirect URI row? Always for a client entered
    /// here — saying so while the port is no port — and for the entry's own
    /// only where it has an address: one that takes any free port has none.
    #[must_use]
    pub fn shows_redirect(&self) -> bool {
        if self.fixed_client_id.is_some() || self.describes_entry_client() {
            return self.redirect_uri().is_some();
        }
        true
    }

    /// The client the form holds, checked — or the field at fault and what
    /// to say about it.
    fn checked(&self) -> Result<EnteredClient, (McpClientField, &'static str)> {
        let secret = self.secret.expose().trim();
        let client_secret = (!secret.is_empty()).then(|| SecretValue::new(secret));
        let keep_secret = client_secret.is_none() && self.keeps_secret();
        if let Some(client_id) = &self.fixed_client_id {
            if client_secret.is_none() && !keep_secret {
                return Err((McpClientField::Secret, CLIENT_SECRET_MISSING));
            }
            return Ok(EnteredClient {
                client_id: client_id.clone(),
                client_secret,
                keep_secret,
                callback_port: self.callback_port(),
            });
        }
        let client_id = self.client_id.text().trim();
        if client_id.is_empty() {
            return Err((McpClientField::ClientId, CLIENT_ID_MISSING));
        }
        if client_id.contains(char::is_whitespace) {
            return Err((McpClientField::ClientId, CLIENT_ID_SPACES));
        }
        // The entry's own client on its own port — none, for one that
        // takes any; any other client on the port typed.
        let callback_port = match &self.entry {
            Some(entry) if self.describes_entry_client() => entry.port,
            _ => Some(
                self.callback_port()
                    .ok_or((McpClientField::Port, CLIENT_PORT_INVALID))?,
            ),
        };
        Ok(EnteredClient {
            client_id: client_id.to_string(),
            client_secret,
            keep_secret,
            callback_port,
        })
    }
}

/// What a checked form submits.
struct EnteredClient {
    client_id: String,
    client_secret: Option<SecretValue>,
    keep_secret: bool,
    callback_port: Option<u16>,
}

/// The most digits a port has.
const PORT_DIGITS: usize = 5;

/// The most characters a client id takes: real ones run to some seventy.
const CLIENT_ID_MAX_CHARS: usize = 512;

/// The most characters a client secret takes.
const CLIENT_SECRET_MAX_CHARS: usize = 4096;

/// What stops a submit, in the form's own words.
const CLIENT_ID_MISSING: &str = "Enter the client ID the provider gave the client.";
const CLIENT_ID_SPACES: &str = "A client ID has no spaces in it.";
const CLIENT_PORT_INVALID: &str = "The callback port is a number from 1 to 65535.";
const CLIENT_SECRET_MISSING: &str = "Enter the client's secret.";

/// The open `/mcp` menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpMenu {
    /// The boundary-injected snapshot, in declaration order (project scope
    /// first — the merge's order).
    pub servers: Vec<McpServerSnapshot>,
    pub page: McpPage,
    /// The selected **server** (an index into `servers`) — kept across the
    /// page walk so Esc returns to the row that was entered.
    pub server: usize,
    /// The selected row on the current page (list: server; server: action;
    /// a listing: its entry).
    pub selected: usize,
    /// The auth page's state, while one runs.
    pub auth: McpAuthView,
}

impl McpMenu {
    /// The snapshot under the current server selection.
    #[must_use]
    pub fn current_server(&self) -> Option<&McpServerSnapshot> {
        self.servers.get(self.server)
    }
}

impl App {
    /// Open the `/mcp` manager over the boundary's snapshot — the
    /// `open_skills_menu` seam: the data is injected whole, the pure core
    /// only holds it. Closes the composer bands it replaces.
    pub fn open_mcp_menu(&mut self, servers: Vec<McpServerSnapshot>) {
        self.shortcuts_open = false;
        self.command_menu = None;
        self.file_search = None;
        self.skill_picker = None;
        self.backtrack = super::Backtrack::default();
        self.mcp_menu = Some(McpMenu {
            servers,
            page: McpPage::List,
            server: 0,
            selected: 0,
            auth: McpAuthView::default(),
        });
    }

    /// Turn the open manager to the page of the server called `name`, as
    /// Enter on its row does: where `/warnings` sends the user for a
    /// server's trouble (`docs/screen/warnings.md`). One that has left the
    /// config since leaves the list.
    pub fn show_mcp_server(&mut self, name: &str) {
        let Some(menu) = &mut self.mcp_menu else {
            return;
        };
        if let Some(server) = menu.servers.iter().position(|one| one.name == name) {
            menu.server = server;
            menu.page = McpPage::Server;
            menu.selected = 0;
        }
    }

    /// Close the manager (Esc from the list, Ctrl+C anywhere).
    pub fn close_mcp_menu(&mut self) {
        self.mcp_menu = None;
    }

    /// Follow the highlighted server by name across snapshot updates.
    /// An open page belongs to the declaration it showed. A different
    /// server under the same name must never inherit its actions or
    /// sign-in form (`docs/extensions/mcp.md`).
    pub fn update_mcp_snapshot(&mut self, servers: Vec<McpServerSnapshot>) {
        let Some(menu) = &mut self.mcp_menu else {
            return;
        };
        let row = if menu.page == McpPage::List {
            menu.selected
        } else {
            menu.server
        };
        let old = menu.servers.get(row);
        let position = old.and_then(|old| servers.iter().position(|s| s.name == old.name));
        if menu.page != McpPage::List
            && !old.zip(position).is_some_and(|(old, index)| {
                let new = &servers[index];
                old.scope == new.scope
                    && old.config_path == new.config_path
                    && old.config == new.config
            })
        {
            menu.page = McpPage::List;
            menu.auth = McpAuthView::default();
        }
        // On a server's page the selection is an *action*: a state change
        // reorders the list under it (a Reconnect turns the server
        // `connecting…`, whose list is shorter), and following the index
        // landed a second Enter on Disable. It stays on the same action, or
        // the first when that one is gone.
        let chosen = (menu.page == McpPage::Server)
            .then(|| {
                menu.current_server()
                    .and_then(|s| server_actions(s).get(menu.selected).copied())
            })
            .flatten();
        let clamp = |selected: usize, len: usize| selected.min(len.saturating_sub(1));
        menu.server = position.unwrap_or_else(|| clamp(row, servers.len()));
        menu.servers = servers;
        match menu.page {
            McpPage::List => menu.selected = menu.server,
            McpPage::Server => {
                let actions = menu
                    .current_server()
                    .map(server_actions)
                    .unwrap_or_default();
                menu.selected = chosen
                    .and_then(|chosen| actions.iter().position(|action| *action == chosen))
                    .unwrap_or(0);
            }
            McpPage::Listing(offer) => {
                let len = menu.current_server().map_or(0, |s| offer.count(s));
                menu.selected = clamp(menu.selected, len);
            }
            McpPage::Detail(offer, row) => {
                let len = menu.current_server().map_or(0, |s| offer.count(s));
                if row >= len {
                    menu.page = McpPage::Listing(offer);
                    menu.selected = clamp(row, len);
                }
            }
            McpPage::Auth => {}
        }
    }

    /// The auth flow produced its authorize URL — the auth page shows it.
    pub fn set_mcp_auth_url(&mut self, server: &str, url: &str) {
        if let Some(menu) = &mut self.mcp_menu
            && menu.page == McpPage::Auth
            && menu.current_server().is_some_and(|s| s.name == server)
        {
            menu.auth.url = Some(url.to_string());
        }
    }

    /// `server`'s auth flow finished. Success closes its auth page back to
    /// the server's detail; a failure **stays** on the page, its reason
    /// whole ([`McpAuthView::failed`]). Returns whether the open page took
    /// the failure — the boundary toasts whatever it did not: a success, a
    /// page the user already left, another server's.
    pub fn finish_mcp_auth(&mut self, server: &str, ok: bool, detail: &str) -> bool {
        let Some(menu) = &mut self.mcp_menu else {
            return false;
        };
        if menu.page != McpPage::Auth || menu.current_server().is_none_or(|s| s.name != server) {
            return false;
        }
        if ok {
            menu.page = McpPage::Server;
            menu.selected = 0;
            menu.auth = McpAuthView::default();
            return false;
        }
        menu.auth = McpAuthView {
            failed: Some(detail.to_string()),
            // What failed is what Enter tries again: a lookup stays one.
            lookup: menu.auth.lookup,
            ..McpAuthView::default()
        };
        true
    }

    /// `server`'s auth page becomes the client form over `request`: its
    /// sign-in has no OAuth client to present, or the user's own was turned
    /// away — or the lookup `Change OAuth client` started has found the
    /// authorization server. `false` when that page is no longer open for
    /// the server.
    pub fn ask_mcp_client(&mut self, server: &str, request: &McpClientRequest) -> bool {
        let Some(menu) = &mut self.mcp_menu else {
            return false;
        };
        if menu.page != McpPage::Auth || menu.current_server().is_none_or(|s| s.name != server) {
            return false;
        }
        menu.selected = 0;
        menu.auth = McpAuthView {
            client: Some(McpClientForm::over(request)),
            ..McpAuthView::default()
        };
        true
    }

    /// `server`'s flow turned the pasted URL away: the field takes another
    /// paste, with the reason under it.
    pub fn reject_mcp_auth_paste(&mut self, server: &str, reason: &str) {
        if let Some(menu) = &mut self.mcp_menu
            && menu.page == McpPage::Auth
            && menu.current_server().is_some_and(|s| s.name == server)
        {
            menu.auth.submitted = false;
            menu.auth.error = Some(reason.to_string());
        }
    }

    /// The open menu's key handler — routed first from
    /// [`on_key`](App::on_key) while the menu is up.
    pub(super) fn on_key_mcp(&mut self, key: KeyEvent) -> Action {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        // Ctrl+C closes the menu, never quits (the picker grammar). An
        // active auth flow is abandoned with it.
        if ctrl && key.code == KeyCode::Char('c') {
            let auth_active = self
                .mcp_menu
                .as_ref()
                .is_some_and(|m| m.page == McpPage::Auth);
            self.close_mcp_menu();
            if auth_active {
                return Action::McpOp(McpOp::CancelAuth);
            }
            return Action::CloseMcpMenu;
        }
        let Some(menu) = &mut self.mcp_menu else {
            return Action::None;
        };
        match menu.page.clone() {
            McpPage::List => self.on_key_mcp_list(key),
            McpPage::Server => self.on_key_mcp_server(key),
            McpPage::Listing(offer) => self.on_key_mcp_listing(key, offer),
            McpPage::Detail(offer, row) => on_key_mcp_detail(menu, key, offer, row),
            McpPage::Auth => self.on_key_mcp_auth(key),
        }
    }

    fn on_key_mcp_list(&mut self, key: KeyEvent) -> Action {
        let Some(menu) = &mut self.mcp_menu else {
            return Action::None;
        };
        let count = menu.servers.len();
        match key.code {
            KeyCode::Esc => {
                self.close_mcp_menu();
                return Action::CloseMcpMenu;
            }
            KeyCode::Up => menu.selected = wrap_step(menu.selected, count, -1),
            KeyCode::Down => menu.selected = wrap_step(menu.selected, count, 1),
            KeyCode::Home => menu.selected = 0,
            KeyCode::End if count > 0 => menu.selected = count - 1,
            KeyCode::Char(c @ '1'..='9') => {
                let index = (c as usize) - ('1' as usize);
                if index < count {
                    menu.server = index;
                    menu.page = McpPage::Server;
                    menu.selected = 0;
                }
            }
            KeyCode::Enter if count > 0 => {
                menu.server = menu.selected;
                menu.page = McpPage::Server;
                menu.selected = 0;
            }
            _ => {}
        }
        Action::None
    }

    fn on_key_mcp_server(&mut self, key: KeyEvent) -> Action {
        let Some(menu) = &mut self.mcp_menu else {
            return Action::None;
        };
        let actions = menu.current_server().map_or_else(Vec::new, server_actions);
        let count = actions.len();
        let run = |menu: &mut McpMenu, action: McpServerAction| -> Action {
            let Some(server) = menu.current_server() else {
                return Action::None;
            };
            let name = server.name.clone();
            match action {
                McpServerAction::View(offer) => {
                    menu.page = McpPage::Listing(offer);
                    menu.selected = 0;
                    Action::None
                }
                McpServerAction::Authenticate | McpServerAction::Reauthenticate => {
                    menu.page = McpPage::Auth;
                    menu.selected = 0;
                    menu.auth = McpAuthView::default();
                    Action::McpOp(McpOp::Authenticate { server: name })
                }
                McpServerAction::ClearAuth => Action::McpOp(McpOp::ClearAuth { server: name }),
                // The page a sign-in opens — looking the authorization
                // server up, not signing in: the form arrives with the
                // issuer it found.
                McpServerAction::ChangeClient => {
                    menu.page = McpPage::Auth;
                    menu.selected = 0;
                    menu.auth = McpAuthView {
                        lookup: true,
                        ..McpAuthView::default()
                    };
                    Action::McpOp(McpOp::LookUpAuthClient { server: name })
                }
                McpServerAction::ForgetClient => {
                    Action::McpOp(McpOp::ForgetAuthClient { server: name })
                }
                McpServerAction::Reconnect => Action::McpOp(McpOp::Reconnect { server: name }),
                McpServerAction::Disable => Action::McpOp(McpOp::SetDisabled {
                    server: name,
                    disabled: true,
                }),
                McpServerAction::Enable => Action::McpOp(McpOp::SetDisabled {
                    server: name,
                    disabled: false,
                }),
            }
        };
        match key.code {
            KeyCode::Esc | KeyCode::Backspace => {
                menu.page = McpPage::List;
                menu.selected = menu.server;
            }
            KeyCode::Up => menu.selected = wrap_step(menu.selected, count, -1),
            KeyCode::Down => menu.selected = wrap_step(menu.selected, count, 1),
            KeyCode::Char(c @ '1'..='9') => {
                let index = (c as usize) - ('1' as usize);
                if let Some(action) = actions.get(index).copied() {
                    return run(menu, action);
                }
            }
            KeyCode::Enter => {
                if let Some(action) = actions.get(menu.selected).copied() {
                    return run(menu, action);
                }
            }
            _ => {}
        }
        Action::None
    }

    /// The keys of one of a server's lists. Leaving it goes back to the
    /// action that opened it.
    fn on_key_mcp_listing(&mut self, key: KeyEvent, offer: McpOffer) -> Action {
        let Some(menu) = &mut self.mcp_menu else {
            return Action::None;
        };
        let count = menu
            .current_server()
            .map_or(0, |server| offer.count(server));
        match key.code {
            KeyCode::Esc | KeyCode::Backspace => {
                menu.page = McpPage::Server;
                menu.selected = menu
                    .current_server()
                    .map_or_else(Vec::new, server_actions)
                    .iter()
                    .position(|action| *action == McpServerAction::View(offer))
                    .unwrap_or(0);
            }
            KeyCode::Up => menu.selected = wrap_step(menu.selected, count, -1),
            KeyCode::Down => menu.selected = wrap_step(menu.selected, count, 1),
            KeyCode::Home => menu.selected = 0,
            KeyCode::End if count > 0 => menu.selected = count - 1,
            KeyCode::Char(c @ '1'..='9') => {
                let index = (c as usize) - ('1' as usize);
                if index < count {
                    menu.page = McpPage::Detail(offer, index);
                }
            }
            KeyCode::Enter if count > 0 => menu.page = McpPage::Detail(offer, menu.selected),
            _ => {}
        }
        Action::None
    }

    fn on_key_mcp_auth(&mut self, key: KeyEvent) -> Action {
        let Some(menu) = &mut self.mcp_menu else {
            return Action::None;
        };
        // A failed sign-in's page: Enter tries again what failed — the
        // sign-in, or the lookup `Change OAuth client` runs — and Esc goes
        // back. Nothing is typed there, and nothing is running to cancel.
        if menu.auth.failed.is_some() {
            match key.code {
                KeyCode::Enter => {
                    let Some(server) = menu.current_server().map(|s| s.name.clone()) else {
                        return Action::None;
                    };
                    let lookup = menu.auth.lookup;
                    menu.auth = McpAuthView {
                        lookup,
                        ..McpAuthView::default()
                    };
                    return Action::McpOp(if lookup {
                        McpOp::LookUpAuthClient { server }
                    } else {
                        McpOp::Authenticate { server }
                    });
                }
                KeyCode::Esc | KeyCode::Backspace => {
                    menu.page = McpPage::Server;
                    menu.selected = 0;
                    menu.auth = McpAuthView::default();
                }
                _ => {}
            }
            return Action::None;
        }
        if menu.auth.client.is_some() {
            return self.on_key_mcp_client(key);
        }
        // The lookup's page: nothing to type into yet, and Esc calls the
        // lookup off.
        if menu.auth.lookup {
            if key.code == KeyCode::Esc {
                menu.page = McpPage::Server;
                menu.selected = 0;
                menu.auth = McpAuthView::default();
                return Action::McpOp(McpOp::CancelAuth);
            }
            return Action::None;
        }
        match key.code {
            KeyCode::Esc => {
                menu.page = McpPage::Server;
                menu.selected = 0;
                menu.auth = McpAuthView::default();
                return Action::McpOp(McpOp::CancelAuth);
            }
            // `c` copies the authorize URL — only while the field is empty,
            // so typing a URL containing `c` still works.
            KeyCode::Char('c') if menu.auth.input.is_empty() => {
                if let Some(url) = menu.auth.url.clone() {
                    return Action::McpOp(McpOp::CopyAuthUrl { url });
                }
            }
            KeyCode::Enter => {
                let text = menu.auth.input.trim().to_string();
                if !text.is_empty() && !menu.auth.submitted {
                    menu.auth.submitted = true;
                    return Action::McpOp(McpOp::SubmitAuthUrl { text });
                }
            }
            KeyCode::Backspace => {
                menu.auth.input.pop();
                menu.auth.submitted = false;
                menu.auth.error = None;
            }
            KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                menu.auth.input.push(c);
                menu.auth.submitted = false;
                menu.auth.error = None;
            }
            _ => {}
        }
        Action::None
    }

    /// The client form's keys: Tab and ↑/↓ walk the fields, ←/→, Home, End
    /// and Delete work at the id's and the port's caret, Enter moves on and
    /// — on the last — submits, Ctrl+U empties the focused field, and Esc
    /// goes back to the server's page: the sign-in that asked has ended, so
    /// there is nothing to cancel. No copy key: the redirect URI is short
    /// and whole on the page, to select or type.
    fn on_key_mcp_client(&mut self, key: KeyEvent) -> Action {
        let Some(menu) = &mut self.mcp_menu else {
            return Action::None;
        };
        let Some(server) = menu.current_server().map(|s| s.name.clone()) else {
            return Action::None;
        };
        let Some(form) = &mut menu.auth.client else {
            return Action::None;
        };
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Esc => {
                menu.page = McpPage::Server;
                menu.selected = 0;
                menu.auth = McpAuthView::default();
            }
            KeyCode::Tab | KeyCode::Down => form.step(1),
            KeyCode::BackTab | KeyCode::Up => form.step(-1),
            KeyCode::Enter => {
                // Enter on a field that is not the last moves on, the
                // `/secrets` form's rule.
                if form.fields().last() != Some(&form.field) {
                    form.step(1);
                    return Action::None;
                }
                match form.checked() {
                    Ok(entered) => {
                        let issuer = form.issuer.clone();
                        // The auth page again, waiting on the sign-in the
                        // boundary starts once the client is kept.
                        menu.auth = McpAuthView::default();
                        return Action::McpOp(McpOp::SaveAuthClient {
                            server,
                            issuer,
                            client_id: entered.client_id,
                            client_secret: entered.client_secret,
                            keep_secret: entered.keep_secret,
                            callback_port: entered.callback_port,
                        });
                    }
                    Err((field, problem)) => {
                        form.field = field;
                        form.error = Some(problem.to_string());
                    }
                }
            }
            KeyCode::Backspace => form.backspace(),
            KeyCode::Delete => form.delete_forward(),
            // The caret moves through the id and the port; the secret has
            // nothing to move through.
            KeyCode::Left => form
                .focused_text()
                .into_iter()
                .for_each(TextArea::move_left),
            KeyCode::Right => form
                .focused_text()
                .into_iter()
                .for_each(TextArea::move_right),
            KeyCode::Home => form
                .focused_text()
                .into_iter()
                .for_each(TextArea::move_home),
            KeyCode::End => form.focused_text().into_iter().for_each(TextArea::move_end),
            KeyCode::Char('u') if ctrl => form.clear_focused(),
            KeyCode::Char(c) if !ctrl => form.type_char(c),
            _ => {}
        }
        Action::None
    }

    /// Route a bracketed paste into the auth page's field — the client
    /// form's focused one, else the `URL >` field (the redirect URL is long —
    /// pasting is the point). A failed page takes none, and neither does a
    /// lookup's.
    pub(super) fn paste_into_mcp_auth(&mut self, text: &str) -> bool {
        if let Some(menu) = &mut self.mcp_menu
            && menu.page == McpPage::Auth
            && menu.auth.failed.is_none()
            && !menu.auth.lookup
        {
            if let Some(form) = &mut menu.auth.client {
                form.paste(text);
                return true;
            }
            let text = text.replace(['\n', '\r'], "");
            menu.auth.input.push_str(text.trim());
            menu.auth.submitted = false;
            menu.auth.error = None;
            return true;
        }
        false
    }
}
