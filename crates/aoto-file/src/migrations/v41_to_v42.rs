//! 版 41 → 版 42: 音源にウェーブテーブル (`wavetable`) と、その設定 (`wt_*`) が増えた。上げ方は [`NewSynth`]。

use serde_json::json;

use super::new_synth::NewSynth;
use super::Step;

pub const STEP: Step = Step {
    from: 41,
    check: Some(|session| SYNTH.check(session)),
    run: |session| SYNTH.migrate(session),
};

pub const SYNTH: NewSynth = NewSynth {
    name: "wavetable",
    called: "the wavetable synth",
    prefix: "wt_",
    added: || {
        vec![
            ("wt_table", json!("shapes")),
            ("wt_position", json!(0.0)),
            ("wt_warp", json!(0.0)),
            ("wt_amount", json!(0.0)),
            ("wt_attack_ms", json!(0.0)),
            ("wt_decay_ms", json!(500.0)),
            ("wt_sustain", json!(0.0)),
        ]
    },
};
