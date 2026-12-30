//! 切ることと、バウンス。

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
