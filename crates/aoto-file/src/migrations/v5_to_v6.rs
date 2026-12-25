//! 版 5 → 版 6: プロジェクトに、トランスポートの設定 (`transport`) を足す。
//!
//! 版 6 のプロジェクトは、拍子・ループの範囲・パンチの範囲・メトロノームを持つ (`aoto_core::TransportSettings`)。
//! 版 5 までのファイルには、それがない。
//!
//! # 手順
//!
//! 0. 書き換える前に ([`check`]): 版 5 にない `transport` が、プロジェクトにも履歴にもないことを確かめる
//!    (版 6 の形の中身に版 5 と書いたファイルを、黙って通さない)。
//! 1. いまのプロジェクトに、既定の設定を書き込む: 4/4、ループは切 (最初の 1 小節 = 0〜4 拍)、パンチは切 (同じ範囲)、
//!    メトロノームは切 (-12 dB)、カウントインは 0 小節。版 5 までの aoto が鳴らしていた音と、何も変わらない
//!    (ループもメトロノームも、切ってあるあいだは音に関わらない)。
//!
//! 履歴は変えない: 版 5 までの履歴には、トランスポートの設定の変更がなく、取り消し・やり直しは、この項目に触らない。
//! `revision` と `next_id` も変えない。入力だけで結果が決まり、もう一度通しても変わらない。

use serde_json::{json, Value};

use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 5,
    check: Some(check),
    run: migrate,
};

/// 版 5 のファイルに、版 6 の項目が紛れ込んでいないか。
fn check(session: &Value) -> Result<(), Refusal> {
    if session.pointer("/project/transport").is_some() {
        return Err(Refusal::UnknownField("/project/transport".to_owned()));
    }
    for side in ["undo", "redo"] {
        let entries = session.pointer(&format!("/history/{side}"));
        let entries = entries.and_then(Value::as_array).into_iter().flatten();
        for (index, entry) in entries.enumerate() {
            let changes = entry.get("changes").and_then(Value::as_array);
            for (change, value) in changes.into_iter().flatten().enumerate() {
                if value.get("type").and_then(Value::as_str) == Some("transport") {
                    return Err(Refusal::Invalid(format!(
                        "/history/{side}/{index}/changes/{change}: version 5 has no transport change"
                    )));
                }
            }
        }
    }
    Ok(())
}

fn migrate(session: &mut Value) {
    let Some(project) = session.get_mut("project").and_then(Value::as_object_mut) else {
        return;
    };
    project.entry("transport").or_insert_with(|| {
        json!({
            "time_signature": {"numerator": 4, "denominator": 4},
            "loop": {"enabled": false, "start": 0.0, "end": 4.0},
            "punch": {"enabled": false, "start": 0.0, "end": 4.0},
            "metronome": {"enabled": false, "level_db": -12.0, "count_in_bars": 0},
        })
    });
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{check, migrate};

    /// 書き込む既定値は、`aoto_core` の既定の設定そのもの (片方だけを変えると、ここで落ちる)。
    #[test]
    fn the_defaults_written_are_the_defaults_of_the_core() {
        let mut session = json!({"project": {"tempo": 120.0, "tracks": [], "scenes": []}});
        migrate(&mut session);
        let written = session.pointer("/project/transport").expect("transport");
        let core = serde_json::to_value(aoto_core::TransportSettings::default()).expect("json");
        assert_eq!(*written, core);
        let once = session.clone();
        migrate(&mut session);
        assert_eq!(session, once, "もう一度通しても変わらない");
    }

    #[test]
    fn a_version_5_file_that_already_has_transport_is_refused() {
        let project = json!({"project": {"tempo": 120.0, "transport": {}}});
        assert!(check(&project).is_err());
        let history = json!({
            "project": {"tempo": 120.0},
            "history": {"undo": [{"position": 1, "changes": [{"type": "transport"}]}], "redo": []},
        });
        assert!(check(&history).is_err());
        assert!(
            check(&json!({"project": {"tempo": 120.0}, "history": {"undo": [], "redo": []}}))
                .is_ok()
        );
    }
}
