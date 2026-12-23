use crate::app::types::*;

/// The text of the file at path, or Missing if there's none.
pub fn read(path: Str) -> Result<MaybeText, String> {
    match std::fs::read_to_string(&*path) {
        Ok(text) => Ok(MaybeText::Text(text.into())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(MaybeText::Missing),
        Err(e) => Err(format!("{path}: {e}")),
    }
}
