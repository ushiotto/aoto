//! 曲の時間を入れる (#306): 動いたところから鳴らした音は、動く前のところから鳴らした音と、1 ビットも違わない。

use super::edits::{only_the_song, seek, Stage};
use super::*;

/// 拍 `at` から再生して、2 小節。
fn heard_from(song: &Session, at: f64) -> Vec<f32> {
    let mut song = only_the_song(song);
    let endless = Command::LoopSetEnabled { enabled: false };
    run(&mut song, &[endless, seek(at), Command::TransportStart]);
    let frames = frames_of(&song, SR, 8.0);
    Stage::new(&song, Play::Song).render(frames)
}

/// LFO の位相だけは曲の頭から数えるので、LFO のない素材で比べる。
#[test]
fn what_moved_with_the_time_sounds_as_it_did() {
    let mut compared = 0;
    for (name, mut song) in materials() {
        let tracks = &song.project().tracks;
        if tracks.iter().any(|own| !own.lfos.is_empty()) {
            continue;
        }
        place(&mut song, 0.0, 6.0);
        place(&mut song, 8.0, 12.0);
        let expected = heard_from(&song, 8.0);
        let insert = Command::ArrangeInsertTime {
            at: 7.0.into(),
            length: 4.0,
        };
        run(&mut song, &[insert]);
        assert_same(name, &heard_from(&song, 12.0), &expected);
        // 途中で分けたものも、継ぎ目を過ぎた後ろだけを聞けば、同じところ。
        let delete = Command::ArrangeDeleteTime {
            start: 4.0.into(),
            end: 12.0.into(),
        };
        run(&mut song, &[delete]);
        assert_same(name, &heard_from(&song, 4.0), &expected);
        compared += 1;
    }
    assert!(compared > 3, "{compared}");
}

/// 継ぎ目に掛かる声は、入れたところでは切れ、入れた時間をそのまま抜けば、分ける前と同じに続く。
///
/// つなぐかどうかを決めるのはエンジン (`aoto-engine/src/song.rs` の `goes_on`: すき間がなく、位相が続く) で、時間の編集は、それを頼りに、
/// 分けた 2 つを合わせ直さない。
#[test]
fn a_voice_goes_on_over_the_seam_only_when_no_time_is_there() {
    let (at, by) = (2.3, 4.0);
    let insert = Command::ArrangeInsertTime {
        at: at.into(),
        length: by,
    };
    let delete = |end: f64| Command::ArrangeDeleteTime {
        start: at.into(),
        end: end.into(),
    };
    let held = |song: &Session, beats: f64| {
        let mut stage = Stage::new(song, Play::Song);
        stage.render(frames_of(song, SR, beats));
        stage.engine.held().count()
    };
    let mut over = 0;
    for (name, mut song) in materials() {
        place(&mut song, 0.0, 12.0);
        song = only_the_song(&song);
        let endless = Command::LoopSetEnabled { enabled: false };
        run(&mut song, &[endless, Command::TransportStart]);
        let frames = frames_of(&song, SR, 8.0);
        let whole = Stage::new(&song, Play::Song).render(frames);
        over += held(&song, at - 0.05).min(held(&song, at + 0.05));
        run(&mut song, std::slice::from_ref(&insert));
        assert_eq!(held(&song, at + 1.0), 0, "{name}");
        run(&mut song, &[delete(at + by)]);
        assert!(song.project().placements() > 1, "{name}");
        assert_same(name, &Stage::new(&song, Play::Song).render(frames), &whole);
    }
    assert!(over > 0, "継ぎ目に掛かる声が、どの素材にもない");
}
