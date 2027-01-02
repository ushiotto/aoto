//! ノート 1 つずつの頭から始まる LFO が、動かせる値。

use aoto_core::{Command, DeviceKind, EnvelopeTargetRef, Host, LfoShape, LfoStart, Session};
use serde_json::json;

use super::{lines, refusal, run, Row};

pub fn table() -> (&'static str, String, Vec<Row>) {
    let mut rows = Vec::new();
    for kind in DeviceKind::ALL.iter().copied() {
        let mut session = Session::default();
        let name = "Lead".to_owned();
        run(&mut session, Command::TrackAdd { name });
        // 音源は、もうある。エフェクトはそのうしろ、ノートのデバイスは前。
        let mut at = 1;
        if kind != DeviceKind::Instrument {
            let insert = |position| Command::DeviceInsert {
                track: Host::Track(1.into()),
                position,
                kind,
                chain: None,
            };
            at = if refusal(&session, &insert(2)).is_none() {
                2
            } else {
                1
            };
            run(&mut session, insert(at));
        }
        let rate = "1".parse().expect("a rate");
        let (track, lfo) = (1.into(), 1.into());
        let shape = LfoShape::Sine;
        run(&mut session, Command::LfoAdd { track, shape, rate });
        let start = LfoStart::Note;
        run(&mut session, Command::LfoSetStart { track, lfo, start });
        for param in kind.params() {
            let target: EnvelopeTargetRef = format!("device_param/{at}/{param}")
                .parse()
                .expect("a target");
            let depth = Command::LfoSetDepth {
                track,
                lfo,
                target,
                depth: 0.5,
            };
            let refused = refusal(&session, &depth);
            rows.push(Row {
                rule: "target",
                told: json!({"param": param, "refused": refused}),
                refused,
            });
        }
    }
    let text = format!(
        "import type {{ ParamId }} from \"../../types\";\n\
         /** ノートごとの LFO で `param` を動かすとどうなるか。`refused` は、断られた理由の名前。 */\n\
         export const NOTE_TARGETS: readonly {{ param: ParamId; refused: string | null }}[] = [\n{}];\n",
        lines(&rows),
    );
    ("noteTargets.ts", text, rows)
}
