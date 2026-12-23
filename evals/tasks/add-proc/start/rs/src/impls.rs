use crate::app::types::*;

pub fn times(name: Str, count: i64) -> Result<Str, String> {
    Ok(format!("{count} x {name}").into())
}
