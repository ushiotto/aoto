//! オーディオクリップの長さが、音より短くて、途中で切れるか。

use aoto_core::{cut_clips, ClipContent, Command, Session};
use serde_json::json;

use super::{add_asset, lines, run, Row};

/// 音の長さとの差 (拍)。1e-6 より小さい違いは、計算の丸め。
const SHORTER: &[f64] = &[-1.0, -2e-6, 0.0, 5e-7, 2e-6, 1e-3, 1.0];
/// どちらも、音の長さ (1 秒) が、2 進の小数にならない。
const TEMPOS: &[f64] = &[120.0, 133.0, 174.0];

pub fn table() -> (&'static str, String, Vec<Row>) {
    let mut session = Session::default();
    let name = "Loop".to_owned();
    run(&mut session, Command::AudioTrackAdd { name });
    let name = "A".to_owned();
    run(&mut session, Command::SceneAdd { name });
    add_asset(&mut session, 1);
    run(
        &mut session,
        Command::ClipSetAudio {
            track: 1.into(),
            scene: 1.into(),
            asset: 1.into(),
            name: None,
        },
    );
    let mut rows = Vec::new();
    for bpm in TEMPOS {
        run(&mut session, Command::TempoSet { bpm: *bpm });
        for shorter in SHORTER {
            let project = session.project();
            let clip = project.tracks[0].clips[0].as_ref().expect("a clip");
            let ClipContent::Audio(audio) = &clip.content else {
                panic!("not audio");
            };
            let sound = audio.beats(&project.assets[0].source, project.tempo_at_start());
            run(
                &mut session,
                Command::ClipSetLength {
                    track: 1.into(),
                    scene: 1.into(),
                    beats: sound.expect("a length") - shorter,
                },
            );
            let project = session.project();
            let clip = project.tracks[0].clips[0].as_ref().expect("a clip");
            let cut = !cut_clips(project).is_empty();
            rows.push(Row {
                rule: "cut",
                refused: cut.then(|| "Cut".to_owned()),
                told: json!({"tempo": bpm, "length": clip.length_beats, "cut": cut}),
            });
        }
    }
    let project = session.project();
    let clip = project.tracks[0].clips[0].as_ref().expect("a clip");
    let ClipContent::Audio(audio) = &clip.content else {
        panic!("not audio");
    };
    let placed = placed(&session);
    let text = format!(
        "import type {{ AssetSource, AudioClip }} from \"../../types\";\n\n\
         export const AUDIO: AudioClip = {};\n\
         export const SOURCE: AssetSource = {};\n\n\
         /** 曲のテンポが `tempo` で、クリップの長さが `length` 拍なら、音が途中で切れるか。 */\n\
         export const CUT_CLIPS: readonly {{ tempo: number; length: number; cut: boolean }}[] = [\n{}];\n\n\
         /** 途中でテンポの変わる曲に置いたとき。`needed` は、いちばん長く要る周を鳴らしきる拍。どの周も切れなければ null。 */\n\
         export const PLACED_CUTS: readonly {{\n  tempo: number;\n  tempos: readonly {{ at: number; bpm: number }}[];\n  \
         length: number;\n  start: number;\n  end: number;\n  offset: number;\n  needed: number | null;\n}}[] = [\n{}];\n",
        json!(audio),
        json!(project.assets[0].source),
        lines(&rows),
        lines(&placed),
    );
    rows.extend(placed);
    ("cutClips.ts", text, rows)
}

/// 途中の変化の並び。1 秒の音が 1 度で越えるものと、越えないもの。
const CHANGES: &[&[(f64, f64)]] = &[
    &[(4.0, 60.0)],
    &[(4.5, 240.0), (9.0, 30.0)],
    &[(3.25, 999.0), (3.75, 20.0), (4.125, 400.0), (12.0, 90.0)],
];

/// スロットのクリップを曲に置き、途中でテンポを変えて、切れるかを尋ねる。
fn placed(session: &Session) -> Vec<Row> {
    let mut rows = Vec::new();
    for changes in CHANGES {
        for length in [0.75, 1.5, 2.0, 3.0, 7.0] {
            for (start, end) in [(0.0, 16.0), (3.0, 6.5), (4.0, 9.0), (9.5, 30.0)] {
                for offset in [0.0, 1.25] {
                    rows.push(placement(session, changes, length, (start, end, offset)));
                }
            }
        }
    }
    rows
}

fn placement(
    session: &Session,
    changes: &[(f64, f64)],
    length: f64,
    (start, end, offset): (f64, f64, f64),
) -> Row {
    let mut own = session.clone();
    let (track, scene) = (1.into(), 1.into());
    let set = Command::ClipSetLength {
        track,
        scene,
        beats: length,
    };
    run(&mut own, set);
    let add = Command::ArrangeAdd {
        track,
        scene,
        start: start.into(),
        length: Some(end - start),
    };
    run(&mut own, add);
    let shift = Command::ArrangeOffset {
        track,
        placement: 1.into(),
        beats: offset,
    };
    run(&mut own, shift);
    for (at, bpm) in changes {
        let at = (*at).into();
        run(&mut own, Command::TempoChangeSet { at, bpm: *bpm });
    }
    let project = own.project();
    let clip = project.tracks[0].song[0].clip.id;
    let needed = cut_clips(project)
        .into_iter()
        .find(|cut| cut.clip == clip)
        .map(|cut| cut.sound_beats);
    let tempos: Vec<_> = changes
        .iter()
        .map(|(at, bpm)| json!({"at": at, "bpm": bpm}))
        .collect();
    Row {
        rule: "placed_cut",
        refused: needed.map(|_| "Cut".to_owned()),
        told: json!({
            "tempo": project.tempo_at_start(), "tempos": tempos, "length": length,
            "start": start, "end": end, "offset": offset, "needed": needed,
        }),
    }
}
