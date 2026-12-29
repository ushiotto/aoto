//! トラックをバウンスするダイアログと、その結果の台本。バウンスするのは本物の `App` で、音声ファイルは一時フォルダに書く。

use aoto_core::{ClipRef, MapControl, MapSource, MapTarget, MixParam, Ref, SongPosition};
use aoto_ipc::{BounceOrder, BounceWhat};

use super::exports::dispatch;
use super::{expecting, json, run, whole, Command, Place, Request, Value, NOW, VERSIONS};

/// 台本に出す結果: 0 dB を超えていて、音の長さはそのまま。本物の値は、計算機の数学の関数で、ごくわずかに変わる。
fn settle_report(report: &mut Value) {
    report["peak_db"] = json!(0.8);
    report["samples_over_0db"] = json!(214);
}

/// ベースを曲に 2 つ置き、その音量につまみを割り当てたプロジェクト。画面から、クリップの 4 周めだけを書き、もとを消す。
fn replaced() -> Value {
    let mut place = Place::new("bounce");
    let mut app = place.start(NOW);
    let bass = Ref::Position(2);
    for start in [0.0, 16.0] {
        dispatch(
            &mut app,
            Command::ArrangeAdd {
                track: bass,
                scene: ClipRef::from(2),
                start: SongPosition::Beats(start),
                length: Some(16.0),
            },
        );
    }
    dispatch(
        &mut app,
        Command::MappingAdd {
            source: MapSource {
                input: None,
                channel: 1,
                control: MapControl::Cc(7),
            },
            target: MapTarget::TrackMix {
                track: bass,
                param: MixParam::VolumeDb,
            },
        },
    );
    let start = app.view();
    let track = start.project.tracks.get(1).expect("the bass").id;
    let scene = start.project.scenes.get(1).expect("a scene").id;
    let order = BounceOrder {
        track: Ref::Id { id: track },
        what: BounceWhat::Clip {
            scene: Ref::Id { id: scene },
            turns: 4,
            settled: true,
        },
        replace: true,
        sample_rate: None,
    };
    let expected = expecting(&start);
    let request = Request::Bounce { order, expected };
    let view = run(&mut app, &request);
    // 書いた音の指紋も、数学の関数で変わる: 決まった値に置き換える。
    let answer = whole(&view);
    let written = answer.pointer("/project/assets/0/source/content/sha256");
    let written = written.and_then(Value::as_str).expect("the written audio");
    let text = answer.to_string().replace(written, VERSIONS[0].1);
    let mut answer = place.settle(&serde_json::from_str::<Value>(&text).expect("json"));
    settle_report(&mut answer["bounced"]);
    let done = json!({ "request": place.settle(&request), "view": answer });
    json!({ "start": place.settle(&whole(&start)), "steps": [done] })
}

pub(super) fn scripts() -> Vec<(&'static str, Value)> {
    vec![("bounces", replaced())]
}
