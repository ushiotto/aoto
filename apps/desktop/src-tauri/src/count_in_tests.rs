//! 試し聞きを鳴らしているところから、カウントインつきで録る。

use aoto_core::Command;
use aoto_ipc::{AudioRefusalReason, PreviewState, RecordState, Request, TakeFate};

use super::{Studio, BLOCK, RATE};

/// 下げきるまでの 5 ミリ秒 (左右を別に数えて)。
const FALL: usize = 480;

/// 1 回の録音で、スピーカーから出たものと、録った音。
struct Heard {
    /// 録音を頼む直前の 1 ブロック。
    before: Vec<f32>,
    /// 録音を頼んだすぐあとの 1 ブロック。曲は、まだ止まっている。
    after: Vec<f32>,
    /// 再生を始めてからの全部: カウントインの 1 拍めから、録り終わりまで。
    song: Vec<f32>,
    take: Vec<f32>,
}

/// カウントイン 1 小節で、1 小節録る。`with` なら、録音を頼むまで 1 秒の音を試し聞きしていて、
/// カウントインのあいだと録っているあいだにも、もう 1 度頼む (断られる)。
fn recorded(with: bool) -> Heard {
    let mut studio = Studio::new(if with { "counted-heard" } else { "counted" });
    studio.edit(Command::CountInSet { bars: 1 });
    let _rung = studio.state.audio().previews().0.connect();
    let path = studio.dir.join("heard.wav");
    let second = crate::preview_tests::wav(48_000, &[(48_000, 0.5)]);
    std::fs::write(&path, second).expect("wav");
    let play = Request::SoundPlay {
        path,
        seen: None,
        over: false,
    };
    let refused = |studio: &Studio| {
        if with {
            assert_eq!(studio.refused(&play), AudioRefusalReason::Recording);
        }
    };
    if with {
        studio.run(&play);
        let errand = studio.state.audio().previews().0.next();
        crate::previews::preview_through(&studio.state.audio, errand.expect("an errand"));
    }
    studio.roll(4);
    let before = studio.pump(BLOCK).expect("out");
    studio.start();
    if with {
        let sound = studio.state.audio().status().preview.sound;
        assert_eq!(sound.expect("a sound").state, PreviewState::Ended);
    }
    let after = studio.pump(BLOCK).expect("out");
    studio.roll(3);
    assert_eq!(studio.state(), Some(RecordState::Waiting));

    studio.edit(Command::TransportStart);
    let mut song = Vec::new();
    // 120 BPM: カウントインの 2 秒と、録る 2 秒と、少し。
    for block in 0..410 {
        song.extend(studio.pump(BLOCK).expect("out"));
        studio.blocks += 1;
        if studio.blocks.is_multiple_of(5) {
            studio.state.tick_audio();
        }
        studio.write();
        match block {
            100 => {
                let playhead = studio.run(&Request::Show).playhead;
                assert!(playhead.count_in_left.is_some(), "{playhead:?}");
                assert_eq!(studio.state(), Some(RecordState::Waiting));
                refused(&studio);
            }
            300 => {
                assert_eq!(studio.state(), Some(RecordState::Recording));
                refused(&studio);
                studio.stop();
            }
            _ => {}
        }
    }
    let result = studio.finish();
    assert!(matches!(result.fate, TakeFate::Placed { .. }), "{result:?}");
    assert_eq!(result.frames, 2 * RATE, "カウントインは録らない");
    Heard {
        before,
        after,
        song,
        take: studio.sound(),
    }
}

/// 試し聞きは、カウントインの 1 拍めより前に、5 ミリ秒で下げきって終わる。カウントインの音も、録ったテイクも、
/// 試し聞きをしなかったときと 1 ビットも違わない。
#[test]
fn a_preview_is_gone_before_the_first_beat_of_a_count_in() {
    let bits = |data: &[f32]| data.iter().map(|it| it.to_bits()).collect::<Vec<_>>();
    let [plain, heard] = [false, true].map(recorded);
    let level = heard.before[0];
    assert!(level > 0.1, "試し聞きが鳴っている");
    assert!(heard.before.iter().all(|it| *it == level), "鳴り続けている");
    assert!(heard.after[0] > 0.1, "下げずに切れた");
    assert!(
        heard.after[FALL..].iter().all(|it| *it == 0.0),
        "5 ミリ秒のあと"
    );
    assert!(plain.song[..BLOCK].iter().any(|it| *it != 0.0), "1 拍め");
    assert!(bits(&heard.song) == bits(&plain.song), "カウントインと曲");
    assert!(bits(&heard.take) == bits(&plain.take), "録った音");
}
