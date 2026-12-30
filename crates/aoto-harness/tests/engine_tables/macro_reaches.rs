//! マクロの位置ごとの、先の値 (`MacroTarget::at`)。マクロの先になれるパラメータの、すべてについて。

use aoto_core::{Automation, DeviceKind, MacroTarget, ParamId, Range};
use serde_json::json;

/// マクロの位置。32-bit で割り切れない数と、端も入れる。
const POSITIONS: [f32; 8] = [0.0, 0.001, 0.1, 0.25, 0.5, 0.7, 0.999, 1.0];

/// 端から端まで、その逆向き、内側の一部、幅のないもの。
fn ranges(min: f32, max: f32) -> [(f32, f32); 4] {
    let inside = |share: f32| min + (max - min) * share;
    [
        (min, max),
        (max, min),
        (inside(0.7), inside(0.2)),
        (inside(0.3), inside(0.3)),
    ]
}

pub(crate) fn macro_reaches(header: &str) -> String {
    let rows: Vec<String> = ParamId::all()
        // 音源は、ラックに入らない。
        .filter(|param| param.device() != DeviceKind::Instrument)
        .filter_map(|param| {
            let descriptor = param.descriptor();
            match (descriptor.automation, descriptor.range) {
                (Automation::Linear, Range::Number { min, max, .. }) => Some((param, min, max)),
                _ => None,
            }
        })
        .flat_map(|(param, min, max)| ranges(min, max).map(|(from, to)| (param, from, to)))
        .map(|(param, from, to)| {
            let target = json!({ "device": 1, "param": param, "from": from, "to": to });
            let target: MacroTarget = serde_json::from_value(target).expect("a target");
            let points = POSITIONS.map(|share| (share, target.at(share)));
            format!("  {},\n", json!({ "target": target, "points": points }))
        })
        .collect();
    format!(
        "{header}import type {{ MacroTarget }} from \"./MacroTarget\";\n\n\
         /** マクロの先になれるパラメータのすべてと、その範囲いくつか: `points` は `[マクロの位置, 先の値]`。Rust の `MacroTarget::at` の答え。 */\n\
         export const MACRO_REACHES: readonly {{ readonly target: MacroTarget; \
         readonly points: readonly (readonly [number, number])[] }}[] = [\n{}];\n",
        rows.concat()
    )
}
