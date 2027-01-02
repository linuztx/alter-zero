//! The calls a server keeps as tasks (`docs/extensions/mcp-tasks.md`): each
//! is followed on a thread of its own until the server says it is over, what
//! it asks put to the user on the way. The turn that made the call goes on at
//! once, with the task in the background, and its end is told when it comes: to
//! the conversation it was begun in, which keeps a ticket for it and follows it
//! again when it is taken up later. Only a call nobody could tell of it later
//! waits for the end.

use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::background::BackgroundRegistry;
use crate::llm::secret_exec::redact_outcome;
use crate::llm::tools::ToolOutcome;
use crate::mcp::{
    InputRequest, McpTask, McpTaskState, RpcError, parse_task, task_answers, task_params,
};
use crate::secrets::SecretRegistry;
use crate::stream::CancelToken;
use crate::wake::{Bell, Wakes};

use super::super::transport::TransportError;
use super::super::waiting::{Budget, Clock};
use super::catalogs::MAX_OPEN;
use super::requests::{Route, Said};
use super::task_tools::{TASK_KILL_TOOL, TASK_OUTPUT_TOOL};
use super::{Asker, McpCaller, McpEvent, McpManager, ServerState, Unanswered, call_result};

/// The most questions one task may put to the user.
const MAX_QUESTIONS: usize = 16;

/// The most tasks of one server that run at a time. Each has a thread that asks
/// after it, and whether a call becomes one is up to the server.
const MAX_RUNNING: usize = 32;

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

/// How many tasks that are over in the background are kept, the newest, once
/// the app is done with them: each holds what it returned for
/// [`TASK_OUTPUT_TOOL`] to show.
const KEPT: usize = 16;

/// How long a word on a task is waited for before its outcome is given up on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Patience {
    /// From a server that doesn't answer. It may be gone that long and have
    /// the task still.
    pub silence: Duration,
    /// The same with a server that answers, and says it has no such task.
    pub unknown: Duration,
}

impl Default for Patience {
    fn default() -> Self {
        Self {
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
    /// What its server calls it. Empty once it is written down, if one of the
    /// user's secrets is in it.
    pub task: String,
    /// How its server was reached, by which it is told from another that has
    /// its name since: a fingerprint, for an address may hold a key.
    pub connection: String,
    /// When its server says it created the task, in seconds since the epoch,
    /// by which it is told from another with its id
    /// ([`McpTask::was_created`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<u64>,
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
    /// What the user was asked on the way, and how each went.
    pub answers: Option<String>,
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

/// The connection a task is known on, by its generation: the one that began
/// it, or one that has shown since that it has it ([`McpManager::look_at`]).
/// No connection is 0.
type KnownOn = Arc<AtomicU64>;

/// One call a server keeps as a task.
pub(super) struct Job {
    pub ticket: McpTaskTicket,
    known_on: KnownOn,
    pub call: String,
    started: Instant,
    pub message: Option<String>,
    /// Held while the user is asked something. Nothing is timed by it.
    asking: Clock,
    /// What the user was asked on the way, and how each went.
    said: Said,
    /// Did the turn that began it go on without it?
    background: bool,
    /// Tripped once nobody asks after it any more.
    stop: CancelToken,
    pub end: Option<End>,
    /// Does the model know how it ended?
    pub told: bool,
    /// Does the app ([`McpManager::done_with_task`])?
    done_with: bool,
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
    /// A task that runs, its call made at `started` and known on connection
    /// `known_on`, and what its follower needs to know of it.
    fn new(
        ticket: McpTaskTicket,
        known_on: u64,
        started: Instant,
        agent: Option<&str>,
    ) -> (Self, Followed) {
        let (stop, asking) = (CancelToken::new(), Clock::default());
        let known_on = KnownOn::new(known_on.into());
        let followed = Followed {
            ticket: ticket.clone(),
            known_on: Arc::clone(&known_on),
            agent: agent.map(str::to_string),
            stop: stop.clone(),
            asking: asking.clone(),
        };
        let job = Self {
            call: ticket.call(),
            ticket,
            known_on,
            started,
            message: None,
            asking,
            said: Said::default(),
            background: false,
            stop,
            end: None,
            told: false,
            done_with: false,
        };
        (job, followed)
    }

    /// The word that it goes on in the background. The ticket in it is written
    /// down, so an id that holds one of `secrets` stays here.
    fn start(&self, secrets: &SecretRegistry) -> McpEvent {
        let mut ticket = self.ticket.clone();
        if secrets.redact(&ticket.task) != ticket.task {
            ticket.task.clear();
        }
        McpEvent::TaskStarted(McpTaskStart {
            ticket,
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
        self.asking.is_held()
    }

    fn over(&mut self, how: McpTaskOutcome, outcome: ToolOutcome) {
        self.end = Some(End {
            how,
            after: self.started.elapsed(),
            outcome: self.said.told(outcome),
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

    fn of<'a>(&'a self, server: &'a str) -> impl Iterator<Item = &'a Job> {
        self.list
            .iter()
            .filter(move |job| job.ticket.server == server)
    }

    /// Has `server` all the tasks running that it may have?
    fn is_full(&self, server: &str) -> bool {
        self.of(server).filter(|job| job.end.is_none()).count() >= MAX_RUNNING
    }

    /// How many more questions the tasks of `server` may have open.
    fn room_to_ask(&self, server: &str) -> usize {
        let open: usize = self.of(server).map(|job| job.asking.holders()).sum();
        MAX_OPEN.saturating_sub(open)
    }

    /// Let go of the oldest the app is done with, past the [`KEPT`] newest.
    fn trim(&mut self) {
        let done_with = self.list.iter().filter(|job| job.done_with).count();
        let mut excess = done_with.saturating_sub(KEPT);
        self.list.retain(|job| {
            let goes = excess > 0 && job.done_with;
            excess -= usize::from(goes);
            !goes
        });
    }
}

impl Tasks {
    fn lock(&self) -> MutexGuard<'_, Jobs> {
        self.jobs.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Look at the task this app calls `id`.
    pub fn look<T>(&self, id: &str, look: impl FnOnce(&mut Job) -> T) -> Option<T> {
        self.lock().find(id).map(look)
    }

    /// What the model reads in place of a call to a server that has all the
    /// tasks running that it may have.
    pub fn no_room(&self, server: &str) -> Option<ToolOutcome> {
        self.lock().is_full(server).then(|| {
            ToolOutcome::error(format!(
                "the {server} MCP server has {MAX_RUNNING} tasks running, the most there may be, \
                 so this call was not made. Make it again once one is over, or stop one with \
                 {TASK_KILL_TOOL}."
            ))
        })
    }

    /// Have the task this app calls `id`, and keep it no longer.
    fn take(&self, id: &str) -> Option<Job> {
        let mut jobs = self.lock();
        let at = jobs.list.iter().position(|job| job.ticket.id == id)?;
        Some(jobs.list.remove(at))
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
    /// Whether it was the user who ended the wait.
    pub fn wait(
        &self,
        id: &str,
        budget: Option<&Budget<'_>>,
        caller: &McpCaller<'_>,
        keys: Option<&BackgroundRegistry>,
    ) -> bool {
        let bell = Bell::new();
        let waker = bell.waker();
        let _changed = self.changed.arm(&waker);
        let _clock = budget.map(|budget| budget.on_clock(&waker));
        let _cancelled = caller.cancel.wake_on_cancel(&waker);
        let _key = keys.map(|keys| keys.on_background_request(&waker));
        let mut shown = None;
        loop {
            let Some(message) = self.running(id) else {
                return false;
            };
            if let Some(message) = message.filter(|message| shown.as_ref() != Some(message)) {
                if let Some(progress) = caller.progress {
                    progress(&message);
                }
                shown = Some(message);
            }
            if caller.cancel.is_cancelled() {
                return false;
            }
            if keys.is_some_and(BackgroundRegistry::take_background_request) {
                return true;
            }
            if budget.is_some_and(|budget| budget.left().is_zero()) {
                return false;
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
    known_on: KnownOn,
    /// The subagent it runs for, by its type.
    agent: Option<String>,
    stop: CancelToken,
    /// Held while the user is asked something ([`Job::asking`]).
    asking: Clock,
}

impl ServerState {
    /// A server told from any other that goes by its name: how it is
    /// reached, as a [`McpTaskTicket`] keeps it. That is where its
    /// declaration leads on this launch, since a variable in it may lead
    /// elsewhere on another. `None` when it leads nowhere.
    ///
    /// The key it is reached with is left out: another one may be the same
    /// account's, renewed, and that loses nobody their task. Another
    /// account's tasks are told from ours one by one
    /// ([`McpManager::look_at`]).
    pub(super) fn reached_by(&self) -> Option<String> {
        let target = self.resolved.as_ref().ok()?.target();
        Some(crate::trust::fingerprint(target.as_bytes()))
    }
}

impl McpManager {
    /// See to a call that the server at the end of `route`, which the call
    /// went out on, keeps as a task. It has decided that the work goes on in
    /// the background, so the turn goes on at once, and is
    /// told of the end when it comes. A subagent has no later turn to be told
    /// in, and a run with nobody there ends with its answer: their call waits.
    /// So does one whose task is over already, for its result.
    pub(super) fn keep(
        &self,
        route: Route,
        tool: &str,
        task: McpTask,
        caller: &McpCaller<'_>,
    ) -> ToolOutcome {
        let leaves = caller.background.is_some()
            && caller.agent.is_none()
            && self.lock().attended
            && !task.over
            && !caller.cancel.is_cancelled();
        let server = route.server.clone();
        let Some((id, told)) = self.take_on(route, tool, task, caller.agent, leaves) else {
            return ToolOutcome::error(format!(
                "the {server} MCP server has {MAX_RUNNING} tasks running, the most there may be, \
                 so it was told to stop the one it began for this call. What that has done \
                 already stays done."
            ));
        };
        if leaves {
            return ToolOutcome::backgrounded(id, told);
        }
        self.tasks.wait(&id, None, caller, None);
        let Some(job) = self.tasks.take(&id) else {
            return ToolOutcome::error("the task is gone");
        };
        if let Some(end) = job.end {
            return end.outcome;
        }
        // The turn was stopped, and the task with it.
        job.stop.cancel();
        self.say_goodbye(&job.ticket, &job.known_on);
        ToolOutcome::error(Unanswered::Cancelled.for_model(&job.ticket.server, ""))
    }

    /// Start following a task, in the background if the turn `leaves` it
    /// there: what this app calls it, and what the model reads of it then.
    /// `None` when its server has too many running, and is told to stop it:
    /// more calls may have been on their way than there was room for.
    ///
    /// It is the task of the connection its call went out on. There may be
    /// another by now, to another server even: one takes its time to answer.
    fn take_on(
        &self,
        route: Route,
        tool: &str,
        task: McpTask,
        agent: Option<&str>,
        leaves: bool,
    ) -> Option<(String, String)> {
        let mut jobs = self.tasks.lock();
        let too_many = !task.over && jobs.is_full(&route.server);
        let id = loop {
            jobs.made += 1;
            let id = crate::background::fresh_id('m', jobs.made);
            if jobs.find(&id).is_none() {
                break id;
            }
        };
        let ticket = McpTaskTicket {
            id: id.clone(),
            server: route.server,
            tool: tool.to_string(),
            task: task.id,
            connection: route.reached_by,
            created_at: task.created_at,
            started_at: unix_now(),
        };
        let (mut job, followed) = Job::new(ticket, route.generation, Instant::now(), agent);
        if too_many {
            drop(jobs);
            self.say_goodbye(&job.ticket, &job.known_on);
            return None;
        }
        job.message = self.without_secrets(task.message);
        job.background = leaves;
        if leaves {
            self.notify(job.start(&self.secrets));
        }
        let told = handed_over(&job);
        jobs.list.push(job);
        drop(jobs);
        self.have_followed(followed);
        Some((id, told))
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
            let (mut job, followed) = Job::new(ticket, 0, started, None);
            job.background = true;
            let start = job.start(&self.secrets);
            self.tasks.lock().list.push(job);
            self.notify(start);
            self.have_followed(followed);
        }
    }

    /// Does the server's name lead to another one than has the task, which
    /// is told nothing of it?
    fn has_moved(&self, ticket: &McpTaskTicket) -> bool {
        let inner = self.lock();
        let mut named = inner.servers.iter();
        named
            .find(|state| state.entry.name == ticket.server)
            .and_then(ServerState::reached_by)
            .is_some_and(|reached_by| reached_by != ticket.connection)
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
            (job.ticket.clone(), Arc::clone(&job.known_on))
        };
        self.tasks.changed.ring();
        self.say_goodbye(&stopped.0, &stopped.1);
        true
    }

    /// Stop every task and forget them all: the conversation they were for
    /// is gone, and nobody is told of them any more.
    pub fn stop_all_tasks(&self) {
        let forgotten = std::mem::take(&mut self.tasks.lock().list);
        for job in &forgotten {
            job.stop.cancel();
            if job.end.is_none() {
                self.say_goodbye(&job.ticket, &job.known_on);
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

    /// The app has seen to the end of task `id` ([`McpEvent::TaskEnded`]).
    /// What it returned is still there for [`TASK_OUTPUT_TOOL`] to show, until
    /// newer ones take its place. Never before: any number may be over by the
    /// time the app comes to the first of them.
    pub fn done_with_task(&self, id: &str) {
        let mut jobs = self.tasks.lock();
        if let Some(job) = jobs.find(id).filter(|job| job.end.is_some()) {
            job.done_with = true;
        }
        jobs.trim();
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
                    answers: end.outcome.note.clone(),
                },
            });
        }
    }

    /// Tell a task's server that nobody wants it any more, once it can be
    /// reached. Whether it stops is the server's to say, and nobody waits to
    /// hear.
    fn say_goodbye(&self, ticket: &McpTaskTicket, known_on: &KnownOn) {
        let (manager, ticket) = (self.clone(), ticket.clone());
        let known_on = Arc::clone(known_on);
        self.tasks.begin_goodbye();
        std::thread::spawn(move || {
            let cancel = CancelToken::new();
            let until = Instant::now() + GOODBYE_TIMEOUT;
            let route = loop {
                match manager.way_to(&ticket) {
                    Err(Lost::Unanswered(_)) if Instant::now() < until => {
                        std::thread::sleep(GOODBYE_RETRY);
                    }
                    way => break way,
                }
            };
            if let Ok(mut route) = route {
                route.timeout = GOODBYE_TIMEOUT;
                if manager.look_at(&ticket, &known_on, &route, &cancel).is_ok() {
                    let params = task_params(&ticket.task);
                    let _ = manager.say(&route, "tasks/cancel", &params, &cancel);
                }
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
        // Since when it has said, each time it was asked, that it has no
        // such task.
        let mut denied: Option<Instant> = None;
        let mut poll = crate::mcp::TASK_POLL;
        while !followed.stop.is_cancelled() {
            let end = match questions
                .hand_back()
                .and_then(|()| self.ask_after(followed))
            {
                Ok(task) => {
                    heard = Instant::now();
                    denied = None;
                    poll = task.poll;
                    self.heard_of(followed, task, &mut questions)
                }
                Err(Lost::Refused(why)) => Some(self.give_up(followed, &why)),
                Err(Lost::Nameless) => Some(unknown(
                    "the task's id holds one of the user's secrets and wasn't written down",
                )),
                Err(Lost::Moved) => {
                    let server = &followed.ticket.server;
                    let what = format!("the {server} MCP server is another one by now");
                    Some(unknown(&what))
                }
                Err(Lost::Another) => {
                    let server = &followed.ticket.server;
                    let what = format!(
                        "the {server} MCP server may have given the task's id to another by now"
                    );
                    Some(unknown(&what))
                }
                Err(Lost::Unanswered(unanswered)) => {
                    let now = Instant::now();
                    denied = denial(&unanswered).map(|_| denied.unwrap_or(now));
                    self.lost(followed, &unanswered, now - denied.unwrap_or(heard))
                }
            };
            // Left meanwhile, it may have another follower by now.
            if let Some((how, outcome)) = end.filter(|_| !followed.stop.is_cancelled()) {
                return self.finish(&followed.ticket.id, how, outcome);
            }
            bell.wait(Some(poll));
        }
    }

    /// One question about a task.
    fn ask_after(&self, followed: &Followed) -> Result<McpTask, Lost> {
        let route = self.way_to(&followed.ticket)?;
        self.look_at(&followed.ticket, &followed.known_on, &route, &followed.stop)
    }

    /// The connection there is now to the server that has a task.
    fn way_to(&self, ticket: &McpTaskTicket) -> Result<Route, Lost> {
        if ticket.task.is_empty() {
            return Err(Lost::Nameless);
        }
        if self.has_moved(ticket) {
            return Err(Lost::Moved);
        }
        Ok(self.route(&ticket.server)?)
    }

    /// What the server at the end of `route` says of a task.
    ///
    /// Its id alone doesn't make it the one it was. With another key or
    /// sign-in the same address leads to another account, and a server that
    /// is started again may count its tasks from one. So what has the id must
    /// have been created when it was. Where a server doesn't say, only the
    /// connection it is known on will do.
    ///
    /// Nothing is said to a task, neither an answer nor to stop, that wasn't
    /// looked at just before: a connection doesn't show that a remote server
    /// was started again behind it.
    fn look_at(
        &self,
        ticket: &McpTaskTicket,
        known_on: &KnownOn,
        route: &Route,
        cancel: &CancelToken,
    ) -> Result<McpTask, Lost> {
        let answer = self.say(route, "tasks/get", &task_params(&ticket.task), cancel)?;
        let task = parse_task(&answer).and_then(|task| {
            if task.id == ticket.task {
                Ok(task)
            } else {
                Err("the server answered about another task".to_string())
            }
        });
        let task = task.map_err(|why| Unanswered::Failed(TransportError::Failed(why)))?;
        let known = known_on.load(Ordering::Relaxed) == route.generation;
        if !task.was_created(ticket.created_at).unwrap_or(known) {
            return Err(Lost::Another);
        }
        known_on.store(route.generation, Ordering::Relaxed);
        Ok(task)
    }

    /// One request about a task.
    fn say(
        &self,
        route: &Route,
        method: &str,
        params: &Value,
        cancel: &CancelToken,
    ) -> Result<Value, Unanswered> {
        self.send(route, cancel, &mut |transport| {
            transport.request(method, params.clone(), route.timeout, cancel)
        })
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
        self.say_goodbye(&followed.ticket, &followed.known_on);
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
        let (limit, what) = match (unanswered, denial(unanswered)) {
            (Unanswered::Cancelled, _) => return None,
            (_, Some(error)) => (
                patience.unknown,
                format!("the {server} MCP server no longer knows the task ({error})"),
            ),
            (_, None) => (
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

/// What a server says that answers, and has no such task.
fn denial(unanswered: &Unanswered) -> Option<&RpcError> {
    match unanswered {
        Unanswered::Failed(TransportError::Rpc(error)) if error.code == -32602 => Some(error),
        _ => None,
    }
}

/// Why a question about a task got no answer.
enum Lost {
    Unanswered(Unanswered),
    /// Its id wasn't kept.
    Nameless,
    /// Its server's name leads to another one.
    Moved,
    /// What has its id may be another task.
    Another,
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
         are notified with its result when it is over, so don't make the call again: go on with \
         what doesn't need it, or end the turn. If you need the result to continue, \
         {TASK_OUTPUT_TOOL} with `wait` waits for it. {TASK_KILL_TOOL} stops it.",
        job.ticket.server, job.ticket.id
    )
}

/// The task that [`handed_over`] names, read back from the result of its call:
/// what auto mode's reviewer knows it by when it ends
/// (`docs/tools/permissions.md` *The session so far*).
pub(crate) fn handed_over_task(told: &str) -> Option<&str> {
    let (_, named) = told.split_once(" goes on in the background: ")?;
    named.split_once('.').map(|(id, _)| id)
}

/// What a task asks the user while it runs: each question once, whatever the
/// server goes on listing, and taken back when the task no longer waits for
/// it. One that was taken back unanswered is put again if the task comes to
/// wait for it again: its key stands for the same question as long as the task
/// runs. The user is asked on a thread of their own, so the task is asked
/// after meanwhile.
struct Questions<'a> {
    manager: &'a McpManager,
    of: &'a Followed,
    /// Rung as an answer comes in.
    bell: Bell,
    /// What the task waits for, by its key, as it last said.
    waits_for: HashSet<String>,
    /// What takes back each question it has waited for ever since it was put.
    open: Vec<(String, CancelToken)>,
    /// What was put to the user and hasn't come back unanswered.
    put: HashSet<String>,
    /// How many times one was put.
    times: usize,
    refusals: u32,
    /// What came of those that are over, till it is seen to.
    outcome: Arc<Mutex<Asked>>,
}

/// What came of questions that were put to the user, by their keys.
#[derive(Default)]
struct Asked {
    /// The answers the server hasn't got yet.
    ready: Map<String, Value>,
    /// Taken back with no answer.
    unanswered: Vec<String>,
}

impl<'a> Questions<'a> {
    fn new(manager: &'a McpManager, of: &'a Followed, bell: Bell) -> Self {
        Self {
            manager,
            of,
            bell,
            waits_for: HashSet::new(),
            open: Vec::new(),
            put: HashSet::new(),
            times: 0,
            refusals: 0,
            outcome: Arc::default(),
        }
    }

    fn outcome(&self) -> MutexGuard<'_, Asked> {
        self.outcome.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The task waits for these now, and for nothing else: put what is new
    /// among them to the user.
    ///
    /// # Errors
    /// What it wants that this app can't ask for.
    fn put(&mut self, wanted: Vec<InputRequest>) -> Result<(), String> {
        self.wait_for(&wanted);
        self.take_back(|key| !self.waits_for.contains(key));
        self.open.retain(|(key, _)| self.waits_for.contains(key));
        let unanswered = std::mem::take(&mut self.outcome().unanswered);
        self.put.retain(|key| !unanswered.contains(key));
        let mut new = wanted;
        new.retain(|request| !self.put.contains(&request.key));
        if new.is_empty() {
            return Ok(());
        }
        if self.times + new.len() > MAX_QUESTIONS {
            return Err(format!("more than {MAX_QUESTIONS} questions"));
        }
        let mut questions = self.manager.questions_in(new, CancelToken::new)?;
        let asking: Vec<_> = {
            let jobs = self.manager.tasks.lock();
            // The others are put once there is room: the server goes on
            // listing them.
            questions.truncate(jobs.room_to_ask(&self.of.ticket.server));
            questions.iter().map(|_| self.of.asking.hold()).collect()
        };
        if questions.is_empty() {
            return Ok(());
        }
        self.times += questions.len();
        let keys: Vec<String> = questions.iter().map(|asked| asked.key.clone()).collect();
        self.put.extend(keys.iter().cloned());
        let tokens = questions.iter().map(|asked| asked.taken_back.clone());
        self.open.extend(keys.iter().cloned().zip(tokens));
        let (manager, bell) = (self.manager.clone(), self.bell.clone());
        let (ticket, agent) = (self.of.ticket.clone(), self.of.agent.clone());
        let stop = self.of.stop.clone();
        let outcome = Arc::clone(&self.outcome);
        std::thread::spawn(move || {
            let asker = Asker::new(agent.as_deref(), &ticket.tool, &stop);
            let answers = manager.put_all(&ticket.server, questions, &asker);
            manager
                .tasks
                .look(&ticket.id, |job| job.said.extend(asker.into_said()));
            if let Ok(answers) = answers {
                let mut outcome = outcome.lock().unwrap_or_else(PoisonError::into_inner);
                let unanswered = keys.into_iter().filter(|key| !answers.contains_key(key));
                outcome.unanswered.extend(unanswered);
                outcome.ready.extend(answers);
            }
            drop(asking);
            bell.ring();
        });
        Ok(())
    }

    fn wait_for(&mut self, wanted: &[InputRequest]) {
        self.waits_for = wanted.iter().map(|request| request.key.clone()).collect();
    }

    /// The answers there are to what the task waits for. Any other stays: it
    /// may come to wait for that again, and the user has answered it.
    fn take_ready(&self) -> Map<String, Value> {
        let ready = &mut self.outcome().ready;
        let all = std::mem::take(ready).into_iter();
        let (wanted, other) = all.partition(|(key, _)| self.waits_for.contains(key));
        *ready = other;
        wanted
    }

    /// Take back what is open and `goes`, the last first: the next would be
    /// put as soon as the one before it is gone.
    fn take_back(&self, goes: impl Fn(&String) -> bool) {
        for (_, taken_back) in self.open.iter().rev().filter(|(key, _)| goes(key)) {
            taken_back.cancel();
        }
    }

    /// Give the server the answers it hasn't got and, by the look right
    /// before, still waits for. One that couldn't be asked gets them next
    /// time.
    ///
    /// # Errors
    /// It has refused them too often, or there is no saying that it has the
    /// task.
    fn hand_back(&mut self) -> Result<(), Lost> {
        let mut wanted = self.waits_for.iter();
        if !wanted.any(|key| self.outcome().ready.contains_key(key)) {
            return Ok(());
        }
        let (manager, of) = (self.manager, self.of);
        let ticket = &of.ticket;
        let route = manager.way_to(ticket)?;
        let task = manager.look_at(ticket, &of.known_on, &route, &of.stop)?;
        self.wait_for(match &task.state {
            McpTaskState::InputRequired(wanted) => wanted,
            _ => &[],
        });
        let ready = self.take_ready();
        if ready.is_empty() {
            return Ok(());
        }
        let params = task_answers(&ticket.task, &ready);
        let Err(unanswered) = manager.say(&route, "tasks/update", &params, &of.stop) else {
            return Ok(());
        };
        self.outcome().ready.extend(ready);
        if let Unanswered::Failed(TransportError::Rpc(error)) = &unanswered {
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
        self.take_back(|_| true);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex, PoisonError};
    use std::time::Duration;

    use serde_json::{Map, Value, json};

    use tokio::sync::mpsc::UnboundedReceiver;

    use super::super::fixture::{
        Answer, JOB_CALL, Requests, board, completed, form, handed_over, handing, handing_once,
        job_call, job_state, keeping, keeping_with, named, next_end, next_event, next_question,
        next_start, page, pin, run, run_asked, run_in_turn, seen, started, started_hearing,
        started_keeping, until, working,
    };
    use super::super::tests::{http_entry, manager_with, wait_connected};
    use super::super::{McpCaller, McpEvent, McpQuestion, McpSources};
    use super::*;
    use crate::mcp::{McpScope, McpServerConfig, McpServerEntry, McpServerStatus};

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
            manager.set_patience(Patience { silence, unknown });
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

    /// The while a server gets to know a task again begins as it says that it
    /// doesn't, whether it could not be asked before that or did know it.
    #[test]
    fn a_server_has_its_time_to_know_a_task_from_when_it_says_it_does_not() {
        let unknown = Duration::from_millis(300);
        for away in [true, false] {
            let meanwhile = move || match away {
                true => Answer::Error(-32000, "away"),
                false => Answer::Result(working("Half way")),
            };
            let said = Mutex::new((0, Instant::now()));
            let (entry, requests) = keeping_with(move |_, _| {
                let mut said = said.lock().unwrap_or_else(PoisonError::into_inner);
                let (at, since) = *said;
                let (next, answer) = match at {
                    0 => (1, Answer::Error(-32602, "not here")),
                    // Then for longer than it has to know the task.
                    1 => (2, meanwhile()),
                    2 if since.elapsed() < unknown => (2, meanwhile()),
                    2 => (3, Answer::Error(-32602, "not here yet")),
                    _ => (3, Answer::Result(completed("All done."))),
                };
                *said = (next, if at == 1 { Instant::now() } else { since });
                answer
            });
            let manager = started(entry);
            manager.set_patience(Patience {
                unknown,
                ..Patience::default()
            });
            let outcome = run(&manager, JOB_CALL, &CancelToken::new());
            assert_eq!(
                (outcome.ok, outcome.output.as_str()),
                (true, "All done."),
                "away: {away}"
            );
            assert_eq!(seen(&requests, "tools/call").len(), 1, "never made again");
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

    /// The server has decided that the work goes on without the call. The
    /// turn doesn't wait to see how long it takes.
    #[test]
    fn a_task_goes_on_in_the_background_at_once() {
        let over = Arc::new(AtomicBool::new(false));
        let (entry, _) = {
            let over = Arc::clone(&over);
            keeping_with(move |_, _| {
                Answer::Result(if over.load(Ordering::Relaxed) {
                    completed("All done.")
                } else {
                    working("Queued")
                })
            })
        };
        let (manager, mut events) = started_hearing(entry);
        let (board, cancel) = (board(), CancelToken::new());
        // A call that is waited for shows what the server says, from the
        // first word on.
        let waited = std::cell::Cell::new(false);
        let progress = |_: &str| waited.set(true);
        let outcome = manager.call_tool(
            &job_call(),
            &McpCaller {
                background: Some(&board),
                progress: Some(&progress),
                ..McpCaller::new(None, &cancel)
            },
        );
        assert!(!waited.get(), "it was waited for");
        assert!(outcome.ok);
        let id = outcome.background.expect("it goes on in the background");
        assert!(id.starts_with('m') && id.len() == 9, "{id}");
        for part in [
            id.as_str(),
            "jobs",
            "Queued",
            "end the turn",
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
        assert_eq!(start.message.as_deref(), Some("Queued"));
        over.store(true, Ordering::Relaxed);
        let (ended, end) = next_end(&mut events);
        assert_eq!(ended, id);
        assert_eq!(
            (end.how, end.text.as_str()),
            (McpTaskOutcome::Done, "All done.")
        );
        manager.shutdown();
    }

    /// A server may answer with a task that is over already. Nothing of it
    /// goes on, so its result is the call's own.
    #[test]
    fn a_task_that_is_over_from_the_start_never_leaves_its_call() {
        let (entry, _) = handing(job_state("completed", json!({})), |_, _| {
            Answer::Result(completed("All done."))
        });
        let (manager, mut events) = started_hearing(entry);
        let outcome = run_in_turn(&manager, &board(), &CancelToken::new());
        assert_eq!(
            (outcome.background, outcome.output.as_str()),
            (None, "All done.")
        );
        manager.shutdown();
        assert!(!std::iter::from_fn(|| events.try_recv().ok()).any(tells_of_a_task));
    }

    /// Stopped just as the server answers, the turn doesn't go on, and nor
    /// does what it began.
    #[test]
    fn a_turn_that_was_stopped_leaves_no_task_behind() {
        let (entry, requests) = keeping(vec![working("Half way")]);
        let manager = started(entry);
        let (board, cancel) = (board(), CancelToken::new());
        cancel.cancel();
        let caller = McpCaller {
            background: Some(&board),
            ..McpCaller::new(None, &cancel)
        };
        let task = parse_task(&working("Queued")).expect("a task");
        let route = manager.route("jobs").expect("it is connected");
        let outcome = manager.keep(route, "echo", task, &caller);
        assert_eq!(
            (outcome.ok, outcome.output.as_str()),
            (false, "tool call cancelled")
        );
        until(|| !seen(&requests, "tasks/cancel").is_empty());
        manager.shutdown();
    }

    /// Each has a thread that asks after it. A call too many isn't made, and
    /// one that was on its way when there came to be so many is stopped.
    #[test]
    fn a_server_has_only_so_many_tasks_running() {
        let (entry, requests) = keeping(vec![working("At work")]);
        let manager = started(entry);
        let board = board();
        let running: Vec<_> = (0..MAX_RUNNING)
            .map(|_| handed_over(&manager, &board))
            .collect();
        let outcome = run_in_turn(&manager, &board, &CancelToken::new());
        assert!(!outcome.ok && outcome.background.is_none());
        let says = |what: &str| {
            assert!(outcome.output.contains(what), "{what}: {}", outcome.output);
        };
        says(&format!("{MAX_RUNNING} tasks"));
        says("was not made");
        says(TASK_KILL_TOOL);
        assert_eq!(seen(&requests, "tools/call").len(), MAX_RUNNING);

        let route = manager.route("jobs").expect("connected");
        let task = parse_task(&working("At work")).expect("a task");
        let cancel = CancelToken::new();
        let caller = McpCaller {
            background: Some(&board),
            ..McpCaller::new(None, &cancel)
        };
        let late = manager.keep(route, "echo", task, &caller);
        assert!(!late.ok && late.background.is_none());
        assert!(late.output.contains("told to stop"), "{}", late.output);
        until(|| !seen(&requests, "tasks/cancel").is_empty());

        manager.stop_task(&running[0]);
        handed_over(&manager, &board);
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
            &job_call(),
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
                let caller = McpCaller {
                    progress: Some(&progress),
                    ..McpCaller::new(None, &cancel)
                };
                assert!(manager.call_tool(&job_call(), &caller).ok);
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

    /// Is it word of a task in the background?
    fn tells_of_a_task(event: McpEvent) -> bool {
        matches!(
            event,
            McpEvent::TaskStarted(_) | McpEvent::TaskNews { .. } | McpEvent::TaskEnded { .. }
        )
    }

    /// Nobody comes back to a subagent, or to a run with nobody there, and
    /// with no background there is nowhere to leave one. The end is the
    /// call's own result then, and told once.
    #[test]
    fn only_a_turn_with_someone_there_leaves_a_task_behind() {
        let board = board();
        for (agent, attended, background) in [
            (Some("explore"), true, Some(&board)),
            (None, false, Some(&board)),
            (None, true, None),
        ] {
            let (entry, _) = keeping(vec![working("Half way"), completed("All done.")]);
            let (manager, mut events) = started_hearing(entry);
            if !attended {
                manager.set_unattended();
            }
            let cancel = CancelToken::new();
            let outcome = manager.call_tool(
                &job_call(),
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
            assert!(!std::iter::from_fn(|| events.try_recv().ok()).any(tells_of_a_task));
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
        // One may have been on its way.
        assert!(
            seen(&requests, "tasks/get").len() <= asked + 1,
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
        for id in ids.iter().rev() {
            manager.done_with_task(id);
        }
        let kept: Vec<&String> = ids
            .iter()
            .filter(|id| manager.task_call(id).is_some())
            .collect();
        let expected: Vec<&String> = ids[..1].iter().chain(&ids[2..]).collect();
        assert_eq!(kept, expected, "all but the first that ended");
        manager.shutdown();
    }

    /// More of them than are kept may be over before the app has taken in the
    /// word of any, as when it takes up a conversation that began them long
    /// ago. It tells of each, one after the other.
    #[test]
    fn an_end_the_app_has_yet_to_take_in_is_kept() {
        let (entry, _) = keeping(vec![working("Half way"), completed("All done.")]);
        let ticket = left_behind(&entry);
        let tickets: Vec<McpTaskTicket> = (0..KEPT + 4)
            .map(|n| McpTaskTicket {
                id: format!("m{n:08}"),
                ..ticket.clone()
            })
            .collect();
        let (manager, mut events) = started_hearing(entry);
        manager.follow_tasks(tickets.clone());
        for _ in &tickets {
            next_end(&mut events);
        }
        for ticket in &tickets {
            assert!(manager.task_call(&ticket.id).is_some(), "{}", ticket.id);
            manager.done_with_task(&ticket.id);
        }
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

    /// A task's id is its server's to choose, and it can choose a value the
    /// call handed it. That isn't written down with the conversation, so
    /// nobody can ask after the task once the app has quit.
    #[test]
    fn a_task_id_with_a_secret_in_it_is_not_kept() {
        let named_so = |mut state: Value| {
            state["taskId"] = json!("job-hunter22");
            state
        };
        let (entry, requests) = handing(named_so(working("Queued")), move |_, _| {
            Answer::Result(named_so(working("Half way")))
        });
        let (manager, mut events) = started_keeping(pin("hunter22"), entry.clone());
        handed_over(&manager, &board());
        let ticket = next_start(&mut events).ticket;
        let kept = serde_json::to_string(&ticket).expect("a record");
        assert!(!kept.contains("hunter22"), "{kept}");
        // Its server is asked after it by its id as long as the app is there.
        until(|| !seen(&requests, "tasks/get").is_empty());
        assert_eq!(seen(&requests, "tasks/get")[0]["taskId"], "job-hunter22");
        manager.shutdown();

        let asked = seen(&requests, "tasks/get").len();
        let (manager, mut events) = started_keeping(pin("hunter22"), entry);
        manager.follow_tasks(vec![ticket.clone()]);
        assert_eq!(next_start(&mut events).ticket, ticket);
        let (id, end) = next_end(&mut events);
        assert_eq!((&id, end.how), (&ticket.id, McpTaskOutcome::Unknown));
        assert!(end.text.contains("secret"), "{}", end.text);
        assert_eq!(seen(&requests, "tasks/get").len(), asked);
        manager.shutdown();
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
        let (manager, mut events) = manager_with(vec![entry]);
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

    /// A launch that has `declared`, whose address is a variable, lead to
    /// the server of `entry`.
    fn launched(
        declared: &McpServerEntry,
        entry: &McpServerEntry,
    ) -> (McpManager, UnboundedReceiver<McpEvent>) {
        let (manager, events) = manager_with(vec![declared.clone()]);
        {
            let mut inner = manager.lock();
            let server = &mut inner.servers[0];
            assert!(server.resolved.is_err(), "nothing sets it here");
            server.resolved = Ok(entry.config.clone());
            server.status = McpServerStatus::Pending;
        }
        manager.start_connections();
        wait_connected(&manager, &declared.name);
        (manager, events)
    }

    /// What a server calls its task is nothing to another server, whatever
    /// name it goes by here — and however alike the two are declared.
    #[test]
    fn a_task_is_no_other_servers() {
        let declared = http_entry("jobs", "${ALTER_ZERO_TEST_NOT_SET}/mcp", None);
        for alike in [false, true] {
            let start = |entry: &McpServerEntry| {
                if alike {
                    launched(&declared, entry)
                } else {
                    started_hearing(entry.clone())
                }
            };
            let (entry, _) = keeping(vec![working("Half way")]);
            let (manager, mut events) = start(&entry);
            handed_over(&manager, &board());
            let ticket = next_start(&mut events).ticket;
            manager.shutdown();

            let (other, requests) = keeping(vec![completed("Not yours")]);
            let (manager, mut events) = start(&other);
            manager.follow_tasks(vec![ticket.clone()]);
            let (ended, end) = next_end(&mut events);
            assert_eq!(
                (ended, end.how),
                (ticket.id.clone(), McpTaskOutcome::Unknown),
                "declared alike: {alike}"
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
    }

    /// A server that has `ours` until `taken` is set, and from then on `other`,
    /// created at another time, under the same id.
    fn taken_over(
        taken: &Arc<AtomicBool>,
        ours: Value,
        other: Value,
    ) -> (McpServerEntry, Requests) {
        let taken = Arc::clone(taken);
        keeping_with(move |method, _| {
            Answer::Result(match method {
                "tasks/get" if taken.load(Ordering::Relaxed) => other.clone(),
                "tasks/get" => ours.clone(),
                _ => json!({"resultType": "complete"}),
            })
        })
    }

    /// `task`, created `at` another time than the fixture's.
    fn created(mut task: Value, at: Value) -> Value {
        task["createdAt"] = at;
        task
    }

    /// What `manager` has with its server is over, down to the last question
    /// on its way. Then `meanwhile` happens, and it connects again.
    fn connected_anew(manager: &McpManager, meanwhile: impl FnOnce()) {
        let old = manager.route("jobs").unwrap().transport;
        manager.set_disabled("jobs", true).unwrap();
        until(|| Arc::strong_count(&old) == 1);
        meanwhile();
        manager.set_disabled("jobs", false).unwrap();
    }

    /// The same address leads to another account with another key or sign-in,
    /// and a server that is started again may count its tasks from one. What
    /// has the id then is not the task, unless it was created when that was.
    #[test]
    fn a_task_with_its_id_may_be_another_one() {
        for at in [json!("2026-12-27T08:30:00Z"), Value::Null] {
            for resumed in [true, false] {
                let taken = Arc::new(AtomicBool::new(false));
                let (entry, requests) = taken_over(
                    &taken,
                    working("Half way"),
                    created(completed("Not yours"), at.clone()),
                );
                let take = || taken.store(true, Ordering::Relaxed);
                let (manager, mut events, ticket) = if resumed {
                    let ticket = left_behind(&entry);
                    take();
                    let (manager, events) = started_hearing(entry);
                    manager.follow_tasks(vec![ticket.clone()]);
                    (manager, events, ticket)
                } else {
                    let (manager, mut events) = started_hearing(entry);
                    handed_over(&manager, &board());
                    let ticket = next_start(&mut events).ticket;
                    connected_anew(&manager, take);
                    (manager, events, ticket)
                };
                let (ended, end) = next_end(&mut events);
                let case = format!("created at {at}, resumed: {resumed}");
                assert_eq!(
                    (ended, end.how),
                    (ticket.id.clone(), McpTaskOutcome::Unknown),
                    "{case}"
                );
                assert!(end.text.contains("the task's id"), "{case}: {}", end.text);
                assert!(!end.text.contains("Not yours"), "{case}: {}", end.text);
                // Nor is that one told to stop.
                manager.follow_tasks(vec![ticket.clone()]);
                manager.stop_task(&ticket.id);
                manager.shutdown();
                assert!(seen(&requests, "tasks/cancel").is_empty(), "{case}");
            }
        }
    }

    /// Another key to the same account, a renewed one, costs nobody their
    /// task.
    #[test]
    fn a_task_is_followed_with_another_key() {
        let (mut entry, requests) = keeping(vec![working("Half way"), completed("All done.")]);
        let ticket = left_behind(&entry);
        let McpServerConfig::Http { headers, .. } = &mut entry.config else {
            panic!("a remote server");
        };
        headers.insert("X-Api-Key".to_string(), "renewed".to_string());
        let (manager, mut events) = started_hearing(entry);
        manager.follow_tasks(vec![ticket.clone()]);
        let (ended, end) = next_end(&mut events);
        assert_eq!(
            (ended, end.how, end.text.as_str()),
            (ticket.id, McpTaskOutcome::Done, "All done.")
        );
        assert_eq!(seen(&requests, "tools/call").len(), 1, "never made again");
        manager.shutdown();
    }

    /// A connection that has shown once that it has the task is as good as the
    /// one that began it.
    #[test]
    fn a_task_is_looked_at_once_to_know_it_again() {
        let looks = Arc::new(AtomicUsize::new(0));
        let back = Arc::new(AtomicBool::new(false));
        let (entry, requests) = {
            let (looks, back) = (Arc::clone(&looks), Arc::clone(&back));
            keeping_with(move |method, _| {
                let look = method == "tasks/get" && back.load(Ordering::Relaxed);
                Answer::Result(
                    match looks.fetch_add(usize::from(look), Ordering::Relaxed) {
                        0 => working("Half way"),
                        _ => created(working("Nearly there"), Value::Null),
                    },
                )
            })
        };
        let (manager, _events) = started_hearing(entry);
        let id = handed_over(&manager, &board());
        connected_anew(&manager, || back.store(true, Ordering::Relaxed));
        until(|| {
            let nearly = |job: &mut Job| job.message.as_deref() == Some("Nearly there");
            manager.tasks.look(&id, nearly) == Some(true)
        });
        manager.stop_task(&id);
        until(|| !seen(&requests, "tasks/cancel").is_empty());
        manager.shutdown();
    }

    /// The connection that began a task is enough to know it by, where its
    /// server says nothing of the time.
    #[test]
    fn a_task_is_known_on_the_connection_that_began_it() {
        let (entry, _) = keeping(vec![
            created(working("Half way"), Value::Null),
            created(completed("All done."), Value::Null),
        ]);
        let manager = started(entry);
        let outcome = run(&manager, JOB_CALL, &CancelToken::new());
        assert_eq!((outcome.ok, outcome.output.as_str()), (true, "All done."));
        manager.shutdown();
    }

    /// A remote server can be started again behind a connection that shows
    /// nothing of it, and count its tasks from one once more.
    #[test]
    fn a_task_is_told_from_another_on_its_own_connection() {
        let another = json!("2026-12-27T08:30:00Z");
        for states in [
            vec![
                working("Half way"),
                created(completed("Someone else's report"), another.clone()),
            ],
            vec![created(working("Someone else's step"), another.clone())],
        ] {
            let (entry, requests) = keeping(states);
            let (manager, mut events) = started_hearing(entry);
            let id = handed_over(&manager, &board());
            let (ended, end) = next_end(&mut events);
            assert_eq!((&ended, end.how), (&id, McpTaskOutcome::Unknown));
            assert!(
                end.text.contains("the task's id to another"),
                "{}",
                end.text
            );
            assert!(!end.text.contains("Someone else's"), "{}", end.text);
            // Nor is that one told to stop.
            manager.shutdown();
            assert!(seen(&requests, "tasks/cancel").is_empty());
        }
    }

    /// A call to `entry`'s server, which answers it once `free` is set, and
    /// what comes of it when `meanwhile` happens before that.
    fn called_across(
        entry: McpServerEntry,
        requests: &Requests,
        free: &AtomicBool,
        meanwhile: impl FnOnce(&McpManager),
    ) -> (McpManager, McpTaskTicket, McpTaskEnd) {
        let (manager, mut events) = started_hearing(entry);
        let calling = {
            let manager = manager.clone();
            std::thread::spawn(move || handed_over(&manager, &board()))
        };
        until(|| !seen(requests, "tools/call").is_empty());
        meanwhile(&manager);
        wait_connected(&manager, "jobs");
        free.store(true, Ordering::Relaxed);
        let id = calling.join().unwrap();
        let ticket = next_start(&mut events).ticket;
        let (ended, end) = next_end(&mut events);
        assert_eq!((&ticket.id, &ended), (&id, &id));
        (manager, ticket, end)
    }

    /// Wait for `free`, as a server does that takes its time with a call.
    fn once(free: &Arc<AtomicBool>) -> impl Fn() + Send + Sync + 'static {
        let free = Arc::clone(free);
        move || until(|| free.load(Ordering::Relaxed))
    }

    /// A server that takes its time may be connected again before it answers
    /// a call. The task is the old connection's, and what has its id on the
    /// new one is made sure of as after any other reconnect.
    #[test]
    fn a_task_is_known_on_the_connection_its_call_went_out_on() {
        for (at, how, text) in [
            (
                json!("2026-12-27T08:30:00Z"),
                McpTaskOutcome::Unknown,
                "the task's id",
            ),
            (Value::Null, McpTaskOutcome::Unknown, "the task's id"),
            (
                working("")["createdAt"].clone(),
                McpTaskOutcome::Done,
                "What it came to",
            ),
        ] {
            let free = Arc::new(AtomicBool::new(false));
            let now = created(completed("What it came to"), at.clone());
            let (entry, requests) = handing_once(once(&free), working("Queued"), move |_, _| {
                Answer::Result(now.clone())
            });
            let (manager, ticket, end) =
                called_across(entry, &requests, &free, |manager| manager.reconnect("jobs"));
            assert_eq!(end.how, how, "created at {at}: {}", end.text);
            assert!(end.text.contains(text), "created at {at}: {}", end.text);
            if how == McpTaskOutcome::Unknown {
                // Nor is that one told to stop.
                manager.follow_tasks(vec![ticket.clone()]);
                manager.stop_task(&ticket.id);
            }
            manager.shutdown();
            assert!(
                seen(&requests, "tasks/cancel").is_empty(),
                "created at {at}"
            );
        }
    }

    /// Its name may lead to another server before it answers a call. That one
    /// is told nothing of the task.
    #[test]
    fn a_task_is_no_business_of_a_server_put_in_its_place() {
        let free = Arc::new(AtomicBool::new(false));
        let (entry, requests) = handing_once(once(&free), working("Queued"), |_, _| {
            Answer::Result(working("Half way"))
        });
        let (mut other, others) = keeping(vec![completed("Not yours")]);
        other.scope = McpScope::Project;
        let (manager, ticket, end) = called_across(entry, &requests, &free, |manager| {
            manager.refresh_servers(Ok(McpSources {
                entries: vec![other],
                ..Default::default()
            }));
        });
        assert_eq!(end.how, McpTaskOutcome::Unknown, "{}", end.text);
        assert!(end.text.contains("another one by now"), "{}", end.text);
        manager.follow_tasks(vec![ticket.clone()]);
        manager.stop_task(&ticket.id);
        manager.shutdown();
        for method in ["tasks/get", "tasks/cancel"] {
            assert!(seen(&others, method).is_empty(), "{method}");
        }
    }

    /// Stopped before it was asked after again, it is made sure of first.
    #[test]
    fn a_task_is_made_sure_of_before_it_is_stopped() {
        let (entry, requests) = keeping(vec![working("Half way")]);
        let ticket = left_behind(&entry);
        let (manager, _events) = manager_with(vec![entry]);
        manager.follow_tasks(vec![ticket.clone()]);
        assert!(manager.stop_task(&ticket.id));
        manager.start_connections();
        until(|| !seen(&requests, "tasks/cancel").is_empty());
        manager.shutdown();
        let requests = requests.lock().unwrap_or_else(PoisonError::into_inner);
        let methods: Vec<&str> = requests
            .iter()
            .map(|(method, ..)| method.as_str())
            .collect();
        let connected = methods.iter().rposition(|method| *method == "tools/list");
        let since = &methods[connected.expect("it connected")..];
        assert_eq!(since[1..], ["tasks/get", "tasks/cancel"]);
    }

    /// What has its id may be another by the time there is something to say
    /// to it, whichever connection it is known on: it is looked at first, and
    /// a stop or an answer meant for the one never reaches the other.
    #[test]
    fn nothing_is_said_to_a_task_that_took_anothers_id() {
        for asks in [false, true] {
            let swapped = Arc::new(AtomicBool::new(false));
            let now = Arc::clone(&swapped);
            let (entry, requests) = keeping_with(move |method, _| {
                if method != "tasks/get" {
                    return Answer::Result(json!({"resultType": "complete"}));
                }
                let mut state = if asks {
                    job_state(
                        "input_required",
                        json!({"inputRequests": {"who": form("Who?")}}),
                    )
                } else {
                    working("Half way")
                };
                if now.load(Ordering::Relaxed) {
                    state = created(state, json!("2026-12-27T08:30:00Z"));
                }
                // It isn't asked after again before something is said to it.
                state["pollIntervalMs"] = json!(30_000);
                Answer::Result(state)
            });
            let (manager, mut events) = started_hearing(entry);
            let id = handed_over(&manager, &board());
            until(|| !seen(&requests, "tasks/get").is_empty());
            let said = if asks {
                let question = next_question(&mut events);
                swapped.store(true, Ordering::Relaxed);
                question.answer(named("Ada"));
                let (ended, end) = next_end(&mut events);
                assert_eq!((&ended, end.how), (&id, McpTaskOutcome::Unknown));
                "tasks/update"
            } else {
                swapped.store(true, Ordering::Relaxed);
                assert!(manager.stop_task(&id));
                "tasks/cancel"
            };
            manager.shutdown();
            assert!(seen(&requests, said).is_empty(), "{said}");
            assert_eq!(seen(&requests, "tasks/get").len(), 2, "{said}");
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

    /// The user can't be sent to such a page, and a task that waits for them
    /// to have been there would never end.
    #[test]
    fn a_task_that_asks_for_a_page_with_a_secret_in_its_address_is_given_up() {
        let (entry, requests) = asking(json!({"in": page("https://jobs.test/in?key=hunter22")}));
        let (manager, mut events) = started_keeping(pin("hunter22"), entry);
        let (outcome, asked) = run_asked(&manager, &mut events, JOB_CALL);
        assert_eq!(asked, []);
        assert!(!outcome.ok, "{outcome:?}");
        let text = outcome.context_text();
        assert!(text.contains("this app can't show"), "{text}");
        assert!(!text.contains("hunter22"), "{text}");
        until(|| !seen(&requests, "tasks/cancel").is_empty());
        manager.shutdown();
    }

    /// A task that wants `requests` until it is told something, and is then
    /// done with what it was told.
    fn asking(requests: Value) -> (McpServerEntry, Requests) {
        asking_now(&Arc::new(Mutex::new(requests)))
    }

    /// The same, which wants what `wanted` has at the time.
    fn asking_now(wanted: &Arc<Mutex<Value>>) -> (McpServerEntry, Requests) {
        let wanted = Arc::clone(wanted);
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
                    None => {
                        let wanted = wanted.lock().unwrap_or_else(PoisonError::into_inner);
                        job_state("input_required", json!({"inputRequests": *wanted}))
                    }
                }),
                _ => Answer::Result(json!({"resultType": "complete"})),
            }
        })
    }

    /// The server's task wants `now` from here on, and this app has heard so.
    fn wants(wanted: &Mutex<Value>, now: Value, requests: &Requests) {
        *wanted.lock().unwrap_or_else(PoisonError::into_inner) = now;
        // The one on its way may have been answered before.
        let asked = seen(requests, "tasks/get").len();
        until(|| seen(requests, "tasks/get").len() >= asked + 3);
    }

    fn next_withdrawn(events: &mut UnboundedReceiver<McpEvent>) -> u64 {
        next_event(events, |event| match event {
            McpEvent::Withdrawn(id) => Some(id),
            _ => None,
        })
    }

    /// The question that comes in the place of `old`, which is withdrawn. A
    /// thread of its own says each, so either may be heard first.
    fn next_instead_of(events: &mut UnboundedReceiver<McpEvent>, old: u64) -> McpQuestion {
        let (mut withdrawn, mut new) = (false, None);
        next_event(events, |event| {
            match event {
                McpEvent::Withdrawn(id) => withdrawn |= id == old,
                McpEvent::Question(question) => new = Some(question),
                _ => {}
            }
            new.take_if(|_| withdrawn)
        })
    }

    /// The look before an answer goes out says what the task waits for by
    /// then. One it has no use for any more stays here: a server may refuse
    /// it, and with it the answers it came with.
    #[test]
    fn an_answer_to_a_question_taken_back_meanwhile_is_not_sent() {
        for left in [&["who"][..], &[]] {
            let changed = Arc::new(AtomicBool::new(false));
            let now = Arc::clone(&changed);
            let told: Mutex<Option<Value>> = Mutex::default();
            let (entry, requests) = keeping_with(move |method, params| {
                let mut told = told.lock().unwrap_or_else(PoisonError::into_inner);
                if method == "tasks/update" {
                    *told = Some(params["inputResponses"].clone());
                }
                if method != "tasks/get" {
                    return Answer::Result(json!({"resultType": "complete"}));
                }
                if let Some(answers) = &*told {
                    return Answer::Result(completed(&answers.to_string()));
                }
                let waits: &[&str] = if now.load(Ordering::Relaxed) {
                    left
                } else {
                    &["who", "where"]
                };
                let wanted: Map<String, Value> = waits
                    .iter()
                    .map(|key| ((*key).to_string(), form(key)))
                    .collect();
                let mut state = if wanted.is_empty() {
                    working("Doing without")
                } else {
                    job_state("input_required", json!({"inputRequests": wanted}))
                };
                // It isn't asked after again before the answers go out.
                state["pollIntervalMs"] = json!(30_000);
                Answer::Result(state)
            });
            let (manager, mut events) = started_hearing(entry);
            handed_over(&manager, &board());
            let first = next_question(&mut events);
            first.answer(named("Ada"));
            let second = next_question(&mut events);
            changed.store(true, Ordering::Relaxed);
            second.answer(named("Turin"));
            if left.is_empty() {
                until(|| seen(&requests, "tasks/get").len() >= 3);
                assert_eq!(seen(&requests, "tasks/update"), Vec::<Value>::new());
            } else {
                let (_, end) = next_end(&mut events);
                assert_eq!(end.how, McpTaskOutcome::Done, "{}", end.text);
                let sent = seen(&requests, "tasks/update");
                assert_eq!(sent.len(), 1);
                let answers = sent[0]["inputResponses"].as_object().expect("answers");
                assert_eq!(answers.keys().collect::<Vec<_>>(), left);
            }
            manager.shutdown();
        }
    }

    /// A key is one question for as long as the task lasts. If the task
    /// stops waiting for it and does so again, the user has answered it.
    #[test]
    fn an_answer_the_task_had_no_use_for_waits_until_it_has() {
        let answered = Arc::new(AtomicBool::new(false));
        let now = Arc::clone(&answered);
        let told: Mutex<Option<Value>> = Mutex::default();
        let (entry, requests) = keeping_with(move |method, params| {
            let mut told = told.lock().unwrap_or_else(PoisonError::into_inner);
            if method == "tasks/update" {
                *told = Some(params["inputResponses"].clone());
            }
            Answer::Result(match (method, &*told) {
                ("tasks/get", Some(answers)) => completed(&answers.to_string()),
                // The look right before the answer goes out.
                ("tasks/get", None) if now.swap(false, Ordering::Relaxed) => working("Busy"),
                ("tasks/get", None) => job_state(
                    "input_required",
                    json!({"inputRequests": {"who": form("Who are you?")}}),
                ),
                _ => json!({"resultType": "complete"}),
            })
        });
        let (manager, mut events) = started_hearing(entry);
        handed_over(&manager, &board());
        let question = next_question(&mut events);
        answered.store(true, Ordering::Relaxed);
        question.answer(named("Ada"));
        let (_, end) = next_end(&mut events);
        assert_eq!(end.how, McpTaskOutcome::Done, "{}", end.text);
        assert!(end.text.contains("Ada"), "{}", end.text);
        assert_eq!(seen(&requests, "tasks/update").len(), 1);
        manager.shutdown();
    }

    /// The user's answer is for the task that asked, and waits until a
    /// connection has shown that it has that one.
    #[test]
    fn an_answer_is_given_to_no_other_task() {
        let asks = job_state(
            "input_required",
            json!({"inputRequests": {"who": form("Who are you?")}}),
        );
        for same in [true, false] {
            let taken = Arc::new(AtomicBool::new(false));
            let other = created(asks.clone(), json!("2026-12-27T08:30:00Z"));
            let (entry, requests) = taken_over(&taken, asks.clone(), other);
            let (manager, mut events) = started_hearing(entry);
            handed_over(&manager, &board());
            let question = next_question(&mut events);
            connected_anew(&manager, || {
                question.answer(named("Ada"));
                taken.store(!same, Ordering::Relaxed);
            });
            if same {
                until(|| !seen(&requests, "tasks/update").is_empty());
            } else {
                let (_, end) = next_end(&mut events);
                assert_eq!(end.how, McpTaskOutcome::Unknown, "{}", end.text);
                assert!(seen(&requests, "tasks/update").is_empty(), "it was told");
            }
            manager.shutdown();
        }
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

    /// The call is long over when a task in the background asks, so its end
    /// has what the user said. The model reads the server's word alone.
    #[test]
    fn the_end_of_a_task_has_what_the_user_answered() {
        let (entry, _) = asking(json!({"who": form("Who are you?")}));
        let (manager, mut events) = started_hearing(entry);
        handed_over(&manager, &board());
        next_question(&mut events).answer(named("Ada"));
        let (_, end) = next_end(&mut events);
        assert_eq!(end.answers.as_deref(), Some("User accepted “Who are you?”"));
        assert_eq!(
            end.text,
            r#"{"who":{"action":"accept","content":{"name":"Ada"}}}"#
        );
        manager.shutdown();
    }

    /// What the user let a task do may be done by the time it is stopped.
    #[test]
    fn a_stopped_task_has_what_the_user_answered_too() {
        let answered = Arc::new(AtomicBool::new(false));
        let (entry, _) = {
            let answered = Arc::clone(&answered);
            keeping_with(move |method, _| {
                Answer::Result(if method == "tasks/update" {
                    answered.store(true, Ordering::Relaxed);
                    json!({"resultType": "complete"})
                } else if answered.load(Ordering::Relaxed) {
                    working("Half way")
                } else {
                    let who = json!({"inputRequests": {"who": form("Who are you?")}});
                    job_state("input_required", who)
                })
            })
        };
        let (manager, mut events) = started_hearing(entry);
        let id = handed_over(&manager, &board());
        next_question(&mut events).answer(named("Ada"));
        until(|| answered.load(Ordering::Relaxed));
        assert!(manager.stop_task(&id));
        let (_, end) = next_end(&mut events);
        assert_eq!(
            (end.how, end.answers.as_deref()),
            (
                McpTaskOutcome::Stopped,
                Some("User accepted “Who are you?”")
            )
        );
        manager.shutdown();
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
        assert_eq!(next_withdrawn(&mut events), question.id);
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
        assert_eq!(next_withdrawn(&mut events), question.id);
        manager.shutdown();
    }

    /// Of questions that came together, one that is taken back goes alone.
    /// It keeps neither the next from the user nor its answer from the
    /// server.
    #[test]
    fn a_question_that_is_taken_back_leaves_the_others() {
        let wanted = Arc::new(Mutex::new(
            json!({"a": form("First?"), "b": form("Second?")}),
        ));
        let (entry, requests) = asking_now(&wanted);
        let (manager, mut events) = started_hearing(entry);
        handed_over(&manager, &board());
        let first = next_question(&mut events);
        assert_eq!(first.asked.message, "First?");
        wants(&wanted, json!({"b": form("Second?")}), &requests);
        assert_eq!(next_withdrawn(&mut events), first.id);
        let second = next_question(&mut events);
        assert_eq!(second.asked.message, "Second?");
        second.answer(named("Ada"));
        let (_, end) = next_end(&mut events);
        assert_eq!(
            end.text,
            r#"{"b":{"action":"accept","content":{"name":"Ada"}}}"#
        );
        assert_eq!(end.answers.as_deref(), Some("User accepted “Second?”"));
        manager.shutdown();
    }

    #[test]
    fn a_question_that_is_taken_back_before_its_turn_is_never_put() {
        let wanted = Arc::new(Mutex::new(
            json!({"a": form("First?"), "b": form("Second?")}),
        ));
        let (entry, requests) = asking_now(&wanted);
        let (manager, mut events) = started_hearing(entry);
        handed_over(&manager, &board());
        let first = next_question(&mut events);
        wants(&wanted, json!({"a": form("First?")}), &requests);
        first.answer(named("Ada"));
        let next = next_event(&mut events, |event| match event {
            McpEvent::Question(question) => Some(Err(question.asked.message)),
            McpEvent::TaskEnded { end, .. } => Some(Ok(end.text)),
            _ => None,
        });
        assert_eq!(
            next.as_deref(),
            Ok(r#"{"a":{"action":"accept","content":{"name":"Ada"}}}"#)
        );
        manager.shutdown();
    }

    /// A key stands for one question as long as the task runs, so one that is
    /// asked for again was never answered, and the task still wants it.
    #[test]
    fn a_question_that_was_taken_back_is_put_again_when_it_is_back() {
        let wanted = Arc::new(Mutex::new(json!({"a": form("First?")})));
        let (entry, requests) = asking_now(&wanted);
        let (manager, mut events) = started_hearing(entry);
        handed_over(&manager, &board());
        let first = next_question(&mut events);
        wants(&wanted, json!({"b": form("Second?")}), &requests);
        let second = next_instead_of(&mut events, first.id);
        assert_eq!(second.asked.message, "Second?");
        wants(&wanted, json!({"a": form("First?")}), &requests);
        let again = next_instead_of(&mut events, second.id);
        assert_eq!(again.asked.message, "First?");
        again.answer(named("Ada"));
        let (_, end) = next_end(&mut events);
        assert_eq!(
            end.text,
            r#"{"a":{"action":"accept","content":{"name":"Ada"}}}"#
        );
        manager.shutdown();
    }

    /// Or a server could keep one coming and going for good.
    #[test]
    fn a_question_that_is_put_again_counts_again() {
        let many: Map<String, Value> = (1..MAX_QUESTIONS)
            .map(|at| (format!("q{at}"), form("And now?")))
            .collect();
        let wanted = Arc::new(Mutex::new(Value::Object(many)));
        let (entry, requests) = asking_now(&wanted);
        let (manager, mut events) = started_hearing(entry);
        handed_over(&manager, &board());
        let _first = next_question(&mut events);
        wants(&wanted, json!({"a": form("Last?")}), &requests);
        let _last = next_question(&mut events);
        *wanted.lock().unwrap() = json!({"q1": form("And now?")});
        let (_, end) = next_end(&mut events);
        assert_eq!(end.how, McpTaskOutcome::Failed);
        assert!(end.text.contains("questions"), "{}", end.text);
        manager.shutdown();
    }

    /// The user can't be asked faster by many tasks than by one: what is
    /// over the limit waits for those before it.
    #[test]
    fn the_tasks_of_a_server_share_the_questions_there_may_be() {
        let many: Map<String, Value> = (0..MAX_QUESTIONS)
            .map(|at| (format!("q{at:02}"), form("And now?")))
            .collect();
        let (entry, requests) = asking(Value::Object(many));
        let (manager, mut events) = started_hearing(entry);
        let board = board();
        let first = handed_over(&manager, &board);
        let _open = next_question(&mut events);
        handed_over(&manager, &board);
        let asked = seen(&requests, "tasks/get").len();
        until(|| seen(&requests, "tasks/get").len() >= asked + 6);
        assert!(
            !std::iter::from_fn(|| events.try_recv().ok())
                .any(|event| matches!(event, McpEvent::Question(_))),
            "a question over the limit was put"
        );
        manager.stop_task(&first);
        next_question(&mut events);
        manager.shutdown();
    }

    /// A server may refuse every answer for one it no longer asked for.
    #[test]
    fn an_answer_nobody_waits_for_any_more_is_not_sent() {
        let wanted = Arc::new(Mutex::new(
            json!({"a": form("First?"), "b": form("Second?")}),
        ));
        let (entry, requests) = asking_now(&wanted);
        let (manager, mut events) = started_hearing(entry);
        handed_over(&manager, &board());
        next_question(&mut events).answer(named("Ada"));
        let second = next_question(&mut events);
        wants(&wanted, json!({"b": form("Second?")}), &requests);
        second.answer(named("Grace"));
        let (_, end) = next_end(&mut events);
        assert_eq!(
            end.text,
            r#"{"b":{"action":"accept","content":{"name":"Grace"}}}"#
        );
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
