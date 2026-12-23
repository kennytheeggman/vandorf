//! grove's behaviours on the ACP bridge's message stream (behaviours.sys):
//! pure functions of a message and a state, giving back the state and the
//! messages to route. v1 has one, the node's status.

use crate::vcc::types::*;
use serde_json::{Map as JMap, Value, json};

/// The status behaviour's state: the prompt turns running (grove's request
/// id → the session), the permission requests waiting for an answer (the
/// agent's request ids, as JSON text), the turns the agent started by itself
/// and its background jobs (their task ids → what they are), the sessions
/// being loaded (grove's request id → the session), and the state last said.
#[derive(Default)]
struct Status {
    turns: JMap<String, Value>,
    asks: Vec<String>,
    own: JMap<String, Value>,
    jobs: JMap<String, Value>,
    loading: JMap<String, Value>,
    said: String,
}

impl Status {
    fn read(state: &str) -> Status {
        let v: Value = serde_json::from_str(state).unwrap_or(Value::Null);
        let map = |k: &str| v[k].as_object().cloned().unwrap_or_default();
        Status {
            turns: map("turns"),
            own: map("own"),
            jobs: map("jobs"),
            loading: map("loading"),
            said: v["said"].as_str().unwrap_or("").into(),
            asks: v
                .get("asks")
                .and_then(Value::as_array)
                .map(|xs| {
                    xs.iter()
                        .filter_map(|x| x.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default(),
        }
    }

    fn text(&self) -> Str {
        json!({
            "turns": self.turns, "asks": self.asks, "own": self.own,
            "jobs": self.jobs, "loading": self.loading, "said": self.said
        })
        .to_string()
        .into()
    }

    /// Whether a turn runs, prompted or the agent's own.
    fn active(&self) -> bool {
        !self.turns.is_empty() || !self.own.is_empty()
    }

    /// Whether neither a turn nor a background job runs.
    fn free(&self) -> bool {
        !self.active() && self.jobs.is_empty()
    }

    /// Says a state on the node.
    fn say(&mut self, out: &mut Vec<Routed>, state: &str, message: &str) {
        self.said = state.into();
        out.push(status(state, message));
    }

    /// Says how things stand with no turn running and nothing asked: waiting
    /// while a background job runs, or else done, with message.
    fn rest(&mut self, out: &mut Vec<Routed>, message: &str) {
        let Some(job) = self.jobs.values().next() else {
            return self.say(out, "done", message);
        };
        let what = job.as_str().unwrap_or("").to_string();
        let more = match self.jobs.len() {
            1 => String::new(),
            n => format!(" (and {} more)", n - 1),
        };
        self.say(out, "waiting", &format!("{what}{more}"));
    }

    /// Takes a task the agent says it started: a turn of its own, or a
    /// background job.
    fn spawned(&mut self, u: &Value, out: &mut Vec<Routed>) {
        let Some(task) = u["asyncTaskId"].as_str() else {
            return;
        };
        let name = [&u["description"], &u["name"]]
            .into_iter()
            .find_map(|x| x.as_str().filter(|x| !x.is_empty()))
            .unwrap_or("a background job");
        if own_turn(u) {
            self.own.insert(task.into(), name.into());
            if self.asks.is_empty() {
                self.say(out, "working", "");
            }
        } else {
            self.jobs.insert(task.into(), name.into());
            // A job started outside a turn. Attention stays until a turn.
            if !self.active() && self.asks.is_empty() && self.said != "attention" {
                self.rest(out, "");
            }
        }
    }

    /// Takes a task's new state, if it ended: what's left running is said,
    /// unless something needs attention.
    fn task_state(&mut self, u: &Value, out: &mut Vec<Routed>) {
        let task = u["asyncTaskId"].as_str().unwrap_or("");
        let state = u["state"].as_str().unwrap_or("");
        if !task_over(state) {
            return;
        }
        if self.own.remove(task).is_some() {
            if state == "failed" {
                let why = u["summary"].as_str().unwrap_or("the turn failed");
                self.say(out, "attention", &format!("error: {why}"));
            } else if !self.active() && self.asks.is_empty() {
                self.rest(out, if state == "completed" { "" } else { state });
            }
        } else if self.jobs.remove(task).is_some() {
            if !self.active() && self.said == "waiting" {
                self.rest(out, "");
            }
        } else {
            return;
        }
        if self.free() {
            out.push(ended());
        }
    }
}

/// Whether a task an agent says it started (async_task_spawned) is a turn
/// of its own, with no prompt, and not a background job.
pub(super) fn own_turn(update: &Value) -> bool {
    update["taskType"] == "turn"
}

/// Whether a task in this state (async_task_state_update) has ended.
pub(super) fn task_over(state: &str) -> bool {
    !matches!(state, "" | "running" | "paused")
}

fn routed(to: &str, msg: &str) -> Routed {
    Routed {
        to: to.into(),
        msg: msg.into(),
    }
}

fn status(state: &str, message: &str) -> Routed {
    routed(
        "grove",
        &json!({ "grove": "status", "state": state, "message": message }).to_string(),
    )
}

/// The event that no turn or background job runs any more.
fn ended() -> Routed {
    routed("grove", &json!({ "grove": "ended" }).to_string())
}

/// A request's or response's id as JSON text, the key it's kept by.
fn id_key(m: &Value) -> Option<String> {
    m.get("id").filter(|v| !v.is_null()).map(Value::to_string)
}

/// What a permission request asks to do, for the node's tooltip.
fn asking(m: &Value) -> String {
    let call = &m["params"]["toolCall"];
    let what = call["title"]
        .as_str()
        .or_else(|| call["kind"].as_str())
        .unwrap_or("");
    if what.is_empty() {
        "wants permission".into()
    } else {
        format!("wants to: {what}")
    }
}

/// Sees one JSON-RPC message, going "in" (from the agent) or "out" (to it),
/// with the state it gave back last ("" at first). It passes the message on
/// (routed onward: in to the page, out to the agent), drops, changes or
/// answers it (routed back), or emits grove events. The status behaviour
/// passes every message on, and says working while a turn runs, prompted or
/// one the agent started by itself, attention on a permission request, an
/// error, a refusal or the agent exiting with something running, waiting
/// when the last turn has ended but a background job runs, and done when
/// nothing does, or what did was closed with its session. It also emits {"grove": "ended"} when no turn or job runs
/// any more, however the last one ended. The agent's own turns and jobs are the
/// async_task_* updates of those that send them (InitializeParams); the ones
/// a session replays as it loads are over, and count for nothing.
pub fn on_message(direction: Str, msg: Str, state: Str) -> Result<Behaved, String> {
    let mut st = Status::read(&state);
    let onward = if &*direction == "in" { "page" } else { "agent" };
    let mut out = vec![routed(onward, &msg)];
    let m: Value = serde_json::from_str(&msg).unwrap_or(Value::Null);
    let method = m.get("method").and_then(Value::as_str);
    let id = id_key(&m);
    match (&*direction, method, id) {
        ("out", Some("session/prompt"), Some(id)) => {
            let session = m["params"]["sessionId"].clone();
            st.turns.insert(id, session);
            st.say(&mut out, "working", "");
        }
        ("out", Some("session/load"), Some(id)) => {
            st.loading.insert(id, m["params"]["sessionId"].clone());
        }
        ("in", None, Some(id)) if st.loading.contains_key(&id) => {
            st.loading.remove(&id);
        }
        ("in", Some("session/update"), _)
            if !st.loading.values().any(|s| *s == m["params"]["sessionId"]) =>
        {
            let u = &m["params"]["update"];
            match u["sessionUpdate"].as_str() {
                Some("async_task_spawned") => st.spawned(u, &mut out),
                Some("async_task_state_update") => st.task_state(u, &mut out),
                _ => {}
            }
        }
        ("out", None, Some(id)) if st.asks.contains(&id) => {
            st.asks.retain(|a| *a != id);
            if st.asks.is_empty() && st.active() {
                st.say(&mut out, "working", "");
            } else if st.asks.is_empty() && !st.jobs.is_empty() {
                st.rest(&mut out, "");
            }
        }
        ("in", Some("session/request_permission"), Some(id)) => {
            if !st.asks.contains(&id) {
                st.asks.push(id);
            }
            st.say(&mut out, "attention", &asking(&m));
        }
        ("in", None, Some(id)) if st.turns.contains_key(&id) => {
            st.turns.remove(&id);
            let stop = m["result"]["stopReason"].as_str().unwrap_or("");
            if let Some(e) = m.get("error") {
                let why = e["message"].as_str().unwrap_or("the turn failed");
                st.say(&mut out, "attention", &format!("error: {why}"));
            } else if stop == "refusal" {
                st.say(&mut out, "attention", "the agent refused");
            } else if !st.active() && st.asks.is_empty() {
                let said = match stop {
                    "" | "end_turn" => String::new(),
                    s => s.replace('_', " "),
                };
                st.rest(&mut out, &said);
            }
            if st.free() {
                out.push(ended());
            }
        }
        ("in", Some("_grove/exited"), _) => {
            if st.active() || !st.asks.is_empty() {
                st.say(&mut out, "attention", "the agent exited mid-turn");
            } else if !st.jobs.is_empty() {
                let why = "the agent exited with a background job running";
                st.say(&mut out, "attention", why);
            }
            if !st.free() {
                out.push(ended());
            }
            st = Status::default();
        }
        // Its session was closed: what the agent left unanswered or running
        // there is over. grove's own, so it isn't passed on.
        ("in", Some("_grove/closed"), _) => {
            out.clear();
            let p = &m["params"];
            let left =
                |k: &str, id: &str| p[k].as_array().is_some_and(|xs| xs.iter().any(|x| x == id));
            let count = |st: &Status| (st.turns.len() + st.own.len(), st.asks.len(), st.jobs.len());
            let was = count(&st);
            st.turns.retain(|_, s| *s != p["sessionId"]);
            st.loading.retain(|_, s| *s != p["sessionId"]);
            st.own.retain(|id, _| !left("tasks", id));
            st.jobs.retain(|id, _| !left("tasks", id));
            st.asks.retain(|id| !left("asks", id));
            let now = count(&st);
            let (turn, ask, job) = (now.0 < was.0, now.1 < was.1, now.2 < was.2);
            if st.asks.is_empty() {
                if st.active() {
                    if ask {
                        st.say(&mut out, "working", "");
                    }
                } else if turn || ask || (job && st.said == "waiting") {
                    st.rest(&mut out, "closed");
                }
            }
            if (turn || job) && st.free() {
                out.push(ended());
            }
        }
        _ => {}
    }
    Ok(Behaved {
        state: st.text(),
        out: out.into(),
    })
}
