//! Leaves of `vcc init` (init.sys): the guide and skills it installs, its
//! record of them, and AGENTS.md's vandorf section.

use crate::vcc::types::*;
use std::collections::BTreeMap;

/// A skill's file, embedded, at the path it's installed at.
macro_rules! skill {
    ($file:literal) => {
        (
            concat!(".claude/skills/", $file),
            include_str!(concat!("../../skills/", $file)),
        )
    };
}

const SKILLS: [(&str, &str); 9] = [
    skill!("vandorf/SKILL.md"),
    skill!("vandorf/language.md"),
    skill!("vandorf/idioms.md"),
    skill!("vandorf/projects.md"),
    skill!("vandorf-add-proc/SKILL.md"),
    skill!("vandorf-extract-proc/SKILL.md"),
    skill!("vandorf-add-route/SKILL.md"),
    skill!("vandorf-fix-check/SKILL.md"),
    skill!("vandorf-add-backend/SKILL.md"),
];

const SECTION: &str = include_str!("agents_section.md");
const BEGIN: &str = "<!-- vandorf:begin";
const END: &str = "<!-- vandorf:end -->";

/// The guide and the skills, as installed: .claude/skills/<skill>/<file>.
pub fn shipped_files(_n: i64) -> Result<List<Shipped>, String> {
    Ok(SKILLS
        .iter()
        .map(|(p, t)| Shipped {
            path: (*p).into(),
            text: (*t).into(),
        })
        .collect())
}

/// Where the record of installed files is, in the project.
pub fn record_path(_n: i64) -> Result<Str, String> {
    Ok(".claude/skills/vandorf/installed.json".into())
}

/// Reads the record: each installed file's path, and a hash of the text it
/// was installed with. Empty if it isn't one.
pub fn parse_record(text: Str) -> Result<Map<Str, Str>, String> {
    let m: BTreeMap<String, String> = serde_json::from_str(&text).unwrap_or_default();
    Ok(m.into_iter()
        .map(|(k, v)| (Str::from(k), Str::from(v)))
        .collect())
}

/// Writes the record, as JSON.
pub fn record_text(record: Map<Str, Str>) -> Result<Str, String> {
    let m: BTreeMap<&str, &str> = record.iter().map(|(k, v)| (&**k, &**v)).collect();
    let text = serde_json::to_string_pretty(&m).map_err(|e| e.to_string())?;
    Ok(format!("{text}\n").into())
}

/// A hash of text, telling a changed file from one that isn't. Line endings
/// don't count.
pub fn text_hash(text: Str) -> Result<Str, String> {
    // FNV-1a: the standard library's hash may change between Rust versions,
    // and the record outlives this vcc.
    let hash = text
        .replace("\r\n", "\n")
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
        });
    Ok(format!("{hash:016x}").into())
}

/// The recorded paths this vcc doesn't install.
pub fn dropped(record: Map<Str, Str>, files: List<Shipped>) -> Result<List<Str>, String> {
    Ok(record
        .keys()
        .filter(|p| !files.iter().any(|f| f.path == **p))
        .cloned()
        .collect())
}

pub fn dropped_notes(paths: List<Str>) -> Result<List<Str>, String> {
    Ok(paths
        .iter()
        .map(|p| format!("vcc no longer has {p}: its copy here can be deleted").into())
        .collect())
}

/// A new project's vandorf.toml, named after its directory.
pub fn starter_manifest(root: Str) -> Result<Str, String> {
    let name = root.rsplit('/').find(|s| !s.is_empty()).unwrap_or("app");
    // A JSON string is a TOML one too.
    let name = serde_json::Value::String(name.into());
    Ok(format!(
        r#"# A vandorf project: .claude/skills/vandorf/projects.md says what goes here.
[project]
name = {name}
sources = ["sys"]            # where the .sys files are

# What to generate, one or both. The crate and the Go module are yours to make.
#
# [rust]
# out = "rs/src/app"         # a module of the crate in rs/: `pub mod app;` in its lib.rs
# post = ["cargo build --manifest-path rs/Cargo.toml"]
# test = ["cargo test --manifest-path rs/Cargo.toml"]
#
# [go]
# out = "go/app"             # a package of the module in go/
# post = ["go build -C ./go ./..."]
# test = ["go test -C ./go ./..."]
#
# [bin.main]                 # an executable
# entry = "Main"             # the proc it runs
"#
    )
    .into())
}

/// The vandorf section of AGENTS.md, between its markers.
pub fn agents_section(_n: i64) -> Result<Str, String> {
    Ok(SECTION.into())
}

/// Finds the vandorf section in a file's text and compares it with this
/// vcc's.
pub fn section_in(text: Str) -> Result<GuideSection, String> {
    let Some(at) = text.find(BEGIN) else {
        return Ok(GuideSection::Missing);
    };
    let Some(len) = text[at..].find(END) else {
        return Ok(GuideSection::Broken);
    };
    let end = at + len + END.len();
    let ours = SECTION.trim_end();
    if text[at..end].replace("\r\n", "\n") == ours {
        return Ok(GuideSection::Current);
    }
    Ok(GuideSection::Outdated(
        format!("{}{ours}{}", &text[..at], &text[end..]).into(),
    ))
}

/// Adds the vandorf section to the end of a file's text, a blank line after
/// what's there.
pub fn append_section(text: Str) -> Result<Str, String> {
    let gap = match &*text {
        "" => "",
        t if t.ends_with("\n\n") => "",
        t if t.ends_with('\n') => "\n",
        _ => "\n\n",
    };
    Ok(format!("{text}{gap}{SECTION}").into())
}

/// Whether CLAUDE.md brings in AGENTS.md, or has the section itself.
pub fn reads_agents(text: Str) -> Result<bool, String> {
    Ok(["@AGENTS.md", "@./AGENTS.md", BEGIN]
        .iter()
        .any(|s| text.contains(s)))
}

/// The lines to print: these notes, or that there was nothing to do.
pub fn note_lines(xs: List<Str>) -> Result<Str, String> {
    Ok(if xs.is_empty() {
        "up to date".into()
    } else {
        xs.join("\n").into()
    })
}
