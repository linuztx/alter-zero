//! The `/server:prompt` commands the session's MCP servers add to the
//! palette: running one with the arguments typed after it, the band that
//! names them, and the note its text is recorded as
//! (`docs/extensions/mcp-prompts.md`). Built beside [`goal`](super::goal)'s,
//! the other command that takes arguments.

use std::sync::Arc;

use super::*;
use crate::mcp::{
    McpPromptArgument, McpPromptCommand, McpPromptMatch, McpPromptServer, McpPrompts,
};

/// The toast for a prompt's command typed into an agent's session: it starts
/// a turn, and those are the main conversation's.
pub const PROMPT_AGENT_VIEW_NOTICE: &str = "MCP prompts run in the main conversation";

/// A prompt's command, ready to run ([`Action::RunMcpPrompt`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpPromptRun {
    /// The command as the conversation keeps it, the user's message.
    pub text: String,
    pub command: Arc<McpPromptCommand>,
    /// What was typed for each argument, by name. A `<secret:NAME>` in one
    /// is still the placeholder.
    pub arguments: Vec<(String, String)>,
}

/// The arguments of the command being typed, for the band under the box.
pub(crate) struct PromptArguments {
    command: Arc<McpPromptCommand>,
    /// Where in the draft the command ends and what is typed for them starts.
    typed_at: usize,
    /// The one the caret is on.
    pub(crate) selected: usize,
}

impl PromptArguments {
    pub(crate) fn arguments(&self) -> &[McpPromptArgument] {
        &self.command.prompt.arguments
    }
}

impl App {
    /// Take the prompts the session's servers offer now. An open palette
    /// keeps its highlight on the command it was on: a server's rows can
    /// land above it between the look and the Enter.
    pub fn set_mcp_prompts(&mut self, servers: Vec<McpPromptServer>) {
        let prompts = self.mcp_prompts.relisted(servers);
        if self.mcp_prompts == prompts {
            return;
        }
        let highlighted = self.highlighted_command().map(|command| command.name);
        self.mcp_prompts = prompts;
        let Some(menu) = &self.command_menu else {
            return;
        };
        let Some(query) = command_query(self.input.text()) else {
            return;
        };
        let commands = self.commands();
        let matches = matching_commands(&commands, query);
        let selected = highlighted
            .and_then(|name| matches.iter().position(|command| command.name == name))
            .unwrap_or_else(|| menu.selected.min(matches.len().saturating_sub(1)));
        self.command_menu = Some(CommandMenu { selected });
    }

    /// The prompts as of the last [`set_mcp_prompts`](App::set_mcp_prompts).
    #[must_use]
    pub const fn mcp_prompts(&self) -> &McpPrompts {
        &self.mcp_prompts
    }

    /// What the draft's opening `/word` names and the bytes it takes, its
    /// slash included. `None` for any other draft, which is a message. So is
    /// one that opens on a skill's name: the skill keeps it.
    fn typed_prompt(&self) -> Option<(McpPromptMatch, usize)> {
        if self.shell_mode {
            return None;
        }
        let word = self
            .input
            .text()
            .strip_prefix('/')?
            .split(char::is_whitespace)
            .next()?;
        if self.startable_skill(word).is_some() {
            return None;
        }
        Some((self.mcp_prompts.find(word)?, "/".len() + word.len()))
    }

    pub(super) fn is_prompt_command(&self) -> bool {
        self.typed_prompt().is_some()
    }

    /// Why `found` can't run now, if it can't.
    fn prompt_hold(&self, found: &McpPromptMatch) -> Option<String> {
        if self.agent_view.is_some() {
            return Some(PROMPT_AGENT_VIEW_NOTICE.to_string());
        }
        match found {
            McpPromptMatch::Refused(why) => Some(why.clone()),
            McpPromptMatch::Prompt(command) => self
                .turn_active()
                .then(|| format!("/{} is disabled while a task is in progress", command.name)),
        }
    }

    /// Why the typed command can't run, for a palette with no row to say it.
    pub(crate) fn prompt_refusal(&self) -> Option<String> {
        let (found, _) = self.typed_prompt()?;
        self.prompt_hold(&found)
    }

    /// Say `why` a prompt can't run, until [`send_prompt`](App::send_prompt)
    /// runs one.
    fn refuse_prompt(&mut self, why: String) -> Action {
        self.prompt_refused = Some(why.clone());
        Action::Toast(why)
    }

    /// Say why the typed command can't run, if it can't: Enter on a palette
    /// with no row for it, and Tab on any. Tab never queues one behind a
    /// running turn, since the queue holds messages and its raw text would
    /// reach the model as one.
    pub(super) fn explain_prompt_refusal(&mut self) -> Action {
        match self.prompt_refusal() {
            Some(why) => self.refuse_prompt(why),
            None => Action::None,
        }
    }

    /// The band's view of the draft: the arguments the command takes and the
    /// one the caret is on. Whatever else wants the slot or the keys comes
    /// first. The draft is read as it stands, a paste still its placeholder.
    pub(crate) fn prompt_arguments(&self) -> Option<PromptArguments> {
        if self.prompt_band_hidden
            || self.agent_view.is_some()
            || self.history_search.is_some()
            || self.file_search.is_some()
            || self.skill_band_active()
        {
            return None;
        }
        let (McpPromptMatch::Prompt(command), typed_at) = self.typed_prompt()? else {
            return None;
        };
        let typed = &self.input.text()[typed_at..];
        let caret = self.input.cursor().checked_sub(typed_at)?;
        if caret == 0 || self.should_browse_history() {
            return None;
        }
        Some(PromptArguments {
            selected: command.prompt.argument_at(typed, caret)?,
            command,
            typed_at,
        })
    }

    /// ↑/↓ on the band: the argument above or below, round the ends. The
    /// caret is what moves, so the highlighted argument is always the one
    /// typing fills. Returns whether the band was up to take the key.
    pub(super) fn move_prompt_argument(&mut self, delta: isize) -> bool {
        let Some(band) = self.prompt_arguments() else {
            return false;
        };
        // The ends of a recalled command are the history's, which would take
        // the keys back as soon as the caret reached one.
        self.input_history.settle_recall();
        if self.move_inside_argument(band.selected, delta) {
            return true;
        }
        let (command, typed) = self.input.text().split_at(band.typed_at);
        let count = band.arguments().len();
        let mut index = band.selected;
        let moved = (1..count).find_map(|_| {
            index = wrap_step(index, count, delta);
            let (typed, value) = band.command.prompt.ready_for(typed, index);
            // Never inside a placeholder, which a key typed there would
            // break: an argument with no other place is passed over.
            let caret = [value.end, value.start]
                .map(|at| band.typed_at + at)
                .into_iter()
                .find(|at| self.widen_over_placeholders(*at..*at).is_empty())?;
            Some((format!("{command}{typed}"), caret))
        });
        if let Some((draft, caret)) = moved {
            self.input.set_text_with_cursor(&draft, caret);
        }
        true
    }

    /// ↑/↓ in a value of several rows: the box's own move, where it stays on
    /// that argument.
    fn move_inside_argument(&mut self, selected: usize, delta: isize) -> bool {
        if delta > 0 && self.input.on_last_row() {
            return false;
        }
        let before = self.input.clone();
        if delta > 0 {
            self.input.move_down();
        } else {
            self.input.move_up();
        }
        let stays = self
            .prompt_arguments()
            .is_some_and(|band| band.selected == selected);
        if !stays {
            self.input = before;
        }
        stays
    }

    /// Esc on the band: away until the next edit.
    pub(super) fn hide_prompt_arguments(&mut self) {
        self.prompt_band_hidden = true;
    }

    /// Enter or Tab on a prompt's row. One that needs an argument is written
    /// into the box, ready for it; Tab writes in one that takes any.
    pub(super) fn choose_prompt(
        &mut self,
        command: &Arc<McpPromptCommand>,
        key: KeyCode,
    ) -> Action {
        let prompt = &command.prompt;
        if prompt.needs_arguments() || (key == KeyCode::Tab && !prompt.arguments.is_empty()) {
            self.input.set_text(&format!("/{} ", command.name));
            self.refresh_command_menu(/*had_query*/ true);
            return Action::None;
        }
        if let Some(why) = self.prompt_hold(&McpPromptMatch::Prompt(Arc::clone(command))) {
            return self.refuse_prompt(why);
        }
        self.input.clear();
        self.command_menu = None;
        self.send_prompt(Arc::clone(command), "")
    }

    /// Enter on a typed command. What can't run stays in the box.
    pub(super) fn run_prompt_command(&mut self) -> Action {
        let Some((found, typed_at)) = self.typed_prompt() else {
            return Action::None;
        };
        if let Some(why) = self.prompt_hold(&found) {
            return self.refuse_prompt(why);
        }
        let McpPromptMatch::Prompt(command) = found else {
            return Action::None;
        };
        // Read as it will be sent: a paste is its text, and a secret's value
        // its placeholder, which is one word whatever the value was.
        let typed = crate::paste::expand_pastes(&self.input.text()[typed_at..], &self.pasted);
        let (typed, _) = self.mask_typed(typed);
        // Enter on a name the arrows wrote may be meant to choose it.
        if let Some(name) = command.prompt.unfinished_in(&typed) {
            return self.refuse_prompt(format!("Missing value: {name}"));
        }
        match command.prompt.missing_in(&typed).as_slice() {
            [] => {}
            [name] => return self.refuse_prompt(format!("Missing argument: {name}")),
            names => return self.refuse_prompt(format!("Missing arguments: {}", names.join(", "))),
        }
        self.submission_images = std::mem::take(&mut self.images);
        self.input.replace_range(0..typed_at, "");
        let typed = self.take_input();
        self.send_prompt(command, &typed)
    }

    fn send_prompt(&mut self, command: Arc<McpPromptCommand>, typed: &str) -> Action {
        // A toast still saying why it couldn't run is wrong from here on.
        let refused = self.prompt_refused.take();
        if refused.is_some() && refused.as_ref() == self.toast().map(|toast| &toast.text) {
            self.clear_toast();
        }
        let typed = typed.trim_end();
        let text = format!("/{}{typed}", command.name);
        self.input_history.record(&text);
        Action::RunMcpPrompt(McpPromptRun {
            text,
            arguments: command.prompt.arguments_in(typed),
            command,
        })
    }

    /// The turn's prompt has been asked of `server`: the strip says so until
    /// [`record_prompt`](App::record_prompt).
    pub fn begin_prompt_load(&mut self, server: &str) {
        if let Some(status) = &mut self.status {
            status.loading = Some(server.to_string());
        }
    }

    /// The server the running turn is waiting on for its prompt.
    #[must_use]
    pub fn loading_prompt(&self) -> Option<&str> {
        self.status.as_ref()?.loading.as_deref()
    }

    /// `command`'s text has arrived: record it as the note the model reads
    /// after the command, and return what it reads.
    pub fn record_prompt(&mut self, command: &McpPromptCommand, text: &str) -> String {
        if let Some(status) = &mut self.status {
            status.loading = None;
        }
        let block = crate::mcp::prompt_block(&command.server, &command.prompt.name, text);
        self.record_hook_note(&command.display_name(), &block, None);
        self.count_user_input(&block);
        block
    }

    /// `command`'s text can't be had: the turn ends, the command returns to
    /// the box, and a red notice says why. Returns whether a submission was
    /// taken back; an answer to a turn that is over takes nothing.
    pub fn fail_prompt(&mut self, command: &McpPromptCommand, reason: &str) -> bool {
        self.rollback_prompt(Some(format!("Failed to load /{}: {reason}", command.name)))
    }
}
