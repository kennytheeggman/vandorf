//! A diff as marks on the diagram (../src/doc/diff.sys): each pair of
//! programs in tests/corpus/diff, `<case>.old.sys.txt` against
//! `<case>.new.sys.txt` (with `<case>.<side>.leaf.rs.txt` as the file
//! `leaf.rs`, where there is one), its marks against a golden file; that
//! every mark is keyed to an id the new side's document has; and every
//! corpus program and the demo against itself, which must diff to nothing.

mod common;

use std::collections::BTreeSet;
use std::path::Path;
use vcc::vcc::types as v;

fn files(paths: &[&str], srcs: &[&str], leaves: &[(&str, &str)]) -> v::DiffSourcesSOld {
    v::DiffSourcesSOld {
        paths: paths.iter().map(|p| v::Str::from(*p)).collect(),
        srcs: srcs.iter().map(|s| v::Str::from(*s)).collect(),
        leaves: leaves.iter().map(|(p, t)| (v::Str::from(*p), v::Str::from(*t))).collect(),
    }
}

/// Diffs two sides: the new side's document and the diff.
fn diff(old: v::DiffSourcesSOld, new: v::DiffSourcesSOld) -> (v::Json, v::Json) {
    let out = vcc::vcc::run_diff_sources(v::DiffSourcesS { old, new }).unwrap();
    (field(&out, "document").clone(), field(&out, "diff").clone())
}

/// A JSON value, two spaces a level, an object's fields in their order.
fn pretty(j: &v::Json) -> String {
    fn esc(s: &str) -> String {
        let mut o = String::from("\"");
        for c in s.chars() {
            match c {
                '"' => o.push_str("\\\""),
                '\\' => o.push_str("\\\\"),
                '\n' => o.push_str("\\n"),
                '\t' => o.push_str("\\t"),
                c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
                c => o.push(c),
            }
        }
        o.push('"');
        o
    }
    fn go(j: &v::Json, ind: usize, o: &mut String) {
        let pad = |n: usize| "  ".repeat(n);
        match j {
            v::Json::Null => o.push_str("null"),
            v::Json::Bool(b) => o.push_str(&b.to_string()),
            v::Json::Num(n) => o.push_str(&n.to_string()),
            v::Json::Str(s) => o.push_str(&esc(s)),
            v::Json::Arr(xs) if xs.is_empty() => o.push_str("[]"),
            v::Json::Obj(fs) if fs.is_empty() => o.push_str("{}"),
            v::Json::Arr(xs) => {
                o.push_str("[\n");
                for (i, x) in xs.iter().enumerate() {
                    o.push_str(&pad(ind + 1));
                    go(x, ind + 1, o);
                    o.push_str(if i + 1 < xs.len() { ",\n" } else { "\n" });
                }
                o.push_str(&pad(ind));
                o.push(']');
            }
            v::Json::Obj(fs) => {
                o.push_str("{\n");
                for (i, f) in fs.iter().enumerate() {
                    o.push_str(&pad(ind + 1));
                    o.push_str(&esc(&f.key));
                    o.push_str(": ");
                    go(&f.value, ind + 1, o);
                    o.push_str(if i + 1 < fs.len() { ",\n" } else { "\n" });
                }
                o.push_str(&pad(ind));
                o.push('}');
            }
        }
    }
    let mut o = String::new();
    go(j, 0, &mut o);
    o
}

fn field<'a>(j: &'a v::Json, key: &str) -> &'a v::Json {
    match j {
        v::Json::Obj(fs) => &fs.iter().find(|f| &*f.key == key).unwrap_or_else(|| panic!("no {key} in {j:?}")).value,
        _ => panic!("not an object: {j:?}"),
    }
}

fn fields(j: &v::Json) -> Vec<v::JsonField> {
    match j {
        v::Json::Obj(fs) => fs.to_vec(),
        _ => vec![],
    }
}

fn items(j: &v::Json) -> Vec<v::Json> {
    match j {
        v::Json::Arr(xs) => xs.to_vec(),
        _ => vec![],
    }
}

fn text(j: &v::Json) -> String {
    match j {
        v::Json::Str(s) => s.to_string(),
        _ => panic!("not a string: {j:?}"),
    }
}

/// The pairs in tests/corpus/diff, by case name, in name order: each side's
/// program and leaf file, if it has one.
fn pairs() -> Vec<(String, [(String, Option<String>); 2])> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/corpus/diff");
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.unwrap().file_name().to_str()?.strip_suffix(".old.sys.txt").map(String::from))
        .collect();
    names.sort();
    names
        .into_iter()
        .map(|n| {
            let read = |which: &str| {
                let src = std::fs::read_to_string(dir.join(format!("{n}.{which}.sys.txt"))).unwrap();
                let leaf = std::fs::read_to_string(dir.join(format!("{n}.{which}.leaf.rs.txt"))).ok();
                (src, leaf)
            };
            (n.clone(), [read("old"), read("new")])
        })
        .collect()
}

fn side(path: &str, s: &(String, Option<String>)) -> v::DiffSourcesSOld {
    let leaves: Vec<(&str, &str)> = s.1.iter().map(|t| ("leaf.rs", t.as_str())).collect();
    files(&[path], &[&s.0], &leaves)
}

#[test]
fn diffs_pairs() {
    let pairs = pairs();
    assert!(pairs.len() >= 15, "{}", pairs.len());
    for (name, [old, new]) in pairs {
        let path = format!("{name}.sys");
        let (_, d) = diff(side(&path, &old), side(&path, &new));
        common::check("diff", &name, &format!("{}\n", pretty(&d)));
    }
}

/// The ids in a grid: its nodes' and its edges'.
fn grid_ids(grid: &v::Json) -> (BTreeSet<String>, BTreeSet<String>) {
    let mut nodes = BTreeSet::new();
    for row in items(field(grid, "rows")) {
        for n in items(field(&row, "nodes")) {
            nodes.insert(text(field(&n, "id")));
        }
    }
    let edges = items(field(grid, "edges")).iter().map(|e| text(field(e, "id"))).collect();
    (nodes, edges)
}

/// Every mark is keyed to something the new side's document draws: marked
/// and nearby nodes, tombstones' anchors, removed edges' ends and regions'
/// openers to its nodes, marked edges to its edges, and the change list's
/// entries to one of those.
#[test]
fn marks_are_keyed_to_the_document() {
    for (name, [old, new]) in pairs() {
        let path = format!("{name}.sys");
        let (doc, d) = diff(side(&path, &old), side(&path, &new));
        if doc == v::Json::Null {
            continue;
        }
        for p in fields(field(&d, "procs")) {
            let status = text(field(&p.value, "status"));
            if status == "removed" || status == "unchecked" {
                continue;
            }
            let grid = field(field(&doc, "grids"), &p.key);
            let (nodes, edges) = grid_ids(grid);
            let has = |id: &str, what: &str| assert!(nodes.contains(id), "{name}: {}: {what} {id} isn't a node of {:?}", p.key, nodes);
            if status == "touched" {
                for b in items(field(&p.value, "badges")) {
                    has(&text(field(&b, "id")), "badge");
                }
                continue;
            }
            for n in fields(field(&p.value, "nodes")) {
                has(&n.key, "marked node");
            }
            for n in items(field(&p.value, "near")) {
                has(&text(&n), "nearby node");
            }
            for e in fields(field(&p.value, "edges")) {
                assert!(edges.contains(&*e.key), "{name}: {}: marked edge {} isn't an edge of {:?}", p.key, e.key, edges);
            }
            for t in items(field(&p.value, "tombstones")) {
                has(&text(field(&t, "anchor")), "tombstone anchor");
            }
            for e in items(field(&p.value, "removed")) {
                has(&text(field(&e, "from")), "removed edge's source");
                has(&text(field(&e, "to")), "removed edge's target");
            }
            for r in fields(field(&p.value, "regions")) {
                if text(field(&r.value, "mark")) != "removed" || nodes.contains(&*r.key) {
                    has(&r.key, "region opener");
                }
            }
            for c in items(field(&p.value, "changes")) {
                let id = text(field(&c, "id"));
                assert!(nodes.contains(&id) || edges.contains(&id), "{name}: {}: change {id} is neither a node nor an edge", p.key);
            }
        }
    }
}

/// Nothing changed: no procs, nothing outside, no changes.
fn assert_empty(what: &str, d: &v::Json) {
    for key in ["procs", "outside", "changes"] {
        let j = field(d, key);
        assert!(fields(j).is_empty() && items(j).is_empty(), "{what}: {key} isn't empty:\n{}", pretty(d));
    }
}

#[test]
fn a_program_against_itself_is_unchanged() {
    let mut n = 0;
    for (name, src) in common::corpus() {
        if common::analyze(&[&src]).is_err() {
            continue;
        }
        let path = format!("{name}.sys");
        let (_, d) = diff(files(&[&path], &[&src], &[]), files(&[&path], &[&src], &[]));
        assert_empty(&name, &d);
        n += 1;
    }
    assert!(n > 15, "{n}");
}

#[test]
fn the_demo_against_itself_is_unchanged() {
    let srcs = common::project_sources("examples/demo");
    let srcs: Vec<&str> = srcs.iter().map(|s| s.as_str()).collect();
    let paths: Vec<String> = (0..srcs.len()).map(|i| format!("f{i}.sys")).collect();
    let paths: Vec<&str> = paths.iter().map(|s| s.as_str()).collect();
    let (doc, d) = diff(files(&paths, &srcs, &[]), files(&paths, &srcs, &[]));
    assert!(doc != v::Json::Null);
    assert_empty("examples/demo", &d);
}
