//! 曲の配置の両端のフェード (#305) の音。
//!
//! 正解は、定義から書いたもの: フェードのない同じ曲の音に、拍についてまっすぐな大きさを掛ける。段差は、値のいつも同じ音で見る。

#![cfg(test)]

#[expect(
    dead_code,
    reason = "ほかのテストと分けあう道具で、ここでは使わないものがある"
)]
mod sampler_support;

use aoto_core::{ClipRef, Command, SongPosition};
use aoto_engine::plan::RenderPlan;
use aoto_engine::{Engine, Play};
use proptest::prelude::*;
use sampler_support::*;

const TRACK: usize = 2;
/// 120 BPM の 1 拍。
const BEAT: usize = 24_000;
/// 交代と、フェードを直したときに寄っていく長さ。
const MIX: usize = 48;

fn at(beats: f64) -> SongPosition {
    SongPosition::Beats(beats)
}

fn add(start: f64, length: f64) -> Command {
    Command::ArrangeAdd {
        track: TRACK.into(),
        scene: 1.into(),
        start: at(start),
        length: Some(length),
    }
}

fn fade(own: usize, rise: f64, fall: f64) -> Command {
    Command::ArrangeFade {
        track: TRACK.into(),
        placement: own.into(),
        fade_in: Some(rise),
        fade_out: Some(fall),
    }
}

fn split(own: usize, beat: f64) -> Command {
    Command::ArrangeSplit {
        track: TRACK.into(),
        placement: own.into(),
        at: at(beat),
    }
}

fn seek(beat: f64) -> Command {
    Command::TransportSeek { position: at(beat) }
}

fn loop_over(start: f64, end: f64) -> [Command; 2] {
    let (start, end) = (at(start), at(end));
    [
        Command::LoopSet { start, end },
        Command::LoopSetEnabled { enabled: true },
    ]
}

/// でたらめに見える、大きさ 0.5 までの音。
fn noise(frames: usize) -> Vec<f64> {
    let mut state = 77_u64;
    let next = |_| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 40) as f64 / (1_u64 << 24) as f64 - 0.5
    };
    (0..frames).map(next).collect()
}

/// `samples` の音の、`beats` 拍のクリップを置ける曲。まだ何も置いていない。動いている。
fn stage(samples: Vec<f64>, beats: f64) -> Studio {
    let mut studio = Studio::new(4.0, &[]);
    studio.run(&[Command::AudioTrackAdd {
        name: "Loops".to_owned(),
    }]);
    let asset = studio.add(sound(SR, &[samples]));
    studio.run(&[
        Command::ClipSetAudio {
            track: TRACK.into(),
            scene: 1.into(),
            asset: asset.into(),
            name: None,
        },
        Command::ClipSetLength {
            track: TRACK.into(),
            scene: ClipRef::from(1),
            beats,
        },
        Command::TransportStart,
    ]);
    studio
}

/// 値がいつも 0.5 の、10 秒の音。
fn level(beats: f64) -> Studio {
    stage(vec![0.5; 10 * SR as usize], beats)
}

fn engine() -> Engine {
    Engine::playing(SR, Play::Song)
}

fn render(engine: &mut Engine, plan: &RenderPlan, frames: usize) -> Vec<f32> {
    let mut out = vec![0.0_f32; frames * 2];
    engine.render(plan, &mut out);
    out.as_chunks::<2>()
        .0
        .iter()
        .map(|[left, _]| *left)
        .collect()
}

fn play(studio: &Studio, frames: usize) -> Vec<f32> {
    render(&mut engine(), &studio.plan(), frames)
}

/// `[0, end)` 拍の配置の、両端 `rise` と `fall` 拍のフェードの、フレーム `frame` での大きさ。
fn gain(frame: usize, end: f64, (rise, fall): (f64, f64)) -> f64 {
    let beat = frame as f64 / BEAT as f64;
    let part = |far: f64, over: f64| if far < over { far / over } else { 1.0 };
    part(beat, rise) * part(end - beat, fall)
}

fn largest_step(heard: &[f32]) -> f32 {
    let steps = heard.windows(2).map(|pair| (pair[1] - pair[0]).abs());
    steps.fold(0.0, f32::max)
}

#[test]
fn a_fade_is_the_sound_times_a_straight_line_over_the_beats() {
    for warps in [false, true] {
        let mut studio = stage(noise(6 * SR as usize), 8.0);
        if warps {
            // もとが 100 BPM の音を、120 で鳴らす。
            studio.run(&[Command::ClipSetWarpTempo {
                track: TRACK.into(),
                scene: ClipRef::from(1),
                bpm: 100.0,
            }]);
        }
        studio.run(&[add(0.0, 8.0)]);
        let plain = play(&studio, 8 * BEAT);
        for fades in [(3.0, 2.0), (8.0, 0.0), (0.0, 0.01), (3.0, 5.0)] {
            studio.run(&[fade(1, fades.0, fades.1)]);
            let heard = play(&studio, 8 * BEAT);
            for (frame, (heard, plain)) in heard.iter().zip(&plain).enumerate() {
                let expected = f64::from(*plain) * gain(frame, 8.0, fades);
                // 拍は tick で切り捨てる (1 フレームは 403 tick)。短いフェードでは、その 1 つぶん。
                let apart = (f64::from(*heard) - expected).abs();
                assert!(apart < 1e-5, "{warps} {fades:?} {frame}: {apart}");
            }
        }
    }
}

/// 真ん中で -6.0 dB、10 分の 1 のところで -20 dB。
#[test]
fn half_of_a_fade_is_six_decibels_down() {
    let mut studio = level(8.0);
    studio.run(&[add(0.0, 8.0), fade(1, 4.0, 2.0)]);
    let heard = play(&studio, 8 * BEAT);
    let db = |frame: usize| 20.0 * (heard[frame] / 0.5).log10();
    for (frame, wanted) in [
        (2 * BEAT, -6.0206),
        (4 * BEAT / 10, -20.0),
        (5 * BEAT, 0.0),
        (7 * BEAT, -6.0206),
    ] {
        assert!((db(frame) - wanted).abs() < 0.001, "{frame}: {}", db(frame));
    }
}

/// くり返すクリップの上でも、フェードは配置に 1 度だけ: 周の頭で、また始まることはない。
#[test]
fn a_repeated_clip_fades_once_over_the_placement() {
    let mut studio = level(1.0);
    studio.run(&[add(0.0, 8.0), fade(1, 5.0, 3.0)]);
    let heard = play(&studio, 8 * BEAT);
    for (frame, heard) in heard.iter().enumerate() {
        let apart = (f64::from(*heard) - 0.5 * gain(frame, 8.0, (5.0, 3.0))).abs();
        // 周が替わる 1 ms は、前の周が、替わったときの大きさのまま残る。
        let most = if frame % BEAT <= MIX {
            0.5 * MIX as f64 / (3 * BEAT) as f64
        } else {
            1e-6
        };
        assert!(apart <= most, "{frame}: {apart}");
    }
}

#[test]
fn a_split_outside_the_fades_changes_no_bit_and_one_inside_ends_the_fade_there() {
    let mut studio = stage(noise(6 * SR as usize), 2.0);
    studio.run(&[add(0.0, 8.0)]);
    let plain = play(&studio, 9 * BEAT);
    studio.run(&[fade(1, 3.0, 2.0)]);
    let whole = play(&studio, 9 * BEAT);
    studio.run(&[split(1, 3.0), split(2, 4.3), split(3, 6.0)]);
    assert_eq!(play(&studio, 9 * BEAT), whole);
    studio.run(&[Command::Undo, Command::Undo, Command::Undo, split(1, 1.5)]);
    let cut = play(&studio, 9 * BEAT);
    // 左は、左の終わりで 1 になる。右は、はじめから 1。
    let share = |frame: usize| f64::from(cut[frame]) / f64::from(plain[frame]);
    assert!((share(18_000) - 0.5).abs() < 1e-4, "{}", share(18_000));
    assert_eq!(cut[36_000..6 * BEAT], plain[36_000..6 * BEAT]);
    assert_eq!(cut[6 * BEAT..], whole[6 * BEAT..]);
}

/// 分けたままの続きは 1 つの音だが、分けた境にフェードを付ければ、そこで下がり、また上がる。
#[test]
fn a_fade_on_the_joint_of_a_split_is_heard() {
    let mut studio = level(8.0);
    studio.run(&[add(0.0, 8.0), split(1, 4.0)]);
    for (left, right) in [(1.0, 0.0), (0.0, 1.0), (1.0, 2.0)] {
        studio.run(&[fade(1, 0.0, left), fade(2, right, 0.0)]);
        let heard = play(&studio, 8 * BEAT);
        for (frame, heard) in heard.iter().enumerate() {
            let expected = match frame.checked_sub(4 * BEAT) {
                None => gain(frame, 4.0, (0.0, left)),
                // 境のあとの 1 ms は、前の音と混ざっている。
                Some(since) if since <= MIX => continue,
                Some(since) => gain(since, 4.0, (right, 0.0)),
            };
            let apart = (f64::from(*heard) - 0.5 * expected).abs();
            assert!(apart < 1e-6, "{left} {right} {frame}: {apart}");
        }
    }
}

/// フェードの途中から鳴らしても、立ち上げる 1 ms のあとは、頭から鳴らしたのと同じ大きさ。
#[test]
fn starting_inside_a_fade_joins_the_same_line() {
    let mut studio = level(8.0);
    studio.run(&[add(0.0, 8.0), fade(1, 4.0, 4.0)]);
    let whole = play(&studio, 8 * BEAT);
    for beat in [1, 5] {
        studio.run(&[seek(beat as f64)]);
        let heard = play(&studio, BEAT);
        for (frame, heard) in heard.iter().enumerate().skip(MIX + 1) {
            let apart = (heard - whole[beat * BEAT + frame]).abs();
            assert!(apart < 1e-6, "{beat} {frame}: {apart}");
        }
    }
}

/// ループの終わりがフェードの途中にあっても、折り返す直前のフレームまで、式どおりの大きさ (折り返した先の拍を、先に見ない)。
#[test]
fn a_loop_that_turns_inside_a_fade_keeps_the_line_to_its_last_frame() {
    for (fades, from, until) in [
        // 終わりのフェードの途中で、フェードのないところへ戻る。
        ((0.0, 4.0), 1.0, 6.3),
        ((0.0, 4.0), 1.0, 6.300_01),
        // 始まりのフェードの途中で、その前か、もっと前へ戻る。
        ((6.0, 0.0), 1.0, 3.3),
        ((6.0, 0.0), 0.0, 3.300_01),
        // 折り返す先も、別のフェードの途中。
        ((3.0, 4.0), 2.0, 5.7),
    ] {
        let mut studio = level(8.0);
        studio.run(&[add(0.0, 8.0), fade(1, fades.0, fades.1)]);
        studio.run(&loop_over(from, until));
        let (turn, lap) = (until * BEAT as f64, (until - from) * BEAT as f64);
        for size in [1, 63, 64, 65, 512, 4 * BEAT] {
            let (plan, mut engine) = (studio.plan(), engine());
            let mut heard = Vec::new();
            while heard.len() < 7 * BEAT {
                heard.extend(render(&mut engine, &plan, size));
            }
            let (mut laps, mut since) = (0.0, MIX + 1);
            for (frame, heard) in heard.iter().enumerate() {
                // 折り返すのは、ループの終わりの拍を含むフレーム。
                let turns = ((frame as f64 + 1.0 - 1e-6 - turn) / lap).ceil().max(0.0);
                since = if turns > laps { 0 } else { since + 1 };
                laps = turns;
                // 折り返してからの 1 ms は、前の音と混ざっている。
                if since <= MIX {
                    continue;
                }
                let own = frame as f64 - turns * lap;
                let beat = own / BEAT as f64;
                let rise = if beat < fades.0 { beat / fades.0 } else { 1.0 };
                let fall = if 8.0 - beat < fades.1 {
                    (8.0 - beat) / fades.1
                } else {
                    1.0
                };
                let apart = (f64::from(*heard) - 0.5 * rise * fall).abs();
                assert!(
                    apart < 1e-5,
                    "{fades:?} {from}..{until} {size} {frame}: {apart}"
                );
            }
        }
    }
}

/// 途中でテンポが変わっても、曲の同じ拍で同じ大きさ。
#[test]
fn a_fade_stays_on_its_beats_when_the_tempo_changes() {
    let mut studio = level(16.0);
    studio.run(&[add(0.0, 16.0), fade(1, 4.0, 0.0)]);
    let mut engine = engine();
    let mut heard = render(&mut engine, &studio.plan(), 2 * BEAT);
    studio.run(&[Command::TempoSet { bpm: 60.0 }]);
    heard.extend(render(&mut engine, &studio.plan(), 4 * BEAT));
    // 2 拍のあと、1 拍が倍の長さになる: 4 拍めは、もう 4 拍ぶん先。
    for (frame, beat) in [
        (BEAT, 1.0),
        (2 * BEAT, 2.0),
        (4 * BEAT, 3.0),
        (5 * BEAT, 3.5),
    ] {
        let apart = (heard[frame] - 0.5 * beat / 4.0).abs();
        assert!(apart < 1e-5, "{frame}: {apart}");
    }
    assert!(largest_step(&heard) < 1e-4);
}

/// 値のいつも同じ音で、境・折り返し・頭出し・鳴らしながらの編集のどこにも、交代の 1 ms より急な段差がない。
#[test]
fn nothing_steps_faster_than_the_mix_of_one_millisecond() {
    // 新しい音の重みは `1 - (1 - t)^2` で増えるので、いちばん急なのは最初の 1 フレーム。
    let most = 0.5 * (1.0 - (MIX as f32 / (MIX as f32 + 1.0)).powi(2)) + 1e-4;
    let mut studio = level(4.0);
    studio.run(&[
        add(0.0, 4.0),
        add(4.0, 4.0),
        add(8.0, 8.0),
        fade(1, 1.0, 0.0),
    ]);
    let mut engine = engine();
    let mut heard = render(&mut engine, &studio.plan(), 2 * BEAT);
    let mut after = |studio: &mut Studio, commands: &[Command], frames: usize, what: &str| {
        studio.run(commands);
        let last = heard.last().copied().expect("a frame");
        let mut now = vec![last];
        now.extend(render(&mut engine, &studio.plan(), frames));
        let step = largest_step(&now);
        assert!(step <= most, "{what}: {step} > {most}");
        heard = now;
    };
    let own = &mut studio;
    after(own, &[], BEAT, "いつもの大きさ");
    after(
        own,
        &[fade(1, 0.0, 4.0)],
        BEAT / 2,
        "鳴っているところにフェードを付ける",
    );
    after(own, &[fade(1, 0.0, 0.0)], 20, "外す");
    after(
        own,
        &[fade(1, 4.0, 0.0)],
        10,
        "寄っていく途中で、また替える",
    );
    after(
        own,
        &[fade(1, 0.0, 0.0), fade(2, 2.0, 1.0)],
        2 * BEAT,
        "境の先が 0 から",
    );
    after(own, &[split(2, 6.0)], BEAT, "分ける");
    after(own, &[fade(2, 0.0, 0.5)], BEAT, "分けた境に付ける");
    after(own, &[fade(4, 6.0, 2.0)], 3 * BEAT, "次の配置");
    after(own, &[seek(9.0)], BEAT, "頭出し");
    after(own, &loop_over(8.5, 10.0), 4 * BEAT, "折り返し");
    after(own, &[seek(1.0)], BEAT, "別の配置へ");
    after(own, &[seek(8.2), Command::TransportStop], BEAT, "止める");
}

fn deed() -> impl Strategy<Value = Command> {
    let which = || 1usize..5;
    let beat = || (0u32..80).prop_map(|step| f64::from(step) / 11.0);
    let long = || (0u32..30).prop_map(|step| f64::from(step) / 11.0);
    prop_oneof![
        6 => (which(), long(), long()).prop_map(|(own, rise, fall)| fade(own, rise, fall)),
        2 => (beat(), long()).prop_map(|(start, long)| add(start, long + 0.1)),
        2 => (which(), beat()).prop_map(|(own, beat)| split(own, beat)),
        1 => beat().prop_map(seek),
        1 => (beat(), long()).prop_map(|(start, long)| {
            let [range, _] = loop_over(start, start + long + 0.3);
            range
        }),
        1 => any::<bool>().prop_map(|enabled| Command::LoopSetEnabled { enabled }),
        1 => (60.0f64..240.0).prop_map(|bpm| Command::TempoSet { bpm }),
        1 => any::<bool>().prop_map(|enabled| Command::ClipSetWarp {
            track: TRACK.into(),
            scene: ClipRef::from(1),
            enabled,
        }),
        1 => Just(Command::Undo),
        1 => Just(Command::TransportToggle),
    ]
}

proptest! {
    #![proptest_config(aoto_cases::usual(96))]

    /// ブロックの切り方でも、中身が同じ計画への取り替えでも、1 ビットも変わらない。
    #[test]
    fn blocks_and_equal_plans_change_no_bit_of_a_fade(
        steps in prop::collection::vec((deed(), 1usize..9_000), 1..16),
        cuts in prop::collection::vec(1usize..700, 1..6),
    ) {
        let mut studio = stage(noise(20_000), 1.0);
        studio.run(&[add(0.0, 3.0), add(3.0, 4.0), fade(1, 1.0, 0.5), fade(2, 0.7, 2.0)]);
        let (mut whole, mut parts) = (engine(), engine());
        let mut cuts = cuts.iter().copied().cycle();
        for (command, frames) in steps {
            let _ = studio.session.dispatch(&command);
            let expected = render(&mut whole, &studio.plan(), frames);
            let mut heard = Vec::new();
            while heard.len() < frames {
                let run = cuts.next().unwrap_or(1).min(frames - heard.len());
                heard.extend(render(&mut parts, &studio.plan(), run));
            }
            prop_assert_eq!(&heard, &expected);
        }
    }
}
