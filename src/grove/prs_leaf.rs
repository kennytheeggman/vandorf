//! grove's pull request leaves (prs.sys, github.sys): viewed pull requests'
//! metadata, what `gh` prints, the picker's rows, PR mode, and the choices a
//! promotion or a merge makes. Pure: `gh` and git run in grove_io.rs.

use super::grove_leaf::{
    field, jfield, jstr, no_span, obj, quoted, s, sections_of, sections_toml, worktrees,
};
use crate::vcc::types::*;
use std::collections::{BTreeMap, BTreeSet};

/// The number of a pull request's id, pr@<number>.
fn pr_number(id: &str) -> Option<i64> {
    let n = id.strip_prefix("pr@")?;
    if n.is_empty() || n.len() > 12 || !n.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    n.parse().ok().filter(|n| *n > 0)
}

pub(super) fn is_pr(id: &str) -> bool {
    pr_number(id).is_some()
}

/// Whether id is a viewed pull request's: pr@ and its number.
pub fn is_pr_id(id: Str) -> Result<bool, String> {
    Ok(is_pr(&id))
}

/// A pull request's id: pr@<number>.
pub fn pr_id(number: i64) -> Result<Str, String> {
    Ok(format!("pr@{number}").into())
}

/// The pull request a name on the command line means: #42, 42 or pr@42 give
/// pr@42; "" for any other.
pub fn pr_named(name: Str) -> Result<Str, String> {
    let n = name.trim_start_matches('#');
    let id = if n.starts_with("pr@") {
        n.to_string()
    } else {
        format!("pr@{n}")
    };
    Ok(if is_pr(&id) { id.into() } else { s("") })
}

/// The path of a viewed pull request's metadata: grove/prs/<number>.toml in
/// the common git directory.
pub fn pr_path(common: Str, id: Str) -> Result<Str, String> {
    Ok(format!("{common}/grove/prs/{}.toml", pr_number(&id).unwrap_or(0)).into())
}

/// The path grove gives a pull request's worktree when it makes one:
/// grove/worktrees/pr@<number> in the common git directory.
pub fn pr_worktree_path(common: Str, id: Str) -> Result<Str, String> {
    Ok(format!("{common}/grove/worktrees/{id}").into())
}

fn blank_pr(number: i64) -> Pr {
    Pr {
        id: format!("pr@{number}").into(),
        number,
        name: s(""),
        title: s(""),
        author: s(""),
        head: s(""),
        base: s(""),
        base_pr: 0,
        branch: s(""),
        url: s(""),
        draft: false,
        state: s("OPEN"),
        checks: s(""),
        review: s(""),
        mergeable: s(""),
        updated: s(""),
        cross: false,
        fork: s(""),
        fork_of: s(""),
        remote: s(""),
        rebased: s(""),
        sections: List::default(),
    }
}

/// Reads a viewed pull request's metadata (file names it in errors), filling
/// what's missing (a name is its title, else #<number>).
pub fn parse_pr(text: Str, file: Str) -> Result<ResPr, String> {
    let bad = |msg: String| Ok(ResPr::Err(no_span(format!("pull request {file}: {msg}"))));
    let t: toml::Table = match text.parse() {
        Ok(t) => t,
        Err(e) => return bad(e.to_string()),
    };
    let Some(number) = t
        .get("number")
        .and_then(|v| v.as_integer())
        .filter(|n| *n > 0)
    else {
        return bad("it has no number".into());
    };
    let st = |k: &str| -> Str { t.get(k).and_then(|v| v.as_str()).unwrap_or("").into() };
    let bo = |k: &str| t.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
    let mut p = blank_pr(number);
    p.title = st("title");
    p.name = st("name");
    if p.name.is_empty() {
        p.name = if p.title.is_empty() {
            format!("#{number}").into()
        } else {
            p.title.clone()
        };
    }
    p.author = st("author");
    p.head = st("head");
    p.base = st("base");
    p.base_pr = t.get("base_pr").and_then(|v| v.as_integer()).unwrap_or(0);
    p.branch = st("branch");
    p.url = st("url");
    p.draft = bo("draft");
    p.state = st("state");
    if p.state.is_empty() {
        p.state = s("OPEN");
    }
    p.checks = st("checks");
    p.review = st("review");
    p.mergeable = st("mergeable");
    p.updated = st("updated");
    p.cross = bo("cross");
    p.fork = st("fork");
    p.fork_of = st("fork_of");
    p.remote = st("remote");
    p.rebased = st("rebased");
    p.sections = sections_of(&t);
    Ok(ResPr::Ok(p))
}

/// Writes a viewed pull request's metadata as TOML.
pub fn pr_toml(p: Pr) -> Result<Str, String> {
    let mut out =
        String::from("# grove's metadata for a viewed pull request: not committed, not pushed.\n");
    out.push_str(&format!("number = {}\n", p.number));
    for (k, v) in [
        ("name", &p.name),
        ("title", &p.title),
        ("author", &p.author),
        ("head", &p.head),
        ("base", &p.base),
        ("branch", &p.branch),
        ("url", &p.url),
        ("state", &p.state),
        ("checks", &p.checks),
        ("review", &p.review),
        ("mergeable", &p.mergeable),
        ("updated", &p.updated),
        ("fork", &p.fork),
        ("fork_of", &p.fork_of),
        ("remote", &p.remote),
        ("rebased", &p.rebased),
    ] {
        out.push_str(&format!("{k} = {}\n", quoted(v)));
    }
    out.push_str(&format!(
        "base_pr = {}\ndraft = {}\ncross = {}\n",
        p.base_pr, p.draft, p.cross
    ));
    out.push_str(&sections_toml(&p.sections));
    Ok(out.into())
}

/// A pull request's worktree among wts: the one its local branch is checked
/// out in, or being rebased in.
pub(super) fn pr_wt<'a>(
    wts: &'a [super::grove_leaf::Worktree],
    p: &Pr,
) -> Option<&'a super::grove_leaf::Worktree> {
    if p.branch.is_empty() {
        return None;
    }
    let want = format!("refs/heads/{}", p.branch);
    wts.iter().find(|w| w.has(&want))
}

/// Whether a rebase of a branch is going on in the worktree at path, in
/// Grove.Worktrees' output.
pub fn is_rebasing(porcelain: Str, path: Str) -> Result<bool, String> {
    Ok(worktrees(&porcelain)
        .iter()
        .any(|w| *w.path == *path && !w.rebasing.is_empty()))
}

/// Finds a viewed pull request's worktree in Grove.Worktrees' output: the one
/// its local branch is checked out in, or being rebased in (its HEAD is
/// detached then); "" if there's none.
pub fn pr_worktree_of(porcelain: Str, p: Pr) -> Result<Str, String> {
    let wts = worktrees(&porcelain);
    Ok(pr_wt(&wts, &p).map_or(s(""), |w| s(&w.path)))
}

/// The viewed pull request whose worktree (PrWorktreeOf) is top, in
/// Grove.Worktrees' output; "" if none's is.
pub fn pr_at(porcelain: Str, prs: List<Pr>, top: Str) -> Result<Str, String> {
    let wts = worktrees(&porcelain);
    Ok(prs
        .iter()
        .find(|p| pr_wt(&wts, p).is_some_and(|w| *w.path == *top))
        .map_or(s(""), |p| p.id.clone()))
}

/// A pull request as an idea, for what they share: its id, name and
/// sections, with no parent or fork, active.
pub fn pr_as_idea(p: Pr) -> Result<Idea, String> {
    Ok(Idea {
        id: p.id,
        name: p.name,
        parent: s(""),
        fork: s(""),
        status: s("active"),
        sections: p.sections,
    })
}

/// The viewed pull requests as nodes for the queue: each as an idea with its
/// parent and its fork, a loose one's parent being "@", which is no node.
pub fn pr_nodes(prs: List<Pr>, main: Str) -> Result<List<Idea>, String> {
    let parents = parents_of(&prs, &main);
    Ok(prs
        .iter()
        .map(|p| Idea {
            id: p.id.clone(),
            name: p.name.clone(),
            parent: if is_loose(&prs, p, &main) {
                s("@")
            } else {
                parents.get(&*p.id).map_or(s(""), |x| s(x))
            },
            fork: p.fork.clone(),
            status: s("active"),
            sections: List::default(),
        })
        .collect())
}

/// The pull requests of prs whose fork is a commit of the pull request id,
/// marked as merged there, so the fork still holds on their next parent.
pub fn forks_merged(prs: List<Pr>, id: Str) -> Result<List<Pr>, String> {
    Ok(prs
        .iter()
        .filter(|p| p.fork_of == id && !p.fork.is_empty())
        .map(|p| Pr {
            fork_of: s("merged"),
            ..p.clone()
        })
        .collect())
}

/// A pull request rebased from its head from ("" if that isn't known) to
/// now, on its parent's commit fork. When all it had was on its remote, or
/// was only a rebase of that already, so is what it has now (rebased).
pub fn rebased_pr(p: Pr, parent: Str, fork: Str, from: Str, now: Str) -> Result<Pr, String> {
    let only = !from.is_empty() && (from == p.remote || from == p.rebased);
    Ok(Pr {
        fork,
        fork_of: parent,
        rebased: if only { now } else { p.rebased.clone() },
        ..p
    })
}

/// Each viewed pull request's parent, by id: HEAD ("") if its base is HEAD's
/// branch (main), the viewed pull request whose branch its base is, or else
/// HEAD, loosely (PrLoose).
pub(super) fn parents_of(prs: &List<Pr>, main: &str) -> BTreeMap<String, String> {
    prs.iter()
        .map(|p| {
            let parent = if !main.is_empty() && *p.base == *main {
                String::new()
            } else {
                prs.iter()
                    .find(|q| q.id != p.id && !q.head.is_empty() && q.head == p.base && !q.cross)
                    .map_or(String::new(), |q| q.id.to_string())
            };
            (p.id.to_string(), parent)
        })
        .collect()
}

/// Whether a viewed pull request hangs from HEAD only for want of a better
/// parent: its base is neither HEAD's branch nor a viewed pull request's.
pub(super) fn is_loose(prs: &List<Pr>, p: &Pr, main: &str) -> bool {
    parents_of(prs, main)
        .get(&*p.id)
        .is_none_or(|x| x.is_empty())
        && (main.is_empty() || *p.base != *main)
}

/// The node at the top of an idea's line in xs, its parents resolved: HEAD
/// ("") or the viewed pull request its line hangs from (id itself, if it's
/// one); "" for HEAD or when the line ends elsewhere.
pub fn top_of(xs: List<Idea>, id: Str) -> Result<Str, String> {
    let parents: BTreeMap<&str, &str> = xs.iter().map(|i| (&*i.id, &*i.parent)).collect();
    let mut at: &str = &id;
    for _ in 0..=parents.len() {
        if at.is_empty() || is_pr(at) {
            return Ok(s(at));
        }
        match parents.get(at) {
            Some(p) => at = p,
            None => return Ok(s("")),
        }
    }
    Ok(s(""))
}

/// The viewed pull request of prs with this id; an error if there's none.
pub fn find_pr(prs: List<Pr>, id: Str) -> Result<ResPr, String> {
    Ok(match prs.iter().find(|p| p.id == id) {
        Some(p) => ResPr::Ok(p.clone()),
        None => ResPr::Err(no_span(format!(
            "#{} isn't viewed: grove view {} views it",
            pr_number(&id).unwrap_or(0),
            pr_number(&id).unwrap_or(0)
        ))),
    })
}

/// The ideas whose parent is neither HEAD (""), one of the viewed pull
/// requests, nor an idea with a branch (in lines of `git for-each-ref`, as
/// IdsOf reads them), or is the idea itself: made by hand, from pins, or
/// whose parent is gone.
pub fn orphans(ideas: List<Idea>, prs: List<Pr>, branches: Str) -> Result<List<Idea>, String> {
    let heads = super::grove_leaf::idea_heads(&branches);
    Ok(ideas
        .iter()
        .filter(|i| !has_parent(i, &prs, &heads))
        .cloned()
        .collect())
}

/// Whether an idea's parent is one: HEAD, a viewed pull request, or another
/// idea with a branch.
pub(super) fn has_parent(i: &Idea, prs: &List<Pr>, heads: &BTreeMap<&str, &str>) -> bool {
    i.parent.is_empty()
        || prs.iter().any(|p| p.id == i.parent)
        || (i.parent != i.id && heads.contains_key(&*i.parent))
}

/// The node an idea forks from, of ids (HEAD "" and the viewed pull
/// requests), given for each how many of the idea's commits it hasn't
/// (dists, -1 for one it can't be compared with): the one that has the most
/// of them; HEAD when that's unclear and HEAD is among the tied (or none can
/// be compared), else the first of the tie.
pub fn nearest(ids: List<Str>, dists: List<i64>) -> Result<Str, String> {
    let known: Vec<(&Str, i64)> = ids
        .iter()
        .zip(dists.iter().copied())
        .filter(|(_, d)| *d >= 0)
        .collect();
    let least = known.iter().map(|(_, d)| *d).min();
    let tie: Vec<&Str> = known
        .iter()
        .filter(|(_, d)| Some(*d) == least)
        .map(|(p, _)| *p)
        .collect();
    if tie.len() == 1 {
        return Ok(tie[0].clone());
    }
    if tie.is_empty() || tie.iter().any(|p| p.is_empty()) {
        return Ok(s(""));
    }
    Ok(tie[0].clone())
}

/// The candidates an orphan idea may hang from: HEAD ("") and each viewed
/// pull request.
pub fn candidates(prs: List<Pr>) -> Result<List<Str>, String> {
    Ok(std::iter::once(s(""))
        .chain(prs.iter().map(|p| p.id.clone()))
        .collect())
}

// ---- What gh prints ----

fn jnum(j: &Json, key: &str) -> i64 {
    match field(j, key) {
        Some(Json::Num(n)) => *n,
        _ => 0,
    }
}

fn jbool(j: &Json, key: &str) -> bool {
    matches!(field(j, key), Some(Json::Bool(true)))
}

/// A summary of a pull request's checks, from its statusCheckRollup: failing
/// if any failed, pending if any is still running, passing if there are any,
/// else "".
fn checks_of(j: &Json) -> &'static str {
    let Some(Json::Arr(xs)) = field(j, "statusCheckRollup") else {
        return "";
    };
    if xs.is_empty() {
        return "";
    }
    let (mut failing, mut pending) = (false, false);
    for x in xs.iter() {
        let conclusion = jfield(x, "conclusion");
        let status = jfield(x, "status");
        let state = jfield(x, "state");
        if matches!(
            conclusion.as_str(),
            "FAILURE" | "TIMED_OUT" | "CANCELLED" | "ACTION_REQUIRED" | "STARTUP_FAILURE"
        ) || matches!(state.as_str(), "FAILURE" | "ERROR")
        {
            failing = true;
        } else if (!status.is_empty() && status != "COMPLETED")
            || matches!(state.as_str(), "PENDING" | "EXPECTED")
        {
            pending = true;
        }
    }
    if failing {
        "failing"
    } else if pending {
        "pending"
    } else {
        "passing"
    }
}

/// A pull request from one of gh's JSON objects.
fn pr_of_json(j: &Json) -> Option<Pr> {
    let number = jnum(j, "number");
    if number <= 0 {
        return None;
    }
    let mut p = blank_pr(number);
    p.title = jfield(j, "title").into();
    p.name = p.title.clone();
    p.author = field(j, "author")
        .map_or(String::new(), |a| jfield(a, "login"))
        .into();
    p.head = jfield(j, "headRefName").into();
    p.base = jfield(j, "baseRefName").into();
    p.url = jfield(j, "url").into();
    p.draft = jbool(j, "isDraft");
    p.state = jfield(j, "state").into();
    if p.state.is_empty() {
        p.state = s("OPEN");
    }
    p.checks = s(checks_of(j));
    p.review = jfield(j, "reviewDecision").into();
    p.mergeable = jfield(j, "mergeable").into();
    p.updated = jfield(j, "updatedAt").into();
    p.cross = jbool(j, "isCrossRepository");
    Some(p)
}

fn parse_gh(text: &str) -> Result<Json, String> {
    match super::doc_leaf::parse_json(text.into())? {
        ResJson::Ok(j) => Ok(j),
        ResJson::Err(e) => Err(format!("gh printed what grove can't read: {}", e.msg)),
    }
}

/// The pull requests in what `gh pr list --json` printed.
pub fn parse_pr_list(text: Str) -> Result<ResPrList, String> {
    Ok(match parse_gh(&text) {
        Ok(Json::Arr(xs)) => ResPrList::Ok(xs.iter().filter_map(pr_of_json).collect()),
        Ok(_) => ResPrList::Err(no_span(
            "gh pr list printed something other than a list".into(),
        )),
        Err(e) => ResPrList::Err(no_span(e)),
    })
}

/// The pull request in what `gh pr view --json` printed.
pub fn parse_pr_view(text: Str) -> Result<ResPr, String> {
    Ok(match parse_gh(&text).map(|j| pr_of_json(&j)) {
        Ok(Some(p)) => ResPr::Ok(p),
        Ok(None) => ResPr::Err(no_span("gh pr view printed no pull request".into())),
        Err(e) => ResPr::Err(no_span(e)),
    })
}

/// The fields grove asks gh for, for `gh pr list --json` and `gh pr view
/// --json`.
pub fn pr_fields(_n: i64) -> Result<Str, String> {
    Ok(s(
        "number,title,author,headRefName,baseRefName,isDraft,state,reviewDecision,statusCheckRollup,mergeable,updatedAt,url,isCrossRepository",
    ))
}

/// The number of the open pull request (in open) whose branch base is, for
/// the pull request number, which isn't its own base; 0 if none's is.
fn base_pr_of(open: &List<Pr>, base: &str, number: i64) -> i64 {
    open.iter()
        .find(|q| *q.head == *base && !q.cross && q.number != number)
        .map_or(0, |q| q.number)
}

/// A viewed pull request with fresh details from gh (its title, base, checks
/// and the rest), keeping its name (unless that was its old title), sections,
/// local branch and what grove records of that; base_pr is the number of the open pull request (in open)
/// whose branch its base is, 0 if none's is.
pub fn refreshed(p: Pr, fresh: Pr, open: List<Pr>) -> Result<Pr, String> {
    let name = if p.name.is_empty() || p.name == p.title {
        fresh.title.clone()
    } else {
        p.name.clone()
    };
    let base_pr = base_pr_of(&open, &fresh.base, p.number);
    Ok(Pr {
        id: p.id,
        number: p.number,
        name,
        branch: p.branch,
        sections: p.sections,
        fork: p.fork,
        fork_of: p.fork_of,
        remote: p.remote,
        rebased: p.rebased,
        base_pr,
        ..fresh
    })
}

/// The pull request of prs with this number, as a one-item list, or none.
pub fn open_one(prs: List<Pr>, id: Str) -> Result<List<Pr>, String> {
    Ok(prs.iter().filter(|p| p.id == id).cloned().collect())
}

// ---- PR mode ----

/// The hosts of the remotes in the output of `git remote -v`: from
/// https://host/..., ssh://user@host/... and user@host:path URLs.
fn remote_hosts(remotes: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for line in remotes.lines() {
        let Some(url) = line.split_whitespace().nth(1) else {
            continue;
        };
        let host = if let Some((_, rest)) = url.split_once("://") {
            let auth = rest.split('/').next().unwrap_or("");
            let host = auth.rsplit('@').next().unwrap_or("");
            host.split(':').next().unwrap_or("").to_string()
        } else if let Some((before, _)) = url.split_once(':') {
            if before.contains('/') || before.len() < 2 {
                continue;
            }
            before.rsplit('@').next().unwrap_or("").to_string()
        } else {
            continue;
        };
        let host = host.to_lowercase();
        if !host.is_empty() && !out.contains(&host) {
            out.push(host);
        }
    }
    out
}

/// Whether gh couldn't be run at all, from the error Grove.Gh gives.
fn no_gh(e: &str) -> bool {
    e.starts_with("gh not found")
}

/// Whether pull requests are on, and if not why, from what gh and git said:
/// view, `gh repo view --json nameWithOwner` in the repository (on if it
/// worked); remotes, `git remote -v`; auth, `gh auth status`. Off, a remote
/// on github.com or a host gh knows gives a toast saying what's missing
/// (install gh, log in to the host, or set the default repository); with no
/// such remote it says nothing. why is what a command says: gh not found, gh
/// auth login, gh repo set-default, or no GitHub remote.
pub fn mode_of(view: ResString, remotes: Str, auth: ResString) -> Result<PrMode, String> {
    let off = |why: &str, toast: String, host: &str| PrMode {
        on: false,
        why: s(why),
        toast: toast.into(),
        host: s(host),
    };
    if let ResString::Ok(_) = view {
        return Ok(PrMode {
            on: true,
            why: s(""),
            toast: s(""),
            host: s(""),
        });
    }
    let missing = matches!(&view, ResString::Err(e) if no_gh(&e.msg));
    let auth_text = match &auth {
        ResString::Ok(t) => t.to_string(),
        ResString::Err(e) => e.msg.to_string(),
    };
    // Hosts gh knows (a line of their own) and those it's logged in to.
    let mut known: BTreeSet<String> = BTreeSet::from(["github.com".to_string()]);
    let mut logged: BTreeSet<String> = BTreeSet::new();
    for line in auth_text.lines() {
        let t = line.trim();
        if let Some(rest) = t.split("Logged in to ").nth(1) {
            if let Some(h) = rest.split_whitespace().next() {
                known.insert(h.to_lowercase());
                logged.insert(h.to_lowercase());
            }
        } else if !line.starts_with(' ')
            && !line.starts_with('\t')
            && !t.is_empty()
            && !t.contains(' ')
            && t.contains('.')
        {
            known.insert(t.to_lowercase());
        }
    }
    let hosts: Vec<String> = remote_hosts(&remotes)
        .into_iter()
        .filter(|h| known.contains(h))
        .collect();
    let Some(host) = hosts.first() else {
        return Ok(off(
            if missing {
                "gh not found"
            } else {
                "no GitHub remote"
            },
            String::new(),
            "",
        ));
    };
    if missing {
        return Ok(off(
            "gh not found",
            "Install gh (https://cli.github.com) to see this repository's pull requests here."
                .into(),
            host,
        ));
    }
    if let Some(h) = hosts.iter().find(|h| !logged.contains(*h)) {
        return Ok(off(
            "gh auth login",
            format!(
                "Run gh auth login --hostname {h} to see this repository's pull requests here."
            ),
            h,
        ));
    }
    Ok(off(
        "gh repo set-default",
        "Run gh repo set-default to choose which repository's pull requests grove shows.".into(),
        host,
    ))
}

/// What a command says when pull requests are off: why, as PrMode has it.
pub fn mode_error(m: PrMode) -> Result<Str, String> {
    Ok(match &*m.why {
        "gh not found" => s("gh not found: install it (https://cli.github.com) for pull requests"),
        "gh auth login" => format!("gh auth login: gh isn't logged in to {}", m.host).into(),
        "gh repo set-default" => {
            s("gh repo set-default: gh can't tell which repository's pull requests to use")
        }
        _ => s("no GitHub remote: this repository has no remote on a host gh knows"),
    })
}

// ---- Promoting an idea, and merging ----

/// A branch name from an idea's name: lower case, each run of anything but
/// letters, digits, '.' and '_' a '-', at most 60 characters ("idea" if
/// nothing's left).
pub fn slug(name: Str) -> Result<Str, String> {
    let mut out = String::new();
    for c in name.chars().flat_map(|c| c.to_lowercase()) {
        if c.is_ascii_alphanumeric() || c == '.' || c == '_' {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let mut out: String = out
        .trim_matches(|c| c == '-' || c == '.')
        .chars()
        .take(60)
        .collect();
    while out.ends_with('-') || out.ends_with('.') {
        out.pop();
    }
    Ok(if out.is_empty() {
        s("idea")
    } else {
        out.into()
    })
}

/// The remote of an upstream, as `git rev-parse --abbrev-ref <b>@{upstream}`
/// prints it (origin/main gives origin); origin for none.
pub fn remote_of(upstream: ResString) -> Result<Str, String> {
    Ok(match upstream {
        ResString::Ok(u) if u.contains('/') => s(u.split('/').next().unwrap_or("origin")),
        _ => s("origin"),
    })
}

/// The arguments of `gh pr create` for a promotion.
pub fn pr_create_args(
    base: Str,
    head: Str,
    title: Str,
    body: Str,
    draft: bool,
) -> Result<List<Str>, String> {
    let mut a: Vec<Str> = [
        "pr", "create", "--base", &base, "--head", &head, "--title", &title, "--body", &body,
    ]
    .iter()
    .map(|x| s(x))
    .collect();
    if draft {
        a.push(s("--draft"));
    }
    Ok(a.into())
}

/// The number at the end of a pull request's URL, as `gh pr create` prints
/// it; 0 if there's none.
pub fn pr_number_of(url: Str) -> Result<i64, String> {
    let line = url
        .lines()
        .rev()
        .find(|l| l.contains("/pull/"))
        .unwrap_or("");
    Ok(line
        .trim()
        .rsplit('/')
        .next()
        .and_then(|n| n.parse().ok())
        .unwrap_or(0))
}

const METHODS: [&str; 3] = ["squash", "merge", "rebase"];

/// The merge methods a repository allows, from `gh repo view --json
/// squashMergeAllowed,mergeCommitAllowed,rebaseMergeAllowed`; all three if
/// that can't be told.
pub fn allowed_methods(view: ResString) -> Result<List<Str>, String> {
    let all = || METHODS.iter().map(|m| s(m)).collect::<List<Str>>();
    let ResString::Ok(text) = view else {
        return Ok(all());
    };
    let Ok(j) = parse_gh(&text) else {
        return Ok(all());
    };
    let out: Vec<Str> = [
        ("squash", "squashMergeAllowed"),
        ("merge", "mergeCommitAllowed"),
        ("rebase", "rebaseMergeAllowed"),
    ]
    .iter()
    .filter(|(_, k)| !matches!(field(&j, k), Some(Json::Bool(false))))
    .map(|(m, _)| s(m))
    .collect();
    Ok(if out.is_empty() { all() } else { out.into() })
}

/// The method to merge with: want if given (an error if the repository
/// doesn't allow it, or it isn't one), else the one last used if it's
/// allowed, else the first allowed.
pub fn pick_method(want: Str, last: Str, allowed: List<Str>) -> Result<ResString, String> {
    if !want.is_empty() {
        return Ok(if !METHODS.contains(&&*want) {
            ResString::Err(no_span(format!(
                "--method takes squash, merge or rebase, not {want}"
            )))
        } else if allowed.contains(&want) {
            ResString::Ok(want)
        } else {
            ResString::Err(no_span(format!(
                "this repository doesn't allow {want} merges: it allows {}",
                allowed
                    .iter()
                    .map(|x| x.to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            )))
        });
    }
    Ok(ResString::Ok(if allowed.contains(&last) {
        last
    } else {
        allowed.first().cloned().unwrap_or(s("squash"))
    }))
}

/// Why a pull request can't be merged now, or "": it's a draft, it conflicts
/// with its base, or (unless ignore) its checks are failing.
pub fn merge_block(p: Pr, ignore: bool) -> Result<Str, String> {
    Ok(if &*p.state != "OPEN" {
        format!("#{} isn't open: it's {}", p.number, p.state.to_lowercase()).into()
    } else if p.draft {
        format!("#{} is a draft: mark it ready for review first", p.number).into()
    } else if &*p.mergeable == "CONFLICTING" {
        format!(
            "#{} conflicts with {}: rebase it and push first",
            p.number, p.base
        )
        .into()
    } else if &*p.checks == "failing" && !ignore {
        format!(
            "#{}'s checks are failing: merge anyway with the override (--ignore-checks)",
            p.number
        )
        .into()
    } else {
        s("")
    })
}

/// How far a branch is ahead of and behind its upstream, from `git rev-list
/// --left-right --count <b>...<b>@{upstream}` ("1\t2"): "1 2"; "" if it has
/// none.
pub fn counts_of(r: ResString) -> Result<Str, String> {
    Ok(match r {
        ResString::Ok(t) => {
            let n: Vec<&str> = t.split_whitespace().collect();
            if n.len() == 2 {
                format!("{} {}", n[0], n[1]).into()
            } else {
                s("")
            }
        }
        ResString::Err(_) => s(""),
    })
}

/// How many commits ahead of its upstream a count (CountsOf) says.
pub fn ahead_of(c: Str) -> Result<i64, String> {
    Ok(c.split(' ')
        .next()
        .and_then(|x| x.parse().ok())
        .unwrap_or(0))
}

/// How many commits behind its upstream a count (CountsOf) says.
pub fn behind_of(c: Str) -> Result<i64, String> {
    Ok(c.split(' ')
        .nth(1)
        .and_then(|x| x.parse().ok())
        .unwrap_or(0))
}

/// How far a branch is ahead of and behind its upstream (c, as CountsOf
/// gives it) and how many of the upstream's commits it never had (unseen,
/// all it's behind by if that failed): "3 2 0"; "" if c is.
pub fn sync_counts(c: Str, unseen: ResString) -> Result<Str, String> {
    if c.is_empty() {
        return Ok(c);
    }
    let behind = behind_of(c.clone())?;
    let n = match unseen {
        ResString::Ok(t) => t.trim().parse().unwrap_or(behind),
        ResString::Err(_) => behind,
    };
    Ok(format!("{c} {}", n.min(behind)).into())
}

/// Whether counts (SyncCounts) are of a branch rebased here since it was
/// last pushed: it's behind by commits it had.
pub(super) fn was_rebased(ahead: i64, behind: i64, unseen: i64) -> bool {
    ahead > 0 && unseen < behind
}

/// How a pull request's branch stands to its remote branch, in words: "2 to
/// push, 1 to pull", or that it was rebased here; "" when they're the same.
pub(super) fn sync_words(p: &Pr, head: &str, ahead: i64, behind: i64, unseen: i64) -> String {
    let mut out = vec![];
    if was_rebased(ahead, behind, unseen) {
        out.push(if *p.rebased == *head {
            "rebased here, not pushed".to_string()
        } else {
            "rebased here with new commits, not pushed".to_string()
        });
    } else if ahead > 0 {
        out.push(format!("{ahead} to push"));
    }
    if unseen > 0 {
        out.push(format!("{unseen} to pull"));
    }
    out.join(", ")
}

// ---- Preferences ----

const PREFS: [&str; 5] = [
    "toast_off",
    "picker_author",
    "picker_status",
    "picker_updated",
    "merge_method",
];

/// Reads grove/prefs.toml: its string keys.
pub fn parse_prefs(text: Str) -> Result<Map<Str, Str>, String> {
    let Ok(t) = text.parse::<toml::Table>() else {
        return Ok(Map::default());
    };
    Ok(t.iter()
        .filter_map(|(k, v)| Some((s(k), s(v.as_str()?))))
        .collect())
}

/// Writes preferences as TOML.
pub fn prefs_toml(m: Map<Str, Str>) -> Result<Str, String> {
    let mut out =
        String::from("# grove's preferences for this repository: not committed, not pushed.\n");
    for (k, v) in m.iter() {
        out.push_str(&format!("{k} = {}\n", quoted(v)));
    }
    Ok(out.into())
}

/// Whether key is a preference grove keeps: toast_off, picker_author,
/// picker_status, picker_updated or merge_method.
pub fn valid_pref(key: Str) -> Result<bool, String> {
    Ok(PREFS.contains(&&*key))
}

/// The preference key in m, or d if it's missing or "".
pub fn pref_or(m: Map<Str, Str>, key: Str, d: Str) -> Result<Str, String> {
    Ok(m.get(&key).filter(|v| !v.is_empty()).cloned().unwrap_or(d))
}

// ---- The picker ----

/// Days since 1970-01-01 of a civil date.
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// Seconds since the epoch of an ISO 8601 time in UTC (2026-12-01T10:00:00Z).
fn epoch_of(t: &str) -> Option<i64> {
    let (date, time) = t.split_once('T')?;
    let mut d = date.split('-').map(|x| x.parse::<i64>());
    let (y, m, dd) = (d.next()?.ok()?, d.next()?.ok()?, d.next()?.ok()?);
    let mut h = time
        .trim_end_matches('Z')
        .split(':')
        .map(|x| x.split('.').next().unwrap_or("0").parse::<i64>());
    let (hh, mm, ss) = (
        h.next()?.ok()?,
        h.next()?.ok()?,
        h.next().and_then(|x| x.ok()).unwrap_or(0),
    );
    Some(days_from_civil(y, m, dd) * 86400 + hh * 3600 + mm * 60 + ss)
}

/// Whether a pull request passes a status filter: draft, review (review
/// required), approved, changes (changes requested) or failing (checks);
/// any for "".
fn status_ok(p: &Pr, status: &str) -> bool {
    match status {
        "draft" => p.draft,
        "review" => &*p.review == "REVIEW_REQUIRED",
        "approved" => &*p.review == "APPROVED",
        "changes" => &*p.review == "CHANGES_REQUESTED",
        "failing" => &*p.checks == "failing",
        _ => true,
    }
}

/// Whether filters are ones the picker knows; an error saying which isn't.
pub fn check_filters(author: Str, status: Str, updated: Str) -> Result<Str, String> {
    let _ = author;
    Ok(
        if !matches!(
            &*status,
            "" | "any" | "draft" | "review" | "approved" | "changes" | "failing"
        ) {
            format!("--status takes draft, review, approved, changes or failing, not {status}")
                .into()
        } else if !matches!(&*updated, "" | "30d" | "any") {
            format!("--updated takes 30d or any, not {updated}").into()
        } else {
            s("")
        },
    )
}

/// The picker's rows: the open pull requests (prs) that pass the filters,
/// each stacked under the one whose branch its base is (depth), parents
/// before their children, the most recently updated first. author: me (the
/// viewer's), any, or logins separated by commas; status as the picker's;
/// updated: 30d (in the 30 days before now, in seconds) or any. viewed: the
/// ids of the viewed pull requests, marked. Also the authors of every open
/// pull request, for picking people, the viewer, and the filters used.
pub fn pr_rows(
    prs: List<Pr>,
    viewer: Str,
    author: Str,
    status: Str,
    updated: Str,
    now: i64,
    viewed: List<Str>,
) -> Result<Json, String> {
    let people: Vec<&str> = author
        .split(',')
        .map(|x| x.trim())
        .filter(|x| !x.is_empty())
        .collect();
    let keep: Vec<&Pr> = prs
        .iter()
        .filter(|p| match &*author {
            "any" => true,
            "" | "me" => p.author == viewer,
            _ => people.contains(&&*p.author),
        })
        .filter(|p| status_ok(p, &status))
        .filter(|p| {
            &*updated == "any" || epoch_of(&p.updated).is_none_or(|t| now - t <= 30 * 86400)
        })
        .collect();
    let mut sorted = keep.clone();
    sorted.sort_by(|a, b| b.updated.cmp(&a.updated).then(b.number.cmp(&a.number)));
    let parent = |p: &Pr| -> Option<i64> {
        sorted
            .iter()
            .find(|q| q.number != p.number && q.head == p.base && !q.cross)
            .map(|q| q.number)
    };
    let mut rows = vec![];
    let mut seen = BTreeSet::new();
    fn walk<'a>(
        p: &'a Pr,
        depth: i64,
        sorted: &[&'a Pr],
        parent: &dyn Fn(&Pr) -> Option<i64>,
        seen: &mut BTreeSet<i64>,
        viewed: &List<Str>,
        rows: &mut Vec<Json>,
    ) {
        if !seen.insert(p.number) {
            return;
        }
        rows.push(obj(vec![
            ("author", Json::Str(p.author.clone())),
            ("base", Json::Str(p.base.clone())),
            ("checks", Json::Str(p.checks.clone())),
            ("depth", Json::Num(depth)),
            ("draft", Json::Bool(p.draft)),
            ("head", Json::Str(p.head.clone())),
            ("number", Json::Num(p.number)),
            ("review", Json::Str(p.review.clone())),
            ("title", Json::Str(p.title.clone())),
            ("updated", Json::Str(p.updated.clone())),
            ("url", Json::Str(p.url.clone())),
            (
                "viewed",
                Json::Bool(viewed.iter().any(|v| **v == *format!("pr@{}", p.number))),
            ),
        ]));
        for c in sorted.iter().filter(|c| parent(c) == Some(p.number)) {
            walk(c, depth + 1, sorted, parent, seen, viewed, rows);
        }
    }
    for p in sorted.iter().filter(|p| parent(p).is_none()) {
        walk(p, 0, &sorted, &parent, &mut seen, &viewed, &mut rows);
    }
    // Stacks that loop (they can't, on GitHub) are listed flat.
    for p in sorted.iter() {
        walk(p, 0, &sorted, &parent, &mut seen, &viewed, &mut rows);
    }
    let authors: BTreeSet<&str> = prs
        .iter()
        .map(|p| &*p.author)
        .filter(|a| !a.is_empty())
        .collect();
    Ok(obj(vec![
        (
            "authors",
            Json::Arr(authors.into_iter().map(jstr).collect()),
        ),
        ("author", jstr(&author)),
        ("ok", Json::Bool(true)),
        ("rows", Json::Arr(rows.into())),
        ("status", jstr(&status)),
        ("updated", jstr(&updated)),
        ("viewer", Json::Str(viewer)),
    ]))
}

/// The picker's rows (PrRows) as text, a pull request a line, indented under
/// the one it's stacked on, * on the viewed ones.
pub fn rows_text(rows: Json) -> Result<Str, String> {
    let Some(Json::Arr(xs)) = field(&rows, "rows") else {
        return Ok(s(""));
    };
    if xs.is_empty() {
        return Ok(s(
            "no open pull requests pass the filters (--author any --updated any shows them all)",
        ));
    }
    let num = |j: &Json, k: &str| match field(j, k) {
        Some(Json::Num(n)) => *n,
        _ => 0,
    };
    let out: Vec<String> = xs
        .iter()
        .map(|r| {
            let review = match jfield(r, "review").as_str() {
                "APPROVED" => "approved",
                "CHANGES_REQUESTED" => "changes requested",
                "REVIEW_REQUIRED" => "review required",
                _ => "",
            };
            let mut tags: Vec<String> = vec![];
            if matches!(field(r, "draft"), Some(Json::Bool(true))) {
                tags.push("draft".into());
            }
            for t in [jfield(r, "checks").as_str(), review] {
                if !t.is_empty() {
                    tags.push(t.into());
                }
            }
            format!(
                "{} {}#{:<5} {}  ({}, {} → {}{})",
                if matches!(field(r, "viewed"), Some(Json::Bool(true))) {
                    "*"
                } else {
                    " "
                },
                "  ".repeat(num(r, "depth").max(0) as usize),
                num(r, "number"),
                jfield(r, "title"),
                jfield(r, "author"),
                jfield(r, "head"),
                jfield(r, "base"),
                if tags.is_empty() {
                    String::new()
                } else {
                    format!("; {}", tags.join(", "))
                }
            )
        })
        .collect();
    Ok(out.join("\n").into())
}

// ---- Migrating from pins ----

/// Reads a pin's metadata, from before pull requests (file names it in
/// errors): its kind (branch, tag or commit), ref, name and sections.
pub fn parse_old_pin(text: Str, file: Str) -> Result<ResOldPin, String> {
    let t: toml::Table = match text.parse() {
        Ok(t) => t,
        Err(e) => return Ok(ResOldPin::Err(no_span(format!("pin {file}: {e}")))),
    };
    let st = |k: &str| -> Str { t.get(k).and_then(|v| v.as_str()).unwrap_or("").into() };
    let (kind, r) = (st("kind"), st("ref"));
    Ok(ResOldPin::Ok(OldPin {
        id: format!("{kind}@{r}").into(),
        file,
        name: if st("name").is_empty() {
            r.clone()
        } else {
            st("name")
        },
        kind,
        r#ref: r,
        sections: sections_of(&t),
    }))
}

/// The path grove gave a pin's worktree: grove/worktrees/<file>, file being
/// its id with what isn't a letter, a digit, '.', '_', '-' or '@'
/// percent-encoded.
pub fn old_pin_worktree(common: Str, id: Str) -> Result<Str, String> {
    let mut f = String::new();
    for b in id.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'@') {
            f.push(b as char);
        } else {
            f.push_str(&format!("%{b:02X}"));
        }
    }
    Ok(format!("{common}/grove/worktrees/{f}").into())
}

pub fn unwrap_prs(r: ResPrList) -> Result<List<Pr>, String> {
    match r {
        ResPrList::Ok(xs) => Ok(xs),
        ResPrList::Err(e) => Err(e.msg.to_string()),
    }
}

pub fn unwrap_pr(r: ResPr) -> Result<Pr, String> {
    match r {
        ResPr::Ok(p) => Ok(p),
        ResPr::Err(e) => Err(e.msg.to_string()),
    }
}

/// The number of a pull request's id (pr@<number>), 0 for none.
pub fn pr_number_of_id(id: Str) -> Result<i64, String> {
    Ok(pr_number(&id).unwrap_or(0))
}

/// Why a node has no head: HEAD has no commit yet, a pull request's local
/// branch is gone, an idea has no branch.
pub fn no_head(id: Str) -> Result<Str, String> {
    Ok(if id.is_empty() {
        s("HEAD has no commit yet")
    } else if let Some(n) = pr_number(&id) {
        format!("#{n}'s local branch is gone: stop viewing it and view it again").into()
    } else {
        format!("{id} has no branch idea/{id}").into()
    })
}

/// Whether the output of `git worktree list --porcelain` lists a worktree at
/// path.
pub fn has_worktree(porcelain: Str, path: Str) -> Result<bool, String> {
    Ok(worktrees(&porcelain).iter().any(|w| *w.path == *path))
}

/// The names of the metadata files (IsToml) of names.
pub fn tomls(names: List<Str>) -> Result<List<Str>, String> {
    Ok(names
        .iter()
        .filter(|n| n.ends_with(".toml"))
        .cloned()
        .collect())
}

pub fn unwrap_old_pins(r: ResOldPinList) -> Result<List<OldPin>, String> {
    match r {
        ResOldPinList::Ok(xs) => Ok(xs),
        ResOldPinList::Err(e) => Err(e.msg.to_string()),
    }
}

/// How a node is named in what grove says: HEAD by its branch (HEAD when
/// it's detached), a pull request as #<number>, an idea by its name (or its id if it
/// has none).
pub fn node_label(f: Forest, id: Str) -> Result<Str, String> {
    Ok(if id.is_empty() {
        if f.main.is_empty() { s("HEAD") } else { f.main }
    } else if let Some(n) = pr_number(&id) {
        format!("#{n}").into()
    } else {
        match f.ideas.iter().find(|i| i.id == id) {
            Some(i) if !i.name.is_empty() => i.name.clone(),
            _ => id,
        }
    })
}

/// A viewed pull request's parent (its base's node), "" for HEAD.
pub fn pr_parent_of(prs: List<Pr>, main: Str, id: Str) -> Result<Str, String> {
    Ok(parents_of(&prs, &main).get(&*id).map_or(s(""), |p| s(p)))
}

/// Whether a viewed pull request hangs from HEAD only for want of a better
/// parent: its base is neither HEAD's branch nor a viewed pull request's.
pub fn pr_loose(prs: List<Pr>, main: Str, id: Str) -> Result<bool, String> {
    Ok(prs
        .iter()
        .find(|p| p.id == id)
        .is_some_and(|p| is_loose(&prs, p, &main)))
}

/// Whether pull requests are on, as kept (KeepMode): "on", or why they're
/// off; "" before grove has checked.
pub fn kept_mode(kept: Str) -> Result<PrMode, String> {
    Ok(PrMode {
        on: &*kept == "on",
        why: if &*kept == "on" { s("") } else { kept },
        toast: s(""),
        host: s(""),
    })
}

/// The first pull request of prs (gh's, for a pin's branch) as the pin
/// becomes it: viewed, with the pin's name and sections and its branch as
/// the local one.
pub fn pin_as_pr(prs: List<Pr>, pin: OldPin) -> Result<Pr, String> {
    let p = prs.first().cloned().ok_or("no pull request for the pin")?;
    Ok(Pr {
        name: pin.name,
        sections: pin.sections,
        branch: pin.r#ref,
        ..p
    })
}

/// What a refresh did: on, why (off) and the toast to show ("" for none),
/// and what happened to viewed pull requests (merged, closed), a line each.
pub fn refresh_json(mode: PrMode, toast: Str, said: List<Str>) -> Result<Json, String> {
    Ok(obj(vec![
        ("host", jstr(&mode.host)),
        ("ok", Json::Bool(true)),
        ("on", Json::Bool(mode.on)),
        ("said", Json::Arr(said.iter().map(|x| jstr(x)).collect())),
        ("toast", jstr(&toast)),
        ("why", jstr(&mode.why)),
    ]))
}

/// The path of grove's preferences: grove/prefs.toml in the common git
/// directory.
pub fn prefs_path(common: Str) -> Result<Str, String> {
    Ok(format!("{common}/grove/prefs.toml").into())
}

/// The ids of prs.
pub fn pr_ids(prs: List<Pr>) -> Result<List<Str>, String> {
    Ok(prs.iter().map(|p| p.id.clone()).collect())
}

/// The worktree that has branch checked out, or is rebasing it, in
/// Grove.Worktrees' output; "" if none has.
pub fn branch_worktree(porcelain: Str, branch: Str) -> Result<Str, String> {
    let want = format!("refs/heads/{branch}");
    Ok(worktrees(&porcelain)
        .into_iter()
        .find(|w| w.has(&want))
        .map_or(s(""), |w| w.path.as_str().into()))
}

/// Whether path is one of grove's worktrees: under grove/worktrees in the
/// common git directory.
pub fn is_grove_worktree(common: Str, path: Str) -> Result<bool, String> {
    let root = std::path::Path::new(&*common).join("grove/worktrees");
    let root = std::fs::canonicalize(&root).unwrap_or(root);
    Ok(std::path::Path::new(&*path).starts_with(&root))
}

/// What became of a viewed pull request that went: merged into its base, and
/// where its ideas went, or closed, and how many of its ideas were
/// discarded.
pub fn retired_text(
    p: Pr,
    merged: bool,
    to: Str,
    moved: i64,
    skipped: List<Str>,
    kept: Str,
) -> Result<Str, String> {
    let mut out = format!(
        "#{} ({}) was {}",
        p.number,
        p.title,
        if merged {
            format!("merged into {}", p.base)
        } else {
            "closed without merging".into()
        }
    );
    let ideas = if moved == 1 {
        "idea".to_string()
    } else {
        format!("{moved} ideas")
    };
    if moved > 0 && !merged {
        out.push_str(&format!(
            "; its {ideas} discarded (restored, one moves to HEAD and is rebased there)"
        ));
    } else if moved > 0 {
        out.push_str(&format!("; its {ideas} moved to {to}"));
    }
    if !skipped.is_empty() {
        out.push_str(&format!(
            "; not rebased, so flagged: {}",
            skipped
                .iter()
                .map(|x| x.to_string())
                .collect::<Vec<_>>()
                .join("; ")
        ));
    }
    if !kept.is_empty() {
        out.push_str(&format!("; {kept}"));
    }
    Ok(out.into())
}

/// merged or closed.
pub fn merged_or_closed(merged: bool) -> Result<Str, String> {
    Ok(s(if merged { "merged" } else { "closed" }))
}

/// a if yes, else b.
pub fn pick(yes: bool, a: Str, b: Str) -> Result<Str, String> {
    Ok(if yes { a } else { b })
}

/// Lower case.
pub fn lower(text: Str) -> Result<Str, String> {
    Ok(text.to_lowercase().into())
}

/// A number in j, or d if it has none there.
pub fn int_or(j: Json, key: Str, d: i64) -> Result<i64, String> {
    Ok(match field(&j, &key) {
        Some(Json::Num(n)) => *n,
        Some(Json::Str(x)) => x.trim_start_matches('#').parse().unwrap_or(d),
        _ => d,
    })
}

/// The answer to a route that gives Json: it, or the error.
pub fn json_answer(r: ResJson) -> Result<HttpResponse, String> {
    match r {
        ResJson::Ok(j) => super::ide_leaf::api(j),
        ResJson::Err(e) => super::ide_leaf::api_err(e.msg),
    }
}

/// How many of xs are active, not discarded or merged.
pub fn live_count(xs: List<Idea>) -> Result<i64, String> {
    Ok(xs.iter().filter(|i| &*i.status == "active").count() as i64)
}

// ---- Opening a pull request from an idea, merging one, push and pull ----

/// The branch a pull request opened from an idea goes into: its parent's,
/// HEAD's branch or a viewed pull request's head branch. An error for an
/// idea on another idea (merge it into its parent first), on a detached
/// HEAD, or on a pull request from a fork.
pub fn promote_base(f: Forest, idea: Idea) -> Result<ResString, String> {
    let p = &idea.parent;
    Ok(if p.is_empty() {
        if f.main.is_empty() {
            ResString::Err(no_span(
                "HEAD is detached: there's no branch for a pull request to go into".into(),
            ))
        } else {
            ResString::Ok(f.main)
        }
    } else if is_pr(p) {
        match f.prs.iter().find(|x| x.id == *p) {
            Some(x) if x.cross => ResString::Err(no_span(format!(
                "#{} comes from a fork: a pull request can't go into its branch from here",
                x.number
            ))),
            Some(x) => ResString::Ok(x.head.clone()),
            None => ResString::Err(no_span(format!("{p} isn't viewed"))),
        }
    } else {
        ResString::Err(no_span(format!(
            "{} is an idea on an idea: merge it into its parent first, or open the pull request from that one",
            if idea.name.is_empty() {
                &idea.id
            } else {
                &idea.name
            }
        )))
    })
}

/// The local branch of an idea's parent (HEAD's branch, or a viewed pull
/// request's), whose upstream's remote a pull request from it is pushed to.
pub fn parent_branch(f: Forest, idea: Idea) -> Result<Str, String> {
    Ok(if idea.parent.is_empty() {
        f.main
    } else {
        f.prs
            .iter()
            .find(|x| x.id == idea.parent)
            .map_or(s(""), |x| x.branch.clone())
    })
}

/// What the Open PR dialog starts from: the branch to push (the one asked
/// about, else a slug of the idea's name), whether that's taken here or on
/// the remote (local, remote) or isn't a valid branch name (invalid), the
/// title (the idea's name), the base and the parent it hangs from, and why
/// it can't be opened, if it can't (error).
pub fn promote_json(
    idea: Idea,
    branch: Str,
    base: ResString,
    parent: Str,
    valid: bool,
    local: bool,
    remote: bool,
) -> Result<Json, String> {
    let (base, error) = match base {
        ResString::Ok(b) => (b, s("")),
        ResString::Err(e) => (s(""), e.msg),
    };
    Ok(obj(vec![
        ("base", jstr(&base)),
        ("branch", jstr(&branch)),
        ("error", jstr(&error)),
        ("id", jstr(&idea.id)),
        ("invalid", Json::Bool(!valid)),
        ("local", Json::Bool(local)),
        ("ok", Json::Bool(true)),
        ("parent", jstr(&parent)),
        ("remote", Json::Bool(remote)),
        (
            "title",
            jstr(if idea.name.is_empty() {
                &idea.id
            } else {
                &idea.name
            }),
        ),
    ]))
}

/// Why a branch can't be the one an idea's pull request is pushed as, or "":
/// it isn't a valid name, or it's taken here or on the remote.
pub fn branch_taken(branch: Str, valid: bool, local: bool, remote: bool) -> Result<Str, String> {
    Ok(if !valid {
        format!("{branch} isn't a valid branch name").into()
    } else if local {
        format!("there's a branch {branch} here already: choose another name").into()
    } else if remote {
        format!("the remote has a branch {branch} already: choose another name").into()
    } else {
        s("")
    })
}

/// What the Merge PR dialog shows: the pull request fresh from gh (its
/// checks, review and mergeability), the methods the repository allows and
/// the one to start from, whether its branch has commits that aren't pushed,
/// and why it can't be merged now (block), if it can't.
pub fn merge_json(p: Pr, allowed: List<Str>, method: Str, unpushed: i64) -> Result<Json, String> {
    let block = merge_block(p.clone(), true)?;
    Ok(obj(vec![
        ("base", jstr(&p.base)),
        ("block", jstr(&block)),
        ("checks", jstr(&p.checks)),
        ("draft", Json::Bool(p.draft)),
        ("head", jstr(&p.head)),
        ("id", jstr(&p.id)),
        ("mergeable", jstr(&p.mergeable)),
        ("method", jstr(&method)),
        (
            "methods",
            Json::Arr(allowed.iter().map(|m| jstr(m)).collect()),
        ),
        ("number", Json::Num(p.number)),
        ("ok", Json::Bool(true)),
        ("review", jstr(&p.review)),
        ("title", jstr(&p.title)),
        ("unpushed", Json::Num(unpushed)),
        ("url", jstr(&p.url)),
    ]))
}

/// A pull request just opened, as grove views it: what gh says of it if it
/// could (fresh), else what grove knows (number, base, head, title, draft),
/// named and laid out as the idea was, on the fork it had, its local branch
/// branch.
pub fn opened_pr(
    fresh: ResPr,
    number: i64,
    base: Str,
    branch: Str,
    title: Str,
    draft: bool,
    idea: Idea,
) -> Result<Pr, String> {
    let mut p = match fresh {
        ResPr::Ok(p) => p,
        ResPr::Err(_) => {
            let mut p = blank_pr(number);
            p.base = base;
            p.head = branch.clone();
            p.title = title;
            p.draft = draft;
            p.state = s("OPEN");
            p
        }
    };
    p.name = if idea.name.is_empty() {
        p.title.clone()
    } else {
        idea.name
    };
    p.sections = idea.sections;
    p.fork = idea.fork;
    p.fork_of = idea.parent;
    p.branch = branch;
    Ok(p)
}

/// The promotion in r, which must be Ok.
pub fn unwrap_promotion(r: ResPromotion) -> Result<Promotion, String> {
    match r {
        ResPromotion::Ok(p) => Ok(p),
        ResPromotion::Err(e) => Err(e.msg.to_string()),
    }
}

/// Whether r is Ok.
pub fn is_ok(r: ResString) -> Result<bool, String> {
    Ok(matches!(r, ResString::Ok(_)))
}

/// What deleting a merged pull request's branch did: "" if it went, here
/// and on the remote, else what's left.
pub fn deleted_text(branch: Str, local: ResString, remote: ResString) -> Result<Str, String> {
    let mut out = String::new();
    if let ResString::Err(_) = remote {
        out.push_str("; its remote branch wasn't deleted (it may be gone already)");
    }
    if let ResString::Err(_) = local {
        out.push_str(&format!(
            "; {branch} is kept here (it's checked out, or not merged here)"
        ));
    }
    Ok(out.into())
}

/// Those of the viewed pull requests prs whose numbers are in moved, with
/// base as their base, and base_pr the number of the open pull request (in
/// open) whose branch that is, 0 if none's is or open is an error. A fork
/// that's a commit of the pull request gone is marked as merged (ForksMerged)
/// in the same write, so the queue never sees the new base without it.
pub fn onto_base(
    prs: List<Pr>,
    gone: Str,
    moved: List<i64>,
    base: Str,
    open: ResPrList,
) -> Result<List<Pr>, String> {
    let open = match open {
        ResPrList::Ok(xs) => xs,
        ResPrList::Err(_) => List::default(),
    };
    Ok(prs
        .iter()
        .filter(|p| moved.contains(&p.number))
        .map(|p| Pr {
            base: base.clone(),
            base_pr: base_pr_of(&open, &base, p.number),
            fork_of: if p.fork_of == gone && !p.fork.is_empty() {
                s("merged")
            } else {
                p.fork_of.clone()
            },
            ..p.clone()
        })
        .collect())
}

/// The pull requests of prs whose base is branch.
pub fn stacked_on(prs: List<Pr>, branch: Str) -> Result<List<Pr>, String> {
    Ok(prs.into_iter().filter(|p| p.base == branch).collect())
}

/// What moving the pull requests stacked on a merged one did: those moved
/// from head now merge into base; any that couldn't be listed or moved, and
/// that head is kept on the remote so they stay open. "" for none.
pub fn retargeted_text(
    head: Str,
    base: Str,
    moved: List<i64>,
    failed: List<Str>,
) -> Result<Str, String> {
    let mut out = String::new();
    if !moved.is_empty() {
        let ns: Vec<String> = moved.iter().map(|n| format!("#{n}")).collect();
        out.push_str(&format!(
            "; {} now {} into {base}",
            ns.join(", "),
            if moved.len() == 1 { "merges" } else { "merge" }
        ));
    }
    if !failed.is_empty() {
        let why: Vec<&str> = failed.iter().map(|f| &**f).collect();
        out.push_str(&format!(
            "; couldn't move what's stacked on {head} ({}), so {head} is kept on the remote: deleting it would close them",
            why.join("; ")
        ));
    }
    Ok(out.into())
}
