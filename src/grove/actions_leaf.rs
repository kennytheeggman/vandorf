//! The leaves of grove's actions (actions.sys): reading a worktree's
//! grove.toml, and putting what it says in the tree's JSON.

use super::grove_leaf::{field, jstr, obj};
use crate::vcc::types::*;

/// The actions there are, in the buttons' order.
const NAMES: [&str; 3] = ["build", "run", "test"];

/// Reads a grove.toml's [actions], each a name and its command, in the
/// buttons' order: build, run, test. An error for TOML that doesn't parse, a
/// table or an action it doesn't know, and a command that isn't one line of
/// text, since it's typed into a terminal, where a control character is a
/// key.
fn actions(text: &str) -> Result<Vec<(&'static str, String)>, String> {
    let t: toml::Table = text.parse().map_err(|e: toml::de::Error| e.to_string())?;
    if let Some(k) = t.keys().find(|k| *k != "actions") {
        return Err(format!("unknown key `{k}`, expected `[actions]`"));
    }
    let Some(v) = t.get("actions") else {
        return Ok(vec![]);
    };
    let xs = v.as_table().ok_or("`actions` must be a table, [actions]")?;
    if let Some(k) = xs.keys().find(|k| !NAMES.contains(&k.as_str())) {
        return Err(format!(
            "actions: unknown action `{k}`, expected `build`, `run` or `test`"
        ));
    }
    let mut out = vec![];
    for name in NAMES {
        let Some(v) = xs.get(name) else { continue };
        let cmd = v
            .as_str()
            .ok_or_else(|| format!("actions.{name} must be a string, a command"))?
            .trim();
        if cmd.is_empty() {
            return Err(format!(
                "actions.{name} is empty: give it a command, or leave it out"
            ));
        }
        if cmd.chars().any(char::is_control) {
            return Err(format!(
                "actions.{name} must be one line, with no tabs or other control characters"
            ));
        }
        out.push((name, cmd.to_string()));
    }
    Ok(out)
}

fn worktree(node: &Json) -> &str {
    match field(node, "worktree") {
        Some(Json::Str(w)) => w,
        _ => "",
    }
}

fn nodes(tree: &Json) -> &[Json] {
    match field(tree, "ideas") {
        Some(Json::Arr(xs)) => xs,
        _ => &[],
    }
}

/// The worktrees in the tree's JSON (TreeJson).
pub fn tree_worktrees(tree: Json) -> Result<List<Str>, String> {
    Ok(nodes(&tree)
        .iter()
        .map(worktree)
        .filter(|w| !w.is_empty())
        .map(Str::from)
        .collect())
}

/// The tree's JSON with each node's actions, from its worktree's grove.toml
/// (Actions.Files): actions ([{name, cmd}]) for one that has a file, and
/// actionsError, saying why, for one whose file is wrong.
pub fn with_actions(tree: Json, files: Map<Str, ResString>) -> Result<Json, String> {
    let add = |node: &Json| -> Json {
        let (Json::Obj(fs), Some(file)) = (node, files.get(worktree(node))) else {
            return node.clone();
        };
        let read = match file {
            ResString::Ok(text) => actions(text),
            ResString::Err(e) => Err(e.msg.to_string()),
        };
        let (key, value) = match read {
            Ok(xs) => (
                "actions",
                Json::Arr(
                    xs.iter()
                        .map(|(name, cmd)| obj(vec![("name", jstr(name)), ("cmd", jstr(cmd))]))
                        .collect(),
                ),
            ),
            Err(e) => (
                "actionsError",
                jstr(&format!("grove.toml: {}", e.trim_end())),
            ),
        };
        let more = JsonField {
            key: key.into(),
            value,
        };
        Json::Obj(fs.iter().cloned().chain([more]).collect())
    };
    let ideas = Json::Arr(nodes(&tree).iter().map(add).collect());
    Ok(match &tree {
        Json::Obj(fs) => Json::Obj(
            fs.iter()
                .map(|f| match &*f.key {
                    "ideas" => JsonField {
                        key: f.key.clone(),
                        value: ideas.clone(),
                    },
                    _ => f.clone(),
                })
                .collect(),
        ),
        _ => tree,
    })
}
