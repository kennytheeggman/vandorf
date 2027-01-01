//! Leaves for where a diff's changes outside the graphs are (diff.sys): the
//! file and line the IDE opens for each.

use super::diff_leaf::{find_proc, function_head, function_starts, line_ops};
use crate::vcc::types::*;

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

fn field(key: &str, value: Json) -> JsonField {
    JsonField {
        key: key.into(),
        value,
    }
}

/// The 0-based line of byte `at` of src.
fn line_of(src: &str, at: usize) -> usize {
    let b = src.as_bytes();
    b[..at.min(b.len())].iter().filter(|c| **c == b'\n').count()
}

/// The first line that changed in a text diff (the `text` of a change), as
/// a 0-based line of the new text; where lines were only removed, the line
/// now after them.
fn first_change(o: &Json) -> usize {
    let Some(Json::Arr(lines)) = get(o, "text") else {
        return 0;
    };
    let mut at = 0;
    for l in lines.iter() {
        let Json::Str(l) = l else { continue };
        if l.starts_with("@@") {
            // `@@ -a,b +c,d @@`: c, 1-based.
            let c = l.split('+').nth(1).and_then(|r| r.split(',').next());
            at = c
                .and_then(|c| c.parse::<usize>().ok())
                .map_or(0, |c| c.saturating_sub(1));
        } else if l.starts_with(' ') {
            at += 1;
        } else {
            break;
        }
    }
    at
}

/// Where a side declares name with keyword kw at the start of a line: its
/// file's path, that file's text and the line.
fn declared<'a>(side: &'a DiffSide, kw: &str, name: &str) -> Option<(&'a str, &'a str, usize)> {
    if kw == "proc" {
        // Nested ones too, by where they are in the program; one whose
        // declaration doesn't check isn't in it.
        let p = find_proc(&side.prog, name);
        if p >= 0 {
            let span = &side.prog.nodes[p as usize].span;
            let f = span.file as usize;
            let (path, src) = (side.paths.get(f)?, side.srcs.get(f)?);
            return Some((path, src, line_of(src, span.at.max(0) as usize)));
        }
    }
    for (path, src) in side.paths.iter().zip(side.srcs.iter()) {
        let line = src.lines().position(|l| {
            l.strip_prefix(kw)
                .filter(|r| r.starts_with([' ', '\t']))
                .and_then(|r| r.trim_start().strip_prefix(name))
                .is_some_and(|r| !r.starts_with(|c: char| c.is_alphanumeric() || c == '_'))
        });
        if let Some(line) = line {
            return Some((path, src, line));
        }
    }
    None
}

/// The line of new that line of old is at, or would be if it's gone.
fn carried(old: &str, new: &str, line: usize) -> usize {
    let (a, b): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    line_ops(&a, &b)
        .iter()
        .find(|o| o.0 != '+' && o.1 == line)
        .map_or(0, |o| o.2)
}

/// The path and line one change outside the graphs is at, on the new side.
fn place(o: &Json, old: &DiffSide, new: &DiffSide) -> Option<(String, usize)> {
    let (kind, name) = (get_str(o, "kind"), get_str(o, "name"));
    let new_src = |path: &str| {
        let at = new.paths.iter().position(|p| &**p == path)?;
        new.srcs.get(at).map(|s| &**s)
    };
    let new_leaf = |path: &str| {
        let text = new.leaves.get(&Str::from(path)).map(|t| &**t);
        text.filter(|t| !t.is_empty())
    };
    let (path, text, line) = match kind {
        "file" => (name, new_src(name)?, first_change(o)),
        "leaf" => (name, new_leaf(name)?, first_change(o)),
        "impl" => {
            let (path, function) = name.rsplit_once(':')?;
            let text = new_leaf(path)?;
            let go = super::diff_leaf::impls(new)
                .into_iter()
                .chain(super::diff_leaf::impls(old))
                .find(|(_, p, f, _)| p == path && f == function)
                .is_some_and(|(.., go)| go);
            let line = match function_starts(text, go).get(function) {
                Some(at) => line_of(text, function_head(text, *at)) + first_change(o),
                None => {
                    let was = old.leaves.get(&Str::from(path))?;
                    let at = *function_starts(was, go).get(function)?;
                    carried(was, text, line_of(was, at))
                }
            };
            (path, text, line)
        }
        _ => match declared(new, kind, name) {
            Some(found) => found,
            None => {
                let (path, was, line) = declared(old, kind, name)?;
                let text = new_src(path)?;
                (path, text, carried(was, text, line))
            }
        },
    };
    let last = text.lines().count().saturating_sub(1);
    Some((path.to_string(), line.min(last)))
}

/// Adds to each of a diff's changes outside the graphs where to see it, as
/// at: { path, line }: the file on the new side, relative to the project, and
/// the line, 0-based. A type, interface, func or proc is at its declaration;
/// a file or an implementation at its first line that changed; one that's
/// gone, where it was. A change in a file that's gone has no at.
pub fn placed(diff: Json, old: DiffSide, new: DiffSide) -> Result<Json, String> {
    let Json::Obj(fields) = &diff else {
        return Ok(diff);
    };
    let with_at = |o: &Json| match (o, place(o, &old, &new)) {
        (Json::Obj(fs), Some((path, line))) => {
            let mut fs = fs.to_vec();
            let at = vec![
                field("path", Json::Str(path.as_str().into())),
                field("line", Json::Num(line as i64)),
            ];
            fs.push(field("at", Json::Obj(at.into())));
            Json::Obj(fs.into())
        }
        _ => o.clone(),
    };
    let fields: Vec<JsonField> = fields
        .iter()
        .map(|f| match &f.value {
            Json::Arr(xs) if &*f.key == "outside" => {
                field("outside", Json::Arr(xs.iter().map(with_at).collect()))
            }
            _ => f.clone(),
        })
        .collect();
    Ok(Json::Obj(fields.into()))
}
