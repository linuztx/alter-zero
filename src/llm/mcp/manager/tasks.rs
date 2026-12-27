//! The calls a server keeps as tasks (`docs/extensions/mcp-tasks.md`): each
//! is followed on a thread of its own until the server says it is over, what
//! it asks put to the user on the way. The call that began it waits a while
//! for the end; one that takes longer goes on in the background, and its end
//! is told when it comes: to the conversation it was begun in, which keeps a
//! ticket for it and follows it again when it is taken up later.

use std::cell::Cell;
use std::collections::HashSet;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::background::BackgroundRegistry;
use crate::llm::secret_exec::redact_outcome;
use crate::llm::tools::ToolOutcome;
use crate::mcp::{InputRequest, McpTask, McpTaskState, parse_task, task_answers, task_params};
use crate::stream::CancelToken;
use crate::wake::{Bell, Wakes};

use super::super::transport::TransportError;
use super::super::waiting::{Budget, Clock};
use super::requests::{Said, questions_in};
use super::task_tools::{TASK_KILL_TOOL, TASK_OUTPUT_TOOL};
use super::{Asker, McpCaller, McpEvent, McpManager, Unanswered, call_result};

/// The most questions one task may put to the user.
const MAX_QUESTIONS: usize = 16;

/// How often a server may refuse the user's answers before its task is given
/// up: without them it would wait for good.
const MAX_REFUSALS: u32 = 3;

/// How long a server gets to take the word that a task is not wanted, and to
/// be reached with it.
const GOODBYE_TIMEOUT: Duration = Duration::from_secs(5);

/// How long until one that can't be reached now is tried again.
const GOODBYE_RETRY: Duration = Duration::from_millis(250);

/// How long a quit waits for that word to go out.
const GOODBYE_GRACE: Duration = Duration::from_secs(1);

/// How many tasks that are over in the background are kept, the newest: each
/// holds what it returned for [`TASK_OUTPUT_TOOL`] to show.
const KEPT: usize = 16;

/// How long is waited, and for what.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Patience {
    /// By the call that began a task, for its end, before the task goes on
    /// in the background.
    pub hand_over: Duration,
    /// For a word on a task from its server before its outcome is given up
    /// on. A server may be gone that long and have it still.
    pub silence: Duration,
    /// The same with a server that answers, and says it has no such task.
    pub unknown: Duration,
}

impl Default for Patience {
    fn default() -> Self {
        Self {
            hand_over: Duration::from_secs(10),
            silence: Duration::from_secs(300),
            unknown: Duration::from_secs(30),
        }
    }
}

/// What it takes to ask after a task again: kept with the conversation it
/// was begun in (`docs/sessions/rollout-records.md`), which outlives the app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpTaskTicket {
    /// What this app calls the task, and has told the model.
    pub id: String,
    pub server: String,
    pub tool: String,
    /// What its server calls it.
    pub task: String,
    /// How its server was reached, by which it is told from another that has
    /// its name since: a fingerprint, for an address may hold a key.
    pub connection: String,
    /// When the call was made, in seconds since the epoch.
    pub started_at: u64,
}

impl McpTaskTicket {
    /// The call, as the user knows it: `docs - render`.
    fn call(&self) -> String {
        crate::mcp::tool_label(&self.server, &self.tool)
    }

    /// When the call was made, for a clock to run from.
    fn started(&self) -> Instant {
        let now = Instant::now();
        let ago = Duration::from_secs(unix_now().saturating_sub(self.started_at));
        now.checked_sub(ago).unwrap_or(now)
    }
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// A call that goes on in the background.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpTaskStart {
    pub ticket: McpTaskTicket,
    /// The call, as the user knows it: `docs - render`.
    pub call: String,
    /// When the call was made.
    pub started: Instant,
    /// What the server last said it is doing.
    pub message: Option<String>,
}

/// How a task in the background ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpTaskEnd {
    pub how: McpTaskOutcome,
    /// What the call returned, or why it didn't.
    pub text: String,
    /// It returned a picture too, which text can't carry.
    pub image: bool,
}

/// One word for how a task ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpTaskOutcome {
    Done,
    Failed,
    /// By the user, the model, or on the server's own side.
    Stopped,
    /// Nobody can say: its server is gone, or has forgotten it.
    Unknown,
}

/// One call a server keeps as a task.
pub(super) struct Job {
    pub ticket: McpTaskTicket,
    pub call: String,
    started: Instant,
    pub message: Option<String>,
    /// What the call that began it waits by. It stands still while the user
    /// is asked something.
    clock: Clock,
    /// Has the turn that began it gone on without it?
    background: bool,
    /// Tripped once nobody asks after it any more.
    stop: CancelToken,
    pub end: Option<End>,
    /// Does the model know how it ended?
    pub told: bool,
}

/// How a [`Job`] ended.
pub(super) struct End {
    pub how: McpTaskOutcome,
    /// How long after its start.
    after: Duration,
    /// What the call that began it comes to.
    pub outcome: ToolOutcome,
}

impl Job {
    /// A task that runs, its call made at `started`, and what its follower
    /// needs to know of it.
    fn new(ticket: McpTaskTicket, started: Instant, agent: Option<&str>) -> (Self, Followed) {
        let (stop, clock) = (CancelToken::new(), Clock::default());
        let followed = Followed {
            ticket: ticket.clone(),
            agent: agent.map(str::to_string),
            stop: stop.clone(),
            clock: clock.clone(),
        };
        let job = Self {
            call: ticket.call(),
            ticket,
            started,
            message: None,
            clock,
            background: false,
            stop,
            end: None,
            told: false,
        };
        (job, followed)
    }

    /// The word that it goes on in the background.
    fn start(&self) -> McpEvent {
        McpEvent::TaskStarted(McpTaskStart {
            ticket: self.ticket.clone(),
            call: self.call.clone(),
            started: self.started,
            message: self.message.clone(),
        })
    }

    /// How long it has run, or ran.
    pub fn runtime(&self) -> Duration {
        match &self.end {
            Some(end) => end.after,
            None => self.started.elapsed(),
        }
    }

    /// Does it wait for the user to answer?
    pub fn is_asking(&self) -> bool {
        self.clock.is_held()
    }

    fn over(&mut self, how: McpTaskOutcome, outcome: ToolOutcome) {
        self.end = Some(End {
            how,
            after: self.started.elapsed(),
            outcome,
        });
        self.stop.cancel();
    }
}

/// Every task followed now, and the newest of those that are over.
#[derive(Clone, Default)]
pub(super) struct Tasks {
    jobs: Arc<Mutex<Jobs>>,
    /// Rung as one ends, or says something new.
    changed: Wakes,
    /// How many goodbyes are on their way.
    goodbyes: Arc<(Mutex<usize>, Condvar)>,
}

#[derive(Default)]
struct Jobs {
    list: Vec<Job>,
    /// How many there have been.
    made: u64,
    patience: Patience,
}

impl Jobs {
    fn find(&mut self, id: &str) -> Option<&mut Job> {
        self.list.iter_mut().find(|job| job.ticket.id == id)
    }

    /// Let go of the oldest that are over, past the [`KEPT`] newest.
    fn trim(&mut self) {
        let over = self.list.iter().filter(|job| job.end.is_some()).count();
        let mut excess = over.saturating_sub(KEPT);
        self.list.retain(|job| {
            let goes = excess > 0 && job.end.is_some();
            excess -= usize::from(goes);
            !goes
        });
    }
}

/// How a wait for a task's end went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Waited {
    /// It is over.
    Over,
    /// It isn't, and the time is up.
    Running,
    /// It isn't, and the user wants the turn to go on.
    Released,
    /// The turn is.
    Cancelled,
}

impl Tasks {
    fn lock(&self) -> MutexGuard<'_, Jobs> {
        self.jobs.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Look at the task this app calls `id`.
    pub fn look<T>(&self, id: &str, look: impl FnOnce(&mut Job) -> T) -> Option<T> {
        self.lock().find(id).map(look)
    }

    /// Look at every task in the background, oldest first.
    pub fn look_at_all<T>(&self, look: impl FnMut(&Job) -> T) -> Vec<T> {
        let jobs = self.lock();
        jobs.list
            .iter()
            .filter(|job| job.background)
            .map(look)
            .collect()
    }

    /// Wait for a task to be over: for as long as `budget` lasts, as the
    /// caller's turn goes on, and as the user wants it to wait (`keys` has
    /// their Ctrl+B). What it says it is doing goes to the caller meanwhile.
    pub fn wait(
        &self,
        id: &str,
        budget: Option<&Budget<'_>>,
        caller: &McpCaller<'_>,
        keys: Option<&BackgroundRegistry>,
    ) -> Waited {
        let bell = Bell::new();
        let waker = bell.waker();
        let _changed = self.changed.arm(&waker);
        let _clock = budget.map(|budget| budget.on_clock(&waker));
        let _cancelled = caller.cancel.wake_on_cancel(&waker);
        let _key = keys.map(|keys| keys.on_background_request(&waker));
        let mut shown = None;
        loop {
            let Some(message) = self.running(id) else {
                return Waited::Over;
            };
            if let Some(message) = message.filter(|message| shown.as_ref() != Some(message)) {
                if let Some(progress) = caller.progress {
                    progress(&message);
                }
                shown = Some(message);
            }
            if caller.cancel.is_cancelled() {
                return Waited::Cancelled;
            }
            if keys.is_some_and(BackgroundRegistry::take_background_request) {
                return Waited::Released;
            }
            if budget.is_some_and(|budget| budget.left().is_zero()) {
                return Waited::Running;
            }
            bell.wait(budget.and_then(Budget::runs_out_in));
        }
    }

    /// What a task that runs says it is doing, `None` for one that doesn't
    /// run.
    fn running(&self, id: &str) -> Option<Option<String>> {
        self.look(id, |job| job.end.is_none().then(|| job.message.clone()))
            .flatten()
    }

    /// Stop asking after any of them. The servers are told nothing: the
    /// tasks are theirs, and go on.
    pub fn let_go(&self) {
        for job in &self.lock().list {
            job.stop.cancel();
        }
    }

    /// Give the goodbyes on their way a moment to go out.
    pub fn say_goodbyes(&self) {
        let (count, gone) = &*self.goodbyes;
        let count = count.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = gone.wait_timeout_while(count, GOODBYE_GRACE, |count| *count > 0);
    }

    fn begin_goodbye(&self) {
        *self
            .goodbyes
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner) += 1;
    }

    fn end_goodbye(&self) {
        *self
            .goodbyes
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner) -= 1;
        self.goodbyes.1.notify_all();
    }
}

/// What a follower needs to know of its task.
struct Followed {
    ticket: McpTaskTicket,
    /// The subagent it runs for, by its type.
    agent: Option<String>,
    stop: CancelToken,
    /// Held while the user is asked something ([`Job::clock`]).
    clock: Clock,
}

impl McpManager {
    /// See a call through that `server` keeps as a task: what it comes to,
    /// if that is known soon enough or has to be waited for, or the word
    /// that it goes on without this turn.
    pub(super) fn keep(
        &self,
        server: &str,
        tool: &str,
        task: McpTask,
        caller: &McpCaller<'_>,
    ) -> ToolOutcome {
        let (id, clock) = self.take_on(server, tool, task, caller.agent);
        // A subagent has no later turn to hear of it in, and a run with
        // nobody there ends with its answer.
        let leaves = caller.background.is_some() && caller.agent.is_none() && self.lock().attended;
        let patience = if caller.left_one.is_some_and(Cell::get) {
            Duration::ZERO
        } else {
            self.tasks.lock().patience.hand_over
        };
        let budget = leaves.then(|| Budget::new(patience, &clock, caller.cancel));
        match self.tasks.wait(&id, budget.as_ref(), caller, None) {
            Waited::Cancelled => {
                self.drop_task(&id);
                ToolOutcome::error(Unanswered::Cancelled.for_model(server, ""))
            }
            Waited::Running => {
                if let Some(left_one) = caller.left_one {
                    left_one.set(true);
                }
                self.settle_call(&id)
            }
            Waited::Over | Waited::Released => self.settle_call(&id),
        }
    }

    /// Start following a task: what this app calls it, and the clock its
    /// call waits by.
    fn take_on(
        &self,
        server: &str,
        tool: &str,
        task: McpTask,
        agent: Option<&str>,
    ) -> (String, Clock) {
        let connection = self.connection(server).unwrap_or_default();
        let (id, followed) = {
            let mut jobs = self.tasks.lock();
            let id = loop {
                jobs.made += 1;
                let id = crate::background::fresh_id('m', jobs.made);
                if jobs.find(&id).is_none() {
                    break id;
                }
            };
            let ticket = McpTaskTicket {
                id: id.clone(),
                server: server.to_string(),
                tool: tool.to_string(),
                task: task.id,
                connection,
                started_at: unix_now(),
            };
            let (mut job, followed) = Job::new(ticket, Instant::now(), agent);
            job.message = self.without_secrets(task.message);
            jobs.list.push(job);
            (id, followed)
        };
        let clock = followed.clock.clone();
        self.have_followed(followed);
        (id, clock)
    }

    fn have_followed(&self, followed: Followed) {
        let manager = self.clone();
        std::thread::spawn(move || manager.follow(&followed));
    }

    /// Another conversation is on screen: follow its tasks, as their
    /// `tickets` have them. Those of the one before go on with nobody asking
    /// after them, until that one is back.
    pub fn follow_tasks(&self, tickets: Vec<McpTaskTicket>) {
        let left = std::mem::take(&mut self.tasks.lock().list);
        for job in &left {
            job.stop.cancel();
        }
        self.tasks.changed.ring();
        for ticket in tickets {
            let started = ticket.started();
            let (mut job, followed) = Job::new(ticket, started, None);
            job.background = true;
            let start = job.start();
            self.tasks.lock().list.push(job);
            self.notify(start);
            self.have_followed(followed);
        }
    }

    /// A server told from any other that goes by its name: how it is
    /// reached, as a [`McpTaskTicket`] keeps it. `None` when there is none
    /// by that name.
    fn connection(&self, server: &str) -> Option<String> {
        let inner = self.lock();
        let state = inner
            .servers
            .iter()
            .find(|state| state.entry.name == server)?;
        let target = state.entry.config.target();
        Some(crate::trust::fingerprint(target.as_bytes()))
    }

    /// Does the server's name lead to another one than has the task, which
    /// is told nothing of it?
    fn has_moved(&self, ticket: &McpTaskTicket) -> bool {
        self.connection(&ticket.server)
            .is_some_and(|connection| connection != ticket.connection)
    }

    /// The call that began task `id` waits no longer: its result, or the
    /// word that the task goes on in the background.
    fn settle_call(&self, id: &str) -> ToolOutcome {
        let mut jobs = self.tasks.lock();
        let Some(at) = jobs.list.iter().position(|job| job.ticket.id == id) else {
            return ToolOutcome::error("the task is gone");
        };
        if jobs.list[at].end.is_some() {
            let end = jobs.list.remove(at).end;
            return end.map_or_else(|| ToolOutcome::error("the task is gone"), |end| end.outcome);
        }
        let job = &mut jobs.list[at];
        job.background = true;
        self.notify(job.start());
        ToolOutcome::backgrounded(id, handed_over(job))
    }

    /// The turn that waited for task `id` was stopped, and the task with it.
    fn drop_task(&self, id: &str) {
        let dropped = {
            let mut jobs = self.tasks.lock();
            let at = jobs.list.iter().position(|job| job.ticket.id == id);
            at.map(|at| jobs.list.remove(at))
        };
        if let Some(job) = dropped {
            job.stop.cancel();
            if job.end.is_none() {
                self.say_goodbye(&job.ticket);
            }
        }
    }

    /// Stop task `id`, and tell its server. Whether it was running.
    pub fn stop_task(&self, id: &str) -> bool {
        self.end_task(id, "It was stopped by the user.", false)
    }

    /// Stop task `id` for `why`, `told` when the one who stops it is the
    /// model.
    pub(super) fn end_task(&self, id: &str, why: &str, told: bool) -> bool {
        let stopped = {
            let mut jobs = self.tasks.lock();
            let Some(job) = jobs.find(id).filter(|job| job.end.is_none()) else {
                return false;
            };
            job.told = told;
            job.over(McpTaskOutcome::Stopped, ToolOutcome::error(why));
            self.tell_end(job);
            let stopped = job.ticket.clone();
            jobs.trim();
            stopped
        };
        self.tasks.changed.ring();
        self.say_goodbye(&stopped);
        true
    }

    /// Stop every task and forget them all: the conversation they were for
    /// is gone, and nobody is told of them any more.
    pub fn stop_all_tasks(&self) {
        let forgotten = std::mem::take(&mut self.tasks.lock().list);
        for job in &forgotten {
            job.stop.cancel();
            if job.end.is_none() {
                self.say_goodbye(&job.ticket);
            }
        }
        self.tasks.changed.ring();
    }

    /// Post the note that task `id` is over, by `post`, unless the model
    /// knows already. Under the lock a report of it is made under, so that
    /// the model hears it once.
    pub fn post_task_notice(&self, id: &str, post: impl FnOnce() -> Option<u64>) -> Option<u64> {
        let mut jobs = self.tasks.lock();
        if jobs.find(id).is_some_and(|job| job.told) {
            return None;
        }
        post()
    }

    /// The call that began the task this app calls `id`, as the user knows
    /// it.
    #[must_use]
    pub fn task_call(&self, id: &str) -> Option<String> {
        self.tasks.look(id, |job| job.call.clone())
    }

    /// Say that a task in the background ended.
    fn tell_end(&self, job: &Job) {
        if let Some(end) = job.end.as_ref().filter(|_| job.background) {
            self.notify(McpEvent::TaskEnded {
                id: job.ticket.id.clone(),
                end: McpTaskEnd {
                    how: end.how,
                    text: end.outcome.context_text().to_string(),
                    image: end.outcome.image.is_some(),
                },
            });
        }
    }

    /// Tell a task's server that nobody wants it any more, once it can be
    /// reached. Whether it stops is the server's to say, and nobody waits to
    /// hear.
    fn say_goodbye(&self, ticket: &McpTaskTicket) {
        let (manager, ticket) = (self.clone(), ticket.clone());
        self.tasks.begin_goodbye();
        std::thread::spawn(move || {
            let cancel = CancelToken::new();
            let params = task_params(&ticket.task);
            let until = Instant::now() + GOODBYE_TIMEOUT;
            while !manager.has_moved(&ticket) {
                if let Ok(route) = manager.route(&ticket.server) {
                    let _ = manager.send(&route, &cancel, &mut |transport| {
                        transport.request("tasks/cancel", params.clone(), GOODBYE_TIMEOUT, &cancel)
                    });
                    break;
                }
                if Instant::now() >= until {
                    break;
                }
                std::thread::sleep(GOODBYE_RETRY);
            }
            manager.tasks.end_goodbye();
        });
    }

    /// Ask after a task until it is over, nobody wants it, or nobody can say
    /// anything of it.
    fn follow(&self, followed: &Followed) {
        let bell = Bell::new();
        let _stopped = followed.stop.wake_on_cancel(&bell.waker());
        let mut questions = Questions::new(self, followed, bell.clone());
        let mut heard = Instant::now();
        let mut poll = crate::mcp::TASK_POLL;
        while !followed.stop.is_cancelled() {
            let end = match questions
                .hand_back()
                .and_then(|()| self.ask_after(followed))
            {
                Ok(task) => {
                    heard = Instant::now();
                    poll = task.poll;
                    self.heard_of(followed, task, &mut questions)
                }
                Err(Lost::Refused(why)) => Some(self.give_up(followed, &why)),
                Err(Lost::Moved) => {
                    let server = &followed.ticket.server;
                    let what = format!("the {server} MCP server is another one by now");
                    Some(unknown(&what))
                }
                Err(Lost::Unanswered(unanswered)) => {
                    self.lost(followed, &unanswered, heard.elapsed())
                }
            };
            // Left meanwhile, it may have another follower by now.
            if let Some((how, outcome)) = end.filter(|_| !followed.stop.is_cancelled()) {
                let outcome = questions.said().told(outcome);
                return self.finish(&followed.ticket.id, how, outcome);
            }
            bell.wait(Some(poll));
        }
    }

    /// One question about a task.
    fn ask_after(&self, followed: &Followed) -> Result<McpTask, Lost> {
        let wanted = &followed.ticket.task;
        let answer = self.once(followed, "tasks/get", &task_params(wanted))?;
        let task = parse_task(&answer).and_then(|task| {
            if task.id == *wanted {
                Ok(task)
            } else {
                Err("the server answered about another task".to_string())
            }
        });
        task.map_err(|why| Lost::Unanswered(Unanswered::Failed(TransportError::Failed(why))))
    }

    /// One request about a task, over the connection as it is now.
    fn once(&self, followed: &Followed, method: &str, params: &Value) -> Result<Value, Lost> {
        if self.has_moved(&followed.ticket) {
            return Err(Lost::Moved);
        }
        let route = self.route(&followed.ticket.server)?;
        let answer = self.send(&route, &followed.stop, &mut |transport| {
            transport.request(method, params.clone(), route.timeout, &followed.stop)
        })?;
        Ok(answer)
    }

    /// What a server says of a task, with the user's secrets named in it: the
    /// call that began the task may have handed over their values.
    fn without_secrets(&self, said: Option<String>) -> Option<String> {
        said.map(|said| self.secrets.redact(&said))
    }

    /// Take in what the server says of a task: how it ended, if it did.
    fn heard_of(
        &self,
        followed: &Followed,
        task: McpTask,
        questions: &mut Questions<'_>,
    ) -> Option<(McpTaskOutcome, ToolOutcome)> {
        let wanted = match task.state {
            McpTaskState::Working => Vec::new(),
            McpTaskState::InputRequired(requests) => requests,
            McpTaskState::Completed(outcome) => {
                let how = if outcome.ok {
                    McpTaskOutcome::Done
                } else {
                    McpTaskOutcome::Failed
                };
                return Some((how, call_result(outcome)));
            }
            McpTaskState::Failed(why) => {
                return Some((McpTaskOutcome::Failed, ToolOutcome::error(why)));
            }
            McpTaskState::Cancelled(why) => {
                let server = &followed.ticket.server;
                let why = format!("the {server} MCP server stopped the task: {why}");
                return Some((McpTaskOutcome::Stopped, ToolOutcome::error(why)));
            }
        };
        if let Err(why) = questions.put(wanted) {
            let why = Unanswered::Unaskable(why).for_model(&followed.ticket.server, "");
            return Some(self.give_up(followed, &why));
        }
        let message = self.without_secrets(task.message);
        let news = self.tasks.look(&followed.ticket.id, |job| {
            let news = message.is_some() && job.message != message;
            if news {
                job.message = message;
                if let Some(message) = job.message.clone().filter(|_| job.background) {
                    self.notify(McpEvent::TaskNews {
                        id: job.ticket.id.clone(),
                        message,
                    });
                }
            }
            news
        });
        if news == Some(true) {
            self.tasks.changed.ring();
        }
        None
    }

    /// This app can't see the task through, so its server needn't.
    fn give_up(&self, followed: &Followed, why: &str) -> (McpTaskOutcome, ToolOutcome) {
        self.say_goodbye(&followed.ticket);
        let why = format!("{why}. The task was stopped");
        (McpTaskOutcome::Failed, ToolOutcome::error(why))
    }

    /// Nothing was heard of a task, for `silence` now: its end, once that is
    /// too long.
    fn lost(
        &self,
        followed: &Followed,
        unanswered: &Unanswered,
        silence: Duration,
    ) -> Option<(McpTaskOutcome, ToolOutcome)> {
        let patience = self.tasks.lock().patience;
        let server = &followed.ticket.server;
        let (limit, what) = match unanswered {
            Unanswered::Cancelled => return None,
            Unanswered::Failed(TransportError::Rpc(error)) if error.code == -32602 => (
                patience.unknown,
                format!("the {server} MCP server no longer knows the task ({error})"),
            ),
            _ => (
                patience.silence,
                format!(
                    "the {server} MCP server could not be asked about the task ({})",
                    unanswered.for_model(server, "asking")
                ),
            ),
        };
        (silence >= limit).then(|| unknown(&what))
    }

    /// A task is over.
    fn finish(&self, id: &str, how: McpTaskOutcome, outcome: ToolOutcome) {
        let outcome = redact_outcome(&self.secrets, outcome);
        {
            let mut jobs = self.tasks.lock();
            // Stopped here meanwhile: that is how it ended.
            let Some(job) = jobs.find(id).filter(|job| job.end.is_none()) else {
                return;
            };
            job.over(how, outcome);
            self.tell_end(job);
            jobs.trim();
        }
        self.tasks.changed.ring();
    }

    #[cfg(test)]
    pub(super) fn set_patience(&self, patience: Patience) {
        self.tasks.lock().patience = patience;
    }
}

/// The end of a task nobody can say anything of, since `what`.
fn unknown(what: &str) -> (McpTaskOutcome, ToolOutcome) {
    let why = format!(
        "{what}, so how it ended is unknown. It may have done its work: look before making the \
         call again"
    );
    (McpTaskOutcome::Unknown, ToolOutcome::error(why))
}

/// Why a question about a task got no answer.
enum Lost {
    Unanswered(Unanswered),
    /// Its server's name leads to another one.
    Moved,
    /// The server won't have the user's answers, and says why.
    Refused(String),
}

impl From<Unanswered> for Lost {
    fn from(unanswered: Unanswered) -> Self {
        Self::Unanswered(unanswered)
    }
}

/// What the model reads of a call that goes on in the background.
fn handed_over(job: &Job) -> String {
    let doing = job
        .message
        .as_ref()
        .map(|message| format!(" The server says: “{message}”."))
        .unwrap_or_default();
    format!(
        "The {} MCP server runs this as a task, which goes on in the background: {}.{doing} You \
         are notified with its result when it is over, so don't make the call again. \
         {TASK_OUTPUT_TOOL} with `wait` waits for it; {TASK_KILL_TOOL} stops it.",
        job.ticket.server, job.ticket.id
    )
}

/// What a task asks the user while it runs: each question once, whatever the
/// server goes on listing, and taken back when the task no longer waits for
/// it. The user is asked on a thread of their own, so the task is asked after
/// meanwhile.
struct Questions<'a> {
    manager: &'a McpManager,
    of: &'a Followed,
    /// Rung as an answer comes in.
    bell: Bell,
    rounds: Vec<Round>,
    put: HashSet<String>,
    refusals: u32,
    replies: Arc<Mutex<Replies>>,
}

/// Questions that came together.
struct Round {
    keys: Vec<String>,
    /// Tripped once none of them is open.
    closed: CancelToken,
}

#[derive(Default)]
struct Replies {
    /// The answers the server hasn't got yet, under their questions' keys.
    ready: Map<String, Value>,
    said: Said,
}

impl<'a> Questions<'a> {
    fn new(manager: &'a McpManager, of: &'a Followed, bell: Bell) -> Self {
        Self {
            manager,
            of,
            bell,
            rounds: Vec::new(),
            put: HashSet::new(),
            refusals: 0,
            replies: Arc::default(),
        }
    }

    fn replies(&self) -> MutexGuard<'_, Replies> {
        self.replies.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What the user was asked, and how it went.
    fn said(&self) -> Said {
        std::mem::take(&mut self.replies().said)
    }

    /// The task waits for these now, and for nothing else: put what is new
    /// among them to the user.
    ///
    /// # Errors
    /// What it wants that this app can't ask for.
    fn put(&mut self, wanted: Vec<InputRequest>) -> Result<(), String> {
        self.rounds.retain(|round| {
            let waits = wanted
                .iter()
                .any(|request| round.keys.contains(&request.key));
            if !waits {
                round.closed.cancel();
            }
            waits
        });
        let mut new = wanted;
        new.retain(|request| !self.put.contains(&request.key));
        if new.is_empty() {
            return Ok(());
        }
        if self.put.len() + new.len() > MAX_QUESTIONS {
            return Err(format!("more than {MAX_QUESTIONS} questions"));
        }
        let questions = questions_in(new)?;
        let keys: Vec<String> = questions.iter().map(|(key, _)| key.clone()).collect();
        self.put.extend(keys.iter().cloned());
        let closed = CancelToken::new();
        self.rounds.push(Round {
            keys,
            closed: closed.clone(),
        });
        let (manager, bell) = (self.manager.clone(), self.bell.clone());
        let ticket = &self.of.ticket;
        let (server, tool) = (ticket.server.clone(), ticket.tool.clone());
        let (agent, replies) = (self.of.agent.clone(), Arc::clone(&self.replies));
        let theirs = self.of.clock.hold();
        std::thread::spawn(move || {
            let asker = Asker::new(agent.as_deref(), &tool, &closed);
            let answers = manager.put_all(&server, questions, &asker);
            let mut replies = replies.lock().unwrap_or_else(PoisonError::into_inner);
            replies.said.extend(asker.into_said());
            if let Ok(answers) = answers {
                replies.ready.extend(answers);
            }
            drop(replies);
            drop(theirs);
            closed.cancel();
            bell.ring();
        });
        Ok(())
    }

    /// Give the server the answers it hasn't got. One that couldn't be asked
    /// gets them next time.
    ///
    /// # Errors
    /// It has refused them too often.
    fn hand_back(&mut self) -> Result<(), Lost> {
        let ready = std::mem::take(&mut self.replies().ready);
        if ready.is_empty() {
            return Ok(());
        }
        let ticket = &self.of.ticket;
        let params = task_answers(&ticket.task, &ready);
        let Err(lost) = self.manager.once(self.of, "tasks/update", &params) else {
            return Ok(());
        };
        self.replies().ready.extend(ready);
        if let Lost::Unanswered(Unanswered::Failed(TransportError::Rpc(error))) = &lost {
            self.refusals += 1;
            if self.refusals == MAX_REFUSALS {
                return Err(Lost::Refused(format!(
                    "the {} MCP server did not take the user's answer: {error}",
                    ticket.server
                )));
            }
        }
        Ok(())
    }
}

/// Nobody is there to take an answer any more.
impl Drop for Questions<'_> {
    fn drop(&mut self) {
        for round in &self.rounds {
            round.closed.cancel();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex, PoisonError};
    use std::time::Duration;

    use serde_json::{Map, Value, json};

    use super::super::fixture::{
        Answer, JOB_CALL, Requests, board, completed, form, handed_over, job_call, job_state,
        keeping, keeping_with, named, next_end, next_event, next_question, next_start, pin, run,
        run_in_turn, seen, started, started_hearing, started_keeping, until, working,
    };
    use super::super::{McpCaller, McpEvent};
    use super::*;
    use crate::llm::tools::ToolCallRequest;
    use crate::mcp::McpServerEntry;

    // ===== a call that waits =====

    #[test]
    fn a_call_a_server_keeps_is_waited_for() {
        let (entry, requests) = keeping(vec![working("Half way"), completed("All done.")]);
        let manager = started(entry);
        let outcome = run(&manager, JOB_CALL, &CancelToken::new());
        assert_eq!((outcome.ok, outcome.output.as_str()), (true, "All done."));
        assert_eq!(outcome.background, None);
        assert_eq!(seen(&requests, "tools/call").len(), 1, "it is made once");
        let asked = seen(&requests, "tasks/get");
        assert_eq!(asked.len(), 2);
        assert_eq!(asked[0]["taskId"], "t-1");
        assert!(seen(&requests, "tasks/cancel").is_empty());
        manager.shutdown();
    }

    #[test]
    fn how_a_task_ends_is_how_its_call_does() {
        for (last, expected) in [
            (
                job_state(
                    "failed",
                    json!({"error": {"code": -32000, "message": "Out of disk"}}),
                ),
                "Out of disk",
            ),
            (
                job_state(
                    "cancelled",
                    json!({"statusMessage": "Stopped in the console"}),
                ),
                "Stopped in the console",
            ),
            (
                job_state(
                    "completed",
                    json!({"result": {
                        "isError": true,
                        "content": [{"type": "text", "text": "No such scene"}]
                    }}),
                ),
                "No such scene",
            ),
        ] {
            let (entry, _) = keeping(vec![last]);
            let manager = started(entry);
            let outcome = run(&manager, JOB_CALL, &CancelToken::new());
            assert!(!outcome.ok, "{expected}");
            assert!(outcome.output.contains(expected), "{}", outcome.output);
            manager.shutdown();
        }
    }

    #[test]
    fn giving_up_a_call_stops_its_task() {
        let (entry, requests) = keeping(vec![working("Half way")]);
        let manager = started(entry);
        let cancel = CancelToken::new();
        let calling = {
            let (manager, cancel) = (manager.clone(), cancel.clone());
            std::thread::spawn(move || run(&manager, JOB_CALL, &cancel))
        };
        until(|| !seen(&requests, "tasks/get").is_empty());
        cancel.cancel();
        let outcome = calling.join().unwrap();
        assert_eq!(
            (outcome.ok, outcome.output.as_str()),
            (false, "tool call cancelled")
        );
        until(|| !seen(&requests, "tasks/cancel").is_empty());
        assert_eq!(seen(&requests, "tasks/cancel")[0]["taskId"], "t-1");
        manager.shutdown();
    }

    /// A bad answer is not the end of a task, and neither is a server that
    /// takes a moment to know of it.
    #[test]
    fn a_task_outlives_what_goes_wrong_asking_after_it() {
        let asked = AtomicUsize::new(0);
        let (entry, _) = keeping_with(move |_, _| match asked.fetch_add(1, Ordering::Relaxed) {
            0 => Answer::Error(-32602, "no such task"),
            1 => Answer::Error(-32000, "try again"),
            2 => Answer::Result(json!({"resultType": "complete"})),
            _ => Answer::Result(completed("All done.")),
        });
        let manager = started(entry);
        let outcome = run(&manager, JOB_CALL, &CancelToken::new());
        assert_eq!((outcome.ok, outcome.output.as_str()), (true, "All done."));
        manager.shutdown();
    }

    /// A server that says it has no such task is asked again for a while,
    /// and one that says nothing of it for longer.
    #[test]
    fn a_task_nobody_can_say_anything_of_ends_unknown() {
        let (short, long) = (Duration::from_secs(1), Duration::from_secs(8));
        for (code, expected, silence, unknown) in [
            (-32602, "no longer knows", long, short),
            (-32000, "could not be asked", short, long),
        ] {
            let (entry, requests) = keeping_with(move |_, _| Answer::Error(code, "no luck"));
            let manager = started(entry);
            manager.set_patience(Patience {
                silence,
                unknown,
                ..Patience::default()
            });
            let outcome = run(&manager, JOB_CALL, &CancelToken::new());
            assert!(!outcome.ok);
            for part in [expected, "unknown", "no luck"] {
                assert!(outcome.output.contains(part), "{part}: {}", outcome.output);
            }
            assert_eq!(seen(&requests, "tools/call").len(), 1, "never made again");
            // Once more, and it had its time.
            assert_eq!(seen(&requests, "tasks/get").len(), 2, "{expected}");
            manager.shutdown();
        }
    }

    /// Word of another task is no word of this one.
    #[test]
    fn an_answer_about_another_task_is_none() {
        let mut other = completed("Not yours");
        other["taskId"] = json!("t-2");
        let (entry, _) = keeping(vec![other]);
        let manager = started(entry);
        manager.set_patience(Patience {
            silence: Duration::from_millis(300),
            ..Patience::default()
        });
        let outcome = run(&manager, JOB_CALL, &CancelToken::new());
        assert!(!outcome.ok, "{}", outcome.output);
        assert!(
            outcome.output.contains("about another task"),
            "{}",
            outcome.output
        );
        manager.shutdown();
    }

    // ===== a call that goes on in the background =====

    #[test]
    fn a_long_task_goes_on_in_the_background() {
        let over = Arc::new(AtomicBool::new(false));
        let (entry, _) = {
            let over = Arc::clone(&over);
            keeping_with(move |_, _| {
                Answer::Result(if over.load(Ordering::Relaxed) {
                    completed("All done.")
                } else {
                    working("Half way")
                })
            })
        };
        let (manager, mut events) = started_hearing(entry);
        manager.set_patience(Patience {
            hand_over: Duration::from_millis(400),
            ..Patience::default()
        });
        let outcome = run_in_turn(&manager, &board(), &CancelToken::new());
        assert!(outcome.ok);
        let id = outcome.background.expect("it goes on in the background");
        assert!(id.starts_with('m') && id.len() == 9, "{id}");
        for part in [
            id.as_str(),
            "jobs",
            "Half way",
            TASK_OUTPUT_TOOL,
            TASK_KILL_TOOL,
        ] {
            assert!(outcome.output.contains(part), "{part}: {}", outcome.output);
        }
        let start = next_start(&mut events);
        assert_eq!(
            (start.ticket.id.as_str(), start.call.as_str()),
            (id.as_str(), "jobs - echo")
        );
        assert_eq!(start.message.as_deref(), Some("Half way"));
        over.store(true, Ordering::Relaxed);
        let (ended, end) = next_end(&mut events);
        assert_eq!(ended, id);
        assert_eq!(
            (end.how, end.text.as_str()),
            (McpTaskOutcome::Done, "All done.")
        );
        manager.shutdown();
    }

    /// An agent that begins five renders in one round is held up by the
    /// first, and not by each of them.
    #[test]
    fn once_one_call_of_a_round_is_left_the_next_is_not_waited_for() {
        // How often a task is still under way when it is asked after.
        let under_way = Arc::new(AtomicUsize::new(0));
        let (entry, _) = {
            let under_way = Arc::clone(&under_way);
            keeping_with(move |_, _| {
                let left = under_way.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |times| {
                    times.checked_sub(1)
                });
                Answer::Result(match left {
                    Ok(_) => working("Half way"),
                    Err(_) => completed("All done."),
                })
            })
        };
        let manager = started(entry);
        let (board, cancel, left_one) = (board(), CancelToken::new(), Cell::new(false));
        let call = |hand_over| {
            manager.set_patience(Patience {
                hand_over,
                ..Patience::default()
            });
            manager.call_tool(
                &job_call(),
                &McpCaller {
                    background: Some(&board),
                    left_one: Some(&left_one),
                    ..McpCaller::new(None, &cancel)
                },
            )
        };
        let (none, plenty) = (Duration::ZERO, Duration::from_secs(60));
        // One that ends in time leaves the others theirs.
        assert_eq!(call(plenty).output, "All done.");
        assert!(!left_one.get());
        under_way.store(12, Ordering::Relaxed);
        assert!(call(none).background.is_some());
        assert!(left_one.get());
        // Waited for, this one would bring its result.
        let outcome = call(plenty);
        assert!(outcome.background.is_some(), "{}", outcome.output);
        manager.shutdown();
    }

    #[test]
    fn how_a_background_task_ends_is_told_in_a_word() {
        let failed = json!({"result": {
            "isError": true, "content": [{"type": "text", "text": "No such scene"}]
        }});
        for (last, how, text) in [
            (
                job_state("completed", failed),
                McpTaskOutcome::Failed,
                "No such scene",
            ),
            (
                job_state(
                    "failed",
                    json!({"error": {"code": 1, "message": "Out of disk"}}),
                ),
                McpTaskOutcome::Failed,
                "Out of disk",
            ),
            (
                job_state(
                    "cancelled",
                    json!({"statusMessage": "Stopped in the console"}),
                ),
                McpTaskOutcome::Stopped,
                "Stopped in the console",
            ),
        ] {
            let (entry, _) = keeping(vec![working("Half way"), last]);
            let (manager, mut events) = started_hearing(entry);
            handed_over(&manager, &board());
            let (_, end) = next_end(&mut events);
            assert_eq!(end.how, how, "{text}");
            assert!(end.text.contains(text), "{}", end.text);
            manager.shutdown();
        }
    }

    /// Its end, when it comes before the turn would go on, is the call's own
    /// result: nothing is told twice.
    #[test]
    fn a_short_task_never_leaves_its_call() {
        let (entry, _) = keeping(vec![working("Half way"), completed("All done.")]);
        let (manager, mut events) = started_hearing(entry);
        let outcome = run_in_turn(&manager, &board(), &CancelToken::new());
        assert_eq!(
            (outcome.background, outcome.output.as_str()),
            (None, "All done.")
        );
        manager.shutdown();
        while let Ok(event) = events.try_recv() {
            let told = matches!(
                event,
                McpEvent::TaskStarted(_) | McpEvent::TaskNews { .. } | McpEvent::TaskEnded { .. }
            );
            assert!(!told, "{event:?}");
        }
    }

    /// The cell of a call that is waited for says what the server does.
    #[test]
    fn a_waited_for_task_says_what_it_is_doing() {
        let (entry, _) = keeping(vec![
            working("Half way"),
            working("Half way"),
            working("Nearly there"),
            completed("All done."),
        ]);
        let manager = started(entry);
        let said = std::cell::RefCell::new(Vec::new());
        let progress = |message: &str| said.borrow_mut().push(message.to_string());
        let cancel = CancelToken::new();
        let outcome = manager.call_tool(
            &ToolCallRequest {
                id: "c1".to_string(),
                name: JOB_CALL.to_string(),
                arguments: "{}".to_string(),
            },
            &McpCaller {
                progress: Some(&progress),
                ..McpCaller::new(None, &cancel)
            },
        );
        assert_eq!(outcome.output, "All done.");
        let said = said.into_inner();
        assert_eq!(said.last().map(String::as_str), Some("Nearly there"));
        assert_eq!(said.iter().filter(|said| *said == "Half way").count(), 1);
        manager.shutdown();
    }

    /// The wait is woken by whatever any task says, and what this one says
    /// is shown as it changes.
    #[test]
    fn a_wait_shows_the_same_word_once() {
        let over = Arc::new(AtomicBool::new(false));
        let (entry, _) = {
            let over = Arc::clone(&over);
            keeping_with(move |_, _| {
                Answer::Result(if over.load(Ordering::Relaxed) {
                    completed("All done.")
                } else {
                    working("Half way")
                })
            })
        };
        let manager = started(entry);
        let said: Mutex<Vec<String>> = Mutex::default();
        let words = || said.lock().unwrap_or_else(PoisonError::into_inner).clone();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let cancel = CancelToken::new();
                let progress = |message: &str| {
                    let mut said = said.lock().unwrap_or_else(PoisonError::into_inner);
                    said.push(message.to_string());
                };
                let call = ToolCallRequest {
                    id: "c1".to_string(),
                    name: JOB_CALL.to_string(),
                    arguments: "{}".to_string(),
                };
                let caller = McpCaller {
                    progress: Some(&progress),
                    ..McpCaller::new(None, &cancel)
                };
                assert!(manager.call_tool(&call, &caller).ok);
            });
            until(|| words().last().is_some_and(|word| word == "Half way"));
            for _ in 0..3 {
                manager.tasks.changed.ring();
                std::thread::sleep(Duration::from_millis(20));
            }
            over.store(true, Ordering::Relaxed);
        });
        assert_eq!(words(), ["Queued", "Half way"]);
        manager.shutdown();
    }

    /// Nobody comes back to a subagent, or to a run with nobody there, and
    /// with no background there is nowhere to leave one.
    #[test]
    fn only_a_turn_with_someone_there_leaves_a_task_behind() {
        let board = board();
        for (agent, attended, background) in [
            (Some("explore"), true, Some(&board)),
            (None, false, Some(&board)),
            (None, true, None),
        ] {
            let (entry, _) = keeping(vec![working("Half way"), completed("All done.")]);
            let manager = started(entry);
            manager.set_patience(Patience {
                hand_over: Duration::ZERO,
                ..Patience::default()
            });
            if !attended {
                manager.set_unattended();
            }
            let cancel = CancelToken::new();
            let outcome = manager.call_tool(
                &ToolCallRequest {
                    id: "c1".to_string(),
                    name: JOB_CALL.to_string(),
                    arguments: "{}".to_string(),
                },
                &McpCaller {
                    background,
                    ..McpCaller::new(agent, &cancel)
                },
            );
            assert_eq!(
                (outcome.background, outcome.output.as_str()),
                (None, "All done.")
            );
            manager.shutdown();
        }
    }

    #[test]
    fn what_a_task_says_it_is_doing_is_news_once() {
        let (entry, _) = keeping(vec![
            working("Queued"),
            working("Half way"),
            working("Half way"),
            working("Nearly there"),
            completed("All done."),
        ]);
        let (manager, mut events) = started_hearing(entry);
        let id = handed_over(&manager, &board());
        let mut news = Vec::new();
        next_event(&mut events, |event| match event {
            McpEvent::TaskNews { id: of, message } => {
                assert_eq!(of, id);
                news.push(message);
                None
            }
            McpEvent::TaskEnded { .. } => Some(()),
            _ => None,
        });
        assert_eq!(news, ["Half way", "Nearly there"]);
        manager.shutdown();
    }

    /// Its call may have handed the server the value of one of the user's
    /// secrets. What a task says reaches the list, the conversation and its
    /// file on its own, not as a call's result, which is redacted later.
    #[test]
    fn a_task_names_a_secret_and_never_shows_it() {
        // The first word on every task here is `Queued`.
        let (entry, _) = keeping(vec![
            working("Still Queued"),
            completed("It was Queued for long."),
        ]);
        let (manager, mut events) = started_keeping(pin("Queued"), entry);
        let id = handed_over(&manager, &board());
        let mut said = Vec::new();
        next_event(&mut events, |event| match event {
            McpEvent::TaskStarted(start) => {
                said.extend(start.message);
                None
            }
            McpEvent::TaskNews { message, .. } => {
                said.push(message);
                None
            }
            McpEvent::TaskEnded { end, .. } => {
                said.push(end.text);
                Some(())
            }
            _ => None,
        });
        assert_eq!(
            said,
            [
                "<secret:PIN>",
                "Still <secret:PIN>",
                "It was <secret:PIN> for long."
            ]
        );
        let kept = manager.tasks.look(&id, |job| {
            let end = job.end.as_ref().map(|end| end.outcome.output.clone());
            (job.message.clone(), end)
        });
        let (message, result) = kept.expect("the model may still ask after it");
        assert_eq!(message.as_deref(), Some("Still <secret:PIN>"));
        assert_eq!(result.as_deref(), Some("It was <secret:PIN> for long."));
        manager.shutdown();
    }

    #[test]
    fn stopping_a_task_ends_it_here_and_tells_its_server() {
        let (entry, requests) = keeping(vec![working("Half way")]);
        let (manager, mut events) = started_hearing(entry);
        let id = handed_over(&manager, &board());
        assert!(manager.stop_task(&id));
        let (ended, end) = next_end(&mut events);
        assert_eq!(
            (ended.as_str(), end.how),
            (id.as_str(), McpTaskOutcome::Stopped)
        );
        until(|| !seen(&requests, "tasks/cancel").is_empty());
        let asked = seen(&requests, "tasks/get").len();
        std::thread::sleep(Duration::from_millis(600));
        assert_eq!(
            seen(&requests, "tasks/get").len(),
            asked,
            "nobody asks after it"
        );
        assert!(!manager.stop_task(&id), "it is stopped already");
        assert!(!manager.stop_task("mnobody00"));
        assert_eq!(seen(&requests, "tasks/cancel").len(), 1);
        manager.shutdown();
    }

    /// A task that was stopped just as its server finished it was stopped.
    #[test]
    fn a_task_ends_once() {
        let (entry, _) = keeping(vec![working("Half way")]);
        let (manager, mut events) = started_hearing(entry);
        let id = handed_over(&manager, &board());
        manager.stop_task(&id);
        manager.finish(&id, McpTaskOutcome::Done, ToolOutcome::ok("All done."));
        let how = manager
            .tasks
            .look(&id, |job| job.end.as_ref().map(|end| end.how));
        assert_eq!(how.flatten(), Some(McpTaskOutcome::Stopped));
        manager.shutdown();
        let ends = std::iter::from_fn(|| events.try_recv().ok())
            .filter(|event| matches!(event, McpEvent::TaskEnded { .. }));
        assert_eq!(ends.count(), 1);
    }

    /// What a finished one returned is there to be read for a while: the
    /// newest are kept, and every one that still runs.
    #[test]
    fn only_so_many_that_are_over_are_kept() {
        let (entry, _) = keeping(vec![working("Half way")]);
        let manager = started(entry);
        let board = board();
        let ids: Vec<String> = (0..KEPT + 2)
            .map(|_| handed_over(&manager, &board))
            .collect();
        for id in &ids[1..] {
            assert!(manager.stop_task(id));
        }
        let kept: Vec<&String> = ids
            .iter()
            .filter(|id| manager.task_call(id).is_some())
            .collect();
        let expected: Vec<&String> = ids[..1].iter().chain(&ids[2..]).collect();
        assert_eq!(kept, expected, "all but the first that ended");
        manager.shutdown();
    }

    /// The word that a task isn't wanted waits for its server to be there.
    #[test]
    fn a_goodbye_waits_for_its_server() {
        let (entry, requests) = keeping(vec![working("Half way")]);
        let ticket = left_behind(&entry);
        let (manager, _events) = super::super::tests::manager_with(vec![entry]);
        manager.follow_tasks(vec![ticket.clone()]);
        assert!(manager.stop_task(&ticket.id));
        std::thread::sleep(Duration::from_millis(100));
        assert!(seen(&requests, "tasks/cancel").is_empty());
        manager.start_connections();
        until(|| !seen(&requests, "tasks/cancel").is_empty());
        assert_eq!(seen(&requests, "tasks/cancel")[0]["taskId"], "t-1");
        manager.shutdown();
    }

    /// Nobody hears of what a conversation that is gone had running.
    #[test]
    fn a_new_conversation_stops_and_forgets_them_all() {
        let (entry, requests) = keeping(vec![working("Half way")]);
        let (manager, mut events) = started_hearing(entry);
        let id = handed_over(&manager, &board());
        assert_eq!(manager.task_call(&id).as_deref(), Some("jobs - echo"));
        manager.stop_all_tasks();
        assert_eq!(manager.task_call(&id), None);
        until(|| !seen(&requests, "tasks/cancel").is_empty());
        manager.shutdown();
        assert!(
            !std::iter::from_fn(|| events.try_recv().ok())
                .any(|event| matches!(event, McpEvent::TaskEnded { .. })),
            "its end was told"
        );
    }

    /// The word that a task is not wanted any more goes out before the app
    /// does.
    #[test]
    fn a_quit_lets_the_goodbyes_out_first() {
        let (entry, requests) = keeping_with(|method, _| match method {
            "tasks/get" => Answer::Result(working("Half way")),
            _ => Answer::Late(
                Duration::from_millis(100),
                json!({"resultType": "complete"}),
            ),
        });
        let manager = started(entry);
        let id = handed_over(&manager, &board());
        manager.stop_task(&id);
        manager.shutdown();
        assert_eq!(seen(&requests, "tasks/cancel").len(), 1);
    }

    /// Quitting stops nothing of a server's: the task is its own. And its
    /// silence from then on says nothing of it.
    #[test]
    fn a_quit_leaves_a_task_running() {
        let (entry, requests) = keeping(vec![working("Half way")]);
        let (manager, mut events) = started_hearing(entry);
        let id = handed_over(&manager, &board());
        manager.set_patience(Patience {
            silence: Duration::from_millis(300),
            ..Patience::default()
        });
        // Asked once, it is asked at the pace it set from then on.
        until(|| {
            let half_way = |job: &mut Job| job.message.as_deref() == Some("Half way");
            manager.tasks.look(&id, half_way) == Some(true)
        });
        manager.shutdown();
        let asked = seen(&requests, "tasks/get").len();
        std::thread::sleep(Duration::from_millis(900));
        assert!(seen(&requests, "tasks/get").len() <= asked + 1);
        assert!(seen(&requests, "tasks/cancel").is_empty());
        let ended = |event| matches!(event, McpEvent::TaskEnded { .. });
        assert!(!std::iter::from_fn(|| events.try_recv().ok()).any(ended));
    }

    // ===== leaving a task and coming back to it =====

    /// The ticket of a call to `entry`'s server that went on without its
    /// turn, whose app has quit since.
    fn left_behind(entry: &McpServerEntry) -> McpTaskTicket {
        let (manager, mut events) = started_hearing(entry.clone());
        let id = handed_over(&manager, &board());
        let ticket = next_start(&mut events).ticket;
        assert_eq!(ticket.id, id);
        manager.shutdown();
        ticket
    }

    /// The conversation taken up again hears of it as it would have.
    #[test]
    fn a_task_is_asked_after_again() {
        let (entry, requests) = keeping(vec![working("Half way")]);
        let ticket = left_behind(&entry);
        assert_eq!(
            (
                ticket.server.as_str(),
                ticket.tool.as_str(),
                ticket.task.as_str()
            ),
            ("jobs", "echo", "t-1")
        );
        assert!(
            !ticket.connection.contains("127.0.0.1"),
            "the address: {ticket:?}"
        );
        let aged = McpTaskTicket {
            started_at: ticket.started_at - 90,
            ..ticket.clone()
        };
        // The server is still to be reached as the conversation is taken up.
        let (manager, mut events) = super::super::tests::manager_with(vec![entry]);
        manager.follow_tasks(vec![aged.clone()]);
        let start = next_start(&mut events);
        assert_eq!(start.ticket, aged);
        assert_eq!(start.call, "jobs - echo");
        assert!(
            start.started.elapsed() >= Duration::from_secs(90),
            "since the call was made"
        );
        manager.start_connections();
        next_event(&mut events, |event| match event {
            McpEvent::TaskNews { id, message } => Some((id, message)),
            _ => None,
        });
        assert_eq!(
            manager.task_call(&ticket.id).as_deref(),
            Some("jobs - echo")
        );
        assert_eq!(
            seen(&requests, "tools/call").len(),
            1,
            "the call isn't made again"
        );
        assert!(
            manager.stop_task(&ticket.id),
            "by the name the model has for it"
        );
        until(|| !seen(&requests, "tasks/cancel").is_empty());
        manager.shutdown();
    }

    #[test]
    fn a_task_that_ended_meanwhile_is_told_of() {
        let over = Arc::new(AtomicBool::new(false));
        let (entry, _) = {
            let over = Arc::clone(&over);
            keeping_with(move |_, _| {
                Answer::Result(if over.load(Ordering::Relaxed) {
                    completed("All done.")
                } else {
                    working("Half way")
                })
            })
        };
        let ticket = left_behind(&entry);
        over.store(true, Ordering::Relaxed);
        let (manager, mut events) = started_hearing(entry);
        manager.follow_tasks(vec![ticket.clone()]);
        let (ended, end) = next_end(&mut events);
        assert_eq!(ended, ticket.id);
        assert_eq!(
            (end.how, end.text.as_str()),
            (McpTaskOutcome::Done, "All done.")
        );
        manager.shutdown();
    }

    /// What a server calls its task is nothing to another server, whatever
    /// name it goes by here.
    #[test]
    fn a_task_is_no_other_servers() {
        let (entry, _) = keeping(vec![working("Half way")]);
        let ticket = left_behind(&entry);
        let (other, requests) = keeping(vec![completed("Not yours")]);
        let (manager, mut events) = started_hearing(other);
        manager.follow_tasks(vec![ticket.clone()]);
        let (ended, end) = next_end(&mut events);
        assert_eq!(
            (ended, end.how),
            (ticket.id.clone(), McpTaskOutcome::Unknown)
        );
        assert!(end.text.contains("jobs MCP server"), "{}", end.text);
        // Nor is it told to stop one.
        manager.follow_tasks(vec![ticket.clone()]);
        manager.stop_task(&ticket.id);
        manager.shutdown();
        for method in ["tasks/get", "tasks/cancel"] {
            assert!(seen(&requests, method).is_empty(), "{method} was sent");
        }
    }

    /// Another conversation's tasks are its own: they go on, and are asked
    /// after once it is back.
    #[test]
    fn another_conversation_leaves_them_to_go_on() {
        let (entry, requests) = keeping(vec![working("Half way")]);
        let (manager, mut events) = started_hearing(entry);
        let id = handed_over(&manager, &board());
        let ticket = next_start(&mut events).ticket;
        manager.follow_tasks(Vec::new());
        assert_eq!(manager.task_call(&id), None);
        std::thread::sleep(Duration::from_millis(600));
        let asked = seen(&requests, "tasks/get").len();
        std::thread::sleep(Duration::from_millis(600));
        assert_eq!(
            seen(&requests, "tasks/get").len(),
            asked,
            "nobody asks after it"
        );
        manager.follow_tasks(vec![ticket]);
        until(|| seen(&requests, "tasks/get").len() > asked);
        assert!(seen(&requests, "tasks/cancel").is_empty());
        manager.shutdown();
        assert!(
            !std::iter::from_fn(|| events.try_recv().ok())
                .any(|event| matches!(event, McpEvent::TaskEnded { .. })),
            "its end was told"
        );
    }

    // ===== what a task asks =====

    /// A task that wants `requests` until it is told something, and is then
    /// done with what it was told.
    fn asking(requests: Value) -> (McpServerEntry, Requests) {
        let told: Mutex<Option<Value>> = Mutex::default();
        keeping_with(move |method, params| {
            let mut told = told.lock().unwrap_or_else(PoisonError::into_inner);
            match method {
                "tasks/update" => {
                    *told = Some(params["inputResponses"].clone());
                    Answer::Result(json!({"resultType": "complete"}))
                }
                "tasks/get" => Answer::Result(match &*told {
                    Some(answers) => completed(&answers.to_string()),
                    None => job_state("input_required", json!({"inputRequests": requests})),
                }),
                _ => Answer::Result(json!({"resultType": "complete"})),
            }
        })
    }

    #[test]
    fn a_task_asks_while_it_runs() {
        let (entry, requests) = asking(json!({"who": form("Who are you?")}));
        let (manager, mut events) = started_hearing(entry);
        let calling = {
            let manager = manager.clone();
            std::thread::spawn(move || run(&manager, JOB_CALL, &CancelToken::new()))
        };
        let question = next_question(&mut events);
        assert_eq!(question.server, "jobs");
        assert_eq!(question.during.as_deref(), Some("echo"));
        assert_eq!(question.asked.message, "Who are you?");
        // It goes on being asked after meanwhile, and asks the user once.
        let asked = seen(&requests, "tasks/get").len();
        until(|| seen(&requests, "tasks/get").len() >= asked + 2);
        question.answer(named("Ada"));
        let outcome = calling.join().unwrap();
        assert_eq!(
            outcome.output,
            r#"{"who":{"action":"accept","content":{"name":"Ada"}}}"#
        );
        assert_eq!(
            outcome.note.as_deref(),
            Some("User accepted “Who are you?”")
        );
        assert_eq!(seen(&requests, "tasks/update").len(), 1);
        assert_eq!(seen(&requests, "tasks/update")[0]["taskId"], "t-1");
        assert!(
            !std::iter::from_fn(|| events.try_recv().ok())
                .any(|event| matches!(event, McpEvent::Question(_))),
            "asked again"
        );
        manager.shutdown();
    }

    /// The time the user takes over a question is theirs: the call that made
    /// the server ask is still there when they are done, and has the rest of
    /// its own then.
    #[test]
    fn a_call_waits_as_long_as_its_task_waits_for_the_user() {
        // The second goes on without a word.
        let goes_on = job_state("working", json!({}));
        for (then, stays) in [(completed("All done."), true), (goes_on, false)] {
            let told = AtomicBool::new(false);
            let (entry, requests) = keeping_with(move |method, _| {
                Answer::Result(if method == "tasks/update" {
                    told.store(true, Ordering::Relaxed);
                    json!({"resultType": "complete"})
                } else if told.load(Ordering::Relaxed) {
                    then.clone()
                } else {
                    let who = json!({"inputRequests": {"who": form("Who are you?")}});
                    job_state("input_required", who)
                })
            });
            let (manager, mut events) = started_hearing(entry);
            manager.set_patience(Patience {
                hand_over: Duration::from_millis(400),
                ..Patience::default()
            });
            let calling = {
                let manager = manager.clone();
                std::thread::spawn(move || run_in_turn(&manager, &board(), &CancelToken::new()))
            };
            let question = next_question(&mut events);
            // Asked after this often, it has long had its time.
            let asked = seen(&requests, "tasks/get").len();
            until(|| seen(&requests, "tasks/get").len() >= asked + 4);
            assert!(!calling.is_finished(), "it went on without the user");
            question.answer(named("Ada"));
            let outcome = calling.join().unwrap();
            assert_eq!(outcome.background.is_none(), stays, "{}", outcome.output);
            manager.shutdown();
        }
    }

    /// The server may have stopped waiting for the answer.
    #[test]
    fn a_question_is_taken_back_with_its_task() {
        let asked = AtomicUsize::new(0);
        let (entry, requests) = keeping_with(move |_, _| {
            Answer::Result(match asked.fetch_add(1, Ordering::Relaxed) {
                0 | 1 => job_state(
                    "input_required",
                    json!({"inputRequests": {"who": form("Who are you?")}}),
                ),
                2 => working("Going on without you"),
                _ => completed("All done."),
            })
        });
        let (manager, mut events) = started_hearing(entry);
        let calling = {
            let manager = manager.clone();
            std::thread::spawn(move || run(&manager, JOB_CALL, &CancelToken::new()))
        };
        let question = next_question(&mut events);
        let withdrawn = next_event(&mut events, |event| match event {
            McpEvent::Withdrawn(id) => Some(id),
            _ => None,
        });
        assert_eq!(withdrawn, question.id);
        assert_eq!(calling.join().unwrap().output, "All done.");
        assert!(seen(&requests, "tasks/update").is_empty());
        manager.shutdown();
    }

    #[test]
    fn a_question_goes_with_a_task_nobody_wants() {
        let (entry, _) = asking(json!({"who": form("Who are you?")}));
        let (manager, mut events) = started_hearing(entry);
        let id = handed_over(&manager, &board());
        let question = next_question(&mut events);
        manager.stop_task(&id);
        let withdrawn = next_event(&mut events, |event| match event {
            McpEvent::Withdrawn(id) => Some(id),
            _ => None,
        });
        assert_eq!(withdrawn, question.id);
        manager.shutdown();
    }

    /// Nothing would ever answer it, so it would wait for good.
    #[test]
    fn a_task_that_asks_for_what_this_app_cant_give_is_stopped() {
        let odd = json!({"method": "sampling/createMessage", "params": {}});
        let many: Map<String, Value> = (0..=MAX_QUESTIONS)
            .map(|at| (format!("q{at}"), form("And now?")))
            .collect();
        let mut hologram = form("Look");
        hologram["params"]["mode"] = json!("hologram");
        for (requests, expected) in [
            (json!({"a": odd}), "sampling/createMessage"),
            (json!({"a": form("First?"), "b": hologram}), "hologram"),
            (Value::Object(many), "questions"),
        ] {
            let (entry, sent) = asking(requests);
            let (manager, mut events) = started_hearing(entry);
            let outcome = run(&manager, JOB_CALL, &CancelToken::new());
            assert!(!outcome.ok);
            assert!(
                outcome.output.contains(expected),
                "{expected}: {}",
                outcome.output
            );
            until(|| !seen(&sent, "tasks/cancel").is_empty());
            assert!(
                !std::iter::from_fn(|| events.try_recv().ok())
                    .any(|event| matches!(event, McpEvent::Question(_))),
                "{expected}: a question was put"
            );
            manager.shutdown();
        }
    }

    /// An answer the server didn't take is not lost, and not asked for again.
    #[test]
    fn an_answer_is_sent_until_it_is_taken() {
        let updates = AtomicUsize::new(0);
        let taken = AtomicBool::new(false);
        let (entry, requests) = keeping_with(move |method, _| match method {
            "tasks/update" if updates.fetch_add(1, Ordering::Relaxed) == 0 => {
                Answer::Error(-32000, "busy")
            }
            "tasks/update" => {
                taken.store(true, Ordering::Relaxed);
                Answer::Result(json!({"resultType": "complete"}))
            }
            _ if taken.load(Ordering::Relaxed) => Answer::Result(completed("All done.")),
            _ => Answer::Result(job_state(
                "input_required",
                json!({"inputRequests": {"who": form("Who are you?")}}),
            )),
        });
        let (manager, mut events) = started_hearing(entry);
        let calling = {
            let manager = manager.clone();
            std::thread::spawn(move || run(&manager, JOB_CALL, &CancelToken::new()))
        };
        next_question(&mut events).answer(named("Ada"));
        assert_eq!(calling.join().unwrap().output, "All done.");
        let updates = seen(&requests, "tasks/update");
        assert_eq!(updates.len(), 2);
        assert_eq!(updates[0], updates[1]);
        manager.shutdown();
    }

    /// One that never takes it can't go on.
    #[test]
    fn a_server_that_refuses_the_answer_ends_its_task() {
        let (entry, requests) = keeping_with(|method, _| match method {
            "tasks/update" => Answer::Error(-32602, "not that"),
            "tasks/get" => Answer::Result(job_state(
                "input_required",
                json!({"inputRequests": {"who": form("Who are you?")}}),
            )),
            _ => Answer::Result(json!({"resultType": "complete"})),
        });
        let (manager, mut events) = started_hearing(entry);
        let calling = {
            let manager = manager.clone();
            std::thread::spawn(move || run(&manager, JOB_CALL, &CancelToken::new()))
        };
        next_question(&mut events).answer(named("Ada"));
        let outcome = calling.join().unwrap();
        assert!(
            !outcome.ok && outcome.output.contains("not that"),
            "{}",
            outcome.output
        );
        until(|| !seen(&requests, "tasks/cancel").is_empty());
        manager.shutdown();
    }

    /// An answer that doesn't get through is not one that is refused: the
    /// server has it in the end.
    #[test]
    fn an_answer_is_sent_until_it_gets_through() {
        let (tries, had) = (AtomicU32::new(0), AtomicBool::new(false));
        let (entry, requests) = keeping_with(move |method, _| match method {
            "tasks/update" if tries.fetch_add(1, Ordering::Relaxed) <= MAX_REFUSALS => {
                Answer::Nothing
            }
            "tasks/update" => {
                had.store(true, Ordering::Relaxed);
                Answer::Result(json!({"resultType": "complete"}))
            }
            "tasks/get" if had.load(Ordering::Relaxed) => Answer::Result(completed("All done.")),
            "tasks/get" => Answer::Result(job_state(
                "input_required",
                json!({"inputRequests": {"who": form("Who are you?")}}),
            )),
            _ => Answer::Result(json!({"resultType": "complete"})),
        });
        let (manager, mut events) = started_hearing(entry);
        let calling = {
            let manager = manager.clone();
            std::thread::spawn(move || run(&manager, JOB_CALL, &CancelToken::new()))
        };
        next_question(&mut events).answer(named("Ada"));
        let outcome = calling.join().unwrap();
        assert!(
            outcome.ok && outcome.output.contains("All done."),
            "{}",
            outcome.output
        );
        for sent in seen(&requests, "tasks/update") {
            assert_eq!(
                sent["inputResponses"]["who"]["content"],
                json!({"name": "Ada"})
            );
        }
        manager.shutdown();
    }
}
