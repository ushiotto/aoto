//! オーディオクリップを切り分ける段の台本。切れ目を答え、切るのは、本物の `App`。

use aoto_core::{ClipParam, Session};
use aoto_ipc::{SliceBy, SliceOrder};

use super::{
    clip_commands, dense_commands, expecting, sounding_and, step, Command, Fate, Request, Value,
    DENSE, SAMPLE_BUDGET_BYTES,
};

/// `files` を `commands` で並べた曲の、いちばん上のオーディオクリップで、画面が順に送るもの。
fn slicing(files: &[&str], commands: &[Command], asks: &[(SliceBy, bool)]) -> Value {
    let column = Session::demo().project().tracks.len();
    let budget = SAMPLE_BUDGET_BYTES;
    sounding_and(files, commands, Fate::Kept, budget, |place, app| {
        let asked = asks.iter().map(|(by, dry_run)| {
            let view = app.view();
            let track = view.project.tracks.get(column).expect("the audio track").id;
            let scene = view.project.scenes.first().expect("a scene").id;
            let order = SliceOrder {
                track: track.into(),
                scene: scene.into(),
                by: by.clone(),
                dry_run: *dry_run,
            };
            // 尋ねるだけのものは、文書だけを確かめる。
            let mut expected = expecting(&view);
            if *dry_run {
                expected.revision = None;
            }
            step(place, app, &Request::ClipSlice { order, expected })
        });
        asked.collect()
    })
}

pub(super) fn scripts() -> Vec<(&'static str, Value)> {
    const FILES: [&str; 2] = ["Break 174 bpm (resampled, long take).wav", "kick 909.wav"];
    // 打音で引き、そのまま切る。
    let hits = [(SliceBy::Hits, true), (SliceBy::Hits, false)];
    // 打音が多すぎて断られ、鳴り始めだけで開き、4 拍ごとに引く。
    let many = [
        (SliceBy::Hits, true),
        (
            SliceBy::At {
                frames: vec![180_000],
            },
            true,
        ),
        (SliceBy::Grid { beats: 4.0 }, true),
    ];
    // フェードのあるクリップは、切れない。
    let column = Session::demo().project().tracks.len() + 1;
    let plain = [ClipParam::FadeInMs, ClipParam::LoopFadeMs].map(|param| Command::ClipSetSound {
        track: column.into(),
        scene: 1.into(),
        param,
        value: 0.0,
    });
    let commands = |track, clip, files: &[&str]| clip_commands(track, clip, files, &plain);
    let map = ["<asset>.wav"];
    vec![
        (
            "slices",
            slicing(&FILES, &commands("Loops", "Break", &FILES), &hits),
        ),
        (
            "slices_many",
            slicing(
                &[DENSE],
                &[dense_commands(), plain.to_vec()].concat(),
                &many,
            ),
        ),
        (
            "map_slices",
            slicing(&map, &commands("<track>", "<clip>", &map), &hits),
        ),
    ]
}
