use crate::app::types::*;

pub fn words(text: Str) -> Result<List<Str>, String> {
    Ok(text.split_whitespace().map(|w| Str::from(w.to_lowercase())).collect())
}

/// The counts as word=count, the highest first, then alphabetically.
pub fn show(counts: Map<Str, i64>) -> Result<Str, String> {
    let mut all: Vec<_> = counts.iter().collect();
    all.sort_by_key(|(w, n)| (-**n, (*w).clone()));
    Ok(all.iter().map(|(w, n)| format!("{w}={n}")).collect::<Vec<_>>().join(" ").into())
}
