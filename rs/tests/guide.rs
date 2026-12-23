//! The guide to writing vandorf (`vcc help language`): every ```sys example in
//! it is a whole program that vcc accepts, or, when it starts with
//! `// error: <text>`, one it refuses with just that error.

use std::path::Path;
use std::process::Command;

/// text's ```sys blocks, each with the line it starts on.
fn examples(text: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut open: Option<(usize, String)> = None;
    for (i, line) in text.lines().enumerate() {
        match (&mut open, line.trim()) {
            (None, "```sys") => open = Some((i + 1, String::new())),
            (Some(_), "```") => out.extend(open.take()),
            (Some((_, src)), _) => *src += &format!("{line}\n"),
            _ => {}
        }
    }
    assert!(open.is_none(), "a ```sys block isn't closed");
    out
}

/// The messages of the errors vcc finds in src.
fn errors(dir: &Path, src: &str) -> Vec<String> {
    std::fs::write(dir.join("a.sys"), src).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_vcc")).args(["check", "--json", "-C"]).arg(dir).output().unwrap();
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    report["errors"].as_array().unwrap().iter().map(|e| e["message"].as_str().unwrap().to_string()).collect()
}

/// What vcc prints, and whether it succeeds.
fn vcc(args: &[&str]) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_vcc")).args(args).current_dir(std::env::temp_dir()).output().unwrap();
    (out.status.success(), String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr))
}

#[test]
fn examples_do_what_they_say() {
    let (ok, guide) = vcc(&["help", "language"]);
    assert!(ok && guide.starts_with("# Writing vandorf\n"), "{guide}");
    let dir = std::env::temp_dir().join(format!("vcc-guide-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("vandorf.toml"), "[project]\nname = \"t\"\nsources = [\".\"]\n").unwrap();
    let (mut right, mut wrong, mut bad) = (0, 0, Vec::new());
    for (line, src) in examples(&guide) {
        let got = errors(&dir, &src);
        let ok = match src.trim_start().strip_prefix("// error: ") {
            Some(rest) => {
                wrong += 1;
                !got.is_empty() && got.iter().all(|g| g.contains(rest.lines().next().unwrap()))
            }
            None => {
                right += 1;
                got.is_empty()
            }
        };
        if !ok {
            bad.push(format!("line {line}: {got:?}"));
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    // Both kinds were found.
    assert!(right > 10 && wrong > 10, "{right} right, {wrong} wrong");
}

#[test]
fn agents_can_find_it_and_read_it_whole() {
    // Their shells cut long output, Claude Code's at 30,000 characters.
    let (_, guide) = vcc(&["help", "language"]);
    assert!(guide.chars().count() < 30_000, "{}", guide.chars().count());
    // Its links go to its own headings.
    for link in guide.split("](#").skip(1) {
        let to = link.split(')').next().unwrap();
        assert!(guide.lines().any(|l| l.starts_with('#') && l.trim_start_matches(['#', ' ']).to_lowercase().replace(' ', "-") == to), "{to}");
    }
    // The usage leads to it, and nothing else has a topic.
    assert!(vcc(&["help"]).1.contains("vcc help language"));
    let (ok, out) = vcc(&["help", "grammar"]);
    assert!(!ok && out.contains("no help on grammar, only on language"), "{out}");
}
