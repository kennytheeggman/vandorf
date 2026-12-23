//! grove following the tracked branch's leaves (follow.sys): pure functions
//! over where nodes stand in the queue, what git printed, and agents'
//! statuses.

use crate::vcc::types::*;

fn s(x: &str) -> Str {
    x.into()
}

fn standing(state: &str) -> Standing {
    Standing {
        state: s(state),
        why: s(""),
        parent: s(""),
        head: s(""),
        seen: false,
    }
}

/// No standing: up to date, or nothing known.
pub fn nothing(_n: i64) -> Result<Standing, String> {
    Ok(standing(""))
}

/// Queued, to be rebased onto its parent.
pub fn queued(_n: i64) -> Result<Standing, String> {
    Ok(standing("queued"))
}

/// The state of id in m (see Standing), or "" if it has none.
pub fn state_of(m: Map<Str, Standing>, id: Str) -> Result<Str, String> {
    Ok(m.get(&id).map_or(s(""), |x| x.state.clone()))
}

/// What holds a node back, from its ancestors in xs (its line up to HEAD, "",
/// and HEAD's own standing, or up to a loose pull request): "drop" if one is
/// in conflict, "wait" if one is queued, waiting or to be pulled, else "".
pub fn holding(xs: List<Idea>, m: Map<Str, Standing>, id: Str) -> Result<Str, String> {
    let parent_of = |id: &str| {
        xs.iter()
            .find(|i| &*i.id == id)
            .map(|i| i.parent.to_string())
    };
    let mut at = parent_of(&id);
    let mut seen = std::collections::BTreeSet::new();
    while let Some(p) = at {
        // A loose pull request's line ends there: its parent is "@".
        if !seen.insert(p.clone()) || p == "@" {
            break;
        }
        match m.get(&s(&p)).map(|x| &*x.state) {
            Some("conflict") => return Ok(s("drop")),
            Some("queued") | Some("waiting") | Some("pull") => return Ok(s("wait")),
            _ => {}
        }
        if p.is_empty() {
            break;
        }
        // Past the active ideas, the line goes on to HEAD.
        at = Some(parent_of(&p).unwrap_or_default());
    }
    Ok(s(""))
}

/// The files git merge-tree --write-tree --name-only --no-messages printed
/// for a conflict (its tree, then a file a line); none if out isn't that (git
/// failed some other way).
pub fn conflict_files(out: Str) -> Result<List<Str>, String> {
    let mut lines = out.lines();
    let tree = lines.next().unwrap_or("").trim();
    if !(tree.len() == 40 || tree.len() == 64) || !tree.chars().all(|c| c.is_ascii_hexdigit()) {
        return Ok(List::default());
    }
    let mut files: Vec<Str> = vec![];
    for l in lines.map(str::trim).take_while(|l| !l.is_empty()) {
        if !files.iter().any(|f| &**f == l) {
            files.push(s(l));
        }
    }
    Ok(files.into())
}

/// Why a conflict stops an idea: conflicts in: and the files.
pub fn conflict_why(files: List<Str>) -> Result<Str, String> {
    Ok(format!(
        "conflicts in: {}",
        files
            .iter()
            .map(|f| f.to_string())
            .collect::<Vec<_>>()
            .join(", ")
    )
    .into())
}

/// The commit git replay moved branch to, from its `update <ref> <new> <old>`
/// lines; d when it printed none (there was nothing to replay).
pub fn replayed_head(out: Str, d: Str) -> Result<Str, String> {
    Ok(out
        .lines()
        .filter_map(|l| {
            let w: Vec<&str> = l.split_whitespace().collect();
            (w.len() >= 3 && w[0] == "update").then(|| s(w[2]))
        })
        .last()
        .unwrap_or(d))
}

/// How HEAD stands to its upstream, from `git rev-list --left-right --count
/// HEAD...@{upstream}` as CountsOf gives it ("1 2"): same (nothing to pull),
/// forward (only behind: it can fast-forward), or diverged (both).
pub fn head_move(counts: Str) -> Result<Str, String> {
    let n: Vec<i64> = counts
        .split_whitespace()
        .filter_map(|x| x.parse().ok())
        .collect();
    Ok(s(match n.as_slice() {
        [ahead, behind] if *behind > 0 && *ahead > 0 => "diverged",
        [_, behind] if *behind > 0 => "forward",
        _ => "same",
    }))
}

/// The names of the ideas of xs that are waiting, to be pulled or in
/// conflict, each with why.
pub fn held(xs: List<Idea>, m: Map<Str, Standing>) -> Result<List<Str>, String> {
    Ok(xs
        .iter()
        .filter_map(|i| {
            let st = m.get(&i.id)?;
            if !matches!(&*st.state, "waiting" | "pull" | "conflict") {
                return None;
            }
            let name = if i.name.is_empty() { &i.id } else { &i.name };
            Some(format!("{name} ({})", st.why).into())
        })
        .collect())
}

/// Where each node stands as JSON: an object by id, each {state, why,
/// parent, head, seen}.
pub fn standings_json(m: Map<Str, Standing>) -> Result<Json, String> {
    Ok(Json::Obj(
        m.iter()
            .map(|(id, st)| JsonField {
                key: id.clone(),
                value: Json::Obj(
                    [
                        ("state", Json::Str(st.state.clone())),
                        ("why", Json::Str(st.why.clone())),
                        ("parent", Json::Str(st.parent.clone())),
                        ("head", Json::Str(st.head.clone())),
                        ("seen", Json::Bool(st.seen)),
                    ]
                    .into_iter()
                    .map(|(k, v)| JsonField {
                        key: s(k),
                        value: v,
                    })
                    .collect(),
                ),
            })
            .collect(),
    ))
}

/// What agents last said of each node as JSON: an object by id, each {state,
/// message, seen, report}.
pub fn agents_json(m: Map<Str, AgentStatus>) -> Result<Json, String> {
    Ok(Json::Obj(
        m.iter()
            .map(|(id, a)| JsonField {
                key: id.clone(),
                value: Json::Obj(
                    [
                        ("state", Json::Str(a.state.clone())),
                        ("message", Json::Str(a.message.clone())),
                        ("seen", Json::Bool(a.seen)),
                        ("report", Json::Num(a.report)),
                        ("jobEnded", Json::Num(a.job_ended)),
                    ]
                    .into_iter()
                    .map(|(k, v)| JsonField {
                        key: s(k),
                        value: v,
                    })
                    .collect(),
                ),
            })
            .collect(),
    ))
}

fn get<'a>(j: &'a Json, key: &str) -> Option<&'a Json> {
    match j {
        Json::Obj(fs) => fs.iter().find(|f| &*f.key == key).map(|f| &f.value),
        _ => None,
    }
}

fn text(j: &Json, key: &str) -> Str {
    match get(j, key) {
        Some(Json::Str(x)) => x.clone(),
        _ => s(""),
    }
}

/// What agents last said of each node, from the running grove's answer to
/// /api/agent/follow ("agents": AgentsJson); none if it couldn't be asked or
/// said something else.
pub fn agents_of(r: ResJson) -> Result<Map<Str, AgentStatus>, String> {
    let num = |j: &Json, key: &str| match get(j, key) {
        Some(Json::Num(n)) => *n,
        _ => 0,
    };
    let ResJson::Ok(j) = r else {
        return Ok(Map::default());
    };
    let Some(Json::Obj(fs)) = get(&j, "agents") else {
        return Ok(Map::default());
    };
    Ok(fs
        .iter()
        .map(|f| {
            (
                f.key.clone(),
                AgentStatus {
                    state: text(&f.value, "state"),
                    message: text(&f.value, "message"),
                    seen: matches!(get(&f.value, "seen"), Some(Json::Bool(true))),
                    report: num(&f.value, "report"),
                    job_ended: num(&f.value, "jobEnded"),
                },
            )
        })
        .collect())
}

/// Where each node stands, from the running grove's answer to
/// /api/agent/follow ({"ok", "follow": StandingsJson}); none if it couldn't
/// be asked or said something else.
pub fn standings_of(r: ResJson) -> Result<Map<Str, Standing>, String> {
    let ResJson::Ok(j) = r else {
        return Ok(Map::default());
    };
    let Some(Json::Obj(fs)) = get(&j, "follow") else {
        return Ok(Map::default());
    };
    Ok(fs
        .iter()
        .map(|f| {
            (
                f.key.clone(),
                Standing {
                    state: text(&f.value, "state"),
                    why: text(&f.value, "why"),
                    parent: text(&f.value, "parent"),
                    head: text(&f.value, "head"),
                    seen: matches!(get(&f.value, "seen"), Some(Json::Bool(true))),
                },
            )
        })
        .collect())
}
