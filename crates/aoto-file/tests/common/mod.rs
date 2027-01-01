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

/// 版 43 で、どの音源にも書き込まれるアナログの既定の設定 (`migrations/v42_to_v43.rs`)。
const ANALOG: &str = concat!(
    r#","an_wave1":"sawtooth""#,
    r#","an_wave2":"sawtooth""#,
    r#","an_level2":1.0"#,
    r#","an_semi2":0.0"#,
    r#","an_fine2":7.0"#,
    r#","an_width":0.5"#,
    r#","an_sub":0.0"#,
    r#","an_noise":0.0"#,
    r#","an_filter":"lp12""#,
    r#","an_cutoff_hz":2000.0"#,
    r#","an_resonance":0.0"#,
    r#","an_drive_db":0.0"#,
    r#","an_track":0.0"#,
    r#","an_amount":0.0"#,
    r#","an_attack_ms":0.0"#,
    r#","an_decay_ms":500.0"#,
    r#","an_sustain":0.0"#,
);

/// 保存した文 `saved` から、シンセ (FM、ウェーブテーブル、アナログ) の既定の設定を外したもの: 版 38 の形。既定と違う値は、外さずに残る。
/// 分けたノートの名前 (版 45 の `stem`。`tests/note_names.rs` が見る) と、オフでないこと (版 47 の `off`)、
/// 表にする音を選んでいないこと (版 48 の `table`)、途中の拍子とテンポの変化がないこと (版 49 の `signatures`、版 51 の `tempos`) も外す。
pub fn without_synths(saved: &str) -> String {
    let saved = saved.replace(ANALOG, "").replace(",\"off\":false", "");
    let saved = saved.replace(",\"table\":null", "");
    let saved = saved
        .replace(",\"signatures\":[]", "")
        .replace(",\"tempos\":[]", "");
    without_note_names(&saved.replace(WAVETABLE, "").replace(FM, ""))
}

fn without_note_names(saved: &str) -> String {
    let mark = ",\"stem\":";
    let mut parts = saved.split("\"velocity\":");
    let mut bare = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        bare.push_str("\"velocity\":");
        let end = part.find('}').expect("a note ends");
        let (note, rest) = part.split_at(end);
        bare.push_str(note.split(mark).next().expect("a velocity"));
        bare.push_str(rest);
    }
    bare
}
