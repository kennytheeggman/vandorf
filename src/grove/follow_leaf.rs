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

/// The state of id in m: queued, waiting, conflict, or "" if it has none.
pub fn state_of(m: Map<Str, Standing>, id: Str) -> Result<Str, String> {
    Ok(m.get(&id).map_or(s(""), |x| x.state.clone()))
}

/// What holds an idea back, from its ancestors in xs (its line up to HEAD,
/// "", and HEAD's own standing): "drop" if one is in conflict, "wait" if one
/// is queued or waiting, else "".
pub fn holding(xs: List<Idea>, m: Map<Str, Standing>, id: Str) -> Result<Str, String> {
    let parent_of = |id: &str| {
        xs.iter()
            .find(|i| &*i.id == id)
            .map(|i| i.parent.to_string())
    };
    let mut at = parent_of(&id);
    let mut seen = std::collections::BTreeSet::new();
    while let Some(p) = at {
        if !seen.insert(p.clone()) {
            break;
        }
        match m.get(&s(&p)).map(|x| &*x.state) {
            Some("conflict") => return Ok(s("drop")),
            Some("queued") | Some("waiting") => return Ok(s("wait")),
            _ => {}
        }
        // A pull request's line ends there: it follows nothing.
        if p.is_empty() || p.contains('@') {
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

/// Whether an agent's working status (reported at, in seconds) is stale by
/// now: past an hour, or when the idea has terminals grove opened (mine)
/// that are running (live) and every one of them is at its prompt (idle), so
/// the agent's program has exited. With none running, only the hour tells.
pub fn working_stale(
    at: i64,
    now: i64,
    mine: List<i64>,
    live: List<i64>,
    idle: List<i64>,
) -> Result<bool, String> {
    if now - at > 3600 {
        return Ok(true);
    }
    let running: Vec<i64> = mine.iter().copied().filter(|t| live.contains(t)).collect();
    Ok(!running.is_empty() && running.iter().all(|t| idle.contains(t)))
}

/// The state of what agents said of id: working, attention, done, or "".
pub fn agent_state(m: Map<Str, AgentStatus>, id: Str) -> Result<Str, String> {
    Ok(m.get(&id).map_or(s(""), |a| a.state.clone()))
}

/// When the agent's status of id was reported, in seconds; 0 if it has none.
pub fn agent_at(m: Map<Str, AgentStatus>, id: Str) -> Result<i64, String> {
    Ok(m.get(&id).map_or(0, |a| a.at))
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

/// The names of the ideas of xs that are waiting or in conflict, each with
/// why.
pub fn held(xs: List<Idea>, m: Map<Str, Standing>) -> Result<List<Str>, String> {
    Ok(xs
        .iter()
        .filter_map(|i| {
            let st = m.get(&i.id)?;
            if !matches!(&*st.state, "waiting" | "conflict") {
                return None;
            }
            let name = if i.name.is_empty() { &i.id } else { &i.name };
            Some(format!("{name} ({})", st.why).into())
        })
        .collect())
}
