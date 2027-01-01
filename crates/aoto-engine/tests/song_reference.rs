//! 曲の時間の、もう 1 人の読み手 (#306)。
//!
//! 頭から鳴らしたときと、途中から鳴らしたときは、同じ時計を使うので、同じように間違えることがある。だから正解は、ここで定義から
//! 書く: 拍から時刻へは、テンポの区間ごとの長さを、分数のまま足す。製品の時計 (`TempoClock`) も、曲のテンポの型も使わない。
//!
//! 比べるのは、
//! - どのフレームでも、エンジンの位置 (tick まで)
//! - 音の始まるフレームと、そこから何フレーム進んだか。フレーム `n` の値が `n` の音を鳴らすので、聞こえた値が、そのまま、読んでいる
//!   ファイルのフレームか、発音の年齢になる。ワープもエフェクトもないので、立ち上がったあとは、ビットまで同じ
//! - 曲の長さと、拍を含むフレーム
//!
//! テンポの途中で変わる曲も、同じに比べる ([`changing`])。プロジェクトにはまだ置けないので、変化は計画に渡す。読み手のほうは、1 フレームずつ
//! 歩いたもの ([`walked`]) と、どのフレームでも同じところにいることを確かめる。

#![cfg(test)]

#[expect(
    dead_code,
    reason = "ほかのテストと分けあう道具で、ここでは使わないものがある"
)]
mod sampler_support;

use std::cell::Cell;

use aoto_core::{
    Beats, Bpm, ClipRef, Command, ParamId, SongPosition, Tempo, TempoChange, TempoMap,
    TICKS_PER_BEAT,
};
use aoto_engine::plan::RenderPlan;
use aoto_engine::{frame_in, frame_of, frames_to, song_frames, Engine, Play};
use proptest::prelude::*;
use proptest::test_runner::{Config, TestRunner};
use sampler_support::*;

/// 番号の付いた音の長さ。
const LONG: usize = 480_000;

/// 分母が正の、約した分数。あふれたら落ちる。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Exact {
    over: i128,
    under: i128,
}

/// 最大公約数。
const fn common(mut a: i128, mut b: i128) -> i128 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

impl Exact {
    fn new(over: i128, under: i128) -> Self {
        let own = common(over.abs(), under).max(1);
        Self {
            over: over / own,
            under: under / own,
        }
    }

    fn plus(self, other: Self) -> Self {
        // 分母は、最小公倍数にそろえる: 何周しても、分母は大きくならない。
        let shared = common(self.under, other.under);
        let (own, others) = (self.under / shared, other.under / shared);
        let left = self.over.checked_mul(others).expect("room");
        let right = other.over.checked_mul(own).expect("room");
        let under = self.under.checked_mul(others).expect("room");
        Self::new(left.checked_add(right).expect("room"), under)
    }

    fn minus(self, other: Self) -> Self {
        self.plus(Self::new(-other.over, other.under))
    }

    fn ceil(self) -> i128 {
        -(-self.over).div_euclid(self.under)
    }
}

/// 曲のテンポから、時刻を読む。
#[derive(Debug, Clone)]
struct Reader {
    rate: u32,
    /// (始まる tick, 100 分の 1 BPM)。はじめは tick 0。
    tempos: Vec<(u64, u32)>,
}

impl Reader {
    /// tick `at` の時刻 (フレーム)。
    fn time(&self, at: u64) -> Exact {
        let ends = self.tempos.iter().skip(1).map(|(from, _)| *from);
        let mut sum = Exact::new(0, 1);
        for ((from, tempo), end) in self.tempos.iter().zip(ends.chain([u64::MAX])) {
            let ticks = end.min(at).saturating_sub(*from);
            // 1 tick は 60 / (BPM × 1 拍の tick) 秒。
            sum = sum.plus(Exact::new(
                i128::from(ticks) * 6_000 * i128::from(self.rate),
                i128::from(*tempo) * i128::from(TICKS_PER_BEAT),
            ));
        }
        sum
    }
}

/// 途切れずに進むひと続き: 時刻 `from` に、tick `beat` にいる。`frame` から先のフレームが、これに従う。
#[derive(Debug, Clone, Copy)]
struct Leg {
    frame: i128,
    from: Exact,
    beat: u64,
}

impl Leg {
    fn at(frame: i128, beat: u64) -> Self {
        Self {
            frame,
            from: Exact::new(frame, 1),
            beat,
        }
    }

    fn time(&self, reader: &Reader, tick: u64) -> Exact {
        let since = reader.time(tick).minus(reader.time(self.beat));
        self.from.plus(since)
    }

    /// `tick` を含むフレーム: 頭が、その tick の終わりより前にある、最後のフレーム。着いたところから後ろのものは、着いたフレームより
    /// 前には来ない: 折り返した先が速いと、折り返すフレームの頭までに、`beat` の tick は終わっていることがある。
    fn holds(&self, reader: &Reader, tick: u64) -> i128 {
        let own = self.time(reader, tick + 1).ceil() - 1;
        if tick < self.beat {
            own
        } else {
            own.max(self.frame)
        }
    }

    /// `end` を含むフレームから、`start` へ折り返した先。1 周は、ちょうど `end - start` の時間。
    fn turned(&self, reader: &Reader, (start, end): (u64, u64)) -> Self {
        Self {
            frame: self.holds(reader, end),
            from: self.time(reader, end),
            beat: start,
        }
    }
}

#[test]
fn the_reader_adds_up_the_time_of_each_tempo() {
    let beat = TICKS_PER_BEAT;
    let reader = Reader {
        rate: 48_000,
        tempos: vec![(0, 12_000), (4 * beat, 6_000), (6 * beat, 9_000)],
    };
    // 0.5 秒が 4 つ、1 秒が 2 つ、そのあとは 1 拍が 2/3 秒。
    for (at, frames) in [(4, 96_000), (5, 144_000), (6, 192_000), (9, 288_000)] {
        assert_eq!(reader.time(at * beat), Exact::new(frames, 1), "{at}");
    }
    // 120 BPM の 1 フレームは 403.2 tick: フレーム 1 の頭は tick 403 の中。
    let leg = Leg::at(0, 0);
    assert_eq!(leg.holds(&reader, 402), 0);
    assert_eq!(leg.holds(&reader, 403), 1);
    // 1 拍めから 5 拍めまでを回ると、1 周は 1.5 秒 + 1 秒。
    let lap = leg.turned(&reader, (beat, 5 * beat));
    assert_eq!((lap.frame, lap.beat), (144_000, beat));
    assert_eq!(
        lap.turned(&reader, (beat, 5 * beat)).from,
        Exact::new(264_000, 1)
    );
}

/// 1 フレームの中の変化と、テンポの違うところへの折り返しを、手で解いたもの。
#[test]
fn the_reader_crosses_a_change_and_turns_inside_a_frame() {
    // 48 kHz の 120 BPM (403.2 tick) から 60 BPM (201.6 tick) へ、tick 504 で:
    // フレーム 1 の頭は 403.2。変化までは 1/4 フレーム、残りの 3/4 で 151.2 tick 進み、フレーム 2 の頭は 655.2。
    let reader = Reader {
        rate: 48_000,
        tempos: vec![(0, 12_000), (504, 6_000)],
    };
    let leg = Leg::at(0, 0);
    for (tick, frame) in [(402, 0), (403, 1), (654, 1), (655, 2), (855, 2), (856, 3)] {
        assert_eq!(leg.holds(&reader, tick), frame, "{tick}");
    }
    // tick 756 (フレーム 2.5) から頭へ折り返す: 残りの半フレームは 120 BPM で 201.6 tick。次の 3/4 フレームで、また変化に着く。
    let turns = (0, 756);
    let lap = leg.turned(&reader, turns);
    assert_eq!((lap.frame, lap.from), (2, Exact::new(5, 2)));
    for (tick, frame) in [(0, 2), (200, 2), (201, 3), (553, 3), (554, 4)] {
        assert_eq!(lap.holds(&reader, tick), frame, "{tick}");
    }
    // 1 周は、いつも 2.5 フレーム: 何周しても、ずれない。
    let mut lap = lap;
    for _ in 1..10_000 {
        lap = lap.turned(&reader, turns);
    }
    assert_eq!(lap.from, Exact::new(25_000, 1));
    // 20 BPM の終わりから 999 BPM の頭へ: 着いた tick が、折り返すフレームの頭までに終わっていても、そのフレームで起きる。
    let reader = Reader {
        rate: 48_000,
        tempos: vec![(0, 99_900), (10_000, 2_000)],
    };
    let slow = Leg {
        frame: 7,
        from: Exact::new(699, 100),
        beat: 0,
    };
    assert_eq!(slow.holds(&reader, 0), 7);
}

/// 曲 1 つと、その鳴らし方。
#[derive(Debug, Clone)]
struct Case {
    rate: u32,
    /// 曲の頭のテンポ (100 分の 1 BPM)。
    tempo: u32,
    /// 途中の変化: (1 つ前の変化からの tick, そこからのテンポ)。
    changes: Vec<(u64, u32)>,
    /// 音の始まる tick と、終わる tick。重ならない。
    sounds: Vec<(u64, u64)>,
    /// ループの範囲 (tick)。
    turns: Option<(u64, u64)>,
    /// 頭出しする (フレーム, 行き先の tick)。フレームは、前の頭出しから数える。
    seeks: Vec<(usize, u64)>,
    blocks: Vec<usize>,
    /// ブロックごとに、中身の同じ計画に取り替える。
    swaps: bool,
}

/// 比べた数。
#[derive(Debug, Clone, Copy, Default)]
struct Checked {
    /// 音の聞こえるフレーム。
    frames: usize,
    /// 比べた音 (折り返しや頭出しのたびに数える)。
    sounds: usize,
    /// そのうち、始まりよりあと、テンポの変化もあとのところから鳴らしたもの。
    midway: usize,
}

/// 0 から 8 拍の、きりのよいところと、よくないところ。
fn place(most: u64) -> impl Strategy<Value = u64> {
    prop_oneof![
        (0..most * 4).prop_map(|quarter| quarter * TICKS_PER_BEAT / 4),
        (0..most * 7).prop_map(|seventh| seventh * TICKS_PER_BEAT / 7),
        0..most * TICKS_PER_BEAT,
    ]
}

fn case() -> impl Strategy<Value = Case> {
    let quarter = TICKS_PER_BEAT / 4;
    let sounds = prop::collection::vec((place(1), quarter..2 * TICKS_PER_BEAT), 1..5);
    let sounds = sounds.prop_map(|own| {
        let mut end = 0;
        let place = own.into_iter().map(|(gap, long)| {
            let start = end + gap;
            end = start + long;
            (start, end)
        });
        place.collect()
    });
    let turns = (place(4), quarter..3 * TICKS_PER_BEAT);
    (
        prop::sample::select(vec![44_100u32, 48_000, 96_000]),
        prop_oneof![Just(12_000u32), 6_000u32..30_000],
        sounds,
        prop::option::of(turns.prop_map(|(start, long)| (start, start + long))),
        prop::collection::vec((1usize..60_000, place(8)), 0..4),
        prop::collection::vec(1usize..3_000, 1..8),
    )
        .prop_map(|(rate, tempo, sounds, turns, seeks, blocks)| Case {
            rate,
            tempo,
            changes: Vec::new(),
            sounds,
            turns,
            seeks,
            blocks,
            swaps: false,
        })
}

/// 途中でテンポの変わる曲。変化どうしは、1 フレームより近いことも、ループの端や頭出しの行き先に重なることもある。
fn changing() -> impl Strategy<Value = Case> {
    let tempo = prop_oneof![
        prop::sample::select(vec![6_000u32, 9_000, 12_000, 18_000]),
        // 分数が i128 に収まるよう、BPM は整数。
        (20u32..=999).prop_map(|bpm| bpm * 100),
    ];
    let gap = prop_oneof![3 => place(3), 1 => 1..2_000u64];
    let changes = prop::collection::vec((gap, tempo), 1..6);
    (case(), changes, 0..3u8, any::<bool>()).prop_map(|(case, changes, onto, swaps)| {
        let mut changes: Vec<_> = changes
            .into_iter()
            .map(|(gap, to)| (gap.max(1), to))
            .collect();
        let spot = match (onto, case.turns) {
            (1, Some((start, _))) => start,
            (2, Some((_, end))) => end,
            _ => 0,
        };
        if spot > 0 {
            changes[0].0 = spot;
        }
        Case {
            changes,
            swaps,
            ..case
        }
    })
}

/// 曲を、定義のとおり 1 フレームずつ歩く: 残りの時間を、いまのテンポで進み、変化か範囲の終わりに着いたら、残った時間だけ、その先の
/// テンポで進む。返すのは、フレーム `n` の頭の位置 (tick)。丸めるのは浮動小数だけで、[`Leg`] とは何も分け合わない。
fn walked(case: &Case, frames: usize) -> Vec<f64> {
    let tempos = case.reader().tempos;
    let mut seeks = case.seeks.iter();
    let mut seek = seeks.next().copied();
    let mut own = Vec::with_capacity(frames);
    let mut at = 0.0f64;
    let mut turning = true;
    for frame in 0..frames {
        while let Some((_, to)) = seek.filter(|(due, _)| *due == frame) {
            at = to as f64;
            turning = case.turns.is_some_and(|(_, end)| to <= end);
            seek = seeks.next().map(|(after, to)| (frame + after, *to));
        }
        own.push(at);
        let mut left = 1.0;
        loop {
            let (index, (_, tempo)) = tempos
                .iter()
                .enumerate()
                .rfind(|(_, (from, _))| *from as f64 <= at)
                .expect("a tempo");
            let pace = f64::from(*tempo) * TICKS_PER_BEAT as f64 / 6_000.0 / f64::from(case.rate);
            let change = tempos.get(index + 1).map(|(from, _)| *from as f64);
            let turn = case.turns.filter(|_| turning);
            let end = turn.map(|(_, end)| end as f64);
            let next = change.into_iter().chain(end).fold(f64::MAX, f64::min);
            if at + pace * left < next {
                at += pace * left;
                break;
            }
            left -= (next - at) / pace;
            at = match turn {
                Some((start, _)) if end == Some(next) => start as f64,
                _ => next,
            };
        }
    }
    own
}

fn beats(ticks: u64) -> f64 {
    Beats::from_ticks(ticks).to_f64()
}

fn at(ticks: u64) -> SongPosition {
    SongPosition::Beats(beats(ticks))
}

/// 曲に置く音の出し方。
#[derive(Debug, Clone, Copy, PartialEq)]
enum Voice {
    /// オーディオクリップの配置。聞こえる値は、ファイルのフレーム。
    Audio,
    /// サンプラーの 1 つのクリップの、ノート。聞こえる値は、発音の年齢。
    Notes,
}

impl Case {
    /// 音が替わってから、前の音が消えて、いまの音が立ち上がりきるまで: 混ぜるのは 1 ms で、その途中でまた替わったら、
    /// 混ぜ終わるのを待つので 2 ms (`voices/reel.rs` の「交代」)。離したノートは 5 ms。
    fn rise(&self, voice: Voice) -> i128 {
        let ms = if voice == Voice::Notes { 6 } else { 2 };
        i128::from(self.rate) * ms / 1_000 + 2
    }

    fn reader(&self) -> Reader {
        let mut start = 0;
        let later = self.changes.iter().map(|(gap, tempo)| {
            start += gap;
            (start, *tempo)
        });
        Reader {
            rate: self.rate,
            tempos: [(0, self.tempo)].into_iter().chain(later).collect(),
        }
    }

    fn studio(&self, voice: Voice) -> Studio {
        let file = sound(self.rate, &[(0..LONG).map(|n| n as f64).collect()]);
        let mut studio = Studio::new(64.0, &[]);
        let asset = studio.add(file);
        let own = match voice {
            Voice::Audio => vec![
                Command::AudioTrackAdd {
                    name: "Loops".to_owned(),
                },
                Command::ClipSetAudio {
                    track: 2.into(),
                    scene: 1.into(),
                    asset: asset.into(),
                    name: None,
                },
                Command::ClipSetLength {
                    track: 2.into(),
                    scene: ClipRef::from(1),
                    beats: 64.0,
                },
            ],
            Voice::Notes => vec![Command::TrackSetSample {
                track: 1.into(),
                asset: asset.into(),
            }],
        };
        studio.run(&own);
        if voice == Voice::Notes {
            studio.set(ParamId::SmpReleaseMs, 5.0);
        }
        for &(start, end) in &self.sounds {
            let long = beats(end - start);
            studio.run(&[match voice {
                Voice::Audio => Command::ArrangeAdd {
                    track: 2.into(),
                    scene: 1.into(),
                    start: at(start),
                    length: Some(long),
                },
                Voice::Notes => Command::NoteAdd {
                    track: 1.into(),
                    scene: 1.into(),
                    pitch: 60,
                    start: beats(start),
                    length: long,
                    velocity: 127,
                },
            }]);
        }
        if voice == Voice::Notes {
            studio.run(&[Command::ArrangeAdd {
                track: 1.into(),
                scene: 1.into(),
                start: at(0),
                length: None,
            }]);
        }
        studio.run(&[Command::TempoSet {
            bpm: f64::from(self.tempo) / 100.0,
        }]);
        if let Some((start, end)) = self.turns {
            studio.run(&[
                Command::LoopSet {
                    start: at(start),
                    end: at(end),
                },
                Command::LoopSetEnabled { enabled: true },
            ]);
        }
        studio.run(&[Command::TransportStart]);
        studio
    }

    /// 定義どおりの道: 頭から、折り返しと頭出しを、起きる順に。
    fn legs(&self, reader: &Reader, until: i128) -> Vec<Leg> {
        let mut legs = vec![Leg::at(0, 0)];
        let mut seeks = self.seeks.iter();
        let mut before = 0;
        loop {
            let seek = seeks.next().map(|(after, to)| {
                before += i128::try_from(*after).expect("frames");
                (before, *to)
            });
            let stop = seek.map_or(until, |(frame, _)| frame);
            while let Some((leg, turns)) = legs.last().copied().zip(self.turns) {
                // 範囲の終わりより後ろからは、折り返さない。
                if leg.beat > turns.1 {
                    break;
                }
                let next = leg.turned(reader, turns);
                if next.frame >= stop {
                    break;
                }
                legs.push(next);
            }
            let Some((frame, to)) = seek else {
                return legs;
            };
            legs.push(Leg::at(frame, to));
        }
    }

    fn song_tempo(&self) -> Tempo {
        let bpm = |tempo| Bpm::new(f64::from(tempo) / 100.0).expect("a tempo");
        let changes = self.reader().tempos.into_iter().skip(1);
        let changes = changes.map(|(from, tempo)| TempoChange {
            at: Beats::from_ticks(from),
            bpm: bpm(tempo),
        });
        let map = TempoMap::new(bpm(self.tempo), changes.collect()).expect("in order");
        Tempo::changing(map)
    }

    /// この曲の計画。
    fn plan(&self, studio: &Studio) -> RenderPlan {
        let tempo = self.song_tempo();
        RenderPlan::with_tempo(
            tempo,
            aoto_core::Generation::FIRST,
            studio.session.project(),
            (studio.session.runtime(), &studio.samples()),
            self.rate,
        )
    }

    fn check(&self, voice: Voice) -> Result<Checked, TestCaseError> {
        let reader = self.reader();
        let mut studio = self.studio(voice);
        let mut engine = Engine::playing(self.rate, Play::Song);
        let (mut heard, mut places) = (Vec::new(), Vec::new());
        let mut blocks = self.blocks.iter().copied().cycle();
        let last = [(120_000usize, None)];
        let seeks = self.seeks.iter().map(|(after, to)| (*after, Some(*to)));
        for (after, to) in seeks.chain(last) {
            let mut plan = self.plan(&studio);
            let mut left = after;
            while left > 0 {
                if self.swaps {
                    plan = self.plan(&studio);
                }
                let frames = blocks.next().unwrap_or(1).min(left);
                let mut out = vec![0.0f32; frames * 2];
                engine.render(&plan, &mut out);
                heard.extend(out.as_chunks::<2>().0.iter().map(|pair| pair[0]));
                left -= frames;
                let position = engine.resume_point().expect("adopted").position;
                places.push((heard.len(), position.beats().ticks()));
            }
            if let Some(to) = to {
                studio.run(&[Command::TransportSeek { position: at(to) }]);
            }
        }
        let until = i128::try_from(heard.len()).expect("frames");
        let legs = self.legs(&reader, until);
        let ends = legs.iter().skip(1).map(|leg| leg.frame).chain([until]);
        for (frame, tick) in places {
            // 書き終えたところは、次に書くフレームの頭。そこで折り返すか頭出しするなら、まだ前の道にいる。
            let frame = i128::try_from(frame).expect("frames");
            let on = legs.iter().rfind(|leg| leg.frame < frame).expect("a leg");
            let (from, past) = (on.time(&reader, tick), on.time(&reader, tick + 1));
            prop_assert!(
                from.ceil() <= frame && frame < past.ceil(),
                "{voice:?} frame {frame}: tick {tick} on {on:?}"
            );
        }
        let mut checked = Checked::default();
        for (leg, end) in legs.iter().zip(ends) {
            for &(start, stop) in &self.sounds {
                let (first, past) = (leg.holds(&reader, start), leg.holds(&reader, stop));
                let heard_here = leg.frame.max(first) < past.min(end);
                let mut later = reader.tempos.iter().skip(1).map(|(from, _)| *from);
                let midway = later.any(|from| start < from && from <= leg.beat);
                checked.sounds += usize::from(heard_here);
                checked.midway += usize::from(heard_here && midway);
                // 途中から鳴る音は、1 ms で立ち上がる。
                for frame in (leg.frame.max(first) + self.rise(voice))..past.min(end) {
                    let place = usize::try_from(frame).expect("inside");
                    #[expect(clippy::cast_possible_truncation, reason = "ちょうどの整数")]
                    let expected = (frame - first) as f64 as f32;
                    prop_assert_eq!(
                        heard[place],
                        expected,
                        "{:?} frame {}, the sound from tick {} on {:?}",
                        voice,
                        frame,
                        start,
                        leg
                    );
                    checked.frames += 1;
                }
            }
        }
        Ok(checked)
    }
}

proptest! {
    #![proptest_config(aoto_cases::usual(48))]

    /// 頭から・頭出しのあと・折り返した先の、どこでも、音は、定義どおりのフレームで始まり、定義どおりに進んでいる。
    #[test]
    fn sounds_in_the_song_are_where_the_reader_says(case in case()) {
        case.check(Voice::Audio)?;
    }

    /// 読み手は、テンポが途中で変わる曲でも、1 フレームずつ歩いたものと、どのフレームでも同じところにいる。
    #[test]
    fn the_reader_is_where_a_walk_of_single_frames_is(case in changing()) {
        let reader = case.reader();
        let until = 40_000;
        let legs = case.legs(&reader, 40_000);
        for (frame, at) in walked(&case, until).into_iter().enumerate() {
            let frame = i128::try_from(frame).expect("frames");
            // 折り返すフレームの頭は、終わりを 1 tick 足らず過ぎていることがある: どちらの道とも言える。
            if frame > 0 && legs.iter().any(|leg| leg.frame == frame) {
                continue;
            }
            let on = legs.iter().rfind(|leg| leg.frame <= frame).expect("a leg");
            #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "曲の中の tick")]
            let tick = at as u64;
            let since = |tick| {
                let time = on.time(&reader, tick);
                (time.over - frame * time.under) as f64 / time.under as f64
            };
            prop_assert!(
                since(tick) <= 1e-4 && since(tick + 1) > -1e-4,
                "frame {}: walked to {}, on {:?}", frame, at, on
            );
        }
    }

    #[test]
    fn notes_in_the_song_are_as_old_as_the_reader_says(case in case()) {
        case.check(Voice::Notes)?;
    }

    /// 曲の長さは、最後の音の終わりまでの時間。拍を含むフレームも、同じ読み手のもの。
    #[test]
    fn the_song_is_as_long_as_the_reader_says(case in case(), spot in place(40)) {
        let reader = case.reader();
        let studio = case.studio(Voice::Audio);
        let project = studio.session.project();
        let end = case.sounds.iter().map(|own| own.1).max().expect("a sound");
        let long = song_frames(project, case.rate).map(i128::from);
        prop_assert_eq!(long, Some(reader.time(end).ceil()));
        let frame = frame_of(project, Beats::from_ticks(spot), case.rate);
        prop_assert_eq!(i128::from(frame), Leg::at(0, 0).holds(&reader, spot));
    }

    /// 途中でテンポの変わる曲でも。変化のある拍そのものと、その隣の tick も見る。
    #[test]
    fn a_song_of_changing_tempo_is_as_long_as_the_reader_says(
        case in changing(),
        spots in prop::collection::vec(place(40), 1..6),
    ) {
        let (reader, tempo) = (case.reader(), case.song_tempo());
        let changes = reader.tempos.iter().skip(1).flat_map(|(at, _)| [at - 1, *at, at + 1]);
        for spot in changes.chain(spots) {
            let beat = Beats::from_ticks(spot);
            let long = i128::from(frames_to(&tempo, beat, case.rate));
            prop_assert_eq!(long, reader.time(spot).ceil(), "{}", spot);
            let frame = i128::from(frame_in(&tempo, beat, case.rate));
            prop_assert_eq!(frame, Leg::at(0, 0).holds(&reader, spot), "{}", spot);
        }
    }
}

/// テンポの途中で変わる曲でも、同じ。変化をまたいで途中から鳴る音も比べていることは、決まった曲で見る
/// (`the_comparison_hears_sounds_entered_over_a_change`)。
fn over_changes(voice: Voice) {
    let all = Cell::new(Checked::default());
    let mut runner = TestRunner::new(Config {
        source_file: Some(file!()),
        ..aoto_cases::usual(48)
    });
    let ran = runner.run(&changing(), |case| {
        let (own, sum) = (case.check(voice)?, all.get());
        all.set(Checked {
            frames: sum.frames + own.frames,
            sounds: sum.sounds + own.sounds,
            midway: sum.midway + own.midway,
        });
        Ok(())
    });
    ran.unwrap_or_else(|error| panic!("{voice:?}: {error}"));
    let all = all.get();
    println!("{voice:?}: {all:?}");
}

#[test]
fn sounds_are_where_the_reader_says_when_the_tempo_changes_on_the_way() {
    over_changes(Voice::Audio);
}

#[test]
fn notes_are_as_old_as_the_reader_says_when_the_tempo_changes_on_the_way() {
    over_changes(Voice::Notes);
}

/// 何千周しても、時計は本当の位置より手前には来ず、進みすぎるのは、変化か折り返しを 1 つ越えるたびに
/// `1 / (60,000,000 × レート)` tick を、いちばん遅いテンポで進む時間まで。どの周でも、折り返すフレームは読み手と同じ。
fn stays_near(laps: u32, tempo: u32, changes: Vec<(u64, u32)>, turns: (u64, u64)) {
    let crossed = f64::from(u32::try_from(changes.len()).expect("few") + 1);
    let case = Case {
        rate: SR,
        tempo,
        changes,
        sounds: Vec::new(),
        turns: Some(turns),
        seeks: Vec::new(),
        blocks: Vec::new(),
        swaps: false,
    };
    let reader = case.reader();
    let plan = case.plan(&case.studio(Voice::Notes));
    let mut engine = Engine::playing(SR, Play::Song);
    let mut leg = Leg::at(0, 0);
    let mut frame = 0;
    let unit = 1.0 / (60_000_000.0 * f64::from(SR));
    let pace = |tempo| f64::from(tempo) * TICKS_PER_BEAT as f64 / 6_000.0 / f64::from(SR);
    let slowest = pace(
        reader
            .tempos
            .iter()
            .map(|own| own.1)
            .min()
            .expect("a tempo"),
    );
    let mut furthest = 0.0f64;
    for lap in 1..=laps {
        leg = leg.turned(&reader, turns);
        // 折り返して少し進んだところの位置を見る。ブロックの終わりが、いつも折り返したフレームのすぐあとに来ないようにする。
        let look = leg.frame + 1 + i128::from(lap % 5);
        let next = usize::try_from(look).expect("frames");
        engine.render(&plan, &mut vec![0.0; (next - frame) * 2]);
        frame = next;
        let position = engine.resume_point().expect("adopted").position;
        let tick = position.beats().ticks();
        let since = Exact::new(look, 1).minus(leg.time(&reader, tick));
        let tempo = reader.tempos.iter().rfind(|(from, _)| *from <= tick);
        let pace = pace(tempo.expect("a tempo").1);
        let truly = since.over as f64 / since.under as f64 * pace;
        let ahead = position.fraction() as f64 / 2.0f64.powi(64) - truly;
        // 折り返しと、変化。
        let bound = f64::from(lap) * crossed * unit * pace / slowest;
        assert!(
            (-1e-11..=bound + 1e-11).contains(&ahead),
            "lap {lap}: {ahead} of {bound}"
        );
        furthest = furthest.max(ahead);
    }
    // 丸めているのは確かで、フレームの 1,000 万分の 1 より、ずっと小さい。
    println!("{furthest:e} tick after {laps} laps");
    assert!(furthest > unit && furthest < 1e-6, "{furthest:e}");
}

#[test]
fn thousands_of_laps_over_changes_stay_within_a_bound_of_the_true_place() {
    let beat = TICKS_PER_BEAT;
    // 約せないテンポを、約せない場所に。1/3 拍の中に 4 つ、うち 2 つは同じフレームの中。
    let changes = vec![
        (beat / 7, 17_400),
        (beat / 11, 99_900),
        (300, 61_300),
        (beat / 23, 20_300),
    ];
    stays_near(10_000, 12_700, changes, (beat / 13, beat / 13 + beat / 3));
}

/// 20 BPM の終わりから 999 BPM の頭へ: 終わりを 1 tick 足らず過ぎた頭から折り返すと、行き先では何 tick も過ぎている。
/// そういう周が、2,000 周のうちに何十もある。
#[test]
fn laps_from_the_slowest_tempo_to_the_fastest_stay_there_too() {
    let beat = TICKS_PER_BEAT;
    let changes = vec![(beat / 3, 2_000)];
    stays_near(2_000, 99_900, changes, (beat / 17, beat / 3 + beat / 97));
}

/// 比べるものがあることを、数で確かめる: 立ち上がりと、終わったあとばかりを見ていない。
#[test]
fn the_comparison_hears_something_on_every_kind_of_way() {
    let beat = TICKS_PER_BEAT;
    let case = Case {
        rate: SR,
        tempo: 13_700,
        changes: Vec::new(),
        sounds: vec![(beat / 2, 3 * beat), (3 * beat, 5 * beat)],
        turns: Some((beat, 4 * beat)),
        seeks: vec![(90_000, 2 * beat)],
        blocks: vec![128],
        swaps: false,
    };
    for voice in [Voice::Audio, Voice::Notes] {
        let checked = case.check(voice).expect("the same");
        assert!(checked.frames > 190_000, "{voice:?}: {checked:?}");
    }
}

/// 始まりとのあいだでテンポの変わるところから鳴らす音も、比べている: 頭出しでも、折り返した先でも。
#[test]
fn the_comparison_hears_sounds_entered_over_a_change() {
    let beat = TICKS_PER_BEAT;
    let case = Case {
        rate: SR,
        tempo: 13_700,
        changes: vec![(beat, 20_300), (beat / 2, 6_100)],
        sounds: vec![(beat / 2, 4 * beat)],
        turns: Some((2 * beat, 5 * beat)),
        seeks: vec![(30_000, 2 * beat), (30_000, 3 * beat)],
        blocks: vec![128],
        swaps: false,
    };
    for voice in [Voice::Audio, Voice::Notes] {
        let checked = case.check(voice).expect("the same");
        assert!(checked.midway >= 2, "{voice:?}: {checked:?}");
        assert!(checked.frames > 60_000, "{voice:?}: {checked:?}");
    }
}

/// 折り返すフレームは、範囲の頭の手前も受け持つ。その長さは時間で決まる: 手前が遅ければ、tick では短い。終わりの手前 (999 BPM) の
/// 長さで数えると、頭の 500 tick 手前 (20 BPM で 7 フレームあまり) で始まる音が、折り返すフレームで始まることになる。
#[test]
fn a_turn_reaches_back_before_the_start_at_the_tempo_there() {
    let beat = TICKS_PER_BEAT;
    let case = Case {
        rate: SR,
        tempo: 2_000,
        changes: vec![(beat, 99_900)],
        sounds: vec![(beat - 500, 3 * beat)],
        turns: Some((beat, 2 * beat + 1_600)),
        seeks: vec![(100, beat)],
        blocks: vec![128],
        swaps: false,
    };
    for voice in [Voice::Audio, Voice::Notes] {
        let checked = case.check(voice).expect("the same");
        assert!(checked.midway > 30, "{voice:?}: {checked:?}");
    }
}
