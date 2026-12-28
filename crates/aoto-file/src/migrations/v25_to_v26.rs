//! 版 25 → 版 26: デバイスの種類に、コーラス (`chorus`) が増えた。
//!
//! 版 25 のファイルは、そのまま版 26 のファイルでもあるので、何も書き換えない。版を上げる理由も、版 25 と書いてあるのに新しい種類の
//! デバイスがあるファイルを断る理由も、[`super::v7_to_v8`] と同じ。

use serde_json::Value;

use super::{Refusal, Step};
use crate::kinds;

pub const STEP: Step = Step {
    from: 25,
    check: Some(check),
    run: |_| {},
};

fn check(session: &Value) -> Result<(), Refusal> {
    kinds::refuse(session, &["chorus"])
}
