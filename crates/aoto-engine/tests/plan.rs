//! 準備済みの計画 (`aoto_engine::plan`) が守る性質。契約は、モジュール先頭のコメント。
//! 受け渡し (`aoto_engine::exchange`) の性質は `tests/exchange.rs`、索引からイベントを取り出す走査は `tests/scheduler.rs`、
//! 発音は `tests/voices.rs`。
//!
//! 落ちたら、テストの期待値ではなく計画の側を直す: 索引を使い回す条件、計画を取り替えても状態を持ち越すこと。

#![cfg(test)]

use aoto_core::strategies::any_command;
use aoto_core::{
    Automation, Clip, Command, DeviceKind, EnvelopePoint, EnvelopeTarget, EnvelopeTargetRef,
    Filter, Generation, Instrument, LfoRate, LfoShape, MixParam, ParamId, PointShape, SampleFrame,
    Session,
};
use aoto_engine::exchange::{exchange, Capacity};
use aoto_engine::plan::{Planner, RenderPlan};
use aoto_engine::Engine;
use proptest::prelude::*;

const RATES: [u32; 4] = [8_000, 44_100, 48_000, 96_000];

/// 1 トラックに 1 クリップを置いて鳴らす。`notes` は (位置, 長さ)。
fn session(length: f64, notes: &[(f64, f64)], tempo: f64, instrument: Instrument) -> Session {
    let mut session = Session::default();
    let mut commands = vec![
        Command::TrackAdd {
            name: "Voice".to_owned(),
        },
        Command::SceneAdd {
            name: "A".to_owned(),
        },
        Command::ClipSet {
            track: 1.into(),
            scene: 1.into(),
            name: "Clip".to_owned(),
        },
        Command::ClipSetLength {
            track: 1.into(),
            scene: 1.into(),
            beats: length,
        },
        Command::tune(1, ParamId::Instrument, instrument),
        Command::TempoSet { bpm: tempo },
    ];
    for (index, (start, length)) in notes.iter().enumerate() {
        commands.push(Command::NoteAdd {
            track: 1.into(),
            scene: 1.into(),
            pitch: 36 + u8::try_from(index % 48).expect("pitch"),
            start: *start,
            length: *length,
            velocity: 100,
        });
    }
    commands.push(Command::ClipLaunch {
        track: 1.into(),
        scene: 1.into(),
    });
    for command in &commands {
        session.dispatch(command).expect("setup");
    }
    session
}

fn clip_of(session: &Session) -> &Clip {
    session.project().tracks[0].clips[0].as_ref().expect("clip")
}

/// 音を 1 ビットずつ比べるための形。`f32` の `==` は 0.0 と -0.0 を同じとみなすので、ビットで比べる。
fn bits(samples: &[f32]) -> Vec<u32> {
    samples.iter().map(|sample| sample.to_bits()).collect()
}

/// `total` フレームを、`sizes` を順に使って切る (足りなければ繰り返す)。
fn partition(total: usize, sizes: &[usize]) -> Vec<usize> {
    let mut blocks = Vec::new();
    let mut left = total;
    for size in sizes.iter().cycle() {
        if left == 0 {
            break;
        }
        let size = (*size).min(left);
        blocks.push(size);
        left -= size;
    }
    blocks
}

fn tempo() -> impl Strategy<Value = f64> {
    prop_oneof![
        Just(120.0),
        Just(174.0),
        Just(20.0),
        Just(999.0),
        20.0..999.0f64,
    ]
}

fn blocks() -> impl Strategy<Value = Vec<usize>> {
    prop::collection::vec(1usize..=3000, 1..12)
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// どんなコマンドの並びのあとでも (編集、起動と停止、Undo、テンポ、トラックの出入り)、1 つの `Planner` で続けて作った
    /// 計画 (変わっていないクリップの索引を使い回す) は、いちから作った計画と同じもので、同じ音になる (1 ビットも違わない)。
    #[test]
    fn continued_plans_sound_bit_identical_to_fresh_plans_across_any_commands(
        steps in prop::collection::vec((any_command(), 1usize..700), 1..40),
        rate in prop::sample::select(&RATES),
        scene in 1usize..=4,
    ) {
        let mut session = Session::demo();
        let _ = session.dispatch(&Command::SceneLaunch { scene: scene.into() });
        let mut planner = Planner::new(rate);
        let mut continued = Engine::new(rate);
        let mut fresh = Engine::new(rate);
        for (command, frames) in steps {
            let _ = session.dispatch(&command);
            let (project, runtime) = (session.project(), session.runtime());
            let plan = planner.plan(Generation::FIRST, project, runtime).expect("room");
            let again = RenderPlan::new(Generation::FIRST, project, runtime, rate);
            prop_assert!(plan == again, "{:?} のあと", command);
            prop_assert_ne!(plan.stamp(), again.stamp(), "作るたびに、違う印");
            let mut actual = vec![0.0f32; frames * 2];
            let mut expected = vec![0.0f32; frames * 2];
            continued.render(&plan, &mut actual);
            fresh.render(&again, &mut expected);
            prop_assert_eq!(bits(&actual), bits(&expected), "{:?} のあと", command);
        }
    }

    /// (e) 中身が同じ計画に取り替えても (ノートが鳴っている最中でも)、取り替えなかったときと 1 ビットも違わない。
    /// 取り替える計画は、別々に作る (同じ確保を指さない)。受け渡しの口 (`exchange`) を通しても同じ。
    #[test]
    fn switching_to_an_equal_plan_mid_note_changes_nothing(
        scene in 1usize..=4,
        tempo in tempo(),
        rate in prop::sample::select(&RATES),
        total in 1usize..12_000,
        sizes in blocks(),
    ) {
        let mut session = Session::demo();
        session.dispatch(&Command::TempoSet { bpm: tempo }).expect("tempo");
        session.dispatch(&Command::SceneLaunch { scene: scene.into() }).expect("launch");
        // どのトラックにも、持ち越す状態のあるエフェクトをかける (フィルターとサンプルホールド)。
        // 計画を取り替えたときに状態を捨てていれば、音が変わる。
        for track in 1..=session.project().tracks.len() {
            for command in [
                Command::tune(track, ParamId::Filter, Filter::Lowpass),
                Command::tune(track, ParamId::CutoffHz, 900.0),
                Command::tune(track, ParamId::Resonance, 0.8),
                Command::tune(track, ParamId::CrushRateHz, 7_000.0),
            ] {
                session.dispatch(&command).expect("shape");
            }
        }
        let build = || RenderPlan::new(Generation::FIRST, session.project(), session.runtime(), rate);

        let plan = build();
        let mut expected = vec![0.0f32; total * 2];
        Engine::new(rate).render(&plan, &mut expected);

        let mut engine = Engine::new(rate);
        let mut switched = Vec::new();
        let mut through_exchange = Engine::new(rate);
        let (mut sender, mut receiver) = exchange(Capacity::of::<4>());
        let mut exchanged = Vec::new();
        for frames in partition(total, &sizes) {
            let mut block = vec![0.0f32; frames * 2];
            engine.render(&build(), &mut block);
            switched.extend(&block);

            sender.send(build());
            let latest = receiver.latest().expect("a plan");
            through_exchange.render(latest, &mut block);
            exchanged.extend(&block);
        }
        prop_assert_eq!(bits(&switched), bits(&expected));
        prop_assert_eq!(bits(&exchanged), bits(&expected));
    }

    /// (e) 中身の違う計画に取り替えると、新しい計画は、取り替えたコールバックの最初のフレームから効く (それより後ではない)。
    /// 受け渡しの口 (`exchange`) を通して、鳴っている計画・音量とテンポの違う計画・何も鳴らさない計画を行き来する。
    /// 古い計画を 1 ブロックでも使い続ければ、届いた計画をそのまま渡したエンジンと食い違い、何も鳴らさない計画では、
    /// 余韻の長さを過ぎても音が残る。
    #[test]
    fn a_different_plan_takes_effect_at_the_first_frame_after_the_switch(
        scene in 1usize..=4,
        rate in prop::sample::select(&RATES),
        steps in prop::collection::vec((0usize..3, 1usize..700), 2..24),
    ) {
        let silent = Session::demo();
        let mut playing = silent.clone();
        playing.dispatch(&Command::SceneLaunch { scene: scene.into() }).expect("launch");
        let mut changed = playing.clone();
        changed.dispatch(&Command::TempoSet { bpm: 141.0 }).expect("tempo");
        for track in 1..=changed.project().tracks.len() {
            changed
                .dispatch(&Command::tune(track, ParamId::GainDb, -9.0))
                .expect("gain");
        }
        let sessions = [&playing, &changed, &silent];
        // 止めたあと、音が残ってよいフレーム数 (余韻 5 ms と、横取りされた発音が消えるまでの 1 ms)。
        let tail = (rate as usize * 6).div_ceil(1000) + 1;

        let (mut sender, mut receiver) = exchange(Capacity::MIN);
        let mut engine = Engine::new(rate);
        let mut direct = Engine::new(rate);
        let mut previous = None;
        for (which, frames) in steps {
            let session = sessions[which];
            let (project, runtime) = (session.project(), session.runtime());
            // 制御側: 送る。音声スレッド: 次のコールバックで、届いた計画に切り替えて鳴らす。
            let sequence = sender.send(RenderPlan::new(Generation::FIRST, project, runtime, rate));
            let mut actual = vec![1.0f32; frames * 2];
            engine.render(receiver.latest().expect("a plan"), &mut actual);
            prop_assert_eq!(sender.acknowledged(), Some(sequence));

            let mut expected = vec![0.0f32; frames * 2];
            direct.render_project(Generation::FIRST, project, runtime, &mut expected);
            prop_assert_eq!(
                bits(&actual), bits(&expected),
                "計画 {} (前は {:?}) に取り替えたブロック", which, previous
            );
            if which == 2 {
                // 何も鳴らさない計画は、取り替えた最初のフレームで、すべての発音を離す (エンジンの部品に頼らない期待値)。
                prop_assert_eq!(engine.held().count(), 0);
                let after = actual.get(tail * 2..).unwrap_or_default();
                prop_assert!(after.iter().all(|sample| sample.to_bits() == 0));
            }
            previous = Some(which);
        }
    }
}

/// (e) の前提: 上のテストが行き来する 3 つの計画は、同じ位置から鳴らすと、どれも違う音になる
/// (同じ音なら、古い計画を使い続けても見分けられない)。
#[test]
fn the_plans_the_switch_test_alternates_between_sound_different() {
    let silent = Session::demo();
    let mut playing = silent.clone();
    playing
        .dispatch(&Command::SceneLaunch { scene: 3.into() })
        .expect("launch");
    let mut changed = playing.clone();
    changed
        .dispatch(&Command::tune(1, ParamId::GainDb, -9.0))
        .expect("gain");
    let first_block = |session: &Session| {
        let plan = RenderPlan::new(
            Generation::FIRST,
            session.project(),
            session.runtime(),
            48_000,
        );
        let mut engine = Engine::new(48_000);
        // 最初の数フレームは、どの音源も立ち上がりで 0 に近い。4000 フレームめからの 64 フレームを見る。
        let mut out = vec![0.0f32; 8_128];
        engine.render(&plan, &mut out);
        bits(&out[8_000..])
    };
    let (a, b, c) = (
        first_block(&playing),
        first_block(&changed),
        first_block(&silent),
    );
    assert!(a != b && b != c && a != c);
    assert!(c.iter().all(|sample| *sample == 0));
}

fn session_with_long_notes() -> Session {
    session(
        4.0,
        &[(0.0, 1.0), (1.0, 0.5), (3.5, 0.5)],
        120.0,
        Instrument::Saw,
    )
}

/// 続けて作る計画は、変わっていないクリップの索引を作り直さない (音量やテンポを動かすたびに全ノートを並べ直さない)。
/// ノートを変えたクリップと、テンポを変えて分かれ方が変わったクリップは、作り直す。
#[test]
fn the_planner_reuses_the_index_of_an_unchanged_clip() {
    let same_index = |a: &RenderPlan, b: &RenderPlan| {
        let (a, b) = (
            a.clips().next().expect("clip"),
            b.clips().next().expect("clip"),
        );
        std::ptr::eq(a, b)
    };
    let mut session = session_with_long_notes();
    let mut planner = Planner::new(48_000);
    let mut plan = |session: &Session| {
        planner
            .plan(Generation::FIRST, session.project(), session.runtime())
            .expect("room")
    };
    let first = plan(&session);
    session
        .dispatch(&Command::tune(1, ParamId::GainDb, -6.0))
        .expect("gain");
    let quieter = plan(&session);
    assert!(same_index(&first, &quieter));
    assert_ne!(first, quieter, "音量は計画に入っている");

    session
        .dispatch(&Command::TempoSet { bpm: 90.0 })
        .expect("tempo");
    let slower = plan(&session);
    assert!(
        same_index(&quieter, &slower),
        "長いノートだけなら、テンポを変えても同じ索引"
    );

    session
        .dispatch(&Command::NoteAdd {
            track: 1.into(),
            scene: 1.into(),
            pitch: 60,
            start: 2.0,
            length: 0.25,
            velocity: 100,
        })
        .expect("note");
    let edited = plan(&session);
    assert!(!same_index(&slower, &edited));
    assert_eq!(edited.clips().next().expect("clip").note_count(), 4);

    // 使い回した計画と、いちから作った計画は、同じもの。
    assert_eq!(
        edited,
        RenderPlan::new(
            Generation::FIRST,
            session.project(),
            session.runtime(),
            48_000
        )
    );
}

// 独立レビュー (#85): 索引を使い回すかどうかは、ノートの並び (同じ `Arc` か) とループの長さで決める。
// 長さの比較を消しても、どのテストも落ちなかった。クリップを延ばすだけなら、ノートの並びは同じ `Arc` のまま、
// ループだけが長くなる: 前の索引を使い回すと、4 拍で折り返したまま鳴る。
#[test]
fn a_clip_that_only_grew_longer_gets_a_new_index_and_its_next_pass_sounds_like_a_fresh_plan() {
    const RATE: u32 = 48_000;
    // 120 BPM。1 拍が 24000 フレーム。
    const BEAT: usize = 24_000;
    let mut session = session_with_long_notes();
    let mut planner = Planner::new(RATE);
    let mut plan = |session: &Session| {
        planner
            .plan(Generation::FIRST, session.project(), session.runtime())
            .expect("room")
    };
    let short = plan(&session);
    let notes = clip_of(&session).clone();
    let (track, scene) = (1.into(), 1.into());
    session
        .dispatch(&Command::ClipSetLength {
            track,
            scene,
            beats: 8.0,
        })
        .expect("length");
    assert!(
        std::ptr::eq(notes.notes(), clip_of(&session).notes()),
        "延ばしただけなら、ノートの並びは同じ Arc のまま (このテストの前提)"
    );
    let grown = plan(&session);
    let fresh = RenderPlan::new(
        Generation::FIRST,
        session.project(),
        session.runtime(),
        RATE,
    );
    let index = |plan: &RenderPlan| std::ptr::from_ref(plan.clips().next().expect("clip"));
    assert_ne!(
        index(&short),
        index(&grown),
        "長さの違う索引を使い回しています"
    );
    assert!(
        grown == fresh,
        "続けて作った計画が、いちから作った計画と違います"
    );

    // 3 拍めまで鳴らしてから取り替え、次の周回 (8 拍のループの残りと、その次の頭) まで鳴らす。
    let render = |next: &RenderPlan| {
        let mut engine = Engine::new(RATE);
        let mut out = vec![0.0f32; 3 * BEAT * 2];
        engine.render(&short, &mut out);
        let mut out = vec![0.0f32; 10 * BEAT * 2];
        engine.render(next, &mut out);
        bits(&out)
    };
    let heard = render(&grown);
    assert!(
        heard == render(&fresh),
        "延ばしたあとの音が、いちから作った計画の音と違います"
    );
    assert!(
        heard != render(&short),
        "4 拍のままの計画と同じ音です。比べる意味がありません"
    );
    // 5 拍めから 8 拍めは、8 拍のループでは何も鳴らない (ノートは 4 拍めまで)。4 拍のループなら、頭に戻って鳴る。
    let silent = &heard[(2 * BEAT + 12_000) * 2..5 * BEAT * 2];
    assert!(silent.iter().all(|sample| f32::from_bits(*sample) == 0.0));
}

// 索引は、どのクリップのものか (`ClipId`) を持つ。ノートの並びを分け合う 2 つのクリップ (複製) が同じ長さでも、
// 一方の索引をもう一方に使い回さない。
#[test]
fn clips_that_share_their_notes_do_not_share_an_index() {
    const RATE: u32 = 48_000;
    let mut session = session_with_long_notes();
    let scene = 1.into();
    let name = |name: &str| name.to_owned();
    for command in [
        Command::TrackAdd { name: name("Twin") },
        Command::ClipSet {
            track: 2.into(),
            scene,
            name: name("Copy"),
        },
        Command::SceneLaunch { scene },
    ] {
        session.dispatch(&command).expect("setup");
    }
    // 2 つめのクリップに、1 つめと同じノートの並び (同じ `Arc`) を持たせる。コマンドには、まだその操作がない。
    let mut project = session.project().clone();
    let shared = clip_of(&session).content.clone();
    let twin = project.tracks[1].clips[0].as_mut().expect("clip");
    twin.content = shared;
    let both = session.runtime().clone();
    session
        .dispatch(&Command::TrackStop { track: 1.into() })
        .expect("stop");
    let only_twin = session.runtime().clone();

    let mut planner = Planner::new(RATE);
    let _ = planner
        .plan(Generation::FIRST, &project, &both)
        .expect("room");
    let continued = planner
        .plan(Generation::FIRST, &project, &only_twin)
        .expect("room");
    let fresh = RenderPlan::new(Generation::FIRST, &project, &only_twin, RATE);
    assert!(
        continued == fresh,
        "複製のクリップに、元のクリップの索引 (別の ClipId) を使い回しています"
    );
}

/// 違うサンプルレートのために作った計画は、鳴らさない (高さも長さも違う音になる)。位置は進める。
#[test]
fn a_plan_for_another_sample_rate_is_silence() {
    let mut session = Session::demo();
    session
        .dispatch(&Command::SceneLaunch { scene: 3.into() })
        .expect("launch");
    let plan = |rate| {
        RenderPlan::new(
            Generation::FIRST,
            session.project(),
            session.runtime(),
            rate,
        )
    };
    let mut engine = Engine::new(48_000);
    let mut out = vec![1.0f32; 512];
    engine.render(&plan(44_100), &mut out);
    assert!(out.iter().all(|sample| *sample == 0.0));
    assert_eq!(engine.position(), SampleFrame::new(256));
    assert_eq!(
        engine.census().started,
        0,
        "鳴らさない計画で、発音を始めています"
    );
    // 位置は進んでいるので、頭のノートは通り過ぎている。次のノートが来るまで鳴らす。
    let mut out = vec![1.0f32; 48_000];
    engine.render(&plan(48_000), &mut out);
    assert!(out.iter().any(|sample| *sample != 0.0));
}

/// 動かせる先のどれを LFO と線が動かしていても、同じ入力から 2 度作った計画は等しい。計画に NaN が 1 つでも入ると、自分とも等しくならない
/// (パンや dB の目盛りの、使わない対数がそうだった)。
#[test]
fn a_plan_equals_itself_whatever_an_lfo_or_a_line_moves() {
    let mut start = session(4.0, &[(0.0, 1.0)], 120.0, Instrument::Saw);
    let ready = [
        Command::ReturnAdd { name: "r".into() },
        Command::SendSet {
            track: 1.into(),
            to: 2.into(),
            level_db: -6.0,
        },
        Command::LfoAdd {
            track: 1.into(),
            shape: LfoShape::Sine,
            rate: LfoRate::Beats(1.0),
        },
    ];
    for command in &ready {
        start.dispatch(command).expect("setup");
    }
    let mut targets: Vec<(Session, EnvelopeTargetRef, bool)> = vec![
        (
            start.clone(),
            EnvelopeTarget::TrackMix {
                param: MixParam::VolumeDb,
            },
            true,
        ),
        (
            start.clone(),
            EnvelopeTarget::TrackMix {
                param: MixParam::Pan,
            },
            true,
        ),
        (
            start.clone(),
            EnvelopeTarget::SendLevel { to: 2.into() },
            true,
        ),
    ];
    for kind in DeviceKind::ALL {
        let mut own = start.clone();
        let place = |own: &Session| {
            let mut devices = own.project().tracks[0].devices.iter();
            devices.position(|device| device.kind() == kind)
        };
        if place(&own).is_none() {
            // ノートのデバイスは音源の前、ほかは後ろ。
            let mut insert = |position| {
                let track = 1.into();
                let command = Command::DeviceInsert {
                    track,
                    position,
                    kind,
                    chain: None,
                };
                own.dispatch(&command).is_ok()
            };
            assert!(insert(2) || insert(1), "{kind:?}");
        }
        let device = place(&own).expect("a device") + 1;
        for param in kind.params() {
            let target = EnvelopeTarget::DeviceParam {
                device: device.into(),
                param: *param,
            };
            let linear = param.descriptor().automation == Automation::Linear;
            if param.descriptor().automation != Automation::Never {
                targets.push((own.clone(), target, linear));
            }
        }
    }
    assert!(targets.len() > 50, "{}", targets.len());
    let same = |session: &Session, target: &EnvelopeTargetRef| {
        let of = || {
            RenderPlan::new(
                Generation::FIRST,
                session.project(),
                session.runtime(),
                48_000,
            )
        };
        assert!(of() == of(), "{target:?}");
    };
    for (own, target, linear) in targets {
        let stored = own.project().envelope_target(1.into(), target);
        let id = stored.expect("target");
        let value = own.project().tracks[0].stored(id).expect("a value");
        let points = [0.0, 1.0].map(|beat| EnvelopePoint {
            beat,
            value,
            shape: PointShape::Hold,
        });
        let track = 1.into();
        let line = Command::EnvelopeSet {
            track: 1.into(),
            scene: 1.into(),
            target,
            points: points.to_vec(),
        };
        let mut lined = own.clone();
        lined.dispatch(&line).expect("a line");
        same(&lined, &target);
        if linear {
            let depth = Command::LfoSetDepth {
                track,
                lfo: 1.into(),
                target,
                depth: 0.5,
            };
            for mut swayed in [own, lined] {
                swayed.dispatch(&depth).expect("an LFO");
                same(&swayed, &target);
            }
        }
    }
}
