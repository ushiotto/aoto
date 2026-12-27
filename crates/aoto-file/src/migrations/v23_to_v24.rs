//! 版 23 → 版 24: オーディオクリップが、ワープ (`warp`) を持てる。
//!
//! 版 23 のファイルは、そのまま版 24 のファイルになる: ワープのないクリップは、JSON も同じで、同じ音に鳴る。
//! 版 23 と名乗るのにワープを持つファイルは断る ([`check`]): 版 23 の aoto が書いたものではない。

use serde_json::Value;

use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 23,
    check: Some(check),
    run: |_| {},
};

/// `value` の中 (いまのクリップにも、履歴にも) の、ワープを持つオーディオクリップの場所。
fn warped(value: &Value, at: &str) -> Option<String> {
    match value {
        Value::Object(fields) => {
            if fields.contains_key("loop_fade_ms") && fields.contains_key("warp") {
                return Some(format!("{at}/warp"));
            }
            let mut fields = fields.iter();
            fields.find_map(|(name, field)| warped(field, &format!("{at}/{name}")))
        }
        Value::Array(items) => {
            let mut items = items.iter().enumerate();
            items.find_map(|(index, item)| warped(item, &format!("{at}/{index}")))
        }
        _ => None,
    }
}

fn check(session: &Value) -> Result<(), Refusal> {
    warped(session, "").map_or(Ok(()), |at| Err(Refusal::UnknownField(at)))
}
