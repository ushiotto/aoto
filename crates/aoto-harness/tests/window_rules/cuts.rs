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
    let text = format!(
        "import type {{ AssetSource, AudioClip }} from \"../../types\";\n\n\
         export const AUDIO: AudioClip = {};\n\
         export const SOURCE: AssetSource = {};\n\n\
         /** 曲のテンポが `tempo` で、クリップの長さが `length` 拍なら、音が途中で切れるか。 */\n\
         export const CUT_CLIPS: readonly {{ tempo: number; length: number; cut: boolean }}[] = [\n{}];\n",
        json!(audio),
        json!(project.assets[0].source),
        lines(&rows),
    );
    ("cutClips.ts", text, rows)
}
