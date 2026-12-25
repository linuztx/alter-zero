//! The `/logout` picker shares this module's lists and `archive_view`'s
//! safe confirmation (docs/providers/logout.md).
//! The inline `/login` onboarding — the method root, the subscription list,
//! the sign-in method choice a two-way subscription puts first, the sign-in
//! page, the API-key provider list and its masked key field. See
//! `docs/llm/llm.md`, `docs/providers/copilot.md`, `docs/providers/chatgpt.md`
//! and `docs/providers/claude.md`.

use crate::app::{LocalChoice, ProviderChoice, ServerPage};

use super::model_view::{
    compact_page, first_page_that_fits, list_counter_line, list_window, marked_row_head,
    model_linked_rows, model_placeholder_row, model_rule, model_wrapped_rows, placeholder_window,
    row_head_cols, terse_hint_row,
};
use super::theme::*;
use super::wrap::{cols, ellipsize, truncate_cols};
use super::*;

/// The `/login` `>` line: the cyan prompt then `text` (the current step's
/// filter, or the masked key). Shared shape with the `/model` search line.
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

#[derive(Clone, Copy)]
enum LoginTag {
    Configured(bool),
    /// A saved credential's kind, and whether the session's model runs on
    /// it (`/logout`, docs/providers/logout.md).
    Credential(&'static str, bool),
}

/// One list row shared by every `/login` list, the root and the sign-in
/// method choice included: `{indent}{marker}{name} · {✔ configured | ◯
/// unconfigured}` ([`marked_row_head`]), the `→` at the frame's inset like
/// every picker's.
///
/// The selected row's marker and name light up cyan (the palette accent), and
/// a row that names something *reachable* — a provider, a subscription —
/// closes with its **status**: `✔ configured` when a key or token already
/// resolves, `◯ unconfigured` when none does. `status` is `None` for the
/// method root's two rows, which are the question rather than an answer and
/// so have nothing to report — the same for the sign-in method choice's.
///
/// Only the **`✔` is coloured** — the green the `/model` picker's ✓ wears —
/// because the mark is what the eye hunts for down a column of names. Its
/// word, the `◯`, and the separator ahead of them stay dim: a status is a
/// fact about a row rather than an alert, and colouring the whole tail made a
/// list of facts read as a column of them.
///
/// Spelling the negative out is the point. The row used to carry a green ✓
/// when configured and *nothing at all* when not, so "no key yet" had to be
/// read off the absence of a mark — the one question a sign-in list is opened
/// to answer, answered by a blank.
///
/// The highlighted account's description hangs below the list, as in
/// `/settings`. Searching it ([`KeyOnboarding::subscription_matches`]) works
/// even on a terminal too short for that detail.
///
/// [`KeyOnboarding::subscription_matches`]: crate::app::KeyOnboarding::subscription_matches
fn login_row(name: &str, status: Option<LoginTag>, selected: bool, width: u16) -> Line<'static> {
    let tag = status.map(|status| match status {
        LoginTag::Credential(label, _) => ("", label, model_meta_color()),
        LoginTag::Configured(true) => (
            LOGIN_CONFIGURED_MARK,
            LOGIN_CONFIGURED_LABEL,
            model_active_color(),
        ),
        LoginTag::Configured(false) => (
            LOGIN_UNCONFIGURED_MARK,
            LOGIN_UNCONFIGURED_LABEL,
            model_meta_color(),
        ),
    });
    // The credential the session runs on says so after its kind, a second
    // fact as dim as the first.
    let in_use = matches!(status, Some(LoginTag::Credential(_, true)));
    let reserved = row_head_cols()
        + tag.map_or(0, |(mark, label, _)| {
            cols(LOGIN_STATUS_SEP) + cols(mark) + cols(label)
        })
        + if in_use {
            cols(LOGIN_STATUS_SEP) + cols(LOGOUT_IN_USE)
        } else {
            0
        };
    let name_room = (width as usize).saturating_sub(reserved).max(1);
    // `…`-cut like the model id: the status keeps its seat and the cut shows.
    let mut spans = marked_row_head(&ellipsize(name, name_room), selected);
    let dim = Style::new().fg(model_meta_color());
    if let Some((mark, label, mark_color)) = tag {
        spans.push(Span::styled(LOGIN_STATUS_SEP, dim));
        spans.push(Span::styled(mark, Style::new().fg(mark_color)));
        spans.push(Span::styled(label, dim));
    }
    if in_use {
        spans.push(Span::styled(LOGIN_STATUS_SEP, dim));
        spans.push(Span::styled(LOGOUT_IN_USE, dim));
    }
    Line::from(spans)
}

/// The (name, status) of every row the current step's list offers — one
/// shape for every list. The method rows report **no** status: they are the
/// question, not an answer.
fn login_rows(onboarding: &KeyOnboarding) -> Vec<(String, Option<LoginTag>)> {
    match onboarding.step {
        KeyStep::Logout => onboarding
            .logout_matches()
            .into_iter()
            .map(|choice| {
                let label = if choice.saved.is_empty() {
                    LOGOUT_SHELL
                } else if choice.oauth {
                    LOGOUT_OAUTH
                } else {
                    LOGOUT_API_KEY
                };
                (
                    choice.name.clone(),
                    Some(LoginTag::Credential(label, choice.in_use)),
                )
            })
            .collect(),
        KeyStep::Method => onboarding
            .methods()
            .iter()
            .map(|m| (m.label().to_string(), None))
            .collect(),
        KeyStep::Subscription => onboarding
            .subscription_matches()
            .into_iter()
            .map(|s| (s.name.clone(), Some(LoginTag::Configured(s.configured))))
            .collect(),
        KeyStep::Local => onboarding
            .local_matches()
            .into_iter()
            .map(|l| (l.name.clone(), Some(LoginTag::Configured(l.configured))))
            .collect(),
        _ => onboarding
            .matches()
            .into_iter()
            .map(|p| (p.name.clone(), Some(LoginTag::Configured(p.configured))))
            .collect(),
    }
}

/// The window of `rows` that keeps the selection in view — `max` rows,
/// [`list_window`] riding the selection on the middle one — as how many rows
/// it hides above, its rows (the selected one marked) and how many it hides
/// below. `rows` is never empty here.
fn login_window(
    rows: &[(String, Option<LoginTag>)],
    selected: usize,
    max: usize,
    width: u16,
) -> (usize, Vec<Line<'static>>, usize) {
    let selected = selected.min(rows.len() - 1);
    let (above, range, below) = list_window(rows.len(), selected, max);
    let lines = rows[range.clone()]
        .iter()
        .zip(range)
        .map(|((name, status), i)| login_row(name, *status, i == selected, width))
        .collect();
    (above, lines, below)
}

/// The rows of whichever list the current step shows, windowed to keep the
/// selection **centered** and capped at [`LOGIN_MENU_MAX_ROWS`], or a single
/// placeholder when the filter matches nothing. Its length is what the page
/// height counts, so the reserved and the painted rows agree.
fn login_list_lines(onboarding: &KeyOnboarding, width: u16) -> Vec<Line<'static>> {
    let rows = login_rows(onboarding);
    if rows.is_empty() {
        let placeholder = match onboarding.step {
            KeyStep::Subscription => LOGIN_NO_SUBSCRIPTION_MATCH,
            KeyStep::Local => LOGIN_NO_LOCAL_MATCH,
            _ => LOGIN_NO_MATCH,
        };
        return vec![model_placeholder_row(
            placeholder,
            model_meta_color(),
            width,
        )];
    }
    let (_, lines, _) = login_window(
        &rows,
        onboarding.selected,
        usize::from(LOGIN_MENU_MAX_ROWS),
        width,
    );
    lines
}

/// How many rows the current list step offers — the `(n/total)` counter's total.
fn login_list_len(onboarding: &KeyOnboarding) -> usize {
    match onboarding.step {
        KeyStep::Logout => onboarding.logout_matches().len(),
        KeyStep::Method => onboarding.methods().len(),
        KeyStep::Subscription => onboarding.subscription_matches().len(),
        KeyStep::Local => onboarding.local_matches().len(),
        _ => onboarding.matches().len(),
    }
}

/// The `(selected+1/total)` counter under a `/login` list
/// ([`list_counter_line`], hanging under the names), or a blank line when
/// nothing is selectable.
fn login_counter_line(onboarding: &KeyOnboarding) -> Line<'static> {
    let len = login_list_len(onboarding);
    if len == 0 {
        return Line::default();
    }
    list_counter_line(onboarding.selected.min(len - 1), len)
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
fn device_page_lines(
    device: &DeviceLogin,
    onboarding: &KeyOnboarding,
    width: u16,
) -> Vec<Line<'static>> {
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
        // The account list can shed its detail. Repeat it near the link
        // so a user on a short terminal sees billing terms before approval.
        if browser
            && let Some(choice) = onboarding
                .subscriptions
                .iter()
                .find(|s| s.id == device.provider_id)
            && !choice.description.is_empty()
        {
            blocks.push(model_wrapped_rows(
                &choice.description,
                model_meta_color(),
                width,
            ));
        }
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

    login_page(blocks, width)
}

/// A titled **question** — the method root and the sign-in method choice:
/// the `title` over the `answers` in the lists' row dress (no status: the
/// rows are the answers, not things that can be configured), over the
/// `hint`. Rule, title, gap, rows, gap, hint, rule, built as blocks like the
/// sign-in page.
///
/// **No `❯` filter and no counter.** A handful of rows is a question, not a
/// list to search. On a terminal too short for the page, the gaps, the rules
/// and the rows yield before the title does — the compact rungs every
/// picker sheds to ([`compact_page`]), the title in the search line's seat,
/// the `/usage` page's rule — so the page always fits and nothing flows.
fn question_page_lines(
    title: &str,
    answers: &[(String, Option<LoginTag>)],
    selected: usize,
    hint: &str,
    width: u16,
    height: u16,
) -> Vec<Line<'static>> {
    let title = login_title(title, width);
    let hint = model_placeholder_row(hint, model_meta_color(), width);
    let whole = || {
        let (_, rows, _) = login_window(answers, selected, answers.len(), width);
        login_page(vec![vec![title.clone()], rows, vec![hint.clone()]], width)
    };
    let compact = || {
        compact_page(
            height,
            &title,
            &|max| login_window(answers, selected, max, width),
            std::slice::from_ref(&hint),
            width,
        )
    };
    first_page_that_fits(height, &[&whole, &compact])
}

/// The method root ([`KeyStep::Method`]): `Select login method` over the
/// three ways in — an account, an API key, a local model — over the root's
/// hint ([`question_page_lines`]). The user's mock; the sign-in method
/// choice is its twin.
fn method_page_lines(onboarding: &KeyOnboarding, width: u16, height: u16) -> Vec<Line<'static>> {
    question_page_lines(
        LOGIN_METHOD_TITLE,
        &login_rows(onboarding),
        onboarding.selected,
        LOGIN_METHOD_HINT,
        width,
        height,
    )
}

/// The sign-in method choice ([`KeyStep::SigninMethod`], `docs/providers/chatgpt.md`):
/// a `Select {subscription} login method:` title over the ways in the chosen
/// subscription offers — `Browser login (default)` / `Device code login
/// (headless)` — over the root's hint ([`question_page_lines`]): the page
/// exists so the row's Enter can ask rather than silently opening one flow
/// and hiding the other. The shape `smoke.sh` Phase 119 reads back.
fn signin_method_page_lines(
    onboarding: &KeyOnboarding,
    width: u16,
    height: u16,
) -> Vec<Line<'static>> {
    let name = onboarding
        .chosen_subscription()
        .map_or("", |s| s.name.as_str());
    // A subscription's name is the file's to choose; `login_title` `…`-cuts
    // one that would spill past the frame and take the rule with it.
    let title =
        format!("{LOGIN_SIGNIN_METHOD_TITLE_PREFIX}{name}{LOGIN_SIGNIN_METHOD_TITLE_SUFFIX}");
    let answers: Vec<(String, Option<LoginTag>)> = onboarding
        .signin_method_labels()
        .into_iter()
        .map(|label| (label, None))
        .collect();
    question_page_lines(
        &title,
        &answers,
        onboarding.selected,
        LOGIN_SIGNIN_METHOD_HINT,
        width,
        height,
    )
}

/// A framed `/login` page built from content **blocks**: top rule, each
/// non-empty block separated by exactly one blank row, bottom rule — no blank
/// row hugs either rule (`docs/architecture/view-flow.md` *The frame hugs its content*).
///
/// An empty block contributes nothing at all, which is what lets a page grow
/// and shrink without leaving a band of blanks behind — the sign-in page
/// before its code has arrived, the key page of a provider the file describes
/// in no words.
fn login_page(blocks: Vec<Vec<Line<'static>>>, width: u16) -> Vec<Line<'static>> {
    let mut lines = vec![model_rule(width)];
    for (i, block) in blocks.into_iter().filter(|b| !b.is_empty()).enumerate() {
        if i > 0 {
            lines.push(Line::default());
        }
        lines.extend(block);
    }
    lines.push(model_rule(width));
    lines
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
    login_page(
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

/// A `/login` list page: top rule, the `❯` filter, gap, the windowed list
/// (the `→` under the `❯`), a `(n/total)` counter hanging under the names,
/// gap, the step's dim hint rows, bottom rule — no blank row hugs either rule
/// (`docs/architecture/view-flow.md` *The frame hugs its content*) — or, on a terminal too
/// short for that, the family's **compact** page: three rows of the list
/// between the reserved overflow slots ([`model_compact_list`]), the counter
/// and the where-keys-are-saved note yielding, so the filter, the
/// highlighted row and the key hint stay on screen (`docs/architecture/view-flow.md` *A
/// page that sheds rows before it flows*). A list the filter emptied has
/// nothing to compact.
///
/// **No title.** The three lists below the root used to repeat the method
/// row that opened them as a cyan heading, which said nothing the rows and
/// the hint under them don't — and cost every row two lines of a region that
/// is already sharing the terminal with a running turn. The root is the one
/// `/login` page that asks its question in words ([`method_page_lines`]).
fn list_page_lines(onboarding: &KeyOnboarding, width: u16, height: u16) -> Vec<Line<'static>> {
    let hint = match onboarding.step {
        KeyStep::Subscription => LOGIN_SUBSCRIPTION_HINT,
        KeyStep::Local => LOGIN_LOCAL_HINT,
        KeyStep::Logout => LOGOUT_HINT,
        _ => LOGIN_PROVIDER_HINT,
    };
    let filter = login_prompt_line(Line::from(onboarding.query.clone()));
    // Placed, not wrapped: `wrap_text` is the *message* wrapper and collapses
    // runs of whitespace, which is exactly the double space separating one
    // `{key} {thing}` pair from the next. Too wide, it gives up whole clauses
    // from the front and keeps the key that goes back ([`terse_hint_row`]).
    let hint = terse_hint_row(hint, width);
    use super::model_view::{
        Description, compact_page_with_header, model_description_rows, picker_header, picker_page,
    };
    let header = if onboarding.step == KeyStep::Logout {
        picker_header(LOGOUT_TITLE, LOGOUT_SUBTITLE, width)
    } else {
        Vec::new()
    };
    let logout_detail = onboarding.highlighted_logout().map(|choice| {
        match (&choice.exported, choice.saved.is_empty()) {
            (Some(var), true) => format!("{LOGOUT_UNSET} {var} {LOGOUT_RESTART}"),
            (Some(var), false) => format!("{LOGOUT_OVERRIDE} {var}."),
            (None, _) => choice.saved.join(", "),
        }
    });
    let detail = if onboarding.step == KeyStep::Subscription {
        onboarding
            .highlighted_subscription()
            .map(|s| s.description.as_str())
            .filter(|text| !text.is_empty())
    } else {
        logout_detail.as_deref()
    };
    let whole = |layout| {
        let mut body = vec![Line::default()];
        body.extend(login_list_lines(onboarding, width));
        // The counter takes a row only when something is selectable; with
        // nothing matched it collapsed to a blank line stacked on the gap
        // below it (the `/model` picker's placeholder rule).
        if login_list_len(onboarding) > 0 {
            body.push(login_counter_line(onboarding));
        }
        body.push(Line::default());
        // Wrapped, not clipped: the `.env` path — where the secret is stored
        // — is the tail, so it was the first thing a narrow terminal lost. It
        // sits below the cursor's search row, so nothing moves above.
        let note = if onboarding.step == KeyStep::Provider {
            model_wrapped_rows(
                &format!("{LOGIN_PROVIDER_HINT_PREFIX}{}", onboarding.env_path),
                model_meta_color(),
                width,
            )
        } else if let (Some(detail), Some(layout)) = (detail, layout) {
            let mut rows = model_description_rows(detail, layout, width);
            rows.push(Line::default());
            rows
        } else {
            Vec::new()
        };
        body.extend(note);
        body.push(hint.clone());
        picker_page(&header, &filter, body, width)
    };
    let rows = login_rows(onboarding);
    // A filter matching nothing puts its placeholder in the list's place.
    let block = if rows.is_empty() {
        login_list_lines(onboarding, width)
    } else {
        Vec::new()
    };
    let window = |max| {
        if rows.is_empty() {
            placeholder_window(&block, max)
        } else {
            login_window(&rows, onboarding.selected, max, width)
        }
    };
    let compact = || compact_page(height, &filter, &window, std::slice::from_ref(&hint), width);
    let full = || whole(Some(Description::Wrapped));
    let short = || whole(Some(Description::OneRow));
    if header.is_empty() {
        if detail.is_some() {
            return first_page_that_fits(height, &[&full, &short, &|| whole(None), &compact]);
        }
        return first_page_that_fits(height, &[&full, &compact]);
    }
    first_page_that_fits(
        height,
        &[
            &full,
            &short,
            &|| {
                compact_page_with_header(
                    &header,
                    &filter,
                    &window,
                    std::slice::from_ref(&hint),
                    width,
                )
            },
            &compact,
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
            Some(device) => device_page_lines(device, onboarding, width),
            // Unreachable in practice (the step and the page open together),
            // but a torn-down page must never paint a frameless void: the
            // frame alone, with nothing to hug.
            None => vec![model_rule(width), model_rule(width)],
        },
        KeyStep::Key => {
            let chosen = onboarding.chosen_provider();
            let name = chosen.map_or("the provider", |c| c.name.as_str());
            login_page(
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
