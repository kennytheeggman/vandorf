//! Implementations of the Npm interface (acp.sys): the copies grove keeps of
//! the npm packages agents run from, so starting one needs no npx.
//!
//! <cache>/grove/agents/<package>/<version>/ is a version, installed by npm;
//! `current` beside them names the one to run. A new version is installed
//! under another name and moved into place, then `current` is replaced, so
//! none is ever seen half there. A grove that runs a version holds a shared
//! lock on its `in-use` file, and only one no one holds is removed.

use crate::vcc::types::*;
use serde_json::Value;
use std::collections::HashMap;
use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// How long before npm is asked again whether there's a newer version.
const ASK_EVERY: Duration = Duration::from_secs(60 * 60);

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

/// A package's name and the exact version it's named at, if it is.
fn split(package: &str) -> (&str, Option<&str>) {
    match package.rfind('@') {
        Some(i) if i > 0 => (&package[..i], Some(&package[i + 1..])),
        _ => (package, None),
    }
}

/// Where a package's versions are kept.
fn home(package: &str) -> Option<PathBuf> {
    let cache = std::env::var_os("XDG_CACHE_HOME")
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join(".cache")))?;
    let dir = cache.join("grove").join("agents");
    Some(dir.join(package.replace('/', "+")))
}

/// The program an installed version has for npx to run: its only one, or
/// the one named as the package is.
fn program_in(version: &Path, name: &str) -> Option<PathBuf> {
    let modules = version.join("node_modules");
    let text = std::fs::read_to_string(modules.join(name).join("package.json")).ok()?;
    let manifest: Value = serde_json::from_str(&text).ok()?;
    let short = name.rsplit('/').next()?;
    let bin = match &manifest["bin"] {
        Value::String(_) => short,
        Value::Object(m) if m.len() == 1 => m.keys().next()?,
        Value::Object(m) if m.contains_key(short) => short,
        _ => return None,
    };
    let path = modules.join(".bin").join(bin);
    path.is_file().then_some(path)
}

fn current(home: &Path) -> Option<String> {
    let v = std::fs::read_to_string(home.join("current")).ok()?;
    let v = v.trim();
    (!v.is_empty() && !v.contains(['/', '\\'])).then(|| v.to_string())
}

fn open_lock(path: &Path) -> std::io::Result<File> {
    File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
}

/// The path of the program grove's copy of a package has, as npx would
/// pick it, that version kept from being removed while grove runs; ""
/// without a copy, or on Windows.
pub fn program(package: Str) -> Result<Str, String> {
    static USED: OnceLock<Mutex<HashMap<PathBuf, File>>> = OnceLock::new();
    let find = || -> Option<PathBuf> {
        if cfg!(windows) || package.is_empty() {
            return None;
        }
        let home = home(&package)?;
        let version = home.join(current(&home)?);
        let mut used = USED.get_or_init(Default::default).lock().unwrap();
        if !used.contains_key(&version) {
            // Not made if it isn't there: a version always has it.
            let lock = File::options()
                .write(true)
                .open(version.join("in-use"))
                .ok()?;
            lock.try_lock_shared().ok()?;
            used.insert(version.clone(), lock);
        }
        program_in(&version, split(&package).0)
    };
    Ok(find().map_or_else(Str::default, |p| p.to_string_lossy().as_ref().into()))
}

/// Runs npm in dir, giving its output, or why it failed.
fn npm(dir: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new("npm")
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("cannot run npm: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        let why = String::from_utf8_lossy(&out.stderr);
        Err(format!("npm {}: {}", args[0], why.trim()))
    }
}

/// Brings grove's copy of a package up to date with npm: its latest
/// version, or the exact one it's named at, for the next process started.
/// Looks at most once an hour. Removes versions no grove uses any more.
/// Gives what it did.
pub fn refresh(package: Str) -> Result<ResString, String> {
    static ASKED: OnceLock<Mutex<HashMap<String, Instant>>> = OnceLock::new();
    if cfg!(windows) || package.is_empty() {
        return Ok(ResString::Ok("nothing to keep".into()));
    }
    {
        let mut asked = ASKED.get_or_init(Default::default).lock().unwrap();
        if asked
            .get(&*package)
            .is_some_and(|t| t.elapsed() < ASK_EVERY)
        {
            return Ok(ResString::Ok("looked lately".into()));
        }
        asked.insert(package.to_string(), Instant::now());
    }
    Ok(match update(&package) {
        Ok(did) => ResString::Ok(did.into()),
        Err(e) => {
            eprintln!("grove: cannot update its copy of {package}: {e}");
            err_str(e)
        }
    })
}

fn update(package: &str) -> Result<String, String> {
    let home = home(package).ok_or("no home directory to keep it in")?;
    let io = |what: &str, e: std::io::Error| format!("cannot {what} in {}: {e}", home.display());
    std::fs::create_dir_all(&home).map_err(|e| io("make a directory", e))?;
    // One grove at a time; the lock goes with the file, or with grove.
    let lock = open_lock(&home.join("lock")).map_err(|e| io("make a lock", e))?;
    match lock.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => return Ok("another grove is at it".into()),
        Err(TryLockError::Error(e)) => return Err(io("lock", e)),
    }
    let (name, exact) = split(package);
    let version = match exact {
        Some(v) => v.to_string(),
        None => npm(&home, &["view", name, "version"])?,
    };
    if version.is_empty() || version.contains(['/', '\\', '\n']) || version.starts_with('.') {
        return Err(format!("npm gave no version for {name}: {version:?}"));
    }
    let there = home.join(&version);
    let did = if program_in(&there, name).is_some() {
        format!("{version} is there")
    } else {
        let new = home.join("new");
        let _ = std::fs::remove_dir_all(&new);
        std::fs::create_dir(&new).map_err(|e| io("make a directory", e))?;
        let at = format!("{name}@{version}");
        let prefix = new.to_string_lossy();
        npm(
            &new,
            &[
                "install",
                "--prefix",
                &prefix,
                "--no-audit",
                "--no-fund",
                &at,
            ],
        )?;
        program_in(&new, name).ok_or_else(|| format!("{at} has no program to run"))?;
        File::create(new.join("in-use")).map_err(|e| io("make a file", e))?;
        let _ = std::fs::remove_dir_all(&there);
        std::fs::rename(&new, &there).map_err(|e| io("move a version", e))?;
        format!("installed {version}")
    };
    if current(&home).as_deref() != Some(&*version) {
        let next = home.join("current.new");
        std::fs::write(&next, &version)
            .and_then(|_| std::fs::rename(&next, home.join("current")))
            .map_err(|e| io("write current", e))?;
    }
    for old in std::fs::read_dir(&home).into_iter().flatten().flatten() {
        let dir = old.path();
        if dir == there || !dir.is_dir() {
            continue;
        }
        if let Ok(f) = open_lock(&dir.join("in-use")) {
            // Held while it goes, so no grove takes it up meanwhile.
            if f.try_lock().is_ok() {
                let _ = std::fs::remove_dir_all(&dir);
            }
        }
    }
    Ok(did)
}
