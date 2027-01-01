//! 途中でテンポの変わる曲を鳴らすときの約束 (#306) のうち、位置のほか。位置と音の始まりは `song_reference.rs` が、読み手と比べる。
//!
//! - カウントインは、曲が動き出すところのテンポで数える
//! - メトロノームは、変わったところから、新しいテンポで鳴る
//! - ブロックの切り方も、中身の同じ計画への取り替えも、出力を 1 ビットも変えない
//!
//! 48 kHz。

#![cfg(test)]

use aoto_core::{
    Beats, Bend, Bpm, Command, DeviceKind, EnvelopePoint, Generation, Host, HostRef, Instrument,
    LineHomeRef, ParamId, PointShape, SampleFrame, Session, SongPosition, Tempo, TempoChange,
    TempoMap, TICKS_PER_BEAT,
};
use aoto_engine::plan::RenderPlan;
use aoto_engine::{Engine, Play};
use proptest::prelude::*;

const SR: u32 = 48_000;
/// 切り方と取り替えを比べる長さ。
const FRAMES: usize = 24_000;

/// (始まる tick, BPM)。はじめは tick 0。
type Tempos = Vec<(u64, f64)>;

fn tempo(tempos: &Tempos) -> Tempo {
    let bpm = |value| Bpm::new(value).expect("a tempo");
    let changes = tempos.iter().skip(1).map(|(at, own)| TempoChange {
        at: Beats::from_ticks(*at),
        bpm: bpm(*own),
    });
    let map = TempoMap::new(bpm(tempos[0].1), changes.collect()).expect("in order");
    Tempo::changing(map)
}

fn plan(s: &Session, tempos: &Tempos) -> RenderPlan {
    let heard = (s.runtime(), &aoto_pcm::Samples::NONE);
    RenderPlan::with_tempo(tempo(tempos), Generation::FIRST, s.project(), heard, SR)
}

fn run(s: &mut Session, commands: &[Command]) {
    for command in commands {
        s.dispatch(command)
            .unwrap_or_else(|error| panic!("{command:?}: {error}"));
    }
}

fn at(beats: f64) -> SongPosition {
    SongPosition::from(beats)
}

const BEAT: u64 = TICKS_PER_BEAT;

/// 無音のあとの、音の始まるフレーム。
fn onsets(out: &[f32]) -> Vec<usize> {
    let mut quiet = usize::MAX;
    let mut found = Vec::new();
    for (frame, pair) in out.as_chunks::<2>().0.iter().enumerate() {
        if pair[0] == 0.0 {
            quiet = quiet.saturating_add(1);
        } else {
            if quiet > 100 {
                found.push(frame);
            }
            quiet = 0;
        }
    }
    found
}

/// 2 拍めで 120 から 60 BPM になる曲。メトロノームの音は、鳴らすフレームの次から聞こえる (はじめの値は 0)。
#[test]
fn the_count_in_and_the_metronome_follow_the_tempo_of_their_place() {
    let tempos = vec![(0, 120.0), (2 * BEAT, 60.0)];
    // 1.5 拍から: 120 BPM で 4 つ数え、1/2 拍で変化に着き、そこから 1 拍ごとに 1 秒。
    // 2 拍から: もう変わっているので、60 BPM で数える。
    let cases = [
        (
            1.5,
            vec![0, 24_000, 48_000, 72_000, 108_000, 156_000, 204_000],
        ),
        (2.0, vec![0, 48_000, 96_000, 144_000, 192_000, 240_000]),
    ];
    for (from, clicks) in cases {
        let mut s = Session::default();
        run(
            &mut s,
            &[
                Command::MetronomeSetEnabled { enabled: true },
                Command::CountInSet { bars: 1 },
                Command::TransportSeek { position: at(from) },
                Command::TransportStart,
            ],
        );
        let plan = plan(&s, &tempos);
        for block in [128, 4_801] {
            // 計画の置き場を受け取れるのは、1 つのエンジンだけ。
            let own = plan.clone();
            let mut engine = Engine::new(SR);
            let mut out = vec![0.0f32; 250_000 * 2];
            for part in out.chunks_mut(block * 2) {
                engine.render(&own, part);
            }
            let heard: Vec<usize> = onsets(&out).iter().map(|frame| frame - 1).collect();
            assert_eq!(heard, clicks, "from {from}, {block}");
        }
    }
}

/// [`Engine::locate`] は、曲の頭から、途中の変化を越えて数えたところへ移る。
#[test]
fn a_frame_is_counted_from_the_start_over_every_change() {
    let mut s = Session::default();
    run(&mut s, &[Command::TransportStart]);
    let tempos = vec![(0, 120.0), (2 * BEAT, 60.0), (3 * BEAT, 240.0)];
    // 2 拍が 1 秒、次の 1 拍が 1 秒、あとは 1/4 秒。
    for (frame, beats) in [(24_000, 1.0), (72_000, 2.5), (96_000, 3.0), (102_000, 3.5)] {
        let mut engine = Engine::new(SR);
        let plan = plan(&s, &tempos);
        engine.locate(SampleFrame::new(frame));
        engine.render(&plan, &mut []);
        let position = engine.resume_point().expect("adopted").position;
        assert_eq!(position.beats(), Beats::from_f64(beats).expect("beats"));
    }
}

/// 1 フレームも書かないうちに次の計画が届けば、前の計画で越えるつもりだった変化は、なかったことになる。
#[test]
fn a_plan_that_never_played_leaves_nothing_of_its_changes() {
    let mut s = Session::default();
    run(&mut s, &[Command::TransportStart]);
    // フレーム 0 の途中で、999 BPM になる曲と、ならない曲。
    let (first, last) = (vec![(0, 120.0), (100, 999.0)], vec![(0, 120.0)]);
    let place = |plans: &[&Tempos]| {
        let mut engine = Engine::new(SR);
        for own in plans {
            engine.render(&plan(&s, own), &mut []);
        }
        engine.render(&plan(&s, plans[plans.len() - 1]), &mut [0.0; 2_000]);
        engine.resume_point().expect("adopted").position
    };
    assert_ne!(place(&[&first]), place(&[&last]));
    assert_eq!(place(&[&first, &last]), place(&[&last]));
    assert_eq!(place(&[&last, &first]), place(&[&first]));
}

/// 変化のあとに始まるハットは、そこのテンポの長さで減る: そこから始めたときと、1 ビットも違わない。
#[test]
fn a_hat_after_a_change_decays_at_the_tempo_it_starts_in() {
    let tempos = vec![(0, 120.0), (2 * BEAT, 60.0)];
    let heard = |from: f64| {
        let mut s = Session::default();
        run(
            &mut s,
            &[
                Command::TrackAdd {
                    name: "Hats".to_owned(),
                },
                Command::tune(1, ParamId::Instrument, Instrument::Hat),
                Command::SceneAdd {
                    name: "A".to_owned(),
                },
                Command::ClipSet {
                    track: 1.into(),
                    scene: 1.into(),
                    name: "one".to_owned(),
                },
                Command::ClipSetLength {
                    track: 1.into(),
                    scene: 1.into(),
                    beats: 8.0,
                },
                Command::NoteAdd {
                    track: 1.into(),
                    scene: 1.into(),
                    pitch: 60,
                    start: 3.0,
                    length: 0.25,
                    velocity: 100,
                },
                Command::ArrangeAdd {
                    track: 1.into(),
                    scene: 1.into(),
                    start: at(0.0),
                    length: None,
                },
                Command::TransportSeek { position: at(from) },
                Command::TransportStart,
            ],
        );
        let mut engine = Engine::playing(SR, Play::Song);
        // 3 拍は、頭から 96,000 フレーム。
        let before = if from > 0.0 { 0 } else { 96_000 };
        let mut out = vec![0.0f32; (before + 12_000) * 2];
        engine.render(&plan(&s, &tempos), &mut out);
        out.split_off(before * 2)
    };
    let (through, straight) = (heard(0.0), heard(3.0));
    assert!(straight.iter().any(|x| x.abs() > 0.01));
    assert_eq!(through, straight);
}

/// 起動したクリップは、ループを折り返しても自分の時計で続く。折り返しをまたいで鳴っているハットは、曲の位置からはもう引けない
/// ところで始まっていて、同じ計画が届いても、減り方を変えない。
#[test]
fn a_hat_that_rings_over_a_turn_keeps_the_tempo_it_started_in() {
    // ループは 4 から 6 拍 (起動は小節の頭で起きる)。その手前 (折り返したあとで、鳴り始めの拍に見えるところ) は、ずっと速い。
    let tempos = vec![(0, 600.0), (4 * BEAT, 60.0)];
    let mut s = Session::default();
    let track = Command::TrackAdd {
        name: "Hats".to_owned(),
    };
    let scene = Command::SceneAdd {
        name: "A".to_owned(),
    };
    let clip = Command::ClipSet {
        track: 1.into(),
        scene: 1.into(),
        name: "one".to_owned(),
    };
    let long = Command::ClipSetLength {
        track: 1.into(),
        scene: 1.into(),
        beats: 8.0,
    };
    let note = Command::NoteAdd {
        track: 1.into(),
        scene: 1.into(),
        pitch: 60,
        start: 1.9,
        length: 1.0,
        velocity: 100,
    };
    run(
        &mut s,
        &[
            track,
            Command::tune(1, ParamId::Instrument, Instrument::Hat),
            scene,
            clip,
            long,
            note,
            Command::LoopSet {
                start: at(4.0),
                end: at(6.0),
            },
            Command::LoopSetEnabled { enabled: true },
            Command::TransportSeek { position: at(4.0) },
            Command::SceneLaunch { scene: 1.into() },
        ],
    );
    let heard = |swaps: bool| {
        let mut engine = Engine::playing(SR, Play::Launched);
        // 5.9 拍で鳴り始め、6 拍 (96,000 フレーム) で折り返す。
        let mut out = vec![0.0f32; 110_000 * 2];
        let first = plan(&s, &tempos);
        let (before, after) = out.split_at_mut(100_000 * 2);
        engine.render(&first, before);
        let again = plan(&s, &tempos);
        engine.render(if swaps { &again } else { &first }, after);
        out
    };
    let (kept, swapped) = (heard(false), heard(true));
    assert!(kept[100_000 * 2..].iter().any(|x| x.abs() > 0.01));
    assert_eq!(kept, swapped);
}

/// デモの曲の、どのトラックにも、マスターにも、拍に合わせるディレイを足し、どのクリップにも、テンポで急になる線を引いたもの。
fn echoing() -> Session {
    let mut s = Session::demo();
    let tracks = (1..=s.project().tracks.len()).map(HostRef::from);
    for track in tracks.chain([Host::Master]) {
        let insert = Command::DeviceInsert {
            track,
            position: if track == Host::Master { 1 } else { 2 },
            kind: DeviceKind::Delay,
            chain: None,
        };
        run(&mut s, &[insert]);
    }
    // 0.01 拍で端から端へ: 60 BPM では急でなく、240 BPM では急。まっすぐなものと、どちらへも曲がったもの。
    let points: Vec<EnvelopePoint> = (0..80_u32)
        .map(|own| EnvelopePoint {
            beat: f64::from(own / 2) / 10.0 + f64::from(own % 2) / 100.0,
            value: if own % 2 == 0 { -0.9 } else { 0.9 }.into(),
            shape: PointShape::Line(Bend::new([0.0, 0.6, -0.6][own as usize % 3]).expect("a bend")),
        })
        .collect();
    let mut drawn = 0;
    for track in 1..=s.project().tracks.len() {
        for scene in 1..=s.project().scenes.len() {
            let line = Command::EnvelopeSet {
                track: track.into(),
                scene: LineHomeRef::Clip(scene.into()),
                target: "track_mix/pan".parse().expect("a target"),
                points: points.clone(),
            };
            // クリップのないところもある。
            drawn += usize::from(s.dispatch(&line).is_ok());
        }
    }
    assert!(drawn > 4, "{drawn}");
    s
}

/// 曲に書いたテンポの変化は、フレームの頭にあれば、そこで人がテンポを変えたのと、1 ビットも違わない: ディレイの間隔も、
/// 急な線も、そこから変わる。
/// ハットだけは違う (鳴っている音の減り方は、人が変えれば変わり、曲が変われば変わらない) ので、外す。
#[test]
fn a_change_in_the_song_moves_echoes_and_lines_like_a_person_making_it_there() {
    let mut s = echoing();
    let hats = s.project().tracks.iter().position(|own| own.name == "Hats");
    run(
        &mut s,
        &[
            Command::TrackRemove {
                track: (hats.expect("hats") + 1).into(),
            },
            Command::SceneLaunch { scene: 3.into() },
            Command::TempoSet { bpm: 120.0 },
        ],
    );
    // 2.5 拍 (60,000 フレーム) から 60 BPM、3 拍 (84,000) から 240 BPM。
    let tempos = vec![(0, 120.0), (5 * BEAT / 2, 60.0), (3 * BEAT, 240.0)];
    let mut written = vec![0.0f32; 130_000 * 2];
    Engine::playing(SR, Play::Launched).render(&plan(&s, &tempos), &mut written);
    let mut person = vec![0.0f32; 130_000 * 2];
    let mut engine = Engine::playing(SR, Play::Launched);
    let mut rest = &mut person[..];
    for (bpm, frames) in [(120.0, 60_000), (60.0, 24_000), (240.0, 46_000)] {
        run(&mut s, &[Command::TempoSet { bpm }]);
        let (part, later) = rest.split_at_mut(frames * 2);
        engine.render(&plan(&s, &vec![(0, bpm)]), part);
        rest = later;
    }
    let differs = written.iter().zip(&person).position(|(a, b)| a != b);
    assert_eq!(differs.map(|sample| sample / 2), None);
}

/// 索引は、曲のいちばん速いところで分ける: 速いところでは 1 フレームに収まる長さのノートも、遅いところから始まる曲で、ちゃんと鳴る。
/// 速いところでは、フレームの境をまたいだものだけが鳴り、ほかのノートは黙らない。
#[test]
fn a_note_shorter_than_a_fast_frame_does_not_silence_the_song() {
    // 20 BPM の 1 フレームは 67 tick、999 BPM なら 3,356 tick。ノートは 1,000 tick と 1 拍。
    let tiny = Beats::from_ticks(1_000).to_f64();
    let mut s = Session::default();
    let mut commands = vec![
        Command::TrackAdd {
            name: "Saw".to_owned(),
        },
        Command::tune(1, ParamId::Instrument, Instrument::Saw),
        Command::SceneAdd {
            name: "1".to_owned(),
        },
        Command::ClipSet {
            track: 1.into(),
            scene: 1.into(),
            name: "Two".to_owned(),
        },
    ];
    commands.extend(
        [(0.0, tiny), (0.5, 1.0)].map(|(start, length)| Command::NoteAdd {
            track: 1.into(),
            scene: 1.into(),
            pitch: 60,
            start,
            length,
            velocity: 127,
        }),
    );
    commands.push(Command::SceneLaunch { scene: 1.into() });
    run(&mut s, &commands);
    // 0.25 拍 (36,000 フレーム) から 999 BPM。0.5 拍は、その 721 フレームあと。
    let plan = plan(&s, &vec![(0, 20.0), (BEAT / 4, 999.0)]);
    let mut out = vec![0.0f32; 38_000 * 2];
    Engine::playing(SR, Play::Launched).render(&plan, &mut out);
    let loud = |from: usize, to: usize| out[from * 2..to * 2].iter().any(|x| x.abs() > 1e-4);
    assert!(loud(0, 400), "遅いところの、短いノート");
    assert!(!loud(30_000, 36_700));
    assert!(loud(36_721, 37_500), "速いところの、長いノート");
}

/// 鳴らし方 1 つ。
#[derive(Debug, Clone)]
struct Case {
    tempos: Tempos,
    turns: Option<(u64, u64)>,
    from: u64,
    /// (ブロックの長さ, その前に、中身の同じ計画に取り替えるか)。
    blocks: Vec<(usize, bool)>,
}

fn place() -> impl Strategy<Value = u64> {
    prop_oneof![
        (0..32u64).prop_map(|quarter| quarter * BEAT / 4),
        0..8 * BEAT
    ]
}

fn case() -> impl Strategy<Value = Case> {
    let gap = prop_oneof![2 => place(), 1 => 1..3_000u64];
    let changes = prop::collection::vec((gap, 20.0..999.0f64), 1..8);
    let turns = (place(), BEAT / 4..3 * BEAT);
    (
        20.0..999.0f64,
        changes,
        prop::option::of(turns.prop_map(|(start, long)| (start, start + long))),
        place(),
        prop::collection::vec((1usize..700, any::<bool>()), 1..12),
    )
        .prop_map(|(first, changes, turns, from, blocks)| {
            let mut start = 0;
            let later = changes.into_iter().map(|(gap, own)| {
                start += gap.max(1);
                (start, own)
            });
            Case {
                tempos: std::iter::once((0, first)).chain(later).collect(),
                turns,
                from,
                blocks,
            }
        })
}

proptest! {
    #![proptest_config(aoto_cases::usual(48))]

    /// どのトラックも鳴っている曲で。伸び縮みするクリップの速さは、変化を越えるところではまだ直らず、計画を取り替えると直るので、
    /// 入れていない (#306 の T2 で入れる)。
    #[test]
    fn cuts_and_swaps_change_nothing_over_a_change_of_tempo(case in case()) {
        let mut s = echoing();
        run(&mut s, &[
            Command::MetronomeSetEnabled { enabled: true },
            Command::TransportSeek { position: at(Beats::from_ticks(case.from).to_f64()) },
            Command::SceneLaunch { scene: 3.into() },
        ]);
        if let Some((start, end)) = case.turns {
            let beats = |ticks| at(Beats::from_ticks(ticks).to_f64());
            run(&mut s, &[
                Command::LoopSet { start: beats(start), end: beats(end) },
                Command::LoopSetEnabled { enabled: true },
            ]);
        }
        let own = plan(&s, &case.tempos);
        let mut whole = vec![0.0f32; FRAMES * 2];
        let mut engine = Engine::playing(SR, Play::Launched);
        for part in whole.chunks_mut(2_048) {
            engine.render(&own, part);
        }
        prop_assert!(whole.iter().any(|x| *x != 0.0));

        let mut cut = vec![0.0f32; FRAMES * 2];
        let mut engine = Engine::playing(SR, Play::Launched);
        let mut now = own.clone();
        let (mut rest, mut blocks) = (&mut cut[..], case.blocks.iter().cycle());
        while !rest.is_empty() {
            let (frames, swaps) = *blocks.next().expect("a block");
            if swaps {
                now = plan(&s, &case.tempos);
            }
            let (part, later) = rest.split_at_mut((frames * 2).min(rest.len()));
            engine.render(&now, part);
            rest = later;
        }
        let same = whole.iter().zip(&cut).position(|(a, b)| a.to_bits() != b.to_bits());
        prop_assert_eq!(same.map(|sample| sample / 2), None);
    }
}
