//! Generated code, compiled and run: corpus/p142.sys.txt's divisions in Rust
//! and Go, which have to give the same results and fail with the same words.
//! Golden files say what vcc writes; this says that it compiles (`1 / 0`,
//! inline, doesn't) and fails instead of crashing.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Each call: a proc, its arguments as both languages write them, and its
/// result, or its error after `!`. A failure names the proc it's in, and each
/// call it came through, so a called proc's name shows twice.
const CALLS: &[(&str, &str, &str)] = &[
    ("Div", "7, 2", "3"),
    ("Div", "-7, 2", "-3"),
    ("Div", "7, 0", "!Div: division by zero: 7 / 0"),
    ("Div", "0, 0", "!Div: division by zero: 0 / 0"),
    ("Rem", "-7, 2", "-1"),
    ("Rem", "-7, 0", "!Rem: division by zero: -7 % 0"),
    ("DivLit", "", "!DivLit: division by zero: 1 / 0"),
    ("RemLit", "", "!RemLit: division by zero: 1 % 0"),
    ("DivByLit", "5", "!DivByLit: division by zero: 5 / 0"),
    ("DivByZeroExpr", "", "!DivByZeroExpr: division by zero: 1 / 0"),
    // The smallest int by -1: computed, by a literal, and all literals.
    ("Div", "-9223372036854775808, -1", "!Div: division overflows: -9223372036854775808 / -1"),
    ("Rem", "-9223372036854775808, -1", "0"),
    ("DivByMinusOne", "-9223372036854775808", "!DivByMinusOne: division overflows: -9223372036854775808 / -1"),
    ("RemByMinusOne", "-9223372036854775808", "0"),
    ("MinDivLit", "", "!MinDivLit: division overflows: -9223372036854775808 / -1"),
    ("MinRemLit", "", "0"),
    // Its neighbours, which fit.
    ("Div", "-9223372036854775807, -1", "9223372036854775807"),
    ("Div", "9223372036854775807, -1", "-9223372036854775807"),
    ("Div", "-9223372036854775808, 1", "-9223372036854775808"),
    ("Div", "-9223372036854775808, 2", "-4611686018427387904"),
    ("Div", "-9223372036854775808, 0", "!Div: division by zero: -9223372036854775808 / 0"),
    ("Div", "0, -1", "0"),
    ("DivByMinusOne", "7", "-7"),
    ("ByLits", "8", "6"),
    ("Floats", "1.0, 0.0", "true"),
    ("Twice", "9, 2, 2", "1"),
    ("Twice", "9, 0, 2", "!Twice: division by zero: 9 / 0"),
    ("Twice", "9, 2, 0", "!Twice: division by zero: 4 / 0"),
    ("Cond", "4, 2", "big"),
    ("Cond", "4, 0", "!Cond: division by zero: 4 / 0"),
    ("LaterCond", "4, 0", "zero"),
    ("LaterCond", "4, 2", "divides"),
    ("And", "4, 2", "true"),
    ("And", "4, 0", "false"),
    ("Or", "3, 2", "false"),
    ("Or", "4, 0", "true"),
    ("AndRuns", "4, 2", "false"),
    ("AndRuns", "4, 0", "!AndRuns: division by zero: 4 / 0"),
    ("OrRuns", "3, 2", "true"),
    ("OrRuns", "4, 0", "!OrRuns: division by zero: 4 % 0"),
    ("AndLeft", "4, 0", "!AndLeft: division by zero: 4 / 0"),
    ("AndNested", "4, 0", "true"),
    ("AndNested", "0, 0", "false"),
    ("InStruct", "4, 0", "!InStruct: division by zero: 4 / 0"),
    ("InArray", "4, 0", "!InArray: division by zero: 4 / 0"),
    ("InMap", "4, 0", "!InMap: division by zero: 4 / 0"),
    ("InVariant", "4, 0", "!InVariant: division by zero: 4 / 0"),
    ("InIndex", "ints, 1", "0"),
    ("InIndex", "ints, 0", "!InIndex: division by zero: 1 / 0"),
    ("InUpdate", "q, 0", "!InUpdate: division by zero: 5 % 0"),
    ("NestedCond", "some, 2", "big"),
    ("NestedCond", "some, 0", "!NestedCond: division by zero: 6 / 0"),
    ("Arg", "4, 0", "!Arg: division by zero: 4 / 0"),
    ("CallArg", "4, 0", "!CallArg: division by zero: 4 / 0"),
    ("Each", "ints, 2", "3"),
    ("Each", "ints, 0", "!Each: division by zero: 4 / 0"),
    // Only one element fails: with more, which is reported is up to timing.
    ("EachBody", "ints, 100", "!EachBody: division by zero: 100 / 0"),
    ("SpawnArg", "4, 2", "2"),
    ("SpawnArg", "4, 0", "!SpawnArg: division by zero: 4 / 0"),
    ("DetachArg", "4, 3", "1"),
    ("DetachArg", "4, 0", "!DetachArg: division by zero: 4 % 0"),
    ("SpawnBranch", "4, 0", "!Div: Div: division by zero: 4 / 0"),
    ("Outer", "4, 0", "!Div: Div: division by zero: 4 / 0"),
];

/// p142 as a project of its own, built by vcc for one backend.
fn project(backend: &str, manifest: &str, files: &[(&str, String)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vcc-run-{backend}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let sys = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/corpus/p142.sys.txt");
    let all = [("vandorf.toml", format!("[project]\nname = \"t\"\nsources = [\"sys\"]\n{manifest}")), ("sys/a.sys", std::fs::read_to_string(sys).unwrap())];
    for (path, text) in all.iter().chain(files) {
        let p = dir.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    output(Command::new(env!("CARGO_BIN_EXE_vcc")).args(["build", "-C"]).arg(&dir));
    dir
}

/// A command's stdout; it has to succeed.
fn output(cmd: &mut Command) -> String {
    let out = cmd.output().unwrap_or_else(|e| panic!("{cmd:?}: {e}"));
    assert!(out.status.success(), "{cmd:?}: {}\n{}", out.status, String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap()
}

/// Checks a program's output, a line per call.
fn check(got: &str) {
    let got: Vec<&str> = got.lines().collect();
    assert_eq!(got.len(), CALLS.len(), "{got:#?}");
    for ((proc, args, want), got) in CALLS.iter().zip(got) {
        assert_eq!(got, *want, "{proc}({args})");
    }
}

fn snake(name: &str) -> String {
    name.chars().enumerate().map(|(i, c)| if i > 0 && c.is_uppercase() { format!("_{}", c.to_lowercase()) } else { c.to_lowercase().to_string() }).collect()
}

#[test]
fn rust_divides() {
    run_rust("debug", &[]);
}

/// Release builds don't check arithmetic as debug ones do.
#[test]
fn rust_divides_in_release() {
    run_rust("release", &["--release"]);
}

fn run_rust(profile: &str, flags: &[&str]) {
    let calls: String = CALLS.iter().map(|(p, args, _)| format!("    show(app::run_{}({args}));\n", snake(p))).collect();
    // Results that aren't text or a number are only made by calls that fail.
    let main = format!(
        "mod app;
use app::types;

trait Show {{ fn show(&self) -> String {{ String::new() }} }}
impl Show for i64 {{ fn show(&self) -> String {{ self.to_string() }} }}
impl Show for bool {{ fn show(&self) -> String {{ self.to_string() }} }}
impl Show for types::Str {{ fn show(&self) -> String {{ self.to_string() }} }}
impl Show for types::Q {{}}
impl Show for types::V {{}}
impl<T> Show for types::List<T> {{}}
impl<K, V> Show for types::Map<K, V> {{}}

fn show<T: Show>(r: Result<T, app::Error>) {{
    match r {{
        Ok(v) => println!(\"{{}}\", v.show()),
        Err(e) => println!(\"!{{e}}\"),
    }}
}}

fn main() {{
    let ints = types::List::from(vec![8, 0]);
    let q = types::Q {{ q: 5, all: types::List::from(vec![]) }};
    let some = types::V::Some(6);
{}}}
",
        calls.replace("(ints,", "(ints.clone(),").replace("(q,", "(q.clone(),").replace("(some,", "(some.clone(),")
    );
    let cargo_toml = "[package]\nname = \"t\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n[workspace]\n";
    let dir = project(&format!("rust-{profile}"), "[rust]\nout = \"rs/src/app\"\n", &[("rs/Cargo.toml", cargo_toml.into()), ("rs/src/main.rs", main)]);
    let got = output(Command::new(env!("CARGO")).args(["run", "-q", "--offline"]).args(flags).current_dir(dir.join("rs")).env("CARGO_TARGET_DIR", dir.join("target")));
    check(&got);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Needs Go, and says so and passes without it.
#[test]
fn go_divides() {
    if Command::new("go").arg("version").output().is_err() {
        eprintln!("skipped: go isn't installed");
        return;
    }
    let calls: String = CALLS.iter().map(|(p, args, _)| format!("\tshow(app.Run{p}({}))\n", ["ctx", args].iter().filter(|a| !a.is_empty()).copied().collect::<Vec<_>>().join(", "))).collect();
    let main = format!(
        "package main

import (
	\"context\"
	\"fmt\"

	\"t/app\"
	\"t/app/types\"
)

func show[T any](v T, err error) {{
	if err != nil {{
		fmt.Println(\"!\" + err.Error())
		return
	}}
	fmt.Println(v)
}}

func main() {{
	ctx := context.Background()
	ints := []int{{8, 0}}
	q := types.Q{{Q: 5}}
	some := types.V{{Tag: \"Some\", Some: 6}}
{calls}}}
"
    );
    let dir = project("go", "[go]\nout = \"go/app\"\n", &[("go/go.mod", "module t\n\ngo 1.23\n".into()), ("go/main.go", main)]);
    let got = output(Command::new("go").args(["run", "."]).current_dir(dir.join("go")));
    check(&got);
    std::fs::remove_dir_all(&dir).unwrap();
}
