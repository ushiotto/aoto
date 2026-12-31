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
//! 読み手はテンポの変化を数えられるが、曲にはまだ置けない: 置けるようになったら、[`Case`] に足す。

#![cfg(test)]

#[expect(
    dead_code,
    reason = "ほかのテストと分けあう道具で、ここでは使わないものがある"
)]
mod sampler_support;

use aoto_core::{Beats, ClipRef, Command, ParamId, SongPosition, TICKS_PER_BEAT};
use aoto_engine::{frame_of, song_frames, Engine, Play};
use proptest::prelude::*;
use sampler_support::*;

/// 番号の付いた音の長さ。
const LONG: usize = 480_000;

/// 分母が正の、約した分数。あふれたら落ちる。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Exact {
    over: i128,
    under: i128,
}

impl Exact {
    fn new(over: i128, under: i128) -> Self {
        let (mut a, mut b) = (over.abs(), under);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        Self {
            over: over / a.max(1),
            under: under / a.max(1),
        }
    }

    fn plus(self, other: Self) -> Self {
        let left = self.over.checked_mul(other.under).expect("room");
        let right = other.over.checked_mul(self.under).expect("room");
        let under = self.under.checked_mul(other.under).expect("room");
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

    /// `tick` を含むフレーム: 頭が、その tick の終わりより前にある、最後のフレーム。
    fn holds(&self, reader: &Reader, tick: u64) -> i128 {
        self.time(reader, tick + 1).ceil() - 1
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

/// 曲 1 つと、その鳴らし方。
#[derive(Debug, Clone)]
struct Case {
    rate: u32,
    /// 100 分の 1 BPM。
    tempo: u32,
    /// 音の始まる tick と、終わる tick。重ならない。
    sounds: Vec<(u64, u64)>,
    /// ループの範囲 (tick)。
    turns: Option<(u64, u64)>,
    /// 頭出しする (フレーム, 行き先の tick)。フレームは、前の頭出しから数える。
    seeks: Vec<(usize, u64)>,
    blocks: Vec<usize>,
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
            sounds,
            turns,
            seeks,
            blocks,
        })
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
        Reader {
            rate: self.rate,
            tempos: vec![(0, self.tempo)],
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

    fn check(&self, voice: Voice) -> Result<usize, TestCaseError> {
        let reader = self.reader();
        let mut studio = self.studio(voice);
        let mut engine = Engine::playing(self.rate, Play::Song);
        let (mut heard, mut places) = (Vec::new(), Vec::new());
        let mut blocks = self.blocks.iter().copied().cycle();
        let last = [(120_000usize, None)];
        let seeks = self.seeks.iter().map(|(after, to)| (*after, Some(*to)));
        for (after, to) in seeks.chain(last) {
            let plan = studio.plan_at(self.rate);
            let mut left = after;
            while left > 0 {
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
        let mut checked = 0;
        for (leg, end) in legs.iter().zip(ends) {
            for &(start, stop) in &self.sounds {
                let (first, past) = (leg.holds(&reader, start), leg.holds(&reader, stop));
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
                    checked += 1;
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
}

/// 比べるものがあることを、数で確かめる: 立ち上がりと、終わったあとばかりを見ていない。
#[test]
fn the_comparison_hears_something_on_every_kind_of_way() {
    let beat = TICKS_PER_BEAT;
    let case = Case {
        rate: SR,
        tempo: 13_700,
        sounds: vec![(beat / 2, 3 * beat), (3 * beat, 5 * beat)],
        turns: Some((beat, 4 * beat)),
        seeks: vec![(90_000, 2 * beat)],
        blocks: vec![128],
    };
    for voice in [Voice::Audio, Voice::Notes] {
        let checked = case.check(voice).expect("the same");
        assert!(checked > 190_000, "{voice:?}: {checked}");
    }
}
