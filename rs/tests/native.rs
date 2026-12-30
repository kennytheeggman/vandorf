//! Native types, really run: golden files can't show that generated code
//! compiles with a type that has only what the contract asks, or that copies
//! of a handle share it. Builds small projects with vcc, cargo and go (Go's
//! are skipped where go isn't installed), each with a time limit, so a
//! deadlock fails instead of hanging.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn project(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vcc-native-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for (path, text) in files {
        let p = dir.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    dir
}

/// Runs a command in dir: whether it succeeded, and its stdout and stderr.
/// Fails if it takes longer than limit.
fn run(dir: &Path, limit: u64, program: &str, args: &[&str]) -> (bool, String) {
    let log = dir.join("out.log");
    let out = std::fs::File::create(&log).unwrap();
    let mut child = Command::new(program)
        .args(args)
        .current_dir(dir)
        .env("CARGO_TARGET_DIR", dir.join("target"))
        .stdin(Stdio::null())
        .stdout(out.try_clone().unwrap())
        .stderr(out)
        .spawn()
        .unwrap();
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return (status.success(), std::fs::read_to_string(&log).unwrap());
        }
        if start.elapsed() > Duration::from_secs(limit) {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("{program} {args:?} still ran after {limit} s:\n{}", std::fs::read_to_string(&log).unwrap());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn ok(dir: &Path, limit: u64, program: &str, args: &[&str]) -> String {
    let (ok, out) = run(dir, limit, program, args);
    assert!(ok, "{program} {args:?} failed:\n{out}");
    out
}

const VCC: &str = env!("CARGO_BIN_EXE_vcc");
const CARGO: &str = "[package]\nname = \"queue\"\nversion = \"0.0.0\"\nedition = \"2024\"\n";

fn has_go() -> bool {
    let found = Command::new("go").arg("version").output().is_ok_and(|o| o.status.success());
    if !found {
        eprintln!("skipped: go isn't installed");
    }
    found
}

/// The code of docs/native-types.md's example: the block after the line that
/// starts with `path`.
fn documented(path: &str) -> String {
    let doc = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/native-types.md")).unwrap();
    let after = &doc[doc.find(&format!("\n`{path}`")).unwrap_or_else(|| panic!("no {path} in the docs"))..];
    let code = &after[after.find("```").unwrap()..];
    let code = &code[code.find('\n').unwrap() + 1..];
    code[..code.find("```").unwrap()].to_string()
}

#[test]
fn the_documented_queue_runs() {
    let manifest = "[project]\nname = \"queue\"\nsources = [\"sys\"]\n[rust]\nout = \"rs/src/app\"\n[go]\nout = \"go/app\"\n[bin.sum]\nentry = \"Main\"\n";
    let (sys, go, rs) = (documented("sys/queue.sys"), documented("go/queue/queue.go"), documented("rs/src/queue.rs"));
    let dir = project("queue", &[
        ("vandorf.toml", manifest),
        ("sys/queue.sys", &*sys),
        ("rs/Cargo.toml", CARGO),
        ("rs/src/lib.rs", "pub mod app;\npub mod queue;\n"),
        ("rs/src/queue.rs", &*rs),
        ("go/go.mod", "module example.com/queue\n\ngo 1.22\n"),
        ("go/queue/queue.go", &*go),
    ]);
    let out = ok(&dir, 20, VCC, &["build"]);
    assert!(!out.contains("warning") && !out.contains("note"), "{out}");
    // 20,000 numbers through a queue with room for 4, to two consumers.
    ok(&dir, 120, "cargo", &["build", "--offline", "--quiet", "--manifest-path", "rs/Cargo.toml"]);
    let bin = dir.join("target/debug/sum");
    assert_eq!(ok(&dir, 30, bin.to_str().unwrap(), &["20000"]), "200010000\n");
    if has_go() {
        let out = ok(&dir, 120, "go", &["build", "-C", "go", "-race", "-o", "sum", "./cmd/sum"]);
        assert_eq!(out, "");
        assert_eq!(ok(&dir, 30, dir.join("go/sum").to_str().unwrap(), &["20000"]), "200010000\n");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The corpus's program with a native value in every place one can go.
const PLACES: &str = include_str!("corpus/native.sys.txt");

/// Types with only the traits the contract asks for: no Debug, no ==.
const DB_RS: &str = r#"use crate::app::types;
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub struct Conn(Arc<Mutex<i64>>);
pub type Table = std::collections::BTreeMap<String, Conn>;

pub fn open(path: types::Str) -> Result<Conn, String> {
    Ok(Conn(Arc::new(Mutex::new(path.len() as i64))))
}
pub fn count(conn: &Conn, table: types::Str) -> Result<i64, String> {
    let mut n = conn.0.lock().unwrap();
    *n += table.len() as i64;
    Ok(*n)
}
pub fn move_all(from: &types::Conn, to: &Conn) -> Result<(), String> {
    if !Arc::ptr_eq(&from.0, &to.0) {
        return Err("Pick gives the first of more, a handle to the same".into());
    }
    Ok(())
}
pub fn all(conns: types::Conns) -> Result<i64, String> {
    Ok(conns.iter().map(|c| *c.0.lock().unwrap()).sum())
}
"#;

const QUEUE_RS: &str = r#"use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub struct Queue(Arc<Mutex<Vec<i64>>>);

pub fn make(size: i64) -> Result<Queue, String> {
    Ok(Queue(Arc::new(Mutex::new(Vec::with_capacity(size as usize)))))
}
pub fn send(queue: &Queue, item: i64) -> Result<(), String> {
    queue.0.lock().unwrap().push(item);
    Ok(())
}
"#;

const DB_GO: &str = r#"package db

import (
	"context"
	"database/sql"

	"example.com/app/app/types"
)

func Open(ctx context.Context, path string) (*sql.DB, error)                { return &sql.DB{}, nil }
func Count(ctx context.Context, conn *sql.DB, table string) (int, error)    { return len(table), nil }
func Move(ctx context.Context, from, to *sql.DB) error                      { return nil }
func All(ctx context.Context, conns types.Conns) (int, error)               { return len(conns), nil }
"#;

const QUEUE_GO: &str = r#"package queue

import "context"

func Make(ctx context.Context, size int) (chan int, error) { return make(chan int, size), nil }
func Send(ctx context.Context, queue chan int, item int) error {
	queue <- item
	return nil
}
"#;

const PLACES_MANIFEST: &str = "[project]\nname = \"app\"\nsources = [\"sys\"]\n[rust]\nout = \"rs/src/app\"\n[go]\nout = \"go/app\"\n[bin.places]\nentry = \"Places\"\n[http.web]\naddr = \"127.0.0.1:0\"\nroutes = { \"GET /hi\" = \"Hi\" }\n";

/// The corpus program as a project: its files moved to where it is.
fn places(name: &str, db_rs: &str) -> PathBuf {
    let sys = PLACES
        .replace("\"../db/", "\"../go/db/")
        .replace("\"../queue/", "\"../go/queue/")
        .replace("rust: \"db.rs", "rust: \"../rs/src/db.rs");
    project(name, &[
        ("vandorf.toml", PLACES_MANIFEST),
        ("sys/places.sys", &sys),
        ("rs/Cargo.toml", &CARGO.replace("queue", "places")),
        ("rs/src/lib.rs", "pub mod app;\npub mod db;\n"),
        ("rs/src/db.rs", db_rs),
        // Outside the crate, so mounted in the module.
        ("native/queue.rs", QUEUE_RS),
        ("rs/tests/debug.rs", "#[test]\nfn prints() {\n    let conn = places::db::open(\"a\".into()).unwrap();\n    let got = places::app::types::Got::Many(places::app::types::GotMany { conns: vec![conn.clone()].into(), n: 1 });\n    assert_eq!(format!(\"{got:?}\"), \"Many(GotMany { conns: <native>, n: 1 })\");\n    assert_eq!(format!(\"{:?}\", places::app::types::Got::Opened(conn)), \"Opened(<native>)\");\n    assert_eq!(format!(\"{:?}\", places::app::types::Got::Closed), \"Closed\");\n}\n"),
        ("go/go.mod", "module example.com/app\n\ngo 1.22\n"),
        ("go/db/db.go", DB_GO),
        ("go/queue/queue.go", QUEUE_GO),
    ])
}

#[test]
fn a_native_value_goes_everywhere() {
    let dir = places("places", DB_RS);
    let out = ok(&dir, 20, VCC, &["build"]);
    assert!(!out.contains("warning"), "{out}");
    std::thread::scope(|s| {
        s.spawn(|| {
            ok(&dir, 120, "cargo", &["test", "--offline", "--quiet", "--manifest-path", "rs/Cargo.toml"]);
        });
        s.spawn(|| {
            if has_go() {
                let log = dir.join("go");
                assert_eq!(ok(&log, 120, "go", &["vet", "./app/...", "./db/...", "./queue/...", "./cmd/..."]), "");
            }
        });
    });
    // Its copies are of one value.
    let bin = dir.join("target/debug/places");
    ok(&dir, 20, bin.to_str().unwrap(), &["abc"]);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A type that isn't Clone, or can't be shared between threads, doesn't
/// compile, and the error shows what generated code needs.
#[test]
fn rust_types_must_be_clone_and_sync() {
    let sys = "type T = rust: \"../rs/src/t.rs:T\";\nfunc Make(): T = rust: \"../rs/src/t.rs:make\";\nproc P(): int {\n\tP -> Make();\n\tMake -> id(1);\n}\n";
    for (name, decl, missing) in [
        ("clone", "pub struct T(pub i64);", "Clone"),
        ("sync", "#[derive(Clone)]\npub struct T(pub std::rc::Rc<i64>);", "cannot be s"),
    ] {
        let value = if name == "clone" { "T(1)" } else { "T(std::rc::Rc::new(1))" };
        let dir = project(name, &[
            ("vandorf.toml", "[project]\nname = \"t\"\nsources = [\"sys\"]\n[rust]\nout = \"rs/src/app\"\n"),
            ("sys/t.sys", sys),
            ("rs/Cargo.toml", CARGO),
            ("rs/src/lib.rs", "pub mod app;\npub mod t;\n"),
            ("rs/src/t.rs", &format!("{decl}\npub fn make() -> Result<T, String> {{ Ok({value}) }}\n")),
        ]);
        ok(&dir, 20, VCC, &["build"]);
        let (built, out) = run(&dir, 120, "cargo", &["check", "--offline", "--manifest-path", "rs/Cargo.toml"]);
        assert!(!built && out.contains(missing) && out.contains("native::<T>()"), "{out}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
