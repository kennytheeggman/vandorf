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
func Add(n: int): int = go: "../go/app/impl.go:Add", rust: "../rs/src/impls.rs:add";
func Read(path: string): Res<string> = go: "../go/app/impl.go:Read", rust: "../rs/src/impls.rs:read";
func At(r: { x: int, pos: int }): R<int> = go: "../go/app/impl.go:At", rust: "../rs/src/impls.rs:at";
func Toks(r: R<[]Tok>): int = go: "../go/app/impl.go:Toks", rust: "../rs/src/impls.rs:toks";
// Takes ids,
// on two lines.
func Use(ids: Ids, n: int) = go: "../go/app/impl.go:Use", rust: "../rs/src/impls.rs:use_ids";
func Pair(a: int, b: int): int = go: "../go/app/impl.go:Pair", rust: "../rs/src/impls.rs:pair";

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

/// A project of one .sys file, with these languages' tables.
fn languages(name: &str, langs: &[&str], sys: &str) -> PathBuf {
    let mut manifest = MANIFEST.to_string();
    for l in langs {
        manifest += match *l {
            "go" => "[go]\nout = \"go/app\"\n",
            _ => "[rust]\nout = \"rs/src/app\"\n",
        };
    }
    project(name, &[("vandorf.toml", &manifest), ("sys/a.sys", sys), CRATE[0], CRATE[1], ("go/go.mod", "module example.com/t\n\ngo 1.22\n")])
}

#[test]
fn one_language_needs_no_labels() {
    // The reference is the project's language's, whatever its extension.
    let sys = "proc P(): int { func F(): int = \"../rs/src/f.rs:f\"; func G(): int = \"../go/app/x.rs:G\"; P -> F(); F -> G(); }";
    for (lang, out, calls, never) in [("rust", "rs/src/app/procs.rs", "f::f(", "unimplemented_"), ("go", "go/app/p_vandorf.go", "G(ctx", "unimplemented")] {
        let sys = if lang == "go" { sys.replace("../rs/src/f.rs:f", "../go/app/f.txt:F") } else { sys.replace("../go/app/x.rs:G", "../rs/src/g.rs:g") };
        let dir = languages(&format!("one-{lang}"), &[lang], &sys);
        let (ok, text) = vcc(&dir, &["check"]);
        assert!(ok && text.trim() == "ok: 1 files, 1 procs", "{text}");
        let (ok, text) = vcc(&dir, &["build"]);
        assert!(ok && !text.contains("doesn't say which language"), "{text}");
        let code = std::fs::read_to_string(dir.join(out)).unwrap();
        assert!(code.contains(calls) && !code.contains(never), "{code}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    // Two for the one language is an error, labeled or not.
    for refs in ["\"a.go:F\", \"a.rs:f\"", "rust: \"a.rs:f\", \"b.rs:g\""] {
        let dir = languages("one-two", &["rust"], &format!("func F(): int = {refs};\nproc P(): int {{ P -> F(); }}"));
        let (ok, text) = vcc(&dir, &["check"]);
        assert!(!ok && text.contains("F has 2 references for rust: one without a label is for the project's only language"), "{text}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
    // Another language's, labeled, is no trouble.
    let dir = languages("one-other", &["rust"], "func F(): int = go: \"a.go:F\", \"a.rs:f\";\nproc P(): int { P -> F(); }");
    let (ok, text) = vcc(&dir, &["check"]);
    assert!(ok && !text.contains("warning"), "{text}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn labels_choose_the_language() {
    // By label, not extension; the same label twice is an error.
    let dir = languages("labels", &["go", "rust"], "func F(): int = rust: \"../rs/src/f.rs:f\", go: \"../go/app/f.rs:F\";\nproc P(): int { P -> F(); }");
    let (ok, out) = vcc(&dir, &["build"]);
    assert!(ok && !out.contains("doesn't say"), "{out}");
    assert!(std::fs::read_to_string(dir.join("rs/src/app/procs.rs")).unwrap().contains("f::f("));
    assert!(!dir.join("go/app/stubs_vandorf.go").exists());
    std::fs::write(dir.join("sys/a.sys"), "func F(): int = go: \"a.go:F\", go: \"b.go:F\";\nproc P(): int { P -> F(); }").unwrap();
    let (ok, out) = vcc(&dir, &["check"]);
    assert!(!ok && out.contains("F has two references labeled go: write one for each language\n --> sys/a.sys:1:31"), "{out}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn unknown_labels_are_noted() {
    // Once for each label, by check alone, and it isn't an error.
    let sys = "func F(): int = rust: \"a.rs:f\", go: \"a.go:F\", c: \"a.c:f\";\nfunc G(): int = rsut: \"a.rs:g\", c: \"a.c:g\";\nproc P(): int { P -> F(); F -> G(); }";
    let dir = languages("unknown", &["go", "rust"], sys);
    let (ok, out) = vcc(&dir, &["check"]);
    assert!(ok && out.matches("note: ").count() == 2, "{out}");
    for want in ["note: no language in vandorf.toml is called c: it has [go] and [rust]\n --> sys/a.sys:1:47", "2 references are labeled c", "is called rsut", "1 reference is labeled rsut"] {
        assert!(out.contains(want), "missing {want:?} in\n{out}");
    }
    assert!(!vcc(&dir, &["build"]).1.contains("is called"));
    // As data, too.
    let (_, out) = vcc(&dir, &["check", "--json"]);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!((&v["ok"], &v["warnings"][0]["level"], &v["warnings"][0]["line"], &v["warnings"][0]["col"]), (&true.into(), &"note".into(), &1.into(), &47.into()), "{v}");
    std::fs::remove_dir_all(&dir).unwrap();

    // A project that builds nothing yet has nothing to compare with.
    let dir = languages("unknown-none", &[], sys);
    let (ok, out) = vcc(&dir, &["check"]);
    assert!(ok && out.trim() == "ok: 1 files, 1 procs", "{out}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn unlabeled_references_still_go_by_extension() {
    // With several languages: what's generated is what labels give, with a
    // warning that shows the declaration to write.
    let old = IMPL_SYS.replace("go: \"", "\"").replace("rust: \"", "\"");
    let dir = impl_project("transition", &old, IMPL_RS, IMPL_GO);
    let (ok, out) = vcc(&dir, &["build"]);
    assert!(ok && out.matches("warning: ").count() == 6, "{out}");
    let files = ["rs/src/app/procs.rs", "rs/src/app/mod.rs", "go/app/main_vandorf.go", "go/app/runtime_vandorf.go"];
    let read = |dir: &Path| files.map(|f| std::fs::read_to_string(dir.join(f)).unwrap());
    let was = read(&dir);
    let (ok, out) = vcc(&dir, &["check"]);
    assert!(ok, "{out}");
    let mut fixed = old.clone();
    for (line, new) in old.lines().filter(|l| l.starts_with("func ")).zip(out.lines().filter_map(|l| l.trim().strip_prefix("= write: "))) {
        fixed = fixed.replace(line, new);
    }
    assert_eq!(fixed, IMPL_SYS);
    std::fs::write(dir.join("sys/a.sys"), fixed).unwrap();
    let (ok, out) = vcc(&dir, &["build"]);
    assert!(ok && !out.contains("warning") && read(&dir) == was, "{out}");
    std::fs::remove_dir_all(&dir).unwrap();

    // What a declaration on several lines becomes, one reference of which is
    // labeled, one whose extension says nothing, and one that was never used.
    let sys = "proc P(): int {\n\tfunc F(): int =\n\t\tgo: \"a.go:F\",\n\t\t\"a.rs:f\",\n\t\t\"a.h:f\",\n\t\t\"b.rs:f\";\n\tP -> F();\n}";
    let dir = languages("transition-lines", &["go", "rust"], sys);
    let (ok, out) = vcc(&dir, &["check"]);
    let want = "= write:\n    func F(): int =\n    \tgo: \"a.go:F\",\n    \trust: \"a.rs:f\",\n    \t<language>: \"a.h:f\";";
    assert!(ok && out.contains(want), "{out}");
    assert!(["\"a.h:f\"", "\"b.rs:f\""].iter().all(|r| out.contains(&format!("= not used by any language now: {r}"))), "{out}");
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
    assert_eq!(run(&dir), (0, serde_json::json!({"ok": true, "files": 1, "procs": 1, "errors": [], "warnings": []})));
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
	func F(n: int): int = go: "a.go:F", rust: "a.rs:f";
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
  func F(n: int): int  // go: a.go:F, rust: a.rs:f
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

#[test]
fn init_starts_a_project() {
    let dir = project("init", &[("sys/a.sys", "proc P(n: int): int { P -> id(this.n); }"), ("AGENTS.md", "mine")]);
    let (ok, out) = vcc(&dir, &["init"]);
    assert!(ok && out.trim() == "wrote vandorf.toml", "{out}");
    // The manifest it writes is one vcc takes, and it writes nothing else.
    let (ok, out) = vcc(&dir, &["check"]);
    assert!(ok && out.contains("ok: 1 files, 1 procs"), "{out}");
    let mut there: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    there.sort();
    assert_eq!(there, ["AGENTS.md", "sys", "vandorf.toml"]);
    assert_eq!(std::fs::read_to_string(dir.join("AGENTS.md")).unwrap(), "mine");

    // In a project, or below one, it changes nothing.
    std::fs::write(dir.join("vandorf.toml"), MANIFEST).unwrap();
    for at in [dir.clone(), dir.join("sys")] {
        let (ok, out) = vcc(&at, &["init"]);
        assert!(ok && out.contains("this is a project already"), "{out}");
    }
    assert!(!dir.join("sys/vandorf.toml").exists());
    assert_eq!(std::fs::read_to_string(dir.join("vandorf.toml")).unwrap(), MANIFEST);
    let (ok, out) = vcc(&dir, &["init", "x"]);
    assert!(!ok && out.contains("too many arguments for init"), "{out}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Native types: a channel, one whose Go type has the typedef's name in it,
/// and one named differently from its type.
const NATIVE_SYS: &str = r#"type Queue = go: "../go/q/q.go:chan int", rust: "../rs/src/impls.rs:Queue";
type Conn = go: "../go/q/q.go:**Conn", rust: "../rs/src/impls.rs:Conn";
type Replica = go: "../go/q/q.go:Conn", rust: "../rs/src/impls.rs:Conn";
type Conns = []Conn;
func Make(n: int): Queue = go: "../go/q/q.go:Make", rust: "../rs/src/impls.rs:make";
func Use(q: Queue, c: Conn, r: Replica, all: Conns): []Conn = go: "../go/q/q.go:Use", rust: "../rs/src/impls.rs:use_it";
proc P(c: Conn, r: Replica): int {
	func Todo(q: Queue): Conn;
	P -> Make(n = 1);
	Make -> Todo(q = this);
	Todo -> Use(q = Make, c = this, r = P.r, all = [this]);
	Use -> id(this.len);
}
"#;

const NATIVE_RS: &str = "use crate::app::types;
#[derive(Clone)]
pub struct Queue;
#[derive(Clone)]
pub struct Conn;
pub fn make(n: i64) -> Result<Queue, String> { Ok(Queue) }
pub fn use_it(q: &Queue, c: &types::Conn, r: &Conn, all: types::Conns) -> Result<types::List<Conn>, String> { Ok(all) }
";

const NATIVE_GO: &str = "package q

import \"context\"

type Conn struct{}

func Make(ctx context.Context, n int) (chan int, error) { return make(chan int, n), nil }
func Use(ctx context.Context, q chan int, c **Conn, r Conn, all []**Conn) ([]**Conn, error) { return all, nil }
";

fn native_project(name: &str, sys: &str, rs: &str, go: &str) -> PathBuf {
    let dir = impl_project(name, sys, rs, "package app\n");
    std::fs::create_dir_all(dir.join("go/q")).unwrap();
    std::fs::write(dir.join("go/q/q.go"), go).unwrap();
    dir
}

/// What `vcc build` says of these, and whether it succeeds.
fn build_native(name: &str, sys: &str, rs: &str, go: &str) -> (bool, String) {
    let dir = native_project(name, sys, rs, go);
    let got = vcc(&dir, &["build"]);
    std::fs::remove_dir_all(&dir).unwrap();
    got
}

fn change(s: &str, from: &str, to: &str) -> String {
    assert!(s.contains(from), "no {from:?}");
    s.replace(from, to)
}

#[test]
fn checks_native_types_leaves() {
    // As the language writes the type or by the typedef's name.
    let by_name = change(&change(NATIVE_RS, "use crate::app::types;", "use crate::app::types::{self, *};"), "r: &Conn", "r: &Replica");
    for (i, rs) in [NATIVE_RS, &by_name].into_iter().enumerate() {
        let (ok, out) = build_native(&format!("native-ok{i}"), NATIVE_SYS, rs, NATIVE_GO);
        assert!(ok && !out.contains("error") && !out.contains("warning"), "{out}");
    }
    for (i, (from, to, want)) in [
        ("q: &Queue", "q: &mut Queue", "parameter 1 is `q: &mut Queue`, expected `q: &Queue`"),
        ("q: &Queue", "q: Queue", "parameter 1 is `q: Queue`, expected `q: &Queue`"),
        ("Result<Queue,", "Result<&Queue,", "it returns `Result<&Queue, _>`, expected `Result<Queue, _>`"),
    ].into_iter().enumerate() {
        let (ok, out) = build_native(&format!("native-rs{i}"), NATIVE_SYS, &change(NATIVE_RS, from, to), NATIVE_GO);
        assert!(!ok && out.contains(want), "{out}");
    }
    for (i, (from, to, want)) in [
        ("(chan int, error)", "(int, error)", "it returns `(int, error)`, expected `(chan int, error)`"),
        ("c **Conn", "c *Conn", "parameter 2 is `c *Conn`, expected `c **Conn`"),
        ("r Conn", "r **Conn", "parameter 3 is `r **Conn`, expected `r Conn`"),
    ].into_iter().enumerate() {
        let (ok, out) = build_native(&format!("native-go{i}"), NATIVE_SYS, NATIVE_RS, &change(NATIVE_GO, from, to));
        assert!(!ok && out.contains(want), "{out}");
    }
}

#[test]
fn missing_native_types_are_warnings() {
    for (i, (sys, rs, want)) in [
        (NATIVE_SYS.to_string(), change(NATIVE_RS, "pub struct Queue;", "pub struct Other;"), "warning: native type Queue is Queue in rs/src/impls.rs, which does not define Queue\n --> sys/a.sys:1:"),
        (change(NATIVE_SYS, "impls.rs:Queue", "none.rs:Queue"), NATIVE_RS.into(), "warning: native type Queue is Queue in rs/src/none.rs, which does not exist\n --> sys/a.sys:1:"),
        (change(NATIVE_SYS, "q.go:chan int", "none.go:chan int"), NATIVE_RS.into(), "warning: native type Queue is chan int in go/q/none.go, which does not exist\n --> sys/a.sys:1:"),
    ].into_iter().enumerate() {
        let (ok, out) = build_native(&format!("native-missing{i}"), &sys, &rs, NATIVE_GO);
        assert!(ok && out.contains(want) && out.matches("warning: native").count() == 1, "{out}");
    }

    // Without a reference for a language, it gets a placeholder.
    let sys = "type Queue = LANG;\nproc P(q: Queue): Queue {\n\tfunc F(q: Queue): Queue;\n\tP -> F(this.q);\n}\n";
    let sys = change(sys, "F(this.q)", "F(q = this.q)");
    for (lang, reference, file, text) in [
        ("Rust", "go: \"../go/q/q.go:chan int\"", "rs/src/app/types.rs", "pub struct Queue;"),
        ("Go", "rust: \"../rs/src/impls.rs:Queue\"", "go/app/types/types_vandorf.go", "type Queue struct{}"),
    ] {
        let dir = native_project(&format!("native-none-{lang}"), &change(&sys, "LANG", reference), NATIVE_RS, NATIVE_GO);
        let (ok, out) = vcc(&dir, &["build"]);
        assert!(ok && out.contains(&format!("warning: native type Queue names no {lang} type, so generated code has a placeholder for it\n --> sys/a.sys:1:")), "{out}");
        let types = std::fs::read_to_string(dir.join(file)).unwrap();
        assert!(types.contains(text), "{types}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

#[test]
fn native_references_that_cannot_work() {
    // Each needs its label, whatever the file's extension.
    let (ok, out) = build_native("native-label", &change(NATIVE_SYS, "rust: \"../rs/src/impls.rs:Queue\"", "\"../rs/src/impls.rs:Queue\""), NATIVE_RS, NATIVE_GO);
    assert!(!ok && out.contains("Queue doesn't say which language this type is in"), "{out}");

    // Rust's is a name; the alias suggested isn't of itself.
    let (ok, out) = build_native("native-name", &change(NATIVE_SYS, "impls.rs:Queue", "impls.rs:Vec<Queue>"), NATIVE_RS, NATIVE_GO);
    assert!(!ok && out.contains("must be the name of a pub type in impls.rs, not Vec<Queue>: write an alias there, pub type QueueType = Vec<Queue>;"), "{out}");

    // A package that imports the generated types, in any of the files vcc
    // knows of it, can't have a type they need.
    let sys = change(NATIVE_SYS, "proc P", "func Got(): Conns = go: \"../go/q/got.go:Got\", rust: \"../rs/src/impls.rs:got\";\nproc P");
    let dir = native_project("native-cycle", &sys, NATIVE_RS, NATIVE_GO);
    std::fs::write(dir.join("go/q/got.go"), "package q\n\nimport (\n\t\"context\"\n\n\t\"example.com/t/app/types\"\n)\n\nfunc Got(ctx context.Context) (types.Conns, error) { return nil, nil }\n").unwrap();
    let (ok, out) = vcc(&dir, &["build"]);
    assert!(!ok && out.contains("Conn's Go type is in q.go, whose package imports the generated types") && out.contains("move Conn to a package of its own"), "{out}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn entry_points_refuse_native_values() {
    let sys = change(NATIVE_SYS, "proc P(", "type Held = { conns: []Conn };\nproc Out(): Held {\n\tOut -> id({ conns = [] });\n}\nproc Setup(): Conn {\n\tfunc Dial(): Conn;\n\tSetup -> Dial();\n}\nproc Hi(ctx: Conn, name: string): string {\n\tHi -> id(this.name);\n}\nproc In(req: { body: Conn }): string {\n\tIn -> id(\"\");\n}\nproc P(");
    for (i, (entry, want)) in [
        ("[bin.b]\nentry = \"P\"\n", Some(["proc P", "parameter c", "native type Conn"])),
        ("[bin.b]\nentry = \"Out\"\n", Some(["proc Out", "result", "native type Conn"])),
        ("[http.h]\naddr = \":0\"\nroutes = { \"GET /\" = \"Out\" }\n", Some(["Out", "result", "native type Conn"])),
        ("[http.h]\naddr = \":0\"\nroutes = { \"POST /\" = \"In\" }\n", Some(["In", "body", "native type Conn"])),
        // What setup returns stays in the server.
        ("[http.h]\naddr = \":0\"\nsetup = \"Setup\"\nroutes = { \"GET /\" = \"Hi\" }\n", None),
    ].into_iter().enumerate() {
        // Each language refuses them itself.
        for (lang, table) in [("go", "[go]\nout = \"go/app\"\n"), ("rust", "[rust]\nout = \"rs/src/app\"\n")] {
            let dir = native_project(&format!("native-entry{i}-{lang}"), &sys, NATIVE_RS, NATIVE_GO);
            std::fs::write(dir.join("vandorf.toml"), format!("{MANIFEST}{table}{entry}")).unwrap();
            let (ok, out) = vcc(&dir, &["build"]);
            match want {
                Some(want) => assert!(!ok && want.iter().all(|w| out.contains(w)), "{entry} {lang}: {out}"),
                None => assert!(ok && !out.contains("error"), "{lang}: {out}"),
            }
            std::fs::remove_dir_all(&dir).unwrap();
        }
    }
}

#[test]
fn graphs_show_native_types() {
    let dir = native_project("native-graph", NATIVE_SYS, NATIVE_RS, NATIVE_GO);
    let (ok, out) = vcc(&dir, &["graph", "P"]);
    assert!(ok && out.starts_with(NATIVE_SYS.split(";\ntype Conns").next().unwrap().replace(";\n", "\n").as_str()), "{out}");
    assert!(out.contains("func Make(n: int): Queue"), "{out}");
    std::fs::remove_dir_all(&dir).unwrap();
}
