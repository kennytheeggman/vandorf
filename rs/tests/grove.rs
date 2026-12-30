//! grove, the idea tree (../src/grove), through its server's routes, on a
//! repository made for the test: pages, ideas from git and their metadata,
//! branching, layouts, discarding and restoring, interiors' manifests, and
//! the guards on writes and terminals.

use std::path::{Path, PathBuf};
use std::process::Command;
use vcc::vcc::http;

struct Res {
    status: u16,
    body: String,
}

fn req(method: &str, path: &str, query: &str, token: &str, body: &str) -> Res {
    let r = http::Request {
        method: method.into(),
        path: path.into(),
        query: query.into(),
        headers: vec![("host".into(), "127.0.0.1".into()), ("x-vandorf-token".into(), token.into())],
        body: body.into(),
    };
    match http::handle_grove(&r) {
        Some(r) => Res { status: r.status, body: String::from_utf8(r.body).unwrap() },
        None => Res { status: 404, body: String::new() },
    }
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "init.defaultBranch=main"])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

/// A repository with one commit, in a fresh directory.
fn repo() -> PathBuf {
    repo_named("grove-test")
}

fn repo_named(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dunce::canonicalize(&dir).unwrap();
    git(&dir, &["init", "-q"]);
    std::fs::write(dir.join("a.txt"), "a\n").unwrap();
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-qm", "first"]);
    dir
}

fn id_of(body: &str) -> String {
    let i = body.find(r#""id":""#).unwrap_or_else(|| panic!("no id in {body}")) + 6;
    body[i..i + body[i..].find('"').unwrap()].to_string()
}

#[test]
fn ideas_are_branches_with_worktrees() {
    // grove finds its repository once per process: every check is in this
    // one test.
    let dir = repo();
    unsafe { std::env::set_var("GROVE_REPO", &dir) };
    let common = dir.join(".git");
    let head = git(&dir, &["rev-parse", "HEAD"]);

    // Pages carry the session token; writes need it.
    let page = req("GET", "/", "", "", "");
    assert_eq!(page.status, 200);
    assert!(!page.body.contains("__VANDORF_TOKEN__"));
    let i = page.body.find("var TOKEN = '").unwrap() + 13;
    let token = page.body[i..i + 32].to_string();
    assert_eq!(req("GET", "/terminal", "", "", "").status, 200);
    assert_eq!(req("GET", "/nope", "", "", "").status, 404);
    let denied = req("POST", "/api/ideas/branch", "", "wrong", r#"{"from": ""}"#);
    assert_eq!(denied.status, 403);

    // At first, HEAD: the checked-out branch, in the repository's own
    // worktree, named after it. Pull requests are off until grove checks.
    let tree = req("GET", "/api/ideas", "", "", "").body;
    let top = dir.to_str().unwrap();
    assert!(tree.starts_with(&format!(r#"{{"ideas":[{{"agent":null,"ahead":0,"behind":false,"branch":"main","dirty":false,"follow":null,"fork":"","head":"{head}","id":"","kind":"head","missing":0,"name":"main","parent":null,"pull":0,"sections":[],"status":"active","top":"","tracked":false,"worktree":"{top}"}}]"#)), "{tree}");
    assert!(tree.contains(r#""interiors":[{"mode":"builtin","name":"terminal"},{"mode":"per-worktree","name":"ide"},{"mode":"agent","name":"claude"}]"#), "{tree}");
    assert!(tree.contains(r#""prs":{"on":false,"why":""}"#), "{tree}");

    // Branching from HEAD: a branch idea/<id>, a worktree with its base,
    // metadata.
    let a = id_of(&req("POST", "/api/ideas/branch", "", &token, r#"{"from": "", "name": "first try"}"#).body);
    let wt = common.join("grove/worktrees").join(&a);
    assert_eq!(git(&wt, &["rev-parse", "--abbrev-ref", "HEAD"]), format!("idea/{a}"));
    assert_eq!(git(&wt, &["rev-parse", "refs/worktree/base"]), head);
    let meta = std::fs::read_to_string(common.join(format!("grove/ideas/{a}.toml"))).unwrap();
    assert!(meta.contains("name = \"first try\"\nparent = \"\"\n"), "{meta}");

    // A layout is stored, and a child idea starts with no sections: not
    // its parent's, whose agents' would each start an empty session.
    let lay = req("POST", "/api/ideas/layout", "", &token, &format!(r#"{{"id": "{a}", "sections": [{{"interior": "terminal", "expanded": false, "term": 7}}, {{"interior": "ide"}}]}}"#));
    assert_eq!(lay.body, format!(r#"{{"id":"{a}","ok":true}}"#));
    let b = id_of(&req("POST", "/api/ideas/branch", "", &token, &format!(r#"{{"from": "{a}"}}"#)).body);
    let tree = req("GET", "/api/ideas", "", "", "").body;
    assert!(tree.contains(&format!(r#""id":"{b}","kind":"idea","missing":0,"name":"{b}","own":false,"parent":"{a}","pull":0,"rebasing":false,"sections":[],"status":"active","top":"""#)), "{tree}");
    for (body, err) in [
        (r#"{"id": "../x", "sections": []}"#, "invalid idea id: ../x"),
        (r#"{"id": "nobranch", "sections": []}"#, "no such idea: nobranch"),
        (r#"{"id": "", "sections": [{"expanded": true}]}"#, "sections[0]: missing interior, a string"),
    ] {
        let r = req("POST", "/api/ideas/layout", "", &token, body);
        assert_eq!((r.status, r.body), (400, format!(r#"{{"error":"{err}","ok":false}}"#)));
    }

    // Discarding: git refuses a worktree with changes; then the worktree
    // goes, the branch stays, and it can be restored.
    std::fs::write(wt.join("a.txt"), "changed\n").unwrap();
    let busy = req("POST", "/api/ideas/discard", "", &token, &format!(r#"{{"id": "{a}"}}"#));
    assert!(busy.status == 400 && busy.body.contains("nothing was discarded: these have changes that aren't committed: first try"), "{}", busy.body);
    git(&wt, &["checkout", "-q", "a.txt"]);
    assert_eq!(req("POST", "/api/ideas/discard", "", &token, &format!(r#"{{"id": "{a}"}}"#)).status, 200);
    assert!(!wt.exists());
    assert_eq!(git(&dir, &["rev-parse", &format!("idea/{a}")]), head);
    let tree = req("GET", "/api/ideas", "", "", "").body;
    assert!(tree.contains(&format!(r#""id":"{a}","kind":"idea","missing":0,"name":"first try","own":false,"parent":"","pull":0,"rebasing":false,"sections":[{{"expanded":false,"interior":"terminal","term":0}},{{"expanded":true,"interior":"ide","term":0}}],"status":"discarded","top":"","tracked":false,"worktree":"""#)), "{tree}");
    // Its child went with it, and still hangs from it.
    assert!(tree.contains(&format!(r#""id":"{b}","kind":"idea","missing":0,"name":"{b}","own":false,"parent":"{a}","pull":0,"rebasing":false,"sections":[],"status":"discarded","top":"""#)), "{tree}");
    let again = req("POST", "/api/ideas/discard", "", &token, &format!(r#"{{"id": "{a}"}}"#));
    assert!(again.body.contains("has no worktree"), "{}", again.body);
    assert_eq!(req("POST", "/api/ideas/restore", "", &token, &format!(r#"{{"id": "{a}"}}"#)).status, 200);
    assert_eq!(git(&wt, &["rev-parse", "refs/worktree/base"]), head);
    let twice = req("POST", "/api/ideas/restore", "", &token, &format!(r#"{{"id": "{a}"}}"#));
    assert_eq!(twice.body, format!(r#"{{"error":"idea {a} isn't discarded","ok":false}}"#));
    let root = req("POST", "/api/ideas/discard", "", &token, r#"{"id": ""}"#);
    assert_eq!(root.body, r#"{"error":"HEAD can't be discarded","ok":false}"#);

    // Renaming HEAD, and its sections, kept in root.toml.
    assert_eq!(req("POST", "/api/ideas/rename", "", &token, r#"{"id": "", "name": "trunk"}"#).status, 200);
    let lay = req("POST", "/api/ideas/layout", "", &token, r#"{"id": "", "sections": [{"interior": "terminal"}]}"#);
    assert_eq!(lay.body, r#"{"id":"","ok":true}"#);
    assert!(req("GET", "/api/ideas", "", "", "").body.contains(r#""id":"","kind":"head","missing":0,"name":"trunk","parent":null,"pull":0,"sections":[{"expanded":true,"interior":"terminal","term":0}]"#));
    assert!(std::fs::read_to_string(common.join("grove/root.toml")).unwrap().contains("name = \"trunk\""));
    for (path, body, err) in [
        ("discard", r#"{"id": "pr@7"}"#, "a pull request isn't discarded: stop viewing it, which discards the ideas on it"),
        ("merge", r#"{"id": ""}"#, "ideas are merged into their parents; a pull request is merged on GitHub (Merge PR, grove merge #<number>)"),
        ("rebase", r#"{"id": ""}"#, "HEAD has no parent to rebase onto: its ideas and pull requests rebase onto it"),
        ("rename", r#"{"id": "pr@7", "name": "x"}"#, "#7 isn't viewed"),
        ("branch", r#"{"from": "pr@7"}"#, "#7 isn't viewed"),
    ] {
        let r = req("POST", &format!("/api/ideas/{path}"), "", &token, body);
        assert_eq!((r.status, r.body), (400, format!(r#"{{"error":"{err}","ok":false}}"#)), "{path}");
    }

    // A branch made outside grove is an idea too, hanging from the node it
    // forks from: here HEAD.
    git(&dir, &["branch", "idea/byhand"]);
    let tree = req("GET", "/api/ideas", "", "", "").body;
    assert!(tree.contains(r#""id":"byhand","kind":"idea","missing":0,"name":"byhand","own":false,"parent":"","pull":0,"rebasing":false,"sections":[],"status":"discarded","top":"""#), "{tree}");

    // Interiors from the repository's manifest: they can replace the IDE's
    // entry, not the terminal's, and add their own after.
    let manifest = common.join("grove/interiors.toml");
    std::fs::write(&manifest, "[interior.ide]\nmode = \"shared\"\nstart = \"ide --addr 127.0.0.1:{port}\"\n[interior.terminal]\nstart = \"no\"\n[interior.docs]\nstart = \"serve\"\n").unwrap();
    let tree = req("GET", "/api/ideas", "", "", "").body;
    assert!(tree.contains(r#""interiors":[{"mode":"builtin","name":"terminal"},{"mode":"shared","name":"ide"},{"mode":"agent","name":"claude"},{"mode":"per-worktree","name":"docs"}]"#), "{tree}");
    std::fs::write(&manifest, "[interior.ide]\nmode = \"sometimes\"\nstart = \"ide\"\n").unwrap();
    let bad = req("GET", "/api/ideas", "", "", "").body;
    assert!(bad.ends_with(r#"grove/interiors.toml: interior.ide.mode must be \"shared\" or \"per-worktree\", found \"sometimes\"","ok":false}"#), "{bad}");
    // Agents, [agent.<name>] with the command that runs them speaking ACP,
    // are interiors of mode agent, shown by grove's agent page. Claude is
    // built in, and a manifest's entry replaces it in place.
    std::fs::write(&manifest, "[agent.claude]\nacp = \"claude-agent-acp\"\n[interior.docs]\nstart = \"serve\"\n").unwrap();
    let tree = req("GET", "/api/ideas", "", "", "").body;
    assert!(tree.contains(r#""interiors":[{"mode":"builtin","name":"terminal"},{"mode":"per-worktree","name":"ide"},{"mode":"agent","name":"claude"},{"mode":"per-worktree","name":"docs"}]"#), "{tree}");
    assert_eq!(req("POST", "/api/interior/open", "", &token, &format!(r#"{{"idea": "{a}", "interior": "claude"}}"#)).status, 400, "not on a loopback address");
    for (text, err) in [
        ("[agent.x]\nstart = \"y\"\n", "agent.x: unknown key `start`, expected `acp` or `shared`"),
        ("[agent.x]\n", "agent.x needs `acp`, the command that runs it speaking ACP"),
        ("[agent.x]\nacp = 3\n", "agent.x.acp must be a string"),
        ("[agent.x]\nacp = \"a\"\nshared = \"yes\"\n", "agent.x.shared must be true or false"),
        ("[agent.x]\nacp = \"a\"\n[interior.x]\nstart = \"b\"\n", "`x` is both an interior and an agent"),
        ("[agents.x]\nacp = \"a\"\n", "unknown table `agents`, expected `interior` or `agent`"),
    ] {
        std::fs::write(&manifest, text).unwrap();
        let bad = req("GET", "/api/ideas", "", "", "").body;
        assert!(bad.ends_with(&format!(r#"grove/interiors.toml: {err}","ok":false}}"#)), "{text}: {bad}");
    }
    std::fs::remove_file(&manifest).unwrap();

    // Called in-process, not listening on a loopback address: no terminals,
    // and no interiors started.
    let term = req("POST", "/api/term", &format!("idea={a}"), &token, "");
    assert_eq!(term.body, r#"{"error":"terminals are off: the IDE isn't listening on a loopback address","ok":false}"#);
    let open = req("POST", "/api/interior/open", "", &token, r#"{"idea": "", "interior": "terminal"}"#);
    assert_eq!(open.status, 400);
    let acp = req("POST", "/api/acp/open", "", &token, r#"{"idea": "", "agent": "claude", "session": ""}"#);
    assert_eq!(acp.body, r#"{"error":"terminals are off: the IDE isn't listening on a loopback address","ok":false}"#);

    // Nor are there actions to run in one.
    std::fs::write(dir.join("grove.toml"), "[actions]\nrun = \"x\"\n").unwrap();
    let tree = req("GET", "/api/ideas", "", "", "").body;
    assert!(tree.contains(r#""ok":true"#) && !tree.contains(r#""actions"#), "{tree}");
    std::fs::remove_file(dir.join("grove.toml")).unwrap();

    // The agent routes take the agents' token, not the session's; the wait
    // answers at once without a count.
    assert_eq!(req("POST", "/api/agent/notify", "", &token, r#"{"idea": ""}"#).status, 403);
    assert_eq!(req("POST", "/api/agent/notify", "", "", r#"{"idea": ""}"#).status, 403);
    assert!(req("GET", "/api/ideas/wait", "", "", "").body.starts_with(r#"{"ok":true,"v":"#));

    let _ = std::fs::remove_dir_all(&dir);
}

/// Runs the grove executable with args in dir, with env, giving whether it
/// succeeded and what it printed (stdout, then stderr).
fn grove(dir: &Path, env: &[(&str, &str)], args: &[&str]) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_grove"))
        .args(args)
        .current_dir(dir)
        .env_remove("GROVE_URL")
        .env_remove("GROVE_TOKEN")
        .env_remove("GROVE_REPO")
        .envs(env.iter().copied())
        .output()
        .unwrap();
    (out.status.success(), String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr))
}

/// Waits up to 15 s for a file to have something in it.
fn read_soon(path: &Path) -> String {
    for _ in 0..150 {
        if let Ok(s) = std::fs::read_to_string(path) {
            if s.ends_with('\n') {
                return s;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    panic!("nothing in {} after 15 s", path.display());
}

/// A plain HTTP request to a running grove.
fn call(port: u16, method: &str, path: &str, token: &str, body: &str) -> (u16, String) {
    use std::io::{Read, Write};
    let mut c = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    c.set_read_timeout(Some(std::time::Duration::from_secs(30))).unwrap();
    write!(c, "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nX-Vandorf-Token: {token}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
    let mut raw = String::new();
    c.read_to_string(&mut raw).unwrap_or_else(|e| panic!("{method} {path} on {port}: {e}"));
    let status = raw.split(' ').nth(1).unwrap().parse().unwrap();
    (status, raw.split_once("\r\n\r\n").map_or("", |x| x.1).to_string())
}

/// A grove server, stopped when dropped, so a failing check doesn't leave it
/// (and its terminals) running.
struct Server(std::process::Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Starts grove serving dir on a free port, with env, giving it (stopped
/// when dropped), the port and the session's token. Waits up to 10 s for it.
fn serve(dir: &Path, env: &[(&str, &Path)]) -> (Server, u16, String) {
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_grove"));
    // The default actions for the signals grove handles, whatever the test
    // runner's are: a background job's SIGINT is ignored, say.
    #[cfg(unix)]
    unsafe {
        use std::os::unix::process::CommandExt;
        cmd.pre_exec(|| {
            for sig in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
                libc::signal(sig, libc::SIG_DFL);
            }
            Ok(())
        });
    }
    let server = Server(
        cmd.args(["--addr", &format!("127.0.0.1:{port}")])
            .current_dir(dir)
            .env_remove("GROVE_REPO")
            .envs(env.iter().copied())
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap(),
    );
    let mut page = String::new();
    for _ in 0..100 {
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
            page = call(port, "GET", "/", "", "").1;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let i = page.find("var TOKEN = '").unwrap_or_else(|| panic!("grove didn't serve on {port}")) + 13;
    let token = page[i..i + 32].to_string();
    (server, port, token)
}

/// Opens one of grove's terminals in an idea ("" for the root) and types a
/// line there.
fn type_in_terminal(port: u16, token: &str, idea: &str, line: &str) {
    let (_, term) = call(port, "POST", &format!("/api/term?idea={idea}"), token, "");
    let tid: String = term.split("\"id\":").nth(1).unwrap_or_else(|| panic!("no terminal: {term}")).chars().take_while(|c| c.is_ascii_digit()).collect();
    call(port, "POST", &format!("/api/term/input?id={tid}"), token, &format!("{line}\r"));
}

#[test]
fn terminals_find_grove_when_startup_files_reset_path() {
    // A user whose startup files set PATH outright, as `export PATH=...` in
    // a .zshrc does. zsh's and bash's terminals still have grove's directory
    // first once they're at a prompt, after those files ran; every shell's
    // have $GROVE_BIN; and the user's ZDOTDIR is theirs again.
    let grove = dunce::canonicalize(env!("CARGO_BIN_EXE_grove")).unwrap();
    let grove_dir = grove.parent().unwrap().to_str().unwrap().to_string();
    let mut ran = 0;
    for shell in ["/bin/zsh", "/bin/bash"] {
        if !Path::new(shell).exists() {
            eprintln!("no {shell}: skipped");
            continue;
        }
        let name = Path::new(shell).file_name().unwrap().to_str().unwrap();
        let dir = repo_named(&format!("grove-path-test-{name}"));
        let home = dir.join("home");
        std::fs::create_dir(&home).unwrap();
        for rc in [".zshenv", ".zshrc", ".bashrc"] {
            std::fs::write(home.join(rc), format!("export PATH=/usr/bin:/bin\necho {rc} >> {}\n", home.join("ran").display())).unwrap();
        }
        let (server, port, token) = {
            let shell = Path::new(shell);
            serve(&dir, &[("SHELL", shell), ("HOME", home.as_path()), ("ZDOTDIR", home.as_path())])
        };
        let out = dir.join("out.txt");
        type_in_terminal(port, &token, "", &format!(
            r#"printf '%s\n' "$PATH" "$(command -v grove)" "$GROVE_BIN" "${{ZDOTDIR-unset}}" "${{VANDORF_PATH_FIRST-unset}}" > {}"#,
            out.display()
        ));
        let text = read_soon(&out);
        drop(server);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 5, "{shell}: {text}");
        let rcs = std::fs::read_to_string(home.join("ran")).unwrap_or_default();
        let want_rcs = if name == "zsh" { ".zshenv\n.zshrc\n" } else { ".bashrc\n" };
        assert_eq!(rcs, want_rcs, "{shell}: the user's startup files run");
        assert_eq!(lines[0], format!("{grove_dir}:/usr/bin:/bin"), "{shell}: PATH");
        assert_eq!(dunce::canonicalize(lines[1]).ok(), Some(grove.clone()), "{shell}: command -v grove gave {}", lines[1]);
        assert_eq!(dunce::canonicalize(lines[2]).ok(), Some(grove.clone()), "{shell}: $GROVE_BIN is {}", lines[2]);
        assert_eq!(lines[3], home.to_str().unwrap(), "{shell}: the user's ZDOTDIR");
        assert_eq!(lines[4], "unset", "{shell}: VANDORF_PATH_FIRST");
        let _ = std::fs::remove_dir_all(&dir);
        ran += 1;
    }
    assert!(ran > 0, "neither zsh nor bash to test with");
}

#[test]
fn agents_branch_from_the_command_line() {
    let dir = repo_named("grove-cli-test");
    let common = dir.join(".git");

    // Without a grove running: the commands work on the repository, and say
    // grove wasn't told. Merging and discarding are left to people: not for
    // agents, which have $GROVE_TOKEN.
    let (ok, out) = grove(&dir, &[], &["branch", "first", "--no-terminal"]);
    assert!(ok && out.starts_with("branched idea ") && out.contains(" (first) from HEAD\n") && out.contains("grove wasn't told (no $GROVE_URL"), "{out}");
    let a = out["branched idea ".len()..].split(' ').next().unwrap().to_string();
    let wt = common.join("grove/worktrees").join(&a);
    let (ok, out) = grove(&wt, &[], &["current"]);
    assert!(ok && out.starts_with(&format!("id:        {a}\nname:      first\nbranch:    idea/{a}\n")) && out.contains("\nparent:    HEAD (main)\ntop:       HEAD (main)\n"), "{out}");
    let (ok, out) = grove(&wt, &[], &["list"]);
    assert!(ok && out.starts_with("  HEAD        main  (main)\n") && out.contains(&format!("\n*   {a}")), "{out}");
    let (ok, out) = grove(&dir, &[], &["current"]);
    assert!(ok && out.starts_with("id:        HEAD\nname:      main\nbranch:    main\n"), "{out}");
    let (ok, out) = grove(&wt, &[("GROVE_TOKEN", "t")], &["discard", &a]);
    assert!(!ok && out.contains("discarding is left to people"), "{out}");
    let (ok, out) = grove(&wt, &[("GROVE_TOKEN", "t")], &["merge", "--json"]);
    assert_eq!((ok, out.split('\n').next().unwrap()), (false, r#"{"error":"merging is left to people: merge in grove's tree (right-click the node), or run grove merge outside grove's terminals; grove rebase gets an idea ready","ok":false}"#));
    let (ok, out) = grove(&wt, &[], &["current", "--json"]);
    assert!(ok && out.starts_with(&format!(r#"{{"agent":null,"ahead":0,"behind":false,"branch":"idea/{a}","#)), "{out}");
    let (ok, out) = grove(&wt, &[], &["prs"]);
    assert!(!ok && out.contains("no GitHub remote"), "{out}");
    let (ok, out) = grove(&wt, &[], &["bogus"]);
    assert_eq!((ok, out.as_str()), (false, "error: unknown command bogus (see grove help)\n"));
    let (ok, out) = grove(&wt, &[], &["branch", "--run", "x", "--no-terminal"]);
    assert!(!ok && out.contains("can't go with --no-terminal"), "{out}");
    let (ok, out) = grove(&wt, &[], &["help"]);
    assert!(ok && out.starts_with("usage: grove [--addr host:port]"), "{out}");
    // grove run types into grove's terminals, so it needs grove running.
    let (ok, out) = grove(&wt, &[], &["run", "--", "true"]);
    assert!(!ok && out.contains("grove run types into grove's terminals, so it needs grove running: no $GROVE_URL"), "{out}");
    let (ok, out) = grove(&wt, &[], &["run"]);
    assert!(!ok && out.contains("grove run takes a command, such as grove run -- make test, not 0"), "{out}");
    let (ok, out) = grove(&wt, &[], &["run", "--new=yes", "true"]);
    assert!(!ok && out.contains("--new takes no value"), "{out}");
    let (ok, out) = grove(&wt, &[], &["rename", "x", "--new"]);
    assert!(!ok && out.contains("grove rename takes no --new"), "{out}");

    // With grove running, its terminals carry $GROVE_URL and $GROVE_TOKEN.
    let (_server, port, token) = serve(&dir, &[]);
    let envs = dir.join("env.txt");
    type_in_terminal(port, &token, &a, &format!("env | grep ^GROVE_ | sort > {}", envs.display()));
    let text = read_soon(&envs);
    let var = |k: &str| text.lines().find_map(|l| l.strip_prefix(&format!("{k}="))).unwrap_or_else(|| panic!("no {k} in {text}")).to_string();
    let (url, agent) = (var("GROVE_URL"), var("GROVE_TOKEN"));
    assert_eq!(url, format!("http://127.0.0.1:{port}"));
    assert_ne!(agent, token);

    // grove branch tells grove, which opens a terminal in the new idea,
    // types --run there, and keeps it in the idea's sections.
    let (_, v0) = call(port, "GET", "/api/ideas/wait", "", "");
    let env = [("GROVE_URL", url.as_str()), ("GROVE_TOKEN", agent.as_str())];
    let (ok, out) = grove(&wt, &env, &["branch", "second", "--run", "echo ran > ran.txt"]);
    assert!(ok && out.contains(&format!(" (second) from {a}\n")) && out.ends_with("grove opened a terminal in it, running: echo ran > ran.txt\n"), "{out}");
    let b = out["branched idea ".len()..].split(' ').next().unwrap().to_string();
    assert_eq!(read_soon(&common.join("grove/worktrees").join(&b).join("ran.txt")), "ran\n");
    let meta = std::fs::read_to_string(common.join(format!("grove/ideas/{b}.toml"))).unwrap();
    assert!(meta.contains(&format!("parent = \"{a}\"")) && meta.contains("interior = \"terminal\"\nexpanded = true\nterm = "), "{meta}");
    let v0: i64 = v0.split("\"v\":").nth(1).unwrap().chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().unwrap();
    let (_, v1) = call(port, "GET", &format!("/api/ideas/wait?v={v0}"), "", "");
    assert!(v1.contains(&format!("\"v\":{}", v0 + 1)), "{v1}");

    // Renaming tells grove; a wrong token is turned away, though the rename
    // is made.
    let (ok, out) = grove(&wt, &env, &["rename", "first, renamed"]);
    assert_eq!((ok, out.as_str()), (true, &*format!("renamed {a} to first, renamed\n")));
    let (ok, out) = grove(&wt, &[("GROVE_URL", &url), ("GROVE_TOKEN", "wrong")], &["rename", "again"]);
    assert!(ok && out.contains("grove turned it away: forbidden"), "{out}");

    // grove run types into the idea's first terminal section whose shell is
    // at its prompt: b's, from grove branch.
    let bwt = common.join("grove/worktrees").join(&b);
    let bmeta = || std::fs::read_to_string(common.join(format!("grove/ideas/{b}.toml"))).unwrap();
    let terms = |meta: &str| -> Vec<i64> { meta.lines().filter_map(|l| l.strip_prefix("term = ")).map(|n| n.parse().unwrap()).collect() };
    let b1 = terms(&bmeta())[0];
    let idle = |id: i64| {
        let (_, l) = call(port, "GET", "/api/term/list", &token, "");
        let ids = l.split("\"idle\":[").nth(1).unwrap_or_else(|| panic!("no idle in {l}"));
        ids[..ids.find(']').unwrap()].split(',').any(|x| x == id.to_string())
    };
    let soon = |what: &str, f: &dyn Fn() -> bool| {
        for _ in 0..100 {
            if f() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        panic!("not {what} after 10 s");
    };
    soon("idle", &|| idle(b1));
    let (ok, out) = grove(&wt, &env, &["run", "--idea", &b, "echo one > one.txt"]);
    assert_eq!((ok, out.as_str()), (true, &*format!("grove typed into a terminal of idea {b}: echo one > one.txt\n")));
    assert_eq!(read_soon(&bwt.join("one.txt")), "one\n");
    assert_eq!(terms(&bmeta()), [b1]);

    // A terminal running a program isn't typed into: the command goes to a
    // new terminal, kept in the idea's sections.
    let (ok, _) = grove(&wt, &env, &["run", "--idea", &b, "sleep 60"]);
    assert!(ok);
    soon("busy", &|| !idle(b1));
    let (ok, out) = grove(&wt, &env, &["run", "--idea", &b, "echo two > two.txt"]);
    assert_eq!((ok, out.as_str()), (true, &*format!("grove opened a terminal in idea {b}, running: echo two > two.txt\n")));
    assert_eq!(read_soon(&bwt.join("two.txt")), "two\n");
    let ts = terms(&bmeta());
    assert!(ts.len() == 2 && ts[0] == b1, "{ts:?}");
    // Once the program ends, the first section's terminal is used again.
    call(port, "POST", &format!("/api/term/input?id={b1}"), &token, "\u{3}");
    soon("idle again", &|| idle(b1));
    let (ok, out) = grove(&wt, &env, &["run", "--idea", &b, "echo three > three.txt"]);
    assert!(ok && out.starts_with("grove typed into"), "{out}");
    assert_eq!(read_soon(&bwt.join("three.txt")), "three\n");

    // --new always opens one; several arguments are quoted as words.
    let (ok, out) = grove(&wt, &env, &["run", "--idea", &b, "--new", "--", "sh", "-c", "echo \"$0\" > four.txt", "a b"]);
    assert!(ok && out.ends_with("running: sh -c 'echo \"$0\" > four.txt' 'a b'\n"), "{out}");
    assert_eq!(read_soon(&bwt.join("four.txt")), "a b\n");
    assert_eq!(terms(&bmeta()).len(), 3);

    // A command longer than a line the pty takes before the shell's line
    // editor starts (1024 bytes on macOS) still runs whole in a new terminal.
    let long = "x".repeat(1500);
    let (ok, out) = grove(&wt, &env, &["run", "--idea", &b, "--new", &format!("echo {long} > long.txt")]);
    assert!(ok && out.starts_with("grove opened a terminal"), "{out}");
    assert_eq!(read_soon(&bwt.join("long.txt")), format!("{long}\n"));
    assert_eq!(terms(&bmeta()).len(), 4);

    // Never another idea's terminal: with b's terminal put in a's sections,
    // running in a (the idea here) opens a terminal of a's own.
    call(port, "POST", "/api/ideas/layout", &token, &format!(r#"{{"id": "{a}", "sections": [{{"interior": "terminal", "expanded": true, "term": {b1}}}]}}"#));
    let (ok, out) = grove(&wt, &env, &["run", "echo five > five.txt"]);
    assert_eq!((ok, out.as_str()), (true, &*format!("grove opened a terminal in idea {a}, running: echo five > five.txt\n")));
    assert_eq!(read_soon(&wt.join("five.txt")), "five\n");
    assert!(!bwt.join("five.txt").exists());

    // The run route takes the agents' token only, and an idea with a
    // worktree.
    assert_eq!(call(port, "POST", "/api/agent/run", &token, &format!(r#"{{"idea": "{b}", "cmd": "true"}}"#)).0, 403);
    let (ok, out) = grove(&wt, &env, &["run", "--idea", "nosuch", "true"]);
    assert!(!ok && out.contains("didn't run: grove turned it away: idea nosuch has no worktree"), "{out}");

    // The agents' token writes nothing else: no discarding, no layouts.
    assert_eq!(call(port, "POST", "/api/ideas/discard", &agent, &format!(r#"{{"id": "{b}"}}"#)).0, 403);
    assert_eq!(call(port, "POST", "/api/ideas/layout", &agent, &format!(r#"{{"id": "{b}", "sections": []}}"#)).0, 403);

    drop(_server);
    let _ = std::fs::remove_dir_all(&dir);
}

/// What /api/ideas says of the idea named name: (status, behind, rebasing,
/// agent state, parent).
fn idea_in(port: u16, name: &str) -> (String, bool, bool, String, String) {
    let tree = call(port, "GET", "/api/ideas", "", "").1;
    let at = tree.find(&format!(r#""name":"{name}""#)).unwrap_or_else(|| panic!("no {name} in {tree}"));
    let start = tree[..at].rfind(r#"{"agent":"#).unwrap();
    let end = at + tree[at..].find(r#""worktree":"#).unwrap();
    let i = &tree[start..end];
    let field = |k: &str| i.split(&format!(r#""{k}":"#)).nth(1).map(|v| v.split(|c| c == ',' || c == '}').next().unwrap().trim_matches('"').to_string()).unwrap_or_default();
    let state = if i.starts_with(r#"{"agent":null"#) { String::new() } else { i.split(r#""state":""#).nth(1).unwrap().split('"').next().unwrap().to_string() };
    (field("status"), field("behind") == "true", field("rebasing") == "true", state, field("parent"))
}

/// Whether the idea named name has commits its parent doesn't, from the tree.
fn own_in(port: u16, name: &str) -> bool {
    let tree = call(port, "GET", "/api/ideas", "", "").1;
    let v = tree.split(&format!(r#""name":"{name}","own":"#)).nth(1).unwrap_or_else(|| panic!("no own of {name} in {tree}"));
    v.starts_with("true")
}

/// The commit a ref names in dir.
fn head_of(dir: &Path, r: &str) -> String {
    git(dir, &["rev-parse", r])
}

/// How the node named name follows its parent, from the tree: its state
/// ("" when it's up to date), why, and whether it's been seen.
fn follow_in(port: u16, name: &str) -> (String, String, bool) {
    let tree = call(port, "GET", "/api/ideas", "", "").1;
    let at = tree.find(&format!(r#""name":"{name}""#)).unwrap_or_else(|| panic!("no {name} in {tree}"));
    let start = tree[..at].rfind(r#"{"agent":"#).unwrap();
    let f = tree[start..at].split(r#""follow":"#).nth(1).unwrap();
    if f.starts_with("null") {
        return (String::new(), String::new(), false);
    }
    let field = |k: &str| f.split(&format!(r#""{k}":""#)).nth(1).unwrap().split('"').next().unwrap().to_string();
    (field("state"), field("why"), f.starts_with(r#"{"seen":true"#))
}

#[test]
fn ideas_with_commits_of_their_own() {
    let dir = repo_named("grove-own-test");
    let branch = |name: &str, from: &str| -> PathBuf {
        let (ok, out) = grove(&dir, &[], &["branch", name, "--from", from]);
        assert!(ok, "{out}");
        dir.join(".git/grove/worktrees").join(out["branched idea ".len()..].split(' ').next().unwrap())
    };
    let commit = |wt: &Path, file: &str| {
        std::fs::write(wt.join(file), "x\n").unwrap();
        git(wt, &["add", "."]);
        git(wt, &["commit", "-qm", file]);
    };
    let a = branch("A", "HEAD");
    let (_server, port, token) = serve(&dir, &[]);
    let id = |wt: &Path| wt.file_name().unwrap().to_str().unwrap().to_string();
    let rebase = |wt: &Path| {
        let (status, out) = call(port, "POST", "/api/ideas/rebase", &token, &format!(r#"{{"id": "{}"}}"#, id(wt)));
        assert_eq!(status, 200, "{out}");
    };

    // None in a new idea, nor with changes not committed; then a commit.
    assert!(!own_in(port, "A"));
    std::fs::write(a.join("a1"), "x\n").unwrap();
    assert!(!own_in(port, "A"));
    commit(&a, "a1");
    assert!(own_in(port, "A"));

    // An idea on it has none of its own, though it's ahead of HEAD, nor
    // when its parent moves on, nor rebased or fast-forwarded by hand.
    let b = branch("B", &id(&a));
    assert!(!own_in(port, "B"));
    commit(&a, "a2");
    assert!(!own_in(port, "B"));
    rebase(&b);
    assert_eq!(head_of(&b, "HEAD"), head_of(&a, "HEAD"));
    assert!(!own_in(port, "B"));
    commit(&a, "a3");
    git(&b, &["merge", "-q", "--ff-only", &head_of(&a, "HEAD")]);
    assert!(!own_in(port, "B"));

    // With one, it still has it after its parent moves on and a rebase.
    commit(&b, "b1");
    assert!(own_in(port, "B"));
    commit(&a, "a4");
    assert!(own_in(port, "B"));
    rebase(&b);
    assert_eq!(head_of(&b, "HEAD~1"), head_of(&a, "HEAD"));
    assert!(own_in(port, "B"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// How each node's work stands with its remote: (dirty, tracked, ahead,
/// pull) for HEAD, an idea and a pull request, through edits, commits,
/// pushes and fetches.
#[test]
fn work_that_is_only_here() {
    let dir = repo_named("grove-work-test");
    let gh = fake_gh("grove-work-test");
    let origin = gh.join("origin.git");
    git(&dir, &["init", "-q", "--bare", origin.to_str().unwrap()]);
    git(&dir, &["branch", "-M", "main"]);
    git(&dir, &["branch", "feat"]);
    git(&dir, &["remote", "add", "origin", origin.to_str().unwrap()]);
    git(&dir, &["push", "-q", "origin", "main", "feat"]);
    git(&dir, &["branch", "-qD", "feat"]);
    std::fs::write(gh.join("repo-view"), r#"{"nameWithOwner":"o/r"}"#).unwrap();
    std::fs::write(gh.join("pr-view-7"), gh_pr(7, "feat", "main", "me", "OPEN")).unwrap();
    let path = format!("{}:/usr/bin:/bin", gh.join("bin").display());
    let (_server, port, token) = serve(&dir, &[("PATH", Path::new(&path)), ("FAKE_GH", &gh)]);
    let work = |id: &str| -> (bool, bool, i64, i64) {
        let tree: serde_json::Value = serde_json::from_str(&call(port, "GET", "/api/ideas", "", "").1).unwrap();
        let n = tree["ideas"].as_array().unwrap().iter().find(|n| n["id"] == id).unwrap().clone();
        (n["dirty"].as_bool().unwrap(), n["tracked"].as_bool().unwrap(), n["ahead"].as_i64().unwrap(), n["pull"].as_i64().unwrap())
    };
    let commit = |wt: &Path, file: &str| {
        std::fs::write(wt.join(file), "x\n").unwrap();
        git(wt, &["add", "."]);
        git(wt, &["commit", "-qm", file]);
    };

    // HEAD: no upstream, then one; behind it; and both ahead and behind.
    assert_eq!(work(""), (false, false, 0, 0));
    git(&dir, &["branch", "-q", "--set-upstream-to=origin/main"]);
    assert_eq!(work(""), (false, true, 0, 0));
    commit(&dir, "one");
    assert_eq!(work(""), (false, true, 1, 0));
    git(&dir, &["push", "-q"]);
    git(&dir, &["reset", "-q", "--hard", "HEAD~1"]);
    assert_eq!(work(""), (false, true, 0, 1));
    commit(&dir, "other");
    assert_eq!(work(""), (false, true, 1, 1));
    // An upstream that's gone is none.
    git(&dir, &["update-ref", "-d", "refs/remotes/origin/main"]);
    assert_eq!(work(""), (false, false, 0, 0));

    // An idea: a new file counts, a staged one too; its worktree alone.
    let a = id_of(&call(port, "POST", "/api/ideas/branch", &token, r#"{"from": "", "name": "A"}"#).1);
    let wa = dir.join(".git/grove/worktrees").join(&a);
    assert_eq!(work(&a), (false, false, 0, 0));
    std::fs::write(wa.join("new"), "x\n").unwrap();
    assert_eq!(work(&a), (true, false, 0, 0));
    assert!(!work("").0);
    git(&wa, &["add", "."]);
    assert_eq!(work(&a), (true, false, 0, 0));
    git(&wa, &["commit", "-qm", "new"]);
    assert_eq!(work(&a), (false, false, 0, 0));
    // Pushed by hand, it has a remote.
    git(&wa, &["push", "-qu", "origin", "HEAD"]);
    assert_eq!(work(&a), (false, true, 0, 0));

    // A pull request: a changed file, a commit, and pushed.
    let r = call(port, "POST", "/api/prs/view", &token, r#"{"number": 7}"#).1;
    assert_eq!(r, r#"{"id":"pr@7","ok":true}"#);
    let w7 = dir.join(".git/grove/worktrees/pr@7");
    assert_eq!(work("pr@7"), (false, true, 0, 0));
    commit(&w7, "seven");
    std::fs::write(w7.join("seven"), "changed\n").unwrap();
    assert_eq!(work("pr@7"), (true, true, 1, 0));
    git(&w7, &["checkout", "-q", "seven"]);
    git(&w7, &["push", "-q"]);
    assert_eq!(work("pr@7"), (false, true, 0, 0));
    // Reset to before a commit it pushed, it's missing one, to pull or not.
    git(&w7, &["reset", "-q", "--hard", "HEAD~1"]);
    let tree: serde_json::Value = serde_json::from_str(&call(port, "GET", "/api/ideas", "", "").1).unwrap();
    let n = tree["ideas"].as_array().unwrap().iter().find(|n| n["id"] == "pr@7").unwrap();
    assert_eq!((n["ahead"].as_i64(), n["missing"].as_i64()), (Some(0), Some(1)));
    drop(_server);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&gh);
}

#[test]
fn merging_rebases_the_tree_and_agents_report() {
    let dir = repo_named("grove-merge-test");
    let common = dir.join(".git");
    let make = |name: &str, from: Option<&str>, file: &str, text: &str| -> String {
        let mut args = vec!["branch", name];
        if let Some(f) = from { args.extend(["--from", f]); }
        let (ok, out) = grove(&dir, &[], &args);
        assert!(ok, "{out}");
        let id = out["branched idea ".len()..].split(' ').next().unwrap().to_string();
        let wt = common.join("grove/worktrees").join(&id);
        std::fs::write(wt.join(file), text).unwrap();
        git(&wt, &["add", "."]);
        git(&wt, &["commit", "-qm", name]);
        id
    };
    // A, then B on A; C; and D, which changes A's file its own way.
    let a = make("A", None, "idea-a.txt", "a\n");
    let b = make("B", Some(&a), "idea-b.txt", "b\n");
    let c = make("C", None, "idea-c.txt", "c\n");
    let d = make("D", None, "idea-a.txt", "d\n");
    let wt = |id: &str| common.join("grove/worktrees").join(id);
    fake_agents(&common, &["fake"]);
    let (_server, port, token) = serve(&dir, &[]);

    // An idea with changes not committed can't merge; the agents' token
    // can't merge at all.
    std::fs::write(wt(&c).join("wip"), "x").unwrap();
    let (_, busy) = call(port, "POST", "/api/ideas/merge", &token, &format!(r#"{{"id": "{c}"}}"#));
    assert!(busy.contains("C has changes that aren't committed"), "{busy}");
    std::fs::remove_file(wt(&c).join("wip")).unwrap();

    // Merging B moves its parent, A, and not the root.
    let root = git(&dir, &["rev-parse", "HEAD"]);
    let (status, merged) = call(port, "POST", "/api/ideas/merge", &token, &format!(r#"{{"id": "{b}"}}"#));
    assert_eq!(status, 200, "{merged}");
    assert!(merged.contains("merged B into A; every other idea on it is up to date"), "{merged}");
    assert_eq!(git(&dir, &["rev-parse", "HEAD"]), root);

    // Merging A, which is on the root's head: the root fast-forwards to it,
    // A is merged, and the others are rebased onto it; D conflicts, so it's
    // left as it was, in conflict, naming the file.
    let (status, merged) = call(port, "POST", "/api/ideas/merge", &token, &format!(r#"{{"id": "{a}"}}"#));
    assert_eq!(status, 200, "{merged}");
    assert!(merged.contains("merged A into main; not rebased onto it, so flagged: D (conflicts in: idea-a.txt)"), "{merged}");
    assert!(dir.join("idea-b.txt").exists() && dir.join("idea-a.txt").exists());
    assert!(!wt(&b).exists());
    assert_eq!(idea_in(port, "B").0, "merged");
    assert!(wt(&c).join("idea-b.txt").exists() && wt(&c).join("idea-c.txt").exists());
    assert_eq!(idea_in(port, "C"), ("active".into(), false, false, String::new(), "".into()));
    assert_eq!(idea_in(port, "D"), ("active".into(), true, false, String::new(), "".into()));
    assert_eq!(follow_in(port, "D"), ("conflict".into(), "conflicts in: idea-a.txt".into(), false));
    assert_eq!(follow_in(port, "C"), (String::new(), String::new(), false));
    assert_eq!(git(&wt(&d), &["status", "--porcelain"]), "");
    // B came in with A, so it's the root's now.
    assert_eq!(idea_in(port, "A").0, "merged");
    assert_eq!(idea_in(port, "B").4, "");
    let (_, again) = call(port, "POST", "/api/ideas/merge", &token, &format!(r#"{{"id": "{a}"}}"#));
    assert!(again.contains("A isn't active"), "{again}");

    // Agents' turns set their node's status, and agents rebase their own idea.
    let envs = dir.join("env.txt");
    type_in_terminal(port, &token, "", &format!("env | grep ^GROVE_ | sort > {}", envs.display()));
    let text = read_soon(&envs);
    let var = |k: &str| text.lines().find_map(|l| l.strip_prefix(&format!("{k}="))).unwrap_or_else(|| panic!("no {k} in {text}")).to_string();
    let (url, agent) = (var("GROVE_URL"), var("GROVE_TOKEN"));
    let env = [("GROVE_URL", url.as_str()), ("GROVE_TOKEN", agent.as_str())];
    assert_eq!(call(port, "POST", "/api/ideas/merge", &agent, &format!(r#"{{"id": "{c}"}}"#)).0, 403);
    let sid = acp_open(port, &token, &c, "fake");
    let turn = |text: &str| acp_prompt(port, &token, &c, "fake", &sid, text);
    let cancel = || assert_eq!(post_json(port, &token, "/api/acp/cancel", serde_json::json!({"idea": c, "agent": "fake", "session": sid}))["ok"], true);
    turn("wait");
    assert_eq!(status_soon(port, &c, "working").0, "working");
    // grove status is deprecated: it changes nothing, says nothing and
    // succeeds, whatever it's given and wherever it's run, so old hooks
    // don't fail. Its route is gone.
    let v = || call(port, "GET", "/api/ideas/wait", "", "").1;
    let v0 = v();
    for args in [&["status", "done"][..], &["status", "attention", "look", "here"], &["status", "clear", "--idea", "nope"], &["status", "busy"], &["status"], &["status", "--what"]] {
        assert_eq!(grove(&wt(&c), &env, args), (true, String::new()), "{args:?}");
        assert_eq!(grove(&std::env::temp_dir(), &[], args), (true, String::new()), "{args:?}, outside a repository and grove");
    }
    assert_eq!(grove(&wt(&c), &env, &["status", "done", "--json"]), (true, "{\"message\":\"grove status is deprecated: it does nothing\",\"ok\":true}\n".into()));
    assert_eq!((v(), idea_in(port, "C").3.as_str()), (v0, "working"));
    assert_eq!(call(port, "POST", "/api/agent/status", &agent, &format!(r#"{{"idea": "{c}", "state": "done"}}"#)).0, 404);
    let (ok, help) = grove(&dir, &[], &["help"]);
    assert!(ok && help.contains("status                     deprecated"), "{help}");
    // A done status is unseen until a person shows the idea (the session's
    // token, not the agents'), and unseen again when the agent reports anew.
    let seen = |name: &str| {
        let tree = call(port, "GET", "/api/ideas", "", "").1;
        let at = tree.find(&format!(r#""name":"{name}""#)).unwrap();
        let start = tree[..at].rfind(r#"{"agent":"#).unwrap();
        tree[start..at].contains(r#""seen":true"#)
    };
    assert!(!seen("C"));
    cancel();
    assert_eq!(status_soon(port, &c, "done").0, "done");
    assert_eq!((idea_in(port, "C").3.as_str(), seen("C")), ("done", false));
    assert_eq!(call(port, "POST", "/api/ideas/seen", &agent, &format!(r#"{{"id": "{c}"}}"#)).0, 403);
    assert_eq!(call(port, "POST", "/api/ideas/seen", &token, &format!(r#"{{"id": "{c}"}}"#)).0, 200);
    assert_eq!((idea_in(port, "C").3.as_str(), seen("C")), ("done", true));
    turn("hello");
    soon("a new report is unseen", &|| idea_in(port, "C").3 == "done" && !seen("C"));
    turn("refuse");
    assert_eq!(status_soon(port, &c, "attention").0, "attention");
    let latest_report = || {
        let tree = call(port, "GET", "/api/ideas", "", "").1;
        let (_, rest) = tree.split_once(r#""report":"#).unwrap();
        rest.split(',').next().unwrap().parse::<i64>().unwrap()
    };
    let old = latest_report();
    let ack = |report| call(port, "POST", "/api/ideas/seen", &token, &format!(r#"{{"id": "{c}", "report": {report}}}"#)).0;
    assert_eq!(ack(old), 200);
    assert!(seen("C"));
    turn("refuse");
    soon("a second report", &|| idea_in(port, "C").3 == "attention" && latest_report() > old + 1);
    assert_eq!(ack(old), 200);
    assert!(!seen("C"));
    assert_eq!(ack(latest_report()), 200);
    assert!(seen("C"));
    // Shown, a conflict is seen, and stays so while it's the same one.
    assert_eq!(call(port, "POST", "/api/ideas/seen", &token, &format!(r#"{{"id": "{d}"}}"#)).0, 200);
    assert_eq!(follow_in(port, "D"), ("conflict".into(), "conflicts in: idea-a.txt".into(), true));
    // A working status stays unseen.
    turn("wait");
    assert_eq!(status_soon(port, &c, "working").0, "working");
    assert_eq!(call(port, "POST", "/api/ideas/seen", &token, &format!(r#"{{"id": "{c}"}}"#)).0, 200);
    assert!(!seen("C"));
    cancel();
    assert_eq!(status_soon(port, &c, "done").0, "done");
    let (ok, out) = grove(&wt(&c), &env, &["merge"]);
    assert!(!ok && out.contains("merging is left to people"), "{out}");
    // D's rebase stops on its conflict, to be resolved where it is.
    let (ok, out) = grove(&wt(&d), &env, &["rebase"]);
    assert!(!ok && out.contains("the rebase stopped on a conflict"), "{out}");
    assert!(idea_in(port, "D").2);
    assert!(follow_in(port, "D").1.starts_with("a rebase stopped on a conflict"));
    assert_eq!(call(port, "POST", "/api/ideas/seen", &token, &format!(r#"{{"id": "{d}"}}"#)).0, 200);
    assert!(idea_in(port, "D").2);
    let retry = call(port, "POST", "/api/ideas/rebase", &token, &format!(r#"{{"id": "{d}"}}"#)).1;
    assert!(retry.contains("finish or abort the stopped rebase first"), "{retry}");
    assert!(idea_in(port, "D").2);
    git(&wt(&d), &["rebase", "--abort"]);
    assert!(!idea_in(port, "D").2);
    // Given up, the conflict is still remembered: neither side has moved.
    assert_eq!(follow_in(port, "D"), ("conflict".into(), "conflicts in: idea-a.txt".into(), true));
    assert!(!grove(&wt(&d), &env, &["rebase"]).0);
    assert!(idea_in(port, "D").2);
    std::fs::write(wt(&d).join("idea-a.txt"), "a and d\n").unwrap();
    git(&wt(&d), &["add", "idea-a.txt"]);
    let (ok, out) = grove(&wt(&d), &env, &["rebase", "--continue"]);
    assert!(ok && out.starts_with(&format!("rebased: {d}")), "{out}");
    assert_eq!(idea_in(port, "D"), ("active".into(), false, false, String::new(), "".into()));
    assert_eq!(follow_in(port, "D"), (String::new(), String::new(), false));

    // Discarding C takes the idea under it too.
    let (ok, out) = grove(&wt(&c), &env, &["branch", "E"]);
    // With no --run, no terminal's opened in it.
    assert!(ok && !out.contains("terminal"), "{out}");
    let e = out["branched idea ".len()..].split(' ').next().unwrap();
    assert!(!std::fs::read_to_string(common.join(format!("grove/ideas/{e}.toml"))).unwrap().contains("[[sections]]"));
    let (_, gone) = call(port, "POST", "/api/ideas/discard", &token, &format!(r#"{{"id": "{c}"}}"#));
    assert!(gone.contains(r#""ok":true"#), "{gone}");
    assert_eq!(idea_in(port, "C").0, "discarded");
    assert_eq!(idea_in(port, "E").0, "discarded");
    let e = out["branched idea ".len()..].split(' ').next().unwrap();
    let restore = call(port, "POST", "/api/ideas/restore", &token, &format!(r#"{{"id": "{e}"}}"#)).1;
    assert!(restore.contains(r#""ok":true"#), "{restore}");
    let (_, terminal) = call(port, "POST", &format!("/api/term?idea={e}"), &token, "");
    let tid: String = terminal.split_once(r#""id":"#).unwrap().1.chars().take_while(char::is_ascii_digit).collect();
    assert!(!tid.is_empty(), "{terminal}");
    git(&dir, &["worktree", "remove", wt(e).to_str().unwrap()]);
    let read_terminal = || call(port, "GET", &format!("/api/term/read?id={tid}"), &token, "");
    assert_eq!(read_terminal().0, 200);
    let delete = |who, id| call(port, "POST", "/api/ideas/delete", who, &format!(r#"{{"id": "{id}"}}"#));
    assert_eq!(delete(&agent, e).0, 403);
    assert!(delete(&token, &d).1.contains("isn't discarded or merged"));
    assert!(delete(&token, &c).1.contains("Delete the ideas under C first"));
    for id in [e, &c, &b] {
        let (_, deleted) = delete(&token, id);
        assert!(deleted.contains(r#""ok":true"#), "{deleted}");
        assert_eq!(git(&dir, &["branch", "--list", &format!("idea/{id}")]), "");
        assert!(!common.join(format!("grove/ideas/{id}.toml")).exists());
        assert!(!wt(id).exists());
        assert!(!call(port, "GET", "/api/ideas", "", "").1.contains(&format!(r#""id":"{id}""#)));
    }
    assert_eq!(read_terminal().0, 400);

    drop(_server);
    let _ = std::fs::remove_dir_all(&dir);
}

/// An idea on another idea merges into that one and nothing further, while
/// that one is idle.
#[test]
fn an_idea_merges_only_into_its_parent() {
    let dir = repo_named("grove-mergeparent-test");
    let common = dir.join(".git");
    let wt = |id: &str| common.join("grove/worktrees").join(id);
    let commit = |id: &str, file: &str, text: &str| {
        std::fs::write(wt(id).join(file), text).unwrap();
        git(&wt(id), &["add", "."]);
        git(&wt(id), &["commit", "-qm", file]);
    };
    let make = |name: &str, from: Option<&str>| -> String {
        let mut args = vec!["branch", name];
        if let Some(f) = from { args.extend(["--from", f]); }
        let (ok, out) = grove(&dir, &[], &args);
        assert!(ok, "{out}");
        let id = out["branched idea ".len()..].split(' ').next().unwrap().to_string();
        commit(&id, &format!("{name}.txt"), &format!("{name}\n"));
        id
    };
    let head = |r: &str| git(&dir, &["rev-parse", r]);
    // P on HEAD, and U beside it; on P: K, S (its sibling) and X, which
    // conflicts with K; and G on K.
    let p = make("P", None);
    let u = make("U", None);
    let k = make("K", Some(&p));
    let s = make("S", Some(&p));
    let x = make("X", Some(&p));
    commit(&x, "K.txt", "x\n");
    let g = make("G", Some(&k));
    fake_agents(&common, &["fake"]);
    let (_server, port, token) = serve(&dir, &[]);
    let merge = |id: &str| call(port, "POST", "/api/ideas/merge", &token, &format!(r#"{{"id": "{id}"}}"#));
    let (root, p_head, k_head, u_head) = (head("HEAD"), head(&format!("idea/{p}")), head(&format!("idea/{k}")), head(&format!("idea/{u}")));
    let unmoved = || {
        assert_eq!((head("HEAD"), head(&format!("idea/{p}")), head(&format!("idea/{k}"))), (root.clone(), p_head.clone(), k_head.clone()));
        assert_eq!(idea_in(port, "K").0, "active");
    };

    // Refused while P isn't idle: changes that aren't committed, though none
    // are in the way; an agent's turn; a rebase stopped there.
    std::fs::write(wt(&p).join("wip.txt"), "wip\n").unwrap();
    let (status, out) = merge(&k);
    assert!(status == 400 && out.contains("cannot merge K into P yet: that idea isn't idle (waiting for uncommitted changes)"), "{out}");
    assert_eq!(std::fs::read_to_string(wt(&p).join("wip.txt")).unwrap(), "wip\n");
    unmoved();
    std::fs::remove_file(wt(&p).join("wip.txt")).unwrap();
    let sid = acp_open(port, &token, &p, "fake");
    acp_prompt(port, &token, &p, "fake", &sid, "wait");
    assert_eq!(status_soon(port, &p, "working").0, "working");
    let (status, out) = merge(&k);
    assert!(status == 400 && out.contains("(waiting for the agent to finish)"), "{out}");
    unmoved();
    post_json(port, &token, "/api/acp/cancel", serde_json::json!({"idea": p, "agent": "fake", "session": sid}));
    assert_eq!(status_soon(port, &p, "done").0, "done");
    git(&wt(&p), &["checkout", "-q", "--detach"]);
    let (status, out) = merge(&k);
    assert!(status == 400 && out.contains("cannot merge K into P: finish or abort the rebase in"), "{out}");
    unmoved();
    git(&wt(&p), &["checkout", "-q", &format!("idea/{p}")]);

    // Merged: P has K's commit, in its worktree too, and HEAD and U stay
    // where they were. K shows as merged on P, G is P's now, S follows, and
    // X, conflicting, is left as it was.
    let x_head = head(&format!("idea/{x}"));
    let (status, out) = merge(&k);
    assert!(status == 200 && out.contains("merged K into P; not rebased onto it, so flagged: X (conflicts in: K.txt)"), "{out}");
    assert_eq!((head("HEAD"), head(&format!("idea/{u}"))), (root.clone(), u_head));
    assert_eq!(head(&format!("idea/{p}")), k_head);
    assert_eq!(git(&wt(&p), &["status", "--porcelain"]), "");
    assert!(wt(&p).join("K.txt").exists() && !dir.join("K.txt").exists() && !dir.join("P.txt").exists());
    assert_eq!(idea_in(port, "P").0, "active");
    let k_now = idea_in(port, "K");
    assert_eq!((k_now.0.as_str(), k_now.4.as_str(), wt(&k).exists()), ("merged", p.as_str(), false));
    for (name, id) in [("G", &g), ("S", &s)] {
        assert_eq!(idea_in(port, name), ("active".into(), false, false, String::new(), p.clone()), "{name}");
        assert!(wt(id).join("K.txt").exists(), "{name}");
    }
    assert_eq!((head(&format!("idea/{x}")), idea_in(port, "X").4), (x_head, p.clone()));

    // P behind HEAD: S still merges into it (from the command line too), as
    // only its own parent counts.
    git(&dir, &["commit", "-q", "--allow-empty", "-m", "root moves"]);
    let root = head("HEAD");
    let (status, out) = merge(&s);
    assert!(status == 200 && out.contains("merged S into P"), "{out}");
    assert_eq!(head("HEAD"), root);
    let (ok, out) = grove(&dir, &[], &["merge", &x]);
    assert!(!ok && out.contains("X conflicts with P's head (conflicts in: K.txt)"), "{out}");
    let (ok, out) = grove(&dir, &[], &["merge", &g]);
    assert!(ok && out.contains("merged G into P"), "{out}");
    assert_eq!(head("HEAD"), root);
    drop(_server);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn merging_leaves_ideas_merged_by_hand_alone() {
    let dir = repo_named("grove-handmerge-test");
    let common = dir.join(".git");
    let wt = |id: &str| common.join("grove/worktrees").join(id);
    let commit = |id: &str, file: &str, text: &str, msg: &str| {
        std::fs::write(wt(id).join(file), text).unwrap();
        git(&wt(id), &["add", "."]);
        git(&wt(id), &["commit", "-qm", msg]);
    };
    let make = |name: &str, from: Option<&str>, file: &str, text: &str| -> String {
        let mut args = vec!["branch", name];
        if let Some(f) = from { args.extend(["--from", f]); }
        let (ok, out) = grove(&dir, &[], &args);
        assert!(ok, "{out}");
        let id = out["branched idea ".len()..].split(' ').next().unwrap().to_string();
        commit(&id, file, text, name);
        id
    };
    let head = |r: &str| git(&dir, &["rev-parse", r]);
    // E is merged into the root with git, not grove, so its metadata still
    // says active, and G, on E, isn't; H too, but with no fork known (a
    // branch made by hand); and P only up to its first commit. Then the root
    // changes their files further.
    let e = make("E", None, "idea-e.txt", "e\n");
    let g = make("G", Some(&e), "idea-g.txt", "g\n");
    let h = make("H", None, "idea-h.txt", "h\n");
    let meta = common.join("grove/ideas").join(format!("{h}.toml"));
    let text = std::fs::read_to_string(&meta).unwrap();
    let fork_line = text.lines().find(|l| l.starts_with("fork = ")).unwrap().to_string();
    std::fs::write(&meta, text.replace(&fork_line, "fork = \"\"")).unwrap();
    let p = make("P", None, "idea-p.txt", "p\n");
    commit(&p, "idea-p2.txt", "p2\n", "P2");
    for r in [format!("idea/{e}"), format!("idea/{h}"), format!("idea/{p}~1")] {
        git(&dir, &["merge", "-q", "--no-edit", &r]);
    }
    for f in ["idea-e.txt", "idea-h.txt", "idea-p.txt"] {
        std::fs::write(dir.join(f), "edited\n").unwrap();
    }
    git(&dir, &["commit", "-qam", "edit them"]);
    let (e_head, h_head) = (head(&format!("idea/{e}")), head(&format!("idea/{h}")));
    let f = make("F", None, "idea-f.txt", "f\n");
    let (_server, port, token) = serve(&dir, &[]);
    assert_eq!(idea_in(port, "E").0, "merged");
    assert_eq!(idea_in(port, "H").0, "merged");
    assert_eq!(idea_in(port, "P").0, "active");

    // Merging F restacks the tree, but E's and H's commits are in the root
    // already: replaying them would make new commits off the root, and them
    // active ideas again. G goes to the root, as if E had been merged with
    // grove, and P replays only the commit the root hasn't.
    let (status, merged) = call(port, "POST", "/api/ideas/merge", &token, &format!(r#"{{"id": "{f}"}}"#));
    assert_eq!(status, 200, "{merged}");
    assert!(merged.contains("merged F into main; every other idea on it is up to date"), "{merged}");
    assert_eq!(head(&format!("idea/{e}")), e_head);
    assert_eq!(idea_in(port, "E").0, "merged");
    assert_eq!(head(&format!("idea/{h}")), h_head);
    assert_eq!(idea_in(port, "H").0, "merged");
    assert_eq!(idea_in(port, "G"), ("active".into(), false, false, String::new(), "".into()));
    assert_eq!(std::fs::read_to_string(wt(&g).join("idea-e.txt")).unwrap(), "edited\n");
    assert!(wt(&g).join("idea-f.txt").exists() && wt(&g).join("idea-g.txt").exists());
    assert_eq!(idea_in(port, "P"), ("active".into(), false, false, String::new(), "".into()));
    assert_eq!(git(&dir, &["rev-list", "--count", &format!("HEAD..idea/{p}")]), "1");
    assert_eq!(std::fs::read_to_string(wt(&p).join("idea-p.txt")).unwrap(), "edited\n");

    // H, merged by hand, can be deleted though its metadata says active and
    // its worktree is still there; P, active, can't.
    let delete = |id: &str| call(port, "POST", "/api/ideas/delete", &token, &format!(r#"{{"id": "{id}"}}"#)).1;
    assert!(delete(&p).contains("isn't discarded or merged"));
    let deleted = delete(&h);
    assert!(deleted.contains(r#""ok":true"#), "{deleted}");
    assert_eq!(git(&dir, &["branch", "--list", &format!("idea/{h}")]), "");
    assert!(!wt(&h).exists() && !common.join(format!("grove/ideas/{h}.toml")).exists());
    drop(_server);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pins_move_over_to_head() {
    let dir = repo_named("grove-pins-test");
    let common = dir.join(".git");
    let wt = |id: &str| common.join("grove/worktrees").join(id);
    let head = git(&dir, &["rev-parse", "HEAD"]);
    // A branch dev, a commit ahead of main, and a tag at main.
    git(&dir, &["checkout", "-qb", "dev"]);
    std::fs::write(dir.join("dev.txt"), "dev\n").unwrap();
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-qm", "dev"]);
    git(&dir, &["checkout", "-q", "main"]);
    git(&dir, &["tag", "v1"]);

    // Pins from #35: main's (renamed, with sections), dev's, and v1's with a
    // worktree of grove's; an idea on main's pin, one on dev's, and one on
    // that.
    let pins = common.join("grove/pins");
    std::fs::create_dir_all(&pins).unwrap();
    std::fs::create_dir_all(common.join("grove/ideas")).unwrap();
    std::fs::write(pins.join("branch@main.toml"), "kind = \"branch\"\nref = \"main\"\nname = \"trunk\"\n\n[[sections]]\ninterior = \"terminal\"\nexpanded = false\nterm = 0\n").unwrap();
    std::fs::write(pins.join("branch@dev.toml"), "kind = \"branch\"\nref = \"dev\"\n").unwrap();
    std::fs::write(pins.join("tag@v1.toml"), "kind = \"tag\"\nref = \"v1\"\n").unwrap();
    git(&dir, &["worktree", "add", "-q", "--detach", wt("tag@v1").to_str().unwrap(), "v1"]);
    for (id, parent, at) in [("old", "branch@main", "main"), ("ondev", "branch@dev", "dev"), ("kid", "ondev", "dev")] {
        git(&dir, &["worktree", "add", "-q", "-b", &format!("idea/{id}"), wt(id).to_str().unwrap(), at]);
        let fork = git(&dir, &["rev-parse", at]);
        std::fs::write(common.join(format!("grove/ideas/{id}.toml")), format!("id = \"{id}\"\nname = \"{id}\"\nparent = \"{parent}\"\nfork = \"{fork}\"\nstatus = \"active\"\n")).unwrap();
    }
    // No gh: pull requests are off, so no pin becomes one.
    let (_server, port, _token) = serve(&dir, &[("PATH", Path::new("/usr/bin:/bin"))]);

    // The first read moves them over: main's pin gives HEAD its name and
    // sections, and its idea hangs from HEAD; dev's and v1's are dropped,
    // v1's worktree with it, and dev's ideas hang from the node they fork
    // from, HEAD.
    let tree = call(port, "GET", "/api/ideas", "", "").1;
    assert!(tree.contains(&format!(r#""head":"{head}","id":"","kind":"head","missing":0,"name":"trunk","parent":null,"pull":0,"sections":[{{"expanded":false,"interior":"terminal","term":0}}]"#)), "{tree}");
    assert_eq!(idea_in(port, "old"), ("active".into(), false, false, String::new(), "".into()));
    assert_eq!(idea_in(port, "ondev").4, "");
    assert_eq!(idea_in(port, "kid").4, "ondev");
    assert!(std::fs::read_to_string(common.join("grove/ideas/old.toml")).unwrap().contains("parent = \"\""));
    assert!(!wt("tag@v1").exists());
    assert_eq!(std::fs::read_dir(&pins).unwrap().count(), 0);
    assert!(std::fs::read_to_string(common.join("grove/root.toml")).unwrap().contains("name = \"trunk\""));

    // grove pin is gone.
    let (ok, out) = grove(&dir, &[], &["pin", "dev"]);
    assert!(!ok && out.contains("unknown command pin"), "{out}");
    drop(_server);
    let _ = std::fs::remove_dir_all(&dir);
}

// A gh that answers from files in a directory of its own: each call's key is
// its first two arguments, and its third if that's a number (pr-view-7);
// $FAKE_GH/<key>.sh is run if there's one, else <key> printed, else it
// fails. Every call is logged to $FAKE_GH/log.
fn fake_gh(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("{tag}-gh-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("bin")).unwrap();
    let dir = dunce::canonicalize(&dir).unwrap();
    let gh = dir.join("bin/gh");
    std::fs::write(&gh, r#"#!/bin/sh
key="$1-$2"
case "$3" in ''|*[!0-9]*) ;; *) key="$key-$3";; esac
echo "$key $*" >> "$FAKE_GH/log"
if [ -f "$FAKE_GH/$key.sh" ]; then exec sh "$FAKE_GH/$key.sh" "$@"; fi
if [ -f "$FAKE_GH/$key" ]; then cat "$FAKE_GH/$key"; exit 0; fi
echo "fake gh: nothing for $key" >&2
exit 1
"#).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
    dir
}

// A pull request as gh pr list --json prints it.
fn gh_pr(number: i64, head: &str, base: &str, author: &str, state: &str) -> String {
    format!(r#"{{"author":{{"login":"{author}"}},"baseRefName":"{base}","headRefName":"{head}","isCrossRepository":false,"isDraft":false,"mergeable":"MERGEABLE","number":{number},"reviewDecision":"APPROVED","state":"{state}","statusCheckRollup":[{{"conclusion":"SUCCESS","status":"COMPLETED"}}],"title":"PR {number}","updatedAt":"2026-12-18T10:00:00Z","url":"https://github.com/o/r/pull/{number}"}}"#)
}

#[test]
fn viewing_pull_requests() {
    let dir = repo_named("grove-prs-test");
    let common = dir.join(".git");
    let gh = fake_gh("grove-prs-test");
    let origin = gh.join("origin.git");
    git(&dir, &["init", "-q", "--bare", origin.to_str().unwrap()]);
    git(&dir, &["branch", "-M", "main"]);
    git(&dir, &["remote", "add", "origin", origin.to_str().unwrap()]);
    git(&dir, &["push", "-qu", "origin", "main"]);
    // feat, a pull request into main, and feat2 stacked on it.
    git(&dir, &["checkout", "-qb", "feat"]);
    std::fs::write(dir.join("feat.txt"), "feat\n").unwrap();
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-qm", "feat"]);
    git(&dir, &["push", "-q", "origin", "feat"]);
    git(&dir, &["checkout", "-q", "main"]);
    git(&dir, &["branch", "-qD", "feat"]);
    let w = |name: &str, text: &str| std::fs::write(gh.join(name), text).unwrap();
    w("repo-view", r#"{"nameWithOwner":"o/r"}"#);
    w("api-user", "me\n");
    w("pr-list", &format!("[{},{}]", gh_pr(7, "feat", "main", "alice", "OPEN"), gh_pr(8, "feat2", "feat", "me", "OPEN")));
    w("pr-view-7", &gh_pr(7, "feat", "main", "alice", "OPEN"));
    let path = format!("{}:/usr/bin:/bin", gh.join("bin").display());
    let (_server, port, token) = serve(&dir, &[("PATH", Path::new(&path)), ("FAKE_GH", &gh)]);
    let post = |path: &str, body: &str| call(port, "POST", path, &token, body).1;

    // gh resolves the repository: pull requests are on.
    let r = post("/api/prs/refresh", "{}");
    assert!(r.contains(r#""ok":true,"on":true,"said":[],"toast":"""#), "{r}");
    assert!(call(port, "GET", "/api/ideas", "", "").1.contains(r#""prs":{"on":true,"why":""}"#));

    // The picker: mine by default, stacked by base; anyone's remembered.
    let r = post("/api/prs/list", "{}");
    assert!(r.contains(r#""number":8"#) && !r.contains(r#""number":7"#) && r.contains(r#""viewer":"me""#), "{r}");
    let r = post("/api/prs/list", r#"{"author": "any", "updated": "any"}"#);
    assert!(r.contains(r#""depth":0,"draft":false,"head":"feat","number":7"#) && r.contains(r#""depth":1,"draft":false,"head":"feat2","number":8"#), "{r}");
    assert!(r.find(r#""number":7"#) < r.find(r#""number":8"#), "{r}");
    let prefs = std::fs::read_to_string(common.join("grove/prefs.toml")).unwrap();
    assert!(prefs.contains("picker_author = \"any\""), "{prefs}");
    assert!(post("/api/prs/list", r#"{"status": "sideways"}"#).contains(r#""ok":false"#));

    // Viewing #7: a node hanging from HEAD, its branch checked out in a
    // worktree of grove's, fetched and tracked by git alone (no local
    // branch yet, and not a fork's), with no second ask whether gh works.
    // It starts with no sections, though HEAD has one.
    assert_eq!(post("/api/ideas/layout", r#"{"id": "", "sections": [{"interior": "ide"}]}"#), r#"{"id":"","ok":true}"#);
    let before = std::fs::read_to_string(gh.join("log")).unwrap();
    assert_eq!(post("/api/prs/view", r#"{"number": 7}"#), r#"{"id":"pr@7","ok":true}"#);
    let wt7 = common.join("grove/worktrees/pr@7");
    assert_eq!(git(&wt7, &["rev-parse", "--abbrev-ref", "HEAD"]), "feat");
    assert_eq!(git(&wt7, &["rev-parse", "--abbrev-ref", "@{upstream}"]), "origin/feat");
    let log = std::fs::read_to_string(gh.join("log")).unwrap();
    assert_eq!(&log[before.len()..], "pr-view-7 pr view 7 --json number,title,author,headRefName,baseRefName,isDraft,state,reviewDecision,statusCheckRollup,mergeable,updatedAt,url,isCrossRepository\n");
    let tree = call(port, "GET", "/api/ideas", "", "").1;
    assert!(tree.contains(r#""author":"alice","base":"main","basePr":0,"#), "{tree}");
    assert!(tree.contains(r#""id":"pr@7","kind":"pr","loose":false,"mergeable":"MERGEABLE","missing":0,"name":"PR 7","number":7,"parent":"","#), "{tree}");
    let nodes: serde_json::Value = serde_json::from_str(&tree).unwrap();
    let sections = |id: &str| nodes["ideas"].as_array().unwrap().iter().find(|n| n["id"] == id).unwrap()["sections"].as_array().unwrap().len();
    assert_eq!((sections(""), sections("pr@7")), (1, 0), "{tree}");
    assert!(post("/api/prs/view", r#"{"number": 7}"#).contains("#7 is viewed already"));

    // An idea on it merges into its branch, which then has commits to push.
    let a = id_of(&post("/api/ideas/branch", r#"{"from": "pr@7", "name": "fix"}"#));
    let wa = common.join("grove/worktrees").join(&a);
    assert_eq!(git(&wa, &["rev-parse", "HEAD"]), git(&wt7, &["rev-parse", "HEAD"]));
    std::fs::write(wa.join("fix.txt"), "fix\n").unwrap();
    git(&wa, &["add", "."]);
    git(&wa, &["commit", "-qm", "fix"]);
    let r = post("/api/ideas/merge", &format!(r#"{{"id": "{a}"}}"#));
    assert!(r.contains("merged fix into #7") && r.contains("has commits to push"), "{r}");
    assert_eq!(git(&wt7, &["rev-parse", "HEAD"]), git(&dir, &["rev-parse", &format!("idea/{a}")]));

    // Stopping viewing it needs confirming with an idea on it.
    let b = id_of(&post("/api/ideas/branch", r#"{"from": "pr@7"}"#));
    assert!(post("/api/prs/unview", r#"{"id": "pr@7"}"#).contains("needs confirming"));
    assert_eq!(post("/api/prs/unview", r#"{"id": "pr@7", "yes": true}"#), r#"{"id":"pr@7","ok":true}"#);
    assert!(!wt7.exists() && !common.join("grove/prs/7.toml").exists());
    assert_eq!(idea_in(port, &b).0, "discarded");

    // Viewed again, then merged on GitHub: the next refresh takes it away,
    // fast-forwards main, and moves its idea onto HEAD.
    git(&dir, &["branch", "-qD", "feat"]);
    assert_eq!(post("/api/prs/view", r#"{"number": 7}"#), r#"{"id":"pr@7","ok":true}"#);
    id_of(&post("/api/ideas/branch", r#"{"from": "pr@7", "name": "later"}"#));
    git(&dir, &["push", "-q", "origin", "refs/remotes/origin/feat:refs/heads/main"]);
    w("pr-list", "[]");
    w("pr-view-7", &gh_pr(7, "feat", "main", "alice", "MERGED"));
    let r = post("/api/prs/refresh", "{}");
    assert!(r.contains("#7 (PR 7) was merged into main; its idea moved to main"), "{r}");
    assert_eq!(git(&dir, &["rev-parse", "HEAD"]), git(&dir, &["rev-parse", "origin/main"]));
    assert!(!common.join("grove/prs/7.toml").exists() && !wt7.exists());
    assert_eq!(idea_in(port, "later").4, "");

    // Viewed again, with a commit of its own here, and two ideas on it; then
    // closed on GitHub without merging. Its ideas are discarded, but not while
    // one has changes that aren't committed.
    w("pr-view-7", &gh_pr(7, "feat", "main", "alice", "OPEN"));
    git(&dir, &["branch", "-qD", "feat"]);
    assert_eq!(post("/api/prs/view", r#"{"number": 7}"#), r#"{"id":"pr@7","ok":true}"#);
    let commit = |wt: &Path, file: &str| {
        std::fs::write(wt.join(file), "x\n").unwrap();
        git(wt, &["add", "."]);
        git(wt, &["commit", "-qm", file]);
    };
    commit(&wt7, "feat-more.txt");
    let d = id_of(&post("/api/ideas/branch", r#"{"from": "pr@7", "name": "doomed"}"#));
    let wd = common.join("grove/worktrees").join(&d);
    commit(&wd, "doomed.txt");
    let e = id_of(&post("/api/ideas/branch", &format!(r#"{{"from": "{d}", "name": "doomed child"}}"#)));
    let we = common.join("grove/worktrees").join(&e);
    commit(&we, "child.txt");
    commit(&dir, "main-more.txt");
    std::fs::write(wd.join("wip.txt"), "wip\n").unwrap();
    w("pr-view-7", &gh_pr(7, "feat", "main", "alice", "CLOSED"));
    let r = post("/api/prs/refresh", "{}");
    assert!(r.contains("#7 was closed: it stays until the changes in doomed are committed or removed"), "{r}");
    assert!(common.join("grove/prs/7.toml").exists() && wd.exists());
    std::fs::remove_file(wd.join("wip.txt")).unwrap();
    let r = post("/api/prs/refresh", "{}");
    assert!(r.contains("#7 (PR 7) was closed without merging; its 2 ideas discarded"), "{r}");
    assert!(!common.join("grove/prs/7.toml").exists() && !wt7.exists());
    assert_eq!(idea_in(port, "doomed").0, "discarded");
    assert_eq!(idea_in(port, "doomed child").0, "discarded");
    // Restored, each comes onto HEAD (the child onto its parent) and is
    // rebased there at once: only its own commits, not the closed pull
    // request's.
    assert!(post("/api/ideas/restore", &format!(r#"{{"id": "{d}"}}"#)).contains(r#""ok":true"#));
    assert_eq!(idea_in(port, "doomed").4, "");
    assert_eq!(follow_in(port, "doomed"), (String::new(), String::new(), false));
    assert!(wd.join("doomed.txt").exists() && wd.join("main-more.txt").exists() && !wd.join("feat-more.txt").exists());
    assert_eq!(git(&dir, &["rev-list", "--count", &format!("HEAD..idea/{d}")]), "1");
    assert!(post("/api/ideas/restore", &format!(r#"{{"id": "{e}"}}"#)).contains(r#""ok":true"#));
    assert_eq!(idea_in(port, "doomed child").4, d);
    assert!(we.join("child.txt").exists() && we.join("doomed.txt").exists() && we.join("main-more.txt").exists() && !we.join("feat-more.txt").exists());
    drop(_server);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&gh);
}

#[test]
fn pull_requests_have_a_base() {
    // A viewed pull request's base (#55) is where its branch meets its base
    // branch; one stacked on a pull request that's squash-merged keeps its
    // own commits as its diff until it's rebased.
    let dir = repo_named("grove-prbase-test");
    let common = dir.join(".git");
    let gh = fake_gh("grove-prbase-test");
    let origin = gh.join("origin.git");
    git(&dir, &["init", "-q", "--bare", origin.to_str().unwrap()]);
    git(&dir, &["branch", "-M", "main"]);
    git(&dir, &["remote", "add", "origin", origin.to_str().unwrap()]);
    git(&dir, &["push", "-qu", "origin", "main"]);
    let main0 = git(&dir, &["rev-parse", "HEAD"]);
    let commit = |wt: &Path, file: &str| {
        std::fs::write(wt.join(file), "x\n").unwrap();
        git(wt, &["add", "."]);
        git(wt, &["commit", "-qm", file]);
    };
    git(&dir, &["checkout", "-qb", "feat"]);
    commit(&dir, "feat.txt");
    let feat = git(&dir, &["rev-parse", "HEAD"]);
    git(&dir, &["checkout", "-qb", "feat2"]);
    commit(&dir, "feat2.txt");
    git(&dir, &["push", "-q", "origin", "feat", "feat2"]);
    git(&dir, &["checkout", "-q", "main"]);
    git(&dir, &["branch", "-qD", "feat", "feat2"]);
    let w = |name: &str, text: &str| std::fs::write(gh.join(name), text).unwrap();
    w("repo-view", r#"{"nameWithOwner":"o/r"}"#);
    w("api-user", "me\n");
    w("pr-list", &format!("[{},{}]", gh_pr(7, "feat", "main", "me", "OPEN"), gh_pr(8, "feat2", "feat", "me", "OPEN")));
    w("pr-view-7", &gh_pr(7, "feat", "main", "me", "OPEN"));
    w("pr-view-8", &gh_pr(8, "feat2", "feat", "me", "OPEN"));
    let path = format!("{}:/usr/bin:/bin", gh.join("bin").display());
    let (_server, port, token) = serve(&dir, &[("PATH", Path::new(&path)), ("FAKE_GH", &gh)]);
    let post = |path: &str, body: &str| call(port, "POST", path, &token, body).1;
    assert!(post("/api/prs/refresh", "{}").contains(r#""ok":true"#));
    assert_eq!(post("/api/prs/view", r#"{"number": 7}"#), r#"{"id":"pr@7","ok":true}"#);
    assert_eq!(post("/api/prs/view", r#"{"number": 8}"#), r#"{"id":"pr@8","ok":true}"#);
    let (wt7, wt8) = (common.join("grove/worktrees/pr@7"), common.join("grove/worktrees/pr@8"));
    let base = |wt: &Path| git(wt, &["rev-parse", "refs/worktree/base"]);
    assert_eq!(base(&wt7), main0);
    assert_eq!(base(&wt8), feat);

    // #7 squash-merged into main; #8 retargeted onto main.
    git(&dir, &["checkout", "-qb", "squash", "origin/main"]);
    git(&dir, &["merge", "-q", "--squash", "origin/feat"]);
    git(&dir, &["commit", "-qm", "feat (#7)"]);
    git(&dir, &["push", "-q", "origin", "squash:main"]);
    let squash = git(&dir, &["rev-parse", "HEAD"]);
    git(&dir, &["checkout", "-q", "main"]);
    git(&dir, &["branch", "-qD", "squash"]);
    w("pr-list", &format!("[{}]", gh_pr(8, "feat2", "main", "me", "OPEN")));
    w("pr-view-7", &gh_pr(7, "feat", "main", "me", "MERGED"));
    let r = post("/api/prs/refresh", "{}");
    assert!(r.contains("#7 (PR 7) was merged into main"), "{r}");
    // The refresh rebases #8 onto main at once, and its base follows: its
    // Diff is still only its own change.
    assert_eq!(base(&wt8), squash);
    assert_eq!(git(&wt8, &["diff", "--name-only", &squash, "HEAD"]), "feat2.txt");
    drop(_server);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&gh);
}

#[test]
fn without_gh_pull_requests_are_off() {
    let dir = repo_named("grove-nogh-test");
    git(&dir, &["remote", "add", "origin", "https://github.com/o/r.git"]);
    let (_server, port, token) = serve(&dir, &[("PATH", Path::new("/usr/bin:/bin"))]);
    let post = |path: &str, body: &str| call(port, "POST", path, &token, body).1;
    // A GitHub remote and no gh: the toast says what to install, once.
    let r = post("/api/prs/refresh", "{}");
    assert!(r.contains(r#""on":false"#) && r.contains(r#""toast":"Install gh"#) && r.contains(r#""why":"gh not found""#), "{r}");
    assert!(post("/api/prs/refresh", "{}").contains(r#""toast":"""#));
    assert!(post("/api/prs/list", "{}").contains(r#""error":"gh not found"#));
    assert!(post("/api/prs/view", r#"{"number": 3}"#).contains(r#""ok":false"#));
    assert_eq!(post("/api/prefs", r#"{"key": "toast_off", "value": "1"}"#), r#"{"key":"toast_off","ok":true}"#);
    assert!(post("/api/prefs", r#"{"key": "nope", "value": "1"}"#).contains("no preference nope"));
    drop(_server);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn opening_and_merging_pull_requests() {
    let dir = repo_named("grove-open-test");
    let common = dir.join(".git");
    let gh = fake_gh("grove-open-test");
    let origin = gh.join("origin.git");
    git(&dir, &["init", "-q", "--bare", origin.to_str().unwrap()]);
    git(&dir, &["branch", "-M", "main"]);
    git(&dir, &["remote", "add", "origin", origin.to_str().unwrap()]);
    git(&dir, &["push", "-qu", "origin", "main"]);
    let w = |name: &str, text: &str| std::fs::write(gh.join(name), text).unwrap();
    w("repo-view", r#"{"nameWithOwner":"o/r","squashMergeAllowed":true,"mergeCommitAllowed":false,"rebaseMergeAllowed":true}"#);
    w("pr-create", "https://github.com/o/r/pull/9\n");
    w("pr-view-9", &gh_pr(9, "try-a-cache", "main", "me", "OPEN"));
    // Merging on GitHub: the branch lands on main.
    w("pr-merge-9.sh", &format!("git --git-dir={} update-ref refs/heads/main refs/heads/try-a-cache\n", origin.display()));
    // #10 is stacked on #9; asked for those into try-a-cache, gh gives it.
    w("pr-list.sh", &format!("case \"$*\" in *'--base try-a-cache'*) echo '[{}]';; *) echo '[]';; esac\n", gh_pr(10, "on-cache", "try-a-cache", "me", "OPEN")));
    w("pr-edit-10", "");
    let path = format!("{}:/usr/bin:/bin", gh.join("bin").display());
    let (_server, port, token) = serve(&dir, &[("PATH", Path::new(&path)), ("FAKE_GH", &gh)]);
    let post = |path: &str, body: &str| call(port, "POST", path, &token, body).1;

    // The Open PR dialog: a branch named after the idea, into HEAD's.
    let a = id_of(&post("/api/ideas/branch", r#"{"from": "", "name": "Try a cache"}"#));
    let r = post("/api/prs/promote-info", &format!(r#"{{"id": "{a}"}}"#));
    assert_eq!(r, format!(r#"{{"base":"main","branch":"try-a-cache","error":"","id":"{a}","invalid":false,"local":false,"ok":true,"parent":"main","remote":false,"title":"Try a cache"}}"#));
    assert!(post("/api/prs/promote-info", &format!(r#"{{"id": "{a}", "branch": "main"}}"#)).contains(r#""local":true"#));
    let open = format!(r#"{{"id": "{a}", "body": "Faster."}}"#);
    assert!(post("/api/prs/open", &open).contains("has no commits that main hasn't"), "nothing to open");
    let wa = common.join("grove/worktrees").join(&a);
    std::fs::write(wa.join("cache.txt"), "cache\n").unwrap();
    git(&wa, &["add", "."]);
    git(&wa, &["commit", "-qm", "cache"]);
    let kid = id_of(&post("/api/ideas/branch", &format!(r#"{{"from": "{a}", "name": "kid"}}"#)));
    // An idea on an idea isn't opened as a pull request.
    assert!(post("/api/prs/open", &format!(r#"{{"id": "{kid}"}}"#)).contains("is an idea on an idea"));

    // Opened: pushed, gh pr create into main, and the idea's node is the
    // pull request's, in the same worktree, its idea on it.
    assert_eq!(post("/api/prs/open", &open), r#"{"id":"pr@9","ok":true}"#);
    let log = std::fs::read_to_string(gh.join("log")).unwrap();
    assert!(log.contains("pr create --base main --head try-a-cache --title Try a cache --body Faster."), "{log}");
    assert_eq!(git(&wa, &["rev-parse", "--abbrev-ref", "HEAD"]), "try-a-cache");
    assert_eq!(git(&dir, &["ls-remote", "--heads", "origin", "try-a-cache"]).len() > 0, true);
    assert!(!common.join(format!("grove/ideas/{a}.toml")).exists());
    let tree = call(port, "GET", "/api/ideas", "", "").1;
    assert!(tree.contains(r#""id":"pr@9","kind":"pr","loose":false,"mergeable":"MERGEABLE","missing":0,"name":"Try a cache","number":9,"parent":"""#), "{tree}");
    assert!(!tree.contains(&format!(r#""id":"{a}""#)), "{tree}");
    assert_eq!(idea_in(port, "kid").4, "pr@9");

    // Push and pull its branch.
    std::fs::write(wa.join("more.txt"), "more\n").unwrap();
    git(&wa, &["add", "."]);
    git(&wa, &["commit", "-qm", "more"]);
    assert_eq!(post("/api/prs/push", r#"{"id": "pr@9"}"#), r#"{"message":"pushed 1 commits","ok":true}"#);
    assert_eq!(post("/api/prs/push", r##"{"id": "#9"}"##), r#"{"message":"nothing to push","ok":true}"#);
    assert_eq!(post("/api/prs/pull", r#"{"id": "pr@9"}"#), r#"{"message":"up to date","ok":true}"#);

    // The Merge PR dialog: the methods allowed, squash first.
    let r = post("/api/prs/merge-info", r#"{"id": "pr@9"}"#);
    assert!(r.contains(r#""block":"","checks":"passing""#) && r.contains(r#""method":"squash","methods":["squash","rebase"]"#), "{r}");
    assert!(post("/api/prs/merge", r#"{"id": "pr@9", "method": "merge"}"#).contains("doesn't allow merge merges"));

    // Merged: main fast-forwards, the branch goes here and on the remote,
    // and its idea moves onto HEAD.
    let r = post("/api/prs/merge", r#"{"id": "pr@9", "method": "rebase"}"#);
    assert!(r.contains("merged #9 (rebase) on GitHub: #9 (PR 9) was merged into main; its idea moved to main"), "{r}");
    assert!(!r.contains("kept here") && !r.contains("wasn't deleted"), "{r}");
    // The pull request stacked on it moved onto main before its base went.
    assert!(r.contains("; #10 now merges into main"), "{r}");
    let log = std::fs::read_to_string(gh.join("log")).unwrap();
    assert!(log.contains("pr list --base try-a-cache --state open") && log.contains("\npr-edit-10 pr edit 10 --base main\n"), "{log}");
    assert_eq!(git(&dir, &["rev-parse", "HEAD"]), git(&dir, &["rev-parse", "origin/main"]));
    assert!(git(&dir, &["ls-remote", "--heads", "origin", "try-a-cache"]).is_empty());
    assert!(!wa.exists() && !common.join("grove/prs/9.toml").exists());
    assert_eq!(idea_in(port, "kid").4, "");
    assert!(std::fs::read_to_string(common.join("grove/prefs.toml")).unwrap().contains("merge_method = \"rebase\""));
    drop(_server);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&gh);
}

/// Merging a pull request through grove, from the page and from the command
/// line, hangs the viewed ones stacked on it from their new base at once,
/// with no refresh in between.
#[test]
fn merging_rehangs_the_pull_requests_stacked_on_it() {
    let dir = repo_named("grove-rehang-test");
    let common = dir.join(".git");
    let gh = fake_gh("grove-rehang-test");
    let origin = gh.join("origin.git");
    git(&dir, &["init", "-q", "--bare", origin.to_str().unwrap()]);
    git(&dir, &["branch", "-M", "main"]);
    git(&dir, &["remote", "add", "origin", origin.to_str().unwrap()]);
    git(&dir, &["push", "-qu", "origin", "main"]);
    // main <- low (#5) <- feat (#7) <- feat2 (#8), feat3 (#9) and feat4
    // (#10); all but #10 are viewed.
    let push = |branch: &str, from: &str| {
        git(&dir, &["checkout", "-qb", branch, from]);
        std::fs::write(dir.join(format!("{branch}.txt")), "x\n").unwrap();
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "-qm", branch]);
        git(&dir, &["push", "-q", "origin", branch]);
    };
    push("low", "main");
    push("feat", "low");
    push("feat2", "feat");
    push("feat3", "feat");
    git(&dir, &["checkout", "-q", "main"]);
    git(&dir, &["branch", "-qD", "low", "feat", "feat2", "feat3"]);
    let w = |name: &str, text: &str| std::fs::write(gh.join(name), text).unwrap();
    let open = |n: i64, head: &str, base: &str| gh_pr(n, head, base, "me", "OPEN");
    w("repo-view", r#"{"nameWithOwner":"o/r"}"#);
    for (n, head, base) in [(5, "low", "main"), (7, "feat", "low"), (8, "feat2", "feat"), (9, "feat3", "feat")] {
        w(&format!("pr-view-{n}"), &open(n, head, base));
    }
    w("pr-list.sh", &format!(
        "case \"$*\" in\n*'--base feat '*) echo '[{},{},{}]';;\n*'--base low '*) echo '[{}]';;\n*'--head low '*) echo '[{}]';;\n*) echo '[]';;\nesac\n",
        open(8, "feat2", "feat"), open(9, "feat3", "feat"), open(10, "feat4", "feat"), open(8, "feat2", "low"), open(5, "low", "main"),
    ));
    let land = |from: &str, to: &str| format!("git --git-dir={} update-ref refs/heads/{to} refs/heads/{from}\n", origin.display());
    w("pr-merge-7.sh", &land("feat", "low"));
    w("pr-merge-5.sh", &land("low", "main"));
    // gh can't move #9: there's no pr-edit-9.
    w("pr-edit-8", "");
    w("pr-edit-10", "");
    let path = format!("{}:/usr/bin:/bin", gh.join("bin").display());
    let (server, port, token) = serve(&dir, &[("PATH", Path::new(&path)), ("FAKE_GH", &gh)]);
    let post = |path: &str, body: &str| call(port, "POST", path, &token, body).1;
    // A pull request's name, base, basePr, parent and whether it's loose, as
    // the map has them; None if it isn't on the map.
    let node = |id: &str| {
        let tree: serde_json::Value = serde_json::from_str(&call(port, "GET", "/api/ideas", "", "").1).unwrap();
        let n = tree["ideas"].as_array().unwrap().iter().find(|n| n["id"] == id)?.clone();
        let s = |k: &str| n[k].as_str().unwrap().to_string();
        Some((s("name"), s("base"), n["basePr"].as_i64().unwrap(), s("parent"), n["loose"].as_bool().unwrap()))
    };
    let at = |name: &str, base: &str, base_pr: i64, parent: &str, loose: bool| Some((name.to_string(), base.to_string(), base_pr, parent.to_string(), loose));
    for n in [5, 7, 8, 9] {
        assert_eq!(post("/api/prs/view", &format!(r#"{{"number": {n}}}"#)), format!(r#"{{"id":"pr@{n}","ok":true}}"#));
    }
    assert!(post("/api/ideas/rename", r#"{"id": "pr@8", "name": "mine"}"#).contains(r#""ok":true"#));
    assert_eq!(node("pr@8"), at("mine", "feat", 0, "pr@7", false));

    // From the page: #8 hangs from #5, keeping its name here. #9 couldn't be
    // moved, so it keeps its base, and #10 doesn't become viewed.
    let r = post("/api/prs/merge", r#"{"id": "pr@7", "method": "squash"}"#);
    assert!(r.contains("merged #7 (squash)") && r.contains("; #8, #10 now merge into low") && r.contains("(#9: fake gh"), "{r}");
    assert_eq!(node("pr@7"), None);
    assert_eq!(node("pr@8"), at("mine", "low", 5, "pr@5", false));
    assert_eq!(node("pr@9"), at("PR 9", "feat", 0, "", true));
    assert_eq!(node("pr@10"), None);
    assert!(!common.join("grove/prs/10.toml").exists());

    // From the command line: #8 hangs from HEAD.
    let env = [("PATH", path.as_str()), ("FAKE_GH", gh.to_str().unwrap())];
    let (ok, out) = grove(&dir, &env, &["merge", "#5", "--method", "squash"]);
    assert!(ok && out.contains("; #8 now merges into main"), "{out}");
    assert_eq!(node("pr@5"), None);
    assert_eq!(node("pr@8"), at("mine", "main", 0, "", false));
    drop(server);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&gh);
}

#[test]
fn pull_requests_from_the_command_line() {
    let dir = repo_named("grove-prcli-test");
    let common = dir.join(".git");
    let gh = fake_gh("grove-prcli-test");
    let origin = gh.join("origin.git");
    git(&dir, &["init", "-q", "--bare", origin.to_str().unwrap()]);
    git(&dir, &["branch", "-M", "main"]);
    git(&dir, &["remote", "add", "origin", origin.to_str().unwrap()]);
    git(&dir, &["push", "-qu", "origin", "main"]);
    git(&dir, &["checkout", "-qb", "feat"]);
    std::fs::write(dir.join("feat.txt"), "feat\n").unwrap();
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-qm", "feat"]);
    git(&dir, &["push", "-q", "origin", "feat"]);
    git(&dir, &["checkout", "-q", "main"]);
    // feat stays as a local branch: viewing leaves it to gh pr checkout.
    let w = |name: &str, text: &str| std::fs::write(gh.join(name), text).unwrap();
    w("repo-view", r#"{"nameWithOwner":"o/r"}"#);
    w("api-user", "me\n");
    // #8 is stacked on #7, and gh can't move it (no pr-edit-8).
    w("pr-list.sh", &format!("case \"$*\" in *'--base feat'*) echo '[{}]';; *) echo '[{}]';; esac\n", gh_pr(8, "feat2", "feat", "me", "OPEN"), gh_pr(7, "feat", "main", "alice", "OPEN")));
    w("pr-view-7", &gh_pr(7, "feat", "main", "alice", "OPEN"));
    w("pr-checkout-7.sh", "git fetch -q origin feat && git checkout -q feat && git branch -q -u origin/feat\n");
    w("pr-merge-7.sh", &format!("git --git-dir={} update-ref refs/heads/main refs/heads/feat\n", origin.display()));
    let path = format!("{}:/usr/bin:/bin", gh.join("bin").display());
    let env = [("PATH", path.as_str()), ("FAKE_GH", gh.to_str().unwrap())];

    // The open pull requests, anyone's.
    let (ok, out) = grove(&dir, &env, &["prs", "--author", "any", "--updated", "any"]);
    assert_eq!((ok, out.as_str()), (true, "  #7     PR 7  (alice, feat → main; passing, approved)\n"));
    let (ok, out) = grove(&dir, &env, &["prs", "--status", "sideways"]);
    assert!(!ok && out.contains("sideways"), "{out}");

    // An agent views it, and works in its worktree: current, branch from
    // it, and push what it commits.
    let agent = [env[0], env[1], ("GROVE_TOKEN", "t")];
    let (ok, out) = grove(&dir, &agent, &["view", "7", "--json"]);
    assert!(ok && out.starts_with(r#"{"id":"pr@7","message":"viewing #7 in "#), "{out}");
    let wt7 = common.join("grove/worktrees/pr@7");
    assert!(std::fs::read_to_string(gh.join("log")).unwrap().contains("\npr-checkout-7 pr checkout 7\n"));
    let (ok, out) = grove(&wt7, &env, &["current"]);
    assert!(ok && out.starts_with("id:        #7\nname:      PR 7\nbranch:    feat\n") && out.contains("\nbase:      main\n") && out.contains("\nchecks:    passing\nreview:    approved\nmergeable: mergeable\nahead:     0\nbehind:    0\n"), "{out}");
    let (ok, out) = grove(&dir, &env, &["current", "#7", "--json"]);
    assert!(ok && out.contains(r#""id":"pr@7","kind":"pr""#), "{out}");
    let (ok, out) = grove(&dir, &env, &["prs", "--viewed"]);
    assert!(ok && out.starts_with("* #7 "), "{out}");
    let (ok, out) = grove(&wt7, &agent, &["branch", "kid"]);
    assert!(ok && out.contains("(kid) from #7"), "{out}");
    std::fs::write(wt7.join("more.txt"), "more\n").unwrap();
    git(&wt7, &["add", "."]);
    git(&wt7, &["commit", "-qm", "more"]);
    let (ok, out) = grove(&wt7, &agent, &["push"]);
    assert!(ok && out.starts_with("pushed 1 commits"), "{out}");
    let (ok, out) = grove(&dir, &agent, &["push"]);
    assert!(!ok && out.contains("is for a viewed pull request's branch"), "{out}");

    // main moves on: #7 rebases onto it, and has commits to push again.
    std::fs::write(dir.join("main.txt"), "main\n").unwrap();
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-qm", "main"]);
    git(&dir, &["push", "-q", "origin", "main"]);
    let (ok, out) = grove(&dir, &agent, &["rebase", "#7"]);
    assert!(ok && out.starts_with("rebased (push it to update the pull request)"), "{out}");
    assert!(git(&dir, &["merge-base", "--is-ancestor", "main", "feat"]).is_empty());
    let (ok, out) = grove(&wt7, &agent, &["push", "--json"]);
    assert!(ok && out.starts_with(r#"{"id":"pr@7","message":"pushed 3 commits, replacing 2 (it was rebased)"#), "{out}");

    // Agents can't merge it, or stop viewing it with its idea on it; people
    // can.
    let (ok, out) = grove(&dir, &agent, &["unview", "7", "--yes"]);
    assert!(!ok && out.contains("left to people"), "{out}");
    let (ok, out) = grove(&dir, &agent, &["merge", "#7"]);
    assert!(!ok && out.contains("merging is left to people"), "{out}");
    let (ok, out) = grove(&dir, &env, &["merge", "#7", "--method", "squash"]);
    assert!(ok && out.starts_with("merged #7 (squash) on GitHub: #7 (PR 7) was merged into main; its idea moved to main"), "{out}");
    // #8 couldn't move onto main, so feat stays, here and on the remote:
    // deleting it would close #8.
    assert!(out.contains("couldn't move what's stacked on feat (#8: fake gh: nothing for pr-edit-8), so feat is kept on the remote"), "{out}");
    assert!(std::fs::read_to_string(gh.join("log")).unwrap().contains("\npr-edit-8 pr edit 8 --base main\n"));
    assert!(!git(&dir, &["ls-remote", "--heads", "origin", "feat"]).is_empty());
    assert!(!git(&dir, &["rev-parse", "--verify", "--quiet", "refs/heads/feat"]).is_empty());
    assert_eq!(git(&dir, &["rev-parse", "HEAD"]), git(&dir, &["rev-parse", "origin/main"]));
    let (ok, out) = grove(&dir, &env, &["list"]);
    assert!(ok && out.starts_with("* HEAD        main  (main)\n    ") && out.contains(" kid") && !out.contains("#7"), "{out}");

    // Without gh, pull request commands say so.
    let (ok, out) = grove(&dir, &[("PATH", "/usr/bin:/bin")], &["view", "7", "--json"]);
    assert!(!ok && out.starts_with(r#"{"error":"gh not found"#), "{out}");
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&gh);
}

#[test]
fn a_stopped_rebase_is_still_the_pull_requests() {
    let dir = repo_named("grove-prstop-test");
    let common = dir.join(".git");
    let gh = fake_gh("grove-prstop-test");
    let origin = gh.join("origin.git");
    git(&dir, &["init", "-q", "--bare", origin.to_str().unwrap()]);
    git(&dir, &["branch", "-M", "main"]);
    git(&dir, &["remote", "add", "origin", origin.to_str().unwrap()]);
    git(&dir, &["push", "-qu", "origin", "main"]);
    let commit = |wt: &Path, file: &str, text: &str| {
        std::fs::write(wt.join(file), text).unwrap();
        git(wt, &["add", "."]);
        git(wt, &["commit", "-qm", text.trim()]);
    };
    git(&dir, &["checkout", "-qb", "feat"]);
    commit(&dir, "a.txt", "feat\n");
    git(&dir, &["push", "-q", "origin", "feat"]);
    git(&dir, &["checkout", "-q", "main"]);
    git(&dir, &["branch", "-qD", "feat"]);
    let w = |name: &str, text: &str| std::fs::write(gh.join(name), text).unwrap();
    w("repo-view", r#"{"nameWithOwner":"o/r"}"#);
    w("pr-list", "[]");
    w("pr-create", "https://github.com/o/r/pull/9\n");
    w("pr-view-7", &gh_pr(7, "feat", "main", "me", "OPEN"));
    w("pr-view-9", &gh_pr(9, "promoted", "main", "me", "OPEN"));
    let path = format!("{}:/usr/bin:/bin", gh.join("bin").display());
    let env = [("PATH", path.as_str()), ("FAKE_GH", gh.to_str().unwrap())];
    let run = |at: &Path, args: &[&str]| grove(at, &env, args);

    // #7 is viewed; #9 was an idea, and keeps the worktree named by its id.
    let (ok, out) = run(&dir, &["view", "7"]);
    assert!(ok, "{out}");
    let wt7 = common.join("grove/worktrees/pr@7");
    let (ok, out) = run(&dir, &["branch", "promoted", "--json"]);
    assert!(ok, "{out}");
    let wt9 = common.join("grove/worktrees").join(id_of(&out));
    commit(&wt9, "a.txt", "idea\n");
    let (ok, out) = run(&wt9, &["open-pr"]);
    assert!(ok, "{out}");
    assert_eq!(git(&wt9, &["rev-parse", "--abbrev-ref", "HEAD"]), "promoted");

    // Each stops on a conflict with main, twice: finished once from its
    // worktree, and once named from elsewhere.
    for named in [false, true] {
        commit(&dir, "a.txt", &format!("main {named}\n"));
        for (wt, n, branch) in [(&wt7, "#7", "feat"), (&wt9, "#9", "promoted")] {
            let (ok, out) = run(wt, &["rebase"]);
            assert!(!ok && out.contains("the rebase stopped on a conflict"), "{n}: {out}");
            assert_eq!(git(wt, &["rev-parse", "--abbrev-ref", "HEAD"]), "HEAD");

            // While it's stopped, the worktree is still the pull request's.
            let (ok, out) = run(wt, &["current"]);
            assert!(ok && out.starts_with(&format!("id:        {n}\n")) && out.contains(&format!("\nworktree:  {}\n", wt.display())), "{n}: {out}");
            let (ok, out) = run(wt, &["list"]);
            assert!(ok && out.lines().any(|l| l.starts_with('*') && l.contains(&format!(" {n} "))), "{n}: {out}");
            let (ok, out) = run(&dir, &["rebase", n]);
            assert!(!ok && out.contains("finish or abort the stopped rebase first"), "{n}: {out}");

            std::fs::write(wt.join("a.txt"), format!("{branch} {named}\n")).unwrap();
            git(wt, &["add", "a.txt"]);
            let (ok, out) = if named { run(&dir, &["rebase", "--idea", n, "--continue"]) } else { run(wt, &["rebase", "--continue"]) };
            assert!(ok && out.starts_with("rebased (push it to update the pull request)"), "{n}: {out}");
            assert_eq!(git(wt, &["rev-parse", "--abbrev-ref", "HEAD"]), branch);
            assert_eq!(git(&dir, &["rev-list", "--count", &format!("main..{branch}")]), "1");
        }
    }

    // A rebase stopped with nothing uncommitted: nothing merges into the
    // detached HEAD, and neither stopping viewing #7 nor its merge on GitHub
    // takes the worktree away.
    let (ok, out) = run(&wt7, &["branch", "kid", "--json"]);
    assert!(ok, "{out}");
    let kid = id_of(&out);
    commit(&common.join("grove/worktrees").join(&kid), "kid.txt", "kid\n");
    let out = Command::new("git").args(["rebase", "-q", "--exec", "false", "HEAD~1"]).current_dir(&wt7).output().unwrap();
    assert!(!out.status.success() && git(&wt7, &["status", "--porcelain"]).is_empty());
    let (ok, out) = run(&dir, &["merge", &kid]);
    assert!(!ok && out.contains("finish or abort the rebase in"), "{out}");
    let (ok, out) = run(&dir, &["unview", "7", "--yes"]);
    assert!(!ok && out.contains("#7 has a rebase in progress in"), "{out}");
    w("pr-view-7", &gh_pr(7, "feat", "main", "me", "MERGED"));
    {
        let (_server, port, token) = serve(&dir, &[("PATH", Path::new(&path)), ("FAKE_GH", &gh)]);
        let r = call(port, "POST", "/api/prs/refresh", &token, "{}").1;
        assert!(r.contains("#7 was merged: it stays until the rebase in"), "{r}");
    }
    assert!(wt7.exists() && common.join("grove/prs/7.toml").exists());
    git(&wt7, &["rebase", "--abort"]);

    // A detached HEAD with no rebase isn't the pull request's.
    for (wt, n) in [(&wt7, "#7"), (&wt9, "#9")] {
        git(wt, &["checkout", "-q", "--detach"]);
        let (ok, out) = run(wt, &["current"]);
        assert!(!ok && !out.contains(n), "{n}: {out}");
        let (ok, out) = run(&dir, &["current", n, "--json"]);
        assert!(ok && out.contains(r#""worktree":"""#), "{n}: {out}");
    }
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&gh);
}

// A repository whose pull requests grove views and rebases: its bare
// remote, another clone (someone else's), a fake gh, and grove serving it.
struct Prs {
    dir: PathBuf,
    gh: PathBuf,
    other: PathBuf,
    path: String,
    server: Option<Server>,
    port: u16,
    token: String,
}

impl Prs {
    fn new(tag: &str) -> Prs {
        let dir = repo_named(tag);
        let gh = fake_gh(tag);
        let (origin, other) = (gh.join("origin.git"), gh.join("other"));
        git(&dir, &["init", "-q", "--bare", origin.to_str().unwrap()]);
        git(&dir, &["remote", "add", "origin", origin.to_str().unwrap()]);
        git(&dir, &["push", "-qu", "origin", "main"]);
        git(&dir, &["clone", "-q", origin.to_str().unwrap(), other.to_str().unwrap()]);
        let path = format!("{}:/usr/bin:/bin", gh.join("bin").display());
        std::fs::write(gh.join("repo-view"), r#"{"nameWithOwner":"o/r"}"#).unwrap();
        std::fs::write(gh.join("pr-list"), "[]").unwrap();
        let (server, port, token) = serve(&dir, &[("PATH", Path::new(&path)), ("FAKE_GH", &gh)]);
        Prs { dir, gh, other, path, server: Some(server), port, token }
    }
    fn post(&self, path: &str, body: &str) -> String {
        call(self.port, "POST", path, &self.token, body).1
    }
    fn refresh(&self) -> String {
        self.post("/api/prs/refresh", "{}")
    }
    // Someone else commits file to branch (made at from if it's new) and
    // pushes it.
    fn push(&self, branch: &str, from: &str, file: &str, text: &str) {
        let o = &self.other;
        git(o, &["fetch", "-q"]);
        let at = if git(o, &["ls-remote", "--heads", "origin", branch]).is_empty() { from } else { branch };
        git(o, &["checkout", "-qB", branch, &format!("origin/{at}")]);
        self.commit(o, file, text);
        git(o, &["push", "-q", "origin", branch]);
    }
    fn commit(&self, wt: &Path, file: &str, text: &str) {
        std::fs::write(wt.join(file), text).unwrap();
        git(wt, &["add", "."]);
        git(wt, &["commit", "-qm", file]);
    }
    // What gh says is open: (number, head, base) each.
    fn open(&self, prs: &[(i64, &str, &str)]) {
        for (n, head, base) in prs {
            std::fs::write(self.gh.join(format!("pr-view-{n}")), gh_pr(*n, head, base, "me", "OPEN")).unwrap();
        }
        let all: Vec<String> = prs.iter().map(|(n, h, b)| gh_pr(*n, h, b, "me", "OPEN")).collect();
        std::fs::write(self.gh.join("pr-list"), format!("[{}]", all.join(","))).unwrap();
    }
    fn view(&self, n: i64) -> PathBuf {
        assert_eq!(self.post("/api/prs/view", &format!(r#"{{"number": {n}}}"#)), format!(r#"{{"id":"pr@{n}","ok":true}}"#));
        self.dir.join(format!(".git/grove/worktrees/pr@{n}"))
    }
    // An idea on from with a commit of its own: its id and its worktree.
    fn idea(&self, name: &str, from: &str) -> (String, PathBuf) {
        let id = id_of(&self.post("/api/ideas/branch", &format!(r#"{{"from": "{from}", "name": "{name}"}}"#)));
        let wt = self.dir.join(".git/grove/worktrees").join(&id);
        self.commit(&wt, &format!("{name}.txt"), name);
        (id, wt)
    }
    fn rev(&self, r: &str) -> String {
        git(&self.dir, &["rev-parse", r])
    }
    // The remote's own head of branch.
    fn remote(&self, branch: &str) -> String {
        git(&self.gh.join("origin.git"), &["rev-parse", branch])
    }
    // The commits of range, by their subjects, oldest first.
    fn log(&self, range: &str) -> String {
        git(&self.dir, &["log", "--reverse", "--format=%s", range]).split_whitespace().collect::<Vec<_>>().join(" ")
    }
    fn node(&self, id: &str) -> serde_json::Value {
        let tree: serde_json::Value = serde_json::from_str(&call(self.port, "GET", "/api/ideas", "", "").1).unwrap();
        tree["ideas"].as_array().unwrap().iter().find(|n| n["id"] == id).unwrap_or_else(|| panic!("no {id} in {tree}")).clone()
    }
    fn state(&self, name: &str) -> String {
        follow_in(self.port, name).0
    }
}

impl Drop for Prs {
    fn drop(&mut self) {
        self.server.take();
        let _ = std::fs::remove_dir_all(&self.dir);
        let _ = std::fs::remove_dir_all(&self.gh);
    }
}

/// Viewed pull requests follow HEAD as ideas do, stacked ones and the ideas
/// on them after them, and nothing is pushed.
#[test]
fn pull_requests_follow_without_being_pushed() {
    let r = Prs::new("grove-prfollow-test");
    r.push("feat", "main", "p1.txt", "p\n");
    r.push("feat2", "feat", "s1.txt", "s\n");
    r.push("busy", "main", "b1.txt", "b\n");
    r.push("clash", "main", "a.txt", "clash\n");
    r.push("clash2", "clash", "c2.txt", "c\n");
    r.push("merged", "main", "m1.txt", "m\n");
    r.open(&[(7, "feat", "main"), (8, "feat2", "feat"), (9, "busy", "main"), (10, "clash", "main"), (11, "clash2", "clash"), (12, "merged", "main"), (13, "loose", "elsewhere")]);
    r.push("loose", "main", "l1.txt", "l\n");
    let wts: Vec<PathBuf> = (7..=13).map(|n| r.view(n)).collect();
    let (_, on7) = r.idea("on7", "pr@7");
    let (_, on8) = r.idea("on8", "pr@8");
    let (_, on9) = r.idea("on9", "pr@9");
    let (_, on10) = r.idea("on10", "pr@10");
    r.refresh();
    for n in 7..=13 {
        assert_eq!(r.state(&format!("PR {n}")), "", "{n}");
    }
    // #9 has changes that aren't committed; #12 has a merge commit.
    std::fs::write(wts[2].join("wip.txt"), "wip\n").unwrap();
    git(&wts[5], &["merge", "-q", "--no-ff", "-m", "merge", "origin/busy"]);
    let branches = ["feat", "feat2", "busy", "clash", "clash2", "merged", "loose"];
    let remotes: Vec<String> = branches.iter().map(|b| r.remote(b)).collect();
    let heads: Vec<String> = branches.iter().map(|b| r.rev(b)).collect();

    // Twice, so #8's second rebase is past its first.
    for up in ["up1.txt", "up2.txt"] {
        r.push("main", "main", if up == "up1.txt" { "a.txt" } else { up }, "up\n");
        r.refresh();
        assert_eq!((r.log("main..feat"), r.log("feat..feat2")), ("p1.txt".into(), "s1.txt".into()));
        assert_eq!(git(&wts[0], &["status", "--porcelain"]), "");
        assert_eq!((r.state("PR 7"), r.state("PR 8"), r.state("on7"), r.state("on8")), Default::default());
        assert_eq!((git(&on7, &["log", "--format=%s", "feat.."]), git(&on8, &["log", "--format=%s", "feat2.."])), ("on7.txt".into(), "on8.txt".into()));
    }
    assert!(wts[1].join("up2.txt").exists() && on8.join("up2.txt").exists());
    assert_eq!(branches.iter().map(|b| r.remote(b)).collect::<Vec<_>>(), remotes, "nothing is pushed");
    // It says it was rebased here, not that there's something to pull.
    let n = r.node("pr@7");
    assert_eq!((n["sync"].as_str(), n["pull"].as_i64(), n["rebased"].as_bool()), (Some("rebased here, not pushed"), Some(0), Some(true)));
    let env = [("PATH", r.path.as_str()), ("FAKE_GH", r.gh.to_str().unwrap())];
    let (ok, out) = grove(&r.dir, &env, &["list"]);
    assert!(ok && out.contains("(feat → main)  [rebased here, not pushed]"), "{out}");
    let (ok, out) = grove(&r.dir, &env, &["current", "#7"]);
    assert!(ok && out.contains("\nbehind:    0\nremote:    rebased here, not pushed\n"), "{out}");

    // Busy, in conflict, with a merge commit, or loose: none moved, nor what's
    // on them; the conflict's subtree is held.
    for (i, b) in branches.iter().enumerate().skip(2) {
        assert_eq!(r.rev(b), heads[i], "{b}");
    }
    assert_eq!(follow_in(r.port, "PR 9"), ("waiting".into(), "waiting for uncommitted changes".into(), false));
    assert_eq!(follow_in(r.port, "PR 10"), ("conflict".into(), "conflicts in: a.txt".into(), false));
    assert_eq!(r.state("PR 11"), "");
    // Only a person can rebase #12: it needs attention, until it's shown.
    let (state, why, seen) = follow_in(r.port, "PR 12");
    assert!(state == "by hand" && why.contains("merge commits") && !seen, "{state}: {why}");
    // The queue is asked with the agents' token, which its terminals carry.
    let envs = r.gh.join("env.txt");
    type_in_terminal(r.port, &r.token, "", &format!("env | grep ^GROVE_TOKEN | sort > {}", envs.display()));
    let (url, agent) = (format!("http://127.0.0.1:{}", r.port), read_soon(&envs));
    let agent = agent.trim().trim_start_matches("GROVE_TOKEN=");
    let live = [env[0], env[1], ("GROVE_URL", url.as_str()), ("GROVE_TOKEN", agent)];
    let (ok, out) = grove(&r.dir, &live, &["list"]);
    assert!(ok && out.contains("[needs attention: it has merge commits"), "{out}");
    r.post("/api/ideas/seen", r#"{"id": "pr@12"}"#);
    r.refresh();
    assert!(follow_in(r.port, "PR 12").2);
    assert_eq!(r.state("PR 13"), "");
    assert!(!on9.join("up2.txt").exists() && !on10.join("up2.txt").exists());

    // Freed, #9 follows, and the idea on it.
    std::fs::remove_file(wts[2].join("wip.txt")).unwrap();
    r.refresh();
    assert_eq!((r.log("main..busy"), r.state("PR 9"), r.state("on9")), ("b1.txt".into(), "".into(), "".into()));
    assert!(on9.join("up2.txt").exists());
    // #10 resolved by hand: the pull request and the idea on it follow.
    let (ok, _) = grove(&wts[3], &env, &["rebase"]);
    assert!(!ok);
    std::fs::write(wts[3].join("a.txt"), "both\n").unwrap();
    git(&wts[3], &["add", "a.txt"]);
    let (ok, out) = grove(&wts[3], &env, &["rebase", "--continue"]);
    assert!(ok, "{out}");
    r.refresh();
    assert_eq!((r.state("PR 10"), r.log("main..clash"), r.log("clash..clash2"), r.state("on10")), ("".into(), "a.txt".into(), "c2.txt".into(), "".into()));
    assert!(on10.join("up2.txt").exists());

    // No longer viewed, a branch rebased here can be viewed again as it is.
    let head = r.rev("clash2");
    assert!(r.post("/api/prs/unview", r#"{"id": "pr@11"}"#).contains(r#""ok":true"#));
    r.view(11);
    assert_eq!(r.rev("clash2"), head);

    // Pushed, it replaces what it was rebased from.
    assert_eq!(r.post("/api/prs/push", r#"{"id": "pr@7"}"#), r#"{"message":"pushed 3 commits, replacing 1 (it was rebased)","ok":true}"#);
    assert_eq!((r.remote("feat"), r.node("pr@7")["sync"].as_str()), (r.rev("feat"), Some("")));
}

/// A pull request stacked on one rebased before grove recorded anything of
/// either replays only its own commits, as does one rebased by hand.
#[test]
fn a_stacked_pull_request_replays_only_its_own_commits() {
    let r = Prs::new("grove-prfork-test");
    r.push("feat", "main", "p1.txt", "p\n");
    r.push("feat2", "feat", "s1.txt", "s\n");
    r.open(&[(7, "feat", "main"), (8, "feat2", "feat")]);
    let (wt7, wt8) = (r.view(7), r.view(8));
    // No refresh yet, so nothing's recorded: #7 is rebased by hand with git.
    r.push("main", "main", "up1.txt", "up\n");
    git(&r.dir, &["pull", "-q"]);
    git(&wt7, &["rebase", "-q", "main"]);
    r.refresh();
    assert_eq!((r.log("main..feat"), r.log("feat..feat2")), ("p1.txt".into(), "s1.txt".into()));
    // #7 gains a commit here and is amended: the old one isn't #8's.
    r.commit(&wt7, "p2.txt", "p\n");
    r.refresh();
    assert_eq!(r.log("feat..feat2"), "s1.txt");
    std::fs::write(wt7.join("p2.txt"), "amended\n").unwrap();
    git(&wt7, &["commit", "-qa", "--amend", "-m", "p2-again"]);
    r.refresh();
    assert_eq!((r.log("main..feat2"), r.state("PR 8")), ("p1.txt p2-again s1.txt".into(), "".into()));
    assert_eq!(std::fs::read_to_string(wt8.join("p2.txt")).unwrap(), "amended\n");
    // Rebased by hand through grove too.
    r.push("main", "main", "up2.txt", "up\n");
    git(&r.dir, &["pull", "-q"]);
    assert!(r.post("/api/ideas/rebase", r#"{"id": "pr@7"}"#).contains(r#""ok":true"#));
    assert_eq!(r.log("main..feat2"), "p1.txt p2-again s1.txt");
    // Moved on GitHub onto main, with #7 not merged, #8 keeps all it has.
    r.open(&[(7, "feat", "main"), (8, "feat2", "main")]);
    r.push("main", "main", "up3.txt", "up\n");
    r.refresh();
    assert_eq!((r.log("main..feat2"), r.state("PR 8")), ("p1.txt p2-again s1.txt".into(), "".into()));
}

/// Commits someone else pushed to a pull request rebased here hold it, are
/// never pushed over, and are pulled in past the rebase.
#[test]
fn others_commits_are_never_pushed_over() {
    let r = Prs::new("grove-prunseen-test");
    r.push("feat", "main", "p1.txt", "p\n");
    r.open(&[(7, "feat", "main")]);
    let wt = r.view(7);
    let (_, on7) = r.idea("on7", "pr@7");
    r.push("main", "main", "up1.txt", "up\n");
    r.refresh();
    let before = r.rev("feat");
    assert_ne!(before, r.remote("feat"));

    // Pushed to since: refused, before a fetch saw it and after.
    r.push("feat", "feat", "theirs.txt", "t\n");
    let theirs = r.remote("feat");
    let refused = |p: String| assert!(p.contains("commits this one never had") && p.contains("pull them first") && r.remote("feat") == theirs, "{p}");
    refused(r.post("/api/prs/push", r#"{"id": "pr@7"}"#));
    r.push("main", "main", "up2.txt", "up\n");
    r.refresh();
    refused(r.post("/api/prs/push", r#"{"id": "pr@7"}"#));
    // Held: neither it nor the idea on it follows main.
    assert_eq!((r.state("PR 7"), r.rev("feat")), ("pull".into(), before));
    assert_eq!(follow_in(r.port, "PR 7").1, "GitHub has commits this branch never had: pull them");
    assert_eq!(r.node("pr@7")["sync"], "rebased here, not pushed, 1 to pull");
    assert!(!on7.join("up2.txt").exists());

    // Pulled, it has their commit, and follows main again at once.
    let p = r.post("/api/prs/pull", r#"{"id": "pr@7"}"#);
    assert!(p.contains("pulled 1 new commits"), "{p}");
    assert_eq!((r.log("main..feat"), r.state("PR 7"), r.state("on7")), ("p1.txt theirs.txt".into(), "".into(), "".into()));
    assert!(on7.join("up2.txt").exists() && on7.join("theirs.txt").exists());

    // With a commit of its own here, only their new ones are replayed.
    r.commit(&wt, "mine.txt", "m\n");
    r.push("feat", "feat", "theirs2.txt", "t\n");
    let p = r.post("/api/prs/pull", r#"{"id": "pr@7"}"#);
    assert!(p.contains("pulled 1 new commits, replayed onto the ones here"), "{p}");
    assert_eq!((r.log("main..feat"), r.state("PR 7")), ("p1.txt theirs.txt mine.txt theirs2.txt".into(), "".into()));
    assert!(r.post("/api/prs/pull", r#"{"id": "pr@7"}"#).contains("nothing to pull"));
    // One that conflicts with it leaves it as it was.
    let mine = r.rev("feat");
    r.push("feat", "feat", "mine.txt", "theirs\n");
    let p = r.post("/api/prs/pull", r#"{"id": "pr@7"}"#);
    assert!(p.contains("don't replay onto this branch"), "{p}");
    assert_eq!((r.rev("feat"), git(&wt, &["status", "--porcelain"])), (mine.clone(), "".into()));
    // Taken back by a force-push: it isn't guessed at.
    git(&r.other, &["reset", "-q", "--hard", "HEAD~2"]);
    r.commit(&r.other, "rewritten.txt", "r\n");
    git(&r.other, &["push", "-qf", "origin", "feat"]);
    let p = r.post("/api/prs/pull", r#"{"id": "pr@7"}"#);
    assert!(p.contains("was rewritten (force-pushed)"), "{p}");
    assert!(r.post("/api/prs/push", r#"{"id": "pr@7"}"#).contains("commits this one never had"));
    r.refresh();
    assert_eq!((r.rev("feat"), r.state("PR 7")), (mine, "pull".into()));
}

/// A stacked pull request merged on GitHub into one that was rebased here:
/// the merge is brought in like any new commits, and its ideas follow.
#[test]
fn a_stacked_merge_reaches_a_rebased_parent() {
    for (tag, own, conflict) in [("plain", false, false), ("own", true, false), ("stuck", true, true)] {
        let r = Prs::new(&format!("grove-prstack-{tag}-test"));
        r.push("feat", "main", "p1.txt", "p\n");
        r.push("feat2", "feat", "s1.txt", "s\n");
        r.open(&[(7, "feat", "main"), (8, "feat2", "feat")]);
        let wt7 = r.view(7);
        r.view(8);
        let (on8, on8_wt) = r.idea("on8", "pr@8");
        r.push("main", "main", "up1.txt", "up\n");
        r.refresh();
        if own {
            r.commit(&wt7, if conflict { "s1.txt" } else { "mine.txt" }, "m\n");
        }
        // #8 is squashed into feat on GitHub.
        r.push("feat", "feat", "s1.txt", "s\n");
        git(&r.other, &["commit", "-q", "--amend", "-m", "squash8"]);
        git(&r.other, &["push", "-qf", "origin", "feat"]);
        r.open(&[(7, "feat", "main")]);
        std::fs::write(r.gh.join("pr-view-8"), gh_pr(8, "feat2", "feat", "me", "MERGED")).unwrap();
        let said = r.refresh();
        assert!(said.contains("#8 (PR 8) was merged into feat; its idea moved to #7"), "{tag}: {said}");
        assert_eq!(idea_in(r.port, "on8").4, "pr@7");
        assert!(r.node("pr@7")["agent"].is_null() && r.node(&on8)["agent"].is_null(), "{tag}: nothing's flagged");
        if conflict {
            // It can't come in: #7 is held, and what's on it.
            assert!(said.contains("#7 waits, and the ideas on it, until it's pulled"), "{said}");
            assert_eq!((r.state("PR 7"), r.log("main..feat"), r.state("on8")), ("pull".into(), "p1.txt s1.txt".into(), "queued".into()));
            continue;
        }
        assert_eq!(r.log("main..feat"), if own { "p1.txt mine.txt squash8" } else { "p1.txt squash8" }, "{tag}");
        assert_eq!((r.state("PR 7"), r.state("on8")), Default::default());
        assert_eq!(r.log(&format!("feat..idea/{on8}")), "on8.txt");
        assert!(on8_wt.join("up1.txt").exists());
    }
}

/// A pull request that was only rebased here merges without being pushed;
/// one with commits of its own doesn't. What's stacked on it keeps to its own
/// commits, squash or not.
#[test]
fn merging_one_that_was_only_rebased() {
    let r = Prs::new("grove-prmerge-test");
    r.push("feat", "main", "p1.txt", "p\n");
    r.push("feat2", "feat", "s1.txt", "s\n");
    r.open(&[(7, "feat", "main"), (8, "feat2", "feat")]);
    let wt7 = r.view(7);
    r.view(8);
    r.push("main", "main", "up1.txt", "up\n");
    r.refresh();
    let remote = r.remote("feat");
    assert!(r.post("/api/prs/merge-info", r#"{"id": "pr@7"}"#).contains(r#""unpushed":0"#));
    r.commit(&wt7, "mine.txt", "m\n");
    assert!(r.post("/api/prs/merge-info", r#"{"id": "pr@7"}"#).contains(r#""unpushed":3"#));
    let m = r.post("/api/prs/merge", r#"{"id": "pr@7"}"#);
    assert!(m.contains("has commits here that aren't pushed"), "{m}");
    git(&wt7, &["reset", "-q", "--hard", "HEAD~1"]);
    // gh squashes it into main, and moves #8 there.
    let o = r.other.display();
    std::fs::write(r.gh.join("pr-merge-7.sh"), format!("cd {o} && git fetch -q && git checkout -qB main origin/main && git merge -q --squash origin/feat && git commit -qm squash7 && git push -q origin main\n")).unwrap();
    std::fs::write(r.gh.join("pr-edit-8"), "").unwrap();
    r.open(&[(8, "feat2", "feat")]);
    let m = r.post("/api/prs/merge", r#"{"id": "pr@7", "method": "squash"}"#);
    assert!(m.contains("merged #7 (squash) on GitHub: #7 (PR 7) was merged into main"), "{m}");
    assert_ne!(remote, "");
    assert_eq!(r.log("main~1..main"), "squash7");
    r.open(&[(8, "feat2", "main")]);
    r.refresh();
    assert_eq!((r.log("main..feat2"), r.state("PR 8")), ("s1.txt".into(), "".into()));
}

/// The map's layout in the page (#45): each parent's children in its own
/// slice of the next ring, ordered by depth, laid out the same way every
/// time. It's JavaScript, so grove_map.js checks it with node; without node
/// there's nothing to run it with, and the test says so and passes.
#[test]
fn map_layout() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let page = here.join("../web/grove.html");
    let out = match Command::new("node").arg(here.join("tests/grove_map.js")).arg(&page).output() {
        Ok(out) => out,
        Err(e) => {
            eprintln!("map_layout: skipped, no node ({e})");
            return;
        }
    };
    assert!(
        out.status.success(),
        "grove_map.js:\n{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

/// The form and the words a node's circle and tooltip give its work, by its
/// changes, its commits and its remote. grove_work.js checks it with node;
/// without node the test says so and passes.
#[test]
fn node_work() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let page = here.join("../web/grove.html");
    let out = match Command::new("node").arg(here.join("tests/grove_work.js")).arg(&page).output() {
        Ok(out) => out,
        Err(e) => {
            eprintln!("node_work: skipped, no node ({e})");
            return;
        }
    };
    assert!(out.status.success(), "grove_work.js:\n{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
}

/// What the page adopts into a view built before grove added to the idea's
/// sections: an agent's session `grove acp` started there, so the view's
/// next save doesn't delete it on the server, unless the view has it or it
/// was closed there. grove_adopt.js checks it with node; without node the
/// test says so and passes.
#[test]
fn adopt_sections() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let page = here.join("../web/grove.html");
    let out = match Command::new("node").arg(here.join("tests/grove_adopt.js")).arg(&page).output() {
        Ok(out) => out,
        Err(e) => {
            eprintln!("adopt_sections: skipped, no node ({e})");
            return;
        }
    };
    assert!(
        out.status.success(),
        "grove_adopt.js:\n{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

/// The page's Build, Run and Test buttons, and that a `run` posted by an
/// interior does nothing. grove_actions.js checks it with node; without node
/// the test says so and passes.
#[test]
fn actions_buttons() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let page = here.join("../web/grove.html");
    let out = match Command::new("node").arg(here.join("tests/grove_actions.js")).arg(&page).output() {
        Ok(out) => out,
        Err(e) => {
            eprintln!("actions_buttons: skipped, no node ({e})");
            return;
        }
    };
    assert!(out.status.success(), "grove_actions.js:\n{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
}

/// Each node's actions come from the grove.toml in its own worktree, HEAD's
/// and an idea's, as it is now. A wrong one is that node's error, and the
/// rest of the listing goes on.
#[test]
fn actions_come_from_each_worktree() {
    let dir = repo_named("grove-actions-test");
    let (ok, a) = grove(&dir, &[], &["branch", "a", "--json"]);
    assert!(ok, "{a}");
    let a = id_of(&a);
    let wt = dir.join(".git/grove/worktrees").join(&a);
    let (server, port, _) = serve(&dir, &[]);
    let node = |id: &str| -> serde_json::Value {
        let (status, body) = call(port, "GET", "/api/ideas", "", "");
        assert_eq!(status, 200, "{body}");
        let tree: serde_json::Value = serde_json::from_str(&body).unwrap();
        tree["ideas"].as_array().unwrap().iter().find(|i| i["id"] == id).unwrap_or_else(|| panic!("no {id}: {body}")).clone()
    };
    let absent = |id: &str| {
        let n = node(id);
        n.get("actions").is_none() && n.get("actionsError").is_none()
    };
    assert!(absent("") && absent(&a), "no file");

    // In the buttons' order, whatever the file's.
    std::fs::write(wt.join("grove.toml"), "[actions]\ntest = \"make test\"\nrun = \"make serve\"\nbuild = \" make \"\n").unwrap();
    assert_eq!(node(&a)["actions"], serde_json::json!([{"name": "build", "cmd": "make"}, {"name": "run", "cmd": "make serve"}, {"name": "test", "cmd": "make test"}]));
    assert!(absent(""), "another worktree's");
    std::fs::write(dir.join("grove.toml"), "[actions]\nrun = 'echo \"hi\"'\n").unwrap();
    assert_eq!(node("")["actions"], serde_json::json!([{"name": "run", "cmd": "echo \"hi\""}]));
    for none in ["", "[actions]\n"] {
        std::fs::write(wt.join("grove.toml"), none).unwrap();
        assert_eq!(node(&a)["actions"], serde_json::json!([]), "{none:?}");
    }

    for (text, why) in [
        ("[actions\n", "TOML parse error"),
        ("actions = 3\n", "`actions` must be a table, [actions]"),
        ("[action]\nrun = \"x\"\n", "unknown key `action`, expected `[actions]`"),
        ("[actions]\nlint = \"x\"\n", "actions: unknown action `lint`, expected `build`, `run` or `test`"),
        ("[actions]\nrun = [\"x\"]\n", "actions.run must be a string, a command"),
        ("[actions]\nrun = \" \"\n", "actions.run is empty: give it a command, or leave it out"),
        ("[actions]\nrun = \"x\\ny\"\n", "actions.run must be one line, with no tabs or other control characters"),
        ("[actions]\nrun = \"x\\u001b\"\n", "actions.run must be one line, with no tabs or other control characters"),
    ] {
        std::fs::write(wt.join("grove.toml"), text).unwrap();
        let n = node(&a);
        let err = n["actionsError"].as_str().unwrap_or_else(|| panic!("{text}: {n}"));
        assert!(err.starts_with(&format!("grove.toml: {why}")), "{text}: {err}");
        assert!(n.get("actions").is_none(), "{text}: {n}");
        assert_eq!(node("")["actions"][0]["name"], "run", "the others are listed as before");
    }
    std::fs::write(wt.join("grove.toml"), "#".repeat(65 * 1024)).unwrap();
    assert_eq!(node(&a)["actionsError"], "grove.toml: it's over 64 kB");
    std::fs::remove_file(wt.join("grove.toml")).unwrap();
    std::fs::create_dir(wt.join("grove.toml")).unwrap();
    assert_eq!(node(&a)["actionsError"], "grove.toml: it isn't a regular file");
    // A link to a device that never ends is turned down, not read.
    #[cfg(unix)]
    {
        std::fs::remove_dir(wt.join("grove.toml")).unwrap();
        std::os::unix::fs::symlink("/dev/zero", wt.join("grove.toml")).unwrap();
        assert_eq!(node(&a)["actionsError"], "grove.toml: it isn't a regular file");
    }

    drop(server);
    let _ = std::fs::remove_dir_all(&dir);
}

/// How a section's page reads its stream: with a long poll only while it's on
/// screen, so hidden ones hold none of the browser's few connections, and
/// losing and repeating nothing however it's hidden and shown. grove_poll.js
/// checks it with node; without node the test says so and passes.
#[test]
fn sections_poll() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = match Command::new("node").arg(here.join("tests/grove_poll.js")).arg(here.join("../web")).output() {
        Ok(out) => out,
        Err(e) => {
            eprintln!("sections_poll: skipped, no node ({e})");
            return;
        }
    };
    assert!(out.status.success(), "grove_poll.js:\n{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
}

/// A hidden section's reads: with wait=0, a terminal's and a session's
/// stream give what there is without waiting for more, from the offset
/// asked for.
#[test]
fn reads_without_waiting() {
    let dir = repo_named("grove-peek-test");
    fake_agents(&dir.join(".git"), &["fake"]);
    let (server, port, token) = serve(&dir, &[]);
    let quick = |path: &str| {
        let at = std::time::Instant::now();
        let r = call(port, "GET", path, &token, "");
        assert!(at.elapsed() < std::time::Duration::from_secs(5), "{path} waited {:?}", at.elapsed());
        r
    };

    let (_, t) = call(port, "POST", "/api/term?idea=", &token, "");
    let tid: String = t.split("\"id\":").nth(1).unwrap_or_else(|| panic!("no terminal: {t}")).chars().take_while(|c| c.is_ascii_digit()).collect();
    // Past the end of the output: nothing to give.
    let (status, out) = quick(&format!("/api/term/read?id={tid}&from=1000000&wait=0"));
    assert_eq!((status, out.as_str()), (200, ""));

    let sid = acp_open(port, &token, "", "fake");
    acp_prompt(port, &token, "", "fake", &sid, "hello");
    let mut from = 0;
    acp_until(port, &token, "", &sid, &mut from, turn_end);
    let read = |from: u64| -> serde_json::Value { serde_json::from_str(&quick(&format!("/api/acp/read?idea=&agent=fake&session={sid}&from={from}&epoch=0&wait=0")).1).unwrap() };
    let all = read(0);
    assert_eq!(said(all["events"].as_array().unwrap()), "hi: hello");
    let end = read(all["next"].as_u64().unwrap());
    assert_eq!((end["events"].as_array().unwrap().len(), &end["next"], &end["closed"]), (0, &all["next"], &serde_json::json!(false)));

    drop(server);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A terminal is its worktree's: /api/term/mine lists the terminals grove
/// opened in a node's worktree, and no other node's, so a section's id kept
/// from before grove restarted (ids start again) never reattaches it to
/// another idea's terminal.
#[test]
fn terminals_are_their_own_worktrees() {
    let dir = repo_named("grove-mine-test");
    let (ok, a) = grove(&dir, &[], &["branch", "a", "--json"]);
    assert!(ok, "{a}");
    let (ok, b) = grove(&dir, &[], &["branch", "b", "--json"]);
    assert!(ok, "{b}");
    let (a, b) = (id_of(&a), id_of(&b));
    let (server, port, token) = serve(&dir, &[]);
    let open = |idea: &str| {
        let (_, t) = call(port, "POST", &format!("/api/term?idea={idea}"), &token, "");
        t.split("\"id\":").nth(1).unwrap_or_else(|| panic!("no terminal: {t}")).chars().take_while(|c| c.is_ascii_digit()).collect::<String>()
    };
    let mine = |idea: &str| call(port, "GET", &format!("/api/term/mine?idea={idea}"), &token, "").1;
    let (ta, tb, th) = (open(&a), open(&b), open(""));
    assert_eq!(mine(&a), format!(r#"{{"ids":[{ta}],"ok":true}}"#));
    assert_eq!(mine(&b), format!(r#"{{"ids":[{tb}],"ok":true}}"#));
    assert_eq!(mine(""), format!(r#"{{"ids":[{th}],"ok":true}}"#));
    // The session's token is needed, as for the other terminal routes.
    let (_, denied) = call(port, "GET", &format!("/api/term/mine?idea={a}"), "wrong", "");
    assert!(!denied.contains(r#""ok":true"#), "{denied}");
    for t in [&ta, &tb, &th] {
        call(port, "POST", &format!("/api/term/kill?id={t}"), &token, "");
    }
    drop(server);
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- The agent interior: ACP ----

/// A small fake ACP agent, for the agent interior's tests: this test binary
/// run again as `env GROVE_FAKE_ACP=<dir> <test binary> --exact
/// fake_acp_agent -q`, it speaks ACP on its stdio (what libtest prints there
/// isn't JSON, which the bridge leaves out). As a test, it does nothing.
///
/// It loads sessions, keeping their chats in <dir>/<session>.jsonl, and its
/// modes are ask and auto. A prompt's first word says what it does: hello
/// (says hi), read <path> and write <path> <text> (through the client's
/// fs/*), ask (a permission request), term (a terminal/create, which grove
/// turns down), wait (until cancelled), refuse, float (a usage_update with a
/// cost of 0.25), env (its $GROVE_URL, $GROVE_TOKEN and PATH), die (exits
/// mid-turn, saying why on stderr), hang (ignores SIGTERM, SIGINT and
/// SIGHUP, starts a `sleep` of its own, writes its pid to <dir>/hung, and
/// never reads its stdin again), run (starts a `sleep` whose pid it says),
/// hold (a turn that ends only when it's cancelled or its session closed,
/// other sessions going on), permit (the same, asking permission), stray
/// <path> (reads path for a session that isn't one), job <id> (ends its turn
/// with a background job running, and from then on says what's written to
/// <dir>/say, a message a line, or exits at a line `exit`),
/// stuck (a turn that's never answered, even once its session is closed).
///
/// It writes <dir>/<session>.closed when a session is closed. In a worktree
/// with a file `slow`, session/new and session/load take a second.
///
/// session/close ends the session's turn and what it ran, unless there's a
/// <dir>/no-close, when it doesn't offer it; with a <dir>/system-prompt it
/// says it takes additions to its system prompt. The last session/new's and
/// session/load's params go to <dir>/new-params and <dir>/load-params. In a worktree with a file
/// `early`, session/new is answered only after an update and a file read
/// for the new session; the read's answer goes to <dir>/early-answer.
#[test]
fn fake_acp_agent() {
    let Ok(dir) = std::env::var("GROVE_FAKE_ACP") else { return };
    use serde_json::{json, Value};
    use std::io::{BufRead, Write};
    let dir = PathBuf::from(dir);
    std::fs::write(dir.join(format!("pid-{}", std::process::id())), "").unwrap();
    let stdin = std::io::stdin();
    let mut lines = stdin.lock().lines();
    let send = |v: Value| {
        let mut out = std::io::stdout().lock();
        out.write_all(format!("{v}\n").as_bytes()).unwrap();
        out.flush().unwrap();
    };
    let chunk = |sid: &str, kind: &str, text: &str| json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": kind, "content": {"type": "text", "text": text}}}});
    let modes = json!({"currentModeId": "ask", "availableModes": [{"id": "ask", "name": "Ask"}, {"id": "auto", "name": "Auto"}]});
    let options = |model: &str| json!([{"id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": model, "options": [{"value": "small", "name": "Small"}, {"value": "big", "name": "Big"}]}]);
    let mut next_id = 100;
    let mut sessions = 0;
    let mut cancelled_early = false;
    // Turns held open (session → request id), and what sessions run.
    let mut held: Vec<(String, Value)> = vec![];
    let mut running: Vec<(String, std::process::Child)> = vec![];
    // Its own requests to the client: sends one and reads on until its
    // answer, noting a session/cancel on the way.
    let mut ask = |lines: &mut dyn Iterator<Item = std::io::Result<String>>, method: &str, params: Value, cancelled: &mut bool| -> Value {
        next_id += 1;
        let id = next_id;
        send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        while let Some(line) = lines.next() {
            let m: Value = serde_json::from_str(&line.unwrap()).unwrap();
            if m["method"] == "session/cancel" {
                *cancelled = true;
            }
            if m["id"] == id && m.get("method").is_none() {
                return m;
            }
        }
        std::process::exit(0);
    };
    let slow = |params: &Value| {
        if Path::new(params["cwd"].as_str().unwrap()).join("slow").exists() {
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
    };
    while let Some(Ok(line)) = lines.next() {
        let m: Value = serde_json::from_str(&line).unwrap();
        let (id, params) = (m["id"].clone(), &m["params"]);
        let reply = |result: Value| send(json!({"jsonrpc": "2.0", "id": id, "result": result}));
        match m["method"].as_str().unwrap_or("") {
            "initialize" => {
                assert_eq!(params["protocolVersion"], 1);
                assert_eq!(params["clientCapabilities"]["fs"]["readTextFile"], true);
                assert_eq!(params["clientCapabilities"]["terminal"], false);
                // Without it, Claude's replays a compaction as a user message.
                assert!(params["clientCapabilities"]["session"]["compaction"].is_object());
                assert_eq!(params["clientCapabilities"]["_meta"]["jetbrains"]["air"], json!({"version": 1, "capabilities": ["asyncTasks"]}));
                let mut can = if dir.join("no-close").exists() { json!({"list": {}}) } else { json!({"list": {}, "close": {}}) };
                if dir.join("system-prompt").exists() {
                    can["systemPrompt"] = json!({"mode": {"override": {}}});
                }
                std::fs::write(dir.join("cwd"), std::env::current_dir().unwrap().display().to_string()).unwrap();
                reply(json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true, "sessionCapabilities": can, "promptCapabilities": {"image": true, "embeddedContext": true}}, "agentInfo": {"name": "fake", "version": "1"}, "authMethods": []}))
            }
            "session/new" => {
                assert_eq!(params["_meta"]["claudeCode"]["options"]["promptSuggestions"], false);
                std::fs::write(dir.join("new-params"), params.to_string()).unwrap();
                slow(params);
                sessions += 1;
                let sid = format!("s{sessions}-{}", std::process::id());
                std::fs::write(dir.join(format!("{sid}.jsonl")), "").unwrap();
                std::fs::write(dir.join(format!("{sid}.cwd")), params["cwd"].as_str().unwrap()).unwrap();
                let early = Path::new(params["cwd"].as_str().unwrap()).join("early");
                if early.exists() {
                    send(chunk(&sid, "agent_message_chunk", "early"));
                    send(json!({"jsonrpc": "2.0", "id": 7, "method": "fs/read_text_file", "params": {"sessionId": sid, "path": early}}));
                }
                reply(json!({"sessionId": sid, "modes": modes, "configOptions": options("small")}))
            }
            "session/load" => {
                std::fs::write(dir.join("load-params"), params.to_string()).unwrap();
                slow(params);
                let sid = params["sessionId"].as_str().unwrap();
                let Ok(chat) = std::fs::read_to_string(dir.join(format!("{sid}.jsonl"))) else {
                    send(json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32002, "message": format!("no session {sid}")}}));
                    continue;
                };
                for l in chat.lines() {
                    let x: Value = serde_json::from_str(l).unwrap();
                    if x.get("method").is_some() {
                        send(x);
                        continue;
                    }
                    send(chunk(sid, x["kind"].as_str().unwrap(), x["text"].as_str().unwrap()));
                }
                reply(json!({"modes": modes}))
            }
            // Its sessions in cwd, each titled once it has a chat.
            "session/list" => {
                let cwd = params["cwd"].as_str().unwrap();
                let mut list = vec![];
                for e in std::fs::read_dir(&dir).unwrap().flatten() {
                    let name = e.file_name().to_string_lossy().to_string();
                    let Some(sid) = name.strip_suffix(".cwd") else { continue };
                    if std::fs::read_to_string(e.path()).unwrap() != cwd { continue }
                    let chat = std::fs::read_to_string(dir.join(format!("{sid}.jsonl"))).unwrap_or_default();
                    list.push(if chat.is_empty() { json!({"sessionId": sid, "cwd": cwd}) } else { json!({"sessionId": sid, "cwd": cwd, "title": format!("chat {sid}")}) });
                }
                reply(json!({"sessions": list}))
            }
            "session/set_mode" => reply(json!({})),
            "session/set_config_option" => {
                assert_eq!(params["configId"], "model");
                reply(json!({"configOptions": options(params["value"].as_str().unwrap())}))
            }
            "session/cancel" | "session/close" => {
                let sid = params["sessionId"].as_str().unwrap();
                let was = held.len();
                for (_, turn) in held.extract_if(.., |(s, _)| s == sid) {
                    send(json!({"jsonrpc": "2.0", "id": turn, "result": {"stopReason": "cancelled"}}));
                }
                if m["method"] == "session/close" {
                    for (_, mut c) in running.extract_if(.., |(s, _)| s == sid) {
                        c.kill().unwrap();
                        c.wait().unwrap();
                    }
                    std::fs::write(dir.join(format!("{sid}.closed")), "").unwrap();
                    reply(json!({}));
                } else if held.len() == was {
                    cancelled_early = true;
                }
            }
            "" if id == 7 => std::fs::write(dir.join("early-answer"), format!("{line}\n")).unwrap(),
            // An answer to a request of its own.
            "" => {}
            "session/prompt" => {
                let sid = params["sessionId"].as_str().unwrap().to_string();
                let text = params["prompt"][0]["text"].as_str().unwrap_or("").to_string();
                let mut words = text.splitn(3, ' ');
                let (verb, a, b) = (words.next().unwrap_or(""), words.next().unwrap_or(""), words.next().unwrap_or(""));
                let mut cancelled = std::mem::take(&mut cancelled_early);
                let mut stop = "end_turn";
                let said = match verb {
                    "hello" => format!("hi: {text}"),
                    // The kinds of block the prompt came as.
                    "blocks" => format!("blocks: {}", params["prompt"].as_array().unwrap().iter().map(|b| b["type"].as_str().unwrap_or("?")).collect::<Vec<_>>().join(",")),
                    "read" => {
                        let r = ask(&mut lines, "fs/read_text_file", json!({"sessionId": sid, "path": a}), &mut cancelled);
                        r["result"]["content"].as_str().map_or_else(|| format!("error: {}", r["error"]["message"]), |c| format!("content: {c}"))
                    }
                    "write" => {
                        let r = ask(&mut lines, "fs/write_text_file", json!({"sessionId": sid, "path": a, "content": b}), &mut cancelled);
                        if r.get("error").is_some() { format!("error: {}", r["error"]["message"]) } else { "wrote".into() }
                    }
                    "ask" => {
                        let r = ask(&mut lines, "session/request_permission", json!({"sessionId": sid, "toolCall": {"toolCallId": "t1", "title": "edit a.txt", "kind": "edit"}, "options": [{"optionId": "allow", "name": "Allow once", "kind": "allow_once"}, {"optionId": "reject", "name": "Reject", "kind": "reject_once"}]}), &mut cancelled);
                        let o = &r["result"]["outcome"];
                        if cancelled { stop = "cancelled"; }
                        format!("{} {}", o["outcome"].as_str().unwrap_or("?"), o["optionId"].as_str().unwrap_or(""))
                    }
                    "term" => {
                        let r = ask(&mut lines, "terminal/create", json!({"sessionId": sid, "command": "ls"}), &mut cancelled);
                        format!("terminal error {}", r["error"]["code"])
                    }
                    "wait" => {
                        while !cancelled {
                            let Some(Ok(l)) = lines.next() else { std::process::exit(0) };
                            let x: Value = serde_json::from_str(&l).unwrap();
                            cancelled = x["method"] == "session/cancel";
                        }
                        stop = "cancelled";
                        "stopped".into()
                    }
                    "hold" | "permit" => {
                        held.push((sid.clone(), id.clone()));
                        if verb == "permit" {
                            send(json!({"jsonrpc": "2.0", "id": 8, "method": "session/request_permission", "params": {"sessionId": sid, "toolCall": {"toolCallId": "t1", "title": "edit b.txt"}, "options": []}}));
                        }
                        continue;
                    }
                    "stuck" => continue,
                    "run" => {
                        let c = Command::new("sleep").arg("1000").spawn().unwrap();
                        let pid = c.id();
                        running.push((sid.clone(), c));
                        format!("{pid}")
                    }
                    "job" => {
                        send(task_spawned(&sid, a, "shell"));
                        let say = dir.join("say");
                        std::thread::spawn(move || loop {
                            let taken = say.with_extension("taken");
                            if std::fs::rename(&say, &taken).is_ok() {
                                for l in std::fs::read_to_string(&taken).unwrap().lines() {
                                    if l == "exit" {
                                        std::process::exit(3);
                                    }
                                    send(serde_json::from_str(l).unwrap());
                                }
                            }
                            std::thread::sleep(std::time::Duration::from_millis(20));
                        });
                        "started".into()
                    }
                    "stray" => {
                        let r = ask(&mut lines, "fs/read_text_file", json!({"sessionId": "nobody", "path": a}), &mut cancelled);
                        format!("stray: {}", r["error"]["message"].as_str().unwrap_or("served"))
                    }
                    "refuse" => { stop = "refusal"; String::new() }
                    "float" => {
                        send(json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "usage_update", "used": 10, "size": 100, "cost": {"amount": 0.25, "currency": "USD"}}}}));
                        "floated".into()
                    }
                    "env" => format!("url={} token={} path={}", std::env::var("GROVE_URL").unwrap_or_default(), std::env::var("GROVE_TOKEN").map_or(0, |t| t.len()), std::env::var("PATH").unwrap_or_default().split(':').next().unwrap_or("")),
                    #[cfg(unix)]
                    "hang" => {
                        unsafe {
                            for sig in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
                                libc::signal(sig, libc::SIG_IGN);
                            }
                        }
                        let child = Command::new("sleep").arg("1000").spawn().unwrap();
                        std::fs::write(dir.join("hung"), format!("{}\n", child.id())).unwrap();
                        loop {
                            std::thread::sleep(std::time::Duration::from_secs(1000));
                        }
                    }
                    "die" => {
                        // Not eprintln!, which libtest would keep.
                        std::io::stderr().write_all(b"fake agent: told to die\n").unwrap();
                        std::process::exit(3)
                    }
                    _ => format!("unknown: {text}"),
                };
                if !said.is_empty() {
                    send(chunk(&sid, "agent_message_chunk", &said));
                }
                let mut f = std::fs::OpenOptions::new().append(true).open(dir.join(format!("{sid}.jsonl"))).unwrap();
                writeln!(f, "{}", json!({"kind": "user_message_chunk", "text": text})).unwrap();
                writeln!(f, "{}", json!({"kind": "agent_message_chunk", "text": said})).unwrap();
                reply(json!({"stopReason": stop}))
            }
            _ if !id.is_null() => send(json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "unknown method"}})),
            _ => {}
        }
    }
    std::process::exit(0);
}

/// What an agent says as a task of its own starts: a background job (kind
/// shell), or a turn it starts by itself (kind turn).
fn task_spawned(sid: &str, id: &str, kind: &str) -> serde_json::Value {
    serde_json::json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "async_task_spawned", "asyncTaskId": id, "name": id, "taskType": kind, "description": format!("run {id}")}}})
}

/// What it says as one's state changes.
fn task_state(sid: &str, id: &str, state: &str) -> serde_json::Value {
    serde_json::json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "async_task_state_update", "asyncTaskId": id, "state": state}}})
}

/// A session's stream from an offset: the agent page's read.
fn acp_read(port: u16, token: &str, idea: &str, session: &str, from: u64, epoch: u64) -> serde_json::Value {
    let (status, body) = call(port, "GET", &format!("/api/acp/read?idea={idea}&agent=fake&session={session}&from={from}&epoch={epoch}"), token, "");
    assert_eq!(status, 200, "{body}");
    serde_json::from_str(&body).unwrap_or_else(|e| panic!("{e}: {body}"))
}

/// Reads a session's stream on from `from` until an event passes `want`,
/// giving the events read and where the next read starts. Fails after 20 s.
fn acp_until(port: u16, token: &str, idea: &str, session: &str, from: &mut u64, want: impl Fn(&serde_json::Value) -> bool) -> Vec<serde_json::Value> {
    let mut seen = vec![];
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while std::time::Instant::now() < deadline {
        let r = acp_read(port, token, idea, session, *from, 0);
        *from = r["next"].as_u64().unwrap();
        for e in r["events"].as_array().unwrap() {
            seen.push(e.clone());
            if want(e) {
                return seen;
            }
        }
        if r["closed"] == true {
            break;
        }
    }
    panic!("not on the stream: {}", serde_json::Value::Array(seen));
}

/// A prompt turn's end: the agent's answer to session/prompt.
fn turn_end(e: &serde_json::Value) -> bool {
    e["dir"] == "in" && e["msg"]["result"]["stopReason"].is_string()
}

/// The text of the agent's message chunks among events.
fn said(events: &[serde_json::Value]) -> String {
    events.iter().filter(|e| e["msg"]["params"]["update"]["sessionUpdate"] == "agent_message_chunk").map(|e| e["msg"]["params"]["update"]["content"]["text"].as_str().unwrap_or("").to_string()).collect()
}

/// Declares the test's fake agent, by each name, in the manifest of a
/// repository's common git directory. Gives where it keeps its files.
fn fake_agents(common: &Path, names: &[&str]) -> PathBuf {
    let fake = common.join("fake-acp");
    std::fs::create_dir_all(&fake).unwrap();
    std::fs::create_dir_all(common.join("grove")).unwrap();
    let me = std::env::current_exe().unwrap();
    let agents: String = names.iter().map(|n| format!("[agent.{n}]\nacp = \"env GROVE_FAKE_ACP={} {} --exact fake_acp_agent -q --test-threads=1\"\n\n", fake.display(), me.display())).collect();
    std::fs::write(common.join("grove/interiors.toml"), agents).unwrap();
    fake
}

/// A POST to grove as the page makes it, and its answer.
fn post_json(port: u16, token: &str, path: &str, body: serde_json::Value) -> serde_json::Value {
    let (_, b) = call(port, "POST", path, token, &body.to_string());
    serde_json::from_str(&b).unwrap_or_else(|e| panic!("{e}: {b}"))
}

/// Opens a new session of an agent in an idea, giving its id.
fn acp_open(port: u16, token: &str, idea: &str, agent: &str) -> String {
    let open = post_json(port, token, "/api/acp/open", serde_json::json!({"idea": idea, "agent": agent, "session": ""}));
    open["session"].as_str().unwrap_or_else(|| panic!("{open}")).to_string()
}

/// Starts a turn in a session.
fn acp_prompt(port: u16, token: &str, idea: &str, agent: &str, session: &str, text: &str) {
    let r = post_json(port, token, "/api/acp/prompt", serde_json::json!({"idea": idea, "agent": agent, "session": session, "text": text}));
    assert_eq!(r["ok"], true, "{r}");
}

/// Waits up to 10 s for ok.
fn soon(what: &str, ok: &dyn Fn() -> bool) {
    for _ in 0..100 {
        if ok() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    panic!("{what}: not within 10 s");
}

/// What the bridge says of an idea on its node, once it says want (up to
/// 5 s): its state and message.
fn status_soon(port: u16, idea: &str, want: &str) -> (String, String) {
    let mut last = (String::new(), String::new());
    for _ in 0..50 {
        let tree: serde_json::Value = serde_json::from_str(&call(port, "GET", "/api/ideas", "", "").1).unwrap();
        let node = tree["ideas"].as_array().unwrap().iter().find(|i| i["id"] == idea).cloned().unwrap_or_default();
        last = (node["agent"]["state"].as_str().unwrap_or("").to_string(), node["agent"]["message"].as_str().unwrap_or("").to_string());
        if last.0 == want {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    last
}

#[test]
fn agents_chat_over_acp() {
    use serde_json::{json, Value};
    let dir = repo_named("grove-acp-test");
    let common = dir.join(".git");
    let fake = common.join("fake-acp");
    std::fs::create_dir_all(&fake).unwrap();
    let me = std::env::current_exe().unwrap();
    std::fs::create_dir_all(common.join("grove")).unwrap();
    std::fs::write(common.join("grove/interiors.toml"), format!(
        "[agent.fake]\nacp = \"env GROVE_FAKE_ACP={} {} --exact fake_acp_agent -q --test-threads=1\"\n", fake.display(), me.display()
    )).unwrap();
    let (ok, a) = grove(&dir, &[], &["branch", "a", "--json"]);
    assert!(ok, "{a}");
    let a = id_of(&a);
    let wt = common.join("grove/worktrees").join(&a);
    let (server, port, token) = serve(&dir, &[]);
    let post = |path: &str, body: Value| -> Value {
        let (_, b) = call(port, "POST", path, &token, &body.to_string());
        serde_json::from_str(&b).unwrap_or_else(|e| panic!("{e}: {b}"))
    };
    let pids = || std::fs::read_dir(&fake).unwrap().flatten().filter_map(|e| e.file_name().to_str()?.strip_prefix("pid-").map(String::from)).collect::<Vec<_>>();

    // The agent is listed with the interiors, and its section is grove's
    // agent page.
    let tree = call(port, "GET", "/api/ideas", "", "").1;
    assert!(tree.contains(r#"{"mode":"agent","name":"fake"}"#), "{tree}");
    assert_eq!(post("/api/interior/open", json!({"idea": a, "interior": "fake"}))["url"], format!("/agent?idea={a}&agent=fake"));
    let page = call(port, "GET", "/agent", "", "").1;
    assert!(page.contains(&format!("var TOKEN = '{token}'")), "the agent page carries the token");
    // Opening a session is a write.
    assert_eq!(call(port, "POST", "/api/acp/open", "wrong", &json!({"idea": a, "agent": "fake", "session": ""}).to_string()).0, 403);

    // A new session, on a process started in the idea's worktree.
    let open = post("/api/acp/open", json!({"idea": a, "agent": "fake", "session": ""}));
    assert_eq!(open["ok"], true, "{open}");
    let sid = open["session"].as_str().unwrap().to_string();
    assert_eq!(open["modes"]["currentModeId"], "ask");
    assert_eq!(open["agent"]["name"], "fake");
    assert_eq!(open["load"], true);
    assert_eq!(open["title"], "", "a new session has no title yet");
    assert_eq!(open["prompt"]["image"], true, "what a prompt can carry: {open}");
    assert_eq!(open["configOptions"][0]["currentValue"], "small", "{open}");
    assert_eq!(std::fs::read_to_string(fake.join(format!("{sid}.cwd"))).unwrap(), wt.display().to_string());
    let mut from = 0;

    // A turn: the prompt goes out, the agent's chunks and its answer come
    // in, and the node goes working, then done.
    let p = post("/api/acp/prompt", json!({"idea": a, "agent": "fake", "session": sid, "text": "hello there"}));
    assert_eq!(p["ok"], true, "{p}");
    let ev = acp_until(port, &token, &a, &sid, &mut from, turn_end);
    assert_eq!(ev[0]["dir"], "out");
    assert_eq!(ev[0]["msg"]["method"], "session/prompt");
    assert_eq!(ev[0]["msg"]["params"]["prompt"], json!([{"type": "text", "text": "hello there"}]), "text alone is one text block");
    assert!(ev.windows(2).all(|w| w[0]["at"].as_u64().unwrap() <= w[1]["at"].as_u64().unwrap()), "each event says when it passed, in order: {ev:?}");
    assert_eq!(said(&ev), "hi: hello there");
    assert_eq!(status_soon(port, &a, "done"), ("done".into(), "".into()));

    // The agent's environment is grove's.
    post("/api/acp/prompt", json!({"idea": a, "agent": "fake", "session": sid, "text": "env"}));
    let grove_dir = dunce::canonicalize(env!("CARGO_BIN_EXE_grove")).unwrap().parent().unwrap().display().to_string();
    let ev = acp_until(port, &token, &a, &sid, &mut from, turn_end);
    assert_eq!(said(&ev), format!("url=http://127.0.0.1:{port} token=32 path={grove_dir}"));

    // Files: read and written inside the worktree, never outside it.
    let outside = dir.join("outside.txt");
    std::fs::write(&outside, "secret\n").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, wt.join("link")).unwrap();
    for (prompt, want) in [
        (format!("read {}/a.txt", wt.display()), "content: a\n".to_string()),
        (format!("read {}/../../../../outside.txt", wt.display()), format!("error: \"{}/../../../../outside.txt is outside the worktree\"", wt.display())),
        (format!("read {}/link", wt.display()), format!("error: \"{}/link is outside the worktree\"", wt.display())),
        ("read a.txt".to_string(), "error: \"a.txt isn't an absolute path\"".to_string()),
        (format!("write {}/new/b.txt hello there", wt.display()), "wrote".to_string()),
        (format!("write {}/x.txt no", common.display()), format!("error: \"{}/x.txt is outside the worktree\"", common.display())),
        ("term".to_string(), "terminal error -32601".to_string()),
    ] {
        if prompt.ends_with("/link") && !cfg!(unix) {
            continue;
        }
        post("/api/acp/prompt", json!({"idea": a, "agent": "fake", "session": sid, "text": prompt}));
        let ev = acp_until(port, &token, &a, &sid, &mut from, turn_end);
        assert_eq!(said(&ev), want, "{prompt}");
        // fs/* aren't on the stream.
        assert!(!ev.iter().any(|e| e["msg"]["method"].as_str().is_some_and(|m| m.starts_with("fs/"))), "{prompt}");
    }
    assert_eq!(std::fs::read_to_string(wt.join("new/b.txt")).unwrap(), "hello there");
    assert!(!common.join("x.txt").exists());

    // Numbers that aren't ints pass through as they are.
    post("/api/acp/prompt", json!({"idea": a, "agent": "fake", "session": sid, "text": "float"}));
    let ev = acp_until(port, &token, &a, &sid, &mut from, turn_end);
    assert!(ev.iter().any(|e| e["msg"]["params"]["update"]["cost"]["amount"] == 0.25), "{ev:?}");

    // A permission request waits on the stream, turning the node amber with
    // what it wants, and stays there for a reloaded page until answered.
    post("/api/acp/prompt", json!({"idea": a, "agent": "fake", "session": sid, "text": "ask"}));
    let ev = acp_until(port, &token, &a, &sid, &mut from, |e| e["msg"]["method"] == "session/request_permission");
    let req_id = ev.last().unwrap()["msg"]["id"].to_string();
    assert_eq!(status_soon(port, &a, "attention"), ("attention".into(), "wants to: edit a.txt".into()));
    let again = acp_read(port, &token, &a, &sid, 0, 0);
    assert!(again["events"].as_array().unwrap().iter().any(|e| e["msg"]["method"] == "session/request_permission"));
    assert_eq!(post("/api/acp/permission", json!({"idea": a, "agent": "fake", "session": sid, "id": req_id, "option": "allow"}))["ok"], true);
    let ev = acp_until(port, &token, &a, &sid, &mut from, turn_end);
    assert_eq!(ev[0]["dir"], "out", "the answer is on the stream");
    assert_eq!(ev[0]["msg"]["result"]["outcome"]["optionId"], "allow");
    assert_eq!(said(&ev), "selected allow");
    assert_eq!(status_soon(port, &a, "done").0, "done");

    // Cancelling a turn answers its permission request as cancelled.
    post("/api/acp/prompt", json!({"idea": a, "agent": "fake", "session": sid, "text": "ask"}));
    acp_until(port, &token, &a, &sid, &mut from, |e| e["msg"]["method"] == "session/request_permission");
    assert_eq!(post("/api/acp/cancel", json!({"idea": a, "agent": "fake", "session": sid}))["ok"], true);
    let ev = acp_until(port, &token, &a, &sid, &mut from, turn_end);
    assert_eq!(said(&ev), "cancelled ");
    assert_eq!(ev.last().unwrap()["msg"]["result"]["stopReason"], "cancelled");
    assert_eq!(status_soon(port, &a, "done"), ("done".into(), "cancelled".into()));

    // And a turn that waits for it.
    post("/api/acp/prompt", json!({"idea": a, "agent": "fake", "session": sid, "text": "wait"}));
    assert_eq!(status_soon(port, &a, "working").0, "working");
    post("/api/acp/cancel", json!({"idea": a, "agent": "fake", "session": sid}));
    let ev = acp_until(port, &token, &a, &sid, &mut from, turn_end);
    assert_eq!(ev.last().unwrap()["msg"]["result"]["stopReason"], "cancelled");

    // A refusal needs attention.
    post("/api/acp/prompt", json!({"idea": a, "agent": "fake", "session": sid, "text": "refuse"}));
    acp_until(port, &token, &a, &sid, &mut from, turn_end);
    assert_eq!(status_soon(port, &a, "attention"), ("attention".into(), "the agent refused".into()));

    // A prompt of content blocks: text, an image, a file embedded as a
    // resource; a kind grove doesn't pass is left out.
    let blocks = json!([
        {"type": "text", "text": "blocks"},
        {"type": "image", "mimeType": "image/png", "data": "iVBORw0KGgo="},
        {"type": "resource", "resource": {"uri": "attachment:notes.txt", "mimeType": "text/plain", "text": "hello"}},
        {"type": "audio", "mimeType": "audio/wav", "data": "AAAA"}
    ]);
    post("/api/acp/prompt", json!({"idea": a, "agent": "fake", "session": sid, "prompt": blocks}));
    let ev = acp_until(port, &token, &a, &sid, &mut from, turn_end);
    assert_eq!(said(&ev), "blocks: text,image,resource");
    assert_eq!(ev[0]["msg"]["params"]["prompt"][1]["data"], "iVBORw0KGgo=", "the image as it was sent");

    // Modes: set, said on the stream, and kept for a reopened section,
    // which doesn't load the session again while it's open.
    assert_eq!(post("/api/acp/mode", json!({"idea": a, "agent": "fake", "session": sid, "mode": "auto"}))["ok"], true);
    acp_until(port, &token, &a, &sid, &mut from, |e| e["msg"]["params"]["update"]["currentModeId"] == "auto");
    // Config options, such as the model, likewise.
    let set = post("/api/acp/config", json!({"idea": a, "agent": "fake", "session": sid, "config": "model", "value": "big"}));
    assert_eq!(set["ok"], true, "{set}");
    acp_until(port, &token, &a, &sid, &mut from, |e| e["msg"]["params"]["update"]["sessionUpdate"] == "config_option_update" && e["msg"]["params"]["update"]["configOptions"][0]["currentValue"] == "big");
    let reopen = post("/api/acp/open", json!({"idea": a, "agent": "fake", "session": sid}));
    assert_eq!(reopen["modes"]["currentModeId"], "auto", "{reopen}");
    assert_eq!(reopen["configOptions"][0]["currentValue"], "big", "{reopen}");
    assert_eq!(reopen["title"], format!("chat {sid}"), "its title, from session/list: {reopen}");
    let all = acp_read(port, &token, &a, &sid, 0, 0);
    assert!(!all["events"].as_array().unwrap().iter().any(|e| e["msg"]["params"]["update"]["sessionUpdate"] == "user_message_chunk"), "not replayed");

    // Another section is another session on the same process.
    let other = post("/api/acp/open", json!({"idea": a, "agent": "fake", "session": ""}));
    let sid2 = other["session"].as_str().unwrap().to_string();
    assert_ne!(sid2, sid);
    assert_eq!(pids().len(), 1, "one process per agent per idea");
    post("/api/acp/prompt", json!({"idea": a, "agent": "fake", "session": sid2, "text": "hello two"}));
    let ev = acp_until(port, &token, &a, &sid2, &mut 0, turn_end);
    assert_eq!(said(&ev), "hi: hello two", "the other session's stream is its own");
    assert!(ev.iter().all(|e| e["msg"]["params"]["sessionId"].as_str().is_none_or(|s| s == sid2)), "{ev:?}");

    // The section keeps its session in the idea's metadata.
    let lay = post("/api/ideas/layout", json!({"id": a, "sections": [{"interior": "fake", "session": sid}]}));
    assert_eq!(lay["ok"], true, "{lay}");
    let meta = std::fs::read_to_string(common.join(format!("grove/ideas/{a}.toml"))).unwrap();
    assert!(meta.contains(&format!("interior = \"fake\"\nexpanded = true\nterm = 0\nsession = \"{sid}\"\n")), "{meta}");
    let tree = call(port, "GET", "/api/ideas", "", "").1;
    assert!(tree.contains(&format!(r#""sections":[{{"expanded":true,"interior":"fake","session":"{sid}","term":0}}]"#)), "{tree}");
    // An idea branched from it starts with no chats, not even a blank one.
    let b = post("/api/ideas/branch", json!({"from": a}));
    let b = b["id"].as_str().unwrap().to_string();
    let meta_b = std::fs::read_to_string(common.join(format!("grove/ideas/{b}.toml"))).unwrap();
    assert!(!meta_b.contains("[[sections]]"), "{meta_b}");

    // After a restart, opening the section loads its session, which replays
    // the chat onto a new stream.
    drop(server);
    let (server, port, token) = serve(&dir, &[]);
    let post = |path: &str, body: Value| -> Value {
        let (_, b) = call(port, "POST", path, &token, &body.to_string());
        serde_json::from_str(&b).unwrap_or_else(|e| panic!("{e}: {b}"))
    };
    let back = post("/api/acp/open", json!({"idea": a, "agent": "fake", "session": sid}));
    assert_eq!(back["session"], sid.as_str(), "{back}");
    assert_eq!(back["title"], format!("chat {sid}"), "the replay doesn't carry the title, session/list does: {back}");
    assert_eq!(pids().len(), 2);
    let mut from = 0;
    let ev = acp_until(port, &token, &a, &sid, &mut from, |e| e["msg"]["params"]["update"]["content"]["text"] == "hi: hello there");
    assert!(ev.iter().any(|e| e["msg"]["params"]["update"]["sessionUpdate"] == "user_message_chunk" && e["msg"]["params"]["update"]["content"]["text"] == "hello there"), "{ev:?}");
    let gone = post("/api/acp/open", json!({"idea": a, "agent": "fake", "session": "nope"}));
    assert_eq!(gone["error"], "cannot load the session: no session nope", "{gone}");

    // An agent that exits mid-turn: the stream closes, saying why, and the
    // node needs attention. Opening the section starts it again.
    post("/api/acp/prompt", json!({"idea": a, "agent": "fake", "session": sid, "text": "die"}));
    let ev = acp_until(port, &token, &a, &sid, &mut from, |e| e["msg"]["method"] == "_grove/exited");
    let exit = &ev.last().unwrap()["msg"]["params"];
    assert_eq!(exit["code"], 3);
    assert_eq!(exit["stderr"], "fake agent: told to die");
    assert_eq!(status_soon(port, &a, "attention"), ("attention".into(), "the agent exited mid-turn".into()));
    let mut closed = false;
    for _ in 0..50 {
        if acp_read(port, &token, &a, &sid, from, 0)["closed"] == true {
            closed = true;
            break;
        }
    }
    assert!(closed, "the stream closes");
    let prompt = post("/api/acp/prompt", json!({"idea": a, "agent": "fake", "session": sid, "text": "hello"}));
    assert_eq!(prompt["error"], "the agent isn't running: reopen its section");
    assert_eq!(post("/api/acp/open", json!({"idea": a, "agent": "fake", "session": sid}))["ok"], true);
    assert_eq!(pids().len(), 3);

    // Discarding the idea stops its agent, and keeps the section's session
    // for when it's restored.
    let live = pids().into_iter().max_by_key(|p| p.parse::<u32>().unwrap()).unwrap();
    std::fs::remove_file(wt.join("link")).ok();
    std::fs::remove_dir_all(wt.join("new")).unwrap();
    assert_eq!(post("/api/ideas/discard", json!({"id": b}))["ok"], true);
    let d = post("/api/ideas/discard", json!({"id": a}));
    assert_eq!(d["ok"], true, "{d}");
    let mut dead = false;
    for _ in 0..50 {
        if !Command::new("kill").args(["-0", &live]).status().unwrap().success() {
            dead = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    assert!(dead, "the agent's process stopped with its idea");
    let meta = std::fs::read_to_string(common.join(format!("grove/ideas/{a}.toml"))).unwrap();
    assert!(meta.contains(&format!("session = \"{sid}\"")), "{meta}");

    drop(server);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ideas_share_an_agent_process() {
    use serde_json::{json, Value};
    let dir = repo_named("grove-acp-shared-test");
    let common = dir.join(".git");
    let fake = common.join("fake-acp");
    std::fs::create_dir_all(&fake).unwrap();
    std::fs::create_dir_all(common.join("grove")).unwrap();
    std::fs::write(common.join("grove/interiors.toml"), format!(
        "[agent.fake]\nshared = true\nacp = \"env GROVE_FAKE_ACP={} {} --exact fake_acp_agent -q --test-threads=1\"\n", fake.display(), std::env::current_exe().unwrap().display()
    )).unwrap();
    let branch = |name: &str| {
        let (ok, out) = grove(&dir, &[], &["branch", name, "--json"]);
        assert!(ok, "{out}");
        let id = id_of(&out);
        let wt = common.join("grove/worktrees").join(&id);
        std::fs::write(wt.join("mine.txt"), format!("{name}'s\n")).unwrap();
        (id, wt)
    };
    let ((a, wa), (b, wb)) = (branch("a"), branch("b"));
    let (_server, port, token) = serve(&dir, &[]);
    let post = |path: &str, body: Value| -> Value {
        let (_, b) = call(port, "POST", path, &token, &body.to_string());
        serde_json::from_str(&b).unwrap_or_else(|e| panic!("{e}: {b}"))
    };
    let pids = || std::fs::read_dir(&fake).unwrap().flatten().filter(|e| e.file_name().to_str().unwrap_or("").starts_with("pid-")).count();
    let open = |idea: &str, session: &str| post("/api/acp/open", json!({"idea": idea, "agent": "fake", "session": session}));
    let prompt = |idea: &str, sid: &str, text: &str| {
        let p = post("/api/acp/prompt", json!({"idea": idea, "agent": "fake", "session": sid, "text": text}));
        assert_eq!(p["ok"], true, "{p}");
    };

    // Two ideas opening their first chats at once start one process, in no
    // idea's worktree, each session with its own idea's as cwd.
    let (oa, ob) = std::thread::scope(|s| {
        let (x, y) = (s.spawn(|| open(&a, "")), s.spawn(|| open(&b, "")));
        (x.join().unwrap(), y.join().unwrap())
    });
    let sa = oa["session"].as_str().unwrap_or_else(|| panic!("{oa}")).to_string();
    let sb = ob["session"].as_str().unwrap_or_else(|| panic!("{ob}")).to_string();
    assert_ne!(sa, sb);
    assert_eq!(pids(), 1, "one process for both");
    assert_eq!(std::fs::read_to_string(fake.join("cwd")).unwrap(), std::fs::canonicalize(&common).unwrap().display().to_string());
    for (sid, wt) in [(&sa, &wa), (&sb, &wb)] {
        assert_eq!(std::fs::read_to_string(fake.join(format!("{sid}.cwd"))).unwrap(), wt.display().to_string());
    }

    // Files: each session has its own idea's worktree, and no other; a
    // session grove doesn't know has none.
    let (mut fa, mut fb) = (0, 0);
    for (text, want) in [
        (format!("read {}", wa.join("mine.txt").display()), "content: a's\n".to_string()),
        (format!("read {}", wb.join("mine.txt").display()), format!("error: \"{} is outside the worktree\"", wb.join("mine.txt").display())),
        (format!("write {} x", wb.join("new.txt").display()), format!("error: \"{} is outside the worktree\"", wb.join("new.txt").display())),
        (format!("stray {}", wa.join("mine.txt").display()), "stray: grove has no such session open".to_string()),
    ] {
        prompt(&a, &sa, &text);
        assert_eq!(said(&acp_until(port, &token, &a, &sa, &mut fa, turn_end)), want);
    }
    assert!(!wb.join("new.txt").exists());
    prompt(&b, &sb, &format!("read {}", wb.join("mine.txt").display()));
    let ev = acp_until(port, &token, &b, &sb, &mut fb, turn_end);
    assert_eq!(said(&ev), "content: b's\n");
    assert!(ev.iter().all(|e| !e.to_string().contains(&sa)), "b's stream has nothing of a's: {ev:?}");

    // An idea's page can't reach another's session.
    let p = post("/api/acp/prompt", json!({"idea": a, "agent": "fake", "session": sb, "text": "hello"}));
    assert_eq!(p["error"], "the agent isn't running: reopen its section");
    assert_eq!(acp_read(port, &token, &a, &sb, 0, 0)["events"], json!([]));
    assert_eq!(open(&a, &sb)["error"], "cannot load the session: it's open in another idea");

    // What a new session says and asks before session/new's answer: kept
    // for its stream, but no file is read for it yet.
    let (e, we) = branch("e");
    std::fs::write(we.join("early"), "secret").unwrap();
    let se = open(&e, "")["session"].as_str().unwrap().to_string();
    let early = read_soon(&fake.join("early-answer"));
    assert!(early.contains("grove has no such session open") && !early.contains("secret"), "{early}");
    prompt(&e, &se, &format!("read {}", we.join("early").display()));
    assert_eq!(said(&acp_until(port, &token, &e, &se, &mut 0, turn_end)), "earlycontent: secret");

    // Status goes to the session's own idea, and a turn ending in one says
    // nothing of the other's.
    prompt(&b, &sb, "permit");
    assert_eq!(status_soon(port, &b, "attention"), ("attention".into(), "wants to: edit b.txt".into()));
    prompt(&a, &sa, "hello a");
    acp_until(port, &token, &a, &sa, &mut fa, turn_end);
    assert_eq!(status_soon(port, &a, "done").0, "done");
    assert_eq!(status_soon(port, &b, "attention").0, "attention");
    post("/api/acp/cancel", json!({"idea": b, "agent": "fake", "session": sb}));
    assert_eq!(status_soon(port, &b, "done"), ("done".into(), "cancelled".into()));

    // The process dying ends every idea's chats, each told of it; each
    // recovers by opening its session again, on one new process.
    prompt(&b, &sb, "hold");
    assert_eq!(status_soon(port, &b, "working").0, "working");
    let old = acp_read(port, &token, &b, &sb, 0, 0)["epoch"].as_u64().unwrap();
    prompt(&a, &sa, "die");
    acp_until(port, &token, &a, &sa, &mut fa, |e| e["msg"]["method"] == "_grove/exited");
    let ev = acp_until(port, &token, &b, &sb, &mut fb, |e| e["msg"]["method"] == "_grove/exited");
    assert_eq!(ev.iter().filter(|e| e["msg"]["method"] == "_grove/exited").count(), 1);
    for i in [&a, &b] {
        assert_eq!(status_soon(port, i, "attention"), ("attention".into(), "the agent exited mid-turn".into()));
    }
    assert_eq!(status_soon(port, &e, "done").0, "done", "an idea with no turn running isn't bothered");
    assert_eq!(open(&a, &sa)["ok"], true);
    // b's page, still on the old process, sees that it's another now.
    let r = acp_read(port, &token, &b, &sb, fb, old);
    assert!(r["epoch"] != old && r["closed"] == true, "{r}");
    assert_eq!(open(&b, &sb)["ok"], true);
    assert_eq!(pids(), 2, "one new process for both");
    for (i, sid, text) in [(&a, &sa, "hi: hello a"), (&b, &sb, "content: b's\n")] {
        acp_until(port, &token, i, sid, &mut 0, |e| e["msg"]["params"]["update"]["content"]["text"] == text);
    }

    // Discarding an idea ends its session, its turn and what it ran, and no
    // other idea's.
    let runs = |idea: &str, sid: &str| -> i32 {
        prompt(idea, sid, "run");
        let mut from = acp_read(port, &token, idea, sid, 0, 0)["next"].as_u64().unwrap();
        from = from.saturating_sub(4);
        let ev = acp_until(port, &token, idea, sid, &mut from, |e| e["msg"]["params"]["update"]["content"]["text"].as_str().is_some_and(|t| t.parse::<i32>().is_ok()));
        ev.last().unwrap()["msg"]["params"]["update"]["content"]["text"].as_str().unwrap().parse().unwrap()
    };
    let (ra, rb) = (runs(&a, &sa), runs(&b, &sb));
    prompt(&b, &sb, "job j");
    assert_eq!(status_soon(port, &b, "waiting"), ("waiting".into(), "run j".into()));
    prompt(&b, &sb, "permit");
    assert_eq!(status_soon(port, &b, "attention").0, "attention");
    std::fs::remove_file(wb.join("mine.txt")).unwrap();
    let d = post("/api/ideas/discard", json!({"id": b}));
    assert_eq!(d["ok"], true, "{d}");
    #[cfg(unix)]
    {
        assert!(gone_soon(rb), "what b ran is stopped");
        assert_eq!(unsafe { libc::kill(ra, 0) }, 0, "what a ran goes on");
    }
    let mut from = acp_read(port, &token, &a, &sa, 0, 0)["next"].as_u64().unwrap();
    prompt(&a, &sa, "hello again");
    assert_eq!(said(&acp_until(port, &token, &a, &sa, &mut from, turn_end)), "hi: hello again");
    assert_eq!(pids(), 2, "on the same process");

    // Restored, its chat loads again, its node's status starting afresh.
    let r = post("/api/ideas/restore", json!({"id": b}));
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(open(&b, &sb)["ok"], true);
    prompt(&b, &sb, "hello back");
    acp_until(port, &token, &b, &sb, &mut 0, |e| e["msg"]["params"]["update"]["content"]["text"] == "hi: hello back");
    assert_eq!(status_soon(port, &b, "done").0, "done");
    assert_eq!(pids(), 2);

    drop(_server);
    // An agent that can't close one session can't be shared.
    std::fs::write(fake.join("no-close"), "").unwrap();
    let (_server, port, token) = serve(&dir, &[]);
    let (_, out) = call(port, "POST", "/api/acp/open", &token, &json!({"idea": a, "agent": "fake", "session": ""}).to_string());
    assert!(out.contains("fake can't be shared between ideas"), "{out}");
    drop(_server);
    let _ = std::fs::remove_dir_all(&dir);
}

/// An agent's background jobs, which outlive its turns, and the turns it
/// starts by itself: what its node says, and when its idea is rebased.
#[test]
fn agents_work_without_a_prompt() {
    use serde_json::{json, Value};
    let dir = repo_named("grove-acp-tasks-test");
    let common = dir.join(".git");
    let make = |name: &str| {
        let (ok, out) = grove(&dir, &[], &["branch", name, "--json"]);
        assert!(ok, "{out}");
        let id = id_of(&out);
        let wt = common.join("grove/worktrees").join(&id);
        std::fs::write(wt.join(format!("{name}.txt")), "x\n").unwrap();
        git(&wt, &["add", "."]);
        git(&wt, &["commit", "-qm", name]);
        (id, wt)
    };
    let ((g, wg), (m, _), (n, _)) = (make("G"), make("M"), make("N"));
    let fake = fake_agents(&common, &["fake"]);
    let (_server, port, token) = serve(&dir, &[]);
    let sid = acp_open(port, &token, &g, "fake");
    let say = |lines: &[Value]| {
        let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
        std::fs::write(fake.join("say.new"), text).unwrap();
        std::fs::rename(fake.join("say.new"), fake.join("say")).unwrap();
    };
    let is = |state: &str, message: &str| assert_eq!(status_soon(port, &g, state), (state.to_string(), message.to_string()));
    let prompt = |sid: &str, text: &str| acp_prompt(port, &token, &g, "fake", sid, text);
    let merge = |id: &str| {
        let (status, out) = call(port, "POST", "/api/ideas/merge", &token, &json!({"id": id}).to_string());
        assert_eq!(status, 200, "{out}");
    };
    let up_to_date = || follow_in(port, "G") == (String::new(), String::new(), false);

    // A job that outlives its turn isn't done, nor working: the idea waits
    // on it, and so does a rebase, saying so.
    prompt(&sid, "job j1");
    is("waiting", "run j1");
    merge(&m);
    soon("G waits for its job", &|| follow_in(port, "G") == ("waiting".into(), "waiting for the agent's background job to finish".into(), false));
    assert!(!wg.join("M.txt").exists());

    // Its end frees the idea.
    say(&[task_state(&sid, "j1", "completed")]);
    is("done", "");
    soon("G is freed by its job's end", &up_to_date);
    assert!(wg.join("M.txt").exists());

    // The agent starts a turn by itself: working, holding off a rebase until
    // it ends.
    say(&[task_spawned(&sid, "t1", "turn")]);
    is("working", "");
    merge(&n);
    soon("G waits for the turn", &|| follow_in(port, "G") == ("waiting".into(), "waiting for the agent to finish".into(), false));
    assert!(!wg.join("N.txt").exists());

    // A permission asked for in such a turn, and answered: working again.
    say(&[json!({"jsonrpc": "2.0", "id": 9, "method": "session/request_permission", "params": {"sessionId": sid, "toolCall": {"toolCallId": "t", "title": "edit c.txt"}, "options": []}})]);
    is("attention", "wants to: edit c.txt");
    let r = post_json(port, &token, "/api/acp/permission", json!({"idea": g, "agent": "fake", "session": sid, "id": "9", "option": "allow"}));
    assert_eq!(r["ok"], true, "{r}");
    is("working", "");

    // Its end: done, and the rebase goes ahead.
    say(&[task_state(&sid, "t1", "running"), task_state(&sid, "t1", "completed")]);
    is("done", "");
    soon("G is freed", &up_to_date);
    assert!(wg.join("N.txt").exists());

    // Several sessions in the idea: another's turn, and its own job, each
    // count. A job that ends with nothing after it leaves the idea done.
    let other = acp_open(port, &token, &g, "fake");
    say(&[task_spawned(&sid, "j2", "shell"), task_spawned(&other, "j3", "shell")]);
    is("waiting", "run j2 (and 1 more)");
    prompt(&other, "hold");
    is("working", "");
    say(&[task_state(&sid, "j2", "failed"), task_spawned(&sid, "t2", "turn")]);
    acp_until(port, &token, &g, &sid, &mut 0, |e| e["msg"]["params"]["update"]["asyncTaskId"] == "t2");
    post_json(port, &token, "/api/acp/cancel", json!({"idea": g, "agent": "fake", "session": other}));
    acp_until(port, &token, &g, &other, &mut 0, turn_end);
    is("working", "");
    say(&[task_state(&sid, "t2", "stopped")]);
    is("waiting", "run j3");
    say(&[task_state(&other, "j3", "stopped")]);
    is("done", "");

    // A turn of its own that fails needs attention, and a job's end after it
    // doesn't hide that.
    say(&[task_spawned(&sid, "j4", "shell"), task_spawned(&sid, "t3", "turn"), task_state(&sid, "t3", "failed"), task_state(&sid, "j4", "completed")]);
    acp_until(port, &token, &g, &sid, &mut 0, |e| e["msg"]["params"]["update"]["asyncTaskId"] == "j4" && e["msg"]["params"]["update"]["state"] == "completed");
    is("attention", "error: the turn failed");

    // Exiting in a turn of its own is exiting mid-turn, and holds nothing.
    say(&[task_spawned(&sid, "t4", "turn")]);
    is("working", "");
    std::fs::write(fake.join("say"), "exit\n").unwrap();
    is("attention", "the agent exited mid-turn");

    // Loading the session again replays its tasks, which are over, even one
    // whose end isn't there.
    let mut chat = std::fs::OpenOptions::new().append(true).open(fake.join(format!("{sid}.jsonl"))).unwrap();
    use std::io::Write;
    for x in [task_spawned(&sid, "old", "shell"), task_spawned(&sid, "old-turn", "turn")] {
        writeln!(chat, "{x}").unwrap();
    }
    let open = post_json(port, &token, "/api/acp/open", json!({"idea": g, "agent": "fake", "session": sid}));
    assert_eq!(open["ok"], true, "{open}");
    acp_until(port, &token, &g, &sid, &mut 0, |e| e["msg"]["params"]["update"]["asyncTaskId"] == "old-turn");
    prompt(&sid, "hello");
    is("done", "");
    let (o, _) = make("O");
    merge(&o);
    soon("G is rebased: no turn runs", &up_to_date);
    assert!(wg.join("O.txt").exists());

    // Exiting with only a job running loses the job.
    prompt(&sid, "job j5");
    is("waiting", "run j5");
    std::fs::write(fake.join("say"), "exit\n").unwrap();
    is("attention", "the agent exited with a background job running");

    // An idea discarded with a turn and a job open, and restored, starts
    // afresh.
    let open = post_json(port, &token, "/api/acp/open", json!({"idea": g, "agent": "fake", "session": sid}));
    assert_eq!(open["ok"], true, "{open}");
    prompt(&sid, "job j6");
    is("waiting", "run j6");
    say(&[task_spawned(&sid, "t6", "turn")]);
    is("working", "");
    for what in ["discard", "restore"] {
        let r = post_json(port, &token, &format!("/api/ideas/{what}"), json!({"id": g}));
        assert_eq!(r["ok"], true, "{r}");
    }
    is("", "");
    let open = post_json(port, &token, "/api/acp/open", json!({"idea": g, "agent": "fake", "session": sid}));
    assert_eq!(open["ok"], true, "{open}");
    prompt(&sid, "hello");
    is("done", "");

    // Closing a chat ends its job and its own turn with it, though the agent
    // says nothing of them, and frees the idea. Another chat's job counts on.
    let other = acp_open(port, &token, &g, "fake");
    prompt(&other, "hello");
    prompt(&sid, "job j7");
    is("waiting", "run j7");
    say(&[task_spawned(&other, "j8", "shell"), task_spawned(&sid, "t7", "turn")]);
    is("working", "");
    let close = |s: &str| assert_eq!(post_json(port, &token, "/api/acp/close", json!({"idea": g, "agent": "fake", "session": s})), json!({"ok": true}));
    let (p, _) = make("P");
    merge(&p);
    soon("G waits for the turn", &|| follow_in(port, "G").1 == "waiting for the agent to finish");
    close(&sid);
    is("waiting", "run j8");
    assert!(!wg.join("P.txt").exists());
    close(&other);
    is("done", "closed");
    soon("G is freed by its chats' closing", &up_to_date);
    assert!(wg.join("P.txt").exists());

    drop(_server);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Closing a section ends its agent's session, and only that: its turn, its
/// permission request and what it ran, on a shared process and an idea's
/// own; also one still opening. Another page reading it is told.
#[test]
fn closing_a_section_ends_its_session() {
    use serde_json::{json, Value};
    let dir = repo_named("grove-acp-close-test");
    let common = dir.join(".git");
    let fake = fake_agents(&common, &["fake", "own"]);
    let manifest = common.join("grove/interiors.toml");
    let text = std::fs::read_to_string(&manifest).unwrap();
    std::fs::write(&manifest, text.replace("[agent.fake]\n", "[agent.fake]\nshared = true\n")).unwrap();
    let branch = |name: &str| {
        let (ok, out) = grove(&dir, &[], &["branch", name, "--json"]);
        assert!(ok, "{out}");
        id_of(&out)
    };
    let (a, b) = (branch("a"), branch("b"));
    let wa = common.join("grove/worktrees").join(&a);
    let (_server, port, token) = serve(&dir, &[]);
    let post = |path: &str, body: Value| post_json(port, &token, path, body);
    let close = |idea: &str, agent: &str, session: &str, section: &str| post("/api/acp/close", json!({"idea": idea, "agent": agent, "session": session, "section": section}));
    let open = |session: &str, section: &str| post("/api/acp/open", json!({"idea": a, "agent": "fake", "session": session, "section": section}));
    let pids = || std::fs::read_dir(&fake).unwrap().flatten().filter(|e| e.file_name().to_str().unwrap_or("").starts_with("pid-")).count();
    let told = |sid: &str| fake.join(format!("{sid}.closed")).exists();
    let ok = json!({"ok": true});

    // With nothing open there's nothing to close, and no agent is started.
    assert_eq!(close(&a, "fake", "none", ""), ok);
    assert_eq!(pids(), 0);
    assert_eq!(call(port, "POST", "/api/acp/close", "wrong", &json!({"idea": a, "agent": "fake", "session": "none"}).to_string()).0, 403);

    // Three chats on one process, two of them a's, a turn held in each.
    let s1 = acp_open(port, &token, &a, "fake");
    let s2 = acp_open(port, &token, &a, "fake");
    let sb = acp_open(port, &token, &b, "fake");
    acp_prompt(port, &token, &a, "fake", &s1, "run");
    let ev = acp_until(port, &token, &a, &s1, &mut 0, turn_end);
    let ran: i32 = said(&ev).parse().unwrap();
    acp_prompt(port, &token, &a, "fake", &s1, "permit");
    assert_eq!(status_soon(port, &a, "attention").0, "attention");
    acp_prompt(port, &token, &b, "fake", &sb, "hold");
    assert_eq!(status_soon(port, &b, "working").0, "working");

    // Another idea can't close it.
    assert_eq!(close(&b, "fake", &s1, ""), ok);
    assert!(!told(&s1));
    assert_eq!(acp_read(port, &token, &a, &s1, 0, 0)["ended"], Value::Null);

    // Closed: the agent is told, the turn and its permission request are
    // over, and a page waiting on the stream hears of it at once.
    let next = acp_read(port, &token, &a, &s1, 0, 0)["next"].as_u64().unwrap();
    let r = std::thread::scope(|s| {
        let waiting = s.spawn(|| acp_read(port, &token, &a, &s1, next, 0));
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert_eq!(close(&a, "fake", &s1, ""), ok);
        assert!(told(&s1));
        waiting.join().unwrap()
    });
    assert!(r["ended"] == true || !r["events"].as_array().unwrap().is_empty(), "{r}");
    assert_eq!(acp_read(port, &token, &a, &s1, 0, 0)["ended"], true);
    assert_eq!(status_soon(port, &a, "done"), ("done".into(), "cancelled".into()));
    #[cfg(unix)]
    assert!(gone_soon(ran), "what it ran is stopped");
    let _ = ran;
    let p = post("/api/acp/prompt", json!({"idea": a, "agent": "fake", "session": s1, "text": "hello"}));
    assert_eq!(p["error"], "the agent isn't running: reopen its section");

    // The others go on, on the same process, and closing it again is fine.
    assert_eq!(close(&a, "fake", &s1, ""), ok);
    assert_eq!(status_soon(port, &b, "working").0, "working");
    assert!(!told(&s2) && !told(&sb));
    acp_prompt(port, &token, &a, "fake", &s2, "hello");
    assert_eq!(said(&acp_until(port, &token, &a, &s2, &mut 0, turn_end)), "hi: hello");
    assert_eq!(pids(), 1);

    // It can be opened again, if asked.
    assert_eq!(open(&s1, "")["ok"], true);
    assert_eq!(acp_read(port, &token, &a, &s1, 0, 0)["ended"], Value::Null);

    // A turn the agent never answers doesn't keep the node working.
    std::fs::remove_file(fake.join(format!("{s1}.closed"))).unwrap();
    acp_prompt(port, &token, &a, "fake", &s1, "stuck");
    assert_eq!(status_soon(port, &a, "working").0, "working");
    assert_eq!(close(&a, "fake", &s1, ""), ok);
    assert!(told(&s1));
    assert_eq!(status_soon(port, &a, "done"), ("done".into(), "closed".into()));

    // Closed by its section while it opens, a new chat and one loading: the
    // page may know no session yet.
    std::fs::write(wa.join("slow"), "").unwrap();
    for (n, session) in ["", s1.as_str()].iter().enumerate() {
        let _ = std::fs::remove_file(fake.join(format!("{s1}.closed")));
        let section = format!("sec{n}");
        let closed = || std::fs::read_dir(&fake).unwrap().flatten().filter(|e| e.file_name().to_str().unwrap_or("").ends_with(".closed")).count();
        let before = closed();
        let r = std::thread::scope(|s| {
            let opening = s.spawn(|| open(session, &section));
            std::thread::sleep(std::time::Duration::from_millis(300));
            assert_eq!(close(&a, "fake", session, &section), ok);
            opening.join().unwrap()
        });
        assert_eq!(r["error"], "the chat was closed, or its idea stopped, as it opened", "{r}");
        soon("the agent is told", &|| closed() > before);
    }
    std::fs::remove_file(wa.join("slow")).unwrap();
    // And just after, before the page heard its session.
    let s3 = open("", "sec3")["session"].as_str().unwrap().to_string();
    assert_eq!(close(&a, "fake", "", "sec3"), ok);
    assert!(told(&s3));

    // An idea's own agent that can't close a session has its turn cancelled.
    std::fs::write(fake.join("no-close"), "").unwrap();
    let so = acp_open(port, &token, &a, "own");
    acp_prompt(port, &token, &a, "own", &so, "hold");
    assert_eq!(status_soon(port, &a, "working").0, "working");
    assert_eq!(close(&a, "own", &so, ""), ok);
    assert!(!told(&so));
    assert_eq!(status_soon(port, &a, "done"), ("done".into(), "cancelled".into()));

    // Nor is it an error once the process is gone.
    acp_prompt(port, &token, &b, "fake", &sb, "hold");
    acp_prompt(port, &token, &a, "fake", &s2, "die");
    acp_until(port, &token, &b, &sb, &mut 0, |e| e["msg"]["method"] == "_grove/exited");
    let n = pids();
    assert_eq!(close(&b, "fake", &sb, ""), ok);
    assert_eq!(pids(), n);
    drop(_server);
    let _ = std::fs::remove_dir_all(&dir);
}

/// What the page asks of grove when a section is closed, and when it's only
/// hidden. grove_close.js checks it with node; without node the test says so
/// and passes.
#[test]
fn sections_close() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = match Command::new("node").arg(here.join("tests/grove_close.js")).arg(here.join("../web/grove.html")).output() {
        Ok(out) => out,
        Err(e) => {
            eprintln!("sections_close: skipped, no node ({e})");
            return;
        }
    };
    assert!(out.status.success(), "grove_close.js:\n{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
}

/// Agents run with npx start from grove's own copy of the package once it
/// has one, which it keeps up to date, against a fake npm and npx.
#[cfg(unix)]
#[test]
fn agents_start_without_npx() {
    use serde_json::{json, Value};
    use std::os::unix::fs::PermissionsExt;
    let dir = repo_named("grove-npx-test");
    let common = dir.join(".git");
    let (fake, bin, cache) = (common.join("fake-acp"), common.join("bin"), common.join("cache"));
    for d in [&fake, &bin, &cache, &common.join("grove")] {
        std::fs::create_dir_all(d).unwrap();
    }
    let script = |name: &str, text: String| {
        let p = bin.join(name);
        std::fs::write(&p, format!("#!/bin/sh\n{text}")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    };
    let log = common.join("ran");
    let run = format!("GROVE_FAKE_ACP={} exec {} --exact fake_acp_agent -q --test-threads=1", fake.display(), std::env::current_exe().unwrap().display());
    script("npx", format!("echo \"npx $*\" >> {}\n{run}\n", log.display()));
    // npm view <name> version; npm install --prefix <dir> .. <name>@<version>
    script("npm", format!(r#"if [ "$1" = view ]; then cat {common}/latest; exit; fi
m="$3/node_modules"; mkdir -p "$m/@x/agent" "$m/.bin"
echo '{{"bin": {{"run-it": "x.js"}}}}' > "$m/@x/agent/package.json"
for last; do :; done
printf '#!/bin/sh\necho "copy %s $*" >> {log}\n%s\n' "$last" '{run}' > "$m/.bin/run-it"
chmod +x "$m/.bin/run-it"
"#, common = common.display(), log = log.display()));
    std::fs::write(common.join("latest"), "1.0.0\n").unwrap();
    std::fs::write(common.join("grove/interiors.toml"), "[agent.fake]\nacp = \"npx -y @x/agent --flag\"\n").unwrap();
    let path = PathBuf::from(format!("{}:{}", bin.display(), std::env::var("PATH").unwrap()));
    let env: [(&str, &Path); 2] = [("PATH", &path), ("XDG_CACHE_HOME", &cache)];
    let home = cache.join("grove/agents/@x+agent");
    let start = |want: &str| {
        let (server, port, token) = serve(&dir, &env);
        let (_, out) = call(port, "POST", "/api/acp/open", &token, &json!({"idea": "", "agent": "fake", "session": ""}).to_string());
        assert_eq!(serde_json::from_str::<Value>(&out).unwrap()["ok"], true, "{out}");
        for _ in 0..100 {
            if std::fs::read_to_string(home.join("current")).is_ok_and(|v| v == want) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert_eq!(std::fs::read_to_string(home.join("current")).unwrap(), want);
        server
    };
    // The first start is npx's, with a copy made behind it; the next is the
    // copy's, which a new version replaces for the one after.
    drop(start("1.0.0"));
    std::fs::write(common.join("latest"), "1.1.0\n").unwrap();
    let held = start("1.1.0");
    assert!(home.join("1.0.0").is_dir(), "a version an agent runs from stays");
    drop(held);
    std::fs::write(common.join("latest"), "1.2.0\n").unwrap();
    drop(start("1.2.0"));
    assert_eq!(std::fs::read_to_string(&log).unwrap(), "npx -y @x/agent --flag\ncopy @x/agent@1.0.0 --flag\ncopy @x/agent@1.1.0 --flag\n");
    assert!(!home.join("1.0.0").exists(), "one no grove runs goes");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn agents_start_sessions_from_the_command_line() {
    use serde_json::{json, Value};
    let dir = repo_named("grove-acp-cli-test");
    let common = dir.join(".git");
    let fake = common.join("fake-acp");
    std::fs::create_dir_all(&fake).unwrap();
    std::fs::create_dir_all(common.join("grove")).unwrap();
    std::fs::write(common.join("grove/interiors.toml"), format!(
        "[agent.fake]\nacp = \"env GROVE_FAKE_ACP={} {} --exact fake_acp_agent -q --test-threads=1\"\n", fake.display(), std::env::current_exe().unwrap().display()
    )).unwrap();
    let (ok, a) = grove(&dir, &[], &["branch", "a", "--json"]);
    assert!(ok, "{a}");
    let a = id_of(&a);
    let wt = common.join("grove/worktrees").join(&a);
    let meta = |id: &str| std::fs::read_to_string(common.join(format!("grove/ideas/{id}.toml"))).unwrap();

    // Its flags, and it needs grove running.
    let (ok, out) = grove(&wt, &[], &["acp", "--run", "x"]);
    assert!(!ok && out.contains("grove acp takes no --run"), "{out}");
    let (ok, out) = grove(&wt, &[], &["acp", "hello"]);
    assert!(!ok && out.contains("grove acp takes no arguments, not 1"), "{out}");
    let (ok, out) = grove(&wt, &[], &["acp", "--agent="]);
    assert!(!ok && out.contains("--agent needs an agent's name"), "{out}");
    let (ok, out) = grove(&wt, &[], &["acp", "--agent", "fake"]);
    assert!(!ok && out.contains("grove acp starts its sessions in grove, so it needs grove running: no $GROVE_URL"), "{out}");

    // The agents' token, from one of grove's terminals.
    let (_server, port, token) = serve(&dir, &[]);
    let envs = dir.join("env.txt");
    type_in_terminal(port, &token, &a, &format!("env | grep ^GROVE_ | sort > {}", envs.display()));
    let text = read_soon(&envs);
    let var = |k: &str| text.lines().find_map(|l| l.strip_prefix(&format!("{k}="))).unwrap_or_else(|| panic!("no {k} in {text}")).to_string();
    let (url, agent) = (var("GROVE_URL"), var("GROVE_TOKEN"));
    let env = [("GROVE_URL", url.as_str()), ("GROVE_TOKEN", agent.as_str())];

    // grove acp starts a session in the idea here, keeps it in its sections,
    // and sends it the prompt, whose turn goes on the session's stream.
    let (_, v0) = call(port, "GET", "/api/ideas/wait", "", "");
    let v0: i64 = v0.split("\"v\":").nth(1).unwrap().chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().unwrap();
    let (ok, out) = grove(&wt, &env, &["acp", "--agent", "fake", "--prompt", "hello there", "--json"]);
    assert!(ok, "{out}");
    let said_json: Value = serde_json::from_str(out.trim()).unwrap_or_else(|e| panic!("{e}: {out}"));
    let sid = said_json["session"].as_str().unwrap().to_string();
    assert!(!sid.is_empty(), "{out}");
    assert_eq!(said_json["message"], format!("grove started a fake session in idea {a}: {sid}, and sent it the prompt"));
    assert_eq!(std::fs::read_to_string(fake.join(format!("{sid}.cwd"))).unwrap(), wt.display().to_string());
    assert!(meta(&a).contains(&format!("interior = \"fake\"\nexpanded = true\nterm = 0\nsession = \"{sid}\"\n")), "{}", meta(&a));
    let (_, v1) = call(port, "GET", &format!("/api/ideas/wait?v={v0}"), "", "");
    assert!(!v1.contains(&format!("\"v\":{v0},")), "a change is counted: {v1}");
    let ev = acp_until(port, &token, &a, &sid, &mut 0, turn_end);
    assert_eq!(ev[0]["dir"], "out");
    assert_eq!(ev[0]["msg"]["method"], "session/prompt");
    assert_eq!(said(&ev), "hi: hello there");

    // Without a prompt, just the session: another section, on the same
    // process. A section of the agent's with no session yet takes it.
    call(port, "POST", "/api/ideas/layout", &token, &json!({"id": a, "sections": [{"interior": "fake", "session": sid}, {"interior": "fake", "expanded": false}]}).to_string());
    let (ok, out) = grove(&wt, &env, &["acp", "--idea", &a, "--agent", "fake"]);
    assert!(ok && out.starts_with(&format!("grove started a fake session in idea {a}: ")) && !out.contains("prompt"), "{out}");
    let sid2 = out.trim().rsplit(' ').next().unwrap().to_string();
    assert_ne!(sid2, sid);
    assert!(meta(&a).contains(&format!("session = \"{sid}\"\n\n[[sections]]\ninterior = \"fake\"\nexpanded = true\nterm = 0\nsession = \"{sid2}\"\n")), "{}", meta(&a));
    assert_eq!(std::fs::read_dir(&fake).unwrap().flatten().filter(|e| e.file_name().to_str().unwrap_or("").starts_with("pid-")).count(), 1);

    // An unknown agent, or an interior that isn't one, is turned away.
    let (ok, out) = grove(&wt, &env, &["acp", "--agent", "nope"]);
    assert!(!ok && out.contains("no nope session was started: grove turned it away: no agent named nope"), "{out}");
    let (ok, out) = grove(&wt, &env, &["acp", "--agent", "terminal"]);
    assert!(!ok && out.contains("terminal isn't an agent"), "{out}");

    // The route takes the agents' token only.
    assert_eq!(call(port, "POST", "/api/agent/acp", &token, &json!({"idea": a, "agent": "fake"}).to_string()).0, 403);

    // grove branch --acp (implied by --prompt) starts one in the new idea.
    let (ok, out) = grove(&wt, &env, &["branch", "b", "--agent", "fake", "--prompt", "hello b"]);
    assert!(ok && out.contains(" (b) from "), "{out}");
    let b = out["branched idea ".len()..].split(' ').next().unwrap().to_string();
    let last = out.trim().lines().last().unwrap();
    assert!(last.starts_with("grove started a fake session in it: ") && last.ends_with(", and sent it the prompt"), "{out}");
    let sid3 = last["grove started a fake session in it: ".len()..].split(',').next().unwrap().to_string();
    assert!(meta(&b).contains(&format!("interior = \"fake\"\nexpanded = true\nterm = 0\nsession = \"{sid3}\"\n")), "{}", meta(&b));
    // Only that one, though its parent has two of the agent's sections.
    assert_eq!((meta(&a).matches("[[sections]]").count(), meta(&b).matches("[[sections]]").count()), (2, 1), "{}", meta(&b));
    let ev = acp_until(port, &token, &b, &sid3, &mut 0, turn_end);
    assert_eq!(said(&ev), "hi: hello b");
    // A session that can't start doesn't undo the idea: it says why.
    let (ok, out) = grove(&wt, &env, &["branch", "c", "--acp", "--agent", "nope"]);
    assert!(ok && out.trim_end().ends_with("no nope session was started in it: grove turned it away: no agent named nope"), "{out}");

    drop(_server);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Whether a process is gone, within 2 s.
#[cfg(unix)]
fn gone_soon(pid: i32) -> bool {
    for _ in 0..40 {
        if unsafe { libc::kill(pid, 0) } != 0 {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    false
}

#[cfg(unix)]
#[test]
fn agents_die_with_grove() {
    use serde_json::json;
    use std::os::unix::process::ExitStatusExt;
    // An agent that ignores SIGTERM, SIGINT and SIGHUP, has a process of its
    // own, and no longer reads its stdin: grove told to stop (Ctrl+C's
    // SIGINT, or SIGTERM) still exits at once, of that signal, and takes the
    // agent and its process with it.
    for sig in [libc::SIGINT, libc::SIGTERM] {
        let dir = repo_named(&format!("grove-acp-exit-test-{sig}"));
        let common = dir.join(".git");
        let fake = common.join("fake-acp");
        std::fs::create_dir_all(&fake).unwrap();
        std::fs::create_dir_all(common.join("grove")).unwrap();
        std::fs::write(common.join("grove/interiors.toml"), format!(
            "[agent.fake]\nacp = \"env GROVE_FAKE_ACP={} {} --exact fake_acp_agent -q --test-threads=1\"\n", fake.display(), std::env::current_exe().unwrap().display()
        )).unwrap();
        let (mut server, port, token) = serve(&dir, &[]);
        let (_, open) = call(port, "POST", "/api/acp/open", &token, &json!({"idea": "", "agent": "fake", "session": ""}).to_string());
        let open: serde_json::Value = serde_json::from_str(&open).unwrap();
        let sid = open["session"].as_str().unwrap_or_else(|| panic!("{open}")).to_string();
        call(port, "POST", "/api/acp/prompt", &token, &json!({"idea": "", "agent": "fake", "session": sid, "text": "hang"}).to_string());
        let sleeper: i32 = read_soon(&fake.join("hung")).trim().parse().unwrap();
        let agent: i32 = std::fs::read_dir(&fake).unwrap().flatten().find_map(|e| e.file_name().to_str()?.strip_prefix("pid-")?.parse().ok()).unwrap();

        let sent = std::time::Instant::now();
        unsafe { libc::kill(server.0.id() as i32, sig) };
        let mut status = None;
        while sent.elapsed() < std::time::Duration::from_secs(2) {
            if let Some(s) = server.0.try_wait().unwrap() {
                status = Some(s);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let status = status.unwrap_or_else(|| panic!("grove still running 2 s after signal {sig}"));
        assert_eq!(status.signal(), Some(sig), "grove dies of the signal, as without the handler");
        assert!(gone_soon(agent), "the agent {agent} is killed with grove (signal {sig})");
        assert!(gone_soon(sleeper), "and what it started, {sleeper} (signal {sig})");
        drop(server);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(unix)]
#[test]
fn a_running_turn_holds_the_rebase() {
    use serde_json::json;
    let dir = repo_named("grove-turns-test");
    let common = dir.join(".git");
    fake_agents(&common, &["fake", "second", "shared"]);
    let manifest = common.join("grove/interiors.toml");
    let text = std::fs::read_to_string(&manifest).unwrap();
    std::fs::write(&manifest, text.replace("[agent.shared]\n", "[agent.shared]\nshared = true\n")).unwrap();
    let wt = |id: &str| common.join("grove/worktrees").join(id);
    let make = |name: &str| -> String {
        let (ok, out) = grove(&dir, &[], &["branch", name, "--no-terminal"]);
        assert!(ok, "{out}");
        let id = out["branched idea ".len()..].split(' ').next().unwrap().to_string();
        std::fs::write(wt(&id).join(format!("idea-{name}.txt")), name).unwrap();
        git(&wt(&id), &["add", "."]);
        git(&wt(&id), &["commit", "-qm", name]);
        id
    };
    // M, to be merged into HEAD, so the others fall behind. Each of them has
    // a turn running: T beside a terminal at its prompt; P waiting for an
    // answer to a permission request; S beside a second agent, whose turn
    // has ended since; X, whose agent will die; and Q, R and U on one process
    // they share, U's turn there ended.
    let m = make("M");
    let (t, p, s, x) = (make("T"), make("P"), make("S"), make("X"));
    let (q, r, u) = (make("Q"), make("R"), make("U"));
    // V, a viewed pull request, with a turn running in its worktree.
    git(&dir, &["branch", "-q", "viewed", "main"]);
    git(&dir, &["worktree", "add", "-q", wt("pr@7").to_str().unwrap(), "viewed"]);
    std::fs::write(wt("pr@7").join("v.txt"), "v\n").unwrap();
    git(&wt("pr@7"), &["add", "."]);
    git(&wt("pr@7"), &["commit", "-qm", "v"]);
    std::fs::create_dir_all(common.join("grove/prs")).unwrap();
    std::fs::write(common.join("grove/prs/7.toml"), "number = 7\nname = \"V\"\nhead = \"viewed\"\nbase = \"main\"\nbranch = \"viewed\"\n").unwrap();
    let (_server, port, token) = serve(&dir, &[]);
    let post = |path: &str, body| post_json(port, &token, path, body);
    let start = |id: &str, agent: &str, text: &str| {
        let sid = acp_open(port, &token, id, agent);
        acp_prompt(port, &token, id, agent, &sid, text);
        sid
    };
    type_in_terminal(port, &token, &t, "echo ready > ../../ready.txt");
    read_soon(&common.join("grove/ready.txt"));
    soon("T's terminal is at its prompt", &|| !call(port, "GET", "/api/term/list", &token, "").1.contains(r#""idle":[]"#));
    let ts = start(&t, "fake", "wait");
    assert_eq!(status_soon(port, &t, "working").0, "working");
    let ps = start(&p, "fake", "ask");
    let ev = acp_until(port, &token, &p, &ps, &mut 0, |e| e["msg"]["method"] == "session/request_permission");
    let ask = ev.last().unwrap()["msg"]["id"].to_string();
    assert_eq!(status_soon(port, &p, "attention").0, "attention");
    let ss = start(&s, "fake", "wait");
    assert_eq!(status_soon(port, &s, "working").0, "working");
    start(&s, "second", "hello");
    assert_eq!(status_soon(port, &s, "done").0, "done");
    let xs = start(&x, "fake", "wait");
    assert_eq!(status_soon(port, &x, "working").0, "working");
    let qs = start(&q, "shared", "hold");
    let rs = start(&r, "shared", "hold");
    start(&u, "shared", "hello");
    for (id, want) in [(&q, "working"), (&r, "working"), (&u, "done")] {
        assert_eq!(status_soon(port, id, want).0, want);
    }
    assert_eq!(qs.rsplit('-').next(), rs.rsplit('-').next(), "one process");

    let vs = start("pr@7", "fake", "wait");
    assert_eq!(status_soon(port, "pr@7", "working").0, "working");
    let v_head = git(&dir, &["rev-parse", "viewed"]);

    // HEAD moves: none of them is rebased under its turn.
    let names = [("T", &t), ("P", &p), ("S", &s), ("X", &x), ("Q", &q), ("R", &r)];
    let head = |id: &str| git(&dir, &["rev-parse", &format!("idea/{id}")]);
    let before: Vec<String> = names.iter().map(|(_, id)| head(id)).collect();
    let merged = post("/api/ideas/merge", json!({"id": m}));
    assert_eq!(merged["ok"], true, "{merged}");
    let held = ("waiting".to_string(), "waiting for the agent to finish".to_string(), false);
    let stands: Vec<_> = names.iter().map(|(n, id)| (*n, follow_in(port, n), wt(id).join("idea-M.txt").exists())).collect();
    assert_eq!(stands, names.iter().map(|(n, _)| (*n, held.clone(), false)).collect::<Vec<_>>());
    assert_eq!(names.iter().map(|(_, id)| head(id)).collect::<Vec<_>>(), before);

    assert_eq!((follow_in(port, "V"), git(&dir, &["rev-parse", "viewed"])), (held.clone(), v_head));

    // U follows at once: the turns on its agent's process are the others'.
    assert_eq!(follow_in(port, "U"), (String::new(), String::new(), false));
    assert!(wt(&u).join("idea-M.txt").exists());

    // Each turn's end moves the queue by itself, with no refresh: stopped,
    // answered, or its agent killed. The others stay held meanwhile.
    let freed = |n: &str, id: &str| {
        soon(&format!("{n} is rebased"), &|| follow_in(port, n) == (String::new(), String::new(), false));
        assert!(wt(id).join("idea-M.txt").exists() && wt(id).join(format!("idea-{n}.txt")).exists(), "{n}");
    };
    post("/api/acp/cancel", json!({"idea": t, "agent": "fake", "session": ts}));
    freed("T", &t);
    post("/api/acp/cancel", json!({"idea": "pr@7", "agent": "fake", "session": vs}));
    soon("V is rebased", &|| follow_in(port, "V") == (String::new(), String::new(), false));
    assert!(wt("pr@7").join("idea-M.txt").exists() && wt("pr@7").join("v.txt").exists());
    assert_eq!(follow_in(port, "P"), held);
    post("/api/acp/permission", json!({"idea": p, "agent": "fake", "session": ps, "id": ask, "option": "allow"}));
    freed("P", &p);
    assert_eq!(follow_in(port, "S"), held);
    post("/api/acp/cancel", json!({"idea": s, "agent": "fake", "session": ss}));
    freed("S", &s);
    assert_eq!(follow_in(port, "X"), held);
    unsafe { libc::kill(xs.rsplit('-').next().unwrap().parse().unwrap(), libc::SIGKILL) };
    freed("X", &x);
    assert_eq!(status_soon(port, &x, "attention").1, "the agent exited mid-turn");
    // On the shared process, one idea's turn ending frees it alone; the
    // process dying frees the other.
    assert_eq!(follow_in(port, "Q"), held);
    post("/api/acp/cancel", json!({"idea": q, "agent": "shared", "session": qs}));
    freed("Q", &q);
    assert_eq!(follow_in(port, "R"), held);
    unsafe { libc::kill(rs.rsplit('-').next().unwrap().parse().unwrap(), libc::SIGKILL) };
    freed("R", &r);

    drop(_server);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn following_head_rebases_outwards() {
    let dir = repo_named("grove-follow-test");
    let common = dir.join(".git");
    let wt = |id: &str| common.join("grove/worktrees").join(id);
    let pid = std::process::id();
    // HEAD tracks origin/main, which another clone pushes to.
    let origin = std::env::temp_dir().join(format!("grove-follow-origin-{pid}.git"));
    let other = std::env::temp_dir().join(format!("grove-follow-other-{pid}"));
    let _ = std::fs::remove_dir_all(&origin);
    let _ = std::fs::remove_dir_all(&other);
    git(&dir, &["init", "-q", "--bare", origin.to_str().unwrap()]);
    git(&dir, &["remote", "add", "origin", origin.to_str().unwrap()]);
    git(&dir, &["push", "-q", "-u", "origin", "main"]);
    git(&dir, &["clone", "-q", origin.to_str().unwrap(), other.to_str().unwrap()]);
    let push = |file: &str, text: &str| {
        std::fs::write(other.join(file), text).unwrap();
        git(&other, &["add", "."]);
        git(&other, &["commit", "-qm", file]);
        git(&other, &["push", "-q", "origin", "main"]);
    };
    let commit = |id: &str, file: &str, text: &str| {
        std::fs::write(wt(id).join(file), text).unwrap();
        git(&wt(id), &["add", "."]);
        git(&wt(id), &["commit", "-qm", file]);
    };
    let make = |name: &str, from: Option<&str>, file: &str, text: &str| -> String {
        let mut args = vec!["branch", name];
        if let Some(f) = from { args.extend(["--from", f]); }
        let (ok, out) = grove(&dir, &[], &args);
        assert!(ok, "{out}");
        let id = out["branched idea ".len()..].split(' ').next().unwrap().to_string();
        commit(&id, file, text);
        id
    };
    // A, and B on it; C, which changes a.txt as upstream will, and K on C;
    // W, which will have changes not committed; G, whose agent is working.
    let a = make("A", None, "idea-a.txt", "a\n");
    let b = make("B", Some(&a), "idea-b.txt", "b\n");
    let c = make("C", None, "a.txt", "c\n");
    let k = make("K", Some(&c), "idea-k.txt", "k\n");
    let w = make("W", None, "idea-w.txt", "w\n");
    let g = make("G", None, "idea-g.txt", "g\n");
    // Two viewed pull requests on HEAD (their metadata written as viewing
    // them would): P7, which changes a.txt as upstream will, and P8, which
    // doesn't.
    for (n, branch, file) in [(7, "feature", "a.txt"), (8, "other", "other.txt")] {
        git(&dir, &["checkout", "-q", "-b", branch]);
        std::fs::write(dir.join(file), format!("{branch}\n")).unwrap();
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "-qm", branch]);
        git(&dir, &["checkout", "-q", "main"]);
        std::fs::create_dir_all(common.join("grove/prs")).unwrap();
        std::fs::write(common.join(format!("grove/prs/{n}.toml")), format!("number = {n}\nname = \"P{n}\"\ntitle = \"P{n}\"\nhead = \"{branch}\"\nbase = \"main\"\nbranch = \"{branch}\"\nstate = \"OPEN\"\n")).unwrap();
    }
    let pr_heads = (head_of(&dir, "feature"), head_of(&dir, "other"));
    fake_agents(&common, &["fake"]);
    let (_server, port, token) = serve(&dir, &[("PATH", Path::new("/usr/bin:/bin"))]);
    let refresh = || {
        let (status, body) = call(port, "POST", "/api/prs/refresh", &token, "{}");
        assert_eq!(status, 200, "{body}");
    };
    let none = || (String::new(), String::new(), false);
    let head = |r: &str| git(&dir, &["rev-parse", r]);
    // The first refresh rebuilds the queue: everything is up to date.
    refresh();
    for name in ["A", "B", "C", "K", "W", "G", "P7", "P8"] {
        assert_eq!(follow_in(port, name), none(), "{name}");
    }

    let envs = dir.join(".git/env.txt");
    type_in_terminal(port, &token, "", &format!("env | grep ^GROVE_ | sort > {}", envs.display()));
    let text = read_soon(&envs);
    let var = |k: &str| text.lines().find_map(|l| l.strip_prefix(&format!("{k}="))).unwrap_or_else(|| panic!("no {k} in {text}")).to_string();
    let (url, agent) = (var("GROVE_URL"), var("GROVE_TOKEN"));
    let env = [("GROVE_URL", url.as_str()), ("GROVE_TOKEN", agent.as_str())];
    let sid = acp_open(port, &token, &g, "fake");
    acp_prompt(port, &token, &g, "fake", &sid, "wait");
    assert_eq!(status_soon(port, &g, "working").0, "working");
    std::fs::write(wt(&w).join("wip.txt"), "not yet\n").unwrap();
    let (b_head, c_head, w_head, g_head) = (head(&format!("idea/{b}")), head(&format!("idea/{c}")), head(&format!("idea/{w}")), head(&format!("idea/{g}")));

    // Upstream moves: HEAD fast-forwards, and the queue runs outwards: A,
    // then B on A's new head. C conflicts, so it and K stay as they are; W
    // and G aren't idle, so they wait, untouched.
    push("a.txt", "upstream\n");
    push("up.txt", "up\n");
    refresh();
    assert_eq!(head("HEAD"), head("origin/main"));
    assert!(dir.join("up.txt").exists());
    for (name, id) in [("A", &a), ("B", &b)] {
        assert_eq!(follow_in(port, name), none(), "{name}");
        assert_eq!(idea_in(port, name).1, false, "{name}");
        assert!(wt(id).join("up.txt").exists(), "{name}");
        assert_eq!(git(&wt(id), &["status", "--porcelain"]), "");
    }
    assert_eq!(git(&dir, &["merge-base", &format!("idea/{a}"), &format!("idea/{b}")]), head(&format!("idea/{a}")));
    assert_ne!(head(&format!("idea/{b}")), b_head);
    assert_eq!(follow_in(port, "C"), ("conflict".into(), "conflicts in: a.txt".into(), false));
    assert_eq!(head(&format!("idea/{c}")), c_head);
    assert_eq!(git(&wt(&c), &["status", "--porcelain"]), "");
    assert_eq!(follow_in(port, "K"), none());
    assert_eq!(follow_in(port, "W"), ("waiting".into(), "waiting for uncommitted changes".into(), false));
    assert_eq!(head(&format!("idea/{w}")), w_head);
    assert_eq!(std::fs::read_to_string(wt(&w).join("wip.txt")).unwrap(), "not yet\n");
    assert_eq!(follow_in(port, "G"), ("waiting".into(), "waiting for the agent to finish".into(), false));
    assert_eq!(head(&format!("idea/{g}")), g_head);
    // The pull requests follow as the ideas do: P7 conflicts, so it stays;
    // P8 is rebased, here.
    assert_eq!(follow_in(port, "P7"), ("conflict".into(), "conflicts in: a.txt".into(), false));
    assert_eq!(follow_in(port, "P8"), none());
    assert_eq!(head("feature"), pr_heads.0);
    assert_ne!(head("other"), pr_heads.1);
    assert_eq!(git(&dir, &["log", "--format=%s", "main..other"]), "other");
    // As the command line lists it, and in --json.
    let (ok, list) = grove(&dir, &env, &["list"]);
    assert!(ok && list.contains("C  [conflict: conflicts in: a.txt]") && list.contains("W  [waiting for uncommitted changes]"), "{list}");
    assert!(list.contains("(feature → main)  [conflict: conflicts in: a.txt]") && list.contains("(other → main)\n"), "{list}");
    let (ok, json) = grove(&dir, &env, &["list", "--json"]);
    assert!(ok && json.contains(r#""follow":{"seen":false,"state":"conflict","why":"conflicts in: a.txt"}"#), "{json}");
    // Merging C is refused before anything is tried, naming the conflict.
    let (_, merged) = call(port, "POST", "/api/ideas/merge", &token, &format!(r#"{{"id": "{c}"}}"#));
    assert!(merged.contains("C conflicts with main's head (conflicts in: a.txt)"), "{merged}");

    // G's agent finishing frees it; W is found clean on the next refresh.
    post_json(port, &token, "/api/acp/cancel", serde_json::json!({"idea": g, "agent": "fake", "session": sid}));
    soon("G is freed", &|| follow_in(port, "G") == none());
    assert!(wt(&g).join("up.txt").exists());
    std::fs::remove_file(wt(&w).join("wip.txt")).unwrap();
    refresh();
    assert_eq!(follow_in(port, "W"), none());
    assert!(wt(&w).join("up.txt").exists());
    // C's conflict isn't tried again while neither side moves.
    let reflog = git(&wt(&c), &["reflog", "--format=%H"]);
    refresh();
    assert_eq!(follow_in(port, "C").0, "conflict");
    assert_eq!(git(&wt(&c), &["reflog", "--format=%H"]), reflog);

    // Resolved by hand, C's children are queued: K follows it.
    let (ok, out) = grove(&wt(&c), &env, &["rebase"]);
    assert!(!ok && out.contains("the rebase stopped on a conflict"), "{out}");
    assert_eq!(follow_in(port, "C").0, "conflict");
    std::fs::write(wt(&c).join("a.txt"), "upstream and c\n").unwrap();
    git(&wt(&c), &["add", "a.txt"]);
    let (ok, out) = grove(&wt(&c), &env, &["rebase", "--continue"]);
    assert!(ok, "{out}");
    assert_eq!(follow_in(port, "C"), none());
    assert_eq!(follow_in(port, "K"), none());
    assert_eq!(std::fs::read_to_string(wt(&k).join("a.txt")).unwrap(), "upstream and c\n");
    assert!(wt(&k).join("idea-k.txt").exists());

    // HEAD diverged from its upstream: it stays, and nothing below it moves.
    std::fs::write(dir.join("local.txt"), "local\n").unwrap();
    git(&dir, &["add", "local.txt"]);
    git(&dir, &["commit", "-qm", "local"]);
    push("up2.txt", "up2\n");
    let a_head = head(&format!("idea/{a}"));
    refresh();
    assert_eq!(follow_in(port, "main"), ("conflict".into(), "HEAD has diverged from origin/main".into(), false));
    assert_eq!(head(&format!("idea/{a}")), a_head);
    assert!(!dir.join("up2.txt").exists());
    // Changes in the way of its fast-forward: it waits for them.
    git(&dir, &["reset", "-q", "--hard", "origin/main"]);
    push("up.txt", "up again\n");
    std::fs::write(dir.join("up.txt"), "mine\n").unwrap();
    refresh();
    assert_eq!(follow_in(port, "main"), ("waiting".into(), "waiting for uncommitted changes in the way of origin/main".into(), false));
    assert_ne!(head("HEAD"), head("origin/main"));
    git(&dir, &["checkout", "-q", "up.txt"]);
    refresh();
    assert_eq!(follow_in(port, "main"), none());
    assert_eq!(head("HEAD"), head("origin/main"));
    assert_eq!(std::fs::read_to_string(wt(&a).join("up.txt")).unwrap(), "up again\n");

    drop(_server);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&origin);
    let _ = std::fs::remove_dir_all(&other);
}

#[test]
fn older_git_rebases_in_the_worktree() {
    let dir = repo_named("grove-oldgit-test");
    let common = dir.join(".git");
    let wt = |id: &str| common.join("grove/worktrees").join(id);
    // A git without replay or merge-tree --write-tree, as before 2.44; every
    // call logged.
    let bin = std::env::temp_dir().join(format!("grove-oldgit-bin-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&bin);
    std::fs::create_dir_all(&bin).unwrap();
    let log = bin.join("log");
    std::fs::write(bin.join("git"), format!(r#"#!/bin/sh
echo "$1" >> {}
case "$1" in replay|merge-tree) echo "git: '$1' is not a git command. See 'git --help'." >&2; exit 1;; esac
exec /usr/bin/git "$@"
"#, log.display())).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(bin.join("git"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let make = |name: &str, file: &str, text: &str| -> String {
        let (ok, out) = grove(&dir, &[], &["branch", name]);
        assert!(ok, "{out}");
        let id = out["branched idea ".len()..].split(' ').next().unwrap().to_string();
        std::fs::write(wt(&id).join(file), text).unwrap();
        git(&wt(&id), &["add", "."]);
        git(&wt(&id), &["commit", "-qm", name]);
        id
    };
    // M, merged into HEAD; A, clean on top of it; C, which conflicts with it;
    // G, whose agent's turn is running.
    let m = make("M", "a.txt", "m\n");
    let a = make("A", "idea-a.txt", "a\n");
    let c = make("C", "a.txt", "c\n");
    let g = make("G", "idea-g.txt", "g\n");
    // V, a viewed pull request with no worktree yet, clean on top of it.
    git(&dir, &["checkout", "-qb", "viewed"]);
    std::fs::write(dir.join("v.txt"), "v\n").unwrap();
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-qm", "v"]);
    git(&dir, &["checkout", "-q", "main"]);
    std::fs::create_dir_all(common.join("grove/prs")).unwrap();
    std::fs::write(common.join("grove/prs/7.toml"), "number = 7\nname = \"V\"\nhead = \"viewed\"\nbase = \"main\"\nbranch = \"viewed\"\n").unwrap();
    let path = format!("{}:/usr/bin:/bin", bin.display());
    fake_agents(&common, &["fake"]);
    let (_server, port, token) = serve(&dir, &[("PATH", Path::new(&path))]);
    let sid = acp_open(port, &token, &g, "fake");
    acp_prompt(port, &token, &g, "fake", &sid, "wait");

    let (status, merged) = call(port, "POST", "/api/ideas/merge", &token, &format!(r#"{{"id": "{m}"}}"#));
    assert_eq!(status, 200, "{merged}");
    // C and G, in either order: ideas go by their ids.
    assert!(merged.contains("merged M into main; not rebased onto it, so flagged: ") && merged.contains("C (rebasing onto its parent conflicts)") && merged.contains("G (waiting for the agent to finish)"), "{merged}");
    let calls = std::fs::read_to_string(&log).unwrap();
    assert!(calls.contains("merge-tree\n") && calls.contains("rebase\n"), "{calls}");
    assert_eq!(follow_in(port, "A"), (String::new(), String::new(), false));
    assert_eq!(std::fs::read_to_string(wt(&a).join("a.txt")).unwrap(), "m\n");
    assert_eq!(follow_in(port, "V"), (String::new(), String::new(), false));
    assert_eq!(git(&dir, &["log", "--format=%s", "main..viewed"]), "v");
    assert_eq!(follow_in(port, "C"), ("conflict".into(), "rebasing onto its parent conflicts".into(), false));
    assert_eq!(git(&wt(&c), &["status", "--porcelain"]), "");
    assert_eq!(std::fs::read_to_string(wt(&c).join("a.txt")).unwrap(), "c\n");
    // G waits for its agent's turn, then follows.
    assert_eq!(std::fs::read_to_string(wt(&g).join("a.txt")).unwrap(), "a\n");
    post_json(port, &token, "/api/acp/cancel", serde_json::json!({"idea": g, "agent": "fake", "session": sid}));
    soon("G is freed", &|| follow_in(port, "G") == (String::new(), String::new(), false));
    assert_eq!(std::fs::read_to_string(wt(&g).join("a.txt")).unwrap(), "m\n");

    drop(_server);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&bin);
}

#[test]
fn the_first_run_checks_head_first() {
    let dir = repo_named("grove-firstrun-test");
    let common = dir.join(".git");
    let pid = std::process::id();
    let origin = std::env::temp_dir().join(format!("grove-firstrun-origin-{pid}.git"));
    let other = std::env::temp_dir().join(format!("grove-firstrun-other-{pid}"));
    let _ = std::fs::remove_dir_all(&origin);
    let _ = std::fs::remove_dir_all(&other);
    git(&dir, &["init", "-q", "--bare", origin.to_str().unwrap()]);
    git(&dir, &["remote", "add", "origin", origin.to_str().unwrap()]);
    git(&dir, &["push", "-q", "-u", "origin", "main"]);
    git(&dir, &["clone", "-q", origin.to_str().unwrap(), other.to_str().unwrap()]);
    // X, discarded; then upstream moves while grove isn't running.
    let (ok, out) = grove(&dir, &[], &["branch", "X"]);
    assert!(ok, "{out}");
    let x = out["branched idea ".len()..].split(' ').next().unwrap().to_string();
    let wx = common.join("grove/worktrees").join(&x);
    std::fs::write(wx.join("x.txt"), "x\n").unwrap();
    git(&wx, &["add", "."]);
    git(&wx, &["commit", "-qm", "x"]);
    assert!(grove(&dir, &[], &["discard", &x]).0);
    std::fs::write(other.join("up.txt"), "up\n").unwrap();
    git(&other, &["add", "."]);
    git(&other, &["commit", "-qm", "up"]);
    git(&other, &["push", "-q", "origin", "main"]);
    let (_server, port, token) = serve(&dir, &[("PATH", Path::new("/usr/bin:/bin"))]);

    // Restoring X is the queue's first run, before any refresh: HEAD is
    // fetched and fast-forwarded first, so X comes onto upstream's commit.
    let (status, body) = call(port, "POST", "/api/ideas/restore", &token, &format!(r#"{{"id": "{x}"}}"#));
    assert_eq!(status, 200, "{body}");
    assert_eq!(git(&dir, &["rev-parse", "HEAD"]), git(&dir, &["rev-parse", "origin/main"]));
    assert!(wx.join("up.txt").exists() && wx.join("x.txt").exists());
    assert_eq!(follow_in(port, "X"), (String::new(), String::new(), false));

    drop(_server);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&origin);
    let _ = std::fs::remove_dir_all(&other);
}

/// What one of grove's terminals gives an agent: $GROVE_URL and
/// $GROVE_TOKEN.
fn agent_env(dir: &Path, port: u16, token: &str) -> (String, String) {
    let envs = dir.join(".git/env.txt");
    let _ = std::fs::remove_file(&envs);
    type_in_terminal(port, token, "", &format!("env | grep ^GROVE_TOKEN= > {}", envs.display()));
    let text = read_soon(&envs);
    (format!("http://127.0.0.1:{port}"), text.trim()["GROVE_TOKEN=".len()..].to_string())
}

/// Runs a grove command, giving its exit code, stdout and stderr.
fn grove_code(dir: &Path, env: &[(&str, &str)], args: &[&str]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_grove"))
        .args(args)
        .current_dir(dir)
        .env_remove("GROVE_URL")
        .env_remove("GROVE_TOKEN")
        .env_remove("GROVE_REPO")
        .envs(env.iter().copied())
        .output()
        .unwrap();
    (out.status.code().unwrap(), String::from_utf8_lossy(&out.stdout).to_string(), String::from_utf8_lossy(&out.stderr).to_string())
}

#[test]
fn agents_work_is_collected_from_the_command_line() {
    use serde_json::{json, Value};
    let dir = repo_named("grove-collect-test");
    let fake = fake_agents(&dir.join(".git"), &["fake"]);
    let parse = |t: &str| -> Value { serde_json::from_str(t.trim()).unwrap_or_else(|e| panic!("{e}: {t}")) };

    // The command line, and no grove to ask.
    for (args, why) in [
        (&["wait"][..], "grove wait takes an idea's id, #<number> or HEAD"),
        (&["wait", "x", "--until", "later"], "--until is done, attention, any or turn, not later"),
        (&["wait", "x", "--timeout", "soon"], "--timeout is a time such as 90s, 10m or 1h30m, not soon"),
        (&["wait", "x", "--settle", "soon"], "--settle is a time such as 90s, 10m or 1h30m, not soon"),
        (&["wait", "x", "--all"], "grove wait takes no --all"),
    ] {
        let (code, out, e) = grove_code(&dir, &[], args);
        assert!(code == 5 && out.is_empty() && e.contains(why), "{args:?}: {code} {out} {e}");
    }
    let (code, _, e) = grove_code(&dir, &[], &["prompt", "x"]);
    assert!(code == 1 && e.contains("a node and the text to send"), "{e}");
    let (code, _, e) = grove_code(&dir, &[], &["wait", "x"]);
    assert!(code == 4 && e.contains("grove wait asks the running grove: no $GROVE_URL"), "{code} {e}");
    let (code, _, e) = grove_code(&dir, &[], &["chat", "x"]);
    assert!(code == 1 && e.contains("so it needs grove running"), "{e}");

    let (server, port, token) = serve(&dir, &[]);
    let (url, agent) = agent_env(&dir, port, &token);
    let env = [("GROVE_URL", url.as_str()), ("GROVE_TOKEN", agent.as_str())];
    let run = |args: &[&str]| grove_code(&dir, &env, args);
    let node = |id: &str, args: &[&str]| {
        let tree = parse(&run(args).1);
        if args[0] == "current" { tree } else { tree["ideas"].as_array().unwrap().iter().find(|i| i["id"] == id).unwrap().clone() }
    };

    // An idea with no agent has nothing to wait for.
    let quiet = id_of(&run(&["branch", "quiet", "--json"]).1);
    let (code, out, _) = run(&["wait", &quiet, "--json"]);
    assert_eq!((code, &parse(&out)["result"]), (5, &json!("error")), "{out}");
    assert!(out.contains("has no agent to wait for"), "{out}");
    assert!(run(&["chat", &quiet]).2.contains("it has no agent's session: grove acp starts one"));
    assert_eq!(run(&["wait", "nope"]).0, 2);

    // A working one: the status is the running grove's, also on the command
    // line, and a wait runs out of time. No token is needed.
    let a = id_of(&run(&["branch", "a", "--agent", "fake", "--prompt", "hold", "--json"]).1);
    assert_eq!(node(&a, &["list", "--json"])["agent"]["state"], "working");
    assert_eq!(node(&a, &["current", "--idea", &a, "--json"])["agent"]["state"], "working");
    assert!(run(&["list"]).1.contains("a  [agent working]"), "{}", run(&["list"]).1);
    assert!(run(&["current", "--idea", &a]).1.contains("\nagent:     working"));
    let (code, out, _) = grove_code(&dir, &env[..1], &["wait", &a, "--timeout", "1"]);
    assert_eq!((code, out.trim()), (3, format!("timed out waiting for {a} (a): its agent's last status is working").as_str()));
    let sid = parse(&run(&["chat", &a, "--json"]).1)["session"].as_str().unwrap().to_string();
    assert_eq!(run(&["chat", &a]).1.trim(), "[still working]");

    // One that ends while it's waited for.
    let waiting = |args: &[&str]| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_grove"));
        c.args(args).current_dir(&dir).env("GROVE_URL", &url).env_remove("GROVE_TOKEN").env_remove("GROVE_REPO");
        c.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn().unwrap()
    };
    let ended = |c: std::process::Child| {
        let o = c.wait_with_output().unwrap();
        (o.status.code().unwrap(), String::from_utf8_lossy(&o.stdout).trim().to_string())
    };
    let w = waiting(&["wait", &a, "--timeout", "30"]);
    std::thread::sleep(std::time::Duration::from_millis(500));
    post_json(port, &token, "/api/acp/cancel", json!({"idea": a, "agent": "fake", "session": sid}));
    assert_eq!(ended(w), (0, format!("done: {a} (a): cancelled")));
    // Waiting marks nothing seen; a stopped one answers at once, but not with
    // --next.
    assert_eq!(node(&a, &["list", "--json"])["agent"]["seen"], false);
    assert_eq!(run(&["wait", &a, "--until", "done"]).0, 0);
    assert_eq!(run(&["wait", &a, "--next", "--timeout", "1"]).0, 3);

    // A prompt in its session: whoever waits right after sees that turn's
    // end, never the last one's.
    for i in 0..5 {
        let text = format!("hello {i}");
        let (code, out, e) = run(&["prompt", &a, &text]);
        assert_eq!((code, out.trim()), (0, format!("sent it to session {sid} in {a}").as_str()), "{e}");
        assert_eq!(run(&["wait", &a, "--timeout", "20"]).0, 0);
        assert_eq!(run(&["chat", &a]).1.trim(), format!("hi: {text}"));
    }

    // One that stops for a permission: attention, and what it asks.
    assert_eq!(run(&["prompt", &a, "ask"]).0, 0);
    let (code, out, _) = run(&["wait", &a, "--timeout", "20", "--json"]);
    let said = parse(&out);
    assert_eq!((code, &said["result"], &said["message"]), (1, &json!("attention"), &json!("wants to: edit a.txt")));
    assert_eq!(run(&["wait", &a, "--until", "done", "--timeout", "1"]).0, 3);
    let chat = parse(&run(&["chat", &a, "--json"]).1);
    assert_eq!((&chat["state"], &chat["asking"]), (&json!("asking"), &json!("edit a.txt")));
    assert!(run(&["chat", &a]).1.contains("[waiting for permission to: edit a.txt; a person answers it in grove]"));
    let w = waiting(&["wait", &a, "--next", "--until", "done", "--timeout", "30"]);
    std::thread::sleep(std::time::Duration::from_millis(500));
    let mut from = 0;
    let asks = |e: &Value| e["msg"]["method"] == "session/request_permission";
    let ev = acp_until(port, &token, &a, &sid, &mut from, asks);
    let id = ev.last().unwrap()["msg"]["id"].to_string();
    post_json(port, &token, "/api/acp/permission", json!({"idea": a, "agent": "fake", "session": sid, "id": id, "option": "allow"}));
    assert_eq!(ended(w), (0, format!("done: {a} (a)")));
    let all = run(&["chat", &a, "--all"]).1;
    assert!(all.starts_with("> hold\n\n[cancelled]\n\n> hello 0\n\nhi: hello 0\n\n> hello 1\n\n") && all.trim_end().ends_with("> ask\n\nselected allow"), "{all}");

    // The one used last is the one meant, unless a session is named.
    let sid2 = parse(&run(&["acp", "--idea", &a, "--agent", "fake", "--prompt", "hello two", "--json"]).1)["session"].as_str().unwrap().to_string();
    assert_eq!(run(&["wait", &a, "--timeout", "20"]).0, 0);
    assert_eq!(run(&["chat", &a]).1.trim(), "hi: hello two");
    assert_eq!(run(&["chat", &a, "--session", &sid]).1.trim(), "selected allow");
    assert_eq!(run(&["prompt", &a, "--session", &sid, "hello one"]).0, 0);
    assert_eq!(run(&["wait", &a, "--timeout", "20"]).0, 0);
    assert_eq!(run(&["chat", &a]).1.trim(), "hi: hello one");
    assert!(run(&["chat", &quiet, "--session", &sid]).2.contains(&format!("it has no session {sid}")));
    // The routes take the agents' token only.
    for path in ["/api/agent/prompt", "/api/agent/chat"] {
        assert_eq!(call(port, "POST", path, &token, &json!({"idea": a, "prompt": "x"}).to_string()).0, 403);
    }

    // Discarded while it's waited for: gone.
    let b = id_of(&run(&["branch", "b", "--agent", "fake", "--prompt", "hold", "--json"]).1);
    let w = waiting(&["wait", &b, "--timeout", "30"]);
    std::thread::sleep(std::time::Duration::from_millis(500));
    post_json(port, &token, "/api/ideas/discard", json!({"id": b}));
    assert_eq!(ended(w), (2, format!("gone: {b} (b): discarded")));

    // grove going while it's waited for: unreachable. Started again, it loads
    // the session to read or to prompt it.
    assert_eq!(run(&["prompt", &a, "--session", &sid2, "hold"]).0, 0);
    let w = waiting(&["wait", &a, "--timeout", "30"]);
    std::thread::sleep(std::time::Duration::from_millis(500));
    drop(server);
    assert_eq!(ended(w).0, 4);
    let (_server, port, token) = serve(&dir, &[]);
    let (url, agent) = agent_env(&dir, port, &token);
    let env = [("GROVE_URL", url.as_str()), ("GROVE_TOKEN", agent.as_str())];
    assert_eq!(grove_code(&dir, &env, &["wait", &a]).0, 5, "no status since grove started");
    assert_eq!(grove_code(&dir, &env, &["chat", &a, "--session", &sid]).1.trim(), "hi: hello one");
    assert_eq!(grove_code(&dir, &env, &["prompt", &a, "--session", &sid, "hello back"]).0, 0);
    assert_eq!(grove_code(&dir, &env, &["wait", &a, "--timeout", "20"]).0, 0);
    assert_eq!(grove_code(&dir, &env, &["chat", &a]).1.trim(), "hi: hello back");

    drop(_server);
    assert!(fake.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

// An agent whose idea becomes a pull request while it works: its status and
// its chat go on under the pull request, and whoever waits for it does too.
#[test]
fn an_agent_goes_with_its_idea_into_a_pull_request() {
    let p = Prs::new("grove-collect-pr-test");
    fake_agents(&p.dir.join(".git"), &["fake"]);
    let (a, wt) = p.idea("cache", "");
    let (url, agent) = agent_env(&p.dir, p.port, &p.token);
    let env = [("GROVE_URL", url.as_str()), ("GROVE_TOKEN", agent.as_str()), ("PATH", p.path.as_str()), ("FAKE_GH", p.gh.to_str().unwrap())];
    let run = |args: &[&str]| grove_code(&wt, &env, args);
    let sid: serde_json::Value = serde_json::from_str(&run(&["acp", "--agent", "fake", "--prompt", "hold", "--json"]).1).unwrap();
    let sid = sid["session"].as_str().unwrap().to_string();
    let w = Command::new(env!("CARGO_BIN_EXE_grove")).args(["wait", &a, "--timeout", "40"]).current_dir(&p.dir).env("GROVE_URL", &url).env_remove("GROVE_REPO")
        .stdout(std::process::Stdio::piped()).spawn().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    std::fs::write(p.gh.join("pr-create"), "https://github.com/o/r/pull/9\n").unwrap();
    p.open(&[(9, "cache", "main")]);
    let (code, out, e) = run(&["open-pr", "--title", "Cache"]);
    assert_eq!(code, 0, "{out}{e}");
    assert_eq!(p.node("pr@9")["agent"]["state"], "working");
    post_json(p.port, &p.token, "/api/acp/cancel", serde_json::json!({"idea": "pr@9", "agent": "fake", "session": sid}));
    let out = w.wait_with_output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    assert_eq!(out.status.code(), Some(0), "{text}");
    assert!(text.starts_with("done: #9 (") && text.ends_with("): cancelled"), "{text}");
    assert_eq!(run(&["prompt", "#9", "hello pr"]).0, 0);
    assert_eq!(run(&["wait", "#9", "--timeout", "20"]).0, 0);
    assert_eq!(run(&["chat", "#9"]).1.trim(), "hi: hello pr");
}

// The guide for agents: printed anywhere, with no grove and no repository.
// Every command and flag it names is in grove's usage.
#[test]
fn the_guide_for_agents_is_built_in() {
    let anywhere = std::env::temp_dir();
    let (ok, guide) = grove(&anywhere, &[], &["help", "agents"]);
    assert!(ok && guide.starts_with("# grove, for agents\n"), "{guide}");
    let help = grove(&anywhere, &[], &["help"]).1;
    assert!(help.contains("help [agents]"));
    for part in guide.split("\"$GROVE_BIN\"").skip(1) {
        let line = part.split(['\n', '`']).next().unwrap();
        for word in line.split_whitespace().filter(|w| *w != "<command>").take(1).chain(line.split_whitespace().filter(|w| w.starts_with("--"))) {
            assert!(help.contains(word.trim_end_matches(')')), "{word} in {line}");
        }
    }
    let (code, _, e) = grove_code(&anywhere, &[], &["help", "me"]);
    assert!(code == 1 && e.contains("no help on me, only on agents"), "{e}");
}

// An agent that says it takes additions to its system prompt is told it's in
// grove, in each session, new or loaded; one that doesn't say so isn't, and
// neither's prompts are touched.
#[test]
fn agents_that_take_a_system_prompt_are_told_where_they_are() {
    for takes in [true, false] {
        let dir = repo_named(&format!("grove-note-{takes}-test"));
        let fake = fake_agents(&dir.join(".git"), &["fake"]);
        if takes {
            std::fs::write(fake.join("system-prompt"), "").unwrap();
        }
        let params = |file: &str| -> serde_json::Value { serde_json::from_str(&std::fs::read_to_string(fake.join(file)).unwrap()).unwrap() };
        let told = |p: serde_json::Value| {
            if !takes {
                return assert!(p.get("systemPrompt").is_none(), "{p}");
            }
            assert_eq!((&p["systemPrompt"]["mode"], &p["systemPrompt"]["content"][0]["type"]), (&"append".into(), &"text".into()), "{p}");
            assert!(p["systemPrompt"]["content"][0]["text"].as_str().unwrap().contains("`\"$GROVE_BIN\" help agents`"), "{p}");
        };
        let (server, port, token) = serve(&dir, &[]);
        let (url, agent) = agent_env(&dir, port, &token);
        let env = [("GROVE_URL", url.as_str()), ("GROVE_TOKEN", agent.as_str())];
        let a = id_of(&grove_code(&dir, &env, &["branch", "a", "--agent", "fake", "--prompt", "hello", "--json"]).1);
        assert_eq!(grove_code(&dir, &env, &["wait", &a, "--timeout", "20"]).0, 0);
        told(params("new-params"));
        assert_eq!(grove_code(&dir, &env, &["chat", &a, "--all"]).1.trim(), "> hello\n\nhi: hello");
        drop(server);

        let (server, port, token) = serve(&dir, &[]);
        let (url, agent) = agent_env(&dir, port, &token);
        let env = [("GROVE_URL", url.as_str()), ("GROVE_TOKEN", agent.as_str())];
        assert_eq!(grove_code(&dir, &env, &["chat", &a]).1.trim(), "hi: hello");
        told(params("load-params"));
        drop(server);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

// Background jobs and the agent's own turns, as whoever waits for it sees
// them: a job is waited for, and the done between a job's end and the turn
// it sets off isn't taken for the end.
#[test]
fn waiting_for_an_agent_waits_for_its_jobs() {
    use serde_json::{json, Value};
    let dir = repo_named("grove-wait-jobs-test");
    let fake = fake_agents(&dir.join(".git"), &["fake"]);
    let (_server, port, token) = serve(&dir, &[]);
    let (url, agent) = agent_env(&dir, port, &token);
    let env = [("GROVE_URL", url.as_str()), ("GROVE_TOKEN", agent.as_str())];
    let run = |args: &[&str]| grove_code(&dir, &env, args);
    let say = |lines: &[Value]| {
        let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
        std::fs::write(fake.join("say.new"), text).unwrap();
        std::fs::rename(fake.join("say.new"), fake.join("say")).unwrap();
    };
    let waiting = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_grove")).args(args).current_dir(&dir).env("GROVE_URL", &url).env_remove("GROVE_TOKEN").env_remove("GROVE_REPO")
            .stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn().unwrap()
    };
    let ended = |c: std::process::Child| {
        let o = c.wait_with_output().unwrap();
        (o.status.code().unwrap(), String::from_utf8_lossy(&o.stdout).trim().to_string())
    };
    let a = id_of(&run(&["branch", "a", "--agent", "fake", "--prompt", "job j1", "--json"]).1);
    let is = |state: &str, message: &str| assert_eq!(status_soon(port, &a, state), (state.to_string(), message.to_string()));
    is("waiting", "run j1");

    // Its turn is over and a job runs on: not done, which a timeout and the
    // chat explain, naming the job. --until turn doesn't wait for it.
    assert_eq!(run(&["wait", &a, "--timeout", "1"]), (3, format!("timed out waiting for {a} (a): its agent's last status is waiting on a background job: run j1\n"), String::new()));
    let (code, out, _) = run(&["wait", &a, "--until", "turn", "--json"]);
    let said: Value = serde_json::from_str(&out).unwrap();
    assert_eq!((code, &said["result"], &said["message"]), (6, &json!("waiting"), &json!("run j1")));
    assert_eq!(run(&["wait", &a, "--until", "turn"]).1, format!("waiting: {a} (a): run j1\n"));
    assert_eq!(run(&["chat", &a]).1.trim(), "started\n\n[its turn is over; still running in the background: run j1]");
    assert!(run(&["list"]).1.contains("a  [agent waiting: run j1]"));
    let sid = serde_json::from_str::<Value>(&run(&["chat", &a, "--json"]).1).unwrap()["session"].as_str().unwrap().to_string();

    // The job ends, and the turn that sets off is told of only later: neither
    // who waits already nor who starts to in between takes the done.
    let w = waiting(&["wait", &a, "--timeout", "40"]);
    std::thread::sleep(std::time::Duration::from_millis(500));
    say(&[task_state(&sid, "j1", "completed")]);
    is("done", "");
    let (code, out, _) = run(&["wait", &a, "--timeout", "2"]);
    assert_eq!((code, out.trim()), (3, format!("timed out waiting for {a} (a): a background job of its agent's just ended, which may start a turn").as_str()));
    say(&[task_spawned(&sid, "t1", "turn")]);
    is("working", "");
    assert_eq!(run(&["wait", &a, "--timeout", "1"]).0, 3);
    assert_eq!(run(&["chat", &a, "--json"]).1.matches("\"working\"").count(), 1);
    // The end of that turn is the end, at once.
    say(&[task_state(&sid, "t1", "completed")]);
    assert_eq!(ended(w), (0, format!("done: {a} (a)")));
    assert_eq!(run(&["wait", &a, "--timeout", "2"]).0, 0);

    // A job that sets nothing off: done once that has lasted.
    say(&[task_spawned(&sid, "j2", "shell")]);
    is("waiting", "run j2");
    say(&[task_state(&sid, "j2", "completed")]);
    is("done", "");
    let began = std::time::Instant::now();
    assert_eq!(run(&["wait", &a, "--settle", "3", "--timeout", "20"]).0, 0);
    assert!(began.elapsed() > std::time::Duration::from_millis(1000), "{:?}", began.elapsed());
    assert_eq!(run(&["wait", &a, "--settle", "0"]).0, 0);
    assert_eq!(run(&["wait", &a, "--until", "turn"]).0, 0);
    assert_eq!(run(&["chat", &a]).1.trim(), "started");
}
