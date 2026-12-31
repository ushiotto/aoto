//! 何をどの順でしても、書いた線と履歴が、単純な数え方 ([`super::expected`]) のとおりか。

use std::sync::OnceLock;

use super::expected::{constant, turned, After, Model, Part, BEATS, KNOBS};
use super::rig::*;

const HANDS: [&str; 3] = ["mouse", "midi", "key"];

#[derive(Debug, Clone)]
enum Step {
    /// ブロックの数と、何ブロックごとに見回るか。
    Play(u64, u64),
    /// 次の境目の、何ブロックか手前まで。何ブロックごとに報告を読むか。そこで触って、見ないで何ブロックか鳴らし、音が途切れる (ms)。
    /// 境目をちょうど読んだすぐあとに途切れるのは、でたらめに鳴らすだけでは、まず起きない (#330)。
    Turn {
        short: u64,
        looks: u64,
        value: i8,
        unseen: u64,
        stall: u64,
    },
    /// 音が途切れる (ms)。小さいものは、時計の進み方の違い。
    Stall(u64),
    /// 手、つまみ (2 なら両方)、掴んでいるか、動き (どれだけ前に、どの値か)。
    Touch(usize, usize, bool, Vec<(u64, i8)>),
    /// 合言葉のない、値だけの依頼。
    Set(usize, i8),
    /// 手と、どれだけ前に放したか、答えが失われて 2 度届くか。
    Release(usize, u64, bool),
    Launch(usize),
    StopTrack,
    Stop,
    Start,
    Seek(u8),
    Tempo(u8),
    SongLoop(bool),
    /// だれかが線を書き直した。
    Line(usize, usize, i8),
    /// 断られる依頼。
    Refused(u8),
    Rename,
    Undo,
    Redo,
    Disarm,
    New,
}

fn step() -> impl Strategy<Value = Step> {
    // ほとんどは、すぐ届く。たまに、次の起動が始まったあとに。
    let ago = || prop_oneof![6 => 0_u64..15, 1 => 15_u64..400, 1 => 400_u64..1_500];
    let moves = prop::collection::vec((ago(), -10_i8..=10), 1..5).prop_map(|mut own| {
        own.sort_by_key(|own| std::cmp::Reverse(own.0));
        own.dedup_by_key(|own| own.0);
        own
    });
    let looks = prop_oneof![3 => 1_u64..6, 1 => 6_u64..200];
    prop_oneof![
        10 => (1_u64..40, looks.clone()).prop_map(|(own, looks)| Step::Play(own, looks)),
        2 => (60_u64..120, looks.clone()).prop_map(|(own, looks)| Step::Play(own, looks)),
        4 => (0_u64..3, looks, -10_i8..=10, 0_u64..3, prop_oneof![Just(0_u64), 60_u64..400])
            .prop_map(|(short, looks, value, unseen, stall)| Step::Turn { short, looks, value, unseen, stall }),
        1 => prop_oneof![1_u64..5, 60_u64..400].prop_map(Step::Stall),
        14 => (0_usize..3, 0_usize..3, any::<bool>(), moves)
            .prop_map(|(hand, knob, held, moves)| Step::Touch(hand, knob, held, moves)),
        2 => (0_usize..2, -10_i8..=10).prop_map(|(knob, value)| Step::Set(knob, value)),
        4 => (0_usize..3, ago(), any::<bool>())
            .prop_map(|(hand, ago, twice)| Step::Release(hand, ago, twice)),
        3 => (1_usize..=2).prop_map(Step::Launch),
        1 => Just(Step::StopTrack),
        1 => Just(Step::Stop),
        1 => Just(Step::Start),
        1 => (0_u8..8).prop_map(Step::Seek),
        1 => (0_u8..3).prop_map(Step::Tempo),
        1 => any::<bool>().prop_map(Step::SongLoop),
        2 => (0_usize..2, 0_usize..2, -10_i8..=10)
            .prop_map(|(scene, knob, value)| Step::Line(scene, knob, value)),
        3 => (0_u8..8).prop_map(Step::Refused),
        1 => Just(Step::Rename),
        2 => Just(Step::Undo),
        2 => Just(Step::Redo),
        1 => Just(Step::Disarm),
        1 => Just(Step::New),
    ]
}

/// はじめの様子。
#[derive(Debug, Clone, Copy)]
struct Stage {
    /// 起動と停止が、境界を待つか。
    waits: bool,
    /// シーン 1 のクリップが、2 周でシーン 2 へ移るか。
    follows: bool,
    /// シーン 1 のクリップに、線があと 1 つしか入らないか。
    crowded: bool,
}

fn stage() -> impl Strategy<Value = Stage> {
    (
        any::<bool>(),
        prop::bool::weighted(0.3),
        prop::bool::weighted(0.2),
    )
        .prop_map(|(waits, follows, crowded)| Stage {
            waits,
            follows,
            crowded,
        })
}

/// 用意は、1 度だけ。
fn prepared(crowded: bool) -> Session {
    static READY: [OnceLock<Session>; 2] = [OnceLock::new(), OnceLock::new()];
    let own = READY[usize::from(crowded)].get_or_init(|| {
        let mut rig = Rig::new(BEATS);
        if crowded {
            rig.fill_envelopes(1);
        }
        rig.app.document().session().clone()
    });
    own.clone()
}

fn value_of(knob: usize, value: i8) -> f32 {
    #[expect(clippy::cast_possible_truncation, reason = "小さい数")]
    let value = (f64::from(value) * KNOBS[knob].2) as f32;
    value
}

/// 断られる依頼。
fn refused(kind: u8, now: u64, taken: &std::path::Path) -> Request {
    let elsewhere = Expected {
        document: Some(aoto_ipc::DocumentId::named(b"another")),
        revision: None,
    };
    let ask = |command, expected| Request::Dispatch {
        command,
        expected,
        gesture: None,
    };
    match kind {
        0 => ask(Command::TempoSet { bpm: -1.0 }, Expected::NOTHING),
        1 => ask(Command::Undo, elsewhere),
        2 => Request::Batch {
            commands: vec![Command::TempoSet { bpm: 90.0 }, Command::Undo],
            expected: Expected::NOTHING,
            gesture: Some("mouse".into()),
        },
        3 => Request::Touch {
            gesture: "another".into(),
            grip: HandGrip::Held,
            commands: vec![turn(MixParam::VolumeDb, 0.3), turn(MixParam::Pan, 9.0)],
            moves: Vec::new(),
            expected: Expected::NOTHING,
        },
        // 同じつまみが 2 度。
        4 => Request::Touch {
            gesture: "another".into(),
            grip: HandGrip::Held,
            commands: vec![turn(MixParam::Pan, 0.3), turn(MixParam::Pan, 0.1)],
            moves: vec![HandMove {
                command: 1,
                at: now,
                value: 0.2.into(),
            }],
            expected: Expected::NOTHING,
        },
        // つまみではないもの。
        5 => Request::Touch {
            gesture: "another".into(),
            grip: HandGrip::Loose,
            commands: vec![Command::TempoSet { bpm: 90.0 }, turn(MixParam::Pan, 0.1)],
            moves: Vec::new(),
            expected: Expected::NOTHING,
        },
        6 => Request::Save {
            path: None,
            overwrite: None,
            expected: Expected::NOTHING,
        },
        _ => Request::Save {
            path: Some(taken.to_owned()),
            overwrite: None,
            expected: Expected::NOTHING,
        },
    }
}

fn begun(stage: Stage) -> Rig {
    let mut rig = Rig::of(prepared(stage.crowded));
    if stage.follows {
        rig.run(Command::ClipSetFollow {
            track: 1.into(),
            scene: 1.into(),
            count: 2,
            unit: aoto_core::FollowUnit::Loops,
            a: aoto_core::FollowDeed::Next,
            chance_a: 100,
            b: aoto_core::FollowDeed::Nothing,
            chance_b: 0,
        });
    }
    rig.run(Command::EnvelopeArm { armed: true });
    rig.run(Command::ClipLaunch {
        track: 1.into(),
        scene: 1.into(),
    });
    rig.play(20);
    if !stage.waits {
        // 起動も停止も、頼んだすぐあとのブロックから。
        rig.run(Command::LaunchSetQuantize {
            quantize: aoto_core::LaunchQuantize::None,
        });
    }
    rig.app.tend_writing();
    rig
}

/// 手の動き。`times` は、時刻と値。
fn touch(
    rig: &mut Rig,
    model: &mut Model,
    (hand, knobs, held): (Option<usize>, &[usize], bool),
    times: &[(u64, i8)],
) -> Result<(), TestCaseError> {
    let end = times.last().expect("a move").1;
    let since = model.latest();
    let olds: Vec<f64> = knobs
        .iter()
        .map(|knob| f64::from(rig.project().tracks[0].strip.get(KNOBS[*knob].0)))
        .collect();
    let command = |knob: usize| turn(KNOBS[knob].0, value_of(knob, end));
    let request = match hand {
        None => dispatch(command(knobs[0])),
        Some(hand) => Request::Touch {
            gesture: HANDS[hand].into(),
            grip: if held {
                HandGrip::Held
            } else {
                HandGrip::Loose
            },
            commands: knobs.iter().map(|knob| command(*knob)).collect(),
            moves: knobs
                .iter()
                .enumerate()
                .flat_map(|(index, knob)| {
                    times.iter().map(move |(at, value)| HandMove {
                        command: index + 1,
                        at: *at,
                        value: value_of(*knob, *value).into(),
                    })
                })
                .collect(),
            expected: Expected::NOTHING,
        },
    };
    let moments: Vec<u64> = times.iter().map(|own| own.0).collect();
    model.before_touch(rig, hand, knobs, &moments);
    let since = since.max(model.latest());
    let values = knobs.iter();
    model.edit(
        values.map(|knob| (Part::Value(*knob), turned(value_of(*knob, end)))),
        hand,
    );
    rig.app.execute(&request).expect("touch");
    let mut dropped = Vec::new();
    for (knob, old) in knobs.iter().zip(olds) {
        let moves: Vec<(u64, f64)> = times
            .iter()
            .map(|(at, value)| (*at, f64::from(value_of(*knob, *value))))
            .collect();
        dropped.push(model.touch(rig, (hand, *knob), held, (old, since), &moves));
    }
    model.after_touch(rig);
    for (knob, dropped) in knobs.iter().zip(dropped) {
        let told = rig.refusals();
        let told = told.iter().any(|own| own.1 == Some(KNOBS[*knob].1));
        prop_assert_eq!(dropped, told, "{:?} {:?}", times, rig.refusals());
    }
    Ok(())
}

fn play(rig: &mut Rig, model: &mut Model, blocks: u64, looks: u64) -> Result<(), TestCaseError> {
    for block in 1..=blocks {
        rig.block();
        if block % looks == 0 {
            model.look(rig);
            rig.app.tend_writing();
            model.check(rig)?;
        }
    }
    Ok(())
}

/// 音が `ms` だけ途切れる。
fn stall(rig: &mut Rig, model: &mut Model, ms: u64) {
    if ms > 0 && model.may_stall(ms) {
        rig.deck.0.lock().expect("stage").stalled += ms;
        model.stall(ms);
    }
}

/// 次に、起動や移動の起きうる境目 (4 拍ごと: 小節の頭で、シーン 1 のクリップの 2 周) まで、何ブロックか。
fn to_turn(rig: &Rig) -> u64 {
    const EVERY: f64 = 4.0;
    let Some(own) = rig.sounded() else {
        return 0;
    };
    let left = EVERY - own.elapsed.rem_euclid(EVERY);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "正で、数百まで"
    )]
    let blocks = (left / (own.pace * f64::from(10_u8)) + 1e-6) as u64;
    blocks
}

/// つまみを動かさないコマンドと、変わるもの。
fn plain(step: &Step, now: u64) -> Option<(Command, Option<Part>)> {
    let own = match step {
        Step::Launch(scene) => (
            Command::ClipLaunch {
                track: 1.into(),
                scene: (*scene).into(),
            },
            None,
        ),
        Step::StopTrack => (Command::TrackStop { track: 1.into() }, None),
        Step::Stop => (Command::TransportStop, None),
        Step::Start => (Command::TransportStart, None),
        Step::Seek(beat) => (
            Command::TransportSeek {
                position: aoto_core::SongPosition::Beats((*beat).into()),
            },
            None,
        ),
        Step::Tempo(own) => (
            Command::TempoSet {
                bpm: 100.0 + 20.0 * f64::from(*own),
            },
            Some(Part::Tempo),
        ),
        Step::SongLoop(enabled) => (
            Command::LoopSetEnabled { enabled: *enabled },
            Some(Part::Loop),
        ),
        Step::Rename => (
            Command::TrackRename {
                track: 1.into(),
                name: format!("{now}"),
            },
            Some(Part::Name),
        ),
        Step::Disarm => (Command::EnvelopeArm { armed: false }, None),
        _ => return None,
    };
    Some(own)
}

#[expect(
    clippy::too_many_lines,
    reason = "1 つの台本を最後まで進める、続きの手順"
)]
fn run(steps: Vec<Step>, stage: Stage, taken: &std::path::Path) -> Result<(), TestCaseError> {
    let mut rig = begun(stage);
    let mut model = Model::of(&rig, [if stage.crowded { 1 } else { 2 }, 2]);
    for step in steps {
        let now = rig.now();
        if let Step::Play(blocks, looks) = step {
            play(&mut rig, &mut model, blocks, looks)?;
            continue;
        }
        if let Step::Stall(ms) = step {
            stall(&mut rig, &mut model, ms);
            continue;
        }
        if let Step::Turn {
            short,
            looks,
            value,
            unseen,
            stall: ms,
        } = step
        {
            let blocks = to_turn(&rig).saturating_sub(short);
            play(&mut rig, &mut model, blocks, looks)?;
            rig.app.tend_writing();
            model.look(&rig);
            model.check(&rig)?;
            let now = rig.now();
            if !model.is_unclear(&rig, now) {
                touch(&mut rig, &mut model, (Some(0), &[0], true), &[(now, value)])?;
            }
            (0..unseen).for_each(|_| rig.block());
            stall(&mut rig, &mut model, ms);
            continue;
        }
        // どの依頼も、先に、いま何が鳴っているかを読む。
        rig.app.tend_writing();
        model.look(&rig);
        model.check(&rig)?;
        match step.clone() {
            Step::Touch(hand, knob, held, moves) => {
                let knobs: &[usize] = [&[0], &[1], &[0, 1][..]][knob];
                let times = moves.into_iter().map(|(ago, value)| (now - ago, value));
                let times = times.filter(|(at, _)| !model.is_unclear(&rig, *at));
                let times: Vec<(u64, i8)> = times.collect();
                if !times.is_empty() {
                    touch(&mut rig, &mut model, (Some(hand), knobs, held), &times)?;
                }
            }
            Step::Set(knob, value) => {
                if !model.is_unclear(&rig, now) {
                    touch(
                        &mut rig,
                        &mut model,
                        (None, &[knob], false),
                        &[(now, value)],
                    )?;
                }
            }
            Step::Release(hand, ago, twice) => {
                let at = now - ago;
                if !model.is_unclear(&rig, at) {
                    let grip = HandGrip::Released { at };
                    model.release(&rig, hand, at);
                    for _ in 0..=usize::from(twice) {
                        rig.hand(HANDS[hand], grip, MixParam::Pan, &[]);
                        model.check(&rig)?;
                    }
                }
            }
            Step::Refused(kind) => {
                let session = rig.app.document().session().clone();
                let request = refused(kind, now, taken);
                // 保存は、書き始めてから断られたら、触っているものを、そこまでで書いて終わらせる (#523)。
                let began = matches!(request, Request::Save { path: Some(_), .. });
                if began {
                    model.begin_save(&rig);
                }
                prop_assert!(rig.app.execute(&request).is_err(), "{kind}");
                if !began {
                    prop_assert_eq!(rig.app.document().session(), &session);
                }
            }
            Step::New => {
                let new = Request::New {
                    expected: Expected::NOTHING,
                };
                rig.app.execute(&new).expect("new");
                rig.play(100);
                prop_assert_eq!(rig.app.playhead().playhead.writing, None);
                prop_assert!(!rig.app.dirty());
                return Ok(());
            }
            Step::Line(scene, knob, value) => {
                let param = KNOBS[knob].0;
                let value = value_of(knob, value);
                let request = Command::EnvelopeSet {
                    track: 1.into(),
                    scene: (scene + 1).into(),
                    target: EnvelopeTarget::TrackMix { param },
                    points: vec![format!("0:{value}:hold").parse().expect("point")],
                };
                if model.has_room(scene, knob) {
                    rig.run(request);
                    let line = Part::Line(scene, knob);
                    model.edit([(line, constant(value.into()))], None);
                } else {
                    prop_assert!(rig.attempt(request).is_err());
                }
            }
            Step::Undo | Step::Redo => {
                let undoes = matches!(step, Step::Undo);
                let mut after = model.clone();
                after.end_all(&rig);
                if undoes && !(model.can_undo() || after.can_undo()) {
                    // 用意の段まで戻ってしまう。
                    continue;
                }
                let (there, back) = if undoes {
                    (Command::Undo, Command::Redo)
                } else {
                    (Command::Redo, Command::Undo)
                };
                // 手を終えて書いた線が、もとと同じなら、段はできない。同じかどうかは、1 度戻して、終えたところを見るまで分からない。
                let foreseen = if undoes { true } else { after.clone().redo() };
                let passes = rig.attempt(there.clone()).is_ok();
                prop_assert!(passes || !foreseen);
                if !passes {
                    continue;
                }
                let gone = rig.project();
                rig.run(back);
                after.check(&rig)?;
                let stays = undoes && !after.can_undo();
                if !stays {
                    let known = if undoes { after.undo() } else { after.redo() };
                    prop_assert!(known);
                    rig.run(there);
                    prop_assert_eq!(rig.project(), gone);
                }
                model = after;
            }
            _ => {
                let Some((command, part)) = plain(&step, now) else {
                    continue;
                };
                if !matches!(step, Step::Launch(_) | Step::StopTrack) {
                    model.end_all(&rig);
                }
                if let Some(part) = part {
                    model.edit([(part, After::default())], None);
                }
                rig.run(command);
                model.check(&rig)?;
                if matches!(step, Step::Seek(_) | Step::Start | Step::Stop) {
                    model.begin(&rig, false);
                }
                if matches!(step, Step::Disarm) {
                    (0..3).for_each(|_| rig.block());
                    rig.run(Command::EnvelopeArm { armed: true });
                    model.begin(&rig, true);
                }
                // 頼んだことが当たるまで。
                play(&mut rig, &mut model, 1, 1)?;
            }
        }
        model.check(&rig)?;
    }
    rig.run(Command::EnvelopeArm { armed: false });
    model.look(&rig);
    model.end_all(&rig);
    model.check(&rig)?;
    model.check_history(&mut rig)
}

/// 同じ線を 2 度書く、1 つの依頼。2 度めは段にならない (#499)。
#[test]
fn a_line_written_unseen_and_the_same_is_no_step() {
    let steps = vec![
        Step::Turn {
            short: 0,
            looks: 1,
            value: -6,
            unseen: 0,
            stall: 0,
        },
        Step::Set(0, -6),
        Step::Touch(0, 0, false, vec![(810, 0), (0, 0)]),
    ];
    let stage = Stage {
        waits: false,
        follows: false,
        crowded: false,
    };
    let taken = scratch("model-unseen");
    std::fs::write(&taken, "somebody's").expect("write");
    run(steps, stage, &taken).expect("as expected");
}

proptest! {
    #![proptest_config(aoto_cases::usual(64))]

    /// 何をどの順でしても、線は、触っていたところが鳴っていたとおりで、ほかは前のまま。履歴は、どの段でも、そのときの状態に戻る。
    #[test]
    fn whatever_happens_the_line_is_what_was_heard(
        steps in prop::collection::vec(step(), 1..40),
        stage in stage(),
    ) {
        let taken = scratch("model");
        std::fs::write(&taken, "somebody's").expect("write");
        run(steps, stage, &taken)?;
    }
}
