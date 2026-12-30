//! Leaves for the diff as marks (diff.sys): where a declaration is in its
//! text, which procs don't check, the marks on a proc's diagram (nodes and
//! edges added or changed, the nodes next to them, tombstones for what was
//! removed, for each regions), the changes outside the graphs as text diffs,
//! and the change list.

use super::doc_leaf::{PlacedEdge, edge_fields, field, node_json, node_keys, placed_edges, qual};
use crate::vcc::types::*;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

fn jstr(x: &str) -> Json {
    Json::Str(x.into())
}

fn obj(fs: Vec<(&str, Json)>) -> Json {
    Json::Obj(fs.into_iter().map(|(k, v)| field(k, v)).collect())
}

fn arr(xs: Vec<Json>) -> Json {
    Json::Arr(xs.into())
}

fn strs<I: IntoIterator<Item = S>, S: AsRef<str>>(xs: I) -> Json {
    arr(xs.into_iter().map(|s| jstr(s.as_ref())).collect())
}

/// The field `key` of a JSON object, if it is one and has it.
fn get<'a>(j: &'a Json, key: &str) -> Option<&'a Json> {
    match j {
        Json::Obj(fs) => fs.iter().find(|f| &*f.key == key).map(|f| &f.value),
        _ => None,
    }
}

fn get_str<'a>(j: &'a Json, key: &str) -> &'a str {
    match get(j, key) {
        Some(Json::Str(s)) => s,
        _ => "",
    }
}

fn get_arr(j: &Json, key: &str) -> Vec<Json> {
    match get(j, key) {
        Some(Json::Arr(xs)) => xs.to_vec(),
        _ => vec![],
    }
}

fn get_fields(j: &Json, key: &str) -> Vec<JsonField> {
    match get(j, key) {
        Some(Json::Obj(fs)) => fs.to_vec(),
        _ => vec![],
    }
}

/// j with field `key` set to v, added at the end if it had none.
fn with(j: Json, key: &str, v: Json) -> Json {
    let mut fs = match j {
        Json::Obj(fs) => fs.to_vec(),
        _ => vec![],
    };
    match fs.iter_mut().find(|f| &*f.key == key) {
        Some(f) => f.value = v,
        None => fs.push(field(key, v)),
    }
    Json::Obj(fs.into())
}

// ---- Declarations in their text ----

fn word_end(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
        i += 1;
    }
    i
}

/// Skips whitespace and `//` comments from i.
fn skip_ws(b: &[u8], mut i: usize) -> usize {
    loop {
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if !b[i..].starts_with(b"//") {
            return i;
        }
        while i < b.len() && b[i] != b'\n' {
            i += 1;
        }
    }
}

/// Skips from the bracket `open` at i past the one that closes it, over
/// strings and `//` comments; to the end of the text if it isn't closed.
fn skip_balanced(b: &[u8], mut i: usize, open: u8, close: u8) -> usize {
    let mut depth = 0;
    while i < b.len() {
        match b[i] {
            b'"' => {
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    if b[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
            }
            b'/' if b.get(i + 1) == Some(&b'/') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            c if c == open => depth += 1,
            c if c == close => {
                depth -= 1;
                if depth == 0 {
                    return i + 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    b.len()
}

/// Skips a type as written from i: `[]T`, `map[K]V`, `{ .. }`, `enum { .. }`,
/// `Name` or `Name<..>`.
fn skip_type(b: &[u8], i: usize) -> usize {
    let i = skip_ws(b, i);
    match b.get(i) {
        Some(b'[') => skip_type(b, skip_balanced(b, i, b'[', b']')),
        Some(b'{') => skip_balanced(b, i, b'{', b'}'),
        Some(c) if c.is_ascii_alphabetic() || *c == b'_' => {
            let j = word_end(b, i);
            let k = skip_ws(b, j);
            match (&b[i..j], b.get(k)) {
                (b"enum", Some(b'{')) => skip_balanced(b, k, b'{', b'}'),
                (b"map", Some(b'[')) => skip_type(b, skip_balanced(b, k, b'[', b']')),
                (_, Some(b'<')) => skip_balanced(b, k, b'<', b'>'),
                _ => j,
            }
        }
        _ => i,
    }
}

/// Up to and past the `;` from i, outside strings.
fn to_semicolon(b: &[u8], mut j: usize) -> usize {
    while j < b.len() && b[j] != b';' {
        if b[j] == b'"' {
            j += 1;
            while j < b.len() && b[j] != b'"' {
                if b[j] == b'\\' {
                    j += 1;
                }
                j += 1;
            }
        }
        j += 1;
    }
    (j + 1).min(b.len())
}

/// Where the line holding `at` starts, moved up over the comment lines
/// directly above it.
fn with_comments(src: &str, at: usize) -> usize {
    let mut start = src[..at].rfind('\n').map_or(0, |i| i + 1);
    while start > 0 {
        let above = src[..start - 1].rfind('\n').map_or(0, |i| i + 1);
        if !src[above..start - 1].trim_start().starts_with("//") {
            break;
        }
        start = above;
    }
    start
}

/// Where the declaration whose name is at `at` starts and ends in src: from
/// the comment lines directly above its line to its closing `}` (a proc) or
/// its `;` (a func).
fn decl_extent(src: &str, at: usize) -> (usize, usize) {
    let mut at = at.min(src.len());
    while !src.is_char_boundary(at) {
        at -= 1;
    }
    let start = with_comments(src, at);
    let b = src.as_bytes();
    let mut i = skip_ws(b, word_end(b, at));
    if b.get(i) == Some(&b'(') {
        i = skip_ws(b, skip_balanced(b, i, b'(', b')'));
    }
    if b.get(i) == Some(&b':') {
        i = skip_ws(b, skip_type(b, i + 1));
    }
    let end = if b.get(i) == Some(&b'{') {
        skip_balanced(b, i, b'{', b'}')
    } else {
        to_semicolon(b, i)
    };
    (start, end)
}

/// Finds the text of the declaration whose name is at `at` in src: from the
/// comment lines directly above it to its closing brace (a proc) or semicolon
/// (a func).
pub fn decl_text(src: Str, at: i64) -> Result<Str, String> {
    let (a, e) = decl_extent(&src, at.max(0) as usize);
    Ok(src[a..e].into())
}

/// A proc's declaration as written on a side.
fn proc_text(side: &DiffSide, pid: i64) -> String {
    let span = &side.prog.nodes[pid as usize].span;
    match side.srcs.get(span.file as usize) {
        Some(src) => decl_text(src.clone(), span.at)
            .map(|s| s.to_string())
            .unwrap_or_default(),
        None => String::new(),
    }
}

/// The top-level declarations of a kind in a side's files, by name: each
/// `type`, `interface` or `func` starting a line, with its comments, up to
/// its `;` (or an interface's closing `}`).
fn top_decls(srcs: &[Str], kw: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for src in srcs {
        let b = src.as_bytes();
        let mut line = 0;
        while line < b.len() {
            let rest = &src[line..];
            if let Some(after) = rest.strip_prefix(kw).filter(|r| r.starts_with([' ', '\t'])) {
                let name_at = line + kw.len() + (after.len() - after.trim_start().len());
                let name_end = word_end(b, name_at);
                let name = src[name_at..name_end].to_string();
                let end = if kw == "interface" {
                    let open = src[name_end..].find('{').map_or(b.len(), |i| name_end + i);
                    skip_balanced(b, open, b'{', b'}')
                } else {
                    to_semicolon(b, name_end)
                };
                if !name.is_empty() {
                    out.insert(name, src[with_comments(src, line)..end].to_string());
                }
            }
            line = src[line..].find('\n').map_or(b.len(), |i| line + i + 1);
        }
    }
    out
}

// ---- Which procs don't check ----

/// Sorts errors by the top-level proc they're in, by name, each proc's
/// rendered with its text; every error under "" if one is outside every
/// top-level proc.
pub fn blame(
    file: File,
    srcs: List<Str>,
    paths: List<Str>,
    errors: List<Diag>,
) -> Result<Map<Str, FailedProc>, String> {
    let render =
        |es: Vec<Diag>| super::cli_leaf::render_errors(es.into(), paths.clone(), srcs.clone());
    // Each top-level proc: its name, file and extent.
    let procs: Vec<(Str, i64, usize, usize)> = file
        .nodes
        .iter()
        .filter_map(|n| match n {
            Node::Proc(p) => {
                let src = srcs.get(p.name.span.file as usize)?;
                let (a, e) = decl_extent(src, p.name.span.at as usize);
                Some((p.name.name.clone(), p.name.span.file, a, e))
            }
            Node::Func(_) => None,
        })
        .collect();
    let mut by: BTreeMap<Str, (Vec<Diag>, String)> = BTreeMap::new();
    for e in errors.iter() {
        let at = e.span.at.max(0) as usize;
        let Some((name, f, a, end)) = procs
            .iter()
            .find(|(_, f, a, end)| *f == e.span.file && *a <= at && at < *end)
        else {
            let all = FailedProc {
                error: render(errors.to_vec())?,
                text: Str::default(),
            };
            return Ok(Map::from_iter([(Str::default(), all)]));
        };
        let text = srcs[*f as usize][*a..*end].to_string();
        let entry = by.entry(name.clone()).or_insert_with(|| (vec![], text));
        entry.0.push(e.clone());
    }
    let mut out = BTreeMap::new();
    for (name, (es, text)) in by {
        out.insert(
            name,
            FailedProc {
                error: render(es)?,
                text: text.into(),
            },
        );
    }
    Ok(out.into())
}

/// Leaves the top-level procs named in `names` out of file.
pub fn without_procs(file: File, names: Map<Str, FailedProc>) -> Result<File, String> {
    let nodes = file
        .nodes
        .iter()
        .filter(|n| !matches!(n, Node::Proc(p) if names.contains_key(&p.name.name)))
        .cloned()
        .collect();
    Ok(File { nodes, ..file })
}

pub fn find_proc(p: &Program, name: &str) -> i64 {
    p.nodes
        .iter()
        .position(|n| matches!(n.kind, NodeKind::Proc(_)) && qual(n) == name)
        .map_or(-1, |i| i as i64)
}

/// Names every proc of either side, nested ones and ones that don't check
/// included, sorted.
pub fn proc_names(old: DiffSide, new: DiffSide) -> Result<List<Str>, String> {
    let mut names = BTreeSet::new();
    for side in [&old, &new] {
        for n in side.prog.nodes.iter() {
            if matches!(n.kind, NodeKind::Proc(_)) {
                names.insert(qual(n));
            }
        }
        names.extend(
            side.failed
                .keys()
                .filter(|k| !k.is_empty())
                .map(|k| k.to_string()),
        );
    }
    Ok(names.iter().map(|n| Str::from(n.as_str())).collect())
}

/// Finds the node of the proc named `name` in a side's program; -1 if it
/// has none.
pub fn proc_of(side: DiffSide, name: Str) -> Result<i64, String> {
    Ok(find_proc(&side.prog, &name))
}

fn proc_marks(status: &str, marks: Json) -> ProcMarks {
    ProcMarks {
        status: status.into(),
        marks,
    }
}

/// Compares a proc that doesn't check on a side as text: its errors and
/// its text on each side. Status compare if it checks on each side it's
/// on; skip if there's nothing to show (it doesn't check on either side
/// and its text didn't change, or it's inside a top-level proc whose
/// declaration doesn't check).
pub fn unchecked(old: DiffSide, new: DiffSide, name: Str) -> Result<ProcMarks, String> {
    let (of, nf) = (old.failed.get(&name), new.failed.get(&name));
    if of.is_none() && nf.is_none() {
        // A nested proc whose top-level proc was left out of a side.
        let covered = |side: &DiffSide| {
            find_proc(&side.prog, &name) < 0
                && name
                    .match_indices('.')
                    .any(|(i, _)| side.failed.contains_key(&name[..i]))
        };
        let status = if covered(&old) || covered(&new) {
            "skip"
        } else {
            "compare"
        };
        return Ok(proc_marks(status, Json::Null));
    }
    let text = |side: &DiffSide, f: Option<&FailedProc>| match f {
        Some(f) => Some(f.text.to_string()),
        None => {
            let p = find_proc(&side.prog, &name);
            (p >= 0).then(|| proc_text(side, p))
        }
    };
    let (ot, nt) = (text(&old, of), text(&new, nf));
    if of.is_some() && nf.is_some() && ot == nt {
        return Ok(proc_marks("skip", Json::Null));
    }
    let mut errors = vec![];
    for (side, f) in [("old", of), ("new", nf)] {
        if let Some(f) = f {
            errors.push((side, Json::Str(f.error.clone())));
        }
    }
    let marks = obj(vec![
        ("status", jstr("unchecked")),
        ("errors", obj(errors)),
        (
            "text",
            hunks(ot.as_deref().unwrap_or(""), nt.as_deref().unwrap_or("")),
        ),
    ]);
    Ok(proc_marks("unchecked", marks))
}

// ---- Text diffs ----

/// A line diff of two texts, unified: `@@ -a,b +c,d @@` headers, then lines
/// starting with ` ` (both), `-` (old only) or `+` (new only), with three
/// lines of context around each change. Empty if they're the same.
fn hunks(old: &str, new: &str) -> Json {
    strs(unified(old, new, 3))
}

fn unified(old: &str, new: &str, ctx: usize) -> Vec<String> {
    if old == new {
        return vec![];
    }
    let a: Vec<&str> = if old.is_empty() {
        vec![]
    } else {
        old.lines().collect()
    };
    let b: Vec<&str> = if new.is_empty() {
        vec![]
    } else {
        new.lines().collect()
    };
    let ops = line_ops(&a, &b);
    // Each op: (kind, old line, new line), kind ' ', '-' or '+'.
    let changed: Vec<usize> = (0..ops.len()).filter(|&i| ops[i].0 != ' ').collect();
    if changed.is_empty() {
        return vec![];
    }
    let mut out = vec![];
    let mut i = 0;
    while i < changed.len() {
        let lo = changed[i].saturating_sub(ctx);
        let mut hi = (changed[i] + ctx + 1).min(ops.len());
        let mut j = i + 1;
        while j < changed.len() && changed[j] <= hi + ctx {
            hi = (changed[j] + ctx + 1).min(ops.len());
            j += 1;
        }
        let span = &ops[lo..hi];
        let (oa, na) = (ops[lo].1, ops[lo].2);
        let ol = span.iter().filter(|o| o.0 != '+').count();
        let nl = span.iter().filter(|o| o.0 != '-').count();
        out.push(format!("@@ -{},{} +{},{} @@", oa + 1, ol, na + 1, nl));
        for (k, oi, ni) in span {
            let text = if *k == '+' { b[*ni] } else { a[*oi] };
            out.push(format!("{k}{text}"));
        }
        i = j;
    }
    out
}

/// The edit script between two lists of lines, by longest common
/// subsequence after their common ends; a middle too big for that is all
/// removed and added.
pub fn line_ops(a: &[&str], b: &[&str]) -> Vec<(char, usize, usize)> {
    let mut pre = 0;
    while pre < a.len() && pre < b.len() && a[pre] == b[pre] {
        pre += 1;
    }
    let mut suf = 0;
    while suf < a.len() - pre && suf < b.len() - pre && a[a.len() - 1 - suf] == b[b.len() - 1 - suf]
    {
        suf += 1;
    }
    let (am, bm) = (&a[pre..a.len() - suf], &b[pre..b.len() - suf]);
    let mut ops: Vec<(char, usize, usize)> = (0..pre).map(|i| (' ', i, i)).collect();
    let (n, m) = (am.len(), bm.len());
    if n * m > 4_000_000 {
        ops.extend((0..n).map(|i| ('-', pre + i, pre)));
        ops.extend((0..m).map(|j| ('+', pre + n, pre + j)));
    } else {
        // lcs[i][j]: the common subsequence of am[i..] and bm[j..].
        let mut lcs = vec![vec![0u32; m + 1]; n + 1];
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                lcs[i][j] = if am[i] == bm[j] {
                    lcs[i + 1][j + 1] + 1
                } else {
                    lcs[i + 1][j].max(lcs[i][j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < n || j < m {
            if i < n && j < m && am[i] == bm[j] {
                ops.push((' ', pre + i, pre + j));
                i += 1;
                j += 1;
            } else if j < m && (i == n || lcs[i][j + 1] > lcs[i + 1][j]) {
                ops.push(('+', pre + i, pre + j));
                j += 1;
            } else {
                ops.push(('-', pre + i, pre + j));
                i += 1;
            }
        }
    }
    let (ao, bo) = (a.len() - suf, b.len() - suf);
    ops.extend((0..suf).map(|k| (' ', ao + k, bo + k)));
    ops
}

// ---- Implementation files ----

/// A path relative to the project: `file`, as an implementation names it,
/// from the directory of the .sys file at `sys`.
fn leaf_path(sys: &str, file: &str) -> String {
    let mut parts: Vec<&str> = sys.split('/').collect();
    parts.pop();
    for seg in file.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                if parts.last().is_some_and(|p| *p != "..") {
                    parts.pop();
                } else {
                    parts.push("..");
                }
            }
            s => parts.push(s),
        }
    }
    parts.join("/")
}

/// Each implementation of a side's funcs: the func's qualified name, its
/// file relative to the project, its function, and whether it's in Go.
pub(super) fn impls(side: &DiffSide) -> Vec<(String, String, String, bool)> {
    let mut out = vec![];
    for n in side.prog.nodes.iter() {
        if let NodeKind::Func(f) = &n.kind {
            let Some(sys) = side.paths.get(n.span.file as usize) else {
                continue;
            };
            for im in f.imps.iter() {
                out.push((
                    qual(n),
                    leaf_path(sys, &im.file),
                    im.function.to_string(),
                    &*im.lang == "go",
                ));
            }
        }
    }
    out
}

/// Says which language each of a side's implementations is in, for a project
/// with the languages langs, as ResolveLabels does.
pub fn label_side(side: DiffSide, langs: List<Str>) -> Result<DiffSide, String> {
    let r = super::labels_leaf::resolve_labels(side.prog.clone(), langs, side.srcs.clone())?;
    Ok(DiffSide {
        prog: r.prog,
        ..side
    })
}

/// The files a side's funcs and native types name, by path relative to the
/// project.
fn native_files(side: &DiffSide) -> BTreeSet<String> {
    let types = side.prog.types.iter().flat_map(|t| t.imps.iter());
    impls(side)
        .into_iter()
        .map(|(_, p, ..)| p)
        .chain(types.filter_map(|im| {
            let sys = side.paths.get(im.span.file as usize)?;
            Some(leaf_path(sys, &im.file))
        }))
        .collect()
}

/// Lists the implementation files a side's funcs and native types name, by
/// path relative to the project, sorted, each once.
pub fn leaf_paths(side: DiffSide) -> Result<List<Str>, String> {
    let set = native_files(&side);
    Ok(set.iter().map(|p| Str::from(p.as_str())).collect())
}

/// Where each function in an implementation file starts: the byte offset
/// of its line, by name (the first, if there are several), found as the
/// viewer finds them. One pass over the file, so a side's many funcs don't
/// each scan it again.
pub fn function_starts(src: &str, go: bool) -> HashMap<String, usize> {
    // The identifier r starts with, and what's after it.
    fn ident(r: &str) -> (&str, &str) {
        let n = r
            .find(|c: char| !(c.is_alphanumeric() || c == '_'))
            .unwrap_or(r.len());
        (&r[..n], &r[n..])
    }
    let mut out = HashMap::new();
    let mut line = 0;
    while line < src.len() {
        let l = src[line..].split('\n').next().unwrap_or("");
        let t = l.trim_start();
        let name = if go {
            t.strip_prefix("func ").and_then(|r| {
                let r = r.trim_start();
                let r = if r.starts_with('(') {
                    r.find(')').map_or("", |i| r[i + 1..].trim_start())
                } else {
                    r
                };
                let (name, rest) = ident(r);
                (!name.is_empty() && rest.trim_start().starts_with(['(', '['])).then_some(name)
            })
        } else {
            let mut r = t;
            if let Some(x) = r.strip_prefix("pub") {
                r = if x.starts_with('(') {
                    x.find(')').map_or("", |i| &x[i + 1..])
                } else {
                    x
                };
                r = r.trim_start();
            }
            for q in ["const ", "async ", "unsafe "] {
                if let Some(x) = r.strip_prefix(q) {
                    r = x.trim_start();
                }
            }
            r.strip_prefix("fn ")
                .map(|r| ident(r.trim_start()).0)
                .filter(|name| !name.is_empty())
        };
        if let Some(name) = name {
            out.entry(name.to_string()).or_insert(line);
        }
        line = src[line..].find('\n').map_or(src.len(), |i| line + i + 1);
    }
    out
}

/// Where a function's text starts: the comments and attributes right above
/// at, the start of its line (from function_starts).
pub fn function_head(src: &str, at: usize) -> usize {
    let mut start = at;
    while start > 0 {
        let above = src[..start - 1].rfind('\n').map_or(0, |i| i + 1);
        let t = src[above..start - 1].trim_start();
        if !(t.starts_with("//") || t.starts_with("#[")) {
            break;
        }
        start = above;
    }
    start
}

/// A function's text in an implementation file, from its function_head,
/// found by brace matching (as the viewer finds it) from at, the start of
/// its line (from function_starts).
fn function_text(src: &str, at: usize, go: bool) -> Option<String> {
    let b = src.as_bytes();
    let start = function_head(src, at);
    let mut i = at + src[at..].find('{')?;
    let mut depth = 0;
    while i < b.len() {
        match b[i] {
            b'"' => {
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    if b[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
            }
            b'`' if go => {
                i = src[i + 1..].find('`').map_or(b.len(), |k| i + 1 + k);
            }
            b'\'' if b.get(i + 2) == Some(&b'\'') => i += 2,
            b'\'' if b.get(i + 1) == Some(&b'\\') => {
                i = src[i + 2..].find('\'').map_or(b.len(), |k| i + 2 + k);
            }
            b'/' if b.get(i + 1) == Some(&b'/') => {
                i = src[i..].find('\n').map_or(b.len(), |k| i + k);
                continue;
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                i = src[i + 2..].find("*/").map_or(b.len(), |k| i + 2 + k + 1);
            }
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(src[start..i + 1].to_string());
                }
            }
            _ => {}
        }
        i += 1;
    }
    Some(src[start..].to_string())
}

// ---- A proc's marks ----

/// One side's layout of a proc: its nodes' ids, and its edges.
struct View<'a> {
    prog: &'a Program,
    pid: i64,
    l: &'a Layout,
    keys: HashMap<i64, String>,
    by_key: HashMap<String, i64>,
    edges: Vec<PlacedEdge>,
}

impl<'a> View<'a> {
    fn new(prog: &'a Program, pid: i64, l: &'a Layout) -> View<'a> {
        let keys = node_keys(prog, l);
        let by_key = keys.iter().map(|(n, k)| (k.clone(), *n)).collect();
        let edges = placed_edges(prog, l);
        View {
            prog,
            pid,
            l,
            keys,
            by_key,
            edges,
        }
    }

    /// The placed nodes, by row, then column.
    fn nodes(&self) -> Vec<i64> {
        self.l.rows.iter().flat_map(|r| r.iter().copied()).collect()
    }

    fn has(&self, key: &str) -> bool {
        self.by_key.contains_key(key)
    }

    fn key(&self, n: i64) -> &str {
        &self.keys[&n]
    }

    /// The edges out of n, in order.
    fn out(&self, n: i64) -> Vec<&PlacedEdge> {
        self.edges.iter().filter(|e| e.src == n).collect()
    }

    /// The node's own content as the document shows it: what a change to
    /// makes it modified.
    fn content(&self, n: i64) -> Vec<JsonField> {
        let Json::Obj(fs) = node_json(self.prog, self.pid, n) else {
            return vec![];
        };
        fs.iter()
            .filter(|f| {
                matches!(
                    &*f.key,
                    "type" | "label" | "sublabel" | "sig" | "interface" | "branch"
                )
            })
            .cloned()
            .collect()
    }

    fn label(&self, n: i64) -> String {
        let Json::Obj(fs) = node_json(self.prog, self.pid, n) else {
            return String::new();
        };
        fs.iter()
            .find(|f| &*f.key == "label")
            .and_then(|f| match &f.value {
                Json::Str(s) => Some(s.to_string()),
                _ => None,
            })
            .unwrap_or_default()
    }

    /// The node's position in the grid, for ordering.
    fn at(&self, n: i64) -> (i64, i64) {
        self.l.pos.get(&n).map_or((i64::MAX, 0), |p| (p.r, p.c))
    }

    /// Each for each region, by the id of the node that opens it: the ids of
    /// the nodes in it, and of its sink.
    fn regions(&self) -> BTreeMap<String, (BTreeSet<String>, String)> {
        let NodeKind::Proc(p) = &self.prog.nodes[self.pid as usize].kind else {
            return BTreeMap::new();
        };
        let mut out = BTreeMap::new();
        for (opener, r) in p.graph.opens.iter() {
            let (Some(ok), Some(reg)) = (self.keys.get(opener), p.graph.regions.get(*r as usize))
            else {
                continue;
            };
            let nodes = reg
                .nodes
                .iter()
                .filter_map(|n| self.keys.get(n).cloned())
                .collect();
            let sink = self.keys.get(&reg.sink).cloned().unwrap_or_default();
            out.insert(ok.clone(), (nodes, sink));
        }
        out
    }
}

/// Pairs the edges out of a node (ne, on the new side) with those out of its
/// match (oe, on the old): each new edge's old partner, if any. Edges pair
/// when their kinds and their targets' ids agree; those whose labels agree
/// too pair first, then the rest in order.
fn pair(n: &View, ne: &[&PlacedEdge], o: &View, oe: &[&PlacedEdge]) -> Vec<Option<usize>> {
    let group = |s: &View, e: &PlacedEdge| (e.e.ty, s.key(e.e.target).to_string());
    let mut used = vec![false; oe.len()];
    let mut out = vec![None; ne.len()];
    for exact in [true, false] {
        for (i, e) in ne.iter().enumerate() {
            if out[i].is_some() {
                continue;
            }
            let g = group(n, e);
            let found = (0..oe.len()).find(|&j| {
                !used[j] && group(o, oe[j]) == g && (!exact || oe[j].e.label == e.e.label)
            });
            if let Some(j) = found {
                out[i] = Some(j);
                used[j] = true;
            }
        }
    }
    out
}

fn label_of(e: &Pending) -> String {
    match &e.label {
        MaybeStr::Some(l) => l.to_string(),
        MaybeStr::None => String::new(),
    }
}

/// An edge as a tombstone or the dashed line of a removed edge shows it: its
/// old id, its ends' ids and labels, and what it carried.
fn removed_edge(o: &View, e: &PlacedEdge) -> Json {
    let mut fs = vec![
        field("id", jstr(&e.id)),
        field("from", jstr(o.key(e.src))),
        field("to", jstr(o.key(e.e.target))),
        field("fromLabel", jstr(&o.label(e.src))),
        field("toLabel", jstr(&o.label(e.e.target))),
    ];
    fs.extend(edge_fields(&e.e));
    Json::Obj(fs.into())
}

/// What a removed node was, for its tombstone: its old id and what the
/// document showed of it.
fn removed_node(o: &View, n: i64) -> Json {
    let mut fs = vec![field("id", jstr(o.key(n)))];
    fs.extend(o.content(n));
    Json::Obj(fs.into())
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// A node's mark: added, or modified with what it was.
#[derive(Default)]
struct NodeMark {
    mark: &'static str,
    was: Vec<(String, Json)>,
}

/// Marks what changed between a proc's two layouts, keyed to the new
/// one's ids. A pid of -1: that side doesn't have the proc.
pub fn marks(
    old: DiffSide,
    opid: i64,
    ol: Layout,
    new: DiffSide,
    npid: i64,
    nl: Layout,
) -> Result<ProcMarks, String> {
    if opid < 0 && npid < 0 {
        return Ok(proc_marks("skip", Json::Null));
    }
    if npid < 0 {
        let o = View::new(&old.prog, opid, &ol);
        let marks = obj(vec![
            ("status", jstr("removed")),
            ("nodes", Json::Num(o.nodes().len() as i64)),
            ("text", hunks(&proc_text(&old, opid), "")),
        ]);
        return Ok(proc_marks("removed", marks));
    }
    let n = View::new(&new.prog, npid, &nl);
    let empty = Layout {
        rows: List::default(),
        pos: Map::default(),
        out: Map::default(),
    };
    let o = if opid < 0 {
        View::new(&old.prog, opid.max(0), &empty)
    } else {
        View::new(&old.prog, opid, &ol)
    };
    let added_proc = opid < 0;

    let mut nodes: BTreeMap<String, NodeMark> = BTreeMap::new();
    for x in n.nodes() {
        let k = n.key(x).to_string();
        match o.by_key.get(&k) {
            None => {
                nodes.insert(
                    k,
                    NodeMark {
                        mark: "added",
                        was: vec![],
                    },
                );
            }
            Some(&y) => {
                let (nc, oc) = (n.content(x), o.content(y));
                let mut was = vec![];
                for key in ["type", "label", "sublabel", "sig", "interface", "branch"] {
                    let a = nc.iter().find(|f| &*f.key == key).map(|f| f.value.clone());
                    let b = oc.iter().find(|f| &*f.key == key).map(|f| f.value.clone());
                    if a != b {
                        was.push((key.to_string(), b.unwrap_or(Json::Null)));
                    }
                }
                if !was.is_empty() {
                    nodes.insert(
                        k,
                        NodeMark {
                            mark: "modified",
                            was,
                        },
                    );
                }
            }
        }
    }

    // Edges: added, changed (what they carry), or removed.
    let mut edges: BTreeMap<String, (&'static str, Vec<(String, Json)>)> = BTreeMap::new();
    let mut removed: Vec<&PlacedEdge> = vec![];
    let mut near: BTreeSet<String> = BTreeSet::new();
    let mut paired_old: HashSet<String> = HashSet::new();
    let modify = |nodes: &mut BTreeMap<String, NodeMark>, k: &str, what: &str, v: Json| {
        let m = nodes.entry(k.to_string()).or_insert(NodeMark {
            mark: "modified",
            was: vec![],
        });
        if m.mark == "modified" {
            match m.was.iter_mut().find(|(w, _)| w == what) {
                Some((_, Json::Arr(xs))) => {
                    let mut xs = xs.to_vec();
                    xs.push(v);
                    m.was.retain(|(w, _)| w != what);
                    m.was.push((what.to_string(), arr(xs)));
                }
                _ => m.was.push((what.to_string(), arr(vec![v]))),
            }
        }
    };
    for x in n.nodes() {
        let ne = n.out(x);
        let oe = o
            .by_key
            .get(n.key(x))
            .map(|&y| o.out(y))
            .unwrap_or_default();
        let pairs = pair(&n, &ne, &o, &oe);
        for (i, e) in ne.iter().enumerate() {
            match pairs[i] {
                None => {
                    edges.insert(e.id.clone(), ("added", vec![]));
                }
                Some(j) => {
                    let was = oe[j];
                    paired_old.insert(was.id.clone());
                    let mut changes = vec![];
                    if was.e.label != e.e.label {
                        changes.push(("label".to_string(), jstr(&label_of(&was.e))));
                        modify(&mut nodes, n.key(x), "arms", jstr(&label_of(&was.e)));
                    }
                    if was.e.args != e.e.args {
                        changes.push(("args".to_string(), jstr(&was.e.args)));
                        let from = o.label(was.src);
                        modify(
                            &mut nodes,
                            n.key(e.e.target),
                            "args",
                            obj(vec![("from", jstr(&from)), ("args", jstr(&was.e.args))]),
                        );
                    }
                    if !changes.is_empty() {
                        edges.insert(e.id.clone(), ("changed", changes));
                    }
                }
            }
        }
    }
    for e in o.edges.iter() {
        if !paired_old.contains(&e.id) {
            removed.push(e);
        }
    }

    // Tombstones: each removed node on the surviving node nearest where it
    // was (up its old edges first, then down them), and each removed edge
    // between surviving nodes on its source.
    let gone: Vec<i64> = o
        .nodes()
        .into_iter()
        .filter(|&y| !n.has(o.key(y)))
        .collect();
    let entry = n
        .nodes()
        .first()
        .map(|&x| n.key(x).to_string())
        .unwrap_or_default();
    let anchor_of = |y: i64| -> String {
        for up in [true, false] {
            let mut seen = HashSet::from([y]);
            let mut queue = VecDeque::from([y]);
            while let Some(z) = queue.pop_front() {
                let next: Vec<i64> = if up {
                    o.edges
                        .iter()
                        .filter(|e| e.e.target == z)
                        .map(|e| e.src)
                        .collect()
                } else {
                    o.edges
                        .iter()
                        .filter(|e| e.src == z)
                        .map(|e| e.e.target)
                        .collect()
                };
                for w in next {
                    if n.has(o.key(w)) {
                        return o.key(w).to_string();
                    }
                    if seen.insert(w) {
                        queue.push_back(w);
                    }
                }
            }
        }
        entry.clone()
    };
    let mut stones: BTreeMap<String, (Vec<Json>, Vec<Json>)> = BTreeMap::new();
    for &y in &gone {
        stones
            .entry(anchor_of(y))
            .or_default()
            .0
            .push(removed_node(&o, y));
    }
    let mut dashed = vec![];
    for e in &removed {
        let (s, t) = (o.key(e.src), o.key(e.e.target));
        if n.has(s) && n.has(t) {
            dashed.push(removed_edge(&o, e));
            stones
                .entry(s.to_string())
                .or_default()
                .1
                .push(removed_edge(&o, e));
            near.insert(s.to_string());
            near.insert(t.to_string());
        }
    }

    // For each regions, by their openers.
    let (nr, or) = (n.regions(), o.regions());
    let mut regions: BTreeMap<String, (&'static str, Json)> = BTreeMap::new();
    for (k, (members, sink)) in nr.iter() {
        match or.get(k) {
            None if !added_proc => {
                regions.insert(k.clone(), ("added", Json::Null));
            }
            Some((om, os)) if om != members || os != sink => {
                regions.insert(
                    k.clone(),
                    (
                        "changed",
                        obj(vec![("nodes", strs(om)), ("sink", jstr(os))]),
                    ),
                );
            }
            _ => {}
        }
    }
    for (k, (om, os)) in or.iter() {
        if !nr.contains_key(k) {
            regions.insert(
                k.clone(),
                (
                    "removed",
                    obj(vec![("nodes", strs(om)), ("sink", jstr(os))]),
                ),
            );
        }
    }
    for k in regions.keys() {
        if n.has(k) {
            near.insert(k.clone());
        }
    }

    // Next to a change: the ends of added and changed edges, and tombstones'
    // anchors, unless they're marked themselves.
    for e in n.edges.iter() {
        if edges.contains_key(&e.id) {
            near.insert(n.key(e.src).to_string());
            near.insert(n.key(e.e.target).to_string());
        }
    }
    near.extend(stones.keys().cloned());
    near.retain(|k| !nodes.contains_key(k));

    let empty_marks = nodes.is_empty()
        && edges.is_empty()
        && dashed.is_empty()
        && stones.is_empty()
        && regions.is_empty();
    if empty_marks {
        return Ok(proc_marks("unchanged", Json::Null));
    }
    let status = if added_proc { "added" } else { "changed" };

    // The change list, in the order of the grid: marked nodes, edges between
    // nodes that aren't new, tombstones and regions, each where its node is.
    let at_key = |k: &str| n.by_key.get(k).map_or((i64::MAX, 0), |&x| n.at(x));
    let mut changes: Vec<((i64, i64), u8, Json)> = vec![];
    if added_proc {
        changes.push((
            (0, 0),
            0,
            obj(vec![
                ("kind", jstr("proc")),
                ("mark", jstr("added")),
                ("id", jstr(&entry)),
                (
                    "text",
                    jstr(&format!("+ {}", qual(&new.prog.nodes[npid as usize]))),
                ),
            ]),
        ));
    } else {
        for (k, m) in nodes.iter() {
            let label = n.by_key.get(k).map(|&x| n.label(x)).unwrap_or_default();
            let sign = if m.mark == "added" { "+" } else { "~" };
            changes.push((
                at_key(k),
                0,
                obj(vec![
                    ("kind", jstr("node")),
                    ("mark", jstr(m.mark)),
                    ("id", jstr(k)),
                    ("text", jstr(&format!("{sign} {label}"))),
                ]),
            ));
        }
        for e in n.edges.iter() {
            let Some((mark, _)) = edges.get(&e.id) else {
                continue;
            };
            // A changed edge is listed as the node it modifies; an added one,
            // only between nodes that aren't new themselves.
            let (s, t) = (n.key(e.src), n.key(e.e.target));
            if *mark != "added"
                || nodes.get(s).is_some_and(|m| m.mark == "added")
                || nodes.get(t).is_some_and(|m| m.mark == "added")
            {
                continue;
            }
            let sign = if *mark == "added" { "+" } else { "~" };
            let text = format!("{sign} edge {} → {}", n.label(e.src), n.label(e.e.target));
            changes.push((
                n.at(e.src),
                1,
                obj(vec![
                    ("kind", jstr("edge")),
                    ("mark", jstr(mark)),
                    ("id", jstr(&e.id)),
                    ("node", jstr(s)),
                    ("text", jstr(&text)),
                ]),
            ));
        }
        for (k, (mark, _)) in regions.iter() {
            let sign = match *mark {
                "added" => "+",
                "removed" => "−",
                _ => "~",
            };
            let label = n
                .by_key
                .get(k)
                .map(|&x| n.label(x))
                .unwrap_or_else(|| k.clone());
            changes.push((
                at_key(k),
                2,
                obj(vec![
                    ("kind", jstr("region")),
                    ("mark", jstr(mark)),
                    ("id", jstr(k)),
                    ("text", jstr(&format!("{sign} for each from {label}"))),
                ]),
            ));
        }
    }
    let mut tombs = vec![];
    for (anchor, (ns, es)) in stones.iter() {
        let mut parts = vec![];
        if !ns.is_empty() {
            parts.push(format!("−{}", plural(ns.len(), "node", "nodes")));
        }
        match es.len() {
            0 => {}
            1 => parts.push(format!("−edge to {}", get_str(&es[0], "toLabel"))),
            k => parts.push(format!("−{k} edges")),
        }
        let text = parts.join(", ");
        tombs.push(obj(vec![
            ("anchor", jstr(anchor)),
            ("text", jstr(&text)),
            ("nodes", arr(ns.clone())),
            ("edges", arr(es.clone())),
        ]));
        changes.push((
            at_key(anchor),
            3,
            obj(vec![
                ("kind", jstr("tombstone")),
                ("mark", jstr("removed")),
                ("id", jstr(anchor)),
                ("text", jstr(&text)),
            ]),
        ));
    }
    changes.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));

    let node_json = |m: &NodeMark| {
        let mut fs = vec![("mark", jstr(m.mark))];
        if !m.was.is_empty() {
            fs.push((
                "was",
                Json::Obj(m.was.iter().map(|(k, v)| field(k, v.clone())).collect()),
            ));
        }
        obj(fs)
    };
    let marks = obj(vec![
        ("status", jstr(status)),
        (
            "nodes",
            Json::Obj(nodes.iter().map(|(k, m)| field(k, node_json(m))).collect()),
        ),
        (
            "edges",
            Json::Obj(
                edges
                    .iter()
                    .map(|(k, (m, was))| {
                        let mut fs = vec![("mark", jstr(m))];
                        if !was.is_empty() {
                            fs.push((
                                "was",
                                Json::Obj(was.iter().map(|(k, v)| field(k, v.clone())).collect()),
                            ));
                        }
                        field(k, obj(fs))
                    })
                    .collect(),
            ),
        ),
        ("near", strs(near.iter())),
        ("removed", arr(dashed)),
        ("tombstones", arr(tombs)),
        (
            "regions",
            Json::Obj(
                regions
                    .iter()
                    .map(|(k, (m, was))| {
                        let mut fs = vec![("mark", jstr(m))];
                        if *was != Json::Null {
                            fs.push(("was", was.clone()));
                        }
                        field(k, obj(fs))
                    })
                    .collect(),
            ),
        ),
        ("changes", arr(changes.into_iter().map(|c| c.2).collect())),
    ]);
    Ok(proc_marks(status, marks))
}

// ---- Putting a diff together ----

/// The calls an edge makes, its switch's arms' and spawn's included.
fn calls(e: &SEdge) -> Vec<i64> {
    fn arms(xs: &[SArm], out: &mut Vec<i64>) {
        for a in xs {
            match &a.body {
                SBody::Call(c) => out.push(c.target),
                SBody::Switch(s) => arms(s, out),
            }
        }
    }
    let mut out = vec![];
    match e {
        SEdge::Call(c) | SEdge::Collect(c) => out.push(c.target),
        SEdge::Match(xs) => arms(xs, &mut out),
        SEdge::ForEach(f) => out.push(f.call.target),
        SEdge::Spawn(s) => {
            out.extend(s.branches.iter().map(|b| b.call.target));
            out.push(s.join.target);
        }
    }
    out
}

/// The nodes a proc's diagram shows: the sources and targets of its graph's
/// edges, by qualified name; an instance's as what it instances.
fn shown(prog: &Program, pid: usize) -> BTreeSet<String> {
    let NodeKind::Proc(p) = &prog.nodes[pid].kind else {
        return BTreeSet::new();
    };
    let mut out = BTreeSet::new();
    for (src, e) in p.graph.edges.iter() {
        for n in std::iter::once(*src).chain(calls(e)) {
            let n = match prog.nodes[n as usize].kind {
                NodeKind::Alias(b) => b,
                _ => n,
            };
            out.insert(qual(&prog.nodes[n as usize]));
        }
    }
    out
}

/// One change outside the graphs, with its text diff.
fn outside(
    kind: &str,
    name: &str,
    mark: &str,
    diff: Vec<String>,
    extra: Vec<(&str, Json)>,
) -> Json {
    let mut fs = vec![
        ("kind", jstr(kind)),
        ("name", jstr(name)),
        ("mark", jstr(mark)),
        ("text", strs(diff)),
    ];
    fs.extend(extra);
    obj(fs)
}

fn mark_of(old: Option<&String>, new: Option<&String>) -> &'static str {
    match (old, new) {
        (None, Some(_)) => "added",
        (Some(_), None) => "removed",
        _ => "changed",
    }
}

fn sign(mark: &str) -> &'static str {
    match mark {
        "added" => "+",
        "removed" => "−",
        _ => "~",
    }
}

/// Where a proc is declared, on the side that has it, for ordering: its
/// file and offset.
fn proc_at(old: &DiffSide, new: &DiffSide, name: &str) -> (u8, i64, i64) {
    for (i, side) in [new, old].iter().enumerate() {
        let p = find_proc(&side.prog, name);
        if p >= 0 {
            let s = &side.prog.nodes[p as usize].span;
            return (i as u8, s.file, s.at);
        }
    }
    (2, 0, 0)
}

/// Puts a diff together from its procs' marks: the changes outside the
/// graphs, the badges they put on procs, counts and the change list.
pub fn assemble(old: DiffSide, new: DiffSide, procs: List<JsonField>) -> Result<Json, String> {
    let side = |s: &DiffSide| {
        let mut fs = vec![("checks", Json::Bool(s.checks))];
        if !s.checks {
            fs.push(("error", Json::Str(s.error.clone())));
        }
        obj(fs)
    };
    let mut out: Vec<Json> = vec![];
    let mut procs: BTreeMap<String, Json> = procs
        .iter()
        .map(|f| (f.key.to_string(), f.value.clone()))
        .collect();

    if !old.checks || !new.checks {
        // Only the files can be compared.
        let files = |s: &DiffSide| -> BTreeMap<String, String> {
            s.paths
                .iter()
                .zip(s.srcs.iter())
                .map(|(p, t)| (p.to_string(), t.to_string()))
                .collect()
        };
        let (of, nf) = (files(&old), files(&new));
        let names: BTreeSet<&String> = of.keys().chain(nf.keys()).collect();
        for p in names {
            let (a, b) = (of.get(p), nf.get(p));
            if a != b {
                let d = unified(a.map_or("", |s| s), b.map_or("", |s| s), 3);
                out.push(outside("file", p, mark_of(a, b), d, vec![]));
            }
        }
    } else {
        // Typedefs, interfaces and top-level funcs, by name, as text.
        for (kind, kw) in [
            ("type", "type"),
            ("interface", "interface"),
            ("func", "func"),
        ] {
            let (od, nd) = (top_decls(&old.srcs, kw), top_decls(&new.srcs, kw));
            let names: BTreeSet<&String> = od.keys().chain(nd.keys()).collect();
            for name in names {
                let (a, b) = (od.get(name), nd.get(name));
                if a != b {
                    let d = unified(a.map_or("", |s| s), b.map_or("", |s| s), 3);
                    out.push(outside(kind, name, mark_of(a, b), d, vec![]));
                }
            }
        }
        // Implementations: each function a func names, in its file on each
        // side.
        let leaf = |s: &DiffSide, path: &str| {
            s.leaves
                .get(&Str::from(path))
                .map(|t| t.to_string())
                .unwrap_or_default()
        };
        let mut by_impl: BTreeMap<(String, String), (String, Option<String>, Option<String>)> =
            BTreeMap::new();
        for (which, s) in [(0, &old), (1, &new)] {
            // Each file's functions, found once.
            let mut starts: HashMap<String, HashMap<String, usize>> = HashMap::new();
            for (q, path, function, go) in impls(s) {
                let src = s.leaves.get(&Str::from(path.as_str())).map_or("", |t| &**t);
                let at = starts
                    .entry(path.clone())
                    .or_insert_with(|| function_starts(src, go))
                    .get(&function)
                    .copied();
                let text = at.and_then(|at| function_text(src, at, go));
                let e = by_impl
                    .entry((path.clone(), function.clone()))
                    .or_insert((q, None, None));
                if which == 0 { e.1 = text } else { e.2 = text }
            }
        }
        let mut touched: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut covered: HashSet<String> = HashSet::new();
        for ((path, function), (q, a, b)) in by_impl.iter() {
            if a != b {
                covered.insert(path.clone());
                let d = unified(a.as_deref().unwrap_or(""), b.as_deref().unwrap_or(""), 3);
                let name = format!("{path}:{function}");
                out.push(outside(
                    "impl",
                    &name,
                    mark_of(a.as_ref(), b.as_ref()),
                    d,
                    vec![("func", jstr(q))],
                ));
                if a.is_some() && b.is_some() {
                    touched.entry(q.clone()).or_default().push(name);
                }
            }
        }
        // An implementation file that changed outside the functions funcs
        // name.
        for p in native_files(&old).union(&native_files(&new)) {
            let (a, b) = (leaf(&old, p), leaf(&new, p));
            if a != b && !covered.contains(p) {
                out.push(outside(
                    "leaf",
                    p,
                    if a.is_empty() {
                        "added"
                    } else if b.is_empty() {
                        "removed"
                    } else {
                        "changed"
                    },
                    unified(&a, &b, 3),
                    vec![],
                ));
            }
        }
        // Badges: a proc whose diagram shows a func whose implementation
        // changed.
        for (i, n) in new.prog.nodes.iter().enumerate() {
            if !matches!(n.kind, NodeKind::Proc(_)) {
                continue;
            }
            let funcs: Vec<(String, Vec<String>)> = shown(&new.prog, i)
                .into_iter()
                .filter_map(|q| touched.get(&q).map(|v| (q, v.clone())))
                .collect();
            if funcs.is_empty() {
                continue;
            }
            let name = qual(n);
            if procs
                .get(&name)
                .is_some_and(|m| get_str(m, "status") == "added")
            {
                continue;
            }
            let badges = arr(funcs
                .iter()
                .map(|(q, imps)| {
                    obj(vec![
                        ("id", jstr(q)),
                        ("kind", jstr("impl")),
                        (
                            "text",
                            jstr(&format!(
                                "~ implementation of {}",
                                q.rsplit('.').next().unwrap_or(q)
                            )),
                        ),
                        ("impls", strs(imps)),
                    ])
                })
                .collect());
            let entry = procs.remove(&name).unwrap_or_else(|| {
                obj(vec![("status", jstr("touched")), ("changes", arr(vec![]))])
            });
            let mut changes = get_arr(&entry, "changes");
            for (q, _) in &funcs {
                changes.push(obj(vec![
                    ("kind", jstr("badge")),
                    ("mark", jstr("changed")),
                    ("id", jstr(q)),
                    (
                        "text",
                        jstr(&format!(
                            "~ implementation of {}",
                            q.rsplit('.').next().unwrap_or(q)
                        )),
                    ),
                ]));
            }
            procs.insert(
                name,
                with(with(entry, "badges", badges), "changes", arr(changes)),
            );
        }
        // A proc that doesn't check, or was removed: as text, outside.
        for (name, m) in procs.iter() {
            let status = get_str(m, "status");
            if status == "unchecked" || status == "removed" {
                let text: Vec<String> = get_arr(m, "text")
                    .iter()
                    .map(|j| match j {
                        Json::Str(s) => s.to_string(),
                        _ => String::new(),
                    })
                    .collect();
                let mut extra = vec![("proc", jstr(name))];
                if let Some(e) = get(m, "errors") {
                    extra.push(("errors", e.clone()));
                }
                out.push(outside("proc", name, status, text, extra));
            }
        }
    }

    // The change list: each proc's, in the order they're declared, then the
    // changes outside the graphs.
    let mut order: Vec<&String> = procs.keys().collect();
    order.sort_by_key(|n| (proc_at(&old, &new, n), n.to_string()));
    let mut list = vec![];
    for name in order {
        let m = &procs[name];
        let status = get_str(m, "status");
        if status == "unchecked" || status == "removed" {
            continue;
        }
        for c in get_arr(m, "changes") {
            list.push(with(c, "proc", jstr(name)));
        }
    }
    for (i, o) in out.iter().enumerate() {
        let text = format!(
            "{} {} {}",
            sign(get_str(o, "mark")),
            get_str(o, "kind"),
            get_str(o, "name")
        );
        let mut fs = vec![
            ("kind", jstr("outside")),
            ("mark", jstr(get_str(o, "mark"))),
            ("outside", Json::Num(i as i64)),
            ("text", jstr(&text)),
        ];
        if let Some(p) = get(o, "proc") {
            fs.push(("proc", p.clone()));
        }
        list.push(obj(fs));
    }

    // Counts.
    let mut pc: BTreeMap<&str, i64> = BTreeMap::new();
    let (mut na, mut nm, mut nr, mut ea, mut er) = (0, 0, 0, 0, 0);
    for m in procs.values() {
        *pc.entry(match get_str(m, "status") {
            "added" => "added",
            "removed" => "removed",
            "unchecked" => "unchecked",
            "touched" => "touched",
            _ => "changed",
        })
        .or_default() += 1;
        if get_str(m, "status") != "changed" {
            continue;
        }
        for f in get_fields(m, "nodes") {
            if get_str(&f.value, "mark") == "added" {
                na += 1
            } else {
                nm += 1
            }
        }
        for f in get_fields(m, "edges") {
            if get_str(&f.value, "mark") == "added" {
                ea += 1
            }
        }
        for t in get_arr(m, "tombstones") {
            nr += get_arr(&t, "nodes").len() as i64;
            er += get_arr(&t, "edges").len() as i64;
        }
    }
    let counts = obj(vec![
        (
            "procs",
            Json::Obj(pc.iter().map(|(k, v)| field(k, Json::Num(*v))).collect()),
        ),
        (
            "nodes",
            obj(vec![
                ("added", Json::Num(na)),
                ("modified", Json::Num(nm)),
                ("removed", Json::Num(nr)),
            ]),
        ),
        (
            "edges",
            obj(vec![("added", Json::Num(ea)), ("removed", Json::Num(er))]),
        ),
        ("outside", Json::Num(out.len() as i64)),
    ]);

    Ok(obj(vec![
        ("old", side(&old)),
        ("new", side(&new)),
        ("counts", counts),
        (
            "procs",
            Json::Obj(procs.into_iter().map(|(k, v)| field(&k, v)).collect()),
        ),
        ("outside", arr(out)),
        ("changes", arr(list)),
    ]))
}
