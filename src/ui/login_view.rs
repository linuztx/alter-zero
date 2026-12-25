//! The `/logout` picker shares this module's lists and `archive_view`'s
//! safe confirmation (docs/providers/logout.md).
//! The `/login` questions use `archive_view`’s numbered answers.
//! Its provider lists share `skills_view`’s status column and preview.
//! The inline `/login` onboarding — the method root, the subscription list,
//! the sign-in method choice a two-way subscription puts first, the sign-in
//! page, the API-key provider list and its masked key field. See
//! `docs/llm/llm.md`, `docs/providers/copilot.md` and `docs/providers/chatgpt.md`.

use crate::app::{LocalChoice, LoginMethod, LogoutChoice, ProviderChoice, ServerPage};

use super::model_view::{
    Description, StatusColumn, compact_page, compact_page_with_header, description_preview,
    first_page_that_fits, framed_page, list_counter_line, list_window, marked_row_head,
    model_description_rows, model_linked_rows, model_placeholder_row, model_rule,
    model_wrapped_rows, picker_header, picker_page, placeholder_window, row_head_cols,
    search_field, terse_hint_row,
};
use super::theme::*;
use super::wrap::{cols, ellipsize, truncate_cols};
use super::*;

/// The prompt for a masked secret or a local server address.
fn login_prompt_line(text: Line<'static>) -> Line<'static> {
    let Line { mut spans, .. } = text;
    let mut out = vec![
        Span::raw(MODEL_INDENT),
        Span::styled(MODEL_PROMPT, Style::new().fg(model_selected_color())),
    ];
    out.append(&mut spans);
    Line::from(out)
}

/// A `/login` page title — `Sign in to GitHub Copilot`, `Enter your Agent
/// Zero API key` — in the pages' title dress
/// ([`page_title_line`](super::header::page_title_line)), so the flow's
/// headings read as one with every other page's.
fn login_title(text: &str, width: u16) -> Line<'static> {
    super::header::page_title_line(text, width)
}

/// Borrow the filtered rows once per page, including the detail to preview.
enum LoginRow<'a> {
    Provider {
        name: &'a str,
        configured: bool,
        description: &'a str,
    },
    Credential(&'a LogoutChoice),
}

fn login_rows(page: &KeyOnboarding) -> Vec<LoginRow<'_>> {
    match page.step {
        KeyStep::Logout => page
            .logout_matches()
            .into_iter()
            .map(LoginRow::Credential)
            .collect(),
        KeyStep::Subscription => page
            .subscription_matches()
            .into_iter()
            .map(|row| LoginRow::Provider {
                name: &row.name,
                configured: row.configured,
                description: &row.description,
            })
            .collect(),
        KeyStep::Local => page
            .local_matches()
            .into_iter()
            .map(|row| LoginRow::Provider {
                name: &row.name,
                configured: row.configured,
                description: &row.description,
            })
            .collect(),
        _ => page
            .matches()
            .into_iter()
            .map(|row| LoginRow::Provider {
                name: &row.name,
                configured: row.configured,
                description: &row.description,
            })
            .collect(),
    }
}

/// The count and column widths describe the whole catalog even while the
/// counter below the list tracks the current search.
fn catalog_header<'a>(
    title: &str,
    catalog: impl ExactSizeIterator<Item = (&'a str, bool)>,
    width: u16,
) -> (Vec<Line<'static>>, usize) {
    let total = catalog.len();
    let mut configured = 0;
    let mut widest = 0;
    for (name, ready) in catalog {
        configured += usize::from(ready);
        widest = widest.max(cols(name));
    }
    let summary = format!("{configured} of {total} {LOGIN_CONFIGURED_LABEL}");
    (picker_header(title, &summary, width), widest)
}

fn list_header(page: &KeyOnboarding, width: u16) -> (Vec<Line<'static>>, usize) {
    match page.step {
        KeyStep::Logout => (picker_header(LOGOUT_TITLE, LOGOUT_SUBTITLE, width), 0),
        KeyStep::Subscription => catalog_header(
            LOGIN_SUBSCRIPTION_TITLE,
            page.subscriptions
                .iter()
                .map(|row| (row.name.as_str(), row.configured)),
            width,
        ),
        KeyStep::Local => catalog_header(
            LOGIN_LOCAL_TITLE,
            page.locals
                .iter()
                .map(|row| (row.name.as_str(), row.configured)),
            width,
        ),
        _ => catalog_header(
            LOGIN_PROVIDER_TITLE,
            page.providers
                .iter()
                .map(|row| (row.name.as_str(), row.configured)),
            width,
        ),
    }
}

/// Credentials still end in their kind and, for the current model, “in use”.
fn logout_row(choice: &LogoutChoice, selected: bool, width: u16) -> Line<'static> {
    let kind = if choice.saved.is_empty() {
        LOGOUT_SHELL
    } else if choice.oauth {
        LOGOUT_OAUTH
    } else {
        LOGOUT_API_KEY
    };
    let mut facts = format!("{FOOTER_SEPARATOR}{kind}");
    if choice.in_use {
        facts.push_str(FOOTER_SEPARATOR);
        facts.push_str(LOGOUT_IN_USE);
    }
    let room = usize::from(width)
        .saturating_sub(row_head_cols() + cols(&facts))
        .max(1);
    let mut spans = marked_row_head(&ellipsize(&choice.name, room), selected);
    spans.push(Span::styled(facts, Style::new().fg(model_meta_color())));
    Line::from(spans)
}

impl LoginRow<'_> {
    fn line(&self, column: StatusColumn, selected: bool, width: u16) -> Line<'static> {
        match self {
            Self::Credential(choice) => logout_row(choice, selected, width),
            Self::Provider {
                name, configured, ..
            } => {
                let dim = model_meta_color();
                let status = if *configured {
                    (
                        LOGIN_CONFIGURED_MARK,
                        model_active_color(),
                        LOGIN_CONFIGURED_LABEL,
                        dim,
                    )
                } else {
                    (LOGIN_UNCONFIGURED_MARK, dim, LOGIN_UNCONFIGURED_LABEL, dim)
                };
                column.row(name, selected, status, width)
            }
        }
    }
}

/// Offer only actions that have a target. Esc clears a search before it
/// returns to the question, and stays visible when the other clauses yield.
fn list_hint(page: &KeyOnboarding, matches: usize, width: u16) -> Line<'static> {
    let action = match page.step {
        KeyStep::Logout => return terse_hint_row(LOGOUT_HINT, width),
        KeyStep::Subscription => LOGIN_SIGN_IN,
        KeyStep::Local => LOGIN_CONNECT,
        _ => LOGIN_SELECT,
    };
    let escape = if page.query.is_empty() {
        LOGIN_BACK
    } else {
        LOGIN_CLEAR
    };
    let clauses = [LOGIN_NAVIGATE, action, escape];
    terse_hint_row(
        &clauses[2 - matches.min(2)..].join(TERSE_HINT_SEPARATOR),
        width,
    )
}

/// The key-step prompt naming the provider — `Enter your {name} API key`, but
/// avoiding a doubled "API" when the name already ends in it (so "Agent Zero
/// API" reads `Enter your Agent Zero API key`, not `… API API key`).
pub(super) fn login_key_prompt(name: &str) -> String {
    if name.trim_end().to_ascii_lowercase().ends_with("api") {
        format!("Enter your {name} key")
    } else {
        format!("Enter your {name} API key")
    }
}

/// The `/login` key field: the secret rendered as [`LOGIN_MASK_CHAR`] dots
/// (one per character, truncated to width) over a dim placeholder when empty
/// — the plaintext key never touches the screen.
fn login_key_field(onboarding: &KeyOnboarding, width: u16) -> Line<'static> {
    let room = (width as usize)
        .saturating_sub(cols(MODEL_INDENT) + cols(MODEL_PROMPT))
        .max(1);
    let body = if onboarding.key_input.is_empty() {
        Span::styled(
            ellipsize(LOGIN_KEY_PLACEHOLDER, room),
            Style::new().fg(model_meta_color()),
        )
    } else {
        let dots: String = (0..onboarding.key_input.chars().count())
            .map(|_| LOGIN_MASK_CHAR)
            .collect();
        Span::styled(
            truncate_cols(&dots, room),
            Style::new().fg(model_id_color()),
        )
    };
    login_prompt_line(Line::from(vec![body]))
}

/// `mm:ss` — how the device page counts a code's remaining life down. Minutes
/// are **not** clamped to two digits: a fifteen-minute code reads `14:11`, and
/// a hypothetical longer one must not silently wrap.
pub(super) fn countdown(remaining: std::time::Duration) -> String {
    let secs = remaining.as_secs();
    format!("{}:{:02}", secs / 60, secs % 60)
}

/// The one-time code inside its rounded box, three rows indented past the
/// page's own inset. The box is sized to the code, so a provider that issues a
/// longer one still gets a snug frame.
fn device_code_box(code: &str) -> Vec<Line<'static>> {
    let indent = format!("{MODEL_INDENT}{DEVICE_BOX_INDENT}");
    let inner = cols(DEVICE_BOX_PAD) * 2 + cols(code);
    let bar = DEVICE_BOX_HORIZONTAL.repeat(inner);
    let border = Style::new().fg(border_color());
    vec![
        Line::from(vec![
            Span::raw(indent.clone()),
            Span::styled(
                format!("{DEVICE_BOX_TOP_LEFT}{bar}{DEVICE_BOX_TOP_RIGHT}"),
                border,
            ),
        ]),
        Line::from(vec![
            Span::raw(indent.clone()),
            Span::styled(DEVICE_BOX_VERTICAL, border),
            Span::raw(DEVICE_BOX_PAD),
            Span::styled(
                code.to_string(),
                Style::new()
                    .fg(device_code_color())
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(DEVICE_BOX_PAD),
            Span::styled(DEVICE_BOX_VERTICAL, border),
        ]),
        Line::from(vec![
            Span::raw(indent),
            Span::styled(
                format!("{DEVICE_BOX_BOTTOM_LEFT}{bar}{DEVICE_BOX_BOTTOM_RIGHT}"),
                border,
            ),
        ]),
    ]
}

/// The device page's status row: the wait (with the code's countdown when the
/// boundary has fed one) or, on a failure, the reason in red — the page stays
/// up either way, so the reason is readable until Esc takes it down.
fn device_status_lines(device: &DeviceLogin, width: u16) -> Vec<Line<'static>> {
    let browser = device.kind == SigninKind::BrowserLink;
    match &device.status {
        // A failure body is the other place a URL turns up here — a provider's
        // own error text, or advice naming a page to visit — so it is linked
        // like the instruction above it rather than left as dead text.
        DeviceStatus::Failed(reason) => model_linked_rows(reason, error_color(), width),
        DeviceStatus::Starting => model_wrapped_rows(
            if browser {
                DEVICE_LINK_STARTING
            } else {
                DEVICE_STARTING
            },
            model_meta_color(),
            width,
        ),
        DeviceStatus::Waiting => {
            let expired = if browser {
                DEVICE_LINK_EXPIRED
            } else {
                DEVICE_EXPIRED
            };
            let tail = match device.remaining {
                // A code whose clock ran out says so rather than reading
                // `expires in 0:00` forever — the poll reports the expiry too,
                // but the countdown reaches zero first.
                Some(left) if left.is_zero() => expired.to_string(),
                Some(left) => format!("{DEVICE_EXPIRES_PREFIX}{}", countdown(left)),
                None => String::new(),
            };
            let waiting = if browser {
                DEVICE_LINK_WAITING
            } else {
                DEVICE_WAITING
            };
            model_wrapped_rows(&format!("{waiting}{tail}"), model_meta_color(), width)
        }
    }
}

/// The whole sign-in page as lines: title, the two-row instruction naming the
/// URL, the code box (a device flow only), the status row, and the copy/cancel
/// hint. No browser is launched either way — the URL is text the user opens
/// themselves, which is also what makes the flow work over SSH once the port
/// is forwarded.
fn device_page_lines(device: &DeviceLogin, width: u16) -> Vec<Line<'static>> {
    // Built as **blocks** joined by exactly one blank row, with an empty block
    // contributing nothing at all. Two of the four only exist once GitHub has
    // answered — before that there is no URL to name and no code to box — and
    // reserving their rows anyway left a band of blanks under the title while
    // the page did the one thing it says it is doing.
    let mut blocks: Vec<Vec<Line<'static>>> = vec![vec![login_title(
        &format!("{DEVICE_TITLE_PREFIX}{}", device.provider_name),
        width,
    )]];
    let browser = device.kind == SigninKind::BrowserLink;
    if !device.verification_uri.is_empty() {
        // The URL wraps rather than being cut — it is the one thing on the
        // page that must arrive exactly — and it is a real **hyperlink**
        // (`docs/rendering/links.md`): every wrapped fragment carries the whole target,
        // so clicking the second half opens the same URL as clicking the
        // first. The two pages differ in what leads it and how it is lit. A
        // device page keeps `Visit ` and stays dim, because the code in its
        // box is what the eye should land on. A browser page gives the URL
        // the row **bare and bright**: there is no box to compete with, the
        // link itself is the affordance, and a verb in front of it would only
        // push the target off the start of its own row.
        let mut instruction = model_linked_rows(
            &if browser {
                device.verification_uri.clone()
            } else {
                format!("{DEVICE_VISIT_PREFIX}{}", device.verification_uri)
            },
            if browser {
                device_code_color()
            } else {
                device_uri_color()
            },
            width,
        );
        // A link that already carries the code (xAI's prefilled page) lands
        // the user on it typed: the row asks them to confirm it, not to
        // enter it.
        let prefilled = device
            .code()
            .is_some_and(|code| device.verification_uri.contains(code));
        instruction.push(model_placeholder_row(
            if browser {
                DEVICE_RETURN_LINE
            } else if prefilled {
                DEVICE_CONFIRM_LINE
            } else {
                DEVICE_ENTER_LINE
            },
            model_meta_color(),
            width,
        ));
        blocks.push(instruction);
    }
    if let Some(code) = device.code() {
        blocks.push(device_code_box(code));
    }
    blocks.push(device_status_lines(device, width));
    blocks.push(vec![model_placeholder_row(
        if browser {
            DEVICE_LINK_HINT
        } else {
            DEVICE_HINT
        },
        model_meta_color(),
        width,
    )]);

    framed_page(blocks, width)
}

/// The root and the browser/device choice share `/archive`'s numbered
/// answers. Shed the explanation before the answers and keep their original
/// numbers when the compact window only shows the selection.
fn question_page_lines(
    title: &str,
    answers: &[impl AsRef<str>],
    selected: usize,
    detail: &str,
    hint: &str,
    width: u16,
    height: u16,
) -> Vec<Line<'static>> {
    let title = login_title(title, width);
    let hint = terse_hint_row(hint, width);
    let window = |max| {
        let (above, range, below) = list_window(answers.len(), selected, max);
        let rows = range
            .map(|i| super::archive_view::answer_line(i, answers[i].as_ref(), i == selected, width))
            .collect();
        (above, rows, below)
    };
    let whole = || {
        let (_, rows, _) = window(answers.len());
        framed_page(
            vec![
                vec![title.clone()],
                rows,
                super::model_view::model_description_rows(
                    detail,
                    super::model_view::Description::Wrapped,
                    width,
                ),
                vec![hint.clone()],
            ],
            width,
        )
    };
    let compact = || compact_page(height, &title, &window, std::slice::from_ref(&hint), width);
    first_page_that_fits(height, &[&whole, &compact])
}

fn method_page_lines(onboarding: &KeyOnboarding, width: u16, height: u16) -> Vec<Line<'static>> {
    let mut answers = onboarding.method_labels();
    let prefix = row_head_cols() + LOGIN_NUMBER_COLS;
    if answers
        .iter()
        .any(|label| prefix + cols(label) > usize::from(width))
    {
        answers = vec![LOGIN_ACCOUNT_SHORT, LOGIN_KEY_SHORT, LOGIN_LOCAL_SHORT];
    }
    let detail = match onboarding
        .highlighted_method()
        .unwrap_or(LoginMethod::Subscription)
    {
        LoginMethod::Subscription => LOGIN_ACCOUNT_DESC,
        LoginMethod::ApiKey => LOGIN_KEY_DESC,
        LoginMethod::Local => LOGIN_LOCAL_DESC,
    };
    question_page_lines(
        LOGIN_METHOD_TITLE,
        &answers,
        onboarding.selected,
        detail,
        LOGIN_METHOD_HINT,
        width,
        height,
    )
}

fn signin_method_page_lines(
    onboarding: &KeyOnboarding,
    width: u16,
    height: u16,
) -> Vec<Line<'static>> {
    let name = onboarding
        .chosen_subscription()
        .map_or("", |s| s.name.as_str());
    let title =
        format!("{LOGIN_SIGNIN_METHOD_TITLE_PREFIX}{name}{LOGIN_SIGNIN_METHOD_TITLE_SUFFIX}");
    let detail = match onboarding.highlighted_signin_kind().unwrap_or_default() {
        SigninKind::BrowserLink => LOGIN_BROWSER_DESC,
        SigninKind::DeviceCode => LOGIN_DEVICE_DESC,
    };
    question_page_lines(
        &title,
        &onboarding.signin_method_labels(),
        onboarding.selected,
        detail,
        LOGIN_SIGNIN_METHOD_HINT,
        width,
        height,
    )
}

/// What the key step says about the provider it is asking for: the one-line
/// description from `providers.toml` over the page its keys are created on,
/// both dim, the URL a real hyperlink like every other URL this flow shows
/// (`docs/rendering/links.md`).
///
/// **Wrapped, never cut.** A description that stops mid-word explains nothing
/// and a clipped link opens nothing; the page's height is its own line count
/// (`docs/architecture/view-flow.md`), so a continuation row costs only itself.
///
/// Empty when the file names neither, so a provider with nothing to add gets
/// exactly the page it had before.
fn provider_about_lines(choice: &ProviderChoice, width: u16) -> Vec<Line<'static>> {
    let mut text = choice.description.clone();
    if !choice.key_url.is_empty() {
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(LOGIN_KEY_URL_PREFIX);
        text.push_str(&choice.key_url);
    }
    if text.is_empty() {
        return Vec::new();
    }
    model_linked_rows(&text, model_meta_color(), width)
}

/// The local server page's title: `Enter your LM Studio server URL` — or,
/// once the server asked for one, `Enter your LM Studio API token`
/// (`docs/providers/local-models.md`).
pub(super) fn login_server_prompt(name: &str, token: bool) -> String {
    if token {
        format!("Enter your {name} API token")
    } else {
        format!("Enter your {name} server URL")
    }
}

/// What the address step says about a local server: the file's description
/// over where the server comes from, both dim, the URL a hyperlink — wrapped,
/// never cut, and omitted whole when the file says neither (the key step's
/// [`provider_about_lines`] rule).
fn local_about_lines(choice: &LocalChoice, width: u16) -> Vec<Line<'static>> {
    let mut text = choice.description.clone();
    if !choice.install_url.is_empty() {
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(LOGIN_INSTALL_URL_PREFIX);
        text.push_str(&choice.install_url);
    }
    if text.is_empty() {
        return Vec::new();
    }
    model_linked_rows(&text, model_meta_color(), width)
}

/// The server page's `❯` field. The **address** shows as typed — a URL typed
/// blind is a URL typed wrong — over the address in force, dim, which is what
/// an empty Enter tests; an address the provider block fixes is shown as the
/// value it is. The **token** is masked like a key.
fn server_field(choice: &LocalChoice, page: &ServerPage, width: u16) -> Line<'static> {
    let room = (width as usize)
        .saturating_sub(cols(MODEL_INDENT) + cols(MODEL_PROMPT))
        .max(1);
    let typed = Style::new().fg(model_id_color());
    let placeholder = Style::new().fg(model_meta_color());
    let body = if page.asks_for_token() {
        if page.token.is_empty() {
            Span::styled(ellipsize(LOGIN_TOKEN_PLACEHOLDER, room), placeholder)
        } else {
            let dots: String = (0..page.token.chars().count())
                .map(|_| LOGIN_MASK_CHAR)
                .collect();
            Span::styled(truncate_cols(&dots, room), typed)
        }
    } else if !page.address.is_empty() {
        Span::styled(truncate_cols(&page.address, room), typed)
    } else if choice.host_env.is_none() {
        Span::styled(ellipsize(&choice.host, room), typed)
    } else {
        Span::styled(ellipsize(&choice.host, room), placeholder)
    };
    login_prompt_line(Line::from(vec![body]))
}

/// Under the field: the test running, dim, or why it failed, in red and
/// wrapped (a URL in the reason linked, like the sign-in page's failures).
/// Nothing at all otherwise, so the page does not reserve a blank band.
fn server_status_lines(page: &ServerPage, width: u16) -> Vec<Line<'static>> {
    if page.testing.is_some() {
        return model_wrapped_rows(LOGIN_TESTING, model_meta_color(), width);
    }
    page.failure.as_deref().map_or_else(Vec::new, |reason| {
        model_linked_rows(reason, error_color(), width)
    })
}

/// The local server page ([`KeyStep::Server`], `docs/providers/local-models.md`) as
/// blocks: the title, what the server is (or, on the token step, the
/// server's own ask), the field, the test's status, and the hint — each
/// block one blank row from the next, an empty one contributing nothing.
fn server_page_lines(onboarding: &KeyOnboarding, width: u16) -> Vec<Line<'static>> {
    let (Some(choice), Some(page)) = (onboarding.chosen_local(), onboarding.server.as_ref()) else {
        // Unreachable in practice (the step and the page open together);
        // a torn-down page paints the frame alone, never a void.
        return vec![model_rule(width), model_rule(width)];
    };
    let about = match &page.token_for {
        Some(ask) => model_linked_rows(&ask.reason, model_meta_color(), width),
        None => local_about_lines(choice, width),
    };
    let hint = if page.testing.is_some() {
        LOGIN_TESTING_HINT
    } else if choice.host_env.is_none() && !page.asks_for_token() {
        LOGIN_FIXED_SERVER_HINT
    } else {
        LOGIN_SERVER_HINT
    };
    framed_page(
        vec![
            vec![login_title(
                &login_server_prompt(&choice.name, page.asks_for_token()),
                width,
            )],
            about,
            vec![server_field(choice, page, width)],
            server_status_lines(page, width),
            vec![model_placeholder_row(hint, model_meta_color(), width)],
        ],
        width,
    )
}

/// The titled picker keeps its search and selection as height falls.
/// Descriptions sit beside the list when possible, then below it or give
/// way to the compact picker. A blank description costs no rows.
fn list_page_lines(page: &KeyOnboarding, width: u16, height: u16) -> Vec<Line<'static>> {
    let rows = login_rows(page);
    let selected = page.selected.min(rows.len().saturating_sub(1));
    let (header, widest_name) = list_header(page, width);
    let column = StatusColumn {
        widest_name,
        status_width: cols(LOGIN_UNCONFIGURED_MARK) + 1 + cols(LOGIN_UNCONFIGURED_LABEL),
    };
    let layout = column.preview_layout();
    let suggestion = if page.step == KeyStep::Logout {
        ""
    } else {
        LOGIN_SEARCH_PLACEHOLDER
    };
    let filter = search_field(&page.query, suggestion, width);
    let hint = list_hint(page, rows.len(), width);
    let window = |max, width| {
        if rows.is_empty() {
            let message = match page.step {
                KeyStep::Subscription => LOGIN_NO_SUBSCRIPTION_MATCH,
                KeyStep::Local => LOGIN_NO_LOCAL_MATCH,
                _ => LOGIN_NO_MATCH,
            };
            return placeholder_window(
                &[model_placeholder_row(message, model_meta_color(), width)],
                max,
            );
        }
        let (above, range, below) = list_window(rows.len(), selected, max);
        let lines = range
            .map(|i| rows[i].line(column, i == selected, width))
            .collect();
        (above, lines, below)
    };
    let max_rows = usize::from(LOGIN_MENU_MAX_ROWS);
    let list = |width| {
        let (_, mut lines, _) = window(max_rows, width);
        if !rows.is_empty() {
            lines.push(list_counter_line(selected, rows.len()));
        }
        lines
    };
    let whole = |detail| {
        let mut body = match rows.get(selected) {
            Some(LoginRow::Provider {
                name, description, ..
            }) if !description.trim().is_empty() => {
                let limit = match detail {
                    Description::Wrapped => None,
                    Description::OneRow if layout.fits_beside(width) => {
                        Some(rows.len().min(max_rows))
                    }
                    Description::OneRow => Some(1),
                };
                layout.body(width, &list, &|w| {
                    description_preview(name, description.trim(), w, limit)
                })
            }
            _ => {
                let mut lines = vec![Line::default()];
                lines.extend(list(width));
                lines.push(Line::default());
                lines
            }
        };
        if page.step == KeyStep::Provider && !rows.is_empty() {
            // Wrap the path so the user can see where the key will be stored.
            body.extend(model_wrapped_rows(
                &format!("{LOGIN_PROVIDER_HINT_PREFIX}{}", page.env_path),
                model_meta_color(),
                width,
            ));
        } else if let Some(LoginRow::Credential(choice)) = rows.get(selected) {
            let text = match (&choice.exported, choice.saved.is_empty()) {
                (Some(var), true) => format!("{LOGOUT_UNSET} {var} {LOGOUT_RESTART}"),
                (Some(var), false) => format!("{LOGOUT_OVERRIDE} {var}."),
                (None, _) => choice.saved.join(", "),
            };
            body.extend(model_description_rows(&text, detail, width));
            body.push(Line::default());
        }
        body.push(hint.clone());
        picker_page(&header, &filter, body, width)
    };
    let window = |max| window(max, width);
    let tail = std::slice::from_ref(&hint);
    first_page_that_fits(
        height,
        &[
            &|| whole(Description::Wrapped),
            &|| whole(Description::OneRow),
            &|| compact_page_with_header(&header, &filter, &window, tail, width),
            &|| compact_page(height, &filter, &window, tail, width),
        ],
    )
}

/// Keep the affected variable and any shell override visible when choosing
/// the destructive answer, even if the title had to cut a long provider name.
fn logout_confirm(page: &KeyOnboarding, selected: usize, width: u16) -> Vec<Line<'static>> {
    let Some(choice) = page.highlighted_logout() else {
        return Vec::new();
    };
    let title = format!("{LOGOUT_QUESTION}{}?", choice.name);
    let mut blurb = format!(
        "{LOGOUT_REMOVE} {} {LOGOUT_FROM} {}.",
        choice.saved.join(", "),
        page.env_path
    );
    if let Some(var) = &choice.exported {
        blurb.push_str(&format!("\n{LOGOUT_OVERRIDE} {var}."));
    } else if choice.in_use {
        // Nothing else keeps the session's model signed in, so Sign out
        // takes it to the offline demo: say so before the choice.
        blurb.push('\n');
        blurb.push_str(LOGOUT_TO_DEMO);
    }
    super::archive_view::confirmation_with_hint(
        &title,
        &blurb,
        [
            (LOGOUT_CANCEL, LOGOUT_CANCEL_DESC),
            (LOGOUT_SIGN_OUT, LOGOUT_DESC),
        ],
        selected,
        LOGOUT_CONFIRM_HINT,
        width,
    )
}

/// The whole framed page as lines, per step — the root is
/// [`method_page_lines`], the three lists below it share [`list_page_lines`],
/// the sign-in method choice is [`signin_method_page_lines`], the device page
/// is [`device_page_lines`], and the key step is a cyan `Enter your
/// {provider} API key` title over what the provider
/// file says the provider *is* ([`provider_about_lines`] — omitted when it
/// says nothing), the masked `❯` field, and a dim `Enter to save · Esc to go
/// back` hint. What [`render_key_onboarding`] paints (bottom-anchored) and
/// `layout::key_onboarding_rows` counts, so the reserved height and the
/// painted rows can never disagree (`docs/architecture/view-flow.md`).
pub(super) fn key_onboarding_lines(
    onboarding: &KeyOnboarding,
    width: u16,
    height: u16,
) -> Vec<Line<'static>> {
    match onboarding.step {
        KeyStep::Method => method_page_lines(onboarding, width, height),
        KeyStep::ConfirmLogout { selected } => logout_confirm(onboarding, selected, width),
        KeyStep::Subscription | KeyStep::Provider | KeyStep::Local | KeyStep::Logout => {
            list_page_lines(onboarding, width, height)
        }
        KeyStep::SigninMethod => signin_method_page_lines(onboarding, width, height),
        KeyStep::Device => match &onboarding.device {
            Some(device) => device_page_lines(device, width),
            // Unreachable in practice (the step and the page open together),
            // but a torn-down page must never paint a frameless void: the
            // frame alone, with nothing to hug.
            None => vec![model_rule(width), model_rule(width)],
        },
        KeyStep::Key => {
            let chosen = onboarding.chosen_provider();
            let name = chosen.map_or("the provider", |c| c.name.as_str());
            framed_page(
                vec![
                    vec![login_title(&login_key_prompt(name), width)],
                    chosen.map_or_else(Vec::new, |c| provider_about_lines(c, width)),
                    vec![login_key_field(onboarding, width)],
                    vec![model_placeholder_row(
                        LOGIN_KEY_HINT,
                        model_meta_color(),
                        width,
                    )],
                ],
                width,
            )
        }
        KeyStep::Server => server_page_lines(onboarding, width),
    }
}

/// Render the **inline** `/login` onboarding flow into the live region, in
/// place of the composer. Six steps sharing the `/model` picker's framed look
/// — bottom-anchored like every framed view (`docs/architecture/view-flow.md`). Pure —
/// `render_live` paints this. See `docs/llm/llm.md` and `docs/providers/copilot.md`.
pub fn render_key_onboarding(area: Rect, buf: &mut Buffer, onboarding: &KeyOnboarding) {
    super::view_flow::render_framed_tail(
        area,
        buf,
        key_onboarding_lines(onboarding, area.width, area.height),
    );
}
