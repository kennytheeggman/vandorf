use crate::app::types::*;

pub fn itoa(n: i64) -> Result<Str, String> {
    Ok(n.to_string().into())
}

pub fn tokens(text: Str) -> Result<List<Token>, String> {
    Ok(text
        .split_whitespace()
        .map(|t| match (t.parse(), t) {
            (Ok(n), _) => Token::Number(n),
            (_, "+" | "-" | "*" | "/") => Token::Op(t.into()),
            _ => Token::Unknown(t.into()),
        })
        .collect())
}

pub fn push(stack: List<i64>, n: i64) -> Result<List<i64>, String> {
    Ok(stack.iter().copied().chain([n]).collect())
}

pub fn drop_two(stack: List<i64>) -> Result<List<i64>, String> {
    Ok(stack[..stack.len() - 2].iter().copied().collect())
}
