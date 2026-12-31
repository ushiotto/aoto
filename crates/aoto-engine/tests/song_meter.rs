//! 途中で拍子の変わる曲を、エンジンが、曲のどこでも正しい小節で数えるか (#306)。
//!
//! 正解は、小節を曲の頭から 1 つずつ書き出した表 ([`Bar`]) から作る。製品の `Meter` の計算は使わない。比べるのは、
//! - メトロノームとカウントイン (頭から・途中から・ループの折り返し): 出力の 1 ビットまで
//! - 起動がそろう境界 (曲が動いているときと、止まっているとき)
//! - 小節で数えるフォローアクション (クリップと行): 間隔は、始まったところの拍子で決まり、鳴っている途中では変わらない
//!
//! 240 BPM・48 kHz で、どの場所も 1/32 拍の倍数なので、すべてフレームちょうどに来る。1 フレームに満たない端数は
//! `song_reference.rs` が見る。

#![cfg(test)]

use aoto_core::{
    Beats, Command, FollowDeed, FollowUnit, Generation, Grid, LaunchQuantize, SceneDeed,
    SceneFollowUnit, Session, SignatureChange, SongPosition, TimeSignature, MIN_FOLLOW,
    MIN_SCENE_FOLLOW, TICKS_PER_BEAT,
};
use aoto_engine::plan::RenderPlan;
use aoto_engine::Engine;
use proptest::prelude::*;

const SR: u32 = 48_000;
/// 1/32 拍のフレーム数と tick。場所は、すべてこの倍数で書く。
const FRAMES: usize = 375;
const TICKS: u64 = TICKS_PER_BEAT / 32;
/// 新しい計画が届く間隔 (フレーム)。
const SWAP: usize = 3_000;
/// 小節を書き出しておく長さ。
const WRITTEN: usize = 32 * 160;

/// 小節 1 つ。長さは、次の変化で切れていることがある。
#[derive(Debug, Clone, Copy)]
struct Bar {
    start: usize,
    end: usize,
    signature: (u8, u8),
}

/// 分母の音符の長さ。
fn unit((_, denominator): (u8, u8)) -> usize {
    128 / usize::from(denominator)
}

/// 切れていない 1 小節の長さ。
fn whole(signature: (u8, u8)) -> usize {
    unit(signature) * usize::from(signature.0)
}

fn beats(units: usize) -> Beats {
    Beats::from_ticks(u64::try_from(units).expect("units") * TICKS)
}

fn at(units: usize) -> SongPosition {
    SongPosition::Beats(beats(units).to_f64())
}

#[derive(Debug, Clone)]
struct Case {
    first: (u8, u8),
    /// (前の変化からの長さ、拍子)。
    changes: Vec<(usize, (u8, u8))>,
    from: usize,
    turns: Option<(usize, usize)>,
    count_in: u8,
    cuts: Vec<usize>,
}

impl Case {
    fn parts(&self) -> Vec<(usize, (u8, u8))> {
        let mut start = 0;
        let later = self.changes.iter().map(|(long, own)| {
            start += long;
            (start, *own)
        });
        std::iter::once((0, self.first)).chain(later).collect()
    }

    /// `s` の曲を、この拍子で。
    fn song(&self, s: &Session) -> Session {
        let of = |(numerator, denominator)| {
            TimeSignature::new(numerator, denominator).expect("signature")
        };
        let later = self.parts().into_iter().skip(1);
        let changes = later.map(|(at, own)| SignatureChange {
            at: beats(at),
            signature: of(own),
        });
        s.with_signatures(changes.collect()).expect("in order")
    }

    fn bars(&self) -> Vec<Bar> {
        let parts = self.parts();
        let mut bars = Vec::new();
        for (index, (start, signature)) in parts.iter().enumerate() {
            let until = parts.get(index + 1).map_or(WRITTEN, |next| next.0);
            let mut start = *start;
            while start < until {
                let end = (start + whole(*signature)).min(until);
                bars.push(Bar {
                    start,
                    end,
                    signature: *signature,
                });
                start = end;
            }
        }
        bars
    }

    /// 曲が動き出してから `since` だけたったときの、曲の場所。
    fn place(&self, since: usize) -> usize {
        let to = self.from + since;
        match self.turns {
            Some((start, end)) if self.from <= end && to >= end => {
                start + (to - end) % (end - start)
            }
            _ => to,
        }
    }

    fn signature_at(&self, place: usize) -> (u8, u8) {
        let parts = self.parts();
        parts
            .iter()
            .rfind(|part| part.0 <= place)
            .expect("a part")
            .1
    }

    fn setup(&self) -> Vec<Command> {
        let mut own = vec![
            Command::TempoSet { bpm: 240.0 },
            Command::TimeSignatureSet {
                numerator: self.first.0,
                denominator: self.first.1,
            },
            Command::TransportSeek {
                position: at(self.from),
            },
            Command::CountInSet {
                bars: self.count_in,
            },
        ];
        if let Some((start, end)) = self.turns {
            own.push(Command::LoopSet {
                start: at(start),
                end: at(end),
            });
            own.push(Command::LoopSetEnabled { enabled: true });
        }
        own
    }

    fn plan(&self, s: &Session) -> RenderPlan {
        let s = self.song(s);
        RenderPlan::new(Generation::FIRST, s.project(), s.runtime(), SR)
    }

    /// `frames` フレームぶんを、`cuts` の長さで切って鳴らす。計画は `next_plan` が作る: はじめと、前のものから [`SWAP`] フレームたったあとの切れ目で、
    /// 新しいものに替わる (1 つの計画は、デバイスをエンジンに渡すので、2 度は使えない)。`seen` は、切れ目ごとに、書き終えたフレームの数と一緒に呼ぶ。
    fn play(
        &self,
        engine: &mut Engine,
        mut next_plan: impl FnMut() -> RenderPlan,
        frames: usize,
        mut seen: impl FnMut(&Engine, usize),
    ) -> Vec<f32> {
        let mut out = vec![0.0; frames * 2];
        let mut done = 0;
        let (mut plan, mut since) = (next_plan(), 0);
        for cut in self.cuts.iter().cycle() {
            if since >= SWAP {
                (plan, since) = (next_plan(), 0);
            }
            let next = (done + cut).min(frames);
            engine.render(&plan, &mut out[done * 2..next * 2]);
            since += next - done;
            done = next;
            seen(engine, done);
            if done == frames {
                break;
            }
        }
        out
    }
}

fn run(s: &mut Session, commands: &[Command]) {
    for command in commands {
        s.dispatch(command)
            .unwrap_or_else(|why| panic!("{command:?}: {why:?}"));
    }
}

/// `grid` の境界すべて。
fn borders(bars: &[Bar], grid: Grid) -> Vec<usize> {
    let fine = |step: usize| {
        bars.iter()
            .flat_map(|bar| (bar.start..bar.end).step_by(step))
            .collect()
    };
    match grid {
        Grid::None => (0..WRITTEN).collect(),
        Grid::Bar | Grid::Bars(0) => bars.iter().map(|bar| bar.start).collect(),
        Grid::Bars(count) => bars
            .iter()
            .step_by(usize::from(count))
            .map(|bar| bar.start)
            .collect(),
        Grid::Half => fine(64),
        Grid::Quarter => fine(32),
        Grid::Eighth => fine(16),
        Grid::Sixteenth => fine(8),
    }
}

/// 変わらない曲のメトロノームから切り出した、音 1 つ (小節の頭か)。
fn beep(accent: bool) -> Vec<f32> {
    let mut s = Session::default();
    run(
        &mut s,
        &[
            Command::TempoSet { bpm: 240.0 },
            Command::MetronomeSetEnabled { enabled: true },
            Command::TransportSeek {
                position: at(if accent { 0 } else { 32 }),
            },
            Command::TransportStart,
        ],
    );
    let plan = RenderPlan::new(Generation::FIRST, s.project(), s.runtime(), SR);
    let mut out = vec![0.0; 32 * FRAMES * 2];
    Engine::new(SR).render(&plan, &mut out);
    assert!(out.iter().any(|x| *x != 0.0));
    out
}

fn signature() -> impl Strategy<Value = (u8, u8)> {
    (1_u8..=7, prop::sample::select(vec![2_u8, 4, 8, 16]))
        .prop_filter("a bar of half a beat or more", |own| whole(*own) >= 16)
}

fn case() -> impl Strategy<Value = Case> {
    let long = prop_oneof![(1_usize..12).prop_map(|beats| beats * 32), 1_usize..200];
    (
        signature(),
        prop::collection::vec((long, signature()), 0..5),
        prop_oneof![
            Just(0_usize),
            (0_usize..16).prop_map(|beats| beats * 32),
            0_usize..500
        ],
        prop::option::of(
            (0_usize..400, 32_usize..300).prop_map(|(start, long)| (start, start + long)),
        ),
        0_u8..=2,
        prop::collection::vec(1_usize..5_000, 1..6),
    )
        .prop_map(|(first, changes, from, turns, count_in, cuts)| Case {
            first,
            changes,
            from,
            turns,
            count_in,
            cuts,
        })
}

fn quantum() -> impl Strategy<Value = LaunchQuantize> {
    prop::sample::select(vec![
        LaunchQuantize::Bar,
        LaunchQuantize::TwoBars,
        LaunchQuantize::FourBars,
        LaunchQuantize::EightBars,
        LaunchQuantize::Half,
        LaunchQuantize::Quarter,
    ])
}

/// 1 拍のクリップが 2 つ (シーン 1 と 2)。
fn two_clips() -> Session {
    let mut s = Session::default();
    let mut commands = vec![Command::TrackAdd {
        name: "T".to_owned(),
    }];
    for scene in 1..=2_usize {
        let name = format!("S{scene}");
        commands.push(Command::SceneAdd { name: name.clone() });
        commands.push(Command::ClipSet {
            track: 1.into(),
            scene: scene.into(),
            name,
        });
        commands.push(Command::ClipSetLength {
            track: 1.into(),
            scene: scene.into(),
            beats: 1.0,
        });
    }
    run(&mut s, &commands);
    s
}

proptest! {
    #![proptest_config(aoto_cases::usual(48))]

    /// カウントインは、動き出すところの拍子で数える。そのあとは、曲の小節の頭が高い音になる。
    #[test]
    fn the_click_follows_the_bars_of_the_song(case in case()) {
        let mut s = Session::default();
        run(&mut s, &case.setup());
        run(&mut s, &[Command::MetronomeSetEnabled { enabled: true }, Command::TransportStart]);
        let length = 32 * 20;
        let heard = case.play(&mut Engine::new(SR), || case.plan(&s), length * FRAMES, |_, _| {});

        let bars = case.bars();
        let own = case.signature_at(case.from);
        let counted = whole(own) * usize::from(case.count_in);
        let count = (0..counted).step_by(unit(own)).map(|at| (at, at % whole(own) == 0));
        let song = (counted..length).filter_map(|now| {
            let place = case.place(now - counted);
            let bar = bars.iter().find(|bar| (bar.start..bar.end).contains(&place)).expect("a bar");
            let within = place - bar.start;
            (within % unit(bar.signature) == 0).then_some((now, within == 0))
        });
        let pulses: Vec<(usize, bool)> = count.chain(song).filter(|(at, _)| *at < length).collect();
        let sounds = [beep(false), beep(true)];
        let mut wanted = vec![0.0_f32; length * FRAMES * 2];
        for (index, (start, accent)) in pulses.iter().enumerate() {
            let end = pulses.get(index + 1).map_or(length, |next| next.0);
            let into = &mut wanted[start * FRAMES * 2..end * FRAMES * 2];
            for (to, from) in into.iter_mut().zip(&sounds[usize::from(*accent)]) {
                *to = *from;
            }
        }
        let differs = heard.iter().zip(&wanted).position(|(a, b)| a.to_bits() != b.to_bits());
        prop_assert_eq!(differs.map(|at| (at / 2, heard[at], wanted[at])), None, "{:?}", pulses);
    }

    /// 動いている曲では、次の境界で始まる。止まっている曲では、直前の境界へ戻って始まる。
    #[test]
    fn a_launch_lands_on_the_bars_of_the_song(case in case(), quantize in quantum(), gone in 1_usize..200) {
        let case = Case { turns: None, count_in: 0, ..case };
        let lines = borders(&case.bars(), quantize.grid());
        let launch = [
            Command::LaunchSetQuantize { quantize },
            Command::ClipLaunch { track: 1.into(), scene: 1.into() },
        ];
        let head = |engine: &Engine| {
            let launches = engine.launches();
            let active = launches.lanes.iter().flatten().find_map(|own| own.lane.source.active());
            active.map(|own| (own.origin.after(Beats::ZERO), own.counted))
        };
        let said = |units: usize| (i64::try_from(beats(units).ticks()).expect("ticks"), beats(units));

        let mut s = two_clips();
        run(&mut s, &case.setup());
        let mut stopped = s.clone();
        run(&mut stopped, &launch);
        let mut engine = Engine::new(SR);
        case.play(&mut engine, || case.plan(&stopped), 1, |_, _| {});
        let before = *lines.iter().rfind(|line| **line <= case.from).expect("a border");
        prop_assert_eq!(head(&engine), Some(said(before)), "stopped at {}", case.from);

        run(&mut s, &[Command::TransportStart]);
        let mut engine = Engine::new(SR);
        case.play(&mut engine, || case.plan(&s), gone * FRAMES, |_, _| {});
        run(&mut s, &launch);
        let now = case.from + gone;
        let next = *lines.iter().find(|line| **line >= now).expect("a border");
        let plan = || case.plan(&s);
        case.play(&mut engine, &plan, (next - now) * FRAMES + 1, |engine, done| {
            assert_eq!(head(engine).is_some(), done > (next - now) * FRAMES, "at {now}, border {next}");
        });
        prop_assert_eq!(head(&engine), Some(said(next)));
    }

    /// 小節で数える間隔は、始まったところの拍子で決まる。曲が折り返しても、鳴っている途中で拍子が変わっても、変わらない。
    #[test]
    fn a_follow_action_counts_the_bars_where_it_began(case in case(), counts in (1_u16..4, 1_u16..4), rows in any::<bool>()) {
        follows(&case, counts, rows)?;
    }
}

/// `counts` 小節ごとに、2 つのクリップ (`rows` なら行) を行き来する曲が、表から求めたフレームで移るか。
fn follows(case: &Case, counts: (u16, u16), rows: bool) -> Result<(), TestCaseError> {
    let case = Case {
        count_in: 0,
        ..case.clone()
    };
    let mut s = two_clips();
    run(&mut s, &case.setup());
    run(
        &mut s,
        &[Command::LaunchSetQuantize {
            quantize: LaunchQuantize::None,
        }],
    );
    for (scene, other, count) in [(1_usize, 2_usize, counts.0), (2, 1, counts.1)] {
        run(
            &mut s,
            &[if rows {
                Command::SceneSetFollow {
                    scene: scene.into(),
                    count,
                    unit: SceneFollowUnit::Bars,
                    a: SceneDeed::Scene {
                        scene: other.into(),
                    },
                    chance_a: 1,
                    b: SceneDeed::Nothing,
                    chance_b: 0,
                }
            } else {
                Command::ClipSetFollow {
                    track: 1.into(),
                    scene: scene.into(),
                    count,
                    unit: FollowUnit::Bars,
                    a: FollowDeed::Clip { clip: other.into() },
                    chance_a: 1,
                    b: FollowDeed::Nothing,
                    chance_b: 0,
                }
            }],
        );
    }
    run(
        &mut s,
        &[if rows {
            Command::SceneLaunch { scene: 1.into() }
        } else {
            Command::ClipLaunch {
                track: 1.into(),
                scene: 1.into(),
            }
        }],
    );

    let length = 32 * 30;
    let least = if rows { MIN_SCENE_FOLLOW } else { MIN_FOLLOW };
    let least = usize::try_from(least.ticks() / TICKS).expect("least");
    let (mut moves, mut now) = (Vec::new(), 0);
    loop {
        let count = if moves.len() % 2 == 0 {
            counts.0
        } else {
            counts.1
        };
        let bar = whole(case.signature_at(case.place(now)));
        now += bar * usize::from(count).max(least.div_ceil(bar));
        if now >= length {
            break;
        }
        moves.push(now);
    }
    // 鳴っている途中で、中身の同じ新しい計画が何度も届く: 次に移るところは、そのたびに決め直される。
    let mut wrong = None;
    case.play(
        &mut Engine::new(SR),
        || case.plan(&s),
        length * FRAMES,
        |engine, done| {
            let launches = engine.launches();
            let lane = launches
                .lanes
                .iter()
                .flatten()
                .find_map(|own| own.lane.source.active());
            let steps = if rows {
                launches.row.active.map(|own| own.step)
            } else {
                lane.map(|own| own.step)
            };
            let wanted = moves.iter().filter(|at| **at * FRAMES < done).count();
            let wanted = u64::try_from(wanted).expect("steps");
            if steps != Some(wanted) {
                wrong.get_or_insert((done, steps, wanted));
            }
        },
    );
    prop_assert_eq!(wrong, None, "moves at {:?}", moves);
    Ok(())
}

/// ループの終わりちょうどで起動したクリップと行は、折り返した先から聞こえるので、そこの拍子で数える (ランダムなテストが見つけた)。
#[test]
fn a_launch_on_the_end_of_the_loop_counts_the_bars_at_its_start() {
    let case = Case {
        first: (2, 2),
        changes: vec![(64, (5, 2))],
        from: 122,
        turns: Some((32, 122)),
        count_in: 0,
        cuts: vec![1_000],
    };
    for rows in [false, true] {
        follows(&case, (1, 1), rows).expect("moves");
    }
}
