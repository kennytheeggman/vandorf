//! grove's leaves (grove.sys, ideas.sys, interiors.sys): pure functions over
//! ideas' metadata, git's output, interiors' manifests and the JSON the
//! pages read.

use crate::vcc::types::*;
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn s(x: &str) -> Str {
    x.into()
}

pub(super) fn no_span(msg: String) -> Diag {
    Diag {
        msg: msg.into(),
        span: Span {
            at: 0,
            end: 0,
            file: 0,
        },
    }
}

pub(super) fn obj(fs: Vec<(&str, Json)>) -> Json {
    Json::Obj(
        fs.into_iter()
            .map(|(k, v)| JsonField {
                key: k.into(),
                value: v,
            })
            .collect(),
    )
}

pub(super) fn jstr(x: &str) -> Json {
    Json::Str(x.into())
}

pub(super) fn field<'a>(j: &'a Json, key: &str) -> Option<&'a Json> {
    match j {
        Json::Obj(fs) => fs.iter().find(|f| &*f.key == key).map(|f| &f.value),
        _ => None,
    }
}

/// Makes an error with no source position.
pub fn grove_err(msg: Str) -> Result<Diag, String> {
    Ok(no_span(msg.to_string()))
}

pub(super) fn is_valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && !id.starts_with('.')
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// Whether id is a usable idea id: letters, digits, '-', '_' and '.', not
/// starting with '.', at most 64 of them.
pub fn valid_id(id: Str) -> Result<bool, String> {
    Ok(is_valid_id(&id))
}

/// The path of an idea's metadata: grove/ideas/<id>.toml in the common git
/// directory, or grove/root.toml for the root ("").
pub fn meta_path(common: Str, id: Str) -> Result<Str, String> {
    Ok(if id.is_empty() {
        format!("{common}/grove/root.toml").into()
    } else {
        format!("{common}/grove/ideas/{id}.toml").into()
    })
}

/// The path grove gives a new idea's worktree: grove/worktrees/<id> in the
/// common git directory.
pub fn worktree_path(common: Str, id: Str) -> Result<Str, String> {
    Ok(format!("{common}/grove/worktrees/{id}").into())
}

/// A worktree in `git worktree list --porcelain`: its path, HEAD and branch
/// (the full ref, "" when detached), and the branch a rebase going on there
/// is of (as Grove.Worktrees adds it; "" for none).
pub(super) struct Worktree {
    pub(super) path: String,
    pub(super) head: String,
    pub(super) branch: String,
    pub(super) rebasing: String,
}

impl Worktree {
    /// Whether it has branch (a full ref) checked out, or is rebasing it: git
    /// lets no other worktree have it either way.
    pub(super) fn has(&self, branch: &str) -> bool {
        self.branch == branch || self.rebasing == branch
    }
}

pub(super) fn worktrees(porcelain: &str) -> Vec<Worktree> {
    let mut out = vec![];
    for block in porcelain.split("\n\n") {
        let mut w = Worktree {
            path: String::new(),
            head: String::new(),
            branch: String::new(),
            rebasing: String::new(),
        };
        for line in block.lines() {
            if let Some(p) = line.strip_prefix("worktree ") {
                w.path = p.to_string();
            } else if let Some(h) = line.strip_prefix("HEAD ") {
                w.head = h.to_string();
            } else if let Some(b) = line.strip_prefix("branch ") {
                w.branch = b.to_string();
            } else if let Some(b) = line.strip_prefix("rebasing ") {
                w.rebasing = b.to_string();
            }
        }
        if !w.path.is_empty() {
            out.push(w);
        }
    }
    out
}

/// Finds the worktree that has branch idea/<id> checked out, in the output of
/// `git worktree list --porcelain`, or else grove's worktree for it
/// (grove/worktrees/<id>) with a detached HEAD, as while a rebase is
/// stopped; "" if there's none.
pub fn worktree_of(porcelain: Str, id: Str) -> Result<Str, String> {
    let wts = worktrees(&porcelain);
    Ok(find_wt(&wts, &id).map_or(s(""), |w| w.path.as_str().into()))
}

/// The worktree with idea/<id> checked out, or else grove's worktree for it
/// (grove/worktrees/<id>) with a detached HEAD, as while a rebase is stopped.
pub(super) fn find_wt<'a>(wts: &'a [Worktree], id: &str) -> Option<&'a Worktree> {
    let want = format!("refs/heads/idea/{id}");
    let tail = format!("/grove/worktrees/{id}");
    wts.iter().find(|w| w.branch == want).or_else(|| {
        wts.iter()
            .find(|w| w.branch.is_empty() && w.path.ends_with(&tail))
    })
}

/// The idea whose grove worktree (grove/worktrees/<id>) path is, or "".
pub fn id_of_path(path: Str) -> Result<Str, String> {
    Ok(match path.rsplit_once("/grove/worktrees/") {
        Some((_, id)) if is_valid_id(id) => s(id),
        _ => s(""),
    })
}

fn new(id: &str) -> Idea {
    Idea {
        id: s(id),
        name: s(id),
        parent: s(""),
        fork: s(""),
        status: s("active"),
        sections: List::default(),
    }
}

/// Reads an idea's metadata, filling what's missing (a name is the id, a
/// status is active).
pub fn parse_idea(text: Str, id: Str) -> Result<ResIdea, String> {
    let file = if id.is_empty() {
        "root.toml".to_string()
    } else {
        format!("{id}.toml")
    };
    let t: toml::Table = match text.parse() {
        Ok(t) => t,
        Err(e) => return Ok(ResIdea::Err(no_span(format!("{file}: {e}")))),
    };
    let str_of = |t: &toml::Table, k: &str, d: &str| -> Str {
        t.get(k).and_then(|v| v.as_str()).unwrap_or(d).into()
    };
    let mut i = new(&id);
    i.name = str_of(&t, "name", &id);
    i.parent = str_of(&t, "parent", "");
    i.fork = str_of(&t, "fork", "");
    i.status = str_of(&t, "status", "active");
    i.sections = sections_of(&t);
    Ok(ResIdea::Ok(i))
}

/// The [[sections]] of a metadata file.
pub(super) fn sections_of(t: &toml::Table) -> List<Section> {
    let Some(xs) = t.get("sections").and_then(|v| v.as_array()) else {
        return List::default();
    };
    xs.iter()
        .filter_map(|x| x.as_table())
        .filter_map(|x| {
            Some(Section {
                interior: x.get("interior")?.as_str()?.into(),
                expanded: x.get("expanded").and_then(|v| v.as_bool()).unwrap_or(true),
                term: x.get("term").and_then(|v| v.as_integer()).unwrap_or(0),
                session: x
                    .get("session")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .into(),
            })
        })
        .collect()
}

/// The [[sections]] of a metadata file, as TOML.
pub(super) fn sections_toml(xs: &List<Section>) -> String {
    let mut out = String::new();
    for x in xs.iter() {
        out.push_str(&format!(
            "\n[[sections]]\ninterior = {}\nexpanded = {}\nterm = {}\n",
            quoted(&x.interior),
            x.expanded,
            x.term
        ));
        if !x.session.is_empty() {
            out.push_str(&format!("session = {}\n", quoted(&x.session)));
        }
    }
    out
}

/// A TOML basic string.
pub(super) fn quoted(x: &str) -> String {
    let mut out = String::from("\"");
    for c in x.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c if c.is_control() => out.push_str(&format!("\\u{:04X}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Writes an idea's metadata as TOML.
pub fn idea_toml(i: Idea) -> Result<Str, String> {
    let mut out = String::from("# grove's metadata for an idea: not committed, not pushed.\n");
    for (k, v) in [
        ("id", &i.id),
        ("name", &i.name),
        ("parent", &i.parent),
        ("fork", &i.fork),
        ("status", &i.status),
    ] {
        out.push_str(&format!("{k} = {}\n", quoted(v)));
    }
    out.push_str(&sections_toml(&i.sections));
    Ok(out.into())
}

/// The metadata of an idea that has none stored: named after its id, with no
/// parent (so it hangs from HEAD), active, with no sections.
pub fn new_idea(id: Str) -> Result<Idea, String> {
    Ok(new(&id))
}

/// The ids of the ideas: those with metadata (file names <id>.toml) and those
/// with a branch (lines "refs/heads/idea/<id> <commit>" from `git
/// for-each-ref`), sorted, each once, leaving out ones that aren't valid.
pub fn ids_of(files: List<Str>, branches: Str) -> Result<List<Str>, String> {
    let mut ids = BTreeSet::new();
    for f in files.iter() {
        if let Some(id) = f.strip_suffix(".toml") {
            ids.insert(id.to_string());
        }
    }
    for line in branches.lines() {
        if let Some(id) = line
            .split(' ')
            .next()
            .and_then(|r| r.strip_prefix("refs/heads/idea/"))
        {
            ids.insert(id.to_string());
        }
    }
    Ok(ids
        .into_iter()
        .filter(|id| is_valid_id(id))
        .map(|id| id.into())
        .collect())
}

/// Reads a string field, or d if it's missing or not a string.
pub fn str_or(j: Json, key: Str, d: Str) -> Result<Str, String> {
    Ok(match field(&j, &key) {
        Some(Json::Str(x)) => x.clone(),
        _ => d,
    })
}

/// Reads the "sections" array of a request: each an object with "interior",
/// and optionally "expanded", "term" and "session".
pub fn parse_sections(j: Json) -> Result<ResSectionList, String> {
    let bad = |msg: &str| Ok(ResSectionList::Err(no_span(msg.into())));
    let Some(Json::Arr(xs)) = field(&j, "sections") else {
        return bad("missing sections, an array");
    };
    let mut out = vec![];
    for (i, x) in xs.iter().enumerate() {
        let Some(Json::Str(interior)) = field(x, "interior") else {
            return bad(&format!("sections[{i}]: missing interior, a string"));
        };
        let expanded = match field(x, "expanded") {
            None => true,
            Some(Json::Bool(b)) => *b,
            Some(_) => return bad(&format!("sections[{i}]: expanded isn't a bool")),
        };
        let term = match field(x, "term") {
            None | Some(Json::Null) => 0,
            Some(Json::Num(n)) => *n,
            Some(_) => return bad(&format!("sections[{i}]: term isn't an integer")),
        };
        let session = match field(x, "session") {
            None | Some(Json::Null) => s(""),
            Some(Json::Str(x)) => x.clone(),
            Some(_) => return bad(&format!("sections[{i}]: session isn't a string")),
        };
        out.push(Section {
            interior: interior.clone(),
            expanded,
            term,
            session,
        });
    }
    Ok(ResSectionList::Ok(out.into()))
}

/// Sections of an idea that's been merged, its worktree gone: the same
/// interiors, expanded as they were, with no terminals or agent sessions.
pub fn fresh_sections(xs: List<Section>) -> Result<List<Section>, String> {
    Ok(xs
        .iter()
        .map(|x| Section {
            term: 0,
            session: s(""),
            ..x.clone()
        })
        .collect())
}

/// Sections once their terminals have stopped: the same, with no terminals,
/// keeping agents' sessions, which load again when the idea is restored.
pub fn stopped_sections(xs: List<Section>) -> Result<List<Section>, String> {
    Ok(xs
        .iter()
        .map(|x| Section {
            term: 0,
            ..x.clone()
        })
        .collect())
}

/// Maps a path to the grove page served there: "grove" for /, "grove-term"
/// for /terminal, "grove-agent" for /agent, "" for any other.
pub fn grove_page(path: Str) -> Result<Str, String> {
    Ok(s(match &*path {
        "/" => "grove",
        "/terminal" => "grove-term",
        "/agent" => "grove-agent",
        _ => "",
    }))
}

pub(super) fn sections_json(xs: &List<Section>) -> Json {
    Json::Arr(
        xs.iter()
            .map(|x| {
                let mut fs = vec![
                    ("interior", Json::Str(x.interior.clone())),
                    ("expanded", Json::Bool(x.expanded)),
                    ("term", Json::Num(x.term)),
                ];
                if !x.session.is_empty() {
                    fs.push(("session", Json::Str(x.session.clone())));
                }
                obj(fs)
            })
            .collect(),
    )
}

/// The refs TreeWith asks `git for-each-ref` about: HEAD's branch, each viewed
/// pull request's local one, and the ideas'.
pub fn tracked_refs(f: Forest) -> Result<List<Str>, String> {
    let branches = std::iter::once(&f.main).chain(f.prs.iter().map(|p| &p.branch));
    Ok(branches
        .filter(|b| !b.is_empty())
        .map(|b| s(&format!("refs/heads/{b}")))
        .chain(std::iter::once(s("refs/heads/idea/")))
        .collect())
}

/// How far each branch is ahead of its upstream and behind it, by branch, as
/// CountsOf gives it ("1 2"), from lines of `git for-each-ref
/// --format=%(refname) %(upstream) %(upstream:track,nobracket)`: none for one
/// with no upstream, or whose upstream is gone.
pub fn tracks(out: Str) -> Result<Map<Str, Str>, String> {
    Ok(out
        .lines()
        .filter_map(|l| {
            let mut fs = l.splitn(3, ' ');
            let branch = fs.next()?.strip_prefix("refs/heads/")?;
            let upstream = fs.next()?;
            let track = fs.next().unwrap_or("").trim();
            if upstream.is_empty() || track == "gone" {
                return None;
            }
            // "ahead 1, behind 2", either alone, or "" for neither.
            let n = |what: &str| {
                track
                    .split(", ")
                    .find_map(|x| x.strip_prefix(what))
                    .map_or("0", str::trim)
            };
            Some((s(branch), s(&format!("{} {}", n("ahead"), n("behind")))))
        })
        .collect())
}

/// What m (Tracks) says of branch; "" for nothing.
pub fn track_of(m: Map<Str, Str>, branch: Str) -> Result<Str, String> {
    Ok(m.get(&branch).cloned().unwrap_or_else(|| s("")))
}

/// The ith number of counts (CountsOf, SyncCounts), 0 if there's none.
fn count(c: &str, i: usize) -> i64 {
    c.split(' ')
        .nth(i)
        .and_then(|x| x.parse().ok())
        .unwrap_or(0)
}

/// The worktrees of the tree's nodes, each once: the repository's own, the
/// viewed pull requests' and the ideas', from Grove.Worktrees' output.
pub fn node_dirs(top: Str, worktrees: Str, f: Forest) -> Result<List<Str>, String> {
    let wts = self::worktrees(&worktrees);
    let mut dirs = BTreeSet::from([top.to_string()]);
    let prs = f.prs.iter().filter_map(|p| super::prs_leaf::pr_wt(&wts, p));
    let ideas = f.ideas.iter().filter_map(|i| find_wt(&wts, &i.id));
    dirs.extend(prs.chain(ideas).map(|w| w.path.clone()));
    Ok(dirs.iter().map(|d| s(d)).collect())
}

/// Builds the tree's JSON: HEAD (id "", kind head: the branch checked out in
/// the repository's own worktree, its name and sections), each viewed pull
/// request (kind pr: its number, title, author, branches, base and parent,
/// whether it hangs from HEAD loosely, its checks, review and mergeability,
/// its worktree and sections, and whether its branch was rebased here since
/// it was pushed (rebased) and how it stands to its remote branch in words
/// (sync)), each idea that has a branch (kind idea:
/// its parent, top (HEAD or the pull request its line hangs from), worktree,
/// head and sections; one with no worktree is discarded), whether pull
/// requests are on (mode), and the interiors that can be opened. An idea is
/// merged when its metadata says so, or when its branch has commits of its
/// own (its head isn't its fork, or with no fork, its top's head) and
/// they're all in its top (merged: by top, `git for-each-ref --merged
/// <head>` lines). It's behind when it's active and its fork isn't its
/// parent's head. own: whether it has commits its parent doesn't (commits of
/// its own, and its head isn't its parent's). Every
/// node says how far its branch is ahead of its upstream (ahead), how many of
/// the upstream's commits it hasn't (missing) and how many of those are to
/// pull (pull: a pull request's leaves out ones it had before it was rebased
/// here), and whether it has one (tracked), from counts (PrCounts, by id) or
/// else tracks (Tracks), and
/// whether its worktree has changes that aren't committed (dirty: by
/// worktree, Grove.Dirty). agents: what agents said of
/// each node. follow: how a node follows its parent (follows, from the
/// queue: follow.sys), null when it's up to date: state queued, waiting, conflict (also while a rebase is
/// stopped in its worktree) or behind (not in the queue), why in words, and
/// whether a person has seen it; HEAD's says why it can't fast-forward; a
/// pull request is behind whenever the queue has it standing somewhere, also
/// in state pull or by hand (see Standing).
pub fn tree_json(
    repo: Repo,
    worktrees: Str,
    forest: Forest,
    merged: Map<Str, Str>,
    counts: Map<Str, Str>,
    tracks: Map<Str, Str>,
    dirty: Map<Str, bool>,
    interiors: List<Interior>,
    agents: Map<Str, AgentStatus>,
    follows: Map<Str, Standing>,
    mode: PrMode,
) -> Result<Json, String> {
    let follow = |state: &str, why: &str, seen: bool| {
        if state.is_empty() {
            Json::Null
        } else {
            obj(vec![
                ("seen", Json::Bool(seen)),
                ("state", jstr(state)),
                ("why", jstr(why)),
            ])
        }
    };
    let standing = |id: &str| follows.get(&s(id));
    let agent = |id: &str| match agents.get(&s(id)) {
        Some(a) if !a.state.is_empty() => obj(vec![
            ("state", Json::Str(a.state.clone())),
            ("message", Json::Str(a.message.clone())),
            ("seen", Json::Bool(a.seen)),
            ("report", Json::Num(a.report)),
            ("jobEnded", Json::Num(a.job_ended)),
        ]),
        _ => Json::Null,
    };
    let wts = self::worktrees(&worktrees);
    // ahead, dirty, missing, pull and tracked: a node's branch (its counts,
    // c) and its worktree. What's to pull is all it's missing, unless c says.
    let git = |c: &str, wt: &str| {
        let pull = if c.split(' ').count() > 2 { 2 } else { 1 };
        vec![
            ("ahead", Json::Num(count(c, 0))),
            (
                "dirty",
                Json::Bool(dirty.get(&s(wt)).copied().unwrap_or(false)),
            ),
            ("missing", Json::Num(count(c, 1))),
            ("pull", Json::Num(count(c, pull))),
            ("tracked", Json::Bool(!c.is_empty())),
        ]
    };
    let track = |branch: &str| tracks.get(&s(branch)).map_or("", |c| &**c);
    let with = |mut fs: Vec<(&'static str, Json)>, more: Vec<(&'static str, Json)>| {
        fs.extend(more);
        obj(fs)
    };
    let heads = idea_heads(&forest.branches);
    let node_head = |id: &str| forest.heads.get(&s(id)).map_or("", |h| &**h);
    let dir_name = repo.top.rsplit('/').next().unwrap_or("").to_string();
    let main = &*forest.main;
    let root = &forest.root;
    let head_name = if !root.name.is_empty() {
        root.name.to_string()
    } else if !main.is_empty() {
        main.to_string()
    } else {
        "HEAD".to_string()
    };
    let mut out = vec![with(
        vec![
            ("agent", agent("")),
            ("behind", Json::Bool(false)),
            ("branch", jstr(main)),
            (
                "follow",
                standing("").map_or(Json::Null, |f| follow(&f.state, &f.why, f.seen)),
            ),
            ("fork", jstr("")),
            ("head", jstr(node_head(""))),
            ("id", jstr("")),
            ("kind", jstr("head")),
            ("name", jstr(&head_name)),
            ("parent", Json::Null),
            ("sections", sections_json(&root.sections)),
            ("status", jstr("active")),
            ("top", jstr("")),
            ("worktree", Json::Str(repo.top.clone())),
        ],
        git(track(main), &repo.top),
    )];
    let parents = super::prs_leaf::parents_of(&forest.prs, main);
    for p in forest.prs.iter() {
        let wt = super::prs_leaf::pr_wt(&wts, p);
        let wt = wt.map_or("", |w| &*w.path);
        let c = counts.get(&p.id).map_or("", |c| &**c);
        // Stepped on every run of the queue, so its standing is how it
        // follows its parent.
        let pf = standing(&p.id).filter(|f| !f.state.is_empty());
        let n = |i: usize| count(c, i);
        let head = node_head(&p.id);
        out.push(with(
            vec![
                ("agent", agent(&p.id)),
                ("author", Json::Str(p.author.clone())),
                ("base", Json::Str(p.base.clone())),
                ("basePr", Json::Num(p.base_pr)),
                ("behind", Json::Bool(pf.is_some())),
                ("branch", Json::Str(p.branch.clone())),
                ("checks", Json::Str(p.checks.clone())),
                ("draft", Json::Bool(p.draft)),
                (
                    "follow",
                    pf.map_or(Json::Null, |f| match &*f.state {
                        "queued" => follow("queued", "in the queue", f.seen),
                        _ => follow(&f.state, &f.why, f.seen),
                    }),
                ),
                ("fork", Json::Str(p.fork.clone())),
                ("head", jstr(head)),
                ("headRef", Json::Str(p.head.clone())),
                ("id", Json::Str(p.id.clone())),
                ("kind", jstr("pr")),
                (
                    "loose",
                    Json::Bool(super::prs_leaf::is_loose(&forest.prs, p, main)),
                ),
                ("mergeable", Json::Str(p.mergeable.clone())),
                ("name", Json::Str(p.name.clone())),
                ("number", Json::Num(p.number)),
                ("parent", jstr(parents.get(&*p.id).map_or("", |x| x))),
                (
                    "rebased",
                    Json::Bool(super::prs_leaf::was_rebased(n(0), n(1), n(2))),
                ),
                ("review", Json::Str(p.review.clone())),
                ("sections", sections_json(&p.sections)),
                ("status", jstr("active")),
                (
                    "sync",
                    jstr(&super::prs_leaf::sync_words(p, head, n(0), n(1), n(2))),
                ),
                ("title", Json::Str(p.title.clone())),
                ("top", Json::Str(p.id.clone())),
                ("url", Json::Str(p.url.clone())),
                ("worktree", jstr(wt)),
            ],
            git(c, wt),
        ));
    }
    let lines = lines_of(&forest.prs, &forest.ideas, &heads);
    for i in forest.ideas.iter().filter(|i| heads.contains_key(&*i.id)) {
        let branch = format!("refs/heads/idea/{}", i.id);
        let wt = find_wt(&wts, &i.id);
        let (parent, top) = lines
            .get(&*i.id)
            .map_or(("", ""), |(p, t)| (*p, t.as_str()));
        let head = heads.get(&*i.id).copied().unwrap_or("");
        let base = node_head(top);
        // Commits of its own: past its fork, or with no fork known (a branch
        // made by hand), past its top's head.
        let own = !head.is_empty() && head != if i.fork.is_empty() { base } else { &*i.fork };
        let in_top = merged
            .get(&s(top))
            .is_some_and(|m| m.lines().any(|l| l.trim() == branch));
        let status = if &*i.status == "merged" || (in_top && own) {
            "merged"
        } else if wt.is_some() {
            "active"
        } else {
            "discarded"
        };
        let parent_head = if parent.is_empty() || super::prs_leaf::is_pr(parent) {
            node_head(parent)
        } else {
            heads.get(parent).copied().unwrap_or("")
        };
        let behind = status == "active" && !parent_head.is_empty() && parent_head != &*i.fork;
        let rebasing = wt.is_some_and(|w| w.branch.is_empty());
        let f = standing(&i.id);
        let seen = f.is_some_and(|f| f.seen);
        let following = if status != "active" {
            Json::Null
        } else if rebasing {
            follow(
                "conflict",
                "a rebase stopped on a conflict: resolve it, git add the files, and run grove rebase --continue",
                seen,
            )
        } else if !behind {
            Json::Null
        } else {
            match f {
                Some(f) if matches!(&*f.state, "conflict" | "waiting") => {
                    follow(&f.state, &f.why, f.seen)
                }
                Some(f) if &*f.state == "queued" => follow("queued", "in the queue", f.seen),
                _ => follow(
                    "behind",
                    "not in the queue: rebase it onto its parent",
                    false,
                ),
            }
        };
        out.push(with(
            vec![
                ("id", Json::Str(i.id.clone())),
                ("kind", jstr("idea")),
                ("name", Json::Str(i.name.clone())),
                ("parent", jstr(parent)),
                ("top", jstr(top)),
                ("fork", Json::Str(i.fork.clone())),
                ("follow", following),
                ("status", jstr(status)),
                ("branch", jstr(&branch["refs/heads/".len()..])),
                ("head", jstr(head)),
                ("worktree", jstr(wt.map_or("", |w| &w.path))),
                ("sections", sections_json(&i.sections)),
                ("behind", Json::Bool(behind)),
                ("own", Json::Bool(own && head != parent_head)),
                ("rebasing", Json::Bool(rebasing)),
                ("agent", agent(&i.id)),
            ],
            git(
                track(&branch["refs/heads/".len()..]),
                wt.map_or("", |w| &w.path),
            ),
        ));
    }
    Ok(obj(vec![
        ("ok", Json::Bool(true)),
        (
            "repo",
            obj(vec![
                ("top", Json::Str(repo.top.clone())),
                ("name", jstr(&dir_name)),
            ]),
        ),
        (
            "prs",
            obj(vec![
                ("on", Json::Bool(mode.on)),
                ("why", Json::Str(mode.why.clone())),
            ]),
        ),
        ("ideas", Json::Arr(out.into())),
        (
            "interiors",
            Json::Arr(
                interiors
                    .iter()
                    .map(|x| {
                        obj(vec![
                            ("name", Json::Str(x.name.clone())),
                            ("mode", Json::Str(x.mode.clone())),
                        ])
                    })
                    .collect(),
            ),
        ),
    ]))
}

/// Answers with {"ok": true, key: value}, or the error.
pub fn answer(r: ResString, key: Str) -> Result<HttpResponse, String> {
    match r {
        ResString::Ok(v) => {
            super::ide_leaf::api(obj(vec![("ok", Json::Bool(true)), (&key, Json::Str(v))]))
        }
        ResString::Err(e) => super::ide_leaf::api_err(e.msg),
    }
}

/// a, or d if a is "".
pub fn or_str(a: Str, d: Str) -> Result<Str, String> {
    Ok(if a.is_empty() { d } else { a })
}

pub fn unwrap_sections(r: ResSectionList) -> Result<List<Section>, String> {
    match r {
        ResSectionList::Ok(xs) => Ok(xs),
        ResSectionList::Err(e) => Err(e.msg.to_string()),
    }
}

// ---- Interiors ----

/// The interiors grove has itself: the terminal, served by grove,
/// vandorf's IDE (`ide`), one per idea, and Claude (`claude`), an agent over
/// ACP on grove's agent page, one process for every idea. A manifest can
/// replace the last two.
pub fn built_ins(_n: i64) -> Result<List<Interior>, String> {
    Ok(vec![
        Interior {
            name: s("terminal"),
            mode: s("builtin"),
            start: s(""),
            open: s("/terminal?idea={idea}"),
            shared: false,
        },
        Interior {
            name: s("ide"),
            mode: s("per-worktree"),
            start: s("ide --addr 127.0.0.1:{port}"),
            open: s("{url}"),
            shared: false,
        },
        Interior {
            name: s("claude"),
            mode: s("agent"),
            start: s("npx -y @agentclientprotocol/claude-agent-acp"),
            open: s("/agent?idea={idea}&agent=claude"),
            shared: true,
        },
    ]
    .into())
}

/// Reads a manifest's [interior.<name>] and [agent.<name>] tables; an error
/// names the file. An agent is an interior of mode agent, its start the
/// command that runs it speaking ACP on its stdio, shown by grove's agent
/// page, and shared between ideas only if it says so.
pub fn parse_interiors(text: Str, file: Str) -> Result<ResInteriorList, String> {
    let bad = |msg: String| Ok(ResInteriorList::Err(no_span(format!("{file}: {msg}"))));
    let t: toml::Table = match text.parse() {
        Ok(t) => t,
        Err(e) => return bad(e.to_string()),
    };
    let mut out: Vec<Interior> = vec![];
    for (k, v) in &t {
        if k != "interior" && k != "agent" {
            return bad(format!(
                "unknown table `{k}`, expected `interior` or `agent`"
            ));
        }
        let Some(tables) = v.as_table() else {
            return bad(format!("`{k}` must be a table of {k}s, [{k}.<name>]"));
        };
        for (name, x) in tables {
            let Some(x) = x.as_table() else {
                return bad(format!("{k}.{name} must be a table"));
            };
            if out.iter().any(|y| *y.name == **name) {
                return bad(format!("`{name}` is both an interior and an agent"));
            }
            let get = |key: &str| -> Result<Option<&str>, String> {
                match x.get(key) {
                    None => Ok(None),
                    Some(v) => v
                        .as_str()
                        .map(Some)
                        .ok_or_else(|| format!("{k}.{name}.{key} must be a string")),
                }
            };
            if k == "agent" {
                if let Some(key) = x
                    .keys()
                    .find(|key| !matches!(key.as_str(), "acp" | "shared"))
                {
                    return bad(format!(
                        "agent.{name}: unknown key `{key}`, expected `acp` or `shared`"
                    ));
                }
                let shared = match x.get("shared") {
                    None => false,
                    Some(toml::Value::Boolean(b)) => *b,
                    Some(_) => {
                        return bad(format!("agent.{name}.shared must be true or false"));
                    }
                };
                let acp = match get("acp") {
                    Ok(Some(a)) if !a.trim().is_empty() => a,
                    Ok(_) => {
                        return bad(format!(
                            "agent.{name} needs `acp`, the command that runs it speaking ACP"
                        ));
                    }
                    Err(e) => return bad(e),
                };
                out.push(Interior {
                    name: s(name),
                    mode: s("agent"),
                    start: s(acp),
                    open: format!("/agent?idea={{idea}}&agent={}", url_encode(name)).into(),
                    shared,
                });
                continue;
            }
            for key in x.keys() {
                if !matches!(key.as_str(), "mode" | "start" | "open") {
                    return bad(format!(
                        "interior.{name}: unknown key `{key}`, expected `mode`, `start` or `open`"
                    ));
                }
            }
            let (mode, start, open) = match (get("mode"), get("start"), get("open")) {
                (Ok(m), Ok(st), Ok(o)) => (m.unwrap_or("per-worktree"), st, o.unwrap_or("{url}")),
                (Err(e), _, _) | (_, Err(e), _) | (_, _, Err(e)) => return bad(e),
            };
            if mode != "shared" && mode != "per-worktree" {
                return bad(format!(
                    "interior.{name}.mode must be \"shared\" or \"per-worktree\", found {mode:?}"
                ));
            }
            let Some(start) = start else {
                return bad(format!(
                    "interior.{name} needs `start`, the command that serves it"
                ));
            };
            out.push(Interior {
                name: s(name),
                mode: s(mode),
                start: s(start),
                open: s(open),
                shared: mode == "shared",
            });
        }
    }
    Ok(ResInteriorList::Ok(out.into()))
}

/// The interiors of a, with b's replacing a's of the same name, and b's
/// others after them. The terminal can't be replaced.
pub fn merge_interiors(a: List<Interior>, b: List<Interior>) -> Result<List<Interior>, String> {
    let mut out: Vec<Interior> = a.to_vec();
    for x in b.iter() {
        match out.iter_mut().find(|y| y.name == x.name) {
            Some(y) if &*y.mode == "builtin" => {}
            Some(y) => *y = x.clone(),
            None => out.push(x.clone()),
        }
    }
    Ok(out.into())
}

pub fn find_interior(xs: List<Interior>, name: Str) -> Result<MaybeInterior, String> {
    Ok(xs
        .iter()
        .find(|x| x.name == name)
        .map_or(MaybeInterior::None, |x| MaybeInterior::Some(x.clone())))
}

/// Whether a start command has a {port} for grove to fill.
pub fn has_port(cmd: Str) -> Result<bool, String> {
    Ok(cmd.contains("{port}"))
}

fn sh_quote(x: &str) -> String {
    if !x.is_empty()
        && x.chars().all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '/' | '-' | ':' | '@' | '=')
        })
    {
        x.to_string()
    } else {
        format!("'{}'", x.replace('\'', "'\\''"))
    }
}

pub fn interior_url(name: Str, url: Str) -> Result<Str, String> {
    if &*name != "ide" {
        return Ok(url);
    }
    let (base, fragment) = url
        .split_once('#')
        .map_or((&*url, ""), |(base, _)| (base, &url[base.len()..]));
    let (path, query) = base
        .split_once('?')
        .map_or((base, ""), |(path, query)| (path, query));
    let suffix = if query.is_empty() { "" } else { "&" };
    Ok(format!("{path}?embedded=1{suffix}{query}{fragment}").into())
}

fn url_encode(x: &str) -> String {
    let mut out = String::new();
    for b in x.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~' | b'/') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Fills a template's {name} placeholders from vars, leaving unknown ones as
/// they are. Each value but {url}'s is quoted for the shell ("sh") or
/// percent-encoded for a URL ("url").
pub fn fill(template: Str, vars: Map<Str, Str>, quote: Str) -> Result<Str, String> {
    let mut out = String::new();
    let mut rest = &*template;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        match after.find('}') {
            Some(j) if vars.contains_key(&after[..j]) => {
                let key = &after[..j];
                let v = &vars[key];
                out.push_str(&match (&*quote, key) {
                    (_, "url") => v.to_string(),
                    ("sh", _) => sh_quote(v),
                    ("url", _) => url_encode(v),
                    _ => v.to_string(),
                });
                rest = &after[j + 1..];
            }
            _ => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    Ok(out.into())
}

/// The placeholders of an idea's interior: {worktree}, {idea}, {base} and
/// {repo}.
pub fn vars(worktree: Str, idea: Str, base: Str, repo: Str) -> Result<Map<Str, Str>, String> {
    Ok([
        (s("worktree"), worktree),
        (s("idea"), idea),
        (s("base"), base),
        (s("repo"), repo),
    ]
    .into_iter()
    .collect())
}

// ---- grove for agents (agents.sys) ----

const USAGE: &str =
    "usage: grove [--addr host:port]     serve the idea tree (default 127.0.0.1:8090)
       grove <command> [args] [--json]

Commands work in the node whose worktree they're run in (\"this one\"): HEAD
in the repository's own worktree, a viewed pull request in its branch's,
an idea in its own. --idea and --from name another: HEAD, #<number> for a
pull request, or an idea's id; a bare #<number> does too. --json prints
what a command did, or its error, as JSON on stdout.

  list                       HEAD, the viewed pull requests and the ideas as
                             a tree; * marks this one
  current                    this node: its id, name, branch and worktree,
                             and what its agent is doing;
                             for a pull request its number, base, checks,
                             review, mergeability, and how far it's ahead
                             of and behind its remote branch
  branch [name] [--from <node>] [--run <cmd>]
         [--acp [--agent <a>] [--prompt <text>]]
                             a new idea branched from this one (or --from's),
                             at its head, with a worktree of its own and
                             no sections. --run opens a terminal in it and
                             types a command there, such as
                             --run 'npm run dev'. --acp starts an agent's
                             session in it, as grove acp does (--agent or
                             --prompt imply it).
  rename <name> [--idea <node>]
                             renames this node (or --idea)
  restore <idea>             gives a discarded idea its worktree back
  run [--idea <node>] [--new] [--] <cmd...>
                             types cmd into a terminal of this node (or
                             --idea's): its first terminal section whose
                             shell is at its prompt, else a new terminal,
                             kept in its sections; --new always opens one.
                             A terminal running a program (an agent, an
                             editor, this command itself) is never typed
                             into. One argument is a shell command line
                             (grove run 'make test && echo ok'); several are
                             quoted as words. Needs grove running.
  acp [--idea <node>] [--agent <a>] [--prompt <text>]
                             starts a session of an agent (an [agent.<a>] of
                             grove's interiors, claude by default) in this
                             node (or --idea's), kept in its sections as a
                             chat on grove's agent page, and sends it
                             --prompt as its first turn without waiting for
                             the answer (grove wait does). Needs grove
                             running.
  wait <idea> [--until done|attention|any|turn] [--timeout <d>]
       [--settle <d>] [--next]
                             waits until the idea's agent is done or needs
                             attention (any, the default), or the idea is
                             discarded, merged or off the map, then says
                             which. Exits 0 done, 1 attention, 2 gone, 3
                             timed out (--timeout 90s, 10m, 1h30m), 4 grove
                             unreachable, 5 any other error, such as an idea
                             with no agent, 6 waiting. Returns at once if the
                             agent has stopped already, unless --next, which
                             waits for its next report. Done is when its turn
                             is over and no background job of its runs, also
                             a turn that ends in a question: read the answer
                             with grove chat. --until turn doesn't wait for
                             the jobs: it's waiting if one runs on. As a job's
                             end often starts a turn, done right after one
                             has to last --settle (30s).
  prompt <idea> [--session <id>] <text>
                             sends text to the agent already in the idea, as
                             its next turn, without waiting for the answer:
                             to its session used last, or --session's
  chat <idea> [--session <id>] [--all]
                             prints what the agent in the idea last said, or
                             the whole chat with --all, and whether it's
                             still working or waiting for a permission
  status                     deprecated: does nothing, whatever its
                             arguments, so old hooks that run it don't fail.
                             grove sees what its agents do itself, over ACP.
  rebase [--idea <node>] [--continue]
                             rebases this idea (or pull request) onto its
                             parent's head. On a conflict it stops for you
                             to resolve it; then git add the files and grove
                             rebase --continue. An idea must be on its
                             parent's head to be merged.
  discard <idea>             discards an idea and the ideas on it
  merge [#<number>|<idea>] [--method squash|merge|rebase] [--keep-branch]
        [--ignore-checks]    merges an idea into its parent (HEAD, a pull
                             request or an idea; one that's an idea must be
                             idle), or a viewed pull request on GitHub:
                             by --method (the one last used by default),
                             deleting its branch unless --keep-branch; one
                             with failing checks needs --ignore-checks

Pull requests (with gh, https://cli.github.com, logged in):

  prs [--author me|<login>|any] [--status <s>] [--updated 30d|any] [--viewed]
                             the open pull requests, stacked by base; *
                             marks the viewed ones. --status is any, draft,
                             review, approved, changes or failing. Without
                             filters, the picker's last ones.
  view <number>              views a pull request: a node, and a worktree
                             with its branch checked out
  unview <number> [--yes]    stops viewing one; with ideas on it, which it
                             discards, it needs --yes
  open-pr [--branch <b>] [--title <t>] [--body <text>|--body-file <f>]
          [--draft]          opens a pull request from this idea (on HEAD
                             or on a pull request) into its parent's
                             branch: its branch is renamed to --branch (a
                             slug of its name by default) and pushed, and
                             its node becomes the pull request's
  push, pull                 pushes this pull request's branch (forcing,
                             with a lease, after a rebase), or pulls it,
                             fast-forward only
  help [agents]              this, or the guide for agents: handing work out
                             to other ideas, waiting for it and collecting it

Agents (anything run with $GROVE_TOKEN set, as in grove's terminals) can't
merge, discard, or unview --yes: those are left to people. Each command
works on the repository itself, then tells grove ($GROVE_URL, with
$GROVE_TOKEN) so its tree catches up at once.

grove's terminals have grove's directory first on PATH (put back after zsh's
and bash's startup files), and $GROVE_BIN, grove's own executable: scripts
and agents can run \"$GROVE_BIN\" branch ... wherever PATH has been reset.";

/// Reads grove's command line: a command first (help for -h, --help or
/// none; its one argument can only be `agents`), then its arguments and flags, as `--flag value` or `--flag=value`;
/// a bare #<number> names the node (as --idea does) for commands but view
/// and unview, whose argument is the number. err says what's wrong, for an
/// unknown command or flag or the wrong number of arguments. status, which is
/// deprecated, takes anything.
pub fn parse_cli(argv: List<Str>) -> Result<CliArgs, String> {
    let mut a = CliArgs {
        cmd: s("help"),
        args: List::default(),
        from: s(""),
        has_from: false,
        idea: s(""),
        has_idea: false,
        run: s(""),
        terminal: false,
        fresh: false,
        cont: false,
        json: false,
        yes: false,
        keep: false,
        ignore: false,
        draft: false,
        viewed: false,
        next: false,
        all: false,
        acp: false,
        opts: Map::default(),
        err: s(""),
    };
    let mut it = argv.iter().map(|x| x.to_string());
    match it.next().as_deref() {
        None | Some("-h" | "--help") => return Ok(a),
        Some("help") => {
            // `help <topic>`: agents is the only one.
            match it.next().as_deref() {
                None | Some("-h" | "--help" | "help") => {}
                Some("agents") => a.args = vec![s("agents")].into(),
                Some(x) => a.err = format!("no help on {x}, only on agents").into(),
            }
            return Ok(a);
        }
        Some(c) => a.cmd = s(c),
    }
    if &*a.cmd == "status" {
        a.json = it.any(|x| x == "--json");
        return Ok(a);
    }
    let mut args = vec![];
    let mut opts: BTreeMap<String, String> = BTreeMap::new();
    let mut used: Vec<String> = vec![];
    let fail = |mut a: CliArgs, msg: String| {
        a.err = msg.into();
        Ok(a)
    };
    const BOOLS: [&str; 13] = [
        "next",
        "all",
        "no-terminal",
        "acp",
        "new",
        "continue",
        "json",
        "yes",
        "keep-branch",
        "ignore-checks",
        "draft",
        "viewed",
        "help",
    ];
    const VALUED: [&str; 17] = [
        "until",
        "settle",
        "timeout",
        "session",
        "from",
        "agent",
        "prompt",
        "idea",
        "run",
        "method",
        "title",
        "body",
        "body-file",
        "branch",
        "author",
        "status",
        "updated",
    ];
    while let Some(x) = it.next() {
        if x == "-h" || x == "--help" {
            a.cmd = s("help");
            return Ok(a);
        }
        // `grove run`'s command is the rest, from its first word on.
        if x == "--" || (&*a.cmd == "run" && !args.is_empty()) {
            if x != "--" {
                args.push(x);
            }
            args.extend(it.by_ref());
            break;
        }
        let Some(flag) = x.strip_prefix("--") else {
            args.push(x);
            continue;
        };
        let (name, inline) = match flag.split_once('=') {
            Some((n, v)) => (n.to_string(), Some(v.to_string())),
            None => (flag.to_string(), None),
        };
        if BOOLS.contains(&name.as_str()) {
            if inline.is_some() {
                return fail(a, format!("--{name} takes no value"));
            }
            match name.as_str() {
                "new" => a.fresh = true,
                "continue" => a.cont = true,
                "json" => a.json = true,
                "yes" => a.yes = true,
                "keep-branch" => a.keep = true,
                "ignore-checks" => a.ignore = true,
                "draft" => a.draft = true,
                "viewed" => a.viewed = true,
                "next" => a.next = true,
                "all" => a.all = true,
                "acp" => a.acp = true,
                // --no-terminal: the default, still taken.
                _ => {}
            }
            used.push(name);
            continue;
        }
        if !VALUED.contains(&name.as_str()) {
            return fail(a, format!("unknown flag --{name}"));
        }
        let Some(v) = inline.or_else(|| it.next()) else {
            return fail(a, format!("--{name} needs a value"));
        };
        match name.as_str() {
            "from" => (a.from, a.has_from) = (v.into(), true),
            "idea" => (a.idea, a.has_idea) = (v.into(), true),
            "run" => (a.run, a.terminal) = (v.into(), true),
            _ => {
                opts.insert(name.clone(), v);
            }
        }
        used.push(name);
    }
    // A bare #<number> names the node, as --idea does.
    let numbered = |x: &str| {
        x.strip_prefix('#')
            .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
    };
    if !matches!(&*a.cmd, "view" | "unview" | "run") {
        if let Some(i) = args.iter().position(|x| numbered(x)) {
            if a.has_idea {
                return fail(a, "name the node once: with --idea or #<number>".into());
            }
            (a.idea, a.has_idea) = (args.remove(i).into(), true);
            used.push("idea".into());
        }
    }
    // merge's one argument is the node, as --idea is, and so is the first of
    // wait's, prompt's and chat's.
    if matches!(&*a.cmd, "merge" | "wait" | "prompt" | "chat") && !args.is_empty() && !a.has_idea {
        (a.idea, a.has_idea) = (args.remove(0).into(), true);
        used.push("idea".into());
    }
    let (n, min, max, flags): (usize, usize, usize, &[&str]) = match &*a.cmd {
        "list" => (args.len(), 0, 0, &[]),
        "current" | "push" | "pull" => (args.len(), 0, 0, &["idea"]),
        "branch" => (
            args.len(),
            0,
            1,
            &["from", "run", "no-terminal", "acp", "agent", "prompt"],
        ),
        "acp" => (args.len(), 0, 0, &["idea", "agent", "prompt"]),
        "wait" => (
            args.len(),
            0,
            0,
            &["idea", "until", "timeout", "settle", "next"],
        ),
        "prompt" => (args.len(), 1, 1, &["idea", "session"]),
        "chat" => (args.len(), 0, 0, &["idea", "session", "all"]),
        "rename" => (args.len(), 1, 1, &["idea"]),
        "restore" | "discard" | "view" => (args.len(), 1, 1, &[]),
        "unview" => (args.len(), 1, 1, &["yes"]),
        "run" => (args.len(), 1, usize::MAX, &["idea", "new"]),
        "rebase" => (args.len(), 0, 0, &["idea", "continue"]),
        "prs" => (args.len(), 0, 0, &["author", "status", "updated", "viewed"]),
        "open-pr" => (
            args.len(),
            0,
            0,
            &["idea", "branch", "title", "body", "body-file", "draft"],
        ),
        "merge" => (
            args.len(),
            0,
            0,
            &["idea", "method", "keep-branch", "ignore-checks"],
        ),
        c => return fail(a.clone(), format!("unknown command {c}")),
    };
    if let Some(f) = used
        .iter()
        .find(|f| *f != "json" && !flags.contains(&f.as_str()))
    {
        return fail(a.clone(), format!("grove {} takes no --{f}", a.cmd));
    }
    if a.terminal && used.iter().any(|f| f == "no-terminal") {
        return fail(a, "--run types its command into the new idea's terminal, so it can't go with --no-terminal".into());
    }
    // grove branch's --agent and --prompt are for the session --acp starts.
    if &*a.cmd == "branch" && (opts.contains_key("agent") || opts.contains_key("prompt")) {
        a.acp = true;
    }
    if opts.get("agent").is_some_and(|x| x.is_empty()) {
        return fail(a, "--agent needs an agent's name, such as claude".into());
    }
    if opts.contains_key("body") && opts.contains_key("body-file") {
        return fail(a, "give --body or --body-file, not both".into());
    }
    // An agent waiting for itself would never stop, so these name their node.
    if matches!(&*a.cmd, "wait" | "prompt" | "chat") && !a.has_idea {
        let text = if &*a.cmd == "prompt" {
            " and the text to send"
        } else {
            ""
        };
        return fail(
            a.clone(),
            format!(
                "grove {} takes an idea's id, #<number> or HEAD{text}",
                a.cmd
            ),
        );
    }
    if let Some(u) = opts
        .get("until")
        .filter(|u| !matches!(u.as_str(), "done" | "attention" | "any" | "turn"))
    {
        return fail(
            a,
            format!("--until is done, attention, any or turn, not {u}"),
        );
    }
    for f in ["timeout", "settle"] {
        if let Some(t) = opts
            .get(f)
            .filter(|t| super::collect_leaf::seconds(t).is_none())
        {
            return fail(
                a,
                format!("--{f} is a time such as 90s, 10m or 1h30m, not {t}"),
            );
        }
    }
    if n < min || n > max {
        let want = match (min, max) {
            (0, 0) => "no arguments".to_string(),
            (0, 1) => "at most one argument, the name".to_string(),
            (1, usize::MAX) => "a command, such as grove run -- make test".to_string(),
            _ if matches!(&*a.cmd, "view" | "unview") => "a pull request's number".to_string(),
            _ if &*a.cmd == "discard" => "an idea".to_string(),
            _ if &*a.cmd == "prompt" => "a node and the text to send, as one argument".to_string(),
            _ => "one argument".to_string(),
        };
        return fail(a.clone(), format!("grove {} takes {want}, not {n}", a.cmd));
    }
    if matches!(&*a.cmd, "view" | "unview")
        && args[0]
            .trim_start_matches('#')
            .parse::<i64>()
            .map_or(true, |n| n <= 0)
    {
        return fail(
            a.clone(),
            format!(
                "grove {} takes a pull request's number, not {}",
                a.cmd, args[0]
            ),
        );
    }
    if &*a.cmd == "rename" && args[0].is_empty() {
        return fail(a, "a name can't be empty".into());
    }
    if &*a.cmd == "prompt" && args[0].trim().is_empty() {
        return fail(
            a,
            "grove prompt takes a text to send, not an empty one".into(),
        );
    }
    if &*a.cmd == "run" && args.iter().all(|x| x.trim().is_empty()) {
        return fail(a, "grove run takes a command, not an empty one".into());
    }
    a.args = args.into_iter().map(Str::from).collect();
    a.opts = opts
        .into_iter()
        .map(|(k, v)| (Str::from(k), Str::from(v)))
        .collect();
    Ok(a)
}

/// A flag's value (--method, --title, --body, --body-file, --branch,
/// --author, --status, --updated, --agent, --prompt, --until, --timeout, --settle,
/// --session), or "".
pub fn opt(a: CliArgs, key: Str) -> Result<Str, String> {
    Ok(a.opts.get(&key).cloned().unwrap_or_default())
}

/// Whether a flag with a value was given.
pub fn has_opt(a: CliArgs, key: Str) -> Result<bool, String> {
    Ok(a.opts.contains_key(&key))
}

/// The first positional argument as a pull request's number (#42 or 42), or
/// 0.
pub fn arg_number(a: CliArgs) -> Result<i64, String> {
    Ok(a.args
        .first()
        .and_then(|x| x.trim_start_matches('#').parse().ok())
        .unwrap_or(0))
}

/// Why an agent ($GROVE_TOKEN set) can't run this command, or "": merging,
/// discarding and confirming unview are left to people.
pub fn people_only(a: CliArgs) -> Result<Str, String> {
    Ok(s(match &*a.cmd {
        "merge" => {
            "merging is left to people: merge in grove's tree (right-click the node), or run grove merge outside grove's terminals; grove rebase gets an idea ready"
        }
        "discard" => {
            "discarding is left to people: discard an idea in grove's tree (right-click its node)"
        }
        "unview" if a.yes => {
            "stopping viewing a pull request with ideas on it discards them, which is left to people: do it in grove's tree"
        }
        _ => "",
    }))
}

/// What a command did, said: text for people, and as JSON {"ok": true,
/// "message": text} with key set to value if key isn't "". An error stays
/// one.
pub fn says(r: ResString, key: Str, value: Str) -> Result<ResSaid, String> {
    Ok(match r {
        ResString::Ok(text) => {
            let mut f = vec![("message", jstr(&text)), ("ok", Json::Bool(true))];
            if !key.is_empty() {
                f.push((&key, jstr(&value)));
            }
            f.sort_by(|a, b| a.0.cmp(b.0));
            ResSaid::Ok(Said { json: obj(f), text })
        }
        ResString::Err(e) => ResSaid::Err(e),
    })
}

/// Data said: text for people and j, as it is, for --json. An error stays
/// one.
pub fn says_json(r: ResJson, text: Str) -> Result<ResSaid, String> {
    Ok(match r {
        ResJson::Ok(json) => ResSaid::Ok(Said { json, text }),
        ResJson::Err(e) => ResSaid::Err(e),
    })
}

/// An error as --json prints it: {"error": msg, "ok": false}.
pub fn err_json(msg: Str) -> Result<Json, String> {
    Ok(obj(vec![("error", jstr(&msg)), ("ok", Json::Bool(false))]))
}

/// A node of the tree (TreeJson), its JSON object; an error if the tree
/// hasn't it.
pub fn node_json(tree: Json, id: Str) -> Result<ResJson, String> {
    Ok(
        match tree_ideas(&tree)
            .into_iter()
            .find(|i| jfield(i, "id") == *id)
        {
            Some(i) => ResJson::Ok(i.clone()),
            None => ResJson::Err(no_span(format!("{id} isn't in the tree"))),
        },
    )
}

/// The picker's rows (PrRows), only the viewed ones.
pub fn only_viewed(rows: Json) -> Result<Json, String> {
    let Json::Obj(fs) = rows else {
        return Ok(rows);
    };
    Ok(Json::Obj(
        fs.iter()
            .map(|f| JsonField {
                key: f.key.clone(),
                value: match (&*f.key, &f.value) {
                    ("rows", Json::Arr(xs)) => Json::Arr(
                        xs.iter()
                            .filter(|r| matches!(field(r, "viewed"), Some(Json::Bool(true))))
                            .cloned()
                            .collect(),
                    ),
                    _ => f.value.clone(),
                },
            })
            .collect(),
    ))
}

/// grove's usage, for `grove help`.
pub fn cli_usage(_n: i64) -> Result<Str, String> {
    Ok(s(USAGE))
}

/// The guide for agents, for `grove help agents`.
pub fn agents_guide(_n: i64) -> Result<Str, String> {
    Ok(s(include_str!("agents_guide.md")))
}

/// Fails with msg, which grove prints as its error.
pub fn cli_fail(msg: Str) -> Result<(), String> {
    Err(msg.to_string())
}

/// The id of the idea a branch is checked out for: idea/<id> gives id; an
/// error for any other branch.
pub fn idea_of_branch(branch: Str) -> Result<ResString, String> {
    Ok(match branch.strip_prefix("idea/") {
        Some(id) if is_valid_id(id) => ResString::Ok(s(id)),
        _ => ResString::Err(no_span(format!(
            "this worktree isn't HEAD's, a pull request's or an idea's: it has {branch} checked out"
        ))),
    })
}

/// The value of r, or d if it's an error.
pub fn ok_or(r: ResString, d: Str) -> Result<Str, String> {
    Ok(match r {
        ResString::Ok(x) => x,
        ResString::Err(_) => d,
    })
}

/// The first positional argument, or "".
pub fn arg0(a: CliArgs) -> Result<Str, String> {
    Ok(a.args.first().cloned().unwrap_or_default())
}

pub(super) fn json_quote(x: &str) -> String {
    let mut o = String::from("\"");
    for c in x.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// The command `grove run` types: its one argument as it is (a command line
/// for the shell), or its several each quoted for the shell, joined by
/// spaces.
pub fn run_cmd(a: CliArgs) -> Result<Str, String> {
    Ok(match a.args.len() {
        1 => a.args[0].clone(),
        _ => a
            .args
            .iter()
            .map(|x| sh_quote(x))
            .collect::<Vec<_>>()
            .join(" ")
            .into(),
    })
}

/// A run's JSON body: {"idea", "cmd", "new"}.
pub fn run_body(idea: Str, cmd: Str, fresh: bool) -> Result<Str, String> {
    Ok(format!(
        "{{\"idea\": {}, \"cmd\": {}, \"new\": {fresh}}}",
        json_quote(&idea),
        json_quote(&cmd)
    )
    .into())
}

/// The terminal of an idea's sections to run a command in: the first
/// terminal section's whose terminal is one of mine (opened in the idea's
/// worktree) and idle (its shell at its prompt); 0 if there's none.
pub fn run_terminal(xs: List<Section>, mine: List<i64>, idle: List<i64>) -> Result<i64, String> {
    Ok(xs
        .iter()
        .filter(|x| &*x.interior == "terminal" && x.term != 0)
        .map(|x| x.term)
        .find(|t| mine.contains(t) && idle.contains(t))
        .unwrap_or(0))
}

/// The body telling grove a node was rebased (or its stopped rebase
/// finished), so its children are queued.
pub fn rebase_notice(idea: Str) -> Result<Str, String> {
    Ok(format!(r#"{{"idea": {}, "rebase": true}}"#, json_quote(&idea)).into())
}

/// The body telling grove an idea was restored, so it's queued.
pub fn restore_notice(idea: Str) -> Result<Str, String> {
    Ok(format!(r#"{{"idea": {}, "restore": true}}"#, json_quote(&idea)).into())
}

/// A notification's JSON body: {"idea", "open", "run"}.
pub fn notify_body(idea: Str, open: bool, run: Str) -> Result<Str, String> {
    Ok(format!(
        "{{\"idea\": {}, \"open\": {open}, \"run\": {}}}",
        json_quote(&idea),
        json_quote(&run)
    )
    .into())
}

/// Reads a bool field, or d if it's missing or not a bool.
pub fn bool_or(j: Json, key: Str, d: bool) -> Result<bool, String> {
    Ok(match field(&j, &key) {
        Some(Json::Bool(b)) => *b,
        _ => d,
    })
}

/// What's typed into a new terminal for run: run and a return, or nothing.
pub fn typed(run: Str) -> Result<Str, String> {
    Ok(if run.is_empty() {
        s("")
    } else {
        format!("{run}\r").into()
    })
}

/// An idea's sections with a terminal kept in them: its first terminal
/// section with none running gets it, expanded; else a new expanded terminal
/// section is added last.
pub fn with_terminal(xs: List<Section>, term: i64) -> Result<List<Section>, String> {
    let mut v: Vec<Section> = xs.iter().cloned().collect();
    match v
        .iter_mut()
        .find(|x| &*x.interior == "terminal" && x.term == 0)
    {
        Some(x) => {
            x.term = term;
            x.expanded = true;
        }
        None => v.push(Section {
            interior: s("terminal"),
            expanded: true,
            term,
            session: s(""),
        }),
    }
    Ok(v.into())
}

/// An idea's sections with an agent's session kept in them: its first
/// section of that agent with no session yet gets it, expanded; else a new
/// expanded section is added last.
pub fn with_session(xs: List<Section>, agent: Str, session: Str) -> Result<List<Section>, String> {
    let mut v: Vec<Section> = xs.iter().cloned().collect();
    match v
        .iter_mut()
        .find(|x| x.interior == agent && x.session.is_empty())
    {
        Some(x) => {
            x.session = session;
            x.expanded = true;
        }
        None => v.push(Section {
            interior: agent,
            expanded: true,
            term: 0,
            session,
        }),
    }
    Ok(v.into())
}

/// The agent a command names (--agent), or claude, grove's own.
pub fn agent_of(a: CliArgs) -> Result<Str, String> {
    Ok(a.opts
        .get(&s("agent"))
        .filter(|x| !x.is_empty())
        .cloned()
        .unwrap_or_else(|| s("claude")))
}

/// A session's JSON body, for the agent route: {"idea", "agent", "prompt"}.
pub fn acp_body(idea: Str, agent: Str, prompt: Str) -> Result<Str, String> {
    Ok(format!(
        "{{\"idea\": {}, \"agent\": {}, \"prompt\": {}}}",
        json_quote(&idea),
        json_quote(&agent),
        json_quote(&prompt)
    )
    .into())
}

/// The session grove's answer to the agent route names, or "".
pub fn session_in(answer: ResString) -> Result<Str, String> {
    Ok(match answer {
        ResString::Ok(b) => serde_json::from_str::<serde_json::Value>(&b)
            .ok()
            .and_then(|v| v["session"].as_str().map(Str::from))
            .unwrap_or_default(),
        ResString::Err(_) => s(""),
    })
}

/// What `grove acp` says it did, from grove's answer: the agent's new
/// session in the idea, and whether it was sent the prompt; an error if
/// grove couldn't be asked or turned it away, which without $GROVE_URL says
/// grove acp needs grove running.
pub fn acp_text(idea: Str, agent: Str, answer: ResString) -> Result<ResString, String> {
    let at = if idea.is_empty() {
        "HEAD".to_string()
    } else {
        format!("idea {idea}")
    };
    Ok(match &answer {
        ResString::Ok(b) => {
            let prompted = b.contains("\"prompted\":true");
            let sid = session_in(answer.clone())?;
            ResString::Ok(
                format!(
                    "grove started a {agent} session in {at}: {sid}{}",
                    if prompted {
                        ", and sent it the prompt"
                    } else {
                        ""
                    }
                )
                .into(),
            )
        }
        ResString::Err(e) if e.msg.starts_with("no $GROVE_URL") => {
            ResString::Err(no_span(format!(
                "grove acp starts its sessions in grove, so it needs grove running: {}",
                e.msg
            )))
        }
        ResString::Err(e) => ResString::Err(no_span(format!(
            "no {agent} session was started: {}",
            e.msg
        ))),
    })
}

/// What `grove branch --acp` says of the agent's session (BranchedText's
/// acp): started, or why it wasn't.
pub fn acp_note(agent: Str, answer: ResString) -> Result<Str, String> {
    Ok(match &answer {
        ResString::Ok(_) => match acp_text(s(""), agent, answer)? {
            ResString::Ok(t) => t.replacen(" in HEAD", " in it", 1).into(),
            ResString::Err(e) => e.msg,
        },
        ResString::Err(e) => format!("no {agent} session was started in it: {}", e.msg).into(),
    })
}

pub fn unwrap_i(r: ResInt) -> Result<i64, String> {
    match r {
        ResInt::Ok(n) => Ok(n),
        ResInt::Err(e) => Err(e.msg.to_string()),
    }
}

pub(super) fn jfield(j: &Json, key: &str) -> String {
    match field(j, key) {
        Some(Json::Str(x)) => x.to_string(),
        _ => String::new(),
    }
}

fn tree_ideas(tree: &Json) -> Vec<&Json> {
    match field(tree, "ideas") {
        Some(Json::Arr(xs)) => xs.iter().collect(),
        _ => vec![],
    }
}

/// How a node of the tree is named on the command line: HEAD, #<number> or
/// an idea's id.
fn label(i: &Json) -> String {
    match jfield(i, "kind").as_str() {
        "head" => "HEAD".into(),
        "pr" => format!(
            "#{}",
            match field(i, "number") {
                Some(Json::Num(n)) => *n,
                _ => 0,
            }
        ),
        _ => jfield(i, "id"),
    }
}

/// What a node's agent last said, "working" or "attention: why", if it has.
fn agent_words(i: &Json) -> Option<String> {
    let a = field(i, "agent").filter(|a| !matches!(a, Json::Null))?;
    Some(match (jfield(a, "state"), jfield(a, "message")) {
        (state, m) if m.is_empty() => state,
        (state, m) => format!("{state}: {m}"),
    })
}

/// The tree (TreeJson) as text, a node a line, from HEAD, each pull request
/// and idea indented under its parent, with * on here's (none if here is
/// "-"), how a node follows its parent when it isn't up to date ([conflict:
/// why], [needs attention: why], [waiting for ...], [queued] or [behind]),
/// whether a pull request was rebased here and isn't pushed, and what its
/// agent last said ([agent working], [agent done] or [agent attention: why]).
pub fn tree_text(tree: Json, here: Str) -> Result<Str, String> {
    // How a node follows its parent, when it isn't up to date.
    fn note(i: &Json) -> String {
        let sync = match field(i, "rebased") {
            Some(Json::Bool(true)) => format!("  [{}]", jfield(i, "sync")),
            _ => String::new(),
        };
        follow_note(i) + &sync + &agent_words(i).map_or(String::new(), |a| format!("  [agent {a}]"))
    }
    fn follow_note(i: &Json) -> String {
        let Some(f) = field(i, "follow").filter(|f| !matches!(f, Json::Null)) else {
            return String::new();
        };
        match (jfield(f, "state").as_str(), jfield(f, "why")) {
            ("conflict", why) => format!("  [conflict: {why}]"),
            ("pull" | "by hand", why) => format!("  [needs attention: {why}]"),
            ("waiting", why) => format!("  [{why}]"),
            (state, _) => format!("  [{state}]"),
        }
    }
    let ideas = tree_ideas(&tree);
    let mut kids: BTreeMap<String, Vec<&Json>> = BTreeMap::new();
    for i in ideas.iter().filter(|i| jfield(i, "kind") != "head") {
        kids.entry(jfield(i, "parent")).or_default().push(i);
    }
    let mut out = vec![];
    fn walk(
        i: &Json,
        depth: usize,
        here: &str,
        kids: &BTreeMap<String, Vec<&Json>>,
        out: &mut Vec<String>,
    ) {
        let id = jfield(i, "id");
        let mark = if id == here { "*" } else { " " };
        let gone = match jfield(i, "status").as_str() {
            "discarded" => "  [discarded]",
            "merged" => "  [merged]",
            _ => "",
        };
        let what = match jfield(i, "kind").as_str() {
            "head" => format!(
                "  ({})",
                match jfield(i, "branch") {
                    b if b.is_empty() => "detached".into(),
                    b => b,
                }
            ),
            "pr" => format!(
                "  ({} → {}{})",
                jfield(i, "headRef"),
                jfield(i, "base"),
                if matches!(field(i, "draft"), Some(Json::Bool(true))) {
                    ", draft"
                } else {
                    ""
                }
            ),
            _ => String::new(),
        };
        out.push(format!(
            "{mark} {}{:<10}  {}{what}{gone}{}",
            "  ".repeat(depth),
            label(i),
            jfield(i, "name"),
            note(i)
        ));
        if jfield(i, "kind") == "head" {
            // HEAD's children are the rest of the tree, at its depth.
            for k in kids.get("").into_iter().flatten() {
                walk(k, depth, here, kids, out);
            }
            return;
        }
        for k in kids.get(&id).into_iter().flatten() {
            walk(k, depth + 1, here, kids, out);
        }
    }
    if let Some(h) = ideas.iter().find(|i| jfield(i, "kind") == "head") {
        let mark = if here.is_empty() { "*" } else { " " };
        out.push(format!(
            "{mark} {:<10}  {}",
            "HEAD",
            jfield(h, "name")
                + &match jfield(h, "branch") {
                    b if b.is_empty() => "  (detached)".to_string(),
                    b => format!("  ({b})"),
                }
                + &note(h)
        ));
        for k in kids.get("").into_iter().flatten() {
            walk(k, 1, &here, &kids, &mut out);
        }
    }
    Ok(out.join("\n").into())
}

/// A node of the tree (TreeJson) as text: its id, name, branch and worktree;
/// for a pull request its number, base, checks, review, mergeability and how
/// far it is ahead of and behind its remote branch; for an idea its parent
/// and top; what its agent last said, if it has; an error if the tree hasn't it.
pub fn idea_text(tree: Json, id: Str) -> Result<ResString, String> {
    let ideas = tree_ideas(&tree);
    let Some(i) = ideas.iter().find(|i| jfield(i, "id") == *id) else {
        return Ok(ResString::Err(no_span(if super::prs_leaf::is_pr(&id) {
            format!("{id} isn't viewed: grove view shows it")
        } else {
            format!("idea {id} isn't in the tree: it has no branch idea/{id}")
        })));
    };
    let num = |k: &str| match field(i, k) {
        Some(Json::Num(n)) => *n,
        _ => 0,
    };
    let node = |p: &str| -> String {
        ideas.iter().find(|x| jfield(x, "id") == p).map_or(
            if p.is_empty() {
                "HEAD".into()
            } else {
                p.to_string()
            },
            |x| format!("{} ({})", label(x), jfield(x, "name")),
        )
    };
    let mut lines = vec![
        format!("id:        {}", label(i)),
        format!("name:      {}", jfield(i, "name")),
        format!(
            "branch:    {}",
            match jfield(i, "branch") {
                b if b.is_empty() => "(none: detached)".to_string(),
                b => b,
            }
        ),
        format!("worktree:  {}", jfield(i, "worktree")),
    ];
    match jfield(i, "kind").as_str() {
        "pr" => {
            let or = |x: String, d: &str| {
                if x.is_empty() {
                    d.to_string()
                } else {
                    x.to_lowercase().replace('_', " ")
                }
            };
            lines.push(format!("number:    {}", num("number")));
            lines.push(format!("title:     {}", jfield(i, "title")));
            lines.push(format!("author:    {}", jfield(i, "author")));
            lines.push(format!("head:      {}", jfield(i, "headRef")));
            lines.push(format!("base:      {}", jfield(i, "base")));
            lines.push(format!(
                "parent:    {}{}",
                node(&jfield(i, "parent")),
                if matches!(field(i, "loose"), Some(Json::Bool(true))) {
                    " (its base isn't viewed)"
                } else {
                    ""
                }
            ));
            lines.push(format!(
                "draft:     {}",
                matches!(field(i, "draft"), Some(Json::Bool(true)))
            ));
            lines.push(format!("checks:    {}", or(jfield(i, "checks"), "none")));
            lines.push(format!("review:    {}", or(jfield(i, "review"), "none")));
            lines.push(format!(
                "mergeable: {}",
                or(jfield(i, "mergeable"), "unknown")
            ));
            lines.push(if matches!(field(i, "tracked"), Some(Json::Bool(true))) {
                let note = match field(i, "rebased") {
                    Some(Json::Bool(true)) => format!("\nremote:    {}", jfield(i, "sync")),
                    _ => String::new(),
                };
                format!(
                    "ahead:     {}\nbehind:    {}{note}",
                    num("ahead"),
                    num("pull")
                )
            } else {
                "remote:    (no upstream)".to_string()
            });
            lines.push(format!("url:       {}", jfield(i, "url")));
        }
        "idea" => {
            lines.push(format!("parent:    {}", node(&jfield(i, "parent"))));
            lines.push(format!("top:       {}", node(&jfield(i, "top"))));
            lines.push(format!("status:    {}", jfield(i, "status")));
        }
        _ => {}
    }
    if let Some(a) = agent_words(i) {
        lines.push(format!("agent:     {a}"));
    }
    Ok(ResString::Ok(lines.join("\n").into()))
}

fn not_told(e: &Diag) -> String {
    format!(
        "grove wasn't told ({}); its tree catches up within a few seconds",
        e.msg
    )
}

/// What `grove branch` says it did: the new idea, where its worktree is, and
/// whether grove opened a terminal in it (notified: grove's answer, or why it
/// couldn't be told), then acp, what it says of an agent's session (AcpNote),
/// unless it's "".
pub fn branched_text(
    id: Str,
    name: Str,
    from: Str,
    worktree: Str,
    open: bool,
    run: Str,
    notified: ResString,
    acp: Str,
) -> Result<Str, String> {
    let from = if from.is_empty() {
        s("HEAD")
    } else if let Some(n) = from.strip_prefix("pr@") {
        format!("#{n}").into()
    } else {
        from
    };
    let mut out = vec![format!(
        "branched idea {id}{} from {from}",
        if name.is_empty() {
            String::new()
        } else {
            format!(" ({name})")
        }
    )];
    out.push(format!("worktree: {worktree}"));
    match (&notified, open) {
        (ResString::Ok(_), true) if run.is_empty() => {
            out.push("grove opened a terminal in it".into())
        }
        (ResString::Ok(_), true) => {
            out.push(format!("grove opened a terminal in it, running: {run}"))
        }
        (ResString::Ok(_), false) => {}
        (ResString::Err(e), _) => {
            out.push(not_told(e));
            if open {
                out.push(if run.is_empty() {
                    "no terminal was opened in it".to_string()
                } else {
                    format!("no terminal was opened in it, so this didn't run: {run}")
                });
            }
        }
    }
    if !acp.is_empty() {
        out.push(acp.to_string());
    }
    Ok(out.join("\n").into())
}

/// What a command says after a change, and whether grove was told:
/// done, then a note if notified is an error.
pub fn told_text(done: Str, notified: ResString) -> Result<Str, String> {
    Ok(match notified {
        ResString::Ok(_) => done,
        ResString::Err(e) => format!("{done}\n{}", not_told(&e)).into(),
    })
}

/// What `grove run` says it did, from grove's answer: where it ran cmd, and
/// whether in a new terminal; an error if grove couldn't be asked or
/// turned it away, which without $GROVE_URL says grove run needs grove
/// running.
pub fn ran_text(idea: Str, cmd: Str, answer: ResString) -> Result<ResString, String> {
    let at = if idea.is_empty() {
        "HEAD".to_string()
    } else {
        format!("idea {idea}")
    };
    Ok(match answer {
        // grove's answers are compact JSON.
        ResString::Ok(b) if b.contains("\"opened\":true") => {
            ResString::Ok(format!("grove opened a terminal in {at}, running: {cmd}").into())
        }
        ResString::Ok(_) => {
            ResString::Ok(format!("grove typed into a terminal of {at}: {cmd}").into())
        }
        ResString::Err(e) if e.msg.starts_with("no $GROVE_URL") => {
            ResString::Err(no_span(format!(
                "grove run types into grove's terminals, so it needs grove running: {}",
                e.msg
            )))
        }
        ResString::Err(e) => ResString::Err(no_span(format!("didn't run: {}", e.msg))),
    })
}

/// Prints nothing: what a command that succeeds quietly gives.
pub fn silent(_n: i64) -> Result<(), String> {
    Ok(())
}

// ---- An idea's life (lifecycle.sys) ----

/// Ideas in the tree's order, parents before children, from HEAD and the
/// pull requests: the active ones only (one whose parent isn't among them
/// comes first, as on HEAD).
pub fn tree_order(xs: List<Idea>) -> Result<List<Idea>, String> {
    let active: Vec<&Idea> = xs.iter().filter(|i| &*i.status == "active").collect();
    let ids: BTreeSet<&str> = active.iter().map(|i| &*i.id).collect();
    let parent = |i: &Idea| -> String {
        if ids.contains(&*i.parent) && i.parent != i.id {
            i.parent.to_string()
        } else {
            String::new()
        }
    };
    let mut out: Vec<Idea> = vec![];
    let mut level = vec![String::new()];
    let mut seen: BTreeSet<String> = BTreeSet::new();
    while !level.is_empty() {
        let mut next = vec![];
        for p in &level {
            let these: Vec<&Idea> = active
                .iter()
                .copied()
                .filter(|i| parent(i) == *p && !seen.contains(&*i.id))
                .collect();
            for i in these {
                seen.insert(i.id.to_string());
                out.push((*i).clone());
                next.push(i.id.to_string());
            }
        }
        level = next;
    }
    Ok(out.into())
}

/// An idea and every idea under it, in xs, children before their parents
/// (the idea itself last); none if xs hasn't it.
pub fn subtree(xs: List<Idea>, id: Str) -> Result<List<Idea>, String> {
    let mut out = vec![];
    if xs.iter().any(|i| i.id == id) {
        walk_under(&xs, &id, &mut BTreeSet::new(), &mut out);
    }
    Ok(out.into())
}

/// Adds the ideas under id to out, children before their parents, then the
/// idea id itself if it's one of xs.
fn walk_under(xs: &List<Idea>, id: &str, seen: &mut BTreeSet<String>, out: &mut Vec<Idea>) {
    if !seen.insert(id.to_string()) {
        return;
    }
    for c in xs.iter().filter(|c| &*c.parent == id && &*c.id != id) {
        walk_under(xs, &c.id, seen, out);
    }
    if let Some(i) = xs.iter().find(|i| &*i.id == id) {
        out.push(i.clone());
    }
}

/// The ideas of xs, those whose parent is from given to instead.
pub fn with_parents(xs: List<Idea>, from: Str, to: Str) -> Result<List<Idea>, String> {
    Ok(xs
        .iter()
        .map(|i| {
            if i.parent == from {
                Idea {
                    parent: to.clone(),
                    ..i.clone()
                }
            } else {
                i.clone()
            }
        })
        .collect())
}

/// The ideas of xs whose parent is id.
pub fn children_of(xs: List<Idea>, id: Str) -> Result<List<Idea>, String> {
    Ok(xs
        .iter()
        .filter(|i| i.parent == id && i.id != id)
        .cloned()
        .collect())
}

pub fn seen_report(j: Json) -> Result<i64, String> {
    Ok(match field(&j, "report") {
        Some(Json::Num(n)) if *n > 0 => *n,
        None => 0,
        _ => -1,
    })
}

/// Whether state is one an agent can report: working, waiting (on a
/// background job), attention, done, or "" (none).
pub fn valid_state(state: Str) -> Result<bool, String> {
    Ok(matches!(
        &*state,
        "working" | "waiting" | "attention" | "done" | ""
    ))
}

/// What a merge says it did: the idea merged, what it was merged into (and
/// whether that's a pull request, whose branch then has commits to push),
/// and the ideas that couldn't be rebased onto its new head, each with why.
pub fn merged_text(name: Str, into: Str, pr: bool, skipped: List<Str>) -> Result<Str, String> {
    let mut out = if skipped.is_empty() {
        format!("merged {name} into {into}; every other idea on it is up to date")
    } else {
        format!(
            "merged {name} into {into}; not rebased onto it, so flagged: {}",
            skipped
                .iter()
                .map(|x| x.to_string())
                .collect::<Vec<_>>()
                .join("; ")
        )
    };
    if pr {
        out.push_str(&format!(
            "\n{into} has commits to push: push it to update the pull request"
        ));
    }
    Ok(out.into())
}

/// An idea's name, or its id if it has none.
pub fn name_of(i: Idea) -> Result<Str, String> {
    Ok(if i.name.is_empty() { i.id } else { i.name })
}

/// The error of r, or "" if it's Ok.
pub fn unwrap_err(r: ResString) -> Result<Str, String> {
    Ok(match r {
        ResString::Ok(_) => s(""),
        ResString::Err(e) => e.msg,
    })
}

pub fn unwrap_idea(r: ResIdea) -> Result<Idea, String> {
    match r {
        ResIdea::Ok(i) => Ok(i),
        ResIdea::Err(e) => Err(e.msg.to_string()),
    }
}

pub fn unwrap_ideas(r: ResIdeaList) -> Result<List<Idea>, String> {
    match r {
        ResIdeaList::Ok(i) => Ok(i),
        ResIdeaList::Err(e) => Err(e.msg.to_string()),
    }
}

pub fn unwrap_interiors(r: ResInteriorList) -> Result<List<Interior>, String> {
    match r {
        ResInteriorList::Ok(i) => Ok(i),
        ResInteriorList::Err(e) => Err(e.msg.to_string()),
    }
}

pub fn join_with(xs: List<Str>, sep: Str) -> Result<Str, String> {
    Ok(xs
        .iter()
        .map(|x| x.to_string())
        .collect::<Vec<_>>()
        .join(&sep)
        .into())
}

/// The idea i with another parent.
pub fn with_parent(i: Idea, parent: Str) -> Result<Idea, String> {
    Ok(Idea { parent, ..i })
}

// ---- The forest (prs.sys) ----

/// The heads of the idea branches, by id, from lines "refs/heads/idea/<id>
/// <commit>" of `git for-each-ref`.
pub(super) fn idea_heads(branches: &str) -> BTreeMap<&str, &str> {
    branches
        .lines()
        .filter_map(|l| {
            let (r, h) = l.split_once(' ')?;
            Some((r.strip_prefix("refs/heads/idea/")?, h.trim()))
        })
        .collect()
}

/// The head of an idea's branch, from lines of `git for-each-ref` as IdsOf
/// reads them; "" if it has none.
pub fn branch_head(branches: Str, id: Str) -> Result<Str, String> {
    Ok(s(idea_heads(&branches).get(&*id).copied().unwrap_or("")))
}

/// The ideas of xs, each whose id is in parents with that parent instead.
pub fn adopted(xs: List<Idea>, parents: Map<Str, Str>) -> Result<List<Idea>, String> {
    Ok(xs
        .iter()
        .map(|i| match parents.get(&i.id) {
            Some(p) => Idea {
                parent: p.clone(),
                ..i.clone()
            },
            None => i.clone(),
        })
        .collect())
}

/// For each idea with a branch, its parent and the node at the top of its
/// line as the tree shows them: its parent if that's HEAD, a viewed pull
/// request or another idea with a branch, else HEAD.
fn lines_of<'a>(
    prs: &'a List<Pr>,
    ideas: &'a List<Idea>,
    heads: &BTreeMap<&str, &str>,
) -> BTreeMap<&'a str, (&'a str, String)> {
    let parents: BTreeMap<&str, &str> = ideas
        .iter()
        .filter(|i| heads.contains_key(&*i.id))
        .map(|i| {
            let p = if super::prs_leaf::has_parent(i, prs, heads) {
                &*i.parent
            } else {
                ""
            };
            (&*i.id, p)
        })
        .collect();
    let fixed: List<Idea> = parents
        .iter()
        .map(|(id, p)| Idea {
            parent: s(p),
            ..new(id)
        })
        .collect();
    parents
        .iter()
        .map(|(id, p)| {
            let top = super::prs_leaf::top_of(fixed.clone(), s(id)).unwrap_or_default();
            (*id, (*p, top.to_string()))
        })
        .collect()
}

/// The idea of xs with this id; an error if there's none.
pub fn find_idea(xs: List<Idea>, id: Str) -> Result<ResIdea, String> {
    Ok(match xs.iter().find(|i| i.id == id) {
        Some(i) => ResIdea::Ok(i.clone()),
        None => ResIdea::Err(no_span(format!("no such idea: {id}"))),
    })
}

/// Every idea under id (HEAD, a pull request or an idea) in xs, children
/// before their parents.
pub fn beneath(xs: List<Idea>, id: Str) -> Result<List<Idea>, String> {
    let mut out = vec![];
    walk_under(&xs, &id, &mut BTreeSet::new(), &mut out);
    if out.last().is_some_and(|i| i.id == id) {
        out.pop();
    }
    Ok(out.into())
}

/// The head of the node id in heads, or "" if it has none.
pub fn head_of(heads: Map<Str, Str>, id: Str) -> Result<Str, String> {
    Ok(heads.get(&id).cloned().unwrap_or_default())
}

/// The number git printed, or -1 if it failed.
pub fn count_of(r: ResString) -> Result<i64, String> {
    Ok(match r {
        ResString::Ok(n) => n.trim().parse().unwrap_or(-1),
        ResString::Err(_) => -1,
    })
}

/// Whether a file name is a metadata file's: it ends in .toml.
pub fn is_toml(name: Str) -> Result<bool, String> {
    Ok(name.ends_with(".toml"))
}

/// The names of the ideas of xs that are active: that have a worktree
/// (WorktreeOf) in the output of `git worktree list --porcelain`.
pub fn active_names(xs: List<Idea>, porcelain: Str) -> Result<List<Str>, String> {
    let wts = worktrees(&porcelain);
    Ok(xs
        .iter()
        .filter(|i| find_wt(&wts, &i.id).is_some())
        .map(|i| {
            if i.name.is_empty() {
                i.id.clone()
            } else {
                i.name.clone()
            }
        })
        .collect())
}

pub fn unwrap_forest(r: ResForest) -> Result<Forest, String> {
    match r {
        ResForest::Ok(f) => Ok(f),
        ResForest::Err(e) => Err(e.msg.to_string()),
    }
}

/// The error of r, which must be one.
pub fn unwrap_err_repo(r: ResRepo) -> Result<Str, String> {
    match r {
        ResRepo::Err(e) => Ok(e.msg),
        ResRepo::Ok(_) => Err("not an error".into()),
    }
}

/// The error of r, which must be one.
pub fn unwrap_err_said(r: ResSaid) -> Result<Str, String> {
    match r {
        ResSaid::Err(e) => Ok(e.msg),
        ResSaid::Ok(_) => Err("not an error".into()),
    }
}
