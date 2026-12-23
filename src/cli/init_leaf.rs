//! Leaves of `vcc init` (init.sys): a new project's vandorf.toml, and
//! AGENTS.md's vandorf section.

use crate::vcc::types::*;

const SECTION: &str = include_str!("agents_section.md");
const BEGIN: &str = "<!-- vandorf:begin";
const END: &str = "<!-- vandorf:end -->";

/// A new project's vandorf.toml, named after its directory.
pub fn starter_manifest(root: Str) -> Result<Str, String> {
    let name = root.rsplit('/').find(|s| !s.is_empty()).unwrap_or("app");
    // A JSON string is a TOML one too.
    let name = serde_json::Value::String(name.into());
    Ok(format!(
        r#"# A vandorf project: vcc help language says what goes here.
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
