//! 版 16 → 版 17: デバイスの種類に、ノートを加工するもの (`scale`・`chord`・`arpeggiator`) が増えた。
//!
//! 版 16 のファイルは、そのまま版 17 のファイルでもあるので、何も書き換えない。版を上げる理由も、版 16 と書いてあるのに新しい種類の
//! デバイスがあるファイルを断る理由も、[`super::v7_to_v8`] と同じ。

use serde_json::Value;

use super::{Refusal, Step};
use crate::kinds;

pub const STEP: Step = Step {
    from: 16,
    check: Some(check),
    run: |_| {},
};

fn check(session: &Value) -> Result<(), Refusal> {
    kinds::refuse(session, &["scale", "chord", "arpeggiator"])
}
