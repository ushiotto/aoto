//! 切ることと、バウンスと、音から切る表。

use super::*;

pub(crate) fn slicing() -> Vec<(Request, bool)> {
    let track: TrackRef = 1.into();
    vec![
        (new(), true),
        (save(None), false),
        (Request::Show, true),
        // トラックの音を新しいトラックにする。曲には何もないので、曲は断られる。
        (Request::dispatch(scene_add()), true),
        (Request::dispatch(bass()), true),
        (Request::dispatch(clip_set()), true),
        (Request::dispatch(note_add()), true),
        (bounce(BounceWhat::Song), false),
        (bounce(BOUNCED), true),
        // 切れるのは、オーディオクリップだけ。
        (slice(SliceBy::Grid { beats: 1.0 }, false), false),
        (new(), true),
        // オーディオクリップを切る。音は読み込んでいないので、打音の頭では切れない。
        (Request::dispatch(scene_add()), true),
        (
            Request::dispatch(Command::AssetAdd {
                source: Box::new(nowhere()),
            }),
            true,
        ),
        (
            Request::dispatch(Command::AudioTrackAdd {
                name: "Loops".to_owned(),
            }),
            true,
        ),
        (
            Request::dispatch(Command::ClipSetAudio {
                track,
                scene: 1.into(),
                asset: 1.into(),
                name: None,
            }),
            true,
        ),
        (slice(SliceBy::Hits, false), false),
        (slice(SliceBy::Grid { beats: 0.5 }, true), true),
        (hear_part(1, 90), true),
        (hear_part(90, 90), false),
        (slice(SliceBy::Grid { beats: 0.5 }, false), true),
        (slice(SliceBy::At { frames: vec![5, 3] }, false), true),
    ]
}

fn cut(source: TableSource, cycle: TableCycle, dry_run: bool) -> Request {
    Request::TableCut {
        order: TableCutOrder {
            source,
            track: 1.into(),
            start: Some(10),
            end: dry_run.then_some(4_000),
            cycle,
            waves: 3,
            fade: 0.25,
            dry_run,
            outline: dry_run,
        },
        expected: Expected::NOTHING,
    }
}

fn outside(name: &str) -> TableSource {
    TableSource::File {
        path: name.into(),
        seen: None,
    }
}

/// 音から、ウェーブテーブルの表を切る。
pub(crate) fn table_cuts() -> Vec<(Request, bool)> {
    let own = || TableSource::Asset { asset: 1.into() };
    vec![
        (new(), true),
        // 鳴らすトラックがない。
        (cut(outside(TONE), TableCycle::Pitch, false), false),
        (Request::dispatch(bass()), true),
        (cut(own(), TableCycle::Pitch, false), false),
        // 無音からは、切れない。
        (
            cut(outside(HAT), TableCycle::Frames { frames: 4 }, false),
            false,
        ),
        (cut(outside(TONE), TableCycle::Pitch, true), true),
        (cut(outside(TONE), TableCycle::Pitch, false), true),
        (cut(own(), TableCycle::Note { note: 45 }, false), true),
        (cut(own(), TableCycle::Frames { frames: 600 }, true), true),
    ]
}
