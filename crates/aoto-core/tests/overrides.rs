//! 手で上書きしたエンベロープ: いつ始まり、いつ終わり、何を変えないか。

#![cfg(test)]

use std::collections::BTreeMap;

use aoto_core::{
    driven_values, ActiveReport, Automated, Beats, ClipOrigin, Command, DeviceKind,
    EnvelopeTargetRef, Host, HostRef, LaneReport, LaunchAction, LaunchQuantize, LaunchReport,
    LineHome, MacroRef, MixParam, Override, ParamId, ParamValue, Ref, ResumeScope, Session,
    SongPosition, TrackId,
};
use proptest::prelude::*;

const VOLUME: &str = "track_mix/volume_db";
const PAN: &str = "track_mix/pan";
const CUTOFF: &str = "device_param/4/cutoff_hz";
const SEND: &str = "send_level/3";
const TARGETS: [&str; 4] = [VOLUME, PAN, CUTOFF, SEND];

fn target(text: &str) -> EnvelopeTargetRef {
    text.parse().expect("target")
}

fn run(session: &mut Session, command: &Command) {
    let done = session.dispatch(command);
    done.unwrap_or_else(|error| panic!("{command:?}: {error}"));
}

/// トラック 2 つ (1 からリターン 3 へのセンドつき) に、クリップを 2 つずつ。
fn session() -> Session {
    let mut s = Session::default();
    let mut steps = vec![
        Command::TrackAdd { name: "a".into() },
        Command::TrackAdd { name: "b".into() },
        Command::ReturnAdd { name: "r".into() },
        Command::SendSet {
            track: 1.into(),
            to: 3.into(),
            level_db: -6.0,
        },
        Command::SceneAdd { name: "1".into() },
        Command::SceneAdd { name: "2".into() },
    ];
    for (track, scene) in [(1usize, 1usize), (1, 2), (2, 1), (2, 2)] {
        steps.push(Command::ClipSet {
            track: track.into(),
            scene: scene.into(),
            name: "c".into(),
        });
    }
    for step in &steps {
        run(&mut s, step);
    }
    s
}

fn draw(track: usize, scene: usize, to: &str) -> Command {
    Command::EnvelopeSet {
        track: track.into(),
        scene: scene.into(),
        target: target(to).into(),
        points: match to {
            CUTOFF => vec!["0:100".parse().expect("point")],
            _ => vec!["0:0.5".parse().expect("point")],
        },
    }
}

fn turn(track: usize, to: &str, value: f32) -> Command {
    let track = track.into();
    match target(to) {
        EnvelopeTargetRef::DeviceParam { device, param } => Command::DeviceSetParam {
            track: Host::Track(track),
            device: device.into(),
            param,
            value: ParamValue::Number(value.abs() * 100.0 + 50.0),
        },
        EnvelopeTargetRef::TrackMix { param } => Command::TrackSetMix {
            track,
            param,
            value,
        },
        EnvelopeTargetRef::SendLevel { to } => Command::SendSet {
            track,
            to,
            level_db: value,
        },
    }
}

fn launch(track: usize, scene: usize) -> Command {
    Command::ClipLaunch {
        track: track.into(),
        scene: scene.into(),
    }
}

/// 1 つなら `(トラック, 先)`、トラックなら `(トラック, None)`。
fn resume(of: Option<(usize, Option<&str>)>) -> Command {
    let scope = match of {
        None => ResumeScope::All,
        Some((track, None)) => ResumeScope::Track {
            track: track.into(),
        },
        Some((track, Some(to))) => ResumeScope::Value {
            track: track.into(),
            target: target(to).into(),
        },
    };
    Command::EnvelopeResume { scope }
}

/// エンジンが、いまある依頼をすべて当てた報告。
fn caught_up(s: &Session) -> LaunchReport {
    // 1 度も頼まれていないトラックは、報告に出ない: 曲を鳴らしている。
    let tracks = s.project().tracks.iter();
    let lanes = tracks.filter_map(|track| {
        let last = s.runtime().requests_of(track.id).last()?;
        let mut playing = s.runtime().playing().into_iter();
        let active = playing.find(|own| own.track == track.id);
        Some(LaneReport {
            track: track.id,
            active: active.map(|own| ActiveReport {
                launch: own.launch,
                origin: ClipOrigin::SONG_START,
                counted: aoto_core::Beats::ZERO,
                moved: None,
            }),
            song: (last.action == LaunchAction::Return).then_some(last.launch),
            queued: None,
        })
    });
    LaunchReport {
        row: aoto_core::RowReport::default(),
        applied: s.runtime().launches(),
        lanes: lanes.collect(),
    }
}

/// エンジンが追いついた。
fn settle(s: &mut Session) {
    let report = caught_up(s);
    s.settle_launches(&report, false);
}

/// 上書きしている、トラックの番号と先。
fn shown(s: &Session) -> Vec<(usize, Automated)> {
    let tracks = &s.project().tracks;
    let number = |id| tracks.iter().position(|own| own.id == id).expect("track") + 1;
    let overrides = s.runtime().overrides().iter();
    overrides
        .map(|own| (number(own.track.track().expect("a track")), own.target))
        .collect()
}

fn id(s: &Session, track: usize, to: &str) -> Automated {
    let own = s.project().envelope_target(track.into(), target(to));
    own.expect("target")
}

/// トラック 1 のクリップ 1 に、すべての先のエンベロープがあり、鳴っている。
fn playing() -> Session {
    let mut s = session();
    for to in TARGETS {
        run(&mut s, &draw(1, 1, to));
    }
    run(&mut s, &launch(1, 1));
    settle(&mut s);
    s
}

#[test]
fn turning_any_driven_knob_overrides_it_and_only_it() {
    for to in TARGETS {
        let mut s = playing();
        let revision = s.revision();
        run(&mut s, &turn(1, to, -0.25));
        assert_eq!(shown(&s), [(1, id(&s, 1, to))], "{to}");
        // つまみの値は、いつものとおり変わり、1 段で戻る。戻しても、手のものであることは変わらない。
        assert!(s.revision() > revision);
        run(&mut s, &Command::Undo);
        assert_eq!(shown(&s), [(1, id(&s, 1, to))], "{to}");
        run(&mut s, &Command::Redo);
        assert_eq!(shown(&s), [(1, id(&s, 1, to))], "{to}");
    }
}

#[test]
fn a_value_that_no_envelope_drives_is_not_overridden() {
    // 止まっているトラック、線のないクリップ、待っているだけのクリップ、止まっている曲。
    let mut s = playing();
    run(&mut s, &draw(2, 1, PAN));
    run(&mut s, &turn(2, PAN, 0.5));
    assert_eq!(shown(&s), []);
    run(&mut s, &launch(2, 2));
    settle(&mut s);
    run(&mut s, &turn(2, PAN, 0.4));
    assert_eq!(shown(&s), []);
    run(&mut s, &launch(2, 1));
    run(&mut s, &turn(2, PAN, 0.3));
    assert_eq!(shown(&s), []);
    run(&mut s, &Command::TransportStop);
    run(&mut s, &turn(1, PAN, 0.3));
    assert_eq!(shown(&s), []);
    // 鳴る範囲に点のない線は、何も動かしていない。
    let mut s = playing();
    let points = vec!["100:1".parse().expect("point")];
    run(
        &mut s,
        &Command::EnvelopeSet {
            track: 1.into(),
            scene: 1.into(),
            target: target(PAN).into(),
            points,
        },
    );
    run(&mut s, &turn(1, PAN, 0.3));
    assert_eq!(shown(&s), []);
}

#[test]
fn the_same_value_again_is_still_a_hand() {
    let mut s = playing();
    run(&mut s, &turn(1, PAN, 0.0));
    assert_eq!(shown(&s), [(1, id(&s, 1, PAN))]);
}

#[test]
fn a_batch_overrides_what_it_turns_and_a_failed_one_nothing() {
    let mut s = playing();
    let good = [turn(1, PAN, 0.1), turn(1, VOLUME, -3.0)];
    let bad = [turn(1, PAN, 0.1), turn(1, VOLUME, 900.0)];
    assert!(s.transact(&bad, None, None).is_err());
    assert_eq!(shown(&s), []);
    s.transact(&good, None, None).expect("batch");
    let both = [(1, id(&s, 1, PAN)), (1, id(&s, 1, VOLUME))];
    assert_eq!(shown(&s), both);
    // 割り当てたつまみの 1 回しは、前に動かした先も、いまの値のまま並べて送る: 触ったのは、値の変わったほうだけ。
    run(&mut s, &launch(1, 1));
    settle(&mut s);
    let turned = [turn(1, PAN, 0.1), turn(1, VOLUME, -4.0)];
    s.transact(&turned, None, None).expect("batch");
    assert_eq!(shown(&s), [(1, id(&s, 1, VOLUME))]);
}

#[test]
fn an_override_ends_with_its_launch_and_not_before_the_next_one_sounds() {
    let mut s = playing();
    run(&mut s, &turn(1, PAN, 0.1));
    let before = caught_up(&s);
    // 予約しただけでは、いまの起動がまだ鳴っている。
    run(&mut s, &launch(1, 1));
    s.settle_launches(&before, false);
    assert_eq!(shown(&s).len(), 1);
    assert_eq!(s.runtime().overrides_as_of(&before).len(), 1);
    let after = caught_up(&s);
    assert_eq!(s.runtime().overrides_as_of(&after), []);
    s.settle_launches(&after, false);
    assert_eq!(shown(&s), []);
    // 次の起動のあいだに触れば、また手のもの。
    run(&mut s, &turn(1, PAN, 0.2));
    assert_eq!(s.runtime().overrides()[0].launch, 2);
}

/// 終わった上書きは、`overrides` からは消えるが、エンジンには渡し続ける: その起動の音が、まだトラックの中を通っている。先ごとに 1 つまで。
#[test]
fn the_engine_still_gets_the_last_override_that_ended() {
    let mut s = playing();
    let hands = |s: &Session| -> Vec<u64> { s.runtime().hands().map(|own| own.launch).collect() };
    run(&mut s, &turn(1, PAN, 0.1));
    let first = hands(&s);
    run(&mut s, &launch(1, 1));
    settle(&mut s);
    assert_eq!((shown(&s), hands(&s)), (vec![], first.clone()));
    run(&mut s, &turn(1, PAN, 0.2));
    assert_eq!(hands(&s), [first[0] + 1, first[0]]);
    run(&mut s, &launch(1, 1));
    settle(&mut s);
    assert_eq!(hands(&s), [first[0] + 1]);
    // 戻したものは、終わったものも戻る。
    run(&mut s, &resume(Some((1, Some(PAN)))));
    assert_eq!(hands(&s), [] as [u64; 0]);
}

/// 待たない起動と停止は、鳴っている起動の依頼を消すが、エンジンが受け取るまでは、まだそれが鳴っている: 手が触れば、その起動の上書き。
#[test]
fn a_hand_after_a_launch_or_a_stop_that_does_not_wait_overrides_what_still_sounds() {
    let quantize = aoto_core::LaunchQuantize::None;
    for next in [
        launch(1, 1),
        launch(1, 2),
        Command::TrackStop { track: 1.into() },
    ] {
        let mut s = playing();
        run(&mut s, &Command::LaunchSetQuantize { quantize });
        let before = caught_up(&s);
        let sounds = before
            .lanes
            .iter()
            .find(|lane| lane.track == s.project().tracks[0].id);
        let sounds = sounds.and_then(|lane| lane.active).expect("active").launch;
        s.settle_launches(&before, false);
        run(&mut s, &next);
        // 報告は、依頼のあとに何度読んでも、まだ前の起動のところ。
        s.settle_launches(&before, false);
        s.settle_launches(&before, false);
        run(&mut s, &turn(1, PAN, 0.25));
        let own = s.runtime().overrides();
        assert_eq!(own.len(), 1, "{next:?}");
        assert_eq!((own[0].target, own[0].launch), (id(&s, 1, PAN), sounds));
        settle(&mut s);
        assert_eq!(s.runtime().overrides(), [], "{next:?}");
    }
}

#[test]
fn stopping_the_song_keeps_the_hand_and_stopping_the_track_ends_it() {
    let mut s = playing();
    run(&mut s, &turn(1, PAN, 0.1));
    run(&mut s, &Command::TransportStop);
    settle(&mut s);
    run(&mut s, &Command::TransportStart);
    settle(&mut s);
    assert_eq!(shown(&s).len(), 1);
    run(&mut s, &Command::TrackStopNow { track: 1.into() });
    settle(&mut s);
    assert_eq!(shown(&s), []);
}

#[test]
fn a_clip_that_the_same_launch_moved_to_stays_by_hand() {
    let mut s = playing();
    run(&mut s, &draw(1, 2, PAN));
    run(&mut s, &turn(1, PAN, 0.1));
    let mut report = caught_up(&s);
    let next = s.project().tracks[0].clips[1].as_ref().expect("clip").id;
    report.lanes[0].active.as_mut().expect("active").moved = Some(next);
    s.settle_launches(&report, false);
    assert_eq!(shown(&s), [(1, id(&s, 1, PAN))]);
    // 移った先にしかない線は、移った先のクリップを見て決める: ここには音量の線がない。
    run(&mut s, &turn(1, VOLUME, -3.0));
    assert_eq!(shown(&s), [(1, id(&s, 1, PAN))]);
}

#[test]
fn values_go_back_to_their_envelopes_one_track_or_all_of_them() {
    let all = |s: &mut Session| {
        run(s, &draw(2, 1, PAN));
        run(s, &launch(2, 1));
        settle(s);
        for command in [turn(1, PAN, 0.1), turn(1, VOLUME, -3.0), turn(2, PAN, 0.1)] {
            run(s, &command);
        }
    };
    let mut s = playing();
    all(&mut s);
    let (project, revision) = (s.project().clone(), s.revision());
    run(&mut s, &resume(Some((1, Some(PAN)))));
    assert_eq!(shown(&s), [(1, id(&s, 1, VOLUME)), (2, id(&s, 2, PAN))]);
    run(&mut s, &resume(Some((1, None))));
    assert_eq!(shown(&s), [(2, id(&s, 2, PAN))]);
    run(&mut s, &resume(None));
    assert_eq!(shown(&s), []);
    // もう上書きがなくても、通る。プロジェクトは変わらない。
    run(&mut s, &resume(None));
    assert_eq!((s.project(), s.revision()), (&project, revision));
    assert!(s.dispatch(&resume(Some((9, None)))).is_err());
    assert!(s
        .dispatch(&resume(Some((1, Some("send_level/2")))))
        .is_err());
}

#[test]
fn an_override_goes_with_the_thing_it_overrides() {
    let clear = |to: &str| Command::EnvelopeClear {
        track: 1.into(),
        scene: 1.into(),
        target: target(to).into(),
    };
    let gone: [(&str, Command); 4] = [
        (PAN, clear(PAN)),
        (
            CUTOFF,
            Command::DeviceRemove {
                track: Host::Track(1.into()),
                device: 4.into(),
            },
        ),
        (PAN, Command::TrackRemove { track: 1.into() }),
        (
            SEND,
            Command::SendRemove {
                track: 1.into(),
                to: 3.into(),
            },
        ),
    ];
    for (to, command) in gone {
        let mut s = playing();
        run(&mut s, &turn(1, to, 0.1));
        assert_eq!(shown(&s).len(), 1);
        run(&mut s, &command);
        assert_eq!(s.runtime().overrides(), [], "{command:?}");
        run(&mut s, &Command::Undo);
        assert_eq!(s.runtime().overrides(), [], "{command:?}");
    }
}

#[test]
fn an_overridden_value_is_not_driven_and_the_file_does_not_know() {
    let mut s = playing();
    run(&mut s, &turn(1, PAN, 0.1));
    let track = &s.project().tracks[0];
    let sounding = (track.id, track.clips[0].as_ref().expect("clip").id);
    let driven = driven_values(s.project(), [sounding], |_| false, s.runtime().overrides());
    let straight = driven.iter().filter_map(|own| own.target.straight().ok());
    let targets: Vec<Automated> = straight.collect();
    assert_eq!(targets.len(), TARGETS.len() - 1);
    assert!(!targets.contains(&Automated::TrackMix {
        param: MixParam::Pan
    }));
    let text = serde_json::to_string(s.project()).expect("json");
    assert!(!text.contains("override"));
}

#[test]
fn a_track_that_is_added_or_a_device_that_moves_changes_nothing() {
    let mut s = playing();
    run(&mut s, &turn(1, CUTOFF, 0.1));
    let own = id(&s, 1, CUTOFF);
    run(
        &mut s,
        &Command::DeviceInsert {
            track: Host::Track(1.into()),
            position: 2,
            kind: DeviceKind::Saturator,
            chain: None,
        },
    );
    assert_eq!(shown(&s), [(1, own)]);
    // 同じ値を、ID で指しても、番号がずれても、同じ先。
    let Automated::DeviceParam { device, .. } = own else {
        panic!("a device");
    };
    run(
        &mut s,
        &Command::DeviceSetParam {
            track: Host::Track(1.into()),
            device: device.into(),
            param: ParamId::CutoffHz,
            value: ParamValue::Number(900.0),
        },
    );
    assert_eq!(shown(&s), [(1, own)]);
}

/// 開き直したばかりのエンジンは、まだ何も当てていない。起動を当て直すまで、上書きは待つ。
#[test]
fn an_override_waits_for_an_engine_that_has_not_caught_up() {
    let mut s = playing();
    run(&mut s, &turn(1, PAN, 0.5));
    let both = shown(&s);
    assert_eq!(both, [(1, id(&s, 1, PAN))]);
    s.settle_launches(&LaunchReport::default(), false);
    assert_eq!(shown(&s), both);
    settle(&mut s);
    assert_eq!(shown(&s), both);
}

/// 曲の時間の線。
fn along(track: usize, to: &str) -> Command {
    let mut command = draw(track, 1, to);
    if let Command::EnvelopeSet { scene, .. } = &mut command {
        *scene = LineHome::Song;
    }
    command
}

fn back(track: Option<usize>) -> Command {
    Command::ArrangeReturn {
        track: track.map(Into::into),
        now: true,
    }
}

/// 線は、止まっていても、配置のすき間でも動かしている。だから、いつ触っても手のもので、起動が挟まるか、戻すまで続く。
#[test]
fn a_line_along_the_song_is_taken_over_even_while_stopped() {
    let mut s = session();
    for command in [along(1, PAN), draw(1, 1, VOLUME), turn(1, PAN, 0.1)] {
        run(&mut s, &command);
    }
    assert_eq!(shown(&s), [(1, id(&s, 1, PAN))]);
    // 線のない値は、手のものにならない。
    run(&mut s, &turn(1, VOLUME, -3.0));
    run(&mut s, &Command::TransportStart);
    settle(&mut s);
    assert_eq!(shown(&s), [(1, id(&s, 1, PAN))]);
    // 起動したクリップを鳴らしているあいだ、曲の線は何も動かさない。
    run(&mut s, &launch(1, 1));
    settle(&mut s);
    run(&mut s, &turn(1, PAN, 0.2));
    assert_eq!(shown(&s), []);
    run(&mut s, &back(Some(1)));
    settle(&mut s);
    run(&mut s, &turn(1, PAN, 0.3));
    assert_eq!(shown(&s), [(1, id(&s, 1, PAN))]);
    run(&mut s, &back(Some(1)));
    settle(&mut s);
    assert_eq!(shown(&s), []);
}

/// リターンは、曲から離れない: 手は、線に戻すか、すべてを曲に戻すまで。ほかのトラックだけを戻しても、続く。
#[test]
fn a_return_keeps_the_hand_until_everything_goes_back_to_the_song() {
    let ends = [
        resume(None),
        resume(Some((3, None))),
        resume(Some((3, Some(PAN)))),
        back(None),
    ];
    for end in ends {
        let mut s = session();
        for command in [along(3, PAN), turn(3, PAN, 0.1), back(Some(1))] {
            run(&mut s, &command);
            settle(&mut s);
        }
        assert_eq!(shown(&s), [(3, id(&s, 3, PAN))], "{end:?}");
        run(&mut s, &end);
        assert_eq!(shown(&s), [], "{end:?}");
        assert_eq!(s.runtime().hands().count(), 0, "{end:?}");
    }
}

/// マスターのところ。
fn on_master(mut command: Command) -> Command {
    match &mut command {
        Command::EnvelopeSet { track, .. } | Command::EnvelopeClear { track, .. } => {
            *track = Host::Master;
        }
        Command::DeviceSetParam { track, .. } => *track = Host::Master,
        Command::TrackSetMix { value, .. } => {
            let volume_db = *value;
            return Command::MasterSetVolume { volume_db };
        }
        other => panic!("{other:?}"),
    }
    command
}

fn resume_master(to: Option<&str>) -> Command {
    let track = Host::Master;
    let scope = match to {
        None => ResumeScope::Track { track },
        Some(to) => ResumeScope::Value {
            track,
            target: target(to).into(),
        },
    };
    Command::EnvelopeResume { scope }
}

/// マスターも、曲から離れない: 音量・デバイス・マクロのどれで触っても手のもので、止まっていても、起動や停止が挟まっても、ほかのトラックだけを
/// 曲に戻しても続く。線に戻すか、すべてを曲に戻せば終わり、そのあとにまた触っても、同じ。
#[test]
fn a_hand_on_the_master_stays_until_the_master_or_everything_goes_back() {
    const GAIN: &str = "device_param/1/gain_db";
    let mut stage = session();
    let track = Host::Master;
    for command in [
        Command::DeviceInsert {
            track,
            position: 1,
            kind: DeviceKind::Gain,
            chain: None,
        },
        Command::RackGroup {
            track,
            first: 1.into(),
            last: 1.into(),
        },
        Command::MacroAdd {
            track,
            rack: 1.into(),
            name: None,
        },
        Command::MacroMap {
            track,
            r#macro: MacroRef::Within {
                rack: 1.into(),
                r#macro: 1.into(),
            },
            device: 1.into(),
            param: ParamId::GainDb,
            from: Some(-12.0),
            to: Some(0.0),
        },
    ] {
        run(&mut stage, &command);
    }
    let volume = Command::MasterSetVolume { volume_db: -3.0 };
    let gain = Command::DeviceSetParam {
        track,
        device: 1.into(),
        param: ParamId::GainDb,
        value: ParamValue::Number(-5.0),
    };
    let by_macro = Command::MacroSet {
        track,
        r#macro: MacroRef::Within {
            rack: 1.into(),
            r#macro: 1.into(),
        },
        value: 0.25,
    };
    // 線のない値は、手のものにならない。
    for hand in [&volume, &gain, &by_macro] {
        let mut s = stage.clone();
        run(&mut s, hand);
        assert_eq!(s.runtime().overrides(), [], "{hand:?}");
    }
    for (hand, to) in [(&volume, VOLUME), (&gain, GAIN), (&by_macro, GAIN)] {
        let mut s = stage.clone();
        for to in [VOLUME, GAIN] {
            run(&mut s, &on_master(along(1, to)));
        }
        let own = s.project().line_target(Host::Master, target(to));
        let by_hand = [Override {
            track: Host::Master,
            target: own.expect("target"),
            launch: 0,
        }];
        for end in [
            resume(None),
            resume_master(None),
            resume_master(Some(to)),
            back(None),
        ] {
            run(&mut s, hand);
            assert_eq!(s.runtime().overrides(), by_hand, "{hand:?} {end:?}");
            for between in [
                Command::TransportStart,
                launch(1, 1),
                launch(2, 1),
                back(Some(1)),
                Command::TransportStop,
            ] {
                run(&mut s, &between);
                settle(&mut s);
                assert_eq!(s.runtime().overrides(), by_hand, "{hand:?} {between:?}");
            }
            // 戻ったと言えるのは、頼んだとき。エンジンに渡すものも残らない。
            run(&mut s, &end);
            assert_eq!(s.runtime().hands().count(), 0, "{hand:?} {end:?}");
            settle(&mut s);
        }
    }
}

/// 動いている値は、クリップの線、曲の線の順。曲の線には、クリップがない。手で触れば、どちらでもなくなる。
#[test]
fn lines_along_the_song_drive_where_no_clip_does() {
    let mut s = playing();
    for command in [along(1, PAN), along(3, VOLUME)] {
        run(&mut s, &command);
    }
    let track = &s.project().tracks[0];
    let (first, clip) = (track.id, track.clips[0].as_ref().expect("clip").id);
    let driven = |s: &Session, playing: &[_], on: bool| -> Vec<_> {
        let playing = playing.iter().copied();
        let on_the_song = |own| on || own != first;
        let found = driven_values(s.project(), playing, on_the_song, s.runtime().overrides());
        let own = found
            .iter()
            .filter(|own| own.target == id(s, 1, PAN).into() || own.track != Host::Track(first));
        own.map(|own| (own.track, own.clip)).collect()
    };
    let third = s.project().tracks[2].id;
    assert_eq!(
        driven(&s, &[(first, clip)], true),
        [(Host::Track(first), Some(clip)), (Host::Track(third), None)]
    );
    assert_eq!(
        driven(&s, &[], true),
        [(Host::Track(first), None), (Host::Track(third), None)]
    );
    assert_eq!(driven(&s, &[], false), [(Host::Track(third), None)]);
    run(&mut s, &turn(3, VOLUME, -3.0));
    assert_eq!(driven(&s, &[], true), [(Host::Track(first), None)]);
}

/// エンジンが依頼をすべて受け取り、待たないものだけを当てた報告。境界を待つものは、`before` で鳴っていたものの上で待つ。
fn received(s: &Session, before: &LaunchReport, fired: &BTreeMap<TrackId, u64>) -> LaunchReport {
    let mut report = caught_up(s);
    for lane in &mut report.lanes {
        let last = s.runtime().requests_of(lane.track).last().expect("asked");
        if last.quantize == LaunchQuantize::None || fired.get(&lane.track) == Some(&last.launch) {
            continue;
        }
        let old = before.lanes.iter().find(|own| own.track == lane.track);
        lane.active = old.and_then(|own| own.active);
        lane.song = before.song_on(lane.track);
        lane.queued = Some((last.launch, Beats::ZERO));
    }
    report
}

/// トラックがいま鳴らしているもの。
#[derive(Debug, Clone, Copy, PartialEq)]
enum On {
    Song(u64),
    Clip(u64, usize),
    Nothing,
}

#[derive(Debug, Clone)]
enum Deed {
    Along(usize, usize),
    ClearSong(usize, usize),
    Place(usize, usize),
    Return(Option<usize>, bool),
    Draw(usize, usize, usize),
    Clear(usize, usize, usize),
    Turn(usize, usize, f32),
    Launch(usize, usize),
    Stop(usize),
    Resume(Option<(usize, Option<usize>)>),
    /// 境界まで進んだ。
    Settle,
    /// 受け取っただけで、境界はまだ。
    Receive,
    Transport(bool),
    Undo,
    Redo,
}

/// くじ引きでの、マスターの番号。
const MASTER: usize = 4;

/// `track` が [`MASTER`] なら、マスターのところ。
fn there(track: usize, command: Command) -> Command {
    if track == MASTER {
        on_master(command)
    } else {
        command
    }
}

fn deed() -> impl Strategy<Value = Deed> {
    let (track, scene, to) = (|| 1usize..3, || 1usize..3, || 0..3usize);
    // 3 は、リターン。4 は、マスター。
    let any_track = || 1usize..=MASTER;
    let returned = || prop::option::of(1usize..MASTER);
    prop_oneof![
        3 => (any_track(), to()).prop_map(|(a, b)| Deed::Along(a, b)),
        1 => (any_track(), to()).prop_map(|(a, b)| Deed::ClearSong(a, b)),
        2 => (track(), scene()).prop_map(|(a, b)| Deed::Place(a, b)),
        2 => (returned(), any::<bool>()).prop_map(|(a, b)| Deed::Return(a, b)),
        3 => (track(), scene(), to()).prop_map(|(a, b, c)| Deed::Draw(a, b, c)),
        1 => (track(), scene(), to()).prop_map(|(a, b, c)| Deed::Clear(a, b, c)),
        6 => (any_track(), to(), -1.0f32..1.0).prop_map(|(a, b, c)| {
            // マスターには、パンのつまみがない。
            let to = if a == MASTER && b == 1 { 0 } else { b };
            Deed::Turn(a, to, c)
        }),
        3 => (track(), scene()).prop_map(|(a, b)| Deed::Launch(a, b)),
        1 => track().prop_map(Deed::Stop),
        1 => prop::option::of((any_track(), prop::option::of(to()))).prop_map(Deed::Resume),
        3 => Just(Deed::Settle),
        3 => Just(Deed::Receive),
        1 => any::<bool>().prop_map(Deed::Transport),
        1 => Just(Deed::Undo),
        1 => Just(Deed::Redo),
    ]
}

fn command(deed: &Deed) -> Option<Command> {
    Some(match *deed {
        Deed::Along(track, to) => there(track, along(track, TARGETS[to])),
        Deed::ClearSong(track, to) => {
            let clear = Command::EnvelopeClear {
                track: track.into(),
                scene: LineHome::Song,
                target: target(TARGETS[to]).into(),
            };
            there(track, clear)
        }
        Deed::Place(track, scene) => Command::ArrangeAdd {
            track: track.into(),
            scene: scene.into(),
            start: SongPosition::Beats(scene as f64 * 8.0),
            length: None,
        },
        Deed::Return(track, now) => Command::ArrangeReturn {
            track: track.map(Into::into),
            now,
        },
        Deed::Draw(track, scene, to) => draw(track, scene, TARGETS[to]),
        Deed::Clear(track, scene, to) => Command::EnvelopeClear {
            track: track.into(),
            scene: scene.into(),
            target: target(TARGETS[to]).into(),
        },
        Deed::Turn(track, to, value) => there(track, turn(track, TARGETS[to], value)),
        Deed::Launch(track, scene) => launch(track, scene),
        Deed::Stop(track) => Command::TrackStop {
            track: track.into(),
        },
        Deed::Resume(Some((MASTER, to))) => resume_master(to.map(|to| TARGETS[to])),
        Deed::Resume(of) => resume(of.map(|(track, to)| (track, to.map(|to| TARGETS[to])))),
        Deed::Settle | Deed::Receive => return None,
        Deed::Transport(true) => Command::TransportStart,
        Deed::Transport(false) => Command::TransportStop,
        Deed::Undo => Command::Undo,
        Deed::Redo => Command::Redo,
    })
}

proptest! {
    #![proptest_config(aoto_cases::usual(600))]

    /// 触る・戻す・起動・停止・編集・Undo のどれをどの順にしても、上書きは、遅くて単純な数え方と同じ。
    #[test]
    fn overrides_are_what_a_simple_reference_says(deeds in prop::collection::vec(deed(), 1..50)) {
        let mut s = session();
        // トラックごとに、鳴らしているもの。
        let mut sounding = BTreeMap::from([1, 2, 3, MASTER].map(|track| (track, On::Song(0))));
        // (トラック、先) ごとに、どの起動のあいだか。
        let mut by_hand: BTreeMap<(usize, usize), u64> = BTreeMap::new();
        // トラックごとに、最後に頼んだもの。
        let mut asked: BTreeMap<usize, On> = BTreeMap::new();
        // トラックごとに、曲へ戻す最後の依頼が、境界を待つものだったか。
        let mut waits: BTreeMap<usize, bool> = BTreeMap::new();
        // エンジンの最後の報告と、トラックごとに、そこまでに当てた依頼。
        let (mut heard, mut fired) = (LaunchReport::default(), BTreeMap::new());
        // 用意したところより前へは、戻さない (鳴っているクリップが消える)。
        let mut depth = 0;
        for deed in &deeds {
            if matches!(deed, Deed::Undo) && depth == 0 {
                continue;
            }
            // クリップの線、置いたクリップの線、曲の線。リターンにない先は、どれでもない。
            let lines = |s: &Session, track: usize, to: usize| {
                if track == MASTER {
                    let to = s.project().line_target(Host::Master, target(TARGETS[to])).map(Into::into);
                    let mut own = s.project().master.lines.iter();
                    return ([false; 2], false, own.any(|line| Ok(line.target) == to));
                }
                let own = &s.project().tracks[track - 1];
                let Ok(to) = s.project().envelope_target(track.into(), target(TARGETS[to])) else {
                    return ([false; 2], false, false);
                };
                let scenes = [0, 1].map(|scene| {
                    let clip = own.clips.get(scene).and_then(Option::as_ref);
                    clip.is_some_and(|clip| clip.envelope(to.into()).is_some())
                });
                let placed = own.song.iter().any(|own| own.clip.envelope(to.into()).is_some());
                (scenes, placed, own.lines.iter().any(|line| line.target == to.into()))
            };
            let done = if let Some(command) = command(deed) {
                s.dispatch(&command).is_ok()
            } else {
                heard = match deed {
                    Deed::Receive => received(&s, &heard, &fired),
                    _ => caught_up(&s),
                };
                s.settle_launches(&heard, false);
                for lane in heard.lanes.iter().filter(|lane| lane.queued.is_none()) {
                    let last = s.runtime().requests_of(lane.track).last().expect("asked");
                    fired.insert(lane.track, last.launch);
                }
                true
            };
            match deed {
                Deed::Undo if done => depth -= 1,
                Deed::Redo
                | Deed::Draw(..)
                | Deed::Clear(..)
                | Deed::Along(..)
                | Deed::ClearSong(..)
                | Deed::Place(..)
                | Deed::Turn(..) if done => depth += 1,
                _ => {}
            }
            match *deed {
                _ if !done => {}
                Deed::Turn(track, to, _) => {
                    let rolling = s.runtime().transport().playing();
                    let (scenes, placed, along) = lines(&s, track, to);
                    let launch = match sounding[&track] {
                        On::Song(launch) if along || rolling && placed => Some(launch),
                        On::Clip(launch, scene) if rolling && scenes[scene - 1] => Some(launch),
                        _ => None,
                    };
                    by_hand.extend(launch.map(|launch| ((track, to), launch)));
                }
                Deed::Launch(track, scene) => {
                    asked.insert(track, On::Clip(s.runtime().launches(), scene));
                }
                Deed::Stop(track) => {
                    asked.insert(track, On::Nothing);
                }
                Deed::Return(track, now) => {
                    let wait = !now && s.runtime().transport().playing();
                    // もう頼んであって、手のものもなければ、もう一度は頼まない。
                    for own in [1, 2] {
                        let last = asked.get(&own).unwrap_or(&sounding[&own]);
                        let same = matches!(last, On::Song(launch) if *launch > 0)
                            && [false, wait].contains(&waits[&own]);
                        let is_by_hand = by_hand.keys().any(|(track, _)| *track == own);
                        if track.is_none_or(|track| track == own) && (is_by_hand || !same) {
                            asked.insert(own, On::Song(s.runtime().launches()));
                            waits.insert(own, wait);
                        }
                    }
                    by_hand.retain(|(own, _), _| track.is_some() || *own < 3);
                }
                Deed::Settle | Deed::Receive => {
                    let here = |track: usize| s.project().tracks[track - 1].id;
                    let waiting = |track: usize| {
                        let mut lanes = heard.lanes.iter();
                        lanes.any(|lane| lane.track == here(track) && lane.queued.is_some())
                    };
                    for (track, own) in std::mem::take(&mut asked) {
                        if waiting(track) {
                            asked.insert(track, own);
                        } else {
                            sounding.insert(track, own);
                        }
                    }
                    by_hand.retain(|(track, _), launch| match sounding[track] {
                        On::Song(own) | On::Clip(own, _) => own == *launch,
                        On::Nothing => false,
                    });
                }
                Deed::Resume(None) => by_hand.clear(),
                Deed::Resume(Some((track, to))) => by_hand.retain(|(own, at), _| {
                    track != *own || to.is_some_and(|to| to != *at)
                }),
                _ => {}
            }
            by_hand.retain(|(track, to), _| {
                let (scenes, placed, along) = lines(&s, *track, *to);
                scenes.contains(&true) || placed || along
            });
            let mut found: Vec<_> = s.runtime().overrides().iter().map(|own| {
                let mut tracks = s.project().tracks.iter();
                let track = match own.track {
                    Host::Master => MASTER,
                    Host::Track(id) => tracks.position(|own| own.id == id).expect("track") + 1,
                };
                let host = if track == MASTER { Host::Master } else { track.into() };
                let to = (0..3).find(|to| {
                    let to = s.project().line_target(host, target(TARGETS[*to]));
                    to.is_ok_and(|to| to == own.target)
                }).expect("target");
                ((track, to), own.launch)
            }).collect();
            found.sort_unstable();
            prop_assert_eq!(found, by_hand.clone().into_iter().collect::<Vec<_>>(), "{:?}", deed);
        }
    }
}

/// 手の動きの値が通るのは、同じつまみのコマンドが、その値で通るとき。どのデバイスの、どのパラメータでも、マスターのものでも同じ。
#[test]
fn a_move_is_accepted_exactly_when_its_command_is() {
    let mut session = Session::default();
    let hosts: [HostRef; 2] = [1.into(), Host::Master];
    let mut build = vec![
        Command::TrackAdd { name: "a".into() },
        Command::ReturnAdd { name: "r".into() },
    ];
    for track in hosts {
        let kinds = DeviceKind::ALL.into_iter();
        build.extend(kinds.map(|kind| Command::DeviceInsert {
            track,
            position: if track == Host::Master { 1 } else { 2 },
            kind,
            chain: None,
        }));
        let position: usize = if track == Host::Master { 1 } else { 2 };
        build.push(Command::DeviceInsert {
            track,
            position,
            kind: DeviceKind::Gain,
            chain: None,
        });
        build.push(Command::RackGroup {
            track,
            first: position.into(),
            last: position.into(),
        });
        build.push(Command::MacroAdd {
            track,
            rack: 1.into(),
            name: None,
        });
    }
    for command in build {
        // 音源とノートのデバイスは、置けないところがある。
        let _ = session.dispatch(&command);
    }
    let project = session.project().clone();
    let chains = [&project.tracks[0].devices, &project.master.devices];
    let mut knobs: Vec<Box<dyn Fn(f32) -> Command>> = vec![
        Box::new(|volume_db| Command::MasterSetVolume { volume_db }),
        Box::new(|level_db| Command::SendSet {
            track: 1.into(),
            to: 2.into(),
            level_db,
        }),
    ];
    for param in MixParam::ALL {
        knobs.push(Box::new(move |value| Command::TrackSetMix {
            track: 1.into(),
            param,
            value,
        }));
    }
    for (track, chain) in hosts.into_iter().zip(chains) {
        knobs.push(Box::new(move |value| Command::MacroSet {
            track,
            r#macro: MacroRef::Within {
                rack: 1.into(),
                r#macro: 1.into(),
            },
            value,
        }));
        for own in chain {
            let device = Ref::Id { id: own.id };
            for param in own.kind().params() {
                knobs.push(Box::new(move |value| Command::DeviceSetParam {
                    track,
                    device: device.into(),
                    param: *param,
                    value: value.into(),
                }));
            }
        }
    }
    let mut met = [[0; 2]; 2];
    for knob in &knobs {
        for value in [
            f32::NEG_INFINITY,
            -100.0,
            -12.0,
            -1.0,
            -0.1,
            0.0,
            0.5,
            1.0,
            1.5,
            100.0,
            1e9,
            f32::NAN,
        ] {
            let command = knob(value);
            assert!(command.turns_a_knob());
            let passes = session.clone().dispatch(&command).is_ok();
            assert_eq!(
                command.check_move(value.into()).is_ok(),
                passes,
                "{command:?}"
            );
            let json = serde_json::to_string(&command).expect("json");
            met[usize::from(json.contains("master"))][usize::from(passes)] += 1;
        }
    }
    println!(
        "tracks {:?}, master {:?} (refused, accepted)",
        met[0], met[1]
    );
    assert!(met.iter().flatten().all(|count| *count > 50), "{met:?}");
}
