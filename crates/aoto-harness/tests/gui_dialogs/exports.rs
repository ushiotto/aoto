//! 音を書き出すダイアログと、その結果の台本。書き出すのは本物の `App` で、本物の WAV を一時フォルダに書く。

use aoto_core::{ClipRef, Ref, SongPosition};
use aoto_ipc::{ExportFormat, ExportOrder, ExportTail, ExportWhat};

use super::{expecting, json, run, step, whole, App, Command, Place, Request, Value, NOW};

/// 台本に出す結果: 0 dB を超えていて、終わりで切れている。本物の値は、計算機の数学の関数で、ごくわずかに変わる。
pub(super) fn settle_report(report: &mut Value) {
    report["peak_db"] = json!(1.9);
    report["rms_db"] = json!(-14.2);
    report["samples_over_0db"] = json!(1_284);
    report["cut_off_db"] = json!(-9.6);
    report["lufs"] = json!(-8.4);
    report["loudness_range"] = json!(3.2);
    report["true_peak_db"] = json!(2.6);
    let files = report.pointer_mut("/stems/files");
    let files = files.and_then(Value::as_array_mut);
    for (at, file) in files.into_iter().flatten().enumerate() {
        file["peak_db"] = json!(if at < 4 { 2.5 } else { -7.0 });
        file["rms_db"] = json!(-18.0);
        file["samples_over_0db"] = json!(if at < 4 { 310 } else { 0 });
        file["lufs"] = json!(-12.5);
        file["loudness_range"] = json!(4.0);
        file["true_peak_db"] = json!(if at < 4 { 3.1 } else { -6.5 });
        if let Some(own) = file.as_object_mut() {
            own.remove("cut_off_db");
        }
        if at == 1 {
            file["cut_off_db"] = json!(-12.0);
        }
    }
}

pub(super) fn dispatch(app: &mut App, command: Command) {
    let expected = expecting(&app.view());
    run(
        app,
        &Request::Dispatch {
            command,
            expected,
            gesture: None,
        },
    );
}

/// 曲に 2 つ置き、ループを決めた、保存してあるプロジェクト。`blocked` なら、保存先に同じ名前のフォルダがあって、書けない。
fn export(name: &str, blocked: bool, stems: bool) -> Value {
    let mut place = Place::new(name);
    let mut app = place.start(NOW);
    let at = SongPosition::Beats;
    for start in [0.0, 16.0] {
        dispatch(
            &mut app,
            Command::ArrangeAdd {
                track: Ref::Position(1),
                scene: ClipRef::from(1),
                start: at(start),
                length: Some(16.0),
            },
        );
    }
    dispatch(
        &mut app,
        Command::LoopSet {
            start: at(8.0),
            end: at(24.0),
        },
    );
    let expected = expecting(&app.view());
    run(
        &mut app,
        &Request::Save {
            path: Some(place.song()),
            overwrite: None,
            expected,
        },
    );
    let out = if stems {
        place.song().with_file_name("night drive stems")
    } else {
        place.song().with_extension("wav")
    };
    if blocked {
        std::fs::create_dir(&out).expect("dir");
    }
    let start = app.view();
    let scene = start.project.scenes.first().expect("a scene").id;
    let order = ExportOrder {
        out,
        what: ExportWhat::Launched {
            scene: Some(Ref::Id { id: scene }),
            clips: Vec::new(),
            bars: 4.0,
        },
        tail: ExportTail::NONE,
        click: false,
        seed: None,
        sample_rate: 48_000,
        format: ExportFormat::I24,
        stems,
        normalize: None,
        lufs: None,
        true_peak: None,
        dither: false,
    };
    let done = step(&mut place, &mut app, &Request::Export { order });
    json!({ "start": place.settle(&whole(&start)), "steps": [done] })
}

pub(super) fn scripts() -> Vec<(&'static str, Value)> {
    vec![
        ("exports", export("export", false, false)),
        ("exports_stems", export("export-stems", false, true)),
        ("exports_blocked", export("export-blocked", true, false)),
    ]
}
