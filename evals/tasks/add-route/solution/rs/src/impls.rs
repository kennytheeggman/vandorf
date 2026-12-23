use crate::app::types::*;

/// The notes whose text contains word, in any case.
pub fn having(notes: List<Note>, word: Str) -> Result<List<Note>, String> {
    let word = word.to_lowercase();
    Ok(notes.iter().filter(|n| n.text.to_lowercase().contains(&word)).cloned().collect())
}
