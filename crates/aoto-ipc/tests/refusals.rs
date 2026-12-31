//! コマンドが通らなかった理由 ([`aoto_core::CommandError`]) が、データのまま、CLI と画面に届くこと。
//!
//! 画面は、このデータから日本語の文を作る。読み戻せない理由が 1 つでもあると、頼んだ側には、断られたことも分からない。

#![cfg(test)]

#[path = "refusals/samples.rs"]
mod samples;

use std::collections::BTreeSet;
use std::path::Path;

use aoto_core::{CommandError, LfoError, LfoRate, ParamError, ParamId, ParamValue, WarpError};
use aoto_ipc::{Failure, Refusal, Response};
use proptest::prelude::*;
use serde_json::{json, Value};

/// ソケットを渡して、受け取ったもの。
fn over_the_wire(why: &CommandError) -> Failure {
    let sent = Response::Error(Failure::Rejected {
        message: why.to_string(),
        why: Some(Box::new(why.clone())),
    });
    let line = serde_json::to_string(&sent).expect("write");
    match serde_json::from_str(&line) {
        Ok(Response::Error(failure)) => failure,
        other => panic!("{why:?} did not come back: {other:?}\n{line}"),
    }
}

/// `why` が、CLI にも画面にも、そのまま届く。数でないもの (NaN) は自分とも等しくないので、書き出した形で比べる。
fn arrives(why: &CommandError) {
    let failure = over_the_wire(why);
    let refusal = Refusal::from(&failure);
    assert_eq!(failure.to_string(), why.to_string());
    let text = serde_json::to_string(&refusal).expect("write");
    let read: Refusal = serde_json::from_str(&text).expect("read");
    for got in [refusal, read] {
        let got = got.why.expect("a reason");
        assert_eq!(format!("{got:?}"), format!("{why:?}"));
        // 同じ理由からは、同じ英語の文。
        assert_eq!(got.to_string(), why.to_string());
    }
}

#[test]
fn every_reason_arrives_unchanged() {
    for why in samples::all() {
        arrives(&why);
    }
}

/// `value` の中の、理由の名前すべて。外側から順に `/` でつなぐ (`"pad/too_many"`)。
fn names(value: &Value, outside: &str, found: &mut BTreeSet<String>) {
    let Some(name) = value.get("name").and_then(Value::as_str) else {
        return;
    };
    let path = format!("{outside}{name}");
    if let Some(inside) = value.get("of") {
        names(inside, &format!("{path}/"), found);
    }
    found.insert(path);
}

/// 生成された型 `kind` にある名前すべて。中に別の理由が入っているものは、その中も。
fn declared(kind: &str, outside: &str, found: &mut BTreeSet<String>) {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/desktop/src/bindings");
    let text = std::fs::read_to_string(folder.join(format!("{kind}.ts"))).expect("bindings");
    for one in text.split("{ \"name\": \"").skip(1) {
        let (name, rest) = one.split_once('"').expect("a name");
        let path = format!("{outside}{name}");
        let of = rest.strip_prefix(", \"of\": ").unwrap_or_default();
        let inside: String = of.chars().take_while(|own| own.is_alphanumeric()).collect();
        if inside.ends_with("Error")
            && inside != kind
            && !["MixError", "ClipParamError"].contains(&inside.as_str())
        {
            declared(&inside, &format!("{path}/"), found);
        }
        found.insert(path);
    }
}

#[test]
fn there_is_a_sample_of_every_reason() {
    let mut seen = BTreeSet::new();
    for why in samples::all() {
        let json = serde_json::to_value(&why).expect("write");
        names(&json, "", &mut seen);
    }
    let mut all = BTreeSet::new();
    declared("CommandError", "", &mut all);
    assert!(all.len() > 150, "{}", all.len());
    let missing: Vec<_> = all.difference(&seen).collect();
    assert!(
        missing.is_empty(),
        "見本のない理由があります: {missing:?}\ncrates/aoto-ipc/tests/refusals/samples.rs に 1 つずつ足してください"
    );
}

/// `value` の中の、番号で指しているところを、ID で指した形 (`{"id": 3}` か、クリップなら `{"clip": 3}`) にしたもの。
fn by_id(value: &Value) -> Vec<Value> {
    match value {
        Value::Number(own) => vec![json!({ "id": own }), json!({ "clip": own })],
        Value::Object(fields) => {
            let pointing = fields.iter().map(|(name, own)| {
                let own = match (name.as_str(), own) {
                    ("clip" | "placement", Value::Number(own)) => json!({ "clip": own }),
                    (_, Value::Number(own)) => json!({ "id": own }),
                    _ => own.clone(),
                };
                (name.clone(), own)
            });
            vec![Value::Object(pointing.collect())]
        }
        _ => Vec::new(),
    }
}

/// 画面が文にするのを試す見本 (`apps/desktop/src/bindings/REFUSALS.ts`)。`scripts/gen-types.sh` から呼ばれたときだけ書き出す。
///
/// 画面は ID で指すので、番号で指せる理由は、ID で指した形も入れる。まとめて実行したときの形は、1 つだけ。
#[test]
fn export_bindings_refusals() {
    let mut rows = Vec::new();
    let mut batches = 0;
    for why in samples::all() {
        if matches!(why, CommandError::InBatch { .. }) {
            batches += 1;
            if batches > 1 {
                continue;
            }
        }
        let json = serde_json::to_value(&why).expect("write");
        let inside = json.get("of").map_or_else(Vec::new, by_id);
        let pointed = inside.into_iter().filter(|of| json.get("of") != Some(of));
        let pointing = pointed.filter_map(|of| {
            let own = json!({ "name": json.get("name"), "of": of });
            serde_json::from_value::<CommandError>(own).ok()
        });
        rows.extend(std::iter::once(why.clone()).chain(pointing));
    }
    let Some(folder) = std::env::var_os("TS_RS_EXPORT_DIR") else {
        return;
    };
    let rows: Vec<String> = rows
        .iter()
        .map(|why| {
            let why_json = serde_json::to_string(why).expect("write");
            let message = json!(why.to_string());
            format!("  {{ \"why\": {why_json}, \"message\": {message} }},\n")
        })
        .collect();
    let rows = rows.concat();
    let text = format!(
        "// This file was generated by scripts/gen-types.sh (crates/aoto-ipc/tests/refusals.rs). Do not edit this file manually.\n\
         import type {{ CommandError }} from \"./CommandError\";\n\n\
         /** コマンドが断られる理由の見本。どの理由も、1 つはある。`message` は、CLI が出す英語の文。 */\n\
         export const REFUSALS: readonly {{ readonly why: CommandError; readonly message: string }}[] = [\n{rows}];\n"
    );
    let folder = Path::new(&folder);
    std::fs::create_dir_all(folder).expect("create the bindings folder");
    std::fs::write(folder.join("REFUSALS.ts"), text).expect("write the samples");
}

/// `value` の中の、小数として書かれた数 (整数の型からは出ない)。
fn fractions(value: &Value) -> usize {
    match value {
        Value::Number(number) => usize::from(number.is_f64()),
        Value::Array(all) => all.iter().map(fractions).sum(),
        Value::Object(all) => all.values().map(fractions).sum(),
        Value::Null | Value::Bool(_) | Value::String(_) => 0,
    }
}

/// 小数の項目は、見本では、どれも JSON の数にならない値にしておく。有限の値だと、項目に `#[serde(with = "crate::found::...")]` を
/// 付け忘れても、[`every_reason_arrives_unchanged`] は通ってしまう。
#[test]
fn every_sample_holds_the_numbers_json_cannot_write() {
    for why in samples::all() {
        let json = serde_json::to_value(&why).expect("write");
        assert_eq!(
            fractions(&json),
            0,
            "見本の小数を NaN か無限大にしてください: {why:?}"
        );
    }
}

/// 前の形の断り (`why` がない) も読める。`why` のない断りには、項目ごとない。
#[test]
fn a_refusal_without_a_reason_reads_as_before() {
    let old = r#"{"kind":"rejected","message":"m"}"#;
    let failure: Failure = serde_json::from_str(old).expect("read");
    assert_eq!(serde_json::to_string(&failure).expect("write"), old);
    assert_eq!(Refusal::from(&failure).why, None);
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// どんな数を見つけても、届く。
    #[test]
    fn whatever_number_was_found_arrives(double in any::<u64>().prop_map(f64::from_bits), single in any::<u32>().prop_map(f32::from_bits)) {
        // 数でないものは 1 種類: 中のビットまでは運ばない。
        let double = if double.is_nan() { f64::NAN } else { double };
        let single = if single.is_nan() { f32::NAN } else { single };
        let found = ParamValue::Number(single);
        for why in [
            CommandError::Warp(WarpError::OutOfTime { found: double }),
            CommandError::Lfo(LfoError::Rate { rate: LfoRate::Beats(double) }),
            CommandError::Lfo(LfoError::Phase { found: single }),
            CommandError::InvalidParam(ParamError::NotAChoice {
                param: ParamId::DriveDb,
                allowed: String::new(),
                found,
            }),
        ] {
            arrives(&why);
        }
    }
}
