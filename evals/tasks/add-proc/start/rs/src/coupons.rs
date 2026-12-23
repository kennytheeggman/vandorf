use crate::app::types::*;

/// The percentage a coupon takes off, if there's one with this code.
pub fn find(code: Str) -> Result<MaybePercent, String> {
    Ok(match &*code {
        "TEN" => MaybePercent::Some(10),
        "THIRD" => MaybePercent::Some(33),
        _ => MaybePercent::None,
    })
}
