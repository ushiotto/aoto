//! 版 42 → 版 43: 音源にアナログシンセ (`analog`) と、その設定 (`an_*`) が増えた。上げ方は [`NewSynth`]。

use serde_json::json;

use super::v41_to_v42::NewSynth;
use super::Step;

pub const STEP: Step = Step {
    from: 42,
    check: Some(|session| SYNTH.check(session)),
    run: |session| SYNTH.migrate(session),
};

pub const SYNTH: NewSynth = NewSynth {
    name: "analog",
    called: "the analog synth",
    prefix: "an_",
    added: || {
        vec![
            ("an_wave1", json!("sawtooth")),
            ("an_wave2", json!("sawtooth")),
            ("an_level2", json!(1.0)),
            ("an_semi2", json!(0.0)),
            ("an_fine2", json!(7.0)),
            ("an_width", json!(0.5)),
            ("an_sub", json!(0.0)),
            ("an_noise", json!(0.0)),
            ("an_filter", json!("lp12")),
            ("an_cutoff_hz", json!(2000.0)),
            ("an_resonance", json!(0.0)),
            ("an_drive_db", json!(0.0)),
            ("an_track", json!(0.0)),
            ("an_amount", json!(0.0)),
            ("an_attack_ms", json!(0.0)),
            ("an_decay_ms", json!(500.0)),
            ("an_sustain", json!(0.0)),
        ]
    },
};
