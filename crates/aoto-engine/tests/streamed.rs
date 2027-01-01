//! 少しずつ読む音 (#143) を、エンジンを通して確かめる。正解は、同じ音をまるごと置いて鳴らしたもの。
//!
//! - 塊が揃っていれば、どう鳴らしても、どこで切っても、1 ビットも違わない。
//! - 塊が遅れても、段差はない。届けば、曲と合った位置から鳴る。

#![cfg(test)]

#[expect(
    dead_code,
    reason = "ほかのテストと分けあう下ごしらえで、ここでは使わないものもある"
)]
mod sampler_support;

use aoto_core::{AssetSource, ClipParam, Command, Generation, SampleRate, SongPosition};
use aoto_engine::larder::{larder, Keeper, Place};
use aoto_engine::plan::RenderPlan;
use aoto_engine::Engine;
use aoto_pcm::{Piece, Samples, Seal, Shelf, SoundKey, Survey, Surveyor, PIECE_FRAMES};
use proptest::prelude::*;
use sampler_support::*;

/// 立ち上げと消すのにかける長さ。
const FADE: usize = 240;

/// 同じ 1 つのクリップを、まるごと鳴らす計画と、少しずつ鳴らす計画。
struct Pair {
    studio: Studio,
    long: Samples,
    source: AssetSource,
    pieces: Vec<Option<Piece>>,
}

fn cut(survey: &Survey, samples: &[f64], index: usize) -> Piece {
    let step = if survey.is_stereo() { 2 } else { 1 };
    let mut loader = survey.piece(index).expect("a piece");
    let frames = loader.frames();
    let at = |frame: u64| usize::try_from(frame).expect("small") * step;
    loader.push(&samples[at(frames.start)..at(frames.end)]);
    loader.finish().expect("whole")
}

impl Pair {
    fn new(channels: &[Vec<f64>], rate: u32) -> Self {
        let mut studio = Studio::new(4.0, &[]);
        studio.run(&[
            Command::AudioTrackAdd {
                name: "Long".to_owned(),
            },
            Command::SceneAdd {
                name: "B".to_owned(),
            },
        ]);
        let asset = studio.add(sound(rate, channels));
        studio.run(&[
            Command::ClipSetAudio {
                track: 2.into(),
                scene: 1.into(),
                asset: asset.into(),
                name: None,
            },
            Command::ClipSetLength {
                track: 2.into(),
                scene: 1.into(),
                beats: 64.0,
            },
        ]);
        let source = studio.session.project().assets[asset - 1].source.clone();
        let samples: Vec<f64> = (0..channels[0].len())
            .flat_map(|frame| channels.iter().map(move |own| own[frame]))
            .collect();
        let hz = SampleRate::new(rate).expect("rate");
        let count = u16::try_from(channels.len()).expect("channels");
        let mut surveyor = Surveyor::new(source.frames, count, hz).expect("room");
        surveyor.push(&samples, |_| Seal([0; 32]));
        let survey = surveyor.finish(|_| Seal([0; 32])).expect("whole");
        let pieces = (0..survey.pieces()).map(|index| Some(cut(&survey, &samples, index)));
        let pieces = pieces.collect();
        let mut shelf = Shelf::new(1 << 30);
        let key = SoundKey::streamed(&source);
        let room = shelf.reserve(key.bytes()).expect("room");
        shelf
            .insert_survey(room, source.content, survey)
            .expect("room");
        Self {
            studio,
            long: shelf.lend([key]),
            source,
            pieces,
        }
    }

    fn place(&self, piece: usize) -> Place {
        Place {
            sound: SoundKey::streamed(&self.source),
            piece,
        }
    }

    fn lend(&mut self, keeper: &mut Keeper, piece: usize) {
        if let Some(own) = self.pieces[piece].take() {
            keeper.lend(self.place(piece), own).expect("room");
        }
    }

    fn plans(&self) -> [RenderPlan; 2] {
        let session = &self.studio.session;
        let (project, runtime) = (session.project(), session.runtime());
        [&self.studio.samples(), &self.long].map(|samples| {
            RenderPlan::with_samples(Generation::FIRST, project, runtime, samples, SR)
        })
    }

    fn run(&mut self, command: Command) {
        // 合わない設定 (空の区間など) は、断られるだけ。
        let _ = self.studio.session.dispatch(&command);
    }
}

fn render(engine: &mut Engine, plan: &RenderPlan, frames: usize) -> Vec<[f32; 2]> {
    let mut out = vec![0.0_f32; frames * 2];
    engine.render(plan, &mut out);
    out.as_chunks::<2>().0.to_vec()
}

fn launch() -> Command {
    Command::ClipLaunch {
        track: 2.into(),
        scene: 1.into(),
    }
}

fn set(param: ClipParam, value: f32) -> Command {
    Command::ClipSetSound {
        track: 2.into(),
        scene: 1.into(),
        param,
        value,
    }
}

fn noise(seed: u32, frames: usize) -> Vec<f64> {
    let mut state = seed | 1;
    let next = |_| {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f64::from(state >> 16) / 65_536.0 - 0.5
    };
    (0..frames).map(next).collect()
}

/// 塊の境の近くを、よく選ぶフレーム。
fn frame() -> impl Strategy<Value = u64> {
    let near = (0_u64..4, 0_u64..800);
    let near = near.prop_map(|(n, off)| (n * PIECE_FRAMES as u64 + off).saturating_sub(400));
    prop_oneof![2 => near, 1 => 0_u64..100_000]
}

/// 鳴らしながらでも、止めていてもできる変更。
fn change() -> impl Strategy<Value = Vec<Command>> {
    let (track, scene) = (2.into(), 1.into());
    let one = |command| vec![command];
    prop_oneof![
        2 => Just(vec![launch()]),
        2 => (frame(), 1_u64..60_000).prop_map(move |(start, length)| one(Command::ClipSetRegion {
            track,
            scene,
            start,
            end: start + length,
        })),
        2 => frame().prop_map(move |frame| one(Command::ClipSetStart { track, scene, frame })),
        4 => (frame(), prop_oneof![1_u64..300, 1_u64..50_000]).prop_map(move |(start, length)| vec![
            Command::ClipSetLoop { track, scene, start, end: start + length },
            Command::ClipSetLoopEnabled { track, scene, enabled: true },
        ]),
        1 => Just(one(Command::ClipSetLoopEnabled { track, scene, enabled: false })),
        2 => (0_f32..60.0).prop_map(move |ms| one(set(ClipParam::LoopFadeMs, ms))),
        1 => Just(one(set(ClipParam::LoopFadeMs, 0.0))),
        1 => (0_f32..400.0).prop_map(move |ms| one(set(ClipParam::FadeInMs, ms))),
        1 => (0_f32..400.0).prop_map(move |ms| one(set(ClipParam::FadeOutMs, ms))),
        2 => (-24_i8..=24).prop_map(move |by| one(set(ClipParam::Transpose, f32::from(by)))),
        1 => (-50_i8..=50).prop_map(move |by| one(set(ClipParam::Fine, f32::from(by)))),
        1 => (60_u16..200).prop_map(move |bpm| one(Command::TempoSet { bpm: f64::from(bpm) })),
        1 => (0_u8..32).prop_map(move |beat| one(Command::TransportSeek {
            position: SongPosition::Beats(f64::from(beat) / 4.0),
        })),
    ]
}

proptest! {
    #![proptest_config(aoto_cases::usual(64))]

    /// 塊が揃っていれば: どの高さ、ループ、フェード、テンポ、始まり、頭出し、鳴らしながらの変更でも、ブロックをどう切っても、
    /// まるごと置いた音と 1 ビットも違わない。
    #[test]
    fn with_every_piece_in_time_it_is_the_whole_sound_bit_for_bit(
        seed: u32,
        frames in 60_000_usize..100_000,
        stereo: bool,
        rate in prop_oneof![Just(48_000_u32), Just(44_100), Just(96_000)],
        before in prop::collection::vec(change(), 0..6),
        script in prop::collection::vec((change(), 1_usize..9_000, 1_usize..2_000), 1..8),
    ) {
        let mut channels = vec![noise(seed, frames)];
        if stereo {
            channels.push(noise(seed.wrapping_add(77), frames));
        }
        let mut pair = Pair::new(&channels, rate);
        let (mut keeper, kept) = larder(8);
        for piece in 0..pair.pieces.len() {
            pair.lend(&mut keeper, piece);
        }
        let [mut whole, mut long] = [Engine::new(SR), Engine::new(SR)];
        long.stock(kept);
        before.into_iter().flatten().for_each(|command| pair.run(command));
        pair.run(launch());
        let mut heard = false;
        for (commands, length, block) in script {
            let [one, other] = pair.plans();
            let expected = render(&mut whole, &one, length);
            let mut found = Vec::new();
            while found.len() < length {
                found.extend(render(&mut long, &other, block.min(length - found.len())));
            }
            heard |= expected.iter().any(|frame| *frame != [0.0; 2]);
            for (at, (found, expected)) in found.iter().zip(&expected).enumerate() {
                prop_assert_eq!(found.map(f32::to_bits), expected.map(f32::to_bits), "{}", at);
            }
            for command in commands {
                pair.run(command);
            }
        }
        prop_assume!(heard);
    }

    /// 塊がいつ届いても: 音量は 1 フレームに 1/240 までしか動かず、もとの音より大きくならず、届いたあとは、まるごとの音と
    /// 1 ビットも違わないところへ戻る。
    #[test]
    fn a_late_piece_makes_no_step_and_the_song_keeps_its_place(
        seed: u32,
        by in -12_i8..=24,
        loops in prop::option::of((frame(), 20_000_u64..60_000, 0_f32..30.0)),
        begin in frame(),
        arrivals in prop::collection::vec(0_usize..50, 4),
        block in 64_usize..1_200,
    ) {
        let frames = 4 * PIECE_FRAMES - 1_000;
        // 左はいつも 0.5: そのまま音量が読める。右は、位置の分かる雑音。
        let mut pair = Pair::new(&[vec![0.5; frames], noise(seed, frames)], SR);
        let (track, scene) = (2.into(), 1.into());
        pair.run(set(ClipParam::Transpose, f32::from(by)));
        pair.run(Command::ClipSetStart { track, scene, frame: begin.min(90_000) });
        if let Some((start, length, fade)) = loops {
            pair.run(set(ClipParam::LoopFadeMs, fade));
            pair.run(Command::ClipSetLoop { track, scene, start, end: start + length });
            pair.run(Command::ClipSetLoopEnabled { track, scene, enabled: true });
        }
        pair.run(launch());
        let (mut keeper, kept) = larder(8);
        let [mut whole, mut long] = [Engine::new(SR), Engine::new(SR)];
        long.stock(kept);
        let [one, other] = pair.plans();
        let (mut before, mut quiet) = (None, 0);
        for turn in 0..80 {
            for (piece, arrival) in arrivals.iter().enumerate() {
                if *arrival == turn {
                    pair.lend(&mut keeper, piece);
                    quiet = 0;
                }
            }
            let expected = render(&mut whole, &one, block);
            let found = render(&mut long, &other, block);
            for (found, expected) in found.iter().zip(&expected) {
                let all = arrivals.iter().all(|arrival| *arrival <= turn);
                if all && quiet > 2 * FADE {
                    prop_assert_eq!(found.map(f32::to_bits), expected.map(f32::to_bits));
                }
                quiet += 1;
                // どこでも、もとの音より大きくない。
                for (found, expected) in found.iter().zip(expected) {
                    prop_assert!(found.abs() <= expected.abs() + 1e-5);
                }
                // もとの音の、何倍か。クリップの自分のフェードで、左がほとんど聞こえないところでは、読めない。
                if expected[0].abs() < 0.01 {
                    before = None;
                    continue;
                }
                let gain = found[0] / expected[0];
                prop_assert!((-1e-6..=1.0 + 1e-6).contains(&gain), "{}", gain);
                prop_assert!((found[1] - gain * expected[1]).abs() < 1e-4, "左と右で同じ");
                if let Some(before) = before {
                    let step: f32 = gain - before;
                    prop_assert!(step.abs() <= 1.0 / FADE as f32 + 1e-5, "{}", step);
                }
                before = Some(gain);
            }
        }
    }
}

/// 塊が 1 つもなければ無音で、口がなくても、止まりも落ちもしない。
#[test]
fn without_pieces_there_is_only_silence() {
    let mut pair = Pair::new(&[vec![0.5; 70_000]], SR);
    pair.run(launch());
    let [one, other] = pair.plans();
    assert!(render(&mut Engine::new(SR), &one, 4_000)[3_000] != [0.0; 2]);
    let out = render(&mut Engine::new(SR), &other, 4_000);
    assert!(out.iter().all(|frame| *frame == [0.0; 2]));
}

/// 塊の最後のフレームは、次の塊がなくても鳴る。次の塊の頭で、ちょうど消えきっている。
#[test]
fn the_last_frame_before_a_missing_piece_still_sounds() {
    let level = out_level();
    for begin in [PIECE_FRAMES - 1_000, PIECE_FRAMES - 100] {
        let mut pair = Pair::new(&[vec![0.5; 70_000]], SR);
        pair.run(Command::ClipSetStart {
            track: 2.into(),
            scene: 1.into(),
            frame: begin as u64,
        });
        pair.run(launch());
        let (mut keeper, kept) = larder(4);
        pair.lend(&mut keeper, 0);
        let mut engine = Engine::new(SR);
        engine.stock(kept);
        let [_, other] = pair.plans();
        let out = render(&mut engine, &other, 1_500);
        let left = PIECE_FRAMES - begin;
        for (frame, heard) in out.iter().enumerate().skip(60) {
            let wanted = (left.saturating_sub(frame + 1)).min(FADE) as f32 / FADE as f32;
            let ratio = heard[0] / level;
            assert!((ratio - wanted).abs() < 1e-4, "{begin} {frame}: {ratio}");
        }
    }
}

/// 0.5 のモノラルの音が、何も変えないトラックを通ったときの大きさ。
fn out_level() -> f32 {
    let mut pair = Pair::new(&[vec![0.5; 70_000]], SR);
    pair.run(launch());
    let [one, _] = pair.plans();
    render(&mut Engine::new(SR), &one, 1_000)[900][0]
}
