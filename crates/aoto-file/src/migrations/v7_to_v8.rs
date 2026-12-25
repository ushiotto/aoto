//! 版 7 → 版 8: デバイスの種類に、EQ (`eq`) とサチュレーター (`saturator`) が増えた。
//!
//! 版 7 のファイルは、そのまま版 8 のファイルでもあるので、何も書き換えない。版を上げるのは、逆向きのため: 新しい種類の
//! デバイスを持つファイルを、版 7 までの aoto が「知らない版」として断れるように (版が同じだと、壊れたファイルに見える)。
//!
//! 版 7 と書いてあるのに新しい種類のデバイスがあれば ([`check`])、版 7 の aoto が書いたものではないので断る。

use serde_json::Value;

use super::{Refusal, Step};
use crate::kinds;

pub const STEP: Step = Step {
    from: 7,
    check: Some(check),
    run: |_| {},
};

/// 版 8 で増えた、デバイスの種類。
const NEW_KINDS: [&str; 2] = ["eq", "saturator"];

fn check(session: &Value) -> Result<(), Refusal> {
    kinds::refuse(session, &NEW_KINDS)
}
