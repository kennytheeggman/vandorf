//! Implementations of grove's interfaces (grove.sys, interiors.sys): the
//! repository, git, grove's metadata files, and the processes serving
//! interiors.

use crate::vcc::types::*;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant};

fn s(x: &str) -> Str {
    x.into()
}

fn diag(msg: String) -> Diag {
    Diag {
        msg: msg.into(),
        span: Span {
            at: 0,
            end: 0,
            file: 0,
        },
    }
}

fn err_str(msg: String) -> ResString {
    ResString::Err(diag(msg))
}

/// p with / separators.
fn slash(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

fn run_git(dir: &str, args: &[&str]) -> Result<String, String> {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("cannot run git: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim_end().to_string())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let err = if err.is_empty() {
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        } else {
            err
        };
        Err(if err.is_empty() {
            format!("git {} failed: {}", args.join(" "), out.status)
        } else {
            err
        })
    }
}

fn find_repo() -> Result<Repo, String> {
    let dir = match std::env::var("GROVE_REPO") {
        Ok(d) if !d.is_empty() => d.into(),
        _ => std::env::current_dir().map_err(|e| format!("no working directory: {e}"))?,
    };
    let dir = slash(&dir);
    let common = run_git(
        &dir,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )
    .map_err(|e| format!("grove needs a git repository: {e}"))?;
    // The main worktree is listed first; a bare repository has none.
    let list = run_git(&dir, &["worktree", "list", "--porcelain"])?;
    let first = list.split("\n\n").next().unwrap_or("");
    if first.lines().any(|l| l == "bare") {
        return Err("grove needs a repository with a working directory, not a bare one".into());
    }
    let top = first
        .lines()
        .find_map(|l| l.strip_prefix("worktree "))
        .ok_or("git listed no worktrees")?;
    let canon = |p: &str| slash(&dunce::canonicalize(p).unwrap_or_else(|_| p.into()));
    Ok(Repo {
        top: canon(top).into(),
        common: canon(&common).into(),
    })
}

/// Finds the repository grove serves, from $GROVE_REPO or else the working
/// directory, worked out once: its main worktree and its common git
/// directory, absolute.
pub fn repo(_n: i64) -> Result<ResRepo, String> {
    static REPO: OnceLock<Result<Repo, String>> = OnceLock::new();
    Ok(match REPO.get_or_init(find_repo) {
        Ok(r) => ResRepo::Ok(r.clone()),
        Err(e) => ResRepo::Err(diag(e.clone())),
    })
}

/// Runs git in dir with args, giving its output without trailing
/// whitespace, or its error output as the error.
pub fn git(dir: Str, args: List<Str>) -> Result<ResString, String> {
    let args: Vec<&str> = args.iter().map(|a| &**a).collect();
    Ok(match run_git(&dir, &args) {
        Ok(out) => ResString::Ok(out.into()),
        Err(e) => err_str(e),
    })
}

/// Lists the worktrees of the repository dir is in, as `git worktree list
/// --porcelain` does, with a line of its own for one whose HEAD is detached
/// by a rebase that's going on (stopped on a conflict, say): "rebasing
/// <ref>", the branch being rebased, which git leaves out.
pub fn worktrees(dir: Str) -> Result<ResString, String> {
    let list = match run_git(&dir, &["worktree", "list", "--porcelain"]) {
        Ok(list) => list,
        Err(e) => return Ok(err_str(e)),
    };
    let blocks: Vec<String> = list
        .split("\n\n")
        .map(|block| {
            let path = block.lines().find_map(|l| l.strip_prefix("worktree "));
            let detached = block.lines().any(|l| l == "detached");
            match path.filter(|_| detached).and_then(rebasing) {
                Some(branch) => format!("{}\nrebasing {branch}", block.trim_end()),
                None => block.to_string(),
            }
        })
        .collect();
    Ok(ResString::Ok(blocks.join("\n\n").into()))
}

/// The branch (its full ref) being rebased in the worktree at path, from the
/// state git keeps in the worktree's git directory; None if no rebase is
/// going on there, or it's of a detached HEAD. The git directory is read
/// from the worktree's .git, not asked of git, which would find another
/// repository's from a worktree that has lost its own.
fn rebasing(path: &str) -> Option<String> {
    let dot = Path::new(path).join(".git");
    let dir = if dot.is_dir() {
        dot
    } else {
        let text = std::fs::read_to_string(&dot).ok()?;
        // Relative to the worktree with git's worktree.useRelativePaths.
        Path::new(path).join(text.strip_prefix("gitdir: ")?.trim_end())
    };
    ["rebase-merge", "rebase-apply"].iter().find_map(|state| {
        let name = std::fs::read_to_string(dir.join(state).join("head-name")).ok()?;
        let name = name.trim_end();
        name.starts_with("refs/heads/").then(|| name.to_string())
    })
}

/// Which of dirs, worktrees, have changes that aren't committed (`git status
/// --porcelain` says anything, as Idleness asks; one it can't be asked of has
/// none), several asked at once. It takes no locks (--no-optional-locks), so
/// it's never in the way of the git an agent runs there.
pub fn dirty(dirs: List<Str>) -> Result<Map<Str, bool>, String> {
    const AT_ONCE: usize = 6;
    let next = AtomicUsize::new(0);
    let found = Mutex::new(vec![]);
    std::thread::scope(|t| {
        for _ in 0..AT_ONCE.min(dirs.len()) {
            t.spawn(|| {
                while let Some(d) = dirs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let out = run_git(d, &["--no-optional-locks", "status", "--porcelain"]);
                    let changed = out.is_ok_and(|o| !o.is_empty());
                    found.lock().unwrap().push((d.clone(), changed));
                }
            });
        }
    });
    Ok(found.into_inner().unwrap().into_iter().collect())
}

/// Reads each worktree's grove.toml (dirs, by worktree), leaving out one that
/// has none: an error for one that can't be read, isn't a regular file, or is
/// over 64 kB, as a branch may hold anything.
pub fn action_files(dirs: List<Str>) -> Result<Map<Str, ResString>, String> {
    const MAX: u64 = 64 * 1024;
    // Checked before it's opened: a link to a device would never end.
    let read = |path: &Path| -> Result<String, String> {
        let cannot = |e: std::io::Error| format!("cannot read it: {e}");
        if !std::fs::metadata(path).map_err(cannot)?.is_file() {
            return Err("it isn't a regular file".into());
        }
        let file = std::fs::File::open(path).map_err(cannot)?;
        let mut text = String::new();
        file.take(MAX + 1)
            .read_to_string(&mut text)
            .map_err(cannot)?;
        if text.len() as u64 > MAX {
            return Err("it's over 64 kB".into());
        }
        Ok(text)
    };
    Ok(dirs
        .iter()
        .filter_map(|d| {
            let path = Path::new(&**d).join("grove.toml");
            // A link to nothing is there, and can't be read.
            std::fs::symlink_metadata(&path).ok()?;
            Some((
                d.clone(),
                match read(&path) {
                    Ok(text) => ResString::Ok(text.into()),
                    Err(e) => err_str(e),
                },
            ))
        })
        .collect())
}

/// Runs gh (GitHub's command line) in dir with args, never prompting,
/// giving its output without trailing whitespace, or its error output as
/// the error: "gh not found" when there's no gh to run.
pub fn gh(dir: Str, args: List<Str>) -> Result<ResString, String> {
    let args: Vec<&str> = args.iter().map(|a| &**a).collect();
    let out = Command::new("gh")
        .args(&args)
        .current_dir(&*dir)
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env("GH_SPINNER_DISABLED", "1")
        .env("NO_COLOR", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .output();
    Ok(match out {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => err_str("gh not found".into()),
        Err(e) => err_str(format!("gh not found: cannot run it: {e}")),
        Ok(out) if out.status.success() => {
            ResString::Ok(String::from_utf8_lossy(&out.stdout).trim_end().into())
        }
        Ok(out) => {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let err = if err.is_empty() {
                String::from_utf8_lossy(&out.stdout).trim().to_string()
            } else {
                err
            };
            err_str(if err.is_empty() {
                format!("gh {} failed: {}", args.join(" "), out.status)
            } else {
                err
            })
        }
    })
}

/// Whether this runs as an agent: $GROVE_TOKEN is set, as in grove's
/// terminals and interiors.
pub fn agent(_n: i64) -> Result<bool, String> {
    Ok(std::env::var("GROVE_TOKEN").is_ok_and(|t| !t.is_empty()))
}

/// The time, in seconds since 1970.
pub fn now(_n: i64) -> Result<i64, String> {
    Ok(std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64))
}

fn kept_map() -> &'static Mutex<HashMap<String, Str>> {
    static KEPT: OnceLock<Mutex<HashMap<String, Str>>> = OnceLock::new();
    KEPT.get_or_init(Default::default)
}

/// Keeps value as key for as long as grove runs (what gh said, say),
/// giving it.
pub fn keep(key: Str, value: Str) -> Result<Str, String> {
    kept_map()
        .lock()
        .unwrap()
        .insert(key.to_string(), value.clone());
    Ok(value)
}

/// What was kept as key, or "".
pub fn kept(key: Str) -> Result<Str, String> {
    Ok(kept_map()
        .lock()
        .unwrap()
        .get(&*key)
        .cloned()
        .unwrap_or_default())
}

/// Makes a new idea id: eight random hex digits.
pub fn new_id(_n: i64) -> Result<Str, String> {
    let mut b = [0u8; 4];
    getrandom::fill(&mut b).map_err(|e| format!("no randomness: {e}"))?;
    Ok(b.iter()
        .map(|x| format!("{x:02x}"))
        .collect::<String>()
        .into())
}

/// Lists the names of the files in dir, sorted; none if there's no such
/// directory.
pub fn list(dir: Str) -> Result<List<Str>, String> {
    let mut names: Vec<String> = match std::fs::read_dir(&*dir) {
        Ok(es) => es
            .flatten()
            .filter(|e| e.path().is_file())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect(),
        Err(_) => vec![],
    };
    names.sort();
    Ok(names.iter().map(|n| s(n)).collect())
}

/// How long a writer waits for grove's lock, and how old a lock is taken to
/// be left behind by a writer that died.
const LOCK_WAIT: Duration = Duration::from_secs(5);
const LOCK_STALE: Duration = Duration::from_secs(30);

/// grove's lock, a file made exclusively; removed when dropped.
struct Lock(std::path::PathBuf);

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn lock(common: &str) -> Result<Lock, String> {
    let dir = Path::new(common).join("grove");
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot make {}: {e}", slash(&dir)))?;
    let path = dir.join("lock");
    let deadline = Instant::now() + LOCK_WAIT;
    loop {
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(_) => return Ok(Lock(path)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                let stale = std::fs::metadata(&path)
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.elapsed().ok())
                    .is_some_and(|age| age > LOCK_STALE);
                if stale {
                    let _ = std::fs::remove_file(&path);
                    continue;
                }
                if Instant::now() >= deadline {
                    return Err(format!("{} is held by another writer", slash(&path)));
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(e) => return Err(format!("cannot take {}: {e}", slash(&path))),
        }
    }
}

/// Writes text to path, making its directory, through a temporary file
/// renamed into place, holding grove's lock (grove/lock in the common git
/// directory) while it does.
pub fn store(common: Str, path: Str, text: Str) -> Result<ResString, String> {
    let write = || -> Result<(), String> {
        let _held = lock(&common)?;
        let path = Path::new(&*path);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("cannot make {}: {e}", slash(dir)))?;
        }
        let tmp = path.with_extension(format!("tmp.{}", std::process::id()));
        std::fs::write(&tmp, text.as_bytes())
            .map_err(|e| format!("cannot write {}: {e}", slash(&tmp)))?;
        std::fs::rename(&tmp, path).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            format!("cannot write {}: {e}", slash(path))
        })
    };
    Ok(match write() {
        Ok(()) => ResString::Ok(path),
        Err(e) => err_str(e),
    })
}

/// Removes the file at path if there's one, holding grove's lock while it
/// does.
pub fn remove(common: Str, path: Str) -> Result<ResString, String> {
    let rm = || -> Result<(), String> {
        let _held = lock(&common)?;
        match std::fs::remove_file(&*path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("cannot remove {path}: {e}")),
        }
    };
    Ok(match rm() {
        Ok(()) => ResString::Ok(path),
        Err(e) => err_str(e),
    })
}

// ---- Interiors ----

/// Lists the interior manifests that exist: the user's
/// ($XDG_CONFIG_HOME/grove/interiors.toml, or ~/.config/grove/interiors.toml),
/// then the repository's (grove/interiors.toml in the common git
/// directory).
pub fn manifests(common: Str) -> Result<List<Str>, String> {
    let config = std::env::var("XDG_CONFIG_HOME")
        .ok()
        .filter(|d| !d.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join(".config")));
    let mut paths = vec![];
    if let Some(c) = config {
        paths.push(c.join("grove").join("interiors.toml"));
    }
    paths.push(Path::new(&*common).join("grove").join("interiors.toml"));
    Ok(paths
        .iter()
        .filter(|p| p.is_file())
        .map(|p| s(&slash(p)))
        .collect())
}

/// Finds a free port on 127.0.0.1.
pub fn free_port(_n: i64) -> Result<i64, String> {
    let l = std::net::TcpListener::bind("127.0.0.1:0").map_err(|e| format!("no free port: {e}"))?;
    Ok(l.local_addr().map_err(|e| e.to_string())?.port() as i64)
}

/// How long an interior has to start serving.
const START_WAIT: Duration = Duration::from_secs(30);
/// Lines of an interior's output kept, for the error when it doesn't start.
const OUTPUT_KEPT: usize = 20;

struct Served {
    child: Child,
    url: String,
}

fn served() -> &'static Mutex<HashMap<String, Served>> {
    static SERVED: OnceLock<Mutex<HashMap<String, Served>>> = OnceLock::new();
    SERVED.get_or_init(|| Mutex::new(HashMap::new()))
}

/// The first http:// or https:// URL in a line, without trailing
/// punctuation.
fn url_in(line: &str) -> Option<String> {
    let i = line.find("http://").or_else(|| line.find("https://"))?;
    let url: String = line[i..]
        .chars()
        .take_while(|c| !c.is_whitespace() && !matches!(c, '"' | '\'' | '<' | '>'))
        .collect();
    let url = url.trim_end_matches(['.', ',', ';', ')', ']']);
    (url.len() > "http://".len()).then(|| url.to_string())
}

fn start(cmd: &str, dir: &str, port: i64) -> Result<Served, String> {
    // A simple command is exec'd, so stopping the child stops the command,
    // not just a shell; one with ; & | or a newline runs in the shell.
    let mut c = if cfg!(windows) {
        let mut c = Command::new("cmd");
        c.args(["/C", cmd]);
        c
    } else {
        let mut c = Command::new("sh");
        let simple = !cmd.contains([';', '&', '|', '\n']);
        c.args([
            "-c",
            &if simple {
                format!("exec {cmd}")
            } else {
                cmd.to_string()
            },
        ]);
        c
    };
    let mut child = c
        .current_dir(dir)
        .env("PATH", super::ide_io::path_with_self())
        .envs(agent_env())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot run `{cmd}`: {e}"))?;
    let tail = Arc::new(Mutex::new(Vec::<String>::new()));
    let (found, urls) = mpsc::channel::<String>();
    let pipes: Vec<Box<dyn Read + Send>> = vec![
        Box::new(child.stdout.take().unwrap()),
        Box::new(child.stderr.take().unwrap()),
    ];
    // Read the output for as long as the process runs, so it never blocks on
    // a full pipe.
    for pipe in pipes {
        let (tail, found) = (tail.clone(), found.clone());
        std::thread::spawn(move || {
            for line in BufReader::new(pipe).lines().map_while(Result::ok) {
                if let Some(u) = url_in(&line) {
                    let _ = found.send(u);
                }
                let mut t = tail.lock().unwrap();
                t.push(line);
                if t.len() > OUTPUT_KEPT {
                    t.remove(0);
                }
            }
        });
    }
    let deadline = Instant::now() + START_WAIT;
    let fail = |child: &mut Child, why: String| -> String {
        let _ = child.kill();
        let _ = child.wait();
        let t = tail.lock().unwrap();
        if t.is_empty() {
            why
        } else {
            format!("{why}; its output:\n{}", t.join("\n"))
        }
    };
    loop {
        if let Ok(Some(st)) = child.try_wait() {
            // Give the readers a moment to take the last of its output.
            std::thread::sleep(Duration::from_millis(50));
            return Err(fail(&mut child, format!("`{cmd}` exited ({st})")));
        }
        if port > 0 {
            let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port as u16));
            if std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(200)).is_ok() {
                return Ok(Served {
                    child,
                    url: format!("http://127.0.0.1:{port}"),
                });
            }
        } else if let Ok(url) = urls.recv_timeout(Duration::from_millis(100)) {
            return Ok(Served { child, url });
        }
        if Instant::now() >= deadline {
            let what = if port > 0 {
                format!("listening on port {port}")
            } else {
                "printing a URL".to_string()
            };
            return Err(fail(
                &mut child,
                format!("`{cmd}` wasn't {what} after 30 s"),
            ));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Gives the URL of the process kept as key, first starting cmd with the
/// shell in dir if none is running, with grove's own directory first on the
/// PATH (where `ide` is built) and $GROVE_BIN, $GROVE_URL and $GROVE_TOKEN
/// set, as in grove's terminals: http://127.0.0.1:<port> once it accepts
/// connections when port isn't 0, else the first http:// or https:// URL
/// it prints. Waits up to 30 s.
pub fn ensure(key: Str, cmd: Str, dir: Str, port: i64) -> Result<ResString, String> {
    let mut all = served().lock().unwrap();
    if let Some(p) = all.get_mut(&*key) {
        if let Ok(None) = p.child.try_wait() {
            return Ok(ResString::Ok(s(&p.url)));
        }
        all.remove(&*key);
    }
    Ok(match start(&cmd, &dir, port) {
        Ok(p) => {
            let url = p.url.clone();
            all.insert(key.to_string(), p);
            ResString::Ok(url.into())
        }
        Err(e) => err_str(e),
    })
}

/// Stops the processes started for a worktree (kept as <name>@<worktree>),
/// agents' included, giving how many there were. What ideas share runs on
/// (StopIn ends an idea's sessions there).
pub fn stop(worktree: Str) -> Result<i64, String> {
    let agents = super::acp_io::stop(&worktree);
    let suffix = format!("@{worktree}");
    let mut all = served().lock().unwrap();
    let keys: Vec<String> = all
        .keys()
        .filter(|k| k.ends_with(&suffix))
        .cloned()
        .collect();
    for k in &keys {
        if let Some(mut p) = all.remove(k) {
            let _ = p.child.kill();
            let _ = p.child.wait();
        }
    }
    Ok(keys.len() as i64 + agents)
}

// ---- grove for agents (agents.sys) ----

/// Makes the agents' token, once per run: what grove's terminals and
/// interiors get as $GROVE_TOKEN. It's a token of its own, not the
/// session's, and only the agent routes take it (AgentGate).
pub fn agent_token(_n: i64) -> Result<Str, String> {
    static TOKEN: OnceLock<String> = OnceLock::new();
    Ok(s(TOKEN.get_or_init(|| {
        let mut b = [0u8; 16];
        let _ = getrandom::fill(&mut b);
        b.iter().map(|x| format!("{x:02x}")).collect()
    })))
}

/// For what grove starts: $GROVE_BIN, and $GROVE_URL and $GROVE_TOKEN once
/// it's serving.
pub(super) fn agent_env() -> Vec<(String, String)> {
    let mut env: Vec<(String, String)> = std::env::current_exe()
        .ok()
        .map(|e| ("GROVE_BIN".into(), e.to_string_lossy().into_owned()))
        .into_iter()
        .collect();
    let addr = crate::vcc::http::addr();
    if !addr.is_empty() {
        env.push(("GROVE_URL".into(), format!("http://{addr}")));
        env.push((
            "GROVE_TOKEN".into(),
            agent_token(0).unwrap_or_default().to_string(),
        ));
    }
    env
}

/// Starts the user's shell on a pty in cwd, as Term.Spawn does, with
/// $GROVE_BIN (grove's own executable, absolute) set, and $GROVE_URL (where
/// grove is serving) and $GROVE_TOKEN (the agents' token) once grove is
/// serving, returning the terminal's id.
pub fn spawn(cwd: Str) -> Result<ResInt, String> {
    super::ide_io::spawn_with(&cwd, &agent_env()).inspect(|r| opened_one(r, &cwd))
}

fn changes() -> &'static (Mutex<i64>, std::sync::Condvar) {
    static CHANGES: OnceLock<(Mutex<i64>, std::sync::Condvar)> = OnceLock::new();
    CHANGES.get_or_init(|| (Mutex::new(0), std::sync::Condvar::new()))
}

/// Counts a change to the tree, waking whoever waits on one; gives the new
/// count.
pub fn changed(_n: i64) -> Result<i64, String> {
    let (m, cv) = changes();
    let mut n = m.lock().unwrap();
    *n += 1;
    cv.notify_all();
    Ok(*n)
}

/// Waits up to 25 s for the count of changes to the tree to differ from v,
/// giving it then (at once if it already does).
pub fn wait(v: i64) -> Result<i64, String> {
    let (m, cv) = changes();
    let n = m.lock().unwrap();
    let (n, _) = cv
        .wait_timeout_while(n, Duration::from_secs(25), |n| *n == v)
        .unwrap();
    Ok(*n)
}

/// The canonical top of the worktree the working directory is in.
pub fn toplevel(_n: i64) -> Result<ResString, String> {
    Ok(
        match run_git(
            ".",
            &["rev-parse", "--path-format=absolute", "--show-toplevel"],
        ) {
            Ok(top) => ResString::Ok(
                slash(&dunce::canonicalize(&top).unwrap_or_else(|_| top.clone().into())).into(),
            ),
            Err(e) => err_str(format!("not in a git worktree: {e}")),
        },
    )
}

/// Tells the grove serving this repository about a change: POSTs body (a
/// JSON object) to path on $GROVE_URL with $GROVE_TOKEN, giving its
/// answer's body. An error if there's no $GROVE_URL, or grove can't be
/// reached in a few seconds, or it turns the request away.
pub fn notify(path: Str, body: Str) -> Result<ResString, String> {
    notify_wait(path, body, 5)
}

/// As Notify, but waits up to secs seconds for grove's answer, for a
/// request that starts something slow, as an agent is.
pub fn notify_wait(path: Str, body: Str, secs: i64) -> Result<ResString, String> {
    Ok(
        match post(&path, &body, Duration::from_secs(secs.max(1) as u64)) {
            Ok(b) => ResString::Ok(b.into()),
            Err(e) => err_str(e),
        },
    )
}

/// GETs path from the grove at $GROVE_URL, with no token, waiting up to secs
/// seconds for its answer: the answer's body, or why there's none.
pub fn get(path: Str, secs: i64) -> Result<ResString, String> {
    Ok(
        match ask("GET", &path, "", Duration::from_secs(secs.max(1) as u64)) {
            Ok(b) => ResString::Ok(b.into()),
            Err(e) => err_str(e),
        },
    )
}

/// Does nothing for ms milliseconds.
pub fn pause(ms: i64) -> Result<bool, String> {
    std::thread::sleep(Duration::from_millis(ms.max(0) as u64));
    Ok(true)
}

/// Exits with code, ending the proc that called it.
pub fn exit(code: i64) -> Result<(), String> {
    use std::io::Write;
    let _ = std::io::stdout().flush();
    std::process::exit(code as i32)
}

/// Prints text on stdout, then exits with code, ending the proc that called
/// it.
pub fn exit_with(text: Str, code: i64) -> Result<(), String> {
    use std::io::Write;
    let _ = writeln!(std::io::stdout(), "{text}");
    exit(code)
}

fn post(path: &str, body: &str, answer: Duration) -> Result<String, String> {
    ask("POST", path, body, answer)
}

/// A request to the grove at $GROVE_URL: with the agents' token for a POST,
/// without it for a GET.
fn ask(method: &str, path: &str, body: &str, answer: Duration) -> Result<String, String> {
    use std::io::Write;
    use std::net::{TcpStream, ToSocketAddrs};
    let url = std::env::var("GROVE_URL").unwrap_or_default();
    if url.is_empty() {
        return Err("no $GROVE_URL: not run in one of grove's terminals".into());
    }
    let token = if method == "GET" {
        String::new()
    } else {
        format!(
            "X-Vandorf-Token: {}\r\n",
            std::env::var("GROVE_TOKEN").unwrap_or_default()
        )
    };
    let host = url
        .strip_prefix("http://")
        .ok_or_else(|| format!("$GROVE_URL isn't an http:// URL: {url}"))?
        .trim_end_matches('/');
    let addr = host
        .to_socket_addrs()
        .map_err(|e| format!("cannot find {host}: {e}"))?
        .next()
        .ok_or_else(|| format!("cannot find {host}"))?;
    let wait = Duration::from_secs(5);
    let mut c = TcpStream::connect_timeout(&addr, wait)
        .map_err(|e| format!("cannot reach grove at {url}: {e}"))?;
    let _ = c.set_read_timeout(Some(answer));
    let _ = c.set_write_timeout(Some(wait));
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {host}\r\n{token}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    c.write_all(req.as_bytes())
        .map_err(|e| format!("cannot reach grove at {url}: {e}"))?;
    let mut raw = vec![];
    c.read_to_end(&mut raw)
        .map_err(|e| format!("no answer from grove at {url}: {e}"))?;
    let raw = String::from_utf8_lossy(&raw);
    let (head, rest) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
    let status = head
        .split(' ')
        .nth(1)
        .and_then(|c| c.parse::<u16>().ok())
        .unwrap_or(0);
    if status == 200 {
        return Ok(rest.to_string());
    }
    let why = rest
        .split("\"error\":")
        .nth(1)
        .map(|e| {
            e.trim()
                .trim_start_matches('"')
                .split('"')
                .next()
                .unwrap_or("")
                .to_string()
        })
        .filter(|e| !e.is_empty())
        .unwrap_or_else(|| format!("status {status}"));
    Err(format!("grove turned it away: {why}"))
}

/// The worktree each terminal grove opened (Spawn) was opened in, by id.
fn opened() -> &'static Mutex<HashMap<i64, String>> {
    static OPENED: OnceLock<Mutex<HashMap<i64, String>>> = OnceLock::new();
    OPENED.get_or_init(Default::default)
}

fn opened_one(r: &ResInt, cwd: &str) {
    if let ResInt::Ok(id) = r {
        opened().lock().unwrap().insert(*id, cwd.to_string());
    }
}

/// The ids of the terminals grove opened in dir (by Spawn) since it
/// started, running or not, sorted.
pub fn opened_in(dir: Str) -> Result<List<i64>, String> {
    let mut ids: Vec<i64> = opened()
        .lock()
        .unwrap()
        .iter()
        .filter(|(_, d)| **d == *dir)
        .map(|(k, _)| *k)
        .collect();
    ids.sort();
    Ok(ids.into())
}

fn statuses_map() -> &'static Mutex<HashMap<String, AgentStatus>> {
    static ST: OnceLock<Mutex<HashMap<String, AgentStatus>>> = OnceLock::new();
    ST.get_or_init(Default::default)
}

/// Keeps what an agent says of an idea (state working, waiting,
/// attention or done; "" forgets it), unseen, for as long as grove runs. Gives how many ideas
/// have a status.
pub fn set_status(id: Str, state: Str, message: Str) -> Result<i64, String> {
    static REPORTS: AtomicI64 = AtomicI64::new(1);
    let mut m = statuses_map().lock().unwrap();
    if state.is_empty() {
        m.remove(&*id);
    } else {
        let job_ended = match m.get(&*id) {
            Some(was) if &*state == "done" && &*was.state == "waiting" => now(0)?,
            Some(was) if &*state == "done" && &*was.state == "done" => was.job_ended,
            _ => 0,
        };
        m.insert(
            id.to_string(),
            AgentStatus {
                job_ended,
                state,
                message,
                seen: false,
                report: REPORTS.fetch_add(1, Ordering::Relaxed),
            },
        );
    }
    Ok(m.len() as i64)
}

/// Gives idea from's status to node to, unless it has none.
pub(super) fn move_status(from: &str, to: &str) {
    let mut m = statuses_map().lock().unwrap();
    if let Some(a) = m.remove(from) {
        m.insert(to.to_string(), a);
    }
}

/// Marks an idea's done or attention status seen; whether it changed.
pub fn see_status(id: Str, report: i64) -> Result<bool, String> {
    Ok(match statuses_map().lock().unwrap().get_mut(&*id) {
        Some(a)
            if (report == 0 || report == a.report)
                && matches!(&*a.state, "done" | "attention")
                && !a.seen =>
        {
            a.seen = true;
            true
        }
        _ => false,
    })
}

/// What agents last said of each idea, by id.
pub fn statuses(_n: i64) -> Result<Map<Str, AgentStatus>, String> {
    Ok(statuses_map()
        .lock()
        .unwrap()
        .iter()
        .map(|(k, v)| (Str::from(k.as_str()), v.clone()))
        .collect())
}

/// Where each node stands in following its parent (follow.sys), by id, and
/// the queue's turn: whether a run holds it, since when, and whether another
/// was asked for meanwhile.
fn follow_map() -> &'static Mutex<HashMap<Str, Standing>> {
    static FOLLOW: OnceLock<Mutex<HashMap<Str, Standing>>> = OnceLock::new();
    FOLLOW.get_or_init(Default::default)
}

fn follow_turn() -> &'static Mutex<(Option<Instant>, bool)> {
    static TURN: OnceLock<Mutex<(Option<Instant>, bool)>> = OnceLock::new();
    TURN.get_or_init(Default::default)
}

/// Keeps where a node stands for as long as grove runs, state "" forgetting
/// it; a node whose state and why don't change stays seen. Gives how many
/// nodes stand somewhere.
pub fn follow_set(id: Str, s: Standing) -> Result<i64, String> {
    let mut m = follow_map().lock().unwrap();
    if s.state.is_empty() {
        m.remove(&id);
    } else {
        let seen = m
            .get(&id)
            .is_some_and(|o| o.seen && o.state == s.state && o.why == s.why);
        m.insert(
            id,
            Standing {
                seen: seen || s.seen,
                ..s
            },
        );
    }
    Ok(m.len() as i64)
}

/// Where each node stands, by id.
pub fn follow_all(_n: i64) -> Result<Map<Str, Standing>, String> {
    Ok(follow_map()
        .lock()
        .unwrap()
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect())
}

/// Marks a node's standing seen; whether it changed.
pub fn follow_see(id: Str) -> Result<bool, String> {
    Ok(match follow_map().lock().unwrap().get_mut(&id) {
        Some(st) if !st.seen => {
            st.seen = true;
            true
        }
        _ => false,
    })
}

/// Takes the queue's turn: true if no one has it (or whoever had it has
/// held it for five minutes, and failed); else asks whoever has it to
/// run once more, and gives false.
pub fn follow_begin(_n: i64) -> Result<bool, String> {
    let mut t = follow_turn().lock().unwrap();
    match t.0 {
        Some(since) if since.elapsed() < Duration::from_secs(300) => {
            t.1 = true;
            Ok(false)
        }
        _ => {
            *t = (Some(Instant::now()), false);
            Ok(true)
        }
    }
}

/// Ends a run of the queue: true, keeping the turn, if another run was
/// asked for meanwhile; else gives the turn up and gives false.
pub fn follow_end(_n: i64) -> Result<bool, String> {
    let mut t = follow_turn().lock().unwrap();
    if t.1 {
        *t = (Some(Instant::now()), false);
        Ok(true)
    } else {
        *t = (None, false);
        Ok(false)
    }
}

/// Deletes a discarded or merged leaf, merged meaning in base, its top's
/// head ("" for none). Keep its metadata until after Git succeeds so a
/// failed cleanup can be retried, and let Git protect uncommitted changes.
pub fn delete(repo: Repo, id: Str, base: Str) -> Result<ResString, String> {
    use super::grove_leaf::{
        meta_path, new_idea, parse_idea, valid_id, worktree_of, worktree_path,
    };
    use std::fs;
    use std::io::ErrorKind::NotFound;

    let remove = || -> Result<(), String> {
        if !valid_id(id.clone())? {
            return Err("Choose a valid discarded or merged idea to delete".to_string());
        }
        let _held = lock(&repo.common)?;
        let read_idea = |id: Str| -> Result<Option<Idea>, String> {
            let path = meta_path(repo.common.clone(), id.clone())?;
            match fs::read_to_string(&*path) {
                Ok(text) => match parse_idea(text.into(), id)? {
                    ResIdea::Ok(idea) => Ok(Some(idea)),
                    ResIdea::Err(e) => Err(e.msg.to_string()),
                },
                Err(e) if e.kind() == NotFound => Ok(None),
                Err(e) => Err(format!("cannot read {path}: {e}")),
            }
        };
        let idea = read_idea(id.clone())?;
        let branch = format!("idea/{id}");
        let reference = format!("refs/heads/{branch}");
        let branches = run_git(
            &repo.top,
            &[
                "for-each-ref",
                "--format=%(refname) %(objectname)",
                &reference,
            ],
        )?;
        let head = branches
            .lines()
            .find_map(|line| line.strip_prefix(&reference)?.strip_prefix(' '));
        if head.is_none() && idea.is_none() {
            return Err(format!("no such idea: {id}"));
        }
        let idea = match idea {
            Some(idea) => idea,
            None => new_idea(id.clone())?,
        };
        let worktrees = run_git(&repo.top, &["worktree", "list", "--porcelain"])?;
        let worktree = worktree_of(worktrees.into(), id.clone())?;
        // Merged as the tree shows it: its metadata says so, or its branch
        // has commits of its own and they're all in its pin's head.
        let mut merged = &*idea.status == "merged";
        if let (false, Some(head), false) = (merged, head, base.is_empty()) {
            let fork = if idea.fork.is_empty() {
                &*base
            } else {
                &*idea.fork
            };
            let in_pin = run_git(
                &repo.top,
                &[
                    "for-each-ref",
                    "--merged",
                    &base,
                    "--format=%(refname)",
                    &reference,
                ],
            )?;
            merged = head != fork && in_pin.lines().any(|line| line == reference);
        }
        if !merged && !worktree.is_empty() && &*idea.status != "discarded" {
            return Err(format!("{} isn't discarded or merged", idea.name));
        }
        let dir = Path::new(&*repo.common).join("grove/ideas");
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => Some(entries),
            Err(e) if e.kind() == NotFound => None,
            Err(e) => return Err(format!("cannot read {}: {e}", dir.display())),
        };
        for entry in entries.into_iter().flatten() {
            let entry = entry.map_err(|e| format!("cannot list ideas: {e}"))?;
            let name = entry.file_name();
            let Some(child) = name.to_str().and_then(|name| name.strip_suffix(".toml")) else {
                continue;
            };
            if valid_id(s(child))? && read_idea(s(child))?.is_some_and(|child| child.parent == id) {
                return Err(format!("Delete the ideas under {} first", idea.name));
            }
        }
        if !worktree.is_empty() {
            run_git(&repo.top, &["worktree", "remove", "--", &worktree])?;
        }
        if head.is_some() {
            run_git(&repo.top, &["branch", "-D", "--", &branch])?;
        }

        let expected = worktree_path(repo.common.clone(), id.clone())?;
        for dir in [&expected, &worktree] {
            if dir.is_empty() {
                continue;
            }
            stop(dir.clone())?;
            let mut terminals = opened().lock().unwrap();
            terminals.retain(|term, cwd| {
                if cwd.as_str() == &**dir {
                    let _ = super::ide_io::term_kill(*term);
                    false
                } else {
                    true
                }
            });
        }
        set_status(id.clone(), s(""), s(""))?;
        follow_map().lock().unwrap().remove(&id);
        let path = meta_path(repo.common.clone(), id.clone())?;
        match fs::remove_file(&*path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == NotFound => Ok(()),
            Err(e) => Err(format!("cannot remove {path}: {e}")),
        }
    };
    Ok(match remove() {
        Ok(()) => ResString::Ok(id),
        Err(e) => err_str(e),
    })
}
