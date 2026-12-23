use crate::app::types::*;

/// The words and numbers of the title: runs of letters, in lower case, and
/// runs of the digits 0 to 9.
pub fn parts(title: Str) -> Result<List<Part>, String> {
    let mut out: Vec<String> = vec![];
    let mut last = ' ';
    for c in title.chars() {
        let kind = |c: char| if c.is_ascii_digit() { 1 } else if c.is_alphabetic() { 2 } else { 0 };
        if kind(c) != 0 {
            if kind(c) != kind(last) {
                out.push(String::new());
            }
            out.last_mut().unwrap().extend(c.to_lowercase());
        }
        last = c;
    }
    out.iter()
        .map(|p| {
            if p.starts_with(|c: char| c.is_ascii_digit()) {
                p.parse().map(Part::Number).map_err(|_| format!("{p} is too large"))
            } else {
                Ok(Part::Word(p.as_str().into()))
            }
        })
        .collect()
}

/// The parts, joined with dashes.
pub fn join(parts: List<Part>) -> Result<Str, String> {
    let all: Vec<String> = parts
        .iter()
        .map(|p| match p {
            Part::Word(w) => w.to_string(),
            Part::Number(n) => n.to_string(),
        })
        .collect();
    Ok(all.join("-").into())
}

pub fn numbered(slug: Str, n: i64) -> Result<Str, String> {
    Ok(format!("{slug}-{n}").into())
}
