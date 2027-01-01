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

use std::collections::BTreeSet;

use aoto_core::{
    AssetSource, Beats, ClipParam, Command, Generation, LaunchQuantize, SampleRate, SongPosition,
};
use aoto_engine::larder::{larder, starts, Keeper, News, Place, Stay};
use aoto_engine::plan::RenderPlan;
use aoto_engine::{Engine, Play};
use aoto_pcm::{Piece, Samples, Seal, Shelf, SoundKey, Survey, Surveyor, PIECE_FRAMES};
use proptest::prelude::*;
use sampler_support::*;

/// 立ち上げと消すのにかける長さ。
const FADE: usize = 240;
/// 離した音が消えるまでのフレーム数。
const RELEASE: u64 = 240;
/// 交代の長さ。前の音と次の音の、両方が鳴る。
const TURN: u64 = 48;
/// 止め方と、止めたフレームから決まる、そのあとに欠けるフレームの数。
type Ending = (Option<Command>, fn(u64) -> u64);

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
            keeper
                .lend(self.place(piece), own, Stay::Kept)
                .expect("room");
        }
    }

    fn plans(&self) -> [RenderPlan; 2] {
        let session = &self.studio.session;
        let (project, runtime) = (session.project(), session.runtime());
        [&self.studio.samples(), &self.long].map(|samples| {
            RenderPlan::with_samples(Generation::FIRST, project, runtime, samples, SR)
        })
    }

    /// 鳴り始めうるところの塊を、先に貸す。貸した数を返す。
    fn lend_starts(&mut self, keeper: &mut Keeper) -> usize {
        let session = &self.studio.session;
        let rate = SampleRate::new(SR).expect("rate");
        let playhead = session.runtime().transport().position();
        let places = starts(session.project(), &self.long, rate, playhead);
        for place in &places {
            self.lend(keeper, place.piece);
        }
        places.len()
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
        loops in prop::option::of((
            frame(),
            prop_oneof![2 => 20_000_u64..60_000, 1 => 30_u64..2_000],
            prop_oneof![1 => Just(0.0), 2 => 0_f32..30.0],
        )),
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

/// 読む側の代わり: 頼まれた塊を、`delay` フレームたってから貸す。
struct Reader {
    keeper: Keeper,
    delay: usize,
    now: usize,
    reading: Vec<(usize, usize)>,
    /// 読んだ塊の数。
    read: usize,
    late: u64,
}

impl Reader {
    fn new(keeper: Keeper, delay: usize) -> Self {
        Self {
            keeper,
            delay,
            now: 0,
            reading: Vec::new(),
            read: 0,
            late: 0,
        }
    }

    /// `passed` フレーム鳴らしたあとの 1 仕事。
    fn work(&mut self, pair: &mut Pair, passed: usize) {
        self.now += passed;
        while let Some((place, piece)) = self.keeper.reclaim() {
            pair.pieces[place.piece] = Some(piece);
        }
        while let Some(news) = self.keeper.news() {
            match news {
                News::Wanted { place, .. } => {
                    let known = self.reading.iter().any(|(_, piece)| *piece == place.piece);
                    if !known && !self.keeper.has_lent(&place) {
                        self.reading.push((self.now + self.delay, place.piece));
                    }
                }
                News::Late { sound, frames } => {
                    assert_eq!(sound, SoundKey::streamed(&pair.source));
                    self.late += frames;
                }
            }
        }
        let now = self.now;
        for (_, index) in self.reading.extract_if(.., |(due, _)| *due <= now) {
            let piece = pair.pieces[index].take().expect("戻っている");
            let lent = self.keeper.lend(pair.place(index), piece, Stay::Passing);
            lent.expect("room");
            self.read += 1;
        }
    }
}

proptest! {
    #![proptest_config(aoto_cases::usual(64))]

    /// 先に貸すのは、鳴り始めうるところの塊 ([`starts`]) だけ。あとは頼まれてから、0.1 秒かけて読んでも、どの高さ、どのループでも、1 フレームも欠けない。
    /// 同時に借りているのは、それと、先の 4 つと、読み終えて戻るところの 2 つまで。
    #[test]
    fn what_a_voice_asks_for_is_enough_and_goes_back(
        seed: u32,
        by in -24_i8..=24,
        loops in prop::option::of((frame(), prop_oneof![1_u64..2_000, 1_u64..120_000], 0_f32..60.0)),
        begin in frame(),
        block in 32_usize..1_200,
        delay in 0_usize..4_800,
    ) {
        let frames = 5 * PIECE_FRAMES - 3_000;
        let mut pair = Pair::new(&[noise(seed, frames)], SR);
        let (track, scene) = (2.into(), 1.into());
        pair.run(set(ClipParam::Transpose, f32::from(by)));
        let begin = begin.min(frames as u64 - 1_000);
        pair.run(Command::ClipSetStart { track, scene, frame: begin });
        if let Some((start, length, fade)) = loops {
            pair.run(set(ClipParam::LoopFadeMs, fade));
            pair.run(Command::ClipSetLoop { track, scene, start, end: start + length });
            pair.run(Command::ClipSetLoopEnabled { track, scene, enabled: true });
        }
        pair.run(launch());
        let (mut keeper, kept) = larder(12);
        let most = 6 + pair.lend_starts(&mut keeper);
        let mut reader = Reader::new(keeper, delay);
        let [mut whole, mut long] = [Engine::new(SR), Engine::new(SR)];
        long.stock(kept);
        let [one, other] = pair.plans();
        let mut done = 0;
        while done < 120_000 {
            let expected = render(&mut whole, &one, block);
            let found = render(&mut long, &other, block);
            for (at, (found, expected)) in found.iter().zip(&expected).enumerate() {
                prop_assert_eq!(found.map(f32::to_bits), expected.map(f32::to_bits), "{}", done + at);
            }
            reader.work(&mut pair, block);
            prop_assert!(reader.keeper.lent() <= most);
            done += block;
        }
        prop_assert_eq!(reader.late, 0);
    }
}

proptest! {
    #![proptest_config(aoto_cases::usual(64))]

    /// 鳴らしているあいだに、まるごと置くか少しずつ読むかが、何度替わっても、替わらなかったのと 1 ビットも違わない。
    #[test]
    fn a_sound_that_changes_its_way_while_it_plays_is_not_heard_to(
        seed: u32,
        frames in 60_000_usize..100_000,
        before in prop::collection::vec(change(), 0..6),
        script in prop::collection::vec((change(), any::<bool>(), 1_usize..9_000), 1..10),
    ) {
        let mut pair = Pair::new(&[noise(seed, frames)], SR);
        let (mut keeper, kept) = larder(8);
        for piece in 0..pair.pieces.len() {
            pair.lend(&mut keeper, piece);
        }
        for command in before.into_iter().flatten() {
            pair.run(command);
        }
        pair.run(launch());
        let (mut still, mut turning) = (Engine::new(SR), Engine::new(SR));
        turning.stock(kept);
        let mut compare = |pair: &Pair, long: bool, frames| {
            // 1 つの計画を鳴らせるのは、1 つのエンジンだけ。
            let [whole, _] = pair.plans();
            let expected = render(&mut still, &whole, frames);
            let plan = pair.plans().into_iter().nth(usize::from(long)).expect("two");
            let found = render(&mut turning, &plan, frames);
            for (at, (found, expected)) in found.iter().zip(&expected).enumerate() {
                prop_assert_eq!(found.map(f32::to_bits), expected.map(f32::to_bits), "{}", at);
            }
            Ok(())
        };
        for (commands, long, frames) in script {
            // 読み方だけが替わるときと、ほかの変更と一緒に替わるとき。
            compare(&pair, long, frames)?;
            for command in commands {
                pair.run(command);
            }
            compare(&pair, !long, frames)?;
        }
    }
}

/// 鳴っている音は、鳴り始めたときの読み方のまま。替わるのは、次に鳴り始めるとき。
#[test]
fn a_sounding_clip_keeps_its_way_until_it_starts_again() {
    let silent = |out: &[[f32; 2]]| out.iter().all(|frame| *frame == [0.0; 2]);
    for starts_long in [false, true] {
        let mut pair = Pair::new(&[noise(5, 90_000)], SR);
        pair.run(Command::LaunchSetQuantize {
            quantize: LaunchQuantize::None,
        });
        pair.run(launch());
        // 塊は 1 つも貸さない: 少しずつ読む音は、鳴らない。
        let (_keeper, kept) = larder(8);
        let mut engine = Engine::new(SR);
        engine.stock(kept);
        let pick = |[whole, streamed]: [RenderPlan; 2], long| if long { streamed } else { whole };
        render(&mut engine, &pick(pair.plans(), starts_long), 4_800);
        let after = render(&mut engine, &pick(pair.plans(), !starts_long), 9_600);
        assert_eq!(silent(&after[480..]), starts_long, "the sounding one");
        pair.run(launch());
        render(&mut engine, &pick(pair.plans(), !starts_long), 4_800);
        let next = render(&mut engine, &pick(pair.plans(), !starts_long), 4_800);
        assert_eq!(silent(&next), !starts_long, "the next start");
    }
}

/// 再生中の曲を 5 秒鳴らす: 先に貸すのは [`starts`] だけで、あとは頼まれてから `delay` フレームで貸す。まるごとの音と 1 ビットも違わず、
/// 1 フレームも欠けない。
fn song_is_whole(pair: &mut Pair, block: usize, delay: usize) {
    let (mut keeper, kept) = larder(40);
    pair.lend_starts(&mut keeper);
    let mut reader = Reader::new(keeper, delay);
    let [mut whole, mut long] = [(); 2].map(|()| Engine::playing(SR, Play::Song));
    long.stock(kept);
    let [one, other] = pair.plans();
    let mut done = 0;
    while done < 240_000 {
        let expected = render(&mut whole, &one, block);
        let found = render(&mut long, &other, block);
        for (at, (found, expected)) in found.iter().zip(&expected).enumerate() {
            let [found, expected] = [found, expected].map(|own| own.map(f32::to_bits));
            assert_eq!(found, expected, "{}", done + at);
        }
        reader.work(pair, block);
        done += block;
    }
    assert_eq!(reader.late, 0);
}

/// 曲にだけあるくり返す配置 (スロットは空) の、要るところ 1 つずつ。1 周は 10 拍 = 塊 7 つあまりで、発音が先に頼む 4 つより長い: 先に貸して
/// いなければ、間に合わない。
#[test]
fn a_repeating_placement_has_the_pieces_it_turns_to() {
    let (track, scene) = (2.into(), 1.into());
    let beats = SongPosition::Beats;
    let split = vec![
        // うしろ半分だけを残す: 周の 3 拍めから始まり、7 拍あとで、クリップの頭へ戻る。
        Command::ArrangeSplit {
            track,
            placement: 1.into(),
            at: beats(13.0),
        },
        Command::ArrangeRemove {
            track,
            placement: 1.into(),
        },
    ];
    let jump = vec![
        // 2 周めの 8 拍めから、2 周めの 3 拍めへ戻る。
        Command::LoopSet {
            start: beats(13.0),
            end: beats(18.0),
        },
        Command::LoopSetEnabled { enabled: true },
    ];
    for (changes, from) in [(split, 12.0), (jump, 16.0)] {
        for delay in [0, 4_800] {
            let mut pair = Pair::new(&[noise(7, 9 * PIECE_FRAMES)], SR);
            pair.run(Command::ClipSetLength {
                track,
                scene: 1.into(),
                beats: 10.0,
            });
            pair.run(Command::ArrangeAdd {
                track,
                scene,
                start: beats(0.0),
                length: Some(30.0),
            });
            pair.run(Command::ClipClear { track, scene });
            changes
                .iter()
                .cloned()
                .for_each(|command| pair.run(command));
            pair.run(Command::TransportSeek {
                position: beats(from),
            });
            pair.run(Command::TransportStart);
            song_is_whole(&mut pair, 512, delay);
        }
    }
}

proptest! {
    #![proptest_config(aoto_cases::usual(64))]

    /// 曲でも同じ: 配置の途中から入っても、途中でテンポが変わっても、曲のループで戻っても、どこへ頭出ししてから始めても、
    /// [`starts`] の塊だけを先に貸せば、1 フレームも欠けない。
    #[test]
    fn a_song_starts_anywhere_it_was_told_of(
        seed: u32,
        by in -12_i8..=24,
        places in prop::collection::vec((0_u8..12, 1_u8..12, 0_u8..8), 1..4),
        lap in 1_u8..9,
        around in prop::option::of((0_u8..8, 2_u8..9)),
        tempo in prop::option::of((1_u8..8, 60_u16..240)),
        from in 0_u8..12,
        emptied: bool,
        block in 64_usize..1_200,
        delay in 0_usize..4_800,
    ) {
        let frames = 5 * PIECE_FRAMES - 3_000;
        let mut pair = Pair::new(&[noise(seed, frames)], SR);
        let (track, scene) = (2.into(), 1.into());
        let beats = |half: u8| SongPosition::Beats(f64::from(half) / 2.0);
        pair.run(set(ClipParam::Transpose, f32::from(by)));
        pair.run(Command::ClipSetLength { track, scene: 1.into(), beats: f64::from(lap) / 2.0 });
        for (start, length, offset) in places {
            pair.run(Command::ArrangeAdd {
                track,
                scene,
                start: beats(start),
                length: Some(f64::from(length) / 2.0),
            });
            pair.run(Command::ArrangeOffset {
                track,
                placement: 1.into(),
                beats: f64::from(offset) / 2.0 + 0.1,
            });
        }
        if let Some((start, length)) = around {
            pair.run(Command::LoopSet { start: beats(start), end: beats(start + length) });
            pair.run(Command::LoopSetEnabled { enabled: true });
        }
        if let Some((at, bpm)) = tempo {
            pair.run(Command::TempoChangeSet { at: beats(at), bpm: f64::from(bpm) });
        }
        // スロットに同じクリップが残っていれば、その頭の塊に助けられてしまう。
        if emptied {
            pair.run(Command::ClipClear { track, scene });
        }
        pair.run(Command::TransportSeek { position: beats(from) });
        pair.run(Command::TransportStart);
        song_is_whole(&mut pair, block, delay);
    }
}

/// 鳴らせなかったフレームの数は、塊がなかったフレームの数と、ちょうど同じ。
#[test]
fn every_missing_frame_is_counted_once() {
    for (blocks, block) in [(0, 300), (1, 300), (7, 64), (30, 441)] {
        let mut pair = Pair::new(&[vec![0.5; 80_000]], SR);
        pair.run(Command::ClipSetStart {
            track: 2.into(),
            scene: 1.into(),
            frame: PIECE_FRAMES as u64 - 1_000,
        });
        pair.run(launch());
        let (mut keeper, kept) = larder(4);
        pair.lend(&mut keeper, 0);
        pair.lend(&mut keeper, 2);
        let mut engine = Engine::new(SR);
        engine.stock(kept);
        let [_, other] = pair.plans();
        let mut reader = Reader::new(keeper, usize::MAX / 2);
        for turn in 0..120 {
            if turn == blocks {
                pair.lend(&mut reader.keeper, 1);
            }
            render(&mut engine, &other, block);
            reader.work(&mut pair, block);
        }
        let missing = (blocks * block).saturating_sub(1_000) as u64;
        assert_eq!(reader.late, missing, "{blocks} x {block}");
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
    // いちばん短いものでは、補間の窓の真ん中が、次の塊に入る。
    for begin in [1_000, 100, 9, 6, 3].map(|left| PIECE_FRAMES - left) {
        let mut pair = Pair::new(&[vec![0.5; 70_000]], SR);
        pair.run(Command::ClipSetStart {
            track: 2.into(),
            scene: 1.into(),
            frame: begin as u64,
        });
        pair.run(launch());
        let (mut keeper, kept) = larder(4);
        pair.lend(&mut keeper, 0);
        let [mut whole, mut long] = [Engine::new(SR), Engine::new(SR)];
        long.stock(kept);
        let [one, other] = pair.plans();
        let expected = render(&mut whole, &one, 1_500);
        let found = render(&mut long, &other, 1_500);
        let left = PIECE_FRAMES - begin;
        for (frame, (found, expected)) in found.iter().zip(&expected).enumerate() {
            let gain = (left.saturating_sub(frame + 1)).min(FADE) as f32 / FADE as f32;
            let wanted = expected[0] * gain;
            assert!(
                (found[0] - wanted).abs() < 1e-6,
                "{begin} {frame}: {found:?} {wanted}"
            );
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

/// 届かないまま通り過ぎた塊のうしろでも、1 段ずつ立ち上がる。塊のないフレームは、最後の 1 つまで無音。
#[test]
fn past_a_piece_that_never_came_it_rises_one_step_at_a_time() {
    let level = out_level();
    let mut pair = Pair::new(&[vec![0.5; 3 * PIECE_FRAMES]], SR);
    pair.run(Command::ClipSetStart {
        track: 2.into(),
        scene: 1.into(),
        frame: PIECE_FRAMES as u64 - 1_000,
    });
    pair.run(launch());
    let (mut keeper, kept) = larder(4);
    pair.lend(&mut keeper, 0);
    pair.lend(&mut keeper, 2);
    let mut engine = Engine::new(SR);
    engine.stock(kept);
    let [_, other] = pair.plans();
    let back = 1_000 + PIECE_FRAMES;
    let out = render(&mut engine, &other, back + FADE + 100);
    assert!(out[1_000..back].iter().all(|frame| *frame == [0.0; 2]));
    for (step, frame) in out[back..].iter().enumerate() {
        let expected = level * (step + 1).min(FADE) as f32 / FADE as f32;
        assert!(
            (frame[0] - expected).abs() < 1e-5,
            "{step}: {frame:?} {expected}"
        );
    }
}

/// 同じファイルを鳴らすクリップがいくつあっても、塊は 1 度しか読まず、分け合う。
#[test]
fn clips_of_one_file_share_their_pieces() {
    let frames = 5 * PIECE_FRAMES;
    let mut pair = Pair::new(&[noise(1, frames)], SR);
    for track in 3..=6 {
        let scene = 1.into();
        pair.run(Command::AudioTrackAdd {
            name: "Same".to_owned(),
        });
        pair.run(Command::ClipSetAudio {
            track: track.into(),
            scene: 1.into(),
            asset: 1.into(),
            name: None,
        });
        pair.run(Command::ClipSetLength {
            track: track.into(),
            scene,
            beats: 64.0,
        });
        // 少しずつ違うところを鳴らしていても、同じ塊。
        pair.run(Command::ClipSetStart {
            track: track.into(),
            scene: 1.into(),
            frame: 1_000 * track as u64,
        });
    }
    pair.run(Command::SceneLaunch { scene: 1.into() });
    let (mut keeper, kept) = larder(5);
    let first = pair.lend_starts(&mut keeper);
    assert_eq!(first, 2);
    let [mut whole, mut long] = [Engine::new(SR), Engine::new(SR)];
    long.stock(kept);
    let [one, other] = pair.plans();
    let mut reader = Reader::new(keeper, 2_000);
    for _ in 0..frames / 512 {
        assert_eq!(
            render(&mut long, &other, 512),
            render(&mut whole, &one, 512)
        );
        reader.work(&mut pair, 512);
    }
    assert_eq!((reader.read, reader.late), (5 - first, 0));
}

/// 重ねないループの折り返しでは、補間がループの両端を読む。片方の塊がなければ、読む前に消えきっている: 鳴っているフレームは、どれも、
/// まるごとの音の、ちょうど何段めかの大きさ。
#[test]
fn an_exact_loop_over_a_missing_piece_never_reads_half_a_window() {
    let (track, scene) = (2.into(), 1.into());
    let border = PIECE_FRAMES as u64;
    let far = 2 * border;
    for (begin, start, end, lent) in [
        // 折り返した先の塊がない。
        (border + 100, border - 500, border + 600, vec![1]),
        // 折り返した先はあるが、窓の続きの塊がない。
        (far + 10, border - 3, far + 200, vec![0, 2]),
    ] {
        let mut pair = Pair::new(&[vec![0.5; 3 * PIECE_FRAMES]], SR);
        pair.run(set(ClipParam::Transpose, 1.0));
        pair.run(set(ClipParam::LoopFadeMs, 0.0));
        pair.run(Command::ClipSetStart {
            track,
            scene,
            frame: begin,
        });
        pair.run(Command::ClipSetLoop {
            track,
            scene,
            start,
            end,
        });
        pair.run(Command::ClipSetLoopEnabled {
            track,
            scene,
            enabled: true,
        });
        pair.run(launch());
        let (mut keeper, kept) = larder(4);
        for piece in lent {
            pair.lend(&mut keeper, piece);
        }
        let [mut whole, mut long] = [Engine::new(SR), Engine::new(SR)];
        long.stock(kept);
        let [one, other] = pair.plans();
        let expected = render(&mut whole, &one, 1_500);
        let found = render(&mut long, &other, 1_500);
        let (mut heard, mut before) = (0, None::<f32>);
        for (at, (found, expected)) in found.iter().zip(&expected).enumerate() {
            if expected[0] < 0.01 {
                continue;
            }
            let step = (found[0] / expected[0] * FADE as f32).round();
            let wanted = expected[0] * step / FADE as f32;
            assert!(
                (found[0] - wanted).abs() < 1e-6,
                "{begin} {at}: {found:?} {wanted}"
            );
            assert!(
                before.is_none_or(|before| (step - before).abs() <= 1.0),
                "{begin} {at}"
            );
            before = Some(step);
            heard += usize::from(step > 0.0);
        }
        assert!(heard > 100, "{heard}");
    }
}

/// 鳴り始めてすぐ、次の塊へ入り、また別の塊へ折り返すループでも、先に貸した塊で足りる。
#[test]
fn a_loop_that_turns_at_once_has_its_start_ready() {
    let (track, scene) = (2.into(), 1.into());
    let border = PIECE_FRAMES as u64;
    let mut pair = Pair::new(&[noise(3, 3 * PIECE_FRAMES)], SR);
    pair.run(Command::ClipSetStart {
        track,
        scene,
        frame: 2 * border - 100,
    });
    pair.run(Command::ClipSetLoop {
        track,
        scene,
        start: border - 500,
        end: 2 * border + 600,
    });
    pair.run(Command::ClipSetLoopEnabled {
        track,
        scene,
        enabled: true,
    });
    pair.run(launch());
    let (mut keeper, kept) = larder(5);
    pair.lend_starts(&mut keeper);
    let mut engine = Engine::new(SR);
    engine.stock(kept);
    let [_, other] = pair.plans();
    let mut reader = Reader::new(keeper, 4_800);
    for _ in 0..40 {
        render(&mut engine, &other, 256);
        reader.work(&mut pair, 256);
    }
    assert_eq!(reader.late, 0);
}

/// 塊のないところで鳴り終わっても、止めても、消しても、鳴らし直しても、鳴らし方を変えても、最後のブロックで欠けたぶんまで、
/// 1 度ずつ数える。
#[test]
fn what_was_missed_just_before_the_end_is_counted_too() {
    let track = 2.into();
    let border = PIECE_FRAMES as u64;
    let ways: [Ending; 5] = [
        (None, |at| 6_000 - at),
        (Some(Command::TrackRemove { track }), |_| 0),
        // 離してから消えるまで。
        (Some(Command::TrackStopNow { track }), |_| RELEASE),
        // 鳴らし直すと、はじめの 1,000 フレームは塊がある。
        (Some(launch()), |_| TURN + 5_000),
        (Some(set(ClipParam::GainDb, -6.0)), |at| TURN + 6_000 - at),
    ];
    for (command, after) in ways {
        for block in [64, 300, 441] {
            let mut pair = Pair::new(&[vec![0.5; 2 * PIECE_FRAMES]], SR);
            pair.run(Command::LaunchSetQuantize {
                quantize: LaunchQuantize::None,
            });
            pair.run(Command::ClipSetRegion {
                track,
                scene: 1.into(),
                start: border - 1_000,
                end: border + 5_000,
            });
            pair.run(launch());
            let (mut keeper, kept) = larder(4);
            pair.lend(&mut keeper, 0);
            let mut engine = Engine::new(SR);
            engine.stock(kept);
            let mut reader = Reader::new(keeper, usize::MAX / 2);
            let (mut done, mut told) = (0, None);
            while done < 12_000 {
                if done >= 3_000 && told.is_none() {
                    told = Some(done as u64);
                    command
                        .iter()
                        .cloned()
                        .for_each(|command| pair.run(command));
                }
                let [_, other] = pair.plans();
                render(&mut engine, &other, block);
                reader.work(&mut pair, block);
                done += block;
            }
            let at = told.expect("止めた");
            assert_eq!(reader.late, at - 1_000 + after(at), "{command:?} {block}");
        }
    }
}

/// 最後のブロックで欠けたぶんは、エンジンがなくなるときに知らせる。
#[test]
fn what_was_missed_in_the_last_block_of_all_is_told() {
    let mut pair = Pair::new(&[vec![0.5; 2 * PIECE_FRAMES]], SR);
    pair.run(launch());
    let (keeper, kept) = larder(4);
    let mut engine = Engine::new(SR);
    engine.stock(kept);
    let [_, other] = pair.plans();
    render(&mut engine, &other, 700);
    let mut reader = Reader::new(keeper, usize::MAX / 2);
    reader.work(&mut pair, 700);
    assert_eq!(reader.late, 0);
    drop(engine);
    reader.work(&mut pair, 0);
    assert_eq!(reader.late, 700);
}

/// 伸び縮みさせるには、まるごと要る。鳴っている音にワープを入れたら、次を待たずに、まるごとの音に替わる。
#[test]
fn a_streamed_clip_that_is_warped_while_it_plays_goes_on_from_the_whole_sound() {
    let mut pair = Pair::new(&[noise(5, 90_000)], SR);
    pair.run(launch());
    // 塊は 1 つも貸さない: 聞こえるなら、まるごとの音。
    let (_keeper, kept) = larder(8);
    let mut engine = Engine::new(SR);
    engine.stock(kept);
    let [_, streamed] = pair.plans();
    let before = render(&mut engine, &streamed, 4_800);
    assert!(before.iter().all(|frame| *frame == [0.0; 2]));
    pair.run(Command::ClipSetWarpTempo {
        track: 2.into(),
        scene: 1.into(),
        bpm: 100.0,
    });
    let [whole, _] = pair.plans();
    let after = render(&mut engine, &whole, 9_600);
    assert!(after[4_800..].iter().any(|frame| *frame != [0.0; 2]));
}

/// 1 つの長い録音を、たくさんに切って並べた曲: 先に貸すのは、もうすぐ始まるものだけ。曲が進むのに合わせて聞き直せば、どの切れ目でも、
/// 1 フレームも欠けない。
#[test]
fn a_long_take_in_many_cuts_keeps_only_what_starts_soon() {
    const CUTS: usize = 48;
    /// 120 BPM の 1 拍。
    const BEAT: usize = 24_000;
    let (track, scene) = (2.into(), 1.into());
    let beats = |beat: usize| SongPosition::Beats(f64::from(u8::try_from(beat).expect("small")));
    let mut pair = Pair::new(&[noise(3, 2 * CUTS * PIECE_FRAMES)], SR);
    for cut in 0..CUTS {
        // 遠くから順に: どの 2 つも、同じ塊を使わない。
        let frame = ((CUTS - 1 - cut) * 2 * PIECE_FRAMES + 20_000) as u64;
        let scene = 1.into();
        pair.run(Command::ClipSetStart {
            track,
            scene,
            frame,
        });
        pair.run(Command::ArrangeAdd {
            track,
            scene: 1.into(),
            start: beats(cut),
            length: Some(1.0),
        });
    }
    pair.run(Command::ClipClear { track, scene });
    assert_eq!(pair.studio.session.project().tracks[1].song.len(), CUTS);
    pair.run(Command::TransportStart);
    let (keeper, kept) = larder(64);
    let mut reader = Reader::new(keeper, 4_800);
    let mut now = BTreeSet::new();
    let mut most = 0;
    let [mut whole, mut long] = [(); 2].map(|()| Engine::playing(SR, Play::Song));
    long.stock(kept);
    let [one, other] = pair.plans();
    for beat in 0..CUTS {
        let rate = SampleRate::new(SR).expect("rate");
        let at = Beats::from_f64(f64::from(u8::try_from(beat).expect("small"))).expect("beats");
        let next = starts(pair.studio.session.project(), &pair.long, rate, at);
        most = most.max(next.len());
        now.difference(&next)
            .for_each(|place| reader.keeper.recall(place));
        for place in &next {
            pair.lend(&mut reader.keeper, place.piece);
        }
        now = next;
        for _ in 0..BEAT / 500 {
            assert_eq!(
                render(&mut long, &other, 500),
                render(&mut whole, &one, 500)
            );
            reader.work(&mut pair, 500);
        }
        assert_eq!(reader.late, 0, "{beat}");
    }
    // 8 秒は 16 拍: いまのものと合わせて 17 の配置が、2 つずつ。
    assert!((30..=36).contains(&most), "{most}");
}

/// 曲のループで戻った、すぐあとに始まる配置も、先に貸してある: 戻ってから聞き直すのでは、間に合わない。
#[test]
fn what_starts_just_after_the_loop_turns_is_ready() {
    let (track, scene) = (2.into(), 1.into());
    let beats = SongPosition::Beats;
    let mut pair = Pair::new(&[noise(11, 4 * PIECE_FRAMES)], SR);
    pair.run(Command::ArrangeAdd {
        track,
        scene,
        start: beats(1.0),
        length: Some(2.0),
    });
    pair.run(Command::ClipClear {
        track,
        scene: 1.into(),
    });
    pair.run(Command::LoopSet {
        start: beats(0.0),
        end: beats(32.0),
    });
    pair.run(Command::LoopSetEnabled { enabled: true });
    pair.run(Command::TransportSeek {
        position: beats(31.0),
    });
    pair.run(Command::TransportStart);
    song_is_whole(&mut pair, 512, 4_800);
}
