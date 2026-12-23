//! Implementations of the ACP bridge's interface (acp.sys): agents'
//! processes, JSON-RPC a message a line over their stdio, the queue each
//! process's pump takes messages from, matching answers to the requests
//! waiting for them, the sessions' streams the agent page long-polls, files
//! read and written for agents inside their worktree, and killing agents
//! when grove is told to stop.

use super::acp_leaf::{own_turn, task_over};
use crate::vcc::types::*;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{BufRead, BufReader, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

fn diag(msg: String) -> Diag {
    Diag {
        msg: msg.into(),
        span: Span {
            at: 0,
            end: 0,
            file: 0,
        },
    }
}

fn err_str(msg: String) -> ResString {
    ResString::Err(diag(msg))
}

/// How long a Call, and initializing, wait for the agent.
const CALL_WAIT: Duration = Duration::from_secs(120);
/// How long a read of a stream waits for something new.
const READ_WAIT: Duration = Duration::from_secs(20);
/// How long a closed session's turns have to end, once the agent was told.
const TURNS_WAIT: Duration = Duration::from_secs(10);
/// Lines of an agent's stderr kept, for when it exits.
const STDERR_KEPT: usize = 20;

/// A request seen going one way, by its id: its method and session, so its
/// answer goes on the same session's stream.
struct Asked {
    method: String,
    session: String,
}

/// One entry of the stream: the session it's on ("" for every one), which
/// way it went, the message, and when grove passed it on (ms since the
/// Unix epoch), so a page can time a turn it didn't see start.
struct Logged {
    session: String,
    dir: &'static str,
    msg: Value,
    at: u64,
}

/// Now, in ms since the Unix epoch.
fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// A message for the pump: its direction ("in" | "out"), and whose it is,
/// if its session won't say by the time it's taken.
struct Queued {
    dir: &'static str,
    msg: String,
    whose: Option<Whose>,
}

/// An agent's process and everything kept about it.
struct State {
    epoch: i64,
    child: Child,
    stdin: Option<ChildStdin>,
    /// Messages for the pump, in order.
    queue: VecDeque<Queued>,
    /// The agent's stdout has closed (its exit message is queued).
    exited: bool,
    /// The pump has taken everything: the stream is closed.
    done: bool,
    next_id: i64,
    /// Answers to grove's Calls, by request id, once they come.
    waiting: HashMap<i64, Option<Result<String, String>>>,
    init: Option<Result<String, String>>,
    /// Prompt turns running: the session/prompts not answered yet, by id, each
    /// with its session.
    turns: HashMap<i64, String>,
    /// The agent's own tasks running, turns it started by itself and
    /// background jobs, by its task id: each one's session, and whether it's
    /// a turn.
    tasks: HashMap<String, (String, bool)>,
    /// Requests seen, by ("in" | "out", id as JSON text).
    asked: HashMap<(&'static str, String), Asked>,
    log: Vec<Logged>,
    /// The sessions grove has on this process, each an idea's.
    sessions: HashMap<String, Held>,
    /// session/new requests under way, by id: the root and idea they're for.
    making: HashMap<i64, (String, String)>,
    /// Permission requests waiting for an answer, by session.
    asks: HashMap<String, Vec<String>>,
}

/// Whose a session is.
#[derive(Clone, Default)]
struct Whose {
    /// Its idea's worktree: its cwd, and all it may have grove read or write.
    root: String,
    idea: String,
    /// What the behaviours' state is kept by (AcpMsg's owner).
    owner: String,
}

/// A session on a process.
struct Held {
    whose: Whose,
    /// {"modes", "configOptions"} once it's open, None while it loads.
    state: Option<Value>,
    /// Its section was closed, and the agent is being told.
    closing: bool,
}

impl State {
    /// Queues a message for the pump, whose it is told by its session.
    fn push(&mut self, dir: &'static str, msg: String) {
        self.queue.push_back(Queued {
            dir,
            msg,
            whose: None,
        });
    }

    /// Lets go of a session, its turns, its tasks and its stream. Offsets into the log
    /// must stay, so its entries are emptied.
    fn forget(&mut self, session: &str) -> Option<Held> {
        let held = self.sessions.remove(session)?;
        self.turns.retain(|_, s| s != session);
        self.tasks.retain(|_, (s, _)| s != session);
        for e in self.log.iter_mut().filter(|e| e.session == session) {
            e.msg = Value::Null;
            e.session = "-".into();
        }
        Some(held)
    }

    /// Keeps session as an idea's. Sessions of one root share an owner, a
    /// new one once they've all been released.
    fn hold(&mut self, session: &str, root: &str, idea: &str) {
        static OWNERS: AtomicI64 = AtomicI64::new(1);
        if self.sessions.contains_key(session) {
            return;
        }
        let owner = self
            .sessions
            .values()
            .find(|h| h.whose.root == root)
            .map(|h| h.whose.owner.clone())
            .unwrap_or_else(|| OWNERS.fetch_add(1, Ordering::Relaxed).to_string());
        self.sessions.insert(
            session.to_string(),
            Held {
                whose: Whose {
                    root: root.to_string(),
                    idea: idea.to_string(),
                    owner,
                },
                state: None,
                closing: false,
            },
        );
    }

    /// The session a message going dir is about: its own sessionId, or for
    /// an answer its request's; "" for none.
    fn session_of(&self, dir: &'static str, m: &Value) -> String {
        let other = if dir == "in" { "out" } else { "in" };
        match (m.get("method"), id_of(m)) {
            (None, Some(id)) => self
                .asked
                .get(&(other, id))
                .map_or_else(String::new, |a| a.session.clone()),
            _ => session_in(m),
        }
    }
}

struct Bridge {
    state: Mutex<State>,
    cv: Condvar,
}

impl Bridge {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

// ---- Agents die with grove ----
//
// A child outlives its parent on Unix, and each agent runs in a process
// group of its own (so stopping it stops what it started), out of reach of
// the terminal's Ctrl+C. So on SIGINT, SIGTERM or SIGHUP grove kills every
// agent's group itself, then dies of the signal as it would have. The
// handler takes no lock, allocates nothing and waits for nothing: it reads
// the groups from atomics and sends SIGKILL, which no agent can catch or
// delay, so it can't hang, whatever an agent does. SIGKILL on grove can't be
// handled: then the agents see their stdin close, which asks them to go.

/// The agents' process groups, for the handler to read without a lock; 0 is
/// a free slot. Past this many agents at once, the rest aren't killed at
/// exit (their stdin still closes).
#[cfg(unix)]
static GROUPS: [std::sync::atomic::AtomicI32; 1024] =
    [const { std::sync::atomic::AtomicI32::new(0) }; 1024];

/// Keeps an agent's process group for the handler, installing it the first
/// time.
fn track(pid: u32) {
    #[cfg(unix)]
    {
        install_exit_handler();
        for slot in &GROUPS {
            if slot
                .compare_exchange(0, pid as i32, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok()
            {
                return;
            }
        }
    }
    #[cfg(not(unix))]
    let _ = pid;
}

/// Forgets an agent's process group, once its leader is reaped (its pid may
/// be another's after that).
fn untrack(pid: u32) {
    #[cfg(unix)]
    for slot in &GROUPS {
        let _ = slot.compare_exchange(pid as i32, 0, Ordering::SeqCst, Ordering::SeqCst);
    }
    #[cfg(not(unix))]
    let _ = pid;
}

#[cfg(unix)]
extern "C" fn on_exit_signal(sig: libc::c_int) {
    for slot in &GROUPS {
        let g = slot.load(Ordering::SeqCst);
        if g > 0 {
            unsafe {
                libc::kill(-g, libc::SIGKILL);
            }
        }
    }
    // Die of the signal, as without the handler: it's blocked while this
    // runs, so it's delivered, with the default action, once this returns.
    unsafe {
        libc::signal(sig, libc::SIG_DFL);
        libc::raise(sig);
    }
}

/// Installs the handler for SIGINT, SIGTERM and SIGHUP, once, for each whose
/// action is the default (terminating grove): one that's ignored (grove run
/// under nohup) or handled already is left as it is.
#[cfg(unix)]
fn install_exit_handler() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        for sig in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
            unsafe {
                let mut old: libc::sigaction = std::mem::zeroed();
                if libc::sigaction(sig, std::ptr::null(), &mut old) != 0
                    || old.sa_sigaction != libc::SIG_DFL
                {
                    continue;
                }
                let mut new: libc::sigaction = std::mem::zeroed();
                new.sa_sigaction = on_exit_signal as extern "C" fn(libc::c_int) as usize;
                libc::sigemptyset(&mut new.sa_mask);
                new.sa_flags = libc::SA_RESTART;
                libc::sigaction(sig, &new, std::ptr::null_mut());
            }
        }
    });
}

fn bridges() -> &'static Mutex<HashMap<String, Arc<Bridge>>> {
    static B: OnceLock<Mutex<HashMap<String, Arc<Bridge>>>> = OnceLock::new();
    B.get_or_init(Default::default)
}

fn bridge(key: &str) -> Option<Arc<Bridge>> {
    bridges().lock().unwrap().get(key).cloned()
}

/// The sections agents' pages opened sessions for, by the names they made up.
enum Section {
    /// The session opened for it last.
    Has(String),
    Closed,
}

fn sections() -> &'static Mutex<HashMap<String, Section>> {
    static S: OnceLock<Mutex<HashMap<String, Section>>> = OnceLock::new();
    S.get_or_init(Default::default)
}

/// The sessions closed with their sections and not opened since, so another
/// page showing one is told, rather than opening it again. Locked after a
/// bridge, as sections() is.
fn ended() -> &'static Mutex<HashSet<String>> {
    static E: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    E.get_or_init(Default::default)
}

fn not_running() -> String {
    "the agent isn't running: reopen its section".into()
}

fn parse(msg: &str) -> Value {
    serde_json::from_str(msg).unwrap_or(Value::Null)
}

/// A message's id as JSON text, if it has one that isn't null.
fn id_of(m: &Value) -> Option<String> {
    m.get("id").filter(|v| !v.is_null()).map(Value::to_string)
}

fn session_in(m: &Value) -> String {
    m["params"]["sessionId"].as_str().unwrap_or("").to_string()
}

fn is_fs(method: &str) -> bool {
    method.starts_with("fs/")
}

/// Starts cmd with the shell in dir, kept as key, unless a process kept as
/// key runs: with grove's own directory first on the PATH and $GROVE_BIN,
/// $GROVE_URL and $GROVE_TOKEN set, as in grove's terminals, its stdin and
/// stdout for ACP and its stderr kept for errors. Gives the new process's
/// epoch (from 1, counting every process started), for its pump, or 0 if
/// one was running.
pub fn start(key: Str, cmd: Str, dir: Str) -> Result<ResInt, String> {
    static EPOCHS: AtomicI64 = AtomicI64::new(1);
    let mut all = bridges().lock().unwrap();
    if let Some(b) = all.get(&*key) {
        if !b.lock().exited {
            return Ok(ResInt::Ok(0));
        }
    }
    let mut c = if cfg!(windows) {
        let mut c = Command::new("cmd");
        c.args(["/C", &cmd]);
        c
    } else {
        let mut c = Command::new("sh");
        let simple = !cmd.contains([';', '&', '|', '\n']);
        c.args([
            "-c",
            &if simple {
                format!("exec {cmd}")
            } else {
                cmd.to_string()
            },
        ]);
        c
    };
    // Its own process group, so stopping it stops what it started (npx's
    // node, say).
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        c.process_group(0);
    }
    let spawned = c
        .current_dir(&*dir)
        .env("PATH", super::ide_io::path_with_self())
        .envs(super::grove_io::agent_env())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let mut child = match spawned {
        Ok(c) => c,
        Err(e) => return Ok(ResInt::Err(diag(format!("cannot run `{cmd}`: {e}")))),
    };
    track(child.id());
    let epoch = EPOCHS.fetch_add(1, Ordering::Relaxed);
    let stdout = child.stdout.take().unwrap();
    let stderr_pipe = child.stderr.take().unwrap();
    let stderr = Arc::new(Mutex::new(VecDeque::new()));
    let b = Arc::new(Bridge {
        state: Mutex::new(State {
            epoch,
            stdin: child.stdin.take(),
            child,
            queue: VecDeque::new(),
            exited: false,
            done: false,
            next_id: 1,
            waiting: HashMap::new(),
            init: None,
            turns: HashMap::new(),
            tasks: HashMap::new(),
            asked: HashMap::new(),
            log: vec![],
            sessions: HashMap::new(),
            making: HashMap::new(),
            asks: HashMap::new(),
        }),
        cv: Condvar::new(),
    });
    {
        let stderr = stderr.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(stderr_pipe).lines().map_while(Result::ok) {
                let mut t = stderr.lock().unwrap();
                t.push_back(line);
                if t.len() > STDERR_KEPT {
                    t.pop_front();
                }
            }
        });
    }
    {
        let b = b.clone();
        std::thread::spawn(move || read_agent(b, stdout, stderr));
    }
    all.insert(key.to_string(), b);
    Ok(ResInt::Ok(epoch))
}

/// Reads the agent's stdout, a message a line, onto the pump's queue; when
/// it closes, queues the exit and fails what waits on the agent.
fn read_agent(
    b: Arc<Bridge>,
    stdout: std::process::ChildStdout,
    stderr: Arc<Mutex<VecDeque<String>>>,
) {
    for line in BufReader::new(stdout).lines().map_while(Result::ok) {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        // Anything that isn't JSON (an agent that logs to stdout) is left out.
        if serde_json::from_str::<Value>(line).is_err() {
            continue;
        }
        b.lock().push("in", line.to_string());
        b.cv.notify_all();
    }
    // Give stderr's reader a moment to take the last of it.
    std::thread::sleep(Duration::from_millis(50));
    let mut st = b.lock();
    let code = match st.child.wait() {
        Ok(s) => s.code().map_or(Value::Null, Value::from),
        Err(_) => Value::Null,
    };
    untrack(st.child.id());
    let tail: Vec<String> = stderr.lock().unwrap().iter().cloned().collect();
    // One for each session, so each idea on the process hears of it.
    let mut held: Vec<String> = st.sessions.keys().cloned().collect();
    held.sort();
    for session in held {
        let exit = json!({
            "jsonrpc": "2.0",
            "method": "_grove/exited",
            "params": { "sessionId": session, "code": code, "stderr": tail.join("\n") }
        });
        st.push("in", exit.to_string());
    }
    st.exited = true;
    st.stdin = None;
    let why = if tail.is_empty() {
        "the agent exited".to_string()
    } else {
        format!("the agent exited: {}", tail.join("\n"))
    };
    for slot in st.waiting.values_mut() {
        if slot.is_none() {
            *slot = Some(Err(why.clone()));
        }
    }
    if st.init.is_none() {
        st.init = Some(Err(why));
    }
    drop(st);
    b.cv.notify_all();
}

/// The next message for the pump of key's process of this epoch, waiting
/// for one: a line from the agent ("in"), or one queued for it ("out"),
/// with whose session it's about. When the process exits, a last "in" for
/// each session, {"method": "_grove/exited", "params": {"sessionId",
/// "code", "stderr"}}, then direction "" (at once for a process that's gone
/// or of another epoch).
pub fn next(key: Str, epoch: i64) -> Result<AcpMsg, String> {
    let gone = AcpMsg {
        direction: "".into(),
        msg: "".into(),
        root: "".into(),
        idea: "".into(),
        owner: "".into(),
    };
    let Some(b) = bridge(&key) else {
        return Ok(gone);
    };
    let mut st = b.lock();
    loop {
        if st.epoch != epoch {
            return Ok(gone);
        }
        if let Some(Queued { dir, msg, whose }) = st.queue.pop_front() {
            let whose = whose.unwrap_or_else(|| {
                let session = st.session_of(dir, &parse(&msg));
                let held = st.sessions.get(&session);
                held.map(|h| h.whose.clone()).unwrap_or_default()
            });
            return Ok(AcpMsg {
                direction: dir.into(),
                root: whose.root.into(),
                idea: whose.idea.into(),
                owner: whose.owner.into(),
                msg: msg.into(),
            });
        }
        if st.exited {
            st.done = true;
            drop(st);
            b.cv.notify_all();
            return Ok(gone);
        }
        st =
            b.cv.wait_timeout(st, Duration::from_secs(30))
                .unwrap_or_else(|e| e.into_inner())
                .0;
    }
}

/// Queues a request with a new id; gives the id. A prompt's turn runs from
/// here on, before the pump has written it.
fn request(st: &mut State, method: &str, params: &str) -> i64 {
    let id = st.next_id;
    st.next_id += 1;
    let msg = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": parse(params) });
    if method == "session/prompt" {
        st.turns.insert(id, session_in(&msg));
    }
    st.push("out", msg.to_string());
    id
}

/// Queues a request for key's agent, with an id of its own, and waits up to
/// two minutes for the answer: its result as JSON text, or its error's
/// message.
pub fn call(key: Str, method: Str, params: Str) -> Result<ResString, String> {
    call_for(key, method, params, None)
}

/// Asks key's agent for a new session (session/new, with params), as Call
/// does, for an idea: the session is the idea's, rooted at root, from the
/// moment the answer is taken, before any message after it.
pub fn new_session(key: Str, params: Str, root: Str, idea: Str) -> Result<ResString, String> {
    let whose = (root.to_string(), idea.to_string());
    call_for(key, "session/new".into(), params, Some(whose))
}

fn call_for(
    key: Str,
    method: Str,
    params: Str,
    making: Option<(String, String)>,
) -> Result<ResString, String> {
    let Some(b) = bridge(&key) else {
        return Ok(err_str(not_running()));
    };
    let mut st = b.lock();
    if st.exited {
        return Ok(err_str(not_running()));
    }
    let id = request(&mut st, &method, &params);
    st.waiting.insert(id, None);
    if let Some(whose) = making {
        st.making.insert(id, whose);
    }
    b.cv.notify_all();
    let deadline = Instant::now() + CALL_WAIT;
    loop {
        if let Some(Some(_)) = st.waiting.get(&id) {
            let answer = st.waiting.remove(&id).flatten().unwrap();
            return Ok(match answer {
                Ok(r) => ResString::Ok(r.into()),
                Err(e) => err_str(e),
            });
        }
        let now = Instant::now();
        if now >= deadline {
            st.waiting.remove(&id);
            return Ok(err_str(format!("no answer to {method} in two minutes")));
        }
        st =
            b.cv.wait_timeout(st, deadline - now)
                .unwrap_or_else(|e| e.into_inner())
                .0;
    }
}

/// Queues a request for key's agent, with an id of its own, without
/// waiting: gives the id.
pub fn send(key: Str, method: Str, params: Str) -> Result<ResInt, String> {
    let Some(b) = bridge(&key) else {
        return Ok(ResInt::Err(diag(not_running())));
    };
    let mut st = b.lock();
    if st.exited {
        return Ok(ResInt::Err(diag(not_running())));
    }
    let id = request(&mut st, &method, &params);
    drop(st);
    b.cv.notify_all();
    Ok(ResInt::Ok(id))
}

/// Queues a message for key's pump as it is, going direction: out (an
/// answer or a notification for the agent), or in (as if from it).
pub fn queue(key: Str, direction: Str, msg: Str) -> Result<ResString, String> {
    let Some(b) = bridge(&key) else {
        return Ok(err_str(not_running()));
    };
    let dir = if &*direction == "in" { "in" } else { "out" };
    let msg = match serde_json::from_str::<Value>(&msg) {
        Ok(v) => v.to_string(),
        Err(e) => return Ok(err_str(format!("not a JSON message: {e}"))),
    };
    b.lock().push(dir, msg);
    b.cv.notify_all();
    Ok(ResString::Ok("queued".into()))
}

/// Notes a turn the agent started by itself or a background job, or its end,
/// from a session's update; not one replayed while the session loads, which
/// is over, nor one of a session let go of.
fn note_task(st: &mut State, session: &str, u: &Value) {
    let Some(task) = u["asyncTaskId"].as_str() else {
        return;
    };
    match u["sessionUpdate"].as_str() {
        Some("async_task_spawned") => {
            let loading = |a: &Asked| a.method == "session/load" && a.session == session;
            if st.sessions.contains_key(session) && !st.asked.values().any(loading) {
                st.tasks.insert(task.into(), (session.into(), own_turn(u)));
            }
        }
        Some("async_task_state_update") if task_over(u["state"].as_str().unwrap_or("")) => {
            st.tasks.remove(task);
        }
        _ => {}
    }
}

/// Notes a message going dir, and gives the session whose stream it goes
/// on: None to leave it off (fs/* and their answers, and requests on no
/// session and their answers), "" for every session.
fn note(st: &mut State, dir: &'static str, m: &Value) -> Option<String> {
    let other = if dir == "in" { "out" } else { "in" };
    match (m.get("method").and_then(Value::as_str), id_of(m)) {
        (Some(method), id) => {
            let session = session_in(m);
            if let Some(id) = id {
                if dir == "in" && method == "session/request_permission" {
                    st.asks.entry(session.clone()).or_default().push(id.clone());
                }
                st.asked.insert(
                    (dir, id),
                    Asked {
                        method: method.to_string(),
                        session: session.clone(),
                    },
                );
            }
            // The session's state as grove keeps it, kept current: its mode,
            // and its config options (model, effort, ...) as the agent last
            // gave them.
            if method == "session/update" {
                let u = &m["params"]["update"];
                note_task(st, &session, u);
                if let Some(state) = st.sessions.get_mut(&session).and_then(|h| h.state.as_mut()) {
                    match u["sessionUpdate"].as_str() {
                        Some("current_mode_update") if state["modes"].is_object() => {
                            state["modes"]["currentModeId"] = u["currentModeId"].clone();
                        }
                        Some("config_option_update")
                            if state.is_object() && u["configOptions"].is_array() =>
                        {
                            state["configOptions"] = u["configOptions"].clone();
                        }
                        _ => {}
                    }
                }
            }
            // A request on no session (initialize, session/new) is grove's
            // own business; a notification on none is every session's.
            let own = session.is_empty() && id_of(m).is_some();
            (!is_fs(method) && !own).then_some(session)
        }
        (None, Some(id)) => {
            let asked = st.asked.remove(&(other, id.clone()))?;
            if asked.method == "session/request_permission" {
                if let Some(xs) = st.asks.get_mut(&asked.session) {
                    xs.retain(|x| *x != id);
                }
            }
            (!is_fs(&asked.method) && !asked.session.is_empty()).then_some(asked.session)
        }
        (None, None) => None,
    }
}

/// Writes a message to key's agent, a line on its stdin, and keeps it on
/// its session's stream.
pub fn write(key: Str, msg: Str) -> Result<ResString, String> {
    let Some(b) = bridge(&key) else {
        return Ok(err_str(not_running()));
    };
    let m = parse(&msg);
    if m.is_null() {
        return Ok(err_str("not a JSON message".into()));
    }
    let mut st = b.lock();
    if let Some(session) = note(&mut st, "out", &m) {
        st.log.push(Logged {
            session,
            dir: "out",
            msg: m.clone(),
            at: now_ms(),
        });
    }
    let line = format!("{m}\n");
    let wrote = match st.stdin.as_mut() {
        Some(w) => w.write_all(line.as_bytes()).and_then(|_| w.flush()),
        None => Err(std::io::Error::other("the agent has exited")),
    };
    drop(st);
    b.cv.notify_all();
    Ok(match wrote {
        Ok(()) => ResString::Ok("written".into()),
        Err(e) => err_str(format!("cannot write to the agent: {e}")),
    })
}

/// Takes a message from key's agent for the page: the answer a Call waits
/// for goes to it, and the message is kept on its session's stream (a
/// request's or notification's sessionId, or an answer's request's; on
/// every session's with none).
pub fn post(key: Str, msg: Str) -> Result<ResString, String> {
    let Some(b) = bridge(&key) else {
        return Ok(err_str(not_running()));
    };
    let m = parse(&msg);
    let mut st = b.lock();
    if m.get("method").is_none() {
        if let Some(n) = m.get("id").and_then(Value::as_i64) {
            if let Some((root, idea)) = st.making.remove(&n) {
                if let Some(session) = m["result"]["sessionId"].as_str() {
                    st.hold(session, &root, &idea);
                }
            }
            st.turns.remove(&n);
            if let Some(slot) = st.waiting.get_mut(&n) {
                *slot = Some(match m.get("error") {
                    Some(e) => Err(e["message"]
                        .as_str()
                        .map_or_else(|| e.to_string(), String::from)),
                    None => Ok(m.get("result").cloned().unwrap_or(Value::Null).to_string()),
                });
            }
        }
    }
    if let Some(session) = note(&mut st, "in", &m) {
        st.log.push(Logged {
            session,
            dir: "in",
            msg: m,
            at: now_ms(),
        });
    }
    drop(st);
    b.cv.notify_all();
    Ok(ResString::Ok("posted".into()))
}

/// Marks key's process initialized, with initialize's result or why it
/// failed, waking those waiting for it (Await).
pub fn ready(key: Str, init: ResString) -> Result<bool, String> {
    let Some(b) = bridge(&key) else {
        return Ok(false);
    };
    b.lock().init = Some(match init {
        ResString::Ok(r) => Ok(r.to_string()),
        ResString::Err(e) => Err(e.msg.to_string()),
    });
    b.cv.notify_all();
    Ok(true)
}

/// Waits up to two minutes for key's process to be initialized: the
/// result of initialize, as JSON text, or why there's none.
pub fn await_init(key: Str) -> Result<ResString, String> {
    let Some(b) = bridge(&key) else {
        return Ok(err_str(not_running()));
    };
    let mut st = b.lock();
    let deadline = Instant::now() + CALL_WAIT;
    loop {
        match &st.init {
            Some(Ok(r)) => return Ok(ResString::Ok(r.as_str().into())),
            Some(Err(e)) => return Ok(err_str(e.clone())),
            None => {}
        }
        let now = Instant::now();
        if now >= deadline {
            return Ok(err_str("it didn't answer initialize in two minutes".into()));
        }
        st =
            b.cv.wait_timeout(st, deadline - now)
                .unwrap_or_else(|e| e.into_inner())
                .0;
    }
}

/// Keeps a session about to be loaded in key's process as an idea's, rooted
/// at root, so what the agent says while it loads is the idea's; an error
/// if another idea has it there, or it's being closed.
pub fn claim(key: Str, session: Str, root: Str, idea: Str) -> Result<ResString, String> {
    let Some(b) = bridge(&key) else {
        return Ok(err_str(not_running()));
    };
    let mut st = b.lock();
    st.hold(&session, &root, &idea);
    let held = &st.sessions[&*session];
    Ok(if held.whose.root != *root {
        err_str("it's open in another idea".into())
    } else if held.closing {
        err_str("it's being closed: try again in a moment".into())
    } else {
        ResString::Ok(session)
    })
}

/// Lets go of a session claimed in key's process that didn't load.
pub fn unclaim(key: Str, session: Str) -> Result<bool, String> {
    let Some(b) = bridge(&key) else {
        return Ok(false);
    };
    let mut st = b.lock();
    let loading = st
        .sessions
        .get(&*session)
        .is_some_and(|h| h.state.is_none());
    if loading {
        st.sessions.remove(&*session);
    }
    Ok(loading)
}

/// Keeps a session as open in key's process, with its state (JSON text,
/// StateOf), and as section's (AcpOpen's; "" for none). False if it's no
/// one's there any more, its root is gone (its idea was stopped while it
/// opened), or its section was closed while it opened.
pub fn opened(key: Str, session: Str, state: Str, section: Str) -> Result<bool, String> {
    let Some(b) = bridge(&key) else {
        return Ok(false);
    };
    let mut st = b.lock();
    let mut sections = sections().lock().unwrap();
    if matches!(sections.get(&*section), Some(Section::Closed)) {
        // One that's open already is another section's too: it's closed by
        // whoever closed this one, not let go of here.
        if st
            .sessions
            .get(&*session)
            .is_some_and(|h| h.state.is_none() && !h.closing)
        {
            st.forget(&session);
        }
        return Ok(false);
    }
    // Release comes after the worktree is removed: one that's still here
    // now has its Release to come, which finds the session.
    match st.sessions.get_mut(&*session) {
        Some(h) if !h.closing && Path::new(&h.whose.root).is_dir() => {
            h.state = Some(parse(&state));
            ended().lock().unwrap().remove(&*session);
            if !section.is_empty() {
                sections.insert(section.to_string(), Section::Has(session.to_string()));
            }
            Ok(true)
        }
        _ => Ok(false),
    }
}

/// Marks a section closed, so a session still opening for it isn't kept
/// (Opened gives false). Gives the session to close: the one opened for it
/// last, or else session, the one its page knows of ("" for none yet).
pub fn shut(section: Str, session: Str) -> Result<Str, String> {
    if section.is_empty() {
        return Ok(session);
    }
    let was = sections()
        .lock()
        .unwrap()
        .insert(section.to_string(), Section::Closed);
    Ok(match was {
        Some(Section::Has(s)) => s.into(),
        _ => session,
    })
}

/// Starts closing a session in key's process: from here on its page can't
/// reach it, and those reading its stream are told it ended. It's still
/// its idea's, its turns too, until Closed. True if the agent is to be told;
/// false if there's nothing to close: it isn't there, it's closing already,
/// or its process is gone (it's let go of at once).
pub fn closing(key: Str, session: Str) -> Result<bool, String> {
    let Some(b) = bridge(&key) else {
        return Ok(false);
    };
    let mut st = b.lock();
    let gone = st.exited;
    let Some(h) = st.sessions.get_mut(&*session).filter(|h| !h.closing) else {
        return Ok(false);
    };
    h.closing = true;
    ended().lock().unwrap().insert(session.to_string());
    if gone {
        st.forget(&session);
    }
    drop(st);
    b.cv.notify_all();
    Ok(!gone)
}

/// Lets go of a session the agent was told to close, once its turns have
/// ended, or after 10 s: its stream is dropped, and the behaviours are told,
/// {"method": "_grove/closed", "params": {"sessionId", "asks" (the ids, as
/// JSON text, of its permission requests left unanswered), "tasks" (those of
/// its own turns and background jobs left running)}}. False if the process is
/// gone.
pub fn closed(key: Str, session: Str) -> Result<bool, String> {
    let Some(b) = bridge(&key) else {
        return Ok(false);
    };
    let mut st = b.lock();
    let deadline = Instant::now() + TURNS_WAIT;
    while !st.exited && st.turns.values().any(|s| *s == *session) {
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        st =
            b.cv.wait_timeout(st, deadline - now)
                .unwrap_or_else(|e| e.into_inner())
                .0;
    }
    let asks = st.asks.remove(&*session).unwrap_or_default();
    let tasks: Vec<String> = st
        .tasks
        .iter()
        .filter(|(_, (s, _))| *s == *session)
        .map(|(id, _)| id.clone())
        .collect();
    if let Some(held) = st.forget(&session) {
        let msg = json!({
            "jsonrpc": "2.0",
            "method": "_grove/closed",
            "params": { "sessionId": &*session, "asks": asks, "tasks": tasks }
        });
        st.queue.push_back(Queued {
            dir: "in",
            msg: msg.to_string(),
            whose: Some(held.whose),
        });
    }
    let runs = !st.exited;
    drop(st);
    b.cv.notify_all();
    Ok(runs)
}

/// The state kept for a session of root's open in key's process, as JSON
/// text ({"modes", "configOptions"}, current as the agent last said); "" if
/// it isn't open there.
pub fn state(key: Str, session: Str, root: Str) -> Result<Str, String> {
    Ok(bridge(&key)
        .and_then(|b| {
            let st = b.lock();
            let held = st
                .sessions
                .get(&*session)
                .filter(|h| h.whose.root == *root && !h.closing)?;
            held.state.as_ref().map(Value::to_string)
        })
        .unwrap_or_default()
        .into())
}

/// Which of keys' processes has a session of root's, one still running
/// first; "" for none, or one being closed.
pub fn holder(keys: List<Str>, session: Str, root: Str) -> Result<Str, String> {
    let mut found: Option<(bool, &Str)> = None;
    for key in keys.iter() {
        let Some(b) = bridge(key) else { continue };
        let st = b.lock();
        if st
            .sessions
            .get(&*session)
            .is_some_and(|h| h.whose.root == *root && !h.closing)
            && found.is_none_or(|(exited, _)| exited && !st.exited)
        {
            found = Some((st.exited, key));
        }
    }
    Ok(found.map_or_else(Str::default, |(_, k)| k.clone()))
}

/// Lets go of root's sessions on every process, their streams dropped:
/// from here on nothing they ask is served. Gives them, for the agents to
/// be told.
pub fn release(root: Str) -> Result<List<AcpAt>, String> {
    let all: Vec<(String, Arc<Bridge>)> = bridges()
        .lock()
        .unwrap()
        .iter()
        .map(|(k, b)| (k.clone(), b.clone()))
        .collect();
    let mut out = vec![];
    for (key, b) in all {
        let mut st = b.lock();
        let gone: Vec<String> = st
            .sessions
            .iter()
            .filter(|(_, h)| h.whose.root == *root)
            .map(|(s, _)| s.clone())
            .collect();
        for session in gone {
            st.forget(&session);
            out.push(AcpAt {
                key: key.as_str().into(),
                session: session.into(),
            });
        }
        drop(st);
        b.cv.notify_all();
    }
    Ok(out.into())
}

/// A session's stream from offset from, as JSON text: {"ok", "events":
/// [{"dir", "msg", "at"}], "next", "epoch", "closed"}. It waits for some:
/// up to wait s (0: not at all), and at most 20, as for a negative one. An
/// epoch that isn't the process's, but 0 (any), reads from 0. For a
/// session that was closed (Closing), and not opened since, it's "ended":
/// true at once.
pub fn read(key: Str, session: Str, from: i64, epoch: i64, wait: i64) -> Result<Str, String> {
    let over = || ended().lock().unwrap().contains(&*session);
    let none = |ended: bool| {
        json!({ "ok": true, "events": [], "next": 0, "epoch": 0, "closed": true, "ended": ended })
            .to_string()
    };
    let Some(b) = bridge(&key) else {
        return Ok(none(over()).into());
    };
    let mut st = b.lock();
    let from = if epoch == st.epoch || epoch <= 0 {
        from.max(0) as usize
    } else {
        0
    };
    let deadline = Instant::now()
        + u64::try_from(wait).map_or(READ_WAIT, |s| Duration::from_secs(s).min(READ_WAIT));
    loop {
        if over() {
            return Ok(none(true).into());
        }
        let events: Vec<Value> = st
            .log
            .iter()
            .skip(from)
            .filter(|e| e.session.is_empty() || *e.session == *session)
            .map(|e| json!({ "dir": e.dir, "msg": e.msg, "at": e.at }))
            .collect();
        let now = Instant::now();
        if !events.is_empty() || st.done || now >= deadline {
            return Ok(json!({
                "ok": true,
                "events": events,
                "next": st.log.len().max(from),
                "epoch": st.epoch,
                "closed": st.done
            })
            .to_string()
            .into());
        }
        st =
            b.cv.wait_timeout(st, deadline - now)
                .unwrap_or_else(|e| e.into_inner())
                .0;
    }
}

/// The sessions of root's open on processes that run, and not being closed,
/// the one with the latest message first.
pub fn recent(root: Str) -> Result<List<Str>, String> {
    let all: Vec<Arc<Bridge>> = bridges().lock().unwrap().values().cloned().collect();
    let mut found: Vec<(u64, usize, String)> = vec![];
    for b in all {
        let st = b.lock();
        if st.exited {
            continue;
        }
        let mine = |h: &Held| h.whose.root == *root && h.state.is_some() && !h.closing;
        for (session, _) in st.sessions.iter().filter(|(_, h)| mine(h)) {
            let last = st.log.iter().rposition(|e| e.session == *session);
            found.push((
                last.map_or(0, |i| st.log[i].at),
                last.unwrap_or(0),
                session.clone(),
            ));
        }
    }
    found.sort_by(|a, b| b.cmp(a));
    Ok(found.into_iter().map(|(_, _, s)| Str::from(s)).collect())
}

/// A session's whole stream as it is now, as JSON text: {"events":
/// [{"dir", "msg"}], "running", "jobs"}: whether a turn of its runs,
/// prompted or the agent's own, and the task ids of its background jobs.
pub fn chat(key: Str, session: Str) -> Result<Str, String> {
    let Some(b) = bridge(&key) else {
        return Ok(json!({ "events": [], "running": false, "jobs": [] })
            .to_string()
            .into());
    };
    let st = b.lock();
    let events: Vec<Value> = st
        .log
        .iter()
        .filter(|e| *e.session == *session)
        .map(|e| json!({ "dir": e.dir, "msg": e.msg }))
        .collect();
    let mut running = st.turns.values().any(|s| **s == *session);
    let mut jobs = vec![];
    for (id, (_, own)) in st.tasks.iter().filter(|(_, (s, _))| **s == *session) {
        if *own {
            running = true;
        } else {
            jobs.push(id.clone());
        }
    }
    jobs.sort();
    if st.exited {
        running = false;
        jobs.clear();
    }
    Ok(
        json!({ "events": events, "running": running, "jobs": jobs })
            .to_string()
            .into(),
    )
}

/// Gives node from's sessions and status to node to, which it has become (a
/// pull request opened from an idea), so what its agents do shows there.
/// Gives how many sessions moved.
pub fn moved(from: Str, to: Str) -> Result<i64, String> {
    let all: Vec<Arc<Bridge>> = bridges().lock().unwrap().values().cloned().collect();
    let mut n = 0;
    for b in all {
        let mut st = b.lock();
        for h in st.sessions.values_mut().filter(|h| h.whose.idea == *from) {
            h.whose.idea = to.to_string();
            n += 1;
        }
        for w in st.queue.iter_mut().filter_map(|q| q.whose.as_mut()) {
            if w.idea == *from {
                w.idea = to.to_string();
            }
        }
        for (_, idea) in st.making.values_mut().filter(|(_, i)| *i == *from) {
            *idea = to.to_string();
        }
    }
    super::grove_io::move_status(&from, &to);
    Ok(n)
}

/// The ids (as JSON text) of a session's permission requests still waiting
/// for an answer.
pub fn asking(key: Str, session: Str) -> Result<List<Str>, String> {
    Ok(bridge(&key)
        .and_then(|b| b.lock().asks.get(&*session).cloned())
        .unwrap_or_default()
        .iter()
        .map(|x| Str::from(x.as_str()))
        .collect())
}

/// Whether a turn or a background job is running in worktree, on any agent's process, shared or
/// its own: a session/prompt sent (or queued) for a session of worktree's
/// that the agent hasn't answered, however long ago, and whatever it waits
/// for (a permission request's answer, say), or a turn the agent started by
/// itself, or a background job, that it says is running. A process that has
/// exited runs none.
pub fn turning(worktree: Str) -> Result<bool, String> {
    let (turn, job) = running_in(&worktree);
    Ok(turn || job)
}

/// Whether all that Turning finds in worktree is background jobs, for
/// saying what's waited for.
pub fn only_jobs(worktree: Str) -> Result<bool, String> {
    let (turn, job) = running_in(&worktree);
    Ok(job && !turn)
}

/// Whether a turn runs in worktree, and whether a background job does.
fn running_in(worktree: &str) -> (bool, bool) {
    let (mut turn, mut job) = (false, false);
    for b in bridges().lock().unwrap().values() {
        let st = b.lock();
        if st.exited {
            continue;
        }
        let here = |s: &String| st.sessions.get(s).is_some_and(|h| h.whose.root == worktree);
        turn |= st.turns.values().any(here);
        for (_, own) in st.tasks.values().filter(|(s, _)| here(s)) {
            turn |= own;
            job |= !own;
        }
    }
    (turn, job)
}

/// Stops the agents' processes started in a worktree (kept as
/// agent:<name>@<worktree>), giving how many there were. One shared between
/// ideas (agent:<name>) isn't any worktree's: its sessions are released.
pub(super) fn stop(worktree: &str) -> i64 {
    let suffix = format!("@{worktree}");
    let mut all = bridges().lock().unwrap();
    let keys: Vec<String> = all
        .keys()
        .filter(|k| k.starts_with("agent:") && k.ends_with(&suffix))
        .cloned()
        .collect();
    for k in &keys {
        if let Some(b) = all.remove(k) {
            let mut st = b.lock();
            // No one's now: its exit says nothing on the idea's node.
            st.sessions.clear();
            st.stdin = None;
            #[cfg(unix)]
            unsafe {
                libc::kill(-(st.child.id() as i32), libc::SIGTERM);
            }
            let _ = st.child.kill();
        }
    }
    keys.len() as i64
}

/// path, made absolute without `.` and `..`; an error if it isn't absolute
/// or climbs above its root.
fn lexical(path: &str) -> Result<PathBuf, String> {
    let p = Path::new(path);
    if !p.is_absolute() {
        return Err(format!("{path} isn't an absolute path"));
    }
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::ParentDir => {
                if !out.pop() {
                    return Err(format!("{path} climbs above the root"));
                }
            }
            Component::CurDir => {}
            c => out.push(c),
        }
    }
    Ok(out)
}

/// Where path is once its symlinks are resolved, as far as it exists, and
/// an error unless that's inside root (resolved too).
fn inside(root: &str, path: &str) -> Result<PathBuf, String> {
    let root = dunce::canonicalize(root).map_err(|e| format!("cannot find the worktree: {e}"))?;
    let p = lexical(path)?;
    // The nearest part of it that exists, resolved, with the rest after it.
    let mut base = p.clone();
    let mut rest = vec![];
    let resolved = loop {
        match dunce::canonicalize(&base) {
            Ok(r) => break r,
            Err(_) => match (base.file_name().map(|n| n.to_owned()), base.parent()) {
                (Some(name), Some(parent)) => {
                    rest.push(name);
                    base = parent.to_path_buf();
                }
                _ => return Err(format!("{path} is outside the worktree")),
            },
        }
    };
    let full = rest.iter().rev().fold(resolved, |acc, n| acc.join(n));
    if full.starts_with(&root) {
        Ok(full)
    } else {
        Err(format!("{path} is outside the worktree"))
    }
}

/// Reads a text file at path, absolute and inside root once symlinks are
/// resolved.
pub fn read_text(root: Str, path: Str) -> Result<ResString, String> {
    Ok(
        match inside(&root, &path).and_then(|p| {
            std::fs::read_to_string(&p).map_err(|e| format!("cannot read {path}: {e}"))
        }) {
            Ok(t) => ResString::Ok(t.into()),
            Err(e) => err_str(e),
        },
    )
}

/// Writes a text file at path, absolute and inside root once symlinks are
/// resolved, making it and its directory if need be.
pub fn write_text(root: Str, path: Str, content: Str) -> Result<ResString, String> {
    let wrote = inside(&root, &path).and_then(|p| {
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir)
                .map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
        }
        std::fs::write(&p, content.as_bytes()).map_err(|e| format!("cannot write {path}: {e}"))
    });
    Ok(match wrote {
        Ok(()) => ResString::Ok(path),
        Err(e) => err_str(e),
    })
}
