//! 線がいま動かしている値 ([`Moment::moving`]): だれの線の、どこか。動いていると言うのは、表示 ([`driven_values`]) が言うものだけ。

#![cfg(test)]

use aoto_core::{
    driven_values, ActiveReport, Automated, Beats, ClipOrigin, Command, Host, LaneReport,
    LaunchAction, LaunchReport, LineTarget, LineTargetRef, MixParam, Moment, Movers, ParamId,
    ParamValue, ResumeScope, RowReport, Session, TrackId,
};
use proptest::prelude::*;

const PAN: &str = "track_mix/pan";
const DRIVE: &str = "device_param/2/drive_db";
const MACRO: &str = "macro/1.1";

fn run(session: &mut Session, command: &Command) {
    let done = session.dispatch(command);
    done.unwrap_or_else(|error| panic!("{command:?}: {error}"));
}

/// トラック 2 つに、4 拍のクリップが 1 つずつ。トラック 1 の Drive を、マクロ 1 が 0 から 40 まで回す。
fn stage() -> Session {
    let mut s = Session::default();
    let (track, rack, name) = (Host::Track(1.into()), 1.into(), None);
    let (first, last) = (2.into(), 3.into());
    let mut steps = vec![
        Command::TrackAdd { name: "a".into() },
        Command::TrackAdd { name: "b".into() },
        Command::SceneAdd { name: "1".into() },
        Command::RackGroup { track, first, last },
        Command::MacroAdd { track, rack, name },
        Command::MacroMap {
            track,
            r#macro: "1.1".parse().expect("a macro"),
            device: 2.into(),
            param: ParamId::DriveDb,
            from: Some(0.0),
            to: Some(40.0),
        },
    ];
    for track in [1usize, 2] {
        steps.push(Command::ClipSet {
            track: track.into(),
            scene: 1.into(),
            name: "c".into(),
        });
    }
    for step in &steps {
        run(&mut s, step);
    }
    assert_eq!(clip(&s).length_beats, 4.0);
    s
}

fn clip(s: &Session) -> &aoto_core::Clip {
    s.project().tracks[0].clips[0].as_ref().expect("a clip")
}

/// トラック 1 に線を引く。`home` は `song` か `1` (シーン)。
fn draw(s: &mut Session, home: &str, to: &str, points: &str) {
    let command = Command::EnvelopeSet {
        track: 1.into(),
        scene: home.parse().expect("a home"),
        target: to.parse().expect("a target"),
        points: points
            .split(' ')
            .map(|own| own.parse().expect("a point"))
            .collect(),
    };
    run(s, &command);
}

fn launch(s: &mut Session) {
    let command = Command::ClipLaunch {
        track: 1.into(),
        scene: 1.into(),
    };
    run(s, &command);
}

fn place(s: &mut Session, at: &str, length: f64) {
    let command = Command::ArrangeAdd {
        track: 1.into(),
        scene: 1.into(),
        start: at.parse().expect("a position"),
        length: Some(length),
    };
    run(s, &command);
}

/// エンジンが、いまある依頼をすべて当てた報告。クリップの頭は `origin` 拍。
fn report(s: &Session, origin: f64) -> LaunchReport {
    let origin = ClipOrigin::at(Beats::from_f64(origin).expect("a beat"));
    let tracks = s.project().tracks.iter();
    let lanes = tracks.filter_map(|track| {
        let last = s.runtime().requests_of(track.id).last()?;
        let mut playing = s.runtime().playing().into_iter();
        let active = playing.find(|own| own.track == track.id);
        Some(LaneReport {
            track: track.id,
            active: active.map(|own| ActiveReport {
                launch: own.launch,
                origin,
                counted: Beats::ZERO,
                moved: None,
            }),
            song: (last.action == LaunchAction::Return).then_some(last.launch),
            queued: None,
        })
    });
    LaunchReport {
        row: RowReport::default(),
        applied: s.runtime().launches(),
        lanes: lanes.collect(),
    }
}

fn target(s: &Session, track: usize, to: &str) -> LineTarget {
    let to: LineTargetRef = to.parse().expect("a target");
    s.project()
        .line_place(Host::Track(track.into()), to)
        .expect("a target")
}

/// トラック 1 の `to` の、曲の `beat` 拍での値。クリップは 2 拍で起動した。
fn heard(s: &Session, to: &str, beat: f64, rolling: bool) -> Option<f32> {
    let report = report(s, 2.0);
    let moment = Moment {
        project: s.project(),
        movers: &Movers::of(s.project(), &s.runtime_as_of(&report), &report),
        song: Beats::from_f64(beat).expect("a beat"),
        rolling,
    };
    let track = Host::Track(s.project().tracks[0].id);
    let value = moment.moving(track, target(s, 1, to))?;
    Some(value.number().expect("a number"))
}

fn by_hand(s: &mut Session, value: f32) {
    let (track, param) = (1.into(), MixParam::Pan);
    run(
        s,
        &Command::TrackSetMix {
            track,
            param,
            value,
        },
    );
    let report = report(s, 2.0);
    s.settle_launches(&report, false);
}

/// 起動したクリップの線は、クリップの頭から数えて、長さで折り返す。止まっていれば、動かしていない。
#[test]
fn a_launched_clip_is_read_from_its_own_head_and_goes_round() {
    let mut s = stage();
    draw(&mut s, "1", PAN, "0:0 4:0.8");
    draw(&mut s, "song", PAN, "0:-1");
    launch(&mut s);
    assert_eq!(heard(&s, PAN, 2.0, true), Some(0.0));
    assert_eq!(heard(&s, PAN, 4.0, true), Some(0.4));
    assert_eq!(heard(&s, PAN, 9.0, true), Some(0.6));
    // クリップが鳴っているあいだ、曲の線は、このトラックを動かさない。
    assert_eq!(heard(&s, PAN, 4.0, false), None);
}

/// 曲に置いたクリップの線が先で、そのあいだだけ。ずらして置けば、そのぶん進んだところから。
#[test]
fn a_placed_clip_wins_over_the_line_of_the_song_while_it_lasts() {
    let mut s = stage();
    draw(&mut s, "1", PAN, "0:0 4:0.8");
    draw(&mut s, "song", PAN, "0:-1 16:1");
    place(&mut s, "2:1", 8.0);
    let of = |beat| heard(&s, PAN, beat, true);
    assert_eq!([of(0.0), of(2.0)], [Some(-1.0), Some(-0.75)]);
    assert_eq!(
        [of(4.0), of(6.0), of(10.0)],
        [Some(0.0), Some(0.4), Some(0.4)]
    );
    assert_eq!(of(12.0), Some(0.5));
    // 止まっているあいだは、曲の線だけが、立っている位置で動かしている。
    assert_eq!(heard(&s, PAN, 6.0, false), Some(-0.25));
}

/// 置いたクリップは、置いたところから数える。左を削れば、そのぶん進んだところから。
#[test]
fn a_placed_clip_is_read_from_where_it_was_placed() {
    let mut s = stage();
    draw(&mut s, "1", PAN, "0:0 4:0.8");
    place(&mut s, "2:2", 7.0);
    let of = |s: &Session, beat| heard(s, PAN, beat, true);
    assert_eq!(
        [5.0, 7.0, 10.0].map(|beat| of(&s, beat)),
        [Some(0.0), Some(0.4), Some(0.2)]
    );
    let (track, placement) = (1.into(), 1.into());
    let beats = 1.0;
    run(
        &mut s,
        &Command::ArrangeOffset {
            track,
            placement,
            beats,
        },
    );
    assert_eq!([5.0, 7.0].map(|beat| of(&s, beat)), [Some(0.2), Some(0.6)]);
}

/// マクロの線は、先には範囲に写した値、マクロには位置。先に自分の線があれば、先はそれ。
#[test]
fn a_line_of_a_macro_moves_the_macro_and_what_it_turns() {
    let mut s = stage();
    draw(&mut s, "song", MACRO, "0:0 8:1");
    let of = |s: &Session| [MACRO, DRIVE, PAN].map(|to| heard(s, to, 2.0, true));
    assert_eq!(of(&s), [Some(0.25), Some(10.0), None]);
    draw(&mut s, "song", DRIVE, "0:3");
    assert_eq!(of(&s), [Some(0.25), Some(3.0), None]);
}

/// 手が上書きしていれば、しまってある値が、いまの値。線に戻せば、また線の値。マクロは、先をすべて手が持っているとき。
#[test]
fn what_a_hand_holds_is_not_moved_by_the_line() {
    let mut s = stage();
    draw(&mut s, "song", PAN, "0:0.5");
    draw(&mut s, "song", MACRO, "0:0.5");
    assert_eq!(heard(&s, PAN, 1.0, true), Some(0.5));
    by_hand(&mut s, -0.2);
    assert_eq!(
        [PAN, MACRO].map(|to| heard(&s, to, 1.0, true)),
        [None, Some(0.5)]
    );
    let (track, value) = (Host::Track(1.into()), 0.1);
    let r#macro = "1.1".parse().expect("a macro");
    run(
        &mut s,
        &Command::MacroSet {
            track,
            r#macro,
            value,
        },
    );
    assert_eq!(
        [MACRO, DRIVE].map(|to| heard(&s, to, 1.0, true)),
        [None, None]
    );
    let scope = ResumeScope::All;
    run(&mut s, &Command::EnvelopeResume { scope });
    assert_eq!(
        [PAN, MACRO].map(|to| heard(&s, to, 1.0, true)),
        [Some(0.5); 2]
    );
}

/// 1 つのこと。
#[derive(Debug, Clone)]
enum Deed {
    Draw(&'static str, &'static str, f32, f64),
    Launch,
    Stop,
    Return,
    Hand(f32),
    Turn(f32),
    Resume,
    Place(u8),
}

fn deed() -> impl Strategy<Value = Deed> {
    let home = prop::sample::select(vec!["song", "1"]);
    let to = prop::sample::select(vec![PAN, DRIVE, MACRO]);
    prop_oneof![
        5 => (home, to, 0.0f32..1.0, 0.0..6.0f64).prop_map(|(h, t, v, b)| Deed::Draw(h, t, v, b)),
        2 => Just(Deed::Launch),
        1 => Just(Deed::Stop),
        1 => Just(Deed::Return),
        2 => (0.0f32..1.0).prop_map(Deed::Hand),
        2 => (0.0f32..1.0).prop_map(Deed::Turn),
        1 => Just(Deed::Resume),
        2 => (1u8..4).prop_map(Deed::Place),
    ]
}

fn act(s: &mut Session, deed: &Deed) {
    let track = Host::Track(1.into());
    match deed {
        Deed::Draw(home, to, value, beat) => {
            draw(s, home, to, &format!("{beat}:{value} 7:1"));
        }
        Deed::Launch => launch(s),
        Deed::Stop => run(s, &Command::TrackStop { track: 1.into() }),
        Deed::Return => run(
            s,
            &Command::ArrangeReturn {
                track: Some(1.into()),
                now: true,
            },
        ),
        Deed::Hand(value) => by_hand(s, *value),
        Deed::Turn(value) => {
            let (r#macro, value) = ("1.1".parse().expect("a macro"), *value);
            run(
                s,
                &Command::MacroSet {
                    track,
                    r#macro,
                    value,
                },
            );
        }
        Deed::Resume => run(
            s,
            &Command::EnvelopeResume {
                scope: ResumeScope::All,
            },
        ),
        Deed::Place(bar) => place(s, &format!("{bar}:1"), 4.0),
    }
    let report = report(s, 2.0);
    s.settle_launches(&report, false);
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// どんな順に引いて、起動して、触って、戻しても: 線の値があるのは、表示が「線が動かしている」と言う先だけで、そのすべて。
    #[test]
    fn a_value_moves_exactly_where_the_screen_says_so(
        deeds in prop::collection::vec(deed(), 1..14),
        beats in prop::collection::vec(0.0..20.0f64, 1..6),
        rolling in any::<bool>(),
    ) {
        let mut s = stage();
        for deed in &deeds {
            act(&mut s, deed);
        }
        let report = report(&s, 2.0);
        let runtime = s.runtime_as_of(&report);
        let project = s.project();
        let first: TrackId = project.tracks[0].id;
        let straight: Vec<Automated> = [PAN, DRIVE]
            .iter()
            .map(|to| target(&s, 1, to).straight().expect("no macro"))
            .collect();
        let movers = Movers::of(project, &runtime, &report);
        for beat in beats {
            let song = Beats::from_f64(beat).expect("a beat");
            let on_the_song = |id| report.song_on(id).is_some() && runtime.sounding_on(id).is_none();
            let clip = runtime.sounding_on(first).map(|own| own.clip).or_else(|| {
                let placed = project.tracks[0].placement_at(song)?;
                on_the_song(first).then_some(placed.clip.id)
            });
            let playing = clip.filter(|_| rolling).map(|clip| (first, clip));
            let driven = driven_values(project, playing, on_the_song, runtime.overrides());
            let moment = Moment { project, movers: &movers, song, rolling };
            // 線の届いている先の並びには、動いている値がすべてあり、ほかは、手が持っている。
            let lined = moment.lined();
            let held = |own: Automated| runtime.overrides().iter().any(|one| one.target == own);
            for (host, own) in &lined {
                prop_assert_eq!(*host, Host::Track(first));
                let value = moment.moving(*host, *own);
                prop_assert!(value.is_some() || own.straight().map_or(held(target(&s, 1, DRIVE).straight().expect("no macro")), held));
            }
            for to in [PAN, DRIVE, MACRO] {
                let to = target(&s, 1, to);
                let moves = moment.moving(Host::Track(first), to).is_some();
                prop_assert!(!moves || lined.iter().filter(|own| own.1 == to).count() == 1);
            }
            for own in &straight {
                let value = moment.moving(Host::Track(first), (*own).into());
                let shown = driven.iter().any(|one| one.target == *own);
                prop_assert_eq!(value.is_some(), shown, "{:?} {} {:?}", own, beat, value);
                prop_assert!(value.is_none_or(|own| matches!(own, ParamValue::Number(_))));
            }
        }
    }
}
