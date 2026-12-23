//! vcc's command line on small projects: files sharing one namespace,
//! errors naming their file, finding and loading a project, and
//! implementation paths rebased onto the output (once tests/pipeline.rs's
//! of the reference).

use std::path::{Path, PathBuf};
use std::process::Command;

/// A fresh project directory with these files (paths relative to it).
fn project(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vcc-cli-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for (path, text) in files {
        let p = dir.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    dir
}

/// vcc's exit status and stdout plus stderr, run in dir.
fn vcc(dir: &Path, args: &[&str]) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_vcc")).args(args).arg("-C").arg(dir).output().unwrap();
    (out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr))
}

const MANIFEST: &str = "[project]\nname = \"t\"\nsources = [\"sys\"]\n";

#[test]
fn files_share_one_namespace() {
    // Types, interfaces and procs in one file are usable from another, in any order.
    let dir = project("ns", &[
        ("vandorf.toml", MANIFEST),
        ("sys/a.sys", "proc A(t: T): int { func S(t: T): int; A -> S(t = this.t); S -> B(i = this); }"),
        ("sys/b.sys", "type T = { x: int };\nproc B(i: int): int { func Q(i: int): int; B -> Q(i = this.i); }"),
    ]);
    let (ok, out) = vcc(&dir, &["check"]);
    assert!(ok && out.contains("ok: 2 files, 2 procs"), "{out}");

    // An error names its file and position.
    std::fs::write(dir.join("sys/a.sys"), "proc A(): int { func S(): int; A -> S(); }").unwrap();
    std::fs::write(dir.join("sys/b.sys"), "\n\nproc A(): int { func S(): int; A -> S(); }").unwrap();
    let (ok, out) = vcc(&dir, &["check"]);
    assert!(!ok && out.contains("duplicate name A") && out.contains("sys/b.sys:3:6"), "{out}");

    // So does a parse error.
    std::fs::write(dir.join("sys/b.sys"), "proc {").unwrap();
    let (ok, out) = vcc(&dir, &["check"]);
    assert!(!ok && out.contains("sys/b.sys:1:"), "{out}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn parse_errors_are_rendered() {
    let dir = project("render", &[("vandorf.toml", MANIFEST), ("sys/a.sys", "proc P(): int { func A(: int; }")]);
    let (ok, out) = vcc(&dir, &["check"]);
    assert!(!ok, "{out}");
    // The message, where, the line, and a caret under the column.
    let tail = "\n --> sys/a.sys:1:24\n  |\n1 | proc P(): int { func A(: int; }\n  |                        ^";
    assert!(out.contains("found ':'") && out.contains(tail), "{out}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A minimal crate the Rust output goes in, so its place in the crate is known.
const CRATE: [(&str, &str); 2] = [("rs/Cargo.toml", "[package]\nname = \"t\"\nversion = \"0.0.0\"\nedition = \"2024\"\n"), ("rs/src/lib.rs", "pub mod app;\n")];

#[test]
fn finds_projects_and_rebases_impl_paths() {
    let manifest = "[project]\nname = \"t\"\nsources = [\"sys\"]\n[rust]\nout = \"rs/src/app\"\n[bin.tool]\nentry = \"A\"\n";
    let dir = project("load", &[
        ("vandorf.toml", manifest),
        ("sys/a.sys", r#"proc A(): int { func S(): int = "impl.rs:s"; A -> S(); S -> B(); }"#),
        ("sys/sub/b.sys", r#"proc B(): int { func Q(): int = "../../rs/q.rs:q"; B -> Q(); }"#),
        // Hidden directories aren't sources.
        (".hidden/c.sys", "not even vandorf"),
        ("sys/.hidden/d.sys", "not either"),
        CRATE[0],
        CRATE[1],
    ]);
    // Found from below the manifest.
    let (ok, out) = vcc(&dir.join("sys/sub"), &["check"]);
    assert!(ok && out.contains("ok: 2 files, 2 procs"), "{out}");

    // Impl paths are relative to their .sys file; generated code reaches them
    // from the output directory, rs/src/app.
    let (ok, out) = vcc(&dir, &["build"]);
    assert!(ok, "{out}");
    let modrs = std::fs::read_to_string(dir.join("rs/src/app/mod.rs")).unwrap();
    assert!(modrs.contains("\"../../../sys/impl.rs\"") && modrs.contains("\"../../q.rs\""), "{modrs}");
    assert!(dir.join("rs/src/bin/tool.rs").exists());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn rebases_impl_paths_from_the_project_root() {
    // Sources at the manifest's own directory: the .sys file's directory is "".
    let manifest = "[project]\nname = \"t\"\n[rust]\nout = \"rs/src/app\"\n";
    let dir = project("root", &[
        ("vandorf.toml", manifest),
        ("f.sys", r#"proc A(): int { func S(): int = "rs/src/impls.rs:s"; A -> S(); }"#),
        CRATE[0],
        ("rs/src/lib.rs", "pub mod app;\npub mod impls;\n"),
    ]);
    let (ok, out) = vcc(&dir, &["build"]);
    assert!(ok, "{out}");
    // rs/src/impls.rs is ../impls.rs from the output: the crate's impls module.
    let procs = std::fs::read_to_string(dir.join("rs/src/app/procs.rs")).unwrap();
    assert!(procs.contains("impls::s("), "{}", procs.lines().filter(|l| l.contains("s(")).collect::<Vec<_>>().join("\n"));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A project with Go and Rust implementations of the funcs in `SYS`, and no
/// post commands, so `vcc build` only generates and checks.
fn impl_project(name: &str, sys: &str, rs: &str, go: &str) -> PathBuf {
    let manifest = "[project]\nname = \"t\"\nsources = [\"sys\"]\n[rust]\nout = \"rs/src/app\"\n[go]\nout = \"go/app\"\n";
    project(name, &[
        ("vandorf.toml", manifest),
        ("sys/a.sys", sys),
        CRATE[0],
        ("rs/src/lib.rs", "pub mod app;\npub mod impls;\n"),
        ("rs/src/impls.rs", rs),
        ("go/go.mod", "module example.com/t\n\ngo 1.22\n"),
        ("go/app/impl.go", go),
    ])
}

/// Funcs over primitives, a generic typedef's instances (`Res<string>` is
/// `ResString`, `R<[]Tok>` `RTokList`), a struct equal to an instance (the
/// same type, `RInt`), an alias, and docs.
const IMPL_SYS: &str = r#"type Res<T> = enum { Ok(T), Err(string) };
type R<T> = { x: T, pos: int };
type Tok = { text: string };
type Ids = []int;

// Adds one.
func Add(n: int): int = "../go/app/impl.go:Add", "../rs/src/impls.rs:add";
func Read(path: string): Res<string> = "../go/app/impl.go:Read", "../rs/src/impls.rs:read";
func At(r: { x: int, pos: int }): R<int> = "../go/app/impl.go:At", "../rs/src/impls.rs:at";
func Toks(r: R<[]Tok>): int = "../go/app/impl.go:Toks", "../rs/src/impls.rs:toks";
// Takes ids,
// on two lines.
func Use(ids: Ids, n: int) = "../go/app/impl.go:Use", "../rs/src/impls.rs:use_ids";
func Pair(a: int, b: int): int = "../go/app/impl.go:Pair", "../rs/src/impls.rs:pair";

proc Main(n: int): int {
	Main -> Add(n = this.n);
}
"#;

const IMPL_RS: &str = r#"use crate::app::types::*;

/// Adds one.
pub fn add(n: i64) -> Result<i64, String> {
    Ok(n + 1)
}

pub fn read(path: Str) -> Result<ResString, String> {
    Ok(ResString::Ok(path))
}

#[allow(dead_code)]
pub fn at(r: crate::app::types::RInt) -> Result<types::RInt, String> {
    Ok(r)
}

pub fn toks(r: RTokList) -> Result<i64, Box<dyn std::error::Error + Send + Sync>> {
    Ok(r.pos)
}

/// Takes ids,
/// on two lines.
pub fn use_ids(_ids: List<i64>, _: i64) -> Result<(), String> {
    Ok(())
}

pub fn pair(
    a: i64,
    mut b: i64,
) -> Result<i64, String> {
    b += a;
    Ok(b)
}
"#;

const IMPL_GO: &str = r#"package app

import (
	"context"

	"example.com/t/go/app/types"
)

// Adds one.
func Add(ctx context.Context, n int) (int, error) { return n + 1, nil }

func Read(ctx context.Context, path string) (types.ResString, error) {
	return types.ResString{Tag: "Ok", Ok: path}, nil
}

func At(_ context.Context, r types.RInt) (types.RInt, error) { return r, nil }

func Toks(ctx context.Context, r types.RTokList) (n int, err error) { return r.Pos, nil }

// Takes ids,
// on two lines.
func Use(ctx context.Context, _ types.Ids, n int) error { return nil }

func Pair(ctx context.Context, a, b int) (int, error) { return a + b, nil }
"#;

#[test]
fn checks_implementations_against_declarations() {
    // Matching implementations: written as people do, with paths, aliases
    // and `_` for unused parameters.
    let dir = impl_project("impls-ok", IMPL_SYS, IMPL_RS, IMPL_GO);
    let (ok, out) = vcc(&dir, &["build"]);
    assert!(ok && !out.contains("error") && !out.contains("warning"), "{out}");
    std::fs::remove_dir_all(&dir).unwrap();

    // Each mismatch is an error naming the declaration, the implementation
    // and the signature it must have; the build stops before compiling.
    let rs = IMPL_RS
        .replace("pub fn add(n: i64)", "pub fn add(n: f64)")
        .replace("pub fn read(path: Str) -> Result<ResString, String>", "pub fn read(path: Str) -> Result<Str, String>")
        .replace("pub fn at(r: crate::app::types::RInt)", "pub fn at(s: crate::app::types::RInt)")
        .replace("pub fn toks(r: RTokList)", "pub fn toks(r: RTokList, extra: i64)")
        .replace("pub fn use_ids(_ids: List<i64>, _: i64) -> Result<(), String>", "pub fn use_ids(_ids: List<i64>, _: i64) -> i64")
        .replace("pub fn pair(\n    a: i64,", "pub fn pair(\n    a: Str,");
    let go = IMPL_GO
        .replace("func Add(ctx context.Context, n int)", "func Add(ctx context.Context, n float64)")
        .replace("func Read(ctx context.Context, path string) (types.ResString, error)", "func Read(ctx context.Context, path string) (string, error)")
        .replace("func At(_ context.Context, r types.RInt)", "func At(_ context.Context, s types.RInt)")
        .replace("func Toks(ctx context.Context, r types.RTokList)", "func Toks(r types.RTokList)")
        .replace("func Use(ctx context.Context, _ types.Ids, n int) error", "func Use(ctx context.Context, _ types.Ids, n int) (int, error)")
        .replace("func Pair(ctx context.Context, a, b int)", "func Pair(ctx context.Context, a, b string)");
    // Each backend's are its own: Go's stop the build before Rust is
    // generated, so each is tried with the other's implementations right.
    let dir = impl_project("impls-bad-rs", IMPL_SYS, &rs, IMPL_GO);
    let (ok, rs_out) = vcc(&dir, &["build"]);
    assert!(!ok, "{rs_out}");
    std::fs::remove_dir_all(&dir).unwrap();
    let dir = impl_project("impls-bad-go", IMPL_SYS, IMPL_RS, &go);
    let (ok, go_out) = vcc(&dir, &["build"]);
    assert!(!ok, "{go_out}");
    assert!(!go_out.contains("in rs/src/impls.rs"), "{go_out}");
    let out = rs_out + &go_out;
    for want in [
        // Rust.
        "error: Add is implemented by fn add in rs/src/impls.rs, whose signature doesn't match: parameter 1 is `n: f64`, expected `n: i64`",
        "Read is implemented by fn read in rs/src/impls.rs, whose signature doesn't match: it returns `Result<Str, _>`, expected `Result<ResString, _>`",
        "At is implemented by fn at in rs/src/impls.rs, whose signature doesn't match: parameter 1 is `s: RInt`, expected `r: RInt`",
        "Toks is implemented by fn toks in rs/src/impls.rs, whose signature doesn't match: it takes 2 parameters, expected 1",
        "Use is implemented by fn use_ids in rs/src/impls.rs, whose signature doesn't match: it returns `i64`, expected `Result<(), _>`",
        "Pair is implemented by fn pair in rs/src/impls.rs, whose signature doesn't match: parameter 1 is `a: Str`, expected `a: i64`",
        // Go.
        "Add is implemented by func Add in go/app/impl.go, whose signature doesn't match: parameter 1 is `n float64`, expected `n int`",
        "Read is implemented by func Read in go/app/impl.go, whose signature doesn't match: it returns `(string, error)`, expected `(ResString, error)`",
        "At is implemented by func At in go/app/impl.go, whose signature doesn't match: parameter 1 is `s RInt`, expected `r RInt`",
        "Toks is implemented by func Toks in go/app/impl.go, whose signature doesn't match: its first parameter is `r RTokList`, expected `ctx context.Context`",
        "Use is implemented by func Use in go/app/impl.go, whose signature doesn't match: it returns `(int, error)`, expected `error`",
        "Pair is implemented by func Pair in go/app/impl.go, whose signature doesn't match: parameter 1 is `a string`, expected `a int`",
        // Where, and what to write.
        " --> sys/a.sys:7:6",
        "= expected:\n    /// Adds one.\n    pub fn add(n: i64) -> Result<i64, E>",
        "= found: fn add(n: f64) -> Result<i64, String>",
        "= found: func Use(ctx context.Context, _ types.Ids, n int) (int, error)",
        "= expected:\n    // Adds one.\n    func Add(ctx context.Context, n int) (int, error)",
        "= expected: pub fn read(path: crate::app::types::Str) -> Result<crate::app::types::ResString, E>",
    ] {
        assert!(out.contains(want), "missing {want:?} in\n{out}");
    }
    assert!(!out.contains("post-build"), "{out}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn checks_implementation_docs() {
    // A doc on one side only, or different docs, is an error.
    let rs = IMPL_RS
        .replace("/// Adds one.\n", "")
        .replace("pub fn read(", "/// Reads a file.\npub fn read(")
        .replace("/// Takes ids,\n/// on two lines.", "/// Takes ids, on one line.");
    let go = IMPL_GO
        .replace("// Adds one.\nfunc Add", "// Adds one!\nfunc Add")
        .replace("// Takes ids,\n// on two lines.\n", "//go:noinline\n");
    let dir = impl_project("impls-docs", IMPL_SYS, &rs, IMPL_GO);
    let (ok, out) = vcc(&dir, &["build"]);
    assert!(!ok, "{out}");
    for want in [
        "error: Add has a doc comment, but fn add in rs/src/impls.rs has none",
        "fn read in rs/src/impls.rs has a doc comment, but Read has none",
        "the doc comments of Use and fn use_ids in rs/src/impls.rs differ",
        "= the declaration's:\n    // Takes ids,\n    // on two lines.",
        "= fn use_ids's:\n    /// Takes ids, on one line.",
    ] {
        assert!(out.contains(want), "missing {want:?} in\n{out}");
    }
    // Docs are checked apart from signatures: these signatures match.
    assert!(!out.contains("signature"), "{out}");
    std::fs::remove_dir_all(&dir).unwrap();
    let dir = impl_project("impls-docs-go", IMPL_SYS, IMPL_RS, &go);
    let (ok, out) = vcc(&dir, &["build"]);
    assert!(!ok, "{out}");
    for want in [
        "the doc comments of Add and func Add in go/app/impl.go differ",
        // A directive is no one's doc.
        "Use has a doc comment, but func Use in go/app/impl.go has none",
        "= func Add's:\n    // Adds one!",
    ] {
        assert!(out.contains(want), "missing {want:?} in\n{out}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn missing_implementations_warn_with_their_doc() {
    // A func whose function doesn't exist yet calls a stub: a warning, and
    // what to write, doc included.
    let rs = IMPL_RS.replace("pub fn add(", "pub fn other(");
    let go = IMPL_GO.replace("func Add(", "func Other(");
    let dir = impl_project("impls-missing", IMPL_SYS, &rs, &go);
    let (ok, out) = vcc(&dir, &["build"]);
    assert!(ok, "{out}");
    for want in [
        "warning: Add is implemented by fn add in rs/src/impls.rs, which does not define it",
        "= expected:\n    /// Adds one.\n    pub fn add(n: i64) -> Result<i64, E>",
        "warning: Add is implemented by func Add in go/app/impl.go, which does not define it",
        "= expected:\n    // Adds one.\n    func Add(ctx context.Context, n int) (int, error)",
    ] {
        assert!(out.contains(want), "missing {want:?} in\n{out}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn check_as_json() {
    let dir = project("json", &[("vandorf.toml", MANIFEST), ("sys/a.sys", "proc A(n: int): int {\n\tfunc F(n: int): int;\n\tA switch { (\"é\" == \"\") -> G(n = 1), else -> F(n = 2) };\n}\nproc B(): int { B -> H(); }\n")]);
    // stdout alone is the JSON; stderr is empty, as the errors are in it.
    let run = |dir: &Path| {
        let out = Command::new(env!("CARGO_BIN_EXE_vcc")).args(["check", "--json", "-C"]).arg(dir).output().unwrap();
        assert!(out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
        let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        (out.status.code().unwrap(), v)
    };
    let (code, v) = run(&dir);
    assert_eq!((code, &v["ok"], v["errors"].as_array().unwrap().len()), (1, &false.into(), 2), "{v}");
    // The same errors as the text's, each with its place: line and column
    // from 1, in characters, and byte offsets.
    let e = v["errors"].as_array().unwrap().iter().find(|e| e["message"] == "unknown node G").unwrap_or_else(|| panic!("{v}"));
    assert_eq!((&e["file"], &e["line"], &e["col"], &e["endLine"], &e["endCol"]), (&"sys/a.sys".into(), &3.into(), &28.into(), &3.into(), &29.into()), "{e}");
    let text = std::fs::read_to_string(dir.join("sys/a.sys")).unwrap();
    assert_eq!(&text[e["at"].as_u64().unwrap() as usize..e["end"].as_u64().unwrap() as usize], "G");
    assert!(vcc(&dir, &["check"]).1.contains("sys/a.sys:3:28"));

    std::fs::write(dir.join("sys/a.sys"), "proc A(n: int): int { func F(n: int): int; A -> F(n = this.n); }").unwrap();
    assert_eq!(run(&dir), (0, serde_json::json!({"ok": true, "files": 1, "procs": 1, "errors": []})));
    // A project that can't be loaded has an error with no place.
    std::fs::write(dir.join("vandorf.toml"), "[project]\n").unwrap();
    let (code, v) = run(&dir);
    assert!(code == 1 && v["errors"][0]["file"] == "" && v["errors"][0]["message"].as_str().unwrap().contains("missing field `name`"), "{v}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn graphs_as_text() {
    let dir = project("graph", &[("vandorf.toml", MANIFEST), ("sys/a.sys", r#"
proc Outer(n: int): int {
	proc Inner(n: int): int { Inner -> id(this.n); };
	Outer -> Inner(n = this.n);
}
proc A(xs: []int, k: bool): int {
	func F(n: int): int = "a.go:F", "a.rs:f";
	func L(s: string);
	func S(xs: []int): int;
	A -> spawn { F(n = 1), F(n = 2) as F2, detach L(s = "x") } join id(this.F + this.F2) as Sum;
	Sum switch { (this > 3) -> id(A.xs) as Xs, else -> A(xs = [1], k = true) };
	Xs for each (this) -> F(n = this) as G;
	G collect each (G) -> S(xs = this);
}
"#)]);
    let (ok, out) = vcc(&dir, &["graph", "A"]);
    assert!(ok, "{out}");
    assert_eq!(out, "\
proc A(xs: []int, k: bool): int  // sys/a.sys:6
nodes:
  func F(n: int): int  // a.go:F, a.rs:f
  F2 = F(n: int): int
  func L(s: string): void
  G = F(n: int): int
  func S(xs: []int): int
edges:
  A spawn -> F(n = 1)
  A spawn -> F(n = 2) as F2
  A detach -> L(s = \"x\")
  F join -> id(this.F + this.F2) as Sum
  F2 join -> id(this.F + this.F2) as Sum
  Sum [this > 3] -> id(A.xs) as Xs
  Sum [else] -> A(xs = [1], k = true)  // loop
  Xs for each int -> F(n = this) as G
  G collect each -> S(xs = this)
");
    // A nested proc is named with its parent; without names, every proc.
    let (ok, out) = vcc(&dir, &["graph", "Outer.Inner"]);
    assert!(ok && out == "proc Outer.Inner(n: int): int  // sys/a.sys:3\nedges:\n  Inner -> id(this.n)\n", "{out}");
    let (ok, out) = vcc(&dir, &["graph"]);
    assert!(ok && ["proc Outer(", "proc Outer.Inner(", "proc A("].iter().all(|p| out.contains(p)), "{out}");
    let (ok, out) = vcc(&dir, &["graph", "B"]);
    assert!(!ok && out.contains("no proc named B"), "{out}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Every file under dir, relative to it, with its text.
fn tree(dir: &Path) -> std::collections::BTreeMap<String, String> {
    let (mut out, mut todo) = (std::collections::BTreeMap::new(), vec![dir.to_path_buf()]);
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                todo.push(p);
            } else {
                let name = p.strip_prefix(dir).unwrap().to_string_lossy().replace('\\', "/");
                out.insert(name, std::fs::read_to_string(&p).unwrap());
            }
        }
    }
    out
}

#[test]
fn init_sets_up_an_empty_directory() {
    let dir = project("init", &[("sys/a.sys", "proc P(n: int): int { P -> id(this.n); }")]);
    let (ok, out) = vcc(&dir, &["init"]);
    assert!(ok && out.contains("wrote vandorf.toml") && out.contains("wrote AGENTS.md") && out.contains("wrote CLAUDE.md"), "{out}");
    // The manifest it writes is one vcc takes.
    let (ok, out) = vcc(&dir, &["check"]);
    assert!(ok && out.contains("ok: 1 files, 1 procs"), "{out}");
    // Every skill in this repository is installed, as it is there.
    let mut installed = tree(&dir.join(".claude/skills"));
    assert!(installed.remove("vandorf/installed.json").is_some());
    assert_eq!(installed, tree(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../skills")));
    assert_eq!(std::fs::read_to_string(dir.join("CLAUDE.md")).unwrap(), "@AGENTS.md\n");

    // Again, it changes nothing; nor does a refresh.
    let before = tree(&dir);
    let (ok, out) = vcc(&dir, &["init"]);
    assert!(ok && !out.contains("wrote"), "{out}");
    let (ok, out) = vcc(&dir, &["init", "--refresh"]);
    assert!(ok && out.trim() == "up to date", "{out}");
    assert_eq!(tree(&dir), before);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn init_keeps_what_is_there() {
    let toml = format!("# mine\n{MANIFEST}");
    let dir = project("init-kept", &[("vandorf.toml", &toml), ("AGENTS.md", "# Mine\n\nKeep this."), ("CLAUDE.md", "# Claude\n"), (".claude/skills/vandorf-add-proc/SKILL.md", "my own")]);
    let read = |p: &str| std::fs::read_to_string(dir.join(p)).unwrap();
    let (ok, out) = vcc(&dir, &["init"]);
    assert!(ok && out.contains("kept vandorf.toml") && out.contains("add a line @AGENTS.md"), "{out}");
    assert!(out.contains("kept .claude/skills/vandorf-add-proc/SKILL.md, which was changed here"), "{out}");
    assert_eq!((read("vandorf.toml"), read("CLAUDE.md"), read(".claude/skills/vandorf-add-proc/SKILL.md")), (toml, "# Claude\n".into(), "my own".into()));
    assert!(read("AGENTS.md").starts_with("# Mine\n\nKeep this.\n\n<!-- vandorf:begin"), "{}", read("AGENTS.md"));
    std::fs::remove_dir_all(&dir).unwrap();

    let dir = project("init-none", &[]);
    std::fs::create_dir_all(&dir).unwrap();
    let (ok, out) = vcc(&dir, &["init", "--refresh"]);
    assert!(!ok && out.contains("no vandorf.toml in") && tree(&dir).is_empty(), "{out}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn init_refresh_updates_only_what_vcc_wrote() {
    let dir = project("refresh", &[("AGENTS.md", "# Mine\n")]);
    assert!(vcc(&dir, &["init"]).0);
    let at = |p: &str| dir.join(".claude/skills").join(p);
    let read = |p: &Path| std::fs::read_to_string(p).unwrap();
    let (old, edited, gone) = (at("vandorf/projects.md"), at("vandorf/idioms.md"), at("vandorf-add-route/SKILL.md"));
    let ours = read(&old);
    // As an earlier vcc would have left it: other text, and that text's hash
    let record = at("vandorf/installed.json");
    let mut hashes: serde_json::Value = serde_json::from_str(&read(&record)).unwrap();
    std::fs::write(&old, "a").unwrap();
    hashes[".claude/skills/vandorf/projects.md"] = "af63dc4c8601ec8c".into(); // FNV-1a of "a"
    hashes[".claude/skills/vandorf-old/SKILL.md"] = "0".into();
    std::fs::write(&record, hashes.to_string()).unwrap();
    std::fs::write(&edited, "edited").unwrap();
    std::fs::remove_file(&gone).unwrap();
    let agents = read(&dir.join("AGENTS.md"));
    std::fs::write(dir.join("AGENTS.md"), agents.replace("\n## vandorf\n", "\n## outdated\n") + "after\n").unwrap();

    // init says so, and updates neither.
    let (ok, out) = vcc(&dir, &["init"]);
    assert!(ok && out.contains("projects.md, which is another vcc's") && out.contains("section, which isn't this vcc's"), "{out}");
    assert_eq!(read(&old), "a");
    std::fs::remove_file(&gone).unwrap();

    let (ok, out) = vcc(&dir, &["init", "--refresh"]);
    assert!(ok, "{out}");
    for want in ["wrote .claude/skills/vandorf/projects.md", "idioms.md, which was changed here", "left out .claude/skills/vandorf-add-route/SKILL.md", "vcc no longer has .claude/skills/vandorf-old/SKILL.md", "updated AGENTS.md's vandorf section"] {
        assert!(out.contains(want), "missing {want:?} in\n{out}");
    }
    assert_eq!((read(&old), read(&edited), gone.exists()), (ours, "edited".into(), false));
    // The text around the section is kept.
    assert_eq!(read(&dir.join("AGENTS.md")), agents + "after\n");
    std::fs::remove_dir_all(&dir).unwrap();
}
