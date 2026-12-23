//! The ACP bridge's leaves (acp.sys): pure functions over JSON-RPC messages,
//! as JSON text: what grove sends an agent, what it makes of what an agent
//! sends, and the answers the agent page reads.

use crate::vcc::types::*;
use serde_json::{Value, json};

fn parse(msg: &str) -> Value {
    serde_json::from_str(msg).unwrap_or(Value::Null)
}

fn to_text(v: Value) -> Result<Str, String> {
    Ok(v.to_string().into())
}

/// The key an agent's process is kept by in a worktree.
pub fn agent_key(name: Str, worktree: Str) -> Result<Str, String> {
    Ok(format!("agent:{name}@{worktree}").into())
}

/// The key an agent's process is kept by when every idea shares it.
pub fn shared_key(name: Str) -> Result<Str, String> {
    Ok(format!("agent:{name}").into())
}

/// The first three words of `npx -y <package> ...`, and what's after them,
/// if a command is that.
fn npx_words(cmd: &str) -> Option<(&str, &str)> {
    let mut rest = cmd.trim_start();
    let mut words = [""; 3];
    for w in &mut words {
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        *w = &rest[..end];
        rest = rest[end..].trim_start();
    }
    let [npx, yes, package] = words;
    (npx == "npx" && matches!(yes, "-y" | "--yes")).then_some((package, rest))
}

/// The npm package a command runs with npx (`npx -y <package> ...`), if
/// it's one grove keeps a copy of: named plainly (its latest version) or
/// at an exact version. "" for any other command, tag or range.
pub fn npx_package(cmd: Str) -> Result<Str, String> {
    let Some((package, _)) = npx_words(&cmd) else {
        return Ok(s(""));
    };
    let word = |x: &str| {
        !x.is_empty()
            && !x.starts_with(['.', '-'])
            && x.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    let (scope, rest) = match package.strip_prefix('@') {
        Some(p) => p.split_once('/').unwrap_or(("", "")),
        None => ("none", package),
    };
    let (name, version) = rest
        .split_once('@')
        .map_or((rest, None), |(n, v)| (n, Some(v)));
    let exact = version.is_none_or(|v| {
        let core = v.split(['-', '+']).next().unwrap_or("");
        core.split('.').count() == 3
            && core
                .split('.')
                .all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
            && v.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '+'))
    });
    Ok(if word(scope) && word(name) && exact {
        package.into()
    } else {
        s("")
    })
}

/// The command `npx -y <package> ...` with program, a path, in place of
/// npx and the package; as it is for program "".
pub fn without_npx(cmd: Str, program: Str) -> Result<Str, String> {
    Ok(match npx_words(&cmd) {
        Some((_, rest)) if !program.is_empty() => {
            let quoted = format!("'{}'", program.replace('\'', "'\\''"));
            format!("{quoted} {rest}").trim_end().into()
        }
        _ => cmd,
    })
}

/// What grove does with a message an agent sends it, by its kind: "read" and
/// "write" for fs/read_text_file and fs/write_text_file, "refuse" for any
/// other request but session/request_permission (terminal/*, elicitation,
/// extensions), "" for what goes on the stream (notifications, answers and
/// permission requests).
pub fn acp_serves(msg: Str) -> Result<Str, String> {
    let m = parse(&msg);
    let is_request = m.get("id").is_some_and(|v| !v.is_null());
    Ok(
        match (m.get("method").and_then(Value::as_str), is_request) {
            (Some("fs/read_text_file"), true) => "read",
            (Some("fs/write_text_file"), true) => "write",
            (Some("session/request_permission"), true) => "",
            (Some(_), true) => "refuse",
            _ => "",
        }
        .into(),
    )
}

/// A message's method, or "".
pub fn rpc_method(msg: Str) -> Result<Str, String> {
    Ok(parse(&msg)["method"].as_str().unwrap_or("").into())
}

/// A string of a message's params, or "".
pub fn rpc_param(msg: Str, key: Str) -> Result<Str, String> {
    Ok(parse(&msg)["params"][&*key].as_str().unwrap_or("").into())
}

/// The answer to a request, with result (JSON text).
pub fn rpc_result(req: Str, result: Str) -> Result<Str, String> {
    let id = parse(&req)["id"].clone();
    to_text(json!({ "jsonrpc": "2.0", "id": id, "result": parse(&result) }))
}

/// The error answering a request, with a JSON-RPC code and a message.
pub fn rpc_error(req: Str, code: i64, message: Str) -> Result<Str, String> {
    let id = parse(&req)["id"].clone();
    to_text(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": &*message } }))
}

/// A notification of method with params (JSON text).
pub fn rpc_notice(method: Str, params: Str) -> Result<Str, String> {
    to_text(json!({ "jsonrpc": "2.0", "method": &*method, "params": parse(&params) }))
}

/// The result of fs/read_text_file: {"content"}, the lines of text that the
/// request's line (from 1) and limit ask for, all of them without.
pub fn read_result(req: Str, text: Str) -> Result<Str, String> {
    let p = &parse(&req)["params"];
    let line = p["line"].as_u64().unwrap_or(1).max(1) as usize;
    let limit = p["limit"].as_u64().map(|n| n as usize);
    let content = if line == 1 && limit.is_none() {
        text.to_string()
    } else {
        let lines = text.split_inclusive('\n').skip(line - 1);
        match limit {
            Some(n) => lines.take(n).collect(),
            None => lines.collect(),
        }
    };
    to_text(json!({ "content": content }))
}

/// initialize's params: ACP version 1, and the client's capabilities: files
/// read and written (fs), no terminals, compactions told as updates of their
/// own (session.compaction), not as messages, and the turns the agent starts
/// by itself and its background jobs told as async_task_* updates: JetBrains'
/// AIR extension (asyncTasks), which Claude's and Codex's adapters have, until
/// ACP v2 has them as its own.
pub fn initialize_params(_n: i64) -> Result<Str, String> {
    to_text(json!({
        "protocolVersion": 1,
        "clientCapabilities": {
            "fs": { "readTextFile": true, "writeTextFile": true },
            "terminal": false,
            "session": { "compaction": {} },
            "_meta": { "jetbrains": { "air": { "version": 1, "capabilities": ["asyncTasks"] } } }
        },
        "clientInfo": { "name": "grove", "title": "grove", "version": env!("CARGO_PKG_VERSION") }
    }))
}

/// Why initialize's result can't be worked with (another protocol version),
/// or "".
pub fn init_problem(init: Str) -> Result<Str, String> {
    Ok(match parse(&init)["protocolVersion"].as_u64() {
        Some(1) => s(""),
        Some(v) => format!("it speaks ACP version {v}, grove speaks version 1").into(),
        None => s("its answer to initialize has no protocolVersion"),
    })
}

fn s(x: &str) -> Str {
    x.into()
}

/// Whether initialize's result says the agent loads sessions (loadSession).
pub fn can_load(init: Str) -> Result<bool, String> {
    Ok(parse(&init)["agentCapabilities"]["loadSession"]
        .as_bool()
        .unwrap_or(false))
}

/// Whether initialize's result says the agent lists sessions
/// (sessionCapabilities.list), with their titles.
pub fn can_list(init: Str) -> Result<bool, String> {
    Ok(parse(&init)["agentCapabilities"]["sessionCapabilities"]["list"].is_object())
}

/// Whether initialize's result says the agent closes a session on its own
/// (sessionCapabilities.close), leaving its others.
pub fn can_close(init: Str) -> Result<bool, String> {
    Ok(parse(&init)["agentCapabilities"]["sessionCapabilities"]["close"].is_object())
}

/// session/list's params: the sessions of the worktree.
pub fn list_params(cwd: Str) -> Result<Str, String> {
    to_text(json!({ "cwd": &*cwd }))
}

/// The title session/list's result gives a session, or "".
pub fn title_in(list: Str, session: Str) -> Result<Str, String> {
    let v = parse(&list);
    let title = v["sessions"]
        .as_array()
        .and_then(|xs| {
            xs.iter()
                .find(|x| x["sessionId"].as_str() == Some(&*session))
        })
        .and_then(|x| x["title"].as_str())
        .unwrap_or("");
    Ok(title.into())
}

/// What new and loaded sessions pass Claude's agent.
fn session_meta() -> Value {
    json!({ "claudeCode": { "options": { "promptSuggestions": false } } })
}

/// What grove tells an agent about where it is, added to its system prompt.
const NOTE: &str = "You were started by grove, which keeps this repository's work as a tree of \
ideas, each a git branch with a worktree of its own; you're in one of them, the worktree you were \
started in. Before handing work to another agent, waiting for one or reading its result, branching, \
or opening a pull request, run `\"$GROVE_BIN\" help agents`, which says how.";

/// Adds NOTE to a session's params, if the agent takes additions to its
/// system prompt; otherwise it isn't told.
fn with_note(mut params: Value, init: &str) -> Value {
    if parse(init)["agentCapabilities"]["sessionCapabilities"]["systemPrompt"].is_object() {
        params["systemPrompt"] =
            json!({ "mode": "append", "content": [{ "type": "text", "text": NOTE }] });
    }
    params
}

/// session/new's params: the worktree as cwd, no MCP servers, and for
/// Claude's agent, no suggestions of a next prompt: it makes them for clients
/// of the AIR extension, at a request a turn, and grove shows none. If
/// initialize's result says the agent takes additions to its system prompt
/// (sessionCapabilities.systemPrompt), also a note that it's in grove and how
/// to read the guide for agents.
pub fn new_session_params(cwd: Str, init: Str) -> Result<Str, String> {
    let params = json!({ "cwd": &*cwd, "mcpServers": [], "_meta": session_meta() });
    to_text(with_note(params, &init))
}

/// session/load's params: the session, the worktree as cwd, no MCP servers,
/// and the rest as for a new one (NewSessionParams).
pub fn load_session_params(cwd: Str, session: Str, init: Str) -> Result<Str, String> {
    let params = json!({
        "sessionId": &*session, "cwd": &*cwd, "mcpServers": [], "_meta": session_meta()
    });
    to_text(with_note(params, &init))
}

/// session/prompt's params from the page's request (JSON text): its
/// "prompt", ACP content blocks (text, image, resource, resource_link; any
/// other kind is left out), or else its "text" as one text block.
pub fn prompt_params(session: Str, body: Str) -> Result<Str, String> {
    let b = parse(&body);
    let blocks: Vec<Value> = b["prompt"]
        .as_array()
        .map(|xs| {
            xs.iter()
                .filter(|x| {
                    matches!(
                        x["type"].as_str(),
                        Some("text" | "image" | "resource" | "resource_link")
                    )
                })
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let blocks = if blocks.is_empty() {
        vec![json!({ "type": "text", "text": b["text"].as_str().unwrap_or("") })]
    } else {
        blocks
    };
    to_text(json!({ "sessionId": &*session, "prompt": blocks }))
}

/// session/set_config_option's params: a select's value.
pub fn config_params(session: Str, config: Str, value: Str) -> Result<Str, String> {
    to_text(json!({ "sessionId": &*session, "configId": &*config, "value": &*value }))
}

/// A session/update for the stream with the session's config options as
/// set_config_option's result gives them.
pub fn config_update(session: Str, result: Str) -> Result<Str, String> {
    to_text(json!({
        "jsonrpc": "2.0",
        "method": "session/update",
        "params": { "sessionId": &*session, "update": { "sessionUpdate": "config_option_update", "configOptions": parse(&result)["configOptions"].clone() } }
    }))
}

/// {"sessionId"}: session/cancel's and session/close's params.
pub fn session_params(session: Str) -> Result<Str, String> {
    to_text(json!({ "sessionId": &*session }))
}

/// session/set_mode's params.
pub fn mode_params(session: Str, mode: Str) -> Result<Str, String> {
    to_text(json!({ "sessionId": &*session, "modeId": &*mode }))
}

/// A session/update for the stream saying a session's mode is now mode.
pub fn mode_update(session: Str, mode: Str) -> Result<Str, String> {
    to_text(json!({
        "jsonrpc": "2.0",
        "method": "session/update",
        "params": { "sessionId": &*session, "update": { "sessionUpdate": "current_mode_update", "currentModeId": &*mode } }
    }))
}

/// The answer to a permission request (its id as JSON text): the option
/// picked, or cancelled for "".
pub fn permission_answer(id: Str, option: Str) -> Result<Str, String> {
    let outcome = if option.is_empty() {
        json!({ "outcome": "cancelled" })
    } else {
        json!({ "outcome": "selected", "optionId": &*option })
    };
    to_text(json!({ "jsonrpc": "2.0", "id": parse(&id), "result": { "outcome": outcome } }))
}

/// The sessionId of session/new's result, or "".
pub fn session_of(result: Str) -> Result<Str, String> {
    Ok(parse(&result)["sessionId"].as_str().unwrap_or("").into())
}

/// What grove keeps of a session from its session/new or session/load
/// result, as JSON text: {"modes", "configOptions"}, each null without.
pub fn state_of(result: Str) -> Result<Str, String> {
    let r = parse(&result);
    to_text(json!({ "modes": r["modes"].clone(), "configOptions": r["configOptions"].clone() }))
}

/// What opening a session answers: {"ok": true, "session", "title" (the
/// session's, "" if it has none yet), "modes", "configOptions" (from its
/// state), "prompt" (initialize's promptCapabilities: what a prompt can
/// carry besides text), "agent" (initialize's agentInfo), "load" (whether
/// it loads sessions)}.
pub fn open_answer(session: Str, title: Str, state: Str, init: Str) -> Result<Str, String> {
    let i = parse(&init);
    let st = parse(&state);
    let prompt = match &i["agentCapabilities"]["promptCapabilities"] {
        Value::Object(_) => i["agentCapabilities"]["promptCapabilities"].clone(),
        _ => json!({}),
    };
    to_text(json!({
        "ok": true,
        "session": &*session,
        "title": &*title,
        "modes": st["modes"].clone(),
        "configOptions": st["configOptions"].clone(),
        "prompt": prompt,
        "agent": i["agentInfo"].clone(),
        "load": i["agentCapabilities"]["loadSession"].as_bool().unwrap_or(false)
    }))
}

/// Answers 200 with a JSON text as it is.
pub fn raw_api(body: Str) -> Result<HttpResponse, String> {
    Ok(HttpResponse {
        status: 200,
        headers: [(s("Content-Type"), s("application/json"))]
            .into_iter()
            .collect(),
        body,
    })
}

/// q[k], or "".
pub fn query_or(q: Map<Str, Str>, k: Str) -> Result<Str, String> {
    Ok(q.get(&k).cloned().unwrap_or_default())
}
