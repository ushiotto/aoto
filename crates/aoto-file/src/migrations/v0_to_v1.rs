//! 版 0 (封筒のない、裸の `Session`) → 版 1。
//!
//! 版 0 のあいだに `Track` へ足された音作りの項目は、古いファイルにはない。
//! 版 1 ではすべての項目が必須なので、足された当時の既定値をここで書き込む。

use serde_json::Value;

use super::Step;

pub const STEP: Step = Step {
    from: 0,
    check: None,
    run: migrate,
};

/// 版 0 のあいだに `Track` へ足された項目と、その既定値。
fn track_defaults() -> [(&'static str, Value); 7] {
    [
        ("instrument", Value::from("saw")),
        ("distortion", Value::from("fold")),
        ("crush_bits", Value::from(0)),
        ("crush_rate_hz", Value::from(0.0)),
        ("filter", Value::from("off")),
        ("cutoff_hz", Value::from(1000.0)),
        ("resonance", Value::from(0.0)),
    ]
}

fn migrate(session: &mut Value) {
    let Some(session) = session.as_object_mut() else {
        return;
    };
    for (key, value) in session {
        match (key.as_str(), value) {
            ("project", project) => fill_tracks(project),
            ("undo" | "redo", Value::Array(history)) => history.iter_mut().for_each(fill_tracks),
            _ => {}
        }
    }
}

fn fill_tracks(project: &mut Value) {
    let Some(Value::Array(tracks)) = project.get_mut("tracks") else {
        return;
    };
    for track in tracks.iter_mut().filter_map(Value::as_object_mut) {
        // 版 5 からの形 (デバイスチェーンを持つトラック) は、音作りの項目をトラックに持たない。
        // 封筒のない JSON は版 0 として読むので、いまの形の裸の `Session` もここを通る。
        if track.contains_key("devices") {
            continue;
        }
        for (key, default) in track_defaults() {
            track.entry(key).or_insert(default);
        }
    }
}
