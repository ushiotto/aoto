//! 版 14 → 版 15: デバイスの種類に、コンプレッサー (`compressor`) とリミッター (`limiter`) が増えた。
//!
//! 版 14 のファイルは、そのまま版 15 のファイルでもあるので、何も書き換えない。版を上げる理由も、版 14 と書いてあるのに新しい種類の
//! デバイスがあるファイルを断る理由も、[`super::v7_to_v8`] と同じ。鍵の書き換え (`key`) も版 15 で増えた変更だが、それが指す
//! コンプレッサーは、いまのチェーンか履歴に必ずあるので、種類だけを見ればよい。

use serde_json::Value;

use super::{Refusal, Step};
use crate::kinds;

pub const STEP: Step = Step {
    from: 14,
    check: Some(check),
    run: |_| {},
};

fn check(session: &Value) -> Result<(), Refusal> {
    kinds::refuse(session, &["compressor", "limiter"])
}
