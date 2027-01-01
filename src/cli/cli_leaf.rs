//! Leaves for vcc's command line (the .sys files here): the manifest, paths, and
//! the Rust main file.

use crate::vcc::types::*;
use std::path::{Component, Path, PathBuf};

fn s(x: &str) -> Str {
    x.into()
}

fn opt(v: Option<&toml::Value>) -> MaybeStr {
    v.and_then(|v| v.as_str())
        .map_or(MaybeStr::None, |x| MaybeStr::Some(s(x)))
}

/// Reads vandorf.toml as src/project.rs does: the project's name and sources,
/// its [go] and [rust] targets, its bins and its servers, with defaults
/// filled in; an error naming what's wrong otherwise.
pub fn parse_manifest(text: Str) -> Result<ResManifest, String> {
    let fail = |e: String| {
        Ok(ResManifest::Err(Diag {
            msg: e.into(),
            span: Span {
                at: 0,
                end: 0,
                file: 0,
            },
        }))
    };
    let t: toml::Table = match text.parse() {
        Ok(t) => t,
        Err(e) => return fail(e.to_string()),
    };
    // Refuse what the reference refuses, rather than ignore it.
    if let Err(e) = check_table(&t, MANIFEST) {
        return fail(e);
    }
    let Some(project) = t.get("project").and_then(|p| p.as_table()) else {
        return fail("missing field `project`".into());
    };
    let Some(name) = project.get("name").and_then(|n| n.as_str()) else {
        return fail("missing field `name`".into());
    };
    let sources: Vec<Str> = match project.get("sources").and_then(|v| v.as_array()) {
        Some(a) => a.iter().filter_map(|x| x.as_str()).map(s).collect(),
        None => vec![s(".")],
    };
    // A target's commands: post and test.
    let cmds = |t: &toml::Table, k: &str| -> List<Str> {
        t.get(k)
            .and_then(|a| a.as_array())
            .map(|a| a.iter().filter_map(|x| x.as_str()).map(s).collect())
            .unwrap_or_default()
    };
    let rust = match t.get("rust").and_then(|r| r.as_table()) {
        Some(r) => match r.get("out").and_then(|o| o.as_str()) {
            Some(out) => MaybeRust::Some(RustTarget {
                out: s(out),
                module_dir: opt(r.get("module_dir")),
                post: cmds(r, "post"),
                test: cmds(r, "test"),
            }),
            None => return fail("[rust]: missing field `out`".into()),
        },
        None => MaybeRust::None,
    };
    let go = match t.get("go").and_then(|g| g.as_table()) {
        Some(g) => match g.get("out").and_then(|o| o.as_str()) {
            Some(out) => MaybeGo::Some(GoTarget {
                out: s(out),
                package: opt(g.get("package")),
                module: opt(g.get("module")),
                types_dir: opt(g.get("types_dir")),
                post: cmds(g, "post"),
                test: cmds(g, "test"),
            }),
            None => return fail("[go]: missing field `out`".into()),
        },
        None => MaybeGo::None,
    };
    let mut http = vec![];
    if let Some(h) = t.get("http").and_then(|h| h.as_table()) {
        for (n, v) in h {
            let Some(v) = v.as_table() else { continue };
            let Some(addr) = v.get("addr").and_then(|a| a.as_str()) else {
                return fail(format!("[http.{n}]: missing field `addr`"));
            };
            let strs = |t: &toml::Table| -> Map<Str, Str> {
                t.iter()
                    .filter_map(|(k, v)| v.as_str().map(|v| (s(k), s(v))))
                    .collect()
            };
            let table = |k: &str| {
                v.get(k)
                    .and_then(|x| x.as_table())
                    .map(strs)
                    .unwrap_or_default()
            };
            http.push((
                s(n),
                ServerDecl {
                    addr: s(addr),
                    setup: opt(v.get("setup")),
                    cli: opt(v.get("cli")),
                    routes: table("routes"),
                    raw: table("raw"),
                    statics: table("static"),
                    go: opt(v.get("go")),
                    rust: opt(v.get("rust")),
                },
            ));
        }
    }
    let mut bins = vec![];
    if let Some(b) = t.get("bin").and_then(|b| b.as_table()) {
        for (n, v) in b {
            let Some(v) = v.as_table() else { continue };
            bins.push((
                s(n),
                Bin {
                    entry: v.get("entry").and_then(|e| e.as_str()).map_or(s("Main"), s),
                    go: opt(v.get("go")),
                    rust: opt(v.get("rust")),
                },
            ));
        }
    }
    Ok(ResManifest::Ok(Manifest {
        name: s(name),
        sources: sources.into(),
        rust,
        has_go: t.contains_key("go"),
        go,
        bins: bins.into_iter().collect(),
        http: http.into_iter().collect(),
    }))
}

fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            c => out.push(c),
        }
    }
    out
}

fn slash(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

/// Joins a and b into one path, resolving `.` and `..` lexically; b may be
/// absolute, and then wins.
pub fn join(a: Str, b: Str) -> Result<Str, String> {
    Ok(slash(&normalize(&Path::new(&*a).join(&*b))).into())
}

pub fn parent(p: Str) -> Result<Str, String> {
    Ok(Path::new(&*p).parent().map_or(s(""), |d| slash(d).into()))
}

/// Makes target relative to the directory from, with `..` where it's outside
/// it; both absolute and normalized.
pub fn relative(target: Str, from: Str) -> Result<Str, String> {
    let (t, f): (Vec<_>, Vec<_>) = (
        Path::new(&*target).components().collect(),
        Path::new(&*from).components().collect(),
    );
    let common = t.iter().zip(&f).take_while(|(a, b)| a == b).count();
    let mut out = PathBuf::new();
    for _ in common..f.len() {
        out.push("..");
    }
    for c in &t[common..] {
        out.push(c);
    }
    Ok(slash(&out).into())
}

pub fn sort_dedup(xs: List<Str>) -> Result<List<Str>, String> {
    let mut v: Vec<Str> = xs.to_vec();
    v.sort();
    v.dedup();
    Ok(v.into())
}

pub fn starts_with(text: Str, prefix: Str) -> Result<bool, String> {
    Ok(text.starts_with(&*prefix))
}

/// Rebases the paths each func and native type names from the .sys file naming
/// them onto `out`, the output directory (dirs[file id] is that file's directory),
/// so generated code can reach them.
pub fn rebase_impls(prog: Program, dirs: List<Str>, out: Str) -> Result<Program, String> {
    let rebase = |imps: &List<ImplRef>| -> List<ImplRef> {
        imps.iter()
            .map(|i| {
                let mut i = i.clone();
                let full = normalize(&Path::new(&*dirs[i.span.file as usize]).join(&*i.file));
                i.file = relative(slash(&full).into(), out.clone()).unwrap();
                i
            })
            .collect()
    };
    let mut prog = prog;
    prog.types = prog
        .types
        .iter()
        .map(|t| TypeDef {
            imps: rebase(&t.imps),
            ..t.clone()
        })
        .collect();
    let nodes: Vec<NodeDecl> = prog
        .nodes
        .iter()
        .map(|n| {
            let mut n = n.clone();
            if let NodeKind::Func(f) = &n.kind {
                let mut f = f.clone();
                f.imps = rebase(&f.imps);
                n.kind = NodeKind::Func(f);
            }
            n
        })
        .collect();
    prog.nodes = nodes.into();
    Ok(prog)
}

/// Finds the library crate's name in a Cargo.toml: `name = "..."` in [lib],
/// else in [package], with `-` as `_`; "" if the crate has no library.
pub fn cargo_lib_name(toml: Str, has_lib_rs: bool) -> Result<Str, String> {
    let mut section = "";
    let (mut lib, mut package) = (None, None);
    for l in toml.lines().map(str::trim) {
        if l.starts_with('[') {
            section = l;
        } else if let Some(v) = l
            .strip_prefix("name")
            .map(str::trim_start)
            .and_then(|v| v.strip_prefix('='))
        {
            let v = Some(v.trim().trim_matches('"').replace('-', "_"));
            match section {
                "[lib]" => lib = v,
                "[package]" => package = v,
                _ => {}
            }
        }
    }
    let has_lib = has_lib_rs || toml.lines().any(|l| l.trim() == "[lib]");
    Ok(if has_lib {
        lib.or(package).unwrap_or_default().into()
    } else {
        s("")
    })
}

/// The path segments from root down to dir.
pub fn rel_segs(root: Str, dir: Str) -> Result<List<Str>, String> {
    Ok(Path::new(&*dir)
        .strip_prefix(&*root)
        .map(|r| {
            r.components()
                .map(|c| Str::from(c.as_os_str().to_string_lossy().as_ref()))
                .collect()
        })
        .unwrap_or_default())
}

pub fn unwrap_m(r: ResManifest) -> Result<Manifest, String> {
    match r {
        ResManifest::Ok(m) => Ok(m),
        ResManifest::Err(e) => Err(e.msg.to_string()),
    }
}

pub fn unwrap_paths(r: ResStringList) -> Result<List<Str>, String> {
    match r {
        ResStringList::Ok(p) => Ok(p),
        ResStringList::Err(e) => Err(e.msg.to_string()),
    }
}

pub fn rel_all(paths: List<Str>, root: Str) -> Result<List<Str>, String> {
    Ok(paths
        .iter()
        .map(|p| {
            Path::new(&**p)
                .strip_prefix(&*root)
                .map_or(p.clone(), |r| slash(r).into())
        })
        .collect())
}

pub fn unwrap_p(r: ResProject) -> Result<Project, String> {
    match r {
        ResProject::Ok(p) => Ok(p),
        ResProject::Err(e) => Err(e.msg.to_string()),
    }
}

pub fn unwrap_r(r: MaybeRust) -> Result<RustTarget, String> {
    match r {
        MaybeRust::Some(t) => Ok(t),
        MaybeRust::None => Err("no [rust]".into()),
    }
}

pub fn out_dir(c: Checked) -> Result<Str, String> {
    let r = unwrap_r(c.project.manifest.rust)?;
    join(c.project.root, r.out)
}

pub fn out_paths(files: List<OutFile>) -> Result<List<Str>, String> {
    Ok(files.iter().map(|f| f.path.clone()).collect())
}

pub fn dirs(root: Str, paths: List<Str>) -> Result<List<Str>, String> {
    paths
        .iter()
        .map(|p| parent(join(root.clone(), p.clone())?))
        .collect::<Result<Vec<_>, _>>()
        .map(List::from)
}

/// Rebases the program's implementation paths onto [rust]'s out, from the
/// .sys files naming them.
pub fn rebased(c: Checked) -> Result<Program, String> {
    let d = dirs(c.project.root.clone(), c.project.paths.clone())?;
    rebase_impls(c.prog.clone(), d, out_dir(c)?)
}

/// Works out where the Rust output sits in its crate: [rust]'s module_dir, or
/// else out relative to the crate's src/.
pub fn module_dir(target: RustTarget, out: Str, croot: Str) -> Result<MaybeStr, String> {
    if let MaybeStr::Some(d) = target.module_dir {
        return Ok(MaybeStr::Some(d));
    }
    if croot.is_empty() {
        return Ok(MaybeStr::None);
    }
    let segs = rel_segs(croot, out)?;
    Ok(match segs.split_first() {
        Some((src, rest)) if &**src == "src" => MaybeStr::Some(
            rest.iter()
                .map(|s| &**s)
                .collect::<Vec<_>>()
                .join("/")
                .into(),
        ),
        _ => MaybeStr::None,
    })
}

pub fn bin_names(bins: Map<Str, Bin>, only: Str) -> Result<List<Str>, String> {
    if only.is_empty() {
        return Ok(bins.keys().cloned().collect());
    }
    if bins.contains_key(&only) {
        return Ok(vec![only].into());
    }
    let known: Vec<&str> = bins.keys().map(|k| &**k).collect();
    Err(format!(
        "vandorf.toml: no [bin.{only}]; bins: {}",
        if known.is_empty() {
            "none".into()
        } else {
            known.join(", ")
        }
    ))
}

pub fn bin_path(b: Bin, name: Str) -> Result<Str, String> {
    Ok(match b.rust {
        MaybeStr::Some(p) => p,
        MaybeStr::None => format!("bin/{name}.rs").into(),
    })
}

/// Fails with the errors, without the first's `error: ` (the executable
/// prints it).
pub fn refuse_report(msg: Str) -> Result<bool, String> {
    Err(msg.strip_prefix("error: ").unwrap_or(&msg).to_string())
}

pub fn refuse(msg: Str) -> Result<bool, String> {
    Err(msg.to_string())
}

pub fn pad(s: Str, n: i64) -> Result<Str, String> {
    Ok(format!("{s:<width$}", width = n as usize).into())
}

pub fn fail_files(msg: Str) -> Result<List<OutFile>, String> {
    Err(msg.to_string())
}

pub fn no_specs(_n: i64) -> Result<ResServerSpecList, String> {
    Ok(ResServerSpecList::Ok(List::default()))
}

pub fn unwrap_specs(r: ResServerSpecList) -> Result<List<ServerSpec>, String> {
    match r {
        ResServerSpecList::Ok(x) => Ok(x),
        ResServerSpecList::Err(e) => Err(e.msg.to_string()),
    }
}

pub fn unwrap_routes(r: ResRouteList) -> Result<List<Route>, String> {
    match r {
        ResRouteList::Ok(x) => Ok(x),
        ResRouteList::Err(e) => Err(e.msg.to_string()),
    }
}

pub fn http_file(out: Str, text: Str) -> Result<List<OutFile>, String> {
    Ok(if text.is_empty() {
        List::default()
    } else {
        vec![OutFile {
            path: join(out, "http.rs".into())?,
            text,
            kind: "code".into(),
        }]
        .into()
    })
}

pub fn setup_name(d: ServerDecl) -> Result<Str, String> {
    Ok(match d.setup {
        MaybeStr::Some(p) => p,
        MaybeStr::None => "".into(),
    })
}

pub fn cli_name(d: ServerDecl) -> Result<Str, String> {
    Ok(match d.cli {
        MaybeStr::Some(p) => p,
        MaybeStr::None => "".into(),
    })
}

pub fn server_path(d: ServerDecl, name: Str) -> Result<Str, String> {
    Ok(match d.rust {
        MaybeStr::Some(p) => p,
        MaybeStr::None => format!("bin/{name}.rs").into(),
    })
}

/// Finds the directory of a file under the crate's src/ (path, relative to
/// src/): src/ is found by going up from out once per segment of module_dir.
pub fn file_dir(out: Str, module_dir: MaybeStr, path: Str) -> Result<Str, String> {
    let up = match &module_dir {
        MaybeStr::Some(d) => d.split('/').filter(|x| !x.is_empty()).count(),
        MaybeStr::None => 0,
    };
    let mut src = normalize(Path::new(&*out));
    for _ in 0..up {
        src.pop();
    }
    let full = normalize(&src.join(&*path));
    Ok(slash(full.parent().unwrap_or(&src)).into())
}

/// Splits "POST /api/calc" into a route's method and path, with the proc it
/// runs; none if it isn't a method and a path.
pub fn split_route(route: Str, proc: Str) -> Result<List<Route>, String> {
    let Some((m, p)) = route.split_once(' ').map(|(m, p)| (m.trim(), p.trim())) else {
        return Ok(List::default());
    };
    if m.is_empty() || !m.chars().all(|c| c.is_ascii_uppercase()) || !p.starts_with('/') {
        return Ok(List::default());
    }
    Ok(vec![Route {
        method: m.into(),
        path: p.into(),
        proc,
    }]
    .into())
}

pub fn debug_quote(s: Str) -> Result<Str, String> {
    Ok(format!("{:?}", &*s).into())
}

pub fn content_type(file: Str) -> Result<Str, String> {
    let ext = Path::new(&*file)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("");
    Ok(match ext {
        "html" | "htm" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        _ => "text/plain; charset=utf-8",
    }
    .into())
}

// ---- Checking a manifest, as strictly as the reference's serde types ----

type Fields = &'static [(&'static str, Kind, bool)];

/// What a manifest field holds; tables are named as the reference's
/// structs, for messages.
#[derive(Clone, Copy)]
enum Kind {
    Str,
    Strs,
    /// A table of strings.
    StrMap,
    /// A table of these fields.
    Table(&'static str, Fields),
    /// A table whose values are tables of these fields.
    Tables(&'static str, Fields),
}

const BIN: Fields = &[
    ("entry", Kind::Str, false),
    ("go", Kind::Str, false),
    ("rust", Kind::Str, false),
];
const SERVER: Fields = &[
    ("addr", Kind::Str, true),
    ("setup", Kind::Str, false),
    ("cli", Kind::Str, false),
    ("routes", Kind::StrMap, false),
    ("raw", Kind::StrMap, false),
    ("static", Kind::StrMap, false),
    ("go", Kind::Str, false),
    ("rust", Kind::Str, false),
];
const META: Fields = &[("name", Kind::Str, true), ("sources", Kind::Strs, false)];
const GO: Fields = &[
    ("out", Kind::Str, true),
    ("package", Kind::Str, false),
    ("module", Kind::Str, false),
    ("types_dir", Kind::Str, false),
    ("post", Kind::Strs, false),
    ("test", Kind::Strs, false),
];
const RUST: Fields = &[
    ("out", Kind::Str, true),
    ("module_dir", Kind::Str, false),
    ("post", Kind::Strs, false),
    ("test", Kind::Strs, false),
];
const MANIFEST: Fields = &[
    ("project", Kind::Table("Meta", META), true),
    ("go", Kind::Table("GoTarget", GO), false),
    ("rust", Kind::Table("RustTarget", RUST), false),
    ("bin", Kind::Tables("Bin", BIN), false),
    ("http", Kind::Tables("Server", SERVER), false),
];

/// serde's description of a value it didn't expect.
fn unexpected(v: &toml::Value) -> String {
    match v {
        toml::Value::String(s) => format!("string {s:?}"),
        toml::Value::Integer(i) => format!("integer `{i}`"),
        toml::Value::Float(f) => format!("floating point `{f}`"),
        toml::Value::Boolean(b) => format!("boolean `{b}`"),
        toml::Value::Datetime(_) | toml::Value::Table(_) => "map".into(),
        toml::Value::Array(_) => "sequence".into(),
    }
}

fn check_value(v: &toml::Value, kind: Kind) -> Result<(), String> {
    let invalid = |what: &str| Err(format!("invalid type: {}, expected {what}", unexpected(v)));
    match (kind, v) {
        (Kind::Str, toml::Value::String(_)) => Ok(()),
        (Kind::Str, _) => invalid("a string"),
        (Kind::Strs, toml::Value::Array(xs)) => {
            xs.iter().try_for_each(|x| check_value(x, Kind::Str))
        }
        (Kind::Strs, _) => invalid("a sequence"),
        (Kind::StrMap, toml::Value::Table(t)) => {
            t.values().try_for_each(|x| check_value(x, Kind::Str))
        }
        (Kind::Tables(name, fields), toml::Value::Table(t)) => t
            .values()
            .try_for_each(|x| check_value(x, Kind::Table(name, fields))),
        (Kind::StrMap | Kind::Tables(..), _) => invalid("a map"),
        (Kind::Table(_, fields), toml::Value::Table(t)) => check_table(t, fields),
        (Kind::Table(name, _), _) => invalid(&format!("struct {name}")),
    }
}

fn check_table(t: &toml::Table, fields: Fields) -> Result<(), String> {
    for (key, v) in t {
        let Some((_, kind, _)) = fields.iter().find(|f| f.0 == key) else {
            let names: Vec<String> = fields.iter().map(|f| format!("`{}`", f.0)).collect();
            let expected = match names.len() {
                1 => format!("expected {}", names[0]),
                2 => format!("expected {} or {}", names[0], names[1]),
                _ => format!("expected one of {}", names.join(", ")),
            };
            return Err(format!("unknown field `{key}`, {expected}"));
        };
        check_value(v, *kind)?;
    }
    match fields.iter().find(|f| f.2 && !t.contains_key(f.0)) {
        Some((name, ..)) => Err(format!("missing field `{name}`")),
        None => Ok(()),
    }
}

/// Checks that text is a manifest the reference would load, its fields and
/// their types: why not, or "".
pub fn manifest_error(text: Str) -> Result<Str, String> {
    let t: toml::Table = match text.parse() {
        Ok(t) => t,
        Err(e) => return Ok(e.message().into()),
    };
    Ok(check_table(&t, MANIFEST).err().unwrap_or_default().into())
}

const USAGE: &str = "\
usage:
  vcc init                     # start a project here: a vandorf.toml to fill in
  vcc build [<bin>]            # libraries, and every bin or just <bin>
  vcc test                     # build, then each language's test commands
  vcc check [--json]           # check it; --json: the errors as JSON, on stdout
  vcc graph [<proc>...]        # each proc's nodes and edges (or these procs'), as text
  vcc doc                      # the visualizer document, on stdout
  vcc help language            # the guide to the language (below)

All but init and help work on the project: the nearest vandorf.toml in the
current directory or its parents (see the README for its fields). A project's
.sys files share one namespace. -C <dir>, anywhere in a command, runs it as if started in <dir>.

build generates what the manifest configures: [go] and [rust] libraries (the
types and the procs), an executable per [bin.<name>] running its entry proc
with the command-line arguments, and per [http.<name>] a server for each
language (which takes --addr to listen elsewhere). A func names its
implementation in each language by the language's table: `= go:
\"file:function\", rust: \"file:function\"`, files relative to the .sys file; a
project with one language can leave the label out. A native type names its type
in each language the same way. After generating a language,
build runs that language's `post` commands; test runs each
language's `test` commands. They run in the manifest's directory; the first
that fails fails the command.

vcc help language prints a guide to writing vandorf, for people and agents: the
workflow; the language, each rule with the error it gives; idioms; and projects,
with vandorf.toml and how to implement funcs in Rust and Go.

The IDE is the ide executable built alongside vcc: ide [--addr 127.0.0.1:8080],
on the working directory. It offers terminals only when listening on a
loopback address.";

/// Builds vcc's usage text, the commands and options, which --help prints and
/// a bad command line points at.
pub fn usage(_n: i64) -> Result<Str, String> {
    Ok(USAGE.into())
}

/// The guide to writing vandorf, for `vcc help language`.
pub fn language_guide(_n: i64) -> Result<Str, String> {
    Ok(include_str!("language_guide.md").into())
}

/// Finds the first argument after the command that starts with `-`, a flag
/// vcc doesn't know; "" if there's none.
pub fn first_flag(args: List<Str>) -> Result<Str, String> {
    Ok(args
        .iter()
        .skip(1)
        .find(|a| a.starts_with('-'))
        .cloned()
        .unwrap_or_default())
}

/// Takes the `-C <dir>`s out of argv, wherever they are, keeping them in
/// order and the rest of the command as it was; a `-C` with nothing after it
/// is an error, returned rather than failed.
pub fn split_c(argv: List<Str>) -> Result<CliOpts, String> {
    let (mut dirs, mut rest, mut err) = (vec![], vec![], String::new());
    let mut it = argv.iter();
    while let Some(a) = it.next() {
        if &**a != "-C" {
            rest.push(a.clone());
            continue;
        }
        match it.next() {
            Some(d) => dirs.push(d.clone()),
            None => err = "-C needs a value (see vcc --help)".into(),
        }
    }
    Ok(CliOpts {
        dirs: dirs.into(),
        rest: rest.into(),
        err: err.into(),
    })
}

// ---- Diagnostics, as the reference's vandorf::report::snippet ----

/// The nearest char boundary at or before `i`.
fn floor(text: &str, mut i: usize) -> usize {
    while !text.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// Renders one diagnostic: the level and message, `path:line:col`, and the
/// line with the span underlined, then the notes as `= note` lines.
pub fn snippet(
    level: Str,
    msg: Str,
    path: Str,
    text: Str,
    at: i64,
    end: i64,
    notes: List<Str>,
) -> Result<Str, String> {
    let text = &*text;
    let at = floor(text, (at.max(0) as usize).min(text.len()));
    let end = floor(text, (end.max(0) as usize).clamp(at, text.len()));
    let line_start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let line_end = text[at..].find('\n').map_or(text.len(), |i| at + i);
    let line_no = text[..at].matches('\n').count() + 1;
    let col = text[line_start..at].chars().count() + 1;
    let line = text[line_start..line_end].trim_end_matches('\r');
    // Tabs shown as four spaces; the underline follows the shown text.
    let width = |s: &str| {
        s.chars()
            .map(|c| if c == '\t' { 4 } else { 1 })
            .sum::<usize>()
    };
    let shown = line.replace('\t', "    ");
    let lead = width(&line[..(at - line_start).min(line.len())]);
    let marked = width(
        &line[(at - line_start).min(line.len())..(end.min(line_end) - line_start).min(line.len())],
    )
    .max(1);
    let pad = " ".repeat(line_no.to_string().len());
    let mut out = format!(
        "{level}: {msg}\n{pad}--> {path}:{line_no}:{col}\n{pad} |\n{line_no} | {shown}\n{pad} | {}{}",
        " ".repeat(lead),
        "^".repeat(marked)
    );
    for n in notes.iter() {
        out.push_str(&format!("\n{pad} = {n}"));
    }
    Ok(out.into())
}

/// Renders errors as snippets, each its message, path:line:col and the line
/// with the span underlined, a blank line apart; an error repeated at the
/// same span shows once.
pub fn render_errors(errors: List<Diag>, paths: List<Str>, srcs: List<Str>) -> Result<Str, String> {
    let mut out = vec![];
    let mut seen = std::collections::HashSet::new();
    for e in errors.iter() {
        if !seen.insert((e.span.file, e.span.at, e.span.end, e.msg.clone())) {
            continue;
        }
        let f = e.span.file as usize;
        let path = paths.get(f).cloned().unwrap_or_else(|| "?".into());
        let text = srcs.get(f).cloned().unwrap_or_default();
        out.push(
            snippet(
                "error".into(),
                e.msg.clone(),
                path,
                text,
                e.span.at,
                e.span.end,
                List::default(),
            )?
            .to_string(),
        );
    }
    Ok(out.join("\n\n").into())
}

/// Renders what a check had to say besides errors, as RenderErrors does them:
/// only the warnings, or with notes, those too; "" if there's nothing.
pub fn render_notices(c: Checked, notes: bool) -> Result<Str, String> {
    let mut out = vec![];
    for n in c.notices.iter().filter(|n| notes || &*n.level != "note") {
        let f = n.span.file as usize;
        let shown = snippet(
            n.level.clone(),
            n.msg.clone(),
            c.project
                .paths
                .get(f)
                .cloned()
                .unwrap_or_else(|| "?".into()),
            c.project.srcs.get(f).cloned().unwrap_or_default(),
            n.span.at,
            n.span.end,
            n.notes.clone(),
        )?;
        out.push(shown.to_string());
    }
    Ok(out.join("\n\n").into())
}

/// `vcc check --json`'s output: {"ok", "files", "procs", "errors",
/// "warnings"}, each error {"file", "line", "col", "endLine", "endCol", "at",
/// "end", "message"}: lines and columns from 1, the end just past the span, at
/// and end its byte offsets; file is "" and the rest left out when the project
/// couldn't be loaded. A warning also has its "level" ("warning" or "note")
/// and "notes", the lines under it.
pub fn check_report(c: Checking) -> Result<Json, String> {
    let num = |n: usize| Json::Num(n as i64);
    let obj = |fs: Vec<(&str, Json)>| {
        Json::Obj(
            fs.into_iter()
                .map(|(k, value)| JsonField {
                    key: k.into(),
                    value,
                })
                .collect(),
        )
    };
    let place = |text: &str, i: usize| {
        let start = text[..i].rfind('\n').map_or(0, |n| n + 1);
        (
            text[..i].matches('\n').count() + 1,
            text[start..i].chars().count() + 1,
        )
    };
    let placed = |paths: &[Str], srcs: &[Str], span: &Span, msg: &Str| {
        let text = srcs.get(span.file as usize).cloned().unwrap_or_default();
        let at = floor(&text, (span.at.max(0) as usize).min(text.len()));
        let end = floor(&text, (span.end.max(0) as usize).clamp(at, text.len()));
        let ((line, col), (end_line, end_col)) = (place(&text, at), place(&text, end));
        let file = paths.get(span.file as usize).cloned();
        vec![
            ("file", Json::Str(file.unwrap_or_default())),
            ("line", num(line)),
            ("col", num(col)),
            ("endLine", num(end_line)),
            ("endCol", num(end_col)),
            ("at", num(at)),
            ("end", num(end)),
            ("message", Json::Str(msg.clone())),
        ]
    };
    let warnings: Vec<Json> = match &c {
        Checking::Fine(c) => c
            .notices
            .iter()
            .map(|n| {
                let mut fs = placed(&c.project.paths, &c.project.srcs, &n.span, &n.msg);
                fs.push(("level", Json::Str(n.level.clone())));
                fs.push((
                    "notes",
                    Json::Arr(n.notes.iter().cloned().map(Json::Str).collect()),
                ));
                obj(fs)
            })
            .collect(),
        _ => vec![],
    };
    let (files, procs, errors) = match &c {
        Checking::Fine(c) => (
            c.project.paths.len(),
            c.prog
                .nodes
                .iter()
                .filter(|n| matches!(n.kind, NodeKind::Proc(_)))
                .count(),
            vec![],
        ),
        Checking::NotLoaded(e) => (
            0,
            0,
            vec![obj(vec![
                ("file", Json::Str("".into())),
                ("message", Json::Str(e.msg.clone())),
            ])],
        ),
        Checking::Wrong(w) => {
            let mut seen = std::collections::HashSet::new();
            let mut out = vec![];
            for e in w.errors.iter() {
                if !seen.insert((e.span.file, e.span.at, e.span.end, e.msg.clone())) {
                    continue;
                }
                out.push(obj(placed(&w.paths, &w.srcs, &e.span, &e.msg)));
            }
            (w.paths.len(), 0, out)
        }
    };
    Ok(obj(vec![
        ("ok", Json::Bool(errors.is_empty())),
        ("files", num(files)),
        ("procs", num(procs)),
        ("errors", Json::Arr(errors.into())),
        ("warnings", Json::Arr(warnings.into())),
    ]))
}

/// Fails the command with msg, dropping a rendered diagnostic's first `error:
/// `, which the executable prints itself.
pub fn fail_report(msg: Str) -> Result<(), String> {
    Err(msg.strip_prefix("error: ").unwrap_or(&msg).to_string())
}

/// Swallows a command's result: build and test print nothing when they
/// succeed.
pub fn quiet(_s: Str) -> Result<(), String> {
    Ok(())
}

/// Lists a check for each native type, then for each func implemented in
/// Rust: its file (absolute), its function, the warnings to print if the file
/// is missing or doesn't define it, and its declaration's signature and doc.
pub fn impl_checks(
    prog: Program,
    t: Table,
    module_dir: MaybeStr,
    out: Str,
    root: Str,
    paths: List<Str>,
    srcs: List<Str>,
) -> Result<List<ImplCheck>, String> {
    let md = super::gen_leaf::trim_dir(module_dir)?;
    let types_path = match md {
        MaybeStr::Some(d) => match super::gen_leaf::module_path(d)? {
            MaybeStr::Some(m) => format!("{m}::types"),
            MaybeStr::None => "types".into(),
        },
        MaybeStr::None => "types".into(),
    };
    let out_dir = normalize(Path::new(&*out));
    let mut checks = native_checks(&t, "rust", &out, &root, &paths, &srcs)?;
    for (id, n) in prog.nodes.iter().enumerate() {
        let NodeKind::Func(_) = &n.kind else { continue };
        let MaybeImpl::Some(i) = super::gen_leaf::impl_in(n.clone(), "rust".into())? else {
            continue;
        };
        let path = normalize(&out_dir.join(&*i.file));
        let shown = relative(slash(&path).into(), root.clone())?;
        let qual = super::sema_leaf::qual_name(n.clone())?;
        let sig = super::gen_leaf::rust_signature(
            prog.clone(),
            t.clone(),
            id as i64,
            i.function.clone(),
            types_path.as_str().into(),
        )?;
        let f = n.span.file as usize;
        let expected = expected_note("fn", &n.doc, &sig);
        let warn = |msg: String| -> Result<Str, String> {
            snippet(
                "warning".into(),
                msg.into(),
                paths.get(f).cloned().unwrap_or_else(|| "?".into()),
                srcs.get(f).cloned().unwrap_or_default(),
                n.span.at,
                n.span.end,
                vec![expected.as_str().into()].into(),
            )
        };
        checks.push(ImplCheck {
            path: slash(&path).into(),
            function: i.function.clone(),
            keyword: "fn".into(),
            qual: qual.clone(),
            shown: shown.clone(),
            sig: sig.clone(),
            doc: n.doc.clone(),
            decl_path: paths.get(f).cloned().unwrap_or_else(|| "?".into()),
            decl_text: srcs.get(f).cloned().unwrap_or_default(),
            at: n.span.at,
            end: n.span.end,
            missing: warn(format!(
                "{qual} is implemented in {shown}, which does not exist"
            ))?,
            undefined: warn(format!(
                "{qual} is implemented by fn {} in {shown}, which does not define it",
                i.function
            ))?,
        });
    }
    Ok(checks.into())
}

// ---- Implementations against their declarations ----

/// The note under a warning or error about an implementation: the
/// signature it must have, after the doc comment it must carry (keyword:
/// fn or func).
fn expected_note(keyword: &str, doc: &str, sig: &str) -> String {
    if doc.is_empty() {
        return format!("expected: {sig}");
    }
    let marker = if keyword == "fn" { "///" } else { "//" };
    let lines: Vec<String> = super::gen_leaf::comment_lines(marker, doc)
        .into_iter()
        .chain([sig.to_string()])
        .map(|l| format!("    {l}"))
        .collect();
    format!("expected:\n{}", lines.join("\n"))
}

/// A signature as the check compares them: each parameter's name and type,
/// and the result's types, with package or module paths dropped and only the
/// whitespace that separates words (`types::List<types::Tok>` is `List<Tok>`).
struct Sig {
    params: Vec<(String, String)>,
    ret: Vec<String>,
}

/// What names in a signature's types stand for.
struct Names {
    /// Typedef aliases, by name.
    aliases: std::collections::HashMap<String, String>,
    /// Native types by their typedef's name, as the language writes them.
    natives: std::collections::HashMap<String, String>,
    /// Whether to write out a native type wherever its name is, not only
    /// after `types` (`types.Conn`): elsewhere `Conn` can also be the user's
    /// own type.
    anywhere: bool,
}

/// Splits s at its commas outside brackets.
fn split_top(s: &str) -> Vec<String> {
    let (mut out, mut cur, mut depth) = (vec![], String::new(), 0i32);
    let mut prev = ' ';
    for c in s.chars() {
        match c {
            '(' | '[' | '{' | '<' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            // Not the arrow of `->` (or Go's `<-`).
            '>' if prev != '-' => depth -= 1,
            ',' if depth == 0 => {
                out.push(std::mem::take(&mut cur));
                prev = c;
                continue;
            }
            _ => {}
        }
        cur.push(c);
        prev = c;
    }
    if !cur.trim().is_empty() {
        out.push(cur);
    }
    out.into_iter().map(|p| p.trim().to_string()).collect()
}

/// The text after `open` up to its matching close, and the rest after it.
fn balanced(s: &str, open: char, close: char) -> Option<(&str, &str)> {
    let s = s.strip_prefix(open)?;
    let mut depth = 1;
    for (i, c) in s.char_indices() {
        if c == open {
            depth += 1;
        } else if c == close {
            depth -= 1;
            if depth == 0 {
                return Some((&s[..i], &s[i + 1..]));
            }
        }
    }
    None
}

/// A type with `r#`, paths and needless whitespace dropped, and what each
/// name stands for written out.
fn norm_ty(t: &str, names: &Names) -> String {
    let mut out = String::new();
    let cs: Vec<char> = t.chars().collect();
    let is_word = |c: char| c.is_alphanumeric() || c == '_' || c == '#';
    let (mut i, mut path) = (0, String::new());
    while i < cs.len() {
        let c = cs[i];
        if is_word(c) {
            let from = i;
            while i < cs.len() && is_word(cs[i]) {
                i += 1;
            }
            let word: String = cs[from..i].iter().collect();
            let word = word.strip_prefix("r#").unwrap_or(&word);
            let mut next = i;
            while next < cs.len() && cs[next].is_whitespace() {
                next += 1;
            }
            let at = |n: usize| cs.get(next + n).copied();
            // A path segment, `types::` or `types.`, but not Go's `...`.
            if (at(0) == Some(':') && at(1) == Some(':'))
                || (at(0) == Some('.') && at(1) != Some('.'))
            {
                i = next + if at(0) == Some(':') { 2 } else { 1 };
                path = word.to_string();
                continue;
            }
            if out.ends_with(|c: char| is_word(c)) || out.ends_with("chan<-") {
                out.push(' ');
            }
            let native = names.anywhere || path == "types";
            let shown = names
                .natives
                .get(word)
                .filter(|_| native)
                .or_else(|| names.aliases.get(word));
            out.push_str(shown.map_or(word, |s| s));
        } else {
            if !c.is_whitespace() {
                out.push(c);
            }
            i += 1;
        }
        path.clear();
    }
    out
}

/// Where `fn name` (keyword `fn`) or `func Name` (`func`) is defined in src:
/// the byte offset of the line it's on, and the text from the name on.
fn find_def<'a>(src: &'a str, keyword: &str, name: &str) -> Option<(usize, &'a str)> {
    let pat = format!("{keyword} {name}");
    let mut from = 0;
    while let Some(i) = src[from..].find(&pat) {
        let at = from + i;
        let rest = &src[at + pat.len()..];
        let before = src[..at].chars().last();
        let line = src[..at].rfind('\n').map_or(0, |n| n + 1);
        let lead = src[line..at].trim();
        // At the start of a declaration: `fn` after `pub`, `pub(crate)` or
        // nothing; `func` at the start of its line.
        let starts = match keyword {
            "fn" => {
                lead.is_empty() || lead == "pub" || lead.starts_with("pub(") || lead == "pub const"
            }
            _ => lead.is_empty(),
        };
        if starts && before.is_none_or(|c| c.is_whitespace()) && rest.starts_with(['(', '<', '[']) {
            return Some((line, rest));
        }
        from = at + pat.len();
    }
    None
}

/// The doc comment above the line at `line`: its `marker` lines (`///` or
/// `//`), without the marker and one space, above any attributes.
fn doc_above(src: &str, line: usize, marker: &str) -> String {
    let mut lines: Vec<String> = vec![];
    for l in src[..line].lines().rev() {
        let t = l.trim();
        if marker == "///" && t.starts_with("#[") {
            continue;
        }
        let Some(rest) = t.strip_prefix(marker) else {
            break;
        };
        if marker == "///" && rest.starts_with('/') {
            break;
        }
        // Go's directives (//go:generate, //line) are no one's doc.
        if marker == "//"
            && (rest.starts_with("go:") || rest.starts_with("line ") || rest.starts_with('/'))
        {
            break;
        }
        lines.push(
            rest.strip_prefix(' ')
                .unwrap_or(rest)
                .trim_end()
                .to_string(),
        );
    }
    lines.reverse();
    lines.join("\n")
}

/// A Rust signature, from `(params) -> Result<T, E>` (after the name).
fn rust_sig(rest: &str, names: &Names) -> Option<Sig> {
    let mut rest = rest;
    if rest.starts_with('<') {
        rest = balanced(rest, '<', '>')?.1.trim_start();
    }
    let (ps, after) = balanced(rest, '(', ')')?;
    let mut params = vec![];
    for p in split_top(ps) {
        let (name, ty) = p.split_once(':')?;
        let name = name.trim().trim_start_matches("mut ").trim();
        params.push((
            name.trim_start_matches("r#").to_string(),
            norm_ty(ty, names),
        ));
    }
    let after = after.trim_start();
    let ret = match after.strip_prefix("->") {
        Some(r) => {
            let end = r.find(['{', ';']).unwrap_or(r.len());
            let r = r[..end].split(" where").next().unwrap_or("").trim();
            norm_ty(r, names)
        }
        None => "()".to_string(),
    };
    // Result<T, E>: T is what's compared.
    let ret = match ret
        .strip_prefix("Result<")
        .and_then(|r| r.strip_suffix('>'))
    {
        Some(inner) => split_top(inner).first().cloned().unwrap_or_default(),
        None => format!("!{ret}"),
    };
    Some(Sig {
        params,
        ret: vec![ret],
    })
}

/// A Go signature, from `(ctx context.Context, params) (T, error)`.
fn go_sig(rest: &str, names: &Names) -> Option<Sig> {
    let mut rest = rest;
    if rest.starts_with('[') {
        rest = balanced(rest, '[', ']')?.1;
    }
    let (ps, after) = balanced(rest, '(', ')')?;
    let after = after.trim_start();
    let ret = match balanced(after, '(', ')') {
        Some((r, _)) => r,
        None => after[..after.find('{').unwrap_or(after.len())].trim(),
    };
    Some(Sig {
        params: go_fields(ps, names),
        ret: go_fields(ret, names).into_iter().map(|(_, t)| t).collect(),
    })
}

/// A Go list of parameters or results: each one's name ("_" if they have
/// none) and type. `a, b int` names two of one type.
fn go_fields(list: &str, names: &Names) -> Vec<(String, String)> {
    let parts = split_top(list);
    // A name comes before a space, and so do words of a type (`chan int`).
    let field = |p: &str| -> Option<(String, String)> {
        let (name, ty) = p.split_once(char::is_whitespace)?;
        let word = name.chars().all(|c| c.is_alphanumeric() || c == '_');
        (word && !["chan", "func", "map", "struct", "interface"].contains(&name))
            .then(|| (name.to_string(), ty.trim().to_string()))
    };
    // They all have names or none has, and the last says a type either way.
    if !parts.last().is_some_and(|p| field(p).is_some()) {
        return parts
            .iter()
            .map(|p| ("_".to_string(), norm_ty(p, names)))
            .collect();
    }
    let mut out: Vec<(String, String)> = vec![];
    let mut ty = String::new();
    for p in parts.iter().rev() {
        let name = match field(p) {
            Some((name, t)) => {
                ty = norm_ty(&t, names);
                name
            }
            None => p.clone(),
        };
        out.push((name, ty.clone()));
    }
    out.reverse();
    out
}

/// An implementation's signature as written, on one line: from its name
/// to its body.
fn written_sig(rest: &str) -> String {
    let end = rest.find('{').unwrap_or(rest.len());
    rest[..end]
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace("( ", "(")
        .replace(", )", ")")
        .replace(",)", ")")
}

/// How an implementation's signature differs from the expected one, if it
/// does. A parameter `_x` (Rust) or `_` (both) may stand for any name.
fn sig_diff(keyword: &str, want: &Sig, got: &Sig) -> Option<String> {
    let rust = keyword == "fn";
    let show = |n: &str, t: &str| {
        if rust {
            format!("`{n}: {t}`")
        } else {
            format!("`{n} {t}`")
        }
    };
    // Go's context comes first.
    if !rust && got.params.first().map(|p| &p.1) != want.params.first().map(|p| &p.1) {
        return Some(match got.params.first() {
            Some(g) => format!(
                "its first parameter is {}, expected `ctx context.Context`",
                show(&g.0, &g.1)
            ),
            None => "it takes no parameters, expected `ctx context.Context` first".to_string(),
        });
    }
    if want.params.len() != got.params.len() {
        let count = |n: usize| format!("{n} parameter{}", if n == 1 { "" } else { "s" });
        // Go's context isn't the declaration's.
        let skip = usize::from(!rust);
        return Some(format!(
            "it takes {}, expected {}",
            count(got.params.len().saturating_sub(skip)),
            count(want.params.len().saturating_sub(skip))
        ));
    }
    for (i, (w, g)) in want.params.iter().zip(&got.params).enumerate() {
        let ctx = !rust && i == 0;
        let name_ok =
            ctx || g.0 == w.0 || g.0 == "_" || (rust && g.0.strip_prefix('_') == Some(&w.0));
        if !name_ok || g.1 != w.1 {
            let what = if ctx {
                "its first parameter".to_string()
            } else {
                format!("parameter {}", if rust { i + 1 } else { i })
            };
            return Some(format!(
                "{what} is {}, expected {}",
                show(&g.0, &g.1),
                show(&w.0, &w.1)
            ));
        }
    }
    if want.ret != got.ret {
        let r = |s: &Sig| {
            if rust {
                match s.ret[0].strip_prefix('!') {
                    Some(t) => t.to_string(),
                    None => format!("Result<{}, _>", s.ret[0]),
                }
            } else if s.ret.len() == 1 {
                s.ret[0].clone()
            } else {
                format!("({})", s.ret.join(", "))
            }
        };
        return Some(format!("it returns `{}`, expected `{}`", r(got), r(want)));
    }
    None
}

/// Compares an implementation src defines with its declaration: an error for
/// a signature that doesn't match, and one for a doc comment that doesn't.
pub fn impl_mismatches(src: Str, c: ImplCheck, t: Table) -> Result<List<Str>, String> {
    let rust = &*c.keyword == "fn";
    if &*c.keyword == "type" {
        return Ok(List::default());
    }
    let lang = if rust { "rust" } else { "go" };
    // Without aliases first, as writing them out needs the native types.
    let mut names = Names {
        aliases: Default::default(),
        natives: Default::default(),
        anywhere: false,
    };
    for n in t.natives.iter() {
        if let Some(i) = n.imps.iter().find(|i| &*i.lang == lang) {
            let own = norm_ty(&i.function, &names);
            names.natives.insert(n.name.to_string(), own);
        }
    }
    let aliases = t
        .aliases
        .iter()
        .map(|a| {
            let shown = if rust {
                super::gen_leaf::rust_render(t.clone(), a.r.clone(), "types::".into())
            } else {
                super::go_leaf::go_render(t.clone(), a.r.clone(), "types.".into())
            };
            Ok((a.name.to_string(), norm_ty(&shown?, &names)))
        })
        .collect::<Result<_, String>>()?;
    names.aliases = aliases;
    let Some((line, rest)) = find_def(&src, &c.keyword, &c.function) else {
        return Ok(List::default());
    };
    let parse = |s: &str, names: &Names| {
        if rust {
            rust_sig(s, names)
        } else {
            go_sig(s, names)
        }
    };
    let impl_name = format!("{} {} in {}", c.keyword, c.function, c.shown);
    let error = |msg: String, notes: Vec<String>| -> Result<Str, String> {
        let s = snippet(
            "error".into(),
            msg.into(),
            c.decl_path.clone(),
            c.decl_text.clone(),
            c.at,
            c.end,
            notes.iter().map(|n| Str::from(n.as_str())).collect(),
        )?;
        Ok(s)
    };
    let mut out = vec![];
    let want_rest = c
        .sig
        .split_once(&format!("{} {}", c.keyword, c.function))
        .map_or("", |(_, r)| r);
    // The implementation may write a native type as itself or by its
    // typedef's name, and the two can share a name (`*Conn`, `types.Conn`).
    // Without `types` before it, a name is taken for the user's own type,
    // or, where that doesn't match, for the typedef's.
    let want = parse(want_rest, &names);
    let as_itself = parse(rest, &names);
    names.anywhere = true;
    let by_name = parse(rest, &names);
    let got = match (&want, as_itself, by_name) {
        (Some(w), Some(a), Some(b)) => {
            let own = |i: usize| w.params.get(i).is_some_and(|w| w.1 == b.params[i].1);
            let params = a.params.iter().enumerate().map(|(i, p)| {
                if own(i) {
                    b.params[i].clone()
                } else {
                    p.clone()
                }
            });
            let ret = if w.ret == b.ret {
                b.ret.clone()
            } else {
                a.ret.clone()
            };
            Some(Sig {
                params: params.collect(),
                ret,
            })
        }
        (_, a, _) => a,
    };
    let diff = match (&want, &got) {
        (Some(w), Some(g)) => sig_diff(&c.keyword, w, g),
        (_, None) => Some("its signature can't be read".to_string()),
        (None, _) => None,
    };
    if let Some(d) = diff {
        let notes = vec![
            expected_note(&c.keyword, &c.doc, &c.sig),
            format!("found: {} {}{}", c.keyword, c.function, written_sig(rest)),
        ];
        out.push(error(
            format!(
                "{} is implemented by {impl_name}, whose signature doesn't match: {d}",
                c.qual
            ),
            notes,
        )?);
    }
    let doc = doc_above(&src, line, if rust { "///" } else { "//" });
    if doc != *c.doc {
        let marker = if rust { "///" } else { "//" };
        let msg = match (c.doc.is_empty(), doc.is_empty()) {
            (false, true) => format!("{} has a doc comment, but {impl_name} has none", c.qual),
            (true, false) => format!("{impl_name} has a doc comment, but {} has none", c.qual),
            _ => format!("the doc comments of {} and {impl_name} differ", c.qual),
        };
        let mut notes = vec![];
        if !c.doc.is_empty() {
            notes.push(format!(
                "the declaration's:\n{}",
                super::gen_leaf::comment_lines("    //", &c.doc).join("\n")
            ));
        }
        if !doc.is_empty() {
            notes.push(format!(
                "{} {}'s:\n{}",
                c.keyword,
                c.function,
                super::gen_leaf::comment_lines(&format!("    {marker}"), &doc).join("\n")
            ));
        }
        notes.push(format!(
            "they must match apart from the comment markers: write the same doc above both, or above neither"
        ));
        out.push(error(msg, notes)?);
    }
    Ok(out.into_iter().collect())
}

/// Whether src defines `fn function` (or a generic `fn function<` / `func
/// Function[T any](`), or a type; keyword is fn, func or type.
pub fn defines_fn(src: Str, function: Str, keyword: Str) -> Result<bool, String> {
    if &*keyword == "type" {
        return Ok(function.is_empty() || defines_type(&src, &function));
    }
    Ok(["(", "<", "["]
        .iter()
        .any(|open| src.contains(&format!("{keyword} {function}{open}"))))
}

/// Whether src defines a type called name, or in Rust brings one in with
/// `use`.
fn defines_type(src: &str, name: &str) -> bool {
    let words = |l: &str| -> Vec<String> {
        l.split(|c: char| !c.is_alphanumeric() && c != '_')
            .filter(|w| !w.is_empty())
            .map(String::from)
            .collect()
    };
    let (mut using, mut group) = (false, false);
    for l in src.lines() {
        let l = l.trim();
        if l.starts_with("//") {
            continue;
        }
        let ws = words(l);
        // A `use` goes on until its `;`, a Go `type (` until its `)`.
        using |= l.starts_with("pub use ") || l.starts_with("pub(crate) use ");
        if using && ws.iter().any(|w| w == name) {
            return true;
        }
        using &= !l.contains(';');
        if group && ws.first().is_some_and(|w| w == name) {
            return true;
        }
        group = (group && !l.starts_with(')')) || l.starts_with("type (");
        if ws
            .windows(2)
            .any(|w| ["struct", "enum", "union", "type"].contains(&&*w[0]) && w[1] == name)
        {
            return true;
        }
    }
    false
}

/// Lists a check for each native type: that its file, relative to out,
/// exists and defines it, or that it names one in the language lang.
fn native_checks(
    t: &Table,
    lang: &str,
    out: &str,
    root: &Str,
    paths: &[Str],
    srcs: &[Str],
) -> Result<Vec<ImplCheck>, String> {
    let out_dir = normalize(Path::new(out));
    let mut checks = vec![];
    for n in t.natives.iter() {
        let imp = n.imps.iter().find(|i| &*i.lang == lang);
        let Some(at) = imp.or(n.imps.first()) else {
            continue;
        };
        let f = at.span.file as usize;
        let name = &n.typedef;
        let warn = |msg: String, notes: Vec<Str>| -> Result<Str, String> {
            snippet(
                "warning".into(),
                msg.into(),
                paths.get(f).cloned().unwrap_or_else(|| "?".into()),
                srcs.get(f).cloned().unwrap_or_default(),
                at.span.at,
                at.span.end,
                notes.into(),
            )
        };
        let check =
            |path: Str, shown: Str, function: Str, missing: Str, undefined: Str| ImplCheck {
                path,
                function,
                keyword: "type".into(),
                missing,
                undefined,
                qual: name.clone(),
                shown,
                sig: "".into(),
                doc: "".into(),
                decl_path: "".into(),
                decl_text: "".into(),
                at: 0,
                end: 0,
            };
        let shown_lang = if lang == "go" { "Go" } else { "Rust" };
        let Some(imp) = imp else {
            // No file: the warning is that it's missing.
            let example = if lang == "go" {
                "file.go:Type"
            } else {
                "file.rs:Name"
            };
            let missing = warn(
                format!(
                    "native type {name} names no {shown_lang} type, so generated code has a placeholder for it"
                ),
                vec![format!("write the type, and add {lang}: {example:?}").into()],
            )?;
            checks.push(check("".into(), "".into(), "".into(), missing, "".into()));
            continue;
        };
        let path = normalize(&out_dir.join(&*imp.file));
        let shown = relative(slash(&path).into(), root.clone())?;
        // Go's own names in it; a built-in or library type has none.
        let types: Vec<String> = if lang == "go" {
            let own = super::go_leaf::go_own_types(&imp.function);
            if own.is_empty() {
                vec![String::new()]
            } else {
                own
            }
        } else {
            vec![imp.function.to_string()]
        };
        for ty in types {
            let missing = warn(
                format!(
                    "native type {name} is {} in {shown}, which does not exist",
                    imp.function
                ),
                vec![],
            )?;
            let undefined = warn(
                format!(
                    "native type {name} is {} in {shown}, which does not define {ty}",
                    imp.function
                ),
                vec![],
            )?;
            checks.push(check(
                slash(&path).into(),
                shown.clone(),
                ty.as_str().into(),
                missing,
                undefined,
            ));
        }
    }
    Ok(checks)
}

/// Lists the languages a manifest configures, by their tables' names, which
/// are what labels say.
pub fn langs(m: Manifest) -> Result<List<Str>, String> {
    let mut out = vec![];
    if m.has_go {
        out.push(s("go"));
    }
    if matches!(m.rust, MaybeRust::Some(_)) {
        out.push(s("rust"));
    }
    Ok(out.into())
}

pub fn has_rust(m: Manifest) -> Result<bool, String> {
    Ok(matches!(m.rust, MaybeRust::Some(_)))
}

pub fn go_tests(m: Manifest) -> Result<List<Str>, String> {
    Ok(match m.go {
        MaybeGo::Some(g) => g.test,
        MaybeGo::None => List::default(),
    })
}

pub fn rust_tests(m: Manifest) -> Result<List<Str>, String> {
    Ok(match m.rust {
        MaybeRust::Some(r) => r.test,
        MaybeRust::None => List::default(),
    })
}

pub fn unwrap_or(m: MaybeStr, d: Str) -> Result<Str, String> {
    Ok(match m {
        MaybeStr::Some(s) => s,
        MaybeStr::None => d,
    })
}

pub fn go_out_dir(root: Str, g: GoTarget) -> Result<Str, String> {
    join(root, g.out)
}

/// Rebases the program's implementation paths onto out, the Go output
/// directory, from the .sys files naming them.
pub fn rebased_to(c: Checked, out: Str) -> Result<Program, String> {
    let d = dirs(c.project.root.clone(), c.project.paths.clone())?;
    rebase_impls(c.prog.clone(), d, out)
}

/// Names the Go package: [go]'s package, or else the output directory's name,
/// made an identifier.
pub fn go_package(g: GoTarget, out: Str) -> Result<Str, String> {
    if let MaybeStr::Some(p) = g.package {
        return Ok(p);
    }
    let base = Path::new(&*out)
        .file_name()
        .map_or("generated".into(), |n| n.to_string_lossy().into_owned());
    let s: String = base
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    Ok(if s.starts_with(|c: char| c.is_ascii_digit()) {
        format!("p{s}")
    } else {
        s
    }
    .into())
}

/// Works out the Go import path of out: [go]'s module if it's set, else
/// go.mod's module path (root: go.mod's directory, "" if none) followed by
/// out's directories below root.
pub fn go_import_base(g: GoTarget, root: Str, gomod: Str, out: Str) -> Result<MaybeStr, String> {
    if let MaybeStr::Some(m) = g.module {
        return Ok(MaybeStr::Some(m));
    }
    if root.is_empty() {
        return Ok(MaybeStr::None);
    }
    let Some(module) = gomod.lines().find_map(|l| l.trim().strip_prefix("module ")) else {
        return Ok(MaybeStr::None);
    };
    let mut segs = vec![module.trim().trim_matches('"').to_string()];
    segs.extend(rel_segs(root, out)?.iter().map(|s| s.to_string()));
    Ok(MaybeStr::Some(segs.join("/").into()))
}

/// Lays out each bin's Go main package: [bin.*]'s go, by default
/// <go.out>/../cmd/<name>, relative to go.out, with the proc it runs.
pub fn go_main_specs(
    c: Checked,
    g: GoTarget,
    names: List<Str>,
) -> Result<List<GoMainSpec>, String> {
    let root = c.project.root.clone();
    let out = join(root.clone(), g.out.clone())?;
    names
        .iter()
        .map(|name| {
            let b = &c.project.manifest.bins[name];
            let dir = match &b.go {
                MaybeStr::Some(d) => d.to_string(),
                MaybeStr::None => format!("{}/../cmd/{name}", g.out),
            };
            Ok(GoMainSpec {
                name: name.clone(),
                entry: b.entry.clone(),
                path: relative(join(root.clone(), dir.into())?, out.clone())?,
            })
        })
        .collect::<Result<Vec<_>, String>>()
        .map(List::from)
}

/// Places a server's Go main package: [http.*]'s go, by default
/// <go.out>/../cmd/<name>, relative to go.out.
pub fn go_server_path(c: Checked, g: GoTarget, name: Str) -> Result<Str, String> {
    let root = c.project.root.clone();
    let out = join(root.clone(), g.out.clone())?;
    let dir = match &c.project.manifest.http[&name].go {
        MaybeStr::Some(d) => d.to_string(),
        MaybeStr::None => format!("{}/../cmd/{name}", g.out),
    };
    relative(join(root, dir.into())?, out)
}

pub fn no_go_specs(_n: i64) -> Result<ResGoServerSpecList, String> {
    Ok(ResGoServerSpecList::Ok(List::default()))
}

pub fn go_out_files(out: Str, files: List<GoFile>) -> Result<List<OutFile>, String> {
    files
        .iter()
        .map(|f| {
            Ok(OutFile {
                path: join(join(out.clone(), f.dir.clone())?, f.name.clone())?,
                text: f.text.clone(),
                kind: f.kind.clone(),
            })
        })
        .collect::<Result<Vec<_>, String>>()
        .map(List::from)
}

/// Lists a check for each func implemented in Go, as impl_checks does for
/// Rust: its file, its function (defined by `func`), and its declaration's
/// signature and doc.
#[allow(clippy::too_many_arguments)]
pub fn go_impl_checks(
    prog: Program,
    t: Table,
    g: GoTarget,
    out: Str,
    import_base: MaybeStr,
    root: Str,
    paths: List<Str>,
    srcs: List<Str>,
) -> Result<List<ImplCheck>, String> {
    let package = go_package(g.clone(), out.clone())?;
    let types_dir = unwrap_or(g.types_dir.clone(), "types".into())?;
    let setup = super::go_leaf::go_setup(package, import_base, types_dir)?;
    let out_dir = normalize(Path::new(&*out));
    let mut checks = native_checks(&t, "go", &out, &root, &paths, &srcs)?;
    for (id, n) in prog.nodes.iter().enumerate() {
        let NodeKind::Func(_) = &n.kind else { continue };
        let MaybeImpl::Some(i) = super::gen_leaf::impl_in(n.clone(), "go".into())? else {
            continue;
        };
        let path = normalize(&out_dir.join(&*i.file));
        let shown = relative(slash(&path).into(), root.clone())?;
        let qual = super::sema_leaf::qual_name(n.clone())?;
        let sig = super::go_leaf::go_signature(
            prog.clone(),
            t.clone(),
            setup.tq.clone(),
            id as i64,
            i.function.clone(),
        )?;
        let f = n.span.file as usize;
        let expected = expected_note("func", &n.doc, &sig);
        let warn = |msg: String| -> Result<Str, String> {
            snippet(
                "warning".into(),
                msg.into(),
                paths.get(f).cloned().unwrap_or_else(|| "?".into()),
                srcs.get(f).cloned().unwrap_or_default(),
                n.span.at,
                n.span.end,
                vec![expected.as_str().into()].into(),
            )
        };
        checks.push(ImplCheck {
            path: slash(&path).into(),
            function: i.function.clone(),
            keyword: "func".into(),
            qual: qual.clone(),
            shown: shown.clone(),
            sig: sig.clone(),
            doc: n.doc.clone(),
            decl_path: paths.get(f).cloned().unwrap_or_else(|| "?".into()),
            decl_text: srcs.get(f).cloned().unwrap_or_default(),
            at: n.span.at,
            end: n.span.end,
            missing: warn(format!(
                "{qual} is implemented in {shown}, which does not exist"
            ))?,
            undefined: warn(format!(
                "{qual} is implemented by func {} in {shown}, which does not define it",
                i.function
            ))?,
        });
    }
    Ok(checks.into())
}
