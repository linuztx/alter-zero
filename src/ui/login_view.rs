//! The inline `/login` onboarding — the method root, the account list, the
//! sign-in method choice an account with two ways in puts first, the sign-in
//! page, the API-key provider list and its masked key field, the local server
//! list and its address page — and the `/logout` picker over the same list,
//! which ends on `archive_view`'s safe confirmation. See `docs/llm/llm.md`,
//! `docs/providers/copilot.md`, `docs/providers/chatgpt.md`,
//! `docs/providers/local-models.md` and `docs/providers/logout.md`.
//!
//! Built from its siblings: every list is `/skills`' page
//! ([`StatusListPage`]), the two questions wear the lists' header over the
//! `/archive` page's numbered answers ([`answer_line`]), and the code to type
//! sits in the boxed pages' box ([`value_box`]).

use crate::app::{LocalChoice, LogoutChoice, ProviderChoice, ServerPage};

use super::archive_view::answer_line;
use super::donate_view::value_box;
use super::header::page_title_line;
use super::model_view::{
    ListRows, RowStatus, StatusColumns, StatusListPage, StatusRow, compact_page,
    first_page_that_fits, framed_page, list_window, model_linked_rows, model_placeholder_row,
    model_rule, model_wrapped_rows, picker_header, search_field, spoken_hint_row, terse_hint_row,
    visible_query,
};
use super::theme::*;
use super::wrap::{cols, ellipsize, spans_cols};
use super::*;

/// A `/login` field's `❯` line: the prompt then `text` (the masked key, a
/// server's address or token), in the search line's shape.
fn login_prompt_line(text: Line<'static>) -> Line<'static> {
    let Line { mut spans, .. } = text;
    let mut out = vec![
        Span::raw(MODEL_INDENT),
        Span::styled(MODEL_PROMPT, Style::new().fg(model_selected_color())),
    ];
    out.append(&mut spans);
    Line::from(out)
}

/// Whether this session can reach what a row names: `✔ configured` when a
/// key, a token or an address already resolves, `◯ unconfigured` when none
/// does.
///
/// Spelling the negative out is the point. The row used to carry a green ✓
/// when configured and *nothing at all* when not, so "no key yet" had to be
/// read off the absence of a mark — the one question a sign-in list is opened
/// to answer, answered by a blank.
fn configured_status(configured: bool) -> RowStatus {
    let (mark, mark_color, words) = if configured {
        (
            LOGIN_CONFIGURED_MARK,
            model_active_color(),
            LOGIN_CONFIGURED_LABEL,
        )
    } else {
        (
            LOGIN_UNCONFIGURED_MARK,
            model_meta_color(),
            LOGIN_UNCONFIGURED_LABEL,
        )
    };
    RowStatus {
        mark,
        mark_color,
        words: words.into(),
        words_color: model_meta_color(),
    }
}

/// A row of a `/login` list: the name, whether it is configured, and what the
/// provider file says of it. That description steers the search too, and
/// shows while the row is highlighted, so what an unofficial sign-in risks is
/// read before Enter.
fn credential_row(name: &str, configured: bool, description: &str) -> StatusRow {
    StatusRow {
        group: None,
        name: name.into(),
        status: configured_status(configured),
        title: name.into(),
        description: description.into(),
    }
}

/// What a `/logout` row says a credential is — its kind, then whether the
/// session's model runs on it — in the dim of any fact, with no mark.
fn logout_status(choice: &LogoutChoice) -> RowStatus {
    let kind = if choice.saved.is_empty() {
        LOGOUT_SHELL
    } else if choice.oauth {
        LOGOUT_OAUTH
    } else {
        LOGOUT_API_KEY
    };
    RowStatus {
        mark: "",
        mark_color: model_meta_color(),
        words: if choice.in_use {
            format!("{kind}{FOOTER_SEPARATOR}{LOGOUT_IN_USE}")
        } else {
            kind.into()
        },
        words_color: model_meta_color(),
    }
}

/// Which `variable` of which file holds an answer, worded alike where the key
/// page is about to save one and where `/logout` would remove it.
fn saved_as(variable: &str, env_path: &str) -> String {
    format!("{LOGIN_SAVED_AS} {variable} {LOGIN_SAVED_IN} {env_path}")
}

/// A row of the `/logout` list, described by where the credential signing out
/// removes is saved, or by the shell copy it cannot remove.
fn logout_row(choice: &LogoutChoice, env_path: &str) -> StatusRow {
    StatusRow {
        group: None,
        name: choice.name.clone(),
        status: logout_status(choice),
        title: choice.name.clone(),
        description: match (&choice.exported, choice.saved.is_empty()) {
            (Some(var), true) => format!("{LOGOUT_UNSET} {var} {LOGOUT_RESTART}"),
            (Some(var), false) => format!("{LOGOUT_OVERRIDE} {var}."),
            (None, _) => saved_as(&choice.saved.join(", "), env_path),
        },
    }
}

/// The rows the open list's search leaves, and the columns the whole list
/// seats them by.
fn list_rows(onboarding: &KeyOnboarding) -> (Vec<StatusRow>, StatusColumns) {
    fn columns<'a>(names: impl Iterator<Item = &'a String>, status: usize) -> StatusColumns {
        StatusColumns {
            name: names.map(|name| cols(name)).max().unwrap_or(0),
            status,
        }
    }
    // Either state fits the column, so signing in never moves one.
    let configured = configured_status(false).cols();
    match onboarding.step {
        KeyStep::Subscription => (
            onboarding
                .subscription_matches()
                .into_iter()
                .map(|s| credential_row(&s.name, s.configured, &s.description))
                .collect(),
            columns(onboarding.subscriptions.iter().map(|s| &s.name), configured),
        ),
        KeyStep::Local => (
            onboarding
                .local_matches()
                .into_iter()
                .map(|l| credential_row(&l.name, l.configured, &l.description))
                .collect(),
            columns(onboarding.locals.iter().map(|l| &l.name), configured),
        ),
        KeyStep::Logout => (
            onboarding
                .logout_matches()
                .into_iter()
                .map(|choice| logout_row(choice, &onboarding.env_path))
                .collect(),
            columns(
                onboarding.logouts.iter().map(|choice| &choice.name),
                onboarding
                    .logouts
                    .iter()
                    .map(|choice| logout_status(choice).cols())
                    .max()
                    .unwrap_or(0),
            ),
        ),
        _ => (
            onboarding
                .matches()
                .into_iter()
                .map(|p| credential_row(&p.name, p.configured, &p.description))
                .collect(),
            columns(onboarding.providers.iter().map(|p| &p.name), configured),
        ),
    }
}

/// `hint`'s clauses for what the keys do now: Esc clears a search before it
/// leaves the list, a lone match has nowhere to move, and with none only Esc
/// does anything. Too wide, whole clauses give way from the front
/// ([`terse_hint_row`]).
fn list_hint(hint: &'static str, matches: usize, query: &str, width: u16) -> Line<'static> {
    let mut clauses: Vec<&str> = hint.split(TERSE_HINT_SEPARATOR).collect();
    if !query.is_empty()
        && let Some(esc) = clauses.last_mut()
    {
        *esc = LOGIN_CLEAR_HINT;
    }
    let idle = match matches {
        0 => clauses.len() - 1,
        1 => 1,
        _ => 0,
    };
    terse_hint_row(&clauses[idle..].join(TERSE_HINT_SEPARATOR), width)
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

/// A secret as its `❯` field shows it: a [`LOGIN_MASK_CHAR`] per character,
/// as many as the row holds beside the caret ([`visible_query`]) — a key is
/// longer than most terminals are wide.
pub(super) fn masked(secret: &str, width: u16) -> String {
    let dots = LOGIN_MASK_CHAR.to_string().repeat(secret.chars().count());
    visible_query(&dots, width).to_string()
}

/// The `/login` key field: the secret [`masked`], or a dim placeholder when
/// empty — the plaintext key never touches the screen.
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
        Span::styled(
            masked(&onboarding.key_input, width),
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
    let mut blocks: Vec<Vec<Line<'static>>> = vec![vec![page_title_line(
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
        instruction.extend(model_wrapped_rows(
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
    let failed = matches!(device.status, DeviceStatus::Failed(_));
    if let Some(code) = device.code() {
        // Lit while it is good for something; a failed sign-in leaves it to
        // compare with the provider's page, and no more.
        blocks.push(value_box(code, None, !failed, width));
    }
    blocks.push(device_status_lines(device, width));
    // Only what the page takes now: `c` is offered once there is something
    // to copy ([`DeviceLogin::copy_target`]).
    let hint = if failed {
        DEVICE_FAILED_HINT
    } else if device.copy_target().is_none() {
        DEVICE_STARTING_HINT
    } else if browser {
        DEVICE_LINK_HINT
    } else {
        DEVICE_HINT
    };
    blocks.push(vec![terse_hint_row(hint, width)]);
    framed_page(blocks, width)
}

/// One answer to a `/login` question: its label, how much of it is set up
/// already, and what shows under the answers while it is highlighted.
struct Answer {
    label: String,
    status: Option<RowStatus>,
    detail: Vec<Line<'static>>,
}

/// The answers, numbered like every menu's ([`answer_line`]), their statuses
/// in one column past the widest label. The label is what is being chosen, so
/// a narrow terminal gives up the statuses' words, then their marks, before
/// it cuts one.
fn answer_rows(answers: &[Answer], selected: usize, width: u16) -> Vec<Line<'static>> {
    let widest = |of: &dyn Fn(&Answer) -> usize| answers.iter().map(of).max().unwrap_or(0);
    let label = widest(&|answer| cols(&answer.label));
    let whole = widest(&|answer| answer.status.as_ref().map_or(0, RowStatus::cols));
    let mark = widest(&|answer| answer.status.as_ref().map_or(0, |s| cols(s.mark)));
    // What is left of a row past its marker, its number and the labels.
    let head = spans_cols(&answer_line(0, "", false, width).spans);
    let room = usize::from(width).saturating_sub(head + label);
    let form = if room >= SETTINGS_VALUE_GAP + whole {
        Some((SETTINGS_VALUE_GAP, true))
    } else {
        (room > mark).then_some((1, false))
    };
    answers
        .iter()
        .enumerate()
        .map(|(i, answer)| {
            let mut line = answer_line(i, &answer.label, i == selected, width);
            if let (Some(status), Some((gap, with_words))) = (&answer.status, form) {
                let pad = label - cols(&answer.label) + gap;
                line.push_span(Span::raw(" ".repeat(pad)));
                line.extend(status.spans(with_words));
            }
            line
        })
        .collect()
}

/// A titled **question** — the method root and the sign-in method choice: the
/// lists' header over numbered `answers`, the highlighted one's detail, and
/// the `hint`, one blank row apart. The header is the lists' so that stepping
/// through the flow moves nothing above the rows.
///
/// **No `❯` filter and no counter.** A handful of rows is a question, not a
/// list to search. On a terminal too short for the page the detail yields
/// first, then it sheds to the compact rungs every picker does
/// ([`compact_page`]), the title in the search line's seat — the `/usage`
/// page's rule — so the page always fits and nothing flows.
fn question_page_lines(
    title: &str,
    subtitle: &str,
    answers: &[Answer],
    selected: usize,
    hint: &str,
    width: u16,
    height: u16,
) -> Vec<Line<'static>> {
    let title_line = page_title_line(title, width);
    let header = if subtitle.is_empty() {
        vec![title_line.clone()]
    } else {
        picker_header(title, subtitle, width)
    };
    let rows = answer_rows(answers, selected, width);
    let hint = terse_hint_row(hint, width);
    let page = |detail: &[Line<'static>]| {
        framed_page(
            vec![
                header.clone(),
                rows.clone(),
                detail.to_vec(),
                vec![hint.clone()],
            ],
            width,
        )
    };
    let detail = answers
        .get(selected)
        .map_or(&[][..], |answer| answer.detail.as_slice());
    let window = |max| {
        let (above, range, below) = list_window(rows.len(), selected, max);
        (above, rows[range].to_vec(), below)
    };
    first_page_that_fits(
        height,
        &[&|| page(detail), &|| page(&[]), &|| {
            compact_page(
                height,
                &title_line,
                &window,
                std::slice::from_ref(&hint),
                width,
            )
        }],
    )
}

/// As many of `names` as `room` columns hold, the rest counted — `A, B and
/// C`, else `A, B and 4 more` — and never fewer than one of them.
fn names_that_fit(names: &[&str], room: usize) -> String {
    let naming = |shown: usize| match (names.len() - shown, names.split_last()) {
        (0, Some((last, []))) => (*last).to_string(),
        (0, Some((last, rest))) => format!("{} and {last}", rest.join(", ")),
        (more, _) => format!("{} and {more} more", names[..shown].join(", ")),
    };
    (1..=names.len())
        .rev()
        .map(naming)
        .find(|text| cols(text) <= room)
        .unwrap_or_else(|| naming(1.min(names.len())))
}

/// The method root ([`KeyStep::Method`]): the three ways in — an account, an
/// API key, a local model — each saying how many of its own are configured,
/// and under them what the highlighted one signs in to. The labels alone left
/// "which of these is my ChatGPT plan?" to be found by trying them.
fn method_page_lines(onboarding: &KeyOnboarding, width: u16, height: u16) -> Vec<Line<'static>> {
    let room = usize::from(width).saturating_sub(cols(MODEL_INDENT));
    let answers: Vec<Answer> = onboarding
        .methods()
        .iter()
        .map(|&method| {
            let choices = onboarding.method_choices(method);
            let configured = choices.iter().filter(|(_, configured)| *configured).count();
            let mut status = configured_status(configured > 0);
            if configured > 0 {
                status.words = format!("{configured} {LOGIN_CONFIGURED_LABEL}");
            }
            let names: Vec<&str> = choices.iter().map(|(name, _)| *name).collect();
            let (status, detail) = if names.is_empty() {
                (None, LOGIN_NONE_DECLARED.into())
            } else {
                (Some(status), names_that_fit(&names, room))
            };
            Answer {
                label: method.label().into(),
                status,
                // One row whatever the names are, so ↑/↓ never move the page.
                detail: vec![model_placeholder_row(&detail, model_meta_color(), width)],
            }
        })
        .collect();
    question_page_lines(
        LOGIN_METHOD_TITLE,
        LOGIN_METHOD_SUBTITLE,
        &answers,
        onboarding.selected,
        LOGIN_METHOD_HINT,
        width,
        height,
    )
}

/// The sign-in method choice ([`KeyStep::SigninMethod`], `docs/providers/chatgpt.md`):
/// the ways in the chosen account offers — `Browser login (default)` /
/// `Device code login (headless)` — under its name and description, the
/// highlighted one saying what it will ask for. The page exists so the row's
/// Enter can ask rather than silently opening one flow and hiding the other.
/// The shape `smoke.sh` Phase 119 reads back.
fn signin_method_page_lines(
    onboarding: &KeyOnboarding,
    width: u16,
    height: u16,
) -> Vec<Line<'static>> {
    let (name, description) = onboarding
        .chosen_subscription()
        .map_or(("", ""), |s| (s.name.as_str(), s.description.as_str()));
    let answers: Vec<Answer> = onboarding
        .signin_kinds()
        .iter()
        .zip(onboarding.signin_method_labels())
        .map(|(kind, label)| Answer {
            label,
            status: None,
            detail: model_wrapped_rows(
                match kind {
                    SigninKind::BrowserLink => LOGIN_BROWSER_DETAIL,
                    SigninKind::DeviceCode => LOGIN_DEVICE_DETAIL,
                },
                model_meta_color(),
                width,
            ),
        })
        .collect();
    question_page_lines(
        &format!("{LOGIN_SIGNIN_METHOD_TITLE_PREFIX}{name}{LOGIN_SIGNIN_METHOD_TITLE_SUFFIX}"),
        description,
        &answers,
        onboarding.selected,
        LOGIN_SIGNIN_METHOD_HINT,
        width,
        height,
    )
}

/// A form's header: what it asks for, over the variable the answer is saved
/// under and the file it lands in — what a careful reader wants to know
/// before pasting a secret. The title alone when nothing is saved: an address
/// its provider block fixes.
fn form_header(
    title: &str,
    variable: Option<&str>,
    env_path: &str,
    width: u16,
) -> Vec<Line<'static>> {
    variable.map_or_else(
        || vec![page_title_line(title, width)],
        |variable| picker_header(title, &saved_as(variable, env_path), width),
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
/// Empty when the file names neither: a provider with nothing to add has no
/// such block, never a band of blanks.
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
            Span::styled(masked(&page.token, width), typed)
        }
    } else if !page.address.is_empty() {
        Span::styled(visible_query(&page.address, width).to_string(), typed)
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
/// blocks: the title over where the answer is saved, what the server is (or,
/// on the token step, the server's own ask), the field, the test's status,
/// and the hint — each block one blank row from the next, an empty one
/// contributing nothing.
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
    let variable = if page.asks_for_token() {
        Some(choice.token_env.as_str())
    } else {
        choice.host_env.as_deref()
    };
    framed_page(
        vec![
            form_header(
                &login_server_prompt(&choice.name, page.asks_for_token()),
                variable,
                &onboarding.env_path,
                width,
            ),
            about,
            vec![server_field(choice, page, width)],
            server_status_lines(page, width),
            vec![spoken_hint_row(hint, width)],
        ],
        width,
    )
}

/// A `/login` or `/logout` list — `/skills`' page ([`StatusListPage`]) over
/// accounts, providers, servers or saved credentials: what is being chosen
/// over where the choice is saved, the search line saying what it searches,
/// the names with their statuses in one column, and the highlighted one
/// described beside them, or under them on a narrow terminal.
fn list_page_lines(onboarding: &KeyOnboarding, width: u16, height: u16) -> Vec<Line<'static>> {
    let saved = |what: &str| format!("{what} {} {LOGIN_SAVED_REACH}", onboarding.env_path);
    // With nothing typed an empty list is the provider file's doing.
    let missing = |no_match| {
        if onboarding.query.is_empty() {
            LOGIN_NONE_DECLARED
        } else {
            no_match
        }
    };
    let (title, subtitle, suggestion, empty, hint) = match onboarding.step {
        KeyStep::Subscription => (
            LOGIN_ACCOUNT_TITLE,
            saved(LOGIN_ACCOUNT_SAVED),
            LOGIN_SEARCH_PLACEHOLDER,
            missing(LOGIN_NO_ACCOUNT_MATCH),
            LOGIN_SUBSCRIPTION_HINT,
        ),
        KeyStep::Local => (
            LOGIN_LOCAL_TITLE,
            saved(LOGIN_LOCAL_SAVED),
            LOGIN_SEARCH_PLACEHOLDER,
            missing(LOGIN_NO_LOCAL_MATCH),
            LOGIN_LOCAL_HINT,
        ),
        KeyStep::Logout => (
            LOGOUT_TITLE,
            LOGOUT_SUBTITLE.into(),
            LOGOUT_SEARCH_PLACEHOLDER,
            LOGIN_NO_MATCH,
            LOGOUT_HINT,
        ),
        _ => (
            LOGIN_PROVIDER_TITLE,
            saved(LOGIN_PROVIDER_SAVED),
            LOGIN_SEARCH_PLACEHOLDER,
            missing(LOGIN_NO_MATCH),
            LOGIN_PROVIDER_HINT,
        ),
    };
    let (rows, columns) = list_rows(onboarding);
    StatusListPage {
        header: picker_header(title, &subtitle, width),
        search: search_field(&onboarding.query, suggestion, width),
        hint: list_hint(hint, rows.len(), &onboarding.query, width),
        rows,
        selected: onboarding.selected,
        columns,
        listed: ListRows::fixed(LOGIN_MENU_MAX_ROWS),
        preview_cols: SKILLS_PREVIEW_MIN_COLS,
        under_title: None,
        empty: vec![model_placeholder_row(empty, model_meta_color(), width)],
    }
    .lines(width, height)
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
/// [`method_page_lines`], the three lists below it and `/logout`'s share
/// [`list_page_lines`], the sign-in method choice is
/// [`signin_method_page_lines`], the device page is [`device_page_lines`],
/// and the key step is an `Enter your {provider} API key` title over where the
/// key is saved ([`form_header`]), what the provider file says the provider
/// *is* ([`provider_about_lines`] — omitted when it says nothing), the masked
/// `❯` field, and a dim `Enter to save · Esc to go back` hint. What
/// [`render_key_onboarding`] paints (bottom-anchored) and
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
                    form_header(
                        &login_key_prompt(name),
                        chosen.map(|c| c.env_var.as_str()),
                        &onboarding.env_path,
                        width,
                    ),
                    chosen.map_or_else(Vec::new, |c| provider_about_lines(c, width)),
                    vec![login_key_field(onboarding, width)],
                    vec![spoken_hint_row(LOGIN_KEY_HINT, width)],
                ],
                width,
            )
        }
        KeyStep::Server => server_page_lines(onboarding, width),
    }
}

/// Render the **inline** `/login` or `/logout` flow into the live region, in
/// place of the composer. Every step shares the `/model` picker's framed look
/// — bottom-anchored like every framed view (`docs/architecture/view-flow.md`). Pure —
/// `render_live` paints this. See `docs/llm/llm.md` and `docs/providers/copilot.md`.
pub fn render_key_onboarding(area: Rect, buf: &mut Buffer, onboarding: &KeyOnboarding) {
    super::view_flow::render_framed_tail(
        area,
        buf,
        key_onboarding_lines(onboarding, area.width, area.height),
    );
}
