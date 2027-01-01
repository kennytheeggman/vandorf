//! vcc's IDE (../sys/ide), through its server's routes: each to its own
//! proc. Routes, auth, compile.

use vcc::vcc::http;

struct Res {
    status: u16,
    headers: Vec<(String, String)>,
    body: String,
}

impl Res {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
}

/// The response for a request, as the server routes it; 404 for a route it
/// doesn't have, as the server answers.
fn req(method: &str, path: &str, query: &[(&str, &str)], headers: &[(&str, &str)], body: &str) -> Res {
    let r = http::Request {
        method: method.into(),
        path: path.into(),
        query: query.iter().map(|(k, x)| format!("{k}={x}")).collect::<Vec<_>>().join("&"),
        headers: headers.iter().map(|(k, x)| (k.to_lowercase(), x.to_string())).collect(),
        body: body.into(),
    };
    match http::handle_ide(&r) {
        Some(r) => Res { status: r.status, headers: r.headers, body: String::from_utf8(r.body).unwrap() },
        None => Res { status: 404, headers: vec![], body: String::new() },
    }
}

#[test]
fn serves_pages_with_the_token_and_guards_writes() {
    // The source directory is the working directory: the crate's.
    let page = req("GET", "/viewer", &[], &[], "");
    assert_eq!(page.status, 200);
    assert!(!page.body.contains("__VANDORF_TOKEN__") && page.header("Cache-Control") == Some("no-store"));
    let save = req("POST", "/api/save", &[], &[("host", "127.0.0.1:8080")], r#"{"path": "x.sys", "source": ""}"#);
    assert_eq!((save.status, save.body.as_str()), (403, r#"{"error":"forbidden: missing or wrong session token","ok":false}"#));
    // Called in-process, not listening anywhere: not on a loopback address,
    // so no terminals.
    let term = req("GET", "/api/term/list", &[], &[("host", "127.0.0.1")], "");
    assert_eq!((term.status, term.body.as_str()), (400, r#"{"error":"terminals are off: the IDE isn't listening on a loopback address","ok":false}"#));
    assert_eq!(req("GET", "/nope", &[], &[], "").status, 404);
}

#[test]
fn reads_sources_and_compiles() {
    let src = req("GET", "/api/source", &[("path", "src/lib.rs")], &[], "");
    assert_eq!(src.status, 200);
    assert!(src.body.starts_with(r#"{"ok":true,"path":"src/lib.rs","source":"#), "{}", src.body);
    let esc = req("GET", "/api/source", &[("path", "../../../../../etc/passwd")], &[], "");
    assert_eq!(esc.status, 400);
    let c = req("POST", "/api/compile", &[], &[], r#"{"source": "proc Main(n: int): int { func A(n: int): int; Main -> A(n = this.n); A -> id(this + 1); }"}"#);
    assert_eq!(c.status, 200);
    assert!(c.body.contains(r#""grids":1"#) && c.body.contains(r#""ok":true"#) && c.body.contains(r#""signature""#) == false, "{}", &c.body[..200]);
    let e = req("POST", "/api/compile", &[], &[], r#"{"source": "proc P(): int { func A(): string; P -> A(); }"}"#);
    assert!(e.body.contains(r#""diagnostics":[{"file":"<editor>","from":{"ch":5,"line":0},"here":true,"msg":"P.A ends proc P but returns string, expected int""#), "{}", e.body);
}

#[test]
fn overview_shows_each_servers_command_line() {
    // A project under the working directory, so the IDE serves it.
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("ide-overview");
    std::fs::create_dir_all(dir.join("sys")).unwrap();
    std::fs::write(dir.join("sys/a.sys"), "// Runs a command.\nproc Cli(argv: []string): void { func Out(argv: []string): void; Cli -> Out(argv = this.argv); }\nproc Page(n: int): int { func A(n: int): int; Page -> A(n = this.n); }\n").unwrap();
    std::fs::write(
        dir.join("vandorf.toml"),
        "[project]\nname = \"o\"\nsources = [\"sys\"]\n[go]\nout = \"go/app\"\n[rust]\nout = \"rs/src/app\"\n\
         [http.web]\naddr = \"127.0.0.1:1\"\ncli = \"Cli\"\nroutes = { \"GET /p\" = \"Page\" }\n\
         [http.api]\naddr = \"127.0.0.1:2\"\nrust = \"bin/apid.rs\"\n",
    )
    .unwrap();
    let cwd = std::env::current_dir().unwrap();
    let rel = dir.strip_prefix(dunce::canonicalize(&cwd).unwrap()).or_else(|_| dir.strip_prefix(&cwd)).unwrap();
    let res = req("GET", "/api/project", &[("dir", rel.to_str().unwrap())], &[], "");
    assert_eq!(res.status, 200, "{}", res.body);
    let b = &res.body;
    // A server with a cli: its executable, and the proc a command runs.
    assert!(b.contains(r#""exe":"web""#) && b.contains(r#""go":"go/cmd/web""#) && b.contains(r#""rust":"bin/web.rs""#), "{b}");
    assert!(b.contains(r#""cli":"Cli","cli_at":{"doc":"Runs a command.","line":1,"path":"target/tmp/ide-overview/sys/a.sys"}"#), "{b}");
    // Without: its executable named after its Rust bin.
    assert!(b.contains(r#""exe":"apid""#) && b.contains(r#""cli":null,"cli_at":null"#), "{b}");
}

#[test]
fn says_which_language_each_implementation_is_in() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("ide-labels");
    std::fs::create_dir_all(dir.join("sys")).unwrap();
    let rel = dir.strip_prefix(std::env::current_dir().unwrap()).unwrap().join("sys/a.sys");
    let compile = |langs: &str, refs: &str| {
        std::fs::write(dir.join("vandorf.toml"), format!("[project]\nname = \"l\"\nsources = [\"sys\"]\n{langs}")).unwrap();
        std::fs::write(dir.join("sys/a.sys"), format!("proc P(): int {{ func F(): int = {refs}; P -> F(); }}")).unwrap();
        let body = serde_json::json!({ "path": rel.to_str().unwrap(), "previews": false }).to_string();
        let v: serde_json::Value = serde_json::from_str(&req("POST", "/api/compile", &[], &[], &body).body).unwrap();
        v
    };
    let imps = |v: &serde_json::Value| -> Vec<(serde_json::Value, serde_json::Value)> {
        v["symbols"]["nodes"]["P.F"]["imps"].as_array().unwrap_or_else(|| panic!("{v}")).iter().map(|i| (i["label"].clone(), i["lang"].clone())).collect()
    };
    let (go, rust) = ("[go]\nout = \"go/app\"\n", "[rust]\nout = \"rs/src/app\"\n");
    let none = serde_json::Value::Null;
    // By label; by the project's only language; by extension, for now.
    assert_eq!(imps(&compile(&format!("{go}{rust}"), r#"go: "x.h:F", c: "x.c:f""#)), [("go".into(), "go".into()), ("c".into(), "c".into())]);
    assert_eq!(imps(&compile(rust, r#""x.h:f""#)), [(none.clone(), "rust".into())]);
    assert_eq!(imps(&compile(&format!("{go}{rust}"), r#""a.go:F", "a.rs:f""#)), [(none.clone(), "go".into()), (none, "rust".into())]);
    // What check says is wrong, the IDE does.
    let v = compile(rust, r#""a.go:F", "a.rs:f""#);
    assert!(v["ok"] == false && v["diagnostics"][0]["msg"].as_str().unwrap().contains("2 references for rust"), "{v}");
}

#[test]
fn terminal_frame_is_inert_until_the_standalone_ide_mounts_it() {
    for query in [&[][..], &[("embedded", "1")][..]] {
        let page = req("GET", "/", query, &[], "");
        assert_eq!(page.status, 200);
        assert!(page.body.contains(r#"<template id="terminalTemplate"><iframe id="terminal" src="/terminal" title="Terminal"></iframe></template>"#));
        assert_eq!(page.body.matches(r#"src="/terminal""#).count(), 1);
    }
    let terminal = req("GET", "/terminal", &[], &[], "");
    assert_eq!(terminal.status, 200);
    assert!(terminal.body.contains("/api/term"));
}

/// A new directory for a test, under the source directory, and its path
/// relative to that.
fn workspace(name: &str) -> (std::path::PathBuf, String) {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dunce::canonicalize(&dir).unwrap();
    let cwd = dunce::canonicalize(std::env::current_dir().unwrap()).unwrap();
    let rel = dir.strip_prefix(&cwd).unwrap().to_string_lossy().replace('\\', "/");
    (dir, rel)
}

/// The session's token, as the pages carry it.
fn token() -> String {
    let page = req("GET", "/file", &[], &[], "").body;
    let at = page.find("TOKEN = '").unwrap() + "TOKEN = '".len();
    page[at..].split('\'').next().unwrap().to_string()
}

fn save_with(token: &str, path: &str, source: &str) -> Res {
    let body = serde_json::json!({ "path": path, "source": source }).to_string();
    req("POST", "/api/save", &[], &[("x-vandorf-token", token)], &body)
}

#[test]
fn saves_existing_text_files_with_the_token() {
    let (dir, rel) = workspace("ide-save");
    for name in ["impl.rs", "impl.go", "notes.md", "conf.toml", "page.html", "a.sys", "Makefile"] {
        std::fs::write(dir.join(name), "old\n").unwrap();
        let path = format!("{rel}/{name}");
        // Without the token, or with a wrong one, nothing is written.
        assert_eq!(req("POST", "/api/save", &[], &[], &format!(r#"{{"path": "{path}", "source": "x"}}"#)).status, 403);
        assert_eq!(save_with("0123456789abcdef", &path, "x").status, 403);
        assert_eq!(std::fs::read_to_string(dir.join(name)).unwrap(), "old\n");
        let ok = save_with(&token(), &path, "new é\r\n");
        assert_eq!((ok.status, ok.body), (200, format!(r#"{{"bytes":8,"ok":true,"path":"{path}"}}"#)));
        assert_eq!(std::fs::read_to_string(dir.join(name)).unwrap(), "new é\r\n");
    }
    // Only files that exist.
    let none = save_with(&token(), &format!("{rel}/new.rs"), "x");
    assert_eq!(none.status, 400, "{}", none.body);
    assert!(!dir.join("new.rs").exists());
    let folder = save_with(&token(), &rel, "x");
    assert!(folder.status == 400 && folder.body.contains("not a file"), "{}", folder.body);
}

#[test]
fn saves_nothing_outside_the_source_directory() {
    let (dir, rel) = workspace("ide-escape");
    let out = std::env::temp_dir().join(format!("vandorf-ide-escape-{}", std::process::id()));
    std::fs::create_dir_all(&out).unwrap();
    let out = dunce::canonicalize(&out).unwrap();
    std::fs::write(out.join("secret.txt"), "old").unwrap();
    let up = "../".repeat(dir.components().count() + 1);
    let mut paths = vec![format!("{rel}/{up}{}", out.join("secret.txt").to_string_lossy().trim_start_matches('/'))];
    #[cfg(unix)]
    {
        // Through a symlink to the file, and one to its directory.
        std::os::unix::fs::symlink(out.join("secret.txt"), dir.join("link.txt")).unwrap();
        std::os::unix::fs::symlink(&out, dir.join("linked")).unwrap();
        paths.push(format!("{rel}/link.txt"));
        paths.push(format!("{rel}/linked/secret.txt"));
    }
    for p in &paths {
        let r = save_with(&token(), p, "new");
        assert!(r.status == 400 && r.body.contains("escapes source directory"), "{p}: {}", r.body);
        let r = req("GET", "/api/source", &[("path", p)], &[], "");
        assert!(r.status == 400 && r.body.contains("escapes source directory"), "{p}: {}", r.body);
    }
    assert_eq!(std::fs::read_to_string(out.join("secret.txt")).unwrap(), "old");
    std::fs::remove_dir_all(&out).unwrap();
}

#[test]
fn saves_a_manifest_only_if_its_valid() {
    let (dir, rel) = workspace("ide-manifest");
    let (good, better) = ("[project]\nname = \"m\"\n", "[project]\nname = \"n\"\n");
    std::fs::write(dir.join("vandorf.toml"), good).unwrap();
    let mut names = vec!["vandorf.toml"];
    #[cfg(unix)]
    {
        // Under another name, it's still the manifest.
        std::os::unix::fs::symlink(dir.join("vandorf.toml"), dir.join("alias.txt")).unwrap();
        names.push("alias.txt");
    }
    for name in names {
        for bad in ["[project\n", "[project]\nnope = 1\n"] {
            let r = save_with(&token(), &format!("{rel}/{name}"), bad);
            assert!(r.status == 400 && r.body.contains("invalid manifest, not saved"), "{}", r.body);
            assert_eq!(std::fs::read_to_string(dir.join("vandorf.toml")).unwrap(), good);
        }
    }
    assert_eq!(save_with(&token(), &format!("{rel}/vandorf.toml"), better).status, 200);
    assert_eq!(std::fs::read_to_string(dir.join("vandorf.toml")).unwrap(), better);
}

#[test]
fn says_a_file_is_binary_or_too_large() {
    let (dir, rel) = workspace("ide-binary");
    let large = vec![b'a'; (2 << 20) + 1];
    for (name, bytes, why) in [
        ("nul.dat", &b"a\0b"[..], "a binary file, not text"),
        ("latin1.txt", &b"caf\xe9"[..], "a binary file, not text"),
        ("large.txt", &large[..], "too large to open: 2.0 MB, and the limit is 2 MB"),
    ] {
        std::fs::write(dir.join(name), bytes).unwrap();
        let path = format!("{rel}/{name}");
        let r = req("GET", "/api/source", &[("path", &path)], &[], "");
        assert!(r.status == 400 && r.body.contains(why), "{name}: {}", r.body);
        // Nor is it overwritten.
        let r = save_with(&token(), &path, "x");
        assert!(r.status == 400 && r.body.contains(why), "{name}: {}", r.body);
        assert_eq!(std::fs::read(dir.join(name)).unwrap(), bytes);
    }
    // Nor does a file grow past what can be opened again.
    std::fs::write(dir.join("small.txt"), "a").unwrap();
    let r = save_with(&token(), &format!("{rel}/small.txt"), &"a".repeat((2 << 20) + 1));
    assert!(r.status == 400 && r.body.contains("too large to save"), "{}", &r.body[..200.min(r.body.len())]);
    assert_eq!(std::fs::read_to_string(dir.join("small.txt")).unwrap(), "a");
}

#[test]
fn lists_the_files_that_arent_sys() {
    let tree: serde_json::Value = serde_json::from_str(&req("GET", "/api/tree", &[], &[], "").body).unwrap();
    let others: Vec<&str> = tree["others"].as_array().unwrap().iter().map(|p| p.as_str().unwrap()).collect();
    assert!(others.contains(&"Cargo.toml") && others.contains(&"src/lib.rs") && others.contains(&"tests/ide.rs"), "{others:?}");
    assert!(!others.iter().any(|p| p.starts_with("target/") || p.ends_with(".sys")), "{others:?}");
}

#[test]
fn names_the_base_a_diff_compares_with() {
    // A revision resolves to its commit; one that could be read as an
    // option is no revision, so there's no base.
    let head = req("GET", "/api/base", &[("rev", "HEAD")], &[], "");
    assert_eq!(head.status, 200);
    let base = head.body.split(r#""base":""#).nth(1).and_then(|r| r.split('"').next()).unwrap_or("");
    assert!(base.len() == 40 && base.bytes().all(|b| b.is_ascii_hexdigit()), "{}", head.body);
    let opt = req("GET", "/api/base", &[("rev", "--all")], &[], "");
    assert!(opt.body.contains(r#""base":"""#), "{}", opt.body);
    let d = req("POST", "/api/diff", &[], &[], r#"{"path": "x.sys", "source": "", "base": "--all"}"#);
    assert!(d.body.contains(r#""nobase":true"#) && d.body.contains(r#""ok":false"#), "{}", d.body);
    assert!(req("POST", "/api/diff", &[], &[], "{}").body.contains(r#"provide \"path\""#));
}

/// Each change outside the diagrams says where the IDE opens it: a type at
/// its declaration in the new text, a removed one where it was.
#[test]
fn places_a_diffs_changes_outside_the_diagrams() {
    // A file outside a project, diffed alone against its commit.
    let path = "tests/corpus/diff/types.new.sys.txt";
    let old = std::fs::read_to_string(path).unwrap();
    let gone = old.lines().position(|l| l.starts_with("type Ids")).unwrap();
    let mut lines: Vec<&str> = old.lines().filter(|l| !l.starts_with("type Ids") && !l.starts_with("proc P(")).collect();
    lines.truncate(gone + 2);
    lines.extend(["", "// Added.", "type Added = int;"]);
    let body = serde_json::json!({ "path": path, "source": lines.join("\n"), "base": "HEAD" }).to_string();
    let d: serde_json::Value = serde_json::from_str(&req("POST", "/api/diff", &[], &[], &body).body).unwrap();
    let at = |name: &str| {
        let all = d["diff"]["outside"].as_array().unwrap_or_else(|| panic!("{d}"));
        let o = all.iter().find(|o| o["name"] == name).unwrap_or_else(|| panic!("{name}: {d}"));
        assert_eq!(o["at"]["path"], "types.new.sys.txt", "{o}");
        o["at"]["line"].as_u64().unwrap() as usize
    };
    assert_eq!(at("Ids"), gone);
    assert_eq!(at("Added"), lines.len() - 1);
}

#[test]
fn reads_a_file_at_the_base() {
    // The source directory is this repository's rs/, so HEAD's files there
    // are the base's.
    let get = |path: &str| {
        let r = req("GET", "/api/base/file", &[("path", path), ("rev", "HEAD")], &[], "");
        (r.status, serde_json::from_str::<serde_json::Value>(&r.body).unwrap())
    };
    let git = std::process::Command::new("git").args(["show", "HEAD:./src/lib.rs"]).output().unwrap();
    let (status, old) = get("src/lib.rs");
    assert_eq!(status, 200);
    assert!(old["ok"] == true && old["exists"] == true && old["here"] == true, "{old}");
    assert_eq!(old["source"].as_str().unwrap().as_bytes(), git.stdout);
    // One added since: in the working tree, not at the base.
    let (dir, rel) = workspace("ide-base-file");
    std::fs::write(dir.join("new.txt"), "a\n").unwrap();
    let (_, new) = get(&format!("{rel}/new.txt"));
    assert!(new["ok"] == true && new["exists"] == false && new["here"] == true && new["source"] == "", "{new}");
    // In neither.
    let (_, none) = get("src/no-such-file.rs");
    assert!(none["ok"] == true && none["exists"] == false && none["here"] == false, "{none}");
    // Nothing outside the source directory, though it's in the repository,
    // there now or not.
    for out in ["../vandorf.toml", "../no-such-file", "src/../../vandorf.toml", "/etc/no-such-file"] {
        assert_eq!(get(out).0, 400, "{out}");
    }
    assert!(req("GET", "/api/base/file", &[], &[], "").body.contains("missing ?path="));
    let opt = req("GET", "/api/base/file", &[("path", "src/lib.rs"), ("rev", "--all")], &[], "");
    assert!(opt.body.contains(r#""nobase":true"#), "{}", opt.body);
}

#[test]
fn lists_the_files_changed_since_the_base() {
    let (dir, _) = workspace("ide-base-changes");
    let git = |args: &[&str]| {
        let ok = std::process::Command::new("git").arg("-C").arg(&dir).args(["-c", "user.name=t", "-c", "user.email=t@t"]).args(args).output().unwrap();
        assert!(ok.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&ok.stderr));
    };
    let write = |p: &str, text: &str| {
        std::fs::create_dir_all(dir.join(p).parent().unwrap()).unwrap();
        std::fs::write(dir.join(p), text).unwrap();
    };
    git(&["init", "-q"]);
    for p in ["in/same.txt", "in/committed.rs", "in/edited.md", "in/gone.txt", "in/untracked.txt", "out.txt"] {
        write(p, "a\n");
    }
    write(".gitignore", "*.log\n");
    git(&["add", "."]);
    git(&["commit", "-qm", "base"]);
    git(&["tag", "base"]);
    // Committed since, edited, deleted, new, no longer tracked, ignored; and
    // one outside the directory.
    write("in/committed.rs", "b\n");
    git(&["commit", "-qam", "more"]);
    write("in/edited.md", "b\n");
    write("in/new \u{e9}.txt", "b\n");
    write("in/x.log", "b\n");
    write("out.txt", "b\n");
    std::fs::remove_file(dir.join("in/gone.txt")).unwrap();
    git(&["rm", "-q", "--cached", "in/untracked.txt"]);
    // An IDE of its own there: this one serves the crate's directory.
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let addr = format!("127.0.0.1:{port}");
    let mut ide = std::process::Command::new(env!("CARGO_BIN_EXE_ide")).args(["--addr", &addr]).current_dir(dir.join("in")).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().unwrap();
    let mut res = String::new();
    for _ in 0..100 {
        use std::io::{Read, Write};
        if let Ok(mut c) = std::net::TcpStream::connect(&addr) {
            write!(c, "GET /api/base/changes?rev=base HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n").unwrap();
            let _ = c.read_to_string(&mut res);
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let _ = ide.kill();
    let _ = ide.wait();
    let json: serde_json::Value = serde_json::from_str(res.split_once("\r\n\r\n").unwrap_or_default().1).unwrap_or_else(|e| panic!("{e}: {res}"));
    let want = [("committed.rs", "changed"), ("edited.md", "changed"), ("gone.txt", "deleted"), ("new \u{e9}.txt", "added"), ("untracked.txt", "changed")];
    assert_eq!(json["files"], serde_json::json!(want.map(|(path, status)| serde_json::json!({ "path": path, "status": status }))));
    // The route, on this repository.
    let r = req("GET", "/api/base/changes", &[("rev", "HEAD")], &[], "");
    assert!(r.status == 200 && r.body.contains(r#""files":["#), "{}", r.body);
}

#[test]
fn diffs_the_gallerys_pairs() {
    let g = req("GET", "/api/diff/gallery", &[("dir", "tests/corpus/diff")], &[], "");
    assert_eq!(g.status, 200);
    let cases = std::fs::read_dir("tests/corpus/diff").unwrap().filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().ends_with(".old.sys.txt")).count();
    assert!(cases > 0 && g.body.matches(r#""name":"#).count() >= cases, "{}", &g.body[..200.min(g.body.len())]);
    assert!(g.body.contains(r#""name":"rewire""#) && g.body.contains(r#""diff":{"#), "{}", &g.body[..200.min(g.body.len())]);
    assert_eq!(req("GET", "/api/diff/gallery", &[("dir", "../..")], &[], "").status, 400);
}
