//! 前の版のファイルと見比べるテストの、共通の道具。

/// 版 39 で、どの音源にも書き込まれる FM の既定の設定 (`migrations/v38_to_v39.rs`)。
const FM: &str = concat!(
    r#","fm_ratio":1.0,"fm_fine":0.0,"fm_index":2.0,"fm_shape":"smooth""#,
    r#","fm_attack_ms":0.0,"fm_decay_ms":500.0,"fm_sustain":1.0"#
);

/// 保存した文 `saved` から、FM の既定の設定を外したもの: 版 38 の形。既定と違う値は、外さずに残る。
pub fn without_fm(saved: &str) -> String {
    saved.replace(FM, "")
}
