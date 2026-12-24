//! Implementations of the IDE's interfaces (ide.sys): the session, its
//! pages, files under the source directory, and terminals.

use crate::vcc::types::*;
use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::Duration;

fn s(x: &str) -> Str {
    x.into()
}

/// p with / separators, like the paths JoinP and Parent build.
fn slash(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

fn err_str(msg: String) -> ResString {
    ResString::Err(Diag {
        msg: msg.into(),
        span: Span {
            at: 0,
            end: 0,
            file: 0,
        },
    })
}

// ---- Session ----

/// Makes a random token, once per run, which the pages carry and writes and
/// terminals must present.
pub fn token(_n: i64) -> Result<Str, String> {
    static TOKEN: OnceLock<String> = OnceLock::new();
    Ok(s(TOKEN.get_or_init(|| {
        let mut b = [0u8; 16];
        let _ = getrandom::fill(&mut b);
        b.iter().map(|x| format!("{x:02x}")).collect()
    })))
}

/// Finds the source directory the IDE serves: the working directory,
/// canonical, worked out once.
pub fn base(_n: i64) -> Result<Str, String> {
    static BASE: OnceLock<String> = OnceLock::new();
    Ok(s(BASE.get_or_init(|| {
        let cwd = std::env::current_dir().unwrap_or_else(|_| ".".into());
        slash(&dunce::canonicalize(&cwd).unwrap_or(cwd))
    })))
}

/// Reads an IDE page by name, embedded in the executable; "" if there's none.
pub fn page(name: Str) -> Result<Str, String> {
    Ok(s(match &*name {
        "ide" => include_str!("../../web/ide.html"),
        "explorer" => include_str!("../../web/explorer.html"),
        "viewer" => include_str!("../../web/viewer.html"),
        "file" => include_str!("../../web/file.html"),
        "terminal" => include_str!("../../web/terminal.html"),
        "workbench" => include_str!("../../web/workbench.html"),
        "viz" => include_str!("../../web/visualizer.html"),
        "project" => include_str!("../../web/project.html"),
        "diff-gallery" => include_str!("../../web/diff_gallery.html"),
        "ui.css" => include_str!("../../web/ui.css"),
        "grove" => include_str!("../../web/grove.html"),
        "grove-term" => include_str!("../../web/grove_terminal.html"),
        "grove-agent" => include_str!("../../web/grove_agent.html"),
        _ => "",
    }))
}

// ---- Files ----

pub fn canon(path: Str) -> Result<ResString, String> {
    Ok(match dunce::canonicalize(&*path) {
        Ok(p) => ResString::Ok(s(&slash(&p))),
        Err(e) => err_str(e.to_string()),
    })
}

pub fn try_read(path: Str) -> Result<ResString, String> {
    Ok(match std::fs::read_to_string(&*path) {
        Ok(t) => ResString::Ok(t.into()),
        Err(e) => err_str(e.to_string()),
    })
}

pub fn try_write(path: Str, text: Str) -> Result<ResString, String> {
    Ok(match std::fs::write(&*path, &*text) {
        Ok(()) => ResString::Ok(s("")),
        Err(e) => err_str(e.to_string()),
    })
}

/// Reads a file to view or edit as text. An error if it isn't a file, is
/// larger than TooLarge allows, or is binary: not UTF-8, or with a NUL in it.
pub fn open_text(path: Str) -> Result<ResString, String> {
    let meta = match std::fs::metadata(&*path) {
        Ok(m) => m,
        Err(e) => return Ok(err_str(e.to_string())),
    };
    if !meta.is_file() {
        return Ok(err_str("not a file".into()));
    }
    if super::ide_leaf::too_large(meta.len() as i64)? {
        let mb = meta.len() as f64 / (1 << 20) as f64;
        return Ok(err_str(format!(
            "too large to open: {mb:.1} MB, and the limit is 2 MB"
        )));
    }
    Ok(match std::fs::read(&*path) {
        Ok(b) => match String::from_utf8(b) {
            Ok(t) if !t.contains('\0') => ResString::Ok(t.into()),
            _ => err_str("a binary file, not text".into()),
        },
        Err(e) => err_str(e.to_string()),
    })
}

/// The files under base, relative to it, sorted: the .sys ones, or the
/// others. Hidden directories, target and node_modules are left out.
fn walk(base: &str, sys: bool) -> List<Str> {
    fn go(dir: &Path, base: &Path, sys: bool, out: &mut Vec<String>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for e in entries.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if p.is_dir() {
                let linked = e.file_type().is_ok_and(|t| t.is_symlink());
                if !name.starts_with('.')
                    && name != "target"
                    && name != "node_modules"
                    && (sys || !linked)
                {
                    go(&p, base, sys, out);
                }
            } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("sys")) == sys
                && let Ok(rel) = p.strip_prefix(base)
            {
                out.push(rel.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    let mut out = vec![];
    go(Path::new(base), Path::new(base), sys, &mut out);
    out.sort();
    out.iter().map(|p| s(p)).collect()
}

/// Lists the .sys files under base, relative to it, sorted.
pub fn walk_rel(base: Str) -> Result<List<Str>, String> {
    Ok(walk(&base, true))
}

/// Lists the other files under base, relative to it, sorted. Like Walk, it
/// leaves out hidden directories, target and node_modules; it doesn't follow
/// a symlink to a directory.
pub fn walk_other(base: Str) -> Result<List<Str>, String> {
    Ok(walk(&base, false))
}

/// Parses a file, returning a failure as a value, its message and where it
/// is, rather than failing.
pub fn try_parse(src: Str, file: i64) -> Result<ResFile, String> {
    Ok(match crate::vcc::run_parse_file(src, file) {
        Ok(f) => ResFile::Ok(f),
        Err(e) => {
            // The innermost message is "at:end: what".
            let text = e.to_string();
            let (mut at, mut end, mut msg) = (0, 0, text.clone());
            for (i, _) in text.match_indices(": ") {
                let head = &text[..i];
                let start = head.rfind(' ').map_or(0, |j| j + 1);
                if let Some((a, b)) = head[start..].split_once(':')
                    && let (Ok(a), Ok(b)) = (a.parse(), b.parse())
                {
                    (at, end, msg) = (a, b, text[i + 2..].to_string());
                }
            }
            ResFile::Err(Diag {
                msg: msg.into(),
                span: Span { at, end, file },
            })
        }
    })
}

// ---- Checks ----

/// Checks kept, most recently used first.
const CHECKS_KEPT: usize = 8;

/// How long a request waits for another's check before making its own (if
/// that one never puts it, say because its proc failed).
const CLAIM_WAIT: Duration = Duration::from_secs(60);

#[derive(Default)]
struct CheckStore {
    done: Vec<(Str, UnitCheck)>,
    /// Keys a request is making a check for.
    making: Vec<Str>,
}

fn checks() -> &'static (Mutex<CheckStore>, Condvar) {
    static CHECKS: OnceLock<(Mutex<CheckStore>, Condvar)> = OnceLock::new();
    CHECKS.get_or_init(|| (Mutex::new(CheckStore::default()), Condvar::new()))
}

/// Gets the check of key: the one kept, or, if another request is making it,
/// that one once it's put (waiting for it). None: this request is to make it
/// and Put it.
pub fn check_claim(key: Str) -> Result<MaybeCheck, String> {
    let (store, ready) = checks();
    let mut cs = store.lock().unwrap();
    let deadline = std::time::Instant::now() + CLAIM_WAIT;
    loop {
        if let Some(i) = cs.done.iter().position(|(k, _)| *k == key) {
            let hit = cs.done.remove(i);
            cs.done.insert(0, hit.clone());
            return Ok(MaybeCheck::Some(hit.1));
        }
        if !cs.making.contains(&key) {
            cs.making.push(key);
            return Ok(MaybeCheck::None);
        }
        let now = std::time::Instant::now();
        if now >= deadline {
            return Ok(MaybeCheck::None);
        }
        cs = ready.wait_timeout(cs, deadline - now).unwrap().0;
    }
}

/// Keeps a check, dropping the least recently used past eight, and wakes the
/// requests waiting for it.
pub fn check_put(key: Str, c: UnitCheck) -> Result<bool, String> {
    let (store, ready) = checks();
    let mut cs = store.lock().unwrap();
    cs.making.retain(|k| *k != key);
    cs.done.retain(|(k, _)| *k != key);
    cs.done.insert(0, (key, c));
    cs.done.truncate(CHECKS_KEPT);
    ready.notify_all();
    Ok(true)
}

// ---- Terminals ----

/// Output kept per terminal, for reconnecting panels.
const SCROLLBACK: usize = 1 << 20;

struct Term {
    /// The pty's master, for resizing; None once the shell has exited.
    master: Mutex<Option<Box<dyn MasterPty + Send>>>,
    writer: Mutex<Box<dyn Write + Send>>,
    killer: Mutex<Box<dyn ChildKiller + Send + Sync>>,
    /// The shell's process id, to tell whether it's in the foreground.
    pid: Option<u32>,
    out: Mutex<TermOut>,
    ready: Condvar,
}

#[derive(Default)]
struct TermOut {
    data: Vec<u8>,
    /// Stream offset of data[0].
    start: u64,
    closed: bool,
}

fn terms() -> &'static Mutex<(HashMap<i64, Arc<Term>>, i64)> {
    static TERMS: OnceLock<Mutex<(HashMap<i64, Arc<Term>>, i64)>> = OnceLock::new();
    TERMS.get_or_init(|| Mutex::new((HashMap::new(), 1)))
}

fn get(id: i64) -> Option<Arc<Term>> {
    terms().lock().unwrap().0.get(&id).cloned()
}

/// This executable's directory.
fn self_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
}

/// `PATH` with this executable's directory first.
pub fn path_with_self() -> std::ffi::OsString {
    let mut dirs: Vec<PathBuf> = self_dir().into_iter().collect();
    dirs.extend(
        std::env::var_os("PATH")
            .map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
            .unwrap_or_default(),
    );
    std::env::join_paths(dirs).unwrap_or_default()
}

/// `$SHELL`, or `%COMSPEC%` on Windows. On a pty it's interactive.
fn shell() -> CommandBuilder {
    let (var, fallback) = if cfg!(windows) {
        ("COMSPEC", "cmd.exe")
    } else {
        ("SHELL", "/bin/bash")
    };
    CommandBuilder::new(
        std::env::var(var)
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| fallback.into()),
    )
}

// A shell's startup files may set PATH outright (`export PATH=...` in a
// .zshrc), dropping the directory we put first, so `grove` and `ide` aren't
// found. For zsh and bash, the terminal starts with startup files of ours
// that run the user's own and then put $VANDORF_PATH_FIRST back in front,
// once, before the first prompt; other shells get the PATH as it's set.
// The user's files are never changed.

/// zsh's: ZDOTDIR points here, so zsh reads this .zshenv first. It restores
/// the user's ZDOTDIR at once (so zsh goes on to the user's .zprofile,
/// .zshrc and .zlogin, and nothing started later sees ours), sources the
/// user's .zshenv, and adds a precmd hook that runs once, after every
/// startup file.
const ZSHENV: &str = r#"# vandorf's, for its terminals: see src/ide/ide_io.rs.
if [[ -n ${VANDORF_USER_ZDOTDIR+x} ]]; then
  ZDOTDIR=$VANDORF_USER_ZDOTDIR
else
  unset ZDOTDIR
fi
unset VANDORF_USER_ZDOTDIR
typeset -g _vandorf_first=$VANDORF_PATH_FIRST
unset VANDORF_PATH_FIRST
if [[ -r ${ZDOTDIR:-$HOME}/.zshenv ]]; then
  source ${ZDOTDIR:-$HOME}/.zshenv
fi
if [[ -n $_vandorf_first ]]; then
  _vandorf_path() {
    path=("$_vandorf_first" ${path:#${(b)_vandorf_first}})
    precmd_functions=(${precmd_functions:#_vandorf_path})
    unset _vandorf_first
    unfunction _vandorf_path
  }
  typeset -ga precmd_functions
  precmd_functions+=(_vandorf_path)
else
  unset _vandorf_first
fi
"#;

/// bash's, as its --rcfile in place of ~/.bashrc: sources that, then puts
/// the directory first.
const BASHRC: &str = r#"# vandorf's, for its terminals: see src/ide/ide_io.rs.
if [ -r ~/.bashrc ]; then . ~/.bashrc; fi
if [ -n "$VANDORF_PATH_FIRST" ]; then
  _vandorf_p=":$PATH:"
  _vandorf_p=${_vandorf_p//":$VANDORF_PATH_FIRST:"/:}
  _vandorf_p=${_vandorf_p#:}
  _vandorf_p=${_vandorf_p%:}
  PATH="$VANDORF_PATH_FIRST${_vandorf_p:+:$_vandorf_p}"
  unset _vandorf_p
fi
unset VANDORF_PATH_FIRST
"#;

/// A directory of our own, made once per run and only the user's, holding
/// zsh/.zshenv and bashrc; None if it can't be made.
fn shim_dir() -> Option<&'static Path> {
    static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    DIR.get_or_init(|| {
        let mut b = [0u8; 8];
        getrandom::fill(&mut b).ok()?;
        let tag: String = b.iter().map(|x| format!("{x:02x}")).collect();
        let dir = std::env::temp_dir().join(format!("vandorf-shell-{tag}"));
        let mut mk = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut mk, 0o700);
        mk.create(&dir).ok()?;
        mk.create(dir.join("zsh")).ok()?;
        std::fs::write(dir.join("zsh/.zshenv"), ZSHENV).ok()?;
        std::fs::write(dir.join("bashrc"), BASHRC).ok()?;
        Some(dir)
    })
    .as_deref()
}

/// Has the shell put this executable's directory back first on PATH after
/// the user's startup files, for zsh and bash.
fn keep_self_first(cmd: &mut CommandBuilder) {
    if cfg!(windows) {
        return;
    }
    let (Some(first), Some(dir)) = (self_dir(), shim_dir()) else {
        return;
    };
    let prog = cmd.get_argv()[0].clone();
    let name = Path::new(&prog)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    match name.as_str() {
        "zsh" => {
            if let Some(z) = std::env::var_os("ZDOTDIR") {
                cmd.env("VANDORF_USER_ZDOTDIR", z);
            }
            cmd.env("ZDOTDIR", dir.join("zsh"));
        }
        "bash" => {
            cmd.arg("--rcfile");
            cmd.arg(dir.join("bashrc"));
        }
        _ => return,
    }
    cmd.env("VANDORF_PATH_FIRST", first);
}

fn spawn(cwd: &str, env: &[(String, String)]) -> Result<Arc<Term>, String> {
    let pty = native_pty_system()
        .openpty(PtySize::default())
        .map_err(|e| format!("cannot open a pty: {e}"))?;
    let mut cmd = shell();
    cmd.cwd(cwd);
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");
    cmd.env("PATH", path_with_self());
    keep_self_first(&mut cmd);
    for (k, v) in env {
        cmd.env(k, v);
    }
    let mut child = pty
        .slave
        .spawn_command(cmd)
        .map_err(|e| format!("cannot start a shell: {e}"))?;
    // Only the shell holds the slave now, so output ends when it exits.
    drop(pty.slave);
    let mut reader = pty
        .master
        .try_clone_reader()
        .map_err(|e| format!("cannot read the pty: {e}"))?;
    let writer = pty
        .master
        .take_writer()
        .map_err(|e| format!("cannot write the pty: {e}"))?;
    let t = Arc::new(Term {
        master: Mutex::new(Some(pty.master)),
        writer: Mutex::new(writer),
        killer: Mutex::new(child.clone_killer()),
        pid: child.process_id(),
        out: Mutex::new(TermOut::default()),
        ready: Condvar::new(),
    });
    let pump = t.clone();
    std::thread::spawn(move || {
        let mut buf = [0u8; 8192];
        loop {
            let n = reader.read(&mut buf).unwrap_or(0);
            let mut o = pump.out.lock().unwrap();
            if n == 0 {
                o.closed = true;
                pump.ready.notify_all();
                return;
            }
            o.data.extend_from_slice(&buf[..n]);
            if o.data.len() > SCROLLBACK {
                let cut = o.data.len() - SCROLLBACK;
                o.data.drain(..cut);
                o.start += cut as u64;
            }
            pump.ready.notify_all();
        }
    });
    // ConPTY keeps the output open past the shell's exit until the master
    // closes.
    let waiter = t.clone();
    std::thread::spawn(move || {
        let _ = child.wait();
        waiter.master.lock().unwrap().take();
    });
    Ok(t)
}

/// Starts the user's shell on a pty in cwd, returning the terminal's id.
/// Its PATH has this executable's directory first, put back after the
/// user's startup files for zsh and bash.
pub fn term_spawn(cwd: Str) -> Result<ResInt, String> {
    spawn_with(&cwd, &[])
}

/// Starts the user's shell on a pty in cwd with env set besides its own,
/// returning the terminal's id.
pub(crate) fn spawn_with(cwd: &str, env: &[(String, String)]) -> Result<ResInt, String> {
    let t = match spawn(cwd, env) {
        Ok(t) => t,
        Err(msg) => {
            return Ok(ResInt::Err(Diag {
                msg: msg.into(),
                span: Span {
                    at: 0,
                    end: 0,
                    file: 0,
                },
            }));
        }
    };
    let mut reg = terms().lock().unwrap();
    let id = reg.1;
    reg.1 += 1;
    reg.0.insert(id, t);
    Ok(ResInt::Ok(id))
}

pub fn term_list(_n: i64) -> Result<List<i64>, String> {
    let mut ids: Vec<i64> = terms().lock().unwrap().0.keys().copied().collect();
    ids.sort();
    Ok(ids.into())
}

/// The terminals whose shell is at its prompt: still running, with no
/// program of its own in the foreground (where that can't be told, on
/// Windows, every running one).
pub fn term_idle(_n: i64) -> Result<List<i64>, String> {
    let all: Vec<(i64, Arc<Term>)> = terms()
        .lock()
        .unwrap()
        .0
        .iter()
        .map(|(k, t)| (*k, t.clone()))
        .collect();
    let mut ids: Vec<i64> = all
        .into_iter()
        .filter(|(_, t)| idle(t))
        .map(|(k, _)| k)
        .collect();
    ids.sort();
    Ok(ids.into())
}

fn idle(t: &Term) -> bool {
    let master = t.master.lock().unwrap();
    let Some(m) = master.as_ref() else {
        return false;
    };
    #[cfg(unix)]
    {
        // The shell leads its own session, so its group is its pid; a job
        // it runs in the foreground has a group of its own.
        m.process_group_leader().map(|g| g as u32) == t.pid && t.pid.is_some()
    }
    #[cfg(not(unix))]
    {
        let _ = m;
        true
    }
}

/// Reads a terminal's output from stream offset `from`, waiting for some:
/// up to `wait` s (0: not at all), and at most 20, as for a negative one.
/// Only whole UTF-8 characters: `next` is where the next read starts.
pub fn term_read(id: i64, from: i64, wait: i64) -> Result<TermChunk, String> {
    let Some(t) = get(id) else {
        return Ok(TermChunk {
            ok: false,
            data: s(""),
            next: 0,
            closed: false,
        });
    };
    let mut o = t.out.lock().unwrap();
    let from = from.max(0) as u64;
    let end = |o: &TermOut| o.start + o.data.len() as u64;
    if end(&o) <= from && !o.closed {
        o = t
            .ready
            .wait_timeout_while(
                o,
                Duration::from_secs(u64::try_from(wait).unwrap_or(20).min(20)),
                |o| end(o) <= from && !o.closed,
            )
            .unwrap()
            .0;
    }
    let from = from.clamp(o.start, end(&o));
    let bytes = &o.data[(from - o.start) as usize..];
    let (text, used) = match std::str::from_utf8(bytes) {
        Ok(t) => (t.to_string(), bytes.len()),
        Err(e) if e.valid_up_to() > 0 => (
            String::from_utf8_lossy(&bytes[..e.valid_up_to()]).into_owned(),
            e.valid_up_to(),
        ),
        // An invalid byte: pass it on as a replacement character.
        Err(e) if e.error_len().is_some() => ("\u{fffd}".to_string(), e.error_len().unwrap()),
        // Only part of a character so far.
        Err(_) => (String::new(), 0),
    };
    Ok(TermChunk {
        ok: true,
        data: text.into(),
        next: (from + used as u64) as i64,
        closed: o.closed,
    })
}

pub fn term_input(id: i64, data: Str) -> Result<ResString, String> {
    let Some(t) = get(id) else {
        return Ok(err_str("no such terminal".into()));
    };
    let mut w = t.writer.lock().unwrap();
    Ok(match w.write_all(data.as_bytes()).and_then(|_| w.flush()) {
        Ok(()) => ResString::Ok(s("")),
        Err(e) => err_str(format!("terminal closed: {e}")),
    })
}

/// How long Ready waits for a new terminal's shell to start reading its line.
const READY_WAIT: Duration = Duration::from_secs(10);

/// Waits, up to 10 s, until a terminal's shell reads its input a key at a
/// time: its line editor (zsh's zle, bash's readline) has started, so a
/// line typed now reaches it whole. Until then the pty is in canonical
/// mode, where macOS drops a line longer than 1024 bytes (MAX_CANON).
/// Gives whether it is reading so; false on the timeout, once the shell
/// has exited, or where that can't be told (Windows), at once.
pub fn term_ready(id: i64) -> Result<bool, String> {
    let Some(t) = get(id) else {
        return Ok(false);
    };
    let until = std::time::Instant::now() + READY_WAIT;
    loop {
        match line_mode(&t) {
            Some(false) => return Ok(true),
            None => return Ok(false),
            Some(true) => {}
        }
        if std::time::Instant::now() >= until {
            return Ok(false);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Whether a terminal's pty is in canonical (line) mode; None once the
/// shell has exited, or where it can't be told.
fn line_mode(t: &Term) -> Option<bool> {
    let master = t.master.lock().unwrap();
    let m = master.as_ref()?;
    #[cfg(unix)]
    {
        let fd = m.as_raw_fd()?;
        let mut tio = std::mem::MaybeUninit::<libc::termios>::uninit();
        // SAFETY: fd is the master's, open while we hold its lock, and
        // tcgetattr fills tio when it returns 0.
        if unsafe { libc::tcgetattr(fd, tio.as_mut_ptr()) } != 0 {
            return None;
        }
        let tio = unsafe { tio.assume_init() };
        Some(tio.c_lflag & libc::ICANON != 0)
    }
    #[cfg(not(unix))]
    {
        let _ = m;
        None
    }
}

pub fn term_resize(id: i64, cols: i64, rows: i64) -> Result<ResString, String> {
    let Some(t) = get(id) else {
        return Ok(err_str("no such terminal".into()));
    };
    let master = t.master.lock().unwrap();
    let Some(master) = master.as_ref() else {
        return Ok(err_str("terminal closed".into()));
    };
    let size = PtySize {
        rows: rows.clamp(1, u16::MAX as i64) as u16,
        cols: cols.clamp(1, u16::MAX as i64) as u16,
        ..PtySize::default()
    };
    // The pty signals SIGWINCH to its foreground job.
    Ok(match master.resize(size) {
        Ok(()) => ResString::Ok(s("")),
        Err(e) => err_str(format!("cannot resize the terminal: {e}")),
    })
}

pub fn term_kill(id: i64) -> Result<bool, String> {
    let Some(t) = terms().lock().unwrap().0.remove(&id) else {
        return Ok(false);
    };
    let _ = t.killer.lock().unwrap().kill();
    Ok(true)
}

/// Whether the server listens on a loopback address: terminals are offered
/// only then.
pub fn loopback(_n: i64) -> Result<bool, String> {
    let addr = super::http::addr();
    let host = addr.rsplit_once(':').map_or(addr, |(h, _)| h);
    Ok(super::ide_leaf::is_loopback(host))
}

// ---- Files, in lists ----

/// Lists the names of the files in dir, sorted; none if it isn't a
/// directory.
pub fn list_dir(dir: Str) -> Result<List<Str>, String> {
    let mut out: Vec<String> = std::fs::read_dir(&*dir)
        .map(|es| {
            es.flatten()
                .filter(|e| e.path().is_file())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    Ok(out.iter().map(|p| s(p)).collect())
}

/// Reads each of the files at paths; "" for one that can't be read.
pub fn read_all(paths: List<Str>) -> Result<List<Str>, String> {
    Ok(paths
        .iter()
        .map(|p| std::fs::read_to_string(&**p).unwrap_or_default().into())
        .collect())
}

// ---- Git ----

/// Runs git in dir: its output, if it succeeded.
fn git(dir: &str, args: &[&str]) -> Option<Vec<u8>> {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    out.status.success().then_some(out.stdout)
}

fn git_line(dir: &str, args: &[&str]) -> String {
    git(dir, args)
        .map(|o| String::from_utf8_lossy(&o).trim().to_string())
        .unwrap_or_default()
}

/// Finds the commit refs/worktree/base names in dir's worktree: what grove
/// sets an idea's, or a viewed pull request's, parent to; "" if it isn't
/// set, or dir isn't in a git worktree.
pub fn git_base(dir: Str) -> Result<Str, String> {
    Ok(s(&git_line(
        &dir,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            "refs/worktree/base^{commit}",
        ],
    )))
}

/// Finds the commit rev names, as its full id; "" if it names none.
pub fn git_resolve(dir: Str, rev: Str) -> Result<Str, String> {
    if rev.is_empty() || rev.starts_with('-') {
        return Ok(s(""));
    }
    Ok(s(&git_line(
        &dir,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{rev}^{{commit}}"),
        ],
    )))
}

/// Describes a commit in a line: its short id and subject.
pub fn git_describe(dir: Str, rev: Str) -> Result<Str, String> {
    if rev.is_empty() || rev.starts_with('-') {
        return Ok(s(""));
    }
    Ok(s(&git_line(
        &dir,
        &["log", "-1", "--format=%h %s", &rev, "--"],
    )))
}

/// Lists the files under dir at commit rev, relative to dir, sorted.
pub fn git_files(dir: Str, rev: Str) -> Result<List<Str>, String> {
    if rev.is_empty() || rev.starts_with('-') {
        return Ok(List::default());
    }
    let out = git(
        &dir,
        &["ls-tree", "-r", "-z", "--name-only", &rev, "--", "."],
    )
    .unwrap_or_default();
    let mut names: Vec<String> = out
        .split(|&b| b == 0)
        .filter(|x| !x.is_empty())
        .map(|x| String::from_utf8_lossy(x).into_owned())
        .collect();
    names.sort();
    Ok(names.iter().map(|p| s(p)).collect())
}

/// Lists the files under dir that differ between commit rev and the
/// working tree, untracked ones too (not ignored ones), relative to dir,
/// sorted. A rename is a deletion and an addition.
pub fn git_changed(dir: Str, rev: Str) -> Result<List<FileChange>, String> {
    if rev.is_empty() || rev.starts_with('-') {
        return Ok(List::default());
    }
    // Without the lock git takes to refresh its index: someone else may be
    // committing here.
    let run = |args: &[&str]| -> Vec<String> {
        git(&dir, &[&["--no-optional-locks"], args].concat())
            .unwrap_or_default()
            .split(|&b| b == 0)
            .filter(|x| !x.is_empty())
            .map(|x| String::from_utf8_lossy(x).into_owned())
            .collect()
    };
    let diff = run(&[
        "diff",
        "--name-status",
        "--no-renames",
        "--relative",
        "-z",
        &rev,
        "--",
        ".",
    ]);
    let mut all: std::collections::BTreeMap<String, &str> = diff
        .chunks_exact(2)
        .map(|c| {
            let status = match c[0].as_str() {
                "A" => "added",
                "D" => "deleted",
                _ => "changed",
            };
            (c[1].clone(), status)
        })
        .collect();
    for p in run(&[
        "ls-files",
        "--others",
        "--exclude-standard",
        "-z",
        "--",
        ".",
    ]) {
        // A repository of its own inside this one is listed as "dir/".
        if !p.ends_with('/') {
            // At the base, but no longer tracked: it's still here.
            let status = if all.contains_key(&p) {
                "changed"
            } else {
                "added"
            };
            all.insert(p, status);
        }
    }
    Ok(all
        .iter()
        .map(|(p, st)| FileChange {
            path: s(p),
            status: s(st),
        })
        .collect())
}

/// Reads each of the files at paths, relative to dir, at commit rev; ""
/// for one that isn't there.
pub fn git_show_all(dir: Str, rev: Str, paths: List<Str>) -> Result<List<Str>, String> {
    // One `git cat-file --batch` for them all, not a git for each: a
    // project has many.
    let none = || paths.iter().map(|_| s("")).collect();
    if rev.is_empty() || rev.starts_with('-') || paths.is_empty() {
        return Ok(none());
    }
    // cat-file takes paths from the top of the repository, not from dir.
    let Some(prefix) = git(&dir, &["rev-parse", "--show-prefix"]) else {
        return Ok(none());
    };
    let prefix = String::from_utf8_lossy(&prefix).trim().to_string();
    let specs: Vec<Option<String>> = paths
        .iter()
        .map(|p| top_path(&format!("{prefix}{p}")).map(|t| format!("{rev}:{t}")))
        .collect();
    // A line each; one that can't be read asks for "-", which is missing.
    if specs.iter().flatten().any(|x| x.contains('\n')) {
        return Ok(none());
    }
    let input: String = specs
        .iter()
        .flat_map(|x| [x.as_deref().unwrap_or("-"), "\n"])
        .collect();
    let Ok(mut child) = std::process::Command::new("git")
        .arg("-C")
        .arg(&*dir)
        .args(["cat-file", "--batch"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
    else {
        return Ok(none());
    };
    // Written from a thread, so a full stdout can't stall it.
    let mut stdin = child.stdin.take().unwrap();
    let writer = std::thread::spawn(move || {
        use std::io::Write;
        let _ = stdin.write_all(input.as_bytes());
    });
    let out = child
        .wait_with_output()
        .map(|o| o.stdout)
        .unwrap_or_default();
    let _ = writer.join();
    // Each answer: "<oid> <type> <size>\n<content>\n", or "<spec> missing\n".
    let mut at = 0;
    let mut texts = Vec::with_capacity(specs.len());
    for _ in &specs {
        let Some(nl) = out[at.min(out.len())..].iter().position(|&b| b == b'\n') else {
            texts.push(s(""));
            continue;
        };
        let head = String::from_utf8_lossy(&out[at..at + nl]).into_owned();
        at += nl + 1;
        let f: Vec<&str> = head.split(' ').collect();
        match (
            f.len(),
            f.get(1),
            f.get(2).and_then(|n| n.parse::<usize>().ok()),
        ) {
            (3, Some(&"blob"), Some(n)) if at + n <= out.len() => {
                texts.push(s(&String::from_utf8_lossy(&out[at..at + n])));
                at += n + 1;
            }
            (3, _, Some(n)) => {
                texts.push(s(""));
                at += n + 1;
            }
            _ => texts.push(s("")),
        }
    }
    Ok(texts.into_iter().collect())
}

// A path from the top of the repository with its "." and ".." segments
// resolved; None if it leaves the repository.
fn top_path(p: &str) -> Option<String> {
    let mut parts: Vec<&str> = vec![];
    for seg in p.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            x => parts.push(x),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

// ---- Sides of diffs ----

const SIDES_KEPT: usize = 4;

fn sides() -> &'static Mutex<Vec<(Str, DiffSide)>> {
    static SIDES: OnceLock<Mutex<Vec<(Str, DiffSide)>>> = OnceLock::new();
    SIDES.get_or_init(|| Mutex::new(vec![]))
}

/// Gets the side kept for key, if there is one.
pub fn side_get(key: Str) -> Result<MaybeSide, String> {
    let mut ss = sides().lock().unwrap();
    Ok(match ss.iter().position(|(k, _)| *k == key) {
        Some(i) => {
            let hit = ss.remove(i);
            ss.insert(0, hit.clone());
            MaybeSide::Some(hit.1)
        }
        None => MaybeSide::None,
    })
}

/// Keeps a side, dropping the least recently used past four.
pub fn side_put(key: Str, side: DiffSide) -> Result<bool, String> {
    let mut ss = sides().lock().unwrap();
    ss.retain(|(k, _)| *k != key);
    ss.insert(0, (key, side));
    ss.truncate(SIDES_KEPT);
    Ok(true)
}
