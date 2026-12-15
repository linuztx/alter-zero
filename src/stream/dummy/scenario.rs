//! The scenario registry: which demo the dummy plays for a given prompt.
//!
//! The dummy is the only backend `scripts/smoke.sh` can drive
//! deterministically, so every UI feature that would otherwise need a live
//! provider has a scripted turn here — a parallel tool batch, a subagent
//! group, a streaming markdown table, four permission round trips. Those used
//! to be selected by two hand-written `if`/`else` chains in two different
//! files: one inside `turn_events`, one inside `DummyAi::spawn`. Adding a demo
//! meant editing both, and nothing said which cues were already taken or
//! whether an entry was still reachable at all.
//!
//! They are one ordered table now, the shape `app::COMMANDS` uses for slash
//! commands: **adding a demo is one [`SCENARIOS`] entry plus its turn
//! function.** Registry order is match order, so a narrower cue must come
//! first ("staggered permission demo" also mentions "permission"), and
//! [`SCENARIOS`]'s last entry matches everything — [`select`] is total.
//!
//! The suite pairs every entry with a prompt that must select *it*, so an
//! entry shadowed by an earlier cue fails the tests instead of silently never
//! playing again — and a new entry with no example fails them too. See
//! `docs/testing/dummy-backend.md`.

use tokio::sync::mpsc::UnboundedSender;

use crate::agents::AgentRegistry;
use crate::ask::AskGate;
use crate::goal::GoalRegistry;
use crate::permission::PermissionGate;

use super::super::{CancelToken, StreamEvent};
use super::{Pace, agent, gated, goal, turns};

/// The turn's inputs as a scenario reads them: the prompt, its lowercased
/// form (cue matching is case-insensitive) and how many Ctrl+V images rode
/// along. Built once per turn so a registry walk doesn't re-lowercase the
/// prompt for every entry it tries.
pub(in crate::stream) struct Cue {
    text: String,
    lower: String,
    images: usize,
    scratchpad: Option<std::path::PathBuf>,
}

impl Cue {
    /// The cue for one turn's `prompt` with `images` attachments.
    pub(in crate::stream) fn new(prompt: &str, images: usize) -> Self {
        Self {
            text: prompt.to_string(),
            lower: prompt.to_lowercase(),
            images,
            scratchpad: None,
        }
    }

    /// The same cue, in a session whose scratchpad is `dir` — where the
    /// scratchpad demo writes (`docs/tools/tool-groups.md` *Scratchpad edits*).
    #[must_use]
    pub(in crate::stream) fn with_scratchpad(mut self, dir: Option<std::path::PathBuf>) -> Self {
        self.scratchpad = dir;
        self
    }

    /// The session's scratchpad, when it has one.
    pub(in crate::stream) fn scratchpad(&self) -> Option<&std::path::Path> {
        self.scratchpad.as_deref()
    }

    /// The prompt as it was typed — what a reply is composed from.
    pub(in crate::stream) fn text(&self) -> &str {
        &self.text
    }

    /// How many Ctrl+V images the turn carried (`docs/input/image-paste.md`).
    pub(in crate::stream) fn images(&self) -> usize {
        self.images
    }

    /// Does the prompt mention `word`? Case-insensitive — the user types
    /// these cues, so "Table" and "table" must select the same demo. `word`
    /// must be lowercase.
    pub(in crate::stream) fn mentions(&self, word: &str) -> bool {
        self.lower.contains(word)
    }

    /// Does the prompt *begin* with `marker`, exactly? Used for generated
    /// requests (`/compact`'s summarization prompt), where a fuzzy match
    /// would hijack a real question about the same subject.
    pub(in crate::stream) fn starts_with(&self, marker: &str) -> bool {
        self.text.starts_with(marker)
    }
}

/// What a **gated** scenario streams through: the shared permission gate it
/// blocks on, the event channel, and the turn's cancel flag. Bundled because
/// every gated demo needs all three and passes them to the same helpers.
pub(in crate::stream) struct Stage<'a> {
    pub(in crate::stream) gate: &'a PermissionGate,
    pub(in crate::stream) tx: &'a UnboundedSender<StreamEvent>,
    pub(in crate::stream) cancel: &'a CancelToken,
    /// Whether the demo takes its pauses ([`Pace`]).
    pub(in crate::stream) pace: Pace,
}

/// What an **asked** scenario streams through — the [`Stage`] twin for the
/// `AskUserQuestion` demo, blocking on the [`AskGate`] instead
/// (`docs/tools/ask.md`).
pub(in crate::stream) struct AskStage<'a> {
    pub(in crate::stream) gate: &'a AskGate,
    pub(in crate::stream) tx: &'a UnboundedSender<StreamEvent>,
    pub(in crate::stream) cancel: &'a CancelToken,
    /// Whether the demo takes its pauses ([`Pace`]).
    pub(in crate::stream) pace: Pace,
}

/// What an **agent** scenario streams through — the [`Stage`] twin for the
/// demo that plays a launched subagent's own round, writing to the reply
/// channel *and* to the subagent channel the registry owns
/// (`docs/agents/agent-view-streaming.md`).
pub(in crate::stream) struct AgentStage<'a> {
    pub(in crate::stream) agents: &'a AgentRegistry,
    pub(in crate::stream) tx: &'a UnboundedSender<StreamEvent>,
    pub(in crate::stream) cancel: &'a CancelToken,
    /// The shared permission gate, when one is attached — a subagent's own
    /// call asks on it exactly as the main turn's does, and the request
    /// travels the **agent** channel so the boundary stamps whose it is
    /// (`docs/tools/permissions.md`). `None` runs the demo unasked, which is what
    /// `ALTER_ZERO_PERMISSIONS=0` means.
    pub(in crate::stream) gate: Option<&'a PermissionGate>,
    /// Whether the demo takes its pauses ([`Pace`]).
    pub(in crate::stream) pace: Pace,
}

/// What the **goal** scenario streams through (`docs/slash-commands/goal.md`
/// *The offline demo*): the session's shared goal registry, which its
/// `update_goal` call resolves on through the real executor, and `play`,
/// which plays the scripted stretches around that call exactly as a
/// [`Play::Script`] turn is played — its pauses, and the round boundaries
/// where queued messages and background notices are taken.
pub(in crate::stream) struct GoalStage<'a> {
    pub(in crate::stream) goals: &'a GoalRegistry,
    /// The turn's cancel flag: a cancelled turn must not run the call.
    pub(in crate::stream) cancel: &'a CancelToken,
    pub(in crate::stream) play: &'a dyn Fn(Vec<StreamEvent>),
}

/// How a selected scenario produces its events.
#[derive(Clone, Copy)]
pub(in crate::stream) enum Play {
    /// A **pure** turn: the whole event list up front, played back by
    /// [`DummyAi`](super::DummyAi) with the delays that make streaming
    /// visible. Unit-testable event by event.
    Script(fn(&Cue) -> Vec<StreamEvent>),
    /// A turn that needs the *user*: it streams on the channel itself and
    /// blocks on the permission gate between calls, exactly as a real
    /// backend's tool thread does (`docs/tools/permissions.md`). Only ever selected
    /// when a gate is attached.
    Gated(fn(&Stage<'_>)),
    /// A turn that **asks the user questions**: it raises the inline modal
    /// and blocks on the ask gate exactly as the real tool does
    /// (`docs/tools/ask.md`). Only ever selected when an ask gate is attached.
    Asked(fn(&AskStage<'_>)),
    /// A turn that **launches a subagent and streams its session**: it writes
    /// the launch to the reply channel and the agent's own round to the
    /// subagent channel, from that agent's own thread — the only offline demo
    /// that drives the agent session view (`docs/agents/agent-view-streaming.md`).
    /// Only ever selected when an agent registry is attached.
    Agent(fn(&AgentStage<'_>)),
    /// A **goal turn**: scripted around one `update_goal` call that changes
    /// the session's goal through the real executor, so the loop adopts it
    /// as it adopts a live model's (`docs/slash-commands/goal.md`). Only
    /// ever selected when the goal registry is attached.
    Goal(fn(&GoalStage<'_>)),
}

/// One offline demo the dummy can play.
pub(in crate::stream) struct Scenario {
    /// Test-only: the entry's stable id, so the suite can say *which*
    /// scenario a prompt selected. Nothing at runtime reads it — selection
    /// needs only the cue and the turn — and the docs name demos by their
    /// cue, so carrying it in the shipped binary would be dead weight.
    #[cfg(test)]
    pub(in crate::stream) name: &'static str,
    /// Does this prompt select the scenario? Tried in registry order.
    pub(in crate::stream) selects: fn(&Cue) -> bool,
    /// What it plays.
    pub(in crate::stream) play: Play,
}

/// Every demo, in match order: the gated approval round trips first (their
/// cues are the narrowest), then the scripted turns, then the default turn —
/// which matches anything, so selection never falls off the end.
pub(in crate::stream) const SCENARIOS: &[Scenario] = &[
    // A goal turn (docs/slash-commands/goal.md *The offline demo*): known by
    // the continuation note's exact opening tag. First in the table, since
    // the note carries the user's objective inline and so can name any
    // other demo's cue.
    Scenario {
        #[cfg(test)]
        name: "goal",
        selects: |cue| cue.starts_with(crate::goal::GOAL_NOTE_OPEN),
        play: Play::Goal(goal::goal_turn),
    },
    // A subagent that **asks**: its own parallel `bash` batch raises the
    // shared permission prompt from inside its session view, which is the
    // one place the view's context cells had no offline coverage — and so
    // the one place the lead's `● Agent(…)` cell leaked onto a screen
    // showing a different conversation (`docs/agents/agent-view-streaming.md`).
    // First in the table: every `permission` entry below would shadow it,
    // and so would the `subagent` demo that follows them.
    Scenario {
        #[cfg(test)]
        name: "agent-permission",
        selects: |cue| cue.mentions("subagent") && cue.mentions("permission"),
        play: Play::Agent(agent::agent_permission_turn),
    },
    // The `AskUserQuestion` round trip: three questions through the modal
    // (docs/tools/ask.md).
    Scenario {
        #[cfg(test)]
        name: "ask-questions",
        selects: |cue| cue.mentions("ask") && cue.mentions("question"),
        play: Play::Asked(gated::ask_questions_turn),
    },
    // Auto mode's classifier deciding a `bash` batch instead of the user.
    Scenario {
        #[cfg(test)]
        name: "permission-auto",
        selects: |cue| cue.mentions("permission") && cue.mentions("auto"),
        play: Play::Gated(gated::auto_permission_turn),
    },
    // Two gated `bash` calls: back-to-back prompts with no pause between.
    Scenario {
        #[cfg(test)]
        name: "permission-parallel",
        selects: |cue| cue.mentions("permission") && cue.mentions("parallel"),
        play: Play::Gated(gated::parallel_permission_turn),
    },
    // A screen-tall `write` prompt answered into a one-line one — the pinned
    // modal region's hardest shrink.
    Scenario {
        #[cfg(test)]
        name: "permission-staggered",
        selects: |cue| cue.mentions("permission") && cue.mentions("staggered"),
        play: Play::Gated(gated::staggered_permission_turn),
    },
    // The single `Write` approval: the options, Tab's amend, the draft stash.
    Scenario {
        #[cfg(test)]
        name: "permission-write",
        selects: |cue| cue.mentions("permission"),
        play: Play::Gated(gated::write_permission_turn),
    },
    // `/compact`'s summarization request: a text-only handoff summary.
    Scenario {
        #[cfg(test)]
        name: "compact",
        selects: |cue| cue.starts_with(turns::COMPACT_PROMPT_MARKER),
        play: Play::Script(turns::compact_turn),
    },
    // A UserPromptSubmit hook refusing the submission (docs/extensions/hooks.md) — the
    // more specific cue, so it outranks the general hooks demo below.
    Scenario {
        #[cfg(test)]
        name: "prompt-block",
        selects: blocks_prompt,
        play: Play::Script(turns::prompt_block_turn),
    },
    // Lifecycle hooks (docs/extensions/hooks.md): a PreToolUse block, then a PostToolUse
    // note on a call that ran.
    Scenario {
        #[cfg(test)]
        name: "hooks",
        selects: |cue| cue.mentions("hook"),
        play: Play::Script(turns::hooks_turn),
    },
    // The lead working its agent with the companion tools — launch, wait,
    // follow up, wait, list — every call through the real executor
    // (docs/agents/agent-tools.md). Above the subagent demo: a prompt naming both is
    // a follow-up.
    Scenario {
        #[cfg(test)]
        name: "agent-follow-up",
        selects: |cue| cue.mentions("follow-up") && cue.mentions("agent"),
        play: Play::Agent(agent::agent_follow_up_turn),
    },
    // One background subagent that streams its OWN session — the only demo
    // that drives the agent session view's strip
    // (docs/agents/agent-view-streaming.md). Above the table demo, whose cue it
    // also matches: the table is what this subagent streams, so a prompt
    // naming both means *this* one.
    Scenario {
        #[cfg(test)]
        name: "agent-stream",
        selects: |cue| cue.mentions("subagent"),
        play: Play::Agent(agent::agent_stream_turn),
    },
    // A streaming GFM table with wide emoji: the strip-collapse geometry.
    Scenario {
        #[cfg(test)]
        name: "table",
        selects: |cue| cue.mentions("table"),
        play: Play::Script(turns::table_turn),
    },
    // The slow-stream stress demo: every markdown element in one long
    // text-only reply, streamed token by token (docs/architecture/slow-stream.md). Below
    // the table demo, whose cue a "markdown table" prompt also carries.
    Scenario {
        #[cfg(test)]
        name: "markdown",
        // Never for `/init`, whose canned prompt asks for Markdown headings
        // — the same AGENTS.md guard the agent and file demos carry.
        selects: |cue| cue.mentions("markdown") && !cue.mentions("agents.md"),
        play: Play::Script(turns::markdown_turn),
    },
    // A two-subagent group, foreground or background (docs/agents/agent-tool.md).
    Scenario {
        #[cfg(test)]
        name: "agents",
        // Never for `/init`, whose canned prompt names AGENTS.md.
        selects: |cue| cue.mentions("agents") && !cue.mentions("agents.md"),
        play: Play::Script(turns::agents_turn),
    },
    // Three parallel `Bash(ping …)` calls: the vivid `⎿ Waiting…` batch.
    Scenario {
        #[cfg(test)]
        name: "parallel-batch",
        selects: |cue| cue.mentions("parallel"),
        play: Play::Script(turns::parallel_turn),
    },
    // A `write` and an `edit` in the session's scratchpad, folded into the
    // collapsed group's `Made 2 scratchpad edits` line unless Verbose output
    // is on (docs/tools/tool-groups.md *Scratchpad edits*). Ahead of the files demo,
    // whose "write"/"edit" cue a prompt about the scratchpad may well use.
    Scenario {
        #[cfg(test)]
        name: "scratchpad",
        selects: |cue| cue.mentions("scratchpad"),
        play: Play::Script(turns::scratchpad_turn),
    },
    // A `Write` then an `Edit`: the numbered file cell and its tinted diff.
    Scenario {
        #[cfg(test)]
        name: "files",
        // Never for `/init`, whose canned prompt says "do not overwrite" —
        // the same AGENTS.md guard the agent demo above needs.
        selects: |cue| {
            (cue.mentions("diff") || cue.mentions("edit") || cue.mentions("write"))
                && !cue.mentions("agents.md")
        },
        play: Play::Script(turns::files_turn),
    },
    // The todo demo taken all the way to done — the end state: the checklist
    // bows out with the turn and is swept for good (docs/tools/task-tools.md).
    // Ahead of the broader todo cue, which it also matches.
    Scenario {
        #[cfg(test)]
        name: "tasks-finished",
        selects: |cue| (cue.mentions("todo") || cue.mentions("task")) && cue.mentions("finish"),
        play: Play::Script(turns::tasks_finished_turn),
    },
    // The task-tools lifecycle: the live checklist, dependencies, the
    // spinner override (docs/tools/task-tools.md).
    Scenario {
        #[cfg(test)]
        name: "tasks",
        selects: |cue| cue.mentions("todo") || cue.mentions("task"),
        play: Play::Script(turns::tasks_turn),
    },
    // Loading an authored `SKILL.md` into the conversation — the one-line
    // cell over the whole body the model reads (docs/extensions/skills.md). The
    // `$dataviz` cue is the composer's `$` picker inserting a mention of the
    // demo skill (docs/input/skill-mentions.md): the word "skill" never appears in
    // such a prompt, and the demo answering it is how the offline dummy
    // plays the mention the way a live model would.
    Scenario {
        #[cfg(test)]
        name: "skills",
        selects: |cue| cue.mentions("skill") || cue.mentions("$dataviz"),
        play: Play::Script(turns::skills_turn),
    },
    // Loading deferred MCP tools by keyword: the `ToolSearch` cell over the
    // line the real search writes, the schemas the model reads behind it
    // (docs/tools/tool-search.md). The skills demo's sibling, since the
    // cell is built from the `skill` cell.
    Scenario {
        #[cfg(test)]
        name: "tool-search",
        selects: |cue| cue.mentions("tool search") || cue.mentions("toolsearch"),
        play: Play::Script(turns::tool_search_turn),
    },
    // A parallel download redrawn in place — pacman refreshing its databases,
    // the small files finishing first and sitting below the bars still
    // moving (docs/tools/tool-streaming.md *The window follows what is still
    // moving*). Whole words, like every cue.
    Scenario {
        #[cfg(test)]
        name: "download",
        selects: |cue| cue.mentions("pacman") || cue.mentions("download"),
        play: Play::Script(turns::download_turn),
    },
    // Shell commands folded into the collapsed group unless Verbose output is
    // on — `pwd && ls -la` headed by its own description while it runs, then
    // a wizard answered through `bashsend` (docs/tools/tool-groups.md *Shell
    // commands*). Ahead of the interactive demo, which runs the same wizard
    // with no command before it.
    Scenario {
        #[cfg(test)]
        name: "shell",
        selects: |cue| cue.mentions("shell command"),
        play: Play::Script(turns::shell_turn),
    },
    // An interactive program driven through its terminal: a `bash` launch
    // stopping at a prompt, answers typed with `bashsend`
    // (docs/tools/bash-tools.md). Only the whole word — "tty" hides in "pretty",
    // "repl" in "reply".
    Scenario {
        #[cfg(test)]
        name: "interactive",
        selects: |cue| cue.mentions("interactive"),
        play: Play::Script(turns::interactive_turn),
    },
    // Finding the way around before changing anything: a listing, a search
    // and two reads over three rounds, then a script run, folded into one
    // collapsed group unless Verbose output is on (docs/tools/tool-groups.md).
    Scenario {
        #[cfg(test)]
        name: "explore",
        selects: |cue| cue.mentions("explore"),
        play: Play::Script(turns::explore_turn),
    },
    // The default turn: think, then a compact `Read`+`Bash` batch.
    Scenario {
        #[cfg(test)]
        name: "tools",
        // The catch-all — keep it last, and keep it matching everything.
        selects: |_| true,
        play: Play::Script(turns::tools_turn),
    },
];

/// Does this prompt ask the demo's `UserPromptSubmit` hook to refuse it
/// (`docs/extensions/hooks.md`)? The prompt-block entry's cue, and what keeps
/// the demo from titling a prompt it refuses, as a real backend's hooks do
/// (`docs/screen/thread-title.md`).
pub(in crate::stream) fn blocks_prompt(cue: &Cue) -> bool {
    cue.mentions("hook") && cue.mentions("block my prompt")
}

/// Which of the session's shared handles the dummy was handed — what a
/// demo that needs one can be played with. Without the matching handle a
/// gated or asked demo would block forever on an answer nobody can give,
/// and an agent demo would have no channel to stream its subagent on.
#[derive(Debug, Clone, Copy)]
pub(in crate::stream) struct Attached {
    /// The permission gate: the [`Play::Gated`] demos.
    pub(in crate::stream) gate: bool,
    /// The ask gate: the [`Play::Asked`] demo.
    pub(in crate::stream) ask: bool,
    /// The subagent registry: the [`Play::Agent`] demos.
    pub(in crate::stream) agents: bool,
    /// The goal registry: the [`Play::Goal`] demo.
    pub(in crate::stream) goals: bool,
}

impl Attached {
    /// Nothing attached — `turn_events`' posture, where every prompt
    /// resolves to a script.
    pub(in crate::stream) const NONE: Self = Self {
        gate: false,
        ask: false,
        agents: false,
        goals: false,
    };

    /// Everything attached — the app's own posture.
    #[cfg(test)]
    pub(in crate::stream) const ALL: Self = Self {
        gate: true,
        ask: true,
        agents: true,
        goals: true,
    };

    /// Can a demo that plays this way be played with what is attached?
    fn plays(self, play: Play) -> bool {
        match play {
            Play::Script(_) => true,
            Play::Gated(_) => self.gate,
            Play::Asked(_) => self.ask,
            Play::Agent(_) => self.agents,
            Play::Goal(_) => self.goals,
        }
    }
}

/// The scenario `cue` selects with what is `attached`: a demo needing a
/// handle the session did not hand over is skipped, and the prompt falls
/// through to a scripted turn — which is why `turn_events` can answer *any*
/// prompt.
///
/// Total by construction: [`SCENARIOS`]'s last entry matches everything.
pub(in crate::stream) fn select(cue: &Cue, attached: Attached) -> &'static Scenario {
    SCENARIOS
        .iter()
        .find(|scenario| attached.plays(scenario.play) && (scenario.selects)(cue))
        .unwrap_or(&SCENARIOS[SCENARIOS.len() - 1])
}
