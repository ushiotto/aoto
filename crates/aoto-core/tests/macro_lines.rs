//! ラックのマクロを動かす線: 手で取って返す、消す・写す・ほどく、先を足す。
//!
//! 線の値そのものは、エンジンの性質テスト (`aoto-engine` の `envelope/tests/macros.rs`) が見る。

#![cfg(test)]

use aoto_core::{
    driven_values, opened, Automated, Command, CommandError, DeviceKind, EnvelopeError,
    EnvelopePoint, EnvelopeTargetRef, LineHomeRef, LineTarget, LineTargetRef, MacroId, OpenLine,
    ParamId, ParamValue, PointShape, Project, RackError, ResumeScope, Session,
    MAX_ENVELOPES_PER_CLIP,
};

const DRIVE: &str = "device_param/2/sat_drive_db";
const MIX: &str = "device_param/3/reverb_mix";
const DECAY: &str = "device_param/3/reverb_decay_s";
const PUSH: &str = "macro/1.1";

fn target(text: &str) -> LineTargetRef {
    text.parse().expect("target")
}

fn run(s: &mut Session, commands: impl IntoIterator<Item = Command>) {
    for command in commands {
        let done = s.dispatch(&command);
        done.unwrap_or_else(|error| panic!("{command:?}: {error}"));
    }
}

fn line(home: impl Into<LineHomeRef>, to: &str, values: &[f32]) -> Command {
    let points = values.iter().zip(0_u8..);
    Command::EnvelopeSet {
        track: 1.into(),
        scene: home.into(),
        target: target(to),
        points: points
            .map(|(value, beat)| EnvelopePoint {
                beat: beat.into(),
                value: ParamValue::Number(*value),
                shape: PointShape::LINEAR,
            })
            .collect(),
    }
}

const SONG: LineHomeRef = LineHomeRef::Song;

fn map(device: usize, param: ParamId, from: f32, to: f32) -> Command {
    Command::MacroMap {
        track: 1.into(),
        r#macro: "1.1".parse().expect("a macro"),
        device: device.into(),
        param,
        from: Some(from),
        to: Some(to),
    }
}

fn turn(value: f32) -> Command {
    Command::MacroSet {
        track: 1.into(),
        r#macro: "1.1".parse().expect("a macro"),
        value,
    }
}

fn back(to: &str) -> Command {
    Command::EnvelopeResume {
        scope: ResumeScope::Value {
            track: 1.into(),
            target: target(to),
        },
    }
}

/// サチュレーターとリバーブのラックに、ドライブ (0 から 12 dB) とミックス (0.8 から 0.1 へ、逆向き) を回すマクロ。クリップが 1 つ。
fn stage() -> Session {
    let mut s = Session::default();
    let track = 1.into();
    let insert = |position, kind| Command::DeviceInsert {
        track: 1.into(),
        position,
        kind,
        chain: None,
    };
    run(
        &mut s,
        [
            Command::TrackAdd { name: "a".into() },
            insert(2, DeviceKind::Saturator),
            insert(3, DeviceKind::Reverb),
            Command::RackGroup {
                track,
                first: 2.into(),
                last: 3.into(),
            },
            Command::MacroAdd {
                track,
                rack: 1.into(),
                name: Some("Push".into()),
            },
            map(2, ParamId::SatDriveDb, 0.0, 12.0),
            map(3, ParamId::ReverbMix, 0.8, 0.1),
            Command::SceneAdd { name: "s".into() },
            Command::ClipSet {
                track: 1.into(),
                scene: 1.into(),
                name: "c".into(),
            },
        ],
    );
    s
}

fn id(s: &Session, to: &str) -> Automated {
    let to = target(to).straight().expect("not a macro");
    s.project().envelope_target(1.into(), to).expect("target")
}

fn hands(s: &Session) -> Vec<Automated> {
    let mut all: Vec<_> = s
        .runtime()
        .overrides()
        .iter()
        .map(|own| own.target)
        .collect();
    all.sort_by_key(ToString::to_string);
    all
}

fn song(project: &Project, track: usize) -> Vec<OpenLine> {
    let own = &project.tracks[track];
    opened(&own.lines, &own.racks)
}

fn clip(project: &Project, track: usize) -> Vec<OpenLine> {
    let own = &project.tracks[track];
    opened(
        &own.clips[0].as_ref().expect("a clip").envelopes,
        &own.racks,
    )
}

/// 線の先と点だけ: どこから開いたかは見ない。
fn heard(lines: &[OpenLine]) -> Vec<(Automated, Vec<EnvelopePoint>)> {
    lines
        .iter()
        .map(|own| (own.target, own.points.to_vec()))
        .collect()
}

fn macros_of(lines: &[aoto_core::Envelope]) -> usize {
    let is_macro = |own: &&aoto_core::Envelope| matches!(own.target, LineTarget::Macro { .. });
    lines.iter().filter(is_macro).count()
}

/// マクロを回すと、線で動いている先がすべて、1 度に手のものになり、1 度に線へ戻る。
#[test]
fn turning_a_macro_takes_all_its_targets_and_gives_them_back_in_one_step() {
    let mut s = stage();
    run(&mut s, [line(SONG, PUSH, &[0.0, 1.0]), turn(0.5)]);
    assert_eq!(hands(&s), [id(&s, DRIVE), id(&s, MIX)]);
    run(&mut s, [back(PUSH)]);
    assert_eq!(hands(&s), []);
}

/// 先を 1 つだけ回せば、手のものになるのは、それだけ。マクロを戻すと、それも戻る。
#[test]
fn a_target_turned_alone_takes_only_itself() {
    let mut s = stage();
    let alone = Command::DeviceSetParam {
        track: 1.into(),
        device: 2.into(),
        param: ParamId::SatDriveDb,
        value: ParamValue::Number(3.0),
    };
    run(&mut s, [line(SONG, PUSH, &[0.0, 1.0]), alone.clone()]);
    assert_eq!(hands(&s), [id(&s, DRIVE)]);
    run(&mut s, [back(DRIVE)]);
    assert_eq!(hands(&s), []);
    run(&mut s, [alone, back(PUSH)]);
    assert_eq!(hands(&s), []);
}

/// 先の線があれば、そこだけはマクロの線より先に効く。点がすべてクリップの終わりに隠れていても同じ。線を消すと、マクロのものに戻る。
#[test]
fn the_own_line_of_a_target_beats_the_line_of_its_macro() {
    let mut s = stage();
    run(
        &mut s,
        [
            line(SONG, PUSH, &[0.0, 1.0]),
            line(SONG, MIX, &[0.3, 0.4]),
            turn(0.5),
        ],
    );
    let own = song(s.project(), 0);
    let moved: Vec<_> = own
        .iter()
        .map(|own| (own.target, own.r#macro.is_some()))
        .collect();
    assert_eq!(moved, [(id(&s, DRIVE), true), (id(&s, MIX), false)]);
    assert_eq!(own[1].points[0].value, ParamValue::Number(0.3));
    // どちらの線で動いていても、マクロを回した手が取る。
    assert_eq!(hands(&s).len(), 2);
    run(
        &mut s,
        [Command::EnvelopeClear {
            track: 1.into(),
            scene: SONG,
            target: target(MIX),
        }],
    );
    let own = song(s.project(), 0);
    assert!(own.iter().all(|own| own.r#macro.is_some()));
    assert_eq!(own[1].points[0].value, ParamValue::Number(0.8));
}

/// 線のあるマクロにあとから足した先は、その場で線の値になる (つまみの値は変わらない)。Undo 1 回で、先も、動いていたことも戻る。
#[test]
fn a_target_added_to_a_moving_macro_follows_the_line_at_once() {
    let mut s = stage();
    run(&mut s, [line(SONG, PUSH, &[0.25, 1.0])]);
    let before = s.project().clone();
    let decay = id(&s, DECAY);
    let knob = before.tracks[0].stored(decay);
    assert!(song(&before, 0).iter().all(|own| own.target != decay));
    run(&mut s, [map(3, ParamId::ReverbDecayS, 1.0, 4.0)]);
    let now = song(s.project(), 0);
    let own = now.iter().find(|own| own.target == decay).expect("a line");
    // 残響の目盛りは対数: 1 から 4 の、4 分の 1 のところ。
    let value = own.points[0].value.number().expect("a number");
    assert!((value - 2f32.sqrt()).abs() < 1e-5, "{value}");
    assert_eq!(s.project().tracks[0].stored(decay), knob);
    run(&mut s, [Command::Undo]);
    assert_eq!(*s.project(), before);
}

/// マクロか、ラックか、トラックのデバイスごと消えると、線も同じ手で消え、Undo 1 回で戻る。先だけが消えても、線は残る。
#[test]
fn the_lines_of_a_macro_go_with_it_in_the_same_step() {
    let track = 1.into();
    let goes = [
        Command::MacroRemove {
            track,
            r#macro: "1.1".parse().expect("a macro"),
        },
        Command::RackRemove {
            track,
            rack: 1.into(),
        },
    ];
    for command in goes {
        let mut s = stage();
        run(
            &mut s,
            [line(SONG, PUSH, &[0.0, 1.0]), line(1, PUSH, &[1.0])],
        );
        let before = s.project().clone();
        run(&mut s, [command]);
        let own = &s.project().tracks[0];
        assert_eq!(own.lines, []);
        assert_eq!(own.clips[0].as_ref().expect("a clip").envelopes, []);
        run(&mut s, [Command::Undo]);
        assert_eq!(*s.project(), before);
    }
    let mut s = stage();
    run(
        &mut s,
        [
            line(SONG, PUSH, &[0.0, 1.0]),
            Command::DeviceRemove {
                track,
                device: 2.into(),
            },
        ],
    );
    assert_eq!(macros_of(&s.project().tracks[0].lines), 1);
    assert_eq!(song(s.project(), 0).len(), 1);
}

/// ほどいても、鳴る線は同じ: マクロの線は、先ごとの線に書き出され、先の線はそのまま。
#[test]
fn ungrouping_writes_the_lines_out_as_they_sounded() {
    let mut s = stage();
    run(
        &mut s,
        [
            line(SONG, PUSH, &[0.0, 1.0, 0.25]),
            line(SONG, MIX, &[0.3, 0.4]),
            line(1, PUSH, &[1.0, 0.5]),
        ],
    );
    let before = s.project().clone();
    let ungroup = Command::RackUngroup {
        track: 1.into(),
        rack: 1.into(),
    };
    run(&mut s, [ungroup]);
    let now = s.project();
    assert_eq!(now.tracks[0].racks, []);
    assert_eq!(macros_of(&now.tracks[0].lines), 0);
    assert_eq!(heard(&song(now, 0)), heard(&song(&before, 0)));
    assert_eq!(heard(&clip(now, 0)), heard(&clip(&before, 0)));
    run(&mut s, [Command::Undo]);
    assert_eq!(*s.project(), before);
}

/// 書き出すと上限を超えるなら、ほどかない。何も変わらない。
#[test]
fn ungrouping_is_refused_when_the_lines_would_not_fit() {
    let mut s = stage();
    run(&mut s, [line(SONG, PUSH, &[0.0, 1.0])]);
    // 先の線を足して、ちょうど上限まで。ストリップと、ラックの外のデバイス。
    let insert = |position| Command::DeviceInsert {
        track: 1.into(),
        position,
        kind: DeviceKind::Eq,
        chain: None,
    };
    run(&mut s, [insert(4), insert(5), insert(6)]);
    let mut lines = 1;
    'full: for device in 4..=6 {
        for param in DeviceKind::Eq.params() {
            let descriptor = param.descriptor();
            let Some(value) = s.project().tracks[0].devices[device - 1]
                .settings
                .get(*param)
            else {
                continue;
            };
            if descriptor.automation != aoto_core::Automation::Linear {
                continue;
            }
            if lines == MAX_ENVELOPES_PER_CLIP {
                break 'full;
            }
            let value = value.number().expect("a number");
            let to = format!("device_param/{device}/{param}");
            run(&mut s, [line(SONG, &to, &[value])]);
            lines += 1;
        }
    }
    assert_eq!(s.project().tracks[0].lines.len(), MAX_ENVELOPES_PER_CLIP);
    let before = s.project().clone();
    let rack = before.tracks[0].racks[0].id;
    let ungroup = Command::RackUngroup {
        track: 1.into(),
        rack: 1.into(),
    };
    let error = s.dispatch(&ungroup).expect_err("too many");
    let found = MAX_ENVELOPES_PER_CLIP + 1;
    assert_eq!(
        error,
        CommandError::Rack(RackError::TooManyLines { rack, found })
    );
    assert_eq!(*s.project(), before);
}

/// トラックの写しの線は、写しのマクロを指し、同じように鳴る。
#[test]
fn a_copy_of_the_track_moves_its_own_macro() {
    let mut s = stage();
    run(
        &mut s,
        [
            line(SONG, PUSH, &[0.0, 1.0]),
            line(1, PUSH, &[1.0, 0.5]),
            Command::TrackDuplicate { track: 1.into() },
        ],
    );
    let now = s.project();
    let of = |track: usize| now.tracks[track].racks[0].macros[0].id;
    let aim = |id: MacroId| LineTarget::Macro { r#macro: id };
    assert_ne!(of(0), of(1));
    for track in [0, 1] {
        let own = &now.tracks[track];
        assert_eq!(own.lines[0].target, aim(of(track)));
        let clip = own.clips[0].as_ref().expect("a clip");
        assert_eq!(clip.envelopes[0].target, aim(of(track)));
    }
    let values =
        |lines: Vec<OpenLine>| -> Vec<_> { lines.into_iter().map(|own| own.points).collect() };
    assert_eq!(values(song(now, 0)), values(song(now, 1)));
    assert_eq!(values(clip(now, 0)), values(clip(now, 1)));
}

/// 別のトラックへ写したクリップに、マクロの線はついていかない。答えに、いなくなった線が出る。
#[test]
fn a_clip_leaves_the_line_of_a_macro_behind() {
    let mut s = stage();
    run(
        &mut s,
        [
            Command::TrackAdd { name: "b".into() },
            line(1, PUSH, &[1.0]),
            Command::ClipCopy {
                track: 1.into(),
                scene: 1.into(),
                to_track: 2.into(),
                to_scene: 1.into(),
            },
        ],
    );
    let other = s.project().tracks[1].clips[0].as_ref().expect("a clip");
    assert_eq!(other.envelopes, []);
    let left = &s.aftermath().dropped_envelopes;
    assert!(matches!(left[..], [ref own] if matches!(own.target, LineTarget::Macro { .. })));
}

/// 書き間違えたら、線の先なら、マクロの書き方もあると言う。LFO の先では言わない。マクロそのものを書けば、なぜかを言う。
#[test]
fn a_mistyped_target_is_told_what_can_be_written_there() {
    let line = |text: &str| text.parse::<LineTargetRef>().expect_err(text).to_string();
    let knob = |text: &str| {
        text.parse::<EnvelopeTargetRef>()
            .expect_err(text)
            .to_string()
    };
    for text in ["macros/1.2", "pan", "track_mix/loud"] {
        assert!(
            line(text).contains("macro/<rack>.<macro>"),
            "{}",
            line(text)
        );
        assert!(
            knob(text).contains("send_level/<return track>"),
            "{}",
            knob(text)
        );
        assert!(!knob(text).contains("macro/<"), "{}", knob(text));
    }
    assert!(line("macro/1").contains("macro"), "{}", line("macro/1"));
    assert!(knob("macro/1.2").contains("only a line moves a macro"));
}

/// 位置は 0 から 1。ないマクロの線も、マスターにないマクロの線も、引けない。断ったら何も変わらない。
#[test]
fn a_line_outside_the_knob_or_of_no_macro_changes_nothing() {
    let mut s = stage();
    let before = s.project().clone();
    let on_master = Command::EnvelopeSet {
        track: aoto_core::Host::Master,
        scene: SONG,
        target: target(PUSH),
        points: vec![],
    };
    for command in [
        line(SONG, PUSH, &[1.5]),
        line(SONG, PUSH, &[-0.1]),
        line(SONG, "macro/1.2", &[0.5]),
        line(SONG, "macro/2.1", &[0.5]),
        on_master,
    ] {
        s.dispatch(&command).expect_err("refused");
        assert_eq!(*s.project(), before);
    }
    let gone = s.dispatch(&Command::EnvelopeClear {
        track: 1.into(),
        scene: SONG,
        target: target(PUSH),
    });
    let gone = gone.expect_err("no line");
    assert!(
        matches!(
            gone,
            CommandError::Envelope(EnvelopeError::NoEnvelope {
                target: LineTarget::Macro { .. }
            })
        ),
        "{gone}"
    );
}

/// 画面と CLI に出す「線が動かしている値」は、マクロと、その先。手で取ったものは、入らない: マクロは、先のすべてを手が取ったとき。
#[test]
fn a_moving_macro_and_its_targets_are_shown_as_driven() {
    let mut s = stage();
    run(&mut s, [line(SONG, PUSH, &[0.5])]);
    let driven = |s: &Session| -> Vec<LineTarget> {
        let hands = s.runtime().overrides();
        let all = driven_values(s.project(), [], |_| true, hands);
        all.iter().map(|own| own.target).collect()
    };
    let r#macro = s.project().tracks[0].racks[0].macros[0].id;
    let (drive, mix) = (id(&s, DRIVE).into(), id(&s, MIX).into());
    assert_eq!(driven(&s), [drive, mix, LineTarget::Macro { r#macro }]);
    run(&mut s, [turn(0.1)]);
    assert_eq!(driven(&s), []);
}
