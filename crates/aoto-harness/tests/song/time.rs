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
