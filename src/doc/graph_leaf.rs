//! Pure parts of procs' graphs as text (graph.sys).

use crate::vcc::types::*;

fn s(x: &str) -> Str {
    x.into()
}

/// The procs named (nested ones as P.Q), in the order given, or every proc
/// for none; an error naming one there isn't.
pub fn procs_named(nodes: List<NodeDecl>, names: List<Str>) -> Result<ResIntList, String> {
    let procs: Vec<(i64, String)> = nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| matches!(n.kind, NodeKind::Proc(_)))
        .map(|(i, n)| (i as i64, qual(n)))
        .collect();
    if names.is_empty() {
        return Ok(ResIntList::Ok(procs.iter().map(|(i, _)| *i).collect()));
    }
    let mut out = vec![];
    for name in names.iter() {
        match procs.iter().find(|(_, q)| **q == **name) {
            Some((i, _)) => out.push(*i),
            None => {
                return Ok(ResIntList::Err(Diag {
                    msg: format!("no proc named {name}").into(),
                    span: Span {
                        at: 0,
                        end: 0,
                        file: 0,
                    },
                }));
            }
        }
    }
    Ok(ResIntList::Ok(out.into()))
}

fn qual(n: &NodeDecl) -> String {
    let parts: Vec<&str> = n.qual.iter().map(|q| &**q).collect();
    parts.join(".")
}

/// A proc's signature and where it's declared: `proc P(a: int): T  // f.sys:3`.
pub fn proc_header(
    nodes: List<NodeDecl>,
    pid: i64,
    paths: List<Str>,
    srcs: List<Str>,
) -> Result<Str, String> {
    let n = &nodes[pid as usize];
    let sig = super::doc_leaf::signature(&nodes, pid).unwrap_or_default();
    let file = n.span.file as usize;
    let text = srcs.get(file).cloned().unwrap_or_default();
    let line = text
        .get(..n.span.at.max(0) as usize)
        .map_or(0, |t| t.matches('\n').count())
        + 1;
    let path = paths.get(file).cloned().unwrap_or_default();
    Ok(format!("proc {}{sig}  // {path}:{line}", qual(n)).into())
}

fn field<'a>(j: &'a Json, key: &str) -> Option<&'a Json> {
    match j {
        Json::Obj(fs) => fs.iter().find(|f| &*f.key == key).map(|f| &f.value),
        _ => None,
    }
}

fn text<'a>(j: &'a Json, key: &str) -> &'a str {
    match field(j, key) {
        Some(Json::Str(x)) => x,
        _ => "",
    }
}

fn items<'a>(j: &'a Json, key: &str) -> &'a [Json] {
    match field(j, key) {
        Some(Json::Arr(xs)) => xs,
        _ => &[],
    }
}

fn num(j: Option<&Json>) -> i64 {
    match j {
        Some(Json::Num(n)) => *n,
        _ => 0,
    }
}

/// A proc's grid (GridJson) as text under its header: its nodes that aren't
/// ids or its signature node, each with its signature and what implements
/// it, or what it instances; then its edges, one per call an edge can end in,
/// in the diagram's order: `A -> B(x = this)`, `A [when] -> B(..)` for a
/// switch's arms, `for each`, `collect each`, `spawn`, `detach` and `join`
/// before the arrow for those, and `// loop` after a back edge.
pub fn graph_text(header: Str, grid: Json) -> Result<Str, String> {
    let rows: Vec<&[Json]> = items(&grid, "rows")
        .iter()
        .map(|r| items(r, "nodes"))
        .collect();
    let at = |e: &Json, key: &str| {
        let xs = items(e, key);
        (num(xs.first()), num(xs.get(1)))
    };
    let base = |n: &Json| text(n, "sublabel").strip_prefix("instance of ").map(s);
    let mut out = vec![header.to_string()];
    let mut nodes = vec![];
    for n in rows.iter().flat_map(|r| r.iter()) {
        let (label, sig) = (text(n, "label"), text(n, "sig"));
        if sig.is_empty() {
            continue;
        }
        let kind = if num(field(n, "type")) == 1 {
            "proc"
        } else {
            "func"
        };
        nodes.push(match (base(n), text(n, "sublabel")) {
            (Some(b), _) => format!("  {label} = {b}{sig}"),
            (None, "") => format!("  {kind} {label}{sig}"),
            (None, imps) => format!("  {kind} {label}{sig}  // {}", imps.replace(" · ", ", ")),
        });
    }
    if !nodes.is_empty() {
        out.push("nodes:".into());
        out.append(&mut nodes);
    }
    out.push("edges:".into());
    for e in items(&grid, "edges") {
        let ((sr, sc), (tr, tc)) = (at(e, "source"), at(e, "target"));
        let (Some(from), Some(to)) = (
            rows.get(sr as usize).and_then(|r| r.get(sc as usize)),
            rows.get(tr as usize).and_then(|r| r.get(tc as usize)),
        ) else {
            continue;
        };
        let how = match num(field(e, "type")) {
            1 => format!(" [{}]", text(e, "label")),
            2 => format!(" for each {}", text(e, "valueType")),
            4 => " collect each".into(),
            5 if text(to, "branch") == "detached" => " detach".into(),
            5 => " spawn".into(),
            6 | 7 => " join".into(),
            _ => String::new(),
        };
        let (label, args) = (text(to, "label"), text(e, "args"));
        let call = if let Some(b) = base(to) {
            format!("{b}({args}) as {label}")
        } else if label != "id" && text(to, "sublabel") == "id" {
            format!("id({args}) as {label}")
        } else {
            format!("{label}({args})")
        };
        let back = if tr <= sr { "  // loop" } else { "" };
        out.push(format!("  {}{how} -> {call}{back}", text(from, "label")));
    }
    Ok(out.join("\n").into())
}

/// The items of xs after the first.
pub fn tail(xs: List<Str>) -> Result<List<Str>, String> {
    Ok(xs.iter().skip(1).cloned().collect())
}

/// The native types the graphs mention, a line each before them: `type Queue =
/// go: "queue.go:chan int"`; the graphs alone if they mention none.
pub fn with_native_types(types: List<TypeDef>, graphs: List<Str>) -> Result<List<Str>, String> {
    let words: std::collections::HashSet<&str> = graphs
        .iter()
        .flat_map(|g| g.split(|c: char| !c.is_alphanumeric() && c != '_'))
        .collect();
    let mut lines = vec![];
    for t in types.iter() {
        if !t.imps.is_empty() && words.contains(&*t.name) {
            lines.push(format!(
                "type {} = {}",
                t.name,
                super::doc_leaf::show_def(t.clone())?
            ));
        }
    }
    if lines.is_empty() {
        return Ok(graphs);
    }
    let first: List<Str> = vec![Str::from(lines.join("\n"))].into();
    Ok(first.concat(&graphs))
}
