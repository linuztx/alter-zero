//! The `/secrets` page at the boundary (`docs/slash-commands/secrets.md`): the file under a
//! save or a delete, the reload when the page opens, the clipboard copy of a
//! placeholder, and the sync that keeps the page, the `<system-reminder>`
//! and the shared store agreeing.
//!
//! The pure side decided *what* — a validated [`SecretDraft`] rides
//! [`Action::SaveSecret`], a name rides the delete and the copy — and what
//! has to *happen* lives here. Every change is one read-modify-write of
//! `secrets.json` (`llm::keystore::update_secrets_file`: a process-wide
//! lock, owner-only, and a file that won't parse refused rather than
//! overwritten), and only a change the file took reaches the shared store —
//! so the executor, the reminder and the list never disagree with the disk.
//!
//! [`Action::SaveSecret`]: alter_zero::app::Action::SaveSecret

use alter_zero::app::ToastKind;
use alter_zero::llm::keystore::{load_secrets_file, update_secrets_file};
use alter_zero::secrets::{SecretDraft, SecretStore, masked_notice, placeholder};

use super::{Session, config};

impl Session<'_> {
    /// A send that masked a stored value the user typed says so
    /// (`App::take_masked_secrets`): the bubble no longer shows what was
    /// typed, and this says why. Raised before the send's own action runs,
    /// so a refusal that action answers with (a subagent declining a chat)
    /// is the toast left showing (docs/slash-commands/secrets.md *What the user types*).
    pub(crate) fn toast_masked_secrets(&mut self) {
        if let Some(notice) = masked_notice(&self.app.take_masked_secrets()) {
            self.toast(notice, ToastKind::Info);
        }
    }

    /// Push what the page may know — names and context, never a value —
    /// into `App`, and re-render the reminder's listing sections: one names
    /// the secrets, and what the MCP servers say in others has them masked
    /// (`Session::sync_mcp`).
    pub(crate) fn sync_secrets(&mut self) {
        self.app.set_secret_metas(self.secrets.metas());
        self.sync_mcp();
    }

    /// `/secrets` opened (the pure open already happened): reload the file,
    /// so a secret another session saved is listed and usable. A file that
    /// no longer parses keeps the store the session has, loudly.
    pub(crate) fn open_secrets_page(&mut self) {
        if let Err(error) = self.reload_secrets() {
            self.toast(error, ToastKind::Error);
        }
    }

    /// The store as the file has it now, and the warning of one that is no
    /// use (`docs/screen/warnings.md`): the session then runs with no
    /// secrets, and a placeholder the user expects to work reaches its tool
    /// unexpanded.
    pub(crate) fn reload_secrets(&mut self) -> Result<(), String> {
        let loaded = config::secrets_json_path().map(|path| load_secrets_file(&path));
        let read = match loaded {
            Some(Ok(store)) => {
                self.secrets.replace(store);
                Ok(())
            }
            Some(Err(error)) => Err(error),
            None => Ok(()),
        };
        self.sync_secrets_warning();
        self.sync_secrets();
        read
    }

    /// The form's Enter: apply the draft to the file, then to the shared
    /// store — the next tool call expands it, the next turn's reminder names
    /// it — and close the form onto the saved row. A refusal (the file won't
    /// parse, a name another session just took) keeps the draft open with
    /// the reason.
    pub(crate) fn save_secret(&mut self, draft: &SecretDraft) {
        let result = self.change_secrets(|store| store.apply(draft).map_err(|e| e.to_string()));
        match result {
            Ok(name) => {
                self.app.secret_saved(&name);
                self.toast(format!("Saved {}", placeholder(&name)), ToastKind::Info);
            }
            Err(error) => self.app.secret_save_failed(&error),
        }
    }

    /// A confirmed `d` on the list: remove the secret from the file and the
    /// store. A placeholder naming it is ordinary text from the next call on.
    pub(crate) fn delete_secret(&mut self, name: &str) {
        match self.change_secrets(|store| Ok(store.remove(name))) {
            Ok(_) => self.toast(format!("Deleted {}", placeholder(name)), ToastKind::Info),
            Err(error) => self.toast(error, ToastKind::Error),
        }
    }

    /// `c` on the list: the placeholder — never the value — to the
    /// clipboard, through `/copy`'s path (`docs/slash-commands/copy.md`), for pasting into
    /// a message. The page stays open.
    pub(crate) fn copy_secret_placeholder(&mut self, name: &str) {
        let text = placeholder(name);
        match self.copy_text(&text) {
            Ok(()) => self.toast(format!("Copied {text} to clipboard"), ToastKind::Info),
            Err(reason) => self.toast(format!("Copy failed: {reason}"), ToastKind::Error),
        }
    }

    /// One change to the secrets: through the file when there is a config
    /// home (a read-modify-write, so two sessions never drop each other's
    /// secrets), in memory alone when there is none — then into the shared
    /// store, the page and the reminder. Nothing reaches the store unless
    /// the file took it.
    fn change_secrets<R>(
        &mut self,
        change: impl FnOnce(&mut SecretStore) -> Result<R, String>,
    ) -> Result<R, String> {
        let (store, result) = match config::secrets_json_path() {
            Some(path) => update_secrets_file(&path, change)?,
            None => {
                let mut store = self.secrets.snapshot();
                let result = change(&mut store)?;
                (store, result)
            }
        };
        self.secrets.replace(store);
        self.sync_secrets();
        Ok(result)
    }
}
