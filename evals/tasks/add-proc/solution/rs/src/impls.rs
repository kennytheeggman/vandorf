use crate::app::types::*;

pub fn times(name: Str, count: i64) -> Result<Str, String> {
    Ok(format!("{count} x {name}").into())
}

pub fn sum(xs: List<i64>) -> Result<i64, String> {
    Ok(xs.iter().sum())
}
