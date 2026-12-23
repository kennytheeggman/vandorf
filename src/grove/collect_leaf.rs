//! Pure parts of collecting agents' work (collect.sys): how a wait on an
//! idea's agent goes, and a chat read out of its session's stream.

use crate::vcc::types::*;
use serde_json::{Value, json};

fn s(x: &str) -> Str {
    Str::from(x)
}

fn err(msg: String) -> Diag {
    Diag {
        msg: msg.into(),
        span: Span {
            at: 0,
            end: 0,
            file: 0,
        },
    }
}

fn to_json(v: &Value) -> Json {
    match v {
        Value::Null => Json::Null,
        Value::Bool(b) => Json::Bool(*b),
        Value::Number(n) => Json::Num(n.as_i64().unwrap_or(0)),
        Value::String(x) => Json::Str(s(x)),
        Value::Array(xs) => Json::Arr(xs.iter().map(to_json).collect()),
        Value::Object(m) => Json::Obj(
            m.iter()
                .map(|(k, v)| JsonField {
                    key: s(k),
                    value: to_json(v),
                })
                .collect(),
        ),
    }
}

/// A time as --timeout takes it, in seconds: 90, 90s, 10m, 1h30m.
pub(super) fn seconds(text: &str) -> Option<i64> {
    let mut total = 0i64;
    let mut digits = String::new();
    for c in text.chars() {
        if c.is_ascii_digit() {
            digits.push(c);
            continue;
        }
        let unit = match c {
            's' => 1,
            'm' => 60,
            'h' => 3600,
            _ => return None,
        };
        let n: i64 = std::mem::take(&mut digits).parse().ok()?;
        total = total.checked_add(n.checked_mul(unit)?)?;
    }
    match digits.as_str() {
        "" if text.is_empty() => None,
        "" => Some(total),
        // Only a bare number has no unit.
        d if d.len() == text.len() => d.parse().ok(),
        _ => None,
    }
}

/// The wait a command line asks for, of node id, from now (--until,
/// --timeout, --settle, --next).
pub fn wait_of(a: CliArgs, id: Str, now: i64) -> Result<WaitS, String> {
    let time = |f: &str| a.opts.get(&s(f)).and_then(|t| seconds(t));
    let timeout = time("timeout");
    Ok(WaitS {
        id,
        name: s(""),
        worktree: s(""),
        until: a.opts.get(&s("until")).cloned().unwrap_or_else(|| s("any")),
        next: a.next,
        base: -1,
        deadline: timeout.map_or(0, |t| now.saturating_add(t).max(1)),
        missing: 0,
        v: -1,
        state: s(""),
        settle: time("settle").unwrap_or(SETTLE),
        held: false,
    })
}

/// How many seconds to give grove's answer: at most 30, and no more than are
/// left before the deadline, but at least 1.
pub fn wait_secs(s: WaitS, now: i64) -> Result<i64, String> {
    Ok(match s.deadline {
        0 => 30,
        d => (d - now).clamp(1, 30),
    })
}

/// Whether the wait's deadline has passed.
pub fn expired(s: WaitS, now: i64) -> Result<bool, String> {
    Ok(s.deadline != 0 && now >= s.deadline)
}

/// The count of changes in GET /api/ideas/wait's answer, or -1.
pub fn count_in(answer: Str) -> Result<i64, String> {
    Ok(serde_json::from_str::<Value>(&answer)
        .ok()
        .and_then(|v| v["v"].as_i64())
        .unwrap_or(-1))
}

/// A node as the command line names it: HEAD, #<number> or an idea's id.
fn label(id: &str) -> String {
    match id.strip_prefix("pr@") {
        Some(n) => format!("#{n}"),
        None if id.is_empty() => "HEAD".into(),
        None => id.into(),
    }
}

fn named(id: &str, name: &str) -> String {
    if name.is_empty() {
        label(id)
    } else {
        format!("{} ({name})", label(id))
    }
}

/// An end of a wait: result is done, attention, waiting, gone or timeout.
fn end(code: i64, w: &WaitS, result: &str, message: &str, report: i64) -> Waited {
    let head = match result {
        "timeout" => "timed out waiting for",
        r => r,
    };
    let sep = if result == "timeout" { " " } else { ": " };
    let tail = if message.is_empty() {
        String::new()
    } else {
        format!(": {message}")
    };
    Waited {
        code,
        text: format!("{head}{sep}{}{tail}", named(&w.id, &w.name)).into(),
        json: to_json(&json!({
            "ok": true,
            "result": result,
            "id": &*w.id,
            "name": &*w.name,
            "message": message,
            "report": report,
        })),
    }
}

fn failed(code: i64, result: &str, why: &str) -> Waited {
    Waited {
        code,
        text: s(why),
        json: to_json(&json!({ "ok": false, "result": result, "error": why })),
    }
}

/// How long a done that followed a background job has to last, in seconds.
/// Claude's adapter tells of the turn that a job's end sets off at the turn's
/// first output at the latest, so it's as long as a model may take to that.
const SETTLE: i64 = 30;

/// How long an idea that's vanished may take to come back as the pull
/// request opened from it: its branch is renamed first, then pushed.
const OPENING: i64 = 60;

/// Looks for the wait's node in GET /api/ideas' answer: done or attention
/// once its agent says what's waited for, or waiting for --until turn; gone once it's discarded, merged
/// or off the map; an error when it has no agent's status to wait for; else
/// to wait again. A done right after a background job's end isn't taken
/// until it has lasted, as the turn the job's end sets off may be told of
/// only seconds later. An idea that vanishes is given a minute to come back as
/// the pull request opened from it, in the same worktree.
pub fn look(s: WaitS, tree: Str, now: i64) -> Result<Looked, String> {
    let mut w = s;
    let tree: Value = match serde_json::from_str(&tree) {
        Ok(t) => t,
        Err(e) => {
            return Ok(Looked::Settled(failed(
                4,
                "unreachable",
                &format!("grove's answer isn't JSON: {e}"),
            )));
        }
    };
    let nodes = tree["ideas"].as_array().cloned().unwrap_or_default();
    let node = nodes.iter().find(|n| n["id"] == *w.id).or_else(|| {
        nodes
            .iter()
            .find(|n| !w.worktree.is_empty() && n["kind"] == "pr" && n["worktree"] == *w.worktree)
    });
    let Some(n) = node else {
        let opening = !w.worktree.is_empty() && !w.id.starts_with("pr@");
        if opening && (w.missing == 0 || now - w.missing < OPENING) {
            if w.missing == 0 {
                w.missing = now;
            }
            return Ok(Looked::Again(w));
        }
        let why = if w.id.starts_with("pr@") {
            "it isn't on the map: merged, closed or not viewed"
        } else {
            "it isn't on the map: it has no branch"
        };
        return Ok(Looked::Settled(end(2, &w, "gone", why, 0)));
    };
    let text = |v: &Value| Str::from(v.as_str().unwrap_or(""));
    w.missing = 0;
    w.id = text(&n["id"]);
    w.name = text(&n["name"]);
    w.worktree = text(&n["worktree"]);
    let status = n["status"].as_str().unwrap_or("");
    if matches!(status, "discarded" | "merged") {
        return Ok(Looked::Settled(end(2, &w, "gone", status, 0)));
    }
    let agent = &n["agent"];
    let Some(state) = agent["state"].as_str() else {
        return Ok(Looked::Settled(failed(
            5,
            "error",
            &format!(
                "{} has no agent to wait for: grove knows only the agents it runs over ACP (grove acp, grove branch --acp), once they've had a prompt since it started",
                named(&w.id, &w.name)
            ),
        )));
    };
    let report = agent["report"].as_i64().unwrap_or(0);
    if w.base < 0 {
        w.base = report;
    }
    let message = agent["message"].as_str().unwrap_or("");
    w.state = if state == "waiting" && !message.is_empty() {
        format!("waiting on a background job: {message}").into()
    } else {
        state.into()
    };
    // Until its turn ends, done is as good as waiting, so it needn't last.
    let ended = agent["jobEnded"].as_i64().unwrap_or(0);
    w.held = state == "done" && ended > 0 && now - ended < w.settle && &*w.until != "turn";
    let wanted = match &*w.until {
        "any" => matches!(state, "done" | "attention"),
        "turn" => matches!(state, "done" | "attention" | "waiting"),
        u => u == state,
    };
    if wanted && !w.held && (!w.next || report > w.base) {
        let code = match state {
            "done" => 0,
            "waiting" => 6,
            _ => 1,
        };
        return Ok(Looked::Settled(end(code, &w, state, message, report)));
    }
    Ok(Looked::Again(w))
}

/// The end of a wait whose time ran out.
pub fn timed_out(s: WaitS) -> Result<Waited, String> {
    let state = match &*s.state {
        "" => String::new(),
        _ if s.held => "a background job of its agent's just ended, which may start a turn".into(),
        x => format!("its agent's last status is {x}"),
    };
    Ok(end(3, &s, "timeout", &state, 0))
}

/// The end of a wait that couldn't ask grove.
pub fn no_answer(why: Str) -> Result<Waited, String> {
    Ok(failed(
        4,
        "unreachable",
        &if why.starts_with("no $GROVE_URL") {
            format!("grove wait asks the running grove: {why}")
        } else {
            why.to_string()
        },
    ))
}

/// Which of an idea's sessions a command means: want, which must be one of
/// its sections', or for "" the one used most recently (recent: the open
/// ones, the latest first), else its last agent section's.
pub fn pick_session(xs: List<Section>, want: Str, recent: List<Str>) -> Result<ResAgentAt, String> {
    let at = |x: &Section| AgentAt {
        agent: x.interior.clone(),
        session: x.session.clone(),
    };
    let of = |session: &Str| xs.iter().find(|x| x.session == *session).map(at);
    if !want.is_empty() {
        return Ok(match of(&want) {
            Some(a) => ResAgentAt::Ok(a),
            None => ResAgentAt::Err(err(format!("it has no session {want}"))),
        });
    }
    let found = recent
        .iter()
        .find_map(of)
        .or_else(|| xs.iter().rev().find(|x| !x.session.is_empty()).map(at));
    Ok(match found {
        Some(a) => ResAgentAt::Ok(a),
        None => ResAgentAt::Err(err("it has no agent's session: grove acp starts one".into())),
    })
}

/// Whether xs has x.
pub fn has(xs: List<Str>, x: Str) -> Result<bool, String> {
    Ok(xs.iter().any(|y| *y == x))
}

/// Adds text to the chat: to its last entry if that's who's too, and goes on
/// it, else as a new one.
fn add(chat: &mut Vec<(&'static str, String)>, who: &'static str, text: &str, goes_on: bool) {
    match chat.last_mut() {
        Some((w, t)) if *w == who && who != "tool" && who != "note" => {
            if !goes_on && !t.is_empty() {
                t.push_str("\n\n");
            }
            t.push_str(text);
        }
        _ => chat.push((who, text.to_string())),
    }
}

/// What was said in a session, from its stream (Acp.Chat), as JSON: {"ok",
/// "idea", "agent", "session", "state" (working, a turn runs, prompted
/// or its own; asking; waiting, on a background job alone; or idle), "asking"
/// (what it wants permission for, or ""), "jobs" (what its background jobs
/// are), "answer" (what the agent last
/// said since the last prompt), "stop" (why the last turn ended, when it
/// didn't simply end)}, and with all "chat", every {"who" (user, agent,
/// tool or note), "text"} in order.
pub fn chat_json(idea: Str, at: AgentAt, log: Str, all: bool) -> Result<Json, String> {
    let log: Value = serde_json::from_str(&log).unwrap_or(Value::Null);
    let mut chat: Vec<(&'static str, String)> = vec![];
    let mut tools: Vec<(String, usize)> = vec![];
    let mut asks: Vec<(String, String)> = vec![];
    let mut turns: Vec<String> = vec![];
    let mut names: Vec<(&str, &str)> = vec![];
    let mut message = Value::Null;
    let mut stop = String::new();
    for e in log["events"].as_array().into_iter().flatten() {
        let m = &e["msg"];
        let id = m["id"].to_string();
        match (e["dir"].as_str(), m["method"].as_str()) {
            (Some("out"), Some("session/prompt")) => {
                let blocks = m["params"]["prompt"].as_array();
                let said: Vec<String> = blocks
                    .into_iter()
                    .flatten()
                    .map(|b| match b["text"].as_str() {
                        Some(t) => t.to_string(),
                        None => format!("[{}]", b["type"].as_str().unwrap_or("attachment")),
                    })
                    .collect();
                chat.push(("user", said.join("\n\n")));
                turns.push(id);
                stop.clear();
            }
            (Some("out"), None) => asks.retain(|(a, _)| *a != id),
            (Some("in"), Some("session/request_permission")) => {
                let call = &m["params"]["toolCall"];
                let what = call["title"].as_str().or(call["kind"].as_str());
                asks.push((id, what.unwrap_or("do something").to_string()));
            }
            (Some("in"), Some("_grove/exited")) => {
                chat.push(("note", "the agent exited".into()));
                asks.clear();
            }
            (Some("in"), Some("session/update")) => {
                let u = &m["params"]["update"];
                let text = u["content"]["text"].as_str().unwrap_or("");
                let same = u["messageId"] == message;
                match u["sessionUpdate"].as_str() {
                    Some("user_message_chunk") => {
                        message = u["messageId"].clone();
                        add(&mut chat, "user", text, same);
                        stop.clear();
                    }
                    Some("agent_message_chunk") => {
                        message = u["messageId"].clone();
                        add(&mut chat, "agent", text, same);
                    }
                    Some("tool_call" | "tool_call_update") => {
                        let call = u["toolCallId"].to_string();
                        let title = u["title"].as_str();
                        match tools.iter().find(|(c, _)| *c == call) {
                            Some((_, i)) => {
                                if let Some(t) = title {
                                    chat[*i].1 = t.to_string();
                                }
                            }
                            None => {
                                tools.push((call, chat.len()));
                                chat.push(("tool", title.unwrap_or("a tool").to_string()));
                            }
                        }
                    }
                    Some("async_task_spawned") => {
                        let name = [&u["description"], &u["name"]]
                            .into_iter()
                            .find_map(|x| x.as_str().filter(|x| !x.is_empty()));
                        names.push((
                            u["asyncTaskId"].as_str().unwrap_or(""),
                            name.unwrap_or("a background job"),
                        ));
                    }
                    _ => {}
                }
            }
            (Some("in"), None) if turns.contains(&id) => {
                turns.retain(|t| *t != id);
                stop = match (m.get("error"), m["result"]["stopReason"].as_str()) {
                    (Some(e), _) => {
                        format!(
                            "error: {}",
                            e["message"].as_str().unwrap_or("the turn failed")
                        )
                    }
                    (None, None | Some("end_turn")) => String::new(),
                    (None, Some(r)) => r.replace('_', " "),
                };
                if !stop.is_empty() {
                    chat.push(("note", stop.clone()));
                }
            }
            _ => {}
        }
    }
    let answer = chat
        .iter()
        .rev()
        .take_while(|(w, _)| *w != "user")
        .find(|(w, _)| *w == "agent")
        .map_or("", |(_, t)| t.as_str());
    let jobs: Vec<&str> = log["jobs"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|id| {
            let named = names.iter().rev().find(|(n, _)| id == n);
            named.map_or("a background job", |(_, name)| name)
        })
        .collect();
    let state = if !asks.is_empty() {
        "asking"
    } else if log["running"] == true {
        "working"
    } else if !jobs.is_empty() {
        "waiting"
    } else {
        "idle"
    };
    let mut out = json!({
        "ok": true,
        "idea": &*idea,
        "agent": &*at.agent,
        "session": &*at.session,
        "state": state,
        "asking": asks.first().map_or("", |(_, w)| w.as_str()),
        "jobs": jobs,
        "answer": answer,
        "stop": stop,
    });
    if all {
        out["chat"] = chat
            .iter()
            .map(|(w, t)| json!({ "who": w, "text": t }))
            .collect();
    }
    Ok(to_json(&out))
}

fn field<'a>(j: &'a Json, key: &str) -> Option<&'a Json> {
    match j {
        Json::Obj(fs) => fs.iter().find(|f| &*f.key == key).map(|f| &f.value),
        _ => None,
    }
}

fn text_of(j: &Json, key: &str) -> String {
    match field(j, key) {
        Some(Json::Str(x)) => x.to_string(),
        _ => String::new(),
    }
}

/// The chat as text: the last answer, or all of it, then in brackets whether
/// the agent is still working, what it asks, or what jobs it waits for.
pub fn chat_text(chat: Json) -> Result<Str, String> {
    let mut out = vec![];
    if let Some(Json::Arr(xs)) = field(&chat, "chat") {
        for x in xs.iter() {
            let text = text_of(x, "text");
            out.push(match text_of(x, "who").as_str() {
                "user" => format!("> {}", text.replace('\n', "\n> ")),
                "tool" => format!("- {text}"),
                "note" => format!("[{text}]"),
                _ => text,
            });
        }
    } else {
        let (answer, stop) = (text_of(&chat, "answer"), text_of(&chat, "stop"));
        if !answer.is_empty() {
            out.push(answer);
        }
        if !stop.is_empty() {
            out.push(format!("[{stop}]"));
        }
    }
    match text_of(&chat, "state").as_str() {
        "asking" => out.push(format!(
            "[waiting for permission to: {}; a person answers it in grove]",
            text_of(&chat, "asking")
        )),
        "working" => out.push("[still working]".into()),
        "waiting" => {
            let jobs: Vec<String> = match field(&chat, "jobs") {
                Some(Json::Arr(xs)) => xs
                    .iter()
                    .filter_map(|x| match x {
                        Json::Str(x) => Some(x.to_string()),
                        _ => None,
                    })
                    .collect(),
                _ => vec![],
            };
            out.push(format!(
                "[its turn is over; still running in the background: {}]",
                jobs.join(", ")
            ));
        }
        _ if out.is_empty() => out.push("[it hasn't said anything since the last prompt]".into()),
        _ => {}
    }
    Ok(out.join("\n\n").into())
}

/// The body of a prompt or chat request: {"idea", "session", "prompt",
/// "all"}.
pub fn collect_body(idea: Str, session: Str, prompt: Str, all: bool) -> Result<Str, String> {
    Ok(
        json!({ "idea": &*idea, "session": &*session, "prompt": &*prompt, "all": all })
            .to_string()
            .into(),
    )
}

/// grove's answer to a command that needs it running, or why there's none.
pub fn needs_grove(cmd: Str, answer: ResString) -> Result<ResString, String> {
    Ok(match answer {
        ResString::Err(e) if e.msg.starts_with("no $GROVE_URL") => ResString::Err(err(format!(
            "grove {cmd} goes to an agent grove runs, so it needs grove running: {}",
            e.msg
        ))),
        r => r,
    })
}

/// The body telling grove that a pull request was opened from an idea (was),
/// so its agents' status goes to the pull request's node.
pub fn opened_notice(idea: Str, was: Str) -> Result<Str, String> {
    Ok(json!({ "idea": &*idea, "was": &*was }).to_string().into())
}

/// Whether a prompt was sent.
pub fn sent_ok(r: ResInt) -> Result<bool, String> {
    Ok(matches!(r, ResInt::Ok(_)))
}
