//! The `/login` flow's boundary half: opening it with the choices the file
//! and the key store between them decide, running a subscription's device
//! sign-in — or a local server's connection test — on a worker, and
//! persisting what it mints or what passed. See `docs/providers/copilot.md`,
//! `docs/llm/llm.md`, `docs/providers/local-models.md` and the shared
//! credential picker's sign-out path in `docs/providers/logout.md`.

use alter_zero::app::{LogoutChoice, ServerTest, SigninKind, ToastKind};
use alter_zero::llm;
use alter_zero::stream::CancelToken;

use super::Session;
use super::workers::{DeviceEvent, spawn_server_test, spawn_signin};

/// The toast a copied device code raises — the `/copy` confirmation's sibling,
/// worded for what was actually copied.
const CODE_COPIED_NOTICE: &str = "Copied the code to clipboard";

impl Session<'_> {
    /// `/login` (`docs/llm/llm.md`): open the inline onboarding, its three lists
    /// built from the provider file — the subscriptions signed in to, the
    /// providers keyed, and the local servers pointed at — each row's ✓
    /// reflecting real resolution. The hint names the real `.env` path. The
    /// file is re-read first, so a provider added to it since startup is a
    /// row already (`docs/providers/user-providers.md`).
    pub(crate) fn open_key_onboarding(&mut self) {
        self.reload_providers();
        let providers = self.models.provider_choices();
        let subscriptions = self.models.subscription_choices();
        let locals = self.models.local_choices();
        let env_path = self.models.env_path_display().to_string();
        self.app
            .open_key_onboarding(providers, subscriptions, locals, env_path);
    }

    /// Only credential names cross into the picker. Re-read both files so a
    /// token rotated since startup is the one the confirmation covers.
    pub(crate) fn open_logout(&mut self) {
        self.reload_providers();
        match self.models.logout_choices() {
            Ok(rows) if rows.is_empty() => {
                self.toast("No saved sign-ins — run /login to add one", ToastKind::Info)
            }
            Ok(rows) => self.app.open_logout(rows, self.models.env_path_display()),
            Err(reason) => self.toast(reason, ToastKind::Error),
        }
    }

    /// Only report success after the store accepted the confirmed change.
    pub(crate) fn logout(&mut self, choice: &LogoutChoice) {
        let offline = match self.models.logout(choice) {
            Ok(offline) => offline,
            Err(reason) => {
                self.toast(reason, ToastKind::Error);
                return;
            }
        };
        if offline {
            self.app.set_thinking(None);
            self.app.set_speed(None);
            self.sync_backend_info();
            // The demo is a fallback, not a pick: a kept record stays, and
            // a conversation started from here is saved as the demo's
            // (docs/sessions/session-model.md).
            self.record_session_model(false);
        }
        self.rescan_skills();
        let notice = if let Some(var) = &choice.exported {
            format!("Removed saved copy — unset {var} in your shell and restart")
        } else if offline {
            format!(
                "Signed out of {} — offline demo · /model to switch",
                choice.name
            )
        } else {
            format!("Signed out of {}", choice.name)
        };
        self.toast(notice, ToastKind::Info);
    }

    /// Enter on a local server's page: test the connection on a worker — the
    /// server's model listing, fetched the way `/model` will fetch it — before
    /// anything is saved. An address that is no URL at all is answered at
    /// once, with no request made. See `docs/providers/local-models.md`.
    pub(crate) fn test_local_server(&mut self, provider: &str, test: ServerTest) {
        self.cancel_device_login();
        let Some((name, example, cfg)) = self.models.local_test_config(provider, &test) else {
            let verdict =
                llm::local::Verdict::Failed(format!("{provider} is no longer a provider."));
            self.finish_server_test(&test, verdict);
            return;
        };
        let Some(label) = llm::local::server_label(&cfg.api_base) else {
            let verdict = llm::local::unusable_address(&test.host, &example);
            self.finish_server_test(&test, verdict);
            return;
        };
        let cancel = CancelToken::new();
        self.device_cancel = Some(cancel.clone());
        spawn_server_test(cfg, name, label, test, cancel, self.device_tx.clone());
    }

    /// A connection test's verdict reached the page. A pass closes the flow
    /// and saves what passed — the address, and a token typed for it — to the
    /// same `.env` store a pasted key lands in, so `/model`, the ✓ and the
    /// next launch all find it; anything else the page shows itself. An
    /// answer to a test the page moved on from changes nothing.
    fn finish_server_test(&mut self, test: &ServerTest, verdict: llm::local::Verdict) {
        // The page changed either way, and nothing else schedules its frame:
        // a test has no ticking chain of its own, unlike a sign-in's
        // countdown.
        self.frame.schedule_frame();
        let Some(save) = self.app.finish_server_test(test, verdict) else {
            return;
        };
        self.cancel_device_login();
        for (var, value) in &save.env {
            if let Err(reason) = self.models.save_api_key(var, value) {
                self.toast(reason, ToastKind::Error);
                return;
            }
        }
        // A shell that exports the variable keeps the session where it
        // points, whatever passed here: say so rather than confirm a
        // connection the session will not use.
        let overridden: Vec<String> = save
            .env
            .iter()
            .filter(|(var, value)| self.models.exported_overrides(&save.provider, var, value))
            .map(|(var, _)| var.clone())
            .collect();
        match save.overridden_notice(&overridden) {
            Some(notice) => self.toast(notice, ToastKind::Error),
            None => self.toast(save.confirmation(), ToastKind::Info),
        }
    }

    /// Enter on a subscription row (or its sign-in method choice): start the
    /// sign-in `kind` names on a worker thread. The pure core already opened
    /// the page; this only supplies it. A provider that isn't actually a
    /// sign-in one reports on the page rather than silently doing nothing —
    /// the row could only come from a provider file we misread.
    pub(crate) fn start_device_login(&mut self, provider: &str, kind: SigninKind) {
        self.cancel_device_login();
        // The row's auth scheme decides which sign-in runs: a row's id is
        // whatever the provider file named it, and two rows can share one
        // sign-in.
        let Some(auth) = self.models.subscription_auth(provider) else {
            self.app
                .fail_device_login(format!("{provider} has no subscription sign-in."));
            return;
        };
        let cancel = CancelToken::new();
        self.device_cancel = Some(cancel.clone());
        // The Antigravity sign-in sets the account up on the provider's own
        // host; every other flow ignores it.
        let base = self.models.subscription_base(provider).unwrap_or_default();
        spawn_signin(auth, kind, base, cancel, self.device_tx.clone());
    }

    /// Reap a running device flow's worker, if any. Idempotent — Esc, Ctrl+C
    /// and a completed flow all land here.
    pub(crate) fn cancel_device_login(&mut self) {
        if let Some(cancel) = self.device_cancel.take() {
            cancel.cancel();
            // A verdict queued just before Esc belongs to the old provider.
            // Retire the channel too so a new login cannot save its token.
            (self.device_tx, self.device_rx) = tokio::sync::mpsc::unbounded_channel();
        }
        self.device_expires = None;
    }

    /// `c` on the device page: copy the one-time code, and say so. The
    /// clipboard I/O is `/copy`'s (`docs/slash-commands/copy.md`); only the confirmation
    /// differs, because "Copied last message" would be a lie here.
    pub(crate) fn copy_device_code(&mut self, code: &str) {
        match self.copy_text(code) {
            Ok(()) => self.toast(CODE_COPIED_NOTICE, ToastKind::Info),
            Err(reason) => self.toast(format!("Copy failed: {reason}"), ToastKind::Error),
        }
    }

    /// The device-flow worker reported. A code goes on the page (and starts
    /// its countdown); a verdict either persists the token and closes the
    /// flow, or leaves the page up wearing the reason — the user must be able
    /// to read *why* before dismissing it.
    pub(crate) fn on_device_event(&mut self, event: DeviceEvent) {
        match event {
            DeviceEvent::Code {
                verification_uri,
                user_code,
                expires_at,
            } => {
                self.device_expires = Some(expires_at);
                self.app.set_device_code(&verification_uri, &user_code);
            }
            DeviceEvent::Done(Ok((token, plan))) => {
                self.finish_device_login(&token, plan.as_deref());
            }
            DeviceEvent::Done(Err(reason)) => {
                self.cancel_device_login();
                self.app.fail_device_login(reason);
            }
            DeviceEvent::Tested { test, verdict } => self.finish_server_test(&test, verdict),
        }
    }

    /// A sign-in succeeded: persist the OAuth token under the provider's env
    /// var — the same `.env` store a pasted key lands in, so key resolution,
    /// the `/model` picker's ✓ and the next launch all pick it up with no
    /// second mechanism — then close the flow with a confirmation.
    fn finish_device_login(&mut self, token: &str, plan: Option<&str>) {
        self.cancel_device_login();
        let Some(provider) = self
            .app
            .key_onboarding
            .as_ref()
            .and_then(|o| o.device.as_ref())
            .map(|d| (d.provider_id.clone(), d.provider_name.clone()))
        else {
            // The page went away while the poll was in flight (a Ctrl+C, or a
            // `/login` reopened elsewhere): there is nothing to attach the
            // token to, and guessing a provider would key the wrong one.
            return;
        };
        let (id, name) = provider;
        let env_var = self.models.key_env(&id);
        // Signing in again with the same account is how a user recovers from a
        // credential the provider has stopped honouring, so drop the cached one
        // rather than handing the next request the exact token they just
        // re-authenticated to replace. Meta and Claude Pro/Max just cached
        // fresh credentials, which the first request should keep.
        if let Some(auth) = self.models.subscription_auth(&id)
            && !matches!(
                auth,
                llm::AuthScheme::MetaMuse | llm::AuthScheme::ClaudeProMax
            )
        {
            llm::auth::forget(auth, token);
        }
        match self.models.save_api_key(&env_var, token) {
            Ok(()) => {
                self.app.close_key_onboarding();
                // A ChatGPT Codex sign-in offers the `imagegen` tool and its
                // skill to whatever model answers the chat — now, not at the
                // next turn, so `/settings` and `/skills` already show them
                // (docs/tools/imagegen.md).
                self.rescan_skills();
                // Name the seat when the exchange did: "Signed in ✓" leaves
                // open the one thing the user wants to know, and a metered
                // free seat's remaining quota is better said now than met as
                // a 402 mid-turn.
                let seat = plan.map_or_else(|| name.clone(), |p| format!("{name} ({p})"));
                self.toast(
                    format!("Signed in to {seat} — run /model to use it"),
                    ToastKind::Info,
                );
            }
            // The sign-in worked but the store didn't: say so on the page,
            // which is still the only place the failure makes sense.
            Err(reason) => self.app.fail_device_login(reason),
        }
    }
}
