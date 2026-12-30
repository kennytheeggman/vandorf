//! The leaf of `vcc init` (init.sys): a new project's vandorf.toml.

use crate::vcc::types::*;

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
# A func names its implementation in each by the table's name:
#   func F(n: int): int = rust: "../rs/src/impls.rs:f", go: "../go/app/impl.go:F";
# With only one of them, the name can be left out.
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
