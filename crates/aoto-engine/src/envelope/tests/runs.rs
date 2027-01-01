//! 値をまとめて読む道 ([`super::super::run`]) を、1 フレームずつ読む道と比べる。
//!
//! 1 フレームのブロックでは、まとめて読むところがない ([`SHORTEST`]): どの値も [`super::super::Cursor::read`] が読む。同じ計画を、片方の
//! エンジンには 1 フレームずつ、もう片方には長さのばらばらなブロックで渡して、音とすべての値が、ビットまで同じかを見る。
//! 1 フレームずつの道が正しいことは、[`super`] と `lfo/tests.rs` が、別に書いた実装と比べている。

use aoto_core::{
    Command, DeviceKind, LaunchQuantize, LfoRate, LfoShape, Session, MAX_LFOS_PER_TRACK,
};
use proptest::prelude::*;

use super::super::{RUN, SHORTEST};
use super::{
    arrange, at, commands, deed, first, heard, home, lane, plan, points, racked, run, stage, target,
};
use super::{focused, Deed, Drawn, Start, SR, TARGETS};
use crate::chain::{LayoutPlan, MAX_VALUES};
use crate::Engine;

/// 途中のない値と、書ける 2 つの値。
const CHOICES: [(&str, [&str; 2]); 4] = [
    ("device_param/8/eq_bell2", ["enabled", "disabled"]),
    ("device_param/5/filter", ["lowpass", "highpass"]),
    ("device_param/7/sat_shape", ["tanh", "sine"]),
    ("device_param/4/crush_bits", ["3", "8"]),
];

const SHAPES: &[LfoShape] = &[
    LfoShape::Sine,
    LfoShape::Triangle,
    LfoShape::SawUp,
    LfoShape::SawDown,
    LfoShape::Square,
    LfoShape::SampleHold,
];

#[derive(Debug, Clone)]
enum Act {
    Edit(Deed),
    /// `device` 番めのデバイスをバイパスする (戻す)。
    Bypass(usize, bool),
    /// 拍の少し手前 (拍の何分の 1 か) へ頭出しして、次の拍で起動する: 起動が、ブロックの途中に来る。
    Queue(usize, f64),
    /// `lfo` 番めの LFO が [`TARGETS`] を動かす量。
    Sway(usize, usize, f32),
    Shape(usize, LfoShape, LfoRate),
    /// 途中のない値の線。
    Switch(usize, usize, Vec<u32>),
}

fn shape() -> impl Strategy<Value = (LfoShape, LfoRate)> {
    let rate = prop_oneof![
        2 => prop::sample::select(&[0.0625, 0.25, 1.0][..]).prop_map(LfoRate::Beats),
        2 => prop::sample::select(&[0.3, 7.0, 20.0][..]).prop_map(LfoRate::Hz),
    ];
    (prop::sample::select(SHAPES), rate)
}

fn act() -> impl Strategy<Value = Act> {
    let aim = 0..TARGETS.len();
    prop_oneof![
        12 => deed().prop_map(Act::Edit),
        2 => (2usize..10, any::<bool>()).prop_map(|(a, b)| Act::Bypass(a, b)),
        3 => (1usize..4, 0.0005..0.02f64).prop_map(|(a, b)| Act::Queue(a, b)),
        3 => (1..=MAX_LFOS_PER_TRACK, aim, prop_oneof![Just(0.0f32), -1.0f32..1.0])
            .prop_map(|(a, b, c)| Act::Sway(a, b, c)),
        2 => (1..=MAX_LFOS_PER_TRACK, shape()).prop_map(|(a, (b, c))| Act::Shape(a, b, c)),
        2 => (0usize..4, 0..CHOICES.len(), prop::collection::vec(1u32..9_000, 1..6))
            .prop_map(|(a, b, c)| Act::Switch(a, b, c)),
    ]
}

fn orders(act: &Act) -> Vec<Command> {
    let track = 1.into();
    let quantize = |quantize| Command::LaunchSetQuantize { quantize };
    match act {
        Act::Edit(deed) => commands(deed),
        Act::Bypass(device, bypassed) => vec![Command::DeviceSetBypass {
            track: 1.into(),
            device: (*device).into(),
            bypassed: *bypassed,
        }],
        Act::Queue(scene, gap) => vec![
            Command::TransportSeek {
                position: at(1.0 - gap),
            },
            quantize(LaunchQuantize::Quarter),
            Command::ClipLaunch {
                track,
                scene: (*scene).into(),
            },
            quantize(LaunchQuantize::None),
        ],
        Act::Sway(lfo, to, depth) => vec![Command::LfoSetDepth {
            track: aoto_core::Host::Track(track),
            lfo: (*lfo).into(),
            target: target(TARGETS[*to].to),
            depth: *depth,
        }],
        Act::Shape(lfo, shape, rate) => vec![
            Command::LfoSetShape {
                track: aoto_core::Host::Track(track),
                lfo: (*lfo).into(),
                shape: *shape,
            },
            Command::LfoSetRate {
                track: aoto_core::Host::Track(track),
                lfo: (*lfo).into(),
                rate: *rate,
            },
        ],
        Act::Switch(scene, to, gaps) => {
            let (to, values) = CHOICES[*to];
            let mut place = 0;
            let words = gaps.iter().zip(values.iter().cycle()).map(|(gap, value)| {
                place += gap;
                format!("{}:{value}:hold", f64::from(place) / 40_000.0)
            });
            vec![Command::EnvelopeSet {
                track: track.into(),
                scene: home(*scene),
                target: target(to).into(),
                points: points(&words.collect::<Vec<_>>().join(" ")),
            }]
        }
    }
}

// 1 フレームのブロックは、まとめて読まない: 1 フレームずつの道を、比べる相手にできる。
const _: () = assert!(SHORTEST > 1);

/// 2 つのエンジンの音と値が、ビットまで同じか。`cuts` は、まとめて読むほうのブロックの長さ (繰り返す)。
fn agree(
    start: Start,
    lanes: &[Drawn],
    shapes: &[(LfoShape, LfoRate)],
    acts: Vec<(usize, Act)>,
    cuts: &[usize],
) -> Result<(), TestCaseError> {
    agree_laid_out(start, &LayoutPlan::SERIAL, lanes, shapes, acts, cuts)
}

/// [`agree`] の、トラック 1 のエフェクトに、並列のところ `layout` があるとき。
fn agree_laid_out(
    start: Start,
    layout: &LayoutPlan,
    lanes: &[Drawn],
    shapes: &[(LfoShape, LfoRate)],
    mut acts: Vec<(usize, Act)>,
    cuts: &[usize],
) -> Result<(), TestCaseError> {
    let plan = |session: &Session| racked(session, layout);
    let mut session = stage();
    let track = 1.into();
    for (scene, to, lane) in lanes {
        run(
            &mut session,
            &commands(&Deed::Envelope(*scene, *to, lane.clone())),
        );
    }
    arrange(&mut session);
    for (shape, rate) in shapes {
        let (shape, rate) = (*shape, *rate);
        run(
            &mut session,
            &[Command::LfoAdd {
                track: aoto_core::Host::Track(track),
                shape,
                rate,
            }],
        );
    }
    run(&mut session, &[start.command()]);
    acts.sort_by_key(|(at, _)| *at);
    let mut acts = acts.iter().peekable();
    let mut cuts = cuts.iter().cycle();
    let (mut together, mut apart) = (start.engine(), start.engine());
    let mut now = 0;
    while now < 6_000 {
        while let Some((_, act)) = acts.next_if(|(when, _)| *when <= now) {
            session.settle_launches(&apart.launches().report(), false);
            for order in orders(act) {
                // できないもの (無い線を消す、ない LFO の量) は、何も変えない。
                drop(session.dispatch(&order));
            }
        }
        let next = acts.peek().map_or(6_000, |(when, _)| *when);
        let len = (*cuts.next().expect("a cut")).min(next - now).max(1);
        let (one, other) = (plan(&session), plan(&session));
        let mut sound = vec![0.0f32; 2 * len];
        together.render(&one, &mut sound);
        let mut frames = vec![0.0f32; 2 * len];
        for frame in frames.chunks_mut(2) {
            apart.render(&other, frame);
        }
        for (index, (a, b)) in sound.iter().zip(&frames).enumerate() {
            // どちらも同じ NaN なら、ビットは等しい。
            let at = now + index / 2;
            prop_assert!(a.is_finite() && b.is_finite(), "frame {at}: {a} / {b}");
            prop_assert_eq!(a.to_bits(), b.to_bits(), "frame {}: {} / {}", at, a, b);
        }
        // 鳴っていなければ、値はない。
        if apart.chains[first(&other)].is_live() {
            for aim in &TARGETS {
                let id = session.project().envelope_target(track, target(aim.to));
                let id = id.expect("target");
                let (a, b) = (heard(&together, &one, id), heard(&apart, &other, id));
                prop_assert!(a.is_finite() && b.is_finite(), "{}: {a} / {b}", aim.to);
                prop_assert_eq!(
                    a.to_bits(),
                    b.to_bits(),
                    "{} at {}: {} / {}",
                    aim.to,
                    now + len,
                    a,
                    b
                );
            }
        }
        now += len;
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig { max_shrink_iters: 300, ..aoto_cases::usual(96) })]

    /// 起動・折り返し・飛び・計画の取り替え・遅れの変わり目・バイパス・手の上書きが、まとめて読むところのどこに来ても、
    /// 音も値も、1 フレームずつ読んだのと同じ。
    #[test]
    fn reading_together_is_reading_a_frame_at_a_time(
        lanes in prop::collection::vec((0usize..4, 0..TARGETS.len(), lane()), 0..9),
        shapes in prop::collection::vec(shape(), 0..=MAX_LFOS_PER_TRACK),
        acts in prop::collection::vec((0usize..5_500, act()), 0..24),
        cuts in prop::collection::vec(prop_oneof![1usize..9, 1usize..200, Just(RUN), Just(128)], 1..6),
    ) {
        agree(Start::Clip, &lanes, &shapes, acts, &cuts)?;
    }

    /// 曲の線が、配置の線と手と LFO と、同じ少ない先に重なっていても同じ。
    #[test]
    fn reading_the_song_together_is_reading_a_frame_at_a_time(
        focus in prop::array::uniform3(0..TARGETS.len()),
        lanes in prop::collection::vec((prop_oneof![3 => Just(0usize), 2 => 1usize..4], 0usize..3, lane()), 1..8),
        shapes in prop::collection::vec(shape(), 0..=2),
        acts in prop::collection::vec((0usize..5_500, act()), 0..16),
        cuts in prop::collection::vec(prop_oneof![1usize..9, 1usize..200, Just(RUN), Just(128)], 1..6),
    ) {
        let lanes: Vec<Drawn> = lanes.into_iter().map(|(scene, to, lane)| (scene, focus[to], lane)).collect();
        let acts = acts.into_iter().map(|(at, act)| (at, match act {
            Act::Edit(deed) => Act::Edit(focused(deed, focus)),
            other => other,
        }));
        agree(Start::Song, &lanes, &shapes, acts.collect(), &cuts)?;
    }
}

proptest! {
    #![proptest_config(ProptestConfig { max_shrink_iters: 300, ..aoto_cases::usual(32) })]

    /// 並列の道に分かれていても同じ。鍵を待つデバイスが道の中にあれば、鍵の付け外しで、鳴っている途中に道の遅れも変わる。
    #[test]
    fn reading_together_in_lanes_is_reading_a_frame_at_a_time(
        layout in (0usize..4, prop::collection::vec((0usize..4, 0.1f32..1.0), 2..5)),
        lanes in prop::collection::vec((0usize..4, 0..TARGETS.len(), lane()), 1..9),
        shapes in prop::collection::vec(shape(), 0..=2),
        acts in prop::collection::vec((0usize..5_500, act()), 0..16),
        cuts in prop::collection::vec(prop_oneof![1usize..9, 1usize..200, Just(128)], 1..6),
    ) {
        // トラック 1 のエフェクトは 8 つ。
        let (at, mut own) = layout;
        let mut left = 8 - at;
        for (devices, _) in &mut own {
            *devices = left.min(*devices);
            left -= *devices;
        }
        agree_laid_out(Start::Clip, &LayoutPlan::rack(at, &own), &lanes, &shapes, acts, &cuts)?;
    }
}

/// どの値も線が動かしているあいだに、サイドチェーンの遅れが付いて、外れる。デバイス・ストリップ・センドのどれも、時計を読むところが
/// 移るフレームを、まとめて読み飛ばさない。
#[test]
fn a_change_of_the_delay_is_never_read_over() {
    let zigzag = |target: usize| {
        let points = (0..9).map(|at| (at * 1_500, if at % 2 == 0 { 0.2 } else { 0.7 }, Some(0.0)));
        (1, target, points.collect())
    };
    let lanes: Vec<Drawn> = (0..TARGETS.len()).map(zigzag).collect();
    for start in [1_500, 1_511] {
        let keys = [(start, true), (start + 2_000, false)];
        let acts = keys.map(|(at, on)| (at, Act::Edit(Deed::Key(on))));
        agree(Start::Clip, &lanes, &[], acts.to_vec(), &[RUN, 200]).expect("the same sound");
    }
}

/// 何も動かしていないあいだに時計を読むところが移り、移り終える前に LFO が付いて、遅れがもとに戻る。次に移れるまでのフレーム数は、
/// 移ったのがブロックのどこでも同じ。
#[test]
fn a_reading_that_moves_inside_an_undriven_block_waits_as_long_as_ever() {
    let sine = (LfoShape::Sine, LfoRate::Beats(0.0625));
    for cut in [2, 7, RUN, 128] {
        let acts = vec![
            (289, Act::Edit(Deed::Key(true))),
            (363, Act::Sway(1, 6, -0.28)),
            (363, Act::Edit(Deed::Key(false))),
        ];
        agree(Start::Clip, &[], &[sine], acts, &[cut]).expect("the same sound");
    }
}

/// 線がなく LFO だけが動かしているあいだに、頭出しで曲の時計が飛ぶ。値は、飛んだフレームからつなぎ直す。
#[test]
fn a_seek_under_an_lfo_is_never_read_over() {
    let sway = |target: usize| (0, Act::Sway(1, target, 0.4));
    for (shape, rate) in [
        (LfoShape::SawUp, LfoRate::Beats(1.0)),
        (LfoShape::SampleHold, LfoRate::Beats(0.25)),
    ] {
        for start in [1_500, 1_511] {
            let mut acts: Vec<_> = (0..TARGETS.len()).map(sway).collect();
            acts.push((start, Act::Edit(Deed::Seek(0.6))));
            acts.push((start + 1_000, Act::Edit(Deed::Seek(0.05))));
            agree(Start::Clip, &[], &[(shape, rate)], acts, &[RUN, 200]).expect("the same sound");
        }
    }
}

/// バイパスした EQ の値を、線が動かす。EQ は値の動くフレームもまとめて通すが、バイパスしているあいだは、音に触らない。
#[test]
fn a_line_on_a_bypassed_equalizer_leaves_the_sound_alone() {
    let lanes = [(1, 7, vec![(0, 0.0, Some(0.0))])];
    let acts = vec![
        (0, Act::Bypass(8, true)),
        (0, Act::Queue(2, 0.0005)),
        (13, Act::Edit(Deed::Launch(1))),
    ];
    agree(Start::Clip, &lanes, &[], acts, &[1, RUN]).expect("the same sound");
}

/// 鳴り始めのフレームの中に、線のなだらかな角がある (急な角は、飛びになる)。遅れて読む値は、遅れが溜まるまで、そのフレームを読み続ける。
/// 溜まったフレームでも、角の先ではなく、フレームの頭の値を読む。
#[test]
fn a_corner_inside_the_first_frame_is_read_from_its_head() {
    let corner = |target: usize| {
        // 1 フレームは、1/40000 拍より長い。
        let points = vec![
            (0, 0.5, Some(0.0)),
            (1, 0.502, Some(0.0)),
            (9_000, 0.9, Some(0.0)),
        ];
        (1, target, points)
    };
    let lanes: Vec<Drawn> = (0..TARGETS.len()).map(corner).collect();
    // まとめて読もうとするフレームの 1 つが、ちょうど遅れの溜まったところに来る切り方。
    for first in 1..40 {
        agree(Start::Clip, &lanes, &[], Vec::new(), &[first, 128]).expect("the same sound");
    }
}

/// 遅れのないチェーンでは、挿したばかりのデバイス、鳴り始めたストリップとセンドも、時計を読める。それでも、最初のフレームは、
/// つまみからつながずに、線の値から始まる。
#[test]
fn the_first_frame_starts_at_the_line_and_does_not_slide_there() {
    const FAR: [(&str, f64); 4] = [
        ("device_param/5/gain_db", -30.0),
        ("track_mix/volume_db", -20.0),
        ("track_mix/pan", 0.75),
        ("send_level/2", -24.0),
    ];
    let mut session = Session::default();
    let start = [
        Command::TrackAdd { name: "a".into() },
        Command::ReturnAdd { name: "r".into() },
        Command::SendSet {
            track: 1.into(),
            to: 2.into(),
            level_db: 0.0,
        },
        Command::SceneAdd { name: "s".into() },
        Command::ClipSet {
            track: 1.into(),
            scene: 1.into(),
            name: "c".into(),
        },
        Command::NoteAdd {
            track: 1.into(),
            scene: 1.into(),
            pitch: 50,
            start: 0.0,
            length: 1.0,
            velocity: 100,
        },
        Command::LaunchSetQuantize {
            quantize: LaunchQuantize::None,
        },
    ];
    run(&mut session, &start);
    let lines = FAR.map(|(to, far)| Command::EnvelopeSet {
        track: 1.into(),
        scene: 1.into(),
        target: target(to).into(),
        points: points(&format!("0:{far}")),
    });
    run(&mut session, &lines);
    run(
        &mut session,
        &[Command::ClipLaunch {
            track: 1.into(),
            scene: 1.into(),
        }],
    );
    // 計画の中身は、受け取ったエンジンのものになる。
    let (one, other) = (plan(&session), plan(&session));
    let (mut together, mut apart) = (Engine::new(SR), Engine::new(SR));
    let mut sound = [0.0f32; 2 * RUN];
    together.render(&one, &mut sound);
    let mut frames = [0.0f32; 2 * RUN];
    for frame in frames.chunks_mut(2) {
        apart.render(&other, frame);
    }
    for (to, far) in FAR {
        let id = session.project().envelope_target(1.into(), target(to));
        let id = id.expect("target");
        let (a, b) = (heard(&together, &one, id), heard(&apart, &other, id));
        assert_eq!(a.to_bits(), b.to_bits(), "{to}: {a} / {b}");
        assert!((a - far).abs() < 1e-6, "{to}: {a}");
    }
    assert_eq!(sound.map(f32::to_bits), frames.map(f32::to_bits));
    assert!(sound.iter().any(|x| *x != 0.0));
}

/// まとめた値の置き場 ([`MAX_VALUES`]) に、どの種類のエフェクトの値も入る。音源はチェーンに入らず、値の置き場も別 (`voices/moving.rs`)。
#[test]
fn every_effect_fits_in_the_trails() {
    let kinds = DeviceKind::ALL.into_iter();
    for kind in kinds.filter(|own| *own != DeviceKind::Instrument) {
        assert!(kind.params().len() <= MAX_VALUES, "{kind:?}");
    }
}
