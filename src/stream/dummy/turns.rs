//! The dummy's **scripted** turns: one pure `Cue -> Vec<StreamEvent>` per
//! scenario (`docs/testing/dummy-backend.md`).
//!
//! Everything here is deterministic and side-effect free, so a turn's whole
//! event order is unit-testable; [`super::DummyAi`] just plays a script back on
//! a thread with delays. The turns that need the *user* — the permission demos
//! — live in [`super::gated`] instead, because they block on the gate.
//!
//! Which one runs is [`super::scenario`]'s call, not a chain of `if`s here.

use std::time::Duration;

use super::super::{AgentCallDone, AgentSpec, StreamEvent, ToolCallFragment, ToolCallSummary};
use super::scenario::Cue;
use super::script::{
    MARKDOWN_TOUR, chunks, dummy_response, handoff, image_ack, reply_parts, tokens,
    tool_output_events,
};

/// The dummy's canned reasoning, streamed word-by-word as
/// [`StreamEvent::ThinkingChunk`]s during its thinking phase — the offline
/// stand-in for a real API's reasoning deltas.
///
/// It is **two lines** on purpose: the thinking stream previews the last rows
/// of the thought live and then collapses them into one `Thought for … · …
/// tokens` cell (`docs/rendering/thinking-stream.md`), so a first run should meet a
/// thought that actually moves rather than a single static line. With the
/// display off (`ALTER_ZERO_SHOW_THINKING=0`) it is counted and dropped, as it
/// always was.
const DUMMY_THINKING: &str = "Let me read the file first.\nThen edit it and run it.";

/// The dummy's canned tool-call "generation" fragments, streamed as
/// [`StreamEvent::ToolCallDelta`]s just before each batch — the pieces a real
/// model emits while producing a `tool_calls` request: the name, then the
/// arguments. These calls preview nothing, so they only feed the token tally
/// and the status ticks while the model *generates* them (like
/// [`DUMMY_THINKING`] does for reasoning, `docs/screen/status-indicator.md`). The
/// file-change demo's `write` is generated from its real arguments instead,
/// so the file streams into its cell (`files_turn`, `docs/tools/write-streaming.md`).
const DUMMY_READ_CALL: &[&str] = &["read", "{\"file_path\":", "\"about.py\"}"];
const DUMMY_ABOUT_EDIT_CALL: &[&str] = &[
    "edit",
    "{\"file_path\":",
    "\"about.py\",",
    "\"old_string\":",
];
const DUMMY_ABOUT_COMMAND: &str = if cfg!(windows) {
    "python about.py"
} else {
    "python3 about.py"
};
const DUMMY_ABOUT_SHELL: &str = if cfg!(windows) {
    crate::llm::tools::POWERSHELL_DISPLAY
} else {
    "Bash"
};
const DUMMY_PING_CALL: &[&str] = &["bash", "{\"command\":", "\"ping x.invalid\"}"];
const DUMMY_FIZZ_BASH_CALL: &[&str] = &["bash", "{\"command\":", "\"python3 fizzbuzz.py\"}"];
const DUMMY_EDIT_CALL: &[&str] = &[
    "edit",
    "{\"file_path\":",
    "\"fizzbuzz.py\",",
    "\"old_string\":",
    "…",
];

/// A scripted call's generation pieces as `tool_turn` takes them: its name
/// first, then its argument pieces.
fn pieces(call: &[&str]) -> Vec<String> {
    call.iter().map(|piece| (*piece).to_string()).collect()
}

/// One piece of a scripted call being "generated" — slot `index` of its
/// round, `name` on the piece that names the call, `arguments` on the rest
/// (`docs/tools/write-streaming.md`).
fn generating(index: usize, name: &str, arguments: &str) -> StreamEvent {
    StreamEvent::ToolCallDelta(ToolCallFragment {
        index,
        name: name.to_string(),
        arguments: arguments.to_string(),
    })
}

/// The **default turn's story**: alter-zero's own calling card, read, fixed,
/// and run — the loop a real coding agent spends its life in, and the reason
/// the three cells belong together.
///
/// The bug is the interesting part: `about.py` knows who wrote alter-zero —
/// it carries `CREATOR` and `HOME` right at the top — and then prints a card
/// that never mentions either. So the demo isn't editing a line at random: it
/// spots something the file already meant to say, wires it into the card, and
/// runs the script to prove it. The last cell is the credit itself, printed by
/// code the middle cell changed.
///
/// The file runs a few lines past the cell's ten-row peek on purpose: with
/// **Verbose output** on the committed `Read` carries the `… +N lines (ctrl+o
/// to expand)` tail, and off it folds into the `Read 1 file (ctrl+o to
/// expand)` line (`docs/tools/tool-groups.md`), so either way the turn that answers
/// *anything* is also the one that teaches the key — and the transcript has
/// something to expand that the inline cell doesn't show (`scripts/smoke.sh`
/// pages to `__main__` to prove it).
const DUMMY_ABOUT_PATH: &str = "about.py";
const DUMMY_ABOUT_V1: &str = "#!/usr/bin/env python3\n\
    \"\"\"Print the alter-zero calling card.\"\"\"\n\n\
    NAME = \"alter-zero\"\n\
    TAGLINE = \"an autonomous AI agent that lives in your terminal\"\n\
    CREATOR = \"linuztx\"\n\
    HOME = \"https://github.com/linuztx\"\n\n\n\
    def card() -> str:\n    \
    \"\"\"Return the calling card.\"\"\"\n    \
    return f\"{NAME} — {TAGLINE}\"\n\n\n\
    if __name__ == \"__main__\":\n    \
    print(card())";
/// The same file after the `edit`: one line, wiring the credit the card was
/// carrying all along into what it actually prints.
const DUMMY_ABOUT_V2: &str = "#!/usr/bin/env python3\n\
    \"\"\"Print the alter-zero calling card.\"\"\"\n\n\
    NAME = \"alter-zero\"\n\
    TAGLINE = \"an autonomous AI agent that lives in your terminal\"\n\
    CREATOR = \"linuztx\"\n\
    HOME = \"https://github.com/linuztx\"\n\n\n\
    def card() -> str:\n    \
    \"\"\"Return the calling card.\"\"\"\n    \
    return f\"{NAME} — {TAGLINE}\\n  created by {CREATOR} · {HOME}\"\n\n\n\
    if __name__ == \"__main__\":\n    \
    print(card())";
/// What the edited script prints — the payoff, and the proof the edit landed.
const DUMMY_ABOUT_OUTPUT: &str = "alter-zero — an autonomous AI agent that lives in your terminal\n  \
    created by linuztx · https://github.com/linuztx";

/// One scripted tool call: the two strings its `● name(args)` header shows, the
/// output **body** it resolves with, the exit code when it is a command, and
/// whether that body **streams** as live `ToolOutput` deltas first — a `bash`
/// command tails its output as it is produced, while a file tool returns all at
/// once, exactly as the real executor does (`docs/tools/tool-streaming.md`).
///
/// The body is what the tool *printed*: a command's `Exit code: N` frame is
/// added by [`ScriptedCall::result`], the same place the real executor adds it
/// (`llm::exec::run_bash` streams raw lines while the command runs and frames
/// the result only at the end — which is why the live tail never shows the
/// frame). A file tool's body is `llm::tools`' own numbered `Read`/`Wrote`/
/// `Updated` output, so its cell renders as the real numbered,
/// syntax-highlighted file change rather than a plain text peek
/// (`docs/tools/tools.md`).
pub(super) struct ScriptedCall {
    name: &'static str,
    args: String,
    /// The verbatim JSON arguments a live backend would send — recorded on
    /// the call so the demo replays losslessly like the real one.
    arguments: String,
    /// The short **model-facing** result, when it differs from the displayed
    /// `output` — the `write`/`edit` acks (`docs/tools/tools.md`). `None` for a
    /// tool whose display *is* what the model reads.
    ack: Option<String>,
    output: String,
    exit: Option<u8>,
    streams: bool,
}

impl ScriptedCall {
    /// A `read` of `path` resolving with the executor's numbered gutter.
    fn read(path: &str, source: &str) -> Self {
        Self {
            name: "Read",
            args: path.to_string(),
            arguments: serde_json::json!({ "file_path": path }).to_string(),
            ack: None,
            output: crate::llm::tools::format_read(source, None, None),
            exit: None,
            streams: false,
        }
    }

    /// A `bash` run of `command` printing `output` and exiting with `exit`.
    pub(super) fn command(command: &str, output: &str, exit: u8) -> Self {
        Self {
            name: "Bash",
            args: command.to_string(),
            arguments: serde_json::json!({ "command": command }).to_string(),
            ack: None,
            output: output.to_string(),
            exit: Some(exit),
            streams: true,
        }
    }

    /// A `bash` run of `command` the way a live model sends one, with its own
    /// `description` of what the command does — the words the collapsed
    /// group's live cell is headed by while it runs (`docs/tools/tool-groups.md`
    /// *The headline is the model's description*).
    fn described_command(command: &str, description: &str, output: &str, exit: u8) -> Self {
        Self {
            arguments: serde_json::json!({ "command": command, "description": description })
                .to_string(),
            ..Self::command(command, output, exit)
        }
    }

    /// One step of an interactive session (`docs/tools/bash-tools.md`): a `bash`
    /// launch or a companion call, named by its display `name` — which
    /// lowercases to the wire name, the task tools' convention — with its
    /// verbatim `arguments` and the session report it resolves with, already
    /// framed (`Running (session …)`, or `Exit code: N` once the program
    /// ends), so it is carried as it is. A companion names the demo's session
    /// by its command from the announcement on, as a live one does through
    /// the registry ([`crate::llm::tools::summarize_call_naming`]).
    fn step(name: &'static str, arguments: serde_json::Value, report: String) -> Self {
        let wire = name.to_ascii_lowercase();
        let arguments = arguments.to_string();
        let session =
            |id: &str| (id == DUMMY_SESSION_ID).then(|| DUMMY_SESSION_COMMAND.to_string());
        Self {
            name,
            args: crate::llm::tools::summarize_call_naming(&wire, &arguments, &session),
            arguments,
            ack: None,
            output: report,
            exit: None,
            streams: false,
        }
    }

    /// A `write` creating `path` with `content` — resolving with the real
    /// executor's report (`llm::exec::describe_change` calls the same
    /// [`crate::llm::tools::write_report`]; the demo's paths are already
    /// cwd-relative, so no `display_path` step is needed).
    pub(super) fn write(path: &str, content: &str) -> Self {
        Self {
            name: "Write",
            args: path.to_string(),
            arguments: serde_json::json!({ "file_path": path, "content": content }).to_string(),
            // The live executor's two-text split: the numbered body is the
            // cell, one line is what the model reads (`docs/tools/tools.md`).
            ack: Some(crate::llm::tools::write_ack(path, /*created=*/ true)),
            output: crate::llm::tools::write_report(path, content),
            exit: None,
            streams: false,
        }
    }

    /// An `edit` of `path` from `old` to `new`, resolving with the diff hunks
    /// — the executor's own [`crate::llm::tools::update_report`], the `write`
    /// twin.
    fn edit(path: &str, old: &str, new: &str) -> Self {
        Self {
            name: "Edit",
            args: path.to_string(),
            arguments: serde_json::json!({
                "file_path": path,
                "old_string": old,
                "new_string": new,
            })
            .to_string(),
            // The demo's edits replace the whole file in one match, so the
            // ack never needs the occurrence count.
            ack: Some(crate::llm::tools::edit_ack(path, 1)),
            output: crate::llm::tools::update_report(path, old, new),
            exit: None,
            streams: false,
        }
    }

    /// Did the call succeed (green) or fail (red)? A command's exit code
    /// decides; a file tool only ever resolves green here.
    fn ok(&self) -> bool {
        self.exit.is_none_or(|code| code == 0)
    }

    /// The output the `ToolEnd` carries — the body, framed with the exit code
    /// when this is a command (the executor's `Exit code: N\n{body}`).
    fn result(&self) -> String {
        match self.exit {
            Some(code) => format!("Exit code: {code}\n{}", self.output),
            None => self.output.clone(),
        }
    }

    /// This call as a batch-announcement entry.
    pub(super) fn summary(&self) -> ToolCallSummary {
        ToolCallSummary {
            name: self.name.to_string(),
            args: self.args.clone(),
        }
    }

    /// This call's `ToolStart`, carrying the verbatim arguments a live
    /// backend sends — so the offline demo's Ctrl+D shows the same replayed
    /// shape the real one does (`docs/context/context.md`).
    pub(super) fn start(&self) -> StreamEvent {
        StreamEvent::ToolStart {
            name: self.name.to_string(),
            args: self.args.clone(),
            detail: None,
            arguments: Some(self.arguments.clone()),
        }
    }

    /// This call's resolution: the plain `ToolEnd` most tools send, or —
    /// for the file tools, whose model-facing result is the short ack while
    /// the cell keeps the numbered body — the `ToolAnswered` two-text event
    /// the live loop sends for them.
    pub(super) fn end(&self) -> StreamEvent {
        match &self.ack {
            Some(ack) => StreamEvent::ToolAnswered {
                display: self.result(),
                result: ack.clone(),
                truncated: false,
                run: crate::stream::ToolRun::default(),
            },
            None => StreamEvent::ToolEnd {
                output: self.result(),
                ok: self.ok(),
                truncated: false,
                run: crate::stream::ToolRun::default(),
            },
        }
    }
}

/// The **default** turn's batch — one errand in three steps: read the calling
/// card, wire in the credit it was carrying but never printing, run it and see
/// the credit come back. Announced up front, so while the `Read` runs the
/// `Edit` and the `Bash` show `⎿ Waiting…` (the visible batch, offline; see
/// `docs/tools/parallel-tools.md`).
///
/// Each call earns its place by what it *shows*: the numbered read, the diff's
/// green and red rows, and a command whose output proves the edit landed. Three
/// unrelated calls would demo the same widgets and teach nothing.
fn default_batch() -> Vec<ScriptedCall> {
    vec![
        ScriptedCall::read(DUMMY_ABOUT_PATH, DUMMY_ABOUT_V1),
        ScriptedCall::edit(DUMMY_ABOUT_PATH, DUMMY_ABOUT_V1, DUMMY_ABOUT_V2),
        ScriptedCall {
            name: DUMMY_ABOUT_SHELL,
            ..ScriptedCall::command(DUMMY_ABOUT_COMMAND, DUMMY_ABOUT_OUTPUT, 0)
        },
    ]
}

/// The vivid **three-call parallel `Bash(ping …)` batch** — the user's example,
/// opt-in via a prompt mentioning "parallel" so the default turn keeps its
/// compact footprint and every unrelated smoke phase keeps its sizing. All
/// three are announced up front, so while the first runs the other two show
/// `⎿ Waiting…`; two resolve green, one red. See `docs/tools/parallel-tools.md`.
fn parallel_batch() -> Vec<ScriptedCall> {
    vec![
        ScriptedCall::command("ping -c 20 google.com", DUMMY_PING_GOOGLE, 0),
        ScriptedCall::command("ping -c 20 facebook.com", DUMMY_PING_FACEBOOK, 0),
        ScriptedCall::command("ping -c 20 x.invalid", DUMMY_PING_FAIL, DUMMY_PING_EXIT),
    ]
}

const DUMMY_PING_GOOGLE: &str = "PING google.com (142.250.72.14): 56 data bytes\n\
    64 bytes from 142.250.72.14: icmp_seq=0 ttl=117 time=12.3 ms\n\
    64 bytes from 142.250.72.14: icmp_seq=1 ttl=117 time=11.8 ms\n\
    64 bytes from 142.250.72.14: icmp_seq=2 ttl=117 time=12.0 ms\n\
    --- google.com ping statistics ---\n\
    3 packets transmitted, 3 packets received, 0.0% packet loss";
const DUMMY_PING_FACEBOOK: &str = "PING facebook.com (157.240.1.35): 56 data bytes\n\
    64 bytes from 157.240.1.35: icmp_seq=0 ttl=52 time=41.6 ms\n\
    64 bytes from 157.240.1.35: icmp_seq=1 ttl=52 time=39.2 ms\n\
    --- facebook.com ping statistics ---\n\
    2 packets transmitted, 2 packets received, 0.0% packet loss";
/// The `parallel` demo's failing command: an unresolvable host, so that batch
/// shows a red cell beside its green ones. The failure travels as the
/// executor's exit code, which the model reads in its context while the cell
/// shows only `ping`'s own message under the red bullet, as a live one does.
const DUMMY_PING_FAIL: &str = "ping: cannot resolve x.invalid: Unknown host";
/// `ping`'s "unknown host" exit status — what a real shell reports.
const DUMMY_PING_EXIT: u8 = 68;

/// The **file-change** demo's script (`docs/tools/tools.md`): a fizzbuzz with the
/// classic bug — `i % 3` tested before `i % 15`, so 15 prints `Fizz` — written,
/// then fixed, then run. It is the only offline demo of the `Write`/`Edit`
/// cells, and the whole point is their *rendering*: `Wrote` shows the new
/// file numbered, `Updated` shows only the touched hunk with its added rows
/// tinted green and its removed one red.
const DUMMY_FIZZBUZZ_PATH: &str = "fizzbuzz.py";
const DUMMY_FIZZBUZZ_V1: &str = "#!/usr/bin/env python3\n\
    \"\"\"Print FizzBuzz for the first n numbers.\"\"\"\n\n\n\
    def fizzbuzz(n: int) -> None:\n    \
    for i in range(1, n + 1):\n        \
    if i % 3 == 0:\n            \
    print(\"Fizz\")\n        \
    elif i % 5 == 0:\n            \
    print(\"Buzz\")\n        \
    else:\n            \
    print(i)\n\n\n\
    if __name__ == \"__main__\":\n    \
    fizzbuzz(15)";
const DUMMY_FIZZBUZZ_V2: &str = "#!/usr/bin/env python3\n\
    \"\"\"Print FizzBuzz for the first n numbers.\"\"\"\n\n\n\
    def fizzbuzz(n: int) -> None:\n    \
    for i in range(1, n + 1):\n        \
    if i % 15 == 0:\n            \
    print(\"FizzBuzz\")\n        \
    elif i % 3 == 0:\n            \
    print(\"Fizz\")\n        \
    elif i % 5 == 0:\n            \
    print(\"Buzz\")\n        \
    else:\n            \
    print(i)\n\n\n\
    if __name__ == \"__main__\":\n    \
    fizzbuzz(15)";
/// What the **fixed** script prints — the payoff, and long enough that its
/// `Bash` cell collapses to the four-line peek with a `… +N lines` tail.
const DUMMY_FIZZBUZZ_OUTPUT: &str =
    "1\n2\nFizz\n4\nBuzz\nFizz\n7\n8\nFizz\nBuzz\n11\nFizz\n13\n14\nFizzBuzz";

/// The file-change demo's batch: create the buggy script, `edit` the bug out,
/// then run it — announced up front like every other batch, so the `Edit` and
/// the `Bash` sit at `⎿ Waiting…` while the `Write` runs.
fn files_batch() -> Vec<ScriptedCall> {
    vec![
        ScriptedCall::write(DUMMY_FIZZBUZZ_PATH, DUMMY_FIZZBUZZ_V1),
        ScriptedCall::edit(DUMMY_FIZZBUZZ_PATH, DUMMY_FIZZBUZZ_V1, DUMMY_FIZZBUZZ_V2),
        ScriptedCall::command(
            &format!("python3 {DUMMY_FIZZBUZZ_PATH}"),
            DUMMY_FIZZBUZZ_OUTPUT,
            0,
        ),
    ]
}

/// The dummy's **subagent demo** (`docs/agents/agent-tool.md`): a two-agent group is
/// announced, "runs" for [`AGENT_DELAY`] (the live tree cell shows, each row
/// `⎿ Initializing…`), then resolves with canned final responses. A prompt
/// also mentioning "background" launches the group in background mode instead
/// — the calls resolve at once with launch texts and the roster entries stay
/// running (stoppable with `x`, the manager demo). Each entry is
/// `(id, description, prompt, response)`; ids use the roster's `a…` shape.
const DUMMY_AGENTS: &[(&str, &str, &str, &str)] = &[
    (
        "ademowars",
        "Fetch current weather and time in Warsaw",
        "What is the current weather and time in Warsaw, Poland? Provide the \
         temperature, conditions, and local time.",
        "Warsaw is currently 19°C and partly cloudy; the local time is 14:32 CEST.",
    ),
    (
        "ademomnla",
        "Fetch current weather and time in Manila",
        "What is the current weather and time in Manila, Philippines? Provide the \
         temperature, conditions, and local time.",
        "Manila is currently 28°C with patchy rain; the local time is 20:32 PST.",
    ),
];

/// How long the dummy's scripted agent group "runs" between its announcement
/// and its resolution — long enough that the live tree cell (and the footer
/// roster's `Initializing…` rows) are visible.
pub const AGENT_DELAY: Duration = Duration::from_millis(1600);

/// The opening of codex's `/compact` summarization prompt
/// ([`crate::context::SUMMARIZATION_PROMPT`]) — how the registry recognizes a
/// compact turn's request and scripts a text-only summary for it.
pub(in crate::stream) const COMPACT_PROMPT_MARKER: &str =
    "You are performing a CONTEXT CHECKPOINT COMPACTION";

/// The dummy's canned `/compact` summary — streamed word-by-word like every
/// reply, captured (never rendered) by the compact turn (docs/context/compact.md).
const DUMMY_COMPACT_SUMMARY: &str = "Progress so far: this is a canned handoff summary from the dummy backend. \
     Key decisions: none - no real model is attached. Next steps: keep \
     chatting; the compacted context now rides this summary.";

/// The events a user-facing reply **opens** with: an acknowledgement of any
/// Ctrl+V images, since the dummy can't actually see them. Visible proof the
/// typed image channel (codex's `UserInput::LocalImage`) carried the paths to
/// the backend; a real vision model would read the files instead. Empty when
/// no images rode along. See `docs/input/image-paste.md`.
fn opening(cue: &Cue) -> Vec<StreamEvent> {
    image_ack(cue.images())
        .map(|ack| chunks(&ack).into_iter().map(StreamEvent::Chunk).collect())
        .unwrap_or_default()
}

/// The narration for a demo that isn't the default turn: each one describes
/// the work it is actually doing, so the reply and the cells under it agree.
/// Same two-part shape as the rotating [`dummy_response`] replies — the text
/// before the turn's work, a blank line, the text after — and each closes on
/// the `/login` → `/model` hand-off, since any of them can be a session's
/// first turn. See `docs/testing/dummy-backend.md`.
const PARALLEL_REPLY: &str = concat!(
    "Three at once, coming up. A real model asks for its parallel calls in one \
     round; these are scripted, but the choreography is identical.\n\n",
    "The whole batch was announced before any of it ran, and the calls ran one \
     after another — the one that couldn't resolve its host came back failed. \
     With **Verbose output** on in `/settings` each has a cell of its own: the \
     ones still queued sit at `⎿ Waiting…` while the front one tails its output \
     live.\n\n",
    handoff!()
);

const AGENTS_REPLY: &str = concat!(
    "On it — this one is worth handing to a couple of subagents. Each runs its own \
     tool loop over its own context; the tree below tracks them.\n\n",
    "Both reported back. **ctrl+b** moves a live group to the background, **↓** \
     steps into the roster, and **enter** on an agent opens its own session so you \
     can chat with it. Ask for *background agents* to watch that happen.\n\n",
    handoff!()
);

const FILES_REPLY: &str = concat!(
    "Sure — the file-change rendering is my favourite part. Watch: I'll write a \
     small script with a classic bug in it, fix the bug, then run it.\n\n",
    "There's the pair. A `Write` numbers the whole new file; an `Edit` shows only \
     the hunk it touched, added lines tinted green and removed ones red. In the \
     default **auto** mode changes like these run without asking; in **manual** mode \
     (**shift+tab** cycles the mode) both would have asked you first — switch to it \
     and type *permission demo* to see that prompt.\n\n",
    handoff!()
);

const HOOKS_REPLY: &str = concat!(
    "Sure — lifecycle hooks are your own commands wedged into my tool loop. \
     You configure them in `~/.alter-zero/hooks.json`; I'll try two `bash` \
     calls so you can see both halves.\n\n",
    "That's the pair. The first call never ran: a **PreToolUse** hook exited \
     `2`, so its stderr became the refusal — a red cell naming the event, \
     the hook and the `hooks.json` it is configured in; I read the same, \
     plus a line telling me not to retry. The second ran, and a \
     **PostToolUse** hook attached a note; the dim `⎿` row is the record, and \
     the text itself rides into my context rather than onto the cell."
);

/// The round the demo's **Stop** hook buys: what the turn says once it has
/// read the hook's feedback, closing on the hand-off like every demo.
const HOOKS_CONTINUATION: &str = concat!(
    "And as I went to finish, a **Stop** hook exited `2`: its stderr came \
     back to me as feedback — the `Ran 1 Stop hook` cell above, with the \
     hook itself one **ctrl+o** away — so this paragraph is the round it \
     bought. Hooks can also rewrite a call's arguments or answer the \
     permission prompt in your place.\n\n",
    handoff!()
);

/// What the demo's Stop hook says when it blocks — its stderr.
const HOOKS_STOP_REASON: &str = "Before you finish, explain what a Stop hook does.";

/// The **lifecycle-hooks** demo (`docs/extensions/hooks.md`): a `PreToolUse` hook
/// blocking a destructive command, then a `PostToolUse` hook annotating one
/// that ran.
///
/// The refusal texts come from [`crate::llm::hooks::block_texts`] and the
/// annotated call's row from [`crate::llm::hooks::context_added_note`] — the
/// very functions the live runner calls — so the offline cells are
/// byte-for-byte the ones a real `hooks.json` produces, the same rule every
/// other scripted demo follows with the real executor's formatters.
pub(in crate::stream) fn hooks_turn(cue: &Cue) -> Vec<StreamEvent> {
    const BLOCKED: &str = "rm -rf build/";
    const ALLOWED: &str = "ls -la src";
    const HOOK_REASON: &str = "no destructive deletes outside ./tmp";
    const HOOK_COMMAND: &str = "~/.alter-zero/hooks/no-deletes.sh";
    // Already in the cell's `~` form, so no home is needed to name it.
    const HOOKS_FILE: &str = "~/.alter-zero/hooks.json";

    let (first, second) = reply_parts(HOOKS_REPLY);
    let ran = ScriptedCall::command(ALLOWED, "total 8\ndrwxr-xr-x  app\ndrwxr-xr-x  ui\n", 0);
    let batch = [
        ToolCallSummary {
            name: "Bash".to_string(),
            args: BLOCKED.to_string(),
        },
        ran.summary(),
    ];

    let mut events = opening(cue);
    events.extend(say(&first));
    events.push(StreamEvent::ToolBatch(batch.to_vec()));

    // The blocked call: a Start/Rejected pair and no ToolEnd — nothing ran.
    events.push(StreamEvent::ToolStart {
        name: "Bash".to_string(),
        args: BLOCKED.to_string(),
        detail: None,
        arguments: Some(serde_json::json!({ "command": BLOCKED }).to_string()),
    });
    // Both texts, as the live runner sends them: the red cell names the
    // event, the hook and its file; the other — the same plus the line on
    // what to do — is what the model reads, and what the rollout keeps on
    // `ToolCall::context_output`, so Ctrl+D and a `/resume` show it too.
    let (display, result) = crate::llm::hooks::block_texts(
        crate::hooks::HookEvent::PreToolUse.name(),
        &crate::hooks::HookBlock {
            reason: HOOK_REASON.to_string(),
            hook: Some(crate::hooks::HookOrigin {
                command: HOOK_COMMAND.to_string(),
                file: Some(HOOKS_FILE.into()),
            }),
        },
        None,
    );
    events.push(StreamEvent::ToolRejected {
        display,
        result,
        // The hook refused it, so nothing ran and nothing was capped.
        truncated: false,
        run: crate::stream::ToolRun::default(),
    });

    // The allowed call, with the hook's provenance row on its resolved cell.
    events.push(ran.start());
    events.push(StreamEvent::ToolNote(
        crate::llm::hooks::context_added_note(crate::hooks::HookEvent::PostToolUse.name()),
    ));
    events.push(StreamEvent::ToolEnd {
        output: ran.result(),
        ok: true,
        truncated: false,
        run: crate::stream::ToolRun::default(),
    });

    events.extend(say(&second));
    // A Stop hook that blocks as the turn would finish (docs/extensions/hooks.md *The
    // hook-run cell*): its run read the way the live runner reads one, the
    // feedback worded by the very function the live loop calls
    // (`llm::hooks::stop_feedback_texts`) and the cell built by the live
    // builder (`llm::hooks::hook_report`), so the `● Ran 1 Stop hook` cell
    // and the Ctrl+O expansion are byte-for-byte the live ones. Then the
    // round it bought.
    let stop = crate::hooks::HookEvent::Stop;
    let run = crate::hooks::HookRun {
        command: "~/.alter-zero/hooks/stop.sh".to_string(),
        file: Some(HOOKS_FILE.into()),
        exit_code: Some(2),
        stderr: HOOKS_STOP_REASON.to_string(),
        elapsed: std::time::Duration::from_millis(120),
        ..crate::hooks::HookRun::default()
    };
    let parsed = crate::hooks::parse_run(&run, stop);
    let block = crate::hooks::merge(vec![parsed.clone()])
        .block()
        .expect("an exit 2 blocks");
    let (label, text) = crate::llm::hooks::stop_feedback_texts(&block);
    events.push(StreamEvent::HookNote {
        label,
        text,
        report: crate::llm::hooks::hook_report(stop, &[(run, parsed)], &[], None),
    });
    events.extend(say(HOOKS_CONTINUATION));
    events.push(StreamEvent::StreamDone);
    events
}

/// The **prompt-block** demo (`docs/extensions/hooks.md`): a `UserPromptSubmit` hook
/// refusing the submission. The single scripted event is the whole
/// contract — sent instead of `StreamDone`, nothing follows it — and the
/// loop's arm does the rest: the echoed `❯` message rolls back out of
/// history and scrollback, the text returns to the composer, and the red
/// reason-only notice is the record.
pub(in crate::stream) fn prompt_block_turn(_cue: &Cue) -> Vec<StreamEvent> {
    vec![StreamEvent::PromptBlocked {
        reason: "no prompts about hooks while the hooks demo is running".to_string(),
    }]
}

/// Stream `text` word-by-word as reply chunks.
fn say(text: &str) -> Vec<StreamEvent> {
    chunks(text).into_iter().map(StreamEvent::Chunk).collect()
}

/// The task-tools demo's narration, one segment per round of task calls —
/// each finalises as its own `●` bullet when the calls after it flush the
/// buffer (invariant 4), Claude Code's rhythm. The last closes on the
/// hand-off like every user-facing script.
const TASKS_SEGMENTS: [&str; 4] = [
    "Happy to demo the task tools. I'll plan a tiny feature as a structured \
     task list — watch the checklist that appears under the status line as I \
     create the tasks.",
    "Three tasks created, all pending. Now the dependencies: the core logic \
     waits on the setup, and the tests wait on the core logic — the blocked \
     rows name their blockers.",
    "Time to work through it: setup first (the spinner is wearing that \
     task's label now), then complete it and pick up the core logic — \
     watch the tick turn green and the next row unblock.",
    concat!(
        "That's the whole lifecycle — create, link, work, complete — and not \
         one of those calls printed a tool cell: the checklist is the \
         display. The full record of every call is in **ctrl+o**, and the \
         list survives a `/resume`.\n\n",
        "Two of them still have work left, so the list stays with you: it \
         sits above the composer while you read, and rides the next turn's \
         spinner. Ask me to *finish every task* to see the other ending.\n\n",
        handoff!()
    ),
];

/// The finished twin's narration (the [`tasks_finished_turn`] demo), in the
/// same segment shape: the text before the calls, then the closing after
/// them. Two rounds, so two segments.
const TASKS_FINISHED_SEGMENTS: [&str; 2] = [
    "A short one, taken all the way to done: two tasks, both walked from \
     pending through in progress to completed. Watch the checklist under \
     the spinner.",
    concat!(
        "Everything's ✔. That list is yours only until this turn ends — with \
         nothing outstanding there's no panel above your composer, and your \
         next message starts clean: a finished checklist is swept for good \
         rather than following you around. The ids don't come back either, \
         so a new plan opens at **#3**.\n\n",
        handoff!()
    ),
];

/// Run one task tool call against the demo's live [`crate::tasks::TaskStore`]
/// and emit it exactly as the real agent loop would: the display name, the
/// header summary, the **real executor's result text**, and the post-call
/// snapshot (`docs/tools/task-tools.md`, the dummy-backend rule — offline cells are
/// byte-for-byte what the live path produces).
fn task_call(store: &mut crate::tasks::TaskStore, wire: &str, args: &str) -> StreamEvent {
    let (output, ok) = match store.run_tool(wire, args) {
        Ok(text) => (text, true),
        Err(text) => (text, false),
    };
    StreamEvent::TaskCall {
        name: crate::tasks::task_display_name(wire)
            .expect("the demo only scripts task tools")
            .to_string(),
        args: crate::llm::tools::summarize_call(wire, args),
        arguments: args.to_string(),
        output,
        ok,
        tasks: store.clone(),
    }
}

/// The **task-tools** demo (`docs/tools/task-tools.md`): create three tasks, wire
/// the dependency chain, then work the first one to completion — the live
/// checklist under the status line, the `› blocked by #n` suffixes, the
/// spinner wearing the active task's label, and the green tick all show,
/// which no other offline demo covers. The calls resolve through a real
/// [`crate::tasks::TaskStore`], so every result string and snapshot is
/// exactly what the live executor would produce.
pub(in crate::stream) fn tasks_turn(cue: &Cue) -> Vec<StreamEvent> {
    use crate::tasks::{TASK_CREATE_TOOL, TASK_UPDATE_TOOL, TaskStore};
    let mut store = TaskStore::new();
    let mut events = opening(cue);
    let rounds: [&[(&str, &str)]; 3] = [
        &[
            (
                TASK_CREATE_TOOL,
                r#"{"subject":"Set up the project structure","description":"Create the crate layout and wire the CI config.","activeForm":"Setting up the project structure"}"#,
            ),
            (
                TASK_CREATE_TOOL,
                r#"{"subject":"Write the core logic","description":"Implement the feature and its error handling.","activeForm":"Writing the core logic"}"#,
            ),
            (
                TASK_CREATE_TOOL,
                r#"{"subject":"Add tests","description":"Unit tests over the new module.","activeForm":"Adding tests"}"#,
            ),
        ],
        &[
            (TASK_UPDATE_TOOL, r#"{"taskId":"2","addBlockedBy":["1"]}"#),
            (TASK_UPDATE_TOOL, r#"{"taskId":"3","addBlockedBy":["2"]}"#),
        ],
        &[
            (TASK_UPDATE_TOOL, r#"{"taskId":"1","status":"in_progress"}"#),
            (TASK_UPDATE_TOOL, r#"{"taskId":"1","status":"completed"}"#),
            (TASK_UPDATE_TOOL, r#"{"taskId":"2","status":"in_progress"}"#),
        ],
    ];
    for (segment, calls) in TASKS_SEGMENTS.iter().zip(rounds.iter()) {
        events.extend(say(segment));
        for (wire, args) in *calls {
            // The model "generating" the call ticks the tally, like every
            // other scripted round (docs/screen/status-indicator.md).
            events.push(generating(0, wire, "(…)"));
            events.push(task_call(&mut store, wire, args));
        }
    }
    events.extend(say(TASKS_SEGMENTS[TASKS_SEGMENTS.len() - 1]));
    events.push(StreamEvent::StreamDone);
    events
}

/// The task demo's **finished** twin (cue: a todo prompt that also says
/// "finish"): a two-task list walked to all-✔. It exists for the end state
/// the [`tasks_turn`] demo deliberately never reaches — the checklist takes
/// its bow inside this turn, shows nothing at rest, and is swept for good at
/// the next turn's start — so both the offline suite and `smoke.sh` can drive
/// the stale-list rule (`docs/tools/task-tools.md`).
pub(in crate::stream) fn tasks_finished_turn(cue: &Cue) -> Vec<StreamEvent> {
    use crate::tasks::{TASK_CREATE_TOOL, TASK_UPDATE_TOOL, TaskStore};
    let mut store = TaskStore::new();
    let mut events = opening(cue);
    events.extend(say(TASKS_FINISHED_SEGMENTS[0]));
    for (wire, args) in [
        (
            TASK_CREATE_TOOL,
            r#"{"subject":"Create the demo workspace","description":"Make a scratch dir for the demo.","activeForm":"Creating the demo workspace"}"#,
        ),
        (
            TASK_CREATE_TOOL,
            r#"{"subject":"Run the demo script","description":"Execute it and check the output.","activeForm":"Running the demo script"}"#,
        ),
        (TASK_UPDATE_TOOL, r#"{"taskId":"1","status":"in_progress"}"#),
        (TASK_UPDATE_TOOL, r#"{"taskId":"1","status":"completed"}"#),
        (TASK_UPDATE_TOOL, r#"{"taskId":"2","status":"in_progress"}"#),
        (TASK_UPDATE_TOOL, r#"{"taskId":"2","status":"completed"}"#),
    ] {
        events.push(generating(0, wire, "(…)"));
        events.push(task_call(&mut store, wire, args));
    }
    events.extend(say(TASKS_FINISHED_SEGMENTS[1]));
    events.push(StreamEvent::StreamDone);
    events
}

/// `/compact`'s summarization request plays a **text-only** canned summary —
/// no thinking phase, no tool batch (codex sends the summarize request with no
/// tools) — so the offline dummy path (and `smoke.sh`) can drive the whole
/// compact flow with no provider (docs/context/compact.md). It is the one scripted
/// turn with no image acknowledgement: the loop builds this request itself and
/// never attaches images to it.
pub(in crate::stream) fn compact_turn(_cue: &Cue) -> Vec<StreamEvent> {
    let mut events = say(DUMMY_COMPACT_SUMMARY);
    events.push(StreamEvent::StreamDone);
    events
}

/// The markdown-table demo as a **text-only** turn: no thinking pause and no
/// tool batch — a tool call would split the reply around it, flushing the
/// block early — so the whole table streams through the strip preview and its
/// block commits at the close (docs/rendering/table-streaming.md).
pub(in crate::stream) fn table_turn(cue: &Cue) -> Vec<StreamEvent> {
    let mut events = opening(cue);
    events.extend(say(&dummy_response(cue.text())));
    events.push(StreamEvent::StreamDone);
    events
}

/// The slow-stream stress demo (`docs/architecture/slow-stream.md`): the whole
/// [`MARKDOWN_TOUR`] as **one** text-only message — no thinking phase and no
/// tool calls, which would split the reply around them — streamed in
/// [`tokens`]' token-sized pieces rather than words, so the boundaries land
/// inside markers and across line breaks the way a real model's do. Played
/// at the dummy's chunk pace, which `ALTER_ZERO_CHUNK_DELAY_MS` slows to a
/// struggling model's few tokens a second.
pub(in crate::stream) fn markdown_turn(cue: &Cue) -> Vec<StreamEvent> {
    let mut events = opening(cue);
    events.extend(tokens(MARKDOWN_TOUR).into_iter().map(StreamEvent::Chunk));
    events.push(StreamEvent::StreamDone);
    events
}

/// The subagent demo (docs/agents/agent-tool.md): the first half of the text, then
/// the scripted two-agent group — announced, "running" for [`AGENT_DELAY`],
/// resolved — then the closing text. A prompt also mentioning "background"
/// launches it in background mode, so the calls resolve at once with launch
/// texts and the roster entries stay running.
pub(in crate::stream) fn agents_turn(cue: &Cue) -> Vec<StreamEvent> {
    let background = cue.mentions("background");
    let (first, second) = reply_parts(AGENTS_REPLY);
    let mut events = opening(cue);
    events.extend(say(&first));
    events.push(StreamEvent::AgentBatch {
        background,
        agents: DUMMY_AGENTS
            .iter()
            .map(|&(id, description, prompt, _)| AgentSpec {
                id: id.to_string(),
                description: description.to_string(),
                agent_type: "general-purpose".to_string(),
                prompt: prompt.to_string(),
                background,
                call_id: None,
                arguments: None,
            })
            .collect(),
    });
    events.push(StreamEvent::AgentGroupDone {
        background,
        agents: DUMMY_AGENTS
            .iter()
            .map(|&(id, description, _, response)| AgentCallDone {
                id: id.to_string(),
                output: if background {
                    // The real executor's own acknowledgement (the
                    // dummy-backend rule: offline cells carry live output).
                    crate::llm::backend::agent_launch_text(id, description)
                } else {
                    response.to_string()
                },
                ok: true,
            })
            .collect(),
    });
    events.extend(say(&second));
    events.push(StreamEvent::StreamDone);
    events
}

/// The vivid three-call `Bash(ping …)` batch — the user's example.
pub(in crate::stream) fn parallel_turn(cue: &Cue) -> Vec<StreamEvent> {
    tool_turn(
        cue,
        PARALLEL_REPLY,
        &[pieces(DUMMY_PING_CALL)],
        &parallel_batch(),
    )
}

/// The **file-change** demo (`docs/tools/tools.md`): write a buggy fizzbuzz, `edit`
/// the bug out, then run it — so the numbered `Wrote` body and the tinted
/// `Updated` hunk both show, which no other offline demo covers.
pub(in crate::stream) fn files_turn(cue: &Cue) -> Vec<StreamEvent> {
    let batch = files_batch();
    // The `write` is generated the way a live model generates one — its real
    // JSON arguments in token-sized pieces — so the file streams into its
    // cell offline too (docs/tools/write-streaming.md); the other two calls are
    // short enough that their scripted pieces say the same thing.
    let mut write = vec![batch[0].name.to_ascii_lowercase()];
    write.extend(tokens(&batch[0].arguments));
    tool_turn(
        cue,
        FILES_REPLY,
        &[write, pieces(DUMMY_EDIT_CALL), pieces(DUMMY_FIZZ_BASH_CALL)],
        &batch,
    )
}

/// The **default** turn, and the fallback for any prompt no other scenario
/// claims: stream the opening text, *think* for a moment, run the compact
/// read, edit and native shell batch, then stream the closing text and
/// finish. This is the turn a first run meets, so its reply is the guided
/// tour that ends on the `/login` → `/model` hand-off (`docs/testing/dummy-backend.md`).
pub(in crate::stream) fn tools_turn(cue: &Cue) -> Vec<StreamEvent> {
    tool_turn(
        cue,
        &dummy_response(cue.text()),
        &[
            pieces(DUMMY_READ_CALL),
            pieces(DUMMY_ABOUT_EDIT_CALL),
            vec![
                crate::llm::tools::SHELL_TOOL.to_string(),
                "{\"command\":".to_string(),
                serde_json::json!(DUMMY_ABOUT_COMMAND).to_string(),
            ],
        ],
        &default_batch(),
    )
}

/// The shared envelope every tool turn uses: the opening text, a thinking
/// phase, the model "generating" the calls (`deltas`, one group per call —
/// their fragments tick the token tally like reasoning), the batch announced up
/// front so the not-yet-run calls show `⎿ Waiting…`, the calls executed in
/// order, then the closing text.
///
/// `reply` is split around the work by [`reply_parts`], at its first blank
/// line: a tool call finalises the text before it as its own history message
/// (invariant 4), so a mid-paragraph split would leave two broken blocks.
///
/// Every `ToolStart` still lands immediately before its `ToolEnd`, so
/// execution stays sequential — one running call at a time, exactly what the
/// UI's "at most one running tool" invariant expects (`docs/tools/parallel-tools.md`).
fn tool_turn(
    cue: &Cue,
    reply: &str,
    deltas: &[Vec<String>],
    batch: &[ScriptedCall],
) -> Vec<StreamEvent> {
    let (first, second) = reply_parts(reply);
    let mut events = opening(cue);
    events.extend(say(&first));
    events.push(StreamEvent::ThinkingStart);
    events.extend(
        chunks(DUMMY_THINKING)
            .into_iter()
            .map(StreamEvent::ThinkingChunk),
    );
    events.push(StreamEvent::ThinkingEnd);
    // Each call's group opens on its name, the pieces after it are its
    // arguments, and the group's place in the round is its slot — the shape
    // a live round's pieces take (docs/tools/write-streaming.md).
    for (slot, call) in deltas.iter().enumerate() {
        if let Some((name, pieces)) = call.split_first() {
            events.push(generating(slot, name, ""));
            for piece in pieces {
                events.push(generating(slot, "", piece));
            }
        }
    }
    events.push(StreamEvent::ToolBatch(
        batch.iter().map(ScriptedCall::summary).collect(),
    ));
    for call in batch {
        events.push(call.start());
        // A streaming call's output arrives line-by-line so the live cell
        // tails it — the raw lines the command printed, never the `Exit code:`
        // frame, which the executor only adds when it resolves. The
        // authoritative ToolEnd then commits the finished cell
        // (docs/tools/tool-streaming.md).
        if call.streams {
            events.extend(tool_output_events(&call.output));
        }
        events.push(call.end());
    }
    events.extend(say(&second));
    events.push(StreamEvent::StreamDone);
    events
}

/// The **interactive-shell** demo's narration (`docs/tools/bash-tools.md`): the
/// terminal every command runs in, and what else the same tools drive.
const INTERACTIVE_REPLY: &str = concat!(
    "That installer only runs in a real terminal — which every command gets — \
     so I'll start it and answer its questions one at a time, reading each \
     before I reply.\n\n",
    "Done: each answer went in with Enter, and the script exited on its own \
     after the last one. The same tools drive a REPL (`python3`, `psql`), \
     a full-screen program like `vim` or `less` — I read its screen — and a \
     password prompt, which I never guess: I ask you. A session still running \
     when I stop is in the footer's shell count, and **↓** opens the manager to \
     end it.\n\n",
    handoff!()
);

/// The session the interactive demo's calls run in — an id in the registry's
/// own shape (`b` + eight base-36 characters).
const DUMMY_SESSION_ID: &str = "b7x2k9m1q";

/// The command the interactive demo's session runs.
const DUMMY_SESSION_COMMAND: &str = "./configure.sh";

/// The interactive demo's install bar at `pct` percent — ten cells wide.
fn install_bar(pct: usize) -> String {
    let filled = pct / 10;
    format!(
        "Installing  [{}{}] {pct:>3}%",
        "#".repeat(filled),
        " ".repeat(10 - filled)
    )
}

/// The **interactive-shell** demo (`docs/tools/bash-tools.md`): a setup wizard
/// launched with `bash`, stopping at its first prompt; an answer typed in
/// with `bashsend`, met by the next question; and the last answer, which
/// ends the program. One call a round — the model reads each question before
/// it answers — and every result the real [`crate::pty::report::report`], so
/// the offline cells (and the dim `Waiting for input · session …` rows under
/// them) are the live ones; each answer's header is the executor's own
/// refinement ([`crate::llm::tools::session_title`]).
pub(in crate::stream) fn interactive_turn(cue: &Cue) -> Vec<StreamEvent> {
    use crate::pty::report::{Status, View, Waiting, report};
    let lines = |text: &str| View::Lines {
        text: text.to_string(),
        omitted: 0,
        at: String::new(),
    };
    let waiting = Status::Running {
        waiting: Waiting::Input,
    };
    let steps = [
        ScriptedCall::step(
            "Bash",
            serde_json::json!({
                "command": DUMMY_SESSION_COMMAND,
                "description": "Run the setup wizard",
            }),
            report(DUMMY_SESSION_ID, waiting, &lines("Project name:")),
        ),
        ScriptedCall::step(
            crate::llm::tools::BASH_SEND_DISPLAY,
            serde_json::json!({ "session_id": DUMMY_SESSION_ID, "input": "demo<Enter>" }),
            report(
                DUMMY_SESSION_ID,
                waiting,
                &lines("Project name: demo\nInstall into ./demo? [Y/n]"),
            ),
        ),
        ScriptedCall::step(
            crate::llm::tools::BASH_SEND_DISPLAY,
            serde_json::json!({ "session_id": DUMMY_SESSION_ID, "input": "y<Enter>" }),
            report(
                DUMMY_SESSION_ID,
                Status::Exited(Some(0)),
                &lines(&format!(
                    "Install into ./demo? [Y/n] y\n{}\nCreated ./demo (3 files).",
                    install_bar(100)
                )),
            ),
        ),
    ];
    // What each step types — the launch types nothing.
    let typed = [None, Some("demo<Enter>"), Some("y<Enter>")];
    let (first, second) = reply_parts(INTERACTIVE_REPLY);
    let mut events = opening(cue);
    events.extend(say(&first));
    for (index, step) in steps.iter().enumerate() {
        events.push(StreamEvent::ToolBatch(vec![step.summary()]));
        events.push(step.start());
        if let Some(input) = typed[index] {
            events.push(StreamEvent::ToolTitle(crate::llm::tools::session_title(
                DUMMY_SESSION_COMMAND,
                Some(input),
                false,
            )));
        }
        if index == steps.len() - 1 {
            // The answer starts the install: its bar redraws in place in the
            // running cell — the live rows replaced frame by frame, as a
            // session's wait streams them (docs/tools/interactive-shell.md).
            for pct in [10, 40, 70, 100] {
                events.push(StreamEvent::ToolScreen {
                    settled: String::new(),
                    live: format!("Install into ./demo? [Y/n] y\n{}", install_bar(pct)),
                });
            }
        }
        events.push(step.end());
    }
    events.extend(say(&second));
    events.push(StreamEvent::StreamDone);
    events
}

/// The **shell-commands** demo's narration (`docs/tools/tool-groups.md` *Shell
/// commands*): what the collapsed view made of the commands it ran, and
/// where each one is whole.
const SHELL_REPLY: &str = concat!(
    "I'll check where we are first, then run the setup wizard and answer its \
     questions.\n\n",
    "Done: the wizard created `./demo`. Unless **Verbose output** is on in \
     `/settings`, every command went into the one line above, headed while it \
     ran by what it was doing — and one that failed would have been counted \
     there. **ctrl+o** shows each command whole.\n\n",
    handoff!()
);

/// The directory the shell demo's `pwd` prints.
const SHELL_CWD: &str = "/home/you/demo-project";

/// The thought after the shell demo's first command — the pause in which the
/// open group's live cell is headed by that command's own description.
const SHELL_THINKING: &str = "A project with a setup wizard and nothing installed yet.\n\
     Run the wizard and answer what it asks.";

/// The thought after the wizard's first answer — the cell keeps the wizard's
/// description over what was typed into it, and the row says the session is
/// waiting for input.
const SHELL_SECOND_THINKING: &str = "It asks where to install now.\n\
     The default is the right place, so say yes.";

/// The **shell-commands** demo (`docs/tools/tool-groups.md` *Shell commands*,
/// *Session steps*): a command that is no read — `pwd && ls -la`, described
/// the way a live model describes it — then a setup wizard launched with
/// `bash`, stopping at its first question, and answered twice with
/// `bashsend`, with a thought after the first command and after the first
/// answer. Nothing is said between the calls, so unless **Verbose output** is
/// on they are one collapsed group: its live cell headed by the running
/// command's description — the wizard's kept over what is typed into it —
/// and settled as `Ran 2 shell commands, typed into 1 session`. Every session
/// step resolves with the real [`crate::pty::report::report`] and the
/// executor's own header refinement, as the interactive demo's do.
pub(in crate::stream) fn shell_turn(cue: &Cue) -> Vec<StreamEvent> {
    use crate::pty::report::{Status, View, Waiting, report};
    let lines = |text: &str| View::Lines {
        text: text.to_string(),
        omitted: 0,
        at: String::new(),
    };
    let waiting = Status::Running {
        waiting: Waiting::Input,
    };
    let send = |input: &str, status, text: &str| {
        ScriptedCall::step(
            crate::llm::tools::BASH_SEND_DISPLAY,
            serde_json::json!({ "session_id": DUMMY_SESSION_ID, "input": input }),
            report(DUMMY_SESSION_ID, status, &lines(text)),
        )
    };
    let (first, second) = reply_parts(SHELL_REPLY);
    let mut events = opening(cue);
    events.extend(say(&first));
    events.extend(round(&[ScriptedCall::described_command(
        "pwd && ls -la",
        "Showing current directory and list its contents",
        &format!("{SHELL_CWD}\n{EXPLORE_LISTING}"),
        0,
    )]));
    events.extend(thought(SHELL_THINKING));
    events.extend(session_round(
        &ScriptedCall::step(
            "Bash",
            serde_json::json!({
                "command": DUMMY_SESSION_COMMAND,
                "description": "Run the setup wizard",
            }),
            report(DUMMY_SESSION_ID, waiting, &lines("Project name:")),
        ),
        None,
    ));
    events.extend(session_round(
        &send(
            "demo<Enter>",
            waiting,
            "Project name: demo\nInstall into ./demo? [Y/n]",
        ),
        Some("demo<Enter>"),
    ));
    events.extend(thought(SHELL_SECOND_THINKING));
    events.extend(session_round(
        &send(
            "y<Enter>",
            Status::Exited(Some(0)),
            "Install into ./demo? [Y/n] y\nCreated ./demo (3 files).",
        ),
        Some("y<Enter>"),
    ));
    events.extend(say(&second));
    events.push(StreamEvent::StreamDone);
    events
}

/// One round of a single session step: announced, started, its header
/// refined to name the session's command and what `typed` into it — the
/// executor's own refinement ([`crate::llm::tools::session_title`]) — then
/// resolved.
fn session_round(step: &ScriptedCall, typed: Option<&str>) -> Vec<StreamEvent> {
    let mut events = vec![StreamEvent::ToolBatch(vec![step.summary()]), step.start()];
    if let Some(input) = typed {
        events.push(StreamEvent::ToolTitle(crate::llm::tools::session_title(
            DUMMY_SESSION_COMMAND,
            Some(input),
            false,
        )));
    }
    events.push(step.end());
    events
}

/// The **parallel-download** demo's narration (`docs/tools/tool-streaming.md` *The
/// window follows what is still moving*): what pacman's multibar does to a
/// cell whose window is the output's end, and where the finished bars went.
const DOWNLOAD_REPLY: &str = concat!(
    "Refreshing the package databases. pacman fetches them in parallel and keeps \
     one bar per file, redrawing the ones still going above the ones that have \
     finished — with **Verbose output** on in `/settings`, watch the running \
     cell stay on the bars that move.\n\n",
    "All four databases are current. The two small ones finished in the first \
     second and sat *below* the two still downloading, so a window pinned to the \
     output's end would have shown only them; the running cell follows the \
     moving bars instead and leaves the finished ones to the `+N lines` count, \
     and **ctrl+o** shows every bar in full either way.\n\n",
    handoff!()
);

/// The command the download demo runs — the one the report was filed about.
const DOWNLOAD_COMMAND: &str = "sudo pacman -Syy";

/// How many screen frames the download demo redraws: at the dummy's
/// quarter-second frame pace, five seconds — long enough for the two bars
/// that finish in the first second to fall out of the active span
/// ([`crate::app::LIVE_ACTIVE_SPAN`]) while the other two still move, which
/// is the stretch the demo exists to show.
const DOWNLOAD_FRAMES: usize = 20;

/// One of the download demo's bars at `pct` percent, at pacman's own width
/// — its columns and a forty-cell bar reach past a hundred columns, so on
/// the smoke suite's terminal each bar wraps to two rows, the shape the
/// report captured — in the `ILoveCandy` look: the eaten cells `-`, the
/// mouth `C`/`c` chomping on alternate frames, an `o` every third cell ahead
/// of it, and a finished bar all dashes (`[------] 100%`, what a real one
/// reads).
fn candy_bar(name: &str, size: &str, pct: usize, mouth: bool) -> String {
    const CELLS: usize = 40;
    let eaten = pct.min(100) * CELLS / 100;
    let bar: String = (0..CELLS)
        .map(|cell| {
            if cell < eaten {
                '-'
            } else if cell == eaten {
                if mouth { 'C' } else { 'c' }
            } else if (CELLS - cell).is_multiple_of(3) {
                'o'
            } else {
                ' '
            }
        })
        .collect();
    let left = (100 - pct.min(100)) * 3;
    format!(
        " {name:<24}{size:>12}  21.6 KiB/s {:02}:{:02} [{bar}] {pct:>3}%",
        left / 60,
        left % 60
    )
}

/// The download demo's screen at `frame` of [`DOWNLOAD_FRAMES`]: the heading
/// over four bars, the two small databases done by the second frame and the
/// two large ones reaching 100% only on the last — so from the third frame on
/// the finished bars sit below the moving ones, pacman's own shape.
fn download_screen(frame: usize) -> String {
    let mouth = frame.is_multiple_of(2);
    let core = (frame * 100 / DOWNLOAD_FRAMES).min(100);
    let extra = (frame * frame * 100 / (DOWNLOAD_FRAMES * DOWNLOAD_FRAMES)).min(100);
    let small = (frame * 50).min(100);
    [
        ":: Synchronizing package databases...".to_string(),
        candy_bar("core", "130.6 KiB", core, mouth),
        candy_bar("extra", "8.2 MiB", extra, !mouth),
        candy_bar("multilib", "82.7 KiB", small, mouth),
        candy_bar("omarchy", "49.9 KiB", small, !mouth),
    ]
    .join("\n")
}

/// The **parallel-download** demo (`docs/tools/tool-streaming.md` *The window
/// follows what is still moving*): one `bash` call refreshing pacman's
/// databases, its screen redrawn in place frame by frame as a session's wait
/// streams it (`docs/tools/interactive-shell.md`) — the two small databases finish
/// in the first second and sit *below* the two still downloading, the shape
/// that made a window pinned to the output's end show only finished bars —
/// resolving with the real report formatter's frame over the final screen,
/// as a command that exits inside its launch reports.
pub(in crate::stream) fn download_turn(cue: &Cue) -> Vec<StreamEvent> {
    use crate::pty::report::{Status, View, report};
    let step = ScriptedCall::step(
        "Bash",
        serde_json::json!({
            "command": DOWNLOAD_COMMAND,
            "description": "Refresh the package databases",
            "wait": 180,
        }),
        report(
            DUMMY_SESSION_ID,
            Status::Exited(Some(0)),
            &View::Data {
                text: format!("{}\n", download_screen(DOWNLOAD_FRAMES)),
            },
        ),
    );
    let (first, second) = reply_parts(DOWNLOAD_REPLY);
    let mut events = opening(cue);
    events.extend(say(&first));
    events.push(StreamEvent::ToolBatch(vec![step.summary()]));
    events.push(step.start());
    for frame in 1..=DOWNLOAD_FRAMES {
        events.push(StreamEvent::ToolScreen {
            settled: String::new(),
            live: download_screen(frame),
        });
    }
    events.push(step.end());
    events.extend(say(&second));
    events.push(StreamEvent::StreamDone);
    events
}

/// The **skills** demo's narration (`docs/extensions/skills.md`): what a skill is, and
/// what the one-line cell hides.
const SKILLS_REPLY: &str = concat!(
    "Skills are folders of authored markdown I can pull in on demand — a \
     `SKILL.md` per skill under a project's `.alter-zero/skills/`, \
     `.agents/skills/` or `.claude/skills/`, or the same folders in your home \
     directory. Only each one's description sits in my context until I need \
     it, so a library of them costs almost nothing. Let me load one.\n\n",
    "That's the whole visible surface: one green line. What I got back is the \
     skill's entire body — its instructions are in front of me now, so the \
     rest of this turn follows them. The transcript keeps just this line; \
     **ctrl+d** shows the loaded text itself, since that is what actually went \
     into my context. Because nothing *runs*, loading a skill never raises the \
     permission prompt — anything the skill then tells me to run still \
     does.\n\n",
    handoff!()
);

/// The **skills** demo (`docs/extensions/skills.md`): the model loading a `dataviz`
/// skill, resolving to the same one-line cell over the same rendered body the
/// live tool produces.
///
/// The two texts come from [`crate::skills`]'s own constants and
/// [`crate::skills::render_skill_body`] — the very formatter
/// `llm::skill::run_skill_tool` calls — so the offline cell and the offline
/// context entry are byte-for-byte the live ones, the rule every scripted
/// demo follows.
pub(in crate::stream) fn skills_turn(cue: &Cue) -> Vec<StreamEvent> {
    const SKILL_NAME: &str = "dataviz";
    const SKILL_DIR: &str = "~/.claude/skills/dataviz";
    const SKILL_BODY: &str = "# Data visualization\n\n\
         Read `references/palette.md` before choosing any colors.\n\n\
         ## Rules\n\n\
         - One accent hue per chart; grey for everything unemphasised.\n\
         - Label the axes in the units a reader thinks in.\n\
         - Never encode a quantity by area alone.";

    let (first, second) = reply_parts(SKILLS_REPLY);
    let mut events = opening(cue);
    events.extend(say(&first));
    events.push(StreamEvent::ToolStart {
        name: crate::skills::SKILL_TOOL_DISPLAY.to_string(),
        args: SKILL_NAME.to_string(),
        detail: None,
        arguments: Some(serde_json::json!({ "skill": SKILL_NAME }).to_string()),
    });
    // The two-text split (docs/extensions/skills.md): the cell gets one line, the model
    // gets the body. `ToolAnswered` is what the live loop sends for it, so the
    // recorded call keeps both and Ctrl+D shows what was really sent.
    events.push(StreamEvent::ToolAnswered {
        display: crate::skills::SKILL_LOADED_DISPLAY.to_string(),
        result: crate::skills::render_skill_body(std::path::Path::new(SKILL_DIR), SKILL_BODY),
        truncated: false,
        run: crate::stream::ToolRun::default(),
    });
    events.extend(say(&second));
    events.push(StreamEvent::StreamDone);
    events
}

/// The **tool search** demo's narration (`docs/tools/tool-search.md`).
const TOOL_SEARCH_REPLY: &str = concat!(
    "When your MCP servers' tool schemas outgrow 10,000 tokens, or 5% of my \
     context window if that is less, they stay out of my requests: I see \
     each tool's name, grouped by server, and load the few a task needs. Let \
     me load GitHub's issue tools.\n\n",
    "Two tools loaded, out of six. Their full schemas came back in the \
     search's result, and **ctrl+d** shows them, so I could call \
     `create_issue` next through `toolcall`; its cell would read like any \
     MCP call. The other four stay names in my reminder until a turn needs \
     them. This demo has no server to call, so I'll stop here.\n\n",
    handoff!()
);

/// The deferred tools the **tool search** demo searches: a GitHub server
/// and a Linear one, as `mcp__server__tool` specs.
const TOOL_SEARCH_CATALOG: [(&str, &str); 6] = [
    (
        "mcp__github__create_issue",
        "Open a new issue in a GitHub repository.",
    ),
    (
        "mcp__github__get_issue",
        "Get one issue of a GitHub repository, with its comments.",
    ),
    (
        "mcp__github__create_pull_request",
        "Open a pull request from one branch into another.",
    ),
    ("mcp__github__list_commits", "List the commits of a branch."),
    (
        "mcp__linear__create_issue",
        "Create an issue in a Linear team.",
    ),
    (
        "mcp__linear__list_projects",
        "List the projects of a Linear workspace.",
    ),
];

/// The narration of a `/goal` continuation turn (`docs/slash-commands/goal.md`):
/// what a real model would do with the turn, then what the demo did instead.
const GOAL_REPLY: &str = concat!(
    "Continuing toward the goal. A real model would work on the objective \
     here, then audit every requirement against the current state before \
     calling it done.\n\n",
    "The demo has nothing to build, so I've marked the goal complete, which \
     ends the continuation turns. With a real model they keep coming until \
     the goal is achieved, or until `/goal pause` or `/goal clear` stops \
     them.\n\n",
    handoff!()
);

/// The goal a continuation prompt is about, read back out of it: the
/// objective between its tags (`goal::continuation_objective`), the tokens
/// used and the budget. A prompt with no objective — the suite's bare first
/// line — stands for a goal called `the goal`.
fn continued_goal(prompt: &str) -> crate::goal::Goal {
    let objective =
        crate::goal::continuation_objective(prompt).unwrap_or_else(|| "the goal".to_string());
    let number = |label: &str| {
        prompt
            .lines()
            .find_map(|line| line.strip_prefix(label))
            .and_then(|value| value.trim().parse::<u64>().ok())
    };
    let mut goal = crate::goal::Goal::new(&objective)
        .or_else(|_| crate::goal::Goal::new("the goal"))
        .expect("a plain objective is valid");
    goal.tokens_used = number("- Tokens used: ").unwrap_or(0);
    goal.token_budget = number("- Token budget: ");
    goal
}

/// The **goal** demo (`docs/slash-commands/goal.md`): a continuation turn
/// that marks the goal complete. The call runs through the real executor
/// (`llm::goal::run_goal_tool`) over the goal the prompt names, so the
/// cell's header and line, the JSON the model reads and the change the app
/// applies are what the live loop produces — the change ahead of the
/// call's resolution, as `run_agent` sends it.
pub(in crate::stream) fn goal_turn(cue: &Cue) -> Vec<StreamEvent> {
    use crate::goal::{GoalRegistry, UPDATE_GOAL_TOOL};
    let registry = GoalRegistry::new();
    registry.replace(Some(continued_goal(cue.text())));
    let call = crate::llm::tools::ToolCallRequest {
        id: "demo-goal".to_string(),
        name: UPDATE_GOAL_TOOL.to_string(),
        arguments: serde_json::json!({"status": "complete"}).to_string(),
    };
    let mut outcome = crate::llm::goal::run_goal_tool(&registry, &call);
    let (first, second) = reply_parts(GOAL_REPLY);
    let mut events = opening(cue);
    events.extend(say(&first));
    events.push(generating(0, UPDATE_GOAL_TOOL, "(…)"));
    events.push(StreamEvent::ToolStart {
        name: crate::llm::tools::display_name(UPDATE_GOAL_TOOL),
        args: crate::llm::tools::summarize_call(UPDATE_GOAL_TOOL, &call.arguments),
        detail: None,
        arguments: Some(call.arguments.clone()),
    });
    if let Some(change) = outcome.goal.take() {
        events.push(StreamEvent::GoalUpdated(change));
    }
    events.push(StreamEvent::ToolAnswered {
        display: outcome.output,
        result: outcome.context.unwrap_or_default(),
        truncated: false,
        run: crate::stream::ToolRun::default(),
    });
    events.extend(say(&second));
    events.push(StreamEvent::StreamDone);
    events
}

/// The **tool search** demo (`docs/tools/tool-search.md`): the model loading
/// two deferred MCP tools by keyword. The cell's line and the schemas the
/// model reads are what `run_tool_search` writes over the demo's catalog,
/// and the header is the live loop's summary of the call.
pub(in crate::stream) fn tool_search_turn(cue: &Cue) -> Vec<StreamEvent> {
    use crate::llm::tool_search::{
        Catalog, TOOL_SEARCH_TOOL_DISPLAY, TOOL_SEARCH_TOOL_NAME, run_tool_search,
    };
    let catalog = Catalog::new(TOOL_SEARCH_CATALOG.iter().map(|(name, description)| {
        crate::llm::tools::function_spec(
            name,
            description,
            serde_json::json!({"type": "object", "properties": {
                "owner": {"type": "string"}, "repo": {"type": "string"}
            }}),
        )
    }));
    let call = crate::llm::tools::ToolCallRequest {
        id: "demo-search".to_string(),
        name: TOOL_SEARCH_TOOL_NAME.to_string(),
        arguments: serde_json::json!({"query": "github issue", "max_results": 2}).to_string(),
    };
    let outcome = run_tool_search(&catalog, &call);
    let (first, second) = reply_parts(TOOL_SEARCH_REPLY);
    let mut events = opening(cue);
    events.extend(say(&first));
    events.push(StreamEvent::ToolStart {
        name: TOOL_SEARCH_TOOL_DISPLAY.to_string(),
        args: crate::llm::tools::summarize_call(TOOL_SEARCH_TOOL_NAME, &call.arguments),
        detail: None,
        arguments: Some(call.arguments.clone()),
    });
    events.push(StreamEvent::ToolAnswered {
        display: outcome.output,
        result: outcome.context.unwrap_or_default(),
        truncated: false,
        run: crate::stream::ToolRun::default(),
    });
    events.extend(say(&second));
    events.push(StreamEvent::StreamDone);
    events
}

/// The file the **scratchpad** demo drafts (`docs/tools/tool-groups.md`
/// *Scratchpad edits*).
const DUMMY_GUESS_NAME: &str = "guess_the_number.py";

/// Where the scratchpad demo writes when the session has no scratchpad — a
/// path in a session's scratchpad by the layout, so the group still takes it.
const DUMMY_SCRATCHPAD_FALLBACK: &str = if cfg!(windows) {
    r"C:\tmp\alter-zero-0\demo\scratchpad"
} else {
    "/tmp/alter-zero-0/demo/scratchpad"
};

/// The game the scratchpad demo writes, twenty-five lines.
const DUMMY_GUESS_V1: &str = "#!/usr/bin/env python3\n\
    \"\"\"Guess the number — a scratch draft.\"\"\"\n\n\
    import random\n\n\
    LOW, HIGH = 1, 100\n\n\n\
    def play() -> None:\n    \
    secret = random.randint(LOW, HIGH)\n    \
    tries = 0\n    \
    while True:\n        \
    guess = int(input(f\"Guess a number between {LOW} and {HIGH}: \"))\n        \
    tries += 1\n        \
    if guess < secret:\n            \
    print(\"Higher.\")\n        \
    elif guess > secret:\n            \
    print(\"Lower.\")\n        \
    else:\n            \
    print(f\"Got it in {tries} tries.\")\n            \
    return\n\n\n\
    if __name__ == \"__main__\":\n    \
    play()\n";

/// The **scratchpad** demo's narration (`docs/tools/tool-groups.md` *Scratchpad
/// edits*).
const SCRATCHPAD_REPLY: &str = concat!(
    "I'll draft the game in my scratchpad first, so nothing lands in your \
     project until it plays right.\n\n",
    "Drafted and tuned: a smaller range makes a quicker game. Unless **Verbose \
     output** is on in `/settings`, the write and the edit went into the one \
     line above — a scratchpad file is scratch work, not your project's — \
     and **ctrl+o** shows both whole.\n\n",
    handoff!()
);

/// One scripted round of a single call whose arguments stream in token-sized
/// pieces, the way a live model generates a `write` — so it streams into its
/// cell, or into the collapsed group's line (`docs/tools/write-streaming.md`).
fn streamed_round(call: &ScriptedCall) -> Vec<StreamEvent> {
    let mut events = vec![generating(0, &call.name.to_ascii_lowercase(), "")];
    events.extend(
        tokens(&call.arguments)
            .iter()
            .map(|piece| generating(0, "", piece)),
    );
    events.push(StreamEvent::ToolBatch(vec![call.summary()]));
    events.push(call.start());
    events.push(call.end());
    events
}

/// The **scratchpad** demo (`docs/tools/tool-groups.md` *Scratchpad edits*): the
/// model drafts a game in its session scratchpad — a `write` generated the
/// way a live model generates one, so the collapsed group's `Making 1
/// scratchpad edit +N…` line counts the lines as they arrive, then a one-line
/// `edit` — and the reply closes the group as `Made 2 scratchpad edits +26
/// -1`. Both calls resolve with the real executor's reports.
pub(in crate::stream) fn scratchpad_turn(cue: &Cue) -> Vec<StreamEvent> {
    let dir = cue.scratchpad().map_or_else(
        || std::path::PathBuf::from(DUMMY_SCRATCHPAD_FALLBACK),
        std::path::Path::to_path_buf,
    );
    let path = dir.join(DUMMY_GUESS_NAME).display().to_string();
    let (first, second) = reply_parts(SCRATCHPAD_REPLY);
    let mut events = opening(cue);
    events.extend(say(&first));
    events.extend(streamed_round(&ScriptedCall::write(&path, DUMMY_GUESS_V1)));
    // One line changed: a smaller range for a quicker game.
    let tuned = DUMMY_GUESS_V1.replacen("LOW, HIGH = 1, 100", "LOW, HIGH = 1, 50", 1);
    events.extend(round(&[ScriptedCall::edit(&path, DUMMY_GUESS_V1, &tuned)]));
    events.extend(say(&second));
    events.push(StreamEvent::StreamDone);
    events
}

/// The **explore** demo's narration (`docs/tools/tool-groups.md`): what the reads
/// and the script's run folded into.
const EXPLORE_REPLY: &str = concat!(
    "I'll get my bearings before touching anything: list the folder, search \
     for where the card is built, and read the files that matter.\n\n",
    "Found it: `card()` in `about.py` builds the one line the script prints. \
     Unless **Verbose output** is on in `/settings`, the listing, the search, \
     the reads and the script's run all went into the one line above — \
     **ctrl+o** shows every call whole.\n\n",
    handoff!()
);

/// The thought the explore demo has between its first two rounds — the strip
/// keeps showing the open group's cell while it streams, its bullet blinking
/// through it, and only the status line says the model is thinking
/// (`docs/tools/tool-groups.md` *Thoughts*).
const EXPLORE_THINKING: &str =
    "One script and a README. Find where the card is built,\nthen read both.";

/// The thought after the explore demo's parallel round — a live model's pause
/// before its next call, in which the group's `⎿` row steps through each of
/// the round's values in turn (`docs/tools/tool-groups.md` *The hint row*). Like
/// the first thought, it shows only in Ctrl+O: the group held both, and its
/// line is all the conversation shows of them.
const EXPLORE_SECOND_THINKING: &str =
    "card() builds the line, and the README says to run it.\nRun it and see.";

/// What the explore demo's `ls -la` lists.
const EXPLORE_LISTING: &str = "total 24\n\
    drwxr-xr-x  4 you you 4096 Oct 28 09:12 .\n\
    drwxr-xr-x 18 you you 4096 Oct 28 09:10 ..\n\
    drwxr-xr-x  8 you you 4096 Oct 28 09:12 .git\n\
    -rw-r--r--  1 you you  118 Oct 28 09:12 README.md\n\
    -rwxr-xr-x  1 you you  365 Oct 28 09:12 about.py\n\
    drwxr-xr-x  2 you you 4096 Oct 28 09:12 tests";

/// The explore demo's search — `grep -rn 'card()' .` over [`DUMMY_ABOUT_V1`].
const EXPLORE_GREP: &str = "./about.py:10:def card() -> str:\n./about.py:16:    print(card())";

/// The README the explore demo reads the head of.
const EXPLORE_README: &str = "# about\n\n\
    A one-file calling card for alter-zero.\n\n\
    Run it with `python3 about.py`.";

/// What the explore demo's script prints — the card before the default
/// turn's edit wires the credit in.
const EXPLORE_RUN: &str = "alter-zero — an autonomous AI agent that lives in your terminal";

/// One scripted thinking phase streaming `text`.
fn thought(text: &str) -> Vec<StreamEvent> {
    let mut events = vec![StreamEvent::ThinkingStart];
    events.extend(chunks(text).into_iter().map(StreamEvent::ThinkingChunk));
    events.push(StreamEvent::ThinkingEnd);
    events
}

/// One scripted round: each call generated — its wire name, then its
/// verbatim arguments — the batch announced, then every call run in order.
fn round(calls: &[ScriptedCall]) -> Vec<StreamEvent> {
    let mut events = Vec::new();
    for (slot, call) in calls.iter().enumerate() {
        events.push(generating(slot, &call.name.to_ascii_lowercase(), ""));
        events.push(generating(slot, "", &call.arguments));
    }
    events.push(StreamEvent::ToolBatch(
        calls.iter().map(ScriptedCall::summary).collect(),
    ));
    for call in calls {
        events.push(call.start());
        if call.streams {
            events.extend(tool_output_events(&call.output));
        }
        events.push(call.end());
    }
    events
}

/// The **explore** demo (`docs/tools/tool-groups.md`): the model finding its way
/// around before it changes anything — a listing; a thought; a parallel
/// round of a search and two reads, whose values the group's `⎿` row shows
/// one after another; another thought; then a command that runs something.
/// Nothing is said between the calls, so they are one collapsed group from
/// the first call to the script's run, its bullet blinking between the
/// rounds too; the reply after the run closes it. Every call resolves with
/// the real executor's output, so Ctrl+O expands them as the live ones.
pub(in crate::stream) fn explore_turn(cue: &Cue) -> Vec<StreamEvent> {
    let (first, second) = reply_parts(EXPLORE_REPLY);
    let mut events = opening(cue);
    events.extend(say(&first));
    events.extend(round(&[ScriptedCall::command(
        "ls -la",
        EXPLORE_LISTING,
        0,
    )]));
    events.extend(thought(EXPLORE_THINKING));
    events.extend(round(&[
        ScriptedCall::command("grep -rn 'card()' .", EXPLORE_GREP, 0),
        ScriptedCall::read(DUMMY_ABOUT_PATH, DUMMY_ABOUT_V1),
        ScriptedCall::command("head -n 20 README.md", EXPLORE_README, 0),
    ]));
    events.extend(thought(EXPLORE_SECOND_THINKING));
    events.extend(round(&[ScriptedCall::command(
        &format!("python3 {DUMMY_ABOUT_PATH}"),
        EXPLORE_RUN,
        0,
    )]));
    events.extend(say(&second));
    events.push(StreamEvent::StreamDone);
    events
}
