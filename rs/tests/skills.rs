//! The guide and the skills for agents (../skills): every ```sys example in
//! them is a whole program that vcc accepts, or, when it starts with
//! `// error: <text>`, one it refuses with just that error.

use std::path::{Path, PathBuf};
use std::process::Command;

/// The .md files under dir.
fn markdown(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            markdown(&p, out);
        } else if p.extension().is_some_and(|x| x == "md") {
            out.push(p);
        }
    }
}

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

#[test]
fn examples_do_what_they_say() {
    let mut files = Vec::new();
    markdown(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../skills"), &mut files);
    let dir = std::env::temp_dir().join(format!("vcc-skills-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("vandorf.toml"), "[project]\nname = \"t\"\nsources = [\".\"]\n").unwrap();
    let (mut right, mut wrong, mut bad) = (0, 0, Vec::new());
    for f in &files {
        for (line, src) in examples(&std::fs::read_to_string(f).unwrap()) {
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
                bad.push(format!("{}:{line}: {got:?}", f.display()));
            }
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    // Both kinds were found.
    assert!(right > 10 && wrong > 10, "{right} right, {wrong} wrong");
}

#[test]
fn skills_have_a_name_and_a_description() {
    let skills = Path::new(env!("CARGO_MANIFEST_DIR")).join("../skills");
    for e in std::fs::read_dir(skills).unwrap() {
        let dir = e.unwrap().path();
        let text = std::fs::read_to_string(dir.join("SKILL.md")).unwrap();
        let name = dir.file_name().unwrap().to_str().unwrap();
        assert!(text.starts_with(&format!("---\nname: {name}\ndescription: ")), "{name}");
    }
}
