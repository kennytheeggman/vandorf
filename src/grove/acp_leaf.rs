//! grove's behaviours on the ACP bridge's message stream (behaviours.sys):
//! pure functions of a message and a state, giving back the state and the
//! messages to route. v1 has one, the node's status.

use crate::vcc::types::*;
use serde_json::{Map as JMap, Value, json};

/// The status behaviour's state: the prompt turns running (grove's request
/// id → the session) and the permission requests waiting for an answer (the
/// agent's request ids, as JSON text).
#[derive(Default)]
struct Status {
    turns: JMap<String, Value>,
    asks: Vec<String>,
}

impl Status {
    fn read(state: &str) -> Status {
        let v: Value = serde_json::from_str(state).unwrap_or(Value::Null);
        Status {
            turns: v
                .get("turns")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default(),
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
        json!({ "turns": self.turns, "asks": self.asks })
            .to_string()
            .into()
    }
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

/// The event that no turn runs any more.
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
/// passes every message on, and says working while a prompt turn runs,
/// attention on a permission request, an error, a refusal or the agent
/// exiting mid-turn, and done when the last turn ends. It also emits
/// {"grove": "ended"} when no turn runs any more, however the last one ended.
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
            out.push(status("working", ""));
        }
        ("out", None, Some(id)) if st.asks.contains(&id) => {
            st.asks.retain(|a| *a != id);
            if st.asks.is_empty() && !st.turns.is_empty() {
                out.push(status("working", ""));
            }
        }
        ("in", Some("session/request_permission"), Some(id)) => {
            if !st.asks.contains(&id) {
                st.asks.push(id);
            }
            out.push(status("attention", &asking(&m)));
        }
        ("in", None, Some(id)) if st.turns.contains_key(&id) => {
            st.turns.remove(&id);
            let stop = m["result"]["stopReason"].as_str().unwrap_or("");
            if let Some(e) = m.get("error") {
                let why = e["message"].as_str().unwrap_or("the turn failed");
                out.push(status("attention", &format!("error: {why}")));
            } else if stop == "refusal" {
                out.push(status("attention", "the agent refused"));
            } else if st.turns.is_empty() && st.asks.is_empty() {
                let said = match stop {
                    "" | "end_turn" => String::new(),
                    s => s.replace('_', " "),
                };
                out.push(status("done", &said));
            }
            if st.turns.is_empty() {
                out.push(ended());
            }
        }
        ("in", Some("_grove/exited"), _) => {
            if !st.turns.is_empty() || !st.asks.is_empty() {
                out.push(status("attention", "the agent exited mid-turn"));
            }
            if !st.turns.is_empty() {
                out.push(ended());
            }
            st = Status::default();
        }
        _ => {}
    }
    Ok(Behaved {
        state: st.text(),
        out: out.into(),
    })
}
