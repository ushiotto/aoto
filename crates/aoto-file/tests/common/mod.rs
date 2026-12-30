//! 前の版のファイルと見比べるテストの、共通の道具。

/// 版 39 で、どの音源にも書き込まれる FM の既定の設定 (`migrations/v38_to_v39.rs`)。
const FM: &str = concat!(
    r#","fm_ratio":1.0,"fm_fine":0.0,"fm_index":2.0,"fm_shape":"smooth""#,
    r#","fm_attack_ms":0.0,"fm_decay_ms":500.0,"fm_sustain":1.0"#
);

/// 版 42 で、どの音源にも書き込まれるウェーブテーブルの既定の設定 (`migrations/v41_to_v42.rs`)。
const WAVETABLE: &str = concat!(
    r#","wt_table":"shapes","wt_position":0.0,"wt_warp":0.0,"wt_amount":0.0"#,
    r#","wt_attack_ms":0.0,"wt_decay_ms":500.0,"wt_sustain":0.0"#
);

/// 保存した文 `saved` から、FM とウェーブテーブルの既定の設定を外したもの: 版 38 の形。既定と違う値は、外さずに残る。
pub fn without_synths(saved: &str) -> String {
    saved.replace(WAVETABLE, "").replace(FM, "")
}
