//! 弾いた音 (`Engine::render_live`)。どんな順のイベントでも、鳴りっぱなしにならず、ブロックの切り方で変わらない。

#![cfg(test)]

use std::collections::BTreeMap;

use aoto_core::strategies::edit;
use aoto_core::{
    Command, DeviceKind, Filter, Generation, Instrument, LfoRate, LfoShape, MidiMessage, MixParam,
    ParamId, SampleMode, Session, MAX_TRACKS,
};
use aoto_engine::live::{plays, LiveDeed, LiveEvent, LiveSource, KEYS};
use aoto_engine::plan::RenderPlan;
use aoto_engine::Engine;
use proptest::prelude::*;
use sampler_support::{sound, Studio};

mod sampler_support;

const RATE: u32 = 48_000;
/// クリップと比べるときのテンポ (1 拍が、ちょうど 24,000 フレーム)。
const TEMPO: u32 = 120;
const PORT: LiveSource = LiveSource(1);
const OTHER: LiveSource = LiveSource(2);

/// 初めて違うサンプルの番号 (長さが違えば、短いほうの長さ)。
fn first_difference(one: &[f32], other: &[f32]) -> Option<usize> {
    let differs = one.iter().zip(other).position(|(a, b)| a != b);
    differs.or_else(|| (one.len() != other.len()).then(|| one.len().min(other.len())))
}

#[track_caller]
fn assert_same(heard: &[f32], expected: &[f32]) {
    assert_eq!(first_difference(heard, expected), None);
}

fn plan_in(generation: Generation, session: &Session, rate: u32) -> RenderPlan {
    RenderPlan::new(generation, session.project(), session.runtime(), rate)
}

fn plan(session: &Session) -> RenderPlan {
    plan_in(Generation::FIRST, session, RATE)
}

fn run(session: &mut Session, commands: &[Command]) {
    for command in commands {
        session
            .dispatch(command)
            .unwrap_or_else(|error| panic!("{command:?}: {error}"));
    }
}

fn arm(track: usize, armed: bool) -> Command {
    Command::TrackSetArm {
        track: track.into(),
        armed,
    }
}

/// `instruments` のトラックが並び、`armed` 本めまでアームしてある。
fn band(instruments: &[Instrument], armed: usize) -> Session {
    let mut session = Session::default();
    for (at, instrument) in instruments.iter().enumerate() {
        let name = "x".to_owned();
        run(&mut session, &[Command::TrackAdd { name }]);
        run(
            &mut session,
            &[
                Command::tune(at + 1, ParamId::Instrument, *instrument),
                Command::tune(at + 1, ParamId::DriveDb, 0.0),
                arm(at + 1, at < armed),
            ],
        );
    }
    session
}

const OF_FM: [&str; 2] = ["fm_index", "fm_ratio"];
const OF_WAVETABLE: [&str; 2] = ["wt_warp", "wt_position"];
const OF_ANALOG: [&str; 2] = ["an_cutoff_hz", "an_resonance"];

/// トラック `track` の FM の深さと比を、LFO が揺らす。深さは、すぐに飛ぶ。揺れの時計は、曲が鳴っているあいだだけ進む。
fn sway(track: usize, params: [&str; 2]) -> Vec<Command> {
    let (track, shapes) = (track.into(), [LfoShape::Square, LfoShape::Sine]);
    let params = params.into_iter().zip([20.0, 9.0]);
    let own = shapes.into_iter().zip(params).enumerate();
    own.flat_map(|(at, (shape, (param, hz)))| {
        let target = format!("device_param/1/{param}").parse().expect("a target");
        let (lfo, rate) = ((at + 1).into(), LfoRate::Hz(hz));
        [
            Command::LfoAdd { track, shape, rate },
            Command::LfoSetDepth {
                track,
                lfo,
                target,
                depth: 0.3,
            },
        ]
    })
    .chain([Command::TransportStart])
    .collect()
}

const fn from(source: LiveSource, message: MidiMessage) -> LiveDeed {
    LiveDeed::Message { source, message }
}

const fn on(key: u8) -> LiveDeed {
    from(
        PORT,
        MidiMessage::NoteOn {
            channel: 0,
            key,
            velocity: 100,
        },
    )
}

const fn off(key: u8) -> LiveDeed {
    from(PORT, MidiMessage::NoteOff { channel: 0, key })
}

const fn control(controller: u8, value: u8) -> LiveDeed {
    from(
        PORT,
        MidiMessage::Control {
            channel: 0,
            controller,
            value,
        },
    )
}

const fn bend(value: i16) -> LiveDeed {
    from(PORT, MidiMessage::Bend { channel: 0, value })
}

/// `events` (曲の頭からのフレーム) を、`sizes` を繰り返したブロックで `frames` フレーム鳴らす。
fn play(
    engine: &mut Engine,
    plan: &RenderPlan,
    events: &[(usize, LiveDeed)],
    sizes: &[usize],
    frames: usize,
) -> Vec<f32> {
    let mut out = vec![0.0; frames * 2];
    let (mut at, mut left) = (0, events);
    let mut sizes = sizes.iter().cycle();
    while at < frames {
        let len = (*sizes.next().expect("a size")).min(frames - at);
        let due = left.partition_point(|(frame, _)| *frame < at + len);
        let (now, later) = left.split_at(due);
        left = later;
        let now: Vec<LiveEvent> = now
            .iter()
            .map(|(frame, deed)| LiveEvent {
                offset: frame.saturating_sub(at),
                deed: *deed,
            })
            .collect();
        engine.render_live(plan, &now, &mut out[at * 2..(at + len) * 2]);
        at += len;
    }
    out
}

fn fresh(session: &Session, events: &[(usize, LiveDeed)], frames: usize) -> Vec<f32> {
    play(
        &mut Engine::new(RATE),
        &plan(session),
        events,
        &[512],
        frames,
    )
}

fn is_silent(samples: &[f32]) -> bool {
    samples.iter().all(|x| x.to_bits() == 0)
}

/// 起動したクリップの、曲の頭のノート 1 つ (1 拍) と、同じフレームで弾いた音は、消音まで 1 ビットも違わない。
/// 弾いた音は、曲が止まっていても、言われたフレームちょうどから鳴る。
#[test]
fn a_played_note_sounds_exactly_like_a_note_of_a_clip_from_the_frame_it_was_given() {
    let still = [
        Instrument::Saw,
        Instrument::Kick,
        Instrument::Fm,
        Instrument::Wavetable,
        Instrument::Analog,
    ];
    let moving = [
        (Instrument::Fm, OF_FM),
        (Instrument::Wavetable, OF_WAVETABLE),
        (Instrument::Analog, OF_ANALOG),
    ];
    let moving = moving.map(|(own, params)| (own, Some(params)));
    for (instrument, swayed) in still.map(|own| (own, None)).into_iter().chain(moving) {
        let sways = swayed.is_some();
        let mut live = band(&[instrument], 1);
        let calm = fresh(&live, &[(0, on(45))], 2_000);
        if let Some(params) = swayed {
            run(&mut live, &sway(1, params));
        }
        assert_eq!(fresh(&live, &[(0, on(45))], 2_000) != calm, sways);
        let mut clip = live.clone();
        run(
            &mut clip,
            &[
                Command::SceneAdd {
                    name: "s".to_owned(),
                },
                Command::ClipSet {
                    track: 1.into(),
                    scene: 1.into(),
                    name: "c".to_owned(),
                },
                Command::NoteAdd {
                    track: 1.into(),
                    scene: 1.into(),
                    pitch: 45,
                    start: 0.0,
                    length: 1.0,
                    velocity: 100,
                },
                Command::TempoSet {
                    bpm: f64::from(TEMPO),
                },
                Command::ClipLaunch {
                    track: 1.into(),
                    scene: 1.into(),
                },
            ],
        );
        let length = (60 * RATE / TEMPO) as usize;
        let expected = fresh(&clip, &[], length + 2_000);
        assert!(expected.iter().any(|x| *x != 0.0));
        // 揺れの時計は進み続けるので、あとで弾いた音は、頭で弾いた音と違う。
        let starts = [0, 1, 511, 512, 700].into_iter();
        for at in starts.take(if sways { 1 } else { 5 }) {
            let events = [(at, on(45)), (at + length, off(45))];
            let heard = fresh(&live, &events, at + length + 2_000);
            assert!(is_silent(&heard[..at * 2]), "{instrument:?} {at}");
            assert!(heard[at * 2..] == expected[..], "{instrument:?} {at}");
        }
    }
}

#[test]
fn every_armed_track_plays_and_no_armed_track_is_silence() {
    let trio = [Instrument::Saw, Instrument::Kick, Instrument::Hat];
    let events = [(10, on(50)), (3_000, off(50))];
    let alone = |instrument| fresh(&band(&[instrument], 1), &events, 5_000);
    let both = fresh(&band(&trio, 2), &events, 5_000);
    let (saw, kick) = (alone(Instrument::Saw), alone(Instrument::Kick));
    for (sum, (a, b)) in both.iter().zip(saw.iter().zip(&kick)) {
        assert!((sum - (a + b)).abs() < 1e-6);
    }
    assert!(!is_silent(&alone(Instrument::Hat)));
    assert!(is_silent(&fresh(&band(&trio, 0), &events, 5_000)));
}

/// 弾いた音も、チェーン・ストリップ・センドを通る。
#[test]
fn played_notes_go_through_the_devices_the_strip_and_the_sends() {
    let events = [(0, on(50))];
    let base = band(&[Instrument::Saw], 1);
    let plain = fresh(&base, &events, 4_000);
    let changed = |commands: &[Command]| {
        let mut session = base.clone();
        run(&mut session, commands);
        fresh(&session, &events, 4_000)
    };
    let louder = changed(&[Command::TrackSetMix {
        track: 1.into(),
        param: MixParam::Pan,
        value: 1.0,
    }]);
    assert!(louder.iter().step_by(2).all(|left| *left == 0.0));
    assert_ne!(
        first_difference(
            &changed(&[Command::tune(1, ParamId::Filter, Filter::Lowpass)]),
            &plain
        ),
        None
    );
    let sent = changed(&[
        Command::ReturnAdd {
            name: "r".to_owned(),
        },
        Command::SendSet {
            track: 1.into(),
            to: 2.into(),
            level_db: 0.0,
        },
    ]);
    for (sent, plain) in sent.iter().zip(&plain) {
        assert!((sent - plain * 2.0).abs() < 1e-5);
    }
}

#[test]
fn velocity_scales_and_the_bend_moves_the_pitch_of_what_sounds() {
    for instrument in [
        Instrument::Saw,
        Instrument::Fm,
        Instrument::Wavetable,
        Instrument::Analog,
    ] {
        let session = band(&[instrument], 1);
        let at = |velocity| {
            let message = MidiMessage::NoteOn {
                channel: 0,
                key: 50,
                velocity,
            };
            fresh(&session, &[(0, from(PORT, message))], 2_000)
        };
        let (soft, loud) = (at(50), at(100));
        for (soft, loud) in soft.iter().zip(&loud) {
            assert!((soft * 2.0 - loud).abs() < 1e-6);
        }
        // いっぱいに下げたベンドは、ちょうど 2 半音下の鍵と同じ高さ (押す前でも、鳴っている途中でも)。
        let lower = fresh(&session, &[(0, on(48))], 4_000);
        for before in [true, false] {
            let events = if before {
                [(0, bend(-8192)), (0, on(50))]
            } else {
                [(0, on(50)), (0, bend(-8192))]
            };
            let bent = fresh(&session, &events, 4_000);
            for (bent, lower) in bent.iter().zip(&lower) {
                assert!((bent - lower).abs() < 1e-3, "{instrument:?} {before}");
            }
        }
        // 真ん中に戻すと、曲げなかったのと同じ鍵。
        let back = [(0, bend(-8192)), (0, bend(0)), (0, on(50))];
        assert_same(&fresh(&session, &back, 2_000), &loud);
    }
}

/// 押さえている鍵の数を、イベントごとに並べる。
fn counts(session: &Session, deeds: &[LiveDeed]) -> Vec<usize> {
    let (mut engine, plan) = (Engine::new(RATE), plan(session));
    let mut out = [0.0; 64];
    let step = |deed: &LiveDeed| {
        engine.render_live(
            &plan,
            &[LiveEvent {
                offset: 3,
                deed: *deed,
            }],
            &mut out,
        );
        engine.keys()
    };
    deeds.iter().map(step).collect()
}

#[test]
fn the_pedal_holds_released_keys_until_it_comes_up() {
    let session = band(&[Instrument::Saw], 1);
    let (down, up) = (control(64, 64), control(64, 63));
    assert_eq!(
        counts(&session, &[on(50), down, off(50), on(52), up, off(52)]),
        [1, 1, 1, 2, 1, 0]
    );
    // ペダルで伸びている鍵を弾き直しても、1 つ。すべて離す (123) はペダルに従い、すべて止める (120) は従わない。
    assert_eq!(
        counts(
            &session,
            &[
                down,
                on(50),
                off(50),
                on(50),
                control(123, 0),
                on(51),
                control(120, 0)
            ]
        ),
        [0, 1, 1, 1, 1, 2, 0]
    );
    // つまみを戻す (121) と、ペダルも上がる。押さえている鍵は残る。
    assert_eq!(
        counts(
            &session,
            &[down, on(50), on(51), off(50), control(121, 0), off(51)]
        ),
        [0, 1, 2, 2, 1, 0]
    );
}

/// ペダルとベンドは、MIDI のチャンネルに 1 つずつ: 同じチャンネルなら、どの入力で動かしても、どの入力で弾いた音にも効き、
/// あとから動かしたほうが勝つ。別のチャンネルには効かない (#159)。
#[test]
fn inputs_on_one_channel_share_the_pedal_and_the_bend() {
    let session = band(&[Instrument::Saw], 1);
    let pedal = |source, channel, value| {
        let controller = 64;
        let message = MidiMessage::Control {
            channel,
            controller,
            value,
        };
        from(source, message)
    };
    let (ours, theirs) = (pedal(PORT, 0, 127), pedal(OTHER, 0, 127));
    let deeds = [on(50), ours, theirs, off(50), pedal(OTHER, 0, 0)];
    assert_eq!(counts(&session, &deeds), [1, 1, 1, 1, 0]);
    let apart = [on(50), pedal(OTHER, 1, 127), off(50)];
    assert_eq!(counts(&session, &apart), [1, 1, 0]);

    let bent = |source, channel| {
        let value = 4_000;
        let message = MidiMessage::Bend { channel, value };
        fresh(&session, &[(0, from(source, message)), (0, on(50))], 2_000)
    };
    assert_same(&bent(OTHER, 0), &bent(PORT, 0));
    assert_ne!(first_difference(&bent(OTHER, 0), &bent(OTHER, 1)), None);
}

#[test]
fn an_input_that_goes_away_takes_only_its_own_keys_pedal_and_bend() {
    let session = band(&[Instrument::Saw], 1);
    let theirs = |message| from(OTHER, message);
    let key = |key| MidiMessage::NoteOn {
        channel: 0,
        key,
        velocity: 9,
    };
    let pedal = MidiMessage::Control {
        channel: 0,
        controller: 64,
        value: 127,
    };
    let deeds = [on(50), theirs(key(50)), theirs(pedal), off(50)];
    assert_eq!(counts(&session, &deeds), [1, 2, 2, 2]);
    // 相手のペダルで伸びていた鍵も、一緒に離れる。
    let gone = [&deeds[..], &[LiveDeed::Release(OTHER)]].concat();
    assert_eq!(counts(&session, &gone).last(), Some(&0));
    let stays = [&deeds[..], &[on(51), LiveDeed::Release(OTHER)]].concat();
    assert_eq!(counts(&session, &stays).last(), Some(&1));
    let own = [&deeds[..], &[LiveDeed::Release(PORT)]].concat();
    assert_eq!(counts(&session, &own).last(), Some(&1));
    // ベンドも戻る。
    let bent = theirs(MidiMessage::Bend {
        channel: 0,
        value: 4_000,
    });
    let plain = fresh(&session, &[(0, on(50))], 2_000);
    let after = |deed| fresh(&session, &[(0, bent), (0, deed), (0, on(50))], 2_000);
    assert_same(&after(LiveDeed::Release(OTHER)), &plain);
    assert_same(&after(LiveDeed::ReleaseAll), &plain);
    assert_ne!(
        first_difference(&after(LiveDeed::Release(PORT)), &plain),
        None
    );
}

/// 鍵の表がいっぱいなら、いちばん古いものを離す。ペダルだけで伸びているものが先。
#[test]
fn the_oldest_key_gives_way_when_there_are_too_many() {
    let session = band(&[Instrument::Saw], 1);
    let full: Vec<LiveDeed> = (0..u8::try_from(KEYS).expect("small"))
        .map(|key| on(key + 20))
        .collect();
    let more = [&full[..], &[on(100)]].concat();
    assert_eq!(counts(&session, &more).last(), Some(&KEYS));
    // 20 は、もう離れている。
    let first = [&more[..], &[off(20)]].concat();
    assert_eq!(counts(&session, &first).last(), Some(&KEYS));
    let second = [&more[..], &[off(21)]].concat();
    assert_eq!(counts(&session, &second).last(), Some(&(KEYS - 1)));
    // 25 はペダルだけで伸びている: 20 より先に譲る。
    let pedal = [
        &full[..],
        &[control(64, 127), off(25), on(100), control(64, 0)],
    ]
    .concat();
    assert_eq!(counts(&session, &pedal).last(), Some(&KEYS));
    let kept = [&pedal[..], &[off(20)]].concat();
    assert_eq!(counts(&session, &kept).last(), Some(&(KEYS - 1)));
}

/// 譲るのは、いちばん前に弾いた鍵: 表の空いたところに入った新しい鍵ではない。
#[test]
fn a_reused_place_in_the_table_does_not_make_a_key_old() {
    let session = band(&[Instrument::Saw], 1);
    let full: Vec<LiveDeed> = (0..).take(KEYS).map(on).collect();
    // 1 つめを離し、その場所に 100 が入る。101 を弾くと、2 つめが譲る。
    let steps = [&full[..], &[off(0), on(100), on(101), off(1), off(100)]].concat();
    let counts = counts(&session, &steps);
    assert_eq!(counts[KEYS..], [KEYS - 1, KEYS, KEYS, KEYS, KEYS - 1]);
}

/// ベンドと「すべて止める」は、同じチャンネルのものだけに効く (0 番のことが、ほかのチャンネルに漏れない)。
#[test]
fn a_channel_leaves_the_others_alone() {
    let press = from(
        PORT,
        MidiMessage::NoteOn {
            channel: 1,
            key: 60,
            velocity: 100,
        },
    );
    let lift = from(
        PORT,
        MidiMessage::NoteOff {
            channel: 1,
            key: 60,
        },
    );
    let session = band(&[Instrument::Saw], 1);
    let plain = fresh(&session, &[(0, press)], 4_000);
    assert_same(
        &fresh(&session, &[(0, press), (900, bend(-8192))], 4_000),
        &plain,
    );
    let studio = sampler(SampleMode::OneShot);
    let silence = |channel| {
        from(
            PORT,
            MidiMessage::Control {
                channel,
                controller: 120,
                value: 0,
            },
        )
    };
    for (channel, sounding) in [(0, 1), (1, 0)] {
        let mut engine = Engine::new(RATE);
        let events = [(0, press), (900, lift), (1_000, silence(channel))];
        play(&mut engine, &studio.plan(), &events, &[256], 20_000);
        assert_eq!(engine.census().sounding, sounding, "{channel}");
    }
}

/// 鍵を押さえたまま、`change` のあとの計画に替えると、しばらくして静かになる。
fn falls_silent(change: impl Fn(&mut Session) -> RenderPlan) {
    let mut session = band(&[Instrument::Saw, Instrument::Saw], 1);
    let mut engine = Engine::new(RATE);
    let heard = play(&mut engine, &plan(&session), &[(0, on(50))], &[256], 2_000);
    assert!(!is_silent(&heard[3_000..]));
    let after = change(&mut session);
    let heard = play(&mut engine, &after, &[], &[256], 2_000);
    assert!(is_silent(&heard[2_000..]));
    // あとから来た消音は、何もしない。
    let heard = play(&mut engine, &after, &[(5, off(50))], &[256], 500);
    assert!(is_silent(&heard));
    assert_eq!((engine.keys(), engine.census().sounding), (0, 0));
}

#[test]
fn disarming_removing_or_replacing_what_plays_never_hangs() {
    falls_silent(|session| {
        run(session, &[arm(1, false)]);
        plan(session)
    });
    falls_silent(|session| {
        run(session, &[Command::TrackRemove { track: 1.into() }]);
        plan(session)
    });
    falls_silent(|session| {
        let other = session.clone();
        plan_in(Generation::FIRST.next(), &other, RATE)
    });
    falls_silent(|session| plan_in(Generation::FIRST, session, 44_100));
}

/// 外して入れ直すあいだに 1 つも計画が届かなくても (届いた計画では、ずっとアームしたまま)、鳴っていた音は離れる。
/// 触っていないトラックの音は、続く。離したあとに弾いた鍵は、何もなかったように鳴る。
#[test]
fn an_arm_that_went_off_between_two_plans_releases_only_its_own_track() {
    let cycles: [&[Command]; 3] = [
        &[arm(1, false), arm(1, true)],
        &[arm(1, false), Command::Undo],
        &[arm(1, false), Command::Undo, Command::Redo, arm(1, true)],
    ];
    for cycle in cycles {
        let mut session = band(&[Instrument::Saw, Instrument::Saw], 2);
        let mut engine = Engine::new(RATE);
        play(&mut engine, &plan(&session), &[(0, on(50))], &[256], 512);
        assert_eq!(engine.census().sounding, 2);
        run(&mut session, cycle);
        let after = plan(&session);
        play(&mut engine, &after, &[], &[256], 2_000);
        assert_eq!(engine.census().sounding, 1, "{cycle:?}");
        // 同じ計画をまた受け取っても、別の編集のあとでも、もう離さない。
        play(
            &mut engine,
            &after,
            &[(0, off(50)), (1, on(52))],
            &[256],
            2_000,
        );
        assert_eq!(engine.census().sounding, 2);
        run(
            &mut session,
            &[Command::MasterSetVolume { volume_db: -3.0 }],
        );
        play(&mut engine, &plan(&session), &[], &[256], 2_000);
        assert_eq!(engine.census().sounding, 2);
    }
}

/// 別の文書では、前の文書で押した鍵は残らず、踏んだままのペダルとベンドは効き続ける。
#[test]
fn a_new_document_forgets_the_keys_but_not_the_pedal_and_the_wheel() {
    let session = band(&[Instrument::Saw], 1);
    let next = plan_in(Generation::FIRST.next(), &session, RATE);
    let mut engine = Engine::new(RATE);
    let before = [(0, control(64, 127)), (0, bend(-8192)), (0, on(50))];
    play(&mut engine, &plan(&session), &before, &[256], 512);
    let heard = play(&mut engine, &next, &[(0, on(60))], &[256], 512);
    assert_eq!((engine.keys(), engine.census().sounding), (1, 1));
    let expected = fresh(&session, &[(0, bend(-8192)), (0, on(60))], 512);
    assert_same(&heard, &expected);
    // 前の文書で押した鍵を離しても、何も起きない。ペダルを上げれば、新しい文書の鍵が離れる。
    play(
        &mut engine,
        &next,
        &[(0, off(50)), (0, off(60))],
        &[256],
        512,
    );
    assert_eq!((engine.keys(), engine.census().sounding), (1, 1));
    play(&mut engine, &next, &[(0, control(64, 0))], &[256], 2_000);
    assert_eq!((engine.keys(), engine.census().sounding), (0, 0));
}

/// `sum` が `one` と `other` の和か (足す順の丸めは許す)。
#[track_caller]
fn assert_sum(sum: &[f32], one: &[f32], other: &[f32]) {
    let parts = one.iter().zip(other).map(|(one, other)| one + other);
    let worst = sum
        .iter()
        .zip(parts)
        .map(|(sum, parts)| (sum - parts).abs());
    let worst = worst.fold(0.0, f32::max);
    assert!(worst < 1e-5, "{worst}");
}

/// 1 拍のクリップを起動して、曲が動いている。クリップには、鍵 45 のノートが 1 つ。
fn looping(session: &Session) -> Session {
    let mut session = session.clone();
    run(
        &mut session,
        &[
            Command::SceneAdd {
                name: "s".to_owned(),
            },
            Command::ClipSet {
                track: 1.into(),
                scene: 1.into(),
                name: "c".to_owned(),
            },
            Command::NoteAdd {
                track: 1.into(),
                scene: 1.into(),
                pitch: 45,
                start: 0.0,
                length: 0.5,
                velocity: 100,
            },
            Command::TempoSet {
                bpm: f64::from(TEMPO),
            },
            Command::ClipLaunch {
                track: 1.into(),
                scene: 1.into(),
            },
        ],
    );
    session
}

/// クリップが鳴らしているのと同じ鍵を弾いても、別々の音: 足し合わされ、片方の消音がもう片方を切ることはない。
#[test]
fn the_same_note_from_a_clip_and_from_a_key_are_two_notes() {
    let still = band(&[Instrument::Saw], 1);
    let song = looping(&still);
    let events = [
        (3_000, on(45)),
        (6_000, off(45)),
        (10_000, on(45)),
        (20_000, off(45)),
    ];
    let both = fresh(&song, &events, 30_000);
    assert_sum(
        &both,
        &fresh(&song, &[], 30_000),
        &fresh(&still, &events, 30_000),
    );
}

/// カウントインから曲に入り、ループを折り返しても、押さえている鍵は、止まった曲で弾いたのと同じに鳴り続ける。
#[test]
fn a_held_key_crosses_the_count_in_and_the_loop() {
    let still = band(&[Instrument::Saw], 1);
    let mut song = looping(&still);
    run(
        &mut song,
        &[
            Command::TransportStop,
            Command::CountInSet { bars: 1 },
            Command::LoopSet {
                start: "1:1".parse().expect("位置"),
                end: "1:2".parse().expect("位置"),
            },
            Command::LoopSetEnabled { enabled: true },
            Command::TransportStart,
        ],
    );
    // 1 小節 (96,000 フレーム) のカウントインと、1 拍のループが 3 回。
    let frames = 96_000 + 3 * 24_000 + 5_000;
    let events = [(90_000, on(50)), (160_000, off(50))];
    let alone = fresh(&song, &[], frames);
    assert!(!is_silent(&alone[96_000 * 2 + 1_000..96_000 * 2 + 2_000]));
    let both = fresh(&song, &events, frames);
    assert_sum(&both, &alone, &fresh(&still, &events, frames));
}

/// グループの中のトラックで弾いた音は、グループのミュートと、ほかのソロで黙る。鍵は残っていて、離せば消える。
#[test]
fn played_notes_obey_the_mute_and_solo_of_their_group() {
    let mut session = band(&[Instrument::Saw, Instrument::Saw], 1);
    run(
        &mut session,
        &[
            Command::GroupAdd {
                name: "g".to_owned(),
            },
            Command::TrackSetOutput {
                track: 1.into(),
                group: Some(3.into()),
            },
        ],
    );
    let audible = |commands: &[Command]| {
        let mut session = session.clone();
        run(&mut session, commands);
        let mut engine = Engine::new(RATE);
        let heard = play(&mut engine, &plan(&session), &[(0, on(50))], &[512], 4_096);
        assert_eq!(engine.keys(), 1);
        let tail = play(&mut engine, &plan(&session), &[(0, off(50))], &[512], 4_096);
        assert!(is_silent(&tail[6_000..]));
        assert_eq!(engine.census().sounding, 0);
        !is_silent(&heard)
    };
    let mute = |track: usize| Command::TrackSetMute {
        track: track.into(),
        muted: true,
    };
    let solo = |track: usize| Command::TrackSetSolo {
        track: track.into(),
        soloed: true,
    };
    assert!(audible(&[]));
    assert!(!audible(&[mute(3)]));
    assert!(audible(&[mute(2)]));
    assert!(!audible(&[solo(2)]));
    assert!(audible(&[solo(3)]));
    assert!(audible(&[solo(2), solo(1)]));
}

/// 遅れのあるエフェクトがほかのトラックにあると、弾いた音も、クリップの音と同じだけ遅れて、そろったまま出る。
#[test]
fn latency_compensation_delays_what_is_played_like_the_clips() {
    let mut still = band(&[Instrument::Saw, Instrument::Saw], 1);
    let plain = fresh(&still, &[(0, on(45))], 4_000);
    run(
        &mut still,
        &[Command::DeviceInsert {
            track: 2.into(),
            position: 2,
            kind: DeviceKind::Saturator,
            chain: None,
        }],
    );
    let played = fresh(&still, &[(0, on(45)), (12_000, off(45))], 14_000);
    assert_same(&played, &fresh(&looping(&still), &[], 14_000));
    let late = plan(&still).latency_frames() as usize;
    assert!(late > 0);
    assert!(is_silent(&played[..late * 2]));
    assert_same(&played[late * 2..8_000], &plain[..8_000 - late * 2]);
}

/// 弾いた音は、離したあとも、アームを外しても、ディレイとリバーブの余韻として響く。そのあいだにトラックを消せば、その場で黙り、
/// 戻しても続きは鳴らない。
#[test]
fn a_track_removed_while_its_effects_ring_leaves_nothing() {
    for kind in [DeviceKind::Delay, DeviceKind::Reverb] {
        let mut session = band(&[Instrument::Saw, Instrument::Saw], 1);
        let insert = Command::DeviceInsert {
            track: 1.into(),
            position: 2,
            kind,
            chain: None,
        };
        run(&mut session, &[insert]);
        let mut engine = Engine::new(RATE);
        let tap = [(0, on(50)), (2_000, off(50))];
        play(&mut engine, &plan(&session), &tap, &[256], 2_048);
        run(&mut session, &[arm(1, false)]);
        let ringing = play(&mut engine, &plan(&session), &[], &[256], 40_000);
        assert_eq!(engine.census().sounding, 0);
        assert!(!is_silent(&ringing[10_000..]), "{kind:?}");
        run(
            &mut session,
            &[Command::TrackRemove { track: 1.into() }, Command::Undo],
        );
        let after = play(&mut engine, &plan(&session), &[], &[256], 40_000);
        assert!(is_silent(&after), "{kind:?}");
    }
}

/// サンプラーのトラック 1 本をアームしてある。音は 1 秒で、だんだん小さくなる。
fn sampler(mode: SampleMode) -> Studio {
    let ramp = |sign: f64| (0..48_000).map(move |n| sign * 0.5 * (1.0 - f64::from(n) / 48_000.0));
    let tone = sound(RATE, &[ramp(1.0).collect(), ramp(-0.5).collect()]);
    let mut studio = Studio::playing(tone, 4.0, &[(45, 0.0, 1.0, 100)]);
    studio.set(ParamId::SmpMode, mode);
    studio.run(&[Command::TransportStop, arm(1, true)]);
    studio
}

/// サンプラーも、弾けばクリップのノートと 1 ビットも違わない音が、左右とも同じフレームから鳴る。
#[test]
fn a_sampler_is_played_like_a_note_of_a_clip() {
    for mode in SampleMode::ALL {
        let mut studio = sampler(mode);
        // 計画は、エンジン 1 つに 1 つ (デバイスの置き場を渡す)。
        let still = [studio.plan(), studio.plan()];
        studio.run(&[Command::TransportStart]);
        let clip = play(&mut Engine::new(RATE), &studio.plan(), &[], &[512], 60_000);
        assert!(clip.iter().any(|x| *x != 0.0) && clip[2_000] != clip[2_001]);
        let events = [(700, on(45)), (24_700, off(45))];
        let heard = play(&mut Engine::new(RATE), &still[0], &events, &[512], 60_700);
        assert!(is_silent(&heard[..1_400]));
        assert_same(&heard[1_400..], &clip);
        // ベンドも効く。
        let bent = [(0, bend(-8192)), (0, on(47))];
        let bent = play(&mut Engine::new(RATE), &still[1], &bent, &[512], 8_000);
        for (at, (bent, plain)) in bent.iter().zip(&heard[1_400..]).enumerate() {
            assert!((bent - plain).abs() < 1e-3, "{at}: {bent} {plain}");
        }
    }
}

/// ワンショットは、鍵を離しても鳴り続ける。アームを外す (入れ直しても)、入力がなくなる、すべて止める、のどれでも止まり、
/// 指を離したのと同じこと、ほかの入力・チャンネルのこと、曲の開始と停止では止まらない。
#[test]
fn a_one_shot_outlives_its_key_but_nothing_that_must_silence_it() {
    let other = MidiMessage::Control {
        channel: 1,
        controller: 120,
        value: 0,
    };
    let ends: [(&str, &[Command], Option<LiveDeed>, u64); 11] = [
        ("nothing", &[], None, 1),
        ("arm off", &[arm(1, false)], None, 0),
        ("arm off and on", &[arm(1, false), arm(1, true)], None, 0),
        ("unplugged", &[], Some(LiveDeed::Release(PORT)), 0),
        ("everything", &[], Some(LiveDeed::ReleaseAll), 0),
        ("all sound off", &[], Some(control(120, 0)), 0),
        ("all notes off", &[], Some(control(123, 0)), 1),
        ("another input", &[], Some(LiveDeed::Release(OTHER)), 1),
        ("another channel", &[], Some(from(PORT, other)), 1),
        (
            "start",
            &[
                Command::TrackStop { track: 1.into() },
                Command::TransportStart,
            ],
            None,
            1,
        ),
        (
            "start and stop",
            &[Command::TransportStart, Command::TransportStop],
            None,
            1,
        ),
    ];
    for held in [false, true] {
        for (name, commands, deed, sounding) in &ends {
            let mut studio = sampler(SampleMode::OneShot);
            let mut engine = Engine::new(RATE);
            let tap = [(0, on(60)), (1_000, off(60))];
            let tap = if held { &tap[..1] } else { &tap[..] };
            play(&mut engine, &studio.plan(), tap, &[256], 2_000);
            assert_eq!(
                (engine.keys(), engine.census().sounding),
                (usize::from(held), 1)
            );
            studio.run(commands);
            let deed: Vec<_> = deed.iter().map(|deed| (0, *deed)).collect();
            play(&mut engine, &studio.plan(), &deed, &[256], 20_000);
            assert_eq!(engine.census().sounding, *sounding, "{name}, held: {held}");
            // 残ったものも、区間の終わりで鳴り終わる。
            play(&mut engine, &studio.plan(), &[(0, off(60))], &[256], 30_000);
            assert_eq!((engine.keys(), engine.census().sounding), (0, 0), "{name}");
        }
    }
}

/// 消音も、鳴らせないあいだに来たものを取りこぼさない。
#[test]
fn keys_that_come_up_while_the_plan_cannot_sound_are_not_held_afterwards() {
    let session = band(&[Instrument::Saw], 1);
    let mut engine = Engine::new(RATE);
    play(&mut engine, &plan(&session), &[(0, on(50))], &[64], 64);
    let wrong = plan_in(Generation::FIRST, &session, 44_100);
    play(&mut engine, &wrong, &[(0, off(50)), (9, on(51))], &[64], 64);
    assert_eq!(engine.keys(), 1);
    play(&mut engine, &wrong, &[(0, off(51))], &[64], 64);
    let heard = play(&mut engine, &plan(&session), &[], &[64], 640);
    assert!(is_silent(&heard));
}

/// 再生の開始と停止、頭出しは、弾いた音に触らない。音源を替えても、離せば消える。
#[test]
fn the_transport_and_a_new_instrument_leave_a_held_key_alone() {
    let mut session = band(&[Instrument::Saw], 1);
    let mut engine = Engine::new(RATE);
    let steady = fresh(&session, &[(0, on(50))], 6_000);
    let mut heard = play(&mut engine, &plan(&session), &[(0, on(50))], &[500], 1_500);
    for command in [
        Command::TransportStart,
        Command::TransportStop,
        Command::tune(1, ParamId::Instrument, Instrument::Kick),
    ] {
        run(&mut session, &[command]);
        heard.extend(play(&mut engine, &plan(&session), &[], &[500], 1_500));
    }
    assert_same(&heard, &steady);
    let gone = play(&mut engine, &plan(&session), &[(0, off(50))], &[500], 1_500);
    assert!(is_silent(&gone[1_000..]));
}

/// 鳴り終わったあとに変えた音量は、次に弾いた音に、途中の傾斜なしで効く。鳴っている途中に変えれば、傾斜で効く。
#[test]
fn a_note_after_silence_starts_at_the_volume_of_the_plan() {
    let mut session = band(&[Instrument::Saw], 1);
    let mut engine = Engine::new(RATE);
    let tap = [(0, on(50)), (300, off(50))];
    play(&mut engine, &plan(&session), &tap, &[512], 2_048);
    let quieter = |session: &mut Session, value| {
        run(
            session,
            &[
                Command::MasterSetVolume { volume_db: value },
                Command::TrackSetMix {
                    track: 1.into(),
                    param: MixParam::VolumeDb,
                    value,
                },
            ],
        );
    };
    quieter(&mut session, -12.0);
    let heard = play(&mut engine, &plan(&session), &tap, &[512], 2_048);
    assert_same(&heard, &fresh(&session, &tap, 2_048));
    // 鳴っている途中の変更は、傾斜で効く (その場で飛ばない)。
    let mut engine = Engine::new(RATE);
    play(&mut engine, &plan(&session), &tap[..1], &[512], 2_048);
    play(&mut engine, &plan(&session), &[(0, off(50))], &[512], 2_048);
    play(&mut engine, &plan(&session), &[(0, on(50))], &[512], 480);
    quieter(&mut session, 0.0);
    let heard = play(&mut engine, &plan(&session), &[], &[512], 512);
    let jump = fresh(&session, &[(0, on(50))], 992);
    assert!(
        (heard[2] - jump[962]).abs() > 1e-3,
        "{} {}",
        heard[2],
        jump[962]
    );
}

#[test]
fn what_does_not_play_is_known_beforehand() {
    let control = |controller| MidiMessage::Control {
        channel: 0,
        controller,
        value: 1,
    };
    for controller in 0..128 {
        let expected = controller == 64 || controller >= 120;
        assert_eq!(plays(control(controller)), expected, "{controller}");
    }
}

fn message() -> impl Strategy<Value = MidiMessage> {
    // 2 つの入力と 2 つのチャンネルで、鍵の数の上限を超える。
    let key = 40u8..52;
    prop_oneof![
        5 => (0u8..2, key.clone(), 1u8..128).prop_map(|(channel, key, velocity)| {
            MidiMessage::NoteOn { channel, key, velocity }
        }),
        4 => (0u8..2, key).prop_map(|(channel, key)| MidiMessage::NoteOff { channel, key }),
        2 => (0u8..2, any::<bool>()).prop_map(|(channel, down)| MidiMessage::Control {
            channel,
            controller: 64,
            value: if down { 127 } else { 0 },
        }),
        1 => (0u8..2, prop::sample::select(vec![1u8, 7, 120, 121, 123, 127])).prop_map(
            |(channel, controller)| MidiMessage::Control { channel, controller, value: 0 }
        ),
        1 => (0u8..2, -8192i16..8192).prop_map(|(channel, value)| MidiMessage::Bend { channel, value }),
    ]
}

fn deed() -> impl Strategy<Value = LiveDeed> {
    let source = (1u32..3).prop_map(LiveSource);
    prop_oneof![
        20 => (source.clone(), message()).prop_map(|(source, message)| from(source, message)),
        1 => source.prop_map(LiveDeed::Release),
        1 => Just(LiveDeed::ReleaseAll),
    ]
}

/// 押さえている鍵の、別の書き方: 弾いた順に並んだ鍵と、指で押さえているか。
#[derive(Default)]
struct Model {
    keys: Vec<((u32, u8, u8), bool)>,
    pedals: BTreeMap<u8, u32>,
}

impl Model {
    fn settle(&mut self) {
        let pedals = &self.pedals;
        self.keys
            .retain(|((_, channel, _), down)| *down || pedals.contains_key(channel));
    }

    fn press(&mut self, pressed: (u32, u8, u8)) {
        self.keys.retain(|(key, _)| *key != pressed);
        if self.keys.len() == KEYS {
            // 譲るのは、ペダルだけで伸びている、いちばん古い鍵。なければ、いちばん古い鍵。
            let hanging = self.keys.iter().position(|(_, down)| !down);
            self.keys.remove(hanging.unwrap_or(0));
        }
        self.keys.push((pressed, true));
    }

    fn apply(&mut self, deed: LiveDeed) {
        match deed {
            LiveDeed::ReleaseAll => *self = Self::default(),
            LiveDeed::Pad { .. } => panic!("使わない"),
            LiveDeed::Release(gone) => {
                self.keys.retain(|((source, ..), _)| *source != gone.0);
                self.pedals.retain(|_, source| *source != gone.0);
            }
            LiveDeed::Message { source, message } => match message {
                MidiMessage::NoteOn { channel, key, .. } => {
                    self.press((source.0, channel, key));
                }
                MidiMessage::NoteOff { channel, key } => {
                    for (own, down) in &mut self.keys {
                        *down &= *own != (source.0, channel, key);
                    }
                }
                MidiMessage::Control {
                    channel,
                    controller,
                    value,
                } => match controller {
                    64 if value >= 64 => {
                        self.pedals.insert(channel, source.0);
                    }
                    64 | 121 => {
                        self.pedals.remove(&channel);
                    }
                    120 => self.keys.retain(|((_, own, _), _)| *own != channel),
                    123.. => {
                        for ((_, own, _), down) in &mut self.keys {
                            *down &= *own != channel;
                        }
                    }
                    _ => {}
                },
                MidiMessage::Bend { .. } => {}
            },
        }
        self.settle();
    }
}

proptest! {
    #![proptest_config(aoto_cases::usual(300))]

    /// どんな順のイベントでも、押さえている鍵は手順どおりで、鳴っている発音は鍵の数と合い、すべての入力がなくなれば静かになる。
    /// 出力は、ブロックの切り方によらない。
    #[test]
    fn every_note_is_released_and_the_blocks_do_not_matter(
        steps in prop::collection::vec((0usize..400, deed()), 0..120),
        sizes in prop::collection::vec(1usize..700, 1..5),
    ) {
        let mut session = band(
            &[Instrument::Saw, Instrument::Hat, Instrument::Fm, Instrument::Wavetable, Instrument::Analog],
            5,
        );
        run(&mut session, &sway(3, OF_FM));
        run(&mut session, &sway(4, OF_WAVETABLE));
        run(&mut session, &sway(5, OF_ANALOG));
        let plan = plan(&session);
        let mut at = 0;
        let mut events = Vec::new();
        let mut model = Model::default();
        for (gap, deed) in steps {
            at += gap;
            events.push((at, deed));
            model.apply(deed);
        }
        let frames = at + 600;
        let mut engine = Engine::new(RATE);
        let whole = play(&mut engine, &plan, &events, &[frames], frames);
        prop_assert_eq!(engine.keys(), model.keys.len());
        // 押さえている鍵は、余韻が消えたあとも鳴っている (ハットは減りきることがあるので、ノコギリ波だけを数える下限)。
        prop_assert!(engine.census().sounding >= model.keys.len() as u64);
        let mut cut = Engine::new(RATE);
        prop_assert!(play(&mut cut, &plan.clone(), &events, &sizes, frames) == whole);
        let gone: Vec<_> = [PORT, OTHER].map(|port| (0, LiveDeed::Release(port))).into();
        let tail = play(&mut engine, &plan, &gone, &sizes, 2_000);
        prop_assert!(is_silent(&tail[2_000..]));
        prop_assert_eq!((engine.keys(), engine.census().sounding), (0, 0));
        // 数えも合う: 始まったものは、鳴り終わったか、その場で捨てられたか。
        let census = engine.census();
        prop_assert_eq!(census.started, census.finished + census.stolen + census.cut);
    }

    /// 弾いている途中で、どんな編集・別の文書・合わないレートの計画が来ても、入力がなくなれば、押さえた鍵も発音も残らない。
    #[test]
    fn no_plan_swap_leaves_a_note_hanging(
        steps in prop::collection::vec(
            (prop::collection::vec(deed(), 0..5), prop::option::of(edit()), 0u8..12, 1usize..600),
            1..14,
        ),
    ) {
        let mut session = band(&[Instrument::Saw, Instrument::Kick, Instrument::Hat], 3);
        let mut engine = Engine::new(RATE);
        let mut generation = Generation::FIRST;
        for (deeds, edit, turn, frames) in steps {
            if let Some(edit) = edit {
                let _ = session.dispatch(&edit);
            }
            if turn == 0 {
                generation = generation.next();
            }
            let rate = if turn == 1 { 44_100 } else { RATE };
            let events: Vec<_> = deeds.into_iter().map(|deed| (frames / 2, deed)).collect();
            let plan = plan_in(generation, &session, rate);
            play(&mut engine, &plan, &events, &[frames], frames);
        }
        let plan = plan_in(generation, &session, RATE);
        play(&mut engine, &plan, &[(0, LiveDeed::ReleaseAll)], &[512], 4_096);
        prop_assert_eq!((engine.keys(), engine.census().sounding), (0, 0));
    }
}

/// アームしただけで何も弾かなければ、曲の音は 1 ビットも変わらない。弾いても、クリップの発音は横取りされない。
#[test]
fn arming_alone_changes_nothing_and_playing_never_steals_from_the_clips() {
    let mut session = Session::demo();
    run(&mut session, &[Command::SceneLaunch { scene: 3.into() }]);
    let before = fresh(&session, &[], 48_000);
    let tracks = session.project().tracks.len();
    let mut armed = session.clone();
    for track in 1..=tracks {
        let _ = armed.dispatch(&arm(track, true));
    }
    assert_same(&fresh(&armed, &[], 48_000), &before);
    let mut engine = Engine::new(RATE);
    let events: Vec<_> = (0..KEYS)
        .map(|n| (n * 100, on(30 + u8::try_from(n).expect("small"))))
        .collect();
    play(&mut engine, &plan(&armed), &events, &[512], 48_000);
    let mut plain = Engine::new(RATE);
    play(&mut plain, &plan(&session), &[], &[512], 48_000);
    let held = |engine: &Engine| engine.held().collect::<Vec<_>>();
    assert_eq!(held(&engine), held(&plain));
    assert_eq!(engine.census().stolen, plain.census().stolen);
}

/// トラックが上限いっぱいでも、すべてで鳴り、すべてで離れる。
#[test]
fn a_full_project_plays_and_releases_on_every_track() {
    let session = band(&[Instrument::Saw; MAX_TRACKS], MAX_TRACKS);
    let mut engine = Engine::new(RATE);
    play(&mut engine, &plan(&session), &[(0, on(50))], &[512], 512);
    assert_eq!(engine.census().sounding, MAX_TRACKS as u64);
    play(&mut engine, &plan(&session), &[(0, off(50))], &[512], 1_024);
    assert_eq!(engine.census().sounding, 0);
}

/// 弾いている音の途中でクリップを起動すると、デバイスの時計は頭に戻る。それでも、弾いている音は飛ばない: コーラスは前の読みどころから
/// つなぎ、クラッシャーは早めに取り込むだけで、起動しないときの段より大きくならない。
#[test]
fn launching_a_clip_under_a_held_key_does_not_make_its_sound_jump() {
    let sets = [
        vec![
            (ParamId::ChorusMix, 1.0),
            (ParamId::ChorusDepthMs, 10.0),
            (ParamId::ChorusVoices, 1.0),
        ],
        vec![(ParamId::CrushRateHz, 1_100.0)],
    ];
    for values in sets {
        let mut session = band(&[Instrument::Saw], 1);
        let first = values[0].0;
        // 鋸波の段で、測る段が隠れないように、なめらかにしてから通す。
        let commands = [
            Command::tune(1, ParamId::Filter, Filter::Lowpass),
            Command::tune(1, ParamId::CutoffHz, 200.0),
            Command::DeviceInsert {
                track: 1.into(),
                position: 6,
                kind: first.descriptor().device,
                chain: None,
            },
            Command::SceneAdd {
                name: "x".to_owned(),
            },
            Command::ClipSet {
                track: 1.into(),
                scene: 1.into(),
                name: "x".to_owned(),
            },
        ];
        run(&mut session, &commands);
        for (param, value) in values {
            let command = Command::DeviceSetParam {
                track: 1.into(),
                device: 6.into(),
                param,
                value: value.into(),
            };
            run(&mut session, &[command]);
        }
        // 加工しない音の、`frames` フレームのあいだの、いちばん大きな差。コーラスは、読みどころの速さ (1.63 倍まで) のぶんと、
        // つなぐぶん。クラッシャーの段は、取り込みの間隔 (44 フレームまで) に動くぶん。
        let (frames, most) = if first == ParamId::ChorusMix {
            (1, 2.0)
        } else {
            (44, 1.0)
        };
        let steepest = |sound: &[f32], frames: usize| {
            let pairs = sound.iter().zip(&sound[2 * frames..]);
            pairs.map(|(a, b)| (a - b).abs()).fold(0.0, f32::max)
        };
        let mut plain = session.clone();
        let bypass = Command::DeviceSetBypass {
            track: 1.into(),
            device: 6.into(),
            bypassed: true,
        };
        run(&mut plain, &[bypass]);
        let plain = fresh(&plain, &[(0, on(57))], 20_000);
        let own = steepest(&plain[16_000..], frames);
        let mut launched = session.clone();
        run(&mut launched, &[Command::SceneLaunch { scene: 1.into() }]);
        let mut changed = 0;
        for before in (9_000..15_000).step_by(377) {
            let sound = |then: &Session| {
                let mut engine = Engine::new(RATE);
                let mut out = play(&mut engine, &plan(&session), &[(0, on(57))], &[512], before);
                out.extend(play(&mut engine, &plan(then), &[], &[512], 4_000));
                out.split_off((before - 1) * 2)
            };
            let (held, moved) = (sound(&session), sound(&launched));
            changed += usize::from(held != moved);
            let step = steepest(&moved, 1);
            assert!(step <= own * most, "{first} {before}: {step} / {own}");
        }
        assert!(changed > 0, "{first}: 時計が戻っていません");
    }
}
