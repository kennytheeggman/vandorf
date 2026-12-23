use crate::app::types::*;
use std::sync::Mutex;

static NOTES: Mutex<Vec<Note>> = Mutex::new(vec![]);

/// Keeps a note with this text.
pub fn add(text: Str) -> Result<Note, String> {
    let mut notes = NOTES.lock().unwrap();
    let note = Note { id: notes.len() as i64 + 1, text };
    notes.push(note.clone());
    Ok(note)
}

/// Every note, in the order they were added.
pub fn all() -> Result<List<Note>, String> {
    Ok(NOTES.lock().unwrap().iter().cloned().collect())
}
