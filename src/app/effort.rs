//! The `/effort` page: the active model's thinking levels as a slider, and
//! the keys that move its knob. See `docs/slash-commands/effort.md`.
//!
//! Ctrl+T cycles the thinking mode one blind step at a time
//! (`docs/llm/reasoning.md`); this page lays the whole ladder out, says what the
//! level under the knob is for, and marks the one the model's provider calls
//! its default. Like every composer-replacing page it owns every key while
//! open and has **no text entry**, so the hardware cursor hides.
//!
//! Nothing of the ladder is stored here. The stops are derived from
//! [`App::thinking`] on demand ([`App::effort_stops`]), so the page can never
//! disagree with the state the footer and the next request read, and the one
//! thing the page keeps is **the mode the knob is on** — the mode, not a
//! position, so a ladder that changes under the open page (the capability
//! probe's answer landing) leaves the knob on the same level.
//!
//! The knob is a preview until it is confirmed: moving it changes nothing,
//! Enter hands the loop [`Action::SetThinking`] — the arm Ctrl+T ends in, so
//! the two can never disagree about what a mode change does — and Esc leaves
//! the session as it was.

use super::*;

/// One stop of the `/effort` slider: a mode the active model takes, and what
/// the page marks it with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EffortStop {
    /// The mode this stop stands for.
    pub mode: ThinkingMode,
    /// Whether the knob is on it. Exactly one stop of an open page is.
    pub selected: bool,
    /// Whether it is the session's current mode (the family's `✓`).
    pub active: bool,
    /// Whether it is where a fresh pick of this model starts — the
    /// provider's own default where its record names one
    /// ([`ReasoningSupport::default_mode`]).
    pub default: bool,
}

/// The open `/effort` page's state (`None` on [`App`] when closed).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EffortPicker {
    /// The mode the knob is on. A ladder that no longer offers it reads as
    /// the session's own mode ([`App::effort_stops`]).
    pub mode: ThinkingMode,
}

impl App {
    /// The toast for a thinking control used on a model with no thinking —
    /// Ctrl+T's and `/effort`'s alike, so the key and the command are never
    /// silently dead and never word it two ways (`docs/llm/reasoning.md`).
    pub(super) fn no_thinking_notice(&self) -> String {
        let model = self
            .session
            .as_ref()
            .map_or("This model", |s| s.model.as_str());
        format!("{model} does not support thinking")
    }

    /// The toast confirming a thinking mode change — Ctrl+T's and the
    /// `/effort` page's alike: `Thinking: high`, followed by the provider's
    /// own line for the level where the model's record gave one (`Thinking:
    /// high — Greater reasoning depth for complex problems`), the way a
    /// speed tier's toast repeats the backend's cost statement
    /// (`docs/llm/fast-mode.md`). The built-in lines are the page's to show: a
    /// key pressed five times in a row should not read out five sentences
    /// of this app's own. A ChatGPT model's `ultra`, which no key lands on,
    /// always says what it does and costs (`docs/llm/ultra.md`).
    #[must_use]
    pub fn thinking_notice(&self, mode: ThinkingMode) -> String {
        let described = self.thinking.as_ref().and_then(|state| {
            let support = &state.support;
            let notes = support.descriptions.as_ref();
            let own = notes.and_then(|notes| notes.get(mode));
            (own.is_some() || support.delegates(mode)).then(|| support.describe(mode))
        });
        match described {
            Some(line) => format!("Thinking: {} — {line}", mode.label()),
            None => format!("Thinking: {}", mode.label()),
        }
    }

    /// Open the `/effort` page with the knob on the session's current mode.
    /// `false`, opening nothing, on a model with no thinking: there is no
    /// ladder to show. Abandons any `?` band / palette / file picker (they
    /// share the composer the page takes over) — every picker's open rule.
    pub fn open_effort_picker(&mut self) -> bool {
        let Some(state) = self.thinking.as_ref() else {
            return false;
        };
        let mode = state.mode;
        self.shortcuts_open = false;
        self.command_menu = None;
        self.file_search = None;
        self.skill_picker = None;
        self.backtrack = Backtrack::default();
        self.effort_picker = Some(EffortPicker { mode });
        true
    }

    /// Dismiss the page (Esc, Ctrl+C, or a confirm): the composer returns.
    /// No view change — it was never an overlay.
    pub fn close_effort_picker(&mut self) {
        self.effort_picker = None;
    }

    /// The slider's stops, lowest first: every mode the active model takes
    /// ([`ReasoningSupport::modes`]), each marked with whether the knob is
    /// on it, whether it is the session's current mode, and whether it is
    /// the model's default. Empty while the page is closed or the model
    /// has no thinking.
    ///
    /// The knob is on the page's own mode where the ladder offers it, else
    /// on the session's, else on the first stop — so exactly one stop is
    /// ever selected, whatever a fresh ladder dropped.
    #[must_use]
    pub fn effort_stops(&self) -> Vec<EffortStop> {
        let (Some(picker), Some(state)) = (self.effort_picker.as_ref(), self.thinking.as_ref())
        else {
            return Vec::new();
        };
        let modes = state.support.modes();
        let default = state.support.default_mode();
        let persistent = self.is_persistent();
        let at = |mode: ThinkingMode| modes.iter().position(|m| *m == mode);
        let knob = at(picker.mode).or_else(|| at(state.mode)).unwrap_or(0);
        modes
            .iter()
            .enumerate()
            .map(|(i, &mode)| EffortStop {
                mode,
                selected: i == knob,
                active: !persistent && mode == state.mode,
                default: mode == default,
            })
            .collect()
    }

    /// The mode the knob is on, if the page is open.
    #[must_use]
    pub fn highlighted_effort(&self) -> Option<ThinkingMode> {
        self.effort_stops()
            .into_iter()
            .find(|stop| stop.selected)
            .map(|stop| stop.mode)
    }

    /// Enter/Space: take the knob's mode and close. A mode other than the
    /// session's moves the pure state here and hands the loop
    /// [`Action::SetThinking`], which rebinds the next request, persists
    /// and toasts; the session's own mode is nothing to change, so the page
    /// just closes. In persistent mode, where the request carries no level,
    /// either leaves the mode (`docs/llm/persistent-mode.md`), and the
    /// session's own leaves only that ([`Action::SetPersistent`]).
    fn confirm_effort(&mut self) -> Action {
        let chosen = self.highlighted_effort();
        self.close_effort_picker();
        // Nor does the mode, still held, come on over a level just chosen.
        self.persistent_held = false;
        match (chosen, self.thinking.as_mut()) {
            (Some(mode), Some(state)) if state.mode != mode => {
                state.choose(mode);
                state.persistent = false;
                Action::SetThinking(mode)
            }
            (Some(_), Some(state)) if state.persistent => {
                state.persistent = false;
                Action::SetPersistent
            }
            _ => Action::CloseEffortPicker,
        }
    }

    /// Keys while the `/effort` page is open. Owns **every** key (routed at
    /// the top of [`on_key`]): ←/→ step the knob and stop at the ends — a
    /// slider does not wrap — with ↓/↑ beside them, the slider convention
    /// (up and right raise, down and left lower); Home/End jump to the
    /// lowest and highest stop, a digit to the stop it numbers from the
    /// left, and `d` to the model's default; Enter and Space confirm; Esc
    /// and Ctrl+C close with nothing changed. The rest do nothing — Ctrl+T
    /// included, inert under every picker (`docs/llm/reasoning.md`).
    ///
    /// [`on_key`]: App::on_key
    pub(super) fn on_key_effort_picker(&mut self, key: KeyEvent) -> Action {
        // Ctrl+C closes the page (never quits — the picker family's rule).
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.close_effort_picker();
            return Action::CloseEffortPicker;
        }
        let stops = self.effort_stops();
        let Some(at) = stops.iter().position(|stop| stop.selected) else {
            // A page with no ladder under it has nothing to adjust.
            self.close_effort_picker();
            return Action::CloseEffortPicker;
        };
        let last = stops.len() - 1;
        let plain = !key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        let to = match key.code {
            KeyCode::Left | KeyCode::Down => at.saturating_sub(1),
            KeyCode::Right | KeyCode::Up => (at + 1).min(last),
            KeyCode::Home => 0,
            KeyCode::End => last,
            // The stop tagged `default`, wherever the knob was moved to.
            KeyCode::Char('d') if plain => stops.iter().position(|stop| stop.default).unwrap_or(at),
            KeyCode::Enter => return self.confirm_effort(),
            KeyCode::Char(' ') if plain => return self.confirm_effort(),
            KeyCode::Esc => {
                self.close_effort_picker();
                return Action::CloseEffortPicker;
            }
            // Stops are numbered from the left, `1` the lowest; a digit past
            // the last one names nothing.
            KeyCode::Char(digit @ '1'..='9') if plain => {
                let stop = usize::from(digit as u8 - b'1');
                if stop <= last { stop } else { at }
            }
            _ => at,
        };
        if let Some(picker) = self.effort_picker.as_mut() {
            picker.mode = stops[to].mode;
        }
        Action::None
    }
}
