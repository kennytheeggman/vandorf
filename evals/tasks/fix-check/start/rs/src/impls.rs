use crate::app::types::*;

pub fn itoa(n: i64) -> Result<Str, String> {
    Ok(n.to_string().into())
}

pub fn sum(xs: List<i64>) -> Result<i64, String> {
    Ok(xs.iter().sum())
}
