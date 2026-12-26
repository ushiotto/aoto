//! 版 18 → 版 19: デバイスの種類に、ノートを加工するもの (`scale`・`chord`・`arpeggiator`) が増えた。
//!
//! 版 18 のファイルは、そのまま版 19 のファイルでもあるので、何も書き換えない。版を上げる理由も、版 18 と書いてあるのに新しい種類の
//! デバイスがあるファイルを断る理由も、[`super::v7_to_v8`] と同じ。

use serde_json::Value;

use super::{Refusal, Step};
use crate::kinds;

pub const STEP: Step = Step {
    from: 18,
    check: Some(check),
    run: |_| {},
};

fn check(session: &Value) -> Result<(), Refusal> {
    kinds::refuse(session, &["scale", "chord", "arpeggiator"])
}
