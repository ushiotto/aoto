//! マスターの LFO (`aoto_core::Master::lfos`) を、エンジンの外から聴いた決まり。
//!
//! **時計**: 線 (`master_lines.rs`) と同じく、マスターの LFO は、着いた音の拍 (か、鳴らした長さ) の値でなければならない。どのトラックも同じ LFO で
//! 揺らしたものと、マスターだけを揺らしたものは、同じ音に同じ量をかけるので、1 フレームでもずれれば違う音になる。トラックの LFO が
//! 決まりどおりなことは、`src/lfo/tests.rs` が見ている。

#![cfg(test)]

mod master_support;

use aoto_core::{
    Command, Generation, Host, HostRef, LfoRate, LfoShape, MixParam, ParamId, Session,
};
use aoto_engine::plan::RenderPlan;
use master_support::{
    apart, at, band, bits, cut, drawn, first_difference, gain, looped, place, play, run, tracks,
    turn, Plans, To, SR,
};
use proptest::prelude::*;

/// 揺れる値の、つまみの位置 (dB)。
const BASE: f32 = -12.0;

/// 揺れ 1 つ。
#[derive(Debug, Clone, Copy)]
struct Sway {
    shape: LfoShape,
    rate: LfoRate,
    phase: f32,
    depth: f32,
}

const fn sway(shape: LfoShape, rate: LfoRate) -> Sway {
    Sway {
        shape,
        rate,
        phase: 0.0,
        depth: 0.1,
    }
}

/// `hosts` のそれぞれの `to` のつまみを、低くする: 揺れても 0 dB を超えず、マスターのリミッターは、トラックを揺らしたときも下げない。
fn low(mut session: Session, hosts: &[HostRef], to: To) -> Session {
    for host in hosts {
        let low = match (to, host) {
            (To::Volume, Host::Master) => Command::MasterSetVolume { volume_db: BASE },
            (To::Volume, Host::Track(track)) => Command::TrackSetMix {
                track: *track,
                param: MixParam::VolumeDb,
                value: BASE,
            },
            (To::Gain, _) => turn(*host, place(&session, *host), ParamId::GainDb, BASE),
        };
        run(&mut session, &[low]);
    }
    session
}

/// `hosts` のそれぞれの `to` を、同じ `sway` で揺らす。
fn swayed(session: Session, hosts: &[HostRef], to: To, sway: Sway) -> Session {
    let mut session = low(session, hosts, to);
    for host in hosts {
        let target = match to {
            To::Volume => "track_mix/volume_db".to_owned(),
            To::Gain => gain(&session, *host),
        };
        let (track, lfo) = (*host, 1.into());
        let commands = [
            Command::LfoAdd {
                track,
                shape: sway.shape,
                rate: sway.rate,
            },
            Command::LfoSetPhase {
                track,
                lfo,
                phase: sway.phase,
            },
            // どこでも同じでたらめ。
            Command::LfoSetSeed {
                track,
                lfo,
                seed: 7,
            },
            Command::LfoSetDepth {
                track,
                lfo,
                target: target.parse().unwrap(),
                depth: sway.depth,
            },
        ];
        run(&mut session, &commands);
    }
    session
}

/// どのトラックも同じ LFO で揺らしたものと、マスターだけを揺らしたものが、同じ音か。`before` は、揺らす前にする編集 (`hosts` ごと)。
/// `next` は、LFO を 1 フレームだけずらしたもので、違う音にならなければならない。
fn same_on_both(
    stage: impl Fn(bool, &[HostRef], To) -> Session,
    (sway, next): (Sway, Option<Sway>),
    script: &[(usize, Vec<Command>)],
) {
    for late in [false, true] {
        for to in [To::Volume, To::Gain] {
            let render = |hosts: &[HostRef], sway: Sway, block: usize| {
                play(
                    swayed(stage(late, hosts, to), hosts, to, sway),
                    script,
                    block,
                )
            };
            let told = format!("{late} {to:?} {sway:?}");
            let on_tracks = render(&tracks(), sway, 512);
            let on_master = render(&[Host::Master], sway, 512);
            let plain = play(stage(late, &[Host::Master], to), script, 512);
            assert!(apart(&on_master, &plain) > 0.02, "{told}");
            let off = apart(&on_tracks, &on_master);
            assert!(off < 2e-6, "{told}: {off}");
            if let Some(next) = next {
                // この比べ方は、1 フレームのずれを見分ける。
                let shifted = apart(&on_tracks, &render(&[Host::Master], next, 512));
                assert!(shifted > 1e-5, "{told}: {shifted}");
            }
            for block in [1, 701, 4096] {
                let cut = render(&[Host::Master], sway, block);
                assert!(bits(&cut) == bits(&on_master), "{told} {block}");
            }
        }
    }
}

/// マスターの LFO は、トラックの LFO と同じフレームで山になる: 先読みするデバイスがトラックにもマスターにもあって、折り返しても、頭出ししても、
/// どのブロックの大きさでも。
#[test]
fn an_lfo_on_the_master_turns_with_the_same_one_on_every_track() {
    let stage = |late, _: &[HostRef], _| {
        let mut own = band(late, 0.0, &[(0.0, 16.0)]);
        run(
            &mut own,
            &[looped(), Command::LoopSetEnabled { enabled: true }],
        );
        own
    };
    let seek = [(40_000, vec![Command::TransportSeek { position: at(0.4) }])];
    // 120 BPM では、1 フレームは 1/24000 拍。
    let beats = sway(LfoShape::Sine, LfoRate::Beats(0.25));
    let next = Sway {
        phase: 1.0 / 6_000.0,
        ..beats
    };
    same_on_both(stage, (beats, Some(next)), &seek);
    let hertz = sway(LfoShape::Triangle, LfoRate::Hz(7.0));
    let next = Sway {
        phase: 7.0 / 48_000.0,
        ..hertz
    };
    same_on_both(stage, (hertz, Some(next)), &seek);
    for shape in [LfoShape::Square, LfoShape::SampleHold, LfoShape::SawUp] {
        same_on_both(stage, (sway(shape, LfoRate::Beats(0.3)), None), &seek);
    }
}

/// 秒の速さの LFO は、マスターでも、再生を始めるたびに周の頭から回る: 鳴らしているあいだに止めて、始め直しても、トラックのものと同じ。
#[test]
fn an_lfo_in_hertz_on_the_master_starts_again_with_the_song() {
    let stage = |late, _: &[HostRef], _| band(late, 0.0, &[(0.0, 16.0)]);
    let script = [
        (20_000, vec![Command::TransportStop]),
        // まだ鳴っているうちと、鳴り終わってから。そのあいだ (トラックは鳴り終わり、余韻がマスターの遅れの中にだけ残っている) では、
        // マスターだけが、線の飛びと同じ 5 ms のつなぎをする。
        (20_100, vec![Command::TransportStart]),
        (35_000, vec![Command::TransportStop]),
        (60_000, vec![Command::TransportStart]),
    ];
    let hertz = sway(LfoShape::SawDown, LfoRate::Hz(3.0));
    same_on_both(stage, (hertz, None), &script);

    // 始め直したところからは、はじめから鳴らしたものと同じ値で通る。
    let own = swayed(
        stage(false, &[], To::Volume),
        &[Host::Master],
        To::Volume,
        hertz,
    );
    let script = [
        (20_000, vec![Command::TransportStop]),
        (
            48_000,
            vec![
                Command::TransportSeek { position: at(0.0) },
                Command::TransportStart,
            ],
        ),
    ];
    let again = play(own.clone(), &script, 480);
    let once = play(own, &[], 480);
    let found = first_difference(&again[2 * 48_000..], &once[..2 * 19_000]);
    assert_eq!(found, None);
}

/// 線と LFO が同じ値を動かすときも、トラックと同じ: 線の値のまわりを揺れる。
#[test]
fn an_lfo_sways_the_line_of_the_master_as_it_sways_that_of_a_track() {
    let stage = |late, hosts: &[HostRef], to| {
        let own = band(late, 0.0, &[(0.0, 16.0)]);
        drawn(own, hosts, to, "0:-20 0.7:-9:hold 1.1:-15:hold")
    };
    let beats = sway(LfoShape::Sine, LfoRate::Beats(0.25));
    same_on_both(stage, (beats, None), &[]);
}

/// 量が 0 の LFO と、先のない LFO は、1 ビットも変えない。
#[test]
fn an_lfo_that_moves_nothing_of_the_master_changes_no_bit() {
    for late in [false, true] {
        let stage = band(late, 0.0, &[(0.0, 4.0)]);
        let plain = play(stage.clone(), &[], 480);
        let mut idle = stage.clone();
        let add = Command::LfoAdd {
            track: Host::Master,
            shape: LfoShape::Square,
            rate: LfoRate::Hz(5.0),
        };
        run(&mut idle, &[add]);
        assert!(bits(&play(idle, &[], 480)) == bits(&plain), "{late}");
        for to in [To::Volume, To::Gain] {
            let still = Sway {
                depth: 0.0,
                ..sway(LfoShape::Square, LfoRate::Hz(5.0))
            };
            let host = [Host::Master];
            let own = play(swayed(stage.clone(), &host, to, still), &[], 480);
            let plain = play(low(stage.clone(), &host, to), &[], 480);
            assert!(bits(&own) == bits(&plain), "{late} {to:?}");
        }
    }
}

/// 鳴っているものがないあいだに量を変えると、次の音は、初めのフレームから新しい量で揺れる: 前の値から滑ってこない。中身の違う計画は、
/// 同じ計画とも言わない。
#[test]
fn a_depth_changed_in_silence_is_there_when_the_sound_begins() {
    let slow = sway(LfoShape::Sine, LfoRate::Beats(4.0));
    let host = [Host::Master];
    for late in [false, true] {
        for to in [To::Volume, To::Gain] {
            // ノートは、鳴っているクリップの途中 (12,000 フレーム) から。音量は、そのすぐ前で変えてもよい。
            // デバイスは、クリップが鳴っていれば、トラックのものと同じく 5 ms で動く。
            let stage = band(late, 0.5, &[(0.0, 4.0)]);
            let before = swayed(stage, &host, to, slow);
            let target = match to {
                To::Volume => "track_mix/volume_db".to_owned(),
                To::Gain => gain(&before, Host::Master),
            };
            let edited_at = match to {
                To::Volume => 11_900,
                To::Gain => 11_000,
            };
            let deeper = Command::LfoSetDepth {
                track: Host::Master,
                lfo: 1.into(),
                target: target.parse().unwrap(),
                depth: -0.1,
            };
            let mut after = before.clone();
            run(&mut after, std::slice::from_ref(&deeper));
            let plan = |own: &Session| {
                RenderPlan::new(Generation::FIRST, own.project(), own.runtime(), SR)
            };
            assert_ne!(plan(&before), plan(&after));
            let changed = play(before.clone(), &[(edited_at, vec![deeper])], 480);
            let own = play(after, &[], 480);
            assert_eq!(first_difference(&changed, &own), None, "{late} {to:?}");
            assert!(apart(&own, &play(before, &[], 480)) > 0.02, "{late} {to:?}");
        }
    }
}

/// 鳴っているクリップの無音のところで、四角の LFO が飛び、そこからノートが鳴る。飛んだフレームに中身が同じ計画が届いても、飛びのつなぎは、
/// 同じだけかかる。
#[test]
fn a_jump_of_an_lfo_in_silence_is_joined_the_same_when_equal_plans_arrive() {
    let square = sway(LfoShape::Square, LfoRate::Beats(1.0));
    let stage = band(false, 0.5, &[(0.0, 4.0)]);
    let stage = swayed(stage, &[Host::Master], To::Volume, square);
    let once = cut(&stage, 24_000, &[480], Plans::One);
    assert!(once[..2 * 12_000].iter().all(|own| *own == 0.0));
    assert!(once[2 * 12_000..].iter().any(|own| *own != 0.0));
    let again = cut(&stage, 24_000, &[480], Plans::Fresh);
    assert_eq!(first_difference(&once, &again), None);
}

proptest! {
    #![proptest_config(aoto_cases::usual(96))]

    /// 中身が同じ計画がブロックごとに届いても、マスターの LFO の音は 1 ビットも変わらない: 鳴っていないところでも、線と一緒でも。
    #[test]
    fn equal_plans_change_nothing_while_an_lfo_sways_the_master(
        late in any::<bool>(),
        on_volume in any::<bool>(),
        shape in prop::sample::select(&[LfoShape::Sine, LfoShape::Triangle, LfoShape::SawUp, LfoShape::SawDown, LfoShape::Square, LfoShape::SampleHold][..]),
        rate in prop_oneof![
            prop::sample::select(&[0.0625_f64, 0.25, 0.3, 1.0]).prop_map(LfoRate::Beats),
            (0.5_f64..20.0).prop_map(LfoRate::Hz),
        ],
        phase in 0.0_f32..1.0,
        note in prop::sample::select(&[0.0, 0.25, 1.75]),
        places in prop::sample::select(vec![
            vec![(0.0, 4.0)],
            vec![(0.5, 0.5), (2.0, 1.0)],
            vec![(1.0, 0.25), (1.75, 0.5)],
        ]),
        line in prop::option::of(prop::sample::select(vec![
            "0:-6:hold 1:0:hold 2:-9",
            "0:-20 3:0",
        ])),
        sizes in prop::collection::vec(1_usize..2_000, 1..6),
    ) {
        let to = if on_volume { To::Volume } else { To::Gain };
        let mut stage = band(late, note, &places);
        if let Some(line) = line {
            stage = drawn(stage, &[Host::Master], to, line);
        }
        let own = Sway { shape, rate, phase, depth: 0.3 };
        let stage = swayed(stage, &[Host::Master], to, own);
        let once = cut(&stage, 90_000, &sizes, Plans::One);
        let again = cut(&stage, 90_000, &sizes, Plans::Fresh);
        prop_assert_eq!(first_difference(&once, &again), None);
    }
}
