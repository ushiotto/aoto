//! クリップのエンベロープ: 通る値と通らない値、点の編集、先と一緒に消えて戻ること、クリップを移したときに置いてくること。

#![cfg(test)]

use aoto_core::strategies;
use aoto_core::{
    driven_values, Automated, Automation, Command, CommandError, DeviceKind, Envelope,
    EnvelopeError, EnvelopePoint, EnvelopeTargetRef, Host, LineTarget, MixParam, ParamId,
    ParamValue, PointShape, Ref, Session, MAX_CLIP_BEATS, MAX_ENVELOPES_PER_CLIP,
    MAX_ENVELOPE_POINTS,
};
use proptest::prelude::*;

fn target(text: &str) -> EnvelopeTargetRef {
    text.parse().unwrap()
}

fn points(text: &str) -> Vec<EnvelopePoint> {
    text.split_whitespace()
        .map(|own| own.parse().unwrap())
        .collect()
}

/// トラック 1 (音源、歪み、フィルター、空間) に、クリップ 1 つ。
fn session() -> Session {
    let mut session = Session::default();
    let steps = [
        Command::TrackAdd { name: "a".into() },
        Command::SceneAdd { name: "s".into() },
        Command::ReturnAdd { name: "r".into() },
        Command::ClipSet {
            track: 1.into(),
            scene: 1.into(),
            name: "c".into(),
        },
    ];
    for step in &steps {
        session.dispatch(step).unwrap();
    }
    session
}

fn set(to: &str, at: &str) -> Command {
    Command::EnvelopeSet {
        track: 1.into(),
        scene: 1.into(),
        target: target(to).into(),
        points: points(at),
    }
}

fn envelopes(session: &Session) -> &[Envelope] {
    &session.project().tracks[0].clips[0]
        .as_ref()
        .unwrap()
        .envelopes
}

/// 最初のエンベロープの点。
fn written(session: &Session) -> String {
    let words = envelopes(session)[0].points.iter().map(|own| {
        let shape = if matches!(own.shape, PointShape::Hold) {
            ":hold"
        } else {
            ""
        };
        format!("{}:{}{shape}", own.beat, own.value)
    });
    words.collect::<Vec<_>>().join(" ")
}

fn refused(session: &mut Session, command: &Command) -> EnvelopeError {
    let before = session.project().clone();
    let error = session.dispatch(command).unwrap_err();
    assert_eq!(*session.project(), before);
    match error {
        CommandError::Envelope(error) => error,
        other => panic!("{other}"),
    }
}

#[test]
fn every_parameter_says_whether_it_moves_in_time() {
    let of = |param: ParamId| param.descriptor().automation;
    // 音源の値で動くのは、鳴っているノートの音も変えるものだけ。
    let sounding = [
        "fm_ratio",
        "fm_fine",
        "fm_index",
        "wt_position",
        "wt_warp",
        "an_width",
        "an_cutoff_hz",
        "an_resonance",
    ];
    for param in ParamId::all() {
        if sounding.contains(&param.name()) {
            assert_eq!(of(param), Automation::Linear, "{param}");
        } else if matches!(param.device(), DeviceKind::Instrument)
            || param.name().starts_with("arp_")
        {
            assert_eq!(of(param), Automation::Never, "{param}");
        }
    }
    let find = |name: &str| ParamId::all().find(|param| param.name() == name).unwrap();
    for name in ["cutoff_hz", "drive_db", "comp_attack_ms", "lim_ceiling_db"] {
        assert_eq!(of(find(name)), Automation::Linear, "{name}");
    }
    for name in ["filter", "crush_bits", "delay_time_ms", "reverb_size"] {
        assert_eq!(of(find(name)), Automation::Hold, "{name}");
    }
}

#[test]
fn points_are_set_moved_and_removed_one_undo_step_each() {
    let mut s = session();
    let to = target("track_mix/pan");
    let (track, scene) = (1.into(), 1.into());
    s.dispatch(&set("track_mix/pan", "0:-1 2:1:hold 9:0"))
        .unwrap();
    assert_eq!(written(&s), "0:-1 2:1:hold 9:0");

    let point = "1:0.5".parse().unwrap();
    s.dispatch(&Command::EnvelopeSetPoint {
        track,
        scene,
        target: to.into(),
        point,
    })
    .unwrap();
    assert_eq!(written(&s), "0:-1 1:0.5 2:1:hold 9:0");
    let point = "1:0.25:hold".parse().unwrap();
    s.dispatch(&Command::EnvelopeSetPoint {
        track,
        scene,
        target: to.into(),
        point,
    })
    .unwrap();
    assert_eq!(written(&s), "0:-1 1:0.25:hold 2:1:hold 9:0");

    let moved = |point, beat, value: f32| Command::EnvelopeMovePoint {
        track,
        scene,
        target: to.into(),
        point,
        beat,
        value: ParamValue::Number(value),
    };
    // 隣を越えても、順は保たれる。
    s.dispatch(&moved(1, 3.0, -0.5)).unwrap();
    assert_eq!(written(&s), "1:0.25:hold 2:1:hold 3:-0.5 9:0");
    // 自分の拍のまま、値だけも変えられる。
    s.dispatch(&moved(3, 3.0, 0.75)).unwrap();
    assert_eq!(written(&s), "1:0.25:hold 2:1:hold 3:0.75 9:0");
    assert_eq!(
        refused(&mut s, &moved(1, 2.0, 0.0)),
        EnvelopeError::OutOfOrder {
            found: 2.0,
            after: 2.0
        }
    );
    for point in [0, 5] {
        assert_eq!(
            refused(&mut s, &moved(point, 5.0, 0.0)),
            EnvelopeError::NoSuchPoint { point, count: 4 }
        );
    }
    let remove = |point| Command::EnvelopeRemovePoint {
        track,
        scene,
        target: to.into(),
        point,
    };
    s.dispatch(&remove(2)).unwrap();
    assert_eq!(written(&s), "1:0.25:hold 3:0.75 9:0");
    s.dispatch(&remove(1)).unwrap();
    s.dispatch(&remove(1)).unwrap();
    assert_eq!(refused(&mut s, &remove(1)), EnvelopeError::NoPoints);
    s.dispatch(&Command::Undo).unwrap();
    assert_eq!(written(&s), "3:0.75 9:0");
    s.dispatch(&Command::EnvelopeClear {
        track,
        scene,
        target: to.into(),
    })
    .unwrap();
    assert_eq!(envelopes(&s), []);
    let clear = Command::EnvelopeClear {
        track,
        scene,
        target: to.into(),
    };
    assert!(matches!(
        refused(&mut s, &clear),
        EnvelopeError::NoEnvelope { .. }
    ));
    s.dispatch(&Command::Undo).unwrap();
    assert_eq!(written(&s), "3:0.75 9:0");
}

#[test]
fn values_and_times_are_checked_like_the_knobs() {
    let mut s = session();
    let cutoff = "device_param/4/cutoff_hz";
    for (to, at) in [
        ("track_mix/volume_db", "0:6.5"),
        ("track_mix/volume_db", "0:-71"),
        ("track_mix/pan", "0:lowpass"),
        (cutoff, "0:1"),
        (cutoff, "0:NaN"),
        ("device_param/4/filter", "0:3:hold"),
        // このデバイスのパラメータではない。
        ("device_param/3/cutoff_hz", "0:400"),
        // センドがない。
        ("send_level/2", "0:-6"),
    ] {
        let before = s.project().clone();
        assert!(s.dispatch(&set(to, at)).is_err(), "{to} {at}");
        assert_eq!(*s.project(), before);
    }
    let out = |found| EnvelopeError::OutOfTime {
        found,
        last: MAX_CLIP_BEATS,
    };
    assert_eq!(refused(&mut s, &set(cutoff, "-1:400")), out(-1.0));
    assert_eq!(refused(&mut s, &set(cutoff, "1024.5:400")), out(1024.5));
    let twice = EnvelopeError::OutOfOrder {
        found: 1.0,
        after: 1.0,
    };
    assert_eq!(refused(&mut s, &set(cutoff, "1:400 1:500")), twice);
    assert_eq!(refused(&mut s, &set(cutoff, "")), EnvelopeError::NoPoints);
    let instrument = refused(&mut s, &set("device_param/1/instrument", "0:kick:hold"));
    assert!(matches!(instrument, EnvelopeError::NotAutomatable { .. }));
    let line = refused(&mut s, &set("device_param/4/filter", "0:lowpass"));
    assert!(matches!(line, EnvelopeError::OnlyHolds { .. }));
    s.dispatch(&set(
        "device_param/4/filter",
        "0:lowpass:hold 1:highpass:hold",
    ))
    .unwrap();
    s.dispatch(&set(cutoff, "1024:400")).unwrap();
    assert!(refused_nan(&mut s));
}

fn refused_nan(s: &mut Session) -> bool {
    let mut at = points("0:0");
    at[0].beat = f64::NAN;
    let (track, scene) = (1.into(), 1.into());
    let target = target("track_mix/pan");
    s.dispatch(&Command::EnvelopeSet {
        track,
        scene,
        target: target.into(),
        points: at,
    })
    .is_err()
}

#[test]
fn a_line_never_starts_or_ends_at_off() {
    // 「オフ」のある値 (範囲の外)。
    let with_off = ParamId::all().find(|param| {
        param.descriptor().automation == Automation::Linear && param.is_off(ParamValue::Number(0.0))
    });
    let Some(param) = with_off else { return };
    let mut s = session();
    let kind = param.device();
    let track = Host::Track(1.into());
    if s.project().tracks[0]
        .devices
        .iter()
        .all(|own| own.kind() != kind)
    {
        s.dispatch(&Command::DeviceInsert {
            track,
            position: 2,
            kind,
            chain: None,
        })
        .unwrap();
    }
    let place = s.project().tracks[0]
        .devices
        .iter()
        .position(|own| own.kind() == kind);
    let to = format!("device_param/{}/{param}", place.unwrap() + 1);
    let aoto_core::Range::Number { max, .. } = param.descriptor().range else {
        panic!()
    };
    for at in [format!("0:0 1:{max}"), format!("0:{max} 1:0")] {
        assert_eq!(
            refused(&mut s, &set(&to, &at)),
            EnvelopeError::LineToOff { param }
        );
    }
    s.dispatch(&set(&to, &format!("0:0:hold 1:{max}:hold 2:0")))
        .unwrap();
}

#[test]
fn the_numbers_of_points_and_envelopes_are_limited() {
    let mut s = session();
    let (track, scene) = (1.into(), 1.into());
    let many = |count: usize| {
        let at = (0..count).map(|step| EnvelopePoint {
            beat: step as f64 / 8.0,
            value: ParamValue::Number(0.0),
            shape: PointShape::LINEAR,
        });
        let points = at.collect();
        Command::EnvelopeSet {
            track,
            scene,
            target: target("track_mix/pan").into(),
            points,
        }
    };
    s.dispatch(&many(MAX_ENVELOPE_POINTS)).unwrap();
    let found = MAX_ENVELOPE_POINTS + 1;
    assert_eq!(
        refused(&mut s, &many(found)),
        EnvelopeError::TooManyPoints { found }
    );

    let own = track;
    for kind in [DeviceKind::Eq, DeviceKind::Compressor, DeviceKind::Limiter] {
        s.dispatch(&Command::DeviceInsert {
            track: own,
            position: 2,
            kind,
            chain: None,
        })
        .unwrap();
    }
    let devices = s.project().tracks[0].devices.clone();
    let mut last = None;
    for (place, device) in (1..).zip(&devices) {
        for param in ParamId::all().filter(|own| own.device() == device.kind()) {
            if param.descriptor().automation == Automation::Never {
                continue;
            }
            let points = vec![EnvelopePoint {
                beat: 0.0,
                value: param.descriptor().default,
                shape: PointShape::Hold,
            }];
            let to = EnvelopeTargetRef::DeviceParam {
                device: Ref::Position(place),
                param,
            };
            let command = Command::EnvelopeSet {
                track,
                scene,
                target: to.into(),
                points,
            };
            if envelopes(&s).len() == MAX_ENVELOPES_PER_CLIP {
                last = Some(command);
                break;
            }
            s.dispatch(&command).unwrap();
        }
    }
    let found = MAX_ENVELOPES_PER_CLIP + 1;
    assert_eq!(
        refused(&mut s, &last.unwrap()),
        EnvelopeError::TooManyEnvelopes { found }
    );
    // もうあるものは、いっぱいでも書き換えられる。
    s.dispatch(&many(2)).unwrap();
}

/// 先が消えるとき、エンベロープも同じ 1 手で消え、Undo で同じ ID のまま戻る。
#[test]
fn envelopes_go_and_come_back_with_their_targets() {
    let mut s = session();
    let send = Command::SendSet {
        track: 1.into(),
        to: 2.into(),
        level_db: -6.0,
    };
    s.dispatch(&send).unwrap();
    s.dispatch(&set("device_param/4/cutoff_hz", "0:400 4:4000"))
        .unwrap();
    s.dispatch(&set("send_level/2", "0:-6 4:0")).unwrap();
    s.dispatch(&set("track_mix/pan", "0:-1 4:1")).unwrap();
    let full = s.project().clone();
    let ends = [
        (
            Command::DeviceRemove {
                track: Host::Track(1.into()),
                device: 4.into(),
            },
            2,
        ),
        (
            Command::SendRemove {
                track: 1.into(),
                to: 2.into(),
            },
            2,
        ),
        (Command::TrackRemove { track: 2.into() }, 2),
    ];
    for (end, left) in &ends {
        s.dispatch(end).unwrap();
        assert_eq!(envelopes(&s).len(), *left, "{end:?}");
        let gone = s.project().clone();
        s.dispatch(&Command::Undo).unwrap();
        assert_eq!(*s.project(), full);
        s.dispatch(&Command::Redo).unwrap();
        assert_eq!(*s.project(), gone);
        s.dispatch(&Command::Undo).unwrap();
    }
}

/// 別のトラックには、先のあるものだけを持っていき、置いてきたものを言う。
#[test]
fn a_clip_moved_to_another_track_leaves_what_has_no_target_there() {
    let mut s = session();
    s.dispatch(&Command::TrackAdd { name: "b".into() }).unwrap();
    let other = s
        .project()
        .tracks
        .iter()
        .position(|track| track.name == "b")
        .unwrap()
        + 1;
    let to_return = s
        .project()
        .tracks
        .iter()
        .position(|track| track.name == "r")
        .unwrap()
        + 1;
    for track in [1, other] {
        let to = to_return.into();
        s.dispatch(&Command::SendSet {
            track: track.into(),
            to,
            level_db: -6.0,
        })
        .unwrap();
    }
    s.dispatch(&set("device_param/4/cutoff_hz", "0:400 4:4000"))
        .unwrap();
    s.dispatch(&set(&format!("send_level/{to_return}"), "0:-6 4:0"))
        .unwrap();
    s.dispatch(&set("track_mix/pan", "0:-1 4:1")).unwrap();
    let before = s.project().clone();
    let source = before.tracks[0].clips[0].clone().unwrap();
    let (track, scene, to_track, to_scene) = (1.into(), 1.into(), other.into(), 1.into());
    for command in [
        Command::ClipMove {
            track,
            scene,
            to_track,
            to_scene,
        },
        Command::ClipCopy {
            track,
            scene,
            to_track,
            to_scene,
        },
    ] {
        s.dispatch(&command).unwrap();
        let arrived = s.project().tracks[other - 1].clips[0].clone().unwrap();
        let kept: Vec<LineTarget> = arrived.envelopes.iter().map(|own| own.target).collect();
        assert_eq!(kept.len(), 2);
        assert!(kept
            .iter()
            .all(|own| !matches!(own, LineTarget::DeviceParam { .. })));
        let dropped = &s.aftermath().dropped_envelopes;
        assert_eq!(dropped.len(), 1);
        assert_eq!(
            (dropped[0].clip, dropped[0].track),
            (source.id, before.tracks[0].id)
        );
        assert!(matches!(dropped[0].target, LineTarget::DeviceParam { .. }));
        s.dispatch(&Command::Undo).unwrap();
        assert_eq!(s.aftermath().dropped_envelopes, []);
        assert_eq!(*s.project(), before);
    }
    // 同じトラックの中の写しは、すべて持っていく。
    s.dispatch(&Command::SceneAdd { name: "t".into() }).unwrap();
    s.dispatch(&Command::ClipDuplicate { track, scene })
        .unwrap();
    assert_eq!(s.aftermath().dropped_envelopes, []);
    let copy = s.project().tracks[0].clips[1].clone().unwrap();
    assert_eq!(copy.envelopes, source.envelopes);
}

/// 短くしても点は残る。空にする (ノートを消す) のも、エンベロープには触らない。
#[test]
fn shortening_or_clearing_the_notes_keeps_every_point() {
    let mut s = session();
    s.dispatch(&set("track_mix/pan", "0:-1 4:1")).unwrap();
    let (track, scene) = (1.into(), 1.into());
    s.dispatch(&Command::ClipSetLength {
        track,
        scene,
        beats: 1.0,
    })
    .unwrap();
    s.dispatch(&Command::NotesClear { track, scene }).unwrap();
    assert_eq!(written(&s), "0:-1 4:1");
}

#[test]
fn turning_one_envelope_in_one_gesture_is_one_undo_step() {
    let mut s = session();
    s.dispatch(&set("track_mix/pan", "0:0 4:1")).unwrap();
    let before = s.project().clone();
    let turn = |value| Command::EnvelopeMovePoint {
        track: 1.into(),
        scene: 1.into(),
        target: target("track_mix/pan").into(),
        point: 1,
        beat: 0.0,
        value: ParamValue::Number(value),
    };
    for value in [0.1, 0.2, 0.3] {
        s.dispatch_with(&turn(value), None, Some("drag")).unwrap();
    }
    assert_eq!(written(&s), "0:0.3 4:1");
    s.dispatch(&Command::Undo).unwrap();
    assert_eq!(*s.project(), before);
}

#[test]
fn driven_values_name_the_stored_value_that_is_not_heard() {
    let mut s = session();
    s.dispatch(&set("track_mix/pan", "0:0 4:1")).unwrap();
    let param = MixParam::Pan;
    s.dispatch(&Command::TrackSetMix {
        track: 1.into(),
        param,
        value: -0.25,
    })
    .unwrap();
    let track = &s.project().tracks[0];
    let playing = (track.id, track.clips[0].as_ref().unwrap().id);
    let driven = driven_values(s.project(), [playing], |_| false, &[]);
    assert_eq!(driven.len(), 1);
    assert_eq!(driven[0].stored, ParamValue::Number(-0.25));
    assert_eq!(driven[0].target, Automated::TrackMix { param });
    assert_eq!(driven_values(s.project(), [], |_| false, &[]), []);
}

/// 短くして、どの点も隠れたエンベロープは、何も動かしていない。終わりちょうどの点も、鳴る範囲の外。長さを戻せば、また動かす。
#[test]
fn an_envelope_whose_points_are_all_hidden_drives_nothing() {
    let mut s = session();
    s.dispatch(&set("track_mix/pan", "0.75:1")).unwrap();
    for (beats, driven) in [(0.5, 0), (0.75, 0), (0.76, 1), (1.0, 1)] {
        let (track, scene) = (1.into(), 1.into());
        let length = Command::ClipSetLength {
            track,
            scene,
            beats,
        };
        s.dispatch(&length).unwrap();
        let track = &s.project().tracks[0];
        let playing = (track.id, track.clips[0].as_ref().unwrap().id);
        let found = driven_values(s.project(), [playing], |_| false, &[]);
        assert_eq!(found.len(), driven, "{beats}");
        assert_eq!(envelopes(&s).len(), 1);
    }
}

proptest! {
    #![proptest_config(aoto_cases::usual(400))]

    /// どう編集しても、エンベロープの先はトラックにあり、点は順に並ぶ (`Session` を JSON から読み直せる)。
    #[test]
    fn every_envelope_always_has_its_target(
        commands in prop::collection::vec(
            prop_oneof![
                3 => strategies::envelopes().boxed(),
                1 => strategies::routing().boxed(),
                1 => strategies::relocation().boxed(),
                1 => strategies::edit().boxed(),
                1 => Just(Command::Undo).boxed(),
                1 => Just(Command::Redo).boxed(),
            ],
            1..30,
        )
    ) {
        let mut session = Session::demo();
        for command in &commands {
            let _ = session.dispatch(command);
            for track in &session.project().tracks {
                for clip in track.clips.iter().flatten() {
                    for envelope in &clip.envelopes {
                        prop_assert!(track.line_value(envelope.target).is_some());
                        prop_assert!(envelope.points.windows(2).all(|two| two[0].beat < two[1].beat));
                    }
                }
            }
        }
        let text = serde_json::to_string(&session).unwrap();
        let again: Session = serde_json::from_str(&text).unwrap();
        prop_assert_eq!(again.project(), session.project());
    }
}
