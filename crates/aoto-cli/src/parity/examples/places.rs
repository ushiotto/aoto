//! スロット・シーン・トラックの並び。

use super::*;

pub(crate) fn places() -> Vec<(Request, bool)> {
    let track: TrackRef = 1.into();
    let clip: ClipRef = 1.into();
    vec![
        // 下のスロットへ写し、移し、もとへ戻す。下にシーンが無ければ、複製できない。
        no(Command::ClipDuplicate { track, scene: clip }),
        ok(Command::SceneAdd {
            name: "Below".to_owned(),
        }),
        ok(Command::ClipDuplicate { track, scene: clip }),
        no(Command::ClipCopy {
            track,
            scene: clip,
            to_track: track,
            to_scene: 2.into(),
        }),
        ok(Command::ClipClear {
            track,
            scene: 2.into(),
        }),
        ok(Command::ClipCopy {
            track,
            scene: clip,
            to_track: track,
            to_scene: 2.into(),
        }),
        no(Command::ClipMove {
            track,
            scene: clip,
            to_track: track,
            to_scene: 2.into(),
        }),
        ok(Command::ClipClear {
            track,
            scene: 2.into(),
        }),
        ok(Command::ClipMove {
            track,
            scene: clip,
            to_track: track,
            to_scene: 2.into(),
        }),
        ok(Command::ClipMove {
            track,
            scene: 2.into(),
            to_track: track,
            to_scene: 1.into(),
        }),
        // シーンを挿し、名前を変え、動かして戻し、複製し、写しと挿したものを消す。並びの外には置けない。
        ok(Command::SceneInsert {
            position: 2,
            name: "Between".to_owned(),
        }),
        no(Command::SceneInsert {
            position: 9,
            name: "Nowhere".to_owned(),
        }),
        ok(Command::SceneRename {
            scene: 2.into(),
            name: "Bridge".to_owned(),
        }),
        ok(Command::SceneMove {
            scene: 2.into(),
            position: 1,
        }),
        ok(Command::SceneMove {
            scene: 1.into(),
            position: 2,
        }),
        no(Command::SceneMove {
            scene: 1.into(),
            position: 0,
        }),
        ok(Command::SceneSetFollow {
            scene: 1.into(),
            count: 8,
            unit: SceneFollowUnit::Bars,
            a: SceneDeed::Scene { scene: 2.into() },
            chance_a: 70,
            b: SceneDeed::Next,
            chance_b: 30,
        }),
        no(Command::SceneSetFollow {
            scene: 1.into(),
            count: 8,
            unit: SceneFollowUnit::Beats,
            a: SceneDeed::Scene { scene: 9.into() },
            chance_a: 100,
            b: SceneDeed::Nothing,
            chance_b: 0,
        }),
        ok(Command::SceneClearFollow { scene: 1.into() }),
        ok(Command::SceneDuplicate { scene: 1.into() }),
        ok(Command::SceneRemove { scene: 2.into() }),
        ok(Command::SceneRemove { scene: 2.into() }),
        no(Command::SceneRemove { scene: 9.into() }),
        // トラックを複製し、写しを先頭へ動かして戻し、写しを消す。並びの外には置けない。
        ok(Command::TrackDuplicate { track: 1.into() }),
        ok(Command::TrackMove {
            track: 2.into(),
            position: 1,
        }),
        ok(Command::TrackMove {
            track: 1.into(),
            position: 2,
        }),
        no(Command::TrackMove {
            track: 1.into(),
            position: 0,
        }),
        ok(Command::TrackRemove { track: 2.into() }),
        no(Command::TrackDuplicate { track: 60.into() }),
    ]
}
