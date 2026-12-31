//! 版 47 → 版 48: ウェーブテーブルの音源が、音声ファイルから作った表 (`own`) を選べ、そのファイル (`table`) を覚える。
//!
//! 音源のデバイスは、どの種類を選んでいても `table` を持つ。前の版のファイルにはないので、いまのチェーンと履歴のすべての音源に、
//! 「選んでいない」(`null`) を書き込む。ほかは 1 つも書き換えない。
//!
//! 書き換える前に ([`check`])、版 47 にない形 (`table`、その変更、`own` を選んだ音源と変更) があれば断る: 読み飛ばすと、違う音になる。

use serde_json::{Map, Value};

use super::v12_to_v13::each_source;
use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 47,
    check: Some(check),
    run: |session| {
        each_source(session, &mut |_, device| {
            if let Value::Object(fields) = device {
                fields.insert("table".to_owned(), Value::Null);
            }
        });
    },
};

/// 版 48 で増えたものを持つか。`before` と `after` は、名前の書き換えにもある。名前は、何と付けてあってもよい。
fn is_new(fields: &Map<String, Value>) -> bool {
    let own = |key: &str| fields.get(key).and_then(Value::as_str).unwrap_or_default();
    let chosen = own("param") == "wt_table" && [own("before"), own("after")].contains(&"own");
    chosen
        || own("wt_table") == "own"
        || own("type") == "table"
        || (own("kind") == "instrument" && fields.contains_key("table"))
}

fn has_own_table(value: &Value) -> bool {
    match value {
        Value::Object(fields) => is_new(fields) || fields.values().any(has_own_table),
        Value::Array(items) => items.iter().any(has_own_table),
        _ => false,
    }
}

fn check(session: &Value) -> Result<(), Refusal> {
    if has_own_table(session) {
        return Err(Refusal::Shape(
            "a synth plays a wavetable made from a file, which that version cannot do".to_owned(),
        ));
    }
    Ok(())
}
