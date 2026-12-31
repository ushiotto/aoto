//! 保存する中身を、JSON で見る、テストの道具。

use aoto_core::Session;
use aoto_file::format::encode;
use serde_json::{json, Value};

/// 保存すると書かれるもの。
pub fn json_of(session: &Session) -> Value {
    serde_json::from_str(&encode(session).expect("encode")).expect("json")
}

/// 履歴のない、`file` の写し。
pub fn without_history(file: &Value) -> Value {
    let mut bare = file.clone();
    for side in ["undo", "redo"] {
        bare["payload"]["history"][side] = json!([]);
    }
    bare
}
